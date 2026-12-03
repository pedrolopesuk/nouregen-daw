mod arrangement;
mod assistant;
mod browser;
mod clip;
mod control_skin;
mod hardware;
mod icons;
mod piano;
mod preferences;
mod rack;
mod wave_peaks;
pub(crate) use control_skin::{ControlParts, ControlSet, WorkspaceTheme};
pub(crate) use design::MeterHold;
pub(crate) use preferences::Preferences;
mod design;
use self::design::*;

use crate::{
    app::{DetailPane, Selection, View, Workstation},
    arranger::{Point, Ripple},
    browser::AssetKey,
    effects::MASTER as MASTER_CHANNEL,
    engine::Command,
    input::InputChannels,
    midi_editor::{EditMode, NoteDrag, limit_movement},
    project::{COLORS, Clip, Instrument, MAX_BEAT, Note, Source},
};
use eframe::egui::{
    self, Align, Align2, Color32, Context, FontId, Frame, Layout, Margin, Painter, Pos2, Rect,
    Response, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

const SHELL: Color32 = Color32::from_gray(48);
const PANEL: Color32 = Color32::from_gray(41);
const CANVAS: Color32 = Color32::from_gray(33);
const LINE: Color32 = Color32::from_rgb(61, 65, 68);
const MUTED: Color32 = Color32::from_rgb(163, 171, 175);
const TEXT: Color32 = Color32::from_rgb(232, 235, 236);
const BLUE: Color32 = Color32::from_rgb(139, 199, 232);
const MINT: Color32 = Color32::from_rgb(119, 211, 162);
const HEAD: f32 = 232.0;
const INSPECTOR: f32 = 264.0;
const INSPECTOR_MIN: f32 = 206.0;
const INSPECTOR_MAX: f32 = 560.0;
const SECTION_GAP: i8 = 4;
const PANE_GAP: i8 = 6;
const PANE_RADIUS: u8 = 7;
const CONTENT_RADIUS: u8 = PANE_RADIUS - 3;
const CONTROL_RADIUS: u8 = 3;
const CONTROL_HEIGHT: f32 = 25.0;
const CONTROL_GAP: f32 = 5.0;
const SESSION_COUNTER_WIDTH: f32 = 220.0;
const ARRANGEMENT_COUNTER_WIDTH: f32 = 405.0;
const COUNTER_HEIGHT: f32 = 42.0;

struct DeviceDrag(usize);

fn resize_vertical_section(
    ui: &Ui,
    id: egui::Id,
    grip: Rect,
    current_height: f32,
    limits: std::ops::RangeInclusive<f32>,
    label: &str,
) {
    let response = ui
        .interact(grip, id, Sense::click_and_drag())
        .on_hover_and_drag_cursor(egui::CursorIcon::ResizeVertical)
        .on_hover_text(label);
    let palette = control_skin::palette(ui.ctx());
    ui.painter().rect_filled(
        Rect::from_center_size(grip.center(), vec2(24.0, 2.0)),
        1,
        palette.ink(if response.hovered() || response.dragged() {
            BLUE
        } else {
            MUTED
        }),
    );
    if response.double_clicked() {
        ui.ctx().data_mut(|data| data.remove::<f32>(id));
    } else if (response.dragged() || response.drag_stopped())
        && let Some(delta) = response.total_drag_delta()
    {
        let origin = id.with("start");
        ui.ctx().data_mut(|data| {
            if response.drag_started() {
                data.insert_temp(origin, current_height);
            }
            if let Some(start) = data.get_temp::<f32>(origin) {
                let next = (start - delta.y).clamp(*limits.start(), *limits.end());
                data.insert_temp(id, next);
            }
        });
        ui.ctx().request_repaint();
    }
}

fn track_color(index: usize) -> Color32 {
    let [r, g, b] = COLORS[index % COLORS.len()];
    Color32::from_rgb(r, g, b)
}

fn frame(fill: Color32, x: i8, y: i8) -> Frame {
    Frame::new()
        .fill(fill)
        .inner_margin(Margin::symmetric(x, y))
}

fn caption(ui: &mut Ui, text: impl Into<String>) {
    ui.label(
        RichText::new(text)
            .size(11.5)
            .color(control_skin::palette(ui.ctx()).ink(MUTED))
            .strong(),
    );
}

fn mono(ui: &mut Ui, text: impl Into<String>, size: f32, color: Color32) {
    ui.label(
        RichText::new(text)
            .monospace()
            .size(size)
            .color(control_skin::palette(ui.ctx()).ink(color)),
    );
}

fn text(p: &Painter, at: Pos2, align: Align2, value: impl ToString, size: f32, color: Color32) {
    let density = p.pixels_per_point();
    let at = pos2(
        (at.x * density).round() / density,
        (at.y * density).round() / density,
    );
    p.text(
        at,
        align,
        value,
        FontId::proportional(size),
        control_skin::palette(p.ctx()).ink(color),
    );
}

fn compact(ui: &mut Ui, label: &str, active: bool) -> Response {
    let palette = control_skin::palette(ui.ctx());
    let content = RichText::new(label)
        .size(11.7)
        .color(control_skin::palette(ui.ctx()).ink(TEXT));
    let response = if active {
        ui.add(
            egui::Button::new(content)
                .fill(palette.selected())
                .stroke(Stroke::new(1.0_f32, palette.focus_border())),
        )
    } else {
        ui.add(
            egui::Button::new(content)
                .fill(palette.shell)
                .stroke(Stroke::new(1.0_f32, palette.control_border())),
        )
    };
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn instrument_menu(ui: &mut Ui) -> Option<Option<Instrument>> {
    let mut result = None;
    for instrument in Instrument::ALL {
        if ui.button(format!("{instrument:?} · MIDI")).clicked() {
            result = Some(Some(instrument));
            ui.close();
        }
    }
    ui.separator();
    if ui.button("Audio track").clicked() {
        result = Some(None);
        ui.close();
    }
    result
}

impl Workstation {
    pub fn draw(&mut self, ctx: &Context) {
        self.control_set
            .install(ctx, self.custom_controls, self.workspace_theme);
        let palette = control_skin::palette(ctx);
        ctx.layer_painter(egui::LayerId::background()).rect_filled(
            ctx.content_rect(),
            0,
            palette.workspace(),
        );
        egui::TopBottomPanel::top("transport")
            .show_separator_line(false)
            .frame(frame(palette.shell, 12, 5))
            .show(ctx, |ui| self.transport(ui));
        if self.view != View::Arrangement && self.arrange.seek_preview.is_some() {
            self.arrange.drag = None;
            self.end_playhead_drag(false, false);
        }
        egui::TopBottomPanel::top("workspace-top")
            .exact_height(f32::from(PANE_GAP))
            .show_separator_line(false)
            .frame(Frame::NONE)
            .show(ctx, |_| {});
        egui::TopBottomPanel::bottom("status")
            .exact_height(32.0 + 2.0 * f32::from(PANE_GAP))
            .show_separator_line(false)
            .frame(Frame::NONE.inner_margin(Margin::same(PANE_GAP)))
            .show(ctx, |ui| self.status_bar(ui));
        for rail in [
            egui::SidePanel::left("workspace-left"),
            egui::SidePanel::right("workspace-right"),
        ] {
            rail.exact_width(f32::from(PANE_GAP))
                .resizable(false)
                .show_separator_line(false)
                .frame(Frame::NONE)
                .show(ctx, |_| {});
        }
        let library_fits = self.library_fits_beside_assistant(ctx);
        if self.full_height_library && library_fits {
            self.library_dock(ctx);
        }
        self.assistant_dock(ctx);
        self.detail_docks(ctx);
        if !self.full_height_library && library_fits {
            self.library_dock(ctx);
        }
        self.floating_device(ctx);
        egui::CentralPanel::default()
            .frame(frame(palette.panel, 0, 0).corner_radius(PANE_RADIUS))
            .show(ctx, |ui| {
                let bounds = ui.available_rect_before_wrap().intersect(ui.clip_rect());
                if self.view == View::Arrangement {
                    self.arrangement(ui);
                } else {
                    self.session(ui);
                }
                round_content(ui.painter(), bounds, PANE_RADIUS, palette.workspace());
            });
        self.preferences_window(ctx);
        if let Some(index) = self.custom_controls_window {
            let mut open = true;
            let set = ControlSet::CUSTOM[index];
            egui::Window::new(format!("Edit {}", set.label()))
                .open(&mut open)
                .collapsible(false)
                .show(ctx, |ui| {
                    if self.custom_controls[index].edit(ui) {
                        self.control_set = set;
                        set.install(ctx, self.custom_controls, self.workspace_theme);
                        set.save(self.custom_controls);
                    }
                });
            if !open {
                self.custom_controls_window = None;
            }
        }
        if self.shortcut_open {
            self.show_shortcuts(ctx);
        }
        if self.arrange.rename && self.view == View::Arrangement {
            self.show_detail(DetailPane::Clip, false);
            if self.selection.is_none() {
                self.arrange.rename = false;
            }
        }
        if let Some(mut beats) = self.arrange.silence {
            let mut close = false;
            egui::Window::new("Insert silence")
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Duration");
                        ui.add(
                            egui::DragValue::new(&mut beats)
                                .range(0.015625..=MAX_BEAT)
                                .speed(0.05)
                                .fixed_decimals(3)
                                .suffix(" beats"),
                        );
                    });
                    ui.horizontal(|ui| {
                        if ui.button("Insert").clicked()
                            || ui.input(|i| i.key_pressed(egui::Key::Enter))
                        {
                            self.arrange_ripple(Ripple::Insert, Some(beats));
                            close = true;
                        }
                        if ui.button("Cancel").clicked()
                            || ui.input(|i| i.key_pressed(egui::Key::Escape))
                        {
                            close = true;
                        }
                    });
                });
            self.arrange.silence = (!close).then_some(beats);
        }
        if self.loop_settings {
            let mut open = true;
            egui::Window::new("Arrangement loop")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    let mut start = self.project.loop_start;
                    let mut end = self.project.loop_end;
                    ui.horizontal(|ui| {
                        ui.label("Start beat");
                        if ui
                            .add(
                                egui::DragValue::new(&mut start)
                                    .range(0.0..=end - 0.00001)
                                    .speed(0.05)
                                    .max_decimals(4),
                            )
                            .changed()
                        {
                            self.gesture();
                            self.project.loop_start = start;
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("End beat");
                        if ui
                            .add(
                                egui::DragValue::new(&mut end)
                                    .range(start + 0.00001..=MAX_BEAT)
                                    .speed(0.05)
                                    .max_decimals(4),
                            )
                            .changed()
                        {
                            self.gesture();
                            self.project.loop_end = end;
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Length");
                        let mut length = self.project.loop_end - self.project.loop_start;
                        if ui
                            .add(
                                egui::DragValue::new(&mut length)
                                    .range(
                                        crate::project::MIN_BEATS
                                            ..=MAX_BEAT - self.project.loop_start,
                                    )
                                    .speed(0.05)
                                    .suffix(" beats"),
                            )
                            .changed()
                        {
                            self.gesture();
                            self.project.loop_end = self.project.loop_start + length;
                        }
                    });
                });
            self.loop_settings = open;
        }
    }

    fn library_max_width(window: f32) -> f32 {
        (window * if window < 1100.0 { 0.32 } else { 0.41 }).clamp(245.0, 520.0)
    }

    fn library_width_at(&self, window: f32) -> f32 {
        self.library_width
            .unwrap_or(if window < 1050.0 { 246.0 } else { 332.0 })
            .clamp(222.0, Self::library_max_width(window))
    }

    fn library_fits_beside_assistant(&self, ctx: &Context) -> bool {
        let width = ctx.content_rect().width();
        !self.assistant.visible || width - self.library_width_at(width) >= 835.0
    }

    fn library_dock(&mut self, ctx: &Context) {
        if !self.browser {
            return;
        }
        let window = ctx.content_rect().width();
        let upper = Self::library_max_width(window);
        let width = self.library_width_at(window);
        let panel = egui::SidePanel::left("library")
            .exact_width(width)
            .resizable(false)
            .show_separator_line(false)
            .frame(frame(control_skin::palette(ctx).panel, 10, 9).corner_radius(PANE_RADIUS))
            .show(ctx, |ui| {
                let content = ui.available_rect_before_wrap();
                ui.set_min_size(content.size());
                let panel = ui.clip_rect();
                let list_right = panel.right() - 1.0;
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("library-content")
                        .max_rect(content),
                );
                child.set_clip_rect(
                    Rect::from_min_max(
                        pos2(panel.left() + 1.0, content.top()),
                        pos2(list_right, content.bottom()),
                    )
                    .intersect(panel),
                );
                self.library(&mut child, list_right);
                panel
            })
            .inner;
        egui::SidePanel::left("library-gutter")
            .exact_width(f32::from(PANE_GAP))
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::NONE)
            .show(ctx, |ui| {
                let hit = ui.available_rect_before_wrap();
                let grip = ui
                    .interact(hit, ui.id().with("width-resize"), Sense::click_and_drag())
                    .on_hover_and_drag_cursor(egui::CursorIcon::ResizeHorizontal)
                    .on_hover_text("Drag to resize Library. Double-click to reset width.");
                if grip.drag_started()
                    && let Some(origin) = ui.input(|i| i.pointer.press_origin())
                {
                    ui.ctx()
                        .data_mut(|data| data.insert_temp(grip.id, panel.right() - origin.x));
                }
                if grip.double_clicked() {
                    self.library_width = Some(if window < 1050.0 { 246.0 } else { 332.0 });
                } else if (grip.dragged() || grip.drag_stopped())
                    && let Some(at) = grip.interact_pointer_pos()
                {
                    let offset = ui
                        .ctx()
                        .data_mut(|data| data.get_temp::<f32>(grip.id).unwrap_or(0.0));
                    self.library_width = Some((at.x - panel.left() + offset).clamp(222.0, upper));
                    ctx.request_repaint();
                }
                if self.library.persist_workspace
                    && (grip.drag_stopped() || grip.double_clicked())
                    && let Some(width) = self.library_width
                {
                    crate::browser::save_width(width);
                }
            });
    }

    fn detail_docks(&mut self, ctx: &Context) {
        let window = ctx.content_rect().height();
        if self.editor && self.devices {
            self.detail_dock(
                ctx,
                "stacked-device-dock",
                DetailPane::Devices,
                218.0,
                110.0..=(window * 0.27).clamp(140.0, 240.0),
            );
            self.detail_dock(
                ctx,
                "stacked-clip-dock",
                DetailPane::Clip,
                195.0,
                150.0..=(window * 0.25).clamp(155.0, 300.0),
            );
        } else if self.editor || self.devices {
            let max = ((window - 650.0) * 0.76 + 221.0).clamp(211.0, 380.0);
            if self.editor {
                self.detail_dock(ctx, "detail-clip", DetailPane::Clip, 258.0, 160.0..=max);
            } else {
                self.detail_dock(
                    ctx,
                    "detail-devices",
                    DetailPane::Devices,
                    219.0,
                    106.0..=max,
                );
            }
        }
    }

    fn detail_dock(
        &mut self,
        ctx: &Context,
        panel: &'static str,
        pane: DetailPane,
        initial_height: f32,
        range: std::ops::RangeInclusive<f32>,
    ) {
        let id = egui::Id::new(panel).with("height");
        let limits = |value: f32| value.clamp(*range.start(), *range.end());
        let height = limits(
            ctx.data(|data| data.get_temp::<f32>(id))
                .unwrap_or(initial_height),
        );
        let gap = f32::from(PANE_GAP);
        egui::TopBottomPanel::bottom(panel)
            .exact_height(height)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::NONE.inner_margin(Margin {
                top: PANE_GAP,
                ..Margin::ZERO
            }))
            .show(ctx, |ui| {
                let bounds = ui.clip_rect();
                self.dock_contents(ui, pane);
                let grab = Rect::from_min_size(bounds.min, vec2(bounds.width(), gap));
                let grip = ui
                    .interact(grab, id.with("grip"), Sense::drag())
                    .on_hover_and_drag_cursor(egui::CursorIcon::ResizeVertical);
                if grip.drag_started()
                    && let Some(origin) = ui.input(|input| input.pointer.press_origin())
                {
                    ctx.data_mut(|data| data.insert_temp(id.with("offset"), origin.y - grab.top()));
                }
                if (grip.dragged() || grip.drag_stopped())
                    && let Some(pointer) = grip.interact_pointer_pos()
                {
                    let offset = ctx
                        .data(|data| data.get_temp::<f32>(id.with("offset")))
                        .unwrap_or(gap * 0.5);
                    let next = limits(bounds.bottom() - pointer.y + offset);
                    if (next - height).abs() > 0.25 {
                        ctx.data_mut(|data| data.insert_temp(id, next));
                        ctx.request_repaint();
                    }
                }
            });
    }

    fn dock_contents(&mut self, ui: &mut Ui, pane: DetailPane) {
        let rect = ui.available_rect_before_wrap().intersect(ui.clip_rect());
        ui.set_min_size(rect.size());
        ui.painter()
            .rect_filled(rect, PANE_RADIUS, control_skin::palette(ui.ctx()).panel);
        let rect = rect.shrink(3.0);
        let mut contents = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(if pane == DetailPane::Clip {
                    "clip"
                } else {
                    "devices"
                })
                .max_rect(rect),
        );
        contents.set_clip_rect(rect);
        match pane {
            DetailPane::Clip => self.detail(&mut contents),
            DetailPane::Devices => self.device_detail(&mut contents),
        }
        round_content(
            ui.painter(),
            rect,
            CONTENT_RADIUS,
            control_skin::palette(ui.ctx()).panel,
        );
    }

    fn detail_toggle(&mut self, ui: &Ui, response: Response, pane: DetailPane, visible: bool) {
        let alt = ui.input(|i| i.modifiers.alt);
        if response.clicked() {
            self.show_detail(pane, alt);
        }
        response.context_menu(|ui| {
            if ui
                .button(if visible { "Hide panel" } else { "Show panel" })
                .clicked()
            {
                self.toggle_detail(pane);
                ui.close();
            }
            if ui.button("Show both panels").clicked() {
                self.editor = true;
                self.devices = true;
                self.detail_focus = pane;
                ui.close();
            }
        });
    }

    fn device_detail(&mut self, ui: &mut Ui) {
        let target = if self.device_master {
            MASTER_CHANNEL
        } else {
            self.track
        };
        let active = self.project.tracks.get(self.track);
        let can_track = active.is_some();
        let icon_color = if target == MASTER_CHANNEL {
            AMBER
        } else {
            active.map_or(BLUE, |t| track_color(t.color))
        };
        if target != MASTER_CHANNEL && !can_track {
            if ui.button("Open Master devices").clicked() {
                self.select_master();
            }
            return;
        }
        let height = ui.available_height();
        let (chain, drop_target) =
            ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
        let hovering = drop_target
            .dnd_hover_payload::<AssetKey>()
            .is_some_and(|key| key.is_plugin() || matches!(*key, AssetKey::Builtin(_)));
        if hovering && let Some(key) = drop_target.dnd_release_payload::<AssetKey>() {
            match &*key {
                AssetKey::Plugin(path) => self.add_effect(path.clone(), target),
                AssetKey::PluginClass(path, uid) => {
                    self.add_plugin_class(path.clone(), Some(uid.clone()), target)
                }
                AssetKey::Builtin(index) => self.add_builtin(*index, target),
                _ => {}
            }
        }
        drop_target.context_menu(|ui| self.device_chain_menu(ui, target));
        let p = ui.painter();
        let palette = control_skin::palette(ui.ctx());
        p.rect_filled(chain, CONTENT_RADIUS, palette.canvas);
        if hovering {
            p.rect_stroke(
                chain,
                CONTENT_RADIUS,
                Stroke::new(1.5_f32, MINT),
                StrokeKind::Inside,
            );
        }
        let strip_bounds = chain.shrink2(vec2(7.0, 4.0));
        let mut strip = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("device-chain", target))
                .max_rect(strip_bounds),
        );
        strip.set_clip_rect(strip_bounds.intersect(ui.clip_rect()));
        let indices: Vec<usize> = self
            .project
            .effects
            .iter()
            .enumerate()
            .filter_map(|(i, x)| (x.target == target).then_some(i))
            .collect();
        let (midi_devices, audio_devices): (Vec<_>, Vec<_>) =
            indices.iter().copied().partition(|&index| {
                crate::core_library::identify(&self.project.effects[index])
                    .is_some_and(|device| device.midi)
            });
        egui::ScrollArea::horizontal()
            .id_salt(("devices", target))
            .auto_shrink([false, false])
            .show_viewport(&mut strip, |ui, viewport| {
                let expanded = self.show_device_parameters && viewport.height() >= rack::TALL;
                ui.spacing_mut().item_spacing.x = rack::GAP;
                ui.horizontal_top(|ui| {
                    for (order, &index) in midi_devices.iter().enumerate() {
                        self.effect_device(ui, index, order, &midi_devices, expanded);
                    }
                    if target != MASTER_CHANNEL {
                        self.source_device(ui, target, icon_color, expanded);
                    }
                    for (order, &index) in audio_devices.iter().enumerate() {
                        self.effect_device(ui, index, order, &audio_devices, expanded);
                    }
                    rack::card(ui, "add-device", rack::Width::Utility, |ui, card| {
                        let response = ui.interact(card, ui.id().with("browse"), Sense::click());
                        response.context_menu(|ui| self.device_chain_menu(ui, target));
                        rack::title(ui, card, "Add device");
                        text(
                            ui.painter(),
                            card.center() + vec2(0.0, 9.0),
                            Align2::CENTER_CENTER,
                            "+",
                            19.0,
                            if response.hovered() { BLUE } else { MUTED },
                        );
                        if response
                            .on_hover_text("Browse devices or drop one here")
                            .clicked()
                        {
                            self.browser = true;
                            self.library.navigate(crate::browser::Scope::AudioEffects);
                        }
                    });
                    self.device_output(ui, target, expanded, icon_color);
                });
            });
    }

    fn device_chain_menu(&mut self, ui: &mut Ui, target: usize) {
        for (label, scope) in [
            ("Browse audio effects", crate::browser::Scope::AudioEffects),
            ("Browse MIDI effects", crate::browser::Scope::MidiEffects),
            ("Browse plug-ins", crate::browser::Scope::Plugins),
        ] {
            if ui.button(label).clicked() {
                self.browser = true;
                self.library.navigate(scope);
                ui.close();
            }
        }
        ui.menu_button("Load VST3", |ui| {
            for (label, bundle) in [("Plug-in file…", false), ("Bundle folder…", true)] {
                if ui.button(label).clicked() {
                    self.browse_effect(target, bundle);
                    ui.close();
                }
            }
        });
        ui.separator();
        if ui
            .checkbox(&mut self.show_device_parameters, "Show inline controls")
            .changed()
        {
            ui.close();
        }
        if target == MASTER_CHANNEL {
            if self.project.tracks.get(self.track).is_some()
                && ui.button("Selected track devices").clicked()
            {
                self.device_master = false;
                ui.close();
            }
        } else if ui.button("Master devices").clicked() {
            self.select_master();
            ui.close();
        }
    }

    fn source_device(&mut self, ui: &mut Ui, track_index: usize, color: Color32, expanded: bool) {
        let start = self.project.tracks[track_index].instrument;
        let mut instrument = start;
        let width = if start.is_some() {
            rack::Width::Narrow
        } else {
            rack::Width::Standard
        };
        rack::card(ui, ("source", track_index), width, |ui, card| {
            let title = rack::title(
                ui,
                card,
                if start.is_some() {
                    "Instrument"
                } else {
                    "Audio input"
                },
            );
            track_icon(
                ui.painter(),
                title.rect.left_center() + vec2(10.0, 0.0),
                start,
                color,
            );
            ui.add_space(4.0);
            if let Some(current) = start {
                egui::ComboBox::from_id_salt(("source-instrument", track_index))
                    .selected_text(crate::browser::instrument_name(
                        Instrument::ALL
                            .iter()
                            .position(|&kind| kind == current)
                            .unwrap(),
                    ))
                    .width(136.0)
                    .show_ui(ui, |ui| {
                        for (i, option) in Instrument::ALL.into_iter().enumerate() {
                            ui.selectable_value(
                                &mut instrument,
                                Some(option),
                                crate::browser::instrument_name(i),
                            );
                        }
                    });
                if expanded {
                    ui.add_space(14.0);
                    caption(ui, "Track signal");
                    let (meter, _) =
                        ui.allocate_exact_size(vec2(width.points() - 17.0, 9.0), Sense::hover());
                    level_strip(ui.painter(), meter, self.track_peak(track_index), false);
                }
            } else if expanded {
                self.audio_input_panel(ui, track_index);
            } else {
                ui.menu_button("Input and monitoring", |ui| {
                    self.audio_input_panel(ui, track_index)
                });
            }
        });
        if instrument != start {
            self.edit();
            self.project.tracks[track_index].instrument = instrument;
        }
    }

    fn track_peak(&self, target: usize) -> f32 {
        self.engine
            .as_ref()
            .map_or(0.0, |engine| engine.meter.peak(target))
    }

    fn audio_input_panel(&mut self, ui: &mut Ui, track: usize) {
        let mut route = self.project.input_route(track);
        let old = route.clone();
        let settings = self
            .input_devices
            .get_or_insert_with(crate::input::devices)
            .clone();
        let (default, devices) = settings;
        let recording = self.is_recording();
        let active = self.monitoring_track() == Some(track);
        let armed = self.armed_input == Some(track);
        ui.add_enabled_ui(!recording, |ui| {
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt(("input-device", track))
                    .width(172.0)
                    .selected_text(route.device.as_deref().unwrap_or("Preferred input"))
                    .show_ui(ui, |ui| {
                        let preferred = self.default_input.as_deref().unwrap_or("System default");
                        ui.selectable_value(
                            &mut route.device,
                            None,
                            format!("Preferred · {preferred}"),
                        );
                        for device in &devices {
                            ui.selectable_value(
                                &mut route.device,
                                Some(device.name.clone()),
                                &device.name,
                            );
                        }
                    });
                if compact(ui, "↻", false)
                    .on_hover_text("Refresh input devices")
                    .clicked()
                {
                    self.input_devices = Some(crate::input::devices());
                }
            });
            if old.device != route.device {
                route.channels = InputChannels::DefaultPair;
            }
            let count = route
                .device
                .as_ref()
                .or(self.default_input.as_ref())
                .and_then(|name| devices.iter().find(|d| &d.name == name))
                .map_or(default, |dev| dev.channels);
            let selection = match route.channels {
                InputChannels::DefaultPair => "Default channels".into(),
                InputChannels::Mono(i) => format!("Mono {}", i + 1),
                InputChannels::Stereo(i) => format!("Stereo {}–{}", i + 1, i + 2),
            };
            egui::ComboBox::from_id_salt(("input-channels", track))
                .width(172.0)
                .selected_text(selection)
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut route.channels,
                        InputChannels::DefaultPair,
                        "Default channels",
                    );
                    for i in 0..count {
                        ui.selectable_value(
                            &mut route.channels,
                            InputChannels::Mono(i),
                            format!("Mono {}", i + 1),
                        );
                    }
                    for i in (0..count.saturating_sub(1)).step_by(2) {
                        ui.selectable_value(
                            &mut route.channels,
                            InputChannels::Stereo(i),
                            format!("Stereo {}–{}", i + 1, i + 2),
                        );
                    }
                });
        });
        if old != route {
            self.set_input(track, route);
        }
        ui.horizontal(|ui| {
            if compact(ui, if armed { "Armed" } else { "Arm" }, armed)
                .on_hover_text("Record arm · Shift+F9")
                .clicked()
            {
                self.arm_input(track);
            }
            if ui
                .add_enabled(
                    !recording,
                    egui::Button::new(if active { "Monitor on" } else { "Monitor off" })
                        .selected(active),
                )
                .on_hover_text("Pass this input to the stereo output")
                .clicked()
            {
                self.toggle_input_monitor(track);
            }
        });
        let (meter, _) = ui.allocate_exact_size(vec2(212.0, 7.0), Sense::hover());
        level_strip(ui.painter(), meter, self.input_peak(track), false);
    }

    fn effect_device(
        &mut self,
        ui: &mut Ui,
        index: usize,
        order: usize,
        chain: &[usize],
        expanded: bool,
    ) {
        let effect = &self.project.effects[index];
        let enabled = effect.enabled;
        let name = effect.name.clone();
        let device = crate::core_library::identify(effect);
        let count = effect.controls.len();
        let width = if device.is_some() && count > 4 {
            rack::Width::Wide
        } else {
            rack::Width::Standard
        };
        let native_editor = device.is_none()
            && self
                .engine
                .as_ref()
                .and_then(|engine| engine.plugin_editors.get(index))
                .copied()
                .unwrap_or(false);
        let accent = if device.is_some_and(|d| d.midi) {
            MINT
        } else if device.is_some() {
            AMBER
        } else {
            BLUE
        };
        let mut mutation = None;
        let opened =
            self.plugin_windows.contains_key(&index) || self.floating_effect == Some(index);
        let card = rack::card(ui, ("effect", index), width, |ui, _| {
            ui.horizontal(|ui| {
                let (led, power) =
                    ui.allocate_exact_size(vec2(20.0, CONTROL_HEIGHT), Sense::click());
                let lamp = if enabled {
                    accent
                } else {
                    MUTED.gamma_multiply(0.45)
                };
                ui.painter().circle(
                    led.center(),
                    4.5,
                    lamp,
                    Stroke::new(
                        1.0_f32,
                        lamp.lerp_to_gamma(
                            TEXT,
                            if power.hovered() || power.has_focus() {
                                0.6
                            } else {
                                0.2
                            },
                        ),
                    ),
                );
                let hint = if enabled {
                    "Bypass device"
                } else {
                    "Enable device"
                };
                power.widget_info(|| {
                    egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, enabled, hint)
                });
                if power
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(hint)
                    .clicked()
                {
                    mutation = Some((0, index, index));
                }
                ui.add_space(34.0);
                let (title_rect, title) = ui.allocate_exact_size(
                    vec2(width.points() - 138.0, CONTROL_HEIGHT),
                    Sense::drag(),
                );
                let p = ui.painter();
                let ink = control_skin::palette(ui.ctx()).ink(TEXT);
                let mut job = egui::text::LayoutJob::simple(
                    name.clone(),
                    FontId::proportional(12.0),
                    ink,
                    title_rect.width(),
                );
                job.wrap.max_rows = 1;
                let galley = p.layout_job(job);
                p.galley(title_rect.center() - galley.size() * 0.5, galley, ink);
                title.dnd_set_drag_payload(DeviceDrag(index));
                title
                    .on_hover_and_drag_cursor(egui::CursorIcon::Grab)
                    .on_hover_text(format!("{name} · Drag to reorder"));
                let hint = match (device.is_some(), opened) {
                    (true, false) => "Open device controls in a separate window",
                    (true, true) => "Close device controls",
                    (false, false) => "Open VST3 editor",
                    (false, true) => "Close VST3 editor",
                };
                if icons::button(
                    ui,
                    if opened {
                        icons::Icon::Close
                    } else {
                        icons::Icon::Window
                    },
                    opened,
                    true,
                    hint,
                )
                .clicked()
                {
                    if opened && self.floating_effect == Some(index) {
                        self.floating_effect = None;
                    } else if device.is_some() {
                        self.floating_effect = Some(index);
                    } else {
                        self.toggle_plugin_window(index);
                    }
                }
                let menu = icons::button(ui, icons::Icon::More, false, true, "Device options");
                egui::Popup::menu(&menu).show(|ui| {
                    ui.menu_button("Parameters", |ui| {
                        ui.set_min_width(285.0);
                        self.effect_parameter_list(ui, index);
                    });
                    if order > 0 && ui.button("Move earlier").clicked() {
                        mutation = Some((1, index, chain[order - 1]));
                        ui.close();
                    }
                    if order + 1 < chain.len() && ui.button("Move later").clicked() {
                        mutation = Some((1, index, chain[order + 1]));
                        ui.close();
                    }
                    if ui.button("Remove device").clicked() {
                        mutation = Some((2, index, index));
                        ui.close();
                    }
                });
            });
            if expanded && let Some(device) = device {
                let height = (ui.available_height() - 86.0).max(47.0);
                if !self.stock_display(ui, index, device, height) {
                    ui.add_space(((ui.available_height() - 76.0) * 0.4).max(5.0));
                }
                self.stock_controls(ui, index, device, accent);
            } else if expanded && native_editor && count > 0 {
                self.effect_xy_pad(ui, index, accent);
            } else if expanded && count > 0 {
                egui::ScrollArea::vertical()
                    .max_height(rack::TALL - 43.0)
                    .show(ui, |ui| {
                        for parameter in 0..count {
                            self.inline_device_parameter(ui, index, parameter);
                        }
                    });
            } else {
                caption(ui, device.map_or("VST3", |d| d.family));
            }
        });
        let drop_zone = card.expand2(vec2(rack::GAP * 0.5, 0.0));
        if ui.rect_contains_pointer(drop_zone)
            && let Some(source) = egui::DragAndDrop::payload::<DeviceDrag>(ui.ctx())
            && let Some(from) = chain.iter().position(|&i| i == source.0)
            && let Some(pointer) = ui.input(|input| input.pointer.hover_pos())
        {
            let after = pointer.x >= card.center().x;
            let insertion = order + usize::from(after);
            let destination = insertion - usize::from(from < insertion);
            if from != destination {
                let x = if after { card.right() } else { card.left() };
                ui.painter()
                    .vline(x, card.y_range(), Stroke::new(2.0_f32, BLUE));
                if ui.input(|input| input.pointer.primary_released()) {
                    egui::DragAndDrop::take_payload::<DeviceDrag>(ui.ctx());
                    mutation = Some((1, source.0, chain[destination]));
                }
            }
        }
        if mutation.is_some() {
            self.effect_mutation = mutation;
        }
    }

    fn stock_controls(
        &mut self,
        ui: &mut Ui,
        index: usize,
        device: crate::core_library::Device,
        accent: Color32,
    ) {
        let count = self.project.effects[index].controls.len();
        let width =
            count as f32 * (54.0 + ui.spacing().item_spacing.x) - ui.spacing().item_spacing.x;
        if width <= ui.available_width() {
            let inset = (ui.available_width() - width) * 0.5;
            ui.horizontal(|ui| {
                ui.add_space(inset);
                for parameter in 0..count {
                    self.stock_knob(ui, index, parameter, device, accent);
                }
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                for parameter in 0..count {
                    self.stock_knob(ui, index, parameter, device, accent);
                }
            });
        }
    }

    fn stock_display(
        &self,
        ui: &mut Ui,
        index: usize,
        device: crate::core_library::Device,
        height: f32,
    ) -> bool {
        match device.id {
            "peak-limiter" | "compressor" => self.dynamics_panel(ui, index, device, height),
            "eq" | "echo" | "room-reverb" => {
                let effect = &self.project.effects[index];
                let values = std::array::from_fn::<f32, 3, _>(|i| device.value(effect, i));
                let palette = control_skin::palette(ui.ctx());
                let (plot, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
                let p = ui.painter();
                control_skin::well(p, plot, CONTENT_RADIUS);
                let body = plot.shrink2(vec2(7.0, 5.0));
                let axis = Rect::from_min_max(body.min, body.right_bottom() - vec2(0.0, 12.0));
                for i in 1..4 {
                    let t = i as f32 * 0.25;
                    let stroke = Stroke::new(1.0_f32, palette.grid_ink(22));
                    p.vline(axis.left() + t * axis.width(), axis.y_range(), stroke);
                    p.hline(axis.x_range(), axis.bottom() - t * axis.height(), stroke);
                }
                let point = |t: f32, y: f32| {
                    pos2(
                        axis.left() + t * axis.width(),
                        axis.bottom() - y * axis.height(),
                    )
                };
                let (left, right): (&str, String) = match device.id {
                    "eq" => {
                        let rate = self.engine.as_ref().map_or(48_000, |engine| engine.rate) as f32;
                        let gains = values.map(|db| 10_f32.powf(db / 20.0));
                        let one_pole = |hz: f32, omega: f32| {
                            let z = (-std::f32::consts::TAU * hz.min(rate * 0.45) / rate).exp();
                            let real = 1.0 - z * omega.cos();
                            let imag = z * omega.sin();
                            let norm = (1.0 - z) / (real * real + imag * imag);
                            [real * norm, -imag * norm]
                        };
                        let curve = (0..=84)
                            .map(|i| {
                                let t = i as f32 / 84.0;
                                let freq = 20.0 * 1000_f32.powf(t);
                                let omega = std::f32::consts::TAU * freq / rate;
                                let low = one_pole(220.0, omega);
                                let high = one_pole(3200.0, omega);
                                let a = gains[0] - gains[1];
                                let b = gains[1] - gains[2];
                                let re = gains[2] + a * low[0] + b * high[0];
                                let im = a * low[1] + b * high[1];
                                let db = 20.0 * re.hypot(im).max(0.0001).log10();
                                point(t, (0.5 + db / 36.0).clamp(0.0, 1.0))
                            })
                            .collect();
                        p.add(egui::Shape::line(
                            curve,
                            Stroke::new(1.5_f32, palette.ink(MINT)),
                        ));
                        ("20 Hz", "20 kHz".into())
                    }
                    "echo" => {
                        for tap in 1..=8 {
                            let amp = (values[1] * 0.01).powi(tap - 1);
                            let time = tap as f32 / 9.0;
                            p.line_segment(
                                [point(time, 0.0), point(time, amp)],
                                Stroke::new(
                                    2.0_f32,
                                    palette.ink(if tap % 2 == 1 { BLUE } else { MINT }),
                                ),
                            );
                        }
                        ("Echo taps", format!("{:.0} ms apart", values[0]))
                    }
                    _ => {
                        let duration = values[1];
                        let axis_time = 10.0_f32;
                        let curve = (0..=48)
                            .map(|i| {
                                let t = i as f32 / 48.0;
                                point(t, (1.0 - t * axis_time / duration).max(0.0))
                            })
                            .collect();
                        p.add(egui::Shape::line(
                            curve,
                            Stroke::new(1.5_f32, palette.ink(BLUE)),
                        ));
                        ("Decay setting", format!("{duration:.1} s"))
                    }
                };
                text(p, body.left_bottom(), Align2::LEFT_BOTTOM, left, 9.0, MUTED);
                text(
                    p,
                    body.right_bottom(),
                    Align2::RIGHT_BOTTOM,
                    right,
                    9.0,
                    MUTED,
                );
            }
            _ => return false,
        }
        true
    }

    fn dynamics_panel(
        &self,
        ui: &mut Ui,
        index: usize,
        device: crate::core_library::Device,
        height: f32,
    ) {
        use std::collections::VecDeque;

        // History, reduction scale and control order adapted from Xirius (MIT).
        // Copyright (c) 2026 The Xirius Authors. See licenses/Xirius-MIT.txt.
        let effect = &self.project.effects[index];
        let limiter = device.id == "peak-limiter";
        let threshold = device.value(effect, usize::from(limiter));
        let levels = self
            .engine
            .as_ref()
            .and_then(|engine| {
                let meter = engine.dynamics_meters.get(index)?.as_ref()?;
                effect.enabled.then(|| meter.levels())
            })
            .unwrap_or([0.0, 1.0, 0.0]);
        let palette = control_skin::palette(ui.ctx());
        let (panel, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let graph = Rect::from_min_max(panel.min, panel.right_bottom() - vec2(76.0, 0.0));
        control_skin::well(ui.painter(), graph, CONTENT_RADIUS);
        let axes = graph.shrink2(vec2(4.0, 4.0));
        let db = |sample: f32| 20.0 * sample.max(0.0001).log10();
        let level_y =
            |db: f32| axes.bottom() - ((db + 36.0) / 48.0).clamp(0.0, 1.0) * axes.height();
        let reduction_y =
            |sample| axes.top() + (-db(sample) / 12.0).clamp(0.0, 1.0) * axes.height();
        let p = ui.painter().with_clip_rect(graph);
        for tick in [-24.0, -12.0, 0.0] {
            p.hline(
                axes.x_range(),
                level_y(tick),
                Stroke::new(1.0_f32, palette.grid_ink(26)),
            );
        }
        let limit = level_y(threshold);
        p.hline(
            axes.x_range(),
            limit,
            Stroke::new(1.0_f32, palette.ink(AMBER)),
        );
        let now = ui.input(|input| input.time);
        let revision = self
            .engine
            .as_ref()
            .map_or(0, |engine| engine.plugin_revision);
        let history_id = ui.id().with(("dynamics-history", index, revision));
        let history = ui.ctx().data_mut(|data| {
            let history = data.get_temp_mut_or_default::<VecDeque<(f64, [f32; 3])>>(history_id);
            while history.front().is_some_and(|(time, _)| now - time > 5.0) {
                history.pop_front();
            }
            if history
                .back()
                .is_none_or(|(time, _)| now - time >= 1.0 / 60.0)
            {
                history.push_back((now, levels));
            }
            history.clone()
        });
        if history.len() >= 2 {
            for (channel, ink) in [MUTED, AMBER, MINT].into_iter().enumerate() {
                let points = history
                    .iter()
                    .map(|&(time, values)| {
                        let x = axes.right() - ((now - time) as f32 * 0.2) * axes.width();
                        let y = if channel == 1 {
                            reduction_y(values[channel])
                        } else {
                            level_y(db(values[channel]))
                        };
                        pos2(x, y)
                    })
                    .collect::<Vec<_>>();
                p.add(egui::Shape::line(
                    points,
                    Stroke::new(1.0_f32, palette.ink(ink)),
                ));
            }
        }
        for (channel, (label, ink)) in [("In", MUTED), ("GR", AMBER), ("Out", MINT)]
            .into_iter()
            .enumerate()
        {
            let x = graph.right() + 7.0 + channel as f32 * 23.0;
            let column = Rect::from_min_size(
                pos2(x, panel.top() + 2.0),
                vec2(20.0, panel.height() - 15.0),
            );
            let p = ui.painter();
            let value = db(levels[channel]);
            control_skin::well(p, column, 3);
            let ratio = if channel == 1 {
                (-value / 12.0).clamp(0.0, 1.0)
            } else {
                ((value + 36.0) / 48.0).clamp(0.0, 1.0)
            };
            if ratio > 0.0 {
                let fill = column.shrink(3.0);
                p.rect_filled(
                    Rect::from_min_max(
                        pos2(fill.left(), fill.bottom() - fill.height() * ratio),
                        fill.max,
                    ),
                    1,
                    palette.ink(ink),
                );
            }
            text(
                p,
                column.center_bottom() + vec2(0.0, 7.0),
                Align2::CENTER_CENTER,
                label,
                8.5,
                ink,
            );
        }
    }

    fn effect_xy_pad(&mut self, ui: &mut Ui, index: usize, accent: Color32) {
        let effect = &self.project.effects[index];
        let mut mapped = effect.xy;
        let width = ui.available_width();
        let (rect, response) = ui.allocate_exact_size(vec2(width, 91.0), Sense::click_and_drag());
        let pad = rect.shrink(5.0);
        let by_id = |id: Option<u32>| {
            effect
                .controls
                .iter()
                .position(|control| Some(control.id) == id)
        };
        let axes = mapped.map(by_id);
        let mut values =
            axes.map(|axis| axis.map_or(0.5, |parameter| effect.controls[parameter].value));
        let mut edits = [None; 2];
        if (response.clicked() || response.dragged())
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let cursor = [
                f64::from((pointer.x - pad.left()) / pad.width()),
                f64::from((pad.bottom() - pointer.y) / pad.height()),
            ];
            for (axis, parameter) in axes.into_iter().enumerate() {
                if let Some(parameter) = parameter {
                    let control = &effect.controls[parameter];
                    let mut value = cursor[axis].clamp(0.0, 1.0);
                    if control.steps > 0 {
                        let steps = f64::from(control.steps);
                        value = (value * steps).round() / steps;
                    }
                    if value != control.value {
                        values[axis] = value;
                        edits[axis] = Some((parameter, value));
                    }
                }
            }
        }
        let p = ui.painter();
        let palette = control_skin::palette(ui.ctx());
        control_skin::well(p, rect, CONTENT_RADIUS);
        let grid = palette.control_border().gamma_multiply(0.65);
        for fraction in [0.25, 0.5, 0.75] {
            p.hline(
                pad.x_range(),
                pad.top() + pad.height() * fraction,
                Stroke::new(1.0_f32, grid),
            );
            p.vline(
                pad.left() + pad.width() * fraction,
                pad.y_range(),
                Stroke::new(1.0_f32, grid),
            );
        }
        let point = pos2(
            pad.left() + pad.width() * values[0] as f32,
            pad.bottom() - pad.height() * values[1] as f32,
        );
        if axes.iter().all(Option::is_none) {
            text(
                p,
                pad.center(),
                Align2::CENTER_CENTER,
                "Assign X or Y below",
                11.0,
                MUTED,
            );
        } else {
            let guide = accent.gamma_multiply(0.45);
            if axes[0].is_some() {
                p.vline(point.x, pad.y_range(), Stroke::new(1.0_f32, guide));
            }
            if axes[1].is_some() {
                p.hline(pad.x_range(), point.y, Stroke::new(1.0_f32, guide));
            }
            p.circle_filled(point, 4.5, accent);
        }
        let response = response
            .on_hover_cursor(egui::CursorIcon::Crosshair)
            .on_hover_text(
                "Drag to change assigned parameters. X moves horizontally and Y moves vertically.",
            );
        ui.horizontal(|ui| {
            for (axis, label) in ["X", "Y"].into_iter().enumerate() {
                let other = mapped[1 - axis];
                let name = by_id(mapped[axis])
                    .map_or("Unassigned", |idx| effect.controls[idx].name.as_str());
                ui.label(
                    RichText::new(label)
                        .strong()
                        .color(control_skin::palette(ui.ctx()).ink(MUTED)),
                );
                egui::ComboBox::from_id_salt(("xy-axis", axis))
                    .width((width - 49.0) * 0.5)
                    .truncate()
                    .selected_text(name)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut mapped[axis], None, "Unassigned");
                        for control in &effect.controls {
                            if other != Some(control.id) {
                                ui.selectable_value(
                                    &mut mapped[axis],
                                    Some(control.id),
                                    &control.name,
                                );
                            }
                        }
                    })
                    .response
                    .on_hover_text(format!("Assign the {label} axis · {name}"));
            }
        });
        if mapped != effect.xy {
            self.edit();
            self.project.effects[index].xy = mapped;
        }
        if edits.iter().any(Option::is_some) {
            self.gesture();
            for (parameter, value) in edits.into_iter().flatten() {
                self.project.effects[index].controls[parameter].value = value;
            }
        }
        if response.drag_stopped() || response.clicked() {
            self.finish_gesture();
        }
    }

    fn stock_knob(
        &mut self,
        ui: &mut Ui,
        index: usize,
        parameter: usize,
        device: crate::core_library::Device,
        accent: Color32,
    ) {
        let control = &self.project.effects[index].controls[parameter];
        let (r, response) = ui.allocate_exact_size(vec2(54.0, 76.0), Sense::click_and_drag());
        let response = response.on_hover_cursor(egui::CursorIcon::ResizeVertical);
        let previous = control.value;
        let mut value = previous;
        if response.double_clicked() {
            value = control.initial;
        } else if response.dragged() {
            let (delta, fine) = ui.input(|i| (i.pointer.delta().y, i.modifiers.shift));
            value = (value - f64::from(delta) * if fine { 0.001 } else { 0.008 }).clamp(0.0, 1.0);
        }
        if response.has_focus() && !response.dragged() {
            let (increase, decrease, fine) = ui.input(|i| {
                (
                    i.key_pressed(egui::Key::ArrowUp) || i.key_pressed(egui::Key::ArrowRight),
                    i.key_pressed(egui::Key::ArrowDown) || i.key_pressed(egui::Key::ArrowLeft),
                    i.modifiers.shift,
                )
            });
            let direction = f64::from(u8::from(increase)) - f64::from(u8::from(decrease));
            let step = if control.steps > 0 {
                1.0 / f64::from(control.steps)
            } else if fine {
                0.001
            } else {
                0.01
            };
            value = (value + direction * step).clamp(0.0, 1.0);
        }
        let shown = if control.steps > 0 {
            (value * f64::from(control.steps)).round() / f64::from(control.steps)
        } else {
            value
        };
        let display = device.format(control.id, shown);
        let label = control.name.clone();
        let painter = ui.painter().with_clip_rect(r);
        control_skin::draw_knob(
            &painter,
            r.center_top() + vec2(0.0, 37.0),
            shown as f32,
            1.32,
            accent,
            response.hovered() || response.dragged() || response.has_focus(),
        );
        text(
            &painter,
            r.center_top() + vec2(0.0, 2.0),
            Align2::CENTER_TOP,
            &label,
            10.5,
            MUTED,
        );
        text(
            &painter,
            r.center_bottom() - vec2(0.0, 5.0),
            Align2::CENTER_BOTTOM,
            &display,
            11.5,
            TEXT,
        );
        response.on_hover_text(format!(
            "{label} · {display}
Drag to adjust · Shift for fine control · Double-click to reset"
        ));
        if value != previous {
            self.gesture();
            self.project.effects[index].controls[parameter].value = value;
        }
    }

    fn effect_parameter_list(&mut self, ui: &mut Ui, index: usize) {
        let stock = crate::core_library::identify(&self.project.effects[index]);
        if stock.is_none() {
            ui.add(
                egui::TextEdit::singleline(&mut self.effect_search)
                    .hint_text("Find parameter")
                    .desired_width(245.0),
            );
        }
        let filter = if stock.is_some() {
            String::new()
        } else {
            self.effect_search.to_lowercase()
        };
        egui::ScrollArea::vertical()
            .max_height(580.0)
            .show(ui, |ui| {
                let count = self.project.effects[index].controls.len();
                if count == 0 {
                    ui.label("This device exposes no adjustable parameters.");
                }
                for parameter in 0..count {
                    let control = &self.project.effects[index].controls[parameter];
                    if control.name.to_lowercase().contains(&filter) {
                        self.inline_device_parameter(ui, index, parameter);
                    }
                }
            });
    }

    fn floating_device(&mut self, ctx: &Context) {
        let Some(index) = self.floating_effect else {
            return;
        };
        let Some(effect) = self.project.effects.get(index) else {
            self.floating_effect = None;
            return;
        };
        let title = effect.name.clone();
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("tandem-device-controls"),
            egui::ViewportBuilder::default()
                .with_title(&title)
                .with_inner_size([360.0, 320.0])
                .with_min_inner_size([275.0, 160.0]),
            |ctx, class| {
                if class != egui::ViewportClass::Embedded && !egui::Popup::is_any_open(ctx) {
                    self.transport_shortcuts(ctx);
                }
                let show = |ui: &mut Ui, this: &mut Self| {
                    ui.horizontal(|ui| {
                        let title_width = (ui.available_width() - 96.0).max(60.0);
                        ui.add_sized(
                            vec2(title_width, 30.0),
                            egui::Label::new(RichText::new(&title).size(18.0).strong()).truncate(),
                        )
                        .on_hover_text(&title);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            this.play_button(ui);
                            if transport_button(ui, TransportIcon::Stop, false, "Stop").clicked() {
                                this.command(Command::Stop);
                            }
                        });
                    });
                    ui.separator();
                    if let Some(device) =
                        crate::core_library::identify(&this.project.effects[index])
                    {
                        caption(ui, device.family);
                        let height = (ui.available_height() - 88.0).max(55.0);
                        this.stock_display(ui, index, device, height);
                        this.stock_controls(
                            ui,
                            index,
                            device,
                            if device.midi { MINT } else { AMBER },
                        );
                    } else {
                        this.effect_parameter_list(ui, index);
                    }
                };
                if class == egui::ViewportClass::Embedded {
                    let mut open = true;
                    egui::Window::new(&title)
                        .open(&mut open)
                        .show(ctx, |ui| show(ui, self));
                    if !open {
                        self.floating_effect = None;
                    }
                } else {
                    egui::CentralPanel::default()
                        .frame(frame(control_skin::palette(ctx).panel, 12, 12))
                        .show(ctx, |ui| show(ui, self));
                    if ctx.input(|input| input.viewport().close_requested()) {
                        self.floating_effect = None;
                    }
                }
            },
        );
    }

    fn inline_device_parameter(&mut self, ui: &mut Ui, index: usize, parameter: usize) {
        let effect = &self.project.effects[index];
        let stock = crate::core_library::identify(effect);
        let control = &effect.controls[parameter];
        let label = control.name.clone();
        let id = control.id;
        let mut value = control.value;
        let before = value;
        let steps = control.steps;
        let initial = control.initial;
        ui.horizontal(|ui| {
            ui.add_sized(
                vec2(81.0, 18.0),
                egui::Label::new(RichText::new(&label).size(10.5)).truncate(),
            )
            .on_hover_text(&label);
            let response = parameter_fader(ui, &mut value, initial, steps, 83.0, &label);
            let display = stock.map_or_else(
                || format!("{:.0}%", value * 100.0),
                |device| device.format(id, value),
            );
            response.on_hover_text(format!(
                "{label} · {display}
Shift-drag for fine control · Double-click to reset"
            ));
            ui.label(
                RichText::new(display)
                    .size(10.0)
                    .color(control_skin::palette(ui.ctx()).ink(MUTED)),
            );
        });
        if value != before {
            self.gesture();
            self.project.effects[index].controls[parameter].value = value;
        }
    }

    fn device_output(&mut self, ui: &mut Ui, target: usize, expanded: bool, color: Color32) {
        if target == MASTER_CHANNEL {
            rack::card(ui, "master-output", rack::Width::Standard, |ui, card| {
                rack::title(ui, card, "Master output").on_hover_text("Stereo output");
                let mut gain = self.project.master;
                let strip = Rect::from_min_size(card.min + vec2(12.0, 35.0), vec2(145.0, 26.0));
                fader(
                    ui,
                    strip,
                    ui.id().with("master-gain"),
                    &mut gain,
                    false,
                    AMBER,
                    "Master volume",
                );
                text(
                    ui.painter(),
                    pos2(card.right() - 12.0, strip.center().y),
                    Align2::RIGHT_CENTER,
                    format!("{gain:.1} dB"),
                    11.5,
                    TEXT,
                );
                let meter = Rect::from_min_size(
                    card.min + vec2(12.0, 66.0),
                    vec2(card.width() - 24.0, if expanded { 14.0 } else { 8.0 }),
                );
                self.output_meter(ui, meter, false);
                if gain != self.project.master {
                    self.gesture();
                    self.project.master = gain;
                }
            });
            return;
        }
        let track = &self.project.tracks[target];
        let mut gain = track.gain;
        let mut pan = track.pan;
        let mut mute = track.mute;
        let mut solo = track.solo;
        let original = (gain, pan, mute, solo);
        rack::card(ui, ("output", target), rack::Width::Standard, |ui, card| {
            rack::title(ui, card, "Track output");
            ui.add_space(4.0);
            let (strip, _) = ui.allocate_exact_size(vec2(228.0, 36.0), Sense::hover());
            let rect = |x, y, w, h| Rect::from_min_size(strip.min + vec2(x, y), vec2(w, h));
            let id = ui.id().with("device-output");
            if mix_switch(
                ui,
                rect(0.0, 6.0, 24.0, 24.0),
                id.with("mute"),
                "M",
                mute,
                BLUE,
                "Mute track",
            ) {
                mute = !mute;
            }
            if mix_switch(
                ui,
                rect(28.0, 6.0, 24.0, 24.0),
                id.with("solo"),
                "S",
                solo,
                AMBER,
                "Solo track",
            ) {
                solo = !solo;
            }
            fader(
                ui,
                rect(57.0, 2.0, 91.0, 32.0),
                id.with("gain"),
                &mut gain,
                false,
                color,
                "Track volume",
            );
            text(
                ui.painter(),
                strip.min + vec2(183.0, 18.0),
                Align2::RIGHT_CENTER,
                format!("{gain:.1}"),
                12.0,
                MUTED,
            );
            pan_dial(ui, rect(190.0, 0.0, 36.0, 36.0), id.with("pan"), &mut pan);
            if expanded {
                ui.add_space(9.0);
                let (meter_rect, _) = ui.allocate_exact_size(vec2(182.0, 8.0), Sense::hover());
                level_strip(ui.painter(), meter_rect, self.track_peak(target), false);
            }
        });
        if original != (gain, pan, mute, solo) {
            self.gesture();
            let track = &mut self.project.tracks[target];
            (track.gain, track.pan, track.mute, track.solo) = (gain, pan, mute, solo);
        }
    }

    fn show_shortcuts(&mut self, ctx: &Context) {
        let mut open = true;
        egui::Window::new("Keyboard shortcuts")
            .open(&mut open)
            .default_width(495.0)
            .default_height(530.0)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.shortcut_query)
                        .desired_width(445.0)
                        .hint_text("Find a command or shortcut"),
                );
                let filter = self.shortcut_query.to_lowercase();
                ui.add_space(3.0);
                egui::ScrollArea::vertical()
                    .max_height(470.0)
                    .show(ui, |ui| {
                        for (group, items) in [
                            (
                                "Transport",
                                &[
                                    ("Space", "Start from edit cursor or stop"),
                                    ("Shift+Space", "Continue from stop position"),
                                    ("Ctrl+Space", "Play from the cue or audition a time range"),
                                    ("Ctrl+Shift+Space", "Move edit marker to playback"),
                                    ("F9", "Record"),
                                    ("Shift+F9", "Arm the selected audio track"),
                                    ("F10", "Return to Arrangement"),
                                    ("O", "Metronome"),
                                    ("F1–F8", "Toggle track activation"),
                                    ("F11", "Fullscreen"),
                                ][..],
                            ),
                            (
                                "Workspace",
                                &[
                                    ("Tab", "Switch Arrangement / Session"),
                                    ("Shift+Tab / F12", "Switch Clip / Devices"),
                                    ("Ctrl+Alt+L", "Show / hide bottom panel"),
                                    ("Ctrl+Alt+3", "Toggle Clip dock"),
                                    ("Ctrl+Alt+4", "Toggle Devices dock"),
                                    ("Ctrl+Alt+B", "Toggle Library"),
                                    ("Ctrl+Alt+G", "Toggle Library filters"),
                                    ("Ctrl+F", "Search Library"),
                                    ("Ctrl+T", "Add audio track"),
                                    ("Ctrl+Shift+T", "Add MIDI track"),
                                ][..],
                            ),
                            (
                                "Arrangement",
                                &[
                                    ("Ctrl+E", "Split clip or range"),
                                    ("Ctrl+J", "Consolidate"),
                                    ("Ctrl+L", "Loop selection"),
                                    ("Ctrl+I", "Insert silence"),
                                    ("Ctrl+Shift+D", "Duplicate time"),
                                    ("Ctrl+Shift+Delete", "Delete time"),
                                    ("Ctrl+D", "Duplicate"),
                                    ("Ctrl+X / C / V", "Cut / Copy / Paste"),
                                    ("0", "Toggle clip activation"),
                                    ("A", "Toggle automation"),
                                    ("Z / X", "Fit selection / Previous zoom"),
                                    ("W / H", "Fit width / Height"),
                                    ("U / Alt+U", "Fold track / Fold all"),
                                    ("Ctrl+Arrow", "Jump to clip edge or locator"),
                                    ("Ctrl+1–5", "Grid density, triplets, snap, fixed/adaptive"),
                                ][..],
                            ),
                            (
                                "Piano roll",
                                &[
                                    ("B", "Draw mode"),
                                    ("Ctrl+A", "Select all notes"),
                                    ("Ctrl+Shift+A", "Invert selection"),
                                    ("Ctrl+D", "Duplicate notes"),
                                    ("Ctrl+E", "Chop selected notes at the grid"),
                                    ("Z / X", "Zoom selection / restore zoom"),
                                    ("Ctrl+U", "Quantize"),
                                    ("Ctrl+X / C / V", "Cut / Copy / Paste notes"),
                                    ("Arrows", "Nudge timing or pitch"),
                                    ("Shift+Up / Down", "Transpose by octave"),
                                    ("Ctrl+Up / Down", "Adjust velocity"),
                                    ("W / H", "Fit time or pitch"),
                                    ("Ctrl+wheel", "Zoom around pointer"),
                                    ("Alt+drag", "Adjust velocity"),
                                    ("Ctrl+drag", "Copy notes"),
                                ][..],
                            ),
                            (
                                "Library",
                                &[
                                    ("Enter", "Load selected item"),
                                    ("Shift+Enter", "Audition selected sound"),
                                    ("Ctrl+[ / ]", "Browse back / forward"),
                                    ("1–9, 0", "Toggle collection on the selected Library item"),
                                ][..],
                            ),
                        ] {
                            let matches = items
                                .iter()
                                .filter(|(key, name)| {
                                    filter.is_empty()
                                        || format!("{group} {key} {name}")
                                            .to_lowercase()
                                            .contains(&filter)
                                })
                                .collect::<Vec<_>>();
                            if matches.is_empty() {
                                continue;
                            }
                            ui.add_space(8.0);
                            caption(ui, group);
                            for &&(key, name) in &matches {
                                ui.horizontal(|ui| {
                                    ui.add_sized(
                                        vec2(181.0, 20.0),
                                        egui::Label::new(
                                            RichText::new(key).monospace().color(BLUE),
                                        ),
                                    );
                                    ui.label(name);
                                });
                            }
                        }
                    });
            });
        self.shortcut_open = open;
    }

    fn arrange_edit_menu(&mut self, ui: &mut Ui) {
        for (label, action) in [
            ("Cut    Ctrl+X", 0),
            ("Copy    Ctrl+C", 1),
            ("Paste    Ctrl+V", 2),
            ("Duplicate    Ctrl+D", 3),
            ("Delete    Del", 4),
            ("Loop Selection    Ctrl+L", 5),
        ] {
            if ui.button(label).clicked() {
                match action {
                    0 => self.arrange_system_copy(ui.ctx(), true),
                    1 => self.arrange_system_copy(ui.ctx(), false),
                    2 => self.arrange_paste(),
                    3 => self.arrange_duplicate(),
                    4 => self.arrange_delete(),
                    _ => self.arrange_loop(),
                }
                ui.close();
            }
        }
        ui.separator();
        if ui.button("Consolidate    Ctrl+J").clicked() {
            self.arrange_consolidate();
            ui.close();
        }
        ui.menu_button("Time edits", |ui| {
            if ui.button("Insert Silence    Ctrl+I").clicked() {
                let beats = self.arrange_selected_span().map_or(4.0, |span| {
                    let (a, b) = span.bounds();
                    b - a
                });
                self.arrange.silence = Some(beats);
                ui.close();
            }
            if ui.button("Duplicate Time    Ctrl+Shift+D").clicked() {
                self.arrange_ripple(Ripple::Duplicate, None);
                ui.close();
            }
            if ui.button("Delete Time    Ctrl+Shift+Del").clicked() {
                self.arrange_ripple(Ripple::Delete, None);
                ui.close();
            }
        });
    }

    fn fallback_menus(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.menu_button("File", |ui| {
                for (name, action) in [
                    ("New Project", 0),
                    ("Open…", 1),
                    ("Save", 2),
                    ("Save As…", 3),
                    ("Import Audio or MIDI…", 4),
                    ("Export Arrangement WAV…", 5),
                    ("Open Pasaj Demo", 6),
                    ("Export Selected MIDI Clip…", 7),
                    ("Preferences…", 8),
                ] {
                    if ui.button(name).clicked() {
                        ui.close();
                        match action {
                            0 => self.new_project(false),
                            1 => self.open(),
                            2 => self.save(false),
                            3 => self.save(true),
                            4 => self.import(),
                            5 => self.export(),
                            7 => self.export_selected_midi(),
                            8 => self.open_preferences(),
                            _ => self.new_project(true),
                        }
                    }
                }
            });
            ui.menu_button("Edit", |ui| {
                if ui.button("Undo").clicked() {
                    self.undo(false);
                    ui.close();
                }
                if ui.button("Redo").clicked() {
                    self.undo(true);
                    ui.close();
                }
                ui.separator();
                if self.view == View::Arrangement {
                    self.arrange_edit_menu(ui);
                } else {
                    if ui.button("Duplicate clip").clicked() {
                        self.duplicate_clip();
                        ui.close();
                    }
                    if ui.button("Delete clip").clicked() {
                        self.delete_clip();
                        ui.close();
                    }
                }
            });
            ui.menu_button("View", |ui| {
                if ui.button("Show/Hide Bottom Panel    Ctrl+Alt+L").clicked() {
                    self.toggle_detail_workspace();
                    ui.close();
                }
                ui.menu_button("Interface scale", |ui| {
                    for scale in crate::app::UI_SCALES {
                        if ui
                            .selectable_label(self.ui_scale == scale, format!("{scale}%"))
                            .clicked()
                        {
                            self.set_ui_scale(ui.ctx(), scale);
                            ui.close();
                        }
                    }
                });
                ui.separator();
                ui.label("Control set");
                for set in ControlSet::ALL {
                    if ui
                        .selectable_label(self.control_set == set, set.label())
                        .clicked()
                    {
                        self.control_set = set;
                        set.install(ui.ctx(), self.custom_controls, self.workspace_theme);
                        set.save(self.custom_controls);
                        ui.close();
                    }
                }
                ui.separator();
                for (index, set) in ControlSet::CUSTOM.into_iter().enumerate() {
                    ui.menu_button(format!("Edit {}", set.label()), |ui| {
                        if self.custom_controls[index].edit(ui) {
                            self.control_set = set;
                            set.install(ui.ctx(), self.custom_controls, self.workspace_theme);
                            set.save(self.custom_controls);
                        }
                    });
                }
            });
            ui.menu_button("Help", |ui| {
                if ui.button("Keyboard shortcuts").clicked() {
                    self.shortcut_open = true;
                    ui.close();
                }
            });
        });
        ui.separator();
    }

    fn transport(&mut self, ui: &mut Ui) {
        if !self.has_native_menu() {
            self.fallback_menus(ui);
        }
        ui.spacing_mut().interact_size.y = COUNTER_HEIGHT;
        ui.horizontal(|ui| {
            let available = ui.available_width();
            let library_fits = self.library_fits_beside_assistant(ui.ctx());
            let library = transport_button(
                ui,
                TransportIcon::Library,
                self.browser && library_fits,
                if library_fits {
                    "Toggle Library"
                } else {
                    "Open Library"
                },
            );
            if library.clicked() {
                if library_fits {
                    self.browser = !self.browser;
                } else {
                    self.assistant.visible = false;
                    self.browser = true;
                }
            }
            library.context_menu(|ui| {
                if ui
                    .checkbox(&mut self.full_height_library, "Full-height Library")
                    .changed()
                {
                    self.browser = true;
                    ui.close();
                }
            });
            ui.separator();
            for (view, icon, hint) in [
                (
                    View::Arrangement,
                    TransportIcon::Arrangement,
                    "Arrangement · Tab",
                ),
                (View::Session, TransportIcon::Session, "Session · Tab"),
            ] {
                if transport_button(ui, icon, self.view == view, hint).clicked() {
                    self.view = view;
                }
            }
            if ui
                .add_enabled(!self.is_recording(), egui::Button::new("Tap").small())
                .on_hover_text("Tap tempo. Tap four times in rhythm.")
                .clicked()
            {
                let now = ui.input(|input| input.time);
                let id = egui::Id::new("tandem-tempo-taps");
                let tempo = ui.ctx().data_mut(|data| {
                    let taps = data.get_temp_mut_or_default::<Vec<f64>>(id);
                    if taps.last().is_some_and(|last| now - last > 2.0) {
                        taps.clear();
                    }
                    taps.push(now);
                    if taps.len() > 4 {
                        taps.remove(0);
                    }
                    if taps.len() == 4 && now > taps[0] {
                        Some((1800.0 / (now - taps[0])).round() / 10.0)
                    } else {
                        None
                    }
                });
                if let Some(tempo) = tempo.filter(|tempo| (40.0..=240.0).contains(tempo)) {
                    self.edit();
                    self.project.set_tempo(tempo);
                }
            }
            let choices = [
                (0.0, "Off"),
                (0.25, "1/16"),
                (0.5, "1/8"),
                (1.0, "1 beat"),
                (2.0, "2 beats"),
                (4.0, "1 bar"),
                (8.0, "2 bars"),
                (16.0, "4 bars"),
            ];
            let label = choices
                .iter()
                .find(|(step, _)| *step == self.launch_quantization)
                .map_or("1 bar", |(_, name)| *name);
            let quantize = ui
                .add(egui::Button::new(label).small())
                .on_hover_text("Launch quantization for clips, scenes, and locators");
            egui::Popup::menu(&quantize).show(|ui| {
                for (beats, name) in choices {
                    if ui
                        .selectable_label(self.launch_quantization == beats, name)
                        .clicked()
                    {
                        self.launch_quantization = beats;
                        self.command(Command::LaunchQuantization(beats));
                        crate::browser::save_workspace_value(
                            "launch-quantization",
                            &beats.to_string(),
                        );
                        ui.close();
                    }
                }
            });
            self.key_control(ui, available >= 1080.0);
            if ui
                .add(
                    egui::Button::new("AI")
                        .small()
                        .selected(self.assistant.visible),
                )
                .on_hover_text("Project assistant · Ctrl+Alt+A")
                .clicked()
            {
                self.assistant.visible = !self.assistant.visible;
            }
            let buttons = if self.view == View::Arrangement {
                8.0
            } else {
                6.0
            };
            let button_run = buttons * (TRANSPORT_BUTTON_WIDTH + ui.spacing().item_spacing.x);
            let occupied = ui.next_widget_position().x - ui.max_rect().left();
            let meter_reserve = if available >= 960.0 { 143.0 } else { 46.0 };
            let ideal = if self.view == View::Arrangement {
                ARRANGEMENT_COUNTER_WIDTH
            } else {
                SESSION_COUNTER_WIDTH
            };
            let visor = (available - occupied - button_run - meter_reserve - 15.0)
                .clamp(224.0_f32.min(ideal), ideal);
            let run_width = button_run + visor;
            let middle = ui.max_rect().left() + available * 0.5;
            let leading = (middle - run_width * 0.5 - ui.next_widget_position().x).max(6.0);
            ui.add_space(leading);
            ui.allocate_ui_with_layout(
                vec2(run_width, COUNTER_HEIGHT),
                Layout::left_to_right(Align::Center),
                |ui| self.transport_controls(ui, visor),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().interact_size.y = 24.0;
                let (r, _) = ui.allocate_exact_size(
                    vec2(if available >= 960.0 { 77.0 } else { 34.0 }, 8.0),
                    Sense::hover(),
                );
                self.output_meter(ui, r, false);
                if self.output_clipped() {
                    let (rect, _) = ui.allocate_exact_size(vec2(31.0, 18.0), Sense::hover());
                    if mix_switch(
                        ui,
                        rect,
                        ui.id().with("clip-latch"),
                        "Clip",
                        true,
                        CORAL,
                        "Master clipped · click to reset",
                    ) {
                        self.clear_output_clip();
                    }
                } else if available > 1020.0 {
                    caption(ui, "OUTPUT");
                }
                let overridden = self.engine.as_ref().is_some_and(|engine| {
                    (0..self.project.tracks.len()).any(|i| engine.meter.slot(i).0 != -2)
                });
                if overridden
                    && compact(ui, "Resume Arrangement", true)
                        .on_hover_text("Release Session clip overrides")
                        .clicked()
                {
                    self.command(Command::Arrangement);
                }
            });
        });
    }

    fn transport_controls(&mut self, ui: &mut Ui, visor: f32) {
        if transport_button(ui, TransportIcon::Beginning, false, "Return to start").clicked() {
            self.return_to_start();
        }
        let stop = transport_button(
            ui,
            TransportIcon::Stop,
            false,
            "Stop · Double-click to return to start",
        );
        if stop.double_clicked() {
            self.command(Command::Stop);
            self.return_to_start();
        } else if stop.clicked() {
            self.command(Command::Stop);
        }
        self.play_button(ui);
        let recording = self.is_recording();
        if transport_button(
            ui,
            TransportIcon::Record,
            recording,
            "Record from the armed track input",
        )
        .clicked()
        {
            self.toggle_recording();
        }
        self.transport_counter(ui, visor, recording);
        if transport_button(ui, TransportIcon::Click, self.project.click, "Metronome").clicked() {
            self.edit();
            self.project.click = !self.project.click;
        }
        let response = transport_button(
            ui,
            TransportIcon::Loop,
            self.project.loop_on,
            "Cycle \u{00b7} right-click to set range",
        );
        if response.clicked() {
            self.edit();
            self.project.loop_on = !self.project.loop_on;
        }
        if response.secondary_clicked() {
            self.loop_settings = true;
        }
        if self.view == View::Arrangement {
            let following = self.arrange.follow && !self.arrange.follow_paused;
            if transport_button(
                ui,
                TransportIcon::Follow,
                following,
                "Follow playback (Ctrl+Shift+F)",
            )
            .clicked()
            {
                self.arrange.follow = !following;
                self.arrange.follow_paused = false;
            }
            let view = transport_button(
                ui,
                TransportIcon::ViewOptions,
                false,
                "Arrangement view options",
            );
            egui::Popup::menu(&view).show(|ui| self.arrange_view_menu(ui));
        }
    }

    fn return_to_start(&mut self) {
        self.arrange.cursor.beat = 0.0;
        self.arrange.range = None;
        self.command(Command::Seek(0.0));
    }

    fn transport_counter(&mut self, ui: &mut Ui, width: f32, recording: bool) {
        let (display, _) = ui.allocate_exact_size(vec2(width, COUNTER_HEIGHT), Sense::hover());
        let p = ui.painter();
        use egui::emath::GuiRounding;
        let density = p.pixels_per_point();
        let snap = |value: f32| value.round_to_pixels(density);
        let display = display.round_to_pixels(density);
        let radius = snap(7.0);
        let rim_width = snap(1.0);
        let gap_width = snap(2.0);
        let face_inset = rim_width + gap_width;
        let face_radius = radius - face_inset;
        let palette = control_skin::palette(ui.ctx());
        let (finish, bezel) = if palette.bright() {
            (palette.recess(), palette.control_border())
        } else if palette.flat() {
            (Color32::from_rgb(30, 34, 39), Color32::from_rgb(70, 77, 85))
        } else if palette.hardware() {
            (
                Color32::from_rgb(35, 40, 38),
                Color32::from_rgb(102, 98, 84),
            )
        } else {
            (
                Color32::from_rgb(32, 40, 55),
                Color32::from_rgb(91, 95, 102),
            )
        };
        use egui::epaint::CornerRadiusF32;
        control_skin::rounded_plate(p, display, CornerRadiusF32::same(radius), bezel, bezel);
        let recess = palette.recess().lerp_to_gamma(Color32::BLACK, 0.45);
        control_skin::rounded_plate(
            p,
            display.shrink(rim_width),
            CornerRadiusF32::same(radius - rim_width),
            recess,
            recess,
        );
        let face = display.shrink(face_inset);
        let shade = if palette.bright() || palette.flat() {
            finish
        } else {
            finish.lerp_to_gamma(Color32::BLACK, 0.18)
        };
        control_skin::rounded_plate(p, face, CornerRadiusF32::same(face_radius), finish, shade);

        let arrangement = self.view == View::Arrangement;
        let dense = arrangement && width < 315.0;
        let clock_width = if dense { 112.0 } else { 146.0 };
        let tempo_width = if dense { 53.0 } else { 72.0 };
        let clock_end = display.left() + clock_width;
        let tempo_end = clock_end + tempo_width;
        let divider = bezel.gamma_multiply(0.73);
        for x in [clock_end, tempo_end]
            .into_iter()
            .take(if arrangement { 2 } else { 1 })
        {
            p.vline(
                x,
                display.top() + 6.0..=display.bottom() - 6.0,
                Stroke::new(1.0_f32, divider),
            );
        }
        let beat = self.arrange.seek_preview.unwrap_or_else(|| self.beat());
        let elapsed = (beat * 6_000.0 / self.project.tempo).floor() as u64;
        let time = format!(
            "{:02}:{:02}:{:02}.{:02}",
            elapsed / 360_000,
            elapsed / 6_000 % 60,
            elapsed / 100 % 60,
            elapsed % 100
        );
        let position = format!(
            "{:02}.{}.{}",
            beat as usize / 4 + 1,
            beat as usize % 4 + 1,
            (beat.fract() * 4.0) as usize + 1
        );
        let digits = if palette.bright() {
            palette.ink(TEXT)
        } else if palette.hardware() {
            Color32::from_rgb(237, 230, 202)
        } else {
            Color32::from_rgb(211, 229, 245)
        };
        p.text(
            display.left_top() + vec2(9.0, 13.0),
            Align2::LEFT_CENTER,
            time,
            FontId::monospace(if dense { 14.0 } else { 17.5 }),
            digits,
        );
        p.text(
            display.left_bottom() + vec2(9.0, -10.0),
            Align2::LEFT_CENTER,
            position,
            FontId::monospace(12.0),
            digits.gamma_multiply(0.72),
        );

        let mid_tempo = clock_end + tempo_width * 0.5;
        text(
            p,
            pos2(mid_tempo, display.bottom() - 10.0),
            Align2::CENTER_CENTER,
            "BPM",
            9.5,
            MUTED,
        );
        let mut tempo = self.project.tempo;
        let tempo_bounds = Rect::from_center_size(
            pos2(mid_tempo, display.top() + 12.0),
            vec2(tempo_width - 5.0, 21.0),
        );
        let mut tempo_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("visor-tempo")
                .layout(Layout::top_down(Align::Center))
                .max_rect(tempo_bounds),
        );
        tempo_ui.spacing_mut().interact_size.y = 19.0;
        tempo_ui.spacing_mut().button_padding = vec2(3.0, 1.0);
        let visual = &mut tempo_ui.style_mut().visuals.widgets.inactive;
        visual.weak_bg_fill = Color32::TRANSPARENT;
        visual.bg_stroke = Stroke::NONE;
        let response = tempo_ui.add_enabled(
            !recording,
            egui::DragValue::new(&mut tempo)
                .speed(0.3)
                .range(40.0..=240.0)
                .fixed_decimals(1),
        );
        if response.on_hover_text("Project tempo").changed() {
            self.gesture();
            self.project.set_tempo(tempo);
        }

        if arrangement {
            let metadata = Rect::from_min_max(pos2(tempo_end + 2.0, face.top()), face.max);
            self.counter_arrangement(ui, metadata, digits, face_radius);
        }
    }

    fn counter_arrangement(&mut self, ui: &mut Ui, bounds: Rect, digits: Color32, radius: f32) {
        let p = ui.painter();
        let cursor = self.arrange_cursor_status();
        let grid = self.arrange_grid_status();
        let compact = bounds.width() < 110.0;
        let response = ui
            .interact(bounds, ui.id().with("visor-arrangement"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.hovered() {
            let tint = Color32::from_white_alpha(11);
            control_skin::rounded_plate(
                p,
                bounds,
                egui::epaint::CornerRadiusF32 {
                    nw: 0.0,
                    ne: radius,
                    sw: 0.0,
                    se: radius,
                },
                tint,
                tint,
            );
        }
        let fixed_ink = digits.gamma_multiply(0.82);
        let wide = bounds.width() >= 150.0;
        let content = Rect::from_min_max(
            bounds.min,
            bounds.max - vec2(if wide { 43.0 } else { 0.0 }, 0.0),
        );
        let ink = p.with_clip_rect(content.shrink2(vec2(3.0, 0.0)));
        text(
            &ink,
            bounds.left_top() + vec2(6.0, 11.0),
            Align2::LEFT_CENTER,
            if compact || self.arrange.range.is_some() {
                self.arrange_cursor_compact()
            } else {
                cursor.clone()
            },
            if compact { 10.0 } else { 11.8 },
            digits,
        );
        text(
            &ink,
            bounds.left_bottom() + vec2(6.0, -9.0),
            Align2::LEFT_CENTER,
            if compact {
                grid.split('\u{00b7}').next().unwrap_or(&grid).trim()
            } else {
                &grid
            },
            10.0,
            fixed_ink,
        );
        if wide {
            let center = bounds.right_top() + vec2(-20.5, 10.0);
            icons::paint(p, center, icons::Icon::Wave, fixed_ink);
            text(
                p,
                bounds.right_bottom() + vec2(-20.5, -9.0),
                Align2::CENTER_CENTER,
                format!("×{:.1}", self.arrange.waveform_gain),
                9.0,
                fixed_ink,
            );
        }
        let response = response.on_hover_text(format!(
            "{cursor}\n{grid}\nWaveform zoom \u{00d7}{:.1}",
            self.arrange.waveform_gain
        ));
        egui::Popup::menu(&response).show(|ui| {
            ui.label(&cursor);
            ui.label(&grid);
            ui.separator();
            self.grid_menu(ui);
            ui.separator();
            ui.add(
                egui::Slider::new(&mut self.arrange.waveform_gain, 0.5..=16.0)
                    .logarithmic(true)
                    .fixed_decimals(1)
                    .suffix("\u{00d7}")
                    .text("Waveform zoom"),
            );
        });
    }

    fn play_button(&mut self, ui: &mut Ui) {
        let playing = self.playing() || self.is_recording();
        if transport_button(
            ui,
            if playing {
                TransportIcon::Pause
            } else {
                TransportIcon::Play
            },
            playing,
            "Play/pause · Space
Shift resumes · Ctrl plays from the cue",
        )
        .clicked()
        {
            let mods = ui.input(|i| i.modifiers);
            if mods.shift || mods.ctrl || mods.command {
                self.transport_play(mods);
            } else {
                self.run_transport_key(crate::plugin_transport::TransportKey::Toggle);
            }
        }
    }

    pub(crate) fn master_stereo(&self) -> [f32; 2] {
        self.engine
            .as_ref()
            .map_or([0.0; 2], |e| e.meter.master_stereo())
    }

    fn stereo_rms(&self, track: usize) -> [f32; 2] {
        self.engine
            .as_ref()
            .map_or([0.0; 2], |engine| engine.meter.stereo_rms(track))
    }

    fn output_clipped(&self) -> bool {
        self.engine
            .as_ref()
            .is_some_and(|engine| engine.meter.master_clipped())
    }

    fn clear_output_clip(&mut self) {
        if let Some(engine) = &self.engine {
            engine.meter.reset_master_clip();
        }
        self.meter_hold = MeterHold::default();
    }

    fn output_meter(&mut self, ui: &Ui, rect: Rect, vertical: bool) {
        let levels = self.master_stereo();
        stereo_strips(ui.painter(), rect, levels, &self.meter_hold, vertical);
        let clipped = self.output_clipped();
        if clipped {
            let p = ui.painter();
            if vertical {
                p.hline(rect.x_range(), rect.top(), Stroke::new(1.5_f32, CORAL));
            } else {
                p.vline(rect.right(), rect.y_range(), Stroke::new(1.5_f32, CORAL));
            }
        }
        let response = ui.interact(
            rect.expand(2.0),
            ui.id()
                .with(("output-meter", rect.left().to_bits(), rect.top().to_bits())),
            Sense::click(),
        );
        let rms = self.stereo_rms(MASTER_CHANNEL);
        if response
            .on_hover_text(format!(
                "Master stereo output (dBFS)\nPeak  L {}  R {}\nRMS   L {}  R {}\nClick to reset peak and clip indicators",
                dbfs_readout(levels[0]),
                dbfs_readout(levels[1]),
                dbfs_readout(rms[0]),
                dbfs_readout(rms[1]),
            ))
            .clicked()
        {
            self.clear_output_clip();
        }
    }

    fn select_master_channel(&mut self, response: Response) {
        let response = response.on_hover_text("Select Master. Double-click to open its devices");
        if response.clicked() {
            self.select_master();
        }
        if response.double_clicked() {
            self.show_detail(DetailPane::Devices, false);
        }
    }

    fn select_master(&mut self) {
        self.device_master = true;
        self.selection = None;
        self.arrange.range = None;
        self.arrange.detail = None;
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        let selection = self
            .selection
            .or_else(|| {
                (self.view == View::Arrangement)
                    .then_some(self.arrange.detail)
                    .flatten()
            })
            .filter(|&selection| self.clip(selection).is_some());
        let (footer, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
        let gap = f32::from(PANE_GAP);
        let controls_width = if selection.is_some() { 306.0 } else { 200.0 };
        let split = (footer.right() - controls_width).max(footer.left() + footer.width() * 0.45);
        let status = Rect::from_min_max(footer.min, pos2(split - gap, footer.bottom()));
        let controls = Rect::from_min_max(pos2(split, footer.top()), footer.max);
        let palette = control_skin::palette(ui.ctx());
        for pane in [status, controls] {
            ui.painter().rect_filled(pane, PANE_RADIUS, palette.panel);
        }
        let mut left = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("footer-status")
                .max_rect(status.shrink2(vec2(8.0, 0.0)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        left.set_clip_rect(status.intersect(ui.clip_rect()));
        left.spacing_mut().interact_size.y = 23.0;
        {
            let ui = &mut left;
            let disconnected = self.engine.as_ref().is_none_or(|e| e.meter.failed());
            mono(
                ui,
                "●",
                10.0,
                if disconnected {
                    Color32::LIGHT_RED
                } else {
                    MINT
                },
            );
            if disconnected {
                if compact(ui, "Reconnect output", false).clicked() {
                    self.reconnect();
                }
            } else if let Some(e) = &self.engine {
                let label = format!("{:.1} kHz", f64::from(e.rate) / 1000.0);
                let hint = format!("{} · Open audio preferences", e.device);
                if compact(ui, &label, false).on_hover_text(hint).clicked() {
                    self.open_preferences();
                }
            }
        }
        if !self.status.is_empty() {
            let padding =
                (left.min_rect().right() - status.left() + 8.0).min(status.width() * 0.46);
            let mut message = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("footer-message")
                    .max_rect(status.shrink2(vec2(padding, 0.0)))
                    .layout(Layout::left_to_right(Align::Center)),
            );
            message
                .add_sized(
                    vec2(message.available_width(), CONTROL_HEIGHT),
                    egui::Label::new(RichText::new(&self.status).size(11.0))
                        .halign(Align::Center)
                        .truncate(),
                )
                .on_hover_text(&self.status);
        }
        let mut right = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("footer-controls")
                .max_rect(controls.shrink2(vec2(6.0, 0.0)))
                .layout(Layout::right_to_left(Align::Center)),
        );
        right.set_clip_rect(controls.intersect(ui.clip_rect()));
        right.spacing_mut().item_spacing.x = 5.0;
        right.spacing_mut().interact_size.y = 23.0;
        {
            let ui = &mut right;
            let visible = self.editor || self.devices;
            let (button, toggle) = ui.allocate_exact_size(icons::BUTTON_SIZE, Sense::click());
            let hint = if visible {
                "Hide bottom panel"
            } else {
                "Show bottom panel"
            };
            toggle.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, hint));
            let visual = ui.style().interact(&toggle);
            ui.painter().rect(
                button,
                3,
                visual.weak_bg_fill,
                visual.bg_stroke,
                StrokeKind::Inside,
            );
            let middle = button.center();
            let direction = if visible { 1.0 } else { -1.0 };
            ui.painter().add(egui::Shape::line(
                vec![
                    middle + vec2(-4.0, -2.0 * direction),
                    middle + vec2(0.0, 2.0 * direction),
                    middle + vec2(4.0, -2.0 * direction),
                ],
                Stroke::new(1.5_f32, control_skin::palette(ui.ctx()).ink(TEXT)),
            ));
            if toggle
                .on_hover_text(format!("{hint}\nCtrl+Alt+L"))
                .clicked()
            {
                self.toggle_detail_workspace();
            }
            let devices = icons::button(
                ui,
                icons::Icon::Settings,
                self.devices,
                true,
                "Device view · Alt-click to stack · Shift+Tab",
            );
            self.detail_toggle(ui, devices, DetailPane::Devices, self.devices);
            let (clip_label, name) = selection.and_then(|s| self.clip(s)).map_or_else(
                || ("Clip", "Clip".to_owned()),
                |clip| {
                    (
                        if matches!(clip.source, Source::Midi(_)) {
                            "MIDI Clip"
                        } else {
                            "Audio Clip"
                        },
                        clip.name.clone(),
                    )
                },
            );
            let edit = ui
                .add_sized(
                    vec2(124.0, CONTROL_HEIGHT),
                    egui::Button::new(&name).truncate().selected(self.editor),
                )
                .on_hover_text(format!("{clip_label} · {name} · Alt-click to stack"));
            self.detail_toggle(ui, edit, DetailPane::Clip, self.editor);
            if let Some(clip) = selection.and_then(|s| self.clip(s)) {
                let (overview, response) =
                    ui.allocate_exact_size(vec2(102.0, CONTROL_HEIGHT), Sense::click());
                control_skin::well(ui.painter(), overview, CONTENT_RADIUS);
                clip_thumbnail(
                    ui.painter(),
                    overview.shrink2(vec2(3.0, 2.0)),
                    clip,
                    BLUE,
                    self.project.tempo,
                    1.0,
                );
                if response
                    .on_hover_text("Open the selected clip editor")
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    self.show_detail(DetailPane::Clip, false);
                }
            }
        }
    }
}

