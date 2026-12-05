//! The Matrix is a feed-forward, post-fader stage over aligned channel blocks.
//! Controllers observe routed contributions and own their DSP and delay state.
use crate::{
    core_library::{Device, Parameter, mix_processing::Biquad},
    effects::{BLOCK, Control, Effect},
    project::{MAX_TRACKS, Project, envelope},
};
use std::{
    f32::consts::TAU,
    sync::atomic::{AtomicU32, Ordering::Relaxed},
};

pub(crate) const EQ: &str = "matrix-eq";
pub(crate) const COMPRESSOR: &str = "matrix-compressor";
pub(crate) const BANDS: usize = 4;
pub(crate) const EQ_START: usize = 4;
pub(crate) const FREEZE: u32 = 0;
pub(crate) const CAPTURED: u32 = 3;
pub(crate) const CHANNELS: u32 = 64;
pub(crate) const FROZEN: u32 = CHANNELS + 4 * MAX_TRACKS as u32;
pub(crate) const BUFFER_MS: f32 = 10.0;
const MAX_POWER: f32 = 1.0e12;
type Frame = [f32; 2];
type Audio = [[Frame; BLOCK]; MAX_TRACKS];

pub(crate) const EQ_PARAMETERS: &[Parameter] = &[
    ("Freeze", 0.0, 0.0, 1.0, 1, ""),
    ("Adaptation", 0.22, 10.0, 600.0, 0, "ms"),
    ("Distribution", 0.0, 0.0, 1.0, 1, ""),
    ("Snapshot captured", 0.0, 0.0, 1.0, 1, ""),
    ("Band 1 type", 1.0 / 3.0, 0.0, 3.0, 3, ""),
    ("Band 1 frequency", 0.23, 20.0, 20000.0, 0, "Hz"),
    ("Band 1 gain", 0.5, -12.0, 12.0, 0, "dB"),
    ("Band 1 Q", 0.35, 0.3, 12.0, 0, "Q"),
    ("Band 2 type", 1.0 / 3.0, 0.0, 3.0, 3, ""),
    ("Band 2 frequency", 0.47, 20.0, 20000.0, 0, "Hz"),
    ("Band 2 gain", 0.5, -12.0, 12.0, 0, "dB"),
    ("Band 2 Q", 0.35, 0.3, 12.0, 0, "Q"),
    ("Band 3 type", 1.0 / 3.0, 0.0, 3.0, 3, ""),
    ("Band 3 frequency", 0.69, 20.0, 20000.0, 0, "Hz"),
    ("Band 3 gain", 0.5, -12.0, 12.0, 0, "dB"),
    ("Band 3 Q", 0.35, 0.3, 12.0, 0, "Q"),
    ("Band 4 type", 1.0 / 3.0, 0.0, 3.0, 3, ""),
    ("Band 4 frequency", 0.86, 20.0, 20000.0, 0, "Hz"),
    ("Band 4 gain", 0.5, -12.0, 12.0, 0, "dB"),
    ("Band 4 Q", 0.35, 0.3, 12.0, 0, "Q"),
];

pub(crate) const COMP_PARAMETERS: &[Parameter] = &[
    ("Freeze", 0.0, 0.0, 1.0, 1, ""),
    ("Adaptation", 0.15, 10.0, 600.0, 0, "ms"),
    ("Distribution", 0.0, 0.0, 1.0, 1, ""),
    ("Snapshot captured", 0.0, 0.0, 1.0, 1, ""),
    ("Threshold", 0.67, -60.0, 0.0, 0, "dBFS"),
    ("Ratio", 0.2, 1.0, 20.0, 0, ":1"),
    ("Attack", 0.09, 0.2, 100.0, 0, "ms"),
    ("Release", 0.22, 15.0, 650.0, 0, "ms"),
    ("Knee", 0.25, 0.0, 24.0, 0, "dB"),
    ("Makeup", 0.0, 0.0, 18.0, 0, "dB"),
    ("Detector", 0.0, 0.0, 1.0, 1, ""),
    ("Lookahead", 0.0, 0.0, BUFFER_MS as f64, 0, "ms"),
    ("Coupling", 0.6, 0.0, 100.0, 0, "%"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Eq,
    Compressor,
}

pub(crate) fn kind(key: &str) -> Option<Kind> {
    match key {
        EQ => Some(Kind::Eq),
        COMPRESSOR => Some(Kind::Compressor),
        _ => None,
    }
}

pub(crate) fn choices(key: &str, id: u32) -> &'static [&'static str] {
    match id {
        0 | CAPTURED => &["Off", "On"],
        2 => &["Adaptive", "Static"],
        10 if key == COMPRESSOR => &["Peak", "RMS"],
        id if key == EQ
            && (id as usize) >= EQ_START
            && (id as usize - EQ_START) % 4 == 0
            && (id as usize) < EQ_PARAMETERS.len() =>
        {
            &["Off", "Bell", "Low shelf", "High shelf"]
        }
        id if (CHANNELS..FROZEN).contains(&id) && (id - CHANNELS) % 4 == 0 => {
            &["Excluded", "Included"]
        }
        _ => &[],
    }
}

pub(crate) fn range(id: u32) -> Option<(f64, f64, &'static str, bool)> {
    if (CHANNELS..FROZEN).contains(&id) {
        match (id - CHANNELS) % 4 {
            0 => Some((0.0, 1.0, "", false)),
            1 | 2 => Some((0.0, 100.0, "%", false)),
            _ => Some((0.0, 18.0, "dB", false)),
        }
    } else if (FROZEN..FROZEN + (BANDS * MAX_TRACKS) as u32).contains(&id) {
        Some((-4.0, 4.0, "", false))
    } else {
        None
    }
}

pub(crate) fn channel_id(track: usize, field: u32) -> u32 {
    CHANNELS + track as u32 * 4 + field
}
pub(crate) fn frozen_id(band: usize, track: usize) -> u32 {
    FROZEN + (band * MAX_TRACKS + track) as u32
}

