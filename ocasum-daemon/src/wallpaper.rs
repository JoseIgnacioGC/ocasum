use ocasum_core::config::{Config, ThemeMode, WallpaperMode, WallpaperPosition, WallpaperSlot, parse_hex_rgb};
use ocasum_core::win32::{broadcast_setting_change, set_reg_dword, set_reg_sz, to_wide};
use std::ffi::c_void;
use std::path::Path;
use windows::Win32::Foundation::{COLORREF, S_FALSE, S_OK};
use windows::Win32::System::Com::{
    CLSCTX_ALL, CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::{
    DESKTOP_WALLPAPER_POSITION, DSD_FORWARD, DWPOS_CENTER, DWPOS_FILL, DWPOS_FIT, DWPOS_SPAN,
    DWPOS_STRETCH, DWPOS_TILE, DesktopWallpaper, IDesktopWallpaper,
};
use windows::core::PCWSTR;
use windows_sys::Win32::Graphics::Gdi::COLOR_DESKTOP;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SPI_GETDESKWALLPAPER, SPI_SETDESKWALLPAPER, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE,
    SystemParametersInfoW,
};

pub fn read_current_desktop_wallpaper() -> String {
    let mut buf = [0u16; 512];
    // SAFETY: buf is valid writable memory of 512 UTF-16 code units.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            buf.len() as u32,
            buf.as_mut_ptr() as *mut c_void,
            0,
        )
    };
    if ok == 0 {
        return String::new();
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

pub struct ComApartmentGuard {
    should_uninit: bool,
}

impl ComApartmentGuard {
    pub fn enter() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self {
            should_uninit: hr == S_OK || hr == S_FALSE,
        }
    }
}

impl Drop for ComApartmentGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

fn create_desktop_wallpaper() -> Option<IDesktopWallpaper> {
    unsafe {
        CoCreateInstance(&DesktopWallpaper, None, CLSCTX_LOCAL_SERVER)
            .or_else(|_| CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL))
            .ok()
    }
}

fn get_monitor_ids_from(dw: &IDesktopWallpaper) -> Vec<(String, String)> {
    let Ok(count) = (unsafe { dw.GetMonitorDevicePathCount() }) else {
        return Vec::new();
    };
    let mut result = Vec::with_capacity(count as usize);
    for idx in 0..count {
        if let Ok(pw) = unsafe { dw.GetMonitorDevicePathAt(idx) }
            && !pw.is_null()
        {
            let id = unsafe { pw.to_string().unwrap_or_default() };
            unsafe {
                CoTaskMemFree(Some(pw.as_ptr() as *const c_void));
            }
            if !id.is_empty() {
                result.push((id, format!("Monitor {}", idx + 1)));
            }
        }
    }
    result
}

pub fn enumerate_monitors() -> Vec<(String, String)> {
    let _com = ComApartmentGuard::enter();
    let Some(dw) = create_desktop_wallpaper() else {
        return Vec::new();
    };
    get_monitor_ids_from(&dw)
}

fn wallpaper_position_dw(pos: WallpaperPosition) -> DESKTOP_WALLPAPER_POSITION {
    match pos {
        WallpaperPosition::Fill => DWPOS_FILL,
        WallpaperPosition::Fit => DWPOS_FIT,
        WallpaperPosition::Stretch => DWPOS_STRETCH,
        WallpaperPosition::Tile => DWPOS_TILE,
        WallpaperPosition::Center => DWPOS_CENTER,
        WallpaperPosition::Span => DWPOS_SPAN,
    }
}

fn apply_wallpaper_position(pos: WallpaperPosition) {
    let (style, tile) = match pos {
        WallpaperPosition::Fill => ("10", "0"),
        WallpaperPosition::Fit => ("6", "0"),
        WallpaperPosition::Stretch => ("2", "0"),
        WallpaperPosition::Tile => ("0", "1"),
        WallpaperPosition::Center => ("0", "0"),
        WallpaperPosition::Span => ("22", "0"),
    };
    if let Err(e) = set_reg_sz(r"Control Panel\Desktop", Some("WallpaperStyle"), style) {
        tracing::warn!(error = %e, "failed to write WallpaperStyle");
    }
    if let Err(e) = set_reg_sz(r"Control Panel\Desktop", Some("TileWallpaper"), tile) {
        tracing::warn!(error = %e, "failed to write TileWallpaper");
    }
}

fn apply_spotlight(dw: Option<&IDesktopWallpaper>) {
    let _ = set_reg_dword(
        r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
        "SubscribedContent-338388Enabled",
        1,
    );
    let _ = set_reg_dword(
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\Wallpapers",
        "BackgroundType",
        3,
    );
    let _ = set_reg_dword(
        r"Software\Microsoft\Windows\CurrentVersion\DesktopSpotlight\Settings",
        "EnabledState",
        1,
    );
    if let Some(wallpaper) = dw {
        // SAFETY: PCWSTR::null() advances the active slideshow on all monitors.
        unsafe {
            let _ = wallpaper.AdvanceSlideshow(PCWSTR::null(), DSD_FORWARD);
        }
    }
    broadcast_setting_change("Desktop");
}

