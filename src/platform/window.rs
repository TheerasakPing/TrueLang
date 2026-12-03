//! Foreground window inspection and OS keyboard layout management.

use std::path::Path;
use std::sync::atomic::{AtomicIsize, Ordering};

use anyhow::{Context, Result};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HINSTANCE, HWND, LPARAM, WPARAM,
};
use windows::Win32::System::Diagnostics::Debug::{Beep, MessageBeep};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    AttachThreadInput, CreateMutexW, GetCurrentThreadId, OpenProcess, PROCESS_NAME_FORMAT,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ActivateKeyboardLayout, GetKeyboardLayout, KLF_ACTIVATE, KLF_SETFORPROCESS,
    LoadKeyboardLayoutW, ReleaseCapture,
};
use windows::Win32::UI::Shell::ExtractIconExW;
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, CreateIconFromResourceEx, EnumWindows, GW_OWNER, GetClassNameW,
    GetForegroundWindow, GetSystemMetrics, GetWindow, GetWindowTextW, GetWindowThreadProcessId,
    HICON, HTCAPTION, HWND_TOP, ICON_BIG, ICON_SMALL, IDI_APPLICATION, IMAGE_ICON, IsIconic,
    IsWindow, IsWindowVisible, LR_DEFAULTCOLOR, LR_DEFAULTSIZE, LR_SHARED, LoadIconW, LoadImageW,
    MESSAGEBOX_STYLE, PostMessageW, SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON,
    SMTO_ABORTIFHUNG, SW_HIDE, SW_RESTORE, SW_SHOW, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
    SendMessageTimeoutW, SendMessageW, SetForegroundWindow, SetWindowPos, ShowWindow,
    WM_INPUTLANGCHANGEREQUEST, WM_NCLBUTTONDOWN, WM_SETICON,
};
use windows::core::{BOOL, PCWSTR, PWSTR};

use crate::models::LayoutId;
use crate::platform::ForegroundWindow;

/// RAII wrapper for a Win32 [`HANDLE`] that closes it on drop.
struct HandleGuard(HANDLE);

impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0.0.is_null() {
            // SAFETY: `self.0` is a valid, non-null handle owned by this guard.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

/// Maps a Win32 `HKL` handle value to a [`LayoutId`] using its `LANGID` low word.
#[must_use]
pub const fn layout_from_hkl(hkl: isize) -> Option<LayoutId> {
    let lang_id = hkl.cast_unsigned() & 0xFFFF;
    match lang_id {
        0x0409 => Some(LayoutId::EnUs),
        0x041E => Some(LayoutId::ThKedmanee),
        _ => None,
    }
}

/// Extracts the executable file name (e.g. `Code.exe`) from a full Windows path.
#[must_use]
pub fn extract_process_name(full_path: &str) -> String {
    Path::new(full_path)
        .file_name()
        .and_then(|name| name.to_str())
        .map_or_else(
            || {
                full_path
                    .rsplit(['\\', '/'])
                    .next()
                    .unwrap_or(full_path)
                    .to_string()
            },
            ToString::to_string,
        )
}

/// Reads the foreground window's executable name and window title.
#[must_use]
pub fn get_foreground_window() -> Option<ForegroundWindow> {
    // SAFETY: `GetForegroundWindow` has no preconditions and returns null if no window is active.
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_invalid() || hwnd.0.is_null() {
        return None;
    }

    let title = read_window_title(hwnd);
    let mut pid = 0u32;
    // SAFETY: `hwnd` is non-null; `pid` is a valid stack pointer.
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&raw mut pid));
    }
    if pid == 0 {
        return None;
    }

    let process_name = query_process_name(pid)?;
    Some(ForegroundWindow {
        process_name,
        title,
    })
}

