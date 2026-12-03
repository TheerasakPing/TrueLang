//! Windows system tray icon (`Shell_NotifyIconW`) and context menu.

use std::mem::size_of;
use std::sync::atomic::{AtomicU8, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};

use anyhow::{Context, Result, bail};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, TRUE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateCompatibleDC, CreateDIBSection,
    CreateFontW, CreatePen, CreateSolidBrush, DIB_RGB_COLORS, DT_CENTER, DT_SINGLELINE, DT_VCENTER,
    DeleteDC, DeleteObject, DrawTextW, FONT_CHARSET, FONT_CLIP_PRECISION, FONT_OUTPUT_PRECISION,
    FONT_QUALITY, FW_BOLD, PS_SOLID, RoundRect, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon,
    DestroyMenu, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, GetSystemMetrics,
    HICON, ICONINFO, MF_SEPARATOR, MF_STRING, PostMessageW, PostThreadMessageW,
    RegisterWindowMessageW, SM_CXSMICON, SM_CYSMICON, SetForegroundWindow, TPM_BOTTOMALIGN,
    TPM_LEFTALIGN, TPM_NONOTIFY, TPM_RETURNCMD, TrackPopupMenu, TranslateMessage, WINDOW_EX_STYLE,
    WM_COMMAND, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NULL, WM_QUIT, WM_RBUTTONUP, WM_USER,
    WS_OVERLAPPEDWINDOW,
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
const WM_TRAY_UPDATE_INDICATOR: u32 = WM_USER + 2;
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
static CURRENT_INDICATOR: AtomicU8 = AtomicU8::new(0);
static DYNAMIC_TRAY_ICON: Mutex<Option<isize>> = Mutex::new(None);

const fn encode_indicator(layout: LayoutId, paused: bool) -> u8 {
    let layout_bits = match layout {
        LayoutId::EnUs => 0,
        LayoutId::ThKedmanee => 1,
        LayoutId::ThPattachote => 2,
        LayoutId::ThManoonchai => 3,
    };
    if paused {
        layout_bits | 0x04
    } else {
        layout_bits
    }
}

const fn decode_indicator(encoded: u8) -> (LayoutId, bool) {
    let paused = (encoded & 0x04) != 0;
    let layout = match encoded & 0x03 {
        1 => LayoutId::ThKedmanee,
        2 => LayoutId::ThPattachote,
        3 => LayoutId::ThManoonchai,
        _ => LayoutId::EnUs,
    };
    (layout, paused)
}

/// Returns `(badge_text, bg_colorref, tooltip)` for a tray indicator state.
#[must_use]
pub fn badge_spec(layout: LayoutId, paused: bool) -> (&'static str, COLORREF, String) {
    if paused {
        (
            "II",
            COLORREF(0x008B_7464), // #64748B slate
            String::from("TrueLang \u{2014} Paused"),
        )
    } else if layout == LayoutId::EnUs {
        (
            "EN",
            COLORREF(0x00EB_6325), // #2563EB cobalt
            String::from("TrueLang \u{2014} EN"),
        )
    } else {
        (
            "TH",
            COLORREF(0x0081_B910), // #10B981 emerald
            format!("TrueLang \u{2014} {}", layout.short_code()),
        )
    }
}

/// Draws the rounded badge and centered text onto `color_bmp` and builds an `HICON`.
///
/// # Safety
/// `hdc`, `color_bmp`, and `bits_ptr` (pointing to `pixel_count` 32-bit pixels) must be valid.
#[allow(clippy::too_many_arguments)]
unsafe fn draw_badge_bitmap(
    hdc: windows::Win32::Graphics::Gdi::HDC,
    color_bmp: windows::Win32::Graphics::Gdi::HBITMAP,
    size: i32,
    radius: i32,
    text: &str,
    bg_color: COLORREF,
    bits_ptr: *mut core::ffi::c_void,
    pixel_count: usize,
) -> (
    windows::core::Result<HICON>,
    windows::Win32::Graphics::Gdi::HBITMAP,
) {
    // SAFETY: Caller guarantees `hdc`, `color_bmp`, and `bits_ptr` are valid GDI/DIB handles.
    unsafe {
        let old_bmp = SelectObject(hdc, color_bmp.into());
        let brush = CreateSolidBrush(bg_color);
        let pen = CreatePen(PS_SOLID, 1, bg_color);
        let old_brush = SelectObject(hdc, brush.into());
        let old_pen = SelectObject(hdc, pen.into());
        let _ = RoundRect(hdc, 0, 0, size, size, radius, radius);
        let _ = SelectObject(hdc, old_brush);
        let _ = SelectObject(hdc, old_pen);
        let _ = DeleteObject(brush.into());
        let _ = DeleteObject(pen.into());

        let _ = SetBkMode(hdc, TRANSPARENT);
        let _ = SetTextColor(hdc, COLORREF(0x00FF_FFFF));

        let font_height = -((size * 10) / 16).max(9);
        let font = CreateFontW(
            font_height,
            0,
            0,
            0,
            i32::try_from(FW_BOLD.0).unwrap_or(700),
            0,
            0,
            0,
            FONT_CHARSET(0),
            FONT_OUTPUT_PRECISION(0),
            FONT_CLIP_PRECISION(0),
            FONT_QUALITY(0),
            0,
            w!("Segoe UI"),
        );
        let old_font = SelectObject(hdc, font.into());
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: size,
            bottom: size,
        };
        let mut text_utf16: Vec<u16> = text.encode_utf16().collect();
        let _ = DrawTextW(
            hdc,
            &mut text_utf16,
            &raw mut rect,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        let _ = SelectObject(hdc, old_font);
        let _ = DeleteObject(font.into());
        let _ = SelectObject(hdc, old_bmp);

        // GDI leaves alpha at 0x00; mark all non-transparent badge/text pixels opaque (0xFF).
        let pixels = std::slice::from_raw_parts_mut(bits_ptr.cast::<u32>(), pixel_count);
        for px in pixels {
            if (*px & 0x00FF_FFFF) != 0 {
                *px |= 0xFF00_0000;
            }
        }

        let mask_bmp = CreateBitmap(size, size, 1, 1, None);
        let icon_info = ICONINFO {
            fIcon: TRUE,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };
        let icon_res = CreateIconIndirect(&raw const icon_info);
        (icon_res, mask_bmp)
    }
}

