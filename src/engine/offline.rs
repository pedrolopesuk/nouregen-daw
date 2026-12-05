//! Offline source batches are independent across tracks. The ordered graph
//! consumes them at the same DSP block boundaries as the reference renderer.
use super::*;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{BufReader, BufWriter, Read, Write},
    sync::{Mutex, RwLock, atomic::AtomicUsize, mpsc},
    time::{Duration, Instant},
};

#[derive(Clone, Copy)]
pub(crate) struct ExportOptions {
    pub mode: Mode,
    pub rate: u32,
    pub processing_rate: Option<u32>,
    pub bits: u16,
    pub dither: bool,
    pub flac: bool,
    pub stems: bool,
    pub preferences: Preferences,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            mode: Mode::Automatic,
            rate: EXPORT_RATE,
            processing_rate: None,
            bits: 24,
            dither: false,
            flac: false,
            stems: false,
            preferences: Preferences::default(),
        }
    }
}

#[derive(Default)]
pub(crate) struct Progress {
    pub cancel: AtomicBool,
    pub frames: AtomicUsize,
    pub total: AtomicUsize,
    pub cached: AtomicBool,
    pub completed_outputs: AtomicUsize,
    pub total_outputs: AtomicUsize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Mode {
    #[default]
    Automatic,
    Full,
    RealTime,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct Preferences {
    pub parallel: bool,
    pub workers: usize,
    pub batch: usize,
    pub silence: bool,
    pub temporal: bool,
    pub encoding: bool,
    pub cache: bool,
    pub persistent: bool,
    pub cache_mib: u32,
    pub background: bool,
    pub background_on_battery: bool,
    pub background_mib: u32,
    pub background_workers: usize,
    pub background_during_playback: bool,
    pub background_during_recording: bool,
    pub plugin_fallback: bool,
    pub bounce: BounceOptions,
    pub bounce_dialog: bool,
    pub bounce_select: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            parallel: true,
            workers: 0,
            batch: 0,
            silence: true,
            temporal: true,
            encoding: true,
            cache: true,
            persistent: true,
            cache_mib: 0,
            background: true,
            background_on_battery: false,
            background_mib: 0,
            background_workers: 0,
            background_during_playback: false,
            background_during_recording: false,
            plugin_fallback: true,
            bounce: BounceOptions::default(),
            bounce_dialog: true,
            bounce_select: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) enum BounceScope {
    Instrument,
    #[default]
    PreFader,
    PostFader,
    Custom(usize),
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) enum Tail {
    None,
    #[default]
    Automatic,
    Fixed(u8),
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct BounceOptions {
    pub scope: BounceScope,
    pub tail: Tail,
    pub disable_source: bool,
    pub automation: bool,
    pub normalize: bool,
    pub reuse_cache: bool,
    pub automatic_tail_limit: u8,
}

impl Default for BounceOptions {
    fn default() -> Self {
        Self {
            scope: BounceScope::PreFader,
            tail: Tail::Automatic,
            disable_source: true,
            automation: true,
            normalize: false,
            reuse_cache: true,
            automatic_tail_limit: 12,
        }
    }
}

pub(crate) struct Bounced {
    pub source: usize,
    pub track: crate::project::Track,
    pub downstream: Vec<effects::Effect>,
    pub automation: crate::project::Automation,
    pub selection_end: f64,
}

pub(crate) fn consolidation_rate(clips: &[&crate::project::Region]) -> Option<u32> {
    clips
        .first()
        .and_then(|region| match &region.clip.source {
            Source::Audio { rate, .. } => Some(*rate),
            _ => None,
        })
        .filter(|&rate| {
            clips.iter().all(
                |r| matches!(&r.clip.source, Source::Audio { rate: value, .. } if *value == rate),
            )
        })
}

pub(crate) fn consolidate_audio(
    clips: &[&crate::project::Region],
    start: f64,
    length: f64,
    tempo: f64,
    fallback_rate: u32,
) -> Result<Source, &'static str> {
    let common_rate = consolidation_rate(clips);
    let rate = common_rate.unwrap_or(fallback_rate);
    let frames_per_beat = f64::from(rate) * 60.0 / tempo;
    let count = (length * frames_per_beat).ceil() as usize;
    if count > 16_000_000 {
        return Err("Consolidation exceeds the audio render size limit");
    }
    let mut samples = vec![[0.0; 2]; count];
    let grid = |value: f64| (value.round() - value).abs() <= 1e-8;
    let exact = clips
        .windows(2)
        .all(|pair| pair[0].start + pair[0].clip.beats <= pair[1].start)
        && common_rate.is_some()
        && clips.iter().all(|r| {
            let clip = &r.clip;
            clip.audio.speed == 1.0
                && clip.audio.gain == 1.0
                && clip.fade_left() == 0.0
                && clip.fade_right() == 0.0
                && grid((r.start - start) * frames_per_beat)
                && grid((r.start + clip.beats - start) * frames_per_beat)
                && grid(clip.offset * f64::from(rate))
        });
    if exact {
        for r in clips.iter().filter(|r| r.clip.enabled) {
            let Source::Audio { frames, .. } = &r.clip.source else {
                continue;
            };
            let dest_start = ((r.start - start) * frames_per_beat).round().max(0.0) as usize;
            let dest_end =
                (((r.start + r.clip.beats - start) * frames_per_beat).round() as usize).min(count);
            let source_start = (r.clip.offset * f64::from(rate)
                + (start - r.start).max(0.0) * frames_per_beat)
                .round() as usize;
            let available = dest_end
                .saturating_sub(dest_start)
                .min(frames.len().saturating_sub(source_start));
            if available > 0 {
                samples[dest_start..dest_start + available]
                    .copy_from_slice(&frames[source_start..source_start + available]);
            }
        }
    } else {
        let mut next = 0;
        for (index, audio) in samples.iter_mut().enumerate() {
            let beat = start + index as f64 / frames_per_beat;
            while clips.get(next).is_some_and(|region| region.start <= beat) {
                next += 1;
            }
            if let Some(region) = clips[..next]
                .iter()
                .rev()
                .find(|r| beat - r.start < r.clip.beats)
                && region.clip.enabled
            {
                *audio = render_clip(&region.clip, None, beat - region.start, tempo);
            }
        }
    }
    Ok(Source::Audio {
        frames: Arc::new(samples),
        rate,
    })
}

pub(crate) fn bounce(
    project: Project,
    span: crate::arranger::Span,
    options: BounceOptions,
    preferences: Preferences,
    progress: &Progress,
) -> Result<Vec<Bounced>, AnyError> {
    let (start, end) = span.bounds();
    let sources: Vec<_> =
        span.tracks()
            .filter(|&i| {
                project.tracks[i].regions.iter().any(|region| {
                    region.clip.enabled && crate::arranger::overlap(region, start, end)
                })
            })
            .collect();
    if sources.is_empty() {
        return Err("Select an Arrangement region with audio or MIDI".into());
    }
    if project.tracks.len() + sources.len() > MAX_TRACKS {
        return Err("There is no room for the bounced tracks".into());
    }
    let rate = EXPORT_RATE;
    let frames_per_beat = f64::from(rate) * 60.0 / project.tempo;
    let skip = (start * frames_per_beat).round() as usize;
    let nominal = ((end * frames_per_beat).round() as usize).saturating_sub(skip);
    let tail_seconds = match options.tail {
        Tail::None => 0,
        Tail::Automatic => u32::from(options.automatic_tail_limit.clamp(1, 60)),
        Tail::Fixed(seconds) => u32::from(seconds.min(60)),
    };
    let tail_frames = (tail_seconds * rate) as usize;
    if (nominal + tail_frames).saturating_mul(sources.len()) > 16_000_000 {
        return Err("Bounce exceeds the 128 MiB audio buffer limit".into());
    }
    let total = ((end + f64::from(tail_seconds) * project.tempo / 60.0).min(MAX_BEAT)
        * frames_per_beat)
        .round() as usize;
    progress.total.store(total * sources.len(), Relaxed);
    let mut result = Vec::new();
    for (job, source) in sources.into_iter().enumerate() {
        check_cancel(progress)?;
        let mut isolated = Project::empty();
        isolated.tempo = project.tempo;
        isolated.master = 0.0;
        let original = &project.tracks[source];
        let mut render_track = original.clone();
        render_track.mute = false;
        render_track.solo = false;
        render_track.regions.retain(|region| region.start < end);
        let post_fader = options.scope == BounceScope::PostFader;
        let mixer = project.automation.get(source).cloned().unwrap_or_default();
        if post_fader {
            if options.automation {
                isolated.automation.push(mixer.clone());
            }
        } else {
            render_track.gain = 0.0;
            render_track.pan = 0.0;
        }
        isolated.tracks.push(render_track);
        let mut downstream = Vec::new();
        let mut chain_index = 0;
        for effect in project
            .effects
            .iter()
            .filter(|effect| effect.target == source)
        {
            let utility = crate::channel_strip::is_utility(effect);
            let midi = crate::core_library::identify(effect).is_some_and(|device| device.midi);
            let commit = midi
                || match options.scope {
                    BounceScope::Instrument => false,
                    BounceScope::PreFader | BounceScope::PostFader => true,
                    BounceScope::Custom(limit) => utility || chain_index < limit,
                };
            let mut effect = effect.clone();
            if commit {
                effect.target = 0;
                if !options.automation {
                    effect.automation.clear();
                }
                isolated.effects.push(effect);
            } else {
                downstream.push(effect);
            }
            if !utility && !midi {
                chain_index += 1;
            }
        }
        let mut audio = Vec::with_capacity(total - skip);
        let options_for_render = ExportOptions {
            rate,
            preferences: Preferences {
                cache: preferences.cache && options.reuse_cache,
                ..preferences
            },
            ..ExportOptions::default()
        };
        render_window(
            isolated,
            Window {
                start: skip,
                end: total,
                source_end: Some(skip + nominal),
            },
            options_for_render,
            progress,
            job * total,
            |frames| {
                audio.extend_from_slice(frames);
                Ok(())
            },
        )?;
        if options.tail == Tail::Automatic {
            // Look across the entire bounded tail so delayed echoes can cross silent gaps.
            let last = audio[nominal.min(audio.len())..]
                .iter()
                .rposition(|frame| frame.iter().any(|sample| sample.abs() > 1e-5));
            let keep = last.map_or(nominal, |last| nominal + last + 1);
            audio.truncate(keep);
        }
        if options.normalize {
            let peak = audio.iter().flatten().map(|x| x.abs()).fold(0.0, f32::max);
            if peak > 0.0 {
                for sample in audio.iter_mut().flatten() {
                    *sample /= peak;
                }
            }
        }
        let name = format!("{} Bounce", original.name);
        let length = (end - start + audio.len().saturating_sub(nominal) as f64 / frames_per_beat)
            .min(MAX_BEAT - start);
        let mut track =
            crate::project::Track::new(name.clone(), original.color, None, project.scenes.len());
        track.gain = if post_fader { 0.0 } else { original.gain };
        track.pan = if post_fader { 0.0 } else { original.pan };
        track.regions.push(crate::project::Region {
            start,
            clip: Clip::new(
                name,
                length,
                Source::Audio {
                    frames: Arc::new(audio),
                    rate,
                },
            ),
        });
        result.push(Bounced {
            source,
            track,
            downstream,
            automation: if post_fader {
                Default::default()
            } else {
                mixer
            },
            selection_end: end,
        });
    }
    Ok(result)
}

impl Preferences {
    pub(crate) fn load() -> Self {
        crate::browser::workspace_value("render-preferences")
            .and_then(|value| serde_json::from_str(&value).ok())
            .unwrap_or_default()
    }

    pub(crate) fn save(self) {
        if let Ok(value) = serde_json::to_string(&self) {
            crate::browser::save_workspace_value("render-preferences", &value);
        }
    }

    fn batch_frames(self, tracks: usize) -> usize {
        if self.batch == 0 {
            if tracks >= 8 { 8192 } else { 4096 }
        } else {
            self.batch.clamp(BLOCK, 32_768).next_multiple_of(BLOCK)
        }
    }

    fn workers(self, tracks: usize) -> usize {
        let hardware = std::thread::available_parallelism().map_or(1, |count| count.get());
        let count = if self.workers == 0 {
            hardware.saturating_sub(1).max(1).min(12)
        } else {
            self.workers
        };
        if self.parallel {
            count.clamp(1, 32).min(tracks.max(1))
        } else {
            1
        }
    }
}

const CACHE_VERSION: &[u8] = b"nouregen-lossless-f32-v1";
const IO_BLOCK: usize = 8192;

pub(crate) fn cache_directory() -> Option<PathBuf> {
    let base = crate::browser::workspace_value("render-cache-directory")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| crate::browser::workspace_file("render-cache"))?;
    Some(base.join("nouregen-f32-v1"))
}

fn cache_files(path: &Path) -> impl Iterator<Item = (PathBuf, fs::Metadata)> {
    fs::read_dir(path)
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let name = entry.file_name();
            let name = name.to_str()?.strip_suffix(".pcm")?;
            if name.len() != 64 || !name.bytes().all(|c| c.is_ascii_hexdigit()) {
                return None;
            }
            let meta = fs::symlink_metadata(entry.path()).ok()?;
            if !meta.file_type().is_file() {
                return None;
            }
            open_cache(&entry.path())?;
            Some((entry.path(), meta))
        })
}

