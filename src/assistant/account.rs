use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as BASE64};
use eframe::egui::{Context, OpenUrl};
use ring::{
    digest,
    rand::{SecureRandom, SystemRandom},
    signature,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs::{self, File, OpenOptions},
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{self, Receiver, TryRecvError},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use url::Url;

const ISSUER: &str = "https://auth.openai.com";
const AUTHORIZE: &str = "https://auth.openai.com/api/accounts/authorize";
const TOKEN: &str = "https://auth.openai.com/api/accounts/oauth/token";
const JWKS: &str = "https://auth.openai.com/.well-known/jwks.json";
const RESOURCE: &str = "https://api.openai.com/v1";
const PLAN: &str = "chatgpt.tokens.use.direct";
const SCOPES: &str =
    "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
const RECORD: &str = "assistant-chatgpt";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Provider {
    ChatGpt,
    ApiKey,
}

pub(crate) struct Connection {
    pub(crate) provider: Provider,
    pub(crate) label: String,
    pub(crate) status: String,
    pub(crate) plan: bool,
    account: Arc<Mutex<Option<Account>>>,
    job: Option<ConnectionJob>,
}

struct ConnectionJob {
    cancel: Arc<AtomicBool>,
    rx: Receiver<Result<Option<Account>, String>>,
    signing_in: bool,
}

#[derive(Serialize, Deserialize, Clone)]
struct Account {
    client: String,
    subject: String,
    email: Option<String>,
    tokens: Tokens,
    expires: u64,
}

#[derive(Clone, Serialize, Deserialize)]
struct Tokens {
    access_token: String,
    #[serde(default)]
    refresh_token: String,
    #[serde(default)]
    id_token: String,
    #[serde(default)]
    scope: String,
    token_type: String,
    expires_in: u64,
}

impl Tokens {
    fn plan(&self) -> bool {
        self.scope
            .split_ascii_whitespace()
            .any(|scope| scope == PLAN)
    }
}

impl Default for Connection {
    fn default() -> Self {
        let account = load_account();
        let provider = match crate::browser::workspace_value("assistant-provider").as_deref() {
            Some("chatgpt") => Provider::ChatGpt,
            Some("api-key") => Provider::ApiKey,
            _ if account.is_some() => Provider::ChatGpt,
            _ => Provider::ApiKey,
        };
        let mut connection = Self {
            provider,
            label: String::new(),
            status: String::new(),
            plan: false,
            account: Arc::new(Mutex::new(None)),
            job: None,
        };
        connection.update(account);
        connection
    }
}

impl Connection {
    pub(crate) fn save_provider(&self) {
        crate::browser::save_workspace_value(
            "assistant-provider",
            match self.provider {
                Provider::ChatGpt => "chatgpt",
                Provider::ApiKey => "api-key",
            },
        );
    }

    pub(crate) fn working(&self) -> bool {
        self.job.is_some()
    }

    pub(crate) fn signing_in(&self) -> bool {
        self.job.as_ref().is_some_and(|job| job.signing_in)
    }

    fn update(&mut self, account: Option<Account>) {
        self.label = account.as_ref().map_or_else(String::new, |account| {
            account
                .email
                .clone()
                .unwrap_or_else(|| "ChatGPT account".into())
        });
        self.plan = account
            .as_ref()
            .is_some_and(|account| account.tokens.plan());
        if let Ok(mut value) = self.account.lock() {
            *value = account;
        }
    }

    pub(crate) fn connect(&mut self, ctx: &Context) -> Result<(), String> {
        if self.working() {
            return Ok(());
        }
        let prior = self
            .account
            .try_lock()
            .map_err(|_| "Wait for the current request to finish.")?
            .clone();
        let attempt = Attempt::new(prior)?;
        let url = attempt.authorization_url();
        self.spawn(ctx, true, move |cancel| attempt.run(cancel).map(Some))?;
        self.status = "Finish signing in in your browser…".into();
        ctx.open_url(OpenUrl::new_tab(url));
        Ok(())
    }

    pub(crate) fn disconnect(&mut self, ctx: &Context) -> Result<(), String> {
        if self.working() {
            return Ok(());
        }
        let mut account = self
            .account
            .try_lock()
            .map_err(|_| "Wait for the current request to finish.")?;
        let prior = account.take();
        drop(account);
        self.label.clear();
        self.plan = false;
        self.spawn(ctx, false, move |_| {
            let _lock = lock_account()?;
            let saved = load_account();
            let account = match (prior, saved) {
                (Some(prior), Some(saved))
                    if prior.client != saved.client || prior.subject != saved.subject =>
                {
                    Some(prior)
                }
                (prior, saved) => {
                    clear_record(RECORD)?;
                    saved.or(prior)
                }
            };
            if let Some(account) = account {
                revoke(&account)?;
            }
            Ok(None)
        })?;
        self.status = "Disconnecting…".into();
        Ok(())
    }

    fn spawn(
        &mut self,
        ctx: &Context,
        signing_in: bool,
        work: impl FnOnce(&AtomicBool) -> Result<Option<Account>, String> + Send + 'static,
    ) -> Result<(), String> {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&cancel);
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("tandem-chatgpt-login".into())
            .spawn(move || {
                let _ = tx.send(work(&stop));
                ctx.request_repaint();
            })
            .map_err(|_| "Could not start the sign-in worker.")?;
        self.job = Some(ConnectionJob {
            cancel,
            rx,
            signing_in,
        });
        Ok(())
    }

    pub(crate) fn cancel(&mut self) {
        if self.signing_in()
            && let Some(job) = self.job.take()
        {
            job.cancel.store(true, Relaxed);
            self.status = "Sign-in cancelled.".into();
        }
    }

    pub(crate) fn poll(&mut self) {
        let Some(job) = &self.job else { return };
        let result = match job.rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("Connection interrupted.".into()),
        };
        self.job = None;
        match result {
            Ok(account) => {
                if let Some(account) = &account
                    && let Err(error) = lock_account().and_then(|_lock| save_account(account))
                {
                    self.status = error;
                    return;
                }
                self.update(account);
                self.status = if self.plan {
                    "ChatGPT plan connected."
                } else if self.label.is_empty() {
                    "Disconnected."
                } else {
                    "Signed in. Enable plan usage or use an API key."
                }
                .into();
            }
            Err(error) => self.status = error,
        }
    }

    pub(super) fn credential(&self) -> impl Fn() -> Result<String, String> + use<> + Send {
        let account = Arc::clone(&self.account);
        move || {
            let mut state = account
                .lock()
                .map_err(|_| "Could not read the connected account.")?;
            let current = state.as_mut().ok_or("Connect a ChatGPT account first.")?;
            if current.expires <= now() + 60 {
                let _lock = lock_account()?;
                let newest = load_account()
                    .filter(|saved| {
                        saved.subject == current.subject && saved.client == current.client
                    })
                    .ok_or("The saved ChatGPT connection changed. Reconnect this account.")?;
                *current = newest;
                if current.expires <= now() + 60 {
                    current.refresh()?;
                    save_account(current)?;
                }
            }
            if !current.tokens.plan() {
                return Err("This account has not authorized ChatGPT plan usage.".into());
            }
            Ok(current.tokens.access_token.clone())
        }
    }
}

