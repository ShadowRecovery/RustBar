//! The entrance played backwards. A picture of the window is taken as it closes, and that
//! picture sinks, blurs and fades, so the real window can be hidden or destroyed at once.

use crate::anim::AnimatedFloat;
use std::ffi::c_void;
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{BOOL, COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Dwm::{
    DwmFlush, DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS,
    DWMWA_TRANSITIONS_FORCEDISABLED,
};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
    SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION,
    CAPTUREBLT, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, SRCCOPY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, GetWindowRect, IsIconic, IsWindowVisible,
    PeekMessageW, ShowWindow, UpdateLayeredWindow, MSG, PM_REMOVE, SW_SHOWNOACTIVATE, ULW_ALPHA,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

const DURATION_MS: f32 = 220.0;
/// How far the picture sinks, matching how far the entrance rises.
const DROP: f32 = 28.0;
/// Clear space around the picture, so its own edges can soften instead of staying crisp.
const PAD: usize = 24;
const CORNER: f32 = 8.0;
/// Box-blur radii at half size, from slightly soft to gone.
const RADII: [usize; 3] = [2, 4, 8];

/// Plays the exit for `hwnd`. Returns once the picture covers the window, so the caller can
/// hide or destroy it straight away. Join the handle only if the process is about to end.
pub fn play_exit(hwnd: HWND) -> Option<JoinHandle<()>> {
    let (picture, x, y) = crate::glass::while_capturable(|| unsafe { capture(hwnd) })?;
    let (ready, shown) = mpsc::channel();
    let thread = std::thread::Builder::new()
        .name("rustbar-exit".into())
        .spawn(move || unsafe { animate(picture, x, y, ready) })
        .ok()?;
    let _ = shown.recv_timeout(Duration::from_millis(150));
    Some(thread)
}

/// Premultiplied BGRA.
struct Picture {
    w: usize,
    h: usize,
    px: Vec<u8>,
}

/// A GDI bitmap we can read and write directly.
struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut u8,
    len: usize,
}

impl Canvas {
    unsafe fn new(w: usize, h: usize) -> Option<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32), // top row first
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let dc = CreateCompatibleDC(None);
        let mut bits: *mut c_void = std::ptr::null_mut();
        let Ok(bitmap) = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(dc);
            return None;
        };
        let previous = SelectObject(dc, bitmap);
        Some(Self {
            dc,
            bitmap,
            previous,
            bits: bits.cast(),
            len: w * h * 4,
        })
    }

    fn pixels(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, self.len) }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
            let _ = DeleteObject(self.bitmap);
            let _ = DeleteDC(self.dc);
        }
    }
}

/// What the window looks like on screen right now, with room around it, and where that goes.
unsafe fn capture(hwnd: HWND) -> Option<(Picture, i32, i32)> {
    if hwnd.0.is_null() || !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
        return None;
    }
    // Windows would otherwise add its own hide animation underneath ours.
    let off = BOOL(1);
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_TRANSITIONS_FORCEDISABLED,
        &off as *const _ as *const c_void,
        std::mem::size_of::<BOOL>() as u32,
    );
    let mut rc = RECT::default();
    if DwmGetWindowAttribute(
        hwnd,
        DWMWA_EXTENDED_FRAME_BOUNDS,
        &mut rc as *mut _ as *mut c_void,
        std::mem::size_of::<RECT>() as u32,
    )
    .is_err()
    {
        GetWindowRect(hwnd, &mut rc).ok()?;
    }
    let (w, h) = (
        (rc.right - rc.left).max(0) as usize,
        (rc.bottom - rc.top).max(0) as usize,
    );
    if w < 2 || h < 2 || w * h > 4096 * 2400 {
        return None;
    }
    let mut grab = Canvas::new(w, h)?;
    let screen = GetDC(None);
    let copied = BitBlt(
        grab.dc,
        0,
        0,
        w as i32,
        h as i32,
        screen,
        rc.left,
        rc.top,
        SRCCOPY | CAPTUREBLT,
    );
    ReleaseDC(None, screen);
    copied.ok()?;

    let mut picture = Picture {
        w: w + 2 * PAD,
        h: h + 2 * PAD,
        px: vec![0; (w + 2 * PAD) * (h + 2 * PAD) * 4],
    };
    let source = grab.pixels();
    for row in 0..h {
        let from = row * w * 4;
        let to = ((row + PAD) * picture.w + PAD) * 4;
        picture.px[to..to + w * 4].copy_from_slice(&source[from..from + w * 4]);
        for col in 0..w {
            // Opaque inside the rounded corners, clear outside them.
            let dx = (CORNER - col.min(w - 1 - col) as f32 - 0.5).max(0.0);
            let dy = (CORNER - row.min(h - 1 - row) as f32 - 0.5).max(0.0);
            let cover = (CORNER + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0);
            let px = &mut picture.px[to + col * 4..to + col * 4 + 4];
            px[3] = 255;
            if cover < 1.0 {
                for channel in px {
                    *channel = (*channel as f32 * cover) as u8;
                }
            }
        }
    }
    Some((picture, rc.left - PAD as i32, rc.top - PAD as i32))
}

