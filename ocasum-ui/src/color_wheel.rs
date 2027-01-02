use crate::tokens::{colors, sizes};
use gpui::{
    Bounds, Context, ElementId, Image, ImageFormat, ImageSource, MouseButton, MouseDownEvent,
    MouseMoveEvent, Pixels, SharedString, Window, canvas, div, img, prelude::*, px, rgb,
};
use std::cell::Cell;
use std::f32::consts::{PI, TAU};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragTarget {
    HueRing,
    SvSquare,
}

#[derive(Debug, Clone, Copy)]
pub struct Hsv {
    pub h: f32,
    pub s: f32,
    pub v: f32,
}

impl Hsv {
    pub fn from_hex(hex: &str) -> Self {
        let raw = u32::from_str_radix(hex.trim().trim_start_matches('#'), 16)
            .unwrap_or(colors::FALLBACK_ACCENT);
        let r = ((raw >> 16) & 0xFF) as f32 / 255.0;
        let g = ((raw >> 8) & 0xFF) as f32 / 255.0;
        let b = (raw & 0xFF) as f32 / 255.0;
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let d = max - min;

        let h = if d <= 1e-6 {
            0.0
        } else if (max - r).abs() <= 1e-6 {
            60.0 * (((g - b) / d).rem_euclid(6.0))
        } else if (max - g).abs() <= 1e-6 {
            60.0 * (((b - r) / d) + 2.0)
        } else {
            60.0 * (((r - g) / d) + 4.0)
        };
        let s = if max <= 1e-6 { 0.0 } else { d / max };
        Self { h, s, v: max }
    }

    pub fn to_rgb_u8(self) -> (u8, u8, u8) {
        let h = self.h.rem_euclid(360.0);
        let s = self.s.clamp(0.0, 1.0);
        let v = self.v.clamp(0.0, 1.0);
        let c = v * s;
        let x = c * (1.0 - (((h / 60.0).rem_euclid(2.0)) - 1.0).abs());
        let m = v - c;
        let (r1, g1, b1) = if h < 60.0 {
            (c, x, 0.0)
        } else if h < 120.0 {
            (x, c, 0.0)
        } else if h < 180.0 {
            (0.0, c, x)
        } else if h < 240.0 {
            (0.0, x, c)
        } else if h < 300.0 {
            (x, 0.0, c)
        } else {
            (c, 0.0, x)
        };
        (
            ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
            ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
            ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        )
    }

    pub fn to_u32(self) -> u32 {
        let (r, g, b) = self.to_rgb_u8();
        ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
    }

