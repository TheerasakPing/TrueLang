//! Windows platform integration: keyboard hook, `SendInput`, foreground app, OS layout, tray, and startup.

pub mod hook;
pub mod hud;
pub mod input;
pub mod startup;
pub mod tray;
pub mod window;

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, mpsc};

use anyhow::Result;

use crate::models::{HotkeyBinding, HudPosition, LayoutId, LayoutSwitchTrigger};
use hook::{HookShared, HookThread, HotkeySet};
use tray::{TraySenderSlot, TrayThread};
pub use window::SingleInstanceGuard;

/// Low-level keyboard event forwarded from the Win32 hook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookEvent {
    /// Printable character or virtual key pressed in the active window.
    KeyDown {
        vk_code: u32,
        ch: Option<char>,
        shift_down: bool,
    },
    /// Shift key tapped (used for Double-Shift layout toggle).
    ShiftTap,
    /// Dedicated layout switch trigger fired (`CapsLockTap`, `RightShiftTap`, or `DoubleCtrlTap`).
    LayoutTrigger,
    /// `Space + Backspace` chord triggered to convert the last typed word.
    SpaceBackspace,
    /// `Shift + Backspace` shortcut triggered to convert the last typed word.
    ShiftBackspace,
    /// Registered conversion hotkey triggered.
    HotkeyPressed { vk_code: u32, modifiers: u32 },
}

/// Active foreground window metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForegroundWindow {
    pub process_name: String,
    pub title: String,
}

/// System tray menu actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    OpenWindow,
    ToggleAutoSwitch,
    SwitchLayout(LayoutId),
    Quit,
}

/// Abstracts Win32 input, window, layout, and system integration for testability.
pub trait PlatformAdapter: Send + Sync {
    /// Installs the global low-level keyboard hook.
    fn install_keyboard_hook(&self) -> Result<()>;

    /// Removes the global keyboard hook if installed.
    fn uninstall_keyboard_hook(&self) -> Result<()>;

    /// Registers global hotkeys for conversion, pause toggle, layout switching, and undo.
    fn register_hotkeys(
        &self,
        last_word: &HotkeyBinding,
        selection: &HotkeyBinding,
        toggle_pause: &HotkeyBinding,
        switch_layout: &HotkeyBinding,
        undo_last: &HotkeyBinding,
    ) -> Result<()>;

    /// Registers or updates the global hotkey for Paste & Fix (`Ctrl+Shift+V`).
    fn set_paste_fix_hotkey(&self, _binding: &HotkeyBinding) {}

    /// Registers or updates the global hotkeys for Case Cycle and Command Palette.
    fn set_extra_hotkeys(&self, _case_cycle: &HotkeyBinding, _command_palette: &HotkeyBinding) {}

    /// Configures the dedicated layout switch trigger in the low-level keyboard hook.
    fn set_layout_switch_trigger(&self, _trigger: LayoutSwitchTrigger) {}

    /// Updates the system tray icon badge and tooltip for the current layout and pause state.
    fn update_tray_indicator(&self, _layout: LayoutId, _paused: bool) {}

    /// Returns the foreground window's executable name and title, if available.
    fn foreground_window(&self) -> Option<ForegroundWindow>;

    /// Reads the active OS keyboard layout for the foreground thread.
    fn active_layout(&self) -> Option<LayoutId>;

    /// Switches the foreground thread's OS keyboard layout.
    fn switch_layout(&self, layout: LayoutId) -> Result<()>;

    /// Replaces the last `backspace_count` characters with `replacement` via `SendInput`.
    fn replace_text(&self, backspace_count: usize, replacement: &str) -> Result<()>;

    /// Reads currently selected text (via clipboard round-trip) and replaces it.
    fn replace_selection(&self, transform: &dyn Fn(&str) -> String) -> Result<Option<String>>;

    /// Reads `CF_UNICODETEXT` from the clipboard, transforms it, writes it back, and pastes (`Ctrl+V`).
    fn paste_transformed(
        &self,
        _transform: &mut dyn FnMut(&str) -> Option<(String, LayoutId)>,
    ) -> Result<Option<(String, String, LayoutId)>> {
        Ok(None)
    }

    /// Enables or disables launching `TrueLang` on Windows startup.
    fn set_launch_on_startup(&self, enabled: bool) -> Result<()>;

