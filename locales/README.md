# Built-In Locales & Translation Disclosure

This directory contains the offline-first built-in translation catalogs (`*.json`) compiled into CaelRename. Build scripts, runtime loaders, and CI checks strictly filter to `*.json`, so this `README.md` is documentation only and is never bundled as a locale.

## Translation Provenance

- **`en-US` and `en-GB`** are maintained directly.
- **All non-English built-in catalogs** (66 total locales: 59 full base catalogs + 7 regional deltas) were initially AI-translated and passed automated structural validation (placeholder parity, CLDR plural categories, RTL/BiDi safety, disallowed-HTML checks, and do-not-translate technical terminology).

Because automated checks cannot catch every idiom, tone nuance, or domain-specific convention, native-speaker corrections and refinements are warmly welcome.

## Contributing Fixes

- **App-specific strings (`caelrename.*`):** Open a GitHub Issue or pull request editing `locales/<tag>.json` in this repository.
- **Shared UI strings (`common.*`):** Shared menus, Preferences, About dialog, Command Palette, and accessibility labels live in [`cael-apps/cael-kit`](https://github.com/cael-apps/cael-kit) under `crates/cael-core/locales/<tag>.json`.

## Immediate Local Override (No Rebuild Needed)

1. Open **Preferences → Language → Export Current Locale…** (or **Export Translation Template…** for English).
2. Edit the exported `<tag>.json` file with your changes.
3. Save it into your user or publisher-wide shared drop-in folder:
   - **Windows (app-specific):** `%APPDATA%\Cael\CaelRename\locales\<tag>.json`
   - **Windows (shared):** `%APPDATA%\Cael\locales\<tag>.json`
   - **Linux (app-specific):** `~/.config/cael/caelrename/locales/<tag>.json`
   - **Linux (shared):** `~/.config/cael/locales/<tag>.json`
4. Click **Reload Locales** in **Preferences → Language**.

```bash
python3 -I scripts/ci/check_locales.py --strict locales/
```
