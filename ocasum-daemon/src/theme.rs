use crate::conditions;
use crate::scripts;
use crate::wallpaper::{self, ComApartmentGuard};
use ocasum_core::config::{
    AreaBehavior, Config, SwitchSource, ThemeMode, WallpaperMode, parse_hex_rgb,
    update_daemon_status,
};
use ocasum_core::win32::{
    broadcast_setting_change, current_windows_is_light, query_reg_binary, query_reg_dword,
    query_reg_sz, set_reg_binary, set_reg_dword, set_reg_sz,
};
use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::ptr::null_mut;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{SyncSender, sync_channel};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::UI::Magnification::{
    MAGCOLOREFFECT, MagInitialize, MagSetFullscreenColorEffect, MagUninitialize,
};
use windows::core::{BSTR, GUID, HRESULT, IUnknown, Interface};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SPI_SETCURSORS, SPIF_SENDCHANGE, SystemParametersInfoW,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CLSID_THEME_MANAGER: GUID = GUID::from_u128(0xc04b329e_5823_4415_9c93_ba44688947b0);
const IID_ITHEME_MANAGER: GUID = GUID::from_u128(0x0646ebbe_c1b7_4045_8fd0_ffd65d3fc792);

const CURSOR_KEYS: [&str; 17] = [
    "Arrow",
    "Help",
    "AppStarting",
    "Wait",
    "Crosshair",
    "IBeam",
    "NWPen",
    "No",
    "SizeNS",
    "SizeWE",
    "SizeNWSE",
    "SizeNESW",
    "SizeAll",
    "UpArrow",
    "Hand",
    "Pin",
    "Person",
];

#[repr(C)]
struct IThemeManagerVtbl {
    query_interface: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_current_theme: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    apply_theme: unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT,
}

#[repr(C)]
struct IThemeManagerRaw {
    vtbl: *const IThemeManagerVtbl,
}

pub fn current_mode() -> ThemeMode {
    if current_windows_is_light() {
        ThemeMode::Light
    } else {
        ThemeMode::Dark
    }
}

fn broadcast_theme_change() {
    static BROADCAST_TX: OnceLock<SyncSender<&'static str>> = OnceLock::new();
    let tx = BROADCAST_TX.get_or_init(|| {
        let (tx, rx) = sync_channel::<&'static str>(2);
        let _ = std::thread::Builder::new()
            .name(String::from("theme-broadcast"))
            .spawn(move || {
                while let Ok(area) = rx.recv() {
                    let _span = tracing::info_span!(
                        target: "ocasum::daemon::theme",
                        "broadcast_theme",
                        area
                    )
                    .entered();
                    broadcast_setting_change(area);
                }
            });
        tx
    });
    let _ = tx.try_send("ImmersiveColorSet");
}

fn apply_theme_file_com(path: &str) -> bool {
    let _com = ComApartmentGuard::enter();
    let unk: IUnknown = match unsafe { CoCreateInstance(&CLSID_THEME_MANAGER, None, CLSCTX_ALL) } {
        Ok(u) => u,
        Err(_) => return false,
    };
    let mut raw_ptr: *mut c_void = null_mut();
    let qi = unsafe { unk.query(&IID_ITHEME_MANAGER, &mut raw_ptr) };
    if qi.is_err() || raw_ptr.is_null() {
        return false;
    }
    let mgr = raw_ptr as *mut IThemeManagerRaw;
    let bstr = BSTR::from(path);
    let hr = unsafe { ((*(*mgr).vtbl).apply_theme)(raw_ptr, bstr.as_ptr()) };
    unsafe {
        ((*(*mgr).vtbl).release)(raw_ptr);
    }
    hr.is_ok()
}

fn apply_theme_file(path: &str) {
    let trimmed = path.trim();
    if trimmed.is_empty() || !Path::new(trimmed).exists() {
        return;
    }
    if apply_theme_file_com(trimmed) {
        tracing::info!(path = trimmed, "applied theme file via COM");
        return;
    }
    let res = Command::new("rundll32.exe")
        .args(["themecpl.dll,OpenThemeAction", trimmed])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
    match res {
        Ok(_) => tracing::info!(path = trimmed, "applied theme file via fallback"),
        Err(e) => tracing::warn!(path = trimmed, error = %e, "failed to apply theme file"),
    }
}

