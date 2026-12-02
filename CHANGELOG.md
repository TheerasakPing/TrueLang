# Changelog

All notable changes to **TrueLang** will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-02

### Added
- Initial **TrueLang** release for Windows (x64) built with Rust and GPUI.
- Real-time Thai (Kedmanee) / English keyboard layout detection and automatic switching.
- Compile-time embedded 8,180-word EN/TH lexicon (4,112 English + 4,068 Thai entries).
- Default hotkeys and chords: `Pause`, `Shift+Pause`, `Space+Backspace`, `Shift+Backspace`, `Ctrl+Shift+Space`, `Ctrl+Alt+P`, `Ctrl+Alt+Z`, and `Double-Shift`, plus a Laptop preset.
- Smart rules (mid-word switching, CapsLock inversion fix, per-app rules, custom dictionary), floating HUD, system tray, and bilingual EN/TH UI.
- GitHub Actions CI (`ci.yml`) and automated release packaging (`release.yml`) workflows.
