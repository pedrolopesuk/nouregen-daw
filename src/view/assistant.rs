use super::arrangement::timecode;
use super::*;
use crate::assistant::Provider;
use crate::project::{MusicalKey, ROOT_NAMES, Scale};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assistant_drawer_renders_markdown_and_preserves_user_text() {
        let mut app =
            Workstation::with_project(crate::project::Project::demo(), None, String::new());
        app.assistant
            .push_reply("Keep **the groove**.".into(), Vec::new(), false);
        app.assistant
            .push_reply("Type **literally**".into(), Vec::new(), false);
        app.assistant.messages.last_mut().unwrap().user = true;
        let ctx = Context::default();
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(380.0, 640.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.assistant_contents(ui));
            },
        );
        let rendered: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text()),
                _ => None,
            })
            .collect();
        assert!(
            rendered
                .iter()
                .any(|text| text.contains("the groove") && !text.contains("**"))
        );
        assert!(rendered.iter().any(|text| text.contains("**literally**")));
    }

    #[test]
    fn project_key_menu_stays_open_during_edits() {
        let mut app =
            Workstation::with_project(crate::project::Project::demo(), None, String::new());
        app.project.key = None;
        let ctx = Context::default();
        let mut frame = |pointer: Option<Pos2>| {
            let events = pointer.map_or_else(Vec::new, |pos| {
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]
            });
            ctx.run(
                egui::RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(640.0, 480.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| app.key_control(ui, true));
                },
            )
        };
        let label = |output: egui::FullOutput, name: &str| {
            output
                .shapes
                .into_iter()
                .find_map(|shape| match shape.shape {
                    egui::Shape::Text(text) if text.galley.text() == name => {
                        Some(text.pos + text.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("Missing label {name}"))
        };
        let toggle = label(frame(None), "Key");
        frame(Some(toggle));
        let root = label(frame(None), "F♯");
        frame(Some(root));
        let scale = label(frame(None), "Minor");
        frame(Some(scale));
        label(frame(None), "F♯ Minor");
        frame(Some(pos2(600.0, 400.0)));
        assert!(!egui::Popup::is_any_open(&ctx));
        assert_eq!(
            app.project.key,
            Some(MusicalKey {
                root: 6,
                scale: Scale::Minor
            })
        );
    }
}

impl Workstation {
    pub(super) fn key_control(&mut self, ui: &mut Ui, wide: bool) {
        let current = self.project.key;
        let label = current.map_or_else(
            || "Key".into(),
            |key| {
                if wide {
                    match key.scale {
                        Scale::MajorPentatonic => {
                            format!("{} Maj Pent.", ROOT_NAMES[key.root as usize])
                        }
                        Scale::MinorPentatonic => {
                            format!("{} Min Pent.", ROOT_NAMES[key.root as usize])
                        }
                        _ => key.label(),
                    }
                } else {
                    ROOT_NAMES[key.root as usize].into()
                }
            },
        );
        let toggle = ui
            .add(centered_button(
                egui::Button::new(label).small().selected(current.is_some()),
            ))
            .info_tip(current.map_or("Set the project key and scale".into(), |key| key.label()));
        let mut updated = current;
        egui::Popup::menu(&toggle)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_min_width(218.0);
                ui.label(RichText::new("Project key").strong());
                let key = current.unwrap_or(MusicalKey {
                    root: 0,
                    scale: Scale::Major,
                });
                ui.label("Root note");
                egui::Grid::new("key-root").num_columns(6).show(ui, |ui| {
                    for (index, name) in ROOT_NAMES.into_iter().enumerate() {
                        let root = index as u8;
                        let button =
                            egui::Button::selectable(current.is_some() && key.root == root, name)
                                .min_size(vec2(32.0, 21.0));
                        if ui.add(button).clicked() {
                            updated = Some(MusicalKey { root, ..key });
                        }
                        if (index + 1) % 6 == 0 {
                            ui.end_row();
                        }
                    }
                });
                ui.separator();
                ui.label("Scale");
                egui::Grid::new("key-scale").num_columns(2).show(ui, |ui| {
                    for (index, scale) in Scale::ALL.into_iter().enumerate() {
                        let button = egui::Button::selectable(
                            current.is_some() && key.scale == scale,
                            scale.label(),
                        )
                        .min_size(vec2(106.0, 21.0));
                        if ui.add(button).clicked() {
                            updated = Some(MusicalKey { scale, ..key });
                        }
                        if (index + 1) % 2 == 0 {
                            ui.end_row();
                        }
                    }
                });
                ui.separator();
                if ui
                    .add_enabled(
                        current.is_some(),
                        centered_button(egui::Button::new("Clear key")),
                    )
                    .clicked()
                {
                    updated = None;
                }
            });
        if current != updated {
            self.edit();
            self.project.key = updated;
        }
    }

    pub(super) fn assistant_dock(&mut self, ctx: &Context) {
        if !self.assistant.visible {
            return;
        }
        let space = ctx.available_rect().width();
        let library_reserve =
            if self.browser && !self.full_height_library && self.library_fits_beside_assistant(ctx)
            {
                self.library_width_at(ctx.content_rect().width())
            } else {
                0.0
            };
        let limit = (space - library_reserve - HEAD - 170.0).clamp(245.0, 510.0);
        let preferred = (space * 0.28).clamp(270.0, 385.0).min(limit);
        let palette = control_skin::palette(ctx);
        egui::SidePanel::right("tandem-assistant")
            .default_width(preferred)
            .width_range(245.0..=limit)
            .resizable(true)
            .show_separator_line(false)
            .frame(frame(palette.panel, 0, 0).corner_radius(PANE_RADIUS))
            .show(ctx, |ui| {
                let bounds = ui.available_rect_before_wrap().intersect(ui.clip_rect());
                let mut inner = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("assistant-content")
                        .max_rect(bounds.shrink(9.0)),
                );
                inner.set_clip_rect(bounds.intersect(ui.clip_rect()));
                self.assistant_contents(&mut inner);
                ui.set_min_size(bounds.size());
                round_content(ui.painter(), bounds, PANE_RADIUS, palette.workspace());
            });
        egui::SidePanel::right("tandem-assistant-gutter")
            .exact_width(f32::from(PANE_GAP))
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::NONE)
            .show(ctx, |_| {});
    }

    fn assistant_contents(&mut self, ui: &mut Ui) {
        use crate::assistant::Mode;
        use icons::Icon;

        let palette = control_skin::palette(ui.ctx());
        ui.horizontal(|ui| {
            ui.label(RichText::new("Assistant").size(15.0).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icons::button(ui, Icon::Close, false, true, "Close assistant").clicked() {
                    self.assistant.visible = false;
                }
                if icons::button(
                    ui,
                    Icon::Settings,
                    self.assistant.show_settings,
                    true,
                    "Assistant settings",
                )
                .clicked()
                {
                    self.assistant.show_settings = !self.assistant.show_settings;
                }
                if icons::button(
                    ui,
                    Icon::Add,
                    false,
                    !self.assistant.busy() && self.assistant.proposal.is_none(),
                    "New conversation · Clears this chat and its restore points",
                )
                .clicked()
                {
                    self.assistant.reset_conversation();
                }
            });
        });

        ui.horizontal(|ui| {
            let enabled = !self.assistant.busy() && self.assistant.proposal.is_none();
            for (mode, label, hint) in [
                (
                    Mode::Assist,
                    "Assist",
                    "Work on the current project and selection",
                ),
                (
                    Mode::Boot,
                    "Boot",
                    "Develop a brief together and build a new song",
                ),
            ] {
                if ui
                    .add_enabled(
                        enabled,
                        egui::Button::selectable(self.assistant.mode == mode, label),
                    )
                    .info_tip(hint)
                    .clicked()
                {
                    self.assistant.switch_mode(mode);
                }
            }
            if self.assistant.mode == Mode::Boot {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add_enabled(
                            self.assistant.can_build_boot() && !self.is_recording(),
                            centered_button(egui::Button::new("Build draft").selected(true)),
                        )
                        .disabled_info_tip("Discuss your idea and respond to Boot before building")
                        .clicked()
                    {
                        crate::assistant::Chat::build_boot(self, ui.ctx());
                    }
                });
            }
        });
        let mode = self.assistant.mode;
        if mode == Mode::Boot {
            ui.add_enabled_ui(
                !self.assistant.busy() && self.assistant.proposal.is_none(),
                |ui| {
                    ui.horizontal(|ui| {
                        caption(ui, "Master target");
                        let target = &mut self.assistant.master_target;
                        egui::ComboBox::from_id_salt("boot_master_target")
                            .selected_text(target.label())
                            .show_ui(ui, |ui| {
                                for option in crate::assistant::MasterTarget::ALL {
                                    ui.selectable_value(target, option, option.label());
                                }
                            });
                    });
                },
            );
            if let Some(engine) = &self.engine {
                engine
                    .meter
                    .master_meter
                    .set_target(self.assistant.master_target.lufs() as f32);
            }
        }

        if mode == Mode::Assist {
            let channel = if self.device_master {
                Some("Master")
            } else {
                self.project
                    .tracks
                    .get(self.track)
                    .map(|track| track.name.as_str())
            };
            let clip = self
                .selection
                .or_else(|| {
                    (self.view == View::Arrangement)
                        .then_some(self.arrange.detail)
                        .flatten()
                })
                .and_then(|selection| self.clip(selection));
            let time = if self.view == View::Arrangement {
                self.arrange_selected_span().map_or_else(
                    || format!("Cue {}", timecode(self.arrange.cursor.beat)),
                    |range| {
                        let (start, end) = range.bounds();
                        format!("{} → {}", timecode(start), timecode(end))
                    },
                )
            } else {
                clip.map_or("Session".into(), |clip| clip.name.clone())
            };
            let key = self
                .project
                .key
                .map_or("Key unset".into(), MusicalKey::label);
            ui.add(
                egui::Label::new(
                    RichText::new(format!(
                        "{}  ·  {time}  ·  {key}",
                        channel.unwrap_or("No channel")
                    ))
                    .size(11.0)
                    .color(palette.ink(MUTED)),
                )
                .wrap(),
            );
        }
        ui.separator();

        if self.assistant.show_settings {
            self.assistant_settings(ui);
            ui.separator();
        }
        const COMPOSER_HEIGHT: f32 = 102.0;
        let history_height = (ui.available_height() - COMPOSER_HEIGHT - 7.0).max(33.0);
        let prompt_id = ui.id().with("assistant-prompt");
        let follow = std::mem::take(&mut self.assistant.scroll_to_end);
        let recording = self.is_recording();
        let can_restore = !self.assistant.busy() && self.assistant.proposal.is_none() && !recording;
        let mut review = None;
        let mut restore = None;
        let mut reuse = None;
        egui::ScrollArea::vertical()
            .id_salt(("assistant-history", mode))
            .max_height(history_height)
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show(ui, |ui| {
                if !self.assistant.messages.iter().any(|message| message.mode == mode) {
                    ui.add_space(5.0);
                    ui.label(if mode == Mode::Boot {
                        "What kind of track do you want to make?"
                    } else {
                        "Use the current selection or describe where to work."
                    });
                    let prompts: &[&str] = if mode == Mode::Boot { &[
                        "Help me sketch a track from a mood",
                        "I have a genre and a reference in mind",
                        "Help me find a direction for a DJ track",
                    ] } else { &[
                        "Write a bassline for this selection",
                        "Create an eight-bar variation",
                        "Review the mix on this channel",
                        "Check stereo balance, mono compatibility and song structure",
                    ] };
                    for &prompt in prompts {
                        if ui.add(centered_button(egui::Button::new(prompt).wrap())).clicked() {
                            self.assistant.draft = prompt.into();
                            ui.memory_mut(|memory| memory.request_focus(prompt_id));
                        }
                    }
                }
                for (index, message) in self.assistant.messages.iter().enumerate() {
                    if message.mode != mode {
                        continue;
                    }
                    ui.push_id(index, |ui| {
                        let title = if message.user {
                            "You"
                        } else if matches!(message.review, Some(crate::assistant::ReviewState::Proposed)) {
                            "Assistant · Awaiting approval"
                        } else {
                            "Assistant"
                        };
                        let message_frame = if message.user {
                            frame(palette.shell, 12, 10).corner_radius(10)
                        } else {
                            Frame::NONE.inner_margin(Margin::symmetric(8, 9))
                        };
                        message_frame
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.label(RichText::new(title).size(11.0).strong().color(
                                    palette.ink(if message.is_error { CORAL } else { BLUE }),
                                ));
                                ui.add_space(4.0);
                                if !message.user {
                                    assistant_activity(ui, &message.activity, false, &mut self.assistant.markdown);
                                }
                                if message.user || message.is_error {
                                    ui.add(egui::Label::new(&message.text).wrap().selectable(true));
                                } else {
                                    egui_commonmark::CommonMarkViewer::new().show(
                                        ui, &mut self.assistant.markdown, &message.text,
                                    );
                                }
                                let actions = icons::button(ui, Icon::More, false, true, "Message actions");
                                egui::Popup::menu(&actions).show(|ui| {
                                    if text_button(ui, "Copy message").clicked() {
                                        ui.ctx().copy_text(message.text.clone());
                                        ui.close();
                                    }
                                    if message.user && ui.add_enabled(can_restore, centered_button(egui::Button::new("Reuse prompt"))).clicked() {
                                        reuse = Some(index);
                                        ui.close();
                                    }
                                    if message.checkpoint.is_some() {
                                        let label = if message.user { "Restore before request" } else { "Restore after edits" };
                                        if ui.add_enabled(can_restore, centered_button(egui::Button::new(label))).clicked() {
                                            self.assistant.restore_confirmation = Some(index);
                                            ui.close();
                                        }
                                    }
                                });
                                if !message.edits.is_empty() {
                                    use crate::assistant::ReviewState;
                                    let status = match message.review {
                                        Some(ReviewState::Proposed) => "Proposed",
                                        Some(ReviewState::Applied) => "Applied",
                                        Some(ReviewState::Discarded) => "Discarded",
                                        Some(ReviewState::Stale) => "Stale",
                                        None => "Project",
                                    };
                                    egui::CollapsingHeader::new(format!(
                                        "{status} · {} edits", message.edits.len()
                                    ))
                                    .show(ui, |ui| {
                                        for edit in &message.edits {
                                            ui.label(edit);
                                        }
                                    });
                                    if matches!(message.review, Some(ReviewState::Proposed)) {
                                        if mode == Mode::Boot {
                                            ui.label("Open this draft as a new unsaved project. Ctrl+Z restores the prior arrangement.");
                                        }
                                        ui.horizontal_wrapped(|ui| {
                                            let label = if mode == Mode::Boot { "Open draft" } else { "Accept edits" };
                                            if ui.add_enabled(!recording, centered_button(egui::Button::new(label).selected(true))).clicked() {
                                                review = Some(true);
                                            }
                                            if text_button(ui, "Discard").clicked() {
                                                review = Some(false);
                                            }
                                        });
                                    }
                                }
                                if self.assistant.restore_confirmation == Some(index) {
                                    ui.label("Restore this project state? Ctrl+Z returns to your current edits.");
                                    ui.horizontal_wrapped(|ui| {
                                        if ui.add_enabled(can_restore, centered_button(egui::Button::new("Confirm restore"))).clicked() {
                                            restore = Some(index);
                                        }
                                        if text_button(ui, "Cancel").clicked() {
                                            self.assistant.restore_confirmation = None;
                                        }
                                    });
                                }
                            });
                    });
                    ui.add_space(6.0);
                }
                if self.assistant.busy() {
                    Frame::NONE.inner_margin(Margin::symmetric(8, 9))
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            caption(ui, "Assistant");
                            if self.assistant.activity.is_empty() && self.assistant.streaming.is_empty() {
                                ui.horizontal(|ui| {
                                    ui.add(egui::Spinner::new().size(12.0));
                                    caption(ui, "Preparing response…");
                                });
                            }
                            assistant_activity(ui, &self.assistant.activity, true, &mut self.assistant.markdown);
                            if !self.assistant.streaming.is_empty() {
                                egui_commonmark::CommonMarkViewer::new().show(ui, &mut self.assistant.markdown, &self.assistant.streaming);
                            }
                        });
                }
                if self.assistant.proposal.is_some() {
                    self.assistant_mix_preview(ui);
                }
                if let Some((question_mode, choices)) = &self.assistant.question
                    && *question_mode == mode && !self.assistant.busy() && !choices.is_empty()
                {
                    ui.horizontal_wrapped(|ui| {
                        for choice in choices {
                            if text_button(ui, choice).clicked() {
                                self.assistant.draft.clone_from(choice);
                                ui.memory_mut(|memory| memory.request_focus(prompt_id));
                            }
                        }
                    });
                }
                if follow {
                    ui.scroll_to_cursor(Some(Align::Max));
                }
            });

        if let Some(accept) = review {
            self.review_assistant_edits(accept);
        }
        if let Some(index) = restore {
            self.restore_assistant_checkpoint(index);
        }
        if let Some(index) = reuse {
            self.assistant
                .draft
                .clone_from(&self.assistant.messages[index].text);
            ui.memory_mut(|memory| memory.request_focus(prompt_id));
        }
        ui.add_space(4.0);
        self.assistant_composer(ui, prompt_id, COMPOSER_HEIGHT);
    }

    fn assistant_mix_preview(&mut self, ui: &mut Ui) {
        use crate::assistant::preview::Side;
        let recording = self.is_recording();
        let mut prepare = false;
        let mut listen = None;
        let Some(proposal) = &mut self.assistant.proposal else {
            return;
        };
        if proposal.revision != self.revision || proposal.project.end() <= 0.0 {
            return;
        }
        frame(control_skin::palette(ui.ctx()).canvas, 8, 7).corner_radius(CONTENT_RADIUS).show(ui, |ui| {
            caption(ui, "Mix preview");
            let preview = &mut proposal.preview;
            if preview.busy() {
                ui.horizontal(|ui| { ui.spinner(); caption(ui, "Rendering excerpt…"); });
            } else if preview.comparison.is_none() {
                prepare = text_button(ui, "Render A/B excerpt").info_tip("Uses the Arrangement selection or edit cursor. Up to 12 seconds.").clicked();
            }
            if let Some(comparison) = &preview.comparison {
                let (start, end) = comparison.range;
                caption(ui, format!("Beats {:.2}–{:.2}", start + 1.0, end + 1.0));
                for (side, name, reading, ink) in [(Side::Before, "Before", comparison.before.as_ref(), MUTED), (Side::After, "Proposed", Some(&comparison.after), MINT)] {
                    let Some(reading) = reading else { continue; };
                    let show = |value: Option<f64>| value.map_or_else(|| "—".into(), |value| format!("{value:.1}"));
                    ui.horizontal_wrapped(|ui| {
                        if ui.add_enabled(!recording, centered_button(egui::Button::new(format!("Play {name}")).selected(preview.playing == Some(side)))).clicked() {
                            listen = Some(side);
                        }
                        caption(ui, format!("{} LUFS · {} dBTP", show(reading.lufs), show(reading.dbtp)));
                    });
                    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
                    ui.painter().rect_filled(rect, 3, control_skin::palette(ui.ctx()).recess());
                    audio_waveform(ui.painter(), rect.shrink(2.0), &reading.clip, 120.0, ink, 1.0);
                    caption(ui, format!("Correlation {} · {} full-scale samples", show(reading.correlation), reading.full_scale_samples));
                }
                let has_before = comparison.before.is_some();
                ui.horizontal_wrapped(|ui| {
                    ui.add_enabled_ui(has_before, |ui| {
                        ui.checkbox(&mut preview.match_level, "Level-match playback").info_tip("Attenuate the louder excerpt for comparison. Measurements show the original levels.");
                    });
                    if ui.add_enabled(preview.playing.is_some(), centered_button(egui::Button::new("Stop"))).clicked() { preview.stop(); }
                    prepare = text_button(ui, "Refresh excerpt").clicked();
                });
            }
            if let Some(error) = &preview.error { ui.colored_label(CORAL, error); }
        });
        if prepare {
            let proposal = self.assistant.proposal.as_ref().unwrap();
            let after = proposal.project.clone();
            let before = (self.assistant.mode != crate::assistant::Mode::Boot
                && self.project.end() > 0.0)
                .then(|| self.project.clone());
            let (start, selected_end) = if self.assistant.mode == crate::assistant::Mode::Boot {
                (0.0, after.end())
            } else {
                self.arrange_selected_span()
                    .map_or((self.arrange.cursor.beat, after.end()), |span| {
                        span.bounds()
                    })
            };
            let start = if start < after.end() { start } else { 0.0 };
            let end = ((start
                + after
                    .tempo
                    .min(before.as_ref().map_or(after.tempo, |project| project.tempo))
                    / 5.0)
                .min(after.end()))
            .min(if selected_end > start {
                selected_end
            } else {
                after.end()
            });
            let ctx = ui.ctx();
            self.assistant.proposal.as_mut().unwrap().preview.start(
                ctx,
                before,
                after,
                (start, end),
            );
        }
        if let Some(side) = listen {
            self.command(Command::Stop);
            self.library.stop_preview();
            self.assistant
                .proposal
                .as_mut()
                .unwrap()
                .preview
                .play(side, &self.audio_output);
        }
    }

    fn assistant_settings(&mut self, ui: &mut Ui) {
        let busy = self.assistant.busy();
        let pending = self.assistant.connection.working();
        let previous = self.assistant.connection.provider;
        frame(control_skin::palette(ui.ctx()).canvas, 9, 7)
            .corner_radius(CONTENT_RADIUS)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                caption(ui, "Connection");
                ui.add_enabled_ui(!busy && !pending, |ui| {
                    ui.horizontal(|ui| {
                        ui.selectable_value(
                            &mut self.assistant.connection.provider,
                            Provider::ChatGpt,
                            "ChatGPT",
                        );
                        ui.selectable_value(
                            &mut self.assistant.connection.provider,
                            Provider::ApiKey,
                            "API key",
                        );
                    });
                });
                match self.assistant.connection.provider {
                    Provider::ChatGpt => {
                        let connection = &mut self.assistant.connection;
                        if !connection.label.is_empty() {
                            ui.add(egui::Label::new(&connection.label).truncate());
                        }
                        if pending {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                if connection.signing_in()
                                    && text_button(ui, "Cancel sign-in").clicked()
                                {
                                    connection.cancel();
                                }
                            });
                        } else {
                            ui.horizontal_wrapped(|ui| {
                                let label = if connection.label.is_empty() {
                                    "Continue with ChatGPT"
                                } else if connection.plan {
                                    "Reconnect"
                                } else {
                                    "Enable ChatGPT plan"
                                };
                                if ui
                                    .add_enabled(!busy, centered_button(egui::Button::new(label)))
                                    .clicked()
                                    && let Err(error) = connection.connect(ui.ctx())
                                {
                                    connection.status = error;
                                }
                                if !connection.label.is_empty()
                                    && ui
                                        .add_enabled(
                                            !busy,
                                            centered_button(egui::Button::new("Disconnect")),
                                        )
                                        .clicked()
                                    && let Err(error) = connection.disconnect(ui.ctx())
                                {
                                    connection.status = error;
                                }
                            });
                        }
                        if connection.status.is_empty() {
                            caption(ui, "Use an eligible ChatGPT plan.");
                        }
                        if connection.plan {
                            ui.hyperlink_to(
                                "Manage ChatGPT usage",
                                "https://chatgpt.com/settings/usage",
                            );
                        }
                    }
                    Provider::ApiKey => {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.assistant.session_key)
                                .password(true)
                                .char_limit(512)
                                .hint_text("OpenAI API key or OPENAI_API_KEY")
                                .desired_width(f32::INFINITY),
                        );
                        ui.horizontal_wrapped(|ui| {
                            if text_button(ui, "Save on this computer").clicked() {
                                self.assistant.remember_key();
                            }
                            if text_button(ui, "Clear saved key").clicked() {
                                self.assistant.session_key.clear();
                                self.assistant.remember_key();
                            }
                        });
                    }
                }
                if !self.assistant.connection.status.is_empty() {
                    caption(ui, &self.assistant.connection.status);
                }
                ui.horizontal(|ui| {
                    caption(ui, "Model");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.assistant.model)
                            .char_limit(80)
                            .desired_width(f32::INFINITY),
                    );
                });
                caption(ui, "Chat and project context are sent to OpenAI.");
            });
        if previous != self.assistant.connection.provider {
            self.assistant.connection.status.clear();
            self.assistant.connection.save_provider();
        }
    }

    fn assistant_composer(&mut self, ui: &mut Ui, prompt_id: egui::Id, height: f32) {
        let palette = control_skin::palette(ui.ctx());
        let send_shortcut = !self.assistant.busy()
            && ui.memory(|memory| memory.has_focus(prompt_id))
            && ui.input_mut(|input| {
                if input
                    .events
                    .iter()
                    .any(|event| matches!(event, egui::Event::Ime(_)))
                {
                    return false;
                }
                let mut send = false;
                input.events.retain(|event| {
                    if let egui::Event::Key {
                        key: egui::Key::Enter,
                        pressed: true,
                        repeat,
                        modifiers,
                        ..
                    } = event
                        && (modifiers.matches_exact(egui::Modifiers::NONE)
                            || modifiers.matches_exact(egui::Modifiers::COMMAND))
                    {
                        send |= !repeat;
                        false
                    } else {
                        true
                    }
                });
                send
            });
        let (card, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let p = ui.painter().clone();
        p.rect_filled(card, 8, palette.recess());
        let text_area = Rect::from_min_max(card.min + vec2(10.0, 9.0), card.max - vec2(10.0, 43.0));
        let mut input = ui.new_child(egui::UiBuilder::new().max_rect(text_area));
        input.set_clip_rect(text_area.intersect(ui.clip_rect()));
        let editor = egui::ScrollArea::vertical()
            .id_salt("assistant-composer-text")
            .max_height(text_area.height())
            .auto_shrink([false, false])
            .show(&mut input, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut self.assistant.draft)
                        .id(prompt_id)
                        .desired_width(f32::INFINITY)
                        .desired_rows(2)
                        .font(FontId::proportional(13.5))
                        .frame(false)
                        .margin(Margin::ZERO)
                        .char_limit(6000)
                        .hint_text(if self.assistant.mode == crate::assistant::Mode::Boot {
                            "Describe your track idea or answer Boot…"
                        } else {
                            "Ask about your project or describe an edit…"
                        }),
                )
                .info_tip("Enter to send ? Shift+Enter for a new line")
            })
            .inner;
        if editor.has_focus() {
            p.rect_stroke(
                card,
                8,
                Stroke::new(1.0_f32, palette.focus_border()),
                StrokeKind::Inside,
            );
        }
        let busy = self.assistant.busy();
        let footer = Rect::from_min_max(
            pos2(card.left() + 9.0, card.bottom() - 38.0),
            card.max - vec2(8.0, 8.0),
        );
        let action = Rect::from_min_size(footer.right_top() - vec2(31.0, 0.0), vec2(31.0, 30.0));
        let can_send = !self.assistant.draft.trim().is_empty() && self.assistant.proposal.is_none();
        let action_button = ui.interact(
            action,
            ui.id().with("send-assistant"),
            if can_send || busy {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        p.rect_filled(
            action,
            7,
            if can_send && !busy {
                if action_button.hovered() {
                    palette
                        .selected()
                        .lerp_to_gamma(palette.focus_border(), 0.35)
                } else {
                    palette.selected()
                }
            } else {
                palette.shell
            },
        );
        let c = action.center();
        let stroke = Stroke::new(
            1.7_f32,
            palette.ink(if can_send || busy { TEXT } else { MUTED }),
        );
        if busy {
            p.rect_filled(
                Rect::from_center_size(c, vec2(9.0, 9.0)),
                2,
                palette.ink(TEXT),
            );
        } else {
            p.line_segment([c + vec2(0.0, 6.0), c - vec2(0.0, 6.0)], stroke);
            p.add(egui::Shape::line(
                vec![
                    c + vec2(-4.5, -1.0),
                    c - vec2(0.0, 6.0),
                    c + vec2(4.5, -1.0),
                ],
                stroke,
            ));
        }
        let action_label = if busy {
            "Cancel request"
        } else {
            "Send message"
        };
        action_button.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, can_send || busy, action_label)
        });
        let triggered = action_button.info_tip(action_label).clicked();
        let footer_text =
            Rect::from_min_max(footer.min, pos2(action.left() - 9.0, footer.bottom()));
        if !self.assistant.configured() && !busy && self.assistant.note.is_empty() {
            let connect = ui
                .interact(
                    footer_text,
                    ui.id().with("assistant-connect"),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            text(
                &p,
                footer_text.left_center() + vec2(3.0, 0.0),
                Align2::LEFT_CENTER,
                "Connect provider",
                11.0,
                if connect.hovered() { TEXT } else { BLUE },
            );
            if connect.clicked() {
                self.assistant.show_settings = true;
            }
        } else {
            let note = if self.assistant.note.is_empty() {
                match self.assistant.connection.provider {
                    Provider::ChatGpt => "Using ChatGPT plan · Enter to send",
                    Provider::ApiKey => "API key · Enter to send",
                }
            } else {
                &self.assistant.note
            };
            p.with_clip_rect(footer_text).text(
                footer_text.left_center() + vec2(3.0, 0.0),
                Align2::LEFT_CENTER,
                note,
                FontId::proportional(10.5),
                palette.ink(MUTED),
            );
        }
        if triggered && busy {
            self.assistant.cancel();
        } else if triggered || send_shortcut {
            crate::assistant::Chat::start(self, ui.ctx());
        }
    }
}

fn assistant_activity(
    ui: &mut Ui,
    activity: &[crate::assistant::Activity],
    running: bool,
    markdown: &mut egui_commonmark::CommonMarkCache,
) {
    if activity.is_empty() {
        return;
    }
    let title = activity.last().map_or("Activity", |item| item.label);
    egui::CollapsingHeader::new(if running {
        format!("{title} · {} steps", activity.len())
    } else {
        format!("Activity · {} steps", activity.len())
    })
    .id_salt("assistant-activity")
    .default_open(running)
    .show(ui, |ui| {
        for (index, item) in activity.iter().enumerate() {
            ui.push_id(index, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if !item.complete && running {
                        ui.add(egui::Spinner::new().size(11.0));
                    } else if item.failed || !item.complete {
                        ui.label("×");
                    } else {
                        ui.label("✓");
                    }
                    if let Some(detail) = &item.detail {
                        egui::CollapsingHeader::new(item.label).show(ui, |ui| {
                            egui_commonmark::CommonMarkViewer::new().show(ui, markdown, detail);
                        });
                    } else {
                        caption(ui, item.label);
                    }
                });
            });
        }
    });
    ui.add_space(5.0);
}
