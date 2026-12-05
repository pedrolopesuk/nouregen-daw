use super::*;

const OPEN: &str = "nouregen-info-open";
const DOCK: &str = "nouregen-info-dock";
const HELP: &str = "nouregen-info-help";
const WIDTH: f32 = 270.0;
const HEIGHT: f32 = 138.0;
const VALUE_DELAY: f64 = 2.0;

#[derive(Clone)]
struct Help {
    title: String,
    description: String,
}

#[derive(Clone, Copy)]
struct ValueHover {
    widget: egui::Id,
    entered: f64,
    pass: u64,
}

impl ValueHover {
    fn update(previous: Option<Self>, widget: egui::Id, now: f64, pass: u64) -> Self {
        let entered = previous
            .filter(|previous| previous.widget == widget && pass <= previous.pass + 1)
            .map_or(now, |previous| previous.entered);
        Self {
            widget,
            entered,
            pass,
        }
    }
}

pub(super) fn is_open(ctx: &Context) -> bool {
    ctx.data(|data| data.get_temp(egui::Id::new(OPEN)).unwrap_or(false))
}

pub(super) fn toggle(ctx: &Context) {
    let open = !is_open(ctx);
    ctx.data_mut(|data| {
        data.insert_temp(egui::Id::new(OPEN), open);
        data.remove::<Help>(egui::Id::new(HELP));
    });
}

pub(super) fn begin(ctx: &Context) {
    ctx.data_mut(|data| data.remove::<Rect>(egui::Id::new(DOCK)));
}

pub(super) fn reserve(ui: &Ui) -> Option<Rect> {
    let ctx = ui.ctx();
    if !is_open(ctx) || ctx.data(|data| data.get_temp::<Rect>(egui::Id::new(DOCK)).is_some()) {
        return None;
    }
    let bounds = ui.available_rect_before_wrap().intersect(ui.clip_rect());
    let width = WIDTH.min(bounds.width() * 0.38);
    let rect = bounds.with_max_x(bounds.left() + width);
    ctx.data_mut(|data| data.insert_temp(egui::Id::new(DOCK), rect));
    Some(bounds.with_min_x(rect.right() + f32::from(PANE_GAP)))
}

pub(super) fn reserve_library(ui: &Ui) -> Option<Rect> {
    if !is_open(ui.ctx()) {
        return None;
    }
    let bounds = ui.available_rect_before_wrap().intersect(ui.clip_rect());
    let height = HEIGHT.min(bounds.height() * 0.4);
    let gap = f32::from(PANE_GAP);
    let rect = Rect::from_min_max(
        pos2(bounds.left(), bounds.bottom() - height),
        pos2(bounds.right(), bounds.bottom()),
    );
    ui.ctx()
        .data_mut(|data| data.insert_temp(egui::Id::new(DOCK), rect));
    Some(bounds.with_max_y(rect.top() - gap))
}

pub(super) fn draw(ctx: &Context) {
    if !is_open(ctx) {
        return;
    }
    let gap = f32::from(PANE_GAP);
    let bounds = ctx.content_rect();
    let dock = ctx.data(|data| data.get_temp::<Rect>(egui::Id::new(DOCK)));
    let rect = dock.unwrap_or_else(|| {
        let top = (bounds.bottom() - (32.0 + gap * 3.0) - HEIGHT).max(bounds.top());
        Rect::from_min_size(pos2(bounds.left() + gap, top), vec2(WIDTH, HEIGHT))
    });
    let help = ctx
        .data(|data| data.get_temp::<Help>(egui::Id::new(HELP)))
        .unwrap_or_else(|| Help {
            title: "Info View".into(),
            description: "Hover over a control to see what it does.".into(),
        });
    let palette = control_skin::palette(ctx);
    egui::Area::new(egui::Id::new("info-view"))
        .fixed_pos(rect.min)
        .show(ctx, |ui| {
            ui.set_min_size(rect.size());
            Frame::NONE
                .fill(palette.panel)
                .stroke(Stroke::new(1.0_f32, palette.control_border()))
                .corner_radius(PANE_RADIUS)
                .inner_margin(Margin::same(9))
                .show(ui, |ui| {
                    ui.set_min_size(rect.size() - vec2(20.0, 20.0));
                    ui.set_max_width((rect.width() - 20.0).max(1.0));
                    ui.horizontal(|ui| {
                        let title_width = (ui.available_width() - 32.0).max(1.0);
                        ui.add_sized(
                            vec2(title_width, 22.0),
                            egui::Label::new(RichText::new(&help.title).size(12.0).strong())
                                .halign(Align::LEFT)
                                .truncate(),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let close = ui.add(egui::Button::new("×").min_size(vec2(22.0, 22.0)));
                            close.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::WidgetType::Button,
                                    true,
                                    "Close Info View",
                                )
                            });
                            if close.clicked() {
                                toggle(ctx);
                            }
                        });
                    });
                    ui.separator();
                    let height = (rect.bottom() - ui.cursor().top() - 10.0).max(15.0);
                    egui::ScrollArea::vertical()
                        .id_salt((&help.title, &help.description))
                        .max_height(height)
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(RichText::new(help.description).size(11.5)).wrap(),
                            );
                        });
                });
        });
}

