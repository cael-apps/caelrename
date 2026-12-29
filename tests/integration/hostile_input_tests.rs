use caelrename::executor::{
    execute_plan, execute_steps_with_hook, execute_undo_tx, rename_no_clobber, ExecStep,
};
use caelrename::journal::{JournalStep, JournalTx, UndoJournal};
use caelrename::planner::{build_plan, IssueCode, RowStatus};
use caelrename::presets::{
    delete_user_preset, load_all_presets, sanitize_preset_id, save_user_preset,
};
use caelrename::raw_name::{RawOsString, RawPath, RawRelDir};
use caelrename::rules::{
    CaseMode, CompiledPipeline, ExtMode, PadSide, Position, Rule, RuleContext, RuleKind,
    RuleTarget, MAX_REGEX_PATTERN_LEN, MAX_RULE_FIELD_CHARS,
};
use caelrename::scanner::{
    ensure_media_tags_loaded, scan_directory_with_fs_mode, ScanOptions, ScanSnapshot, ScannedEntry,
};
use caelrename::tags::{read_media_tags, FileTags};
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::Path;
use std::time::Instant;
use tempfile::TempDir;

fn rule(id: &str, spec: RuleKind) -> Rule {
    Rule {
        id: id.to_string(),
        enabled: true,
        spec,
    }
}

fn default_scan_opts() -> ScanOptions {
    ScanOptions {
        recursive: false,
        include_files: true,
        include_folders: false,
        show_hidden: false,
    }
}

#[test]
fn test_cyclic_swap_and_three_cycle_with_undo() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    std::fs::write(root.join("a.txt"), b"alpha").unwrap();
    std::fs::write(root.join("b.txt"), b"beta").unwrap();

    let snap =
        scan_directory_with_fs_mode(root, &default_scan_opts(), cfg!(not(target_os = "windows")))
            .unwrap();
    let rules = vec![
        rule(
            "1",
            RuleKind::FindReplace {
                find: "a".into(),
                replace: "__tmp__".into(),
                case_sensitive: true,
                target: RuleTarget::Stem,
            },
        ),
        rule(
            "2",
            RuleKind::FindReplace {
                find: "b".into(),
                replace: "a".into(),
                case_sensitive: true,
                target: RuleTarget::Stem,
            },
        ),
        rule(
            "3",
            RuleKind::FindReplace {
                find: "__tmp__".into(),
                replace: "b".into(),
                case_sensitive: true,
                target: RuleTarget::Stem,
            },
        ),
    ];
    let plan = build_plan(&snap, &rules);
    assert!(
        plan.summary.can_apply,
        "plan should be valid: {:?}",
        plan.items
    );
    assert_eq!(plan.summary.cycle_count, 2);
    assert!(plan
        .items
        .iter()
        .all(|i| i.status == RowStatus::Cycle && i.via_staging));

    let success = execute_plan(&plan).unwrap();
    assert_eq!(success.renamed_count, 2);
    assert_eq!(std::fs::read(root.join("a.txt")).unwrap(), b"beta");
    assert_eq!(std::fs::read(root.join("b.txt")).unwrap(), b"alpha");

    // Verify no leftover stage files.
    let names: Vec<_> = std::fs::read_dir(root)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(!names.iter().any(|n| n.contains(".caelrename-stage-")));

    // Undo the cycle cleanly!
    let undone = execute_undo_tx(&success.tx, cfg!(not(target_os = "windows"))).unwrap();
    assert_eq!(undone.renamed_count, 2);
    assert_eq!(std::fs::read(root.join("a.txt")).unwrap(), b"alpha");
    assert_eq!(std::fs::read(root.join("b.txt")).unwrap(), b"beta");

    // 3-cycle: a -> b -> c -> a
    std::fs::write(root.join("c.txt"), b"gamma").unwrap();
    let snap3 =
        scan_directory_with_fs_mode(root, &default_scan_opts(), cfg!(not(target_os = "windows")))
            .unwrap();
    let rules3 = vec![
        rule(
            "1",
            RuleKind::FindReplace {
                find: "a".into(),
                replace: "__1__".into(),
                case_sensitive: true,
                target: RuleTarget::Stem,
            },
        ),
        rule(
            "2",
            RuleKind::FindReplace {
                find: "b".into(),
                replace: "__2__".into(),
                case_sensitive: true,
                target: RuleTarget::Stem,
            },
        ),
        rule(
            "3",
            RuleKind::FindReplace {
                find: "c".into(),
                replace: "__3__".into(),
                case_sensitive: true,
                target: RuleTarget::Stem,
            },
        ),
        rule(
            "4",
            RuleKind::FindReplace {
                find: "__1__".into(),
                replace: "b".into(),
                case_sensitive: true,
                target: RuleTarget::Stem,
            },
        ),
        rule(
            "5",
            RuleKind::FindReplace {
                find: "__2__".into(),
                replace: "c".into(),
                case_sensitive: true,
                target: RuleTarget::Stem,
            },
        ),
        rule(
            "6",
            RuleKind::FindReplace {
                find: "__3__".into(),
                replace: "a".into(),
                case_sensitive: true,
                target: RuleTarget::Stem,
            },
        ),
    ];
    let plan3 = build_plan(&snap3, &rules3);
    assert!(plan3.summary.can_apply);
    assert_eq!(plan3.summary.cycle_count, 3);
    let ok3 = execute_plan(&plan3).unwrap();
    assert_eq!(std::fs::read(root.join("b.txt")).unwrap(), b"alpha");
    assert_eq!(std::fs::read(root.join("c.txt")).unwrap(), b"beta");
    assert_eq!(std::fs::read(root.join("a.txt")).unwrap(), b"gamma");
    execute_undo_tx(&ok3.tx, cfg!(not(target_os = "windows"))).unwrap();
    assert_eq!(std::fs::read(root.join("a.txt")).unwrap(), b"alpha");
    assert_eq!(std::fs::read(root.join("b.txt")).unwrap(), b"beta");
    assert_eq!(std::fs::read(root.join("c.txt")).unwrap(), b"gamma");
}

