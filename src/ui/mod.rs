//! GPUI desktop interface: theme tokens, navigation, and root application view.

pub mod components;
pub mod i18n;
pub mod pages;
pub mod runtime;
pub mod theme;
pub mod updater;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Utc;
use gpui::{
    AnyElement, App, AppContext, Application, Bounds, ClipboardItem, Context, FocusHandle,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement, Render,
    StatefulInteractiveElement, Styled, Timer, TitlebarOptions, Window, WindowBounds,
    WindowControlArea, WindowDecorations, WindowOptions, div, px, rgb, size,
};

use crate::engine::{LayoutEngine, SwitchDecision, TrueLangEngine};
use crate::models::{
    AppAction, AppRule, Config, CorrectionEvent, CorrectionSource, DictionaryEntry, DictionaryKind,
    HotkeyBinding, LayoutId, Stats, UiLanguage,
};
use crate::platform::{PlatformAdapter, Win32Platform};
use crate::storage::{JsonStorage, StorageBackend, StoragePaths};

use i18n::t as tr;
use runtime::{RuntimeHandle, SharedRuntimeState};
pub use theme::ThemeTokens;

/// Top segmented pill tab destinations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NavTab {
    #[default]
    Overview,
    Analytics,
    History,
    Workbench,
    Settings,
}

impl NavTab {
    /// Ordered navigation items shown in the top segmented pill bar.
    pub const ALL: [Self; 5] = [
        Self::Overview,
        Self::Analytics,
        Self::History,
        Self::Workbench,
        Self::Settings,
    ];

    /// Human-readable label for the pill tab.
    #[must_use]
    pub const fn label(self, lang: UiLanguage) -> &'static str {
        match self {
            Self::Overview => tr(lang, "Overview", "ภาพรวม"),
            Self::Analytics => tr(lang, "Analytics", "สถิติ"),
            Self::History => tr(lang, "History", "ประวัติ"),
            Self::Workbench => tr(lang, "Workbench", "เครื่องมือ"),
            Self::Settings => tr(lang, "Settings", "ตั้งค่า"),
        }
    }
}

/// Inner sub-pills inside [`NavTab::Workbench`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WorkbenchSubTab {
    #[default]
    Scratchpad,
    Rules,
    Dictionary,
}

/// Time range filter for [`NavTab::Analytics`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AnalyticsRange {
    Today,
    #[default]
    Days7,
    Days30,
    All,
}

/// Event filter for [`NavTab::History`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HistoryFilter {
    #[default]
    All,
    Auto,
    Hotkey,
    CapsLock,
    Undone,
}

/// Currently focused text input field in the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActiveInput {
    #[default]
    None,
    Scratchpad,
    RuleProcessName,
    DictSearch,
    DictTrigger,
    DictReplacement,
    BackupPath,
    PaletteSearch,
}

/// Quick-apply hotkey preset profiles in Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyPreset {
    Classic,
    Laptop,
}

/// Which hotkey slot is currently capturing a new key combination.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyTarget {
    LastWord,
    Selection,
    TogglePause,
    SwitchLayout,
    UndoLast,
    PasteFix,
    CaseCycle,
    CommandPalette,
}

/// Draft action selector for adding a new [`AppRule`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RuleActionDraft {
    #[default]
    AutoSwitch,
    ForceEn,
    ForceThai(LayoutId),
    Exclude,
}

/// Filter selector for the Dictionary list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DictFilter {
    #[default]
    All,
    Ignore,
    Snippet,
    Builtin,
}

struct SimpleTooltip(&'static str);

impl Render for SimpleTooltip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(8.0))
            .py(px(4.0))
            .rounded(px(4.0))
            .bg(rgb(0x18_181B))
            .border_1()
            .border_color(rgb(0x3F_3F46))
            .text_xs()
            .text_color(rgb(0xF4_F4F5))
            .child(self.0)
    }
}

/// Root GPUI view for `TrueLang`.
pub struct TrueLangView {
    pub config: Config,
    pub stats: Stats,
    pub active_tab: NavTab,
    pub workbench_tab: WorkbenchSubTab,
    pub analytics_range: AnalyticsRange,
    pub history_filter: HistoryFilter,
    pub active_layout: LayoutId,
    pub scratchpad_input: String,
    pub scratchpad_output: String,
    pub scratchpad_detected: Option<LayoutId>,
    pub engine_paused: bool,
    pub active_input: ActiveInput,
    pub capturing_hotkey: Option<HotkeyTarget>,
    pub rule_process_input: String,
    pub rule_action_draft: RuleActionDraft,
    pub dict_search: String,
    pub dict_trigger_input: String,
    pub dict_replacement_input: String,
    pub dict_kind_draft: DictionaryKind,
    pub dict_filter: DictFilter,
    pub backup_path_input: String,
    pub confirm_reset_defaults: bool,
    pub palette_open: bool,
    pub palette_query: String,
    pub status_notice: Option<String>,
    pub foreground_process: Option<String>,
    pub update_status: Arc<Mutex<updater::UpdateStatus>>,
    last_observed_update_status: updater::UpdateStatus,
    engine: TrueLangEngine,
    platform: Win32Platform,
    storage: JsonStorage,
    focus_handle: Option<FocusHandle>,
    runtime_shared: Option<Arc<Mutex<SharedRuntimeState>>>,
    runtime_platform: Option<Arc<Win32Platform>>,
}

impl TrueLangView {
    /// Creates the root view from persisted configuration and stats.
    #[must_use]
    pub fn new(config: Config, stats: Stats) -> Self {
        let storage_paths = StoragePaths::resolve_default();
        let default_backup = storage_paths
            .config_file
            .parent()
            .map_or_else(
                || PathBuf::from("truelang-backup.json"),
                |p| p.join("truelang-backup.json"),
            )
            .to_string_lossy()
            .into_owned();

        Self {
            config,
            stats,
            active_tab: NavTab::Overview,
            workbench_tab: WorkbenchSubTab::Scratchpad,
            analytics_range: AnalyticsRange::Days7,
            history_filter: HistoryFilter::All,
            active_layout: LayoutId::EnUs,
            scratchpad_input: String::new(),
            scratchpad_output: String::new(),
            scratchpad_detected: None,
            engine_paused: false,
            active_input: ActiveInput::None,
            capturing_hotkey: None,
            rule_process_input: String::new(),
            rule_action_draft: RuleActionDraft::AutoSwitch,
            dict_search: String::new(),
            dict_trigger_input: String::new(),
            dict_replacement_input: String::new(),
            dict_kind_draft: DictionaryKind::Ignore,
            dict_filter: DictFilter::All,
            backup_path_input: default_backup,
            confirm_reset_defaults: false,
            palette_open: false,
            palette_query: String::new(),
            status_notice: None,
            foreground_process: None,
            update_status: Arc::new(Mutex::new(updater::UpdateStatus::Idle)),
            last_observed_update_status: updater::UpdateStatus::Idle,
            engine: TrueLangEngine::new(),
            platform: Win32Platform::new(),
            storage: JsonStorage::new(storage_paths),
            focus_handle: None,
            runtime_shared: None,
            runtime_platform: None,
        }
    }

