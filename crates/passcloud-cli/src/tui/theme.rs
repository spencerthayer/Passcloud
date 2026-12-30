use std::{collections::BTreeMap, env, sync::LazyLock};

use passcloud_core::{ColorMode, ColorTheme};

use ratatui::style::{Color, Modifier, Style};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, clap::ValueEnum)]
pub enum Mode {
    #[default]
    Dark,
    Light,
}

impl From<ColorMode> for Mode {
    fn from(mode: ColorMode) -> Self {
        match mode {
            ColorMode::Light => Self::Light,
            ColorMode::Dark | ColorMode::System => Self::Dark,
        }
    }
}

type Palette = BTreeMap<String, [String; 2]>;
static PALETTES: LazyLock<BTreeMap<ColorTheme, Palette>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../../ui/palettes.json")).expect("invalid bundled color palettes")
});

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Depth {
    Full,
    /// 256 colors.
    Indexed,
    None,
}

/// Follows Charmtone, <https://github.com/charmbracelet/x/tree/main/exp/charmtone>.
pub struct Theme {
    depth: Depth,
    pub ground: Color,
    pub block: Color,
    pub iron: Color,
    pub ink: Color,
    pub ink2: Color,
    pub ink3: Color,
    pub violet: Color,
    pub select: Color,
    pub on_select: Color,
    pub pink: Color,
    pub green: Color,
    pub blue: Color,
    pub amber: Color,
    pub okay: Color,
    pub okay_tag: Color,
    pub bad: Color,
    pub on_bright: Color,
    pub on_caret: Color,
    pub del: Color,
    pub add: Color,
    ends: [u32; 3],
}

impl Theme {
    pub fn detect_depth() -> Depth {
        let set = |name| env::var_os(name).is_some_and(|value| !value.is_empty());
        let full = env::var("COLORTERM").is_ok_and(|value| value == "truecolor" || value == "24bit")
            // Windows Terminal and modern consoles do not say so.
            || cfg!(windows);
        if set("NO_COLOR") {
            Depth::None
        } else if full {
            Depth::Full
        } else {
            Depth::Indexed
        }
    }

    pub fn paint(mode: Mode, depth: Depth, theme: ColorTheme, custom: Option<&passcloud_core::ThemePalette>) -> Self {
        let at = usize::from(mode == Mode::Dark);
        let palette = PALETTES.get(&theme);
        let gogh = theme.gogh_palette();
        let rgb = |name: &str, light, dark| {
            let imported = custom
                .map(|p| match name {
                    "ground" | "on-select" => p.background.as_str(),
                    "ink" | "ink-2" | "ink-3" | "select" => p.foreground.as_str(),
                    "iron" => p.colors[8].as_str(),
                    "violet" | "pink" => p.colors[5].as_str(),
                    "green" => p.colors[2].as_str(),
                    "blue" => p.colors[4].as_str(),
                    "amber" => p.colors[3].as_str(),
                    _ => "",
                })
                .filter(|hex| !hex.is_empty())
                .or_else(|| {
                    gogh.and_then(|p| {
                        Some(match name {
                            "ground" | "on-select" => p.background.as_str(),
                            "ink" | "ink-2" | "ink-3" | "select" => p.foreground.as_str(),
                            "iron" => p.colors[8].as_str(),
                            "violet" | "pink" => p.colors[5].as_str(),
                            "green" => p.colors[2].as_str(),
                            "blue" => p.colors[4].as_str(),
                            "amber" => p.colors[3].as_str(),
                            _ => return None,
                        })
                    })
                });
            imported
                .or_else(|| palette.and_then(|p| p.get(name)).map(|colors| colors[at].as_str()))
                .map_or([light, dark][at], |hex| u32::from_str_radix(&hex[1..], 16).expect("invalid bundled color"))
        };
        let c = |name, light, dark| color(rgb(name, light, dark), depth);
        let indexed_default = depth == Depth::Indexed && palette.is_none() && gogh.is_none() && custom.is_none();
        let pink = rgb("pink", 0xb3209a, 0xff60ff);
        let violet = rgb("violet", 0x5b40ec, 0x8b75ff);
        let select = rgb("select", 0x5b40ec, 0x6b50ff);
        Self {
            depth,
            ground: c("ground", 0xf7f6fb, 0x201f26),
            block: c("block", 0xe6e4ee, 0x2d2c36),
            iron: c("iron", 0xbfbcc8, 0x4d4c57),
            ink: c("ink", 0x201f26, 0xecebf0),
            ink2: c("ink-2", 0x55535f, 0xa2a0ad),
            ink3: c("ink-3", 0x696774, 0x8f8d9c),
            violet: color(violet, depth),
            select: color(select, depth),
            on_select: c("on-select", 0xfbfbfb, 0xfbfbfb),
            pink: color(pink, depth),
            green: c("green", 0x087a57, 0x12c78f),
            blue: c("blue", 0x0068a8, 0x4fbefe),
            amber: c("amber", 0x8a5300, 0xffb587),
            okay: color(0x12c78f, depth),
            okay_tag: color(0x00ffb2, depth),
            bad: color(0xff577d, depth),
            on_bright: color(0x201f26, depth),
            on_caret: c("on-caret", 0x201f26, 0x201f26),
            // So pale or dark that the closest of 256 default colors is gray.
            del: if indexed_default { Color::Indexed([224, 52][at]) } else { c("del", 0xfbdde4, 0x46242f) },
            add: if indexed_default { Color::Indexed([194, 22][at]) } else { c("add", 0xd0f1e3, 0x1d3a35) },
            ends: [pink, select, violet],
        }
    }