#[test]
fn test_windows_case_only_rename_and_collision_semantics() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    std::fs::write(root.join("foo.txt"), b"hello").unwrap();

    // Case-insensitive planner mode (simulates Windows semantics even on Linux CI).
    let snap = scan_directory_with_fs_mode(root, &default_scan_opts(), false).unwrap();
    let rules = vec![rule(
        "1",
        RuleKind::Case {
            mode: CaseMode::Upper,
            target: RuleTarget::Stem,
        },
    )];
    let plan = build_plan(&snap, &rules);
    assert!(plan.summary.can_apply);
    assert_eq!(plan.summary.case_only_count, 1);
    assert_eq!(plan.items[0].status, RowStatus::CaseOnly);
    assert!(plan.items[0].via_staging);

    let ok = execute_plan(&plan).unwrap();
    let entries: Vec<_> = std::fs::read_dir(root)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(entries, vec!["FOO.txt".to_string()]);

    execute_undo_tx(&ok.tx, false).unwrap();
    let restored: Vec<_> = std::fs::read_dir(root)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(restored, vec!["foo.txt".to_string()]);

    // Case-insensitive target-vs-target collision: a.txt and A.txt or alpha.txt & ALPHA_2.txt -> foo.txt / FOO.txt.
    std::fs::write(root.join("bar.txt"), b"world").unwrap();
    let snap2 = scan_directory_with_fs_mode(root, &default_scan_opts(), false).unwrap();
    let collide_rules = vec![rule(
        "1",
        RuleKind::RegexReplace {
            pattern: "^(foo|bar)$".into(),
            replace: "SAME".into(),
            case_sensitive: false,
            target: RuleTarget::Stem,
        },
    )];
    let plan2 = build_plan(&snap2, &collide_rules);
    assert!(!plan2.summary.can_apply);
    assert_eq!(plan2.summary.error_count, 2);
    assert!(plan2.items.iter().all(|i| i
        .issues
        .iter()
        .any(|iss| iss.code == IssueCode::TargetCollision)));
}

#[test]
fn test_path_traversal_and_directory_confinement_rejected() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    std::fs::write(root.join("sample.txt"), b"ok").unwrap();
    let snap = scan_directory_with_fs_mode(root, &default_scan_opts(), false).unwrap();

    for (target, find, payload) in [
        (RuleTarget::Stem, "sample", "../evil"),
        (RuleTarget::Stem, "sample", "..\\evil"),
        (RuleTarget::Stem, "sample", "sub/escape"),
        (RuleTarget::Stem, "sample", "sub\\escape"),
        (RuleTarget::Stem, "sample", "/etc/passwd"),
        (RuleTarget::Stem, "sample", r"C:\Windows\evil"),
        (RuleTarget::Stem, "sample", r"\\server\share\x"),
        (RuleTarget::Stem, "sample", "file:stream"),
        (RuleTarget::FullName, "sample.txt", ".."),
        (RuleTarget::FullName, "sample.txt", "."),
        (RuleTarget::Stem, "sample", "bad\0name"),
        (RuleTarget::Stem, "sample", "a<b>c"),
        (RuleTarget::Stem, "sample", "what?"),
    ] {
        let rules = vec![rule(
            "1",
            RuleKind::FindReplace {
                find: find.into(),
                replace: payload.into(),
                case_sensitive: true,
                target,
            },
        )];
        let plan = build_plan(&snap, &rules);
        assert!(
            !plan.summary.can_apply,
            "traversal/illegal payload {payload:?} must be blocked"
        );
        assert_eq!(plan.summary.error_count, 1, "payload={payload:?}");
        assert!(
            execute_plan(&plan).is_err(),
            "execute_plan must refuse blocked plan for {payload:?}"
        );
    }
}

#[test]
fn test_windows_reserved_names_and_trailing_dots_spaces() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    std::fs::write(root.join("doc.txt"), b"ok").unwrap();
    let snap = scan_directory_with_fs_mode(root, &default_scan_opts(), false).unwrap();

    for reserved in [
        "CON", "con", "PRN", "AUX", "NUL", "COM1", "COM9", "LPT1", "LPT9",
    ] {
        let rules = vec![rule(
            "1",
            RuleKind::FindReplace {
                find: "doc".into(),
                replace: reserved.into(),
                case_sensitive: true,
                target: RuleTarget::Stem,
            },
        )];
        let plan = build_plan(&snap, &rules);
        assert!(!plan.summary.can_apply, "{reserved} must be blocked");
        assert!(plan.items[0]
            .issues
            .iter()
            .any(|i| i.code == IssueCode::ReservedName));
    }

    for trailing in ["doc.", "doc ", "doc. "] {
        let rules = vec![
            rule(
                "1",
                RuleKind::Extension {
                    mode: ExtMode::Strip,
                    value: String::new(),
                },
            ),
            rule(
                "2",
                RuleKind::FindReplace {
                    find: "doc".into(),
                    replace: trailing.into(),
                    case_sensitive: true,
                    target: RuleTarget::FullName,
                },
            ),
        ];
        let plan = build_plan(&snap, &rules);
        assert!(!plan.summary.can_apply, "{trailing:?} must be blocked");
        assert!(plan.items[0]
            .issues
            .iter()
            .any(|i| i.code == IssueCode::TrailingDotOrSpace));
    }
}

#[test]
fn test_redos_regex_linear_time_and_pattern_cap() {
    let evil_input = format!("{}!", "a".repeat(60));
    let rules = vec![rule(
        "1",
        RuleKind::RegexReplace {
            pattern: "(a+)+$".into(),
            replace: "x".into(),
            case_sensitive: true,
            target: RuleTarget::Stem,
        },
    )];
    let t0 = Instant::now();
    let pipe = CompiledPipeline::compile(&rules);
    assert!(pipe.errors.is_empty());
    let tags = FileTags::default();
    let ctx = RuleContext {
        index: 0,
        parent_name: "p",
        tags: &tags,
    };
    let (out, _) = pipe.apply(&evil_input, false, &ctx);
    assert_eq!(out, evil_input);
    assert!(
        t0.elapsed().as_millis() < 200,
        "linear-time regex must finish immediately"
    );

    // Oversized regex pattern rejected.
    let huge_pat = "a".repeat(MAX_REGEX_PATTERN_LEN + 10);
    let cap_pipe = CompiledPipeline::compile(&[rule(
        "big",
        RuleKind::RegexReplace {
            pattern: huge_pat,
            replace: "x".into(),
            case_sensitive: true,
            target: RuleTarget::Stem,
        },
    )]);
    assert_eq!(cap_pipe.errors.len(), 1);
}

