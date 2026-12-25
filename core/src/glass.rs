//! Liquid glass where Mica used to be: whatever is behind the window, softly blurred and
//! darkened, then bent at the edges by a glass dome with a colour fringe and a lit rim. The
//! optics are a lens shader, run on the CPU.
//!
//! One picture of what is behind is taken while the window is still hidden. It covers the
//! whole monitor for windows that can be dragged, so moving one only cuts a different piece
//! out of the same picture. After that a window in front looks again once a second. It leaves
//! screen capture only for that instant, so it still appears in screenshots.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Once, PoisonError};
use std::time::Duration;
use windows::Win32::Foundation::{BOOL, HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmFlush, DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_CLOAKED, DWMWINDOWATTRIBUTE,
};
use windows::Win32::Graphics::Gdi::{
    BitBlt, ClientToScreen, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC,
    GetMonitorInfoW, InvalidateRect, MonitorFromWindow, ReleaseDC, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, MONITORINFO, MONITOR_DEFAULTTONEAREST, SRCCOPY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetForegroundWindow, GetWindowLongPtrW, IsIconic, IsWindow, IsWindowVisible,
    SetWindowDisplayAffinity, GWL_EXSTYLE, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WS_EX_TOPMOST,
};

/// How often a window in front looks behind itself.
const LOOK_EVERY: Duration = Duration::from_millis(1000);
/// Width of the curved band along the edge, and how far it pulls the picture inward.
const BEZEL: f32 = 24.0;
const DEPTH: f32 = 22.0;
const DISPERSION: f32 = 0.10;
const LIGHT: (f32, f32) = (-0.451, -0.892);
const RIM_ALPHA: f32 = 0.45;
const RIM_WIDTH: f32 = 1.4;
const SHADE: f32 = 0.12;

/// The finished glass for one window, ready to draw under its content (opaque BGRA).
#[derive(Clone)]
pub struct Backdrop {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub pixels: Arc<Vec<u8>>,
    pub generation: u64,
}

impl Backdrop {
    /// Where on the screen this piece was cut.
    pub fn place(&self) -> (i32, i32, u32, u32) {
        (self.x, self.y, self.w, self.h)
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Place {
    x: i32,
    y: i32,
    w: usize,
    h: usize,
}

/// A blurred and darkened piece of the screen.
struct Scene {
    at: Place,
    px: Vec<u8>,
}

struct Entry {
    hwnd: isize,
    dark: bool,
    seen: Vec<u32>,
    scene: Option<Arc<Scene>>,
    /// The glass last cut for this window, and where it was then.
    cut: Option<(Place, Backdrop)>,
    /// Where the window was at the last tick, to leave it alone while it is being dragged.
    tick: Option<Place>,
}

static WINDOWS: Mutex<Vec<Entry>> = Mutex::new(Vec::new());
static WAKE: Condvar = Condvar::new();
/// Held while a window is out of screen capture, so nobody photographs it then.
static LOOKING: Mutex<()> = Mutex::new(());
static GENERATION: AtomicU64 = AtomicU64::new(1);

fn windows() -> MutexGuard<'static, Vec<Entry>> {
    WINDOWS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn handle(raw: isize) -> HWND {
    HWND(raw as *mut std::ffi::c_void)
}

/// `%LOCALAPPDATA%\RustBar\glass.off`, or `RUSTBAR_GLASS=off`, turns the glass off and leaves
/// Mica as it was.
fn switched_off() -> bool {
    if std::env::var_os("RUSTBAR_GLASS").is_some_and(|v| v == "off") {
        return true;
    }
    std::env::var_os("LOCALAPPDATA").is_some_and(|dir| {
        std::path::Path::new(&dir)
            .join("RustBar")
            .join("glass.off")
            .exists()
    })
}

/// The system material to ask Windows for. Glass windows never ask for Mica, not even for a
/// moment: Windows fades between materials, so it would show while the window opens.
pub fn system_material(backdrop: crate::theme::BackdropKind) -> i32 {
    use crate::theme::BackdropKind::{Mica, MicaAlt};
    match backdrop {
        Mica | MicaAlt if !switched_off() => 1, // DWMSBT_NONE
        other => other.dwm_system_backdrop_value(),
    }
}

/// Turns `hwnd` into liquid glass. Returns false when the glass is switched off.
pub fn enable(hwnd: HWND, dark: bool) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    if switched_off() {
        disable(hwnd);
        return false;
    }
    // No system material underneath: the glass is the material.
    let none = 1i32; // DWMSBT_NONE
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWINDOWATTRIBUTE(38),
            &none as *const _ as *const _,
            std::mem::size_of::<i32>() as u32,
        );
    }
    crate::win_util::apply_clear_glass_alpha(hwnd, true);
    let raw = hwnd.0 as isize;
    let mut list = windows();
    match list.iter_mut().find(|e| e.hwnd == raw) {
        Some(entry) if entry.dark != dark => {
            entry.dark = dark;
            entry.scene = None;
            entry.cut = None;
        }
        Some(_) => {}
        None => list.push(Entry {
            hwnd: raw,
            dark,
            seen: Vec::new(),
            scene: None,
            cut: None,
            tick: None,
        }),
    }
    drop(list);
    static WATCHER: Once = Once::new();
    WATCHER.call_once(|| {
        let _ = std::thread::Builder::new()
            .name("rustbar-glass".into())
            .spawn(watch);
    });
    true
}