pub(crate) fn append_controls(effect: &mut Effect, kind: Kind) {
    for track in 0..MAX_TRACKS {
        for (field, (name, initial)) in [
            ("Include", 1.0),
            ("Weight", 1.0),
            ("Protect", 0.0),
            ("Limit", 2.0 / 3.0),
        ]
        .into_iter()
        .enumerate()
        {
            effect.controls.push(Control {
                id: channel_id(track, field as u32),
                name: format!("Channel {} {name}", track + 1),
                value: initial,
                initial,
                steps: i32::from(field == 0),
            });
        }
    }
    for band in 0..if kind == Kind::Eq { BANDS } else { 1 } {
        for track in 0..MAX_TRACKS {
            effect.controls.push(Control {
                id: frozen_id(band, track),
                name: format!("Snapshot {} / {}", band + 1, track + 1),
                value: 0.5,
                initial: 0.5,
                steps: 0,
            });
        }
    }
}

pub(crate) fn track_removed(effect: &mut Effect, track: usize) {
    if effect.uid.strip_prefix("tandem:").and_then(kind).is_none() {
        return;
    }
    let remap = |id: u32| {
        if (CHANNELS..FROZEN).contains(&id) {
            Some((CHANNELS, (id - CHANNELS) / 4, 4))
        } else if id >= FROZEN {
            Some((FROZEN, (id - FROZEN) % MAX_TRACKS as u32, 1))
        } else {
            None
        }
    };
    for i in 0..effect.controls.len() {
        let id = effect.controls[i].id;
        let Some((_, channel, stride)) = remap(id) else {
            continue;
        };
        if (channel as usize) < track {
            continue;
        }
        effect.controls[i].value = if channel as usize + 1 < MAX_TRACKS {
            effect
                .controls
                .iter()
                .find(|c| c.id == id + stride)
                .map_or(effect.controls[i].initial, |c| c.value)
        } else {
            effect.controls[i].initial
        };
    }
    effect.automation.retain_mut(|lane| {
        let Some((_, channel, stride)) = remap(lane.id) else {
            return true;
        };
        if channel as usize == track {
            return false;
        }
        if channel as usize > track {
            lane.id -= stride;
        }
        true
    });
}

pub(crate) fn track_inserted(effect: &mut Effect, track: usize) {
    if effect.uid.strip_prefix("tandem:").and_then(kind).is_none() {
        return;
    }
    let coordinates = |id| {
        if (CHANNELS..FROZEN).contains(&id) {
            Some((((id - CHANNELS) / 4) as usize, 4))
        } else if id >= FROZEN {
            Some((((id - FROZEN) % MAX_TRACKS as u32) as usize, 1))
        } else {
            None
        }
    };
    for i in (0..effect.controls.len()).rev() {
        let id = effect.controls[i].id;
        if let Some((channel, stride)) = coordinates(id)
            && channel >= track
        {
            effect.controls[i].value = if channel == track {
                effect.controls[i].initial
            } else {
                effect
                    .controls
                    .iter()
                    .find(|control| control.id == id - stride)
                    .map_or(effect.controls[i].initial, |control| control.value)
            };
        }
    }
    effect.automation.retain_mut(|lane| {
        if let Some((channel, stride)) = coordinates(lane.id)
            && channel >= track
        {
            if channel + 1 >= MAX_TRACKS {
                return false;
            }
            lane.id += stride;
        }
        true
    });
}

