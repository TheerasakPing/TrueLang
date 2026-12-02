//! `SendInput` text injection and clipboard-backed selection replacement.

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::{copy_nonoverlapping, null_mut};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, SendInput,
    VIRTUAL_KEY, VK_BACK, VK_CONTROL, VK_RETURN, VK_TAB,
};

const VK_C: VIRTUAL_KEY = VIRTUAL_KEY(0x43);
const VK_V: VIRTUAL_KEY = VIRTUAL_KEY(0x56);
const CF_UNICODETEXT: u32 = 13;
const GMEM_MOVEABLE: u32 = 0x0002;

mod clipboard_ffi {
    use std::ffi::c_void;

    #[link(name = "user32")]
    unsafe extern "system" {
        pub(super) fn OpenClipboard(hwnd_new_owner: *mut c_void) -> i32;
        pub(super) fn CloseClipboard() -> i32;
        pub(super) fn EmptyClipboard() -> i32;
        pub(super) fn GetClipboardData(format: u32) -> *mut c_void;
        pub(super) fn SetClipboardData(format: u32, mem: *mut c_void) -> *mut c_void;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub(super) fn GlobalAlloc(flags: u32, bytes: usize) -> *mut c_void;
        pub(super) fn GlobalLock(mem: *mut c_void) -> *mut c_void;
        pub(super) fn GlobalUnlock(mem: *mut c_void) -> i32;
        pub(super) fn GlobalSize(mem: *mut c_void) -> usize;
    }
}

struct ClipboardGuard;

impl ClipboardGuard {
    fn open() -> Result<Self> {
        for attempt in 0..5 {
            // SAFETY: Passing null associates the open clipboard with the current task.
            if unsafe { clipboard_ffi::OpenClipboard(null_mut()) } != 0 {
                return Ok(Self);
            }
            if attempt < 4 {
                thread::sleep(Duration::from_millis(10));
            }
        }
        bail!("OpenClipboard failed after retries")
    }
}

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        // SAFETY: `ClipboardGuard` is only constructed after a successful `OpenClipboard`.
        unsafe {
            clipboard_ffi::CloseClipboard();
        }
    }
}

struct GlobalLockGuard {
    handle: *mut c_void,
    ptr: *mut c_void,
}

impl GlobalLockGuard {
    unsafe fn lock(handle: *mut c_void) -> Option<Self> {
        // SAFETY: Caller guarantees `handle` is a valid global memory handle.
        let ptr = unsafe { clipboard_ffi::GlobalLock(handle) };
        if ptr.is_null() {
            None
        } else {
            Some(Self { handle, ptr })
        }
    }
}

impl Drop for GlobalLockGuard {
    fn drop(&mut self) {
        // SAFETY: `self.handle` was locked by `GlobalLock` in `GlobalLockGuard::lock`.
        unsafe {
            clipboard_ffi::GlobalUnlock(self.handle);
        }
    }
}

