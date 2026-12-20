//! Shared system Light/Dark theme, DWM accent color sync, Liquid Glass tokens,
//! suite-wide theme persistence/broadcast, and Win32 dark-mode menu support.

/// Superellipse (`|u|^4 + |v|^4 = 1`) 13-point corner lookup table for continuous squircles.
pub const SQUIRCLE_N4: [(f32, f32); 13] = [
    (0.00000, 1.00000),
    (0.00203, 0.70000),
    (0.01601, 0.50000),
    (0.04485, 0.36000),
    (0.08007, 0.27000),
    (0.11968, 0.20500),
    (0.15910, 0.15910),
    (0.20500, 0.11968),
    (0.27000, 0.08007),
    (0.36000, 0.04485),
    (0.50000, 0.01601),
    (0.70000, 0.00203),
    (1.00000, 0.00000),
];

pub const WINLITE_THEME_BROADCAST_MSG: &str = "WinLiteThemeChanged";
pub const WINLITE_CONFIG_BROADCAST_MSG: &str = "WinLiteConfigChanged";

pub fn shared_theme_file_path() -> Option<std::path::PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .map(|base| base.join("WinLite").join("theme.json"))
}

pub fn load_shared_theme_from_path(path: &std::path::Path) -> Option<ThemePreset> {
    let raw = std::fs::read_to_string(path).ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with('{') {
        let body = trimmed.strip_prefix('{')?.strip_suffix('}')?;
        for pair in body.split(',') {
            let Some((k_raw, v_raw)) = pair.split_once(':') else {
                continue;
            };
            let Some(key) = k_raw.trim().strip_prefix('"').and_then(|s| s.strip_suffix('"')) else {
                continue;
            };
            if key == "theme" {
                let id = v_raw.trim().strip_prefix('"')?.strip_suffix('"')?;
                return Some(ThemePreset::parse(id));
            }
        }
        None
    } else {
        Some(ThemePreset::parse(trimmed.trim_matches('"')))
    }
}

pub fn save_shared_theme_to_path(path: &std::path::Path, preset: ThemePreset) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = format!("{{\n  \"theme\": \"{}\"\n}}\n", preset.as_str());
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, json.as_bytes()).is_ok() {
        if std::fs::rename(&tmp, path).is_ok() {
            return Ok(());
        }
        let _ = std::fs::remove_file(&tmp);
    }
    std::fs::write(path, json.as_bytes())
}

pub fn load_shared_theme_preset() -> Option<ThemePreset> {
    let _ = reload_custom_theme();
    shared_theme_file_path().and_then(|p| load_shared_theme_from_path(&p))
}