fn half(p: &Picture) -> Picture {
    let (w, h) = (p.w / 2, p.h / 2);
    let mut px = vec![0; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let a = (y * 2 * p.w + x * 2) * 4;
            let b = a + p.w * 4;
            for c in 0..4 {
                let sum = p.px[a + c] as u16
                    + p.px[a + 4 + c] as u16
                    + p.px[b + c] as u16
                    + p.px[b + 4 + c] as u16;
                px[(y * w + x) * 4 + c] = (sum / 4) as u8;
            }
        }
    }
    Picture { w, h, px }
}

/// One box-blur pass over `lines` runs of `count` pixels, clear beyond the ends.
fn blur_runs(
    src: &[u8],
    dst: &mut [u8],
    lines: usize,
    count: usize,
    step: usize,
    next: usize,
    r: usize,
) {
    let width = (2 * r + 1) as u32;
    for line in 0..lines {
        let start = line * next;
        let mut sum = [0u32; 4];
        for i in 0..r.min(count) {
            for c in 0..4 {
                sum[c] += src[start + i * step + c] as u32;
            }
        }
        for i in 0..count {
            for c in 0..4 {
                if i + r < count {
                    sum[c] += src[start + (i + r) * step + c] as u32;
                }
                if i > r {
                    sum[c] -= src[start + (i - r - 1) * step + c] as u32;
                }
                dst[start + i * step + c] = (sum[c] / width) as u8;
            }
        }
    }
}

/// Two box passes each way, close enough to a Gaussian.
fn blurred(p: &Picture, r: usize) -> Picture {
    let mut px = p.px.clone();
    let mut scratch = vec![0; px.len()];
    for _ in 0..2 {
        blur_runs(&px, &mut scratch, p.h, p.w, 4, p.w * 4, r);
        blur_runs(&scratch, &mut px, p.w, p.h, p.w * 4, 4, r);
    }
    Picture { w: p.w, h: p.h, px }
}

/// Bilinear resize back to `w` x `h`.
fn grow(p: &Picture, w: usize, h: usize) -> Vec<u8> {
    let mut px = vec![0; w * h * 4];
    for y in 0..h {
        let fy = ((y as f32 - 0.5) * 0.5).clamp(0.0, (p.h - 1) as f32);
        let (y0, ty) = (fy as usize, (fy.fract() * 256.0) as u32);
        let y1 = (y0 + 1).min(p.h - 1);
        for x in 0..w {
            let fx = ((x as f32 - 0.5) * 0.5).clamp(0.0, (p.w - 1) as f32);
            let (x0, tx) = (fx as usize, (fx.fract() * 256.0) as u32);
            let x1 = (x0 + 1).min(p.w - 1);
            for c in 0..4 {
                let at = |x: usize, y: usize| p.px[(y * p.w + x) * 4 + c] as u32;
                let top = at(x0, y0) * (256 - tx) + at(x1, y0) * tx;
                let bottom = at(x0, y1) * (256 - tx) + at(x1, y1) * tx;
                px[(y * w + x) * 4 + c] = ((top * (256 - ty) + bottom * ty) >> 16) as u8;
            }
        }
    }
    px
}

unsafe fn animate(picture: Picture, x: i32, y: i32, ready: mpsc::Sender<()>) {
    let Some(mut canvas) = Canvas::new(picture.w, picture.h) else {
        return;
    };
    let Ok(ghost) = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        w!("STATIC"),
        w!(""),
        WS_POPUP,
        x,
        y,
        picture.w as i32,
        picture.h as i32,
        None,
        None,
        None,
        None,
    ) else {
        return;
    };
    let size = SIZE {
        cx: picture.w as i32,
        cy: picture.h as i32,
    };
    let origin = POINT::default();
    let show = |dc: HDC, drop: i32, alpha: u8| {
        let at = POINT { x, y: y + drop };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: alpha,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let _ = UpdateLayeredWindow(
            ghost,
            None,
            Some(&at),
            Some(&size),
            dc,
            Some(&origin),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );
    };

    canvas.pixels().copy_from_slice(&picture.px);
    show(canvas.dc, 0, 255);
    let _ = ShowWindow(ghost, SW_SHOWNOACTIVATE);
    let _ = DwmFlush();
    let _ = ready.send(());

    let small = half(&picture);
    let mut levels = vec![picture.px];
    for r in RADII {
        levels.push(grow(
            &blurred(&small, r),
            size.cx as usize,
            size.cy as usize,
        ));
    }

    let mut progress = AnimatedFloat::new(0.0);
    progress.animate_to(1.0, DURATION_MS);
    let mut last = Instant::now();
    let mut moving = true;
    while moving {
        let now = Instant::now();
        moving = progress.step((now.duration_since(last).as_secs_f32() * 1000.0).min(32.0));
        last = now;
        let p = progress.current.clamp(0.0, 1.0);

        let at = p * RADII.len() as f32;
        let low = (at as usize).min(RADII.len() - 1);
        let mix = ((at - low as f32) * 256.0) as u32;
        for ((out, a), b) in canvas
            .pixels()
            .iter_mut()
            .zip(&levels[low])
            .zip(&levels[low + 1])
        {
            *out = ((*a as u32 * (256 - mix) + *b as u32 * mix) >> 8) as u8;
        }
        show(canvas.dc, (DROP * p) as i32, ((1.0 - p) * 255.0) as u8);

        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
        let _ = DwmFlush();
    }
    let _ = DestroyWindow(ghost);
}
