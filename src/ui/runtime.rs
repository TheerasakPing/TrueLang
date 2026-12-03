//! Background runtime loop wiring `Win32Platform` hook/tray events to `TrueLangEngine` and `JsonStorage`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use chrono::Utc;

use crate::engine::{
    LayoutEngine, SwitchDecision, TrueLangEngine, expand_snippet_variables, is_sensitive_context,
};
use crate::models::{
    AppAction, Config, CorrectionEvent, CorrectionSource, DictionaryEntry, DictionaryKind,
    LayoutId, Stats,
};
use crate::platform::{HookEvent, PlatformAdapter, TrayCommand, Win32Platform};
use crate::storage::{JsonStorage, StorageBackend};

/// Shared state synchronized between the GPUI view and the background hook/tray runtime thread.
#[derive(Debug)]
#[allow(clippy::struct_excessive_bools)]
pub struct SharedRuntimeState {
    pub config: Config,
    pub stats: Stats,
    pub active_layout: LayoutId,
    pub engine_paused: bool,
    pub foreground_process: Option<String>,
    pub dirty_ui: bool,
    pub quit_requested: bool,
    pub focus_window_requested: bool,
    pub command_palette_requested: bool,
}

impl SharedRuntimeState {
    /// Creates a new [`SharedRuntimeState`] from initial configuration and stats.
    #[must_use]
    pub const fn new(config: Config, stats: Stats) -> Self {
        Self {
            config,
            stats,
            active_layout: LayoutId::EnUs,
            engine_paused: false,
            foreground_process: None,
            dirty_ui: false,
            quit_requested: false,
            focus_window_requested: false,
            command_palette_requested: false,
        }
    }
}

/// Owns the background runtime thread and cleanly tears down Win32 hook & tray on drop.
pub struct RuntimeHandle {
    pub shared: Arc<Mutex<SharedRuntimeState>>,
    pub platform: Arc<Win32Platform>,
    stop_flag: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    flusher: Option<JoinHandle<()>>,
}

impl RuntimeHandle {
    /// Installs the Win32 keyboard hook, hotkeys, and tray icon, then starts the event loop.
    #[must_use]
    pub fn start(config: Config, stats: Stats, storage: JsonStorage) -> Self {
        // Pre-warm embedded EN/TH lexicons before the first keystroke arrives.
        let _ = crate::engine::lexicon::counts();

        let platform = Arc::new(Win32Platform::new());
        platform.set_space_backspace_enabled(config.smart_rules.space_backspace_convert);
        platform.set_shift_backspace_enabled(config.smart_rules.shift_backspace_convert);
        platform.set_layout_switch_trigger(config.smart_rules.layout_switch_trigger);
        let _ = platform.register_hotkeys(
            &config.hotkey_last_word,
            &config.hotkey_selection,
            &config.hotkey_toggle_pause,
            &config.hotkey_switch_layout,
            &config.hotkey_undo_last,
        );
        platform.set_paste_fix_hotkey(&config.hotkey_paste_fix);
        platform.set_extra_hotkeys(&config.hotkey_case_cycle, &config.hotkey_command_palette);
        let hook_rx = platform.subscribe_events();
        let _ = platform.install_keyboard_hook();
        let tray_rx = platform.install_tray().ok();
        platform.update_tray_indicator(LayoutId::EnUs, false);

        let shared = Arc::new(Mutex::new(SharedRuntimeState::new(config, stats)));
        let stop_flag = Arc::new(AtomicBool::new(false));
        let (stats_tx, stats_rx) = mpsc::channel::<Stats>();

        let flusher_storage = storage.clone();
        let flusher = thread::Builder::new()
            .name(String::from("truelang-stats-flusher"))
            .spawn(move || {
                run_stats_flusher(&flusher_storage, &stats_rx, Duration::from_millis(500));
            })
            .ok();

        let thread_shared = Arc::clone(&shared);
        let thread_platform = Arc::clone(&platform);
        let thread_stop = Arc::clone(&stop_flag);

        let worker = thread::Builder::new()
            .name(String::from("truelang-runtime"))
            .spawn(move || {
                run_loop(
                    &thread_shared,
                    thread_platform.as_ref(),
                    &storage,
                    &hook_rx,
                    tray_rx.as_ref(),
                    Some(stats_tx),
                    &thread_stop,
                );
            })
            .ok();

        Self {
            shared,
            platform,
            stop_flag,
            worker,
            flusher,
        }
    }
}

impl Drop for RuntimeHandle {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
        if let Some(handle) = self.flusher.take() {
            let _ = handle.join();
        }
        let _ = self.platform.uninstall_keyboard_hook();
        let _ = self.platform.uninstall_tray();
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct LastAutoCorrection {
    id: u64,
    original: String,
    converted: String,
    from_layout: LayoutId,
    trailing_boundary: Option<char>,
}

const FG_LAYOUT_CACHE_TTL: Duration = Duration::from_millis(150);

#[derive(Debug, Default)]
struct LoopContext {
    word_buf: String,
    last_word_before_space: Option<String>,
    last_process: Option<String>,
    last_window_title: Option<String>,
    sensitive_context: bool,
    last_fg_check: Option<Instant>,
    cached_layout: Option<LayoutId>,
    last_layout_check: Option<Instant>,
    after_sentence_end: bool,
    last_auto_correction: Option<LastAutoCorrection>,
    stats_tx: Option<mpsc::Sender<Stats>>,
}

fn run_stats_flusher(storage: &dyn StorageBackend, rx: &mpsc::Receiver<Stats>, debounce: Duration) {
    while let Ok(mut latest) = rx.recv() {
        let mut disconnected = false;
        loop {
            match rx.recv_timeout(debounce) {
                Ok(newer) => latest = newer,
                Err(mpsc::RecvTimeoutError::Timeout) => break,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    disconnected = true;
                    break;
                }
            }
        }
        let _ = storage.save_stats(&latest);
        if disconnected {
            break;
        }
    }
}

fn persist_stats_async(
    storage: &dyn StorageBackend,
    stats_tx: Option<&mpsc::Sender<Stats>>,
    stats: &Stats,
) {
    if let Some(tx) = stats_tx {
        let _ = tx.send(stats.clone());
    } else {
        let _ = storage.save_stats(stats);
    }
}

const HOOK_HEALTH_CHECK_INTERVAL: Duration = Duration::from_secs(2);

fn run_loop(
    shared: &Arc<Mutex<SharedRuntimeState>>,
    platform: &dyn PlatformAdapter,
    storage: &dyn StorageBackend,
    hook_rx: &mpsc::Receiver<HookEvent>,
    tray_rx: Option<&mpsc::Receiver<TrayCommand>>,
    stats_tx: Option<mpsc::Sender<Stats>>,
    stop_flag: &AtomicBool,
) {
    let _ = crate::engine::lexicon::counts();
    let engine = TrueLangEngine::new();
    let mut ctx = LoopContext {
        stats_tx,
        ..LoopContext::default()
    };
    let mut last_hook_check = Instant::now();

    while !stop_flag.load(Ordering::Relaxed) {
        if let Some(rx) = tray_rx {
            while let Ok(cmd) = rx.try_recv() {
                let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    handle_tray_command(cmd, shared, platform, storage, &mut ctx)
                }));
                if matches!(res, Ok(true)) {
                    return;
                }
            }
        }

        if last_hook_check.elapsed() >= HOOK_HEALTH_CHECK_INTERVAL {
            last_hook_check = Instant::now();
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                platform.ensure_keyboard_hook_alive();
            }));
        }

        match hook_rx.recv_timeout(Duration::from_millis(30)) {
            Ok(event) => {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    sync_foreground_process_if_needed(
                        shared,
                        platform,
                        &mut ctx,
                        should_refresh_context(&event),
                    );
                    handle_hook_event(&event, shared, platform, storage, &engine, &mut ctx);
                }));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}

fn should_refresh_context(event: &HookEvent) -> bool {
    match event {
        HookEvent::KeyDown { vk_code, ch, .. } => {
            matches!(*vk_code, 0x09 | 0x0D | 0x1B | 0x20 | 0x5B | 0x5C)
                || ch.is_some_and(char::is_whitespace)
        }
        HookEvent::ShiftTap
        | HookEvent::LayoutTrigger
        | HookEvent::SpaceBackspace
        | HookEvent::ShiftBackspace
        | HookEvent::HotkeyPressed { .. } => true,
    }
}

fn sync_foreground_process_if_needed(
    shared: &Arc<Mutex<SharedRuntimeState>>,
    platform: &dyn PlatformAdapter,
    ctx: &mut LoopContext,
    force: bool,
) {
    let now = Instant::now();
    if !force
        && ctx
            .last_fg_check
            .is_some_and(|last| now.saturating_duration_since(last) < FG_LAYOUT_CACHE_TTL)
    {
        return;
    }
    ctx.last_fg_check = Some(now);
    sync_foreground_process(shared, platform, ctx);
}

fn update_cached_layout(ctx: &mut LoopContext, layout: LayoutId) {
    ctx.cached_layout = Some(layout);
    ctx.last_layout_check = Some(Instant::now());
}

fn resolve_active_layout(
    shared: &Arc<Mutex<SharedRuntimeState>>,
    platform: &dyn PlatformAdapter,
    ctx: &mut LoopContext,
    force: bool,
) -> LayoutId {
    let now = Instant::now();
    if !force
        && let Some(cached) = ctx.cached_layout
        && ctx
            .last_layout_check
            .is_some_and(|last| now.saturating_duration_since(last) < FG_LAYOUT_CACHE_TTL)
    {
        return cached;
    }

    let layout = platform.active_layout().unwrap_or_else(|| {
        shared
            .lock()
            .expect("shared runtime mutex poisoned")
            .active_layout
    });
    ctx.cached_layout = Some(layout);
    ctx.last_layout_check = Some(now);
    let mut guard = shared.lock().expect("shared runtime mutex poisoned");
    if guard.active_layout != layout {
        guard.active_layout = layout;
    }
    layout
}

fn sync_foreground_process(
    shared: &Arc<Mutex<SharedRuntimeState>>,
    platform: &dyn PlatformAdapter,
    ctx: &mut LoopContext,
) {
    let fg = platform.foreground_window();
    let sensitive = fg
        .as_ref()
        .is_some_and(|w| is_sensitive_context(&w.process_name, &w.title));
    let (current_proc, current_title) = match fg {
        Some(w) => (Some(w.process_name), Some(w.title)),
        None => (None, None),
    };
    ctx.sensitive_context = sensitive;
    if current_proc == ctx.last_process && current_title == ctx.last_window_title {
        return;
    }

    let proc_changed = current_proc != ctx.last_process;
    ctx.last_process.clone_from(&current_proc);
    ctx.last_window_title = current_title;
    if proc_changed || sensitive {
        ctx.word_buf.clear();
        ctx.last_word_before_space = None;
        ctx.after_sentence_end = false;
        ctx.last_layout_check = None;
    }

    if !proc_changed {
        return;
    }

    let switch_info = {
        let mut guard = shared
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.foreground_process.clone_from(&current_proc);

        if !sensitive
            && let Some(proc_name) = current_proc.as_deref()
            && let Some(rule) = guard
                .config
                .app_rules
                .iter()
                .find(|r| r.enabled && r.process_name.eq_ignore_ascii_case(proc_name))
            && let AppAction::ForceLayout(layout) = rule.action
            && guard.active_layout != layout
        {
            guard.active_layout = layout;
            guard.dirty_ui = true;
            Some((
                layout,
                guard.engine_paused,
                proc_name.to_owned(),
                guard.config.show_floating_hud,
                guard.config.hud_position,
                guard.config.sound_feedback,
            ))
        } else {
            None
        }
    };

    if let Some((layout, paused, proc_name, show_hud, hud_position, play_sound)) = switch_info {
        let _ = platform.switch_layout(layout);
        platform.update_tray_indicator(layout, paused);
        if show_hud {
            platform.show_hud_at(layout.label(), &proc_name, hud_position);
        }
        if play_sound {
            platform.play_feedback_sound();
        }
        update_cached_layout(ctx, layout);
    }
}

