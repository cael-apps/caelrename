use cael_core::themes::BUILTIN_THEMES;

const REQUIRED_VARS: &[&str] = &[
    "--bg",
    "--bg-elevated",
    "--bg-toolbar",
    "--bg-hover",
    "--bg-active",
    "--text",
    "--text-muted",
    "--border",
    "--border-muted",
    "--accent",
    "--accent-fg",
    "--code-bg",
    "--inline-code-bg",
    "--quote-border",
    "--table-alt",
    "--shadow",
    "--find-bg",
    "--find-active-bg",
    "--find-active-fg",
    "--alert-note",
    "--alert-tip",
    "--alert-important",
    "--alert-warning",
    "--alert-caution",
    "--scrollbar-track",
    "--scrollbar-thumb",
    "--scrollbar-thumb-hover",
];

fn parse_hex_rgb(raw: &str) -> Option<(u8, u8, u8)> {
    let hex = raw.trim().strip_prefix('#')?;
    if !hex.is_ascii() {
        return None;
    }
    if hex.len() == 6 {
        Some((
            u8::from_str_radix(&hex[0..2], 16).ok()?,
            u8::from_str_radix(&hex[2..4], 16).ok()?,
            u8::from_str_radix(&hex[4..6], 16).ok()?,
        ))
    } else if hex.len() == 3 {
        Some((
            u8::from_str_radix(&hex[0..1], 16).ok()? * 17,
            u8::from_str_radix(&hex[1..2], 16).ok()? * 17,
            u8::from_str_radix(&hex[2..3], 16).ok()? * 17,
        ))
    } else {
        None
    }
}

fn strip_css_comments(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            out.push(' ');
        } else {
            let ch = input[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn find_theme_block(theme_css: &str, dark: bool) -> Option<&str> {
    let needle = if dark {
        "data-theme=\"dark\""
    } else {
        "data-theme=\"light\""
    };
    let pos = theme_css.find(needle)?;
    let after = &theme_css[pos..];
    let open = after.find('{')?;
    let rest = &after[open + 1..];
    let close = rest.find('}')?;
    Some(&rest[..close])
}

fn find_css_var(block: &str, var_name: &str) -> Option<String> {
    let clean = strip_css_comments(block);
    for decl in clean.split(';') {
        if let Some((lhs, rhs)) = decl.split_once(':') {
            if lhs.trim() == var_name {
                return Some(rhs.trim().to_string());
            }
        }
    }
    None
}

fn srgb_luminance((r, g, b): (u8, u8, u8)) -> f64 {
    let ch = |v: u8| {
        let c = v as f64 / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * ch(r) + 0.7152 * ch(g) + 0.0722 * ch(b)
}

fn contrast(a: (u8, u8, u8), b: (u8, u8, u8)) -> f64 {
    let (hi, lo) = {
        let l1 = srgb_luminance(a);
        let l2 = srgb_luminance(b);
        if l1 >= l2 {
            (l1, l2)
        } else {
            (l2, l1)
        }
    };
    (hi + 0.05) / (lo + 0.05)
}

#[test]
fn test_all_builtin_themes_pass_wcag_aa() {
    assert!(BUILTIN_THEMES.len() >= 12);
    for (id, _name, css) in BUILTIN_THEMES {
        let light = find_theme_block(css, false).expect("light block");
        let dark = find_theme_block(css, true).expect("dark block");
        for var in REQUIRED_VARS {
            assert!(
                find_css_var(light, var).is_some(),
                "{id} light missing {var}"
            );
            assert!(find_css_var(dark, var).is_some(), "{id} dark missing {var}");
        }
        for (mode, block) in [("light", light), ("dark", dark)] {
            let hex = |v: &str| parse_hex_rgb(&find_css_var(block, v).unwrap()).unwrap();
            let bg = hex("--bg");
            let bg_elev = hex("--bg-elevated");
            let bg_tb = hex("--bg-toolbar");
            let text = hex("--text");
            let muted = hex("--text-muted");
            let accent = hex("--accent");
            let accent_fg = hex("--accent-fg");
            let tip = hex("--alert-tip");
            let warn = hex("--alert-warning");
            let caution = hex("--alert-caution");
            for (label, fg, b) in [
                ("text/bg", text, bg),
                ("text/bg-toolbar", text, bg_tb),
                ("text-muted/bg", muted, bg),
                ("text-muted/bg-elevated", muted, bg_elev),
                ("accent/bg", accent, bg),
                ("accent-fg/accent", accent_fg, accent),
                ("alert-warning/bg-toolbar", warn, bg_tb),
                ("alert-tip/bg-elevated", tip, bg_elev),
                ("alert-caution/bg-elevated", caution, bg_elev),
            ] {
                let r = contrast(fg, b);
                assert!(
                    r >= 4.5,
                    "theme {id} {mode} {label} contrast {r:.2}:1 below WCAG AA 4.5:1"
                );
            }
        }
    }
}
