//! Shared domain models for `TrueLang` configuration, rules, telemetry, and licensing.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Supported keyboard layouts for conversion and OS layout switching.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayoutId {
    /// Standard US English QWERTY.
    EnUs,
    /// Thai Kedmanee (standard Thai layout).
    ThKedmanee,
    /// Thai Pattachote (ergonomic Thai layout).
    ThPattachote,
    /// Thai Manoonchai (modern data-driven Thai layout).
    ThManoonchai,
}

impl LayoutId {
    /// Short human-readable code for HUD, tray, and tabular views.
    #[must_use]
    pub const fn short_code(self) -> &'static str {
        match self {
            Self::EnUs => "EN",
            Self::ThKedmanee => "TH-K",
            Self::ThPattachote => "TH-P",
            Self::ThManoonchai => "TH-M",
        }
    }

    /// Display label for settings and dropdowns.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::EnUs => "English (QWERTY)",
            Self::ThKedmanee => "Thai (Kedmanee)",
            Self::ThPattachote => "Thai (Pattachote)",
            Self::ThManoonchai => "Thai Manoonchai",
        }
    }

    /// Windows KLID hex string used with `LoadKeyboardLayoutW` / `ActivateKeyboardLayout`.
    #[must_use]
    pub const fn windows_klid(self) -> &'static str {
        match self {
            Self::EnUs => "00000409",
            Self::ThKedmanee | Self::ThManoonchai => "0000041E",
            Self::ThPattachote => "0001041E",
        }
    }
}

/// Floating HUD placement preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HudPosition {
    #[default]
    BottomRight,
    NearCaret,
}

/// UI color theme preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

/// UI display language preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiLanguage {
    #[default]
    En,
    Th,
}

/// Global hotkey binding definition (modifiers + virtual-key code).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeyBinding {
    pub modifiers: u32,
    pub vk_code: u32,
    pub display: String,
}

impl HotkeyBinding {
    /// Returns a disabled hotkey binding (`vk_code == 0`).
    #[must_use]
    pub fn disabled() -> Self {
        Self {
            modifiers: 0,
            vk_code: 0,
            display: String::from("Disabled"),
        }
    }

    /// Returns `true` when this hotkey binding is enabled (`vk_code != 0`).
    #[must_use]
    pub const fn is_enabled(&self) -> bool {
        self.vk_code != 0
    }
}

/// Per-application behavior rule (Pro).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppAction {
    /// Never intercept or auto-switch inside this process.
    Exclude,
    /// Force a specific OS keyboard layout when this app gains focus.
    ForceLayout(LayoutId),
    /// Explicitly enable or disable real-time auto-switch for this app.
    AutoSwitch(bool),
}

/// Per-application language profile or exclusion rule (Pro).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppRule {
    pub process_name: String,
    pub action: AppAction,
    pub enabled: bool,
}

/// Dictionary entry category (Pro).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DictionaryKind {
    /// Word is never auto-switched (e.g. brand names, slang, code tokens).
    Ignore,
    /// Short trigger expanded into a full phrase.
    Snippet,
    /// Explicit word-level replacement override.
    CustomMapping,
}

/// Custom dictionary, ignored word, or snippet entry (Pro).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DictionaryEntry {
    pub trigger: String,
    pub replacement: Option<String>,
    pub kind: DictionaryKind,
    pub enabled: bool,
}

const fn default_true() -> bool {
    true
}

/// Aggressiveness level for real-time mid-word layout auto-switching.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SwitchSensitivity {
    Conservative,
    #[default]
    Balanced,
    Aggressive,
}

/// Dedicated key-tap trigger for switching the active keyboard layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayoutSwitchTrigger {
    #[default]
    None,
    CapsLockTap,
    RightShiftTap,
    DoubleCtrlTap,
}

