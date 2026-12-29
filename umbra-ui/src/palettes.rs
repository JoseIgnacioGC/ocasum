use crate::config::ThemeMode;
use gpui::{App, Hsla, rgb};
use gpui_component::Theme;

#[derive(Debug, Clone, Copy)]
pub struct UiPalette {
    pub chrome_bg: u32,
    pub body_bg: u32,
    pub card_bg: u32,
    pub surface_alt: u32,
    pub border: u32,
    pub text: u32,
    pub muted: u32,
    pub accent: u32,
    pub accent_fg: u32,
    pub ok: u32,
    pub warn: u32,
    pub danger: u32,
}

impl UiPalette {
    pub fn resolve(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self {
                chrome_bg: 0x111216,
                body_bg: 0x181A20,
                card_bg: 0x1F222A,
                surface_alt: 0x282C36,
                border: 0x313643,
                text: 0xF4F4F6,
                muted: 0x9CA3AF,
                accent: 0xF97316,
                accent_fg: 0x0B0C0E,
                ok: 0x22C55E,
                warn: 0xF59E0B,
                danger: 0xEF4444,
            },
            ThemeMode::Light => Self {
                chrome_bg: 0xECEAE4,
                body_bg: 0xF8F7F4,
                card_bg: 0xFFFFFF,
                surface_alt: 0xF1EFEA,
                border: 0xDFDCD4,
                text: 0x18181B,
                muted: 0x64646E,
                accent: 0xEA580C,
                accent_fg: 0xFFFFFF,
                ok: 0x16A34A,
                warn: 0xD97706,
                danger: 0xDC2626,
            },
        }
    }
}

fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

pub fn sync_gpui_component_theme(mode: ThemeMode, cx: &mut App) {
    let gpui_mode = match mode {
        ThemeMode::Light => gpui_component::ThemeMode::Light,
        ThemeMode::Dark => gpui_component::ThemeMode::Dark,
    };
    Theme::change(gpui_mode, None, cx);
    let pal = UiPalette::resolve(mode);
    let theme = Theme::global_mut(cx);
    theme.colors.background = c(pal.body_bg);
    theme.colors.foreground = c(pal.text);
    theme.colors.muted = c(pal.surface_alt);
    theme.colors.muted_foreground = c(pal.muted);
    theme.colors.border = c(pal.border);
    theme.colors.primary = c(pal.accent);
    theme.colors.primary_foreground = c(pal.accent_fg);
    theme.colors.primary_hover = c(pal.accent);
    theme.colors.primary_active = c(pal.accent);
    theme.colors.button_primary = c(pal.accent);
    theme.colors.button_primary_foreground = c(pal.accent_fg);
    theme.colors.button_primary_hover = c(pal.accent);
    theme.colors.button_primary_active = c(pal.accent);
    theme.colors.secondary = c(pal.surface_alt);
    theme.colors.secondary_foreground = c(pal.text);
    theme.colors.accent = c(pal.surface_alt);
    theme.colors.accent_foreground = c(pal.text);
    theme.colors.group_box = c(pal.card_bg);
    theme.colors.group_box_foreground = c(pal.text);
}