    /// Attaches the background [`RuntimeHandle`] so UI and hook/tray stay synchronized.
    pub fn attach_runtime(&mut self, runtime: &RuntimeHandle) {
        self.runtime_shared = Some(Arc::clone(&runtime.shared));
        self.runtime_platform = Some(Arc::clone(&runtime.platform));
    }

    /// Pulls any background state changes (corrections, layout switches, tray commands) into the view.
    /// Returns `(quit_requested, focus_window_requested)`.
    pub fn sync_from_runtime(&mut self, cx: &mut Context<Self>) -> (bool, bool) {
        let current_update = self.current_update_status();
        if current_update != self.last_observed_update_status {
            self.last_observed_update_status = current_update;
            cx.notify();
        }

        let Some(shared) = &self.runtime_shared else {
            return (false, false);
        };
        let Ok(mut guard) = shared.try_lock() else {
            return (false, false);
        };
        let quit = guard.quit_requested;
        let focus = guard.focus_window_requested;
        if focus {
            guard.focus_window_requested = false;
        }
        let open_palette = guard.command_palette_requested;
        if open_palette {
            guard.command_palette_requested = false;
        }
        let fg_changed = guard.foreground_process != self.foreground_process;
        if guard.dirty_ui || fg_changed || open_palette {
            if guard.dirty_ui {
                self.config = guard.config.clone();
                self.stats = guard.stats.clone();
                self.active_layout = guard.active_layout;
                self.engine_paused = guard.engine_paused;
                guard.dirty_ui = false;
            }
            if fg_changed {
                self.foreground_process
                    .clone_from(&guard.foreground_process);
            }
            if open_palette {
                self.palette_open = true;
                self.palette_query.clear();
                self.active_input = ActiveInput::PaletteSearch;
                self.capturing_hotkey = None;
            }
            cx.notify();
        }
        (quit, focus)
    }

    /// Returns a snapshot of the background update check status.
    #[must_use]
    pub fn current_update_status(&self) -> updater::UpdateStatus {
        self.update_status
            .lock()
            .expect("update status mutex poisoned")
            .clone()
    }

    /// Starts a non-blocking GitHub Releases check in the background.
    pub fn check_for_updates(&mut self, cx: &mut Context<Self>) {
        updater::spawn_update_check(Arc::clone(&self.update_status));
        self.last_observed_update_status = self.current_update_status();
        cx.notify();
    }

    /// Opens the GitHub Releases page (or specific release URL if available) in the browser.
    pub fn open_release_page(&mut self, cx: &mut Context<Self>) {
        let url = match self.current_update_status() {
            updater::UpdateStatus::UpdateAvailable { url, .. } => Some(url),
            _ => None,
        };
        updater::open_releases_page(url.as_deref());
        let lang = self.config.ui_language;
        self.status_notice = Some(String::from(tr(
            lang,
            "Opened GitHub Releases page",
            "เปิดหน้า GitHub Releases แล้ว",
        )));
        cx.notify();
    }

    fn active_platform(&self) -> &Win32Platform {
        self.runtime_platform.as_deref().unwrap_or(&self.platform)
    }

    /// Hides the main window to the system tray while keeping the hook and tray active.
    pub fn hide_to_tray(&mut self, cx: &mut Context<Self>) {
        if let Err(err) = self.active_platform().hide_app_window() {
            self.status_notice = Some(format!("Hide to tray failed: {err}"));
            cx.notify();
        }
    }

    /// Requests clean application shutdown from the UI.
    pub fn request_quit(&mut self, cx: &mut Context<Self>) {
        if let Some(shared) = &self.runtime_shared {
            let mut guard = shared.lock().expect("shared runtime mutex poisoned");
            guard.quit_requested = true;
        } else {
            cx.quit();
        }
    }

    const fn tokens(&self) -> ThemeTokens {
        ThemeTokens::for_mode(self.config.theme)
    }

    /// Persists the current configuration via [`JsonStorage`] and syncs it to the runtime loop.
    pub fn persist_config(&self) {
        let _ = self.storage.save_config(&self.config);
        if let Some(shared) = &self.runtime_shared {
            let mut guard = shared.lock().expect("shared runtime mutex poisoned");
            guard.config = self.config.clone();
        }
        if let Some(platform) = &self.runtime_platform {
            platform.set_space_backspace_enabled(self.config.smart_rules.space_backspace_convert);
            platform.set_shift_backspace_enabled(self.config.smart_rules.shift_backspace_convert);
            platform.set_layout_switch_trigger(self.config.smart_rules.layout_switch_trigger);
            let _ = platform.register_hotkeys(
                &self.config.hotkey_last_word,
                &self.config.hotkey_selection,
                &self.config.hotkey_toggle_pause,
                &self.config.hotkey_switch_layout,
                &self.config.hotkey_undo_last,
            );
            platform.set_paste_fix_hotkey(&self.config.hotkey_paste_fix);
            platform.set_extra_hotkeys(
                &self.config.hotkey_case_cycle,
                &self.config.hotkey_command_palette,
            );
        }
    }

    /// Persists the current statistics via [`JsonStorage`] and syncs them to the runtime loop.
    pub fn persist_stats(&self) {
        let _ = self.storage.save_stats(&self.stats);
        if let Some(shared) = &self.runtime_shared {
            let mut guard = shared.lock().expect("shared runtime mutex poisoned");
            guard.stats = self.stats.clone();
        }
    }

    /// Focuses a specific text input field and grabs keyboard focus on the root view.
    pub fn focus_input(&mut self, input: ActiveInput, window: &mut Window, cx: &mut Context<Self>) {
        self.active_input = input;
        self.capturing_hotkey = None;
        if let Some(handle) = &self.focus_handle {
            window.focus(handle);
        }
        cx.notify();
    }

    /// Updates scratchpad input and immediately recomputes detected layout and output.
    pub fn set_scratchpad_text(&mut self, text: String, cx: &mut Context<Self>) {
        self.scratchpad_input = text;
        self.recompute_scratchpad();
        cx.notify();
    }

