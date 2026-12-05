use crate::{
    engine::{Command, Engine},
    project::{Clip, Instrument, Project, Region, Source, Track},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        Arc, Weak,
        mpsc::{self, Receiver},
    },
};

const MAX_INDEX: usize = 30_000;
pub(crate) const NUM_COLLECTIONS: usize = 10;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(crate) enum AssetKey {
    Instrument(usize),
    File(PathBuf),
    Region(usize, usize),
    Slot(usize, usize),
    Plugin(PathBuf),
    Builtin(usize),
    CoreSample(usize),
    EmbeddedAudio(u64),
    PluginClass(PathBuf, String),
}

impl AssetKey {
    pub(crate) fn persistent(&self) -> bool {
        matches!(
            self,
            Self::Instrument(_)
                | Self::File(_)
                | Self::Plugin(_)
                | Self::PluginClass(..)
                | Self::Builtin(_)
                | Self::CoreSample(_)
        )
    }

    pub(crate) fn is_plugin(&self) -> bool {
        matches!(self, Self::Plugin(_) | Self::PluginClass(..))
    }
}

#[derive(Clone)]
pub(crate) struct Asset {
    pub key: AssetKey,
    pub name: String,
    pub location: String,
    pub tags: Vec<String>,
}

impl Asset {
    pub fn is_audio(&self) -> bool {
        matches!(
            self.key,
            AssetKey::File(_) | AssetKey::Region(..) | AssetKey::Slot(..) | AssetKey::CoreSample(_)
        )
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Scope {
    #[default]
    All,
    Instruments,
    Samples,
    Project,
    Collection(usize),
    Folder(PathBuf),
    Plugins,
    Recent,
    Core,
    AudioEffects,
    MidiEffects,
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Query {
    pub scope: Scope,
    pub text: String,
    pub tags: Vec<String>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct SavedSearch {
    pub name: String,
    query: Query,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct Labels<B = u16> {
    pub collections: B,
    pub tags: Vec<String>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct LibraryConfig<C = [String; NUM_COLLECTIONS], B = u16> {
    pub folders: Vec<PathBuf>,
    pub collections: C,
    pub labels: HashMap<AssetKey, Labels<B>>,
    pub searches: Vec<SavedSearch>,
}

impl Default for LibraryConfig {
    fn default() -> Self {
        Self {
            folders: Vec::new(),
            collections: [
                "Coral", "Amber", "Lime", "Mint", "Sky", "Violet", "Rose", "Copper", "Teal",
                "Slate",
            ]
            .map(String::from),
            labels: HashMap::new(),
            searches: Vec::new(),
        }
    }
}

fn config_path() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
        .or_else(|| {
            std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".config").into_os_string())
        })?;
    Some(PathBuf::from(base).join("Tandem").join("library-v2.bin"))
}

pub(crate) fn workspace_file(name: &str) -> Option<PathBuf> {
    Some(config_path()?.with_file_name(name))
}

pub(crate) fn workspace_value(name: &str) -> Option<String> {
    let path = workspace_file(name)?;
    Some(std::fs::read_to_string(path).ok()?.trim().into())
}

pub(crate) fn saved_width() -> Option<f32> {
    let path = workspace_file("workspace-width")?;
    let width: f32 = std::fs::read_to_string(path).ok()?.trim().parse().ok()?;
    (222.0..=520.0).contains(&width).then_some(width)
}

pub(crate) fn save_width(width: f32) {
    save_workspace_value("workspace-width", &format!("{width:.1}"));
}

pub(crate) fn save_workspace_value(name: &str, value: &str) {
    use std::io::Write;
    let Some(path) = workspace_file(name) else {
        return;
    };
    let Some(parent) = path.parent() else {
        return;
    };
    let result = (|| -> std::io::Result<()> {
        std::fs::create_dir_all(parent)?;
        let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
        writeln!(tmp, "{value}")?;
        tmp.persist(&path)?;
        Ok(())
    })();
    if let Err(error) = result {
        eprintln!("Could not save workspace preference {name}: {error}");
    }
}

fn load_config() -> LibraryConfig {
    let Some(path) = config_path() else {
        return LibraryConfig::default();
    };
    read_config(&path)
        .or_else(|| {
            read_config::<LibraryConfig<[String; 7], u8>>(&path.with_file_name("library-v1.bin"))
                .map(LibraryConfig::from)
        })
        .unwrap_or_default()
}

impl From<LibraryConfig<[String; 7], u8>> for LibraryConfig {
    fn from(old: LibraryConfig<[String; 7], u8>) -> Self {
        let mut config = Self::default();
        for (name, prior) in config.collections.iter_mut().zip(old.collections) {
            *name = prior;
        }
        config.folders = old.folders;
        config.searches = old.searches;
        config.labels = old
            .labels
            .into_iter()
            .map(|(key, labels)| {
                (
                    key,
                    Labels {
                        collections: u16::from(labels.collections),
                        tags: labels.tags,
                    },
                )
            })
            .collect();
        config
    }
}

fn read_config<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    use bincode::Options;
    let file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > 4_000_000 {
        return None;
    }
    bincode::DefaultOptions::new()
        .with_limit(4_000_000)
        .reject_trailing_bytes()
        .deserialize_from(file)
        .ok()
}

pub(crate) fn instrument_name(i: usize) -> &'static str {
    [
        "Drum Machine",
        "Sub Bass",
        "Glass Chords",
        "Electric Keys",
        "Studio Acoustic",
        "Analog Rhythm",
        "Analog Pulse",
        "FM Pluck",
        "Dub Organ",
    ][i]
}

pub(crate) fn instrument(i: usize) -> Option<Instrument> {
    Instrument::ALL.get(i).copied()
}

fn sample_tags(name: &str) -> Vec<String> {
    let mut tags = vec!["Audio".into(), "WAV".into()];
    let words = name
        .split(|c: char| !c.is_alphanumeric())
        .map(str::to_lowercase)
        .collect::<Vec<_>>();
    for (tag, tokens) in [
        ("Loop", &["loop", "loops"][..]),
        ("Drums", &["drum", "drums", "kick", "snare", "hat", "perc"]),
        ("Bass", &["bass", "sub", "808"]),
        ("Keys", &["piano", "keys", "chord"]),
        ("Ambient", &["ambient", "texture", "air", "atmos"]),
        ("Vocal", &["vox", "vocal", "voice"]),
    ] {
        if words.iter().any(|word| tokens.contains(&word.as_str())) {
            tags.push(tag.into());
        }
    }
    tags
}

fn plugin_asset(path: PathBuf) -> Asset {
    let mut name = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let mut location = path
        .parent()
        .and_then(Path::file_name)
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let mut tags = vec!["VST3".into(), "Plug-in".into()];
    if let Ok(Some(info)) = vst3_host::discovery::read_module_info(&path) {
        if !info.name.is_empty() {
            name = info.name;
        }
        for class in info
            .classes
            .into_iter()
            .filter(|c| c.category == "Audio Module Class")
        {
            if !class.vendor.is_empty() {
                location = class.vendor;
            }
            for tag in class.sub_categories {
                if !tags.contains(&tag) {
                    tags.push(tag);
                }
            }
        }
    }
    Asset {
        key: AssetKey::Plugin(path),
        name,
        location,
        tags,
    }
}

pub(crate) fn file_asset(path: PathBuf) -> Asset {
    let name = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let location = path
        .parent()
        .and_then(Path::file_name)
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let tags = sample_tags(&name);
    Asset {
        key: AssetKey::File(path),
        name,
        location,
        tags,
    }
}

struct Scan {
    assets: Vec<Asset>,
    warning: Option<String>,
}

fn scan(roots: Vec<PathBuf>) -> Scan {
    let mut pending = roots;
    let mut visited = HashSet::new();
    let mut assets = Vec::new();
    let mut unreadable = 0_usize;
    let mut capped = false;
    while let Some(folder) = pending.pop() {
        let identity = folder.canonicalize().unwrap_or_else(|_| folder.clone());
        if !visited.insert(identity) {
            continue;
        }
        if visited.len() > 100_000 {
            capped = true;
            break;
        }
        let Ok(entries) = std::fs::read_dir(folder) else {
            unreadable += 1;
            continue;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if kind.is_dir() {
                pending.push(path);
            } else if kind.is_file()
                && path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("wav"))
            {
                assets.push(file_asset(path));
                if assets.len() >= MAX_INDEX {
                    capped = true;
                    break;
                }
            }
        }
        if capped {
            break;
        }
    }
    assets.sort_by_cached_key(|asset| (asset.name.to_lowercase(), asset.location.to_lowercase()));
    let warning = if capped {
        Some(format!("Showing the first {MAX_INDEX} indexed WAVs"))
    } else if unreadable > 0 {
        Some(format!("{unreadable} folder(s) unavailable"))
    } else {
        None
    };
    Scan { assets, warning }
}

