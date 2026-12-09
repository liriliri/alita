//! The palettes the app can be drawn with.
//!
//! L1. This crate holds colours and shapes and nothing else. It depends on
//! no other crate and holds no logic, so both the window and the renderer
//! can read the same palette without either of them knowing about the
//! other.
//!
//! A colour here is written the way a designer writes it: as a hex value in
//! sRGB. The renderer takes the same colour divided by 255, because the
//! target it writes into is treated as gamma encoded.

/// A colour, in sRGB, written as a hex value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb {
    /// The red channel.
    pub r: u8,
    /// The green channel.
    pub g: u8,
    /// The blue channel.
    pub b: u8,
}

impl Rgb {
    /// A colour from a hex value, such as 0x16171c.
    pub const fn hex(value: u32) -> Self {
        Self {
            r: ((value >> 16) & 0xff) as u8,
            g: ((value >> 8) & 0xff) as u8,
            b: (value & 0xff) as u8,
        }
    }

    /// The colour as three numbers from zero to one.
    pub fn normalized(self) -> [f32; 3] {
        [
            self.r as f32 / 255.0,
            self.g as f32 / 255.0,
            self.b as f32 / 255.0,
        ]
    }

    /// How bright the colour is, from zero to one.
    ///
    /// The channels are weighted the way the eye weights them, so a green
    /// counts for more than a blue.
    pub fn luminance(self) -> f32 {
        let channel = |v: u8| {
            let v = v as f32 / 255.0;
            if v <= 0.039_28 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(self.r) + 0.7152 * channel(self.g) + 0.0722 * channel(self.b)
    }

    /// A colour between this one and another, by t.
    pub fn mix(self, other: Rgb, t: f32) -> Rgb {
        let t = t.clamp(0.0, 1.0);
        let blend = |a: u8, b: u8| {
            (a as f32 + (b as f32 - a as f32) * t).round().clamp(0.0, 255.0) as u8
        };
        Rgb {
            r: blend(self.r, other.r),
            g: blend(self.g, other.g),
            b: blend(self.b, other.b),
        }
    }
}

/// The palettes the app can be drawn with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    /// Near black surfaces and a violet accent. The default.
    StudioDark,
    /// The same system on light surfaces.
    StudioLight,
    /// Very dark, with a cold blue accent and square corners.
    Midnight,
}

impl Theme {
    /// Every theme, in the order the menu shows them.
    pub const ALL: [Theme; 3] = [Theme::StudioDark, Theme::StudioLight, Theme::Midnight];

    /// The name the menu shows.
    pub fn label(self) -> &'static str {
        match self {
            Theme::StudioDark => "Studio Dark",
            Theme::StudioLight => "Studio Light",
            Theme::Midnight => "Midnight",
        }
    }

    /// The name the command line uses.
    pub fn name(self) -> &'static str {
        match self {
            Theme::StudioDark => "studio-dark",
            Theme::StudioLight => "studio-light",
            Theme::Midnight => "midnight",
        }
    }

    /// The theme with this name, if there is one.
    pub fn from_name(name: &str) -> Option<Theme> {
        Theme::ALL
            .into_iter()
            .find(|t| t.name().eq_ignore_ascii_case(name))
    }

    /// Whether the theme is a dark one.
    pub fn is_dark(self) -> bool {
        !matches!(self, Theme::StudioLight)
    }

    /// The colours and shapes of this theme.
    pub fn tokens(self) -> Tokens {
        match self {
            Theme::StudioDark => Tokens::studio_dark(),
            Theme::StudioLight => Tokens::studio_light(),
            Theme::Midnight => Tokens::midnight(),
        }
    }
}

/// The colours and shapes one theme is made of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tokens {
    /// The colour behind everything.
    pub background: Rgb,
    /// The colour of the panels: the outliner, the inspector, the menu bar.
    pub surface: Rgb,
    /// The colour of a raised surface: a menu, a popup.
    pub surface_raised: Rgb,
    /// The colour of the field a widget sits in: a text edit, a slider.
    pub field: Rgb,
    /// The colour of the text.
    pub text: Rgb,
    /// The colour of the quiet text: a label, a hint.
    pub text_dim: Rgb,
    /// The colour of the line between things.
    pub border: Rgb,
    /// The accent colour: the selection, the focus, the active tool.
    pub accent: Rgb,
    /// The colour of a warning.
    pub warning: Rgb,
    /// The colour of an error.
    pub error: Rgb,
    /// The colour behind the 3D scene.
    pub viewport_background: Rgb,
    /// The colour of the floor grid.
    pub grid: Rgb,
    /// The colour of the x axis.
    pub axis_x: Rgb,
    /// The colour of the y axis.
    pub axis_y: Rgb,
    /// The colour of the z axis.
    pub axis_z: Rgb,
    /// The colour of the outline around what is selected.
    pub selection: Rgb,
    /// The colour of the wireframe.
    pub wireframe: Rgb,
    /// The corner radius of a widget, in points.
    pub radius: u8,
    /// The corner radius of a small widget, in points.
    pub radius_small: u8,
    /// The corner radius of a panel, in points.
    pub radius_large: u8,
}

