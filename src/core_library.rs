use crate::effects::{Control, Effect};
use crate::project::{Clip, Note, Project, Source};
use std::f32::consts::TAU;
use std::sync::{Arc, OnceLock};
pub(crate) mod advanced;
pub(crate) mod eq12;
pub(crate) mod mix_processing;

#[derive(Clone, Copy)]
pub(crate) struct Device {
    pub id: &'static str,
    pub name: &'static str,
    pub family: &'static str,
    pub midi: bool,
    parameters: &'static [Parameter],
}

pub(crate) type Parameter = (&'static str, f64, f64, f64, i32, &'static str);

pub(crate) const SATURATION_CURVE_ID: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SaturationCurve {
    Tape,
    SoftSine,
    Tube,
    SoftClip,
    HardClip,
    Fold,
}

impl SaturationCurve {
    pub const ALL: [Self; 6] = [
        Self::Tape,
        Self::SoftSine,
        Self::Tube,
        Self::SoftClip,
        Self::HardClip,
        Self::Fold,
    ];
    const STEPS: i32 = Self::ALL.len() as i32 - 1;

    pub fn from_index(value: f32) -> Self {
        Self::ALL[value.round().clamp(0.0, Self::STEPS as f32) as usize]
    }

    #[cfg(test)]
    fn normalized(self) -> f64 {
        self as u32 as f64 / f64::from(Self::STEPS)
    }

    pub fn shape(self, driven: f32) -> f32 {
        match self {
            Self::Tape => driven.tanh(),
            Self::SoftSine => driven.clamp(-TAU * 0.25, TAU * 0.25).sin(),
            Self::Tube => {
                const BIAS: f32 = 0.35;
                const CENTER: f32 = 0.336_375_53; // tanh(BIAS)
                ((driven + BIAS).tanh() - CENTER) / (1.0 + CENTER)
            }
            Self::SoftClip => {
                let x = driven.clamp(-1.0, 1.0);
                x * (1.5 - 0.5 * x * x)
            }
            Self::HardClip => driven.clamp(-1.0, 1.0),
            Self::Fold => 1.0 - ((driven + 1.0).rem_euclid(4.0) - 2.0).abs(),
        }
    }
}