    /// Hides the application's main window to the system tray.
    fn hide_app_window(&self) -> Result<()> {
        Ok(())
    }

    /// Shows and restores the application's main window from the system tray.
    fn show_app_window(&self) -> Result<()> {
        Ok(())
    }

    /// Sets the application's Taskbar and Alt+Tab icon on its main window.
    fn set_app_window_icon(&self) -> Result<()> {
        Ok(())
    }

    /// Shows a non-activating floating HUD pill near the bottom-right corner.
    fn show_hud(&self, title: &str, subtitle: &str) {
        self.show_hud_at(title, subtitle, HudPosition::BottomRight);
    }

    /// Shows a non-activating floating HUD pill at the requested screen position.
    fn show_hud_at(&self, _title: &str, _subtitle: &str, _position: HudPosition) {}

    /// Plays a short, non-blocking feedback sound if enabled.
    fn play_feedback_sound(&self) {}

    /// Enables or disables the `Shift + Backspace` shortcut in the low-level keyboard hook.
    fn set_shift_backspace_enabled(&self, _enabled: bool) {}

    /// Verifies the low-level keyboard hook thread is still alive and restarts it if needed.
    fn ensure_keyboard_hook_alive(&self) {}
}

/// Production Win32 platform adapter.
#[derive(Default)]
pub struct Win32Platform {
    hook_thread: Mutex<Option<HookThread>>,
    hook_shared: Mutex<Option<Arc<HookShared>>>,
    pending_hotkeys: Mutex<HotkeySet>,
    pending_space_backspace: AtomicBool,
    pending_shift_backspace: AtomicBool,
    pending_layout_switch_trigger: AtomicU8,
    pending_event_tx: Mutex<Option<mpsc::Sender<HookEvent>>>,
    tray_thread: Mutex<Option<TrayThread>>,
    tray_tx: Mutex<Option<TraySenderSlot>>,
    hud_thread: Mutex<Option<hud::HudThread>>,
}

impl std::fmt::Debug for Win32Platform {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Win32Platform").finish_non_exhaustive()
    }
}

impl Win32Platform {
    /// Creates a new [`Win32Platform`] adapter.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            hook_thread: Mutex::new(None),
            hook_shared: Mutex::new(None),
            pending_hotkeys: Mutex::new(HotkeySet {
                last_word: None,
                selection: None,
                toggle_pause: None,
                switch_layout: None,
                undo_last: None,
                paste_fix: None,
                case_cycle: None,
                command_palette: None,
            }),
            pending_space_backspace: AtomicBool::new(true),
            pending_shift_backspace: AtomicBool::new(true),
            pending_layout_switch_trigger: AtomicU8::new(hook::trigger_to_u8(
                LayoutSwitchTrigger::None,
            )),
            pending_event_tx: Mutex::new(None),
            tray_thread: Mutex::new(None),
            tray_tx: Mutex::new(None),
            hud_thread: Mutex::new(None),
        }
    }

    /// Subscribes to [`HookEvent`]s emitted by the global keyboard hook.
    #[must_use]
    pub fn subscribe_events(&self) -> mpsc::Receiver<HookEvent> {
        let (tx, rx) = mpsc::channel();
        if let Some(shared) = self
            .hook_shared
            .lock()
            .expect("hook_shared mutex poisoned")
            .as_ref()
        {
            *shared.sender.lock().expect("hook sender mutex poisoned") = Some(tx);
        } else {
            *self
                .pending_event_tx
                .lock()
                .expect("pending_event_tx mutex poisoned") = Some(tx);
        }
        rx
    }

    /// Installs the system tray icon and returns a receiver for [`TrayCommand`]s.
    pub fn install_tray(&self) -> Result<mpsc::Receiver<TrayCommand>> {
        let (tx, rx) = mpsc::channel();
        let holder = Arc::new(Mutex::new(Some(tx)));

        let mut tray_guard = self.tray_thread.lock().expect("tray_thread mutex poisoned");
        if let Some(mut old) = tray_guard.take() {
            old.stop();
        }
        let thread = TrayThread::start(Arc::clone(&holder))?;
        *tray_guard = Some(thread);
        *self.tray_tx.lock().expect("tray_tx mutex poisoned") = Some(holder);
        Ok(rx)
    }

    /// Removes the system tray icon if installed.
    pub fn uninstall_tray(&self) -> Result<()> {
        if let Some(mut thread) = self
            .tray_thread
            .lock()
            .expect("tray_thread mutex poisoned")
            .take()
        {
            thread.stop();
        }
        *self.tray_tx.lock().expect("tray_tx mutex poisoned") = None;
        Ok(())
    }

    /// Enables or disables the `Space + Backspace` chord in the low-level keyboard hook.
    pub fn set_space_backspace_enabled(&self, enabled: bool) {
        self.pending_space_backspace
            .store(enabled, Ordering::Relaxed);
        if let Some(shared) = self
            .hook_shared
            .lock()
            .expect("hook_shared mutex poisoned")
            .as_ref()
        {
            shared
                .space_backspace_enabled
                .store(enabled, Ordering::Relaxed);
        }
    }

    fn ensure_hook_shared(&self) -> Arc<HookShared> {
        let mut guard = self.hook_shared.lock().expect("hook_shared mutex poisoned");
        if let Some(shared) = guard.as_ref() {
            return Arc::clone(shared);
        }

        let hotkeys = self
            .pending_hotkeys
            .lock()
            .expect("pending_hotkeys mutex poisoned")
            .clone();
        let sender = self
            .pending_event_tx
            .lock()
            .expect("pending_event_tx mutex poisoned")
            .take();

        let shared = Arc::new(HookShared::new(hotkeys, sender));
        shared.space_backspace_enabled.store(
            self.pending_space_backspace.load(Ordering::Relaxed),
            Ordering::Relaxed,
        );
        shared.shift_backspace_enabled.store(
            self.pending_shift_backspace.load(Ordering::Relaxed),
            Ordering::Relaxed,
        );
        shared.layout_switch_trigger.store(
            self.pending_layout_switch_trigger.load(Ordering::Relaxed),
            Ordering::Relaxed,
        );
        *guard = Some(Arc::clone(&shared));
        shared
    }
}

