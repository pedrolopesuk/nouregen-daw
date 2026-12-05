use super::mix_processing::Biquad;
use super::{Device, Effect, gain};
use std::f32::consts::TAU;

pub(crate) const ANALYZER_BANDS: usize = 24;
pub(super) const SOOTHER: Device = Device {
    id: "spectral-soother",
    name: "Spectral Soother",
    family: "Resonance suppression",
    midi: false,
    parameters: &[
        ("Sensitivity", 0.29, 0.5, 12.0, 0, "dB"),
        ("Depth", 0.33, 0.0, 18.0, 0, "dB"),
        ("Attack", 0.13, 1.0, 65.0, 0, "ms"),
        ("Release", 0.32, 25.0, 400.0, 0, "ms"),
        ("Low limit", 0.2, 75.0, 1600.0, 0, "Hz"),
        ("High limit", 0.73, 2000.0, 16000.0, 0, "Hz"),
        ("Mix", 1.0, 0.0, 100.0, 0, "%"),
        ("Listen", 0.0, 0.0, 1.0, 1, ""),
    ],
};
pub(super) const RESONANCE: Device = Device {
    id: "resonance-reducer",
    name: "Resonance Reducer",
    family: "Dynamic EQ",
    midi: false,
    parameters: &[
        ("Frequency A", 0.52, 65.0, 16000.0, 0, "Hz"),
        ("Q A", 0.39, 0.6, 18.0, 0, "Q"),
        ("Frequency B", 0.77, 65.0, 16000.0, 0, "Hz"),
        ("Q B", 0.39, 0.6, 18.0, 0, "Q"),
        ("Threshold", 0.45, -60.0, 0.0, 0, "dBFS"),
        ("Max cut", 0.4, 0.0, 18.0, 0, "dB"),
        ("Attack", 0.17, 0.5, 60.0, 0, "ms"),
        ("Release", 0.30, 20.0, 420.0, 0, "ms"),
    ],
};
pub(super) const DE_ESSER: Device = Device {
    id: "de-esser",
    name: "De-Esser",
    family: "Dynamics",
    midi: false,
    parameters: &[
        ("Frequency", 0.65, 2200.0, 14000.0, 0, "Hz"),
        ("Threshold", 0.60, -60.0, 0.0, 0, "dBFS"),
        ("Max cut", 0.5, 0.0, 18.0, 0, "dB"),
        ("Q", 0.32, 0.45, 3.5, 0, "Q"),
        ("Release", 0.24, 15.0, 220.0, 0, "ms"),
        ("Listen", 0.0, 0.0, 1.0, 1, ""),
    ],
};
pub(super) const GATE: Device = Device {
    id: "gate",
    name: "Gate / Expander",
    family: "Dynamics",
    midi: false,
    parameters: &[
        ("Threshold", 0.55, -84.0, 0.0, 0, "dBFS"),
        ("Range", 0.58, 0.0, 84.0, 0, "dB"),
        ("Ratio", 0.45, 1.0, 10.0, 0, ":1"),
        ("Attack", 0.065, 0.1, 50.0, 0, "ms"),
        ("Hold", 0.17, 0.0, 250.0, 0, "ms"),
        ("Release", 0.29, 10.0, 480.0, 0, "ms"),
    ],
};
pub(super) const TRANSIENT: Device = Device {
    id: "transient-shaper",
    name: "Transient Shaper",
    family: "Dynamics",
    midi: false,
    parameters: &[
        ("Attack", 0.5, -12.0, 12.0, 0, "dB"),
        ("Sustain", 0.5, -12.0, 12.0, 0, "dB"),
        ("Window", 0.30, 12.0, 150.0, 0, "ms"),
        ("Mix", 1.0, 0.0, 100.0, 0, "%"),
    ],
};
pub(super) const MULTIBAND: Device = Device {
    id: "multiband-compressor",
    name: "Multiband Compressor",
    family: "Dynamics",
    midi: false,
    parameters: &[
        ("Low thresh.", 0.67, -60.0, 0.0, 0, "dBFS"),
        ("Mid thresh.", 0.67, -60.0, 0.0, 0, "dBFS"),
        ("High thresh.", 0.67, -60.0, 0.0, 0, "dBFS"),
        ("Ratio", 0.27, 1.0, 10.0, 0, ":1"),
        ("Low split", 0.42, 70.0, 650.0, 0, "Hz"),
        ("High split", 0.47, 1100.0, 9500.0, 0, "Hz"),
        ("Attack", 0.21, 0.5, 60.0, 0, "ms"),
        ("Release", 0.28, 15.0, 500.0, 0, "ms"),
    ],
};
pub(super) const CHORUS: Device = Device {
    id: "stereo-chorus",
    name: "Stereo Chorus",
    family: "Modulation",
    midi: false,
    parameters: &[
        ("Rate", 0.28, 0.05, 6.0, 0, "Hz"),
        ("Depth", 0.38, 0.0, 9.0, 0, "ms"),
        ("Delay", 0.38, 10.0, 45.0, 0, "ms"),
        ("Phase", 0.5, 0.0, 180.0, 0, "deg"),
        ("Mix", 0.35, 0.0, 100.0, 0, "%"),
    ],
};
pub(super) const AUTOPAN: Device = Device {
    id: "auto-pan",
    name: "Auto Pan / Tremolo",
    family: "Modulation",
    midi: false,
    parameters: &[
        ("Rate", 0.45, 0.05, 20.0, 0, "Hz"),
        ("Depth", 0.55, 0.0, 100.0, 0, "%"),
        ("Phase", 1.0, 0.0, 180.0, 0, "deg"),
        ("Shape", 0.0, 0.0, 2.0, 2, ""),
    ],
};
pub(super) const TILT: Device = Device {
    id: "tilt-eq",
    name: "Tilt EQ",
    family: "Equalizer",
    midi: false,
    parameters: &[
        ("Pivot", 0.51, 150.0, 4500.0, 0, "Hz"),
        ("Tilt", 0.50, -12.0, 12.0, 0, "dB"),
        ("Output", 0.50, -12.0, 12.0, 0, "dB"),
    ],
};
pub(super) const CRUSHER: Device = Device {
    id: "bit-crusher",
    name: "Bit Crusher",
    family: "Color",
    midi: false,
    parameters: &[
        ("Bits", 0.57, 2.0, 16.0, 14, "bit"),
        ("Rate", 0.72, 300.0, 48000.0, 0, "Hz"),
        ("Mix", 0.35, 0.0, 100.0, 0, "%"),
        ("Output", 0.5, -12.0, 12.0, 0, "dB"),
    ],
};

