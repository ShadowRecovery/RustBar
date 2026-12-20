//! Lightweight WinRT SMTC (GlobalSystemMediaTransportControls) controller.
//! Runs exclusively on the existing MTA `SysWorker` thread and never loads album-art bitmaps.

use crate::win_util::send_single_key;
use rust_taskbar::model::{MediaStatus, RadioStatus, LOFI_STATIONS};
use windows::core::HSTRING;
use windows::Foundation::Uri;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession, GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Media::Core::MediaSource;
use windows::Media::Playback::{MediaPlaybackState, MediaPlayer};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK,
};

pub struct CachedMediaController {
    manager: Option<GlobalSystemMediaTransportControlsSessionManager>,
    init_attempted: bool,
}

impl Default for CachedMediaController {
    fn default() -> Self {
        Self::new()
    }
}

impl CachedMediaController {
    pub fn new() -> Self {
        Self {
            manager: None,
            init_attempted: false,
        }
    }

    fn ensure_manager(&mut self) -> Option<&GlobalSystemMediaTransportControlsSessionManager> {
        if !self.init_attempted {
            self.init_attempted = true;
            self.manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                .ok()
                .and_then(|op| op.get().ok());
        }
        self.manager.as_ref()
    }

    fn current_session(&mut self) -> Option<GlobalSystemMediaTransportControlsSession> {
        let mgr = self.ensure_manager()?;
        mgr.GetCurrentSession().ok()
    }

    pub fn query(&mut self) -> MediaStatus {
        let Some(session) = self.current_session() else {
            return MediaStatus::default();
        };

        let status = session
            .GetPlaybackInfo()
            .and_then(|info| info.PlaybackStatus())
            .ok();
        let is_playing = match status {
            Some(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing) => true,
            Some(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Paused) => false,
            _ => return MediaStatus::default(),
        };

        let source_aumid = session
            .SourceAppUserModelId()
            .map(|h| h.to_string())
            .unwrap_or_default();
        let source_app = friendly_source_app(&source_aumid);

        let (mut title, artist) = session
            .TryGetMediaPropertiesAsync()
            .ok()
            .and_then(|op| op.get().ok())
            .map(|props| {
                let t = props.Title().map(|h| h.to_string()).unwrap_or_default();
                let a = props.Artist().map(|h| h.to_string()).unwrap_or_default();
                (t.trim().to_string(), a.trim().to_string())
            })
            .unwrap_or_default();

        if title.is_empty() && artist.is_empty() {
            title = if !source_app.is_empty() {
                source_app.clone()
            } else if is_playing {
                "Playing".to_string()
            } else {
                "Paused".to_string()
            };
        }

        MediaStatus {
            active: true,
            is_playing,
            title,
            artist,
            source_app,
            source_aumid,
        }
    }

    pub fn toggle_play_pause(&mut self) {
        let ok = self
            .current_session()
            .and_then(|s| s.TryTogglePlayPauseAsync().ok())
            .and_then(|op| op.get().ok())
            .unwrap_or(false);
        if !ok {
            send_single_key(VK_MEDIA_PLAY_PAUSE);
        }
    }

    pub fn next_track(&mut self) {
        let ok = self
            .current_session()
            .and_then(|s| s.TrySkipNextAsync().ok())
            .and_then(|op| op.get().ok())
            .unwrap_or(false);
        if !ok {
            send_single_key(VK_MEDIA_NEXT_TRACK);
        }
    }

    pub fn prev_track(&mut self) {
        let ok = self
            .current_session()
            .and_then(|s| s.TrySkipPreviousAsync().ok())
            .and_then(|op| op.get().ok())
            .unwrap_or(false);
        if !ok {
            send_single_key(VK_MEDIA_PREV_TRACK);
        }
    }
}

fn friendly_source_app(aumid: &str) -> String {
    let trimmed = aumid.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let low = trimmed.to_ascii_lowercase();
    if low.starts_with("chrome") || low.contains("google.chrome") {
        return "Chrome".to_string();
    }
    if low.starts_with("msedge") || low.contains("microsoftedge") {
        return "Edge".to_string();
    }
    if low.contains("spotify") {
        return "Spotify".to_string();
    }
    if low.contains("brave") {
        return "Brave".to_string();
    }
    if low.contains("firefox") {
        return "Firefox".to_string();
    }
    if low.contains("vlc") {
        return "VLC".to_string();
    }
    let base = trimmed
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(trimmed)
        .split('!')
        .next()
        .unwrap_or(trimmed)
        .split('_')
        .next()
        .unwrap_or(trimmed);
    base.strip_suffix(".exe")
        .or_else(|| base.strip_suffix(".EXE"))
        .unwrap_or(base)
        .trim()
        .to_string()
}

