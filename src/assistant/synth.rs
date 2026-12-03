use crate::project::{Clip, Note, Source};
use serde::Deserialize;
use std::{f64::consts::TAU, sync::Arc};

const RATE: u32 = 48_000;
const PARTIALS: usize = 16;

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Patch {
    Riser,
    Uplifter,
    Downlifter,
    Impact,
    Bass,
    Lead,
    Pad,
    Resynth,
}

impl Patch {
    pub(super) fn is_transition(self) -> bool {
        matches!(
            self,
            Self::Riser | Self::Uplifter | Self::Downlifter | Self::Impact
        )
    }
}

fn hz(pitch: u8) -> f64 {
    440.0 * 2.0_f64.powf((f64::from(pitch) - 69.0) / 12.0)
}

fn partials(source: &Clip, pitch: u8, tempo: f64) -> Result<[f64; PARTIALS], String> {
    let Source::Audio { rate, .. } = &source.source else {
        return Err("Resynthesis requires an audio clip".into());
    };
    let samples = source
        .audio_frames(tempo)
        .filter(|samples| samples.len() >= 32)
        .map(|samples| &samples[..samples.len().min(*rate as usize * 2)])
        .ok_or("The audio clip is too short for resynthesis")?;
    let root_hz = hz(pitch);
    let mut amplitudes = [0.0; PARTIALS];
    for (index, amplitude) in amplitudes.iter_mut().enumerate() {
        let frequency = root_hz * (index + 1) as f64;
        if frequency >= f64::from((*rate).min(RATE)) * 0.48 {
            break;
        }
        let step = TAU * frequency / f64::from(*rate);
        let sums = samples
            .iter()
            .enumerate()
            .fold([[0.0; 2]; 2], |mut sums, (i, frame)| {
                let (sin, cos) = (step * i as f64).sin_cos();
                let window = (1.0 - (TAU * i as f64 / samples.len() as f64).cos()) * 0.5;
                for channel in 0..2 {
                    let sample = f64::from(frame[channel]) * window;
                    sums[channel][0] += sample * cos;
                    sums[channel][1] += sample * sin;
                }
                sums
            });
        *amplitude =
            (sums[0][0].hypot(sums[0][1]) + sums[1][0].hypot(sums[1][1])) / samples.len() as f64;
    }
    let sum: f64 = amplitudes.iter().sum();
    if sum < 1.0e-5 {
        return Err("No usable harmonic signal at the requested source pitch".into());
    }
    Ok(amplitudes.map(|amplitude| amplitude / sum))
}