/// Renders a crisp `size x size` dynamic badge `HICON` using `CreateDIBSection`, `DrawTextW`, and `CreateIconIndirect`.
pub fn create_badge_icon(layout: LayoutId, paused: bool, size: i32) -> Result<HICON> {
    let size = size.clamp(16, 64);
    let (text, bg_color, _) = badge_spec(layout, paused);

    // SAFETY: `CreateCompatibleDC(None)` creates a memory DC compatible with the screen.
    let hdc = unsafe { CreateCompatibleDC(None) };
    if hdc.is_invalid() {
        bail!("CreateCompatibleDC failed");
    }

    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: u32::try_from(size_of::<BITMAPINFOHEADER>()).unwrap_or(40),
            biWidth: size,
            biHeight: -size, // top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let mut bits_ptr: *mut core::ffi::c_void = core::ptr::null_mut();
    // SAFETY: `hdc` is valid, `bmi` describes a 32bpp top-down DIB, and `bits_ptr` receives the pixel buffer.
    let color_bmp = unsafe {
        CreateDIBSection(
            Some(hdc),
            &raw const bmi,
            DIB_RGB_COLORS,
            &raw mut bits_ptr,
            None,
            0,
        )
    }
    .context("CreateDIBSection failed")?;

    if bits_ptr.is_null() {
        // SAFETY: `color_bmp` and `hdc` are valid handles being cleaned up on error.
        unsafe {
            let _ = DeleteObject(color_bmp.into());
            let _ = DeleteDC(hdc);
        }
        bail!("CreateDIBSection returned null pixel buffer");
    }

    let pixel_count = usize::try_from(size * size).unwrap_or(256);
    // SAFETY: `bits_ptr` points to `pixel_count` 32-bit pixels owned by `color_bmp`.
    unsafe {
        std::slice::from_raw_parts_mut(bits_ptr.cast::<u32>(), pixel_count).fill(0);
    }

    let radius = (size / 4).max(3);
    let (hicon, mask_bmp) = unsafe {
        draw_badge_bitmap(
            hdc,
            color_bmp,
            size,
            radius,
            text,
            bg_color,
            bits_ptr,
            pixel_count,
        )
    };

    // SAFETY: `CreateIconIndirect` copies the bitmaps; both bitmaps and the memory DC must be freed.
    unsafe {
        let _ = DeleteObject(color_bmp.into());
        if !mask_bmp.is_invalid() {
            let _ = DeleteObject(mask_bmp.into());
        }
        let _ = DeleteDC(hdc);
    }

    let icon = hicon.context("CreateIconIndirect failed")?;
    if icon.is_invalid() {
        bail!("CreateIconIndirect returned invalid HICON");
    }
    Ok(icon)
}

fn destroy_previous_dynamic_icon(replacement: Option<HICON>) {
    let prev = {
        let mut guard = DYNAMIC_TRAY_ICON
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let old = guard.take();
        if let Some(icon) = replacement {
            *guard = Some(icon.0 as isize);
        }
        old
    };
    if let Some(old_raw) = prev {
        let old_icon = HICON(old_raw as *mut core::ffi::c_void);
        if !old_icon.is_invalid() {
            // SAFETY: `old_icon` was created by `create_badge_icon` (`CreateIconIndirect`) and is no longer referenced by `NOTIFYICONDATAW`.
            let _ = unsafe { DestroyIcon(old_icon) };
        }
    }
}

fn fill_tip(tip: &mut [u16; 128], text: &str) {
    tip.fill(0);
    for (dst, src) in tip.iter_mut().take(127).zip(text.encode_utf16()) {
        *dst = src;
    }
}

