//! Low-level Win32 keyboard hook (`WH_KEYBOARD_LL`), hotkey matching, and Shift-tap detection.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, GetKeyboardLayout, ToUnicodeEx, VK_BACK, VK_CAPITAL, VK_CONTROL,
    VK_ESCAPE, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_RCONTROL, VK_RMENU,
    VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_SPACE, VK_TAB,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId,
    KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, PostThreadMessageW, SetWindowsHookExW, TranslateMessage,
    UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

use crate::models::{HotkeyBinding, LayoutSwitchTrigger};
use crate::platform::HookEvent;

pub const MOD_ALT: u32 = 0x0001;
pub const MOD_CONTROL: u32 = 0x0002;
pub const MOD_SHIFT: u32 = 0x0004;
pub const MOD_WIN: u32 = 0x0008;

/// Stored hotkey bindings checked by the low-level hook.
#[derive(Debug, Clone, Default)]
pub struct HotkeySet {
    pub last_word: Option<HotkeyBinding>,
    pub selection: Option<HotkeyBinding>,
    pub toggle_pause: Option<HotkeyBinding>,
    pub switch_layout: Option<HotkeyBinding>,
    pub undo_last: Option<HotkeyBinding>,
    pub paste_fix: Option<HotkeyBinding>,
    pub case_cycle: Option<HotkeyBinding>,
    pub command_palette: Option<HotkeyBinding>,
}

/// Encodes [`LayoutSwitchTrigger`] into a `u8` for lock-free [`AtomicU8`] storage.
#[must_use]
pub const fn trigger_to_u8(trigger: LayoutSwitchTrigger) -> u8 {
    match trigger {
        LayoutSwitchTrigger::None => 0,
        LayoutSwitchTrigger::CapsLockTap => 1,
        LayoutSwitchTrigger::RightShiftTap => 2,
        LayoutSwitchTrigger::DoubleCtrlTap => 3,
    }
}

/// Decodes a `u8` into [`LayoutSwitchTrigger`].
#[must_use]
pub const fn trigger_from_u8(val: u8) -> LayoutSwitchTrigger {
    match val {
        1 => LayoutSwitchTrigger::CapsLockTap,
        2 => LayoutSwitchTrigger::RightShiftTap,
        3 => LayoutSwitchTrigger::DoubleCtrlTap,
        _ => LayoutSwitchTrigger::None,
    }
}

/// Returns `true` when `CapsLockTap` should swallow `VK_CAPITAL` and emit `HookEvent::LayoutTrigger`.
#[must_use]
pub const fn should_swallow_capslock_trigger(
    trigger: LayoutSwitchTrigger,
    vk_code: u32,
    mods: u32,
) -> bool {
    matches!(trigger, LayoutSwitchTrigger::CapsLockTap)
        && vk_code == VK_CAPITAL.0 as u32
        && mods == 0
}

/// Per-key tap state used by [`LayoutTriggerDetector`].
#[derive(Debug, Default, Clone, Copy)]
struct KeyTapState {
    down: bool,
    pressed_alone: bool,
}

impl KeyTapState {
    const fn reset(&mut self) {
        self.down = false;
        self.pressed_alone = false;
    }

    const fn on_down(&mut self, alone: bool) {
        if !self.down {
            self.down = true;
            self.pressed_alone = alone;
        }
    }

    const fn take_clean_up(&mut self) -> bool {
        let clean = self.down && self.pressed_alone;
        self.reset();
        clean
    }
}

/// Tracks clean Right-Shift taps and Double-Ctrl taps for [`LayoutSwitchTrigger`].
#[derive(Debug, Default)]
pub struct LayoutTriggerDetector {
    rshift: KeyTapState,
    ctrl: KeyTapState,
    last_ctrl_tap: Option<Instant>,
}

impl LayoutTriggerDetector {
    /// Clears all pending tap state.
    pub const fn reset(&mut self) {
        self.rshift.reset();
        self.ctrl.reset();
        self.last_ctrl_tap = None;
    }

    /// Records a key-down event for `RightShiftTap` / `DoubleCtrlTap` detection.
    pub fn on_key_down(&mut self, vk_code: u32, mods: u32) {
        if vk_code == u32::from(VK_RSHIFT.0) {
            self.rshift
                .on_down((mods & (MOD_CONTROL | MOD_ALT | MOD_WIN)) == 0);
            self.ctrl.pressed_alone = false;
            self.last_ctrl_tap = None;
        } else if is_ctrl_vk(vk_code) {
            self.ctrl
                .on_down((mods & (MOD_SHIFT | MOD_ALT | MOD_WIN)) == 0);
            self.rshift.pressed_alone = false;
        } else {
            self.rshift.pressed_alone = false;
            self.ctrl.pressed_alone = false;
            self.last_ctrl_tap = None;
        }
    }