/// Smart typing correction rules (Pro).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct SmartRulesConfig {
    /// Switch layouts immediately while typing mid-word when high-confidence wrong-layout input is detected.
    #[serde(default = "default_true")]
    pub instant_mid_word_switch: bool,
    /// Convert the last typed word when pressing `Space + Backspace` together.
    #[serde(default = "default_true")]
    pub space_backspace_convert: bool,
    /// Convert the last typed word when pressing `Shift + Backspace`.
    #[serde(default = "default_true")]
    pub shift_backspace_convert: bool,
    /// Fix unintended `CapsLock` inversion on English text (e.g. `hELLO` -> `Hello`).
    pub fix_capslock_inversion: bool,
    /// Toggle active OS layout by tapping Shift twice within `double_shift_window_ms`.
    pub double_shift_toggle: bool,
    /// Maximum interval between two Shift taps for double-shift toggle.
    pub double_shift_window_ms: u64,
    /// Auto-capitalize first letter after sentence-ending punctuation in English.
    pub auto_capitalize: bool,
    /// Skip auto-converting developer / IDE code tokens (`camelCase`, `snake_case`, CLI flags, hex, etc.).
    #[serde(default = "default_true")]
    pub ide_smart_mode: bool,
    /// Sensitivity level for mid-word auto-switching.
    #[serde(default)]
    pub sensitivity: SwitchSensitivity,
    /// Dedicated single/double-tap key trigger for switching layouts.
    #[serde(default)]
    pub layout_switch_trigger: LayoutSwitchTrigger,
}

impl Default for SmartRulesConfig {
    fn default() -> Self {
        Self {
            instant_mid_word_switch: true,
            space_backspace_convert: true,
            shift_backspace_convert: true,
            fix_capslock_inversion: true,
            double_shift_toggle: true,
            double_shift_window_ms: 350,
            auto_capitalize: false,
            ide_smart_mode: true,
            sensitivity: SwitchSensitivity::default(),
            layout_switch_trigger: LayoutSwitchTrigger::default(),
        }
    }
}

fn default_hotkey_last_word() -> HotkeyBinding {
    HotkeyBinding {
        modifiers: 0,
        vk_code: 0x13, // VK_PAUSE
        display: String::from("Pause"),
    }
}

fn default_hotkey_selection() -> HotkeyBinding {
    HotkeyBinding {
        modifiers: 0x0004, // Shift
        vk_code: 0x13,     // VK_PAUSE
        display: String::from("Shift+Pause"),
    }
}

fn default_hotkey_toggle_pause() -> HotkeyBinding {
    HotkeyBinding {
        modifiers: 0x0002 | 0x0001, // Ctrl + Alt
        vk_code: 0x50,              // P
        display: String::from("Ctrl+Alt+P"),
    }
}

fn default_hotkey_switch_layout() -> HotkeyBinding {
    HotkeyBinding {
        modifiers: 0x0002 | 0x0004, // Ctrl + Shift
        vk_code: 0x20,              // VK_SPACE
        display: String::from("Ctrl+Shift+Space"),
    }
}

fn default_hotkey_undo_last() -> HotkeyBinding {
    HotkeyBinding {
        modifiers: 0x0002 | 0x0001, // Ctrl + Alt
        vk_code: 0x5A,              // Z
        display: String::from("Ctrl+Alt+Z"),
    }
}

fn default_hotkey_paste_fix() -> HotkeyBinding {
    HotkeyBinding {
        modifiers: 0x0002 | 0x0004, // Ctrl + Shift
        vk_code: 0x56,              // V
        display: String::from("Ctrl+Shift+V"),
    }
}

fn default_hotkey_case_cycle() -> HotkeyBinding {
    HotkeyBinding {
        modifiers: 0x0002 | 0x0004, // Ctrl + Shift
        vk_code: 0x55,              // U
        display: String::from("Ctrl+Shift+U"),
    }
}

fn default_hotkey_command_palette() -> HotkeyBinding {
    HotkeyBinding {
        modifiers: 0x0002, // Ctrl
        vk_code: 0x4B,     // K
        display: String::from("Ctrl+K"),
    }
}

