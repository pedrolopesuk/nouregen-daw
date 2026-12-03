use crate::effects::{Control, Effect};
use crate::project::{Clip, Note, Project, Source};
use std::f32::consts::TAU;
use std::sync::{Arc, OnceLock};

#[derive(Clone, Copy)]
pub(crate) struct Device {
    pub id: &'static str,
    pub name: &'static str,
    pub family: &'static str,
    pub midi: bool,
    parameters: &'static [Parameter],
}

type Parameter = (&'static str, f64, f64, f64, i32, &'static str);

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
];

impl Device {
    pub fn make(self, target: usize) -> Effect {
        Effect {
            target,
            path: Default::default(),
            uid: format!("tandem:{}", self.id),
            name: self.name.into(),
            enabled: true,
            xy: [None; 2],
            controls: self
                .parameters
                .iter()
                .enumerate()
                .map(|(index, &(name, initial, _, _, steps, _))| Control {
                    id: index as u32,
                    name: name.into(),
                    value: initial,
                    initial,
                    steps,
                })
                .collect(),
        }
    }

    pub(crate) fn value(self, effect: &Effect, index: usize) -> f32 {
        let (_, initial, min, max, _, _) = self.parameters[index];
        let value = effect
            .controls
            .iter()
            .find(|c| c.id == index as u32)
            .map_or(initial, |c| c.value);
        (min + (max - min) * value) as f32
    }

    pub fn format(self, id: u32, value: f64) -> String {
        let Some(&(_, _, min, max, steps, unit)) = self.parameters.get(id as usize) else {
            return format!("{:.0}%", value * 100.0);
        };
        if self.id == "repeat" && id == 0 {
            return ["1/8", "1/16", "1/32", "1/64"][(value * 3.0).round().clamp(0.0, 3.0) as usize]
                .into();
        }
        let physical = min + (max - min) * value;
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
    DEVICES.iter().copied().find(|d| d.id == id)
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
            delay: if device.id == "echo" {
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
        }
    }

    pub fn run(&mut self, effect: &Effect, frames: &mut [[f32; 2]]) -> f32 {
        let value = |index| self.device.value(effect, index);
        let pole = |hz: f32| 1.0 - (-TAU * hz.min(self.rate * 0.45) / self.rate).exp();
        let mut minimum_gain = 1.0_f32;
        match self.device.id {
            "high-pass" => {
                let (sin, cos) = (TAU * value(0).min(self.rate * 0.45) / self.rate).sin_cos();
                let alpha = sin * std::f32::consts::FRAC_1_SQRT_2;
                let norm = 1.0 / (1.0 + alpha);
                let b0 = (1.0 + cos) * 0.5 * norm;
                let a1 = -2.0 * cos * norm;
                let a2 = (1.0 - alpha) * norm;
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
                for frame in frames {
                    for (channel, sample) in frame.iter_mut().enumerate() {
                        self.low[channel] +=
                            ((*sample * drive).tanh() / drive.sqrt() - self.low[channel]) * tone;
                        *sample += (self.low[channel] - *sample) * mix;
                    }
                }
            }
            "echo" => {
                let (time, feedback, crossfeed, mix) = (
                    value(0) * self.rate * 0.001,
                    value(1) * 0.01,
                    value(2) * 0.01,
                    value(3) * 0.01,
                );
                let len = self.delay.len();
                if self.delay_samples == 0.0 {
                    self.delay_samples = time;
                }
                for frame in frames {
                    self.delay_samples += (time - self.delay_samples) * 0.002;
                    let position = self.delay_samples.floor() as usize;
                    let fraction = self.delay_samples.fract();
                    let a = self.delay[(self.cursor + len - position) % len];
                    let b = self.delay[(self.cursor + len - position - 1) % len];
                    let [l, r] = [
                        a[0] + (b[0] - a[0]) * fraction,
                        a[1] + (b[1] - a[1]) * fraction,
                    ];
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