    /// Recomputes `scratchpad_detected` and `scratchpad_output` using [`TrueLangEngine`].
    pub fn recompute_scratchpad(&mut self) {
        let input = self.scratchpad_input.trim();
        if input.is_empty() {
            self.scratchpad_detected = None;
            self.scratchpad_output.clear();
            return;
        }

        let thai = self.config.active_thai_layout;
        if let Some(intended) = self.engine.detect_intended_layout(input, thai) {
            let from = if intended == LayoutId::EnUs {
                thai
            } else {
                LayoutId::EnUs
            };
            self.scratchpad_detected = Some(intended);
            self.scratchpad_output = self.engine.convert(&self.scratchpad_input, from, intended);
            return;
        }

        match self.engine.evaluate_word(
            input,
            self.active_layout,
            thai,
            &self.config.smart_rules,
            &self.config.dictionary,
        ) {
            SwitchDecision::Convert {
                target_layout,
                replacement,
            } => {
                self.scratchpad_detected = Some(target_layout);
                self.scratchpad_output = replacement;
            }
            SwitchDecision::ExpandSnippet { replacement } => {
                self.scratchpad_detected = Some(self.active_layout);
                self.scratchpad_output = replacement;
            }
            SwitchDecision::Keep => {
                self.scratchpad_detected = None;
                let fallback_to = if self.active_layout == LayoutId::EnUs {
                    thai
                } else {
                    LayoutId::EnUs
                };
                self.scratchpad_output =
                    self.engine
                        .convert(&self.scratchpad_input, self.active_layout, fallback_to);
            }
        }
    }

    /// Records the current scratchpad conversion into `stats` for history & analytics.
    pub fn record_scratchpad_conversion(&mut self, cx: &mut Context<Self>) {
        let lang = self.config.ui_language;
        if self.scratchpad_input.trim().is_empty() || self.scratchpad_output.is_empty() {
            self.status_notice = Some(String::from(tr(
                lang,
                "Enter text in Scratchpad before recording",
                "กรุณาพิมพ์ข้อความในกระดานทดลองก่อนบันทึก",
            )));
            cx.notify();
            return;
        }

        let to_layout = self
            .scratchpad_detected
            .unwrap_or(self.config.active_thai_layout);
        let from_layout = if to_layout == LayoutId::EnUs {
            self.config.active_thai_layout
        } else {
            LayoutId::EnUs
        };

        let chars = self.scratchpad_input.chars().count() as u64;
        self.stats.total_conversions += 1;
        self.stats.chars_converted += chars;
        *self.stats.per_target_layout.entry(to_layout).or_insert(0) += 1;

        let next_id = self
            .stats
            .recent_history
            .last()
            .map_or(1, |ev| ev.id.saturating_add(1));

        self.stats.recent_history.push(CorrectionEvent {
            id: next_id,
            timestamp: Utc::now(),
            source: CorrectionSource::Scratchpad,
            from_layout,
            to_layout,
            original: self.scratchpad_input.clone(),
            converted: self.scratchpad_output.clone(),
            app_process: Some(String::from("TrueLang.exe")),
            undone: false,
        });

        self.persist_stats();
        self.status_notice = Some(String::from(tr(
            lang,
            "Recorded conversion to history",
            "บันทึกการแปลงลงประวัติแล้ว",
        )));
        cx.notify();
    }

    /// Switches active layout and notifies the platform adapter.
    pub fn switch_active_layout(&mut self, layout: LayoutId, cx: &mut Context<Self>) {
        self.active_layout = layout;
        if layout != LayoutId::EnUs {
            self.config.active_thai_layout = layout;
            self.persist_config();
        }
        let _ = self.platform.switch_layout(layout);
        if let Some(shared) = &self.runtime_shared {
            shared
                .lock()
                .expect("shared runtime mutex poisoned")
                .active_layout = layout;
        }
        self.active_platform()
            .update_tray_indicator(self.active_layout, self.engine_paused);
        self.status_notice = Some(format!(
            "{} {}",
            tr(
                self.config.ui_language,
                "Switched active layout to",
                "สลับแป้นพิมพ์เป็น"
            ),
            layout.short_code()
        ));
        cx.notify();
    }

    /// Toggles engine paused state.
    pub fn toggle_engine_paused(&mut self, cx: &mut Context<Self>) {
        let lang = self.config.ui_language;
        self.engine_paused = !self.engine_paused;
        if let Some(shared) = &self.runtime_shared {
            shared
                .lock()
                .expect("shared runtime mutex poisoned")
                .engine_paused = self.engine_paused;
        }
        self.active_platform()
            .update_tray_indicator(self.active_layout, self.engine_paused);
        self.status_notice = Some(if self.engine_paused {
            String::from(tr(lang, "Engine paused", "หยุดการทำงานชั่วคราว"))
        } else {
            String::from(tr(lang, "Engine active", "ระบบกลับมาทำงานแล้ว"))
        });
        cx.notify();
    }

    /// Adds a word to the Ignore dictionary if not already present.
    pub fn add_ignored_word(&mut self, word: &str, cx: &mut Context<Self>) {
        let trimmed = word.trim();
        if trimmed.is_empty() {
            return;
        }
        if !self
            .config
            .dictionary
            .iter()
            .any(|e| e.kind == DictionaryKind::Ignore && e.trigger == trimmed)
        {
            self.config.dictionary.push(DictionaryEntry {
                trigger: trimmed.to_owned(),
                replacement: None,
                kind: DictionaryKind::Ignore,
                enabled: true,
            });
            self.persist_config();
            self.status_notice = Some(format!("Added \"{trimmed}\" to ignore dictionary"));
        }
        cx.notify();
    }

    /// Marks an audit event as undone and adds its original word to the Ignore dictionary.
    pub fn undo_correction(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(ev) = JsonStorage::mark_undone(&mut self.stats, id) {
            self.persist_stats();
            let trimmed = ev.original.trim();
            if !trimmed.is_empty()
                && !self
                    .config
                    .dictionary
                    .iter()
                    .any(|e| e.kind == DictionaryKind::Ignore && e.trigger == trimmed)
            {
                self.config.dictionary.push(DictionaryEntry {
                    trigger: trimmed.to_owned(),
                    replacement: None,
                    kind: DictionaryKind::Ignore,
                    enabled: true,
                });
                self.persist_config();
                self.status_notice = Some(format!(
                    "Undone \"{trimmed}\" and added to ignore dictionary"
                ));
            } else {
                self.status_notice = Some(format!("Marked \"{trimmed}\" as undone"));
            }
            cx.notify();
        }
    }

