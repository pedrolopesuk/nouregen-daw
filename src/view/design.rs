use super::*;
use egui::{CursorIcon, Id, WidgetInfo, WidgetType};

// A Painter clips to rectangles. Cover just the four corners after painting
// the content so the grid can reach the edge without squaring off its frame.
pub(super) fn round_content(painter: &Painter, rect: Rect, radius: u8, surround: Color32) {
    let radius = f32::from(radius).min(rect.width().min(rect.height()) * 0.5);
    if radius <= 0.0 {
        return;
    }
    let p = painter.with_clip_rect(rect);
    let feather = (0.55 / p.pixels_per_point()).min(radius * 0.5);
    let mut mesh = egui::Mesh::default();
    const STEPS: u32 = 12;
    for (corner, direction) in [
        (rect.left_top(), vec2(-1.0, -1.0)),
        (rect.right_top(), vec2(1.0, -1.0)),
        (rect.right_bottom(), vec2(1.0, 1.0)),
        (rect.left_bottom(), vec2(-1.0, 1.0)),
    ] {
        let center = corner - direction * radius;
        let base = mesh.vertices.len() as u32;
        mesh.colored_vertex(corner, surround);
        for step in 0..=STEPS {
            let theta = std::f32::consts::FRAC_PI_2 * step as f32 / STEPS as f32;
            let radial = vec2(direction.x * theta.cos(), direction.y * theta.sin());
            mesh.colored_vertex(center + radial * (radius + feather), surround);
            mesh.colored_vertex(center + radial * (radius - feather), Color32::TRANSPARENT);
            if step > 0 {
                let i = base + 1 + (step - 1) * 2;
                mesh.add_triangle(base, i, i + 2);
                mesh.add_triangle(i, i + 1, i + 2);
                mesh.add_triangle(i + 2, i + 1, i + 3);
            }
        }
    }
    p.add(egui::Shape::mesh(mesh));
}

pub(super) fn pencil_cursor(ctx: &Context, tip: Pos2) {
    ctx.set_cursor_icon(CursorIcon::None);
    let p = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        Id::new("drawing-cursor"),
    ));
    let at = |x, y| tip + vec2(x, y);
    p.add(egui::Shape::convex_polygon(
        vec![
            at(0.0, 0.0),
            at(1.0, -5.5),
            at(11.2, -15.5),
            at(15.5, -11.2),
            at(5.4, -1.0),
        ],
        Color32::from_rgb(245, 194, 110),
        Stroke::new(1.25_f32, Color32::from_gray(17)),
    ));
    p.line_segment(
        [at(9.4, -13.8), at(13.8, -9.4)],
        Stroke::new(1.2_f32, Color32::from_gray(55)),
    );
    p.add(egui::Shape::convex_polygon(
        vec![at(0.0, 0.0), at(0.7, -3.3), at(3.3, -0.7)],
        Color32::from_gray(17),
        Stroke::NONE,
    ));
}

pub(super) const WELL: Color32 = Color32::from_rgb(25, 27, 30);
pub(super) const CONTROL: Color32 = Color32::from_rgb(53, 56, 60);
pub(super) const EDGE: Color32 = Color32::from_rgb(82, 88, 94);
pub(super) const AMBER: Color32 = Color32::from_rgb(238, 187, 104);
pub(super) const CORAL: Color32 = Color32::from_rgb(240, 122, 115);

pub(super) fn mix_switch(
    ui: &Ui,
    rect: Rect,
    id: Id,
    label: &str,
    enabled: bool,
    ink: Color32,
    hint: &str,
) -> bool {
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, enabled, hint));
    super::control_skin::draw_switch(ui, rect, label, enabled, ink, &response);
    response.on_hover_text(hint).clicked()
}

