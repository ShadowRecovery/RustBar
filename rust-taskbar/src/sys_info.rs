use crate::win_util::{expand_shell_icon_path, force_foreground, shell_open, to_wide};
use parking_lot::Mutex;
use rust_taskbar::model::{
    AppAudioSession, AudioStatus, BatteryStatus, DisplayTopology, KeyboardLayoutInfo, PowerMode,
    SystemStatusSnapshot, WifiNetworkEntry, WifiStatus,
};
use std::collections::HashSet;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::sync::atomic::{AtomicBool, Ordering};
use windows::core::{Interface, GUID, PCSTR, PCWSTR, PWSTR};
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Networking::Connectivity::NetworkInformation;
use windows::Networking::NetworkOperators::{
    NetworkOperatorTetheringManager, TetheringOperationalState,
};
use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
    GetPhysicalMonitorsFromHMONITOR, SetDisplayConfig, SetMonitorBrightness, PHYSICAL_MONITOR,
    SDC_APPLY, SDC_TOPOLOGY_CLONE, SDC_TOPOLOGY_EXTEND, SDC_TOPOLOGY_EXTERNAL,
    SDC_TOPOLOGY_INTERNAL,
};
use windows::Win32::Foundation::{BOOL, CloseHandle, HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::Globalization::{
    GetLocaleInfoW, LOCALE_SISO3166CTRYNAME, LOCALE_SISO639LANGNAME2,
    LOCALE_SLOCALIZEDDISPLAYNAME,
};
use windows::Win32::Graphics::Gdi::{
    GetDC, MonitorFromWindow, ReleaseDC, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
    ISimpleAudioVolume, MMDeviceEnumerator,
};
use windows::Win32::NetworkManagement::WiFi::{
    dot11_BSS_type_any, wlan_connection_mode_profile, wlan_interface_state_connected,
    wlan_intf_opcode_current_connection, WlanCloseHandle, WlanConnect, WlanDisconnect,
    WlanEnumInterfaces, WlanFreeMemory, WlanGetAvailableNetworkList, WlanOpenHandle,
    WlanQueryInterface, WLAN_AVAILABLE_NETWORK_LIST, WLAN_CONNECTION_ATTRIBUTES,
    WLAN_CONNECTION_PARAMETERS, WLAN_INTERFACE_INFO_LIST,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
    COINIT_MULTITHREADED,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Power::{
    GetSystemPowerStatus, PowerGetActiveScheme, PowerSetActiveScheme, SYSTEM_POWER_STATUS,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY_LOCAL_MACHINE, KEY_READ, REG_DWORD,
};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::ColorSystem::{GetDeviceGammaRamp, SetDeviceGammaRamp};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyboardLayout, GetKeyboardLayoutList, HKL,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetForegroundWindow, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    PostMessageW, ShowWindow, SW_RESTORE, SW_SHOW, WM_INPUTLANGCHANGEREQUEST,
};

const GUID_POWER_SAVER: GUID = GUID::from_u128(0xa1841308_3541_4fab_bc81_f71556f20b4a);
const GUID_BALANCED: GUID = GUID::from_u128(0x381b4222_f694_41f0_9685_ff5bb260df2e);
const GUID_HIGH_PERF: GUID = GUID::from_u128(0x8c5e7fda_e8bf_4a96_9a85_a6e23a8c635c);

const GUID_OVERLAY_BEST_EFFICIENCY: GUID = GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a);
const GUID_OVERLAY_BALANCED: GUID = GUID::from_u128(0x00000000_0000_0000_0000_000000000000);
const GUID_OVERLAY_BEST_PERFORMANCE: GUID = GUID::from_u128(0xded574b5_45a0_4f42_8737_46345c09c238);

static AIRPLANE_IN_PLACE: AtomicBool = AtomicBool::new(false);
static SAVED_RADIOS_BEFORE_AIRPLANE: Mutex<(bool, bool)> = Mutex::new((true, false));
static ORIGINAL_GAMMA_RAMP: Mutex<Option<[u16; 768]>> = Mutex::new(None);
static NIGHT_LIGHT_ACTIVE: AtomicBool = AtomicBool::new(false);

struct HandleGuard(HANDLE);

impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0.0.is_null() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

struct PhysicalMonitorGuard(Vec<PHYSICAL_MONITOR>);

impl Drop for PhysicalMonitorGuard {
    fn drop(&mut self) {
        if !self.0.is_empty() {
            unsafe {
                let _ = DestroyPhysicalMonitors(&self.0);
            }
        }
    }
}

fn with_mta_winrt<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> Option<R> {
    std::thread::spawn(move || unsafe {
        let com_ok = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let res = f();
        if com_ok {
            CoUninitialize();
        }
        res
    })
    .join()
    .ok()
}

/// Cached `IAudioEndpointVolume` bound to the caller's COM apartment (typically the MTA worker).
/// Automatically reacquires on device change or endpoint invalidation errors.
pub struct CachedAudioEndpoint {
    endpoint: Option<IAudioEndpointVolume>,
}

impl Default for CachedAudioEndpoint {
    fn default() -> Self {
        Self::new()
    }
}

impl CachedAudioEndpoint {
    pub fn new() -> Self {
        Self { endpoint: None }
    }

    #[allow(dead_code)]
    pub fn invalidate(&mut self) {
        self.endpoint = None;
    }

    fn ensure_endpoint(&mut self) -> Option<&IAudioEndpointVolume> {
        if self.endpoint.is_none() {
            self.endpoint = unsafe {
                let enumerator: IMMDeviceEnumerator =
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
                let device = enumerator
                    .GetDefaultAudioEndpoint(eRender, eMultimedia)
                    .ok()?;
                device.Activate(CLSCTX_ALL, None).ok()
            };
        }
        self.endpoint.as_ref()
    }

