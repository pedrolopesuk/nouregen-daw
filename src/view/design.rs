use super::*;
use egui::layers::ShapeIdx;
use egui::{CursorIcon, Id, WidgetInfo, WidgetType};

// Center the visible ink so font side bearings, ascenders, and asymmetric
// icon paths do not shift the content relative to the button frame.
fn paint_start(p: &Painter) -> ShapeIdx {
    p.ctx().graphics(|layers| {
        layers
            .get(p.layer_id())
            .map_or(ShapeIdx(0), |list| list.next_idx())
    })
}

fn center_painted(
    p: &Painter,
    start: ShapeIdx,
    center: Pos2,
    includes: impl Fn(&egui::Shape) -> bool,
) {
    p.ctx().graphics_mut(|layers| {
        let Some(list) = layers.get_mut(p.layer_id()) else {
            return;
        };
        let bounds = list
            .all_entries()
            .skip(start.0)
            .filter(|entry| includes(&entry.shape))
            .map(|entry| entry.shape.visual_bounding_rect())
            .filter(|rect| rect.is_positive() && rect.is_finite())
            .fold(Rect::NOTHING, Rect::union);
        if !bounds.is_positive() {
            return;
        }
        let shift = center - bounds.center();
        for index in start.0..list.next_idx().0 {
            list.mutate_shape(ShapeIdx(index), |entry| {
                if includes(&entry.shape) {
                    entry.shape.translate(shift);
                }
            });
        }
    });
}

pub(super) fn centered_button(button: egui::Button<'_>) -> impl egui::Widget + '_ {
    move |ui: &mut Ui| {
        let start = paint_start(ui.painter());
        let response = egui::Widget::ui(button, ui);
        center_painted(ui.painter(), start, response.rect.center(), |shape| {
            matches!(shape, egui::Shape::Text(_))
        });
        response
    }
}

pub(super) fn text_button(ui: &mut Ui, label: impl Into<egui::WidgetText>) -> Response {
    ui.add(centered_button(egui::Button::new(label.into())))
}

pub(super) fn center_icon(p: &Painter, center: Pos2, draw: impl FnOnce()) {
    let start = paint_start(p);
    draw();
    center_painted(p, start, center, |_| true);
}

#[cfg(test)]
#[test]
fn button_text_and_icon_bounds_are_centered_on_their_frames() {
    let ctx = Context::default();
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let start = paint_start(ui.painter());
            let label = ui.add_sized(
                vec2(95.0, 25.0),
                centered_button(egui::Button::new("Region").selected(true)),
            );
            let bounds = |start: ShapeIdx, filter: fn(&egui::Shape) -> bool| {
                ctx.graphics(|layers| {
                    layers
                        .get(ui.layer_id())
                        .unwrap()
                        .all_entries()
                        .skip(start.0)
                        .filter(|entry| filter(&entry.shape))
                        .map(|entry| entry.shape.visual_bounding_rect())
                        .fold(Rect::NOTHING, Rect::union)
                })
            };
            let visible_text = bounds(start, |shape| matches!(shape, egui::Shape::Text(_)));
            assert!(visible_text.center().distance(label.rect.center()) < 0.001);

            let start = paint_start(ui.painter());
            let center = pos2(181.25, 42.75);
            icons::paint(ui.painter(), center, icons::Icon::Velocity, TEXT);
            assert!(bounds(start, |_| true).center().distance(center) < 0.001);
        });
    });
}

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
    let title = match label {
        "M" => "Mute",
        "S" => "Solo",
        "R" => "Record Arm",
        "" => "Reference Lane",
        title => title,
    };
    response.control_info(title, hint).clicked()
}

