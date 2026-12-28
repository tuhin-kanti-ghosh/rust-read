use eframe::egui::Color32;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    Light,
    Dark,
    Sepia,
    #[default]
    System,
}

impl ThemeMode {
    pub const ALL: [Self; 4] = [Self::Light, Self::Dark, Self::Sepia, Self::System];

    pub fn label(self) -> &'static str {
        match self {
            Self::Light => "Light",
            Self::Dark => "Dark",
            Self::Sepia => "Sepia",
            Self::System => "System",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Light => Self::Dark,
            Self::Dark => Self::Sepia,
            Self::Sepia => Self::System,
            Self::System => Self::Light,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub dark_mode: bool,
    pub titlebar: Color32,
    pub sidebar: Color32,
    pub content: Color32,
    pub surface: Color32,
    pub canvas: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub separator: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub brand: Color32,
    pub red: Color32,
    pub yellow: Color32,
    pub green: Color32,
    pub hover: Color32,
    pub selected: Color32,
    pub shadow: Color32,
}

pub fn resolve_palette(mode: ThemeMode, system_dark: bool) -> Palette {
    match mode {
        ThemeMode::Light => Palette::paper(),
        ThemeMode::Dark => Palette::ink(),
        ThemeMode::Sepia => Palette::sand(),
        ThemeMode::System if system_dark => Palette::ink(),
        ThemeMode::System => Palette::paper(),
    }
}

impl Palette {
    const fn paper() -> Self {
        Self {
            dark_mode: false,
            titlebar: Color32::from_rgb(0xE9, 0xE7, 0xE2),
            sidebar: Color32::from_rgb(0xE9, 0xE7, 0xE2),
            content: Color32::from_rgb(0xF5, 0xF4, 0xF0),
            surface: Color32::WHITE,
            canvas: Color32::from_rgb(0xE7, 0xE5, 0xDF),
            text: Color32::from_rgb(0x1D, 0x1D, 0x1F),
            muted: Color32::from_rgb(0x6E, 0x6E, 0x73),
            separator: Color32::from_rgb(0xD8, 0xD5, 0xCE),
            accent: Color32::from_rgb(0x0A, 0x84, 0xFF),
            accent_soft: Color32::from_rgba_premultiplied(0x0A, 0x84, 0xFF, 0x26),
            brand: Color32::from_rgb(0xC4, 0x55, 0x2D),
            red: Color32::from_rgb(0xFF, 0x5F, 0x57),
            yellow: Color32::from_rgb(0xFE, 0xBC, 0x2E),
            green: Color32::from_rgb(0x28, 0xC8, 0x40),
            hover: Color32::from_rgba_premultiplied(0, 0, 0, 0x14),
            selected: Color32::from_rgba_premultiplied(0, 0, 0, 0x22),
            shadow: Color32::from_rgba_premultiplied(0, 0, 0, 0x24),
        }
    }

    const fn ink() -> Self {
        Self {
            dark_mode: true,
            titlebar: Color32::from_rgb(0x16, 0x16, 0x18),
            sidebar: Color32::from_rgb(0x16, 0x16, 0x18),
            content: Color32::from_rgb(0x1C, 0x1C, 0x1E),
            surface: Color32::from_rgb(0x2C, 0x2C, 0x2E),
            canvas: Color32::from_rgb(0x11, 0x11, 0x13),
            text: Color32::from_rgb(0xF5, 0xF5, 0xF7),
            muted: Color32::from_rgb(0xA1, 0xA1, 0xA6),
            separator: Color32::from_rgb(0x3A, 0x3A, 0x3C),
            accent: Color32::from_rgb(0x0A, 0x84, 0xFF),
            accent_soft: Color32::from_rgba_premultiplied(0x0A, 0x84, 0xFF, 0x3D),
            brand: Color32::from_rgb(0xE0, 0x7A, 0x52),
            red: Color32::from_rgb(0xFF, 0x62, 0x59),
            yellow: Color32::from_rgb(0xFE, 0xBC, 0x2E),
            green: Color32::from_rgb(0x28, 0xC8, 0x40),
            hover: Color32::from_rgba_premultiplied(0xFF, 0xFF, 0xFF, 0x1A),
            selected: Color32::from_rgba_premultiplied(0xFF, 0xFF, 0xFF, 0x26),
            shadow: Color32::from_rgba_premultiplied(0, 0, 0, 0x66),
        }
    }

    const fn sand() -> Self {
        Self {
            dark_mode: false,
            titlebar: Color32::from_rgb(0xE9, 0xDF, 0xCE),
            sidebar: Color32::from_rgb(0xE9, 0xDF, 0xCE),
            content: Color32::from_rgb(0xF3, 0xEB, 0xDD),
            surface: Color32::from_rgb(0xFB, 0xF6, 0xED),
            canvas: Color32::from_rgb(0xE5, 0xDA, 0xC6),
            text: Color32::from_rgb(0x3B, 0x2F, 0x24),
            muted: Color32::from_rgb(0x7A, 0x6A, 0x58),
            separator: Color32::from_rgb(0xD5, 0xC6, 0xAF),
            accent: Color32::from_rgb(0xB4, 0x53, 0x2A),
            accent_soft: Color32::from_rgba_premultiplied(0xB4, 0x53, 0x2A, 0x2E),
            brand: Color32::from_rgb(0xA3, 0x49, 0x25),
            red: Color32::from_rgb(0xD6, 0x4F, 0x45),
            yellow: Color32::from_rgb(0xD9, 0xA4, 0x3A),
            green: Color32::from_rgb(0x4E, 0x9A, 0x51),
            hover: Color32::from_rgba_premultiplied(0x3B, 0x2F, 0x24, 0x14),
            selected: Color32::from_rgba_premultiplied(0x3B, 0x2F, 0x24, 0x22),
            shadow: Color32::from_rgba_premultiplied(0x3B, 0x2F, 0x24, 0x2B),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_ignores_system_dark() {
        let p = resolve_palette(ThemeMode::Light, true);
        assert!(!p.dark_mode);
        assert_eq!(p.content, Palette::paper().content);
    }

    #[test]
    fn dark_ignores_system_light() {
        let p = resolve_palette(ThemeMode::Dark, false);
        assert!(p.dark_mode);
        assert_eq!(p.content, Palette::ink().content);
    }

    #[test]
    fn sepia_is_always_light() {
        let p = resolve_palette(ThemeMode::Sepia, true);
        assert!(!p.dark_mode);
        assert_eq!(p.content, Palette::sand().content);
    }

    #[test]
    fn system_follows_system_theme() {
        assert_eq!(resolve_palette(ThemeMode::System, true), Palette::ink());
        assert_eq!(resolve_palette(ThemeMode::System, false), Palette::paper());
    }

    #[test]
    fn theme_cycles_through_all_modes() {
        assert_eq!(ThemeMode::Light.next(), ThemeMode::Dark);
        assert_eq!(ThemeMode::Dark.next(), ThemeMode::Sepia);
        assert_eq!(ThemeMode::Sepia.next(), ThemeMode::System);
        assert_eq!(ThemeMode::System.next(), ThemeMode::Light);
    }
}