    /// Two-step reset of configuration to factory defaults.
    pub fn reset_defaults(&mut self, cx: &mut Context<Self>) {
        let lang = self.config.ui_language;
        if !self.confirm_reset_defaults {
            self.confirm_reset_defaults = true;
            self.status_notice = Some(String::from(tr(
                lang,
                "Click 'Confirm' to restore default settings",
                "กด 'ยืนยัน' เพื่อคืนค่าเริ่มต้นทั้งหมด",
            )));
            cx.notify();
            return;
        }
        self.config = Config::default();
        self.confirm_reset_defaults = false;
        self.recompute_scratchpad();
        self.persist_config();
        self.status_notice = Some(String::from(tr(
            self.config.ui_language,
            "Settings restored to defaults",
            "คืนค่าเริ่มต้นเรียบร้อยแล้ว",
        )));
        cx.notify();
    }

    /// Cancels the pending reset-defaults confirmation.
    pub fn cancel_reset_defaults(&mut self, cx: &mut Context<Self>) {
        self.confirm_reset_defaults = false;
        self.status_notice = None;
        cx.notify();
    }

    /// Captures the current foreground window process name via [`PlatformAdapter`].
    pub fn capture_foreground_app(&mut self, cx: &mut Context<Self>) {
        if let Some(fg) = self.platform.foreground_window() {
            self.rule_process_input = fg.process_name;
            self.status_notice = Some(format!("Captured foreground app: {}", fg.title));
        } else {
            self.status_notice = Some(String::from(
                "No external foreground app available; enter process name manually",
            ));
        }
        cx.notify();
    }

    /// Appends a new per-app rule from the Rules form.
    pub fn add_app_rule(&mut self, cx: &mut Context<Self>) {
        let process_name = self.rule_process_input.trim().to_owned();
        if process_name.is_empty() {
            self.status_notice = Some(String::from("Process name cannot be empty"));
            cx.notify();
            return;
        }

        let action = match self.rule_action_draft {
            RuleActionDraft::AutoSwitch => AppAction::AutoSwitch(true),
            RuleActionDraft::ForceEn => AppAction::ForceLayout(LayoutId::EnUs),
            RuleActionDraft::ForceThai(layout) => AppAction::ForceLayout(layout),
            RuleActionDraft::Exclude => AppAction::Exclude,
        };

        self.config.app_rules.push(AppRule {
            process_name: process_name.clone(),
            action,
            enabled: true,
        });
        self.rule_process_input.clear();
        self.persist_config();
        self.status_notice = Some(format!("Added rule for {process_name}"));
        cx.notify();
    }

    /// Merges starter recommended app rules without duplicating existing process names.
    pub fn add_recommended_app_rules(&mut self, cx: &mut Context<Self>) {
        let mut added = 0usize;
        for rule in crate::engine::recommended_app_rules() {
            let exists = self.config.app_rules.iter().any(|existing| {
                existing
                    .process_name
                    .eq_ignore_ascii_case(&rule.process_name)
            });
            if !exists {
                self.config.app_rules.push(rule);
                added += 1;
            }
        }
        if added > 0 {
            self.persist_config();
            self.status_notice = Some(format!(
                "{} ({added})",
                tr(
                    self.config.ui_language,
                    "Added recommended app rules",
                    "เพิ่มกฎแอปแนะนำแล้ว",
                )
            ));
        } else {
            self.status_notice = Some(String::from(tr(
                self.config.ui_language,
                "All recommended app rules already exist",
                "มีกฎแอปแนะนำครบแล้ว",
            )));
        }
        cx.notify();
    }

    /// Toggles an existing app rule at `index`.
    pub fn toggle_app_rule(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(rule) = self.config.app_rules.get_mut(index) {
            rule.enabled = !rule.enabled;
            self.persist_config();
            cx.notify();
        }
    }

    /// Removes an existing app rule at `index`.
    pub fn delete_app_rule(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.config.app_rules.len() {
            self.config.app_rules.remove(index);
            self.persist_config();
            cx.notify();
        }
    }

    /// Appends a new dictionary entry from the Dictionary form.
    pub fn add_dictionary_entry(&mut self, cx: &mut Context<Self>) {
        let trigger = self.dict_trigger_input.trim().to_owned();
        if trigger.is_empty() {
            self.status_notice = Some(String::from("Trigger word cannot be empty"));
            cx.notify();
            return;
        }

        let replacement = if self.dict_kind_draft == DictionaryKind::Ignore {
            None
        } else {
            let rep = self.dict_replacement_input.trim().to_owned();
            if rep.is_empty() {
                self.status_notice = Some(String::from("Snippet requires a replacement phrase"));
                cx.notify();
                return;
            }
            Some(rep)
        };

        self.config.dictionary.push(DictionaryEntry {
            trigger: trigger.clone(),
            replacement,
            kind: self.dict_kind_draft,
            enabled: true,
        });
        self.dict_trigger_input.clear();
        self.dict_replacement_input.clear();
        self.persist_config();
        self.status_notice = Some(format!("Added dictionary entry \"{trigger}\""));
        cx.notify();
    }

    /// Toggles a dictionary entry at `index`.
    pub fn toggle_dictionary_entry(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(entry) = self.config.dictionary.get_mut(index) {
            entry.enabled = !entry.enabled;
            self.persist_config();
            cx.notify();
        }
    }

    /// Removes a dictionary entry at `index`.
    pub fn remove_dictionary_entry(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.config.dictionary.len() {
            self.config.dictionary.remove(index);
            self.persist_config();
            cx.notify();
        }
    }

    /// Clears all recorded analytics and history.
    pub fn clear_stats(&mut self, cx: &mut Context<Self>) {
        let lang = self.config.ui_language;
        self.stats = Stats::default();
        self.persist_stats();
        self.status_notice = Some(String::from(tr(
            lang,
            "Analytics and history cleared",
            "ล้างสถิติและประวัติเรียบร้อยแล้ว",
        )));
        cx.notify();
    }

    /// Toggles launch on Windows startup via [`PlatformAdapter`].
    pub fn toggle_launch_on_startup(&mut self, cx: &mut Context<Self>) {
        let lang = self.config.ui_language;
        let next = !self.config.launch_on_startup;
        match self.platform.set_launch_on_startup(next) {
            Ok(()) => {
                self.config.launch_on_startup = next;
                self.persist_config();
                self.status_notice = Some(if next {
                    String::from(tr(
                        lang,
                        "Enabled launch on startup",
                        "เปิดใช้งานการเริ่มอัตโนมัติแล้ว",
                    ))
                } else {
                    String::from(tr(lang, "Disabled launch on startup", "ปิดการเริ่มอัตโนมัติแล้ว"))
                });
            }
            Err(err) => {
                self.status_notice = Some(format!("Startup update failed: {err}"));
            }
        }
        cx.notify();
    }