fn open_cache(path: &Path) -> Option<fs::File> {
    let mut file = fs::File::open(path).ok()?;
    let mut marker = [0_u8; CACHE_VERSION.len()];
    file.read_exact(&mut marker).ok()?;
    (marker == CACHE_VERSION).then_some(file)
}

pub(crate) fn cache_size() -> u64 {
    cache_directory().map_or(0, |path| {
        cache_files(&path).map(|(_, meta)| meta.len()).sum()
    })
}

pub(crate) fn clear_cache() {
    if let Some(path) = cache_directory() {
        for (file, _) in cache_files(&path) {
            let _ = fs::remove_file(file);
        }
    }
}

fn prune_cache(path: &Path, limit: u64, protected: &Path) {
    let mut files: Vec<_> = cache_files(path).collect();
    files.sort_by_key(|(_, meta)| meta.modified().ok());
    let mut size = files.iter().map(|(_, meta)| meta.len()).sum::<u64>();
    for (file, meta) in files {
        if size <= limit {
            break;
        }
        if file != protected && fs::remove_file(file).is_ok() {
            size = size.saturating_sub(meta.len());
        }
    }
}

struct Digest(ring::digest::Context);
impl Write for Digest {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

type SourceDigest = (std::sync::Weak<Vec<[f32; 2]>>, ring::digest::Digest);

fn source_digest(source: &Arc<Vec<[f32; 2]>>, cancel: &AtomicBool) -> Option<ring::digest::Digest> {
    static SOURCES: Mutex<Vec<SourceDigest>> = Mutex::new(Vec::new());
    let key = Arc::downgrade(source);
    if let Some((_, digest)) = SOURCES
        .lock()
        .ok()?
        .iter()
        .find(|(weak, _)| weak.ptr_eq(&key))
    {
        return Some(*digest);
    }
    let mut digest = ring::digest::Context::new(&ring::digest::SHA256);
    let mut bytes = [0; 8192];
    for chunk in source.chunks(bytes.len() / 8) {
        if cancel.load(Relaxed) {
            return None;
        }
        for (bytes, frame) in bytes.chunks_exact_mut(8).zip(chunk) {
            bytes[..4].copy_from_slice(&frame[0].to_le_bytes());
            bytes[4..].copy_from_slice(&frame[1].to_le_bytes());
        }
        digest.update(&bytes[..chunk.len() * 8]);
    }
    let digest = digest.finish();
    let mut sources = SOURCES.lock().ok()?;
    sources.retain(|(weak, _)| weak.strong_count() > 0);
    if sources.len() >= 64 {
        sources.remove(0);
    }
    sources.push((key, digest));
    Some(digest)
}

fn cache_target(
    project: &Project,
    window: Window,
    options: ExportOptions,
    cancel: &AtomicBool,
) -> Option<(PathBuf, u64)> {
    if options.mode != Mode::Automatic
        || !options.preferences.cache
        || project
            .effects
            .iter()
            .any(|effect| !effect.path.as_os_str().is_empty())
    {
        return None;
    }
    let limit = u64::from(if options.preferences.cache_mib == 0 {
        1024
    } else {
        options.preferences.cache_mib
    }) * 1024
        * 1024;
    if (window.end - window.start) as u64 * 8 + CACHE_VERSION.len() as u64 > limit {
        return None;
    }
    let mut hash = Digest(ring::digest::Context::new(&ring::digest::SHA256));
    hash.0.update(CACHE_VERSION);
    static BUILD: std::sync::OnceLock<Option<ring::digest::Digest>> = std::sync::OnceLock::new();
    hash.0.update(
        BUILD
            .get_or_init(|| {
                let mut file = fs::File::open(std::env::current_exe().ok()?).ok()?;
                let mut digest = Digest(ring::digest::Context::new(&ring::digest::SHA256));
                std::io::copy(&mut file, &mut digest).ok()?;
                Some(digest.0.finish())
            })
            .as_ref()?
            .as_ref(),
    );
    bincode::serialize_into(
        &mut hash,
        &(
            options.rate,
            options.processing_rate.unwrap_or(options.rate),
            window.start as u64,
            window.end as u64,
            window.source_end.map(|end| end as u64),
            project.tempo,
            project.master,
            &project.automation,
        ),
    )
    .ok()?;
    bincode::serialize_into(&mut hash, &project.tracks.len()).ok()?;
    for track in &project.tracks {
        if cancel.load(Relaxed) {
            return None;
        }
        bincode::serialize_into(
            &mut hash,
            &(
                track.instrument,
                track.gain,
                track.pan,
                track.mute,
                track.solo,
            ),
        )
        .ok()?;
        bincode::serialize_into(&mut hash, &track.regions.len()).ok()?;
        for region in &track.regions {
            let clip = &region.clip;
            bincode::serialize_into(
                &mut hash,
                &(
                    region.start,
                    clip.beats,
                    clip.offset,
                    clip.enabled,
                    clip.fade_in,
                    clip.fade_out,
                    clip.fade_in_elapsed,
                    clip.fade_out_elapsed,
                    clip.fade_shape,
                    clip.audio,
                ),
            )
            .ok()?;
            match &clip.source {
                Source::Audio { rate, frames } => {
                    bincode::serialize_into(&mut hash, &(0_u8, rate, frames.len())).ok()?;
                    hash.0.update(source_digest(frames, cancel)?.as_ref());
                }
                Source::Midi(notes) => bincode::serialize_into(&mut hash, &(1_u8, notes)).ok()?,
            }
        }
    }
    bincode::serialize_into(&mut hash, &project.effects).ok()?;
    for effect in &project.effects {
        bincode::serialize_into(&mut hash, &effect.automation).ok()?;
    }
    let digest = hash.0.finish();
    let key: String = digest
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let directory = if options.preferences.persistent {
        cache_directory()?
    } else {
        static SESSION: std::sync::OnceLock<Option<tempfile::TempDir>> = std::sync::OnceLock::new();
        SESSION
            .get_or_init(|| tempfile::tempdir().ok())
            .as_ref()?
            .path()
            .to_owned()
    };
    Some((directory.join(format!("{key}.pcm")), limit))
}

pub(crate) fn on_battery() -> bool {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct Power {
            ac: u8,
            flags: u8,
            level: u8,
            saver: u8,
            seconds: u32,
            full_seconds: u32,
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetSystemPowerStatus(status: *mut Power) -> i32;
        }
        let mut status = std::mem::MaybeUninit::uninit();
        // Windows initializes the entire SYSTEM_POWER_STATUS on success.
        unsafe { GetSystemPowerStatus(status.as_mut_ptr()) != 0 && status.assume_init().ac == 0 }
    }
    #[cfg(not(windows))]
    false
}

