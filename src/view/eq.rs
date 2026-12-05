use super::*;
use crate::core_library::eq12::{self, Audition, BANDS, Band, Mode, Settings};

#[derive(Clone)]
struct State {
    bank: usize,
    lead: usize,
    selected: u16,
    listen: bool,
    table: bool,
    held: Option<Audition>,
    drag: Option<Drag>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            bank: 0,
            lead: 0,
            selected: 1,
            listen: false,
            table: true,
            held: None,
            drag: None,
        }
    }
}

#[derive(Clone)]
enum Drag {
    Nodes {
        start: Pos2,
        base: [Band; BANDS],
        mask: u16,
    },
    Marquee {
        start: Pos2,
        base: u16,
    },
}

pub(crate) fn chart_focused(ctx: &Context) -> bool {
    ctx.memory(|memory| memory.focused()).is_some_and(|id| {
        ctx.data(|data| data.get_temp::<bool>(id.with("eq-chart")))
            .unwrap_or(false)
    })
}

fn choice(ui: &mut Ui, id: &str, names: &[&str], selected: usize, width: f32) -> Option<usize> {
    let mut value = selected.min(names.len() - 1);
    egui::ComboBox::from_id_salt(id)
        .selected_text(RichText::new(names[value]).size(11.0))
        .width(width)
        .show_ui(ui, |ui| {
            for (i, name) in names.iter().enumerate() {
                if ui.selectable_value(&mut value, i, *name).clicked() {
                    ui.close();
                }
            }
        });
    (value != selected).then_some(value)
}

fn field(
    ui: &mut Ui,
    name: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    width: f32,
    speed: f32,
    decimals: usize,
) -> Response {
    ui.label(RichText::new(name).size(10.5));
    ui.add_sized(
        vec2(width, 21.0),
        egui::DragValue::new(value)
            .range(range)
            .speed(speed)
            .fixed_decimals(decimals),
    )
}

