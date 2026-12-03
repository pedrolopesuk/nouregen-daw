use crate::project::{Clip, Instrument, Source};
use std::{
    io::Cursor,
    sync::{Arc, OnceLock},
};

pub(crate) struct DrumSample {
    pub name: &'static str,
    pub category: &'static str,
    pub pack: &'static str,
    wav: &'static [u8],
}

macro_rules! hits {
    ($($pack:literal, $name:literal, $kind:literal, $file:literal;)*) => {
        pub(crate) const BANK: &[DrumSample] = &[$(DrumSample {
            name: $name,
            category: $kind,
            pack: $pack,
            wav: include_bytes!(concat!("../assets/drums/", $file, ".wav")),
        }),*];
    };
}

hits! {
    "Studio Acoustic", "Room Kick", "Kick", "room-kick";
    "Studio Acoustic", "Room Snare", "Snare", "room-snare";
    "Studio Acoustic", "Room Ghost Snare", "Snare", "room-ghost";
    "Studio Acoustic", "Room Cross Stick", "Rim", "room-stick";
    "Studio Acoustic", "Room Rimshot", "Snare", "room-rimshot";
    "Studio Acoustic", "Room Closed Hat", "Hi-hat", "room-hat";
    "Studio Acoustic", "Room Open Hat", "Hi-hat", "room-open";
    "Studio Acoustic", "Room Pedal Hat", "Hi-hat", "room-pedal";
    "Studio Acoustic", "Room High Tom", "Tom", "room-high-tom";
    "Studio Acoustic", "Room Floor Tom", "Tom", "room-floor-tom";
    "Studio Acoustic", "Room Ride", "Cymbal", "room-ride";
    "Studio Acoustic", "Room Ride Bell", "Cymbal", "room-bell";
    "Studio Acoustic", "Room Crash", "Cymbal", "room-crash";
    "Analog Rhythm", "Circuit Kick", "Kick", "circuit-kick";
    "Analog Rhythm", "Circuit Long Kick", "Kick", "circuit-long-kick";
    "Analog Rhythm", "Circuit Snare", "Snare", "circuit-snare";
    "Analog Rhythm", "Circuit Clap", "Clap", "circuit-clap";
    "Analog Rhythm", "Circuit Closed Hat", "Hi-hat", "circuit-hat";
    "Analog Rhythm", "Circuit Open Hat", "Hi-hat", "circuit-open";
    "Analog Rhythm", "Circuit Rim", "Rim", "circuit-rim";
    "Analog Rhythm", "Circuit Cowbell", "Percussion", "circuit-cowbell";
    "Analog Rhythm", "Circuit Maraca", "Percussion", "circuit-maraca";
    "Analog Rhythm", "Circuit Clave", "Percussion", "circuit-clave";
    "Analog Rhythm", "Circuit Low Tom", "Tom", "circuit-low-tom";
    "Analog Rhythm", "Circuit High Tom", "Tom", "circuit-high-tom";
    "Analog Rhythm", "Circuit Cymbal", "Cymbal", "circuit-cymbal";
}

struct Recording {
    frames: Arc<Vec<[f32; 2]>>,
    rate: u32,
}

fn recordings() -> &'static [Recording] {
    static RECORDINGS: OnceLock<Vec<Recording>> = OnceLock::new();
    RECORDINGS.get_or_init(|| {
        BANK.iter()
            .map(|sample| {
                let mut reader = hound::WavReader::new(Cursor::new(sample.wav))
                    .expect("valid embedded drum WAV");
                let spec = reader.spec();
                let mut pcm = reader.samples::<i16>();
                let mut frames = Vec::new();
                while let Some(left) = pcm.next() {
                    let left = left.expect("valid embedded drum PCM");
                    let right = if spec.channels == 2 {
                        pcm.next()
                            .expect("complete stereo frame")
                            .expect("valid embedded drum PCM")
                    } else {
                        left
                    };
                    frames.push([f32::from(left) / 32_768.0, f32::from(right) / 32_768.0]);
                }
                Recording {
                    frames: Arc::new(frames),
                    rate: spec.sample_rate,
                }
            })
            .collect()
    })
}

pub(crate) fn preload() {
    let _ = recordings();
}

pub(crate) fn seconds(index: usize) -> f64 {
    let sample = &recordings()[index];
    sample.frames.len() as f64 / f64::from(sample.rate)
}

pub(crate) fn clip(index: usize, tempo: f64) -> Option<Clip> {
    let sample = BANK.get(index)?;
    let recording = &recordings()[index];
    Some(Clip::new(
        sample.name.into(),
        seconds(index) * tempo / 60.0,
        Source::Audio {
            frames: Arc::clone(&recording.frames),
            rate: recording.rate,
        },
    ))
}

pub(crate) fn mapping(instrument: Instrument) -> &'static [(u8, usize)] {
    match instrument {
        Instrument::AcousticDrums => &[
            (36, 0),
            (37, 3),
            (38, 1),
            (39, 4),
            (40, 2),
            (41, 9),
            (42, 5),
            (44, 7),
            (46, 6),
            (48, 8),
            (49, 12),
            (51, 10),
            (53, 11),
        ],
        Instrument::AnalogDrums => &[
            (35, 14),
            (36, 13),
            (37, 19),
            (38, 15),
            (39, 16),
            (41, 23),
            (42, 17),
            (44, 17),
            (46, 18),
            (48, 24),
            (49, 25),
            (51, 25),
            (54, 21),
            (56, 20),
            (75, 22),
        ],
        _ => &[],
    }
}

pub(crate) fn hit(sample: usize, seconds: f64) -> [f32; 2] {
    let sample = &recordings()[sample];
    let position = seconds * f64::from(sample.rate);
    let index = position as usize;
    let Some(&a) = sample.frames.get(index) else {
        return [0.0; 2];
    };
    let b = sample.frames.get(index + 1).copied().unwrap_or_default();
    let fraction = position.fract() as f32;
    std::array::from_fn(|channel| a[channel] + (b[channel] - a[channel]) * fraction)
}
