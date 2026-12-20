use win_lite_core::theme::{
    cached_custom_theme, derive_accent_colors, RgbColor, Rgba, ThemeMode, ThemePreset,
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SettingsPalette {
    pub bg_top: Rgba,
    pub bg_bot: Rgba,
    pub sidebar_top: Rgba,
    pub sidebar_bot: Rgba,
    pub card_top: Rgba,
    pub card_bot: Rgba,
    pub hover: Rgba,
    pub active_bg: Rgba,
    pub hairline: Rgba,
    pub text: Rgba,
    pub muted: Rgba,
    pub accent: Rgba,
    pub accent_deep: Rgba,
    pub accent_text: Rgba,
    pub toggle_off: Rgba,
    pub toggle_knob: Rgba,
    pub sheen_top: Rgba,
    pub rim_top: Rgba,
    pub rim_mid: Rgba,
    pub rim_bot: Rgba,
    pub ok_badge: Rgba,
    pub warn_badge: Rgba,
    pub danger_badge: Rgba,
}

impl SettingsPalette {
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
        let (acc_p, acc_d) = derive_accent_colors(accent_src, eff_mode);
        let accent = Rgba::from_rgb(acc_p, 1.0);
        let accent_deep = Rgba::from_rgb(acc_d, 1.0);
        let accent_text = if acc_p.relative_luminance() > 0.56 {
            Rgba::hex_alpha(0x0B0E14, 0.98)
        } else {
            Rgba::rgb_u8(255, 255, 255, 0.98)
        };

        match (preset, eff_mode) {
            (ThemePreset::OledObsidian, _) => Self {
                bg_top: Rgba::hex_alpha(0x000000, 1.0),
                bg_bot: Rgba::hex_alpha(0x000000, 1.0),
                sidebar_top: Rgba::hex_alpha(0x070709, 1.0),
                sidebar_bot: Rgba::hex_alpha(0x050507, 1.0),
                card_top: Rgba::hex_alpha(0x111114, 1.0),
                card_bot: Rgba::hex_alpha(0x0D0D10, 1.0),
                hover: Rgba::rgb_u8(255, 255, 255, 0.08),
                active_bg: Rgba::from_rgb(acc_p, 0.16),
                hairline: Rgba::hex_alpha(0x27272A, 0.95),
                text: Rgba::hex_alpha(0xF4F4F5, 0.98),
                muted: Rgba::hex_alpha(0xA1A1AA, 0.92),
                accent,
                accent_deep,
                accent_text,
                toggle_off: Rgba::hex_alpha(0x27272A, 1.0),
                toggle_knob: Rgba::hex_alpha(0xFFFFFF, 0.96),
                sheen_top: Rgba::rgb_u8(255, 255, 255, 0.0),
                rim_top: Rgba::hex_alpha(0x27272A, 0.95),
                rim_mid: Rgba::hex_alpha(0x27272A, 0.70),
                rim_bot: Rgba::hex_alpha(0x27272A, 0.55),
                ok_badge: Rgba::hex_alpha(0x22C55E, 0.95),
                warn_badge: Rgba::hex_alpha(0xF59E0B, 0.95),
                danger_badge: Rgba::hex_alpha(0xEF4444, 0.95),
            },
            (ThemePreset::LinearDark, _) => Self {
                bg_top: Rgba::hex_alpha(0x0D1017, 1.0),
                bg_bot: Rgba::hex_alpha(0x0A0C12, 1.0),
                sidebar_top: Rgba::hex_alpha(0x111520, 1.0),
                sidebar_bot: Rgba::hex_alpha(0x0E121B, 1.0),
                card_top: Rgba::hex_alpha(0x171B26, 1.0),
                card_bot: Rgba::hex_alpha(0x131722, 1.0),
                hover: Rgba::rgb_u8(255, 255, 255, 0.07),
                active_bg: Rgba::from_rgb(acc_p, 0.18),
                hairline: Rgba::hex_alpha(0x262C3D, 0.90),
                text: Rgba::hex_alpha(0xEEF2FF, 0.97),
                muted: Rgba::hex_alpha(0x94A3B8, 0.92),
                accent,
                accent_deep,
                accent_text,
                toggle_off: Rgba::hex_alpha(0x2B3348, 1.0),
                toggle_knob: Rgba::hex_alpha(0xFFFFFF, 0.96),
                sheen_top: Rgba::rgb_u8(255, 255, 255, 0.04),
                rim_top: Rgba::hex_alpha(0x334155, 0.72),
                rim_mid: Rgba::hex_alpha(0x1E293B, 0.56),
                rim_bot: Rgba::hex_alpha(0x1E293B, 0.42),
                ok_badge: Rgba::hex_alpha(0x34D399, 0.95),
                warn_badge: Rgba::hex_alpha(0xFBBF24, 0.95),
                danger_badge: Rgba::hex_alpha(0xF87171, 0.95),
            },
            (ThemePreset::CatppuccinMocha, _) => Self {
                bg_top: Rgba::hex_alpha(0x1E1E2E, 0.88),
                bg_bot: Rgba::hex_alpha(0x181825, 0.94),
                sidebar_top: Rgba::hex_alpha(0x181825, 0.72),
                sidebar_bot: Rgba::hex_alpha(0x11111B, 0.80),
                card_top: Rgba::hex_alpha(0x313244, 0.74),
                card_bot: Rgba::hex_alpha(0x28293A, 0.68),
                hover: Rgba::hex_alpha(0x45475A, 0.55),
                active_bg: Rgba::from_rgb(acc_p, 0.22),
                hairline: Rgba::hex_alpha(0x45475A, 0.70),
                text: Rgba::hex_alpha(0xCDD6F4, 0.98),
                muted: Rgba::hex_alpha(0xA6ADC8, 0.92),
                accent,
                accent_deep,
                accent_text,
                toggle_off: Rgba::hex_alpha(0x45475A, 0.95),
                toggle_knob: Rgba::hex_alpha(0xCDD6F4, 0.98),
                sheen_top: Rgba::rgb_u8(255, 255, 255, 0.08),
                rim_top: Rgba::hex_alpha(0x585B70, 0.60),
                rim_mid: Rgba::hex_alpha(0x45475A, 0.35),
                rim_bot: Rgba::hex_alpha(0x313244, 0.25),
                ok_badge: Rgba::hex_alpha(0xA6E3A1, 0.95),
                warn_badge: Rgba::hex_alpha(0xF9E2AF, 0.95),
                danger_badge: Rgba::hex_alpha(0xF38BA8, 0.95),
            },
            (ThemePreset::CatppuccinLatte, _) => Self {
                bg_top: Rgba::hex_alpha(0xEFF1F5, 0.90),
                bg_bot: Rgba::hex_alpha(0xE6E9EF, 0.95),
                sidebar_top: Rgba::hex_alpha(0xDCE0E8, 0.72),
                sidebar_bot: Rgba::hex_alpha(0xCCD0DA, 0.76),
                card_top: Rgba::hex_alpha(0xFFFFFF, 0.80),
                card_bot: Rgba::hex_alpha(0xF5F7FA, 0.72),
                hover: Rgba::hex_alpha(0x4C4F69, 0.09),
                active_bg: Rgba::from_rgb(acc_p, 0.14),
                hairline: Rgba::hex_alpha(0xBCC0CC, 0.75),
                text: Rgba::hex_alpha(0x4C4F69, 0.98),
                muted: Rgba::hex_alpha(0x6C6F85, 0.92),
                accent,
                accent_deep,
                accent_text,
                toggle_off: Rgba::hex_alpha(0xACB0BE, 0.95),
                toggle_knob: Rgba::hex_alpha(0xFFFFFF, 0.99),
                sheen_top: Rgba::hex_alpha(0xFFFFFF, 0.45),
                rim_top: Rgba::hex_alpha(0xFFFFFF, 0.85),
                rim_mid: Rgba::hex_alpha(0xBCC0CC, 0.55),
                rim_bot: Rgba::hex_alpha(0x9CA0B0, 0.35),
                ok_badge: Rgba::hex_alpha(0x40A02B, 0.95),
                warn_badge: Rgba::hex_alpha(0xDF8E1D, 0.95),
                danger_badge: Rgba::hex_alpha(0xD20F39, 0.95),
            },
            (ThemePreset::TokyoNight, _) => Self {
                bg_top: Rgba::hex_alpha(0x1A1B26, 0.88),
                bg_bot: Rgba::hex_alpha(0x16161E, 0.94),
                sidebar_top: Rgba::hex_alpha(0x16161E, 0.76),
                sidebar_bot: Rgba::hex_alpha(0x111218, 0.84),
                card_top: Rgba::hex_alpha(0x24283B, 0.76),
                card_bot: Rgba::hex_alpha(0x1F2335, 0.70),
                hover: Rgba::hex_alpha(0x414868, 0.45),
                active_bg: Rgba::from_rgb(acc_p, 0.22),
                hairline: Rgba::hex_alpha(0x414868, 0.65),
                text: Rgba::hex_alpha(0xC0CAF5, 0.98),
                muted: Rgba::hex_alpha(0x9AA5CE, 0.92),
                accent,
                accent_deep,
                accent_text,
                toggle_off: Rgba::hex_alpha(0x414868, 0.95),
                toggle_knob: Rgba::hex_alpha(0xE0E6FF, 0.98),
                sheen_top: Rgba::rgb_u8(255, 255, 255, 0.08),
                rim_top: Rgba::hex_alpha(0x565F89, 0.58),
                rim_mid: Rgba::hex_alpha(0x414868, 0.36),
                rim_bot: Rgba::hex_alpha(0x24283B, 0.24),
                ok_badge: Rgba::hex_alpha(0x9ECE6A, 0.95),
                warn_badge: Rgba::hex_alpha(0xE0AF68, 0.95),
                danger_badge: Rgba::hex_alpha(0xF7768E, 0.95),
            },
            (ThemePreset::Custom, mode) => {
                let c = cached_custom_theme();
                let base = RgbColor::from_hex(c.base_hex);
                let panel = RgbColor::from_hex(c.panel_hex);
                let op = c.clamped_opacity();
                let bot_op = (op + 0.08).clamp(0.10, 1.0);
                let is_opaque = c.backdrop == win_lite_core::theme::BackdropKind::None;
                let side_op = if is_opaque { 1.0 } else { (op * 0.45).clamp(0.08, 0.88) };
                match mode {
                    ThemeMode::Dark => {
                        let dark_bot = base.blend(RgbColor::new(0, 0, 0), 0.28);
                        Self {
                            bg_top: Rgba::from_rgb(base, op),
                            bg_bot: Rgba::from_rgb(dark_bot, bot_op),
                            sidebar_top: Rgba::from_rgb(panel.blend(base, 0.45), side_op),
                            sidebar_bot: Rgba::from_rgb(dark_bot, (side_op + 0.06).clamp(0.10, 0.96)),
                            card_top: Rgba::from_rgb(panel, if is_opaque { 1.0 } else { (op * 0.42).clamp(0.10, 0.86) }),
                            card_bot: Rgba::from_rgb(base, if is_opaque { 1.0 } else { (op * 0.28).clamp(0.06, 0.78) }),
                            hover: Rgba::rgb_u8(255, 255, 255, 0.12),
                            active_bg: Rgba::from_rgb(acc_p, 0.24),
                            hairline: Rgba::rgb_u8(255, 255, 255, 0.14),
                            text: Rgba::rgb_u8(245, 248, 255, 0.98),
                            muted: Rgba::rgb_u8(190, 200, 220, 0.86),
                            accent,
                            accent_deep,
                            accent_text,
                            toggle_off: Rgba::rgb_u8(255, 255, 255, 0.20),
                            toggle_knob: Rgba::rgb_u8(255, 255, 255, 0.98),
                            sheen_top: Rgba::rgb_u8(255, 255, 255, if is_opaque { 0.03 } else { 0.14 }),
                            rim_top: Rgba::rgb_u8(255, 255, 255, if is_opaque { 0.20 } else { 0.46 }),
                            rim_mid: Rgba::rgb_u8(255, 255, 255, 0.16),
                            rim_bot: Rgba::rgb_u8(255, 255, 255, 0.06),
                            ok_badge: Rgba::hex_alpha(0x4ADE80, 0.95),
                            warn_badge: Rgba::hex_alpha(0xFBBF24, 0.95),
                            danger_badge: Rgba::hex_alpha(0xF87171, 0.95),
                        }
                    }
                    ThemeMode::Light => {
                        let light_bot = base.blend(RgbColor::new(210, 220, 236), 0.35);
                        Self {
                            bg_top: Rgba::from_rgb(base, op),
                            bg_bot: Rgba::from_rgb(light_bot, bot_op),
                            sidebar_top: Rgba::from_rgb(panel, side_op),
                            sidebar_bot: Rgba::from_rgb(light_bot, (side_op + 0.06).clamp(0.12, 0.96)),
                            card_top: Rgba::hex_alpha(0xFFFFFF, if is_opaque { 0.92 } else { (op * 0.72).clamp(0.32, 0.92) }),
                            card_bot: Rgba::from_rgb(panel, if is_opaque { 0.94 } else { (op * 0.46).clamp(0.18, 0.86) }),
                            hover: Rgba::hex_alpha(0x141C2B, 0.08),
                            active_bg: Rgba::from_rgb(acc_p, 0.18),
                            hairline: Rgba::hex_alpha(0x141C2B, 0.13),
                            text: Rgba::hex_alpha(0x141C2B, 0.97),
                            muted: Rgba::hex_alpha(0x475569, 0.88),
                            accent,
                            accent_deep,
                            accent_text,
                            toggle_off: Rgba::hex_alpha(0x94A3B8, 0.65),
                            toggle_knob: Rgba::hex_alpha(0xFFFFFF, 0.99),
                            sheen_top: Rgba::hex_alpha(0xFFFFFF, if is_opaque { 0.22 } else { 0.48 }),
                            rim_top: Rgba::hex_alpha(0xFFFFFF, 0.88),
                            rim_mid: Rgba::hex_alpha(0xFFFFFF, 0.46),
                            rim_bot: Rgba::hex_alpha(0x141C2B, 0.14),
                            ok_badge: Rgba::hex_alpha(0x16A34A, 0.95),
                            warn_badge: Rgba::hex_alpha(0xD97706, 0.95),
                            danger_badge: Rgba::hex_alpha(0xDC2626, 0.95),
                        }
                    }
                }
            }
            (ThemePreset::AdaptiveLiquidGlass, ThemeMode::Dark) => Self {
                bg_top: Rgba::hex_alpha(0x121826, 0.36),
                bg_bot: Rgba::hex_alpha(0x0A0E17, 0.44),
                sidebar_top: Rgba::hex_alpha(0x0E1320, 0.14),
                sidebar_bot: Rgba::hex_alpha(0x090C14, 0.18),
                card_top: Rgba::rgb_u8(255, 255, 255, 0.10),
                card_bot: Rgba::rgb_u8(255, 255, 255, 0.04),
                hover: Rgba::rgb_u8(255, 255, 255, 0.12),
                active_bg: Rgba::from_rgb(acc_p, 0.24),
                hairline: Rgba::rgb_u8(255, 255, 255, 0.14),
                text: Rgba::rgb_u8(245, 248, 255, 0.98),
                muted: Rgba::rgb_u8(190, 200, 220, 0.86),
                accent,
                accent_deep,
                accent_text,
                toggle_off: Rgba::rgb_u8(255, 255, 255, 0.20),
                toggle_knob: Rgba::rgb_u8(255, 255, 255, 0.98),
                sheen_top: Rgba::rgb_u8(255, 255, 255, 0.14),
                rim_top: Rgba::rgb_u8(255, 255, 255, 0.46),
                rim_mid: Rgba::rgb_u8(255, 255, 255, 0.16),
                rim_bot: Rgba::rgb_u8(255, 255, 255, 0.06),
                ok_badge: Rgba::hex_alpha(0x4ADE80, 0.95),
                warn_badge: Rgba::hex_alpha(0xFBBF24, 0.95),
                danger_badge: Rgba::hex_alpha(0xF87171, 0.95),
            },
            (ThemePreset::AdaptiveLiquidGlass, ThemeMode::Light) => Self {
                bg_top: Rgba::hex_alpha(0xF6F9FF, 0.46),
                bg_bot: Rgba::hex_alpha(0xE8EFFA, 0.54),
                sidebar_top: Rgba::hex_alpha(0xEEF3FB, 0.20),
                sidebar_bot: Rgba::hex_alpha(0xDFE8F6, 0.26),
                card_top: Rgba::hex_alpha(0xFFFFFF, 0.48),
                card_bot: Rgba::hex_alpha(0xF4F7FC, 0.30),
                hover: Rgba::hex_alpha(0x141C2B, 0.08),
                active_bg: Rgba::from_rgb(acc_p, 0.18),
                hairline: Rgba::hex_alpha(0x141C2B, 0.13),
                text: Rgba::hex_alpha(0x141C2B, 0.97),
                muted: Rgba::hex_alpha(0x475569, 0.88),
                accent,
                accent_deep,
                accent_text,
                toggle_off: Rgba::hex_alpha(0x94A3B8, 0.65),
                toggle_knob: Rgba::hex_alpha(0xFFFFFF, 0.99),
                sheen_top: Rgba::hex_alpha(0xFFFFFF, 0.48),
                rim_top: Rgba::hex_alpha(0xFFFFFF, 0.88),
                rim_mid: Rgba::hex_alpha(0xFFFFFF, 0.46),
                rim_bot: Rgba::hex_alpha(0x141C2B, 0.14),
                ok_badge: Rgba::hex_alpha(0x16A34A, 0.95),
                warn_badge: Rgba::hex_alpha(0xD97706, 0.95),
                danger_badge: Rgba::hex_alpha(0xDC2626, 0.95),
            },
            (_, ThemeMode::Dark) => Self {
                bg_top: Rgba::hex_alpha(0x121826, 0.36),
                bg_bot: Rgba::hex_alpha(0x0A0E17, 0.46),
                sidebar_top: Rgba::hex_alpha(0x0E1320, 0.38),
                sidebar_bot: Rgba::hex_alpha(0x090C14, 0.44),
                card_top: Rgba::rgb_u8(255, 255, 255, 0.09),
                card_bot: Rgba::rgb_u8(255, 255, 255, 0.04),
                hover: Rgba::rgb_u8(255, 255, 255, 0.11),
                active_bg: Rgba::from_rgb(acc_p, 0.24),
                hairline: Rgba::rgb_u8(255, 255, 255, 0.12),
                text: Rgba::rgb_u8(245, 248, 255, 0.98),
                muted: Rgba::rgb_u8(190, 200, 220, 0.84),
                accent,
                accent_deep,
                accent_text,
                toggle_off: Rgba::rgb_u8(255, 255, 255, 0.20),
                toggle_knob: Rgba::rgb_u8(255, 255, 255, 0.98),
                sheen_top: Rgba::rgb_u8(255, 255, 255, 0.16),
                rim_top: Rgba::rgb_u8(255, 255, 255, 0.42),
                rim_mid: Rgba::rgb_u8(255, 255, 255, 0.14),
                rim_bot: Rgba::rgb_u8(255, 255, 255, 0.05),
                ok_badge: Rgba::hex_alpha(0x4ADE80, 0.95),
                warn_badge: Rgba::hex_alpha(0xFBBF24, 0.95),
                danger_badge: Rgba::hex_alpha(0xF87171, 0.95),
            },
            (_, ThemeMode::Light) => Self {
                bg_top: Rgba::hex_alpha(0xF6F9FF, 0.46),
                bg_bot: Rgba::hex_alpha(0xE8EFFA, 0.56),
                sidebar_top: Rgba::hex_alpha(0xEEF3FB, 0.44),
                sidebar_bot: Rgba::hex_alpha(0xDFE8F6, 0.52),
                card_top: Rgba::hex_alpha(0xFFFFFF, 0.68),
                card_bot: Rgba::hex_alpha(0xF4F7FC, 0.48),
                hover: Rgba::hex_alpha(0x141C2B, 0.07),
                active_bg: Rgba::from_rgb(acc_p, 0.16),
                hairline: Rgba::hex_alpha(0x141C2B, 0.12),
                text: Rgba::hex_alpha(0x141C2B, 0.96),
                muted: Rgba::hex_alpha(0x475569, 0.88),
                accent,
                accent_deep,
                accent_text,
                toggle_off: Rgba::hex_alpha(0x94A3B8, 0.65),
                toggle_knob: Rgba::hex_alpha(0xFFFFFF, 0.99),
                sheen_top: Rgba::hex_alpha(0xFFFFFF, 0.58),
                rim_top: Rgba::hex_alpha(0xFFFFFF, 0.90),
                rim_mid: Rgba::hex_alpha(0xFFFFFF, 0.45),
                rim_bot: Rgba::hex_alpha(0x141C2B, 0.14),
                ok_badge: Rgba::hex_alpha(0x16A34A, 0.95),
                warn_badge: Rgba::hex_alpha(0xD97706, 0.95),
                danger_badge: Rgba::hex_alpha(0xDC2626, 0.95),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use win_lite_core::theme::DEFAULT_ACCENT_RGB;

    #[test]
    fn all_presets_produce_distinct_text_vs_bg_luminance() {
        for &preset in ThemePreset::ALL {
            for mode in [ThemeMode::Dark, ThemeMode::Light] {
                let p = SettingsPalette::from_preset(preset, mode, DEFAULT_ACCENT_RGB);
                let bg_lum = 0.2126 * p.bg_top.r + 0.7152 * p.bg_top.g + 0.0722 * p.bg_top.b;
                let tx_lum = 0.2126 * p.text.r + 0.7152 * p.text.g + 0.0722 * p.text.b;
                assert!(
                    (tx_lum - bg_lum).abs() > 0.4,
                    "low contrast for {preset:?} in {mode:?}: bg={bg_lum} tx={tx_lum}"
                );
            }
        }
    }
}