    fn query_raw_scalar_and_mute(&mut self) -> Option<(f32, bool)> {
        for attempt in 0..2 {
            let ep = self.ensure_endpoint()?;
            let res = unsafe {
                ep.GetMasterVolumeLevelScalar()
                    .and_then(|s| ep.GetMute().map(|m| (s.clamp(0.0, 1.0), m.as_bool())))
            };
            match res {
                Ok(pair) => return Some(pair),
                Err(_) if attempt == 0 => self.endpoint = None,
                Err(_) => {
                    self.endpoint = None;
                    return None;
                }
            }
        }
        None
    }

    pub fn query_audio(&mut self) -> AudioStatus {
        match self.query_raw_scalar_and_mute() {
            Some((scalar, muted)) => AudioStatus {
                available: true,
                volume_pct: (scalar * 100.0).round() as u8,
                muted,
                device_name: "Default Output".to_string(),
            },
            None => AudioStatus::default(),
        }
    }

    /// Sets master volume without a redundant `query_audio()` round-trip.
    pub fn set_master_volume_fast(&mut self, scalar: f32) -> AudioStatus {
        let clamped = scalar.clamp(0.0, 1.0);
        for attempt in 0..2 {
            let Some(ep) = self.ensure_endpoint() else {
                return AudioStatus::default();
            };
            let ok = unsafe {
                let r1 = ep.SetMasterVolumeLevelScalar(clamped, std::ptr::null());
                if r1.is_ok() && clamped > 0.0 {
                    let _ = ep.SetMute(false, std::ptr::null());
                }
                r1.is_ok()
            };
            if ok {
                return AudioStatus {
                    available: true,
                    volume_pct: (clamped * 100.0).round() as u8,
                    muted: clamped == 0.0,
                    device_name: "Default Output".to_string(),
                };
            }
            self.endpoint = None;
            if attempt == 1 {
                return AudioStatus::default();
            }
        }
        AudioStatus::default()
    }

    pub fn adjust_volume_delta(&mut self, delta: f32) -> AudioStatus {
        let cur_scalar = self
            .query_raw_scalar_and_mute()
            .map(|(s, _)| s)
            .unwrap_or(0.5);
        self.set_master_volume_fast((cur_scalar + delta).clamp(0.0, 1.0))
    }

    pub fn toggle_mute(&mut self) -> AudioStatus {
        for attempt in 0..2 {
            let Some(ep) = self.ensure_endpoint() else {
                return AudioStatus::default();
            };
            let res = unsafe {
                match (ep.GetMasterVolumeLevelScalar(), ep.GetMute()) {
                    (Ok(s), Ok(m)) => {
                        let next_muted = !m.as_bool();
                        ep.SetMute(next_muted, std::ptr::null())
                            .map(|_| (s.clamp(0.0, 1.0), next_muted))
                    }
                    (Err(e), _) | (_, Err(e)) => Err(e),
                }
            };
            match res {
                Ok((scalar, muted)) => {
                    return AudioStatus {
                        available: true,
                        volume_pct: (scalar * 100.0).round() as u8,
                        muted,
                        device_name: "Default Output".to_string(),
                    };
                }
                Err(_) => {
                    self.endpoint = None;
                    if attempt == 1 {
                        return AudioStatus::default();
                    }
                }
            }
        }
        AudioStatus::default()
    }
}

fn with_audio_endpoint<R>(f: impl FnOnce(&IAudioEndpointVolume) -> Option<R>) -> Option<R> {
    unsafe {
        let com_ok = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let res = (|| {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let device = enumerator
                .GetDefaultAudioEndpoint(eRender, eMultimedia)
                .ok()?;
            let ep: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).ok()?;
            f(&ep)
        })();
        if com_ok {
            CoUninitialize();
        }
        res
    }
}

pub fn query_audio() -> AudioStatus {
    with_audio_endpoint(|ep| unsafe {
        let scalar = ep.GetMasterVolumeLevelScalar().ok()?.clamp(0.0, 1.0);
        let muted = ep.GetMute().ok()?.as_bool();
        Some(AudioStatus {
            available: true,
            volume_pct: (scalar * 100.0).round() as u8,
            muted,
            device_name: "Default Output".to_string(),
        })
    })
    .unwrap_or_default()
}

fn query_pid_exe_stem(pid: u32) -> String {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return format!("App {pid}");
        };
        let mut buf = [0u16; 260];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            h,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(h);
        if ok && len > 0 {
            let full = String::from_utf16_lossy(&buf[..len as usize]);
            let file = full.rsplit(['\\', '/']).next().unwrap_or(&full);
            return file
                .strip_suffix(".exe")
                .or_else(|| file.strip_suffix(".EXE"))
                .unwrap_or(file)
                .to_string();
        }
    }
    format!("App {pid}")
}

/// Lists active per-application audio sessions on the default output device.
pub fn list_app_audio_sessions() -> Vec<AppAudioSession> {
    let mut out = Vec::new();
    unsafe {
        let com_ok = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        if let Ok(enumerator) =
            CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
        {
            if let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) {
                if let Ok(mgr) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) {
                    if let Ok(enum_sessions) = mgr.GetSessionEnumerator() {
                        let count = enum_sessions.GetCount().unwrap_or(0);
                        let mut seen_pids = HashSet::new();
                        for i in 0..count {
                            let Ok(ctrl) = enum_sessions.GetSession(i) else {
                                continue;
                            };
                            let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                                continue;
                            };
                            let Ok(pid) = ctrl2.GetProcessId() else {
                                continue;
                            };
                            if pid == 0 || !seen_pids.insert(pid) {
                                continue;
                            }
                            let Ok(vol) = ctrl.cast::<ISimpleAudioVolume>() else {
                                continue;
                            };
                            let scalar = vol.GetMasterVolume().unwrap_or(1.0).clamp(0.0, 1.0);
                            let muted = vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                            out.push(AppAudioSession {
                                pid,
                                name: query_pid_exe_stem(pid),
                                volume_pct: (scalar * 100.0).round() as u8,
                                muted,
                            });
                        }
                    }
                }
            }
        }
        if com_ok {
            CoUninitialize();
        }
    }
    out.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
    out
}

