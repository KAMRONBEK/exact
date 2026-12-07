use super::*;

#[cfg(unix)]
fn decode_base64(answer: &Json) -> Vec<u8> {
    exact_data::envelope::unbase64(answer["base64"].as_str().unwrap()).unwrap()
}

#[cfg(unix)]
#[test]
fn a_ranged_read_takes_parts_of_a_file_too_large_to_read_whole() {
    let root = Paths::new();
    let paths = root.directories();
    std::fs::create_dir_all(&paths.data).unwrap();
    let boundary = ((storage::MAX_BYTES - 13) / 4) * 3;
    let file = paths.data.join("large");
    // 16 MiB file: strictly past the 12,582,900-byte single-read cap.
    let total = 16usize << 20;
    let contents: Vec<u8> = (0..total)
        .map(|n| (n.wrapping_mul(7) % 251) as u8)
        .collect();
    std::fs::write(&file, &contents).unwrap();

    let mut host = Storage::new(Fixture::new());
    root.configure(&mut host);
    host.activate().unwrap();
    let read = |args: Json| storage::request("fs.readRange", args);
    let range = |position: u64, length: u64| {
        read(json!({"path": "app:/data/large", "position": position, "length": length}))
    };

    // Full boundary, middle slice, tail across EOF, exact EOF, past EOF, MAX_SAFE_INTEGER.
    let whole = run(&mut host, range(0, boundary as u64)).unwrap();
    assert_eq!(decode_base64(&whole), contents[..boundary]);

    let mid = run(&mut host, range(1_000_003, 65_537)).unwrap();
    assert_eq!(decode_base64(&mid), contents[1_000_003..1_000_003 + 65_537]);

    let tail = run(&mut host, range(boundary as u64, boundary as u64)).unwrap();
    assert_eq!(decode_base64(&tail), contents[boundary..]);

    let at_eof = run(&mut host, range(contents.len() as u64, 16)).unwrap();
    assert!(decode_base64(&at_eof).is_empty());

    let past_eof = run(&mut host, range(contents.len() as u64 + 100, 16)).unwrap();
    assert!(decode_base64(&past_eof).is_empty());

    let max_safe = run(&mut host, range(9_007_199_254_740_991, 16)).unwrap();
    assert!(decode_base64(&max_safe).is_empty());

    // Zero-length read returns empty bytes on an existing regular file.
    let zero = run(&mut host, range(0, 0)).unwrap();
    assert!(decode_base64(&zero).is_empty());

    // Length past the cap is refused upfront (never silently shortened).
    assert_eq!(
        run(&mut host, range(0, boundary as u64 + 1)).unwrap_err(),
        "storage result exceeds its byte limit"
    );

    // Whole-file read on the same >12.58 MiB file still hits the cap.
    assert_eq!(
        run(
            &mut host,
            storage::request("fs.readFile", json!({"path": "app:/data/large"})),
        )
        .unwrap_err(),
        "storage result exceeds its byte limit"
    );

    // Expect matching stat succeeds (including null expect and length == 0); mismatch returns ECHANGED.
    let stat = run(
        &mut host,
        storage::request("fs.stat", json!({"path": "app:/data/large"})),
    )
    .unwrap();
    let expected = json!({"modifiedMs": stat["modifiedMs"], "size": stat["size"]});
    let checked = run(
        &mut host,
        read(json!({"path": "app:/data/large", "position": 10, "length": 12, "expect": expected})),
    )
    .unwrap();
    assert_eq!(decode_base64(&checked), contents[10..22]);

    let checked_zero = run(
        &mut host,
        read(json!({"path": "app:/data/large", "position": 0, "length": 0, "expect": expected})),
    )
    .unwrap();
    assert!(decode_base64(&checked_zero).is_empty());

    // Integral JSON floats match web JSON parsing for position, length, and expect.
    let float_args = run(
        &mut host,
        read(json!({
            "path": "app:/data/large",
            "position": 10.0,
            "length": 12.0,
            "expect": {
                "modifiedMs": stat["modifiedMs"].as_u64().unwrap() as f64,
                "size": stat["size"].as_u64().unwrap() as f64
            }
        })),
    )
    .unwrap();
    assert_eq!(decode_base64(&float_args), contents[10..22]);

    // Signed safe-integer modifiedMs (e.g. pre-1970 -1) passes validation and compares as ECHANGED.
    for neg_mtime in [json!(-1), json!(-1.0)] {
        let err = run(
            &mut host,
            read(json!({
                "path": "app:/data/large",
                "position": 0,
                "length": 4,
                "expect": {"modifiedMs": neg_mtime, "size": stat["size"]}
            })),
        )
        .unwrap_err();
        assert!(err.contains("ECHANGED"), "{neg_mtime}: {err}");
    }

    let null_expect = run(
        &mut host,
        read(json!({"path": "app:/data/large", "position": 0, "length": 4, "expect": null})),
    )
    .unwrap();
    assert_eq!(decode_base64(&null_expect), contents[..4]);

    let stale_size = run(
        &mut host,
        read(json!({
            "path": "app:/data/large",
            "position": 0,
            "length": 0,
            "expect": {"modifiedMs": stat["modifiedMs"], "size": 1}
        })),
    )
    .unwrap_err();
    assert!(stale_size.contains("ECHANGED"), "{stale_size}");

    let stale_mtime = run(
        &mut host,
        read(json!({
            "path": "app:/data/large",
            "position": 0,
            "length": 4,
            "expect": {"modifiedMs": 0, "size": stat["size"]}
        })),
    )
    .unwrap_err();
    assert!(stale_mtime.contains("ECHANGED"), "{stale_mtime}");
}