pub(crate) const DEVICES: &[Device] = &[
    Device {
        id: "utility",
        name: "Stereo Utility",
        family: "Gain & routing",
        midi: false,
        parameters: &[
            ("Gain", 0.5, -24.0, 24.0, 0, "dB"),
            ("Width", 0.5, 0.0, 200.0, 0, "%"),
            ("Balance", 0.5, -100.0, 100.0, 0, "%"),
        ],
    },
    Device {
        id: "eq",
        name: "Three-Band EQ",
        family: "Equalizer",
        midi: false,
        parameters: &[
            ("Low", 0.5, -15.0, 15.0, 0, "dB"),
            ("Mid", 0.5, -15.0, 15.0, 0, "dB"),
            ("High", 0.5, -15.0, 15.0, 0, "dB"),
        ],
    },
    Device {
        id: "compressor",
        name: "Bus Compressor",
        family: "Dynamics",
        midi: false,
        parameters: &[
            ("Threshold", 0.65, -48.0, 0.0, 0, "dB"),
            ("Ratio", 0.2, 1.0, 16.0, 0, ":1"),
            ("Attack", 0.17, 0.2, 100.0, 0, "ms"),
            ("Release", 0.2, 30.0, 600.0, 0, "ms"),
            ("Makeup", 0.0, 0.0, 18.0, 0, "dB"),
        ],
    },
    Device {
        id: "drive",
        name: "Tape Drive",
        family: "Saturation",
        midi: false,
        parameters: &[
            ("Drive", 0.25, 0.0, 24.0, 0, "dB"),
            ("Tone", 0.65, 0.0, 100.0, 0, "%"),
            ("Mix", 0.6, 0.0, 100.0, 0, "%"),
            (
                "Curve",
                0.0,
                0.0,
                SaturationCurve::STEPS as f64,
                SaturationCurve::STEPS,
                "",
            ),
        ],
    },
    Device {
        id: "echo",
        name: "Stereo Echo",
        family: "Delay",
        midi: false,
        parameters: &[
            ("Time", 0.25, 30.0, 1000.0, 0, "ms"),
            ("Feedback", 0.36, 0.0, 85.0, 0, "%"),
            ("Crossfeed", 0.6, 0.0, 100.0, 0, "%"),
            ("Mix", 0.25, 0.0, 100.0, 0, "%"),
        ],
    },
    Device {
        id: "transpose",
        name: "Transpose",
        family: "Pitch",
        midi: true,
        parameters: &[("Pitch", 0.5, -24.0, 24.0, 48, "st")],
    },
    Device {
        id: "velocity",
        name: "Velocity",
        family: "Dynamics",
        midi: true,
        parameters: &[
            ("Scale", 0.5, 0.0, 200.0, 0, "%"),
            ("Offset", 0.5, -63.0, 63.0, 126, ""),
        ],
    },
    Device {
        id: "repeat",
        name: "Note Repeat",
        family: "Rhythm",
        midi: true,
        parameters: &[
            ("Division", 0.3333333333333333, 0.0, 3.0, 3, ""),
            ("Gate", 0.7, 10.0, 100.0, 0, "%"),
        ],
    },
    Device {
        id: "room-reverb",
        name: "Room Reverb",
        family: "Reverb",
        midi: false,
        parameters: &[
            ("Size", 0.5, 0.0, 100.0, 0, "%"),
            ("Decay", 0.215, 0.2, 10.0, 0, "s"),
            ("Damping", 0.35, 800.0, 12_000.0, 0, "Hz"),
            ("Mix", 0.30, 0.0, 100.0, 0, "%"),
        ],
    },
    Device {
        id: "peak-limiter",
        name: "Peak Limiter",
        family: "Dynamics",
        midi: false,
        parameters: &[
            ("Input", 0.0, 0.0, 18.0, 0, "dB"),
            ("Ceiling", 0.92, -12.0, 0.0, 0, "dB"),
            ("Release", 0.25, 20.0, 500.0, 0, "ms"),
        ],
    },
    Device {
        id: "bass-width",
        name: "Bass Width",
        family: "Gain & routing",
        midi: false,
        parameters: &[
            ("Frequency", 0.5, 40.0, 200.0, 0, "Hz"),
            ("Low Width", 0.0, 0.0, 100.0, 0, "%"),
        ],
    },
    Device {
        id: "high-pass",
        name: "High-Pass Filter",
        family: "Equalizer",
        midi: false,
        parameters: &[
            ("Cutoff", 0.26, 20.0, 600.0, 0, "Hz"),
            ("Mix", 1.0, 0.0, 100.0, 0, "%"),
        ],
    },
    Device {
        id: "short-echo",
        name: "Short Echo",
        family: "Delay",
        midi: false,
        parameters: &[
            ("Time", 0.32, 4.0, 180.0, 0, "ms"),
            ("Feedback", 0.40, 0.0, 78.0, 0, "%"),
            ("Crossfeed", 0.35, 0.0, 100.0, 0, "%"),
            ("Mix", 0.20, 0.0, 100.0, 0, "%"),
            ("Damping", 0.42, 600.0, 12_000.0, 0, "Hz"),
            ("Stereo offset", 0.34, 0.0, 32.0, 0, "ms"),
        ],
    },
    Device {
        id: "parametric-eq",
        name: "Parametric EQ",
        family: "Equalizer",
        midi: false,
        parameters: &[
            ("Frequency", 0.56, 30.0, 16_000.0, 0, "Hz"),
            ("Gain", 0.5, -18.0, 18.0, 0, "dB"),
            ("Q", 0.14, 0.3, 12.0, 0, ""),
        ],
    },
    Device {
        id: "dynamic-eq",
        name: "Resonance Control",
        family: "Dynamics",
        midi: false,
        parameters: &[
            ("Frequency", 0.69, 45.0, 16_000.0, 0, "Hz"),
            ("Q", 0.30, 0.5, 12.0, 0, ""),
            ("Threshold", 0.52, -60.0, 0.0, 0, "dBFS"),
            ("Max cut", 0.28, 0.0, 15.0, 0, "dB"),
            ("Attack", 0.19, 0.5, 40.0, 0, "ms"),
            ("Release", 0.28, 20.0, 400.0, 0, "ms"),
        ],
    },
    Device {
        id: "soft-clip",
        name: "Soft Clipper",
        family: "Dynamics",
        midi: false,
        parameters: &[
            ("Drive", 0.0, 0.0, 18.0, 0, "dB"),
            ("Ceiling", 0.86, -12.0, 0.0, 0, "dBFS"),
        ],
    },
    eq12::DEVICE,
    advanced::SOOTHER,
    advanced::RESONANCE,
    advanced::DE_ESSER,
    advanced::GATE,
    advanced::TRANSIENT,
    advanced::MULTIBAND,
    advanced::CHORUS,
    advanced::AUTOPAN,
    advanced::TILT,
    advanced::CRUSHER,
    Device {
        id: crate::matrix::EQ,
        name: "Matrix EQ",
        family: "Matrix",
        midi: false,
        parameters: crate::matrix::EQ_PARAMETERS,
    },
    Device {
        id: crate::matrix::COMPRESSOR,
        name: "Matrix Compressor",
        family: "Matrix",
        midi: false,
        parameters: crate::matrix::COMP_PARAMETERS,
    },
];

const CHANNEL_UTILITY: Device = Device {
    id: crate::channel_strip::KEY,
    name: "Channel Utility",
    family: "Channel strip",
    midi: false,
    parameters: crate::channel_strip::PARAMETERS,
};