/// Returns the default [`HotkeyBinding`] for a named hotkey slot, if recognized.
#[must_use]
pub fn default_hotkey_for(slot: &str) -> Option<HotkeyBinding> {
    match slot {
        "last_word" | "hotkey_last_word" => Some(default_hotkey_last_word()),
        "selection" | "hotkey_selection" => Some(default_hotkey_selection()),
        "toggle_pause" | "hotkey_toggle_pause" => Some(default_hotkey_toggle_pause()),
        "switch_layout" | "hotkey_switch_layout" => Some(default_hotkey_switch_layout()),
        "undo_last" | "hotkey_undo_last" => Some(default_hotkey_undo_last()),
        "paste_fix" | "hotkey_paste_fix" => Some(default_hotkey_paste_fix()),
        "case_cycle" | "hotkey_case_cycle" => Some(default_hotkey_case_cycle()),
        "command_palette" | "hotkey_command_palette" => Some(default_hotkey_command_palette()),
        _ => None,
    }
}

/// Detects duplicate enabled `(modifiers, vk_code)` bindings across all 8 hotkeys in [`Config`].
#[must_use]
pub fn hotkey_conflicts(config: &Config) -> Vec<(&'static str, &'static str)> {
    let slots = [
        ("last_word", &config.hotkey_last_word),
        ("selection", &config.hotkey_selection),
        ("toggle_pause", &config.hotkey_toggle_pause),
        ("switch_layout", &config.hotkey_switch_layout),
        ("undo_last", &config.hotkey_undo_last),
        ("paste_fix", &config.hotkey_paste_fix),
        ("case_cycle", &config.hotkey_case_cycle),
        ("command_palette", &config.hotkey_command_palette),
    ];

    let mut conflicts = Vec::new();
    for i in 0..slots.len() {
        let (slot_a, bind_a) = slots[i];
        if !bind_a.is_enabled() {
            continue;
        }
        for (slot_b, bind_b) in slots.iter().skip(i + 1) {
            if bind_b.is_enabled()
                && bind_a.modifiers == bind_b.modifiers
                && bind_a.vk_code == bind_b.vk_code
            {
                conflicts.push((slot_a, *slot_b));
            }
        }
    }
    conflicts
}

