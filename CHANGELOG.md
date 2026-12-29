# Changelog

All notable changes to CaelRename will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.0] - 2026-12-29

### Added
- Added `.github/workflows/sync-cael-kit.yml` invoking the shared org `cael-kit` dependency sync workflow and updated `scripts/ci/cael_ui_conformance.py` with `assert_standard_toolbar`.

### Changed
- Updated `cael-kit` (`cael-core`, `cael-shell`, `cael-ui`) from `v0.9.0` to `v0.10.0`, adopting standardized `#btn-theme` / `#btn-zoom-reset` toolbar alignment and fixed widths to eliminate horizontal zoom-group jitter when cycling Light/Dark/System themes.

## [0.1.0] - 2026-12-28

### Added
- Initial `v0.1.0` MVP of **CaelRename** (`caelrename`), a strictly offline batch file and folder renamer built on `cael-kit v0.9.0`.
- Stackable drag-and-reorder (with keyboard Up/Down parity) `RuleEngine`: literal find/replace, linear-time `regex` with capture groups and pattern-length cap, Unicode-safe case transforms (`lower`, `UPPER`, `Title`, `snake_case`, `kebab-case`, `sentence`), zero-padded counters, multibyte-safe trim/pad/slice, extension edit, character removal, filesystem dates, EXIF metadata tokens (`kamadak-exif`), and audio metadata tokens (`lofty`).
- `PlanValidator` live diff and collision graph supporting Windows case-insensitive collision semantics, cycle detection, case-only renames, Windows reserved device names (`CON`, `NUL`, `AUX`, `PRN`, `COM1`–`9`, `LPT1`–`9`), trailing dots/spaces, path-length warnings, Unicode BiDi control badges, strict directory confinement, and symlink non-dereference.
- `TxExecutor` two-phase temporary staging execution handling cyclic swaps (`a.txt` ↔ `b.txt`), Windows case-only renames (`foo.txt` → `FOO.txt`), recursive bottom-up ordering, strict non-clobber of untouched existing files, and automatic reverse-order rollback on partial failure.
- Durable local `UndoJournal` retaining the newest 50 rename transactions with lossless non-UTF-8 `OsStr` path storage, one-click undo through `TxExecutor`, and explicit clear action with confirmation dialog.
- Reusable TOML rule presets (`presets/`) with built-in starter presets and safe save/load/delete validation.
- Virtualized before/after diff table capable of smoothly previewing 10,000+ entries with draggable resizable & reorderable columns (persisted and clamped in config, keyboard and context-menu parity), rule stack sidebar, preset picker, collision summary bar, subbar spinning **Rescan** button, smart subfolder-only empty hint, and Apply + Undo toolbar.
- Full 66-locale built-in catalog roster (59 full base catalogs + 7 regional deltas, including RTL Arabic/Persian/Urdu support) validated with `check_locales.py --strict`.
- F2 Rename Field signature icon in Tangerine Orange (`assets/icon*` + `scripts/build-icon-source.ps1`).
- Configurable Light and Dark accent colors (`cael-kit v0.9.0`) in **Preferences → Appearance** with 8 WCAG 2.1 AA presets, custom hex/color picker, and hostile CSS/injection guard.
- Synthetic PII-free fixture generator (`scripts/generate-fixtures.ps1`) covering EXIF JPEGs, ID3v2.3 MP3s, VorbisComment FLACs, Unicode/messy names, cycles/collisions, nested folders, and a 2,500-file batch.
- Single-harness hostile-input integration test suite including a `Cargo.lock` zero-network dependency check.
- User-triggered **Check for Updates…** action in the About dialog via `cael_core::updater` (zero third-party HTTP/socket crates, in-flight guard, and cooldown throttling) and standardized Option A external link confirmation dialog (`Open in Browser` / `Copy Link` with toast / `Cancel`, plus URL hover tooltips).
- Light and Dark README screenshots (`docs/screenshots/{light,dark}.png`), Forgejo Playwright `ui` conformance job, and multi-platform GitHub Actions release workflow (`.github/workflows/release.yml`).