pub(crate) fn copy_participation(effect: &mut Effect, source: usize, target: usize) {
    if effect.uid.strip_prefix("tandem:").and_then(kind).is_none() {
        return;
    }
    let ids = (0..4)
        .map(|field| (channel_id(source, field), channel_id(target, field)))
        .chain((0..BANDS).map(|band| (frozen_id(band, source), frozen_id(band, target))));
    for (from, to) in ids {
        if let Some(value) = effect
            .controls
            .iter()
            .find(|control| control.id == from)
            .map(|control| control.value)
            && let Some(control) = effect.controls.iter_mut().find(|control| control.id == to)
        {
            control.value = value;
        }
        if let Some(mut lane) = effect
            .automation
            .iter()
            .find(|lane| lane.id == from)
            .cloned()
        {
            lane.id = to;
            effect.automation.push(lane);
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Participant {
    weight: f32,
    limit: f32,
}

struct Parameters {
    freeze: bool,
    captured: bool,
    static_mode: bool,
    speed: f32,
    channels: [Participant; MAX_TRACKS],
    frozen: [[f32; MAX_TRACKS]; BANDS],
}

fn extra(effect: &Effect, id: u32, default: f32, beat: f64) -> f32 {
    let start = if effect.uid.ends_with(EQ) {
        EQ_PARAMETERS.len()
    } else {
        COMP_PARAMETERS.len()
    };
    effect
        .automation
        .iter()
        .find(|lane| lane.id == id)
        .and_then(|lane| envelope(&lane.points, beat))
        .or_else(|| {
            effect
                .controls
                .get(start + (id - CHANNELS) as usize)
                .filter(|c| c.id == id)
                .or_else(|| effect.controls.iter().find(|c| c.id == id))
                .map(|c| c.value as f32)
        })
        .unwrap_or(default)
}

impl Parameters {
    fn read(device: Device, effect: &Effect, beat: f64, tracks: usize) -> Self {
        let value = |id| device.value_at(effect, id, Some(beat));
        let freeze = value(FREEZE as usize) >= 0.5;
        let captured = freeze && value(CAPTURED as usize) >= 0.5;
        Self {
            freeze,
            captured,
            static_mode: value(2) >= 0.5,
            speed: value(1),
            channels: std::array::from_fn(|i| {
                if i >= tracks || extra(effect, channel_id(i, 0), 1.0, beat) < 0.5 {
                    return Participant::default();
                }
                let weight = extra(effect, channel_id(i, 1), 1.0, beat);
                let protect = extra(effect, channel_id(i, 2), 0.0, beat);
                Participant {
                    weight: weight * (1.0 - protect),
                    limit: 18.0
                        * extra(effect, channel_id(i, 3), 2.0 / 3.0, beat)
                        * (1.0 - protect),
                }
            }),
            frozen: if captured {
                std::array::from_fn(|band| {
                    std::array::from_fn(|i| {
                        if i < tracks && (band == 0 || device.id == EQ) {
                            8.0 * extra(effect, frozen_id(band, i), 0.5, beat) - 4.0
                        } else {
                            0.0
                        }
                    })
                })
            } else {
                [[0.0; MAX_TRACKS]; BANDS]
            },
        }
    }
}

fn db(gain: f32) -> f32 {
    20.0 * gain.max(1e-6).log10()
}
fn amp(db: f32) -> f32 {
    10.0_f32.powf(db / 20.0)
}
fn smoothing(rate: f32, ms: f32, samples: usize) -> f32 {
    1.0 - (-(samples as f32) * 1000.0 / (rate * ms.max(0.1))).exp()
}
fn dot(a: Frame, b: Frame) -> f32 {
    (a[0] * b[0] + a[1] * b[1]) * 0.5
}

/// Signed projection onto the routed stereo sum. An opposing channel is visible
/// in telemetry, but the optimizer does not boost it to manufacture attenuation.
#[derive(Clone, Copy, Default)]
struct Analysis {
    projected: [f32; MAX_TRACKS],
    energy: [f32; MAX_TRACKS],
    sum_power: f32,
    sum_peak: f32,
    peak_share: [f32; MAX_TRACKS],
    lr: [f32; 3],
}

impl Analysis {
    fn measure(channels: &Audio, tracks: usize, n: usize) -> Self {
        let mut result = Self::default();
        for sample in 0..n {
            let mut sum = [0.0; 2];
            for track in &channels[..tracks] {
                sum[0] += track[sample][0];
                sum[1] += track[sample][1];
            }
            result.sum_power += dot(sum, sum);
            let peak = sum[0].abs().max(sum[1].abs());
            if peak > result.sum_peak {
                result.sum_peak = peak;
                let power = dot(sum, sum).max(1e-10);
                for (i, track) in channels[..tracks].iter().enumerate() {
                    result.peak_share[i] = (dot(track[sample], sum) / power).clamp(-4.0, 4.0);
                }
            }
            result.lr[0] += sum[0] * sum[0];
            result.lr[1] += sum[1] * sum[1];
            result.lr[2] += sum[0] * sum[1];
            for (i, track) in channels[..tracks].iter().enumerate() {
                result.projected[i] += dot(track[sample], sum);
                result.energy[i] += dot(track[sample], track[sample]);
            }
        }
        result
    }

    fn contributions(&self) -> [f32; MAX_TRACKS] {
        let total = self.energy.iter().sum::<f32>();
        if self.sum_power <= (total * 0.001).max(1e-10) || !self.sum_power.is_finite() {
            return [0.0; MAX_TRACKS];
        }
        std::array::from_fn(|i| (self.projected[i] / self.sum_power).clamp(-4.0, 4.0))
    }

    fn correlation(&self) -> f32 {
        (self.lr[2] / (self.lr[0] * self.lr[1]).sqrt().max(1e-12)).clamp(-1.0, 1.0)
    }
}

#[derive(Default)]
struct Coordinator {
    weights: [[f32; MAX_TRACKS]; BANDS],
    initialized: [bool; BANDS],
}

impl Coordinator {
    fn update(
        &mut self,
        band: usize,
        measured: [f32; MAX_TRACKS],
        spec: &Parameters,
        rate: f32,
        n: usize,
    ) -> [f32; MAX_TRACKS] {
        if spec.captured {
            return spec.frozen[band];
        }
        let valid = measured.iter().any(|x| *x > 0.005);
        if !self.initialized[band] && valid {
            self.weights[band] = measured;
            self.initialized[band] = true;
        } else if !(spec.freeze || spec.static_mode) {
            let step = smoothing(rate, spec.speed, n);
            for (x, observed) in self.weights[band].iter_mut().zip(measured) {
                *x += (observed - *x) * step;
            }
        }
        self.weights[band]
    }
}

/// Bounded least-change solution in amplitude space. Fixed iterations and
/// monotone caps support arbitrary channel subsets without dynamic allocation.
fn distribute(
    contribution: [f32; MAX_TRACKS],
    channels: &[Participant; MAX_TRACKS],
    requested: f32,
    tracks: usize,
) -> [f32; MAX_TRACKS] {
    if requested.abs() < 1e-5 {
        return [0.0; MAX_TRACKS];
    }
    let add = requested > 0.0;
    let weights: [f32; MAX_TRACKS] = std::array::from_fn(|i| {
        if contribution[i] >= 0.005 && channels[i].limit > 0.0 {
            contribution[i] * channels[i].weight
        } else {
            0.0
        }
    });
    let caps: [f32; MAX_TRACKS] = std::array::from_fn(|i| {
        if channels[i].weight <= 0.0 || contribution[i] < 0.005 {
            0.0
        } else {
            (amp(channels[i].limit * if add { 1.0 } else { -1.0 }) - 1.0).abs()
        }
    });
    let plausible = |i: usize| contribution[i].max(0.0);
    let magnitude = requested.abs();
    let slope = (0..tracks).map(|i| plausible(i) * weights[i]).sum::<f32>();
    let feasible = (0..tracks).map(|i| plausible(i) * caps[i]).sum::<f32>();
    let direction = requested.signum();
    if feasible <= magnitude || slope <= 1e-12 {
        return caps.map(|cap| cap * direction);
    }
    let mut lo = magnitude / slope;
    if (0..tracks).all(|i| weights[i] * lo <= caps[i]) {
        return weights.map(|weight| weight * lo * direction);
    }
    let mut hi = (0..tracks)
        .filter(|&i| weights[i] > 0.0)
        .map(|i| caps[i] / weights[i])
        .fold(lo, f32::max);
    for _ in 0..18 {
        let m = (lo + hi) * 0.5;
        let sum = (0..tracks)
            .map(|i| plausible(i) * (weights[i] * m).min(caps[i]))
            .sum::<f32>();
        if sum < magnitude {
            lo = m;
        } else {
            hi = m;
        }
    }
    std::array::from_fn(|i| (weights[i] * hi).min(caps[i]).copysign(requested))
}

#[derive(Clone, Copy)]
pub(crate) struct Reading {
    pub(crate) requested: [f32; BANDS],
    pub(crate) achieved: [f32; BANDS],
    pub(crate) contribution: [[f32; MAX_TRACKS]; BANDS],
    pub(crate) adjustment: [[f32; MAX_TRACKS]; BANDS],
    pub(crate) correlation: f32,
    pub(crate) input: f32,
    pub(crate) output: f32,
}

impl Default for Reading {
    fn default() -> Self {
        Self {
            requested: [0.0; BANDS],
            achieved: [0.0; BANDS],
            contribution: [[0.0; MAX_TRACKS]; BANDS],
            adjustment: [[0.0; MAX_TRACKS]; BANDS],
            correlation: 0.0,
            input: 0.0,
            output: 0.0,
        }
    }
}

pub(crate) struct Meter {
    sequence: AtomicU32,
    values: [AtomicU32; BANDS * (2 + MAX_TRACKS * 2) + 3],
    delta: AtomicU32,
    pub(crate) latency: usize,
}

impl Meter {
    fn new(latency: usize) -> Self {
        Self {
            sequence: AtomicU32::new(0),
            values: std::array::from_fn(|_| AtomicU32::new(0)),
            delta: AtomicU32::new(0),
            latency,
        }
    }

    fn publish(&self, r: Reading) {
        self.sequence
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        let data = r
            .requested
            .into_iter()
            .chain(r.achieved)
            .chain(r.contribution.into_iter().flatten())
            .chain(r.adjustment.into_iter().flatten())
            .chain([r.correlation, r.input, r.output]);
        for (slot, value) in self.values.iter().zip(data) {
            slot.store(value.to_bits(), Relaxed);
        }
        self.sequence
            .fetch_add(1, std::sync::atomic::Ordering::Release);
    }

    pub(crate) fn read(&self) -> Option<Reading> {
        use std::sync::atomic::Ordering::Acquire;
        let before = self.sequence.load(Acquire);
        if before % 2 != 0 {
            return None;
        }
        let mut values = self.values.iter().map(|v| f32::from_bits(v.load(Relaxed)));
        let reading = Reading {
            requested: std::array::from_fn(|_| values.next().unwrap()),
            achieved: std::array::from_fn(|_| values.next().unwrap()),
            contribution: std::array::from_fn(|_| std::array::from_fn(|_| values.next().unwrap())),
            adjustment: std::array::from_fn(|_| std::array::from_fn(|_| values.next().unwrap())),
            correlation: values.next().unwrap(),
            input: values.next().unwrap(),
            output: values.next().unwrap(),
        };
        std::sync::atomic::fence(Acquire);
        (before == self.sequence.load(Relaxed)).then_some(reading)
    }

    pub(crate) fn audition(&self, samples: usize) {
        self.delta.store(samples as u32, Relaxed);
    }

    fn delta(&self, frames: usize) -> bool {
        self.delta
            .try_update(Relaxed, Relaxed, |value| {
                (value > 0).then(|| value.saturating_sub(frames as u32))
            })
            .is_ok()
    }
}

struct Eq {
    histories: [[[[f32; 2]; 2]; MAX_TRACKS]; BANDS],
    current: [[f32; MAX_TRACKS]; BANDS],
    shape: [[f32; 3]; BANDS],
    requested_shape: [[f32; 3]; BANDS],
}

impl Eq {
    fn new() -> Self {
        Self {
            histories: [[[[0.0; 2]; 2]; MAX_TRACKS]; BANDS],
            current: [[0.0; MAX_TRACKS]; BANDS],
            shape: [[0.0; 3]; BANDS],
            requested_shape: [[0.0; 3]; BANDS],
        }
    }

    fn run(&mut self, block: &mut Block<'_>, stage: &mut StageContext<'_>) -> Reading {
        let mut reading = Reading::default();
        let input = Analysis::measure(block.audio, block.tracks, block.frames);
        reading.input = input.sum_peak;
        reading.correlation = input.correlation();
        let mut budget = stage.params.channels;
        for band in 0..BANDS {
            let param = EQ_START + band * 4;
            let shape = stage.value(param).round() as usize;
            let hz = stage.value(param + 1).min(stage.rate * 0.45);
            let gain = stage.value(param + 2);
            let q = stage.value(param + 3);
            let enabled = stage.enabled && shape > 0;
            let requested_shape = [hz, q, shape as f32];
            if stage.params.static_mode
                && !stage.params.freeze
                && self.requested_shape[band] != requested_shape
            {
                stage.coordinator.initialized[band] = false;
                stage.coordinator.weights[band].fill(0.0);
            }
            self.requested_shape[band] = requested_shape;
            let previous = self.shape[band];
            let step = smoothing(stage.rate, 24.0, block.frames);
            let hz = if previous[0] > 0.0 {
                previous[0] + (hz - previous[0]) * step
            } else {
                hz
            };
            let q = if previous[1] > 0.0 {
                previous[1] + (q - previous[1]) * step
            } else {
                q
            };
            if previous[2] != shape as f32 {
                self.histories[band].fill([[0.0; 2]; 2]);
            }
            self.shape[band] = [hz, q, shape as f32];
            let filter = match shape {
                2 => Biquad::cut(stage.rate, hz, 0.707, 5),
                3 => Biquad::cut(stage.rate, hz, 0.707, 4),
                _ => Biquad::band(stage.rate, hz, q),
            };
            for i in 0..block.tracks {
                for frame in 0..block.frames {
                    for channel in 0..2 {
                        block.scratch[i][frame][channel] = filter.sample(
                            block.audio[i][frame][channel],
                            &mut self.histories[band][i][channel],
                        );
                    }
                }
            }
            let analysis = Analysis::measure(block.scratch, block.tracks, block.frames);
            let measured = analysis.contributions();
            let contributions =
                stage
                    .coordinator
                    .update(band, measured, stage.params, stage.rate, block.frames);
            let request = if enabled { amp(gain) - 1.0 } else { 0.0 };
            let targets = distribute(contributions, &budget, request, block.tracks);
            reading.requested[band] = if enabled { gain } else { 0.0 };
            reading.contribution[band] = contributions;
            let mut applied = 0.0;
            let shape_step = smoothing(stage.rate, 15.0, 1);
            for i in 0..block.tracks {
                let x = &mut self.current[band][i];
                for frame in 0..block.frames {
                    *x += (targets[i] - *x) * shape_step;
                    for channel in 0..2 {
                        block.audio[i][frame][channel] +=
                            (*x * block.scratch[i][frame][channel]).clamp(-MAX_POWER, MAX_POWER);
                    }
                }
                applied += measured[i] * *x;
                reading.adjustment[band][i] = db(1.0 + *x);
                budget[i].limit = (budget[i].limit
                    - reading.adjustment[band][i]
                        .abs()
                        .max(db(1.0 + targets[i]).abs()))
                .max(0.0);
            }
            reading.achieved[band] = db(1.0 + applied);
        }
        reading.output = Analysis::measure(block.audio, block.tracks, block.frames).sum_peak;
        reading
    }
}

struct DelaySlot {
    audio: [Frame; MAX_TRACKS],
    direct: Frame,
    audition: Frame,
    master: f32,
    requested: f32,
    contribution: [f32; MAX_TRACKS],
}

impl Default for DelaySlot {
    fn default() -> Self {
        Self {
            audio: [[0.0; 2]; MAX_TRACKS],
            direct: [0.0; 2],
            audition: [0.0; 2],
            master: 1.0,
            requested: 0.0,
            contribution: [0.0; MAX_TRACKS],
        }
    }
}

struct Compressor {
    delay: Box<[DelaySlot]>,
    cursor: usize,
    detector: f32,
    rms: f32,
    gains: [f32; MAX_TRACKS],
}

pub(crate) fn compression(input: f32, threshold: f32, ratio: f32, knee: f32) -> f32 {
    let above = input - threshold;
    let slope = ratio.recip() - 1.0;
    if knee > 0.0 && above.abs() < knee * 0.5 {
        slope * (above + knee * 0.5).powi(2) / (2.0 * knee)
    } else {
        slope * above.max(0.0)
    }
}

impl Compressor {
    fn new(rate: u32) -> Self {
        let delay = latency(rate);
        Self {
            delay: (0..=delay).map(|_| DelaySlot::default()).collect(),
            cursor: 0,
            detector: 0.0,
            rms: 0.0,
            gains: [1.0; MAX_TRACKS],
        }
    }

    fn reset(&mut self) {
        for sample in &mut self.delay {
            *sample = DelaySlot::default();
        }
        self.cursor = 0;
        self.detector = 0.0;
        self.rms = 0.0;
        self.gains.fill(1.0);
    }

    fn run(&mut self, block: &mut Block<'_>, stage: &mut StageContext<'_>) -> Reading {
        let [
            threshold,
            ratio,
            attack,
            release,
            knee,
            makeup,
            rms,
            ahead,
            coupling,
        ] = std::array::from_fn(|i| stage.value(4 + i));
        let analysis = Analysis::measure(block.audio, block.tracks, block.frames);
        let mut observed = analysis.contributions();
        if rms < 0.5 && observed.iter().any(|value| value.abs() > 0.005) {
            for (observed, peak) in observed.iter_mut().zip(analysis.peak_share) {
                *observed = *observed * 0.7 + peak * 0.3;
            }
        }
        let contributions =
            stage
                .coordinator
                .update(0, observed, stage.params, stage.rate, block.frames);
        let mut reading = Reading::default();
        reading.input = analysis.sum_peak;
        reading.correlation = analysis.correlation();
        reading.contribution[0] = contributions;
        let n = self.delay.len();
        let lookahead = (ahead * stage.rate / 1000.0)
            .round()
            .clamp(0.0, (n - 1) as f32) as usize;
        let (rise, fall) = (
            smoothing(stage.rate, attack, 1),
            smoothing(stage.rate, release, 1),
        );
        let rms_step = smoothing(stage.rate, 15.0, 1);
        let control_step = smoothing(stage.rate, 3.0, 1);
        let makeup = stage.params.channels.map(|participant| {
            if stage.enabled {
                amp((makeup * participant.weight).min(participant.limit))
            } else {
                1.0
            }
        });
        let limits = stage
            .params
            .channels
            .map(|participant| amp(-participant.limit));
        // Sample envelopes drive the bounded solution. Re-solving every 16
        // samples keeps the distribution responsive without per-sample searches.
        let mut targets = [1.0; MAX_TRACKS];
        let mut applied = [1.0_f32; MAX_TRACKS];
        let mut measured_input = 0.0;
        let mut measured_out = 0.0;
        for frame in 0..block.frames {
            let mut sum = [0.0; 2];
            let write = &mut self.delay[self.cursor];
            for (i, track) in block.audio[..block.tracks].iter().enumerate() {
                let value = track[frame];
                write.audio[i] = value;
                sum[0] += value[0];
                sum[1] += value[1];
            }
            write.direct = block.direct[frame];
            write.audition = block.audition[frame];
            write.master = block.master[frame];
            self.rms += (dot(sum, sum) - self.rms) * rms_step;
            let input = if rms >= 0.5 {
                self.rms.max(0.0).sqrt()
            } else {
                sum[0].abs().max(sum[1].abs())
            };
            self.detector +=
                (input - self.detector) * if input > self.detector { rise } else { fall };
            write.requested = compression(db(self.detector), threshold, ratio, knee);
            write.contribution = contributions;
            let dry = (self.cursor + 1) % n;
            let control = (dry + lookahead) % n;
            let requested = if stage.enabled {
                self.delay[control].requested
            } else {
                0.0
            };
            reading.requested[0] = reading.requested[0].min(requested);
            if frame % 16 == 0 {
                let contribution = self.delay[control].contribution;
                reading.contribution[0] = contribution;
                let selective = if coupling > 0.0 {
                    distribute(
                        contribution,
                        &stage.params.channels,
                        amp(requested) - 1.0,
                        block.tracks,
                    )
                } else {
                    [0.0; MAX_TRACKS]
                };
                for i in 0..block.tracks {
                    let participation = stage.params.channels[i];
                    let linked = amp((requested * participation.weight).max(-participation.limit));
                    let distributed = 1.0 + selective[i];
                    targets[i] = linked + (distributed - linked) * coupling * 0.01;
                }
            }
            let delayed = &self.delay[dry];
            block.direct[frame] = delayed.direct;
            block.audition[frame] = delayed.audition;
            block.master[frame] = delayed.master;
            let mut input = [0.0; 2];
            let mut output = [0.0; 2];
            for i in 0..block.tracks {
                self.gains[i] += (targets[i] - self.gains[i]) * control_step;
                if stage.params.channels[i].weight == 0.0 {
                    self.gains[i] = 1.0;
                }
                let raw = delayed.audio[i];
                self.gains[i] = self.gains[i].max(limits[i]);
                let processed = raw.map(|x| x * self.gains[i]);
                block.audio[i][frame] = processed.map(|x| x * makeup[i]);
                block.scratch[i][frame] = raw;
                for ch in 0..2 {
                    input[ch] += raw[ch];
                    output[ch] += processed[ch];
                }
                applied[i] = applied[i].min(self.gains[i]);
            }
            measured_input += dot(input, input);
            measured_out += dot(output, output);
            self.cursor = dry;
        }
        if measured_input > 1e-10 {
            reading.achieved[0] = db((measured_out / measured_input).max(0.0).sqrt());
        }
        reading.adjustment[0] = applied.map(db);
        reading.output = Analysis::measure(block.audio, block.tracks, block.frames).sum_peak;
        reading
    }
}

pub(crate) fn eq_curve(
    device: Device,
    effect: &Effect,
    gains: [f32; BANDS],
) -> impl Fn(f32) -> f32 + use<> {
    let rate = 48000.0;
    let bands = std::array::from_fn::<_, BANDS, _>(|band| {
        let base = EQ_START + band * 4;
        let hz = device.value(effect, base + 1);
        let q = device.value(effect, base + 3);
        match device.value(effect, base).round() as usize {
            0 => (0.0, Biquad::band(rate, hz, q)),
            2 => (amp(gains[band]) - 1.0, Biquad::cut(rate, hz, 0.707, 5)),
            3 => (amp(gains[band]) - 1.0, Biquad::cut(rate, hz, 0.707, 4)),
            _ => (amp(gains[band]) - 1.0, Biquad::band(rate, hz, q)),
        }
    });
    move |hz| {
        db(bands
            .iter()
            .map(|(amount, filter)| {
                let [re, im] = filter.response(TAU * hz / rate);
                (1.0 + re * amount).hypot(im * amount)
            })
            .product::<f32>())
    }
}

pub(crate) fn latency(rate: u32) -> usize {
    (rate as f32 * BUFFER_MS / 1000.0).round() as usize
}

struct Block<'a> {
    audio: &'a mut Audio,
    scratch: &'a mut Audio,
    direct: &'a mut [Frame],
    audition: &'a mut [Frame],
    master: &'a mut [f32],
    tracks: usize,
    frames: usize,
}
struct StageContext<'a> {
    device: Device,
    effect: &'a Effect,
    params: &'a Parameters,
    coordinator: &'a mut Coordinator,
    beat: f64,
    rate: f32,
    enabled: bool,
}
impl StageContext<'_> {
    fn value(&self, index: usize) -> f32 {
        self.device.value_at(self.effect, index, Some(self.beat))
    }
}

