use crate::core_library::{self, DEVICES};
use crate::project::{Clip, Instrument, Locator, Note, Project, Region, Source, Track};
use std::sync::Arc;

const PHRASE: f64 = 32.0;
const TEMPO: f64 = 124.0;

pub(crate) fn rominimal() -> Project {
    let mut project = Project::empty();
    project.name = "Pasaj".into();
    project.tempo = TEMPO;
    project.key = Some(crate::project::MusicalKey {
        root: 6,
        scale: crate::project::Scale::Minor,
    });
    project.master = -5.0;
    project.loop_start = 64.0;
    project.loop_end = 96.0;
    project.scenes = ["Warm-up", "Pocket", "Dub", "Break", "Return", "Exit"]
        .map(String::from)
        .to_vec();
    project.locators = [
        (0.0, "Warm-up"),
        (32.0, "Pocket"),
        (96.0, "Dub"),
        (160.0, "Break"),
        (192.0, "Return"),
        (288.0, "Strip back"),
        (352.0, "Exit"),
    ]
    .map(|(beat, name)| Locator {
        beat,
        name: name.into(),
    })
    .to_vec();

    let lanes = [
        ("Kick", Some(Instrument::Drums), -7.0, 0.0),
        ("Sub", Some(Instrument::Bass), -11.0, 0.0),
        ("Swung tops", None, -13.0, 0.04),
        ("Rim & clap", None, -15.0, -0.12),
        ("Dub chords", Some(Instrument::Chords), -17.0, -0.14),
        ("Glass plucks", Some(Instrument::Keys), -18.0, 0.19),
        ("Texture", Some(Instrument::Chords), -24.0, 0.08),
    ];
    let order: [[Option<usize>; 7]; 12] = [
        [Some(0), None, Some(0), None, None, None, Some(0)],
        [Some(0), Some(0), Some(1), Some(0), None, None, None],
        [Some(0), Some(1), Some(1), Some(0), Some(0), None, None],
        [Some(1), Some(1), Some(2), Some(1), Some(1), Some(0), None],
        [
            Some(0),
            Some(2),
            Some(1),
            Some(2),
            Some(2),
            Some(1),
            Some(1),
        ],
        [None, None, Some(0), Some(2), Some(2), Some(2), Some(1)],
        [Some(0), Some(1), Some(2), Some(1), Some(1), Some(1), None],
        [Some(0), Some(2), Some(2), Some(2), Some(0), Some(0), None],
        [
            Some(1),
            Some(1),
            Some(1),
            Some(0),
            Some(2),
            Some(2),
            Some(0),
        ],
        [Some(0), Some(0), Some(1), Some(1), Some(0), None, None],
        [Some(0), Some(0), Some(0), Some(0), None, None, Some(0)],
        [Some(2), None, Some(0), None, None, None, None],
    ];
    for (lane, (name, instrument, gain, pan)) in lanes.into_iter().enumerate() {
        let mut track = Track::new(name.into(), lane, instrument, project.scenes.len());
        track.gain = gain;
        track.pan = pan;
        let clips: Vec<_> = (0..3).map(|variant| phrase(lane, name, variant)).collect();
        for (section, variants) in order.iter().enumerate() {
            if let Some(variant) = variants[lane] {
                track.regions.push(Region {
                    start: section as f64 * PHRASE,
                    clip: clips[variant].clone(),
                });
            }
        }
        for (slot, section) in [0, 2, 3, 5, 6, 11].into_iter().enumerate() {
            track.slots[slot] = order[section][lane].map(|variant| clips[variant].clone());
        }
        project.tracks.push(track);
    }
    for (id, target, values) in [
        ("echo", 4, &[0.343, 0.55, 0.62, 0.32][..]),
        ("room-reverb", 4, &[0.53, 0.25, 0.42, 0.22][..]),
        ("echo", 5, &[0.218, 0.49, 0.77, 0.33][..]),
        ("room-reverb", 6, &[0.71, 0.42, 0.23, 0.40][..]),
        (
            "peak-limiter",
            crate::effects::MASTER,
            &[0.0, 0.92, 0.25][..],
        ),
    ] {
        if let Some(device) = DEVICES.iter().find(|device| device.id == id) {
            let mut effect = device.make(target);
            for (control, &value) in effect.controls.iter_mut().zip(values) {
                control.value = value;
            }
            project.effects.push(effect);
        }
    }
    project
}

