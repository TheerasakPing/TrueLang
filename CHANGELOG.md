# Changelog

All notable changes to **TrueLang** will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.2.0] - 2026-12-03

### Added
- **Shortcut Pro**: Enhanced shortcut customization and hotkey management.
- **Dynamic EN/TH Tray Icon**: System tray icon dynamically reflects the active input language (EN/TH).
- **Sensitivity**: Configurable auto-switch detection sensitivity.
- **Case Cycle**: Cycle text casing (lowercase, UPPERCASE, Title Case) on selected or recent words.
- **Ctrl+K Command Palette**: Quick-access command palette for toggling features, running actions, and navigating settings.
- **Thai Typography & Digit Fixer**: Automatic Thai typography cleanup and Thai/Arabic digit conversion.
- **Dynamic Snippet Variables**: Support for dynamic variables (e.g., date/time) in text expansion snippets.
- **Sensitive App Guard**: Automatically pauses auto-switching and logging in sensitive applications (e.g., password managers, terminals).
- **1-Click Recommended App Rules**: One-click preset rules for popular apps.
- **Native Titlebar Dragging**: Smooth native window dragging from the custom titlebar.

## [0.1.0] - 2026-12-02

### Added
- Initial **TrueLang** release for Windows (x64) built with Rust and GPUI.
- Real-time Thai (Kedmanee) / English keyboard layout detection and automatic switching.
- Compile-time embedded 8,180-word EN/TH lexicon (4,112 English + 4,068 Thai entries).
- Default hotkeys and chords: `Pause`, `Shift+Pause`, `Space+Backspace`, `Shift+Backspace`, `Ctrl+Shift+Space`, `Ctrl+Alt+P`, `Ctrl+Alt+Z`, and `Double-Shift`, plus a Laptop preset.
- Smart rules (mid-word switching, CapsLock inversion fix, per-app rules, custom dictionary), floating HUD, system tray, and bilingual EN/TH UI.
- GitHub Actions CI (`ci.yml`) and automated release packaging (`release.yml`) workflows.
