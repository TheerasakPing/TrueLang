//! Lightweight non-activating Win32 floating HUD pill for live conversion/layout feedback.

use std::mem::size_of;
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};

use anyhow::{Context, Result, bail};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, ClientToScreen, CreateFontW, CreateRoundRectRgn, CreateSolidBrush, DT_END_ELLIPSIS,
    DT_LEFT, DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW, EndPaint, FONT_CHARSET,
    FONT_CLIP_PRECISION, FONT_OUTPUT_PRECISION, FONT_QUALITY, FW_NORMAL, FW_SEMIBOLD, FillRect,
    FrameRect, GetDC, GetDeviceCaps, GetMonitorInfoW, HBRUSH, HFONT, HMONITOR, InvalidateRect,
    LOGPIXELSX, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, MonitorFromWindow,
    PAINTSTRUCT, ReleaseDC, SelectObject, SetBkMode, SetTextColor, SetWindowRgn, TRANSPARENT,
};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GUITHREADINFO, GetCursorPos,
    GetForegroundWindow, GetGUIThreadInfo, GetMessageW, GetWindowThreadProcessId, HWND_TOPMOST,
    KillTimer, LWA_ALPHA, MA_NOACTIVATE, PostMessageW, PostThreadMessageW, RegisterClassW,
    SPI_GETWORKAREA, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_SHOWWINDOW,
    SetLayeredWindowAttributes, SetTimer, SetWindowPos, ShowWindow, SystemParametersInfoW,
    TranslateMessage, WM_DESTROY, WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_PAINT, WM_QUIT, WM_TIMER,
    WM_USER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::w;

use crate::models::HudPosition;

const BASE_DPI: u32 = 96;
const HUD_BASE_WIDTH: i32 = 256;
const HUD_BASE_HEIGHT: i32 = 56;
const HUD_BASE_MARGIN: i32 = 16;
const HUD_BASE_CARET_OFFSET_Y: i32 = 8;
const HUD_BASE_CORNER_RADIUS: i32 = 10;
const HUD_BASE_ACCENT_WIDTH: i32 = 4;
const HUD_BASE_PAD_X: i32 = 14;
const HUD_BASE_PAD_RIGHT: i32 = 12;
const HUD_BASE_TITLE_TOP: i32 = 8;
const HUD_BASE_TITLE_BOTTOM: i32 = 30;
const HUD_BASE_SUB_TOP: i32 = 29;
const HUD_BASE_SUB_BOTTOM: i32 = 48;
const HUD_BASE_TITLE_FONT: i32 = 16;
const HUD_BASE_SUB_FONT: i32 = 14;
const HUD_DURATION_MS: u32 = 1300;
const HUD_TIMER_ID: usize = 1;
const WM_APP_SHOW_HUD: u32 = WM_USER + 10;

/// Scales a 96-DPI logical pixel measurement to the target monitor DPI.
#[must_use]
pub fn scale_px(base: i32, dpi: u32) -> i32 {
    let effective_dpi = if dpi == 0 { BASE_DPI } else { dpi };
    let dpi_i32 = i32::try_from(effective_dpi).unwrap_or(96);
    (base.saturating_mul(dpi_i32) + 48) / 96
}

/// DPI-scaled layout metrics for the floating HUD pill.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HudMetrics {
    pub width: i32,
    pub height: i32,
    pub margin: i32,
    pub caret_offset_y: i32,
    pub corner_radius: i32,
    pub accent_width: i32,
    pub pad_x: i32,
    pub pad_right: i32,
    pub title_top: i32,
    pub title_bottom: i32,
    pub sub_top: i32,
    pub sub_bottom: i32,
    pub title_font_height: i32,
    pub sub_font_height: i32,
}