struct PreviewAudio {
    clip: Clip,
    engine: Option<Engine>,
    instrument: Option<Instrument>,
    gain: f32,
}

impl PreviewAudio {
    fn project(&self, gain: f32) -> Project {
        let mut project = Project::empty();
        project.master = gain;
        let mut track = Track::new("Preview".into(), 0, self.instrument, 1);
        track.gain = 0.0;
        track.regions.push(Region {
            start: 0.0,
            clip: self.clip.clone(),
        });
        project.tracks.push(track);
        project
    }
}

pub(crate) struct Browser {
    pub config: LibraryConfig,
    pub persist_workspace: bool,
    pub query: Query,
    pub selected: Option<AssetKey>,
    pub show_filters: bool,
    pub show_tags: bool,
    pub auto_preview: bool,
    pub show_empty_collections: bool,
    pub preview_gain: f32,
    pub search_focus: bool,
    pub search_before: Option<Query>,
    pub tag_input: String,
    pub label_name: Option<String>,
    pub warning: Option<String>,
    pub result_offset: f32,
    pub result_height: f32,
    pub result_scroll: Option<f32>,
    back: Vec<Query>,
    forward: Vec<Query>,
    index: Vec<Asset>,
    plugins: Vec<Asset>,
    recent: Vec<AssetKey>,
    plug_scan: Option<Receiver<crate::plugin_catalog::Catalog>>,
    pub(crate) plugin_scan_status: String,
    scan: Option<Receiver<Scan>>,
    cached: Option<(Query, u64, Arc<Vec<Asset>>)>,
    embedded_keys: HashMap<AssetKey, AssetKey>,
    audio_fingerprints: HashMap<(usize, u32), (Weak<Vec<[f32; 2]>>, u64)>,
    tags: Vec<String>,
    preview: Option<PreviewAudio>,
    loading: Option<Receiver<Result<Clip, String>>>,
    play_on_load: bool,
}