impl Drop for Win32Platform {
    fn drop(&mut self) {
        let _ = self.uninstall_keyboard_hook();
        let _ = self.uninstall_tray();
        if let Some(mut hud) = self
            .hud_thread
            .lock()
            .expect("hud_thread mutex poisoned")
            .take()
        {
            hud.stop();
        }
    }
}

impl PlatformAdapter for Win32Platform {
    fn install_keyboard_hook(&self) -> Result<()> {
        let mut thread_guard = self.hook_thread.lock().expect("hook_thread mutex poisoned");
        if thread_guard.is_some() {
            return Ok(());
        }
        let shared = self.ensure_hook_shared();
        let hook_thread = HookThread::start(shared)?;
        *thread_guard = Some(hook_thread);
        Ok(())
    }

    fn uninstall_keyboard_hook(&self) -> Result<()> {
        if let Some(mut hook_thread) = self
            .hook_thread
            .lock()
            .expect("hook_thread mutex poisoned")
            .take()
        {
            hook_thread.stop();
        }
        Ok(())
    }

    fn register_hotkeys(
        &self,
        last_word: &HotkeyBinding,
        selection: &HotkeyBinding,
        toggle_pause: &HotkeyBinding,
        switch_layout: &HotkeyBinding,
        undo_last: &HotkeyBinding,
    ) -> Result<()> {
        let next = {
            let mut pending = self
                .pending_hotkeys
                .lock()
                .expect("pending_hotkeys mutex poisoned");
            *pending = HotkeySet {
                last_word: Some(last_word.clone()),
                selection: Some(selection.clone()),
                toggle_pause: Some(toggle_pause.clone()),
                switch_layout: Some(switch_layout.clone()),
                undo_last: Some(undo_last.clone()),
                paste_fix: pending.paste_fix.clone(),
                case_cycle: pending.case_cycle.clone(),
                command_palette: pending.command_palette.clone(),
            };
            pending.clone()
        };

        if let Some(shared) = self
            .hook_shared
            .lock()
            .expect("hook_shared mutex poisoned")
            .as_ref()
        {
            *shared.hotkeys.lock().expect("hotkeys mutex poisoned") = next;
        }
        Ok(())
    }

