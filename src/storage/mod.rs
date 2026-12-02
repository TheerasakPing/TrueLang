//! JSON persistence for configuration, analytics/history, and import/export.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result, bail};
use chrono::{DateTime, Utc};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::models::{Config, CorrectionEvent, CorrectionSource, Stats};

/// Current schema version for [`ExportBundle`].
pub const EXPORT_BUNDLE_VERSION: u32 = 1;

/// Maximum number of [`CorrectionEvent`] entries retained in [`Stats::recent_history`].
pub const MAX_HISTORY_EVENTS: usize = 500;

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Portable JSON bundle for backup and transfer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportBundle {
    pub version: u32,
    #[serde(default = "Utc::now")]
    pub exported_at: DateTime<Utc>,
    pub config: Config,
    pub stats: Stats,
}

impl ExportBundle {
    /// Creates a versioned [`ExportBundle`] timestamped to now.
    #[must_use]
    pub fn new(config: Config, stats: Stats) -> Self {
        Self {
            version: EXPORT_BUNDLE_VERSION,
            exported_at: Utc::now(),
            config,
            stats,
        }
    }
}

/// Filesystem locations for `RightLang` state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoragePaths {
    pub config_file: PathBuf,
    pub stats_file: PathBuf,
}

impl StoragePaths {
    /// Creates [`StoragePaths`] rooted inside `dir` (`config.json` and `stats.json`).
    #[must_use]
    pub fn new(dir: impl AsRef<Path>) -> Self {
        let base = dir.as_ref();
        Self {
            config_file: base.join("config.json"),
            stats_file: base.join("stats.json"),
        }
    }

    /// Resolves default per-user storage paths under `%APPDATA%\RightLang` (or `.\RightLang` fallback).
    #[must_use]
    pub fn resolve_default() -> Self {
        let base = std::env::var_os("APPDATA")
            .map_or_else(|| PathBuf::from("."), PathBuf::from)
            .join("RightLang");
        Self::new(base)
    }
}

/// Persistence and import/export boundary.
pub trait StorageBackend: Send + Sync {
    fn load_config(&self) -> Result<Config>;
    fn save_config(&self, config: &Config) -> Result<()>;
    fn load_stats(&self) -> Result<Stats>;
    fn save_stats(&self, stats: &Stats) -> Result<()>;
    fn export_json(&self, path: &Path, config: &Config, stats: &Stats) -> Result<()>;
    fn import_json(&self, path: &Path) -> Result<ExportBundle>;
}

/// JSON file-backed storage implementation with atomic writes.
#[derive(Debug, Clone)]
pub struct JsonStorage {
    paths: StoragePaths,
}

impl JsonStorage {
    /// Creates a new [`JsonStorage`] using the given paths.
    #[must_use]
    pub const fn new(paths: StoragePaths) -> Self {
        Self { paths }
    }

    /// Returns the configured storage paths.
    #[must_use]
    pub const fn paths(&self) -> &StoragePaths {
        &self.paths
    }

    /// Records a [`CorrectionEvent`] into `stats`, updating aggregates and bounding history to [`MAX_HISTORY_EVENTS`].
    pub fn record_correction(stats: &mut Stats, event: CorrectionEvent) {
        stats.total_conversions = stats.total_conversions.saturating_add(1);
        let char_count = u64::try_from(event.original.chars().count()).unwrap_or(u64::MAX);
        stats.chars_converted = stats.chars_converted.saturating_add(char_count);
        if event.source == CorrectionSource::AutoSwitch {
            stats.auto_switches = stats.auto_switches.saturating_add(1);
        }
        let target_entry = stats.per_target_layout.entry(event.to_layout).or_insert(0);
        *target_entry = target_entry.saturating_add(1);

        stats.recent_history.push(event);
        if stats.recent_history.len() > MAX_HISTORY_EVENTS {
            let excess = stats.recent_history.len() - MAX_HISTORY_EVENTS;
            stats.recent_history.drain(..excess);
        }
    }

    /// Returns the most recent [`CorrectionEvent`] that has not yet been undone.
    #[must_use]
    pub fn latest_undoable(stats: &Stats) -> Option<&CorrectionEvent> {
        stats.recent_history.iter().rev().find(|ev| !ev.undone)
    }

    /// Looks up a [`CorrectionEvent`] by its ID.
    #[must_use]
    pub fn find_event(stats: &Stats, id: u64) -> Option<&CorrectionEvent> {
        stats.recent_history.iter().find(|ev| ev.id == id)
    }

    /// Marks the event with `id` as undone and increments `stats.undos`, returning a copy of the event.
    pub fn mark_undone(stats: &mut Stats, id: u64) -> Option<CorrectionEvent> {
        let event = stats
            .recent_history
            .iter_mut()
            .find(|ev| ev.id == id && !ev.undone)?;
        event.undone = true;
        stats.undos = stats.undos.saturating_add(1);
        Some(event.clone())
    }

