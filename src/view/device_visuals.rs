use super::*;
use crate::core_library::advanced::{self, BandReadings};
use crate::core_library::{Device, SaturationCurve};

struct Plot {
    painter: Painter,
    axes: Rect,
}

impl Plot {
    fn new(p: &Painter, rect: Rect, name: &str, detail: &str) -> Self {
        let p = p.with_clip_rect(rect);
        control_skin::well(&p, rect, CONTENT_RADIUS);
        text(
            &p,
            rect.left_top() + vec2(7.0, 5.0),
            Align2::LEFT_TOP,
            name,
            10.0,
            TEXT,
        );
        text(
            &p,
            rect.right_top() + vec2(-7.0, 5.0),
            Align2::RIGHT_TOP,
            detail,
            9.0,
            MUTED,
        );
        let axes = Rect::from_min_max(
            rect.left_top() + vec2(8.0, 20.0),
            rect.right_bottom() - vec2(8.0, 7.0),
        );
        let grid = Stroke::new(1.0_f32, control_skin::palette(p.ctx()).grid_ink(24));
        for tick in 0..=4 {
            let t = tick as f32 * 0.25;
            p.hline(axes.x_range(), axes.bottom() - t * axes.height(), grid);
            p.vline(axes.left() + t * axes.width(), axes.y_range(), grid);
        }
        Self {
            painter: p.with_clip_rect(axes),
            axes,
        }
    }

    fn point(&self, x: f32, y: f32) -> Pos2 {
        pos2(
            self.axes.left() + x * self.axes.width(),
            self.axes.bottom() - y.clamp(0.0, 1.0) * self.axes.height(),
        )
    }

    fn stroke(&self, ink: Color32, width: f32) -> Stroke {
        Stroke::new(width, control_skin::palette(self.painter.ctx()).ink(ink))
    }

    fn curve(&self, ink: Color32, calculate: impl Fn(f32) -> f32) {
        self.painter.add(egui::Shape::line(
            (0..=96)
                .map(|i| {
                    let x = i as f32 / 96.0;
                    self.point(x, calculate(x))
                })
                .collect(),
            self.stroke(ink, 1.5),
        ));
    }

    fn segment(&self, from: [f32; 2], to: [f32; 2], ink: Color32) {
        self.painter.line_segment(
            [self.point(from[0], from[1]), self.point(to[0], to[1])],
            self.stroke(ink, 1.5),
        );
    }

    fn bar(&self, x: f32, width: f32, from: f32, to: f32, ink: Color32) {
        let p = &self.painter;
        let rect = Rect::from_two_pos(self.point(x, from), self.point(x + width, to));
        p.rect_filled(rect, 1, control_skin::palette(p.ctx()).ink(ink));
    }
}

pub(super) fn meters(p: &Painter, area: Rect, readings: &[(&str, f32, Color32, bool)]) {
    let palette = control_skin::palette(p.ctx());
    for (i, &(label, amplitude, ink, reduction)) in readings.iter().enumerate() {
        let width = area.width() / readings.len() as f32;
        let cell = Rect::from_min_size(
            area.min + vec2(i as f32 * width, 0.0),
            vec2(width, area.height()),
        )
        .shrink2(vec2(2.0, 0.0));
        let lane = cell.with_max_y(cell.bottom() - 14.0);
        control_skin::well(p, lane, 3);
        let db = 20.0 * amplitude.max(0.000_001).log10();
        let fraction = if reduction {
            (-db / 18.0).clamp(0.0, 1.0)
        } else {
            ((db + 60.0) / 66.0).clamp(0.0, 1.0)
        };
        let fill = lane.shrink(2.0);
        if fraction > 0.0 {
            let y = fill.height() * fraction;
            let (top, bottom) = if reduction {
                (fill.top(), fill.top() + y)
            } else {
                (fill.bottom() - y, fill.bottom())
            };
            p.rect_filled(
                Rect::from_min_max(pos2(fill.left(), top), pos2(fill.right(), bottom)),
                1,
                palette.ink(ink),
            );
        }
        control_skin::centered_label(p, cell.with_min_y(lane.bottom()), label, 9.0, ink);
    }
}