#[test]
fn test_collision_against_untouched_existing_file_and_hidden_file() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    std::fs::write(root.join("alpha.txt"), b"from-alpha").unwrap();
    std::fs::write(root.join("beta.txt"), b"keep-beta").unwrap();
    std::fs::write(root.join(".hidden"), b"keep-hidden").unwrap();

    // Even when `show_hidden` is false, `.hidden` is tracked in `existing_by_dir`.
    let snap = scan_directory_with_fs_mode(root, &default_scan_opts(), false).unwrap();

    let collide_visible = vec![rule(
        "1",
        RuleKind::FindReplace {
            find: "alpha".into(),
            replace: "BETA".into(),
            case_sensitive: true,
            target: RuleTarget::Stem,
        },
    )];
    let plan = build_plan(&snap, &collide_visible);
    assert!(!plan.summary.can_apply);
    assert!(plan.items.iter().any(|i| i
        .issues
        .iter()
        .any(|iss| iss.code == IssueCode::ExistingCollision)));
    assert_eq!(std::fs::read(root.join("beta.txt")).unwrap(), b"keep-beta");

    let collide_hidden = vec![rule(
        "1",
        RuleKind::FindReplace {
            find: "alpha.txt".into(),
            replace: ".hidden".into(),
            case_sensitive: true,
            target: RuleTarget::FullName,
        },
    )];
    let plan_h = build_plan(&snap, &collide_hidden);
    assert!(!plan_h.summary.can_apply);
    assert!(plan_h.items.iter().any(|i| i
        .issues
        .iter()
        .any(|iss| iss.code == IssueCode::ExistingCollision)));
}

#[test]
fn test_non_utf8_linux_osstr_preserved_without_panic() {
    let tmp = TempDir::new().unwrap();
    let raw_non_utf8 =
        RawOsString::RawBytes(vec![b'f', b'o', b'o', 0xFF, 0xFE, b'.', b't', b'x', b't']);
    assert!(!raw_non_utf8.is_valid_utf8());

    let mut existing_by_dir = HashMap::new();
    let mut set = HashSet::new();
    set.insert(raw_non_utf8.collision_key(true));
    existing_by_dir.insert(Vec::new(), set);

    let snap = ScanSnapshot {
        root_path: tmp.path().to_path_buf(),
        root_display: tmp.path().to_string_lossy().into_owned(),
        entries: vec![ScannedEntry {
            id: 1,
            rel_dir: RawRelDir::default(),
            name: raw_non_utf8.clone(),
            display_name: raw_non_utf8.to_lossy_string(),
            is_dir: false,
            is_symlink: false,
            is_non_utf8: true,
            has_bidi: false,
            size: 4,
            ext: "txt".to_string(),
            tags: FileTags::default(),
        }],
        existing_by_dir,
        hidden_subdir_count: 0,
        skipped_symlinks: 0,
        skipped_errors: 0,
        truncated: false,
        case_sensitive_fs: true,
    };

    let plan = build_plan(
        &snap,
        &[rule(
            "1",
            RuleKind::Case {
                mode: CaseMode::Upper,
                target: RuleTarget::Stem,
            },
        )],
    );
    assert_eq!(plan.summary.skipped_non_utf8_count, 1);
    assert_eq!(plan.items[0].status, RowStatus::SkippedNonUtf8);
    assert_eq!(plan.items[0].new_name, raw_non_utf8);

    // Lossless JSONL round-trip through UndoJournal.
    let mut journal = UndoJournal::new(50);
    journal.push(JournalTx {
        tx_id: "tx-raw".into(),
        timestamp_epoch: 100,
        root_path: RawPath::from_path(tmp.path()),
        display_root: "test".into(),
        item_count: 1,
        steps: vec![JournalStep {
            rel_dir: RawRelDir::default(),
            old_name: raw_non_utf8.clone(),
            new_name: RawOsString::from_utf8("safe.txt"),
            is_dir: false,
        }],
    });
    let jpath = tmp.path().join("journal.jsonl");
    journal.save(&jpath, None).unwrap();
    let loaded = UndoJournal::load(&jpath, None, 50);
    assert_eq!(loaded.entries[0].steps[0].old_name, raw_non_utf8);
}

#[test]
fn test_symlink_non_dereference_in_scanner_and_executor() {
    let tmp = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    let root = tmp.path();
    let outside_file = outside.path().join("secret.txt");
    std::fs::write(&outside_file, b"secret").unwrap();
    std::fs::write(root.join("normal.txt"), b"ok").unwrap();

    let link_path = root.join("link.txt");
    #[cfg(unix)]
    let created = std::os::unix::fs::symlink(&outside_file, &link_path).is_ok();
    #[cfg(windows)]
    let created = match std::os::windows::fs::symlink_file(&outside_file, &link_path) {
        Ok(()) => true,
        Err(e) if e.raw_os_error() == Some(1314) => {
            eprintln!("Skipping symlink test on Windows without privilege: {e}");
            false
        }
        Err(_) => false,
    };
    if !created {
        return;
    }

    let snap =
        scan_directory_with_fs_mode(root, &default_scan_opts(), cfg!(not(target_os = "windows")))
            .unwrap();
    assert_eq!(snap.skipped_symlinks, 1);
    let plan = build_plan(
        &snap,
        &[rule(
            "1",
            RuleKind::Case {
                mode: CaseMode::Upper,
                target: RuleTarget::Stem,
            },
        )],
    );
    let link_item = plan.items.iter().find(|i| i.is_symlink).unwrap();
    assert_eq!(link_item.status, RowStatus::SkippedSymlink);

    // Even if a caller directly passes a symlink to TxExecutor, it MUST refuse!
    let exec_res = execute_steps_with_hook(
        root,
        &[ExecStep {
            rel_dir: RawRelDir::default(),
            old_name: RawOsString::from_utf8("link.txt"),
            new_name: RawOsString::from_utf8("hijacked.txt"),
            is_dir: false,
            via_staging: false,
        }],
        cfg!(not(target_os = "windows")),
        rename_no_clobber,
    );
    assert!(exec_res.is_err());
    assert!(outside_file.exists());
}

#[test]
fn test_partial_failure_transactional_rollback_phase1_and_phase2() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    std::fs::write(root.join("a.txt"), b"alpha").unwrap();
    std::fs::write(root.join("b.txt"), b"beta").unwrap();
    std::fs::write(root.join("c.txt"), b"gamma").unwrap();

    let steps = vec![
        ExecStep {
            rel_dir: RawRelDir::default(),
            old_name: RawOsString::from_utf8("a.txt"),
            new_name: RawOsString::from_utf8("b.txt"),
            is_dir: false,
            via_staging: true,
        },
        ExecStep {
            rel_dir: RawRelDir::default(),
            old_name: RawOsString::from_utf8("b.txt"),
            new_name: RawOsString::from_utf8("c.txt"),
            is_dir: false,
            via_staging: true,
        },
        ExecStep {
            rel_dir: RawRelDir::default(),
            old_name: RawOsString::from_utf8("c.txt"),
            new_name: RawOsString::from_utf8("a.txt"),
            is_dir: false,
            via_staging: true,
        },
    ];

    // Fail on the 2nd commit step (call #5: 3 staging calls + 1 commit ok + 1 commit fail).
    let mut call_num = 0usize;
    let err = execute_steps_with_hook(root, &steps, false, |src, dst, is_dir| {
        call_num += 1;
        if call_num == 5 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "simulated mid-commit failure",
            ));
        }
        rename_no_clobber(src, dst, is_dir)
    })
    .unwrap_err();

    assert_eq!(err.rolled_back_count, 4);
    assert!(err.rollback_errors.is_empty());
    assert_eq!(std::fs::read(root.join("a.txt")).unwrap(), b"alpha");
    assert_eq!(std::fs::read(root.join("b.txt")).unwrap(), b"beta");
    assert_eq!(std::fs::read(root.join("c.txt")).unwrap(), b"gamma");
    assert_eq!(std::fs::read_dir(root).unwrap().count(), 3);
}

