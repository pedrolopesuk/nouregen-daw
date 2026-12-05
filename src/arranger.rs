use crate::{
    app::{Selection, Workstation},
    engine::Command,
    project::{
        Breakpoint, Clip, Locator, MAX_BEAT, MIN_BEATS, Parameter, Project, Region, Source, Track,
        envelope,
    },
};
use eframe::egui::{Context, Key, Modifiers, Pos2};

#[derive(Clone, Copy, PartialEq)]
pub enum Grid {
    Adaptive,
    Fixed(f64),
    Off,
}

impl Grid {
    pub fn step(self, zoom: f32) -> f64 {
        match self {
            Self::Adaptive => {
                let raw = (14.0 / f64::from(zoom)).log2().ceil();
                2.0_f64.powf(raw).clamp(0.0625, 32.0)
            }
            Self::Fixed(step) => step,
            Self::Off => 0.25,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Adaptive => "Adaptive",
            Self::Off => "Off",
            Self::Fixed(step) if step >= 4.0 => "1 bar",
            Self::Fixed(step) if step >= 2.0 => "1/2",
            Self::Fixed(step) if step >= 1.0 => "1/4",
            Self::Fixed(step) if step >= 0.5 => "1/8",
            Self::Fixed(step) if step >= 0.25 => "1/16",
            Self::Fixed(step) if step >= 0.125 => "1/32",
            Self::Fixed(_) => "1/64",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub track: usize,
    pub beat: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub anchor: Point,
    pub tip: Point,
}

impl Span {
    pub fn tracks(self) -> std::ops::RangeInclusive<usize> {
        self.anchor.track.min(self.tip.track)..=self.anchor.track.max(self.tip.track)
    }
    pub fn bounds(self) -> (f64, f64) {
        (
            self.anchor.beat.min(self.tip.beat),
            self.anchor.beat.max(self.tip.beat),
        )
    }
    fn duration(self) -> f64 {
        let (start, end) = self.bounds();
        end - start
    }
}

#[derive(Clone)]
struct Clipboard {
    duration: f64,
    tempo: f64,
    lanes: Vec<(bool, Vec<Region>)>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Edge {
    Left,
    Right,
}

#[derive(Clone, Copy, PartialEq)]
pub enum FadeControl {
    Length,
    Curve,
}

#[derive(Clone, Copy, PartialEq)]
pub struct FadeEdit {
    pub edge: Edge,
    pub control: FadeControl,
    pub value: f64,
}

impl FadeEdit {
    pub fn apply(self, clip: &mut Clip) -> bool {
        if self.control == FadeControl::Curve {
            let shape = &mut clip.fade_shape[usize::from(self.edge == Edge::Right)];
            return std::mem::replace(shape, self.value) != self.value;
        }
        let (length, elapsed) = if self.edge == Edge::Left {
            (&mut clip.fade_in, &mut clip.fade_in_elapsed)
        } else {
            (&mut clip.fade_out, &mut clip.fade_out_elapsed)
        };
        if ((*length - *elapsed).max(0.0) - self.value).abs() < 0.000001 {
            return false;
        }
        *length = self.value;
        *elapsed = 0.0;
        true
    }
}

#[derive(Clone, Copy)]
pub enum DragKind {
    Playhead {
        launch_on_click: bool,
    },
    Automation {
        track: usize,
        index: Option<usize>,
        parameter: Parameter,
    },
    Range(Point),
    Translate(Option<(usize, usize)>),
    Trim(usize, usize, Edge),
    Fade(usize, usize, Edge, FadeControl),
    Pan {
        origin: f64,
        vertical: f32,
    },
    Height {
        track: usize,
        height: f32,
    },
    Loop {
        start: f64,
        end: f64,
        edge: Option<Edge>,
    },
    Locator(usize),
    Ruler {
        beat: f64,
        origin: f64,
        zoom: f32,
    },
    Overview {
        origin: f64,
        zoom: f32,
    },
}

#[derive(Clone, Copy)]
pub struct Drag {
    pub kind: DragKind,
    pub start: Pos2,
    pub active: bool,
}

#[derive(Clone, Copy)]
pub enum Preview {
    Automation {
        track: usize,
        index: Option<usize>,
        parameter: Parameter,
        point: Breakpoint,
    },
    Move {
        span: Span,
        dst: Point,
        offset: f64,
        copy: bool,
        allowed: bool,
    },
    Clip {
        track: usize,
        index: usize,
        start: f64,
        end: f64,
    },
    Fade(usize, usize, FadeEdit),
    Loop(f64, f64),
    Locator(usize, f64),
}

#[derive(Clone, Copy)]
pub enum Ripple {
    Insert,
    Delete,
    Duplicate,
}

pub const ROW_HEIGHT: f32 = 98.0;
pub const FOLDED_ROW_HEIGHT: f32 = 31.0;
pub const MASTER_CONTROLS_MIN_HEIGHT: f32 = 58.0;

pub struct Arranger {
    pub cursor: Point,
    pub range: Option<Span>,
    pub loop_focused: bool,
    pub grid: Grid,
    pub triplets: bool,
    pub automation: bool,
    pub parameters: Vec<Parameter>,
    pub detail: Option<Selection>,
    pub rename: bool,
    pub silence: Option<f64>,
    pub follow: bool,
    pub follow_paused: bool,
    pub y: f32,
    pub reveal_track: Option<usize>,
    pub heights: Vec<f32>,
    pub master_height: f32,
    pub waveform_gain: f32,
    pub width: f32,
    pub fit_height: bool,
    pub overview: bool,
    pub drag: Option<Drag>,
    pub drag_grip: f64,
    pub ruler_context: Option<(f64, Option<usize>)>,
    pub preview: Option<Preview>,
    pub browser_drop: Option<Point>,
    pub seek_preview: Option<f64>,
    pub zoom_history: Vec<(f64, f32)>,
    clipboard: Option<Clipboard>,
}

impl Default for Arranger {
    fn default() -> Self {
        Self {
            cursor: Point {
                track: 0,
                beat: 0.0,
            },
            range: None,
            loop_focused: false,
            grid: Grid::Adaptive,
            triplets: false,
            automation: false,
            parameters: Vec::new(),
            detail: None,
            rename: false,
            silence: None,
            follow: true,
            follow_paused: false,
            y: 0.0,
            reveal_track: None,
            heights: Vec::new(),
            master_height: ROW_HEIGHT,
            waveform_gain: 1.0,
            width: 800.0,
            fit_height: false,
            overview: true,
            drag: None,
            drag_grip: 0.0,
            ruler_context: None,
            preview: None,
            browser_drop: None,
            seek_preview: None,
            zoom_history: Vec::new(),
            clipboard: None,
        }
    }
}

pub fn overlap(region: &Region, start: f64, end: f64) -> bool {
    region.start < end - MIN_BEATS && region.start + region.clip.beats > start + MIN_BEATS
}

pub fn resize(region: &Region, start: f64, end: f64, tempo: f64) -> Region {
    let mut clip = region.clip.clone();
    let unit = clip.unit(tempo);
    let old_end = region.start + clip.beats;
    // Keep the source position under the left edge and keep fades anchored to their surviving edge.
    clip.offset = (clip.offset + (start - region.start) * clip.source_unit(tempo)).max(0.0);
    clip.beats = end - start;
    clip.fade_in_elapsed = (clip.fade_in_elapsed + (start - region.start) * unit).max(0.0);
    clip.fade_out_elapsed = (clip.fade_out_elapsed + (old_end - end) * unit).max(0.0);
    Region { start, clip }
}

pub fn remove_time(track: &mut Track, start: f64, end: f64, tempo: f64) {
    track.regions = track
        .regions
        .drain(..)
        .flat_map(|r| {
            if !overlap(&r, start, end) {
                return [Some(r), None];
            }
            let r_end = r.start + r.clip.beats;
            [
                (start - r.start >= MIN_BEATS).then(|| resize(&r, r.start, start, tempo)),
                (r_end - end >= MIN_BEATS).then(|| resize(&r, end, r_end, tempo)),
            ]
        })
        .flatten()
        .collect();
}

pub fn overwrite(track: &mut Track, region: Region, tempo: f64) -> usize {
    remove_time(track, region.start, region.start + region.clip.beats, tempo);
    let index = track.regions.len();
    track.regions.push(region);
    index
}

pub(crate) type Consolidation = Result<Vec<(usize, Region)>, &'static str>;

pub(crate) fn consolidate(project: &Project, span: Span) -> Consolidation {
    const RATE: u32 = 48_000;
    let (start, end) = span.bounds();
    let length = end - start;
    let tracks: Vec<_> = span
        .tracks()
        .filter_map(|i| {
            let track = project.tracks.get(i)?;
            let mut clips: Vec<_> = track
                .regions
                .iter()
                .filter(|r| overlap(r, start, end))
                .collect();
            clips.sort_by(|a, b| a.start.total_cmp(&b.start));
            clips
                .iter()
                .any(|r| r.clip.enabled)
                .then_some((i, track, clips))
        })
        .collect();
    if tracks.is_empty() {
        return Err("Select clips or time with material to consolidate");
    }
    let audio_frames = tracks
        .iter()
        .filter(|(_, track, _)| track.instrument.is_none())
        .map(|(_, _, clips)| {
            let rate = crate::engine::consolidation_rate(clips).unwrap_or(RATE);
            (length * (f64::from(rate) * 60.0 / project.tempo)).ceil() as usize
        })
        .fold(0usize, usize::saturating_add);
    if audio_frames > 16_000_000 {
        return Err("Consolidation exceeds the audio render size limit");
    }
    let mut result = Vec::with_capacity(tracks.len());
    for (i, track, clips) in tracks {
        let source = if track.instrument.is_some() {
            let mut notes = Vec::new();
            for r in clips.into_iter().filter(|region| region.clip.enabled) {
                let clip_start = r.start.max(start);
                let clip_end = (r.start + r.clip.beats).min(end);
                if let Source::Midi(source) = &r.clip.source {
                    for note in source {
                        let at = r.start + note.beat - r.clip.offset;
                        let from = at.max(clip_start);
                        let until = (at + note.length).min(clip_end);
                        if until - from >= MIN_BEATS {
                            let mut note = note.clone();
                            note.beat = from - start;
                            note.length = until - from;
                            notes.push(note);
                            if notes.len() > 4096 {
                                return Err("Consolidated MIDI clip exceeds 4,096 notes");
                            }
                        }
                    }
                }
            }
            notes.sort_by(|a, b| a.beat.total_cmp(&b.beat));
            Source::Midi(notes)
        } else {
            crate::engine::consolidate_audio(&clips, start, length, project.tempo, RATE)?
        };
        let clip = Clip::new(format!("{} Consolidated", track.name), length, source);
        result.push((i, Region { start, clip }));
    }
    Ok(result)
}

impl Workstation {
    pub(crate) fn arrange_set_master_height(&mut self, height: f32) {
        self.arrange.master_height = height;
        if height < MASTER_CONTROLS_MIN_HEIGHT {
            self.reference_visible = false;
            self.reference_focused = false;
            self.reference_selected = None;
        }
    }

    pub fn arrange_step(&self) -> f64 {
        self.arrange.grid.step(self.zoom)
            * if self.arrange.triplets {
                2.0 / 3.0
            } else {
                1.0
            }
    }

    pub fn arrange_snap(&self, beat: f64, bypass: bool, track: Option<usize>) -> f64 {
        if bypass != (self.arrange.grid == Grid::Off) {
            return beat.clamp(0.0, MAX_BEAT);
        }
        let step = self.arrange_step();
        let mut target = (beat / step).round() * step;
        if let Some(track) = track {
            let mut best = (beat - target).abs().min(7.0 / f64::from(self.zoom));
            let edges = self.project.tracks[track]
                .regions
                .iter()
                .flat_map(|r| [r.start, r.start + r.clip.beats])
                .chain(self.project.locators.iter().map(|loc| loc.beat));
            for edge in edges {
                let distance = (beat - edge).abs();
                if distance <= best {
                    best = distance;
                    target = edge;
                }
            }
        }
        target.clamp(0.0, MAX_BEAT)
    }

    pub fn arrange_select(&mut self, point: Point, extend: bool) {
        self.arrange.loop_focused = false;
        self.device_master = false;
        if extend {
            let from = self.arrange.range.map_or_else(
                || {
                    self.arrange_selected_span()
                        .map_or(self.arrange.cursor, |s| s.anchor)
                },
                |s| s.anchor,
            );
            self.arrange.range = Some(Span {
                anchor: from,
                tip: point,
            });
        } else {
            self.arrange.range = None;
        }
        self.arrange.cursor = point;
        self.track = point.track;
        self.selection = None;
        self.arrange.detail = None;
    }

    pub fn arrange_selected_span(&self) -> Option<Span> {
        if let Some(span) = self.arrange.range
            && span.duration() >= MIN_BEATS
            && *span.tracks().end() < self.project.tracks.len()
        {
            return Some(span);
        }
        if let Some(Selection::Region(track, index)) = self.selection {
            let r = self.project.tracks.get(track)?.regions.get(index)?;
            return Some(Span {
                anchor: Point {
                    track,
                    beat: r.start,
                },
                tip: Point {
                    track,
                    beat: r.start + r.clip.beats,
                },
            });
        }
        None
    }

    pub fn arrange_system_copy(&mut self, ctx: &Context, cut: bool) {
        if self.arrange_selected_span().is_some() {
            self.arrange_collect(cut);
            ctx.copy_text("Nouregen Arrangement selection".into());
        }
    }

    pub fn arrange_collect(&mut self, cut: bool) {
        let Some(span) = self.arrange_selected_span() else {
            return;
        };
        let (start, end) = span.bounds();
        let lanes = span
            .tracks()
            .filter_map(|i| self.project.tracks.get(i))
            .map(|track| {
                let clips = track
                    .regions
                    .iter()
                    .enumerate()
                    .filter(|(i, r)| {
                        if self.arrange.range.is_none()
                            && let Some(Selection::Region(_, index)) = self.selection
                        {
                            *i == index
                        } else {
                            overlap(r, start, end)
                        }
                    })
                    .map(|(_, r)| {
                        let mut piece = resize(
                            r,
                            r.start.max(start),
                            (r.start + r.clip.beats).min(end),
                            self.project.tempo,
                        );
                        piece.start -= start;
                        piece
                    })
                    .collect();
                (track.instrument.is_some(), clips)
            })
            .collect();
        self.arrange.clipboard = Some(Clipboard {
            duration: end - start,
            tempo: self.project.tempo,
            lanes,
        });
        if cut {
            self.arrange_delete();
        }
        self.status = if cut {
            "Cut arrangement selection".into()
        } else {
            "Copied arrangement selection".into()
        };
    }

    pub fn arrange_toggle_clips(&mut self) {
        if self.arrange_selected_span().is_none() {
            return;
        }
        let selected: Vec<_> = if let Some(span) = self.arrange.range {
            let (start, end) = span.bounds();
            span.tracks()
                .flat_map(|track| {
                    self.project.tracks[track]
                        .regions
                        .iter()
                        .enumerate()
                        .filter(move |(_, r)| overlap(r, start, end))
                        .map(move |(index, _)| (track, index))
                })
                .collect()
        } else if let Some(Selection::Region(track, index)) = self.selection {
            vec![(track, index)]
        } else {
            return;
        };
        if selected.is_empty() {
            return;
        }
        let enabled = selected
            .iter()
            .all(|&(track, index)| !self.project.tracks[track].regions[index].clip.enabled);
        self.edit();
        for (track, index) in selected {
            self.project.tracks[track].regions[index].clip.enabled = enabled;
        }
    }

    pub fn arrange_delete(&mut self) {
        if let Some(span) = self.arrange.range
            && span.duration() >= MIN_BEATS
        {
            let (start, end) = span.bounds();
            if span.tracks().any(|t| {
                self.project
                    .tracks
                    .get(t)
                    .is_some_and(|track| track.regions.iter().any(|r| overlap(r, start, end)))
            }) {
                self.edit();
                for t in span.tracks() {
                    if let Some(track) = self.project.tracks.get_mut(t) {
                        remove_time(track, start, end, self.project.tempo);
                    }
                }
            }
            self.selection = None;
        } else if matches!(self.selection, Some(Selection::Region(..))) {
            self.delete_clip();
        }
    }

    pub fn arrange_paste(&mut self) {
        let Some(clipboard) = self.arrange.clipboard.clone() else {
            return;
        };
        let dst = self
            .arrange
            .range
            .map_or(self.arrange.cursor, |span| Point {
                track: *span.tracks().start(),
                beat: span.bounds().0,
            });
        let duration = clipboard.duration;
        if dst.beat + duration > MAX_BEAT
            || !clipboard
                .lanes
                .iter()
                .enumerate()
                .all(|(i, (midi, clips))| {
                    self.project.tracks.get(dst.track + i).is_some_and(|track| {
                        clips.is_empty() || track.instrument.is_some() == *midi
                    })
                })
        {
            self.status =
                "Paste needs compatible destination tracks and room on the timeline".into();
            return;
        }
        self.edit();
        let tempo = self.project.tempo;
        let mut selected = None;
        let count = clipboard.lanes.len();
        for (i, (_, clips)) in clipboard.lanes.into_iter().enumerate() {
            let track = &mut self.project.tracks[dst.track + i];
            remove_time(track, dst.beat, dst.beat + duration, tempo);
            for mut region in clips {
                if matches!(region.clip.source, Source::Audio { .. }) {
                    let target = region.clip.beats * tempo / clipboard.tempo;
                    region.clip.beats = target.min(duration - region.start);
                    if region.clip.beats < MIN_BEATS {
                        continue;
                    }
                    region.clip.fade_out_elapsed +=
                        (target - region.clip.beats) * region.clip.unit(tempo);
                }
                region.start += dst.beat;
                let index = overwrite(track, region, tempo);
                selected = Some((dst.track + i, index));
            }
        }
        if let Some((track, index)) = selected {
            self.select(Selection::Region(track, index));
        }
        self.arrange.range = Some(Span {
            anchor: dst,
            tip: Point {
                track: dst.track + count.saturating_sub(1),
                beat: dst.beat + duration,
            },
        });
        self.arrange.cursor = dst;
    }

    pub fn arrange_duplicate(&mut self) {
        let Some(span) = self.arrange_selected_span() else {
            return;
        };
        let saved = self.arrange.clipboard.take();
        self.arrange_collect(false);
        let point = Point {
            track: *span.tracks().start(),
            beat: span.bounds().1,
        };
        if point.beat + span.duration() <= MAX_BEAT {
            self.arrange_select(point, false);
            self.arrange_paste();
        }
        self.arrange.clipboard = saved;
    }

    pub fn arrange_split(&mut self) {
        let (edges, tracks) = if let Some(span) = self.arrange.range
            && span.duration() >= MIN_BEATS
        {
            let (a, b) = span.bounds();
            (vec![a, b], span.tracks())
        } else {
            let p = self.arrange.cursor;
            (vec![p.beat], p.track..=p.track)
        };
        let inside = |r: &Region, beat: f64| {
            r.start + MIN_BEATS < beat && beat < r.start + r.clip.beats - MIN_BEATS
        };
        if !tracks.clone().any(|t| {
            self.project.tracks.get(t).is_some_and(|track| {
                track
                    .regions
                    .iter()
                    .any(|r| edges.iter().any(|&b| inside(r, b)))
            })
        }) {
            return;
        }
        self.edit();
        let tempo = self.project.tempo;
        self.selection = None;
        self.arrange.detail = None;
        for t in tracks {
            let Some(track) = self.project.tracks.get_mut(t) else {
                continue;
            };
            track.regions = track
                .regions
                .drain(..)
                .flat_map(|r| {
                    let mut from = r.start;
                    let mut pieces = Vec::with_capacity(3);
                    for beat in edges.iter().copied().filter(|&b| inside(&r, b)) {
                        pieces.push(resize(&r, from, beat, tempo));
                        from = beat;
                    }
                    if pieces.is_empty() {
                        pieces.push(r);
                    } else {
                        pieces.push(resize(&r, from, r.start + r.clip.beats, tempo));
                    }
                    pieces
                })
                .collect();
        }
    }

    pub fn arrange_move_allowed(&self, span: Span, dest: Point, offset: f64) -> bool {
        let first = *span.tracks().start();
        dest.beat >= 0.0
            && dest.beat + span.duration() <= MAX_BEAT
            && offset.abs() <= MAX_BEAT
            && span.tracks().all(|t| {
                let source = &self.project.tracks[t];
                self.project
                    .tracks
                    .get(dest.track + t - first)
                    .is_some_and(|target| {
                        target.instrument.is_some() == source.instrument.is_some()
                    })
            })
    }

    pub fn arrange_move(
        &mut self,
        span: Span,
        dest: Point,
        copy: bool,
        single: Option<(usize, usize)>,
    ) {
        let (start, end) = span.bounds();
        let first = *span.tracks().start();
        if !self.arrange_move_allowed(span, dest, dest.beat - start)
            || (dest.track == first && dest.beat == start)
        {
            return;
        }
        let tempo = self.project.tempo;
        let panes: Vec<Vec<Region>> = span
            .tracks()
            .map(|t| {
                self.project.tracks[t]
                    .regions
                    .iter()
                    .enumerate()
                    .filter(|(i, r)| {
                        single.map_or_else(
                            || overlap(r, start, end),
                            |(track, index)| t == track && *i == index,
                        )
                    })
                    .map(|(_, r)| {
                        let mut piece = resize(
                            r,
                            r.start.max(start),
                            (r.start + r.clip.beats).min(end),
                            tempo,
                        );
                        piece.start = dest.beat + piece.start - start;
                        piece
                    })
                    .collect()
            })
            .collect();
        if panes.iter().all(Vec::is_empty) {
            return;
        }
        self.edit();
        if !copy {
            if let Some((track, index)) = single {
                self.project.tracks[track].regions.remove(index);
            } else {
                for t in span.tracks() {
                    remove_time(&mut self.project.tracks[t], start, end, tempo);
                }
            }
        }
        self.selection = None;
        for (n, regions) in panes.into_iter().enumerate() {
            let t = dest.track + n;
            for region in regions {
                let index = overwrite(&mut self.project.tracks[t], region, tempo);
                if single.is_some() {
                    self.select(Selection::Region(t, index));
                }
            }
        }
        self.arrange.cursor = dest;
        self.track = dest.track;
        self.arrange.range = single.is_none().then_some(Span {
            anchor: dest,
            tip: Point {
                track: dest.track + span.tracks().count() - 1,
                beat: dest.beat + end - start,
            },
        });
    }

    pub fn arrange_set_breakpoint(
        &mut self,
        track: usize,
        parameter: Parameter,
        old: Option<usize>,
        point: Breakpoint,
    ) {
        let lane = self.project.lane(track, parameter);
        if old.is_none() && lane.len() >= 4096 {
            return;
        }
        if old
            .and_then(|i| lane.get(i))
            .is_some_and(|p| p.beat == point.beat && p.value == point.value)
        {
            return;
        }
        let baseline = if track == crate::effects::MASTER {
            self.project.master
        } else if parameter == Parameter::Gain {
            self.project.tracks[track].gain
        } else {
            self.project.tracks[track].pan
        };
        let anchor = lane.is_empty() && point.beat >= MIN_BEATS;
        self.edit();
        let lane = self.project.lane_mut(track, parameter);
        if anchor {
            lane.push(Breakpoint {
                beat: 0.0,
                value: baseline,
            });
        }
        if let Some(index) = old {
            lane.remove(index);
        }
        lane.retain(|p| (p.beat - point.beat).abs() >= MIN_BEATS);
        let index = lane.partition_point(|p| p.beat < point.beat);
        lane.insert(index, point);
    }

    pub fn arrange_ripple(&mut self, mode: Ripple, insert: Option<f64>) {
        let bounds = self.arrange_selected_span().map(Span::bounds);
        let (start, end) = match mode {
            Ripple::Insert => {
                let start = bounds.map_or(self.arrange.cursor.beat, |b| b.0);
                (start, start + insert.unwrap_or(4.0))
            }
            _ => match bounds {
                Some(bounds) => bounds,
                None => return,
            },
        };
        let length = end - start;
        if length < MIN_BEATS {
            return;
        }
        let pivot = if matches!(mode, Ripple::Duplicate) {
            end
        } else {
            start
        };
        let deleting = matches!(mode, Ripple::Delete);
        let latest = self
            .project
            .locators
            .iter()
            .map(|loc| loc.beat)
            .fold(self.project.end().max(pivot), f64::max);
        let lanes = self
            .project
            .automation
            .iter()
            .flat_map(|track| [&track.gain, &track.pan])
            .chain(
                self.project
                    .effects
                    .iter()
                    .flat_map(|effect| effect.automation.iter().map(|lane| &lane.points)),
            );
        let latest = lanes
            .clone()
            .filter_map(|lane| lane.last().map(|p| p.beat))
            .fold(latest, f64::max);
        let too_many = lanes.into_iter().any(|lane| {
            let copies = if matches!(mode, Ripple::Duplicate) {
                lane.iter()
                    .filter(|p| p.beat >= start && p.beat < end)
                    .count()
            } else {
                0
            };
            lane.len() + copies + 2 > 4096
        }) && !deleting;
        if too_many {
            self.status = "Time edit would exceed the automation point limit".into();
            return;
        }
        if !deleting && latest + length > MAX_BEAT {
            self.status = "This edit would extend past the end of the timeline".into();
            return;
        }
        self.edit();
        let tempo = self.project.tempo;
        for track in &mut self.project.tracks {
            let duplicates = if matches!(mode, Ripple::Duplicate) {
                track
                    .regions
                    .iter()
                    .filter(|r| overlap(r, start, end))
                    .map(|r| {
                        let mut r = resize(
                            r,
                            r.start.max(start),
                            (r.start + r.clip.beats).min(end),
                            tempo,
                        );
                        r.start += length;
                        r
                    })
                    .collect::<Vec<_>>()
            } else {
                Vec::new()
            };
            if deleting {
                remove_time(track, start, end, tempo);
                for r in &mut track.regions {
                    if r.start >= end {
                        r.start -= length;
                    }
                }
            } else {
                track.regions = track
                    .regions
                    .drain(..)
                    .flat_map(|mut r| {
                        if r.start >= pivot {
                            r.start += length;
                            return [Some(r), None];
                        }
                        let end = r.start + r.clip.beats;
                        if end - pivot < MIN_BEATS {
                            return [Some(r), None];
                        }
                        let mut right = resize(&r, pivot, end, tempo);
                        right.start += length;
                        [
                            (pivot - r.start >= MIN_BEATS)
                                .then(|| resize(&r, r.start, pivot, tempo)),
                            Some(right),
                        ]
                    })
                    .flatten()
                    .chain(duplicates)
                    .collect();
            }
        }
        let lanes =
            self.project
                .automation
                .iter_mut()
                .flat_map(|track| [&mut track.gain, &mut track.pan])
                .chain(
                    self.project.effects.iter_mut().flat_map(|effect| {
                        effect.automation.iter_mut().map(|lane| &mut lane.points)
                    }),
                );
        for lane in lanes {
            if lane.is_empty() {
                continue;
            }
            let first = envelope(lane, start).unwrap();
            let last = envelope(lane, end).unwrap();
            if deleting {
                lane.retain(|p| p.beat < start || p.beat >= end);
                for point in lane.iter_mut().filter(|p| p.beat >= end) {
                    point.beat -= length;
                }
                lane.push(Breakpoint {
                    beat: start,
                    value: last,
                });
                if start > MIN_BEATS {
                    lane.push(Breakpoint {
                        beat: start - MIN_BEATS,
                        value: first,
                    });
                }
            } else {
                let duplicate = matches!(mode, Ripple::Duplicate);
                let copies = if duplicate {
                    lane.iter()
                        .copied()
                        .filter(|p| p.beat >= start && p.beat < end)
                        .collect::<Vec<_>>()
                } else {
                    Vec::new()
                };
                let value = envelope(lane, pivot).unwrap();
                for point in lane.iter_mut().filter(|p| p.beat >= pivot) {
                    point.beat = (point.beat + length).min(MAX_BEAT);
                }
                lane.push(Breakpoint {
                    beat: pivot,
                    value: if duplicate { first } else { value },
                });
                lane.push(Breakpoint {
                    beat: pivot + length,
                    value,
                });
                lane.extend(copies.into_iter().map(|p| Breakpoint {
                    beat: p.beat + length,
                    value: p.value,
                }));
            }
            lane.sort_by(|a, b| a.beat.total_cmp(&b.beat));
            lane.dedup_by(|a, b| (a.beat - b.beat).abs() < 0.0000001);
        }

        if deleting {
            self.project
                .locators
                .retain(|loc| loc.beat < start || loc.beat >= end);
        }
        let relocate = |point: f64| {
            if deleting {
                if point >= end {
                    point - length
                } else {
                    point.min(start)
                }
            } else if point >= pivot {
                (point + length).min(MAX_BEAT)
            } else {
                point
            }
        };
        for loc in &mut self.project.locators {
            loc.beat = relocate(loc.beat);
        }
        let a = relocate(self.project.loop_start).min(MAX_BEAT - MIN_BEATS);
        let b = relocate(self.project.loop_end);
        self.project.loop_start = a;
        self.project.loop_end = b.max(a + MIN_BEATS);
        let point = Point {
            track: self.track,
            beat: pivot,
        };
        self.arrange_select(point, false);
        if !deleting {
            self.arrange.range = Some(Span {
                anchor: Point {
                    track: 0,
                    beat: pivot,
                },
                tip: Point {
                    track: self.project.tracks.len().saturating_sub(1),
                    beat: pivot + length,
                },
            });
        }
    }

    pub fn arrange_loop(&mut self) {
        let span = self.arrange_selected_span();
        self.edit();
        if let Some(span) = span {
            let (start, end) = span.bounds();
            self.project.loop_on = !self.project.loop_on
                || (start, end) != (self.project.loop_start, self.project.loop_end);
            self.project.loop_start = start;
            self.project.loop_end = end;
        } else {
            self.project.loop_on = !self.project.loop_on;
        }
    }

    pub(crate) fn select_loop_material(&mut self) {
        let Some(last) = self.project.tracks.len().checked_sub(1) else {
            return;
        };
        let start = self.project.loop_start;
        self.arrange_select(
            Point {
                track: self.track.min(last),
                beat: start,
            },
            false,
        );
        self.reference_focused = false;
        self.midi.focused = false;
        self.arrange.range = Some(Span {
            anchor: Point {
                track: 0,
                beat: start,
            },
            tip: Point {
                track: last,
                beat: self.project.loop_end,
            },
        });
        self.arrange.loop_focused = true;
    }

    pub(crate) fn set_loop_bounds(&mut self, start: f64, end: f64) {
        if (start, end) != (self.project.loop_start, self.project.loop_end) {
            self.edit();
            self.project.loop_start = start;
            self.project.loop_end = end;
        }
        self.select_loop_material();
    }

    fn loop_keys(&mut self, ctx: &Context) {
        let (start, end) = (self.project.loop_start, self.project.loop_end);
        let length = end - start;
        let step = self.arrange_step();
        let shift = |offset: f64| {
            let moved = (start + offset).clamp(0.0, MAX_BEAT - length);
            (moved, moved + length)
        };
        let resize = |size: f64| (start, start + size.clamp(MIN_BEATS, MAX_BEAT - start));
        let action = ctx.input_mut(|input| {
            let mods = input.modifiers;
            for (key, plain, command) in [
                (Key::ArrowLeft, shift(-step), resize(length - step)),
                (Key::ArrowRight, shift(step), resize(length + step)),
                (Key::ArrowUp, shift(-length), resize(length * 0.5)),
                (Key::ArrowDown, shift(length), resize(length * 2.0)),
            ] {
                if mods.matches_exact(Modifiers::NONE) && input.consume_key(Modifiers::NONE, key) {
                    return Some(plain);
                }
                if mods.matches_exact(Modifiers::COMMAND)
                    && input.consume_key(Modifiers::COMMAND, key)
                {
                    return Some(command);
                }
            }
            None
        });
        if let Some((start, end)) = action {
            self.set_loop_bounds(start, end);
            let width = f64::from(self.arrange.width / self.zoom);
            if start < self.origin || start > self.origin + width {
                self.origin = (start - width * 0.2).max(0.0);
            }
        }
    }

    pub fn arrange_fit(&mut self, span: Option<Span>) {
        let (start, end) = span.map_or((0.0, self.project.end().max(16.0)), Span::bounds);
        self.arrange.zoom_history.push((self.origin, self.zoom));
        if self.arrange.zoom_history.len() > 30 {
            self.arrange.zoom_history.remove(0);
        }
        let width = f64::from(self.arrange.width) * 0.96;
        self.zoom = (width / (end - start).max(0.25)) as f32;
        self.zoom = self.zoom.clamp(0.25, 480.0);
        self.origin = (start
            - (f64::from(self.arrange.width) / f64::from(self.zoom) - (end - start)) * 0.5)
            .max(0.0);
        self.arrange.follow_paused = true;
    }

    pub fn arrange_zoom(&mut self, factor: f32, anchor: f32) {
        let beat = self.origin + f64::from(anchor / self.zoom);
        self.zoom = (self.zoom * factor).clamp(0.25, 480.0);
        self.origin = (beat - f64::from(anchor / self.zoom)).max(0.0);
        self.arrange.follow_paused = true;
    }

    pub fn arrange_add_locator(&mut self, beat: f64) {
        if self.project.locators.len() >= 256
            || self
                .project
                .locators
                .iter()
                .any(|loc| (loc.beat - beat).abs() < MIN_BEATS)
        {
            return;
        }
        self.edit();
        let name = format!("Locator {}", self.project.locators.len() + 1);
        self.project.locators.push(Locator { name, beat });
    }

    pub(crate) fn begin_playhead_drag(&mut self, beat: f64) {
        if !self.is_recording() {
            self.arrange.seek_preview = Some(beat.clamp(0.0, MAX_BEAT - 0.001));
            self.command(Command::HoldPlayhead);
        }
    }

    pub(crate) fn end_playhead_drag(&mut self, commit: bool, launch: bool) {
        if let Some(beat) = self.arrange.seek_preview.take() {
            self.arrange_seek(commit.then_some(beat));
            if commit && launch && !self.playing() && !self.is_recording() {
                self.command(Command::Play);
            }
        }
    }

    pub(crate) fn arrange_seek(&mut self, beat: Option<f64>) {
        if !self.is_recording() {
            if let Some(beat) = beat {
                self.arrange_select(
                    Point {
                        track: self.track,
                        beat,
                    },
                    false,
                );
            }
            self.command(Command::ReleasePlayhead(beat));
        }
        self.arrange.follow_paused = true;
    }

    pub(crate) fn arrange_play_start(&self) -> f64 {
        self.arrange
            .range
            .map_or(self.arrange.cursor.beat, |span| span.bounds().0)
    }

    pub fn transport_play(&mut self, mods: Modifiers) {
        if self.is_recording() {
            return;
        }
        if mods.shift {
            self.arrange_play(None);
        } else if mods.command || mods.ctrl {
            if self.view == crate::app::View::Arrangement {
                let start = self.arrange_play_start();
                if let Some(span) = self
                    .arrange
                    .range
                    .filter(|span| span.duration() >= MIN_BEATS)
                {
                    let (a, b) = span.bounds();
                    self.arrange.follow_paused = false;
                    self.command(Command::PlayTo(a, b));
                } else {
                    self.arrange_play(Some(start));
                }
            } else {
                self.command(Command::Play);
            }
        } else if self.view == crate::app::View::Arrangement {
            self.arrange_play(Some(self.arrange_play_start()));
        } else {
            self.command(Command::Play);
        }
    }

    pub fn arrange_play(&mut self, from: Option<f64>) {
        if !self.is_recording() {
            if let Some(beat) = from {
                self.command(Command::Seek(beat));
            }
            self.arrange.follow_paused = false;
        }
        self.command(Command::Play);
    }

    pub fn arrange_fades_from_selection(&mut self) {
        let Some(span) = self
            .arrange
            .range
            .filter(|span| span.duration() >= MIN_BEATS)
        else {
            self.status = "Select a time range crossing the edge of an audio clip".into();
            return;
        };
        let (start, end) = span.bounds();
        let mut changes = Vec::new();
        for track in span.tracks() {
            let Some(lane) = self.project.tracks.get(track) else {
                continue;
            };
            for (index, region) in lane.regions.iter().enumerate() {
                let clip = &region.clip;
                if !matches!(clip.source, Source::Audio { .. }) {
                    continue;
                }
                let clip_end = region.start + clip.beats;
                let unit = clip.unit(self.project.tempo);
                let duration = clip.beats * unit;
                let edit = if start <= region.start + MIN_BEATS
                    && end > region.start + MIN_BEATS
                    && end < clip_end - MIN_BEATS
                {
                    FadeEdit {
                        edge: Edge::Left,
                        control: FadeControl::Length,
                        value: ((end - region.start) * unit)
                            .min((duration - clip.fade_right()).max(0.0)),
                    }
                } else if end >= clip_end - MIN_BEATS
                    && start > region.start + MIN_BEATS
                    && start < clip_end - MIN_BEATS
                {
                    FadeEdit {
                        edge: Edge::Right,
                        control: FadeControl::Length,
                        value: ((clip_end - start) * unit)
                            .min((duration - clip.fade_left()).max(0.0)),
                    }
                } else {
                    continue;
                };
                let mut updated = clip.clone();
                if edit.apply(&mut updated) {
                    changes.push((track, index, updated));
                }
            }
        }
        if changes.is_empty() {
            self.status = "Select a time range crossing the edge of an audio clip".into();
            return;
        }
        self.edit();
        for (track, index, clip) in changes {
            self.project.tracks[track].regions[index].clip = clip;
        }
        self.status = "Created clip fades".into();
    }

    pub fn arrange_keys(&mut self, ctx: &Context) {
        let key = |mods, key| {
            ctx.input_mut(|input| {
                input.modifiers.matches_exact(mods) && input.consume_key(mods, key)
            })
        };
        let plain = |k| key(Modifiers::NONE, k);
        let cmd = |k| key(Modifiers::COMMAND, k);
        if key(Modifiers::COMMAND | Modifiers::ALT, Key::F) {
            self.arrange_fades_from_selection();
        }
        if plain(Key::Escape) {
            if self.arrange.drag.take().is_some() {
                self.arrange.preview = None;
                self.end_playhead_drag(false, false);
            } else {
                self.arrange.range = None;
                self.selection = None;
                self.arrange.loop_focused = false;
            }
        }
        let shift_cmd = |k| key(Modifiers::COMMAND | Modifiers::SHIFT, k);
        if shift_cmd(Key::L) {
            self.select_loop_material();
        }
        if cmd(Key::F10) {
            let start = self
                .arrange
                .cursor
                .beat
                .clamp(0.0, self.project.loop_end - MIN_BEATS);
            self.set_loop_bounds(start, self.project.loop_end);
        }
        if cmd(Key::F11) {
            let end = self
                .arrange
                .cursor
                .beat
                .clamp(self.project.loop_start + MIN_BEATS, MAX_BEAT);
            self.set_loop_bounds(self.project.loop_start, end);
        }
        if self.arrange.loop_focused {
            self.loop_keys(ctx);
        }
        if shift_cmd(Key::Delete) {
            self.arrange_ripple(Ripple::Delete, None);
        }
        if shift_cmd(Key::D) {
            self.arrange_ripple(Ripple::Duplicate, None);
        }
        if cmd(Key::I) {
            self.arrange.silence = Some(self.arrange_selected_span().map_or(4.0, Span::duration));
        }
        if plain(Key::Num0) {
            self.arrange_toggle_clips();
        }
        if shift_cmd(Key::Space) {
            self.arrange_select(
                Point {
                    track: self.track,
                    beat: self.beat(),
                },
                false,
            );
        }
        let end = plain(Key::End);
        if end || plain(Key::Home) {
            let beat = if end { self.project.end() } else { 0.0 };
            self.arrange_select(
                Point {
                    track: self.track,
                    beat,
                },
                false,
            );
            let width = f64::from(self.arrange.width / self.zoom);
            self.origin = (beat - 0.9 * width).max(0.0);
            self.arrange.follow_paused = true;
        }
        if cmd(Key::J) {
            self.arrange_consolidate();
        }
        if shift_cmd(Key::J) {
            self.open_bounce(false);
        }
        if key(Modifiers::COMMAND | Modifiers::ALT, Key::J) {
            self.open_bounce(true);
        }
        if cmd(Key::R) {
            if let Some(selection) = self.arrange.detail {
                self.select(selection);
            }
            self.arrange.rename = true;
        }
        if shift_cmd(Key::F) {
            self.arrange.follow = !self.arrange.follow;
            self.arrange.follow_paused = false;
        }
        if cmd(Key::Num3) {
            self.arrange.triplets = !self.arrange.triplets;
        }
        if cmd(Key::Num5) {
            self.arrange.grid = if self.arrange.grid == Grid::Adaptive {
                Grid::Fixed(self.arrange.grid.step(self.zoom).clamp(0.0625, 4.0))
            } else {
                Grid::Adaptive
            };
        }
        let (copy, cut, paste) = ctx.input(|input| (
            input.events.iter().any(|e| matches!(e, eframe::egui::Event::Copy)),
            input.events.iter().any(|e| matches!(e, eframe::egui::Event::Cut)),
            input.events.iter().any(|e| matches!(e, eframe::egui::Event::Paste(s) if s == "Nouregen Arrangement selection"))
        ));
        if copy || cmd(Key::C) {
            self.arrange_system_copy(ctx, false);
        }
        if cut || cmd(Key::X) {
            self.arrange_system_copy(ctx, true);
        }
        if paste || cmd(Key::V) {
            self.arrange_paste();
        }
        if cmd(Key::D) {
            self.arrange_duplicate();
        }
        if plain(Key::Delete) || plain(Key::Backspace) {
            self.arrange_delete();
        }
        if cmd(Key::E) || key(Modifiers::COMMAND | Modifiers::SHIFT, Key::E) {
            self.arrange_split();
        }
        if cmd(Key::L) {
            self.arrange_loop();
        }
        if cmd(Key::Num4) {
            self.arrange.grid = if self.arrange.grid == Grid::Off {
                Grid::Adaptive
            } else {
                Grid::Off
            };
        }
        for (k, factor) in [(Key::Num1, 0.5), (Key::Num2, 2.0)] {
            if cmd(k) {
                self.arrange.grid =
                    Grid::Fixed((self.arrange.grid.step(self.zoom) * factor).clamp(0.0625, 4.0));
            }
        }
        if plain(Key::A) {
            self.arrange.automation = !self.arrange.automation;
        }
        if plain(Key::Z) {
            self.arrange_fit(self.arrange_selected_span());
        }
        if plain(Key::X)
            && let Some((origin, zoom)) = self.arrange.zoom_history.pop()
        {
            self.origin = origin;
            self.zoom = zoom;
        }
        if plain(Key::W) {
            self.arrange_fit(None);
        }
        if plain(Key::H) {
            self.arrange.fit_height = !self.arrange.fit_height;
            self.arrange.y = 0.0;
        }
        let target = self
            .arrange_selected_span()
            .map_or(self.arrange.cursor.beat, |span| span.bounds().0);
        let anchor = ((target - self.origin) as f32 * self.zoom).clamp(0.0, self.arrange.width);
        if plain(Key::Plus)
            || plain(Key::Equals)
            || key(Modifiers::SHIFT, Key::Plus)
            || key(Modifiers::SHIFT, Key::Equals)
        {
            self.arrange_zoom(1.35, anchor);
        }
        if plain(Key::Minus) {
            self.arrange_zoom(1.0 / 1.35, anchor);
        }
        let fold = plain(Key::U);
        let fold_all = key(Modifiers::ALT, Key::U);
        if fold || fold_all {
            self.arrange.fit_height = false;
            let toggle = |h: &mut f32| {
                *h = if *h >= 47.0 {
                    FOLDED_ROW_HEIGHT
                } else {
                    ROW_HEIGHT
                }
            };
            if fold_all || self.device_master {
                let height = if self.arrange.master_height >= MASTER_CONTROLS_MIN_HEIGHT {
                    FOLDED_ROW_HEIGHT
                } else {
                    ROW_HEIGHT
                };
                self.arrange_set_master_height(height);
            }
            if fold_all {
                self.arrange.heights.iter_mut().for_each(toggle);
            } else if !self.device_master {
                let rows = self
                    .arrange
                    .range
                    .map_or(self.track..=self.track, Span::tracks);
                for t in rows {
                    if let Some(h) = self.arrange.heights.get_mut(t) {
                        toggle(h);
                    }
                }
            }
        }
        if self.project.tracks.is_empty() || self.arrange.loop_focused {
            return;
        }
        for (key_code, direction) in [(Key::ArrowLeft, -1.0), (Key::ArrowRight, 1.0)] {
            if cmd(key_code) {
                let beat = self.arrange.cursor.beat;
                let track = self.arrange.cursor.track.min(self.project.tracks.len() - 1);
                let candidates = self.project.tracks[track]
                    .regions
                    .iter()
                    .flat_map(|r| [r.start, r.start + r.clip.beats])
                    .chain(self.project.locators.iter().map(|loc| loc.beat));
                let next = candidates
                    .filter(|b| (*b - beat) * direction > MIN_BEATS)
                    .min_by(|a, b| ((a - beat) * direction).total_cmp(&((b - beat) * direction)));
                if let Some(beat) = next {
                    self.arrange_select(Point { track, beat }, false);
                    let width = f64::from(self.arrange.width / self.zoom);
                    if !(self.origin..=self.origin + width).contains(&beat) {
                        self.origin = (beat - width * 0.2).max(0.0);
                    }
                }
            }
        }
        for (k, x, y) in [
            (Key::ArrowLeft, -1.0, 0),
            (Key::ArrowRight, 1.0, 0),
            (Key::ArrowUp, 0.0, -1),
            (Key::ArrowDown, 0.0, 1),
        ] {
            let extend = key(Modifiers::SHIFT, k);
            if extend || plain(k) {
                if x != 0.0
                    && !extend
                    && let Some(span) = self.arrange_selected_span()
                {
                    let dest = Point {
                        track: *span.tracks().start(),
                        beat: span.bounds().0 + x * self.arrange_step(),
                    };
                    let single = self
                        .arrange
                        .range
                        .is_none()
                        .then_some(self.selection)
                        .flatten()
                        .and_then(|s| {
                            if let Selection::Region(t, r) = s {
                                Some((t, r))
                            } else {
                                None
                            }
                        });
                    self.arrange_move(span, dest, false, single);
                    continue;
                }
                let mut point = self.arrange.cursor;
                point.beat = (point.beat + x * self.arrange_step()).clamp(0.0, MAX_BEAT);
                point.track = point
                    .track
                    .saturating_add_signed(y)
                    .min(self.project.tracks.len() - 1);
                self.arrange_select(point, extend);
                self.arrange.reveal_track = Some(point.track);
                let width = f64::from(self.arrange.width / self.zoom);
                if point.beat < self.origin {
                    self.origin = point.beat;
                }
                if point.beat > self.origin + width {
                    self.origin = (point.beat - width * 0.8).max(0.0);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Project;

    #[test]
    fn consolidation_keeps_midi_and_audio_lanes_and_renders_gaps() {
        let project = Project::demo();
        let span = Span {
            anchor: Point {
                track: 3,
                beat: 6.0,
            },
            tip: Point {
                track: 4,
                beat: 10.0,
            },
        };
        let regions = consolidate(&project, span).unwrap();
        assert_eq!(regions.len(), 2);
        let Source::Midi(notes) = &regions[0].1.clip.source else {
            panic!("Expected MIDI")
        };
        assert!(
            notes
                .iter()
                .all(|n| n.beat >= 2.0 && n.beat + n.length <= 4.0)
        );
        let Source::Audio { frames, .. } = &regions[1].1.clip.source else {
            panic!("Expected audio")
        };
        assert!(frames.iter().any(|&pair| pair != [0.0; 2]));
        assert!(frames.iter().rev().take(1024).all(|&pair| pair == [0.0; 2]));
    }

    #[test]
    fn ripple_delete_moves_other_tracks_locators_and_retains_the_source_tail() {
        let mut app = Workstation::with_project(Project::demo(), None, String::new());
        app.arrange.range = Some(Span {
            anchor: Point {
                track: 0,
                beat: 2.0,
            },
            tip: Point {
                track: 0,
                beat: 6.0,
            },
        });
        app.arrange_ripple(Ripple::Delete, None);
        let audio = &app.project.tracks[4].regions;
        let tail = audio.iter().find(|r| r.start == 2.0).unwrap();
        assert!((tail.clip.offset - 6.0 * 60.0 / 112.0).abs() < 0.00001);
        assert_eq!(tail.clip.beats, 2.0);
        assert!(audio.iter().any(|r| r.start == 20.0));
        assert_eq!(app.project.locators[1].beat, 4.0);
        assert!(app.project.validate());
        app.undo(false);
        assert_eq!(app.project.locators[1].beat, 8.0);
        assert_eq!(app.project.tracks[4].regions[0].clip.beats, 8.0);
    }

    #[test]
    fn incompatible_destination_cannot_change_the_arrangement() {
        let mut app = Workstation::with_project(Project::demo(), None, String::new());
        let span = app.arrange_selected_span().unwrap();
        app.arrange_move(
            span,
            Point {
                track: 4,
                beat: 12.0,
            },
            false,
            Some((0, 0)),
        );
        assert!(!app.dirty);
        assert_eq!(app.project.tracks[0].regions[0].clip.name, "Four on floor");
        assert_eq!(app.project.tracks[4].regions.len(), 3);
    }
}
