use crate::error::{CoreResult, OcasumError};
use std::env;
use std::ffi::c_void;
use std::fs;
use std::path::Path;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Globalization::{GetLocaleInfoEx, LOCALE_ITIME};
use windows_sys::Win32::Graphics::Gdi::{
    BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits,
    GetObjectW, ReleaseDC,
};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_BINARY, REG_DWORD, REG_SZ, RegCloseKey,
    RegCreateKeyW, RegDeleteValueW, RegEnumValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows_sys::Win32::UI::Shell::ExtractIconExW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, GetIconInfo, HICON, HWND_BROADCAST, ICONINFO, SMTO_ABORTIFHUNG,
    SendMessageTimeoutW, WM_SETTINGCHANGE,
};

pub fn system_uses_24h_time() -> bool {
    let mut buf = [0u16; 8];
    // SAFETY: null lp_locale_name queries LOCALE_NAME_USER_DEFAULT; buf holds 8 UTF-16 code units.
    let n = unsafe { GetLocaleInfoEx(null(), LOCALE_ITIME, buf.as_mut_ptr(), buf.len() as i32) };
    if n <= 1 {
        return true;
    }
    let s = String::from_utf16_lossy(&buf[..(n as usize - 1)]);
    s.trim() != "0"
}

pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn current_windows_is_light() -> bool {
    query_reg_dword(
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "AppsUseLightTheme",
    ) == Some(1)
}

pub fn query_reg_dword(subkey: &str, name: &str) -> Option<u32> {
    let subkey_w = to_wide(subkey);
    let name_w = to_wide(name);
    let mut hkey = null_mut();
    if unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey_w.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    } != 0
    {
        return None;
    }
    let mut val: u32 = 0;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    let mut reg_type: u32 = 0;
    let q = unsafe {
        RegQueryValueExW(
            hkey,
            name_w.as_ptr(),
            null_mut(),
            &mut reg_type,
            &mut val as *mut u32 as *mut u8,
            &mut size,
        )
    };
    unsafe {
        RegCloseKey(hkey);
    }
    if q == 0 { Some(val) } else { None }
}

pub fn query_reg_sz(subkey: &str, name: &str) -> Option<String> {
    let subkey_w = to_wide(subkey);
    let name_w = to_wide(name);
    let mut hkey = null_mut();
    if unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey_w.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    } != 0
    {
        return None;
    }
    let mut size: u32 = 0;
    let mut reg_type: u32 = 0;
    let q1 = unsafe {
        RegQueryValueExW(
            hkey,
            name_w.as_ptr(),
            null_mut(),
            &mut reg_type,
            null_mut(),
            &mut size,
        )
    };
    if q1 != 0 || size < 2 {
        unsafe {
            RegCloseKey(hkey);
        }
        return None;
    }
    let mut buf = vec![0u16; (size as usize).div_ceil(2)];
    let q2 = unsafe {
        RegQueryValueExW(
            hkey,
            name_w.as_ptr(),
            null_mut(),
            &mut reg_type,
            buf.as_mut_ptr() as *mut u8,
            &mut size,
        )
    };
    unsafe {
        RegCloseKey(hkey);
    }
    if q2 != 0 {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..end]))
}

pub fn query_reg_binary(subkey: &str, name: &str) -> Option<Vec<u8>> {
    let subkey_w = to_wide(subkey);
    let name_w = to_wide(name);
    let mut hkey = null_mut();
    if unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey_w.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    } != 0
    {
        return None;
    }
    let mut size: u32 = 0;
    let mut reg_type: u32 = 0;
    let q1 = unsafe {
        RegQueryValueExW(
            hkey,
            name_w.as_ptr(),
            null_mut(),
            &mut reg_type,
            null_mut(),
            &mut size,
        )
    };
    if q1 != 0 || size == 0 {
        unsafe {
            RegCloseKey(hkey);
        }
        return None;
    }
    let mut buf = vec![0u8; size as usize];
    let q2 = unsafe {
        RegQueryValueExW(
            hkey,
            name_w.as_ptr(),
            null_mut(),
            &mut reg_type,
            buf.as_mut_ptr(),
            &mut size,
        )
    };
    unsafe {
        RegCloseKey(hkey);
    }
    if q2 != 0 {
        return None;
    }
    buf.truncate(size as usize);
    Some(buf)
}