pub fn save_shared_theme_preset(preset: ThemePreset) {
    if let Some(path) = shared_theme_file_path() {
        let _ = save_shared_theme_to_path(&path, preset);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CustomThemeConfig {
    pub base_hex: u32,
    pub panel_hex: u32,
    pub accent_hex: u32,
    pub use_system_accent: bool,
    pub opacity_pct: u8,
    pub backdrop: BackdropKind,
    pub light_mode: bool,
    pub use_squircles: bool,
}

impl Default for CustomThemeConfig {
    fn default() -> Self {
        Self {
            base_hex: 0x0E1320,
            panel_hex: 0x1A2236,
            accent_hex: 0x38BDF8,
            use_system_accent: false,
            opacity_pct: 45,
            backdrop: BackdropKind::ClearGlass,
            light_mode: false,
            use_squircles: true,
        }
    }
}

impl CustomThemeConfig {
    pub fn derive_panel_hex(base_hex: u32, light_mode: bool) -> u32 {
        let base = RgbColor::from_hex(base_hex);
        let blended = if light_mode {
            base.blend(RgbColor::new(20, 28, 43), 0.08)
        } else {
            base.blend(RgbColor::new(255, 255, 255), 0.11)
        };
        ((blended.r as u32) << 16) | ((blended.g as u32) << 8) | (blended.b as u32)
    }

    pub fn clamped_opacity(self) -> f32 {
        if self.backdrop == BackdropKind::None {
            1.0
        } else {
            self.opacity_pct.clamp(10, 100) as f32 / 100.0
        }
    }

    pub fn effective_mode(self) -> ThemeMode {
        if self.light_mode {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        }
    }

    pub fn resolved_accent(self, system_accent: RgbColor) -> RgbColor {
        if self.use_system_accent {
            system_accent
        } else {
            RgbColor::from_hex(self.accent_hex)
        }
    }
}

static CUSTOM_THEME_CACHE: parking_lot::Mutex<Option<CustomThemeConfig>> =
    parking_lot::Mutex::new(None);

pub fn custom_theme_file_path() -> Option<std::path::PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .map(|base| base.join("WinLite").join("custom_theme.json"))
}

fn parse_hex_rgb_value(s: &str) -> Option<u32> {
    let clean = s.trim().trim_matches('"').trim_start_matches('#');
    if clean.len() == 6 {
        u32::from_str_radix(clean, 16).ok().map(|v| v & 0x00FF_FFFF)
    } else {
        None
    }
}

pub fn load_custom_theme_from_path(path: &std::path::Path) -> Option<CustomThemeConfig> {
    let raw = std::fs::read_to_string(path).ok()?;
    let trimmed = raw.trim();
    let body = trimmed.strip_prefix('{')?.strip_suffix('}')?;
    let mut cfg = CustomThemeConfig::default();
    let mut saw_panel = false;
    for pair in body.split(',') {
        let Some((k_raw, v_raw)) = pair.split_once(':') else {
            continue;
        };
        let Some(key) = k_raw.trim().strip_prefix('"').and_then(|s| s.strip_suffix('"')) else {
            continue;
        };
        let val = v_raw.trim();
        match key {
            "base_hex" => {
                if let Some(hex) = parse_hex_rgb_value(val) {
                    cfg.base_hex = hex;
                }
            }
            "panel_hex" => {
                if let Some(hex) = parse_hex_rgb_value(val) {
                    cfg.panel_hex = hex;
                    saw_panel = true;
                }
            }
            "accent_hex" => {
                if let Some(hex) = parse_hex_rgb_value(val) {
                    cfg.accent_hex = hex;
                }
            }
            "use_system_accent" => {
                if val == "true" {
                    cfg.use_system_accent = true;
                } else if val == "false" {
                    cfg.use_system_accent = false;
                }
            }
            "opacity_pct" => {
                if let Ok(pct) = val.parse::<u8>() {
                    cfg.opacity_pct = pct.clamp(10, 100);
                }
            }
            "backdrop" => {
                let s = val.trim_matches('"');
                cfg.backdrop = BackdropKind::parse(s);
            }
            "light_mode" => {
                if val == "true" {
                    cfg.light_mode = true;
                } else if val == "false" {
                    cfg.light_mode = false;
                }
            }
            "use_squircles" => {
                if val == "true" {
                    cfg.use_squircles = true;
                } else if val == "false" {
                    cfg.use_squircles = false;
                }
            }
            _ => {}
        }
    }
    if !saw_panel {
        cfg.panel_hex = CustomThemeConfig::derive_panel_hex(cfg.base_hex, cfg.light_mode);
    }
    Some(cfg)
}

pub fn save_custom_theme_to_path(
    path: &std::path::Path,
    cfg: &CustomThemeConfig,
) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = format!(
        "{{\n  \"base_hex\": \"#{:06X}\",\n  \"panel_hex\": \"#{:06X}\",\n  \"accent_hex\": \"#{:06X}\",\n  \"use_system_accent\": {},\n  \"opacity_pct\": {},\n  \"backdrop\": \"{}\",\n  \"light_mode\": {},\n  \"use_squircles\": {}\n}}\n",
        cfg.base_hex & 0x00FF_FFFF,
        cfg.panel_hex & 0x00FF_FFFF,
        cfg.accent_hex & 0x00FF_FFFF,
        cfg.use_system_accent,
        cfg.opacity_pct.clamp(10, 100),
        cfg.backdrop.as_str(),
        cfg.light_mode,
        cfg.use_squircles,
    );
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, json.as_bytes()).is_ok() {
        if std::fs::rename(&tmp, path).is_ok() {
            return Ok(());
        }
        let _ = std::fs::remove_file(&tmp);
    }
    std::fs::write(path, json.as_bytes())
}

pub fn cached_custom_theme() -> CustomThemeConfig {
    let guard = CUSTOM_THEME_CACHE.lock();
    if let Some(cfg) = *guard {
        return cfg;
    }
    drop(guard);
    let loaded = custom_theme_file_path()
        .and_then(|p| load_custom_theme_from_path(&p))
        .unwrap_or_default();
    let mut guard = CUSTOM_THEME_CACHE.lock();
    *guard = Some(loaded);
    loaded
}

pub fn reload_custom_theme() -> CustomThemeConfig {
    let loaded = custom_theme_file_path()
        .and_then(|p| load_custom_theme_from_path(&p))
        .unwrap_or_default();
    let mut guard = CUSTOM_THEME_CACHE.lock();
    *guard = Some(loaded);
    loaded
}