    /// Records a key-up event; returns `true` when the active trigger fires.
    pub fn on_key_up(
        &mut self,
        trigger: LayoutSwitchTrigger,
        vk_code: u32,
        now: Instant,
        double_window: Duration,
    ) -> bool {
        if vk_code == u32::from(VK_RSHIFT.0) {
            let clean = self.rshift.take_clean_up();
            return trigger == LayoutSwitchTrigger::RightShiftTap && clean;
        }
        if is_ctrl_vk(vk_code) {
            let clean = self.ctrl.take_clean_up();
            if !clean || trigger != LayoutSwitchTrigger::DoubleCtrlTap {
                self.last_ctrl_tap = None;
                return false;
            }
            let is_double = self
                .last_ctrl_tap
                .is_some_and(|prev| now.saturating_duration_since(prev) <= double_window);
            self.last_ctrl_tap = if is_double { None } else { Some(now) };
            return is_double;
        }
        false
    }
}

/// Tracks clean Shift taps (pressed and released without another key in between).
#[derive(Debug, Default)]
pub struct ShiftTapDetector {
    shift_down: bool,
    pressed_alone: bool,
    last_tap: Option<Instant>,
}

impl ShiftTapDetector {
    /// Records a key-down event; returns `true` if it is a Shift key.
    pub fn on_key_down(&mut self, vk_code: u32) -> bool {
        if is_shift_vk(vk_code) {
            if !self.shift_down {
                self.shift_down = true;
                self.pressed_alone = true;
            }
            true
        } else {
            self.pressed_alone = false;
            false
        }
    }

    /// Records a key-up event; returns `Some(is_double_tap)` when a clean Shift tap completes.
    pub fn on_key_up(
        &mut self,
        vk_code: u32,
        now: Instant,
        double_window: Duration,
    ) -> Option<bool> {
        if !is_shift_vk(vk_code) {
            return None;
        }
        self.shift_down = false;
        if !self.pressed_alone {
            return None;
        }
        self.pressed_alone = false;
        let is_double = self
            .last_tap
            .is_some_and(|prev| now.saturating_duration_since(prev) <= double_window);
        self.last_tap = if is_double { None } else { Some(now) };
        Some(is_double)
    }
}

/// Tracks `Space + Backspace` chord state (`VK_SPACE` held while `VK_BACK` is pressed).
#[derive(Debug, Default)]
pub struct SpaceBackspaceDetector {
    space_held: bool,
}

impl SpaceBackspaceDetector {
    /// Returns `true` if `space_held` is currently active.
    #[must_use]
    pub const fn is_space_held(&self) -> bool {
        self.space_held
    }

    /// Clears `space_held` (e.g., on focus/hotkey/modifier reset).
    pub const fn reset(&mut self) {
        self.space_held = false;
    }

    /// Records a key-down event; returns `true` when `Space + Backspace` triggers and `VK_BACK` should be swallowed.
    pub const fn on_key_down(&mut self, vk_code: u32, mods: u32, enabled: bool) -> bool {
        if (mods & (MOD_CONTROL | MOD_ALT | MOD_WIN)) != 0 {
            self.space_held = false;
            return false;
        }
        if vk_code == VK_SPACE.0 as u32 {
            self.space_held = true;
            return false;
        }
        if vk_code == VK_BACK.0 as u32 {
            return enabled && self.space_held;
        }
        if vk_code == VK_TAB.0 as u32
            || vk_code == VK_ESCAPE.0 as u32
            || vk_code == VK_LWIN.0 as u32
            || vk_code == VK_RWIN.0 as u32
        {
            self.space_held = false;
        }
        false
    }

    /// Records a key-up event, clearing `space_held` when `Space` or command modifiers are released.
    pub const fn on_key_up(&mut self, vk_code: u32) {
        if vk_code == VK_SPACE.0 as u32 || is_command_modifier_vk(vk_code) {
            self.space_held = false;
        }
    }
}

const fn is_command_modifier_vk(vk_code: u32) -> bool {
    vk_code == VK_CONTROL.0 as u32
        || vk_code == VK_LCONTROL.0 as u32
        || vk_code == VK_RCONTROL.0 as u32
        || vk_code == VK_MENU.0 as u32
        || vk_code == VK_LMENU.0 as u32
        || vk_code == VK_RMENU.0 as u32
        || vk_code == VK_LWIN.0 as u32
        || vk_code == VK_RWIN.0 as u32
}

