# Third-Party Licenses & Notices

CaelRename is licensed under the MIT License (`LICENSE`). It embeds the following open-source font assets via `cael-kit` (`cael-ui`) and builds on open-source Rust crates.

## Bundled Font Assets (via `cael-kit` / `cael-ui`)

| Font Family | Format | License | Source |
| --- | --- | --- | --- |
| **Atkinson Hyperlegible Next** (upright + italic variable, weights `200 800`) | WOFF2 | SIL OFL 1.1 (`cael-kit`: `crates/cael-ui/assets/fonts/OFL.txt`, https://openfontlicense.org/) | https://github.com/googlefonts/atkinson-hyperlegible-next (`7925f50f`) |
| **Atkinson Hyperlegible Mono** (upright + italic variable, weights `200 800`) | WOFF2 | SIL OFL 1.1 (`cael-kit`: `crates/cael-ui/assets/fonts/OFL.txt`, https://openfontlicense.org/) | https://github.com/googlefonts/atkinson-hyperlegible-next-mono (`154d5036`) |

## Rust Crates (`Cargo.toml`)

| Crate | License | Purpose |
| --- | --- | --- |
| `cael-core` / `cael-shell` / `cael-ui` | MIT | Shared CaelApps runtime, localization, fonts, themes, CSP, and UI chrome |
| `tao` | Apache-2.0 | Native windowing and event loop |
| `wry` | Apache-2.0 OR MIT | WebView2 / WebKitGTK embedding and custom protocols |
| `serde` / `serde_json` | MIT OR Apache-2.0 | Configuration, journal, and IPC JSON serialization |
| `toml` | MIT OR Apache-2.0 | Reusable rule preset TOML serialization |
| `rfd` | MIT | Native OS folder and file dialogs |
| `regex` | MIT OR Apache-2.0 | Linear-time, ReDoS-immune regular expression engine |
| `walkdir` | Unlicense OR MIT | Bounded directory scanning without following symlinks |
| `time` | MIT OR Apache-2.0 | UTC filesystem timestamp formatting |
| `kamadak-exif` | BSD-2-Clause | Pure-Rust EXIF photo metadata parser |
| `lofty` | MIT OR Apache-2.0 | Pure-Rust audio metadata tag parser (ID3, Vorbis, MP4, FLAC, WAV, Opus) |
| `getrandom` | MIT OR Apache-2.0 | Cryptographic randomness for staging names and transaction IDs |
| `flate2` | MIT OR Apache-2.0 | Build-time gzip compression for embedded locale catalogs |
