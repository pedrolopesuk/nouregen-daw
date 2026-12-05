use super::{design::*, *};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum ControlSet {
    #[default]
    Flat,
    Alloy,
    Graphite,
    Brushed,
    Bakelite,
    Studio,
    ConsoleFaders,
    Photoreal,
    CustomA,
    CustomB,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum WorkspaceTheme {
    #[default]
    Dark,
    Light,
    Dawn,
}

impl WorkspaceTheme {
    pub const ALL: [Self; 3] = [Self::Dark, Self::Light, Self::Dawn];

    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Light => "Light",
            Self::Dawn => "Dawn",
        }
    }

    pub fn load() -> Self {
        let saved = crate::browser::workspace_value("workspace-theme");
        Self::ALL
            .into_iter()
            .find(|theme| saved.as_deref() == Some(theme.label()))
            .unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Finish {
    #[default]
    Graphite,
    Flat,
    Brushed,
    Bakelite,
    Studio,
    Alloy,
    Photoreal,
}

impl Finish {
    const ALL: [Self; 7] = [
        Self::Flat,
        Self::Graphite,
        Self::Brushed,
        Self::Bakelite,
        Self::Studio,
        Self::Photoreal,
        Self::Alloy,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Flat => "Flat",
            Self::Graphite => "Graphite",
            Self::Alloy => "Alloy Console",
            Self::Brushed => "Brushed Aluminum",
            Self::Bakelite => "Bakelite",
            Self::Studio => "Studio Console",
            Self::Photoreal => "Studio Hardware",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Flat => "flat",
            Self::Graphite => "graphite",
            Self::Alloy => "alloy",
            Self::Brushed => "brushed",
            Self::Bakelite => "bakelite",
            Self::Studio => "studio",
            Self::Photoreal => "photoreal",
        }
    }

    fn skin(self) -> &'static Skin {
        match self {
            Self::Flat => &FLAT,
            Self::Graphite => &GRAPHITE,
            Self::Alloy => &ALLOY,
            Self::Brushed => &BRUSHED,
            Self::Bakelite => &BAKELITE,
            Self::Studio => &STUDIO,
            Self::Photoreal => &PHOTOREAL,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct ControlParts {
    rotary: Finish,
    fader: Finish,
    switch: Finish,
}

impl ControlParts {
    fn format(self) -> String {
        format!(
            "{} {} {}",
            self.rotary.key(),
            self.fader.key(),
            self.switch.key()
        )
    }

    fn parse(line: &str) -> Self {
        let mut finishes = line.split_whitespace().map(|name| {
            Finish::ALL
                .into_iter()
                .find(|f| f.key() == name)
                .unwrap_or_default()
        });
        Self {
            rotary: finishes.next().unwrap_or_default(),
            fader: finishes.next().unwrap_or_default(),
            switch: finishes.next().unwrap_or_default(),
        }
    }

    pub(super) fn edit(&mut self, ui: &mut Ui) -> bool {
        let initial = *self;
        for (label, finish) in [
            ("Knobs", &mut self.rotary),
            ("Faders", &mut self.fader),
            ("Switches", &mut self.switch),
        ] {
            ui.menu_button(format!("{label}   {}", finish.label()), |ui| {
                for material in Finish::ALL {
                    if ui
                        .selectable_value(finish, material, material.label())
                        .clicked()
                    {
                        ui.close_kind(egui::UiKind::Menu);
                    }
                }
            });
        }
        *self != initial
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Rendering {
    Legacy,
    Alloy,
    Flat,
    Hardware,
    ConsoleFader,
}

#[derive(Clone, Copy)]
struct Rotary {
    center: Color32,
    edge: Color32,
    face: [u8; 3],
    rim: u8,
    relief: f32,
    lobes: u8,
    pointer: Option<Color32>,
    rendering: Rendering,
}

#[derive(Clone, Copy)]
struct Fader {
    rail: Color32,
    surface: Color32,
    sheen: Color32,
    grip: Color32,
    broad: bool,
    rendering: Rendering,
}

#[derive(Clone, Copy)]
struct Switch {
    face: Color32,
    raised: Color32,
    radius: u8,
    lamp: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Palette {
    pub shell: Color32,
    pub panel: Color32,
    pub canvas: Color32,
    pub alloy: bool,
    theme: WorkspaceTheme,
    rendering: Rendering,
}

#[derive(Clone, Copy)]
struct Skin {
    palette: Palette,
    rotary: Rotary,
    fader: Fader,
    switch: Switch,
}

const GRAPHITE: Skin = Skin {
    palette: Palette {
        theme: WorkspaceTheme::Dark,
        shell: SHELL,
        panel: PANEL,
        canvas: CANVAS,
        alloy: false,
        rendering: Rendering::Legacy,
    },
    rotary: Rotary {
        center: Color32::from_rgb(54, 57, 60),
        edge: Color32::from_gray(79),
        face: [60, 63, 67],
        rim: 71,
        relief: 0.74,
        lobes: 20,
        pointer: None,
        rendering: Rendering::Legacy,
    },
    fader: Fader {
        rail: Color32::from_gray(20),
        surface: Color32::from_rgb(87, 95, 103),
        sheen: Color32::from_rgb(139, 151, 160),
        grip: Color32::from_gray(26),
        broad: false,
        rendering: Rendering::Legacy,
    },
    switch: Switch {
        face: Color32::from_rgb(50, 56, 62),
        raised: Color32::from_rgb(71, 79, 87),
        radius: 3,
        lamp: false,
    },
};
const BRUSHED: Skin = Skin {
    palette: Palette {
        theme: WorkspaceTheme::Dark,
        shell: SHELL,
        panel: PANEL,
        canvas: CANVAS,
        alloy: false,
        rendering: Rendering::Legacy,
    },
    rotary: Rotary {
        center: Color32::from_rgb(151, 148, 137),
        edge: Color32::from_gray(117),
        face: [152, 147, 135],
        rim: 124,
        relief: 0.27,
        lobes: 20,
        pointer: None,
        rendering: Rendering::Legacy,
    },
    fader: Fader {
        rail: Color32::from_gray(19),
        surface: Color32::from_rgb(164, 157, 139),
        sheen: Color32::from_rgb(213, 208, 190),
        grip: Color32::from_gray(51),
        broad: false,
        rendering: Rendering::Legacy,
    },
    switch: Switch {
        face: Color32::from_rgb(60, 57, 50),
        raised: Color32::from_rgb(85, 78, 64),
        radius: 2,
        lamp: true,
    },
};

const BAKELITE: Skin = Skin {
    palette: Palette {
        theme: WorkspaceTheme::Dark,
        shell: Color32::from_rgb(57, 48, 39),
        panel: Color32::from_rgb(44, 39, 32),
        canvas: Color32::from_rgb(31, 28, 24),
        alloy: false,
        rendering: Rendering::Legacy,
    },
    rotary: Rotary {
        center: Color32::from_rgb(31, 26, 21),
        edge: Color32::from_rgb(140, 109, 74),
        face: [47, 36, 29],
        rim: 55,
        relief: 2.25,
        lobes: 7,
        pointer: Some(Color32::from_rgb(246, 222, 167)),
        rendering: Rendering::Legacy,
    },
    fader: Fader {
        rail: Color32::from_rgb(18, 14, 12),
        surface: Color32::from_rgb(74, 56, 42),
        sheen: Color32::from_rgb(175, 131, 84),
        grip: Color32::from_rgb(21, 15, 11),
        broad: true,
        rendering: Rendering::Legacy,
    },
    switch: Switch {
        face: Color32::from_rgb(62, 47, 35),
        raised: Color32::from_rgb(108, 78, 49),
        radius: 2,
        lamp: true,
    },
};

const STUDIO: Skin = Skin {
    palette: Palette {
        theme: WorkspaceTheme::Dark,
        shell: Color32::from_rgb(41, 60, 64),
        panel: Color32::from_rgb(31, 47, 52),
        canvas: Color32::from_rgb(22, 34, 40),
        alloy: false,
        rendering: Rendering::Legacy,
    },
    rotary: Rotary {
        center: Color32::from_rgb(214, 195, 151),
        edge: Color32::from_rgb(171, 145, 103),
        face: [202, 182, 137],
        rim: 156,
        relief: 1.5,
        lobes: 11,
        pointer: Some(Color32::from_rgb(82, 36, 28)),
        rendering: Rendering::Legacy,
    },
    fader: Fader {
        rail: Color32::from_rgb(15, 22, 25),
        surface: Color32::from_rgb(187, 168, 130),
        sheen: Color32::from_rgb(245, 227, 188),
        grip: Color32::from_rgb(68, 52, 39),
        broad: true,
        rendering: Rendering::Legacy,
    },
    switch: Switch {
        face: Color32::from_rgb(51, 72, 74),
        raised: Color32::from_rgb(83, 108, 102),
        radius: 2,
        lamp: true,
    },
};

const FLAT: Skin = Skin {
    palette: Palette {
        theme: WorkspaceTheme::Dark,
        shell: Color32::from_rgb(52, 56, 60),
        panel: Color32::from_rgb(42, 46, 50),
        canvas: Color32::from_rgb(32, 36, 40),
        alloy: false,
        rendering: Rendering::Flat,
    },
    rotary: Rotary {
        rendering: Rendering::Flat,
        ..GRAPHITE.rotary
    },
    fader: Fader {
        rendering: Rendering::Flat,
        ..GRAPHITE.fader
    },
    switch: Switch {
        face: Color32::from_rgb(53, 59, 65),
        raised: Color32::from_rgb(67, 75, 83),
        radius: 2,
        lamp: false,
    },
};

const PHOTOREAL: Skin = Skin {
    palette: Palette {
        theme: WorkspaceTheme::Dark,
        shell: Color32::from_rgb(54, 52, 48),
        panel: Color32::from_rgb(40, 40, 38),
        canvas: Color32::from_rgb(29, 31, 31),
        alloy: false,
        rendering: Rendering::Hardware,
    },
    rotary: Rotary {
        rendering: Rendering::Hardware,
        edge: Color32::from_rgb(117, 108, 92),
        pointer: Some(Color32::from_rgb(46, 36, 27)),
        ..BRUSHED.rotary
    },
    fader: Fader {
        rendering: Rendering::Hardware,
        ..BAKELITE.fader
    },
    switch: Switch {
        face: Color32::from_rgb(56, 51, 44),
        raised: Color32::from_rgb(83, 73, 59),
        radius: 2,
        lamp: true,
    },
};

const ALLOY: Skin = Skin {
    palette: Palette {
        theme: WorkspaceTheme::Dark,
        shell: Color32::from_rgb(52, 57, 61),
        panel: Color32::from_rgb(40, 44, 48),
        canvas: Color32::from_rgb(30, 33, 37),
        alloy: true,
        rendering: Rendering::Alloy,
    },
    rotary: Rotary {
        rendering: Rendering::Alloy,
        edge: Color32::from_rgb(130, 149, 158),
        pointer: Some(Color32::from_rgb(18, 26, 29)),
        ..BRUSHED.rotary
    },
    fader: Fader {
        rendering: Rendering::Alloy,
        rail: Color32::from_rgb(12, 17, 20),
        ..PHOTOREAL.fader
    },
    switch: Switch {
        face: Color32::from_rgb(111, 126, 132),
        raised: Color32::from_rgb(155, 172, 176),
        radius: 3,
        lamp: true,
    },
};

impl Palette {
    fn with_theme(mut self, theme: WorkspaceTheme) -> Self {
        self.theme = theme;
        let (shell, panel, canvas) = match theme {
            WorkspaceTheme::Dark => (SHELL, PANEL, CANVAS),
            WorkspaceTheme::Light => (
                Color32::from_gray(221),
                Color32::from_gray(234),
                Color32::from_gray(213),
            ),
            WorkspaceTheme::Dawn => (
                Color32::from_rgb(197, 193, 187),
                Color32::from_rgb(214, 210, 202),
                Color32::from_rgb(188, 185, 178),
            ),
        };
        self.shell = shell;
        self.panel = panel;
        self.canvas = canvas;
        self.alloy &= !self.bright();
        self
    }

    pub fn bright(self) -> bool {
        self.theme != WorkspaceTheme::Dark
    }

    pub(super) fn session_selection(self, fill: Color32, selected: bool) -> Color32 {
        if selected {
            fill.lerp_to_gamma(
                if self.bright() {
                    Color32::BLACK
                } else {
                    Color32::WHITE
                },
                0.085,
            )
        } else {
            fill
        }
    }

    pub fn grid_ink(self, alpha: u8) -> Color32 {
        if self.bright() {
            Color32::from_black_alpha(alpha)
        } else {
            Color32::from_white_alpha(alpha)
        }
    }

    pub fn ink(self, color: Color32) -> Color32 {
        if !self.bright() {
            color
        } else if color == TEXT {
            Color32::from_gray(25)
        } else if color == MUTED {
            Color32::from_gray(70)
        } else if color == BLUE {
            Color32::from_rgb(27, 92, 131)
        } else if color == MINT {
            Color32::from_rgb(19, 103, 69)
        } else if color == AMBER {
            Color32::from_rgb(115, 72, 16)
        } else if color == CORAL {
            Color32::from_rgb(151, 51, 47)
        } else {
            color
        }
    }

    pub fn control_border(self) -> Color32 {
        if self.bright() {
            self.shell.lerp_to_gamma(Color32::BLACK, 0.24)
        } else if self.hardware() {
            Color32::from_rgb(72, 71, 64)
        } else if self.flat() {
            Color32::from_rgb(71, 79, 88)
        } else if self.alloy {
            Color32::from_rgb(71, 88, 98)
        } else {
            self.shell.lerp_to_gamma(Color32::from_gray(130), 0.22)
        }
    }

    pub fn focus_border(self) -> Color32 {
        if self.bright() {
            self.ink(BLUE)
        } else if self.hardware() {
            Color32::from_rgb(132, 151, 135)
        } else {
            BLUE.gamma_multiply(0.85)
        }
    }

    pub fn flat(self) -> bool {
        self.rendering == Rendering::Flat
    }

    pub fn hardware(self) -> bool {
        !self.bright() && self.rendering == Rendering::Hardware
    }

    pub fn workspace(self) -> Color32 {
        self.canvas
            .lerp_to_gamma(Color32::BLACK, if self.bright() { 0.13 } else { 0.44 })
    }

    pub fn divider(self) -> Color32 {
        self.panel.lerp_to_gamma(self.shell, 0.47)
    }

    pub fn seam(self) -> Color32 {
        if self.bright() {
            self.control_border()
        } else if self.alloy {
            Color32::from_rgb(18, 26, 31)
        } else if self.hardware() {
            Color32::from_rgb(27, 28, 26)
        } else {
            LINE
        }
    }
    pub fn recess(self) -> Color32 {
        if self.bright() {
            self.canvas.lerp_to_gamma(Color32::WHITE, 0.62)
        } else if self.alloy {
            Color32::from_rgb(15, 23, 28)
        } else if self.hardware() {
            Color32::from_rgb(20, 25, 24)
        } else {
            WELL
        }
    }
    pub fn selected(self) -> Color32 {
        if self.bright() {
            self.panel.lerp_to_gamma(BLUE, 0.67)
        } else if self.alloy {
            Color32::from_rgb(49, 107, 129)
        } else if self.hardware() {
            Color32::from_rgb(56, 94, 79)
        } else if self.flat() {
            Color32::from_rgb(47, 96, 123)
        } else {
            Color32::from_rgb(55, 91, 113)
        }
    }
}

impl ControlSet {
    pub const ALL: [Self; 10] = [
        Self::Flat,
        Self::Photoreal,
        Self::Alloy,
        Self::Graphite,
        Self::Brushed,
        Self::Bakelite,
        Self::Studio,
        Self::ConsoleFaders,
        Self::CustomA,
        Self::CustomB,
    ];
    pub const CUSTOM: [Self; 2] = [Self::CustomA, Self::CustomB];

    pub fn label(self) -> &'static str {
        match self {
            Self::Flat => "Flat",
            Self::Graphite => "Graphite",
            Self::Alloy => "Alloy Console",
            Self::Brushed => "Brushed Aluminum",
            Self::Bakelite => "Bakelite",
            Self::Studio => "Studio Console",
            Self::ConsoleFaders => "Console Faders",
            Self::Photoreal => "Studio Hardware",
            Self::CustomA => "Custom A",
            Self::CustomB => "Custom B",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Flat => "flat",
            Self::Graphite => "graphite",
            Self::Alloy => "alloy",
            Self::Brushed => "brushed",
            Self::Bakelite => "bakelite",
            Self::Studio => "studio",
            Self::ConsoleFaders => "console-faders",
            Self::Photoreal => "photoreal",
            Self::CustomA => "custom-a",
            Self::CustomB => "custom-b",
        }
    }

    pub fn load() -> (Self, [ControlParts; 2]) {
        let value = crate::browser::workspace_file("workspace-controls")
            .and_then(|file| std::fs::read_to_string(file).ok())
            .unwrap_or_default();
        Self::decode(&value)
    }

    fn decode(value: &str) -> (Self, [ControlParts; 2]) {
        let mut lines = value.lines();
        let selected = lines
            .next()
            .and_then(|name| Self::ALL.into_iter().find(|set| set.key() == name.trim()))
            .unwrap_or_default();
        let custom = std::array::from_fn(|_| {
            lines
                .next()
                .map_or_else(ControlParts::default, ControlParts::parse)
        });
        (selected, custom)
    }

    fn encode(self, custom: [ControlParts; 2]) -> String {
        format!(
            "{}\n{}\n{}",
            self.key(),
            custom[0].format(),
            custom[1].format()
        )
    }

    pub fn save(self, custom: [ControlParts; 2]) {
        crate::browser::save_workspace_value("workspace-controls", &self.encode(custom));
    }

    pub fn install(self, ctx: &Context, custom: [ControlParts; 2], theme: WorkspaceTheme) {
        let mut options = match self {
            Self::Flat => FLAT,
            Self::Graphite => GRAPHITE,
            Self::Alloy => ALLOY,
            Self::Brushed => BRUSHED,
            Self::Bakelite => BAKELITE,
            Self::Studio => STUDIO,
            Self::Photoreal => PHOTOREAL,
            Self::ConsoleFaders => Skin {
                fader: Fader {
                    rendering: Rendering::ConsoleFader,
                    ..PHOTOREAL.fader
                },
                ..PHOTOREAL
            },
            Self::CustomA | Self::CustomB => {
                let parts = custom[usize::from(self == Self::CustomB)];
                Skin {
                    palette: parts.rotary.skin().palette,
                    rotary: parts.rotary.skin().rotary,
                    fader: parts.fader.skin().fader,
                    switch: parts.switch.skin().switch,
                }
            }
        };
        options.palette = options.palette.with_theme(theme);
        let id = egui::Id::new("control-set");
        let changed = ctx.data_mut(|data| {
            let changed = data
                .get_temp::<Skin>(id)
                .is_none_or(|skin| skin.palette != options.palette);
            data.insert_temp(id, options);
            changed
        });
        if changed {
            let palette = options.palette;
            ctx.style_mut(|style| {
                let visuals = &mut style.visuals;
                visuals.dark_mode = !palette.bright();
                visuals.override_text_color = Some(palette.ink(TEXT));
                visuals.panel_fill = palette.panel;
                visuals.window_fill = palette.panel.lerp_to_gamma(palette.shell, 0.35);
                visuals.extreme_bg_color = palette.recess();
                visuals.faint_bg_color = palette.canvas;
                visuals.code_bg_color = palette.recess();
                visuals.hyperlink_color = palette.ink(BLUE);
                visuals.selection.bg_fill = palette.selected();
                for (widget, tone) in [
                    (&mut visuals.widgets.inactive, 0.26),
                    (&mut visuals.widgets.hovered, 0.55),
                    (&mut visuals.widgets.active, 0.72),
                    (&mut visuals.widgets.open, 0.49),
                ] {
                    let fill = palette.panel.lerp_to_gamma(palette.shell, tone);
                    widget.bg_fill = fill;
                    widget.weak_bg_fill = fill;
                    widget.bg_stroke = Stroke::new(1.0_f32, palette.control_border());
                    widget.fg_stroke.color = palette.ink(TEXT);
                }
                visuals.widgets.noninteractive.bg_stroke =
                    Stroke::new(1.0_f32, palette.control_border());
                visuals.selection.stroke = Stroke::new(1.0_f32, palette.focus_border());
                visuals.widgets.noninteractive.fg_stroke.color = palette.ink(MUTED);
            });
        }
    }
}

pub(super) fn palette(ctx: &Context) -> Palette {
    skin(ctx).palette
}

fn skin(ctx: &Context) -> Skin {
    ctx.data(|data| data.get_temp::<Skin>(egui::Id::new("control-set")))
        .unwrap_or(GRAPHITE)
}

pub(super) fn plate(p: &Painter, rect: Rect, upper: Color32, lower: Color32) {
    if !rect.is_positive() {
        return;
    }
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), upper);
    mesh.colored_vertex(rect.right_top(), upper);
    mesh.colored_vertex(rect.left_bottom(), lower);
    mesh.colored_vertex(rect.right_bottom(), lower);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(2, 1, 3);
    p.add(egui::Shape::mesh(mesh));
}

pub(super) fn rounded_plate(
    p: &Painter,
    rect: Rect,
    radius: egui::epaint::CornerRadiusF32,
    upper: Color32,
    lower: Color32,
) {
    if !rect.is_positive() {
        return;
    }
    let mut outline = Vec::new();
    use egui::epaint::tessellator::{Path, path::rounded_rectangle};
    rounded_rectangle(&mut outline, rect, radius);
    let mut path = Path::default();
    path.add_line_loop(&outline);
    let mut mesh = egui::Mesh::default();
    path.fill(1.0 / p.pixels_per_point(), Color32::WHITE, &mut mesh);
    for vertex in &mut mesh.vertices {
        let height = ((vertex.pos.y - rect.top()) / rect.height()).clamp(0.0, 1.0);
        let coverage = f32::from(vertex.color.a()) / 255.0;
        vertex.color = upper.lerp_to_gamma(lower, height).gamma_multiply(coverage);
    }
    p.add(egui::Shape::mesh(mesh));
}

pub(super) fn well(p: &Painter, rect: Rect, radius: u8) {
    let palette = palette(p.ctx());
    p.rect_filled(rect, radius, palette.recess());
    p.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0_f32, palette.seam()),
        StrokeKind::Inside,
    );
}