pub(crate) fn realtime_plugins() -> Vec<String> {
    crate::browser::workspace_value("render-realtime-plugins")
        .and_then(|value| serde_json::from_str(&value).ok())
        .unwrap_or_default()
}

pub(crate) fn warm(
    project: Project,
    preferences: Preferences,
    progress: &Progress,
) -> Result<(), AnyError> {
    if !preferences.cache
        || project
            .effects
            .iter()
            .any(|effect| !effect.path.as_os_str().is_empty())
    {
        return Ok(());
    }
    let duration = project.end() * 60.0 / project.tempo;
    if duration <= 0.0 || duration > 600.0 {
        return Ok(());
    }
    let budget = if preferences.background_mib == 0 {
        32
    } else {
        preferences.background_mib
    };
    let tracks = project.tracks.len().max(1);
    let capacity = (budget as usize * 1024 * 1024
        / (size_of::<Tap>() * tracks + size_of::<Position>()))
    .clamp(BLOCK, 8192)
    .div_euclid(BLOCK)
        * BLOCK;
    let preferences = Preferences {
        workers: if preferences.background_workers == 0 {
            1
        } else {
            preferences.background_workers.min(8)
        },
        batch: capacity,
        ..preferences
    };
    let _ = lower_thread_priority();
    export_frames(
        project,
        0,
        (duration * f64::from(EXPORT_RATE)).round() as usize,
        ExportOptions {
            preferences,
            ..ExportOptions::default()
        },
        progress,
        |_| Ok(()),
    )
}

