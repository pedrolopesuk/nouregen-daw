use super::*;
use crate::arranger::{
    self, Drag, DragKind, Edge, FadeControl, FadeEdit, Grid, Point, Preview, Span, overlap,
};
use crate::project::{Breakpoint, MIN_BEATS, Parameter, envelope};
use egui::emath::GuiRounding;
use egui::{CursorIcon, Modifiers, PointerButton, UiBuilder, Vec2};

const ROW: f32 = arranger::ROW_HEIGHT;
const MIN_ROW: f32 = arranger::FOLDED_ROW_HEIGHT;
const MAX_ROW: f32 = 260.0;
const RULER: f32 = 39.0;
const OVERVIEW_HEIGHT: f32 = 24.0;
const LOOP_TOP: f32 = 15.0;
const LOOP_HEIGHT: f32 = 11.0;
const SCROLLBAR: f32 = 7.0;
const MIN_CLIP: f64 = 0.015625;
const ENVELOPE: Color32 = Color32::from_rgb(238, 139, 157);
const CURSOR: Color32 = Color32::from_rgb(239, 198, 137);
const MIX_BUTTON_HEIGHT: f32 = 23.0;
const MIX_KNOB_DIAMETER: f32 = 33.0;
const MIX_KNOB_WITH_LABEL: f32 = 46.0;

fn paint_time_grid(p: &Painter, g: &Geometry, bounds: Rect, step: f64, contrast: f32) {
    let palette = control_skin::palette(p.ctx());
    let visible_end = g.beat(bounds.right()).min(MAX_BEAT);
    let band = step.max(4.0);
    let first_band = (g.origin / band).floor() as usize;
    let last_band = (visible_end / band).ceil() as usize;
    for bar in ((first_band | 1)..last_band).step_by(2) {
        let start = g.edge_x(p, bar as f64 * band).max(bounds.left());
        let end = g.edge_x(p, (bar + 1) as f64 * band).min(bounds.right());
        p.rect_filled(
            Rect::from_min_max(pos2(start, bounds.top()), pos2(end, bounds.bottom())),
            0,
            palette.grid_ink(4),
        );
    }
    let pixel = 1.0 / p.pixels_per_point();
    let first_tick = ((g.origin / step).ceil() as usize).max(1);
    for tick in first_tick..=(visible_end / step).floor() as usize {
        let beat = tick as f64 * step;
        let alpha = if beat % 4.0 == 0.0 {
            26.0
        } else if beat.fract() == 0.0 {
            16.0
        } else {
            9.0
        };
        let x = g.edge_x(p, beat) + pixel * 0.5;
        p.vline(
            x,
            bounds.y_range(),
            Stroke::new(pixel, palette.grid_ink((alpha * contrast).round() as u8)),
        );
    }
}

struct Geometry {
    body: Rect,
    timeline: Rect,
    ruler: Rect,
    overview: Option<Rect>,
    rows: Vec<Rect>,
    master: Rect,
    reference: Option<Rect>,
    max_y: f32,
    limit: f64,
    origin: f64,
    zoom: f32,
}

impl Geometry {
    fn master_timeline(&self) -> Rect {
        Rect::from_min_max(
            self.master.min,
            pos2(self.timeline.right(), self.master.bottom()),
        )
    }

    fn reference_timeline(&self) -> Option<Rect> {
        self.reference
            .map(|row| Rect::from_min_max(row.min, pos2(self.timeline.right(), row.bottom())))
    }

    fn channel_row(&self, track: usize) -> Rect {
        if track == MASTER_CHANNEL {
            self.master
        } else {
            self.rows[track]
        }
    }

    fn x(&self, beat: f64) -> f32 {
        self.timeline.left() + ((beat - self.origin) as f32) * self.zoom
    }
    fn pixel_x(&self, p: &Painter, beat: f64) -> f32 {
        p.round_to_pixel_center(self.x(beat))
    }
    fn edge_x(&self, p: &Painter, beat: f64) -> f32 {
        self.x(beat).round_to_pixels(p.pixels_per_point())
    }
    fn beat(&self, x: f32) -> f64 {
        self.origin + f64::from((x - self.timeline.left()) / self.zoom)
    }
    fn row(&self, y: f32) -> Option<usize> {
        self.rows
            .iter()
            .position(|r| y >= r.top() && y < r.bottom())
    }
    fn nearest_row(&self, y: f32) -> Option<usize> {
        self.row(y).or_else(|| {
            self.rows
                .first()
                .map(|r| if y < r.top() { 0 } else { self.rows.len() - 1 })
        })
    }
    fn rect(&self, track: usize, start: f64, end: f64) -> Rect {
        let r = self.rows[track];
        Rect::from_min_max(pos2(self.x(start), r.top()), pos2(self.x(end), r.bottom()))
    }

    fn paint_clip_rect(&self, p: &Painter, row: Rect, start: f64, end: f64) -> Rect {
        let density = p.pixels_per_point();
        Rect::from_min_max(
            pos2(self.edge_x(p, start), row.top().round_to_pixels(density)),
            pos2(self.edge_x(p, end), row.bottom().round_to_pixels(density)),
        )
    }
    fn locator_rect(&self, beat: f64, name: &str) -> Rect {
        Rect::from_min_size(
            pos2(
                self.x(beat),
                self.ruler.top() + LOOP_TOP + LOOP_HEIGHT + 1.0,
            ),
            vec2(locator_width(name), 11.0),
        )
    }

    fn playhead_rect(&self, x: f32) -> Rect {
        let x = x.clamp(self.ruler.left() + 4.0, self.ruler.right() - 4.0);
        Rect::from_center_size(pos2(x, self.ruler.top() + 5.0), vec2(8.0, 7.0))
    }

    fn loop_hit(&self, p: Pos2, start: f64, end: f64) -> bool {
        let top = self.ruler.top() + LOOP_TOP;
        (top..top + LOOP_HEIGHT).contains(&p.y)
            && (self.x(start) - 6.0..=self.x(end) + 6.0).contains(&p.x)
    }
}

#[derive(Clone, Copy)]
enum Hit {
    Blank,
    Body(usize),
    Title(usize),
    Trim(usize, Edge),
    Fade(usize, Edge, FadeControl),
}

impl Workstation {
    pub(super) fn arrangement(&mut self, ui: &mut Ui) {
        let (surface, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
        self.arrange.heights.resize(self.project.tracks.len(), ROW);
        self.arrange
            .parameters
            .resize(self.project.tracks.len(), Parameter::Gain);
        let mut geometry = self.arrange_geometry(surface);
        self.arrange_navigation(ui, &geometry);
        geometry = self.arrange_geometry(surface);
        if ui.input(|input| input.pointer.primary_pressed())
            && ui
                .input(|input| input.pointer.interact_pos())
                .is_some_and(|pointer| {
                    surface.contains(pointer)
                        && !geometry
                            .reference
                            .is_some_and(|lane| lane.contains(pointer))
                })
        {
            self.reference_focused = false;
            self.reference_selected = None;
        }
        self.arrange_input(ui, &geometry);
        self.arrange.heights.resize(self.project.tracks.len(), ROW);
        self.arrange
            .parameters
            .resize(self.project.tracks.len(), Parameter::Gain);
        geometry = self.arrange_geometry(surface);
        let (files, pointer) = ui.input(|i| {
            (
                i.raw
                    .dropped_files
                    .iter()
                    .filter_map(|f| f.path.clone())
                    .collect::<Vec<_>>(),
                i.pointer.hover_pos(),
            )
        });
        if !files.is_empty() {
            if let Some(pos) =
                pointer.filter(|pos| geometry.reference.is_some_and(|lane| lane.contains(*pos)))
            {
                let mut beat = self.arrange_snap(geometry.beat(pos.x), false, None);
                let mut imported = false;
                for path in files.iter().filter(|path| {
                    path.extension()
                        .and_then(|ext| ext.to_str())
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("wav"))
                }) {
                    if let Some(end) = self.load_reference(path, beat) {
                        beat = end;
                    }
                    imported = true;
                }
                if !imported {
                    self.status = "The reference lane accepts WAV files".into();
                }
            } else {
                let point = pointer
                    .filter(|pos| geometry.timeline.contains(*pos))
                    .map(|pos| {
                        let track = geometry.row(pos.y).unwrap_or(self.project.tracks.len());
                        let beat = self.arrange_snap(
                            geometry.beat(pos.x),
                            false,
                            (track < self.project.tracks.len()).then_some(track),
                        );
                        Point { track, beat }
                    });
                self.import_arrangement_drop(files, point);
            }
            self.arrange.heights.resize(self.project.tracks.len(), ROW);
            self.arrange
                .parameters
                .resize(self.project.tracks.len(), Parameter::Gain);
            geometry = self.arrange_geometry(surface);
        }
        self.arrange_paint(ui, &geometry);
        self.arrange_scrollbar(ui, &geometry);
    }

    pub(super) fn arrange_view_menu(&mut self, ui: &mut Ui) {
        if text_button(ui, "Fit song width  ·  W").clicked() {
            self.arrange_fit(None);
            ui.close();
        }
        if ui
            .checkbox(&mut self.arrange.fit_height, "Fit track heights  ·  H")
            .changed()
        {
            self.arrange.y = 0.0;
            ui.close();
        }
        if ui
            .checkbox(&mut self.arrange.overview, "Show song overview")
            .changed()
        {
            ui.close();
        }
        ui.menu_button(self.arrange_grid_status(), |ui| self.grid_menu(ui));
    }

    fn arrange_locator_at_cursor(&mut self) {
        let beat = if self.playing() {
            self.beat()
        } else {
            self.arrange.cursor.beat
        };
        self.arrange_add_locator(self.arrange_snap(beat, false, None));
    }

    pub(super) fn grid_menu(&mut self, ui: &mut Ui) {
        ui.checkbox(&mut self.arrange.triplets, "Triplets");
        ui.separator();
        for grid in [
            Grid::Adaptive,
            Grid::Fixed(4.0),
            Grid::Fixed(2.0),
            Grid::Fixed(1.0),
            Grid::Fixed(0.5),
            Grid::Fixed(0.25),
            Grid::Fixed(0.125),
            Grid::Fixed(0.0625),
            Grid::Off,
        ] {
            if ui
                .selectable_value(&mut self.arrange.grid, grid, grid.label())
                .clicked()
            {
                ui.close();
            }
        }
    }

    fn arrange_geometry(&mut self, surface: Rect) -> Geometry {
        let top = surface.top()
            + RULER
            + if self.arrange.overview {
                OVERVIEW_HEIGHT
            } else {
                0.0
            };
        let right = surface.right();
        let track_count = self.arrange.heights.len();
        let bottom = surface.bottom().max(top + MIN_ROW);
        let reference_height = if self.reference_visible {
            (bottom - top - 2.0 * MIN_ROW).clamp(0.0, 76.0)
        } else {
            0.0
        };
        let mix_bottom = bottom - reference_height;
        let reference = (reference_height >= 25.0)
            .then(|| Rect::from_min_max(pos2(surface.left(), mix_bottom), pos2(right, bottom)));
        let mix_bottom = if reference.is_some() {
            mix_bottom
        } else {
            bottom
        };
        let mix_height = mix_bottom - top;
        let fit = (mix_height / (track_count + 1) as f32).clamp(MIN_ROW, MAX_ROW);
        let master_height = if self.arrange.fit_height {
            fit
        } else {
            self.arrange.master_height
        };
        let body_bottom = mix_bottom
            - master_height
                .min((mix_height - if track_count > 0 { MIN_ROW } else { 0.0 }).max(MIN_ROW));
        let body = Rect::from_min_max(pos2(surface.left(), top), pos2(right, body_bottom.max(top)));
        let master = Rect::from_min_max(body.left_bottom(), pos2(right, mix_bottom));
        let timeline = Rect::from_min_max(body.min, body.max - vec2(HEAD, 0.0));
        let ruler = Rect::from_min_max(
            pos2(timeline.left(), body.top() - RULER),
            pos2(timeline.right(), body.top()),
        );
        let overview = self.arrange.overview.then(|| {
            Rect::from_min_max(
                pos2(timeline.left() + 4.0, surface.top() + 4.0),
                pos2(timeline.right() - 4.0, ruler.top() - 2.0),
            )
        });
        let heights = self
            .arrange
            .heights
            .iter()
            .map(|&h| if self.arrange.fit_height { fit } else { h });
        let max_y = (heights.clone().sum::<f32>() - body.height()).max(0.0);
        if let Some(track) = self.arrange.reveal_track.take() {
            let top: f32 = heights.clone().take(track).sum();
            let bottom = top + heights.clone().nth(track).unwrap_or(0.0);
            if top < self.arrange.y {
                self.arrange.y = top;
            }
            if bottom > self.arrange.y + body.height() {
                self.arrange.y = bottom - body.height();
            }
        }
        self.arrange.y = self.arrange.y.clamp(0.0, max_y);
        self.arrange.width = timeline.width().max(1.0);
        let visible = f64::from(self.arrange.width / self.zoom);
        let markers = self
            .project
            .locators
            .iter()
            .map(|loc| loc.beat)
            .fold(0.0, f64::max);
        let limit = self
            .project
            .end()
            .max(self.project.reference.end(self.project.tempo))
            .max(markers)
            .max(self.project.loop_end)
            .max(32.0)
            .max(self.arrange.cursor.beat)
            .max(self.beat());
        let end = (limit + 32.0_f64.max(visible * 0.5)).min(MAX_BEAT);
        self.origin = self.origin.clamp(0.0, (MAX_BEAT - visible).max(0.0));
        let mut y = body.top() - self.arrange.y;
        let rows = heights
            .map(|h| {
                let row = Rect::from_min_size(pos2(body.left(), y), vec2(body.width(), h));
                y += h;
                row
            })
            .collect();
        Geometry {
            body,
            timeline,
            ruler,
            overview,
            rows,
            master,
            reference,
            max_y,
            limit: end,
            origin: self.origin,
            zoom: self.zoom,
        }
    }

    fn arrange_navigation(&mut self, ui: &Ui, g: &Geometry) {
        let (pointer, scroll, modifiers, dt) = ui.input(|i| {
            (
                i.pointer.hover_pos(),
                i.raw_scroll_delta,
                i.modifiers,
                i.stable_dt,
            )
        });
        if let Some(p) = pointer
            && (g.body.contains(p) || g.master.contains(p) || g.ruler.contains(p))
            && scroll != Vec2::ZERO
            && !egui::Popup::is_any_open(ui.ctx())
        {
            if modifiers.command {
                self.arrange_zoom(
                    (scroll.y * 0.0038).exp(),
                    (p.x - g.timeline.left()).clamp(0.0, self.arrange.width),
                );
            } else if modifiers.alt {
                if g.master.contains(p) {
                    self.arrange.fit_height = false;
                    self.arrange_set_master_height(
                        (g.master.height() + scroll.y * 0.37).clamp(MIN_ROW, MAX_ROW),
                    );
                } else if let Some(t) = g.row(p.y) {
                    self.arrange.fit_height = false;
                    let span = self.arrange.range.filter(|span| span.tracks().contains(&t));
                    for i in span.map_or(t..=t, Span::tracks) {
                        self.arrange.heights[i] =
                            (self.arrange.heights[i] + scroll.y * 0.37).clamp(MIN_ROW, MAX_ROW);
                    }
                }
            } else if modifiers.shift || scroll.x.abs() > scroll.y.abs() {
                let delta = if modifiers.shift && scroll.x == 0.0 {
                    scroll.y
                } else {
                    scroll.x
                };
                self.origin = (self.origin - f64::from(delta / self.zoom)).max(0.0);
                self.arrange.follow_paused = true;
            } else {
                self.arrange.y -= scroll.y;
            }
        }
        if let Some(drag) = self.arrange.drag
            && drag.active
            && let Some(pos) = pointer
            && matches!(
                drag.kind,
                DragKind::Range(..)
                    | DragKind::Translate(..)
                    | DragKind::Trim(..)
                    | DragKind::Playhead { .. }
            )
        {
            let speed = |p: f32, low: f32, high: f32| {
                ((p - (high - 23.0)).max(0.0) - ((low + 23.0) - p).max(0.0)).clamp(-120.0, 120.0)
            };
            let dt = dt.min(0.05);
            self.origin = (self.origin
                + f64::from(
                    speed(pos.x, g.timeline.left(), g.timeline.right()) * dt * 9.0 / self.zoom,
                ))
            .max(0.0);
            if matches!(drag.kind, DragKind::Range(..) | DragKind::Translate(..)) {
                self.arrange.y += speed(pos.y, g.body.top(), g.body.bottom()) * dt * 9.0;
            }
            ui.ctx().request_repaint();
        }
        if !self.playing() {
            self.arrange.follow_paused = false;
        }
        if self.playing()
            && self.arrange.follow
            && !self.arrange.follow_paused
            && self.arrange.drag.is_none()
        {
            let beat = self.beat();
            let span = f64::from(self.arrange.width / self.zoom);
            if beat < self.origin || beat > self.origin + span * 0.91 {
                self.origin = (beat - span * 0.12).max(0.0);
            }
        }
    }

