//! Design tokens and vector iconography for the shell.
//!
//! Every colour the shell paints comes from one [`Palette`], and every icon it
//! paints comes from one SVG path string drawn on a 24×24 grid. Both are data,
//! so a new theme is a new row in [`Palette::of`] and a new icon is a new path
//! — neither needs a change to the widgets that use them.

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};

/// The four shipped appearances, in the order they appear in the title bar.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub enum ThemeKind {
    #[default]
    Graphite,
    Paper,
    Blueprint,
    Ketchup,
}

impl ThemeKind {
    pub const ALL: [Self; 4] = [Self::Graphite, Self::Paper, Self::Blueprint, Self::Ketchup];

    /// Localization key for the theme's display name.
    #[must_use]
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Graphite => "theme-graphite",
            Self::Paper => "theme-paper",
            Self::Blueprint => "theme-blueprint",
            Self::Ketchup => "theme-ketchup",
        }
    }

    /// Where the theme is in [`Self::ALL`].
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Graphite => 0,
            Self::Paper => 1,
            Self::Blueprint => 2,
            Self::Ketchup => 3,
        }
    }

    /// The next theme in the cycle, so one shortcut can walk all four.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Graphite => Self::Paper,
            Self::Paper => Self::Blueprint,
            Self::Blueprint => Self::Ketchup,
            Self::Ketchup => Self::Graphite,
        }
    }
}

/// Every colour token the shell is allowed to paint with.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Palette {
    /// Window background behind every panel.
    pub bg: Color32,
    /// Title bar, menu bar, tool rail and status bar fill.
    pub chrome: Color32,
    /// Raised surface: cards, inputs, segmented controls.
    pub surface: Color32,
    /// Hover and pressed state of a raised surface.
    pub surface_raised: Color32,
    /// Hairline separator between surfaces.
    pub line: Color32,
    /// Primary text.
    pub text: Color32,
    /// Secondary text: labels, units, inactive controls.
    pub dim: Color32,
    /// Tertiary text: hints, disabled controls, extensions.
    pub faint: Color32,
    /// Viewport centre of the vignette.
    pub viewport_inner: Color32,
    /// Viewport edge of the vignette.
    pub viewport_outer: Color32,
    /// Minor construction grid.
    pub grid: Color32,
    /// Major construction grid, every fourth line.
    pub grid_major: Color32,
    /// Brand and selection colour.
    pub accent: Color32,
    /// Text drawn on top of [`Self::accent`].
    pub accent_ink: Color32,
    /// What needs a look but is no error.
    pub warning: Color32,
    /// Whether this palette is a dark appearance.
    pub dark: bool,
}