    /// Text on a colored background. Without color, reversed.
    pub fn on(&self, text: Color, ground: Color) -> Style {
        if self.depth == Depth::None {
            Style::new().add_modifier(Modifier::REVERSED)
        } else {
            Style::new().fg(text).bg(ground)
        }
    }

    /// A quiet background, which without color is no background.
    pub fn panel(&self, ground: Color) -> Style {
        Style::new().fg(self.ink).bg(ground)
    }

    /// The color a tag has, by its name.
    pub fn tag(&self, name: &str) -> Color {
        let rgb = match name {
            "red" => 0xe5484d,
            "orange" => 0xf76b15,
            "yellow" => 0xe2b203,
            "green" => 0x30a46c,
            "blue" => 0x3e9bff,
            "violet" => 0x8b75ff,
            "pink" => 0xe93d9c,
            _ => 0x8f8d9c,
        };
        color(rgb, self.depth)
    }

    /// The color a `#rrggbb` or `#rgb` value names.
    pub fn swatch(&self, value: &str) -> Option<Color> {
        let hex = value.trim().strip_prefix('#').filter(|hex| hex.is_ascii())?;
        let rgb = match hex.len() {
            3 => hex.chars().try_fold(0, |rgb, c| Some((rgb << 8) | (c.to_digit(16)? * 17)))?,
            6 | 8 => u32::from_str_radix(&hex[..6], 16).ok()?,
            _ => return None,
        };
        Some(color(rgb, self.depth))
    }

    /// For a QR code or barcode, whose light modules are the filled ones: a camera wants them light on dark,
    /// whatever the theme. Without color it is what the terminal's own colors make it.
    pub fn code(&self) -> Style {
        match self.depth {
            Depth::Full => Style::new().fg(Color::Rgb(255, 255, 255)).bg(Color::Rgb(0, 0, 0)),
            Depth::Indexed => Style::new().fg(Color::Indexed(231)).bg(Color::Indexed(16)),
            Depth::None => Style::new(),
        }
    }

    /// Pink to violet, for the wordmark.
    pub fn logo(&self, at: usize, of: usize) -> Color {
        self.blend(self.ends[0], self.ends[1], at, of)
    }

    /// Violet to pink, for title rules.
    pub fn rule(&self, at: usize, of: usize) -> Color {
        self.blend(self.ends[2], self.ends[0], at, of)
    }

    fn blend(&self, from: u32, to: u32, at: usize, of: usize) -> Color {
        let t = at as f32 / of.max(2).saturating_sub(1) as f32;
        let channel = |shift: u32| {
            let (a, b) = ((from >> shift & 255) as f32, (to >> shift & 255) as f32);
            ((a + (b - a) * t.min(1.0)).round() as u32) << shift
        };
        color(channel(16) | channel(8) | channel(0), self.depth)
    }
}

fn color(rgb: u32, depth: Depth) -> Color {
    let [_, r, g, b] = rgb.to_be_bytes();
    match depth {
        Depth::Full => Color::Rgb(r, g, b),
        Depth::None => Color::Reset,
        Depth::Indexed => {
            // The closest of the 6×6×6 cube and the 24 grays.
            const STEPS: [u8; 6] = [0, 95, 135, 175, 215, 255];
            let near = |v: u8| (0..6).min_by_key(|i| STEPS[*i].abs_diff(v)).unwrap_or(0);
            let distance =
                |x: [u8; 3]| -> u32 { [r, g, b].iter().zip(x).map(|(a, b)| u32::from(a.abs_diff(b)).pow(2)).sum() };
            let cube = [near(r), near(g), near(b)];
            let gray = ((u32::from(r) + u32::from(g) + u32::from(b)) / 3).saturating_sub(3) / 10;
            let gray = gray.min(23) as u8;
            if distance([8 + gray * 10; 3]) < distance(cube.map(|i| STEPS[i])) {
                Color::Indexed(232 + gray)
            } else {
                Color::Indexed((16 + 36 * cube[0] + 6 * cube[1] + cube[2]) as u8)
            }
        }
    }
}