fn fader_unit(db: f32) -> f32 {
    if db < -24.0 {
        (db + 60.0) / 36.0 * 0.38
    } else {
        0.38 + (db + 24.0) / 30.0 * 0.62
    }
}
fn fader_db(unit: f32) -> f32 {
    let unit = unit.clamp(0.0, 1.0);
    if unit < 0.38 {
        -60.0 + unit / 0.38 * 36.0
    } else {
        -24.0 + (unit - 0.38) / 0.62 * 30.0
    }
}

pub(super) fn fader(
    ui: &Ui,
    rect: Rect,
    id: Id,
    value: &mut f32,
    vertical: bool,
    ink: Color32,
    label: &str,
) {
    let response = ui
        .interact(rect, id, Sense::click_and_drag())
        .on_hover_cursor(if vertical {
            CursorIcon::ResizeVertical
        } else {
            CursorIcon::ResizeHorizontal
        });
    response.widget_info(|| WidgetInfo::slider(true, f64::from(*value), label));
    let center = rect.center();
    let start = if vertical {
        pos2(center.x, rect.bottom() - 7.0)
    } else {
        pos2(rect.left() + 5.0, center.y)
    };
    let end = if vertical {
        pos2(center.x, rect.top() + 7.0)
    } else {
        pos2(rect.right() - 5.0, center.y)
    };
    let axis = end - start;
    for db in [-60.0, -48.0, -36.0, -24.0, -18.0, -12.0, -6.0, 0.0, 6.0] {
        if !vertical && ![-60.0, -24.0, -12.0, 0.0, 6.0].contains(&db) {
            continue;
        }
        let mark = start + axis * fader_unit(db);
        let (a, b) = if vertical {
            (mark - vec2(12.0, 0.0), mark - vec2(8.0, 0.0))
        } else {
            (mark + vec2(0.0, 6.0), mark + vec2(0.0, 9.0))
        };
        ui.painter().line_segment(
            [a, b],
            Stroke::new(
                1.0_f32,
                if db == 0.0 {
                    ink
                } else {
                    MUTED.gamma_multiply(0.60)
                },
            ),
        );
    }
    if (response.clicked() || response.dragged())
        && let Some(pos) = response.interact_pointer_pos()
    {
        let modifiers = ui.input(|i| i.modifiers);
        let db = if modifiers.alt {
            0.0
        } else if modifiers.shift {
            let motion = ui.input(|i| i.pointer.delta());
            *value + motion.dot(axis.normalized()) * 0.08
        } else {
            fader_db((pos - start).dot(axis) / axis.length_sq())
        };
        *value = if modifiers.shift && !modifiers.alt {
            db.clamp(-60.0, 6.0)
        } else {
            ((db * 10.0).round() / 10.0).clamp(-60.0, 6.0)
        };
    }
    if response.double_clicked() {
        *value = 0.0;
    }
    if response.has_focus() {
        let delta = ui.input(|i| {
            let up = if vertical {
                egui::Key::ArrowUp
            } else {
                egui::Key::ArrowRight
            };
            let down = if vertical {
                egui::Key::ArrowDown
            } else {
                egui::Key::ArrowLeft
            };
            i32::from(i.key_pressed(up)) - i32::from(i.key_pressed(down))
        });
        *value = (*value + delta as f32 * 0.5).clamp(-60.0, 6.0);
    }
    super::control_skin::draw_fader(
        ui,
        start,
        end,
        fader_unit(*value),
        fader_unit(0.0),
        ink,
        &response,
        vertical,
    );
    response.on_hover_text(format!(
        "{label}  {:.1} dB
Shift-drag for fine adjustment · Double-click or Alt-click for unity",
        *value
    ));
}