struct Attempt {
    listener: TcpListener,
    redirect: String,
    state: String,
    nonce: String,
    verifier: String,
    host: String,
    prior: Option<Account>,
}

impl Attempt {
    fn new(prior: Option<Account>) -> Result<Self, String> {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .map_err(|_| "Could not open the local callback.")?;
        listener
            .set_nonblocking(true)
            .map_err(|_| "Could not prepare the local callback.")?;
        let port = listener
            .local_addr()
            .map_err(|_| "Could not get the callback address.")?
            .port();
        Ok(Self {
            listener,
            redirect: format!("http://127.0.0.1:{port}/auth/callback"),
            state: BASE64.encode(random::<32>()?),
            nonce: BASE64.encode(random::<32>()?),
            verifier: BASE64.encode(random::<32>()?),
            host: host_id()?,
            prior,
        })
    }

    fn authorization_url(&self) -> String {
        let mut url = Url::parse(AUTHORIZE).expect("static authorization URL");
        let client = self
            .prior
            .as_ref()
            .map_or("dynamic_agent_client", |account| &account.client);
        let challenge = BASE64.encode(digest::digest(&digest::SHA256, self.verifier.as_bytes()));
        let mut query = url.query_pairs_mut();
        query.extend_pairs([
            ("client_id", client),
            ("response_type", "code"),
            ("redirect_uri", self.redirect.as_str()),
            ("scope", SCOPES),
            ("resource", RESOURCE),
            ("ext_agent_host_id", &self.host),
            ("state", &self.state),
            ("nonce", &self.nonce),
            ("code_challenge_method", "S256"),
            ("code_challenge", &challenge),
        ]);
        if let Some(prior) = &self.prior {
            if !prior.tokens.id_token.is_empty() {
                query.append_pair("id_token_hint", &prior.tokens.id_token);
            }
            if !prior.tokens.plan() {
                query.append_pair("prompt", "consent");
            }
        } else {
            query.append_pair("agent_name_hint", "Nouregen");
        }
        drop(query);
        url.into()
    }

