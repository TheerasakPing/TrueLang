//! Color and semantic tokens for `RightLang` dark matte telemetry and light themes.

use crate::models::ThemeMode;

/// Semantic color tokens derived from one neutral ramp and telemetry accents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemeTokens {
    pub bg_canvas: u32,
    pub bg_surface: u32,
    pub bg_elevated: u32,
    pub border_hairline: u32,
    pub text_primary: u32,
    pub text_secondary: u32,
    pub text_muted: u32,
    pub accent: u32,
    pub status_ok: u32,
    pub status_warn: u32,
}

impl ThemeTokens {
    /// Returns the dark matte telemetry (`#111318` / `#181B21`) or warm-alabaster light token set.
    #[must_use]
    pub const fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self {
                bg_canvas: 0x0011_1318,
                bg_surface: 0x0018_1b21,
                bg_elevated: 0x001f_242d,
                border_hairline: 0x0026_2b35,
                text_primary: 0x00f1_f5f9,
                text_secondary: 0x0094_a3b8,
                text_muted: 0x0064_748b,
                accent: 0x003b_82f6,
                status_ok: 0x0022_c55e,
                status_warn: 0x00f5_9e0b,
            },
            ThemeMode::Light => Self {
                bg_canvas: 0x00f5_f6f8,
                bg_surface: 0x00ff_ffff,
                bg_elevated: 0x00ee_f0f4,
                border_hairline: 0x00dc_e1ea,
                text_primary: 0x000f_172a,
                text_secondary: 0x0047_5569,
                text_muted: 0x0064_748b,
                accent: 0x0025_63eb,
                status_ok: 0x0016_a34a,
                status_warn: 0x00d9_7706,
            },
        }
    }

    /// Returns `true` when this token set represents the dark theme.
    #[must_use]
    pub const fn is_dark(self) -> bool {
        self.bg_canvas == 0x0011_1318
    }

    /// Subtle hover fill stepped from the elevated surface.
    #[must_use]
    pub const fn bg_hover(self) -> u32 {
        if self.is_dark() {
            0x0025_2b36
        } else {
            0x00e4_e7ee
        }
    }

    /// Subtle table row hover fill.
    #[must_use]
    pub const fn bg_row_hover(self) -> u32 {
        if self.is_dark() {
            0x001c_2028
        } else {
            0x00f3_f5f8
        }
    }

    /// Keycap background surface.
    #[must_use]
    pub const fn keycap_bg(self) -> u32 {
        if self.is_dark() {
            0x001f_242d
        } else {
            0x00ee_f0f4
        }
    }

    /// Tactile bottom-edge border color for keycaps.
    #[must_use]
    pub const fn keycap_edge(self) -> u32 {
        if self.is_dark() {
            0x0032_3946
        } else {
            0x00c5_ccd8
        }
    }

    /// Active segmented pill tab fill (`#152238` in dark mode).
    #[must_use]
    pub const fn pill_active_bg(self) -> u32 {
        if self.is_dark() {
            0x0015_2238
        } else {
            0x00ef_f6ff
        }
    }

    /// Active segmented pill tab border (`#2563EB`).
    #[must_use]
    pub const fn pill_active_border(self) -> u32 {
        0x0025_63eb
    }

    /// Subtle cobalt tint for active navigation and selected states.
    #[must_use]
    pub const fn accent_subtle(self) -> u32 {
        if self.is_dark() {
            0x0015_2238
        } else {
            0x00ef_f6ff
        }
    }

    /// High-contrast text color placed on top of `accent`.
    #[must_use]
    pub const fn on_accent(self) -> u32 {
        0x00ff_ffff
    }

    /// Warm amber-tinted live status pill fill (`#291B14` in dark mode).
    #[must_use]
    pub const fn live_pill_bg(self) -> u32 {
        if self.is_dark() {
            0x0029_1b14
        } else {
            0x00ff_f7ed
        }
    }

    /// Warm amber-tinted live status pill border (`#7C2D12` in dark mode).
    #[must_use]
    pub const fn live_pill_border(self) -> u32 {
        if self.is_dark() {
            0x007c_2d12
        } else {
            0x00fd_ba74
        }
    }

    /// Warm amber-tinted live status pill text (`#FB923C` in dark mode).
    #[must_use]
    pub const fn live_pill_text(self) -> u32 {
        if self.is_dark() {
            0x00fb_923c
        } else {
            0x00c2_410c
        }
    }

    /// Telemetry series color: amber.
    #[must_use]
    pub const fn series_amber(self) -> u32 {
        if self.is_dark() {
            0x00f5_9e0b
        } else {
            0x00d9_7706
        }
    }

    /// Telemetry series color: emerald.
    #[must_use]
    pub const fn series_emerald(self) -> u32 {
        if self.is_dark() {
            0x0022_c55e
        } else {
            0x0016_a34a
        }
    }

    /// Telemetry series color: cobalt.
    #[must_use]
    pub const fn series_cobalt(self) -> u32 {
        if self.is_dark() {
            0x003b_82f6
        } else {
            0x0025_63eb
        }
    }

    /// Telemetry series color: violet.
    #[must_use]
    pub const fn series_violet(self) -> u32 {
        if self.is_dark() {
            0x00a8_55f7
        } else {
            0x0093_33ea
        }
    }

    /// Telemetry series color: cyan.
    #[must_use]
    pub const fn series_cyan(self) -> u32 {
        if self.is_dark() {
            0x0006_b6d4
        } else {
            0x0008_91b2
        }
    }

    /// Telemetry series color: rose.
    #[must_use]
    pub const fn series_rose(self) -> u32 {
        if self.is_dark() {
            0x00f4_3f5e
        } else {
            0x00e1_1d48
        }
    }

    /// Destructive / error semantic color within the palette.
    #[must_use]
    pub const fn status_err(self) -> u32 {
        if self.is_dark() {
            0x00ef_4444
        } else {
            0x00dc_2626
        }
    }

    /// Subtle tinted surface for `ok` status badges.
    #[must_use]
    pub const fn status_ok_bg(self) -> u32 {
        if self.is_dark() {
            0x0012_291f
        } else {
            0x00ec_fdf5
        }
    }

    /// Subtle tinted surface for `warn` status badges.
    #[must_use]
    pub const fn status_warn_bg(self) -> u32 {
        if self.is_dark() {
            0x002b_2112
        } else {
            0x00ff_fbeb
        }
    }

    /// Subtle tinted surface for `err` status badges.
    #[must_use]
    pub const fn status_err_bg(self) -> u32 {
        if self.is_dark() {
            0x002b_1618
        } else {
            0x00fe_f2f2
        }
    }

    /// Subtle tinted surface for `violet` status badges.
    #[must_use]
    pub const fn status_violet_bg(self) -> u32 {
        if self.is_dark() {
            0x0023_1833
        } else {
            0x00f5_f3ff
        }
    }

    /// Subtle tinted surface for `cyan` status badges.
    #[must_use]
    pub const fn status_cyan_bg(self) -> u32 {
        if self.is_dark() {
            0x0012_2730
        } else {
            0x00ec_feff
        }
    }
}