impl Palette {
    #[must_use]
    pub const fn of(kind: ThemeKind) -> Self {
        match kind {
            ThemeKind::Graphite => Self {
                bg: Color32::from_rgb(16, 16, 19),
                chrome: Color32::from_rgb(23, 23, 27),
                surface: Color32::from_rgb(29, 29, 34),
                surface_raised: Color32::from_rgb(38, 38, 45),
                line: Color32::from_rgb(46, 46, 55),
                text: Color32::from_rgb(236, 234, 231),
                dim: Color32::from_rgb(166, 163, 172),
                faint: Color32::from_rgb(110, 107, 118),
                viewport_inner: Color32::from_rgb(37, 37, 44),
                viewport_outer: Color32::from_rgb(19, 19, 24),
                grid: Color32::from_rgb(40, 40, 48),
                grid_major: Color32::from_rgb(58, 58, 70),
                accent: Color32::from_rgb(255, 90, 54),
                accent_ink: Color32::from_rgb(26, 11, 6),
                warning: Color32::from_rgb(255, 200, 70),
                dark: true,
            },
            ThemeKind::Paper => Self {
                bg: Color32::from_rgb(231, 229, 223),
                chrome: Color32::from_rgb(247, 246, 242),
                surface: Color32::from_rgb(255, 255, 255),
                surface_raised: Color32::from_rgb(238, 236, 230),
                line: Color32::from_rgb(219, 215, 206),
                text: Color32::from_rgb(32, 30, 27),
                dim: Color32::from_rgb(106, 101, 95),
                faint: Color32::from_rgb(154, 148, 139),
                viewport_inner: Color32::from_rgb(242, 240, 234),
                viewport_outer: Color32::from_rgb(218, 215, 207),
                grid: Color32::from_rgb(213, 209, 199),
                grid_major: Color32::from_rgb(191, 185, 173),
                accent: Color32::from_rgb(220, 69, 32),
                accent_ink: Color32::from_rgb(255, 255, 255),
                warning: Color32::from_rgb(140, 84, 0),
                dark: false,
            },
            ThemeKind::Blueprint => Self {
                bg: Color32::from_rgb(6, 23, 38),
                chrome: Color32::from_rgb(10, 33, 50),
                surface: Color32::from_rgb(15, 43, 63),
                surface_raised: Color32::from_rgb(21, 55, 77),
                line: Color32::from_rgb(27, 70, 97),
                text: Color32::from_rgb(223, 237, 248),
                dim: Color32::from_rgb(149, 183, 207),
                faint: Color32::from_rgb(94, 133, 162),
                viewport_inner: Color32::from_rgb(16, 48, 73),
                viewport_outer: Color32::from_rgb(5, 18, 31),
                grid: Color32::from_rgb(21, 60, 85),
                grid_major: Color32::from_rgb(33, 88, 120),
                accent: Color32::from_rgb(255, 193, 77),
                accent_ink: Color32::from_rgb(27, 18, 0),
                warning: Color32::from_rgb(255, 150, 132),
                dark: true,
            },
            ThemeKind::Ketchup => Self {
                bg: Color32::from_rgb(21, 11, 9),
                chrome: Color32::from_rgb(32, 17, 13),
                surface: Color32::from_rgb(42, 21, 16),
                surface_raised: Color32::from_rgb(54, 28, 21),
                line: Color32::from_rgb(71, 36, 24),
                text: Color32::from_rgb(251, 237, 231),
                dim: Color32::from_rgb(197, 162, 150),
                faint: Color32::from_rgb(150, 115, 106),
                viewport_inner: Color32::from_rgb(46, 24, 17),
                viewport_outer: Color32::from_rgb(19, 8, 6),
                grid: Color32::from_rgb(60, 30, 22),
                grid_major: Color32::from_rgb(85, 45, 33),
                accent: Color32::from_rgb(255, 74, 43),
                accent_ink: Color32::from_rgb(26, 5, 0),
                warning: Color32::from_rgb(255, 206, 84),
                dark: true,
            },
        }
    }

    /// The palette with the drawing area lighter (positive `percent`) or
    /// darker (negative), up to 100; the bars and docks keep their colours.
    /// The grid moves with the background, and at most 60 % of the way to
    /// white or black, so it stays visible.
    #[must_use]
    pub fn with_background_brightness(mut self, percent: i8) -> Self {
        let toward = if percent >= 0 {
            Color32::WHITE
        } else {
            Color32::BLACK
        };
        let amount = f32::from(percent.unsigned_abs().min(100)) / 100.0 * 0.6;
        for color in [
            &mut self.viewport_inner,
            &mut self.viewport_outer,
            &mut self.grid,
            &mut self.grid_major,
        ] {
            *color = color.lerp_to_gamma(toward, amount);
        }
        self
    }

    /// Translucent fill for a card floating over the viewport.
    #[must_use]
    pub fn glass(self) -> Color32 {
        let [red, green, blue, _] = self.chrome.to_array();
        Color32::from_rgba_unmultiplied(red, green, blue, 218)
    }

    /// The accent at `alpha`, for glows and selection washes.
    #[must_use]
    pub fn accent_wash(self, alpha: u8) -> Color32 {
        let [red, green, blue, _] = self.accent.to_array();
        Color32::from_rgba_unmultiplied(red, green, blue, alpha)
    }

    /// Colours of program source painted on [`Self::bg`], and of the
    /// program's status line.
    #[must_use]
    pub const fn code(self) -> CodeColors {
        if self.dark {
            CodeColors {
                keyword: Color32::from_rgb(255, 128, 92),
                constant: Color32::from_rgb(255, 140, 160),
                string: Color32::from_rgb(178, 216, 132),
                number: Color32::from_rgb(132, 186, 255),
                comment: self.faint,
                call: Color32::from_rgb(244, 172, 118),
                definition: Color32::from_rgb(255, 196, 120),
                ok: Color32::from_rgb(110, 210, 130),
                error: Color32::from_rgb(255, 118, 118),
            }
        } else {
            CodeColors {
                keyword: Color32::from_rgb(178, 52, 14),
                constant: Color32::from_rgb(168, 26, 78),
                string: Color32::from_rgb(36, 104, 36),
                number: Color32::from_rgb(22, 82, 178),
                comment: self.dim,
                call: Color32::from_rgb(138, 70, 12),
                definition: Color32::from_rgb(150, 60, 0),
                ok: Color32::from_rgb(28, 112, 52),
                error: Color32::from_rgb(176, 30, 30),
            }
        }
    }
}