fn apply_cursor_scheme(scheme_name: &str) {
    if scheme_name.is_empty() {
        return;
    }
    let Some(raw) = query_reg_sz(r"Control Panel\Cursors\Schemes", scheme_name) else {
        return;
    };
    let paths: Vec<&str> = raw.split(',').collect();
    let cursors_key = r"Control Panel\Cursors";
    let _ = set_reg_sz(cursors_key, None, scheme_name);
    let _ = set_reg_dword(cursors_key, "Scheme Source", 2);
    for (idx, key_name) in CURSOR_KEYS.iter().enumerate() {
        if let Some(cursor_path) = paths.get(idx) {
            let _ = set_reg_sz(cursors_key, Some(key_name), cursor_path.trim());
        }
    }
    unsafe {
        SystemParametersInfoW(SPI_SETCURSORS, 0, null_mut(), SPIF_SENDCHANGE);
    }
}

fn mix_channel(base: u8, target: u8, amount: f32) -> u8 {
    let v = (base as f32) * (1.0 - amount) + (target as f32) * amount;
    v.round().clamp(0.0, 255.0) as u8
}

fn mix_rgb(r: u8, g: u8, b: u8, tr: u8, tg: u8, tb: u8, amount: f32) -> (u8, u8, u8) {
    (
        mix_channel(r, tr, amount),
        mix_channel(g, tg, amount),
        mix_channel(b, tb, amount),
    )
}

pub fn build_accent_palette(r: u8, g: u8, b: u8) -> [u8; 32] {
    let shades: [(u8, u8, u8); 8] = [
        mix_rgb(r, g, b, 255, 255, 255, 0.58),
        mix_rgb(r, g, b, 255, 255, 255, 0.36),
        mix_rgb(r, g, b, 255, 255, 255, 0.18),
        (r, g, b),
        mix_rgb(r, g, b, 0, 0, 0, 0.18),
        mix_rgb(r, g, b, 0, 0, 0, 0.36),
        mix_rgb(r, g, b, 0, 0, 0, 0.54),
        (r, g, b),
    ];
    let mut out = [0u8; 32];
    for (idx, (sr, sg, sb)) in shades.into_iter().enumerate() {
        let base = idx * 4;
        out[base] = sr;
        out[base + 1] = sg;
        out[base + 2] = sb;
        out[base + 3] = 0;
    }
    out
}

fn apply_accent_color(hex: &str) {
    let Some((r, g, b)) = parse_hex_rgb(hex) else {
        return;
    };
    let abgr: u32 = 0xFF00_0000 | ((b as u32) << 16) | ((g as u32) << 8) | (r as u32);
    let argb: u32 = 0xC400_0000 | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
    let (dr, dg, db) = mix_rgb(r, g, b, 0, 0, 0, 0.18);
    let start_abgr: u32 = 0xFF00_0000 | ((db as u32) << 16) | ((dg as u32) << 8) | (dr as u32);
    let palette = build_accent_palette(r, g, b);
    let _ = set_reg_dword(r"Software\Microsoft\Windows\DWM", "AccentColor", abgr);
    let _ = set_reg_dword(r"Software\Microsoft\Windows\DWM", "ColorizationColor", argb);
    let _ = set_reg_dword(
        r"Software\Microsoft\Windows\DWM",
        "ColorizationAfterglow",
        argb,
    );
    let _ = set_reg_dword(
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent",
        "AccentColorMenu",
        abgr,
    );
    let _ = set_reg_dword(
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent",
        "StartColorMenu",
        start_abgr,
    );
    let _ = set_reg_binary(
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent",
        "AccentPalette",
        &palette,
    );
}

