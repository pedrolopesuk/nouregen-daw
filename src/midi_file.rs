use crate::project::{Clip, Instrument, MAX_BEAT, MAX_TRACKS, Note, Source};
use midly::{Format, Header, MetaMessage, MidiMessage, Smf, Timing, TrackEvent, TrackEventKind};
use std::{collections::VecDeque, fs::File, io::Read, path::Path};

const EXPORT_RESOLUTION: u16 = 960;
const NOTE_LIMIT: usize = 4096;

pub(crate) fn is_midi(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mid") || ext.eq_ignore_ascii_case("midi"))
}

pub(crate) fn read(path: &Path) -> Result<Vec<(Clip, Instrument)>, String> {
    const FILE_LIMIT: u64 = 16 * 1024 * 1024;
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(FILE_LIMIT + 1).read_to_end(&mut bytes))
        .map_err(|err| err.to_string())?;
    if bytes.len() as u64 > FILE_LIMIT {
        return Err("MIDI file exceeds the 16 MB import limit".into());
    }
    let fallback = path
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or("MIDI");
    parse(&bytes, fallback)
}

fn parse(bytes: &[u8], fallback: &str) -> Result<Vec<(Clip, Instrument)>, String> {
    let file = Smf::parse(bytes).map_err(|err| err.to_string())?;
    let Timing::Metrical(resolution) = file.header.timing else {
        return Err("Timecode-based MIDI files are unsupported".into());
    };
    if resolution.as_int() == 0 {
        return Err("Invalid MIDI timing resolution".into());
    }
    let resolution = f64::from(resolution.as_int());
    let mut clips = Vec::new();
    for (index, track) in file.tracks.into_iter().enumerate() {
        let mut active = vec![VecDeque::new(); 16 * 128];
        let mut notes = Vec::new();
        let mut name = None;
        let mut drums = true;
        let mut tick = 0_u64;
        let mut opened = 0;
        let mut add = |start: u64, finish: u64, pitch, velocity: u8| {
            let beat = start as f64 / resolution;
            let end = (finish as f64 / resolution).min(MAX_BEAT);
            if end > beat && notes.len() < NOTE_LIMIT {
                notes.push(Note {
                    beat,
                    length: end - beat,
                    pitch,
                    velocity: f32::from(velocity) / 127.0,
                });
            }
        };
        for event in track {
            tick += u64::from(event.delta.as_int());
            if tick as f64 / resolution > MAX_BEAT {
                return Err("MIDI file extends beyond the project timeline".into());
            }
            match event.kind {
                TrackEventKind::Midi { channel, message } => {
                    let channel = usize::from(channel.as_int());
                    match message {
                        MidiMessage::NoteOn { key, vel } if vel.as_int() != 0 => {
                            opened += 1;
                            if opened > NOTE_LIMIT {
                                return Err(format!(
                                    "MIDI track {} exceeds {NOTE_LIMIT} notes",
                                    index + 1
                                ));
                            }
                            drums &= channel == 9;
                            active[channel * 128 + usize::from(key.as_int())]
                                .push_back((tick, vel.as_int()));
                        }
                        MidiMessage::NoteOff { key, .. } | MidiMessage::NoteOn { key, .. } => {
                            if let Some((start, velocity)) =
                                active[channel * 128 + usize::from(key.as_int())].pop_front()
                            {
                                add(start, tick, key.as_int(), velocity);
                            }
                        }
                        _ => {}
                    }
                }
                TrackEventKind::Meta(MetaMessage::TrackName(value)) if !value.is_empty() => {
                    name = Some(
                        String::from_utf8_lossy(value)
                            .trim()
                            .chars()
                            .take(100)
                            .collect::<String>(),
                    );
                }
                _ => {}
            }
        }
        for (key, pending) in active.into_iter().enumerate() {
            for (start, velocity) in pending {
                add(start, tick.max(start + 1), (key % 128) as u8, velocity);
            }
        }
        if notes.is_empty() {
            continue;
        }
        if clips.len() == MAX_TRACKS {
            return Err("MIDI file has more tracks than Nouregen can load".into());
        }
        notes.sort_by(|a, b| a.beat.total_cmp(&b.beat).then(a.pitch.cmp(&b.pitch)));
        let end = notes
            .iter()
            .map(|note| note.beat + note.length)
            .fold(tick as f64 / resolution, f64::max);
        let name = name.filter(|text| !text.is_empty()).unwrap_or_else(|| {
            if index == 0 {
                fallback.into()
            } else {
                format!("{fallback} {}", index + 1)
            }
        });
        clips.push((
            Clip::new(name, end, Source::Midi(notes)),
            if drums {
                Instrument::Drums
            } else {
                Instrument::Keys
            },
        ));
    }
    if clips.is_empty() {
        return Err("MIDI file has no playable notes".into());
    }
    Ok(clips)
}