pub(super) fn logarithmic(id: &str, control: usize) -> bool {
    match id {
        "spectral-soother" => matches!(control, 4 | 5),
        "resonance-reducer" => matches!(control, 0..=3),
        "de-esser" | "tilt-eq" | "auto-pan" | "stereo-chorus" => control == 0,
        "multiband-compressor" => matches!(control, 4 | 5),
        "bit-crusher" => control == 1,
        _ => false,
    }
}

pub(super) fn choices(id: &str, control: usize) -> &'static [&'static str] {
    match (id, control) {
        ("spectral-soother", 7) | ("de-esser", 5) => &["Output", "Delta"],
        ("auto-pan", 3) => &["Sine", "Triangle", "Square"],
        _ => &[],
    }
}

pub(crate) fn analyzer_hz(index: usize) -> f32 {
    75.0 * 200.0_f32.powf(index as f32 / (ANALYZER_BANDS - 1) as f32)
}

pub(crate) fn stereo_lfo(phase: f32, shape: f32) -> f32 {
    match shape.round() as u8 {
        1 => 1.0 - 4.0 * ((phase + 0.25).rem_euclid(1.0) - 0.5).abs(),
        2 => {
            if phase.rem_euclid(1.0) < 0.5 {
                1.0
            } else {
                -1.0
            }
        }
        _ => (TAU * phase).sin(),
    }
}

fn smoothing(rate: f32, ms: f32) -> f32 {
    1.0 - (-1000.0 / (rate * ms)).exp()
}

fn level([left, right]: [f32; 2]) -> f32 {
    left.abs().max(right.abs())
}

fn dbfs(x: f32) -> f32 {
    20.0 * x.max(1e-8).log10()
}

pub(crate) type BandReadings = [f32; ANALYZER_BANDS];
type History = [[f32; 2]; 2];

struct AnalysisBank {
    filters: [Biquad; ANALYZER_BANDS],
    history: [History; ANALYZER_BANDS],
    power: BandReadings,
    amount: BandReadings,
    applied: BandReadings,
    mix: f32,
}