fn handle_tray_command(
    cmd: TrayCommand,
    shared: &Arc<Mutex<SharedRuntimeState>>,
    platform: &dyn PlatformAdapter,
    storage: &dyn StorageBackend,
    ctx: &mut LoopContext,
) -> bool {
    match cmd {
        TrayCommand::OpenWindow => {
            {
                let mut guard = shared
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                guard.focus_window_requested = true;
                guard.dirty_ui = true;
            }
            // Call `show_app_window` WITHOUT holding `shared` lock so Win32 `SendMessage*`
            // can never deadlock with the GPUI UI thread calling `sync_from_runtime()`.
            let _ = platform.show_app_window();
        }
        TrayCommand::ToggleAutoSwitch => {
            let config_to_save = {
                let mut guard = shared
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                guard.config.auto_switch_enabled = !guard.config.auto_switch_enabled;
                guard.dirty_ui = true;
                guard.config.clone()
            };
            let _ = storage.save_config(&config_to_save);
        }
        TrayCommand::SwitchLayout(layout) => {
            let (config_to_save, paused, show_hud, hud_position, play_sound) = {
                let mut guard = shared
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                guard.active_layout = layout;
                let config_to_save = if layout == LayoutId::EnUs {
                    None
                } else {
                    guard.config.active_thai_layout = layout;
                    Some(guard.config.clone())
                };
                guard.dirty_ui = true;
                (
                    config_to_save,
                    guard.engine_paused,
                    guard.config.show_floating_hud,
                    guard.config.hud_position,
                    guard.config.sound_feedback,
                )
            };
            if let Some(cfg) = config_to_save {
                let _ = storage.save_config(&cfg);
            }
            let _ = platform.switch_layout(layout);
            platform.update_tray_indicator(layout, paused);
            if show_hud {
                platform.show_hud_at(layout.label(), "Switched from tray", hud_position);
            }
            if play_sound {
                platform.play_feedback_sound();
            }
            update_cached_layout(ctx, layout);
        }
        TrayCommand::Quit => {
            let mut guard = shared
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            guard.quit_requested = true;
            guard.dirty_ui = true;
            return true;
        }
    }
    false
}