fn read_window_title(hwnd: HWND) -> String {
    let mut buf = [0u16; 512];
    // SAFETY: `hwnd` is valid and `buf` is a writable UTF-16 buffer of length 512.
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    if len <= 0 {
        return String::new();
    }
    let len = usize::try_from(len).unwrap_or(0).min(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

fn query_process_name(pid: u32) -> Option<String> {
    // SAFETY: `OpenProcess` is safe with a valid PID and `PROCESS_QUERY_LIMITED_INFORMATION`.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let _guard = HandleGuard(handle);

    let mut buf = [0u16; 1024];
    let mut size = u32::try_from(buf.len()).unwrap_or(1024);
    // SAFETY: `handle` is open with query rights and `buf` is a writable buffer of `size` u16s.
    unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_FORMAT(0),
            PWSTR(buf.as_mut_ptr()),
            &raw mut size,
        )
    }
    .ok()?;

    let len = usize::try_from(size).unwrap_or(0).min(buf.len());
    let full_path = String::from_utf16_lossy(&buf[..len]);
    Some(extract_process_name(&full_path))
}

/// Reads the active OS keyboard layout for the foreground thread.
#[must_use]
pub fn get_active_layout() -> Option<LayoutId> {
    // SAFETY: `GetForegroundWindow` is safe to call from any thread.
    let hwnd = unsafe { GetForegroundWindow() };
    // SAFETY: `GetWindowThreadProcessId` accepts a null or valid `HWND`.
    let tid = if hwnd.is_invalid() || hwnd.0.is_null() {
        0
    } else {
        unsafe { GetWindowThreadProcessId(hwnd, None) }
    };
    // SAFETY: `GetKeyboardLayout` accepts `0` (current thread) or a valid thread ID.
    let hkl = unsafe { GetKeyboardLayout(tid) };
    layout_from_hkl(hkl.0 as isize)
}

/// Switches the foreground window's OS keyboard layout to `layout`.
pub fn switch_os_layout(layout: LayoutId) -> Result<()> {
    let klid: Vec<u16> = layout
        .windows_klid()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    // SAFETY: `klid` is a null-terminated UTF-16 string.
    let hkl = unsafe { LoadKeyboardLayoutW(PCWSTR(klid.as_ptr()), KLF_ACTIVATE) }
        .context("LoadKeyboardLayoutW failed")?;

    // SAFETY: `GetForegroundWindow` has no preconditions.
    let hwnd = unsafe { GetForegroundWindow() };
    if !hwnd.is_invalid() && !hwnd.0.is_null() {
        // SAFETY: `hwnd` is a valid foreground window and `hkl` is a valid HKL.
        unsafe {
            PostMessageW(
                Some(hwnd),
                WM_INPUTLANGCHANGEREQUEST,
                WPARAM(0),
                LPARAM(hkl.0 as isize),
            )
        }
        .context("PostMessageW(WM_INPUTLANGCHANGEREQUEST) failed")?;
    }

    // SAFETY: `hkl` is a valid HKL returned by `LoadKeyboardLayoutW`.
    let _ = unsafe { ActivateKeyboardLayout(hkl, KLF_SETFORPROCESS) };
    Ok(())
}

static APP_HWND: AtomicIsize = AtomicIsize::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AppWindowMatch {
    Ignore,
    Exact,
    Fallback,
}