impl AnalysisBank {
    fn new(rate: f32) -> Self {
        Self {
            filters: std::array::from_fn(|i| Biquad::band(rate, analyzer_hz(i), 4.3)),
            history: [[[0.0; 2]; 2]; ANALYZER_BANDS],
            power: [0.0; ANALYZER_BANDS],
            amount: [0.0; ANALYZER_BANDS],
            applied: [0.0; ANALYZER_BANDS],
            mix: 0.0,
        }
    }

    fn run(&mut self, frames: &mut [[f32; 2]], rate: f32, settings: Option<[f32; 8]>) -> f32 {
        if frames.is_empty() {
            return 1.0;
        }
        let suppress = settings.is_some();
        let [sensitivity, depth, attack, release, low, high, mix, delta] =
            settings.unwrap_or_default();
        let mut energy = [0.0; ANALYZER_BANDS];
        let hold = self.amount;
        let length = frames.len() as f32;
        for (index, frame) in frames.iter_mut().enumerate() {
            let t = (index + 1) as f32 / length;
            let mut cut = [0.0; 2];
            for i in 0..ANALYZER_BANDS {
                let filtered = std::array::from_fn::<_, 2, _>(|channel| {
                    self.filters[i].sample(frame[channel], &mut self.history[i][channel])
                });
                energy[i] += (filtered[0] * filtered[0] + filtered[1] * filtered[1]) * 0.5;
                if suppress {
                    let amount = self.applied[i] + (hold[i] - self.applied[i]) * t;
                    for channel in 0..2 {
                        cut[channel] += amount * filtered[channel];
                    }
                }
            }
            if suppress {
                for (sample, cut) in frame.iter_mut().zip(cut) {
                    let removed = cut * mix * 0.01;
                    *sample = if delta >= 0.5 {
                        removed
                    } else {
                        *sample - removed
                    };
                }
            }
        }
        let block = |ms: f32| 1.0 - (-length * 1000.0 / (rate * ms)).exp();
        let detector = block(12.0);
        for (power, sum) in self.power.iter_mut().zip(energy) {
            *power += (sum / length - *power) * detector;
        }
        if !suppress {
            return 1.0;
        }
        let maximum = hold
            .iter()
            .chain(&self.applied)
            .copied()
            .fold(0.0, f32::max);
        self.applied = hold;
        self.mix = mix * 0.01;
        let (rise, fall) = (block(attack), block(release));
        for i in 0..ANALYZER_BANDS {
            let left = self.power[if i == 0 { 1 } else { i.saturating_sub(2) }];
            let right = self.power[if i == ANALYZER_BANDS - 1 {
                i - 1
            } else {
                (i + 2).min(ANALYZER_BANDS - 1)
            }];
            let center = self.power[i];
            let previous = self.power[i.saturating_sub(1)];
            let following = self.power[(i + 1).min(ANALYZER_BANDS - 1)];
            let hz = analyzer_hz(i);
            let in_range = (low..=high.min(rate * 0.42)).contains(&hz);
            let maximum = center >= previous && center >= following;
            let baseline = (left * right).sqrt().max((left + right) * 0.125).max(1e-8);
            let excess = 10.0 * (center.max(1e-12) / baseline).log10() - sensitivity;
            let target = if in_range && maximum && center > 1e-7 {
                1.0 - gain(-(excess * 0.85).clamp(0.0, depth))
            } else {
                0.0
            };
            let amount = &mut self.amount[i];
            *amount += (target - *amount) * if target > *amount { rise } else { fall };
        }
        1.0 - maximum * self.mix
    }
}

pub(super) struct Advanced {
    bank: Option<AnalysisBank>,
    histories: [History; 2],
    envelopes: [f32; 3],
    split: [[f32; 2]; 2],
    level: f32,
    hold: usize,
    phase: f32,
    delay: Vec<[f32; 2]>,
    head: usize,
    last: [f32; 2],
    reductions: [f32; 3],
}

impl Advanced {
    pub(super) fn new(device: Device, rate: f32) -> Option<Box<Self>> {
        if !matches!(
            device.id,
            "spectral-soother"
                | "resonance-reducer"
                | "de-esser"
                | "gate"
                | "transient-shaper"
                | "multiband-compressor"
                | "stereo-chorus"
                | "auto-pan"
                | "tilt-eq"
                | "bit-crusher"
        ) {
            return None;
        }
        Some(Box::new(Self {
            bank: (device.id == "spectral-soother").then(|| AnalysisBank::new(rate)),
            histories: [[[0.0; 2]; 2]; 2],
            envelopes: [0.0; 3],
            split: [[0.0; 2]; 2],
            level: 1.0,
            hold: 0,
            phase: 0.0,
            delay: if device.id == "stereo-chorus" {
                vec![[0.0; 2]; (rate * 0.06) as usize + 4]
            } else {
                Vec::new()
            },
            head: 0,
            last: [0.0; 2],
            reductions: [1.0; 3],
        }))
    }

