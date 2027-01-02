use foldhash::fast::FixedState;
use ocasum_core::config::app_data_dir;
use ocasum_core::win32::{query_cursor_scheme_paths, to_wide};
use std::ffi::c_void;
use std::fs;
use std::hash::{BuildHasher, Hash, Hasher};
use std::path::PathBuf;
use std::ptr::null_mut;
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, SelectObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DI_NORMAL, DestroyCursor, DrawIconEx, HCURSOR, IMAGE_CURSOR, LR_LOADFROMFILE,
    LoadCursorFromFileW, LoadImageW,
};

fn cache_dir() -> PathBuf {
    app_data_dir().join("cursor_previews")
}

fn sanitize(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect()
}

fn scheme_fingerprint(paths: &[String]) -> String {
    let mut h = FixedState::default().build_hasher();
    for p in paths {
        p.hash(&mut h);
        if let Ok(meta) = fs::metadata(p) {
            meta.len().hash(&mut h);
            if let Ok(modified) = meta.modified() {
                modified.hash(&mut h);
            }
        }
    }
    format!("{:016x}", h.finish())
}

fn load_cursor(path: &str, size: i32) -> HCURSOR {
    if path.is_empty() || !std::path::Path::new(path).exists() {
        return null_mut();
    }
    let wide = to_wide(path);
    // SAFETY: wide is NUL-terminated UTF-16 and requests a cursor file handle.
    let mut h = unsafe {
        LoadImageW(
            null_mut(),
            wide.as_ptr(),
            IMAGE_CURSOR,
            size,
            size,
            LR_LOADFROMFILE,
        )
    };
    if h.is_null() {
        // SAFETY: fallback loader for animated/legacy cursor files.
        h = unsafe { LoadCursorFromFileW(wide.as_ptr()) };
    }
    h
}

#[multiversion::multiversion(targets("x86_64+avx2", "x86_64+sse4.2", "x86_64+sse2"))]
fn convert_bgra_to_rgba(src: &[u8], dst: &mut [u8], force_opaque: bool) {
    for (s, d) in src
        .as_chunks::<4>()
        .0
        .iter()
        .zip(dst.as_chunks_mut::<4>().0.iter_mut())
    {
        let b = s[0];
        let g = s[1];
        let r = s[2];
        let a = if force_opaque {
            255
        } else if s[3] != 0 {
            s[3]
        } else if r != 0 || g != 0 || b != 0 {
            255
        } else {
            0
        };
        d[0] = r;
        d[1] = g;
        d[2] = b;
        d[3] = a;
    }
}

fn render_cursors_rgba(
    cursor_paths: &[&str],
    width: i32,
    height: i32,
    draw_size: i32,
    gap: i32,
    bg_rgba: Option<(u8, u8, u8, u8)>,
) -> Option<Vec<u8>> {
    let hdc = unsafe { CreateCompatibleDC(null_mut()) };
    if hdc.is_null() {
        return None;
    }

    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        },
        bmiColors: [unsafe { std::mem::zeroed() }],
    };

    let mut bits: *mut c_void = null_mut();
    let hbm = unsafe { CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0) };
    if hbm.is_null() || bits.is_null() {
        unsafe {
            DeleteDC(hdc);
        }
        return None;
    }

    let old = unsafe { SelectObject(hdc, hbm) };
    let px_count = (width * height) as usize;
    let slice = unsafe { std::slice::from_raw_parts_mut(bits as *mut u8, px_count * 4) };

    let (br, bg, bb, ba) = bg_rgba.unwrap_or((0, 0, 0, 0));
    for chunk in slice.as_chunks_mut::<4>().0 {
        chunk[0] = bb;
        chunk[1] = bg;
        chunk[2] = br;
        chunk[3] = ba;
    }

    let count = cursor_paths.len() as i32;
    let total_w = count * draw_size + (count.saturating_sub(1)) * gap;
    let mut x = (width - total_w) / 2;
    let y = (height - draw_size) / 2;
    let mut drew_any = false;

    for p in cursor_paths {
        let hcur = load_cursor(p, draw_size);
        if !hcur.is_null() {
            unsafe {
                DrawIconEx(hdc, x, y, hcur, draw_size, draw_size, 0, null_mut(), DI_NORMAL);
                DestroyCursor(hcur);
            }
            drew_any = true;
        }
        x += draw_size + gap;
    }

    let mut out = vec![0u8; px_count * 4];
    convert_bgra_to_rgba(slice, &mut out, bg_rgba.is_some());

    unsafe {
        SelectObject(hdc, old);
        DeleteObject(hbm);
        DeleteDC(hdc);
    }

    if drew_any { Some(out) } else { None }
}

