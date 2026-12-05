use crate::{
    app::{Selection, Workstation},
    engine::Command,
    project::{Instrument, MIN_BEATS, MusicalKey, Note, Source},
};
use eframe::egui::{Context, Event, Key, Modifiers, Pos2, Rect};

#[derive(Clone, Copy)]
pub(crate) enum EditMode {
    Move,
    ResizeStart,
    ResizeEnd,
    Velocity,
    Marquee,
    Draw,
}

pub(crate) struct NoteDrag {
    pub origin: Pos2,
    pub mode: EditMode,
    pub indices: Vec<usize>,
    pub notes: Vec<Note>,
    pub copy: bool,
}

pub(crate) struct MidiEditor {
    pub active: Option<Selection>,
    pub bounds: Option<Rect>,
    pub focused: bool,
    pub picked: Vec<usize>,
    pub edit: Option<NoteDrag>,
    pub preview: Option<Vec<Note>>,
    pub marquee: Option<Rect>,
    pub zoom: f64,
    pub zoom_back: Option<(f64, f64)>,
    pub cursor: f64,
    pub step: f64,
    pub snap: bool,
    pub draw: bool,
    pub velocity_lane: bool,
    pub fold: bool,
    pub fold_scale: bool,
    pub fit_pitch: bool,
    pub audition: bool,
    pub quantize_open: bool,
    pub quantize: Quantize,
    pub notes_inspector: bool,
    pub transpose: i16,
    clipboard: Vec<Note>,
}

impl Default for MidiEditor {
    fn default() -> Self {
        Self {
            active: None,
            bounds: None,
            focused: false,
            picked: Vec::new(),
            edit: None,
            preview: None,
            marquee: None,
            zoom: 1.0,
            zoom_back: None,
            cursor: 0.0,
            step: 0.25,
            snap: true,
            draw: false,
            velocity_lane: false,
            fold: false,
            fold_scale: false,
            fit_pitch: true,
            audition: true,
            quantize_open: false,
            quantize: Quantize::default(),
            notes_inspector: false,
            transpose: 0,
            clipboard: Vec::new(),
        }
    }
}

impl MidiEditor {
    pub fn toggle_fold(&mut self) {
        self.fold = !self.fold;
        if self.fold {
            self.fold_scale = false;
        }
    }

    pub fn toggle_scale_fold(&mut self) {
        self.fold_scale = !self.fold_scale;
        self.fold = false;
        self.fit_pitch = true;
    }

    pub fn bind(&mut self, selection: Selection) {
        if self.active != Some(selection) {
            self.active = Some(selection);
            self.picked.clear();
            self.edit = None;
            self.preview = None;
            self.marquee = None;
            self.zoom = 1.0;
            self.zoom_back = None;
            self.cursor = 0.0;
            self.fit_pitch = true;
            self.quantize_open = false;
        }
    }

    pub fn snap_value(&self, value: f64, bypass: bool) -> f64 {
        if self.snap && !bypass {
            (value / self.step).round() * self.step
        } else {
            value
        }
    }