fn apply_lockscreen_wallpaper(path: String) {
    if path.is_empty() || !Path::new(&path).exists() {
        return;
    }
    let cdm = r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager";
    let _ = set_reg_dword(cdm, "RotatingLockScreenEnabled", 0);
    let _ = set_reg_dword(cdm, "RotatingLockScreenOverlayEnabled", 0);
    std::thread::spawn(move || {
        use windows::Storage::StorageFile;
        use windows::System::UserProfile::LockScreen;
        use windows::Win32::Foundation::{S_FALSE, S_OK};
        use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
        use windows::core::HSTRING;

        // SAFETY: matches CoUninitialize below when initialization succeeds on this worker thread.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let should_uninit = hr == S_OK || hr == S_FALSE;
        let res = (|| -> windows::core::Result<()> {
            let hpath = HSTRING::from(&path);
            let file = StorageFile::GetFileFromPathAsync(&hpath)?.join()?;
            LockScreen::SetImageFileAsync(&file)?.join()?;
            Ok(())
        })();
        if let Err(err) = res {
            tracing::warn!(error = %err, path = %path, "failed to set Windows lock screen image via WinRT");
        } else {
            tracing::info!(path = %path, "updated Windows lock screen image via WinRT");
        }
        if should_uninit {
            // SAFETY: balances CoInitializeEx on this thread.
            unsafe {
                CoUninitialize();
            }
        }
    });
}

fn current_lockscreen_image_path() -> Option<String> {
    use windows::System::UserProfile::LockScreen;
    LockScreen::OriginalImageFile()
        .ok()
        .and_then(|uri| uri.Path().ok())
        .map(|s| s.to_string_lossy())
}

static MAG_INITIALIZED: AtomicBool = AtomicBool::new(false);

const GRAYSCALE_EFFECT: MAGCOLOREFFECT = MAGCOLOREFFECT {
    transform: [
        0.2126, 0.2126, 0.2126, 0.0, 0.0,
        0.7152, 0.7152, 0.7152, 0.0, 0.0,
        0.0722, 0.0722, 0.0722, 0.0, 0.0,
        0.0,    0.0,    0.0,    1.0, 0.0,
        0.0,    0.0,    0.0,    0.0, 1.0,
    ],
};

const IDENTITY_EFFECT: MAGCOLOREFFECT = MAGCOLOREFFECT {
    transform: [
        1.0, 0.0, 0.0, 0.0, 0.0,
        0.0, 1.0, 0.0, 0.0, 0.0,
        0.0, 0.0, 1.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 1.0, 0.0,
        0.0, 0.0, 0.0, 0.0, 1.0,
    ],
};

pub fn shutdown_grayscale_filter() {
    if MAG_INITIALIZED.swap(false, Ordering::SeqCst) {
        // SAFETY: MAG_INITIALIZED guarantees MagInitialize succeeded on this process.
        unsafe {
            let _ = MagSetFullscreenColorEffect(&IDENTITY_EFFECT);
            let _ = MagUninitialize();
        }
    }
}

fn apply_grayscale_filter(active: bool) {
    let key = r"Software\Microsoft\ColorFiltering";
    let desired: u32 = if active { 1 } else { 0 };
    if let Err(e) = set_reg_dword(key, "FilterType", 0) {
        tracing::warn!(error = %e, "failed to set ColorFiltering FilterType");
    }
    if let Err(e) = set_reg_dword(key, "Active", desired) {
        tracing::warn!(error = %e, "failed to set ColorFiltering Active");
    }
    if active {
        let ready = if MAG_INITIALIZED.load(Ordering::SeqCst) {
            true
        } else {
            // SAFETY: initializes the Windows Magnification API for the current process.
            let ok = unsafe { MagInitialize().as_bool() };
            if ok {
                MAG_INITIALIZED.store(true, Ordering::SeqCst);
            }
            ok
        };
        if ready {
            // SAFETY: GRAYSCALE_EFFECT is a valid initialized MAGCOLOREFFECT matrix.
            let applied = unsafe { MagSetFullscreenColorEffect(&GRAYSCALE_EFFECT).as_bool() };
            if !applied {
                tracing::warn!("MagSetFullscreenColorEffect failed to apply grayscale");
            }
        } else {
            tracing::warn!("MagInitialize failed; falling back to ColorFiltering registry key");
        }
    } else {
        shutdown_grayscale_filter();
    }
    broadcast_setting_change("ColorFiltering");
}

fn resolve_area_val(behavior: AreaBehavior, mode: ThemeMode) -> Option<u32> {
    match behavior {
        AreaBehavior::Adapt => Some(if mode == ThemeMode::Light { 1 } else { 0 }),
        AreaBehavior::AlwaysLight => Some(1),
        AreaBehavior::AlwaysDark => Some(0),
        AreaBehavior::Disabled => None,
    }
}