fn lower_thread_priority() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
        };
        // The pseudo-handle always refers to the calling worker.
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) != 0 }
    }
    #[cfg(not(windows))]
    false
}

fn check_cancel(progress: &Progress) -> Result<(), AnyError> {
    if progress.cancel.load(Relaxed) {
        Err("Rendering cancelled".into())
    } else {
        Ok(())
    }
}

fn export_frames(
    project: Project,
    skip: usize,
    end: usize,
    options: ExportOptions,
    progress: &Progress,
    consume: impl FnMut(&[[f32; 2]]) -> Result<(), AnyError>,
) -> Result<(), AnyError> {
    progress.total.store(end, Relaxed);
    render_window(
        project,
        Window {
            start: skip,
            end,
            source_end: None,
        },
        options,
        progress,
        0,
        consume,
    )
}

#[derive(Clone, Copy)]
struct Window {
    start: usize,
    end: usize,
    source_end: Option<usize>,
}

fn render_window(
    project: Project,
    window: Window,
    options: ExportOptions,
    progress: &Progress,
    completed_frames: usize,
    mut consume: impl FnMut(&[[f32; 2]]) -> Result<(), AnyError>,
) -> Result<(), AnyError> {
    let Window {
        start: mut skip,
        end,
        source_end,
    } = window;
    let length = end - skip;
    check_cancel(progress)?;
    let target = cache_target(&project, window, options, &progress.cancel);
    if let Some((path, _)) = &target
        && fs::symlink_metadata(path).is_ok_and(|meta| {
            meta.file_type().is_file()
                && meta.len() == length as u64 * 8 + CACHE_VERSION.len() as u64
        })
        && let Some(file) = open_cache(path)
    {
        let _ = file.set_modified(std::time::SystemTime::now());
        progress.cached.store(true, Relaxed);
        let mut reader = BufReader::new(file);
        let mut bytes = vec![0; IO_BLOCK * 8];
        let mut audio = vec![[0.0; 2]; IO_BLOCK];
        for start in (0..length).step_by(IO_BLOCK) {
            check_cancel(progress)?;
            let count = IO_BLOCK.min(length - start);
            reader.read_exact(&mut bytes[..count * 8])?;
            for (frame, bytes) in audio.iter_mut().zip(bytes[..count * 8].chunks_exact(8)) {
                *frame = [
                    f32::from_le_bytes(bytes[..4].try_into().unwrap()),
                    f32::from_le_bytes(bytes[4..].try_into().unwrap()),
                ];
            }
            consume(&audio[..count])?;
            progress
                .frames
                .store(completed_frames + skip + start + count, Relaxed);
        }
        return Ok(());
    }
    let mut cached = target.as_ref().and_then(|(path, _)| {
        let dir = path.parent()?;
        fs::create_dir_all(dir).ok()?;
        let mut file = BufWriter::new(tempfile::NamedTempFile::new_in(dir).ok()?);
        file.write_all(CACHE_VERSION).ok()?;
        Some(file)
    });
    let mut count = 0;
    let mut emit = |frames: &[[f32; 2]]| -> Result<(), AnyError> {
        let offset = skip.min(frames.len());
        skip -= offset;
        let audio = &frames[offset..];
        if let Some(cache) = &mut cached {
            let written = audio
                .iter()
                .flatten()
                .try_for_each(|sample| cache.write_all(&sample.to_le_bytes()));
            if written.is_err() {
                cached = None;
            }
        }
        consume(audio)?;
        count += frames.len();
        progress.frames.store(completed_frames + count, Relaxed);
        Ok(())
    };
    let rate = options.processing_rate.unwrap_or(options.rate);
    let mut conversion = (rate != options.rate).then(|| Resampler::new(rate, options.rate, end));
    let processing_frames = conversion.as_ref().map_or(end, Resampler::input_frames);
    run_config(
        project,
        processing_frames,
        rate,
        options.preferences,
        options.mode,
        Some(&progress.cancel),
        source_end,
        |frames, levels, _| {
            if levels.invalid_master_samples > 0 {
                return Err("The mix produced non-finite audio".into());
            }
            if let Some(conversion) = &mut conversion {
                conversion.push(frames, &mut emit)
            } else {
                emit(frames)
            }
        },
    )?;
    if count != end {
        return Err("Renderer returned an incomplete sample range".into());
    }
    check_cancel(progress)?;
    if let (Some(cache), Some((path, limit))) = (cached, target)
        && let Ok(file) = cache.into_inner()
        && file.persist_noclobber(&path).is_ok()
    {
        prune_cache(path.parent().unwrap(), limit, &path);
    }
    Ok(())
}

