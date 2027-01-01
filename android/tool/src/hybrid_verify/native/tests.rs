use super::{check, check_stage};
use crate::hybrid_fixture::elf;
use sha2::Digest;
use std::collections::BTreeMap;

const NEEDS: &str = " 0x01 (NEEDED) Shared library: [libc.so]\n 0x01 (NEEDED) Shared library: [";

fn receipt(files: &[(&str, &[u8])]) -> Vec<u8> {
    let digests: BTreeMap<_, _> = files
        .iter()
        .map(|(name, data)| (*name, format!("{:x}", sha2::Sha256::digest(data))))
        .collect();
    serde_json::to_vec(&serde_json::json!(["digest", [], [], digests])).unwrap()
}

#[test]
fn seeded_archive_libraries_match_the_receipt_and_need_what_a_device_has() {
    let data = elf(16384);
    let old = elf(4096);
    let one = BTreeMap::from([("librender.so", data.as_slice())]);
    let approved = receipt(&[("librender.so", &data)]);
    let needs = |library: &str| {
        let section = format!("{NEEDS}{library}]\n");
        move |_: &str, _: &[u8]| Ok(section.clone())
    };
    check(&one, Some(&approved), needs("libEGL.so")).unwrap();
    check(&BTreeMap::new(), None, needs("")).unwrap();
    check(&BTreeMap::new(), Some(br#"["digest",[],[]]"#), needs("")).unwrap();
    // A library can have no dependency at all.
    check(&one, Some(&approved), |_, _| Ok(String::new())).unwrap();
    // Another archive can hold a library that this one needs.
    let mut both = one.clone();
    both.insert("libc++_shared.so", &data);
    let shared = receipt(&[("librender.so", &data), ("libc++_shared.so", &data)]);
    check(&both, Some(&shared), needs("libc++_shared.so")).unwrap();

    let changed = BTreeMap::from([("librender.so", old.as_slice())]);
    let aligned = receipt(&[("librender.so", &old)]);
    for (found, receipt, library, want) in [
        (
            &one,
            None,
            "libz.so",
            "librender.so is not a native library that the app approved",
        ),
        (
            &changed,
            Some(&approved),
            "libz.so",
            "librender.so is not a native library",
        ),
        (
            &changed,
            Some(&aligned),
            "libz.so",
            "invalid bounds or 16 KiB alignment",
        ),
        (
            &BTreeMap::new(),
            Some(&approved),
            "libz.so",
            "librender.so is missing",
        ),
        (
            &both,
            Some(&approved),
            "libz.so",
            "libc++_shared.so is not a native library",
        ),
        (
            &one,
            Some(&approved),
            "libc++_shared.so",
            "librender.so needs libc++_shared.so",
        ),
        (
            &one,
            Some(&approved),
            "libexact_android.so",
            "needs libexact_android.so",
        ),
    ] {
        let error = check(found, receipt.map(Vec::as_slice), needs(library)).unwrap_err();
        assert!(error.contains(want), "{error}");
    }
}

#[test]
fn seeded_a_play_stage_holds_the_same_libraries() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("lib/arm64-v8a");
    std::fs::create_dir_all(&dir).unwrap();
    // A module of the app in Rust has a check of its own.
    for host in ["android", "surface", "delivery", "sound", "module_notes"] {
        std::fs::write(dir.join(format!("libexact_{host}.so")), "host").unwrap();
    }
    let needed = |_: &str, _: &[u8]| Ok(String::new());
    check_stage(tmp.path(), None, None, needed).unwrap();
    let data = elf(16384);
    std::fs::write(dir.join("librender.so"), &data).unwrap();
    assert!(check_stage(tmp.path(), None, None, needed).is_err());
    let module = receipt(&[("librender.so", &data)]);
    let mut kotlin = crate::native_views::packaged(Some(&module), false).unwrap();
    check_stage(tmp.path(), None, Some(&kotlin), needed).unwrap();
    kotlin.insert("librender.so".into(), "other".into());
    assert!(check_stage(tmp.path(), Some(&module), Some(&kotlin), needed).is_err());
    check_stage(tmp.path(), Some(&module), None, needed).unwrap();
}

#[test]
fn apk_rejects_case_conflicts_between_library_receipts() {
    let data = elf(16384);
    let files = BTreeMap::from([("librender.so", &data[..]), ("libRender.so", &data[..])]);
    let module = receipt(&[("librender.so", &data)]);
    let kotlin = BTreeMap::from([(
        "libRender.so".into(),
        format!("{:x}", sha2::Sha256::digest(&data)),
    )]);
    let error = super::check_with_extra(&files, Some(&module), Some(&kotlin), |_, _| {
        Ok(String::new())
    })
    .unwrap_err();
    assert!(error.contains("case"), "{error}");

    let modules = receipt(&[("librender.so", &data), ("libRender.so", &data)]);
    let error = check(&files, Some(&modules), |_, _| Ok(String::new())).unwrap_err();
    assert!(error.contains("case"), "{error}");
}