impl Workstation {
    fn track_menu(&mut self, ui: &mut Ui, index: usize) {
        ui.label(RichText::new("Track").strong());
        let track = &self.project.tracks[index];
        let mut name = track.name.clone();
        if ui
            .add(egui::TextEdit::singleline(&mut name).desired_width(130.0))
            .changed()
        {
            self.gesture();
            self.project.tracks[index].name = name;
        }
        if self.is_input_track(index) && ui.button("Audio Input…").clicked() {
            self.track = index;
            self.device_master = false;
            self.show_detail(DetailPane::Devices, false);
            ui.close();
        }
        if self.view == View::Session
            && let Some(instrument) = ui.menu_button("Add track", instrument_menu).inner.flatten()
        {
            self.add_track(instrument);
        }
        ui.separator();
        if ui.button("Delete track").clicked() {
            self.remove_pending = Some(index);
            ui.close();
        }
    }

    fn clip_menu(&mut self, ui: &mut Ui, selection: Selection) {
        if self
            .clip(selection)
            .is_some_and(|clip| matches!(clip.source, Source::Midi(_)))
            && ui.button("Export MIDI clip…").clicked()
        {
            self.export_midi(selection);
            ui.close();
        }
        if self
            .clip(selection)
            .is_some_and(|clip| matches!(clip.source, Source::Audio { .. }))
        {
            if self.view == View::Arrangement && ui.button("Fade from time selection").clicked() {
                self.arrange_fades_from_selection();
                ui.close();
            }
            if self
                .clip(selection)
                .is_some_and(|clip| clip.fade_in > 0.0 || clip.fade_out > 0.0)
                && ui.button("Remove clip fades").clicked()
            {
                self.edit();
                if let Some(clip) = self.clip_mut(selection) {
                    clip.fade_in = 0.0;
                    clip.fade_out = 0.0;
                    clip.fade_in_elapsed = 0.0;
                    clip.fade_out_elapsed = 0.0;
                    clip.fade_shape = [0.0; 2];
                }
                ui.close();
            }
            ui.separator();
        }
        let copy = if matches!(selection, Selection::Region(..)) {
            "Copy to Session"
        } else {
            "Copy to Arrangement playhead"
        };
        if ui.button(copy).clicked() {
            self.transfer(selection);
            ui.close();
        }
        if ui.button("Duplicate clip").clicked() {
            self.select(selection);
            self.duplicate_clip();
            ui.close();
        }
        if ui.button("Delete clip").clicked() {
            self.select(selection);
            self.delete_clip();
            ui.close();
        }
    }

