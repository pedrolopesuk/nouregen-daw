use crate::{effects::Effect, input::InputRoute};
use serde::{Deserialize, Serialize};
use std::{path::Path, sync::Arc};

pub const MAX_TRACKS: usize = 24;
pub const MAX_SCENES: usize = 16;
pub const MAX_BEAT: f64 = 4096.0;
pub const MIN_BEATS: f64 = 0.00001;
// A finite value keeps silence serializable in both project files and assistant tool data.
pub const SILENT_GAIN_DB: f32 = -61.0;
pub const COLORS: [[u8; 3]; 8] = [
    [232, 153, 108],
    [125, 168, 243],
    [109, 199, 171],
    [181, 147, 230],
    [235, 130, 162],
    [212, 187, 115],
    [105, 195, 219],
    [163, 183, 125],
];

pub const ROOT_NAMES: [&str; 12] = [
    "C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scale {
    Major,
    Minor,
    Dorian,
    Phrygian,
    Mixolydian,
    HarmonicMinor,
    MajorPentatonic,
    MinorPentatonic,
    Chromatic,
}

impl Scale {
    pub const ALL: [Self; 9] = [
        Self::Major,
        Self::Minor,
        Self::Dorian,
        Self::Phrygian,
        Self::Mixolydian,
        Self::HarmonicMinor,
        Self::MajorPentatonic,
        Self::MinorPentatonic,
        Self::Chromatic,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Major => "Major",
            Self::Minor => "Minor",
            Self::Dorian => "Dorian",
            Self::Phrygian => "Phrygian",
            Self::Mixolydian => "Mixolydian",
            Self::HarmonicMinor => "Harmonic Minor",
            Self::MajorPentatonic => "Major Pentatonic",
            Self::MinorPentatonic => "Minor Pentatonic",
            Self::Chromatic => "Chromatic",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MusicalKey {
    pub root: u8,
    pub scale: Scale,
}

impl MusicalKey {
    pub fn label(self) -> String {
        format!("{} {}", ROOT_NAMES[self.root as usize], self.scale.label())
    }

    pub fn contains_pitch(self, pitch: u8) -> bool {
        let interval = (i16::from(pitch) - i16::from(self.root)).rem_euclid(12);
        let intervals: &[i16] = match self.scale {
            Scale::Major => &[0, 2, 4, 5, 7, 9, 11],
            Scale::Minor => &[0, 2, 3, 5, 7, 8, 10],
            Scale::Dorian => &[0, 2, 3, 5, 7, 9, 10],
            Scale::Phrygian => &[0, 1, 3, 5, 7, 8, 10],
            Scale::Mixolydian => &[0, 2, 4, 5, 7, 9, 10],
            Scale::HarmonicMinor => &[0, 2, 3, 5, 7, 8, 11],
            Scale::MajorPentatonic => &[0, 2, 4, 7, 9],
            Scale::MinorPentatonic => &[0, 3, 5, 7, 10],
            Scale::Chromatic => return true,
        };
        intervals.contains(&interval)
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub beat: f64,
    pub length: f64,
    pub pitch: u8,
    pub velocity: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Instrument {
    Drums,
    Bass,
    Chords,
    Keys,
    AcousticDrums,
    AnalogDrums,
    AnalogPulse,
    FmPluck,
    DubOrgan,
}
impl Instrument {
    pub const ALL: [Self; 9] = [
        Self::Drums,
        Self::Bass,
        Self::Chords,
        Self::Keys,
        Self::AcousticDrums,
        Self::AnalogDrums,
        Self::AnalogPulse,
        Self::FmPluck,
        Self::DubOrgan,
    ];

    pub fn is_drums(self) -> bool {
        matches!(self, Self::Drums | Self::AcousticDrums | Self::AnalogDrums)
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub enum Source {
    Midi(Vec<Note>),
    Audio {
        frames: Arc<Vec<[f32; 2]>>,
        rate: u32,
    },
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Clip {
    pub name: String,
    pub beats: f64,
    pub source: Source,
    // MIDI positions are measured in beats. Audio offsets and fades use seconds.
    pub offset: f64,
    pub enabled: bool,
    pub fade_in: f64,
    pub fade_out: f64,
    pub fade_in_elapsed: f64,
    pub fade_out_elapsed: f64,
    pub fade_shape: [f64; 2],
    pub audio: AudioClipSettings,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct AudioClipSettings {
    pub gain: f32,
    pub speed: f64,
}

impl Default for AudioClipSettings {
    fn default() -> Self {
        Self {
            gain: 1.0,
            speed: 1.0,
        }
    }
}

impl Clip {
    pub fn new(name: String, beats: f64, source: Source) -> Self {
        Self {
            name,
            beats,
            source,
            offset: 0.0,
            enabled: true,
            fade_in: 0.0,
            fade_out: 0.0,
            fade_in_elapsed: 0.0,
            fade_out_elapsed: 0.0,
            fade_shape: [0.0; 2],
            audio: AudioClipSettings::default(),
        }
    }

    pub fn fade_left(&self) -> f64 {
        (self.fade_in - self.fade_in_elapsed).max(0.0)
    }
    pub fn fade_right(&self) -> f64 {
        (self.fade_out - self.fade_out_elapsed).max(0.0)
    }

    pub fn fade_level(&self, side: usize, seconds_from_edge: f64) -> f32 {
        let (length, elapsed) = if side == 0 {
            (self.fade_in, self.fade_in_elapsed)
        } else {
            (self.fade_out, self.fade_out_elapsed)
        };
        if length <= 0.0 {
            return 1.0;
        }
        let progress = ((seconds_from_edge + elapsed) / length).clamp(0.0, 1.0) as f32;
        let shape = self.fade_shape[side] as f32;
        if shape == 0.0 || progress == 1.0 {
            progress
        } else {
            progress.powf(shape.exp2())
        }
    }

    pub fn fade_gain(&self, elapsed: f64, duration: f64) -> f32 {
        self.fade_level(0, elapsed) * self.fade_level(1, duration - elapsed)
    }

    pub fn unit(&self, tempo: f64) -> f64 {
        if matches!(self.source, Source::Audio { .. }) {
            60.0 / tempo
        } else {
            1.0
        }
    }

    pub fn media_end(&self, tempo: f64) -> f64 {
        match &self.source {
            Source::Midi(_) => MAX_BEAT - self.offset,
            Source::Audio { frames, rate } => {
                ((frames.len() as f64 / f64::from(*rate) - self.offset) / self.source_unit(tempo))
                    .max(self.beats)
            }
        }
    }

    pub fn source_unit(&self, tempo: f64) -> f64 {
        if matches!(self.source, Source::Audio { .. }) {
            self.unit(tempo) * self.audio.speed
        } else {
            self.unit(tempo)
        }
    }

    pub fn audio_frames(&self, tempo: f64) -> Option<&[[f32; 2]]> {
        let Source::Audio { frames, rate } = &self.source else {
            return None;
        };
        let from = (self.offset * f64::from(*rate)).floor() as usize;
        let until = ((self.offset + self.beats * self.source_unit(tempo)) * f64::from(*rate)).ceil()
            as usize;
        Some(&frames[from.min(frames.len())..until.min(frames.len())])
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Locator {
    pub name: String,
    pub beat: f64,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Region<C = Clip> {
    pub start: f64,
    pub clip: C,
}

#[derive(Clone)]
pub struct ReferenceAudio {
    pub name: String,
    pub start: f64,
    pub frames: Arc<Vec<[f32; 2]>>,
    pub rate: u32,
    pub offset: usize,
    pub length: usize,
}

impl ReferenceAudio {
    pub fn end(&self, tempo: f64) -> f64 {
        self.start + self.length as f64 / f64::from(self.rate) * tempo / 60.0
    }

    pub fn frame_at_beat(&self, beat: f64, tempo: f64) -> usize {
        ((beat - self.start) * 60.0 / tempo * f64::from(self.rate))
            .round()
            .max(0.0) as usize
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReferenceChannel {
    Left,
    #[default]
    Center,
    Right,
}

#[derive(Clone, Default)]
pub struct ReferenceLane {
    pub clips: Vec<ReferenceAudio>,
    pub gain: f32,
    pub channel: ReferenceChannel,
    pub mono: bool,
}

impl ReferenceLane {
    pub fn end(&self, tempo: f64) -> f64 {
        self.clips
            .iter()
            .map(|clip| clip.end(tempo))
            .fold(0.0, f64::max)
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Track<C = Clip> {
    pub name: String,
    pub color: usize,
    pub instrument: Option<Instrument>,
    pub gain: f32,
    pub pan: f32,
    pub mute: bool,
    pub solo: bool,
    pub regions: Vec<Region<C>>,
    pub slots: Vec<Option<C>>,
}

impl Track {
    pub fn new(name: String, color: usize, instrument: Option<Instrument>, scenes: usize) -> Self {
        Self {
            name,
            color: color % COLORS.len(),
            instrument,
            gain: -6.0,
            pan: 0.0,
            mute: false,
            solo: false,
            regions: Vec::new(),
            slots: vec![None; scenes],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Parameter {
    #[default]
    Gain,
    Pan,
}

impl Parameter {
    pub fn bounds(self) -> (f32, f32) {
        match self {
            Self::Gain => (-60.0, 6.0),
            Self::Pan => (-1.0, 1.0),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Gain => "Volume",
            Self::Pan => "Pan",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Breakpoint {
    pub beat: f64,
    pub value: f32,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Automation {
    pub gain: Vec<Breakpoint>,
    pub pan: Vec<Breakpoint>,
}

impl Automation {
    pub fn lane(&self, param: Parameter) -> &[Breakpoint] {
        match param {
            Parameter::Gain => &self.gain,
            Parameter::Pan => &self.pan,
        }
    }
    pub fn lane_mut(&mut self, param: Parameter) -> &mut Vec<Breakpoint> {
        match param {
            Parameter::Gain => &mut self.gain,
            Parameter::Pan => &mut self.pan,
        }
    }
}

pub fn envelope(points: &[Breakpoint], beat: f64) -> Option<f32> {
    let upper = points.partition_point(|p| p.beat <= beat);
    match (
        upper.checked_sub(1).map(|index| points[index]),
        points.get(upper),
    ) {
        (Some(a), Some(b)) => {
            Some(a.value + (b.value - a.value) * ((beat - a.beat) / (b.beat - a.beat)) as f32)
        }
        (Some(last), None) => Some(last.value),
        (None, Some(first)) => Some(first.value),
        (None, None) => None,
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Project<
    C = Clip,
    L = Vec<Locator>,
    A = Vec<Automation>,
    F = Vec<Effect>,
    I = Vec<InputRoute>,
> {
    pub name: String,
    pub tempo: f64,
    pub scenes: Vec<String>,
    pub tracks: Vec<Track<C>>,
    pub master: f32,
    pub loop_on: bool,
    pub loop_start: f64,
    pub loop_end: f64,
    pub click: bool,
    pub locators: L,
    pub automation: A,
    pub effects: F,
    pub inputs: I,
    #[serde(skip)]
    pub key: Option<MusicalKey>,
    #[serde(skip)]
    pub reference: ReferenceLane,
    #[serde(skip)]
    pub(crate) bounces: Vec<BounceOrigin>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct BounceOrigin {
    pub rendered: usize,
    pub source: usize,
    pub source_muted_before: Option<bool>,
    pub source_solo_before: Option<bool>,
}

impl Project {
    pub fn empty() -> Self {
        Self {
            name: "Untitled".into(),
            tempo: 120.0,
            scenes: vec!["Scene 1".into()],
            tracks: Vec::new(),
            master: -3.0,
            loop_on: false,
            loop_start: 0.0,
            loop_end: 16.0,
            click: false,
            locators: Vec::new(),
            automation: Vec::new(),
            effects: Vec::new(),
            inputs: Vec::new(),
            key: None,
            reference: ReferenceLane::default(),
            bounces: Vec::new(),
        }
    }

    pub fn input_route(&self, track: usize) -> InputRoute {
        self.inputs.get(track).cloned().unwrap_or_default()
    }

    pub fn set_input_route(&mut self, track: usize, route: InputRoute) {
        self.inputs
            .resize_with(self.tracks.len(), InputRoute::default);
        self.inputs[track] = route;
    }

    pub fn lane(&self, track: usize, param: Parameter) -> &[Breakpoint] {
        self.automation.get(track).map_or(&[], |a| a.lane(param))
    }

    pub fn lane_mut(&mut self, track: usize, param: Parameter) -> &mut Vec<Breakpoint> {
        if self.automation.len() <= track {
            self.automation.resize_with(track + 1, Automation::default);
        }
        self.automation[track].lane_mut(param)
    }

    pub fn set_tempo(&mut self, tempo: f64) {
        let ratio = tempo / self.tempo;
        self.tempo = tempo;
        let update = |clip: &mut Clip, end: f64| {
            if matches!(clip.source, Source::Audio { .. }) {
                let target = (clip.beats * ratio).max(MIN_BEATS);
                clip.beats = target.min(end);
                clip.fade_out_elapsed += (target - clip.beats) * 60.0 / tempo;
            }
        };
        for track in &mut self.tracks {
            for region in &mut track.regions {
                update(&mut region.clip, MAX_BEAT - region.start);
            }
            for clip in track.slots.iter_mut().flatten() {
                update(clip, MAX_BEAT);
            }
        }
    }

    pub fn end(&self) -> f64 {
        self.tracks
            .iter()
            .flat_map(|track| &track.regions)
            .map(|region| region.start + region.clip.beats)
            .fold(0.0, f64::max)
    }

    pub fn validate(&self) -> bool {
        let range = |x: f64, a, b| x.is_finite() && (a..=b).contains(&x);
        let gain = |x: f32| x == SILENT_GAIN_DB || (-60.0..=6.0).contains(&x);
        let clip_valid = |clip: &Clip, midi: bool| {
            range(clip.beats, MIN_BEATS, MAX_BEAT)
                && range(clip.offset, 0.0, MAX_BEAT * 1.5)
                && range(clip.fade_in, 0.0, MAX_BEAT * 1.5)
                && range(clip.fade_out, 0.0, MAX_BEAT * 1.5)
                && clip.fade_in_elapsed.is_finite()
                && clip.fade_in_elapsed >= 0.0
                && clip.fade_out_elapsed.is_finite()
                && clip.fade_out_elapsed >= 0.0
                && clip
                    .fade_shape
                    .into_iter()
                    .all(|shape| range(shape, -2.0, 2.0))
                && match &clip.source {
                    Source::Midi(notes) => {
                        midi && notes.len() <= 4096
                            && notes.iter().all(|n| {
                                range(n.beat, 0.0, MAX_BEAT)
                                    && range(n.length, 0.00001, MAX_BEAT)
                                    && n.pitch <= 127
                                    && (0.0..=1.0).contains(&n.velocity)
                            })
                    }
                    Source::Audio { frames, rate } => {
                        !midi
                            && (0.001..=10.0).contains(&clip.audio.gain)
                            && (0.24..=4.24).contains(&clip.audio.speed)
                            && (1..=768000).contains(rate)
                            && !frames.is_empty()
                            && clip.offset < frames.len() as f64 / f64::from(*rate)
                            && frames.iter().flatten().all(|sample| sample.is_finite())
                    }
                }
        };
        self.key.is_none_or(|key| key.root < 12)
            && gain(self.reference.gain)
            && self.reference.clips.len() <= 256
            && self.reference.clips.iter().all(|reference| {
                range(reference.start, 0.0, MAX_BEAT - MIN_BEATS)
                    && (1..=768000).contains(&reference.rate)
                    && (1..=32_000_000).contains(&reference.frames.len())
                    && reference.length > 0
                    && reference
                        .offset
                        .checked_add(reference.length)
                        .is_some_and(|end| end <= reference.frames.len())
                    && reference
                        .frames
                        .iter()
                        .flatten()
                        .all(|sample| sample.is_finite())
            })
            && range(self.tempo, 40.0, 240.0)
            && range(self.loop_start, 0.0, MAX_BEAT - MIN_BEATS)
            && range(self.loop_end, self.loop_start + MIN_BEATS, MAX_BEAT)
            && self.locators.len() <= 256
            && self.locators.iter().all(|m| range(m.beat, 0.0, MAX_BEAT))
            && gain(self.master)
            && (1..=MAX_SCENES).contains(&self.scenes.len())
            && self.tracks.len() <= MAX_TRACKS
            && self.bounces.len() <= self.tracks.len()
            && self.bounces.iter().enumerate().all(|(i, origin)| {
                origin.source < self.tracks.len()
                    && origin.rendered < self.tracks.len()
                    && origin.source != origin.rendered
                    && !self.bounces[..i]
                        .iter()
                        .any(|earlier| earlier.rendered == origin.rendered)
            })
            && self.inputs.len() <= self.tracks.len()
            && self
                .effects
                .iter()
                .filter(|effect| !crate::channel_strip::is_utility(effect))
                .count()
                <= 64
            && self.effects.iter().enumerate().all(|(index, effect)| {
                (effect.target < self.tracks.len() || effect.target == MAX_TRACKS)
                    && (!crate::channel_strip::is_utility(effect)
                        || (effect.target < self.tracks.len()
                            && !self.effects[..index].iter().any(|old| {
                                crate::channel_strip::is_utility(old) && old.target == effect.target
                            })))
                    && (effect.target == MAX_TRACKS
                        || !crate::core_library::identify(effect)
                            .is_some_and(|device| crate::matrix::kind(device.id).is_some()))
                    && effect.controls.len() <= 512
                    && (effect.automation.is_empty()
                        || crate::core_library::identify(effect).is_some_and(|device| !device.midi))
                    && effect.automation.len() <= effect.controls.len()
                    && effect.automation.iter().enumerate().all(|(index, lane)| {
                        effect.controls.iter().any(|control| control.id == lane.id)
                            && effect.automation[..index]
                                .iter()
                                .all(|other| other.id != lane.id)
                            && !lane.points.is_empty()
                            && lane.points.len() <= 4096
                            && lane.points.iter().all(|point| {
                                range(point.beat, 0.0, MAX_BEAT)
                                    && (0.0..=1.0).contains(&point.value)
                            })
                            && lane
                                .points
                                .windows(2)
                                .all(|pair| pair[0].beat < pair[1].beat)
                    })
                    && (effect.xy[0].is_none() || effect.xy[0] != effect.xy[1])
                    && effect
                        .xy
                        .iter()
                        .flatten()
                        .all(|id| effect.controls.iter().any(|control| control.id == *id))
                    && effect
                        .controls
                        .iter()
                        .all(|c| (0.0..=1.0).contains(&c.value))
            })
            && (self.automation.len() <= self.tracks.len()
                || (self.automation.len() == MAX_TRACKS + 1
                    && self.automation[self.tracks.len()..MAX_TRACKS]
                        .iter()
                        .all(|a| a.gain.is_empty() && a.pan.is_empty())
                    && self.automation[MAX_TRACKS].pan.is_empty()))
            && self.automation.iter().all(|automation| {
                [Parameter::Gain, Parameter::Pan]
                    .into_iter()
                    .all(|parameter| {
                        let (min, max) = parameter.bounds();
                        let lane = automation.lane(parameter);
                        lane.len() <= 4096
                            && lane.iter().all(|p| {
                                range(p.beat, 0.0, MAX_BEAT) && (min..=max).contains(&p.value)
                            })
                            && lane.windows(2).all(|pair| pair[0].beat < pair[1].beat)
                    })
            })
            && self.tracks.iter().all(|t| {
                let midi = t.instrument.is_some();
                t.color < COLORS.len()
                    && gain(t.gain)
                    && (-1.0..=1.0).contains(&t.pan)
                    && t.slots.len() == self.scenes.len()
                    && t.slots.iter().flatten().all(|c| clip_valid(c, midi))
                    && t.regions.iter().all(|r| {
                        clip_valid(&r.clip, midi) && range(r.start, 0.0, MAX_BEAT - r.clip.beats)
                    })
            })
    }

    #[cfg(test)]
    pub fn demo() -> Self {
        let mut project = Self::empty();
        project.name = "Night Transit".into();
        project.tempo = 112.0;
        project.locators = [
            (0.0, "Intro"),
            (8.0, "Crossing"),
            (24.0, "After dark"),
            (40.0, "Outro"),
        ]
        .map(|(beat, name)| Locator {
            beat,
            name: name.into(),
        })
        .to_vec();
        project.scenes = [
            "First light",
            "Crossing",
            "Rush hour",
            "After dark",
            "Last train",
        ]
        .map(String::from)
        .to_vec();
        for (name, instrument) in [
            ("Drum Machine", Some(Instrument::Drums)),
            ("Sub Bass", Some(Instrument::Bass)),
            ("Glass Keys", Some(Instrument::Chords)),
            ("Signal Lead", Some(Instrument::Keys)),
            ("Room Tone", None),
        ] {
            let i = project.tracks.len();
            let mut track = Track::new(name.into(), i, instrument, project.scenes.len());
            track.gain = [-5.0, -9.0, -11.0, -13.0, -15.0][i];
            track.pan = [0.0, 0.0, -0.16, 0.18, 0.0][i];
            if let Some(instrument) = instrument {
                let names = [
                    ["Four on floor", "Broken beat", "Full kit", "Half step"],
                    ["Low current", "Bass variation", "Octave drive", "Sub pulse"],
                    [
                        "Glass chords",
                        "Falling voicings",
                        "Open chords",
                        "Soft resolve",
                    ],
                    ["Night signal", "Lead answer", "High register", "Last notes"],
                ];
                let bars: &[usize] = match i {
                    0 => &[0, 1, 2, 2, 3, 0],
                    1 => &[0, 1, 2, 2, 3],
                    2 => &[0, 1, 2, 3],
                    _ => &[1, 2, 3],
                };
                for (v, name) in names[i].into_iter().enumerate() {
                    if i == 3 && v == 0 {
                        continue;
                    }
                    track.slots[v] = Some(demo_midi(name, instrument, v));
                }
                for (index, &v) in bars.iter().enumerate() {
                    let base = [0.0, 0.0, 0.0, 8.0][i];
                    let start = base + index as f64 * if i < 2 { 8.0 } else { 12.0 };
                    if let Some(clip) = &track.slots[v] {
                        let mut clip = clip.clone();
                        if i >= 2 && index % 2 == 1 {
                            if let Source::Midi(notes) = &mut clip.source {
                                notes.truncate(notes.len() / 2);
                            }
                            clip.beats = 4.0;
                        }
                        track.regions.push(Region { start, clip });
                    }
                }
            } else {
                let rate = 24_000;
                let length = (8.0 * 60.0 / project.tempo * f64::from(rate)) as usize;
                let mut rng = 887_193_u32;
                let mut air = 0.0;
                let frames = (0..length)
                    .map(|frame| {
                        rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
                        let noise = rng as f32 / u32::MAX as f32 * 2.0 - 1.0;
                        air += (noise - air) * 0.023;
                        let p = frame as f32 / length as f32;
                        let env = (p * std::f32::consts::PI).sin();
                        let tone = (frame as f32 * 0.029).sin() * 0.018;
                        [(air * 0.67 + tone) * env, (air * 0.6 - tone) * env]
                    })
                    .collect();
                let clip = Clip::new(
                    "Station air".into(),
                    8.0,
                    Source::Audio {
                        frames: Arc::new(frames),
                        rate,
                    },
                );
                track.slots[0] = Some(clip.clone());
                track.slots[3] = Some(clip.clone());
                for start in [0.0, 24.0, 40.0] {
                    track.regions.push(Region {
                        start,
                        clip: clip.clone(),
                    });
                }
            }
            project.tracks.push(track);
        }
        project
    }
}

pub(crate) fn demo_midi(name: &str, instrument: Instrument, variant: usize) -> Clip {
    let mut notes = Vec::new();
    let mut add = |beat, length, pitch, velocity| {
        notes.push(Note {
            beat,
            length,
            pitch,
            velocity,
        })
    };
    for bar in 0..2 {
        let base = f64::from(bar) * 4.0;
        let root = [33, 36, 38, 31][(variant + bar as usize) % 4];
        match instrument {
            Instrument::Drums | Instrument::AcousticDrums | Instrument::AnalogDrums => {
                for step in 0..8 {
                    let b = base + f64::from(step) * 0.5;
                    if (variant.is_multiple_of(2) && step % 2 == 0)
                        || (!variant.is_multiple_of(2) && [0, 3, 6].contains(&step))
                    {
                        add(b, 0.48, 36, 0.96);
                    }
                    if step == 2 || step == 6 {
                        add(b, 0.43, 38, 0.7);
                    }
                    add(b + 0.04, 0.19, 42, if step % 2 == 0 { 0.32 } else { 0.58 });
                }
            }
            Instrument::Bass => {
                for (b, delta, l) in [
                    (0.0, 0, 0.72),
                    (1.0, 0, 0.42),
                    (1.75, 12, 0.2),
                    (2.5, 0, 0.62),
                    (3.5, 7, 0.43),
                ] {
                    add(base + b, l, root + delta, 0.8);
                }
            }
            Instrument::Chords => {
                for interval in [0, 7, 12, 15, 22] {
                    add(
                        base + f64::from(interval) * 0.005,
                        3.35,
                        root + 12 + interval,
                        0.56,
                    );
                }
            }
            Instrument::Keys
            | Instrument::AnalogPulse
            | Instrument::FmPluck
            | Instrument::DubOrgan => {
                for (b, delta) in [(0.5, 19), (1.25, 24), (2.25, 22), (3.0, 15), (3.75, 12)] {
                    add(base + b, 0.24, root + 24 + delta, 0.65);
                }
            }
        }
    }
    Clip::new(name.into(), 8.0, Source::Midi(notes))
}

pub type AnyError = Box<dyn std::error::Error + Send + Sync>;
const MAGIC: &[u8] = b"TANDEM\x0B\n";
const BOUNCE_MAGIC: &[u8] = b"TANDEM\x0C\n";
const V10_MAGIC: &[u8] = b"TANDEM\x0A\n";
const V9_MAGIC: &[u8] = b"TANDEM\x09\n";
const V8_MAGIC: &[u8] = b"TANDEM\x08\n";
const V7_MAGIC: &[u8] = b"TANDEM\x07\n";
const V6_MAGIC: &[u8] = b"TANDEM\x06\n";
const V5_MAGIC: &[u8] = b"TANDEM\x05\n";
const V4_MAGIC: &[u8] = b"TANDEM\x04\n";
const V3_MAGIC: &[u8] = b"TANDEM\x03\n";
const V2_MAGIC: &[u8] = b"TANDEM\x02\n";
const LEGACY_MAGIC: &[u8] = b"TANDEM\x01\n";

#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct LegacyClip {
    name: String,
    beats: f64,
    source: Source,
}

impl From<LegacyClip> for Clip {
    fn from(clip: LegacyClip) -> Self {
        Clip::new(clip.name, clip.beats, clip.source)
    }
}

impl<C, L, A, F, I> Project<C, L, A, F, I> {
    fn map_clips<D, M, B, E, R>(
        self,
        locators: M,
        automation: B,
        effects: E,
        inputs: R,
        mut map: impl FnMut(C) -> D,
    ) -> Project<D, M, B, E, R> {
        Project {
            name: self.name,
            tempo: self.tempo,
            scenes: self.scenes,
            master: self.master,
            loop_on: self.loop_on,
            loop_start: self.loop_start,
            loop_end: self.loop_end,
            click: self.click,
            locators,
            automation,
            effects,
            inputs,
            key: self.key,
            reference: self.reference,
            bounces: self.bounces,
            tracks: self
                .tracks
                .into_iter()
                .map(|old| Track {
                    name: old.name,
                    color: old.color,
                    instrument: old.instrument,
                    gain: old.gain,
                    pan: old.pan,
                    mute: old.mute,
                    solo: old.solo,
                    slots: old
                        .slots
                        .into_iter()
                        .map(|slot| slot.map(&mut map))
                        .collect(),
                    regions: old
                        .regions
                        .into_iter()
                        .map(|r| Region {
                            start: r.start,
                            clip: map(r.clip),
                        })
                        .collect(),
                })
                .collect(),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct StoredClip<F = [f64; 6]> {
    name: String,
    beats: f64,
    offset: f64,
    enabled: bool,
    fade: F,
    source: StoredSource,
}

#[derive(Serialize, Deserialize)]
enum StoredSource {
    Midi(Vec<Note>),
    Audio(usize, u32),
}

#[derive(Serialize, Deserialize)]
struct ProjectFile<F = Vec<Effect>, I = Vec<InputRoute>, C = [f64; 6]> {
    project: Project<StoredClip<C>, Vec<Locator>, Vec<Automation>, F, I>,
    audio: Vec<Arc<Vec<[f32; 2]>>>,
}

impl ProjectFile {
    #[cfg(test)]
    fn encode(project: &Project) -> Self {
        Self::encode_settings(project, |fade, _| fade)
    }
}

impl<C> ProjectFile<Vec<Effect>, Vec<InputRoute>, C> {
    fn encode_settings(project: &Project, pack: impl Fn([f64; 6], AudioClipSettings) -> C) -> Self {
        let mut audio = Vec::new();
        let mut index = std::collections::HashMap::new();
        let project = project.clone().map_clips(
            project.locators.clone(),
            project.automation.clone(),
            project.effects.clone(),
            project.inputs.clone(),
            |clip| {
                let source = match clip.source {
                    Source::Midi(notes) => StoredSource::Midi(notes),
                    Source::Audio { frames, rate } => {
                        let asset = *index.entry(Arc::as_ptr(&frames)).or_insert_with(|| {
                            audio.push(frames);
                            audio.len() - 1
                        });
                        StoredSource::Audio(asset, rate)
                    }
                };
                StoredClip {
                    name: clip.name,
                    beats: clip.beats,
                    offset: clip.offset,
                    enabled: clip.enabled,
                    source,
                    fade: pack(
                        [
                            clip.fade_in,
                            clip.fade_out,
                            clip.fade_in_elapsed,
                            clip.fade_out_elapsed,
                            clip.fade_shape[0],
                            clip.fade_shape[1],
                        ],
                        clip.audio,
                    ),
                }
            },
        );
        Self { project, audio }
    }
}

impl<F, I, C> ProjectFile<F, I, C> {
    fn decode(
        self,
        effects: Vec<Effect>,
        inputs: Vec<InputRoute>,
        unpack: impl Fn(C) -> [f64; 6],
    ) -> Result<Project, AnyError> {
        self.decode_settings(effects, inputs, |stored| {
            (unpack(stored), AudioClipSettings::default())
        })
    }

    fn decode_settings(
        self,
        effects: Vec<Effect>,
        inputs: Vec<InputRoute>,
        unpack: impl Fn(C) -> ([f64; 6], AudioClipSettings),
    ) -> Result<Project, AnyError> {
        let mut invalid = false;
        let locators = self.project.locators.clone();
        let automation = self.project.automation.clone();
        let project = self
            .project
            .map_clips(locators, automation, effects, inputs, |clip| {
                let source = match clip.source {
                    StoredSource::Midi(notes) => Source::Midi(notes),
                    StoredSource::Audio(index, rate) => Source::Audio {
                        frames: self.audio.get(index).cloned().unwrap_or_else(|| {
                            invalid = true;
                            Arc::new(Vec::new())
                        }),
                        rate,
                    },
                };
                let (
                    [
                        fade_in,
                        fade_out,
                        fade_in_elapsed,
                        fade_out_elapsed,
                        left,
                        right,
                    ],
                    audio,
                ) = unpack(clip.fade);
                Clip {
                    name: clip.name,
                    beats: clip.beats,
                    offset: clip.offset,
                    enabled: clip.enabled,
                    source,
                    fade_in,
                    fade_out,
                    fade_in_elapsed,
                    fade_out_elapsed,
                    fade_shape: [left, right],
                    audio,
                }
            });
        if invalid {
            Err("Project references missing audio".into())
        } else {
            Ok(project)
        }
    }
}
const PROJECT_LIMIT: u64 = 512 * 1024 * 1024;

#[derive(Deserialize)]
struct LegacyReferenceAudio {
    name: String,
    start: f64,
    frames: Arc<Vec<[f32; 2]>>,
    rate: u32,
}

#[derive(Serialize, Deserialize)]
struct StoredReferenceLane {
    clips: Vec<(String, f64, u32, usize, usize, usize)>,
    audio: Vec<Arc<Vec<[f32; 2]>>>,
    gain: f32,
    channel: ReferenceChannel,
    mono: bool,
}

impl StoredReferenceLane {
    fn encode(lane: &ReferenceLane) -> Self {
        let mut audio = Vec::new();
        let mut indices = std::collections::HashMap::new();
        let clips = lane
            .clips
            .iter()
            .map(|clip| {
                let asset = *indices.entry(Arc::as_ptr(&clip.frames)).or_insert_with(|| {
                    audio.push(clip.frames.clone());
                    audio.len() - 1
                });
                (
                    clip.name.clone(),
                    clip.start,
                    clip.rate,
                    clip.offset,
                    clip.length,
                    asset,
                )
            })
            .collect();
        Self {
            clips,
            audio,
            gain: lane.gain,
            channel: lane.channel,
            mono: lane.mono,
        }
    }

    fn decode(self) -> Result<ReferenceLane, AnyError> {
        let clips = self
            .clips
            .into_iter()
            .map(|(name, start, rate, offset, length, asset)| {
                let frames = self
                    .audio
                    .get(asset)
                    .cloned()
                    .ok_or("Missing reference audio asset")?;
                Ok::<_, AnyError>(ReferenceAudio {
                    name,
                    start,
                    frames,
                    rate,
                    offset,
                    length,
                })
            })
            .collect::<Result<_, _>>()?;
        Ok(ReferenceLane {
            clips,
            gain: self.gain,
            channel: self.channel,
            mono: self.mono,
        })
    }
}

use bincode::Options;
use std::io::{BufReader, BufWriter, Read, Write};

pub fn save(project: &Project, path: &Path) -> Result<(), AnyError> {
    let device_automation: Vec<_> = project
        .effects
        .iter()
        .map(|effect| &effect.automation)
        .collect();
    let project = ProjectFile::encode_settings(project, |fade, audio| (fade, audio));
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
    {
        let mut writer = BufWriter::new(temp.as_file_mut());
        let lane = &project.project.reference;
        let reference = (!lane.clips.is_empty()
            || lane.gain != 0.0
            || lane.mono
            || lane.channel != ReferenceChannel::Center)
            .then(|| StoredReferenceLane::encode(lane));
        let bounces = &project.project.bounces;
        let reference = if bounces.is_empty() {
            reference
        } else {
            Some(StoredReferenceLane::encode(lane))
        };
        writer.write_all(if !bounces.is_empty() {
            BOUNCE_MAGIC
        } else if reference.is_some() {
            MAGIC
        } else {
            V9_MAGIC
        })?;
        let options = bincode::DefaultOptions::new().with_limit(PROJECT_LIMIT);
        if options.serialized_size(&project)?
            + options.serialized_size(&project.project.key)?
            + options.serialized_size(&device_automation)?
            + if bounces.is_empty() {
                0
            } else {
                options.serialized_size(bounces)?
            }
            + reference
                .as_ref()
                .map(|reference| options.serialized_size(reference))
                .transpose()?
                .unwrap_or(0)
            > PROJECT_LIMIT
        {
            return Err("Project exceeds 512 MiB".into());
        }
        options.serialize_into(&mut writer, &project.project.key)?;
        options.serialize_into(&mut writer, &device_automation)?;
        if let Some(reference) = &reference {
            options.serialize_into(&mut writer, reference)?;
        }
        if !bounces.is_empty() {
            options.serialize_into(&mut writer, bounces)?;
        }
        options.serialize_into(&mut writer, &project)?;
        writer.flush()?;
    }
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(())
}

pub fn open(path: &Path) -> Result<Project, AnyError> {
    let file = std::fs::File::open(path)?;
    if file.metadata()?.len() > PROJECT_LIMIT + MAGIC.len() as u64 {
        return Err("Project exceeds 512 MiB".into());
    }
    let mut reader = BufReader::new(file);
    let mut header = [0; MAGIC.len()];
    reader.read_exact(&mut header)?;
    let codec = bincode::DefaultOptions::new().with_limit(PROJECT_LIMIT);
    let linear = |values: [f64; 4]| {
        let [a, b, c, d] = values;
        [a, b, c, d, 0.0, 0.0]
    };
    let mut project: Project = match header.as_slice() {
        format @ (BOUNCE_MAGIC | MAGIC | V10_MAGIC | V9_MAGIC | V8_MAGIC | V7_MAGIC | V6_MAGIC) => {
            let key = if format != V6_MAGIC {
                codec.deserialize_from(&mut reader)?
            } else {
                None
            };
            let device_automation: Option<Vec<Vec<crate::effects::ControlAutomation>>> = if matches!(
                format,
                BOUNCE_MAGIC | MAGIC | V10_MAGIC | V9_MAGIC | V8_MAGIC
            ) {
                Some(codec.deserialize_from(&mut reader)?)
            } else {
                None
            };
            let reference = if matches!(format, BOUNCE_MAGIC | MAGIC) {
                codec
                    .deserialize_from::<_, StoredReferenceLane>(&mut reader)?
                    .decode()?
            } else if format == V10_MAGIC {
                let old: LegacyReferenceAudio = codec.deserialize_from(&mut reader)?;
                ReferenceLane {
                    clips: vec![ReferenceAudio {
                        name: old.name,
                        start: old.start,
                        length: old.frames.len(),
                        frames: old.frames,
                        rate: old.rate,
                        offset: 0,
                    }],
                    ..ReferenceLane::default()
                }
            } else {
                ReferenceLane::default()
            };
            let bounces = if format == BOUNCE_MAGIC {
                codec.deserialize_from(&mut reader)?
            } else {
                Vec::new()
            };
            let mut project = if matches!(format, BOUNCE_MAGIC | MAGIC | V10_MAGIC | V9_MAGIC) {
                let file: ProjectFile<Vec<Effect>, Vec<InputRoute>, ([f64; 6], AudioClipSettings)> =
                    codec.deserialize_from(&mut reader)?;
                let effects = file.project.effects.clone();
                let inputs = file.project.inputs.clone();
                file.decode_settings(effects, inputs, |settings| settings)?
            } else {
                let file = codec.deserialize_from::<_, ProjectFile>(&mut reader)?;
                let effects = file.project.effects.clone();
                let inputs = file.project.inputs.clone();
                file.decode(effects, inputs, |fade| fade)?
            };
            project.key = key;
            project.reference = reference;
            project.bounces = bounces;
            if let Some(lanes) = device_automation {
                if lanes.len() != project.effects.len() {
                    return Err("Invalid device automation data".into());
                }
                for (effect, automation) in project.effects.iter_mut().zip(lanes) {
                    effect.automation = automation;
                }
            }
            project
        }
        V5_MAGIC => {
            let file = codec
                .deserialize_from::<_, ProjectFile<Vec<crate::effects::LegacyEffect>>>(
                    &mut reader,
                )?;
            let inputs = file.project.inputs.clone();
            let effects = file
                .project
                .effects
                .iter()
                .map(|effect| effect.clone().into())
                .collect();
            file.decode(effects, inputs, |fade| fade)?
        }
        V4_MAGIC => {
            let file = codec.deserialize_from::<_, ProjectFile<
                Vec<crate::effects::LegacyEffect>,
                Vec<InputRoute>,
                [f64; 4],
            >>(&mut reader)?;
            let effects = file
                .project
                .effects
                .iter()
                .map(|effect| effect.clone().into())
                .collect();
            let inputs = file.project.inputs.clone();
            file.decode(effects, inputs, linear)?
        }
        V3_MAGIC => {
            let file =
                codec.deserialize_from::<_, ProjectFile<Vec<crate::effects::LegacyEffect>, (), [f64; 4]>>(&mut reader)?;
            let effects = file
                .project
                .effects
                .iter()
                .map(|effect| effect.clone().into())
                .collect();
            file.decode(effects, Vec::new(), linear)?
        }
        V2_MAGIC => codec
            .deserialize_from::<_, ProjectFile<(), (), [f64; 4]>>(&mut reader)?
            .decode(Vec::new(), Vec::new(), linear)?,
        LEGACY_MAGIC => {
            let old: Project<LegacyClip, (), (), (), ()> = codec.deserialize_from(&mut reader)?;
            old.map_clips(Vec::new(), Vec::new(), Vec::new(), Vec::new(), Clip::from)
        }
        _ => return Err("Unrecognized Nouregen project version".into()),
    };
    if !project.validate() {
        return Err("Invalid project data".into());
    }
    for effect in &mut project.effects {
        crate::core_library::restore_saturation_curve(effect);
        crate::core_library::eq12::upgrade(effect);
    }
    Ok(project)
}

pub fn wav(path: &Path, tempo: f64) -> Result<Clip, AnyError> {
    let mut file = hound::WavReader::open(path)?;
    let spec = file.spec();
    if !(1..=2).contains(&spec.channels) {
        return Err("Choose a mono or stereo WAV".into());
    }
    let beats = f64::from(file.duration()) / f64::from(spec.sample_rate) * tempo / 60.0;
    if !(0.00001..=MAX_BEAT).contains(&beats) || file.len() > 32_000_000 {
        return Err("WAV is empty or exceeds the import length limit".into());
    }
    fn read_frames<T: hound::Sample>(
        samples: impl Iterator<Item = Result<T, hound::Error>>,
        channels: u16,
        convert: impl Fn(T) -> f32,
    ) -> Result<Vec<[f32; 2]>, hound::Error> {
        let mut samples = samples;
        let mut frames = Vec::new();
        while let Some(left) = samples.next() {
            let left = convert(left?);
            let right = if channels == 2 {
                convert(
                    samples
                        .next()
                        .ok_or(hound::Error::FormatError("Incomplete stereo frame"))??,
                )
            } else {
                left
            };
            frames.push([left, right]);
        }
        Ok(frames)
    }
    let frames = match spec.sample_format {
        hound::SampleFormat::Float => read_frames(file.samples::<f32>(), spec.channels, |x| {
            if x.is_finite() {
                x.clamp(-1.0, 1.0)
            } else {
                0.0
            }
        })?,
        hound::SampleFormat::Int => {
            let scale = 2.0_f32.powi(i32::from(spec.bits_per_sample) - 1);
            read_frames(file.samples::<i32>(), spec.channels, |x| x as f32 / scale)?
        }
    };
    Ok(Clip::new(
        path.file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into(),
        beats,
        Source::Audio {
            frames: Arc::new(frames),
            rate: spec.sample_rate,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_playback_and_device_automation_round_trip_with_older_project_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("automation.tandem");
        let mut project = Project::demo();
        let mut effect = crate::core_library::DEVICES[1].make(0);
        effect.automation.push(crate::effects::ControlAutomation {
            id: 2,
            points: vec![
                Breakpoint {
                    beat: 0.0,
                    value: 0.2,
                },
                Breakpoint {
                    beat: 8.0,
                    value: 0.8,
                },
            ],
        });
        project.effects = vec![effect];
        let audio = AudioClipSettings {
            gain: 0.5,
            speed: 1.5,
        };
        project.tracks[4].regions[0].clip.audio = audio;
        save(&project, &path).unwrap();
        let loaded = open(&path).unwrap();
        assert_eq!(loaded.tracks[4].regions[0].clip.audio, audio);
        assert_eq!(
            envelope(&loaded.effects[0].automation[0].points, 4.0),
            Some(0.5)
        );

        let mut bytes = V7_MAGIC.to_vec();
        let codec = bincode::DefaultOptions::new();
        codec.serialize_into(&mut bytes, &project.key).unwrap();
        codec
            .serialize_into(&mut bytes, &ProjectFile::encode(&project))
            .unwrap();
        std::fs::write(&path, bytes).unwrap();
        let legacy = open(&path).unwrap();
        assert!(legacy.effects[0].automation.is_empty());
        assert_eq!(
            legacy.tracks[4].regions[0].clip.audio,
            AudioClipSettings::default()
        );

        let mut bytes = V8_MAGIC.to_vec();
        codec.serialize_into(&mut bytes, &project.key).unwrap();
        codec
            .serialize_into(
                &mut bytes,
                [project.effects[0].automation.clone()].as_slice(),
            )
            .unwrap();
        codec
            .serialize_into(&mut bytes, &ProjectFile::encode(&project))
            .unwrap();
        std::fs::write(&path, bytes).unwrap();
        let legacy = open(&path).unwrap();
        assert_eq!(legacy.effects[0].automation[0].points.len(), 2);
        assert_eq!(
            legacy.tracks[4].regions[0].clip.audio,
            AudioClipSettings::default()
        );
    }

    #[test]
    fn project_key_round_trips_and_v6_remains_readable() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("project.tandem");
        let key = MusicalKey {
            root: 6,
            scale: Scale::Dorian,
        };
        let mut project = Project::demo();
        project.key = Some(key);
        save(&project, &path).unwrap();
        assert_eq!(open(&path).unwrap().key, Some(key));

        let mut legacy = V6_MAGIC.to_vec();
        let codec = bincode::DefaultOptions::new();
        codec
            .serialize_into(&mut legacy, &ProjectFile::encode(&project))
            .unwrap();
        std::fs::write(&path, legacy).unwrap();
        let loaded = open(&path).unwrap();
        assert_eq!(loaded.key, None);
        assert_eq!(loaded.name, project.name);
        assert_eq!(loaded.tracks.len(), project.tracks.len());
    }

    #[test]
    fn audio_input_device_and_channel_round_trip() {
        let mut project = Project::demo();
        let route = InputRoute {
            device: Some("Interface".into()),
            channels: crate::input::InputChannels::Mono(2),
        };
        project.set_input_route(4, route.clone());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Routing.tandem");
        save(&project, &path).unwrap();
        assert_eq!(open(&path).unwrap().input_route(4), route);
    }

    #[test]
    fn shaped_fades_round_trip_and_v4_fades_stay_linear() {
        let mut project = Project::demo();
        project.tracks[4].regions[0].clip.fade_in = 0.7;
        let file = ProjectFile::encode(&project);
        let v4 = ProjectFile {
            project: file.project.map_clips(
                project.locators.clone(),
                project.automation.clone(),
                project
                    .effects
                    .iter()
                    .cloned()
                    .map(crate::effects::LegacyEffect::from)
                    .collect::<Vec<_>>(),
                project.inputs.clone(),
                old_fade_clip,
            ),
            audio: file.audio,
        };
        let mut bytes = V4_MAGIC.to_vec();
        bincode::DefaultOptions::new()
            .serialize_into(&mut bytes, &v4)
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Fade.tandem");
        std::fs::write(&path, bytes).unwrap();
        let restored = open(&path).unwrap();
        assert_eq!(restored.tracks[4].regions[0].clip.fade_shape, [0.0; 2]);
        assert_eq!(restored.tracks[4].regions[0].clip.fade_in, 0.7);
        project.tracks[4].regions[0].clip.fade_shape = [1.5, -1.0];
        save(&project, &path).unwrap();
        assert_eq!(
            open(&path).unwrap().tracks[4].regions[0].clip.fade_shape,
            [1.5, -1.0]
        );
    }

    fn old_fade_clip(clip: StoredClip) -> StoredClip<[f64; 4]> {
        let [a, b, c, d, _, _] = clip.fade;
        StoredClip {
            name: clip.name,
            beats: clip.beats,
            offset: clip.offset,
            enabled: clip.enabled,
            source: clip.source,
            fade: [a, b, c, d],
        }
    }

    #[test]
    fn v2_projects_and_v3_plugin_controls_round_trip() {
        let mut project = Project::demo();
        let dir = tempfile::tempdir().unwrap();
        let file = ProjectFile::encode(&project);
        let v2 = ProjectFile {
            project: file.project.map_clips(
                project.locators.clone(),
                project.automation.clone(),
                (),
                (),
                old_fade_clip,
            ),
            audio: file.audio,
        };
        let mut old = V2_MAGIC.to_vec();
        bincode::DefaultOptions::new()
            .serialize_into(&mut old, &v2)
            .unwrap();
        let old_path = dir.path().join("Old.tandem");
        std::fs::write(&old_path, old).unwrap();
        assert_eq!(
            open(&old_path).unwrap().locators.len(),
            project.locators.len()
        );
        project.effects.push(Effect {
            automation: Vec::new(),
            render_state: None,
            target: 0,
            path: "Gain.vst3".into(),
            uid: "fixture".into(),
            name: "Gain".into(),
            enabled: true,
            xy: [Some(12), None],
            controls: vec![crate::effects::Control {
                id: 12,
                name: "Gain".into(),
                value: 0.25,
                initial: 0.5,
                steps: 0,
            }],
        });
        let path = dir.path().join("FX.tandem");
        save(&project, &path).unwrap();
        assert_eq!(open(&path).unwrap().effects[0].controls[0].value, 0.25);
        assert_eq!(open(&path).unwrap().effects[0].xy, [Some(12), None]);
        let file = ProjectFile::encode(&project);
        let v5 = ProjectFile {
            project: file.project.map_clips(
                project.locators.clone(),
                project.automation.clone(),
                project
                    .effects
                    .into_iter()
                    .map(crate::effects::LegacyEffect::from)
                    .collect::<Vec<_>>(),
                project.inputs,
                |clip| clip,
            ),
            audio: file.audio,
        };
        let mut old = V5_MAGIC.to_vec();
        bincode::DefaultOptions::new()
            .serialize_into(&mut old, &v5)
            .unwrap();
        let old_path = dir.path().join("V5.tandem");
        std::fs::write(&old_path, old).unwrap();
        let old = open(&old_path).unwrap();
        assert_eq!(old.effects[0].controls[0].value, 0.25);
        assert_eq!(old.effects[0].xy, [None, None]);
    }

    #[test]
    fn pre_overhaul_project_is_readable() {
        let project = Project::demo();
        let old = project.map_clips((), (), (), (), |clip| LegacyClip {
            name: clip.name,
            beats: clip.beats,
            source: clip.source,
        });
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Original.tandem");
        let mut contents = LEGACY_MAGIC.to_vec();
        bincode::DefaultOptions::new()
            .serialize_into(&mut contents, &old)
            .unwrap();
        std::fs::write(&path, contents).unwrap();
        let restored = open(&path).unwrap();
        assert_eq!(restored.tracks[4].regions[0].clip.offset, 0.0);
        assert_eq!(
            restored.tracks[0].slots[0].as_ref().unwrap().name,
            "Four on floor"
        );
        assert!(restored.locators.is_empty());
    }

    #[test]
    fn audio_asset_is_embedded_once_for_split_regions_and_session_copies() {
        let project = Project::demo();
        assert_eq!(ProjectFile::encode(&project).audio.len(), 1);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Shared Audio.tandem");
        save(&project, &path).unwrap();
        let restored = open(&path).unwrap();
        let clip = |i: usize| &restored.tracks[4].regions[i].clip;
        let Source::Audio { frames: a, .. } = &clip(0_usize).source else {
            panic!("Expected audio")
        };
        let Source::Audio { frames: b, .. } = &clip(1_usize).source else {
            panic!("Expected audio")
        };
        assert!(Arc::ptr_eq(a, b));
    }

    #[test]
    fn demo_round_trips_and_replaces_existing_project() {
        let path = tempfile::tempdir().unwrap();
        let path = path.path().join("Night Transit.tandem");
        let mut project = Project::demo();
        assert!(project.validate());
        save(&project, &path).unwrap();
        project.tempo = 123.5;
        save(&project, &path).unwrap();
        let restored = open(&path).unwrap();
        assert_eq!(restored.tempo, 123.5);
        assert_eq!(restored.end(), project.end());
        let Source::Audio { frames, rate } = &restored.tracks[4].regions[0].clip.source else {
            panic!("Audio missing")
        };
        assert_eq!(*rate, 24_000);
        assert!(frames.iter().any(|frame| frame[0] != 0.0));
    }

    #[test]
    fn changing_bpm_keeps_audio_duration_and_midi_beat_count() {
        let mut project = Project::demo();
        let original = project.tracks[4].regions[0].clip.beats;
        let midi = project.tracks[0].regions[0].clip.beats;
        project.set_tempo(56.0);
        assert!((project.tracks[4].regions[0].clip.beats - original * 0.5).abs() < 0.0001);
        assert_eq!(project.tracks[0].regions[0].clip.beats, midi);
        assert!(project.validate());
    }

    #[test]
    fn wav_import_duplicates_mono_and_calculates_beats() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Source.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 8_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&path, spec).unwrap();
        for _ in 0..4000 {
            writer.write_sample(16_384_i16).unwrap();
        }
        writer.finalize().unwrap();
        let clip = wav(&path, 120.0).unwrap();
        assert_eq!(clip.beats, 1.0);
        let Source::Audio { frames, .. } = clip.source else {
            panic!("Audio missing")
        };
        assert_eq!(frames[0], [0.5; 2]);
    }
}