pub(super) fn parameter_fader(
    ui: &mut Ui,
    value: &mut f64,
    initial: f64,
    steps: i32,
    size: f32,
    label: &str,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(size, 20.0), Sense::click_and_drag());
    let response = response.on_hover_cursor(CursorIcon::ResizeHorizontal);
    let start = pos2(rect.left() + 5.0, rect.center().y);
    let end = pos2(rect.right() - 5.0, rect.center().y);
    let quantize = |x: f64| {
        let x = x.clamp(0.0, 1.0);
        if steps > 0 {
            (x * f64::from(steps)).round() / f64::from(steps)
        } else {
            x
        }
    };
    let mut actual = *value;
    if response.double_clicked() || response.clicked() && ui.input(|i| i.modifiers.alt) {
        actual = initial;
    } else if (response.clicked() || response.dragged())
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let fine = ui.input(|i| i.modifiers.shift);
        actual = if fine {
            let previous = if response.drag_started() {
                *value
            } else {
                ui.ctx()
                    .data(|data| data.get_temp::<f64>(response.id).unwrap_or(*value))
            };
            let motion = ui.input(|i| i.pointer.delta().x);
            previous + f64::from(motion) * 0.001
        } else {
            f64::from((pointer.x - start.x) / (end.x - start.x))
        };
    } else if response.has_focus() {
        let (direction, fine) = ui.input(|i| {
            (
                i32::from(i.key_pressed(egui::Key::ArrowRight))
                    - i32::from(i.key_pressed(egui::Key::ArrowLeft)),
                i.modifiers.shift,
            )
        });
        let step = if steps > 0 {
            1.0 / f64::from(steps)
        } else if fine {
            0.001
        } else {
            0.01
        };
        actual += f64::from(direction) * step;
    }
    actual = actual.clamp(0.0, 1.0);
    if response.dragged() {
        ui.ctx()
            .data_mut(|data| data.insert_temp(response.id, actual));
    }
    if actual != *value {
        *value = quantize(actual);
    }
    response.widget_info(|| WidgetInfo::slider(true, *value, label));
    super::control_skin::draw_fader(
        ui,
        start,
        end,
        *value as f32,
        initial as f32,
        BLUE,
        &response,
        false,
    );
    response
}

pub(super) fn pan_dial(ui: &Ui, rect: Rect, id: Id, value: &mut f32) {
    let response = ui
        .interact(rect, id, Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::ResizeVertical);
    response.widget_info(|| WidgetInfo::slider(true, f64::from(*value), "Pan"));
    if response.dragged() {
        let (motion, fine) = ui.input(|i| (i.pointer.delta(), i.modifiers.shift));
        let sensitivity = if fine { 0.003 } else { 0.014 };
        *value = (*value + (motion.x - motion.y) * sensitivity).clamp(-1.0, 1.0);
    }
    if response.double_clicked() || response.clicked() && ui.input(|i| i.modifiers.alt) {
        *value = 0.0;
    }
    if response.has_focus() {
        let step = ui.input(|i| {
            i32::from(i.key_pressed(egui::Key::ArrowRight))
                - i32::from(i.key_pressed(egui::Key::ArrowLeft))
        });
        *value = (*value + step as f32 * 0.05).clamp(-1.0, 1.0);
    }
    let ink = if value.abs() > 0.01 { BLUE } else { TEXT };
    super::control_skin::draw_knob(
        ui.painter(),
        rect.center(),
        (*value + 1.0) * 0.5,
        rect.width().min(rect.height()) / 43.0,
        ink,
        response.hovered() || response.dragged() || response.has_focus(),
    );
    let amount = (*value * 100.0).abs();
    let readout = if amount < 1.0 {
        "Center".into()
    } else {
        format!("{amount:.0}% {}", if *value < 0.0 { "L" } else { "R" })
    };
    response.on_hover_text(format!(
        "Pan · {readout}
Double-click or Alt-click to center"
    ));
}

fn meter_unit(dbfs: f32) -> f32 {
    ((dbfs + 60.0) / 60.0).clamp(0.0, 1.0)
}

fn meter_rect(p: &Painter, rect: Rect) -> Rect {
    if super::control_skin::palette(p.ctx()).alloy && rect.width().min(rect.height()) >= 5.0 {
        rect.shrink(1.0)
    } else {
        rect
    }
}