fn apply_tray_indicator(hwnd: HWND, layout: LayoutId, paused: bool) {
    // SAFETY: `GetSystemMetrics` has no preconditions.
    let cx = unsafe { GetSystemMetrics(SM_CXSMICON) };
    // SAFETY: `GetSystemMetrics` has no preconditions.
    let cy = unsafe { GetSystemMetrics(SM_CYSMICON) };
    let size = cx.max(cy).max(16);

    let Ok(new_icon) = create_badge_icon(layout, paused, size) else {
        return;
    };
    let (_, _, tip_text) = badge_spec(layout, paused);
    let mut tip = [0u16; 128];
    fill_tip(&mut tip, &tip_text);

    let nid = NOTIFYICONDATAW {
        cbSize: u32::try_from(size_of::<NOTIFYICONDATAW>()).unwrap_or(0),
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        uFlags: NIF_ICON | NIF_TIP,
        hIcon: new_icon,
        szTip: tip,
        ..Default::default()
    };
    // SAFETY: `nid` is initialized with `cbSize` and `hIcon` is valid during `Shell_NotifyIconW`.
    let updated = unsafe { Shell_NotifyIconW(NIM_MODIFY, &raw const nid) }.as_bool();
    if updated {
        destroy_previous_dynamic_icon(Some(new_icon));
    } else {
        // SAFETY: `new_icon` was not accepted by `Shell_NotifyIconW`, so destroy it immediately.
        let _ = unsafe { DestroyIcon(new_icon) };
    }
}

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
    hwnd_raw: isize,
    join: Option<JoinHandle<()>>,
}

impl TrayThread {
    /// Spawns the tray window thread and registers the `Shell_NotifyIconW` icon.
    pub fn start(sender: TraySenderSlot) -> Result<Self> {
        *TRAY_SENDER.lock().expect("tray sender mutex poisoned") = Some(sender);

        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(u32, isize)>>(1);
        let join = thread::Builder::new()
            .name(String::from("truelang-tray"))
            .spawn(move || tray_thread_main(&ready_tx))
            .context("failed to spawn system tray thread")?;

        match ready_rx.recv() {
            Ok(Ok((thread_id, hwnd_raw))) => Ok(Self {
                thread_id,
                hwnd_raw,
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

    /// Posts a non-blocking indicator update to the tray thread.
    pub fn update_indicator(&self, layout: LayoutId, paused: bool) {
        let encoded = encode_indicator(layout, paused);
        CURRENT_INDICATOR.store(encoded, Ordering::Relaxed);
        let hwnd = HWND(self.hwnd_raw as *mut core::ffi::c_void);
        if !hwnd.is_invalid() {
            // SAFETY: `hwnd` belongs to the tray message-loop thread and `WM_TRAY_UPDATE_INDICATOR` is handled in `tray_wnd_proc`.
            let _ = unsafe {
                PostMessageW(
                    Some(hwnd),
                    WM_TRAY_UPDATE_INDICATOR,
                    WPARAM(usize::from(encoded)),
                    LPARAM(0),
                )
            };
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

fn tray_thread_main(ready_tx: &mpsc::SyncSender<Result<(u32, isize)>>) {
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

    let (layout, paused) = decode_indicator(CURRENT_INDICATOR.load(Ordering::Relaxed));
    apply_tray_indicator(hwnd, layout, paused);

    let _ = ready_tx.send(Ok((tid, hwnd.0 as isize)));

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
    destroy_previous_dynamic_icon(None);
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
        let (layout, paused) = decode_indicator(CURRENT_INDICATOR.load(Ordering::Relaxed));
        apply_tray_indicator(hwnd, layout, paused);
        return LRESULT(0);
    }

    if msg == WM_TRAY_UPDATE_INDICATOR {
        let encoded = u8::try_from(wparam.0 & 0xFF).unwrap_or(0);
        let (layout, paused) = decode_indicator(encoded);
        apply_tray_indicator(hwnd, layout, paused);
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

    #[test]
    fn creates_valid_dynamic_badge_hicons_for_en_th_and_paused() {
        for (layout, paused, expected_text, expected_tip) in [
            (LayoutId::EnUs, false, "EN", "TrueLang \u{2014} EN"),
            (LayoutId::ThKedmanee, false, "TH", "TrueLang \u{2014} TH-K"),
            (
                LayoutId::ThPattachote,
                false,
                "TH",
                "TrueLang \u{2014} TH-P",
            ),
            (LayoutId::EnUs, true, "II", "TrueLang \u{2014} Paused"),
        ] {
            let (text, _, tip) = badge_spec(layout, paused);
            assert_eq!(text, expected_text);
            assert_eq!(tip, expected_tip);

            for size in [16, 32] {
                let hicon = create_badge_icon(layout, paused, size)
                    .expect("badge icon creation should succeed");
                assert!(!hicon.is_invalid());
                // SAFETY: `hicon` was returned by `create_badge_icon` and is destroyed after assertion.
                let destroyed = unsafe { DestroyIcon(hicon) };
                assert!(destroyed.is_ok());
            }
        }
    }
}