/// Returns `true` if `vk_code` is any Shift virtual key.
#[must_use]
pub const fn is_shift_vk(vk_code: u32) -> bool {
    vk_code == VK_SHIFT.0 as u32 || vk_code == VK_LSHIFT.0 as u32 || vk_code == VK_RSHIFT.0 as u32
}

/// Returns `true` if `vk_code` is any Control virtual key.
#[must_use]
pub const fn is_ctrl_vk(vk_code: u32) -> bool {
    vk_code == VK_CONTROL.0 as u32
        || vk_code == VK_LCONTROL.0 as u32
        || vk_code == VK_RCONTROL.0 as u32
}

/// Returns `true` when `(vk_code, modifiers)` matches an enabled `binding`.
#[must_use]
pub const fn matches_hotkey(binding: &HotkeyBinding, vk_code: u32, modifiers: u32) -> bool {
    binding.is_enabled() && binding.vk_code == vk_code && binding.modifiers == modifiers
}

/// Returns `true` when `(vk_code, modifiers)` matches any registered binding in `hotkeys`.
#[must_use]
pub fn matches_any_hotkey(hotkeys: &HotkeySet, vk_code: u32, modifiers: u32) -> bool {
    [
        hotkeys.last_word.as_ref(),
        hotkeys.selection.as_ref(),
        hotkeys.toggle_pause.as_ref(),
        hotkeys.switch_layout.as_ref(),
        hotkeys.undo_last.as_ref(),
        hotkeys.paste_fix.as_ref(),
        hotkeys.case_cycle.as_ref(),
        hotkeys.command_palette.as_ref(),
    ]
    .into_iter()
    .flatten()
    .any(|binding| matches_hotkey(binding, vk_code, modifiers))
}

/// Returns `true` when `Shift + Backspace` should swallow `VK_BACK` and convert the last word.
#[must_use]
pub const fn should_trigger_shift_backspace(vk_code: u32, mods: u32, enabled: bool) -> bool {
    enabled && vk_code == VK_BACK.0 as u32 && mods == MOD_SHIFT
}

#[derive(Default)]
pub struct HookShared {
    pub hotkeys: Mutex<HotkeySet>,
    pub sender: Mutex<Option<mpsc::Sender<HookEvent>>>,
    pub space_backspace_enabled: AtomicBool,
    pub shift_backspace_enabled: AtomicBool,
    pub layout_switch_trigger: AtomicU8,
    shift_tap: Mutex<ShiftTapDetector>,
    space_backspace: Mutex<SpaceBackspaceDetector>,
    layout_trigger: Mutex<LayoutTriggerDetector>,
}

impl HookShared {
    #[must_use]
    pub fn new(hotkeys: HotkeySet, sender: Option<mpsc::Sender<HookEvent>>) -> Self {
        Self {
            hotkeys: Mutex::new(hotkeys),
            sender: Mutex::new(sender),
            space_backspace_enabled: AtomicBool::new(true),
            shift_backspace_enabled: AtomicBool::new(true),
            layout_switch_trigger: AtomicU8::new(trigger_to_u8(LayoutSwitchTrigger::None)),
            shift_tap: Mutex::new(ShiftTapDetector::default()),
            space_backspace: Mutex::new(SpaceBackspaceDetector::default()),
            layout_trigger: Mutex::new(LayoutTriggerDetector::default()),
        }
    }

    fn emit(&self, event: HookEvent) {
        let Ok(guard) = self.sender.try_lock() else {
            return;
        };
        if let Some(tx) = guard.as_ref() {
            let _ = tx.send(event);
        }
    }
}

static ACTIVE_HOOK: Mutex<Option<Arc<HookShared>>> = Mutex::new(None);