    pub(super) fn readings(&self, suppressor: bool) -> Option<BandReadings> {
        Some(match &self.bank {
            Some(bank) if suppressor => bank.applied.map(|amount| 1.0 - amount * bank.mix),
            Some(bank) => bank.power.map(f32::sqrt),
            None => std::array::from_fn(|i| self.reductions.get(i).copied().unwrap_or(1.0)),
        })
    }

    pub(super) fn run(
        &mut self,
        device: Device,
        effect: &Effect,
        frames: &mut [[f32; 2]],
        beat: f64,
        rate: f32,
    ) -> f32 {
        let value = |i| device.value_at(effect, i, Some(beat));
        let mut minimum = 1.0_f32;
        self.reductions = [1.0; 3];
        match device.id {
            "spectral-soother" => {
                return self.bank.as_mut().unwrap().run(
                    frames,
                    rate,
                    Some(std::array::from_fn(value)),
                );
            }
            "resonance-reducer" | "de-esser" => {
                let dual = device.id == "resonance-reducer";
                let (threshold, depth, attack, release, delta) = if dual {
                    (value(4), value(5), value(6), value(7), false)
                } else {
                    (value(1), value(2), 1.5, value(4), value(5) >= 0.5)
                };
                let filters = [
                    Biquad::band(rate, value(0), value(if dual { 1 } else { 3 })),
                    if dual {
                        Biquad::band(rate, value(2), value(3))
                    } else {
                        Biquad::band(rate, value(0), 1.0)
                    },
                ];
                let (rise, fall) = (smoothing(rate, attack), smoothing(rate, release));
                for frame in frames {
                    let dry = *frame;
                    for i in 0..if dual { 2 } else { 1 } {
                        let band = std::array::from_fn(|c| {
                            filters[i].sample(frame[c], &mut self.histories[i][c])
                        });
                        let input = level(band);
                        let env = &mut self.envelopes[i];
                        *env += (input - *env) * if input > *env { rise } else { fall };
                        let factor = gain(-(dbfs(*env) - threshold).clamp(0.0, depth));
                        self.reductions[i] = self.reductions[i].min(factor);
                        minimum = minimum.min(factor);
                        for (sample, filtered) in frame.iter_mut().zip(band) {
                            *sample -= (1.0 - factor) * filtered;
                        }
                    }
                    if delta {
                        *frame = std::array::from_fn(|c| dry[c] - frame[c]);
                    }
                }
            }
            "gate" => {
                let [threshold, range, ratio, attack, hold, release] = std::array::from_fn(value);
                let (rise, fall) = (smoothing(rate, attack), smoothing(rate, release));
                for frame in frames {
                    let input = level(*frame);
                    let below = (threshold - dbfs(input)).max(0.0);
                    let target = if below == 0.0 {
                        self.hold = (hold * 0.001 * rate) as usize;
                        1.0
                    } else if self.hold > 0 {
                        self.hold -= 1;
                        1.0
                    } else {
                        gain(-(below * (ratio - 1.0)).min(range))
                    };
                    self.level +=
                        (target - self.level) * if target > self.level { rise } else { fall };
                    minimum = minimum.min(self.level);
                    for x in frame {
                        *x *= self.level;
                    }
                }
            }
            "transient-shaper" => {
                let [attack, sustain, window, mix] = std::array::from_fn(value);
                let (fast, slow) = (smoothing(rate, 3.0), smoothing(rate, window));
                for frame in frames {
                    let input = level(*frame);
                    self.envelopes[0] += (input - self.envelopes[0]) * fast;
                    self.envelopes[1] += (input - self.envelopes[1]) * slow;
                    let contrast = ((self.envelopes[0] - self.envelopes[1])
                        / self.envelopes[0].max(self.envelopes[1]).max(0.001))
                    .clamp(-1.0, 1.0);
                    let db = contrast.max(0.0) * attack + (-contrast).max(0.0) * sustain;
                    let gain = 1.0 + (gain(db) - 1.0) * mix * 0.01;
                    minimum = minimum.min(gain);
                    for x in frame {
                        *x *= gain;
                    }
                }
            }
            "multiband-compressor" => {
                let [a, b, c, ratio, low, high, attack, release] = std::array::from_fn(value);
                let poles = [low, high].map(|f| 1.0 - (-TAU * f.min(rate * 0.45) / rate).exp());
                let (rise, fall) = (smoothing(rate, attack), smoothing(rate, release));
                for frame in frames {
                    let mut bands = [[0.0; 2]; 3];
                    for (ch, &sample) in frame.iter().enumerate() {
                        for i in 0..2 {
                            self.split[i][ch] += (sample - self.split[i][ch]) * poles[i];
                        }
                        [bands[0][ch], bands[1][ch], bands[2][ch]] = [
                            self.split[0][ch],
                            self.split[1][ch] - self.split[0][ch],
                            sample - self.split[1][ch],
                        ];
                    }
                    *frame = [0.0; 2];
                    for (i, threshold) in [a, b, c].into_iter().enumerate() {
                        let input = level(bands[i]);
                        let env = &mut self.envelopes[i];
                        *env += (input - *env) * if input > *env { rise } else { fall };
                        let amount =
                            gain((dbfs(*env) - threshold).max(0.0) * (ratio.recip() - 1.0));
                        self.reductions[i] = self.reductions[i].min(amount);
                        minimum = minimum.min(amount);
                        for ch in 0..2 {
                            frame[ch] += bands[i][ch] * amount;
                        }
                    }
                }
            }
            "stereo-chorus" => {
                let [speed, depth, delay, phase, mix] = std::array::from_fn(value);
                let len = self.delay.len();
                let mix = mix * 0.01;
                for frame in frames {
                    self.delay[self.head] = *frame;
                    for (ch, sample) in frame.iter_mut().enumerate() {
                        let ms =
                            delay + depth * stereo_lfo(self.phase + ch as f32 * phase / 360.0, 0.0);
                        let offset = ms * rate * 0.001;
                        let at = (self.head + len - offset as usize) % len;
                        let first = self.delay[at][ch];
                        let next = self.delay[(at + len - 1) % len][ch];
                        *sample += (first + (next - first) * offset.fract() - *sample) * mix;
                    }
                    self.phase = (self.phase + speed / rate).fract();
                    self.head = (self.head + 1) % len;
                }
            }
            "auto-pan" => {
                let [speed, depth, phase, shape] = std::array::from_fn(value);
                for frame in frames {
                    for (ch, sample) in frame.iter_mut().enumerate() {
                        let wave = stereo_lfo(self.phase + ch as f32 * phase / 360.0, shape);
                        *sample *= 1.0 - depth * 0.005 * (1.0 - wave);
                    }
                    self.phase = (self.phase + speed / rate).fract();
                }
            }
            "tilt-eq" => {
                let [pivot, tilt, output] = std::array::from_fn(value);
                let shelves = tilt_shelves(rate, pivot, tilt);
                let output = gain(output);
                for frame in frames {
                    for (ch, sample) in frame.iter_mut().enumerate() {
                        let low = shelves[0].sample(*sample, &mut self.histories[0][ch]);
                        *sample = shelves[1].sample(low, &mut self.histories[1][ch]) * output;
                    }
                }
            }
            "bit-crusher" => {
                let [bits, clock, mix, output] = std::array::from_fn(value);
                let quant = 2.0_f32.powf(bits.round() - 1.0);
                let step = (clock / rate).min(1.0);
                let output = gain(output);
                for frame in frames {
                    self.phase += step;
                    if self.phase >= 1.0 {
                        self.phase -= 1.0;
                        self.last = frame.map(|x| (x.clamp(-1.0, 1.0) * quant).round() / quant);
                    }
                    for (sample, hold) in frame.iter_mut().zip(self.last) {
                        *sample = (*sample + (hold - *sample) * mix * 0.01) * output;
                    }
                }
            }
            _ => {}
        }
        minimum
    }
}