impl Device {
    pub(crate) fn purpose(self) -> &'static str {
        match self.id {
            crate::matrix::EQ => {
                "Matrix EQ analyzes the frequency contribution of individual channels and distributes equalization across them to achieve the requested tonal balance while minimizing unnecessary processing."
            }
            crate::matrix::COMPRESSOR => {
                "Matrix Compressor analyzes individual channel contributions to the combined signal and selectively distributes gain reduction, preserving channels that are not significantly responsible for triggering compression."
            }
            "utility" => "Trim level, stereo width, and left/right balance.",
            "eq" => "Broad low, mid and high tonal balance.",
            "compressor" => "Stereo-linked full-band bus compression.",
            "drive" => "Shape audio with selectable saturation, tone and dry/wet blend.",
            "echo" => "Stereo feedback delay with crossfeed.",
            "short-echo" => "Short stereo echoes and flutters with damping and channel offset.",
            "room-reverb" => "Stereo room ambience, damping, size and decay.",
            "peak-limiter" => "Control sample peaks. Verify true peak with a render.",
            "bass-width" => "Reduce low-frequency side signal while preserving the mono sum.",
            "high-pass" => "Remove rumble or low-band spill with a fixed second-order slope.",
            "parametric-eq" => "One static bell for a specific cut or boost.",
            "dynamic-eq" => "One tuned band that reduces only when it exceeds threshold.",
            "soft-clip" => "Shave sample peaks with a soft knee and ceiling.",
            "transpose" => "Shift MIDI notes by semitones.",
            "velocity" => "Scale and offset MIDI note velocities.",
            "repeat" => "Retrigger MIDI notes at a subdivision with adjustable gate length.",
            eq12::KEY => {
                "Twelve parametric filters per bank with Stereo, Left/Right, or Mid/Side routing. Use band type, enable, frequency, gain and Q, plus shared Adaptive Q, Scale, and Output."
            }
            "spectral-soother" => {
                "Adaptively reduce isolated peaks relative to neighboring analysis bands. Use sensitivity, depth and frequency limits; Delta auditions removed sound."
            }
            "resonance-reducer" => {
                "Two independently tuned dynamic cuts with shared threshold and timing. Use when the ringing frequencies are known."
            }
            "de-esser" => {
                "Reduce sibilance in a selected high-frequency band. Delta isolates the removed signal."
            }
            "gate" => {
                "Expand below threshold to reduce bleed or noise while keeping louder notes intact."
            }
            "transient-shaper" => {
                "Boost or soften attack and sustain independently with parallel mix."
            }
            "multiband-compressor" => {
                "Compress low, mid and high bands independently with movable crossovers."
            }
            "stereo-chorus" => "Modulate short stereo delay taps for thickness and motion.",
            "auto-pan" => "Use an LFO for stereo motion, or set phase to zero for tremolo.",
            "tilt-eq" => "Tilt highs and lows in opposite directions around a pivot.",
            "bit-crusher" => "Reduce sample rate and bit depth for deliberate digital coloration.",
            _ => "",
        }
    }

    pub(crate) fn reports_reduction(self) -> bool {
        matches!(
            self.id,
            "compressor"
                | "peak-limiter"
                | "dynamic-eq"
                | "soft-clip"
                | "spectral-soother"
                | "resonance-reducer"
                | "de-esser"
                | "gate"
                | "transient-shaper"
                | "multiband-compressor"
        )
    }

    pub(crate) fn options(self, id: u32) -> &'static [&'static str] {
        if self.id == crate::channel_strip::KEY && id == crate::channel_strip::POLARITY as u32 {
            return &["Off", "Invert"];
        }
        if crate::matrix::kind(self.id).is_some() {
            return crate::matrix::choices(self.id, id);
        }
        match (self.id, id) {
            (eq12::KEY, id) => eq12::choices(id as usize),
            ("repeat", 0) => &["1/8", "1/16", "1/32", "1/64"],
            ("drive", SATURATION_CURVE_ID) => &[
                "Tape",
                "Soft Sine",
                "Tube",
                "Soft Clip",
                "Hard Clip",
                "Fold",
            ],
            _ => advanced::choices(self.id, id as usize),
        }
    }

    pub(crate) fn range(self, id: u32) -> Option<(f64, f64, &'static str, bool)> {
        if crate::matrix::kind(self.id).is_some()
            && let Some(range) = crate::matrix::range(id)
        {
            return Some(range);
        }
        let &(_, _, min, max, _, unit) = self.parameters.get(id as usize)?;
        Some((min, max, unit, self.logarithmic(id as usize)))
    }

    fn logarithmic(self, index: usize) -> bool {
        index == 0 && matches!(self.id, "parametric-eq" | "dynamic-eq")
            || self.id == eq12::KEY && matches!(eq12::band_parameter(index), Some(1 | 3))
            || advanced::logarithmic(self.id, index)
            || self.id == crate::matrix::EQ
                && index >= crate::matrix::EQ_START
                && matches!((index - crate::matrix::EQ_START) % 4, 1 | 3)
    }

    fn physical(self, index: usize, value: f64) -> f64 {
        let (_, _, min, max, _, _) = self.parameters[index];
        if self.logarithmic(index) {
            min * (max / min).powf(value)
        } else {
            min + (max - min) * value
        }
    }

    pub(crate) fn normalized(self, id: u32, value: f64) -> Option<f64> {
        let (min, max, _, logarithmic) = self.range(id)?;
        if !(min..=max).contains(&value) {
            return None;
        }
        Some(if logarithmic {
            (value / min).ln() / (max / min).ln()
        } else {
            (value - min) / (max - min)
        })
    }

    pub fn make(self, target: usize) -> Effect {
        let mut effect = Effect {
            target,
            path: Default::default(),
            uid: format!("tandem:{}", self.id),
            name: self.name.into(),
            enabled: true,
            xy: [None; 2],
            automation: Vec::new(),
            render_state: None,
            controls: (0..self.parameters.len())
                .map(|index| self.control(index))
                .collect(),
        };
        if let Some(kind) = crate::matrix::kind(self.id) {
            crate::matrix::append_controls(&mut effect, kind);
        }
        effect
    }

    fn control(self, index: usize) -> Control {
        let (name, initial, _, _, steps, _) = self.parameters[index];
        let initial = if self.id == eq12::KEY {
            eq12::initial(index, initial)
        } else {
            initial
        };
        Control {
            id: index as u32,
            name: name.into(),
            value: initial,
            initial,
            steps,
        }
    }

    pub(crate) fn value(self, effect: &Effect, index: usize) -> f32 {
        self.value_at(effect, index, None)
    }

    pub(crate) fn values<const N: usize>(self, effect: &Effect, beat: Option<f64>) -> [f32; N] {
        std::array::from_fn(|index| {
            if index < self.parameters.len() {
                self.value_at(effect, index, beat)
            } else {
                0.0
            }
        })
    }

    pub(crate) fn value_at(self, effect: &Effect, index: usize, beat: Option<f64>) -> f32 {
        let (_, initial, _, _, _, _) = self.parameters[index];
        let initial = if self.id == eq12::KEY {
            eq12::initial(index, initial)
        } else {
            initial
        };
        let value = beat
            .and_then(|beat| {
                let lane = effect
                    .automation
                    .iter()
                    .find(|lane| lane.id == index as u32)?;
                crate::project::envelope(&lane.points, beat).map(f64::from)
            })
            .unwrap_or_else(|| {
                effect
                    .controls
                    .iter()
                    .find(|c| c.id == index as u32)
                    .map_or(initial, |c| c.value)
            });
        self.physical(index, value) as f32
    }

    pub(crate) fn frequency_response(
        self,
        values: [f32; 6],
        rate: f32,
        hz: f32,
        reduction: f32,
    ) -> f32 {
        use mix_processing::Biquad;
        let omega = TAU * hz / rate;
        let pole = |frequency: f32| {
            let z = (-TAU * frequency.min(rate * 0.45) / rate).exp();
            let (sin, cos) = omega.sin_cos();
            let re = 1.0 - z * cos;
            let im = z * sin;
            let norm = (1.0 - z) / (re * re + im * im);
            [re * norm, -im * norm]
        };
        let sum =
            |[re, im]: [f32; 2], amount: f32, direct: f32| [direct + re * amount, im * amount];
        let [re, im] = match self.id {
            "eq" => {
                let [low, mid, high] = [values[0], values[1], values[2]].map(gain);
                let a = sum(pole(220.0), low - mid, high);
                let b = sum(pole(3200.0), mid - high, 0.0);
                [a[0] + b[0], a[1] + b[1]]
            }
            "parametric-eq" => Biquad::peak(rate, values[0], values[2], values[1]).response(omega),
            "high-pass" => {
                let wet = values[1] * 0.01;
                sum(
                    Biquad::high_pass(rate, values[0]).response(omega),
                    wet,
                    1.0 - wet,
                )
            }
            "bass-width" => sum(pole(values[0]), values[1] * 0.01 - 1.0, 1.0),
            "dynamic-eq" => sum(
                Biquad::band(rate, values[0], values[1]).response(omega),
                reduction - 1.0,
                1.0,
            ),
            _ => [1.0, 0.0],
        };
        20.0 * re.hypot(im).max(0.000001).log10()
    }

    pub fn format(self, id: u32, value: f64) -> String {
        let Some((min, max, unit, logarithmic)) = self.range(id) else {
            return format!("{:.0}%", value * 100.0);
        };
        let physical = if logarithmic {
            min * (max / min).powf(value)
        } else {
            min + (max - min) * value
        };
        let steps = self
            .parameters
            .get(id as usize)
            .map_or(0, |parameter| parameter.4);
        let options = self.options(id);
        if !options.is_empty() {
            return options[(physical.round() as usize).min(options.len() - 1)].into();
        }
        if steps > 0 || unit == "%" || unit == "ms" && physical >= 10.0 {
            format!("{physical:.0} {unit}").trim_end().into()
        } else {
            format!("{physical:.1} {unit}").trim_end().into()
        }
    }
}