/// Running hook thread handle for clean `WM_QUIT` shutdown.
#[derive(Debug)]
pub struct HookThread {
    thread_id: u32,
    alive: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl HookThread {
    /// Spawns the dedicated message-loop thread and installs `WH_KEYBOARD_LL`.
    pub fn start(shared: Arc<HookShared>) -> Result<Self> {
        {
            let mut active = ACTIVE_HOOK
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            *active = Some(shared);
        }

        let alive = Arc::new(AtomicBool::new(false));
        let thread_alive = Arc::clone(&alive);
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<u32>>(1);
        let join = thread::Builder::new()
            .name(String::from("truelang-kbd-hook"))
            .spawn(move || hook_thread_main(&ready_tx, &thread_alive))
            .context("failed to spawn keyboard hook thread")?;

        match ready_rx.recv() {
            Ok(Ok(thread_id)) => Ok(Self {
                thread_id,
                alive,
                join: Some(join),
            }),
            Ok(Err(err)) => {
                let _ = join.join();
                *ACTIVE_HOOK
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
                Err(err)
            }
            Err(_) => {
                let _ = join.join();
                *ACTIVE_HOOK
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
                bail!("keyboard hook thread exited before reporting readiness")
            }
        }
    }

    /// Returns `true` while the hook message-loop thread is still running.
    #[must_use]
    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Relaxed)
    }

    /// Signals `WM_QUIT` to the hook thread and waits for it to exit.
    pub fn stop(&mut self) {
        if let Some(join) = self.join.take() {
            // SAFETY: `self.thread_id` is the Win32 thread ID running `GetMessageW`.
            let _ = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
            let _ = join.join();
        }
        self.alive.store(false, Ordering::Relaxed);
        *ACTIVE_HOOK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    }
}

impl Drop for HookThread {
    fn drop(&mut self) {
        self.stop();
    }
}

fn hook_thread_main(ready_tx: &mpsc::SyncSender<Result<u32>>, alive: &AtomicBool) {
    // SAFETY: `GetCurrentThreadId` has no preconditions.
    let tid = unsafe { GetCurrentThreadId() };

    // SAFETY: `ll_keyboard_proc` has the exact `HOOKPROC` signature and `dwThreadId = 0` installs globally.
    let hook = match unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), None, 0) } {
        Ok(hhook) => {
            alive.store(true, Ordering::Relaxed);
            let _ = ready_tx.send(Ok(tid));
            hhook
        }
        Err(err) => {
            let _ = ready_tx.send(Err(
                anyhow::Error::from(err).context("SetWindowsHookExW failed")
            ));
            return;
        }
    };

    let mut msg = MSG::default();
    // SAFETY: `msg` is a valid out-pointer; `GetMessageW` blocks until a message or `WM_QUIT`.
    while unsafe { GetMessageW(&raw mut msg, None, 0, 0) }.0 > 0 {
        // SAFETY: `msg` was initialized by `GetMessageW`.
        unsafe {
            let _ = TranslateMessage(&raw const msg);
            DispatchMessageW(&raw const msg);
        }
    }

    alive.store(false, Ordering::Relaxed);
    // SAFETY: `hook` was returned by `SetWindowsHookExW` and has not been unhooked yet.
    let _ = unsafe { UnhookWindowsHookEx(hook) };
}

fn is_vk_down(vk: i32) -> bool {
    // SAFETY: `GetAsyncKeyState` accepts any virtual key code.
    (unsafe { GetAsyncKeyState(vk) }.cast_unsigned() & 0x8000) != 0
}

fn current_modifiers() -> u32 {
    let mut mask = 0;
    if is_vk_down(i32::from(VK_MENU.0)) {
        mask |= MOD_ALT;
    }
    if is_vk_down(i32::from(VK_CONTROL.0)) {
        mask |= MOD_CONTROL;
    }
    if is_vk_down(i32::from(VK_SHIFT.0)) {
        mask |= MOD_SHIFT;
    }
    if is_vk_down(i32::from(VK_LWIN.0)) || is_vk_down(i32::from(VK_RWIN.0)) {
        mask |= MOD_WIN;
    }
    mask
}

fn translate_vk_to_char(vk_code: u32, scan_code: u32, shift_down: bool) -> Option<char> {
    let mut state = [0u8; 256];
    if shift_down {
        state[usize::from(VK_SHIFT.0)] = 0x80;
    }
    // SAFETY: `GetKeyState` is safe for any virtual key code.
    if (unsafe { GetKeyState(i32::from(VK_CAPITAL.0)) } & 0x0001) != 0 {
        state[usize::from(VK_CAPITAL.0)] = 0x01;
    }

    // SAFETY: `GetForegroundWindow` and `GetWindowThreadProcessId` are safe to query.
    let hwnd = unsafe { GetForegroundWindow() };
    let tid = if hwnd.is_invalid() || hwnd.0.is_null() {
        0
    } else {
        // SAFETY: `hwnd` is non-null.
        unsafe { GetWindowThreadProcessId(hwnd, None) }
    };
    // SAFETY: `GetKeyboardLayout` accepts `0` or a valid thread ID.
    let hkl = unsafe { GetKeyboardLayout(tid) };

    let mut buf = [0u16; 8];
    // Flag `0x4` (Win10 1607+) avoids mutating the active keyboard dead-key state.
    // SAFETY: `state` is 256 bytes and `buf` is a writable UTF-16 buffer.
    let count = unsafe { ToUnicodeEx(vk_code, scan_code, &state, &mut buf, 0x4, Some(hkl)) };
    if count == 1 {
        char::from_u32(u32::from(buf[0]))
    } else {
        None
    }
}

