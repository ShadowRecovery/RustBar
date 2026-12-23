//! Native Win32 + Direct2D OLED Obsidian UI for `WinLite-Setup.exe`.

use crate::engine::{run_install, run_uninstall, schedule_self_delete, shell_launch};
use crate::plan::{InstallMode, InstallOptions};
use parking_lot::Mutex;
use std::cell::RefCell;
use std::mem::zeroed;
use win_lite_core::d2d::{Align, ColorF, D2dRenderer, FontKind, RectF};
use win_lite_core::i18n::{
    available_settings, set_active_language, setting_display_label, tr,
};
use win_lite_core::popup_menu::{show_popup_menu, MenuAlign, MenuItem};
use win_lite_core::theme::{
    derive_accent_colors, dwm_window_config, is_theme_setting_change, win as theme_win,
    BackdropKind, ThemeMode, ThemePreset,
};
use win_lite_core::win_util::{apply_acrylic_glass, px, pxf, to_wide};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, ClientToScreen, EndPaint, GetStockObject, InvalidateRect, BLACK_BRUSH, HBRUSH,
    PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    GetDpiForSystem, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClientRect,
    GetMessageW, GetSystemMetrics, LoadCursorW, LoadIconW, LoadImageW, PostQuitMessage,
    RegisterClassW, SendMessageW, SetWindowTextW, ShowWindow, TranslateMessage, CS_HREDRAW,
    CS_VREDRAW, HICON,
    ICON_BIG, ICON_SMALL, IDC_ARROW, IDI_APPLICATION, IMAGE_ICON, LR_DEFAULTCOLOR, MSG,
    SM_CXSCREEN, SM_CYSCREEN, SW_SHOW, WM_APP, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND,
    WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_PAINT, WM_SETICON, WM_SETTINGCHANGE, WNDCLASSW, WS_CAPTION,
    WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU,
};

const WINDOW_CLASS_NAME: &str = "WinLiteSetupClass";
const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_THEMECHANGED: u32 = 0x031A;
const WM_APP_PROGRESS: u32 = WM_APP + 1;

const BASE_W: i32 = 620;
const BASE_H: i32 = 568;

static STATE: Mutex<Option<AppState>> = Mutex::new(None);

thread_local! {
    static D2D: RefCell<Option<D2dRenderer>> = const { RefCell::new(None) };
    static TRACK_LEAVE: RefCell<bool> = const { RefCell::new(false) };
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Ready,
    Running,
    Done,
    Error,
}

#[derive(Clone, Copy)]
enum Action {
    ToggleQuickSearch,
    ToggleExplorer,
    ToggleTaskbar,
    ToggleAutoStart,
    ToggleDesktopShortcut,
    ToggleLaunchAfter,
    ToggleRemoveData,
    OpenLanguageMenu(RECT),
    StartWork,
    OpenSettings,
    CloseWindow,
}

#[derive(Clone)]
struct HitRect {
    rect: RECT,
    action: Action,
}

struct AppPalette {
    bg_top: ColorF,
    bg_bot: ColorF,
    card_top: ColorF,
    card_bot: ColorF,
    hover: ColorF,
    hairline: ColorF,
    text: ColorF,
    muted: ColorF,
    accent: ColorF,
    accent_text: ColorF,
    danger: ColorF,
    ok: ColorF,
    toggle_off: ColorF,
    toggle_knob: ColorF,
    sheen_top: ColorF,
    rim_top: ColorF,
    rim_mid: ColorF,
    rim_bot: ColorF,
}

impl AppPalette {
    fn oled_obsidian() -> Self {
        let (acc_p, _) =
            derive_accent_colors(ThemePreset::OledObsidian.meta().swatch_accent, ThemeMode::Dark);
        Self {
            bg_top: ColorF::hex_alpha(0x000000, 1.0),
            bg_bot: ColorF::hex_alpha(0x000000, 1.0),
            card_top: ColorF::hex_alpha(0x111114, 1.0),
            card_bot: ColorF::hex_alpha(0x0D0D10, 1.0),
            hover: ColorF::hex_alpha(0x1A1A1F, 1.0),
            hairline: ColorF::hex_alpha(0x27272A, 0.95),
            text: ColorF::hex_alpha(0xF4F4F5, 0.98),
            muted: ColorF::hex_alpha(0xA1A1AA, 0.92),
            accent: ColorF::from_rgb(acc_p, 1.0),
            accent_text: ColorF::hex_alpha(0x0B0E14, 0.98),
            danger: ColorF::hex_alpha(0xEF4444, 0.95),
            ok: ColorF::hex_alpha(0x22C55E, 0.95),
            toggle_off: ColorF::hex_alpha(0x27272A, 1.0),
            toggle_knob: ColorF::hex_alpha(0xFFFFFF, 0.96),
            sheen_top: ColorF::rgb_u8(255, 255, 255, 0.0),
            rim_top: ColorF::hex_alpha(0x27272A, 0.95),
            rim_mid: ColorF::hex_alpha(0x27272A, 0.70),
            rim_bot: ColorF::hex_alpha(0x27272A, 0.55),
        }
    }
}