pub(super) fn photographic(ctx: &Context) -> bool {
    matches!(
        skin(ctx).rotary.rendering,
        Rendering::Alloy | Rendering::Hardware
    )
}

// Shape-based hardware follows the current display density and zoom.
fn machined_dial(p: &Painter, center: Pos2, scale: f32, angle: f32, active: bool) {
    let mut mesh = egui::Mesh::default();
    let rings = [
        (0.0, 122.0),
        (9.8, 141.0),
        (12.5, 126.0),
        (13.4, 167.0),
        (15.5, 55.0),
    ];
    let segments = 80_u32;
    let gray = |luma: f32| {
        let v = luma.clamp(0.0, 255.0) as u8;
        Color32::from_rgb(v.saturating_sub(2), v, v.saturating_add(3))
    };
    for (ring, (radius, tone)) in rings.into_iter().enumerate() {
        for step in 0..segments {
            let phase = step as f32 * std::f32::consts::TAU / segments as f32;
            let direction = vec2(phase.cos(), phase.sin());
            let key = -direction.dot(vec2(0.48, 0.87));
            let brushed = (2.0 * (phase - 0.52)).cos();
            let grip = (phase * 20.0).cos();
            let lighting = match ring {
                0 => 0.0,
                1 => 39.0 * brushed + 15.0 * key,
                2 => 65.0 * brushed + 24.0 * key,
                3 => 54.0 * key,
                _ => 28.0 * key + 15.0 * grip,
            };
            let edge = if ring == 4 {
                radius + grip * 0.28
            } else {
                radius
            };
            mesh.colored_vertex(
                center + direction * edge * scale,
                gray(tone + lighting + if active { 12.0 } else { 0.0 }),
            );
            if ring > 0 {
                let inner = (ring as u32 - 1) * segments;
                let outer = ring as u32 * segments;
                let next = (step + 1) % segments;
                mesh.add_triangle(inner + step, outer + step, outer + next);
                mesh.add_triangle(inner + step, outer + next, inner + next);
            }
        }
    }
    p.add(egui::Shape::mesh(mesh));
    let direction = vec2(angle.cos(), angle.sin()) * scale;
    let pointer = [center + direction * 5.1, center + direction * 12.1];
    p.line_segment(
        pointer,
        Stroke::new((3.3 * scale).max(2.0), Color32::from_gray(21)),
    );
    p.line_segment(
        pointer,
        Stroke::new((1.4 * scale).max(1.0), Color32::from_gray(224)),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_control_sets_share_workspace_surfaces_for_a_theme() {
        let ctx = Context::default();
        let custom = [ControlParts::default(); 2];
        for theme in WorkspaceTheme::ALL {
            ControlSet::Flat.install(&ctx, custom, theme);
            let expected = palette(&ctx);
            for set in ControlSet::ALL {
                set.install(&ctx, custom, theme);
                let actual = palette(&ctx);
                assert_eq!(
                    (actual.shell, actual.panel, actual.canvas),
                    (expected.shell, expected.panel, expected.canvas)
                );
                assert_eq!(actual.bright(), theme != WorkspaceTheme::Dark);
                assert_eq!(
                    ctx.style().visuals.override_text_color,
                    Some(actual.ink(TEXT))
                );
            }
        }
    }

    #[test]
    fn both_custom_slots_survive_switching_sets() {
        let custom = [
            ControlParts::parse("graphite brushed graphite"),
            ControlParts::parse("brushed graphite brushed"),
        ];
        let (active, restored) = ControlSet::decode(&ControlSet::Brushed.encode(custom));
        assert_eq!(active, ControlSet::Brushed);
        assert_eq!(custom, restored);
        assert_ne!(restored[0], restored[1]);
    }

    #[test]
    fn hardware_replaces_the_saved_photoreal_finish_and_flat_can_be_combined() {
        let (active, custom) = ControlSet::decode("photoreal\nflat photoreal flat");
        assert_eq!(active.label(), "Studio Hardware");
        assert!(custom[0].rotary.skin().palette.flat());
        assert!(custom[0].fader.skin().palette.hardware());
        assert_eq!(ControlSet::decode("").0, ControlSet::Flat);
    }
}

pub(super) fn draw_knob(
    p: &Painter,
    center: Pos2,
    position: f32,
    scale: f32,
    accent: Color32,
    active: bool,
) {
    draw_knob_scale(p, center, position, scale, accent, active, None);
}

pub(super) const VOLUME_UNITY: f32 = 13.0 / 18.0;

pub(super) fn draw_volume_knob(
    p: &Painter,
    center: Pos2,
    position: f32,
    scale: f32,
    accent: Color32,
    active: bool,
) {
    draw_knob_scale(
        p,
        center,
        position,
        scale,
        accent,
        active,
        Some(VOLUME_UNITY),
    );
}

fn draw_knob_scale(
    p: &Painter,
    center: Pos2,
    position: f32,
    scale: f32,
    accent: Color32,
    active: bool,
    unity: Option<f32>,
) {
    use std::f32::consts::{PI, TAU};
    let skin = skin(p.ctx());
    let material = skin.rotary;
    let center = pos2(
        p.round_to_pixel_center(center.x),
        p.round_to_pixel_center(center.y),
    );
    let polar = |angle: f32| vec2(angle.cos(), angle.sin()) * scale;
    let start = PI * 0.75;
    let sweep = PI * 1.5;
    let angle = start + position * sweep;
    if let Some(unity) = unity {
        for (fraction, inner, ink) in [(0.0, 18.5, MUTED), (unity, 17.0, TEXT), (1.0, 18.5, MUTED)]
        {
            let ray = polar(start + fraction * sweep);
            p.line_segment(
                [center + ray * inner, center + ray * 20.5],
                Stroke::new(1.0_f32, ink),
            );
        }
    }
    if material.rendering == Rendering::Flat {
        let arc = |fraction: f32| {
            let points: Vec<_> = (0..=40)
                .map(|i| center + polar(start + sweep * fraction * i as f32 / 40.0) * 15.5)
                .collect();
            points
        };
        p.circle_filled(center, 11.4 * scale, Color32::from_rgb(49, 55, 60));
        p.add(egui::Shape::line(
            arc(1.0),
            Stroke::new((1.6 * scale).max(1.0), Color32::from_rgb(78, 86, 94)),
        ));
        if position > 0.001 {
            p.add(egui::Shape::line(
                arc(position),
                Stroke::new((2.15 * scale).max(1.5), accent),
            ));
        }
        let radial = polar(angle);
        p.line_segment(
            [center + radial * 4.0, center + radial * 10.25],
            Stroke::new((1.65 * scale).max(1.15), if active { TEXT } else { accent }),
        );
        return;
    }
    if material.rendering == Rendering::Hardware {
        for tick in (0..=8).filter(|_| unity.is_none()) {
            let radial = polar(start + sweep * tick as f32 / 8.0);
            let major = tick % 4 == 0;
            p.line_segment(
                [
                    center + radial * if major { 18.25 } else { 19.1 },
                    center + radial * 20.5,
                ],
                Stroke::new(
                    if major { 1.15_f32 } else { 0.8_f32 },
                    if major { MUTED } else { EDGE },
                ),
            );
        }
        hardware::knob(p, center, scale, angle, accent, active);
        return;
    }
    let tick_count = if scale > 0.75 { 10 } else { 4 };
    let vintage = material.pointer.is_some();
    for tick in (0..=tick_count).filter(|_| unity.is_none()) {
        let fraction = tick as f32 / tick_count as f32;
        let radial = polar(start + fraction * sweep);
        let major = tick % (tick_count / 2) == 0;
        let inner = if major { 17.25 } else { 18.5 };
        let color = if (fraction - position).abs() < 0.045 {
            accent
        } else {
            if vintage && major {
                Color32::from_rgb(179, 154, 117)
            } else {
                Color32::from_gray(if major { 147 } else { 86 })
            }
        };
        p.line_segment(
            [center + radial * inner, center + radial * 20.0],
            Stroke::new(0.85_f32, color),
        );
    }

    p.circle_filled(
        center + vec2(0.0, 1.7 * scale),
        16.0 * scale,
        Color32::from_black_alpha(200),
    );
    p.circle(
        center,
        15.5 * scale,
        WELL,
        Stroke::new(0.8_f32, if active { accent } else { material.edge }),
    );
    if skin.palette.alloy {
        p.circle_stroke(
            center + vec2(0.0, 0.7),
            16.1 * scale,
            Stroke::new(
                1.0_f32,
                Color32::from_rgb(139, 154, 161).gamma_multiply(0.6),
            ),
        );
    }
    if material.rendering == Rendering::Alloy {
        machined_dial(p, center, scale, angle, active);
        return;
    }
    const POINTS: u32 = 60;
    let mut metal = egui::Mesh::default();
    metal.colored_vertex(center, material.center);
    for step in 0..POINTS {
        let radial = polar(step as f32 * TAU / POINTS as f32 + angle);
        let flute = (step as f32 * TAU * f32::from(material.lobes) / POINTS as f32).cos();
        let tooth = (1.0 - flute) * 0.5 * material.relief;
        let lit = (-(radial.y + radial.x * 0.36) / scale).clamp(-1.0, 1.0);
        let rim = (f32::from(material.rim) + 45.0 * lit - tooth * 32.0) as u8;
        let [r, g, b] = material
            .face
            .map(|tone| (f32::from(tone) + 28.0 * lit) as u8);
        metal.colored_vertex(center + radial * (14.5 - tooth), Color32::from_gray(rim));
        metal.colored_vertex(center + radial * 11.6, Color32::from_rgb(r, g, b));
    }
    for step in 0..POINTS {
        let a = 1 + step * 2;
        let b = 1 + ((step + 1) % POINTS) * 2;
        metal.add_triangle(a, b, b + 1);
        metal.add_triangle(a, b + 1, a + 1);
        metal.add_triangle(0, a + 1, b + 1);
    }
    p.add(egui::Shape::mesh(metal));
    p.circle_stroke(
        center,
        11.65 * scale,
        Stroke::new(0.65_f32, Color32::from_black_alpha(155)),
    );
    let radial = polar(angle);
    let line = [
        center + radial * if vintage { 2.7 } else { 4.2 },
        center + radial * 11.45,
    ];
    let pointer = material.pointer.unwrap_or(accent);
    if vintage && scale > 0.70 {
        let shine = Color32::from_white_alpha(44);
        p.circle_stroke(
            center - vec2(0.0, scale * 0.3),
            10.5 * scale,
            Stroke::new(0.6_f32, shine),
        );
    }
    p.line_segment(
        line,
        Stroke::new((3.4 * scale).max(1.7), Color32::from_gray(18)),
    );
    p.line_segment(
        line,
        Stroke::new(
            (if vintage { 2.2 * scale } else { 1.75 * scale }).max(1.1),
            pointer,
        ),
    );
}

pub(super) fn draw_fader(
    ui: &Ui,
    start: Pos2,
    end: Pos2,
    position: f32,
    reference: f32,
    ink: Color32,
    response: &Response,
    studio: bool,
) {
    let skin = skin(ui.ctx());
    let material = skin.fader;
    let p = ui.painter();
    let axis = end - start;
    let vertical = axis.y.abs() > axis.x.abs();
    let perpendicular = if vertical {
        vec2(1.0, 0.0)
    } else {
        vec2(0.0, 1.0)
    };
    let along = axis.normalized();
    let at = start + axis * position;
    if studio || material.rendering == Rendering::ConsoleFader {
        let slot = Rect::from_two_pos(start, end).expand2(perpendicular * 2.0 + along.abs());
        p.rect_filled(slot.expand(1.0), 2, skin.palette.control_border());
        p.rect_filled(slot, 1, Color32::from_rgb(16, 18, 19));
        p.line_segment([start, at], Stroke::new(1.0_f32, ink.gamma_multiply(0.78)));
        let size = if studio && vertical {
            let width = response.rect.width().clamp(26.0, 34.0);
            vec2(width, width * 0.66)
        } else if vertical {
            vec2(28.0, 18.0)
        } else {
            let height = (response.rect.height() - 4.0).clamp(16.0, 26.0);
            vec2(height * 0.66, height)
        };
        hardware::fader(p, at, size, vertical);
        if response.has_focus() {
            p.rect_stroke(
                Rect::from_center_size(at, size),
                2,
                Stroke::new(1.0_f32, ink),
                StrokeKind::Inside,
            );
        }
        return;
    }
    if material.rendering == Rendering::Flat {
        let unity = start + axis * reference;
        p.line_segment(
            [start, end],
            Stroke::new(2.5_f32, Color32::from_rgb(22, 25, 29)),
        );
        p.line_segment([start, at], Stroke::new(1.5_f32, ink.gamma_multiply(0.8)));
        p.line_segment(
            [unity - perpendicular * 4.0, unity + perpendicular * 4.0],
            Stroke::new(1.0_f32, Color32::from_gray(116)),
        );
        let size = if vertical {
            vec2(23.0, 8.0)
        } else {
            vec2(8.0, (response.rect.height() - 5.0).clamp(12.0, 19.0))
        };
        let handle = Rect::from_center_size(at, size);
        let face = if response.hovered() || response.dragged() {
            TEXT
        } else {
            Color32::from_rgb(180, 193, 202)
        };
        p.rect_filled(handle, 2, face);
        if response.has_focus() {
            p.rect_stroke(
                handle.expand(1.0),
                2,
                Stroke::new(1.0_f32, ink),
                StrokeKind::Outside,
            );
        }
        return;
    }
    if material.rendering == Rendering::Hardware {
        let slot = Rect::from_two_pos(start, end).expand2(perpendicular * 3.0 + along.abs());
        p.rect_filled(
            slot.translate(vec2(0.0, 0.8)),
            2,
            Color32::from_rgb(69, 69, 62),
        );
        p.rect_filled(slot, 2, Color32::from_rgb(16, 18, 18));
        let unity = start + axis * reference;
        for direction in [-1.0, 1.0] {
            p.line_segment(
                [
                    unity + perpendicular * (3.8 * direction),
                    unity + perpendicular * (6.5 * direction),
                ],
                Stroke::new(1.0_f32, Color32::from_rgb(150, 148, 134)),
            );
        }
        let cap_width = if vertical {
            (response.rect.width() + 3.0).clamp(24.0, 36.0)
        } else {
            (response.rect.height() - 1.0).clamp(17.0, 28.0)
        };
        let size = if vertical {
            vec2(cap_width, cap_width * 0.61)
        } else {
            vec2(cap_width * 0.61, cap_width)
        };
        hardware::fader(p, at, size, vertical);
        if response.has_focus() {
            p.rect_stroke(
                Rect::from_center_size(at, size * 0.86),
                2,
                Stroke::new(1.0_f32, ink),
                StrokeKind::Outside,
            );
        }
        return;
    }
    for tick in 0..=8 {
        let level = tick as f32 / 8.0;
        let mark = start + axis * level;
        p.line_segment(
            [mark + perpendicular * 4.5, mark + perpendicular * 6.0],
            Stroke::new(0.7_f32, EDGE),
        );
    }
    let unity = start + axis * reference;
    p.line_segment(
        [unity - perpendicular * 5.0, unity + perpendicular * 5.0],
        Stroke::new(0.9_f32, MUTED),
    );
    if skin.palette.alloy {
        p.line_segment(
            [start + perpendicular, end + perpendicular],
            Stroke::new(7.0_f32, Color32::from_rgb(91, 108, 118)),
        );
        p.line_segment([start, end], Stroke::new(6.0_f32, skin.palette.seam()));
    }
    p.line_segment([start, end], Stroke::new(4.0_f32, material.rail));
    p.line_segment([start, at], Stroke::new(1.5_f32, ink.gamma_multiply(0.77)));

    let spacious = if vertical {
        response.rect.height() >= 90.0
    } else {
        response.rect.height() >= 24.0
    };
    let size = match (vertical, material.broad || spacious) {
        (true, true) => vec2(23.0, 13.0),
        (true, false) => vec2(19.0, 10.0),
        (false, true) => vec2(12.0, 16.0),
        (false, false) => vec2(9.0, 13.0),
    };
    let size = if material.rendering == Rendering::Alloy {
        if vertical {
            vec2((response.rect.width() - 1.0).clamp(20.0, 32.0), 15.0)
        } else {
            vec2(15.0, (response.rect.height() - 2.0).clamp(16.0, 27.0))
        }
    } else {
        size
    };
    let at = pos2(p.round_to_pixel_center(at.x), p.round_to_pixel_center(at.y));
    let cap = Rect::from_center_size(at, size);
    p.rect_filled(
        cap.translate(vec2(0.0, 1.8)),
        3,
        Color32::from_black_alpha(215),
    );
    if material.rendering == Rendering::Alloy {
        p.rect_filled(cap, 3, Color32::from_gray(29));
        let face = cap.shrink(1.6);
        let extent = if vertical {
            face.height()
        } else {
            face.width()
        };
        let span = if vertical {
            face.width()
        } else {
            face.height()
        };
        let bevel = [
            (0.0, 179),
            (0.20, 110),
            (0.44, 151),
            (0.62, 197),
            (0.83, 132),
            (1.0, 78),
        ];
        let down = if vertical {
            vec2(0.0, 1.0)
        } else {
            vec2(1.0, 0.0)
        };
        let mut mesh = egui::Mesh::default();
        for (row, (fraction, tone)) in bevel.into_iter().enumerate() {
            let point = at + down * (extent * (fraction - 0.5));
            let half = perpendicular * span * 0.5;
            let color = Color32::from_gray(if response.hovered() || response.dragged() {
                tone + 17
            } else {
                tone
            });
            mesh.colored_vertex(point - half, color);
            mesh.colored_vertex(point + half, color);
            if row > 0 {
                let a = (row as u32 - 1) * 2;
                mesh.add_triangle(a, a + 1, a + 2);
                mesh.add_triangle(a + 2, a + 1, a + 3);
            }
        }
        p.add(egui::Shape::mesh(mesh));
        for (offset, tone) in [(-2.0, 80), (0.0, 36), (2.0, 92)] {
            let marker = at + down * offset;
            let half = perpendicular * (span * 0.5 - 2.5);
            p.line_segment(
                [marker - half, marker + half],
                Stroke::new(1.0_f32, Color32::from_gray(tone)),
            );
        }
    } else {
        p.rect_filled(
            cap,
            2,
            material.surface.lerp_to_gamma(
                material.sheen,
                if response.hovered() || response.dragged() {
                    0.68
                } else {
                    0.23
                },
            ),
        );
        p.hline(
            cap.left() + 1.6..=cap.right() - 1.6,
            cap.top() + 1.2,
            Stroke::new(0.8_f32, material.sheen),
        );
        for row in [-2.0, 0.0, 2.0] {
            let tip = at + along * row;
            let width = if vertical { 5.5 } else { 3.2 };
            p.line_segment(
                [tip - perpendicular * width, tip + perpendicular * width],
                Stroke::new(0.7_f32, material.grip),
            );
        }
    }
    if response.has_focus() {
        p.rect_stroke(
            cap.expand(1.0),
            2,
            Stroke::new(0.8_f32, ink),
            StrokeKind::Outside,
        );
    }
}

pub(super) fn centered_label(p: &Painter, rect: Rect, label: &str, size: f32, color: Color32) {
    let color = palette(p.ctx()).ink(color);
    let galley = p.layout_no_wrap(label.to_owned(), FontId::proportional(size), color);
    if galley.mesh_bounds.is_positive() {
        p.galley(
            rect.center() - galley.mesh_bounds.center().to_vec2(),
            galley,
            color,
        );
    }
}

pub(super) fn draw_switch(
    ui: &Ui,
    rect: Rect,
    label: &str,
    enabled: bool,
    ink: Color32,
    response: &Response,
) {
    let skin = skin(ui.ctx());
    let material = skin.switch;
    let p = ui.painter();
    let lit = ui
        .ctx()
        .animate_bool_with_time(response.id.with("lit"), enabled, 0.12);
    let base = if skin.palette.bright() {
        skin.palette.panel.lerp_to_gamma(
            skin.palette.shell,
            if response.hovered() || response.has_focus() {
                0.35
            } else {
                0.72
            },
        )
    } else if response.hovered() || response.has_focus() {
        material.raised
    } else {
        material.face
    };
    if skin.palette.alloy && rect.height() >= 16.0 {
        well(p, rect, 4);
        let cap = rect.shrink(1.5);
        let alloy = base.lerp_to_gamma(ink, lit * 0.46);
        if !response.is_pointer_button_down_on() {
            plate(
                p,
                cap,
                alloy.lerp_to_gamma(Color32::from_gray(205), 0.55),
                alloy.gamma_multiply(0.81),
            );
        } else {
            p.rect_filled(cap, 2, alloy.gamma_multiply(0.75));
        }
        if response.has_focus() {
            p.rect_stroke(rect, 4, Stroke::new(1.0_f32, BLUE), StrokeKind::Inside);
        }
        centered_label(p, cap, label, 12.0, Color32::from_rgb(14, 21, 25));
        return;
    }
    p.rect_filled(
        rect,
        material.radius,
        base.lerp_to_gamma(
            if skin.palette.bright() {
                ink
            } else {
                ink.gamma_multiply(0.32)
            },
            if skin.palette.bright() {
                lit * 0.5
            } else {
                lit
            },
        ),
    );
    p.rect_stroke(
        rect,
        material.radius,
        Stroke::new(
            0.75_f32,
            if response.has_focus() {
                BLUE
            } else {
                EDGE.gamma_multiply(0.7)
            },
        ),
        StrokeKind::Inside,
    );
    let lamp = if material.lamp { 1.6 } else { 1.0 };
    p.rect_filled(
        Rect::from_center_size(rect.center_bottom() - vec2(0.0, 2.0), vec2(8.0, lamp)),
        1,
        WELL.lerp_to_gamma(ink, lit),
    );
    centered_label(
        p,
        rect,
        label,
        11.5,
        if skin.palette.bright() {
            TEXT
        } else {
            TEXT.lerp_to_gamma(ink, lit)
        },
    );
}