pub(crate) fn identify(effect: &Effect) -> Option<Device> {
    let id = effect.uid.strip_prefix("tandem:")?;
    effect.path.as_os_str().is_empty().then_some(())?;
    find(id)
}

pub(crate) fn find(key: &str) -> Option<Device> {
    if key == crate::channel_strip::KEY {
        return Some(CHANNEL_UTILITY);
    }
    let key = if key == eq12::LEGACY_KEY {
        eq12::KEY
    } else {
        key
    };
    DEVICES.iter().copied().find(|device| device.id == key)
}

pub(crate) fn restore_saturation_curve(effect: &mut Effect) {
    if let Some(device) = identify(effect).filter(|device| device.id == "drive")
        && effect.controls.len() < 512
        && !effect
            .controls
            .iter()
            .any(|control| control.id == SATURATION_CURVE_ID)
    {
        effect
            .controls
            .push(device.control(SATURATION_CURVE_ID as usize));
    }
}

pub(crate) struct Processor {
    device: Device,
    rate: f32,
    low: [f32; 2],
    high_cut: [f32; 2],
    envelope: f32,
    delay: Vec<[f32; 2]>,
    cursor: usize,
    delay_samples: f32,
    room: Option<Box<crate::stock_reverb::Room>>,
    limiter_gain: f32,
    high_pass_history: [[f32; 4]; 2],
    mix_processor: mix_processing::MixProcessor,
    advanced: Option<Box<advanced::Advanced>>,
    eq: Option<Box<eq12::Processor>>,
    saturation: Option<(SaturationCurve, SaturationCurve, f32)>,
    tube_dc: [f32; 2],
}