pub(super) trait InfoTip {
    fn info_tip(self, text: impl Into<egui::WidgetText>) -> Self;
    fn disabled_info_tip(self, text: impl Into<egui::WidgetText>) -> Self;
    fn control_info(self, title: &str, description: impl AsRef<str>) -> Self;
    fn value_tip(self, value: impl Into<egui::WidgetText>) -> Self;
}

fn help(ctx: &Context, title: &str, description: &str) {
    ctx.data_mut(|data| {
        data.insert_temp(
            egui::Id::new(HELP),
            Help {
                title: title.to_owned(),
                description: description.to_owned(),
            },
        )
    });
}

impl InfoTip for Response {
    fn info_tip(self, text: impl Into<egui::WidgetText>) -> Self {
        if is_open(&self.ctx) && (self.hovered() || self.dragged()) {
            let text = text.into();
            let text = text.text();
            let (title, description) = text.split_once(" · ").unwrap_or(("Info View", text));
            help(&self.ctx, title, description);
        }
        self
    }

    fn disabled_info_tip(self, text: impl Into<egui::WidgetText>) -> Self {
        if is_open(&self.ctx) && !self.enabled() && self.contains_pointer() {
            let text = text.into();
            let text = text.text();
            let (title, description) = text.split_once(" · ").unwrap_or(("Unavailable", text));
            help(&self.ctx, title, description);
        }
        self
    }

    fn control_info(self, title: &str, description: impl AsRef<str>) -> Self {
        if is_open(&self.ctx) && (self.hovered() || self.dragged()) {
            help(&self.ctx, title, description.as_ref());
        }
        self
    }

    fn value_tip(self, value: impl Into<egui::WidgetText>) -> Self {
        if self.hovered() && !self.dragged() {
            let ctx = &self.ctx;
            let now = ctx.input(|input| input.time);
            let pass = ctx.cumulative_pass_nr();
            let timer = ctx.data_mut(|data| {
                let key = egui::Id::new("nouregen-value-hover");
                let timer = ValueHover::update(data.get_temp(key), self.id, now, pass);
                data.insert_temp(key, timer);
                timer
            });
            let remaining = VALUE_DELAY - (now - timer.entered);
            if remaining > 0.0 {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(remaining));
            } else {
                self.show_tooltip_text(value);
            }
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_info_routes_control_help_into_the_card() {
        let ctx = Context::default();
        let control = Rect::from_min_size(pos2(35.0, 35.0), vec2(65.0, 22.0));
        let frame = |events| {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 500.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    begin(ctx);
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.interact(control, egui::Id::new("test-control"), Sense::click())
                            .control_info("Pan", "Positions the channel in the stereo field.")
                            .value_tip("Center");
                    });
                    draw(ctx);
                },
            );
        };
        let hover = || vec![egui::Event::PointerMoved(control.center())];
        let help = || ctx.data(|data| data.get_temp::<Help>(egui::Id::new(HELP)));
        frame(vec![]);
        frame(hover());
        assert!(help().is_none());
        toggle(&ctx);
        frame(hover());
        let entry = help().unwrap();
        assert_eq!(entry.title, "Pan");
        assert_eq!(
            entry.description,
            "Positions the channel in the stereo field."
        );
        frame(vec![egui::Event::PointerMoved(pos2(250.0, 80.0))]);
        assert_eq!(help().unwrap().title, "Pan");
        toggle(&ctx);
        assert!(help().is_none());
    }

    #[test]
    fn hover_value_waits_two_seconds_and_restarts_on_another_control() {
        let ctx = Context::default();
        let rect = Rect::from_min_size(pos2(35.0, 35.0), vec2(65.0, 22.0));
        let frame = |time, events| {
            ctx.run(
                egui::RawInput {
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.interact(rect, egui::Id::new("first"), Sense::click())
                            .control_info("First", "Help belongs only in Info View.")
                            .value_tip("20 dB");
                        ui.interact(
                            rect.translate(vec2(150.0, 0.0)),
                            egui::Id::new("second"),
                            Sense::click(),
                        )
                        .value_tip("40 dB");
                    });
                },
            )
            .shapes
            .iter()
            .filter_map(|shape| {
                if let egui::Shape::Text(text) = &shape.shape {
                    Some(text.galley.text().to_owned())
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
        };
        let _ = frame(0.0, vec![]);
        let _ = frame(0.1, vec![egui::Event::PointerMoved(rect.center())]);
        assert!(!frame(2.0, vec![]).iter().any(|text| text.contains("20 dB")));
        let _ = frame(2.2, vec![]);
        let displayed = frame(2.25, vec![]);
        assert!(
            displayed.iter().any(|text| text == "20 dB"),
            "{displayed:?}"
        );
        let text = frame(
            2.3,
            vec![egui::Event::PointerMoved(rect.center() + vec2(150.0, 0.0))],
        );
        assert!(
            text.iter()
                .all(|text| !text.contains("Help belongs") && !text.contains("40 dB"))
        );
    }
}