impl HudMetrics {
    /// Computes all HUD dimensions and typography sizes for `dpi`.
    #[must_use]
    pub fn for_dpi(dpi: u32) -> Self {
        Self {
            width: scale_px(HUD_BASE_WIDTH, dpi),
            height: scale_px(HUD_BASE_HEIGHT, dpi),
            margin: scale_px(HUD_BASE_MARGIN, dpi),
            caret_offset_y: scale_px(HUD_BASE_CARET_OFFSET_Y, dpi),
            corner_radius: scale_px(HUD_BASE_CORNER_RADIUS, dpi),
            accent_width: scale_px(HUD_BASE_ACCENT_WIDTH, dpi).max(2),
            pad_x: scale_px(HUD_BASE_PAD_X, dpi),
            pad_right: scale_px(HUD_BASE_PAD_RIGHT, dpi),
            title_top: scale_px(HUD_BASE_TITLE_TOP, dpi),
            title_bottom: scale_px(HUD_BASE_TITLE_BOTTOM, dpi),
            sub_top: scale_px(HUD_BASE_SUB_TOP, dpi),
            sub_bottom: scale_px(HUD_BASE_SUB_BOTTOM, dpi),
            title_font_height: scale_px(HUD_BASE_TITLE_FONT, dpi),
            sub_font_height: scale_px(HUD_BASE_SUB_FONT, dpi),
        }
    }
}

#[derive(Debug, Clone, Default)]
struct HudContent {
    title: String,
    subtitle: String,
    position: HudPosition,
}

static HUD_STATE: Mutex<Option<Arc<Mutex<HudContent>>>> = Mutex::new(None);

/// Handle to the background Win32 floating HUD thread.
#[derive(Debug)]
pub struct HudThread {
    thread_id: u32,
    hwnd_raw: isize,
    state: Arc<Mutex<HudContent>>,
    join: Option<JoinHandle<()>>,
}

impl HudThread {
    /// Spawns the floating HUD message-loop thread and creates the hidden layered window.
    pub fn start() -> Result<Self> {
        let state = Arc::new(Mutex::new(HudContent::default()));
        *HUD_STATE.lock().expect("hud state mutex poisoned") = Some(Arc::clone(&state));

        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(u32, isize)>>(1);
        let join = thread::Builder::new()
            .name(String::from("truelang-hud"))
            .spawn(move || hud_thread_main(&ready_tx))
            .context("failed to spawn floating HUD thread")?;

        match ready_rx.recv() {
            Ok(Ok((thread_id, hwnd_raw))) => Ok(Self {
                thread_id,
                hwnd_raw,
                state,
                join: Some(join),
            }),
            Ok(Err(err)) => {
                let _ = join.join();
                *HUD_STATE.lock().expect("hud state mutex poisoned") = None;
                Err(err)
            }
            Err(_) => {
                let _ = join.join();
                *HUD_STATE.lock().expect("hud state mutex poisoned") = None;
                bail!("floating HUD thread exited before reporting readiness")
            }
        }
    }

    /// Updates the HUD text and shows the non-activating pill near the bottom-right corner.
    pub fn show(&self, title: &str, subtitle: &str) {
        self.show_at(title, subtitle, HudPosition::BottomRight);
    }

    /// Updates the HUD text and shows the non-activating pill at `position` for ~1.3 seconds.
    pub fn show_at(&self, title: &str, subtitle: &str, position: HudPosition) {
        {
            let mut guard = self.state.lock().expect("hud content mutex poisoned");
            title.clone_into(&mut guard.title);
            subtitle.clone_into(&mut guard.subtitle);
            guard.position = position;
        }
        let hwnd = HWND(self.hwnd_raw as *mut core::ffi::c_void);
        if !hwnd.is_invalid() && !hwnd.0.is_null() {
            // SAFETY: `hwnd` belongs to the HUD thread and `WM_APP_SHOW_HUD` is handled by `hud_wnd_proc`.
            let _ = unsafe { PostMessageW(Some(hwnd), WM_APP_SHOW_HUD, WPARAM(0), LPARAM(0)) };
        }
    }

    /// Signals `WM_QUIT` and joins the HUD thread.
    pub fn stop(&mut self) {
        if let Some(join) = self.join.take() {
            // SAFETY: `self.thread_id` is the Win32 thread ID running `GetMessageW`.
            let _ = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
            let _ = join.join();
        }
        *HUD_STATE.lock().expect("hud state mutex poisoned") = None;
    }
}

impl Drop for HudThread {
    fn drop(&mut self) {
        self.stop();
    }
}

