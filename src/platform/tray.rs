//! Windows system tray icon (`Shell_NotifyIconW`) and context menu.

use std::mem::size_of;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};

use anyhow::{Context, Result, bail};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GetCursorPos, GetMessageW, GetSystemMetrics, MF_SEPARATOR, MF_STRING,
    PostMessageW, PostThreadMessageW, RegisterWindowMessageW, SM_CXSMICON, SM_CYSMICON,
    SetForegroundWindow, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_NONOTIFY, TPM_RETURNCMD,
    TrackPopupMenu, TranslateMessage, WINDOW_EX_STYLE, WM_COMMAND, WM_LBUTTONDBLCLK, WM_LBUTTONUP,
    WM_NULL, WM_QUIT, WM_RBUTTONUP, WM_USER, WS_OVERLAPPEDWINDOW,
};
use windows::core::{PCWSTR, w};

#[repr(C)]
struct WndClassW {
    style: u32,
    lpfn_wnd_proc: Option<unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT>,
    cb_cls_extra: i32,
    cb_wnd_extra: i32,
    h_instance: *mut core::ffi::c_void,
    h_icon: *mut core::ffi::c_void,
    h_cursor: *mut core::ffi::c_void,
    hbr_background: *mut core::ffi::c_void,
    lpsz_menu_name: PCWSTR,
    lpsz_class_name: PCWSTR,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassW(lp_wnd_class: *const WndClassW) -> u16;
}

use crate::models::LayoutId;
use crate::platform::TrayCommand;

const WM_TRAY_CALLBACK: u32 = WM_USER + 1;
const TRAY_ICON_ID: u32 = 1;

const ID_OPEN_SETTINGS: usize = 1001;
const ID_TOGGLE_AUTO_SWITCH: usize = 1002;
const ID_LAYOUT_EN: usize = 1003;
const ID_LAYOUT_TH_K: usize = 1004;
const ID_LAYOUT_TH_P: usize = 1005;
const ID_QUIT: usize = 1006;

pub type TraySenderSlot = Arc<Mutex<Option<mpsc::Sender<TrayCommand>>>>;

static TRAY_SENDER: Mutex<Option<TraySenderSlot>> = Mutex::new(None);
static WM_TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

/// Maps a Win32 menu command ID to a [`TrayCommand`].
#[must_use]
pub const fn command_from_menu_id(id: usize) -> Option<TrayCommand> {
    match id {
        ID_OPEN_SETTINGS => Some(TrayCommand::OpenWindow),
        ID_TOGGLE_AUTO_SWITCH => Some(TrayCommand::ToggleAutoSwitch),
        ID_LAYOUT_EN => Some(TrayCommand::SwitchLayout(LayoutId::EnUs)),
        ID_LAYOUT_TH_K => Some(TrayCommand::SwitchLayout(LayoutId::ThKedmanee)),
        ID_LAYOUT_TH_P => Some(TrayCommand::SwitchLayout(LayoutId::ThPattachote)),
        ID_QUIT => Some(TrayCommand::Quit),
        _ => None,
    }
}

fn emit_tray_command(cmd: TrayCommand) {
    let holder = TRAY_SENDER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    if let Some(holder) = holder
        && let Some(tx) = holder
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
    {
        let _ = tx.send(cmd);
    }
}

/// Handle to the running system tray message-loop thread.
#[derive(Debug)]
pub struct TrayThread {
    thread_id: u32,
    join: Option<JoinHandle<()>>,
}

impl TrayThread {
    /// Spawns the tray window thread and registers the `Shell_NotifyIconW` icon.
    pub fn start(sender: TraySenderSlot) -> Result<Self> {
        *TRAY_SENDER.lock().expect("tray sender mutex poisoned") = Some(sender);

        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<u32>>(1);
        let join = thread::Builder::new()
            .name(String::from("truelang-tray"))
            .spawn(move || tray_thread_main(&ready_tx))
            .context("failed to spawn system tray thread")?;

        match ready_rx.recv() {
            Ok(Ok(thread_id)) => Ok(Self {
                thread_id,
                join: Some(join),
            }),
            Ok(Err(err)) => {
                let _ = join.join();
                *TRAY_SENDER.lock().expect("tray sender mutex poisoned") = None;
                Err(err)
            }
            Err(_) => {
                let _ = join.join();
                *TRAY_SENDER.lock().expect("tray sender mutex poisoned") = None;
                bail!("system tray thread exited before reporting readiness")
            }
        }
    }