pub fn set_reg_dword(subkey: &str, name: &str, val: u32) -> CoreResult<()> {
    let subkey_w = to_wide(subkey);
    let name_w = to_wide(name);
    let mut hkey = null_mut();
    let open_code = unsafe { RegCreateKeyW(HKEY_CURRENT_USER, subkey_w.as_ptr(), &mut hkey) };
    if open_code != 0 {
        return Err(OcasumError::Registry {
            op: "create_key",
            key: subkey.to_string(),
            code: open_code,
        });
    }
    let write_code = unsafe {
        RegSetValueExW(
            hkey,
            name_w.as_ptr(),
            0,
            REG_DWORD,
            &val as *const u32 as *const u8,
            std::mem::size_of::<u32>() as u32,
        )
    };
    unsafe {
        RegCloseKey(hkey);
    }
    if write_code != 0 {
        return Err(OcasumError::Registry {
            op: "set_dword",
            key: format!("{subkey}\\{name}"),
            code: write_code,
        });
    }
    Ok(())
}

pub fn set_reg_binary(subkey: &str, name: &str, data: &[u8]) -> CoreResult<()> {
    let subkey_w = to_wide(subkey);
    let name_w = to_wide(name);
    let mut hkey = null_mut();
    // SAFETY: subkey_w is NUL-terminated UTF-16 and hkey is a valid stack output pointer.
    let open_code = unsafe { RegCreateKeyW(HKEY_CURRENT_USER, subkey_w.as_ptr(), &mut hkey) };
    if open_code != 0 {
        return Err(OcasumError::Registry {
            op: "create_key",
            key: subkey.to_string(),
            code: open_code,
        });
    }
    // SAFETY: hkey is open and data slice remains valid for the synchronous write.
    let write_code = unsafe {
        RegSetValueExW(
            hkey,
            name_w.as_ptr(),
            0,
            REG_BINARY,
            data.as_ptr(),
            data.len() as u32,
        )
    };
    // SAFETY: hkey was created successfully above.
    unsafe {
        RegCloseKey(hkey);
    }
    if write_code != 0 {
        return Err(OcasumError::Registry {
            op: "set_binary",
            key: format!("{subkey}\\{name}"),
            code: write_code,
        });
    }
    Ok(())
}

pub fn set_reg_sz(subkey: &str, name: Option<&str>, val: &str) -> CoreResult<()> {
    let subkey_w = to_wide(subkey);
    let name_w = name.map(to_wide);
    let data_w = to_wide(val);
    let mut hkey = null_mut();
    let open_code = unsafe { RegCreateKeyW(HKEY_CURRENT_USER, subkey_w.as_ptr(), &mut hkey) };
    if open_code != 0 {
        return Err(OcasumError::Registry {
            op: "create_key",
            key: subkey.to_string(),
            code: open_code,
        });
    }
    let name_ptr = match &name_w {
        Some(v) => v.as_ptr(),
        None => null(),
    };
    let write_code = unsafe {
        RegSetValueExW(
            hkey,
            name_ptr,
            0,
            REG_SZ,
            data_w.as_ptr() as *const u8,
            (data_w.len() * 2) as u32,
        )
    };
    unsafe {
        RegCloseKey(hkey);
    }
    if write_code != 0 {
        return Err(OcasumError::Registry {
            op: "set_sz",
            key: format!("{subkey}\\{}", name.unwrap_or("(default)")),
            code: write_code,
        });
    }
    Ok(())
}

pub fn delete_reg_value(subkey: &str, value_name: &str) -> CoreResult<()> {
    let subkey_w = to_wide(subkey);
    let name_w = to_wide(value_name);
    let mut hkey = null_mut();
    let open_code = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey_w.as_ptr(),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        )
    };
    if open_code != 0 {
        return Ok(());
    }
    unsafe {
        RegDeleteValueW(hkey, name_w.as_ptr());
        RegCloseKey(hkey);
    }
    Ok(())
}

pub fn has_hkcu_run_entry(value_name: &str) -> bool {
    let subkey = to_wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
    let name_w = to_wide(value_name);
    let mut hkey = null_mut();
    if unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    } != 0
    {
        return false;
    }
    let mut reg_type: u32 = 0;
    let mut size: u32 = 0;
    let ok = unsafe {
        RegQueryValueExW(
            hkey,
            name_w.as_ptr(),
            null_mut(),
            &mut reg_type,
            null_mut(),
            &mut size,
        )
    };
    unsafe {
        RegCloseKey(hkey);
    }
    ok == 0
}

pub fn sync_daemon_autostart(enabled: bool, daemon_exe: Option<&Path>) -> CoreResult<()> {
    let subkey = r"Software\Microsoft\Windows\CurrentVersion\Run";
    let value_name = "OcasumDaemon";
    if enabled {
        let exe_path = match daemon_exe {
            Some(p) => p.to_path_buf(),
            None => env::current_exe().map_err(|source| OcasumError::IoRead {
                path: String::from("current_exe"),
                source,
            })?,
        };
        let cmd = format!("\"{}\"", exe_path.to_string_lossy());
        set_reg_sz(subkey, Some(value_name), &cmd)
    } else {
        delete_reg_value(subkey, value_name)
    }
}