    fn run(self, cancelled: &AtomicBool) -> Result<Account, String> {
        let started = Instant::now();
        while !cancelled.load(Relaxed) && started.elapsed() < Duration::from_secs(240) {
            let mut stream = match self.listener.accept() {
                Ok((stream, _)) => stream,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(60));
                    continue;
                }
                Err(_) => return Err("ChatGPT callback stopped.".into()),
            };
            let Some(url) = callback(&mut stream, &self.state) else {
                browser_reply(
                    &mut stream,
                    "404 Not Found",
                    "This Nouregen sign-in session is unavailable.",
                );
                continue;
            };
            let result = self.exchange(&url, cancelled);
            if result.is_ok() {
                browser_reply(
                    &mut stream,
                    "200 OK",
                    "Sign-in complete. Return to Nouregen.",
                );
            } else {
                browser_reply(
                    &mut stream,
                    "400 Bad Request",
                    "Sign-in did not complete. Return to Nouregen for details.",
                );
            }
            return result;
        }
        Err("ChatGPT sign-in timed out or was cancelled.".into())
    }

    fn exchange(&self, url: &Url, cancelled: &AtomicBool) -> Result<Account, String> {
        if parameter(url, "error").is_some() {
            return Err("ChatGPT sign-in was declined or did not complete.".into());
        }
        let code = parameter(url, "code").ok_or("The callback contained no authorization code.")?;
        let issued = parameter(url, "client_id");
        let client = if let Some(prior) = &self.prior {
            if issued
                .as_ref()
                .is_some_and(|client| client != &prior.client)
            {
                return Err("ChatGPT returned a different app registration.".into());
            }
            prior.client.clone()
        } else {
            issued
                .filter(|client| client.starts_with("oaiapp_"))
                .ok_or("ChatGPT returned no app registration.")?
        };
        let tokens = request_tokens([
            ("grant_type", "authorization_code"),
            ("client_id", &client),
            ("code", &code),
            ("code_verifier", &self.verifier),
            ("redirect_uri", &self.redirect),
            ("resource", RESOURCE),
        ])?;
        let identity = verify_identity(&tokens.id_token, &client, Some(&self.nonce))?;
        if self
            .prior
            .as_ref()
            .is_some_and(|prior| prior.subject != identity.sub)
        {
            return Err("Connect the original account or disconnect it first.".into());
        }
        let account = Account {
            client,
            subject: identity.sub,
            email: identity.email,
            expires: now().saturating_add(tokens.expires_in),
            tokens,
        };
        if cancelled.load(Relaxed) {
            return Err("Sign-in cancelled.".into());
        }
        Ok(account)
    }
}

fn parameter(url: &Url, key: &str) -> Option<String> {
    let mut values = url
        .query_pairs()
        .filter(|(name, _)| name == key)
        .map(|(_, value)| value.into_owned());
    let first = values.next().filter(|value| !value.is_empty())?;
    values.next().is_none().then_some(first)
}

fn callback(stream: &mut TcpStream, state: &str) -> Option<Url> {
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    stream
        .set_write_timeout(Some(Duration::from_secs(2)))
        .ok()?;
    let mut line = String::new();
    BufReader::new(stream.take(12 * 1024))
        .read_line(&mut line)
        .ok()?;
    let mut words = line.split_ascii_whitespace();
    if words.next()? != "GET" {
        return None;
    }
    let target = words.next()?.strip_prefix("/auth/callback?")?;
    let url = Url::parse(&format!("http://127.0.0.1/auth/callback?{target}")).ok()?;
    (parameter(&url, "state").as_deref()? == state).then_some(url)
}

