use crate::tokens::colors;
use gpui::{App, Hsla, rgb};
use gpui_component::Theme;
use ocasum_core::config::ThemeMode;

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
                chrome_bg: colors::DARK_CHROME_BG,
                body_bg: colors::DARK_BODY_BG,
                card_bg: colors::DARK_CARD_BG,
                surface_alt: colors::DARK_SURFACE_ALT,
                border: colors::DARK_BORDER,
                text: colors::DARK_TEXT,
                muted: colors::DARK_MUTED,
                accent: colors::DARK_ACCENT,
                accent_fg: colors::DARK_ACCENT_FG,
                ok: colors::DARK_OK,
                warn: colors::DARK_WARN,
                danger: colors::DARK_DANGER,
            },
            ThemeMode::Light => Self {
                chrome_bg: colors::LIGHT_CHROME_BG,
                body_bg: colors::LIGHT_BODY_BG,
                card_bg: colors::LIGHT_CARD_BG,
                surface_alt: colors::LIGHT_SURFACE_ALT,
                border: colors::LIGHT_BORDER,
                text: colors::LIGHT_TEXT,
                muted: colors::LIGHT_MUTED,
                accent: colors::LIGHT_ACCENT,
                accent_fg: colors::LIGHT_ACCENT_FG,
                ok: colors::LIGHT_OK,
                warn: colors::LIGHT_WARN,
                danger: colors::LIGHT_DANGER,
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
