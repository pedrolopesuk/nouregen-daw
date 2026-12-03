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
        egui::Window::new("Preferences")
            .id(egui::Id::new("tandem-preferences"))
            .open(&mut open)
            .collapsible(false)
            .default_width(500.0)
            .min_width(440.0)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = vec2(CONTROL_GAP * 2.0, CONTROL_GAP * 2.0);
                ui.horizontal(|ui| {
                    for (tab, title) in [
                        (Tab::Audio, "Audio"),
                        (Tab::Appearance, "Appearance"),
                        (Tab::Library, "Library"),
                    ] {
                        if ui
                            .add_sized(
                                vec2(106.0, CONTROL_HEIGHT),
                                egui::Button::new(title).selected(settings.tab == tab),
                            )
                            .clicked()
                        {
                            settings.tab = tab;
                        }
                    }
                });
                ui.separator();
                match settings.tab {
                    Tab::Audio => self.audio_preferences(ui, &mut settings),
                    Tab::Appearance => self.appearance_preferences(ui),
                    Tab::Library => self.library_preferences(ui),
                }
            });
        if open {
            self.preferences = Some(settings);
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
                        egui::Button::new("Apply output"),
                    )
                    .clicked()
                {
                    self.change_output(settings.output.clone());
                }
                if ui.button("Reset output settings").clicked() {
                    settings.output = OutputSettings::default();
                }
                if ui.button("Refresh devices").clicked() {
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
            .on_hover_text("Adjust the visibility of bar, beat, and subdivision lines");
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
        ui.horizontal(|ui| {
            if ui.button("Rescan folders").clicked() {
                self.library.reindex();
            }
            if ui.button("Rescan VST3 plug-ins").clicked() {
                self.library.rescan_plugins();
            }
        });
        if !self.library.plugin_scan_status.is_empty() {
            ui.label(
                RichText::new(&self.library.plugin_scan_status)
                    .color(control_skin::palette(ui.ctx()).ink(MUTED)),
            );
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