fn read_window_class(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    // SAFETY: `hwnd` is valid and `buf` is a writable UTF-16 buffer of length 256.
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        return String::new();
    }
    let len = usize::try_from(len).unwrap_or(0).min(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

#[must_use]
fn classify_app_window(
    class_name: &str,
    title: &str,
    has_owner: bool,
    visible: bool,
    pid_filter: u32,
) -> AppWindowMatch {
    if has_owner {
        return AppWindowMatch::Ignore;
    }
    if matches!(title, "TrueLangTray" | "TrueLang HUD")
        || matches!(class_name, "TrueLangTrayWindow" | "TrueLangFloatingHud")
    {
        return AppWindowMatch::Ignore;
    }
    // Match GPUI's window class or exact "TrueLang" title regardless of `IsWindowVisible`
    // so a window hidden via `SW_HIDE` is still discovered reliably.
    if title == "TrueLang" || class_name.starts_with("Zed::Window") {
        return AppWindowMatch::Exact;
    }
    if visible && pid_filter != 0 {
        return AppWindowMatch::Fallback;
    }
    AppWindowMatch::Ignore
}

#[repr(C)]
struct EnumAppWindowState {
    pid: u32,
    found: isize,
}

unsafe extern "system" fn enum_app_window_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let state_ptr = lparam.0 as *mut EnumAppWindowState;
    if state_ptr.is_null() {
        return BOOL(0);
    }
    // SAFETY: `state_ptr` points to a stack-allocated `EnumAppWindowState` for the duration of `EnumWindows`.
    let state = unsafe { &mut *state_ptr };

    let mut pid = 0u32;
    // SAFETY: `hwnd` is provided by `EnumWindows` and `pid` is a valid stack pointer.
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&raw mut pid));
    }
    if state.pid != 0 && pid != state.pid {
        return BOOL(1);
    }

    // Skip owned windows and helper windows (tray / floating HUD).
    // SAFETY: `GetWindow` is safe to call on any enumerated `HWND`.
    let has_owner = unsafe { GetWindow(hwnd, GW_OWNER) }
        .is_ok_and(|owner| !owner.is_invalid() && !owner.0.is_null());
    let title = read_window_title(hwnd);
    let class_name = read_window_class(hwnd);
    // SAFETY: `IsWindowVisible` is safe to call on any enumerated `HWND`.
    let visible = unsafe { IsWindowVisible(hwnd) }.as_bool();

    match classify_app_window(&class_name, &title, has_owner, visible, state.pid) {
        AppWindowMatch::Exact => {
            state.found = hwnd.0 as isize;
            BOOL(0)
        }
        AppWindowMatch::Fallback => {
            if state.found == 0 {
                state.found = hwnd.0 as isize;
            }
            BOOL(1)
        }
        AppWindowMatch::Ignore => BOOL(1),
    }
}

/// Finds the current process's main `TrueLang` application window (including when hidden).
#[must_use]
pub fn find_app_window() -> Option<HWND> {
    let cached = APP_HWND.load(Ordering::Relaxed);
    if cached != 0 {
        let hwnd = HWND(cached as *mut core::ffi::c_void);
        // SAFETY: `IsWindow` validates whether the cached `HWND` is still alive.
        if unsafe { IsWindow(Some(hwnd)) }.as_bool() {
            let title = read_window_title(hwnd);
            let class_name = read_window_class(hwnd);
            if !matches!(title.as_str(), "TrueLangTray" | "TrueLang HUD")
                && !matches!(
                    class_name.as_str(),
                    "TrueLangTrayWindow" | "TrueLangFloatingHud"
                )
            {
                return Some(hwnd);
            }
        }
        APP_HWND.store(0, Ordering::Relaxed);
    }

    let mut state = EnumAppWindowState {
        pid: std::process::id(),
        found: 0,
    };
    // SAFETY: `enum_app_window_proc` and `&raw mut state` remain valid for the synchronous `EnumWindows` call.
    let _ = unsafe {
        EnumWindows(
            Some(enum_app_window_proc),
            LPARAM((&raw mut state) as isize),
        )
    };
    if state.found == 0 {
        None
    } else {
        APP_HWND.store(state.found, Ordering::Relaxed);
        Some(HWND(state.found as *mut core::ffi::c_void))
    }
}

/// Hides the current process's main `TrueLang` window to the system tray.
pub fn hide_app_window() -> Result<()> {
    let Some(hwnd) = find_app_window() else {
        return Ok(());
    };
    // SAFETY: `hwnd` was validated by `find_app_window`.
    let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
    Ok(())
}