    pub fn pick(&mut self, index: usize, add: bool) {
        if add {
            if let Some(at) = self.picked.iter().position(|&i| i == index) {
                self.picked.remove(at);
            } else {
                self.picked.push(index);
            }
        } else if !self.picked.contains(&index) {
            self.picked.clear();
            self.picked.push(index);
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Quantize {
    pub grid: Option<f64>,
    pub amount: f64,
    pub starts: bool,
    pub ends: bool,
}

impl Default for Quantize {
    fn default() -> Self {
        Self {
            grid: None,
            amount: 100.0,
            starts: true,
            ends: false,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum NoteTransform {
    Join,
    Legato,
    Reverse,
    Invert,
}

impl Workstation {
    pub(crate) fn midi_clip_window(&mut self, selection: Selection, start: f64, length: f64) {
        use crate::project::MAX_BEAT;
        let remaining = match selection {
            Selection::Region(track, region) => {
                MAX_BEAT - self.project.tracks[track].regions[region].start
            }
            Selection::Slot(..) => MAX_BEAT,
        };
        let length = length.clamp(MIN_BEATS, remaining.max(MIN_BEATS));
        let start = start.clamp(0.0, MAX_BEAT * 1.5);
        if !self.clip(selection).is_some_and(|clip| {
            matches!(clip.source, Source::Midi(_)) && (clip.offset != start || clip.beats != length)
        }) {
            return;
        }
        self.gesture();
        if let Some(clip) = self.clip_mut(selection) {
            clip.offset = start;
            clip.beats = length;
        }
    }

    pub(crate) fn midi_crop(&mut self, selection: Selection) {
        let Some(clip) = self.clip(selection) else {
            return;
        };
        let Source::Midi(notes) = &clip.source else {
            return;
        };
        let (offset, end) = (clip.offset, clip.offset + clip.beats);
        let kept: Vec<_> = notes
            .iter()
            .filter_map(|note| {
                let start = note.beat.max(offset);
                let length = (note.beat + note.length).min(end) - start;
                (length >= MIN_BEATS).then(|| Note {
                    beat: start - offset,
                    length,
                    ..note.clone()
                })
            })
            .collect();
        if offset != 0.0 || *notes != kept {
            self.edit();
            let clip = self.clip_mut(selection).unwrap();
            clip.offset = 0.0;
            clip.source = Source::Midi(kept);
            self.midi.picked.clear();
        }
    }

    pub(crate) fn midi_adjust_notes(
        &mut self,
        selection: Selection,
        transpose: i16,
        velocity: Option<u8>,
    ) {
        let Some(clip) = self.clip(selection) else {
            return;
        };
        let Source::Midi(notes) = &clip.source else {
            return;
        };
        let indices: Vec<_> = notes
            .iter()
            .enumerate()
            .filter_map(|(index, note)| {
                (note.beat < clip.offset + clip.beats
                    && note.beat + note.length > clip.offset
                    && self
                        .midi_scale()
                        .is_none_or(|key| key.contains_pitch(note.pitch))
                    && (self.midi.picked.is_empty() || self.midi.picked.contains(&index)))
                .then_some(index)
            })
            .collect();
        if indices.is_empty() {
            return;
        }
        let (_, transpose) = limit_movement(
            notes,
            &indices,
            clip.offset,
            clip.offset + clip.beats,
            0.0,
            transpose,
        );
        let mut edited = notes.clone();
        for index in indices {
            let note = &mut edited[index];
            note.pitch = (i16::from(note.pitch) + transpose) as u8;
            if let Some(velocity) = velocity {
                note.velocity = f32::from(velocity) / 127.0;
            }
        }
        self.midi_commit(selection, edited);
    }

    pub(crate) fn midi_audition(&mut self, track: usize, pitch: u8, velocity: f32) {
        if self.midi.audition {
            let instrument = self.project.tracks[track]
                .instrument
                .unwrap_or(Instrument::Keys);
            self.command(Command::PreviewNote(instrument, pitch, velocity));
        }
    }

    pub(crate) fn midi_quantize(&mut self, selection: Selection) {
        let Some(clip) = self.clip(selection) else {
            return;
        };
        let Source::Midi(notes) = &clip.source else {
            return;
        };
        let config = self.midi.quantize;
        let grid = config.grid.unwrap_or(self.midi.step);
        let end = clip.offset + clip.beats;
        let snap = |beat: f64| {
            let local = beat - clip.offset;
            beat + ((local / grid).round() * grid - local) * config.amount / 100.0
        };
        let mut edited = notes.clone();
        let mut changed = false;
        let scale = self.midi_scale();
        for (i, note) in edited.iter_mut().enumerate() {
            if note.beat >= end
                || note.beat + note.length <= clip.offset
                || scale.is_some_and(|key| !key.contains_pitch(note.pitch))
                || !self.midi.picked.is_empty() && !self.midi.picked.contains(&i)
            {
                continue;
            }
            let original_end = note.beat + note.length;
            let start = if config.starts && note.beat >= clip.offset {
                snap(note.beat).clamp(clip.offset, (end - MIN_BEATS).max(clip.offset))
            } else {
                note.beat
            };
            let finish = if config.ends && original_end <= end {
                snap(original_end).clamp(start + MIN_BEATS, end.max(start + MIN_BEATS))
            } else {
                start + note.length
            };
            if (start - note.beat).abs() > 1e-8 || (finish - original_end).abs() > 1e-8 {
                note.beat = start;
                note.length = finish - start;
                changed = true;
            }
        }
        if changed {
            self.midi_commit(selection, edited);
        }
    }

    pub(crate) fn midi_split_at_cursor(&mut self, selection: Selection) {
        let Some(clip) = self.clip(selection) else {
            return;
        };
        let Source::Midi(notes) = &clip.source else {
            return;
        };
        let at = clip.offset + self.midi.cursor;
        if at <= clip.offset || at >= clip.offset + clip.beats {
            return;
        }
        let mut edited = notes.clone();
        let mut right_halves = Vec::new();
        for &index in &self.midi.picked {
            if edited.len() + right_halves.len() >= 4096 {
                break;
            }
            let Some(note) = edited.get_mut(index) else {
                continue;
            };
            let end = note.beat + note.length;
            if at - note.beat >= MIN_BEATS && end - at >= MIN_BEATS {
                right_halves.push(Note {
                    beat: at,
                    length: end - at,
                    ..note.clone()
                });
                note.length = at - note.beat;
            }
        }
        if !right_halves.is_empty() {
            self.midi
                .picked
                .extend(edited.len()..edited.len() + right_halves.len());
            edited.extend(right_halves);
            self.midi_commit(selection, edited);
        }
    }

    pub(crate) fn midi_transform(&mut self, selection: Selection, action: NoteTransform) {
        let Some(clip) = self.clip(selection) else {
            return;
        };
        let Source::Midi(notes) = &clip.source else {
            return;
        };
        let start = clip.offset;
        let end = start + clip.beats;
        let mut indices: Vec<_> = self
            .midi
            .picked
            .iter()
            .copied()
            .filter(|&i| {
                notes
                    .get(i)
                    .is_some_and(|note| note.beat >= start && note.beat < end)
            })
            .collect();
        if indices.len() < 2 {
            return;
        }
        indices.sort_by(|&a, &b| notes[a].beat.total_cmp(&notes[b].beat));
        let mut edited = notes.clone();
        let mut removed = Vec::new();
        match action {
            NoteTransform::Reverse => {
                let left = notes[indices[0]].beat;
                let right = indices
                    .iter()
                    .map(|&i| (notes[i].beat + notes[i].length).min(end))
                    .fold(left, f64::max);
                for &i in &indices {
                    let note = &mut edited[i];
                    note.length = note.length.min(end - note.beat);
                    note.beat = left + right - (note.beat + note.length);
                }
            }
            NoteTransform::Invert => {
                let mut pitches = indices.iter().map(|&i| notes[i].pitch);
                let first = pitches.next().unwrap();
                let (low, high) = pitches.fold((first, first), |(low, high), pitch| {
                    (low.min(pitch), high.max(pitch))
                });
                for &i in &indices {
                    edited[i].pitch = low + (high - notes[i].pitch);
                }
            }
            NoteTransform::Legato => {
                for &i in &indices {
                    if let Some(next) = indices
                        .iter()
                        .map(|&j| notes[j].beat)
                        .find(|&beat| beat > notes[i].beat + MIN_BEATS)
                    {
                        edited[i].length = next - notes[i].beat;
                    }
                }
            }
            NoteTransform::Join => {
                let mut roots = [None; 128];
                for &i in &indices {
                    let note = &notes[i];
                    let root: &mut Option<usize> = &mut roots[usize::from(note.pitch)];
                    if let Some(first) = *root {
                        edited[first].length = edited[first]
                            .length
                            .max(note.beat + note.length - notes[first].beat);
                        removed.push(i);
                    } else {
                        *root = Some(i);
                    }
                }
            }
        }
        if removed.is_empty()
            && edited
                .iter()
                .zip(notes)
                .all(|(a, b)| a.beat == b.beat && a.pitch == b.pitch && a.length == b.length)
        {
            return;
        }
        if !removed.is_empty() {
            self.midi.picked.clear();
            edited = edited
                .into_iter()
                .enumerate()
                .filter_map(|(i, note)| {
                    if removed.contains(&i) {
                        None
                    } else {
                        Some((i, note))
                    }
                })
                .enumerate()
                .map(|(new, (old, note))| {
                    if indices.contains(&old) {
                        self.midi.picked.push(new);
                    }
                    note
                })
                .collect();
        }
        self.midi_commit(selection, edited);
    }
    pub(crate) fn midi_scale(&self) -> Option<MusicalKey> {
        self.project.key.filter(|_| self.midi.fold_scale)
    }

    pub(crate) fn prune_midi_scale_selection(&mut self, selection: Selection) {
        let Some(scale) = self.midi_scale() else {
            return;
        };
        if self.midi.picked.is_empty() {
            return;
        }
        let mut picked = std::mem::take(&mut self.midi.picked);
        if let Some(Source::Midi(notes)) = self.clip(selection).map(|clip| &clip.source) {
            picked.retain(|&i| {
                notes
                    .get(i)
                    .is_some_and(|note| scale.contains_pitch(note.pitch))
            });
        }
        self.midi.picked = picked;
    }

    pub(crate) fn midi_keys(&mut self, ctx: &Context, selection: Selection) {
        self.prune_midi_scale_selection(selection);
        if !self.midi.focused || ctx.wants_keyboard_input() {
            return;
        }
        let Some(clip) = self.clip(selection) else {
            return;
        };
        let Source::Midi(notes) = &clip.source else {
            return;
        };
        let notes = notes.clone();
        let offset = clip.offset;
        let beats = clip.beats;
        let end = offset + beats;
        let key = |mods, key| {
            ctx.input_mut(|i| i.modifiers.matches_exact(mods) && i.consume_key(mods, key))
        };
        let cmd = |k| key(Modifiers::COMMAND, k);
        let plain = |k| key(Modifiers::NONE, k);
        if plain(Key::Escape) {
            if self.midi.edit.take().is_some() {
                self.midi.preview = None;
                self.midi.marquee = None;
            } else {
                self.midi.picked.clear();
            }
        }
        if plain(Key::B) {
            self.midi.draw = !self.midi.draw;
        }
        if plain(Key::F) {
            self.midi.toggle_fold();
        }
        if self.project.key.is_some() && !eframe::egui::Popup::is_any_open(ctx) && plain(Key::G) {
            self.midi.toggle_scale_fold();
            self.prune_midi_scale_selection(selection);
        }
        let scale = self.midi_scale();
        let active = || {
            notes
                .iter()
                .enumerate()
                .filter(|(_, n)| {
                    n.beat < end
                        && n.beat + n.length > offset
                        && scale.is_none_or(|key| key.contains_pitch(n.pitch))
                })
                .map(|(i, _)| i)
        };
        if plain(Key::W) {
            self.midi.zoom = 1.0;
            self.note_origin = 0.0;
        }
        if plain(Key::Z) {
            let picked = self.midi.picked.iter().filter_map(|&i| notes.get(i));
            let from = picked
                .clone()
                .map(|n| n.beat - offset)
                .fold(f64::INFINITY, f64::min);
            let end = picked
                .map(|n| n.beat + n.length - offset)
                .fold(0.0, f64::max);
            if from.is_finite() && end > from {
                self.midi.zoom_back = Some((self.note_origin, self.midi.zoom));
                self.note_origin = (from - (end - from) * 0.03).max(0.0);
                self.midi.zoom = ((beats / (end - from).max(0.125)) * 0.94).max(1.0);
            }
        }
        if plain(Key::X)
            && let Some((left, zoom)) = self.midi.zoom_back.take()
        {
            self.note_origin = left;
            self.midi.zoom = zoom;
        }
        if plain(Key::H) {
            self.midi.fit_pitch = true;
        }
        if plain(Key::Home) {
            self.note_origin = 0.0;
            self.midi.cursor = 0.0;
        }
        if plain(Key::End) {
            self.note_origin = end - offset;
            self.midi.cursor = end - offset;
        }
        for (key_code, direction) in [(Key::PageUp, 1.0), (Key::PageDown, -1.0)] {
            if plain(key_code) {
                self.midi.fit_pitch = false;
                self.pitch_shift = self.pitch_shift.saturating_add((direction * 12.0) as i16);
            } else if key(Modifiers::SHIFT, key_code) {
                self.midi.fit_pitch = false;
                self.pitch_shift = self.pitch_shift.saturating_add((direction * 3.0) as i16);
            } else if cmd(key_code) {
                self.note_origin -= direction * beats / self.midi.zoom;
            }
        }
        if cmd(Key::Num1) {
            self.midi.step = (self.midi.step * 0.5).max(0.0625);
        }
        if cmd(Key::Num2) {
            self.midi.step = (self.midi.step * 2.0).min(4.0);
        }
        if cmd(Key::Num3) {
            self.midi.step = if self.midi.step == 1.0 / 6.0 {
                0.25
            } else {
                1.0 / 6.0
            };
        }
        if cmd(Key::Num4) {
            self.midi.snap = !self.midi.snap;
        }
        if key(Modifiers::COMMAND | Modifiers::SHIFT, Key::A) {
            self.midi.picked = active().filter(|i| !self.midi.picked.contains(i)).collect();
        } else if cmd(Key::A) {
            self.midi.picked = active().collect();
        }
        self.midi.picked.retain(|&i| i < notes.len());
        if key(Modifiers::COMMAND | Modifiers::SHIFT, Key::U) {
            self.midi.quantize_open = !self.midi.quantize_open;
            return;
        }
        if cmd(Key::U) {
            self.midi_quantize(selection);
            return;
        }
        if cmd(Key::J) {
            self.midi_transform(selection, NoteTransform::Join);
            return;
        }
        let (copy, cut, paste) = ctx.input(|i| {
            (
                i.events.iter().any(|e| matches!(e, Event::Copy)),
                i.events.iter().any(|e| matches!(e, Event::Cut)),
                i.events
                    .iter()
                    .any(|e| matches!(e, Event::Paste(text) if text == "Nouregen MIDI notes")),
            )
        });
        let cut = cut || cmd(Key::X);
        if (copy || cut || cmd(Key::C)) && !self.midi.picked.is_empty() {
            self.midi.clipboard = self.midi.picked.iter().map(|&i| notes[i].clone()).collect();
            let anchor = self
                .midi
                .clipboard
                .iter()
                .map(|n| n.beat)
                .fold(f64::INFINITY, f64::min);
            for n in &mut self.midi.clipboard {
                n.beat -= anchor;
            }
            ctx.copy_text("Nouregen MIDI notes".into());
        }
        if (cut || plain(Key::Delete) || plain(Key::Backspace)) && !self.midi.picked.is_empty() {
            let edited = notes
                .into_iter()
                .enumerate()
                .filter_map(|(i, n)| (!self.midi.picked.contains(&i)).then_some(n))
                .collect();
            self.midi_commit(selection, edited);
            self.midi.picked.clear();
            return;
        }
        let mut edited = notes.clone();
        if paste || cmd(Key::V) {
            let start = self.midi.cursor + offset;
            let begin = edited.len();
            for note in &self.midi.clipboard {
                let at = start + note.beat;
                if end - at >= crate::project::MIN_BEATS && edited.len() < 4096 {
                    edited.push(Note {
                        beat: at,
                        length: note.length.min(end - at),
                        ..note.clone()
                    });
                }
            }
            if edited.len() > begin {
                self.midi.picked = (begin..edited.len()).collect();
                self.midi_commit(selection, edited);
            }
            return;
        }
        if self.midi.picked.is_empty() {
            if plain(Key::ArrowLeft) {
                self.midi.cursor = (self.midi.cursor - self.midi.step).max(0.0);
            } else if plain(Key::ArrowRight) {
                self.midi.cursor = (self.midi.cursor + self.midi.step).min(beats);
            }
            return;
        }
        if cmd(Key::D) {
            let first = self
                .midi
                .picked
                .iter()
                .map(|&i| notes[i].beat)
                .fold(f64::INFINITY, f64::min);
            let last = self
                .midi
                .picked
                .iter()
                .map(|&i| notes[i].beat + notes[i].length)
                .fold(0.0, f64::max);
            let delta = ((last - first) / self.midi.step).ceil() * self.midi.step;
            let begin = edited.len();
            for &i in &self.midi.picked {
                let n = &notes[i];
                if end - n.beat - delta >= crate::project::MIN_BEATS && edited.len() < 4096 {
                    edited.push(Note {
                        beat: n.beat + delta,
                        length: n.length.min(end - n.beat - delta),
                        ..n.clone()
                    });
                }
            }
            if edited.len() > begin {
                self.midi.picked = (begin..edited.len()).collect();
                self.midi_commit(selection, edited);
            }
            return;
        }
        if cmd(Key::E) {
            let mut changed = false;
            let mut selected = Vec::new();
            for &i in &self.midi.picked {
                let note = &notes[i];
                let mut beat = note.beat;
                let end = note.beat + note.length;
                let mut split = offset
                    + ((beat - offset) / self.midi.step)
                        .floor()
                        .mul_add(self.midi.step, self.midi.step);
                if split - beat < 0.00001 {
                    split += self.midi.step;
                }
                while end - split >= 0.00001 && edited.len() < 4096 {
                    let piece = Note {
                        beat,
                        length: split - beat,
                        ..note.clone()
                    };
                    if beat == note.beat {
                        edited[i] = piece;
                        selected.push(i);
                    } else {
                        selected.push(edited.len());
                        edited.push(piece);
                    }
                    beat = split;
                    split += self.midi.step;
                    changed = true;
                }
                if beat > note.beat && edited.len() < 4096 {
                    selected.push(edited.len());
                    edited.push(Note {
                        beat,
                        length: end - beat,
                        ..note.clone()
                    });
                } else if beat > note.beat {
                    // Preserve the final unchopped material if the clip is full.
                    if let Some(&last) = selected.last() {
                        edited[last].length = end - edited[last].beat;
                    }
                } else {
                    selected.push(i);
                }
            }
            if changed {
                self.midi.picked = selected;
                self.midi_commit(selection, edited);
            }
            return;
        }
        let delta = if plain(Key::ArrowLeft) {
            -self.midi.step
        } else if plain(Key::ArrowRight) {
            self.midi.step
        } else {
            0.0
        };
        let pitch = if plain(Key::ArrowUp) {
            1
        } else if plain(Key::ArrowDown) {
            -1
        } else if key(Modifiers::SHIFT, Key::ArrowUp) {
            12
        } else if key(Modifiers::SHIFT, Key::ArrowDown) {
            -12
        } else {
            0
        };
        let velocity = if cmd(Key::ArrowUp) {
            0.04
        } else if cmd(Key::ArrowDown) {
            -0.04
        } else {
            0.0
        };
        if delta != 0.0 || pitch != 0 || velocity != 0.0 {
            let (delta, pitch) =
                limit_movement(&notes, &self.midi.picked, offset, end, delta, pitch);
            for &i in &self.midi.picked {
                let note = &mut edited[i];
                note.beat += delta;
                note.pitch = (i16::from(note.pitch) + pitch) as u8;
                note.velocity = (note.velocity + velocity).clamp(0.01, 1.0);
            }
            if delta != 0.0
                || pitch != 0
                || edited
                    .iter()
                    .zip(&notes)
                    .any(|(a, b)| a.velocity != b.velocity)
            {
                if pitch != 0 {
                    let note = &edited[self.midi.picked[0]];
                    self.midi_audition(selection.track(), note.pitch, note.velocity);
                }
                self.midi_commit(selection, edited);
            }
        }
    }

    pub(crate) fn midi_commit(&mut self, selection: Selection, notes: Vec<Note>) {
        if !self.clip(selection).is_some_and(
            |clip| matches!(&clip.source, Source::Midi(previous) if *previous != notes),
        ) {
            return;
        }
        self.edit();
        if let Some(clip) = self.clip_mut(selection) {
            clip.source = Source::Midi(notes);
        }
    }

    pub(crate) fn midi_base(&self, track: usize) -> i16 {
        use crate::project::Instrument::*;
        match self.project.tracks[track].instrument {
            Some(Drums) => 35,
            Some(Bass) => 30,
            Some(Chords) => 42,
            _ => 65,
        }
    }
}

pub(crate) fn limit_movement(
    notes: &[Note],
    indices: &[usize],
    clip_start: f64,
    clip_end: f64,
    delta: f64,
    pitch: i16,
) -> (f64, i16) {
    let mut earliest = f64::INFINITY;
    let mut latest = f64::NEG_INFINITY;
    let mut low = 127;
    let mut high = 0;
    for &i in indices {
        let note = &notes[i];
        earliest = earliest.min(note.beat);
        latest = latest.max(note.beat + note.length);
        low = low.min(i16::from(note.pitch));
        high = high.max(i16::from(note.pitch));
    }
    (
        delta.clamp(
            (clip_start - earliest).min(0.0),
            (clip_end.min(crate::project::MAX_BEAT) - latest).max(0.0),
        ),
        pitch.clamp(-low, 127 - high),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Project;
    use eframe::egui::RawInput;

    #[test]
    fn scale_fold_skips_hidden_notes_when_selecting_and_deleting() {
        let mut app = Workstation::with_project(Project::demo(), None, String::new());
        let selection = Selection::Region(0, 0);
        app.project.key = Some(MusicalKey {
            root: 0,
            scale: crate::project::Scale::Major,
        });
        app.clip_mut(selection).unwrap().source = Source::Midi(
            [60, 61, 62]
                .into_iter()
                .map(|pitch| Note {
                    pitch,
                    beat: 0.0,
                    length: 0.5,
                    velocity: 0.8,
                })
                .collect(),
        );
        app.midi.bind(selection);
        app.midi.focused = true;
        let ctx = Context::default();
        for (modifiers, key) in [
            (Modifiers::NONE, Key::G),
            (Modifiers::COMMAND, Key::A),
            (Modifiers::NONE, Key::Delete),
        ] {
            let _ = ctx.run(
                RawInput {
                    modifiers,
                    events: vec![Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers,
                    }],
                    ..Default::default()
                },
                |ctx| app.midi_keys(ctx, selection),
            );
        }
        assert!(app.midi.fold_scale);
        assert!(matches!(&app.clip(selection).unwrap().source,
            Source::Midi(notes) if notes.len() == 1 && notes[0].pitch == 61));
    }

    #[test]
    fn split_uses_the_clip_cursor_and_keeps_both_halves_selected() {
        let mut app = Workstation::with_project(Project::demo(), None, String::new());
        let selection = Selection::Region(0, 0);
        let clip = app.clip_mut(selection).unwrap();
        clip.offset = 1.0;
        clip.source = Source::Midi(vec![Note {
            beat: 1.0,
            length: 2.0,
            pitch: 60,
            velocity: 0.75,
        }]);
        app.midi.picked = vec![0];
        app.midi.cursor = 0.75;
        app.midi_split_at_cursor(selection);
        let Source::Midi(notes) = &app.clip(selection).unwrap().source else {
            panic!("Expected MIDI");
        };
        assert_eq!((notes[0].beat, notes[0].length), (1.0, 0.75));
        assert_eq!((notes[1].beat, notes[1].length), (1.75, 1.25));
        assert_eq!(app.midi.picked, [0, 1]);
        app.undo(false);
        assert!(
            matches!(&app.clip(selection).unwrap().source, Source::Midi(notes) if notes.len() == 1)
        );
    }

    #[test]
    fn moving_the_source_window_preserves_notes_until_crop_and_undo() {
        let mut app = Workstation::with_project(Project::demo(), None, String::new());
        let selection = Selection::Region(0, 0);
        app.clip_mut(selection).unwrap().source = Source::Midi(vec![
            Note {
                beat: 0.5,
                length: 1.0,
                pitch: 60,
                velocity: 0.75,
            },
            Note {
                beat: 3.25,
                length: 1.0,
                pitch: 64,
                velocity: 0.75,
            },
        ]);
        app.midi_clip_window(selection, 1.0, 1.0);
        assert!(
            matches!(&app.clip(selection).unwrap().source, Source::Midi(notes) if notes.len() == 2)
        );
        app.midi_crop(selection);
        let crop = app.clip(selection).unwrap();
        assert_eq!(crop.offset, 0.0);
        assert_eq!(crop.beats, 1.0);
        assert!(
            matches!(&crop.source, Source::Midi(notes) if notes.len() == 1 && notes[0].beat == 0.0 && notes[0].length == 0.5)
        );
        app.undo(false);
        assert_eq!(app.clip(selection).unwrap().offset, 1.0);
    }

    #[test]
    fn note_tools_use_selection_and_preserve_undo() {
        let mut app = Workstation::with_project(Project::demo(), None, String::new());
        let selection = Selection::Region(0, 0);
        let make = |beat| Note {
            beat,
            length: 0.35,
            pitch: 36,
            velocity: 0.7,
        };
        app.clip_mut(selection).unwrap().source =
            Source::Midi(vec![make(0.1), make(0.6), make(1.1)]);
        app.midi.picked = vec![0, 1];
        app.midi.quantize.amount = 50.0;
        app.midi_quantize(selection);
        let notes = |app: &Workstation| match &app.clip(selection).unwrap().source {
            Source::Midi(notes) => notes.clone(),
            _ => unreachable!(),
        };
        let quantized = notes(&app);
        assert!((quantized[0].beat - 0.05).abs() < 1e-8);
        assert_eq!(quantized[2].beat, 1.1);
        app.midi_transform(selection, NoteTransform::Join);
        assert_eq!(notes(&app).len(), 2);
        assert_eq!(app.midi.picked, vec![0]);
        app.undo(false);
        assert_eq!(notes(&app).len(), 3);
    }

    #[test]
    fn moving_selected_notes_together_preserves_intervals_at_boundaries() {
        let notes = [
            Note {
                beat: 1.0,
                length: 1.0,
                pitch: 120,
                velocity: 0.7,
            },
            Note {
                beat: 2.0,
                length: 1.0,
                pitch: 126,
                velocity: 0.7,
            },
        ];
        assert_eq!(limit_movement(&notes, &[0, 1], 0.0, 4.0, 3.0, 12), (1.0, 1));
    }

    #[test]
    fn midi_keys_edit_selected_notes_and_undo_restores_them() {
        let mut app = Workstation::with_project(Project::demo(), None, String::new());
        let selection = Selection::Region(0, 0);
        app.midi.bind(selection);
        app.midi.focused = true;
        let ctx = Context::default();
        let first = match &app.clip(selection).unwrap().source {
            Source::Midi(notes) => notes[0].clone(),
            _ => panic!("MIDI fixture"),
        };
        let mut send = |mods, key| {
            let _ = ctx.run(
                RawInput {
                    modifiers: mods,
                    events: vec![Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: mods,
                    }],
                    ..Default::default()
                },
                |ctx| app.midi_keys(ctx, selection),
            );
        };
        send(Modifiers::COMMAND, Key::A);
        send(Modifiers::NONE, Key::ArrowUp);
        let changed = match &app.clip(selection).unwrap().source {
            Source::Midi(notes) => notes[0].pitch,
            _ => panic!("MIDI fixture"),
        };
        assert_eq!(changed, first.pitch + 1);
        app.undo(false);
        let restored = match &app.clip(selection).unwrap().source {
            Source::Midi(notes) => notes[0].pitch,
            _ => panic!("MIDI fixture"),
        };
        assert_eq!(restored, first.pitch);
    }
}
