use super::*;
use crate::{midi_editor::NoteTransform, project::MIN_BEATS};

impl Workstation {
    pub(super) fn audio_inspector(&mut self, ui: &mut Ui, selection: Selection) {
        let clip = self.clip(selection).unwrap().clone();
        let Source::Audio { frames, rate } = &clip.source else {
            return;
        };
        let track = &self.project.tracks[selection.track()];
        let accent = track_color(track.color);
        let tempo = self.project.tempo;
        let timeline_limit = match selection {
            Selection::Region(_, index) => MAX_BEAT - track.regions[index].start,
            Selection::Slot(..) => MAX_BEAT,
        };
        let mut draft = clip.clone();
        let mut changed = false;
        let mut reverse = false;
        ui.horizontal(|ui| {
            let (icon, _) = ui.allocate_exact_size(vec2(23.0, 23.0), Sense::hover());
            track_icon(ui.painter(), icon.center(), None, accent);
            ui.label(RichText::new("Audio Clip").size(13.0).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if compact(
                    ui,
                    if draft.enabled { "Active" } else { "Muted" },
                    draft.enabled,
                )
                .clicked()
                {
                    draft.enabled = !draft.enabled;
                    changed = true;
                }
            });
        });
        let name = ui.add(
            egui::TextEdit::singleline(&mut draft.name)
                .desired_width(ui.available_width())
                .char_limit(80),
        );
        if self.view == View::Arrangement && std::mem::take(&mut self.arrange.rename) {
            name.request_focus();
        }
        changed |= name.changed();
        ui.separator();
        let height = (ui.clip_rect().bottom() - ui.next_widget_position().y - 4.0).max(1.0);
        egui::ScrollArea::vertical()
            .id_salt("audio-clip-properties")
            .max_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                caption(ui, "Source region");
                let unit = clip.source_unit(tempo);
                let source_end = frames.len() as f64 / f64::from(*rate);
                let minimum = unit * MIN_BEATS;
                let mut start = clip.offset;
                let mut end = (clip.offset + clip.beats * unit)
                    .min(source_end)
                    .max(start + minimum);
                let previous = (start, end);
                let limit = (unit * timeline_limit).max(minimum);
                audio_value(
                    ui,
                    "Start",
                    &mut start,
                    (end - limit).max(0.0)..=(end - minimum).max(0.0),
                    " s",
                    0.005,
                    3,
                );
                audio_value(
                    ui,
                    "End",
                    &mut end,
                    start + minimum..=source_end.min(start + limit).max(start + minimum),
                    " s",
                    0.005,
                    3,
                );
                let mut length = end - start;
                if audio_value(
                    ui,
                    "Length",
                    &mut length,
                    minimum..=(source_end - start).min(limit).max(minimum),
                    " s",
                    0.005,
                    3,
                )
                .changed()
                {
                    end = start + length;
                }
                if (start, end) != previous {
                    draft.offset = start;
                    draft.beats = ((end - start) / unit).clamp(MIN_BEATS, timeline_limit);
                    draft.fade_in_elapsed =
                        (clip.fade_in_elapsed + (start - clip.offset) / clip.audio.speed).max(0.0);
                    draft.fade_out_elapsed =
                        (clip.fade_out_elapsed + (previous.1 - end) / clip.audio.speed).max(0.0);
                    changed = true;
                }
                ui.separator();
                caption(ui, "Playback");
                let mut gain = 20.0 * f64::from(clip.audio.gain).log10();
                if audio_value(ui, "Gain", &mut gain, -60.0..=20.0, " dB", 0.2, 1).changed() {
                    draft.audio.gain = 10.0_f32.powf(gain as f32 / 20.0);
                    changed = true;
                }
                let cents = (1200.0 * clip.audio.speed.log2()).round();
                let mut semitones = (cents / 100.0).trunc();
                let mut fine = cents - semitones * 100.0;
                let transpose =
                    audio_value(ui, "Transpose", &mut semitones, -24.0..=24.0, " st", 1.0, 0)
                        .info_tip("Repitch playback. Pitch and duration change together.")
                        .changed();
                let detune =
                    audio_value(ui, "Detune", &mut fine, -99.0..=99.0, " ct", 1.0, 0).changed();
                if transpose || detune {
                    let speed = 2.0_f64.powf(
                        ((semitones.round() * 100.0 + fine.round()).clamp(-2400.0, 2400.0))
                            / 1200.0,
                    );
                    draft.beats =
                        (draft.beats * draft.audio.speed / speed).clamp(MIN_BEATS, timeline_limit);
                    draft.audio.speed = speed;
                    changed = true;
                }
                reverse = compact(ui, "Reverse sample", false).clicked();
                ui.separator();
                caption(ui, "Fades");
                let duration = draft.beats * draft.unit(tempo);
                let mut left = draft.fade_left().min(duration);
                let mut right = draft.fade_right().min(duration - left);
                if audio_value(
                    ui,
                    "Fade in",
                    &mut left,
                    0.0..=duration - right,
                    " s",
                    0.0025,
                    3,
                )
                .changed()
                {
                    draft.fade_in = left;
                    draft.fade_in_elapsed = 0.0;
                    changed = true;
                }
                if audio_value(
                    ui,
                    "Fade out",
                    &mut right,
                    0.0..=duration - left,
                    " s",
                    0.0025,
                    3,
                )
                .changed()
                {
                    draft.fade_out = right;
                    draft.fade_out_elapsed = 0.0;
                    changed = true;
                }
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    self.clip_loop_button(ui, selection);
                    if compact(
                        ui,
                        if matches!(selection, Selection::Region(..)) {
                            "To Session"
                        } else {
                            "To Arrangement"
                        },
                        false,
                    )
                    .clicked()
                    {
                        self.transfer(selection);
                    }
                    if compact(ui, "Duplicate", false).clicked() {
                        self.select(selection);
                        self.duplicate_clip();
                    }
                });
            });
        if changed && self.clip(selection).is_some() {
            self.gesture();
            if let Some(target) = self.clip_mut(selection) {
                *target = draft;
            }
        }
        if reverse {
            self.reverse_audio_clip(selection);
        }
    }

    fn clip_loop_button(&mut self, ui: &mut Ui, selection: Selection) {
        if let Selection::Region(track, index) = selection
            && let Some(region) = self
                .project
                .tracks
                .get(track)
                .and_then(|track| track.regions.get(index))
        {
            let start = region.start;
            let end = start + region.clip.beats;
            let looped = self.project.loop_on
                && self.project.loop_start == start
                && self.project.loop_end == end;
            if compact(ui, "Loop in Arrangement", looped)
                .info_tip("Set the Arrangement loop to this clip")
                .clicked()
            {
                self.edit();
                self.project.loop_start = start;
                self.project.loop_end = end;
                self.project.loop_on = !looped;
            }
        }
    }

    pub(super) fn midi_inspector(&mut self, ui: &mut Ui, selection: Selection) {
        let clip = self.clip(selection).unwrap();
        let mut name = clip.name.clone();
        let mut enabled = clip.enabled;
        let track = &self.project.tracks[selection.track()];
        let accent = track_color(track.color);

        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        ui.spacing_mut().interact_size.y = 25.0;
        ui.horizontal(|ui| {
            let (icon, _) = ui.allocate_exact_size(vec2(23.0, 23.0), Sense::hover());
            track_icon(ui.painter(), icon.center(), track.instrument, accent);
            ui.label(RichText::new("MIDI Clip").size(13.0).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if compact(ui, if enabled { "Active" } else { "Muted" }, enabled)
                    .info_tip("Enable or mute this clip")
                    .clicked()
                {
                    enabled = !enabled;
                }
            });
        });
        let name_response = ui.add(
            egui::TextEdit::singleline(&mut name)
                .desired_width(ui.available_width())
                .char_limit(80),
        );
        if self.view == View::Arrangement && std::mem::take(&mut self.arrange.rename) {
            name_response.request_focus();
        }
        if name_response.changed() || enabled != self.clip(selection).unwrap().enabled {
            self.gesture();
            let clip = self.clip_mut(selection).unwrap();
            clip.name = name;
            clip.enabled = enabled;
        }

        ui.horizontal(|ui| {
            let width = (ui.available_width() - ui.spacing().item_spacing.x) * 0.5;
            for (label, notes) in [("Region", false), ("Notes", true)] {
                let selected = notes == self.midi.notes_inspector;
                if ui
                    .add_sized(
                        vec2(width, 24.0),
                        centered_button(egui::Button::new(label).selected(selected)),
                    )
                    .clicked()
                {
                    self.midi.notes_inspector = notes;
                }
            }
        });
        ui.separator();
        let note_tab = self.midi.notes_inspector;
        let footer = if note_tab { 0.0 } else { 35.0 };
        let height =
            (ui.clip_rect().bottom() - ui.next_widget_position().y - footer - 3.0).max(1.0);
        egui::ScrollArea::vertical()
            .id_salt(("midi-clip-inspector", note_tab))
            .max_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if note_tab {
                    self.midi_note_controls(ui, selection);
                } else {
                    self.midi_region_controls(ui, selection);
                }
            });
        if !note_tab {
            self.midi_region_actions(ui, selection);
        }
    }

    fn midi_region_controls(&mut self, ui: &mut Ui, selection: Selection) {
        ui.spacing_mut().item_spacing.y = 3.0;
        let clip = self.clip(selection).unwrap();
        let (original_start, original_length) = (clip.offset, clip.beats);
        let timeline_start = match selection {
            Selection::Region(track, region) => {
                Some(self.project.tracks[track].regions[region].start)
            }
            Selection::Slot(..) => None,
        };
        let max_length = (MAX_BEAT - timeline_start.unwrap_or(0.0)).max(MIN_BEATS);
        let original_end = original_start + original_length;
        let mut start = original_start;
        let mut end = original_end;
        let mut length = original_length;
        caption(ui, "SOURCE REGION");
        region_value(
            ui,
            "Start",
            &mut start,
            (original_end - max_length).max(0.0)..=(original_end - MIN_BEATS).max(0.0),
        )
        .info_tip(
            "Move the source start while keeping the end in place. Values count from beat zero.",
        );
        region_value(
            ui,
            "End",
            &mut end,
            original_start + MIN_BEATS..=original_start + max_length,
        )
        .info_tip("Set where playback of this clip ends");
        region_value(ui, "Length", &mut length, MIN_BEATS..=max_length)
            .info_tip("Resize the clip while keeping its start in place");
        if start != original_start {
            self.midi_clip_window(selection, start, original_end - start);
        } else if end != original_end {
            self.midi_clip_window(selection, original_start, end - original_start);
        } else if length != original_length {
            self.midi_clip_window(selection, original_start, length);
        }
        if let Some(beat) = timeline_start {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Timeline")
                        .color(control_skin::palette(ui.ctx()).ink(MUTED))
                        .size(12.0),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    mono(
                        ui,
                        format!(
                            "{}.{}.{}",
                            beat as usize / 4 + 1,
                            beat as usize % 4 + 1,
                            (beat.fract() * 4.0) as usize + 1
                        ),
                        12.0,
                        TEXT,
                    );
                });
            });
        }
    }

    fn midi_region_actions(&mut self, ui: &mut Ui, selection: Selection) {
        ui.horizontal(|ui| {
            if compact(ui, "Crop", false)
                .info_tip("Remove notes outside this source region. Undo restores them.")
                .clicked()
            {
                self.midi_crop(selection);
            }
            let label = if matches!(selection, Selection::Region(..)) {
                "To Session"
            } else {
                "To Arrangement"
            };
            if compact(ui, label, false)
                .info_tip("Copy this clip to the other view")
                .clicked()
            {
                self.transfer(selection);
            }
            ui.menu_button("More", |ui| {
                if text_button(ui, "Duplicate clip").clicked() {
                    self.select(selection);
                    self.duplicate_clip();
                    ui.close();
                }
                if text_button(ui, "Export MIDI…").clicked() {
                    self.export_midi(selection);
                    ui.close();
                }
                self.clip_loop_button(ui, selection);
            });
        });
    }

    fn midi_note_controls(&mut self, ui: &mut Ui, selection: Selection) {
        let selected = self.midi.picked.len();
        caption(
            ui,
            if selected == 0 {
                "ALL NOTES IN REGION".into()
            } else {
                format!("{selected} SELECTED")
            },
        );
        ui.horizontal(|ui| {
            if compact(ui, "Quantize", false).info_tip("Ctrl+U").clicked() {
                self.midi_quantize(selection);
            }
            if compact(ui, "Settings", false)
                .info_tip("Ctrl+Shift+U")
                .clicked()
            {
                self.midi.quantize_open = true;
            }
        });
        ui.horizontal(|ui| {
            ui.add_sized(vec2(69.0, 25.0), egui::Label::new("Transpose"));
            ui.add_sized(
                vec2(61.0, 25.0),
                egui::DragValue::new(&mut self.midi.transpose)
                    .range(-127..=127)
                    .suffix(" st"),
            );
            if compact(ui, "Apply", false).clicked() {
                self.midi_adjust_notes(selection, self.midi.transpose, None);
            }
        });
        ui.horizontal(|ui| {
            ui.add_sized(vec2(69.0, 25.0), egui::Label::new("Velocity"));
            ui.add_sized(
                vec2(61.0, 25.0),
                egui::DragValue::new(&mut self.note_velocity).range(1..=127),
            )
            .info_tip("Velocity of new notes");
            if compact(ui, "Apply", false).clicked() {
                self.midi_adjust_notes(selection, 0, Some(self.note_velocity));
            }
        });
        if ui
            .add_enabled(
                selected > 0,
                centered_button(egui::Button::new("Split at cursor")),
            )
            .info_tip("Split selected notes where they cross the piano-roll cursor")
            .clicked()
        {
            self.midi_split_at_cursor(selection);
        }
        ui.add_enabled_ui(selected >= 2, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (name, action) in [
                    ("Join", NoteTransform::Join),
                    ("Legato", NoteTransform::Legato),
                    ("Reverse", NoteTransform::Reverse),
                    ("Invert", NoteTransform::Invert),
                ] {
                    if compact(ui, name, false).clicked() {
                        self.midi_transform(selection, action);
                    }
                }
            });
        });
        ui.separator();
        ui.horizontal(|ui| {
            ui.label("New note length");
            let durations = [
                (0.25, "1/16"),
                (0.5, "1/8"),
                (1.0, "1/4"),
                (2.0, "1/2"),
                (4.0, "1 bar"),
            ];
            egui::ComboBox::from_id_salt("note-length")
                .width(64.0)
                .selected_text(
                    durations
                        .iter()
                        .find(|&&(beats, _)| beats == self.note_length)
                        .map_or("1/16", |&(_, name)| name),
                )
                .show_ui(ui, |ui| {
                    for (beats, name) in durations {
                        ui.selectable_value(&mut self.note_length, beats, name);
                    }
                });
        });
    }
}

fn audio_value(
    ui: &mut Ui,
    label: &str,
    value: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    unit: &str,
    speed: f64,
    decimals: usize,
) -> Response {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(label)
                .color(control_skin::palette(ui.ctx()).ink(MUTED))
                .size(12.0),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_sized(
                vec2((ui.available_width() * 0.65).clamp(85.0, 155.0), 22.0),
                egui::DragValue::new(value)
                    .range(range)
                    .speed(speed)
                    .fixed_decimals(decimals)
                    .suffix(unit),
            )
        })
        .inner
    })
    .inner
}

fn region_value(
    ui: &mut Ui,
    label: &str,
    value: &mut f64,
    range: std::ops::RangeInclusive<f64>,
) -> Response {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(label)
                .color(control_skin::palette(ui.ctx()).ink(MUTED))
                .size(12.0),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_sized(
                vec2((ui.available_width() * 0.65).clamp(92.0, 180.0), 24.0),
                egui::DragValue::new(value)
                    .range(range)
                    .speed(0.025)
                    .fixed_decimals(2)
                    .suffix(" beats"),
            )
        })
        .inner
    })
    .inner
}