pub(super) fn write_export(
    project: Project,
    path: &Path,
    skip: usize,
    end: usize,
    options: ExportOptions,
    progress: &Progress,
) -> Result<(), AnyError> {
    if options.flac {
        return write_flac(project, path, skip, end, options, progress);
    }
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: options.rate,
        bits_per_sample: options.bits,
        sample_format: if options.bits == 32 {
            hound::SampleFormat::Float
        } else {
            hound::SampleFormat::Int
        },
    };
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
    {
        let mut writer = hound::WavWriter::new(BufWriter::new(temp.as_file_mut()), spec)?;
        let mut quantize = quantizer(options);
        let encode = |audio: &[[f32; 2]]| -> Result<(), AnyError> {
            for &sample in audio.iter().flatten() {
                if options.bits == 32 {
                    writer.write_sample(sample)?;
                } else {
                    writer.write_sample(quantize(sample))?;
                }
            }
            Ok(())
        };
        encode_pipeline(project, skip, end, options, progress, encode)?;
        writer.finalize()?;
    }
    check_cancel(progress)?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(())
}

fn quantizer(options: ExportOptions) -> impl FnMut(f32) -> i32 {
    let scale = f64::from((1_i32 << (options.bits.min(24) - 1)) - 1);
    let mut seed = 0x64ee_1913_u32;
    move |sample| {
        if options.dither {
            let mut random = || {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                f64::from(seed) / 4294967296.0
            };
            (f64::from(sample) * scale + random() - random())
                .round()
                .clamp(-scale - 1.0, scale) as i32
        } else {
            (sample * scale as f32).round() as i32
        }
    }
}

fn encode_pipeline(
    project: Project,
    skip: usize,
    end: usize,
    options: ExportOptions,
    progress: &Progress,
    mut encode: impl FnMut(&[[f32; 2]]) -> Result<(), AnyError> + Send,
) -> Result<(), AnyError> {
    if options.preferences.encoding && options.mode != Mode::RealTime {
        std::thread::scope(|scope| -> Result<(), AnyError> {
            let (send, receive) = mpsc::sync_channel::<Vec<[f32; 2]>>(3);
            let writer = scope.spawn(move || -> Result<(), String> {
                while let Ok(audio) = receive.recv() {
                    encode(&audio).map_err(|error| error.to_string())?;
                }
                Ok(())
            });
            let mut batch = Vec::with_capacity(IO_BLOCK);
            let result = export_frames(project, skip, end, options, progress, |audio| {
                batch.extend_from_slice(audio);
                if batch.len() >= IO_BLOCK {
                    send.send(std::mem::replace(&mut batch, Vec::with_capacity(IO_BLOCK)))
                        .map_err(|_| "Encoder stopped")?;
                }
                Ok(())
            })
            .and_then(|_| send.send(batch).map_err(|_| "Encoder stopped".into()));
            drop(send);
            writer
                .join()
                .map_err(|_| "Encoder stopped unexpectedly")??;
            result
        })
    } else {
        export_frames(project, skip, end, options, progress, encode)
    }
}