fn hud_thread_main(ready_tx: &mpsc::SyncSender<Result<(u32, isize)>>) {
    // SAFETY: `GetCurrentThreadId` has no preconditions.
    let tid = unsafe { GetCurrentThreadId() };
    let class_name = w!("TrueLangFloatingHud");

    let wc = WNDCLASSW {
        lpfnWndProc: Some(hud_wnd_proc),
        lpszClassName: class_name,
        ..Default::default()
    };

    // SAFETY: `wc` is a valid `WNDCLASSW` with static `class_name` and `hud_wnd_proc`.
    unsafe {
        RegisterClassW(&raw const wc);
    }

    let ex_style = WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED;
    // SAFETY: `CreateWindowExW` creates a hidden popup layered window owned by this thread.
    let hwnd = match unsafe {
        CreateWindowExW(
            ex_style,
            class_name,
            w!("TrueLang HUD"),
            WS_POPUP,
            0,
            0,
            HUD_BASE_WIDTH,
            HUD_BASE_HEIGHT,
            None,
            None,
            None,
            None,
        )
    } {
        Ok(h) => h,
        Err(err) => {
            let _ = ready_tx.send(Err(err).context("CreateWindowExW failed for floating HUD"));
            return;
        }
    };

    // SAFETY: `hwnd` is a valid layered window created above.
    unsafe {
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 238, LWA_ALPHA);
        let rgn = CreateRoundRectRgn(
            0,
            0,
            HUD_BASE_WIDTH + 1,
            HUD_BASE_HEIGHT + 1,
            HUD_BASE_CORNER_RADIUS,
            HUD_BASE_CORNER_RADIUS,
        );
        if !rgn.is_invalid() {
            let _ = SetWindowRgn(hwnd, Some(rgn), false);
        }
    }

    let _ = ready_tx.send(Ok((tid, hwnd.0 as isize)));

    let mut msg = windows::Win32::UI::WindowsAndMessaging::MSG::default();
    // SAFETY: Standard Win32 message loop for this thread's HUD window.
    while unsafe { GetMessageW(&raw mut msg, None, 0, 0) }.as_bool() {
        unsafe {
            let _ = TranslateMessage(&raw const msg);
            DispatchMessageW(&raw const msg);
        }
    }

    // SAFETY: `hwnd` is owned by this thread and destroyed before exit.
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
}

/// Computes clamped `(x, y)` coordinates inside `work_area` for the given HUD placement.
#[must_use]
pub fn compute_hud_position_in_work_area(
    work_area: RECT,
    metrics: &HudMetrics,
    position: HudPosition,
    anchor: Option<(i32, i32)>,
) -> (i32, i32) {
    let max_x = (work_area.right - metrics.width).max(work_area.left);
    let max_y = (work_area.bottom - metrics.height).max(work_area.top);

    match position {
        HudPosition::BottomRight => {
            let x = (work_area.right - metrics.width - metrics.margin).max(work_area.left);
            let y = (work_area.bottom - metrics.height - metrics.margin).max(work_area.top);
            (x, y)
        }
        HudPosition::NearCaret => {
            if let Some((ax, ay)) = anchor {
                let x = ax.clamp(work_area.left, max_x);
                let below_y = ay + metrics.caret_offset_y;
                let y = if below_y + metrics.height <= work_area.bottom {
                    below_y
                } else {
                    (ay - metrics.height - metrics.caret_offset_y).max(work_area.top)
                };
                (x, y.clamp(work_area.top, max_y))
            } else {
                let x = (work_area.right - metrics.width - metrics.margin).max(work_area.left);
                let y = (work_area.bottom - metrics.height - metrics.margin).max(work_area.top);
                (x, y)
            }
        }
    }
}

fn primary_work_area() -> RECT {
    let mut work_area = RECT::default();
    // SAFETY: `work_area` is a valid `RECT` pointer for `SPI_GETWORKAREA`.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&raw mut work_area).cast()),
            windows::Win32::UI::WindowsAndMessaging::SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .is_ok();

    if ok {
        work_area
    } else {
        RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        }
    }
}

