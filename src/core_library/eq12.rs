use super::mix_processing::Biquad;
use super::{Device, Effect, Parameter, gain};
use std::f32::consts::TAU;

pub(crate) const KEY: &str = "eq-twelve";
pub(crate) const LEGACY_KEY: &str = "eq-eight";
pub(crate) const BANDS: usize = 12;
pub(crate) const OUTPUT: usize = 32;
const SECOND_BANK: usize = BANDS * 4 + 1;
const ENABLE: usize = SECOND_BANK + BANDS * 4;
pub(crate) const MODE: usize = ENABLE + BANDS * 2;
pub(crate) const ADAPT_Q: usize = MODE + 1;
pub(crate) const SCALE: usize = MODE + 2;
pub(crate) const ANALYZE: usize = MODE + 3;
pub(crate) const OVERSAMPLE: usize = MODE + 4;
pub(crate) const SPECTRUM_BINS: usize = 96;
pub(crate) const OVERSAMPLING_DELAY: usize = 8;
const FFT_SIZE: usize = 4096;

pub(crate) const FILTERS: &[&str] = &[
    "Off",
    "Bell",
    "Low shelf",
    "High shelf",
    "Low cut 12",
    "High cut 12",
    "Notch",
    "Band pass",
    "Low cut 48",
    "High cut 48",
];
const DEFAULT_HZ: [f64; BANDS] = [
    50.0, 100.0, 220.0, 500.0, 1150.0, 2500.0, 6000.0, 12000.0, 32.0, 350.0, 3700.0, 16000.0,
];

macro_rules! band_names {
    ($prefix:literal; $($n:literal),+) => { [$([
        concat!($prefix, $n, " type"), concat!($prefix, $n, " frequency"),
        concat!($prefix, $n, " gain"), concat!($prefix, $n, " Q"),
        concat!($prefix, $n, " enabled"),
    ]),+] };
}

const NAMES: [[[&str; 5]; BANDS]; 2] = [
    band_names!("Band "; "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12"),
    band_names!("B band "; "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12"),
];

pub(crate) const fn band_id(bank: usize, band: usize, parameter: usize) -> usize {
    if bank == 1 {
        SECOND_BANK + band * 4 + parameter
    } else {
        band * 4 + parameter + if band >= 8 { 1 } else { 0 }
    }
}

pub(crate) const fn enable_id(bank: usize, band: usize) -> usize {
    ENABLE + bank * BANDS + band
}

pub(crate) fn band_parameter(id: usize) -> Option<usize> {
    match id {
        id if id < OUTPUT => Some(id % 4),
        id if (OUTPUT + 1..ENABLE).contains(&id) => Some((id - 1) % 4),
        _ => None,
    }
}

const PARAMETERS: [Parameter; OVERSAMPLE + 1] = {
    let mut all = [("Output", 0.5, -18.0, 18.0, 0, "dB"); OVERSAMPLE + 1];
    let mut bank = 0;
    while bank < 2 {
        let mut band = 0;
        while band < BANDS {
            let names = NAMES[bank][band];
            all[band_id(bank, band, 0)] = (
                names[0],
                1.0 / (FILTERS.len() - 1) as f64,
                0.0,
                (FILTERS.len() - 1) as f64,
                (FILTERS.len() - 1) as i32,
                "",
            );
            all[band_id(bank, band, 1)] = (names[1], 0.5, 20.0, 20000.0, 0, "Hz");
            all[band_id(bank, band, 2)] = (names[2], 0.5, -18.0, 18.0, 0, "dB");
            all[band_id(bank, band, 3)] = (names[3], 0.31, 0.2, 18.0, 0, "Q");
            all[enable_id(bank, band)] =
                (names[4], if band < 8 { 1.0 } else { 0.0 }, 0.0, 1.0, 1, "");
            band += 1;
        }
        bank += 1;
    }
    all[MODE] = ("Mode", 0.0, 0.0, 2.0, 2, "");
    all[ADAPT_Q] = ("Adaptive Q", 0.0, 0.0, 1.0, 1, "");
    all[SCALE] = ("Scale", 0.75, -200.0, 200.0, 0, "%");
    all[ANALYZE] = ("Spectrum", 1.0, 0.0, 1.0, 1, "");
    all[OVERSAMPLE] = ("Oversampling", 0.0, 0.0, 1.0, 1, "");
    all
};

pub(super) const DEVICE: Device = Device {
    id: KEY,
    name: "EQ Twelve",
    family: "Equalizer",
    midi: false,
    parameters: &PARAMETERS,
};