    /// Signals `WM_QUIT` to remove the tray icon and stop the thread.
    pub fn stop(&mut self) {
        if let Some(join) = self.join.take() {
            // SAFETY: `self.thread_id` is the Win32 thread ID running `GetMessageW`.
            let _ = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
            let _ = join.join();
        }
        *TRAY_SENDER.lock().expect("tray sender mutex poisoned") = None;
    }
}

impl Drop for TrayThread {
    fn drop(&mut self) {
        self.stop();
    }
}

fn tray_thread_main(ready_tx: &mpsc::SyncSender<Result<u32>>) {
    // SAFETY: `GetCurrentThreadId` has no preconditions.
    let tid = unsafe { GetCurrentThreadId() };
    // SAFETY: `TaskbarCreated` is a static null-terminated UTF-16 message name.
    let taskbar_created_msg = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    WM_TASKBAR_CREATED.store(taskbar_created_msg, Ordering::Relaxed);

    let class_name = w!("TrueLangTrayWindow");
    let class_icon = crate::platform::window::load_app_icon(0, 0);
    let wc = WndClassW {
        style: 0,
        lpfn_wnd_proc: Some(tray_wnd_proc),
        cb_cls_extra: 0,
        cb_wnd_extra: 0,
        h_instance: core::ptr::null_mut(),
        h_icon: class_icon.0,
        h_cursor: core::ptr::null_mut(),
        hbr_background: core::ptr::null_mut(),
        lpsz_menu_name: PCWSTR::null(),
        lpsz_class_name: class_name,
    };
    // SAFETY: `wc` is a valid `WndClassW` with static `class_name` and `tray_wnd_proc`.
    unsafe {
        RegisterClassW(&raw const wc);
    }

    // SAFETY: Creating a hidden top-level window to receive tray callback messages.
    let hwnd = match unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class_name,
            w!("TrueLangTray"),
            WS_OVERLAPPEDWINDOW,
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        )
    } {
        Ok(hwnd) => hwnd,
        Err(err) => {
            let _ = ready_tx.send(Err(
                anyhow::Error::from(err).context("CreateWindowExW failed")
            ));
            return;
        }
    };

    let nid = build_notify_icon_data(hwnd);
    // SAFETY: `nid` is fully initialized with `cbSize` set.
    if !unsafe { Shell_NotifyIconW(NIM_ADD, &raw const nid) }.as_bool() {
        // SAFETY: `hwnd` was created above and is being cleaned up on failure.
        let _ = unsafe { DestroyWindow(hwnd) };
        let _ = ready_tx.send(Err(anyhow::anyhow!("Shell_NotifyIconW(NIM_ADD) failed")));
        return;
    }

    let _ = ready_tx.send(Ok(tid));

    let mut msg = windows::Win32::UI::WindowsAndMessaging::MSG::default();
    // SAFETY: `msg` is a valid out-pointer; `GetMessageW` runs until `WM_QUIT`.
    while unsafe { GetMessageW(&raw mut msg, None, 0, 0) }.0 > 0 {
        // SAFETY: `msg` was initialized by `GetMessageW`.
        unsafe {
            let _ = TranslateMessage(&raw const msg);
            DispatchMessageW(&raw const msg);
        }
    }

    // SAFETY: Removing the tray icon registered above.
    let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &raw const nid) };
    // SAFETY: `hwnd` is owned by this thread and destroyed before exit.
    let _ = unsafe { DestroyWindow(hwnd) };
}

fn build_notify_icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    // SAFETY: `GetSystemMetrics` has no preconditions.
    let cx = unsafe { GetSystemMetrics(SM_CXSMICON) };
    // SAFETY: `GetSystemMetrics` has no preconditions.
    let cy = unsafe { GetSystemMetrics(SM_CYSMICON) };
    let icon = crate::platform::window::load_app_icon(cx, cy);
    let mut tip = [0u16; 128];
    for (dst, src) in tip.iter_mut().zip("TrueLang".encode_utf16()) {
        *dst = src;
    }

    NOTIFYICONDATAW {
        cbSize: u32::try_from(size_of::<NOTIFYICONDATAW>()).unwrap_or(0),
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: WM_TRAY_CALLBACK,
        hIcon: icon,
        szTip: tip,
        ..Default::default()
    }
}