    fn hit(&self, g: &Geometry, t: usize, p: Pos2) -> Hit {
        let regions = &self.project.tracks[t].regions;
        for (index, r) in regions.iter().enumerate().rev() {
            let rect = g.rect(t, r.start, r.start + r.clip.beats);
            if !rect.contains(p) {
                continue;
            }
            let title = rect.height().min(ARRANGEMENT_TITLE_HEIGHT);
            let edge = (rect.width() * 0.24).clamp(2.0, 7.0);
            let left = p.x <= rect.left() + edge;
            let right = p.x >= rect.right() - edge;
            if p.y <= rect.top() + title {
                return if left {
                    Hit::Trim(index, Edge::Left)
                } else if right {
                    Hit::Trim(index, Edge::Right)
                } else {
                    Hit::Title(index)
                };
            }
            if matches!(r.clip.source, Source::Audio { .. })
                && rect.height() >= 43.0
                && rect.width() >= 28.0
            {
                let body = fade_body(rect);
                for edge in [Edge::Left, Edge::Right] {
                    let length = fade_length_point(&r.clip, body, edge, self.project.tempo);
                    if (p.x - length.x).abs() <= 7.0 && (p.y - length.y).abs() <= 8.0 {
                        return Hit::Fade(index, edge, FadeControl::Length);
                    }
                    if let Some(curve) = fade_curve_point(&r.clip, body, edge, self.project.tempo)
                        && p.distance(curve) <= 7.0
                    {
                        return Hit::Fade(index, edge, FadeControl::Curve);
                    }
                }
            }
            return Hit::Body(index);
        }
        Hit::Blank
    }

    fn arrange_input(&mut self, ui: &mut Ui, g: &Geometry) {
        let timeline = ui.interact(
            g.timeline,
            ui.id().with("edit-canvas"),
            Sense::click_and_drag(),
        );
        if let Some(key) = timeline.dnd_hover_payload::<AssetKey>() {
            if let Some(pos) = ui.input(|i| i.pointer.hover_pos()) {
                let track = g.row(pos.y).unwrap_or(self.project.tracks.len());
                let beat = self.arrange_snap(
                    g.beat(pos.x),
                    false,
                    (track < self.project.tracks.len()).then_some(track),
                );
                if timeline.dnd_release_payload::<AssetKey>().is_some() {
                    self.insert_asset((*key).clone(), Some(Point { track, beat }), None);
                } else {
                    self.arrange.browser_drop = Some(Point { track, beat });
                }
            }
            return;
        }
        self.arrange.browser_drop = None;
        let ruler = ui.interact(g.ruler, ui.id().with("ruler"), Sense::click_and_drag());
        let master = ui.interact(
            g.master_timeline(),
            ui.id().with("master-lane"),
            Sense::click_and_drag(),
        );
        if let Some(key) = master.dnd_release_payload::<AssetKey>()
            && (key.is_plugin() || matches!(*key, AssetKey::Builtin(_)))
        {
            let beat = self.arrange.cursor.beat;
            self.insert_asset(
                (*key).clone(),
                Some(Point {
                    track: MASTER_CHANNEL,
                    beat,
                }),
                None,
            );
            return;
        }
        let overview = g
            .overview
            .map(|rect| ui.interact(rect, ui.id().with("overview"), Sense::click_and_drag()));
        let (pos, pressed, released, down, mods, middle) = ui.input(|i| {
            (
                i.pointer.interact_pos(),
                i.pointer.button_pressed(PointerButton::Primary)
                    || i.pointer.button_pressed(PointerButton::Middle),
                i.pointer.button_released(PointerButton::Primary)
                    || i.pointer.button_released(PointerButton::Middle),
                i.pointer.primary_down() || i.pointer.middle_down(),
                i.modifiers,
                i.pointer.middle_down(),
            )
        });
        let Some(p) = pos.filter(|_| ui.input(|i| i.focused)) else {
            if !down {
                self.arrange.drag = None;
                self.arrange.preview = None;
            }
            if self.arrange.seek_preview.is_some() {
                self.arrange.drag = None;
                self.end_playhead_drag(false, false);
            }
            return;
        };
        let bypass = mods.alt && !mods.command;
        let pan_ready = mods.command && mods.alt;
        let fades_over_automation = ui.input(|i| i.key_down(egui::Key::F));
        if pressed && self.arrange.drag.is_none() && !egui::Popup::is_any_open(ui.ctx()) {
            self.arrange.loop_focused = false;
            if ruler.contains_pointer() || timeline.contains_pointer() {
                ui.memory_mut(|memory| {
                    if let Some(id) = memory.focused() {
                        memory.surrender_focus(id);
                    }
                });
            }
            let kind = if let Some(response) = &overview
                && response.contains_pointer()
            {
                let rect = g.overview.unwrap();
                let width = f64::from(g.timeline.width() / self.zoom);
                let clicked = f64::from((p.x - rect.left()) / rect.width()) * g.limit;
                if !(self.origin..=self.origin + width).contains(&clicked) {
                    self.origin = (clicked - width * 0.5).max(0.0);
                }
                Some(DragKind::Overview {
                    origin: self.origin,
                    zoom: self.zoom,
                })
            } else if ruler.contains_pointer() {
                if middle {
                    Some(DragKind::Ruler {
                        beat: g.beat(p.x),
                        origin: self.origin,
                        zoom: self.zoom,
                    })
                } else {
                    Some(self.ruler_press(g, p))
                }
            } else if (timeline.contains_pointer() || master.contains_pointer())
                && (middle || pan_ready)
            {
                Some(DragKind::Pan {
                    origin: self.origin,
                    vertical: self.arrange.y,
                })
            } else if let Some(t) = if master.contains_pointer() {
                Some(MASTER_CHANNEL)
            } else if timeline.contains_pointer() {
                g.row(p.y)
            } else {
                None
            } {
                if t == MASTER_CHANNEL {
                    self.select_master();
                    self.arrange.cursor.beat = self.arrange_snap(g.beat(p.x), bypass, None);
                }
                if self.arrange.automation && (t == MASTER_CHANNEL || !fades_over_automation) {
                    let parameter = self.channel_automation_parameter(t);
                    let index = self.automation_hit(g, t, parameter, p);
                    if t != MASTER_CHANNEL {
                        self.arrange_select(
                            Point {
                                track: t,
                                beat: self.arrange_snap(g.beat(p.x), bypass, Some(t)),
                            },
                            false,
                        );
                    }
                    Some(DragKind::Automation {
                        track: t,
                        index,
                        parameter,
                    })
                } else if t != MASTER_CHANNEL {
                    self.lane_press(g, t, p, mods)
                } else {
                    None
                }
            } else {
                None
            };
            if let Some(kind) = kind {
                let at = g.beat(p.x);
                self.arrange.drag_grip = match kind {
                    DragKind::Playhead { .. } => at - self.arrange.seek_preview.unwrap_or(at),
                    DragKind::Translate(single) => {
                        if single.is_none()
                            && let Some(track) = g.row(p.y)
                        {
                            self.arrange.cursor.track = track;
                        }
                        at - self
                            .arrange_selected_span()
                            .map_or(at, |span| span.bounds().0)
                    }
                    DragKind::Automation {
                        track,
                        index,
                        parameter,
                    } => index.map_or(0.0, |i| at - self.project.lane(track, parameter)[i].beat),
                    DragKind::Trim(track, index, edge) => {
                        let r = &self.project.tracks[track].regions[index];
                        at - if edge == Edge::Left {
                            r.start
                        } else {
                            r.start + r.clip.beats
                        }
                    }
                    DragKind::Loop { start, end, edge } => {
                        at - if edge == Some(Edge::Right) {
                            end
                        } else {
                            start
                        }
                    }
                    DragKind::Locator(index) => at - self.project.locators[index].beat,
                    DragKind::Overview { .. } => g.limit,
                    _ => 0.0,
                };
                self.arrange.drag = Some(Drag {
                    kind,
                    start: p,
                    active: false,
                });
                self.arrange.follow_paused = true;
            }
        }

        if let Some(mut drag) = self.arrange.drag {
            if drag.start.distance(p) >= 4.0 {
                drag.active = true;
            }
            self.arrange.drag = Some(drag);
            if matches!(drag.kind, DragKind::Pan { .. }) {
                ui.ctx().set_cursor_icon(if drag.active {
                    CursorIcon::Grabbing
                } else {
                    CursorIcon::Grab
                });
            }
            if drag.active {
                let over_reference = matches!(drag.kind, DragKind::Translate(Some(_)))
                    && g.reference_timeline().is_some_and(|lane| lane.contains(p));
                if over_reference {
                    self.arrange.preview = None;
                } else {
                    self.drag_update(g, drag, p, mods);
                }
                if matches!(drag.kind, DragKind::Automation { index: None, .. }) {
                    pencil_cursor(ui.ctx(), p);
                } else {
                    ui.ctx().set_cursor_icon(match drag.kind {
                        DragKind::Height { .. } => CursorIcon::ResizeVertical,
                        DragKind::Trim(..)
                        | DragKind::Fade(_, _, _, FadeControl::Length)
                        | DragKind::Loop { edge: Some(_), .. } => CursorIcon::ResizeHorizontal,
                        DragKind::Fade(_, _, _, FadeControl::Curve) => CursorIcon::ResizeVertical,
                        DragKind::Range(..) => CursorIcon::Default,
                        DragKind::Playhead { .. } => CursorIcon::ResizeHorizontal,
                        DragKind::Translate(..)
                            if matches!(
                                self.arrange.preview,
                                Some(Preview::Move { allowed: false, .. })
                            ) =>
                        {
                            CursorIcon::NotAllowed
                        }
                        DragKind::Translate(..) if mods.command || over_reference => {
                            CursorIcon::Copy
                        }
                        _ => CursorIcon::Grabbing,
                    });
                }
            }
            if released || !down {
                if let DragKind::Playhead { launch_on_click } = drag.kind {
                    self.end_playhead_drag(released, launch_on_click || drag.active);
                }
                self.arrange.drag = None;
                if drag.active {
                    if let DragKind::Translate(Some((track, index))) = drag.kind
                        && g.reference_timeline().is_some_and(|lane| lane.contains(p))
                    {
                        let clip = self.project.tracks[track].regions[index].clip.clone();
                        let start =
                            self.arrange_snap(g.beat(p.x) - self.arrange.drag_grip, bypass, None);
                        if self.insert_reference_clip(clip, start).is_none() {
                            self.status = "Drag an audio clip into the reference lane".into();
                        }
                    } else {
                        self.drag_commit(drag.kind);
                    }
                } else if let DragKind::Ruler { beat, .. } = drag.kind
                    && released
                {
                    self.arrange_seek(Some(beat.clamp(0.0, MAX_BEAT - 0.001)));
                } else if let DragKind::Automation {
                    track,
                    index: None,
                    parameter,
                } = drag.kind
                {
                    let point = self.automation_point(g, track, parameter, p, bypass, 0.0);
                    self.arrange_set_breakpoint(track, parameter, None, point);
                } else if let DragKind::Locator(index) = drag.kind {
                    let beat = self.project.locators[index].beat;
                    self.command(Command::Locate(beat));
                    self.arrange.follow_paused = false;
                } else if matches!(drag.kind, DragKind::Loop { .. }) {
                    self.select_loop_material();
                }
                self.arrange.preview = None;
            }
        } else if pan_ready && (master.hovered() || timeline.hovered()) {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        } else if let Some(t) = if master.hovered() {
            Some(MASTER_CHANNEL)
        } else if timeline.hovered() {
            g.row(p.y)
        } else {
            None
        } {
            if self.arrange.automation && (t == MASTER_CHANNEL || !fades_over_automation) {
                let parameter = self.channel_automation_parameter(t);
                if self.automation_hit(g, t, parameter, p).is_some() {
                    ui.ctx().set_cursor_icon(CursorIcon::Grab);
                } else {
                    pencil_cursor(ui.ctx(), p);
                }
            } else if t == MASTER_CHANNEL {
                ui.ctx().set_cursor_icon(CursorIcon::Default);
            } else {
                ui.ctx().set_cursor_icon(match self.hit(g, t, p) {
                    Hit::Title(_) if mods.command => CursorIcon::Copy,
                    Hit::Title(_) => CursorIcon::Grab,
                    Hit::Fade(_, _, FadeControl::Curve) => CursorIcon::ResizeVertical,
                    Hit::Trim(..) | Hit::Fade(..) => CursorIcon::ResizeHorizontal,
                    Hit::Body(_) | Hit::Blank => CursorIcon::Default,
                });
            }
        }

        if self.arrange.drag.is_none() {
            if ruler.hovered() {
                ui.ctx().set_cursor_icon(if self.ruler_head_hit(g, p) {
                    CursorIcon::ResizeHorizontal
                } else if self.locator_at(g, p).is_some() {
                    CursorIcon::Grab
                } else if g.loop_hit(p, self.project.loop_start, self.project.loop_end)
                    || p.y >= g.ruler.center().y
                {
                    CursorIcon::ResizeHorizontal
                } else {
                    CursorIcon::PointingHand
                });
            } else if overview.as_ref().is_some_and(Response::hovered) {
                ui.ctx().set_cursor_icon(CursorIcon::Grab);
            }
        }
        if !self.arrange.automation
            && timeline.double_clicked()
            && let Some(t) = g.row(p.y)
        {
            match self.hit(g, t, p) {
                Hit::Blank => {
                    let beat = self.arrange_snap(g.beat(p.x), bypass, Some(t));
                    self.create_clip(Selection::Region(t, 0), beat);
                }
                Hit::Fade(index, edge, control) => {
                    self.commit_fade(
                        t,
                        index,
                        FadeEdit {
                            edge,
                            control,
                            value: 0.0,
                        },
                    );
                }
                Hit::Title(index) | Hit::Body(index) => {
                    self.select(Selection::Region(t, index));
                    self.show_detail(DetailPane::Clip, false);
                }
                _ => {}
            }
        }
        if ruler.double_clicked() {
            if let Some(index) = self.locator_at(g, p) {
                self.arrange_play(Some(self.project.locators[index].beat));
            } else if p.y >= g.ruler.center().y
                && !g.loop_hit(p, self.project.loop_start, self.project.loop_end)
            {
                self.arrange_fit(self.arrange_selected_span());
            }
        }
        if overview.is_some_and(|r| r.double_clicked()) {
            self.arrange_fit(None);
        }

        if let Some(t) = if master.secondary_clicked() {
            Some(MASTER_CHANNEL)
        } else if timeline.secondary_clicked() {
            g.row(p.y)
        } else {
            None
        } {
            if self.arrange.automation {
                let parameter = self.channel_automation_parameter(t);
                if let Some(index) = self.automation_hit(g, t, parameter, p) {
                    self.edit();
                    self.project.lane_mut(t, parameter).remove(index);
                }
            } else if t != MASTER_CHANNEL {
                let beat = self.arrange_snap(g.beat(p.x), bypass, Some(t));
                let in_range = self.arrange.range.is_some_and(|s| {
                    let (start, end) = s.bounds();
                    s.tracks().contains(&t) && (start..=end).contains(&beat)
                });
                if !in_range {
                    match self.hit(g, t, p) {
                        Hit::Title(index) | Hit::Trim(index, _) | Hit::Fade(index, ..) => {
                            self.select(Selection::Region(t, index))
                        }
                        _ => self.arrange_select(Point { track: t, beat }, false),
                    }
                }
            }
        }
        if !self.arrange.automation {
            timeline.context_menu(|ui| {
                let t = self.arrange.cursor.track;
                let cursor = self.arrange.cursor.beat;
                if text_button(ui, "Play from edit cursor").clicked() {
                    self.arrange_play(Some(cursor));
                    ui.close();
                }
                if self.arrange.range.is_some()
                    && text_button(ui, "Fade from time selection    Ctrl+Alt+F").clicked()
                {
                    self.arrange_fades_from_selection();
                    ui.close();
                }
                if self.selection.is_none()
                    && self.arrange.detail.is_none()
                    && t < self.project.tracks.len()
                    && text_button(ui, "Insert clip here").clicked()
                {
                    self.create_clip(Selection::Region(t, 0), cursor);
                    ui.close();
                }
                if text_button(ui, "Consolidate    Ctrl+J").clicked() {
                    self.arrange_consolidate();
                    ui.close();
                }
                if text_button(ui, "Bounce in Place…").clicked() {
                    self.open_bounce(false);
                    ui.close();
                }
                if text_button(ui, "Quick Bounce in Place").clicked() {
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
                if text_button(ui, "Export Audio…    Ctrl+Shift+R").clicked() {
                    self.export();
                    ui.close();
                }
                if text_button(ui, "Split    Ctrl+E").clicked() {
                    self.arrange_split();
                    ui.close();
                }
                ui.separator();
                if let Some(selection @ Selection::Region(..)) = self.selection
                    && text_button(ui, "Copy clip to Session").clicked()
                {
                    self.transfer(selection);
                    ui.close();
                }
                self.arrange_edit_menu(ui);
                if text_button(ui, "Toggle Clip Activation    0").clicked() {
                    self.arrange_toggle_clips();
                    ui.close();
                }
                ui.separator();
                ui.menu_button("Grid", |ui| self.grid_menu(ui));
            });
        }
        if ruler.secondary_clicked() {
            self.arrange.ruler_context = Some((
                self.arrange_snap(g.beat(p.x), bypass, None),
                self.locator_at(g, p),
            ));
        }
        egui::Popup::context_menu(&ruler)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                let Some((beat, locator)) = self.arrange.ruler_context else {
                    return;
                };
                if let Some(index) = locator {
                    let Some(locator) = self.project.locators.get(index) else {
                        ui.close();
                        return;
                    };
                    let mut name = locator.name.clone();
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut name)
                                .desired_width(140.0)
                                .char_limit(60),
                        )
                        .changed()
                    {
                        self.gesture();
                        self.project.locators[index].name = name;
                    }
                    if text_button(ui, "Delete locator").clicked() {
                        self.edit();
                        self.project.locators.remove(index);
                        ui.close();
                    }
                } else {
                    if text_button(ui, "Select Loop Material    Ctrl+Shift+L").clicked() {
                        self.select_loop_material();
                        ui.close();
                    }
                    if text_button(ui, "Add locator here").clicked() {
                        self.arrange_add_locator(beat);
                        ui.close();
                    }
                }
            });
    }

    fn locator_at(&self, g: &Geometry, p: Pos2) -> Option<usize> {
        self.project
            .locators
            .iter()
            .enumerate()
            .rev()
            .find_map(|(i, loc)| g.locator_rect(loc.beat, &loc.name).contains(p).then_some(i))
    }

    fn ruler_head_hit(&self, g: &Geometry, p: Pos2) -> bool {
        let x = g.x(self.arrange.seek_preview.unwrap_or_else(|| self.beat()));
        g.ruler.x_range().contains(x) && g.playhead_rect(x).expand2(vec2(6.0, 3.0)).contains(p)
    }

    fn ruler_press(&mut self, g: &Geometry, p: Pos2) -> DragKind {
        if self.ruler_head_hit(g, p) {
            self.begin_playhead_drag(self.beat());
            return DragKind::Playhead {
                launch_on_click: false,
            };
        }
        if let Some(index) = self.locator_at(g, p) {
            let at = self.project.locators[index].beat;
            self.arrange_select(
                Point {
                    track: self.track,
                    beat: at,
                },
                false,
            );
            return DragKind::Locator(index);
        }
        let start = self.project.loop_start;
        let end = self.project.loop_end;
        if g.loop_hit(p, start, end) {
            let edge = if (g.x(start) - p.x).abs() <= 7.0 {
                Some(Edge::Left)
            } else if (g.x(end) - p.x).abs() <= 7.0 {
                Some(Edge::Right)
            } else {
                None
            };
            return DragKind::Loop { start, end, edge };
        }
        self.begin_playhead_drag(g.beat(p.x));
        DragKind::Playhead {
            launch_on_click: p.y >= g.ruler.center().y - 2.0,
        }
    }

    fn lane_press(&mut self, g: &Geometry, t: usize, p: Pos2, mods: Modifiers) -> Option<DragKind> {
        let point = Point {
            track: t,
            beat: self.arrange_snap(g.beat(p.x), mods.alt, Some(t)),
        };
        let hit = self.hit(g, t, p);
        if mods.shift {
            let tip = if let Hit::Title(index) = hit {
                let r = &self.project.tracks[t].regions[index];
                let anchor = self
                    .arrange
                    .range
                    .map_or(self.arrange.cursor, |span| span.anchor);
                Point {
                    track: t,
                    beat: if point.beat >= anchor.beat {
                        r.start + r.clip.beats
                    } else {
                        r.start
                    },
                }
            } else {
                point
            };
            self.arrange_select(tip, true);
            return self.arrange.range.map(|span| DragKind::Range(span.anchor));
        }
        match hit {
            Hit::Title(index) => {
                let r = &self.project.tracks[t].regions[index];
                if self.arrange.range.is_some_and(|s| {
                    s.tracks().contains(&t)
                        && overlap(r, s.bounds().0, s.bounds().1)
                        && (s.bounds().0..=s.bounds().1).contains(&point.beat)
                }) {
                    return Some(DragKind::Translate(None));
                }
                self.select(Selection::Region(t, index));
                Some(DragKind::Translate(Some((t, index))))
            }
            Hit::Trim(index, edge) => {
                self.select(Selection::Region(t, index));
                Some(DragKind::Trim(t, index, edge))
            }
            Hit::Fade(index, edge, control) => {
                self.select(Selection::Region(t, index));
                Some(DragKind::Fade(t, index, edge, control))
            }
            Hit::Blank | Hit::Body(_) => {
                self.arrange_select(point, false);
                if let Hit::Body(index) = hit {
                    self.arrange.detail = Some(Selection::Region(t, index));
                }
                Some(DragKind::Range(point))
            }
        }
    }

    fn drag_update(&mut self, g: &Geometry, drag: Drag, p: Pos2, mods: Modifiers) {
        let dx = p.x - drag.start.x;
        let dy = p.y - drag.start.y;
        let bypass = mods.alt && !mods.command;
        let mouse = g.beat(p.x);
        match drag.kind {
            DragKind::Playhead { .. } => {
                if let Some(preview) = &mut self.arrange.seek_preview {
                    *preview = (g.beat(p.x) - self.arrange.drag_grip).clamp(0.0, MAX_BEAT - 0.001);
                }
            }

            DragKind::Automation {
                track,
                index,
                parameter,
            } => {
                let point =
                    self.automation_point(g, track, parameter, p, bypass, self.arrange.drag_grip);
                self.arrange.preview = Some(Preview::Automation {
                    track,
                    index,
                    parameter,
                    point,
                });
            }

            DragKind::Range(anchor) => {
                if let Some(t) = g.nearest_row(p.y) {
                    let point = Point {
                        track: t,
                        beat: self.arrange_snap(mouse, bypass, Some(t)),
                    };
                    self.arrange.range = Some(Span { anchor, tip: point });
                    self.arrange.cursor = point;
                }
            }
            DragKind::Translate(_) => {
                if let Some(span) = self.arrange_selected_span()
                    && let Some(t) = g.nearest_row(p.y)
                {
                    let first = *span.tracks().start();
                    let from = self.arrange.cursor.track.clamp(first, *span.tracks().end());
                    let (start, end) = span.bounds();
                    let grip = self.arrange.drag_grip;
                    let dest_track = t.saturating_sub(from - first);
                    let requested = mouse - grip;
                    let beat = self
                        .arrange_snap(
                            requested,
                            bypass,
                            (dest_track < g.rows.len()).then_some(dest_track),
                        )
                        .clamp(0.0, (MAX_BEAT - (end - start)).max(0.0));
                    let dst = Point {
                        track: dest_track,
                        beat,
                    };
                    let allowed =
                        t >= from - first && self.arrange_move_allowed(span, dst, beat - start);
                    self.arrange.preview = Some(Preview::Move {
                        span,
                        dst,
                        offset: beat - start,
                        copy: mods.command,
                        allowed,
                    });
                }
            }
            DragKind::Trim(track, index, edge) => {
                let r = &self.project.tracks[track].regions[index];
                let start = r.start;
                let end = start + r.clip.beats;
                let minimum = MIN_CLIP.min(r.clip.beats);
                let min_start =
                    (start - r.clip.offset / r.clip.source_unit(self.project.tempo)).max(0.0);
                let max_end = (start + r.clip.media_end(self.project.tempo)).clamp(end, MAX_BEAT);
                let point = self.arrange_snap(mouse - self.arrange.drag_grip, bypass, Some(track));
                let (start, end) = match edge {
                    Edge::Left => (point.clamp(min_start, end - minimum), end),
                    Edge::Right => (start, point.clamp(start + minimum, max_end)),
                };
                self.arrange.preview = Some(Preview::Clip {
                    track,
                    index,
                    start,
                    end,
                });
            }
            DragKind::Fade(track, index, edge, control) => {
                let region = &self.project.tracks[track].regions[index];
                let clip = &region.clip;
                let unit = clip.unit(self.project.tempo);
                let duration = clip.beats * unit;
                let value = match control {
                    FadeControl::Curve => {
                        let side = usize::from(edge == Edge::Right);
                        (clip.fade_shape[side] + f64::from(dy) / 37.0).clamp(-2.0, 2.0)
                    }
                    FadeControl::Length => {
                        let delta = g.beat(p.x) - g.beat(drag.start.x);
                        let (current, other, direction) = if edge == Edge::Left {
                            (clip.fade_left(), clip.fade_right(), 1.0)
                        } else {
                            (clip.fade_right(), clip.fade_left(), -1.0)
                        };
                        (current + delta * unit * direction).clamp(0.0, (duration - other).max(0.0))
                    }
                };
                self.arrange.preview = Some(Preview::Fade(
                    track,
                    index,
                    FadeEdit {
                        edge,
                        control,
                        value,
                    },
                ));
            }
            DragKind::Pan { origin, vertical } => {
                self.origin = (origin - f64::from(dx / self.zoom)).max(0.0);
                self.arrange.y = vertical - dy;
            }
            DragKind::Height { track, height } => {
                let new = (height + if track == MASTER_CHANNEL { -dy } else { dy })
                    .clamp(MIN_ROW, MAX_ROW);
                self.arrange.fit_height = false;
                if mods.alt {
                    self.arrange.heights.fill(new);
                    self.arrange_set_master_height(new);
                } else if track == MASTER_CHANNEL {
                    self.arrange_set_master_height(new);
                } else {
                    self.arrange.heights[track] = new;
                }
            }
            DragKind::Loop { start, end, edge } => {
                let (a, b) = match edge {
                    Some(Edge::Left) => (
                        self.arrange_snap(mouse - self.arrange.drag_grip, bypass, None)
                            .min(end - MIN_CLIP.min(end - start)),
                        end,
                    ),
                    Some(Edge::Right) => (
                        start,
                        self.arrange_snap(mouse - self.arrange.drag_grip, bypass, None)
                            .max(start + MIN_CLIP.min(end - start)),
                    ),
                    None => {
                        let length = end - start;
                        let new = self
                            .arrange_snap(mouse - self.arrange.drag_grip, bypass, None)
                            .min(MAX_BEAT - length);
                        (new, new + length)
                    }
                };
                self.arrange.preview = Some(Preview::Loop(a, b));
            }
            DragKind::Locator(index) => {
                let at = self.arrange_snap(mouse - self.arrange.drag_grip, bypass, None);
                self.arrange.preview = Some(Preview::Locator(index, at));
            }
            DragKind::Ruler { beat, origin, zoom } => {
                self.zoom = (zoom * (-dy * 0.012).exp()).clamp(0.25, 480.0);
                let local = drag.start.x - g.timeline.left();
                self.origin = if dy.abs() < 4.0 {
                    (origin - f64::from(dx / zoom)).max(0.0)
                } else {
                    (beat - f64::from((local + dx) / self.zoom)).max(0.0)
                };
            }
            DragKind::Overview { origin, zoom } => {
                if let Some(rect) = g.overview {
                    let end = self.arrange.drag_grip;
                    self.zoom = (zoom * (-dy * 0.018).exp()).clamp(0.25, 480.0);
                    let center = origin + f64::from(g.timeline.width() / zoom) * 0.5;
                    self.origin = (center + f64::from(dx / rect.width()) * end
                        - f64::from(g.timeline.width() / self.zoom) * 0.5)
                        .max(0.0);
                }
            }
        }
    }

    fn drag_commit(&mut self, kind: DragKind) {
        match self.arrange.preview {
            Some(Preview::Automation {
                track,
                index,
                parameter,
                point,
            }) => {
                self.arrange_set_breakpoint(track, parameter, index, point);
            }

            Some(Preview::Move {
                span,
                dst,
                copy,
                allowed: true,
                ..
            }) => {
                if let DragKind::Translate(single) = kind {
                    self.arrange_move(span, dst, copy, single);
                }
            }
            Some(Preview::Fade(track, index, edit)) => self.commit_fade(track, index, edit),
            Some(Preview::Clip {
                track,
                index,
                start,
                end,
            }) => {
                let current = &self.project.tracks[track].regions[index];
                if (current.start - start).abs() < MIN_BEATS
                    && (current.start + current.clip.beats - end).abs() < MIN_BEATS
                {
                    return;
                }
                let adjusted = arranger::resize(current, start, end, self.project.tempo);
                self.edit();
                let lane = &mut self.project.tracks[track];
                lane.regions.remove(index);
                let index = arranger::overwrite(lane, adjusted, self.project.tempo);
                self.select(Selection::Region(track, index));
            }
            Some(Preview::Loop(a, b)) => self.set_loop_bounds(a, b),
            Some(Preview::Locator(i, beat)) if self.project.locators[i].beat != beat => {
                self.edit();
                self.project.locators[i].beat = beat;
                self.arrange.cursor.beat = beat;
            }
            _ => {}
        }
    }
}