    fn session(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let (surface, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
        let mixer_height_id = egui::Id::new("session-mixer-height");
        let layout = SessionLayout::new(
            surface,
            self.project.tracks.len(),
            self.project.scenes.len(),
            ui.ctx().data(|data| data.get_temp::<f32>(mixer_height_id)),
        );
        let painter = ui.painter().clone();
        painter.rect_filled(surface, 0, control_skin::palette(ui.ctx()).canvas);
        if self.project.tracks.is_empty() {
            ui.interact(layout.tracks, ui.id().with("empty-session"), Sense::click())
                .context_menu(|ui| {
                    if let Some(instrument) = instrument_menu(ui) {
                        self.add_track(instrument);
                    }
                });
        }
        painter.rect_filled(
            Rect::from_min_max(pos2(surface.left(), layout.stop_y - 5.0), surface.max),
            0,
            control_skin::palette(ui.ctx()).panel,
        );
        painter.hline(
            surface.x_range(),
            layout.stop_y - 5.0,
            Stroke::new(1.0_f32, EDGE),
        );

        let clip_region = Rect::from_min_max(
            pos2(surface.left(), layout.clip_top),
            pos2(layout.scenes.right(), layout.stop_y - 2.0),
        );
        if let Some(position) = ui.input(|i| i.pointer.hover_pos())
            && clip_region.contains(position)
            && !egui::Popup::is_any_open(ui.ctx())
        {
            let delta = ui.input(|i| {
                if i.modifiers.shift {
                    0.0
                } else {
                    i.smooth_scroll_delta.y
                }
            });
            if delta != 0.0 && layout.max_scroll > 0.0 {
                self.session_scroll -= delta;
                ui.input_mut(|i| i.smooth_scroll_delta.y = 0.0);
            }
        }
        self.session_scroll = self.session_scroll.clamp(0.0, layout.max_scroll);
        let offset = self.session_scroll;
        let mut tracks = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("session-tracks")
                .max_rect(layout.tracks),
        );
        tracks.set_clip_rect(layout.tracks.intersect(ui.clip_rect()));
        let overflow =
            layout.column * self.project.tracks.len() as f32 > layout.tracks.width() + 0.5;
        let mut channel_edges = Vec::with_capacity(self.project.tracks.len());
        egui::ScrollArea::horizontal()
            .id_salt("session-track-scroll")
            .scroll_bar_visibility(if overflow {
                egui::scroll_area::ScrollBarVisibility::AlwaysVisible
            } else {
                egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded
            })
            .auto_shrink([false, false])
            .show(&mut tracks, |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.horizontal_top(|ui| {
                    for t in 0..self.project.tracks.len() {
                        let (rect, _) = ui.allocate_exact_size(
                            vec2(
                                layout.column,
                                layout.tracks.height() - layout.scroll_reserve,
                            ),
                            Sense::hover(),
                        );
                        self.session_track(ui, t, rect, &layout, offset);
                        channel_edges.push(rect.right());
                    }
                });
            });
        self.session_scenes(ui, &layout, offset);
        self.session_master(ui, &layout);
        resize_vertical_section(
            ui,
            mixer_height_id,
            Rect::from_min_max(
                pos2(surface.left(), layout.mixer_top - 7.0),
                pos2(surface.right(), layout.mixer_top),
            ),
            layout.mixer_height,
            SessionLayout::mixer_limits(surface, layout.scroll_reserve),
            "Drag to resize the mixer. Double-click to reset.",
        );
        layout.paint_row_dividers(&painter, offset);
        let dividers = painter.with_clip_rect(layout.tracks);
        let pixel = 1.0 / dividers.pixels_per_point();
        let ink = control_skin::palette(ui.ctx()).grid_ink(40);
        for edge in channel_edges {
            let x = dividers.round_to_pixel_center(edge - pixel * 0.5);
            dividers.vline(x, surface.y_range(), Stroke::new(pixel, ink));
        }
        if layout.max_scroll > 0.0 {
            self.session_scene_scrollbar(ui, &layout);
        }
        for (left, right) in [
            (layout.tracks.right(), layout.scenes.left()),
            (layout.scenes.right(), layout.master.left()),
        ] {
            painter.rect_filled(
                Rect::from_min_max(pos2(left, surface.top()), pos2(right, surface.bottom())),
                0,
                control_skin::palette(ui.ctx()).divider(),
            );
        }
    }

    fn session_scenes(&mut self, ui: &mut Ui, layout: &SessionLayout, offset: f32) {
        let panel = layout.scenes;
        let p = ui.painter();
        let palette = control_skin::palette(ui.ctx());
        p.rect_filled(panel, 0, control_skin::palette(ui.ctx()).panel);
        p.vline(panel.left(), panel.y_range(), Stroke::new(1.0_f32, LINE));
        let header = layout.header(panel);
        p.rect_filled(header, 0, palette.shell);
        text(
            p,
            header.left_center() + vec2(10.0, 0.0),
            Align2::LEFT_CENTER,
            "Scenes",
            12.5,
            TEXT,
        );
        let slot_window = layout.slot_window(panel);
        p.rect_filled(slot_window, 0, palette.canvas);
        let mut list = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("session-scenes")
                .max_rect(slot_window),
        );
        list.set_clip_rect(slot_window.intersect(ui.clip_rect()));
        for scene in 0..layout.scene_count {
            let r = layout.slot(panel, scene, offset);
            if !r.intersects(slot_window) {
                continue;
            }
            let (queued, playing) = self.engine.as_ref().map_or((false, false), |engine| {
                let mut queued = false;
                let mut playing = false;
                for t in 0..self.project.tracks.len() {
                    let (a, q) = engine.meter.slot(t);
                    queued |= q == scene as i8;
                    playing |= a == scene as i8;
                }
                (queued, playing && self.playing())
            });
            let name = self.project.scenes[scene].clone();
            let response = list
                .interact(
                    r.intersect(slot_window),
                    list.id().with(scene),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let painter = list.painter();
            painter.rect_filled(
                r,
                0,
                if queued {
                    palette.panel.lerp_to_gamma(AMBER, 0.2)
                } else if playing {
                    palette.panel.lerp_to_gamma(MINT, 0.22)
                } else if response.hovered() {
                    palette.selected()
                } else {
                    palette.shell
                },
            );
            let start = r.left_center() + vec2(13.0, 0.0);
            session_launch_icon(painter, start, queued, playing);
            let label = Rect::from_min_max(r.min, pos2(r.right() - 22.0, r.bottom()));
            text(
                &painter.with_clip_rect(label),
                r.left_center() + vec2(26.0, 0.0),
                Align2::LEFT_CENTER,
                &name,
                11.4,
                TEXT,
            );
            text(
                painter,
                r.right_center() - vec2(8.0, 0.0),
                Align2::RIGHT_CENTER,
                scene + 1,
                10.0,
                MUTED,
            );
            if response.clicked() {
                self.command(Command::Scene(scene));
            }
            response
                .on_hover_text(format!("Launch scene {} · {name}", scene + 1))
                .context_menu(|ui| {
                    let mut name = name.clone();
                    if ui
                        .add(egui::TextEdit::singleline(&mut name).desired_width(140.0))
                        .changed()
                    {
                        self.gesture();
                        self.project.scenes[scene] = name;
                    }
                });
        }
        if layout.scene_count < crate::project::MAX_SCENES {
            let r = layout.slot(panel, layout.scene_count, offset);
            if r.intersects(slot_window) {
                let response = list.interact(
                    r.intersect(slot_window),
                    list.id().with("add"),
                    Sense::click(),
                );
                list.painter().rect_filled(
                    r,
                    0,
                    if response.hovered() {
                        palette.selected()
                    } else {
                        palette.canvas
                    },
                );
                text(
                    list.painter(),
                    r.left_center() + vec2(10.0, 0.0),
                    Align2::LEFT_CENTER,
                    "+ New scene",
                    11.0,
                    MUTED,
                );
                if response.clicked() {
                    self.add_scene();
                }
            }
        }
        let stop = layout.stop(panel);
        let response = ui.interact(stop, ui.id().with("stop-session"), Sense::click());
        ui.painter().rect_filled(
            stop,
            0,
            if response.hovered() {
                CONTROL
            } else {
                palette.shell
            },
        );
        text(
            ui.painter(),
            stop.center(),
            Align2::CENTER_CENTER,
            "Stop all clips",
            11.0,
            TEXT,
        );
        if response.clicked() {
            for t in 0..self.project.tracks.len() {
                self.command(Command::StopTrack(t));
            }
        }
    }

    fn session_scene_scrollbar(&mut self, ui: &Ui, layout: &SessionLayout) {
        let rect = Rect::from_min_max(
            pos2(layout.scenes.right() - 5.0, layout.clip_top),
            pos2(layout.scenes.right(), layout.stop_y),
        );
        let response = ui.interact(
            rect.expand2(vec2(2.0, 0.0)),
            ui.id().with("scene-scroll"),
            Sense::click_and_drag(),
        );
        let visible = rect.height();
        let size = (visible * visible / (visible + layout.max_scroll))
            .max(16.0)
            .min(visible);
        let travel = (visible - size).max(1.0);
        if (response.clicked() || response.dragged())
            && let Some(p) = response.interact_pointer_pos()
        {
            self.session_scroll =
                ((p.y - rect.top() - size * 0.5) / travel).clamp(0.0, 1.0) * layout.max_scroll;
        }
        let y = rect.top() + travel * self.session_scroll / layout.max_scroll;
        ui.painter().rect_filled(rect, 2, WELL);
        ui.painter().rect_filled(
            Rect::from_min_size(pos2(rect.left(), y), vec2(rect.width(), size)),
            2,
            if response.hovered() { BLUE } else { EDGE },
        );
    }

    fn session_master(&mut self, ui: &mut Ui, layout: &SessionLayout) {
        let rect = layout.master;
        ui.painter()
            .rect_filled(rect, 0, control_skin::palette(ui.ctx()).panel);
        ui.painter()
            .vline(rect.left(), rect.y_range(), Stroke::new(1.0_f32, LINE));
        let header = layout.header(rect);
        paint_session_channel_header(
            ui.painter(),
            header,
            "Master",
            Some("OUT"),
            AMBER,
            self.device_master,
            false,
        );
        let response = ui.interact(header, ui.id().with("select-master"), Sense::click());
        self.select_master_channel(response.clone());
        response.context_menu(|ui| self.master_channel_menu(ui));
        let stop = layout.stop(rect);
        text(
            ui.painter(),
            stop.center(),
            Align2::CENTER_CENTER,
            "Stereo output",
            11.0,
            MUTED,
        );
        self.session_mixer_card(ui, MASTER_CHANNEL, layout.mix(rect));
    }

    fn session_mixer_card(&mut self, ui: &mut Ui, track: usize, rect: Rect) {
        let palette = control_skin::palette(ui.ctx());
        let p = ui.painter();
        let face = Rect::from_min_max(rect.min, rect.max + vec2(0.0, f32::from(PANE_GAP)));
        if palette.alloy {
            control_skin::plate(
                p,
                face,
                Color32::from_rgb(97, 113, 122),
                Color32::from_rgb(59, 72, 82),
            );
        } else if palette.hardware() {
            control_skin::plate(
                p,
                face,
                Color32::from_rgb(67, 67, 61),
                Color32::from_rgb(43, 45, 42),
            );
        } else {
            p.rect_filled(face, 0, palette.shell);
        }
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("session-mixer", track))
                .max_rect(rect.shrink2(vec2(7.0, 5.0)))
                .layout(Layout::top_down(Align::Min)),
        );
        child.set_clip_rect(rect.intersect(ui.clip_rect()));
        self.mixer(&mut child, track, rect.width(), rect.height() - 10.0);
    }

    fn session_track(
        &mut self,
        ui: &mut Ui,
        t: usize,
        rect: Rect,
        layout: &SessionLayout,
        offset: f32,
    ) {
        let track = &self.project.tracks[t];
        let color = track_color(track.color);
        let instrument = track.instrument;
        let kind = if instrument.is_some() {
            "MIDI"
        } else {
            "AUDIO"
        };
        let name = track.name.clone();
        let width = rect.width();
        let mut strip = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("session-channel", t))
                .max_rect(rect),
        );
        strip.set_clip_rect(rect.intersect(ui.clip_rect()));
        let ui = &mut strip;
        let header = layout.header(rect);
        let h = ui.interact(header, ui.id().with("header"), Sense::click());
        let p = ui.painter().clone();
        let palette = control_skin::palette(ui.ctx());
        p.rect_filled(
            rect,
            0,
            if self.track == t && !self.device_master {
                control_skin::palette(ui.ctx())
                    .panel
                    .lerp_to_gamma(color, 0.065)
            } else {
                control_skin::palette(ui.ctx()).panel
            },
        );
        paint_session_channel_header(
            &p,
            header,
            &name,
            (width >= 140.0 && instrument.is_some()).then_some(kind),
            color,
            !self.device_master && self.track == t,
            instrument.is_none(),
        );
        if instrument.is_none() {
            let arm =
                Rect::from_center_size(header.right_center() - vec2(13.0, 0.0), vec2(21.0, 18.0));
            if mix_switch(
                ui,
                arm,
                ui.id().with(("session-arm", t)),
                "R",
                self.armed_input == Some(t),
                CORAL,
                "Record arm",
            ) {
                self.arm_input(t);
            }
        }
        if h.clicked() {
            self.device_master = false;
            self.track = t;
            self.selection = None;
        }
        if h.double_clicked() {
            self.device_master = false;
            self.show_detail(DetailPane::Devices, false);
        }
        h.context_menu(|ui| self.track_menu(ui, t));
        let (active, queued) = self.engine.as_ref().map_or((-2, -3), |e| e.meter.slot(t));
        let slot_window = layout.slot_window(rect);
        let mut slots = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("slots")
                .max_rect(slot_window),
        );
        slots.set_clip_rect(slot_window.intersect(ui.clip_rect()));
        let p = slots.painter().clone();
        p.rect_filled(slot_window, 0, palette.canvas);
        for s in 0..layout.scene_count {
            let selection = Selection::Slot(t, s);
            let slot = layout.slot(rect, s, offset);
            if !slot.intersects(slot_window) {
                continue;
            }
            let ui = &mut slots;
            let drop_target = ui.interact(
                slot.intersect(slot_window),
                ui.id().with(("drop", s)),
                Sense::hover(),
            );
            let drag_hover = drop_target.dnd_hover_payload::<AssetKey>().is_some();
            let drop = if drag_hover {
                drop_target.dnd_release_payload::<AssetKey>()
            } else {
                None
            };
            if let Some(clip) = self.clip(selection) {
                let launch = Rect::from_min_size(slot.min, vec2(29.0, slot.height()));
                let body = Rect::from_min_max(pos2(launch.right(), slot.top()), slot.max);
                let l = ui
                    .interact(
                        launch.intersect(slot_window),
                        ui.id().with(("launch", t, s)),
                        Sense::click(),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                let b = ui.interact(
                    body.intersect(slot_window),
                    ui.id().with(("slot", t, s)),
                    Sense::click(),
                );
                let launched = active == s as i8 && self.playing();
                let ready = queued == s as i8;
                let selected = self.selection == Some(selection);
                let highlighted = b.hovered() || l.hovered();
                let amount = if launched || selected {
                    0.42
                } else if highlighted {
                    0.31
                } else {
                    0.23
                };
                let bg = if drag_hover {
                    palette.selected()
                } else {
                    palette.canvas.lerp_to_gamma(color, amount)
                };
                p.rect_filled(slot, 0, bg);
                session_launch_icon(&p, launch.center(), ready, launched);
                let thumbnail = body.height() >= 40.0;
                let name_y = if thumbnail {
                    body.top() + 12.0
                } else {
                    body.center().y
                };
                text(
                    &p.with_clip_rect(body.shrink2(vec2(4.0, 0.0))),
                    pos2(body.left() + 4.0, name_y),
                    Align2::LEFT_CENTER,
                    &clip.name,
                    11.5,
                    TEXT,
                );
                if thumbnail {
                    let preview = Rect::from_min_max(
                        pos2(body.left() + 4.0, body.top() + 23.0),
                        body.right_bottom() - vec2(7.0, 5.0),
                    );
                    clip_thumbnail(
                        &p.with_clip_rect(preview),
                        preview,
                        clip,
                        color,
                        self.project.tempo,
                        1.1,
                    );
                }
                if b.clicked() || l.clicked() {
                    self.select(selection);
                }
                if b.double_clicked() {
                    self.show_detail(DetailPane::Clip, false);
                }
                if l.on_hover_text("Launch clip").clicked() {
                    self.command(Command::Launch(t, s));
                }
                b.context_menu(|ui| self.clip_menu(ui, selection));
            } else {
                let r = ui.interact(
                    slot.intersect(slot_window),
                    ui.id().with(("empty-slot", t, s)),
                    Sense::click(),
                );
                if drag_hover || r.hovered() {
                    p.rect_filled(
                        slot,
                        0,
                        if drag_hover {
                            palette.selected()
                        } else {
                            palette.shell
                        },
                    );
                }
                if r.hovered() {
                    text(
                        &p,
                        slot.center(),
                        Align2::CENTER_CENTER,
                        if kind == "MIDI" {
                            "+ MIDI clip"
                        } else {
                            "+ WAV"
                        },
                        11.0,
                        MUTED,
                    );
                }
                if r.clicked() {
                    self.device_master = false;
                    self.track = t;
                    self.selection = None;
                }
                if r.double_clicked() {
                    self.create_clip(selection, 0.0);
                }
            }
            if let Some(asset) = drop {
                self.insert_asset((*asset).clone(), None, Some((t, s)));
            }
        }
        for row in layout.scene_count..layout.display_rows {
            let ghost = layout.slot(rect, row, offset);
            if ghost.intersects(slot_window) {
                let response = slots.interact(
                    ghost.intersect(slot_window),
                    slots.id().with(("new-slot", row)),
                    Sense::click(),
                );
                if response.hovered() {
                    p.rect_filled(ghost, 0, palette.shell);
                    text(
                        &p,
                        ghost.center(),
                        Align2::CENTER_CENTER,
                        "+ New scene",
                        11.0,
                        MUTED,
                    );
                }
                if response.double_clicked() {
                    self.add_scene();
                    self.track = t;
                    self.device_master = false;
                }
            }
        }
        let stop = layout.stop(rect);
        let response = ui.interact(stop, ui.id().with("stop-clip"), Sense::click());
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Stop clip"));
        ui.painter().rect_filled(
            stop,
            3,
            if response.hovered() {
                palette.shell
            } else {
                palette.panel
            },
        );
        ui.painter().rect_filled(
            Rect::from_center_size(stop.center(), vec2(7.0, 7.0)),
            1,
            if active >= 0 { TEXT } else { MUTED },
        );
        if response.on_hover_text("Stop clips on this track").clicked() {
            self.command(Command::StopTrack(t));
        }
        self.session_mixer_card(ui, t, layout.mix(rect));
    }

    fn mixer(&mut self, ui: &mut Ui, t: usize, width: f32, height: f32) {
        let master = t == MASTER_CHANNEL;
        let track = self.project.tracks.get(t);
        let (mut gain, mut pan, mut mute, mut solo) = track
            .map_or((self.project.master, 0.0, false, false), |track| {
                (track.gain, track.pan, track.mute, track.solo)
            });
        let previous = (gain, pan, mute, solo);
        let color = track.map_or(AMBER, |track| track_color(track.color));
        let (rect, _) =
            ui.allocate_exact_size(vec2((width - 14.0).max(64.0), height), Sense::hover());
        let p = ui.painter().clone();
        let at = |x, y, w, h| Rect::from_min_size(rect.min + vec2(x, y), vec2(w, h));
        let palette = control_skin::palette(ui.ctx());
        let roomy = rect.width() >= 146.0;
        let compact = height < if roomy { 188.0 } else { 170.0 };
        let meter_width = if roomy { 20.0 } else { 13.0 };
        let knob = if compact {
            28.0
        } else if roomy {
            46.0
        } else {
            28.0
        };
        let gap = if roomy { 10.0 } else { 4.0 };
        let scale_width = 23.0;
        let travel_top = if compact { 20.0 } else { 32.0 };
        let travel = (height - travel_top - 54.0).max(12.0);
        let fader_width = if roomy { 32.0 } else { 26.0 };
        let group_width =
            fader_width + scale_width + meter_width + gap + if master { 0.0 } else { knob + gap };
        let left = ((rect.width() - group_width) * 0.5).max(1.0);
        let meter_x = left + fader_width + gap + scale_width;
        let control_x = meter_x + meter_width + gap;
        let name_plate = at(0.0, 1.0, rect.width(), if compact { 16.0 } else { 23.0 });
        if palette.alloy || palette.hardware() {
            control_skin::well(&p, name_plate, 3);
        }
        let label_size = if compact { 11.0 } else { 12.0 };
        if let Some(track) = track {
            let mut name = track.name.clone();
            let label_color = if self.track == t && !self.device_master {
                color
            } else {
                TEXT
            };
            let response = ui.put(
                name_plate,
                egui::TextEdit::singleline(&mut name)
                    .id(ui.id().with("track-name"))
                    .font(FontId::proportional(label_size))
                    .text_color(palette.ink(label_color))
                    .hint_text("Track name")
                    .frame(false)
                    .margin(Margin::symmetric(7, 0))
                    .min_size(name_plate.size())
                    .vertical_align(Align::Center),
            );
            if response.has_focus() {
                p.rect_stroke(
                    name_plate,
                    3,
                    Stroke::new(1.0_f32, palette.focus_border()),
                    StrokeKind::Inside,
                );
            }
            if response.changed() {
                self.gesture();
                self.project.tracks[t].name = name;
            }
        } else {
            text(
                &p,
                name_plate.left_center() + vec2(7.0, 0.0),
                Align2::LEFT_CENTER,
                "Master",
                label_size,
                color,
            );
        }
        let rail = at(left, travel_top, fader_width, travel);
        fader(
            ui,
            rail,
            ui.id().with(("gain", t)),
            &mut gain,
            true,
            color,
            if master {
                "Master volume"
            } else {
                "Track volume"
            },
        );
        let meter = at(
            meter_x,
            travel_top + 7.0,
            meter_width,
            (travel - 14.0).max(14.0),
        );
        if palette.alloy || palette.hardware() {
            control_skin::well(&p, meter.expand(2.0), 3);
        }
        session_meter_scale(&p, meter);
        let levels = if master {
            self.master_stereo()
        } else {
            self.engine
                .as_ref()
                .map_or([0.0; 2], |engine| engine.meter.track_stereo(t))
        };
        let peak = levels[0].max(levels[1]);
        let rms = self.stereo_rms(t);
        let stereo_rms = ((rms[0] * rms[0] + rms[1] * rms[1]) * 0.5).sqrt();
        let readouts = at(0.0, height - 53.0, rect.width(), 24.0);
        let readout_size = if rect.width() >= 108.0 { 10.0 } else { 9.0 };
        for (row, label, level, ink) in [
            (0.0, "Peak", peak, if peak >= 1.0 { CORAL } else { TEXT }),
            (12.0, "RMS", stereo_rms, MUTED),
        ] {
            p.text(
                readouts.center_top() + vec2(0.0, row + 6.0),
                Align2::CENTER_CENTER,
                format!("{label} {} dBFS", dbfs_readout(level)),
                FontId::monospace(readout_size),
                palette.ink(ink),
            );
        }
        ui.interact(
            readouts,
            ui.id().with(("level-readouts", t)),
            Sense::hover(),
        )
        .on_hover_text(format!(
            "Post-fader level (dBFS)\nPeak  L {}  R {}\nRMS   L {}  R {}",
            dbfs_readout(levels[0]),
            dbfs_readout(levels[1]),
            dbfs_readout(rms[0]),
            dbfs_readout(rms[1]),
        ));
        if master {
            self.output_meter(ui, meter, true);
        } else {
            track_stereo_strips(&p, meter, levels);
            pan_dial(
                ui,
                at(control_x, travel_top - 1.0, knob, knob),
                ui.id().with(("pan", t)),
                &mut pan,
            );
            let switch_top =
                (travel_top + knob + 4.0).min(height - if compact { 20.0 } else { 48.0 });
            let switch_width = if compact {
                14.0
            } else if roomy {
                29.0
            } else {
                24.0
            };
            let switch_height = if compact { 17.0 } else { 22.0 };
            let switch_x = control_x
                + (knob
                    - if compact {
                        2.0 * switch_width + 2.0
                    } else {
                        switch_width
                    })
                    * 0.5;
            if mix_switch(
                ui,
                at(switch_x, switch_top, switch_width, switch_height),
                ui.id().with(("mute", t)),
                "M",
                mute,
                BLUE,
                "Mute track",
            ) {
                mute = !mute;
            }
            if mix_switch(
                ui,
                at(
                    switch_x + if compact { switch_width + 2.0 } else { 0.0 },
                    switch_top + if compact { 0.0 } else { switch_height + 4.0 },
                    switch_width,
                    switch_height,
                ),
                ui.id().with(("solo", t)),
                "S",
                solo,
                AMBER,
                "Solo track",
            ) {
                solo = !solo;
            }
        }
        let gain_box = Rect::from_center_size(
            pos2(rail.center().x + 7.0, rect.bottom() - 16.0),
            vec2(66.0, 21.0),
        );
        ui.scope(|ui| {
            let visual = &mut ui.visuals_mut().widgets;
            for widget in [
                &mut visual.inactive,
                &mut visual.hovered,
                &mut visual.active,
            ] {
                widget.bg_fill = palette.recess();
                widget.weak_bg_fill = palette.recess();
            }
            ui.put(
                gain_box,
                egui::DragValue::new(&mut gain)
                    .range(-60.0..=6.0)
                    .fixed_decimals(1)
                    .speed(0.12)
                    .suffix(" dB"),
            )
            .on_hover_text("Click the level to enter a value");
        });
        if previous != (gain, pan, mute, solo) {
            self.gesture();
            if master {
                self.project.master = gain;
            } else {
                let track = &mut self.project.tracks[t];
                (track.gain, track.pan, track.mute, track.solo) = (gain, pan, mute, solo);
            }
        }
    }

    fn master_channel_menu(&mut self, ui: &mut Ui) {
        if ui.button("Open devices").clicked() {
            self.select_master();
            self.show_detail(DetailPane::Devices, false);
            ui.close();
        }
        if ui.button("Show Volume automation").clicked() {
            self.select_master();
            self.view = View::Arrangement;
            self.arrange.automation = true;
            self.arrange.fit_height = false;
            self.arrange.master_height =
                self.arrange.master_height.max(crate::arranger::ROW_HEIGHT);
            ui.close();
        }
    }
}