fn fader_unit(db: f32) -> f32 {
    if db < -24.0 {
        ((db + 60.0) / 36.0 * 0.38).max(0.0)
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
    adjust_gain(ui, &response, value, axis, start, vertical, fader_db);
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
    response
        .control_info(label, "Drag to adjust level. Shift-drag for fine adjustment. Double-click or Alt-click for unity.")
        .value_tip(format!("{value:.1} dB"));
}

fn adjust_gain(
    ui: &Ui,
    response: &Response,
    value: &mut f32,
    axis: Vec2,
    start: Pos2,
    vertical: bool,
    decode: impl Fn(f32) -> f32,
) {
    if (response.clicked() || response.dragged())
        && let Some(pos) = response.interact_pointer_pos()
    {
        let modifiers = ui.input(|i| i.modifiers);
        let position = (pos - start).dot(axis) / axis.length_sq();
        let db = if modifiers.alt {
            0.0
        } else if modifiers.shift {
            let motion = ui.input(|i| i.pointer.delta());
            let movement = motion.dot(axis.normalized()) * 0.08;
            if *value == crate::project::SILENT_GAIN_DB && movement > 0.0 {
                -60.0 + movement
            } else {
                *value + movement
            }
        } else if position <= 0.0 {
            crate::project::SILENT_GAIN_DB
        } else {
            decode(position)
        };
        *value = if db <= crate::project::SILENT_GAIN_DB {
            crate::project::SILENT_GAIN_DB
        } else if modifiers.shift && !modifiers.alt {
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
        if delta != 0 {
            *value = if delta < 0 && *value <= -60.0 {
                crate::project::SILENT_GAIN_DB
            } else {
                (*value + delta as f32 * 0.5).clamp(-60.0, 6.0)
            };
        }
    }
}

pub(super) fn meter_gain(
    ui: &Ui,
    stereo: Rect,
    max_headroom: f32,
    id: Id,
    value: &mut f32,
    accent: Color32,
    label: &str,
) {
    let p = ui.painter();
    let meter = meter_rect(p, stereo_lane(stereo, true, 0));
    let x = stereo.left() - 3.0;
    let start = pos2(x, meter.bottom());
    let headroom = (meter.height() * 0.1).min(max_headroom);
    let end = pos2(x, meter.top() - headroom);
    let bounds = Rect::from_min_max(
        pos2(x - 15.0, end.y - 5.0),
        pos2(stereo.right(), start.y + 6.0),
    );
    let response = ui
        .interact(bounds, id, Sense::click_and_drag())
        .on_hover_and_drag_cursor(CursorIcon::ResizeVertical);
    response.widget_info(|| WidgetInfo::slider(true, f64::from(*value), label));
    adjust_gain(ui, &response, value, end - start, start, true, |unit| {
        let distance = unit * (meter.height() + headroom);
        if distance <= meter.height() {
            (distance / meter.height() - 1.0) * 60.0
        } else {
            (distance - meter.height()) / headroom * 6.0
        }
    });
    let y = if *value == crate::project::SILENT_GAIN_DB {
        meter.bottom() + 2.0
    } else if *value <= 0.0 {
        meter.bottom() - meter.height() * (*value + 60.0) / 60.0
    } else {
        meter.top() - headroom * *value / 6.0
    };
    let y = p.round_to_pixel_center(y);
    let color = control_skin::palette(ui.ctx()).ink(TEXT).lerp_to_gamma(
        accent,
        if response.hovered() || response.dragged() || response.has_focus() {
            0.58
        } else {
            0.24
        },
    );
    p.add(egui::Shape::convex_polygon(
        vec![pos2(x - 10.0, y - 5.5), pos2(x, y), pos2(x - 10.0, y + 5.5)],
        color,
        Stroke::NONE,
    ));
    response
        .control_info(label, "Adjusts the channel’s output volume after effects and processing. Shift-drag for fine adjustment. Double-click or Alt-click for unity.")
        .value_tip(gain_label(*value));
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

pub(super) fn rotary_input(
    ui: &Ui,
    rect: Rect,
    id: Id,
    label: &str,
    value: f32,
    unit: f32,
    reset: f32,
) -> (Response, f32) {
    let response = ui
        .interact(rect, id, Sense::click_and_drag())
        .on_hover_and_drag_cursor(CursorIcon::ResizeVertical);
    response.widget_info(|| WidgetInfo::slider(true, f64::from(value), label));
    let mut next = unit;
    if response.dragged() {
        let (motion, fine) = ui.input(|i| (i.pointer.delta(), i.modifiers.shift));
        next -= motion.y * if fine { 0.0015 } else { 0.007 };
    }
    if response.double_clicked() || response.clicked() && ui.input(|i| i.modifiers.alt) {
        next = reset;
    }
    if response.has_focus() {
        let step = ui.input(|i| {
            i32::from(i.key_pressed(egui::Key::ArrowUp) || i.key_pressed(egui::Key::ArrowRight))
                - i32::from(
                    i.key_pressed(egui::Key::ArrowDown) || i.key_pressed(egui::Key::ArrowLeft),
                )
        });
        next += step as f32 * 0.025;
    }
    (response, next.clamp(0.0, 1.0))
}

pub(super) fn gain_label(gain: f32) -> String {
    if gain == crate::project::SILENT_GAIN_DB {
        "−∞ dB".into()
    } else if gain > 0.0 {
        format!("+{gain:.1} dB")
    } else {
        format!("{gain:.1} dB")
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum RotaryFace {
    Knob,
    Value,
}

fn draw_rotary_value(ui: &Ui, rect: Rect, label: &str, accent: Color32, response: &Response) {
    let palette = control_skin::palette(ui.ctx());
    let p = ui.painter();
    p.rect_filled(rect, 2, palette.recess());
    p.rect_stroke(
        rect,
        2,
        Stroke::new(
            1.0_f32,
            if response.hovered() || response.dragged() || response.has_focus() {
                palette.focus_border()
            } else {
                palette.control_border()
            },
        ),
        StrokeKind::Inside,
    );
    control_skin::centered_label(p, rect, label, 11.0, accent);
}

pub(super) fn gain_dial(
    ui: &Ui,
    rect: Rect,
    id: Id,
    gain: &mut f32,
    accent: Color32,
    face: RotaryFace,
) {
    const FLOOR: f32 = 0.001;
    use super::control_skin::VOLUME_UNITY as UNITY;
    let taper_at_unity = fader_unit(0.0);
    let encode = |gain| {
        if gain == crate::project::SILENT_GAIN_DB {
            0.0
        } else if gain > 0.0 {
            UNITY + (1.0 - UNITY) * gain / 6.0
        } else {
            FLOOR + (UNITY - FLOOR) * fader_unit(gain) / taper_at_unity
        }
    };
    let unit = encode(*gain);
    let (response, next) = rotary_input(ui, rect, id, "Volume", *gain, unit, encode(0.0));
    if next != unit {
        *gain = if next == 0.0 {
            crate::project::SILENT_GAIN_DB
        } else if next >= UNITY {
            (next - UNITY) / (1.0 - UNITY) * 6.0
        } else {
            fader_db((next - FLOOR) / (UNITY - FLOOR) * taper_at_unity)
        };
    }
    match face {
        RotaryFace::Knob => control_skin::draw_volume_knob(
            ui.painter(),
            rect.center(),
            next,
            rect.width().min(rect.height()) / 43.0,
            accent,
            response.hovered() || response.dragged() || response.has_focus(),
        ),
        RotaryFace::Value => draw_rotary_value(ui, rect, &gain_label(*gain), TEXT, &response),
    }
    response
        .control_info("Volume", "Adjusts the output level. Drag up or down. Hold Shift for fine control or double-click for unity.")
        .value_tip(gain_label(*gain));
}

pub(super) fn monitor_trim_dial(
    ui: &Ui,
    rect: Rect,
    id: Id,
    trim: &mut f32,
    face: RotaryFace,
) -> Response {
    let unit = (*trim + 60.0) / 60.0;
    let (response, next) = rotary_input(ui, rect, id, "Monitor trim", *trim, unit, 1.0);
    if next != unit {
        *trim = next * 60.0 - 60.0;
    }
    match face {
        RotaryFace::Knob => control_skin::draw_knob(
            ui.painter(),
            rect.center(),
            next,
            rect.width().min(rect.height()) / 43.0,
            BLUE,
            response.hovered() || response.dragged() || response.has_focus(),
        ),
        RotaryFace::Value => draw_rotary_value(ui, rect, &gain_label(*trim), BLUE, &response),
    }
    response
        .control_info(
            "Monitor Trim",
            "Adjusts the listening level. Double-click for unity.",
        )
        .value_tip(gain_label(*trim))
}

pub(super) fn reference_isolator(
    ui: &Ui,
    rect: Rect,
    id: Id,
    channel: &mut crate::project::ReferenceChannel,
    face: RotaryFace,
) -> &'static str {
    use crate::project::ReferenceChannel::{Center, Left, Right};
    let states = [Left, Center, Right];
    let mut index = states
        .iter()
        .position(|value| value == channel)
        .unwrap_or(1);
    let response = ui
        .interact(rect, id, Sense::click_and_drag())
        .on_hover_and_drag_cursor(CursorIcon::ResizeVertical);
    if response.drag_started() {
        ui.ctx().data_mut(|data| data.insert_temp(id, index));
    }
    if (response.dragged() || response.drag_stopped())
        && let Some(delta) = response.total_drag_delta()
    {
        let from = ui
            .ctx()
            .data(|data| data.get_temp::<usize>(id))
            .unwrap_or(index);
        index = (from as i32 - (delta.y / 18.0).round() as i32).clamp(0, 2) as usize;
    } else if response.double_clicked()
        || response.clicked() && ui.input(|input| input.modifiers.alt)
    {
        index = 1;
    } else if response.clicked() {
        index = (index + 1) % states.len();
    }
    *channel = states[index];
    let label = ["L", "C", "R"][index];
    match face {
        RotaryFace::Knob => control_skin::draw_knob(
            ui.painter(),
            rect.center(),
            index as f32 / 2.0,
            rect.width().min(rect.height()) / 43.0,
            BLUE,
            response.hovered() || response.dragged(),
        ),
        RotaryFace::Value => draw_rotary_value(ui, rect, label, BLUE, &response),
    }
    response
        .control_info(
            "Reference Channel",
            "Choose Left, Center stereo, or Right. Drag up or down, or click to cycle.",
        )
        .value_tip(label);
    label
}

pub(super) fn pan_label(pan: f32) -> String {
    let amount = (pan * 100.0).abs().round();
    if amount == 0.0 {
        "Center".into()
    } else {
        format!("{amount:.0}% {}", if pan < 0.0 { "L" } else { "R" })
    }
}

pub(super) fn pan_dial(ui: &Ui, rect: Rect, id: Id, value: &mut f32, face: RotaryFace) {
    let unit = (*value + 1.0) * 0.5;
    let (response, next) = rotary_input(ui, rect, id, "Pan", *value, unit, 0.5);
    if next != unit {
        *value = next * 2.0 - 1.0;
    }
    let ink = if value.abs() > 0.01 { BLUE } else { TEXT };
    match face {
        RotaryFace::Knob => control_skin::draw_knob(
            ui.painter(),
            rect.center(),
            next,
            rect.width().min(rect.height()) / 43.0,
            ink,
            response.hovered() || response.dragged() || response.has_focus(),
        ),
        RotaryFace::Value => draw_rotary_value(ui, rect, &pan_label(*value), ink, &response),
    }
    response
        .control_info("Pan", "Adjusts the channel’s position in the stereo field. Drag up or down. Double-click or Alt-click to center.")
        .value_tip(pan_label(*value));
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
        let ink = palette.ink(if value == 0 {
            TEXT
        } else {
            MUTED.lerp_to_gamma(TEXT, 0.33)
        });
        let x = stereo.right();
        let position = y(value as f32);
        p.hline(
            x + 2.0..=x + if major { 5.0 } else { 3.0 },
            position,
            Stroke::new(1.0_f32, if major { ink } else { ink.gamma_multiply(0.5) }),
        );
        if major {
            p.text(
                pos2(x + 7.0, position),
                Align2::LEFT_CENTER,
                value,
                FontId::monospace(9.5),
                ink,
            );
        }
    }
    for &db in divisions.iter().filter(|&&db| db % 6 != 0) {
        let ink = palette.ink(MUTED);
        let x = stereo.right();
        let position = y(db as f32);
        p.hline(x + 2.0..=x + 5.0, position, Stroke::new(1.0_f32, ink));
        p.text(
            pos2(x + 7.0, position),
            Align2::LEFT_CENTER,
            db,
            FontId::monospace(9.5),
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
    use super::*;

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
    fn session_volume_arrow_uses_the_meter_decibel_scale() {
        let ctx = Context::default();
        let stereo = Rect::from_min_size(pos2(60.0, 25.0), vec2(22.0, 128.0));
        let mut gain = -24.0;
        let mut expected = Pos2::ZERO;
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let p = ui.painter();
                let meter = meter_rect(p, stereo_lane(stereo, true, 0));
                expected = pos2(
                    stereo.left() - 3.0,
                    p.round_to_pixel_center(meter.bottom() - meter.height() * meter_unit(gain)),
                );
                meter_gain(
                    ui,
                    stereo,
                    11.0,
                    Id::new("session-volume"),
                    &mut gain,
                    MINT,
                    "Volume",
                );
            });
        });
        assert!(output.shapes.iter().any(|shape| {
            matches!(&shape.shape, egui::Shape::Path(path)
                if path.points.len() == 3 && path.points.iter().any(|point| point.distance(expected) < 0.001))
        }));
    }

    #[test]
    fn either_stereo_meter_lane_drags_the_volume() {
        for x in [64.0, 78.0] {
            let ctx = Context::default();
            let stereo = Rect::from_min_size(pos2(60.0, 25.0), vec2(22.0, 128.0));
            let mut gain = -6.0;
            let mut frame = |events| {
                let _ = ctx.run(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            meter_gain(
                                ui,
                                stereo,
                                11.0,
                                Id::new("channel-meter"),
                                &mut gain,
                                MINT,
                                "Volume",
                            );
                        });
                    },
                );
            };
            let start = pos2(x, 54.0);
            let end = pos2(x, 89.0);
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            frame(vec![]);
            frame(vec![egui::Event::PointerMoved(start), button(start, true)]);
            frame(vec![egui::Event::PointerMoved(end)]);
            frame(vec![button(end, false)]);
            assert!((gain + 30.0).abs() < 0.1);
        }
    }

    #[test]
    fn horizontal_track_meter_lights_only_the_driven_stereo_lane() {
        for (channel, levels) in [(0, [0.25, 0.0]), (1, [0.0, 0.25])] {
            let ctx = Context::default();
            let stereo = Rect::from_min_size(pos2(30.0, 30.0), vec2(206.0, 11.0));
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    track_stereo_strips(ui.painter(), stereo, levels, false);
                });
            });
            let lit: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|shape| {
                    if let egui::Shape::Rect(rect) = &shape.shape
                        && rect.fill == MINT
                    {
                        return Some(rect.rect);
                    }
                    None
                })
                .collect();
            assert!(!lit.is_empty());
            let lane = stereo_lane(stereo, false, channel);
            assert!(
                lit.iter()
                    .all(|rect| lane.y_range().contains(rect.center().y))
            );
        }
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

pub(super) fn track_stereo_strips(p: &Painter, rect: Rect, levels: [f32; 2], vertical: bool) {
    for (channel, peak) in levels.into_iter().enumerate() {
        level_strip(p, stereo_lane(rect, vertical, channel), peak, vertical);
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
    let c = rect.center();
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
    center_icon(p, c, || match icon {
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
    });
    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .info_tip(hint)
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
