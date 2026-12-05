use crate::project::{AnyError, Breakpoint, MAX_TRACKS, Project};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU32, Ordering::Relaxed},
};
use vst3_host::{AudioBuffers, Plugin, ProcessMode, Vst3Host};

pub(crate) type PluginHandle = Arc<Mutex<Plugin>>;

pub(crate) const BLOCK: usize = 128;
pub(crate) const MASTER: usize = MAX_TRACKS;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Control {
    pub id: u32,
    pub name: String,
    pub value: f64,
    pub initial: f64,
    pub steps: i32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Effect {
    pub target: usize,
    pub path: PathBuf,
    pub uid: String,
    pub name: String,
    pub enabled: bool,
    pub controls: Vec<Control>,
    pub xy: [Option<u32>; 2],
    #[serde(skip)]
    pub automation: Vec<ControlAutomation>,
    #[serde(skip)]
    pub(crate) render_state: Option<Arc<[u8]>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ControlAutomation {
    pub id: u32,
    pub points: Vec<Breakpoint>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct LegacyEffect {
    target: usize,
    path: PathBuf,
    uid: String,
    name: String,
    enabled: bool,
    controls: Vec<Control>,
}

impl From<LegacyEffect> for Effect {
    fn from(old: LegacyEffect) -> Self {
        Self {
            target: old.target,
            path: old.path,
            uid: old.uid,
            name: old.name,
            enabled: old.enabled,
            controls: old.controls,
            xy: [None; 2],
            automation: Vec::new(),
            render_state: None,
        }
    }
}

#[cfg(test)]
impl From<Effect> for LegacyEffect {
    fn from(effect: Effect) -> Self {
        Self {
            target: effect.target,
            path: effect.path,
            uid: effect.uid,
            name: effect.name,
            enabled: effect.enabled,
            controls: effect.controls,
        }
    }
}

impl Effect {
    pub fn key(&self) -> (usize, &Path, &str) {
        (self.target, &self.path, &self.uid)
    }
}

fn load(path: &Path, uid: Option<&str>, rate: u32) -> Result<Plugin, AnyError> {
    let mut host = Vst3Host::new()?;
    let mut plugin = if let Some(uid) = uid {
        host.load_plugin_class(path, uid)?
    } else {
        host.load_plugin(path)?
    };
    plugin.reconfigure(f64::from(rate), BLOCK)?;
    let layout = plugin.audio_bus_layout()?;
    let stereo = |buses: &[vst3_host::AudioBusConfig]| {
        buses
            .iter()
            .filter(|b| b.active)
            .map(|b| b.channel_count)
            .sum::<usize>()
            == 2
    };
    if !stereo(&layout.inputs) || !stereo(&layout.outputs) {
        return Err("Select a VST3 audio effect with stereo input and output".into());
    }
    Ok(plugin)
}

pub(crate) fn inspect(
    path: &Path,
    uid: Option<&str>,
    target: usize,
    rate: u32,
) -> Result<Effect, AnyError> {
    let plugin = load(path, uid, rate)?;
    let info = plugin.info();
    let controls = plugin
        .get_parameters()?
        .into_iter()
        .filter(|c| !c.is_read_only && !c.is_bypass)
        .take(512)
        .map(|p| Control {
            id: p.id,
            name: p.name,
            value: p.value.clamp(0.0, 1.0),
            initial: p.default.clamp(0.0, 1.0),
            steps: p.step_count,
        })
        .collect();
    Ok(Effect {
        target,
        path: path.to_owned(),
        uid: info.uid.clone(),
        name: info.name.clone(),
        enabled: true,
        controls,
        xy: [None; 2],
        automation: Vec::new(),
        render_state: None,
    })
}

pub(crate) fn discover() -> Vec<PathBuf> {
    let roots = vst3_host::discovery::scan_standard_paths();
    let mut found = vst3_host::discovery::scan_directories(&roots).unwrap_or_default();
    found.sort_by_cached_key(|path| {
        path.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase()
    });
    found.dedup();
    found
}

struct LiveEffect {
    plugin: PluginHandle,
    has_editor: bool,
    buffer: AudioBuffers,
    values: Vec<f64>,
    tempo: f64,
    playing: bool,
    latency: usize,
}

impl LiveEffect {
    fn new(effect: &Effect, rate: u32, mode: ProcessMode) -> Result<Self, AnyError> {
        let mut plugin = load(&effect.path, Some(&effect.uid), rate)?;
        if mode != ProcessMode::Realtime {
            plugin.set_process_mode(mode)?;
        }
        if let Some(state) = &effect.render_state {
            plugin.load_state(state)?;
        } else {
            for c in &effect.controls {
                plugin.set_parameter(c.id, c.value)?;
            }
        }
        plugin.start_processing()?;
        let has_editor = plugin.has_editor();
        let latency = plugin.latency_samples() as usize;
        Ok(Self {
            plugin: Arc::new(Mutex::new(plugin)),
            has_editor,
            buffer: AudioBuffers::new(2, 2, BLOCK, f64::from(rate)),
            values: effect.controls.iter().map(|c| c.value).collect(),
            tempo: 0.0,
            playing: false,
            latency,
        })
    }

    fn run(&mut self, effect: &Effect, block: &mut [[f32; 2]], tempo: f64, playing: bool) -> bool {
        let Ok(mut plugin) = self.plugin.try_lock() else {
            // Editor operations are serialized with the processor without blocking audio.
            return true;
        };
        if self.tempo != tempo && plugin.set_tempo(tempo).is_ok() {
            self.tempo = tempo;
        }
        if self.playing != playing && plugin.set_playing(playing).is_ok() {
            self.playing = playing;
        }
        for (old, param) in self.values.iter_mut().zip(&effect.controls) {
            if *old != param.value && plugin.set_parameter_at(param.id, param.value, 0).is_ok() {
                *old = param.value;
            }
        }
        self.buffer.block_size = block.len();
        for (index, frame) in block.iter().enumerate() {
            for (channel, sample) in frame.iter().enumerate() {
                self.buffer.inputs[channel][index] = *sample;
            }
        }
        if plugin.process_audio(&mut self.buffer).is_err() {
            return false;
        }
        if plugin.take_restart_flags().latency_changed() {
            self.latency = plugin.latency_samples() as usize;
        }
        for (index, frame) in block.iter_mut().enumerate() {
            for (channel, sample) in frame.iter_mut().enumerate() {
                let output = self.buffer.outputs[channel][index];
                if output.is_finite() {
                    *sample = output;
                }
            }
        }
        true
    }
}

enum Node {
    Vst(LiveEffect),
    Builtin(crate::core_library::Processor, Option<Arc<DeviceMeter>>),
}

use crate::core_library::advanced::{ANALYZER_BANDS, BandReadings};
use crate::core_library::eq12::{self, Audition, SPECTRUM_BINS};

pub(crate) struct DeviceMeter {
    levels: [AtomicU32; 3],
    bands: Option<Box<[AtomicU32; ANALYZER_BANDS]>>,
    spectrum: Option<Box<[AtomicU32; SPECTRUM_BINS]>>,
    sample_requested: AtomicU32,
    audition: AtomicU32,
}

impl DeviceMeter {
    fn new(bands: Option<f32>, spectrum: bool) -> Self {
        Self {
            levels: [
                AtomicU32::new(0),
                AtomicU32::new(1.0_f32.to_bits()),
                AtomicU32::new(0),
            ],
            bands: bands.map(|initial| {
                Box::new(std::array::from_fn(|_| AtomicU32::new(initial.to_bits())))
            }),
            spectrum: spectrum.then(|| Box::new(std::array::from_fn(|_| AtomicU32::new(0)))),
            sample_requested: AtomicU32::new(0),
            audition: AtomicU32::new(0),
        }
    }

    pub fn levels(&self) -> [f32; 3] {
        std::array::from_fn(|i| f32::from_bits(self.levels[i].load(Relaxed)))
    }

    pub fn bands(&self, sample_rate: u32) -> Option<BandReadings> {
        let readings = self.bands.as_ref()?;
        self.sample_requested.store(sample_rate / 4, Relaxed);
        Some(std::array::from_fn(|i| {
            f32::from_bits(readings[i].load(Relaxed))
        }))
    }

    pub fn spectrum(&self, sample_rate: u32) -> Option<[f32; SPECTRUM_BINS]> {
        let readings = self.spectrum.as_ref()?;
        self.sample_requested.store(sample_rate / 4, Relaxed);
        Some(std::array::from_fn(|i| {
            f32::from_bits(readings[i].load(Relaxed))
        }))
    }

    pub fn set_eq_audition(&self, audition: Option<Audition>, rate: u32) {
        let encoded = audition.map_or(0, |a| {
            ((rate / 6) << 5) | (a.bank * eq12::BANDS + a.band + 1) as u32
        });
        self.audition.store(encoded, Relaxed);
    }

    fn eq_audition(&self, frames: usize) -> Option<Audition> {
        if self.spectrum.is_none() {
            return None;
        }
        let packed = self
            .audition
            .try_update(Relaxed, Relaxed, |old| {
                let samples = old >> 5;
                (samples > 0).then(|| {
                    let remaining = samples.saturating_sub(frames as u32);
                    if remaining == 0 {
                        0
                    } else {
                        (remaining << 5) | (old & 31)
                    }
                })
            })
            .ok()?;
        let id = ((packed & 31) as usize).checked_sub(1)?;
        Some(Audition {
            bank: id / eq12::BANDS,
            band: id % eq12::BANDS,
        })
    }

    fn wants_bands(&self, samples: usize) -> bool {
        (self.bands.is_some() || self.spectrum.is_some())
            && self
                .sample_requested
                .try_update(Relaxed, Relaxed, |remaining| {
                    (remaining > 0).then(|| remaining.saturating_sub(samples as u32))
                })
                .is_ok()
    }

    fn update_bands(&self, readings: BandReadings) {
        if let Some(slots) = &self.bands {
            for (slot, reading) in slots.iter().zip(readings) {
                slot.store(reading.to_bits(), Relaxed);
            }
        }
    }

    fn update_spectrum(&self, readings: &[f32; SPECTRUM_BINS]) {
        if let Some(slots) = &self.spectrum {
            for (slot, reading) in slots.iter().zip(readings) {
                slot.store(reading.to_bits(), Relaxed);
            }
        }
    }

    fn update(&self, levels: [f32; 3]) {
        for (slot, value) in self.levels.iter().zip(levels) {
            slot.store(value.to_bits(), Relaxed);
        }
    }
}

fn peak(block: &[[f32; 2]]) -> f32 {
    block
        .iter()
        .flatten()
        .fold(0.0_f32, |peak, sample| peak.max(sample.abs()))
}

pub(crate) struct Graph {
    nodes: Vec<Option<Node>>,
    chains: [Vec<usize>; MAX_TRACKS + 1],
    pub failures: Vec<String>,
    pub(crate) matrix: Option<crate::matrix::Engine>,
    pub(crate) timing: Option<crate::channel_strip::Timing>,
    rate: u32,
}

impl Graph {
    pub fn new(project: &Project, rate: u32) -> Self {
        Self::with_meters(project, rate, true, ProcessMode::Realtime)
    }

    pub fn offline(project: &Project, rate: u32) -> Self {
        Self::with_meters(project, rate, false, ProcessMode::Offline)
    }

    pub(crate) fn paced(project: &Project, rate: u32) -> Self {
        Self::with_meters(project, rate, false, ProcessMode::Realtime)
    }

    fn with_meters(project: &Project, rate: u32, all_builtin: bool, mode: ProcessMode) -> Self {
        let mut failures = Vec::new();
        let nodes: Vec<_> = project
            .effects
            .iter()
            .map(|effect| {
                if let Some(device) = crate::core_library::identify(effect) {
                    if crate::matrix::kind(device.id).is_some()
                        || crate::channel_strip::is_utility(effect)
                    {
                        return None;
                    }
                    return (!device.midi).then(|| {
                        let meter = (all_builtin || device.reports_reduction()).then(|| {
                            let bands = if all_builtin {
                                match device.id {
                                    "spectral-soother"
                                    | "multiband-compressor"
                                    | "resonance-reducer"
                                    | "de-esser" => Some(1.0),
                                    _ => None,
                                }
                            } else {
                                None
                            };
                            Arc::new(DeviceMeter::new(
                                bands,
                                all_builtin && device.id == eq12::KEY,
                            ))
                        });
                        Node::Builtin(crate::core_library::Processor::new(device, rate), meter)
                    });
                }
                if !all_builtin && !effect.enabled {
                    return None;
                }
                match LiveEffect::new(effect, rate, mode) {
                    Ok(effect) => Some(Node::Vst(effect)),
                    Err(error) => {
                        if effect.enabled {
                            failures.push(format!("{}: {error}", effect.name));
                        }
                        None
                    }
                }
            })
            .collect();
        let capacity = nodes
            .iter()
            .map(|node| match node {
                Some(Node::Vst(effect)) => effect.latency,
                _ => 0,
            })
            .sum();
        let timing = project
            .effects
            .iter()
            .any(|effect| {
                crate::channel_strip::is_utility(effect)
                    || effect.uid == "tandem:eq-twelve"
                    || effect.uid == "tandem:eq-eight"
                    || !effect.path.as_os_str().is_empty()
            })
            .then(|| crate::channel_strip::Timing::new(project, rate, capacity));
        let mut chains = std::array::from_fn(|_| Vec::new());
        for (index, (effect, node)) in project.effects.iter().zip(&nodes).enumerate() {
            if node.is_some() {
                chains[effect.target].push(index);
            }
        }
        Self {
            nodes,
            chains,
            failures,
            matrix: crate::matrix::Engine::new(project, rate, all_builtin),
            timing,
            rate,
        }
    }

    pub fn plugins(&self) -> Vec<Option<PluginHandle>> {
        self.nodes
            .iter()
            .map(|node| match node {
                Some(Node::Vst(node)) => Some(node.plugin.clone()),
                _ => None,
            })
            .collect()
    }

    pub fn plugin_editors(&self) -> Vec<bool> {
        self.nodes
            .iter()
            .map(|node| matches!(node, Some(Node::Vst(plugin)) if plugin.has_editor))
            .collect()
    }

    pub fn device_meters(&self) -> Vec<Option<Arc<DeviceMeter>>> {
        self.nodes
            .iter()
            .map(|node| match node {
                Some(Node::Builtin(_, meter)) => meter.clone(),
                _ => None,
            })
            .collect()
    }

    pub fn active(&self, project: &Project) -> [bool; MAX_TRACKS + 1] {
        std::array::from_fn(|target| {
            self.chains[target]
                .iter()
                .any(|&index| project.effects[index].enabled)
        })
    }

    pub fn matrix_meters(&self) -> Vec<Option<Arc<crate::matrix::Meter>>> {
        (0..self.nodes.len())
            .map(|i| self.matrix.as_ref().and_then(|matrix| matrix.meter(i)))
            .collect()
    }

    pub fn timing_plan(
        &self,
        project: &Project,
        beat: f64,
        advance: f32,
    ) -> crate::channel_strip::Plan {
        let mut actual = [0_usize; MAX_TRACKS + 1];
        let mut reserve = [0_usize; MAX_TRACKS + 1];
        for (effect, node) in project
            .effects
            .iter()
            .zip(&self.nodes)
            .filter(|(effect, _)| effect.enabled)
        {
            let (latency, maximum) = match node {
                Some(Node::Vst(vst)) => (vst.latency, vst.latency),
                Some(Node::Builtin(..))
                    if matches!(effect.uid.as_str(), "tandem:eq-twelve" | "tandem:eq-eight") =>
                {
                    let delay = eq12::OVERSAMPLING_DELAY;
                    (
                        usize::from(crate::channel_strip::oversample(effect, Some(beat))) * delay,
                        usize::from(crate::channel_strip::oversample(effect, None)) * delay,
                    )
                }
                _ => (0, 0),
            };
            actual[effect.target] += latency;
            reserve[effect.target] += maximum;
        }
        crate::channel_strip::Plan {
            base: (advance * self.rate as f32 * 0.001).ceil()
                + reserve[..MAX_TRACKS].iter().copied().max().unwrap_or(0) as f32,
            track_latency: std::array::from_fn(|track| actual[track]),
            master_actual: actual[MASTER],
            master_reserve: reserve[MASTER],
        }
    }

    pub fn run(
        &mut self,
        project: &Project,
        target: usize,
        block: &mut [[f32; 2]],
        playing: bool,
        beat: f64,
    ) -> bool {
        let mut healthy = true;
        for &index in &self.chains[target] {
            let spec = &project.effects[index];
            if let Some(effect) = &mut self.nodes[index] {
                match effect {
                    Node::Vst(effect) if spec.enabled => {
                        healthy &= effect.run(spec, block, project.tempo, playing);
                    }
                    Node::Builtin(effect, meter) if spec.enabled => {
                        let input = meter.as_ref().map(|_| peak(block));
                        let analyze = meter
                            .as_ref()
                            .is_some_and(|meter| meter.wants_bands(block.len()));
                        let audition = meter
                            .as_ref()
                            .and_then(|meter| meter.eq_audition(block.len()));
                        let reduction = effect.run_at(spec, block, beat, analyze, audition);
                        if let (Some(meter), Some(input)) = (meter, input) {
                            meter.update([input, reduction, peak(block)]);
                            if analyze && let Some(bands) = effect.bands() {
                                meter.update_bands(bands);
                            }
                            if analyze && let Some(spectrum) = effect.eq_spectrum() {
                                meter.update_spectrum(spectrum);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        healthy
    }
}
