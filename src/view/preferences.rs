use super::*;
use crate::{
    browser::save_workspace_value,
    engine::{Engine, OutputSettings},
};

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Audio,
    Appearance,
    Library,
    Rendering,
    Cache,
    Plugins,
    Bounce,
}

impl Tab {
    const ALL: [Self; 7] = [
        Self::Audio,
        Self::Appearance,
        Self::Library,
        Self::Rendering,
        Self::Cache,
        Self::Plugins,
        Self::Bounce,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Audio => "Audio",
            Self::Appearance => "Appearance",
            Self::Library => "Library",
            Self::Rendering => "Rendering",
            Self::Cache => "Render Cache",
            Self::Plugins => "Plug-ins",
            Self::Bounce => "Consolidate & Bounce",
        }
    }
}

pub(crate) struct Preferences {
    tab: Tab,
    outputs: Vec<String>,
    output: OutputSettings,
}

impl Workstation {
    pub(crate) fn open_preferences(&mut self) {
        if self.preferences.is_none() {
            self.preferences = Some(Preferences {
                tab: Tab::Audio,
                outputs: Engine::output_devices(),
                output: self.audio_output.clone(),
            });
        }
    }

    pub(super) fn preferences_window(&mut self, ctx: &Context) {
        let Some(mut settings) = self.preferences.take() else {
            return;
        };
        let mut open = true;
        let size = ctx.content_rect().size() - vec2(30.0, 90.0);
        let width = size.x.min(660.0);
        let height = size.y.min(475.0);
        egui::Window::new("Preferences")
            .id(egui::Id::new("tandem-preferences"))
            .open(&mut open)
            .collapsible(false)
            .default_pos(ctx.content_rect().center() - vec2(width * 0.5, height * 0.5))
            .fixed_size(vec2(width, height))
            .show(ctx, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    let palette = control_skin::palette(ui.ctx());
                    Frame::new()
                        .fill(palette.shell)
                        .inner_margin(egui::Margin::same(6))
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.set_width(145.0);
                                ui.set_min_height(height - 12.0);
                                ui.spacing_mut().item_spacing.y = 3.0;
                                for tab in Tab::ALL {
                                    if ui
                                        .add_sized(
                                            vec2(145.0, 29.0),
                                            egui::Button::new(tab.label())
                                                .selected(settings.tab == tab)
                                                .frame_when_inactive(settings.tab == tab),
                                        )
                                        .clicked()
                                    {
                                        settings.tab = tab;
                                    }
                                }
                            });
                        });
                    ui.vertical(|ui| {
                        ui.set_width((width - 180.0).max(200.0));
                        ui.spacing_mut().item_spacing.y = CONTROL_GAP + 3.0;
                        ui.heading(settings.tab.label());
                        ui.separator();
                        egui::ScrollArea::vertical()
                            .id_salt(settings.tab.label())
                            .auto_shrink([false, false])
                            .max_height((height - 53.0).max(100.0))
                            .show(ui, |ui| match settings.tab {
                                Tab::Audio => self.audio_preferences(ui, &mut settings),
                                Tab::Appearance => self.appearance_preferences(ui),
                                Tab::Library => self.library_preferences(ui),
                                page => self.render_preferences_ui(ui, page),
                            });
                    });
                });
            });
        if open {
            self.preferences = Some(settings);
        }
    }

    fn render_preferences_ui(&mut self, ui: &mut Ui, page: Tab) {
        let before = self.render_preferences;
        let options = &mut self.render_preferences;
        match page {
            Tab::Rendering => {
                caption(ui, "PROCESSING");
                ui.checkbox(&mut options.parallel, "Parallel rendering")
                    .control_info("Parallel Rendering", "Renders independent track sources on CPU workers while keeping each stateful effect in signal order. Disable to reduce CPU contention.");
                ui.checkbox(&mut options.silence, "Skip silent sources")
                    .control_info("Silence-Aware Processing", "Skips silent source computation. Stateful effects still process silence so their tails and latency are preserved.");
                ui.checkbox(&mut options.temporal, "Parallel source regions")
                    .control_info("Temporal Parallelization", "Splits position-based clip and instrument work into independent time chunks when there are few tracks. Stateful devices still process samples in chronological order.");
                ui.checkbox(&mut options.encoding, "Concurrent encoding")
                    .control_info("Concurrent Encoding", "Encodes audio on a separate worker using a bounded queue. Disable when troubleshooting slow or busy disks.");
                ui.separator();
                caption(ui, "CPU AND MEMORY");
                ui.horizontal(|ui| {
                    ui.label("Worker threads");
                    ui.add(egui::DragValue::new(&mut options.workers).range(0..=32)
                        .custom_formatter(|value, _| if value == 0.0 { "Auto".into() } else { format!("{value:.0}") }))
                        .control_info("Worker Threads", "Auto uses detected CPU parallelism up to the number of work items. Use a lower cap to leave CPU time available.");
                });
                ui.horizontal(|ui| {
                    ui.label("Source batch size");
                    ui.add(egui::DragValue::new(&mut options.batch).range(0..=32_768).speed(128)
                        .custom_formatter(|value, _| if value == 0.0 { "Auto".into() } else { format!("{value:.0} frames") }))
                        .control_info("Source Batch Size", "Larger batches reduce scheduling overhead and increase working memory. Processor blocks keep their validated size.");
                });
                if text_button(ui, "Restore rendering defaults").clicked() {
                    *options = Default::default();
                }
            }
            Tab::Cache => {
                caption(ui, "RENDER CACHE");
                ui.checkbox(&mut options.cache, "Rendering cache")
                    .control_info("Rendering Cache", "Reuses exact float audio for unchanged native export ranges. Third-party plug-in renders always run from the project.");
                ui.checkbox(&mut options.persistent, "Keep cache between sessions")
                    .control_info("Persistent Cache", "Stores completed native renders on disk so they can be reused after restarting Nouregen.");
                ui.horizontal(|ui| {
                    ui.label(format!("{:.1} MiB cached", crate::engine::render_cache_size() as f64 / 1_048_576.0));
                    if text_button(ui, "Cache folder…").control_info("Cache Location", "Select a folder for the render cache. Nouregen uses its own versioned subfolder.").clicked()
                        && let Some(path) = rfd::FileDialog::new().pick_folder() {
                        save_workspace_value("render-cache-directory", &path.to_string_lossy());
                    }
                    if text_button(ui, "Clear cache").control_info("Clear Cache", "Removes cached render audio from the current render cache folder.").clicked() {
                        crate::engine::clear_render_cache();
                    }
                });
                if let Some(path) = crate::engine::render_cache_directory() {
                    ui.add(egui::Label::new(path.display().to_string()).truncate());
                }
                ui.horizontal(|ui| {
                    ui.label("Disk cache limit");
                    ui.add(egui::DragValue::new(&mut options.cache_mib).range(0..=65_536).speed(64)
                        .custom_formatter(|value, _| if value == 0.0 { "Auto (1 GiB)".into() } else { format!("{value:.0} MiB") }))
                        .control_info("Cache Limit", "Least recently used render files are removed when storing an entry would exceed this limit.");
                });
                ui.separator();
                caption(ui, "BACKGROUND RENDERING");
                ui.checkbox(&mut options.background, "Pre-render while idle")
                    .control_info("Background Rendering", "Builds the native stereo export cache after four seconds without edits. The current project is rendered on a separate worker and obsolete work is cancelled.");
                ui.checkbox(&mut options.background_during_playback, "Allow while playing")
                    .control_info("Playback", "Leave off to suspend speculative work while listening. Enabling this may compete with the live audio engine.");
                ui.checkbox(
                    &mut options.background_during_recording,
                    "Allow while recording",
                )
                .control_info(
                    "Recording",
                    "Leave off to suspend speculative work during capture.",
                );
                ui.checkbox(&mut options.background_on_battery, "Allow on battery power")
                    .control_info("Battery Power", "Windows can pause speculative work on battery. Enable to keep pre-rendering while unplugged.");
                ui.horizontal(|ui| {
                    ui.label("Background worker cap");
                    ui.add(
                        egui::DragValue::new(&mut options.background_workers)
                            .range(0..=8)
                            .custom_formatter(|value, _| {
                                if value == 0.0 {
                                    "Auto (1)".into()
                                } else {
                                    format!("{value:.0}")
                                }
                            }),
                    )
                    .control_info(
                        "Background Workers",
                        "Caps CPU use by limiting source-rendering workers.",
                    );
                });
                ui.horizontal(|ui| {
                    ui.label("Source buffer budget");
                    ui.add(egui::DragValue::new(&mut options.background_mib).range(0..=512)
                        .custom_formatter(|value, _| if value == 0.0 { "Auto (32 MiB)".into() } else { format!("{value:.0} MiB") }))
                        .control_info("Background Memory", "Limits source staging buffers. Plug-in renders are excluded from speculation.");
                });
            }
            Tab::Plugins => {
                if text_button(ui, "Rescan VST3 plug-ins").clicked() {
                    self.library.rescan_plugins();
                }
                if !self.library.plugin_scan_status.is_empty() {
                    ui.label(&self.library.plugin_scan_status);
                }
                ui.separator();
                caption(ui, "VST3 EXPORT COMPATIBILITY");
                ui.checkbox(&mut options.plugin_fallback, "Retry plug-ins in Real-Time mode")
                    .control_info("Plug-in Fallback", "Retries setup with Real-Time processing if a plug-in rejects Offline mode. Each instance is processed serially.");
                let mut plugins = Vec::new();
                let mut overrides = crate::engine::realtime_plugins();
                for effect in self
                    .project
                    .effects
                    .iter()
                    .filter(|effect| !effect.path.as_os_str().is_empty())
                {
                    if plugins.contains(&effect.uid) {
                        continue;
                    }
                    plugins.push(effect.uid.clone());
                    let mut paced = overrides.contains(&effect.uid);
                    if ui.checkbox(&mut paced, format!("{} · Force Real-Time", effect.name))
                        .control_info(&effect.name, "Uses Real-Time rendering for exports that contain this plug-in. Useful for processors tied to external hardware or clock time.").changed() {
                        if paced { overrides.push(effect.uid.clone()); }
                        else { overrides.retain(|uid| *uid != effect.uid); }
                        if let Ok(value) = serde_json::to_string(&overrides) {
                            save_workspace_value("render-realtime-plugins", &value);
                        }
                    }
                }
                if plugins.is_empty() {
                    ui.label("No third-party plug-ins in this project.");
                }
            }
            Tab::Bounce => {
                caption(ui, "DEFAULT BOUNCE OPTIONS");
                Self::bounce_controls(ui, &mut options.bounce);
                ui.checkbox(&mut options.bounce_dialog, "Show Bounce in Place dialog")
                    .control_info("Bounce Dialog", "Opens processing and tail options for the standard command. Quick Bounce uses these defaults directly.");
                ui.checkbox(&mut options.bounce_select, "Select the bounced clip")
                    .control_info(
                        "Select Bounced Clip",
                        "Selects the new audio clip when rendering completes.",
                    );
            }
            _ => {}
        }
        if *options != before && self.library.persist_workspace {
            options.save();
        }
    }

    fn audio_preferences(&mut self, ui: &mut Ui, settings: &mut Preferences) {
        let recording = self.is_recording();
        let (_, inputs) = self
            .input_devices
            .get_or_insert_with(crate::input::devices)
            .clone();
        let mut input = self.default_input.clone();
        caption(ui, "DEVICES");
        ui.add_enabled_ui(!recording, |ui| {
            egui::Grid::new("preferences-audio-settings")
                .num_columns(2)
                .spacing(vec2(18.0, 8.0))
                .show(ui, |ui| {
                    ui.label("Output device");
                    device_picker(
                        ui,
                        "preferences-output",
                        &mut settings.output.device,
                        settings.outputs.iter().map(String::as_str),
                    );
                    ui.end_row();
                    ui.label("Sample rate");
                    egui::ComboBox::from_id_salt("preferences-rate")
                        .width(220.0)
                        .selected_text(
                            settings.output.rate.map_or_else(
                                || "Device default".into(),
                                |rate| format!("{rate} Hz"),
                            ),
                        )
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut settings.output.rate, None, "Device default");
                            for rate in [44_100, 48_000, 88_200, 96_000, 176_400, 192_000] {
                                ui.selectable_value(
                                    &mut settings.output.rate,
                                    Some(rate),
                                    format!("{rate} Hz"),
                                );
                            }
                        });
                    ui.end_row();
                    ui.label("Output buffer");
                    egui::ComboBox::from_id_salt("preferences-buffer")
                        .width(220.0)
                        .selected_text(settings.output.buffer.map_or_else(
                            || "Device default".into(),
                            |frames| format!("{frames} frames"),
                        ))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut settings.output.buffer,
                                None,
                                "Device default",
                            );
                            for frames in [64, 128, 256, 512, 1024, 2048, 4096] {
                                ui.selectable_value(
                                    &mut settings.output.buffer,
                                    Some(frames),
                                    format!("{frames} frames"),
                                );
                            }
                        });
                    ui.end_row();
                    ui.label("Default input");
                    device_picker(
                        ui,
                        "preferences-input",
                        &mut input,
                        inputs.iter().map(|device| device.name.as_str()),
                    );
                    ui.end_row();
                });
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        settings.output != self.audio_output
                            || self
                                .engine
                                .as_ref()
                                .is_none_or(|engine| engine.meter.failed()),
                        centered_button(egui::Button::new("Apply output")),
                    )
                    .clicked()
                {
                    self.change_output(settings.output.clone());
                }
                if text_button(ui, "Reset output settings").clicked() {
                    settings.output = OutputSettings::default();
                }
                if text_button(ui, "Refresh devices").clicked() {
                    settings.outputs = Engine::output_devices();
                    self.input_devices = Some(crate::input::devices());
                }
            });
        });
        if input != self.default_input {
            self.change_default_input(input);
        }
        ui.separator();
        caption(ui, "ACTIVE OUTPUT");
        if let Some(engine) = &self.engine {
            let buffer = match engine.buffer {
                cpal::BufferSize::Default => "Device-managed buffer".into(),
                cpal::BufferSize::Fixed(frames) => format!(
                    "{frames} frames / {:.1} ms requested",
                    f64::from(frames) * 1000.0 / f64::from(engine.rate)
                ),
            };
            ui.label(
                RichText::new(format!(
                    "{} · {} Hz · {} channels",
                    engine.device, engine.rate, engine.channels
                ))
                .color(control_skin::palette(ui.ctx()).ink(TEXT)),
            );
            ui.label(RichText::new(buffer).color(control_skin::palette(ui.ctx()).ink(MUTED)));
        } else {
            ui.label(RichText::new("Audio output disconnected").color(CORAL));
        }
        caption(ui, "MONITORING");
        ui.horizontal(|ui| {
            ui.label("Monitor DIM amount");
            let amount = ui.add(
                egui::DragValue::new(&mut self.monitor_dim_db)
                    .range(-60.0..=-1.0)
                    .speed(0.25)
                    .fixed_decimals(0)
                    .suffix(" dB"),
            );
            if amount.drag_stopped() || amount.changed() && !amount.dragged() {
                save_workspace_value("monitor-dim-db", &self.monitor_dim_db.to_string());
            }
        });
        ui.separator();
        if !self.status.is_empty() {
            ui.label(RichText::new(&self.status).color(control_skin::palette(ui.ctx()).ink(MUTED)));
        }
    }

    fn appearance_preferences(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label("Theme");
            for theme in WorkspaceTheme::ALL {
                if ui
                    .selectable_label(self.workspace_theme == theme, theme.label())
                    .clicked()
                {
                    self.workspace_theme = theme;
                    save_workspace_value("workspace-theme", theme.label());
                    self.control_set
                        .install(ui.ctx(), self.custom_controls, self.workspace_theme);
                }
            }
        });
        let contrast = ui
            .add(
                egui::Slider::new(&mut self.grid_contrast, 0.0..=2.0)
                    .fixed_decimals(2)
                    .text("Arrangement grid contrast"),
            )
            .info_tip("Adjust the visibility of bar, beat, and subdivision lines");
        if contrast.drag_stopped() || (contrast.changed() && !contrast.dragged()) {
            save_workspace_value("arrangement-grid-contrast", &self.grid_contrast.to_string());
        }
        ui.horizontal(|ui| {
            ui.label("Interface scale");
            for scale in crate::app::UI_SCALES {
                if ui
                    .selectable_label(self.ui_scale == scale, format!("{scale}%"))
                    .clicked()
                {
                    self.set_ui_scale(ui.ctx(), scale);
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("Control set");
            let old = self.control_set;
            egui::ComboBox::from_id_salt("preferences-skin")
                .width(170.0)
                .selected_text(self.control_set.label())
                .show_ui(ui, |ui| {
                    for preset in ControlSet::ALL {
                        ui.selectable_value(&mut self.control_set, preset, preset.label());
                    }
                });
            if self.control_set != old {
                self.control_set.save(self.custom_controls);
            }
        });
        if ui
            .checkbox(&mut self.full_height_library, "Full-height Library")
            .changed()
        {
            save_workspace_value("full-height-library", &self.full_height_library.to_string());
        }
        if ui
            .checkbox(
                &mut self.show_device_parameters,
                "Show device controls in the rack",
            )
            .changed()
        {
            save_workspace_value("inline-devices", &self.show_device_parameters.to_string());
        }
    }

    fn library_preferences(&mut self, ui: &mut Ui) {
        if ui
            .checkbox(
                &mut self.library.show_empty_collections,
                "Show empty collections",
            )
            .changed()
        {
            save_workspace_value(
                "show-empty-collections",
                &self.library.show_empty_collections.to_string(),
            );
        }
        if ui
            .checkbox(
                &mut self.library.auto_preview,
                "Audition items during keyboard navigation",
            )
            .changed()
        {
            save_workspace_value("auto-preview", &self.library.auto_preview.to_string());
            if !self.library.auto_preview {
                self.library.stop_preview();
            }
        }
        let gain = ui.add(
            egui::Slider::new(&mut self.library.preview_gain, -60.0..=0.0)
                .fixed_decimals(0)
                .suffix(" dB")
                .text("Preview level"),
        );
        if gain.drag_stopped() || gain.changed() && !gain.dragged() {
            save_workspace_value("preview-gain", &self.library.preview_gain.to_string());
        }
        ui.separator();
        if text_button(ui, "Rescan folders").clicked() {
            self.library.reindex();
        }
    }
}

fn device_picker<'a>(
    ui: &mut Ui,
    id: &str,
    selected: &mut Option<String>,
    names: impl Iterator<Item = &'a str>,
) {
    egui::ComboBox::from_id_salt(id)
        .width(220.0)
        .selected_text(selected.as_deref().unwrap_or("System default"))
        .show_ui(ui, |ui| {
            ui.selectable_value(selected, None, "System default");
            for name in names {
                ui.selectable_value(selected, Some(name.into()), name);
            }
        });
}