/// Initiates a native Win32 drag-move on the main `TrueLang` window.
///
/// `gpui 0.2.2`'s Windows backend leaves `PlatformWindow::start_window_move` as a no-op
/// and only checks `WindowControlArea::Drag` against cached `mouse_hit_test` results during
/// `WM_NCHITTEST`, so dragging the custom titlebar requires an explicit `HTCAPTION` fallback.
pub fn start_window_move() {
    let Some(hwnd) = find_app_window() else {
        return;
    };
    // SAFETY: `hwnd` was validated by `find_app_window`; releasing mouse capture and
    // posting `WM_NCLBUTTONDOWN` with `HTCAPTION` hands window movement to Windows.
    unsafe {
        let _ = ReleaseCapture();
        let _ = SendMessageW(
            hwnd,
            WM_NCLBUTTONDOWN,
            Some(WPARAM(HTCAPTION as usize)),
            Some(LPARAM(0)),
        );
    }
}

/// Resource ID of the primary embedded application icon (`assets/truelang.ico`).
const APP_ICON_RESOURCE_ID: usize = 1;

/// Raw bytes of `assets/truelang.ico` embedded as an in-memory fallback when the executable
/// resource table is unavailable (e.g., in `cargo test` harness binaries).
const EMBEDDED_APP_ICO: &[u8] = include_bytes!("../../assets/truelang.ico");

fn load_icon_from_embedded_ico(width: i32, height: i32) -> Option<HICON> {
    if EMBEDDED_APP_ICO.len() < 6 {
        return None;
    }
    let reserved = u16::from_le_bytes([EMBEDDED_APP_ICO[0], EMBEDDED_APP_ICO[1]]);
    let icon_type = u16::from_le_bytes([EMBEDDED_APP_ICO[2], EMBEDDED_APP_ICO[3]]);
    let count = usize::from(u16::from_le_bytes([
        EMBEDDED_APP_ICO[4],
        EMBEDDED_APP_ICO[5],
    ]));
    if reserved != 0 || icon_type != 1 || count == 0 {
        return None;
    }

    let target_w = if width > 0 { width } else { 32 };
    let target_h = if height > 0 { height } else { 32 };

    let mut best_slice: Option<&[u8]> = None;
    let mut best_score = i32::MAX;

    for idx in 0..count {
        let off = 6 + idx * 16;
        if off + 16 > EMBEDDED_APP_ICO.len() {
            break;
        }
        let w = match EMBEDDED_APP_ICO[off] {
            0 => 256,
            v => i32::from(v),
        };
        let h = match EMBEDDED_APP_ICO[off + 1] {
            0 => 256,
            v => i32::from(v),
        };
        let size = u32::from_le_bytes([
            EMBEDDED_APP_ICO[off + 8],
            EMBEDDED_APP_ICO[off + 9],
            EMBEDDED_APP_ICO[off + 10],
            EMBEDDED_APP_ICO[off + 11],
        ]) as usize;
        let img_off = u32::from_le_bytes([
            EMBEDDED_APP_ICO[off + 12],
            EMBEDDED_APP_ICO[off + 13],
            EMBEDDED_APP_ICO[off + 14],
            EMBEDDED_APP_ICO[off + 15],
        ]) as usize;

        if img_off
            .checked_add(size)
            .is_some_and(|end| end <= EMBEDDED_APP_ICO.len())
        {
            let score = (w - target_w).abs() + (h - target_h).abs();
            if score < best_score {
                best_score = score;
                best_slice = Some(&EMBEDDED_APP_ICO[img_off..img_off + size]);
            }
        }
    }

    let bytes = best_slice?;
    // SAFETY: `bytes` is a valid ICO image payload (DIB or PNG) and `0x0003_0000` is the Win32 icon format version.
    let hicon = unsafe {
        CreateIconFromResourceEx(
            bytes,
            true,
            0x0003_0000,
            target_w,
            target_h,
            LR_DEFAULTCOLOR,
        )
    }
    .ok()?;
    if hicon.is_invalid() || hicon.0.is_null() {
        None
    } else {
        Some(hicon)
    }
}