struct AppState {
    opts: InstallOptions,
    phase: Phase,
    progress: f32,
    status: String,
    error_msg: String,
    needs_self_delete: bool,
    hover_idx: Option<usize>,
    hitboxes: Vec<HitRect>,
}

fn load_embedded_icon(size: i32) -> HICON {
    unsafe {
        let hinst = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
        if let Ok(h) = LoadImageW(
            hinst,
            PCWSTR(1 as *const u16),
            IMAGE_ICON,
            size,
            size,
            LR_DEFAULTCOLOR,
        ) {
            if !h.0.is_null() {
                return HICON(h.0);
            }
        }
        LoadIconW(None, IDI_APPLICATION).unwrap_or_default()
    }
}

unsafe fn sync_theme(hwnd: HWND) {
    let preset = ThemePreset::OledObsidian;
    let eff = preset.effective_mode(ThemeMode::Dark);
    let cfg = dwm_window_config(preset, eff);
    theme_win::apply_native_menu_theme(eff);
    apply_acrylic_glass(hwnd, eff, BackdropKind::None, cfg.colors.border_colorref);
    let caption: u32 = cfg.colors.caption_colorref;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWINDOWATTRIBUTE(35),
        &caption as *const _ as *const _,
        std::mem::size_of::<u32>() as u32,
    );
    let caption_text: u32 = 0x00F5_F4F4; // #F4F4F5 in COLORREF BGR
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWINDOWATTRIBUTE(36),
        &caption_text as *const _ as *const _,
        std::mem::size_of::<u32>() as u32,
    );
    let _ = InvalidateRect(hwnd, None, false);
}