/// Whether `hwnd` is a glass window.
pub fn is_on(hwnd: HWND) -> bool {
    windows().iter().any(|e| e.hwnd == hwnd.0 as isize)
}

pub fn disable(hwnd: HWND) {
    windows().retain(|e| e.hwnd != hwnd.0 as isize);
}

/// Drops what was behind `hwnd` the last time it was open. Call before showing it again.
pub fn forget(hwnd: HWND) {
    let raw = hwnd.0 as isize;
    if let Some(entry) = windows().iter_mut().find(|e| e.hwnd == raw) {
        entry.scene = None;
        entry.cut = None;
    }
}

/// The glass to draw for `hwnd` where it is now.
pub fn backdrop(hwnd: HWND) -> Option<Backdrop> {
    let raw = hwnd.0 as isize;
    let find = || {
        let list = windows();
        let entry = list.iter().find(|e| e.hwnd == raw)?;
        Some((entry.scene.clone(), entry.cut.clone()))
    };
    let (mut scene, cut) = find()?;
    let at = client_area(hwnd)?;
    if scene.is_none() {
        look(raw);
        scene = find()?.0;
    }
    let scene = scene?;
    if let Some((place, glass)) = cut {
        if place == at {
            return Some(glass);
        }
    }
    let s = scene.at;
    let inside = at.x >= s.x
        && at.y >= s.y
        && at.x + at.w as i32 <= s.x + s.w as i32
        && at.y + at.h as i32 <= s.y + s.h as i32;
    if !inside {
        WAKE.notify_one(); // stretch the edge for now; the watcher takes a wider picture
    }
    let glass = Backdrop {
        x: at.x,
        y: at.y,
        w: at.w as u32,
        h: at.h as u32,
        pixels: Arc::new(cut_glass(&scene, at)),
        generation: GENERATION.fetch_add(1, Ordering::Relaxed),
    };
    if let Some(entry) = windows().iter_mut().find(|e| e.hwnd == raw) {
        entry.cut = Some((at, glass.clone()));
    }
    Some(glass)
}

/// Runs `picture` while no glass window is out of screen capture.
pub fn while_capturable<T>(picture: impl FnOnce() -> T) -> T {
    let _looking = LOOKING.lock().unwrap_or_else(PoisonError::into_inner);
    picture()
}

fn client_area(hwnd: HWND) -> Option<Place> {
    let mut rc = RECT::default();
    let mut origin = POINT::default();
    unsafe {
        GetClientRect(hwnd, &mut rc).ok()?;
        if !ClientToScreen(hwnd, &mut origin).as_bool() {
            return None;
        }
    }
    let (w, h) = (rc.right.max(0) as usize, rc.bottom.max(0) as usize);
    (w > 1 && h > 1).then_some(Place {
        x: origin.x,
        y: origin.y,
        w,
        h,
    })
}

fn is_topmost(hwnd: HWND) -> bool {
    unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 }
}

/// Which piece of the screen to picture: the monitor for a window that can be dragged, just
/// the surroundings for a menu or panel.
fn area_for(hwnd: HWND) -> Option<Place> {
    let at = client_area(hwnd)?;
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
        return Some(at);
    }
    let m = info.rcMonitor;
    let (mut l, mut t, mut r, mut b) = (m.left, m.top, m.right, m.bottom);
    if is_topmost(hwnd) {
        l = l.max(at.x - 16);
        t = t.max(at.y - 16);
        r = r.min(at.x + at.w as i32 + 16);
        b = b.min(at.y + at.h as i32 + 16);
    }
    (r > l && b > t).then_some(Place {
        x: l,
        y: t,
        w: (r - l) as usize,
        h: (b - t) as usize,
    })
}