pub(super) fn dbfs_readout(peak: f32) -> String {
    if peak > 0.0001 {
        format!("{:.1}", 20.0 * peak.log10())
    } else {
        "−∞".into()
    }
}

pub(super) fn session_meter_scale(p: &Painter, stereo: Rect) {
    let palette = super::control_skin::palette(p.ctx());
    let meter = meter_rect(p, stereo_lane(stereo, true, 0));
    let divisions: &[i32] = if meter.height() >= 92.0 {
        &[0, -12, -24, -36, -48, -60]
    } else if meter.height() >= 55.0 {
        &[0, -20, -40, -60]
    } else if meter.height() >= 29.0 {
        &[0, -30, -60]
    } else {
        &[0, -60]
    };
    let y = |db| p.round_to_pixel_center(meter.bottom() - meter.height() * meter_unit(db));
    for db in (0..=60).step_by(6) {
        let value = -db;
        let major = divisions.contains(&value);
        let ink = palette.ink(if value == 0 { TEXT } else { MUTED });
        let x = stereo.left();
        let position = y(value as f32);
        p.hline(
            x - if major { 5.0 } else { 3.0 }..=x - 2.0,
            position,
            Stroke::new(1.0_f32, if major { ink } else { ink.gamma_multiply(0.5) }),
        );
        if major {
            p.text(
                pos2(x - 7.0, position),
                Align2::RIGHT_CENTER,
                value,
                FontId::monospace(9.0),
                ink,
            );
        }
    }
    for &db in divisions.iter().filter(|&&db| db % 6 != 0) {
        let ink = palette.ink(MUTED);
        let x = stereo.left();
        let position = y(db as f32);
        p.hline(x - 5.0..=x - 2.0, position, Stroke::new(1.0_f32, ink));
        p.text(
            pos2(x - 7.0, position),
            Align2::RIGHT_CENTER,
            db,
            FontId::monospace(9.0),
            ink,
        );
    }
}

pub(super) fn level_strip(p: &Painter, rect: Rect, peak: f32, vertical: bool) {
    p.rect_filled(rect, 1, super::control_skin::palette(p.ctx()).recess());
    let palette = super::control_skin::palette(p.ctx());
    if palette.alloy && rect.width().min(rect.height()) >= 5.0 {
        super::control_skin::well(p, rect, 2);
    }
    let rect = meter_rect(p, rect);
    let db = 20.0 * peak.max(0.001).log10();
    let level = meter_unit(db);
    let dimension = if vertical {
        rect.height()
    } else {
        rect.width()
    };
    let gap = if dimension < 55.0 { 1.0 } else { 2.0 };
    let blocks = (dimension / 5.0).round().max(3.0) as usize;
    let step = dimension / blocks as f32;
    for index in 0..blocks {
        let a = index as f32 * step;
        let visible = (level * dimension - a).clamp(0.0, step - gap);
        let tone = index as f32 / blocks as f32;
        let ink = if peak >= 1.0 && index + 1 == blocks {
            CORAL
        } else if tone > 0.80 {
            AMBER
        } else {
            MINT
        };
        let bg = if vertical {
            Rect::from_min_max(
                pos2(rect.left(), rect.bottom() - a - step + gap),
                pos2(rect.right(), rect.bottom() - a),
            )
        } else {
            Rect::from_min_max(
                pos2(rect.left() + a, rect.top()),
                pos2(rect.left() + a + step - gap, rect.bottom()),
            )
        };
        let round = |value: f32| (value * p.pixels_per_point()).round() / p.pixels_per_point();
        let bg = Rect::from_min_max(
            pos2(round(bg.left()), round(bg.top())),
            pos2(round(bg.right()), round(bg.bottom())),
        );
        p.rect_filled(
            bg,
            0,
            if palette.alloy {
                Color32::from_rgb(37, 47, 50)
            } else {
                CONTROL.gamma_multiply(0.59)
            },
        );
        if visible > 0.0 {
            let lit = if vertical {
                Rect::from_min_max(pos2(bg.left(), bg.bottom() - visible), bg.max)
            } else {
                Rect::from_min_max(bg.min, pos2(bg.left() + visible, bg.bottom()))
            };
            p.rect_filled(lit, 0, ink);
        }
    }
}

