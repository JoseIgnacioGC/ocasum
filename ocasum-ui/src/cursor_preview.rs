use crate::tokens::colors;
use ocasum_core::config::app_data_dir;
use ocasum_core::win32::{query_cursor_scheme_paths, to_wide};
use std::collections::hash_map::DefaultHasher;
use std::ffi::c_void;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::ptr::null_mut;

type Hdc = *mut c_void;
type Hbitmap = *mut c_void;
type Hcursor = *mut c_void;
type Hgdiobj = *mut c_void;

const IMAGE_CURSOR: u32 = 2;
const LR_LOADFROMFILE: u32 = 0x0010;
const DI_NORMAL: u32 = 0x0003;
const BI_RGB: u32 = 0;
const DIB_RGB_COLORS: u32 = 0;

#[repr(C)]
struct BitmapInfoHeader {
    bi_size: u32,
    bi_width: i32,
    bi_height: i32,
    bi_planes: u16,
    bi_bit_count: u16,
    bi_compression: u32,
    bi_size_image: u32,
    bi_x_pels_per_meter: i32,
    bi_y_pels_per_meter: i32,
    bi_clr_used: u32,
    bi_clr_important: u32,
}

#[repr(C)]
struct BitmapInfo {
    bmi_header: BitmapInfoHeader,
    bmi_colors: [u32; 1],
}

unsafe extern "system" {
    fn CreateCompatibleDC(hdc: Hdc) -> Hdc;
    fn DeleteDC(hdc: Hdc) -> i32;
    fn CreateDIBSection(
        hdc: Hdc,
        pbmi: *const BitmapInfo,
        usage: u32,
        ppv_bits: *mut *mut c_void,
        h_section: *mut c_void,
        offset: u32,
    ) -> Hbitmap;
    fn SelectObject(hdc: Hdc, h: Hgdiobj) -> Hgdiobj;
    fn DeleteObject(ho: Hgdiobj) -> i32;
    fn LoadImageW(
        h_inst: *mut c_void,
        name: *const u16,
        img_type: u32,
        cx: i32,
        cy: i32,
        fu_load: u32,
    ) -> Hcursor;
    fn LoadCursorFromFileW(lp_file_name: *const u16) -> Hcursor;
    fn DrawIconEx(
        hdc: Hdc,
        x_left: i32,
        y_top: i32,
        h_icon: Hcursor,
        cx_width: i32,
        cy_height: i32,
        istep_if_ani_cur: u32,
        hbr_flicker_free_draw: *mut c_void,
        di_flags: u32,
    ) -> i32;
    fn DestroyCursor(h_cursor: Hcursor) -> i32;
}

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
    let mut h = DefaultHasher::new();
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

fn load_cursor(path: &str, size: i32) -> Hcursor {
    if path.is_empty() || !std::path::Path::new(path).exists() {
        return null_mut();
    }
    let wide = to_wide(path);
    let mut h = unsafe { LoadImageW(null_mut(), wide.as_ptr(), IMAGE_CURSOR, size, size, LR_LOADFROMFILE) };
    if h.is_null() {
        h = unsafe { LoadCursorFromFileW(wide.as_ptr()) };
    }
    h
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

    let bmi = BitmapInfo {
        bmi_header: BitmapInfoHeader {
            bi_size: std::mem::size_of::<BitmapInfoHeader>() as u32,
            bi_width: width,
            bi_height: -height,
            bi_planes: 1,
            bi_bit_count: 32,
            bi_compression: BI_RGB,
            bi_size_image: 0,
            bi_x_pels_per_meter: 0,
            bi_y_pels_per_meter: 0,
            bi_clr_used: 0,
            bi_clr_important: 0,
        },
        bmi_colors: [0],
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
    for (src, dst) in slice
        .as_chunks::<4>()
        .0
        .iter()
        .zip(out.as_chunks_mut::<4>().0.iter_mut())
    {
        let b = src[0];
        let g = src[1];
        let r = src[2];
        let a = if bg_rgba.is_some() {
            255
        } else if src[3] != 0 {
            src[3]
        } else if r != 0 || g != 0 || b != 0 {
            255
        } else {
            0
        };
        dst[0] = r;
        dst[1] = g;
        dst[2] = b;
        dst[3] = a;
    }

    unsafe {
        SelectObject(hdc, old);
        DeleteObject(hbm);
        DeleteDC(hdc);
    }

    if drew_any { Some(out) } else { None }
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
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
    let fp = scheme_fingerprint(&all);
    let (tag, bg) = if light {
        ("strip_l", Some(colors::CURSOR_BG_LIGHT))
    } else {
        ("strip_d", Some(colors::CURSOR_BG_DARK))
    };
    ensure_rendered(
        scheme_name,
        tag,
        &chosen,
        PreviewLayout {
            width: 260,
            height: 68,
            draw_size: 36,
            gap: 22,
        },
        bg,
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