fn handle_key_down(
    shared: &HookShared,
    kbd: &KBDLLHOOKSTRUCT,
    trigger: LayoutSwitchTrigger,
) -> bool {
    let mods = current_modifiers();
    if should_swallow_capslock_trigger(trigger, kbd.vkCode, mods) {
        if let Ok(mut sb) = shared.space_backspace.try_lock() {
            sb.reset();
        }
        if let Ok(mut lt) = shared.layout_trigger.try_lock() {
            lt.reset();
        }
        shared.emit(HookEvent::LayoutTrigger);
        return true;
    }

    if let Ok(mut lt) = shared.layout_trigger.try_lock() {
        lt.on_key_down(kbd.vkCode, mods);
    }

    let is_shift = shared
        .shift_tap
        .try_lock()
        .is_ok_and(|mut st| st.on_key_down(kbd.vkCode));
    if is_shift {
        return false;
    }

    let matched_hotkey = shared
        .hotkeys
        .try_lock()
        .is_ok_and(|hk| matches_any_hotkey(&hk, kbd.vkCode, mods));
    if matched_hotkey {
        if let Ok(mut sb) = shared.space_backspace.try_lock() {
            sb.reset();
        }
        if let Ok(mut lt) = shared.layout_trigger.try_lock() {
            lt.reset();
        }
        shared.emit(HookEvent::HotkeyPressed {
            vk_code: kbd.vkCode,
            modifiers: mods,
        });
        return true;
    }

    let space_bs_enabled = shared.space_backspace_enabled.load(Ordering::Relaxed);
    let trigger_space_bs = shared
        .space_backspace
        .try_lock()
        .is_ok_and(|mut sb| sb.on_key_down(kbd.vkCode, mods, space_bs_enabled));
    if trigger_space_bs {
        shared.emit(HookEvent::SpaceBackspace);
        return true;
    }

    let shift_bs_enabled = shared.shift_backspace_enabled.load(Ordering::Relaxed);
    if should_trigger_shift_backspace(kbd.vkCode, mods, shift_bs_enabled) {
        if let Ok(mut sb) = shared.space_backspace.try_lock() {
            sb.reset();
        }
        shared.emit(HookEvent::ShiftBackspace);
        return true;
    }

    let shift_down = (mods & MOD_SHIFT) != 0;
    let has_command_mod = (mods & (MOD_CONTROL | MOD_ALT | MOD_WIN)) != 0;
    let ch = if has_command_mod {
        None
    } else {
        translate_vk_to_char(kbd.vkCode, kbd.scanCode, shift_down)
    };
    shared.emit(HookEvent::KeyDown {
        vk_code: kbd.vkCode,
        ch,
        shift_down,
    });
    false
}

fn handle_key_up(shared: &HookShared, vk_code: u32, trigger: LayoutSwitchTrigger) {
    if let Ok(mut sb) = shared.space_backspace.try_lock() {
        sb.on_key_up(vk_code);
    }
    let now = Instant::now();
    let layout_triggered = shared
        .layout_trigger
        .try_lock()
        .is_ok_and(|mut lt| lt.on_key_up(trigger, vk_code, now, Duration::from_millis(350)));
    if layout_triggered {
        shared.emit(HookEvent::LayoutTrigger);
    }
    let tapped = shared
        .shift_tap
        .try_lock()
        .ok()
        .and_then(|mut st| st.on_key_up(vk_code, now, Duration::from_millis(350)));
    if tapped.is_some()
        && !(trigger == LayoutSwitchTrigger::RightShiftTap && vk_code == u32::from(VK_RSHIFT.0))
    {
        shared.emit(HookEvent::ShiftTap);
    }
}