fn foreground_caret_screen_point() -> Option<POINT> {
    // SAFETY: `GetForegroundWindow` has no preconditions.
    let fg = unsafe { GetForegroundWindow() };
    if fg.0.is_null() {
        return None;
    }

    // SAFETY: `fg` is a non-null `HWND`.
    let tid = unsafe { GetWindowThreadProcessId(fg, None) };
    if tid == 0 {
        return None;
    }

    let mut gti = GUITHREADINFO {
        cbSize: u32::try_from(size_of::<GUITHREADINFO>()).unwrap_or(0),
        ..Default::default()
    };
    // SAFETY: `gti` is properly sized and initialized.
    if unsafe { GetGUIThreadInfo(tid, &raw mut gti) }.is_err() {
        return None;
    }
    if gti.hwndCaret.0.is_null()
        || (gti.rcCaret.right <= gti.rcCaret.left && gti.rcCaret.bottom <= gti.rcCaret.top)
    {
        return None;
    }

    let mut pt = POINT {
        x: gti.rcCaret.left,
        y: gti.rcCaret.bottom,
    };
    // SAFETY: `gti.hwndCaret` is non-null and `pt` is a valid `POINT` pointer.
    if unsafe { ClientToScreen(gti.hwndCaret, &raw mut pt) }.as_bool() {
        Some(pt)
    } else {
        None
    }
}

fn cursor_screen_point() -> Option<POINT> {
    let mut pt = POINT::default();
    // SAFETY: `pt` is a valid `POINT` pointer.
    if unsafe { GetCursorPos(&raw mut pt) }.is_ok() {
        Some(pt)
    } else {
        None
    }
}

fn monitor_work_area(hmonitor: HMONITOR) -> Option<RECT> {
    let mut mi = MONITORINFO {
        cbSize: u32::try_from(size_of::<MONITORINFO>()).unwrap_or(0),
        ..Default::default()
    };
    // SAFETY: `mi` is properly sized and initialized.
    if unsafe { GetMonitorInfoW(hmonitor, &raw mut mi) }.as_bool() {
        Some(mi.rcWork)
    } else {
        None
    }
}

fn window_dpi_fallback(hwnd: HWND) -> u32 {
    // SAFETY: `hwnd` is a valid HUD window handle.
    let win_dpi = unsafe { GetDpiForWindow(hwnd) };
    if win_dpi > 0 {
        return win_dpi;
    }

    // SAFETY: `GetDC(None)` returns the screen DC, released via `ReleaseDC`.
    let hdc = unsafe { GetDC(None) };
    if !hdc.is_invalid() {
        // SAFETY: `hdc` is a valid screen DC.
        let caps_dpi = unsafe { GetDeviceCaps(Some(hdc), LOGPIXELSX) };
        // SAFETY: `hdc` was acquired by `GetDC(None)`.
        unsafe {
            let _ = ReleaseDC(None, hdc);
        }
        if let Ok(dpi) = u32::try_from(caps_dpi)
            && dpi > 0
        {
            return dpi;
        }
    }

    BASE_DPI
}

fn monitor_dpi(hmonitor: HMONITOR, hwnd: HWND) -> u32 {
    let mut dpi_x = 0u32;
    let mut dpi_y = 0u32;
    // SAFETY: `hmonitor` is obtained from `MonitorFromPoint`/`MonitorFromWindow`.
    if unsafe { GetDpiForMonitor(hmonitor, MDT_EFFECTIVE_DPI, &raw mut dpi_x, &raw mut dpi_y) }
        .is_ok()
        && dpi_x > 0
    {
        return dpi_x;
    }
    window_dpi_fallback(hwnd)
}

fn resolve_hud_placement(hwnd: HWND, position: HudPosition) -> (i32, i32, HudMetrics) {
    let (hmonitor, anchor) = match position {
        HudPosition::NearCaret => {
            let pt = foreground_caret_screen_point().or_else(cursor_screen_point);
            let monitor_pt = pt.unwrap_or(POINT { x: 0, y: 0 });
            // SAFETY: `MonitorFromPoint` always returns a valid `HMONITOR` with `MONITOR_DEFAULTTONEAREST`.
            let hmon = unsafe { MonitorFromPoint(monitor_pt, MONITOR_DEFAULTTONEAREST) };
            (hmon, pt.map(|p| (p.x, p.y)))
        }
        HudPosition::BottomRight => {
            // SAFETY: `GetForegroundWindow` has no preconditions.
            let fg = unsafe { GetForegroundWindow() };
            let hmon = if fg.0.is_null() {
                // SAFETY: `MONITOR_DEFAULTTONEAREST` returns primary monitor for `(0, 0)`.
                unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTONEAREST) }
            } else {
                // SAFETY: `fg` is non-null.
                unsafe { MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST) }
            };
            (hmon, None)
        }
    };

    let work_area = monitor_work_area(hmonitor).unwrap_or_else(primary_work_area);
    let dpi = monitor_dpi(hmonitor, hwnd);
    let metrics = HudMetrics::for_dpi(dpi);
    let (x, y) = compute_hud_position_in_work_area(work_area, &metrics, position, anchor);
    (x, y, metrics)
}

