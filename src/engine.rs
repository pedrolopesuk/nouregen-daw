use crate::effects::{self, BLOCK, DeviceMeter, Graph};
use crate::input::MonitorFeed;
use crate::project::{AnyError, Clip, Instrument, MAX_BEAT, MAX_TRACKS, Project, Source, envelope};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use rtrb::{Consumer, Producer, RingBuffer};
use std::{
    f32::consts::TAU,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed},
    },
};

const OFF: i8 = -1;
const ARRANGEMENT: i8 = -2;
const NO_QUEUE: i8 = -3;
const MASTER_METERS: usize = MAX_TRACKS;
const TRACK_STEREO: usize = MASTER_METERS + 2;
const CHANNELS: usize = TRACK_STEREO + MAX_TRACKS * 2;
const EXPORT_RATE: u32 = 48_000;
pub(crate) const EXPORT_RATES: [u32; 5] = [44_100, 48_000, 88_200, 96_000, 192_000];

mod loudness;
mod master_meter;
mod offline;
#[cfg(test)]
mod offline_bench;
mod spectrum;
pub(crate) use loudness::{MasteringLevels, MixMeasurements, analysis_sections, measure_mix};
pub(crate) use offline::{BounceOptions, BounceScope, Bounced, Tail as BounceTail, bounce};
pub(crate) use offline::{
    ExportOptions, Mode as RenderMode, Preferences as RenderPreferences, Progress as RenderProgress,
};
pub(crate) use offline::{
    cache_directory as render_cache_directory, cache_size as render_cache_size,
    clear_cache as clear_render_cache, on_battery as render_on_battery, realtime_plugins,
    warm as warm_render_cache,
};
pub(crate) use offline::{consolidate_audio, consolidation_rate};
pub(crate) use spectrum::fft_bit_reversed;

#[derive(Clone, Copy)]
pub enum Command {
    Play,
    Stop,
    Seek(f64),
    HoldPlayhead,
    ReleasePlayhead(Option<f64>),
    PlayTo(f64, f64),
    LaunchQuantization(f64),
    PreviewNote(Instrument, u8, f32),
    Locate(f64),
    Launch(usize, usize),
    Scene(usize),
    StopTrack(usize),
    Arrangement,
    Reset,
    Record(bool),
}

#[derive(Default)]
struct OutputTransition {
    last: [f32; 2],
    from: [f32; 2],
    remaining: u32,
}

impl OutputTransition {
    fn begin(&mut self, samples: u32) {
        self.from = self.last;
        self.remaining = samples;
    }

    fn apply(&mut self, mut frame: [f32; 2], samples: u32) -> [f32; 2] {
        if self.remaining > 0 {
            let previous = self.remaining as f32 / samples as f32;
            for (sample, from) in frame.iter_mut().zip(self.from) {
                *sample = from * previous + *sample * (1.0 - previous);
            }
            self.remaining -= 1;
        }
        self.last = frame;
        frame
    }
}

pub struct Snapshot {
    project: Project,
    gains: [[f32; 2]; MAX_TRACKS],
    master: f32,
    overlapping: [bool; MAX_TRACKS],
    advance: f32,
}

impl Snapshot {
    fn new(mut project: Project) -> Self {
        crate::drum_samples::preload();
        crate::core_library::prepare_midi(&mut project);
        let mut gains = [[0.0; 2]; MAX_TRACKS];
        let mut overlapping = [false; MAX_TRACKS];
        let solo = project.tracks.iter().any(|track| track.solo);
        for (index, track) in project.tracks.iter_mut().enumerate() {
            track.regions.sort_by(|a, b| a.start.total_cmp(&b.start));
            if track
                .instrument
                .is_some_and(|instrument| !crate::drum_samples::mapping(instrument).is_empty())
            {
                for clip in track
                    .regions
                    .iter_mut()
                    .map(|r| &mut r.clip)
                    .chain(track.slots.iter_mut().flatten())
                {
                    if let Source::Midi(notes) = &mut clip.source {
                        notes.sort_by(|a, b| a.beat.total_cmp(&b.beat));
                    }
                }
            }
            overlapping[index] = track
                .regions
                .windows(2)
                .any(|r| r[0].start + r[0].clip.beats > r[1].start);
            if !track.mute && (!solo || track.solo) {
                let gain = db(track.gain);
                gains[index] = [
                    gain * (1.0 - track.pan.max(0.0)),
                    gain * (1.0 + track.pan.min(0.0)),
                ];
            }
        }
        Self {
            master: db(project.master),
            advance: crate::channel_strip::advance_reserve(&project),
            project,
            gains,
            overlapping,
        }
    }

    fn master_at(&self, beat: f64) -> f32 {
        envelope(
            self.project
                .lane(effects::MASTER, crate::project::Parameter::Gain),
            beat,
        )
        .map_or(self.master, db)
    }

    fn track_gain(&self, index: usize, beat: f64, arrangement: bool) -> [f32; 2] {
        let mut gain = self.gains[index];
        if gain != [0.0; 2]
            && arrangement
            && let Some(auto) = self.project.automation.get(index)
            && !(auto.gain.is_empty() && auto.pan.is_empty())
        {
            let track = &self.project.tracks[index];
            let level = db(envelope(&auto.gain, beat).unwrap_or(track.gain));
            let pan = envelope(&auto.pan, beat).unwrap_or(track.pan);
            gain = [level * (1.0 - pan.max(0.0)), level * (1.0 + pan.min(0.0))];
        }
        gain
    }
}