/// Encodes a UTF-8 string into UTF-16 code units (preserving surrogate pairs for Emoji).
#[must_use]
pub fn encode_utf16(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn vk_input(vk: VIRTUAL_KEY, key_up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if key_up {
                    KEYEVENTF_KEYUP
                } else {
                    windows::Win32::UI::Input::KeyboardAndMouse::KEYBD_EVENT_FLAGS::default()
                },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn unicode_input(code_unit: u16, key_up: bool) -> INPUT {
    let mut flags = KEYEVENTF_UNICODE;
    if key_up {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(0),
                wScan: code_unit,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Builds the `SendInput` sequence for deleting `backspace_count` chars and typing `replacement`.
#[must_use]
pub fn build_replace_inputs(backspace_count: usize, replacement: &str) -> Vec<INPUT> {
    let mut inputs = Vec::with_capacity((backspace_count + replacement.len()) * 2);

    for _ in 0..backspace_count {
        inputs.push(vk_input(VK_BACK, false));
        inputs.push(vk_input(VK_BACK, true));
    }

    for ch in replacement.chars() {
        match ch {
            '\r' | '\n' => {
                inputs.push(vk_input(VK_RETURN, false));
                inputs.push(vk_input(VK_RETURN, true));
            }
            '\t' => {
                inputs.push(vk_input(VK_TAB, false));
                inputs.push(vk_input(VK_TAB, true));
            }
            _ => {
                let mut buf = [0u16; 2];
                for &mut unit in ch.encode_utf16(&mut buf) {
                    inputs.push(unicode_input(unit, false));
                    inputs.push(unicode_input(unit, true));
                }
            }
        }
    }

    inputs
}

fn send_inputs(inputs: &[INPUT]) -> Result<()> {
    if inputs.is_empty() {
        return Ok(());
    }
    let cb_size = i32::try_from(size_of::<INPUT>()).context("INPUT size overflow")?;
    // SAFETY: `inputs` is a contiguous slice of initialized `INPUT` structs with exact `cb_size`.
    let sent = unsafe { SendInput(inputs, cb_size) };
    if sent as usize != inputs.len() {
        bail!("SendInput sent {sent} of {} events", inputs.len());
    }
    Ok(())
}

fn send_ctrl_chord(vk: VIRTUAL_KEY) -> Result<()> {
    let inputs = [
        vk_input(VK_CONTROL, false),
        vk_input(vk, false),
        vk_input(vk, true),
        vk_input(VK_CONTROL, true),
    ];
    send_inputs(&inputs)
}

/// Replaces `backspace_count` preceding characters with `replacement` using `SendInput`.
pub fn replace_text(backspace_count: usize, replacement: &str) -> Result<()> {
    let inputs = build_replace_inputs(backspace_count, replacement);
    send_inputs(&inputs)
}

fn read_clipboard_text() -> Result<Option<String>> {
    let _clip = ClipboardGuard::open()?;
    // SAFETY: Clipboard is open via `_clip`.
    let handle = unsafe { clipboard_ffi::GetClipboardData(CF_UNICODETEXT) };
    if handle.is_null() {
        return Ok(None);
    }

    // SAFETY: `handle` is a non-null `CF_UNICODETEXT` global handle owned by the clipboard.
    let size_bytes = unsafe { clipboard_ffi::GlobalSize(handle) };
    let max_u16s = size_bytes / size_of::<u16>();
    if max_u16s == 0 {
        return Ok(None);
    }

    // SAFETY: `handle` is valid while clipboard is open.
    let Some(lock) = (unsafe { GlobalLockGuard::lock(handle) }) else {
        return Ok(None);
    };

    // SAFETY: `lock.ptr` points to at least `max_u16s` `u16` elements.
    let slice = unsafe { std::slice::from_raw_parts(lock.ptr.cast::<u16>(), max_u16s) };
    let nul_pos = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    if nul_pos == 0 {
        return Ok(None);
    }
    Ok(Some(String::from_utf16_lossy(&slice[..nul_pos])))
}

fn write_clipboard_text(text: &str) -> Result<()> {
    let utf16: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_len = utf16.len() * size_of::<u16>();

    // SAFETY: `GMEM_MOVEABLE` allocation of `byte_len` bytes.
    let hmem = unsafe { clipboard_ffi::GlobalAlloc(GMEM_MOVEABLE, byte_len) };
    if hmem.is_null() {
        bail!("GlobalAlloc failed for clipboard text");
    }

    {
        // SAFETY: `hmem` was just allocated by `GlobalAlloc`.
        let Some(lock) = (unsafe { GlobalLockGuard::lock(hmem) }) else {
            bail!("GlobalLock failed for clipboard text");
        };
        // SAFETY: `lock.ptr` has `byte_len` writable bytes and `utf16` has `utf16.len()` `u16`s.
        unsafe {
            copy_nonoverlapping(utf16.as_ptr(), lock.ptr.cast::<u16>(), utf16.len());
        }
    }

    let _clip = ClipboardGuard::open()?;
    // SAFETY: Clipboard is open via `_clip`.
    if unsafe { clipboard_ffi::EmptyClipboard() } == 0 {
        bail!("EmptyClipboard failed");
    }
    // SAFETY: Clipboard is open and `hmem` is unlocked; ownership transfers to OS on success.
    let res = unsafe { clipboard_ffi::SetClipboardData(CF_UNICODETEXT, hmem) };
    if res.is_null() {
        bail!("SetClipboardData failed");
    }
    let _ = HWND::default();
    Ok(())
}

/// Copies the current selection (`Ctrl+C`), transforms it, and pastes it back (`Ctrl+V`).
pub fn replace_selection(transform: &dyn Fn(&str) -> String) -> Result<Option<String>> {
    send_ctrl_chord(VK_C).context("failed to send Ctrl+C")?;
    thread::sleep(Duration::from_millis(45));

    let Some(selected) = read_clipboard_text()? else {
        return Ok(None);
    };
    if selected.is_empty() {
        return Ok(None);
    }

    let converted = transform(&selected);
    write_clipboard_text(&converted)?;
    send_ctrl_chord(VK_V).context("failed to send Ctrl+V")?;
    Ok(Some(converted))
}

/// Reads `CF_UNICODETEXT` from the clipboard, transforms it, writes it back, and pastes (`Ctrl+V`).
pub fn paste_transformed(
    transform: &mut dyn FnMut(&str) -> Option<(String, crate::models::LayoutId)>,
) -> Result<Option<(String, String, crate::models::LayoutId)>> {
    let Some(original) = read_clipboard_text()? else {
        return Ok(None);
    };
    if original.is_empty() {
        return Ok(None);
    }

    let Some((converted, target_layout)) = transform(&original) else {
        return Ok(None);
    };

    write_clipboard_text(&converted)?;
    send_ctrl_chord(VK_V).context("failed to send Ctrl+V")?;
    Ok(Some((original, converted, target_layout)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_thai_and_emoji_surrogate_pairs() {
        let units = encode_utf16("ก😀");
        // 'ก' (U+0E01) -> 1 code unit; '😀' (U+1F600) -> 2 surrogate code units.
        assert_eq!(units, vec![0x0E01, 0xD83D, 0xDE00]);
    }

    #[test]
    fn builds_backspaces_followed_by_unicode_events() {
        let inputs = build_replace_inputs(2, "ก");
        // 2 backspaces (4 events) + 1 UTF-16 unit (2 events) = 6 events.
        assert_eq!(inputs.len(), 6);
        // SAFETY: All elements were initialized as `INPUT_KEYBOARD`.
        unsafe {
            assert_eq!(inputs[0].Anonymous.ki.wVk, VK_BACK);
            assert_eq!(
                inputs[0].Anonymous.ki.dwFlags,
                windows::Win32::UI::Input::KeyboardAndMouse::KEYBD_EVENT_FLAGS::default()
            );
            assert_eq!(inputs[1].Anonymous.ki.wVk, VK_BACK);
            assert_eq!(inputs[1].Anonymous.ki.dwFlags, KEYEVENTF_KEYUP);
            assert_eq!(inputs[4].Anonymous.ki.wScan, 0x0E01);
            assert_eq!(inputs[4].Anonymous.ki.dwFlags, KEYEVENTF_UNICODE);
            assert_eq!(
                inputs[5].Anonymous.ki.dwFlags,
                KEYEVENTF_UNICODE | KEYEVENTF_KEYUP
            );
        }
    }

    #[test]
    fn builds_virtual_keys_for_enter_and_tab_boundaries() {
        let inputs = build_replace_inputs(1, "ก\r\t");
        // 1 backspace (2) + 'ก' (2) + '\r' (2) + '\t' (2) = 8 events.
        assert_eq!(inputs.len(), 8);
        // SAFETY: All elements were initialized as `INPUT_KEYBOARD`.
        unsafe {
            assert_eq!(inputs[4].Anonymous.ki.wVk, VK_RETURN);
            assert_eq!(inputs[5].Anonymous.ki.wVk, VK_RETURN);
            assert_eq!(inputs[5].Anonymous.ki.dwFlags, KEYEVENTF_KEYUP);
            assert_eq!(inputs[6].Anonymous.ki.wVk, VK_TAB);
            assert_eq!(inputs[7].Anonymous.ki.wVk, VK_TAB);
            assert_eq!(inputs[7].Anonymous.ki.dwFlags, KEYEVENTF_KEYUP);
        }
    }
}
