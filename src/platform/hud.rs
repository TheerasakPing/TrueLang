//! Lightweight non-activating Win32 floating HUD pill for live conversion/layout feedback.

use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};

use anyhow::{Context, Result, bail};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateRoundRectRgn, CreateSolidBrush, DT_END_ELLIPSIS, DT_LEFT,
    DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW, EndPaint, FONT_CHARSET,
    FONT_CLIP_PRECISION, FONT_OUTPUT_PRECISION, FONT_QUALITY, FW_NORMAL, FW_SEMIBOLD, FillRect,
    FrameRect, HBRUSH, HFONT, InvalidateRect, PAINTSTRUCT, SelectObject, SetBkMode, SetTextColor,
    SetWindowRgn, TRANSPARENT,
};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, HWND_TOPMOST,
    KillTimer, LWA_ALPHA, MA_NOACTIVATE, PostMessageW, PostThreadMessageW, RegisterClassW,
    SPI_GETWORKAREA, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_SHOWWINDOW,
    SetLayeredWindowAttributes, SetTimer, SetWindowPos, ShowWindow, SystemParametersInfoW,
    TranslateMessage, WM_DESTROY, WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_PAINT, WM_QUIT, WM_TIMER,
    WM_USER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::w;

const HUD_WIDTH: i32 = 256;
const HUD_HEIGHT: i32 = 56;
const HUD_MARGIN: i32 = 16;
const HUD_DURATION_MS: u32 = 1300;
const HUD_TIMER_ID: usize = 1;
const WM_APP_SHOW_HUD: u32 = WM_USER + 10;

#[derive(Debug, Clone, Default)]
struct HudContent {
    title: String,
    subtitle: String,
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
            .name(String::from("rightlang-hud"))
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

    /// Updates the HUD text and shows the non-activating pill for ~1.3 seconds.
    pub fn show(&self, title: &str, subtitle: &str) {
        {
            let mut guard = self.state.lock().expect("hud content mutex poisoned");
            title.clone_into(&mut guard.title);
            subtitle.clone_into(&mut guard.subtitle);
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
    let class_name = w!("RightLangFloatingHud");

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
            w!("RightLang HUD"),
            WS_POPUP,
            0,
            0,
            HUD_WIDTH,
            HUD_HEIGHT,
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
        let rgn = CreateRoundRectRgn(0, 0, HUD_WIDTH + 1, HUD_HEIGHT + 1, 10, 10);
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

fn compute_hud_position() -> (i32, i32) {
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
        let x = (work_area.right - HUD_WIDTH - HUD_MARGIN).max(work_area.left);
        let y = (work_area.bottom - HUD_HEIGHT - HUD_MARGIN).max(work_area.top);
        (x, y)
    } else {
        (100, 100)
    }
}

unsafe extern "system" fn hud_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_APP_SHOW_HUD => {
            let (x, y) = compute_hud_position();
            // SAFETY: `hwnd` is valid; `SWP_NOACTIVATE` prevents stealing focus from active app.
            unsafe {
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    x,
                    y,
                    HUD_WIDTH,
                    HUD_HEIGHT,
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

    let full_rect = RECT {
        left: 0,
        top: 0,
        right: HUD_WIDTH,
        bottom: HUD_HEIGHT,
    };
    let accent_rect = RECT {
        left: 0,
        top: 0,
        right: 4,
        bottom: HUD_HEIGHT,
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

        let title_font = create_hud_font(16, FW_SEMIBOLD.0);
        let sub_font = create_hud_font(14, FW_NORMAL.0);

        let old_font = SelectObject(hdc, title_font.into());
        let _ = SetTextColor(hdc, COLORREF(0x00F5_F4F4));
        let mut title_rect = RECT {
            left: 14,
            top: 8,
            right: HUD_WIDTH - 12,
            bottom: 30,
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
            left: 14,
            top: 29,
            right: HUD_WIDTH - 12,
            bottom: 48,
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