pub(super) fn initial(id: usize, fallback: f64) -> f64 {
    if band_parameter(id) != Some(1) {
        return fallback;
    }
    let band = if id < OUTPUT {
        id / 4
    } else if id < SECOND_BANK {
        (id - 1) / 4
    } else {
        (id - SECOND_BANK) / 4
    };
    (DEFAULT_HZ[band] / 20.0).ln() / 1000.0_f64.ln()
}

pub(super) fn choices(id: usize) -> &'static [&'static str] {
    match id {
        MODE => &["Stereo", "L/R", "M/S"],
        ADAPT_Q | ANALYZE => &["Off", "On"],
        OVERSAMPLE => &["Native", "2×"],
        id if (ENABLE..MODE).contains(&id) => &["Off", "On"],
        id if band_parameter(id) == Some(0) => FILTERS,
        _ => &[],
    }
}

pub(crate) fn upgrade(effect: &mut Effect) {
    if effect.uid != "tandem:eq-eight" || !effect.path.as_os_str().is_empty() {
        return;
    }
    let scale = 7.0 / (FILTERS.len() - 1) as f64;
    for c in &mut effect.controls {
        if (c.id as usize) < OUTPUT && c.id % 4 == 0 {
            c.value *= scale;
            c.initial *= scale;
            c.steps = (FILTERS.len() - 1) as i32;
        }
    }
    for lane in &mut effect.automation {
        if (lane.id as usize) < OUTPUT && lane.id % 4 == 0 {
            for point in &mut lane.points {
                point.value *= scale as f32;
            }
        }
    }
    for id in 0..PARAMETERS.len() {
        if effect.controls.len() == 512 {
            break;
        }
        if !effect
            .controls
            .iter()
            .any(|control| control.id as usize == id)
        {
            effect.controls.push(DEVICE.control(id));
        }
    }
    effect.uid = "tandem:eq-twelve".into();
    if effect.name == "Eight-Band EQ" {
        effect.name = DEVICE.name.into();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Stereo,
    LeftRight,
    MidSide,
}

impl Mode {
    fn from_value(value: f32) -> Self {
        match value.round() as usize {
            1 => Self::LeftRight,
            2 => Self::MidSide,
            _ => Self::Stereo,
        }
    }

    pub(crate) fn labels(self) -> [&'static str; 2] {
        match self {
            Self::Stereo => ["Stereo", ""],
            Self::LeftRight => ["Left", "Right"],
            Self::MidSide => ["Mid", "Side"],
        }
    }

    fn encode(self, [left, right]: [f32; 2]) -> [f32; 2] {
        if self == Self::MidSide {
            [(left + right) * 0.5, (left - right) * 0.5]
        } else {
            [left, right]
        }
    }

    fn decode(self, [a, b]: [f32; 2]) -> [f32; 2] {
        if self == Self::MidSide {
            [a + b, a - b]
        } else {
            [a, b]
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Band {
    pub(crate) enabled: bool,
    pub(crate) kind: usize,
    pub(crate) hz: f32,
    pub(crate) db: f32,
    pub(crate) q: f32,
}

impl Band {
    pub(crate) fn active(self) -> bool {
        self.enabled && self.kind != 0
    }
    pub(crate) fn uses_gain(self) -> bool {
        (1..=3).contains(&self.kind)
    }

    fn filters(self, rate: f32, scale: f32, adapt: bool) -> [Option<Biquad>; 4] {
        if !self.active() {
            return [const { None }; 4];
        }
        let db = self.db * scale;
        let q = if adapt && self.uses_gain() {
            (self.q * (1.0 + db.abs() / 18.0)).min(24.0)
        } else {
            self.q
        };
        let hz = self.hz;
        if self.kind == 8 || self.kind == 9 {
            let kind = if self.kind == 8 { 4 } else { 5 };
            return [0.509_796, 0.601_345, 0.899_976, 2.562_915].map(|pole| {
                Some(Biquad::cut(
                    rate,
                    hz,
                    (pole * q / std::f32::consts::FRAC_1_SQRT_2).clamp(0.1, 24.0),
                    kind,
                ))
            });
        }
        let filter = match self.kind {
            1..=3 if db.abs() < 0.0001 => None,
            1 => Some(Biquad::peak(rate, hz, q, db)),
            2 | 3 => Some(Biquad::shelf(rate, hz, db, self.kind == 3, q)),
            4..=6 => Some(Biquad::cut(rate, hz, q, self.kind)),
            _ => Some(Biquad::band(rate, hz, q)),
        };
        [filter, None, None, None]
    }

    fn audition_filter(self, rate: f32) -> Biquad {
        match self.kind {
            2 | 4 | 8 => Biquad::cut(rate, self.hz, 0.707, 5),
            3 | 5 | 9 => Biquad::cut(rate, self.hz, 0.707, 4),
            _ => Biquad::band(rate, self.hz, self.q),
        }
    }
}

pub(crate) struct Settings {
    pub(crate) banks: [[Band; BANDS]; 2],
    pub(crate) mode: Mode,
    pub(crate) adaptive: bool,
    pub(crate) scale: f32,
    pub(crate) output: f32,
    pub(crate) analyze: bool,
    pub(crate) oversample: bool,
}

impl Settings {
    pub(crate) fn read(effect: &Effect, beat: Option<f64>) -> Self {
        let value = |id| DEVICE.value_at(effect, id, beat);
        let legacy = effect.uid == "tandem:eq-eight";
        let banks = std::array::from_fn(|bank| {
            std::array::from_fn(|band| {
                let id = |parameter| band_id(bank, band, parameter);
                Band {
                    enabled: value(enable_id(bank, band)) >= 0.5,
                    kind: if legacy && bank == 0 && band < 8 {
                        (value(id(0)) * 7.0 / (FILTERS.len() - 1) as f32).round() as usize
                    } else {
                        value(id(0)).round() as usize
                    },
                    hz: value(id(1)),
                    db: value(id(2)),
                    q: value(id(3)),
                }
            })
        });
        Self {
            banks,
            mode: Mode::from_value(value(MODE)),
            adaptive: value(ADAPT_Q) >= 0.5,
            scale: value(SCALE) * 0.01,
            output: value(OUTPUT),
            analyze: value(ANALYZE) >= 0.5,
            oversample: value(OVERSAMPLE) >= 0.5,
        }
    }

    fn filters(&self, bank: usize, rate: f32) -> Filters {
        self.banks[bank].map(|band| band.filters(rate, self.scale, self.adaptive))
    }

    pub(crate) fn response_curve(&self, bank: usize, rate: f32) -> impl Fn(f32) -> f32 + use<> {
        let rate = if self.oversample { rate * 2.0 } else { rate };
        let filters = self.filters(bank, rate);
        let output = self.output;
        let resample = self.oversample.then(|| HalfBand::new().coefficients);
        let response = move |omega| {
            filters
                .iter()
                .flatten()
                .flatten()
                .fold([1.0, 0.0], |[re, im], filter| {
                    let [ar, ai] = filter.response(omega);
                    [re * ar - im * ai, re * ai + im * ar]
                })
        };
        move |hz| {
            let omega = TAU * hz / rate;
            let [mut re, mut im] = response(omega);
            if let Some(coefficients) = resample {
                // Both FIRs contribute the same linear phase to each alias image.
                let fir_gain = |omega: f32| {
                    coefficients
                        .iter()
                        .enumerate()
                        .map(|(i, c)| c * ((i as f32 - OVERSAMPLING_DELAY as f32) * omega).cos())
                        .sum::<f32>()
                        .powi(2)
                };
                let alias = omega + std::f32::consts::PI;
                let [ar, ai] = response(alias);
                let (direct, folded) = (fir_gain(omega), fir_gain(alias));
                re = re * direct + ar * folded;
                im = im * direct + ai * folded;
            }
            20.0 * re.hypot(im).max(1e-6).log10() + output
        }
    }
}

type Filters = [[Option<Biquad>; 4]; BANDS];
type History = [[[f32; 2]; 4]; BANDS];
const FIR_TAPS: usize = OVERSAMPLING_DELAY * 2 + 1;

struct HalfBand {
    coefficients: [f32; FIR_TAPS],
    history: [[f32; 2]; FIR_TAPS],
    cursor: usize,
}

impl HalfBand {
    fn new() -> Self {
        let mut coefficients = std::array::from_fn(|n| {
            let i = n as f32 - OVERSAMPLING_DELAY as f32;
            let phase = TAU * n as f32 / (FIR_TAPS - 1) as f32;
            let window = 0.42 - 0.5 * phase.cos() + 0.08 * (2.0 * phase).cos();
            let sinc = if i == 0.0 {
                0.5
            } else {
                (TAU * 0.25 * i).sin() / (std::f32::consts::PI * i)
            };
            sinc * window
        });
        let norm = coefficients.iter().sum::<f32>();
        coefficients
            .iter_mut()
            .for_each(|coefficient| *coefficient /= norm);
        Self {
            coefficients,
            history: [[0.0; 2]; FIR_TAPS],
            cursor: 0,
        }
    }

    fn push(&mut self, frame: [f32; 2]) -> [f32; 2] {
        self.history[self.cursor] = frame;
        let mut out = [0.0; 2];
        for (i, &coefficient) in self.coefficients.iter().enumerate() {
            let sample = self.history[(self.cursor + FIR_TAPS - i) % FIR_TAPS];
            out[0] += sample[0] * coefficient;
            out[1] += sample[1] * coefficient;
        }
        self.cursor = (self.cursor + 1) % FIR_TAPS;
        out
    }
}

pub(crate) fn spectrum_hz(index: usize) -> f32 {
    20.0 * 1000.0_f32.powf(index as f32 / (SPECTRUM_BINS - 1) as f32)
}

struct Spectrum {
    window: Vec<f64>,
    buffer: Vec<[f64; 2]>,
    cursor: usize,
    levels: [f32; SPECTRUM_BINS],
}

impl Spectrum {
    fn new() -> Self {
        Self {
            window: (0..FFT_SIZE)
                .map(|i| 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / FFT_SIZE as f64).cos())
                .collect(),
            buffer: vec![[0.0; 2]; FFT_SIZE],
            cursor: 0,
            levels: [0.0; SPECTRUM_BINS],
        }
    }

    fn push(&mut self, frames: &[[f32; 2]], rate: f32) {
        for frame in frames {
            let i = self.cursor;
            let index = i.reverse_bits() >> (usize::BITS - FFT_SIZE.ilog2());
            self.buffer[index] = frame.map(|sample| f64::from(sample) * self.window[i]);
            self.cursor += 1;
            if self.cursor != FFT_SIZE {
                continue;
            }
            self.cursor = 0;
            crate::engine::fft_bit_reversed(&mut self.buffer);
            let power = |i: usize| {
                let a = self.buffer[i];
                let b = self.buffer[FFT_SIZE - i];
                a.into_iter()
                    .chain(b)
                    .map(|value| value * value)
                    .sum::<f64>()
            };
            for (i, level) in self.levels.iter_mut().enumerate() {
                let hz = spectrum_hz(i);
                let center = hz / rate * FFT_SIZE as f32;
                let bin = center.round() as usize;
                if bin == 0 || bin >= FFT_SIZE / 2 {
                    *level = 0.0;
                    continue;
                }
                let half_width = (center * 0.037).round() as usize;
                let amount = (bin.saturating_sub(half_width).max(1)
                    ..=(bin + half_width).min(FFT_SIZE / 2 - 1))
                    .map(power)
                    .fold(0.0_f64, f64::max);
                let measured = amount.sqrt() as f32 * (4.0 / (FFT_SIZE as f32 * 2.0_f32.sqrt()));
                *level = measured.max(*level * 0.68);
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Audition {
    pub(crate) bank: usize,
    pub(crate) band: usize,
}

pub(super) struct Processor {
    history: [History; 2],
    configuration: Option<(Mode, bool)>,
    up: HalfBand,
    down: HalfBand,
    spectrum: Spectrum,
    preview: Option<(Audition, Biquad)>,
    preview_history: [[f32; 2]; 2],
    preview_mix: f32,
}

impl Processor {
    pub(super) fn new() -> Self {
        Self {
            history: [[[[0.0; 2]; 4]; BANDS]; 2],
            configuration: None,
            up: HalfBand::new(),
            down: HalfBand::new(),
            spectrum: Spectrum::new(),
            preview: None,
            preview_history: [[0.0; 2]; 2],
            preview_mix: 0.0,
        }
    }

    pub(super) fn spectrum(&self) -> &[f32; SPECTRUM_BINS] {
        &self.spectrum.levels
    }

    pub(super) fn run(
        &mut self,
        effect: &Effect,
        frames: &mut [[f32; 2]],
        rate: f32,
        beat: f64,
        analyze: bool,
        audition: Option<Audition>,
    ) {
        let settings = Settings::read(effect, Some(beat));
        let configuration = (settings.mode, settings.oversample);
        if self.configuration != Some(configuration) {
            self.history = [[[[0.0; 2]; 4]; BANDS]; 2];
            self.up.history.fill([0.0; 2]);
            self.down.history.fill([0.0; 2]);
            self.configuration = Some(configuration);
        }
        let processing_rate = if settings.oversample {
            rate * 2.0
        } else {
            rate
        };
        let first = settings.filters(0, processing_rate);
        let second = (settings.mode != Mode::Stereo).then(|| settings.filters(1, processing_rate));
        let output = gain(settings.output);
        let filter_banks = [&first, second.as_ref().unwrap_or(&first)];
        // Keep state clean for bypassed sections, including after slope changes.
        for (filters, histories) in filter_banks.iter().zip(&mut self.history) {
            for (band, history) in filters.iter().zip(histories) {
                for (filter, state) in band.iter().zip(history) {
                    if filter.is_none() {
                        *state = [0.0; 2];
                    }
                }
            }
        }
        let mut render = |frame: [f32; 2]| {
            let mut signals = settings.mode.encode(frame);
            for ((sample, filters), histories) in
                signals.iter_mut().zip(filter_banks).zip(&mut self.history)
            {
                for (band, states) in filters.iter().zip(histories) {
                    for (filter, state) in band.iter().zip(states) {
                        if let Some(filter) = filter {
                            *sample = filter.sample(*sample, state);
                        }
                    }
                }
            }
            settings.mode.decode(signals).map(|sample| sample * output)
        };
        let audition = audition.filter(|a| {
            a.band < BANDS && a.bank < 2 && (a.bank == 0 || settings.mode != Mode::Stereo)
        });
        if let Some(audition) = audition {
            if self
                .preview
                .as_ref()
                .is_none_or(|(before, _)| *before != audition)
            {
                self.preview_history = [[0.0; 2]; 2];
            }
            self.preview = Some((
                audition,
                settings.banks[audition.bank][audition.band].audition_filter(rate),
            ));
        }
        let step = 1.0 / (rate * 0.005).max(1.0);
        for frame in frames.iter_mut() {
            let dry = *frame;
            *frame = if settings.oversample {
                let even = self.up.push(dry.map(|sample| sample * 2.0));
                let odd = self.up.push([0.0; 2]);
                let sample = self.down.push(render(even));
                self.down.push(render(odd));
                sample
            } else {
                render(dry)
            };
            self.preview_mix = if audition.is_some() {
                (self.preview_mix + step).min(1.0)
            } else {
                (self.preview_mix - step).max(0.0)
            };
            if self.preview_mix > 0.0
                && let Some((a, filter)) = &self.preview
            {
                let mut source = settings.mode.encode(dry);
                if settings.mode != Mode::Stereo {
                    source = [source[a.bank]; 2];
                }
                for ((sample, dry), history) in
                    frame.iter_mut().zip(source).zip(&mut self.preview_history)
                {
                    let focus = filter.sample(dry, history);
                    *sample += (focus - *sample) * self.preview_mix;
                }
            }
        }
        if analyze && settings.analyze {
            self.spectrum.push(frames, rate);
        } else {
            self.spectrum.cursor = 0;
            self.spectrum.levels.fill(0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{self, Breakpoint, Project};

    fn set(effect: &mut Effect, id: usize, value: f64) {
        effect
            .controls
            .iter_mut()
            .find(|control| control.id as usize == id)
            .unwrap()
            .value = DEVICE.normalized(id as u32, value).unwrap();
    }

    fn signal(hz: f32, stereo: f32) -> Vec<[f32; 2]> {
        (0..8192)
            .map(|i| {
                let sample = 0.2 * (TAU * hz * i as f32 / 48_000.0).sin();
                [sample, sample * stereo]
            })
            .collect()
    }

    fn rms(frames: &[[f32; 2]], channel: usize) -> f32 {
        (frames[4096..]
            .iter()
            .map(|frame| frame[channel].powi(2))
            .sum::<f32>()
            / (frames.len() - 4096) as f32)
            .sqrt()
    }

    #[test]
    fn band_twelve_processes_the_selected_lr_or_ms_bank() {
        let mut effect = DEVICE.make(crate::effects::MASTER);
        let band = BANDS - 1;
        set(&mut effect, enable_id(1, band), 1.0);
        set(&mut effect, band_id(1, band, 1), 1000.0);
        set(&mut effect, band_id(1, band, 2), 9.0);
        set(&mut effect, MODE, 1.0);
        let mut audio = signal(1000.0, 1.0);
        let original = audio.clone();
        let mut processor = Processor::new();
        processor.run(&effect, &mut audio, 48_000.0, 0.0, false, None);
        assert!(
            audio
                .iter()
                .zip(&original)
                .all(|(after, before)| after[0] == before[0])
        );
        let expected = Settings::read(&effect, None).response_curve(1, 48_000.0)(1000.0);
        assert!((20.0 * (rms(&audio, 1) / rms(&original, 1)).log10() - expected).abs() < 0.02);
        set(&mut effect, MODE, 2.0);
        audio.clone_from(&original);
        processor.run(&effect, &mut audio, 48_000.0, 0.0, false, None);
        assert_eq!(audio, original);
        audio = signal(1000.0, -1.0);
        processor.run(&effect, &mut audio, 48_000.0, 0.0, false, None);
        assert!((20.0 * (rms(&audio, 0) / rms(&original, 0)).log10() - expected).abs() < 0.02);
        assert!(audio.iter().all(|frame| frame[0] == -frame[1]));
    }

    #[test]
    fn old_eq_project_upgrades_without_changing_filter_choices_or_signal() {
        let mut effect = DEVICE.make(crate::effects::MASTER);
        effect.uid = "tandem:eq-eight".into();
        effect.name = "Eight-Band EQ".into();
        effect.controls.retain(|c| c.id as usize <= OUTPUT);
        for c in &mut effect.controls {
            if c.id < OUTPUT as u32 && c.id % 4 == 0 {
                c.value *= 9.0 / 7.0;
                c.initial = c.value;
                c.steps = 7;
            }
        }
        effect.controls[0].value = 4.0 / 7.0;
        effect.automation.push(crate::effects::ControlAutomation {
            id: 4,
            points: vec![Breakpoint {
                beat: 0.0,
                value: 6.0 / 7.0,
            }],
        });
        let mut earlier = signal(250.0, 0.5);
        let mut later = earlier.clone();
        Processor::new().run(&effect, &mut earlier, 48_000.0, 0.0, false, None);
        let mut project = Project::empty();
        project.effects.push(effect);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Legacy EQ.nouregen");
        project::save(&project, &path).unwrap();
        let reopened = project::open(&path).unwrap();
        let effect = &reopened.effects[0];
        let settings = Settings::read(effect, Some(0.0));
        assert_eq!(effect.name, "EQ Twelve");
        assert_eq!(settings.banks[0][0].kind, 4);
        assert_eq!(settings.banks[0][1].kind, 6);
        assert!(!settings.banks[0][11].active());
        Processor::new().run(effect, &mut later, 48_000.0, 0.0, false, None);
        assert_eq!(earlier, later);
    }

    #[test]
    fn fft_uses_the_output_and_detects_a_signal_that_nulls_in_mono() {
        let mut effect = DEVICE.make(0);
        let mut frames = signal(1000.0, -1.0);
        let mut processor = Processor::new();
        processor.run(&effect, &mut frames, 48_000.0, 0.0, true, None);
        let peak = processor
            .spectrum()
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap();
        assert!((spectrum_hz(peak.0) - 1000.0).abs() < 75.0);
        assert!(*peak.1 > 0.15);
        set(&mut effect, OUTPUT, -6.0);
        let mut quieter = signal(1000.0, -1.0);
        let mut processor = Processor::new();
        processor.run(&effect, &mut quieter, 48_000.0, 0.0, true, None);
        let max = processor.spectrum().iter().copied().fold(0.0, f32::max);
        assert!((20.0 * (max / peak.1).log10() + 6.0).abs() < 0.05);
    }

    #[test]
    fn oversampling_delay_and_actual_response_match_the_controls() {
        let mut effect = DEVICE.make(0);
        set(&mut effect, OVERSAMPLE, 1.0);
        let mut impulse = [[0.0; 2]; 128];
        impulse[0] = [1.0; 2];
        Processor::new().run(&effect, &mut impulse, 48_000.0, 0.0, false, None);
        let peak = impulse
            .iter()
            .enumerate()
            .max_by(|a, b| a.1[0].abs().total_cmp(&b.1[0].abs()))
            .unwrap();
        assert_eq!(peak.0, OVERSAMPLING_DELAY);
        let freq = 19_000.0;
        let original = signal(freq, 1.0);
        let mut frames = original.clone();
        Processor::new().run(&effect, &mut frames, 48_000.0, 0.0, false, None);
        let actual = 20.0 * (rms(&frames, 0) / rms(&original, 0)).log10();
        let chart = Settings::read(&effect, None).response_curve(0, 48_000.0)(freq);
        assert!((chart - actual).abs() < 0.04, "{chart} vs {actual}");
    }
}