/// Looks behind one window. Returns whether there is a new picture.
fn look(raw: isize) -> bool {
    let hwnd = handle(raw);
    let Some(area) = area_for(hwnd) else {
        return false;
    };
    let mut cloaked = 0u32;
    unsafe {
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut _ as *mut _,
            std::mem::size_of::<u32>() as u32,
        );
    }
    let on_screen = cloaked == 0 && unsafe { IsWindowVisible(hwnd) }.as_bool();
    let behind = {
        let _looking = LOOKING.lock().unwrap_or_else(PoisonError::into_inner);
        unsafe {
            if on_screen {
                if SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE).is_err() {
                    return false;
                }
                let _ = DwmFlush();
                let _ = DwmFlush();
            }
            let picture = grab(area);
            if on_screen {
                let _ = SetWindowDisplayAffinity(hwnd, WDA_NONE);
            }
            picture
        }
    };
    let Some(mut px) = behind else {
        return false;
    };
    let seen = samples(&px);
    let dark = {
        let mut list = windows();
        let Some(entry) = list.iter_mut().find(|e| e.hwnd == raw) else {
            return false;
        };
        let differs = seen.iter().zip(&entry.seen).filter(|(a, b)| a != b).count();
        let same_area = entry.scene.as_ref().is_some_and(|s| s.at == area);
        if same_area && seen.len() == entry.seen.len() && differs * 200 <= seen.len() {
            return false;
        }
        entry.seen = seen;
        entry.dark
    };
    soften(&mut px, area.w, area.h, dark);
    if let Some(entry) = windows().iter_mut().find(|e| e.hwnd == raw) {
        entry.scene = Some(Arc::new(Scene { at: area, px }));
        entry.cut = None;
    }
    true
}

/// Lets windows in front look again now and then, and frees the pictures of hidden ones.
fn watch() {
    let mut list = windows();
    loop {
        list = WAKE
            .wait_timeout(list, LOOK_EVERY)
            .unwrap_or_else(PoisonError::into_inner)
            .0;
        list.retain(|e| unsafe { IsWindow(handle(e.hwnd)) }.as_bool());
        let front = unsafe { GetForegroundWindow() };
        let mut targets = Vec::new();
        for entry in list.iter_mut() {
            let hwnd = handle(entry.hwnd);
            let shown = unsafe { IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() };
            if !shown {
                entry.scene = None;
                entry.cut = None;
                entry.seen = Vec::new();
                entry.tick = None;
                continue;
            }
            let at = client_area(hwnd);
            let moving = entry.tick.is_some() && entry.tick != at;
            entry.tick = at;
            if entry.scene.is_some() && !moving && (front == hwnd || is_topmost(hwnd)) {
                targets.push(entry.hwnd);
            }
        }
        drop(list);
        for raw in targets {
            if look(raw) {
                unsafe {
                    let _ = InvalidateRect(handle(raw), None, BOOL(0));
                }
            }
        }
        list = windows();
    }
}

/// Copies a piece of the screen as BGRA.
unsafe fn grab(area: Place) -> Option<Vec<u8>> {
    let (w, h) = (area.w as i32, area.h as i32);
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top row first
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let dc = CreateCompatibleDC(None);
    let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
    let Ok(bitmap) = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
        let _ = DeleteDC(dc);
        return None;
    };
    let previous = SelectObject(dc, bitmap);
    let screen = GetDC(None);
    let copied = BitBlt(dc, 0, 0, w, h, screen, area.x, area.y, SRCCOPY);
    ReleaseDC(None, screen);
    let pixels = copied
        .is_ok()
        .then(|| std::slice::from_raw_parts(bits as *const u8, area.w * area.h * 4).to_vec());
    SelectObject(dc, previous);
    let _ = DeleteObject(bitmap);
    let _ = DeleteDC(dc);
    pixels
}

/// Some twenty thousand pixels of the picture, to tell how much of it changed.
fn samples(px: &[u8]) -> Vec<u32> {
    px.chunks_exact(4)
        .step_by((px.len() / 4 / 20_000).max(1))
        .map(|p| u32::from_le_bytes([p[0], p[1], p[2], 0]))
        .collect()
}