fn gain(db: f32) -> f32 {
    10_f32.powf(db / 20.0)
}

impl Processor {
    pub fn new(device: Device, rate: u32) -> Self {
        Self {
            device,
            rate: rate as f32,
            low: [0.0; 2],
            high_cut: [0.0; 2],
            envelope: 0.0,
            delay: if matches!(device.id, "echo" | "short-echo") {
                vec![[0.0; 2]; rate as usize + 2]
            } else {
                Vec::new()
            },
            cursor: 0,
            delay_samples: 0.0,
            room: (device.id == "room-reverb")
                .then(|| Box::new(crate::stock_reverb::Room::new(rate))),
            limiter_gain: 1.0,
            high_pass_history: [[0.0; 4]; 2],
            mix_processor: mix_processing::MixProcessor::default(),
            advanced: advanced::Advanced::new(device, rate as f32),
            eq: (device.id == eq12::KEY).then(|| Box::new(eq12::Processor::new())),
            saturation: None,
            tube_dc: [0.0; 2],
        }
    }

    #[cfg(test)]
    pub fn run(&mut self, effect: &Effect, frames: &mut [[f32; 2]]) -> f32 {
        self.run_at(effect, frames, 0.0, false, None)
    }

    pub fn bands(&self) -> Option<advanced::BandReadings> {
        self.advanced
            .as_ref()?
            .readings(self.device.id == "spectral-soother")
    }

    pub fn eq_spectrum(&self) -> Option<&[f32; eq12::SPECTRUM_BINS]> {
        self.eq.as_ref().map(|eq| eq.spectrum())
    }