fn apply_solid_color(hex: &str, dw: Option<&IDesktopWallpaper>, monitor_id: Option<&str>) {
    let _ = set_reg_dword(
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\Wallpapers",
        "BackgroundType",
        1,
    );
    let empty_w = to_wide("");
    if let Some(wallpaper) = dw {
        let mon_w = monitor_id.map(to_wide);
        let mon_ptr = mon_w
            .as_ref()
            .map(|v| PCWSTR(v.as_ptr()))
            .unwrap_or(PCWSTR::null());
        unsafe {
            let _ = wallpaper.SetWallpaper(mon_ptr, PCWSTR(empty_w.as_ptr()));
        }
    } else {
        unsafe {
            SystemParametersInfoW(
                SPI_SETDESKWALLPAPER,
                0,
                empty_w.as_ptr() as *mut _,
                SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
            );
        }
    }
    if let Some((r, g, b)) = parse_hex_rgb(hex) {
        let _ = set_reg_sz(
            r"Control Panel\Colors",
            Some("Background"),
            &format!("{r} {g} {b}"),
        );
        let colorref: u32 = (r as u32) | ((g as u32) << 8) | ((b as u32) << 16);
        if let Some(wallpaper) = dw {
            unsafe {
                let _ = wallpaper.SetBackgroundColor(COLORREF(colorref));
            }
        }
        let idx = COLOR_DESKTOP;
        unsafe {
            windows_sys::Win32::Graphics::Gdi::SetSysColors(1, &idx, &colorref);
        }
    }
}

fn apply_single_wallpaper(slot: &WallpaperSlot, dw: Option<&IDesktopWallpaper>) {
    match slot.mode {
        WallpaperMode::Picture => {
            if slot.path.is_empty() || !Path::new(&slot.path).exists() {
                return;
            }
            let _ = set_reg_dword(
                r"Software\Microsoft\Windows\CurrentVersion\Explorer\Wallpapers",
                "BackgroundType",
                0,
            );
            apply_wallpaper_position(slot.position);
            let path_w = to_wide(&slot.path);
            if let Some(wallpaper) = dw {
                unsafe {
                    let _ = wallpaper.SetPosition(wallpaper_position_dw(slot.position));
                    if wallpaper
                        .SetWallpaper(PCWSTR::null(), PCWSTR(path_w.as_ptr()))
                        .is_ok()
                    {
                        return;
                    }
                }
            }
            unsafe {
                SystemParametersInfoW(
                    SPI_SETDESKWALLPAPER,
                    0,
                    path_w.as_ptr() as *mut _,
                    SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
                );
            }
        }
        WallpaperMode::SolidColor => {
            apply_solid_color(&slot.solid_color, dw, None);
        }
        WallpaperMode::Spotlight => {
            apply_spotlight(dw);
        }
    }
}

pub fn apply_wallpaper_for_mode(mode: ThemeMode, cfg: &Config, slot: &WallpaperSlot) {
    let _com = ComApartmentGuard::enter();
    let dw = create_desktop_wallpaper();
    if !cfg.per_monitor_wallpapers {
        apply_single_wallpaper(slot, dw.as_ref());
        return;
    }
    let Some(wallpaper) = dw else {
        apply_single_wallpaper(slot, None);
        return;
    };
    let monitors = get_monitor_ids_from(&wallpaper);
    if monitors.is_empty() {
        apply_single_wallpaper(slot, Some(&wallpaper));
        return;
    }
    unsafe {
        let _ = wallpaper.SetPosition(wallpaper_position_dw(slot.position));
    }
    apply_wallpaper_position(slot.position);
    let mut applied_any = false;
    for (mon_id, _) in &monitors {
        let entry = cfg
            .monitor_wallpapers
            .iter()
            .find(|m| m.monitor_id == *mon_id);
        let override_path = entry.map(|m| match mode {
            ThemeMode::Light => m.light_path.as_str(),
            ThemeMode::Dark => m.dark_path.as_str(),
        });
        if let Some(p) = override_path
            && !p.is_empty()
            && Path::new(p).exists()
        {
            let _ = set_reg_dword(
                r"Software\Microsoft\Windows\CurrentVersion\Explorer\Wallpapers",
                "BackgroundType",
                0,
            );
            let id_w = to_wide(mon_id);
            let path_w = to_wide(p);
            unsafe {
                if wallpaper
                    .SetWallpaper(PCWSTR(id_w.as_ptr()), PCWSTR(path_w.as_ptr()))
                    .is_ok()
                {
                    applied_any = true;
                    continue;
                }
            }
        }
        match slot.mode {
            WallpaperMode::Picture => {
                if !slot.path.is_empty() && Path::new(&slot.path).exists() {
                    let id_w = to_wide(mon_id);
                    let path_w = to_wide(&slot.path);
                    unsafe {
                        let _ = wallpaper
                            .SetWallpaper(PCWSTR(id_w.as_ptr()), PCWSTR(path_w.as_ptr()));
                    }
                    applied_any = true;
                }
            }
            WallpaperMode::SolidColor => {
                apply_solid_color(&slot.solid_color, Some(&wallpaper), Some(mon_id));
                applied_any = true;
            }
            WallpaperMode::Spotlight => {
                apply_spotlight(Some(&wallpaper));
                applied_any = true;
            }
        }
    }
    if !applied_any {
        apply_single_wallpaper(slot, Some(&wallpaper));
    }
}