impl Workstation {
    fn commit_fade(&mut self, track: usize, index: usize, edit: FadeEdit) {
        let mut clip = self.project.tracks[track].regions[index].clip.clone();
        if edit.apply(&mut clip) {
            self.edit();
            self.project.tracks[track].regions[index].clip = clip;
        }
    }

    fn automation_point(
        &self,
        g: &Geometry,
        track: usize,
        parameter: Parameter,
        p: Pos2,
        bypass: bool,
        grip: f64,
    ) -> Breakpoint {
        let row = g.channel_row(track).shrink2(vec2(0.0, 8.0));
        let (min, max) = parameter.bounds();
        let value = min + (max - min) * ((row.bottom() - p.y) / row.height()).clamp(0.0, 1.0);
        Breakpoint {
            beat: self.arrange_snap(
                g.beat(p.x) - grip,
                bypass,
                (track != MASTER_CHANNEL).then_some(track),
            ),
            value,
        }
    }

    fn automation_hit(
        &self,
        g: &Geometry,
        track: usize,
        parameter: Parameter,
        p: Pos2,
    ) -> Option<usize> {
        let row = g.channel_row(track).shrink2(vec2(0.0, 8.0));
        let (min, max) = parameter.bounds();
        self.project
            .lane(track, parameter)
            .iter()
            .enumerate()
            .filter_map(|(index, point)| {
                let y = row.bottom() - row.height() * (point.value - min) / (max - min);
                let near = pos2(g.x(point.beat), y).distance(p);
                (near <= 7.0).then_some((index, near))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|x| x.0)
    }

    fn channel_automation_parameter(&self, track: usize) -> Parameter {
        if track == MASTER_CHANNEL {
            Parameter::Gain
        } else {
            self.arrange.parameters[track]
        }
    }

    fn paint_automation(&self, p: &Painter, g: &Geometry, track: usize, pointer: Option<Pos2>) {
        let master = track == MASTER_CHANNEL;
        let parameter = self.channel_automation_parameter(track);
        let lane = g.channel_row(track);
        let row = lane.intersect(if master {
            g.master_timeline()
        } else {
            g.timeline
        });
        let curve = lane.shrink2(vec2(0.0, 8.0));
        let p = p.with_clip_rect(row);
        p.rect_filled(
            row,
            0,
            control_skin::palette(p.ctx()).canvas.gamma_multiply(0.66),
        );
        let (min, max) = parameter.bounds();
        let value_y = |value: f32| curve.bottom() - curve.height() * (value - min) / (max - min);
        let default = if master {
            self.project.master
        } else if parameter == Parameter::Gain {
            self.project.tracks[track].gain
        } else {
            self.project.tracks[track].pan
        };
        let mut edit = None;
        let mut points = self.project.lane(track, parameter);
        if let Some(Preview::Automation {
            track: t,
            index,
            parameter: active,
            point,
        }) = self.arrange.preview
            && t == track
            && active == parameter
        {
            let mut copy = points.to_vec();
            if let Some(index) = index {
                copy.remove(index);
            }
            copy.retain(|p| (p.beat - point.beat).abs() >= MIN_BEATS);
            let i = copy.partition_point(|p| p.beat < point.beat);
            copy.insert(i, point);
            edit = Some(copy);
        }
        if let Some(points_edit) = edit.as_ref() {
            points = points_edit;
        }
        let last_beat = g.beat(g.timeline.right()).min(MAX_BEAT);
        let a = envelope(points, g.origin).unwrap_or(default);
        let b = envelope(points, last_beat).unwrap_or(default);
        let active = !points.is_empty();
        let paint = if active {
            ENVELOPE
        } else {
            ENVELOPE.gamma_multiply(0.59)
        };
        let items = points
            .iter()
            .filter(|p| g.origin <= p.beat && p.beat <= last_beat);
        let mut path = vec![pos2(g.timeline.left(), value_y(a))];
        path.extend(items.clone().map(|p| pos2(g.x(p.beat), value_y(p.value))));
        path.push(pos2(g.x(last_beat), value_y(b)));
        p.add(egui::Shape::line(path, Stroke::new(1.35_f32, paint)));
        for point in items {
            let at = pos2(g.x(point.beat), value_y(point.value));
            let hovered = pointer.is_some_and(|p| p.distance(at) < 8.0);
            p.circle_filled(
                at,
                if hovered { 4.0 } else { 3.0 },
                if hovered { TEXT } else { ENVELOPE },
            );
            if hovered {
                let value = if parameter == Parameter::Gain {
                    format!("{:.1} dB", point.value)
                } else {
                    format!("{:+.2}", point.value)
                };
                text(
                    &p,
                    at + vec2(7.0, -2.0),
                    Align2::LEFT_BOTTOM,
                    value,
                    10.0,
                    TEXT,
                );
            }
        }
    }

    fn playhead_ink(&self) -> Color32 {
        if self.is_recording() { CORAL } else { TEXT }
    }

    fn arrange_paint(&mut self, ui: &mut Ui, g: &Geometry) {
        let p = ui.painter().clone();
        let palette = control_skin::palette(ui.ctx());
        p.rect_filled(g.body, 0, palette.canvas);
        let headers = Rect::from_min_max(g.timeline.right_top(), g.body.right_bottom());
        p.rect_filled(headers, 0, palette.panel);
        let pixel = 1.0 / p.pixels_per_point();
        let play_x = g.pixel_x(&p, self.arrange.seek_preview.unwrap_or_else(|| self.beat()));
        let cue_x = g.pixel_x(&p, self.arrange_play_start());
        self.paint_overview(&p, g);
        self.paint_ruler(&p, g, play_x, cue_x);
        self.ruler_controls(ui, g);
        let grid = p.with_clip_rect(g.timeline);
        let left = g.timeline.left();
        let right = g.timeline.right();
        let ticks = self.visible_grid_step();
        for (track, &row) in g.rows.iter().enumerate() {
            if !row.intersects(g.body) {
                continue;
            }
            let clipped = row.round_to_pixels(p.pixels_per_point()).intersect(g.body);
            grid.rect_filled(
                clipped,
                0,
                if track.is_multiple_of(2) {
                    palette.canvas.lerp_to_gamma(palette.panel, 0.26)
                } else {
                    palette.canvas
                },
            );
        }
        let lane = g.master_timeline();
        let master_grid = p.with_clip_rect(lane);
        master_grid.rect_filled(lane, 0, palette.canvas.lerp_to_gamma(palette.panel, 0.65));
        for (grid, bounds) in [(&grid, g.timeline), (&master_grid, lane)] {
            if self.project.loop_on {
                let (start, end) = self.loop_bounds();
                let highlighted = Rect::from_min_max(
                    pos2(g.pixel_x(&p, start), bounds.top()),
                    pos2(g.pixel_x(&p, end), bounds.bottom()),
                )
                .intersect(bounds);
                if highlighted.is_positive() {
                    grid.rect_filled(highlighted, 0, palette.focus_border().gamma_multiply(0.12));
                }
            }
            paint_time_grid(grid, g, bounds, ticks, self.grid_contrast);
        }
        let row_stroke = Stroke::new(pixel, palette.grid_ink(39));
        let hover = ui
            .input(|i| i.pointer.hover_pos())
            .filter(|p| g.timeline.contains(*p));
        let auditioning = self.playing();
        let play_beat = self.beat();
        let solo = self.project.tracks.iter().any(|track| track.solo);
        for t in 0..self.project.tracks.len() {
            let row = g.rows[t];
            if !row.intersects(g.body) {
                continue;
            }
            let track = &self.project.tracks[t];
            let color = track_color(track.color);
            let clips = grid.with_clip_rect(row.round_to_pixels(p.pixels_per_point()));
            let current = (auditioning
                && !track.mute
                && (!solo || track.solo)
                && self
                    .engine
                    .as_ref()
                    .is_some_and(|engine| engine.meter.slot(t).0 == -2))
            .then(|| {
                track.regions.iter().rposition(|region| {
                    (region.start..region.start + region.clip.beats).contains(&play_beat)
                })
            })
            .flatten();
            for (i, r) in track.regions.iter().enumerate() {
                let rect = g.paint_clip_rect(&clips, row, r.start, r.start + r.clip.beats);
                if !rect.intersect(clips.clip_rect()).is_positive() {
                    continue;
                }
                let clip_painter = clips.with_clip_rect(rect);
                let draft = if let Some(Preview::Fade(t_preview, i_preview, edit)) =
                    self.arrange.preview
                    && (t_preview, i_preview) == (t, i)
                {
                    let mut clip = r.clip.clone();
                    edit.apply(&mut clip);
                    Some(clip)
                } else {
                    None
                };
                let clip = draft.as_ref().unwrap_or(&r.clip);
                let selected = self.selection == Some(Selection::Region(t, i));
                let in_motion = self.arrange.drag.is_some_and(|d| d.active && matches!(d.kind, DragKind::Translate(Some((from, index))) if from == t && index == i));
                let color = if in_motion || !r.clip.enabled {
                    color.gamma_multiply(0.57)
                } else {
                    color
                };
                let mut content = clip_painter.clone();
                if track.mute {
                    content.multiply_opacity(0.44);
                }
                block(
                    &content,
                    rect,
                    clip,
                    color,
                    selected,
                    self.project.tempo,
                    self.arrange.waveform_gain,
                    ARRANGEMENT_TITLE_HEIGHT,
                );
                if current == Some(i) && r.clip.enabled && !in_motion {
                    let y = rect.bottom() - 1.5;
                    let end = g.x(play_beat).clamp(rect.left(), rect.right());
                    clip_painter.hline(
                        rect.left()..=end,
                        y,
                        Stroke::new(2.0_f32, color.lerp_to_gamma(TEXT, 0.38)),
                    );
                }
                if matches!(r.clip.source, Source::Audio { .. })
                    && rect.height() >= 43.0
                    && rect.width() >= 28.0
                {
                    self.paint_fades(
                        &clip_painter,
                        clip,
                        rect,
                        draft.is_some() || selected || hover.is_some_and(|p| rect.contains(p)),
                    );
                }
            }
            if row.bottom() <= g.body.bottom() {
                grid.hline(
                    left..=right,
                    row.bottom().round_to_pixels(p.pixels_per_point()) - pixel * 0.5,
                    row_stroke,
                );
            }
        }

        if self.arrange.automation {
            let hovered = ui
                .input(|i| i.key_down(egui::Key::F))
                .then(|| hover.and_then(|p| g.row(p.y)))
                .flatten();
            for t in 0..g.rows.len() {
                let editing_fade =
                    matches!(self.arrange.preview, Some(Preview::Fade(track, ..)) if track == t);
                if Some(t) != hovered && !editing_fade && g.rows[t].intersects(g.timeline) {
                    self.paint_automation(&grid, g, t, hover);
                }
            }
        }
        if let Some(span) = self.arrange.range
            && let (Some(a), Some(b)) = (
                g.rows.get(*span.tracks().start()),
                g.rows.get(*span.tracks().end()),
            )
        {
            let (_, end) = span.bounds();
            let selection =
                Rect::from_min_max(pos2(cue_x, a.top()), pos2(g.pixel_x(&p, end), b.bottom()));
            grid.rect_filled(selection, 0, BLUE.gamma_multiply(0.20));
            grid.rect_stroke(
                selection,
                0,
                Stroke::new(pixel, BLUE.gamma_multiply(0.83)),
                StrokeKind::Middle,
            );
        }

        if let Some(p) = self.arrange.browser_drop {
            let x = g.x(p.beat);
            let row = g.rows.get(p.track).copied().unwrap_or(g.timeline);
            grid.vline(x, row.y_range(), Stroke::new(2.0_f32, MINT));
        }
        self.paint_preview(&grid, g);
        if let Some(r) = g.rows.get(self.arrange.cursor.track)
            && !self.device_master
            && self.arrange.range.is_none()
        {
            grid.vline(cue_x, r.y_range(), Stroke::new(pixel, CURSOR));
        }
        if self.playing() || self.arrange.seek_preview.is_some() || play_x != cue_x {
            grid.vline(
                play_x,
                g.timeline.y_range(),
                Stroke::new(
                    pixel,
                    palette.ink(self.playhead_ink()).gamma_multiply(
                        if self.playing() || self.arrange.seek_preview.is_some() {
                            1.0
                        } else {
                            0.65
                        },
                    ),
                ),
            );
        }
        if g.rows.is_empty() {
            text(
                &grid,
                g.timeline.left_top() + vec2(20.0, 22.0),
                Align2::LEFT_TOP,
                "Add a track or drop a WAV file",
                13.0,
                MUTED,
            );
        }
        for t in 0..self.project.tracks.len() {
            if g.rows[t].intersects(g.body) {
                self.paint_track_head(ui, &p, g, t);
            }
        }

        if self.arrange.automation {
            self.paint_automation(&p, g, MASTER_CHANNEL, ui.input(|i| i.pointer.hover_pos()));
        }
        if self.device_master {
            master_grid.vline(cue_x, lane.y_range(), Stroke::new(pixel, CURSOR));
        }
        if self.playing() || self.arrange.seek_preview.is_some() || play_x != cue_x {
            master_grid.vline(
                play_x,
                lane.y_range(),
                Stroke::new(
                    pixel,
                    palette.ink(self.playhead_ink()).gamma_multiply(
                        if self.playing() || self.arrange.seek_preview.is_some() {
                            1.0
                        } else {
                            0.65
                        },
                    ),
                ),
            );
        }
        self.paint_track_head(ui, &p, g, MASTER_CHANNEL);
        self.paint_reference_lane(ui, &p, g, play_x);
        p.hline(
            g.body.x_range(),
            g.body.top().round_to_pixels(p.pixels_per_point()) - pixel * 0.5,
            Stroke::new(pixel, palette.grid_ink(90)),
        );
        let scale = p.pixels_per_point();
        let edge = (g.timeline.right() - 1.0).round_to_pixels(scale);
        let width = (2.0 * scale).round().max(2.0) / scale;
        let bottom = g.reference.map_or(g.master.bottom(), |lane| lane.bottom());
        let divider = palette.panel.lerp_to_gamma(palette.ink(MUTED), 0.28);
        let master_edge = (g.master.top() - 1.0).round_to_pixels(scale);
        p.rect_filled(
            Rect::from_min_max(
                pos2(g.master.left(), master_edge),
                pos2(g.master.right(), master_edge + width),
            ),
            0,
            divider,
        );
        p.rect_filled(
            Rect::from_min_max(pos2(edge, g.body.top()), pos2(edge + width, bottom)),
            0,
            divider,
        );
    }

    fn paint_reference_lane(&mut self, ui: &mut Ui, painter: &Painter, g: &Geometry, play_x: f32) {
        let (Some(row), Some(timeline)) = (g.reference, g.reference_timeline()) else {
            return;
        };
        let palette = control_skin::palette(ui.ctx());
        let p = painter.with_clip_rect(row.intersect(ui.clip_rect()));
        let graph = p.with_clip_rect(timeline);
        let active = self.reference_b && !self.project.reference.clips.is_empty();
        let seam = Stroke::new(1.0_f32, palette.grid_ink(57));
        p.rect_filled(row, 0, palette.panel.lerp_to_gamma(BLUE, 0.13));
        graph.rect_filled(timeline, 0, palette.canvas);
        paint_time_grid(
            &graph,
            g,
            timeline,
            self.visible_grid_step(),
            self.grid_contrast,
        );
        p.hline(row.x_range(), row.top(), seam);
        let drop = ui.interact(
            timeline,
            ui.id().with("reference-file-drop"),
            Sense::click(),
        );
        if let Some(key) = drop.dnd_release_payload::<AssetKey>()
            && let Some(pos) = ui.input(|input| input.pointer.hover_pos())
        {
            let start = self.arrange_snap(g.beat(pos.x), false, None);
            match key.as_ref() {
                AssetKey::File(path) => {
                    self.load_reference(path, start);
                }
                AssetKey::Region(track, index) | AssetKey::Slot(track, index) => {
                    let selection = if matches!(key.as_ref(), AssetKey::Region(..)) {
                        Selection::Region(*track, *index)
                    } else {
                        Selection::Slot(*track, *index)
                    };
                    if let Some(clip) = self.clip(selection).cloned() {
                        self.insert_reference_clip(clip, start);
                    }
                }
                _ => {
                    self.status = "Drag a WAV or audio clip into the reference lane".into();
                }
            }
        } else if drop.dnd_hover_payload::<AssetKey>().is_some() {
            p.rect_stroke(timeline, 1, Stroke::new(1.0_f32, BLUE), StrokeKind::Inside);
        } else if drop.clicked()
            && let Some(pos) = drop.interact_pointer_pos()
        {
            self.reference_focused = true;
            self.reference_selected = None;
            self.arrange_seek(Some(
                g.beat(pos.x)
                    .clamp(0.0, MAX_BEAT - crate::project::MIN_BEATS),
            ));
        }
        text(
            &p,
            pos2(timeline.right() + 12.0, row.center().y),
            Align2::LEFT_CENTER,
            "Reference",
            13.0,
            if active { BLUE } else { TEXT },
        );
        if row.height() >= MIX_BUTTON_HEIGHT + 10.0 {
            let centers = [115.0, 162.0, 207.0].map(|offset| timeline.right() + offset);
            let diameter = MIX_KNOB_DIAMETER;
            let face = if row.height() >= MIX_KNOB_WITH_LABEL + 12.0 {
                RotaryFace::Knob
            } else {
                RotaryFace::Value
            };
            let knob_y = row.center().y - 6.5;
            let dial = |index: usize| match face {
                RotaryFace::Knob => {
                    Rect::from_center_size(pos2(centers[index], knob_y), vec2(diameter, diameter))
                }
                RotaryFace::Value => Rect::from_center_size(
                    pos2(centers[index], row.center().y),
                    vec2(42.0, MIX_BUTTON_HEIGHT),
                ),
            };
            let mut gain = self.project.reference.gain;
            let mut channel = self.project.reference.channel;
            let mut mono = self.project.reference.mono;
            for x in [centers[0] - 23.0, centers[0] + 22.0, centers[1] + 22.0] {
                p.vline(x, row.top() + 6.0..=row.bottom() - 6.0, seam);
            }
            gain_dial(
                ui,
                dial(0),
                ui.id().with("reference-volume"),
                &mut gain,
                BLUE,
                face,
            );
            let isolator = reference_isolator(
                ui,
                dial(1),
                ui.id().with("reference-isolator"),
                &mut channel,
                face,
            );
            if face == RotaryFace::Knob {
                for (center, label) in [
                    (centers[0], gain_label(gain)),
                    (centers[1], isolator.to_owned()),
                ] {
                    control_skin::centered_label(
                        &p,
                        Rect::from_min_size(
                            pos2(center - 21.0, knob_y + diameter * 0.5),
                            vec2(42.0, 13.0),
                        ),
                        &label,
                        10.0,
                        TEXT,
                    );
                }
            }
            if mix_switch(
                ui,
                Rect::from_center_size(
                    pos2(centers[2], row.center().y),
                    vec2(40.0, MIX_BUTTON_HEIGHT),
                ),
                ui.id().with("reference-mono"),
                "Mono",
                mono,
                BLUE,
                "Fold the reference to mono in Center mode",
            ) {
                mono = !mono;
            }
            if (gain, channel, mono)
                != (
                    self.project.reference.gain,
                    self.project.reference.channel,
                    self.project.reference.mono,
                )
            {
                self.gesture();
                self.project.reference.gain = gain;
                self.project.reference.channel = channel;
                self.project.reference.mono = mono;
            }
        }

        if self.project.reference.clips.is_empty() {
            text(
                &graph,
                timeline.left_center() + vec2(12.0, 0.0),
                Align2::LEFT_CENTER,
                "Drop WAV files or audio clips here",
                12.0,
                MUTED,
            );
        }
        for index in 0..self.project.reference.clips.len() {
            let Some(reference) = self.project.reference.clips.get(index).cloned() else {
                break;
            };
            let end = reference.end(self.project.tempo);
            let bounds = g.paint_clip_rect(&graph, timeline, reference.start, end);
            let visible = bounds.intersect(timeline);
            if !visible.is_positive() {
                continue;
            }
            let mut clip = Clip::new(
                reference.name.clone(),
                end - reference.start,
                Source::Audio {
                    frames: reference.frames.clone(),
                    rate: reference.rate,
                },
            );
            clip.offset = reference.offset as f64 / f64::from(reference.rate);
            block(
                &graph,
                bounds,
                &clip,
                BLUE,
                self.reference_selected == Some(index),
                self.project.tempo,
                1.0,
                ARRANGEMENT_TITLE_HEIGHT,
            );
            let grip = ui.interact(
                visible,
                ui.id().with(("reference-clip", index)),
                Sense::click_and_drag(),
            );
            let edge_at = |x: f32| {
                let edge = (bounds.width() * 0.25).min(7.0);
                if x - bounds.left() <= edge {
                    Some(Edge::Left)
                } else if bounds.right() - x <= edge {
                    Some(Edge::Right)
                } else {
                    None
                }
            };
            if let Some(pos) = grip.hover_pos() {
                ui.ctx().set_cursor_icon(if edge_at(pos.x).is_some() {
                    CursorIcon::ResizeHorizontal
                } else {
                    CursorIcon::Grab
                });
            }
            if grip.clicked() || grip.secondary_clicked() || grip.drag_started() {
                self.reference_focused = true;
                self.reference_selected = Some(index);
                if !grip.drag_started()
                    && let Some(pos) = ui.input(|input| input.pointer.interact_pos())
                {
                    let beat = self.arrange_snap(
                        g.beat(pos.x),
                        ui.input(|input| input.modifiers.alt),
                        None,
                    );
                    self.arrange_seek(Some(beat.clamp(0.0, MAX_BEAT - crate::project::MIN_BEATS)));
                }
            }
            if grip.drag_started() {
                let edge = ui
                    .input(|input| input.pointer.press_origin())
                    .and_then(|pos| edge_at(pos.x));
                ui.ctx()
                    .data_mut(|data| data.insert_temp(grip.id, (reference.clone(), edge)));
            }
            if (grip.dragged() || grip.drag_stopped())
                && let Some(delta) = grip.total_drag_delta()
                && let Some((base, edge)) = ui.ctx().data(|data| {
                    data.get_temp::<(crate::project::ReferenceAudio, Option<Edge>)>(grip.id)
                })
            {
                if grip.dragged() {
                    ui.ctx().set_cursor_icon(if edge.is_some() {
                        CursorIcon::ResizeHorizontal
                    } else {
                        CursorIcon::Grabbing
                    });
                }
                let shift = f64::from(delta.x / g.zoom);
                let bypass = ui.input(|input| input.modifiers.alt);
                let source_unit = self.project.tempo / (60.0 * f64::from(base.rate));
                let mut next = base.clone();
                match edge {
                    Some(Edge::Left) => {
                        let target = self.arrange_snap(base.start + shift, bypass, None).max(0.0);
                        let frames = ((target - base.start) / source_unit).round() as isize;
                        let earliest = (base.start / source_unit).floor() as usize;
                        let frames = frames.clamp(
                            -(base.offset.min(earliest) as isize),
                            base.length as isize - 1,
                        );
                        next.start = (base.start + frames as f64 * source_unit).max(0.0);
                        next.offset = (base.offset as isize + frames) as usize;
                        next.length = (base.length as isize - frames) as usize;
                    }
                    Some(Edge::Right) => {
                        let target = self
                            .arrange_snap(base.end(self.project.tempo) + shift, bypass, None)
                            .min(MAX_BEAT);
                        next.length = base
                            .frame_at_beat(target, self.project.tempo)
                            .clamp(1, base.frames.len() - base.offset);
                    }
                    None => {
                        next.start = self
                            .arrange_snap(base.start + shift, bypass, None)
                            .clamp(0.0, MAX_BEAT - crate::project::MIN_BEATS)
                    }
                }
                if (next.start, next.offset, next.length)
                    != (reference.start, reference.offset, reference.length)
                {
                    self.gesture();
                    self.project.reference.clips[index] = next;
                }
            }
            grip.context_menu(|ui| {
                for (label, key) in [
                    ("Split at cursor", egui::Key::E),
                    ("Cut", egui::Key::X),
                    ("Copy", egui::Key::C),
                    ("Duplicate", egui::Key::D),
                    ("Delete", egui::Key::Delete),
                ] {
                    if text_button(ui, label).clicked() {
                        self.reference_selected = Some(index);
                        self.reference_edit(ui.ctx(), key);
                        ui.close();
                        break;
                    }
                }
            });
        }
        if self.playing() {
            graph.vline(
                play_x,
                timeline.y_range(),
                Stroke::new(1.0_f32, self.playhead_ink()),
            );
        }
    }

    pub(super) fn arrange_cursor_status(&self) -> String {
        self.arrange.range.map_or_else(
            || format!("Edit cursor  {}", timecode(self.arrange.cursor.beat)),
            |span| {
                let (start, end) = span.bounds();
                format!(
                    "{}  →  {}   ·   {:.3} beats",
                    timecode(start),
                    timecode(end),
                    end - start
                )
            },
        )
    }

    pub(super) fn arrange_cursor_compact(&self) -> String {
        self.arrange.range.map_or_else(
            || format!("Edit {}", timecode(self.arrange.cursor.beat)),
            |span| {
                let (start, end) = span.bounds();
                format!("{:.2} beats", end - start)
            },
        )
    }

    pub(super) fn arrange_grid_status(&self) -> String {
        let grid = self.arrange.grid;
        if grid == Grid::Off {
            return "Snap off".into();
        }
        let subdivision = if grid == Grid::Adaptive {
            let step = grid.step(self.zoom);
            if step > 4.0 {
                format!("{:.0} bars", step / 4.0)
            } else {
                Grid::Fixed(step).label().into()
            }
        } else {
            grid.label().into()
        };
        format!(
            "Grid  {}{}{}",
            subdivision,
            if self.arrange.triplets { " T" } else { "" },
            if grid == Grid::Adaptive {
                "  ·  Adaptive"
            } else {
                ""
            }
        )
    }

    fn paint_overview(&self, p: &Painter, g: &Geometry) {
        let Some(r) = g.overview else { return };
        let base = Rect::from_min_max(
            pos2(g.body.left(), r.top() - 4.0),
            pos2(g.body.right(), g.ruler.top()),
        );
        let palette = control_skin::palette(p.ctx());
        p.rect_filled(base, 0, palette.shell);
        let p2 = p.with_clip_rect(r);
        p2.rect_filled(r, 3, palette.canvas);
        let row = (r.height() - 4.0) / self.project.tracks.len().max(1) as f32;
        let map = |b: f64| r.left() + r.width() * (b / g.limit) as f32;
        for (i, track) in self.project.tracks.iter().enumerate() {
            let top = r.top() + 2.0 + i as f32 * row;
            for region in &track.regions {
                let x = map(region.start);
                let end = map(region.start + region.clip.beats);
                p2.rect_filled(
                    Rect::from_min_max(
                        pos2(x, top),
                        pos2(end.max(x + 1.0), top + (row - 1.0).max(0.5)),
                    ),
                    1,
                    track_color(track.color).gamma_multiply(0.81),
                );
            }
        }
        let x = map(g.origin);
        let end = map(g.beat(g.timeline.right()));
        let view = Rect::from_min_max(pos2(x, r.top()), pos2(end, r.bottom())).intersect(r);
        if view.is_positive() {
            p2.rect_filled(view, 2, Color32::from_white_alpha(10));
            p2.rect_stroke(
                view,
                2,
                Stroke::new(1.0_f32, palette.focus_border().gamma_multiply(0.85)),
                StrokeKind::Inside,
            );
        }
        if self.playing() {
            p2.vline(map(self.beat()), r.y_range(), Stroke::new(1.0_f32, BLUE));
        }
        round_content(p, r, 3, palette.shell);
    }

    fn ruler_controls(&mut self, ui: &mut Ui, g: &Geometry) {
        use icons::{Icon, button};
        let at = pos2(
            g.ruler.right() + 8.0,
            g.ruler.center().y - icons::BUTTON_SIZE.y * 0.5,
        );
        let rect = Rect::from_min_size(at, vec2(HEAD - 16.0, icons::BUTTON_SIZE.y));
        let mut buttons = ui.new_child(
            UiBuilder::new()
                .id_salt("arrangement-ruler-controls")
                .max_rect(rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        buttons.spacing_mut().item_spacing.x = 4.0;
        let ui = &mut buttons;
        let add = button(ui, Icon::Add, false, true, "Add track");
        if let Some(instrument) = egui::Popup::menu(&add)
            .show(instrument_menu)
            .and_then(|popup| popup.inner)
        {
            self.add_track(instrument);
        }
        if button(
            ui,
            Icon::Split,
            false,
            true,
            "Split at edit cursor or selection edges (Ctrl+E)",
        )
        .clicked()
        {
            self.arrange_split();
        }
        if button(
            ui,
            Icon::Automation,
            self.arrange.automation,
            true,
            "Automation mode (A)",
        )
        .clicked()
        {
            self.arrange.automation = !self.arrange.automation;
        }
        if button(
            ui,
            Icon::Loop,
            false,
            true,
            "Set loop to selection (Ctrl+L)",
        )
        .clicked()
        {
            self.arrange_loop();
        }
        ui.add_space(4.0);
        for (icon, hint, direction) in [
            (Icon::Left, "Previous locator", -1.0),
            (Icon::Marker, "Add locator", 0.0),
            (Icon::Right, "Next locator", 1.0),
        ] {
            if !button(ui, icon, false, true, hint).clicked() {
                continue;
            }
            if direction == 0.0 {
                self.arrange_locator_at_cursor();
                continue;
            }
            let beat = if self.playing() {
                self.beat()
            } else {
                self.arrange.cursor.beat
            };
            let next = self
                .project
                .locators
                .iter()
                .map(|m| m.beat)
                .filter(|b| (*b - beat) * direction > MIN_BEATS)
                .min_by(|a, b| ((a - beat) * direction).total_cmp(&((b - beat) * direction)));
            let next = next.unwrap_or(if direction < 0.0 {
                0.0
            } else {
                self.project.end()
            });
            self.arrange_select(
                Point {
                    track: self.track,
                    beat: next,
                },
                false,
            );
            self.command(Command::Locate(next));
            self.arrange.follow_paused = false;
            if !(g.origin..=g.beat(g.timeline.right())).contains(&next) {
                self.origin = (next - f64::from(g.timeline.width() / g.zoom) * 0.13).max(0.0);
            }
        }
    }

    fn loop_bounds(&self) -> (f64, f64) {
        match self.arrange.preview {
            Some(Preview::Loop(a, b)) => (a, b),
            _ => (self.project.loop_start, self.project.loop_end),
        }
    }

    fn paint_ruler(&self, p: &Painter, g: &Geometry, play_x: f32, cue_x: f32) {
        let band = Rect::from_min_max(g.ruler.min, pos2(g.body.right(), g.ruler.bottom()));
        let palette = control_skin::palette(p.ctx());
        p.rect_filled(band, 0, palette.shell);
        let p = p.with_clip_rect(g.ruler);
        paint_time_grid(&p, g, g.ruler, self.visible_grid_step(), self.grid_contrast);
        let (start, end) = self.loop_bounds();
        let floor = g.ruler.bottom();
        let lo = g.x(start);
        let hi = g.x(end);
        let ink = if self.arrange.loop_focused {
            palette.ink(TEXT)
        } else if self.project.loop_on {
            palette.focus_border()
        } else {
            palette.shell.lerp_to_gamma(MUTED, 0.50)
        };
        let loop_top = g.ruler.top() + LOOP_TOP;
        let brace = Rect::from_min_max(pos2(lo, loop_top), pos2(hi, loop_top + LOOP_HEIGHT));
        if brace.is_positive() {
            p.rect(
                brace,
                1,
                ink.gamma_multiply(if self.arrange.loop_focused {
                    0.4
                } else if self.project.loop_on {
                    0.27
                } else {
                    0.12
                }),
                Stroke::new(1.0_f32, ink),
                StrokeKind::Inside,
            );
            for (x, inward) in [(lo, 1.0), (hi, -1.0)] {
                p.line_segment(
                    [
                        pos2(x, brace.bottom() - 1.0),
                        pos2(x + inward * 4.0, brace.center().y - 1.0),
                    ],
                    Stroke::new(1.0_f32, ink),
                );
            }
        }
        for (i, loc) in self.project.locators.iter().enumerate() {
            let b = if let Some(Preview::Locator(idx, beat)) = self.arrange.preview
                && idx == i
            {
                beat
            } else {
                loc.beat
            };
            let rect = g.locator_rect(b, &loc.name);
            if !rect.intersects(g.ruler) {
                continue;
            }
            let selected = (self.arrange.cursor.beat - b).abs() < MIN_BEATS;
            let fill = if selected {
                palette.selected()
            } else {
                palette.panel.lerp_to_gamma(BLUE, 0.16)
            };
            p.rect_filled(rect, 2, fill);
            p.vline(
                rect.left(),
                rect.y_range(),
                Stroke::new(2.0_f32, BLUE.gamma_multiply(0.78)),
            );
            text(
                &p.with_clip_rect(rect.intersect(g.ruler)),
                rect.left_center() + vec2(6.0, 0.0),
                Align2::LEFT_CENTER,
                &loc.name,
                10.5,
                TEXT,
            );
        }
        let tick_floor = g.ruler.top() + LOOP_TOP;
        let mut bar = 4.0;
        while bar * f64::from(g.zoom) < 31.0 {
            bar *= 2.0;
        }
        let labels = if g.zoom >= 65.0 { 1.0 } else { bar };
        let ticks = if g.zoom >= 90.0 {
            0.25
        } else if g.zoom >= 9.0 {
            1.0
        } else {
            bar
        };
        for i in (g.origin / ticks).ceil() as usize
            ..=(g.beat(g.ruler.right()).min(MAX_BEAT) / ticks).floor() as usize
        {
            let b = i as f64 * ticks;
            let x = g.pixel_x(&p, b);
            let downbeat = b % 4.0 == 0.0;
            let long = downbeat || b % labels == 0.0;
            if i != 0 {
                p.vline(
                    x,
                    tick_floor - if long { 7.0 } else { 4.0 }..=tick_floor,
                    Stroke::new(1.0_f32, if long { MUTED } else { LINE }),
                );
            }
            if b % labels == 0.0 {
                let label = if downbeat {
                    format!("{}", b as usize / 4 + 1)
                } else {
                    format!("{}.{}", b as usize / 4 + 1, b as usize % 4 + 1)
                };
                text(
                    &p,
                    pos2(x + 5.0, g.ruler.top() + 7.0),
                    Align2::LEFT_CENTER,
                    label,
                    11.0,
                    MUTED,
                );
            }
        }
        p.add(egui::Shape::convex_polygon(
            vec![
                pos2(cue_x - 4.0, floor - 9.0),
                pos2(cue_x + 4.0, floor - 9.0),
                pos2(cue_x, floor),
            ],
            CURSOR,
            Stroke::NONE,
        ));
        if (g.ruler.left() - 1.0..=g.ruler.right() + 1.0).contains(&play_x) {
            let head = g.playhead_rect(play_x);
            let tip = pos2(play_x, head.bottom());
            let ink = palette.ink(self.playhead_ink());
            p.add(egui::Shape::line(
                vec![tip, pos2(play_x, floor)],
                Stroke::new(1.0 / p.pixels_per_point(), ink),
            ));
            p.add(egui::Shape::convex_polygon(
                vec![head.left_top(), head.right_top(), tip],
                ink,
                Stroke::NONE,
            ));
        }
        if let Some(beat) = self.arrange.seek_preview {
            let side = if play_x + 72.0 <= g.ruler.right() {
                1.0
            } else {
                -1.0
            };
            let x = (play_x + side * 42.0).clamp(g.ruler.left() + 30.0, g.ruler.right() - 30.0);
            let pill = Rect::from_center_size(pos2(x, g.ruler.top() + 8.0), vec2(60.0, 15.0));
            p.rect_filled(pill, 4, BLUE);
            text(
                &p,
                pill.center(),
                Align2::CENTER_CENTER,
                timecode(beat),
                10.0,
                CANVAS,
            );
        }
    }

    fn visible_grid_step(&self) -> f64 {
        let step = if self.arrange.grid == Grid::Off {
            4.0
        } else {
            self.arrange_step()
        };
        let width = step * f64::from(self.zoom);
        if width < 5.0 {
            step * 2.0_f64.powf((5.0 / width).log2().ceil())
        } else {
            step
        }
    }

    fn paint_track_head(&mut self, ui: &mut Ui, p: &Painter, g: &Geometry, t: usize) {
        let master = t == MASTER_CHANNEL;
        let row = g.channel_row(t).round_to_pixels(p.pixels_per_point());
        let head = Rect::from_min_size(
            pos2(g.timeline.right(), row.top()),
            vec2(HEAD, row.height()),
        );
        let palette = control_skin::palette(ui.ctx());
        let head_area = head.intersect(if master { g.master } else { g.body });
        let p = p.with_clip_rect(head_area);
        let track = self.project.tracks.get(t);
        let color = track.map_or(AMBER, |track| track_color(track.color));
        let instrument = track.and_then(|track| track.instrument);
        let name = track
            .map_or("Master", |track| track.name.as_str())
            .to_owned();
        let (mut gain, mut pan, mut mute, mut solo) = track
            .map_or((self.project.master, 0.0, false, false), |track| {
                (track.gain, track.pan, track.mute, track.solo)
            });
        let original = (gain, pan, mute, solo);
        let selected = if master {
            self.device_master
        } else {
            !self.device_master && self.track == t
        };
        let background = if selected {
            palette.selected().lerp_to_gamma(color, 0.48)
        } else {
            palette
                .shell
                .lerp_to_gamma(color, if master { 0.15 } else { 0.29 })
        };
        let control_fill = background.lerp_to_gamma(palette.panel, 0.54);
        let divider = if palette.bright() {
            control_fill.lerp_to_gamma(Color32::BLACK, 0.16)
        } else {
            control_fill.lerp_to_gamma(palette.ink(MUTED), 0.22)
        };
        p.rect_filled(head, 0, background);
        if !master {
            let pixel = 1.0 / p.pixels_per_point();
            p.hline(
                head.x_range(),
                p.round_to_pixel_center(head.bottom() - pixel * 0.5),
                Stroke::new(pixel, divider),
            );
        }
        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt(("arrange-track", t))
                .max_rect(head),
        );
        child.set_clip_rect(head_area);
        let origin = head.min;
        let title = row_title_rect(&p, head, TRACK_TITLE_HEIGHT);
        let control_top = title.bottom() - origin.y;
        let show_meter = row.height() >= 74.0;
        let meter_band_height = 15.0;
        let control_bottom = if show_meter {
            row.height() - meter_band_height
        } else {
            row.height() - 5.0
        };
        let height = control_bottom - control_top;
        let face = if height >= MIX_KNOB_WITH_LABEL {
            Some(RotaryFace::Knob)
        } else if height >= MIX_BUTTON_HEIGHT + 2.0 {
            Some(RotaryFace::Value)
        } else {
            None
        };
        let title_only = master && face.is_none();
        let title = if title_only { head } else { title };
        let title_y = title.center().y - origin.y;
        let header =
            Rect::from_min_size(origin + vec2(28.0, 2.0), vec2(HEAD - 71.0, title_y + 10.0))
                .intersect(head_area);
        let response = child.interact(header, child.id().with("name"), Sense::click());
        if master {
            self.select_master_channel(response.clone());
            response.context_menu(|ui| self.master_channel_menu(ui));
        } else {
            if response.clicked() {
                self.arrange_select(
                    Point {
                        track: t,
                        beat: self.arrange.cursor.beat,
                    },
                    false,
                );
            }
            if response.double_clicked() {
                self.show_detail(DetailPane::Devices, false);
            }
            response
                .info_tip(&name)
                .context_menu(|ui| self.track_menu(ui, t));
        }

        let fold = Rect::from_min_size(origin + vec2(5.0, title_y - 11.0), vec2(22.0, 22.0))
            .intersect(head_area);
        let control = child.interact(fold, child.id().with("fold"), Sense::click());
        let folded = face.is_none();
        let c = origin + vec2(15.0, title_y);
        let caret = if folded {
            [(-2.0, -3.5), (2.0, 0.0), (-2.0, 3.5)]
        } else {
            [(-3.5, -2.0), (0.0, 2.0), (3.5, -2.0)]
        };
        p.add(egui::Shape::line(
            caret.map(|(x, y)| c + vec2(x, y)).to_vec(),
            Stroke::new(1.25_f32, MUTED),
        ));
        if control
            .info_tip("Fold or unfold · Alt-click all tracks")
            .clicked()
        {
            self.arrange.fit_height = false;
            let value = if folded { ROW } else { MIN_ROW };
            if ui.input(|i| i.modifiers.alt) {
                self.arrange.heights.fill(value);
                self.arrange_set_master_height(value);
            } else if master {
                self.arrange_set_master_height(value);
            } else {
                self.arrange.heights[t] = value;
            }
        }
        let bounced = self
            .project
            .bounces
            .iter()
            .any(|origin| origin.rendered == t);
        let title_right = head.right() - if bounced { 62.0 } else { 45.0 };
        row_title_text(&p, title.with_max_x(title_right), &name, 29.0, 13.0);
        if bounced {
            let badge = Rect::from_center_size(
                pos2(head.right() - 52.0, title.center().y),
                vec2(12.0, 15.0),
            );
            p.text(
                badge.center(),
                egui::Align2::CENTER_CENTER,
                "B",
                egui::FontId::monospace(10.0),
                palette.ink(MUTED),
            );
            child
                .interact(
                    badge.intersect(head_area),
                    child.id().with("bounce-source"),
                    Sense::hover(),
                )
                .info_tip("Bounce with recoverable source");
        }
        if !title_only {
            row_title_divider(&p, title, divider);
        }
        let rect = |x, y, w, h| Rect::from_min_size(origin + vec2(x, y), vec2(w, h));
        let seam = Stroke::new(1.0 / p.pixels_per_point(), divider);
        let number = (!master).then(|| {
            let badge = rect(HEAD - 38.0, title_y - 10.0, 28.0, 20.0);
            let response = child
                .interact(
                    badge.intersect(head_area),
                    child.id().with("channel-number"),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.clicked() {
                mute = !mute;
            }
            (badge, response)
        });
        let has_arm = !master && instrument.is_none();
        if let Some(face) = face {
            let strip = rect(
                1.0,
                control_top,
                HEAD - 1.0,
                (row.height() - control_top).max(0.0),
            );
            p.rect_filled(strip, 0, control_fill);
            let button_h = MIX_BUTTON_HEIGHT;
            let button_y = control_top + (height - button_h) * 0.5;
            let group_edge = if master { 127.0 } else { 104.0 };
            p.vline(
                origin.x + group_edge,
                strip.top()..=origin.y + control_bottom,
                seam,
            );
            if master {
                let full = face == RotaryFace::Knob;
                let position = if full {
                    control_top + (height - 44.0) * 0.5
                } else {
                    button_y
                };
                let (dim_width, mono_width, ab_width) = if full {
                    (34.0, 42.0, 33.0)
                } else {
                    (29.0, 35.0, 27.0)
                };
                let dim_x = 6.0;
                let mono_x = dim_x + dim_width + 3.0;
                let ab_x = mono_x + mono_width + 3.0;
                if mix_switch(
                    &child,
                    rect(dim_x, position, dim_width, button_h),
                    child.id().with("dim"),
                    "DIM",
                    self.monitor_dim,
                    AMBER,
                    &format!("DIM monitoring by {:.0} dB", -self.monitor_dim_db),
                ) {
                    self.monitor_dim = !self.monitor_dim;
                }
                if mix_switch(
                    &child,
                    rect(mono_x, position, mono_width, button_h),
                    child.id().with("mono"),
                    "Mono",
                    self.monitor_mono,
                    BLUE,
                    "Check the Master mix in mono · The reference stays stereo",
                ) {
                    self.monitor_mono = !self.monitor_mono;
                }
                let b = self.reference_b && !self.project.reference.clips.is_empty();
                if mix_switch(
                    &child,
                    rect(ab_x, position, ab_width, button_h),
                    child.id().with("reference-ab"),
                    if b { "B" } else { "A/B" },
                    b,
                    BLUE,
                    "A/B monitor source · A is the mix · B is the dry reference",
                ) {
                    if !self.project.reference.clips.is_empty() {
                        self.reference_b = !b;
                    } else {
                        self.reference_visible = true;
                    }
                }
                let arrow = if full {
                    rect(ab_x, position + button_h + 3.0, ab_width, 18.0)
                } else {
                    rect(ab_x + ab_width + 3.0, position, 20.0, button_h)
                };
                if mix_switch(
                    &child,
                    arrow,
                    child.id().with("reference-lane"),
                    "",
                    self.reference_visible,
                    BLUE,
                    "Show or hide the reference lane",
                ) {
                    self.reference_visible = !self.reference_visible;
                }
                let c = arrow.center();
                let direction = if self.reference_visible { -1.0 } else { 1.0 };
                p.add(egui::Shape::line(
                    vec![
                        c + vec2(-4.0, -2.0 * direction),
                        c + vec2(0.0, 2.0 * direction),
                        c + vec2(4.0, -2.0 * direction),
                    ],
                    Stroke::new(1.3_f32, if self.reference_visible { BLUE } else { TEXT }),
                ));
            } else {
                if mix_switch(
                    &child,
                    rect(7.0, button_y, 28.0, button_h),
                    child.id().with("mute"),
                    "M",
                    mute,
                    BLUE,
                    "Mute track",
                ) {
                    mute = !mute;
                }
                if mix_switch(
                    &child,
                    rect(38.0, button_y, 28.0, button_h),
                    child.id().with("solo"),
                    "S",
                    solo,
                    AMBER,
                    "Solo track",
                ) {
                    solo = !solo;
                }
                if has_arm
                    && mix_switch(
                        &child,
                        rect(69.0, button_y, 28.0, button_h),
                        child.id().with("arm-audio"),
                        "R",
                        self.armed_input == Some(t),
                        CORAL,
                        "Record arm · Input routing is in Devices",
                    )
                {
                    self.arm_input(t);
                }
            }
            let split = if master { 179.0 } else { 166.0 };
            let level_x = (group_edge + split) * 0.5;
            let second_x = (split + HEAD) * 0.5;
            let diameter = MIX_KNOB_DIAMETER;
            let top = control_top + (height - MIX_KNOB_WITH_LABEL) * 0.5;
            let dial = |center: f32| match face {
                RotaryFace::Knob => rect(center - diameter * 0.5, top, diameter, diameter),
                RotaryFace::Value => rect(center - 23.0, button_y, 46.0, button_h),
            };
            let readout = |center: f32, label: String, ink| {
                if face == RotaryFace::Knob {
                    control_skin::centered_label(
                        &p,
                        rect(center - 24.0, top + diameter, 48.0, 13.0),
                        &label,
                        10.0,
                        ink,
                    );
                }
            };
            if self.arrange.automation {
                let (width, center) = if master {
                    (46.0, level_x)
                } else {
                    (112.0, (group_edge + HEAD) * 0.5)
                };
                self.channel_automation_picker(
                    &child,
                    rect(center - width * 0.5, button_y, width, button_h),
                    t,
                );
            } else {
                gain_dial(
                    &child,
                    dial(level_x),
                    child.id().with("level"),
                    &mut gain,
                    color,
                    face,
                );
                readout(level_x, gain_label(gain), TEXT);
                if !master {
                    p.vline(
                        origin.x + split,
                        strip.top()..=origin.y + control_bottom,
                        seam,
                    );
                    pan_dial(
                        &child,
                        dial(second_x),
                        child.id().with("pan"),
                        &mut pan,
                        face,
                    );
                    readout(second_x, pan_label(pan), TEXT);
                }
            }
            if master {
                p.vline(
                    origin.x + split,
                    strip.top()..=origin.y + control_bottom,
                    seam,
                );
                let before = self.monitor_trim;
                let trim = monitor_trim_dial(
                    &child,
                    dial(second_x),
                    child.id().with("monitor-trim"),
                    &mut self.monitor_trim,
                    face,
                );
                if self.library.persist_workspace
                    && (trim.drag_stopped() || before != self.monitor_trim && !trim.dragged())
                {
                    crate::browser::save_workspace_value(
                        "monitor-trim-db",
                        &self.monitor_trim.to_string(),
                    );
                }
                readout(second_x, gain_label(self.monitor_trim), BLUE);
            }
            if show_meter {
                let band = rect(0.0, control_bottom, HEAD, meter_band_height);
                p.rect_filled(band, 0, control_fill.lerp_to_gamma(palette.canvas, 0.26));
                p.hline(band.x_range(), p.round_to_pixel_center(band.top()), seam);
                let meter = band
                    .shrink2(vec2(0.0, 2.0))
                    .with_max_x(band.right() - 4.0)
                    .round_to_pixels(p.pixels_per_point());
                if master {
                    if self.output_meter(&child, meter, false).double_clicked() {
                        self.select_master();
                        self.show_detail(DetailPane::Devices, false);
                    }
                } else {
                    let solo_exists = self.project.tracks.iter().any(|track| track.solo);
                    let peaks = if mute || solo_exists && !solo {
                        [0.0; 2]
                    } else {
                        self.track_stereo(t)
                    };
                    track_stereo_strips(&p, meter, peaks, false);
                    child
                        .interact(meter, child.id().with("stereo-meter"), Sense::hover())
                        .control_info("Track Meter", "Shows the post-fader peaks for the left channel on top and the right channel below.")
                        .value_tip(format!(
                            "L  {} dBFS\nR  {} dBFS",
                            dbfs_readout(peaks[0]), dbfs_readout(peaks[1]),
                        ));
                }
            }
        }
        if let Some((badge, response)) = number {
            let on = !mute;
            let accent = Color32::from_rgb(115, 194, 142);
            let fill = if on {
                accent.lerp_to_gamma(Color32::WHITE, if response.hovered() { 0.16 } else { 0.0 })
            } else {
                palette.recess()
            };
            let border = if response.has_focus() {
                palette.focus_border()
            } else if on {
                accent.lerp_to_gamma(palette.control_border(), 0.28)
            } else {
                palette.control_border()
            };
            p.rect(
                badge,
                2,
                fill,
                Stroke::new(1.0_f32, border),
                StrokeKind::Inside,
            );
            let ink = if on {
                Color32::from_rgb(13, 40, 25)
            } else {
                TEXT
            };
            control_skin::centered_label(&p, badge, &(t + 1).to_string(), 12.0, ink);
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, on, "Track Activator")
            });
            response
                .control_info(
                    "Track Activator",
                    "Turns this track on or off. Uses the same mute state as the M button.",
                )
                .value_tip(if on { "On" } else { "Off" });
        }
        if (gain, pan, mute, solo) != original {
            self.gesture();
            if master {
                self.project.master = gain;
            } else {
                let track = &mut self.project.tracks[t];
                (track.gain, track.pan, track.mute, track.solo) = (gain, pan, mute, solo);
            }
        }
        let bottom = Rect::from_min_size(
            pos2(
                head.left() + 4.0,
                if master {
                    head.top()
                } else {
                    head.bottom() - 5.0
                },
            ),
            vec2(HEAD - 5.0, 5.0),
        )
        .intersect(head_area);
        if bottom.is_positive() {
            let resize = child
                .interact(bottom, child.id().with("height"), Sense::drag())
                .on_hover_cursor(CursorIcon::ResizeVertical);
            if resize.drag_started()
                && let Some(start) = child.input(|i| i.pointer.press_origin())
            {
                self.arrange.drag = Some(Drag {
                    kind: DragKind::Height {
                        track: t,
                        height: row.height(),
                    },
                    start,
                    active: true,
                });
            }
        }
    }