struct SessionLayout {
    tracks: Rect,
    scenes: Rect,
    master: Rect,
    scene_count: usize,
    display_rows: usize,
    scroll_reserve: f32,
    column: f32,
    slot_height: f32,
    clip_top: f32,
    stop_y: f32,
    mixer_top: f32,
    mixer_height: f32,
    max_scroll: f32,
}

impl SessionLayout {
    fn mixer_limits(surface: Rect, scroll_reserve: f32) -> std::ops::RangeInclusive<f32> {
        let max = (surface.height() - 106.0 - scroll_reserve - f32::from(PANE_GAP)).max(66.0);
        max.min(134.0)..=max
    }

    fn new(surface: Rect, track_count: usize, scene_count: usize, height: Option<f32>) -> Self {
        let content = surface;
        let master_width = (content.width() * 0.13).clamp(119.0, 175.0);
        let scenes_width = (content.width() * 0.125).clamp(104.0, 163.0);
        let master = Rect::from_min_max(
            pos2(content.right() - master_width, content.top()),
            content.max,
        );
        let gutter = f32::from(SECTION_GAP);
        let scenes = Rect::from_min_size(
            pos2(master.left() - gutter - scenes_width, content.top()),
            vec2(scenes_width, content.height()),
        );
        let tracks =
            Rect::from_min_max(content.min, pos2(scenes.left() - gutter, content.bottom()));
        let minimum_column = (content.width() * 0.12).clamp(148.0, 178.0);
        let column = (tracks.width() / track_count.max(1) as f32).max(minimum_column);
        let scroll_reserve = if column * track_count as f32 > tracks.width() + 0.5 {
            9.0
        } else {
            0.0
        };
        let limits = Self::mixer_limits(surface, scroll_reserve);
        let mixer_height = height
            .unwrap_or_else(|| (content.height() * 0.43).clamp(155.0, 278.0))
            .clamp(*limits.start(), *limits.end());
        let mixer_top = content.bottom() - mixer_height - scroll_reserve - f32::from(PANE_GAP);
        let stop_y = mixer_top - 31.0;
        let clip_top = content.top() + 35.0;
        let clip_height = (stop_y - clip_top).max(0.0);
        let rows = scene_count + usize::from(scene_count < crate::project::MAX_SCENES);
        let display_rows = rows
            .max((clip_height / 58.0).ceil() as usize)
            .min(crate::project::MAX_SCENES);
        let slot_height = (clip_height / display_rows.max(1) as f32).max(29.0);
        let max_scroll = (display_rows as f32 * slot_height - clip_height).max(0.0);
        Self {
            tracks,
            scenes,
            master,
            scene_count,
            display_rows,
            scroll_reserve,
            column,
            slot_height,
            clip_top,
            stop_y,
            mixer_top,
            mixer_height,
            max_scroll,
        }
    }
    fn header(&self, column: Rect) -> Rect {
        Rect::from_min_size(column.min, vec2(column.width(), 35.0))
    }
    fn slot_window(&self, column: Rect) -> Rect {
        Rect::from_min_max(
            pos2(column.left(), self.clip_top),
            pos2(column.right(), self.stop_y.max(self.clip_top)),
        )
    }
    fn slot(&self, column: Rect, scene: usize, offset: f32) -> Rect {
        Rect::from_min_max(
            pos2(column.left(), self.row_y(scene, offset)),
            pos2(column.right(), self.row_y(scene + 1, offset)),
        )
    }
    fn row_y(&self, scene: usize, offset: f32) -> f32 {
        self.clip_top + scene as f32 * self.slot_height - offset
    }
    fn paint_row_dividers(&self, painter: &Painter, offset: f32) {
        let pixel = 1.0 / painter.pixels_per_point();
        let stroke = Stroke::new(pixel, LINE);
        for column in [self.tracks, self.scenes] {
            let lane = self.slot_window(column);
            let p = painter.with_clip_rect(lane);
            for row in 0..=self.display_rows {
                let y = self.row_y(row, offset);
                if y >= lane.top() && y < lane.bottom() {
                    p.hline(lane.x_range(), p.round_to_pixel_center(y), stroke);
                }
            }
            p.hline(
                lane.x_range(),
                p.round_to_pixel_center(lane.bottom() - pixel * 0.5),
                stroke,
            );
        }
    }
    fn stop(&self, column: Rect) -> Rect {
        Rect::from_min_size(
            pos2(column.left() + 1.0, self.stop_y + 1.0),
            vec2(column.width() - 2.0, 23.0),
        )
    }
    fn mix(&self, column: Rect) -> Rect {
        Rect::from_min_size(
            pos2(column.left(), self.mixer_top),
            vec2(column.width(), self.mixer_height),
        )
    }
}

