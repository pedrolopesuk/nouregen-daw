use super::*;

pub(super) const WIDTH: f32 = 78.0;

const PITCH_NAMES: [&str; 12] = [
    "C", "C♯", "D", "D♯", "E", "F", "F♯", "G", "G♯", "A", "A♯", "B",
];

pub(super) fn is_black(pitch: i16) -> bool {
    matches!(pitch % 12, 1 | 3 | 6 | 8 | 10)
}

#[derive(Clone, Copy)]
struct Key {
    pitch: i16,
    bounds: Rect,
    center_y: f32,
    black: bool,
}

pub(super) struct Keyboard {
    bounds: Rect,
    keys: Vec<Key>,
}

impl Keyboard {
    pub fn new(bounds: Rect, pitches: &[i16], folded: bool) -> Self {
        let row = bounds.height() / pitches.len() as f32;
        let centers: Vec<_> = pitches
            .iter()
            .rev()
            .enumerate()
            .map(|(i, &pitch)| (pitch, bounds.top() + (i as f32 + 0.5) * row))
            .collect();
        let mut keys = Vec::with_capacity(pitches.len());
        if folded {
            for &(pitch, y) in &centers {
                keys.push(Key {
                    pitch,
                    bounds: Rect::from_center_size(
                        pos2(bounds.center().x, y),
                        vec2(bounds.width(), row),
                    ),
                    center_y: y,
                    black: is_black(pitch),
                });
            }
        } else {
            let white: Vec<_> = centers
                .iter()
                .copied()
                .filter(|&(pitch, _)| !is_black(pitch))
                .collect();
            for (i, &(pitch, y)) in white.iter().enumerate() {
                let top = if i == 0 {
                    bounds.top()
                } else {
                    (white[i - 1].1 + y) * 0.5
                };
                let bottom = white
                    .get(i + 1)
                    .map_or(bounds.bottom(), |&(_, next)| (next + y) * 0.5);
                keys.push(Key {
                    pitch,
                    bounds: Rect::from_min_max(
                        pos2(bounds.left(), top),
                        pos2(bounds.right(), bottom),
                    ),
                    center_y: y,
                    black: false,
                });
            }
            for &(pitch, y) in &centers {
                if is_black(pitch) {
                    keys.push(Key {
                        pitch,
                        bounds: Rect::from_min_size(
                            pos2(bounds.left(), y - row * 0.48),
                            vec2(bounds.width() * 0.64, row * 0.96),
                        ),
                        center_y: y,
                        black: true,
                    });
                }
            }
        }
        Self { bounds, keys }
    }

    pub fn hit(&self, pointer: Pos2) -> Option<u8> {
        self.bounds.contains(pointer).then_some(())?;
        self.keys
            .iter()
            .rev()
            .find(|key| key.bounds.contains(pointer))
            .map(|key| key.pitch as u8)
    }

    pub fn paint(
        &self,
        p: &Painter,
        hit: Option<u8>,
        active: bool,
        drums: bool,
        scale_root: Option<u8>,
        accent: Color32,
    ) {
        let p = p.with_clip_rect(self.bounds.intersect(p.clip_rect()));
        p.rect_filled(self.bounds, 0, Color32::from_rgb(29, 31, 34));
        for key in &self.keys {
            let selected = hit == Some(key.pitch as u8);
            let t = if selected && active {
                0.72
            } else if selected {
                0.20
            } else if scale_root == Some((key.pitch % 12) as u8) {
                0.19
            } else {
                0.0
            };
            let r = key.bounds.shrink2(vec2(0.75, 0.5));
            if !r.is_positive() {
                continue;
            }
            let (lit, base, edge) = if key.black {
                (
                    Color32::from_rgb(65, 67, 70),
                    Color32::from_rgb(24, 26, 29),
                    Color32::from_rgb(16, 18, 20),
                )
            } else {
                (
                    Color32::from_rgb(229, 229, 224),
                    Color32::from_rgb(182, 184, 181),
                    Color32::from_rgb(143, 146, 144),
                )
            };
            p.rect_filled(r, 1, edge);
            let face =
                Rect::from_min_max(r.min, r.max - vec2(if key.black { 3.5 } else { 2.5 }, 1.0));
            control_skin::plate(
                &p,
                face,
                lit.lerp_to_gamma(accent, t),
                base.lerp_to_gamma(accent, t),
            );
            let label = if drums {
                match key.pitch {
                    36 => "Kick",
                    38 => "Snare",
                    42 => "Hat",
                    _ => "",
                }
            } else {
                ""
            };
            if face.height() >= 7.5 {
                let pitch_name = format!(
                    "{}{}",
                    PITCH_NAMES[key.pitch as usize % 12],
                    key.pitch / 12 - 1
                );
                let name = if !label.is_empty() {
                    label
                } else if scale_root.is_some_and(|root| i16::from(root) == key.pitch % 12)
                    || scale_root.is_none() && key.pitch % 12 == 0
                    || selected
                {
                    &pitch_name
                } else {
                    continue;
                };
                text(
                    &p,
                    pos2(face.right() - 5.0, key.center_y),
                    Align2::RIGHT_CENTER,
                    name,
                    (face.height() + 1.0).min(10.0),
                    if key.black {
                        Color32::from_gray(235)
                    } else {
                        Color32::from_rgb(38, 42, 45)
                    },
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raised_keys_take_priority_and_white_keys_have_playable_tips() {
        let bounds = Rect::from_min_size(Pos2::ZERO, vec2(WIDTH, 72.0));
        let keyboard = Keyboard::new(bounds, &[60, 61, 62, 63, 64, 65], false);
        assert_eq!(keyboard.hit(pos2(20.0, 52.0)), Some(61));
        assert_eq!(keyboard.hit(pos2(70.0, 52.0)), Some(62));
        assert_eq!(keyboard.hit(pos2(70.0, 58.0)), Some(60));
        assert_eq!(keyboard.hit(pos2(85.0, 54.0)), None);
        let folded = Keyboard::new(bounds, &[36, 42], true);
        assert_eq!(folded.hit(pos2(70.0, 12.0)), Some(42));
    }
}