#[cfg(unix)]
#[test]
fn read_range_refuses_bad_arguments_nonregular_paths_grants_and_known_folders() {
    use std::os::unix::fs::symlink;
    let root = Paths::new();
    let paths = root.directories();
    std::fs::create_dir_all(paths.data.join("sub")).unwrap();
    std::fs::create_dir_all(&paths.cache).unwrap();
    std::fs::write(paths.data.join("ok.bin"), b"abcdef").unwrap();
    std::fs::write(paths.cache.join("secret.bin"), b"secret").unwrap();
    symlink(paths.cache.join("secret.bin"), paths.data.join("link")).unwrap();

    // Named pipe (FIFO) inside app:/data to prove non-regular files are refused
    // without depending on Unix socket SUN_LEN path limits.
    let fifo = paths.data.join("pipe");
    let c_fifo = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(c_fifo.as_ptr(), 0o600) }, 0);

    let mut host = Storage::new(Fixture::new());
    root.configure(&mut host);
    host.activate().unwrap();
    let read = |args: Json| storage::request("fs.readRange", args);

    // Invalid argument values are refused upfront.
    for bad in [
        json!({"path": "app:/data/ok.bin", "position": 0}),
        json!({"path": "app:/data/ok.bin", "length": 4}),
        json!({"path": "app:/data/ok.bin", "position": -1, "length": 4}),
        json!({"path": "app:/data/ok.bin", "position": -1.0, "length": 4}),
        json!({"path": "app:/data/ok.bin", "position": 1.5, "length": 4}),
        json!({"path": "app:/data/ok.bin", "position": 0.9999999999999999_f64, "length": 4}),
        json!({"path": "app:/data/ok.bin", "position": 1e21, "length": 4}),
        json!({"path": "app:/data/ok.bin", "position": 9_007_199_254_740_992u64, "length": 4}),
        json!({"path": "app:/data/ok.bin", "position": 0, "length": -1}),
        json!({"path": "app:/data/ok.bin", "position": 0, "length": 1.5}),
        json!({"path": "app:/data/ok.bin", "position": 0, "length": 0.9999999999999999_f64}),
        json!({"path": "app:/data/ok.bin", "position": "0", "length": 4}),
        json!({"path": "app:/data/ok.bin", "position": 0, "length": 4, "expect": "bad"}),
        json!({"path": "app:/data/ok.bin", "position": 0, "length": 4, "expect": {}}),
        json!({"path": "app:/data/ok.bin", "position": 0, "length": 4, "expect": {"modifiedMs": -9_007_199_254_740_992i64, "size": 6}}),
        json!({"path": "app:/data/ok.bin", "position": 0, "length": 4, "expect": {"modifiedMs": 9_007_199_254_740_992u64, "size": 6}}),
        json!({"path": "app:/data/ok.bin", "position": 0, "length": 4, "expect": {"modifiedMs": 1.5, "size": 6}}),
        json!({"path": "app:/data/ok.bin", "position": 0, "length": 4, "expect": {"modifiedMs": -0.9999999999999999_f64, "size": 6}}),
        json!({"path": "app:/data/ok.bin", "position": 0, "length": 4, "expect": {"modifiedMs": 0, "size": -1}}),
        json!({"path": "app:/data/ok.bin", "position": 0, "length": 4, "expect": {"modifiedMs": 0, "size": 0.9999999999999999_f64}}),
    ] {
        assert!(run(&mut host, read(bad.clone())).is_err(), "{bad}");
    }

    // Directories return EISDIR even for length == 0.
    for dir in ["app:/data", "app:/data/sub"] {
        for length in [0, 4] {
            let err = run(
                &mut host,
                read(json!({"path": dir, "position": 0, "length": length})),
            )
            .unwrap_err();
            assert!(
                err.contains("(os error 21)") || err.contains("Is a directory"),
                "{dir} len={length}: {err}"
            );
        }
    }

    // Symlink, FIFO, traversal, and reserved staging name are refused even for length == 0.
    for path in [
        "app:/data/link",
        "app:/data/pipe",
        "app:/data/../cache/secret.bin",
        "app:/data/.exact-staging/x",
    ] {
        assert!(
            run(
                &mut host,
                read(json!({"path": path, "position": 0, "length": 0}))
            )
            .is_err(),
            "{path}"
        );
    }

    // Grant check runs before open and before the byte-limit check.
    let boundary = ((storage::MAX_BYTES - 13) / 4) * 3;
    let denied = run(
        &mut host,
        read(json!({
            "path": "app:/cache/secret.bin",
            "position": 0,
            "length": boundary + 1
        })),
    )
    .unwrap_err();
    assert!(denied.contains("denied"), "{denied}");

    // Well-known folders are create-only and refuse readRange.
    let known = run(
        &mut host,
        read(json!({"path": "desktop:/note.txt", "position": 0, "length": 4})),
    )
    .unwrap_err();
    assert!(
        known.contains("well-known folders") || known.contains("NotSupportedError"),
        "{known}"
    );
}

