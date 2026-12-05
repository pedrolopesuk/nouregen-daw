use super::*;
use crate::{core_library::Device, matrix as model};

impl Workstation {
    pub(super) fn matrix_panel(&mut self, ui: &mut Ui, index: usize, device: Device) {
        let is_eq = device.id == model::EQ;
        let key = ui.id().with(("matrix-readings", index));
        let meter = self
            .engine
            .as_ref()
            .and_then(|engine| engine.matrix_meters.get(index)?.clone());
        let reading = meter
            .as_ref()
            .and_then(|meter| meter.read())
            .or_else(|| ui.ctx().data(|data| data.get_temp::<model::Reading>(key)))
            .unwrap_or_default();
        ui.ctx().data_mut(|data| data.insert_temp(key, reading));
        let rate = self.engine.as_ref().map_or(48_000, |engine| engine.rate);
        let freeze = device.value(&self.project.effects[index], model::FREEZE as usize) >= 0.5;
        let delta_id = key.with("difference");
        let page_id = key.with("controls");
        let mut delta = ui
            .ctx()
            .data(|data| data.get_temp::<bool>(delta_id))
            .unwrap_or(false);
        let mut page = ui
            .ctx()
            .data(|data| data.get_temp::<usize>(page_id))
            .unwrap_or(0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            if compact(ui, "Freeze", freeze).info_tip("Lock the current channel contribution distribution").clicked() {
                self.matrix_freeze(index, device, !freeze, meter.as_ref().map(|_| reading));
            }
            if compact(ui, "Difference", delta)
                .info_tip("Audition the difference between the compensated input and this Matrix stage")
                .clicked()
            {
                delta = !delta;
                if !delta && let Some(meter) = &meter { meter.audition(0); }
            }
            let static_mode = device.value(&self.project.effects[index], 2) >= 0.5;
            if compact(ui, if static_mode { "Static" } else { "Adaptive" }, static_mode)
                .info_tip("Static keeps the first measured contribution. Adaptive follows changes in the mix.")
                .clicked()
            {
                self.matrix_set(index, device, 2, if static_mode { 0.0 } else { 1.0 }, false);
            }
            self.matrix_field(ui, index, device, 1, "Speed");
            if let Some(meter) = &meter && meter.latency > 0 {
                ui.label(RichText::new(format!("{:.1} ms", meter.latency as f32 * 1000.0 / rate as f32)).size(10.0))
                    .info_tip("Fixed compensated latency for the lookahead range");
            }
        });
        if delta
            && ui.is_rect_visible(ui.available_rect_before_wrap())
            && let Some(meter) = &meter
        {
            meter.audition((rate / 4) as usize);
            if self.playing() {
                ui.ctx().request_repaint();
            }
        }
        ui.ctx().data_mut(|data| data.insert_temp(delta_id, delta));