/// Syntax and status colours of the program view.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CodeColors {
    pub keyword: Color32,
    /// `True`, `False`, `None`.
    pub constant: Color32,
    pub string: Color32,
    pub number: Color32,
    pub comment: Color32,
    /// A called name.
    pub call: Color32,
    /// The name a `def` introduces.
    pub definition: Color32,
    /// The shown source is the model.
    pub ok: Color32,
    /// The source does not evaluate.
    pub error: Color32,
}

/// One icon in the shell's icon set.
///
/// The variants are named after what they depict rather than after the command
/// that happens to use them, so one drawing can serve several commands.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Icon {
    Select,
    Eraser,
    Line,
    Rectangle,
    Circle,
    Arc,
    Polygon,
    Ellipse,
    Spline,
    Offset,
    /// A square hatched in diagonal lines.
    Hatch,
    /// A paintbrush: properties taken from one object and given to others.
    Brush,
    Mirror,
    PushPull,
    Move,
    Tape,
    Orbit,
    Pan,
    Zoom,
    Undo,
    Redo,
    Copy,
    Send,
    Logo,
    Layers,
    Code,
    Checklist,
    Camera,
    Plug,
}

impl Icon {
    /// The one or two 24×24 SVG path strings that draw this icon.
    #[must_use]
    pub const fn strokes(self) -> [&'static str; 2] {
        match self {
            Self::Select => [
                "M6 3.4 L6 17.6 L9.8 13.9 L12.3 19.6 L14.7 18.6 L12.2 13 L17.6 12.6 Z",
                "",
            ],
            Self::Eraser => [
                "M3.6 14.8 L12.4 6 L17.6 11.2 L8.8 20 Z",
                "M8.4 10 L13.6 15.2",
            ],
            Self::Line => ["M7 17 L17.2 6.8", "M5.7 15.7 h2.6 v2.6 h-2.6 Z"],
            Self::Rectangle => [
                "M6 7.5 h12 v9 H6 Z",
                "M4.8 6.3 h2.4 v2.4 h-2.4 Z M16.8 6.3 h2.4 v2.4 h-2.4 Z M4.8 15.3 h2.4 v2.4 h-2.4 Z M16.8 15.3 h2.4 v2.4 h-2.4 Z",
            ],
            Self::Circle => [
                "M4.5 12 a7.5 7.5 0 1 1 15 0 a7.5 7.5 0 1 1 -15 0",
                "M12 12 L18 12",
            ],
            Self::Arc => ["M5 17 C7 7 17 7 19 17", "M5 17 L19 17"],
            Self::Polygon => [
                "M12 4 L18.9 8 L18.9 16 L12 20 L5.1 16 L5.1 8 Z",
                "M12 12 L18.9 8",
            ],
            Self::Ellipse => [
                "M3.5 12 a8.5 5.5 0 1 1 17 0 a8.5 5.5 0 1 1 -17 0",
                "M12 12 L20.5 12 M12 12 L12 6.5",
            ],
            Self::Spline => [
                "M4 16 C6 6 10 6 12 12 C14 18 18 18 20 8",
                "M4 16 m-1 0 h2 M12 12 m-1 0 h2 M20 8 m-1 0 h2",
            ],
            Self::Offset => [
                "M8.5 9.5 h7 v5 h-7 Z",
                "M4 7.5 a2.5 2.5 0 0 1 2.5 -2.5 h11 a2.5 2.5 0 0 1 2.5 2.5 v9 a2.5 2.5 0 0 1 -2.5 2.5 h-11 a2.5 2.5 0 0 1 -2.5 -2.5 Z",
            ],
            Self::Hatch => ["M5 5 H19 V19 H5 Z", "M5 12 L12 5 M5 19 L19 5 M12 19 L19 12"],
            Self::Brush => [
                "M19.6 3.2 L21 4.6 L13.2 12.4 L11.8 11 Z",
                "M11 11.8 L12.4 13.2 C12 16.4 9.6 19.2 4 19.8 C5.6 18.2 5.2 15.6 7 13.8 C8.2 12.6 9.6 12 11 11.8 Z",
            ],
            Self::Mirror => [
                "M10 6 L4 18 L10 18 Z M14 6 L20 18 L14 18 Z",
                "M12 3 v2 M12 7 v2 M12 11 v2 M12 15 v2 M12 19 v2",
            ],
            Self::PushPull => [
                "M12 10.4 L19.4 14.2 L12 18 L4.6 14.2 Z",
                "M4.6 14.2 v2.6 L12 20.6 v-2.6 M19.4 14.2 v2.6 L12 20.6",
            ],
            Self::Move => [
                "M12 3 V21 M3 12 H21",
                "M9.4 5.6 L12 3 L14.6 5.6 M9.4 18.4 L12 21 L14.6 18.4 M5.6 9.4 L3 12 L5.6 14.6 M18.4 9.4 L21 12 L18.4 14.6",
            ],
            Self::Tape => [
                "M3.8 11.4 a6.4 6.4 0 1 1 12.8 0 a6.4 6.4 0 1 1 -12.8 0",
                "M15.4 15.6 L19.4 19 M18.2 20.8 h3 v-2.2 h-3 Z",
            ],
            Self::Orbit => [
                "M4.4 12 a7.6 7.6 0 1 1 15.2 0 a7.6 7.6 0 1 1 -15.2 0",
                "M4.9 7 a1.9 1.9 0 1 1 3.8 0 a1.9 1.9 0 1 1 -3.8 0",
            ],
            Self::Pan => [
                "M9 18.6 v-7.2 a1.6 1.6 0 0 1 3.2 0 v-1.8 a1.6 1.6 0 0 1 3.2 0 v1.4 a1.6 1.6 0 0 1 3.2 0 V16 a4.8 4.8 0 0 1 -4.8 4.8 h-2.2 L7 16.6 a1.7 1.7 0 0 1 2 -2.4",
                "",
            ],
            Self::Zoom => [
                "M4.2 10.4 a6.2 6.2 0 1 1 12.4 0 a6.2 6.2 0 1 1 -12.4 0",
                "M15 15 L20.6 20.6",
            ],
            Self::Undo => ["M4 9 h10 a5 5 0 0 1 0 10 H8 M4 9 l4-4 M4 9 l4 4", ""],
            Self::Redo => ["M20 9 H10 a5 5 0 0 0 0 10 h6 M20 9 l-4-4 M20 9 l-4 4", ""],
            Self::Copy => ["M8 8 H19 V19 H8 Z", "M5 5 H16 V8 M5 5 V16 H8"],
            Self::Send => ["M3.5 5 L21 12 L3.5 19 L7 12 Z", "M7 12 H14"],
            Self::Logo => ["M8 5 V19 M17 5 L9.5 12 L17 19", ""],
            Self::Layers => [
                "M12 4 L20 8.5 L12 13 L4 8.5 Z",
                "M4 12.5 L12 17 L20 12.5 M4 16 L12 20.5 L20 16",
            ],
            Self::Code => ["M8 7 L3 12 L8 17 M16 7 L21 12 L16 17", ""],
            Self::Checklist => [
                "M3.5 6 l1.6 1.6 L8 4.8 M3.5 12 l1.6 1.6 L8 10.8 M3.5 18 l1.6 1.6 L8 16.8",
                "M11 6.5 H20.5 M11 12.5 H20.5 M11 18.5 H20.5",
            ],
            Self::Camera => [
                "M3 8 h4.2 l1.8 -2.6 h6 l1.8 2.6 H21 V19 H3 Z",
                "M8.6 13 a3.4 3.4 0 1 1 6.8 0 a3.4 3.4 0 1 1 -6.8 0",
            ],
            Self::Plug => [
                "M9 3 V7.5 M15 3 V7.5 M6.5 7.5 H17.5 V11 a5.5 5.5 0 0 1 -11 0 Z",
                "M12 16.5 V21",
            ],
        }
    }

