//! Shared Win32 shell, DPI, memory, DWM backdrop, window shaping, and icon conversion helpers.

/// Returns a short architecture label for the current build target (`"x64"`, `"x86"`, `"arm64"`).
#[inline]
pub fn target_arch_label() -> &'static str {
    if cfg!(target_arch = "x86_64") {
        "x64"
    } else if cfg!(target_arch = "x86") {
        "x86"
    } else if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "unknown"
    }
}

/// Returns `true` when `build` is Windows 11 (build 22000) or newer.
#[inline]
pub const fn is_windows_11_build(build: u32) -> bool {
    build >= 22000
}

/// Returns a default ABGR tint color for `SetWindowCompositionAttribute`
/// (`ACCENT_ENABLE_ACRYLICBLURBEHIND`) when `DWMWA_SYSTEMBACKDROP_TYPE` is unavailable (Windows 10).
#[inline]
pub fn default_acrylic_fallback_abgr(
    mode: crate::theme::ThemeMode,
    backdrop: crate::theme::BackdropKind,
) -> u32 {
    use crate::theme::{BackdropKind, ThemeMode};
    match (mode, backdrop) {
        (ThemeMode::Dark, BackdropKind::Acrylic) => 0xB8_18_14_12,
        (ThemeMode::Dark, BackdropKind::Mica | BackdropKind::MicaAlt) => 0xD8_20_1D_1A,
        (ThemeMode::Light, BackdropKind::Acrylic) => 0xC8_F6_F4_F2,
        (ThemeMode::Light, BackdropKind::Mica | BackdropKind::MicaAlt) => 0xE4_F6_F3_F0,
        _ => 0,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MemoryStatus {
    pub load_pct: u32,
    pub used_gb: f64,
    pub total_gb: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowShape {
    NativeRounded,
    SpotlightPill,
    SpotlightExpanded(i32),
}

#[inline]
pub fn px(logical: i32, scale: f32) -> i32 {
    (logical as f32 * scale).round() as i32
}

#[inline]
pub fn pxf(logical: f32, scale: f32) -> f32 {
    (logical * scale).round()
}

#[cfg(windows)]
mod imp {
    use super::{default_acrylic_fallback_abgr, is_windows_11_build, MemoryStatus, WindowShape};
    use crate::d2d::IconPixels;
    use crate::theme::{BackdropKind, ThemeMode};
    use std::ffi::{c_void, OsStr};
    use std::mem::{size_of, transmute, zeroed};
    use std::os::windows::ffi::OsStrExt;
    use std::sync::OnceLock;
    use windows::core::{PCSTR, PCWSTR};
    use windows::Win32::Foundation::{BOOL, HWND};
    use windows::Win32::Graphics::Dwm::{
        DwmEnableBlurBehindWindow, DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
        DWMWINDOWATTRIBUTE, DWMWA_BORDER_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND, DWM_BB_BLURREGION,
        DWM_BB_ENABLE, DWM_BLURBEHIND,
    };
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateRectRgn, CreateRoundRectRgn, DeleteDC, DeleteObject, GetDIBits,
        GetObjectW, SetWindowRgn, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
        HBITMAP, HRGN,
    };
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
    use windows::Win32::UI::Controls::MARGINS;
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    };

    pub fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    pub fn dpi_scale(hwnd: HWND) -> f32 {
        let dpi = unsafe { GetDpiForWindow(hwnd) };
        if dpi == 0 {
            1.0
        } else {
            dpi as f32 / 96.0
        }
    }

    pub fn trim_working_set() {
        unsafe {
            let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        }
    }

    pub fn get_memory_usage_mb() -> (f64, f64) {
        unsafe {
            let mut pmc: PROCESS_MEMORY_COUNTERS = zeroed();
            pmc.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
            if GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, pmc.cb).is_ok() {
                let ws_mb = pmc.WorkingSetSize as f64 / (1024.0 * 1024.0);
                let priv_mb = pmc.PagefileUsage as f64 / (1024.0 * 1024.0);
                return (ws_mb, priv_mb);
            }
        }
        (0.0, 0.0)
    }

    /// Samples system physical RAM status on demand via `GlobalMemoryStatusEx`.
    pub fn query_memory_status() -> Option<MemoryStatus> {
        unsafe {
            let mut ms: MEMORYSTATUSEX = zeroed();
            ms.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
            if GlobalMemoryStatusEx(&mut ms).is_ok() && ms.ullTotalPhys > 0 {
                let total_gb = ms.ullTotalPhys as f64 / (1024.0 * 1024.0 * 1024.0);
                let avail_gb = ms.ullAvailPhys as f64 / (1024.0 * 1024.0 * 1024.0);
                let used_gb = (total_gb - avail_gb).max(0.0);
                return Some(MemoryStatus {
                    load_pct: ms.dwMemoryLoad,
                    used_gb,
                    total_gb,
                });
            }
        }
        None
    }

    #[repr(C)]
    struct AccentPolicy {
        accent_state: u32,
        accent_flags: u32,
        gradient_color: u32,
        animation_id: u32,
    }

    #[repr(C)]
    struct WindowCompositionAttribData {
        attrib: u32,
        pv_data: *mut c_void,
        cb_data: usize,
    }

    #[repr(C)]
    struct RtlOsVersionInfoW {
        dw_os_version_info_size: u32,
        dw_major_version: u32,
        dw_minor_version: u32,
        dw_build_number: u32,
        dw_platform_id: u32,
        sz_csd_version: [u16; 128],
    }

    static WIN_BUILD_NUMBER: OnceLock<u32> = OnceLock::new();

    /// Returns the real OS build number via `ntdll.dll!RtlGetVersion` (unlying across manifests).
    /// Returns `0` if querying fails.
    pub fn windows_build_number() -> u32 {
        *WIN_BUILD_NUMBER.get_or_init(|| unsafe {
            let ntdll_w = to_wide("ntdll.dll");
            let Ok(hmod) = GetModuleHandleW(PCWSTR(ntdll_w.as_ptr())) else {
                return 0;
            };
            let Some(proc) = GetProcAddress(hmod, PCSTR(b"RtlGetVersion\0".as_ptr())) else {
                return 0;
            };
            type RtlGetVersionFn = unsafe extern "system" fn(*mut RtlOsVersionInfoW) -> i32;
            let rtl_get_version: RtlGetVersionFn = transmute(proc);
            let mut info: RtlOsVersionInfoW = zeroed();
            info.dw_os_version_info_size = size_of::<RtlOsVersionInfoW>() as u32;
            if rtl_get_version(&mut info) == 0 {
                info.dw_build_number
            } else {
                0
            }
        })
    }

    /// Returns `true` when running on Windows 11 (build 22000) or newer.
    pub fn is_windows_11() -> bool {
        is_windows_11_build(windows_build_number())
    }

    /// Applies immersive dark mode on both Windows 11 / Windows 10 2004+ (attr 20) and
    /// Windows 10 1809–1909 (fallback attr 19).
    pub fn apply_immersive_dark_mode(hwnd: HWND, dark: bool) {
        let val: i32 = i32::from(dark);
        unsafe {
            if DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &val as *const _ as *const _,
                size_of::<i32>() as u32,
            )
            .is_err()
            {
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWINDOWATTRIBUTE(19),
                    &val as *const _ as *const _,
                    size_of::<i32>() as u32,
                );
            }
        }
    }

    /// Applies `ACCENT_ENABLE_ACRYLICBLURBEHIND` via `SetWindowCompositionAttribute` as a
    /// Windows 10 fallback when `DWMWA_SYSTEMBACKDROP_TYPE` is unsupported.
    pub fn apply_acrylic_composition_fallback(hwnd: HWND, gradient_abgr: u32) {
        unsafe {
            let user32_w = to_wide("user32.dll");
            let Ok(hmod) = LoadLibraryW(PCWSTR(user32_w.as_ptr())) else {
                return;
            };
            let Some(proc) = GetProcAddress(hmod, PCSTR(b"SetWindowCompositionAttribute\0".as_ptr()))
            else {
                return;
            };
            type SetWcaFn =
                unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> BOOL;
            let set_wca: SetWcaFn = transmute(proc);
            let mut policy = AccentPolicy {
                accent_state: 4, // ACCENT_ENABLE_ACRYLICBLURBEHIND
                accent_flags: 2,
                gradient_color: gradient_abgr,
                animation_id: 0,
            };
            let mut data = WindowCompositionAttribData {
                attrib: 19, // WCA_ACCENT_POLICY
                pv_data: &mut policy as *mut AccentPolicy as *mut c_void,
                cb_data: size_of::<AccentPolicy>(),
            };
            let _ = set_wca(hwnd, &mut data);
        }
    }

    pub fn apply_window_composition_blur(hwnd: HWND, enable_blur: bool) {
        unsafe {
            let user32_w = to_wide("user32.dll");
            let Ok(hmod) = LoadLibraryW(PCWSTR(user32_w.as_ptr())) else {
                return;
            };
            let Some(proc) = GetProcAddress(hmod, PCSTR(b"SetWindowCompositionAttribute\0".as_ptr()))
            else {
                return;
            };
            type SetWcaFn =
                unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> BOOL;
            let set_wca: SetWcaFn = transmute(proc);
            let mut policy = AccentPolicy {
                accent_state: if enable_blur { 3 } else { 0 }, // ACCENT_ENABLE_BLURBEHIND / ACCENT_DISABLED
                accent_flags: 0,
                gradient_color: 0,
                animation_id: 0,
            };
            let mut data = WindowCompositionAttribData {
                attrib: 19, // WCA_ACCENT_POLICY
                pv_data: &mut policy as *mut AccentPolicy as *mut c_void,
                cb_data: size_of::<AccentPolicy>(),
            };
            let _ = set_wca(hwnd, &mut data);
        }
    }

    /// Enables true 0-blur per-pixel alpha transparency on `WS_OVERLAPPEDWINDOW` windows on
    /// Windows 11 26H2 using `DwmEnableBlurBehindWindow` with an empty blur region.
    pub fn apply_clear_glass_alpha(hwnd: HWND, enable: bool) {
        unsafe {
            if enable {
                let rgn = CreateRectRgn(0, 0, -1, -1);
                let bb = DWM_BLURBEHIND {
                    dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
                    fEnable: BOOL(1),
                    hRgnBlur: rgn,
                    fTransitionOnMaximized: BOOL(0),
                };
                let _ = DwmEnableBlurBehindWindow(hwnd, &bb);
                if !rgn.is_invalid() {
                    let _ = DeleteObject(rgn);
                }
            } else {
                let bb = DWM_BLURBEHIND {
                    dwFlags: DWM_BB_ENABLE,
                    fEnable: BOOL(0),
                    hRgnBlur: HRGN::default(),
                    fTransitionOnMaximized: BOOL(0),
                };
                let _ = DwmEnableBlurBehindWindow(hwnd, &bb);
            }
        }
    }

    /// Where a theme asks for Mica, the window gets liquid glass instead.
    pub fn apply_liquid_glass(hwnd: HWND, backdrop: BackdropKind, dark: bool) {
        if matches!(backdrop, BackdropKind::Mica | BackdropKind::MicaAlt) {
            crate::glass::enable(hwnd, dark);
        } else {
            crate::glass::disable(hwnd);
        }
    }

    pub fn apply_acrylic_glass(
        hwnd: HWND,
        mode: ThemeMode,
        backdrop: BackdropKind,
        border_colorref: u32,
    ) {
        unsafe {
            let margins = if backdrop == BackdropKind::None {
                MARGINS {
                    cxLeftWidth: 0,
                    cxRightWidth: 0,
                    cyTopHeight: 0,
                    cyBottomHeight: 0,
                }
            } else {
                MARGINS {
                    cxLeftWidth: -1,
                    cxRightWidth: -1,
                    cyTopHeight: -1,
                    cyBottomHeight: -1,
                }
            };
            let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);

            apply_immersive_dark_mode(hwnd, mode == ThemeMode::Dark);
            let corner = DWMWCP_ROUND.0;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner as *const _ as *const _,
                size_of::<i32>() as u32,
            );
            // DWMWA_SYSTEMBACKDROP_TYPE = 38 (disable legacy WCA blur so ClearGlass is pure 0-blur Sheet-of-Glass).
            apply_window_composition_blur(hwnd, false);
            let backdrop_val: i32 = crate::glass::system_material(backdrop);
            let backdrop_res = DwmSetWindowAttribute(
                hwnd,
                DWMWINDOWATTRIBUTE(38),
                &backdrop_val as *const _ as *const _,
                size_of::<i32>() as u32,
            );
            apply_clear_glass_alpha(hwnd, backdrop == BackdropKind::ClearGlass);
            apply_liquid_glass(hwnd, backdrop, mode == ThemeMode::Dark);
            if backdrop_res.is_err()
                && matches!(
                    backdrop,
                    BackdropKind::Acrylic | BackdropKind::Mica | BackdropKind::MicaAlt
                )
            {
                apply_acrylic_composition_fallback(
                    hwnd,
                    default_acrylic_fallback_abgr(mode, backdrop),
                );
            }
            if backdrop != BackdropKind::None {
                // Reset DWMWA_CAPTION_COLOR (35) to DWMWA_COLOR_DEFAULT so caption stays transparent.
                let caption: u32 = 0xFFFF_FFFF;
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWINDOWATTRIBUTE(35),
                    &caption as *const _ as *const _,
                    size_of::<u32>() as u32,
                );
            }
            // DWMWA_COLOR_NONE = 0xFFFFFFFE for translucent backdrops so D2D's 1px specular rim defines the edge cleanly.
            let border: u32 = if backdrop == BackdropKind::None {
                border_colorref
            } else {
                0xFFFF_FFFE
            };
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                &border as *const _ as *const _,
                size_of::<u32>() as u32,
            );
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }

    pub fn apply_window_shape(hwnd: HWND, shape: WindowShape, w: i32, h: i32) {
        unsafe {
            match shape {
                WindowShape::SpotlightPill if w > 0 && h > 0 => {
                    let corner = DWMWCP_DONOTROUND.0;
                    let _ = DwmSetWindowAttribute(
                        hwnd,
                        DWMWA_WINDOW_CORNER_PREFERENCE,
                        &corner as *const _ as *const _,
                        size_of::<i32>() as u32,
                    );
                    let hrgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, h, h);
                    if !hrgn.is_invalid() && SetWindowRgn(hwnd, hrgn, true) == 0 {
                        let _ = DeleteObject(hrgn);
                    }
                }
                WindowShape::SpotlightExpanded(radius) if w > 0 && h > 0 => {
                    let corner = DWMWCP_DONOTROUND.0;
                    let _ = DwmSetWindowAttribute(
                        hwnd,
                        DWMWA_WINDOW_CORNER_PREFERENCE,
                        &corner as *const _ as *const _,
                        size_of::<i32>() as u32,
                    );
                    let d = (radius * 2).min(h).min(w).max(2);
                    let hrgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, d, d);
                    if !hrgn.is_invalid() && SetWindowRgn(hwnd, hrgn, true) == 0 {
                        let _ = DeleteObject(hrgn);
                    }
                }
                _ => {
                    let _ = SetWindowRgn(hwnd, HRGN::default(), true);
                    let corner = DWMWCP_ROUND.0;
                    let _ = DwmSetWindowAttribute(
                        hwnd,
                        DWMWA_WINDOW_CORNER_PREFERENCE,
                        &corner as *const _ as *const _,
                        size_of::<i32>() as u32,
                    );
                }
            }
        }
    }

    /// Converts a GDI `HBITMAP` into premultiplied BGRA pixels suitable for Direct2D upload.
    ///
    /// # Safety
    /// `hbitmap` must be a valid GDI bitmap handle (not selected into another DC).
    pub unsafe fn hbitmap_to_pbgra(hbitmap: HBITMAP) -> Option<IconPixels> {
        let mut bm: BITMAP = zeroed();
        if GetObjectW(
            hbitmap,
            size_of::<BITMAP>() as i32,
            Some(&mut bm as *mut _ as *mut _),
        ) == 0
        {
            return None;
        }
        let width = bm.bmWidth.max(0) as u32;
        let height = bm.bmHeight.max(0) as u32;
        if width == 0 || height == 0 || width > 512 || height > 512 {
            return None;
        }

        let hdc = CreateCompatibleDC(None);
        if hdc.is_invalid() {
            return None;
        }
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32), // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..zeroed()
            },
            ..zeroed()
        };
        let mut buf = vec![0u8; (width * height * 4) as usize];
        let rows = GetDIBits(
            hdc,
            hbitmap,
            0,
            height,
            Some(buf.as_mut_ptr() as *mut _),
            &mut bi,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(hdc);
        if rows == 0 {
            return None;
        }
        // Reject completely empty/blank bitmaps so the !has_alpha fallback below
        // does not convert all-zero pixels into an opaque solid black square.
        if buf.iter().all(|&b| b == 0) {
            return None;
        }

        let has_alpha = buf.chunks_exact(4).any(|p| p[3] != 0);
        if !has_alpha {
            for px in buf.chunks_exact_mut(4) {
                px[3] = 255;
            }
        } else {
            // Premultiply RGB by alpha for D2D1_ALPHA_MODE_PREMULTIPLIED.
            for px in buf.chunks_exact_mut(4) {
                let a = px[3] as u32;
                if a < 255 {
                    px[0] = ((px[0] as u32 * a + 127) / 255) as u8;
                    px[1] = ((px[1] as u32 * a + 127) / 255) as u8;
                    px[2] = ((px[2] as u32 * a + 127) / 255) as u8;
                }
            }
        }

        Some(IconPixels {
            width,
            height,
            bgra: buf,
        })
    }
}