/// Lazy WinRT `MediaPlayer` for built-in 24/7 Lofi Radio streams.
/// Holds `None` until the user starts a station (**0 bytes** idle RAM) and calls
/// `Close()` + `trim_working_set()` on Stop.
pub struct LofiRadioPlayer {
    player: Option<MediaPlayer>,
    status: RadioStatus,
}

impl Default for LofiRadioPlayer {
    fn default() -> Self {
        Self::new()
    }
}

impl LofiRadioPlayer {
    pub fn new() -> Self {
        Self {
            player: None,
            status: RadioStatus::default(),
        }
    }

    pub fn play_station(&mut self, idx: usize) -> RadioStatus {
        let Some(station) = LOFI_STATIONS.get(idx) else {
            return self.status.clone();
        };

        if self.player.is_none() {
            match MediaPlayer::new() {
                Ok(mp) => {
                    if let Ok(cm) = mp.CommandManager() {
                        let _ = cm.SetIsEnabled(false);
                    }
                    let _ = mp.SetVolume(self.status.volume_pct as f64 / 100.0);
                    self.player = Some(mp);
                }
                Err(e) => {
                    self.status.is_playing = false;
                    self.status.is_buffering = false;
                    self.status.error = format!("Audio init failed: {e}");
                    return self.status.clone();
                }
            }
        }

        let Some(mp) = self.player.as_ref() else {
            return self.status.clone();
        };

        let uri = match Uri::CreateUri(&HSTRING::from(station.url)) {
            Ok(u) => u,
            Err(e) => {
                self.status.error = format!("Invalid stream URL: {e}");
                return self.status.clone();
            }
        };
        let src = match MediaSource::CreateFromUri(&uri) {
            Ok(s) => s,
            Err(e) => {
                self.status.error = format!("Stream open failed: {e}");
                return self.status.clone();
            }
        };

        let _ = mp.SetVolume(self.status.volume_pct as f64 / 100.0);
        if let Err(e) = mp.SetSource(&src) {
            self.status.is_playing = false;
            self.status.is_buffering = false;
            self.status.error = format!("Source error: {e}");
            return self.status.clone();
        }
        if let Err(e) = mp.Play() {
            self.status.is_playing = false;
            self.status.is_buffering = false;
            self.status.error = format!("Play failed: {e}");
            return self.status.clone();
        }

        self.status.active_station = Some(idx);
        self.status.is_playing = true;
        self.status.is_buffering = true;
        self.status.error.clear();
        self.status.clone()
    }

    pub fn toggle_play_pause(&mut self) -> RadioStatus {
        if self.status.is_playing || self.status.is_buffering {
            if let Some(mp) = self.player.as_ref() {
                let _ = mp.Pause();
            }
            self.status.is_playing = false;
            self.status.is_buffering = false;
            return self.status.clone();
        }
        if let Some(mp) = self.player.as_ref() {
            let _ = mp.Play();
            self.status.is_playing = true;
            self.status.is_buffering = true;
            self.status.error.clear();
            return self.status.clone();
        }
        let idx = self.status.active_station.unwrap_or(0);
        self.play_station(idx)
    }

    pub fn next_station(&mut self) -> RadioStatus {
        let len = LOFI_STATIONS.len();
        let next = self
            .status
            .active_station
            .map(|i| (i + 1) % len)
            .unwrap_or(0);
        self.play_station(next)
    }

    pub fn prev_station(&mut self) -> RadioStatus {
        let len = LOFI_STATIONS.len();
        let prev = self
            .status
            .active_station
            .map(|i| (i + len - 1) % len)
            .unwrap_or(0);
        self.play_station(prev)
    }

    pub fn stop(&mut self) -> RadioStatus {
        if let Some(mp) = self.player.take() {
            let _ = mp.Pause();
            let _ = mp.Close();
            drop(mp);
            crate::win_util::trim_working_set();
        }
        self.status.active_station = None;
        self.status.is_playing = false;
        self.status.is_buffering = false;
        self.status.error.clear();
        self.status.clone()
    }

    pub fn set_volume_pct(&mut self, pct: u8) -> RadioStatus {
        let clamped = pct.min(100);
        self.status.volume_pct = clamped;
        if let Some(mp) = self.player.as_ref() {
            let _ = mp.SetVolume(clamped as f64 / 100.0);
        }
        self.status.clone()
    }

    pub fn sync_state(&mut self) -> RadioStatus {
        if let Some(mp) = self.player.as_ref() {
            if let Ok(sess) = mp.PlaybackSession() {
                if let Ok(st) = sess.PlaybackState() {
                    match st {
                        MediaPlaybackState::Playing => {
                            self.status.is_playing = true;
                            self.status.is_buffering = false;
                        }
                        MediaPlaybackState::Opening | MediaPlaybackState::Buffering => {
                            self.status.is_buffering = true;
                        }
                        MediaPlaybackState::Paused => {
                            self.status.is_playing = false;
                            self.status.is_buffering = false;
                        }
                        _ => {}
                    }
                }
            }
        }
        self.status.clone()
    }
}