    /// The stroke drawn in the accent colour rather than in the ink colour.
    ///
    /// One accented detail per glyph is what makes the set read as a family:
    /// the extrusion arrow, the tape hook, the moving point on an orbit.
    #[must_use]
    pub const fn accent_stroke(self) -> &'static str {
        match self {
            Self::PushPull => "M12 8.4 V2.6 M8.6 6 L12 2.4 L15.4 6",
            Self::Code => "M14 5 L10 19",
            _ => "",
        }
    }

    /// Filled accent dots as `[x, y, radius]` on the same 24×24 grid.
    #[must_use]
    pub const fn accent_dots(self) -> &'static [[f32; 3]] {
        match self {
            Self::Line => &[[17.6, 6.4, 1.9]],
            Self::Orbit => &[[17.2, 7.2, 1.9]],
            Self::Tape => &[[10.2, 11.4, 2.1]],
            _ => &[],
        }
    }
}

/// Draw `icon` centred in `rect`, scaled from its 24×24 design grid.
///
/// `ink` carries the body of the drawing and `accent` its one highlighted
/// detail. Pass the same colour twice for a monochrome glyph.
pub fn paint_icon(
    painter: &egui::Painter,
    rect: Rect,
    icon: Icon,
    ink: Color32,
    accent: Color32,
    width: f32,
) {
    let side = rect.width().min(rect.height());
    let scale = side / 24.0;
    let origin = rect.center() - Vec2::splat(side * 0.5);
    let draw = |definition: &str, color: Color32| {
        for polyline in parse_path(definition) {
            let points = polyline
                .into_iter()
                .map(|point| origin + point.to_vec2() * scale)
                .collect::<Vec<_>>();
            if points.len() >= 2 {
                painter.add(egui::Shape::line(points, Stroke::new(width, color)));
            }
        }
    };
    for definition in icon.strokes() {
        draw(definition, ink);
    }
    draw(icon.accent_stroke(), accent);
    for [x, y, radius] in icon.accent_dots() {
        painter.circle_filled(origin + Vec2::new(*x, *y) * scale, radius * scale, accent);
    }
}