fn tilt_shelves(rate: f32, pivot: f32, tilt: f32) -> [Biquad; 2] {
    [
        Biquad::shelf(rate, pivot, -tilt * 0.5, false, 0.707),
        Biquad::shelf(rate, pivot, tilt * 0.5, true, 0.707),
    ]
}

pub(crate) fn tilt_response(rate: f32, hz: f32, [pivot, tilt, output]: [f32; 3]) -> f32 {
    tilt_shelves(rate, pivot, tilt)
        .iter()
        .map(|filter| {
            let [re, im] = filter.response(TAU * hz / rate);
            dbfs(re.hypot(im))
        })
        .sum::<f32>()
        + output
}

pub(crate) fn resonance_response(
    rate: f32,
    hz: f32,
    frequency: f32,
    q: f32,
    reduction: f32,
) -> f32 {
    let [real, imaginary] = Biquad::band(rate, frequency, q).response(TAU * hz / rate);
    let amount = 1.0 - reduction;
    dbfs((1.0 - real * amount).hypot(imaginary * amount))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core_library::{DEVICES, Processor};

    fn measure_tone(frames: &[[f32; 2]], hz: f32) -> f32 {
        let [sin, cos] = frames
            .iter()
            .enumerate()
            .fold([0.0_f32; 2], |[sin, cos], (i, frame)| {
                let (s, c) = (TAU * hz * i as f32 / 48_000.0).sin_cos();
                [sin + s * frame[0], cos + c * frame[0]]
            });
        sin.hypot(cos) * 2.0 / frames.len() as f32
    }

    #[test]
    fn soother_reduces_ringing_without_cutting_bass_outside_its_range() {
        let mut effect = SOOTHER.make(0);
        effect.controls[0].value = SOOTHER.normalized(0, 2.0).unwrap();
        effect.controls[1].value = SOOTHER.normalized(1, 10.0).unwrap();
        effect.controls[4].value = SOOTHER.normalized(4, 900.0).unwrap();
        let ring = analyzer_hz(15);
        let mut frames: Vec<_> = (0..48_000)
            .map(|i| {
                let t = TAU * i as f32 / 48_000.0;
                [(ring * t).sin() * 0.28 + (100.0 * t).sin() * 0.18; 2]
            })
            .collect();
        let dry = frames.clone();
        let mut processor = Processor::new(SOOTHER, 48_000);
        let deepest = frames
            .chunks_mut(128)
            .map(|block| processor.run(&effect, block))
            .fold(1.0, f32::min);
        let actual = measure_tone(&frames[24000..], ring) / measure_tone(&dry[24000..], ring);
        let retained = measure_tone(&frames[24000..], 100.0) / measure_tone(&dry[24000..], 100.0);
        assert!(actual < 0.77, "ring ratio {actual}");
        assert!(retained > 0.97, "bass ratio {retained}");
        assert!(deepest >= gain(-10.0) - 0.001);
    }

    #[test]
    fn coincident_resonance_bands_do_not_cancel_each_others_cut() {
        let mut effect = RESONANCE.make(0);
        for id in [0, 2] {
            effect.controls[id].value = RESONANCE.normalized(id as u32, 2000.0).unwrap();
        }
        effect.controls[4].value = RESONANCE.normalized(4, -56.0).unwrap();
        effect.controls[5].value = 1.0;
        let mut frames: Vec<_> = (0..24_000)
            .map(|i| [0.75 * (TAU * i as f32 * 2000.0 / 48_000.0).sin(); 2])
            .collect();
        let mut processor = Processor::new(RESONANCE, 48_000);
        for frames in frames.chunks_mut(128) {
            processor.run(&effect, frames);
        }
        let attenuation = measure_tone(&frames[12_000..], 2000.0) / 0.75;
        assert!((attenuation - gain(-36.0)).abs() < 0.002, "{attenuation}");
    }

    #[test]
    fn advanced_devices_have_finite_output_at_standard_and_high_sample_rates() {
        for &device in DEVICES
            .iter()
            .skip_while(|device| device.id != SOOTHER.id)
            .take_while(|device| crate::matrix::kind(device.id).is_none())
        {
            let mut effect = device.make(0);
            for rate in [44_100, 96_000] {
                let mut processor = Processor::new(device, rate);
                for value in [0.0, 0.5, 1.0] {
                    for control in &mut effect.controls {
                        let (min, max, _, _) = device.range(control.id).unwrap();
                        assert!(min < max);
                        control.value = value;
                    }
                    let mut frames: Vec<_> = (0..2048)
                        .map(|i| [0.7 * (TAU * i as f32 * 431.0 / rate as f32).sin(), 0.3])
                        .collect();
                    let reduction = processor.run(&effect, &mut frames);
                    assert!((0.0..=1.0).contains(&reduction), "{}", device.id);
                    assert!(
                        frames.iter().flatten().all(|x| x.is_finite()),
                        "{}",
                        device.id
                    );
                }
            }
        }
    }
}