    fn set_paste_fix_hotkey(&self, binding: &HotkeyBinding) {
        let next = {
            let mut pending = self
                .pending_hotkeys
                .lock()
                .expect("pending_hotkeys mutex poisoned");
            pending.paste_fix = Some(binding.clone());
            pending.clone()
        };

        if let Some(shared) = self
            .hook_shared
            .lock()
            .expect("hook_shared mutex poisoned")
            .as_ref()
        {
            *shared.hotkeys.lock().expect("hotkeys mutex poisoned") = next;
        }
    }

    fn set_extra_hotkeys(&self, case_cycle: &HotkeyBinding, command_palette: &HotkeyBinding) {
        let next = {
            let mut pending = self
                .pending_hotkeys
                .lock()
                .expect("pending_hotkeys mutex poisoned");
            pending.case_cycle = Some(case_cycle.clone());
            pending.command_palette = Some(command_palette.clone());
            pending.clone()
        };

        if let Some(shared) = self
            .hook_shared
            .lock()
            .expect("hook_shared mutex poisoned")
            .as_ref()
        {
            *shared.hotkeys.lock().expect("hotkeys mutex poisoned") = next;
        }
    }

    fn set_layout_switch_trigger(&self, trigger: LayoutSwitchTrigger) {
        let encoded = hook::trigger_to_u8(trigger);
        self.pending_layout_switch_trigger
            .store(encoded, Ordering::Relaxed);
        if let Some(shared) = self
            .hook_shared
            .lock()
            .expect("hook_shared mutex poisoned")
            .as_ref()
        {
            shared
                .layout_switch_trigger
                .store(encoded, Ordering::Relaxed);
        }
    }

    fn update_tray_indicator(&self, layout: LayoutId, paused: bool) {
        if let Some(tray) = self
            .tray_thread
            .lock()
            .expect("tray_thread mutex poisoned")
            .as_ref()
        {
            tray.update_indicator(layout, paused);
        }
    }

    fn foreground_window(&self) -> Option<ForegroundWindow> {
        window::get_foreground_window()
    }

    fn active_layout(&self) -> Option<LayoutId> {
        window::get_active_layout()
    }

    fn switch_layout(&self, layout: LayoutId) -> Result<()> {
        window::switch_os_layout(layout)
    }

    fn replace_text(&self, backspace_count: usize, replacement: &str) -> Result<()> {
        input::replace_text(backspace_count, replacement)
    }

    fn replace_selection(&self, transform: &dyn Fn(&str) -> String) -> Result<Option<String>> {
        input::replace_selection(transform)
    }

    fn paste_transformed(
        &self,
        transform: &mut dyn FnMut(&str) -> Option<(String, LayoutId)>,
    ) -> Result<Option<(String, String, LayoutId)>> {
        input::paste_transformed(transform)
    }

    fn set_launch_on_startup(&self, enabled: bool) -> Result<()> {
        startup::set_launch_on_startup(enabled)
    }

    fn hide_app_window(&self) -> Result<()> {
        window::hide_app_window()
    }

    fn show_app_window(&self) -> Result<()> {
        window::show_app_window()
    }

    fn set_app_window_icon(&self) -> Result<()> {
        window::set_app_window_icon()
    }

    fn show_hud_at(&self, title: &str, subtitle: &str, position: HudPosition) {
        let mut guard = self.hud_thread.lock().expect("hud_thread mutex poisoned");
        if guard.is_none() {
            *guard = hud::HudThread::start().ok();
        }
        if let Some(hud) = guard.as_ref() {
            hud.show_at(title, subtitle, position);
        }
    }

    fn play_feedback_sound(&self) {
        window::play_feedback_sound();
    }

    fn set_shift_backspace_enabled(&self, enabled: bool) {
        self.pending_shift_backspace
            .store(enabled, Ordering::Relaxed);
        if let Some(shared) = self
            .hook_shared
            .lock()
            .expect("hook_shared mutex poisoned")
            .as_ref()
        {
            shared
                .shift_backspace_enabled
                .store(enabled, Ordering::Relaxed);
        }
    }

    fn ensure_keyboard_hook_alive(&self) {
        let mut thread_guard = self
            .hook_thread
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let needs_restart = thread_guard.as_ref().is_some_and(|hook| !hook.is_alive());
        if needs_restart {
            if let Some(mut dead) = thread_guard.take() {
                dead.stop();
            }
            let shared = self.ensure_hook_shared();
            if let Ok(new_hook) = HookThread::start(shared) {
                *thread_guard = Some(new_hook);
            }
        }
    }
}
