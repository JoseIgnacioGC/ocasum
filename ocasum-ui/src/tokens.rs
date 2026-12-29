pub mod colors {
    pub const DARK_CHROME_BG: u32 = 0x111216;
    pub const DARK_BODY_BG: u32 = 0x181A20;
    pub const DARK_CARD_BG: u32 = 0x1F222A;
    pub const DARK_SURFACE_ALT: u32 = 0x282C36;
    pub const DARK_BORDER: u32 = 0x313643;
    pub const DARK_TEXT: u32 = 0xF4F4F6;
    pub const DARK_MUTED: u32 = 0x9CA3AF;
    pub const DARK_ACCENT: u32 = 0xF97316;
    pub const DARK_ACCENT_FG: u32 = 0x0B0C0E;
    pub const DARK_OK: u32 = 0x22C55E;
    pub const DARK_WARN: u32 = 0xF59E0B;
    pub const DARK_DANGER: u32 = 0xEF4444;

    pub const LIGHT_CHROME_BG: u32 = 0xECEAE4;
    pub const LIGHT_BODY_BG: u32 = 0xF8F7F4;
    pub const LIGHT_CARD_BG: u32 = 0xFFFFFF;
    pub const LIGHT_SURFACE_ALT: u32 = 0xF1EFEA;
    pub const LIGHT_BORDER: u32 = 0xDFDCD4;
    pub const LIGHT_TEXT: u32 = 0x18181B;
    pub const LIGHT_MUTED: u32 = 0x64646E;
    pub const LIGHT_ACCENT: u32 = 0xEA580C;
    pub const LIGHT_ACCENT_FG: u32 = 0xFFFFFF;
    pub const LIGHT_OK: u32 = 0x16A34A;
    pub const LIGHT_WARN: u32 = 0xD97706;
    pub const LIGHT_DANGER: u32 = 0xDC2626;

    pub const MOCKUP_BG_LIGHT: u32 = 0xF4F4F6;
    pub const MOCKUP_BG_DARK: u32 = 0x16181E;
    pub const MOCKUP_LINE_LIGHT: u32 = 0xCBD5E1;
    pub const MOCKUP_LINE_DARK: u32 = 0x334155;

    pub const CURSOR_BG_LIGHT: (u8, u8, u8, u8) = (0xF3, 0xF2, 0xEE, 0xFF);
    pub const CURSOR_BG_DARK: (u8, u8, u8, u8) = (0x16, 0x18, 0x1E, 0xFF);
    pub const CURSOR_BG_LIGHT_HEX: u32 = 0xF3F2EE;
    pub const CURSOR_BG_DARK_HEX: u32 = 0x16181E;

    pub const FALLBACK_ACCENT: u32 = 0xF97316;
    pub const HANDLE_BORDER: u32 = 0xFFFFFF;
}

pub mod brand {
    pub const APP_NAME: &str = "Ocasum";
    pub const WINDOW_CLASS: &str = "OcasumDaemonWindowClass";
    pub const DAEMON_EXE: &str = "ocasum-daemon.exe";
    pub const UI_EXE: &str = "ocasum-ui.exe";
    pub const RUN_VALUE_NAME: &str = "OcasumDaemon";
    pub const DATA_DIR_NAME: &str = "Ocasum";
    pub const LEGACY_DATA_DIR_NAME: &str = "Umbra";
    pub const LOG_FILE_NAME: &str = "ocasum-daemon.log";
    pub const RELEASES_API_URL: &str =
        "https://api.github.com/repos/JoseIgnacioGC/ocasum/releases/latest";
    pub const USER_AGENT: &str = "Ocasum-Updater";
    pub const MINISIGN_PUBLIC_KEY: &str =
        "RWSH8hrsH4RBuBV5rdRhDd8HL172zRhkfymGtc6AnR210DTEjOkpelhs";

    pub const ECLIPSE_HALO_START: u32 = 0xFFE08A;
    pub const ECLIPSE_HALO_END: u32 = 0xEA580C;
    pub const ECLIPSE_BODY_START: u32 = 0x2A2A32;
    pub const ECLIPSE_BODY_END: u32 = 0x09090C;
}

