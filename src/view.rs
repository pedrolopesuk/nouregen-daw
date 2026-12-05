mod arrangement;
mod assistant;
mod browser;
mod clip;
mod control_skin;
mod device_visuals;
mod eq;
mod matrix;
pub(crate) use eq::chart_focused as eq_chart_focused;
mod hardware;
mod icons;
mod info;
use info::InfoTip;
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
use egui::emath::GuiRounding;

const SHELL: Color32 = Color32::from_gray(48);
const PANEL: Color32 = Color32::from_gray(41);
const UTILITY_BASE_HEIGHT: f32 = 120.0;
const MONITOR_ROW_GAP: f32 = 4.0;
const SESSION_MIX_RESIZE_HEIGHT: f32 = 7.0;
const CANVAS: Color32 = Color32::from_gray(33);
const LINE: Color32 = Color32::from_rgb(61, 65, 68);
const MUTED: Color32 = Color32::from_rgb(163, 171, 175);
const TEXT: Color32 = Color32::from_rgb(232, 235, 236);
const BLUE: Color32 = Color32::from_rgb(139, 199, 232);
const MINT: Color32 = Color32::from_rgb(119, 211, 162);
const HEAD: f32 = 232.0;
const ARRANGEMENT_TITLE_HEIGHT: f32 = 19.0;
const TRACK_TITLE_HEIGHT: f32 = 28.0;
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
        .info_tip(label);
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
    let content = RichText::new(label).size(11.7).color(palette.ink(TEXT));
    let (fill, border) = if active {
        (palette.selected(), palette.focus_border())
    } else {
        (palette.shell, palette.control_border())
    };
    ui.add(centered_button(
        egui::Button::new(content)
            .fill(fill)
            .stroke(Stroke::new(1.0_f32, border)),
    ))
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

const STOCK_PAGE_SIZE: usize = 4;

fn stock_columns(device: crate::core_library::Device, count: usize) -> usize {
    if crate::matrix::kind(device.id).is_some() {
        8
    } else if device.id == crate::core_library::eq12::KEY {
        7
    } else if count > 6 {
        STOCK_PAGE_SIZE + 1
    } else {
        count
    }
}

fn stock_selector(
    ui: &mut Ui,
    label: &str,
    selected: &mut usize,
    enabled: bool,
    options: Vec<String>,
) -> Rect {
    let (cell, response) = ui.allocate_exact_size(
        vec2(rack::CONTROL_WIDTH, rack::CONTROL_STRIP_HEIGHT),
        Sense::hover(),
    );
    control_skin::centered_label(
        ui.painter(),
        cell.with_max_y(cell.top() + 20.0),
        label,
        10.5,
        MUTED,
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(response.id)
            .max_rect(cell.with_min_y(cell.top() + 31.0))
            .layout(Layout::top_down(Align::Center)),
    );
    child.set_clip_rect(child.clip_rect().intersect(cell));
    let spacing = child.spacing_mut();
    spacing.button_padding.x = 4.0;
    spacing.icon_width = 9.0;
    spacing.icon_spacing = 3.0;
    *selected = (*selected).min(options.len() - 1);
    child.add_enabled_ui(enabled, |ui| {
        egui::ComboBox::from_id_salt("stock-choice")
            .selected_text(RichText::new(&options[*selected]).size(10.5))
            .width(cell.width() - 4.0)
            .show_ui(ui, |ui| {
                for (i, option) in options.iter().enumerate() {
                    if ui.selectable_value(selected, i, option).clicked() {
                        ui.close();
                    }
                }
            })
            .response
            .disabled_info_tip("Controlled by device automation");
    });
    cell
}

fn instrument_menu(ui: &mut Ui) -> Option<Option<Instrument>> {
    let mut result = None;
    for instrument in Instrument::ALL {
        if text_button(ui, format!("{instrument:?} · MIDI")).clicked() {
            result = Some(Some(instrument));
            ui.close();
        }
    }
    ui.separator();
    if text_button(ui, "Audio track").clicked() {
        result = Some(None);
        ui.close();
    }
    result
}