fn phrase(lane: usize, name: &str, variant: usize) -> Clip {
    let label = format!("{name} · {}", ["A", "B", "C"][variant]);
    if lane == 2 || lane == 3 {
        return percussion(label, lane, variant);
    }
    let mut notes = Vec::new();
    let mut add = |beat, length, pitch, velocity| {
        notes.push(Note {
            beat,
            length,
            pitch,
            velocity,
        })
    };
    for bar in 0..8 {
        let start = f64::from(bar * 4);
        match lane {
            0 => {
                for beat in 0..4 {
                    if (variant != 1 || bar != 7 || beat < 3) && (variant != 2 || bar < 6) {
                        add(
                            start + f64::from(beat),
                            0.78,
                            36,
                            if beat == 0 { 0.94 } else { 0.89 },
                        );
                    }
                }
            }
            1 => {
                let root = if bar == 7 && variant == 2 { 28 } else { 30 };
                for (beat, span, interval, velocity) in [
                    (0.52, 0.29, 0, 0.83),
                    (1.27, 0.28, 0, 0.74),
                    (1.78, 0.15, if variant == 0 { 0 } else { 12 }, 0.55),
                    (2.53, 0.35, 0, 0.87),
                    (3.29, 0.20, if bar % 4 == 3 { 7 } else { 0 }, 0.74),
                    (3.76, 0.15, if variant == 2 { 10 } else { 0 }, 0.60),
                ] {
                    if variant != 0 || beat != 1.78 {
                        add(start + beat, span, root + interval, velocity);
                    }
                }
            }
            4 => {
                let voicing = if bar % 4 == 3 {
                    [52, 59, 63, 66]
                } else {
                    [54, 57, 61, 68]
                };
                let accent = [0.79, 1.53, 2.28][variant];
                for (voice, pitch) in voicing.into_iter().enumerate() {
                    if bar % 2 == 0 || variant == 1 {
                        add(start + accent + voice as f64 * 0.008, 0.15, pitch, 0.48);
                    }
                    if bar % 4 == 1 {
                        add(start + 3.27 + voice as f64 * 0.008, 0.18, pitch, 0.34);
                    }
                }
            }
            5 => {
                for (beat, pitch, velocity) in [(0.79, 73, 0.59), (2.03, 68, 0.48), (3.3, 76, 0.39)]
                {
                    if (bar + variant as i32) % 3 == 0 {
                        add(
                            start + beat,
                            0.17 + f64::from(bar % 2) * 0.08,
                            pitch,
                            velocity,
                        );
                    }
                }
            }
            _ => {
                if bar % 4 == 0 {
                    for pitch in [54, 61, if variant == 1 { 64 } else { 68 }] {
                        add(start + 0.11, 3.45, pitch, 0.39);
                    }
                }
            }
        }
    }
    notes.sort_by(|a, b| a.beat.total_cmp(&b.beat));
    Clip::new(label, PHRASE, Source::Midi(notes))
}

fn percussion(label: String, lane: usize, variant: usize) -> Clip {
    const RATE: u32 = 24_000;
    let frames_per_beat = 60.0 / TEMPO * f64::from(RATE);
    let mut phrase = vec![[0.0; 2]; (PHRASE * frames_per_beat).ceil() as usize];
    let hits = if lane == 2 { [2, 3, 5] } else { [6, 4, 5] };
    let hits = hits.map(|index| {
        let Source::Audio { frames, .. } = core_library::sample(index, TEMPO).unwrap().source
        else {
            unreachable!()
        };
        frames
    });
    for step in 0..128 {
        let beat = step as f64 * 0.25 + if step % 2 == 1 { 0.046 } else { 0.012 };
        let hit = if lane == 2 {
            match (step % 16, variant) {
                (2 | 10, 1 | 2) => Some((1, 0.64)),
                (2 | 6 | 10 | 14, _) => Some((0, 0.73)),
                (1 | 7 | 11 | 15, 1 | 2) => Some((2, 0.39)),
                (3 | 9 | 13, 2) => Some((0, 0.35)),
                _ => None,
            }
        } else {
            match (step % 32, variant) {
                (4 | 12 | 20 | 28, 1 | 2) => Some((1, 0.65)),
                (7 | 19 | 25, _) => Some((0, 0.64)),
                (13 | 29 | 31, 2) => Some((2, 0.34)),
                _ => None,
            }
        };
        if let Some((sample, gain)) = hit {
            let offset = (beat * frames_per_beat).round() as usize;
            let pan = if (step / 2) % 2 == 0 { 0.82 } else { 1.0 };
            for (out, source) in phrase[offset..].iter_mut().zip(hits[sample].iter()) {
                out[0] += source[0] * gain * pan;
                out[1] += source[1] * gain * (1.82 - pan);
            }
        }
    }
    Clip::new(
        label,
        PHRASE,
        Source::Audio {
            frames: Arc::new(phrase),
            rate: RATE,
        },
    )
}