/// Full persisted application configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct Config {
    pub theme: ThemeMode,
    /// UI display language (`En` or `Th`).
    #[serde(default)]
    pub ui_language: UiLanguage,
    /// Preferred Thai layout paired with English QWERTY.
    pub active_thai_layout: LayoutId,
    /// Hotkey to convert the last typed word.
    pub hotkey_last_word: HotkeyBinding,
    /// Hotkey to convert the currently selected text.
    pub hotkey_selection: HotkeyBinding,
    /// Hotkey to pause or resume background keyboard monitoring.
    #[serde(default = "default_hotkey_toggle_pause")]
    pub hotkey_toggle_pause: HotkeyBinding,
    /// Hotkey to cycle between English and paired Thai layout.
    #[serde(default = "default_hotkey_switch_layout")]
    pub hotkey_switch_layout: HotkeyBinding,
    /// Hotkey to undo the most recent automatic layout switch.
    #[serde(default = "default_hotkey_undo_last")]
    pub hotkey_undo_last: HotkeyBinding,
    /// Hotkey to convert clipboard text and paste it immediately.
    #[serde(default = "default_hotkey_paste_fix")]
    pub hotkey_paste_fix: HotkeyBinding,
    /// Hotkey to cycle the case of selected or last-typed ASCII text.
    #[serde(default = "default_hotkey_case_cycle")]
    pub hotkey_case_cycle: HotkeyBinding,
    /// Hotkey to open the quick command palette.
    #[serde(default = "default_hotkey_command_palette")]
    pub hotkey_command_palette: HotkeyBinding,
    /// Show the compact floating HUD badge on layout switch or correction.
    pub show_floating_hud: bool,
    /// Floating HUD placement preference.
    #[serde(default)]
    pub hud_position: HudPosition,
    /// Play a short audio click on conversions, layout switches, and undo.
    #[serde(default)]
    pub sound_feedback: bool,
    /// Real-time word-boundary auto-switch.
    pub auto_switch_enabled: bool,
    /// Smart typing rules.
    pub smart_rules: SmartRulesConfig,
    /// Per-app profiles and exclusions.
    pub app_rules: Vec<AppRule>,
    /// Custom dictionary, ignored words, and snippets.
    pub dictionary: Vec<DictionaryEntry>,
    /// Register `TrueLang` in Windows startup Run key.
    pub launch_on_startup: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: ThemeMode::Dark,
            ui_language: UiLanguage::default(),
            active_thai_layout: LayoutId::ThKedmanee,
            hotkey_last_word: default_hotkey_last_word(),
            hotkey_selection: default_hotkey_selection(),
            hotkey_toggle_pause: default_hotkey_toggle_pause(),
            hotkey_switch_layout: default_hotkey_switch_layout(),
            hotkey_undo_last: default_hotkey_undo_last(),
            hotkey_paste_fix: default_hotkey_paste_fix(),
            hotkey_case_cycle: default_hotkey_case_cycle(),
            hotkey_command_palette: default_hotkey_command_palette(),
            show_floating_hud: true,
            hud_position: HudPosition::default(),
            sound_feedback: false,
            auto_switch_enabled: true,
            smart_rules: SmartRulesConfig::default(),
            app_rules: Vec::new(),
            dictionary: Vec::new(),
            launch_on_startup: false,
        }
    }
}

/// How a layout conversion was triggered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CorrectionSource {
    HotkeyLastWord,
    HotkeySelection,
    AutoSwitch,
    Scratchpad,
    CapsLockFix,
}

/// Single recorded conversion event for analytics and Undo (Pro).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CorrectionEvent {
    pub id: u64,
    pub timestamp: DateTime<Utc>,
    pub source: CorrectionSource,
    pub from_layout: LayoutId,
    pub to_layout: LayoutId,
    pub original: String,
    pub converted: String,
    pub app_process: Option<String>,
    pub undone: bool,
}