unsafe extern "system" fn hud_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_APP_SHOW_HUD => {
            let position = HUD_STATE
                .lock()
                .expect("hud state mutex poisoned")
                .as_ref()
                .map(|s| s.lock().expect("hud content mutex poisoned").position)
                .unwrap_or_default();
            let (x, y, metrics) = resolve_hud_placement(hwnd, position);
            // SAFETY: `hwnd` is valid; `SWP_NOACTIVATE` prevents stealing focus from active app.
            unsafe {
                let rgn = CreateRoundRectRgn(
                    0,
                    0,
                    metrics.width + 1,
                    metrics.height + 1,
                    metrics.corner_radius,
                    metrics.corner_radius,
                );
                if !rgn.is_invalid() {
                    let _ = SetWindowRgn(hwnd, Some(rgn), false);
                }
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    x,
                    y,
                    metrics.width,
                    metrics.height,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                let _ = InvalidateRect(Some(hwnd), None, true);
                let _ = SetTimer(Some(hwnd), HUD_TIMER_ID, HUD_DURATION_MS, None);
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == HUD_TIMER_ID {
                // SAFETY: `hwnd` is valid; hide the HUD without activating any window.
                unsafe {
                    let _ = KillTimer(Some(hwnd), HUD_TIMER_ID);
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
            }
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(isize::try_from(MA_NOACTIVATE).unwrap_or(3)),
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            paint_hud(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => LRESULT(0),
        // SAFETY: `DefWindowProcW` handles all remaining standard window messages.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

unsafe fn create_hud_font(height: i32, weight: u32) -> HFONT {
    // SAFETY: Caller ensures GDI context is valid and deletes the returned `HFONT`.
    unsafe {
        CreateFontW(
            height,
            0,
            0,
            0,
            i32::try_from(weight).unwrap_or(400),
            0,
            0,
            0,
            FONT_CHARSET(0),
            FONT_OUTPUT_PRECISION(0),
            FONT_CLIP_PRECISION(0),
            FONT_QUALITY(0),
            0,
            w!("Segoe UI"),
        )
    }
}

fn paint_hud(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    // SAFETY: `BeginPaint` / `EndPaint` bracket GDI drawing on `hwnd`.
    let hdc = unsafe { BeginPaint(hwnd, &raw mut ps) };
    if hdc.is_invalid() {
        return;
    }

    let content = HUD_STATE
        .lock()
        .expect("hud state mutex poisoned")
        .as_ref()
        .map(|s| s.lock().expect("hud content mutex poisoned").clone())
        .unwrap_or_default();

    let dpi = window_dpi_fallback(hwnd);
    let metrics = HudMetrics::for_dpi(dpi);

    let full_rect = RECT {
        left: 0,
        top: 0,
        right: metrics.width,
        bottom: metrics.height,
    };
    let accent_rect = RECT {
        left: 0,
        top: 0,
        right: metrics.accent_width,
        bottom: metrics.height,
    };

    // SAFETY: GDI objects created here are deleted before `EndPaint`.
    unsafe {
        let bg_brush: HBRUSH = CreateSolidBrush(COLORREF(0x001B_1818));
        let border_brush: HBRUSH = CreateSolidBrush(COLORREF(0x0046_3F3F));
        let accent_brush: HBRUSH = CreateSolidBrush(COLORREF(0x00F6_823B));

        let _ = FillRect(hdc, &raw const full_rect, bg_brush);
        let _ = FillRect(hdc, &raw const accent_rect, accent_brush);
        let _ = FrameRect(hdc, &raw const full_rect, border_brush);

        let _ = DeleteObject(bg_brush.into());
        let _ = DeleteObject(border_brush.into());
        let _ = DeleteObject(accent_brush.into());

        let _ = SetBkMode(hdc, TRANSPARENT);

        let title_font = create_hud_font(metrics.title_font_height, FW_SEMIBOLD.0);
        let sub_font = create_hud_font(metrics.sub_font_height, FW_NORMAL.0);

        let old_font = SelectObject(hdc, title_font.into());
        let _ = SetTextColor(hdc, COLORREF(0x00F5_F4F4));
        let mut title_rect = RECT {
            left: metrics.pad_x,
            top: metrics.title_top,
            right: metrics.width - metrics.pad_right,
            bottom: metrics.title_bottom,
        };
        let mut title_utf16: Vec<u16> = content.title.encode_utf16().collect();
        let _ = DrawTextW(
            hdc,
            &mut title_utf16,
            &raw mut title_rect,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );

        let _ = SelectObject(hdc, sub_font.into());
        let _ = SetTextColor(hdc, COLORREF(0x00AA_A1A1));
        let mut sub_rect = RECT {
            left: metrics.pad_x,
            top: metrics.sub_top,
            right: metrics.width - metrics.pad_right,
            bottom: metrics.sub_bottom,
        };
        let mut sub_utf16: Vec<u16> = content.subtitle.encode_utf16().collect();
        let _ = DrawTextW(
            hdc,
            &mut sub_utf16,
            &raw mut sub_rect,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );

        let _ = SelectObject(hdc, old_font);
        let _ = DeleteObject(title_font.into());
        let _ = DeleteObject(sub_font.into());
        let _ = EndPaint(hwnd, &raw const ps);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpi_scaling_math_scales_metrics_proportionally() {
        let base = HudMetrics::for_dpi(96);
        assert_eq!(base.width, 256);
        assert_eq!(base.height, 56);
        assert_eq!(base.corner_radius, 10);
        assert_eq!(base.title_font_height, 16);

        let scale_150 = HudMetrics::for_dpi(144);
        assert_eq!(scale_150.width, 384);
        assert_eq!(scale_150.height, 84);
        assert_eq!(scale_150.corner_radius, 15);
        assert_eq!(scale_150.title_font_height, 24);
        assert_eq!(scale_150.pad_x, 21);

        let scale_200 = HudMetrics::for_dpi(192);
        assert_eq!(scale_200.width, 512);
        assert_eq!(scale_200.height, 112);

        // Zero DPI falls back to 96 DPI.
        assert_eq!(HudMetrics::for_dpi(0), base);
    }

    #[test]
    fn near_caret_clamps_within_target_monitor_work_area() {
        let metrics = HudMetrics::for_dpi(96);
        let work_area = RECT {
            left: 1920,
            top: 0,
            right: 3840,
            bottom: 1040,
        };

        // Normal caret inside secondary monitor places HUD just below caret.
        let (x, y) = compute_hud_position_in_work_area(
            work_area,
            &metrics,
            HudPosition::NearCaret,
            Some((2100, 300)),
        );
        assert_eq!(x, 2100);
        assert_eq!(y, 308);

        // Caret near right/bottom edge clamps horizontally and flips above caret vertically.
        let (x_edge, y_edge) = compute_hud_position_in_work_area(
            work_area,
            &metrics,
            HudPosition::NearCaret,
            Some((3800, 1010)),
        );
        assert_eq!(x_edge, 3840 - metrics.width);
        assert_eq!(y_edge, 1010 - metrics.height - metrics.caret_offset_y);
        assert!(x_edge >= work_area.left && x_edge + metrics.width <= work_area.right);
        assert!(y_edge >= work_area.top && y_edge + metrics.height <= work_area.bottom);

        // Anchor left/top outside work area clamps to work_area.left / work_area.top.
        let (x_min, y_min) = compute_hud_position_in_work_area(
            work_area,
            &metrics,
            HudPosition::NearCaret,
            Some((1800, -20)),
        );
        assert_eq!(x_min, 1920);
        assert_eq!(y_min, 0);
    }

    #[test]
    fn bottom_right_positions_with_margin_inside_work_area() {
        let metrics = HudMetrics::for_dpi(144);
        let work_area = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        let (x, y) =
            compute_hud_position_in_work_area(work_area, &metrics, HudPosition::BottomRight, None);
        assert_eq!(x, 1920 - metrics.width - metrics.margin);
        assert_eq!(y, 1040 - metrics.height - metrics.margin);
    }
}