    /// Applies a built-in hotkey preset (`Classic` or `Laptop`) and persists the config.
    pub fn apply_hotkey_preset(&mut self, preset: HotkeyPreset, cx: &mut Context<Self>) {
        match preset {
            HotkeyPreset::Classic => {
                self.config.hotkey_last_word = HotkeyBinding {
                    modifiers: 0,
                    vk_code: 0x13,
                    display: String::from("Pause"),
                };
                self.config.hotkey_selection = HotkeyBinding {
                    modifiers: 0x0004,
                    vk_code: 0x13,
                    display: String::from("Shift+Pause"),
                };
                self.config.hotkey_toggle_pause = HotkeyBinding {
                    modifiers: 0x0002 | 0x0001,
                    vk_code: 0x50,
                    display: String::from("Ctrl+Alt+P"),
                };
                self.config.hotkey_switch_layout = HotkeyBinding {
                    modifiers: 0x0002 | 0x0004,
                    vk_code: 0x20,
                    display: String::from("Ctrl+Shift+Space"),
                };
                self.config.hotkey_undo_last = HotkeyBinding {
                    modifiers: 0x0002 | 0x0001,
                    vk_code: 0x5A,
                    display: String::from("Ctrl+Alt+Z"),
                };
                self.config.hotkey_paste_fix = HotkeyBinding {
                    modifiers: 0x0002 | 0x0004,
                    vk_code: 0x56,
                    display: String::from("Ctrl+Shift+V"),
                };
                self.status_notice = Some(String::from("Applied TrueLang Classic hotkeys"));
            }
            HotkeyPreset::Laptop => {
                self.config.hotkey_last_word = HotkeyBinding {
                    modifiers: 0x0002 | 0x0004,
                    vk_code: 0x20,
                    display: String::from("Ctrl+Shift+Space"),
                };
                self.config.hotkey_selection = HotkeyBinding {
                    modifiers: 0x0002 | 0x0001,
                    vk_code: 0x20,
                    display: String::from("Ctrl+Alt+Space"),
                };
                self.config.hotkey_toggle_pause = HotkeyBinding {
                    modifiers: 0x0002 | 0x0001,
                    vk_code: 0x50,
                    display: String::from("Ctrl+Alt+P"),
                };
                self.config.hotkey_switch_layout = HotkeyBinding {
                    modifiers: 0x0001 | 0x0004,
                    vk_code: 0x4C,
                    display: String::from("Alt+Shift+L"),
                };
                self.config.hotkey_undo_last = HotkeyBinding {
                    modifiers: 0x0002 | 0x0001,
                    vk_code: 0x5A,
                    display: String::from("Ctrl+Alt+Z"),
                };
                self.config.hotkey_paste_fix = HotkeyBinding {
                    modifiers: 0x0002 | 0x0004,
                    vk_code: 0x56,
                    display: String::from("Ctrl+Shift+V"),
                };
                self.status_notice = Some(String::from("Applied Laptop (No Pause Key) hotkeys"));
            }
        }
        self.capturing_hotkey = None;
        self.persist_config();
        cx.notify();
    }

    /// Starts or cancels capturing a hotkey for `target`.
    pub fn toggle_hotkey_capture(
        &mut self,
        target: HotkeyTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.capturing_hotkey == Some(target) {
            self.capturing_hotkey = None;
        } else {
            self.capturing_hotkey = Some(target);
            self.active_input = ActiveInput::None;
            if let Some(handle) = &self.focus_handle {
                window.focus(handle);
            }
        }
        cx.notify();
    }

