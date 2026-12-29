# CaelRename

Strictly offline, single-binary batch file and folder renamer for Windows and Linux with live collision preview, two-phase cyclic/case-only execution, and transactional undo.

## Screenshots

| Light | Dark |
| :---: | :---: |
| ![CaelRename in Light mode](docs/screenshots/light.png) | ![CaelRename in Dark mode](docs/screenshots/dark.png) |

## Highlights

- **Stackable rules pipeline:** Drag-and-reorder rules (with keyboard Up/Down buttons) including literal find/replace, linear-time `regex` with capture groups, Unicode-safe case transforms (`lower`, `UPPER`, `Title`, `Sentence`, `snake_case`, `kebab-case`), zero-padded counters, multibyte-safe trim/pad/slice, extension edit, character removal, filesystem dates, EXIF photo tags (`kamadak-exif`), and audio tags (`lofty` for ID3/Vorbis/MP4/FLAC/OGG/Opus/WAV).
- **Live collision preview:** Virtualized before/after diff table handling 10,000+ entries with draggable resizable & reorderable columns (persisted across restarts), Windows case-insensitive collision checks, cycle detection, case-only rename badges, Windows reserved-name checks (`CON`, `NUL`, `AUX`, `PRN`, `COM1`–`9`, `LPT1`–`9`), trailing dot/space checks, path-length warnings, and BiDi badges.
- **Two-phase safe execution:** Handles cyclic swaps (`a.txt` ↔ `b.txt`) and Windows case-only renames (`foo.txt` → `FOO.txt`) via temporary staging files without clobbering untouched existing files; rolls back automatically in reverse order if any step fails.
- **Transactional undo journal:** Retains the newest 50 applied batches locally (with lossless non-UTF-8 `OsStr` storage), one-click undo through the same two-phase engine, and an explicit **Clear History…** confirmation dialog.
- **Themes, accents & presets:** 12 built-in themes + drop-in 27-token CSS themes, independently configurable Light and Dark accent colors (`cael-kit v0.10.0`), bundled Atkinson Hyperlegible fonts, and validated TOML rule presets.

## Security Model

- **Strictly offline:** Zero HTTP/socket third-party crates in `Cargo.lock` (enforced by integration test) and zero non-user-authorized non-local access (no telemetry, crash reporters, or background/startup requests). User-authorized external actions live exclusively in the About dialog: **Check for Updates…** (via `cael_core::updater`, using OS WinHTTP on Windows and `curl` on Linux with throttling) and **GitHub Repository** / license links (with URL hover tooltips and a confirmation dialog offering **Open in Browser**, **Copy Link**, and **Cancel**).
- **Directory confinement:** Rejects `..` traversal, leading slashes, path separators (`/` or `\`), drive prefixes, colons/NTFS Alternate Data Streams, NUL/control characters, and Windows illegal characters.
- **Symlink non-dereference:** Blocks UNC shares, raw device paths, symlinks, and disallowed Windows reparse points before metadata/open calls, never follows them during scanning or tag reading, and refuses to rename them.
- **ReDoS immunity:** Uses Rust's linear-time `regex` crate exclusively with pattern-length (512 chars) and automaton-size caps.
- **UI hardening:** Fresh 128-bit per-render CSP nonce (`default-src 'none'`), BiDi control stripping for display strings, and safe DOM APIs (`textContent`).

## Installation & Usage

Portable single-file builds are published as Windows `x64`/`ARM64` `.exe` and Linux `x64`/`ARM64` `.tar.gz`, `.deb`, and `.rpm` packages (with `.sha256` checksums and SLSA provenance).

Run with an optional folder path:

```powershell
caelrename [OPTIONS] [FOLDER]
```

Options:
- `-h`, `--help` — Show help message and exit
- `-V`, `--version` — Show version and exit
- `--new-window` — Open a separate window instead of reusing an existing instance

## Data Locations

- **Windows config / presets:** `%APPDATA%\Cael\CaelRename\`
- **Windows undo journal & WebView2 cache:** `%LOCALAPPDATA%\Cael\CaelRename\`
- **Linux config / presets:** `~/.config/cael/caelrename/`
- **Linux undo journal & WebKit cache:** `~/.local/share/cael/caelrename/`

## Localization

Ships with 66 built-in locales (59 full base catalogs + 7 regional deltas, including RTL Arabic/Persian/Urdu support). Non-English built-in catalogs were initially AI-translated; see [`locales/README.md`](locales/README.md) for disclosure and contribution details.

## Keyboard Shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl+O` | Open Folder… |
| `Ctrl+R` / `F5` | Rescan Folder |
| `Ctrl+F` | Focus Preview Filter |
| `Ctrl+K` | Command Palette… |
| `Ctrl+,` | Preferences… |
| `Ctrl+Shift+T` | Cycle Theme (`System` / `Light` / `Dark`) |
| `Ctrl+Shift+P` | Toggle Always on Top |
| `Ctrl+=` / `Ctrl+-` / `Ctrl+0` | Zoom In / Out / Reset |
| `Alt+Left` / `Alt+Right` | Resize Focused Preview Column |
| `Alt+Shift+Left` / `Alt+Shift+Right` | Reorder Focused Preview Column |
| `Alt+0` | Reset Focused Preview Column Width |
| `Shift+F10` | Open Focused Column Options Menu |
| `F11` | Toggle Fullscreen |
| `Esc` | Dismiss Top Overlay |

## Building from Source

Windows (via VS 2022 `vcvars64.bat` so `rc.exe` embeds icon and version metadata):

```powershell
Set-Location C:\path\to\caelrename
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```

Linux:

```bash
cd /path/to/caelrename
sudo apt-get install -y libgtk-3-dev libwebkit2gtk-4.1-dev libsoup-3.0-dev pkg-config fontconfig
cargo test
cargo build --release
```

## Privacy Policy

CaelRename collects zero telemetry, performs no crash reporting, and makes no non-user-authorized non-local requests (no automatic, startup, or background traffic). The only external actions are explicitly user-authorized from the About dialog: clicking **Check for Updates…** queries GitHub Releases over HTTPS (with in-flight guard and cooldown caching), and clicking **GitHub Repository** or license links displays the exact destination URL in a confirmation dialog (**Open in Browser** / **Copy Link** / **Cancel**).

## Code Signing Policy

Release builds are designed to emit SHA-256 checksums and SLSA build-provenance attestations via GitHub Actions.

## License

MIT License — see [`LICENSE`](LICENSE) and [`THIRD_PARTY_LICENSES.md`](THIRD_PARTY_LICENSES.md).