fn show_context_menu(hwnd: HWND) {
    // SAFETY: `CreatePopupMenu` creates a fresh Win32 menu handle.
    let Ok(menu) = (unsafe { CreatePopupMenu() }) else {
        return;
    };

    // SAFETY: `menu` is a valid `HMENU` and all strings are static null-terminated UTF-16.
    unsafe {
        let _ = AppendMenuW(menu, MF_STRING, ID_OPEN_SETTINGS, w!("Open TrueLang"));
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            ID_TOGGLE_AUTO_SWITCH,
            w!("Enable / Pause Auto-Switch"),
        );
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, ID_LAYOUT_EN, w!("Switch to English (EN)"));
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            ID_LAYOUT_TH_K,
            w!("Switch to Thai Kedmanee (TH-K)"),
        );
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            ID_LAYOUT_TH_P,
            w!("Switch to Thai Pattachote (TH-P)"),
        );
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, ID_QUIT, w!("Quit"));
    }

    let mut pt = POINT::default();
    // SAFETY: `pt` is a valid stack pointer.
    let _ = unsafe { GetCursorPos(&raw mut pt) };
    // SAFETY: `SetForegroundWindow` ensures the popup menu dismisses when clicking outside.
    let _ = unsafe { SetForegroundWindow(hwnd) };

    // SAFETY: `menu` and `hwnd` are valid; `TPM_RETURNCMD` returns the chosen menu ID directly.
    let cmd = unsafe {
        TrackPopupMenu(
            menu,
            TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD | TPM_NONOTIFY,
            pt.x,
            pt.y,
            Some(0),
            hwnd,
            None,
        )
    };
    // SAFETY: Posting `WM_NULL` after `TrackPopupMenu` per Win32 KB135788 ensures the menu exits cleanly.
    let _ = unsafe { PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0)) };
    // SAFETY: `menu` is no longer needed after `TrackPopupMenu` returns.
    let _ = unsafe { DestroyMenu(menu) };

    if cmd.0 > 0
        && let Ok(id) = usize::try_from(cmd.0)
        && let Some(tray_cmd) = command_from_menu_id(id)
    {
        emit_tray_command(tray_cmd);
    }
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let taskbar_created = WM_TASKBAR_CREATED.load(Ordering::Relaxed);
    if taskbar_created != 0 && msg == taskbar_created {
        let nid = build_notify_icon_data(hwnd);
        // SAFETY: `nid` is fully initialized; re-registers icon after Explorer/taskbar restart.
        let _ = unsafe { Shell_NotifyIconW(NIM_ADD, &raw const nid) };
        return LRESULT(0);
    }

    if msg == WM_TRAY_CALLBACK {
        let event = u32::try_from(lparam.0 & 0xFFFF).unwrap_or(0);
        if event == WM_LBUTTONUP || event == WM_LBUTTONDBLCLK {
            emit_tray_command(TrayCommand::OpenWindow);
            return LRESULT(0);
        }
        if event == WM_RBUTTONUP {
            show_context_menu(hwnd);
            return LRESULT(0);
        }
    } else if msg == WM_COMMAND {
        let id = wparam.0 & 0xFFFF;
        if let Some(cmd) = command_from_menu_id(id) {
            emit_tray_command(cmd);
            return LRESULT(0);
        }
    }

    // SAFETY: Forwarding unhandled messages to `DefWindowProcW`.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_tray_menu_ids_to_commands() {
        assert_eq!(
            command_from_menu_id(ID_OPEN_SETTINGS),
            Some(TrayCommand::OpenWindow)
        );
        assert_eq!(
            command_from_menu_id(ID_TOGGLE_AUTO_SWITCH),
            Some(TrayCommand::ToggleAutoSwitch)
        );
        assert_eq!(
            command_from_menu_id(ID_LAYOUT_EN),
            Some(TrayCommand::SwitchLayout(LayoutId::EnUs))
        );
        assert_eq!(
            command_from_menu_id(ID_LAYOUT_TH_K),
            Some(TrayCommand::SwitchLayout(LayoutId::ThKedmanee))
        );
        assert_eq!(
            command_from_menu_id(ID_LAYOUT_TH_P),
            Some(TrayCommand::SwitchLayout(LayoutId::ThPattachote))
        );
        assert_eq!(command_from_menu_id(ID_QUIT), Some(TrayCommand::Quit));
        assert_eq!(command_from_menu_id(9999), None);
    }
}