    pub fn to_hex(self) -> String {
        let (r, g, b) = self.to_rgb_u8();
        format!("#{r:02X}{g:02X}{b:02X}")
    }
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

fn hue_ring_image() -> Arc<Image> {
    static RING: OnceLock<Arc<Image>> = OnceLock::new();
    RING.get_or_init(|| {
        let dim = sizes::WHEEL_PX;
        let half = dim as f32 * 0.5;
        let outer = half - 1.5;
        let ring_px = (sizes::WHEEL_RING_THICKNESS / sizes::WHEEL_SIZE) * dim as f32;
        let inner = outer - ring_px;
        let mut rgba = vec![0u8; (dim * dim * 4) as usize];

        for y in 0..dim {
            for x in 0..dim {
                let dx = (x as f32 + 0.5) - half;
                let dy = (y as f32 + 0.5) - half;
                let dist = (dx * dx + dy * dy).sqrt();
                let outer_cov = (outer + 0.75 - dist).clamp(0.0, 1.0);
                let inner_cov = (dist - (inner - 0.75)).clamp(0.0, 1.0);
                let alpha = (outer_cov.min(inner_cov) * 255.0).round() as u8;
                if alpha == 0 {
                    continue;
                }
                let angle = dy.atan2(dx).rem_euclid(TAU);
                let hue = angle * 360.0 / TAU;
                let (r, g, b) = Hsv {
                    h: hue,
                    s: 1.0,
                    v: 1.0,
                }
                .to_rgb_u8();
                let idx = ((y * dim + x) * 4) as usize;
                rgba[idx] = r;
                rgba[idx + 1] = g;
                rgba[idx + 2] = b;
                rgba[idx + 3] = alpha;
            }
        }

        Arc::new(Image::from_bytes(ImageFormat::Png, encode_rgba_png(&rgba, dim, dim)))
    })
    .clone()
}

#[multiversion::multiversion(targets("x86_64+avx2", "x86_64+sse4.2", "x86_64+sse2"))]
fn fill_sv_square_rgba(rgba: &mut [u8], dim: u32, hue: f32) {
    let denom = (dim - 1) as f32;
    let h = hue.rem_euclid(360.0);
    let sector = h / 60.0;
    let sector_idx = sector as u32;
    let f = sector - sector_idx as f32;
    let (r_base, g_base, b_base) = match sector_idx {
        0 => (1.0, f, 0.0),
        1 => (1.0 - f, 1.0, 0.0),
        2 => (0.0, 1.0, f),
        3 => (0.0, 1.0 - f, 1.0),
        4 => (f, 0.0, 1.0),
        _ => (1.0, 0.0, 1.0 - f),
    };
    for y in 0..dim {
        let v = 1.0 - (y as f32 / denom);
        let v255 = v * 255.0;
        let row_off = (y * dim * 4) as usize;
        for x in 0..dim {
            let s = x as f32 / denom;
            let inv_s = 1.0 - s;
            let idx = row_off + (x * 4) as usize;
            rgba[idx] = ((inv_s + s * r_base) * v255).round().clamp(0.0, 255.0) as u8;
            rgba[idx + 1] = ((inv_s + s * g_base) * v255).round().clamp(0.0, 255.0) as u8;
            rgba[idx + 2] = ((inv_s + s * b_base) * v255).round().clamp(0.0, 255.0) as u8;
            rgba[idx + 3] = 255;
        }
    }
}

pub fn sv_square_image(hue: f32) -> Arc<Image> {
    let dim = sizes::WHEEL_SV_PX;
    let mut rgba = vec![0u8; (dim * dim * 4) as usize];
    fill_sv_square_rgba(&mut rgba, dim, hue);
    Arc::new(Image::from_bytes(ImageFormat::Png, encode_rgba_png(&rgba, dim, dim)))
}

pub struct WheelPickerState {
    pub hsv: Hsv,
    pub sv_hue_cached: i32,
    pub sv_img: Arc<Image>,
    pub dragging: Option<DragTarget>,
    pub bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl WheelPickerState {
    pub fn new(hex: &str) -> Self {
        let hsv = Hsv::from_hex(hex);
        let h_int = hsv.h.round().rem_euclid(360.0) as i32;
        Self {
            hsv,
            sv_hue_cached: h_int,
            sv_img: sv_square_image(h_int as f32),
            dragging: None,
            bounds: Rc::new(Cell::new(None)),
        }
    }

    pub fn sync_from_hex(&mut self, hex: &str) {
        let next = Hsv::from_hex(hex);
        let cur_hex = self.hsv.to_hex();
        if !cur_hex.eq_ignore_ascii_case(hex.trim()) {
            self.hsv = next;
            self.refresh_sv_if_needed();
        }
    }

    pub fn refresh_sv_if_needed(&mut self) {
        let h_int = self.hsv.h.round().rem_euclid(360.0) as i32;
        if h_int != self.sv_hue_cached {
            self.sv_hue_cached = h_int;
            self.sv_img = sv_square_image(h_int as f32);
        }
    }

    pub fn hit_target(&self, local_x: f32, local_y: f32) -> Option<DragTarget> {
        let half = sizes::WHEEL_SIZE * 0.5;
        let sv_half = sizes::WHEEL_SV_SIZE * 0.5;
        let dx = local_x - half;
        let dy = local_y - half;
        if dx.abs() <= sv_half && dy.abs() <= sv_half {
            return Some(DragTarget::SvSquare);
        }
        let dist = (dx * dx + dy * dy).sqrt();
        let outer = half;
        let inner = half - sizes::WHEEL_RING_THICKNESS - 4.0;
        if dist >= inner && dist <= outer + 4.0 {
            return Some(DragTarget::HueRing);
        }
        None
    }

    pub fn apply_drag(&mut self, target: DragTarget, local_x: f32, local_y: f32) {
        let half = sizes::WHEEL_SIZE * 0.5;
        match target {
            DragTarget::HueRing => {
                let dx = local_x - half;
                let dy = local_y - half;
                if dx.abs() > 0.001 || dy.abs() > 0.001 {
                    let angle = dy.atan2(dx).rem_euclid(TAU);
                    self.hsv.h = angle * 360.0 / TAU;
                    self.refresh_sv_if_needed();
                }
            }
            DragTarget::SvSquare => {
                let origin = half - sizes::WHEEL_SV_SIZE * 0.5;
                let s = ((local_x - origin) / sizes::WHEEL_SV_SIZE).clamp(0.0, 1.0);
                let v = 1.0 - ((local_y - origin) / sizes::WHEEL_SV_SIZE).clamp(0.0, 1.0);
                self.hsv.s = s;
                self.hsv.v = v;
            }
        }
    }
}

pub fn render_hsv_wheel<T: 'static>(
    id: impl Into<ElementId>,
    state: &WheelPickerState,
    border_color: u32,
    cx: &mut Context<T>,
    on_down: impl Fn(&mut T, &MouseDownEvent, &mut Window, &mut Context<T>) + 'static,
    on_move: impl Fn(&mut T, &MouseMoveEvent, &mut Window, &mut Context<T>) + 'static,
    on_release: impl Fn(&mut T, &mut Context<T>) + 'static,
) -> impl IntoElement {
    let size = sizes::WHEEL_SIZE;
    let half = size * 0.5;
    let ring_thickness = sizes::WHEEL_RING_THICKNESS;
    let sv_size = sizes::WHEEL_SV_SIZE;
    let sv_origin = half - sv_size * 0.5;
    let handle_size = sizes::WHEEL_HANDLE_SIZE;
    let handle_half = handle_size * 0.5;

    let ring_radius = half - ring_thickness * 0.5 - 1.0;
    let hue_rad = state.hsv.h * PI / 180.0;
    let hue_hx = half + ring_radius * hue_rad.cos() - handle_half;
    let hue_hy = half + ring_radius * hue_rad.sin() - handle_half;
    let hue_fill = Hsv {
        h: state.hsv.h,
        s: 1.0,
        v: 1.0,
    }
    .to_u32();

    let sv_hx = sv_origin + state.hsv.s * sv_size - handle_half;
    let sv_hy = sv_origin + (1.0 - state.hsv.v) * sv_size - handle_half;
    let cur_fill = state.hsv.to_u32();

    let bounds_slot = state.bounds.clone();
    let ring_img = ImageSource::Image(hue_ring_image());
    let sv_img = ImageSource::Image(state.sv_img.clone());

    let release_cb = Rc::new(on_release);
    let release_up = release_cb.clone();
    let release_out = release_cb;
    let elem_id = id.into();

    div()
        .id(SharedString::from(format!("wheel:{elem_id:?}")))
        .relative()
        .size(px(size))
        .flex_shrink_0()
        .cursor_crosshair()
        .on_mouse_down(MouseButton::Left, cx.listener(on_down))
        .on_mouse_move(cx.listener(on_move))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| release_up(this, cx)),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| release_out(this, cx)),
        )
        .child(
            canvas(
                move |bounds, _, _| {
                    bounds_slot.set(Some(bounds));
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
        .child(img(ring_img).absolute().inset_0().size_full())
        .child(
            div()
                .absolute()
                .left(px(sv_origin))
                .top(px(sv_origin))
                .size(px(sv_size))
                .border_1()
                .border_color(rgb(border_color))
                .overflow_hidden()
                .child(img(sv_img).size_full()),
        )
        .child(
            div()
                .absolute()
                .left(px(hue_hx))
                .top(px(hue_hy))
                .size(px(handle_size))
                .rounded_full()
                .bg(rgb(hue_fill))
                .border_2()
                .border_color(rgb(colors::HANDLE_BORDER))
                .shadow_md(),
        )
        .child(
            div()
                .absolute()
                .left(px(sv_hx))
                .top(px(sv_hy))
                .size(px(handle_size))
                .rounded_full()
                .bg(rgb(cur_fill))
                .border_2()
                .border_color(rgb(colors::HANDLE_BORDER))
                .shadow_md(),
        )
}