#[test]
fn test_undo_journal_retention_cap_and_clear() {
    let tmp = TempDir::new().unwrap();
    let jpath = tmp.path().join("undo-journal.jsonl");
    let mut j = UndoJournal::new(50);
    for i in 0..55 {
        j.push(JournalTx {
            tx_id: format!("tx-{i}"),
            timestamp_epoch: i,
            root_path: RawPath::from_path(tmp.path()),
            display_root: format!("dir-{i}"),
            item_count: 1,
            steps: Vec::new(),
        });
    }
    assert_eq!(j.entries.len(), 50);
    assert_eq!(j.entries.first().unwrap().tx_id, "tx-5");
    assert_eq!(j.entries.last().unwrap().tx_id, "tx-54");
    j.save(&jpath, None).unwrap();

    let reloaded = UndoJournal::load(&jpath, None, 50);
    assert_eq!(reloaded.entries.len(), 50);
    assert_eq!(reloaded.summaries_newest_first()[0].tx_id, "tx-54");

    j.clear();
    j.save(&jpath, None).unwrap();
    assert!(UndoJournal::load(&jpath, None, 50).entries.is_empty());
}

#[test]
fn test_presets_toml_roundtrip_and_safety() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("presets");
    assert!(sanitize_preset_id("builtin-evil").is_err());
    assert!(sanitize_preset_id("   ").is_err());
    assert_eq!(
        sanitize_preset_id("My Photo Preset!").unwrap(),
        "my-photo-preset"
    );

    let rules = vec![rule(
        "r1",
        RuleKind::Counter {
            start: 10,
            step: 2,
            pad_width: 4,
            position: Position::Suffix,
            separator: "-".into(),
        },
    )];
    let saved =
        save_user_preset(&dir, Some(tmp.path()), "Release Files", "Numbered", &rules).unwrap();
    let (all, warnings) = load_all_presets(&dir, Some(tmp.path()));
    assert!(warnings.is_empty());
    assert!(all.iter().any(|p| p.id == saved.id && p.rules == rules));

    delete_user_preset(&dir, Some(tmp.path()), &saved.id).unwrap();
    assert!(delete_user_preset(&dir, Some(tmp.path()), "builtin-web-slug").is_err());
}

#[test]
fn test_multibyte_utf8_rules_and_bidi_warning() {
    let tags = FileTags::default();
    let ctx = RuleContext {
        index: 0,
        parent_name: "📸Vacation",
        tags: &tags,
    };
    let pipe = CompiledPipeline::compile(&[rule(
        "slice",
        RuleKind::TrimPadSlice {
            trim_whitespace: true,
            trim_chars: String::new(),
            slice_start: Some(0),
            slice_end: Some(4),
            pad_side: PadSide::Right,
            pad_len: 6,
            pad_char: "😀".into(),
            target: RuleTarget::Stem,
        },
    )]);
    let (out, truncated) = pipe.apply("  日本語テスト.txt", false, &ctx);
    assert!(!truncated);
    assert_eq!(out, "日本語テ😀😀.txt");

    // Case modes.
    let case_pipe = CompiledPipeline::compile(&[rule(
        "c",
        RuleKind::Case {
            mode: CaseMode::KebabCase,
            target: RuleTarget::Stem,
        },
    )]);
    assert_eq!(
        case_pipe.apply("MyPhotoFile_v2 Final.JPG", false, &ctx).0,
        "my-photo-file-v2-final.JPG"
    );
}

#[test]
fn test_media_tag_reader_graceful_on_corrupt_files() {
    let tmp = TempDir::new().unwrap();
    let bad_jpg = tmp.path().join("corrupt.jpg");
    std::fs::write(&bad_jpg, b"\xFF\xD8not a real exif payload").unwrap();
    let bad_mp3 = tmp.path().join("corrupt.mp3");
    std::fs::write(&bad_mp3, b"ID3\x03\x00\x00garbage").unwrap();

    let mut tags = FileTags::default();
    read_media_tags(&bad_jpg, "jpg", true, true, &mut tags);
    read_media_tags(&bad_mp3, "mp3", true, true, &mut tags);
    assert!(tags.exif_loaded && tags.audio_loaded);
}

#[test]
fn test_zero_network_dependency_check_on_cargo_lock() {
    let lock_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.lock");
    if !lock_path.exists() {
        return;
    }
    let lock = std::fs::read_to_string(&lock_path).expect("read Cargo.lock");
    let forbidden = [
        "reqwest",
        "ureq",
        "hyper",
        "rustls",
        "native-tls",
        "openssl",
        "curl",
        "isahc",
        "attohttpc",
        "minreq",
        "tungstenite",
        "quinn",
        "h2",
        "hickory-resolver",
        "trust-dns-resolver",
        "socket2",
        "axum",
        "actix-web",
        "warp",
        "rocket",
        "tonic",
        "tower-http",
    ];
    for line in lock.lines() {
        if let Some(rest) = line.strip_prefix("name = \"") {
            if let Some(name) = rest.strip_suffix('"') {
                assert!(
                    !forbidden.contains(&name),
                    "Forbidden network crate found in Cargo.lock: {name}"
                );
            }
        }
    }
}