fn db(value: f32) -> f32 {
    if value == crate::project::SILENT_GAIN_DB {
        0.0
    } else {
        10.0_f32.powf(value / 20.0)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct MonitorOutput {
    pub(crate) gain: f32,
    pub(crate) mono: bool,
    pub(crate) reference: bool,
}

impl MonitorOutput {
    fn pack(self) -> u64 {
        u64::from(self.gain.to_bits())
            | (u64::from(self.mono) << 32)
            | (u64::from(self.reference) << 33)
    }

    fn unpack(bits: u64) -> Self {
        Self {
            gain: f32::from_bits(bits as u32),
            mono: bits & (1 << 32) != 0,
            reference: bits & (1 << 33) != 0,
        }
    }

    fn sample(self, program: [f32; 2], reference: [f32; 2]) -> [f32; 2] {
        let frame = if self.reference {
            reference
        } else if self.mono {
            [(program[0] + program[1]) * 0.5; 2]
        } else {
            program
        };
        frame.map(|sample| (sample * self.gain).clamp(-1.0, 1.0))
    }
}

pub struct Telemetry {
    monitor_output: AtomicU64,
    beat: AtomicU32,
    playing: AtomicBool,
    fault: AtomicBool,
    effect_fault: AtomicBool,
    master_clipped: AtomicBool,
    cpu_load: AtomicU32,
    pub(crate) master_meter: Arc<master_meter::MasterMeter>,
    peaks: [AtomicU32; CHANNELS],
    power: [AtomicU32; CHANNELS],
    slots: [AtomicU32; MAX_TRACKS],
}
impl Telemetry {
    fn new() -> Self {
        Self {
            monitor_output: AtomicU64::new(
                MonitorOutput {
                    gain: 1.0,
                    mono: false,
                    reference: false,
                }
                .pack(),
            ),
            beat: AtomicU32::new(0),
            playing: AtomicBool::new(false),
            fault: AtomicBool::new(false),
            effect_fault: AtomicBool::new(false),
            master_clipped: AtomicBool::new(false),
            cpu_load: AtomicU32::new(0),
            master_meter: Arc::default(),
            peaks: std::array::from_fn(|_| AtomicU32::new(0)),
            power: std::array::from_fn(|_| AtomicU32::new(0)),
            slots: std::array::from_fn(|_| AtomicU32::new(pack(ARRANGEMENT, NO_QUEUE))),
        }
    }

    pub(crate) fn set_monitor_output(&self, output: MonitorOutput) {
        self.monitor_output.store(output.pack(), Relaxed);
    }
    pub fn beat(&self) -> f64 {
        f64::from(f32::from_bits(self.beat.load(Relaxed)))
    }
    pub fn playing(&self) -> bool {
        self.playing.load(Relaxed)
    }
    pub(crate) fn cpu_load(&self) -> f32 {
        f32::from_bits(self.cpu_load.load(Relaxed))
    }
    pub fn failed(&self) -> bool {
        self.fault.load(Relaxed)
    }
    pub fn effect_fault(&self) -> bool {
        self.effect_fault.swap(false, Relaxed)
    }
    pub fn peak(&self, index: usize) -> f32 {
        f32::from_bits(self.peaks[index].load(Relaxed))
    }
    pub fn master_stereo(&self) -> [f32; 2] {
        [self.peak(MASTER_METERS), self.peak(MASTER_METERS + 1)]
    }
    pub(crate) fn track_stereo(&self, track: usize) -> [f32; 2] {
        let left = TRACK_STEREO + track * 2;
        [self.peak(left), self.peak(left + 1)]
    }

    pub(crate) fn stereo_rms(&self, track: usize) -> [f32; 2] {
        let first = if track == effects::MASTER {
            MASTER_METERS
        } else {
            TRACK_STEREO + track * 2
        };
        [first, first + 1].map(|i| f32::from_bits(self.power[i].load(Relaxed)).sqrt())
    }

    pub(crate) fn master_clipped(&self) -> bool {
        self.master_clipped.load(Relaxed)
    }

    pub(crate) fn reset_master_clip(&self) {
        self.master_clipped.store(false, Relaxed);
    }

    pub fn slot(&self, index: usize) -> (i8, i8) {
        let raw = self.slots[index].load(Relaxed);
        (raw as i8, (raw >> 8) as i8)
    }
}

fn pack(active: i8, queued: i8) -> u32 {
    u32::from(active as u8) | (u32::from(queued as u8) << 8)
}

#[derive(Clone, Copy)]
struct Launch {
    active: i8,
    queued: i8,
    started: f64,
    due: f64,
}
impl Default for Launch {
    fn default() -> Self {
        Self {
            active: ARRANGEMENT,
            queued: NO_QUEUE,
            started: 0.0,
            due: 0.0,
        }
    }
}

struct Transport {
    beat: f64,
    phase: f64,
    playing: bool,
    playhead_held: bool,
    launch_quantization: f64,
    recording: bool,
    locator: Option<(f64, f64)>,
    audition_end: Option<f64>,
    preview_note: Option<(Instrument, u8, f32, f32)>,
    slots: [Launch; MAX_TRACKS],
}
impl Default for Transport {
    fn default() -> Self {
        Self {
            beat: 0.0,
            phase: 0.0,
            playing: false,
            playhead_held: false,
            launch_quantization: 4.0,
            recording: false,
            locator: None,
            audition_end: None,
            preview_note: None,
            slots: [Launch::default(); MAX_TRACKS],
        }
    }
}

impl Transport {
    fn add_preview(&mut self, output: &mut [f32; 2], rate: f64) {
        if let Some((instrument, pitch, velocity, elapsed)) = &mut self.preview_note {
            const LENGTH: f32 = 0.25;
            let t = *elapsed;
            let envelope = (t / 0.006).min(1.0) * ((LENGTH - t) / 0.05).clamp(0.0, 1.0);
            let mapping = crate::drum_samples::mapping(*instrument);
            let samples = if mapping.is_empty() {
                [voice(*instrument, *pitch, t); 2]
            } else {
                mapping
                    .iter()
                    .find(|&&(note, _)| note == *pitch)
                    .map_or([0.0; 2], |&(_, sample)| {
                        crate::drum_samples::hit(sample, f64::from(t))
                    })
            };
            for (output, sample) in output.iter_mut().zip(samples) {
                *output += sample * envelope * *velocity * 0.24;
            }
            *elapsed += 1.0 / rate as f32;
            if *elapsed >= LENGTH {
                self.preview_note = None;
            }
        }
    }

    fn command(&mut self, command: Command, project: &Project) {
        match command {
            Command::PreviewNote(instrument, pitch, velocity) => {
                self.preview_note = Some((instrument, pitch, velocity, 0.0));
            }
            Command::Play => {
                self.audition_end = None;
                self.playing = true;
            }
            Command::PlayTo(start, end) => {
                self.command(Command::Seek(start), project);
                self.audition_end = Some(end);
                self.playing = true;
            }
            Command::HoldPlayhead => self.playhead_held = !self.recording,
            Command::ReleasePlayhead(beat) => {
                self.playhead_held = false;
                if let Some(beat) = beat.filter(|_| !self.recording) {
                    self.beat = beat.clamp(0.0, MAX_BEAT - 0.001);
                    if !self.playing {
                        self.phase = self.beat;
                    }
                    self.locator = None;
                    self.audition_end = None;
                }
            }
            Command::Record(recording) => {
                self.recording = recording;
                if recording {
                    self.playhead_held = false;
                    self.playing = true;
                }
            }
            Command::Stop => {
                self.playing = false;
                self.recording = false;
                self.audition_end = None;
                self.locator = None;
                self.slots = [Launch::default(); MAX_TRACKS];
            }
            Command::Seek(beat) => {
                self.beat = beat.clamp(0.0, MAX_BEAT - 0.001);
                self.phase = self.beat;
                self.audition_end = None;
                self.locator = None;
                self.slots = [Launch::default(); MAX_TRACKS];
            }
            Command::Locate(beat) => {
                if self.playing {
                    self.locator = Some((beat, self.launch_boundary()));
                } else {
                    self.command(Command::Seek(beat), project);
                }
            }
            Command::Reset => {
                *self = Self {
                    launch_quantization: self.launch_quantization,
                    ..Self::default()
                };
            }
            Command::LaunchQuantization(beats) if beats.is_finite() && beats >= 0.0 => {
                self.launch_quantization = beats
            }
            Command::LaunchQuantization(_) => {}
            Command::Launch(track, slot) => {
                if project
                    .tracks
                    .get(track)
                    .and_then(|t| t.slots.get(slot))
                    .is_some_and(Option::is_some)
                {
                    self.queue(track, slot as i8);
                    self.playing = true;
                }
            }
            Command::Scene(slot) => {
                if slot < project.scenes.len() && !project.tracks.is_empty() {
                    for (index, track) in project.tracks.iter().enumerate() {
                        self.queue(
                            index,
                            if track.slots[slot].is_some() {
                                slot as i8
                            } else {
                                OFF
                            },
                        );
                    }
                    self.playing = true;
                }
            }
            Command::StopTrack(track) if track < MAX_TRACKS => self.queue(track, OFF),
            Command::Arrangement => self.slots = [Launch::default(); MAX_TRACKS],
            Command::StopTrack(_) => {}
        }
    }

    fn queue(&mut self, track: usize, slot: i8) {
        let due = self.launch_boundary();
        let launch = &mut self.slots[track];
        launch.queued = slot;
        launch.due = due;
    }

    fn launch_boundary(&self) -> f64 {
        let step = self.launch_quantization;
        if self.playing && step > 0.0 {
            (self.phase / step).ceil() * step
        } else {
            self.phase
        }
    }

    fn sample(
        &mut self,
        snapshot: &Snapshot,
        rate: f64,
        levels: &mut MeterSamples,
        live: bool,
    ) -> [f32; 2] {
        let master = snapshot.master_at(self.beat);
        let mut sample = self.mix_frame(snapshot, rate, levels, live, None, None);
        self.add_preview(&mut sample, rate);
        finish_frame(sample, master, levels)
    }

    fn mix_frame(
        &mut self,
        snapshot: &Snapshot,
        rate: f64,
        levels: &mut MeterSamples,
        live: bool,
        mut taps: Option<(&[bool; MAX_TRACKS + 1], &mut [Tap; MAX_TRACKS])>,
        input: Option<(usize, [f32; 2])>,
    ) -> [f32; 2] {
        let advancing = self.playing && !self.playhead_held;
        if !advancing && taps.is_none() && input.is_none() {
            return [0.0; 2];
        }
        let project = &snapshot.project;
        if !self.playhead_held
            && let Some((beat, when)) = self.locator
            && self.phase + 0.000000001 >= when
        {
            self.beat = beat.min(MAX_BEAT - 0.001);
            self.locator = None;
        }
        let mut mix = [0.0; 2];
        for (index, track) in project.tracks.iter().enumerate() {
            let launch = &mut self.slots[index];
            if !self.playhead_held
                && launch.queued != NO_QUEUE
                && self.phase + 0.000000001 >= launch.due
            {
                launch.active = launch.queued;
                launch.queued = NO_QUEUE;
                launch.started = self.phase;
            }
            let gain = snapshot.track_gain(index, self.beat, launch.active == ARRANGEMENT);
            if gain == [0.0; 2] {
                continue;
            }
            let clip_at = match launch.active {
                ARRANGEMENT => {
                    let boundary = track
                        .regions
                        .partition_point(|region| region.start <= self.beat);
                    let at = |region: &'_ crate::project::Region| self.beat - region.start;
                    let region = if snapshot.overlapping[index] {
                        track.regions[..boundary]
                            .iter()
                            .rev()
                            .find(|r| at(r) < r.clip.beats)
                    } else {
                        track.regions[..boundary]
                            .last()
                            .filter(|r| at(r) < r.clip.beats)
                    };
                    region.map(|r| (&r.clip, at(r)))
                }
                OFF => None,
                slot => track
                    .slots
                    .get(slot as usize)
                    .and_then(Option::as_ref)
                    .map(|clip| (clip, (self.phase - launch.started).rem_euclid(clip.beats))),
            };
            let mut dry = if advancing
                && let Some((clip, offset)) = clip_at
                && clip.enabled
            {
                render_clip(clip, track.instrument, offset, project.tempo)
            } else {
                [0.0; 2]
            };
            if let Some((track, [l, r])) = input
                && track == index
            {
                dry[0] += l;
                dry[1] += r;
            }
            if let Some((active, ref mut frame)) = taps
                && active[index]
            {
                frame[index] = Tap { dry, gain };
            } else {
                let pair = [dry[0] * gain[0], dry[1] * gain[1]];
                record_track_levels(levels, index, pair);
                mix[0] += pair[0];
                mix[1] += pair[1];
            }
        }
        if !advancing {
            return mix;
        }
        if live && project.click {
            let beat = self.phase.fract() * 60.0 / project.tempo;
            if beat < 0.043 {
                let freq = if self.phase.floor() % 4.0 == 0.0 {
                    1370.0
                } else {
                    950.0
                };
                let click =
                    (beat as f32 * freq * TAU).sin() * (1.0 - beat as f32 / 0.043).powi(3) * 0.21;
                mix[0] += click;
                mix[1] += click;
            }
        }
        let delta = project.tempo / (rate * 60.0);
        self.phase += delta;
        let previous = self.beat;
        self.beat += delta;
        if let Some(end) = self.audition_end
            && self.beat + 0.000000001 >= end
        {
            self.beat = end;
            self.command(Command::Stop, project);
        } else if live
            && self.audition_end.is_none()
            && project.loop_on
            && !self.recording
            && previous < project.loop_end
            && self.beat >= project.loop_end
        {
            self.beat = project.loop_start
                + (self.beat - project.loop_start) % (project.loop_end - project.loop_start);
        } else if self.beat >= MAX_BEAT {
            self.beat = 0.0;
            self.command(Command::Stop, project);
        }
        mix
    }
}

#[derive(Clone, Copy, Default)]
struct Tap {
    dry: [f32; 2],
    gain: [f32; 2],
}

struct MeterSamples {
    peaks: [f32; CHANNELS],
    power: [f64; CHANNELS],
    clipped: [u32; 2],
    invalid_master_samples: u32,
    track_cross_power: [f64; MAX_TRACKS],
    track_overloads: [u32; MAX_TRACKS],
}

impl Default for MeterSamples {
    fn default() -> Self {
        Self {
            peaks: [0.0; CHANNELS],
            power: [0.0; CHANNELS],
            clipped: [0; 2],
            invalid_master_samples: 0,
            track_cross_power: [0.0; MAX_TRACKS],
            track_overloads: [0; MAX_TRACKS],
        }
    }
}

impl MeterSamples {
    fn record(&mut self, index: usize, sample: f32) {
        if sample.is_finite() {
            self.peaks[index] = self.peaks[index].max(sample.abs());
            let sample = f64::from(sample);
            self.power[index] += sample * sample;
        }
    }

    fn publish(self, meter: &Telemetry, frames: f32, rate: f32) {
        let elapsed = frames / rate;
        let peak_decay = (-12.0 * elapsed).exp();
        let rms_decay = (-elapsed / 0.300).exp();
        for (i, peak) in self.peaks.into_iter().enumerate() {
            let level = peak.max(meter.peak(i) * peak_decay);
            meter.peaks[i].store(level.to_bits(), Relaxed);
        }
        for i in MASTER_METERS..CHANNELS {
            let mean = (self.power[i] / f64::from(frames.max(1.0))) as f32;
            let old = f32::from_bits(meter.power[i].load(Relaxed));
            let power = old * rms_decay + mean * (1.0 - rms_decay);
            meter.power[i].store(power.to_bits(), Relaxed);
        }
    }
}

fn record_track_levels(levels: &mut MeterSamples, track: usize, [left, right]: [f32; 2]) {
    let stereo = TRACK_STEREO + track * 2;
    levels.peaks[track] = levels.peaks[track].max(left.abs().max(right.abs()));
    levels.record(stereo, left);
    levels.record(stereo + 1, right);
    levels.track_overloads[track] += u32::from(left.abs() > 1.0) + u32::from(right.abs() > 1.0);
    if left.is_finite() && right.is_finite() {
        levels.track_cross_power[track] += f64::from(left) * f64::from(right);
    }
}

fn finish_frame(mut mix: [f32; 2], master: f32, levels: &mut MeterSamples) -> [f32; 2] {
    for (channel, sample) in mix.iter_mut().enumerate() {
        *sample *= master;
        levels.record(MASTER_METERS + channel, *sample);
        levels.clipped[channel] += u32::from(sample.abs() > 1.0);
        levels.invalid_master_samples += u32::from(!sample.is_finite());
        *sample = sample.clamp(-1.0, 1.0);
    }
    mix
}

fn render_block(
    transport: &mut Transport,
    snapshot: &Snapshot,
    graph: &mut Graph,
    rate: f64,
    levels: &mut MeterSamples,
    live: bool,
    output: &mut [[f32; 2]],
    mut monitor: Option<&mut MonitorFeed>,
    mut reference: Option<&mut [[f32; 2]]>,
) -> bool {
    let ordinary = graph.active(&snapshot.project);
    let matrix_enabled = graph.matrix.is_some();
    let mut active = ordinary;
    if matrix_enabled || graph.timing.is_some() {
        active[..snapshot.project.tracks.len()].fill(true);
    }
    let playing = transport.playing && !transport.playhead_held;
    let beat = transport.beat;
    if graph.timing.is_some() {
        let plan = graph.timing_plan(&snapshot.project, beat, snapshot.advance);
        if let Some(timing) = &mut graph.timing {
            timing.prepare(
                &snapshot.project,
                plan,
                beat,
                monitor.as_ref().map(|feed| feed.track),
            );
        }
    }
    if monitor.is_none() && !active.iter().any(|&x| x) {
        for (index, frame) in output.iter_mut().enumerate() {
            if let Some(dry) = reference.as_deref_mut() {
                dry[index] = reference_at(transport, &snapshot.project);
            }
            *frame = transport.sample(snapshot, rate, levels, live);
        }
        return true;
    }
    let mut taps = [[Tap::default(); MAX_TRACKS]; BLOCK];
    let mut master_gains = [0.0; BLOCK];
    for (index, ((raw, taps), master)) in output
        .iter_mut()
        .zip(&mut taps)
        .zip(&mut master_gains)
        .enumerate()
    {
        if let Some(dry) = reference.as_deref_mut() {
            dry[index] = reference_at(transport, &snapshot.project);
        }
        *master = snapshot.master_at(transport.beat);
        let input = monitor.as_mut().map(|feed| (feed.track, feed.next(rate)));
        *raw = transport.mix_frame(snapshot, rate, levels, live, Some((&active, taps)), input);
    }
    let ok = process_prepared(
        snapshot,
        graph,
        levels,
        output,
        &taps,
        &mut master_gains,
        &active,
        &ordinary,
        playing,
        beat,
    );
    for (frame, gain) in output.iter_mut().zip(master_gains) {
        transport.add_preview(frame, rate);
        *frame = finish_frame(*frame, gain, levels);
    }
    ok
}

fn process_prepared(
    snapshot: &Snapshot,
    graph: &mut Graph,
    levels: &mut MeterSamples,
    output: &mut [[f32; 2]],
    taps: &[[Tap; MAX_TRACKS]],
    master_gains: &mut [f32],
    active: &[bool; MAX_TRACKS + 1],
    ordinary: &[bool; MAX_TRACKS + 1],
    playing: bool,
    beat: f64,
) -> bool {
    if let Some(timing) = &mut graph.timing {
        timing.delay_direct(output, master_gains);
    }
    let mut wet = [[0.0; 2]; BLOCK];
    let mut ok = true;
    for track in 0..snapshot.project.tracks.len() {
        if !active[track] {
            continue;
        }
        let count = output.len();
        for (frame, wet) in wet[..count].iter_mut().enumerate() {
            *wet = taps[frame][track].dry;
        }
        if let Some(timing) = &mut graph.timing {
            timing.process_input(track, &mut wet[..count]);
        }
        if ordinary[track] {
            ok &= graph.run(&snapshot.project, track, &mut wet[..count], playing, beat);
        }
        for (frame, sample) in wet[..count].iter_mut().enumerate() {
            let gain = taps[frame][track].gain;
            sample[0] *= gain[0];
            sample[1] *= gain[1];
        }
        if let Some(timing) = &mut graph.timing {
            timing.delay_track(track, &mut wet[..count]);
        }
        if let Some(matrix) = &mut graph.matrix {
            matrix.channel(track)[..count].copy_from_slice(&wet[..count]);
        } else {
            for (mix, &pair) in output.iter_mut().zip(&wet[..count]) {
                record_track_levels(levels, track, pair);
                mix[0] += pair[0];
                mix[1] += pair[1];
            }
        }
    }
    if let Some(matrix) = &mut graph.matrix {
        matrix.run(&snapshot.project, beat, output, master_gains);
        for track in 0..snapshot.project.tracks.len() {
            for (mix, pair) in output.iter_mut().zip(matrix.channel(track)) {
                record_track_levels(levels, track, *pair);
                mix[0] += pair[0];
                mix[1] += pair[1];
            }
        }
    }
    if ordinary[effects::MASTER] {
        ok &= graph.run(&snapshot.project, effects::MASTER, output, playing, beat);
    }
    if let Some(timing) = &mut graph.timing {
        timing.finish(output, master_gains);
    }
    ok
}

fn reference_at(transport: &Transport, project: &Project) -> [f32; 2] {
    if !transport.playing || transport.playhead_held {
        return [0.0; 2];
    }
    let beat = transport
        .locator
        .filter(|&(_, when)| transport.phase + 1e-9 >= when)
        .map_or(transport.beat, |(beat, _)| beat.min(MAX_BEAT - 0.001));
    let lane = &project.reference;
    let Some(reference) = lane
        .clips
        .iter()
        .rev()
        .find(|clip| beat >= clip.start && beat < clip.end(project.tempo))
    else {
        return [0.0; 2];
    };
    let position = (beat - reference.start) * (60.0 / project.tempo) * f64::from(reference.rate);
    let index = position.floor() as usize;
    if index >= reference.length {
        return [0.0; 2];
    }
    let Some(&a) = reference.frames.get(reference.offset + index) else {
        return [0.0; 2];
    };
    let b = if index + 1 < reference.length {
        reference
            .frames
            .get(reference.offset + index + 1)
            .copied()
            .unwrap_or(a)
    } else {
        a
    };
    let fraction = position.fract() as f32;
    let [left, right] =
        std::array::from_fn(|channel| a[channel] + (b[channel] - a[channel]) * fraction);
    let frame = match lane.channel {
        crate::project::ReferenceChannel::Left => [left; 2],
        crate::project::ReferenceChannel::Right => [right; 2],
        crate::project::ReferenceChannel::Center if lane.mono => [(left + right) * 0.5; 2],
        crate::project::ReferenceChannel::Center => [left, right],
    };
    frame.map(|sample| sample * db(lane.gain))
}

pub(crate) fn render_clip(
    clip: &Clip,
    instrument: Option<Instrument>,
    beat: f64,
    tempo: f64,
) -> [f32; 2] {
    let seconds_per_beat = 60.0 / tempo;
    match &clip.source {
        Source::Audio { frames, rate } => {
            let position =
                (clip.offset + beat * seconds_per_beat * clip.audio.speed) * f64::from(*rate);
            let index = position as usize;
            let Some(&a) = frames.get(index) else {
                return [0.0; 2];
            };
            let b = frames.get(index + 1).copied().unwrap_or([0.0; 2]);
            let t = position.fract() as f32;
            let gain = clip.fade_gain(beat * seconds_per_beat, clip.beats * seconds_per_beat)
                * clip.audio.gain;
            [
                (a[0] + (b[0] - a[0]) * t) * gain,
                (a[1] + (b[1] - a[1]) * t) * gain,
            ]
        }
        Source::Midi(notes) => {
            let Some(instrument) = instrument else {
                return [0.0; 2];
            };
            let map = crate::drum_samples::mapping(instrument);
            let clip_attack = if clip.offset > 1e-8 {
                (beat * seconds_per_beat / 0.003).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let clip_release = ((clip.beats - beat) * seconds_per_beat / 0.006).clamp(0.0, 1.0);
            let boundary = (clip_attack * clip_release) as f32;
            if !map.is_empty() {
                let mut signal = [0.0; 2];
                let cursor = beat + clip.offset;
                let earliest = cursor - 2.5 / seconds_per_beat;
                let from = notes.partition_point(|note| note.beat < earliest);
                for note in notes[from..].iter().take_while(|note| note.beat <= cursor) {
                    let seconds = (cursor - note.beat) * seconds_per_beat;
                    if (0.0..2.5).contains(&seconds)
                        && let Some(&(_, sample)) =
                            map.iter().find(|&&(pitch, _)| pitch == note.pitch)
                    {
                        for (output, input) in signal
                            .iter_mut()
                            .zip(crate::drum_samples::hit(sample, seconds))
                        {
                            *output += input * note.velocity * boundary;
                        }
                    }
                }
                return signal;
            }
            synth_notes(
                instrument,
                notes,
                beat + clip.offset,
                seconds_per_beat,
                boundary,
            )
        }
    }
}

fn synth_notes(
    instrument: Instrument,
    notes: &[crate::project::Note],
    cursor: f64,
    seconds_per_beat: f64,
    boundary: f32,
) -> [f32; 2] {
    let mut signal = 0.0;
    for note in notes {
        let local = cursor - note.beat;
        if local >= 0.0 && local < note.length {
            let t = (local * seconds_per_beat) as f32;
            let remaining = ((note.length - local) * seconds_per_beat) as f32;
            let envelope = (t / 0.006).min(1.0) * (remaining / 0.018).min(1.0);
            signal += voice(instrument, note.pitch, t) * envelope * note.velocity;
        }
    }
    [signal * boundary; 2]
}

fn voice(instrument: Instrument, pitch: u8, t: f32) -> f32 {
    if instrument == Instrument::Drums && (36..=46).contains(&pitch) {
        if pitch <= 37 {
            let sweep = 51.0 * t + 2.8 * (1.0 - (-t * 47.0).exp());
            return (sweep * TAU).sin() * (-t * 13.0).exp() * 0.95;
        }
        let index = (t * 48_000.0) as u32;
        let hash = |x: u32| {
            let x = (x ^ (x >> 16)).wrapping_mul(0x45d9f3b);
            ((x ^ (x >> 13)).wrapping_mul(0x45d9f3b) as f32 / u32::MAX as f32) * 2.0 - 1.0
        };
        let noise = hash(index) - hash(index.wrapping_sub(1)) * 0.65;
        return if pitch <= 40 {
            (noise * 0.38 + (t * 177.0 * TAU).sin() * 0.36) * (-t * 21.0).exp()
        } else {
            noise * (-t * 44.0).exp() * 0.27
        };
    }
    let freq = 440.0 * 2.0_f32.powf((f32::from(pitch) - 69.0) / 12.0);
    let phase = freq * t * TAU;
    let fundamental = phase.sin();
    match instrument {
        Instrument::Bass => {
            (fundamental + (2.0 * phase).sin() * 0.29 + (3.0 * phase).sin() * 0.12)
                * (0.62 + 0.38 * (-t * 5.0).exp())
                * 0.65
        }
        Instrument::Chords => {
            (fundamental + (phase * 2.003).sin() * 0.31 + (phase * 4.01).sin() * 0.13)
                * (-t * 1.2).exp()
                * 0.25
        }
        Instrument::AnalogPulse => {
            let mut signal = fundamental;
            let brightness = (-t * 11.0).exp();
            for harmonic in [3.0, 5.0, 7.0, 9.0] {
                if freq * harmonic < 8_000.0 {
                    signal += (phase * harmonic).sin() * brightness / harmonic;
                }
            }
            signal * (0.33 + 0.14 * (-t * 6.0).exp())
        }
        Instrument::FmPluck => {
            let index = (0.7 + 2.5 * (-t * 19.0).exp()) * (1.0 - (freq / 4_000.0).min(1.0));
            (phase + (phase * 2.01).sin() * index).sin() * (-t * 6.0).exp() * 0.41
        }
        Instrument::DubOrgan => {
            let mut signal = fundamental;
            for (harmonic, gain) in [(2.0, 0.43), (3.0, 0.18), (4.0, 0.11)] {
                if freq * harmonic < 8_000.0 {
                    signal += (phase * harmonic).sin() * gain;
                }
            }
            signal * (0.20 + 0.08 * (-t * 12.0).exp())
        }
        _ => {
            (fundamental + (phase * 2.01).sin() * 0.45 * (-t * 9.0).exp()) * (-t * 3.6).exp() * 0.54
        }
    }
}

type Retired = (Box<Snapshot>, Option<Box<Graph>>);
type EffectKey = (usize, PathBuf, String);

fn effect_keys(project: &Project) -> Vec<EffectKey> {
    project
        .effects
        .iter()
        .map(|e| {
            let (target, path, uid) = e.key();
            (target, path.to_owned(), uid.to_owned())
        })
        .collect()
}

enum Message {
    Update(Box<Snapshot>, Option<Box<Graph>>),
    Control(Command),
    Monitor(Option<Box<MonitorFeed>>),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct OutputSettings {
    pub device: Option<String>,
    pub rate: Option<u32>,
    pub buffer: Option<u32>,
}

pub struct Engine {
    _stream: cpal::Stream,
    tx: Producer<Message>,
    retired: Consumer<Retired>,
    effect_keys: Vec<EffectKey>,
    pub(crate) plugins: Vec<Option<crate::effects::PluginHandle>>,
    pub(crate) plugin_editors: Vec<bool>,
    pub(crate) device_meters: Vec<Option<Arc<effects::DeviceMeter>>>,
    pub(crate) matrix_meters: Vec<Option<Arc<crate::matrix::Meter>>>,
    pub(crate) plugin_revision: u64,
    pub effect_error: Option<String>,
    pub meter: Arc<Telemetry>,
    pub device: String,
    pub rate: u32,
    pub buffer: cpal::BufferSize,
    pub channels: u16,
}

impl Engine {
    pub fn new(project: &Project) -> Result<Self, AnyError> {
        Self::with_output(project, &OutputSettings::default())
    }

    pub(crate) fn output_devices() -> Vec<String> {
        let mut names: Vec<_> = cpal::default_host()
            .output_devices()
            .ok()
            .into_iter()
            .flatten()
            .filter_map(|device| device.name().ok())
            .collect();
        names.sort();
        names.dedup();
        names
    }

    pub(crate) fn with_output(
        project: &Project,
        requested: &OutputSettings,
    ) -> Result<Self, AnyError> {
        let host = cpal::default_host();
        let device = if let Some(requested) = requested.device.as_deref() {
            host.output_devices()?
                .find(|device| device.name().is_ok_and(|name| name == requested))
                .ok_or_else(|| format!("Output device unavailable: {requested}"))?
        } else {
            host.default_output_device()
                .ok_or("No default output device")?
        };
        let name = device.name()?;
        let default = device.default_output_config()?;
        let supported = if let Some(rate) = requested
            .rate
            .filter(|rate| *rate != default.sample_rate().0)
        {
            device
                .supported_output_configs()?
                .filter(|range| {
                    range.channels() == default.channels()
                        && (range.min_sample_rate().0..=range.max_sample_rate().0).contains(&rate)
                        && matches!(
                            range.sample_format(),
                            cpal::SampleFormat::F32
                                | cpal::SampleFormat::F64
                                | cpal::SampleFormat::I16
                                | cpal::SampleFormat::U16
                        )
                })
                .max_by_key(|range| range.sample_format() == default.sample_format())
                .map(|range| range.with_sample_rate(cpal::SampleRate(rate)))
                .ok_or_else(|| {
                    format!(
                        "{name} doesn't support {rate} Hz at {} output channels",
                        default.channels()
                    )
                })?
        } else {
            default
        };
        let mut config = supported.config();
        if let Some(frames) = requested.buffer {
            if let cpal::SupportedBufferSize::Range { min, max } = *supported.buffer_size()
                && !(min..=max).contains(&frames)
            {
                return Err(format!("{name} supports buffers from {min} to {max} frames").into());
            }
            config.buffer_size = cpal::BufferSize::Fixed(frames);
        }
        let rate = config.sample_rate.0;
        let mut snapshot = Box::new(Snapshot::new(project.clone()));
        let mut graph = Box::new(Graph::new(project, rate));
        let effect_error = graph.failures.first().cloned();
        let plugins = graph.plugins();
        let plugin_editors = graph.plugin_editors();
        let device_meters = graph.device_meters();
        let matrix_meters = graph.matrix_meters();
        let effect_keys = effect_keys(project);
        let (tx, mut rx) = RingBuffer::new(64);
        let (mut recycle, retired) = RingBuffer::new(64);
        let meter = Arc::new(Telemetry::new());
        let output_meter = Arc::clone(&meter);
        let mut master_feed = master_meter::start(rate, Arc::clone(&meter.master_meter));
        let mut cpu_load = 0.0_f32;
        let mut transport = Transport::default();
        let transition_samples = (rate / 250).max(1);
        let mut output_transition = OutputTransition::default();
        let mut previous_monitor_output = output_meter.monitor_output.load(Relaxed);
        let mut monitor: Option<Box<MonitorFeed>> = None;
        let mut held = None;
        let channels = usize::from(config.channels);
        let mut callback = move |sample_count: usize, output: &mut dyn FnMut(usize, f32)| {
            let started = std::time::Instant::now();
            // Return old graphs so the audio callback never frees project allocations.
            loop {
                if let Some(previous) = held.take()
                    && let Err(rtrb::PushError::Full(previous)) = recycle.push(previous)
                {
                    held = Some(previous);
                    break;
                }
                match rx.pop() {
                    Ok(Message::Update(new, prepared)) => {
                        let old = std::mem::replace(&mut snapshot, new);
                        let old_graph = prepared.map(|g| std::mem::replace(&mut graph, g));
                        held = Some((old, old_graph));
                    }
                    Ok(Message::Control(command)) => {
                        if matches!(
                            command,
                            Command::HoldPlayhead
                                | Command::ReleasePlayhead(_)
                                | Command::Seek(_)
                                | Command::PlayTo(..)
                        ) {
                            output_transition.begin(transition_samples);
                            if let Some(matrix) = &mut graph.matrix {
                                matrix.reset();
                            }
                            if let Some(timing) = &mut graph.timing {
                                timing.reset();
                            }
                        }
                        transport.command(command, &snapshot.project);
                    }
                    Ok(Message::Monitor(next)) => monitor = next,
                    Err(_) => break,
                }
            }
            let mut levels = MeterSamples::default();
            let mut frames = [[0.0; 2]; BLOCK];
            let mut reference = [[0.0; 2]; BLOCK];
            let monitor_bits = output_meter.monitor_output.load(Relaxed);
            if monitor_bits != previous_monitor_output {
                output_transition.begin(transition_samples);
                previous_monitor_output = monitor_bits;
            }
            let monitor_output = MonitorOutput::unpack(monitor_bits);
            for start in (0..sample_count).step_by(BLOCK * channels) {
                let count = (sample_count - start).div_ceil(channels).min(BLOCK);
                let previous_clips: u32 = levels.clipped.iter().sum();
                let measuring = transport.playing || monitor.is_some();
                if !render_block(
                    &mut transport,
                    &snapshot,
                    &mut graph,
                    f64::from(rate),
                    &mut levels,
                    true,
                    &mut frames[..count],
                    monitor.as_deref_mut(),
                    monitor_output.reference.then_some(&mut reference[..count]),
                ) {
                    output_meter.effect_fault.store(true, Relaxed);
                }
                if measuring && let Some(feed) = &mut master_feed {
                    let clipped = levels.clipped.iter().sum::<u32>() - previous_clips;
                    feed.push(&frames[..count], u64::from(clipped));
                }
                for (i, &frame) in frames[..count].iter().enumerate() {
                    let audible = monitor_output.sample(frame, reference[i]);
                    let [l, r] = output_transition.apply(audible, transition_samples);
                    let offset = start + i * channels;
                    if channels == 1 {
                        output(offset, (l + r) * 0.5);
                    } else {
                        for channel in 0..channels.min(sample_count - offset) {
                            output(
                                offset + channel,
                                match channel {
                                    0 => l,
                                    1 => r,
                                    _ => 0.0,
                                },
                            );
                        }
                    }
                }
            }
            output_meter
                .beat
                .store((transport.beat as f32).to_bits(), Relaxed);
            output_meter.playing.store(transport.playing, Relaxed);
            if levels.peaks[MASTER_METERS] > 1.0 || levels.peaks[MASTER_METERS + 1] > 1.0 {
                output_meter.master_clipped.store(true, Relaxed);
            }
            levels.publish(
                &output_meter,
                sample_count.div_ceil(channels) as f32,
                rate as f32,
            );
            for (i, slot) in transport.slots.iter().enumerate() {
                output_meter.slots[i].store(pack(slot.active, slot.queued), Relaxed);
            }
            let budget = sample_count.div_ceil(channels) as f32 / rate as f32;
            if budget > 0.0 {
                let used = started.elapsed().as_secs_f32() / budget;
                let weight = (budget * 7.0).min(1.0);
                cpu_load += (used - cpu_load) * weight;
                output_meter.cpu_load.store(cpu_load.to_bits(), Relaxed);
            }
        };
        let fault = Arc::clone(&meter);
        let on_error = move |_| fault.fault.store(true, Relaxed);
        macro_rules! output_stream {
            ($type:ty) => {
                device.build_output_stream(
                    &config,
                    move |data: &mut [$type], _| {
                        callback(data.len(), &mut |i, value| {
                            data[i] = cpal::Sample::from_sample(value);
                        });
                    },
                    on_error,
                    None,
                )?
            };
        }
        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => output_stream!(f32),
            cpal::SampleFormat::F64 => output_stream!(f64),
            cpal::SampleFormat::I16 => output_stream!(i16),
            cpal::SampleFormat::U16 => output_stream!(u16),
            cpal::SampleFormat::I32 => output_stream!(i32),
            cpal::SampleFormat::U32 => output_stream!(u32),
            _ => return Err("Unsupported output sample format".into()),
        };
        stream.play()?;
        Ok(Self {
            _stream: stream,
            tx,
            retired,
            effect_keys,
            plugins,
            plugin_editors,
            device_meters,
            matrix_meters,
            plugin_revision: 0,
            effect_error,
            meter,
            device: name,
            rate,
            buffer: config.buffer_size,
            channels: config.channels,
        })
    }

    pub fn update(&mut self, project: &Project) -> bool {
        self.collect();
        if self.tx.slots() == 0 {
            return false;
        }
        let keys = effect_keys(project);
        let graph = if self.effect_keys != keys {
            let graph = Box::new(Graph::new(project, self.rate));
            self.effect_error = graph.failures.first().cloned();
            self.plugins = graph.plugins();
            self.plugin_editors = graph.plugin_editors();
            self.device_meters = graph.device_meters();
            self.matrix_meters = graph.matrix_meters();
            self.plugin_revision = self.plugin_revision.wrapping_add(1);
            self.effect_keys = keys;
            Some(graph)
        } else {
            None
        };
        self.tx
            .push(Message::Update(
                Box::new(Snapshot::new(project.clone())),
                graph,
            ))
            .is_ok()
    }

    pub fn monitor(&mut self, feed: Option<MonitorFeed>) -> bool {
        self.tx.push(Message::Monitor(feed.map(Box::new))).is_ok()
    }

    pub(crate) fn capture_render_state(&self, project: &mut Project) {
        if self.effect_keys != effect_keys(project) {
            return;
        }
        for (effect, plugin) in project.effects.iter_mut().zip(&self.plugins) {
            if effect.enabled
                && let Some(plugin) = plugin
                && let Ok(plugin) = plugin.lock()
                && let Ok(state) = plugin.save_state()
            {
                effect.render_state = Some(state.into());
            }
        }
    }

    pub fn send(&mut self, command: Command) -> bool {
        self.tx.push(Message::Control(command)).is_ok()
    }

    pub fn collect(&mut self) {
        while let Ok(snapshot) = self.retired.pop() {
            drop(snapshot);
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        if self.effect_keys.is_empty() {
            return;
        }
        self.collect();
        let project = Project::empty();
        if self
            .tx
            .push(Message::Update(
                Box::new(Snapshot::new(project.clone())),
                Some(Box::new(Graph::new(&project, self.rate))),
            ))
            .is_err()
        {
            return;
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(75);
        while std::time::Instant::now() < deadline {
            if let Ok((snapshot, graph)) = self.retired.pop() {
                let current = graph.is_some_and(|g| {
                    let current = effect_keys(&snapshot.project) == self.effect_keys;
                    drop(g);
                    current
                });
                if current {
                    break;
                }
            } else {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
    }
}

fn render_offline(
    project: Project,
    consume: impl FnMut(&[[f32; 2]], &MeterSamples, &[Option<Arc<DeviceMeter>>]) -> Result<(), AnyError>,
) -> Result<(), AnyError> {
    let end = project.end();
    if end <= 0.0 {
        return Err("Add a clip to the arrangement before rendering".into());
    }
    let count = (end * 60.0 / project.tempo * f64::from(EXPORT_RATE)).ceil() as usize;
    render_until(project, count, consume)
}

fn render_until(
    project: Project,
    count: usize,
    consume: impl FnMut(&[[f32; 2]], &MeterSamples, &[Option<Arc<DeviceMeter>>]) -> Result<(), AnyError>,
) -> Result<(), AnyError> {
    offline::run(
        project,
        count,
        EXPORT_RATE,
        RenderPreferences::default(),
        RenderMode::Automatic,
        None,
        consume,
    )
}

#[cfg(test)]
fn render_reference(
    project: Project,
    count: usize,
    mut consume: impl FnMut(
        &[[f32; 2]],
        &MeterSamples,
        &[Option<Arc<DeviceMeter>>],
    ) -> Result<(), AnyError>,
) -> Result<(), AnyError> {
    let mut graph = Graph::offline(&project, EXPORT_RATE);
    if let Some(error) = graph.failures.first() {
        return Err(format!("VST3 offline render: {error}").into());
    }
    let device_meters = graph.device_meters();
    let snapshot = Snapshot::new(project);
    let timing = graph.timing_plan(&snapshot.project, 0.0, snapshot.advance);
    let latency = timing.base as usize
        + timing.master_reserve
        + graph
            .matrix
            .as_ref()
            .map_or(0, crate::matrix::Engine::latency);
    let mut transport = Transport {
        playing: true,
        ..Transport::default()
    };
    let mut block = [[0.0; 2]; BLOCK];
    let total = count.saturating_add(latency);
    let mut start = 0;
    while start < total {
        let end = if start < latency { latency } else { total };
        let frames = &mut block[..(end - start).min(BLOCK)];
        let mut levels = MeterSamples::default();
        if !render_block(
            &mut transport,
            &snapshot,
            &mut graph,
            f64::from(EXPORT_RATE),
            &mut levels,
            false,
            frames,
            None,
            None,
        ) {
            return Err("VST3 processing failed during offline render".into());
        }
        if start >= latency {
            consume(frames, &levels, &device_meters)?;
        }
        start += frames.len();
    }
    Ok(())
}

#[derive(Clone, Copy)]
pub(crate) struct AudioExport {
    pub start: f64,
    pub length: f64,
    pub track: Option<usize>,
    pub include_master: bool,
}

impl AudioExport {
    pub(crate) fn valid(self, project: &Project) -> bool {
        (0.0..MAX_BEAT).contains(&self.start)
            && (crate::project::MIN_BEATS..=MAX_BEAT - self.start).contains(&self.length)
            && self.track.is_none_or(|track| track < project.tracks.len())
    }
}

#[cfg(test)]
pub(crate) fn export(project: Project, path: &Path, settings: AudioExport) -> Result<(), AnyError> {
    export_configured(
        project,
        path,
        settings,
        ExportOptions::default(),
        &RenderProgress::default(),
    )
}

pub(crate) fn export_configured(
    mut project: Project,
    path: &Path,
    settings: AudioExport,
    options: ExportOptions,
    progress: &RenderProgress,
) -> Result<(), AnyError> {
    if !settings.valid(&project)
        || !EXPORT_RATES.contains(&options.rate)
        || options.processing_rate == Some(0)
        || ![16, 24, 32].contains(&options.bits)
        || options.flac && options.bits == 32
    {
        return Err("Invalid export track or render range".into());
    }
    if let Some(selected) = settings.track {
        for (index, track) in project.tracks.iter_mut().enumerate() {
            track.mute = index != selected;
            track.solo = false;
        }
        project.effects.retain(|effect| {
            effect.target == selected
                || (settings.include_master && effect.target == effects::MASTER)
        });
        if !settings.include_master {
            project.master = 0.0;
            let automation = project
                .automation
                .get(selected)
                .cloned()
                .unwrap_or_default();
            project.automation = vec![automation];
            let track = project.tracks.remove(selected);
            project.tracks = vec![track];
            for effect in &mut project.effects {
                effect.target = 0;
            }
            project.inputs.clear();
            project.bounces.clear();
        }
    }
    let frames_per_beat = 60.0 / project.tempo * f64::from(options.rate);
    let skip = (settings.start * frames_per_beat).round() as usize;
    let end = ((settings.start + settings.length) * frames_per_beat).round() as usize;
    if skip >= end {
        return Err("The render range is shorter than one sample".into());
    }
    offline::write_export(project, path, skip, end, options, progress)
}

pub(crate) fn render_excerpt(
    project: Project,
    start: f64,
    end: f64,
    cancel: &AtomicBool,
) -> Result<Vec<[f32; 2]>, AnyError> {
    let frames_per_beat = 60.0 / project.tempo * f64::from(EXPORT_RATE);
    let mut skip = (start * frames_per_beat).round() as usize;
    let end = (end * frames_per_beat).round() as usize;
    if end <= skip || end - skip > EXPORT_RATE as usize * 20 {
        return Err("Select an audition excerpt up to 20 seconds".into());
    }
    let mut audio = Vec::with_capacity(end - skip);
    offline::run(
        project,
        end,
        EXPORT_RATE,
        RenderPreferences::default(),
        RenderMode::Automatic,
        Some(cancel),
        |frames, levels, _| {
            if cancel.load(Relaxed) {
                return Err("Preview cancelled".into());
            }
            if levels.invalid_master_samples != 0 {
                return Err("The mix produced invalid audio during preview".into());
            }
            let offset = skip.min(frames.len());
            skip -= offset;
            audio.extend_from_slice(&frames[offset..]);
            Ok(())
        },
    )?;
    Ok(audio)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{Region, Track};

    fn constant(value: f32) -> Clip {
        Clip::new(
            "Tone".into(),
            8.0,
            Source::Audio {
                frames: Arc::new(vec![[value; 2]; 16]),
                rate: 4,
            },
        )
    }

    #[test]
    fn audio_clip_gain_and_repitch_affect_live_and_offline_clip_rendering() {
        let mut clip = Clip::new(
            "Test".into(),
            2.0,
            Source::Audio {
                frames: Arc::new(vec![[0.0; 2], [0.2; 2], [0.8; 2], [0.1; 2]]),
                rate: 4,
            },
        );
        assert_eq!(render_clip(&clip, None, 0.5, 120.0), [0.2; 2]);
        clip.audio.speed = 2.0;
        clip.audio.gain = 0.5;
        assert_eq!(render_clip(&clip, None, 0.5, 120.0), [0.4; 2]);
    }

    fn project() -> Project {
        let mut project = Project::empty();
        project.master = 0.0;
        let mut track = Track::new("Audio".into(), 0, None, 1);
        track.gain = 0.0;
        track.regions.push(Region {
            start: 0.0,
            clip: constant(0.2),
        });
        track.slots[0] = Some(constant(0.5));
        project.tracks.push(track);
        project
    }

    #[test]
    fn mixer_utilities_restore_and_render_trim_width_polarity_and_automation() {
        use crate::channel_strip::{KEY, POLARITY, TRIM, WIDTH};
        let mut project = project();
        project.tracks[0].regions[0].clip.source = Source::Audio {
            frames: Arc::new(vec![[0.2, -0.1]; 2 * EXPORT_RATE as usize]),
            rate: EXPORT_RATE,
        };
        let render = |project, samples| {
            let mut result = Vec::new();
            render_until(project, samples, |frames, _, _| {
                result.extend_from_slice(frames);
                Ok(())
            })
            .unwrap();
            result
        };
        let dry = render(project.clone(), 1024);
        let utility = crate::core_library::find(KEY).unwrap();
        let mut effect = utility.make(0);
        project.effects = vec![effect.clone()];
        assert_eq!(dry, render(project.clone(), 1024));

        effect.controls[TRIM].value = utility.normalized(TRIM as u32, 6.0).unwrap();
        effect.controls[WIDTH].value = utility.normalized(WIDTH as u32, 0.0).unwrap();
        effect.controls[POLARITY].value = 1.0;
        effect.automation.push(crate::effects::ControlAutomation {
            id: TRIM as u32,
            points: vec![
                crate::project::Breakpoint {
                    beat: 0.0,
                    value: effect.controls[TRIM].value as f32,
                },
                crate::project::Breakpoint {
                    beat: 0.5,
                    value: 0.5,
                },
            ],
        });
        project.effects = vec![effect];
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Utilities.nouregen");
        crate::project::save(&project, &path).unwrap();
        let restored = crate::project::open(&path).unwrap();
        let audio = render(restored, EXPORT_RATE as usize / 2);
        assert_eq!(audio, render(project.clone(), audio.len()));
        assert_eq!(audio[0][0], audio[0][1]);
        assert!((audio[0][0] - (-0.05 * db(6.0))).abs() < 1e-6);
        assert!((audio.last().unwrap()[0] - (-0.05)).abs() < 1e-6);

        project.effects[0].controls[WIDTH].value = 1.0;
        project.effects[0].controls[POLARITY].value = 0.0;
        project.effects[0].automation.clear();
        project.effects[0].controls[TRIM].value = 0.5;
        let wide = render(project, 1)[0];
        assert!((wide[0] - 0.35).abs() < 1e-6 && (wide[1] + 0.25).abs() < 1e-6);
    }

    #[test]
    fn offline_render_compensates_stacked_matrix_latency_and_signed_track_delay() {
        use crate::channel_strip::{DELAY, KEY};
        let mut project = Project::empty();
        project.master = 0.0;
        let origin = EXPORT_RATE as usize / 20;
        let mut source = vec![[0.0; 2]; EXPORT_RATE as usize / 5];
        source[origin] = [0.4, -0.2];
        let mut track = Track::new("Impulse".into(), 0, None, 0);
        track.gain = 0.0;
        track.regions.push(Region {
            start: 0.0,
            clip: Clip::new(
                "Impulse".into(),
                0.4,
                Source::Audio {
                    frames: Arc::new(source),
                    rate: EXPORT_RATE,
                },
            ),
        });
        project.tracks.push(track);
        let delay_device = crate::core_library::find(KEY).unwrap();
        let matrix = crate::core_library::find(crate::matrix::COMPRESSOR).unwrap();
        let mut processor = matrix.make(effects::MASTER);
        processor.enabled = false;
        let delay = delay_device.make(0);
        project.effects = vec![processor.clone(), processor, delay];
        for millis in [-10.0, 0.0, 10.0] {
            project.effects[2].controls[DELAY].value =
                delay_device.normalized(DELAY as u32, millis).unwrap();
            let mut result = Vec::new();
            let count = EXPORT_RATE as usize / 8;
            render_until(project.clone(), count, |frames, _, _| {
                result.extend_from_slice(frames);
                Ok(())
            })
            .unwrap();
            let peaks = result
                .iter()
                .enumerate()
                .filter(|(_, frame)| frame[0] > 0.2)
                .collect::<Vec<_>>();
            assert_eq!(result.len(), count);
            let expected = (origin as f64 + millis * f64::from(EXPORT_RATE) / 1000.0) as usize;
            assert_eq!(peaks.len(), 1);
            assert_eq!(peaks[0].0, expected);
            assert!(
                (peaks[0].1[0] - 0.4).abs() < 1e-5,
                "{millis:+} ms: {:?}",
                peaks[0]
            );
            println!(
                "Track Delay: {millis:+.0} ms moved impulse from sample {origin} to {expected} at {EXPORT_RATE} Hz after compensation"
            );
        }

        project.effects[2].controls[DELAY].value = 0.5;
        let mut dry = project.tracks[0].clone();
        dry.name = "Unprocessed".into();
        dry.pan = 1.0;
        project.tracks[0].pan = -1.0;
        project.tracks.push(dry);
        let mut eq = crate::core_library::find(crate::core_library::eq12::KEY)
            .unwrap()
            .make(0);
        eq.controls[crate::core_library::eq12::OVERSAMPLE].value = 1.0;
        project.effects.push(eq);
        let mut samples = Vec::new();
        render_until(project, EXPORT_RATE as usize / 8, |frames, _, _| {
            samples.extend_from_slice(frames);
            Ok(())
        })
        .unwrap();
        for channel in 0..2 {
            let peak = samples
                .iter()
                .enumerate()
                .max_by(|(_, a), (_, b)| a[channel].abs().total_cmp(&b[channel].abs()))
                .unwrap();
            assert_eq!(peak.0, origin);
            assert!(peak.1[channel].abs() > 0.1);
        }
    }

    #[test]
    fn volume_knob_floor_is_silent_and_keeps_finite_gain_distinct() {
        let silence = crate::project::SILENT_GAIN_DB;
        assert_eq!(db(silence), 0.0);
        assert!(db(-60.0) > 0.0);
        let mut project = project();
        project.tracks[0].gain = silence;
        project.master = silence;
        assert!(project.validate());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Silent.nouregen");
        crate::project::save(&project, &path).unwrap();
        let restored = crate::project::open(&path).unwrap();
        assert_eq!(restored.tracks[0].gain, silence);
        assert_eq!(restored.master, silence);
    }

    #[test]
    fn reference_has_its_own_dry_monitor_path_and_stays_out_of_export() {
        let mut project = project();
        project.master = -6.0;
        project
            .reference
            .clips
            .push(crate::project::ReferenceAudio {
                name: "Reference".into(),
                start: 0.5,
                frames: Arc::new(vec![[0.75, -0.25]; 16]),
                rate: 4,
                offset: 0,
                length: 16,
            });
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Reference.nouregen");
        crate::project::save(&project, &path).unwrap();
        let project = crate::project::open(&path).unwrap();
        assert_eq!(project.reference.clips[0].name, "Reference");
        let snapshot = Snapshot::new(project.clone());
        let mut graph = Graph::new(&project, 4);
        let mut transport = Transport {
            playing: true,
            ..Transport::default()
        };
        let mut program = [[0.0; 2]; 2];
        let mut reference = [[0.0; 2]; 2];
        let mut levels = MeterSamples::default();
        assert!(render_block(
            &mut transport,
            &snapshot,
            &mut graph,
            4.0,
            &mut levels,
            true,
            &mut program,
            None,
            Some(&mut reference)
        ));
        assert_eq!(reference, [[0.0; 2], [0.75, -0.25]]);
        let output = MonitorOutput {
            gain: 1.0,
            mono: true,
            reference: true,
        };
        assert_eq!(output.sample(program[1], reference[1]), [0.75, -0.25]);
        let dimmed = MonitorOutput {
            gain: 0.25,
            ..output
        };
        assert_eq!(dimmed.sample(program[1], reference[1]), [0.1875, -0.0625]);
        let path = dir.path().join("Mix.wav");
        export(
            project,
            &path,
            AudioExport {
                start: 0.5,
                length: 0.5,
                track: None,
                include_master: false,
            },
        )
        .unwrap();
        let mut wav = hound::WavReader::open(path).unwrap();
        let expected = (0.2 * db(-6.0) * 8_388_607.0).round() as i32;
        assert_eq!(wav.samples::<i32>().next().unwrap().unwrap(), expected);
    }

    #[test]
    fn launch_quantization_controls_both_locators_and_session_launches() {
        let project = project();
        let mut transport = Transport {
            phase: 1.25,
            playing: true,
            ..Transport::default()
        };
        transport.command(Command::LaunchQuantization(0.5), &project);
        transport.command(Command::Locate(5.0), &project);
        transport.command(Command::Launch(0, 0), &project);
        assert_eq!(transport.locator, Some((5.0, 1.5)));
        assert_eq!(transport.slots[0].due, 1.5);
        transport.command(Command::LaunchQuantization(0.0), &project);
        transport.command(Command::Locate(6.0), &project);
        transport.command(Command::Launch(0, 0), &project);
        assert_eq!(transport.locator, Some((6.0, 1.25)));
        assert_eq!(transport.slots[0].due, 1.25);
    }

    #[test]
    fn stereo_audio_playback_reports_independent_post_fader_track_levels() {
        let rate = EXPORT_RATE;
        let expected = [db(-12.0), db(-24.0)];
        let mut project = project();
        project.tracks[0].regions[0].clip.source = Source::Audio {
            frames: Arc::new(
                (0..BLOCK * 2)
                    .map(|i| {
                        let wave = (std::f32::consts::TAU * i as f32 / 48.0).sin();
                        expected.map(|peak| wave * peak)
                    })
                    .collect(),
            ),
            rate,
        };
        for (pan, mute, peaks) in [
            (0.0, false, expected),
            (1.0, false, [0.0, expected[1]]),
            (0.0, true, [0.0; 2]),
        ] {
            project.tracks[0].pan = pan;
            project.tracks[0].mute = mute;
            let mut graph = Graph::offline(&project, rate);
            let snapshot = Snapshot::new(project.clone());
            let mut transport = Transport {
                playing: true,
                ..Transport::default()
            };
            let mut levels = MeterSamples::default();
            let mut output = [[0.0; 2]; BLOCK];
            assert!(render_block(
                &mut transport,
                &snapshot,
                &mut graph,
                f64::from(rate),
                &mut levels,
                true,
                &mut output,
                None,
                None
            ));
            let meter = Telemetry::new();
            levels.publish(&meter, BLOCK as f32, rate as f32);
            for (actual, expected) in meter.track_stereo(0).into_iter().zip(peaks) {
                assert!((actual - expected).abs() < 1e-6, "{actual} vs {expected}");
            }
        }
    }

    #[test]
    fn channel_meter_reports_independent_track_peaks() {
        let mut levels = MeterSamples::default();
        record_track_levels(&mut levels, 2, [-0.32, 0.81]);
        record_track_levels(&mut levels, 2, [0.5, 0.2]);
        assert_eq!(levels.peaks[2], 0.81);
        let at = TRACK_STEREO + 4;
        assert_eq!(&levels.peaks[at..at + 2], &[0.5, 0.81]);
    }

    #[test]
    fn rms_averages_signal_power_and_counts_silence() {
        let meter = Telemetry::new();
        let mut levels = MeterSamples::default();
        for _ in 0..48 {
            record_track_levels(&mut levels, 2, [0.8, -0.4]);
            record_track_levels(&mut levels, 2, [0.0, -0.4]);
        }
        levels.publish(&meter, 96.0, 48.0);
        let [left, right] = meter.stereo_rms(2);
        assert!((left - 0.8 / 2.0_f32.sqrt()).abs() < 0.001);
        assert!((right - 0.4).abs() < 0.001);
        assert_eq!(meter.stereo_rms(1), [0.0; 2]);
    }

    #[test]
    fn rominimal_demo_renders_all_sections_through_the_stock_mix() {
        let project = crate::demo::rominimal();
        assert_eq!(project.end(), 384.0);
        assert_eq!(project.tracks.len(), 7);
        assert!(
            project
                .tracks
                .iter()
                .all(|track| track.slots.len() == project.scenes.len())
        );
        let rate = 24_000;
        let mut graph = Graph::new(&project, rate);
        assert!(graph.failures.is_empty());
        let snapshot = Snapshot::new(project);
        for beat in [0.0, 32.0, 96.0, 160.5, 192.0, 288.0, 352.0] {
            let mut transport = Transport::default();
            transport.command(Command::Seek(beat), &snapshot.project);
            transport.command(Command::Play, &snapshot.project);
            let mut levels = MeterSamples::default();
            let mut block = [[0.0; 2]; BLOCK];
            for _ in 0..64 {
                assert!(render_block(
                    &mut transport,
                    &snapshot,
                    &mut graph,
                    f64::from(rate),
                    &mut levels,
                    false,
                    &mut block,
                    None,
                    None
                ));
                assert!(block.iter().flatten().all(|sample| sample.is_finite()));
            }
            assert!(
                levels.peaks[MASTER_METERS] > 0.002,
                "silent section at {beat} beats"
            );
        }
    }

    #[test]
    fn matrix_settings_restore_and_produce_deterministic_multitrack_audio() {
        let mut project = crate::demo::rominimal();
        for (key, settings) in [
            (
                crate::matrix::EQ,
                &[
                    (5, 110.0),
                    (6, -3.0),
                    (crate::matrix::FREEZE, 1.0),
                    (crate::matrix::CAPTURED, 1.0),
                    (crate::matrix::frozen_id(0, 0), 0.9),
                ][..],
            ),
            (
                crate::matrix::COMPRESSOR,
                &[(4, -22.0), (5, 4.0), (11, 5.0)][..],
            ),
        ] {
            let device = crate::core_library::find(key).unwrap();
            let mut processor = device.make(effects::MASTER);
            for &(id, value) in settings {
                processor
                    .controls
                    .iter_mut()
                    .find(|control| control.id == id)
                    .unwrap()
                    .value = device.normalized(id, value).unwrap();
            }
            project.effects.push(processor);
        }
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Matrix.nouregen");
        crate::project::save(&project, &path).unwrap();
        let restored = crate::project::open(&path).unwrap();
        let render = |project| {
            let mut samples = Vec::new();
            render_until(project, EXPORT_RATE as usize, |frames, levels, _| {
                assert_eq!(levels.invalid_master_samples, 0);
                samples.extend_from_slice(frames);
                Ok(())
            })
            .unwrap();
            samples
        };
        let processed = render(restored);
        assert_eq!(processed, render(project.clone()));
        project.effects.truncate(project.effects.len() - 2);
        let dry = render(project);
        let reject = processed
            .iter()
            .zip(&dry)
            .map(|(a, b)| (a[0] - b[0]).abs())
            .fold(0.0_f32, f32::max);
        assert!(reject > 0.001);
        println!(
            "Pasaj offline render: identical across save and reopen, finite with Matrix EQ and Compressor"
        );
    }

    #[test]
    fn fade_shape_is_applied_to_audio_without_changing_source_frames() {
        let mut clip = constant(0.75);
        clip.fade_in = 1.0;
        clip.fade_out = 1.0;
        clip.fade_shape = [1.0, -1.0];
        let tempo = 120.0;
        let quarter = render_clip(&clip, None, 1.0, tempo);
        assert!((quarter[0] - 0.75 * 0.25).abs() < 1e-6);
        let release = render_clip(&clip, None, 7.0, tempo);
        assert!((release[0] - 0.75 * 0.5_f32.sqrt()).abs() < 1e-6);
        assert_eq!(clip.audio_frames(tempo).unwrap()[0], [0.75; 2]);
    }

    #[test]
    fn preview_note_produces_signal_without_starting_transport() {
        let snapshot = Snapshot::new(Project::demo());
        let mut transport = Transport::default();
        transport.command(
            Command::PreviewNote(Instrument::Keys, 60, 0.8),
            &snapshot.project,
        );
        let mut levels = MeterSamples::default();
        let mut heard = false;
        for _ in 0..13_000 {
            heard |= transport.sample(&snapshot, 48_000.0, &mut levels, true)[0].abs() > 0.001;
        }
        assert!(heard);
        assert!(!transport.playing);
        assert_eq!(transport.beat, 0.0);
        assert_eq!(
            transport.sample(&snapshot, 48_000.0, &mut levels, true),
            [0.0; 2]
        );
    }

    #[test]
    fn audition_stops_at_the_selection_edge_without_looping() {
        let mut p = project();
        p.loop_on = true;
        p.loop_start = 0.0;
        p.loop_end = 4.0;
        let snapshot = Snapshot::new(p);
        let mut t = Transport::default();
        t.command(Command::PlayTo(3.5, 5.0), &snapshot.project);
        let _ = t.sample(&snapshot, 4.0, &mut MeterSamples::default(), true);
        assert!(t.beat > 3.5);
        t.command(Command::PlayTo(3.5, 5.0), &snapshot.project);
        assert_eq!(t.beat, 3.5);
        assert!(t.playing);
        for _ in 0..3 {
            assert!(t.sample(&snapshot, 4.0, &mut MeterSamples::default(), true)[0] > 0.0);
        }
        assert_eq!(t.beat, 5.0);
        assert!(!t.playing);
        t.command(Command::Play, &snapshot.project);
        assert_eq!(t.beat, 5.0);
    }

    #[test]
    #[ignore = "set TANDEM_QA_VST3 to the vst3-rs gain fixture"]
    fn vst3_fixture_processes_track_audio_before_the_track_and_master_faders() {
        let path = std::env::var_os("TANDEM_QA_VST3").unwrap();
        let mut project = project();
        project.master = -6.0;
        let mut effect = crate::effects::inspect(Path::new(&path), None, 0, 48_000).unwrap();
        let gain = effect
            .controls
            .iter_mut()
            .find(|p| p.name.to_lowercase().contains("gain"))
            .unwrap();
        gain.value = 0.5;
        project.effects.push(effect);
        let snapshot = Snapshot::new(project);
        let mut t = Transport::default();
        t.command(Command::Play, &snapshot.project);
        let mut graph = Graph::new(&snapshot.project, 48_000);
        assert!(graph.failures.is_empty(), "{:?}", graph.failures);
        let mut samples = [[0.0; 2]; BLOCK];
        let mut levels = MeterSamples::default();
        assert!(render_block(
            &mut t,
            &snapshot,
            &mut graph,
            48_000.0,
            &mut levels,
            true,
            &mut samples,
            None,
            None,
        ));
        assert!(samples[BLOCK - 1][0] > 0.0);
        assert!(samples[BLOCK - 1][0] < 0.2 * db(-6.0) * 0.8);
    }

    #[test]
    fn master_gain_envelope_is_applied_after_master_devices() {
        use crate::project::{Breakpoint, Parameter};
        let mut project = project();
        project.tracks[0].regions[0].clip.source = Source::Audio {
            frames: Arc::new(vec![[0.2, 0.4]; 16]),
            rate: 4,
        };
        let mut utility = crate::core_library::DEVICES[0].make(effects::MASTER);
        utility.controls[1].value = 0.0;
        project.effects.push(utility);
        project.lane_mut(effects::MASTER, Parameter::Gain).extend([
            Breakpoint {
                beat: 0.0,
                value: 0.0,
            },
            Breakpoint {
                beat: 2.0,
                value: -12.0,
            },
        ]);
        assert!(project.validate());
        let snapshot = Snapshot::new(project);
        let mut graph = Graph::new(&snapshot.project, 48_000);
        let mut transport = Transport::default();
        transport.command(Command::PlayTo(1.0, 2.0), &snapshot.project);
        let mut output = [[0.0; 2]; 1];
        let mut levels = MeterSamples::default();
        assert!(render_block(
            &mut transport,
            &snapshot,
            &mut graph,
            48_000.0,
            &mut levels,
            true,
            &mut output,
            None,
            None
        ));
        assert!((output[0][0] - 0.3 * db(-6.0)).abs() < 1e-6);
        assert_eq!(output[0][0], output[0][1]);
    }

    #[test]
    fn master_reports_independent_post_fader_stereo_peaks() {
        let mut project = project();
        project.master = -6.0;
        project.tracks[0].pan = -1.0;
        let snapshot = Snapshot::new(project);
        let mut transport = Transport {
            playing: true,
            ..Transport::default()
        };
        let mut levels = MeterSamples::default();
        let sample = transport.sample(&snapshot, 48_000.0, &mut levels, true);
        assert!(sample[0] > 0.0);
        assert_eq!(sample[0], levels.peaks[MAX_TRACKS]);
        assert_eq!(sample[1], 0.0);
        assert_eq!(levels.peaks[MAX_TRACKS + 1], 0.0);
    }

    #[test]
    fn track_automation_interpolates_before_the_master_and_respects_pan() {
        use crate::project::{Breakpoint, Parameter};
        let mut project = project();
        project.lane_mut(0, Parameter::Gain).extend([
            Breakpoint {
                beat: 0.0,
                value: 0.0,
            },
            Breakpoint {
                beat: 4.0,
                value: -12.0,
            },
        ]);
        project.lane_mut(0, Parameter::Pan).push(Breakpoint {
            beat: 0.0,
            value: 1.0,
        });
        let snapshot = Snapshot::new(project);
        let mut transport = Transport {
            beat: 2.0,
            phase: 2.0,
            playing: true,
            ..Transport::default()
        };
        let samples = transport.sample(&snapshot, 4.0, &mut MeterSamples::default(), false);
        assert_eq!(samples[0], 0.0);
        assert!((samples[1] - 0.2 * db(-6.0)).abs() < 0.000001);
    }

    #[test]
    fn splitting_audio_inside_fades_preserves_sample_and_gain() {
        let mut region = Region {
            start: 0.0,
            clip: constant(0.5),
        };
        region.clip.fade_in = 1.5;
        region.clip.fade_out = 1.0;
        for (start, end) in [(0.0, 1.5), (1.5, 6.5), (6.5, 8.0)] {
            let piece = crate::arranger::resize(&region, start, end, 120.0);
            for i in 0..8 {
                let at = (end - start) * f64::from(i) / 8.0;
                let reference = render_clip(&region.clip, None, start + at, 120.0);
                let cropped = render_clip(&piece.clip, None, at, 120.0);
                assert!((reference[0] - cropped[0]).abs() < 0.000001);
            }
        }
    }

    #[test]
    fn locator_waits_for_bar_without_resetting_transport_phase() {
        let snapshot = Snapshot::new(project());
        let mut transport = Transport {
            beat: 1.0,
            phase: 1.0,
            playing: true,
            ..Transport::default()
        };
        transport.command(Command::Locate(24.0), &snapshot.project);
        for _ in 0..6 {
            transport.sample(&snapshot, 4.0, &mut MeterSamples::default(), true);
        }
        assert_eq!(transport.beat, 4.0);
        transport.sample(&snapshot, 4.0, &mut MeterSamples::default(), true);
        assert_eq!(transport.beat, 24.5);
        assert_eq!(transport.phase, 4.5);
    }

    #[test]
    fn launch_waits_for_bar_and_return_restores_arrangement() {
        let snapshot = Snapshot::new(project());
        let mut transport = Transport {
            beat: 1.0,
            phase: 1.0,
            playing: true,
            ..Transport::default()
        };
        let mut levels = MeterSamples::default();
        transport.command(Command::Launch(0, 0), &snapshot.project);
        for _ in 0..6 {
            assert_eq!(
                transport.sample(&snapshot, 4.0, &mut levels, true),
                [0.2; 2]
            );
        }
        assert_eq!(
            transport.sample(&snapshot, 4.0, &mut levels, true),
            [0.5; 2]
        );
        transport.command(Command::Arrangement, &snapshot.project);
        assert_eq!(
            transport.sample(&snapshot, 4.0, &mut levels, true),
            [0.2; 2]
        );
    }

    #[test]
    fn solo_pan_and_master_gain_are_used_by_export() {
        let mut project = project();
        let mut other = project.tracks[0].clone();
        other.solo = true;
        other.pan = 1.0;
        project.tracks.push(other);
        project.master = -6.0;
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("Mix.wav");
        let settings = AudioExport {
            start: 0.0,
            length: project.end(),
            track: None,
            include_master: false,
        };
        export(project, &path, settings).unwrap();
        let mut wav = hound::WavReader::open(path).unwrap();
        assert_eq!(wav.spec().sample_rate, 48_000);
        assert_eq!(wav.spec().bits_per_sample, 24);
        assert_eq!(wav.duration(), 192_000);
        let mut samples = wav.samples::<i32>();
        assert_eq!(samples.next().unwrap().unwrap(), 0);
        let expected = (0.2 * db(-6.0) * 8_388_607.0).round() as i32;
        assert_eq!(samples.next().unwrap().unwrap(), expected);
    }

    #[test]
    fn export_range_keeps_preroll_and_renders_the_requested_track() {
        let mut project = project();
        project.master = -6.0;
        project.tracks[0].regions[0].clip.beats = 0.1;
        let mut other = project.tracks[0].clone();
        other.regions[0].clip = constant(0.5);
        project.tracks.push(other);
        let echo = crate::core_library::DEVICES
            .iter()
            .find(|device| device.id == "echo")
            .unwrap();
        project.effects.push(echo.make(0));
        let dir = tempfile::tempdir().unwrap();
        let read = |name: &str, settings| {
            let path = dir.path().join(name);
            export(project.clone(), &path, settings).unwrap();
            hound::WavReader::open(path)
                .unwrap()
                .into_samples::<i32>()
                .map(Result::unwrap)
                .collect::<Vec<_>>()
        };
        let settings = AudioExport {
            start: 0.0,
            length: 1.0,
            track: Some(0),
            include_master: false,
        };
        let full = read("full.wav", settings);
        let start = 0.42;
        let range = read(
            "range.wav",
            AudioExport {
                start,
                length: 0.4,
                ..settings
            },
        );
        let first = (start * 24_000.0).ceil() as usize * 2;
        assert_eq!(range, full[first..first + range.len()]);
        assert!(range.iter().any(|&sample| sample != 0));
        assert_eq!(range.len(), 19_200);
        let mastered = read(
            "master.wav",
            AudioExport {
                include_master: true,
                ..settings
            },
        );
        assert!((f64::from(mastered[0]) / f64::from(full[0]) - f64::from(db(-6.0))).abs() < 1e-5);
    }

    #[test]
    fn seek_ramp_is_continuous_and_settles_at_the_new_output() {
        let mut transition = OutputTransition::default();
        let before = [1.0, -1.0];
        let after = [-1.0, 1.0];
        assert_eq!(transition.apply(before, 4), before);
        transition.begin(4);
        assert_eq!(transition.apply(after, 4), before);
        assert_eq!(transition.apply(after, 4), [0.5, -0.5]);
        transition.begin(4);
        assert_eq!(transition.apply(after, 4), [0.5, -0.5]);
        for _ in 0..3 {
            transition.apply(after, 4);
        }
        assert_eq!(transition.apply(after, 4), after);
    }

    #[test]
    fn holding_the_playhead_silences_and_freezes_transport_until_release() {
        let snapshot = Snapshot::new(project());
        let mut transport = Transport {
            beat: 1.0,
            phase: 1.0,
            playing: true,
            ..Transport::default()
        };
        let mut levels = MeterSamples::default();
        transport.command(Command::HoldPlayhead, &snapshot.project);
        for _ in 0..8 {
            assert_eq!(
                transport.sample(&snapshot, 4.0, &mut levels, true),
                [0.0; 2]
            );
        }
        assert_eq!((transport.beat, transport.phase), (1.0, 1.0));
        transport.command(Command::ReleasePlayhead(None), &snapshot.project);
        assert_eq!(transport.beat, 1.0);
        assert_eq!(
            transport.sample(&snapshot, 4.0, &mut levels, true),
            [0.2; 2]
        );
        transport.command(Command::HoldPlayhead, &snapshot.project);
        transport.command(Command::ReleasePlayhead(Some(3.0)), &snapshot.project);
        assert_eq!(transport.beat, 3.0);
        assert_eq!(
            transport.sample(&snapshot, 4.0, &mut levels, true),
            [0.2; 2]
        );
        assert_eq!(transport.beat, 3.5);
        transport.command(Command::Stop, &snapshot.project);
        transport.command(Command::HoldPlayhead, &snapshot.project);
        transport.command(Command::ReleasePlayhead(Some(2.0)), &snapshot.project);
        assert_eq!(
            transport.sample(&snapshot, 4.0, &mut levels, true),
            [0.0; 2]
        );
        assert_eq!(transport.beat, 2.0);
    }

    #[test]
    fn recording_runs_through_loop_boundary() {
        let mut project = project();
        project.loop_on = true;
        project.loop_end = 4.0;
        let snapshot = Snapshot::new(project);
        let mut transport = Transport {
            beat: 3.5,
            phase: 3.5,
            playing: true,
            ..Transport::default()
        };
        let mut levels = MeterSamples::default();
        transport.sample(&snapshot, 4.0, &mut levels, true);
        assert_eq!(transport.beat, 0.0);
        transport.command(Command::Seek(3.5), &snapshot.project);
        transport.command(Command::Record(true), &snapshot.project);
        transport.sample(&snapshot, 4.0, &mut levels, true);
        assert_eq!(transport.beat, 4.0);
    }
}