    fn channel_automation_picker(&mut self, ui: &Ui, rect: Rect, track: usize) {
        let parameter = self.channel_automation_parameter(track);
        let response = ui.interact(rect, ui.id().with("parameter"), Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, parameter.label())
        });
        control_skin::draw_switch(ui, rect, parameter.label(), true, ENVELOPE, &response);
        let response = response.info_tip("Choose automation parameter");
        egui::Popup::menu(&response).show(|ui| {
            let parameters: &[_] = if track == MASTER_CHANNEL {
                &[Parameter::Gain]
            } else {
                &[Parameter::Gain, Parameter::Pan]
            };
            for &choice in parameters {
                if ui
                    .selectable_label(parameter == choice, choice.label())
                    .clicked()
                {
                    if track != MASTER_CHANNEL {
                        self.arrange.parameters[track] = choice;
                    }
                    ui.close();
                }
            }
            if !self.project.lane(track, parameter).is_empty() {
                ui.separator();
                if text_button(ui, "Clear automation").clicked() {
                    self.edit();
                    self.project.lane_mut(track, parameter).clear();
                    ui.close();
                }
            }
        });
    }

    fn paint_fades(&self, p: &Painter, clip: &Clip, rect: Rect, handles: bool) {
        let body = fade_body(rect);
        for edge in [Edge::Left, Edge::Right] {
            let end = fade_length_point(clip, body, edge, self.project.tempo);
            let (edge_x, seconds, side) = fade_parameters(clip, body, edge);
            let span =
                body.width() * (seconds / (clip.beats * clip.unit(self.project.tempo))) as f32;
            if span > 1.5 {
                let mut curve = (0..=24)
                    .map(|step| {
                        let fraction = f64::from(step) / 24.0;
                        let direction = if edge == Edge::Left { 1.0 } else { -1.0 };
                        fade_line_point(
                            body,
                            edge_x + span * fraction as f32 * direction,
                            clip.fade_level(side, fraction * seconds),
                        )
                    })
                    .collect::<Vec<_>>();
                p.add(egui::Shape::line(
                    curve.clone(),
                    Stroke::new(1.1_f32, TEXT.gamma_multiply(0.66)),
                ));
                // Tint only the attenuation area above the curve, with a strip mesh for concave shapes.
                let mut shade = egui::Mesh::default();
                for (i, node) in curve.drain(..).enumerate() {
                    let ink = Color32::from_black_alpha(35);
                    shade.colored_vertex(pos2(node.x, body.top()), ink);
                    shade.colored_vertex(node, ink);
                    if i > 0 {
                        let j = i as u32 * 2;
                        shade.add_triangle(j - 2, j - 1, j);
                        shade.add_triangle(j - 1, j, j + 1);
                    }
                }
                p.add(egui::Shape::mesh(shade));
            }
            if handles {
                let cap = Rect::from_center_size(end, vec2(7.0, 7.0));
                p.rect_filled(cap, 1, TEXT);
                p.rect_stroke(cap, 1, Stroke::new(1.0_f32, CANVAS), StrokeKind::Outside);
                if let Some(center) = fade_curve_point(clip, body, edge, self.project.tempo) {
                    p.circle(center, 3.5, CANVAS, Stroke::new(1.2_f32, TEXT));
                }
            }
        }
    }

    fn paint_preview(&self, p: &Painter, g: &Geometry) {
        match self.arrange.preview {
            Some(Preview::Move {
                span,
                dst,
                offset,
                copy,
                allowed,
            }) => {
                let first = *span.tracks().start();
                let (start, end) = span.bounds();
                let ink = if allowed {
                    if copy { MINT } else { BLUE }
                } else {
                    Color32::LIGHT_RED
                };
                let single = self.arrange.drag.and_then(|d| {
                    if let DragKind::Translate(item) = d.kind {
                        item
                    } else {
                        None
                    }
                });
                for t in span.tracks() {
                    let n = dst.track + t - first;
                    if n >= g.rows.len() {
                        continue;
                    }
                    for (i, r) in self.project.tracks[t].regions.iter().enumerate() {
                        if single.is_some_and(|item| item != (t, i)) || !overlap(r, start, end) {
                            continue;
                        }
                        let preview = g.paint_clip_rect(
                            p,
                            g.rows[n],
                            r.start.max(start) + offset,
                            (r.start + r.clip.beats).min(end) + offset,
                        );
                        if !preview.is_positive() {
                            continue;
                        }
                        p.rect_filled(preview, 0, ink.gamma_multiply(0.34));
                        p.rect_stroke(preview, 0, Stroke::new(1.5_f32, ink), StrokeKind::Inside);
                        text(
                            &p.with_clip_rect(preview.intersect(g.timeline)),
                            preview.min + vec2(5.0, 4.0),
                            Align2::LEFT_TOP,
                            &r.clip.name,
                            10.5,
                            TEXT,
                        );
                    }
                }
            }
            Some(Preview::Clip {
                track, start, end, ..
            }) => {
                let preview = g.paint_clip_rect(p, g.rows[track], start, end);
                if !preview.is_positive() {
                    return;
                }
                let p = &p.with_clip_rect(preview);
                p.rect_stroke(preview, 0, Stroke::new(1.5_f32, MINT), StrokeKind::Inside);
                text(
                    p,
                    preview.left_bottom() + vec2(5.0, -4.0),
                    Align2::LEFT_BOTTOM,
                    format!("{:.3} beats", end - start),
                    11.0,
                    MINT,
                );
            }
            Some(Preview::Fade(track, index, edit)) => {
                let region = &self.project.tracks[track].regions[index];
                let rect = g.paint_clip_rect(
                    p,
                    g.rows[track],
                    region.start,
                    region.start + region.clip.beats,
                );
                let label = match edit.control {
                    FadeControl::Length => format!("{:.0} ms", edit.value * 1000.0),
                    FadeControl::Curve if edit.value.abs() < 0.01 => "Linear".into(),
                    FadeControl::Curve => format!("Curve {:+.2}", edit.value),
                };
                let at = rect.right_bottom() - vec2(6.0, 4.0);
                let pill = Rect::from_min_max(at - vec2(76.0, 16.0), at);
                let p = p.with_clip_rect(rect.intersect(g.timeline));
                p.rect_filled(pill, 3, CANVAS.gamma_multiply(0.87));
                text(&p, pill.center(), Align2::CENTER_CENTER, label, 10.0, TEXT);
            }
            _ => {}
        }
    }

    fn arrange_scrollbar(&mut self, ui: &mut Ui, g: &Geometry) {
        if g.max_y <= 0.0 {
            return;
        }
        let r = Rect::from_min_size(
            pos2(g.body.right() - SCROLLBAR, g.body.top()),
            vec2(SCROLLBAR, g.body.height()),
        );
        let scroll = ui.interact(r, ui.id().with("track-scrollbar"), Sense::click_and_drag());
        let height = (r.height() * r.height() / (r.height() + g.max_y)).max(27.0);
        let travel = (r.height() - height).max(1.0);
        if (scroll.clicked() || scroll.dragged())
            && let Some(p) = scroll.interact_pointer_pos()
        {
            self.arrange.y = ((p.y - r.top() - height * 0.5) / travel).clamp(0.0, 1.0) * g.max_y;
            ui.ctx().request_repaint();
        }
        let y = r.top() + travel * self.arrange.y / g.max_y;
        let thumb = Rect::from_min_size(pos2(r.left() + 2.0, y), vec2(SCROLLBAR - 3.0, height));
        if scroll.hovered() || scroll.dragged() {
            ui.painter().rect_filled(r, 0, PANEL);
        }
        ui.painter().rect_filled(
            thumb,
            3,
            if scroll.hovered() {
                MUTED
            } else {
                LINE.gamma_multiply(1.25)
            },
        );
    }
}