#[test]
fn test_10k_entries_planner_performance() {
    let tmp = TempDir::new().unwrap();
    let mut entries = Vec::with_capacity(10_000);
    let mut existing = HashSet::with_capacity(10_000);
    for i in 0..10_000u32 {
        let name = RawOsString::from_utf8(format!("IMG_{i:05}.JPG"));
        existing.insert(name.collision_key(false));
        entries.push(ScannedEntry {
            id: i + 1,
            rel_dir: RawRelDir::default(),
            display_name: name.to_lossy_string(),
            name,
            is_dir: false,
            is_symlink: false,
            is_non_utf8: false,
            has_bidi: false,
            size: 1024,
            ext: "JPG".to_string(),
            tags: FileTags::default(),
        });
    }
    let mut existing_by_dir = HashMap::new();
    existing_by_dir.insert(Vec::new(), existing);
    let snap = ScanSnapshot {
        root_path: tmp.path().to_path_buf(),
        root_display: tmp.path().to_string_lossy().into_owned(),
        entries,
        existing_by_dir,
        hidden_subdir_count: 0,
        skipped_symlinks: 0,
        skipped_errors: 0,
        truncated: false,
        case_sensitive_fs: false,
    };

    let t0 = Instant::now();
    let plan = build_plan(
        &snap,
        &[
            rule(
                "1",
                RuleKind::RegexReplace {
                    pattern: r"^IMG_(\d+)$".into(),
                    replace: "photo_$1".into(),
                    case_sensitive: false,
                    target: RuleTarget::Stem,
                },
            ),
            rule(
                "2",
                RuleKind::Extension {
                    mode: ExtMode::Lower,
                    value: String::new(),
                },
            ),
        ],
    );
    assert!(plan.summary.can_apply);
    assert_eq!(plan.summary.changed_count, 10_000);
    assert!(
        t0.elapsed().as_secs() < 5,
        "10k plan took too long: {:?}",
        t0.elapsed()
    );
}

#[test]
fn test_recursive_folder_and_nested_file_rename_with_undo() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let sub = root.join("olddir");
    std::fs::create_dir(&sub).unwrap();
    std::fs::write(sub.join("oldfile.txt"), b"nested").unwrap();

    let opts = ScanOptions {
        recursive: true,
        include_files: true,
        include_folders: true,
        show_hidden: false,
    };
    let snap = scan_directory_with_fs_mode(root, &opts, cfg!(not(target_os = "windows"))).unwrap();
    let plan = build_plan(
        &snap,
        &[rule(
            "1",
            RuleKind::FindReplace {
                find: "old".into(),
                replace: "new".into(),
                case_sensitive: true,
                target: RuleTarget::Stem,
            },
        )],
    );
    assert!(plan.summary.can_apply);
    assert_eq!(plan.summary.changed_count, 2);

    let ok = execute_plan(&plan).unwrap();
    assert_eq!(
        std::fs::read(root.join("newdir").join("newfile.txt")).unwrap(),
        b"nested"
    );

    // Per-band pre-flight in execute_steps_with_hook must allow undoing folder + nested child!
    execute_undo_tx(&ok.tx, cfg!(not(target_os = "windows"))).unwrap();
    assert_eq!(
        std::fs::read(root.join("olddir").join("oldfile.txt")).unwrap(),
        b"nested"
    );
    assert!(!root.join("newdir").exists());
}

#[test]
fn test_undo_non_clobber_refuses_newly_created_file() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    std::fs::write(root.join("orig.txt"), b"original").unwrap();
    let snap =
        scan_directory_with_fs_mode(root, &default_scan_opts(), cfg!(not(target_os = "windows")))
            .unwrap();
    let plan = build_plan(
        &snap,
        &[rule(
            "1",
            RuleKind::FindReplace {
                find: "orig".into(),
                replace: "moved".into(),
                case_sensitive: true,
                target: RuleTarget::Stem,
            },
        )],
    );
    let ok = execute_plan(&plan).unwrap();
    assert_eq!(std::fs::read(root.join("moved.txt")).unwrap(), b"original");

    // Create a brand new unrelated file at `orig.txt` after the batch!
    std::fs::write(root.join("orig.txt"), b"new-unrelated").unwrap();
    let undo_err = execute_undo_tx(&ok.tx, cfg!(not(target_os = "windows"))).unwrap_err();
    assert!(undo_err.rollback_errors.is_empty());
    // Neither file may be clobbered or lost in staging!
    assert_eq!(
        std::fs::read(root.join("orig.txt")).unwrap(),
        b"new-unrelated"
    );
    assert_eq!(std::fs::read(root.join("moved.txt")).unwrap(), b"original");
}

#[test]
#[ignore = "Requires running scripts/generate-fixtures.ps1 to populate fixtures/generated/"]
fn test_generated_fixtures_media_tags_parse() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join("generated");
    assert!(
        root.is_dir(),
        "Missing fixtures/generated/; run scripts/generate-fixtures.ps1 first"
    );

    // 1. 01-photos-exif: 8 JPEGs with valid EXIF date/camera/lens/iso
    let photos_dir = root.join("01-photos-exif");
    let mut photo_count = 0usize;
    for entry in std::fs::read_dir(&photos_dir).unwrap() {
        let path = entry.unwrap().path();
        if !path.is_file() {
            continue;
        }
        photo_count += 1;
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
        let mut tags = FileTags::default();
        read_media_tags(&path, ext, true, false, &mut tags);
        for key in ["date", "camera", "lens", "iso"] {
            assert!(
                tags.exif.get(key).is_some_and(|v| !v.trim().is_empty()),
                "Photo {} missing EXIF key '{key}': {:?}",
                path.display(),
                tags.exif
            );
        }
    }
    assert_eq!(photo_count, 8);

    // 2. 02-music-audio: 4 MP3 + 2 FLAC with valid audio tags
    let music_dir = root.join("02-music-audio");
    let mut mp3_count = 0usize;
    let mut flac_count = 0usize;
    for entry in std::fs::read_dir(&music_dir).unwrap() {
        let path = entry.unwrap().path();
        if !path.is_file() {
            continue;
        }
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
        match ext.to_ascii_lowercase().as_str() {
            "mp3" => mp3_count += 1,
            "flac" => flac_count += 1,
            other => panic!("Unexpected audio extension '{other}' in {}", path.display()),
        }
        let mut tags = FileTags::default();
        read_media_tags(&path, ext, false, true, &mut tags);
        for key in ["artist", "album", "title", "track", "year", "genre"] {
            assert!(
                tags.audio.get(key).is_some_and(|v| !v.trim().is_empty()),
                "Audio {} missing tag key '{key}': {:?}",
                path.display(),
                tags.audio
            );
        }
    }
    assert_eq!(mp3_count, 4);
    assert_eq!(flac_count, 2);

    // 3. 03-web-messy-names: 14 files
    let messy_count = std::fs::read_dir(root.join("03-web-messy-names"))
        .unwrap()
        .filter(|e| e.as_ref().is_ok_and(|x| x.path().is_file()))
        .count();
    assert_eq!(messy_count, 14);

    // 4. 04-cycles-and-collisions: 13 files including .hidden-notes.txt
    let edge_dir = root.join("04-cycles-and-collisions");
    let edge_count = std::fs::read_dir(&edge_dir)
        .unwrap()
        .filter(|e| e.as_ref().is_ok_and(|x| x.path().is_file()))
        .count();
    assert_eq!(edge_count, 13);
    assert!(edge_dir.join(".hidden-notes.txt").is_file());

    // 5. 05-nested-folders: nested dirs & 6 files
    let nested_dir = root.join("05-nested-folders");
    let mut nested_files = 0usize;
    let mut nested_dirs = 0usize;
    let mut stack = vec![nested_dir];
    while let Some(cur) = stack.pop() {
        for entry in std::fs::read_dir(&cur).unwrap() {
            let p = entry.unwrap().path();
            if p.is_dir() {
                nested_dirs += 1;
                stack.push(p);
            } else if p.is_file() {
                nested_files += 1;
            }
        }
    }
    assert_eq!(nested_files, 6);
    assert_eq!(nested_dirs, 5);

    // 6. 06-large-batch-2500: 2,500 files
    let large_count = std::fs::read_dir(root.join("06-large-batch-2500"))
        .unwrap()
        .filter(|e| e.as_ref().is_ok_and(|x| x.path().is_file()))
        .count();
    assert_eq!(large_count, 2500);
}