pub fn set_app_session_volume(target_pid: u32, scalar: f32) {
    let clamped = scalar.clamp(0.0, 1.0);
    unsafe {
        let com_ok = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        if let Ok(enumerator) =
            CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
        {
            if let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) {
                if let Ok(mgr) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) {
                    if let Ok(enum_sessions) = mgr.GetSessionEnumerator() {
                        let count = enum_sessions.GetCount().unwrap_or(0);
                        for i in 0..count {
                            if let Ok(ctrl) = enum_sessions.GetSession(i) {
                                if let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() {
                                    if ctrl2.GetProcessId().ok() == Some(target_pid) {
                                        if let Ok(vol) = ctrl.cast::<ISimpleAudioVolume>() {
                                            let _ = vol.SetMasterVolume(clamped, std::ptr::null());
                                            if clamped > 0.0 {
                                                let _ = vol.SetMute(false, std::ptr::null());
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        if com_ok {
            CoUninitialize();
        }
    }
}

pub fn toggle_app_session_mute(target_pid: u32) {
    unsafe {
        let com_ok = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        if let Ok(enumerator) =
            CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
        {
            if let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) {
                if let Ok(mgr) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) {
                    if let Ok(enum_sessions) = mgr.GetSessionEnumerator() {
                        let count = enum_sessions.GetCount().unwrap_or(0);
                        for i in 0..count {
                            if let Ok(ctrl) = enum_sessions.GetSession(i) {
                                if let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() {
                                    if ctrl2.GetProcessId().ok() == Some(target_pid) {
                                        if let Ok(vol) = ctrl.cast::<ISimpleAudioVolume>() {
                                            if let Ok(m) = vol.GetMute() {
                                                let _ = vol.SetMute(!m.as_bool(), std::ptr::null());
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        if com_ok {
            CoUninitialize();
        }
    }
}

/// Queries a WinRT radio state directly on the caller's MTA thread (zero thread spawn).
pub fn query_radio_state_inline(kind: RadioKind) -> Option<bool> {
    let op = Radio::GetRadiosAsync().ok()?;
    let radios = op.get().ok()?;
    let len = radios.Size().ok()?;
    for i in 0..len {
        if let Ok(r) = radios.GetAt(i) {
            if r.Kind().ok() == Some(kind) {
                return r.State().ok().map(|s| s == RadioState::On);
            }
        }
    }
    None
}

/// Sets a WinRT radio state directly on the caller's MTA thread (zero thread spawn).
pub fn set_radio_state_inline(kind: RadioKind, on: bool) -> Option<bool> {
    let target = if on { RadioState::On } else { RadioState::Off };
    let op = Radio::GetRadiosAsync().ok()?;
    let radios = op.get().ok()?;
    let len = radios.Size().ok()?;
    for i in 0..len {
        if let Ok(r) = radios.GetAt(i) {
            if r.Kind().ok() == Some(kind) {
                let set_op = r.SetStateAsync(target).ok()?;
                let _ = set_op.get();
                return r.State().ok().map(|s| s == RadioState::On);
            }
        }
    }
    None
}

pub fn toggle_wifi_radio_inline() -> Option<bool> {
    let cur = query_radio_state_inline(RadioKind::WiFi).unwrap_or(false);
    set_radio_state_inline(RadioKind::WiFi, !cur)
}

pub fn toggle_bluetooth_radio_inline() -> Option<bool> {
    let cur =
        query_radio_state_inline(RadioKind::Bluetooth).unwrap_or_else(query_bluetooth_api_fallback);
    set_radio_state_inline(RadioKind::Bluetooth, !cur)
}

pub fn toggle_airplane_in_place_inline() -> bool {
    let cur = AIRPLANE_IN_PLACE.load(Ordering::SeqCst) || query_airplane_mode();
    if !cur {
        let w = query_radio_state_inline(RadioKind::WiFi).unwrap_or(true);
        let b = query_radio_state_inline(RadioKind::Bluetooth).unwrap_or(false);
        *SAVED_RADIOS_BEFORE_AIRPLANE.lock() = (w, b);
        let _ = set_radio_state_inline(RadioKind::WiFi, false);
        let _ = set_radio_state_inline(RadioKind::Bluetooth, false);
        AIRPLANE_IN_PLACE.store(true, Ordering::SeqCst);
        true
    } else {
        let (w, b) = *SAVED_RADIOS_BEFORE_AIRPLANE.lock();
        if w {
            let _ = set_radio_state_inline(RadioKind::WiFi, true);
        }
        if b {
            let _ = set_radio_state_inline(RadioKind::Bluetooth, true);
        }
        AIRPLANE_IN_PLACE.store(false, Ordering::SeqCst);
        false
    }
}

fn query_radio_state(kind: RadioKind) -> Option<bool> {
    with_mta_winrt(move || query_radio_state_inline(kind)).flatten()
}

pub fn query_wifi() -> WifiStatus {
    unsafe {
        let mut neg_ver: u32 = 0;
        let mut handle = windows::Win32::Foundation::HANDLE::default();
        if WlanOpenHandle(2, None, &mut neg_ver, &mut handle) != 0 {
            return WifiStatus::default();
        }
        let mut list_ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        let mut status = WifiStatus::default();
        if WlanEnumInterfaces(handle, None, &mut list_ptr) == 0 && !list_ptr.is_null() {
            let count = (*list_ptr).dwNumberOfItems;
            if count > 0 {
                status.available = true;
                let ifaces = std::slice::from_raw_parts(
                    (*list_ptr).InterfaceInfo.as_ptr(),
                    count as usize,
                );
                for iface in ifaces {
                    if iface.isState == wlan_interface_state_connected {
                        status.connected = true;
                        status.ssid = "Wi-Fi".to_string();
                        status.signal_quality = 100;
                        let mut data_sz: u32 = 0;
                        let mut data_ptr: *mut c_void = std::ptr::null_mut();
                        if WlanQueryInterface(
                            handle,
                            &iface.InterfaceGuid,
                            wlan_intf_opcode_current_connection,
                            None,
                            &mut data_sz,
                            &mut data_ptr,
                            None,
                        ) == 0
                            && !data_ptr.is_null()
                        {
                            let conn = &*(data_ptr as *const WLAN_CONNECTION_ATTRIBUTES);
                            let ssid_len = (conn.wlanAssociationAttributes.dot11Ssid.uSSIDLength
                                as usize)
                                .min(32);
                            let ssid_bytes =
                                &conn.wlanAssociationAttributes.dot11Ssid.ucSSID[..ssid_len];
                            let parsed_ssid = String::from_utf8_lossy(ssid_bytes).into_owned();
                            if !parsed_ssid.trim().is_empty() {
                                status.ssid = parsed_ssid;
                            }
                            status.signal_quality =
                                conn.wlanAssociationAttributes.wlanSignalQuality.min(100) as u8;
                            WlanFreeMemory(data_ptr);
                        }
                        break;
                    }
                }
            }
            WlanFreeMemory(list_ptr as *const c_void);
        }
        let _ = WlanCloseHandle(handle, None);
        status
    }
}

pub fn list_wifi_networks() -> Vec<WifiNetworkEntry> {
    let mut out = Vec::new();
    unsafe {
        let mut neg_ver: u32 = 0;
        let mut handle = windows::Win32::Foundation::HANDLE::default();
        if WlanOpenHandle(2, None, &mut neg_ver, &mut handle) != 0 {
            return out;
        }
        let mut list_ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        if WlanEnumInterfaces(handle, None, &mut list_ptr) == 0 && !list_ptr.is_null() {
            let count = (*list_ptr).dwNumberOfItems;
            if count > 0 {
                let ifaces = std::slice::from_raw_parts(
                    (*list_ptr).InterfaceInfo.as_ptr(),
                    count as usize,
                );
                let mut seen = HashSet::new();
                for iface in ifaces {
                    let mut net_list_ptr: *mut WLAN_AVAILABLE_NETWORK_LIST = std::ptr::null_mut();
                    if WlanGetAvailableNetworkList(
                        handle,
                        &iface.InterfaceGuid,
                        0,
                        None,
                        &mut net_list_ptr,
                    ) == 0
                        && !net_list_ptr.is_null()
                    {
                        let ncount = (*net_list_ptr).dwNumberOfItems;
                        let nets = std::slice::from_raw_parts(
                            (*net_list_ptr).Network.as_ptr(),
                            ncount as usize,
                        );
                        for net in nets {
                            let slen = (net.dot11Ssid.uSSIDLength as usize).min(32);
                            if slen == 0 {
                                continue;
                            }
                            let ssid =
                                String::from_utf8_lossy(&net.dot11Ssid.ucSSID[..slen]).into_owned();
                            if ssid.trim().is_empty() || !seen.insert(ssid.clone()) {
                                continue;
                            }
                            out.push(WifiNetworkEntry {
                                ssid,
                                signal_quality: net.wlanSignalQuality.min(100) as u8,
                                secured: net.bSecurityEnabled.as_bool(),
                                connected: (net.dwFlags & 1) != 0,
                            });
                        }
                        WlanFreeMemory(net_list_ptr as *const c_void);
                    }
                }
            }
            WlanFreeMemory(list_ptr as *const c_void);
        }
        let _ = WlanCloseHandle(handle, None);
    }
    out.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| b.signal_quality.cmp(&a.signal_quality))
            .then_with(|| a.ssid.to_ascii_lowercase().cmp(&b.ssid.to_ascii_lowercase()))
    });
    out
}

pub fn connect_wifi_profile(ssid: &str) -> bool {
    let profile_w = to_wide(ssid);
    unsafe {
        let mut neg_ver: u32 = 0;
        let mut handle = windows::Win32::Foundation::HANDLE::default();
        if WlanOpenHandle(2, None, &mut neg_ver, &mut handle) != 0 {
            return false;
        }
        let mut ok = false;
        let mut list_ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        if WlanEnumInterfaces(handle, None, &mut list_ptr) == 0 && !list_ptr.is_null() {
            if (*list_ptr).dwNumberOfItems > 0 {
                let iface = &(*list_ptr).InterfaceInfo[0];
                let params = WLAN_CONNECTION_PARAMETERS {
                    wlanConnectionMode: wlan_connection_mode_profile,
                    strProfile: PCWSTR(profile_w.as_ptr()),
                    pDot11Ssid: std::ptr::null_mut(),
                    pDesiredBssidList: std::ptr::null_mut(),
                    dot11BssType: dot11_BSS_type_any,
                    dwFlags: 0,
                };
                ok = WlanConnect(handle, &iface.InterfaceGuid, &params, None) == 0;
            }
            WlanFreeMemory(list_ptr as *const c_void);
        }
        let _ = WlanCloseHandle(handle, None);
        ok
    }
}

pub fn disconnect_wifi() -> bool {
    unsafe {
        let mut neg_ver: u32 = 0;
        let mut handle = windows::Win32::Foundation::HANDLE::default();
        if WlanOpenHandle(2, None, &mut neg_ver, &mut handle) != 0 {
            return false;
        }
        let mut ok = false;
        let mut list_ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        if WlanEnumInterfaces(handle, None, &mut list_ptr) == 0 && !list_ptr.is_null() {
            if (*list_ptr).dwNumberOfItems > 0 {
                let iface = &(*list_ptr).InterfaceInfo[0];
                ok = WlanDisconnect(handle, &iface.InterfaceGuid, None) == 0;
            }
            WlanFreeMemory(list_ptr as *const c_void);
        }
        let _ = WlanCloseHandle(handle, None);
        ok
    }
}

/// Queries mobile hotspot operational state directly on the caller's MTA thread.
pub fn query_hotspot_inline() -> bool {
    (|| {
        let profile = NetworkInformation::GetInternetConnectionProfile().ok()?;
        let mgr = NetworkOperatorTetheringManager::CreateFromConnectionProfile(&profile).ok()?;
        let state = mgr.TetheringOperationalState().ok()?;
        Some(state == TetheringOperationalState::On)
    })()
    .unwrap_or(false)
}

/// Toggles mobile hotspot directly on the caller's MTA thread.
pub fn toggle_hotspot_inline() -> bool {
    (|| {
        let profile = NetworkInformation::GetInternetConnectionProfile().ok()?;
        let mgr = NetworkOperatorTetheringManager::CreateFromConnectionProfile(&profile).ok()?;
        let state = mgr.TetheringOperationalState().ok()?;
        if state == TetheringOperationalState::On {
            if let Ok(op) = mgr.StopTetheringAsync() {
                let _ = op.get();
            }
        } else if let Ok(op) = mgr.StartTetheringAsync() {
            let _ = op.get();
        }
        mgr.TetheringOperationalState()
            .ok()
            .map(|s| s == TetheringOperationalState::On)
    })()
    .unwrap_or(false)
}

pub fn is_night_light_enabled() -> bool {
    NIGHT_LIGHT_ACTIVE.load(Ordering::SeqCst)
}

pub fn toggle_night_light() -> bool {
    let currently_on = NIGHT_LIGHT_ACTIVE.load(Ordering::SeqCst);
    unsafe {
        let hdc = GetDC(None);
        if hdc.is_invalid() {
            return currently_on;
        }
        if !currently_on {
            let mut orig = [0u16; 768];
            if GetDeviceGammaRamp(hdc, orig.as_mut_ptr() as *mut c_void).as_bool() {
                *ORIGINAL_GAMMA_RAMP.lock() = Some(orig);
            }
            let mut warm = [0u16; 768];
            for i in 0..256 {
                let base = (i * 256) as f32;
                warm[i] = (base * 1.00).min(65535.0) as u16;
                warm[256 + i] = (base * 0.84).min(65535.0) as u16;
                warm[512 + i] = (base * 0.64).min(65535.0) as u16;
            }
            let ok = SetDeviceGammaRamp(hdc, warm.as_ptr() as *const c_void).as_bool();
            let _ = ReleaseDC(None, hdc);
            if ok {
                NIGHT_LIGHT_ACTIVE.store(true, Ordering::SeqCst);
                return true;
            }
            return false;
        } else {
            let ramp = ORIGINAL_GAMMA_RAMP.lock().take().unwrap_or_else(|| {
                let mut linear = [0u16; 768];
                for i in 0..256 {
                    let v = (i * 256) as u16;
                    linear[i] = v;
                    linear[256 + i] = v;
                    linear[512 + i] = v;
                }
                linear
            });
            let _ = SetDeviceGammaRamp(hdc, ramp.as_ptr() as *const c_void);
            let _ = ReleaseDC(None, hdc);
            NIGHT_LIGHT_ACTIVE.store(false, Ordering::SeqCst);
            false
        }
    }
}

pub fn restore_night_light_if_active() {
    if NIGHT_LIGHT_ACTIVE.load(Ordering::SeqCst) {
        let _ = toggle_night_light();
    }
}

pub fn set_display_topology(mode: DisplayTopology) -> bool {
    let flag = match mode {
        DisplayTopology::Internal => SDC_TOPOLOGY_INTERNAL,
        DisplayTopology::Clone => SDC_TOPOLOGY_CLONE,
        DisplayTopology::Extend => SDC_TOPOLOGY_EXTEND,
        DisplayTopology::External => SDC_TOPOLOGY_EXTERNAL,
    };
    unsafe { SetDisplayConfig(None, None, SDC_APPLY | flag) == 0 }
}

pub fn query_battery() -> BatteryStatus {
    let mut sps = SYSTEM_POWER_STATUS::default();
    unsafe {
        if GetSystemPowerStatus(&mut sps).is_err() {
            return BatteryStatus::default();
        }
    }
    let present = (sps.BatteryFlag & 128) == 0 && sps.BatteryLifePercent != 255;
    BatteryStatus {
        present,
        on_ac: sps.ACLineStatus == 1,
        charging: (sps.BatteryFlag & 8) != 0,
        percent: sps.BatteryLifePercent.min(100),
        battery_saver: sps.SystemStatusFlag != 0,
        remaining_secs: if sps.BatteryLifeTime != u32::MAX && sps.BatteryLifeTime > 0 {
            Some(sps.BatteryLifeTime)
        } else {
            None
        },
    }
}

fn query_power_overlay_mode() -> Option<PowerMode> {
    type GetEffectiveOverlayFn = unsafe extern "system" fn(*mut GUID) -> u32;
    let dll_w = to_wide("powrprof.dll");
    unsafe {
        let hmod = LoadLibraryW(PCWSTR(dll_w.as_ptr())).ok()?;
        let proc = GetProcAddress(hmod, PCSTR(b"PowerGetEffectiveOverlayScheme\0".as_ptr()))?;
        let get_overlay: GetEffectiveOverlayFn = std::mem::transmute(proc);
        let mut guid = GUID::zeroed();
        if get_overlay(&mut guid) != 0 {
            return None;
        }
        if guid == GUID_OVERLAY_BEST_EFFICIENCY {
            Some(PowerMode::PowerSaver)
        } else if guid == GUID_OVERLAY_BEST_PERFORMANCE {
            Some(PowerMode::HighPerformance)
        } else if guid == GUID_OVERLAY_BALANCED || guid == GUID_BALANCED {
            Some(PowerMode::Balanced)
        } else {
            Some(PowerMode::Balanced)
        }
    }
}

fn set_power_overlay_mode(mode: PowerMode) -> bool {
    type SetActiveOverlayFn = unsafe extern "system" fn(*const GUID) -> u32;
    let guid = match mode {
        PowerMode::PowerSaver => &GUID_OVERLAY_BEST_EFFICIENCY,
        PowerMode::Balanced => &GUID_OVERLAY_BALANCED,
        PowerMode::HighPerformance => &GUID_OVERLAY_BEST_PERFORMANCE,
    };
    let dll_w = to_wide("powrprof.dll");
    unsafe {
        let Ok(hmod) = LoadLibraryW(PCWSTR(dll_w.as_ptr())) else {
            return false;
        };
        let Some(proc) = GetProcAddress(hmod, PCSTR(b"PowerSetActiveOverlayScheme\0".as_ptr()))
        else {
            return false;
        };
        let set_overlay: SetActiveOverlayFn = std::mem::transmute(proc);
        set_overlay(guid) == 0
    }
}

pub fn query_power_mode() -> Option<PowerMode> {
    if let Some(mode) = query_power_overlay_mode() {
        return Some(mode);
    }
    unsafe {
        let mut guid_ptr: *mut GUID = std::ptr::null_mut();
        if PowerGetActiveScheme(None, &mut guid_ptr).is_err() || guid_ptr.is_null() {
            return None;
        }
        let g = *guid_ptr;
        let _ = windows::Win32::Foundation::LocalFree(
            windows::Win32::Foundation::HLOCAL(guid_ptr as *mut c_void),
        );
        if g == GUID_POWER_SAVER {
            Some(PowerMode::PowerSaver)
        } else if g == GUID_HIGH_PERF {
            Some(PowerMode::HighPerformance)
        } else {
            Some(PowerMode::Balanced)
        }
    }
}

pub fn set_power_mode(mode: PowerMode) {
    if set_power_overlay_mode(mode) {
        return;
    }
    let guid = match mode {
        PowerMode::PowerSaver => &GUID_POWER_SAVER,
        PowerMode::Balanced => &GUID_BALANCED,
        PowerMode::HighPerformance => &GUID_HIGH_PERF,
    };
    unsafe {
        let _ = PowerSetActiveScheme(None, Some(guid));
    }
}

const IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS: u32 = 0x0023_0498;
const IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS: u32 = 0x0023_049C;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct DisplayBrightness {
    uc_display_policy: u8,
    uc_ac_brightness: u8,
    uc_dc_brightness: u8,
}

fn query_lcd_brightness() -> Option<u8> {
    let lcd_w = to_wide("\\\\.\\LCD");
    unsafe {
        let h = CreateFileW(
            PCWSTR(lcd_w.as_ptr()),
            0x8000_0000 | 0x4000_0000,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
        .ok()?;
        let mut db = DisplayBrightness::default();
        let mut ret: u32 = 0;
        let ok = DeviceIoControl(
            h,
            IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS,
            None,
            0,
            Some(&mut db as *mut _ as *mut c_void),
            size_of::<DisplayBrightness>() as u32,
            Some(&mut ret),
            None,
        )
        .is_ok();
        let _ = CloseHandle(h);
        if ok {
            let val = if db.uc_display_policy == 2 {
                db.uc_dc_brightness
            } else {
                db.uc_ac_brightness
            };
            Some(val.min(100))
        } else {
            None
        }
    }
}

fn set_lcd_brightness(pct: u8) -> Option<u8> {
    let pct = pct.min(100);
    let lcd_w = to_wide("\\\\.\\LCD");
    unsafe {
        let h = CreateFileW(
            PCWSTR(lcd_w.as_ptr()),
            0x8000_0000 | 0x4000_0000,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
        .ok()?;
        let mut db = DisplayBrightness {
            uc_display_policy: 3,
            uc_ac_brightness: pct,
            uc_dc_brightness: pct,
        };
        let mut ret: u32 = 0;
        let ok = DeviceIoControl(
            h,
            IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS,
            Some(&mut db as *mut _ as *const c_void),
            size_of::<DisplayBrightness>() as u32,
            None,
            0,
            Some(&mut ret),
            None,
        )
        .is_ok();
        let _ = CloseHandle(h);
        if ok {
            Some(pct)
        } else {
            None
        }
    }
}

fn query_ddc_brightness(hmon: windows::Win32::Graphics::Gdi::HMONITOR) -> Option<u8> {
    unsafe {
        let mut count: u32 = 0;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count).is_err() || count == 0 {
            return None;
        }
        let mut mons = PhysicalMonitorGuard(vec![PHYSICAL_MONITOR::default(); count as usize]);
        if GetPhysicalMonitorsFromHMONITOR(hmon, &mut mons.0).is_err() {
            return None;
        }
        let mut min_b = 0u32;
        let mut cur_b = 0u32;
        let mut max_b = 0u32;
        let ok = GetMonitorBrightness(
            mons.0[0].hPhysicalMonitor,
            &mut min_b,
            &mut cur_b,
            &mut max_b,
        ) != 0;
        if ok && max_b > min_b {
            let pct = ((cur_b.saturating_sub(min_b)) as f32 / (max_b - min_b) as f32) * 100.0;
            Some(pct.round().clamp(0.0, 100.0) as u8)
        } else {
            None
        }
    }
}

fn set_ddc_brightness(hmon: windows::Win32::Graphics::Gdi::HMONITOR, pct: u8) -> Option<u8> {
    let pct = pct.min(100);
    unsafe {
        let mut count: u32 = 0;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count).is_err() || count == 0 {
            return None;
        }
        let mut mons = PhysicalMonitorGuard(vec![PHYSICAL_MONITOR::default(); count as usize]);
        if GetPhysicalMonitorsFromHMONITOR(hmon, &mut mons.0).is_err() {
            return None;
        }
        let mut min_b = 0u32;
        let mut cur_b = 0u32;
        let mut max_b = 0u32;
        if GetMonitorBrightness(
            mons.0[0].hPhysicalMonitor,
            &mut min_b,
            &mut cur_b,
            &mut max_b,
        ) != 0
            && max_b > min_b
        {
            let target = min_b + (((max_b - min_b) as f32 * (pct as f32 / 100.0)).round() as u32);
            if SetMonitorBrightness(mons.0[0].hPhysicalMonitor, target) != 0 {
                return Some(pct);
            }
        }
        None
    }
}

/// Caches whether fast `\\.\LCD` IOCTL and DDC/CI brightness are supported so unsupported
/// monitors do not stall repeatedly during polls or slider drags.
pub struct CachedBrightness {
    lcd_supported: bool,
    ddc_supported: Option<bool>,
    last_hmon: isize,
}

impl Default for CachedBrightness {
    fn default() -> Self {
        Self::new()
    }
}

impl CachedBrightness {
    pub fn new() -> Self {
        Self {
            lcd_supported: query_lcd_brightness().is_some(),
            ddc_supported: None,
            last_hmon: 0,
        }
    }

    pub fn is_fast_lcd(&self) -> bool {
        self.lcd_supported
    }

    #[allow(dead_code)]
    pub fn reset_probe(&mut self) {
        self.lcd_supported = query_lcd_brightness().is_some();
        self.ddc_supported = None;
        self.last_hmon = 0;
    }

    pub fn query_brightness(&mut self, hwnd: HWND) -> Option<u8> {
        if self.lcd_supported {
            if let Some(pct) = query_lcd_brightness() {
                return Some(pct);
            }
            self.lcd_supported = false;
        }
        let hmon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY) };
        let hmon_raw = hmon.0 as isize;
        if hmon_raw != self.last_hmon {
            self.last_hmon = hmon_raw;
            self.ddc_supported = None;
        }
        if self.ddc_supported == Some(false) {
            return None;
        }
        let val = query_ddc_brightness(hmon);
        self.ddc_supported = Some(val.is_some());
        val
    }

    pub fn set_brightness(&mut self, hwnd: HWND, pct: u8) -> Option<u8> {
        let pct = pct.min(100);
        if self.lcd_supported {
            if let Some(applied) = set_lcd_brightness(pct) {
                return Some(applied);
            }
            self.lcd_supported = false;
        }
        let hmon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY) };
        let hmon_raw = hmon.0 as isize;
        if hmon_raw != self.last_hmon {
            self.last_hmon = hmon_raw;
            self.ddc_supported = None;
        }
        if self.ddc_supported == Some(false) {
            return None;
        }
        let applied = set_ddc_brightness(hmon, pct);
        if applied.is_some() {
            self.ddc_supported = Some(true);
        } else if self.ddc_supported.is_none() {
            self.ddc_supported = Some(false);
        }
        applied
    }
}

pub fn query_brightness(hwnd: HWND) -> Option<u8> {
    if let Some(pct) = query_lcd_brightness() {
        return Some(pct);
    }
    let hmon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY) };
    query_ddc_brightness(hmon)
}

fn query_bluetooth_api_fallback() -> bool {
    #[repr(C)]
    struct BthFindRadioParams {
        dw_size: u32,
    }
    type FindFirstFn =
        unsafe extern "system" fn(*const BthFindRadioParams, *mut HANDLE) -> HANDLE;
    type FindCloseFn = unsafe extern "system" fn(HANDLE) -> i32;
    type IsConnectableFn = unsafe extern "system" fn(HANDLE) -> i32;

    let dll_w = to_wide("BluetoothAPIs.dll");
    unsafe {
        let Ok(hmod) = LoadLibraryW(PCWSTR(dll_w.as_ptr())) else {
            return false;
        };
        let (Some(p_first), Some(p_close)) = (
            GetProcAddress(hmod, PCSTR(b"BluetoothFindFirstRadio\0".as_ptr())),
            GetProcAddress(hmod, PCSTR(b"BluetoothFindRadioClose\0".as_ptr())),
        ) else {
            return false;
        };
        let find_first: FindFirstFn = std::mem::transmute(p_first);
        let find_close: FindCloseFn = std::mem::transmute(p_close);
        let is_conn: Option<IsConnectableFn> =
            GetProcAddress(hmod, PCSTR(b"BluetoothIsConnectable\0".as_ptr()))
                .map(|p| std::mem::transmute(p));

        let params = BthFindRadioParams {
            dw_size: size_of::<BthFindRadioParams>() as u32,
        };
        let mut hradio = HANDLE::default();
        let hfind = find_first(&params, &mut hradio);
        if hfind.is_invalid() || hfind.0.is_null() {
            return false;
        }
        let _radio_guard = HandleGuard(hradio);
        let enabled = if let Some(f) = is_conn {
            f(hradio) != 0
        } else {
            true
        };
        let _ = find_close(hfind);
        enabled
    }
}

/// Queries Bluetooth radio state directly on the caller's MTA thread (zero thread spawn).
pub fn query_bluetooth_enabled_inline() -> bool {
    if let Some(on) = query_radio_state_inline(RadioKind::Bluetooth) {
        return on;
    }
    query_bluetooth_api_fallback()
}

pub fn query_bluetooth_enabled() -> bool {
    if let Some(on) = query_radio_state(RadioKind::Bluetooth) {
        return on;
    }
    query_bluetooth_api_fallback()
}

pub fn query_airplane_mode() -> bool {
    if AIRPLANE_IN_PLACE.load(Ordering::SeqCst) {
        return true;
    }
    let subkey_w = to_wide("SYSTEM\\CurrentControlSet\\Control\\RadioManagement\\SystemRadioState");
    unsafe {
        let mut hkey = zeroed();
        if RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(subkey_w.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return false;
        }
        let mut val: u32 = 0;
        let mut sz = size_of::<u32>() as u32;
        let mut rtype = REG_DWORD;
        let ok = RegQueryValueExW(
            hkey,
            PCWSTR::null(),
            None,
            Some(&mut rtype),
            Some(&mut val as *mut u32 as *mut u8),
            Some(&mut sz),
        )
        .is_ok()
            && rtype == REG_DWORD;
        let _ = RegCloseKey(hkey);
        ok && val != 0
    }
}

fn hkl_to_info(hkl: HKL) -> KeyboardLayoutInfo {
    let raw = hkl.0 as usize;
    let lang_id = (raw & 0xFFFF) as u32;
    let lcid = lang_id;

    let read_loc = |lctype: u32| -> String {
        let mut buf = [0u16; 128];
        let n = unsafe { GetLocaleInfoW(lcid, lctype, Some(&mut buf)) };
        if n > 1 {
            String::from_utf16_lossy(&buf[..(n - 1) as usize])
        } else {
            String::new()
        }
    };

    let mut lang_short = read_loc(LOCALE_SISO639LANGNAME2).to_ascii_uppercase();
    if lang_short.is_empty() {
        lang_short = "ENG".to_string();
    }
    let mut region_short = read_loc(LOCALE_SISO3166CTRYNAME).to_ascii_uppercase();
    if region_short.is_empty() {
        region_short = "US".to_string();
    }
    let mut display_name = read_loc(LOCALE_SLOCALIZEDDISPLAYNAME);
    if display_name.is_empty() {
        display_name = format!("{lang_short} ({region_short})");
    }

    KeyboardLayoutInfo {
        hkl: hkl.0 as isize,
        lang_short,
        region_short,
        display_name,
    }
}

pub fn query_active_keyboard_layout() -> KeyboardLayoutInfo {
    unsafe {
        let fg = GetForegroundWindow();
        let tid = if !fg.0.is_null() {
            GetWindowThreadProcessId(fg, None)
        } else {
            0
        };
        let hkl = GetKeyboardLayout(tid);
        hkl_to_info(hkl)
    }
}

pub fn list_keyboard_layouts() -> Vec<KeyboardLayoutInfo> {
    unsafe {
        let count = GetKeyboardLayoutList(None);
        if count <= 0 {
            return vec![query_active_keyboard_layout()];
        }
        let mut list = vec![HKL::default(); count as usize];
        let got = GetKeyboardLayoutList(Some(&mut list));
        list.truncate(got.max(0) as usize);
        let mut out: Vec<KeyboardLayoutInfo> = list.into_iter().map(hkl_to_info).collect();
        if out.is_empty() {
            out.push(KeyboardLayoutInfo::default());
        }
        out
    }
}

pub fn switch_keyboard_layout(hkl_raw: isize) {
    unsafe {
        let fg = GetForegroundWindow();
        if !fg.0.is_null() {
            let _ = PostMessageW(fg, WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(hkl_raw));
        }
    }
}

pub fn query_memory_stats() -> (u8, f32, f32) {
    unsafe {
        let mut ms = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        if GlobalMemoryStatusEx(&mut ms).is_ok() && ms.ullTotalPhys > 0 {
            let total_gb = ms.ullTotalPhys as f32 / (1024.0 * 1024.0 * 1024.0);
            let avail_gb = ms.ullAvailPhys as f32 / (1024.0 * 1024.0 * 1024.0);
            let used_gb = (total_gb - avail_gb).max(0.0);
            return (ms.dwMemoryLoad.min(100) as u8, used_gb, total_gb);
        }
    }
    (0, 0.0, 0.0)
}

/// Fast full snapshot query for the persistent MTA worker thread (reuses cached audio &
/// brightness handles and calls WinRT radio/hotspot APIs inline with zero thread spawns).
pub fn query_snapshot_on_worker(
    hwnd: HWND,
    audio: &mut CachedAudioEndpoint,
    bright: &mut CachedBrightness,
) -> SystemStatusSnapshot {
    let (mem_pct, mem_used, mem_total) = query_memory_stats();
    SystemStatusSnapshot {
        wifi: query_wifi(),
        bluetooth_on: query_bluetooth_enabled_inline(),
        airplane_mode: query_airplane_mode(),
        night_light_on: is_night_light_enabled(),
        hotspot_on: query_hotspot_inline(),
        audio: audio.query_audio(),
        battery: query_battery(),
        brightness_pct: bright.query_brightness(hwnd),
        power_mode: query_power_mode(),
        keyboard: query_active_keyboard_layout(),
        media: Default::default(),
        radio: Default::default(),
        memory_used_pct: mem_pct,
        memory_used_gb: mem_used,
        memory_total_gb: mem_total,
    }
}

/// Lightweight fast poll for the 1s taskbar status update.
pub fn query_bar_status_on_worker(
    audio: &mut CachedAudioEndpoint,
) -> (WifiStatus, AudioStatus, BatteryStatus, KeyboardLayoutInfo) {
    (
        query_wifi(),
        audio.query_audio(),
        query_battery(),
        query_active_keyboard_layout(),
    )
}

/// Wakes or focuses a tray app by locating an existing top-level window for `pid`, or
/// launching its expanded executable path (standard single-instance wake behavior).
pub fn activate_tray_app(pid: Option<u32>, exe_path: &str) {
    struct FindByPid {
        target_pid: u32,
        found: isize,
    }
    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let st = &mut *(lparam.0 as *mut FindByPid);
        let mut p = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut p));
        if p == st.target_pid && IsWindowVisible(hwnd).as_bool() {
            st.found = hwnd.0 as isize;
            return BOOL(0);
        }
        BOOL(1)
    }

    if let Some(target_pid) = pid {
        let mut st = FindByPid {
            target_pid,
            found: 0,
        };
        unsafe {
            let _ = EnumWindows(Some(cb), LPARAM(&mut st as *mut _ as isize));
        }
        if st.found != 0 {
            let h = HWND(st.found as *mut _);
            unsafe {
                if IsIconic(h).as_bool() {
                    let _ = ShowWindow(h, SW_RESTORE);
                } else {
                    let _ = ShowWindow(h, SW_SHOW);
                }
            }
            force_foreground(h);
            return;
        }
    }

    let expanded = expand_shell_icon_path(exe_path);
    if !expanded.is_empty() {
        shell_open(&expanded, "");
    }
}