#[cfg(unix)]
#[test]
fn read_range_covers_documents_and_preserves_document_errors() {
    use std::os::unix::fs::symlink;
    let root = Paths::new();
    let folder = root.0.join("chosen-secret-physical-dir");
    let outside = root.0.join("outside-secret-file");
    std::fs::create_dir_all(folder.join("sub")).unwrap();
    std::fs::write(&outside, b"should-never-leak").unwrap();
    let boundary = ((storage::MAX_BYTES - 13) / 4) * 3;
    let big_file = folder.join("big.bin");
    let contents: Vec<u8> = (0..boundary + 64)
        .map(|n| (n.wrapping_mul(11) % 251) as u8)
        .collect();
    std::fs::write(&big_file, &contents).unwrap();
    let quota_named = folder.join("storage result exceeds its byte limit.gba");
    std::fs::write(&quota_named, b"abc").unwrap();
    std::fs::write(folder.join("sub/child.bin"), b"hello-child").unwrap();
    symlink(&outside, folder.join("link")).unwrap();

    let owner = 9021;
    let selected = exact_data::documents::mint(&big_file, owner).unwrap();
    let selected_quota_name = exact_data::documents::mint(&quota_named, owner).unwrap();
    let doc_dir = exact_data::documents::mint(&folder, owner).unwrap();
    let doc_root = doc_dir.rsplit_once('/').unwrap().0.to_string();

    let call = |grants: &str, args: Json| {
        super::native::run(
            None,
            grants,
            grants,
            &serde_json::to_vec(&json!({"version": 1, "op": "fs.readRange", "args": args}))
                .unwrap(),
            owner,
            &Default::default(),
        )
    };
    let ok_bytes = |outcome: Outcome| match outcome {
        Outcome::Storage(raw) => {
            let v: Json = serde_json::from_slice(&raw).unwrap();
            assert!(v.get("error").is_none(), "unexpected error: {v}");
            decode_base64(&v)
        }
        other => panic!("expected storage answer, got {other:?}"),
    };
    let err_text = |outcome: Outcome| match outcome {
        Outcome::Storage(raw) => serde_json::from_slice::<Json>(&raw).unwrap()["error"]
            .as_str()
            .unwrap()
            .to_string(),
        Outcome::Failed { message, .. } => message,
        other => panic!("expected error, got {other:?}"),
    };

    // Selected file tail past 12.58 MiB + folder child.
    assert_eq!(
        ok_bytes(call(
            "fs.read doc:/",
            json!({"path": selected, "position": boundary + 3, "length": 10})
        )),
        contents[boundary + 3..boundary + 13]
    );
    assert_eq!(
        ok_bytes(call(
            "fs.read doc:/",
            json!({"path": format!("{doc_dir}/sub/child.bin"), "position": 6, "length": 100})
        )),
        b"child"
    );

    // Matching expect succeeds; mismatched expect returns document ECHANGED without leaking physical path.
    let Outcome::Storage(stat_raw) = super::native::run(
        None,
        "fs.read doc:/",
        "fs.read doc:/",
        &serde_json::to_vec(&json!({"version": 1, "op": "fs.stat", "args": {"path": selected}}))
            .unwrap(),
        owner,
        &Default::default(),
    ) else {
        panic!("expected stat")
    };
    let stat: Json = serde_json::from_slice(&stat_raw).unwrap();
    assert_eq!(
        ok_bytes(call(
            "fs.read doc:/",
            json!({
                "path": selected,
                "position": 0,
                "length": 5,
                "expect": {"modifiedMs": stat["modifiedMs"], "size": stat["size"]}
            })
        )),
        contents[..5]
    );
    let changed = err_text(call(
        "fs.read doc:/",
        json!({
            "path": selected,
            "position": 0,
            "length": 0,
            "expect": {"modifiedMs": stat["modifiedMs"], "size": 1}
        }),
    ));
    let parent_name = root.0.file_name().unwrap().to_str().unwrap();
    assert!(changed.starts_with("document ECHANGED: "), "{changed}");
    assert!(!changed.contains(parent_name), "{changed}");

    // A filename containing RESULT_LIMIT must not mask document ECHANGED as Outcome::Failed.
    let Outcome::Storage(quota_stat_raw) = super::native::run(
        None,
        "fs.read doc:/",
        "fs.read doc:/",
        &serde_json::to_vec(
            &json!({"version": 1, "op": "fs.stat", "args": {"path": selected_quota_name}}),
        )
        .unwrap(),
        owner,
        &Default::default(),
    ) else {
        panic!("expected stat")
    };
    let quota_stat: Json = serde_json::from_slice(&quota_stat_raw).unwrap();
    let Outcome::Storage(quota_changed_raw) = call(
        "fs.read doc:/",
        json!({
            "path": selected_quota_name,
            "position": 0,
            "length": 0,
            "expect": {"modifiedMs": quota_stat["modifiedMs"], "size": 45}
        }),
    ) else {
        panic!("stale expect on quota-named document must return Outcome::Storage, not Outcome::Failed")
    };
    let quota_changed = serde_json::from_slice::<Json>(&quota_changed_raw).unwrap()["error"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        quota_changed.starts_with("document ECHANGED: ")
            && quota_changed.contains("storage result exceeds its byte limit.gba"),
        "{quota_changed}"
    );
    assert!(!quota_changed.contains(parent_name), "{quota_changed}");

    // Root -> EACCES; folder -> EISDIR; symlink -> refused without path leak; forgotten -> ENOENT.
    assert!(err_text(call(
        "fs.read doc:/",
        json!({"path": doc_root, "position": 0, "length": 4})
    ))
    .starts_with("document EACCES: "));
    for dir_path in [&doc_dir, &format!("{doc_dir}/sub")] {
        let eisdir = err_text(call(
            "fs.read doc:/",
            json!({"path": dir_path, "position": 0, "length": 0}),
        ));
        assert!(
            eisdir.starts_with("document EISDIR: "),
            "{dir_path}: {eisdir}"
        );
    }
    let link_err = err_text(call(
        "fs.read doc:/",
        json!({"path": format!("{doc_dir}/link"), "position": 0, "length": 4}),
    ));
    assert!(
        !link_err.contains(parent_name) && !link_err.contains("outside-secret-file"),
        "physical path leaked: {link_err}"
    );
    assert!(err_text(call(
        "fs.read doc:/",
        json!({"path": "doc:/999999/missing", "position": 0, "length": 4})
    ))
    .starts_with("document ENOENT: "));

    // Length past cap returns Outcome::Failed with RESULT_LIMIT before document lookup.
    for path in [
        selected.as_str(),
        selected_quota_name.as_str(),
        "doc:/999999/gone",
    ] {
        assert!(matches!(
            call(
                "fs.read doc:/",
                json!({"path": path, "position": 0, "length": boundary + 1})
            ),
            Outcome::Failed {
                kind: FailureKind::Unsupported,
                message,
            } if message == "storage result exceeds its byte limit"
        ));
    }

    // Bad args never become document EIO.
    let bad = err_text(call(
        "fs.read doc:/",
        json!({"path": selected, "position": -1, "length": 4}),
    ));
    assert!(!bad.contains("EIO"), "{bad}");

    // Missing fs.read doc:/ grant is denied before document lookup.
    let denied = err_text(call(
        "fs.read app:/data",
        json!({"path": selected, "position": 0, "length": 4}),
    ));
    assert!(denied.contains("denied"), "{denied}");

    exact_data::documents::forget(owner);
    assert!(err_text(call(
        "fs.read doc:/",
        json!({"path": selected, "position": 0, "length": 4})
    ))
    .starts_with("document ENOENT: "));
}

