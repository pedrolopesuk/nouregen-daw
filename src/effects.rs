use crate::project::{AnyError, MAX_TRACKS, Project};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU32, Ordering::Relaxed},
};
use vst3_host::{AudioBuffers, Plugin, Vst3Host};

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
}

impl LiveEffect {
    fn new(effect: &Effect, rate: u32) -> Result<Self, AnyError> {
        let mut plugin = load(&effect.path, Some(&effect.uid), rate)?;
        for c in &effect.controls {
            plugin.set_parameter(c.id, c.value)?;
        }
        plugin.start_processing()?;
        let has_editor = plugin.has_editor();
        Ok(Self {
            plugin: Arc::new(Mutex::new(plugin)),
            has_editor,
            buffer: AudioBuffers::new(2, 2, BLOCK, f64::from(rate)),
            values: effect.controls.iter().map(|c| c.value).collect(),
            tempo: 0.0,
            playing: false,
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
    Builtin(crate::core_library::Processor, Option<Arc<DynamicsMeter>>),
}

pub(crate) struct DynamicsMeter([AtomicU32; 3]);

impl DynamicsMeter {
    fn new() -> Self {
        Self([
            AtomicU32::new(0),
            AtomicU32::new(1.0_f32.to_bits()),
            AtomicU32::new(0),
        ])
    }

    pub fn levels(&self) -> [f32; 3] {
        std::array::from_fn(|i| f32::from_bits(self.0[i].load(Relaxed)))
    }

    fn update(&self, levels: [f32; 3]) {
        for (slot, value) in self.0.iter().zip(levels) {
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
    pub failures: Vec<String>,
}

impl Graph {
    pub fn new(project: &Project, rate: u32) -> Self {
        let mut failures = Vec::new();
        let nodes = project
            .effects
            .iter()
            .map(|effect| {
                if let Some(device) = crate::core_library::identify(effect) {
                    return (!device.midi).then(|| {
                        let meter = matches!(device.id, "compressor" | "peak-limiter")
                            .then(|| Arc::new(DynamicsMeter::new()));
                        Node::Builtin(crate::core_library::Processor::new(device, rate), meter)
                    });
                }
                match LiveEffect::new(effect, rate) {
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
        Self { nodes, failures }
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

    pub fn dynamics_meters(&self) -> Vec<Option<Arc<DynamicsMeter>>> {
        self.nodes
            .iter()
            .map(|node| match node {
                Some(Node::Builtin(_, meter)) => meter.clone(),
                _ => None,
            })
            .collect()
    }

    pub fn active(&self, project: &Project) -> [bool; MAX_TRACKS + 1] {
        let mut used = [false; MAX_TRACKS + 1];
        for (effect, node) in project.effects.iter().zip(&self.nodes) {
            if effect.enabled && node.is_some() {
                used[effect.target] = true;
            }
        }
        used
    }

    pub fn run(
        &mut self,
        project: &Project,
        target: usize,
        block: &mut [[f32; 2]],
        playing: bool,
    ) -> bool {
        let mut healthy = true;
        for (spec, node) in project.effects.iter().zip(&mut self.nodes) {
            if spec.target == target
                && let Some(effect) = node
            {
                match effect {
                    Node::Vst(effect) if spec.enabled => {
                        healthy &= effect.run(spec, block, project.tempo, playing);
                    }
                    Node::Builtin(effect, meter) if spec.enabled => {
                        let input = meter.as_ref().map(|_| peak(block));
                        let reduction = effect.run(spec, block);
                        if let (Some(meter), Some(input)) = (meter, input) {
                            meter.update([input, reduction, peak(block)]);
                        }
                    }
                    _ => {}
                }
            }
        }
        healthy
    }
}