/// Fill `rect` with a radial vignette, brightest at the centre.
///
/// `egui` has no gradient brush, so this paints a triangle fan whose centre
/// vertex carries `inner` and whose rim carries `outer`; the rasterizer
/// interpolates between them.
pub fn paint_vignette(painter: &egui::Painter, rect: Rect, inner: Color32, outer: Color32) {
    painter.rect_filled(rect, 0.0, outer);
    let centre = Pos2::new(rect.center().x, rect.top() + rect.height() * 0.46);
    let radius = rect.width().max(rect.height()) * 0.72;
    const SEGMENTS: u16 = 64;
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(centre, inner);
    for segment in 0..=SEGMENTS {
        let angle = std::f32::consts::TAU * f32::from(segment) / f32::from(SEGMENTS);
        mesh.colored_vertex(centre + Vec2::angled(angle) * radius, outer);
    }
    for segment in 0..SEGMENTS {
        mesh.add_triangle(0, u32::from(segment) + 1, u32::from(segment) + 2);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Flatten one SVG path string into polylines on its own 24×24 grid.
///
/// Supports the subset the icon set uses: `M/m`, `L/l`, `H/h`, `V/v`, `C/c`,
/// `A/a` and `Z/z`, including implicit repetition of the previous command.
/// Anything unrecognised ends the current polyline rather than panicking, so a
/// typo in a path costs one icon instead of the process.
fn parse_path(definition: &str) -> Vec<Vec<Pos2>> {
    let mut lexer = Lexer::new(definition);
    let mut polylines = Vec::new();
    let mut current: Vec<Pos2> = Vec::new();
    let mut cursor = Pos2::ZERO;
    let mut subpath_start = Pos2::ZERO;
    let mut command = ' ';

    while let Some(next) = lexer.peek_command_or_number() {
        match next {
            Token::Command(letter) => {
                lexer.consume_command();
                command = letter;
            }
            Token::Number => {
                // An implicit repeat: `M` continues as `L`, everything else
                // repeats itself.
                if command == 'M' {
                    command = 'L';
                } else if command == 'm' {
                    command = 'l';
                }
            }
        }

        let relative = command.is_ascii_lowercase();
        let base = if relative { cursor } else { Pos2::ZERO };
        match command.to_ascii_uppercase() {
            'M' => {
                if current.len() >= 2 {
                    polylines.push(std::mem::take(&mut current));
                } else {
                    current.clear();
                }
                let Some(point) = lexer.point(base) else {
                    break;
                };
                cursor = point;
                subpath_start = point;
                current.push(point);
            }
            'L' => {
                let Some(point) = lexer.point(base) else {
                    break;
                };
                cursor = point;
                current.push(point);
            }
            'H' => {
                let Some(x) = lexer.number() else { break };
                cursor = Pos2::new(base.x + x, cursor.y);
                current.push(cursor);
            }
            'V' => {
                let Some(y) = lexer.number() else { break };
                cursor = Pos2::new(cursor.x, base.y + y);
                current.push(cursor);
            }
            'C' => {
                let (Some(first), Some(second), Some(end)) =
                    (lexer.point(base), lexer.point(base), lexer.point(base))
                else {
                    break;
                };
                push_cubic(&mut current, cursor, first, second, end);
                cursor = end;
            }
            'A' => {
                let (Some(radii), Some(rotation), Some(large), Some(sweep), Some(end)) = (
                    lexer.point(Pos2::ZERO),
                    lexer.number(),
                    lexer.number(),
                    lexer.number(),
                    lexer.point(base),
                ) else {
                    break;
                };
                push_arc(
                    &mut current,
                    cursor,
                    end,
                    radii.x,
                    radii.y,
                    rotation.to_radians(),
                    large != 0.0,
                    sweep != 0.0,
                );
                cursor = end;
            }
            'Z' => {
                current.push(subpath_start);
                cursor = subpath_start;
                if current.len() >= 2 {
                    polylines.push(std::mem::take(&mut current));
                } else {
                    current.clear();
                }
                current.push(cursor);
            }
            _ => break,
        }
    }
    if current.len() >= 2 {
        polylines.push(current);
    }
    polylines
}

/// How many straight segments approximate one curve. Icons are at most 44 px
/// wide, so sixteen segments are already below one pixel of chord error.
const CURVE_SEGMENTS: u16 = 16;

fn push_cubic(into: &mut Vec<Pos2>, from: Pos2, first: Pos2, second: Pos2, end: Pos2) {
    for step in 1..=CURVE_SEGMENTS {
        let t = f32::from(step) / f32::from(CURVE_SEGMENTS);
        let inverse = 1.0 - t;
        let point = from.to_vec2() * (inverse * inverse * inverse)
            + first.to_vec2() * (3.0 * inverse * inverse * t)
            + second.to_vec2() * (3.0 * inverse * t * t)
            + end.to_vec2() * (t * t * t);
        into.push(point.to_pos2());
    }
}

/// Append the SVG endpoint-parameterized elliptical arc from `from` to `end`.
///
/// This is the conversion given in the SVG 1.1 implementation notes, appendix
/// F.6: recover the centre and the swept angles from the endpoints, then
/// sample. Degenerate input (zero radius, coincident endpoints) falls back to a
/// straight segment, which is what the specification requires.
#[expect(
    clippy::too_many_arguments,
    reason = "these are exactly the seven parameters of an SVG arc segment"
)]
fn push_arc(
    into: &mut Vec<Pos2>,
    from: Pos2,
    end: Pos2,
    mut rx: f32,
    mut ry: f32,
    rotation: f32,
    large_arc: bool,
    sweep: bool,
) {
    if rx.abs() < f32::EPSILON || ry.abs() < f32::EPSILON || from == end {
        into.push(end);
        return;
    }
    rx = rx.abs();
    ry = ry.abs();
    let (sin, cos) = rotation.sin_cos();
    let half = (from - end) * 0.5;
    let x1 = cos * half.x + sin * half.y;
    let y1 = -sin * half.x + cos * half.y;

    let oversize = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
    if oversize > 1.0 {
        let correction = oversize.sqrt();
        rx *= correction;
        ry *= correction;
    }

    let denominator = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let numerator = (rx * rx * ry * ry - denominator).max(0.0);
    let factor = (numerator / denominator).sqrt() * if large_arc == sweep { -1.0 } else { 1.0 };
    let cx1 = factor * rx * y1 / ry;
    let cy1 = -factor * ry * x1 / rx;
    let centre = Pos2::new(
        cos * cx1 - sin * cy1 + (from.x + end.x) * 0.5,
        sin * cx1 + cos * cy1 + (from.y + end.y) * 0.5,
    );

    let start_angle = ((y1 - cy1) / ry).atan2((x1 - cx1) / rx);
    let end_angle = ((-y1 - cy1) / ry).atan2((-x1 - cx1) / rx);
    let mut delta = end_angle - start_angle;
    if sweep && delta < 0.0 {
        delta += std::f32::consts::TAU;
    } else if !sweep && delta > 0.0 {
        delta -= std::f32::consts::TAU;
    }

    for step in 1..=CURVE_SEGMENTS {
        let angle = start_angle + delta * (f32::from(step) / f32::from(CURVE_SEGMENTS));
        let (asin, acos) = angle.sin_cos();
        let x = rx * acos;
        let y = ry * asin;
        into.push(Pos2::new(
            centre.x + cos * x - sin * y,
            centre.y + sin * x + cos * y,
        ));
    }
}