#[test]
fn test_column_layout_config_sanitization_and_clamping() {
    use cael_shell::config_store::ClampableConfig;
    use caelrename::config::AppConfig;
    use std::collections::BTreeMap;

    let default_cfg = AppConfig::default();
    assert_eq!(
        default_cfg.column_order,
        vec!["state", "before", "after", "notes"]
    );
    assert!(default_cfg.column_widths.is_empty());

    let mut cfg = AppConfig {
        column_order: vec![
            "after".to_string(),
            "evil".to_string(),
            "after".to_string(),
            "notes".to_string(),
            "../etc".to_string(),
        ],
        column_widths: BTreeMap::from([
            ("state".to_string(), 5),
            ("before".to_string(), 99_999),
            ("after".to_string(), 0),
            ("notes".to_string(), 420),
            ("evil_col".to_string(), 200),
        ]),
        ..AppConfig::default()
    };
    cfg.clamp();

    assert_eq!(cfg.column_order, vec!["after", "notes", "state", "before"]);
    assert_eq!(
        cfg.column_widths,
        BTreeMap::from([
            ("state".to_string(), 76),
            ("before".to_string(), 900),
            ("after".to_string(), 120),
            ("notes".to_string(), 420),
        ])
    );
}

#[test]
fn test_accent_prefs_clamping_and_html_override_injection_guard() {
    use cael_shell::config_store::ClampableConfig;
    use caelrename::config::AppConfig;
    use caelrename::html::build_index_html;

    let mut cfg: AppConfig = serde_json::from_str("{}").expect("deserialize empty config");
    assert_eq!(cfg.accent_light, "default");
    assert_eq!(cfg.accent_dark, "default");

    cfg.accent_light = "Emerald".to_string();
    cfg.accent_dark = "#ABC".to_string();
    cfg.clamp();
    assert_eq!(cfg.accent_light, "emerald");
    assert_eq!(cfg.accent_dark, "#aabbcc");

    cfg.accent_light = "#1CC68C".to_string();
    cfg.accent_dark = "violet".to_string();
    cfg.clamp();
    assert_eq!(cfg.accent_light, "#1cc68c");
    assert_eq!(cfg.accent_dark, "violet");

    cfg.accent_light = "#ff0000; background:url(x)".to_string();
    cfg.accent_dark = "</style><script>alert(1)</script>".to_string();
    cfg.clamp();
    assert_eq!(cfg.accent_light, "default");
    assert_eq!(cfg.accent_dark, "default");

    let (localizer, i18n_payload) = caelrename::i18n::load_runtime_i18n("en-US");
    let empty_user_fonts = cael_core::fonts::UserFontsPayload::default();

    let default_html = build_index_html(
        &AppConfig::default(),
        false,
        None,
        &[],
        &[],
        &[],
        &localizer,
        i18n_payload.clone(),
        &empty_user_fonts,
    );
    assert!(!default_html.contains("/* accent overrides */"));

    let custom_cfg = AppConfig {
        accent_light: "emerald".to_string(),
        accent_dark: "#f5b83d".to_string(),
        ..Default::default()
    };
    let custom_html = build_index_html(
        &custom_cfg,
        true,
        None,
        &[],
        &[],
        &[],
        &localizer,
        i18n_payload.clone(),
        &empty_user_fonts,
    );
    let override_pos = custom_html
        .find("/* accent overrides */")
        .expect("accent override marker");
    assert!(custom_html.contains("--accent: #0d7a52;"));
    assert!(custom_html.contains("--accent-fg: #ffffff;"));
    assert!(custom_html.contains("--bg-active: rgba(13, 122, 82, 0.14);"));
    assert!(custom_html.contains("--accent: #f5b83d;"));
    assert!(custom_html.contains("--accent-fg: #000000;"));
    assert!(custom_html.contains("--bg-active: rgba(245, 184, 61, 0.24);"));
    if let Some(custom_css_pos) = custom_html.find("/* custom.css */") {
        assert!(
            override_pos < custom_css_pos,
            "accent overrides must precede custom.css"
        );
    }

    let hostile_cfg = AppConfig {
        accent_light: "</style><script>alert(1)</script>".to_string(),
        accent_dark: "#ff0000; background:url(x)".to_string(),
        ..Default::default()
    };
    let hostile_html = build_index_html(
        &hostile_cfg,
        false,
        None,
        &[],
        &[],
        &[],
        &localizer,
        i18n_payload,
        &empty_user_fonts,
    );
    assert!(!hostile_html.contains("/* accent overrides */"));
    let style_start = hostile_html
        .find("<style id=\"cael-theme-style\">")
        .expect("theme style start");
    let style_rest = &hostile_html[style_start..];
    let style_end = style_rest.find("</style>").expect("theme style end");
    let style_block = &style_rest[..style_end];
    assert!(!style_block.contains("background:url(x)"));
    assert!(!style_block.contains("alert(1)"));
}

