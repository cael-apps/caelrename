use crate::tags::FileTags;
use regex::RegexBuilder;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const MAX_RULES: usize = 64;
pub const MAX_REGEX_PATTERN_LEN: usize = 512;
pub const MAX_RULE_FIELD_CHARS: usize = 512;
pub const MAX_REGEX_SIZE_BYTES: usize = 1024 * 1024;
pub const MAX_OUTPUT_NAME_BYTES: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleTarget {
    #[default]
    Stem,
    Extension,
    FullName,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaseMode {
    #[default]
    Lower,
    Upper,
    Title,
    Sentence,
    SnakeCase,
    KebabCase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Position {
    #[default]
    Prefix,
    Suffix,
    Replace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PadSide {
    #[default]
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtMode {
    #[default]
    Keep,
    Replace,
    Lower,
    Upper,
    Strip,
    Append,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RuleKind {
    FindReplace {
        find: String,
        replace: String,
        #[serde(default)]
        case_sensitive: bool,
        #[serde(default)]
        target: RuleTarget,
    },
    RegexReplace {
        pattern: String,
        replace: String,
        #[serde(default)]
        case_sensitive: bool,
        #[serde(default)]
        target: RuleTarget,
    },
    Case {
        mode: CaseMode,
        #[serde(default)]
        target: RuleTarget,
    },
    Counter {
        #[serde(default = "default_counter_start")]
        start: i64,
        #[serde(default = "default_counter_step")]
        step: i64,
        #[serde(default = "default_pad_width")]
        pad_width: usize,
        #[serde(default)]
        position: Position,
        #[serde(default)]
        separator: String,
    },
    TrimPadSlice {
        #[serde(default)]
        trim_whitespace: bool,
        #[serde(default)]
        trim_chars: String,
        #[serde(default)]
        slice_start: Option<usize>,
        #[serde(default)]
        slice_end: Option<usize>,
        #[serde(default)]
        pad_side: PadSide,
        #[serde(default)]
        pad_len: usize,
        #[serde(default)]
        pad_char: String,
        #[serde(default)]
        target: RuleTarget,
    },
    Extension {
        mode: ExtMode,
        #[serde(default)]
        value: String,
    },
    InsertTemplate {
        template: String,
        #[serde(default)]
        position: Position,
        #[serde(default)]
        separator: String,
    },
    RemoveChars {
        chars: String,
        #[serde(default)]
        collapse_spaces: bool,
        #[serde(default)]
        target: RuleTarget,
    },
}

fn default_counter_start() -> i64 {
    1
}
fn default_counter_step() -> i64 {
    1
}
fn default_pad_width() -> usize {
    3
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub id: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub spec: RuleKind,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize)]
pub struct RuleCompileError {
    pub rule_id: String,
    pub message: String,
}

pub struct RuleContext<'a> {
    pub index: usize,
    pub parent_name: &'a str,
    pub tags: &'a FileTags,
}

pub struct CompiledPipeline {
    rules: Vec<CompiledRule>,
    pub errors: Vec<RuleCompileError>,
    pub needs_exif: bool,
    pub needs_audio: bool,
}

enum CompiledRule {
    FindReplace {
        find: String,
        replace: String,
        case_sensitive: bool,
        ci_regex: Option<regex::Regex>,
        target: RuleTarget,
    },
    RegexReplace {
        regex: regex::Regex,
        replace: String,
        target: RuleTarget,
    },
    Case {
        mode: CaseMode,
        target: RuleTarget,
    },
    Counter {
        start: i64,
        step: i64,
        pad_width: usize,
        position: Position,
        separator: String,
    },
    TrimPadSlice {
        trim_whitespace: bool,
        trim_chars: String,
        slice_start: Option<usize>,
        slice_end: Option<usize>,
        pad_side: PadSide,
        pad_len: usize,
        pad_char: char,
        target: RuleTarget,
    },
    Extension {
        mode: ExtMode,
        value: String,
    },
    InsertTemplate {
        template: String,
        position: Position,
        separator: String,
    },
    RemoveChars {
        chars: Vec<char>,
        collapse_spaces: bool,
        target: RuleTarget,
    },
}

impl CompiledPipeline {
    pub fn compile(rules: &[Rule]) -> Self {
        let mut compiled = Vec::new();
        let mut errors = Vec::new();
        let mut needs_exif = false;
        let mut needs_audio = false;

        for rule in rules.iter().take(MAX_RULES) {
            if !rule.enabled {
                continue;
            }
            let too_long = |s: &str| s.chars().count() > MAX_RULE_FIELD_CHARS;
            match &rule.spec {
                RuleKind::FindReplace {
                    find,
                    replace,
                    case_sensitive,
                    target,
                } => {
                    if find.is_empty() {
                        continue;
                    }
                    if too_long(find) || too_long(replace) {
                        errors.push(RuleCompileError {
                            rule_id: rule.id.clone(),
                            message: format!(
                                "Find/replace fields exceed {MAX_RULE_FIELD_CHARS} characters."
                            ),
                        });
                        continue;
                    }
                    let ci_regex = if *case_sensitive {
                        None
                    } else {
                        match RegexBuilder::new(&regex::escape(find))
                            .case_insensitive(true)
                            .size_limit(MAX_REGEX_SIZE_BYTES)
                            .build()
                        {
                            Ok(re) => Some(re),
                            Err(err) => {
                                errors.push(RuleCompileError {
                                    rule_id: rule.id.clone(),
                                    message: err.to_string(),
                                });
                                continue;
                            }
                        }
                    };
                    compiled.push(CompiledRule::FindReplace {
                        find: find.clone(),
                        replace: replace.clone(),
                        case_sensitive: *case_sensitive,
                        ci_regex,
                        target: *target,
                    });
                }
                RuleKind::RegexReplace {
                    pattern,
                    replace,
                    case_sensitive,
                    target,
                } => {
                    if pattern.is_empty() {
                        continue;
                    }
                    if pattern.chars().count() > MAX_REGEX_PATTERN_LEN || too_long(replace) {
                        errors.push(RuleCompileError {
                            rule_id: rule.id.clone(),
                            message: format!(
                                "Regex pattern or replacement exceeds {MAX_REGEX_PATTERN_LEN} characters."
                            ),
                        });
                        continue;
                    }
                    match RegexBuilder::new(pattern)
                        .case_insensitive(!case_sensitive)
                        .size_limit(MAX_REGEX_SIZE_BYTES)
                        .dfa_size_limit(MAX_REGEX_SIZE_BYTES)
                        .build()
                    {
                        Ok(regex) => compiled.push(CompiledRule::RegexReplace {
                            regex,
                            replace: replace.clone(),
                            target: *target,
                        }),
                        Err(err) => errors.push(RuleCompileError {
                            rule_id: rule.id.clone(),
                            message: err.to_string(),
                        }),
                    }
                }
                RuleKind::Case { mode, target } => {
                    compiled.push(CompiledRule::Case {
                        mode: *mode,
                        target: *target,
                    });
                }
                RuleKind::Counter {
                    start,
                    step,
                    pad_width,
                    position,
                    separator,
                } => {
                    if too_long(separator) {
                        errors.push(RuleCompileError {
                            rule_id: rule.id.clone(),
                            message: format!(
                                "Counter separator exceeds {MAX_RULE_FIELD_CHARS} characters."
                            ),
                        });
                        continue;
                    }
                    compiled.push(CompiledRule::Counter {
                        start: *start,
                        step: *step,
                        pad_width: (*pad_width).min(16),
                        position: *position,
                        separator: separator.clone(),
                    });
                }
                RuleKind::TrimPadSlice {
                    trim_whitespace,
                    trim_chars,
                    slice_start,
                    slice_end,
                    pad_side,
                    pad_len,
                    pad_char,
                    target,
                } => {
                    if too_long(trim_chars) {
                        errors.push(RuleCompileError {
                            rule_id: rule.id.clone(),
                            message: format!(
                                "Trim characters exceed {MAX_RULE_FIELD_CHARS} characters."
                            ),
                        });
                        continue;
                    }
                    let ch = pad_char.chars().next().unwrap_or('0');
                    compiled.push(CompiledRule::TrimPadSlice {
                        trim_whitespace: *trim_whitespace,
                        trim_chars: trim_chars.clone(),
                        slice_start: *slice_start,
                        slice_end: *slice_end,
                        pad_side: *pad_side,
                        pad_len: (*pad_len).min(256),
                        pad_char: ch,
                        target: *target,
                    });
                }
                RuleKind::Extension { mode, value } => {
                    if too_long(value) {
                        errors.push(RuleCompileError {
                            rule_id: rule.id.clone(),
                            message: format!(
                                "Extension value exceeds {MAX_RULE_FIELD_CHARS} characters."
                            ),
                        });
                        continue;
                    }
                    compiled.push(CompiledRule::Extension {
                        mode: *mode,
                        value: value.clone(),
                    });
                }
                RuleKind::InsertTemplate {
                    template,
                    position,
                    separator,
                } => {
                    if too_long(template) || too_long(separator) {
                        errors.push(RuleCompileError {
                            rule_id: rule.id.clone(),
                            message: format!(
                                "Template or separator exceeds {MAX_RULE_FIELD_CHARS} characters."
                            ),
                        });
                        continue;
                    }
                    let (exif, audio) = crate::tags::templates_need_media_tags(template);
                    needs_exif |= exif;
                    needs_audio |= audio;
                    compiled.push(CompiledRule::InsertTemplate {
                        template: template.clone(),
                        position: *position,
                        separator: separator.clone(),
                    });
                }
                RuleKind::RemoveChars {
                    chars,
                    collapse_spaces,
                    target,
                } => {
                    if too_long(chars) {
                        errors.push(RuleCompileError {
                            rule_id: rule.id.clone(),
                            message: format!(
                                "Remove-characters field exceeds {MAX_RULE_FIELD_CHARS} characters."
                            ),
                        });
                        continue;
                    }
                    compiled.push(CompiledRule::RemoveChars {
                        chars: chars.chars().collect(),
                        collapse_spaces: *collapse_spaces,
                        target: *target,
                    });
                }
            }
        }

        if rules.len() > MAX_RULES {
            errors.push(RuleCompileError {
                rule_id: "pipeline".to_string(),
                message: format!("Only the first {MAX_RULES} rules are applied."),
            });
        }

        Self {
            rules: compiled,
            errors,
            needs_exif,
            needs_audio,
        }
    }

    pub fn has_active_rules(&self) -> bool {
        !self.rules.is_empty()
    }

    /// Applies the compiled rule pipeline to a UTF-8 filename.
    ///
    /// Returns `(proposed_name, truncated)` where `truncated` is `true` if output hit
    /// `MAX_OUTPUT_NAME_BYTES`.
    pub fn apply(&self, original: &str, is_dir: bool, ctx: &RuleContext<'_>) -> (String, bool) {
        let mut current = original.to_string();
        let mut truncated = false;

        for rule in &self.rules {
            let (stem, ext) = split_stem_ext(&current, is_dir);
            let next = match rule {
                CompiledRule::FindReplace {
                    find,
                    replace,
                    case_sensitive,
                    ci_regex,
                    target,
                } => apply_to_target(&stem, &ext, is_dir, *target, |s| {
                    if *case_sensitive {
                        s.replace(find.as_str(), replace.as_str())
                    } else if let Some(re) = ci_regex {
                        re.replace_all(s, regex::NoExpand(replace.as_str()))
                            .into_owned()
                    } else {
                        s.to_string()
                    }
                }),
                CompiledRule::RegexReplace {
                    regex,
                    replace,
                    target,
                } => apply_to_target(&stem, &ext, is_dir, *target, |s| {
                    regex.replace_all(s, replace.as_str()).into_owned()
                }),
                CompiledRule::Case { mode, target } => {
                    apply_to_target(&stem, &ext, is_dir, *target, |s| apply_case(s, *mode))
                }
                CompiledRule::Counter {
                    start,
                    step,
                    pad_width,
                    position,
                    separator,
                } => {
                    let value = start.saturating_add(step.saturating_mul(ctx.index as i64));
                    let formatted = if value < 0 {
                        let abs = value.unsigned_abs();
                        format!("-{abs:0width$}", width = pad_width.saturating_sub(1))
                    } else {
                        format!("{value:0width$}", width = *pad_width)
                    };
                    let new_stem = match position {
                        Position::Prefix => {
                            if stem.is_empty() {
                                formatted
                            } else {
                                format!("{formatted}{separator}{stem}")
                            }
                        }
                        Position::Suffix => {
                            if stem.is_empty() {
                                formatted
                            } else {
                                format!("{stem}{separator}{formatted}")
                            }
                        }
                        Position::Replace => formatted,
                    };
                    join_stem_ext(&new_stem, &ext, is_dir)
                }
                CompiledRule::TrimPadSlice {
                    trim_whitespace,
                    trim_chars,
                    slice_start,
                    slice_end,
                    pad_side,
                    pad_len,
                    pad_char,
                    target,
                } => apply_to_target(&stem, &ext, is_dir, *target, |s| {
                    let mut v = s.to_string();
                    if *trim_whitespace {
                        v = v.trim().to_string();
                    }
                    if !trim_chars.is_empty() {
                        let trim_set: Vec<char> = trim_chars.chars().collect();
                        v = v.trim_matches(|c| trim_set.contains(&c)).to_string();
                    }
                    if slice_start.is_some() || slice_end.is_some() {
                        let chars: Vec<char> = v.chars().collect();
                        let start = slice_start.unwrap_or(0).min(chars.len());
                        let end = slice_end.unwrap_or(chars.len()).min(chars.len());
                        if start < end {
                            v = chars[start..end].iter().collect();
                        } else {
                            v.clear();
                        }
                    }
                    let char_len = v.chars().count();
                    if *pad_len > char_len {
                        let pad: String =
                            std::iter::repeat_n(*pad_char, *pad_len - char_len).collect();
                        v = match pad_side {
                            PadSide::Left => format!("{pad}{v}"),
                            PadSide::Right => format!("{v}{pad}"),
                        };
                    }
                    v
                }),
                CompiledRule::Extension { mode, value } => {
                    if is_dir {
                        current.clone()
                    } else {
                        let clean_val = value.trim_start_matches('.');
                        let new_ext = match mode {
                            ExtMode::Keep => ext,
                            ExtMode::Replace => clean_val.to_string(),
                            ExtMode::Lower => ext.to_lowercase(),
                            ExtMode::Upper => ext.to_uppercase(),
                            ExtMode::Strip => String::new(),
                            ExtMode::Append => {
                                if ext.is_empty() {
                                    clean_val.to_string()
                                } else {
                                    format!("{ext}.{clean_val}")
                                }
                            }
                        };
                        join_stem_ext(&stem, &new_ext, false)
                    }
                }
                CompiledRule::InsertTemplate {
                    template,
                    position,
                    separator,
                } => {
                    let expanded = expand_template(template, ctx, &stem, &ext);
                    let new_stem = match position {
                        Position::Prefix => {
                            if expanded.is_empty() {
                                stem
                            } else if stem.is_empty() {
                                expanded
                            } else {
                                format!("{expanded}{separator}{stem}")
                            }
                        }
                        Position::Suffix => {
                            if expanded.is_empty() {
                                stem
                            } else if stem.is_empty() {
                                expanded
                            } else {
                                format!("{stem}{separator}{expanded}")
                            }
                        }
                        Position::Replace => expanded,
                    };
                    join_stem_ext(&new_stem, &ext, is_dir)
                }
                CompiledRule::RemoveChars {
                    chars,
                    collapse_spaces,
                    target,
                } => apply_to_target(&stem, &ext, is_dir, *target, |s| {
                    let mut out = String::with_capacity(s.len());
                    let mut prev_space = false;
                    for ch in s.chars() {
                        if chars.contains(&ch) {
                            continue;
                        }
                        if *collapse_spaces && ch.is_whitespace() {
                            if !prev_space {
                                out.push(' ');
                                prev_space = true;
                            }
                            continue;
                        }
                        prev_space = false;
                        out.push(ch);
                    }
                    if *collapse_spaces {
                        out.trim().to_string()
                    } else {
                        out
                    }
                }),
            };

            if next.len() > MAX_OUTPUT_NAME_BYTES {
                current = truncate_utf8_boundary(&next, MAX_OUTPUT_NAME_BYTES).to_string();
                truncated = true;
            } else {
                current = next;
            }
        }

        (current, truncated)
    }
}

/// Splits a filename into `(stem, ext)` without leading `.` on `ext`.
/// Directories and dotfiles without a second dot (like `.gitignore`) keep the whole name as stem.
pub fn split_stem_ext(name: &str, is_dir: bool) -> (String, String) {
    if is_dir {
        return (name.to_string(), String::new());
    }
    if let Some(dot) = name.rfind('.') {
        if dot > 0 && dot + 1 < name.len() {
            return (name[..dot].to_string(), name[dot + 1..].to_string());
        }
    }
    (name.to_string(), String::new())
}

pub fn join_stem_ext(stem: &str, ext: &str, is_dir: bool) -> String {
    if is_dir || ext.is_empty() {
        stem.to_string()
    } else {
        format!("{stem}.{ext}")
    }
}

fn apply_to_target<F>(stem: &str, ext: &str, is_dir: bool, target: RuleTarget, f: F) -> String
where
    F: FnOnce(&str) -> String,
{
    match target {
        RuleTarget::Stem => join_stem_ext(&f(stem), ext, is_dir),
        RuleTarget::Extension => {
            if is_dir {
                stem.to_string()
            } else {
                join_stem_ext(stem, &f(ext), false)
            }
        }
        RuleTarget::FullName => f(&join_stem_ext(stem, ext, is_dir)),
    }
}

fn truncate_utf8_boundary(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn apply_case(input: &str, mode: CaseMode) -> String {
    match mode {
        CaseMode::Lower => input.to_lowercase(),
        CaseMode::Upper => input.to_uppercase(),
        CaseMode::Sentence => {
            let mut chars = input.chars();
            let Some(first) = chars.next() else {
                return String::new();
            };
            let mut out = first.to_uppercase().to_string();
            out.push_str(&chars.as_str().to_lowercase());
            out
        }
        CaseMode::Title => {
            let mut out = String::with_capacity(input.len());
            let mut new_word = true;
            for ch in input.chars() {
                if ch.is_alphanumeric() {
                    if new_word {
                        for uc in ch.to_uppercase() {
                            out.push(uc);
                        }
                        new_word = false;
                    } else {
                        for lc in ch.to_lowercase() {
                            out.push(lc);
                        }
                    }
                } else {
                    out.push(ch);
                    new_word = true;
                }
            }
            out
        }
        CaseMode::SnakeCase => join_words(input, '_'),
        CaseMode::KebabCase => join_words(input, '-'),
    }
}

fn join_words(input: &str, sep: char) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len() + 4);
    let mut prev_sep = true;
    for (i, &ch) in chars.iter().enumerate() {
        if ch.is_alphanumeric() {
            let prev = if i > 0 { Some(chars[i - 1]) } else { None };
            let next = chars.get(i + 1).copied();
            let boundary = ch.is_uppercase()
                && !prev_sep
                && (prev.is_some_and(|p| p.is_lowercase() || p.is_numeric())
                    || (prev.is_some_and(|p| p.is_uppercase())
                        && next.is_some_and(|n| n.is_lowercase())));
            if boundary {
                out.push(sep);
            }
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
            prev_sep = false;
        } else if !prev_sep {
            out.push(sep);
            prev_sep = true;
        }
    }
    while out.ends_with(sep) {
        out.pop();
    }
    out
}

/// Single-pass `O(N)` template expander with `{{`/`}}` literal brace escapes.
/// Never re-scans expanded tag values.
fn expand_template(template: &str, ctx: &RuleContext<'_>, stem: &str, ext: &str) -> String {
    let mut out = String::with_capacity(template.len());
    let mut chars = template.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '{' {
            if chars.peek() == Some(&'{') {
                chars.next();
                out.push('{');
                continue;
            }
            let mut token = String::new();
            let mut closed = false;
            for tc in chars.by_ref() {
                if tc == '}' {
                    closed = true;
                    break;
                }
                if token.len() < 128 {
                    token.push(tc);
                }
            }
            if closed {
                let val = if token == "n" {
                    (ctx.index + 1).to_string()
                } else if let Some(spec) = token.strip_prefix("n:") {
                    let width = spec
                        .trim_start_matches('0')
                        .parse::<usize>()
                        .unwrap_or(1)
                        .min(16);
                    format!("{:0width$}", ctx.index + 1, width = width)
                } else {
                    ctx.tags.lookup_token(&token, ctx.parent_name, stem, ext)
                };
                out.push_str(&val);
            } else {
                out.push('{');
                out.push_str(&token);
            }
        } else if ch == '}' && chars.peek() == Some(&'}') {
            chars.next();
            out.push('}');
        } else {
            out.push(ch);
        }
    }
    out
}

pub fn token_reference_list() -> HashMap<&'static str, &'static str> {
    let mut m = HashMap::new();
    m.insert("{name}", "Current stem");
    m.insert("{ext}", "File extension");
    m.insert("{parent}", "Parent folder name");
    m.insert("{date:modified}", "Modified date (YYYY-MM-DD)");
    m.insert("{date:created}", "Created date (YYYY-MM-DD)");
    m.insert("{exif:date}", "EXIF photo date (YYYY-MM-DD)");
    m.insert("{exif:datetime}", "EXIF timestamp");
    m.insert("{exif:camera}", "Camera make & model");
    m.insert("{exif:iso}", "ISO speed");
    m.insert("{audio:artist}", "Audio artist");
    m.insert("{audio:album}", "Audio album");
    m.insert("{audio:title}", "Audio title");
    m.insert("{audio:track}", "Track number (01)");
    m.insert("{audio:year}", "Release year");
    m.insert("{n:03}", "Zero-padded index");
    m
}