fn write_flac(
    project: Project,
    path: &Path,
    skip: usize,
    end: usize,
    options: ExportOptions,
    progress: &Progress,
) -> Result<(), AnyError> {
    use flacenc::{
        bitsink::ByteSink,
        component::{BitRepr, Stream},
        error::Verify,
        source::{Context, Fill, FrameBuf},
    };
    use std::io::{Seek, SeekFrom};
    const FRAMES: usize = 4096;
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
    {
        let mut writer = BufWriter::new(temp.as_file_mut());
        let bits = usize::from(options.bits);
        let mut stream = Stream::new(options.rate as usize, 2, bits)?;
        stream.stream_info_mut().set_block_sizes(FRAMES, FRAMES)?;
        stream.stream_info_mut().set_total_samples(end - skip);
        let mut sink = ByteSink::new();
        stream.write(&mut sink)?;
        writer.write_all(sink.as_slice())?;
        let config = flacenc::config::Encoder::default()
            .into_verified()
            .map_err(|(_, error)| error)?;
        let mut frame = FrameBuf::with_size(2, FRAMES)?;
        let mut digest = Context::new(bits, 2);
        let mut pending = Vec::with_capacity(FRAMES * 2);
        let mut block = 0;
        let mut quantize = quantizer(options);
        let mut write_block = |samples: &[i32]| -> Result<(), AnyError> {
            digest
                .fill_interleaved(samples)
                .map_err(|error| error.to_string())?;
            frame
                .fill_interleaved(samples)
                .map_err(|error| error.to_string())?;
            let encoded =
                flacenc::encode_fixed_size_frame(&config, &frame, block, stream.stream_info())
                    .map_err(|error| error.to_string())?;
            sink.clear();
            encoded.write(&mut sink)?;
            writer.write_all(sink.as_slice())?;
            block += 1;
            Ok(())
        };
        encode_pipeline(project, skip, end, options, progress, |samples| {
            for sample in samples.iter().flatten() {
                pending.push(quantize(*sample));
                if pending.len() == FRAMES * 2 {
                    write_block(&pending)?;
                    pending.clear();
                }
            }
            Ok(())
        })?;
        if !pending.is_empty() {
            write_block(&pending)?;
        }
        stream
            .stream_info_mut()
            .set_md5_digest(&digest.md5_digest());
        sink.clear();
        stream.write(&mut sink)?;
        writer.seek(SeekFrom::Start(0))?;
        writer.write_all(sink.as_slice())?;
        writer.flush()?;
    }
    check_cancel(progress)?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(())
}

#[derive(Clone, Copy)]
struct Position {
    beat: f64,
    playing: bool,
}

struct TrackPlan {
    index: usize,
    cost: usize,
    longest_note: Vec<Option<f64>>,
}

struct Resampler {
    input_rate: u64,
    output_rate: u64,
    end: usize,
    next: usize,
    first: usize,
    input: std::collections::VecDeque<[f32; 2]>,
    output: Vec<[f32; 2]>,
    coefficients: Vec<[f64; 48]>,
}

impl Resampler {
    fn new(input_rate: u32, output_rate: u32, end: usize) -> Self {
        let cutoff = (f64::from(output_rate) / f64::from(input_rate)).min(1.0) * 0.96;
        Self {
            input_rate: u64::from(input_rate),
            output_rate: u64::from(output_rate),
            end,
            next: 0,
            first: 0,
            input: Default::default(),
            output: Vec::with_capacity(BLOCK),
            coefficients: (0..=512)
                .map(|phase| Self::kernel(f64::from(phase) / 512.0, cutoff))
                .collect(),
        }
    }

    fn input_position(&self, output_frame: usize) -> (usize, f64) {
        let position = output_frame as u64 * self.input_rate;
        (
            (position / self.output_rate) as usize,
            (position % self.output_rate) as f64 / self.output_rate as f64,
        )
    }

    fn input_frames(&self) -> usize {
        self.input_position(self.end - 1).0 + 25
    }

    fn kernel(position: f64, cutoff: f64) -> [f64; 48] {
        let mut weights = std::array::from_fn(|tap| {
            let offset = tap as f64 - 23.0 - position;
            if offset.abs() >= 24.0 {
                return 0.0;
            }
            let angle = std::f64::consts::PI * offset;
            let sinc = if offset == 0.0 {
                cutoff
            } else {
                (cutoff * angle).sin() / angle
            };
            sinc * (0.42 + 0.5 * (angle / 24.0).cos() + 0.08 * (angle / 12.0).cos())
        });
        let sum = weights.iter().sum::<f64>();
        for value in &mut weights {
            *value /= sum;
        }
        weights
    }

    fn push(
        &mut self,
        input: &[[f32; 2]],
        mut emit: impl FnMut(&[[f32; 2]]) -> Result<(), AnyError>,
    ) -> Result<(), AnyError> {
        self.input.extend(input);
        self.output.clear();
        while self.next < self.end {
            let (whole, fraction) = self.input_position(self.next);
            if whole + 24 >= self.first + self.input.len() {
                break;
            }
            let phase = fraction * 512.0;
            let base = phase as usize;
            let next = (base + 1).min(512);
            let mut audio = [0.0_f64; 2];
            for (tap, (&a, &b)) in self.coefficients[base]
                .iter()
                .zip(&self.coefficients[next])
                .enumerate()
            {
                if let Some(index) = (whole + tap).checked_sub(23 + self.first) {
                    let frame = self.input[index];
                    let weight = a + (b - a) * phase.fract();
                    audio[0] += f64::from(frame[0]) * weight;
                    audio[1] += f64::from(frame[1]) * weight;
                }
            }
            self.output.push(audio.map(|sample| sample as f32));
            self.next += 1;
        }
        let keep_from = self.input_position(self.next).0.saturating_sub(23);
        let discard = (keep_from - self.first).min(self.input.len());
        self.input.drain(..discard);
        self.first += discard;
        emit(&self.output)
    }
}

struct Sources<'a> {
    snapshot: &'a Snapshot,
    plan: Vec<TrackPlan>,
    positions: RwLock<Vec<Position>>,
    taps: Vec<Mutex<Vec<Tap>>>,
    next: AtomicUsize,
    silence: bool,
    chunk: usize,
    chunks: usize,
    order: Vec<usize>,
}