fn handle_hook_event(
    event: &HookEvent,
    shared: &Arc<Mutex<SharedRuntimeState>>,
    platform: &dyn PlatformAdapter,
    storage: &dyn StorageBackend,
    engine: &TrueLangEngine,
    ctx: &mut LoopContext,
) {
    let (config, paused, active_layout, active_proc) = {
        let guard = shared.lock().expect("shared runtime mutex poisoned");
        (
            guard.config.clone(),
            guard.engine_paused,
            guard.active_layout,
            guard.foreground_process.clone(),
        )
    };

    if paused {
        if let HookEvent::HotkeyPressed { vk_code, modifiers } = event {
            if matches_hotkey(*vk_code, *modifiers, &config.hotkey_toggle_pause) {
                let mut guard = shared.lock().expect("shared runtime mutex poisoned");
                guard.engine_paused = !guard.engine_paused;
                let now_paused = guard.engine_paused;
                guard.dirty_ui = true;
                drop(guard);
                platform.update_tray_indicator(active_layout, now_paused);
            } else if matches_hotkey(*vk_code, *modifiers, &config.hotkey_command_palette) {
                trigger_command_palette(shared, platform);
            }
        }
        return;
    }

    match event {
        HookEvent::KeyDown { vk_code, ch, .. } => {
            handle_key_down(
                *vk_code,
                *ch,
                &config,
                active_layout,
                active_proc.as_deref(),
                shared,
                platform,
                storage,
                engine,
                ctx,
            );
        }
        HookEvent::ShiftTap => {
            if config.smart_rules.double_shift_toggle {
                cycle_active_layout(shared, platform, &config, ctx, "Double-Shift switch");
            }
        }
        HookEvent::LayoutTrigger => {
            cycle_active_layout(shared, platform, &config, ctx, "Layout trigger");
        }
        HookEvent::SpaceBackspace => {
            handle_space_backspace(
                &config,
                active_proc.as_deref(),
                shared,
                platform,
                storage,
                engine,
                ctx,
            );
        }
        HookEvent::ShiftBackspace => {
            handle_shift_backspace(
                &config,
                active_proc.as_deref(),
                shared,
                platform,
                storage,
                engine,
                ctx,
            );
        }
        HookEvent::HotkeyPressed { vk_code, modifiers } => {
            handle_hotkey(
                *vk_code,
                *modifiers,
                &config,
                active_layout,
                active_proc.as_deref(),
                shared,
                platform,
                storage,
                engine,
                ctx,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_key_down(
    vk_code: u32,
    ch: Option<char>,
    config: &Config,
    active_layout: LayoutId,
    active_proc: Option<&str>,
    shared: &Arc<Mutex<SharedRuntimeState>>,
    platform: &dyn PlatformAdapter,
    storage: &dyn StorageBackend,
    engine: &TrueLangEngine,
    ctx: &mut LoopContext,
) {
    const VK_BACK: u32 = 0x08;
    const VK_ESCAPE: u32 = 0x1B;
    const VK_END: u32 = 0x23;
    const VK_HOME: u32 = 0x24;
    const VK_LEFT: u32 = 0x25;
    const VK_UP: u32 = 0x26;
    const VK_RIGHT: u32 = 0x27;
    const VK_DOWN: u32 = 0x28;

    // Never intercept typing inside TrueLang's own UI or sensitive password/private contexts.
    if ctx.sensitive_context
        || active_proc.is_some_and(|proc_name| proc_name.eq_ignore_ascii_case("truelang.exe"))
    {
        ctx.word_buf.clear();
        ctx.last_word_before_space = None;
        return;
    }

    if vk_code == VK_BACK {
        ctx.last_word_before_space = None;
        ctx.word_buf.pop();
        return;
    }

    if matches!(
        vk_code,
        VK_ESCAPE | VK_END | VK_HOME | VK_LEFT | VK_UP | VK_RIGHT | VK_DOWN
    ) {
        ctx.last_word_before_space = None;
        ctx.word_buf.clear();
        return;
    }

    let Some(c) = ch else {
        ctx.last_word_before_space = None;
        ctx.word_buf.clear();
        return;
    };

    if is_word_boundary(c) {
        handle_word_boundary(
            c,
            config,
            active_proc,
            shared,
            platform,
            storage,
            engine,
            ctx,
        );
    } else if c.is_control() {
        ctx.last_word_before_space = None;
        ctx.word_buf.clear();
    } else if ctx.word_buf.chars().count() < 128 {
        ctx.last_word_before_space = None;
        ctx.word_buf.push(c);
        if config.auto_switch_enabled && config.smart_rules.instant_mid_word_switch {
            let current = resolve_active_layout(shared, platform, ctx, false);
            let decision =
                engine.evaluate_mid_word_with_config(&ctx.word_buf, current, config, active_proc);
            if matches!(decision, SwitchDecision::Convert { .. }) {
                apply_switch_decision(
                    &decision,
                    &ctx.word_buf,
                    current,
                    None,
                    active_proc,
                    ctx.sensitive_context,
                    CorrectionSource::AutoSwitch,
                    shared,
                    platform,
                    storage,
                    ctx.stats_tx.as_ref(),
                    &mut ctx.last_auto_correction,
                );
                if let SwitchDecision::Convert { target_layout, .. } = decision {
                    update_cached_layout(ctx, target_layout);
                }
                ctx.word_buf.clear();
                ctx.after_sentence_end = false;
            }
        }
    }
    let _ = active_layout;
}

#[allow(clippy::too_many_arguments)]
fn handle_word_boundary(
    c: char,
    config: &Config,
    active_proc: Option<&str>,
    shared: &Arc<Mutex<SharedRuntimeState>>,
    platform: &dyn PlatformAdapter,
    storage: &dyn StorageBackend,
    engine: &TrueLangEngine,
    ctx: &mut LoopContext,
) {
    if ctx.word_buf.is_empty() {
        ctx.last_word_before_space = None;
    } else {
        let current = resolve_active_layout(shared, platform, ctx, true);
        let decision = engine.evaluate_word_with_config(
            &ctx.word_buf,
            current,
            config,
            active_proc,
            ctx.after_sentence_end,
        );

        if matches!(decision, SwitchDecision::Keep) {
            ctx.last_word_before_space = if c == ' ' {
                Some(ctx.word_buf.clone())
            } else {
                None
            };
        } else {
            ctx.last_word_before_space = None;
            apply_switch_decision(
                &decision,
                &ctx.word_buf,
                current,
                Some(c),
                active_proc,
                ctx.sensitive_context,
                CorrectionSource::AutoSwitch,
                shared,
                platform,
                storage,
                ctx.stats_tx.as_ref(),
                &mut ctx.last_auto_correction,
            );
            if let SwitchDecision::Convert { target_layout, .. } = decision {
                update_cached_layout(ctx, target_layout);
            }
        }
        ctx.word_buf.clear();
    }
    if matches!(c, '.' | '!' | '?') {
        ctx.after_sentence_end = true;
    } else if !c.is_whitespace() {
        ctx.after_sentence_end = false;
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_space_backspace(
    config: &Config,
    active_proc: Option<&str>,
    shared: &Arc<Mutex<SharedRuntimeState>>,
    platform: &dyn PlatformAdapter,
    storage: &dyn StorageBackend,
    engine: &TrueLangEngine,
    ctx: &mut LoopContext,
) {
    if !config.smart_rules.space_backspace_convert {
        return;
    }

    let word = if !ctx.word_buf.is_empty() {
        std::mem::take(&mut ctx.word_buf)
    } else if let Some(prev) = ctx.last_word_before_space.take() {
        prev
    } else {
        return;
    };

    // + 1 deletes the Space that went down to initiate the Space + Backspace chord.
    convert_word_by_shortcut(
        &word,
        1,
        config,
        active_proc,
        shared,
        platform,
        storage,
        engine,
        ctx,
    );
}

#[allow(clippy::too_many_arguments)]
fn handle_shift_backspace(
    config: &Config,
    active_proc: Option<&str>,
    shared: &Arc<Mutex<SharedRuntimeState>>,
    platform: &dyn PlatformAdapter,
    storage: &dyn StorageBackend,
    engine: &TrueLangEngine,
    ctx: &mut LoopContext,
) {
    if !config.smart_rules.shift_backspace_convert {
        return;
    }

    let (word, extra_backspaces) = if !ctx.word_buf.is_empty() {
        (std::mem::take(&mut ctx.word_buf), 0)
    } else if let Some(prev) = ctx.last_word_before_space.take() {
        // + 1 deletes the trailing space left after `last_word_before_space`.
        (prev, 1)
    } else {
        return;
    };

    convert_word_by_shortcut(
        &word,
        extra_backspaces,
        config,
        active_proc,
        shared,
        platform,
        storage,
        engine,
        ctx,
    );
}

#[allow(clippy::too_many_arguments)]
fn convert_word_by_shortcut(
    word: &str,
    extra_backspaces: usize,
    config: &Config,
    active_proc: Option<&str>,
    shared: &Arc<Mutex<SharedRuntimeState>>,
    platform: &dyn PlatformAdapter,
    storage: &dyn StorageBackend,
    engine: &TrueLangEngine,
    ctx: &mut LoopContext,
) {
    if active_proc.is_some_and(|proc_name| proc_name.eq_ignore_ascii_case("truelang.exe")) {
        return;
    }

    let current = resolve_active_layout(shared, platform, ctx, true);
    let target = engine
        .detect_intended_layout(word, config.active_thai_layout)
        .unwrap_or(if current == LayoutId::EnUs {
            config.active_thai_layout
        } else {
            LayoutId::EnUs
        });
    let from = if target == LayoutId::EnUs {
        config.active_thai_layout
    } else {
        LayoutId::EnUs
    };
    let replacement = engine.convert(word, from, target);
    if replacement == word {
        ctx.after_sentence_end = false;
        return;
    }

    let backspaces = word.chars().count() + extra_backspaces;
    if platform.replace_text(backspaces, &replacement).is_ok() {
        if target != current {
            let _ = platform.switch_layout(target);
            platform.update_tray_indicator(target, false);
        }
        update_cached_layout(ctx, target);
        if !ctx.sensitive_context {
            let event_id = record_event(
                shared,
                storage,
                ctx.stats_tx.as_ref(),
                CorrectionSource::HotkeyLastWord,
                from,
                target,
                word.to_string(),
                replacement.clone(),
                active_proc,
            );
            ctx.last_auto_correction = Some(LastAutoCorrection {
                id: event_id,
                original: word.to_string(),
                converted: replacement.clone(),
                from_layout: from,
                trailing_boundary: None,
            });
        }
        let (show_hud, hud_position, play_sound) = {
            let guard = shared.lock().expect("shared runtime mutex poisoned");
            (
                guard.config.show_floating_hud,
                guard.config.hud_position,
                guard.config.sound_feedback,
            )
        };
        if show_hud {
            platform.show_hud_at(
                &format!("{} -> {}", from.short_code(), target.short_code()),
                &format!("{word} -> {replacement}"),
                hud_position,
            );
        }
        if play_sound {
            platform.play_feedback_sound();
        }
    }
    ctx.after_sentence_end = false;
}

fn matches_hotkey(vk_code: u32, modifiers: u32, binding: &crate::models::HotkeyBinding) -> bool {
    binding.is_enabled() && vk_code == binding.vk_code && modifiers == binding.modifiers
}

fn cycle_active_layout(
    shared: &Arc<Mutex<SharedRuntimeState>>,
    platform: &dyn PlatformAdapter,
    config: &Config,
    ctx: &mut LoopContext,
    subtitle: &str,
) {
    let current = resolve_active_layout(shared, platform, ctx, true);
    let next = if current == LayoutId::EnUs {
        config.active_thai_layout
    } else {
        LayoutId::EnUs
    };
    let _ = platform.switch_layout(next);
    update_cached_layout(ctx, next);
    platform.update_tray_indicator(next, false);
    if config.show_floating_hud {
        platform.show_hud_at(next.label(), subtitle, config.hud_position);
    }
    if config.sound_feedback {
        platform.play_feedback_sound();
    }
    let mut guard = shared.lock().expect("shared runtime mutex poisoned");
    guard.active_layout = next;
    guard.dirty_ui = true;
}

fn trigger_command_palette(
    shared: &Arc<Mutex<SharedRuntimeState>>,
    platform: &dyn PlatformAdapter,
) {
    {
        let mut guard = shared.lock().expect("shared runtime mutex poisoned");
        guard.focus_window_requested = true;
        guard.command_palette_requested = true;
        guard.dirty_ui = true;
    }
    // Call `show_app_window` WITHOUT holding `shared` lock so Win32 `SendMessage*`
    // can never deadlock with the GPUI UI thread calling `sync_from_runtime()`.
    let _ = platform.show_app_window();
}

#[allow(clippy::too_many_arguments)]
fn handle_hotkey(
    vk_code: u32,
    modifiers: u32,
    config: &Config,
    active_layout: LayoutId,
    active_proc: Option<&str>,
    shared: &Arc<Mutex<SharedRuntimeState>>,
    platform: &dyn PlatformAdapter,
    storage: &dyn StorageBackend,
    engine: &TrueLangEngine,
    ctx: &mut LoopContext,
) {
    if matches_hotkey(vk_code, modifiers, &config.hotkey_toggle_pause) {
        let now_paused = {
            let mut guard = shared.lock().expect("shared runtime mutex poisoned");
            guard.engine_paused = !guard.engine_paused;
            guard.dirty_ui = true;
            guard.engine_paused
        };
        platform.update_tray_indicator(active_layout, now_paused);
    } else if matches_hotkey(vk_code, modifiers, &config.hotkey_switch_layout) {
        cycle_active_layout(shared, platform, config, ctx, "Manual layout switch");
    } else if matches_hotkey(vk_code, modifiers, &config.hotkey_last_word) {
        if ctx.word_buf.is_empty() {
            return;
        }
        let current = resolve_active_layout(shared, platform, ctx, true);
        let target = engine
            .detect_intended_layout(&ctx.word_buf, config.active_thai_layout)
            .unwrap_or(if current == LayoutId::EnUs {
                config.active_thai_layout
            } else {
                LayoutId::EnUs
            });
        let from = if target == LayoutId::EnUs {
            config.active_thai_layout
        } else {
            LayoutId::EnUs
        };
        let replacement = engine.convert(&ctx.word_buf, from, target);
        if replacement != ctx.word_buf {
            let decision = SwitchDecision::Convert {
                target_layout: target,
                replacement,
            };
            apply_switch_decision(
                &decision,
                &ctx.word_buf,
                from,
                None,
                active_proc,
                ctx.sensitive_context,
                CorrectionSource::HotkeyLastWord,
                shared,
                platform,
                storage,
                ctx.stats_tx.as_ref(),
                &mut ctx.last_auto_correction,
            );
            update_cached_layout(ctx, target);
        }
        ctx.word_buf.clear();
        ctx.last_word_before_space = None;
    } else if matches_hotkey(vk_code, modifiers, &config.hotkey_selection) {
        handle_selection_hotkey(
            config,
            active_layout,
            active_proc,
            ctx.sensitive_context,
            shared,
            platform,
            storage,
            ctx.stats_tx.as_ref(),
            engine,
        );
    } else if matches_hotkey(vk_code, modifiers, &config.hotkey_undo_last) {
        handle_undo_last_hotkey(shared, platform, storage, ctx);
    } else if matches_hotkey(vk_code, modifiers, &config.hotkey_paste_fix) {
        handle_paste_fix_hotkey(
            config,
            active_layout,
            active_proc,
            ctx.sensitive_context,
            shared,
            platform,
            storage,
            ctx.stats_tx.as_ref(),
            engine,
        );
    } else if matches_hotkey(vk_code, modifiers, &config.hotkey_case_cycle) {
        handle_case_cycle_hotkey(config, active_layout, platform);
    } else if matches_hotkey(vk_code, modifiers, &config.hotkey_command_palette) {
        trigger_command_palette(shared, platform);
    }
}

fn handle_case_cycle_hotkey(
    config: &Config,
    active_layout: LayoutId,
    platform: &dyn PlatformAdapter,
) {
    let result = platform.paste_transformed(&mut |clipboard_text| {
        let converted = crate::engine::cycle_text_case(clipboard_text);
        if converted == clipboard_text {
            None
        } else {
            Some((converted, active_layout))
        }
    });

    if let Ok(Some((original, converted, _))) = result
        && !original.is_empty()
    {
        if config.show_floating_hud {
            platform.show_hud_at("Case", &converted, config.hud_position);
        }
        if config.sound_feedback {
            platform.play_feedback_sound();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_paste_fix_hotkey(
    config: &Config,
    active_layout: LayoutId,
    active_proc: Option<&str>,
    sensitive_context: bool,
    shared: &Arc<Mutex<SharedRuntimeState>>,
    platform: &dyn PlatformAdapter,
    storage: &dyn StorageBackend,
    stats_tx: Option<&mpsc::Sender<Stats>>,
    engine: &TrueLangEngine,
) {
    let thai = config.active_thai_layout;
    let current = platform.active_layout().unwrap_or(active_layout);
    let mut from_layout = current;

    let result = platform.paste_transformed(&mut |clipboard_text| {
        let target = engine
            .detect_intended_layout(clipboard_text, thai)
            .unwrap_or(if current == LayoutId::EnUs {
                thai
            } else {
                LayoutId::EnUs
            });
        let from = if target == LayoutId::EnUs {
            thai
        } else {
            LayoutId::EnUs
        };
        from_layout = from;
        let converted = engine.convert(clipboard_text, from, target);
        Some((converted, target))
    });

    if let Ok(Some((original, converted, target_layout))) = result
        && !original.is_empty()
    {
        if !sensitive_context {
            record_event(
                shared,
                storage,
                stats_tx,
                CorrectionSource::HotkeySelection,
                from_layout,
                target_layout,
                original,
                converted,
                active_proc,
            );
        }
        if config.show_floating_hud {
            platform.show_hud_at(
                &format!(
                    "{} -> {}",
                    from_layout.short_code(),
                    target_layout.short_code()
                ),
                "Paste & Fix",
                config.hud_position,
            );
        }
        if config.sound_feedback {
            platform.play_feedback_sound();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_selection_hotkey(
    config: &Config,
    active_layout: LayoutId,
    active_proc: Option<&str>,
    sensitive_context: bool,
    shared: &Arc<Mutex<SharedRuntimeState>>,
    platform: &dyn PlatformAdapter,
    storage: &dyn StorageBackend,
    stats_tx: Option<&mpsc::Sender<Stats>>,
    engine: &TrueLangEngine,
) {
    let thai = config.active_thai_layout;
    let current = platform.active_layout().unwrap_or(active_layout);
    let captured = std::cell::RefCell::new((String::new(), thai));

    let result = platform.replace_selection(&|selected| {
        let target =
            engine
                .detect_intended_layout(selected, thai)
                .unwrap_or(if current == LayoutId::EnUs {
                    thai
                } else {
                    LayoutId::EnUs
                });
        *captured.borrow_mut() = (selected.to_owned(), target);
        let from = if target == LayoutId::EnUs {
            thai
        } else {
            LayoutId::EnUs
        };
        engine.convert(selected, from, target)
    });

    let (captured_original, target_layout) = captured.into_inner();
    if let Ok(Some(converted)) = result
        && !captured_original.is_empty()
    {
        let from = if target_layout == LayoutId::EnUs {
            thai
        } else {
            LayoutId::EnUs
        };
        if !sensitive_context {
            record_event(
                shared,
                storage,
                stats_tx,
                CorrectionSource::HotkeySelection,
                from,
                target_layout,
                captured_original,
                converted,
                active_proc,
            );
        }
        if config.show_floating_hud {
            platform.show_hud_at(
                &format!("{} -> {}", from.short_code(), target_layout.short_code()),
                "Selection converted",
                config.hud_position,
            );
        }
        if config.sound_feedback {
            platform.play_feedback_sound();
        }
    }
}

fn handle_undo_last_hotkey(
    shared: &Arc<Mutex<SharedRuntimeState>>,
    platform: &dyn PlatformAdapter,
    storage: &dyn StorageBackend,
    ctx: &mut LoopContext,
) {
    let Some(last) = ctx.last_auto_correction.take() else {
        return;
    };

    let backspaces = last.converted.chars().count() + usize::from(last.trailing_boundary.is_some());
    let restore_text = match last.trailing_boundary {
        Some(boundary) => format!("{}{boundary}", last.original),
        None => last.original.clone(),
    };

    if platform.replace_text(backspaces, &restore_text).is_ok() {
        let _ = platform.switch_layout(last.from_layout);
        update_cached_layout(ctx, last.from_layout);
        platform.update_tray_indicator(last.from_layout, false);
        ctx.word_buf.clear();
        ctx.last_word_before_space = None;

        let (show_hud, hud_position, play_sound) = {
            let mut guard = shared.lock().expect("shared runtime mutex poisoned");
            guard.active_layout = last.from_layout;
            let _ = JsonStorage::mark_undone(&mut guard.stats, last.id);
            persist_stats_async(storage, ctx.stats_tx.as_ref(), &guard.stats);

            let trimmed = last.original.trim();
            if !trimmed.is_empty()
                && !guard
                    .config
                    .dictionary
                    .iter()
                    .any(|e| e.kind == DictionaryKind::Ignore && e.trigger == trimmed)
            {
                guard.config.dictionary.push(DictionaryEntry {
                    trigger: trimmed.to_owned(),
                    replacement: None,
                    kind: DictionaryKind::Ignore,
                    enabled: true,
                });
                let _ = storage.save_config(&guard.config);
            }
            guard.dirty_ui = true;
            (
                guard.config.show_floating_hud,
                guard.config.hud_position,
                guard.config.sound_feedback,
            )
        };

        if show_hud {
            platform.show_hud_at(
                "Undone",
                &format!("{} -> {}", last.converted, last.original),
                hud_position,
            );
        }
        if play_sound {
            platform.play_feedback_sound();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_switch_decision(
    decision: &SwitchDecision,
    original: &str,
    from_layout: LayoutId,
    trailing_boundary: Option<char>,
    active_proc: Option<&str>,
    sensitive_context: bool,
    source: CorrectionSource,
    shared: &Arc<Mutex<SharedRuntimeState>>,
    platform: &dyn PlatformAdapter,
    storage: &dyn StorageBackend,
    stats_tx: Option<&mpsc::Sender<Stats>>,
    last_auto_correction: &mut Option<LastAutoCorrection>,
) {
    let extra_backspaces = usize::from(trailing_boundary.is_some());
    match decision {
        SwitchDecision::Keep => {}
        SwitchDecision::Convert {
            target_layout,
            replacement,
        } => {
            let backspaces = original.chars().count() + extra_backspaces;
            let text_to_type = match trailing_boundary {
                Some(boundary) => format!("{replacement}{boundary}"),
                None => replacement.clone(),
            };
            if platform.replace_text(backspaces, &text_to_type).is_ok() {
                if *target_layout != from_layout {
                    let _ = platform.switch_layout(*target_layout);
                    platform.update_tray_indicator(*target_layout, false);
                }
                if !sensitive_context {
                    let event_id = record_event(
                        shared,
                        storage,
                        stats_tx,
                        source,
                        from_layout,
                        *target_layout,
                        original.to_owned(),
                        replacement.clone(),
                        active_proc,
                    );
                    if source == CorrectionSource::AutoSwitch {
                        *last_auto_correction = Some(LastAutoCorrection {
                            id: event_id,
                            original: original.to_owned(),
                            converted: replacement.clone(),
                            from_layout,
                            trailing_boundary,
                        });
                    }
                }
                let (show_hud, hud_position, play_sound) = {
                    let guard = shared.lock().expect("shared runtime mutex poisoned");
                    (
                        guard.config.show_floating_hud,
                        guard.config.hud_position,
                        guard.config.sound_feedback,
                    )
                };
                if show_hud {
                    platform.show_hud_at(
                        &format!(
                            "{} -> {}",
                            from_layout.short_code(),
                            target_layout.short_code()
                        ),
                        &format!("{original} -> {replacement}"),
                        hud_position,
                    );
                }
                if play_sound {
                    platform.play_feedback_sound();
                }
            }
        }
        SwitchDecision::ExpandSnippet { replacement } => {
            apply_expand_snippet(
                replacement,
                original,
                from_layout,
                trailing_boundary,
                extra_backspaces,
                active_proc,
                sensitive_context,
                source,
                shared,
                platform,
                storage,
                stats_tx,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_expand_snippet(
    replacement: &str,
    original: &str,
    from_layout: LayoutId,
    trailing_boundary: Option<char>,
    extra_backspaces: usize,
    active_proc: Option<&str>,
    sensitive_context: bool,
    source: CorrectionSource,
    shared: &Arc<Mutex<SharedRuntimeState>>,
    platform: &dyn PlatformAdapter,
    storage: &dyn StorageBackend,
    stats_tx: Option<&mpsc::Sender<Stats>>,
) {
    let clipboard = if replacement.contains("{clipboard}") {
        read_clipboard_text_for_snippet()
    } else {
        None
    };
    let expanded = expand_snippet_variables(replacement, clipboard.as_deref());
    let backspaces = original.chars().count() + extra_backspaces;
    let text_to_type = match trailing_boundary {
        Some(boundary) => format!("{expanded}{boundary}"),
        None => expanded.clone(),
    };
    if platform.replace_text(backspaces, &text_to_type).is_ok() {
        if !sensitive_context {
            let _ = record_event(
                shared,
                storage,
                stats_tx,
                source,
                from_layout,
                from_layout,
                original.to_owned(),
                expanded.clone(),
                active_proc,
            );
        }
        let (show_hud, hud_position, play_sound) = {
            let guard = shared.lock().expect("shared runtime mutex poisoned");
            (
                guard.config.show_floating_hud,
                guard.config.hud_position,
                guard.config.sound_feedback,
            )
        };
        if show_hud {
            platform.show_hud_at(
                "Snippet expanded",
                &format!("{original} -> {expanded}"),
                hud_position,
            );
        }
        if play_sound {
            platform.play_feedback_sound();
        }
    }
}

#[cfg(all(windows, not(test)))]
fn read_clipboard_text_for_snippet() -> Option<String> {
    use core::ffi::c_void;

    const CF_UNICODETEXT: u32 = 13;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn OpenClipboard(hwnd_new_owner: *mut c_void) -> i32;
        fn CloseClipboard() -> i32;
        fn GetClipboardData(format: u32) -> *mut c_void;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalLock(hmem: *mut c_void) -> *mut c_void;
        fn GlobalUnlock(hmem: *mut c_void) -> i32;
        fn GlobalSize(hmem: *mut c_void) -> usize;
    }

    // SAFETY: Standard Win32 clipboard read guarded by OpenClipboard/CloseClipboard.
    unsafe {
        if OpenClipboard(core::ptr::null_mut()) == 0 {
            return None;
        }
        let handle = GetClipboardData(CF_UNICODETEXT);
        if handle.is_null() {
            let _ = CloseClipboard();
            return None;
        }
        let max_u16s = GlobalSize(handle) / core::mem::size_of::<u16>();
        if max_u16s == 0 {
            let _ = CloseClipboard();
            return None;
        }
        let ptr = GlobalLock(handle);
        if ptr.is_null() {
            let _ = CloseClipboard();
            return None;
        }
        let slice = core::slice::from_raw_parts(ptr.cast::<u16>(), max_u16s);
        let nul_pos = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
        let text = (nul_pos > 0).then(|| String::from_utf16_lossy(&slice[..nul_pos]));
        let _ = GlobalUnlock(handle);
        let _ = CloseClipboard();
        text
    }
}

#[cfg(not(all(windows, not(test))))]
const fn read_clipboard_text_for_snippet() -> Option<String> {
    None
}

#[allow(clippy::too_many_arguments)]
fn record_event(
    shared: &Arc<Mutex<SharedRuntimeState>>,
    storage: &dyn StorageBackend,
    stats_tx: Option<&mpsc::Sender<Stats>>,
    source: CorrectionSource,
    from_layout: LayoutId,
    to_layout: LayoutId,
    original: String,
    converted: String,
    active_proc: Option<&str>,
) -> u64 {
    let mut guard = shared.lock().expect("shared runtime mutex poisoned");
    let next_id = guard
        .stats
        .recent_history
        .last()
        .map_or(1, |ev| ev.id.saturating_add(1));

    JsonStorage::record_correction(
        &mut guard.stats,
        CorrectionEvent {
            id: next_id,
            timestamp: Utc::now(),
            source,
            from_layout,
            to_layout,
            original,
            converted,
            app_process: active_proc.map(ToOwned::to_owned),
            undone: false,
        },
    );
    guard.active_layout = to_layout;
    guard.dirty_ui = true;
    persist_stats_async(storage, stats_tx, &guard.stats);
    next_id
}

const fn is_word_boundary(ch: char) -> bool {
    ch.is_whitespace()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AppRule, HotkeyBinding};
    use crate::platform::ForegroundWindow;

    struct MockPlatform {
        fg: Mutex<Option<ForegroundWindow>>,
        layout: Mutex<LayoutId>,
        replaced: Mutex<Vec<(usize, String)>>,
        hud_messages: Mutex<Vec<(String, String)>>,
        sound_count: Mutex<usize>,
    }

    impl Default for MockPlatform {
        fn default() -> Self {
            Self {
                fg: Mutex::new(None),
                layout: Mutex::new(LayoutId::EnUs),
                replaced: Mutex::new(Vec::new()),
                hud_messages: Mutex::new(Vec::new()),
                sound_count: Mutex::new(0),
            }
        }
    }

    impl PlatformAdapter for MockPlatform {
        fn install_keyboard_hook(&self) -> anyhow::Result<()> {
            Ok(())
        }
        fn uninstall_keyboard_hook(&self) -> anyhow::Result<()> {
            Ok(())
        }
        fn register_hotkeys(
            &self,
            _: &HotkeyBinding,
            _: &HotkeyBinding,
            _: &HotkeyBinding,
            _: &HotkeyBinding,
            _: &HotkeyBinding,
        ) -> anyhow::Result<()> {
            Ok(())
        }
        fn foreground_window(&self) -> Option<ForegroundWindow> {
            self.fg.lock().expect("fg").clone()
        }
        fn active_layout(&self) -> Option<LayoutId> {
            Some(*self.layout.lock().expect("layout"))
        }
        fn switch_layout(&self, layout: LayoutId) -> anyhow::Result<()> {
            *self.layout.lock().expect("layout") = layout;
            Ok(())
        }
        fn replace_text(&self, backspace_count: usize, replacement: &str) -> anyhow::Result<()> {
            self.replaced
                .lock()
                .expect("replaced")
                .push((backspace_count, replacement.to_owned()));
            Ok(())
        }
        fn replace_selection(
            &self,
            _transform: &dyn Fn(&str) -> String,
        ) -> anyhow::Result<Option<String>> {
            Ok(None)
        }
        fn set_launch_on_startup(&self, _enabled: bool) -> anyhow::Result<()> {
            Ok(())
        }
        fn show_hud(&self, title: &str, subtitle: &str) {
            self.show_hud_at(title, subtitle, crate::models::HudPosition::BottomRight);
        }
        fn show_hud_at(&self, title: &str, subtitle: &str, _position: crate::models::HudPosition) {
            self.hud_messages
                .lock()
                .expect("hud")
                .push((title.to_owned(), subtitle.to_owned()));
        }
        fn play_feedback_sound(&self) {
            *self.sound_count.lock().expect("sound_count") += 1;
        }
    }

    struct NoopStorage;
    impl StorageBackend for NoopStorage {
        fn load_config(&self) -> anyhow::Result<Config> {
            Ok(Config::default())
        }
        fn save_config(&self, _config: &Config) -> anyhow::Result<()> {
            Ok(())
        }
        fn load_stats(&self) -> anyhow::Result<Stats> {
            Ok(Stats::default())
        }
        fn save_stats(&self, _stats: &Stats) -> anyhow::Result<()> {
            Ok(())
        }
        fn export_json(
            &self,
            _path: &std::path::Path,
            _config: &Config,
            _stats: &Stats,
        ) -> anyhow::Result<()> {
            Ok(())
        }
        fn import_json(
            &self,
            _path: &std::path::Path,
        ) -> anyhow::Result<crate::storage::ExportBundle> {
            unreachable!()
        }
    }

    #[test]
    fn runtime_auto_switches_mistyped_thai_word_on_boundary() {
        let mut config = Config::default();
        config.smart_rules.instant_mid_word_switch = false;

        let shared = Arc::new(Mutex::new(SharedRuntimeState::new(
            config,
            Stats::default(),
        )));
        let platform = MockPlatform::default();
        let storage = NoopStorage;
        let engine = TrueLangEngine::new();
        let mut ctx = LoopContext::default();

        for ch in "l;ylfu ".chars() {
            handle_hook_event(
                &HookEvent::KeyDown {
                    vk_code: 0x41,
                    ch: Some(ch),
                    shift_down: false,
                },
                &shared,
                &platform,
                &storage,
                &engine,
                &mut ctx,
            );
        }

        let replaced = platform.replaced.lock().expect("replaced");
        assert_eq!(replaced.len(), 1);
        // 6 chars in "l;ylfu" + 1 trailing ' ' already delivered to target app = 7 backspaces.
        assert_eq!(replaced[0], (7, String::from("สวัสดี ")));
        assert_eq!(
            *platform.layout.lock().expect("layout"),
            LayoutId::ThKedmanee
        );
        let state = shared.lock().expect("shared");
        assert_eq!(state.stats.total_conversions, 1);
        assert_eq!(state.stats.recent_history[0].original, "l;ylfu");
        assert_eq!(state.stats.recent_history[0].converted, "สวัสดี");
    }

    #[test]
    fn runtime_auto_switches_mistyped_english_word_from_thai_layout() {
        let mut config = Config::default();
        config.smart_rules.instant_mid_word_switch = false;

        let shared = Arc::new(Mutex::new(SharedRuntimeState::new(
            config,
            Stats::default(),
        )));
        let platform = MockPlatform::default();
        *platform.layout.lock().expect("layout") = LayoutId::ThKedmanee;
        let storage = NoopStorage;
        let engine = TrueLangEngine::new();
        let mut ctx = LoopContext::default();

        for ch in "้ำสสน ".chars() {
            handle_hook_event(
                &HookEvent::KeyDown {
                    vk_code: 0x41,
                    ch: Some(ch),
                    shift_down: false,
                },
                &shared,
                &platform,
                &storage,
                &engine,
                &mut ctx,
            );
        }

        let replaced = platform.replaced.lock().expect("replaced");
        assert_eq!(replaced.len(), 1);
        assert_eq!(replaced[0], (6, String::from("hello ")));
        assert_eq!(*platform.layout.lock().expect("layout"), LayoutId::EnUs);
        let state = shared.lock().expect("shared");
        assert_eq!(state.stats.total_conversions, 1);
        assert_eq!(state.stats.recent_history[0].original, "้ำสสน");
        assert_eq!(state.stats.recent_history[0].converted, "hello");
    }

    #[test]
    fn runtime_auto_fixes_capslock_inversion_on_boundary() {
        let config = Config::default();

        let shared = Arc::new(Mutex::new(SharedRuntimeState::new(
            config,
            Stats::default(),
        )));
        let platform = MockPlatform::default();
        let storage = NoopStorage;
        let engine = TrueLangEngine::new();
        let mut ctx = LoopContext::default();

        for ch in "hELLO ".chars() {
            handle_hook_event(
                &HookEvent::KeyDown {
                    vk_code: 0x41,
                    ch: Some(ch),
                    shift_down: false,
                },
                &shared,
                &platform,
                &storage,
                &engine,
                &mut ctx,
            );
        }

        let replaced = platform.replaced.lock().expect("replaced");
        assert_eq!(replaced.len(), 1);
        assert_eq!(replaced[0], (6, String::from("Hello ")));
        assert_eq!(*platform.layout.lock().expect("layout"), LayoutId::EnUs);
        assert_eq!(shared.lock().expect("shared").stats.total_conversions, 1);
    }

    #[test]
    fn runtime_skips_auto_switch_for_excluded_app_and_ignored_word() {
        use crate::models::{DictionaryEntry, DictionaryKind};

        let mut config = Config::default();
        config.app_rules.push(AppRule {
            process_name: String::from("code.exe"),
            action: AppAction::Exclude,
            enabled: true,
        });
        config.dictionary.push(DictionaryEntry {
            trigger: String::from("l;ylfu"),
            replacement: None,
            kind: DictionaryKind::Ignore,
            enabled: true,
        });

        let shared = Arc::new(Mutex::new(SharedRuntimeState::new(
            config,
            Stats::default(),
        )));
        let platform = MockPlatform::default();
        *platform.fg.lock().expect("fg") = Some(ForegroundWindow {
            process_name: String::from("code.exe"),
            title: String::from("main.rs"),
        });
        let storage = NoopStorage;
        let engine = TrueLangEngine::new();
        let mut ctx = LoopContext::default();

        sync_foreground_process(&shared, &platform, &mut ctx);
        for ch in "l;ylfu ".chars() {
            handle_hook_event(
                &HookEvent::KeyDown {
                    vk_code: 0x41,
                    ch: Some(ch),
                    shift_down: false,
                },
                &shared,
                &platform,
                &storage,
                &engine,
                &mut ctx,
            );
        }
        assert!(platform.replaced.lock().expect("replaced").is_empty());

        // Switch to non-excluded app, but word is in Ignore dictionary -> still skipped.
        *platform.fg.lock().expect("fg") = Some(ForegroundWindow {
            process_name: String::from("notepad.exe"),
            title: String::from("Untitled"),
        });
        sync_foreground_process(&shared, &platform, &mut ctx);
        for ch in "l;ylfu ".chars() {
            handle_hook_event(
                &HookEvent::KeyDown {
                    vk_code: 0x41,
                    ch: Some(ch),
                    shift_down: false,
                },
                &shared,
                &platform,
                &storage,
                &engine,
                &mut ctx,
            );
        }
        assert!(platform.replaced.lock().expect("replaced").is_empty());
        assert_eq!(shared.lock().expect("shared").stats.total_conversions, 0);
    }

    #[test]
    fn runtime_manual_mode_converts_last_word_on_pause_hotkey_without_trailing_space() {
        let config = Config {
            auto_switch_enabled: false,
            ..Config::default()
        };
        let shared = Arc::new(Mutex::new(SharedRuntimeState::new(
            config.clone(),
            Stats::default(),
        )));
        let platform = MockPlatform::default();
        let storage = NoopStorage;
        let engine = TrueLangEngine::new();
        let mut ctx = LoopContext::default();

        for ch in "l;ylfu".chars() {
            handle_hook_event(
                &HookEvent::KeyDown {
                    vk_code: 0x41,
                    ch: Some(ch),
                    shift_down: false,
                },
                &shared,
                &platform,
                &storage,
                &engine,
                &mut ctx,
            );
        }
        // Pressing Pause swallows the hotkey, so no delimiter was typed in the target app.
        handle_hook_event(
            &HookEvent::HotkeyPressed {
                vk_code: config.hotkey_last_word.vk_code,
                modifiers: config.hotkey_last_word.modifiers,
            },
            &shared,
            &platform,
            &storage,
            &engine,
            &mut ctx,
        );

        let replaced = platform.replaced.lock().expect("replaced");
        assert_eq!(replaced.len(), 1);
        assert_eq!(replaced[0], (6, String::from("สวัสดี")));
        assert_eq!(
            *platform.layout.lock().expect("layout"),
            LayoutId::ThKedmanee
        );
        assert_eq!(shared.lock().expect("shared").stats.total_conversions, 1);
    }

    #[test]
    fn runtime_enforces_force_layout_rule_on_foreground_change() {
        let mut config = Config::default();
        config.app_rules.push(AppRule {
            process_name: String::from("notepad.exe"),
            action: AppAction::ForceLayout(LayoutId::ThKedmanee),
            enabled: true,
        });

        let shared = Arc::new(Mutex::new(SharedRuntimeState::new(
            config,
            Stats::default(),
        )));
        let platform = MockPlatform::default();
        *platform.fg.lock().expect("fg") = Some(ForegroundWindow {
            process_name: String::from("notepad.exe"),
            title: String::from("Untitled"),
        });

        let mut ctx = LoopContext::default();
        sync_foreground_process(&shared, &platform, &mut ctx);

        assert_eq!(
            *platform.layout.lock().expect("layout"),
            LayoutId::ThKedmanee
        );
        assert_eq!(
            shared.lock().expect("shared").active_layout,
            LayoutId::ThKedmanee
        );
    }

    #[test]
    fn runtime_toggle_pause_and_switch_layout_hotkeys_work_globally() {
        let config = Config::default();
        let shared = Arc::new(Mutex::new(SharedRuntimeState::new(
            config.clone(),
            Stats::default(),
        )));
        let platform = MockPlatform::default();
        let storage = NoopStorage;
        let engine = TrueLangEngine::new();
        let mut ctx = LoopContext::default();

        // Press Ctrl+Shift+Space -> switches EnUs -> ThKedmanee
        handle_hook_event(
            &HookEvent::HotkeyPressed {
                vk_code: config.hotkey_switch_layout.vk_code,
                modifiers: config.hotkey_switch_layout.modifiers,
            },
            &shared,
            &platform,
            &storage,
            &engine,
            &mut ctx,
        );
        assert_eq!(
            *platform.layout.lock().expect("layout"),
            LayoutId::ThKedmanee
        );
        assert_eq!(
            shared.lock().expect("shared").active_layout,
            LayoutId::ThKedmanee
        );

        // Press Ctrl+Alt+P -> pauses engine
        handle_hook_event(
            &HookEvent::HotkeyPressed {
                vk_code: config.hotkey_toggle_pause.vk_code,
                modifiers: config.hotkey_toggle_pause.modifiers,
            },
            &shared,
            &platform,
            &storage,
            &engine,
            &mut ctx,
        );
        assert!(shared.lock().expect("shared").engine_paused);

        // Press Ctrl+Alt+P again while paused -> resumes engine
        handle_hook_event(
            &HookEvent::HotkeyPressed {
                vk_code: config.hotkey_toggle_pause.vk_code,
                modifiers: config.hotkey_toggle_pause.modifiers,
            },
            &shared,
            &platform,
            &storage,
            &engine,
            &mut ctx,
        );
        assert!(!shared.lock().expect("shared").engine_paused);
    }

    #[test]
    fn runtime_skips_auto_switch_for_truelang_exe_but_applies_to_other_apps() {
        let mut config = Config::default();
        config.smart_rules.instant_mid_word_switch = false;
        assert!(config.auto_switch_enabled);

        let shared = Arc::new(Mutex::new(SharedRuntimeState::new(
            config,
            Stats::default(),
        )));
        let platform = MockPlatform::default();
        let storage = NoopStorage;
        let engine = TrueLangEngine::new();
        let mut ctx = LoopContext::default();

        // Foreground is TrueLang itself -> background hook must skip.
        *platform.fg.lock().expect("fg") = Some(ForegroundWindow {
            process_name: String::from("TrueLang.exe"),
            title: String::from("TrueLang"),
        });
        sync_foreground_process(&shared, &platform, &mut ctx);
        for ch in "l;ylfu ".chars() {
            handle_hook_event(
                &HookEvent::KeyDown {
                    vk_code: 0x41,
                    ch: Some(ch),
                    shift_down: false,
                },
                &shared,
                &platform,
                &storage,
                &engine,
                &mut ctx,
            );
        }
        assert!(platform.replaced.lock().expect("replaced").is_empty());
        assert_eq!(ctx.word_buf, "");

        // Foreground switches to another Windows app -> auto-switch applies by default.
        *platform.fg.lock().expect("fg") = Some(ForegroundWindow {
            process_name: String::from("notepad.exe"),
            title: String::from("Untitled"),
        });
        sync_foreground_process(&shared, &platform, &mut ctx);
        for ch in "l;ylfu ".chars() {
            handle_hook_event(
                &HookEvent::KeyDown {
                    vk_code: 0x41,
                    ch: Some(ch),
                    shift_down: false,
                },
                &shared,
                &platform,
                &storage,
                &engine,
                &mut ctx,
            );
        }
        let replaced = platform.replaced.lock().expect("replaced");
        assert_eq!(replaced.len(), 1);
        assert_eq!(replaced[0], (7, String::from("สวัสดี ")));
    }

    #[test]
    fn runtime_backspace_pops_and_navigation_keys_clear_word_buf() {
        let mut config = Config::default();
        config.smart_rules.instant_mid_word_switch = false;
        let shared = Arc::new(Mutex::new(SharedRuntimeState::new(
            config,
            Stats::default(),
        )));
        let platform = MockPlatform::default();
        let storage = NoopStorage;
        let engine = TrueLangEngine::new();
        let mut ctx = LoopContext::default();

        // Type "l;yx", backspace 'x', then type "lfu " -> "l;ylfu" -> "สวัสดี ".
        for ch in "l;yx".chars() {
            handle_hook_event(
                &HookEvent::KeyDown {
                    vk_code: 0x41,
                    ch: Some(ch),
                    shift_down: false,
                },
                &shared,
                &platform,
                &storage,
                &engine,
                &mut ctx,
            );
        }
        handle_hook_event(
            &HookEvent::KeyDown {
                vk_code: 0x08, // VK_BACK
                ch: Some('\u{8}'),
                shift_down: false,
            },
            &shared,
            &platform,
            &storage,
            &engine,
            &mut ctx,
        );
        assert_eq!(ctx.word_buf, "l;y");

        for ch in "lfu ".chars() {
            handle_hook_event(
                &HookEvent::KeyDown {
                    vk_code: 0x41,
                    ch: Some(ch),
                    shift_down: false,
                },
                &shared,
                &platform,
                &storage,
                &engine,
                &mut ctx,
            );
        }
        assert_eq!(platform.replaced.lock().expect("replaced").len(), 1);

        // Navigation and Escape keys must clear word_buf cleanly.
        for nav_vk in [0x25_u32, 0x27, 0x26, 0x28, 0x24, 0x23, 0x1B] {
            handle_hook_event(
                &HookEvent::KeyDown {
                    vk_code: 0x41,
                    ch: Some('l'),
                    shift_down: false,
                },
                &shared,
                &platform,
                &storage,
                &engine,
                &mut ctx,
            );
            assert_eq!(ctx.word_buf, "l");
            handle_hook_event(
                &HookEvent::KeyDown {
                    vk_code: nav_vk,
                    ch: None,
                    shift_down: false,
                },
                &shared,
                &platform,
                &storage,
                &engine,
                &mut ctx,
            );
            assert!(
                ctx.word_buf.is_empty(),
                "vk {nav_vk:#x} must clear word_buf"
            );
        }
    }

    #[test]
    fn runtime_undo_last_auto_switch_reverts_text_layout_stats_and_adds_ignore_entry() {
        let mut config = Config {
            sound_feedback: true,
            ..Config::default()
        };
        config.smart_rules.instant_mid_word_switch = false;
        let shared = Arc::new(Mutex::new(SharedRuntimeState::new(
            config.clone(),
            Stats::default(),
        )));
        let platform = MockPlatform {
            fg: Mutex::new(Some(ForegroundWindow {
                process_name: String::from("notepad.exe"),
                title: String::from("Untitled - Notepad"),
            })),
            ..MockPlatform::default()
        };
        let storage = NoopStorage;
        let engine = TrueLangEngine::new();
        let mut ctx = LoopContext::default();

        for ch in "l;ylfu ".chars() {
            handle_hook_event(
                &HookEvent::KeyDown {
                    vk_code: 0x41,
                    ch: Some(ch),
                    shift_down: false,
                },
                &shared,
                &platform,
                &storage,
                &engine,
                &mut ctx,
            );
        }

        assert_eq!(
            platform.replaced.lock().expect("replaced").as_slice(),
            &[(7, String::from("สวัสดี "))]
        );
        assert_eq!(platform.active_layout(), Some(LayoutId::ThKedmanee));
        assert_eq!(*platform.sound_count.lock().expect("sound"), 1);

        handle_hook_event(
            &HookEvent::HotkeyPressed {
                vk_code: config.hotkey_undo_last.vk_code,
                modifiers: config.hotkey_undo_last.modifiers,
            },
            &shared,
            &platform,
            &storage,
            &engine,
            &mut ctx,
        );

        assert_eq!(
            platform.replaced.lock().expect("replaced").as_slice(),
            &[(7, String::from("สวัสดี ")), (7, String::from("l;ylfu ")),]
        );
        assert_eq!(platform.active_layout(), Some(LayoutId::EnUs));
        assert_eq!(*platform.sound_count.lock().expect("sound"), 2);
        assert_eq!(
            platform.hud_messages.lock().expect("hud").last(),
            Some(&(String::from("Undone"), String::from("สวัสดี -> l;ylfu")))
        );

        let guard = shared.lock().expect("shared");
        assert_eq!(guard.active_layout, LayoutId::EnUs);
        assert_eq!(guard.stats.undos, 1);
        assert!(guard.stats.recent_history[0].undone);
        assert!(guard.config.dictionary.iter().any(|entry| {
            entry.kind == DictionaryKind::Ignore && entry.trigger == "l;ylfu" && entry.enabled
        }));
    }

    #[test]
    fn runtime_instant_mid_word_switches_en_to_th_without_spacebar_and_supports_undo() {
        let config = Config {
            sound_feedback: true,
            ..Config::default()
        };
        assert!(config.smart_rules.instant_mid_word_switch);

        let shared = Arc::new(Mutex::new(SharedRuntimeState::new(
            config.clone(),
            Stats::default(),
        )));
        let platform = MockPlatform {
            fg: Mutex::new(Some(ForegroundWindow {
                process_name: String::from("notepad.exe"),
                title: String::from("Untitled - Notepad"),
            })),
            ..MockPlatform::default()
        };
        let storage = NoopStorage;
        let engine = TrueLangEngine::new();
        let mut ctx = LoopContext::default();

        // Type "l;y" without pressing Spacebar -> immediately converts to "สวั" and switches to ThKedmanee.
        for ch in "l;y".chars() {
            handle_hook_event(
                &HookEvent::KeyDown {
                    vk_code: 0x41,
                    ch: Some(ch),
                    shift_down: false,
                },
                &shared,
                &platform,
                &storage,
                &engine,
                &mut ctx,
            );
        }

        assert_eq!(
            platform.replaced.lock().expect("replaced").as_slice(),
            &[(3, String::from("สวั"))]
        );
        assert_eq!(platform.active_layout(), Some(LayoutId::ThKedmanee));
        assert_eq!(ctx.word_buf, "");
        assert_eq!(*platform.sound_count.lock().expect("sound"), 1);
        assert_eq!(
            platform.hud_messages.lock().expect("hud").last(),
            Some(&(String::from("EN -> TH-K"), String::from("l;y -> สวั")))
        );

        // Ctrl+Alt+Z Undo must restore "l;y" and switch layout back to EnUs.
        handle_hook_event(
            &HookEvent::HotkeyPressed {
                vk_code: config.hotkey_undo_last.vk_code,
                modifiers: config.hotkey_undo_last.modifiers,
            },
            &shared,
            &platform,
            &storage,
            &engine,
            &mut ctx,
        );

        assert_eq!(
            platform.replaced.lock().expect("replaced").as_slice(),
            &[(3, String::from("สวั")), (3, String::from("l;y"))]
        );
        assert_eq!(platform.active_layout(), Some(LayoutId::EnUs));
        assert_eq!(shared.lock().expect("shared").stats.undos, 1);
    }

    #[test]
    fn runtime_instant_mid_word_switches_th_to_en_without_spacebar() {
        let config = Config::default();
        let shared = Arc::new(Mutex::new(SharedRuntimeState::new(
            config,
            Stats::default(),
        )));
        let platform = MockPlatform {
            fg: Mutex::new(Some(ForegroundWindow {
                process_name: String::from("notepad.exe"),
                title: String::from("Untitled - Notepad"),
            })),
            layout: Mutex::new(LayoutId::ThKedmanee),
            ..MockPlatform::default()
        };
        let storage = NoopStorage;
        let engine = TrueLangEngine::new();
        let mut ctx = LoopContext::default();

        // Type "้ำส" (hel) without Spacebar -> immediately converts to "hel" and switches to EnUs.
        for ch in "้ำส".chars() {
            handle_hook_event(
                &HookEvent::KeyDown {
                    vk_code: 0x41,
                    ch: Some(ch),
                    shift_down: false,
                },
                &shared,
                &platform,
                &storage,
                &engine,
                &mut ctx,
            );
        }

        assert_eq!(
            platform.replaced.lock().expect("replaced").as_slice(),
            &[(3, String::from("hel"))]
        );
        assert_eq!(platform.active_layout(), Some(LayoutId::EnUs));
        assert_eq!(ctx.word_buf, "");
    }

    #[test]
    fn runtime_instant_mid_word_never_falsely_switches_normal_typing() {
        let config = Config::default();
        let shared = Arc::new(Mutex::new(SharedRuntimeState::new(
            config,
            Stats::default(),
        )));
        let platform = MockPlatform {
            fg: Mutex::new(Some(ForegroundWindow {
                process_name: String::from("notepad.exe"),
                title: String::from("Untitled - Notepad"),
            })),
            ..MockPlatform::default()
        };
        let storage = NoopStorage;
        let engine = TrueLangEngine::new();
        let mut ctx = LoopContext::default();

        for word in ["hello ", "don't ", "world "] {
            for ch in word.chars() {
                handle_hook_event(
                    &HookEvent::KeyDown {
                        vk_code: 0x41,
                        ch: Some(ch),
                        shift_down: false,
                    },
                    &shared,
                    &platform,
                    &storage,
                    &engine,
                    &mut ctx,
                );
            }
        }
        assert!(platform.replaced.lock().expect("replaced").is_empty());
        assert_eq!(platform.active_layout(), Some(LayoutId::EnUs));

        *platform.layout.lock().expect("layout") = LayoutId::ThKedmanee;
        for word in ["สวัสดี ", "ขอบคุณ "] {
            for ch in word.chars() {
                handle_hook_event(
                    &HookEvent::KeyDown {
                        vk_code: 0x41,
                        ch: Some(ch),
                        shift_down: false,
                    },
                    &shared,
                    &platform,
                    &storage,
                    &engine,
                    &mut ctx,
                );
            }
        }
        assert!(platform.replaced.lock().expect("replaced").is_empty());
        assert_eq!(platform.active_layout(), Some(LayoutId::ThKedmanee));
    }

    #[test]
    fn runtime_space_backspace_chord_converts_word_with_extra_backspace_and_supports_undo() {
        let config = Config {
            auto_switch_enabled: false,
            sound_feedback: true,
            show_floating_hud: true,
            ..Config::default()
        };

        let shared = Arc::new(Mutex::new(SharedRuntimeState::new(
            config.clone(),
            Stats::default(),
        )));
        let platform = MockPlatform::default();
        let storage = NoopStorage;
        let engine = TrueLangEngine::new();
        let mut ctx = LoopContext::default();

        // Type "l;ylfu" + Space down (which enters ' ' in target app), then Space + Backspace chord.
        for ch in "l;ylfu ".chars() {
            handle_hook_event(
                &HookEvent::KeyDown {
                    vk_code: if ch == ' ' { 0x20 } else { 0x41 },
                    ch: Some(ch),
                    shift_down: false,
                },
                &shared,
                &platform,
                &storage,
                &engine,
                &mut ctx,
            );
        }
        assert!(platform.replaced.lock().expect("replaced").is_empty());

        handle_hook_event(
            &HookEvent::SpaceBackspace,
            &shared,
            &platform,
            &storage,
            &engine,
            &mut ctx,
        );

        {
            let replaced = platform.replaced.lock().expect("replaced");
            assert_eq!(replaced.len(), 1);
            // 6 chars in "l;ylfu" + 1 Space = 7 backspaces.
            assert_eq!(replaced[0], (7, String::from("สวัสดี")));
        }
        assert_eq!(platform.active_layout(), Some(LayoutId::ThKedmanee));
        assert_eq!(*platform.sound_count.lock().expect("sound"), 1);
        assert_eq!(platform.hud_messages.lock().expect("hud").len(), 1);

        {
            let state = shared.lock().expect("shared");
            assert_eq!(state.stats.total_conversions, 1);
            assert_eq!(state.stats.recent_history[0].original, "l;ylfu");
            assert_eq!(state.stats.recent_history[0].converted, "สวัสดี");
        }

        // Ctrl+Alt+Z undo reverts back to "l;ylfu" and EnUs.
        handle_hook_event(
            &HookEvent::HotkeyPressed {
                vk_code: config.hotkey_undo_last.vk_code,
                modifiers: config.hotkey_undo_last.modifiers,
            },
            &shared,
            &platform,
            &storage,
            &engine,
            &mut ctx,
        );
        let replaced = platform.replaced.lock().expect("replaced");
        assert_eq!(replaced.len(), 2);
        assert_eq!(replaced[1], (6, String::from("l;ylfu")));
        assert_eq!(platform.active_layout(), Some(LayoutId::EnUs));
    }

    #[test]
    fn runtime_normal_space_then_release_then_backspace_does_not_convert() {
        let config = Config {
            auto_switch_enabled: false,
            ..Config::default()
        };

        let shared = Arc::new(Mutex::new(SharedRuntimeState::new(
            config,
            Stats::default(),
        )));
        let platform = MockPlatform::default();
        let storage = NoopStorage;
        let engine = TrueLangEngine::new();
        let mut ctx = LoopContext::default();

        for ch in "l;ylfu ".chars() {
            handle_hook_event(
                &HookEvent::KeyDown {
                    vk_code: if ch == ' ' { 0x20 } else { 0x41 },
                    ch: Some(ch),
                    shift_down: false,
                },
                &shared,
                &platform,
                &storage,
                &engine,
                &mut ctx,
            );
        }
        // Normal Backspace after Space was released (not SpaceBackspace).
        handle_hook_event(
            &HookEvent::KeyDown {
                vk_code: 0x08,
                ch: None,
                shift_down: false,
            },
            &shared,
            &platform,
            &storage,
            &engine,
            &mut ctx,
        );

        assert!(platform.replaced.lock().expect("replaced").is_empty());
        assert_eq!(platform.active_layout(), Some(LayoutId::EnUs));
        assert!(ctx.last_word_before_space.is_none());
    }

    #[test]
    fn runtime_shift_backspace_converts_word_with_zero_extra_backspaces_and_supports_undo() {
        let config = Config {
            auto_switch_enabled: false,
            sound_feedback: true,
            show_floating_hud: true,
            ..Config::default()
        };

        let shared = Arc::new(Mutex::new(SharedRuntimeState::new(
            config.clone(),
            Stats::default(),
        )));
        let platform = MockPlatform::default();
        let storage = NoopStorage;
        let engine = TrueLangEngine::new();
        let mut ctx = LoopContext::default();

        // Type "l;ylfu" (without Space), then press Shift + Backspace.
        for ch in "l;ylfu".chars() {
            handle_hook_event(
                &HookEvent::KeyDown {
                    vk_code: 0x41,
                    ch: Some(ch),
                    shift_down: false,
                },
                &shared,
                &platform,
                &storage,
                &engine,
                &mut ctx,
            );
        }
        assert!(platform.replaced.lock().expect("replaced").is_empty());

        handle_hook_event(
            &HookEvent::ShiftBackspace,
            &shared,
            &platform,
            &storage,
            &engine,
            &mut ctx,
        );

        {
            let replaced = platform.replaced.lock().expect("replaced");
            assert_eq!(replaced.len(), 1);
            // 6 chars in "l;ylfu" + 0 extra backspaces = 6 backspaces.
            assert_eq!(replaced[0], (6, String::from("สวัสดี")));
        }
        assert_eq!(platform.active_layout(), Some(LayoutId::ThKedmanee));
        assert_eq!(*platform.sound_count.lock().expect("sound"), 1);
        assert_eq!(platform.hud_messages.lock().expect("hud").len(), 1);

        {
            let state = shared.lock().expect("shared");
            assert_eq!(state.stats.total_conversions, 1);
            assert_eq!(state.stats.recent_history[0].original, "l;ylfu");
            assert_eq!(state.stats.recent_history[0].converted, "สวัสดี");
        }

        // Ctrl+Alt+Z undo reverts back to "l;ylfu" and EnUs.
        handle_hook_event(
            &HookEvent::HotkeyPressed {
                vk_code: config.hotkey_undo_last.vk_code,
                modifiers: config.hotkey_undo_last.modifiers,
            },
            &shared,
            &platform,
            &storage,
            &engine,
            &mut ctx,
        );
        let replaced = platform.replaced.lock().expect("replaced");
        assert_eq!(replaced.len(), 2);
        assert_eq!(replaced[1], (6, String::from("l;ylfu")));
        assert_eq!(platform.active_layout(), Some(LayoutId::EnUs));
    }

    #[test]
    fn runtime_shift_backspace_respects_disabled_config() {
        let mut config = Config {
            auto_switch_enabled: false,
            ..Config::default()
        };
        config.smart_rules.shift_backspace_convert = false;

        let shared = Arc::new(Mutex::new(SharedRuntimeState::new(
            config,
            Stats::default(),
        )));
        let platform = MockPlatform::default();
        let storage = NoopStorage;
        let engine = TrueLangEngine::new();
        let mut ctx = LoopContext::default();

        for ch in "l;ylfu".chars() {
            handle_hook_event(
                &HookEvent::KeyDown {
                    vk_code: 0x41,
                    ch: Some(ch),
                    shift_down: false,
                },
                &shared,
                &platform,
                &storage,
                &engine,
                &mut ctx,
            );
        }

        handle_hook_event(
            &HookEvent::ShiftBackspace,
            &shared,
            &platform,
            &storage,
            &engine,
            &mut ctx,
        );

        assert!(platform.replaced.lock().expect("replaced").is_empty());
        assert_eq!(platform.active_layout(), Some(LayoutId::EnUs));
    }

    #[test]
    fn runtime_shift_backspace_after_space_converts_last_word_with_trailing_space() {
        let config = Config {
            auto_switch_enabled: false,
            ..Config::default()
        };

        let shared = Arc::new(Mutex::new(SharedRuntimeState::new(
            config,
            Stats::default(),
        )));
        let platform = MockPlatform::default();
        let storage = NoopStorage;
        let engine = TrueLangEngine::new();
        let mut ctx = LoopContext::default();

        for ch in "l;ylfu ".chars() {
            handle_hook_event(
                &HookEvent::KeyDown {
                    vk_code: if ch == ' ' { 0x20 } else { 0x41 },
                    ch: Some(ch),
                    shift_down: false,
                },
                &shared,
                &platform,
                &storage,
                &engine,
                &mut ctx,
            );
        }

        handle_hook_event(
            &HookEvent::ShiftBackspace,
            &shared,
            &platform,
            &storage,
            &engine,
            &mut ctx,
        );

        let replaced = platform.replaced.lock().expect("replaced");
        assert_eq!(replaced.len(), 1);
        // 6 chars in "l;ylfu" + 1 trailing space = 7 backspaces.
        assert_eq!(replaced[0], (7, String::from("สวัสดี")));
        assert_eq!(platform.active_layout(), Some(LayoutId::ThKedmanee));
    }

    #[test]
    fn debounced_stats_flusher_coalesces_updates_into_latest_snapshot() {
        struct RecordingStorage {
            saves: Mutex<Vec<u64>>,
        }
        impl StorageBackend for RecordingStorage {
            fn load_config(&self) -> anyhow::Result<Config> {
                Ok(Config::default())
            }
            fn save_config(&self, _config: &Config) -> anyhow::Result<()> {
                Ok(())
            }
            fn load_stats(&self) -> anyhow::Result<Stats> {
                Ok(Stats::default())
            }
            fn save_stats(&self, stats: &Stats) -> anyhow::Result<()> {
                self.saves
                    .lock()
                    .expect("saves")
                    .push(stats.total_conversions);
                Ok(())
            }
            fn export_json(
                &self,
                _path: &std::path::Path,
                _config: &Config,
                _stats: &Stats,
            ) -> anyhow::Result<()> {
                Ok(())
            }
            fn import_json(
                &self,
                _path: &std::path::Path,
            ) -> anyhow::Result<crate::storage::ExportBundle> {
                unreachable!()
            }
        }

        let storage = RecordingStorage {
            saves: Mutex::new(Vec::new()),
        };
        let (tx, rx) = mpsc::channel();
        for n in 1..=5_u64 {
            tx.send(Stats {
                total_conversions: n,
                ..Stats::default()
            })
            .expect("send stats");
        }
        drop(tx);

        run_stats_flusher(&storage, &rx, Duration::from_millis(20));
        let saves = storage.saves.lock().expect("saves");
        assert_eq!(*saves, vec![5]);
    }

    #[test]
    fn tray_open_window_releases_shared_lock_before_calling_platform() {
        struct LockCheckingPlatform {
            shared: Arc<Mutex<SharedRuntimeState>>,
            show_called_with_unlocked_shared: AtomicBool,
        }
        impl PlatformAdapter for LockCheckingPlatform {
            fn install_keyboard_hook(&self) -> anyhow::Result<()> {
                Ok(())
            }
            fn uninstall_keyboard_hook(&self) -> anyhow::Result<()> {
                Ok(())
            }
            fn register_hotkeys(
                &self,
                _: &crate::models::HotkeyBinding,
                _: &crate::models::HotkeyBinding,
                _: &crate::models::HotkeyBinding,
                _: &crate::models::HotkeyBinding,
                _: &crate::models::HotkeyBinding,
            ) -> anyhow::Result<()> {
                Ok(())
            }
            fn foreground_window(&self) -> Option<crate::platform::ForegroundWindow> {
                None
            }
            fn active_layout(&self) -> Option<LayoutId> {
                None
            }
            fn switch_layout(&self, _: LayoutId) -> anyhow::Result<()> {
                Ok(())
            }
            fn replace_text(&self, _: usize, _: &str) -> anyhow::Result<()> {
                Ok(())
            }
            fn replace_selection(
                &self,
                _: &dyn Fn(&str) -> String,
            ) -> anyhow::Result<Option<String>> {
                Ok(None)
            }
            fn set_launch_on_startup(&self, _: bool) -> anyhow::Result<()> {
                Ok(())
            }
            fn show_app_window(&self) -> anyhow::Result<()> {
                assert!(
                    self.shared.try_lock().is_ok(),
                    "shared mutex must NOT be held during show_app_window()"
                );
                self.show_called_with_unlocked_shared
                    .store(true, Ordering::Relaxed);
                Ok(())
            }
        }

        let shared = Arc::new(Mutex::new(SharedRuntimeState::new(
            Config::default(),
            Stats::default(),
        )));
        let platform = LockCheckingPlatform {
            shared: Arc::clone(&shared),
            show_called_with_unlocked_shared: AtomicBool::new(false),
        };
        let storage = NoopStorage;
        let mut ctx = LoopContext::default();

        let should_quit = handle_tray_command(
            TrayCommand::OpenWindow,
            &shared,
            &platform,
            &storage,
            &mut ctx,
        );
        assert!(!should_quit);
        assert!(
            platform
                .show_called_with_unlocked_shared
                .load(Ordering::Relaxed)
        );
        assert!(shared.lock().expect("shared").focus_window_requested);
    }

    #[test]
    fn run_loop_survives_panic_in_hook_event_and_still_handles_tray_commands() {
        struct PanicOncePlatform {
            panicked: AtomicBool,
            shown: AtomicBool,
        }
        impl PlatformAdapter for PanicOncePlatform {
            fn install_keyboard_hook(&self) -> anyhow::Result<()> {
                Ok(())
            }
            fn uninstall_keyboard_hook(&self) -> anyhow::Result<()> {
                Ok(())
            }
            fn register_hotkeys(
                &self,
                _: &crate::models::HotkeyBinding,
                _: &crate::models::HotkeyBinding,
                _: &crate::models::HotkeyBinding,
                _: &crate::models::HotkeyBinding,
                _: &crate::models::HotkeyBinding,
            ) -> anyhow::Result<()> {
                Ok(())
            }
            fn foreground_window(&self) -> Option<crate::platform::ForegroundWindow> {
                assert!(
                    self.panicked.swap(true, Ordering::Relaxed),
                    "simulated Win32 panic"
                );
                None
            }
            fn active_layout(&self) -> Option<LayoutId> {
                None
            }
            fn switch_layout(&self, _: LayoutId) -> anyhow::Result<()> {
                Ok(())
            }
            fn replace_text(&self, _: usize, _: &str) -> anyhow::Result<()> {
                Ok(())
            }
            fn replace_selection(
                &self,
                _: &dyn Fn(&str) -> String,
            ) -> anyhow::Result<Option<String>> {
                Ok(None)
            }
            fn set_launch_on_startup(&self, _: bool) -> anyhow::Result<()> {
                Ok(())
            }
            fn show_app_window(&self) -> anyhow::Result<()> {
                self.shown.store(true, Ordering::Relaxed);
                Ok(())
            }
        }

        let shared = Arc::new(Mutex::new(SharedRuntimeState::new(
            Config::default(),
            Stats::default(),
        )));
        let platform = Arc::new(PanicOncePlatform {
            panicked: AtomicBool::new(false),
            shown: AtomicBool::new(false),
        });
        let (hook_tx, hook_rx) = mpsc::channel();
        let (tray_tx, tray_rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));

        let t_shared = Arc::clone(&shared);
        let t_platform = Arc::clone(&platform);
        let t_stop = Arc::clone(&stop);
        let handle = std::thread::spawn(move || {
            let storage = NoopStorage;
            run_loop(
                &t_shared,
                t_platform.as_ref(),
                &storage,
                &hook_rx,
                Some(&tray_rx),
                None,
                &t_stop,
            );
        });

        // First event triggers a panic inside `foreground_window()`.
        hook_tx.send(HookEvent::ShiftTap).expect("send hook event");
        for _ in 0..50 {
            if platform.panicked.load(Ordering::Relaxed) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(platform.panicked.load(Ordering::Relaxed));

        // Subsequent tray commands must still be processed cleanly.
        tray_tx.send(TrayCommand::OpenWindow).expect("send open");
        tray_tx.send(TrayCommand::Quit).expect("send quit");
        handle.join().expect("run_loop thread must not panic");

        assert!(platform.shown.load(Ordering::Relaxed));
        assert!(shared.lock().expect("shared").quit_requested);
    }

    #[test]
    fn layout_trigger_cycles_layout_hud_sound_and_tray_indicator() {
        struct TriggerMock {
            layout: Mutex<LayoutId>,
            hud: Mutex<Vec<(String, String)>>,
            tray: Mutex<Vec<(LayoutId, bool)>>,
            sounds: Mutex<usize>,
        }
        impl PlatformAdapter for TriggerMock {
            fn install_keyboard_hook(&self) -> anyhow::Result<()> {
                Ok(())
            }
            fn uninstall_keyboard_hook(&self) -> anyhow::Result<()> {
                Ok(())
            }
            fn register_hotkeys(
                &self,
                _: &HotkeyBinding,
                _: &HotkeyBinding,
                _: &HotkeyBinding,
                _: &HotkeyBinding,
                _: &HotkeyBinding,
            ) -> anyhow::Result<()> {
                Ok(())
            }
            fn foreground_window(&self) -> Option<ForegroundWindow> {
                None
            }
            fn active_layout(&self) -> Option<LayoutId> {
                Some(*self.layout.lock().expect("layout"))
            }
            fn switch_layout(&self, layout: LayoutId) -> anyhow::Result<()> {
                *self.layout.lock().expect("layout") = layout;
                Ok(())
            }
            fn replace_text(&self, _: usize, _: &str) -> anyhow::Result<()> {
                Ok(())
            }
            fn replace_selection(
                &self,
                _: &dyn Fn(&str) -> String,
            ) -> anyhow::Result<Option<String>> {
                Ok(None)
            }
            fn set_launch_on_startup(&self, _: bool) -> anyhow::Result<()> {
                Ok(())
            }
            fn show_hud_at(&self, title: &str, subtitle: &str, _: crate::models::HudPosition) {
                self.hud
                    .lock()
                    .expect("hud")
                    .push((title.to_owned(), subtitle.to_owned()));
            }
            fn play_feedback_sound(&self) {
                *self.sounds.lock().expect("sounds") += 1;
            }
            fn update_tray_indicator(&self, layout: LayoutId, paused: bool) {
                self.tray.lock().expect("tray").push((layout, paused));
            }
        }

        let cfg = Config {
            sound_feedback: true,
            ..Config::default()
        };
        let shared = Arc::new(Mutex::new(SharedRuntimeState::new(cfg, Stats::default())));
        let platform = TriggerMock {
            layout: Mutex::new(LayoutId::EnUs),
            hud: Mutex::new(Vec::new()),
            tray: Mutex::new(Vec::new()),
            sounds: Mutex::new(0),
        };
        let storage = NoopStorage;
        let engine = TrueLangEngine::new();
        let mut ctx = LoopContext::default();

        handle_hook_event(
            &HookEvent::LayoutTrigger,
            &shared,
            &platform,
            &storage,
            &engine,
            &mut ctx,
        );

        assert_eq!(
            *platform.layout.lock().expect("layout"),
            LayoutId::ThKedmanee
        );
        assert_eq!(
            shared.lock().expect("shared").active_layout,
            LayoutId::ThKedmanee
        );
        assert_eq!(
            *platform.tray.lock().expect("tray"),
            vec![(LayoutId::ThKedmanee, false)]
        );
        assert_eq!(*platform.sounds.lock().expect("sounds"), 1);
        assert_eq!(platform.hud.lock().expect("hud").len(), 1);
    }

    struct ExtraHotkeyMock {
        clipboard: Mutex<String>,
        hud: Mutex<Vec<(String, String)>>,
        sounds: Mutex<usize>,
        shown: AtomicBool,
    }
    impl PlatformAdapter for ExtraHotkeyMock {
        fn install_keyboard_hook(&self) -> anyhow::Result<()> {
            Ok(())
        }
        fn uninstall_keyboard_hook(&self) -> anyhow::Result<()> {
            Ok(())
        }
        fn register_hotkeys(
            &self,
            _: &HotkeyBinding,
            _: &HotkeyBinding,
            _: &HotkeyBinding,
            _: &HotkeyBinding,
            _: &HotkeyBinding,
        ) -> anyhow::Result<()> {
            Ok(())
        }
        fn foreground_window(&self) -> Option<ForegroundWindow> {
            None
        }
        fn active_layout(&self) -> Option<LayoutId> {
            Some(LayoutId::EnUs)
        }
        fn switch_layout(&self, _: LayoutId) -> anyhow::Result<()> {
            Ok(())
        }
        fn replace_text(&self, _: usize, _: &str) -> anyhow::Result<()> {
            Ok(())
        }
        fn replace_selection(&self, _: &dyn Fn(&str) -> String) -> anyhow::Result<Option<String>> {
            Ok(None)
        }
        fn paste_transformed(
            &self,
            transform: &mut dyn FnMut(&str) -> Option<(String, LayoutId)>,
        ) -> anyhow::Result<Option<(String, String, LayoutId)>> {
            let mut clip = self.clipboard.lock().expect("clip");
            let original = clip.clone();
            if let Some((converted, layout)) = transform(&original) {
                *clip = converted.clone();
                return Ok(Some((original, converted, layout)));
            }
            Ok(None)
        }
        fn set_launch_on_startup(&self, _: bool) -> anyhow::Result<()> {
            Ok(())
        }
        fn show_app_window(&self) -> anyhow::Result<()> {
            self.shown.store(true, Ordering::Relaxed);
            Ok(())
        }
        fn show_hud_at(&self, title: &str, subtitle: &str, _: crate::models::HudPosition) {
            self.hud
                .lock()
                .expect("hud")
                .push((title.to_owned(), subtitle.to_owned()));
        }
        fn play_feedback_sound(&self) {
            *self.sounds.lock().expect("sounds") += 1;
        }
    }

    #[test]
    fn case_cycle_and_command_palette_hotkeys_work() {
        let cfg = Config {
            sound_feedback: true,
            ..Config::default()
        };
        let case_vk = cfg.hotkey_case_cycle.vk_code;
        let case_mod = cfg.hotkey_case_cycle.modifiers;
        let pal_vk = cfg.hotkey_command_palette.vk_code;
        let pal_mod = cfg.hotkey_command_palette.modifiers;

        let shared = Arc::new(Mutex::new(SharedRuntimeState::new(cfg, Stats::default())));
        let platform = ExtraHotkeyMock {
            clipboard: Mutex::new(String::from("hello world")),
            hud: Mutex::new(Vec::new()),
            sounds: Mutex::new(0),
            shown: AtomicBool::new(false),
        };
        let storage = NoopStorage;
        let engine = TrueLangEngine::new();
        let mut ctx = LoopContext::default();

        handle_hook_event(
            &HookEvent::HotkeyPressed {
                vk_code: case_vk,
                modifiers: case_mod,
            },
            &shared,
            &platform,
            &storage,
            &engine,
            &mut ctx,
        );

        assert_eq!(*platform.clipboard.lock().expect("clip"), "HELLO WORLD");
        assert_eq!(
            *platform.hud.lock().expect("hud"),
            vec![(String::from("Case"), String::from("HELLO WORLD"))]
        );
        assert_eq!(*platform.sounds.lock().expect("sounds"), 1);

        handle_hook_event(
            &HookEvent::HotkeyPressed {
                vk_code: pal_vk,
                modifiers: pal_mod,
            },
            &shared,
            &platform,
            &storage,
            &engine,
            &mut ctx,
        );

        assert!(platform.shown.load(Ordering::Relaxed));
        let guard = shared.lock().expect("shared");
        assert!(guard.focus_window_requested);
        assert!(guard.command_palette_requested);
    }
}