        let available = ui.available_height();
        let graph_height = (available * 0.45).min(available - 94.0).clamp(28.0, 138.0);
        let (graph, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), graph_height), Sense::hover());
        let effect = &self.project.effects[index];
        matrix_plot(ui.painter(), graph, device, effect, &reading);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            let names: &[&str] = if is_eq {
                &["Band 1", "Band 2", "Band 3", "Band 4"]
            } else {
                &["Dynamics", "Timing"]
            };
            page = page.min(names.len() - 1);
            egui::ComboBox::from_id_salt(page_id)
                .width(76.0)
                .selected_text(names[page])
                .show_ui(ui, |ui| {
                    for (i, label) in names.iter().enumerate() {
                        ui.selectable_value(&mut page, i, *label);
                    }
                });
            if is_eq {
                let band = model::EQ_START as u32 + page as u32 * 4;
                self.matrix_field(ui, index, device, band, "Shape");
                self.matrix_field(ui, index, device, band + 1, "Frequency");
                self.matrix_field(ui, index, device, band + 2, "Gain");
                self.matrix_field(ui, index, device, band + 3, "Q");
            } else {
                let controls: &[(u32, &str)] = if page == 0 {
                    &[
                        (4, "Thresh"),
                        (5, "Ratio"),
                        (8, "Knee"),
                        (9, "Makeup"),
                        (12, "Coupling"),
                    ]
                } else {
                    &[(10, "Detect"), (6, "Attack"), (7, "Release"), (11, "Ahead")]
                };
                for &(id, label) in controls {
                    self.matrix_field(ui, index, device, id, label);
                }
            }
        });
        ui.ctx().data_mut(|data| data.insert_temp(page_id, page));
        let band = if is_eq { page } else { 0 };
        let offset = self.arrange.cursor.beat;
        let count = self.project.tracks.len();
        ui.separator();
        let available = ui.available_height();
        egui::ScrollArea::vertical()
            .id_salt(key.with("channels"))
            .max_height(available)
            .show(ui, |ui| {
                egui::Grid::new(key.with("rows"))
                    .spacing(vec2(10.0, 3.0))
                    .striped(true)
                    .show(ui, |ui| {
                        for label in [
                            "Channel",
                            "In",
                            "Weight",
                            "Protect",
                            "Limit",
                            "Contribution",
                            "Applied",
                        ] {
                            ui.label(RichText::new(label).size(10.0).strong());
                        }
                        ui.end_row();
                        for track in 0..count {
                            let name = self.project.tracks[track].name.clone();
                            let enabled = !self.project.tracks[track].mute
                                && (!self.project.tracks.iter().any(|track| track.solo)
                                    || self.project.tracks[track].solo);
                            ui.add_sized(
                                vec2(108.0, 20.0),
                                egui::Label::new(RichText::new(&name).size(11.0)).truncate(),
                            )
                            .info_tip(if enabled {
                                name
                            } else {
                                format!("{name} · outside the audible route")
                            });
                            let id = model::channel_id(track, 0);
                            let mut included = self.matrix_value(index, id, offset) >= 0.5;
                            let check = ui.checkbox(&mut included, "");
                            if check.changed() {
                                self.matrix_set(
                                    index,
                                    device,
                                    id,
                                    f32::from(u8::from(included)),
                                    false,
                                );
                            }
                            self.matrix_automation(&check, index, id);
                            for field in 1..=3 {
                                self.matrix_field(ui, index, device, id + field, "");
                            }
                            ui.label(
                                RichText::new(format!(
                                    "{:+.0}%",
                                    reading.contribution[band][track] * 100.0
                                ))
                                .size(10.5),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "{:+.1} dB",
                                    reading.adjustment[band][track]
                                ))
                                .size(10.5)
                                .color(control_skin::palette(ui.ctx()).ink(MINT)),
                            );
                            ui.end_row();
                        }
                    });
            });
    }

    fn matrix_value(&self, index: usize, id: u32, beat: f64) -> f32 {
        let effect = &self.project.effects[index];
        effect
            .automation
            .iter()
            .find(|lane| lane.id == id)
            .and_then(|lane| crate::project::envelope(&lane.points, beat))
            .or_else(|| {
                effect
                    .controls
                    .iter()
                    .find(|control| control.id == id)
                    .map(|c| c.value as f32)
            })
            .unwrap_or(0.0)
    }

    fn matrix_set(&mut self, index: usize, device: Device, id: u32, value: f32, drag: bool) {
        let Some(normalized) = device.normalized(id, f64::from(value)) else {
            return;
        };
        let Some(pos) = self.project.effects[index]
            .controls
            .iter()
            .position(|control| control.id == id && control.value != normalized)
        else {
            return;
        };
        if drag {
            self.gesture();
        } else {
            self.edit();
        }
        self.project.effects[index].controls[pos].value = normalized;
    }

    fn matrix_freeze(
        &mut self,
        index: usize,
        device: Device,
        freeze: bool,
        reading: Option<model::Reading>,
    ) {
        self.edit();
        let effect = &mut self.project.effects[index];
        let capture = reading.filter(|r| r.contribution.iter().flatten().any(|v| v.abs() > 0.005));
        for control in &mut effect.controls {
            if control.id == model::FREEZE {
                control.value = f64::from(u8::from(freeze));
            } else if control.id == model::CAPTURED {
                control.value = f64::from(u8::from(freeze && capture.is_some()));
            } else if freeze
                && let Some(reading) = capture
                && control.id >= model::FROZEN
            {
                let i = (control.id - model::FROZEN) as usize;
                if let Some(&v) = reading
                    .contribution
                    .get(i / crate::project::MAX_TRACKS)
                    .and_then(|band| band.get(i % crate::project::MAX_TRACKS))
                    && let Some(value) =
                        device.normalized(control.id, f64::from(v.clamp(-4.0, 4.0)))
                {
                    control.value = value;
                }
            }
        }
    }

    fn matrix_field(&mut self, ui: &mut Ui, index: usize, device: Device, id: u32, label: &str) {
        let Some((min, max, unit, logarithmic)) = device.range(id) else {
            return;
        };
        let normalized = self.matrix_value(index, id, self.arrange.cursor.beat);
        let choices = device.options(id);
        let from_unit = |value: f64| {
            if logarithmic {
                min * (max / min).powf(value)
            } else {
                min + (max - min) * value
            }
        };
        let mut value = from_unit(f64::from(normalized));
        if !label.is_empty() {
            ui.label(RichText::new(label).size(10.0));
        }
        if choices.is_empty() {
            let speed = if unit == "Hz" {
                4.0
            } else if unit == "%" {
                0.5
            } else {
                0.1
            };
            let response = ui.add_sized(
                vec2(if unit == "Hz" { 69.0 } else { 53.0 }, 20.0),
                egui::DragValue::new(&mut value)
                    .range(min..=max)
                    .speed(speed)
                    .fixed_decimals(usize::from(!matches!(unit, "Hz" | "%")))
                    .suffix(if unit.is_empty() {
                        "".into()
                    } else {
                        format!(" {unit}")
                    }),
            );
            if response.changed() {
                self.matrix_set(index, device, id, value as f32, true);
            }
            self.matrix_automation(&response, index, id);
        } else {
            let mut choice = (value.round() as usize).min(choices.len() - 1);
            let response = egui::ComboBox::from_id_salt(("matrix-choice", id))
                .width(76.0)
                .selected_text(choices[choice])
                .show_ui(ui, |ui| {
                    for (i, label) in choices.iter().enumerate() {
                        ui.selectable_value(&mut choice, i, *label);
                    }
                })
                .response;
            if choice as f64 != value.round() {
                self.matrix_set(index, device, id, choice as f32, false);
            }
            self.matrix_automation(&response, index, id);
        }
    }

    pub(super) fn matrix_automation(&mut self, response: &Response, index: usize, id: u32) {
        response.context_menu(|ui| {
            if text_button(ui, "Write automation at edit cursor").clicked()
                && let Some(value) = self.project.effects[index]
                    .controls
                    .iter()
                    .find(|c| c.id == id)
                    .map(|c| c.value as f32)
            {
                let beat = self.arrange.cursor.beat;
                self.edit();
                let lanes = &mut self.project.effects[index].automation;
                if let Some(lane) = lanes.iter_mut().find(|lane| lane.id == id) {
                    match lane
                        .points
                        .binary_search_by(|point| point.beat.total_cmp(&beat))
                    {
                        Ok(i) => lane.points[i].value = value,
                        Err(i) if lane.points.len() < 4096 => lane
                            .points
                            .insert(i, crate::project::Breakpoint { beat, value }),
                        _ => {}
                    }
                } else {
                    lanes.push(crate::effects::ControlAutomation {
                        id,
                        points: vec![crate::project::Breakpoint { beat, value }],
                    });
                }
                ui.close();
            }
            if self.project.effects[index]
                .automation
                .iter()
                .any(|lane| lane.id == id)
                && text_button(ui, "Clear automation").clicked()
            {
                self.edit();
                self.project.effects[index]
                    .automation
                    .retain(|lane| lane.id != id);
                ui.close();
            }
        });
    }
}