    pub fn run_at(
        &mut self,
        effect: &Effect,
        frames: &mut [[f32; 2]],
        beat: f64,
        analyze: bool,
        audition: Option<eq12::Audition>,
    ) -> f32 {
        if let Some(eq) = &mut self.eq {
            eq.run(effect, frames, self.rate, beat, analyze, audition);
            return 1.0;
        }
        if let Some(processor) = &mut self.advanced {
            return processor.run(self.device, effect, frames, beat, self.rate);
        }
        let value = |index| self.device.value_at(effect, index, Some(beat));
        let pole = |hz: f32| 1.0 - (-TAU * hz.min(self.rate * 0.45) / self.rate).exp();
        let mut minimum_gain = 1.0_f32;
        match self.device.id {
            "parametric-eq" => {
                self.mix_processor
                    .peak_eq(frames, self.rate, value(0), value(2), value(1))
            }
            "dynamic-eq" => {
                minimum_gain =
                    self.mix_processor
                        .de_resonate(frames, self.rate, std::array::from_fn(value))
            }
            "soft-clip" => {
                minimum_gain = self
                    .mix_processor
                    .soft_clip(frames, gain(value(0)), gain(value(1)))
            }
            "high-pass" => {
                let (b0, a1, a2) =
                    mix_processing::Biquad::high_pass(self.rate, value(0)).high_pass_coefficients();
                let wet = value(1) * 0.01;
                for frame in frames {
                    for (sample, history) in frame.iter_mut().zip(&mut self.high_pass_history) {
                        let [x1, x2, y1, y2] = *history;
                        let filtered = b0 * (*sample - 2.0 * x1 + x2) - a1 * y1 - a2 * y2;
                        *history = [*sample, x1, filtered, y1];
                        *sample += (filtered - *sample) * wet;
                    }
                }
            }
            "bass-width" => {
                let step = pole(value(0));
                let amount = 1.0 - value(1) * 0.01;
                for [left, right] in frames {
                    let side = (*left - *right) * 0.5;
                    self.low[0] += step * (side - self.low[0]);
                    let correction = self.low[0] * amount;
                    *left -= correction;
                    *right += correction;
                }
            }
            "room-reverb" => {
                if let Some(room) = &mut self.room {
                    room.run(frames, value(0), value(1), value(2), value(3) * 0.01);
                }
            }
            "peak-limiter" => {
                let (drive, ceiling) = (gain(value(0)), gain(value(1)));
                let release = 1.0 - (-1000.0 / (value(2) * self.rate)).exp();
                for frame in frames {
                    let peak = frame[0].abs().max(frame[1].abs()) * drive;
                    let required = (ceiling / peak.max(ceiling)).min(1.0);
                    self.limiter_gain =
                        (self.limiter_gain + (1.0 - self.limiter_gain) * release).min(required);
                    minimum_gain = minimum_gain.min(self.limiter_gain);
                    for sample in frame {
                        *sample *= drive * self.limiter_gain;
                    }
                }
            }
            "utility" => {
                let amp = gain(value(0));
                let width = value(1) * 0.01;
                let balance = value(2) * 0.01;
                for [l, r] in frames {
                    let mid = (*l + *r) * 0.5;
                    let side = (*l - *r) * 0.5 * width;
                    *l = (mid + side) * amp * (1.0 - balance.max(0.0));
                    *r = (mid - side) * amp * (1.0 + balance.min(0.0));
                }
            }
            "eq" => {
                let [bass, mid, treble] = [gain(value(0)), gain(value(1)), gain(value(2))];
                let (bottom, top) = (pole(220.0), pole(3200.0));
                for frame in frames {
                    for (channel, sample) in frame.iter_mut().enumerate() {
                        self.low[channel] += (*sample - self.low[channel]) * bottom;
                        self.high_cut[channel] += (*sample - self.high_cut[channel]) * top;
                        *sample = self.low[channel] * bass
                            + (self.high_cut[channel] - self.low[channel]) * mid
                            + (*sample - self.high_cut[channel]) * treble;
                    }
                }
            }
            "compressor" => {
                let (threshold, ratio, makeup) = (value(0), value(1), gain(value(4)));
                let attack = 1.0 - (-1000.0 / (value(2) * self.rate)).exp();
                let release = 1.0 - (-1000.0 / (value(3) * self.rate)).exp();
                for frame in frames {
                    let peak = frame[0].abs().max(frame[1].abs());
                    self.envelope += (peak - self.envelope)
                        * if peak > self.envelope {
                            attack
                        } else {
                            release
                        };
                    let above = (20.0 * self.envelope.max(1e-8).log10() - threshold).max(0.0);
                    let reduction = gain(above * (ratio.recip() - 1.0));
                    minimum_gain = minimum_gain.min(reduction);
                    let level = reduction * makeup;
                    *frame = [frame[0] * level, frame[1] * level];
                }
            }
            "drive" => {
                let (drive, mix) = (gain(value(0)), value(2) * 0.01);
                let tone = pole(460.0 + value(1) * 155.0);
                let mode = SaturationCurve::from_index(value(SATURATION_CURVE_ID as usize));
                let (previous, current, blend) = self.saturation.get_or_insert((mode, mode, 1.0));
                if *current != mode {
                    (*previous, *current, *blend) = (*current, mode, 0.0);
                }
                let normalization = drive.sqrt();
                let transition = 1.0 / (self.rate * 0.005).max(1.0);
                let dc_step = pole(8.0);
                for frame in frames {
                    for (channel, sample) in frame.iter_mut().enumerate() {
                        let driven = *sample * drive;
                        let tube = if mode == SaturationCurve::Tube
                            || *blend < 1.0 && *previous == SaturationCurve::Tube
                        {
                            let biased = SaturationCurve::Tube.shape(driven);
                            self.tube_dc[channel] += (biased - self.tube_dc[channel]) * dc_step;
                            biased - self.tube_dc[channel]
                        } else {
                            self.tube_dc[channel] = 0.0;
                            0.0
                        };
                        let shape = |curve: SaturationCurve| {
                            if curve == SaturationCurve::Tube {
                                tube
                            } else {
                                curve.shape(driven)
                            }
                        };
                        let next = shape(mode);
                        let wet = if *blend < 1.0 {
                            let old = shape(*previous);
                            old + (next - old) * *blend
                        } else {
                            next
                        };
                        self.low[channel] += (wet / normalization - self.low[channel]) * tone;
                        *sample += (self.low[channel] - *sample) * mix;
                    }
                    *blend = (*blend + transition).min(1.0);
                }
            }
            "echo" | "short-echo" => {
                let (time, feedback, crossfeed, mix) = (
                    value(0) * self.rate * 0.001,
                    value(1) * 0.01,
                    value(2) * 0.01,
                    value(3) * 0.01,
                );
                let len = self.delay.len();
                let damping = if self.device.id == "short-echo" {
                    pole(value(4))
                } else {
                    1.0
                };
                let stereo_offset = if self.device.id == "short-echo" {
                    value(5) * self.rate * 0.001
                } else {
                    0.0
                };
                if self.delay_samples == 0.0 {
                    self.delay_samples = time;
                }
                for frame in frames {
                    self.delay_samples += (time - self.delay_samples) * 0.002;
                    let taps: [f32; 2] = std::array::from_fn(|channel| {
                        let time = self.delay_samples + stereo_offset * channel as f32;
                        let position = time.floor() as usize;
                        let fraction = time.fract();
                        let a = self.delay[(self.cursor + len - position) % len][channel];
                        let b = self.delay[(self.cursor + len - position - 1) % len][channel];
                        a + (b - a) * fraction
                    });
                    for (filtered, tap) in self.low.iter_mut().zip(taps) {
                        *filtered += (tap - *filtered) * damping;
                    }
                    let [l, r] = self.low;
                    self.delay[self.cursor] = [
                        frame[0] + (l + (r - l) * crossfeed) * feedback,
                        frame[1] + (r + (l - r) * crossfeed) * feedback,
                    ];
                    self.cursor = (self.cursor + 1) % len;
                    frame[0] += (l - frame[0]) * mix;
                    frame[1] += (r - frame[1]) * mix;
                }
            }
            _ => {}
        }
        minimum_gain
    }
}

