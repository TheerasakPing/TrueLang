//! `RightLang` Windows desktop entry point.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use rightlang::platform::{SingleInstanceGuard, window};
use rightlang::storage::{JsonStorage, StorageBackend, StoragePaths};
use rightlang::ui;

fn main() -> anyhow::Result<()> {
    let Some(_instance_guard) = SingleInstanceGuard::acquire_default()? else {
        let _ = window::show_app_window();
        return Ok(());
    };

    let storage = JsonStorage::new(StoragePaths::resolve_default());
    let config = storage.load_config()?;
    let stats = storage.load_stats()?;

    ui::run_app(config, stats);
    Ok(())
}
