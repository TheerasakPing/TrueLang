# TrueLang

Instant bilingual **Thai / English** keyboard layout correction and automatic layout switching for Windows, built with Rust and [GPUI](https://www.gpui.dev/).

TrueLang monitors keystrokes via a low-level Windows keyboard hook, detects when you type Thai on an English layout (or English on a Thai Kedmanee layout), converts the text in-place, and switches your active Windows input layout automatically.

## Features

- **Automatic Layout Detection & Switching**: Detects wrong-layout typing in real time (including instant mid-word switching) and converts mistyped text automatically.
- **Embedded 8,180-Word EN/TH Lexicon**: Ships with a compile-time embedded dictionary (**4,112** English words + **4,068** Thai words) for zero-cost startup and offline accuracy.
- **On-Demand & Chorded Correction**: Fix the last typed word, convert highlighted text, or undo an automatic switch with one keystroke.
- **Smart Rules**: CapsLock inversion repair, per-application rules, custom word dictionary, and configurable auto-switch exclusions.
- **Floating HUD & Tray Integration**: Optional compact floating HUD indicator, sound feedback, and Windows system tray controls.
- **Bilingual Desktop UI**: GPUI-powered settings, live scratchpad, conversion history, analytics, and dictionary manager in English and Thai.

## Default Keyboard Shortcuts

TrueLang ships with the **Classic** hotkey preset by default (a **Laptop (No Pause Key)** preset is also available in Settings):

| Shortcut | Action |
| :--- | :--- |
| `Pause` | Convert the last typed word |
| `Shift+Pause` | Convert the currently selected text |
| `Space+Backspace` | Hold `Space` and press `Backspace` to convert the last word |
| `Shift+Backspace` | Convert the last typed word |
| `Ctrl+Shift+Space` | Switch between English and Thai layouts |
| `Ctrl+Alt+P` | Pause or resume background keyboard monitoring |
| `Ctrl+Alt+Z` | Undo the most recent automatic layout switch |
| `Double-Shift` | Tap `Shift` twice quickly to toggle layout |

## Requirements

- **OS**: Windows 10 / 11 (x86_64)
- **Toolchain** (to build from source): [Rust](https://rustup.rs/) (`stable`, MSVC target `x86_64-pc-windows-msvc`) with `clippy` and `rustfmt`

## Build from Source

```powershell
# Clone the repository
git clone https://github.com/your-org/RightLang.git
cd RightLang

# Run formatting, lints, and tests
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets

# Build the optimized release binary
cargo build --release --locked
```

The compiled executable will be at `target/release/truelang.exe`.

## Releases

GitHub Actions automatically builds, tests, packages, and publishes releases via [`.github/workflows/release.yml`](.github/workflows/release.yml):

1. Push a version tag matching `v*` (e.g. `git tag v0.1.0 && git push origin v0.1.0`), or trigger the **Release** workflow manually via `workflow_dispatch` with an optional `tag` input.
2. The workflow runs `cargo fmt`, `cargo clippy`, `cargo test`, and `cargo build --release --locked` on `windows-latest`.
3. It packages `dist/TrueLang-<version>-windows-x64.zip` (containing `truelang.exe`, `README.md`, and `LICENSE`), computes `SHA256SUMS.txt`, and publishes the GitHub Release with `truelang.exe`, the `.zip` archive, and `SHA256SUMS.txt` attached.

## License

Licensed under the [MIT License](LICENSE).
