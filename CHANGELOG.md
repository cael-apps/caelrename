# Changelog

All notable changes to CaelRename will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- Initial `v0.1.0` MVP of **CaelRename** (`caelrename`), a strictly offline batch file and folder renamer built on `cael-kit v0.7.0`.
- Stackable drag-and-reorder (with keyboard Up/Down parity) `RuleEngine`: literal find/replace, linear-time `regex` with capture groups and pattern-length cap, Unicode-safe case transforms (`lower`, `UPPER`, `Title`, `snake_case`, `kebab-case`, `sentence`), zero-padded counters, multibyte-safe trim/pad/slice, extension edit, character removal, filesystem dates, EXIF metadata tokens (`kamadak-exif`), and audio metadata tokens (`lofty`).
- `PlanValidator` live diff and collision graph supporting Windows case-insensitive collision semantics, cycle detection, case-only renames, Windows reserved device names (`CON`, `NUL`, `AUX`, `PRN`, `COM1`–`9`, `LPT1`–`9`), trailing dots/spaces, path-length warnings, Unicode BiDi control badges, strict directory confinement, and symlink non-dereference.
- `TxExecutor` two-phase temporary staging execution handling cyclic swaps (`a.txt` ↔ `b.txt`), Windows case-only renames (`foo.txt` → `FOO.txt`), recursive bottom-up ordering, strict non-clobber of untouched existing files, and automatic reverse-order rollback on partial failure.
- Durable local `UndoJournal` retaining the newest 50 rename transactions with lossless non-UTF-8 `OsStr` path storage, one-click undo through `TxExecutor`, and explicit clear action with confirmation dialog.
- Reusable TOML rule presets (`presets/`) with built-in starter presets and safe save/load/delete validation.
- Virtualized before/after diff table capable of smoothly previewing 10,000+ entries, rule stack sidebar, preset picker, collision summary bar, Apply + Undo toolbar, and Wave 1 localization seed (`en-US`, `en-GB`, `ar` RTL, `uk`, `ja`).
- Single-harness hostile-input integration test suite including a `Cargo.lock` zero-network dependency check.
- User-triggered **Check for Updates…** action in the About dialog via `cael_core::updater` (zero third-party HTTP/socket crates, in-flight guard, and cooldown throttling).
- Aligned to `cael-kit v0.8.0` standardized external link confirmation dialog (Option A: **Open in Browser** / **Copy Link** with toast / **Cancel**, plus URL hover tooltips on About links).