impl Workstation {
    pub(super) fn eq_workbench(
        &mut self,
        ui: &mut Ui,
        index: usize,
        device: crate::core_library::Device,
        floating: bool,
    ) {
        if !ui.is_rect_visible(ui.available_rect_before_wrap()) {
            return;
        }
        let state_id = ui.id().with(("eq-twelve", index));
        let mut state = ui
            .ctx()
            .data(|data| data.get_temp::<State>(state_id))
            .unwrap_or_default();
        let meter = self
            .engine
            .as_ref()
            .and_then(|engine| engine.device_meters.get(index)?.clone())
            .filter(|_| self.project.effects[index].enabled);
        let rate = self.engine.as_ref().map_or(48_000, |engine| engine.rate);
        let beat = self.playing().then(|| self.beat());
        let mut settings = Settings::read(&self.project.effects[index], beat);
        let previous_audition = state.held;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            let mode = settings.mode as usize;
            if let Some(value) = choice(ui, "mode", &["Stereo", "L/R", "M/S"], mode, 62.0) {
                self.eq_update(index, device, &[(eq12::MODE, value as f32)], false);
                state.bank = 0;
                state.drag = None;
                state.held = None;
                settings = Settings::read(&self.project.effects[index], beat);
            }
            if settings.mode == Mode::Stereo {
                state.bank = 0;
            } else {
                for (bank, name) in settings.mode.labels().into_iter().enumerate() {
                    if compact(ui, name, bank == state.bank).clicked() {
                        state.bank = bank;
                        state.drag = None;
                        state.held = None;
                    }
                }
            }
            for (id, name, on) in [
                (eq12::ANALYZE, "Spectrum", settings.analyze),
                (eq12::ADAPT_Q, "Adaptive Q", settings.adaptive),
                (eq12::OVERSAMPLE, "2×", settings.oversample),
            ] {
                let control = compact(ui, name, on);
                let control = if id == eq12::OVERSAMPLE {
                    control.info_tip(format!(
                        "Double-rate filters · {} samples of latency",
                        eq12::OVERSAMPLING_DELAY
                    ))
                } else {
                    control
                };
                if control.clicked() {
                    self.eq_update(index, device, &[(id, u8::from(!on) as f32)], false);
                    settings = Settings::read(&self.project.effects[index], beat);
                }
            }
            if compact(ui, "Audition", state.listen)
                .info_tip("Hold a band node to hear its frequency region temporarily")
                .clicked()
            {
                state.listen = !state.listen;
                if !state.listen {
                    state.held = None;
                }
            }
            if floating && compact(ui, "Band table", state.table).clicked() {
                state.table = !state.table;
            }
        });
        let table_height = if floating && state.table {
            (ui.available_height() * 0.48).clamp(86.0, 285.0)
        } else {
            0.0
        };
        let chart_height = (ui.available_height() - 61.0 - table_height).max(47.0);
        let (chart, response) = ui.allocate_exact_size(
            vec2(ui.available_width(), chart_height),
            Sense::click_and_drag(),
        );
        let levels = meter
            .as_ref()
            .map_or([0.0, 1.0, 0.0], |meter| meter.levels());
        let spectrum = if settings.analyze && ui.is_rect_visible(chart) {
            meter.as_ref().and_then(|meter| meter.spectrum(rate))
        } else {
            None
        };
        let axes = paint_chart(
            ui.painter(),
            chart,
            &settings,
            &state,
            levels,
            spectrum.as_ref(),
            rate as f32,
        );
        let edits = chart_events(ui, response, axes, &settings, &mut state, rate as f32);
        if !edits.is_empty() {
            self.eq_update(index, device, &edits, true);
            settings = Settings::read(&self.project.effects[index], beat);
        }
        if let Some(meter) = &meter
            && (state.held.is_some() || previous_audition.is_some())
        {
            meter.set_eq_audition(state.held, rate);
            if state.held.is_some() {
                ui.ctx().request_repaint();
            }
        }
        self.eq_band_strip(ui, index, device, &settings, &mut state);
        self.eq_inspector(ui, index, device, &settings, &state);
        if table_height > 0.0 {
            self.eq_table(ui, index, device, &mut state);
        }
        ui.ctx().data_mut(|data| data.insert_temp(state_id, state));
    }

    fn eq_update(
        &mut self,
        index: usize,
        device: crate::core_library::Device,
        edits: &[(usize, f32)],
        drag: bool,
    ) {
        let changes: Vec<_> = edits
            .iter()
            .filter_map(|&(id, value)| {
                let effect = &self.project.effects[index];
                let position = effect
                    .controls
                    .iter()
                    .position(|control| control.id as usize == id)?;
                let next = device.normalized(id as u32, f64::from(value))?;
                (effect.controls[position].value != next).then_some((position, next))
            })
            .collect();
        if changes.is_empty() {
            return;
        }
        if drag {
            self.gesture();
        } else {
            self.edit();
        }
        for (position, value) in changes {
            self.project.effects[index].controls[position].value = value;
        }
    }

    fn eq_band_strip(
        &mut self,
        ui: &mut Ui,
        index: usize,
        device: crate::core_library::Device,
        settings: &Settings,
        state: &mut State,
    ) {
        let gap = 4.0;
        let width = ((ui.available_width() - (BANDS - 1) as f32 * gap) / BANDS as f32).max(24.0);
        let palette = control_skin::palette(ui.ctx());
        let mut edits = Vec::new();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (i, band) in settings.banks[state.bank].iter().copied().enumerate() {
                let (cell, _) = ui.allocate_exact_size(vec2(width, 23.0), Sense::hover());
                let select = ui.interact(
                    cell.with_min_x(cell.left() + 13.0),
                    ui.id().with(("select-band", i)),
                    Sense::click(),
                );
                let toggle = ui.interact(
                    cell.with_max_x(cell.left() + 13.0),
                    ui.id().with(("enable-band", i)),
                    Sense::click(),
                );
                let selected = state.selected & (1 << i) != 0;
                let p = ui.painter();
                p.rect(
                    cell,
                    3,
                    if selected {
                        palette.selected()
                    } else {
                        palette.shell
                    },
                    Stroke::new(
                        1.0_f32,
                        if selected {
                            palette.focus_border()
                        } else {
                            palette.control_border()
                        },
                    ),
                    StrokeKind::Inside,
                );
                p.circle_filled(
                    pos2(cell.left() + 7.0, cell.center().y),
                    2.6,
                    palette.ink(if band.active() {
                        MINT
                    } else {
                        MUTED.gamma_multiply(0.55)
                    }),
                );
                control_skin::centered_label(
                    p,
                    cell.with_min_x(cell.left() + 11.0),
                    &(i + 1).to_string(),
                    10.5,
                    TEXT,
                );
                if select.clicked() {
                    state.select(i, ui.input(|input| input.modifiers.shift));
                }
                if toggle
                    .info_tip(if band.active() {
                        "Disable band"
                    } else {
                        "Enable band"
                    })
                    .clicked()
                {
                    edits.push((
                        eq12::enable_id(state.bank, i),
                        u8::from(!band.active()) as f32,
                    ));
                    if band.kind == 0 {
                        edits.push((eq12::band_id(state.bank, i, 0), 1.0));
                    }
                }
                select
                    .info_tip(format!(
                        "Band {} · {} · {:.0} Hz",
                        i + 1,
                        eq12::FILTERS[band.kind],
                        band.hz
                    ))
                    .context_menu(|ui| {
                        for (kind, name) in eq12::FILTERS.iter().enumerate().skip(1) {
                            if ui.selectable_label(kind == band.kind, *name).clicked() {
                                state.select(i, false);
                                edits.push((eq12::band_id(state.bank, i, 0), kind as f32));
                                edits.push((eq12::enable_id(state.bank, i), 1.0));
                                ui.close();
                            }
                        }
                    });
            }
        });
        self.eq_update(index, device, &edits, false);
    }

    fn eq_inspector(
        &mut self,
        ui: &mut Ui,
        index: usize,
        device: crate::core_library::Device,
        settings: &Settings,
        state: &State,
    ) {
        let current = Settings::read(
            &self.project.effects[index],
            self.playing().then(|| self.beat()),
        );
        let bank = if current.mode == Mode::Stereo {
            0
        } else {
            state.bank
        };
        let Band {
            kind,
            mut hz,
            mut db,
            mut q,
            ..
        } = current.banks[bank][state.lead];
        let id = |control| eq12::band_id(bank, state.lead, control);
        let mut scale = settings.scale * 100.0;
        let mut output = settings.output;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if let Some(kind) = choice(ui, "filter-type", eq12::FILTERS, kind, 83.0) {
                self.eq_update(
                    index,
                    device,
                    &[
                        (id(0), kind as f32),
                        (
                            eq12::enable_id(bank, state.lead),
                            u8::from(kind != 0) as f32,
                        ),
                    ],
                    false,
                );
            }
            ui.separator();
            for (param, response, value) in [
                (
                    id(1),
                    field(ui, "Hz", &mut hz, 20.0..=20000.0, 58.0, 3.0, 0),
                    hz,
                ),
                (
                    id(2),
                    ui.add_enabled_ui((1..=3).contains(&kind), |ui| {
                        field(ui, "dB", &mut db, -18.0..=18.0, 44.0, 0.1, 1)
                    })
                    .inner,
                    db,
                ),
                (id(3), field(ui, "Q", &mut q, 0.2..=18.0, 43.0, 0.02, 2), q),
            ] {
                if response.changed() {
                    self.eq_update(index, device, &[(param, value)], true);
                }
            }
            ui.separator();
            if field(ui, "Scale %", &mut scale, -200.0..=200.0, 42.0, 1.0, 0).changed() {
                self.eq_update(index, device, &[(eq12::SCALE, scale)], true);
            }
            if field(ui, "Out dB", &mut output, -18.0..=18.0, 43.0, 0.1, 1).changed() {
                self.eq_update(index, device, &[(eq12::OUTPUT, output)], true);
            }
        });
    }

    fn eq_table(
        &mut self,
        ui: &mut Ui,
        index: usize,
        device: crate::core_library::Device,
        state: &mut State,
    ) {
        let settings = Settings::read(
            &self.project.effects[index],
            self.playing().then(|| self.beat()),
        );
        let bank = state.bank;
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt("eq-twelve-table")
            .max_height(ui.available_height())
            .show(ui, |ui| {
                egui::Grid::new("all-eq-bands")
                    .striped(true)
                    .spacing(vec2(11.0, 4.0))
                    .show(ui, |ui| {
                        for heading in [
                            "Band",
                            "Enabled",
                            "Filter type",
                            "Frequency (Hz)",
                            "Gain (dB)",
                            "Q",
                        ] {
                            ui.label(RichText::new(heading).size(11.0).strong());
                        }
                        ui.end_row();
                        for (band, spec) in settings.banks[bank].iter().copied().enumerate() {
                            if compact(ui, &(band + 1).to_string(), state.lead == band).clicked() {
                                state.select(band, ui.input(|input| input.modifiers.shift));
                            }
                            let mut enabled = spec.active();
                            if ui.checkbox(&mut enabled, "").changed() {
                                let mut changes =
                                    vec![(eq12::enable_id(bank, band), u8::from(enabled) as f32)];
                                if enabled && spec.kind == 0 {
                                    changes.push((eq12::band_id(bank, band, 0), 1.0));
                                }
                                self.eq_update(index, device, &changes, false);
                            }
                            let id = |part| eq12::band_id(bank, band, part);
                            if let Some(kind) = choice(
                                ui,
                                &format!("band-type-{band}"),
                                eq12::FILTERS,
                                spec.kind,
                                94.0,
                            ) {
                                self.eq_update(
                                    index,
                                    device,
                                    &[
                                        (id(0), kind as f32),
                                        (eq12::enable_id(bank, band), u8::from(kind != 0) as f32),
                                    ],
                                    false,
                                );
                            }
                            let mut hz = spec.hz;
                            if ui
                                .add(
                                    egui::DragValue::new(&mut hz)
                                        .speed(3.0)
                                        .range(20.0..=20000.0)
                                        .fixed_decimals(0),
                                )
                                .changed()
                            {
                                self.eq_update(index, device, &[(id(1), hz)], true);
                            }
                            let mut db = spec.db;
                            if ui
                                .add_enabled(
                                    spec.uses_gain(),
                                    egui::DragValue::new(&mut db)
                                        .speed(0.1)
                                        .range(-18.0..=18.0)
                                        .fixed_decimals(1),
                                )
                                .changed()
                            {
                                self.eq_update(index, device, &[(id(2), db)], true);
                            }
                            let mut q = spec.q;
                            if ui
                                .add(
                                    egui::DragValue::new(&mut q)
                                        .speed(0.02)
                                        .range(0.2..=18.0)
                                        .fixed_decimals(2),
                                )
                                .changed()
                            {
                                self.eq_update(index, device, &[(id(3), q)], true);
                            }
                            ui.end_row();
                        }
                    });
            });
    }
}