    const fn hotkey_slot_name(target: HotkeyTarget) -> &'static str {
        match target {
            HotkeyTarget::LastWord => "last_word",
            HotkeyTarget::Selection => "selection",
            HotkeyTarget::TogglePause => "toggle_pause",
            HotkeyTarget::SwitchLayout => "switch_layout",
            HotkeyTarget::UndoLast => "undo_last",
            HotkeyTarget::PasteFix => "paste_fix",
            HotkeyTarget::CaseCycle => "case_cycle",
            HotkeyTarget::CommandPalette => "command_palette",
        }
    }

    const fn hotkey_slot_mut(&mut self, target: HotkeyTarget) -> &mut HotkeyBinding {
        match target {
            HotkeyTarget::LastWord => &mut self.config.hotkey_last_word,
            HotkeyTarget::Selection => &mut self.config.hotkey_selection,
            HotkeyTarget::TogglePause => &mut self.config.hotkey_toggle_pause,
            HotkeyTarget::SwitchLayout => &mut self.config.hotkey_switch_layout,
            HotkeyTarget::UndoLast => &mut self.config.hotkey_undo_last,
            HotkeyTarget::PasteFix => &mut self.config.hotkey_paste_fix,
            HotkeyTarget::CaseCycle => &mut self.config.hotkey_case_cycle,
            HotkeyTarget::CommandPalette => &mut self.config.hotkey_command_palette,
        }
    }

    /// Resets a single hotkey slot back to its default binding and persists config.
    pub fn reset_hotkey(&mut self, target: HotkeyTarget, cx: &mut Context<Self>) {
        if let Some(default_binding) =
            crate::models::default_hotkey_for(Self::hotkey_slot_name(target))
        {
            *self.hotkey_slot_mut(target) = default_binding;
            self.capturing_hotkey = None;
            self.persist_config();
            let lang = self.config.ui_language;
            self.status_notice = Some(String::from(tr(
                lang,
                "Reset shortcut to default",
                "รีเซ็ตคีย์ลัดเป็นค่าเริ่มต้นแล้ว",
            )));
            cx.notify();
        }
    }

    /// Disables a single hotkey slot (`HotkeyBinding::disabled()`) and persists config.
    pub fn clear_hotkey(&mut self, target: HotkeyTarget, cx: &mut Context<Self>) {
        *self.hotkey_slot_mut(target) = HotkeyBinding::disabled();
        self.capturing_hotkey = None;
        self.persist_config();
        let lang = self.config.ui_language;
        self.status_notice = Some(String::from(tr(
            lang,
            "Cleared shortcut binding",
            "ล้างคีย์ลัดแล้ว",
        )));
        cx.notify();
    }

    /// Toggles the centered Command Palette overlay.
    pub fn toggle_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette_open {
            self.close_command_palette(cx);
        } else {
            self.palette_open = true;
            self.palette_query.clear();
            self.capturing_hotkey = None;
            self.active_input = ActiveInput::PaletteSearch;
            if let Some(handle) = &self.focus_handle {
                window.focus(handle);
            }
            cx.notify();
        }
    }

    /// Closes the Command Palette overlay and clears its active search input focus.
    pub fn close_command_palette(&mut self, cx: &mut Context<Self>) {
        if self.palette_open {
            self.palette_open = false;
            if self.active_input == ActiveInput::PaletteSearch {
                self.active_input = ActiveInput::None;
            }
            cx.notify();
        }
    }

    /// Exports configuration and stats to JSON at `backup_path_input`.
    pub fn export_backup_json(&mut self, cx: &mut Context<Self>) {
        let path = PathBuf::from(self.backup_path_input.trim());
        match self.storage.export_json(&path, &self.config, &self.stats) {
            Ok(()) => {
                self.status_notice = Some(format!("Exported backup to {}", path.display()));
            }
            Err(err) => {
                self.status_notice = Some(format!("Export failed: {err}"));
            }
        }
        cx.notify();
    }

    /// Imports configuration and stats from JSON at `backup_path_input`.
    pub fn import_backup_json(&mut self, cx: &mut Context<Self>) {
        let path = PathBuf::from(self.backup_path_input.trim());
        match self.storage.import_json(&path) {
            Ok(bundle) => {
                self.config = bundle.config;
                self.stats = bundle.stats;
                self.persist_config();
                self.persist_stats();
                self.status_notice = Some(format!("Imported backup from {}", path.display()));
            }
            Err(err) => {
                self.status_notice = Some(format!("Import failed: {err}"));
            }
        }
        cx.notify();
    }

    /// Writes `text` to the system clipboard and updates `status_notice`.
    pub fn copy_to_clipboard(&mut self, text: String, notice: &str, cx: &mut Context<Self>) {
        if text.is_empty() {
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.status_notice = Some(notice.to_owned());
        cx.notify();
    }

    fn active_buffer_mut(&mut self) -> Option<&mut String> {
        match self.active_input {
            ActiveInput::None => None,
            ActiveInput::Scratchpad => Some(&mut self.scratchpad_input),
            ActiveInput::RuleProcessName => Some(&mut self.rule_process_input),
            ActiveInput::DictSearch => Some(&mut self.dict_search),
            ActiveInput::DictTrigger => Some(&mut self.dict_trigger_input),
            ActiveInput::DictReplacement => Some(&mut self.dict_replacement_input),
            ActiveInput::BackupPath => Some(&mut self.backup_path_input),
            ActiveInput::PaletteSearch => Some(&mut self.palette_query),
        }
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(target) = self.capturing_hotkey {
            let key = event.keystroke.key.as_str();
            if key == "escape" {
                self.capturing_hotkey = None;
                cx.notify();
                return;
            }
            if !matches!(key, "shift" | "control" | "alt" | "platform" | "function") {
                let binding = format_keystroke_binding(&event.keystroke);
                *self.hotkey_slot_mut(target) = binding;
                self.persist_config();
                self.capturing_hotkey = None;
                self.status_notice = Some(String::from("Updated hotkey binding"));
                cx.notify();
            }
            return;
        }

        let ks = &event.keystroke;
        if (ks.modifiers.control || ks.modifiers.platform)
            && !ks.modifiers.alt
            && !ks.modifiers.shift
            && ks.key.eq_ignore_ascii_case("k")
        {
            self.toggle_command_palette(window, cx);
            return;
        }

        if self.palette_open && ks.key == "escape" {
            self.close_command_palette(cx);
            return;
        }

        if self.active_input == ActiveInput::None {
            return;
        }
        if ks.key == "escape" {
            self.active_input = ActiveInput::None;
            cx.notify();
            return;
        }

        if (ks.modifiers.control || ks.modifiers.platform) && ks.key.eq_ignore_ascii_case("v") {
            if let Some(item) = cx.read_from_clipboard()
                && let Some(text) = item.text()
                && let Some(buf) = self.active_buffer_mut()
            {
                buf.push_str(&text);
                if self.active_input == ActiveInput::Scratchpad {
                    self.recompute_scratchpad();
                }
                cx.notify();
            }
            return;
        }

        if ks.key == "backspace" {
            if let Some(buf) = self.active_buffer_mut() {
                buf.pop();
                if self.active_input == ActiveInput::Scratchpad {
                    self.recompute_scratchpad();
                }
                cx.notify();
            }
            return;
        }

        if ks.key == "enter" {
            match self.active_input {
                ActiveInput::Scratchpad => {
                    self.scratchpad_input.push('\n');
                    self.recompute_scratchpad();
                    cx.notify();
                }
                ActiveInput::RuleProcessName => self.add_app_rule(cx),
                ActiveInput::DictTrigger | ActiveInput::DictReplacement => {
                    self.add_dictionary_entry(cx);
                }
                ActiveInput::None
                | ActiveInput::DictSearch
                | ActiveInput::BackupPath
                | ActiveInput::PaletteSearch => {}
            }
            return;
        }

        if !ks.modifiers.control
            && !ks.modifiers.alt
            && !ks.modifiers.platform
            && let Some(ch) = &ks.key_char
            && let Some(buf) = self.active_buffer_mut()
        {
            buf.push_str(ch);
            if self.active_input == ActiveInput::Scratchpad {
                self.recompute_scratchpad();
            }
            cx.notify();
        }
    }

    fn render_titlebar_brand(&self, t: ThemeTokens) -> AnyElement {
        let fg_label = self
            .foreground_process
            .as_deref()
            .unwrap_or("Desktop")
            .trim_end_matches(".exe");

        div()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .px(px(10.0))
            .window_control_area(WindowControlArea::Drag)
            .on_mouse_down(MouseButton::Left, |_ev, window, _cx| {
                window.start_window_move();
                crate::platform::window::start_window_move();
            })
            .flex()
            .items_center()
            .gap(px(6.0))
            .overflow_hidden()
            .child(
                div()
                    .w(px(20.0))
                    .h(px(20.0))
                    .rounded(px(5.0))
                    .bg(rgb(t.accent))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(rgb(t.on_accent()))
                    .child("T"),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(t.text_primary))
                    .flex_shrink_0()
                    .child("TrueLang"),
            )
            .child(
                div()
                    .min_w(px(0.0))
                    .max_w(px(130.0))
                    .text_xs()
                    .text_color(rgb(t.text_muted))
                    .truncate()
                    .child(format!("· {fg_label}")),
            )
            .into_any_element()
    }

    fn render_titlebar_controls(&self, t: ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        let thai_layout = match self.config.active_thai_layout {
            LayoutId::ThPattachote => LayoutId::ThPattachote,
            LayoutId::ThManoonchai => LayoutId::ThManoonchai,
            _ => LayoutId::ThKedmanee,
        };
        let layouts = [LayoutId::EnUs, thai_layout];

        div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(6.0))
            .pr(px(6.0))
            .child(
                div()
                    .id("header-engine-status")
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        this.toggle_engine_paused(cx);
                    }))
                    .child(components::live_status_pill(
                        self.engine_paused,
                        self.config.auto_switch_enabled,
                        self.config.ui_language,
                        t,
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .children(layouts.into_iter().map(|layout| {
                        let active = layout == self.active_layout;
                        div()
                            .id(("header-layout", layout as usize))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.switch_active_layout(layout, cx);
                            }))
                            .child(components::keycap(layout.short_code(), active, t))
                    })),
            )
            .into_any_element()
    }

    fn render_window_controls(
        lang: UiLanguage,
        t: ThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let close_tip = tr(lang, "Hide to system tray", "ซ่อนลงถาดระบบ");
        div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .h_full()
            .border_l_1()
            .border_color(rgb(t.border_hairline))
            .child(components::window_control_button(
                "win-min",
                "—",
                false,
                t,
                |_ev, window, _cx| {
                    window.minimize_window();
                },
            ))
            .child(components::window_control_button(
                "win-max",
                "□",
                false,
                t,
                |_ev, window, _cx| {
                    window.zoom_window();
                },
            ))
            .child(
                div()
                    .id("win-close-tooltip")
                    .h_full()
                    .tooltip(move |_window, cx| cx.new(|_| SimpleTooltip(close_tip)).into())
                    .child(components::window_control_button(
                        "win-close",
                        "×",
                        true,
                        t,
                        cx.listener(|this, _ev, _window, cx| {
                            this.hide_to_tray(cx);
                        }),
                    )),
            )
            .into_any_element()
    }

    fn render_titlebar(&self, t: ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        div()
            .w_full()
            .h(px(36.0))
            .flex_shrink_0()
            .bg(rgb(t.bg_surface))
            .border_b_1()
            .border_color(rgb(t.border_hairline))
            .flex()
            .items_center()
            .child(self.render_titlebar_brand(t))
            .child(self.render_titlebar_controls(t, cx))
            .child(Self::render_window_controls(self.config.ui_language, t, cx))
            .into_any_element()
    }

    fn render_pill_tab_bar(&self, t: ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        div()
            .w_full()
            .px(px(4.0))
            .py(px(2.0))
            .flex_shrink_0()
            .bg(rgb(t.bg_canvas))
            .border_b_1()
            .border_color(rgb(t.border_hairline))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(2.0))
            .children(NavTab::ALL.into_iter().enumerate().map(|(idx, tab)| {
                let active = tab == self.active_tab;
                components::pill_tab_button(
                    ("nav-pill", idx),
                    tab.label(self.config.ui_language),
                    active,
                    t,
                    cx.listener(move |this, _ev, _win, cx| {
                        this.active_tab = tab;
                        this.active_input = ActiveInput::None;
                        this.capturing_hotkey = None;
                        cx.notify();
                    }),
                )
            }))
            .into_any_element()
    }

    fn render_main(&self, t: ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        let page_content = match self.active_tab {
            NavTab::Overview => pages::overview::render(self, t, cx),
            NavTab::Analytics => pages::analytics::render(self, t, cx),
            NavTab::History => pages::history::render(self, t, cx),
            NavTab::Workbench => pages::workbench::render(self, t, cx),
            NavTab::Settings => pages::settings::render(self, t, cx),
        };

        let mut scroll = div()
            .id("main-scroll-pane")
            .flex_1()
            .w_full()
            .min_h(px(0.0))
            .overflow_y_scroll()
            .p(px(4.0))
            .flex()
            .flex_col()
            .gap(px(4.0));

        if let Some(notice) = &self.status_notice {
            scroll = scroll.child(
                div()
                    .w_full()
                    .px(px(6.0))
                    .py(px(3.0))
                    .rounded(px(6.0))
                    .bg(rgb(t.pill_active_bg()))
                    .border_1()
                    .border_color(rgb(t.pill_active_border()))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(t.text_primary))
                            .child(notice.clone()),
                    )
                    .child(
                        div()
                            .id("dismiss-notice")
                            .text_xs()
                            .text_color(rgb(t.text_muted))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _ev, _win, cx| {
                                this.status_notice = None;
                                cx.notify();
                            }))
                            .child("×"),
                    ),
            );
        }

        scroll.child(page_content).into_any_element()
    }
}