#[test]
fn test_hidden_subdir_count_and_empty_hints() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    std::fs::create_dir(root.join("alpha")).unwrap();
    std::fs::create_dir(root.join("beta")).unwrap();
    std::fs::write(root.join("alpha").join("nested.txt"), b"hi").unwrap();

    let snap_flat = scan_directory_with_fs_mode(root, &default_scan_opts(), false).unwrap();
    assert!(snap_flat.entries.is_empty());
    assert_eq!(snap_flat.hidden_subdir_count, 2);

    let snap_rec = scan_directory_with_fs_mode(
        root,
        &ScanOptions {
            recursive: true,
            include_files: true,
            include_folders: false,
            show_hidden: false,
        },
        false,
    )
    .unwrap();
    assert_eq!(snap_rec.entries.len(), 1);
    assert_eq!(snap_rec.hidden_subdir_count, 0);

    let snap_dirs = scan_directory_with_fs_mode(
        root,
        &ScanOptions {
            recursive: false,
            include_files: true,
            include_folders: true,
            show_hidden: false,
        },
        false,
    )
    .unwrap();
    assert_eq!(snap_dirs.entries.len(), 2);
    assert_eq!(snap_dirs.hidden_subdir_count, 0);
}

#[test]
fn test_all_66_builtin_locales_decompress_and_no_duplicate_deltas() {
    use caelrename::i18n::BUILTIN_APP_LOCALES;
    use std::collections::HashMap;

    assert_eq!(
        BUILTIN_APP_LOCALES.len(),
        66,
        "expected 66 built-in CaelRename locales (59 base + 7 sparse deltas)"
    );

    let mut catalogs: HashMap<&str, serde_json::Value> = HashMap::new();
    for entry in BUILTIN_APP_LOCALES {
        let raw = cael_core::i18n::decompress_catalog_gzip(entry.gzip_json, 512 * 1024)
            .unwrap_or_else(|e| panic!("decompress {}: {e}", entry.code));
        let val: serde_json::Value =
            serde_json::from_slice(&raw).unwrap_or_else(|e| panic!("parse {}: {e}", entry.code));
        assert!(
            val.get("strings").and_then(|v| v.as_object()).is_some(),
            "{}: missing strings object",
            entry.code
        );
        catalogs.insert(entry.code, val);
    }

    // Verify sparse regional deltas never duplicate their direct fallback parent's value.
    for entry in BUILTIN_APP_LOCALES {
        if !matches!(
            entry.code,
            "en-GB" | "en-CA" | "en-AU" | "es-419" | "fr-CA" | "de-CH" | "pt-PT"
        ) {
            continue;
        }
        let fb = entry.fallback.expect("delta must have fallback");
        let child_strings = catalogs[entry.code]["strings"].as_object().unwrap();
        let parent_strings = catalogs[fb]["strings"].as_object().unwrap();
        for (k, v) in child_strings {
            if let Some(pv) = parent_strings.get(k) {
                assert_ne!(
                    v, pv,
                    "delta {} duplicates key '{k}' from parent {fb}",
                    entry.code
                );
            }
        }
    }
}

#[test]
fn test_tampered_journal_rel_dir_escape_rejected() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let journal_path = root.join("undo-journal.jsonl");

    let escape_tx = JournalTx {
        tx_id: "tx-escape".to_string(),
        timestamp_epoch: 1,
        root_path: RawPath::from_path(root),
        display_root: root.to_string_lossy().into_owned(),
        item_count: 1,
        steps: vec![JournalStep {
            rel_dir: RawRelDir {
                parts: vec![RawOsString::from_utf8("..")],
            },
            old_name: RawOsString::from_utf8("a.txt"),
            new_name: RawOsString::from_utf8("b.txt"),
            is_dir: false,
        }],
    };
    let illegal_tx = JournalTx {
        tx_id: "tx-illegal".to_string(),
        timestamp_epoch: 2,
        root_path: RawPath::from_path(root),
        display_root: root.to_string_lossy().into_owned(),
        item_count: 1,
        steps: vec![JournalStep {
            rel_dir: RawRelDir::default(),
            old_name: RawOsString::from_utf8("a.txt"),
            new_name: RawOsString::from_utf8("bad*name.txt"),
            is_dir: false,
        }],
    };
    let valid_tx = JournalTx {
        tx_id: "tx-valid".to_string(),
        timestamp_epoch: 3,
        root_path: RawPath::from_path(root),
        display_root: format!("{}\u{202E}evil", root.to_string_lossy()),
        item_count: 1,
        steps: vec![JournalStep {
            rel_dir: RawRelDir::default(),
            old_name: RawOsString::from_utf8("a.txt"),
            new_name: RawOsString::from_utf8("b.txt"),
            is_dir: false,
        }],
    };

    let content = [escape_tx, illegal_tx, valid_tx]
        .iter()
        .map(|t| serde_json::to_string(t).unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    std::fs::write(&journal_path, content).unwrap();

    let loaded = UndoJournal::load(&journal_path, Some(root), 50);
    assert_eq!(loaded.entries.len(), 1);
    assert_eq!(loaded.entries[0].tx_id, "tx-valid");
    assert!(!loaded.entries[0].display_root.contains('\u{202E}'));

    let err = execute_steps_with_hook(
        root,
        &[ExecStep {
            rel_dir: RawRelDir {
                parts: vec![RawOsString::from_utf8("..")],
            },
            old_name: RawOsString::from_utf8("a.txt"),
            new_name: RawOsString::from_utf8("b.txt"),
            is_dir: false,
            via_staging: false,
        }],
        false,
        rename_no_clobber,
    )
    .unwrap_err();
    assert_eq!(err.failed_step, 0);
    assert!(err.message.contains("unsafe"));
}

#[test]
fn test_exif_then_audio_lazy_tag_loading_independence() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    std::fs::write(root.join("photo.jpg"), b"not-a-real-jpeg").unwrap();
    std::fs::write(root.join("song.mp3"), b"not-a-real-mp3").unwrap();

    let mut snap = scan_directory_with_fs_mode(root, &default_scan_opts(), false).unwrap();
    assert_eq!(snap.entries.len(), 2);
    assert!(snap
        .entries
        .iter()
        .all(|e| !e.tags.exif_loaded && !e.tags.audio_loaded));

    ensure_media_tags_loaded(&mut snap, true, false);
    assert!(snap
        .entries
        .iter()
        .all(|e| e.tags.exif_loaded && !e.tags.audio_loaded));

    ensure_media_tags_loaded(&mut snap, false, true);
    assert!(snap
        .entries
        .iter()
        .all(|e| e.tags.exif_loaded && e.tags.audio_loaded));
}