pub fn save_custom_theme(cfg: &CustomThemeConfig) {
    let normalized = CustomThemeConfig {
        base_hex: cfg.base_hex & 0x00FF_FFFF,
        panel_hex: cfg.panel_hex & 0x00FF_FFFF,
        accent_hex: cfg.accent_hex & 0x00FF_FFFF,
        opacity_pct: cfg.opacity_pct.clamp(10, 100),
        ..*cfg
    };
    {
        let mut guard = CUSTOM_THEME_CACHE.lock();
        *guard = Some(normalized);
    }
    if let Some(path) = custom_theme_file_path() {
        let _ = save_custom_theme_to_path(&path, &normalized);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackdropKind {
    None,
    ClearGlass,
    Mica,
    MicaAlt,
    Acrylic,
}

impl BackdropKind {
    pub const ALL: &'static [BackdropKind] = &[
        BackdropKind::ClearGlass,
        BackdropKind::Acrylic,
        BackdropKind::Mica,
        BackdropKind::MicaAlt,
        BackdropKind::None,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            BackdropKind::ClearGlass => "clear_glass",
            BackdropKind::Acrylic => "acrylic",
            BackdropKind::Mica => "mica",
            BackdropKind::MicaAlt => "mica_alt",
            BackdropKind::None => "none",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "clear_glass" | "clearglass" | "clear" => BackdropKind::ClearGlass,
            "acrylic" => BackdropKind::Acrylic,
            "mica" => BackdropKind::Mica,
            "mica_alt" | "micaalt" => BackdropKind::MicaAlt,
            "none" | "opaque" | "solid" => BackdropKind::None,
            _ => BackdropKind::ClearGlass,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            BackdropKind::ClearGlass => "Clear Glass",
            BackdropKind::Acrylic => "Acrylic",
            BackdropKind::Mica => "Mica",
            BackdropKind::MicaAlt => "Mica Alt",
            BackdropKind::None => "Opaque",
        }
    }

    /// Returns the `DWMWA_SYSTEMBACKDROP_TYPE` value for Windows 11 DWM.
    pub const fn dwm_system_backdrop_value(self) -> i32 {
        match self {
            BackdropKind::None | BackdropKind::ClearGlass => 1, // DWMSBT_NONE
            BackdropKind::Mica => 2,                            // DWMSBT_MAINWINDOW
            BackdropKind::Acrylic => 3,                         // DWMSBT_TRANSIENTWINDOW
            BackdropKind::MicaAlt => 4,                         // DWMSBT_TABBEDWINDOW
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemePreset {
    #[default]
    AdaptiveLiquidGlass,
    OriginalFluentMica,
    OledObsidian,
    LinearDark,
    VisionFrostedGlass,
    CatppuccinMocha,
    CatppuccinLatte,
    TokyoNight,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemeMeta {
    pub id: &'static str,
    pub name: &'static str,
    pub subtitle: &'static str,
    pub material_label: &'static str,
    pub ram_tier: &'static str,
    pub ram_estimate: &'static str,
    pub backdrop: BackdropKind,
    pub use_squircles: bool,
    pub forced_mode: Option<ThemeMode>,
    pub swatch_bg: RgbColor,
    pub swatch_panel: RgbColor,
    pub swatch_accent: RgbColor,
}

impl ThemePreset {
    pub const ALL: &'static [ThemePreset] = &[
        ThemePreset::AdaptiveLiquidGlass,
        ThemePreset::OriginalFluentMica,
        ThemePreset::OledObsidian,
        ThemePreset::LinearDark,
        ThemePreset::VisionFrostedGlass,
        ThemePreset::CatppuccinMocha,
        ThemePreset::CatppuccinLatte,
        ThemePreset::TokyoNight,
        ThemePreset::Custom,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            ThemePreset::AdaptiveLiquidGlass => "liquid_glass",
            ThemePreset::OriginalFluentMica => "original_mica",
            ThemePreset::OledObsidian => "oled_obsidian",
            ThemePreset::LinearDark => "linear_dark",
            ThemePreset::VisionFrostedGlass => "vision_frosted",
            ThemePreset::CatppuccinMocha => "catppuccin_mocha",
            ThemePreset::CatppuccinLatte => "catppuccin_latte",
            ThemePreset::TokyoNight => "tokyo_night",
            ThemePreset::Custom => "custom",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.trim() {
            "liquid_glass" => ThemePreset::AdaptiveLiquidGlass,
            "original_mica" => ThemePreset::OriginalFluentMica,
            "oled_obsidian" => ThemePreset::OledObsidian,
            "linear_dark" => ThemePreset::LinearDark,
            "vision_frosted" => ThemePreset::VisionFrostedGlass,
            "catppuccin_mocha" => ThemePreset::CatppuccinMocha,
            "catppuccin_latte" => ThemePreset::CatppuccinLatte,
            "tokyo_night" => ThemePreset::TokyoNight,
            "custom" => ThemePreset::Custom,
            _ => ThemePreset::AdaptiveLiquidGlass,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            ThemePreset::AdaptiveLiquidGlass => "Liquid Glass",
            ThemePreset::OriginalFluentMica => "Original Mica",
            ThemePreset::OledObsidian => "OLED Obsidian",
            ThemePreset::LinearDark => "Linear Dark",
            ThemePreset::VisionFrostedGlass => "Vision Glass",
            ThemePreset::CatppuccinMocha => "Catppuccin Mocha",
            ThemePreset::CatppuccinLatte => "Catppuccin Latte",
            ThemePreset::TokyoNight => "Tokyo Night",
            ThemePreset::Custom => "Custom",
        }
    }

    pub fn backdrop(self) -> BackdropKind {
        match self {
            ThemePreset::Custom => cached_custom_theme().backdrop,
            _ => self.meta().backdrop,
        }
    }

    pub fn use_squircles(self) -> bool {
        match self {
            ThemePreset::Custom => cached_custom_theme().use_squircles,
            _ => self.meta().use_squircles,
        }
    }

    pub fn meta(self) -> ThemeMeta {
        match self {
            ThemePreset::AdaptiveLiquidGlass => ThemeMeta {
                id: "liquid_glass",
                name: "Adaptive Liquid Glass",
                subtitle: "Pure transparent glass (zero blur), squircles & system accent",
                material_label: "Clear Glass",
                ram_tier: "Lowest",
                ram_estimate: "~44 MB · 0 MB DWM",
                backdrop: BackdropKind::ClearGlass,
                use_squircles: true,
                forced_mode: None,
                swatch_bg: RgbColor::from_hex(0x0E1118),
                swatch_panel: RgbColor::from_hex(0x22293A),
                swatch_accent: RgbColor::from_hex(0x3B9EFF),
            },
            ThemePreset::OriginalFluentMica => ThemeMeta {
                id: "original_mica",
                name: "Original (Win11 Mica)",
                subtitle: "Classic Fluent Mica surface with native Windows accent",
                material_label: "Win11 Mica",
                ram_tier: "Low",
                ram_estimate: "~46 MB · ~3 MB DWM",
                backdrop: BackdropKind::Mica,
                use_squircles: false,
                forced_mode: None,
                swatch_bg: RgbColor::from_hex(0x181615),
                swatch_panel: RgbColor::from_hex(0x2A2726),
                swatch_accent: RgbColor::from_hex(0x0078D4),
            },
            ThemePreset::OledObsidian => ThemeMeta {
                id: "oled_obsidian",
                name: "OLED Obsidian",
                subtitle: "True #000000 black surfaces & razor-thin 1px borders",
                material_label: "Flat Opaque",
                ram_tier: "Lowest",
                ram_estimate: "~44 MB · 0 MB DWM",
                backdrop: BackdropKind::None,
                use_squircles: false,
                forced_mode: Some(ThemeMode::Dark),
                swatch_bg: RgbColor::from_hex(0x000000),
                swatch_panel: RgbColor::from_hex(0x111114),
                swatch_accent: RgbColor::from_hex(0x38BDF8),
            },
            ThemePreset::LinearDark => ThemeMeta {
                id: "linear_dark",
                name: "Linear Dark",
                subtitle: "Ultra-minimal charcoal slate with electric indigo focus",
                material_label: "Flat Opaque",
                ram_tier: "Lowest",
                ram_estimate: "~44 MB · 0 MB DWM",
                backdrop: BackdropKind::None,
                use_squircles: false,
                forced_mode: Some(ThemeMode::Dark),
                swatch_bg: RgbColor::from_hex(0x0D1017),
                swatch_panel: RgbColor::from_hex(0x171B26),
                swatch_accent: RgbColor::from_hex(0x6366F1),
            },
            ThemePreset::VisionFrostedGlass => ThemeMeta {
                id: "vision_frosted",
                name: "Vision Frosted Glass",
                subtitle: "Airy frosted glassmorphism & luminous specular rims",
                material_label: "Acrylic Glass",
                ram_tier: "Moderate",
                ram_estimate: "~52 MB · ~10 MB DWM",
                backdrop: BackdropKind::Acrylic,
                use_squircles: true,
                forced_mode: None,
                swatch_bg: RgbColor::from_hex(0x1D2433),
                swatch_panel: RgbColor::from_hex(0x3A455C),
                swatch_accent: RgbColor::from_hex(0x60A5FA),
            },
            ThemePreset::CatppuccinMocha => ThemeMeta {
                id: "catppuccin_mocha",
                name: "Catppuccin Mocha",
                subtitle: "Cozy deep indigo-slate with pastel mauve & lavender",
                material_label: "Mica Alt",
                ram_tier: "Low",
                ram_estimate: "~46 MB · ~3 MB DWM",
                backdrop: BackdropKind::MicaAlt,
                use_squircles: false,
                forced_mode: Some(ThemeMode::Dark),
                swatch_bg: RgbColor::from_hex(0x1E1E2E),
                swatch_panel: RgbColor::from_hex(0x313244),
                swatch_accent: RgbColor::from_hex(0xCBA6F7),
            },
            ThemePreset::CatppuccinLatte => ThemeMeta {
                id: "catppuccin_latte",
                name: "Catppuccin Latte",
                subtitle: "Warm creamy paper light mode with soft pastel accents",
                material_label: "Win11 Mica",
                ram_tier: "Low",
                ram_estimate: "~46 MB · ~3 MB DWM",
                backdrop: BackdropKind::Mica,
                use_squircles: false,
                forced_mode: Some(ThemeMode::Light),
                swatch_bg: RgbColor::from_hex(0xEFF1F5),
                swatch_panel: RgbColor::from_hex(0xCCD0DA),
                swatch_accent: RgbColor::from_hex(0x8839EF),
            },
            ThemePreset::TokyoNight => ThemeMeta {
                id: "tokyo_night",
                name: "Tokyo Night",
                subtitle: "Midnight navy neon-noir with electric blue & cyan",
                material_label: "Mica Alt",
                ram_tier: "Low",
                ram_estimate: "~46 MB · ~3 MB DWM",
                backdrop: BackdropKind::MicaAlt,
                use_squircles: false,
                forced_mode: Some(ThemeMode::Dark),
                swatch_bg: RgbColor::from_hex(0x1A1B26),
                swatch_panel: RgbColor::from_hex(0x24283B),
                swatch_accent: RgbColor::from_hex(0x7AA2F7),
            },
            ThemePreset::Custom => {
                let c = cached_custom_theme();
                let (ram_tier, ram_estimate) = match c.backdrop {
                    BackdropKind::ClearGlass | BackdropKind::None => {
                        ("Lowest", "~44 MB · 0 MB DWM")
                    }
                    BackdropKind::Mica | BackdropKind::MicaAlt => ("Low", "~46 MB · ~3 MB DWM"),
                    BackdropKind::Acrylic => ("Moderate", "~52 MB · ~10 MB DWM"),
                };
                ThemeMeta {
                    id: "custom",
                    name: "Custom Theme",
                    subtitle: "User-defined colors, opacity, backdrop & corners",
                    material_label: c.backdrop.label(),
                    ram_tier,
                    ram_estimate,
                    backdrop: c.backdrop,
                    use_squircles: c.use_squircles,
                    forced_mode: Some(c.effective_mode()),
                    swatch_bg: RgbColor::from_hex(c.base_hex),
                    swatch_panel: RgbColor::from_hex(c.panel_hex),
                    swatch_accent: RgbColor::from_hex(c.accent_hex),
                }
            }
        }
    }

    pub fn effective_mode(self, system_mode: ThemeMode) -> ThemeMode {
        match self {
            ThemePreset::Custom => cached_custom_theme().effective_mode(),
            _ => match self.meta().forced_mode {
                Some(m) => m,
                None => system_mode,
            },
        }
    }

    pub const fn dwm_border_colorref(self, system_mode: ThemeMode) -> u32 {
        match self {
            ThemePreset::OledObsidian => 0x002A_2727, // #27272A
            ThemePreset::LinearDark => 0x0033_241E,   // #1E2433
            _ => {
                let _ = system_mode;
                0xFFFF_FFFE // DWMWA_COLOR_NONE
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RgbColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl RgbColor {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub const fn from_hex(hex: u32) -> Self {
        Self {
            r: ((hex >> 16) & 0xFF) as u8,
            g: ((hex >> 8) & 0xFF) as u8,
            b: (hex & 0xFF) as u8,
        }
    }

    /// Relative luminance in [0.0, 1.0] (Rec. 709 linear approximation).
    pub fn relative_luminance(self) -> f32 {
        let r = self.r as f32 / 255.0;
        let g = self.g as f32 / 255.0;
        let b = self.b as f32 / 255.0;
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    pub fn blend(self, other: RgbColor, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let inv = 1.0 - t;
        Self {
            r: (self.r as f32 * inv + other.r as f32 * t).round().clamp(0.0, 255.0) as u8,
            g: (self.g as f32 * inv + other.g as f32 * t).round().clamp(0.0, 255.0) as u8,
            b: (self.b as f32 * inv + other.b as f32 * t).round().clamp(0.0, 255.0) as u8,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

/// Alias used by Direct2D drawing APIs across the Win-Lite suite.
pub type ColorF = Rgba;

impl Rgba {
    pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb_u8(r: u8, g: u8, b: u8, a: f32) -> Self {
        Self {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a,
        }
    }

    pub const fn from_rgb(rgb: RgbColor, a: f32) -> Self {
        Self::rgb_u8(rgb.r, rgb.g, rgb.b, a)
    }

    pub const fn hex_alpha(rgb: u32, a: f32) -> Self {
        Self::rgb_u8(
            ((rgb >> 16) & 0xFF) as u8,
            ((rgb >> 8) & 0xFF) as u8,
            (rgb & 0xFF) as u8,
            a,
        )
    }

    pub const fn with_alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }

    #[cfg(windows)]
    pub fn to_d2d(self) -> windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
        windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
            r: self.r,
            g: self.g,
            b: self.b,
            a: self.a,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DwmThemeColors {
    pub immersive_dark: i32,
    pub border_colorref: u32,
    pub caption_colorref: u32,
}

pub fn dwm_colors(mode: ThemeMode) -> DwmThemeColors {
    match mode {
        ThemeMode::Dark => DwmThemeColors {
            immersive_dark: 1,
            border_colorref: 0x0040_3C3A,
            // DWMWA_COLOR_DEFAULT (0xFFFFFFFF) lets DWM Acrylic show through the native caption.
            caption_colorref: 0xFFFF_FFFF,
        },
        ThemeMode::Light => DwmThemeColors {
            immersive_dark: 0,
            border_colorref: 0x00D4_D0CC,
            caption_colorref: 0xFFFF_FFFF,
        },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DwmWindowConfig {
    pub colors: DwmThemeColors,
    pub backdrop: BackdropKind,
    pub acrylic_fallback_abgr: u32,
}

const fn colorref_from_hex(rgb: u32) -> u32 {
    let r = (rgb >> 16) & 0xFF;
    let g = (rgb >> 8) & 0xFF;
    let b = rgb & 0xFF;
    (b << 16) | (g << 8) | r
}

pub fn dwm_window_config(preset: ThemePreset, system_mode: ThemeMode) -> DwmWindowConfig {
    let backdrop = preset.backdrop();
    let eff_mode = preset.effective_mode(system_mode);
    let mut colors = dwm_colors(eff_mode);
    match preset {
        ThemePreset::OledObsidian => {
            colors.border_colorref = colorref_from_hex(0x27272A);
            colors.caption_colorref = colorref_from_hex(0x000000);
        }
        ThemePreset::LinearDark => {
            colors.border_colorref = colorref_from_hex(0x1E2433);
            colors.caption_colorref = colorref_from_hex(0x0D1017);
        }
        ThemePreset::CatppuccinMocha => {
            colors.border_colorref = colorref_from_hex(0x45475A);
        }
        ThemePreset::CatppuccinLatte => {
            colors.border_colorref = colorref_from_hex(0xBCC0CC);
        }
        ThemePreset::TokyoNight => {
            colors.border_colorref = colorref_from_hex(0x414868);
        }
        ThemePreset::Custom => {
            let c = cached_custom_theme();
            if c.backdrop == BackdropKind::None {
                colors.caption_colorref = colorref_from_hex(c.base_hex);
                colors.border_colorref = colorref_from_hex(c.panel_hex);
            }
        }
        ThemePreset::AdaptiveLiquidGlass
        | ThemePreset::OriginalFluentMica
        | ThemePreset::VisionFrostedGlass => {}
    }
    let acrylic_fallback_abgr = match eff_mode {
        ThemeMode::Dark => 0x381E_1814,
        ThemeMode::Light => 0x48FC_F7F4,
    };
    DwmWindowConfig {
        colors,
        backdrop,
        acrylic_fallback_abgr,
    }
}

pub const DEFAULT_ACCENT_RGB: RgbColor = RgbColor::from_hex(0x0078D4);
pub const WIN11_CYAN_RGB: RgbColor = RgbColor::from_hex(0x60CDFF);

/// Parses `HKCU\...\Personalize\AppsUseLightTheme` (`0` = Dark, non-zero = Light, missing = Dark).
pub fn parse_apps_use_light_theme_dword(val: Option<u32>) -> ThemeMode {
    match val {
        Some(v) if v != 0 => ThemeMode::Light,
        _ => ThemeMode::Dark,
    }
}

/// Parses a `DwmGetColorizationColor` `0xAARRGGBB` value into an `RgbColor`.
pub fn parse_colorization_argb(argb: u32) -> RgbColor {
    RgbColor {
        r: ((argb >> 16) & 0xFF) as u8,
        g: ((argb >> 8) & 0xFF) as u8,
        b: (argb & 0xFF) as u8,
    }
}

/// Derives `(primary_accent, deep_accent)` ensuring contrast on dark or light surfaces.
pub fn derive_accent_colors(base: RgbColor, mode: ThemeMode) -> (RgbColor, RgbColor) {
    let lum = base.relative_luminance();
    match mode {
        ThemeMode::Dark => {
            let primary = if lum < 0.48 {
                let boost = ((0.52 - lum) / 0.52).clamp(0.28, 0.52);
                base.blend(RgbColor::new(255, 255, 255), boost)
            } else {
                base
            };
            let deep = if lum > 0.65 {
                base.blend(RgbColor::new(0, 0, 0), 0.30)
            } else {
                base
            };
            (primary, deep)
        }
        ThemeMode::Light => {
            let primary = if lum > 0.42 {
                let darken = ((lum - 0.32) / 0.68).clamp(0.20, 0.50);
                base.blend(RgbColor::new(0, 0, 0), darken)
            } else {
                base
            };
            let deep = primary.blend(RgbColor::new(0, 0, 0), 0.16);
            (primary, deep)
        }
    }
}

/// Returns true when a `WM_SETTINGCHANGE` `lParam` string relates to Windows theme/accent updates.
pub fn is_theme_setting_change(section: Option<&str>) -> bool {
    match section {
        None => true,
        Some(s) if s.is_empty() => true,
        Some(s) => {
            s.eq_ignore_ascii_case("ImmersiveColorSet")
                || s.eq_ignore_ascii_case("WindowsThemeElement")
        }
    }
}

#[cfg(windows)]
pub mod win {
    use super::{
        parse_apps_use_light_theme_dword, parse_colorization_argb, RgbColor, ThemeMode,
        DEFAULT_ACCENT_RGB, WINLITE_CONFIG_BROADCAST_MSG, WINLITE_THEME_BROADCAST_MSG,
    };
    use crate::win_util::to_wide;
    use std::mem::{size_of, transmute, zeroed};
    use std::sync::OnceLock;
    use windows::core::{PCSTR, PCWSTR};
    use windows::Win32::Foundation::{BOOL, LPARAM, WPARAM};
    use windows::Win32::Graphics::Dwm::DwmGetColorizationColor;
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY_CURRENT_USER, KEY_QUERY_VALUE,
        REG_DWORD,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        RegisterWindowMessageW, SendNotifyMessageW, HWND_BROADCAST,
    };

    type FnSetPreferredAppMode = unsafe extern "system" fn(i32) -> i32;
    type FnFlushMenuThemes = unsafe extern "system" fn();

    struct UxThemeOrdinals {
        set_preferred_app_mode: Option<FnSetPreferredAppMode>,
        flush_menu_themes: Option<FnFlushMenuThemes>,
    }

    static UXTHEME_ORDINALS: OnceLock<UxThemeOrdinals> = OnceLock::new();

    fn load_uxtheme_ordinals() -> &'static UxThemeOrdinals {
        UXTHEME_ORDINALS.get_or_init(|| unsafe {
            let dll_w = to_wide("uxtheme.dll");
            let Ok(hmod) = LoadLibraryW(PCWSTR(dll_w.as_ptr())) else {
                return UxThemeOrdinals {
                    set_preferred_app_mode: None,
                    flush_menu_themes: None,
                };
            };
            let p_set = GetProcAddress(hmod, PCSTR(135usize as *const u8))
                .map(|f| transmute::<_, FnSetPreferredAppMode>(f));
            let p_flush = GetProcAddress(hmod, PCSTR(136usize as *const u8))
                .map(|f| transmute::<_, FnFlushMenuThemes>(f));
            UxThemeOrdinals {
                set_preferred_app_mode: p_set,
                flush_menu_themes: p_flush,
            }
        })
    }

    /// Applies Win32 popup menu dark/light theme via `uxtheme.dll` ordinals 135 & 136.
    /// `AllowDark = 1` in Dark mode, `Default = 0` in Light mode.
    pub fn apply_native_menu_theme(mode: ThemeMode) {
        let fns = load_uxtheme_ordinals();
        let app_mode = match mode {
            ThemeMode::Dark => 1,  // PreferredAppMode::AllowDark
            ThemeMode::Light => 0, // PreferredAppMode::Default
        };
        unsafe {
            if let Some(set_mode) = fns.set_preferred_app_mode {
                let _ = set_mode(app_mode);
            }
            if let Some(flush) = fns.flush_menu_themes {
                flush();
            }
        }
    }

    /// Reads `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize\AppsUseLightTheme`.
    pub fn read_system_theme_mode() -> ThemeMode {
        let subkey_w =
            to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
        let value_w = to_wide("AppsUseLightTheme");
        unsafe {
            let mut hkey = zeroed();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey_w.as_ptr()),
                0,
                KEY_QUERY_VALUE,
                &mut hkey,
            )
            .is_err()
            {
                return ThemeMode::Dark;
            }
            let mut data: u32 = 0;
            let mut size = size_of::<u32>() as u32;
            let mut rtype = REG_DWORD;
            let ok = RegQueryValueExW(
                hkey,
                PCWSTR(value_w.as_ptr()),
                None,
                Some(&mut rtype),
                Some(&mut data as *mut u32 as *mut u8),
                Some(&mut size),
            )
            .is_ok();
            let _ = RegCloseKey(hkey);
            if ok && rtype == REG_DWORD {
                parse_apps_use_light_theme_dword(Some(data))
            } else {
                parse_apps_use_light_theme_dword(None)
            }
        }
    }

    /// Reads the live Windows DWM colorization accent color.
    pub fn read_dwm_accent_color() -> RgbColor {
        unsafe {
            let mut argb: u32 = 0;
            let mut opaque = BOOL(0);
            if DwmGetColorizationColor(&mut argb, &mut opaque).is_ok() {
                parse_colorization_argb(argb)
            } else {
                DEFAULT_ACCENT_RGB
            }
        }
    }

    /// Initializes native Win32 menu theming at startup before any window or menu is created.
    pub fn init_native_menu_theme() -> ThemeMode {
        let mode = read_system_theme_mode();
        apply_native_menu_theme(mode);
        mode
    }

    /// Broadcasts `WinLiteThemeChanged` asynchronously to all top-level Win-Lite windows.
    pub fn broadcast_theme_changed() {
        let msg_w = to_wide(WINLITE_THEME_BROADCAST_MSG);
        unsafe {
            let msg = RegisterWindowMessageW(PCWSTR(msg_w.as_ptr()));
            if msg != 0 {
                let _ = SendNotifyMessageW(HWND_BROADCAST, msg, WPARAM(0), LPARAM(0));
            }
        }
    }

    /// Broadcasts `WinLiteConfigChanged` asynchronously to all top-level Win-Lite windows.
    pub fn broadcast_config_changed() {
        let msg_w = to_wide(WINLITE_CONFIG_BROADCAST_MSG);
        unsafe {
            let msg = RegisterWindowMessageW(PCWSTR(msg_w.as_ptr()));
            if msg != 0 {
                let _ = SendNotifyMessageW(HWND_BROADCAST, msg, WPARAM(0), LPARAM(0));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn squircle_lut_satisfies_superellipse_n4() {
        for &(dx, dy) in &SQUIRCLE_N4 {
            let u = 1.0 - dx;
            let v = 1.0 - dy;
            let lhs = u.powi(4) + v.powi(4);
            assert!(
                (lhs - 1.0).abs() < 0.01,
                "SQUIRCLE_N4 point ({dx}, {dy}) gave {lhs}"
            );
        }
    }

    #[test]
    fn parses_apps_use_light_theme_dword() {
        assert_eq!(parse_apps_use_light_theme_dword(None), ThemeMode::Dark);
        assert_eq!(parse_apps_use_light_theme_dword(Some(0)), ThemeMode::Dark);
        assert_eq!(parse_apps_use_light_theme_dword(Some(1)), ThemeMode::Light);
        assert_eq!(parse_apps_use_light_theme_dword(Some(2)), ThemeMode::Light);
    }

    #[test]
    fn parses_dwm_colorization_argb() {
        assert_eq!(
            parse_colorization_argb(0xFF00_78D4),
            RgbColor::new(0x00, 0x78, 0xD4)
        );
        assert_eq!(
            parse_colorization_argb(0x80E8_1123),
            RgbColor::new(0xE8, 0x11, 0x23)
        );
    }

    #[test]
    fn accent_derivation_maintains_contrast_in_both_modes() {
        let dark_src = RgbColor::new(10, 20, 40);
        let (dark_primary, _) = derive_accent_colors(dark_src, ThemeMode::Dark);
        assert!(dark_primary.relative_luminance() > dark_src.relative_luminance());

        let light_src = RgbColor::new(240, 245, 255);
        let (light_primary, _) = derive_accent_colors(light_src, ThemeMode::Light);
        assert!(light_primary.relative_luminance() < light_src.relative_luminance());
    }

    #[test]
    fn setting_change_filter_matches_theme_sections() {
        assert!(is_theme_setting_change(None));
        assert!(is_theme_setting_change(Some("")));
        assert!(is_theme_setting_change(Some("ImmersiveColorSet")));
        assert!(is_theme_setting_change(Some("windowsthemeelement")));
        assert!(!is_theme_setting_change(Some("Environment")));
    }

    #[test]
    fn all_presets_have_unique_ids_and_roundtrip() {
        let mut seen = std::collections::HashSet::new();
        for &preset in ThemePreset::ALL {
            let meta = preset.meta();
            assert!(seen.insert(meta.id), "duplicate preset id: {}", meta.id);
            assert_eq!(preset.as_str(), meta.id);
            assert_eq!(ThemePreset::parse(meta.id), preset);
            assert_eq!(preset.backdrop(), meta.backdrop);
            assert_eq!(preset.use_squircles(), meta.use_squircles);
        }
        assert_eq!(
            ThemePreset::parse("unknown_preset"),
            ThemePreset::AdaptiveLiquidGlass
        );
    }

    #[test]
    fn shared_theme_file_roundtrips() {
        let path = std::env::temp_dir().join(format!(
            "win_lite_core_theme_test_{}.json",
            std::process::id()
        ));
        for &preset in ThemePreset::ALL {
            save_shared_theme_to_path(&path, preset).expect("save succeeds");
            assert_eq!(load_shared_theme_from_path(&path), Some(preset));
        }
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn dwm_colors_and_window_config_match_modes() {
        assert_eq!(dwm_colors(ThemeMode::Dark).immersive_dark, 1);
        assert_eq!(dwm_colors(ThemeMode::Light).immersive_dark, 0);
        let oled = dwm_window_config(ThemePreset::OledObsidian, ThemeMode::Light);
        assert_eq!(oled.colors.immersive_dark, 1);
        assert_eq!(oled.backdrop, BackdropKind::None);
        let latte = dwm_window_config(ThemePreset::CatppuccinLatte, ThemeMode::Dark);
        assert_eq!(latte.colors.immersive_dark, 0);
        assert_eq!(latte.backdrop, BackdropKind::Mica);
        assert_eq!(ThemePreset::AdaptiveLiquidGlass.backdrop(), BackdropKind::ClearGlass);
        assert_eq!(ThemePreset::VisionFrostedGlass.backdrop(), BackdropKind::Acrylic);
        assert_eq!(ThemePreset::parse("custom"), ThemePreset::Custom);
    }

    #[test]
    fn custom_theme_json_roundtrip() {
        let path = std::env::temp_dir().join(format!(
            "win_lite_core_custom_theme_test_{}.json",
            std::process::id()
        ));
        let cfg = CustomThemeConfig {
            base_hex: 0x1B1024,
            panel_hex: CustomThemeConfig::derive_panel_hex(0x1B1024, false),
            accent_hex: 0xEC4899,
            use_system_accent: true,
            opacity_pct: 60,
            backdrop: BackdropKind::Acrylic,
            light_mode: false,
            use_squircles: false,
        };
        save_custom_theme_to_path(&path, &cfg).expect("save custom theme");
        let loaded = load_custom_theme_from_path(&path).expect("load custom theme");
        assert_eq!(loaded, cfg);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn backdrop_kind_parse_and_labels_roundtrip() {
        for &bk in BackdropKind::ALL {
            assert_eq!(BackdropKind::parse(bk.as_str()), bk);
            assert!(!bk.label().is_empty());
        }
        assert_eq!(BackdropKind::parse("opaque"), BackdropKind::None);
        assert_eq!(BackdropKind::parse("unknown"), BackdropKind::ClearGlass);
    }
}