#[cfg(windows)]
pub use imp::*;

/// Restores a minimized window, including a waiting UAC prompt or an app running as administrator.
/// Windows refuses `ShowWindow` on those, but lets a task switcher bring them up.
#[cfg(windows)]
pub fn restore_window(hwnd: windows::Win32::Foundation::HWND) {
    use windows::Win32::UI::WindowsAndMessaging::{
        IsIconic, ShowWindow, SwitchToThisWindow, SW_RESTORE,
    };
    unsafe {
        let _ = ShowWindow(hwnd, SW_RESTORE);
        if IsIconic(hwnd).as_bool() {
            SwitchToThisWindow(hwnd, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{BackdropKind, ThemeMode};

    #[test]
    fn windows_11_build_detection() {
        assert!(!is_windows_11_build(0));
        assert!(!is_windows_11_build(17763)); // Win 10 1809
        assert!(!is_windows_11_build(19045)); // Win 10 22H2
        assert!(is_windows_11_build(22000)); // Win 11 21H2
        assert!(is_windows_11_build(26100)); // Win 11 24H2
    }

    #[test]
    fn acrylic_fallback_tint_matrix() {
        assert_ne!(
            default_acrylic_fallback_abgr(ThemeMode::Dark, BackdropKind::Acrylic),
            0
        );
        assert_ne!(
            default_acrylic_fallback_abgr(ThemeMode::Dark, BackdropKind::Mica),
            0
        );
        assert_ne!(
            default_acrylic_fallback_abgr(ThemeMode::Dark, BackdropKind::MicaAlt),
            0
        );
        assert_ne!(
            default_acrylic_fallback_abgr(ThemeMode::Light, BackdropKind::Acrylic),
            0
        );
        assert_eq!(
            default_acrylic_fallback_abgr(ThemeMode::Dark, BackdropKind::None),
            0
        );
        assert_eq!(
            default_acrylic_fallback_abgr(ThemeMode::Light, BackdropKind::ClearGlass),
            0
        );
    }

    #[test]
    fn target_arch_label_is_known() {
        assert!(matches!(target_arch_label(), "x64" | "x86" | "arm64" | "unknown"));
    }
}