pub fn apply_taskbar_accent(mode: ThemeMode, cfg: &Config) {
    if !cfg.accent_taskbar {
        return;
    }
    let on = if cfg.accent_taskbar_dark_only {
        mode == ThemeMode::Dark
    } else {
        mode == ThemeMode::Light
    };
    let _ = set_reg_dword(
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "ColorPrevalence",
        if on { 1 } else { 0 },
    );
    broadcast_theme_change();
}

pub fn apply_mode(mode: ThemeMode, cfg: &Config, source: SwitchSource) -> bool {
    if cfg.use_theme_files {
        let theme_path = match mode {
            ThemeMode::Light => &cfg.light_theme_path,
            ThemeMode::Dark => &cfg.dark_theme_path,
        };
        apply_theme_file(theme_path);
    }
    let personalize = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    let mut changed_theme = false;
    let mut defer_taskbar = false;
    if let Some(v) = resolve_area_val(cfg.apps_mode, mode) {
        let _ = set_reg_dword(personalize, "AppsUseLightTheme", v);
        changed_theme = true;
    }
    if let Some(v) = resolve_area_val(cfg.windows_mode, mode) {
        let _ = set_reg_dword(personalize, "SystemUsesLightTheme", v);
        changed_theme = true;
    }
    if cfg.accent_titlebar {
        let on = if cfg.accent_titlebar_dark_only {
            mode == ThemeMode::Dark
        } else {
            mode == ThemeMode::Light
        };
        let _ = set_reg_dword(
            r"Software\Microsoft\Windows\DWM",
            "ColorPrevalence",
            if on { 1 } else { 0 },
        );
        changed_theme = true;
    }
    if cfg.accent_taskbar {
        if cfg.taskbar_switch_delay_ms > 0 {
            defer_taskbar = true;
        } else {
            let on = if cfg.accent_taskbar_dark_only {
                mode == ThemeMode::Dark
            } else {
                mode == ThemeMode::Light
            };
            let _ = set_reg_dword(personalize, "ColorPrevalence", if on { 1 } else { 0 });
            changed_theme = true;
        }
    }
    if cfg.switch_touch_keyboard {
        let _ = set_reg_dword(
            r"Software\Microsoft\TabletTip\1.7",
            "Theme",
            if mode == ThemeMode::Light { 1 } else { 0 },
        );
        changed_theme = true;
    }
    let auto_accent = match mode {
        ThemeMode::Light => cfg.light_auto_accent,
        ThemeMode::Dark => cfg.dark_auto_accent,
    };
    if cfg.switch_accent_color {
        let _span = tracing::info_span!(target: "ocasum::daemon::theme", "apply_accent").entered();
        let _ = set_reg_dword(
            r"Software\Microsoft\Windows\DWM",
            "AutoColorization",
            if auto_accent { 1 } else { 0 },
        );
        if !auto_accent {
            let hex = match mode {
                ThemeMode::Light => &cfg.light_accent_hex,
                ThemeMode::Dark => &cfg.dark_accent_hex,
            };
            apply_accent_color(hex);
        }
        changed_theme = true;
    } else if auto_accent {
        let _ = set_reg_dword(r"Software\Microsoft\Windows\DWM", "AutoColorization", 1);
        changed_theme = true;
    }
    if cfg.switch_lockscreen {
        let slot = match mode {
            ThemeMode::Light => &cfg.light_wallpaper_slot,
            ThemeMode::Dark => &cfg.dark_wallpaper_slot,
        };
        if slot.mode == WallpaperMode::Picture
            && !slot.path.is_empty()
            && Path::new(&slot.path).exists()
        {
            let _ = set_reg_sz(personalize, Some("LockScreenImage"), &slot.path);
            apply_lockscreen_wallpaper(slot.path.clone());
        }
    }
    if cfg.dark_color_filter {
        apply_grayscale_filter(mode == ThemeMode::Dark);
    }
    if cfg.switch_wallpaper {
        let _span = tracing::info_span!(target: "ocasum::daemon::theme", "apply_wallpaper").entered();
        let slot = match mode {
            ThemeMode::Light => &cfg.light_wallpaper_slot,
            ThemeMode::Dark => &cfg.dark_wallpaper_slot,
        };
        wallpaper::apply_wallpaper_for_mode(mode, cfg, slot);
    }
    if cfg.switch_cursors {
        let _span = tracing::info_span!(target: "ocasum::daemon::theme", "apply_cursors").entered();
        let scheme = match mode {
            ThemeMode::Light => &cfg.light_cursor_scheme,
            ThemeMode::Dark => &cfg.dark_cursor_scheme,
        };
        apply_cursor_scheme(scheme);
    }
    if changed_theme {
        broadcast_theme_change();
    }
    let now = conditions::now_unix_secs();
    let _ = update_daemon_status(env!("OCASUM_VERSION"), |st| {
        st.last_switch_epoch = now;
        st.last_switch_source = String::from(source.as_str());
    });
    tracing::info!(mode = mode.as_str(), source = source.as_str(), "applied theme mode");
    scripts::run_custom_scripts(mode, cfg, source);
    defer_taskbar
}