impl Browser {
    pub fn new(load: bool) -> Self {
        let config = if load {
            load_config()
        } else {
            LibraryConfig::default()
        };
        let mut browser = Self {
            config,
            persist_workspace: load,
            query: Query::default(),
            selected: None,
            show_filters: false,
            show_tags: false,
            auto_preview: load && workspace_value("auto-preview").as_deref() == Some("true"),
            show_empty_collections: load
                && workspace_value("show-empty-collections").as_deref() == Some("true"),
            preview_gain: if load {
                workspace_value("preview-gain")
                    .and_then(|value| value.parse::<f32>().ok())
                    .filter(|value| (-60.0..=0.0).contains(value))
                    .unwrap_or(-14.0)
            } else {
                -14.0
            },
            search_focus: false,
            search_before: None,
            tag_input: String::new(),
            label_name: None,
            warning: None,
            result_offset: 0.0,
            result_height: 0.0,
            result_scroll: None,
            back: Vec::new(),
            forward: Vec::new(),
            index: Vec::new(),
            plugins: Vec::new(),
            recent: Vec::new(),
            plug_scan: None,
            plugin_scan_status: String::new(),
            scan: None,
            cached: None,
            embedded_keys: HashMap::new(),
            audio_fingerprints: HashMap::new(),
            tags: Vec::new(),
            preview: None,
            loading: None,
            play_on_load: false,
        };
        if load {
            browser.start_plugin_scan(false);
        }
        if !browser.config.folders.is_empty() {
            browser.reindex();
        }
        browser
    }

    pub fn rescan_plugins(&mut self) {
        self.start_plugin_scan(true);
    }