#[cfg(test)]
mod session_layout_tests {
    use super::*;

    #[test]
    fn session_scrolls_scene_rows_without_moving_the_mixer_or_rails() {
        let surface = Rect::from_min_size(pos2(290.0, 124.0), vec2(650.0, 292.0));
        let layout = SessionLayout::new(surface, 12, crate::project::MAX_SCENES, None);
        let track = Rect::from_min_size(
            layout.tracks.min,
            vec2(layout.column, layout.tracks.height()),
        );
        let scene = 4;
        assert!(layout.max_scroll > layout.slot_height);
        let first_position = layout.slot(track, scene, 0.0);
        let scrolled = layout.slot(track, scene, layout.slot_height);
        assert!((first_position.top() - scrolled.top() - layout.slot_height).abs() < 0.001);
        assert_eq!(
            scrolled.top(),
            layout.slot(layout.scenes, scene, layout.slot_height).top()
        );
        assert_eq!(layout.mix(track).top(), layout.mix(layout.master).top());
        assert!(layout.mix(track).bottom() < surface.bottom());
        assert_eq!(
            layout.scenes.left() - layout.tracks.right(),
            f32::from(SECTION_GAP)
        );
        assert_eq!(
            layout.master.left() - layout.scenes.right(),
            f32::from(SECTION_GAP)
        );
    }