fn slot_eq(
    a: &ocasum_core::config::WallpaperSlot,
    b: &ocasum_core::config::WallpaperSlot,
) -> bool {
    a.mode == b.mode
        && a.path == b.path
        && a.position == b.position
        && a.solid_color.eq_ignore_ascii_case(&b.solid_color)
}

fn monitors_eq(
    a: &[ocasum_core::config::MonitorWallpaper],
    b: &[ocasum_core::config::MonitorWallpaper],
) -> bool {
    a.len() == b.len()
        && a.iter().zip(b.iter()).all(|(x, y)| {
            x.monitor_id == y.monitor_id
                && x.light_path == y.light_path
                && x.dark_path == y.dark_path
        })
}

pub fn apply_visual_diff(mode: ThemeMode, prev: &Config, next: &Config) -> bool {
    let personalize = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    let mut need_broadcast = false;
    let mut defer_taskbar = false;

    let (prev_slot, next_slot) = match mode {
        ThemeMode::Light => (&prev.light_wallpaper_slot, &next.light_wallpaper_slot),
        ThemeMode::Dark => (&prev.dark_wallpaper_slot, &next.dark_wallpaper_slot),
    };
    let (prev_theme_path, next_theme_path) = match mode {
        ThemeMode::Light => (&prev.light_theme_path, &next.light_theme_path),
        ThemeMode::Dark => (&prev.dark_theme_path, &next.dark_theme_path),
    };
    if next.use_theme_files
        && (!prev.use_theme_files || prev_theme_path != next_theme_path)
    {
        apply_theme_file(next_theme_path);
    }

    if prev.apps_mode != next.apps_mode
        && let Some(v) = resolve_area_val(next.apps_mode, mode)
    {
        let _ = set_reg_dword(personalize, "AppsUseLightTheme", v);
        need_broadcast = true;
    }
    if prev.windows_mode != next.windows_mode
        && let Some(v) = resolve_area_val(next.windows_mode, mode)
    {
        let _ = set_reg_dword(personalize, "SystemUsesLightTheme", v);
        need_broadcast = true;
    }
    if prev.accent_titlebar != next.accent_titlebar
        || prev.accent_titlebar_dark_only != next.accent_titlebar_dark_only
    {
        if next.accent_titlebar {
            let on = if next.accent_titlebar_dark_only {
                mode == ThemeMode::Dark
            } else {
                mode == ThemeMode::Light
            };
            let _ = set_reg_dword(
                r"Software\Microsoft\Windows\DWM",
                "ColorPrevalence",
                if on { 1 } else { 0 },
            );
        } else {
            let _ = set_reg_dword(r"Software\Microsoft\Windows\DWM", "ColorPrevalence", 0);
        }
        need_broadcast = true;
    }
    if prev.accent_taskbar != next.accent_taskbar
        || prev.accent_taskbar_dark_only != next.accent_taskbar_dark_only
    {
        if next.accent_taskbar {
            if next.taskbar_switch_delay_ms > 0 {
                defer_taskbar = true;
            } else {
                let on = if next.accent_taskbar_dark_only {
                    mode == ThemeMode::Dark
                } else {
                    mode == ThemeMode::Light
                };
                let _ = set_reg_dword(personalize, "ColorPrevalence", if on { 1 } else { 0 });
                need_broadcast = true;
            }
        } else {
            let _ = set_reg_dword(personalize, "ColorPrevalence", 0);
            need_broadcast = true;
        }
    }
    if prev.switch_touch_keyboard != next.switch_touch_keyboard && next.switch_touch_keyboard {
        let _ = set_reg_dword(
            r"Software\Microsoft\TabletTip\1.7",
            "Theme",
            if mode == ThemeMode::Light { 1 } else { 0 },
        );
        need_broadcast = true;
    }

    let (prev_auto, next_auto) = match mode {
        ThemeMode::Light => (prev.light_auto_accent, next.light_auto_accent),
        ThemeMode::Dark => (prev.dark_auto_accent, next.dark_auto_accent),
    };
    let (prev_hex, next_hex) = match mode {
        ThemeMode::Light => (&prev.light_accent_hex, &next.light_accent_hex),
        ThemeMode::Dark => (&prev.dark_accent_hex, &next.dark_accent_hex),
    };
    if prev.switch_accent_color != next.switch_accent_color
        || prev_auto != next_auto
        || !prev_hex.eq_ignore_ascii_case(next_hex)
    {
        if next.switch_accent_color {
            let _span =
                tracing::info_span!(target: "ocasum::daemon::theme", "apply_accent").entered();
            let _ = set_reg_dword(
                r"Software\Microsoft\Windows\DWM",
                "AutoColorization",
                if next_auto { 1 } else { 0 },
            );
            if !next_auto {
                apply_accent_color(next_hex);
            }
            need_broadcast = true;
        } else if next_auto != prev_auto {
            let _ = set_reg_dword(
                r"Software\Microsoft\Windows\DWM",
                "AutoColorization",
                if next_auto { 1 } else { 0 },
            );
            need_broadcast = true;
        }
    }

    let slot_changed = !slot_eq(prev_slot, next_slot);
    if ((prev.switch_lockscreen != next.switch_lockscreen && next.switch_lockscreen)
        || (next.switch_lockscreen && slot_changed))
        && next_slot.mode == WallpaperMode::Picture
        && !next_slot.path.is_empty()
        && Path::new(&next_slot.path).exists()
    {
        let _ = set_reg_sz(personalize, Some("LockScreenImage"), &next_slot.path);
        apply_lockscreen_wallpaper(next_slot.path.clone());
    }

    if prev.dark_color_filter != next.dark_color_filter {
        apply_grayscale_filter(next.dark_color_filter && mode == ThemeMode::Dark);
    }

    let wallpaper_changed = prev.switch_wallpaper != next.switch_wallpaper
        || prev.per_monitor_wallpapers != next.per_monitor_wallpapers
        || !monitors_eq(&prev.monitor_wallpapers, &next.monitor_wallpapers)
        || slot_changed;
    if next.switch_wallpaper && wallpaper_changed {
        let _span =
            tracing::info_span!(target: "ocasum::daemon::theme", "apply_wallpaper").entered();
        wallpaper::apply_wallpaper_for_mode(mode, next, next_slot);
    }

    let (prev_cur, next_cur) = match mode {
        ThemeMode::Light => (&prev.light_cursor_scheme, &next.light_cursor_scheme),
        ThemeMode::Dark => (&prev.dark_cursor_scheme, &next.dark_cursor_scheme),
    };
    if next.switch_cursors && (prev.switch_cursors != next.switch_cursors || prev_cur != next_cur) {
        let _span =
            tracing::info_span!(target: "ocasum::daemon::theme", "apply_cursors").entered();
        apply_cursor_scheme(next_cur);
    }

    if need_broadcast {
        broadcast_theme_change();
    }
    defer_taskbar
}