    fn start_plugin_scan(&mut self, force: bool) {
        if self.plug_scan.is_some() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(crate::plugin_catalog::scan(force));
        });
        self.plug_scan = Some(receiver);
        self.plugin_scan_status = "Scanning VST3 plug-ins…".into();
    }

    pub fn persist(&mut self) {
        self.cached = None;
        if !self.persist_workspace {
            return;
        }
        use bincode::Options;
        let save = || -> Result<(), crate::project::AnyError> {
            let Some(path) = config_path() else {
                return Ok(());
            };
            let folder = path.parent().unwrap();
            std::fs::create_dir_all(folder)?;
            let mut temp = tempfile::NamedTempFile::new_in(folder)?;
            bincode::DefaultOptions::new()
                .with_limit(4_000_000)
                .serialize_into(temp.as_file_mut(), &self.config)?;
            temp.as_file().sync_all()?;
            temp.persist(path)?;
            Ok(())
        };
        if let Err(error) = save() {
            self.warning = Some(format!("Library settings: {error}"));
        }
    }

    pub fn reindex(&mut self) {
        let roots = self.config.folders.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(scan(roots));
        });
        self.scan = Some(rx);
        self.warning = None;
    }

    pub fn add_folder(&mut self, path: PathBuf) {
        let path = path.canonicalize().unwrap_or(path);
        if self.config.folders.contains(&path) {
            self.navigate(Scope::Folder(path));
            return;
        }
        self.config.folders.push(path.clone());
        self.navigate(Scope::Folder(path));
        self.persist();
        self.reindex();
    }

    pub fn remove_folder(&mut self, path: &Path) {
        self.config.folders.retain(|root| root != path);
        self.navigate(Scope::All);
        self.persist();
        self.reindex();
    }

    pub fn invalidate(&mut self) {
        self.cached = None;
    }

    pub fn checkpoint(&mut self, before: Query) {
        if before != self.query {
            self.result_scroll = Some(0.0);
            self.back.push(before);
            if self.back.len() > 64 {
                self.back.remove(0);
            }
            self.forward.clear();
        }
    }

    pub fn navigate(&mut self, scope: Scope) {
        let before = std::mem::replace(&mut self.query.scope, scope);
        self.checkpoint(Query {
            scope: before,
            ..self.query.clone()
        });
    }

    pub fn can_history(&self, forward: bool) -> bool {
        if forward {
            !self.forward.is_empty()
        } else {
            !self.back.is_empty()
        }
    }

    pub fn history(&mut self, forward: bool) {
        let (from, to) = if forward {
            (&mut self.forward, &mut self.back)
        } else {
            (&mut self.back, &mut self.forward)
        };
        if let Some(next) = from.pop() {
            self.result_scroll = Some(0.0);
            to.push(std::mem::replace(&mut self.query, next));
        }
    }

    pub fn load_label(&mut self, index: usize) {
        if let Some(label) = self.config.searches.get(index) {
            let old = std::mem::replace(&mut self.query, label.query.clone());
            self.checkpoint(old);
        }
    }

    pub fn save_label(&mut self, name: String) {
        let name = name.trim();
        if !name.is_empty() && self.config.searches.len() < 64 {
            self.config.searches.push(SavedSearch {
                name: name.into(),
                query: self.query.clone(),
            });
            self.persist();
        }
    }

    pub fn toggle_collection(&mut self, key: &AssetKey, index: usize) {
        if index < NUM_COLLECTIONS
            && let Some(key) = self.collection_key(key).cloned()
        {
            self.config.labels.entry(key).or_default().collections ^= 1 << index;
            self.persist();
        }
    }

    pub fn collection_key<'a>(&'a self, key: &'a AssetKey) -> Option<&'a AssetKey> {
        if key.persistent() {
            Some(key)
        } else {
            self.embedded_keys.get(key)
        }
    }

    pub fn collection_mask(&self, key: &AssetKey) -> u16 {
        self.collection_key(key)
            .and_then(|key| self.config.labels.get(key))
            .map_or(0, |label| label.collections)
    }

    pub fn visible_collection_mask(&self) -> u16 {
        let global = self
            .config
            .labels
            .iter()
            .filter_map(|(key, label)| key.persistent().then_some(label.collections));
        let embedded = self
            .embedded_keys
            .values()
            .filter_map(|key| self.config.labels.get(key).map(|label| label.collections));
        global.chain(embedded).fold(0, |mask, bits| mask | bits)
    }

    pub fn edit_tag(&mut self, key: &AssetKey, tag: &str, remove: bool) {
        if !key.persistent() {
            return;
        }
        let tag = tag.trim();
        if tag.is_empty() {
            return;
        }
        let labels = self.config.labels.entry(key.clone()).or_default();
        if remove {
            labels.tags.retain(|current| current != tag);
        } else if labels.tags.len() < 24 && !labels.tags.iter().any(|s| s.eq_ignore_ascii_case(tag))
        {
            labels.tags.push(tag.into());
        }
        self.persist();
    }

    pub fn tags(&self) -> &[String] {
        &self.tags
    }

    pub fn remember_asset(&mut self, key: AssetKey) {
        if key.persistent() {
            self.recent.retain(|prior| prior != &key);
            self.recent.insert(0, key);
            self.recent.truncate(32);
            self.invalidate();
        }
    }

    pub fn results(&mut self, project: &Project, revision: u64) -> Arc<Vec<Asset>> {
        if let Some((query, rev, assets)) = &self.cached
            && query == &self.query
            && *rev == revision
        {
            return Arc::clone(assets);
        }
        let mut system = Vec::new();
        for (i, instrument) in Instrument::ALL.into_iter().enumerate() {
            let category = match instrument {
                instrument if instrument.is_drums() => "Drums",
                Instrument::Bass => "Bass",
                _ => "Keys",
            };
            system.push(Asset {
                key: AssetKey::Instrument(i),
                name: instrument_name(i).into(),
                location: "Nouregen Devices".into(),
                tags: vec!["Instrument".into(), "MIDI".into(), category.into()],
            });
        }
        for (i, device) in crate::core_library::DEVICES.iter().enumerate() {
            let mut tags = vec![
                if device.midi {
                    "MIDI Effect"
                } else {
                    "Audio Effect"
                }
                .into(),
                device.family.into(),
            ];
            if device.id == crate::core_library::eq12::KEY {
                tags.push("EQ8".into());
                tags.push("EQ12".into());
            }
            system.push(Asset {
                key: AssetKey::Builtin(i),
                name: device.name.into(),
                location: "Nouregen Devices".into(),
                tags,
            });
        }
        for (i, (name, tag, pack, _)) in crate::core_library::sample_catalog().enumerate() {
            system.push(Asset {
                key: AssetKey::CoreSample(i),
                name: name.into(),
                location: pack.into(),
                tags: vec![
                    "One-shot".into(),
                    tag.into(),
                    pack.into(),
                    "Core Library".into(),
                ],
            });
        }
        let mut seen = HashSet::new();
        self.embedded_keys.clear();
        self.audio_fingerprints
            .retain(|_, (frames, _)| frames.strong_count() > 0);
        for (t, track) in project.tracks.iter().enumerate() {
            let regions = track
                .regions
                .iter()
                .enumerate()
                .map(|(i, r)| (AssetKey::Region(t, i), &r.clip));
            let slots = track
                .slots
                .iter()
                .enumerate()
                .filter_map(|(s, clip)| clip.as_ref().map(|c| (AssetKey::Slot(t, s), c)));
            for (key, clip) in regions.chain(slots) {
                if let Source::Audio { frames, rate } = &clip.source
                    && seen.insert((Arc::as_ptr(frames), *rate))
                {
                    let (_, fingerprint) = self
                        .audio_fingerprints
                        .entry((Arc::as_ptr(frames) as usize, *rate))
                        .or_insert_with(|| {
                            let fingerprint = frames.iter().flatten().fold(
                                0xcbf29ce484222325_u64 ^ u64::from(*rate),
                                |hash, sample| {
                                    (hash ^ u64::from(sample.to_bits())).wrapping_mul(0x100000001b3)
                                },
                            );
                            (Arc::downgrade(frames), fingerprint)
                        });
                    self.embedded_keys
                        .insert(key.clone(), AssetKey::EmbeddedAudio(*fingerprint));
                    system.push(Asset {
                        key,
                        name: clip.name.clone(),
                        location: project.name.clone(),
                        tags: sample_tags(&clip.name),
                    });
                }
            }
        }
        if self.query.scope == Scope::Recent {
            for entry in &self.recent {
                if system
                    .iter()
                    .chain(&self.index)
                    .chain(&self.plugins)
                    .any(|asset| &asset.key == entry)
                {
                    continue;
                }
                match entry {
                    AssetKey::File(path) => system.push(file_asset(path.clone())),
                    AssetKey::Plugin(path) => system.push(plugin_asset(path.clone())),
                    _ => {}
                }
            }
        }
        let tokens = self
            .query
            .text
            .split_whitespace()
            .map(str::to_lowercase)
            .collect::<Vec<_>>();
        let mut tags = HashSet::new();
        let mut results = Vec::new();
        for asset in system.iter().chain(&self.index).chain(&self.plugins) {
            let labels = self.config.labels.get(&asset.key);
            let scope = match &self.query.scope {
                Scope::All => true,
                Scope::Instruments => matches!(asset.key, AssetKey::Instrument(_)),
                Scope::Samples => asset.is_audio(),
                Scope::Core => matches!(
                    asset.key,
                    AssetKey::Builtin(_) | AssetKey::CoreSample(_) | AssetKey::Instrument(_)
                ),
                Scope::AudioEffects => {
                    matches!(asset.key, AssetKey::Builtin(i) if !crate::core_library::DEVICES[i].midi)
                }
                Scope::MidiEffects => {
                    matches!(asset.key, AssetKey::Builtin(i) if crate::core_library::DEVICES[i].midi)
                }
                Scope::Plugins => asset.key.is_plugin(),
                Scope::Recent => self.recent.contains(&asset.key),
                Scope::Project => matches!(asset.key, AssetKey::Region(..) | AssetKey::Slot(..)),
                Scope::Collection(i) => {
                    *i < NUM_COLLECTIONS && self.collection_mask(&asset.key) & (1 << i) != 0
                }
                Scope::Folder(folder) => {
                    matches!(&asset.key, AssetKey::File(path) if path.starts_with(folder))
                }
            };
            if !scope {
                continue;
            }
            let mut tag_list = asset.tags.clone();
            if let Some(label) = labels {
                tag_list.extend(label.tags.iter().cloned());
            }
            tags.extend(tag_list.iter().cloned());
            if !self.query.tags.iter().all(|tag| tag_list.contains(tag)) {
                continue;
            }
            if !tokens.is_empty() {
                let search = format!("{} {} {}", asset.name, asset.location, tag_list.join(" "))
                    .to_lowercase();
                if !tokens.iter().all(|word| search.contains(word)) {
                    continue;
                }
            }
            let mut asset = asset.clone();
            asset.tags = tag_list;
            results.push(asset);
        }
        self.tags = tags.into_iter().collect();
        self.tags.sort_unstable();
        if self.query.scope == Scope::Recent {
            results.sort_by_key(|asset| self.recent.iter().position(|k| k == &asset.key));
        }
        let results = Arc::new(results);
        self.cached = Some((self.query.clone(), revision, Arc::clone(&results)));
        results
    }

    pub fn cue(&mut self, key: &AssetKey, embedded: Option<Clip>, play: bool) {
        self.preview = None;
        self.loading = None;
        self.play_on_load = play;
        if let Some(clip) = embedded {
            self.prepare(clip, None);
        } else if let AssetKey::Instrument(i) = key
            && let Some(instrument) = instrument(*i)
        {
            let clip = crate::project::demo_midi(instrument_name(*i), instrument, 0);
            self.prepare(clip, Some(instrument));
        } else if let AssetKey::File(path) = key {
            let path = path.clone();
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let clip = crate::project::wav(&path, 120.0).map_err(|error| error.to_string());
                let _ = tx.send(clip);
            });
            self.loading = Some(rx);
        }
    }

    fn prepare(&mut self, clip: Clip, instrument: Option<Instrument>) {
        self.preview = Some(PreviewAudio {
            clip,
            engine: None,
            instrument,
            gain: self.preview_gain,
        });
        if self.play_on_load {
            self.play_preview(Some(0.0));
        }
    }

    pub fn has_cue(&self) -> bool {
        self.preview.is_some() || self.loading.is_some()
    }

    pub fn play_preview(&mut self, position: Option<f64>) {
        let Some(preview) = &mut self.preview else {
            self.play_on_load = true;
            return;
        };
        let start = position
            .unwrap_or(0.0)
            .clamp(0.0, (preview.clip.beats - 0.00001).max(0.0));
        if let Some(engine) = &mut preview.engine {
            engine.send(Command::Seek(start));
            engine.send(Command::Play);
            return;
        }
        preview.gain = self.preview_gain;
        let project = preview.project(self.preview_gain);
        match Engine::new(&project) {
            Ok(mut engine) => {
                engine.send(Command::Seek(start));
                engine.send(Command::Play);
                preview.engine = Some(engine);
            }
            Err(error) => self.warning = Some(format!("Preview output: {error}")),
        }
    }

    pub fn stop_preview(&mut self) {
        self.play_on_load = false;
        if let Some(preview) = &mut self.preview {
            preview.engine = None;
        }
    }

    pub fn preview(&self) -> Option<(&Clip, Option<f64>)> {
        let preview = self.preview.as_ref()?;
        Some((
            &preview.clip,
            preview.engine.as_ref().map(|engine| engine.meter.beat()),
        ))
    }

    pub fn indexing(&self) -> bool {
        self.scan.is_some()
    }

    pub fn busy(&self) -> bool {
        self.scan.is_some()
            || self.plug_scan.is_some()
            || self.loading.is_some()
            || self.preview.as_ref().is_some_and(|p| p.engine.is_some())
    }

    pub fn tick(&mut self) {
        if let Some(scan) = self.plug_scan.as_ref().and_then(|rx| match rx.try_recv() {
            Ok(scan) => Some(Some(scan)),
            Err(mpsc::TryRecvError::Disconnected) => Some(None),
            Err(mpsc::TryRecvError::Empty) => None,
        }) {
            self.plug_scan = None;
            if let Some(scan) = scan {
                self.plugins.clear();
                for (path, classes) in scan.bundles {
                    for (index, class) in classes.into_iter().enumerate() {
                        let mut tags = class.tags;
                        tags.extend(["VST3".into(), "Plug-in".into()]);
                        // Keep the original bundle key for the default class so existing collections still resolve.
                        let key = if index == 0 {
                            AssetKey::Plugin(path.clone())
                        } else {
                            AssetKey::PluginClass(path.clone(), class.uid)
                        };
                        self.plugins.push(Asset {
                            key,
                            name: class.name,
                            location: class.vendor,
                            tags,
                        });
                    }
                }
                self.plugins
                    .sort_by_cached_key(|asset| asset.name.to_lowercase());
                self.plugin_scan_status = format!(
                    "{} VST3 classes · {} bundles skipped",
                    self.plugins.len(),
                    scan.failed.len()
                );
                if let Some((path, error)) = scan.failed.first() {
                    let name = path
                        .file_name()
                        .unwrap_or(path.as_os_str())
                        .to_string_lossy();
                    self.plugin_scan_status
                        .push_str(&format!("\n{name} · {error}"));
                }
                self.invalidate();
            } else {
                self.plugin_scan_status = "VST3 scan stopped".into();
            }
        }

        if let Some(scan) = self.scan.as_ref().and_then(|rx| match rx.try_recv() {
            Ok(scan) => Some(scan),
            Err(mpsc::TryRecvError::Disconnected) => Some(Scan {
                assets: Vec::new(),
                warning: Some("Folder scan stopped".into()),
            }),
            Err(mpsc::TryRecvError::Empty) => None,
        }) {
            self.index = scan.assets;
            self.warning = scan.warning;
            self.scan = None;
            self.invalidate();
        }
        if let Some(loaded) = self.loading.as_ref().and_then(|rx| match rx.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("Sample preview stopped".into())),
            Err(mpsc::TryRecvError::Empty) => None,
        }) {
            self.loading = None;
            match loaded {
                Ok(clip) => self.prepare(clip, None),
                Err(error) => self.warning = Some(format!("Preview: {error}")),
            }
        }
        if let Some(preview) = &mut self.preview {
            let project = (preview.gain != self.preview_gain && preview.engine.is_some())
                .then(|| preview.project(self.preview_gain));
            if let Some(engine) = &mut preview.engine {
                if engine.meter.beat() >= preview.clip.beats || engine.meter.failed() {
                    preview.engine = None;
                } else {
                    engine.collect();
                    if let Some(project) = project
                        && engine.update(&project)
                    {
                        preview.gain = self.preview_gain;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_v1_keeps_custom_names_and_labels_when_expanded() {
        let asset = AssetKey::CoreSample(0);
        let old = LibraryConfig {
            folders: vec![PathBuf::from("Samples")],
            collections: std::array::from_fn::<_, 7, _>(|i| format!("Custom {}", i + 1)),
            labels: HashMap::from([(
                asset.clone(),
                Labels {
                    collections: 0b100_0001_u8,
                    tags: vec!["Kick".into()],
                },
            )]),
            searches: Vec::new(),
        };
        use bincode::Options;
        let mut file = tempfile::NamedTempFile::new().unwrap();
        bincode::DefaultOptions::new()
            .serialize_into(file.as_file_mut(), &old)
            .unwrap();
        let restored = read_config::<LibraryConfig<[String; 7], u8>>(file.path()).unwrap();
        let new: LibraryConfig = restored.into();
        assert_eq!(new.folders, old.folders);
        assert_eq!(&new.collections[..7], &old.collections);
        assert_eq!(new.collections[9], "Slate");
        assert_eq!(new.labels[&asset].collections, 0b100_0001);
        assert_eq!(new.labels[&asset].tags, ["Kick"]);
    }

    #[test]
    fn project_audio_collection_follows_the_source_after_tracks_move() {
        let mut browser = Browser::new(false);
        let mut project = Project::demo();
        let results = browser.results(&project, 0);
        let audio = results
            .iter()
            .find(|asset| matches!(asset.key, AssetKey::Region(..)))
            .unwrap();
        browser.toggle_collection(&audio.key, 8);
        project.tracks.reverse();
        browser.navigate(Scope::Collection(8));
        let moved = browser.results(&project, 1);
        assert_eq!(moved.len(), 1);
        assert_eq!(moved[0].name, audio.name);
        assert_ne!(moved[0].key, audio.key);
        assert_eq!(browser.collection_mask(&moved[0].key), 1 << 8);
    }

    #[test]
    fn indexing_search_filters_and_collections_resolve_the_same_asset() {
        let directory = tempfile::tempdir().unwrap();
        let folder = directory.path().join("Vinyl pack");
        std::fs::create_dir(&folder).unwrap();
        let kick = folder.join("Warm Kick Loop.WAV");
        let pad = folder.join("Warm Atmos.wav");
        std::fs::write(&kick, []).unwrap();
        std::fs::write(&pad, []).unwrap();
        std::fs::write(folder.join("Artwork.png"), []).unwrap();
        let mut browser = Browser::new(false);
        browser.index = scan(vec![folder.clone()]).assets;
        assert_eq!(browser.index.len(), 2);
        browser.navigate(Scope::Folder(folder));
        browser.query.text = "warm drums".into();
        browser.query.tags = vec!["Loop".into()];
        let project = Project::empty();
        let hits = browser.results(&project, 0);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].key, AssetKey::File(kick.clone()));
        browser.config.labels.insert(
            AssetKey::File(kick.clone()),
            Labels {
                collections: 1 << 4,
                tags: vec!["Analog".into()],
            },
        );
        browser.invalidate();
        browser.query = Query {
            scope: Scope::Collection(4),
            text: "analog".into(),
            tags: Vec::new(),
        };
        assert_eq!(browser.results(&project, 0)[0].key, AssetKey::File(kick));
    }

    #[test]
    fn instruments_prepare_audition_with_their_own_synthesis() {
        let mut browser = Browser::new(false);
        browser.cue(&AssetKey::Instrument(1), None, false);
        let preview = browser.preview.as_ref().unwrap();
        assert_eq!(
            preview.project(-14.0).tracks[0].instrument,
            Some(Instrument::Bass)
        );
        assert!(matches!(preview.clip.source, Source::Midi(_)));
        assert!(preview.engine.is_none());
    }
}