fn locator_width(s: &str) -> f32 {
    (s.chars().count() as f32 * 6.0 + 16.0).clamp(28.0, 140.0)
}

fn fade_body(rect: Rect) -> Rect {
    Rect::from_min_max(
        rect.left_top() + vec2(3.0, ARRANGEMENT_TITLE_HEIGHT + 3.0),
        rect.right_bottom() - vec2(3.0, 3.0),
    )
}

fn fade_parameters(clip: &Clip, body: Rect, edge: Edge) -> (f32, f64, usize) {
    if edge == Edge::Left {
        (body.left(), clip.fade_left(), 0)
    } else {
        (body.right(), clip.fade_right(), 1)
    }
}

fn fade_length_point(clip: &Clip, body: Rect, edge: Edge, tempo: f64) -> Pos2 {
    let (edge_x, length, side) = fade_parameters(clip, body, edge);
    let span = body.width() * (length / (clip.beats * clip.unit(tempo))) as f32;
    pos2(
        (edge_x + if side == 0 { span } else { -span }).clamp(body.left(), body.right()),
        body.top() + 4.0,
    )
}

fn fade_line_point(body: Rect, x: f32, gain: f32) -> Pos2 {
    pos2(x, body.bottom() - body.height() * gain)
}

fn fade_curve_point(clip: &Clip, body: Rect, edge: Edge, tempo: f64) -> Option<Pos2> {
    let (edge_x, length, side) = fade_parameters(clip, body, edge);
    let x = fade_length_point(clip, body, edge, tempo).x;
    ((x - edge_x).abs() >= 14.0).then(|| {
        fade_line_point(
            body,
            (x + edge_x) * 0.5,
            clip.fade_level(side, length * 0.5),
        )
    })
}