pub(crate) fn prepare_midi(project: &mut Project) {
    for effect in project.effects.iter().filter(|effect| effect.enabled) {
        let Some(device) = identify(effect).filter(|d| d.midi) else {
            continue;
        };
        let Some(track) = project.tracks.get_mut(effect.target) else {
            continue;
        };
        for clip in track
            .regions
            .iter_mut()
            .map(|region| &mut region.clip)
            .chain(track.slots.iter_mut().flatten())
        {
            let Source::Midi(notes) = &mut clip.source else {
                continue;
            };
            match device.id {
                "transpose" => {
                    let amount = device.value(effect, 0).round() as i16;
                    for note in notes {
                        note.pitch = (i16::from(note.pitch) + amount).clamp(0, 127) as u8;
                    }
                }
                "velocity" => {
                    let scale = device.value(effect, 0) * 0.01;
                    let offset = device.value(effect, 1) / 127.0;
                    for note in notes {
                        note.velocity = (note.velocity * scale + offset).clamp(1.0 / 127.0, 1.0);
                    }
                }
                "repeat" => {
                    let step = [0.5, 0.25, 0.125, 0.0625][device.value(effect, 0).round() as usize];
                    let gate = f64::from(device.value(effect, 1)) * 0.01;
                    const MAX_RENDER_NOTES: usize = 8192;
                    let mut additional = MAX_RENDER_NOTES.saturating_sub(notes.len());
                    let mut repeats = Vec::with_capacity(notes.len());
                    for note in notes.iter() {
                        let count = (note.length / step).ceil().clamp(1.0, 128.0) as usize;
                        if count - 1 > additional {
                            repeats.push(note.clone());
                            continue;
                        }
                        additional -= count - 1;
                        for n in 0..count {
                            let start = n as f64 * step;
                            let length = (note.length - start).min(step * gate);
                            if length > 0.0 {
                                repeats.push(Note {
                                    beat: note.beat + start,
                                    length,
                                    ..note.clone()
                                });
                            }
                        }
                    }
                    *notes = repeats;
                }
                _ => {}
            }
        }
    }
}

const FOUNDRY: &[(&str, &str, f64)] = &[
    ("Foundry Kick", "Kick", 0.48),
    ("Foundry Snare", "Snare", 0.42),
    ("Foundry Tight Hat", "Hi-hat", 0.11),
    ("Foundry Open Hat", "Hi-hat", 0.44),
    ("Foundry Clap", "Clap", 0.31),
    ("Foundry Shaker", "Percussion", 0.25),
    ("Foundry Rim", "Percussion", 0.19),
    ("Foundry Sub Drop", "Bass", 1.2),
];

pub(crate) fn sample_catalog()
-> impl Iterator<Item = (&'static str, &'static str, &'static str, f64)> {
    FOUNDRY
        .iter()
        .map(|&(name, tag, duration)| (name, tag, "Foundry Drum Kit", duration))
        .chain(
            crate::drum_samples::BANK
                .iter()
                .enumerate()
                .map(|(index, sample)| {
                    (
                        sample.name,
                        sample.category,
                        sample.pack,
                        crate::drum_samples::seconds(index),
                    )
                }),
        )
}