impl<'a> Sources<'a> {
    fn new(snapshot: &'a Snapshot, capacity: usize, silence: bool, temporal: bool) -> Self {
        let mut plan = snapshot
            .project
            .tracks
            .iter()
            .enumerate()
            .filter_map(|(index, track)| {
                if silence && snapshot.gains[index] == [0.0; 2] {
                    return None;
                }
                let mut cost = track.regions.len();
                let longest_note = track
                    .regions
                    .iter()
                    .map(|region| {
                        let Source::Midi(notes) = &region.clip.source else {
                            return None;
                        };
                        cost += notes.len();
                        let instrument = track.instrument?;
                        if !crate::drum_samples::mapping(instrument).is_empty()
                            || !notes.windows(2).all(|pair| pair[0].beat <= pair[1].beat)
                        {
                            return None;
                        }
                        Some(notes.iter().map(|note| note.length).fold(0.0, f64::max))
                    })
                    .collect();
                Some(TrackPlan {
                    index,
                    cost,
                    longest_note,
                })
            })
            .collect::<Vec<_>>();
        plan.sort_by_key(|track| std::cmp::Reverse(track.cost));
        let chunk = if temporal && plan.len() <= 4 && plan.iter().any(|track| track.cost > 12) {
            1024.min(capacity)
        } else {
            capacity
        };
        let chunks = capacity.div_ceil(chunk);
        let taps = (0..plan.len() * chunks)
            .map(|_| Mutex::new(Vec::with_capacity(chunk)))
            .collect();
        let mut order: Vec<_> = (0..plan.len()).collect();
        order.sort_unstable_by_key(|&i| plan[i].index);
        Self {
            snapshot,
            plan,
            positions: RwLock::new(Vec::with_capacity(capacity)),
            taps,
            next: AtomicUsize::new(0),
            silence,
            chunk,
            chunks,
            order,
        }
    }

    fn collect_tasks(&self) {
        let positions = self.positions.read().unwrap();
        loop {
            let job = self.next.fetch_add(1, Relaxed);
            let Some(plan) = self.plan.get(job / self.chunks) else {
                break;
            };
            let start = (job % self.chunks) * self.chunk;
            if start >= positions.len() {
                continue;
            }
            let mut taps = self.taps[job].lock().unwrap();
            taps.clear();
            self.prepare_track(
                plan,
                &positions[start..(start + self.chunk).min(positions.len())],
                &mut taps,
            );
        }
    }