pub(crate) fn write(path: &Path, clip: &Clip, tempo: f64, drums: bool) -> Result<(), String> {
    encode(clip, tempo, drums)?
        .save(path)
        .map_err(|err| err.to_string())
}

fn encode(clip: &Clip, tempo: f64, drums: bool) -> Result<Smf<'_>, String> {
    let Source::Midi(notes) = &clip.source else {
        return Err("Select a MIDI clip".into());
    };
    let mut file = Smf::new(Header::new(
        Format::SingleTrack,
        Timing::Metrical(EXPORT_RESOLUTION.into()),
    ));
    let ticks = |beats: f64| (beats * f64::from(EXPORT_RESOLUTION)).round() as u32;
    let length = ticks(clip.beats).max(1);
    let channel = (if drums { 9_u8 } else { 0 }).into();
    let mut events = Vec::new();
    for note in notes {
        let from = (note.beat - clip.offset).max(0.0);
        let to = (note.beat + note.length - clip.offset).min(clip.beats);
        if to <= from || note.velocity == 0.0 {
            continue;
        }
        let start = ticks(from).min(length - 1);
        let end = ticks(to).max(start + 1).min(length);
        let key = note.pitch.into();
        let vel = ((note.velocity * 127.0).round().clamp(1.0, 127.0) as u8).into();
        events.push((start, true, MidiMessage::NoteOn { key, vel }));
        events.push((end, false, MidiMessage::NoteOff { key, vel: 0.into() }));
    }
    events.sort_by_key(|&(tick, is_on, _)| (tick, is_on));
    let mut track = vec![
        TrackEvent {
            delta: 0.into(),
            kind: TrackEventKind::Meta(MetaMessage::TrackName(clip.name.as_bytes())),
        },
        TrackEvent {
            delta: 0.into(),
            kind: TrackEventKind::Meta(MetaMessage::Tempo(
                ((60_000_000.0 / tempo).round() as u32).into(),
            )),
        },
    ];
    let mut previous = 0;
    for (tick, _, message) in events {
        track.push(TrackEvent {
            delta: (tick - previous).into(),
            kind: TrackEventKind::Midi { channel, message },
        });
        previous = tick;
    }
    track.push(TrackEvent {
        delta: (length - previous).into(),
        kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
    });
    file.tracks.push(track);
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn midi_round_trip_keeps_trimmed_notes_velocity_and_trailing_space() {
        let mut clip = Clip::new(
            "Trimmed kit".into(),
            4.0,
            Source::Midi(vec![
                Note {
                    beat: 0.75,
                    length: 0.5,
                    pitch: 36,
                    velocity: 91.0 / 127.0,
                },
                Note {
                    beat: 4.5,
                    length: 1.0,
                    pitch: 38,
                    velocity: 71.0 / 127.0,
                },
            ]),
        );
        clip.offset = 1.0;
        let mut bytes = Vec::new();
        encode(&clip, 112.0, true)
            .unwrap()
            .write_std(&mut bytes)
            .unwrap();
        let mut imported = parse(&bytes, "Test").unwrap();
        let (result, instrument) = imported.pop().unwrap();
        assert_eq!(instrument, Instrument::Drums);
        assert_eq!(result.name, clip.name);
        assert_eq!(result.beats, clip.beats);
        let Source::Midi(notes) = result.source else {
            panic!("expected MIDI");
        };
        assert_eq!(notes.len(), 2);
        assert_eq!(
            (notes[0].beat, notes[0].length, notes[0].velocity),
            (0.0, 0.25, 91.0 / 127.0)
        );
        assert_eq!((notes[1].beat, notes[1].length), (3.5, 0.5));
    }
}