    /// Aggregates conversion counts per foreground process name from `recent_history`.
    #[must_use]
    pub fn per_app_counts(stats: &Stats) -> BTreeMap<String, u64> {
        let mut counts: BTreeMap<String, u64> = BTreeMap::new();
        for event in &stats.recent_history {
            if let Some(app) = event.app_process.as_deref().filter(|s| !s.is_empty()) {
                let entry = counts.entry(app.to_owned()).or_insert(0);
                *entry = entry.saturating_add(1);
            }
        }
        counts
    }

    /// Aggregates conversion counts per UTC date (`YYYY-MM-DD`) from `recent_history`.
    #[must_use]
    pub fn daily_counts(stats: &Stats) -> BTreeMap<String, u64> {
        let mut counts: BTreeMap<String, u64> = BTreeMap::new();
        for event in &stats.recent_history {
            let day = event.timestamp.format("%Y-%m-%d").to_string();
            let entry = counts.entry(day).or_insert(0);
            *entry = entry.saturating_add(1);
        }
        counts
    }
}

impl StorageBackend for JsonStorage {
    fn load_config(&self) -> Result<Config> {
        load_json_or_default(&self.paths.config_file)
    }

    fn save_config(&self, config: &Config) -> Result<()> {
        write_json_atomic(&self.paths.config_file, config)
    }

    fn load_stats(&self) -> Result<Stats> {
        load_json_or_default(&self.paths.stats_file)
    }

    fn save_stats(&self, stats: &Stats) -> Result<()> {
        write_json_atomic(&self.paths.stats_file, stats)
    }

    fn export_json(&self, path: &Path, config: &Config, stats: &Stats) -> Result<()> {
        let bundle = ExportBundle::new(config.clone(), stats.clone());
        write_json_atomic(path, &bundle)
    }

    fn import_json(&self, path: &Path) -> Result<ExportBundle> {
        let bytes = fs::read(path)
            .with_context(|| format!("reading export bundle from {}", path.display()))?;
        let bundle: ExportBundle = serde_json::from_slice(&bytes)
            .with_context(|| format!("parsing export bundle from {}", path.display()))?;
        validate_export_bundle(&bundle)?;
        Ok(bundle)
    }
}

fn validate_export_bundle(bundle: &ExportBundle) -> Result<()> {
    if bundle.version != EXPORT_BUNDLE_VERSION {
        bail!(
            "unsupported export bundle version {} (expected {EXPORT_BUNDLE_VERSION})",
            bundle.version
        );
    }
    if bundle.config.smart_rules.double_shift_window_ms == 0 {
        bail!("invalid config in export bundle: double_shift_window_ms must be > 0");
    }
    Ok(())
}

fn load_json_or_default<T: DeserializeOwned + Default>(path: &Path) -> Result<T> {
    match fs::read(path) {
        Ok(bytes) => {
            if let Ok(value) = serde_json::from_slice::<T>(&bytes) {
                Ok(value)
            } else {
                backup_corrupt_file(path);
                Ok(T::default())
            }
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(T::default()),
        Err(err) => Err(err).with_context(|| format!("reading {}", path.display())),
    }
}

fn backup_corrupt_file(path: &Path) {
    let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
        return;
    };
    let backup = path.with_file_name(format!("{file_name}.corrupt"));
    let _ = fs::rename(path, backup);
}

fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)
            .with_context(|| format!("creating directory {}", parent.display()))?;
    }

    let bytes = serde_json::to_vec_pretty(value).context("serializing JSON payload")?;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("state.json");
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_path = path.with_file_name(format!("{file_name}.{}.{seq}.tmp", std::process::id()));

    let write_result = (|| -> Result<()> {
        let mut file = File::create(&tmp_path)
            .with_context(|| format!("creating temp file {}", tmp_path.display()))?;
        file.write_all(&bytes)
            .with_context(|| format!("writing temp file {}", tmp_path.display()))?;
        file.sync_all()
            .with_context(|| format!("syncing temp file {}", tmp_path.display()))?;
        Ok(())
    })();

    if let Err(err) = write_result {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err).with_context(|| {
            format!(
                "renaming temp file {} to {}",
                tmp_path.display(),
                path.display()
            )
        });
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AppAction, AppRule, DictionaryEntry, DictionaryKind, LayoutId, ThemeMode};

    fn temp_test_dir(name: &str) -> PathBuf {
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "rightlang_storage_test_{name}_{}_{seq}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp test dir");
        dir
    }

    fn sample_event(id: u64, app: Option<&str>, source: CorrectionSource) -> CorrectionEvent {
        CorrectionEvent {
            id,
            timestamp: Utc::now(),
            source,
            from_layout: LayoutId::EnUs,
            to_layout: LayoutId::ThKedmanee,
            original: String::from("l;ylfu"),
            converted: String::from("สวัสดี"),
            app_process: app.map(str::to_owned),
            undone: false,
        }
    }

    #[test]
    fn missing_and_corrupt_files_recover_to_defaults() {
        let dir = temp_test_dir("recover");
        let storage = JsonStorage::new(StoragePaths::new(&dir));

        let cfg = storage
            .load_config()
            .expect("missing config returns default");
        assert_eq!(cfg, Config::default());

        let stats = storage.load_stats().expect("missing stats returns default");
        assert_eq!(stats, Stats::default());

        fs::write(&storage.paths().config_file, b"{not valid json").expect("write corrupt json");
        let recovered = storage.load_config().expect("corrupt config recovers");
        assert_eq!(recovered, Config::default());
        assert!(dir.join("config.json.corrupt").exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn atomic_save_and_load_roundtrip() {
        let dir = temp_test_dir("roundtrip");
        let storage = JsonStorage::new(StoragePaths::new(&dir));

        let mut cfg = Config {
            theme: ThemeMode::Light,
            auto_switch_enabled: true,
            launch_on_startup: true,
            ..Config::default()
        };
        cfg.app_rules.push(AppRule {
            process_name: String::from("code.exe"),
            action: AppAction::Exclude,
            enabled: true,
        });
        cfg.dictionary.push(DictionaryEntry {
            trigger: String::from("rightlang"),
            replacement: None,
            kind: DictionaryKind::Ignore,
            enabled: true,
        });

        storage.save_config(&cfg).expect("save config");
        let loaded = storage.load_config().expect("load config");
        assert_eq!(loaded, cfg);

        // Ensure no leftover .tmp files remain in the storage directory.
        let leftover_tmp = fs::read_dir(&dir)
            .expect("read dir")
            .filter_map(Result::ok)
            .any(|e| e.file_name().to_string_lossy().ends_with(".tmp"));
        assert!(!leftover_tmp, "temp file should be renamed away");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn stats_recording_bounds_history_and_tracks_undo() {
        let mut stats = Stats::default();
        for i in 0..u64::try_from(MAX_HISTORY_EVENTS + 25).expect("fits u64") {
            let source = if i % 2 == 0 {
                CorrectionSource::AutoSwitch
            } else {
                CorrectionSource::HotkeyLastWord
            };
            JsonStorage::record_correction(
                &mut stats,
                sample_event(i, Some("notepad.exe"), source),
            );
        }

        assert_eq!(stats.total_conversions, 525);
        assert_eq!(stats.chars_converted, 525 * 6);
        assert_eq!(stats.auto_switches, 263);
        assert_eq!(stats.recent_history.len(), MAX_HISTORY_EVENTS);
        assert_eq!(stats.recent_history.first().map(|e| e.id), Some(25));

        let latest_id = JsonStorage::latest_undoable(&stats)
            .expect("has undoable")
            .id;
        assert_eq!(latest_id, 524);

        let undone = JsonStorage::mark_undone(&mut stats, latest_id).expect("mark undone");
        assert!(undone.undone);
        assert_eq!(stats.undos, 1);
        assert_eq!(
            JsonStorage::latest_undoable(&stats).map(|e| e.id),
            Some(523)
        );

        let per_app = JsonStorage::per_app_counts(&stats);
        assert_eq!(per_app.get("notepad.exe").copied(), Some(500));

        let daily = JsonStorage::daily_counts(&stats);
        assert_eq!(daily.values().sum::<u64>(), 500);
    }

    #[test]
    fn export_and_import_roundtrip_and_validation() {
        let dir = temp_test_dir("export");
        let storage = JsonStorage::new(StoragePaths::new(&dir));

        let cfg = Config {
            show_floating_hud: false,
            ..Config::default()
        };

        let mut stats = Stats::default();
        JsonStorage::record_correction(
            &mut stats,
            sample_event(1, Some("chrome.exe"), CorrectionSource::HotkeySelection),
        );

        let bundle_path = dir.join("backup.json");
        storage
            .export_json(&bundle_path, &cfg, &stats)
            .expect("export bundle");
        let imported = storage.import_json(&bundle_path).expect("import bundle");

        assert_eq!(imported.version, EXPORT_BUNDLE_VERSION);
        assert_eq!(imported.config, cfg);
        assert_eq!(imported.stats, stats);

        // Reject unsupported version on import.
        let bad_version = serde_json::json!({
            "version": 99,
            "config": cfg,
            "stats": stats,
        });
        let bad_path = dir.join("bad_version.json");
        fs::write(&bad_path, serde_json::to_vec(&bad_version).expect("json")).expect("write");
        assert!(storage.import_json(&bad_path).is_err());

        let _ = fs::remove_dir_all(&dir);
    }
}