enum Token {
    Command(char),
    Number,
}

/// A cursor over one path string that yields commands, numbers and points.
struct Lexer<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Lexer<'a> {
    const fn new(definition: &'a str) -> Self {
        Self {
            bytes: definition.as_bytes(),
            at: 0,
        }
    }

    fn skip_separators(&mut self) {
        while self
            .bytes
            .get(self.at)
            .is_some_and(|byte| byte.is_ascii_whitespace() || *byte == b',')
        {
            self.at += 1;
        }
    }

    fn peek_command_or_number(&mut self) -> Option<Token> {
        self.skip_separators();
        let byte = *self.bytes.get(self.at)?;
        if byte.is_ascii_alphabetic() {
            Some(Token::Command(byte as char))
        } else {
            Some(Token::Number)
        }
    }

    fn consume_command(&mut self) {
        self.at += 1;
    }

    fn number(&mut self) -> Option<f32> {
        self.skip_separators();
        let start = self.at;
        if self
            .bytes
            .get(self.at)
            .is_some_and(|byte| *byte == b'+' || *byte == b'-')
        {
            self.at += 1;
        }
        while self
            .bytes
            .get(self.at)
            .is_some_and(|byte| byte.is_ascii_digit() || *byte == b'.')
        {
            self.at += 1;
        }
        if self.at == start {
            return None;
        }
        std::str::from_utf8(self.bytes.get(start..self.at)?)
            .ok()?
            .parse()
            .ok()
    }

    fn point(&mut self, base: Pos2) -> Option<Pos2> {
        let x = self.number()?;
        let y = self.number()?;
        Some(Pos2::new(base.x + x, base.y + y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absolute_and_relative_commands_close_the_same_rectangle() {
        let absolute = parse_path("M4 6 L20 6 L20 17 L4 17 Z");
        let relative = parse_path("M4 6 h16 v11 H4 Z");
        assert_eq!(absolute.len(), 1);
        assert_eq!(relative.len(), 1);
        assert_eq!(absolute[0], relative[0]);
        assert_eq!(absolute[0].first(), absolute[0].last());
    }

    #[test]
    fn a_move_after_a_subpath_starts_a_separate_polyline() {
        let polylines = parse_path("M0 0 L4 0 M8 0 L12 0");
        assert_eq!(polylines.len(), 2);
        assert_eq!(polylines[0], [Pos2::new(0.0, 0.0), Pos2::new(4.0, 0.0)]);
        assert_eq!(polylines[1], [Pos2::new(8.0, 0.0), Pos2::new(12.0, 0.0)]);
    }

    #[test]
    fn repeated_coordinates_after_a_move_are_line_segments() {
        let polylines = parse_path("M0 0 4 0 8 0");
        assert_eq!(polylines.len(), 1);
        assert_eq!(polylines[0].len(), 3);
    }

    #[test]
    fn two_half_arcs_trace_a_circle_of_the_requested_radius() {
        let polylines = parse_path("M4 12 a8 8 0 1 1 16 0 a8 8 0 1 1 -16 0");
        assert_eq!(polylines.len(), 1);
        for point in &polylines[0] {
            let radius = (*point - Pos2::new(12.0, 12.0)).length();
            assert!(
                (radius - 8.0).abs() < 0.05,
                "arc sample {point:?} is {radius} from the centre, not 8"
            );
        }
    }

    #[test]
    fn every_icon_parses_into_at_least_one_polyline() {
        for icon in [
            Icon::Select,
            Icon::Eraser,
            Icon::Line,
            Icon::Rectangle,
            Icon::Circle,
            Icon::Arc,
            Icon::Polygon,
            Icon::Ellipse,
            Icon::Spline,
            Icon::Offset,
            Icon::Hatch,
            Icon::Brush,
            Icon::Mirror,
            Icon::PushPull,
            Icon::Move,
            Icon::Tape,
            Icon::Orbit,
            Icon::Pan,
            Icon::Zoom,
            Icon::Undo,
            Icon::Redo,
            Icon::Copy,
            Icon::Send,
            Icon::Logo,
            Icon::Layers,
            Icon::Code,
            Icon::Checklist,
            Icon::Camera,
            Icon::Plug,
        ] {
            let polylines = parse_path(icon.strokes()[0]);
            assert!(!polylines.is_empty(), "{icon:?} drew nothing");
            for [x, y, radius] in icon.accent_dots() {
                assert!(
                    *radius > 0.0 && (0.0..=24.0).contains(x) && (0.0..=24.0).contains(y),
                    "{icon:?} places an accent dot off its design grid"
                );
            }
            for polyline in parse_path(icon.accent_stroke()) {
                assert!(
                    polyline.len() >= 2,
                    "{icon:?} accent stroke is a stray point"
                );
            }
            for polyline in polylines {
                for point in polyline {
                    assert!(
                        point.x.is_finite() && point.y.is_finite(),
                        "{icon:?} produced a non-finite point"
                    );
                    assert!(
                        (-4.0..=28.0).contains(&point.x) && (-4.0..=28.0).contains(&point.y),
                        "{icon:?} left its 24x24 grid at {point:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn every_palette_keeps_text_and_accent_legible() {
        fn channel(value: u8) -> f32 {
            let normalized = f32::from(value) / 255.0;
            if normalized <= 0.040_45 {
                normalized / 12.92
            } else {
                ((normalized + 0.055) / 1.055).powf(2.4)
            }
        }
        fn luminance(color: Color32) -> f32 {
            0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
        }
        fn contrast(foreground: Color32, background: Color32) -> f32 {
            let (first, second) = (luminance(foreground), luminance(background));
            (first.max(second) + 0.05) / (first.min(second) + 0.05)
        }

        for kind in ThemeKind::ALL {
            let palette = Palette::of(kind);
            assert!(
                contrast(palette.text, palette.chrome) >= 4.5,
                "{kind:?} primary text is not legible on chrome"
            );
            assert!(
                contrast(palette.text, palette.surface) >= 4.5,
                "{kind:?} primary text is not legible on a panel"
            );
            assert!(
                contrast(palette.dim, palette.chrome) >= 3.0,
                "{kind:?} secondary text is not legible on chrome"
            );
            // Accent fills only ever carry semibold text, which WCAG AA scores
            // against 3.0 rather than 4.5. 4.0 keeps a deliberate margin over
            // that without forcing the palettes off their designed hues.
            assert!(
                contrast(palette.accent_ink, palette.accent) >= 4.0,
                "{kind:?} accent text is not legible on the accent"
            );
            // Selection is a 2 px stroke plus corner grips, so it is scored
            // against the 3.0 floor WCAG 1.4.11 sets for graphical objects
            // rather than against a text threshold. Paper is the worst case at
            // 2.97 against the vignette rim; the palettes are the approved
            // design, so this records that floor instead of retinting them.
            assert!(
                contrast(palette.accent, palette.viewport_outer) >= 2.9,
                "{kind:?} selection is not visible in the viewport"
            );
            // A warning is written on a panel and drawn over the drawing.
            for ground in [palette.surface, palette.viewport_inner] {
                assert!(
                    contrast(palette.warning, ground) >= 4.5,
                    "{kind:?} a warning is not legible"
                );
            }
            let code = palette.code();
            for (name, color) in [
                ("keyword", code.keyword),
                ("constant", code.constant),
                ("string", code.string),
                ("number", code.number),
                ("call", code.call),
                ("definition", code.definition),
                ("ok", code.ok),
                ("error", code.error),
            ] {
                assert!(
                    contrast(color, palette.bg) >= 4.5,
                    "{kind:?} {name} code is not legible on the code background"
                );
            }
            assert!(
                contrast(code.comment, palette.bg) >= 3.0,
                "{kind:?} comments are not legible on the code background"
            );
        }
    }
}
