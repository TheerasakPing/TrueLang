//! Background GitHub Releases update checker for `TrueLang`.

use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

/// Public GitHub Releases page for manual download.
pub const RELEASES_PAGE_URL: &str = "https://github.com/TheerasakPing/TrueLang/releases";

/// GitHub REST API endpoint for the latest release metadata.
pub const LATEST_RELEASE_API_URL: &str =
    "https://api.github.com/repos/TheerasakPing/TrueLang/releases/latest";

/// Current crate version embedded at compile time.
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Live status of the background update check.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum UpdateStatus {
    #[default]
    Idle,
    Checking,
    UpToDate,
    UpdateAvailable {
        latest_tag: String,
        url: String,
    },
    Error(String),
}

/// Parses `(tag_name, html_url)` from a GitHub Releases `/latest` JSON payload.
pub fn parse_latest_release_tag(json_body: &str) -> Result<(String, String), String> {
    let value: serde_json::Value =
        serde_json::from_str(json_body).map_err(|err| format!("Invalid JSON: {err}"))?;
    let tag = value
        .get("tag_name")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| String::from("Missing tag_name in release response"))?;
    let url = value
        .get("html_url")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(RELEASES_PAGE_URL);
    Ok((tag.to_owned(), url.to_owned()))
}

fn parse_semver_triplet(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

/// Returns `true` if `latest_tag` is strictly newer than `current_version`.
#[must_use]
pub fn is_newer_version(latest_tag: &str, current_version: &str) -> bool {
    match (
        parse_semver_triplet(latest_tag),
        parse_semver_triplet(current_version),
    ) {
        (Some(latest), Some(current)) => latest > current,
        _ => false,
    }
}

/// Performs a synchronous GitHub Releases check using `curl.exe`.
#[must_use]
pub fn check_latest_release_blocking() -> UpdateStatus {
    let mut cmd = Command::new("curl.exe");
    cmd.args([
        "-fsSL",
        "-H",
        "User-Agent: TrueLang",
        LATEST_RELEASE_API_URL,
    ]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = match cmd.output() {
        Ok(out) => out,
        Err(err) => return UpdateStatus::Error(format!("curl failed: {err}")),
    };

    if !output.status.success() {
        return UpdateStatus::Error(format!("HTTP check failed ({})", output.status));
    }

    let body = String::from_utf8_lossy(&output.stdout);
    match parse_latest_release_tag(&body) {
        Ok((tag, url)) => {
            if is_newer_version(&tag, CURRENT_VERSION) {
                UpdateStatus::UpdateAvailable {
                    latest_tag: tag,
                    url,
                }
            } else {
                UpdateStatus::UpToDate
            }
        }
        Err(err) => UpdateStatus::Error(err),
    }
}

/// Spawns a background thread to check GitHub Releases and write the result into `status`.
pub fn spawn_update_check(status: Arc<Mutex<UpdateStatus>>) {
    {
        let mut guard = status.lock().expect("update status mutex poisoned");
        if *guard == UpdateStatus::Checking {
            return;
        }
        *guard = UpdateStatus::Checking;
    }

    let _ = thread::Builder::new()
        .name(String::from("truelang-updater"))
        .spawn(move || {
            let result = check_latest_release_blocking();
            let mut guard = status.lock().expect("update status mutex poisoned");
            *guard = result;
        });
}

/// Opens the GitHub Releases page in the user's default browser.
pub fn open_releases_page(url: Option<&str>) {
    let target = url.unwrap_or(RELEASES_PAGE_URL);
    let mut cmd = Command::new("cmd");
    cmd.args(["/C", "start", target]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let _ = cmd.spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_github_release_json() {
        let json = r#"{
            "tag_name": "v0.2.0",
            "html_url": "https://github.com/TheerasakPing/TrueLang/releases/tag/v0.2.0"
        }"#;
        let (tag, url) = parse_latest_release_tag(json).expect("should parse");
        assert_eq!(tag, "v0.2.0");
        assert_eq!(
            url,
            "https://github.com/TheerasakPing/TrueLang/releases/tag/v0.2.0"
        );
    }

    #[test]
    fn compares_semver_tags_correctly() {
        assert!(is_newer_version("v0.2.0", "0.1.0"));
        assert!(is_newer_version("v1.0.0", "0.9.9"));
        assert!(!is_newer_version("v0.1.0", "0.1.0"));
        assert!(!is_newer_version("v0.0.9", "0.1.0"));
    }
}