impl State {
    fn select(&mut self, band: usize, add: bool) {
        if add {
            self.selected |= 1 << band;
        } else {
            self.selected = 1 << band;
        }
        self.lead = band;
    }
}

fn frequency_x(axes: Rect, rate: f32, hz: f32) -> f32 {
    axes.left() + axes.width() * ((hz / 20.0).ln() / (hz_max(rate) / 20.0).ln()).clamp(0.0, 1.0)
}

fn hz_max(rate: f32) -> f32 {
    (rate * 0.495).clamp(80.0, 20_000.0)
}

fn db_y(axes: Rect, db: f32) -> f32 {
    axes.center().y - axes.height() * (db / 48.0).clamp(-0.5, 0.5)
}

fn centers(axes: Rect, rate: f32, settings: &Settings, bank: usize) -> [Pos2; BANDS] {
    settings.banks[bank].map(|band| {
        pos2(
            frequency_x(axes, rate, band.hz),
            db_y(
                axes,
                if band.uses_gain() && band.active() {
                    band.db * settings.scale
                } else {
                    0.0
                },
            ),
        )
    })
}

fn paint_chart(
    p: &Painter,
    chart: Rect,
    settings: &Settings,
    state: &State,
    [input, _, output]: [f32; 3],
    spectrum: Option<&[f32; eq12::SPECTRUM_BINS]>,
    rate: f32,
) -> Rect {
    let surface = chart.with_max_x(chart.right() - 46.0);
    device_visuals::meters(
        p,
        chart.with_min_x(surface.right() + 4.0),
        &[("In", input, BLUE, false), ("Out", output, MINT, false)],
    );
    control_skin::well(p, surface, 4);
    let axes = Rect::from_min_max(surface.min + vec2(29.0, 6.0), surface.max - vec2(9.0, 15.0));
    let palette = control_skin::palette(p.ctx());
    let ink = Stroke::new(1.0_f32, palette.grid_ink(24));
    for hz in [
        20.0, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10000.0, 20000.0,
    ] {
        if hz > hz_max(rate) {
            continue;
        }
        let x = frequency_x(axes, rate, hz);
        p.vline(x, axes.y_range(), ink);
        let label = if hz < 1000.0 {
            format!("{hz:.0}")
        } else {
            format!("{:.0}k", hz / 1000.0)
        };
        text(
            p,
            pos2(x, axes.bottom() + 3.0),
            Align2::CENTER_TOP,
            label,
            8.5,
            MUTED,
        );
    }
    for db in [-18.0, -12.0, 0.0, 12.0, 18.0] {
        let y = db_y(axes, db);
        p.hline(
            axes.x_range(),
            y,
            if db == 0.0 {
                Stroke::new(1.0_f32, palette.grid_ink(61))
            } else {
                ink
            },
        );
        if axes.height() >= 56.0 || db.abs() != 12.0 {
            text(
                p,
                pos2(axes.left() - 4.0, y),
                Align2::RIGHT_CENTER,
                format!("{db:.0}"),
                8.5,
                MUTED,
            );
        }
    }
    let p = &p.with_clip_rect(axes.expand2(vec2(5.0, 3.0)).intersect(surface));
    if let Some(spectrum) = spectrum {
        let mut mesh = egui::Mesh::default();
        let mut previous = None;
        for (i, value) in spectrum.iter().copied().enumerate() {
            let hz = eq12::spectrum_hz(i);
            if hz > hz_max(rate) {
                break;
            }
            let x = frequency_x(axes, rate, hz);
            let y = axes.bottom()
                - axes.height() * ((20.0 * value.max(1e-8).log10() + 84.0) / 84.0).clamp(0.0, 1.0);
            let id = mesh.vertices.len() as u32;
            mesh.colored_vertex(pos2(x, y), palette.ink(BLUE).gamma_multiply(0.36));
            mesh.colored_vertex(
                pos2(x, axes.bottom()),
                palette.ink(BLUE).gamma_multiply(0.13),
            );
            if let Some(last) = previous {
                mesh.add_triangle(last, last + 1, id);
                mesh.add_triangle(id, last + 1, id + 1);
            }
            previous = Some(id);
        }
        p.add(egui::Shape::mesh(mesh));
    }
    if settings.mode != Mode::Stereo {
        paint_curve(p, axes, rate, settings, 1 - state.bank, MUTED, 1.15);
    }
    paint_curve(p, axes, rate, settings, state.bank, MINT, 1.65);
    let points = centers(axes, rate, settings, state.bank);
    for band in (0..BANDS)
        .filter(|&i| i != state.lead)
        .chain(std::iter::once(state.lead))
    {
        let center = points[band];
        let active = settings.banks[state.bank][band].active();
        let selected = state.selected & (1 << band) != 0;
        let color = if selected {
            AMBER
        } else if active {
            BLUE
        } else {
            MUTED.gamma_multiply(0.70)
        };
        p.circle(
            center,
            7.3,
            palette.recess(),
            Stroke::new(1.1_f32, palette.ink(color)),
        );
        control_skin::centered_label(
            p,
            Rect::from_center_size(center, vec2(15.0, 14.0)),
            &(band + 1).to_string(),
            9.0,
            color,
        );
    }
    axes
}