/// Aggregated typing analytics and recent correction history (Pro).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Stats {
    pub total_conversions: u64,
    pub chars_converted: u64,
    pub auto_switches: u64,
    pub undos: u64,
    pub per_target_layout: BTreeMap<LayoutId, u64>,
    pub recent_history: Vec<CorrectionEvent>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_uses_classic_truelang_hotkeys() {
        let cfg = Config::default();
        assert!(cfg.auto_switch_enabled);
        assert_eq!(cfg.hotkey_last_word.vk_code, 0x13);
        assert_eq!(cfg.hotkey_last_word.modifiers, 0);
        assert_eq!(cfg.hotkey_last_word.display, "Pause");

        assert_eq!(cfg.hotkey_selection.vk_code, 0x13);
        assert_eq!(cfg.hotkey_selection.modifiers, 0x0004);
        assert_eq!(cfg.hotkey_selection.display, "Shift+Pause");

        assert_eq!(cfg.hotkey_toggle_pause.vk_code, 0x50);
        assert_eq!(cfg.hotkey_toggle_pause.modifiers, 0x0002 | 0x0001);
        assert_eq!(cfg.hotkey_toggle_pause.display, "Ctrl+Alt+P");

        assert_eq!(cfg.hotkey_switch_layout.vk_code, 0x20);
        assert_eq!(cfg.hotkey_switch_layout.modifiers, 0x0002 | 0x0004);
        assert_eq!(cfg.hotkey_switch_layout.display, "Ctrl+Shift+Space");

        assert_eq!(cfg.hotkey_undo_last.vk_code, 0x5A);
        assert_eq!(cfg.hotkey_undo_last.modifiers, 0x0002 | 0x0001);
        assert_eq!(cfg.hotkey_undo_last.display, "Ctrl+Alt+Z");
        assert_eq!(cfg.hotkey_paste_fix.vk_code, 0x56);
        assert_eq!(cfg.hotkey_paste_fix.modifiers, 0x0002 | 0x0004);
        assert_eq!(cfg.hotkey_paste_fix.display, "Ctrl+Shift+V");
        assert_eq!(cfg.hud_position, HudPosition::BottomRight);
        assert!(cfg.smart_rules.ide_smart_mode);
        assert!(!cfg.sound_feedback);
    }

    #[test]
    fn legacy_config_without_new_hotkeys_deserializes_with_defaults() {
        let legacy_json = r#"{
            "license": {"tier": "free", "license_key": null, "activated_at": null},
            "theme": "dark",
            "active_thai_layout": "th_kedmanee",
            "hotkey_last_word": {"modifiers": 5, "vk_code": 82, "display": "Alt+Shift+R"},
            "hotkey_selection": {"modifiers": 6, "vk_code": 82, "display": "Ctrl+Shift+R"},
            "show_floating_hud": true,
            "auto_switch_enabled": false,
            "smart_rules": {
                "fix_capslock_inversion": true,
                "double_shift_toggle": true,
                "double_shift_window_ms": 350,
                "auto_capitalize": false
            },
            "app_rules": [],
            "dictionary": [],
            "launch_on_startup": false
        }"#;
        let cfg: Config = serde_json::from_str(legacy_json).expect("legacy config should parse");
        assert_eq!(cfg.hotkey_last_word.display, "Alt+Shift+R");
        assert_eq!(cfg.hotkey_selection.display, "Ctrl+Shift+R");
        assert_eq!(cfg.hotkey_toggle_pause.display, "Ctrl+Alt+P");
        assert_eq!(cfg.hotkey_toggle_pause.vk_code, 0x50);
        assert_eq!(cfg.hotkey_switch_layout.display, "Ctrl+Shift+Space");
        assert_eq!(cfg.hotkey_switch_layout.vk_code, 0x20);
        assert_eq!(cfg.hotkey_undo_last.display, "Ctrl+Alt+Z");
        assert_eq!(cfg.hotkey_undo_last.vk_code, 0x5A);
        assert_eq!(cfg.hotkey_paste_fix.display, "Ctrl+Shift+V");
        assert_eq!(cfg.hotkey_paste_fix.vk_code, 0x56);
        assert_eq!(cfg.hotkey_paste_fix.modifiers, 0x0002 | 0x0004);
        assert_eq!(cfg.hud_position, HudPosition::BottomRight);
        assert!(!cfg.sound_feedback);
        assert_eq!(cfg.ui_language, UiLanguage::En);
        assert!(cfg.smart_rules.instant_mid_word_switch);
        assert!(cfg.smart_rules.shift_backspace_convert);
        assert!(cfg.smart_rules.ide_smart_mode);
    }

    #[test]
    fn manoonchai_and_hud_position_serialize_and_roundtrip() {
        assert_eq!(LayoutId::ThManoonchai.short_code(), "TH-M");
        assert_eq!(LayoutId::ThManoonchai.label(), "Thai Manoonchai");
        assert_eq!(HudPosition::default(), HudPosition::BottomRight);

        let cfg = Config {
            active_thai_layout: LayoutId::ThManoonchai,
            hud_position: HudPosition::NearCaret,
            smart_rules: SmartRulesConfig {
                ide_smart_mode: false,
                ..SmartRulesConfig::default()
            },
            ..Config::default()
        };
        let json = serde_json::to_string(&cfg).expect("config should serialize");
        assert!(json.contains("\"active_thai_layout\":\"th_manoonchai\""));
        assert!(json.contains("\"hud_position\":\"near_caret\""));
        assert!(json.contains("\"ide_smart_mode\":false"));

        let decoded: Config = serde_json::from_str(&json).expect("config should deserialize");
        assert_eq!(decoded.active_thai_layout, LayoutId::ThManoonchai);
        assert_eq!(decoded.hud_position, HudPosition::NearCaret);
        assert!(!decoded.smart_rules.ide_smart_mode);
    }

    #[test]
    fn ui_language_defaults_to_en_and_roundtrips() {
        assert_eq!(UiLanguage::default(), UiLanguage::En);
        assert_eq!(Config::default().ui_language, UiLanguage::En);

        let th_cfg = Config {
            ui_language: UiLanguage::Th,
            ..Config::default()
        };
        let json = serde_json::to_string(&th_cfg).expect("config should serialize");
        assert!(json.contains("\"ui_language\":\"th\""));
        let decoded: Config = serde_json::from_str(&json).expect("config should deserialize");
        assert_eq!(decoded.ui_language, UiLanguage::Th);
    }

    #[test]
    fn switch_sensitivity_and_layout_trigger_defaults_and_roundtrip() {
        assert_eq!(SwitchSensitivity::default(), SwitchSensitivity::Balanced);
        assert_eq!(LayoutSwitchTrigger::default(), LayoutSwitchTrigger::None);

        let rules = SmartRulesConfig {
            sensitivity: SwitchSensitivity::Aggressive,
            layout_switch_trigger: LayoutSwitchTrigger::CapsLockTap,
            ..SmartRulesConfig::default()
        };
        let json = serde_json::to_string(&rules).expect("rules should serialize");
        assert!(json.contains("\"sensitivity\":\"aggressive\""));
        assert!(json.contains("\"layout_switch_trigger\":\"caps_lock_tap\""));

        let decoded: SmartRulesConfig =
            serde_json::from_str(&json).expect("rules should deserialize");
        assert_eq!(decoded.sensitivity, SwitchSensitivity::Aggressive);
        assert_eq!(
            decoded.layout_switch_trigger,
            LayoutSwitchTrigger::CapsLockTap
        );
    }

    #[test]
    fn hotkey_disabled_conflicts_and_default_lookup() {
        let mut cfg = Config::default();
        assert_eq!(hotkey_conflicts(&cfg), [] as [(&str, &str); 0]);
        assert_eq!(cfg.hotkey_case_cycle.vk_code, 0x55);
        assert_eq!(cfg.hotkey_case_cycle.modifiers, 0x0002 | 0x0004);
        assert_eq!(cfg.hotkey_case_cycle.display, "Ctrl+Shift+U");
        assert_eq!(cfg.hotkey_command_palette.vk_code, 0x4B);
        assert_eq!(cfg.hotkey_command_palette.modifiers, 0x0002);
        assert_eq!(cfg.hotkey_command_palette.display, "Ctrl+K");

        let disabled = HotkeyBinding::disabled();
        assert!(!disabled.is_enabled());
        assert_eq!(disabled.vk_code, 0);
        assert_eq!(disabled.modifiers, 0);
        assert_eq!(disabled.display, "Disabled");

        // Disabled bindings never conflict with each other
        cfg.hotkey_case_cycle = HotkeyBinding::disabled();
        cfg.hotkey_command_palette = HotkeyBinding::disabled();
        assert_eq!(hotkey_conflicts(&cfg), [] as [(&str, &str); 0]);

        // Duplicate enabled bindings are reported
        cfg.hotkey_case_cycle = cfg.hotkey_paste_fix.clone();
        assert_eq!(hotkey_conflicts(&cfg), vec![("paste_fix", "case_cycle")]);

        assert_eq!(
            default_hotkey_for("case_cycle"),
            Some(default_hotkey_case_cycle())
        );
        assert_eq!(
            default_hotkey_for("hotkey_command_palette"),
            Some(default_hotkey_command_palette())
        );
        assert_eq!(default_hotkey_for("unknown_slot"), None);
    }
}
