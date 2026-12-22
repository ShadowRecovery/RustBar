//! Shared Win32 shell, DPI, memory, DWM backdrop, window shaping, and icon conversion helpers.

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
    use super::{MemoryStatus, WindowShape};
    use crate::d2d::IconPixels;
    use crate::theme::{BackdropKind, ThemeMode};
    use std::ffi::{c_void, OsStr};
    use std::mem::{size_of, transmute, zeroed};
    use std::os::windows::ffi::OsStrExt;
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
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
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

            let dark: i32 = match mode {
                ThemeMode::Dark => 1,
                ThemeMode::Light => 0,
            };
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark as *const _ as *const _,
                size_of::<i32>() as u32,
            );
            let corner = DWMWCP_ROUND.0;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner as *const _ as *const _,
                size_of::<i32>() as u32,
            );
            // DWMWA_SYSTEMBACKDROP_TYPE = 38 (disable legacy WCA blur so ClearGlass is pure 0-blur Sheet-of-Glass).
            apply_window_composition_blur(hwnd, false);
            let backdrop_val: i32 = backdrop.dwm_system_backdrop_value();
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWINDOWATTRIBUTE(38),
                &backdrop_val as *const _ as *const _,
                size_of::<i32>() as u32,
            );
            apply_clear_glass_alpha(hwnd, backdrop == BackdropKind::ClearGlass);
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