pub(super) fn effect(
    ui: &mut Ui,
    device: Device,
    values: [f32; 8],
    levels: [f32; 3],
    bands: Option<BandReadings>,
    rate: f32,
    height: f32,
) {
    let (panel, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let p = ui.painter();
    let [input, reduction, output] = levels;
    let [a, b, c, d, e, f, _, _] = values;
    let plot_rect = if device.midi {
        panel
    } else {
        let mut readings = vec![("In", input, BLUE, false), ("Out", output, MINT, false)];
        if device.reports_reduction() {
            readings.insert(1, ("GR", reduction, AMBER, true));
        }
        let split = panel.right() - 20.0 * readings.len() as f32;
        meters(p, panel.with_min_x(split), &readings);
        response.control_info("Device Meter", "Shows peak input and output in dBFS, with gain reduction when the device reports it.").value_tip(format!(
            "Peak input  {} dBFS\nPeak output  {} dBFS{}",
            dbfs_readout(input),
            dbfs_readout(output),
            if device.reports_reduction() {
                format!(
                    "\nGain reduction  {:.1} dB",
                    -20.0 * reduction.max(1.0e-6).log10()
                )
            } else {
                String::new()
            }
        ));
        panel.with_max_x(split - 5.0)
    };
    match device.id {
        "eq" | "parametric-eq" | "high-pass" | "bass-width" | "dynamic-eq" => {
            let end = (rate * 0.45).clamp(200.0, 20_000.0);
            let (label, detail) = match device.id {
                "bass-width" => ("Side response", format!("{a:.0} Hz crossover")),
                "high-pass" | "parametric-eq" => ("Frequency response", format!("{a:.0} Hz")),
                "dynamic-eq" => ("Live cut / maximum", format!("{a:.0} Hz")),
                _ => (
                    "Frequency response",
                    format!("20 Hz–{:.0} kHz", end * 0.001),
                ),
            };
            let plot = Plot::new(p, plot_rect, label, &detail);
            let y = |x: f32, gain| {
                let hz = 20.0 * (end / 20.0).powf(x);
                let db = device.frequency_response([a, b, c, d, e, f], rate, hz, gain);
                if matches!(device.id, "high-pass" | "bass-width") {
                    (db + 32.0) / 36.0
                } else {
                    0.5 + db / 36.0
                }
            };
            if device.id == "dynamic-eq" {
                let limit = 10.0_f32.powf(-d / 20.0);
                plot.curve(AMBER, |x| y(x, limit));
            }
            plot.curve(MINT, |x| y(x, reduction));
        }
        "utility" => {
            let plot = Plot::new(p, plot_rect, "Stereo gain", &format!("{a:+.1} dB"));
            let balance = c * 0.01;
            plot.bar(0.13, 0.18, 0.0, (1.0 - balance.max(0.0)) * 0.9, BLUE);
            plot.bar(0.41, 0.18, 0.0, b * 0.005 * 0.9, AMBER);
            plot.bar(0.69, 0.18, 0.0, (1.0 + balance.min(0.0)) * 0.9, MINT);
            for (x, label) in [(0.22, "L"), (0.50, "Width"), (0.78, "R")] {
                text(
                    &plot.painter,
                    plot.point(x, 0.27),
                    Align2::CENTER_CENTER,
                    label,
                    9.0,
                    TEXT,
                );
            }
        }
        "drive" | "soft-clip" => {
            let saturator = device.id == "drive";
            let mode = SaturationCurve::from_index(d);
            let detail = if saturator {
                format!("{b:.0}% tone")
            } else {
                format!("{b:.1} dBFS ceiling")
            };
            let plot = Plot::new(p, plot_rect, "Transfer curve", &detail);
            let gain = 10.0_f32.powf(a / 20.0);
            let clip_scale = 10.0_f32.powf(b / 20.0) / 0.75;
            plot.segment([0.0, 0.0], [1.0, 1.0], MUTED);
            plot.curve(MINT, |x| {
                let sample = x * 2.0 - 1.0;
                let out = if saturator {
                    let wet = mode.shape(sample * gain) / gain.sqrt();
                    sample + (wet - sample) * c * 0.01
                } else {
                    let level = (sample * gain / clip_scale).abs();
                    let knee = (level - 0.5).clamp(0.0, 0.5);
                    ((level.min(0.5) + knee - knee * knee) * clip_scale).copysign(sample)
                };
                0.5 + 0.5 * out
            });
        }
        "echo" | "short-echo" => {
            let detail = if device.id == "short-echo" {
                format!("{a:.0} ms · {e:.0} Hz")
            } else {
                format!("{a:.0} ms")
            };
            let plot = Plot::new(p, plot_rect, "Feedback taps", &detail);
            let feedback = b * 0.01;
            let crossfeed = c * 0.01;
            let duration = (a + f) * 8.5;
            let mut tap = [d * 0.01, 0.0];
            for n in 1..=8 {
                for (i, ink) in [BLUE, MINT].into_iter().enumerate() {
                    let delay = a + if i == 0 { 0.0 } else { f };
                    let t = n as f32 * delay / duration;
                    let time = if f == 0.0 && i == 1 { t + 0.007 } else { t };
                    if tap[i] > 0.002 {
                        plot.segment([time, 0.05], [time, 0.05 + 0.9 * tap[i].sqrt()], ink);
                    }
                }
                tap = [
                    (tap[0] + (tap[1] - tap[0]) * crossfeed) * feedback,
                    (tap[1] + (tap[0] - tap[1]) * crossfeed) * feedback,
                ];
            }
        }
        "room-reverb" => {
            let plot = Plot::new(
                p,
                plot_rect,
                "Decay guide",
                &format!("{b:.1} s · {c:.0} Hz"),
            );
            let wet = d * 0.01;
            let window = if b <= 1.0 {
                1.0
            } else if b <= 3.0 {
                3.0
            } else {
                10.0
            };
            let onset = crate::stock_reverb::first_reflection_seconds(a);
            let reflection = onset / window;
            plot.segment([reflection, 0.0], [reflection, wet.sqrt()], MUTED);
            plot.curve(BLUE, |x| {
                let t = window * x - onset;
                if t < 0.0 {
                    0.0
                } else {
                    wet.sqrt() * (1.0 - t / b).max(0.0)
                }
            });
        }
        "transpose" => {
            let plot = Plot::new(p, plot_rect, "MIDI pitch map", &format!("{a:+.0} st"));
            plot.segment([0.0, 0.0], [1.0, 1.0], MUTED);
            plot.curve(MINT, |input| input + a / 127.0);
        }
        "velocity" => {
            let plot = Plot::new(p, plot_rect, "Velocity in → out", "1–127");
            plot.segment([0.0, 0.0], [1.0, 1.0], MUTED);
            plot.curve(MINT, |input| {
                (input * a * 0.01 + b / 127.0).max(1.0 / 127.0)
            });
        }
        "repeat" => {
            let division = a.round().clamp(0.0, 3.0) as u32;
            let count = 2 << division;
            let plot = Plot::new(p, plot_rect, "Taps over one beat", &format!("{b:.0}% gate"));
            for n in 0..count {
                plot.bar(
                    n as f32 / count as f32,
                    b * 0.01 / count as f32,
                    0.12,
                    0.86,
                    MINT,
                );
            }
        }
        "spectral-soother" => {
            let plot = Plot::new(
                p,
                plot_rect,
                "Adaptive reduction",
                &format!("{e:.0}–{f:.0} Hz"),
            );
            let x = |hz: f32| (hz / 20.0).ln() / 1000.0_f32.ln();
            for edge in [e, f] {
                plot.segment([x(edge), 0.0], [x(edge), 1.0], BLUE);
            }
            if let Some(bands) = bands {
                for (i, amount) in bands.into_iter().enumerate() {
                    if amount <= 0.0 {
                        continue;
                    }
                    let reduction = -20.0 * amount.log10();
                    plot.bar(
                        (x(advanced::analyzer_hz(i)) - 0.01).max(0.0),
                        0.02,
                        1.0,
                        1.0 - reduction / 18.0,
                        AMBER,
                    );
                }
            }
        }
        "resonance-reducer" | "de-esser" => {
            let dual = device.id == "resonance-reducer";
            let detail = if dual {
                format!("{a:.0} / {c:.0} Hz")
            } else {
                format!("{a:.0} Hz")
            };
            let plot = Plot::new(
                p,
                plot_rect,
                if dual {
                    "Target bands · maximum cut"
                } else {
                    "Sibilance · maximum cut"
                },
                &detail,
            );
            let maximum = 10.0_f32.powf(-(if dual { f } else { c }) / 20.0);
            let response = |frequency, q, amount, t: f32| {
                let hz = 20.0 * 1000.0_f32.powf(t);
                0.9 + advanced::resonance_response(rate, hz, frequency, q, amount) / 24.0
            };
            plot.curve(MUTED, |t| response(a, if dual { b } else { d }, maximum, t));
            if dual {
                plot.curve(MUTED, |t| response(c, d, maximum, t));
            }
            if let Some(bands) = bands {
                plot.curve(MINT, |t| response(a, if dual { b } else { d }, bands[0], t));
                if dual {
                    plot.curve(BLUE, |t| response(c, d, bands[1], t));
                }
            }
        }
        "tilt-eq" => {
            let plot = Plot::new(p, plot_rect, "Shelf response", &format!("{a:.0} Hz pivot"));
            plot.curve(MINT, |t| {
                0.5 + advanced::tilt_response(rate, 20.0 * 1000.0_f32.powf(t), [a, b, c]) / 36.0
            });
        }
        "gate" => {
            let plot = Plot::new(p, plot_rect, "Input → output", &format!("{a:.1} dBFS"));
            plot.segment([0.0, 0.0], [1.0, 1.0], MUTED);
            plot.curve(MINT, |t| {
                let db = t * 90.0 - 90.0;
                t - ((a - db).max(0.0) * (c - 1.0)).min(b) / 90.0
            });
        }
        "transient-shaper" => {
            let plot = Plot::new(
                p,
                plot_rect,
                "Attack / sustain gain",
                &format!("{c:.0} ms window"),
            );
            plot.segment([0.0, 0.5], [1.0, 0.5], MUTED);
            plot.bar(0.18, 0.24, 0.5, 0.5 + a / 27.0, BLUE);
            plot.bar(0.58, 0.24, 0.5, 0.5 + b / 27.0, MINT);
        }
        "multiband-compressor" => {
            let plot = Plot::new(
                p,
                plot_rect,
                "Band thresholds / reduction",
                &format!("{e:.0} / {f:.0} Hz"),
            );
            let position = |hz: f32| (hz / 20.0).ln() / 1000.0_f32.ln();
            let splits = [0.0, position(e), position(f), 1.0];
            for (i, (threshold, ink)) in [(a, BLUE), (b, MINT), (c, AMBER)].into_iter().enumerate()
            {
                plot.bar(
                    splits[i],
                    (splits[i + 1] - splits[i] - 0.007).max(0.0),
                    0.0,
                    (threshold + 60.0) / 66.0,
                    ink,
                );
                if let Some(readings) = bands {
                    let cut = (-20.0 * readings[i].max(1e-6).log10() / 24.0).clamp(0.0, 1.0);
                    plot.bar(
                        splits[i],
                        (splits[i + 1] - splits[i] - 0.007).max(0.0),
                        1.0,
                        1.0 - cut,
                        CORAL,
                    );
                }
            }
        }
        "stereo-chorus" | "auto-pan" => {
            let chorus = device.id == "stereo-chorus";
            let plot = Plot::new(
                p,
                plot_rect,
                if chorus {
                    "Delay modulation"
                } else {
                    "L / R modulation"
                },
                &format!("{a:.2} Hz"),
            );
            let (phase, shape, depth) = if chorus {
                (d, 0.0, b / 9.0)
            } else {
                (c, d, b * 0.01)
            };
            for (i, ink) in [BLUE, MINT].into_iter().enumerate() {
                plot.curve(ink, |t| {
                    0.5 + 0.45 * depth * advanced::stereo_lfo(t + i as f32 * phase / 360.0, shape)
                });
            }
        }
        "bit-crusher" => {
            let plot = Plot::new(
                p,
                plot_rect,
                "Quantization curve",
                &format!("{a:.0} bit · {b:.0} Hz"),
            );
            plot.segment([0.0, 0.0], [1.0, 1.0], MUTED);
            let quant = 2.0_f32.powf(a.round() - 1.0);
            let output = 10.0_f32.powf(d / 20.0);
            plot.curve(MINT, |t| {
                let x = t * 2.0 - 1.0;
                let step = (x * quant).round() / quant;
                0.5 + (x + (step - x) * c * 0.01) * output * 0.5
            });
        }
        _ => {
            Plot::new(p, plot_rect, "Signal", "");
        }
    }
}

pub(super) fn instrument(ui: &mut Ui, instrument: Instrument, levels: [f32; 2], height: f32) {
    let (panel, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let drums = instrument.is_drums();
    let pitch = if drums { 36 } else { 48 };
    let seconds = if drums { 0.16 } else { 0.060 };
    let preview = Clip::new(
        "Preview".into(),
        1.0,
        Source::Midi(vec![Note {
            beat: 0.0,
            length: 1.0,
            pitch,
            velocity: 1.0,
        }]),
    );
    let p = ui.painter();
    let split = panel.right() - 33.0;
    let plot = Plot::new(
        p,
        panel.with_max_x(split - 3.0),
        "Preview wave",
        if drums { "Kick" } else { "C3" },
    );
    plot.curve(BLUE, |x| {
        let [left, right] = crate::engine::render_clip(
            &preview,
            Some(instrument),
            f64::from(x) * seconds * 2.0,
            120.0,
        );
        0.5 + (left + right) * 0.25
    });
    meters(
        p,
        panel.with_min_x(split),
        &[("L", levels[0], BLUE, false), ("R", levels[1], MINT, false)],
    );
    response.info_tip("Example note waveform and live track output");
}