unsafe extern "system" fn ll_keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code < 0 {
        // SAFETY: Forwarding negative hook codes to `CallNextHookEx` is required by Win32.
        return unsafe { CallNextHookEx(None, code, wparam, lparam) };
    }

    // SAFETY: When `code >= 0` in `WH_KEYBOARD_LL`, `lparam` points to a valid `KBDLLHOOKSTRUCT`.
    let kbd = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };

    // Ignore events injected by `SendInput` (e.g. our own text replacements).
    if (kbd.flags.0 & LLKHF_INJECTED.0) != 0 {
        // SAFETY: Forwarding untouched event to the next hook.
        return unsafe { CallNextHookEx(None, code, wparam, lparam) };
    }

    // Use `try_lock` throughout `ll_keyboard_proc` so the low-level hook NEVER blocks
    // (blocking past Windows' `LowLevelHooksTimeout` silently unhooks `WH_KEYBOARD_LL`)
    // and NEVER panics across the `extern "system"` FFI boundary.
    let shared = ACTIVE_HOOK.try_lock().ok().and_then(|guard| guard.clone());

    if let Some(shared) = shared {
        let msg = u32::try_from(wparam.0).unwrap_or(0);
        let trigger = trigger_from_u8(shared.layout_switch_trigger.load(Ordering::Relaxed));
        if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
            if handle_key_down(&shared, kbd, trigger) {
                return LRESULT(1);
            }
        } else if msg == WM_KEYUP || msg == WM_SYSKEYUP {
            handle_key_up(&shared, kbd.vkCode, trigger);
        }
    }

    // SAFETY: Passing hook event to the next hook in the chain.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkey_matching_checks_vk_and_modifiers() {
        let binding = HotkeyBinding {
            modifiers: MOD_ALT | MOD_SHIFT,
            vk_code: 0x52,
            display: String::from("Alt+Shift+R"),
        };
        assert!(matches_hotkey(&binding, 0x52, MOD_ALT | MOD_SHIFT));
        assert!(!matches_hotkey(&binding, 0x52, MOD_CONTROL | MOD_SHIFT));
        assert!(!matches_hotkey(&binding, 0x53, MOD_ALT | MOD_SHIFT));
    }

    #[test]
    fn hotkey_matching_supports_pause_shift_pause_space_and_ctrl_alt_p() {
        let pause = HotkeyBinding {
            modifiers: 0,
            vk_code: 0x13,
            display: String::from("Pause"),
        };
        let shift_pause = HotkeyBinding {
            modifiers: MOD_SHIFT,
            vk_code: 0x13,
            display: String::from("Shift+Pause"),
        };
        let ctrl_shift_space = HotkeyBinding {
            modifiers: MOD_CONTROL | MOD_SHIFT,
            vk_code: 0x20,
            display: String::from("Ctrl+Shift+Space"),
        };
        let ctrl_alt_p = HotkeyBinding {
            modifiers: MOD_CONTROL | MOD_ALT,
            vk_code: 0x50,
            display: String::from("Ctrl+Alt+P"),
        };

        assert!(matches_hotkey(&pause, 0x13, 0));
        assert!(!matches_hotkey(&pause, 0x13, MOD_SHIFT));

        assert!(matches_hotkey(&shift_pause, 0x13, MOD_SHIFT));
        assert!(!matches_hotkey(&shift_pause, 0x13, 0));

        assert!(matches_hotkey(
            &ctrl_shift_space,
            0x20,
            MOD_CONTROL | MOD_SHIFT
        ));
        assert!(!matches_hotkey(&ctrl_shift_space, 0x20, MOD_CONTROL));

        assert!(matches_hotkey(&ctrl_alt_p, 0x50, MOD_CONTROL | MOD_ALT));
        assert!(!matches_hotkey(&ctrl_alt_p, 0x50, MOD_ALT | MOD_SHIFT));
    }

    #[test]
    fn paste_fix_hotkey_matches_ctrl_shift_v() {
        let hotkeys = HotkeySet {
            paste_fix: Some(HotkeyBinding {
                modifiers: MOD_CONTROL | MOD_SHIFT,
                vk_code: 0x56,
                display: String::from("Ctrl+Shift+V"),
            }),
            ..HotkeySet::default()
        };

        assert!(matches_any_hotkey(&hotkeys, 0x56, MOD_CONTROL | MOD_SHIFT));
        assert!(!matches_any_hotkey(&hotkeys, 0x56, MOD_CONTROL));
        assert!(!matches_any_hotkey(&hotkeys, 0x43, MOD_CONTROL | MOD_SHIFT));
    }

    #[test]
    fn shift_tap_detector_distinguishes_clean_tap_from_chord() {
        let mut detector = ShiftTapDetector::default();
        let t0 = Instant::now();
        let win = Duration::from_millis(350);

        // Clean first Shift tap -> Some(false)
        assert!(detector.on_key_down(u32::from(VK_LSHIFT.0)));
        assert_eq!(
            detector.on_key_up(u32::from(VK_LSHIFT.0), t0, win),
            Some(false)
        );

        // Second Shift tap within window -> Some(true)
        assert!(detector.on_key_down(u32::from(VK_RSHIFT.0)));
        assert_eq!(
            detector.on_key_up(u32::from(VK_RSHIFT.0), t0 + Duration::from_millis(120), win),
            Some(true)
        );

        // Shift + 'A' chord -> None
        assert!(detector.on_key_down(u32::from(VK_LSHIFT.0)));
        assert!(!detector.on_key_down(0x41));
        assert_eq!(
            detector.on_key_up(u32::from(VK_LSHIFT.0), t0 + Duration::from_millis(200), win),
            None
        );
    }

    #[test]
    fn space_backspace_detector_tracks_chord_and_release_state_machine() {
        let mut detector = SpaceBackspaceDetector::default();
        let vk_space = u32::from(VK_SPACE.0);
        let vk_back = u32::from(VK_BACK.0);

        // Space held + Backspace -> triggers chord.
        assert!(!detector.on_key_down(vk_space, 0, true));
        assert!(detector.is_space_held());
        assert!(detector.on_key_down(vk_back, 0, true));

        // Releasing Space clears space_held; subsequent Backspace must NOT trigger.
        detector.on_key_up(vk_space);
        assert!(!detector.is_space_held());
        assert!(!detector.on_key_down(vk_back, 0, true));

        // Disabled setting never triggers chord even while Space is held.
        assert!(!detector.on_key_down(vk_space, 0, false));
        assert!(detector.is_space_held());
        assert!(!detector.on_key_down(vk_back, 0, false));
        detector.on_key_up(vk_space);

        // Modifier / focus reset clears space_held.
        assert!(!detector.on_key_down(vk_space, 0, true));
        assert!(detector.is_space_held());
        assert!(!detector.on_key_down(u32::from(VK_TAB.0), 0, true));
        assert!(!detector.is_space_held());
        assert!(!detector.on_key_down(vk_back, 0, true));

        // Command modifier held with Space clears space_held.
        assert!(!detector.on_key_down(vk_space, MOD_CONTROL, true));
        assert!(!detector.is_space_held());
        assert!(!detector.on_key_down(vk_back, 0, true));
    }

    #[test]
    fn shift_backspace_trigger_requires_shift_only_and_enabled() {
        let vk_back = u32::from(VK_BACK.0);

        // Shift + Backspace when enabled -> triggers.
        assert!(should_trigger_shift_backspace(vk_back, MOD_SHIFT, true));

        // Disabled -> never triggers.
        assert!(!should_trigger_shift_backspace(vk_back, MOD_SHIFT, false));

        // Extra modifiers (Ctrl, Alt, Win) -> must NOT trigger.
        assert!(!should_trigger_shift_backspace(
            vk_back,
            MOD_SHIFT | MOD_CONTROL,
            true
        ));
        assert!(!should_trigger_shift_backspace(
            vk_back,
            MOD_SHIFT | MOD_ALT,
            true
        ));
        assert!(!should_trigger_shift_backspace(
            vk_back,
            MOD_SHIFT | MOD_WIN,
            true
        ));

        // Plain Backspace or other key with Shift -> must NOT trigger.
        assert!(!should_trigger_shift_backspace(vk_back, 0, true));
        assert!(!should_trigger_shift_backspace(0x41, MOD_SHIFT, true));
    }

    #[test]
    fn hook_shared_emit_does_not_block_when_sender_locked() {
        let (tx, rx) = mpsc::channel();
        let shared = HookShared::new(HotkeySet::default(), Some(tx));

        // Hold sender lock on current thread; emit must return immediately without blocking/panicking.
        let guard = shared.sender.lock().expect("lock sender");
        shared.emit(HookEvent::ShiftTap);
        drop(guard);

        assert!(rx.try_recv().is_err());

        // Once unlocked, emit delivers normally.
        shared.emit(HookEvent::ShiftTap);
        assert_eq!(rx.try_recv(), Ok(HookEvent::ShiftTap));
    }

    #[test]
    fn capslock_tap_swallows_only_unmodified_capslock_when_enabled() {
        let vk_caps = u32::from(VK_CAPITAL.0);
        assert!(should_swallow_capslock_trigger(
            LayoutSwitchTrigger::CapsLockTap,
            vk_caps,
            0
        ));
        // Shift+CapsLock lets Windows toggle CapsLock normally.
        assert!(!should_swallow_capslock_trigger(
            LayoutSwitchTrigger::CapsLockTap,
            vk_caps,
            MOD_SHIFT
        ));
        assert!(!should_swallow_capslock_trigger(
            LayoutSwitchTrigger::CapsLockTap,
            0x41,
            0
        ));
        assert!(!should_swallow_capslock_trigger(
            LayoutSwitchTrigger::None,
            vk_caps,
            0
        ));
    }

    #[test]
    fn right_shift_tap_triggers_on_clean_tap_and_ignores_chords_and_left_shift() {
        let mut detector = LayoutTriggerDetector::default();
        let t0 = Instant::now();
        let win = Duration::from_millis(350);
        let right_shift_vk = u32::from(VK_RSHIFT.0);
        let left_shift_vk = u32::from(VK_LSHIFT.0);

        // Clean RightShift tap -> triggers.
        detector.on_key_down(right_shift_vk, 0);
        assert!(detector.on_key_up(LayoutSwitchTrigger::RightShiftTap, right_shift_vk, t0, win));

        // LeftShift tap -> does NOT trigger.
        detector.on_key_down(left_shift_vk, 0);
        assert!(!detector.on_key_up(LayoutSwitchTrigger::RightShiftTap, left_shift_vk, t0, win));

        // RightShift + 'A' chord -> does NOT trigger.
        detector.on_key_down(right_shift_vk, 0);
        detector.on_key_down(0x41, MOD_SHIFT);
        assert!(!detector.on_key_up(LayoutSwitchTrigger::RightShiftTap, right_shift_vk, t0, win));

        // Disabled trigger -> does NOT trigger.
        detector.on_key_down(right_shift_vk, 0);
        assert!(!detector.on_key_up(LayoutSwitchTrigger::None, right_shift_vk, t0, win));
    }

    #[test]
    fn double_ctrl_tap_triggers_within_350ms_and_resets_on_other_keys() {
        let mut detector = LayoutTriggerDetector::default();
        let t0 = Instant::now();
        let win = Duration::from_millis(350);
        let left_ctrl_vk = u32::from(VK_LCONTROL.0);
        let right_ctrl_vk = u32::from(VK_RCONTROL.0);

        // First Ctrl tap -> false, second within 350ms -> true.
        detector.on_key_down(left_ctrl_vk, 0);
        assert!(!detector.on_key_up(LayoutSwitchTrigger::DoubleCtrlTap, left_ctrl_vk, t0, win));
        detector.on_key_down(right_ctrl_vk, 0);
        assert!(detector.on_key_up(
            LayoutSwitchTrigger::DoubleCtrlTap,
            right_ctrl_vk,
            t0 + Duration::from_millis(180),
            win
        ));

        // Another key pressed between two Ctrl taps invalidates the sequence.
        detector.on_key_down(left_ctrl_vk, 0);
        assert!(!detector.on_key_up(
            LayoutSwitchTrigger::DoubleCtrlTap,
            left_ctrl_vk,
            t0 + Duration::from_millis(300),
            win
        ));
        detector.on_key_down(0x41, 0);
        detector.on_key_down(left_ctrl_vk, 0);
        assert!(!detector.on_key_up(
            LayoutSwitchTrigger::DoubleCtrlTap,
            left_ctrl_vk,
            t0 + Duration::from_millis(400),
            win
        ));

        // Outside 350ms window -> false.
        detector.on_key_down(left_ctrl_vk, 0);
        assert!(!detector.on_key_up(
            LayoutSwitchTrigger::DoubleCtrlTap,
            left_ctrl_vk,
            t0 + Duration::from_millis(900),
            win
        ));
    }

    #[test]
    fn disabled_hotkey_with_vk_zero_never_matches() {
        let disabled = HotkeyBinding::disabled();
        assert_eq!(disabled.vk_code, 0);
        assert!(!matches_hotkey(&disabled, 0, 0));

        let hotkeys = HotkeySet {
            case_cycle: Some(HotkeyBinding::disabled()),
            command_palette: Some(HotkeyBinding::disabled()),
            ..HotkeySet::default()
        };
        assert!(!matches_any_hotkey(&hotkeys, 0, 0));
    }

    #[test]
    fn extra_hotkeys_case_cycle_and_command_palette_match_when_enabled() {
        let hotkeys = HotkeySet {
            case_cycle: Some(HotkeyBinding {
                modifiers: MOD_CONTROL | MOD_SHIFT,
                vk_code: 0x4B,
                display: String::from("Ctrl+Shift+K"),
            }),
            command_palette: Some(HotkeyBinding {
                modifiers: MOD_CONTROL | MOD_ALT,
                vk_code: 0x20,
                display: String::from("Ctrl+Alt+Space"),
            }),
            ..HotkeySet::default()
        };
        assert!(matches_any_hotkey(&hotkeys, 0x4B, MOD_CONTROL | MOD_SHIFT));
        assert!(matches_any_hotkey(&hotkeys, 0x20, MOD_CONTROL | MOD_ALT));
        assert!(!matches_any_hotkey(&hotkeys, 0x4B, MOD_CONTROL));
    }
}