fn load_icon_from_current_exe(width: i32, height: i32) -> Option<HICON> {
    let exe_path = std::env::current_exe().ok()?;
    let wide: Vec<u16> = exe_path
        .as_os_str()
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut large = [HICON::default(); 1];
    let mut small = [HICON::default(); 1];
    // SAFETY: `wide` is null-terminated UTF-16 and `large`/`small` are valid 1-element arrays.
    let extracted = unsafe {
        ExtractIconExW(
            PCWSTR(wide.as_ptr()),
            0,
            Some(large.as_mut_ptr()),
            Some(small.as_mut_ptr()),
            1,
        )
    };
    if extracted == 0 {
        return None;
    }
    let want_small = width > 0 && width <= 20 && height > 0 && height <= 20;
    let chosen = if want_small { small[0] } else { large[0] };
    if !chosen.is_invalid() && !chosen.0.is_null() {
        Some(chosen)
    } else {
        let alt = if want_small { large[0] } else { small[0] };
        if !alt.is_invalid() && !alt.0.is_null() {
            Some(alt)
        } else {
            None
        }
    }
}

/// Loads the embedded `TrueLang` application icon at the requested pixel dimensions,
/// falling back through `ExtractIconExW`, embedded ICO bytes, and finally `IDI_APPLICATION`.
#[must_use]
pub fn load_app_icon(width: i32, height: i32) -> HICON {
    // SAFETY: `GetModuleHandleW(None)` returns the current executable's module handle.
    if let Ok(module) = unsafe { GetModuleHandleW(None) } {
        let hinstance = HINSTANCE(module.0);
        let flags = if width == 0 || height == 0 {
            LR_DEFAULTCOLOR | LR_DEFAULTSIZE | LR_SHARED
        } else {
            LR_DEFAULTCOLOR | LR_SHARED
        };
        // SAFETY: `APP_ICON_RESOURCE_ID` is an integer resource ID (`MAKEINTRESOURCEW(1)`).
        if let Ok(handle) = unsafe {
            LoadImageW(
                Some(hinstance),
                PCWSTR(APP_ICON_RESOURCE_ID as *const u16),
                IMAGE_ICON,
                width,
                height,
                flags,
            )
        } && !handle.is_invalid()
            && !handle.0.is_null()
        {
            return HICON(handle.0);
        }
    }

    if let Some(hicon) = load_icon_from_current_exe(width, height) {
        return hicon;
    }

    if let Some(hicon) = load_icon_from_embedded_ico(width, height) {
        return hicon;
    }

    // SAFETY: Loading the standard system application icon requires no module handle.
    unsafe { LoadIconW(None, IDI_APPLICATION) }.unwrap_or_default()
}

/// Applies the embedded `TrueLang` icon to `hwnd` (`ICON_SMALL` + `ICON_BIG`) for Taskbar and Alt+Tab.
pub fn apply_window_icon(hwnd: HWND) {
    // SAFETY: `GetSystemMetrics` has no preconditions.
    let small_w = unsafe { GetSystemMetrics(SM_CXSMICON) };
    // SAFETY: `GetSystemMetrics` has no preconditions.
    let small_h = unsafe { GetSystemMetrics(SM_CYSMICON) };
    // SAFETY: `GetSystemMetrics` has no preconditions.
    let big_w = unsafe { GetSystemMetrics(SM_CXICON) };
    // SAFETY: `GetSystemMetrics` has no preconditions.
    let big_h = unsafe { GetSystemMetrics(SM_CYICON) };

    let small_icon = load_app_icon(small_w, small_h);
    let big_icon = load_app_icon(big_w, big_h);

    if !small_icon.is_invalid() && !small_icon.0.is_null() {
        let mut result = 0usize;
        // SAFETY: `hwnd` is a valid window and `small_icon` is a shared `HICON`.
        let _ = unsafe {
            SendMessageTimeoutW(
                hwnd,
                WM_SETICON,
                WPARAM(usize::try_from(ICON_SMALL).unwrap_or(0)),
                LPARAM(small_icon.0 as isize),
                SMTO_ABORTIFHUNG,
                100,
                Some(&raw mut result),
            )
        };
    }
    if !big_icon.is_invalid() && !big_icon.0.is_null() {
        let mut result = 0usize;
        // SAFETY: `hwnd` is a valid window and `big_icon` is a shared `HICON`.
        let _ = unsafe {
            SendMessageTimeoutW(
                hwnd,
                WM_SETICON,
                WPARAM(usize::try_from(ICON_BIG).unwrap_or(1)),
                LPARAM(big_icon.0 as isize),
                SMTO_ABORTIFHUNG,
                100,
                Some(&raw mut result),
            )
        };
    }
}