pub fn broadcast_setting_change(area: &str) {
    let param = to_wide(area);
    let mut res: usize = 0;
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            param.as_ptr() as isize,
            SMTO_ABORTIFHUNG,
            250,
            &mut res,
        );
    }
}

pub fn list_cursor_schemes() -> Vec<String> {
    let subkey_w = to_wide(r"Control Panel\Cursors\Schemes");
    let mut hkey = null_mut();
    if unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey_w.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    } != 0
    {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut index = 0u32;
    loop {
        let mut name_buf = [0u16; 256];
        let mut name_len = name_buf.len() as u32;
        let status = unsafe {
            RegEnumValueW(
                hkey,
                index,
                name_buf.as_mut_ptr(),
                &mut name_len,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        if status != 0 {
            break;
        }
        let s = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        if !s.trim().is_empty() {
            out.push(s);
        }
        index += 1;
    }
    unsafe {
        RegCloseKey(hkey);
    }
    out.sort();
    out
}

pub fn query_cursor_scheme_paths(scheme_name: &str) -> Vec<String> {
    if scheme_name.trim().is_empty() {
        return Vec::new();
    }
    let Some(raw) = query_reg_sz(r"Control Panel\Cursors\Schemes", scheme_name) else {
        return Vec::new();
    };
    raw.split(',').map(expand_env_vars).collect()
}

pub fn expand_env_vars(input: &str) -> String {
    let mut out = String::new();
    let mut rest = input.trim();
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        if let Some(end) = after.find('%') {
            let var_name = &after[..end];
            if let Ok(val) = env::var(var_name) {
                out.push_str(&val);
            } else {
                out.push('%');
                out.push_str(var_name);
                out.push('%');
            }
            rest = &after[end + 1..];
        } else {
            out.push_str(&rest[start..]);
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out
}

pub fn extract_exe_icon_bmp(exe_or_ico_path: &Path, out_bmp_path: &Path) -> CoreResult<bool> {
    if !exe_or_ico_path.exists() {
        return Ok(false);
    }
    let path_w = to_wide(&exe_or_ico_path.to_string_lossy());
    let mut large_icon: HICON = null_mut();
    // SAFETY: path_w is NUL-terminated UTF-16 and large_icon is a valid output pointer.
    let count = unsafe { ExtractIconExW(path_w.as_ptr(), 0, &mut large_icon, null_mut(), 1) };
    if count == 0 || large_icon.is_null() {
        return Ok(false);
    }

    // SAFETY: ICONINFO is plain-old-data with valid zeroed state before GetIconInfo fills it.
    let mut info: ICONINFO = unsafe { std::mem::zeroed() };
    // SAFETY: large_icon is a valid HICON returned by ExtractIconExW.
    let got_info = unsafe { GetIconInfo(large_icon, &mut info) };
    if got_info == 0 {
        // SAFETY: balances ExtractIconExW above.
        unsafe {
            DestroyIcon(large_icon);
        }
        return Ok(false);
    }

    let hbm = if !info.hbmColor.is_null() {
        info.hbmColor
    } else {
        info.hbmMask
    };

    let result = (|| -> CoreResult<bool> {
        if hbm.is_null() {
            return Ok(false);
        }
        // SAFETY: BITMAP is plain-old-data filled by GetObjectW.
        let mut bmp: BITMAP = unsafe { std::mem::zeroed() };
        // SAFETY: hbm is a valid HBITMAP owned by info until DeleteObject below.
        let bytes_got = unsafe {
            GetObjectW(
                hbm,
                std::mem::size_of::<BITMAP>() as i32,
                &mut bmp as *mut BITMAP as *mut c_void,
            )
        };
        if bytes_got == 0 || bmp.bmWidth <= 0 || bmp.bmHeight <= 0 {
            return Ok(false);
        }

        let w = bmp.bmWidth;
        let h = bmp.bmHeight;
        let pixel_bytes = (w as usize) * (h as usize) * 4;
        let mut pixels = vec![0u8; pixel_bytes];
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: pixel_bytes as u32,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [unsafe { std::mem::zeroed() }],
        };

        // SAFETY: null HWND acquires the screen DC.
        let hdc = unsafe { GetDC(null_mut()) };
        if hdc.is_null() {
            return Ok(false);
        }
        // SAFETY: pixels buffer matches bi.bmiHeader dimensions and bit count.
        let lines = unsafe {
            GetDIBits(
                hdc,
                hbm,
                0,
                h as u32,
                pixels.as_mut_ptr() as *mut c_void,
                &mut bi,
                DIB_RGB_COLORS,
            )
        };
        // SAFETY: balances GetDC(null_mut()) above.
        unsafe {
            ReleaseDC(null_mut(), hdc);
        }
        if lines == 0 {
            return Ok(false);
        }

        if let Some(parent) = out_bmp_path.parent() {
            fs::create_dir_all(parent).map_err(|source| OcasumError::IoRead {
                path: parent.to_string_lossy().to_string(),
                source,
            })?;
        }
        let file_size = 14u32 + 40u32 + (pixel_bytes as u32);
        let mut bmp_file = Vec::with_capacity(file_size as usize);
        bmp_file.extend_from_slice(b"BM");
        bmp_file.extend_from_slice(&file_size.to_le_bytes());
        bmp_file.extend_from_slice(&0u16.to_le_bytes());
        bmp_file.extend_from_slice(&0u16.to_le_bytes());
        bmp_file.extend_from_slice(&54u32.to_le_bytes());
        bmp_file.extend_from_slice(&40u32.to_le_bytes());
        bmp_file.extend_from_slice(&w.to_le_bytes());
        bmp_file.extend_from_slice(&h.to_le_bytes());
        bmp_file.extend_from_slice(&1u16.to_le_bytes());
        bmp_file.extend_from_slice(&32u16.to_le_bytes());
        bmp_file.extend_from_slice(&0u32.to_le_bytes());
        bmp_file.extend_from_slice(&(pixel_bytes as u32).to_le_bytes());
        bmp_file.extend_from_slice(&0i32.to_le_bytes());
        bmp_file.extend_from_slice(&0i32.to_le_bytes());
        bmp_file.extend_from_slice(&0u32.to_le_bytes());
        bmp_file.extend_from_slice(&0u32.to_le_bytes());
        bmp_file.extend_from_slice(&pixels);
        fs::write(out_bmp_path, bmp_file).map_err(|e| OcasumError::IoWrite {
            path: out_bmp_path.to_string_lossy().to_string(),
            reason: e.to_string(),
        })?;
        Ok(true)
    })();

    // SAFETY: releases the GDI bitmaps created by GetIconInfo and icon from ExtractIconExW.
    unsafe {
        if !info.hbmMask.is_null() {
            DeleteObject(info.hbmMask);
        }
        if !info.hbmColor.is_null() {
            DeleteObject(info.hbmColor);
        }
        DestroyIcon(large_icon);
    }

    result
}

pub fn current_user_sid_string() -> Option<String> {
    use windows_sys::Win32::Foundation::{CloseHandle, LocalFree};
    use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows_sys::Win32::Security::{
        GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    let mut token = null_mut();
    // SAFETY: GetCurrentProcess returns a pseudo-handle that does not need closing; token is valid on success.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return None;
    }
    let mut needed: u32 = 0;
    // SAFETY: First call queries required buffer size with null pointer and zero length.
    unsafe {
        GetTokenInformation(token, TokenUser, null_mut(), 0, &mut needed);
    }
    if needed == 0 {
        // SAFETY: token was successfully opened above.
        unsafe {
            CloseHandle(token);
        }
        return None;
    }
    let mut buf = vec![0u8; needed as usize];
    // SAFETY: buf is allocated with at least `needed` bytes and properly lives for the call.
    let ok = unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            buf.as_mut_ptr() as *mut c_void,
            needed,
            &mut needed,
        )
    };
    // SAFETY: token is no longer needed after GetTokenInformation.
    unsafe {
        CloseHandle(token);
    }
    if ok == 0 || buf.len() < std::mem::size_of::<TOKEN_USER>() {
        return None;
    }
    // SAFETY: Windows writes a valid TOKEN_USER header at the start of buf when ok != 0.
    let user = unsafe { std::ptr::read_unaligned(buf.as_ptr() as *const TOKEN_USER) };
    let mut sid_str_ptr: *mut u16 = null_mut();
    // SAFETY: user.User.Sid points into buf which remains alive until after copying the string.
    if unsafe { ConvertSidToStringSidW(user.User.Sid, &mut sid_str_ptr) } == 0
        || sid_str_ptr.is_null()
    {
        return None;
    }
    let mut len = 0usize;
    // SAFETY: ConvertSidToStringSidW guarantees a NUL-terminated UTF-16 string.
    unsafe {
        while *sid_str_ptr.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(sid_str_ptr, len);
        let result = String::from_utf16_lossy(slice);
        LocalFree(sid_str_ptr as *mut c_void);
        Some(result)
    }
}
