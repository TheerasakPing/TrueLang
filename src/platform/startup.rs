//! Windows startup registry (`Run` key) integration.

use anyhow::{Context, Result};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegDeleteValueW, RegOpenKeyExW,
    RegSetValueExW,
};
use windows::core::{PCWSTR, w};

const RUN_KEY_PATH: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const VALUE_NAME: PCWSTR = w!("RightLang");

/// RAII wrapper that closes an open [`HKEY`] when dropped.
struct RegKeyGuard(HKEY);

impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0.0.is_null() {
            // SAFETY: `self.0` is a valid registry key handle owned by this guard.
            let _ = unsafe { RegCloseKey(self.0) };
        }
    }
}

/// Formats an executable path as a quoted Windows `Run` registry value.
#[must_use]
pub fn format_startup_command(exe_path: &str) -> String {
    format!("\"{exe_path}\"")
}

/// Encodes a Rust string as null-terminated UTF-16 bytes for `REG_SZ`.
#[must_use]
pub fn encode_reg_sz(value: &str) -> Vec<u8> {
    value
        .encode_utf16()
        .chain(std::iter::once(0))
        .flat_map(u16::to_le_bytes)
        .collect()
}

/// Enables or disables launching `RightLang` on Windows startup.
pub fn set_launch_on_startup(enabled: bool) -> Result<()> {
    let mut hkey = HKEY::default();
    // SAFETY: `RUN_KEY_PATH` is a static null-terminated UTF-16 string and `hkey` is a valid out-ptr.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            RUN_KEY_PATH,
            Some(0),
            KEY_SET_VALUE,
            &raw mut hkey,
        )
    };
    status
        .ok()
        .context("failed to open HKCU Run registry key")?;
    let _guard = RegKeyGuard(hkey);

    if enabled {
        let exe = std::env::current_exe().context("failed to resolve current executable path")?;
        let exe_str = exe
            .to_str()
            .context("current executable path is not valid UTF-8")?;
        let cmd = format_startup_command(exe_str);
        let bytes = encode_reg_sz(&cmd);

        // SAFETY: `hkey` is open with `KEY_SET_VALUE`, `VALUE_NAME` is static UTF-16, and `bytes` is valid `REG_SZ`.
        unsafe { RegSetValueExW(hkey, VALUE_NAME, Some(0), REG_SZ, Some(&bytes)) }
            .ok()
            .context("failed to write RightLang startup registry value")?;
    } else {
        // SAFETY: `hkey` is open with `KEY_SET_VALUE` and `VALUE_NAME` is static UTF-16.
        let del = unsafe { RegDeleteValueW(hkey, VALUE_NAME) };
        if del != ERROR_SUCCESS && del != ERROR_FILE_NOT_FOUND {
            del.ok()
                .context("failed to delete RightLang startup registry value")?;
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_quoted_startup_command() {
        assert_eq!(
            format_startup_command(r"C:\Program Files\RightLang\rightlang.exe"),
            r#""C:\Program Files\RightLang\rightlang.exe""#
        );
    }

    #[test]
    fn encodes_reg_sz_with_null_terminator() {
        let bytes = encode_reg_sz("AB");
        assert_eq!(bytes, vec![0x41, 0x00, 0x42, 0x00, 0x00, 0x00]);
    }
}
