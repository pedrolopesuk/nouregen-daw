use super::*;

#[derive(Clone, Copy)]
pub(super) enum Icon {
    Add,
    Split,
    Loop,
    Marker,
    Automation,
    Follow,
    Overview,
    Grid,
    Filter,
    Tag,
    Left,
    Right,
    Close,
    Core,
    Keys,
    Wave,
    Notes,
    Plug,
    Clock,
    Folder,
    Bookmark,
    Play,
    Stop,
    Settings,
    Window,
    More,
    Pencil,
    Velocity,
    Fit,
    Fold,
    Headphones,
    Info,
    Dot,
}

pub(super) const BUTTON_SIZE: Vec2 = Vec2::new(27.0, CONTROL_HEIGHT);

pub(super) fn button(ui: &mut Ui, icon: Icon, active: bool, enabled: bool, hint: &str) -> Response {
    let (r, _) = ui.allocate_exact_size(BUTTON_SIZE, Sense::hover());
    let response = ui.interact(
        r,
        ui.auto_id_with("icon"),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, hint));
    let palette = control_skin::palette(ui.ctx());
    let face = if active {
        palette.selected()
    } else if enabled && response.hovered() {
        palette.shell.gamma_multiply(1.18)
    } else {
        palette.shell
    };
    ui.painter().rect(
        r,
        CONTROL_RADIUS,
        face,
        Stroke::new(
            1.0_f32,
            if active || response.has_focus() {
                palette.focus_border()
            } else {
                palette.control_border()
            },
        ),
        StrokeKind::Inside,
    );
    paint(
        ui.painter(),
        r.center(),
        icon,
        if !enabled {
            MUTED.gamma_multiply(0.53)
        } else {
            TEXT
        },
    );
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    let title = match icon {
        Icon::Add => "Add",
        Icon::Split => "Split",
        Icon::Loop => "Loop",
        Icon::Marker => "Locator",
        Icon::Automation => "Automation",
        Icon::Follow => "Follow",
        Icon::Overview => "Overview",
        Icon::Grid => "Grid",
        Icon::Filter => "Filter",
        Icon::Tag => "Label",
        Icon::Left => "Previous",
        Icon::Right => "Next",
        Icon::Close => "Close",
        Icon::Core => "Core Library",
        Icon::Keys => "Instrument",
        Icon::Wave => "Audio",
        Icon::Notes => "MIDI Notes",
        Icon::Plug => "Plug-ins",
        Icon::Clock => "Time",
        Icon::Folder => "Folder",
        Icon::Bookmark => "Bookmark",
        Icon::Play => "Play",
        Icon::Stop => "Stop",
        Icon::Settings => "Settings",
        Icon::Window => "Open Window",
        Icon::More => "More Options",
        Icon::Pencil => "Draw",
        Icon::Velocity => "Velocity",
        Icon::Fit => "Fit",
        Icon::Fold => "Fold",
        Icon::Headphones => "Audition",
        Icon::Info => "Device Information",
        Icon::Dot => "Record",
    };
    let (name, description) = hint.split_once(" · ").unwrap_or((title, hint));
    response.control_info(name, description)
}

pub(super) fn paint(p: &Painter, center: Pos2, icon: Icon, ink: Color32) {
    center_icon(p, center, || paint_paths(p, center, icon, ink));
}

