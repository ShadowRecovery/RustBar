//! Shared, theme-synced Direct2D glass popup menu replacing stock Win32 `TrackPopupMenu`.

use crate::theme::{
    cached_custom_theme, derive_accent_colors, RgbColor, Rgba, ThemeMode, ThemePreset,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuAlign {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuItem {
    Action {
        id: usize,
        label: String,
        shortcut: Option<String>,
        glyph: Option<&'static str>,
        checked: bool,
        danger: bool,
    },
    Header(String),
    Separator,
}

impl MenuItem {
    pub fn action(id: usize, label: impl Into<String>) -> Self {
        Self::Action {
            id,
            label: label.into(),
            shortcut: None,
            glyph: None,
            checked: false,
            danger: false,
        }
    }

    pub fn with_shortcut(mut self, shortcut: impl Into<String>) -> Self {
        if let Self::Action { shortcut: s, .. } = &mut self {
            *s = Some(shortcut.into());
        }
        self
    }

    pub fn with_glyph(mut self, glyph: &'static str) -> Self {
        if let Self::Action { glyph: g, .. } = &mut self {
            *g = Some(glyph);
        }
        self
    }

    pub fn with_checked(mut self, checked: bool) -> Self {
        if let Self::Action { checked: c, .. } = &mut self {
            *c = checked;
        }
        self
    }

    pub fn with_danger(mut self, danger: bool) -> Self {
        if let Self::Action { danger: d, .. } = &mut self {
            *d = danger;
        }
        self
    }

    pub fn header(label: impl Into<String>) -> Self {
        Self::Header(label.into())
    }

    pub fn separator() -> Self {
        Self::Separator
    }

    pub fn is_selectable(&self) -> bool {
        matches!(self, Self::Action { .. })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MenuPalette {
    pub bg_top: Rgba,
    pub bg_bot: Rgba,
    pub sheen_top: Rgba,
    pub rim_top: Rgba,
    pub rim_mid: Rgba,
    pub rim_bot: Rgba,
    pub hover: Rgba,
    pub separator: Rgba,
    pub text: Rgba,
    pub muted: Rgba,
    pub accent: Rgba,
    pub danger: Rgba,
    pub danger_hover: Rgba,
}

impl MenuPalette {
    pub fn from_preset(preset: ThemePreset, system_mode: ThemeMode, base_accent: RgbColor) -> Self {
        let eff_mode = preset.effective_mode(system_mode);
        let meta = preset.meta();
        let accent_src = match preset {
            ThemePreset::AdaptiveLiquidGlass
            | ThemePreset::OriginalFluentMica
            | ThemePreset::VisionFrostedGlass => base_accent,
            ThemePreset::Custom => cached_custom_theme().resolved_accent(base_accent),
            _ => meta.swatch_accent,
        };
        let (acc_p, _) = derive_accent_colors(accent_src, eff_mode);
        let accent = Rgba::from_rgb(acc_p, 1.0);

        match (preset, eff_mode) {
            (ThemePreset::OledObsidian, _) => Self {
                bg_top: Rgba::hex_alpha(0x060608, 0.98),
                bg_bot: Rgba::hex_alpha(0x000000, 1.0),
                sheen_top: Rgba::rgb_u8(255, 255, 255, 0.0),
                rim_top: Rgba::hex_alpha(0x27272A, 0.95),
                rim_mid: Rgba::hex_alpha(0x27272A, 0.72),
                rim_bot: Rgba::hex_alpha(0x27272A, 0.55),
                hover: Rgba::rgb_u8(255, 255, 255, 0.09),
                separator: Rgba::hex_alpha(0x27272A, 0.85),
                text: Rgba::hex_alpha(0xF4F4F5, 0.98),
                muted: Rgba::hex_alpha(0x94A3B8, 0.86),
                accent,
                danger: Rgba::hex_alpha(0xF87171, 0.98),
                danger_hover: Rgba::hex_alpha(0xEF4444, 0.20),
            },
            (ThemePreset::LinearDark, _) => Self {
                bg_top: Rgba::hex_alpha(0x141822, 0.98),
                bg_bot: Rgba::hex_alpha(0x0E1119, 1.0),
                sheen_top: Rgba::rgb_u8(255, 255, 255, 0.04),
                rim_top: Rgba::hex_alpha(0x334155, 0.75),
                rim_mid: Rgba::hex_alpha(0x262C3D, 0.60),
                rim_bot: Rgba::hex_alpha(0x1E2433, 0.50),
                hover: Rgba::rgb_u8(255, 255, 255, 0.08),
                separator: Rgba::hex_alpha(0x262C3D, 0.85),
                text: Rgba::hex_alpha(0xEEF2FF, 0.97),
                muted: Rgba::hex_alpha(0x94A3B8, 0.88),
                accent,
                danger: Rgba::hex_alpha(0xF87171, 0.98),
                danger_hover: Rgba::hex_alpha(0xEF4444, 0.20),
            },
            (ThemePreset::CatppuccinMocha, _) => Self {
                bg_top: Rgba::hex_alpha(0x242538, 0.90),
                bg_bot: Rgba::hex_alpha(0x1B1B2A, 0.95),
                sheen_top: Rgba::rgb_u8(255, 255, 255, 0.07),
                rim_top: Rgba::hex_alpha(0x585B70, 0.65),
                rim_mid: Rgba::hex_alpha(0x45475A, 0.42),
                rim_bot: Rgba::hex_alpha(0x313244, 0.30),
                hover: Rgba::hex_alpha(0x45475A, 0.58),
                separator: Rgba::hex_alpha(0x45475A, 0.65),
                text: Rgba::hex_alpha(0xCDD6F4, 0.98),
                muted: Rgba::hex_alpha(0xA6ADC8, 0.88),
                accent,
                danger: Rgba::hex_alpha(0xF38BA8, 0.98),
                danger_hover: Rgba::hex_alpha(0xF38BA8, 0.18),
            },
            (ThemePreset::CatppuccinLatte, _) => Self {
                bg_top: Rgba::hex_alpha(0xFAFBFD, 0.94),
                bg_bot: Rgba::hex_alpha(0xECEFF5, 0.97),
                sheen_top: Rgba::hex_alpha(0xFFFFFF, 0.52),
                rim_top: Rgba::hex_alpha(0xFFFFFF, 0.88),
                rim_mid: Rgba::hex_alpha(0xBCC0CC, 0.62),
                rim_bot: Rgba::hex_alpha(0x9CA0B0, 0.40),
                hover: Rgba::hex_alpha(0x4C4F69, 0.09),
                separator: Rgba::hex_alpha(0xBCC0CC, 0.72),
                text: Rgba::hex_alpha(0x4C4F69, 0.98),
                muted: Rgba::hex_alpha(0x6C6F85, 0.88),
                accent,
                danger: Rgba::hex_alpha(0xD20F39, 0.98),
                danger_hover: Rgba::hex_alpha(0xD20F39, 0.12),
            },
            (ThemePreset::TokyoNight, _) => Self {
                bg_top: Rgba::hex_alpha(0x1F2335, 0.90),
                bg_bot: Rgba::hex_alpha(0x16161E, 0.96),
                sheen_top: Rgba::rgb_u8(255, 255, 255, 0.07),
                rim_top: Rgba::hex_alpha(0x565F89, 0.62),
                rim_mid: Rgba::hex_alpha(0x414868, 0.40),
                rim_bot: Rgba::hex_alpha(0x24283B, 0.28),
                hover: Rgba::hex_alpha(0x414868, 0.48),
                separator: Rgba::hex_alpha(0x414868, 0.62),
                text: Rgba::hex_alpha(0xC0CAF5, 0.98),
                muted: Rgba::hex_alpha(0x9AA5CE, 0.88),
                accent,
                danger: Rgba::hex_alpha(0xF7768E, 0.98),
                danger_hover: Rgba::hex_alpha(0xF7768E, 0.18),
            },
            (ThemePreset::Custom, mode) => {
                let c = cached_custom_theme();
                let base = RgbColor::from_hex(c.base_hex);
                let panel = RgbColor::from_hex(c.panel_hex);
                let bg_alpha = (c.clamped_opacity() + 0.14).clamp(0.28, 1.0);
                let bot_alpha = (bg_alpha + 0.08).clamp(0.36, 1.0);
                match mode {
                    ThemeMode::Dark => Self {
                        bg_top: Rgba::from_rgb(panel.blend(base, 0.35), bg_alpha),
                        bg_bot: Rgba::from_rgb(base.blend(RgbColor::new(0, 0, 0), 0.25), bot_alpha),
                        sheen_top: Rgba::rgb_u8(255, 255, 255, if bg_alpha < 0.92 { 0.12 } else { 0.04 }),
                        rim_top: Rgba::rgb_u8(255, 255, 255, if bg_alpha < 0.92 { 0.42 } else { 0.22 }),
                        rim_mid: Rgba::rgb_u8(255, 255, 255, 0.15),
                        rim_bot: Rgba::rgb_u8(255, 255, 255, 0.06),
                        hover: Rgba::rgb_u8(255, 255, 255, 0.13),
                        separator: Rgba::rgb_u8(255, 255, 255, 0.14),
                        text: Rgba::rgb_u8(246, 249, 255, 0.98),
                        muted: Rgba::rgb_u8(192, 202, 222, 0.86),
                        accent,
                        danger: Rgba::hex_alpha(0xFCA5A5, 0.98),
                        danger_hover: Rgba::hex_alpha(0xEF4444, 0.24),
                    },
                    ThemeMode::Light => Self {
                        bg_top: Rgba::from_rgb(base.blend(RgbColor::new(255, 255, 255), 0.35), bg_alpha),
                        bg_bot: Rgba::from_rgb(panel.blend(base, 0.35), bot_alpha),
                        sheen_top: Rgba::hex_alpha(0xFFFFFF, if bg_alpha < 0.92 { 0.48 } else { 0.22 }),
                        rim_top: Rgba::hex_alpha(0xFFFFFF, 0.88),
                        rim_mid: Rgba::hex_alpha(0x141C2B, 0.18),
                        rim_bot: Rgba::hex_alpha(0x141C2B, 0.12),
                        hover: Rgba::hex_alpha(0x141C2B, 0.09),
                        separator: Rgba::hex_alpha(0x141C2B, 0.14),
                        text: Rgba::hex_alpha(0x141C2B, 0.97),
                        muted: Rgba::hex_alpha(0x475569, 0.88),
                        accent,
                        danger: Rgba::hex_alpha(0xDC2626, 0.98),
                        danger_hover: Rgba::hex_alpha(0xDC2626, 0.12),
                    },
                }
            }
            (ThemePreset::AdaptiveLiquidGlass, ThemeMode::Dark) => Self {
                bg_top: Rgba::hex_alpha(0x101624, 0.48),
                bg_bot: Rgba::hex_alpha(0x090D16, 0.58),
                sheen_top: Rgba::rgb_u8(255, 255, 255, 0.14),
                rim_top: Rgba::rgb_u8(255, 255, 255, 0.46),
                rim_mid: Rgba::rgb_u8(255, 255, 255, 0.16),
                rim_bot: Rgba::rgb_u8(255, 255, 255, 0.06),
                hover: Rgba::rgb_u8(255, 255, 255, 0.14),
                separator: Rgba::rgb_u8(255, 255, 255, 0.14),
                text: Rgba::rgb_u8(246, 249, 255, 0.98),
                muted: Rgba::rgb_u8(192, 202, 222, 0.86),
                accent,
                danger: Rgba::hex_alpha(0xFCA5A5, 0.98),
                danger_hover: Rgba::hex_alpha(0xEF4444, 0.24),
            },
            (ThemePreset::AdaptiveLiquidGlass, ThemeMode::Light) => Self {
                bg_top: Rgba::hex_alpha(0xFFFFFF, 0.56),
                bg_bot: Rgba::hex_alpha(0xEDF2FA, 0.66),
                sheen_top: Rgba::hex_alpha(0xFFFFFF, 0.48),
                rim_top: Rgba::hex_alpha(0xFFFFFF, 0.88),
                rim_mid: Rgba::hex_alpha(0xFFFFFF, 0.46),
                rim_bot: Rgba::hex_alpha(0x141C2B, 0.14),
                hover: Rgba::hex_alpha(0x141C2B, 0.10),
                separator: Rgba::hex_alpha(0x141C2B, 0.14),
                text: Rgba::hex_alpha(0x141C2B, 0.97),
                muted: Rgba::hex_alpha(0x475569, 0.88),
                accent,
                danger: Rgba::hex_alpha(0xDC2626, 0.98),
                danger_hover: Rgba::hex_alpha(0xDC2626, 0.12),
            },
            (_, ThemeMode::Dark) => Self {
                bg_top: Rgba::hex_alpha(0x161D2D, 0.56),
                bg_bot: Rgba::hex_alpha(0x0D121D, 0.66),
                sheen_top: Rgba::rgb_u8(255, 255, 255, 0.16),
                rim_top: Rgba::rgb_u8(255, 255, 255, 0.42),
                rim_mid: Rgba::rgb_u8(255, 255, 255, 0.15),
                rim_bot: Rgba::rgb_u8(255, 255, 255, 0.06),
                hover: Rgba::rgb_u8(255, 255, 255, 0.12),
                separator: Rgba::rgb_u8(255, 255, 255, 0.12),
                text: Rgba::rgb_u8(246, 249, 255, 0.98),
                muted: Rgba::rgb_u8(192, 202, 222, 0.82),
                accent,
                danger: Rgba::hex_alpha(0xFCA5A5, 0.98),
                danger_hover: Rgba::hex_alpha(0xEF4444, 0.24),
            },
            (_, ThemeMode::Light) => Self {
                bg_top: Rgba::hex_alpha(0xFFFFFF, 0.62),
                bg_bot: Rgba::hex_alpha(0xEDF2FA, 0.72),
                sheen_top: Rgba::hex_alpha(0xFFFFFF, 0.56),
                rim_top: Rgba::hex_alpha(0xFFFFFF, 0.92),
                rim_mid: Rgba::hex_alpha(0xFFFFFF, 0.46),
                rim_bot: Rgba::hex_alpha(0x141C2B, 0.14),
                hover: Rgba::hex_alpha(0x141C2B, 0.08),
                separator: Rgba::hex_alpha(0x141C2B, 0.12),
                text: Rgba::hex_alpha(0x141C2B, 0.96),
                muted: Rgba::hex_alpha(0x475569, 0.86),
                accent,
                danger: Rgba::hex_alpha(0xDC2626, 0.98),
                danger_hover: Rgba::hex_alpha(0xDC2626, 0.12),
            },
        }
    }
}

/// Computes the clamped screen position `(x, y)` for a popup menu relative to `anchor`.
#[allow(clippy::too_many_arguments)]
pub fn compute_menu_rect(
    anchor_x: i32,
    anchor_y: i32,
    w: i32,
    h: i32,
    align: MenuAlign,
    work_left: i32,
    work_top: i32,
    work_right: i32,
    work_bottom: i32,
) -> (i32, i32) {
    let mut x = match align {
        MenuAlign::TopLeft | MenuAlign::BottomLeft => anchor_x,
        MenuAlign::TopRight | MenuAlign::BottomRight => anchor_x - w,
    };
    let mut y = match align {
        MenuAlign::TopLeft | MenuAlign::TopRight => anchor_y,
        MenuAlign::BottomLeft | MenuAlign::BottomRight => anchor_y - h,
    };

    let pad = 6;
    let max_x = (work_right - w - pad).max(work_left + pad);
    let max_y = (work_bottom - h - pad).max(work_top + pad);
    x = x.clamp(work_left + pad, max_x);
    y = y.clamp(work_top + pad, max_y);
    (x, y)
}

#[cfg(windows)]
mod imp {
    use super::{compute_menu_rect, MenuAlign, MenuItem, MenuPalette};
    use crate::d2d::{Align, ColorF, D2dRenderer, FontKind, RectF};
    use crate::theme::{RgbColor, ThemeMode, ThemePreset};
    use crate::win_util::{apply_acrylic_glass, dpi_scale, pxf, to_wide};
    use std::cell::RefCell;
    use std::mem::{size_of, zeroed};
    use std::sync::Once;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        BeginPaint, EndPaint, GetMonitorInfoW, InvalidateRect, MonitorFromPoint, MONITORINFO,
        MONITOR_DEFAULTTONEAREST, PAINTSTRUCT,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::SystemInformation::GetTickCount64;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect,
        GetMessageW, LoadCursorW, PeekMessageW, PostQuitMessage, RegisterClassW,
        SetForegroundWindow, ShowWindow, TranslateMessage, CS_HREDRAW, CS_VREDRAW, IDC_ARROW, MSG,
        PM_REMOVE, SW_SHOW, WA_INACTIVE, WM_ACTIVATE, WM_CANCELMODE, WM_ERASEBKGND, WM_KEYDOWN,
        WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_QUIT, WM_RBUTTONDOWN,
        WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    };

    const MENU_CLASS: &str = "WinLitePopupMenuClass";
    const WM_MOUSELEAVE: u32 = 0x02A3;
    const OUTER_PAD: f32 = 6.0;
    const ROW_H: f32 = 34.0;
    const SEP_H: f32 = 9.0;
    const HEADER_H: f32 = 24.0;
    const MIN_W: f32 = 176.0;
    const MAX_W: f32 = 320.0;

    static REGISTER_ONCE: Once = Once::new();

    struct RowGeom {
        item_idx: usize,
        y: f32,
        h: f32,
    }

    struct ActiveMenu {
        items: Vec<MenuItem>,
        rows: Vec<RowGeom>,
        palette: MenuPalette,
        use_squircles: bool,
        scale: f32,
        hover: Option<usize>, // index into `items`
        chosen: Option<usize>,
        done: bool,
        shown_tick: u64,
        renderer: Option<D2dRenderer>,
        tracking_leave: bool,
        pressed_on_item: bool,
    }

    thread_local! {
        static ACTIVE: RefCell<Option<ActiveMenu>> = const { RefCell::new(None) };
    }

    fn ensure_class_registered() {
        REGISTER_ONCE.call_once(|| unsafe {
            let hinst = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
            let cls_w = to_wide(MENU_CLASS);
            let wc = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(menu_wnd_proc),
                hInstance: hinst.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: PCWSTR(cls_w.as_ptr()),
                ..zeroed()
            };
            let _ = RegisterClassW(&wc);
        });
    }

    fn row_at_y(rows: &[RowGeom], items: &[MenuItem], y: f32) -> Option<usize> {
        for r in rows {
            if y >= r.y && y < r.y + r.h && items[r.item_idx].is_selectable() {
                return Some(r.item_idx);
            }
        }
        None
    }

    fn step_selection(items: &[MenuItem], current: Option<usize>, dir: i32) -> Option<usize> {
        let selectable: Vec<usize> = items
            .iter()
            .enumerate()
            .filter_map(|(i, it)| it.is_selectable().then_some(i))
            .collect();
        if selectable.is_empty() {
            return None;
        }
        match current.and_then(|c| selectable.iter().position(|&i| i == c)) {
            Some(pos) => {
                let len = selectable.len() as i32;
                let next = (pos as i32 + dir).rem_euclid(len) as usize;
                Some(selectable[next])
            }
            None => Some(if dir >= 0 {
                selectable[0]
            } else {
                selectable[selectable.len() - 1]
            }),
        }
    }

    fn measure_menu_size(
        renderer: Option<&D2dRenderer>,
        items: &[MenuItem],
        scale: f32,
    ) -> (i32, i32, Vec<RowGeom>) {
        let pad = pxf(OUTER_PAD, scale);
        let row_h = pxf(ROW_H, scale);
        let sep_h = pxf(SEP_H, scale);
        let hdr_h = pxf(HEADER_H, scale);

        let mut max_text_w = pxf(MIN_W, scale);
        let icon_slot = pxf(26.0, scale);
        let side_pad = pxf(26.0, scale);
        let gap = pxf(20.0, scale);

        for item in items {
            match item {
                MenuItem::Action {
                    label, shortcut, ..
                } => {
                    let lw = renderer
                        .map(|r| r.measure_text_width(label, pxf(13.0, scale), FontKind::Medium))
                        .unwrap_or_else(|| label.len() as f32 * pxf(7.4, scale));
                    let sw = shortcut
                        .as_deref()
                        .map(|s| {
                            gap + renderer
                                .map(|r| r.measure_text_width(s, pxf(11.0, scale), FontKind::Regular))
                                .unwrap_or_else(|| s.len() as f32 * pxf(6.2, scale))
                        })
                        .unwrap_or(0.0);
                    let total = pad * 2.0 + icon_slot + lw + sw + side_pad;
                    if total > max_text_w {
                        max_text_w = total;
                    }
                }
                MenuItem::Header(text) => {
                    let hw = renderer
                        .map(|r| r.measure_text_width(text, pxf(11.0, scale), FontKind::SemiBold))
                        .unwrap_or_else(|| text.len() as f32 * pxf(6.5, scale));
                    let total = pad * 2.0 + hw + pxf(24.0, scale);
                    if total > max_text_w {
                        max_text_w = total;
                    }
                }
                MenuItem::Separator => {}
            }
        }

        let w = max_text_w.min(pxf(MAX_W, scale)).ceil() as i32;
        let mut y = pad;
        let mut rows = Vec::with_capacity(items.len());
        for (idx, item) in items.iter().enumerate() {
            let h = match item {
                MenuItem::Action { .. } => row_h,
                MenuItem::Header(_) => hdr_h,
                MenuItem::Separator => sep_h,
            };
            rows.push(RowGeom {
                item_idx: idx,
                y,
                h,
            });
            y += h;
        }
        let h = (y + pad).ceil() as i32;
        (w.max(120), h.max(24), rows)
    }

    unsafe fn paint_menu(hwnd: HWND) {
        let mut client = RECT::default();
        let _ = GetClientRect(hwnd, &mut client);
        let width = (client.right - client.left).max(1) as f32;
        let height = (client.bottom - client.top).max(1) as f32;

        ACTIVE.with(|cell| {
            let mut opt = cell.borrow_mut();
            let Some(m) = opt.as_mut() else {
                return;
            };
            if m.renderer.is_none() {
                m.renderer = D2dRenderer::new(hwnd).ok();
            }
            let Some(r) = m.renderer.as_mut() else {
                return;
            };
            if r.begin_draw().is_err() {
                return;
            }
            let scale = m.scale;
            let pal = m.palette;
            let pad = pxf(OUTER_PAD, scale);

            r.set_use_squircles(m.use_squircles);
            r.clear(ColorF::rgba(0.0, 0.0, 0.0, 0.0));
            r.fill_rounded_gradient_v(RectF::new(0.0, 0.0, width, height), 0.0, pal.bg_top, pal.bg_bot);
            if pal.sheen_top.a > 0.001 {
                let sheen_h = pxf(18.0, scale).min(height * 0.45);
                r.fill_rounded_gradient_v(
                    RectF::new(0.0, 0.0, width, sheen_h),
                    0.0,
                    pal.sheen_top,
                    pal.sheen_top.with_alpha(0.0),
                );
            }
            r.stroke_rounded_gradient_v(
                RectF::new(0.5, 0.5, width - 1.0, height - 1.0),
                pxf(8.0, scale),
                1.0,
                &[(0.0, pal.rim_top), (0.42, pal.rim_mid), (1.0, pal.rim_bot)],
            );

            for rg in &m.rows {
                let item = &m.items[rg.item_idx];
                match item {
                    MenuItem::Separator => {
                        let sy = (rg.y + rg.h * 0.5).round();
                        r.draw_line(
                            pad + pxf(2.0, scale),
                            sy,
                            width - pad - pxf(2.0, scale),
                            sy,
                            pal.separator,
                            1.0,
                        );
                    }
                    MenuItem::Header(text) => {
                        r.draw_text(
                            text,
                            RectF::new(
                                pad + pxf(10.0, scale),
                                rg.y + pxf(2.0, scale),
                                width - pad * 2.0 - pxf(16.0, scale),
                                rg.h - pxf(2.0, scale),
                            ),
                            pxf(10.5, scale),
                            FontKind::SemiBold,
                            Align::Left,
                            pal.muted,
                            true,
                        );
                    }
                    MenuItem::Action {
                        label,
                        shortcut,
                        glyph,
                        checked,
                        danger,
                        ..
                    } => {
                        let rrc = RectF::new(pad, rg.y, width - pad * 2.0, rg.h);
                        let hovered = m.hover == Some(rg.item_idx);
                        if hovered {
                            let hbg = if *danger { pal.danger_hover } else { pal.hover };
                            r.fill_rounded_rect(rrc, pxf(7.0, scale), hbg);
                        }

                        // Leading checkmark or Fluent glyph
                        let icon_rc = RectF::new(
                            rrc.x + pxf(6.0, scale),
                            rrc.y,
                            pxf(22.0, scale),
                            rrc.h,
                        );
                        if *checked {
                            r.draw_text(
                                "\u{E73E}", // CheckMark
                                icon_rc,
                                pxf(12.0, scale),
                                FontKind::Glyph,
                                Align::Center,
                                pal.accent,
                                false,
                            );
                        } else if let Some(g) = glyph {
                            r.draw_text(
                                g,
                                icon_rc,
                                pxf(14.0, scale),
                                FontKind::Glyph,
                                Align::Center,
                                if *danger { pal.danger } else { pal.muted },
                                false,
                            );
                        }

                        let shortcut_w = shortcut
                            .as_deref()
                            .map(|s| {
                                r.measure_text_width(s, pxf(11.0, scale), FontKind::Regular)
                                    + pxf(14.0, scale)
                            })
                            .unwrap_or(0.0);
                        let text_x = rrc.x + pxf(34.0, scale);
                        let text_w = (rrc.x + rrc.w - pxf(10.0, scale) - shortcut_w - text_x).max(40.0);
                        r.draw_text(
                            label,
                            RectF::new(text_x, rrc.y, text_w, rrc.h),
                            pxf(13.0, scale),
                            FontKind::Medium,
                            Align::Left,
                            if *danger { pal.danger } else { pal.text },
                            true,
                        );
                        if let Some(sc) = shortcut {
                            r.draw_text(
                                sc,
                                RectF::new(
                                    rrc.x + rrc.w - shortcut_w - pxf(10.0, scale),
                                    rrc.y,
                                    shortcut_w,
                                    rrc.h,
                                ),
                                pxf(11.0, scale),
                                FontKind::Regular,
                                Align::Right,
                                pal.muted,
                                false,
                            );
                        }
                    }
                }
            }

            let _ = r.end_draw();
        });
    }

    unsafe extern "system" fn menu_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let _ = BeginPaint(hwnd, &mut ps);
                paint_menu(hwnd);
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                let mut need_track = false;
                let changed = ACTIVE.with(|cell| {
                    let mut opt = cell.borrow_mut();
                    let Some(m) = opt.as_mut() else {
                        return false;
                    };
                    if !m.tracking_leave {
                        m.tracking_leave = true;
                        need_track = true;
                    }
                    let next = row_at_y(&m.rows, &m.items, y);
                    if next != m.hover {
                        m.hover = next;
                        true
                    } else {
                        false
                    }
                });
                if need_track {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                }
                if changed {
                    let _ = InvalidateRect(hwnd, None, false);
                }
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                let changed = ACTIVE.with(|cell| {
                    let mut opt = cell.borrow_mut();
                    let Some(m) = opt.as_mut() else {
                        return false;
                    };
                    m.tracking_leave = false;
                    m.hover.take().is_some()
                });
                if changed {
                    let _ = InvalidateRect(hwnd, None, false);
                }
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                ACTIVE.with(|cell| {
                    if let Some(m) = cell.borrow_mut().as_mut() {
                        if let Some(idx) = row_at_y(&m.rows, &m.items, y) {
                            m.hover = Some(idx);
                            m.pressed_on_item = true;
                        } else {
                            m.done = true;
                        }
                    }
                });
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                ACTIVE.with(|cell| {
                    if let Some(m) = cell.borrow_mut().as_mut() {
                        let hit = row_at_y(&m.rows, &m.items, y);
                        if m.pressed_on_item || hit.is_some() {
                            if let Some(idx) = hit {
                                if let MenuItem::Action { id, .. } = m.items[idx] {
                                    m.chosen = Some(id);
                                }
                            }
                            m.done = true;
                        }
                        m.pressed_on_item = false;
                    }
                });
                LRESULT(0)
            }
            WM_RBUTTONDOWN => {
                ACTIVE.with(|cell| {
                    if let Some(m) = cell.borrow_mut().as_mut() {
                        m.done = true;
                    }
                });
                LRESULT(0)
            }
            WM_KEYDOWN => {
                let vk = wparam.0 as u16;
                let changed = ACTIVE.with(|cell| {
                    let mut opt = cell.borrow_mut();
                    let Some(m) = opt.as_mut() else {
                        return false;
                    };
                    if vk == VK_ESCAPE.0 {
                        m.done = true;
                        false
                    } else if vk == VK_DOWN.0 {
                        m.hover = step_selection(&m.items, m.hover, 1);
                        true
                    } else if vk == VK_UP.0 {
                        m.hover = step_selection(&m.items, m.hover, -1);
                        true
                    } else if vk == VK_RETURN.0 {
                        if let Some(idx) = m.hover {
                            if let MenuItem::Action { id, .. } = m.items[idx] {
                                m.chosen = Some(id);
                            }
                        }
                        m.done = true;
                        false
                    } else {
                        false
                    }
                });
                if changed {
                    let _ = InvalidateRect(hwnd, None, false);
                }
                LRESULT(0)
            }
            WM_ACTIVATE => {
                if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE {
                    let now = GetTickCount64();
                    ACTIVE.with(|cell| {
                        if let Some(m) = cell.borrow_mut().as_mut() {
                            if now.saturating_sub(m.shown_tick) >= 80 {
                                m.done = true;
                            }
                        }
                    });
                }
                LRESULT(0)
            }
            WM_CANCELMODE => {
                ACTIVE.with(|cell| {
                    if let Some(m) = cell.borrow_mut().as_mut() {
                        m.done = true;
                    }
                });
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    /// Displays a modal, theme-synced Direct2D glass popup menu anchored at `pt`.
    /// Returns the chosen `MenuItem::Action` ID, or `None` if dismissed.
    ///
    /// # Safety
    /// Must be called on the UI thread with no app state mutexes held.
    pub unsafe fn show_popup_menu(
        owner: HWND,
        pt: POINT,
        align: MenuAlign,
        preset: ThemePreset,
        sys_mode: ThemeMode,
        accent: RgbColor,
        items: &[MenuItem],
    ) -> Option<usize> {
        if items.is_empty() {
            return None;
        }
        ensure_class_registered();

        let eff_mode = preset.effective_mode(sys_mode);
        let palette = MenuPalette::from_preset(preset, sys_mode, accent);
        let scale = dpi_scale(owner);

        // Compute monitor work area for clamping.
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        let (wl, wt, wr, wb) = if GetMonitorInfoW(mon, &mut mi).as_bool() {
            (
                mi.rcWork.left,
                mi.rcWork.top,
                mi.rcWork.right,
                mi.rcWork.bottom,
            )
        } else {
            (0, 0, 1920, 1080)
        };

        let hinst = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
        let cls_w = to_wide(MENU_CLASS);
        let (w, h, rows) = measure_menu_size(None, items, scale);
        let (x, y) = compute_menu_rect(pt.x, pt.y, w, h, align, wl, wt, wr, wb);

        let Ok(popup) = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            PCWSTR(cls_w.as_ptr()),
            PCWSTR::null(),
            WS_POPUP,
            x,
            y,
            w,
            h,
            owner,
            None,
            hinst,
            None,
        ) else {
            return None;
        };

        // Re-measure with actual DirectWrite metrics if available.
        let renderer = D2dRenderer::new(popup).ok();
        let (exact_w, exact_h, exact_rows) = if let Some(ref r) = renderer {
            measure_menu_size(Some(r), items, scale)
        } else {
            (w, h, rows)
        };
        let (ex, ey) = compute_menu_rect(pt.x, pt.y, exact_w, exact_h, align, wl, wt, wr, wb);
        let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowPos(
            popup,
            windows::Win32::UI::WindowsAndMessaging::HWND_TOPMOST,
            ex,
            ey,
            exact_w,
            exact_h,
            windows::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE,
        );
        if let Some(mut r) = renderer {
            let _ = r.resize(exact_w as u32, exact_h as u32);
            ACTIVE.with(|cell| {
                *cell.borrow_mut() = Some(ActiveMenu {
                    items: items.to_vec(),
                    rows: exact_rows,
                    palette,
                    use_squircles: preset.use_squircles(),
                    scale,
                    hover: None,
                    chosen: None,
                    done: false,
                    shown_tick: GetTickCount64(),
                    renderer: Some(r),
                    tracking_leave: false,
                    pressed_on_item: false,
                });
            });
        } else {
            ACTIVE.with(|cell| {
                *cell.borrow_mut() = Some(ActiveMenu {
                    items: items.to_vec(),
                    rows: exact_rows,
                    palette,
                    use_squircles: preset.use_squircles(),
                    scale,
                    hover: None,
                    chosen: None,
                    done: false,
                    shown_tick: GetTickCount64(),
                    renderer: None,
                    tracking_leave: false,
                    pressed_on_item: false,
                });
            });
        }

        apply_acrylic_glass(
            popup,
            eff_mode,
            preset.backdrop(),
            preset.dwm_border_colorref(eff_mode),
        );
        let _ = ShowWindow(popup, SW_SHOW);
        let _ = SetForegroundWindow(popup);
        let _ = InvalidateRect(popup, None, false);

        // Drain any stale click messages before entering the modal loop.
        let mut msg: MSG = zeroed();
        while PeekMessageW(&mut msg, popup, 0, 0, PM_REMOVE).as_bool() {
            if msg.message == WM_QUIT {
                PostQuitMessage(msg.wParam.0 as i32);
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        loop {
            let done = ACTIVE.with(|cell| cell.borrow().as_ref().map(|m| m.done).unwrap_or(true));
            if done {
                break;
            }
            if !GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if msg.message == WM_QUIT {
                    PostQuitMessage(msg.wParam.0 as i32);
                }
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let chosen = ACTIVE.with(|cell| {
            let mut active = cell.borrow_mut().take();
            if let Some(ref mut m) = active {
                if let Some(ref mut r) = m.renderer {
                    r.release_target();
                }
                m.chosen
            } else {
                None
            }
        });
        let _ = DestroyWindow(popup);
        chosen
    }
}

#[cfg(windows)]
pub use imp::show_popup_menu;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::DEFAULT_ACCENT_RGB;

    #[test]
    fn compute_menu_rect_respects_all_alignments_and_clamps() {
        assert_eq!(compute_menu_rect(100, 100, 200, 150, MenuAlign::TopLeft, 0, 0, 1920, 1080), (100, 100));
        assert_eq!(compute_menu_rect(500, 500, 200, 150, MenuAlign::BottomRight, 0, 0, 1920, 1080), (300, 350));
        assert_eq!(compute_menu_rect(500, 500, 200, 150, MenuAlign::TopRight, 0, 0, 1920, 1080), (300, 500));
        assert_eq!(compute_menu_rect(500, 500, 200, 150, MenuAlign::BottomLeft, 0, 0, 1920, 1080), (500, 350));
        // Edge clamping
        assert_eq!(compute_menu_rect(1910, 1070, 200, 150, MenuAlign::TopLeft, 0, 0, 1920, 1080), (1714, 924));
        assert_eq!(compute_menu_rect(2, 2, 200, 150, MenuAlign::BottomRight, 0, 0, 1920, 1080), (6, 6));
    }

    #[test]
    fn menu_palettes_maintain_contrast_for_all_presets() {
        for &preset in ThemePreset::ALL {
            for mode in [ThemeMode::Dark, ThemeMode::Light] {
                let p = MenuPalette::from_preset(preset, mode, DEFAULT_ACCENT_RGB);
                let bg_lum = 0.2126 * p.bg_top.r + 0.7152 * p.bg_top.g + 0.0722 * p.bg_top.b;
                let tx_lum = 0.2126 * p.text.r + 0.7152 * p.text.g + 0.0722 * p.text.b;
                assert!(
                    (tx_lum - bg_lum).abs() > 0.4,
                    "low menu contrast for {preset:?} in {mode:?}: bg={bg_lum} tx={tx_lum}"
                );
            }
        }
    }

    #[test]
    fn menu_item_builders_work() {
        let it = MenuItem::action(42, "Delete")
            .with_shortcut("Del")
            .with_glyph("\u{E74D}")
            .with_checked(false)
            .with_danger(true);
        assert!(it.is_selectable());
        assert!(!MenuItem::separator().is_selectable());
        assert!(!MenuItem::header("Sort").is_selectable());
    }
}