trait Distributed: Send {
    fn process(&mut self, block: &mut Block<'_>, context: &mut StageContext<'_>) -> Reading;
    fn reset(&mut self);
}
impl Distributed for Eq {
    fn process(&mut self, block: &mut Block<'_>, context: &mut StageContext<'_>) -> Reading {
        self.run(block, context)
    }
    fn reset(&mut self) {
        self.histories.fill([[[0.0; 2]; 2]; MAX_TRACKS]);
    }
}
impl Distributed for Compressor {
    fn process(&mut self, block: &mut Block<'_>, context: &mut StageContext<'_>) -> Reading {
        self.run(block, context)
    }
    fn reset(&mut self) {
        Compressor::reset(self);
    }
}

/// Each instance owns its distribution and processor. No stage writes to
/// channel devices, faders or automation. Dependencies are the ordered DAG
/// channel inserts -> post-fader Matrix stages -> Master inserts.
struct Stage {
    index: usize,
    device: Device,
    dsp: Box<dyn Distributed>,
    coordinator: Coordinator,
    meter: std::sync::Arc<Meter>,
}

pub(crate) struct Engine {
    stages: Vec<Stage>,
    audio: Box<Audio>,
    scratch: Box<Audio>,
    dry: Box<Audio>,
    rate: u32,
    live: bool,
    audition_mix: f32,
}

