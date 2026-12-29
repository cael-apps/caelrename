#!/usr/bin/env python3
"""Tier 2 Playwright UI conformance harness for CaelRename."""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "scripts" / "ci"))

import cael_ui_conformance as conf  # noqa: E402


def emit_shell(out_dir: Path) -> None:
    env = dict(os.environ)
    empty_cfg = out_dir.parent / f"{out_dir.name}-cfg"
    empty_cfg.mkdir(parents=True, exist_ok=True)
    env["APPDATA"] = str(empty_cfg)
    env["XDG_CONFIG_HOME"] = str(empty_cfg)
    subprocess.run(
        ["cargo", "run", "--quiet", "--example", "emit_ui_shell", "--", str(out_dir)],
        cwd=str(ROOT),
        env=env,
        check=True,
    )


def run_suite(shell_dir: Path) -> int:
    all_locales = json.loads((shell_dir / "all_locales.json").read_text(encoding="utf-8"))
    themes = json.loads((shell_dir / "themes.json").read_text(encoding="utf-8"))
    fixtures = json.loads((shell_dir / "fixtures.json").read_text(encoding="utf-8"))
    mock_js = (ROOT / "ui-test" / "mock.js").read_text(encoding="utf-8")

    init_data = (
        "window.__MOCK_LOCALES = " + json.dumps(all_locales, ensure_ascii=False) + ";\n"
        + "window.__MOCK_THEMES = " + json.dumps(themes, ensure_ascii=False) + ";\n"
        + "window.__MOCK_FIXTURE = " + json.dumps(fixtures, ensure_ascii=False) + ";\n"
    )

    with conf.LocalAssetServer(shell_dir) as srv:
        with conf.UiConformanceSession(
            "caelrename",
            srv.base_url,
            viewport=(1280, 800),
            init_scripts=[init_data, mock_js],
        ) as sess:
            page = sess.page
            page.goto(f"{srv.base_url}/")
            sess.wait_js(page, "() => Boolean(window.CaelUI && window.CaelI18n && window.__MOCK)")

            sess.step("boot welcome state, ready handshake, strict CSP, Atkinson fonts")
            sess.wait_js(page, "() => window.__MOCK.calls.some(c => c.action === 'ready')")
            assert page.locator("#empty-state").is_visible()
            assert page.locator("#toolbar #btn-open-folder").count() == 0
            assert page.locator("#toolbar #btn-rescan").count() == 0
            assert page.locator("#preview-view .scope-toggles #btn-rescan svg").count() == 1
            conf.assert_atkinson_fonts_loaded(page, ui_selector="#toolbar", expect_mono=False)
            conf.assert_no_raw_i18n_leaks(page, extra_prefixes=("caelrename",))
            conf.assert_standard_toolbar(
                page,
                expect_standard_actions=False,
                expect_zoom=True,
                expect_save_absent=True,
            )

            sess.step("File, Edit, and View menu buttons open popovers and run actions")
            page.click("#btn-menu-file")
            sess.wait_js(page, "() => document.querySelectorAll('#popover-root .cael-menu-popover button[role^=\"menuitem\"]').length >= 4")
            page.locator('#popover-root button[role="menuitem"]').first.click()
            sess.wait_js(page, "() => window.__MOCK.calls.some(c => c.action === 'choose_folder')")

            page.click("#btn-menu-edit")
            sess.wait_js(page, "() => Boolean(document.querySelector('#popover-root .cael-menu-popover'))")
            page.locator('#popover-root button[role="menuitem"]', has_text="Undo History").click()
            sess.wait_js(page, "() => !document.getElementById('history-modal').classList.contains('hidden')")
            page.keyboard.press("Escape")
            sess.wait_js(page, "() => document.getElementById('history-modal').classList.contains('hidden')")

            page.click("#btn-menu-view")
            sess.wait_js(page, "() => Boolean(document.querySelector('#popover-root .cael-menu-popover'))")
            page.locator('#popover-root button[role="menuitemradio"]', has_text="Dark").click()
            sess.wait_js(page, "() => document.documentElement.getAttribute('data-theme') === 'dark'")

            sess.step("Commands palette button filters @nord and switches theme")
            page.click("#btn-menu-commands")
            sess.wait_js(page, "() => !document.getElementById('palette-modal').classList.contains('hidden')")
            page.fill("#palette-input", "@nord")
            page.locator(".palette-item").first.click()
            sess.wait_js(page, "() => window.__MOCK.calls.some(c => c.action === 'set_pref' && c.key === 'color_theme' && c.value === 'nord')")

            sess.step("About modal shows 0.2.0 and Check for Updates")
            page.click("#btn-menu-about")
            sess.wait_js(page, "() => !document.getElementById('about-modal').classList.contains('hidden')")
            assert "0.2.0" in page.locator("#about-modal").inner_text()
            assert page.locator("#btn-check-updates").count() == 1
            page.keyboard.press("Escape")
            sess.wait_js(page, "() => document.getElementById('about-modal').classList.contains('hidden')")

            sess.step("folder_loaded, subbar rescan, rule stack add, and preset load")
            page.evaluate("() => window.__MOCK.emitFolderLoaded()")
            sess.wait_js(page, "() => !document.getElementById('preview-view').classList.contains('hidden')")
            assert page.locator("#preview-view .scope-toggles #btn-rescan").is_visible()
            assert page.locator("#preview-view .scope-toggles #btn-rescan").is_enabled()
            page.click("#btn-rescan")
            sess.wait_js(page, "() => window.__MOCK.calls.some(c => c.action === 'rescan')")
            assert page.locator("#diff-viewport .diff-row").count() == 4
            conf.assert_atkinson_fonts_loaded(
                page,
                ui_selector="#toolbar",
                mono_selector="#diff-viewport .diff-cell.col-before",
                expect_mono=True,
            )
            assert page.locator("#diff-header .diff-col-header").count() == 4
            assert page.locator("#diff-header .diff-col-resizer").count() == 4

            sess.step("column resize drag, keyboard reorder, and View -> Reset Columns")
            grip_box = page.locator('.diff-col-header[data-col="before"] .diff-col-resizer').bounding_box()
            assert grip_box is not None
            gx = grip_box["x"] + grip_box["width"] / 2
            gy = grip_box["y"] + grip_box["height"] / 2
            page.mouse.move(gx, gy)
            page.mouse.down()
            page.mouse.move(gx + 60, gy, steps=4)
            page.mouse.up()
            sess.wait_js(page, "() => window.__MOCK.calls.some(c => c.action === 'set_pref' && c.key === 'column_widths')")
            assert "px" in page.evaluate("() => document.getElementById('preview-view').style.getPropertyValue('--diff-grid-cols')")

            page.locator('.diff-col-header[data-col="state"]').focus()
            page.keyboard.press("Alt+Shift+ArrowRight")
            sess.wait_js(page, "() => window.__MOCK.calls.some(c => c.action === 'set_pref' && c.key === 'column_order')")
            hdr_order = page.evaluate("() => Array.from(document.querySelectorAll('#diff-header .diff-col-header')).map(el => el.dataset.col)")
            assert hdr_order == ["before", "state", "after", "notes"], hdr_order
            first_row_cols = page.evaluate("() => Array.from(document.querySelector('#diff-viewport .diff-row').children).map(el => el.className)")
            assert "col-before" in first_row_cols[0] and "col-state" in first_row_cols[1], first_row_cols

            page.click("#btn-menu-view")
            sess.wait_js(page, "() => Boolean(document.querySelector('#popover-root .cael-menu-popover'))")
            page.locator('#popover-root button[role="menuitem"]', has_text="Reset Columns").click()
            sess.wait_js(page, "() => Array.from(document.querySelectorAll('#diff-header .diff-col-header')).map(el => el.dataset.col).join(',') === 'state,before,after,notes'")

            page.click("#btn-add-rule")
            sess.wait_js(page, "() => document.querySelectorAll('#rule-stack .rule-card').length === 1")
            page.click("#btn-preset-load")
            sess.wait_js(page, "() => window.__MOCK.calls.some(c => c.action === 'update_rules')")

            sess.step("Preferences modal via File menu: Appearance, Themes, Fonts, 66 Locales, RTL/LTR, Plurals")
            page.click("#btn-menu-file")
            sess.wait_js(page, "() => Boolean(document.querySelector('#popover-root .cael-menu-popover'))")
            page.locator('#popover-root button[role="menuitem"]', has_text="Preferences").click()
            sess.wait_js(page, "() => !document.getElementById('prefs-modal').classList.contains('hidden')")
            conf.assert_prefs_categories_sorted(page)
            page.click('[data-prefs-tab="language"]')
            sess.wait_js(page, "() => Boolean(document.getElementById('pref-language-select'))")
            conf.assert_66_locale_selector(page)
            page.select_option("#pref-language-select", "ar")
            sess.wait_js(page, "() => document.documentElement.lang === 'ar' && document.documentElement.dir === 'rtl'")
            conf.assert_rtl_chrome_and_ltr_isolates(page, ltr_selectors=["#diff-scroll-wrap"], expected_lang="ar")
            conf.assert_prefs_categories_sorted(page)
            conf.assert_66_locale_selector(page)
            page.click('[data-prefs-tab="appearance"]')
            sess.wait_js(page, "() => Boolean(document.getElementById('pref-color-theme') && document.getElementById('pref-ui-font') && document.getElementById('pref-accent-light-hex') && document.getElementById('pref-accent-dark-hex'))")
            conf.assert_12_themes_and_localized_names(page, "#pref-color-theme", expect_localized_default_diff=True)
            page.locator('.accent-swatch[data-accent-preset="emerald"]').first.click()
            sess.wait_js(page, "() => window.__MOCK.calls.some(c => c.action === 'set_pref' && c.key === 'accent_light' && c.value === 'emerald')")
            page.click("#btn-themes-reload")
            sess.wait_js(page, "() => window.__MOCK.calls.some(c => c.action === 'reload_themes')")
            page.click('[data-prefs-tab="language"]')
            sess.wait_js(page, "() => Boolean(document.getElementById('pref-language-select'))")

            def switch_locale(code: str) -> None:
                page.select_option("#pref-language-select", code)
                sess.wait_js(page, "(c) => document.documentElement.lang === c", arg=code)

            page.select_option("#pref-language-select", "fa")
            sess.wait_js(page, "() => document.documentElement.lang === 'fa' && document.documentElement.dir === 'rtl'")
            conf.assert_rtl_chrome_and_ltr_isolates(page, ltr_selectors=["#diff-scroll-wrap"], expected_lang="fa")
            page.select_option("#pref-language-select", "ur")
            sess.wait_js(page, "() => document.documentElement.lang === 'ur' && document.documentElement.dir === 'rtl'")
            conf.assert_rtl_chrome_and_ltr_isolates(page, ltr_selectors=["#diff-scroll-wrap"], expected_lang="ur")
            conf.assert_cldr_plurals(page, "caelrename.count.items", switch_locale)
            switch_locale("de-CH")
            conf.assert_de_ch_zero_eszett(page, all_locales["de-CH"]["strings"])
            switch_locale("en-GB")
            assert page.evaluate("() => window.CaelI18n.t('caelrename.prefs.color_theme')") == "Colour Theme"
            page.select_option("#pref-language-select", "system")
            sess.wait_js(page, "() => document.documentElement.lang === 'en-US' && document.documentElement.dir === 'ltr'")
            conf.assert_forced_colors_and_reduced_motion(page)
            page.keyboard.press("Escape")
            sess.wait_js(page, "() => document.getElementById('prefs-modal').classList.contains('hidden')")

            conf.assert_no_raw_i18n_leaks(page, extra_prefixes=("caelrename",))
            conf.assert_standard_toolbar(
                page,
                expect_standard_actions=False,
                expect_zoom=True,
                expect_save_absent=True,
            )
            conf.assert_no_bidi_override_leaks(page)
            conf.assert_zero_errors(sess, page)

    print("CAELRENAME TIER 2 UI CHECKS PASSED", flush=True)
    return 0


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--shell-dir", type=Path, default=None)
    args = ap.parse_args()
    if args.shell_dir is not None:
        return run_suite(args.shell_dir)
    with tempfile.TemporaryDirectory(prefix="caelrename-ui-shell-") as td:
        out = Path(td)
        emit_shell(out)
        return run_suite(out)


if __name__ == "__main__":
    sys.exit(main())