#[cfg(unix)]
#[test]
fn pre_epoch_file_stat_and_read_range_expect_round_trip_through_native_host() {
    use std::time::{Duration, UNIX_EPOCH};
    let root = Paths::new();
    let paths = root.directories();
    std::fs::create_dir_all(&paths.data).unwrap();
    let file = paths.data.join("pre-epoch.bin");
    std::fs::write(&file, b"WXYZ").unwrap();
    let set_mtime = |before_epoch: Duration| {
        std::fs::OpenOptions::new()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(UNIX_EPOCH - before_epoch)
            .unwrap();
    };
    set_mtime(Duration::from_millis(1));

    let mut host = Storage::new(Fixture::new());
    root.configure(&mut host);
    host.activate().unwrap();
    let stat = run(
        &mut host,
        storage::request("fs.stat", json!({"path": "app:/data/pre-epoch.bin"})),
    )
    .unwrap();
    assert_eq!(stat["modifiedMs"], json!(-1));
    assert_eq!(stat["size"], json!(4));

    let ok = run(
        &mut host,
        storage::request(
            "fs.readRange",
            json!({"path": "app:/data/pre-epoch.bin", "position": 0, "length": 4, "expect": {"modifiedMs": -1, "size": 4}}),
        ),
    )
    .unwrap();
    assert_eq!(
        exact_data::envelope::unbase64(ok["base64"].as_str().unwrap()).unwrap(),
        b"WXYZ"
    );

    set_mtime(Duration::from_millis(2));
    let stale = run(
        &mut host,
        storage::request(
            "fs.readRange",
            json!({"path": "app:/data/pre-epoch.bin", "position": 0, "length": 4, "expect": {"modifiedMs": -1, "size": 4}}),
        ),
    )
    .unwrap_err();
    assert!(stale.contains("ECHANGED"), "{stale}");
    let updated = run(
        &mut host,
        storage::request(
            "fs.readRange",
            json!({"path": "app:/data/pre-epoch.bin", "position": 0, "length": 4, "expect": {"modifiedMs": -2, "size": 4}}),
        ),
    )
    .unwrap();
    assert_eq!(
        exact_data::envelope::unbase64(updated["base64"].as_str().unwrap()).unwrap(),
        b"WXYZ"
    );
}