pub(super) fn timecode(beat: f64) -> String {
    let beat = (beat * 16.0 + 0.00001).floor() as usize;
    format!(
        "{}.{}.{}",
        beat / 64 + 1,
        (beat / 16) % 4 + 1,
        (beat / 4) % 4 + 1
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Project;
    use egui::{Event, Key, RawInput};

    fn setup() -> (Context, Workstation) {
        let mut app = Workstation::with_project(Project::demo(), None, String::new());
        app.arrange.grid = Grid::Fixed(0.25);
        app.zoom = 40.0;
        app.arrange.heights = vec![72.0; app.project.tracks.len()];
        (Context::default(), app)
    }

    fn pass(
        ctx: &Context,
        app: &mut Workstation,
        mods: Modifiers,
        events: Vec<Event>,
    ) -> CursorIcon {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 740.0));
        ctx.run(
            RawInput {
                screen_rect: Some(screen),
                modifiers: mods,
                events,
                ..Default::default()
            },
            |ctx| {
                app.arrange_keys(ctx);
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| {
                        let g = app.arrange_geometry(screen);
                        app.arrange_input(ui, &g);
                    });
            },
        )
        .platform_output
        .cursor_icon
    }

    #[test]
    fn adjacent_clip_edges_share_the_grid_boundaries_at_fractional_zoom() {
        let (ctx, mut app) = setup();
        app.origin = 0.13;
        app.zoom = 29.73;
        app.arrange.heights[0] = 91.55;
        let screen = Rect::from_min_size(pos2(0.35, 0.6), vec2(1100.0, 740.0));
        let geometry = app.arrange_geometry(screen);
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                let p = ctx.layer_painter(egui::LayerId::background());
                let row = geometry.rows[0];
                let left = geometry.paint_clip_rect(&p, row, 4.0, 8.0);
                let right = geometry.paint_clip_rect(&p, row, 8.0, 12.0);
                assert_eq!(left.right(), geometry.edge_x(&p, 8.0));
                assert_eq!(left.right(), right.left());
                assert_eq!(
                    left.y_range(),
                    row.round_to_pixels(p.pixels_per_point()).y_range()
                );
                let next = geometry.paint_clip_rect(&p, geometry.rows[1], 8.0, 12.0);
                assert_eq!(next.top(), right.bottom());

                let clip = Clip::new("Kick".into(), 4.0, Source::Midi(Vec::new()));
                for bounds in [left, right] {
                    block(
                        &p,
                        bounds,
                        &clip,
                        BLUE,
                        false,
                        120.0,
                        1.0,
                        ARRANGEMENT_TITLE_HEIGHT,
                    );
                }
                let seam = right.with_max_x(right.left() + 1.0 / p.pixels_per_point());
                assert!(ctx.graphics(|layers| {
                    layers
                        .get(p.layer_id())
                        .unwrap()
                        .all_entries()
                        .any(|entry| {
                            matches!(&entry.shape, egui::Shape::Rect(shape)
                            if shape.rect == seam && entry.clip_rect == right)
                        })
                }));
            },
        );
    }

    #[test]
    fn channel_number_toggles_mute_even_on_a_folded_track() {
        let (ctx, mut app) = setup();
        app.arrange.heights[0] = MIN_ROW;
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 740.0));
        let geometry = app.arrange_geometry(screen);
        let pos = pos2(
            geometry.timeline.right() + HEAD - 24.0,
            geometry.rows[0].top() + TRACK_TITLE_HEIGHT * 0.5,
        );
        let frame = |app: &mut Workstation, events| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(Frame::NONE)
                        .show(ctx, |ui| {
                            let p = ui.painter().clone();
                            app.paint_track_head(ui, &p, &geometry, 0);
                        });
                },
            );
        };
        let button = |pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        assert!(!app.project.tracks[0].mute);
        frame(&mut app, vec![]);
        frame(&mut app, vec![Event::PointerMoved(pos), button(true)]);
        frame(&mut app, vec![button(false)]);
        assert!(app.project.tracks[0].mute);
        app.undo(false);
        assert!(!app.project.tracks[0].mute);
    }

    #[test]
    fn folding_master_closes_the_reference_lane() {
        let (ctx, mut app) = setup();
        app.select_master();
        app.reference_visible = true;
        app.reference_focused = true;
        app.reference_selected = Some(0);
        let _ = ctx.run(
            RawInput {
                events: vec![Event::Key {
                    key: Key::U,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ctx| app.arrange_keys(ctx),
        );
        assert_eq!(app.arrange.master_height, MIN_ROW);
        assert!(!app.reference_visible && !app.reference_focused);
        assert!(app.reference_selected.is_none());
    }

    #[test]
    fn clip_and_track_titles_keep_their_separate_heights_at_fractional_scaling() {
        let (ctx, mut app) = setup();
        ctx.set_pixels_per_point(1.25);
        let screen = Rect::from_min_size(pos2(0.35, 0.65), vec2(1100.0, 650.0));
        let geometry = app.arrange_geometry(screen);
        let mut expected = None;
        let output = ctx.run(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| {
                        let p = ui.painter().clone();
                        let bounds = geometry.paint_clip_rect(&p, geometry.rows[0], 0.0, 3.0);
                        let clip = Clip::new("Clip header".into(), 3.0, Source::Midi(Vec::new()));
                        block(
                            &p,
                            bounds,
                            &clip,
                            BLUE,
                            false,
                            120.0,
                            1.0,
                            ARRANGEMENT_TITLE_HEIGHT,
                        );
                        app.paint_track_head(ui, &p, &geometry, 0);
                        let scale = p.pixels_per_point();
                        let y = (bounds.top() * scale).round();
                        expected = Some((scale, y, bounds.right(), geometry.timeline.right()));
                    });
            },
        );
        let (scale, y, clip_right, track_left) = expected.unwrap();
        assert_eq!(scale, 1.25);
        let divider =
            |shape: &egui::epaint::ClippedShape, edge: f32, right: bool, title_height: f32| {
                matches!(&shape.shape, egui::Shape::Rect(rect) if
                   ((if right { rect.rect.right() } else { rect.rect.left() }) - edge).abs() < 0.001
                && (rect.rect.bottom() * scale - y - (title_height * scale).round()).abs() < 0.001
                && (rect.rect.height() * scale - 1.0).abs() < 0.001)
            };
        assert!(output.shapes.iter().any(|shape| divider(
            shape,
            clip_right,
            true,
            ARRANGEMENT_TITLE_HEIGHT
        )));
        assert!(output.shapes.iter().any(|shape| divider(
            shape,
            track_left,
            false,
            TRACK_TITLE_HEIGHT
        )));
    }

    #[test]
    fn channel_controls_keep_their_size_then_switch_to_fields_and_hide() {
        let (ctx, mut app) = setup();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 740.0));
        for (height, control_size) in [
            (120.0, Some(vec2(33.0, 33.0))),
            (98.0, Some(vec2(33.0, 33.0))),
            (66.0, Some(vec2(46.0, 23.0))),
            (MIN_ROW, None),
        ] {
            app.arrange.heights[0] = height;
            app.arrange.master_height = height;
            for pass in 0..2 {
                let _ = ctx.run(
                    RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default()
                            .frame(Frame::NONE)
                            .show(ctx, |ui| {
                                let geometry = app.arrange_geometry(screen);
                                for (track, secondary, button) in
                                    [(0, "pan", "mute"), (MASTER_CHANNEL, "monitor-trim", "dim")]
                                {
                                    let painter = ui.painter().clone();
                                    app.paint_track_head(ui, &painter, &geometry, track);
                                    let channel =
                                        ui.id().with(egui::Id::new(("arrange-track", track)));
                                    let size = |name| {
                                        ctx.read_response(channel.with(name)).map(|r| r.rect.size())
                                    };
                                    if pass == 1 {
                                        assert_eq!(size("level"), control_size);
                                        assert_eq!(size(secondary), control_size);
                                        assert_eq!(
                                            size(button).map(|size| size.y),
                                            control_size.map(|_| MIX_BUTTON_HEIGHT)
                                        );
                                    }
                                }
                            });
                    },
                );
            }
        }
    }

    #[test]
    fn arrangement_cursor_matches_the_edit_under_the_pointer() {
        let (ctx, mut app) = setup();
        let geometry = app.arrange_geometry(Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 740.0)));
        let body = pos2(geometry.x(2.0), geometry.rows[0].center().y);
        let title = pos2(body.x, geometry.rows[0].top() + 7.0);
        let hover = |app: &mut Workstation, at| {
            pass(&ctx, app, Modifiers::NONE, vec![Event::PointerMoved(at)]);
            pass(&ctx, app, Modifiers::NONE, vec![Event::PointerMoved(at)])
        };
        assert_eq!(hover(&mut app, body), CursorIcon::Default);
        let pan = Modifiers::CTRL | Modifiers::COMMAND | Modifiers::ALT;
        assert_eq!(pass(&ctx, &mut app, pan, vec![]), CursorIcon::Grab);
        assert_eq!(
            pass(&ctx, &mut app, Modifiers::NONE, vec![]),
            CursorIcon::Default
        );
        assert_eq!(hover(&mut app, title), CursorIcon::Grab);
        app.arrange
            .parameters
            .resize(app.project.tracks.len(), Parameter::Gain);
        app.arrange.automation = true;
        assert_eq!(hover(&mut app, body), CursorIcon::None);
    }

    fn pointer(ctx: &Context, app: &mut Workstation, x: f32, y: f32, down: bool, mods: Modifiers) {
        let pos = pos2(x, y);
        pass(
            ctx,
            app,
            mods,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: down,
                    modifiers: mods,
                },
            ],
        );
    }

    fn press_key(ctx: &Context, app: &mut Workstation, key: Key, mods: Modifiers) {
        pass(
            ctx,
            app,
            mods,
            vec![Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: mods,
            }],
        );
    }

    #[test]
    fn ruler_cue_uses_the_same_start_as_a_time_selection_in_either_direction() {
        let (ctx, mut app) = setup();
        let mods = Modifiers::NONE;
        pass(&ctx, &mut app, mods, vec![]);
        let g = app.arrange_geometry(Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 740.0)));
        let y = g.rows[0].center().y;
        for (from, to) in [(2.0, 3.5), (3.5, 2.0)] {
            pointer(&ctx, &mut app, g.x(from), y, true, mods);
            pass(
                &ctx,
                &mut app,
                mods,
                vec![Event::PointerMoved(pos2(g.x(to), y))],
            );
            pointer(&ctx, &mut app, g.x(to), y, false, mods);
            assert_eq!(app.arrange.cursor.beat, to);
            assert_eq!(app.arrange.range.unwrap().bounds(), (2.0, 3.5));
            assert_eq!(app.arrange_play_start(), 2.0);
        }
    }

    #[test]
    fn dragging_the_bar_labels_moves_the_needle_without_moving_the_grid() {
        let (ctx, mut app) = setup();
        let mods = Modifiers::NONE;
        pass(&ctx, &mut app, mods, vec![]);
        let g = app.arrange_geometry(Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 740.0)));
        let y = g.ruler.top() + 7.0;
        let prior = (app.origin, app.zoom);
        pointer(&ctx, &mut app, 160.0, y, true, mods);
        assert_eq!(app.arrange.seek_preview, Some(4.0));
        pass(
            &ctx,
            &mut app,
            mods,
            vec![Event::PointerMoved(pos2(260.0, y + 8.0))],
        );
        assert_eq!(app.arrange.seek_preview, Some(6.5));
        pointer(&ctx, &mut app, 260.0, y + 8.0, false, mods);
        assert!(app.arrange.drag.is_none());
        assert!(app.arrange.seek_preview.is_none());
        assert_eq!(app.arrange.cursor.beat, 6.5);
        assert_eq!((app.origin, app.zoom), prior);
    }

    #[test]
    fn clicking_the_ruler_outside_the_needle_jumps_to_the_requested_beat() {
        let (ctx, mut app) = setup();
        let mods = Modifiers::NONE;
        pass(&ctx, &mut app, mods, vec![]);
        let g = app.arrange_geometry(Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 740.0)));
        let y = g.ruler.top() + 7.0;
        let x = g.x(5.125);
        pointer(&ctx, &mut app, x, y, true, mods);
        assert_eq!(app.arrange.cursor.beat, 0.0);
        pointer(&ctx, &mut app, x, y, false, mods);
        assert_eq!(app.arrange.cursor.beat, 5.125);
        assert!(app.arrange.seek_preview.is_none());
    }

    #[test]
    fn clicking_and_dragging_the_ruler_seeks_without_creating_a_time_range() {
        let (ctx, mut app) = setup();
        let mods = Modifiers::NONE;
        pass(&ctx, &mut app, mods, vec![]);
        let g = app.arrange_geometry(Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 740.0)));
        let y = g.ruler.bottom() - 12.0;
        pointer(&ctx, &mut app, 160.0, y, true, mods);
        assert_eq!(app.arrange.seek_preview, Some(4.0));
        pass(
            &ctx,
            &mut app,
            mods,
            vec![Event::PointerMoved(pos2(220.0, y))],
        );
        assert_eq!(app.arrange.seek_preview, Some(5.5));
        pointer(&ctx, &mut app, 220.0, y, false, mods);
        assert!(app.arrange.seek_preview.is_none());
        assert_eq!(app.arrange.cursor.beat, 5.5);
        assert!(app.arrange.range.is_none());
    }

    #[test]
    fn ruler_overlays_stay_draggable_when_they_share_a_beat() {
        let (_, mut app) = setup();
        let g = app.arrange_geometry(Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 740.0)));
        let index = 0;
        let beat = app.project.locators[index].beat;
        app.project.loop_start = beat;
        app.project.loop_end = beat + 4.0;
        app.arrange.seek_preview = Some(beat);
        let x = g.x(beat);
        let locator = g.locator_rect(beat, &app.project.locators[index].name);
        let head = g.playhead_rect(x);
        assert!(matches!(
            app.ruler_press(&g, head.center()),
            DragKind::Playhead {
                launch_on_click: false
            }
        ));
        assert!(matches!(
            app.ruler_press(&g, locator.center()),
            DragKind::Locator(0)
        ));
        assert!(matches!(
            app.ruler_press(&g, pos2(x + 1.0, g.ruler.top() + LOOP_TOP + 2.0)),
            DragKind::Loop {
                edge: Some(Edge::Left),
                ..
            }
        ));
    }

    #[test]
    fn library_asset_drops_on_the_timeline_point_with_headers_on_the_right() {
        let (ctx, mut app) = setup();
        let mods = Modifiers::NONE;
        pass(&ctx, &mut app, mods, vec![]);
        let x = 40.0 * 3.0;
        let g = app.arrange_geometry(Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 740.0)));
        let y = g.rows[4].center().y;
        pointer(&ctx, &mut app, x, y, true, mods);
        egui::DragAndDrop::set_payload(&ctx, AssetKey::Region(4, 0));
        pass(
            &ctx,
            &mut app,
            mods,
            vec![Event::PointerMoved(pos2(x + 40.0, y))],
        );
        pointer(&ctx, &mut app, x + 40.0, y, false, mods);
        assert!(
            app.project.tracks[4]
                .regions
                .iter()
                .any(|r| r.start == 4.0 && r.clip.name == "Station air")
        );
    }

    #[test]
    fn fade_drag_previews_and_commits_as_one_undo_step() {
        let (_, mut app) = setup();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 740.0));
        let geometry = app.arrange_geometry(screen);
        let region = &app.project.tracks[4].regions[0];
        let start = region.start;
        let original = region.clip.fade_left();
        let rect = geometry.rect(4, start, start + region.clip.beats);
        let grip = fade_length_point(&region.clip, fade_body(rect), Edge::Left, app.project.tempo);
        let kind = DragKind::Fade(4, 0, Edge::Left, FadeControl::Length);
        app.drag_update(
            &geometry,
            Drag {
                kind,
                start: grip,
                active: true,
            },
            grip + vec2(40.0, 0.0),
            Modifiers::NONE,
        );
        let Some(Preview::Fade(4, 0, edit)) = app.arrange.preview else {
            panic!("Expected fade preview");
        };
        assert!(edit.value > original);
        assert_eq!(app.project.tracks[4].regions[0].clip.fade_left(), original);
        let mut draft = app.project.tracks[4].regions[0].clip.clone();
        edit.apply(&mut draft);
        assert!(
            draft.fade_gain(
                edit.value * 0.5,
                draft.beats * draft.unit(app.project.tempo)
            ) < 1.0
        );
        app.drag_commit(kind);
        assert_eq!(
            app.project.tracks[4].regions[0].clip.fade_left(),
            edit.value
        );
        app.undo(false);
        assert_eq!(app.project.tracks[4].regions[0].clip.fade_left(), original);
    }

    #[test]
    fn master_channel_shares_row_sizing_and_folds_in_place() {
        let (ctx, mut app) = setup();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 740.0));
        app.arrange.heights.fill(ROW);
        let geometry = app.arrange_geometry(screen);
        assert_eq!(geometry.master.height(), geometry.rows[0].height());
        assert_eq!(geometry.master.bottom(), screen.bottom());
        app.select_master();

        press_key(&ctx, &mut app, Key::U, Modifiers::NONE);
        let folded = app.arrange_geometry(screen);
        assert_eq!(folded.master.height(), MIN_ROW);
        assert_eq!(folded.master.bottom(), geometry.master.bottom());
        assert_eq!(folded.rows[0].height(), ROW);

        let start = folded.master.right_top();
        app.drag_update(
            &folded,
            Drag {
                kind: DragKind::Height {
                    track: MASTER_CHANNEL,
                    height: MIN_ROW,
                },
                start,
                active: true,
            },
            start - vec2(0.0, 54.0),
            Modifiers::NONE,
        );
        let grown = app.arrange_geometry(screen);
        assert_eq!(grown.master.height(), MIN_ROW + 54.0);
        assert_eq!(grown.master.bottom(), geometry.master.bottom());
        assert_eq!(grown.timeline.bottom(), grown.master.top());

        app.arrange.fit_height = true;
        let fit = app.arrange_geometry(screen);
        assert!((fit.master.height() - fit.rows[0].height()).abs() < 0.001);
    }

    #[test]
    fn master_automation_is_editable_and_survives_deleting_a_track() {
        let (ctx, mut app) = setup();
        app.arrange.automation = true;
        pass(&ctx, &mut app, Modifiers::NONE, vec![]);
        // The fixed Master lane precedes the timeline footer at this test viewport size.
        let y = 740.0 - ROW * 0.5;
        pointer(&ctx, &mut app, 80.0, y, true, Modifiers::NONE);
        pointer(&ctx, &mut app, 80.0, y, false, Modifiers::NONE);
        assert!(app.device_master);
        let before = app.project.lane(MASTER_CHANNEL, Parameter::Gain).to_vec();
        assert_eq!(before.len(), 2);
        app.remove_track(0);
        assert!(app.project.validate());
        let after = app.project.lane(MASTER_CHANNEL, Parameter::Gain);
        assert_eq!(after.len(), before.len());
        assert_eq!(after[1].beat, before[1].beat);
        assert_eq!(after[1].value, before[1].value);
    }

    #[test]
    fn automation_point_drag_preserves_edits_as_one_undo_step() {
        let (ctx, mut app) = setup();
        app.arrange.automation = true;
        app.arrange.parameters = vec![Parameter::Gain; app.project.tracks.len()];
        pass(&ctx, &mut app, Modifiers::NONE, vec![]);
        let x1 = 80.0;
        let g = app.arrange_geometry(Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 740.0)));
        let y1 = g.rows[0].top() + 42.0;
        pointer(&ctx, &mut app, x1, y1, true, Modifiers::NONE);
        pointer(&ctx, &mut app, x1, y1, false, Modifiers::NONE);
        let initial = app.project.lane(0, Parameter::Gain);
        assert_eq!(initial.len(), 2);
        assert_eq!(initial[1].beat, 2.0);
        let previous = initial[1].value;
        pointer(&ctx, &mut app, x1, y1, true, Modifiers::NONE);
        let x2 = 160.0;
        let y2 = y1 - 19.0;
        pass(
            &ctx,
            &mut app,
            Modifiers::NONE,
            vec![Event::PointerMoved(pos2(x2, y2))],
        );
        pointer(&ctx, &mut app, x2, y2, false, Modifiers::NONE);
        let edited = app.project.lane(0, Parameter::Gain);
        assert_eq!(edited.len(), 2);
        assert_eq!(edited[1].beat, 4.0);
        assert!(edited[1].value > previous);
        app.undo(false);
        let initial = app.project.lane(0, Parameter::Gain);
        assert_eq!(initial[1].beat, 2.0);
        assert_eq!(initial[1].value, previous);
    }

    #[test]
    fn waveform_drag_selects_time_across_tracks_and_split_uses_both_edges() {
        let (ctx, mut app) = setup();
        let mods = Modifiers::NONE;
        pass(&ctx, &mut app, mods, vec![]);
        let start_x = 40.0 * 2.0;
        let end_x = 40.0 * 6.0;
        let g = app.arrange_geometry(Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 740.0)));
        let start_y = g.rows[0].center().y;
        let end_y = g.rows[1].center().y;
        pointer(&ctx, &mut app, start_x, start_y, true, mods);
        pass(
            &ctx,
            &mut app,
            mods,
            vec![Event::PointerMoved(pos2(end_x, end_y))],
        );
        pointer(&ctx, &mut app, end_x, end_y, false, mods);
        let range = app.arrange.range.unwrap();
        assert_eq!(range.bounds(), (2.0, 6.0));
        assert_eq!(range.tracks(), 0..=1);
        assert_eq!(app.project.tracks[0].regions[0].start, 0.0);
        press_key(&ctx, &mut app, Key::E, Modifiers::COMMAND);
        for t in 0..=1 {
            let clips = &app.project.tracks[t].regions;
            assert!(
                clips
                    .iter()
                    .any(|r| r.start == 2.0 && r.clip.beats == 4.0 && r.clip.offset == 2.0)
            );
            assert!(
                clips
                    .iter()
                    .any(|r| r.start == 6.0 && r.clip.beats == 2.0 && r.clip.offset == 6.0)
            );
        }
        app.undo(false);
        assert_eq!(app.project.tracks[0].regions[0].clip.beats, 8.0);
    }

    #[test]
    fn title_copy_and_edge_trim_commit_once_and_escape_cancels() {
        let (ctx, mut app) = setup();
        let none = Modifiers::NONE;
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        pass(&ctx, &mut app, none, vec![]);
        let from = 40.0 * 1.0;
        let to = 40.0 * 3.0;
        let g = app.arrange_geometry(Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 740.0)));
        let title = g.rows[0].top() + 9.0;
        let target = g.rows[1].top() + 9.0;
        pointer(&ctx, &mut app, from, title, true, ctrl);
        pass(
            &ctx,
            &mut app,
            ctrl,
            vec![Event::PointerMoved(pos2(to, target))],
        );
        pointer(&ctx, &mut app, to, target, false, ctrl);
        assert_eq!(app.project.tracks[0].regions[0].start, 0.0);
        assert!(
            app.project.tracks[1]
                .regions
                .iter()
                .any(|r| r.start == 2.0 && r.clip.name == "Four on floor")
        );
        app.undo(false);
        assert!(app.project.tracks[1].regions.iter().all(|r| r.start != 2.0));

        let right = 40.0 * 8.0 - 3.0;
        pointer(&ctx, &mut app, right, title, true, none);
        pass(
            &ctx,
            &mut app,
            none,
            vec![Event::PointerMoved(pos2(right - 80.0, title))],
        );
        press_key(&ctx, &mut app, Key::Escape, none);
        pointer(&ctx, &mut app, right - 80.0, title, false, none);
        assert_eq!(app.project.tracks[0].regions[0].clip.beats, 8.0);

        pointer(&ctx, &mut app, right, title, true, none);
        pass(
            &ctx,
            &mut app,
            none,
            vec![Event::PointerMoved(pos2(right - 80.0, title))],
        );
        pointer(&ctx, &mut app, right - 80.0, title, false, none);
        assert!(
            app.project.tracks[0]
                .regions
                .iter()
                .any(|r| r.start == 0.0 && r.clip.beats == 6.0)
        );
    }

    #[test]
    fn native_clipboard_events_copy_and_paste_a_clip() {
        let (ctx, mut app) = setup();
        pass(&ctx, &mut app, Modifiers::NONE, vec![]);
        pass(&ctx, &mut app, Modifiers::COMMAND, vec![Event::Copy]);
        app.arrange_select(
            Point {
                track: 1,
                beat: 64.0,
            },
            false,
        );
        pass(
            &ctx,
            &mut app,
            Modifiers::COMMAND,
            vec![Event::Paste("Nouregen Arrangement selection".into())],
        );
        assert!(
            app.project.tracks[1]
                .regions
                .iter()
                .any(|r| r.start == 64.0 && r.clip.name == "Four on floor")
        );
    }

    #[test]
    fn command_wheel_zoom_keeps_pointer_at_same_beat() {
        let (ctx, mut app) = setup();
        app.origin = 9.0;
        let x = 240.0;
        let y = 150.0;
        let mut before = 0.0;
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 740.0));
        let mods = Modifiers::CTRL | Modifiers::COMMAND;
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(screen),
                modifiers: mods,
                events: vec![
                    Event::PointerMoved(pos2(x, y)),
                    Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: vec2(0.0, 80.0),
                        modifiers: mods,
                    },
                ],
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| {
                        let geometry = app.arrange_geometry(screen);
                        before = geometry.beat(x);
                        app.arrange_navigation(ui, &geometry);
                    });
            },
        );
        assert!(app.zoom > 40.0);
        assert!((before - (app.origin + f64::from(x / app.zoom))).abs() < 0.001);
    }
}