impl Engine {
    pub(crate) fn new(project: &Project, rate: u32, live: bool) -> Option<Self> {
        let stages: Vec<_> = project
            .effects
            .iter()
            .enumerate()
            .filter_map(|(index, effect)| {
                let device = crate::core_library::identify(effect)?;
                let kind = kind(device.id)?;
                let latency = if kind == Kind::Compressor {
                    latency(rate)
                } else {
                    0
                };
                Some(Stage {
                    index,
                    device,
                    coordinator: Coordinator::default(),
                    meter: std::sync::Arc::new(Meter::new(latency)),
                    dsp: match kind {
                        Kind::Eq => Box::new(Eq::new()),
                        Kind::Compressor => Box::new(Compressor::new(rate)),
                    },
                })
            })
            .collect();
        (!stages.is_empty()).then(|| Self {
            stages,
            audio: Box::new([[[0.0; 2]; BLOCK]; MAX_TRACKS]),
            scratch: Box::new([[[0.0; 2]; BLOCK]; MAX_TRACKS]),
            dry: Box::new([[[0.0; 2]; BLOCK]; MAX_TRACKS]),
            rate,
            live,
            audition_mix: 0.0,
        })
    }

    pub(crate) fn meter(&self, index: usize) -> Option<std::sync::Arc<Meter>> {
        self.stages
            .iter()
            .find(|x| x.index == index)
            .map(|x| x.meter.clone())
    }
    pub(crate) fn latency(&self) -> usize {
        self.stages.iter().map(|x| x.meter.latency).sum()
    }

