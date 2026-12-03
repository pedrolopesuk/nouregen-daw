use bincode::Options;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant, SystemTime},
};

const PROBE_ARG: &str = "--tandem-vst3-probe";
const MAX_PROBE_BYTES: u64 = 1_000_000;
const MAX_CACHE_BYTES: u64 = 8_000_000;

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct Class {
    pub uid: String,
    pub name: String,
    pub vendor: String,
    pub tags: Vec<String>,
}

#[derive(Deserialize, Serialize)]
struct CachedBundle {
    fingerprint: u64,
    classes: Vec<Class>,
}

pub(crate) struct Catalog {
    pub bundles: Vec<(PathBuf, Vec<Class>)>,
    pub failed: Vec<(PathBuf, String)>,
}

pub(crate) fn handle_probe() -> bool {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new(PROBE_ARG)) {
        return false;
    }
    let result = (|| -> Result<(), crate::project::AnyError> {
        let path = PathBuf::from(args.next().ok_or("Missing VST3 bundle")?);
        let output = PathBuf::from(args.next().ok_or("Missing probe output path")?);
        let plugin = vst3_host::discovery::get_detailed_plugin_info(&path)?;
        let mut classes: Vec<_> = plugin
            .classes
            .into_iter()
            .filter(|class| class.category == "Audio Module Class")
            .map(|class| {
                let metadata = plugin.module_info.as_ref().and_then(|bundle| {
                    bundle
                        .classes
                        .iter()
                        .find(|item| item.class_id.eq_ignore_ascii_case(&class.class_id))
                });
                Class {
                    uid: class.class_id,
                    name: class.name,
                    vendor: metadata
                        .map(|item| &item.vendor)
                        .filter(|vendor| !vendor.is_empty())
                        .unwrap_or(&plugin.factory.vendor)
                        .clone(),
                    tags: metadata.map_or_else(Vec::new, |item| item.sub_categories.clone()),
                }
            })
            .collect();
        if classes.is_empty() {
            return Err("No VST3 audio classes".into());
        }
        if let Some(index) = classes
            .iter()
            .position(|class| class.uid.eq_ignore_ascii_case(&plugin.info.uid))
        {
            classes.swap(0, index);
        }
        bincode::DefaultOptions::new()
            .with_limit(MAX_PROBE_BYTES)
            .serialize_into(fs::File::create(output)?, &classes)?;
        Ok(())
    })();
    if result.is_err() {
        std::process::exit(1);
    }
    true
}

fn probe(executable: &Path, path: &Path) -> Result<Vec<Class>, crate::project::AnyError> {
    let scratch = tempfile::tempdir()?;
    let result = scratch.path().join("classes");
    let mut command = Command::new(executable);
    command
        .arg(PROBE_ARG)
        .arg(path)
        .arg(&result)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let mut child = command.spawn()?;
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(status)) => return Err(format!("VST3 probe exited with {status}").into()),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            result => {
                let _ = child.kill();
                let _ = child.wait();
                result?;
                return Err("VST3 probe timed out".into());
            }
        }
    }
    read_limited(&result, MAX_PROBE_BYTES).ok_or_else(|| "Invalid VST3 probe output".into())
}

fn read_limited<T: serde::de::DeserializeOwned>(path: &Path, limit: u64) -> Option<T> {
    let file = fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > limit {
        return None;
    }
    bincode::DefaultOptions::new()
        .with_limit(limit)
        .reject_trailing_bytes()
        .deserialize_from(file)
        .ok()
}

fn fingerprint(path: &Path, depth: u8) -> u64 {
    let Ok(details) = fs::symlink_metadata(path) else {
        return 0;
    };
    let stamp = details
        .modified()
        .ok()
        .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map_or(0, |time| time.as_nanos() as u64);
    let own = stamp.rotate_left(17) ^ details.len();
    if depth == 0 || !details.is_dir() {
        return own;
    }
    fs::read_dir(path)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .fold(own, |sum, entry| {
            sum.wrapping_add(fingerprint(&entry.path(), depth - 1).wrapping_mul(0x9e3779b97f4a7c15))
        })
}

pub(crate) fn scan(force: bool) -> Catalog {
    let path = crate::browser::workspace_file("vst3-catalog-v1.bin");
    let mut previous: HashMap<PathBuf, CachedBundle> = path
        .as_ref()
        .filter(|_| !force)
        .and_then(|path| read_limited(path, MAX_CACHE_BYTES))
        .unwrap_or_default();
    let mut cache = HashMap::new();
    let mut catalog = Catalog {
        bundles: Vec::new(),
        failed: Vec::new(),
    };
    let Ok(executable) = std::env::current_exe() else {
        return catalog;
    };
    for bundle in crate::effects::discover() {
        let stamp = fingerprint(&bundle, 5);
        let result = previous
            .remove(&bundle)
            .filter(|record| record.fingerprint == stamp)
            .map_or_else(|| probe(&executable, &bundle), |record| Ok(record.classes));
        match result {
            Ok(classes) => {
                cache.insert(
                    bundle.clone(),
                    CachedBundle {
                        fingerprint: stamp,
                        classes: classes.clone(),
                    },
                );
                catalog.bundles.push((bundle, classes));
            }
            Err(error) => catalog.failed.push((bundle, error.to_string())),
        }
    }
    if let Some(path) = path
        && let Some(folder) = path.parent()
    {
        let _ = fs::create_dir_all(folder);
        if let Ok(mut temp) = tempfile::NamedTempFile::new_in(folder)
            && bincode::DefaultOptions::new()
                .with_limit(MAX_CACHE_BYTES)
                .serialize_into(temp.as_file_mut(), &cache)
                .is_ok()
        {
            let _ = temp.persist(path);
        }
    }
    catalog
}