fn paint_paths(p: &Painter, center: Pos2, icon: Icon, ink: Color32) {
    let ink = control_skin::palette(p.ctx()).ink(ink);
    let c = center;
    let stroke = Stroke::new(1.35_f32, ink);
    let point = |x, y| c + vec2(x, y);
    let line = |x1, y1, x2, y2| p.line_segment([point(x1, y1), point(x2, y2)], stroke);
    let path = |points: &[(f32, f32)]| {
        p.add(egui::Shape::line(
            points.iter().map(|&(x, y)| point(x, y)).collect(),
            stroke,
        ))
    };
    let rect = |x, y, w, h| {
        p.rect_stroke(
            Rect::from_min_size(point(x, y), vec2(w, h)),
            1,
            stroke,
            StrokeKind::Inside,
        )
    };
    match icon {
        Icon::Add => {
            line(-5.0, 0.0, 5.0, 0.0);
            line(0.0, -5.0, 0.0, 5.0);
        }
        Icon::Split => {
            rect(-7.0, -4.0, 5.0, 8.0);
            rect(2.0, -4.0, 5.0, 8.0);
            line(0.0, -7.0, 0.0, 7.0);
        }
        Icon::Loop => {
            path(&[
                (-5.0, 2.0),
                (-5.0, -3.0),
                (5.0, -3.0),
                (5.0, 2.0),
                (1.0, 2.0),
            ]);
            path(&[(2.5, 0.0), (0.0, 2.0), (2.5, 4.0)]);
        }
        Icon::Marker => {
            line(-5.0, -6.0, -5.0, 6.0);
            path(&[
                (-5.0, -5.0),
                (4.0, -5.0),
                (1.0, -2.0),
                (4.0, 1.0),
                (-5.0, 1.0),
            ]);
        }
        Icon::Automation => {
            path(&[(-6.0, 4.0), (-1.0, 1.0), (2.0, 2.0), (6.0, -5.0)]);
            for (x, y) in [(-6.0, 4.0), (-1.0, 1.0), (2.0, 2.0), (6.0, -5.0)] {
                p.circle_filled(point(x, y), 1.55, ink);
            }
        }
        Icon::Follow => {
            line(-6.0, -5.0, -6.0, 5.0);
            line(-3.0, 0.0, 6.0, 0.0);
            path(&[(2.0, -4.0), (6.0, 0.0), (2.0, 4.0)]);
        }
        Icon::Overview => {
            rect(-7.0, -5.0, 14.0, 10.0);
            line(-4.5, -2.0, 2.0, -2.0);
            line(-1.0, 1.0, 5.0, 1.0);
        }
        Icon::Grid => {
            rect(-6.0, -6.0, 12.0, 12.0);
            line(-2.0, -5.0, -2.0, 5.0);
            line(2.0, -5.0, 2.0, 5.0);
            line(-5.0, -2.0, 5.0, -2.0);
            line(-5.0, 2.0, 5.0, 2.0);
        }
        Icon::Filter => {
            path(&[
                (-6.0, -5.0),
                (6.0, -5.0),
                (2.0, 0.0),
                (2.0, 4.0),
                (-1.0, 6.0),
                (-1.0, 0.0),
                (-6.0, -5.0),
            ]);
        }
        Icon::Tag => {
            path(&[
                (-6.0, -5.0),
                (1.0, -5.0),
                (6.0, 0.0),
                (1.0, 5.0),
                (-6.0, -2.0),
                (-6.0, -5.0),
            ]);
            p.circle_filled(point(-3.5, -2.5), 1.0, ink);
        }
        Icon::Left => {
            path(&[(2.0, -4.0), (-2.0, 0.0), (2.0, 4.0)]);
        }
        Icon::Right => {
            path(&[(-2.0, -4.0), (2.0, 0.0), (-2.0, 4.0)]);
        }
        Icon::Close => {
            line(-4.0, -4.0, 4.0, 4.0);
            line(-4.0, 4.0, 4.0, -4.0);
        }
        Icon::Core => {
            rect(-6.0, -3.0, 12.0, 8.0);
            rect(-7.0, -6.0, 14.0, 3.0);
            line(-2.0, 0.0, 2.0, 0.0);
        }
        Icon::Keys => {
            rect(-7.0, -5.0, 14.0, 10.0);
            line(-2.0, -4.0, -2.0, 4.0);
            line(2.0, -4.0, 2.0, 4.0);
        }
        Icon::Wave => {
            path(&[
                (-7.0, 0.0),
                (-5.0, 0.0),
                (-3.0, -5.0),
                (0.0, 5.0),
                (3.0, -4.0),
                (5.0, 0.0),
                (7.0, 0.0),
            ]);
        }
        Icon::Notes => {
            path(&[(-3.0, 3.0), (-3.0, -4.0), (4.0, -6.0), (4.0, 1.0)]);
            p.circle_filled(point(-4.5, 3.0), 1.6, ink);
            p.circle_filled(point(2.5, 1.0), 1.6, ink);
        }
        Icon::Plug => {
            path(&[
                (-4.0, -2.0),
                (4.0, -2.0),
                (4.0, 2.0),
                (1.0, 5.0),
                (-1.0, 5.0),
                (-4.0, 2.0),
                (-4.0, -2.0),
            ]);
            line(-2.0, -6.0, -2.0, -2.0);
            line(2.0, -6.0, 2.0, -2.0);
            line(0.0, 5.0, 0.0, 7.0);
        }
        Icon::Clock => {
            p.circle_stroke(c, 6.0, stroke);
            path(&[(0.0, -3.5), (0.0, 0.0), (2.5, 1.5)]);
        }
        Icon::Folder => {
            path(&[
                (-7.0, 5.0),
                (-7.0, -4.0),
                (-2.0, -4.0),
                (0.0, -2.0),
                (7.0, -2.0),
                (7.0, 5.0),
                (-7.0, 5.0),
            ]);
        }
        Icon::Bookmark => {
            path(&[
                (-4.0, 6.0),
                (-4.0, -6.0),
                (4.0, -6.0),
                (4.0, 6.0),
                (0.0, 2.0),
                (-4.0, 6.0),
            ]);
        }
        Icon::Play => {
            p.add(egui::Shape::convex_polygon(
                vec![point(-4.0, -5.0), point(5.0, 0.0), point(-4.0, 5.0)],
                ink,
                Stroke::NONE,
            ));
        }
        Icon::Stop => {
            p.rect_filled(Rect::from_center_size(c, vec2(9.0, 9.0)), 1, ink);
        }
        Icon::Settings => {
            for (y, x) in [(-4.0, -2.0), (0.0, 2.0), (4.0, -1.0)] {
                line(-6.0, y, 6.0, y);
                line(x, y - 2.0, x, y + 2.0);
            }
        }
        Icon::Window => {
            path(&[(-1.0, -5.0), (6.0, -5.0), (6.0, 2.0)]);
            line(-2.0, 3.0, 6.0, -5.0);
            path(&[(2.0, 6.0), (-6.0, 6.0), (-6.0, -2.0), (-3.0, -2.0)]);
        }
        Icon::More => {
            for x in [-4.0, 0.0, 4.0] {
                p.circle_filled(point(x, 0.0), 1.25, ink);
            }
        }
        Icon::Pencil => {
            path(&[
                (-6.0, 5.0),
                (-4.9, 1.0),
                (3.5, -6.0),
                (6.0, -3.0),
                (-2.1, 4.1),
                (-6.0, 5.0),
            ]);
            line(2.0, -4.6, 4.4, -1.8);
        }
        Icon::Velocity => {
            line(-6.0, 5.0, 6.0, 5.0);
            for (x, y) in [(-4.0, 0.0), (0.0, -5.0), (4.0, -2.0)] {
                line(x, y, x, 5.0);
                p.circle_filled(point(x, y), 1.3, ink);
            }
        }
        Icon::Fit => {
            line(-6.0, -5.0, -6.0, 5.0);
            line(6.0, -5.0, 6.0, 5.0);
            line(-4.0, 0.0, 4.0, 0.0);
            path(&[(-2.0, -2.5), (-4.5, 0.0), (-2.0, 2.5)]);
            path(&[(2.0, -2.5), (4.5, 0.0), (2.0, 2.5)]);
        }
        Icon::Fold => {
            line(-6.0, -5.5, 6.0, -5.5);
            line(-6.0, 5.5, 6.0, 5.5);
            path(&[(-2.5, -3.5), (0.0, -1.0), (2.5, -3.5)]);
            path(&[(-2.5, 3.5), (0.0, 1.0), (2.5, 3.5)]);
        }
        Icon::Headphones => {
            path(&[
                (-6.0, 2.0),
                (-6.0, -1.6),
                (-4.8, -4.0),
                (-2.0, -5.9),
                (2.0, -5.9),
                (4.8, -4.0),
                (6.0, -1.6),
                (6.0, 2.0),
            ]);
            rect(-6.0, 0.0, 3.2, 5.5);
            rect(2.8, 0.0, 3.2, 5.5);
        }
        Icon::Info => {
            p.circle_stroke(c, 6.0, stroke);
            p.circle_filled(point(0.0, -2.7), 0.85, ink);
            line(0.0, -0.3, 0.0, 3.1);
        }
        Icon::Dot => {
            p.circle_filled(c, 3.3, ink);
        }
    }
}