const CRC32_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut j = 0;
        while j < 8 {
            c = if (c & 1) != 0 {
                (c >> 1) ^ 0xEDB8_8320
            } else {
                c >> 1
            };
            j += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
};

fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in data {
        crc = (crc >> 8) ^ CRC32_TABLE[((crc ^ b as u32) & 0xFF) as usize];
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for &byte in data {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn push_png_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(data);
    let mut crc_buf = Vec::with_capacity(4 + data.len());
    crc_buf.extend_from_slice(chunk_type);
    crc_buf.extend_from_slice(data);
    out.extend_from_slice(&crc32(&crc_buf).to_be_bytes());
}

fn encode_rgba_png(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    let row_bytes = (width * 4) as usize;
    let mut raw = Vec::with_capacity((row_bytes + 1) * height as usize);
    for y in 0..height as usize {
        raw.push(0);
        raw.extend_from_slice(&rgba[y * row_bytes..(y + 1) * row_bytes]);
    }

    let mut zlib = Vec::with_capacity(raw.len() + 6 + (raw.len() / 65535 + 1) * 5);
    zlib.push(0x78);
    zlib.push(0x01);
    let mut offset = 0usize;
    while offset < raw.len() {
        let remain = raw.len() - offset;
        let block_len = remain.min(65535);
        let is_last = if offset + block_len == raw.len() { 1 } else { 0 };
        zlib.push(is_last);
        let len_u16 = block_len as u16;
        zlib.extend_from_slice(&len_u16.to_le_bytes());
        zlib.extend_from_slice(&(!len_u16).to_le_bytes());
        zlib.extend_from_slice(&raw[offset..offset + block_len]);
        offset += block_len;
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut png = Vec::with_capacity(zlib.len() + 64);
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.push(8);
    ihdr.push(6);
    ihdr.push(0);
    ihdr.push(0);
    ihdr.push(0);
    push_png_chunk(&mut png, b"IHDR", &ihdr);
    push_png_chunk(&mut png, b"IDAT", &zlib);
    push_png_chunk(&mut png, b"IEND", &[]);
    png
}

struct PreviewLayout {
    width: i32,
    height: i32,
    draw_size: i32,
    gap: i32,
}

fn ensure_rendered(
    scheme_name: &str,
    tag: &str,
    paths: &[&str],
    layout: PreviewLayout,
    bg_rgba: Option<(u8, u8, u8, u8)>,
    fp: &str,
) -> Option<PathBuf> {
    let dir = cache_dir();
    let _ = fs::create_dir_all(&dir);
    let safe = sanitize(scheme_name);
    let path = dir.join(format!("{safe}_{tag}_{fp}.png"));
    if path.exists() {
        return Some(path);
    }
    let rgba = render_cursors_rgba(
        paths,
        layout.width,
        layout.height,
        layout.draw_size,
        layout.gap,
        bg_rgba,
    )?;
    let png = encode_rgba_png(&rgba, layout.width as u32, layout.height as u32);
    if fs::write(&path, png).is_ok() {
        Some(path)
    } else {
        None
    }
}

pub fn cursor_strip_preview(scheme_name: &str, light: bool) -> Option<PathBuf> {
    let all = query_cursor_scheme_paths(scheme_name);
    if all.is_empty() {
        return None;
    }
    let arrow = all.first().map(String::as_str).unwrap_or("");
    let wait = all.get(3).map(String::as_str).unwrap_or("");
    let ibeam = all.get(5).map(String::as_str).unwrap_or("");
    let hand = all.get(14).map(String::as_str).unwrap_or("");
    let chosen: Vec<&str> = [arrow, hand, ibeam, wait]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect();
    if chosen.is_empty() {
        return None;
    }
    let _ = light;
    let fp = scheme_fingerprint(&all);
    ensure_rendered(
        scheme_name,
        "strip_alpha",
        &chosen,
        PreviewLayout {
            width: 260,
            height: 68,
            draw_size: 36,
            gap: 22,
        },
        None,
        &fp,
    )
}

pub fn cursor_arrow_preview(scheme_name: &str) -> Option<PathBuf> {
    let all = query_cursor_scheme_paths(scheme_name);
    let arrow = all.first().map(String::as_str).unwrap_or("");
    if arrow.is_empty() {
        return None;
    }
    let fp = scheme_fingerprint(&all[..1]);
    ensure_rendered(
        scheme_name,
        "arrow",
        &[arrow],
        PreviewLayout {
            width: 32,
            height: 32,
            draw_size: 26,
            gap: 0,
        },
        None,
        &fp,
    )
}