pub(super) fn render(
    name: String,
    patch: Patch,
    beats: f64,
    notes: &[Note],
    source: Option<(&Clip, u8)>,
    root_pitch: Option<u8>,
    tempo: f64,
) -> Result<Clip, String> {
    let seconds_per_beat = 60.0 / tempo;
    let frames = (beats * seconds_per_beat * f64::from(RATE)).ceil() as usize;
    if frames == 0 || frames > RATE as usize * 45 {
        return Err(
            "Synthesize up to 45 seconds per clip and repeat clips for longer parts".into(),
        );
    }
    let mut output = vec![[0.0_f32; 2]; frames];
    if patch.is_transition() {
        let mut seed = [0x93d4_c82b_u32, 0x3269_9bd1_u32];
        let mut low = [0.0; 2];
        let mut high = [0.0; 2];
        let mut phase = 0.0;
        let mut sub_phase = 0.0;
        let root = hz(root_pitch.unwrap_or(48));
        let duration = frames as f64 / f64::from(RATE);
        for (index, frame) in output.iter_mut().enumerate() {
            let t = index as f64 / (frames - 1).max(1) as f64;
            let seconds = t * duration;
            let edges = (seconds / 0.008).min(1.0) * ((duration - seconds) / 0.016).min(1.0);
            let (sweep, envelope, tonal_weight) = match patch {
                Patch::Riser => (t, t.powf(1.5), 0.28),
                Patch::Uplifter => (t.powf(0.7), t.powf(0.9), 0.09),
                Patch::Downlifter => (1.0 - t, (1.0 - t).powi(3), 0.13),
                Patch::Impact => ((1.0 - t).powi(3), (-seconds * 4.0).exp() * (1.0 - t), 0.17),
                _ => unreachable!(),
            };
            let above_hz = 210.0 * 8.0_f64.powf(sweep);
            let below_hz = 550.0 * 24.0_f64.powf(sweep);
            let pole = |cutoff: f64| 1.0 - (-TAU * cutoff / f64::from(RATE)).exp();
            phase += TAU * (root * 4.0_f64.powf(sweep)).min(10_000.0) / f64::from(RATE);
            sub_phase += TAU * (root * 0.5).clamp(28.0, 150.0) / f64::from(RATE);
            let tone = (phase.sin() + 0.28 * (phase * 2.0).sin()) * tonal_weight;
            let sub = if patch == Patch::Impact {
                0.46 * sub_phase.sin() * (-seconds * 9.0).exp()
            } else {
                0.0
            };
            let mut air = [0.0; 2];
            for channel in 0..2 {
                let state = &mut seed[channel];
                *state ^= *state << 13;
                *state ^= *state >> 17;
                *state ^= *state << 5;
                let noise = f64::from(*state) / f64::from(u32::MAX) * 2.0 - 1.0;
                low[channel] += pole(above_hz) * (noise - low[channel]);
                let bright = noise - low[channel];
                high[channel] += pole(below_hz) * (bright - high[channel]);
                air[channel] = high[channel];
            }
            for (channel, sample) in frame.iter_mut().enumerate() {
                let texture = air[0] * 0.40 + air[channel] * 0.22;
                *sample = (edges * (envelope * (tone + texture) + sub)) as f32;
            }
        }
    } else {
        if notes.is_empty() || notes.len() > 128 {
            return Err("Supply between 1 and 128 MIDI notes for a pitched synth part".into());
        }
        if notes.iter().map(|note| note.length).sum::<f64>() * seconds_per_beat > 96.0 {
            return Err("Split dense polyphonic parts into shorter clips".into());
        }
        let amplitudes = match (patch, source) {
            (Patch::Resynth, Some((clip, root))) => partials(clip, root, tempo)?,
            (Patch::Resynth, None) => {
                return Err("Supply source_clip and source_pitch for resynthesis".into());
            }
            (Patch::Bass, _) => {
                std::array::from_fn(|i| [0.76, 0.16, 0.08].get(i).copied().unwrap_or(0.0))
            }
            (Patch::Lead, _) => std::array::from_fn(|i| {
                if i < 8 {
                    0.66 / ((i + 1) as f64).powf(1.25)
                } else {
                    0.0
                }
            }),
            _ => std::array::from_fn(|i| {
                if i < 7 {
                    0.67 / ((i + 1) as f64).powi(2)
                } else {
                    0.0
                }
            }),
        };
        let (attack, release) = match patch {
            Patch::Pad => (0.20, 0.30),
            Patch::Bass => (0.007, 0.045),
            _ => (0.015, 0.08),
        };
        for note in notes {
            let start = (note.beat * seconds_per_beat * f64::from(RATE)).round() as usize;
            let end = (((note.beat + note.length) * seconds_per_beat * f64::from(RATE)).round()
                as usize)
                .min(frames);
            let length = end.saturating_sub(start);
            if length == 0 {
                continue;
            }
            let attack_frames = (attack * f64::from(RATE)).min(length as f64 * 0.35);
            let release_frames = (release * f64::from(RATE)).min(length as f64 * 0.4);
            let fundamental = hz(note.pitch);
            let harmonics: Vec<_> = amplitudes
                .iter()
                .enumerate()
                .filter_map(|(i, &gain)| {
                    let harmonic = fundamental * (i + 1) as f64;
                    (gain > 0.0001 && harmonic < f64::from(RATE) * 0.48)
                        .then_some((TAU * harmonic / f64::from(RATE), gain))
                })
                .collect();
            for (index, [left, right]) in output[start..end].iter_mut().enumerate() {
                let i = index as f64;
                let envelope = (i / attack_frames).min(1.0)
                    * ((length as f64 - 1.0 - i) / release_frames).min(1.0);
                let value: f64 = harmonics
                    .iter()
                    .map(|&(step, gain)| (step * i).sin() * gain)
                    .sum();
                let dry = (value * envelope * f64::from(note.velocity) * 0.38) as f32;
                *left += dry;
                *right += dry;
            }
        }
    }
    let peak = output
        .iter()
        .flatten()
        .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
    if peak > 0.85 {
        output
            .iter_mut()
            .flatten()
            .for_each(|sample| *sample *= 0.85 / peak);
    }
    Ok(Clip::new(
        name,
        beats,
        Source::Audio {
            frames: Arc::new(output),
            rate: RATE,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transition_variants_have_silent_edges_and_distinct_shapes() {
        let mut samples = Vec::new();
        for patch in [
            Patch::Riser,
            Patch::Uplifter,
            Patch::Downlifter,
            Patch::Impact,
        ] {
            let clip = render("Transition".into(), patch, 1.0, &[], None, Some(48), 120.0).unwrap();
            let Source::Audio { frames, .. } = clip.source else {
                panic!("Expected audio")
            };
            assert_eq!(frames[0], [0.0; 2]);
            assert_eq!(frames.last(), Some(&[0.0; 2]));
            samples.push(frames[8_700]);
        }
        assert!(samples.windows(2).all(|pair| pair[0] != pair[1]));
    }
    #[test]
    fn resynthesis_extracts_a_harmonic_and_replays_it_at_the_requested_pitch() {
        let frames: Vec<_> = (0..RATE)
            .map(|i| {
                let phase = TAU * 440.0 * f64::from(i) / f64::from(RATE);
                [(0.5 * phase.sin() + 0.2 * (2.0 * phase).sin()) as f32; 2]
            })
            .collect();
        let source = Clip::new(
            "Source".into(),
            2.0,
            Source::Audio {
                frames: Arc::new(frames),
                rate: RATE,
            },
        );
        let rendered = render(
            "Resynth".into(),
            Patch::Resynth,
            2.0,
            &[Note {
                beat: 0.0,
                length: 2.0,
                pitch: 57,
                velocity: 1.0,
            }],
            Some((&source, 69)),
            None,
            120.0,
        )
        .unwrap();
        let profile = partials(&rendered, 57, 120.0).unwrap();
        assert!((0.69..0.74).contains(&profile[0]));
        assert!((0.26..0.31).contains(&profile[1]));
    }
}