fn paint_curve(
    p: &Painter,
    axes: Rect,
    rate: f32,
    settings: &Settings,
    bank: usize,
    color: Color32,
    width: f32,
) {
    let upper = hz_max(rate);
    let response = settings.response_curve(bank, rate);
    let path = (0..=192)
        .map(|i| {
            let x = i as f32 / 192.0;
            let hz = 20.0 * (upper / 20.0).powf(x);
            pos2(axes.left() + x * axes.width(), db_y(axes, response(hz)))
        })
        .collect();
    p.add(egui::Shape::line(
        path,
        Stroke::new(width, control_skin::palette(p.ctx()).ink(color)),
    ));
}

fn chart_events(
    ui: &Ui,
    response: Response,
    axes: Rect,
    settings: &Settings,
    state: &mut State,
    rate: f32,
) -> Vec<(usize, f32)> {
    ui.ctx()
        .data_mut(|data| data.insert_temp(response.id.with("eq-chart"), true));
    let points = centers(axes, rate, settings, state.bank);
    let hit = |pos: Pos2| {
        points
            .iter()
            .enumerate()
            .filter(|(_, point)| pos.distance(**point) <= 10.0)
            .min_by(|(_, a), (_, b)| pos.distance(**a).total_cmp(&pos.distance(**b)))
            .map(|(i, _)| i)
    };
    let (pressed, down, pointer, mods) = ui.input(|input| {
        (
            input.pointer.primary_pressed(),
            input.pointer.primary_down(),
            input.pointer.interact_pos(),
            input.modifiers,
        )
    });
    if let Some(point) = response.hover_pos()
        && hit(point).is_some()
    {
        ui.ctx().set_cursor_icon(if state.listen {
            egui::CursorIcon::PointingHand
        } else {
            egui::CursorIcon::Grab
        });
    }
    if pressed
        && response.contains_pointer()
        && let Some(pos) = pointer
        && axes.expand2(vec2(7.0, 5.0)).contains(pos)
    {
        response.request_focus();
        if let Some(index) = hit(pos) {
            if mods.shift || state.selected & (1 << index) == 0 {
                state.select(index, mods.shift);
            } else {
                state.lead = index;
            }
            if state.listen {
                state.held = Some(Audition {
                    bank: state.bank,
                    band: index,
                });
            } else {
                state.drag = Some(Drag::Nodes {
                    start: pos,
                    base: settings.banks[state.bank],
                    mask: state.selected,
                });
            }
        } else if !state.listen {
            state.drag = Some(Drag::Marquee {
                start: pos,
                base: if mods.shift { state.selected } else { 0 },
            });
        }
    }
    if response.has_focus() {
        ui.memory_mut(|memory| {
            memory.set_focus_lock_filter(
                response.id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    ..Default::default()
                },
            )
        });
    }
    if !down {
        state.held = None;
    }
    let mut edits = Vec::new();
    if (down || response.drag_stopped())
        && let (Some(drag), Some(pos)) = (state.drag.as_ref(), pointer)
    {
        match drag {
            Drag::Nodes { start, base, mask } => {
                let delta = pos - *start;
                if delta.length() > 2.0 {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    edit_nodes(
                        &mut edits,
                        base,
                        *mask,
                        state.bank,
                        delta.x / axes.width(),
                        -delta.y / axes.height(),
                        settings.scale,
                        rate,
                        mods.alt,
                    );
                }
            }
            Drag::Marquee { start, base } => {
                let region = Rect::from_two_pos(*start, pos).intersect(axes);
                if region.is_positive() {
                    let p = ui.painter().with_clip_rect(axes);
                    p.rect_filled(region, 0, BLUE.gamma_multiply(0.16));
                    p.rect_stroke(region, 0, Stroke::new(1.0_f32, BLUE), StrokeKind::Inside);
                    let selected = points
                        .iter()
                        .enumerate()
                        .filter(|(_, point)| region.contains(**point))
                        .fold(*base, |mask, (i, _)| mask | 1 << i);
                    if selected != 0 {
                        state.selected = selected;
                        if selected & (1 << state.lead) == 0 {
                            state.lead = selected.trailing_zeros() as usize;
                        }
                    }
                }
            }
        }
    }
    if !down {
        state.drag = None;
    }
    if response.has_focus() && !down && !mods.command && !state.listen {
        let x = ui.input_mut(|i| {
            i32::from(i.consume_key(mods, egui::Key::ArrowRight))
                - i32::from(i.consume_key(mods, egui::Key::ArrowLeft))
        });
        let y = ui.input_mut(|i| {
            i32::from(i.consume_key(mods, egui::Key::ArrowUp))
                - i32::from(i.consume_key(mods, egui::Key::ArrowDown))
        });
        if x != 0 || y != 0 {
            let fine = if mods.shift { 0.2 } else { 1.0 };
            edit_nodes(
                &mut edits,
                &settings.banks[state.bank],
                state.selected,
                state.bank,
                x as f32 * 0.009 * fine,
                y as f32 * 0.0125 * fine,
                settings.scale,
                rate,
                mods.alt,
            );
        }
    }
    edits
}

