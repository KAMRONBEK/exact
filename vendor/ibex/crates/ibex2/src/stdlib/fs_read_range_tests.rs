//! Path-matrix tests for `FsOp::ReadRange` (Exact patch 63, expo/exact#3640).
use super::*;
use crate::stdlib::app_fs::AppDirectories;
use std::os::unix::fs::symlink;
use std::sync::Arc;

fn scratch(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "ibex-read-range-{label}-{}",
        super::super::crypto::random_uuid().unwrap()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn parse_read_range_validates_bounds_and_rejects_malformed_inputs() {
    let ok = parse_read_range(b"0 10").unwrap();
    assert_eq!(
        ok,
        ReadRangeSpec {
            position: 0,
            length: 10,
            expect: None,
        }
    );
    let with_expect = parse_read_range(b"9007199254740991 0 1700000000000 42").unwrap();
    assert_eq!(
        with_expect,
        ReadRangeSpec {
            position: MAX_READ_POSITION,
            length: 0,
            expect: Some((1_700_000_000_000, 42)),
        }
    );
    let neg_mtime = parse_read_range(b"0 1 -1 42").unwrap();
    assert_eq!(
        neg_mtime,
        ReadRangeSpec {
            position: 0,
            length: 1,
            expect: Some((-1, 42)),
        }
    );
    assert_eq!(
        parse_read_range(format!("0 {READ_BYTES}").as_bytes())
            .unwrap()
            .length,
        READ_BYTES
    );

    // Length past cap returns RESULT_LIMIT upfront.
    let over = parse_read_range(format!("0 {}", READ_BYTES + 1).as_bytes()).unwrap_err();
    assert_eq!(over.kind(), std::io::ErrorKind::Other);
    assert_eq!(over.to_string(), RESULT_LIMIT);

    // Custom ResultLimits tighten the cap for ReadRange too.
    with_result_limits(ResultLimits { bytes: 25 }, || {
        // (25 - 13) / 4 * 3 = 9
        assert_eq!(parse_read_range(b"0 9").unwrap().length, 9);
        assert_eq!(
            parse_read_range(b"0 10").unwrap_err().to_string(),
            RESULT_LIMIT
        );
        Ok(())
    })
    .unwrap();

    // Malformed strings and unsafe integers return InvalidInput.
    for bad in [
        &b""[..],
        b"0",
        b"0 ",
        b" 0 1",
        b"0 1 ",
        b"+0 1",
        b"-1 1",
        b"0 -1",
        b"1.5 1",
        b"0 1.5",
        b"9007199254740992 1",
        b"0 9007199254740992",
        b"0 1 100",
        b"0 1 100 200 300",
        b"0 1 -0 200",
        b"0 1 - 200",
        b"0 1 -9007199254740992 200",
        b"0 1 9007199254740992 200",
        b"0 1 100 -1",
        b"0 1 100 9007199254740992",
        &[0xff, b' ', b'1'],
    ] {
        let err = parse_read_range(bad).unwrap_err();
        assert_eq!(
            err.kind(),
            std::io::ErrorKind::InvalidInput,
            "expected InvalidInput for {bad:?}, got {err:?}"
        );
    }
}

#[test]
fn read_range_covers_app_paths_bounds_eisdir_fifo_symlinks_and_expect() {
    let root = scratch("app");
    let (data, cache, tmp) = (root.join("data"), root.join("cache"), root.join("tmp"));
    std::fs::create_dir_all(data.join("sub")).unwrap();
    std::fs::create_dir_all(&cache).unwrap();
    std::fs::create_dir_all(&tmp).unwrap();

    // 16 MiB file past READ_BYTES (12,582,900).
    let total = 16usize << 20;
    let contents: Vec<u8> = (0..total)
        .map(|i| (i.wrapping_mul(13) % 251) as u8)
        .collect();
    let big = data.join("big.bin");
    std::fs::write(&big, &contents).unwrap();
    std::fs::write(cache.join("secret.bin"), b"secret").unwrap();
    symlink(cache.join("secret.bin"), data.join("link")).unwrap();

    let fifo = data.join("pipe");
    let c_fifo = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(c_fifo.as_ptr(), 0o600) }, 0);

    let dirs = AppDirectories::new(&data, &cache, &tmp).unwrap();
    let grants = GrantSet::parse("fs.read app:/data").unwrap();

    // Middle chunk, tail across EOF, exact EOF, MAX_SAFE_INTEGER, length == 0.
    assert_eq!(
        run_with_limits(
            &grants,
            Some(&dirs),
            None,
            ResultLimits::default(),
            FsOp::ReadRange,
            "app:/data/big.bin",
            None,
            Some(b"131072 70000"),
        )
        .unwrap(),
        FsResult::Bytes(contents[131_072..131_072 + 70_000].to_vec())
    );
    assert_eq!(
        run_with_limits(
            &grants,
            Some(&dirs),
            None,
            ResultLimits::default(),
            FsOp::ReadRange,
            "app:/data/big.bin",
            None,
            Some(format!("{READ_BYTES} {READ_BYTES}").as_bytes()),
        )
        .unwrap(),
        FsResult::Bytes(contents[READ_BYTES..].to_vec())
    );
    assert_eq!(
        run_with_limits(
            &grants,
            Some(&dirs),
            None,
            ResultLimits::default(),
            FsOp::ReadRange,
            "app:/data/big.bin",
            None,
            Some(format!("{MAX_READ_POSITION} 64").as_bytes()),
        )
        .unwrap(),
        FsResult::Bytes(Vec::new())
    );
    assert_eq!(
        run_with_limits(
            &grants,
            Some(&dirs),
            None,
            ResultLimits::default(),
            FsOp::ReadRange,
            "app:/data/big.bin",
            None,
            Some(b"0 0"),
        )
        .unwrap(),
        FsResult::Bytes(Vec::new())
    );

    // Over-cap refused upfront (even on missing file, after grant admission).
    let over = run_with_limits(
        &grants,
        Some(&dirs),
        None,
        ResultLimits::default(),
        FsOp::ReadRange,
        "app:/data/does-not-exist",
        None,
        Some(format!("0 {}", READ_BYTES + 1).as_bytes()),
    )
    .unwrap_err();
    assert!(over.to_string().contains(RESULT_LIMIT), "{over}");

    // Grant denied BEFORE open or cap check.
    assert!(matches!(
        run_with_limits(
            &grants,
            Some(&dirs),
            None,
            ResultLimits::default(),
            FsOp::ReadRange,
            "app:/cache/secret.bin",
            None,
            Some(format!("0 {}", READ_BYTES + 1).as_bytes()),
        ),
        Err(HostError::Denied {
            capability: "fs.read"
        })
    ));

    // EISDIR parity on directories, including length == 0.
    for dir_path in ["app:/data", "app:/data/sub"] {
        let err = run_with_limits(
            &grants,
            Some(&dirs),
            None,
            ResultLimits::default(),
            FsOp::ReadRange,
            dir_path,
            None,
            Some(b"0 0"),
        )
        .unwrap_err()
        .to_string();
        assert!(
            err.contains("(os error 21)") || err.contains("Is a directory"),
            "{dir_path}: {err}"
        );
    }

    // Symlink, FIFO (non-blocking), traversal, and .exact-staging are refused even for length == 0.
    for bad_path in [
        "app:/data/link",
        "app:/data/pipe",
        "app:/data/../cache/secret.bin",
        "app:/data/.exact-staging/x",
    ] {
        assert!(
            run_with_limits(
                &grants,
                Some(&dirs),
                None,
                ResultLimits::default(),
                FsOp::ReadRange,
                bad_path,
                None,
                Some(b"0 0"),
            )
            .is_err(),
            "{bad_path}"
        );
    }

    // Matching expect succeeds; mismatched expect returns FILE_CHANGED (even for length == 0).
    let FsResult::Stat(stat) = run_with_limits(
        &grants,
        Some(&dirs),
        None,
        ResultLimits::default(),
        FsOp::Stat,
        "app:/data/big.bin",
        None,
        None,
    )
    .unwrap() else {
        panic!("expected stat");
    };
    let good_expect = format!("0 4 {} {}", stat.modified_ms, stat.size);
    assert_eq!(
        run_with_limits(
            &grants,
            Some(&dirs),
            None,
            ResultLimits::default(),
            FsOp::ReadRange,
            "app:/data/big.bin",
            None,
            Some(good_expect.as_bytes()),
        )
        .unwrap(),
        FsResult::Bytes(contents[..4].to_vec())
    );
    let stale = format!("0 0 {} {}", stat.modified_ms, stat.size + 1);
    let err = run_with_limits(
        &grants,
        Some(&dirs),
        None,
        ResultLimits::default(),
        FsOp::ReadRange,
        "app:/data/big.bin",
        None,
        Some(stale.as_bytes()),
    )
    .unwrap_err()
    .to_string();
    assert!(err.starts_with("filesystem: ECHANGED: "), "{err}");

    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn read_range_covers_documents_renamed_kept_and_preserves_error_codes() {
    let root = scratch("doc");
    let folder = root.join("folder");
    let outside = root.join("outside-secret");
    std::fs::create_dir_all(folder.join("sub")).unwrap();
    std::fs::write(folder.join("actual.bin"), b"0123456789abcdef").unwrap();
    std::fs::write(folder.join("sub/child.bin"), b"child-bytes").unwrap();
    std::fs::write(&outside, b"secret").unwrap();
    symlink(&outside, folder.join("link")).unwrap();

    let dir_fd = Arc::new(std::fs::File::open(&folder).unwrap());
    let parent_name = root.file_name().unwrap().to_str().unwrap().to_string();
    let provider = {
        let dir_fd = dir_fd.clone();
        move |path: &str, _: DocumentAccess| -> Result<DocumentLease, DocumentError> {
            match path {
                "doc:/1" => DocumentLease::root("chosen.bin".into(), Arc::new(())),
                // Renamed-kept file: guest name is chosen.bin, leaf on disk is actual.bin.
                "doc:/1/chosen.bin" => DocumentLease::selected_file_named(
                    dir_fd.clone(),
                    "actual.bin".into(),
                    "chosen.bin".into(),
                    Arc::new(()),
                ),
                "doc:/2/folder" => {
                    DocumentLease::directory(dir_fd.clone(), String::new(), Arc::new(()))
                }
                p if p.starts_with("doc:/2/folder/") => DocumentLease::directory(
                    dir_fd.clone(),
                    p.strip_prefix("doc:/2/folder/").unwrap().into(),
                    Arc::new(()),
                ),
                _ => Err(DocumentError::new(DocumentErrorKind::NotFound)),
            }
        }
    };
    let grants = GrantSet::parse("fs.read doc:/").unwrap();
    let call = |path: &str, data: &[u8]| {
        run_with_limits(
            &grants,
            None,
            Some(&provider),
            ResultLimits::default(),
            FsOp::ReadRange,
            path,
            None,
            Some(data),
        )
    };

    // Renamed-kept selected file + folder child.
    assert_eq!(
        call("doc:/1/chosen.bin", b"4 6").unwrap(),
        FsResult::Bytes(b"456789".to_vec())
    );
    assert_eq!(
        call("doc:/2/folder/sub/child.bin", b"6 20").unwrap(),
        FsResult::Bytes(b"bytes".to_vec())
    );

    // Expect match succeeds; mismatch returns document ECHANGED without leaking physical path.
    let FsResult::Stat(stat) = run_document(
        &grants,
        Some(&provider),
        FsOp::Stat,
        "doc:/1/chosen.bin",
        None,
    )
    .unwrap() else {
        panic!("expected stat");
    };
    assert_eq!(
        call(
            "doc:/1/chosen.bin",
            format!("0 3 {} {}", stat.modified_ms, stat.size).as_bytes(),
        )
        .unwrap(),
        FsResult::Bytes(b"012".to_vec())
    );
    let changed = call(
        "doc:/1/chosen.bin",
        format!("0 0 {} {}", stat.modified_ms, stat.size + 1).as_bytes(),
    )
    .unwrap_err()
    .to_string();
    assert_eq!(changed, "document ECHANGED: doc:/1/chosen.bin");
    assert!(!changed.contains(&parent_name));

    // Invalid range args map to EINVAL, never EIO, and never leak physical paths.
    let invalid = call("doc:/1/chosen.bin", b"not-a-range")
        .unwrap_err()
        .to_string();
    assert_eq!(invalid, "document EINVAL: doc:/1/chosen.bin");

    // Over-cap returns RESULT_LIMIT upfront, even before document lookup.
    for path in ["doc:/1/chosen.bin", "doc:/999/gone"] {
        let over = call(path, format!("0 {}", READ_BYTES + 1).as_bytes())
            .unwrap_err()
            .to_string();
        assert_eq!(over, RESULT_LIMIT, "{path}");
    }

    // Root -> EACCES; folder -> EISDIR; symlink -> no path leak; forgotten -> ENOENT.
    assert_eq!(
        call("doc:/1", b"0 4").unwrap_err().to_string(),
        "document EACCES: doc:/1"
    );
    assert_eq!(
        call("doc:/2/folder/sub", b"0 0").unwrap_err().to_string(),
        "document EISDIR: doc:/2/folder/sub"
    );
    let link_err = call("doc:/2/folder/link", b"0 4").unwrap_err().to_string();
    assert!(!link_err.contains(&parent_name) && !link_err.contains("outside-secret"));
    assert_eq!(
        call("doc:/999/gone", b"0 4").unwrap_err().to_string(),
        "document ENOENT: doc:/999/gone"
    );

    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn read_range_works_on_unix_native_paths_and_refuses_known_folders() {
    let root = scratch("native");
    let file = root.join("sample.bin");
    std::fs::write(&file, b"abcdefghij").unwrap();
    let grants = GrantSet::parse(&format!(
        "fs.read \"{}\"\nfs.write pictures:/",
        root.display()
    ))
    .unwrap();
    assert_eq!(
        run_with_limits(
            &grants,
            None,
            None,
            ResultLimits::default(),
            FsOp::ReadRange,
            file.to_str().unwrap(),
            None,
            Some(b"2 4"),
        )
        .unwrap(),
        FsResult::Bytes(b"cdef".to_vec())
    );
    // Well-known folders stay create-only.
    let err = run_with_limits(
        &grants,
        None,
        None,
        ResultLimits::default(),
        FsOp::ReadRange,
        "pictures:/shot.png",
        None,
        Some(b"0 4"),
    )
    .unwrap_err()
    .to_string();
    assert!(
        err.contains("well-known folders") || err.contains("NotSupportedError"),
        "{err}"
    );
    // Over-cap on a granted native path with a missing directory fails upfront before lookup.
    let missing_dir = root.join("missing-dir");
    let missing_grants =
        GrantSet::parse(&format!("fs.read \"{}\"", missing_dir.display())).unwrap();
    let over_missing = run_with_limits(
        &missing_grants,
        None,
        None,
        ResultLimits::default(),
        FsOp::ReadRange,
        missing_dir.join("file.bin").to_str().unwrap(),
        None,
        Some(format!("0 {}", READ_BYTES + 1).as_bytes()),
    )
    .unwrap_err()
    .to_string();
    assert!(over_missing.contains(RESULT_LIMIT), "{over_missing}");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn signed_modified_ms_conversions_match_across_pre_epoch_and_sub_millisecond_times() {
    use std::time::{Duration, UNIX_EPOCH};
    let cases: &[(i64, i64, i64, Option<std::time::SystemTime>)] = &[
        (
            -1,
            999_000_000,
            -1,
            UNIX_EPOCH.checked_sub(Duration::new(0, 1_000_000)),
        ),
        (
            -1,
            999_500_000,
            -1,
            UNIX_EPOCH.checked_sub(Duration::new(0, 500_000)),
        ),
        (
            -1,
            998_500_000,
            -2,
            UNIX_EPOCH.checked_sub(Duration::new(0, 1_500_000)),
        ),
        (-1, 0, -1000, UNIX_EPOCH.checked_sub(Duration::new(1, 0))),
        (
            -2,
            999_999_999,
            -1001,
            UNIX_EPOCH.checked_sub(Duration::new(1, 1)),
        ),
        (0, 0, 0, Some(UNIX_EPOCH)),
        (
            0,
            1_500_000,
            1,
            UNIX_EPOCH.checked_add(Duration::new(0, 1_500_000)),
        ),
        (
            1,
            2_000_000,
            1002,
            UNIX_EPOCH.checked_add(Duration::new(1, 2_000_000)),
        ),
    ];
    for &(secs, nsecs, expected, sys) in cases {
        assert_eq!(
            modified_ms_from_unix(secs, nsecs),
            expected,
            "{secs}s {nsecs}ns"
        );
        if let Some(time) = sys {
            assert_eq!(modified_ms_from_time(time), expected, "{secs}s {nsecs}ns");
        }
    }
}

#[test]
fn pre_epoch_file_stat_and_expect_round_trip_and_detect_mtime_changes() {
    use std::ffi::CString;
    let set_mtime = |path: &Path, secs: libc::time_t, nsecs: libc::c_long| {
        let c = CString::new(path.to_str().unwrap()).unwrap();
        let times = [
            libc::timespec {
                tv_sec: secs,
                tv_nsec: nsecs,
            },
            libc::timespec {
                tv_sec: secs,
                tv_nsec: nsecs,
            },
        ];
        // SAFETY: `c` is a NUL-terminated path and `times` is a valid 2-element array.
        let rc = unsafe { libc::utimensat(libc::AT_FDCWD, c.as_ptr(), times.as_ptr(), 0) };
        assert_eq!(
            rc,
            0,
            "utimensat failed: {}",
            std::io::Error::last_os_error()
        );
    };

    let root = scratch("pre-epoch");
    let (data, cache, tmp) = (root.join("data"), root.join("cache"), root.join("tmp"));
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(&cache).unwrap();
    std::fs::create_dir_all(&tmp).unwrap();
    let dirs = AppDirectories::new(&data, &cache, &tmp).unwrap();
    let file = data.join("old.bin");
    std::fs::write(&file, b"ABCD").unwrap();
    // 1 ms before Unix epoch (-1 ms), then 0.5 ms before Unix epoch (also floors to -1 ms).
    for nsecs in [999_000_000, 999_500_000] {
        set_mtime(&file, -1, nsecs);
        let grants = GrantSet::parse("fs.read app:/data\nfs.read doc:/1").unwrap();
        let FsResult::Stat(app_stat) = run_with_limits(
            &grants,
            Some(&dirs),
            None,
            ResultLimits::default(),
            FsOp::Stat,
            "app:/data/old.bin",
            None,
            None,
        )
        .unwrap() else {
            panic!("expected stat");
        };
        assert_eq!(app_stat.modified_ms, -1);
        assert_eq!(
            run_with_limits(
                &grants,
                Some(&dirs),
                None,
                ResultLimits::default(),
                FsOp::ReadRange,
                "app:/data/old.bin",
                None,
                Some(b"0 4 -1 4"),
            )
            .unwrap(),
            FsResult::Bytes(b"ABCD".to_vec())
        );

        let parent = Arc::new(std::fs::File::open(root.join("data")).unwrap());
        let provider = move |_: &str, _: DocumentAccess| {
            DocumentLease::selected_file(parent.clone(), "old.bin".into(), Arc::new(()))
        };
        let FsResult::Stat(doc_stat) =
            run_document(&grants, Some(&provider), FsOp::Stat, "doc:/1/old.bin", None).unwrap()
        else {
            panic!("expected doc stat");
        };
        assert_eq!(doc_stat.modified_ms, -1);
        assert_eq!(
            run_with_limits(
                &grants,
                None,
                Some(&provider),
                ResultLimits::default(),
                FsOp::ReadRange,
                "doc:/1/old.bin",
                None,
                Some(b"1 2 -1 4"),
            )
            .unwrap(),
            FsResult::Bytes(b"BC".to_vec())
        );

        // Moving the same-size file to another pre-epoch timestamp (-2 ms) must reject stale -1.
        set_mtime(&file, -1, 998_000_000);
        let err = run_with_limits(
            &grants,
            Some(&dirs),
            None,
            ResultLimits::default(),
            FsOp::ReadRange,
            "app:/data/old.bin",
            None,
            Some(b"0 4 -1 4"),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("ECHANGED"), "{err}");
        let doc_err = run_with_limits(
            &grants,
            None,
            Some(&provider),
            ResultLimits::default(),
            FsOp::ReadRange,
            "doc:/1/old.bin",
            None,
            Some(b"0 4 -1 4"),
        )
        .unwrap_err()
        .to_string();
        assert_eq!(doc_err, "document ECHANGED: doc:/1/old.bin");
        assert_eq!(
            run_with_limits(
                &grants,
                Some(&dirs),
                None,
                ResultLimits::default(),
                FsOp::ReadRange,
                "app:/data/old.bin",
                None,
                Some(b"0 4 -2 4"),
            )
            .unwrap(),
            FsResult::Bytes(b"ABCD".to_vec())
        );
    }

    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn read_range_refuses_byte_limit_before_opening_removed_bundle_and_home_roots() {
    let _rooted = super::namespaces_tests::ROOTED
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let base = scratch("removed-roots");
    let (home, bundle) = (base.join("home"), base.join("bundle"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&bundle).unwrap();
    set_roots(Roots {
        home: Some(home.clone()),
        bundle: Some(bundle.clone()),
        known_folder: None,
    });
    // Remove both configured roots so `below(path)` would fail with ENOENT.
    std::fs::remove_dir_all(&home).unwrap();
    std::fs::remove_dir_all(&bundle).unwrap();

    let grants = GrantSet::parse("fs.read bundle:/Resources\nfs.read home:/.app").unwrap();
    let over = format!("0 {}", READ_BYTES + 1);
    for path in ["bundle:/Resources/asset.bin", "home:/.app/save.bin"] {
        let err = run_with_limits(
            &grants,
            None,
            None,
            ResultLimits::default(),
            FsOp::ReadRange,
            path,
            None,
            Some(over.as_bytes()),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains(RESULT_LIMIT), "{path}: {err}");
    }
    // Ungranted paths still fail with denied before checking the byte limit.
    for path in ["bundle:/Other/asset.bin", "home:/.ssh/key"] {
        let err = run_with_limits(
            &grants,
            None,
            None,
            ResultLimits::default(),
            FsOp::ReadRange,
            path,
            None,
            Some(over.as_bytes()),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("denied"), "{path}: {err}");
    }

    set_roots(Roots::default());
    std::fs::remove_dir_all(base).unwrap();
}
