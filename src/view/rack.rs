use super::*;

pub(super) const TALL: f32 = 184.0;
pub(super) const HEADER: f32 = 31.0;
pub(super) const GAP: f32 = 7.0;
const CARD_RADIUS: u8 = 5;

#[derive(Clone, Copy)]
pub(super) enum Width {
    Utility,
    Narrow,
    Standard,
    Wide,
}

impl Width {
    pub fn points(self) -> f32 {
        match self {
            Self::Utility => 112.0,
            Self::Narrow => 172.0,
            Self::Standard => 248.0,
            Self::Wide => 316.0,
        }
    }
}

pub(super) fn card(
    ui: &mut Ui,
    id: impl std::hash::Hash,
    size: Width,
    contents: impl FnOnce(&mut Ui, Rect),
) -> Rect {
    let height = ui.available_height();
    let (card, response) = ui.allocate_exact_size(vec2(size.points(), height), Sense::hover());
    let p = ui.painter();
    let palette = control_skin::palette(ui.ctx());
    let header = Rect::from_min_size(card.min, vec2(card.width(), HEADER));
    let hover =
        ui.ctx()
            .animate_bool_with_time(response.id.with("card-hover"), response.hovered(), 0.10);
    p.rect_filled(card, CARD_RADIUS, palette.panel);
    p.rect_filled(
        header,
        egui::CornerRadius {
            nw: CARD_RADIUS,
            ne: CARD_RADIUS,
            sw: 0,
            se: 0,
        },
        palette
            .shell
            .lerp_to_gamma(palette.shell.gamma_multiply(1.14), hover),
    );
    if palette.alloy {
        let face = card.shrink(2.0);
        control_skin::plate(
            p,
            face,
            palette.shell.lerp_to_gamma(Color32::from_gray(168), 0.20),
            palette.panel.gamma_multiply(0.85),
        );
        p.hline(
            face.x_range(),
            face.top(),
            Stroke::new(1.0_f32, Color32::from_rgb(110, 128, 136)),
        );
        p.hline(
            face.x_range(),
            face.bottom(),
            Stroke::new(1.0_f32, palette.recess()),
        );
    } else if control_skin::photographic(ui.ctx()) {
        let rect = card.shrink(1.5);
        let mut face = egui::Mesh::default();
        face.colored_vertex(rect.left_top(), Color32::from_white_alpha(19));
        face.colored_vertex(rect.right_top(), Color32::from_white_alpha(10));
        face.colored_vertex(rect.left_bottom(), Color32::from_black_alpha(24));
        face.colored_vertex(rect.right_bottom(), Color32::from_black_alpha(37));
        face.add_triangle(0, 1, 2);
        face.add_triangle(2, 1, 3);
        p.add(egui::Shape::mesh(face));
        for x in [rect.left() + 5.5, rect.right() - 5.5] {
            let at = pos2(x, rect.bottom() - 5.5);
            p.circle(at, 2.3, Color32::from_gray(97), Stroke::new(0.6_f32, WELL));
            p.line_segment(
                [at - vec2(1.05, 0.75), at + vec2(1.05, 0.75)],
                Stroke::new(0.7_f32, WELL),
            );
        }
    }
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(id)
            .max_rect(card.shrink2(vec2(7.0, (HEADER - CONTROL_HEIGHT) * 0.5)))
            .layout(Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(card.intersect(ui.clip_rect()));
    child.spacing_mut().item_spacing = vec2(4.0, 4.0);
    contents(&mut child, card);
    round_content(ui.painter(), card, CARD_RADIUS, palette.canvas);
    ui.painter().rect_stroke(
        card,
        CARD_RADIUS,
        Stroke::new(1.0_f32, LINE.lerp_to_gamma(EDGE, hover)),
        StrokeKind::Inside,
    );
    card
}

pub(super) fn title(ui: &mut Ui, card: Rect, name: &str) -> Response {
    let (row, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), CONTROL_HEIGHT), Sense::hover());
    text(
        ui.painter(),
        pos2(card.center().x, row.center().y),
        Align2::CENTER_CENTER,
        name,
        12.0,
        TEXT,
    );
    response
}