fn browser_reply(stream: &mut TcpStream, status: &str, text: &str) {
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{text}",
        text.len()
    );
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut bytes = [0; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| "Could not generate secure login parameters.")?;
    Ok(bytes)
}

fn host_id() -> Result<String, String> {
    if let Some(id) = crate::browser::workspace_value("assistant-host-id")
        && id.starts_with("urn:uuid:")
        && id.len() == 45
    {
        return Ok(id);
    }
    let mut bytes = random::<16>()?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let mut id = String::from("urn:uuid:");
    use std::fmt::Write as _;
    for (index, byte) in bytes.into_iter().enumerate() {
        if [4, 6, 8, 10].contains(&index) {
            id.push('-');
        }
        let _ = write!(id, "{byte:02x}");
    }
    crate::browser::save_workspace_value("assistant-host-id", &id);
    Ok(id)
}

fn oauth_http() -> ureq::Agent {
    ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(20)))
            .build(),
    )
}

fn request_tokens<const N: usize>(fields: [(&str, &str); N]) -> Result<Tokens, String> {
    let mut response = oauth_http()
        .post(TOKEN)
        .send_form(fields)
        .map_err(|_| "Could not reach ChatGPT sign-in.")?;
    let status = response.status().as_u16();
    let body = response
        .body_mut()
        .with_config()
        .limit(1024 * 1024)
        .read_to_string()
        .map_err(|_| "Could not read the ChatGPT token response.")?;
    if status != 200 {
        let data = serde_json::from_str::<Value>(&body).unwrap_or(Value::Null);
        let code = data["error"]
            .as_str()
            .or_else(|| data["error"]["code"].as_str())
            .unwrap_or("");
        return Err(match code {
            "invalid_grant" | "invalid_refresh_token" | "refresh_token_expired" => {
                "ChatGPT authorization expired. Reconnect the account."
            }
            _ => "ChatGPT rejected the authorization. Try signing in again.",
        }
        .into());
    }
    let tokens: Tokens =
        serde_json::from_str(&body).map_err(|_| "ChatGPT returned incomplete credentials.")?;
    if !tokens.token_type.eq_ignore_ascii_case("bearer")
        || tokens.expires_in == 0
        || tokens.access_token.is_empty()
        || tokens.plan() && tokens.refresh_token.is_empty()
    {
        return Err("ChatGPT returned unusable credentials.".into());
    }
    Ok(tokens)
}

impl Account {
    fn refresh(&mut self) -> Result<(), String> {
        let mut tokens = request_tokens([
            ("grant_type", "refresh_token"),
            ("client_id", &self.client),
            ("refresh_token", &self.tokens.refresh_token),
            ("resource", RESOURCE),
        ])?;
        if tokens.refresh_token.is_empty() {
            return Err("ChatGPT did not renew the session. Reconnect the account.".into());
        }
        if tokens.id_token.is_empty() {
            tokens.id_token.clone_from(&self.tokens.id_token);
        } else if verify_identity(&tokens.id_token, &self.client, None)?.sub != self.subject {
            return Err("ChatGPT returned a different account.".into());
        }
        if tokens.scope.is_empty() {
            tokens.scope.clone_from(&self.tokens.scope);
        }
        self.expires = now().saturating_add(tokens.expires_in);
        self.tokens = tokens;
        Ok(())
    }
}

#[derive(Deserialize)]
struct Identity {
    iss: String,
    aud: Value,
    azp: Option<String>,
    sub: String,
    email: Option<String>,
    exp: u64,
    iat: u64,
    nonce: Option<String>,
}