/// Above this brightness the accent is light enough that dark text reads
/// better on it than light text does.
const ACCENT_TEXT_THRESHOLD: f32 = 0.25;

impl Tokens {
    /// The colour of the text that sits on the accent.
    ///
    /// It is derived rather than written down: text on a bright accent has
    /// to be dark, and text on a dark accent has to be light. Keeping both
    /// in the palette would let them disagree.
    pub fn accent_text(&self) -> Rgb {
        if self.accent.luminance() > ACCENT_TEXT_THRESHOLD {
            Rgb::hex(0x0a0d12)
        } else {
            Rgb::hex(0xffffff)
        }
    }

    /// Near black surfaces and a violet accent.
    pub fn studio_dark() -> Self {
        Self {
            background: Rgb::hex(0x16171c),
            surface: Rgb::hex(0x1c1e24),
            surface_raised: Rgb::hex(0x262830),
            field: Rgb::hex(0x121317),
            text: Rgb::hex(0xe6e7ea),
            text_dim: Rgb::hex(0x9aa0ab),
            border: Rgb::hex(0x2e313a),
            accent: Rgb::hex(0x7c6cff),
            warning: Rgb::hex(0xe0a458),
            error: Rgb::hex(0xe06c75),
            viewport_background: Rgb::hex(0x0e0f12),
            grid: Rgb::hex(0x3c414d),
            axis_x: Rgb::hex(0xd8575f),
            axis_y: Rgb::hex(0x7fb069),
            axis_z: Rgb::hex(0x5b8fd6),
            selection: Rgb::hex(0x9d92ff),
            wireframe: Rgb::hex(0x9aa0ab),
            radius: 4,
            radius_small: 3,
            radius_large: 8,
        }
    }

    /// The same system on light surfaces.
    pub fn studio_light() -> Self {
        Self {
            background: Rgb::hex(0xf4f5f7),
            surface: Rgb::hex(0xffffff),
            surface_raised: Rgb::hex(0xffffff),
            field: Rgb::hex(0xe9ebef),
            text: Rgb::hex(0x1c1e24),
            text_dim: Rgb::hex(0x646b78),
            border: Rgb::hex(0xd6dae1),
            accent: Rgb::hex(0x5b4ee0),
            warning: Rgb::hex(0xb4791f),
            error: Rgb::hex(0xc0392b),
            viewport_background: Rgb::hex(0x1a1c20),
            grid: Rgb::hex(0x9aa3b0),
            axis_x: Rgb::hex(0xd04040),
            axis_y: Rgb::hex(0x4a9a3c),
            axis_z: Rgb::hex(0x3a72c8),
            selection: Rgb::hex(0x8b80ff),
            wireframe: Rgb::hex(0xa9b0bc),
            radius: 4,
            radius_small: 3,
            radius_large: 8,
        }
    }

    /// Very dark, with a cold blue accent and square corners.
    pub fn midnight() -> Self {
        Self {
            background: Rgb::hex(0x0a0c11),
            surface: Rgb::hex(0x10131a),
            surface_raised: Rgb::hex(0x171b24),
            field: Rgb::hex(0x0b0e14),
            text: Rgb::hex(0xdfe6f2),
            text_dim: Rgb::hex(0x7f8b9e),
            border: Rgb::hex(0x1e2430),
            accent: Rgb::hex(0x4ea1ff),
            warning: Rgb::hex(0xd9a441),
            error: Rgb::hex(0xe05c62),
            viewport_background: Rgb::hex(0x070809),
            grid: Rgb::hex(0x2b3342),
            axis_x: Rgb::hex(0xe05c62),
            axis_y: Rgb::hex(0x74c07a),
            axis_z: Rgb::hex(0x4ea1ff),
            selection: Rgb::hex(0x7cc0ff),
            wireframe: Rgb::hex(0x8b98ab),
            radius: 2,
            radius_small: 2,
            radius_large: 4,
        }
    }
}