impl Render for TrueLangView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.focus_handle.is_none() {
            self.focus_handle = Some(cx.focus_handle());
        }
        let t = self.tokens();

        let mut root = div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(t.bg_canvas))
            .text_color(rgb(t.text_primary))
            .on_key_down(cx.listener(Self::handle_key_down));

        if let Some(handle) = &self.focus_handle {
            root = root.track_focus(handle);
        }

        root = root
            .child(self.render_titlebar(t, cx))
            .child(self.render_pill_tab_bar(t, cx))
            .child(self.render_main(t, cx));

        if self.palette_open {
            root = root.child(pages::palette::render(self, t, cx));
        }

        root
    }
}

fn key_name_to_vk_and_label(key: &str) -> (u32, String) {
    let lower = key.to_ascii_lowercase();
    match lower.as_str() {
        "pause" | "break" => (0x13, String::from("Pause")),
        "space" | " " => (0x20, String::from("Space")),
        "enter" | "return" => (0x0D, String::from("Enter")),
        "tab" => (0x09, String::from("Tab")),
        "backspace" => (0x08, String::from("Backspace")),
        "delete" => (0x2E, String::from("Delete")),
        "insert" => (0x2D, String::from("Insert")),
        "home" => (0x24, String::from("Home")),
        "end" => (0x23, String::from("End")),
        "pageup" => (0x21, String::from("PageUp")),
        "pagedown" => (0x22, String::from("PageDown")),
        "left" => (0x25, String::from("Left")),
        "up" => (0x26, String::from("Up")),
        "right" => (0x27, String::from("Right")),
        "down" => (0x28, String::from("Down")),
        _ => {
            if let Some(num_str) = lower.strip_prefix('f')
                && let Ok(n) = num_str.parse::<u32>()
                && (1..=12).contains(&n)
            {
                return (0x70 + (n - 1), format!("F{n}"));
            }
            let upper = key.to_uppercase();
            let vk_code = upper.bytes().next().map_or(0, u32::from);
            (vk_code, upper)
        }
    }
}