fn verify_identity(token: &str, client: &str, nonce: Option<&str>) -> Result<Identity, String> {
    let invalid = || "Could not validate the ChatGPT identity.".to_owned();
    if token.len() > 65536 {
        return Err(invalid());
    }
    let (signed, sig) = token.rsplit_once('.').ok_or_else(invalid)?;
    let (header, payload) = signed.split_once('.').ok_or_else(invalid)?;
    let decode = |value| BASE64.decode(value).map_err(|_| invalid());
    let header: Value = serde_json::from_slice(&decode(header)?).map_err(|_| invalid())?;
    let kid = header["kid"]
        .as_str()
        .filter(|kid| !kid.is_empty())
        .ok_or_else(invalid)?;
    if header["alg"] != "RS256" {
        return Err(invalid());
    }
    let mut response = oauth_http().get(JWKS).call().map_err(|_| invalid())?;
    if response.status() != 200 {
        return Err(invalid());
    }
    let body = response
        .body_mut()
        .with_config()
        .limit(1024 * 1024)
        .read_to_string()
        .map_err(|_| invalid())?;
    let jwks: Value = serde_json::from_str(&body).map_err(|_| invalid())?;
    let mut keys = jwks["keys"]
        .as_array()
        .ok_or_else(invalid)?
        .iter()
        .filter(|key| key["kid"] == kid);
    let key = keys.next().ok_or_else(invalid)?;
    if keys.next().is_some()
        || key["kty"] != "RSA"
        || key["use"].as_str().is_some_and(|usage| usage != "sig")
        || key["alg"].as_str().is_some_and(|alg| alg != "RS256")
    {
        return Err(invalid());
    }
    signature::RsaPublicKeyComponents {
        n: &decode(key["n"].as_str().ok_or_else(invalid)?)?,
        e: &decode(key["e"].as_str().ok_or_else(invalid)?)?,
    }
    .verify(
        &signature::RSA_PKCS1_2048_8192_SHA256,
        signed.as_bytes(),
        &decode(sig)?,
    )
    .map_err(|_| invalid())?;
    let identity: Identity = serde_json::from_slice(&decode(payload)?).map_err(|_| invalid())?;
    let audience = identity.aud == client
        || identity.aud.as_array().is_some_and(|values| {
            values.iter().any(|value| value == client)
                && (values.len() == 1 || identity.azp.as_deref() == Some(client))
        });
    if identity.iss != ISSUER
        || !audience
        || identity.sub.trim().is_empty()
        || identity.exp.saturating_add(5) < now()
        || identity.iat > now() + 5
        || nonce.is_some_and(|nonce| identity.nonce.as_deref() != Some(nonce))
    {
        return Err(invalid());
    }
    Ok(identity)
}

fn revoke(account: &Account) -> Result<(), String> {
    let failed = || {
        "Signed out locally. You can remove Nouregen's authorization in ChatGPT settings."
            .to_owned()
    };
    let mut response = oauth_http()
        .get("https://auth.openai.com/.well-known/openid-configuration")
        .call()
        .map_err(|_| failed())?;
    if response.status() != 200 {
        return Err(failed());
    }
    let body = response
        .body_mut()
        .with_config()
        .limit(1024 * 1024)
        .read_to_string()
        .map_err(|_| failed())?;
    let discovery: Value = serde_json::from_str(&body).map_err(|_| failed())?;
    let url = Url::parse(
        discovery["revocation_endpoint"]
            .as_str()
            .ok_or_else(failed)?,
    )
    .map_err(|_| failed())?;
    if url.origin().ascii_serialization() != ISSUER
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(failed());
    }
    let (token, token_type) = if account.tokens.refresh_token.is_empty() {
        (account.tokens.access_token.as_str(), "access_token")
    } else {
        (account.tokens.refresh_token.as_str(), "refresh_token")
    };
    let revoked = oauth_http()
        .post(url.as_str())
        .send_form([
            ("client_id", account.client.as_str()),
            ("token", token),
            ("token_type_hint", token_type),
        ])
        .map_err(|_| failed())?;
    if revoked.status() == 200 {
        Ok(())
    } else {
        Err(failed())
    }
}

fn lock_account() -> Result<File, String> {
    let path = crate::browser::workspace_file("assistant-chatgpt.lock")
        .ok_or("Could not find Nouregen settings.")?;
    fs::create_dir_all(path.parent().ok_or("Could not find Nouregen settings.")?)
        .map_err(|_| "Could not create the Nouregen settings folder.")?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|_| "Could not lock the local ChatGPT session.")?;
    file.try_lock()
        .map_err(|_| "Another Nouregen window is updating the ChatGPT connection. Try again.")?;
    Ok(file)
}

fn load_account() -> Option<Account> {
    serde_json::from_slice(&load_record(RECORD)?).ok()
}