fn edit_nodes(
    edits: &mut Vec<(usize, f32)>,
    base: &[Band; BANDS],
    mask: u16,
    bank: usize,
    dx: f32,
    dy: f32,
    scale: f32,
    rate: f32,
    q_only: bool,
) {
    for (index, band) in base
        .iter()
        .copied()
        .enumerate()
        .filter(|(i, _)| mask & (1 << i) != 0)
    {
        let id = |param| eq12::band_id(bank, index, param);
        if !q_only && dx != 0.0 {
            edits.push((
                id(1),
                (band.hz * (hz_max(rate) / 20.0).powf(dx)).clamp(20.0, 20000.0),
            ));
        }
        if dy != 0.0 && (q_only || !band.uses_gain()) {
            edits.push((id(3), (band.q * 32.0_f32.powf(dy)).clamp(0.2, 18.0)));
        } else if dy != 0.0 && scale.abs() >= 0.01 {
            edits.push((id(2), (band.db + 48.0 * dy / scale).clamp(-18.0, 18.0)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eq_twelve_shows_all_bands_and_inspector_in_the_rack() {
        let ctx = Context::default();
        let mut app =
            Workstation::with_project(crate::project::Project::empty(), None, String::new());
        let device = crate::core_library::find(eq12::KEY).unwrap();
        app.project.effects.push(device.make(MASTER_CHANNEL));
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(570.0, 147.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| {
                        app.eq_workbench(ui, 0, device, false);
                    });
            },
        );
        let visible = |label: &str| {
            output.shapes.iter().any(|shape| {
                matches!(&shape.shape, egui::Shape::Text(text) if text.galley.job.text == label
                && shape.clip_rect.expand(0.01).contains_rect(text.visual_bounding_rect()))
            })
        };
        assert!((1..=BANDS).all(|band| visible(&band.to_string())));
        for label in ["Spectrum", "Adaptive Q", "Audition", "Scale %", "Out dB"] {
            assert!(visible(label), "{label} has to fit the EQ rack");
        }
    }

    #[test]
    fn group_q_drag_targets_only_selected_bands_in_the_active_bank() {
        let effect = crate::core_library::find(eq12::KEY)
            .unwrap()
            .make(MASTER_CHANNEL);
        let settings = Settings::read(&effect, None);
        let mut edits = Vec::new();
        edit_nodes(
            &mut edits,
            &settings.banks[1],
            1 | 1 << 11,
            1,
            0.1,
            0.2,
            1.0,
            48_000.0,
            true,
        );
        assert_eq!(
            edits.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            vec![eq12::band_id(1, 0, 3), eq12::band_id(1, 11, 3)]
        );
        assert!(edits.iter().all(|(_, q)| *q > settings.banks[1][0].q));
    }
}