/// Averages `N` neighbours along each row, repeating the edge pixel past the ends.
fn blur_rows<const N: usize>(src: &[u8], dst: &mut [u8], w: usize) {
    let r = N / 2;
    let share = (65536 / N + 1) as u32;
    let mut row = vec![0u8; (w + 2 * r) * 4];
    for (line, out) in src.chunks_exact(w * 4).zip(dst.chunks_exact_mut(w * 4)) {
        row[r * 4..(r + w) * 4].copy_from_slice(line);
        for i in 0..r {
            row[i * 4..][..4].copy_from_slice(&line[..4]);
            row[(r + w + i) * 4..][..4].copy_from_slice(&line[(w - 1) * 4..]);
        }
        let taps: [&[u8]; N] = std::array::from_fn(|k| &row[k * 4..k * 4 + w * 4]);
        average(&taps, out, share);
    }
}

/// Averages `N` neighbours down each column, repeating the edge row past the ends.
fn blur_columns<const N: usize>(src: &[u8], dst: &mut [u8], w: usize, h: usize) {
    let share = (65536 / N + 1) as u32;
    for (y, out) in dst.chunks_exact_mut(w * 4).enumerate() {
        let taps: [&[u8]; N] = std::array::from_fn(|k| {
            let line = (y + k).saturating_sub(N / 2).min(h - 1);
            &src[line * w * 4..][..w * 4]
        });
        average(&taps, out, share);
    }
}

#[inline(always)]
fn average<const N: usize>(taps: &[&[u8]; N], out: &mut [u8], share: u32) {
    for (i, o) in out.iter_mut().enumerate() {
        let mut sum = 0u32;
        for tap in taps {
            sum += u32::from(tap[i]);
        }
        *o = ((sum * share) >> 16) as u8;
    }
}

/// A Gaussian of about 3 px, then darker (or milky, in the light theme).
fn soften(px: &mut [u8], w: usize, h: usize, dark: bool) {
    let mut other = vec![0u8; px.len()];
    blur_rows::<7>(px, &mut other, w);
    blur_columns::<7>(&other, px, w, h);
    for _ in 0..2 {
        blur_rows::<5>(px, &mut other, w);
        blur_columns::<5>(&other, px, w, h);
    }
    if dark {
        quieten(px);
    } else {
        for v in px.iter_mut() {
            *v = (((u32::from(*v) * 115) >> 8) + 140).min(255) as u8;
        }
    }
}

/// Darkens by brightness, bright things most, and keeps the hue. White text behind the glass
/// then stays a hint of light instead of competing with the text on top of it.
fn quieten(px: &mut [u8]) {
    let share: [u32; 256] = std::array::from_fn(|v| {
        let v = v.max(1) as f32;
        (64.0 * (1.0 - (-v / 80.0).exp()) / v * 256.0) as u32
    });
    for p in px.chunks_exact_mut(4) {
        let light = (u32::from(p[0]) * 29 + u32::from(p[1]) * 150 + u32::from(p[2]) * 77) >> 8;
        let keep = share[light as usize];
        for v in &mut p[..3] {
            *v = ((u32::from(*v) * keep) >> 8).min(255) as u8;
        }
    }
}