fn format_keystroke_binding(ks: &gpui::Keystroke) -> HotkeyBinding {
    let mut modifiers = 0_u32;
    let mut parts = Vec::new();
    if ks.modifiers.control {
        modifiers |= 0x0002;
        parts.push(String::from("Ctrl"));
    }
    if ks.modifiers.alt {
        modifiers |= 0x0001;
        parts.push(String::from("Alt"));
    }
    if ks.modifiers.shift {
        modifiers |= 0x0004;
        parts.push(String::from("Shift"));
    }
    let (vk_code, label) = key_name_to_vk_and_label(ks.key.as_str());
    parts.push(label);

    HotkeyBinding {
        modifiers,
        vk_code,
        display: parts.join("+"),
    }
}

/// Launches the GPUI desktop application window and background Win32 hook/tray runtime.
pub fn run_app(config: Config, stats: Stats) {
    Application::new().run(move |cx: &mut App| {
        let storage = JsonStorage::new(StoragePaths::resolve_default());
        let runtime = RuntimeHandle::start(config.clone(), stats.clone(), storage);

        let bounds = Bounds::centered(None, size(px(520.0), px(610.0)), cx);
        let window_handle = cx
            .open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(460.0), px(480.0))),
                    window_decorations: Some(WindowDecorations::Client),
                    titlebar: Some(TitlebarOptions {
                        title: Some("TrueLang".into()),
                        appears_transparent: true,
                        traffic_light_position: None,
                    }),
                    ..Default::default()
                },
                |_window, cx| {
                    cx.new(|cx| {
                        let mut view = TrueLangView::new(config, stats);
                        view.focus_handle = Some(cx.focus_handle());
                        view.attach_runtime(&runtime);
                        view
                    })
                },
            )
            .expect("failed to open TrueLang main window");

        let _ = window_handle.update(cx, |_this, _window, cx| {
            cx.spawn(async move |weak_view, cx| {
                let runtime = runtime;
                let mut icon_applied = false;
                loop {
                    Timer::after(Duration::from_millis(120)).await;
                    if !icon_applied && runtime.platform.set_app_window_icon().is_ok() {
                        icon_applied = true;
                    }
                    let Ok((quit, focus)) = weak_view.update(cx, TrueLangView::sync_from_runtime)
                    else {
                        break;
                    };
                    if focus {
                        let _ = window_handle.update(cx, |this, window, cx| {
                            let _ = this.active_platform().show_app_window();
                            window.activate_window();
                            cx.notify();
                        });
                        let _ = cx.update(|app| {
                            app.activate(true);
                        });
                    }
                    if quit {
                        let _ = cx.update(|app| {
                            app.quit();
                        });
                        break;
                    }
                }
            })
            .detach();
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::ThemeMode;

    #[test]
    fn theme_tokens_differ_between_dark_and_light() {
        let dark = ThemeTokens::for_mode(ThemeMode::Dark);
        let light = ThemeTokens::for_mode(ThemeMode::Light);
        assert_ne!(dark.bg_canvas, light.bg_canvas);
        assert_ne!(dark.text_primary, light.text_primary);
        assert_ne!(dark.bg_hover(), light.bg_hover());
    }

    #[test]
    fn scratchpad_clears_when_empty() {
        let mut view = TrueLangView::new(Config::default(), Stats::default());
        view.scratchpad_input = String::from("   ");
        view.recompute_scratchpad();
        assert!(view.scratchpad_detected.is_none());
        assert_eq!(view.scratchpad_output, "");
    }

    #[test]
    fn format_keystroke_builds_expected_display_and_mask() {
        let ks = gpui::Keystroke {
            modifiers: gpui::Modifiers {
                control: true,
                alt: false,
                shift: true,
                platform: false,
                function: false,
            },
            key: String::from("r"),
            key_char: Some(String::from("r")),
        };
        let binding = format_keystroke_binding(&ks);
        assert_eq!(binding.display, "Ctrl+Shift+R");
        assert_eq!(binding.modifiers, 0x0002 | 0x0004);
        assert_eq!(binding.vk_code, u32::from(b'R'));
    }

    #[test]
    fn format_keystroke_handles_pause_and_space_keys() {
        let pause_ks = gpui::Keystroke {
            modifiers: gpui::Modifiers::default(),
            key: String::from("pause"),
            key_char: None,
        };
        let pause_binding = format_keystroke_binding(&pause_ks);
        assert_eq!(pause_binding.display, "Pause");
        assert_eq!(pause_binding.modifiers, 0);
        assert_eq!(pause_binding.vk_code, 0x13);

        let shift_pause_ks = gpui::Keystroke {
            modifiers: gpui::Modifiers {
                shift: true,
                ..gpui::Modifiers::default()
            },
            key: String::from("pause"),
            key_char: None,
        };
        let shift_pause = format_keystroke_binding(&shift_pause_ks);
        assert_eq!(shift_pause.display, "Shift+Pause");
        assert_eq!(shift_pause.modifiers, 0x0004);
        assert_eq!(shift_pause.vk_code, 0x13);

        let space_ks = gpui::Keystroke {
            modifiers: gpui::Modifiers {
                control: true,
                shift: true,
                ..gpui::Modifiers::default()
            },
            key: String::from("space"),
            key_char: Some(String::from(" ")),
        };
        let space_binding = format_keystroke_binding(&space_ks);
        assert_eq!(space_binding.display, "Ctrl+Shift+Space");
        assert_eq!(space_binding.modifiers, 0x0002 | 0x0004);
        assert_eq!(space_binding.vk_code, 0x20);
    }

    #[test]
    fn view_initializes_defaults_cleanly() {
        let view = TrueLangView::new(Config::default(), Stats::default());
        assert_eq!(NavTab::ALL.len(), 5);
        assert_eq!(view.active_tab, NavTab::Overview);
        assert_eq!(view.workbench_tab, WorkbenchSubTab::Scratchpad);
        assert_eq!(view.analytics_range, AnalyticsRange::Days7);
        assert_eq!(view.history_filter, HistoryFilter::All);
        assert_eq!(view.active_layout, LayoutId::EnUs);
        assert!(!view.engine_paused);
        assert!(view.config.auto_switch_enabled);
    }
}