    fn prepare_track(&self, plan: &TrackPlan, positions: &[Position], taps: &mut Vec<Tap>) {
        let track = &self.snapshot.project.tracks[plan.index];
        let tempo = self.snapshot.project.tempo;
        let seconds_per_beat = 60.0 / tempo;
        let mut region_end = track
            .regions
            .partition_point(|region| region.start <= positions[0].beat);
        let mut note_region = None;
        let mut note_start = 0;
        let mut note_end = 0;
        for &Position { beat, playing } in positions {
            let gain = self.snapshot.track_gain(plan.index, beat, true);
            if !playing || self.silence && gain == [0.0; 2] {
                taps.push(Tap {
                    dry: [0.0; 2],
                    gain,
                });
                continue;
            }
            while track
                .regions
                .get(region_end)
                .is_some_and(|region| region.start <= beat)
            {
                region_end += 1;
            }
            let index = if self.snapshot.overlapping[plan.index] {
                track.regions[..region_end]
                    .iter()
                    .rposition(|r| beat - r.start < r.clip.beats)
            } else {
                region_end
                    .checked_sub(1)
                    .filter(|&i| beat - track.regions[i].start < track.regions[i].clip.beats)
            };
            let Some(index) = index else {
                taps.push(Tap {
                    dry: [0.0; 2],
                    gain,
                });
                continue;
            };
            let region = &track.regions[index];
            let clip = &region.clip;
            let time = beat - region.start;
            let dry = if !clip.enabled {
                [0.0; 2]
            } else if let (Some(longest), Some(instrument), Source::Midi(notes)) =
                (plan.longest_note[index], track.instrument, &clip.source)
            {
                let cursor = time + clip.offset;
                if note_region != Some(index) {
                    note_region = Some(index);
                    note_start = notes.partition_point(|note| cursor - note.beat >= longest);
                    note_end = note_start;
                }
                while notes
                    .get(note_start)
                    .is_some_and(|note| cursor - note.beat >= longest)
                {
                    note_start += 1;
                }
                note_end = note_end.max(note_start);
                while notes.get(note_end).is_some_and(|note| note.beat <= cursor) {
                    note_end += 1;
                }
                let attack = if clip.offset > 1e-8 {
                    (time * seconds_per_beat / 0.003).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                let release = ((clip.beats - time) * seconds_per_beat / 0.006).clamp(0.0, 1.0);
                synth_notes(
                    instrument,
                    &notes[note_start..note_end],
                    cursor,
                    seconds_per_beat,
                    (attack * release) as f32,
                )
            } else {
                render_clip(clip, track.instrument, time, tempo)
            };
            taps.push(Tap { dry, gain });
        }
    }
}

pub(super) fn run(
    project: Project,
    count: usize,
    rate: u32,
    preferences: Preferences,
    mode: Mode,
    cancel: Option<&AtomicBool>,
    consume: impl FnMut(&[[f32; 2]], &MeterSamples, &[Option<Arc<DeviceMeter>>]) -> Result<(), AnyError>,
) -> Result<(), AnyError> {
    run_config(
        project,
        count,
        rate,
        preferences,
        mode,
        cancel,
        None,
        consume,
    )
}

fn run_config(
    project: Project,
    count: usize,
    rate: u32,
    preferences: Preferences,
    mode: Mode,
    cancel: Option<&AtomicBool>,
    bounce_boundary: Option<usize>,
    mut consume: impl FnMut(
        &[[f32; 2]],
        &MeterSamples,
        &[Option<Arc<DeviceMeter>>],
    ) -> Result<(), AnyError>,
) -> Result<(), AnyError> {
    let mut mode = mode;
    if project
        .effects
        .iter()
        .any(|effect| effect.enabled && !effect.path.as_os_str().is_empty())
    {
        let overrides = realtime_plugins();
        if project.effects.iter().any(|effect| {
            effect.enabled && !effect.path.as_os_str().is_empty() && overrides.contains(&effect.uid)
        }) {
            mode = Mode::RealTime;
        }
    }
    let mut graph = if mode == Mode::RealTime {
        Graph::paced(&project, rate)
    } else {
        Graph::offline(&project, rate)
    };
    if !graph.failures.is_empty() && mode != Mode::RealTime && preferences.plugin_fallback {
        let fallback = Graph::paced(&project, rate);
        if fallback.failures.is_empty() {
            graph = fallback;
            mode = Mode::RealTime;
        }
    }
    if let Some(error) = graph.failures.first() {
        return Err(format!("VST3 offline render: {error}").into());
    }
    let device_meters = graph.device_meters();
    let snapshot = Snapshot::new(project);
    let timing = graph.timing_plan(&snapshot.project, 0.0, snapshot.advance);
    let latency = timing.base as usize
        + timing.master_reserve
        + graph
            .matrix
            .as_ref()
            .map_or(0, crate::matrix::Engine::latency);
    let total = count.saturating_add(latency);
    let ordinary = graph.active(&snapshot.project);
    let mut active = ordinary;
    if graph.timing.is_some() || graph.matrix.is_some() {
        active[..snapshot.project.tracks.len()].fill(true);
    }
    let process_graph = active.iter().any(|active| *active);
    let capacity = if mode == Mode::RealTime {
        BLOCK
    } else {
        preferences.batch_frames(snapshot.project.tracks.len())
    };
    let sources = Sources::new(
        &snapshot,
        capacity,
        preferences.silence,
        preferences.temporal && preferences.parallel,
    );
    let silent_active: Vec<_> = (0..snapshot.project.tracks.len())
        .filter(|&track| active[track] && !sources.plan.iter().any(|plan| plan.index == track))
        .collect();
    let workers = if mode == Mode::RealTime {
        1
    } else {
        preferences.workers(sources.taps.len())
    };
    std::thread::scope(|scope| -> Result<(), AnyError> {
        let mut jobs = Vec::new();
        let mut finished = Vec::new();
        for i in 1..workers {
            let (start, work) = mpsc::sync_channel(1);
            let (done, wait) = mpsc::sync_channel(1);
            let staged = &sources;
            std::thread::Builder::new()
                .name(format!("nouregen-render-{i}"))
                .spawn_scoped(scope, move || {
                    while work.recv().is_ok() {
                        staged.collect_tasks();
                        if done.send(()).is_err() {
                            break;
                        }
                    }
                })?;
            jobs.push(start);
            finished.push(wait);
        }
        let mut block = [[0.0; 2]; BLOCK];
        let mut gains = [0.0; BLOCK];
        let mut taps = [[Tap::default(); MAX_TRACKS]; BLOCK];
        let mut position = Position {
            beat: 0.0,
            playing: true,
        };
        let delta = snapshot.project.tempo / (f64::from(rate) * 60.0);
        let start_time = Instant::now();
        let mut start = 0;
        while start < total {
            if cancel.is_some_and(|flag| flag.load(Relaxed)) {
                return Err("Rendering cancelled".into());
            }
            let end = (start + capacity).min(if start < latency { latency } else { total });
            {
                let mut positions = sources.positions.write().unwrap();
                positions.clear();
                for frame in start..end {
                    positions.push(Position {
                        playing: position.playing
                            && bounce_boundary.is_none_or(|boundary| frame < boundary),
                        ..position
                    });
                    if position.playing {
                        position.beat += delta;
                        if position.beat >= MAX_BEAT {
                            position = Position {
                                beat: 0.0,
                                playing: false,
                            };
                        }
                    }
                }
            }
            sources.next.store(0, Relaxed);
            for job in &jobs {
                job.send(()).map_err(|_| "Render worker stopped")?;
            }
            sources.collect_tasks();
            for done in &finished {
                done.recv().map_err(|_| "Render worker stopped")?;
            }
            let positions = sources.positions.read().unwrap();
            let staged = sources
                .taps
                .iter()
                .map(|track| track.lock().unwrap())
                .collect::<Vec<_>>();
            for offset in (0..end - start).step_by(BLOCK) {
                if cancel.is_some_and(|flag| flag.load(Relaxed)) {
                    return Err("Rendering cancelled".into());
                }
                let length = (end - start - offset).min(BLOCK);
                let frames = &mut block[..length];
                frames.fill([0.0; 2]);
                let mut levels = MeterSamples::default();
                let Position { beat, playing } = positions[offset];
                for (gain, position) in gains.iter_mut().zip(&positions[offset..offset + length]) {
                    *gain = snapshot.master_at(position.beat);
                }
                for &track in &silent_active {
                    for row in &mut taps[..length] {
                        row[track] = Tap::default();
                    }
                }
                let part = offset / sources.chunk;
                let local = offset % sources.chunk;
                for &i in &sources.order {
                    let track = sources.plan[i].index;
                    let data = &staged[i * sources.chunks + part][local..local + length];
                    if active[track] {
                        for (row, &tap) in taps.iter_mut().zip(data) {
                            row[track] = tap;
                        }
                    } else {
                        for (frame, tap) in frames.iter_mut().zip(data) {
                            let pair = [tap.dry[0] * tap.gain[0], tap.dry[1] * tap.gain[1]];
                            record_track_levels(&mut levels, track, pair);
                            frame[0] += pair[0];
                            frame[1] += pair[1];
                        }
                    }
                }
                if graph.timing.is_some() {
                    let plan = graph.timing_plan(&snapshot.project, beat, snapshot.advance);
                    graph
                        .timing
                        .as_mut()
                        .unwrap()
                        .prepare(&snapshot.project, plan, beat, None);
                }
                if process_graph
                    && !process_prepared(
                        &snapshot,
                        &mut graph,
                        &mut levels,
                        frames,
                        &taps,
                        &mut gains,
                        &active,
                        &ordinary,
                        playing || bounce_boundary.is_some(),
                        beat,
                    )
                {
                    return Err("VST3 processing failed during offline render".into());
                }
                for (frame, gain) in frames.iter_mut().zip(gains) {
                    *frame = if bounce_boundary.is_some() {
                        let audio = frame.map(|sample| sample * gain);
                        levels.invalid_master_samples +=
                            audio.iter().filter(|sample| !sample.is_finite()).count() as u32;
                        audio
                    } else {
                        finish_frame(*frame, gain, &mut levels)
                    };
                }
                if start >= latency {
                    consume(frames, &levels, &device_meters)?;
                }
                if mode == Mode::RealTime {
                    let deadline =
                        Duration::from_secs_f64((start + offset + length) as f64 / f64::from(rate));
                    if let Some(wait) = deadline.checked_sub(start_time.elapsed()) {
                        std::thread::sleep(wait);
                    }
                }
            }
            start = end;
        }
        Ok(())
    })
}
