use crate::project::{MAX_BEAT, MIN_BEATS, Note};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pattern {
    step_beats: f64,
    swing: Option<f64>,
    seed: Option<u32>,
    steps: Option<Vec<Option<Step>>>,
    pitches: Option<Vec<u8>>,
    cycle_steps: Option<usize>,
    density: Option<f64>,
    ratchet_chance: Option<f64>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct Step {
    pitch: u8,
    velocity: Option<f32>,
    gate: Option<f64>,
    ratchets: Option<u8>,
    chance: Option<f64>,
}

impl Pattern {
    pub(super) fn notes(self, beats: f64) -> Result<Vec<Note>, String> {
        let swing = self.swing.unwrap_or(0.0);
        let density = self.density.unwrap_or(0.55);
        let ratchet_chance = self.ratchet_chance.unwrap_or(0.0);
        if !(MIN_BEATS..=MAX_BEAT).contains(&beats)
            || !(1.0 / 16.0..=2.0).contains(&self.step_beats)
            || !(0.0..=0.48).contains(&swing)
            || !(0.0..=1.0).contains(&density)
            || !(0.0..=1.0).contains(&ratchet_chance)
        {
            return Err("Invalid sequencer length, grid, swing, density or ratchet chance".into());
        }
        let step_count = (beats / self.step_beats).ceil() as usize;
        if step_count > 4096 {
            return Err("Use at most 4096 sequencer steps per clip".into());
        }
        let mut seed = self.seed.unwrap_or(1).max(1);
        let mut random = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            f64::from(seed) / (f64::from(u32::MAX) + 1.0)
        };
        let pattern = match (self.steps, self.pitches) {
            (Some(steps), None) if (1..=64).contains(&steps.len()) => steps,
            (None, Some(pitches)) if (1..=24).contains(&pitches.len()) => {
                let cycle = self.cycle_steps.unwrap_or(16);
                if !(1..=64).contains(&cycle) || pitches.iter().any(|&pitch| pitch > 127) {
                    return Err("Use 1–64 cycle steps and MIDI pitches 0–127".into());
                }
                (0..cycle)
                    .map(|step| {
                        (step == 0 || random() < density).then(|| Step {
                            pitch: pitches[(random() * pitches.len() as f64) as usize],
                            velocity: Some(if step % 4 == 0 { 0.86 } else { 0.62 }),
                            gate: Some(0.48 + random() * 0.38),
                            ratchets: Some(if step != 0 && random() < ratchet_chance {
                                2
                            } else {
                                1
                            }),
                            chance: None,
                        })
                    })
                    .collect()
            }
            _ => {
                return Err("Supply either 1–64 programmed steps or 1–24 generator pitches".into());
            }
        };
        let start =
            |step: usize| (step as f64 + if step % 2 == 1 { swing } else { 0.0 }) * self.step_beats;
        let mut notes = Vec::new();
        for index in 0..step_count {
            let Some(step) = pattern[index % pattern.len()] else {
                continue;
            };
            let gate = step.gate.unwrap_or(0.75);
            let velocity = step.velocity.unwrap_or(0.75);
            let ratchets = step.ratchets.unwrap_or(1);
            let chance = step.chance.unwrap_or(1.0);
            if step.pitch > 127
                || !(0.0..=1.0).contains(&velocity)
                || !(0.05..=1.0).contains(&gate)
                || !(1..=4).contains(&ratchets)
                || !(0.0..=1.0).contains(&chance)
            {
                return Err(
                    "Invalid sequencer pitch, velocity, gate, ratchet count or chance".into(),
                );
            }
            if random() >= chance {
                continue;
            }
            let beat = start(index);
            let spacing = (start(index + 1) - beat) / f64::from(ratchets);
            for hit in 0..ratchets {
                let beat = beat + f64::from(hit) * spacing;
                let length = (spacing * gate).min(beats - beat);
                if length >= MIN_BEATS {
                    notes.push(Note {
                        beat,
                        length,
                        pitch: step.pitch,
                        velocity: velocity * 0.82_f32.powi(i32::from(hit)),
                    });
                }
            }
            if notes.len() > 4096 {
                return Err("Use at most 4096 generated notes in a clip".into());
            }
        }
        if notes.is_empty() {
            return Err("This sequencer pattern produced no notes".into());
        }
        Ok(notes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swing_ratchets_and_rests_fit_the_editable_clip() {
        let pattern: Pattern = serde_json::from_str(
            r#"{
            "step_beats":0.25,"swing":0.2,"steps":[null,{"pitch":50,"ratchets":3}]
        }"#,
        )
        .unwrap();
        let notes = pattern.notes(0.42).unwrap();
        assert_eq!(notes.len(), 2);
        assert!((notes[0].beat - 0.30).abs() < 1e-9);
        assert!(notes[1].velocity < notes[0].velocity);
        assert!(notes.iter().all(|note| note.beat + note.length <= 0.42));
    }
}