#[cfg(unix)]
#[test]
fn rust_read_range_checks_grants_and_cap_before_agent_refusal_and_directory_setup() {
    let boundary = ((storage::MAX_BYTES - 13) / 4) * 3;
    let range = |path: &str, position: i64, length: usize| {
        storage::request(
            "fs.readRange",
            json!({"path": path, "position": position, "length": length}),
        )
    };

    // 1. Agent mode without a scratch store: grants, args, and byte limit precede the agent refusal.
    let mut agent = Storage::new(Fixture::new());
    agent.agent = true;
    agent.activate().unwrap();
    assert_eq!(
        run(&mut agent, range("app:/data/missing", 0, boundary + 1)).unwrap_err(),
        "storage result exceeds its byte limit"
    );
    let denied = run(&mut agent, range("app:/cache/secret", 0, boundary + 1)).unwrap_err();
    assert!(denied.contains("denied: fs.read"), "{denied}");
    let bad_pos = run(&mut agent, range("app:/data/missing", -1, 4)).unwrap_err();
    assert!(bad_pos.contains("position"), "{bad_pos}");
    let non_app = run(&mut agent, range("/etc/passwd", 0, 10)).unwrap_err();
    assert_eq!(non_app, "portable storage needs an app:/ path");
    assert!(
        agent.take_logs().is_empty(),
        "preflight refusals must not emit an agent-store refusal log"
    );
    let no_store = run(&mut agent, range("app:/data/missing", 0, 10)).unwrap_err();
    assert_eq!(no_store, super::native::AGENT_REFUSAL);
    assert_eq!(agent.take_logs().len(), 1);

    // 2. Configured host with a broken cache root (a regular file occupying cache):
    // grant and byte-cap checks run before `create_dir_all` touches the directories.
    let root = Paths::new();
    let paths = root.directories();
    std::fs::create_dir_all(&paths.data).unwrap();
    std::fs::create_dir_all(&paths.temporary).unwrap();
    std::fs::write(&paths.cache, b"not a directory").unwrap();
    let mut configured = Storage::new(Fixture::new());
    root.configure(&mut configured);
    configured.activate().unwrap();
    assert_eq!(
        run(&mut configured, range("app:/data/missing", 0, boundary + 1)).unwrap_err(),
        "storage result exceeds its byte limit"
    );
    let denied_cfg = run(&mut configured, range("app:/cache/secret", 0, 10)).unwrap_err();
    assert!(denied_cfg.contains("denied: fs.read"), "{denied_cfg}");
}