#[derive(Default)]
pub(crate) struct MeterHold {
    peak: [f32; 2],
    until: [f64; 2],
    previous_time: f64,
}

impl MeterHold {
    pub fn active(&self) -> bool {
        self.peak.iter().any(|&peak| peak > 0.002)
    }

    pub fn update(&mut self, values: [f32; 2], time: f64) {
        let dt = (time - self.previous_time).max(0.0);
        for (channel, value) in values.into_iter().enumerate() {
            if value >= self.peak[channel] {
                self.peak[channel] = value;
                self.until[channel] = time + 0.9;
            } else if time >= self.until[channel] {
                let elapsed = dt.min(time - self.until[channel]);
                self.peak[channel] = value.max(self.peak[channel] * (-5.0 * elapsed as f32).exp());
            }
        }
        self.previous_time = time;
    }
}

#[cfg(test)]
mod tests {
    use super::{MeterHold, dbfs_readout, meter_unit};

    #[test]
    fn meter_graduation_and_numeric_peak_use_full_scale() {
        assert_eq!(meter_unit(0.0), 1.0);
        assert_eq!(meter_unit(-30.0), 0.5);
        assert_eq!(meter_unit(-60.0), 0.0);
        assert_eq!(dbfs_readout(0.0), "−∞");
        assert_eq!(dbfs_readout(0.5), "-6.0");
        assert_eq!(dbfs_readout(1.0), "0.0");
        assert_eq!(dbfs_readout(2.0), "6.0");
    }

    #[test]
    fn master_peak_holds_and_releases_each_channel_independently() {
        let mut meter = MeterHold::default();
        meter.update([1.2, 0.25], 1.0);
        meter.update([0.1, 0.4], 1.5);
        assert_eq!(meter.peak, [1.2, 0.4]);
        meter.update([0.1, 0.3], 2.0);
        assert!(meter.peak[0] < 1.2 && meter.peak[0] > 0.1);
        assert_eq!(meter.peak[1], 0.4);
    }
}

fn stereo_lane(rect: Rect, vertical: bool, channel: usize) -> Rect {
    let gap = 2.0;
    if vertical {
        let width = (rect.width() - gap) * 0.5;
        let origin = rect.min + vec2((width + gap) * channel as f32, 0.0);
        Rect::from_min_size(origin, vec2(width, rect.height()))
    } else {
        let height = (rect.height() - gap) * 0.5;
        let origin = rect.min + vec2(0.0, (height + gap) * channel as f32);
        Rect::from_min_size(origin, vec2(rect.width(), height))
    }
}

pub(super) fn track_stereo_strips(p: &Painter, rect: Rect, levels: [f32; 2]) {
    for (channel, peak) in levels.into_iter().enumerate() {
        level_strip(p, stereo_lane(rect, true, channel), peak, true);
    }
}