pub mod layout {
    pub const WINDOW_WIDTH: f32 = 940.0;
    pub const WINDOW_HEIGHT: f32 = 680.0;
    pub const WINDOW_MIN_WIDTH: f32 = 760.0;
    pub const WINDOW_MIN_HEIGHT: f32 = 540.0;
    pub const TITLEBAR_HEIGHT: f32 = 44.0;
    pub const SIDEBAR_WIDTH: f32 = 212.0;
    pub const CONTENT_PADDING: f32 = 22.0;
    pub const CONTENT_BOTTOM_PAD: f32 = 48.0;
    pub const DROPDOWN_MAX_WIDTH: f32 = 340.0;
    pub const DROPDOWN_MAX_HEIGHT: f32 = 280.0;
    pub const WALLPAPER_PREVIEW_HEIGHT: f32 = 148.0;
    pub const CURSOR_PREVIEW_HEIGHT: f32 = 78.0;
    pub const CURSOR_STRIP_HEIGHT: f32 = 68.0;
    pub const MOCKUP_WIDTH: f32 = 76.0;
    pub const MOCKUP_HEIGHT: f32 = 52.0;
    #[cfg(debug_assertions)]
    pub const DEV_PANEL_WIDTH: f32 = 240.0;
    pub const DIMMED_OPACITY: f32 = 0.4;
}

pub mod spacing {
    pub const XXS: f32 = 2.0;
    pub const XS: f32 = 4.0;
    pub const SM: f32 = 6.0;
    pub const MD: f32 = 8.0;
    pub const LG: f32 = 10.0;
    pub const XL: f32 = 12.0;
    pub const XXL: f32 = 14.0;
    pub const XXXL: f32 = 16.0;
}

pub mod radii {
    pub const CONTENT_TL: f32 = 12.0;
    pub const SM: f32 = 4.0;
}

pub mod sizes {
    pub const ICON_XS: f32 = 12.0;
    pub const ICON_SM: f32 = 13.0;
    pub const ICON_MD: f32 = 14.0;
    pub const ICON_BASE: f32 = 15.0;
    pub const ICON_LG: f32 = 16.0;
    pub const ICON_XL: f32 = 18.0;
    pub const TITLEBAR_ICON: f32 = 21.0;
    pub const TITLEBAR_BTN: f32 = 28.0;
    pub const STATUS_DOT: f32 = 10.0;
    pub const RADIO_OUTER: f32 = 14.0;
    pub const RADIO_INNER: f32 = 6.0;
    pub const SWATCH_SM: f32 = 20.0;
    pub const SWATCH_MD: f32 = 26.0;
    pub const CURSOR_THUMB: f32 = 18.0;
    pub const CURSOR_THUMB_BOX: f32 = 20.0;
    pub const HK_ACTION_BTN: f32 = 22.0;
    pub const INPUT_TIME_W: f32 = 44.0;
    pub const INPUT_NUM_W: f32 = 64.0;
    pub const INPUT_DELAY_W: f32 = 76.0;
    pub const INPUT_COORD_W: f32 = 84.0;
    pub const WHEEL_SIZE: f32 = 200.0;
    pub const WHEEL_PX: u32 = 240;
    pub const WHEEL_RING_THICKNESS: f32 = 22.0;
    pub const WHEEL_SV_SIZE: f32 = 104.0;
    pub const WHEEL_SV_PX: u32 = 128;
    pub const WHEEL_HANDLE_SIZE: f32 = 14.0;
}

pub mod swatches {
    pub const ACCENT: [&str; 12] = [
        "#F97316", "#EA580C", "#F59E0B", "#EAB308", "#EF4444", "#EC4899", "#8B5CF6", "#6366F1",
        "#3B82F6", "#0EA5E9", "#10B981", "#71717A",
    ];

    pub const SOLID_COLOR: [&str; 8] = [
        "#F5F5F7", "#E4E4E7", "#CBD5E1", "#64748B", "#27272A", "#18181B", "#141418", "#0B0C0E",
    ];
}