    #[test]
    fn session_cells_share_full_width_edges_at_fractional_scroll_offsets() {
        let surface = Rect::from_min_size(pos2(190.0, 90.0), vec2(1187.0, 603.0));
        let layout = SessionLayout::new(surface, 5, 6, None);
        let track = Rect::from_min_size(
            layout.tracks.min,
            vec2(layout.column, layout.tracks.height()),
        );
        let first = layout.slot(track, 0, 0.0);
        assert_eq!(first.top(), layout.header(track).bottom());
        let next_column = track.translate(vec2(layout.column, 0.0));
        for offset in [0.0, 12.375] {
            let cell = layout.slot(track, 2, offset);
            assert_eq!(cell.right(), layout.slot(next_column, 2, offset).left());
            assert_eq!(cell.bottom(), layout.slot(track, 3, offset).top());
            assert_eq!(cell.top(), layout.slot(layout.scenes, 2, offset).top());
        }
    }
}

fn session_launch_icon(p: &Painter, center: Pos2, queued: bool, playing: bool) {
    if queued {
        p.circle_stroke(center, 4.0, Stroke::new(1.45_f32, AMBER));
    } else {
        p.add(egui::Shape::convex_polygon(
            vec![
                center + vec2(-3.0, -4.5),
                center + vec2(4.5, 0.0),
                center + vec2(-3.0, 4.5),
            ],
            if playing { MINT } else { TEXT },
            Stroke::NONE,
        ));
    }
}

fn paint_session_channel_header(
    p: &Painter,
    rect: Rect,
    name: &str,
    kind: Option<&str>,
    color: Color32,
    selected: bool,
    has_arm: bool,
) {
    let palette = control_skin::palette(p.ctx());
    let fill = if selected {
        palette.selected()
    } else {
        palette.shell
    };
    p.rect_filled(rect, 0, fill);
    if palette.alloy {
        control_skin::plate(
            p,
            rect,
            fill.lerp_to_gamma(Color32::from_gray(144), 0.23),
            fill.gamma_multiply(0.80),
        );
    }
    p.rect_filled(
        Rect::from_min_size(rect.min, vec2(rect.width(), 2.0)),
        0,
        color,
    );
    let right = rect.right()
        - if kind.is_some() {
            41.0
        } else if has_arm {
            29.0
        } else {
            4.0
        };
    let label = Rect::from_min_max(rect.min, pos2(right, rect.bottom()));
    text(
        &p.with_clip_rect(label),
        rect.left_center() + vec2(10.0, 1.0),
        Align2::LEFT_CENTER,
        name,
        12.5,
        TEXT,
    );
    if let Some(kind) = kind {
        text(
            p,
            rect.right_center() - vec2(8.0, -1.0),
            Align2::RIGHT_CENTER,
            kind,
            9.5,
            MUTED,
        );
    }
}

fn block(
    p: &Painter,
    rect: Rect,
    clip: &Clip,
    color: Color32,
    active: bool,
    tempo: f64,
    zoom: f32,
) {
    let bg = control_skin::palette(p.ctx())
        .canvas
        .lerp_to_gamma(color, if active { 0.32 } else { 0.21 });
    p.rect_filled(rect, 3, bg);
    let title = Rect::from_min_max(
        rect.min,
        pos2(rect.right(), (rect.top() + 19.0).min(rect.bottom())),
    );
    p.rect_filled(
        title,
        egui::CornerRadius {
            nw: 3,
            ne: 3,
            sw: 0,
            se: 0,
        },
        bg.lerp_to_gamma(color, if active { 0.39 } else { 0.27 }),
    );
    text(
        &p.with_clip_rect(title.shrink2(vec2(3.0, 0.0))),
        title.left_center() + vec2(6.0, 0.0),
        Align2::LEFT_CENTER,
        &clip.name,
        10.5,
        TEXT,
    );
    p.hline(
        title.x_range(),
        title.bottom() - 0.5,
        Stroke::new(1.0_f32, color.gamma_multiply(0.44)),
    );
    let body = Rect::from_min_max(
        pos2(rect.left() + 2.0, title.bottom() + 2.0),
        rect.right_bottom() - vec2(2.0, 3.0),
    );
    clip_thumbnail(p, body, clip, color, tempo, zoom);
    if active {
        p.rect_stroke(rect, 3, Stroke::new(1.3_f32, color), StrokeKind::Inside);
    }
}

fn clip_thumbnail(p: &Painter, body: Rect, clip: &Clip, color: Color32, tempo: f64, zoom: f32) {
    if !body.is_positive() {
        return;
    }
    match &clip.source {
        Source::Midi(notes) => {
            let (lo, hi) = pitch_limits(notes, 48);
            for note in notes {
                let start = note.beat - clip.offset;
                let end = start + note.length;
                if start >= clip.beats || end <= 0.0 {
                    continue;
                }
                let x = |value: f64| body.left() + (value / clip.beats) as f32 * body.width();
                let y = body.bottom()
                    - f32::from(note.pitch - lo) / f32::from((hi - lo).max(1)) * body.height();
                p.line_segment(
                    [pos2(x(start.max(0.0)), y), pos2(x(end.min(clip.beats)), y)],
                    Stroke::new(1.35_f32, color.gamma_multiply(0.95)),
                );
            }
        }
        Source::Audio { .. } => audio_waveform(p, body, clip, tempo, color, 1.25 * zoom),
    }
}

fn pitch_limits(notes: &[Note], fallback: u8) -> (u8, u8) {
    let low = notes.iter().map(|n| n.pitch).min().unwrap_or(fallback);
    let high = notes.iter().map(|n| n.pitch).max().unwrap_or(fallback);
    (low.saturating_sub(1), high.saturating_add(1).min(127))
}