pub(super) fn stereo_strips(
    p: &Painter,
    rect: Rect,
    peaks: [f32; 2],
    hold: &MeterHold,
    vertical: bool,
) {
    for (channel, peak) in peaks.into_iter().enumerate() {
        let lane = stereo_lane(rect, vertical, channel);
        level_strip(p, lane, peak, vertical);
        let meter = meter_rect(p, lane);
        let held = hold.peak[channel];
        if held > 0.002 && held > peak * 1.12 {
            let level = meter_unit(20.0 * held.log10()).min(0.997);
            let stroke = Stroke::new(1.0_f32, if held > 1.0 { CORAL } else { TEXT });
            if vertical {
                p.hline(
                    meter.x_range(),
                    meter.bottom() - meter.height() * level,
                    stroke,
                );
            } else {
                p.vline(
                    meter.left() + meter.width() * level,
                    meter.y_range(),
                    stroke,
                );
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum TransportIcon {
    Library,
    Arrangement,
    Session,
    Beginning,
    Play,
    Pause,
    Stop,
    Record,
    Click,
    Loop,
    Follow,
    ViewOptions,
}

pub(super) const TRANSPORT_BUTTON_WIDTH: f32 = 34.0;

pub(super) fn transport_button(
    ui: &mut Ui,
    icon: TransportIcon,
    engaged: bool,
    hint: &str,
) -> Response {
    let size = if matches!(
        icon,
        TransportIcon::Library | TransportIcon::Arrangement | TransportIcon::Session
    ) {
        vec2(27.0, 24.0)
    } else {
        vec2(TRANSPORT_BUTTON_WIDTH, 32.0)
    };
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, hint));
    let palette = super::control_skin::palette(ui.ctx());
    let base = palette.ink(match icon {
        TransportIcon::Record => CORAL,
        TransportIcon::Play | TransportIcon::Pause => MINT,
        _ => BLUE,
    });
    let p = ui.painter();
    let engaged_level =
        ui.ctx()
            .animate_bool_with_time(response.id.with("engaged"), engaged, 0.105);
    let hover =
        ui.ctx()
            .animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.085);
    let c = pos2(
        p.round_to_pixel_center(rect.center().x),
        p.round_to_pixel_center(rect.center().y),
    );
    let idle = if matches!(icon, TransportIcon::Record) {
        base.gamma_multiply(0.80)
    } else {
        palette.ink(TEXT)
    };
    let fg = idle.lerp_to_gamma(base, engaged_level);
    let fg = if response.is_pointer_button_down_on() {
        fg.lerp_to_gamma(base, 0.85).gamma_multiply(0.80)
    } else {
        let highlight = if response.has_focus() {
            0.45
        } else {
            hover * 0.28
        };
        fg.lerp_to_gamma(
            if palette.bright() {
                base
            } else {
                Color32::WHITE
            },
            highlight,
        )
    };
    let stroke = Stroke::new(1.4_f32, fg);
    match icon {
        TransportIcon::Library => {
            let rect = Rect::from_center_size(c, vec2(15.5, 12.0));
            p.rect_stroke(rect, 1, stroke, StrokeKind::Inside);
            p.vline(c.x - 2.5, rect.y_range(), stroke);
            for y in [-2.7, 0.0, 2.7] {
                p.hline(c.x..=c.x + 5.0, c.y + y, stroke);
            }
        }
        TransportIcon::Arrangement => {
            for (row, start, end) in [(0, -8.0, 6.0), (1, -3.0, 8.0), (2, -8.0, 2.0)] {
                let y = c.y + row as f32 * 4.4 - 4.4;
                p.rect_filled(
                    Rect::from_min_max(pos2(c.x + start, y - 1.25), pos2(c.x + end, y + 1.25)),
                    0.65,
                    fg,
                );
            }
        }
        TransportIcon::Session => {
            for x in [-5.4, 0.0, 5.4] {
                for y in [-4.5, 0.0, 4.5] {
                    p.rect_filled(
                        Rect::from_center_size(c + vec2(x, y), vec2(3.7, 2.8)),
                        0.5,
                        fg,
                    );
                }
            }
        }
        TransportIcon::Beginning => {
            p.vline(c.x - 6.0, c.y - 5.0..=c.y + 5.0, stroke);
            p.add(egui::Shape::convex_polygon(
                vec![c + vec2(-4.0, 0.0), c + vec2(5.0, -5.0), c + vec2(5.0, 5.0)],
                fg,
                Stroke::NONE,
            ));
        }
        TransportIcon::Play => {
            p.add(egui::Shape::convex_polygon(
                vec![
                    c + vec2(-5.0, -6.0),
                    c + vec2(7.0, 0.0),
                    c + vec2(-5.0, 6.0),
                ],
                fg,
                Stroke::NONE,
            ));
        }
        TransportIcon::Pause => {
            for x in [-2.7, 2.7] {
                p.rect_filled(
                    Rect::from_center_size(c + vec2(x, 0.0), vec2(2.7, 11.0)),
                    0.8,
                    fg,
                );
            }
        }
        TransportIcon::Stop => {
            p.rect_filled(Rect::from_center_size(c, vec2(10.0, 10.0)), 1, fg);
        }
        TransportIcon::Record => {
            p.circle_filled(c, 5.5, fg);
        }
        TransportIcon::Click => {
            p.add(egui::Shape::closed_line(
                vec![
                    c + vec2(-6.0, 5.0),
                    c + vec2(-2.0, -5.0),
                    c + vec2(1.0, -5.0),
                    c + vec2(6.0, 5.0),
                ],
                stroke,
            ));
            p.line_segment([c + vec2(0.0, 1.0), c + vec2(5.0, -6.0)], stroke);
        }
        TransportIcon::Loop => {
            p.add(egui::Shape::line(
                vec![
                    c + vec2(-6.0, 0.0),
                    c + vec2(-6.0, -4.0),
                    c + vec2(5.0, -4.0),
                ],
                stroke,
            ));
            p.add(egui::Shape::line(
                vec![c + vec2(6.0, 0.0), c + vec2(6.0, 4.0), c + vec2(-5.0, 4.0)],
                stroke,
            ));
            p.add(egui::Shape::line(
                vec![
                    c + vec2(2.0, -7.0),
                    c + vec2(6.0, -4.0),
                    c + vec2(2.0, -1.0),
                ],
                stroke,
            ));
            p.add(egui::Shape::line(
                vec![
                    c + vec2(-2.0, 1.0),
                    c + vec2(-6.0, 4.0),
                    c + vec2(-2.0, 7.0),
                ],
                stroke,
            ));
        }
        TransportIcon::Follow => super::icons::paint(p, c, super::icons::Icon::Follow, fg),
        TransportIcon::ViewOptions => super::icons::paint(p, c, super::icons::Icon::Overview, fg),
    }
    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(hint)
}

pub(super) fn track_icon(p: &Painter, center: Pos2, instrument: Option<Instrument>, ink: Color32) {
    let bg = Rect::from_center_size(center, vec2(20.0, 20.0));
    p.rect_filled(bg, 4, ink.gamma_multiply(0.19));
    let s = Stroke::new(1.15_f32, ink);
    match instrument {
        None => {
            p.add(egui::Shape::line(
                [
                    (-6.0, 0.0),
                    (-4.0, 0.0),
                    (-2.0, -5.0),
                    (0.0, 5.0),
                    (2.0, -3.0),
                    (4.0, 0.0),
                    (6.0, 0.0),
                ]
                .map(|(x, y)| center + vec2(x, y))
                .to_vec(),
                s,
            ));
        }
        Some(instrument) if instrument.is_drums() => {
            for x in [-3.0, 3.0] {
                for y in [-3.0, 3.0] {
                    p.rect_filled(
                        Rect::from_center_size(center + vec2(x, y), vec2(4.0, 4.0)),
                        1,
                        ink,
                    );
                }
            }
        }
        Some(Instrument::Bass) => {
            p.add(egui::Shape::line(
                [(-6.0, 3.0), (-2.0, -3.0), (2.0, 3.0), (6.0, -3.0)]
                    .map(|(x, y)| center + vec2(x, y))
                    .to_vec(),
                s,
            ));
        }
        _ => {
            let keys = Rect::from_center_size(center, vec2(12.0, 9.0));
            p.rect_stroke(keys, 1, s, StrokeKind::Inside);
            for x in [-2.0, 2.0] {
                p.vline(center.x + x, keys.y_range(), s);
            }
        }
    }
}