/// Cuts the window's piece out of the scene and bends its edges.
fn cut_glass(scene: &Scene, at: Place) -> Vec<u8> {
    let (w, h) = (at.w, at.h);
    let s = scene.at;
    let (left, top) = (at.x - s.x, at.y - s.y);
    let column = |x: i32| (left + x).clamp(0, s.w as i32 - 1) as usize;
    let line = |y: i32| (top + y).clamp(0, s.h as i32 - 1) as usize * s.w * 4;

    let mut out = vec![0u8; w * h * 4];
    let whole = left >= 0 && left as usize + w <= s.w;
    for (y, row) in out.chunks_exact_mut(w * 4).enumerate() {
        let from = line(y as i32);
        if whole {
            row.copy_from_slice(&scene.px[from + left as usize * 4..][..w * 4]);
        } else {
            for (x, p) in row.chunks_exact_mut(4).enumerate() {
                p.copy_from_slice(&scene.px[from + column(x as i32) * 4..][..4]);
            }
        }
        for p in row.chunks_exact_mut(4) {
            p[3] = 255;
        }
    }

    // Windows rounds its corners by 8 px; a short pill is round at the ends.
    let radius = if h <= 64 { h as f32 * 0.5 } else { 8.0 };
    let bezel = BEZEL.min(w.min(h) as f32 * 0.5);
    let reach = bezel.max(radius).ceil() as usize;
    let (half_w, half_h) = (w as f32 * 0.5, h as f32 * 0.5);
    for y in 0..h {
        let edge_row = y < reach || y + reach >= h;
        let mut x = 0;
        while x < w {
            if !edge_row && x == reach && w > 2 * reach {
                x = w - reach; // the flat middle is already there
            }
            let (cx, cy) = (x as f32 + 0.5 - half_w, y as f32 + 0.5 - half_h);
            let (qx, qy) = (cx.abs() - half_w + radius, cy.abs() - half_h + radius);
            let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
            let inward = (radius - outside - qx.max(qy).min(0.0)).max(0.0);
            if inward < bezel.max(RIM_WIDTH) {
                // Outward direction of the nearest edge.
                let (nx, ny) = if qx > 0.0 && qy > 0.0 {
                    (qx / outside, qy / outside)
                } else if qx > qy {
                    (1.0, 0.0)
                } else {
                    (0.0, 1.0)
                };
                let (nx, ny) = (nx.copysign(cx), ny.copysign(cy));
                let s = 1.0 - (inward / bezel).clamp(0.0, 1.0);
                let bend = 1.0 - (1.0 - s * s).max(0.0).sqrt();
                let facing = nx * LIGHT.0 + ny * LIGHT.1;
                let rim_band = 1.0 - (inward / RIM_WIDTH).clamp(0.0, 1.0);
                let rim = rim_band
                    * RIM_ALPHA
                    * (0.3 + 0.7 * facing.max(0.0) + 0.25 * (-facing).max(0.0));
                let dim = 1.0 - SHADE * s * s * (-facing).max(0.0);
                let to = (y * w + x) * 4;
                // Blue bends least, red most.
                for (c, spread) in [(0, 1.0 - DISPERSION), (1, 1.0), (2, 1.0 + DISPERSION)] {
                    let pull = bend * DEPTH * spread;
                    let sx = (x as f32 - nx * pull).clamp(0.0, (w - 1) as f32) as i32;
                    let sy = (y as f32 - ny * pull).clamp(0.0, (h - 1) as f32) as i32;
                    let v = f32::from(scene.px[line(sy) + column(sx) * 4 + c]) * dim + rim * 255.0;
                    out[to + c] = v.min(255.0) as u8;
                }
            }
            x += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(w: usize, h: usize, paint: impl Fn(usize, usize) -> u8) -> Scene {
        let mut px = vec![0; w * h * 4];
        for (i, p) in px.chunks_exact_mut(4).enumerate() {
            p.fill(paint(i % w, i / w));
        }
        Scene {
            at: Place { x: 0, y: 0, w, h },
            px,
        }
    }

    #[test]
    fn softening_darkens_and_leaves_a_flat_picture_flat() {
        let mut s = scene(90, 50, |_, _| 200);
        soften(&mut s.px, 90, 50, true);
        assert!(s.px.chunks(4).all(|p| p[..3] == s.px[..3]));
        assert!((54..=60).contains(&s.px[0]), "{}", s.px[0]);
    }

    #[test]
    fn softening_spreads_an_edge_over_a_few_pixels() {
        let mut s = scene(90, 50, |x, _| if x < 45 { 0 } else { 255 });
        soften(&mut s.px, 90, 50, true);
        let at = |x: usize| s.px[(25 * 90 + x) * 4];
        assert_eq!(at(30), 0);
        assert!(at(43) > 10 && at(43) < at(47));
        assert!((56..=64).contains(&at(60)));
    }

    #[test]
    fn rim_is_lit_and_the_edge_shows_what_is_further_in() {
        let s = scene(300, 200, |x, _| if x < 60 { 0 } else { 100 });
        let at = Place {
            x: 50,
            y: 40,
            w: 200,
            h: 120,
        };
        let out = cut_glass(&s, at);
        let p = |x: usize, y: usize| out[(y * 200 + x) * 4];
        assert_eq!(p(100, 60), 100);
        assert!(p(100, 0) > 150, "top rim faces the light");
        assert_eq!(p(3, 60), 100, "pulled in from past the dark strip");
    }

    #[test]
    fn a_window_partly_off_the_picture_still_gets_glass() {
        let s = scene(100, 80, |_, _| 90);
        let out = cut_glass(
            &s,
            Place {
                x: -40,
                y: 50,
                w: 120,
                h: 70,
            },
        );
        assert_eq!(out[(35 * 120 + 60) * 4], 90);
    }
}

#[cfg(test)]
mod tone {
    #[test]
    fn bright_text_behind_loses_most_of_its_contrast_and_colour_keeps_its_hue() {
        let mut px = vec![255, 255, 255, 0, 26, 26, 26, 0, 200, 40, 20, 0];
        super::quieten(&mut px);
        assert!(px[0] <= 64 && px[4] >= 12, "{px:?}");
        assert!(px[8] > 3 * px[9], "blue stays blue: {px:?}");
    }
}