/// Finds the current process's main `TrueLang` application window and sets its Taskbar/Alt+Tab icon.
pub fn set_app_window_icon() -> Result<()> {
    let Some(hwnd) = find_app_window() else {
        anyhow::bail!("TrueLang application window not found yet");
    };
    apply_window_icon(hwnd);
    Ok(())
}

/// Finds an existing `TrueLang` application window across any process.
fn find_any_app_window() -> Option<HWND> {
    let mut state = EnumAppWindowState { pid: 0, found: 0 };
    // SAFETY: `enum_app_window_proc` and `&raw mut state` remain valid for the synchronous `EnumWindows` call.
    let _ = unsafe {
        EnumWindows(
            Some(enum_app_window_proc),
            LPARAM((&raw mut state) as isize),
        )
    };
    if state.found == 0 {
        None
    } else {
        Some(HWND(state.found as *mut core::ffi::c_void))
    }
}

/// Shows and restores the `TrueLang` window from the system tray or another instance.
pub fn show_app_window() -> Result<()> {
    let own_hwnd = find_app_window();
    let Some(hwnd) = own_hwnd.or_else(find_any_app_window) else {
        return Ok(());
    };
    if own_hwnd.is_some() {
        apply_window_icon(hwnd);
    }
    // SAFETY: `hwnd` was validated by `find_app_window` or `find_any_app_window`.
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }

        let fg_hwnd = GetForegroundWindow();
        let cur_tid = GetCurrentThreadId();
        let fg_tid = if !fg_hwnd.is_invalid() && !fg_hwnd.0.is_null() {
            GetWindowThreadProcessId(fg_hwnd, None)
        } else {
            0
        };
        let attached =
            fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, true).as_bool();

        let _ = BringWindowToTop(hwnd);
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOP),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
        );
        let _ = SetForegroundWindow(hwnd);

        if attached {
            let _ = AttachThreadInput(cur_tid, fg_tid, false);
        }
    }
    Ok(())
}

/// Named Win32 mutex guard ensuring only one `TrueLang` instance runs per user session.
#[derive(Debug)]
pub struct SingleInstanceGuard(HANDLE);

impl SingleInstanceGuard {
    /// Default session-local mutex name for `TrueLang`.
    pub const DEFAULT_MUTEX_NAME: &'static str = r"Local\TrueLangSingleInstanceMutex";

    /// Acquires the default single-instance mutex, returning `Ok(None)` if already running.
    pub fn acquire_default() -> Result<Option<Self>> {
        Self::acquire(Self::DEFAULT_MUTEX_NAME)
    }

