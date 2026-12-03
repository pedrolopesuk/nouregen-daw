use super::*;

// Lighting is baked into high-resolution orthographic textures. Index marks stay
// vector so they rotate with the control while the light stays fixed.
fn texture(ctx: &Context, knob: bool) -> egui::TextureHandle {
    let name = if knob {
        "hardware-knob"
    } else {
        "hardware-fader"
    };
    let id = egui::Id::new(name);
    if let Some(handle) = ctx.data(|data| data.get_temp::<egui::TextureHandle>(id)) {
        return handle;
    }
    let size = if knob { [384, 384] } else { [384, 234] };
    let shade = if knob { knob_texel } else { fader_texel };
    let image = egui::ColorImage::new(
        size,
        (0..size[1])
            .flat_map(|y| {
                (0..size[0]).map(move |x| {
                    shade(
                        2.0 * (x as f32 + 0.5) / size[0] as f32 - 1.0,
                        2.0 * (y as f32 + 0.5) / size[1] as f32 - 1.0,
                    )
                })
            })
            .collect(),
    );
    let filtering =
        egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear));
    let handle = ctx.load_texture(name, image, filtering);
    ctx.data_mut(|data| data.insert_temp(id, handle.clone()));
    handle
}

fn metal(tone: f32, warmth: f32, alpha: f32) -> Color32 {
    let channel = |value: f32| value.clamp(0.0, 255.0).round() as u8;
    Color32::from_rgba_unmultiplied(
        channel(tone + warmth),
        channel(tone + warmth * 0.2),
        channel(tone - warmth * 0.7),
        channel(alpha.clamp(0.0, 1.0) * 255.0),
    )
}

fn knob_texel(x: f32, y: f32) -> Color32 {
    let radius = x.hypot(y);
    let angle = y.atan2(x);
    let key = (angle + 2.2).cos();
    let shade = 0.5 + 0.5 * key;
    let cap_y = y + 0.055;
    let cap = x.hypot(cap_y);
    let grip = (cap_y.atan2(x) * 28.0).cos();
    let skirt = 0.724 + grip * 0.013;
    let tone = if cap < 0.541 {
        // Fine concentric cuts in the broad, dark anodized crown.
        let tooling = (cap * 490.0).sin() * (cap * 52.0).sin() * 2.7;
        51.0 - 20.0 * cap_y - 6.0 * x + tooling
    } else if cap < 0.594 {
        38.0 + shade.powi(5) * 47.0
    } else if cap < skirt {
        29.0 + shade * 19.0 + grip * 8.0 + shade.powi(7) * 8.0
    } else if radius < 0.765 {
        22.0 + shade * 9.0
    } else if radius < 0.803 {
        53.0 + shade * 95.0 + shade.powi(16) * 43.0
    } else if radius < 0.850 {
        75.0 + shade.powi(3) * 51.0
    } else if radius < 0.884 {
        26.0 + (1.0 - shade) * 15.0
    } else {
        let shadow = x.hypot((y - 0.078) * 1.015);
        return metal(
            9.0,
            0.0,
            ((1.015 - shadow) / 0.14).clamp(0.0, 1.0).powi(2) * 0.65,
        );
    };
    metal(tone, if radius > 0.765 { 4.2 } else { 0.4 }, 1.0)
}

fn rounded_rect_distance(x: f32, y: f32, half: Vec2, radius: f32) -> f32 {
    let q = vec2(x.abs(), y.abs()) - half + Vec2::splat(radius);
    q.max(Vec2::ZERO).length() + q.x.max(q.y).min(0.0) - radius
}

fn fader_texel(x: f32, y: f32) -> Color32 {
    let x = x * 1.6;
    let body = rounded_rect_distance(x, y, vec2(1.40, 0.72), 0.19);
    let shadow = rounded_rect_distance(x - 0.02, y - 0.13, vec2(1.42, 0.72), 0.20);
    let shadow_alpha = (1.0 - shadow.max(0.0) / 0.21).clamp(0.0, 1.0).powi(2) * 0.7;
    let coverage = (0.5 - body / 0.016).clamp(0.0, 1.0);
    if coverage == 0.0 {
        return metal(8.0, 0.0, shadow_alpha);
    }

    let inset = rounded_rect_distance(x, y + 0.07, vec2(1.27, 0.53), 0.13);
    let face = (0.5 - inset / 0.025).clamp(0.0, 1.0);
    let base = if y < -0.45 {
        115.0 + (1.0 - ((y + 0.65) / 0.07).abs()).max(0.0) * 65.0
    } else {
        52.0 + (1.0 - ((y - 0.57) / 0.075).abs()).max(0.0) * 38.0
    };
    // Two lit shoulders frame a satin concave grip. The dark witness mark
    // stays on the exact center of travel.
    let shoulder = |center: f32, spread: f32| (-((y - center) / spread).powi(2)).exp();
    let brushed = (y * 323.0).sin() * 1.6 + (y * 237.0 + x * 0.5).sin() * 0.8;
    let finger_rest = 152.0 + 68.0 * shoulder(-0.49, 0.11) + 55.0 * shoulder(0.39, 0.095)
        - 22.0 * shoulder(-0.22, 0.105)
        - 12.0 * x
        + brushed;
    let groove = (1.0 - (y.abs() - 0.046).max(0.0) / 0.024).clamp(0.0, 1.0);
    let index = groove * ((1.12 - x.abs()) / 0.04).clamp(0.0, 1.0);
    let face_tone = finger_rest * (1.0 - index) + 39.0 * index;
    let tone = base * (1.0 - face) + face_tone * face;
    metal(tone, 4.0, coverage + shadow_alpha * (1.0 - coverage))
}

pub(super) fn knob(p: &Painter, center: Pos2, scale: f32, angle: f32, ink: Color32, focus: bool) {
    let tex = texture(p.ctx(), true);
    p.image(
        tex.id(),
        Rect::from_center_size(center, Vec2::splat(37.5 * scale)),
        Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
        Color32::WHITE,
    );
    let direction = vec2(angle.cos(), angle.sin()) * scale;
    let crown = center - vec2(0.0, scale);
    let mark = [crown + direction * 3.9, crown + direction * 10.0];
    p.line_segment(
        mark,
        Stroke::new((3.75 * scale).max(2.0), Color32::from_gray(19)),
    );
    p.line_segment(
        mark,
        Stroke::new((2.05 * scale).max(1.35), Color32::from_rgb(245, 223, 170)),
    );
    if focus {
        p.circle_stroke(center, 17.1 * scale, Stroke::new(1.1_f32, ink));
    }
}

pub(super) fn fader(p: &Painter, center: Pos2, size: Vec2, vertical: bool) {
    let tex = texture(p.ctx(), false);
    let rect = Rect::from_center_size(center, size);
    let mut mesh = egui::Mesh::with_texture(tex.id());
    let corners = [
        rect.left_top(),
        rect.right_top(),
        rect.left_bottom(),
        rect.right_bottom(),
    ];
    let uv = if vertical {
        [
            pos2(0.0, 0.0),
            pos2(1.0, 0.0),
            pos2(0.0, 1.0),
            pos2(1.0, 1.0),
        ]
    } else {
        [
            pos2(0.0, 1.0),
            pos2(0.0, 0.0),
            pos2(1.0, 1.0),
            pos2(1.0, 0.0),
        ]
    };
    for (pos, uv) in corners.into_iter().zip(uv) {
        mesh.vertices.push(egui::epaint::Vertex {
            pos,
            uv,
            color: Color32::WHITE,
        });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(2, 1, 3);
    p.add(egui::Shape::mesh(mesh));
}