fn position_registry_pair(pos: ocasum_core::config::WallpaperPosition) -> (&'static str, &'static str) {
    match pos {
        ocasum_core::config::WallpaperPosition::Fill => ("10", "0"),
        ocasum_core::config::WallpaperPosition::Fit => ("6", "0"),
        ocasum_core::config::WallpaperPosition::Stretch => ("2", "0"),
        ocasum_core::config::WallpaperPosition::Tile => ("0", "1"),
        ocasum_core::config::WallpaperPosition::Center => ("0", "0"),
        ocasum_core::config::WallpaperPosition::Span => ("22", "0"),
    }
}

pub fn reconcile_state(mode: ThemeMode, cfg: &Config) -> (bool, bool) {
    let personalize = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    let dwm = r"Software\Microsoft\Windows\DWM";
    let accent_key = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent";
    let mut changed = false;
    let mut defer_taskbar = false;

    if let Some(expected) = resolve_area_val(cfg.apps_mode, mode)
        && query_reg_dword(personalize, "AppsUseLightTheme") != Some(expected)
    {
        let _ = set_reg_dword(personalize, "AppsUseLightTheme", expected);
        changed = true;
    }
    if let Some(expected) = resolve_area_val(cfg.windows_mode, mode)
        && query_reg_dword(personalize, "SystemUsesLightTheme") != Some(expected)
    {
        let _ = set_reg_dword(personalize, "SystemUsesLightTheme", expected);
        changed = true;
    }
    if cfg.accent_titlebar {
        let on = if cfg.accent_titlebar_dark_only {
            mode == ThemeMode::Dark
        } else {
            mode == ThemeMode::Light
        };
        let exp = if on { 1 } else { 0 };
        if query_reg_dword(dwm, "ColorPrevalence") != Some(exp) {
            let _ = set_reg_dword(dwm, "ColorPrevalence", exp);
            changed = true;
        }
    }
    if cfg.accent_taskbar {
        let on = if cfg.accent_taskbar_dark_only {
            mode == ThemeMode::Dark
        } else {
            mode == ThemeMode::Light
        };
        let exp = if on { 1 } else { 0 };
        if query_reg_dword(personalize, "ColorPrevalence") != Some(exp) {
            if cfg.taskbar_switch_delay_ms > 0 {
                defer_taskbar = true;
            } else {
                let _ = set_reg_dword(personalize, "ColorPrevalence", exp);
                changed = true;
            }
        }
    }
    if cfg.switch_touch_keyboard {
        let exp = if mode == ThemeMode::Light { 1 } else { 0 };
        if query_reg_dword(r"Software\Microsoft\TabletTip\1.7", "Theme") != Some(exp) {
            let _ = set_reg_dword(r"Software\Microsoft\TabletTip\1.7", "Theme", exp);
            changed = true;
        }
    }
    if cfg.switch_accent_color {
        let auto_accent = match mode {
            ThemeMode::Light => cfg.light_auto_accent,
            ThemeMode::Dark => cfg.dark_auto_accent,
        };
        let exp_auto = if auto_accent { 1 } else { 0 };
        let mut drifted = query_reg_dword(dwm, "AutoColorization") != Some(exp_auto);
        if !auto_accent {
            let hex = match mode {
                ThemeMode::Light => &cfg.light_accent_hex,
                ThemeMode::Dark => &cfg.dark_accent_hex,
            };
            if let Some((r, g, b)) = parse_hex_rgb(hex) {
                let abgr: u32 = 0xFF00_0000 | ((b as u32) << 16) | ((g as u32) << 8) | (r as u32);
                let argb: u32 = 0xC400_0000 | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
                let (dr, dg, db) = mix_rgb(r, g, b, 0, 0, 0, 0.18);
                let start_abgr: u32 =
                    0xFF00_0000 | ((db as u32) << 16) | ((dg as u32) << 8) | (dr as u32);
                let pal = build_accent_palette(r, g, b);
                if query_reg_dword(dwm, "AccentColor") != Some(abgr)
                    || query_reg_dword(dwm, "ColorizationColor") != Some(argb)
                    || query_reg_dword(dwm, "ColorizationAfterglow") != Some(argb)
                    || query_reg_dword(accent_key, "AccentColorMenu") != Some(abgr)
                    || query_reg_dword(accent_key, "StartColorMenu") != Some(start_abgr)
                    || query_reg_binary(accent_key, "AccentPalette").as_deref() != Some(&pal[..])
                {
                    drifted = true;
                }
            }
        }
        if drifted {
            let _span = tracing::info_span!(target: "ocasum::daemon::theme", "apply_accent").entered();
            let _ = set_reg_dword(dwm, "AutoColorization", exp_auto);
            if !auto_accent {
                let hex = match mode {
                    ThemeMode::Light => &cfg.light_accent_hex,
                    ThemeMode::Dark => &cfg.dark_accent_hex,
                };
                apply_accent_color(hex);
            }
            changed = true;
        }
    }
    let slot = match mode {
        ThemeMode::Light => &cfg.light_wallpaper_slot,
        ThemeMode::Dark => &cfg.dark_wallpaper_slot,
    };
    if cfg.switch_lockscreen
        && slot.mode == WallpaperMode::Picture
        && !slot.path.is_empty()
        && Path::new(&slot.path).exists()
    {
        let reg_diff =
            query_reg_sz(personalize, "LockScreenImage").as_deref() != Some(slot.path.as_str());
        let cur_norm =
            current_lockscreen_image_path().map(|p| p.replace('/', "\\").to_ascii_lowercase());
        let exp_norm = slot.path.replace('/', "\\").to_ascii_lowercase();
        let winrt_diff = cur_norm.as_deref() != Some(exp_norm.as_str());
        if reg_diff || winrt_diff {
            let _ = set_reg_sz(personalize, Some("LockScreenImage"), &slot.path);
            apply_lockscreen_wallpaper(slot.path.clone());
            changed = true;
        }
    }
    if cfg.dark_color_filter {
        let exp = if mode == ThemeMode::Dark { 1 } else { 0 };
        if query_reg_dword(r"Software\Microsoft\ColorFiltering", "Active") != Some(exp) {
            apply_grayscale_filter(exp == 1);
            changed = true;
        }
    }
    if cfg.switch_wallpaper {
        let wp_key = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Wallpapers";
        let drifted = match slot.mode {
            WallpaperMode::Picture => {
                let (exp_style, exp_tile) = position_registry_pair(slot.position);
                let cur_style = query_reg_sz(r"Control Panel\Desktop", "WallpaperStyle");
                let cur_tile = query_reg_sz(r"Control Panel\Desktop", "TileWallpaper");
                let cur_bg = query_reg_dword(wp_key, "BackgroundType");
                let cur_path = wallpaper::read_current_desktop_wallpaper();
                let path_mismatch = !slot.path.is_empty()
                    && Path::new(&slot.path).exists()
                    && !cfg.per_monitor_wallpapers
                    && !cur_path.eq_ignore_ascii_case(&slot.path)
                    && !cur_path.to_ascii_lowercase().ends_with("transcodedwallpaper");
                cur_bg != Some(0)
                    || cur_style.as_deref() != Some(exp_style)
                    || cur_tile.as_deref() != Some(exp_tile)
                    || path_mismatch
            }
            WallpaperMode::SolidColor => {
                let cur_bg = query_reg_dword(wp_key, "BackgroundType");
                let exp_rgb = parse_hex_rgb(&slot.solid_color)
                    .map(|(r, g, b)| format!("{r} {g} {b}"));
                let cur_rgb = query_reg_sz(r"Control Panel\Colors", "Background");
                cur_bg != Some(1) || (exp_rgb.is_some() && cur_rgb != exp_rgb)
            }
            WallpaperMode::Spotlight => query_reg_dword(wp_key, "BackgroundType") != Some(3),
        };
        if drifted {
            let _span =
                tracing::info_span!(target: "ocasum::daemon::theme", "apply_wallpaper").entered();
            wallpaper::apply_wallpaper_for_mode(mode, cfg, slot);
            changed = true;
        }
    }
    if cfg.switch_cursors {
        let scheme = match mode {
            ThemeMode::Light => &cfg.light_cursor_scheme,
            ThemeMode::Dark => &cfg.dark_cursor_scheme,
        };
        if !scheme.is_empty()
            && query_reg_sz(r"Control Panel\Cursors", "").as_deref() != Some(scheme.as_str())
        {
            let _span =
                tracing::info_span!(target: "ocasum::daemon::theme", "apply_cursors").entered();
            apply_cursor_scheme(scheme);
            changed = true;
        }
    }
    if changed {
        tracing::info!(mode = mode.as_str(), "reconciled drifted Windows theme settings");
        broadcast_theme_change();
    }
    (changed, defer_taskbar)
}