fn matrix_plot(
    p: &Painter,
    rect: Rect,
    device: Device,
    effect: &crate::effects::Effect,
    reading: &model::Reading,
) {
    let palette = control_skin::palette(p.ctx());
    let graph = rect.with_max_x(rect.right() - 172.0);
    control_skin::well(p, graph, 4);
    let area = graph.shrink2(vec2(8.0, 4.0));
    let line = Stroke::new(1.0_f32, palette.grid_ink(29));
    for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
        p.vline(area.left() + area.width() * t, area.y_range(), line);
        p.hline(area.x_range(), area.top() + area.height() * t, line);
    }
    let point = |x: f32, y: f32| {
        pos2(
            area.left() + area.width() * x,
            area.bottom() - area.height() * y.clamp(0.0, 1.0),
        )
    };
    if device.id == model::EQ {
        for (ink, gains) in [
            (
                BLUE,
                std::array::from_fn(|b| device.value(effect, model::EQ_START + b * 4 + 2)),
            ),
            (MINT, reading.achieved),
        ] {
            let response = model::eq_curve(device, effect, gains);
            let curve = (0..=80)
                .map(|i| {
                    let t = i as f32 / 80.0;
                    point(t, 0.5 + response(20.0 * 1000.0_f32.powf(t)) / 32.0)
                })
                .collect();
            p.add(egui::Shape::line(
                curve,
                Stroke::new(1.5_f32, palette.ink(ink)),
            ));
        }
    } else {
        let threshold = device.value(effect, 4);
        let ratio = device.value(effect, 5);
        let knee = device.value(effect, 8);
        let curve = (0..=64)
            .map(|i| {
                let x = i as f32 / 64.0;
                let input = x * 66.0 - 60.0;
                point(
                    x,
                    x + model::compression(input, threshold, ratio, knee) / 66.0,
                )
            })
            .collect();
        p.line_segment([point(0.0, 0.0), point(1.0, 1.0)], line);
        p.add(egui::Shape::line(
            curve,
            Stroke::new(1.5_f32, palette.ink(BLUE)),
        ));
        if reading.input > 1e-4 {
            let input = (20.0 * reading.input.log10() + 60.0) / 66.0;
            p.circle_filled(
                point(input.clamp(0.0, 1.0), input + reading.achieved[0] / 66.0),
                3.5,
                palette.ink(MINT),
            );
        }
    }
    let x = graph.right() + 9.0;
    let y = rect.top() + 5.0;
    let request = if device.id == model::EQ {
        "Requested curve".into()
    } else {
        format!("Requested {:+.1} dB", reading.requested[0])
    };
    let result = if device.id == model::EQ {
        "Estimated aggregate".into()
    } else {
        format!("Achieved {:+.1} dB", reading.achieved[0])
    };
    text(p, pos2(x, y), Align2::LEFT_TOP, request, 10.0, BLUE);
    text(p, pos2(x, y + 12.0), Align2::LEFT_TOP, result, 10.0, MINT);
    text(
        p,
        pos2(x, y + 24.0),
        Align2::LEFT_TOP,
        format!("L/R correlation {:+.2}", reading.correlation),
        9.0,
        MUTED,
    );
}