fn audio_waveform(p: &Painter, r: Rect, clip: &Clip, tempo: f64, color: Color32, zoom: f32) {
    let Source::Audio {
        rate,
        frames: source,
    } = &clip.source
    else {
        return;
    };
    let Some(frames) = clip.audio_frames(tempo) else {
        return;
    };
    let sample_rate = f64::from(*rate);
    let source_offset = (clip.offset * sample_rate).fract();
    let first_frame = (clip.offset * sample_rate).floor() as usize;
    let duration = clip.beats * clip.unit(tempo);
    let apply_fades = clip.fade_in > 0.0 || clip.fade_out > 0.0;
    if frames.is_empty() {
        return;
    }
    let count = (r.width().ceil() as usize).max(1);
    let peaks = (frames.len() / count >= 64)
        .then(|| wave_peaks::source(p.ctx(), source))
        .flatten();
    let mid = r.center().y;
    let visible = r.intersect(p.clip_rect());
    if !visible.is_positive() {
        return;
    }
    let to_bin = |x: f32| ((x - r.left()) / r.width() * count as f32) as usize;
    for i in to_bin(visible.left())..=(to_bin(visible.right()) + 1).min(count - 1) {
        let start = i * frames.len() / count;
        let end = ((i + 1) * frames.len() / count).max(start + 1);
        let mut lo = 0.0_f32;
        let mut hi = 0.0_f32;
        let from = (start as f64 - source_offset) / sample_rate;
        let through = (end as f64 - source_offset) / sample_rate;
        if let Some(peaks) = &peaks
            && (!apply_fades
                || (from >= clip.fade_left() && through <= duration - clip.fade_right()))
        {
            [lo, hi] = peaks.between(source, first_frame + start, first_frame + end);
        } else {
            for (offset, &[left, right]) in frames[start..end]
                .iter()
                .enumerate()
                .step_by(((end - start) / 48).max(1))
            {
                let envelope = if apply_fades {
                    clip.fade_gain(
                        ((start + offset) as f64 - source_offset) / sample_rate,
                        duration,
                    )
                } else {
                    1.0
                };
                lo = lo.min(left * envelope).min(right * envelope);
                hi = hi.max(left * envelope).max(right * envelope);
            }
        }
        let scale = r.height() * 0.5 * zoom;
        let x = r.left() + i as f32 / count as f32 * r.width();
        p.line_segment(
            [
                pos2(x, (mid - hi * scale).max(r.top())),
                pos2(x, (mid - lo * scale).min(r.bottom()) + 0.5),
            ],
            Stroke::new(1.0_f32, color),
        );
    }
}
impl Workstation {
    fn detail(&mut self, ui: &mut Ui) {
        let avail = ui.available_size();
        let inspector_limit = (avail.x - 300.0).clamp(INSPECTOR_MIN, INSPECTOR_MAX);
        let inspector_width = self
            .clip_inspector_width
            .unwrap_or(INSPECTOR)
            .clamp(INSPECTOR_MIN, inspector_limit);
        ui.horizontal_top(|ui| {
            let gap = f32::from(PANE_GAP);
            ui.spacing_mut().item_spacing.x = gap;
            let selection = self
                .selection
                .or(if self.view == View::Arrangement {
                    self.arrange.detail
                } else {
                    None
                })
                .filter(|&s| self.clip(s).is_some());
            let inspector = frame(control_skin::palette(ui.ctx()).shell, 11, 9)
                .corner_radius(CONTENT_RADIUS)
                .show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.set_width(inspector_width - 22.0);
                        ui.set_min_height((avail.y - 18.0).max(0.0));
                        if let Some(s) = selection {
                            self.inspector(ui, s);
                        } else if self.device_master {
                            ui.label(RichText::new("Master").size(14.0).strong());
                            caption(ui, "Stereo output");
                            if compact(ui, "Open devices", false).clicked() {
                                self.show_detail(DetailPane::Devices, false);
                            }
                        } else if self.project.tracks.get(self.track).is_some() {
                            ui.label(RichText::new("Track").size(14.0).strong());
                            self.track_inspector(ui, self.track);
                        } else {
                            ui.label(RichText::new("Clip editor").size(14.0).strong());
                        }
                    });
                })
                .response
                .rect;
            let gutter = Rect::from_min_size(inspector.right_top(), vec2(gap, inspector.height()));
            let grip = ui
                .interact(
                    gutter,
                    ui.id().with("clip-inspector-resize"),
                    Sense::click_and_drag(),
                )
                .on_hover_and_drag_cursor(egui::CursorIcon::ResizeHorizontal)
                .on_hover_text("Drag to resize the clip inspector. Double-click to reset.");
            if grip.drag_started()
                && let Some(press) = ui.input(|input| input.pointer.press_origin())
            {
                ui.ctx()
                    .data_mut(|data| data.insert_temp(grip.id, inspector.right() - press.x));
            }
            if grip.double_clicked() {
                self.clip_inspector_width = Some(INSPECTOR);
            } else if (grip.dragged() || grip.drag_stopped())
                && let Some(pointer) = grip.interact_pointer_pos()
            {
                let offset = ui
                    .ctx()
                    .data(|data| data.get_temp::<f32>(grip.id))
                    .unwrap_or(0.0);
                self.clip_inspector_width = Some(
                    (pointer.x - inspector.left() + offset).clamp(INSPECTOR_MIN, inspector_limit),
                );
                ui.ctx().request_repaint();
            }
            if self.library.persist_workspace
                && (grip.drag_stopped() || grip.double_clicked())
                && let Some(width) = self.clip_inspector_width
            {
                crate::browser::save_workspace_value(
                    "clip-inspector-width",
                    &format!("{width:.1}"),
                );
            }
            ui.vertical(|ui| {
                ui.set_width((avail.x - inspector.width() - gap).max(140.0));
                ui.set_min_height(avail.y);
                let editor = ui.available_rect_before_wrap().intersect(ui.clip_rect());
                if let Some(s) = selection {
                    let clip = self.clip(s).unwrap();
                    let color = track_color(self.project.tracks[s.track()].color);
                    match &clip.source {
                        Source::Midi(_) => self.piano_roll(ui, s, color),
                        Source::Audio { frames, rate } => {
                            let frames = frames.clone();
                            let rate = *rate;
                            let from = (clip.offset * f64::from(rate)).floor() as usize;
                            let until = ((clip.offset + clip.beats * clip.unit(self.project.tempo))
                                * f64::from(rate))
                            .ceil() as usize;
                            let frames = &frames[from.min(frames.len())..until.min(frames.len())];
                            frame(control_skin::palette(ui.ctx()).panel, 9, 5).show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Sample").size(13.0).strong());
                                    if compact(ui, "Reverse", false)
                                        .on_hover_text("Reverse the selected audio clip")
                                        .clicked()
                                    {
                                        self.reverse_audio_clip(s);
                                    }
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        caption(
                                            ui,
                                            format!(
                                                "{:.2} s  ·  {:.1} kHz",
                                                frames.len() as f64 / f64::from(rate),
                                                f64::from(rate) / 1000.0
                                            ),
                                        );
                                    });
                                });
                            });
                            let dims = vec2(
                                ui.available_width(),
                                (ui.available_height()
                                    .min(ui.clip_rect().bottom() - ui.next_widget_position().y)
                                    - 4.0)
                                    .max(40.0),
                            );
                            let (r, response) = ui.allocate_exact_size(dims, Sense::click());
                            let p = ui.painter();
                            p.rect_filled(r, CONTENT_RADIUS, control_skin::palette(p.ctx()).canvas);
                            p.hline(r.x_range(), r.center().y, Stroke::new(1.0_f32, LINE));
                            let waveform_area = Rect::from_min_max(
                                r.min + vec2(10.0, 22.0),
                                r.max - vec2(10.0, 7.0),
                            );
                            let mut display_clip = self.clip(s).unwrap().clone();
                            if let (
                                Selection::Region(track, index),
                                Some(crate::arranger::Preview::Fade(t, i, edit)),
                            ) = (s, self.arrange.preview)
                                && (track, index) == (t, i)
                            {
                                edit.apply(&mut display_clip);
                            }
                            let beats = display_clip.beats;
                            let mut step = 1.0;
                            while waveform_area.width().max(1.0) * ((step / beats) as f32) < 24.0 {
                                step *= 2.0;
                            }
                            let grid = p.with_clip_rect(r);
                            for tick in 0..=(beats / step).floor() as usize {
                                let beat = tick as f64 * step;
                                let x = waveform_area.left()
                                    + (beat / beats) as f32 * waveform_area.width();
                                grid.vline(x, waveform_area.y_range(), Stroke::new(1.0_f32, LINE));
                                if tick == 0 || (waveform_area.right() - x) > 19.0 {
                                    text(
                                        &grid,
                                        pos2(x + 3.0, r.top() + 10.0),
                                        Align2::LEFT_CENTER,
                                        format!("{}", beat as usize + 1),
                                        10.0,
                                        MUTED,
                                    );
                                }
                            }
                            self.paint_clip_context(p, waveform_area, s, |beat| {
                                waveform_area.left() + (beat / beats) as f32 * waveform_area.width()
                            });
                            audio_waveform(
                                p,
                                waveform_area,
                                &display_clip,
                                self.project.tempo,
                                color,
                                2.0 * self.arrange.waveform_gain,
                            );
                            if self.view == View::Arrangement
                                && let Selection::Region(track, index) = s
                                && response.clicked()
                                && let Some(pos) = response.interact_pointer_pos()
                            {
                                let start = self.project.tracks[track].regions[index].start;
                                let delta = f64::from(
                                    ((pos.x - waveform_area.left()) / waveform_area.width())
                                        .clamp(0.0, 1.0),
                                ) * beats;
                                self.arrange_select(
                                    Point {
                                        track,
                                        beat: start + delta,
                                    },
                                    false,
                                );
                                self.arrange.detail = Some(s);
                            }
                        }
                    }
                } else {
                    ui.centered_and_justified(|ui| {
                        ui.label(
                            RichText::new("Select a clip to open its editor")
                                .size(13.0)
                                .color(control_skin::palette(ui.ctx()).ink(MUTED)),
                        );
                    });
                }
                round_content(
                    ui.painter(),
                    editor,
                    CONTENT_RADIUS,
                    control_skin::palette(ui.ctx()).panel,
                );
            });
        });
    }

    fn reverse_audio_clip(&mut self, selection: Selection) {
        let Some(clip) = self.clip(selection) else {
            return;
        };
        let Source::Audio { frames, rate } = &clip.source else {
            return;
        };
        let rate = *rate;
        let offset = (frames.len() as f64 / f64::from(rate)
            - clip.offset
            - clip.beats * clip.unit(self.project.tempo))
        .max(0.0);
        let reversed = std::sync::Arc::new(frames.iter().rev().copied().collect());
        self.edit();
        if let Some(clip) = self.clip_mut(selection) {
            clip.offset = offset;
            clip.source = Source::Audio {
                frames: reversed,
                rate,
            };
        }
    }

    fn paint_clip_context(
        &self,
        p: &Painter,
        rect: Rect,
        selection: Selection,
        x: impl Fn(f64) -> f32,
    ) {
        if self.view != View::Arrangement {
            return;
        }
        let Selection::Region(track, index) = selection else {
            return;
        };
        let region = &self.project.tracks[track].regions[index];
        let p = p.with_clip_rect(rect);
        if let Some(span) = self.arrange.range
            && span.tracks().contains(&track)
        {
            let (start, end) = span.bounds();
            let start = (start - region.start).max(0.0);
            let end = (end - region.start).min(region.clip.beats);
            if start < end {
                let tint =
                    Rect::from_min_max(pos2(x(start), rect.top()), pos2(x(end), rect.bottom()));
                p.rect_filled(tint, 0, BLUE.gamma_multiply(0.22));
                p.rect_stroke(
                    tint,
                    0,
                    Stroke::new(1.0_f32, BLUE.gamma_multiply(0.67)),
                    StrokeKind::Inside,
                );
            }
        } else if self.arrange.cursor.track == track {
            let at = self.arrange.cursor.beat - region.start;
            if (0.0..=region.clip.beats).contains(&at) {
                p.vline(
                    x(at),
                    rect.y_range(),
                    Stroke::new(1.0_f32, Color32::from_rgb(239, 198, 137)),
                );
            }
        }
        if self.playing() {
            let at = self.beat() - region.start;
            if (0.0..region.clip.beats).contains(&at) {
                p.vline(x(at), rect.y_range(), Stroke::new(1.0_f32, BLUE));
            }
        }
    }

    fn inspector(&mut self, ui: &mut Ui, selection: Selection) {
        let clip = self.clip(selection).unwrap();
        if matches!(clip.source, Source::Midi(_)) {
            self.midi_inspector(ui, selection);
            return;
        }
        let mut name = clip.name.clone();
        let unit = clip.unit(self.project.tempo);
        let start = clip.offset;
        let end = start + clip.beats * unit;
        let Source::Audio { frames, rate } = &clip.source else {
            return;
        };
        let source_end = (frames.len() as f64 / f64::from(*rate)).max(end);
        let minimum = unit * crate::project::MIN_BEATS;
        let max_length = match selection {
            Selection::Region(track, index) => {
                (MAX_BEAT - self.project.tracks[track].regions[index].start) * unit
            }
            Selection::Slot(..) => MAX_BEAT * unit,
        };
        let color = track_color(self.project.tracks[selection.track()].color);
        let instrument = self.project.tracks[selection.track()].instrument;
        ui.horizontal(|ui| {
            let (icon, _) = ui.allocate_exact_size(vec2(23.0, 23.0), Sense::hover());
            track_icon(ui.painter(), icon.center(), instrument, color);
            ui.label(RichText::new("Audio Clip").size(14.0).strong());
        });
        ui.add_space(3.0);
        let name_response = ui.add(
            egui::TextEdit::singleline(&mut name)
                .desired_width(159.0)
                .char_limit(80),
        );
        if self.view == View::Arrangement && std::mem::take(&mut self.arrange.rename) {
            name_response.request_focus();
        }
        if name_response.changed() {
            self.gesture();
            self.clip_mut(selection).unwrap().name = name;
        }
        ui.add_space(5.0);
        caption(ui, "SOURCE REGION");
        let (mut new_start, mut new_end) = (start, end);
        egui::Grid::new(("audio-region", selection.track()))
            .num_columns(2)
            .show(ui, |ui| {
                ui.label("Start");
                ui.add(
                    egui::DragValue::new(&mut new_start)
                        .range((end - max_length).max(0.0)..=(end - minimum).max(0.0))
                        .speed(0.005)
                        .fixed_decimals(3)
                        .suffix(" s"),
                );
                ui.end_row();
                ui.label("End");
                ui.add(
                    egui::DragValue::new(&mut new_end)
                        .range(start + minimum..=source_end.min(start + max_length))
                        .speed(0.005)
                        .fixed_decimals(3)
                        .suffix(" s"),
                );
                ui.end_row();
            });
        if new_start != start || new_end != end {
            self.gesture();
            let clip = self.clip_mut(selection).unwrap();
            clip.fade_in_elapsed = (clip.fade_in_elapsed + new_start - start).max(0.0);
            clip.fade_out_elapsed = (clip.fade_out_elapsed + end - new_end).max(0.0);
            clip.offset = new_start;
            clip.beats = ((new_end - new_start) / unit).max(crate::project::MIN_BEATS);
        }
        if let Selection::Region(t, r) = selection {
            let start = self.project.tracks[t].regions[r].start;
            mono(
                ui,
                format!(
                    "START  {}.{}",
                    start as usize / 4 + 1,
                    start as usize % 4 + 1
                ),
                10.0,
                MUTED,
            );
        }
        ui.add_space(7.0);
        ui.separator();
        let label = if matches!(selection, Selection::Region(..)) {
            "Copy to Session"
        } else {
            "Copy to Arrangement"
        };
        if compact(ui, label, false).clicked() {
            self.transfer(selection);
        }
        if compact(ui, "Duplicate", false).clicked() {
            self.duplicate_clip();
        }
    }

    fn track_inspector(&mut self, ui: &mut Ui, t: usize) {
        ui.add_space(3.0);
        let track = &self.project.tracks[t];
        let name = track.name.clone();
        let mut instrument = track.instrument;
        ui.add(egui::Label::new(RichText::new(name).color(track_color(track.color))).truncate());
        if let Some(current) = instrument {
            egui::ComboBox::from_id_salt("track-instrument")
                .selected_text(format!("{current:?}"))
                .show_ui(ui, |ui| {
                    for synth in Instrument::ALL {
                        ui.selectable_value(&mut instrument, Some(synth), format!("{synth:?}"));
                    }
                });
        } else {
            caption(ui, "AUDIO");
        }
        let mut pan = track.pan;
        ui.add(
            egui::DragValue::new(&mut pan)
                .range(-1.0..=1.0)
                .speed(0.012)
                .fixed_decimals(2)
                .prefix("Pan "),
        );
        if pan != track.pan || instrument != track.instrument {
            self.gesture();
            self.project.tracks[t].pan = pan;
            self.project.tracks[t].instrument = instrument;
        }
    }

    fn midi_quantize_window(&mut self, ctx: &Context, selection: Selection) {
        let mut open = true;
        let mut apply = false;
        egui::Window::new("Quantize MIDI")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                let settings = &mut self.midi.quantize;
                let grids = [
                    (None, "Editor grid"),
                    (Some(1.0), "1/4"),
                    (Some(0.5), "1/8"),
                    (Some(1.0 / 3.0), "1/8 triplet"),
                    (Some(0.25), "1/16"),
                    (Some(1.0 / 6.0), "1/16 triplet"),
                    (Some(0.125), "1/32"),
                ];
                egui::ComboBox::from_id_salt("quantize-grid")
                    .selected_text(
                        grids
                            .iter()
                            .find(|(value, _)| *value == settings.grid)
                            .map_or("Editor grid", |(_, name)| *name),
                    )
                    .show_ui(ui, |ui| {
                        for (value, name) in grids {
                            ui.selectable_value(&mut settings.grid, value, name);
                        }
                    });
                ui.add(
                    egui::Slider::new(&mut settings.amount, 0.0..=100.0)
                        .suffix("%")
                        .text("Amount"),
                );
                ui.horizontal(|ui| {
                    ui.checkbox(&mut settings.starts, "Note starts");
                    ui.checkbox(&mut settings.ends, "Note ends");
                });
                apply = ui
                    .add_enabled(
                        settings.starts || settings.ends,
                        egui::Button::new("Quantize"),
                    )
                    .clicked();
            });
        if apply {
            self.midi_quantize(selection);
        }
        self.midi.quantize_open = open && !apply;
    }

    fn piano_roll(&mut self, ui: &mut Ui, selection: Selection, color: Color32) {
        let pane_top = ui.next_widget_position().y;
        if self.midi.active != Some(selection) {
            self.note_origin = 0.0;
            self.pitch_shift = 0;
        }
        self.midi.bind(selection);
        self.midi_keys(ui.ctx(), selection);
        frame(control_skin::palette(ui.ctx()).panel, 10, 6).show(ui, |ui| {
            use icons::{Icon, button};
            ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
            ui.spacing_mut().interact_size.y = CONTROL_HEIGHT;
            ui.horizontal(|ui| {
                if button(ui, Icon::Pencil, self.midi.draw, true, "Draw notes · B").clicked() {
                    self.midi.draw = !self.midi.draw;
                }
                if button(
                    ui,
                    Icon::Velocity,
                    self.midi.velocity_lane,
                    true,
                    "Show velocity lane",
                )
                .clicked()
                {
                    self.midi.velocity_lane = !self.midi.velocity_lane;
                }
                ui.add_space(5.0);
                let display = if (self.midi.step - 1.0 / 6.0).abs() < 0.00001 {
                    "1/16T".into()
                } else {
                    format!("1/{}", (4.0 / self.midi.step).round() as u32)
                };
                let grid = compact(
                    ui,
                    if self.midi.snap { &display } else { "Free" },
                    self.midi.snap,
                )
                .on_hover_text("Piano roll grid and snap");
                egui::Popup::menu(&grid).show(|ui| {
                    if ui.checkbox(&mut self.midi.snap, "Snap").changed() {
                        ui.close();
                    }
                    ui.separator();
                    for (label, step) in [
                        ("1 bar", 4.0),
                        ("1/2", 2.0),
                        ("1/4", 1.0),
                        ("1/8", 0.5),
                        ("1/16", 0.25),
                        ("1/16 triplet", 1.0 / 6.0),
                        ("1/32", 0.125),
                    ] {
                        if ui
                            .selectable_value(&mut self.midi.step, step, label)
                            .clicked()
                        {
                            self.midi.snap = true;
                            ui.close();
                        }
                    }
                });
                if button(
                    ui,
                    Icon::Fit,
                    false,
                    true,
                    "Fit clip width · W\nShift-click to fit pitches · H",
                )
                .clicked()
                {
                    if ui.input(|input| input.modifiers.shift) {
                        self.midi.fit_pitch = true;
                    } else {
                        self.midi.zoom = 1.0;
                        self.note_origin = 0.0;
                    }
                }
                ui.add_space(5.0);
                if button(
                    ui,
                    Icon::Fold,
                    self.midi.fold,
                    true,
                    "Show only pitches used in this clip · F",
                )
                .clicked()
                {
                    self.midi.toggle_fold();
                }
                let scale_tip = self.project.key.map_or_else(
                    || "Set a project key to enable Scale mode".into(),
                    |key| format!("Show only notes in {} · G", key.label()),
                );
                if ui
                    .add_enabled_ui(self.project.key.is_some(), |ui| {
                        compact(ui, "Scale", self.midi_scale().is_some())
                    })
                    .inner
                    .on_hover_text(&scale_tip)
                    .on_disabled_hover_text(&scale_tip)
                    .clicked()
                {
                    self.midi.toggle_scale_fold();
                    self.prune_midi_scale_selection(selection);
                }
                if button(
                    ui,
                    Icon::Headphones,
                    self.midi.audition,
                    true,
                    "Hear notes when clicking the keyboard or editing",
                )
                .clicked()
                {
                    self.midi.audition = !self.midi.audition;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let hint = if self.midi.draw {
                        "Drag to draw · Right-click to erase"
                    } else {
                        "Drag notes · Ctrl copies · Alt sets velocity"
                    };
                    let info = button(ui, Icon::Info, false, true, hint);
                    egui::Popup::menu(&info).show(|ui| {
                        ui.label(hint);
                    });
                });
            });
        });
        if self.midi.quantize_open {
            self.midi_quantize_window(ui.ctx(), selection);
        }
        let clip = self.clip(selection).unwrap();

        let beats = clip.beats;
        let offset = clip.offset;
        let available = ui.available_size();
        let visible_height = available
            .y
            .min(ui.clip_rect().bottom() - ui.next_widget_position().y);
        let (r, _) = ui.allocate_exact_size(
            vec2(available.x, (visible_height - 1.0).max(42.0)),
            Sense::hover(),
        );
        self.midi.bounds = Some(Rect::from_min_max(pos2(r.left(), pane_top), r.max));
        let base = self.midi_base(selection.track());
        let mut display_beats = (beats / self.midi.zoom).max(0.0625);
        if ui.rect_contains_pointer(r) {
            let (scroll, modifiers, pointer) =
                ui.input(|i| (i.raw_scroll_delta, i.modifiers, i.pointer.hover_pos()));
            if modifiers.command
                && let Some(pointer) = pointer
            {
                let ratio = f64::from(
                    ((pointer.x - r.left() - piano::WIDTH) / (r.width() - piano::WIDTH).max(1.0))
                        .clamp(0.0, 1.0),
                );
                let anchor = self.note_origin + ratio * display_beats;
                self.midi.zoom = (self.midi.zoom * f64::from((scroll.y * 0.005).exp()))
                    .clamp(1.0, (beats / 0.125).max(1.0));
                display_beats = (beats / self.midi.zoom).max(0.0625);
                self.note_origin = anchor - ratio * display_beats;
            } else if modifiers.shift || scroll.x.abs() > scroll.y.abs() {
                let move_x = if scroll.x.abs() > 0.0 {
                    scroll.x
                } else {
                    scroll.y
                };
                self.note_origin -= f64::from(move_x / r.width()) * display_beats;
            } else if scroll.y.abs() > 1.0 {
                self.midi.fit_pitch = false;
                let steps = (scroll.y / 32.0).abs().round().clamp(1.0, 7.0);
                self.pitch_shift += (scroll.y.signum() * steps) as i16;
            }
        }
        let top = 21.0;
        let velocity_height_id = egui::Id::new("midi-velocity-height");
        let velocity_limits = 26.0..=(r.height() - top - 66.0).max(26.0);
        let rail = if self.midi.velocity_lane && r.height() >= 115.0 {
            ui.ctx()
                .data(|data| data.get_temp::<f32>(velocity_height_id))
                .unwrap_or_else(|| (r.height() * 0.24).clamp(31.0, 74.0))
                .clamp(*velocity_limits.start(), *velocity_limits.end())
        } else {
            0.0
        };
        let grid = Rect::from_min_max(
            r.left_top() + vec2(piano::WIDTH, top),
            r.max - vec2(0.0, rail),
        );
        let velocity_rect = Rect::from_min_max(pos2(grid.left(), grid.bottom()), r.max);
        let scale = self.midi_scale();
        let in_scale = |pitch| scale.is_none_or(|key| key.contains_pitch(pitch));
        let mut visible_rows = (grid.height() / 13.0).floor().clamp(8.0, 48.0) as i16;
        let mut pitches = Vec::new();
        if (self.midi.fold || self.midi.fit_pitch)
            && let Some(Source::Midi(notes)) = self.clip(selection).map(|clip| &clip.source)
        {
            pitches.extend(
                notes
                    .iter()
                    .filter(|note| {
                        in_scale(note.pitch)
                            && note.beat < offset + beats
                            && note.beat + note.length > offset
                    })
                    .map(|note| i16::from(note.pitch)),
            );
            pitches.sort_unstable();
            pitches.dedup();
        }
        if scale.is_none()
            && !self.midi.fold
            && let (Some(&low), Some(&high)) = (pitches.first(), pitches.last())
        {
            visible_rows = visible_rows.max((high - low + 5).min(128));
            self.pitch_shift = low - (visible_rows - (high - low + 1)) / 2 - base;
            pitches.clear();
        }
        let folded = scale.is_some() || self.midi.fold && !pitches.is_empty();
        if scale.is_some() {
            let allowed: Vec<i16> = (0..=127).filter(|&pitch| in_scale(pitch as u8)).collect();
            let mut count = visible_rows as usize;
            if let (Some(&low), Some(&high)) = (pitches.first(), pitches.last()) {
                let low = allowed.partition_point(|&pitch| pitch < low);
                let high = allowed.partition_point(|&pitch| pitch <= high);
                let used = high - low;
                count = count.max(used + 4).min(allowed.len());
                let first = low
                    .saturating_sub((count - used) / 2)
                    .min(allowed.len() - count);
                self.pitch_shift = allowed[first] - base;
            }
            count = count.min(allowed.len());
            self.pitch_shift = self
                .pitch_shift
                .clamp(allowed[0] - base, allowed[allowed.len() - count] - base);
            let first = allowed.partition_point(|&pitch| pitch < base + self.pitch_shift);
            pitches = allowed[first..first + count].to_vec();
        } else if pitches.is_empty() {
            self.pitch_shift = self.pitch_shift.clamp(-base, 128 - visible_rows - base);
            let lo = base + self.pitch_shift;
            pitches.extend(lo..lo + visible_rows);
        } else if !self.midi.fit_pitch && pitches.len() > visible_rows as usize {
            self.pitch_shift = self.pitch_shift.clamp(-base, 127 - base);
            let first = pitches
                .partition_point(|&pitch| pitch < base + self.pitch_shift)
                .min(pitches.len() - visible_rows as usize);
            pitches = pitches[first..first + visible_rows as usize].to_vec();
        }
        let row = grid.height() / pitches.len() as f32;
        self.note_origin = self
            .note_origin
            .clamp(0.0, (beats - display_beats).max(0.0));
        let first_beat = self.note_origin;
        let beat_x =
            |b: f64| grid.left() + ((b - first_beat) / display_beats) as f32 * grid.width();
        let pitch_y = |n: i16| {
            pitches
                .binary_search(&n)
                .ok()
                .map(|index| grid.bottom() - (index + 1) as f32 * row)
        };
        let pitch_at = |y: f32| {
            let index = ((grid.bottom() - y) / row).floor() as usize;
            pitches[index.min(pitches.len() - 1)] as u8
        };
        let p = ui.painter().clone();
        p.rect_filled(r, 0, control_skin::palette(p.ctx()).canvas);
        p.rect_filled(
            Rect::from_min_size(r.min, vec2(r.width(), top)),
            0,
            control_skin::palette(p.ctx()).shell,
        );
        let key_rect =
            Rect::from_min_max(pos2(r.left(), grid.top()), pos2(grid.left(), grid.bottom()));
        let keys = ui
            .interact(
                key_rect,
                ui.id().with("piano-keys"),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let keyboard = piano::Keyboard::new(key_rect, &pitches, folded);
        keys.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, true, "Piano keys"));
        let key_note = keys.interact_pointer_pos().and_then(|at| keyboard.hit(at));
        let last_key = keys.id.with("pitch");
        let preview_key = if (keys.is_pointer_button_down_on() || keys.clicked())
            && let Some(pitch) = key_note
        {
            ui.ctx().data_mut(|data| {
                let old = data.get_temp::<u8>(last_key);
                data.insert_temp(last_key, pitch);
                (old != Some(pitch)).then_some(pitch)
            })
        } else {
            ui.ctx().data_mut(|data| data.remove::<u8>(last_key));
            None
        };
        let highlighted_key = key_note.or_else(|| keys.hover_pos().and_then(|at| keyboard.hit(at)));
        keyboard.paint(
            &p,
            highlighted_key,
            keys.is_pointer_button_down_on(),
            self.project.tracks[selection.track()]
                .instrument
                .is_some_and(Instrument::is_drums),
            scale.map(|key| key.root),
            color,
        );
        let palette = control_skin::palette(p.ctx());
        for &pitch in &pitches {
            let y = pitch_y(pitch).unwrap();
            let black = piano::is_black(pitch);
            p.rect_filled(
                Rect::from_min_size(pos2(grid.left(), y), vec2(grid.width(), row)),
                0,
                if highlighted_key == Some(pitch as u8) {
                    palette.selected()
                } else if scale.is_some_and(|key| i16::from(key.root) == pitch % 12) {
                    palette.canvas.lerp_to_gamma(color, 0.13)
                } else if black {
                    palette.canvas
                } else {
                    palette.canvas.lerp_to_gamma(palette.panel, 0.70)
                },
            );
            p.hline(
                grid.x_range(),
                y,
                Stroke::new(1.0_f32, palette.grid_ink(14)),
            );
        }
        let gp = p.with_clip_rect(Rect::from_min_max(pos2(grid.left(), r.top()), r.max));
        let step = self.midi.step.max(
            (display_beats / f64::from(grid.width()) * 6.0)
                .log2()
                .ceil()
                .exp2(),
        );
        for tick in (first_beat / step).floor() as usize
            ..=((first_beat + display_beats) / step).ceil() as usize
        {
            let beat = tick as f64 * step;
            let x = beat_x(beat);
            let is_bar = beat % 4.0 == 0.0;
            gp.vline(
                x,
                r.y_range(),
                Stroke::new(
                    1.0_f32,
                    if is_bar {
                        palette.grid_ink(39)
                    } else if beat.fract() == 0.0 {
                        palette.grid_ink(25)
                    } else {
                        palette.grid_ink(12)
                    },
                ),
            );
            if is_bar && beat < first_beat + display_beats {
                text(
                    &gp,
                    pos2(x + 4.0, r.top() + 8.5),
                    Align2::LEFT_CENTER,
                    beat as usize / 4 + 1,
                    9.5,
                    MUTED,
                );
            }
        }
        let source = match selection {
            Selection::Region(track, index) => {
                &self.project.tracks[track].regions[index].clip.source
            }
            Selection::Slot(track, index) => {
                &self.project.tracks[track].slots[index]
                    .as_ref()
                    .unwrap()
                    .source
            }
        };
        let Source::Midi(source_notes) = source else {
            return;
        };
        let notes = self.midi.preview.as_deref().unwrap_or(source_notes);
        let gp = p.with_clip_rect(grid);
        self.paint_clip_context(&gp, grid, selection, beat_x);
        if self.midi.focused {
            gp.vline(
                beat_x(self.midi.cursor),
                grid.y_range(),
                Stroke::new(1.0_f32, color.lerp_to_gamma(TEXT, 0.5).gamma_multiply(0.68)),
            );
        }
        if rail > 0.0 {
            p.rect_filled(velocity_rect, 0, control_skin::palette(p.ctx()).recess());
            p.hline(
                velocity_rect.x_range(),
                velocity_rect.top(),
                Stroke::new(1.0_f32, EDGE),
            );
            p.hline(
                velocity_rect.x_range(),
                velocity_rect.center().y,
                Stroke::new(1.0_f32, LINE),
            );
            text(
                &p,
                pos2(r.left() + 8.0, velocity_rect.center().y),
                Align2::LEFT_CENTER,
                "VEL",
                10.0,
                MUTED,
            );
            let vp = p.with_clip_rect(velocity_rect);
            for (i, n) in notes.iter().enumerate() {
                if !in_scale(n.pitch) || n.beat < offset || n.beat >= offset + beats {
                    continue;
                }
                let px = beat_x(n.beat - offset);
                let y = velocity_rect.bottom() - 4.0 - (rail - 8.0) * n.velocity;
                let ink = if self.midi.picked.contains(&i) {
                    TEXT
                } else {
                    color
                };
                vp.vline(
                    px,
                    y..=velocity_rect.bottom() - 2.0,
                    Stroke::new(1.0_f32, ink),
                );
                vp.circle_filled(pos2(px, y), 2.4, ink);
            }
        }
        for (index, note) in notes.iter().enumerate() {
            let pitch = i16::from(note.pitch);
            let Some(y) = pitch_y(pitch) else { continue };
            let local = note.beat - offset;
            if local + note.length <= 0.0 || local >= beats {
                continue;
            }
            let x = beat_x(local.max(0.0));
            let width = (beat_x((local + note.length).min(beats)) - x - 1.0).max(2.0);
            let note_rect =
                Rect::from_min_size(pos2(x + 1.0, y + 1.0), vec2(width, (row - 2.0).max(2.0)));
            let picked = self.midi.picked.contains(&index);
            gp.rect_filled(
                note_rect,
                2,
                if picked {
                    color.lerp_to_gamma(TEXT, 0.29)
                } else {
                    color.gamma_multiply(0.76 + note.velocity * 0.24)
                },
            );
            if picked {
                gp.rect_stroke(note_rect, 2, Stroke::new(1.0_f32, TEXT), StrokeKind::Inside);
            }
        }
        if let Some(marquee) = self.midi.marquee {
            gp.rect_filled(marquee, 0, BLUE.gamma_multiply(0.20));
            gp.rect_stroke(marquee, 0, Stroke::new(1.0_f32, BLUE), StrokeKind::Inside);
        }
        let targets = Rect::from_min_max(grid.min, r.max);
        let interaction = ui.interact(targets, ui.id().with("note-grid"), Sense::click_and_drag());
        let local = |x: f32| {
            (first_beat + display_beats * f64::from((x - grid.left()) / grid.width()))
                .clamp(0.0, beats)
        };
        let pitch = pitch_at;
        let find = |pos: Pos2, notes: &[Note]| {
            if rail > 0.0 && pos.y >= velocity_rect.top() {
                notes
                    .iter()
                    .enumerate()
                    .filter(|(_, n)| {
                        in_scale(n.pitch) && n.beat >= offset && n.beat < offset + beats
                    })
                    .map(|(i, n)| {
                        let dx = (pos.x - beat_x(n.beat - offset)).abs();
                        let dy = (pos.y
                            - (velocity_rect.bottom() - 4.0 - (rail - 8.0) * n.velocity))
                            .abs();
                        (i, dx, dy)
                    })
                    .filter(|(_, dx, _)| *dx < 8.0)
                    .map(|(i, dx, dy)| (i, dx * 3.0 + dy))
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(i, _)| i)
            } else {
                let t = local(pos.x) + offset;
                notes
                    .iter()
                    .rposition(|n| n.pitch == pitch(pos.y) && t >= n.beat && t < n.beat + n.length)
            }
        };
        let mut audition = preview_key.map(|pitch| (pitch, 0.8));
        if preview_key.is_some() {
            self.midi.focused = true;
        }
        let mods = ui.input(|i| i.modifiers);
        let drawing = self.midi.draw;
        let mode_at = |pos: Pos2, hit: Option<usize>| {
            let in_velocity = rail > 0.0 && pos.y >= velocity_rect.top();
            if let Some(index) = hit {
                let n = &source_notes[index];
                let left = beat_x((n.beat - offset).max(0.0));
                let end = beat_x((n.beat + n.length - offset).min(beats));
                if mods.alt || in_velocity {
                    EditMode::Velocity
                } else if end - left > 14.0 && pos.x - left < 5.0 {
                    EditMode::ResizeStart
                } else if end - left > 14.0 && end - pos.x < 5.0 {
                    EditMode::ResizeEnd
                } else {
                    EditMode::Move
                }
            } else if drawing && !in_velocity {
                EditMode::Draw
            } else {
                EditMode::Marquee
            }
        };
        let paint_cursor = |pos, mode, grabbed, copying| {
            use egui::CursorIcon;
            let icon = match mode {
                EditMode::Draw => return pencil_cursor(ui.ctx(), pos),
                EditMode::ResizeStart | EditMode::ResizeEnd => CursorIcon::ResizeHorizontal,
                EditMode::Velocity => CursorIcon::ResizeVertical,
                EditMode::Move if copying => CursorIcon::Copy,
                EditMode::Move if grabbed => CursorIcon::Grabbing,
                EditMode::Move => CursorIcon::Grab,
                EditMode::Marquee => CursorIcon::Default,
            };
            ui.ctx().set_cursor_icon(icon);
        };
        if !interaction.dragged()
            && let Some(pos) = interaction.hover_pos()
        {
            paint_cursor(
                pos,
                mode_at(pos, find(pos, source_notes)),
                false,
                mods.command,
            );
        }
        if let Some(pos) = interaction.interact_pointer_pos() {
            if interaction.drag_started() {
                let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or(pos);
                let hit = find(origin, source_notes);
                let mode = mode_at(origin, hit);
                if let Some(index) = hit
                    && !self.midi.picked.contains(&index)
                {
                    self.midi.pick(index, mods.shift);
                }
                if matches!(mode, EditMode::Marquee) && !mods.shift {
                    self.midi.picked.clear();
                }
                self.midi.edit = Some(NoteDrag {
                    origin,
                    mode,
                    indices: self.midi.picked.clone(),
                    notes: source_notes.clone(),
                    copy: mods.command && matches!(mode, EditMode::Move),
                });
                self.midi.focused = true;
            }
            if interaction.dragged()
                && let Some(drag) = &self.midi.edit
            {
                paint_cursor(pos, drag.mode, true, drag.copy);
                let mut notes = drag.notes.clone();
                let dx = local(pos.x) - local(drag.origin.x);
                let dy = pitch(pos.y) as i16 - pitch(drag.origin.y) as i16;
                let delta = self.midi.snap_value(dx, mods.alt);
                let (move_by, transpose) = if matches!(drag.mode, EditMode::Move) {
                    limit_movement(
                        &drag.notes,
                        &drag.indices,
                        offset,
                        offset + beats,
                        delta,
                        dy,
                    )
                } else {
                    (0.0, 0)
                };
                match drag.mode {
                    EditMode::Marquee => {
                        self.midi.marquee = Some(Rect::from_two_pos(drag.origin, pos))
                    }
                    EditMode::Draw => {
                        notes = self.midi.preview.take().unwrap_or(notes);
                        let beat = offset + self.midi.snap_value(local(pos.x), false);
                        let pitch = pitch(pos.y);
                        if beat < offset + beats
                            && notes.len() < 4096
                            && !notes
                                .iter()
                                .any(|n| n.pitch == pitch && (n.beat - beat).abs() < 0.00001)
                        {
                            notes.push(Note {
                                beat,
                                pitch,
                                length: self.note_length.min(offset + beats - beat),
                                velocity: f32::from(self.note_velocity) / 127.0,
                            });
                        }
                        self.midi.preview = Some(notes);
                    }
                    _ => {
                        for &index in &drag.indices {
                            let Some(mut note) = notes.get(index).cloned() else {
                                continue;
                            };
                            match drag.mode {
                                EditMode::Move => {
                                    note.beat += move_by;
                                    note.pitch = (i16::from(note.pitch) + transpose) as u8;
                                }
                                EditMode::ResizeStart => {
                                    let end = note.beat + note.length;
                                    let earliest = offset.min(note.beat);
                                    note.beat = (note.beat + delta).clamp(
                                        earliest,
                                        (end - crate::project::MIN_BEATS).max(earliest),
                                    );
                                    note.length = end - note.beat;
                                }
                                EditMode::ResizeEnd => {
                                    let max = (offset + beats - note.beat).max(note.length);
                                    note.length =
                                        (note.length + delta).clamp(crate::project::MIN_BEATS, max);
                                }
                                EditMode::Velocity => {
                                    let height =
                                        if drag.origin.y >= velocity_rect.top() && rail > 0.0 {
                                            (rail - 8.0).max(1.0)
                                        } else {
                                            110.0
                                        };
                                    note.velocity = (note.velocity
                                        + (drag.origin.y - pos.y) / height)
                                        .clamp(0.01, 1.0)
                                }
                                _ => {}
                            }
                            if drag.copy {
                                if notes.len() < 4096 {
                                    notes.push(note);
                                }
                            } else {
                                notes[index] = note;
                            }
                        }
                        self.midi.preview = Some(notes);
                    }
                }
            }
            if interaction.drag_stopped()
                && let Some(drag) = self.midi.edit.take()
            {
                if let Some(area) = self.midi.marquee.take() {
                    for (i, n) in source_notes.iter().enumerate() {
                        let Some(y) = pitch_y(i16::from(n.pitch)) else {
                            continue;
                        };
                        let a = pos2(beat_x(n.beat - offset), y);
                        let b = pos2(beat_x(n.beat + n.length - offset), a.y + row);
                        if area.intersects(Rect::from_two_pos(a, b))
                            && !self.midi.picked.contains(&i)
                        {
                            self.midi.picked.push(i);
                        }
                    }
                }
                if let Some(notes) = self.midi.preview.take() {
                    if drag.copy || matches!(drag.mode, EditMode::Draw) {
                        self.midi.picked = (drag.notes.len()..notes.len()).collect();
                    }
                    self.midi_commit(selection, notes);
                }
            } else if interaction.clicked() || interaction.secondary_clicked() {
                self.midi.focused = true;
                self.midi.cursor = self.midi.snap_value(local(pos.x), mods.alt);
                let found = find(pos, source_notes);
                if interaction.secondary_clicked() {
                    if let Some(index) = found {
                        let mut notes = source_notes.clone();
                        notes.remove(index);
                        self.midi.picked.clear();
                        self.midi_commit(selection, notes);
                    }
                } else if let Some(index) = found {
                    self.midi.pick(index, mods.shift);
                    if pos.y < grid.bottom() {
                        let note = &source_notes[index];
                        audition = Some((note.pitch, note.velocity));
                    }
                } else if (self.midi.draw || interaction.double_clicked())
                    && source_notes.len() < 4096
                    && self.midi.cursor < beats
                    && (rail == 0.0 || pos.y < velocity_rect.top())
                {
                    let mut notes = source_notes.clone();
                    self.midi.picked = vec![notes.len()];
                    notes.push(Note {
                        beat: offset + self.midi.cursor,
                        length: self.note_length.min(beats - self.midi.cursor),
                        pitch: pitch(pos.y),
                        velocity: f32::from(self.note_velocity) / 127.0,
                    });
                    audition = Some((pitch(pos.y), f32::from(self.note_velocity) / 127.0));
                    self.midi_commit(selection, notes);
                } else if !mods.shift {
                    self.midi.picked.clear();
                }
            }
        }
        if let Some((pitch, velocity)) = audition {
            self.midi_audition(selection.track(), pitch, velocity);
        }
        if rail > 0.0 {
            resize_vertical_section(
                ui,
                velocity_height_id,
                Rect::from_min_max(
                    pos2(r.left(), velocity_rect.top() - 3.0),
                    pos2(r.right(), velocity_rect.top() + 3.0),
                ),
                rail,
                velocity_limits,
                "Drag to resize the velocity lane. Double-click to reset.",
            );
        }
        round_content(&p, r, CONTENT_RADIUS, control_skin::palette(ui.ctx()).panel);
    }
}