#[test]
fn test_planner_o_n_chain_and_collision_moving_source_pruning() {
    // Part A: Errored target-collision item must NOT mask ExistingCollision.
    let mut existing = HashSet::new();
    let make_entry = |id: u32, name: &str| ScannedEntry {
        id,
        rel_dir: RawRelDir::default(),
        name: RawOsString::from_utf8(name),
        display_name: name.to_string(),
        is_dir: false,
        is_symlink: false,
        is_non_utf8: false,
        has_bidi: false,
        size: 1,
        ext: "txt".to_string(),
        tags: FileTags::default(),
    };
    let entries_a = vec![
        make_entry(1, "a.txt"),
        make_entry(2, "b.txt"),
        make_entry(3, "c.txt"),
    ];
    for e in &entries_a {
        existing.insert(e.name.collision_key(true));
    }
    let mut existing_by_dir = HashMap::new();
    existing_by_dir.insert(Vec::new(), existing);
    let snap_a = ScanSnapshot {
        root_path: std::path::PathBuf::from("/virtual"),
        root_display: "/virtual".to_string(),
        entries: entries_a,
        existing_by_dir,
        hidden_subdir_count: 0,
        skipped_symlinks: 0,
        skipped_errors: 0,
        truncated: false,
        case_sensitive_fs: true,
    };
    let plan_a = build_plan(
        &snap_a,
        &[
            rule(
                "r1",
                RuleKind::RegexReplace {
                    pattern: "^[ab]$".into(),
                    replace: "target".into(),
                    case_sensitive: true,
                    target: RuleTarget::Stem,
                },
            ),
            rule(
                "r2",
                RuleKind::FindReplace {
                    find: "c".into(),
                    replace: "a".into(),
                    case_sensitive: true,
                    target: RuleTarget::Stem,
                },
            ),
        ],
    );
    assert!(!plan_a.summary.can_apply);
    let item_c = plan_a
        .items
        .iter()
        .find(|i| i.old_name.as_utf8() == Some("c.txt"))
        .unwrap();
    assert_eq!(item_c.status, RowStatus::Error);
    assert!(item_c
        .issues
        .iter()
        .any(|iss| iss.code == IssueCode::ExistingCollision));

    // Part B: 2,500-node chain (0000 -> 0001 -> ... -> 2500) + 3-node cycle runs cleanly in O(N).
    let mut entries_b = Vec::with_capacity(2503);
    let mut existing_b = HashSet::new();
    for i in 0..2500u32 {
        let name = format!("{i:04}.txt");
        let e = make_entry(i + 1, &name);
        existing_b.insert(e.name.collision_key(true));
        entries_b.push(e);
    }
    for (i, name) in ["c0.txt", "c1.txt", "c2.txt"].iter().enumerate() {
        let e = make_entry(3000 + i as u32, name);
        existing_b.insert(e.name.collision_key(true));
        entries_b.push(e);
    }
    let mut map_b = HashMap::new();
    map_b.insert(Vec::new(), existing_b);
    let snap_b = ScanSnapshot {
        root_path: std::path::PathBuf::from("/virtual"),
        root_display: "/virtual".to_string(),
        entries: entries_b,
        existing_by_dir: map_b,
        hidden_subdir_count: 0,
        skipped_symlinks: 0,
        skipped_errors: 0,
        truncated: false,
        case_sensitive_fs: true,
    };
    let start = Instant::now();
    let plan_b = build_plan(
        &snap_b,
        &[
            rule(
                "chain_shift",
                RuleKind::Counter {
                    start: 1,
                    step: 1,
                    pad_width: 4,
                    position: Position::Replace,
                    separator: String::new(),
                },
            ),
            // Restore c0/c1/c2 into a 3-cycle by renaming stems via regex.
            rule(
                "c_map_0",
                RuleKind::FindReplace {
                    find: "2501".into(),
                    replace: "c1".into(),
                    case_sensitive: true,
                    target: RuleTarget::Stem,
                },
            ),
            rule(
                "c_map_1",
                RuleKind::FindReplace {
                    find: "2502".into(),
                    replace: "c2".into(),
                    case_sensitive: true,
                    target: RuleTarget::Stem,
                },
            ),
            rule(
                "c_map_2",
                RuleKind::FindReplace {
                    find: "2503".into(),
                    replace: "c0".into(),
                    case_sensitive: true,
                    target: RuleTarget::Stem,
                },
            ),
        ],
    );
    assert!(start.elapsed().as_secs() < 5);
    assert_eq!(plan_b.summary.cycle_count, 3);
    assert!(plan_b
        .items
        .iter()
        .filter(|i| i.old_name.as_utf8().is_some_and(|s| s.starts_with('c')))
        .all(|i| i.status == RowStatus::Cycle && i.via_staging));
}

#[test]
fn test_case_insensitive_find_replace_and_field_length_cap() {
    let pipe = CompiledPipeline::compile(&[rule(
        "ci",
        RuleKind::FindReplace {
            find: "foo".into(),
            replace: "bar_$1".into(),
            case_sensitive: false,
            target: RuleTarget::Stem,
        },
    )]);
    assert!(pipe.errors.is_empty());
    let tags = FileTags::default();
    let ctx = RuleContext {
        index: 0,
        parent_name: "",
        tags: &tags,
    };
    for input in ["FOO_1.txt", "Foo_2.txt", "foo_3.txt"] {
        let (out, truncated) = pipe.apply(input, false, &ctx);
        assert!(!truncated);
        assert!(out.starts_with("bar_$1_"), "unexpected output: {out}");
    }

    let oversized = "x".repeat(MAX_RULE_FIELD_CHARS + 1);
    let err_pipe = CompiledPipeline::compile(&[
        rule(
            "fr",
            RuleKind::FindReplace {
                find: oversized.clone(),
                replace: "ok".into(),
                case_sensitive: false,
                target: RuleTarget::Stem,
            },
        ),
        rule(
            "rx",
            RuleKind::RegexReplace {
                pattern: "a".into(),
                replace: oversized.clone(),
                case_sensitive: true,
                target: RuleTarget::Stem,
            },
        ),
        rule(
            "ct",
            RuleKind::Counter {
                start: 1,
                step: 1,
                pad_width: 3,
                position: Position::Prefix,
                separator: oversized.clone(),
            },
        ),
        rule(
            "tp",
            RuleKind::TrimPadSlice {
                trim_whitespace: false,
                trim_chars: oversized.clone(),
                slice_start: None,
                slice_end: None,
                pad_side: PadSide::Left,
                pad_len: 0,
                pad_char: String::new(),
                target: RuleTarget::Stem,
            },
        ),
        rule(
            "ex",
            RuleKind::Extension {
                mode: ExtMode::Replace,
                value: oversized.clone(),
            },
        ),
        rule(
            "it",
            RuleKind::InsertTemplate {
                template: oversized.clone(),
                position: Position::Prefix,
                separator: String::new(),
            },
        ),
        rule(
            "rc",
            RuleKind::RemoveChars {
                chars: oversized,
                collapse_spaces: false,
                target: RuleTarget::Stem,
            },
        ),
    ]);
    assert_eq!(err_pipe.errors.len(), 7);
}