impl Workstation {
    pub fn draw(&mut self, ctx: &Context) {
        info::begin(ctx);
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
        let full_height_library = self.full_height_library && !info::is_open(ctx);
        if full_height_library && library_fits {
            self.library_dock(ctx);
        }
        self.assistant_dock(ctx);
        self.detail_docks(ctx);
        if !full_height_library && library_fits {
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
        info::draw(ctx);
        self.preferences_window(ctx);
        self.audio_export_dialog(ctx);
        self.bounce_window(ctx);
        self.render_progress(ctx);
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
                        if text_button(ui, "Insert").clicked()
                            || ui.input(|i| i.key_pressed(egui::Key::Enter))
                        {
                            self.arrange_ripple(Ripple::Insert, Some(beats));
                            close = true;
                        }
                        if text_button(ui, "Cancel").clicked()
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
                let content = if !(self.editor || self.devices) {
                    info::reserve_library(ui).unwrap_or(content)
                } else {
                    content
                };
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
                    .info_tip("Drag to resize Library. Double-click to reset width.");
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
        let clip_ceiling = (window - 230.0).max(160.0);
        if self.editor && self.devices {
            let device_height = self.detail_dock(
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
                150.0..=(clip_ceiling - device_height).max(150.0),
            );
        } else if self.editor || self.devices {
            let max = ((window - 650.0) * 0.76 + 221.0).clamp(211.0, 380.0);
            if self.editor {
                self.detail_dock(
                    ctx,
                    "detail-clip",
                    DetailPane::Clip,
                    258.0,
                    160.0..=clip_ceiling,
                );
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
    ) -> f32 {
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
                if let Some(rect) = info::reserve(ui) {
                    let mut contents = ui.new_child(
                        egui::UiBuilder::new()
                            .id_salt("dock-beside-info")
                            .max_rect(rect),
                    );
                    contents.set_clip_rect(rect);
                    self.dock_contents(&mut contents, pane);
                } else {
                    self.dock_contents(ui, pane);
                }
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
        height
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
            if text_button(ui, if visible { "Hide panel" } else { "Show panel" }).clicked() {
                self.toggle_detail(pane);
                ui.close();
            }
            if text_button(ui, "Show both panels").clicked() {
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
            if text_button(ui, "Open Master devices").clicked() {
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
            .filter_map(|(i, x)| {
                (x.target == target && !crate::channel_strip::is_utility(x)).then_some(i)
            })
            .collect();
        let (midi_devices, audio_devices): (Vec<_>, Vec<_>) =
            indices.iter().copied().partition(|&index| {
                crate::core_library::identify(&self.project.effects[index])
                    .is_some_and(|device| device.midi)
            });
        let (matrix_devices, audio_devices): (Vec<_>, Vec<_>) =
            audio_devices.into_iter().partition(|&index| {
                crate::core_library::identify(&self.project.effects[index])
                    .is_some_and(|device| crate::matrix::kind(device.id).is_some())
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
                    for (order, &index) in matrix_devices.iter().enumerate() {
                        self.effect_device(ui, index, order, &matrix_devices, expanded);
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
                            .info_tip("Browse devices or drop one here")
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
            if text_button(ui, label).clicked() {
                self.browser = true;
                self.library.navigate(scope);
                ui.close();
            }
        }
        ui.menu_button("Load VST3", |ui| {
            for (label, bundle) in [("Plug-in file…", false), ("Bundle folder…", true)] {
                if text_button(ui, label).clicked() {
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
                && text_button(ui, "Selected track devices").clicked()
            {
                self.device_master = false;
                ui.close();
            }
        } else if text_button(ui, "Master devices").clicked() {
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
                    let height = (ui.available_height() - 6.0).max(rack::DISPLAY_MIN_HEIGHT);
                    let levels = self
                        .engine
                        .as_ref()
                        .map_or([0.0; 2], |engine| engine.meter.track_stereo(track_index));
                    device_visuals::instrument(ui, current, levels, height);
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
                    .info_tip("Refresh input devices")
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
                .info_tip("Record arm · Shift+F9")
                .clicked()
            {
                self.arm_input(track);
            }
            if ui
                .add_enabled(
                    !recording,
                    centered_button(
                        egui::Button::new(if active { "Monitor on" } else { "Monitor off" })
                            .selected(active),
                    ),
                )
                .info_tip("Pass this input to the stereo output")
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
        let device = crate::core_library::identify(effect);
        let matrix = device.is_some_and(|device| crate::matrix::kind(device.id).is_some());
        let name = if matrix {
            format!("{}  ·  BETA", effect.name)
        } else {
            effect.name.clone()
        };
        let count = effect.controls.len();
        let width = device.map_or(rack::Width::Standard, |device| {
            rack::Width::Controls(stock_columns(device, count))
        });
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
                    .info_tip(hint)
                    .clicked()
                {
                    mutation = Some((0, index, index));
                }
                ui.add_space(34.0);
                let (title_rect, title) = ui.allocate_exact_size(
                    vec2(
                        width.points() - if matrix { 169.0 } else { 138.0 },
                        CONTROL_HEIGHT,
                    ),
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
                    .info_tip(format!("{name} · Drag to reorder"));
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
                if matrix && let Some(device) = device {
                    let info = icons::button(ui, icons::Icon::Info, false, true, device.purpose());
                    egui::Popup::menu(&info).show(|ui| {
                        ui.set_max_width(320.0);
                        ui.label(device.purpose());
                        ui.label("Matrix stages run after track faders and before Master inserts.");
                    });
                }
                let menu = icons::button(ui, icons::Icon::More, false, true, "Device options");
                egui::Popup::menu(&menu).show(|ui| {
                    ui.menu_button("Parameters", |ui| {
                        ui.set_min_width(285.0);
                        self.effect_parameter_list(ui, index);
                    });
                    if order > 0 && text_button(ui, "Move earlier").clicked() {
                        mutation = Some((1, index, chain[order - 1]));
                        ui.close();
                    }
                    if order + 1 < chain.len() && text_button(ui, "Move later").clicked() {
                        mutation = Some((1, index, chain[order + 1]));
                        ui.close();
                    }
                    if text_button(ui, "Remove device").clicked() {
                        mutation = Some((2, index, index));
                        ui.close();
                    }
                });
            });
            if expanded && let Some(device) = device {
                self.stock_panel(ui, index, device, accent);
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

    fn stock_panel(
        &mut self,
        ui: &mut Ui,
        index: usize,
        device: crate::core_library::Device,
        accent: Color32,
    ) {
        if crate::matrix::kind(device.id).is_some() {
            self.matrix_panel(ui, index, device);
            return;
        }
        if device.id == crate::core_library::eq12::KEY {
            self.eq_workbench(ui, index, device, false);
            return;
        }
        let height = (ui.available_height() - rack::CONTROL_STRIP_HEIGHT - 8.0)
            .max(rack::DISPLAY_MIN_HEIGHT);
        let count = self.project.effects[index].controls.len();
        let columns = stock_columns(device, count);
        let pages = if count > 6 {
            count.div_ceil(STOCK_PAGE_SIZE)
        } else {
            1
        };
        let page_id = ui.id().with(("stock-page", device.id, index));
        let mut page = ui
            .ctx()
            .data(|data| data.get_temp::<usize>(page_id))
            .unwrap_or(0)
            .min(pages - 1);
        let meter = self
            .engine
            .as_ref()
            .and_then(|engine| engine.device_meters.get(index)?.clone())
            .filter(|_| self.project.effects[index].enabled);
        let levels = meter
            .as_ref()
            .map_or([0.0, 1.0, 0.0], |meter| meter.levels());
        let rate = self.engine.as_ref().map_or(48_000, |engine| engine.rate);
        let beat = self.playing().then(|| self.beat());
        let rect = Rect::from_min_size(
            ui.next_widget_position(),
            vec2(ui.available_width(), height),
        );
        let bands = if ui.is_rect_visible(rect) {
            meter.as_ref().and_then(|meter| meter.bands(rate))
        } else {
            None
        };
        let values = device.values::<8>(&self.project.effects[index], beat);
        if matches!(device.id, "peak-limiter" | "compressor") {
            let threshold = values[usize::from(device.id == "peak-limiter")];
            self.dynamics_panel(ui, index, threshold, levels, height);
        } else {
            device_visuals::effect(ui, device, values, levels, bands, rate as f32, height);
        }
        let inset = ((ui.available_width() - rack::control_strip_width(columns)) * 0.5).max(0.0);
        let controls_row = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = rack::CONTROL_SPACING;
            ui.add_space(inset);
            let mut previous = None;
            if pages > 1 {
                previous = Some(stock_selector(
                    ui,
                    "Controls",
                    &mut page,
                    true,
                    (0..pages)
                        .map(|i| {
                            if let Some(label) = match device.id {
                                "spectral-soother" => ["Dynamics", "Range & mix"].get(i),
                                "resonance-reducer" => ["Bands", "Dynamics"].get(i),
                                "multiband-compressor" => ["Thresholds", "Split & time"].get(i),
                                _ => None,
                            } {
                                (*label).to_owned()
                            } else {
                                format!("{} / {pages}", i + 1)
                            }
                        })
                        .collect(),
                ));
            }
            let start = page * STOCK_PAGE_SIZE;
            let end = if pages > 1 {
                (start + STOCK_PAGE_SIZE).min(count)
            } else {
                count
            };
            for parameter in start..end {
                let spec = &self.project.effects[index].controls[parameter];
                let options = device.options(spec.id);
                let cell = if options.is_empty() {
                    self.stock_knob(ui, index, parameter, device, accent)
                } else {
                    let id = spec.id;
                    let label = spec.name.clone();
                    let mut choice = device
                        .value_at(&self.project.effects[index], id as usize, beat)
                        .round() as usize;
                    let current = choice;
                    let automation = self.project.effects[index]
                        .automation
                        .iter()
                        .any(|lane| lane.id == id);
                    let cell = stock_selector(
                        ui,
                        &label,
                        &mut choice,
                        !automation,
                        options.iter().map(ToString::to_string).collect(),
                    );
                    if choice != current {
                        self.edit();
                        self.project.effects[index].controls[parameter].value =
                            choice as f64 / (options.len() - 1) as f64;
                    }
                    cell
                };
                if let Some(left) = previous {
                    rack::control_divider(ui.painter(), left, cell);
                }
                previous = Some(cell);
            }
        });
        rack::display_divider(ui.painter(), rect, controls_row.response.rect);
        ui.ctx().data_mut(|data| data.insert_temp(page_id, page));
    }

    fn dynamics_panel(
        &self,
        ui: &mut Ui,
        index: usize,
        threshold: f32,
        levels: [f32; 3],
        height: f32,
    ) {
        use std::collections::VecDeque;

        // History and reduction scale adapted from Xirius (MIT).
        // Copyright (c) 2026 The Xirius Authors. See licenses/Xirius-MIT.txt.
        let palette = control_skin::palette(ui.ctx());
        let (panel, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let graph = Rect::from_min_max(panel.min, panel.right_bottom() - vec2(76.0, 0.0));
        control_skin::well(ui.painter(), graph, CONTENT_RADIUS);
        let name = if self.project.effects[index].uid == "tandem:peak-limiter" {
            "Ceiling"
        } else {
            "Threshold"
        };
        let label = format!("{name}  {threshold:.1} dBFS");
        text(
            ui.painter(),
            graph.left_top() + vec2(6.0, 4.0),
            Align2::LEFT_TOP,
            "Signal history",
            10.0,
            TEXT,
        );
        text(
            ui.painter(),
            graph.right_top() + vec2(-6.0, 4.0),
            Align2::RIGHT_TOP,
            label,
            9.0,
            AMBER,
        );
        let axes = Rect::from_min_max(
            graph.left_top() + vec2(5.0, 18.0),
            graph.right_bottom() - vec2(5.0, 4.0),
        );
        let db = |sample: f32| 20.0 * sample.max(0.0001).log10();
        let level_y =
            |db: f32| axes.bottom() - ((db + 60.0) / 66.0).clamp(0.0, 1.0) * axes.height();
        let reduction_y =
            |sample| axes.top() + (-db(sample) / 18.0).clamp(0.0, 1.0) * axes.height();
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
            for (channel, ink) in [BLUE, AMBER, MINT].into_iter().enumerate() {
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
        device_visuals::meters(
            ui.painter(),
            panel.with_min_x(graph.right() + 6.0),
            &[
                ("In", levels[0], BLUE, false),
                ("GR", levels[1], AMBER, true),
                ("Out", levels[2], MINT, false),
            ],
        );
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
            .info_tip(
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
                    .info_tip(format!("Assign the {label} axis · {name}"));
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
    ) -> Rect {
        let control = &self.project.effects[index].controls[parameter];
        let (r, response) = ui.allocate_exact_size(
            vec2(rack::CONTROL_WIDTH, rack::CONTROL_STRIP_HEIGHT),
            Sense::click_and_drag(),
        );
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
            r.center_top() + vec2(0.0, 43.0),
            shown as f32,
            1.05,
            accent,
            response.hovered() || response.dragged() || response.has_focus(),
        );
        control_skin::centered_label(
            &painter,
            Rect::from_min_size(r.min, vec2(r.width(), 20.0)),
            &label,
            10.5,
            MUTED,
        );
        control_skin::centered_label(
            &painter,
            Rect::from_min_size(r.left_bottom() - vec2(0.0, 22.0), vec2(r.width(), 22.0)),
            &display,
            11.5,
            TEXT,
        );
        response
            .control_info(
                &label,
                "Drag to adjust. Shift-drag for fine control. Double-click to reset.",
            )
            .value_tip(&display);
        if value != previous {
            self.gesture();
            self.project.effects[index].controls[parameter].value = value;
        }
        r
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
        let stock = crate::core_library::identify(effect);
        let matrix = stock.is_some_and(|device| crate::matrix::kind(device.id).is_some());
        let title = if matrix {
            format!("{}  ·  BETA", effect.name)
        } else {
            effect.name.clone()
        };
        let count = effect.controls.len();
        let eq = stock.is_some_and(|device| device.id == crate::core_library::eq12::KEY);
        let columns = stock.map_or(count, |device| stock_columns(device, count));
        let panel_width = (rack::control_strip_width(columns) + 26.0).max(345.0);
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("tandem-device-controls"),
            egui::ViewportBuilder::default()
                .with_title(&title)
                .with_inner_size([panel_width, if eq || matrix { 570.0 } else { 320.0 }])
                .with_min_inner_size([panel_width, if eq || matrix { 365.0 } else { 222.0 }]),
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
                        .info_tip(&title);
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
                        if matrix {
                            ui.horizontal(|ui| {
                                caption(ui, device.family);
                                let _ = icons::button(
                                    ui,
                                    icons::Icon::Info,
                                    false,
                                    true,
                                    device.purpose(),
                                );
                            });
                        } else {
                            caption(ui, device.family);
                        }
                        if device.id == crate::core_library::eq12::KEY {
                            this.eq_workbench(ui, index, device, true);
                        } else {
                            this.stock_panel(
                                ui,
                                index,
                                device,
                                if device.midi { MINT } else { AMBER },
                            );
                        }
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
        let automation = effect.automation.iter().find(|lane| lane.id == id);
        let mut value = automation
            .and_then(|lane| crate::project::envelope(&lane.points, self.beat()))
            .map_or(control.value, f64::from);
        let before = value;
        let steps = control.steps;
        let initial = control.initial;
        let mut clear_automation = false;
        ui.horizontal(|ui| {
            ui.add_sized(
                vec2(81.0, 18.0),
                egui::Label::new(RichText::new(&label).size(10.5)).truncate(),
            )
            .info_tip(&label);
            if automation.is_some() {
                let display = stock.map_or_else(
                    || format!("{:.0}%", value * 100.0),
                    |device| device.format(id, value),
                );
                let response = ui
                    .add(egui::Label::new(format!("{display} · Automated")).sense(Sense::click()))
                    .control_info(
                        &label,
                        "This parameter follows device automation. Right-click to clear it.",
                    )
                    .value_tip(display);
                response.context_menu(|ui| {
                    if text_button(ui, "Clear automation").clicked() {
                        clear_automation = true;
                        ui.close();
                    }
                });
                return;
            }
            let response = parameter_fader(ui, &mut value, initial, steps, 83.0, &label);
            let display = stock.map_or_else(
                || format!("{:.0}%", value * 100.0),
                |device| device.format(id, value),
            );
            response
                .control_info(
                    &label,
                    "Shift-drag for fine control. Double-click to reset.",
                )
                .value_tip(&display);
            ui.label(
                RichText::new(display)
                    .size(10.0)
                    .color(control_skin::palette(ui.ctx()).ink(MUTED)),
            );
        });
        if clear_automation {
            self.edit();
            let effect = &mut self.project.effects[index];
            effect.automation.retain(|lane| lane.id != id);
            effect.controls[parameter].value = value;
        } else if value != before {
            self.gesture();
            self.project.effects[index].controls[parameter].value = value;
        }
    }

    fn device_output(&mut self, ui: &mut Ui, target: usize, expanded: bool, color: Color32) {
        if target == MASTER_CHANNEL {
            rack::card(ui, "master-output", rack::Width::MasterMeter, |ui, card| {
                rack::title(ui, card, "Master output · Loudness")
                    .info_tip("Post-fader stereo · EBU R128");
                let mut gain = self.project.master;
                let strip = Rect::from_min_size(card.min + vec2(12.0, 35.0), vec2(120.0, 26.0));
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
                    pos2(card.left() + 187.0, strip.center().y),
                    Align2::RIGHT_CENTER,
                    gain_label(gain),
                    11.5,
                    TEXT,
                );
                let meter = Rect::from_min_size(
                    card.min + vec2(12.0, 66.0),
                    vec2(172.0, if expanded { 14.0 } else { 8.0 }),
                );
                self.output_meter(ui, meter, false);
                let state = self
                    .engine
                    .as_ref()
                    .map(|engine| &engine.meter.master_meter);
                if let Some(state) = state {
                    state.set_target(self.assistant.master_target.lufs() as f32);
                }
                let readings = state.map(|state| state.readings()).unwrap_or_default();
                let formatted = |value: Option<f64>, unit: &str| match value {
                    Some(value) if value == f64::NEG_INFINITY => format!("−∞{unit}"),
                    Some(value) => format!("{value:.1}{unit}"),
                    None => "—".to_owned(),
                };
                let target = self.assistant.master_target.lufs();
                let peak_color = if readings.true_peak.is_some_and(|peak| peak > -1.0) {
                    CORAL
                } else {
                    TEXT
                };
                let limiter_reduction = self.engine.as_ref().and_then(|engine| {
                    self.project
                        .effects
                        .iter()
                        .zip(&engine.device_meters)
                        .filter_map(|(effect, meter)| {
                            if effect.target != MASTER_CHANNEL
                                || !effect.enabled
                                || effect.uid != "tandem:peak-limiter"
                            {
                                return None;
                            }
                            Some(f64::from(meter.as_ref()?.levels()[1]).max(1.0e-9).log10() * -20.0)
                        })
                        .reduce(f64::max)
                });
                let short_color = match readings.short_term {
                    Some(lufs) if lufs > target + 2.0 => CORAL,
                    Some(lufs) if lufs < target - 2.0 => BLUE,
                    _ => TEXT,
                };
                let trim = readings.integrated.map(|value| target - value);
                let seconds = readings.seconds.floor() as u64;
                let items = [
                    ("Momentary", formatted(readings.momentary, " LUFS"), TEXT),
                    (
                        "Short term",
                        formatted(readings.short_term, " LUFS"),
                        short_color,
                    ),
                    ("Integrated", formatted(readings.integrated, " LUFS"), TEXT),
                    (
                        "True peak max",
                        formatted(readings.true_peak, " dBTP"),
                        peak_color,
                    ),
                    (
                        "Max momentary",
                        formatted(readings.maximum_momentary, " LUFS"),
                        TEXT,
                    ),
                    ("Loudness range", formatted(readings.range, " LU"), TEXT),
                    ("Target trim", formatted(trim, " dB"), TEXT),
                    (
                        "Measured",
                        format!(
                            "{:02}:{:02}:{:02}",
                            seconds / 3600,
                            seconds / 60 % 60,
                            seconds % 60
                        ),
                        TEXT,
                    ),
                    (
                        "Overs / unders",
                        format!("{} / {}", readings.overs, readings.unders),
                        TEXT,
                    ),
                    (
                        "Phase correlation",
                        readings
                            .correlation
                            .map_or_else(|| "—".into(), |value| format!("{value:+.2}")),
                        TEXT,
                    ),
                    (
                        "Mono fold-down",
                        formatted(readings.mono_change, " dB"),
                        TEXT,
                    ),
                    ("Balance R−L", formatted(readings.balance, " dB"), TEXT),
                    (
                        "Clipped samples",
                        readings.clipped.to_string(),
                        if readings.clipped > 0 { CORAL } else { TEXT },
                    ),
                    (
                        "Limiter reduction",
                        formatted(limiter_reduction, " dB"),
                        TEXT,
                    ),
                    (
                        "True peak L",
                        formatted(readings.true_peak_channels[0], " dBTP"),
                        TEXT,
                    ),
                    (
                        "True peak R",
                        formatted(readings.true_peak_channels[1], " dBTP"),
                        TEXT,
                    ),
                ];
                let shown = if expanded { items.len() } else { 4 };
                for (index, (label, value, color)) in items.into_iter().take(shown).enumerate() {
                    let x = card.left() + 210.0 + (index % 4) as f32 * 109.0;
                    let y = card.top() + 33.0 + (index / 4) as f32 * 35.0;
                    text(
                        ui.painter(),
                        pos2(x, y),
                        Align2::LEFT_TOP,
                        label,
                        10.0,
                        MUTED,
                    );
                    text(
                        ui.painter(),
                        pos2(x, y + 13.0),
                        Align2::LEFT_TOP,
                        value,
                        13.0,
                        color,
                    );
                }
                if expanded {
                    text(
                        ui.painter(),
                        card.min + vec2(12.0, 91.0),
                        Align2::LEFT_TOP,
                        format!("EBU R128 · Target {target:.0} LUFS"),
                        10.5,
                        MUTED,
                    );
                    text(
                        ui.painter(),
                        card.min + vec2(12.0, 108.0),
                        Align2::LEFT_TOP,
                        if readings.incomplete {
                            "Meter buffer overrun · reset and replay"
                        } else {
                            "Short-term limits ±2 LU"
                        },
                        10.0,
                        if readings.incomplete { CORAL } else { MUTED },
                    );
                    let reset = Rect::from_min_size(card.min + vec2(12.0, 130.0), vec2(80.0, 24.0));
                    if ui
                        .put(reset, centered_button(egui::Button::new("Reset meter")))
                        .clicked()
                        && let Some(state) = state
                    {
                        state.reset();
                    }
                }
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
                gain_label(gain),
                12.0,
                MUTED,
            );
            pan_dial(
                ui,
                rect(190.0, 0.0, 36.0, 36.0),
                id.with("pan"),
                &mut pan,
                RotaryFace::Knob,
            );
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

    fn audio_export_dialog(&mut self, ctx: &Context) {
        let Some(mut settings) = self.audio_export else {
            return;
        };
        let selected = (self.view == View::Arrangement)
            .then(|| {
                self.arrange_selected_span()
                    .map(crate::arranger::Span::bounds)
            })
            .flatten();
        let mut cancel = false;
        let mut export = false;
        let modal = egui::Modal::new(egui::Id::new("audio_export")).show(ctx, |ui| {
            ui.set_width(465.0);
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.heading("Export Audio");

            egui::ScrollArea::vertical()
                .max_height((ctx.content_rect().height() - 125.0).min(500.0))
                .show(ui, |ui| {
            caption(ui, "SELECTION");
            ui.separator();
            let whole = (0.0, self.project.end());
            let loop_bounds = (self.project.loop_start, self.project.loop_end);
            ui.horizontal(|ui| {
                for (label, bounds) in [
                    ("Current selection", selected),
                    ("Loop", Some(loop_bounds)),
                    ("Entire arrangement", Some(whole)),
                ] {
                    let active = bounds.is_some_and(|(start, end)| {
                        (start - settings.start).abs() < 1e-9
                            && ((end - start) - settings.length).abs() < 1e-9
                    }) && !(label == "Current selection" && self.arrange.loop_focused);
                    if ui.add_enabled(bounds.is_some(), centered_button(egui::Button::new(label).selected(active))).clicked()
                        && let Some((start, end)) = bounds
                    {
                        settings.start = start;
                        settings.length = end - start;
                    }
                }
            });
            egui::Grid::new("export-selection").num_columns(2).min_col_width(145.0).spacing(vec2(12.0, 8.0)).show(ui, |ui| {
                ui.label("Rendered track");
                egui::ComboBox::from_id_salt("export_track")
                    .width(270.0)
                    .selected_text(if self.export_options.stems {
                        "All tracks (stems)"
                    } else {
                        settings.track.and_then(|track| self.project.tracks.get(track))
                            .map_or("Master", |track| track.name.as_str())
                    })
                    .show_ui(ui, |ui| {
                        if ui.selectable_label(!self.export_options.stems && settings.track.is_none(), "Master").clicked() {
                            settings.track = None;
                            self.export_options.stems = false;
                        }
                        if ui.selectable_label(self.export_options.stems, "All tracks (stems)").clicked() {
                            settings.track = None;
                            self.export_options.stems = true;
                        }
                        for (index, track) in self.project.tracks.iter().enumerate() {
                            if ui.selectable_label(!self.export_options.stems && settings.track == Some(index), format!("{}  {}", index + 1, track.name)).clicked() {
                                settings.track = Some(index);
                                self.export_options.stems = false;
                            }
                        }
                    });
                ui.end_row();
                ui.label("Render start");
                let mut start = settings.start + 1.0;
                if ui.add_sized(vec2(135.0, CONTROL_HEIGHT), egui::DragValue::new(&mut start)
                    .range(1.0..=MAX_BEAT + 1.0 - crate::project::MIN_BEATS)
                    .max_decimals(5).speed(0.25).suffix(" beat"))
                    .info_tip("Beat 1 is the start of the Arrangement").changed()
                {
                    settings.start = start - 1.0;
                    settings.length = settings.length.min(MAX_BEAT - settings.start);
                }
                ui.end_row();
                ui.label("Render length");
                ui.add_sized(vec2(135.0, CONTROL_HEIGHT), egui::DragValue::new(&mut settings.length)
                    .range(crate::project::MIN_BEATS..=MAX_BEAT - settings.start)
                    .max_decimals(5).speed(0.25).suffix(" beats"));
                ui.end_row();
            });

            ui.add_space(6.0);
            caption(ui, "RENDERING");
            ui.separator();
            egui::Grid::new("export-rendering").num_columns(2).min_col_width(145.0).spacing(vec2(12.0, 8.0)).show(ui, |ui| {
                use crate::engine::RenderMode;
                ui.label("Render mode");
                let mode = &mut self.export_options.mode;
                egui::ComboBox::from_id_salt("render-mode").width(190.0)
                    .selected_text(match mode {
                        RenderMode::Automatic => "Automatic",
                        RenderMode::Full => "Full Render",
                        RenderMode::RealTime => "Real-Time",
                    }).show_ui(ui, |ui| {
                        ui.selectable_value(mode, RenderMode::Automatic, "Automatic");
                        ui.selectable_value(mode, RenderMode::Full, "Full Render");
                        ui.selectable_value(mode, RenderMode::RealTime, "Real-Time");
                    }).response.control_info("Render Mode", "Automatic can reuse a matching render at the same quality. Full Render starts fresh. Real-Time runs at playback speed.");
                ui.end_row();
                if settings.track.is_some() || self.export_options.stems {
                    ui.label("Master processing");
                    ui.checkbox(&mut settings.include_master, "Include effects and fader");
                    ui.end_row();
                }
            });

            ui.add_space(6.0);
            caption(ui, "AUDIO FILE");
            ui.separator();
            egui::Grid::new("export-format-settings").num_columns(2).min_col_width(145.0).spacing(vec2(12.0, 8.0)).show(ui, |ui| {
                ui.label("File type");
                egui::ComboBox::from_id_salt("export-format").width(190.0)
                    .selected_text(if self.export_options.flac { "FLAC" } else { "WAV" })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.export_options.flac, false, "WAV");
                        ui.selectable_value(&mut self.export_options.flac, true, "FLAC");
                    });
                ui.end_row();
                ui.label("Sample rate");
                let rate_label = |rate: u32| format!("{} kHz", rate as f32 / 1000.0);
                egui::ComboBox::from_id_salt("export-rate").width(190.0)
                    .selected_text(rate_label(self.export_options.rate)).show_ui(ui, |ui| {
                        for rate in crate::engine::EXPORT_RATES {
                            ui.selectable_value(&mut self.export_options.rate, rate, rate_label(rate));
                        }
                    });
                ui.end_row();
                if self.export_options.flac && self.export_options.bits == 32 {
                    self.export_options.bits = 24;
                }
                ui.label("Bit depth");
                egui::ComboBox::from_id_salt("export-bit-depth").width(190.0)
                    .selected_text(match self.export_options.bits {
                        32 => "32-bit float",
                        16 => "16-bit PCM",
                        _ => "24-bit PCM",
                    }).show_ui(ui, |ui| {
                        for (bits, label) in [(16, "16-bit PCM"), (24, "24-bit PCM"), (32, "32-bit float")] {
                            if !self.export_options.flac || bits != 32 {
                                ui.selectable_value(&mut self.export_options.bits, bits, label);
                            }
                        }
                    });
                ui.end_row();
                ui.label("Dither");
                ui.add_enabled_ui(self.export_options.bits != 32, |ui| {
                    ui.checkbox(&mut self.export_options.dither, "Triangular")
                        .control_info("Dither", "Adds triangular dither before integer quantization.");
                });
                ui.end_row();
            });
                });
            ui.separator();
            ui.horizontal(|ui| {
                caption(ui, &format!("Stereo · {:.2} s", settings.length * 60.0 / self.project.tempo));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    export = ui.add_enabled(settings.valid(&self.project), centered_button(egui::Button::new("Export…").min_size(vec2(92.0, 28.0)))).clicked();
                    cancel = text_button(ui, "Cancel").clicked();
                });
            });
        });
        if cancel || modal.should_close() {
            self.audio_export = None;
        } else {
            self.audio_export = Some(settings);
            if export {
                self.export_audio_file(settings);
            }
        }
    }

    fn render_progress(&self, ctx: &Context) {
        use std::sync::atomic::Ordering::Relaxed;
        let Some((job, started)) = &self.render_job else {
            return;
        };
        let elapsed = started.elapsed().as_secs_f32();
        if elapsed < 0.3 {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            return;
        }
        let total = job.total.load(Relaxed);
        let fraction = if total == 0 {
            0.0
        } else {
            job.frames.load(Relaxed) as f32 / total as f32
        };
        let outputs = job.total_outputs.load(Relaxed);
        let fraction = if outputs > 0 {
            ((job.completed_outputs.load(Relaxed) as f32 + fraction) / outputs as f32).min(1.0)
        } else {
            fraction
        };
        egui::Window::new("Rendering Audio")
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.add(
                    egui::ProgressBar::new(fraction)
                        .desired_width(280.0)
                        .show_percentage(),
                );
                let remaining = if (0.01..1.0).contains(&fraction) {
                    format!(" · {:.1} s remaining", elapsed * (1.0 / fraction - 1.0))
                } else {
                    String::new()
                };
                ui.label(format!("{elapsed:.1} s elapsed{remaining}"));
                if job.cached.load(Relaxed) {
                    ui.label("Reading cached audio");
                }
                if ui
                    .add_enabled(!job.cancel.load(Relaxed), egui::Button::new("Cancel"))
                    .clicked()
                {
                    job.cancel.store(true, Relaxed);
                }
            });
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }

    fn bounce_window(&mut self, ctx: &Context) {
        let Some(mut options) = self.bounce_dialog.take() else {
            return;
        };
        let mut start = false;
        let mut dismiss = false;
        let modal = egui::Modal::new(egui::Id::new("bounce-in-place")).show(ctx, |ui| {
            ui.set_min_width(295.0);
            ui.heading("Bounce in Place");
            Self::bounce_controls(ui, &mut options);
            ui.horizontal(|ui| {
                start = text_button(ui, "Bounce").clicked();
                dismiss = text_button(ui, "Cancel").clicked();
            });
        });
        if start {
            self.start_bounce(options);
        } else if !dismiss && !modal.should_close() {
            self.bounce_dialog = Some(options);
        }
    }

    fn bounce_controls(ui: &mut Ui, options: &mut crate::engine::BounceOptions) {
        use crate::engine::{BounceScope, BounceTail};
        ui.horizontal(|ui| {
            ui.label("Processing");
            egui::ComboBox::from_id_salt("bounce-scope").selected_text(match options.scope {
                BounceScope::Instrument => "Instrument / clip only",
                BounceScope::PreFader => "Pre-Fader",
                BounceScope::PostFader => "Post-Fader",
                BounceScope::Custom(_) => "Custom",
            }).show_ui(ui, |ui| {
                ui.selectable_value(&mut options.scope, BounceScope::Instrument, "Instrument / clip only");
                ui.selectable_value(&mut options.scope, BounceScope::PreFader, "Pre-Fader");
                ui.selectable_value(&mut options.scope, BounceScope::PostFader, "Post-Fader");
                if ui.selectable_label(matches!(options.scope, BounceScope::Custom(_)), "Custom").clicked() {
                    options.scope = BounceScope::Custom(1);
                }
            }).response.control_info("Processing", "Sets which track processing is committed to audio. Any downstream devices are carried to the bounced track.");
            if let BounceScope::Custom(count) = &mut options.scope {
                ui.add(egui::DragValue::new(count).range(0..=64).suffix(" inserts"));
            }
        });
        ui.horizontal(|ui| {
            ui.label("Effect tails");
            egui::ComboBox::from_id_salt("bounce-tail").selected_text(match options.tail {
                BounceTail::None => "None", BounceTail::Automatic => "Automatic", BounceTail::Fixed(_) => "Fixed duration",
            }).show_ui(ui, |ui| {
                ui.selectable_value(&mut options.tail, BounceTail::None, "None");
                ui.selectable_value(&mut options.tail, BounceTail::Automatic, "Automatic");
                if ui.selectable_label(matches!(options.tail, BounceTail::Fixed(_)), "Fixed duration").clicked() {
                    options.tail = BounceTail::Fixed(2);
                }
            }).response.control_info("Effect Tails", "Keeps reverbs and echoes after the selection. Automatic keeps audible decay up to the configured limit. Fixed duration keeps the selected time.");
            if let BounceTail::Fixed(seconds) = &mut options.tail {
                ui.add(egui::DragValue::new(seconds).range(1..=60).suffix(" s"));
            }
            if options.tail == BounceTail::Automatic {
                ui.add(egui::DragValue::new(&mut options.automatic_tail_limit).range(1..=60).suffix(" s max"))
                    .control_info("Automatic Tail Limit", "Caps how far the renderer searches for decay, including delayed echoes after silence.");
            }
        });
        ui.checkbox(&mut options.disable_source, "Switch to bounce when the whole track is selected")
            .control_info("Destination", "Every bounce goes to an adjacent audio track. A full-track bounce can mute its source. Partial bounces start muted to avoid doubling unbounced material.");
        ui.checkbox(&mut options.automation, "Include applicable automation")
            .control_info(
                "Automation",
                "Includes automation for the devices and mixer stages being committed.",
            );
        ui.checkbox(&mut options.normalize, "Normalize")
            .control_info(
                "Normalize",
                "Scales the rendered peak to full level. Leave disabled to preserve gain staging.",
            );
        ui.checkbox(&mut options.reuse_cache, "Reuse rendered audio")
            .control_info(
                "Reuse Rendered Audio",
                "Reuses a matching native render when the global rendering cache is enabled.",
            );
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
                                "File",
                                &[
                                    ("Ctrl+S", "Save project"),
                                    ("Ctrl+Shift+S", "Save project as"),
                                    ("Ctrl+Shift+R", "Export audio"),
                                ][..],
                            ),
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
                                    ("Ctrl+Shift+J", "Bounce in Place"),
                                    ("Ctrl+Alt+J", "Quick Bounce in Place"),
                                    ("Ctrl+L", "Loop selection"),
                                    ("Ctrl+Shift+L", "Select loop material"),
                                    ("← / →", "Nudge focused loop by the grid"),
                                    ("↑ / ↓", "Move focused loop by its length"),
                                    ("Ctrl+← / →", "Shorten / lengthen focused loop by the grid"),
                                    ("Ctrl+↑ / ↓", "Halve / double focused loop length"),
                                    ("Ctrl+F10 / F11", "Set loop start / end at the edit cursor"),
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
            if text_button(ui, label).clicked() {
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
        if text_button(ui, "Select Loop Material    Ctrl+Shift+L").clicked() {
            self.select_loop_material();
            ui.close();
        }
        ui.separator();
        if text_button(ui, "Consolidate    Ctrl+J").clicked() {
            self.arrange_consolidate();
            ui.close();
        }
        if text_button(ui, "Bounce in Place…    Ctrl+Shift+J").clicked() {
            self.open_bounce(false);
            ui.close();
        }
        if text_button(ui, "Quick Bounce in Place    Ctrl+Alt+J").clicked() {
            self.open_bounce(true);
            ui.close();
        }
        if text_button(ui, "Bounce to New Track").clicked() {
            self.start_bounce(crate::engine::BounceOptions {
                disable_source: false,
                ..self.render_preferences.bounce
            });
            ui.close();
        }
        if self
            .project
            .bounces
            .iter()
            .any(|origin| origin.rendered == self.track)
            && text_button(ui, "Restore Bounce Source").clicked()
        {
            self.restore_bounce();
            ui.close();
        }
        ui.menu_button("Time edits", |ui| {
            if text_button(ui, "Insert Silence    Ctrl+I").clicked() {
                let beats = self.arrange_selected_span().map_or(4.0, |span| {
                    let (a, b) = span.bounds();
                    b - a
                });
                self.arrange.silence = Some(beats);
                ui.close();
            }
            if text_button(ui, "Duplicate Time    Ctrl+Shift+D").clicked() {
                self.arrange_ripple(Ripple::Duplicate, None);
                ui.close();
            }
            if text_button(ui, "Delete Time    Ctrl+Shift+Del").clicked() {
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
                    ("Export Audio…    Ctrl+Shift+R", 5),
                    ("Open Pasaj Demo", 6),
                    ("Export Selected MIDI Clip…", 7),
                    ("Preferences…", 8),
                ] {
                    if text_button(ui, name).clicked() {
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
                if text_button(ui, "Undo").clicked() {
                    self.undo(false);
                    ui.close();
                }
                if text_button(ui, "Redo").clicked() {
                    self.undo(true);
                    ui.close();
                }
                ui.separator();
                if self.view == View::Arrangement {
                    self.arrange_edit_menu(ui);
                } else {
                    if text_button(ui, "Duplicate clip").clicked() {
                        self.duplicate_clip();
                        ui.close();
                    }
                    if text_button(ui, "Delete clip").clicked() {
                        self.delete_clip();
                        ui.close();
                    }
                }
            });
            ui.menu_button("View", |ui| {
                if text_button(ui, "Show/Hide Bottom Panel    Ctrl+Alt+L").clicked() {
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
                if text_button(ui, "Keyboard shortcuts").clicked() {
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
                .add_enabled(
                    !self.is_recording(),
                    centered_button(egui::Button::new("Tap").small()),
                )
                .info_tip("Tap tempo. Tap four times in rhythm.")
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
                .add(centered_button(egui::Button::new(label).small()))
                .info_tip("Launch quantization for clips, scenes, and locators");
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
                .add(centered_button(
                    egui::Button::new("AI")
                        .small()
                        .selected(self.assistant.visible),
                ))
                .info_tip("Project assistant · Ctrl+Alt+A")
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
            let meter_width = if available >= 960.0 { 77.0 } else { 35.0 };
            let meter_group = 130.0 + meter_width;
            let ideal = if self.view == View::Arrangement {
                ARRANGEMENT_COUNTER_WIDTH
            } else {
                SESSION_COUNTER_WIDTH
            };
            let visor = (available - occupied - button_run - meter_group - 15.0)
                .clamp(224.0_f32.min(ideal), ideal);
            let run_width = button_run + visor;
            let middle = ui.max_rect().left() + available * 0.5;
            let leading = (middle - run_width * 0.5 - ui.next_widget_position().x)
                .min(available - occupied - run_width - meter_group)
                .max(6.0);
            ui.add_space(leading);
            ui.allocate_ui_with_layout(
                vec2(run_width, COUNTER_HEIGHT),
                Layout::left_to_right(Align::Center),
                |ui| self.transport_controls(ui, visor),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let cpu = self.engine.as_ref().map(|engine| engine.meter.cpu_load());
                let cpu_label = cpu.map_or_else(
                    || "CPU —".into(),
                    |value| format!("CPU {:.0}%", value * 100.0),
                );
                ui.allocate_ui_with_layout(
                    vec2(meter_group, COUNTER_HEIGHT),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 7.0;
                        let label = |ui: &mut Ui, width: f32, value: &str, ink| {
                            let (rect, response) =
                                ui.allocate_exact_size(vec2(width, 22.0), Sense::hover());
                            text(
                                ui.painter(),
                                rect.right_center(),
                                Align2::RIGHT_CENTER,
                                value,
                                12.0,
                                ink,
                            );
                            response
                        };
                        label(
                            ui,
                            61.0,
                            &cpu_label,
                            if cpu.is_some_and(|load| load >= 0.9) {
                                CORAL
                            } else {
                                MUTED
                            },
                        )
                        .control_info(
                            "CPU",
                            "Measures how much of the audio buffer time the callback uses.",
                        )
                        .value_tip(&cpu_label);
                        let clipped = self.output_clipped();
                        label(ui, 51.0, "OUTPUT", if clipped { CORAL } else { MUTED });
                        let (meter, _) =
                            ui.allocate_exact_size(vec2(meter_width, 10.0), Sense::hover());
                        self.output_meter(ui, meter, false);
                    },
                );
                let overridden = self.engine.as_ref().is_some_and(|engine| {
                    (0..self.project.tracks.len()).any(|i| engine.meter.slot(i).0 != -2)
                });
                if overridden
                    && compact(ui, "Resume Arrangement", true)
                        .info_tip("Release Session clip overrides")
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
        if response
            .control_info("Tempo", "Sets the project tempo in beats per minute.")
            .value_tip(format!("{tempo:.1} BPM"))
            .changed()
        {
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
        let response = response
            .control_info("Edit Cursor and Grid", "Shows the current edit position and grid. Click to configure snapping and waveform zoom.")
            .value_tip(format!("{cursor}\n{grid}\n×{:.1}", self.arrange.waveform_gain));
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

    fn track_stereo(&self, track: usize) -> [f32; 2] {
        self.engine
            .as_ref()
            .map_or([0.0; 2], |engine| engine.meter.track_stereo(track))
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

    fn output_meter(&mut self, ui: &Ui, rect: Rect, vertical: bool) -> Response {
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
        let response = response
            .control_info(
                "Master Output",
                "Shows post-fader peak and RMS in dBFS. Click to reset peak and clip indicators.",
            )
            .value_tip(format!(
                "Peak  L {}  R {}\nRMS   L {}  R {}",
                dbfs_readout(levels[0]),
                dbfs_readout(levels[1]),
                dbfs_readout(rms[0]),
                dbfs_readout(rms[1]),
            ));
        if response.clicked() {
            self.clear_output_clip();
        }
        response
    }

    fn select_master_channel(&mut self, response: Response) {
        let response = response.control_info(
            "Master",
            "Selects the Master channel. Double-click to open its devices.",
        );
        if response.clicked() {
            self.select_master();
        }
        if response.double_clicked() {
            self.show_detail(DetailPane::Devices, false);
        }
    }

    fn select_master(&mut self) {
        self.arrange.loop_focused = false;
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
            if compact(ui, "Info", info::is_open(ui.ctx()))
                .info_tip("Info View · Shows what the control under the pointer does.")
                .clicked()
            {
                info::toggle(ui.ctx());
            }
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
                if compact(ui, &label, false).info_tip(hint).clicked() {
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
                .info_tip(&self.status);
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
            if toggle.info_tip(format!("{hint}\nCtrl+Alt+L")).clicked() {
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
                    centered_button(egui::Button::new(&name).truncate().selected(self.editor)),
                )
                .info_tip(format!("{clip_label} · {name} · Alt-click to stack"));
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
                    .info_tip("Open the selected clip editor")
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
        if self.is_input_track(index) && text_button(ui, "Audio Input…").clicked() {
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
        if text_button(ui, "Delete track").clicked() {
            self.remove_pending = Some(index);
            ui.close();
        }
    }

    fn clip_menu(&mut self, ui: &mut Ui, selection: Selection) {
        if self
            .clip(selection)
            .is_some_and(|clip| matches!(clip.source, Source::Midi(_)))
            && text_button(ui, "Export MIDI clip…").clicked()
        {
            self.export_midi(selection);
            ui.close();
        }
        if self
            .clip(selection)
            .is_some_and(|clip| matches!(clip.source, Source::Audio { .. }))
        {
            if self.view == View::Arrangement
                && text_button(ui, "Fade from time selection").clicked()
            {
                self.arrange_fades_from_selection();
                ui.close();
            }
            if self
                .clip(selection)
                .is_some_and(|clip| clip.fade_in > 0.0 || clip.fade_out > 0.0)
                && text_button(ui, "Remove clip fades").clicked()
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
        if text_button(ui, copy).clicked() {
            self.transfer(selection);
            ui.close();
        }
        if text_button(ui, "Duplicate clip").clicked() {
            self.select(selection);
            self.duplicate_clip();
            ui.close();
        }
        if text_button(ui, "Delete clip").clicked() {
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
            Rect::from_min_max(pos2(surface.left(), layout.stop_y), surface.max),
            0,
            control_skin::palette(ui.ctx()).panel,
        );

        let clip_region = Rect::from_min_max(
            pos2(surface.left(), layout.clip_top),
            pos2(layout.master.right(), layout.stop_y - 2.0),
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
        tracks.spacing_mut().scroll = egui::style::ScrollStyle {
            bar_width: 6.0,
            floating_width: 3.0,
            ..egui::style::ScrollStyle::floating()
        };
        let mut channel_edges = Vec::with_capacity(self.project.tracks.len());
        egui::ScrollArea::horizontal()
            .id_salt("session-track-scroll")
            .auto_shrink([false, false])
            .show(&mut tracks, |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.horizontal_top(|ui| {
                    for t in 0..self.project.tracks.len() {
                        let (rect, _) = ui.allocate_exact_size(
                            vec2(layout.column, layout.tracks.height()),
                            Sense::hover(),
                        );
                        self.session_track(ui, t, rect, &layout, offset);
                        channel_edges.push(rect.right());
                    }
                });
            });
        self.session_master(ui, &layout, offset);
        resize_vertical_section(
            ui,
            mixer_height_id,
            Rect::from_min_max(
                pos2(surface.left(), layout.mixer_top - SESSION_MIX_RESIZE_HEIGHT),
                pos2(layout.tracks.right(), layout.mixer_top),
            ),
            layout.mixer_height,
            SessionLayout::mixer_limits(surface),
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
        painter.rect_filled(
            Rect::from_min_max(
                pos2(layout.tracks.right(), surface.top()),
                pos2(layout.master.left(), surface.bottom()),
            ),
            0,
            control_skin::palette(ui.ctx()).divider(),
        );
    }

    fn session_scenes(&mut self, ui: &mut Ui, layout: &SessionLayout, offset: f32) {
        let panel = layout.master;
        let p = ui.painter();
        let palette = control_skin::palette(ui.ctx());
        let slot_window = layout.slot_window(panel);
        p.rect_filled(slot_window, 0, palette.canvas);
        let number_inset = if layout.max_scroll > 0.0 { 13.0 } else { 8.0 };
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
            let label =
                Rect::from_min_max(r.min, pos2(r.right() - number_inset - 18.0, r.bottom()));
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
                r.right_center() - vec2(number_inset, 0.0),
                Align2::RIGHT_CENTER,
                scene + 1,
                10.0,
                MUTED,
            );
            if response.clicked() {
                self.command(Command::Scene(scene));
            }
            response
                .control_info(
                    &name,
                    "Launches this scene across the Session tracks. Right-click to rename it.",
                )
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
        let label = layout.stop(panel);
        let stop = label.with_max_y(layout.mixer_top);
        let response = ui
            .interact(stop, ui.id().with("stop-session"), Sense::click())
            .control_info("Stop All Clips", "Stops playback of every Session clip.");
        ui.painter().rect_filled(
            stop,
            0,
            if response.hovered() {
                palette.shell.lerp_to_gamma(palette.ink(TEXT), 0.10)
            } else {
                palette.shell
            },
        );
        control_skin::centered_label(ui.painter(), label, "Stop all clips", 11.0, TEXT);
        if response.clicked() {
            for t in 0..self.project.tracks.len() {
                self.command(Command::StopTrack(t));
            }
        }
    }

    fn session_scene_scrollbar(&mut self, ui: &Ui, layout: &SessionLayout) {
        let rect = Rect::from_min_max(
            pos2(layout.master.right() - 5.0, layout.clip_top),
            pos2(layout.master.right(), layout.stop_y),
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

    fn session_master(&mut self, ui: &mut Ui, layout: &SessionLayout, offset: f32) {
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
        self.session_scenes(ui, layout, offset);
        self.session_mixer_card(ui, MASTER_CHANNEL, layout.mix(rect));
    }

    fn session_mixer_card(&mut self, ui: &mut Ui, track: usize, rect: Rect) {
        let palette = control_skin::palette(ui.ctx());
        let p = ui.painter();
        let selected = if track == MASTER_CHANNEL {
            self.device_master
        } else {
            !self.device_master && self.track == track
        };
        let fill = palette.shell.lerp_to_gamma(palette.panel, 0.32);
        p.rect_filled(rect, 0, palette.session_selection(fill, selected));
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
        let channel_muted = track.mute;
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
        let h = ui
            .interact(header, ui.id().with("header"), Sense::click())
            .control_info(
                &name,
                "Selects this track. Double-click to open its devices.",
            );
        let p = ui.painter().clone();
        let palette = control_skin::palette(ui.ctx());
        let selected = self.track == t && !self.device_master;
        p.rect_filled(rect, 0, palette.session_selection(palette.panel, selected));
        paint_session_channel_header(
            &p,
            header,
            &name,
            (width >= 140.0 && instrument.is_some()).then_some(kind),
            color,
            selected,
            instrument.is_none(),
        );
        if instrument.is_none() {
            let arm =
                Rect::from_center_size(header.right_center() - vec2(18.5, 0.0), vec2(21.0, 18.0));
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
        p.rect_filled(
            slot_window,
            0,
            palette.session_selection(palette.canvas, selected),
        );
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
                let mut clip_painter = p.clone();
                if channel_muted {
                    clip_painter.multiply_opacity(0.44);
                }
                clip_painter.rect_filled(slot, 0, bg);
                session_launch_icon(&clip_painter, launch.center(), ready, launched);
                let thumbnail = body.height() >= 40.0;
                let name_y = if thumbnail {
                    body.top() + 12.0
                } else {
                    body.center().y
                };
                text(
                    &clip_painter.with_clip_rect(body.shrink2(vec2(4.0, 0.0))),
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
                        &clip_painter.with_clip_rect(preview),
                        preview,
                        clip,
                        color,
                        self.project.tempo,
                        1.0,
                    );
                }
                if b.clicked() || l.clicked() {
                    self.select(selection);
                }
                if b.double_clicked() {
                    self.show_detail(DetailPane::Clip, false);
                }
                if l.control_info(
                    "Launch Clip",
                    "Starts this Session clip using the current launch quantization.",
                )
                .clicked()
                {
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
        if response.hovered() {
            ui.painter()
                .rect_filled(stop, 0, palette.session_selection(palette.shell, selected));
        }
        ui.painter().rect_filled(
            Rect::from_center_size(stop.center(), vec2(7.0, 7.0)),
            1,
            if active >= 0 { TEXT } else { MUTED },
        );
        if response
            .control_info("Stop Clip", "Stops Session playback on this track.")
            .clicked()
        {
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
        let compact = height < 242.0;
        let meter_width = 19.0;
        let meter_x = 17.0;
        let divider_x = rect.width() * 0.45;
        let control_x = divider_x + 6.0;
        let control_width = (rect.width() - control_x).max(1.0);
        let name_plate = at(0.0, 1.0, rect.width(), 24.0);
        p.rect(
            name_plate,
            3,
            palette.recess(),
            Stroke::new(1.0_f32, palette.control_border()),
            StrokeKind::Inside,
        );
        p.rect_filled(
            Rect::from_center_size(name_plate.left_center() + vec2(13.0, 0.0), vec2(8.0, 8.0)),
            2,
            color,
        );
        let label_size = if compact { 11.5 } else { 13.0 };
        if let Some(track) = track {
            let mut name = track.name.clone();
            let response = ui.put(
                name_plate,
                egui::TextEdit::singleline(&mut name)
                    .id(ui.id().with("track-name"))
                    .font(FontId::proportional(label_size))
                    .text_color(palette.ink(TEXT))
                    .hint_text("Track name")
                    .frame(false)
                    .margin(Margin {
                        left: 24,
                        right: 7,
                        top: 0,
                        bottom: 0,
                    })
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
                name_plate.left_center() + vec2(24.0, 0.0),
                Align2::LEFT_CENTER,
                "Master",
                label_size,
                palette.ink(TEXT),
            );
        }
        let controls_top = if compact { 27.0 } else { 30.0 };
        let meter_top = controls_top + 7.0;
        let range_height = (height - meter_top - 36.0).max(14.0);
        let divider = p.round_to_pixel_center(rect.left() + divider_x);
        p.vline(
            divider,
            rect.top() + 31.0..=rect.bottom() - 6.0,
            Stroke::new(1.0 / p.pixels_per_point(), palette.grid_ink(42)),
        );
        let meter = at(meter_x, meter_top, meter_width, range_height);
        if palette.alloy || palette.hardware() {
            control_skin::well(&p, meter.expand(2.0), 3);
        }
        session_meter_scale(&p, meter);
        let levels = if master {
            self.master_stereo()
        } else {
            self.track_stereo(t)
        };
        if master {
            stereo_strips(&p, meter, levels, &self.meter_hold, true);
            if self.output_clipped() {
                p.hline(meter.x_range(), meter.top(), Stroke::new(1.5_f32, CORAL));
            }
        } else {
            track_stereo_strips(&p, meter, levels, true);
        }
        meter_gain(
            ui,
            meter,
            (meter.top() - name_plate.bottom() - 6.0).max(1.0),
            ui.id().with(("gain", t)),
            &mut gain,
            color,
            if master {
                "Master volume"
            } else {
                "Track volume"
            },
        );

        let controls_bottom = height - if compact { 29.0 } else { 32.0 };
        let rms = self.stereo_rms(t);
        let peak = levels[0].max(levels[1]);
        let stereo_rms = ((rms[0] * rms[0] + rms[1] * rms[1]) * 0.5).sqrt();
        let knob = if compact { 28.0 } else { 34.0 };
        let switch_top = controls_top + knob + if compact { 4.0 } else { 8.0 };
        let switch_height = if compact { 18.0 } else { 19.0 };
        let utility_button_gap = 7.0;
        let utility_button_height = 18.0;
        let readout_clearance = 9.0;
        let utility_top = switch_top + switch_height + 6.0;
        let readout_top = height - 30.0;
        let rule = |y| {
            p.hline(
                rect.left() + control_x..=rect.right(),
                p.round_to_pixel_center(rect.top() + y),
                Stroke::new(1.0 / p.pixels_per_point(), palette.grid_ink(42)),
            );
        };
        let switch_bottom = switch_top
            + switch_height
            + if master {
                switch_height + MONITOR_ROW_GAP
            } else {
                0.0
            };
        let control_limit = if master {
            height - 6.0
        } else {
            controls_bottom
        };
        let has_controls = control_width >= 72.0 && switch_bottom <= control_limit;
        let utility_button_bottom = switch_bottom + utility_button_gap + utility_button_height;
        let minimum_readout_top = if has_controls {
            (if master {
                switch_bottom
            } else {
                utility_button_bottom
            }) + readout_clearance
        } else {
            controls_top
        };
        let show_readouts = control_width >= 50.0 && readout_top >= minimum_readout_top;
        if show_readouts {
            rule(readout_top - 3.0);
            for (row, label, level, ink, hint) in [
                (
                    0.0,
                    "Peak",
                    peak,
                    if peak >= 1.0 { CORAL } else { TEXT },
                    "Displays the highest measured signal level in dBFS over the meter's measurement interval.",
                ),
                (
                    14.0,
                    "RMS",
                    stereo_rms,
                    TEXT,
                    "Displays the root mean square signal level in dBFS over the meter's measurement interval.",
                ),
            ] {
                let line = at(control_x, readout_top + row, control_width, 13.0);
                text(
                    &p,
                    line.left_center() + vec2(1.0, 0.0),
                    Align2::LEFT_CENTER,
                    label,
                    10.5,
                    palette.ink(MUTED),
                );
                p.text(
                    line.right_center() - vec2(2.0, 0.0),
                    Align2::RIGHT_CENTER,
                    dbfs_readout(level),
                    FontId::monospace(11.0),
                    palette.ink(ink),
                );
                ui.interact(
                    line,
                    ui.id().with(("level-readout", t, label)),
                    Sense::hover(),
                )
                .control_info(label, hint)
                .value_tip(format!("{} dBFS", dbfs_readout(level)));
            }
        }
        if has_controls {
            let dial = at(
                control_x + (control_width - knob) * 0.5,
                controls_top,
                knob,
                knob,
            );
            if master {
                let dial = dial.translate(vec2(rect.left() + control_x + 2.0 - dial.left(), 0.0));
                self.session_monitor(
                    ui,
                    dial,
                    at(control_x, switch_top, control_width, switch_height),
                );
            } else {
                pan_dial(
                    ui,
                    dial,
                    ui.id().with(("pan", t)),
                    &mut pan,
                    RotaryFace::Knob,
                );
                for (direction, label) in [(-1.0, "L"), (1.0, "R")] {
                    text(
                        &p,
                        dial.center() + vec2(direction * (knob * 0.5 + 5.0), knob * 0.36),
                        Align2::CENTER_CENTER,
                        label,
                        9.0,
                        palette.ink(MUTED),
                    );
                }
                let gap = 3.0;
                let button = (control_width - 2.0 * gap) / 3.0;
                if mix_switch(
                    ui,
                    at(control_x, switch_top, button, switch_height),
                    ui.id().with(("mute", t)),
                    "M",
                    mute,
                    BLUE,
                    "Silences the channel's output.",
                ) {
                    mute = !mute;
                }
                if mix_switch(
                    ui,
                    at(control_x + button + gap, switch_top, button, switch_height),
                    ui.id().with(("solo", t)),
                    "S",
                    solo,
                    AMBER,
                    "Isolates the channel for monitoring.",
                ) {
                    solo = !solo;
                }
                self.mixer_polarity(
                    ui,
                    t,
                    at(
                        control_x + 2.0 * (button + gap),
                        switch_top,
                        button,
                        switch_height,
                    ),
                );
                let bottom = if show_readouts {
                    readout_top - readout_clearance
                } else {
                    height - 6.0
                };
                const UTILITY_HEIGHT: f32 = 96.0;
                if bottom - utility_top >= UTILITY_HEIGHT && control_width >= 74.0 {
                    rule(utility_top - 3.0);
                    let utility_height = (bottom - utility_top).min(UTILITY_BASE_HEIGHT + 16.0);
                    self.mixer_utility(
                        ui,
                        t,
                        at(control_x, utility_top, control_width, utility_height),
                    );
                } else if bottom >= utility_button_bottom {
                    let bounds = at(
                        control_x,
                        switch_bottom + utility_button_gap,
                        control_width,
                        utility_button_height,
                    );
                    let popup = ui
                        .interact(bounds, ui.id().with(("compact-utility", t)), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .control_info(
                            "Utility",
                            "Opens Trim, Width, and Delay when the mixer strip is short.",
                        );
                    popup.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Utility")
                    });
                    p.rect(
                        bounds,
                        3,
                        if popup.hovered() {
                            palette.selected()
                        } else {
                            palette.shell
                        },
                        Stroke::new(1.0_f32, palette.control_border()),
                        StrokeKind::Inside,
                    );
                    control_skin::centered_label(&p, bounds, "Utility", 11.0, TEXT);
                    egui::Popup::menu(&popup)
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                        .show(|ui| {
                            let (bounds, _) =
                                ui.allocate_exact_size(vec2(90.0, UTILITY_HEIGHT), Sense::hover());
                            self.mixer_utility(ui, t, bounds);
                        });
                }
            }
        }
        let gain_width = (divider_x - 6.0).min(56.0);
        let gain_box = at(
            (divider_x - gain_width) * 0.5,
            height - 22.0,
            gain_width,
            20.0,
        );
        p.rect(
            gain_box,
            3,
            palette.recess(),
            Stroke::new(1.0_f32, palette.control_border()),
            StrokeKind::Inside,
        );
        session_value(
            ui,
            gain_box.shrink(1.0),
            FontId::proportional(11.5),
            egui::DragValue::new(&mut gain)
                .range(crate::project::SILENT_GAIN_DB..=6.0)
                .custom_formatter(|gain, _| {
                    if gain < -60.0 {
                        "−∞".into()
                    } else {
                        format!("{gain:.1}")
                    }
                })
                .custom_parser(|entered| match entered.trim() {
                    "−∞" | "-∞" | "-inf" => Some(f64::from(crate::project::SILENT_GAIN_DB)),
                    value => value.parse::<f64>().ok().map(|value| {
                        if value < -60.0 {
                            f64::from(crate::project::SILENT_GAIN_DB)
                        } else {
                            value
                        }
                    }),
                })
                .speed(0.12)
                .suffix(" dB"),
        )
        .control_info(
            "Volume",
            "Adjusts the channel’s output after effects and processing. Click to enter a value.",
        )
        .value_tip(gain_label(gain));
        if gain < -60.0 {
            gain = if gain <= -60.5 {
                crate::project::SILENT_GAIN_DB
            } else {
                -60.0
            };
        }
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

    fn session_monitor(&mut self, ui: &mut Ui, dial: Rect, switches: Rect) {
        let before = self.monitor_trim;
        let trim = monitor_trim_dial(
            ui,
            dial,
            ui.id().with("monitor-trim"),
            &mut self.monitor_trim,
            RotaryFace::Knob,
        );
        if self.library.persist_workspace
            && (trim.drag_stopped() || before != self.monitor_trim && !trim.dragged())
        {
            crate::browser::save_workspace_value("monitor-trim-db", &self.monitor_trim.to_string());
        }
        let readout_x = (dial.right() + switches.right()) * 0.5;
        text(
            ui.painter(),
            pos2(readout_x, dial.center().y - 6.0),
            Align2::CENTER_CENTER,
            "Trim",
            9.5,
            MUTED,
        );
        text(
            ui.painter(),
            pos2(readout_x, dial.center().y + 6.0),
            Align2::CENTER_CENTER,
            gain_label(self.monitor_trim),
            9.5,
            BLUE,
        );
        let inset = (switches.width() - MONITOR_ROW_GAP) * 0.5;
        let dim = switches.with_max_x(switches.left() + inset);
        let mono = switches.with_min_x(switches.right() - inset);
        if mix_switch(
            ui,
            dim,
            ui.id().with("dim"),
            "DIM",
            self.monitor_dim,
            AMBER,
            "Temporarily lowers the listening level by the amount set in Audio Preferences.",
        ) {
            self.monitor_dim = !self.monitor_dim;
        }
        if mix_switch(
            ui,
            mono,
            ui.id().with("mono"),
            "Mono",
            self.monitor_mono,
            BLUE,
            "Check the Master mix in mono. The reference stays stereo.",
        ) {
            self.monitor_mono = !self.monitor_mono;
        }
        let available = !self.project.reference.clips.is_empty();
        let reference_selected = available && self.reference_b;
        let group = switches.translate(vec2(0.0, switches.height() + MONITOR_ROW_GAP));
        let p = ui.painter();
        let palette = control_skin::palette(ui.ctx());
        p.rect_filled(group, 3, palette.recess());
        let split = group.center().x;
        for (b, label, segment) in [
            (false, "A", group.with_max_x(split)),
            (true, "B", group.with_min_x(split)),
        ] {
            let enabled = !b || available;
            let active = b == reference_selected;
            let hint = match (b, available) {
                (false, _) => "A · Monitor the Master mix.",
                (true, true) => "B · Monitor the dry reference audio.",
                (true, false) => {
                    "B · Add audio to the Arrangement reference lane to enable reference monitoring."
                }
            };
            let response = ui
                .interact(
                    segment,
                    ui.id().with(("reference-source", b)),
                    if enabled {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                )
                .control_info(if b { "Reference B" } else { "Mix A" }, hint);
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::RadioButton, enabled, active, hint)
            });
            if active || enabled && response.hovered() {
                let inset = segment.shrink(1.0);
                let face = if b {
                    inset.with_min_x(split)
                } else {
                    inset.with_max_x(split)
                };
                let rounding = egui::CornerRadius {
                    nw: if b { 0 } else { 2 },
                    sw: if b { 0 } else { 2 },
                    ne: if b { 2 } else { 0 },
                    se: if b { 2 } else { 0 },
                };
                p.rect_filled(
                    face,
                    rounding,
                    palette
                        .panel
                        .lerp_to_gamma(palette.ink(BLUE), if active { 0.32 } else { 0.15 }),
                );
            }
            control_skin::centered_label(
                p,
                segment,
                label,
                10.5,
                if enabled { TEXT } else { MUTED },
            );
            if enabled && response.clicked() {
                self.reference_b = b;
            }
        }
        let border = Stroke::new(1.0_f32, palette.control_border());
        p.rect_stroke(group, 3, border, StrokeKind::Inside);
        p.vline(
            p.round_to_pixel_center(split),
            group.top() + 1.0..=group.bottom() - 1.0,
            border,
        );
    }

    fn mixer_utility_index(&self, track: usize) -> Option<usize> {
        self.project
            .effects
            .iter()
            .position(|effect| effect.target == track && crate::channel_strip::is_utility(effect))
    }

    fn mixer_polarity(&mut self, ui: &Ui, track: usize, rect: Rect) {
        let slot = self.mixer_utility_index(track);
        let active = crate::channel_strip::Settings::read(
            slot.map(|index| &self.project.effects[index]),
            None,
        )
        .polarity;
        let response = ui
            .interact(rect, ui.id().with(("polarity", track)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, active, "Polarity invert")
        });
        control_skin::draw_switch(ui, rect, "Ø", active, BLUE, &response);
        let next = response
            .clicked()
            .then(|| !active && !ui.input(|input| input.modifiers.alt))
            .filter(|next| *next != active);
        self.mixer_utility_edit(
            track,
            crate::channel_strip::POLARITY,
            next.map(f64::from),
            &response.control_info("Polarity", "Inverts the signal polarity, which can help resolve cancellation between overlapping signals. Alt-click to reset. Right-click for automation."),
        );
    }

    fn mixer_utility(&mut self, ui: &mut Ui, track: usize, bounds: Rect) {
        use crate::channel_strip::{DELAY, TRIM, WIDTH};
        let palette = control_skin::palette(ui.ctx());
        let settings = crate::channel_strip::Settings::read(
            self.mixer_utility_index(track)
                .map(|index| &self.project.effects[index]),
            None,
        );
        let rows = [
            (
                TRIM,
                "Trim",
                f64::from(settings.trim),
                0.0,
                -24.0..=24.0,
                0.1,
                1,
                " dB",
                "Adjusts signal gain before effects and processing. Unlike the volume fader, it changes the level entering the channel's device chain.",
            ),
            (
                WIDTH,
                "Width",
                f64::from(settings.width),
                100.0,
                0.0..=200.0,
                0.5,
                0,
                "%",
                "Adjusts the stereo image. 0% is mono, 100% preserves the original stereo image, and values above 100% increase stereo width.",
            ),
            (
                DELAY,
                "Delay",
                f64::from(settings.delay),
                0.0,
                -100.0..=100.0,
                0.05,
                2,
                "ms",
                "Adjusts the channel's timing relative to other channels, allowing precise timing and phase alignment.",
            ),
        ];
        let font = FontId::monospace(9.0);
        let base_height = bounds.height().min(UTILITY_BASE_HEIGHT);
        let row_height = base_height / 3.0;
        let row_gap = (bounds.height() - base_height) * 0.5;
        for (row, (id, label, original, default, range, speed, decimals, unit, hint)) in
            rows.into_iter().enumerate()
        {
            let value_width = [range.start(), range.end()]
                .into_iter()
                .map(|end| {
                    ui.painter()
                        .layout_no_wrap(
                            format!("{end:.decimals$}{unit}"),
                            font.clone(),
                            palette.ink(TEXT),
                        )
                        .size()
                        .x
                })
                .fold(30.0_f32, f32::max)
                .ceil()
                + 2.0;
            let row_start = bounds.top() + row as f32 * (row_height + row_gap);
            let top = row_start + (row_height - 32.0) * 0.5;
            let knob_on_left = row % 2 == 0;
            if row < 2 {
                let painter = ui.painter();
                let y = painter.round_to_pixel_center(row_start + row_height + row_gap * 0.5);
                let left = bounds.left() + 2.0;
                let right = bounds.right() - 2.0;
                let (low, high) = if knob_on_left {
                    (y + 3.5, y - 3.0)
                } else {
                    (y - 3.0, y + 3.5)
                };
                painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                    [
                        pos2(left, low),
                        pos2(bounds.center().x + 6.0, low),
                        pos2(bounds.center().x - 6.0, high),
                        pos2(right, high),
                    ],
                    false,
                    Color32::TRANSPARENT,
                    Stroke::new(1.0 / painter.pixels_per_point(), palette.grid_ink(40)),
                ));
            }
            let value_x = if knob_on_left {
                bounds.left()
            } else {
                bounds.right() - value_width
            };
            let value_rect =
                Rect::from_min_size(pos2(value_x, top + 21.0), vec2(value_width, 12.0));
            let knob =
                Rect::from_center_size(pos2(value_rect.center().x, top + 10.5), vec2(25.0, 21.0));
            let (label_x, align) = if knob_on_left {
                (value_rect.right() + 3.0, Align2::LEFT_CENTER)
            } else {
                (value_rect.left() - 3.0, Align2::RIGHT_CENTER)
            };
            text(
                ui.painter(),
                pos2(label_x, knob.center().y),
                align,
                label,
                9.5,
                palette.ink(MUTED),
            );
            let min = *range.start();
            let span = *range.end() - min;
            let unit_value = ((original - min) / span) as f32;
            let (knob_response, next) = rotary_input(
                ui,
                knob,
                ui.id().with(("channel-utility-knob", track, id)),
                label,
                original as f32,
                unit_value,
                ((default - min) / span) as f32,
            );
            control_skin::draw_knob(
                ui.painter(),
                knob.center(),
                next,
                25.0 / 43.0,
                AMBER,
                knob_response.hovered() || knob_response.dragged() || knob_response.has_focus(),
            );
            let mut value = if next == unit_value {
                original
            } else {
                min + f64::from(next) * span
            };
            let knob_response = knob_response
                .control_info(label, format!("{hint}\nDrag vertically. Shift-drag for fine adjustment. Double-click or Alt-click to reset. Right-click for automation."))
                .value_tip(format!("{value:.decimals$}{unit}"));
            let response = session_value(
                ui,
                value_rect,
                font.clone(),
                egui::DragValue::new(&mut value)
                    .range(range)
                    .fixed_decimals(decimals)
                    .speed(speed)
                    .suffix(unit),
            )
            .control_info(label, format!("{hint}\nClick the value to type. Alt-click to reset. Right-click for automation."))
            .value_tip(format!("{value:.decimals$}{unit}"));
            if response.clicked() && ui.input(|input| input.modifiers.alt) {
                value = default;
                ui.memory_mut(|memory| memory.surrender_focus(response.id));
            }
            self.mixer_utility_edit(track, id, (value != original).then_some(value), &response);
            self.mixer_utility_edit(track, id, None, &knob_response);
        }
    }

    fn mixer_utility_edit(
        &mut self,
        track: usize,
        id: usize,
        value: Option<f64>,
        response: &Response,
    ) {
        let device = crate::core_library::find(crate::channel_strip::KEY).unwrap();
        let mut slot = self.mixer_utility_index(track);
        if let Some(value) = value {
            self.gesture();
            let index = *slot.get_or_insert_with(|| {
                self.project.effects.push(device.make(track));
                self.project.effects.len() - 1
            });
            self.project.effects[index].controls[id].value =
                device.normalized(id as u32, value).unwrap();
        }
        if let Some(index) = slot {
            self.matrix_automation(response, index, id as u32);
        } else {
            response.context_menu(|ui| {
                if text_button(ui, "Write automation at edit cursor").clicked() {
                    self.edit();
                    let mut effect = device.make(track);
                    effect.automation.push(crate::effects::ControlAutomation {
                        id: id as u32,
                        points: vec![crate::project::Breakpoint {
                            beat: self.arrange.cursor.beat,
                            value: effect.controls[id].value as f32,
                        }],
                    });
                    self.project.effects.push(effect);
                    ui.close();
                }
            });
        }
    }

    fn master_channel_menu(&mut self, ui: &mut Ui) {
        if text_button(ui, "Open devices").clicked() {
            self.select_master();
            self.show_detail(DetailPane::Devices, false);
            ui.close();
        }
        if text_button(ui, "Show Volume automation").clicked() {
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

fn session_value(ui: &mut Ui, rect: Rect, font: FontId, value: egui::DragValue<'_>) -> Response {
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::Center)),
        |ui| {
            ui.set_clip_rect(rect.intersect(ui.clip_rect()));
            ui.spacing_mut().button_padding = Vec2::ZERO;
            ui.spacing_mut().interact_size = rect.size();
            let style = ui.style_mut();
            style.drag_value_text_style = egui::TextStyle::Monospace;
            style.text_styles.insert(egui::TextStyle::Monospace, font);
            let visuals = ui.visuals_mut();
            visuals.extreme_bg_color = Color32::TRANSPARENT;
            for widget in [
                &mut visuals.widgets.inactive,
                &mut visuals.widgets.hovered,
                &mut visuals.widgets.active,
            ] {
                widget.bg_fill = Color32::TRANSPARENT;
                widget.weak_bg_fill = Color32::TRANSPARENT;
                widget.bg_stroke = Stroke::NONE;
            }
            ui.add_sized(rect.size(), value)
        },
    )
    .inner
}

struct SessionLayout {
    tracks: Rect,
    master: Rect,
    scene_count: usize,
    display_rows: usize,
    column: f32,
    slot_height: f32,
    clip_top: f32,
    stop_y: f32,
    mixer_top: f32,
    mixer_height: f32,
    max_scroll: f32,
}

impl SessionLayout {
    fn mixer_limits(surface: Rect) -> std::ops::RangeInclusive<f32> {
        let max = (surface.height() - 106.0 - f32::from(PANE_GAP)).max(66.0);
        max.min(134.0)..=max
    }

    fn new(surface: Rect, scene_count: usize, height: Option<f32>) -> Self {
        let content = surface;
        let column = (content.width() * 0.115).clamp(162.0, 172.0);
        let master = Rect::from_min_max(pos2(content.right() - column, content.top()), content.max);
        let gutter = f32::from(SECTION_GAP);
        let tracks =
            Rect::from_min_max(content.min, pos2(master.left() - gutter, content.bottom()));
        let limits = Self::mixer_limits(surface);
        let mixer_height = height
            .unwrap_or(278.0)
            .clamp(*limits.start(), *limits.end());
        let mixer_top = content.bottom() - mixer_height - f32::from(PANE_GAP);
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
            master,
            scene_count,
            display_rows,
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
        for column in [self.tracks, self.master] {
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
        Rect::from_min_max(
            pos2(column.left(), self.stop_y),
            pos2(column.right(), self.mixer_top - SESSION_MIX_RESIZE_HEIGHT),
        )
    }
    fn mix(&self, column: Rect) -> Rect {
        Rect::from_min_size(
            pos2(column.left(), self.mixer_top),
            vec2(column.width(), self.mixer_height + f32::from(PANE_GAP)),
        )
    }
}

#[cfg(test)]
mod session_layout_tests {
    use super::*;

    #[test]
    fn session_scrolls_scene_rows_without_moving_the_mixer_or_rails() {
        let surface = Rect::from_min_size(pos2(290.0, 124.0), vec2(650.0, 292.0));
        let layout = SessionLayout::new(surface, crate::project::MAX_SCENES, None);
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
            layout.slot(layout.master, scene, layout.slot_height).top()
        );
        assert_eq!(layout.mix(track).top(), layout.mix(layout.master).top());
        assert_eq!(layout.mix(track).bottom(), surface.bottom());
        assert_eq!(
            layout.master.left() - layout.tracks.right(),
            f32::from(SECTION_GAP)
        );
    }

    #[test]
    fn session_cells_share_full_width_edges_at_fractional_scroll_offsets() {
        let surface = Rect::from_min_size(pos2(190.0, 90.0), vec2(1187.0, 603.0));
        let layout = SessionLayout::new(surface, 6, None);
        let track = Rect::from_min_size(
            layout.tracks.min,
            vec2(layout.column, layout.tracks.height()),
        );
        let first = layout.slot(track, 0, 0.0);
        assert_eq!(first.top(), layout.header(track).bottom());
        let stop = layout.stop(layout.master);
        assert_eq!(stop.top(), layout.slot_window(layout.master).bottom());
        assert_eq!(stop.x_range(), layout.master.x_range());
        assert_eq!(stop.bottom() + SESSION_MIX_RESIZE_HEIGHT, layout.mixer_top);
        let next_column = track.translate(vec2(layout.column, 0.0));
        for offset in [0.0, 12.375] {
            let cell = layout.slot(track, 2, offset);
            assert_eq!(cell.right(), layout.slot(next_column, 2, offset).left());
            assert_eq!(cell.bottom(), layout.slot(track, 3, offset).top());
            assert_eq!(cell.top(), layout.slot(layout.master, 2, offset).top());
        }
    }
}

fn session_launch_icon(p: &Painter, center: Pos2, queued: bool, playing: bool) {
    center_icon(p, center, || {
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
    });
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
    let fill = palette.session_selection(palette.shell.lerp_to_gamma(color, 0.29), selected);
    p.rect_filled(rect, 0, fill);
    if palette.alloy {
        control_skin::plate(
            p,
            rect,
            fill.lerp_to_gamma(Color32::from_gray(144), 0.23),
            fill.gamma_multiply(0.80),
        );
    }
    let right = rect.right()
        - if kind.is_some() {
            41.0
        } else if has_arm {
            35.0
        } else {
            4.0
        };
    let label = Rect::from_min_max(rect.min, pos2(right, rect.bottom()));
    row_title_text(p, label, name, 10.0, 12.5);
    if let Some(kind) = kind {
        let ink = palette.ink(MUTED);
        let galley = p.layout_no_wrap(kind.to_owned(), FontId::proportional(9.5), ink);
        p.galley(
            pos2(
                rect.right() - 9.0 - galley.mesh_bounds.right(),
                rect.center().y - galley.mesh_bounds.center().y,
            ),
            galley,
            ink,
        );
    }
}

fn row_title_rect(p: &Painter, row: Rect, height: f32) -> Rect {
    let bottom = (row.top() + height)
        .round_to_pixels(p.pixels_per_point())
        .min(row.bottom());
    row.with_max_y(bottom)
}

fn row_title_divider(p: &Painter, title: Rect, color: Color32) {
    let pixel = 1.0 / p.pixels_per_point();
    p.rect_filled(
        title.with_min_y((title.bottom() - pixel).max(title.top())),
        0,
        color,
    );
}

fn row_title_text(p: &Painter, title: Rect, label: &str, padding: f32, size: f32) {
    let color = control_skin::palette(p.ctx()).ink(TEXT);
    let galley = p.layout_no_wrap(label.to_owned(), FontId::proportional(size), color);
    let left = title.left() + padding;
    if galley.mesh_bounds.is_positive() && left < title.right() {
        p.with_clip_rect(title).galley(
            pos2(
                left - galley.mesh_bounds.left(),
                title.center().y - galley.mesh_bounds.center().y,
            ),
            galley,
            color,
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
    title_height: f32,
) {
    if !rect.intersect(p.clip_rect()).is_positive() {
        return;
    }
    let p = &p.with_clip_rect(rect);
    let palette = control_skin::palette(p.ctx());
    let bg = palette
        .canvas
        .lerp_to_gamma(color, if active { 0.32 } else { 0.21 });
    p.rect_filled(
        rect,
        0,
        Color32::from_rgba_unmultiplied(
            color.r(),
            color.g(),
            color.b(),
            if active { 88 } else { 60 },
        ),
    );
    let title = row_title_rect(p, rect, title_height);
    p.rect_filled(
        title,
        0,
        bg.lerp_to_gamma(color, if active { 0.39 } else { 0.27 }),
    );
    row_title_text(p, title, &clip.name, 6.0, 10.5);
    row_title_divider(p, title, palette.grid_ink(57));
    let body = Rect::from_min_max(
        pos2(rect.left(), title.bottom() + 2.0),
        rect.right_bottom() - vec2(0.0, 3.0),
    );
    clip_thumbnail(p, body, clip, color, tempo, zoom);
    let pixel = 1.0 / p.pixels_per_point();
    if rect.width() > pixel {
        // Each clip owns its left seam, so touching clips share a single divider.
        let seam = rect.with_max_x(rect.left() + pixel);
        p.rect_filled(seam, 0, palette.grid_ink(128));
    }
    if active {
        p.rect_stroke(rect, 0, Stroke::new(1.3_f32, color), StrokeKind::Inside);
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
        Source::Audio { .. } => audio_waveform(p, body, clip, tempo, color, zoom),
    }
}

fn pitch_limits(notes: &[Note], fallback: u8) -> (u8, u8) {
    let low = notes.iter().map(|n| n.pitch).min().unwrap_or(fallback);
    let high = notes.iter().map(|n| n.pitch).max().unwrap_or(fallback);
    (low.saturating_sub(1), high.saturating_add(1).min(127))
}

fn audio_waveform(p: &Painter, r: Rect, clip: &Clip, tempo: f64, color: Color32, zoom: f32) {
    let Source::Audio { rate, frames } = &clip.source else {
        return;
    };
    let visible = r.intersect(p.clip_rect());
    if !visible.is_positive() || frames.is_empty() {
        return;
    }

    let samples_per_beat = f64::from(*rate) * clip.source_unit(tempo);
    let source_start = clip.offset * f64::from(*rate);
    let span = clip.beats * samples_per_beat;
    let seconds_per_beat = clip.unit(tempo);
    let duration = clip.beats * seconds_per_beat;
    let playback_rate = f64::from(*rate) * clip.audio.speed;
    let count = (r.width().ceil() as usize).max(1);
    let peaks = (span / count as f64 >= 64.0)
        .then(|| wave_peaks::source(p.ctx(), frames))
        .flatten();
    let lanes = [r.with_max_y(r.center().y), r.with_min_y(r.center().y)];
    let painters = lanes.map(|lane| p.with_clip_rect(lane));
    let palette = control_skin::palette(p.ctx());
    p.hline(
        r.x_range(),
        p.round_to_pixel_center(r.center().y),
        Stroke::new(1.0 / p.pixels_per_point(), palette.grid_ink(37)),
    );
    let to_bin = |x: f32| ((x - r.left()) / r.width() * count as f32) as usize;
    let beats_per_bin = clip.beats / count as f64;
    for i in to_bin(visible.left())..=(to_bin(visible.right()) + 1).min(count - 1) {
        let from = i as f64 * beats_per_bin;
        let through = (i + 1) as f64 * beats_per_bin;
        let start = ((source_start + from * samples_per_beat).ceil() as usize).min(frames.len());
        let end = (((source_start + through * samples_per_beat).floor() as usize)
            .saturating_add(1))
        .min(frames.len());
        let interior = from * seconds_per_beat >= clip.fade_left()
            && through * seconds_per_beat <= duration - clip.fade_right();
        let raw = if let Some(peaks) = &peaks
            && interior
        {
            peaks.between(frames, start, end)
        } else {
            frames[start..end].iter().enumerate().fold(
                wave_peaks::EMPTY,
                |peak, (offset, frame)| {
                    let envelope = if interior {
                        1.0
                    } else {
                        let elapsed = ((start + offset) as f64 - source_start) / playback_rate;
                        clip.fade_gain(elapsed, duration)
                    };
                    wave_peaks::merge(
                        peak,
                        wave_peaks::sample(frame.map(|value| value * envelope)),
                    )
                },
            )
        };
        let mut range = if start == end {
            wave_peaks::EMPTY
        } else {
            raw.map(|peak| peak.map(|sample| sample * clip.audio.gain))
        };
        for beat in [from, through] {
            range = wave_peaks::merge(
                range,
                wave_peaks::sample(crate::engine::render_clip(clip, None, beat, tempo)),
            );
        }
        let x = r.left() + (i as f32 + 0.5) / count as f32 * r.width();
        for ((lane, painter), [lo, hi]) in lanes.iter().zip(&painters).zip(range) {
            let scale = lane.height() * 0.5 * zoom;
            painter.line_segment(
                [
                    pos2(
                        x,
                        (lane.center().y - hi * scale).clamp(lane.top(), lane.bottom()),
                    ),
                    pos2(
                        x,
                        (lane.center().y - lo * scale).clamp(lane.top(), lane.bottom()) + 0.5,
                    ),
                ],
                Stroke::new(1.0_f32, color),
            );
        }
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
                .info_tip("Drag to resize the clip inspector. Double-click to reset.");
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
                        Source::Audio { .. } => self.audio_editor(ui, s, color),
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

    fn audio_editor(&mut self, ui: &mut Ui, selection: Selection, color: Color32) {
        let mut clip = self.clip(selection).unwrap().clone();
        let Source::Audio { rate, .. } = clip.source else {
            return;
        };
        if let (Selection::Region(track, index), Some(crate::arranger::Preview::Fade(t, i, edit))) =
            (selection, self.arrange.preview)
            && (track, index) == (t, i)
        {
            edit.apply(&mut clip);
        }
        let id = ui.id().with("waveform-view");
        let (mut first, mut zoom, mut panning) = ui.ctx().data(|data| {
            data.get_temp::<(Selection, f64, f64, bool)>(id)
                .filter(|&(last, ..)| selection == last)
                .map_or((0.0, 1.0, false), |(_, first, zoom, pan)| {
                    (first, zoom, pan)
                })
        });
        let duration = clip.beats * clip.unit(self.project.tempo);
        frame(control_skin::palette(ui.ctx()).panel, 9, 5).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Waveform").size(13.0).strong());
                if compact(ui, "Fit", false)
                    .info_tip("Fit waveform to the clip")
                    .clicked()
                {
                    first = 0.0;
                    zoom = 1.0;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    caption(
                        ui,
                        format!("{duration:.2} s · {:.1} kHz", f64::from(rate) / 1000.0),
                    );
                });
            });
        });
        let height = (ui
            .available_height()
            .min(ui.clip_rect().bottom() - ui.next_widget_position().y)
            - 4.0)
            .max(40.0);
        let (r, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click_and_drag());
        let viewport = Rect::from_min_max(r.min + vec2(27.0, 22.0), r.max - vec2(9.0, 7.0));
        let width = f64::from(viewport.width().max(1.0));
        let (mods, wheel, pointer, delta) = ui.input(|input| {
            (
                input.modifiers,
                input.raw_scroll_delta,
                input.pointer.hover_pos(),
                input.pointer.delta(),
            )
        });
        let pan_ready = mods.command && mods.alt;
        if response.drag_started() {
            panning = pan_ready || response.dragged_by(egui::PointerButton::Middle);
        }
        if panning && (response.dragged() || response.drag_stopped()) {
            first -= f64::from(delta.x) * clip.beats / (width * zoom);
        }
        if response.drag_stopped() {
            panning = false;
        }
        if response.hovered() {
            if pan_ready || panning {
                ui.ctx().set_cursor_icon(if panning {
                    egui::CursorIcon::Grabbing
                } else {
                    egui::CursorIcon::Grab
                });
            } else if mods.command {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ZoomIn);
            }
            if mods.command
                && !pan_ready
                && let Some(pointer) = pointer
            {
                let ratio = (f64::from(pointer.x - viewport.left()) / width).clamp(0.0, 1.0);
                let anchor = first + ratio * clip.beats / zoom;
                zoom = (zoom * f64::from((wheel.y * 0.005).exp())).clamp(1.0, 64.0);
                first = anchor - ratio * clip.beats / zoom;
            } else if (mods.shift || wheel.x != 0.0) && !pan_ready {
                let delta = if wheel.x != 0.0 { wheel.x } else { wheel.y };
                first -= f64::from(delta) * clip.beats / (width * zoom);
            }
        }
        if panning {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        let span = clip.beats / zoom;
        first = first.clamp(0.0, (clip.beats - span).max(0.0));
        ui.ctx()
            .data_mut(|data| data.insert_temp(id, (selection, first, zoom, panning)));
        let x = |beat: f64| viewport.left() + ((beat - first) * width / span) as f32;
        let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        p.rect_filled(r, CONTENT_RADIUS, control_skin::palette(ui.ctx()).canvas);
        for (fraction, label) in [(0.25, "L"), (0.75, "R")] {
            let y = viewport.top() + viewport.height() * fraction;
            p.hline(
                viewport.x_range(),
                p.round_to_pixel_center(y),
                Stroke::new(1.0_f32, LINE),
            );
            text(
                &p,
                pos2(r.left() + 13.0, y),
                Align2::CENTER_CENTER,
                label,
                10.0,
                MUTED,
            );
        }
        let mut step = 0.25;
        while step * width / span < 42.0 {
            step *= 2.0;
        }
        let grid = p.with_clip_rect(Rect::from_min_max(
            pos2(viewport.left(), r.top()),
            pos2(viewport.right(), viewport.bottom()),
        ));
        let first_tick = (first / step).ceil() as usize;
        let last_tick = ((first + span) / step).floor() as usize;
        for tick in first_tick..=last_tick {
            let beat = tick as f64 * step;
            let at = x(beat);
            grid.vline(at, viewport.y_range(), Stroke::new(1.0_f32, LINE));
            if at < viewport.right() - 24.0 {
                let sixteenths = (beat * 4.0).floor() as usize;
                text(
                    &grid,
                    pos2(at + 3.0, r.top() + 10.0),
                    Align2::LEFT_CENTER,
                    format!(
                        "{}.{}.{}",
                        sixteenths / 16 + 1,
                        sixteenths / 4 % 4 + 1,
                        sixteenths % 4 + 1
                    ),
                    10.0,
                    MUTED,
                );
            }
        }
        self.paint_clip_context(&grid, viewport, selection, x);
        let full = Rect::from_min_max(
            pos2(x(0.0), viewport.top()),
            pos2(x(clip.beats), viewport.bottom()),
        );
        audio_waveform(
            &p.with_clip_rect(viewport),
            full,
            &clip,
            self.project.tempo,
            color,
            self.arrange.waveform_gain,
        );
        if !pan_ready
            && response.clicked()
            && self.view == View::Arrangement
            && let Selection::Region(track, index) = selection
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let start = self.project.tracks[track].regions[index].start;
            let beat = (first + f64::from(pointer.x - viewport.left()) * span / width)
                .clamp(0.0, clip.beats);
            self.arrange_select(
                Point {
                    track,
                    beat: start + beat,
                },
                false,
            );
            self.arrange.detail = Some(selection);
        }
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
            - clip.beats * clip.source_unit(self.project.tempo))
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
        if matches!(self.clip(selection).unwrap().source, Source::Midi(_)) {
            self.midi_inspector(ui, selection);
        } else {
            self.audio_inspector(ui, selection);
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
                        centered_button(egui::Button::new("Quantize")),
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
                .info_tip("Piano roll grid and snap");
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
                    .info_tip(&scale_tip)
                    .disabled_info_tip(&scale_tip)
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
        let velocity_limits = 28.0..=(r.height() - top - 82.0).max(28.0);
        let rail = if self.midi.velocity_lane && r.height() >= top + 82.0 + 28.0 {
            ui.ctx()
                .data(|data| data.get_temp::<f32>(velocity_height_id))
                .unwrap_or(62.0)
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
                "Vel",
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
            let close = Rect::from_center_size(
                pos2(grid.left() - 17.0, velocity_rect.center().y),
                vec2(20.0, 20.0),
            );
            if ui
                .put(close, centered_button(egui::Button::new("×").frame(false)))
                .info_tip("Hide velocity lane")
                .clicked()
            {
                self.midi.velocity_lane = false;
            }
            resize_vertical_section(
                ui,
                velocity_height_id,
                Rect::from_min_max(
                    pos2(r.left(), velocity_rect.top() - 4.0),
                    pos2(r.right(), velocity_rect.top() + 4.0),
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

    #[test]
    fn audio_waveform_preserves_stereo_lanes_and_signal_polarity() {
        let ctx = Context::default();
        let rect = Rect::from_min_size(pos2(20.0, 20.0), vec2(100.0, 80.0));
        let clip = Clip::new(
            "Stereo waveform".into(),
            2.0,
            Source::Audio {
                frames: std::sync::Arc::new(vec![[0.5, -0.25]; 48_001]),
                rate: 48_000,
            },
        );
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                audio_waveform(ui.painter(), rect, &clip, 120.0, MINT, 1.0);
            });
        });
        let lines: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| {
                if let egui::Shape::LineSegment { points, stroke } = &shape.shape
                    && stroke.color == MINT
                {
                    return Some(points[0].y);
                }
                None
            })
            .collect();
        assert_eq!(lines.len(), 200);
        assert!(lines.iter().all(|&y| y == 30.0 || y == 85.0));
        assert_eq!(lines.iter().filter(|&&y| y == 30.0).count(), 100);
    }
    use crate::project::Project;
    use egui::{Event, Modifiers, PointerButton, RawInput};

    #[test]
    fn every_builtin_device_fits_its_parameter_names_and_values_at_minimum_rack_height() {
        let ctx = Context::default();
        let mut app = Workstation::with_project(Project::demo(), None, String::new());
        for &device in crate::core_library::DEVICES
            .iter()
            .filter(|device| device.id != crate::core_library::eq12::KEY)
            .filter(|device| crate::matrix::kind(device.id).is_none())
        {
            app.project.effects = vec![device.make(0)];
            let count = app.project.effects[0].controls.len();
            let pages = if count > 6 {
                count.div_ceil(STOCK_PAGE_SIZE)
            } else {
                1
            };
            for page in 0..pages {
                let output = ctx.run(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, rack::TALL))),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default()
                            .frame(Frame::NONE)
                            .show(ctx, |ui| {
                                let effect_ui = ui.id().with(egui::Id::new(("effect", 0_usize)));
                                ctx.data_mut(|data| {
                                    data.insert_temp(
                                        effect_ui.with(("stock-page", device.id, 0_usize)),
                                        page,
                                    )
                                });
                                app.effect_device(ui, 0, 0, &[0], true);
                            });
                    },
                );
                let start = page * STOCK_PAGE_SIZE;
                let end = if pages > 1 {
                    (start + STOCK_PAGE_SIZE).min(count)
                } else {
                    count
                };
                for i in start..end {
                    let control = &app.project.effects[0].controls[i];
                    for label in [
                        control.name.clone(),
                        device.format(control.id, control.value),
                    ] {
                        assert!(
                            output.shapes.iter().any(|entry| {
                                if let egui::Shape::Text(text) = &entry.shape {
                                    text.galley.job.text == label
                                        && entry
                                            .clip_rect
                                            .expand(0.01)
                                            .contains_rect(text.visual_bounding_rect())
                                } else {
                                    false
                                }
                            }),
                            "{} page {} must fit {}",
                            device.name,
                            page + 1,
                            label
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn velocity_lane_can_be_resized_and_closed_at_its_edge() {
        let ctx = Context::default();
        let mut app = Workstation::with_project(Project::demo(), None, String::new());
        assert!(!app.midi.velocity_lane);
        app.midi.velocity_lane = true;
        let selection = Selection::Region(0, 0);
        app.select(selection);
        let run = |app: &mut Workstation, events| {
            ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 510.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(Frame::NONE)
                        .show(ctx, |ui| {
                            app.piano_roll(ui, selection, BLUE);
                        });
                },
            )
        };
        let _ = run(&mut app, vec![]);
        let bounds = app.midi.bounds.unwrap();
        let from = pos2(bounds.center().x, bounds.bottom() - 62.0);
        let to = from - vec2(0.0, 48.0);
        let click = |pos, pressed| Event::PointerButton {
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
        let _ = run(&mut app, vec![click(from, true)]);
        let _ = run(&mut app, vec![Event::PointerMoved(to)]);
        let _ = run(&mut app, vec![click(to, false)]);
        let _ = run(&mut app, vec![]);
        let height = ctx
            .data(|data| data.get_temp::<f32>(egui::Id::new("midi-velocity-height")))
            .unwrap();
        assert!((height - 110.0).abs() < 1.0);
        let close = pos2(
            bounds.left() + piano::WIDTH - 17.0,
            bounds.bottom() - height * 0.5,
        );
        let _ = run(
            &mut app,
            vec![Event::PointerMoved(close), click(close, true)],
        );
        let _ = run(&mut app, vec![click(close, false)]);
        assert!(!app.midi.velocity_lane);
    }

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
    fn compact_utility_reserves_space_before_mixer_readouts_are_painted() {
        let ctx = Context::default();
        let mut app = Workstation::with_project(Project::demo(), None, String::new());
        let mut saw_readouts = false;
        let mut saw_hidden_readouts = false;
        for height in (134..=192).rev() {
            let strip = Rect::from_min_size(Pos2::ZERO, vec2(172.0, height as f32));
            let output = ctx.run(
                RawInput {
                    screen_rect: Some(strip),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(Frame::NONE)
                        .show(ctx, |ui| app.session_mixer_card(ui, 0, strip));
                },
            );
            let bounds = |label| {
                output.shapes.iter().find_map(|item| {
                    if let egui::Shape::Text(text) = &item.shape
                        && text.galley.text() == label
                    {
                        return Some(text.galley.mesh_bounds.translate(text.pos.to_vec2()));
                    }
                    None
                })
            };
            let utility = bounds("Utility").expect("compact utility at short strip height");
            let mute = bounds("M").expect("mute button");
            assert!(utility.top() - mute.bottom() >= 7.0, "height {height}");
            if let Some(peak) = bounds("Peak") {
                saw_readouts = true;
                assert!(peak.top() - utility.bottom() >= 9.0, "height {height}");
                assert!(bounds("RMS").is_some());
            } else {
                saw_hidden_readouts = true;
                assert!(bounds("RMS").is_none());
            }
        }
        assert!(saw_readouts && saw_hidden_readouts);
    }

    #[test]
    fn polarity_toggles_from_the_mute_solo_row_in_a_short_strip() {
        let ctx = Context::default();
        let mut app = Workstation::with_project(Project::demo(), None, String::new());
        let strip = Rect::from_min_size(Pos2::ZERO, vec2(172.0, 150.0));
        let pos = pos2(151.0, 73.0);
        let frame = |app: &mut Workstation, events| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(strip),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(Frame::NONE)
                        .show(ctx, |ui| app.session_mixer_card(ui, 0, strip));
                },
            );
        };
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(&mut app, vec![]);
        frame(&mut app, vec![Event::PointerMoved(pos), button(true)]);
        frame(&mut app, vec![button(false)]);
        let utility = app.mixer_utility_index(0).unwrap();
        assert!(
            crate::channel_strip::Settings::read(Some(&app.project.effects[utility]), None)
                .polarity
        );
        assert!(!app.project.tracks[0].mute && !app.project.tracks[0].solo);
    }

    #[test]
    fn session_utility_knob_edits_the_same_trim_parameter_as_the_value_field() {
        let ctx = Context::default();
        let strip = Rect::from_min_size(Pos2::ZERO, vec2(172.0, 278.0));
        let mut app = Workstation::with_project(Project::demo(), None, String::new());
        let frame = |app: &mut Workstation, events| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(strip),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(Frame::NONE)
                        .show(ctx, |ui| app.session_mixer_card(ui, 0, strip));
                },
            );
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let start = pos2(94.0, 117.0);
        let end = start - vec2(0.0, 16.0);
        frame(&mut app, vec![]);
        frame(
            &mut app,
            vec![Event::PointerMoved(start), button(start, true)],
        );
        frame(&mut app, vec![Event::PointerMoved(end)]);
        frame(&mut app, vec![button(end, false)]);
        let index = app.mixer_utility_index(0).unwrap();
        let settings =
            crate::channel_strip::Settings::read(Some(&app.project.effects[index]), None);
        assert!((settings.trim - 5.376).abs() < 0.01);
        assert_eq!(settings.width, 100.0);
        assert_eq!(settings.delay, 0.0);
    }

    #[test]
    fn session_master_uses_the_same_monitor_state_and_requires_reference_audio_for_ab() {
        let ctx = Context::default();
        let mut app = Workstation::with_project(Project::demo(), None, String::new());
        let strip = Rect::from_min_size(Pos2::ZERO, vec2(172.0, 278.0));
        let frame = |app: &mut Workstation, events| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(strip),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(Frame::NONE)
                        .show(ctx, |ui| app.session_mixer_card(ui, MASTER_CHANNEL, strip));
                },
            );
        };
        let click = |app: &mut Workstation, x, y| {
            let pos = pos2(x, y);
            let button = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            frame(app, vec![Event::PointerMoved(pos), button(true)]);
            frame(app, vec![button(false)]);
        };
        frame(&mut app, vec![]);
        click(&mut app, 103.0, 89.0);
        click(&mut app, 146.0, 89.0);
        click(&mut app, 146.0, 109.0);
        assert!(app.monitor_dim && app.monitor_mono);
        assert!(!app.reference_b && !app.reference_visible);
        app.project
            .reference
            .clips
            .push(crate::project::ReferenceAudio {
                name: "Reference".into(),
                start: 0.0,
                frames: std::sync::Arc::new(vec![[0.0; 2]; 16]),
                rate: 48_000,
                offset: 0,
                length: 16,
            });
        frame(&mut app, vec![]);
        click(&mut app, 146.0, 109.0);
        assert!(app.reference_b);
        click(&mut app, 103.0, 109.0);
        assert!(!app.reference_b && !app.reference_visible);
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
        let expected_widths = app
            .project
            .effects
            .iter()
            .map(|effect| rack::Width::Controls(effect.controls.len()).points())
            .chain(std::iter::once(rack::Width::MasterMeter.points()))
            .collect::<Vec<_>>();
        let run = |app: &mut Workstation, events| {
            ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1700.0, 268.0))),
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
                    if expected_widths.contains(&card.rect.width())
                        && card.rect.height() > 100.0 =>
                {
                    Some(card.rect)
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        cards.dedup();
        assert_eq!(
            cards.iter().map(|card| card.width()).collect::<Vec<_>>(),
            expected_widths
        );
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
        let to = from - vec2(0.0, 220.0);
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
        assert!((boundary.get() - (top - 220.0)).abs() < 1.5);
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