#[cfg(test)]
mod workspace_tests {
    use super::*;
    use crate::project::Project;
    use egui::{Event, Modifiers, PointerButton, RawInput};

    #[test]
    fn clicking_the_mixer_name_field_renames_the_track_and_supports_undo() {
        let ctx = Context::default();
        let mut app = Workstation::with_project(Project::demo(), None, String::new());
        let before = app.project.tracks[0].name.clone();
        let run = |app: &mut Workstation, events| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(180.0, 280.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(Frame::NONE)
                        .show(ctx, |ui| {
                            app.session_mixer_card(ui, 0, ui.max_rect());
                        });
                },
            );
        };
        let at = pos2(22.0, 16.0);
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        run(&mut app, vec![]);
        run(&mut app, vec![Event::PointerMoved(at), button(true)]);
        run(&mut app, vec![button(false)]);
        run(
            &mut app,
            vec![
                Event::Key {
                    key: egui::Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::COMMAND,
                },
                Event::Text("Room microphones".into()),
            ],
        );
        assert_eq!(app.project.tracks[0].name, "Room microphones");
        app.undo(false);
        assert_eq!(app.project.tracks[0].name, before);
    }

    #[test]
    fn vertical_divider_keeps_the_released_height() {
        let ctx = Context::default();
        let id = egui::Id::new("resizable-test-section");
        let run = |events| {
            ctx.run(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let height = ctx.data(|data| data.get_temp::<f32>(id)).unwrap_or(60.0);
                        let grip =
                            Rect::from_center_size(pos2(120.0, 200.0 - height), vec2(150.0, 8.0));
                        resize_vertical_section(ui, id, grip, height, 26.0..=140.0, "Resize");
                    });
                },
            )
        };
        let from = pos2(120.0, 140.0);
        let to = pos2(120.0, 110.0);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let _ = run(vec![]);
        let _ = run(vec![Event::PointerMoved(from), button(from, true)]);
        let _ = run(vec![Event::PointerMoved(to)]);
        let _ = run(vec![button(to, false)]);
        let _ = run(vec![]);
        assert_eq!(ctx.data(|data| data.get_temp::<f32>(id)), Some(90.0));
    }

    #[test]
    fn device_cards_fill_a_resized_dock_and_can_reorder_by_title() {
        let ctx = Context::default();
        let mut app = Workstation::with_project(Project::demo(), None, String::new());
        app.select_master();
        for index in [0, 1, 3] {
            app.project
                .effects
                .push(crate::core_library::DEVICES[index].make(MASTER_CHANNEL));
        }
        let run = |app: &mut Workstation, events| {
            ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 268.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(Frame::NONE)
                        .show(ctx, |ui| {
                            app.dock_contents(ui, DetailPane::Devices);
                        });
                },
            )
        };
        let frame = run(&mut app, vec![]);
        let mut cards = frame
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Rect(card)
                    if card.rect.width() == rack::Width::Standard.points()
                        && card.rect.height() > 100.0 =>
                {
                    Some(card.rect)
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        cards.dedup();
        assert_eq!(cards.len(), 4);
        assert!(
            cards
                .iter()
                .all(|card| card.top() == 7.0 && card.bottom() == 261.0)
        );

        let from = cards[0].center_top() + vec2(0.0, rack::HEADER * 0.5);
        let to = cards[2].right_top() + vec2(-12.0, 61.0);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let hovered = run(&mut app, vec![Event::PointerMoved(from)]);
        assert_eq!(hovered.platform_output.cursor_icon, egui::CursorIcon::Grab);
        let _ = run(&mut app, vec![button(from, true)]);
        let _ = run(&mut app, vec![Event::PointerMoved(to)]);
        assert_eq!(
            egui::DragAndDrop::payload::<DeviceDrag>(&ctx).map(|drag| drag.0),
            Some(0)
        );
        let _ = run(&mut app, vec![button(to, false)]);
        assert_eq!(app.effect_mutation, Some((1, 0, 2)));
    }

    #[test]
    fn clip_inspector_retains_its_width_after_a_drag() {
        let ctx = Context::default();
        let mut app = Workstation::with_project(Project::demo(), None, String::new());
        app.select(Selection::Region(0, 0));
        let run = |app: &mut Workstation, events| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1090.0, 252.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(Frame::NONE)
                        .show(ctx, |ui| {
                            app.detail(ui);
                        });
                },
            );
        };
        let start = pos2(INSPECTOR + 3.0, 96.0);
        let end = start + vec2(77.0, 0.0);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        run(&mut app, vec![Event::PointerMoved(start)]);
        run(&mut app, vec![button(start, true)]);
        run(&mut app, vec![Event::PointerMoved(end)]);
        run(&mut app, vec![button(end, false)]);
        run(&mut app, vec![]);
        assert!((app.clip_inspector_width.unwrap() - (INSPECTOR + 77.0)).abs() < 1.0);
    }

    #[test]
    fn device_pad_moves_both_mapped_parameters_and_undoes_together() {
        let ctx = Context::default();
        let mut app = Workstation::with_project(Project::demo(), None, String::new());
        let mut effect = crate::core_library::DEVICES[0].make(0);
        effect.xy = [Some(0), Some(1)];
        app.project.effects.push(effect);
        let point = pos2(217.0, 18.0);
        let run = |app: &mut Workstation, events| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(248.0, 180.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(Frame::NONE)
                        .show(ctx, |ui| {
                            app.effect_xy_pad(ui, 0, BLUE);
                        });
                },
            );
        };
        run(&mut app, vec![Event::PointerMoved(point)]);
        for pressed in [true, false] {
            run(
                &mut app,
                vec![Event::PointerButton {
                    pos: point,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                }],
            );
        }
        assert!(app.project.effects[0].controls[0].value > 0.8);
        assert!(app.project.effects[0].controls[1].value > 0.8);
        app.undo(false);
        assert_eq!(app.project.effects[0].controls[0].value, 0.5);
        assert_eq!(app.project.effects[0].controls[1].value, 0.5);
    }

    fn dock_frame(ctx: &Context, app: &mut Workstation, width: f32, events: Vec<Event>) -> f32 {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(width, 790.0));
        let mut split = 0.0;
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            },
            |ctx| {
                app.library_dock(ctx);
                split = ctx.available_rect().left() - f32::from(PANE_GAP);
            },
        );
        split
    }

    #[test]
    fn clip_and_device_views_restore_their_own_heights_after_collapse() {
        let ctx = Context::default();
        let mut app = Workstation::with_project(Project::demo(), None, String::new());
        let measure = |app: &mut Workstation| {
            let mut bottom = 0.0;
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1390.0, 890.0))),
                    ..Default::default()
                },
                |ctx| {
                    app.detail_docks(ctx);
                    bottom = ctx.available_rect().bottom();
                },
            );
            890.0 - bottom
        };
        let clip_height = measure(&mut app);
        app.show_detail(DetailPane::Devices, false);
        assert!(!app.editor && app.devices);
        let devices_height = measure(&mut app);
        assert!(
            (209.0..=230.0).contains(&devices_height),
            "{devices_height}"
        );
        assert!(clip_height > devices_height);
        app.toggle_detail_workspace();
        assert_eq!(measure(&mut app), 0.0);
        app.toggle_detail_workspace();
        assert!(app.devices && !app.editor);
        assert!((measure(&mut app) - devices_height).abs() <= 2.0);
        app.cycle_detail();
        assert!(app.editor && !app.devices);
        assert!((measure(&mut app) - clip_height).abs() <= 2.0);
    }

    #[test]
    fn detail_gutter_resizes_without_a_separator() {
        let ctx = Context::default();
        let mut app = Workstation::with_project(Project::demo(), None, String::new());
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1390.0, 890.0));
        let boundary = std::cell::Cell::new(0.0);
        let run = |app: &mut Workstation, events| {
            ctx.run(
                RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    app.detail_docks(ctx);
                    boundary.set(ctx.available_rect().bottom());
                },
            )
        };
        let _ = run(&mut app, vec![]);
        let top = boundary.get();
        let from = pos2(500.0, top + 3.0);
        let to = from - vec2(0.0, 34.0);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let hovered = run(&mut app, vec![Event::PointerMoved(from)]);
        assert_eq!(
            hovered.platform_output.cursor_icon,
            egui::CursorIcon::ResizeVertical
        );
        let _ = run(&mut app, vec![button(from, true)]);
        let dragged = run(&mut app, vec![Event::PointerMoved(to)]);
        assert_eq!(
            dragged.platform_output.cursor_icon,
            egui::CursorIcon::ResizeVertical
        );
        for output in [hovered, dragged] {
            assert!(!output.shapes.iter().any(|shape| {
                matches!(&shape.shape, egui::Shape::LineSegment { points, stroke }
                    if stroke.width > 0.0 && points[0].y == points[1].y
                        && (top..top + f32::from(PANE_GAP)).contains(&points[0].y)
                        && (points[1].x - points[0].x).abs() > 1300.0)
            }));
        }
        let _ = run(&mut app, vec![button(to, false)]);
        let _ = run(&mut app, vec![]);
        assert!((boundary.get() - (top - 34.0)).abs() < 1.5);
    }

    #[test]
    fn library_resize_keeps_the_released_width_and_preserves_it_on_temporary_clamp() {
        let ctx = Context::default();
        let mut app = Workstation::with_project(Project::demo(), None, String::new());
        let edge = dock_frame(&ctx, &mut app, 1400.0, vec![]);
        assert!((edge - 332.0).abs() <= 1.0);
        let from = pos2(edge + 2.0, 174.0);
        let to = pos2(409.0, 174.0);
        dock_frame(
            &ctx,
            &mut app,
            1400.0,
            vec![
                Event::PointerMoved(from),
                Event::PointerButton {
                    pos: from,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        dock_frame(&ctx, &mut app, 1400.0, vec![Event::PointerMoved(to)]);
        dock_frame(
            &ctx,
            &mut app,
            1400.0,
            vec![Event::PointerButton {
                pos: to,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
        );
        let released = dock_frame(&ctx, &mut app, 1400.0, vec![]);
        assert!((released - 407.0).abs() <= 2.0, "{released}");
        let compact = dock_frame(&ctx, &mut app, 940.0, vec![]);
        assert!(compact < released);
        assert!((dock_frame(&ctx, &mut app, 1400.0, vec![]) - released).abs() < 1.0);
    }
}