fn save_account(account: &Account) -> Result<(), String> {
    let body = serde_json::to_vec(account).map_err(|_| "Could not encode the ChatGPT session.")?;
    save_record(RECORD, &body)
}

pub(super) fn load_record(name: &str) -> Option<Vec<u8>> {
    let file = File::open(crate::browser::workspace_file(name)?).ok()?;
    let mut bytes = Vec::new();
    file.take(256 * 1024 + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() <= 256 * 1024).then_some(())?;
    protect(&bytes, false).ok()
}

pub(super) fn save_record(name: &str, body: &[u8]) -> Result<(), String> {
    let failed = || "Could not save the local credentials.".to_owned();
    let path = crate::browser::workspace_file(name).ok_or_else(failed)?;
    let folder = path.parent().ok_or_else(failed)?;
    fs::create_dir_all(folder).map_err(|_| failed())?;
    let mut tmp = tempfile::NamedTempFile::new_in(folder).map_err(|_| failed())?;
    tmp.write_all(&protect(body, true)?).map_err(|_| failed())?;
    tmp.as_file().sync_all().map_err(|_| failed())?;
    tmp.persist(path).map_err(|_| failed())?;
    Ok(())
}

pub(super) fn clear_record(name: &str) -> Result<(), String> {
    if let Some(path) = crate::browser::workspace_file(name)
        && let Err(error) = fs::remove_file(path)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        return Err("Could not clear the saved credentials.".into());
    }
    Ok(())
}

#[cfg(windows)]
fn protect(bytes: &[u8], seal: bool) -> Result<Vec<u8>, String> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
    };
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // DPAPI encrypts for this Windows user and returns a buffer owned by LocalFree.
    unsafe {
        let ok = if seal {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 || output.pbData.is_null() {
            return Err("Windows could not protect the saved credentials.".into());
        }
        let result = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Ok(result)
    }
}

#[cfg(not(windows))]
fn protect(bytes: &[u8], _seal: bool) -> Result<Vec<u8>, String> {
    // tempfile creates the private replacement with owner-only permissions on Unix.
    Ok(bytes.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_login_uses_loopback_pkce_and_a_stable_app_name() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let attempt = Attempt {
            listener,
            redirect: format!("http://127.0.0.1:{port}/auth/callback"),
            state: "test-state".into(),
            nonce: "test-nonce".into(),
            verifier: "test-verifier".into(),
            host: "urn:uuid:00000000-0000-4000-8000-000000000000".into(),
            prior: None,
        };
        let url = Url::parse(&attempt.authorization_url()).unwrap();
        assert_eq!(url.origin().ascii_serialization(), ISSUER);
        assert_eq!(
            parameter(&url, "client_id").as_deref(),
            Some("dynamic_agent_client")
        );
        assert_eq!(
            parameter(&url, "agent_name_hint").as_deref(),
            Some("Nouregen")
        );
        assert_eq!(
            parameter(&url, "redirect_uri").as_deref(),
            Some(attempt.redirect.as_str())
        );
        assert_eq!(
            parameter(&url, "code_challenge_method").as_deref(),
            Some("S256")
        );
        assert_eq!(
            parameter(&url, "code_challenge").unwrap(),
            BASE64.encode(digest::digest(&digest::SHA256, b"test-verifier"))
        );
        assert!(
            parameter(&url, "scope")
                .unwrap()
                .split_whitespace()
                .any(|scope| scope == PLAN)
        );
    }

    #[test]
    fn callback_rejects_wrong_or_duplicated_state() {
        for (query, expected) in [
            ("state=wrong&code=placeholder", false),
            ("state=state&state=state&code=placeholder", false),
            ("state=state&code=placeholder", true),
        ] {
            let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let mut sender = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
            write!(
                sender,
                "GET /auth/callback?{query} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"
            )
            .unwrap();
            let (mut stream, _) = listener.accept().unwrap();
            assert_eq!(callback(&mut stream, "state").is_some(), expected);
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_credential_record_is_encrypted_and_round_trips() {
        let data = b"fake-test-credential";
        let protected = protect(data, true).unwrap();
        assert_ne!(protected, data);
        assert_eq!(protect(&protected, false).unwrap(), data);
    }
}