fn spawn_worker(hwnd: HWND, opts: InstallOptions) {
    let hwnd_raw = hwnd.0 as isize;
    std::thread::spawn(move || {
        let notify = |p: f32, msg: &str| {
            if let Some(s) = STATE.lock().as_mut() {
                s.progress = p.clamp(0.0, 1.0);
                s.status = msg.to_string();
            }
            unsafe {
                let _ = SendMessageW(
                    HWND(hwnd_raw as *mut _),
                    WM_APP_PROGRESS,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        };

        let mut progress_cb = |p: f32, msg: &str| notify(p, msg);
        match opts.mode {
            InstallMode::Uninstall => match run_uninstall(&opts, &mut progress_cb) {
                Ok(needs_self_delete) => {
                    if let Some(s) = STATE.lock().as_mut() {
                        s.phase = Phase::Done;
                        s.progress = 1.0;
                        s.needs_self_delete = needs_self_delete;
                        s.status = tr(
                            "setup.done_uninstall",
                            "Win-Lite has been uninstalled and Windows defaults restored.",
                        );
                    }
                }
                Err(e) => {
                    if let Some(s) = STATE.lock().as_mut() {
                        s.phase = Phase::Error;
                        s.error_msg = e;
                        s.status = "Uninstall failed.".to_string();
                    }
                }
            },
            InstallMode::Install | InstallMode::VerifyBundle => {
                match run_install(&opts, &mut progress_cb) {
                    Ok(summary) => {
                        if let Some(s) = STATE.lock().as_mut() {
                            s.phase = Phase::Done;
                            s.progress = 1.0;
                            s.status = format!(
                                "Installed {} apps ({:.1} MB) to {}",
                                summary.files_written,
                                summary.total_bytes as f64 / (1024.0 * 1024.0),
                                summary.bin_dir.display()
                            );
                        }
                    }
                    Err(e) => {
                        if let Some(s) = STATE.lock().as_mut() {
                            s.phase = Phase::Error;
                            s.error_msg = e;
                            s.status = "Installation failed.".to_string();
                        }
                    }
                }
            }
        }
        unsafe {
            let _ = SendMessageW(
                HWND(hwnd_raw as *mut _),
                WM_APP_PROGRESS,
                WPARAM(0),
                LPARAM(0),
            );
        }
    });
}

unsafe fn handle_action(hwnd: HWND, action: Action) {
    let mut start_opts: Option<InstallOptions> = None;
    let mut open_settings_exe = None;
    let mut close_now = false;
    let mut self_delete_dir = None;
    let mut open_lang_menu: Option<RECT> = None;

    {
        let mut guard = STATE.lock();
        let Some(s) = guard.as_mut() else {
            return;
        };
        match action {
            Action::ToggleQuickSearch if s.phase == Phase::Ready => {
                s.opts.install_quicksearch = !s.opts.install_quicksearch;
            }
            Action::ToggleExplorer if s.phase == Phase::Ready => {
                s.opts.install_explorer = !s.opts.install_explorer;
            }
            Action::ToggleTaskbar if s.phase == Phase::Ready => {
                s.opts.install_taskbar = !s.opts.install_taskbar;
            }
            Action::ToggleAutoStart if s.phase == Phase::Ready => {
                s.opts.start_with_windows = !s.opts.start_with_windows;
            }
            Action::ToggleDesktopShortcut if s.phase == Phase::Ready => {
                s.opts.create_desktop_shortcut = !s.opts.create_desktop_shortcut;
            }
            Action::ToggleLaunchAfter if s.phase == Phase::Ready => {
                s.opts.launch_after_install = !s.opts.launch_after_install;
            }
            Action::ToggleRemoveData if s.phase == Phase::Ready => {
                s.opts.remove_user_data = !s.opts.remove_user_data;
            }
            Action::OpenLanguageMenu(pill_rc) if s.phase == Phase::Ready => {
                open_lang_menu = Some(pill_rc);
            }
            Action::StartWork if s.phase == Phase::Ready => {
                if s.opts.mode == InstallMode::Install && !s.opts.any_component_selected() {
                    s.status = tr("setup.select_one", "Select at least one component to install.");
                } else {
                    s.phase = Phase::Running;
                    s.progress = 0.02;
                    s.error_msg.clear();
                    start_opts = Some(s.opts.clone());
                }
            }
            Action::OpenSettings => {
                open_settings_exe = Some(s.opts.install_dir.join("bin").join("win-lite-settings.exe"));
                close_now = true;
            }
            Action::CloseWindow => {
                if s.phase != Phase::Running {
                    if s.phase == Phase::Done && s.needs_self_delete {
                        self_delete_dir = Some(s.opts.install_dir.clone());
                    }
                    close_now = true;
                }
            }
            _ => {}
        }
    }

    if let Some(pill_rc) = open_lang_menu {
        let (current_lang, is_uninstall) = {
            let g = STATE.lock();
            match g.as_ref() {
                Some(s) => (s.opts.language.clone(), s.opts.mode == InstallMode::Uninstall),
                None => return,
            }
        };
        let langs = available_settings();
        let mut items: Vec<MenuItem> = Vec::with_capacity(langs.len() + 1);
        for (idx, lang) in langs.iter().enumerate() {
            if idx == 1 {
                items.push(MenuItem::separator());
            }
            items.push(
                MenuItem::action(idx, setting_display_label(lang))
                    .with_checked(*lang == current_lang),
            );
        }
        let mut pt = POINT {
            x: pill_rc.right,
            y: pill_rc.bottom + 4,
        };
        let _ = ClientToScreen(hwnd, &mut pt);
        if let Some(chosen_idx) = show_popup_menu(
            hwnd,
            pt,
            MenuAlign::TopRight,
            ThemePreset::OledObsidian,
            ThemeMode::Dark,
            ThemePreset::OledObsidian.meta().swatch_accent,
            &items,
        ) {
            if let Some(chosen) = langs.get(chosen_idx) {
                if let Some(s) = STATE.lock().as_mut() {
                    s.opts.language = chosen.clone();
                }
                set_active_language(chosen.clone());
                let title = if is_uninstall {
                    tr("setup.uninstall_title", "Uninstall Win-Lite")
                } else {
                    tr("setup.title", "Win-Lite Setup")
                };
                let title_w = to_wide(&title);
                let _ = SetWindowTextW(hwnd, PCWSTR(title_w.as_ptr()));
                let _ = InvalidateRect(hwnd, None, false);
            }
        }
        return;
    }
    if let Some(opts) = start_opts {
        let _ = InvalidateRect(hwnd, None, false);
        spawn_worker(hwnd, opts);
        return;
    }
    if let Some(exe) = open_settings_exe {
        shell_launch(&exe, None);
    }
    if let Some(dir) = self_delete_dir {
        schedule_self_delete(&dir);
    }
    if close_now {
        PostQuitMessage(0);
    } else {
        let _ = InvalidateRect(hwnd, None, false);
    }
}

fn hit_test(hitboxes: &[HitRect], x: i32, y: i32) -> Option<usize> {
    hitboxes
        .iter()
        .position(|h| x >= h.rect.left && x < h.rect.right && y >= h.rect.top && y < h.rect.bottom)
}

#[allow(clippy::too_many_arguments)]
fn draw_toggle_row(
    r: &D2dRenderer,
    hitboxes: &mut Vec<HitRect>,
    hover_idx: Option<usize>,
    pal: &AppPalette,
    scale: f32,
    x: f32,
    y: f32,
    w: f32,
    title: &str,
    subtitle: &str,
    enabled: bool,
    interactive: bool,
    action: Action,
) -> f32 {
    let h = pxf(46.0, scale);
    let rc = RectF::new(x, y, w, h);
    let idx = hitboxes.len();
    if interactive {
        hitboxes.push(HitRect {
            rect: rc.to_rect(),
            action,
        });
    }
    let hovered = interactive && hover_idx == Some(idx);
    r.draw_liquid_glass_panel(
        rc,
        pxf(10.0, scale),
        if hovered { pal.hover } else { pal.card_top },
        if hovered { pal.card_top } else { pal.card_bot },
        pal.sheen_top,
        pal.rim_top,
        pal.rim_mid,
        pal.rim_bot,
    );
    r.draw_text(
        title,
        RectF::new(x + pxf(14.0, scale), y + pxf(6.0, scale), w - pxf(76.0, scale), pxf(18.0, scale)),
        pxf(12.5, scale),
        FontKind::SemiBold,
        Align::Left,
        pal.text,
        true,
    );
    r.draw_text(
        subtitle,
        RectF::new(x + pxf(14.0, scale), y + pxf(24.0, scale), w - pxf(76.0, scale), pxf(16.0, scale)),
        pxf(10.5, scale),
        FontKind::Regular,
        Align::Left,
        pal.muted,
        true,
    );

    let tw = pxf(36.0, scale);
    let th = pxf(20.0, scale);
    let tx = x + w - tw - pxf(14.0, scale);
    let ty = y + (h - th) * 0.5;
    r.fill_rounded_rect(
        RectF::new(tx, ty, tw, th),
        th * 0.5,
        if enabled { pal.accent } else { pal.toggle_off },
    );
    let kr = th * 0.5 - pxf(3.0, scale);
    let kx = if enabled {
        tx + tw - kr - pxf(3.0, scale)
    } else {
        tx + kr + pxf(3.0, scale)
    };
    r.fill_circle(kx, ty + th * 0.5, kr, pal.toggle_knob);
    y + h + pxf(7.0, scale)
}

#[allow(clippy::too_many_arguments)]
fn draw_button(
    r: &D2dRenderer,
    hitboxes: &mut Vec<HitRect>,
    hover_idx: Option<usize>,
    pal: &AppPalette,
    scale: f32,
    rc: RectF,
    label: &str,
    primary: bool,
    danger: bool,
    enabled: bool,
    action: Action,
) {
    let idx = hitboxes.len();
    if enabled {
        hitboxes.push(HitRect {
            rect: rc.to_rect(),
            action,
        });
    }
    let hovered = enabled && hover_idx == Some(idx);
    let bg = if !enabled {
        pal.card_bot
    } else if danger {
        if hovered {
            pal.danger
        } else {
            pal.danger.with_alpha(0.84)
        }
    } else if primary {
        if hovered {
            pal.accent
        } else {
            pal.accent.with_alpha(0.90)
        }
    } else if hovered {
        pal.hover
    } else {
        pal.card_top
    };
    r.fill_rounded_rect(rc, pxf(10.0, scale), bg);
    if !primary && !danger {
        r.stroke_rounded_rect(rc, pxf(10.0, scale), pal.hairline, 1.0);
    }
    let fg = if !enabled {
        pal.muted
    } else if danger {
        ColorF::rgb_u8(255, 255, 255, 0.98)
    } else if primary {
        pal.accent_text
    } else {
        pal.text
    };
    r.draw_text(
        label,
        rc,
        pxf(12.5, scale),
        FontKind::SemiBold,
        Align::Center,
        fg,
        false,
    );
}

unsafe fn paint(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let _ = BeginPaint(hwnd, &mut ps);

    let mut cr = RECT::default();
    let _ = GetClientRect(hwnd, &mut cr);
    let width = (cr.right - cr.left).max(1) as f32;
    let height = (cr.bottom - cr.top).max(1) as f32;
    let scale = win_lite_core::win_util::dpi_scale(hwnd);

    let snap = {
        let g = STATE.lock();
        let Some(s) = g.as_ref() else {
            let _ = EndPaint(hwnd, &ps);
            return;
        };
        (
            s.opts.clone(),
            s.phase,
            s.progress,
            s.status.clone(),
            s.error_msg.clone(),
            s.hover_idx,
        )
    };
    let (opts, phase, progress, status, error_msg, hover_idx) = snap;
    let pal = AppPalette::oled_obsidian();
    let mut hitboxes = Vec::with_capacity(12);

    D2D.with(|cell| {
        let mut opt = cell.borrow_mut();
        if opt.is_none() {
            *opt = D2dRenderer::new(hwnd).ok();
        }
        let Some(r) = opt.as_mut() else {
            return;
        };
        if r.begin_draw().is_err() {
            return;
        }
        r.set_use_squircles(ThemePreset::OledObsidian.use_squircles());
        r.clear(pal.bg_top);
        r.fill_rounded_gradient_v(RectF::new(0.0, 0.0, width, height), 0.0, pal.bg_top, pal.bg_bot);

        let pad = pxf(24.0, scale);
        let cw = (width - pad * 2.0).max(200.0);
        let mut y = pxf(20.0, scale);

        let is_uninstall = opts.mode == InstallMode::Uninstall;
        let title = if is_uninstall {
            tr("setup.uninstall_title", "Uninstall Win-Lite")
        } else {
            tr("setup.title", "Win-Lite Setup")
        };
        let subtitle = if is_uninstall {
            tr(
                "setup.uninstall_subtitle",
                "Restores native Windows Taskbar, File Explorer & Search defaults",
            )
        } else {
            tr(
                "setup.subtitle",
                "Native Rust shell suite · Per-user install (no admin required)",
            )
        };

        let ver_label = format!(
            "v{} • {}",
            env!("CARGO_PKG_VERSION"),
            win_lite_core::win_util::target_arch_label()
        );
        let ver_w = pxf(104.0, scale);
        let lang_label = format!("{} ▾", setting_display_label(&opts.language));
        let lang_w = pxf(138.0, scale);
        let pill_gap = pxf(8.0, scale);
        r.draw_text(
            &title,
            RectF::new(
                pad,
                y,
                cw - ver_w - lang_w - pill_gap - pxf(10.0, scale),
                pxf(30.0, scale),
            ),
            pxf(22.0, scale),
            FontKind::Bold,
            Align::Left,
            pal.text,
            true,
        );
        let lang_rc = RectF::new(
            pad + cw - ver_w - pill_gap - lang_w,
            y + pxf(4.0, scale),
            lang_w,
            pxf(22.0, scale),
        );
        let lang_rect = RECT {
            left: lang_rc.x as i32,
            top: lang_rc.y as i32,
            right: (lang_rc.x + lang_rc.w) as i32,
            bottom: (lang_rc.y + lang_rc.h) as i32,
        };
        let lang_idx = hitboxes.len();
        if phase == Phase::Ready {
            hitboxes.push(HitRect {
                rect: lang_rect,
                action: Action::OpenLanguageMenu(lang_rect),
            });
        }
        let lang_hovered = phase == Phase::Ready && hover_idx == Some(lang_idx);
        r.fill_rounded_rect(
            lang_rc,
            pxf(11.0, scale),
            if lang_hovered { pal.hover } else { pal.card_top },
        );
        r.stroke_rounded_rect(
            lang_rc,
            pxf(11.0, scale),
            if lang_hovered { pal.accent } else { pal.hairline },
            1.0,
        );
        r.draw_text(
            &lang_label,
            lang_rc,
            pxf(10.0, scale),
            FontKind::Medium,
            Align::Center,
            pal.text,
            true,
        );
        let ver_rc = RectF::new(pad + cw - ver_w, y + pxf(4.0, scale), ver_w, pxf(22.0, scale));
        r.fill_rounded_rect(ver_rc, pxf(11.0, scale), pal.accent.with_alpha(0.14));
        r.stroke_rounded_rect(ver_rc, pxf(11.0, scale), pal.accent.with_alpha(0.55), 1.0);
        r.draw_text(
            &ver_label,
            ver_rc,
            pxf(10.5, scale),
            FontKind::SemiBold,
            Align::Center,
            pal.accent,
            false,
        );
        y += pxf(30.0, scale);
        r.draw_text(
            &subtitle,
            RectF::new(pad, y, cw, pxf(18.0, scale)),
            pxf(11.5, scale),
            FontKind::Regular,
            Align::Left,
            pal.muted,
            true,
        );
        y += pxf(28.0, scale);

        // Destination / Summary card
        let dest_h = pxf(44.0, scale);
        let dest_rc = RectF::new(pad, y, cw, dest_h);
        r.draw_liquid_glass_panel(
            dest_rc,
            pxf(10.0, scale),
            pal.card_top,
            pal.card_bot,
            pal.sheen_top,
            pal.rim_top,
            pal.rim_mid,
            pal.rim_bot,
        );
        let dest_lbl = if is_uninstall {
            format!(
                "{} {}",
                tr("setup.install_folder", "Install folder:"),
                opts.install_dir.display()
            )
        } else {
            format!(
                "{} {}\\bin",
                tr("setup.install_to", "Install to:"),
                opts.install_dir.display()
            )
        };
        r.draw_text(
            &dest_lbl,
            RectF::new(pad + pxf(14.0, scale), y, cw - pxf(28.0, scale), dest_h),
            pxf(11.5, scale),
            FontKind::Medium,
            Align::Left,
            pal.text,
            true,
        );
        y += dest_h + pxf(12.0, scale);

        let interactive = phase == Phase::Ready;
        if is_uninstall {
            let info_h = pxf(128.0, scale);
            let info_rc = RectF::new(pad, y, cw, info_h);
            r.draw_liquid_glass_panel(
                info_rc,
                pxf(10.0, scale),
                pal.card_top,
                pal.card_bot,
                pal.sheen_top,
                pal.rim_top,
                pal.rim_mid,
                pal.rim_bot,
            );
            let lines = [
                tr("setup.uninstall_line_1", "• Stops QuickSearch, Rust Explorer, Rust Taskbar & Settings"),
                tr("setup.uninstall_line_2", "• Restores native Windows taskbar and search box defaults"),
                tr("setup.uninstall_line_3", "• Restores HKCU folder & drive associations safely"),
                tr("setup.uninstall_line_4", "• Removes Start Menu, Startup, Desktop & Installed Apps entries"),
            ];
            let mut ly = y + pxf(16.0, scale);
            for line in lines {
                r.draw_text(
                    &line,
                    RectF::new(pad + pxf(16.0, scale), ly, cw - pxf(32.0, scale), pxf(20.0, scale)),
                    pxf(11.5, scale),
                    FontKind::Regular,
                    Align::Left,
                    pal.text,
                    true,
                );
                ly += pxf(24.0, scale);
            }
            y += info_h + pxf(12.0, scale);

            y = draw_toggle_row(
                r,
                &mut hitboxes,
                hover_idx,
                &pal,
                scale,
                pad,
                y,
                cw,
                &tr("setup.remove_data_title", "Also remove saved themes & configuration"),
                &tr("setup.remove_data_desc", "Deletes theme.json, custom_theme.json & app config files"),
                opts.remove_user_data,
                interactive,
                Action::ToggleRemoveData,
            );
        } else {
            y = draw_toggle_row(
                r,
                &mut hitboxes,
                hover_idx,
                &pal,
                scale,
                pad,
                y,
                cw,
                &tr("setup.qs_title", "QuickSearch & Start Menu"),
                &tr("setup.qs_desc", "Spotlight search, Start Menu & folder context search"),
                opts.install_quicksearch,
                interactive,
                Action::ToggleQuickSearch,
            );
            y = draw_toggle_row(
                r,
                &mut hitboxes,
                hover_idx,
                &pal,
                scale,
                pad,
                y,
                cw,
                &tr("setup.explorer_title", "Rust Explorer"),
                &tr("setup.explorer_desc", "Lightweight file explorer + default HKCU folder & drive handler"),
                opts.install_explorer,
                interactive,
                Action::ToggleExplorer,
            );
            y = draw_toggle_row(
                r,
                &mut hitboxes,
                hover_idx,
                &pal,
                scale,
                pad,
                y,
                cw,
                &tr("setup.taskbar_title", "Rust Taskbar"),
                &tr("setup.taskbar_desc", "Native-style taskbar, flyouts & hidden tray overflow"),
                opts.install_taskbar,
                interactive,
                Action::ToggleTaskbar,
            );
            y = draw_toggle_row(
                r,
                &mut hitboxes,
                hover_idx,
                &pal,
                scale,
                pad,
                y,
                cw,
                &tr("setup.autostart_title", "Start with Windows"),
                &tr("setup.autostart_desc", "Launch QuickSearch & Rust Taskbar automatically at sign-in"),
                opts.start_with_windows,
                interactive,
                Action::ToggleAutoStart,
            );
            y = draw_toggle_row(
                r,
                &mut hitboxes,
                hover_idx,
                &pal,
                scale,
                pad,
                y,
                cw,
                &tr("setup.desktop_title", "Create Desktop shortcuts"),
                &tr("setup.desktop_desc", "Add Rust Explorer & Win-Lite Settings to your Desktop"),
                opts.create_desktop_shortcut,
                interactive,
                Action::ToggleDesktopShortcut,
            );
            y = draw_toggle_row(
                r,
                &mut hitboxes,
                hover_idx,
                &pal,
                scale,
                pad,
                y,
                cw,
                &tr("setup.launch_title", "Launch Win-Lite after install"),
                &tr("setup.launch_desc", "Start the suite & open Settings immediately when done"),
                opts.launch_after_install,
                interactive,
                Action::ToggleLaunchAfter,
            );
        }

        // Progress / status strip
        let status_y = (height - pxf(98.0, scale)).max(y + pxf(6.0, scale));
        if phase == Phase::Running || phase == Phase::Done || phase == Phase::Error {
            let track = RectF::new(pad, status_y, cw, pxf(6.0, scale));
            r.fill_rounded_rect(track, 3.0, pal.toggle_off);
            let fill_w = (cw * progress.clamp(0.0, 1.0)).max(6.0);
            let bar_col = match phase {
                Phase::Done => pal.ok,
                Phase::Error => pal.danger,
                _ => pal.accent,
            };
            r.fill_rounded_rect(RectF::new(pad, status_y, fill_w, pxf(6.0, scale)), 3.0, bar_col);
        }
        let msg = if phase == Phase::Error && !error_msg.is_empty() {
            format!("{status} {error_msg}")
        } else {
            status
        };
        if !msg.is_empty() {
            r.draw_text(
                &msg,
                RectF::new(pad, status_y + pxf(10.0, scale), cw, pxf(22.0, scale)),
                pxf(11.0, scale),
                FontKind::Medium,
                Align::Left,
                if phase == Phase::Error {
                    pal.danger
                } else if phase == Phase::Done {
                    pal.ok
                } else {
                    pal.muted
                },
                true,
            );
        }

        // Footer buttons
        let btn_h = pxf(36.0, scale);
        let btn_y = height - btn_h - pxf(20.0, scale);
        let btn_gap = pxf(10.0, scale);
        let right_w = pxf(168.0, scale);
        let left_w = pxf(120.0, scale);
        let right_x = pad + cw - right_w;
        let left_x = right_x - btn_gap - left_w;

        match phase {
            Phase::Ready => {
                draw_button(
                    r,
                    &mut hitboxes,
                    hover_idx,
                    &pal,
                    scale,
                    RectF::new(left_x, btn_y, left_w, btn_h),
                    &tr("common.cancel", "Cancel"),
                    false,
                    false,
                    true,
                    Action::CloseWindow,
                );
                draw_button(
                    r,
                    &mut hitboxes,
                    hover_idx,
                    &pal,
                    scale,
                    RectF::new(right_x, btn_y, right_w, btn_h),
                    &if is_uninstall {
                        tr("setup.btn_uninstall", "Uninstall & Restore")
                    } else {
                        tr("setup.btn_install", "Install Win-Lite")
                    },
                    !is_uninstall,
                    is_uninstall,
                    true,
                    Action::StartWork,
                );
            }
            Phase::Running => {
                draw_button(
                    r,
                    &mut hitboxes,
                    hover_idx,
                    &pal,
                    scale,
                    RectF::new(right_x, btn_y, right_w, btn_h),
                    &if is_uninstall {
                        tr("setup.btn_restoring", "Restoring...")
                    } else {
                        tr("setup.btn_installing", "Installing...")
                    },
                    !is_uninstall,
                    is_uninstall,
                    false,
                    Action::StartWork,
                );
            }
            Phase::Done => {
                if !is_uninstall {
                    draw_button(
                        r,
                        &mut hitboxes,
                        hover_idx,
                        &pal,
                        scale,
                        RectF::new(left_x, btn_y, left_w, btn_h),
                        &tr("setup.btn_open_settings", "Open Settings"),
                        false,
                        false,
                        true,
                        Action::OpenSettings,
                    );
                }
                draw_button(
                    r,
                    &mut hitboxes,
                    hover_idx,
                    &pal,
                    scale,
                    RectF::new(right_x, btn_y, right_w, btn_h),
                    &tr("common.close", "Close"),
                    true,
                    false,
                    true,
                    Action::CloseWindow,
                );
            }
            Phase::Error => {
                draw_button(
                    r,
                    &mut hitboxes,
                    hover_idx,
                    &pal,
                    scale,
                    RectF::new(right_x, btn_y, right_w, btn_h),
                    &tr("common.close", "Close"),
                    false,
                    false,
                    true,
                    Action::CloseWindow,
                );
            }
        }

        let _ = r.end_draw();
    });

    if let Some(s) = STATE.lock().as_mut() {
        s.hitboxes = hitboxes;
    }
    let _ = EndPaint(hwnd, &ps);
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            paint(hwnd);
            LRESULT(0)
        }
        WM_APP_PROGRESS => {
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            TRACK_LEAVE.with(|t| {
                if !*t.borrow() {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                    *t.borrow_mut() = true;
                }
            });
            let changed = {
                let mut g = STATE.lock();
                if let Some(s) = g.as_mut() {
                    let next = hit_test(&s.hitboxes, x, y);
                    if next != s.hover_idx {
                        s.hover_idx = next;
                        true
                    } else {
                        false
                    }
                } else {
                    false
                }
            };
            if changed {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            TRACK_LEAVE.with(|t| *t.borrow_mut() = false);
            let changed = {
                let mut g = STATE.lock();
                if let Some(s) = g.as_mut() {
                    s.hover_idx.take().is_some()
                } else {
                    false
                }
            };
            if changed {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let action = STATE
                .lock()
                .as_ref()
                .and_then(|s| hit_test(&s.hitboxes, x, y).map(|i| s.hitboxes[i].action));
            if let Some(act) = action {
                handle_action(hwnd, act);
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_THEMECHANGED => {
            sync_theme(hwnd);
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            let section = if lparam.0 != 0 {
                let ptr = lparam.0 as *const u16;
                let mut len = 0usize;
                while *ptr.add(len) != 0 && len < 256 {
                    len += 1;
                }
                let slice = std::slice::from_raw_parts(ptr, len);
                Some(String::from_utf16_lossy(slice))
            } else {
                None
            };
            if is_theme_setting_change(section.as_deref()) {
                sync_theme(hwnd);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            let self_del = STATE
                .lock()
                .as_ref()
                .and_then(|s| {
                    if s.phase == Phase::Done && s.needs_self_delete {
                        Some(s.opts.install_dir.clone())
                    } else {
                        None
                    }
                });
            if let Some(dir) = self_del {
                schedule_self_delete(&dir);
            }
            D2D.with(|cell| {
                *cell.borrow_mut() = None;
            });
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn run(opts: InstallOptions) -> i32 {
    set_active_language(opts.language.clone());
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = theme_win::init_native_menu_theme();
        theme_win::apply_native_menu_theme(ThemeMode::Dark);
        let hinst = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();

        *STATE.lock() = Some(AppState {
            opts: opts.clone(),
            phase: Phase::Ready,
            progress: 0.0,
            status: String::new(),
            error_msg: String::new(),
            needs_self_delete: false,
            hover_idx: None,
            hitboxes: Vec::new(),
        });

        let class_w = to_wide(WINDOW_CLASS_NAME);
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: load_embedded_icon(32),
            hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
            lpszClassName: PCWSTR(class_w.as_ptr()),
            ..zeroed()
        };
        RegisterClassW(&wc);

        let dpi = GetDpiForSystem().max(96);
        let scale = dpi as f32 / 96.0;
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let mut wr = RECT {
            left: 0,
            top: 0,
            right: px(BASE_W, scale),
            bottom: px(BASE_H, scale),
        };
        let _ = AdjustWindowRectEx(&mut wr, style, false, Default::default());
        let win_w = wr.right - wr.left;
        let win_h = wr.bottom - wr.top;
        let sx = GetSystemMetrics(SM_CXSCREEN);
        let sy = GetSystemMetrics(SM_CYSCREEN);
        let x = ((sx - win_w) / 2).max(0);
        let y = ((sy - win_h) / 2).max(0);

        let title = if opts.mode == InstallMode::Uninstall {
            tr("setup.uninstall_title", "Uninstall Win-Lite")
        } else {
            tr("setup.title", "Win-Lite Setup")
        };
        let title_w = to_wide(&title);
        let Ok(hwnd) = CreateWindowExW(
            Default::default(),
            PCWSTR(class_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            style,
            x,
            y,
            win_w,
            win_h,
            None,
            None,
            hinst,
            None,
        ) else {
            return 1;
        };

        let icon_big = load_embedded_icon(32);
        let icon_small = load_embedded_icon(16);
        let _ = SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_BIG as usize), LPARAM(icon_big.0 as isize));
        let _ = SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_SMALL as usize), LPARAM(icon_small.0 as isize));
        sync_theme(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOW);

        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, None, 0, 0).into() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        D2D.with(|cell| {
            *cell.borrow_mut() = None;
        });
        win_lite_core::d2d::shutdown_shared_factories();
        0
    }
}