    pub(crate) fn reset(&mut self) {
        for stage in &mut self.stages {
            stage.dsp.reset();
        }
    }

    pub(crate) fn channel(&mut self, track: usize) -> &mut [Frame; BLOCK] {
        &mut self.audio[track]
    }

    pub(crate) fn run(
        &mut self,
        project: &Project,
        beat: f64,
        direct: &mut [Frame],
        master: &mut [f32],
    ) {
        let frames = direct.len();
        let tracks = project.tracks.len();
        // Audition the first held stage in chain order. Other stages retain and
        // receive the normal signal; replace the final monitor mix only.
        let mut audition = None;
        let mut difference = [[0.0; 2]; BLOCK];
        for stage in &mut self.stages {
            let effect = &project.effects[stage.index];
            let params = Parameters::read(stage.device, effect, beat, tracks);
            let hear =
                self.live && stage.meter.delta(frames) && audition.is_none() && effect.enabled;
            if hear && stage.meter.latency == 0 {
                for (copy, source) in self.dry[..tracks]
                    .iter_mut()
                    .zip(self.audio[..tracks].iter())
                {
                    copy[..frames].copy_from_slice(&source[..frames]);
                }
            }
            let mut block = Block {
                audio: &mut self.audio,
                scratch: &mut self.scratch,
                direct,
                audition: &mut difference[..frames],
                master,
                tracks,
                frames,
            };
            let mut context = StageContext {
                device: stage.device,
                effect,
                params: &params,
                coordinator: &mut stage.coordinator,
                beat,
                rate: self.rate as f32,
                enabled: effect.enabled,
            };
            let reading = stage.dsp.process(&mut block, &mut context);
            if hear {
                let dry = if stage.meter.latency == 0 {
                    &self.dry
                } else {
                    &self.scratch
                };
                for (dry, wet) in dry[..tracks].iter().zip(self.audio[..tracks].iter()) {
                    for (sample, (a, b)) in
                        difference.iter_mut().zip(dry.iter().zip(wet)).take(frames)
                    {
                        sample[0] += a[0] - b[0];
                        sample[1] += a[1] - b[1];
                    }
                }
                audition = Some(stage.index);
            }
            if self.live {
                stage.meter.publish(reading);
            }
        }
        let audition = if audition.is_some() { 1.0 } else { 0.0 };
        if audition > 0.0 || self.audition_mix > 0.0 {
            let step = 1.0 / (self.rate as f32 * 0.005).max(1.0);
            for (i, output) in direct.iter_mut().enumerate() {
                if self.audition_mix < audition {
                    self.audition_mix = (self.audition_mix + step).min(audition);
                } else {
                    self.audition_mix = (self.audition_mix - step).max(audition);
                }
                let normal = 1.0 - self.audition_mix;
                for ch in 0..2 {
                    output[ch] = output[ch] * normal + difference[i][ch] * self.audition_mix;
                }
                for track in &mut self.audio[..tracks] {
                    track[i][0] *= normal;
                    track[i][1] *= normal;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{core_library, effects::MASTER, project::Track};

    fn session(tracks: usize, processors: &[&str]) -> Project {
        let mut project = Project::empty();
        project.tracks = (0..tracks)
            .map(|i| Track::new(format!("Channel {}", i + 1), i, None, 0))
            .collect();
        project.effects = processors
            .iter()
            .map(|key| core_library::find(key).unwrap().make(MASTER))
            .collect();
        project
    }

    fn control(project: &mut Project, processor: usize, id: u32, value: f64) {
        let effect = &mut project.effects[processor];
        let device = core_library::identify(effect).unwrap();
        let control = effect
            .controls
            .iter_mut()
            .find(|item| item.id == id)
            .unwrap();
        control.value = device.normalized(id, value).unwrap();
    }

    #[test]
    fn overlapping_eq_targets_the_requested_frequency_and_preserves_cancellation() {
        let mut project = session(3, &[EQ]);
        control(&mut project, 0, 5, 1000.0);
        control(&mut project, 0, 6, -6.0);
        control(&mut project, 0, 7, 4.0);
        let rate = 48_000;
        let mut engine = Engine::new(&project, rate, false).unwrap();
        let frames = 96;
        let mut original = 0.0;
        let mut processed = 0.0;
        let mut unrelated = 0.0;
        let mut unrelated_dry = 0.0;
        for block in 0..360 {
            for i in 0..frames {
                let t = (block * frames + i) as f32 / rate as f32;
                let tone = (TAU * 1000.0 * t).sin();
                engine.channel(0)[i] = [tone * 0.45; 2];
                engine.channel(1)[i] = [tone * 0.25; 2];
                engine.channel(2)[i] = [(TAU * 125.0 * t).sin() * 0.2; 2];
            }
            engine.run(&project, 0.0, &mut [[0.0; 2]; 96], &mut [1.0; 96]);
            if block >= 300 {
                for i in 0..frames {
                    let t = (block * frames + i) as f32 / rate as f32;
                    let target = (TAU * 1000.0 * t).sin();
                    let other = (TAU * 125.0 * t).sin();
                    original += target * target * 0.7;
                    processed += target * (engine.channel(0)[i][0] + engine.channel(1)[i][0]);
                    unrelated += other * engine.channel(2)[i][0];
                    unrelated_dry += other * other * 0.2;
                }
            }
        }
        let cut = db(processed / original);
        let other = db(unrelated / unrelated_dry);
        println!(
            "Matrix EQ: 1 kHz target -6.00 dB, achieved {cut:.3} dB; unrelated tone {other:+.3} dB"
        );
        assert!((cut + 6.0).abs() < 0.12);
        assert!(other.abs() < 0.1);

        let mut engine = Engine::new(&project, rate, false).unwrap();
        for block in 0..80 {
            for i in 0..frames {
                let tone = (TAU * 1000.0 * (block * frames + i) as f32 / rate as f32).sin();
                engine.channel(0)[i] = [tone; 2];
                engine.channel(1)[i] = [-tone; 2];
            }
            engine.run(&project, 0.0, &mut [[0.0; 2]; 96], &mut [1.0; 96]);
            for i in 0..frames {
                assert_eq!(engine.channel(0)[i][0] + engine.channel(1)[i][0], 0.0);
            }
        }
    }

    #[test]
    fn compressor_matches_linked_transfer_and_selective_protection() {
        let mut project = session(2, &[COMPRESSOR]);
        control(&mut project, 0, 4, -12.0);
        control(&mut project, 0, 5, 4.0);
        control(&mut project, 0, 6, 1.0);
        control(&mut project, 0, 8, 0.0);
        let target = compression(db(0.68), -12.0, 4.0, 0.0);
        for coupling in [0.0, 100.0] {
            control(&mut project, 0, 12, coupling);
            if coupling > 0.0 {
                control(&mut project, 0, channel_id(1, 2), 100.0);
            }
            let mut engine = Engine::new(&project, 48_000, true).unwrap();
            let meter = engine.meter(0).unwrap();
            for _ in 0..350 {
                engine.channel(0).fill([0.6; 2]);
                engine.channel(1).fill([0.08; 2]);
                engine.run(&project, 0.0, &mut [[0.0; 2]; BLOCK], &mut [1.0; BLOCK]);
            }
            let a = engine.channel(0)[BLOCK - 1][0];
            let b = engine.channel(1)[BLOCK - 1][0];
            let reduction = db((a + b) / 0.68);
            let quiet_gain = db(b / 0.08);
            println!(
                "Matrix Compressor: coupling {coupling}%, requested {target:.3} dB, measured {reduction:.3} dB, quiet channel {quiet_gain:.3} dB"
            );
            assert!((reduction - target).abs() < 0.12);
            if coupling > 0.0 {
                assert_eq!(b, 0.08);
            } else {
                assert!((quiet_gain - target).abs() < 0.12);
            }
            assert!((meter.read().unwrap().achieved[0] - target).abs() < 0.12);
        }
    }

    #[test]
    fn lookahead_reduces_transient_and_stacked_bypass_preserves_alignment() {
        let mut project = session(2, &[COMPRESSOR]);
        control(&mut project, 0, 4, -20.0);
        control(&mut project, 0, 5, 8.0);
        control(&mut project, 0, 6, 0.2);
        control(&mut project, 0, 8, 0.0);
        control(&mut project, 0, 12, 0.0);
        let mut onset = [0.0_f32; 2];
        let rate = 48_000;
        for (scenario, lookahead) in [0.0, 10.0].into_iter().enumerate() {
            control(&mut project, 0, 11, lookahead);
            let mut engine = Engine::new(&project, rate, false).unwrap();
            for start in (0..1536).step_by(64) {
                for i in 0..64 {
                    engine.channel(0)[i] = [if (512..560).contains(&(start + i)) {
                        0.75
                    } else {
                        0.0
                    }; 2];
                }
                engine.run(&project, 0.0, &mut [[0.0; 2]; 64], &mut [1.0; 64]);
                for i in 0..64 {
                    if (512 + engine.latency()..522 + engine.latency()).contains(&(start + i)) {
                        onset[scenario] = onset[scenario].max(engine.channel(0)[i][0]);
                    }
                }
            }
        }
        println!(
            "Matrix Compressor onset: {:.3} full-scale without lookahead, {:.3} with 10 ms",
            onset[0], onset[1]
        );
        assert!(onset[1] < onset[0] * 0.8);

        let mut project = session(2, &[COMPRESSOR, COMPRESSOR]);
        for effect in &mut project.effects {
            effect.enabled = false;
        }
        let mut engine = Engine::new(&project, rate, false).unwrap();
        let delay = engine.latency();
        assert_eq!(delay, 960);
        for start in (0..1280).step_by(64) {
            let mut direct = [[0.0; 2]; 64];
            let mut master = [0.0; 64];
            for i in 0..64 {
                engine.channel(0)[i] = [0.0; 2];
                engine.channel(1)[i] = [0.0; 2];
            }
            if start == 0 {
                engine.channel(0)[0] = [0.4, -0.2];
                engine.channel(1)[0] = [-0.3, 0.1];
                direct[0] = [0.2; 2];
                master[0] = 0.5;
            }
            engine.run(&project, 0.0, &mut direct, &mut master);
            for i in 0..64 {
                let impulse = start + i == delay;
                assert_eq!(
                    engine.channel(0)[i],
                    if impulse { [0.4, -0.2] } else { [0.0; 2] }
                );
                assert_eq!(
                    engine.channel(1)[i],
                    if impulse { [-0.3, 0.1] } else { [0.0; 2] }
                );
                assert_eq!(direct[i], if impulse { [0.2; 2] } else { [0.0; 2] });
                assert_eq!(
                    master[i],
                    if impulse {
                        0.5
                    } else if start + i < delay {
                        1.0
                    } else {
                        0.0
                    }
                );
            }
        }
    }

    #[test]
    #[ignore = "reports wall-clock cost without a machine-dependent threshold"]
    fn matrix_realtime_profile() {
        let mut project = session(24, &[EQ, COMPRESSOR]);
        for id in [6, 10, 14, 18] {
            control(&mut project, 0, id, -3.0);
        }
        for (rate, frames) in [(44_100, 32), (48_000, 64), (96_000, 128)] {
            let mut engine = Engine::new(&project, rate, true).unwrap();
            let mut seed = 37_u32;
            let mut source = [[0.0; 2]; BLOCK];
            for sample in &mut source {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                *sample = [(seed as f32 / u32::MAX as f32 - 0.5) * 0.16; 2];
            }
            let mut cpu = std::time::Duration::ZERO;
            let mut worst: f32 = 0.0;
            for block in 0..2400 {
                for track in 0..24 {
                    for i in 0..frames {
                        let a = source[(i + track * 11 + block * 5) % BLOCK][0];
                        let b = source[(i + track * 9 + block * 7) % BLOCK][0];
                        engine.channel(track)[i] = [a, b];
                    }
                }
                let start = std::time::Instant::now();
                engine.run(
                    &project,
                    0.0,
                    &mut [[0.0; 2]; BLOCK][..frames],
                    &mut [1.0; BLOCK][..frames],
                );
                let elapsed = start.elapsed();
                worst = worst.max(elapsed.as_secs_f32() * rate as f32 / frames as f32);
                cpu += elapsed;
                for track in 0..24 {
                    assert!(
                        engine.channel(track)[..frames]
                            .iter()
                            .flatten()
                            .all(|sample| sample.is_finite() && sample.abs() <= 2.0)
                    );
                }
            }
            let realtime = 2400.0 * frames as f64 / rate as f64;
            println!(
                "{rate} Hz, {frames} frames, 24 stereo tracks: {:.1}% of real time average, {:.1}% max wall-clock block",
                cpu.as_secs_f64() / realtime * 100.0,
                worst * 100.0
            );
        }
    }
}