pub(crate) fn sample(index: usize, tempo: f64) -> Option<Clip> {
    const RATE: u32 = 24_000;
    static BANK: OnceLock<Vec<Arc<Vec<[f32; 2]>>>> = OnceLock::new();
    let Some(&(name, _, length)) = FOUNDRY.get(index) else {
        return crate::drum_samples::clip(index - FOUNDRY.len(), tempo);
    };
    let bank = BANK.get_or_init(|| {
        FOUNDRY
            .iter()
            .enumerate()
            .map(|(id, &(_, _, seconds))| {
                let mut seed = 729183_u32 + id as u32;
                let mut bass = 0.0;
                Arc::new(
                    (0..(seconds * f64::from(RATE)) as usize)
                        .map(|sample| {
                            let t = sample as f32 / RATE as f32;
                            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                            let noise = (seed >> 8) as f32 / 8_388_608.0 - 1.0;
                            bass += (noise - bass) * 0.22;
                            let air = noise - bass;
                            let tone = |hz: f32| (TAU * hz * t).sin();
                            let x = match id {
                                0 => {
                                    0.88 * (TAU * (47.0 * t + 2.7 * (1.0 - (-t * 35.0).exp())))
                                        .sin()
                                        * (-t * 11.0).exp()
                                }
                                1 => {
                                    (air * 0.65 + tone(178.0) * (-t * 30.0).exp() * 0.4)
                                        * (-t * 15.0).exp()
                                }
                                2 | 3 => air * 0.5 * (-t * if id == 2 { 56.0 } else { 12.0 }).exp(),
                                4 => {
                                    air * 0.58
                                        * [0.0_f32, 0.011, 0.022, 0.035]
                                            .iter()
                                            .map(|hit| {
                                                if t >= *hit {
                                                    (-(t - hit) * 59.0).exp()
                                                } else {
                                                    0.0
                                                }
                                            })
                                            .sum::<f32>()
                                }
                                5 => air * 0.52 * (t * 65.0).min(1.0) * (-t * 18.0).exp(),
                                6 => (tone(770.0) + tone(1253.0) * 0.6) * 0.4 * (-t * 46.0).exp(),
                                _ => {
                                    (TAU * (33.0 * t + 3.8 * (1.0 - (-t * 7.0).exp()))).sin()
                                        * 0.78
                                        * (-t * 4.0).exp()
                                }
                            };
                            let x = x
                                * (t * 1800.0).min(1.0)
                                * ((seconds as f32 - t) * 125.0).clamp(0.0, 1.0);
                            [x, x]
                        })
                        .collect(),
                )
            })
            .collect()
    });
    Some(Clip::new(
        name.into(),
        length * tempo / 60.0,
        Source::Audio {
            frames: Arc::clone(&bank[index]),
            rate: RATE,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Instrument;

    #[test]
    fn saturation_curves_sound_distinct_and_old_projects_keep_the_tape_curve() {
        let device = DEVICES
            .iter()
            .copied()
            .find(|device| device.id == "drive")
            .unwrap();
        let mut effect = device.make(crate::effects::MASTER);
        effect.controls[0].value = 0.75;
        effect.controls[2].value = 1.0;
        let input: Vec<_> = (0..1024)
            .map(|i| [0.75 * (TAU * 440.0 * i as f32 / 48_000.0).sin(); 2])
            .collect();
        let render = |effect: &Effect| {
            let mut frames = input.clone();
            Processor::new(device, 48_000).run(effect, &mut frames);
            frames
        };
        let tape = render(&effect);
        let mut legacy = effect.clone();
        legacy.controls.pop();
        assert_eq!(render(&legacy), tape);

        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Saturation.nouregen");
        let mut project = Project::empty();
        project.effects.push(legacy);
        crate::project::save(&project, &path).unwrap();
        let restored = crate::project::open(&path).unwrap();
        assert_eq!(restored.effects[0].controls[3].value, 0.0);
        assert_eq!(render(&restored.effects[0]), tape);

        let mut rendered = Vec::new();
        for curve in SaturationCurve::ALL {
            effect.controls[3].value = curve.normalized();
            let frames = render(&effect);
            assert!(frames.iter().flatten().all(|sample| sample.is_finite()));
            assert!(rendered.iter().all(|other| *other != frames));
            rendered.push(frames);
        }
        project.effects[0] = effect;
        crate::project::save(&project, &path).unwrap();
        let reopened = crate::project::open(&path).unwrap();
        assert_eq!(
            reopened.effects[0].controls[3].value,
            SaturationCurve::Fold.normalized()
        );
        assert_eq!(render(&reopened.effects[0]), *rendered.last().unwrap());
    }

    #[test]
    fn high_pass_reduces_sub_energy_and_retains_the_top_end() {
        let device = DEVICES
            .iter()
            .copied()
            .find(|device| device.id == "high-pass")
            .unwrap();
        let effect = device.make(0);
        let energy = |frequency: f32| {
            let mut frames: Vec<_> = (0..9_600)
                .map(|i| [0.25 * (TAU * frequency * i as f32 / 48_000.0).sin(); 2])
                .collect();
            Processor::new(device, 48_000).run(&effect, &mut frames);
            frames[4_800..]
                .iter()
                .map(|frame| frame[0] * frame[0])
                .sum::<f32>()
        };
        assert!(energy(35.0) < energy(3_000.0) * 0.01);
        assert!(energy(3_000.0) > 145.0);
    }

    #[test]
    fn room_reverb_produces_a_stereo_tail_and_limiter_honors_the_ceiling() {
        let reverb = DEVICES
            .iter()
            .copied()
            .find(|device| device.id == "room-reverb")
            .unwrap();
        let effect = reverb.make(0);
        let mut frames = vec![[0.0; 2]; 8192];
        frames[0] = [1.0, 0.0];
        Processor::new(reverb, 48_000).run(&effect, &mut frames);
        assert!(frames[1024..].iter().any(|frame| frame[0].abs() > 0.001));
        assert!(frames[1024..].iter().any(|frame| frame[1].abs() > 0.001));
        assert!(frames.iter().flatten().all(|sample| sample.is_finite()));

        let limiter = DEVICES
            .iter()
            .copied()
            .find(|device| device.id == "peak-limiter")
            .unwrap();
        let effect = limiter.make(0);
        let ceiling = gain(limiter.value(&effect, 1));
        let mut frames = [[2.0, -1.0]; 256];
        Processor::new(limiter, 48_000).run(&effect, &mut frames);
        assert!(
            frames
                .iter()
                .flatten()
                .all(|sample| sample.abs() <= ceiling + 1e-6)
        );
        assert!((frames[0][1] / frames[0][0] + 0.5).abs() < 1e-6);
    }

    #[test]
    fn stock_devices_process_real_audio_and_midi() {
        let mut device = DEVICES[0].make(0);
        device.controls[1].value = 0.0;
        let mut frames = [[0.9, -0.5]; 64];
        Processor::new(DEVICES[0], 48000).run(&device, &mut frames);
        assert!((frames[0][0] - 0.2).abs() < 1e-6);
        assert_eq!(frames[0][0], frames[0][1]);

        let mut project = Project::empty();
        project.tracks.push(crate::project::Track::new(
            "Keys".into(),
            0,
            Some(Instrument::Keys),
            1,
        ));
        project.tracks[0].slots[0] = Some(Clip::new(
            "Note".into(),
            1.0,
            Source::Midi(vec![Note {
                beat: 0.0,
                length: 1.0,
                pitch: 60,
                velocity: 0.8,
            }]),
        ));
        let mut transpose = DEVICES[5].make(0);
        transpose.controls[0].value = 0.75;
        project.effects = vec![transpose, DEVICES[7].make(0)];
        prepare_midi(&mut project);
        let Source::Midi(notes) = &project.tracks[0].slots[0].as_ref().unwrap().source else {
            panic!("Expected MIDI");
        };
        assert_eq!(notes.len(), 4);
        assert!(notes.iter().all(|note| note.pitch == 72));
        assert!(sample(0, 120.0).unwrap().beats > 0.9);
    }
}