    /// Acquires a named Win32 mutex, returning `Ok(None)` when `ERROR_ALREADY_EXISTS` is set.
    pub fn acquire(name: &str) -> Result<Option<Self>> {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: `wide` is a valid null-terminated UTF-16 string.
        let handle = unsafe { CreateMutexW(None, false, PCWSTR(wide.as_ptr())) }
            .context("failed to create single-instance mutex")?;
        // SAFETY: `GetLastError` reads the calling thread's last-error code set by `CreateMutexW`.
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            // SAFETY: `handle` is a valid mutex handle returned by `CreateMutexW`.
            unsafe {
                let _ = CloseHandle(handle);
            }
            return Ok(None);
        }
        Ok(Some(Self(handle)))
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0.0.is_null() {
            // SAFETY: `self.0` is an owned mutex handle created by `CreateMutexW`.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

/// Plays a short, non-blocking audio click on a background thread.
pub fn play_feedback_sound() {
    let _ = std::thread::Builder::new()
        .name(String::from("truelang-sound"))
        .spawn(|| {
            // SAFETY: `Beep` is a stateless Win32 audio call.
            if unsafe { Beep(880, 35) }.is_err() {
                // SAFETY: `MessageBeep` with `MB_OK` (0) is safe on any thread.
                let _ = unsafe { MessageBeep(MESSAGEBOX_STYLE(0)) };
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_hkl_langids() {
        assert_eq!(layout_from_hkl(0x0409_0409), Some(LayoutId::EnUs));
        assert_eq!(layout_from_hkl(0x041E_041E), Some(LayoutId::ThKedmanee));
        assert_eq!(layout_from_hkl(0xF001_041E), Some(LayoutId::ThKedmanee));
        assert_eq!(layout_from_hkl(0x0411_0411), None);
    }

    #[test]
    fn extracts_process_basename() {
        assert_eq!(
            extract_process_name(r"C:\Program Files\Microsoft VS Code\Code.exe"),
            "Code.exe"
        );
        assert_eq!(extract_process_name("notepad.exe"), "notepad.exe");
    }

    #[test]
    fn embedded_ico_parses_and_loads_non_null_hicon() {
        assert!(EMBEDDED_APP_ICO.len() > 6);
        let reserved = u16::from_le_bytes([EMBEDDED_APP_ICO[0], EMBEDDED_APP_ICO[1]]);
        let icon_type = u16::from_le_bytes([EMBEDDED_APP_ICO[2], EMBEDDED_APP_ICO[3]]);
        let count = u16::from_le_bytes([EMBEDDED_APP_ICO[4], EMBEDDED_APP_ICO[5]]);
        assert_eq!(reserved, 0);
        assert_eq!(icon_type, 1);
        assert_eq!(count, 4);

        let small = load_icon_from_embedded_ico(16, 16).expect("16x16 embedded icon");
        assert!(!small.is_invalid() && !small.0.is_null());

        let large = load_icon_from_embedded_ico(32, 32).expect("32x32 embedded icon");
        assert!(!large.is_invalid() && !large.0.is_null());

        let app_small = load_app_icon(16, 16);
        assert!(!app_small.is_invalid() && !app_small.0.is_null());

        let app_large = load_app_icon(32, 32);
        assert!(!app_large.is_invalid() && !app_large.0.is_null());
    }

    #[test]
    fn single_instance_guard_detects_duplicate_mutex() {
        let name = format!(
            "Local\\TrueLangSingleInstanceTest_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        );
        let first = SingleInstanceGuard::acquire(&name)
            .expect("first acquire should not error")
            .expect("first acquire should own mutex");
        let second = SingleInstanceGuard::acquire(&name).expect("second acquire should not error");
        assert!(second.is_none(), "duplicate mutex must return None");
        drop(first);

        let third =
            SingleInstanceGuard::acquire(&name).expect("third acquire after drop should not error");
        assert!(third.is_some(), "mutex should be released on drop");
    }

    #[test]
    fn classify_app_window_finds_hidden_gpui_and_skips_helper_windows() {
        // Hidden GPUI window (`Zed::Window`) must still match `Exact` even when `visible == false`.
        assert_eq!(
            classify_app_window("Zed::Window", "TrueLang", false, false, 1234),
            AppWindowMatch::Exact
        );
        assert_eq!(
            classify_app_window("Zed::Window", "", false, false, 1234),
            AppWindowMatch::Exact
        );
        assert_eq!(
            classify_app_window("CustomClass", "TrueLang", false, false, 0),
            AppWindowMatch::Exact
        );

        // Tray and floating HUD helper windows must always be ignored, even when visible.
        assert_eq!(
            classify_app_window("TrueLangTrayWindow", "TrueLangTray", false, true, 1234),
            AppWindowMatch::Ignore
        );
        assert_eq!(
            classify_app_window("TrueLangFloatingHud", "TrueLang HUD", false, true, 1234),
            AppWindowMatch::Ignore
        );

        // Owned windows must be ignored.
        assert_eq!(
            classify_app_window("Zed::Window", "TrueLang", true, true, 1234),
            AppWindowMatch::Ignore
        );
    }
}
