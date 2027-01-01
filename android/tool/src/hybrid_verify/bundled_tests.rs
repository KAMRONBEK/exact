//! The files an APK bundles: images, videos, fonts and launch data.
use super::*;

#[test]
fn hybrid_verify_admits_allowlisted_bundled_images_including_deflated_and_uppercase() {
    let so = elf(PAGE);
    let dex_plain = minimal_dex("Lexact/android/ExactActivity;");
    let plain_exp = HybridExpectation {
        manifest: None,
        package: "com.exact.hello".into(),
        world: None,
        surfaces: false,
        min_sdk: 29,
        allow_cleartext: false,
    };

    // Valid bundled image assets under assets/app_assets/ (including >16 total ZIP entries,
    // deflated method=8 entries, and uppercase extension).
    let mut entries: Vec<(String, Vec<u8>, u16)> = vec![
        ("AndroidManifest.xml".into(), b"manifest".to_vec(), 0),
        ("resources.arsc".into(), b"res".to_vec(), 0),
        ("classes.dex".into(), dex_plain.clone(), 0),
        ("assets/app.plan".into(), minimal_plan_bytes().to_vec(), 0),
        ("lib/arm64-v8a/libexact_android.so".into(), so.clone(), 0),
    ];
    for i in 0..18 {
        entries.push((
            format!("assets/app_assets/images/photo-{i}.jpg"),
            b"\xff\xd8\xff\xe0jpg".to_vec(),
            0,
        ));
    }
    entries.push((
        "assets/app_assets/images/Hero.PNG".into(),
        b"\x89PNG\r\n\x1a\n".to_vec(),
        0,
    ));
    entries.push((
        "assets/app_assets/images/icon.bmp".into(),
        b"BM\x00\x00".to_vec(),
        8,
    ));
    entries.push((
        "assets/ExactImages/icons/mark.SVG.png".into(),
        b"\x89PNG\r\n\x1a\n".to_vec(),
        0,
    ));
    let refs: Vec<(&str, &[u8], u16)> = entries
        .iter()
        .map(|(n, b, m)| (n.as_str(), b.as_slice(), *m))
        .collect();
    let apk = build_zip(&refs, true);
    let sizes = verify_hybrid_with(
        &apk,
        &HybridVerifyOptions::default(),
        &plain_exp,
        &MockTools::plain("com.exact.hello", false),
    )
    .expect("hybrid APK with raster images and a baked drawing must pass");
    assert!(sizes.resources >= 18 * 7);
}

#[test]
fn seeded_hybrid_verify_refuses_bad_bundled_assets_empty_deflated_and_entry_overflow() {
    let so = elf(PAGE);
    let dex_plain = minimal_dex("Lexact/android/ExactActivity;");
    let plain_exp = HybridExpectation {
        manifest: None,
        package: "com.exact.hello".into(),
        world: None,
        surfaces: false,
        min_sdk: 29,
        allow_cleartext: false,
    };

    // Seeded refusals: traversal, backslash, double slash, dot segment, dotfile/dotdir,
    // non-image extension, wrong prefix, stored-empty and deflated-empty assets.
    for (bad_name, payload, method, expected_err) in [
        (
            "res/xml/automotive_app_desc.xml",
            &b"<other/>"[..],
            0,
            "carAppService",
        ),
        (
            "assets/ExactImages/../mark.svg.png",
            &b"png"[..],
            0,
            "unexpected hybrid APK entry",
        ),
        (
            "assets/app_assets/../app.plan.png",
            &b"png"[..],
            0,
            "unexpected hybrid APK entry",
        ),
        (
            "assets/app_assets/sub\\..\\evil.png",
            &b"png"[..],
            0,
            "unexpected hybrid APK entry",
        ),
        (
            "assets/app_assets//photo.png",
            &b"png"[..],
            0,
            "unexpected hybrid APK entry",
        ),
        (
            "assets/app_assets/./photo.png",
            &b"png"[..],
            0,
            "unexpected hybrid APK entry",
        ),
        (
            "assets/app_assets/.git/photo.png",
            &b"png"[..],
            0,
            "unexpected hybrid APK entry",
        ),
        (
            "assets/app_assets/.hidden.png",
            &b"png"[..],
            0,
            "unexpected hybrid APK entry",
        ),
        (
            "assets/app_assets/script.sh",
            &b"#!/bin/sh"[..],
            0,
            "unexpected hybrid APK entry",
        ),
        (
            "assets/app_assets/pic.avif",
            &b"avif"[..],
            0,
            "unexpected hybrid APK entry",
        ),
        (
            "assets/ExactNotices.txt",
            &b"Terms"[..],
            0,
            "ExactNotices.txt without Android providers",
        ),
        (
            "assets/images/photo.jpg",
            &b"jpg"[..],
            0,
            "unexpected hybrid APK entry",
        ),
        (
            "assets/app_assets/images/empty.png",
            &b""[..],
            0,
            "bundled image asset assets/app_assets/images/empty.png is empty",
        ),
        (
            "assets/app_assets/images/empty-deflated.png",
            &b""[..],
            8,
            "bundled image asset assets/app_assets/images/empty-deflated.png is empty",
        ),
    ] {
        let bad_apk = build_zip(
            &[
                ("AndroidManifest.xml", b"manifest", 0),
                ("resources.arsc", b"res", 0),
                ("classes.dex", &dex_plain, 0),
                ("assets/app.plan", minimal_plan_bytes(), 0),
                ("lib/arm64-v8a/libexact_android.so", &so, 0),
                (bad_name, payload, method),
            ],
            true,
        );
        let err = verify_hybrid_with(
            &bad_apk,
            &HybridVerifyOptions::default(),
            &plain_exp,
            &MockTools::plain("com.exact.hello", false),
        )
        .unwrap_err();
        assert!(
            err.contains(expected_err),
            "bad entry {bad_name}: expected {expected_err:?}, got {err:?}"
        );
    }

    // Seeded non-image entry overflow (> 16 non-image entries via extra classesN.dex).
    let mut too_many_core: Vec<(String, Vec<u8>, u16)> = vec![
        ("AndroidManifest.xml".into(), b"manifest".to_vec(), 0),
        ("resources.arsc".into(), b"res".to_vec(), 0),
        ("classes.dex".into(), dex_plain.clone(), 0),
        ("assets/app.plan".into(), minimal_plan_bytes().to_vec(), 0),
        ("lib/arm64-v8a/libexact_android.so".into(), so.clone(), 0),
    ];
    for i in 2..=14 {
        too_many_core.push((format!("classes{i}.dex"), dex_plain.clone(), 0));
    }
    let core_refs: Vec<(&str, &[u8], u16)> = too_many_core
        .iter()
        .map(|(n, b, m)| (n.as_str(), b.as_slice(), *m))
        .collect();
    let err = verify_hybrid_with(
        &build_zip(&core_refs, true),
        &HybridVerifyOptions::default(),
        &plain_exp,
        &MockTools::plain("com.exact.hello", false),
    )
    .unwrap_err();
    assert!(err.contains("more than 16 non-image entries"), "{err}");
}

#[test]
fn seeded_hybrid_apk_entry_limit_counts_every_file() {
    let so = elf(PAGE);
    let dex = minimal_dex("Lexact/android/ExactActivity;");
    let images: Vec<_> = (0..8187)
        .map(|i| format!("assets/app_assets/a{i:04}.png"))
        .collect();
    let mut entries: Vec<(&str, &[u8], u16)> = vec![
        ("assets/app.plan.admission.json", b"{}", 0),
        ("AndroidManifest.xml", b"manifest", 0),
        ("resources.arsc", b"res", 0),
        ("classes.dex", &dex, 0),
        ("assets/app.plan", minimal_plan_bytes(), 0),
        ("lib/arm64-v8a/libexact_android.so", &so, 0),
    ];
    entries.extend(images.iter().map(|name| (name.as_str(), &b"png"[..], 0)));
    let limit = "hybrid APK has 8193 entries. The limit is 8192 total entries. Reduce the number of bundled files.";

    // All 8187 images fit until the admission file joins the unsigned APK.
    let stage = tempfile::tempdir().unwrap();
    let unsigned = stage.path().join("unsigned.apk");
    std::fs::write(&unsigned, build_zip(&entries[1..], false)).unwrap();
    crate::check_hybrid_entries(&unsigned).unwrap();
    std::fs::write(&unsigned, build_zip(&entries, false)).unwrap();
    assert_eq!(crate::check_hybrid_entries(&unsigned).unwrap_err(), limit);

    let options = HybridVerifyOptions::default();
    let expected = resolve_expectations(&options).unwrap();
    let tools = MockTools::plain(&expected.package, false);
    let verify = |apk: &[u8]| verify_hybrid_with(apk, &options, &expected, &tools);
    verify(&build_zip(&entries[..8192], true)).unwrap();
    let mut apk = build_zip(&entries, true);
    assert_eq!(verify(&apk).unwrap_err(), limit);

    // The single-disk and total entry counts must agree before either is trusted.
    let end = apk.len() - 22;
    apk[end + 8..end + 10].copy_from_slice(&8192u16.to_le_bytes());
    let err = verify(&apk).unwrap_err();
    assert!(err.contains("ZIP directory is malformed"), "{err}");

    // Even matching counts cannot claim more headers than fit in the directory.
    apk[end + 8..end + 12].fill(0xff);
    assert_eq!(verify(&apk).unwrap_err(), err);
}

#[test]
fn seeded_hybrid_verify_admits_uncompressed_videos_and_refuses_compressed_or_oversized() {
    let so = elf(PAGE);
    let dex = minimal_dex("Lexact/android/ExactActivity;");
    let exp = HybridExpectation {
        manifest: None,
        package: "com.exact.video".into(),
        world: None,
        surfaces: false,
        min_sdk: 29,
        allow_cleartext: false,
    };

    // Valid uncompressed .mp4, .m4v and .wav assets under assets/app_assets/ pass.
    let ok_apk = build_zip(
        &[
            ("AndroidManifest.xml", b"manifest", 0),
            ("resources.arsc", b"res", 0),
            ("classes.dex", &dex, 0),
            ("assets/app.plan", minimal_plan_bytes(), 0),
            (
                "assets/app_assets/videos/demo.mp4",
                b"\x00\x00\x00\x18ftypmp42",
                0,
            ),
            (
                "assets/app_assets/videos/intro.m4v",
                b"\x00\x00\x00\x18ftypM4V ",
                0,
            ),
            ("assets/app_assets/sounds/tone.wav", b"RIFF", 0),
            ("lib/arm64-v8a/libexact_android.so", &so, 0),
        ],
        true,
    );
    let sizes = verify_hybrid_with(
        &ok_apk,
        &HybridVerifyOptions::default(),
        &exp,
        &MockTools::plain("com.exact.video", false),
    )
    .expect("uncompressed .mp4/.m4v bundled assets must pass verify-hybrid");
    assert!(sizes.resources >= 24);

    // Seed: a compressed (method = 8) clip fails closed (AssetManager.openFd requires stored).
    for clip in ["videos/demo.mp4", "sounds/tone.wav"] {
        let clip = format!("assets/app_assets/{clip}");
        let deflated = build_zip(
            &[
                ("AndroidManifest.xml", b"manifest", 0),
                ("resources.arsc", b"res", 0),
                ("classes.dex", &dex, 0),
                ("assets/app.plan", minimal_plan_bytes(), 0),
                (&clip, b"deflated-clip", 8),
                ("lib/arm64-v8a/libexact_android.so", &so, 0),
            ],
            true,
        );
        let err = verify_hybrid_with(
            &deflated,
            &HybridVerifyOptions::default(),
            &exp,
            &MockTools::plain("com.exact.video", false),
        )
        .unwrap_err();
        assert!(err.contains("stored uncompressed"), "{err}");
    }

    // Seed: empty .mp4 fails closed.
    let empty_mp4 = build_zip(
        &[
            ("AndroidManifest.xml", b"manifest", 0),
            ("resources.arsc", b"res", 0),
            ("classes.dex", &dex, 0),
            ("assets/app.plan", minimal_plan_bytes(), 0),
            ("assets/app_assets/videos/empty.mp4", b"", 0),
            ("lib/arm64-v8a/libexact_android.so", &so, 0),
        ],
        true,
    );
    let err = verify_hybrid_with(
        &empty_mp4,
        &HybridVerifyOptions::default(),
        &exp,
        &MockTools::plain("com.exact.video", false),
    )
    .unwrap_err();
    assert!(err.contains("is empty"), "{err}");

    // Seed: path traversal .mp4 fails closed.
    let traversal = build_zip(
        &[
            ("AndroidManifest.xml", b"manifest", 0),
            ("resources.arsc", b"res", 0),
            ("classes.dex", &dex, 0),
            ("assets/app.plan", minimal_plan_bytes(), 0),
            ("assets/app_assets/../escape.mp4", b"mp4", 0),
            ("lib/arm64-v8a/libexact_android.so", &so, 0),
        ],
        true,
    );
    let err = verify_hybrid_with(
        &traversal,
        &HybridVerifyOptions::default(),
        &exp,
        &MockTools::plain("com.exact.video", false),
    )
    .unwrap_err();
    assert!(err.contains("unexpected hybrid APK entry"), "{err}");

    // Seed: per-clip (> 10 MiB) and total (> 32 MiB) video bounds fail closed.
    let too_big_clip = vec![0xAAu8; (10 * 1024 * 1024) + 1];
    let chunk = vec![0x55u8; 9 * 1024 * 1024];
    let refusal = |clips: &[&Vec<u8>]| {
        let names: Vec<_> = (0..clips.len())
            .map(|n| format!("assets/app_assets/media/{n}.mp4"))
            .collect();
        let mut entries: Vec<(&str, &[u8], u16)> = vec![
            ("AndroidManifest.xml", b"manifest", 0),
            ("resources.arsc", b"res", 0),
            ("classes.dex", &dex, 0),
            ("assets/app.plan", minimal_plan_bytes(), 0),
        ];
        for (name, clip) in names.iter().zip(clips) {
            entries.push((name, clip, 0));
        }
        entries.push(("lib/arm64-v8a/libexact_android.so", &so, 0));
        verify_hybrid_with(
            &build_zip(&entries, true),
            &HybridVerifyOptions::default(),
            &exp,
            &MockTools::plain("com.exact.video", false),
        )
        .unwrap_err()
    };
    let err = refusal(&[&too_big_clip]);
    assert!(err.contains("bundled video asset"), "{err}");
    assert!(err.contains("exceeds per-clip limit"), "{err}");
    let err = refusal(&[&chunk; 4]);
    assert!(err.contains("bundled video assets total"), "{err}");
}

#[test]
fn hour_long_recordings_fit_in_an_apk_and_an_empty_or_deflated_one_does_not() {
    let recording = vec![0xAA; (22 << 20) + 1];
    let mut totals = [0; 3];
    let mut check = |name: &str, data: &[u8], method| {
        let item = crate::verify::Entry {
            name,
            data,
            uncompressed_len: data.len(),
            method,
            crc: 0,
        };
        crate::hybrid_verify::assets::check_media(&item, &mut totals)
    };
    for extension in ["wav", "mp3", "m4a", "aac", "flac", "ogg"] {
        let name = format!("assets/app_assets/media/talk.{extension}");
        check(&name, &recording, 0).unwrap();
        let err = check(&name, &recording, 8).unwrap_err();
        assert!(err.contains("bundled audio asset"), "{err}");
        assert!(err.contains("must be stored uncompressed"), "{err}");
        let err = check(&name, &[], 0).unwrap_err();
        assert!(err.contains("is empty"), "{err}");
    }
}

#[test]
fn seeded_fonts_for_chinese_japanese_and_korean_fit_in_an_apk() {
    let face = vec![1; (32 << 20) + 1];
    let names = ["sans-sc", "sans-jp", "sans-kr", "serif-sc", "serif-jp"];
    let names = names.map(|name| format!("assets/app_assets/fonts/{name}.ttf"));
    let mut totals = [0; 3];
    let mut check = |name, data: &[u8]| {
        let item = crate::verify::Entry {
            name,
            data,
            uncompressed_len: data.len(),
            method: 0,
            crc: 0,
        };
        crate::hybrid_verify::assets::check_media(&item, &mut totals)
    };
    let err = check(&names[0], &face).unwrap_err();
    assert!(err.contains("exceeds per-file limit"), "{err}");
    for name in &names[..4] {
        check(name, &face[1..]).unwrap();
    }
    let err = check(&names[4], &face[1..]).unwrap_err();
    assert!(err.contains("bundled font assets total"), "{err}");
}

#[test]
fn seeded_hybrid_verify_validates_launch_exls_and_enforces_p9_1240_002() {
    let so = elf(PAGE);
    let dex = minimal_dex("Lexact/android/ExactActivity;");
    let plan = compile_android_plan_bytes(
        r#"type Item = { id: string }
source list() -> Item[]:
  url "https://example.test/items"
source saved() -> Item[]:
  url "https://example.test/saved"
component App:
  resource items = list() as shape Item[] else empty()
  resource favorites = saved() as shape Item[] else empty()
  view:
    text "ok"
"#,
    );
    let exp = HybridExpectation {
        manifest: None,
        package: "com.exact.shop".into(),
        world: None,
        surfaces: false,
        min_sdk: 29,
        allow_cleartext: false,
    };
    let verify = |plan: &[u8], method, asset: Option<(&[u8], u16)>| {
        let mut entries = vec![
            ("AndroidManifest.xml", &b"manifest"[..], 0),
            ("resources.arsc", b"res", 0),
            ("classes.dex", &dex, 0),
            ("assets/app.plan", plan, method),
            ("lib/arm64-v8a/libexact_android.so", &so, 0),
        ];
        if let Some((bytes, compression)) = asset {
            entries.push(("assets/launch.exls", bytes, compression));
        }
        verify_hybrid_with(
            &build_zip(&entries, true),
            &HybridVerifyOptions::default(),
            &exp,
            &MockTools::plain(&exp.package, false),
        )
    };
    let dir = tempfile::tempdir().unwrap();
    let decoded = exact_plan::Plan::decode(&plan).unwrap();
    let stage = crate::windows_host::stage(dir.path(), dir.path(), &decoded, &[]).unwrap();
    let valid = std::fs::read(stage.join("assets/launch.exls")).unwrap();
    assert_eq!(
        Some(&valid),
        exact_loader::exls::encode_for_plan(&plan).as_ref()
    );
    let mut manifest = exact_loader::exls::decode(&valid, Some(&plan), false).unwrap();
    assert_eq!(manifest.pre_url_rows.len(), 2);
    verify(&plan, 0, Some((&valid, 0))).unwrap();
    verify(minimal_plan_bytes(), 0, None).unwrap();

    let err = verify(minimal_plan_bytes(), 0, Some((&valid, 0))).unwrap_err();
    assert!(err.contains("exls.plan-digest"), "{err}");
    let err = verify(&plan, 0, Some((&valid, 8))).unwrap_err();
    assert!(err.contains("uncompressed"), "{err}");
    let err = verify(b"TAMPERED-PLAN", 8, Some((&valid, 0))).unwrap_err();
    assert!(
        err.contains("assets/app.plan") && err.contains("uncompressed"),
        "{err}"
    );

    manifest.pre_url_rows.pop();
    let partial = exact_loader::exls::encode(&manifest).unwrap();
    let err = verify(&plan, 0, Some((&partial, 0))).unwrap_err();
    assert!(err.contains("missing launch rows"), "{err}");
    manifest.pre_url_rows.clear();
    let empty = exact_loader::exls::encode(&manifest).unwrap();
    let err = verify(&plan, 0, Some((&empty, 0))).unwrap_err();
    assert!(err.contains("zero launch rows"), "{err}");
    manifest.flags |= exact_loader::exls::EXLS_FLAG_HAS_ROUTE_DEPENDENT;
    let marker = exact_loader::exls::encode(&manifest).unwrap();
    verify(&plan, 0, Some((&marker, 0))).unwrap();
    let err = verify(&plan, 0, None).unwrap_err();
    assert!(err.contains("missing assets/launch.exls"), "{err}");
}

#[test]
fn seeded_hybrid_verify_admits_uncompressed_fonts_and_refuses_compressed_or_empty() {
    let so = elf(PAGE);
    let dex = minimal_dex("Lexact/android/ExactActivity;");
    let exp = HybridExpectation {
        manifest: None,
        package: "com.exact.fonts".into(),
        world: None,
        surfaces: false,
        min_sdk: 29,
        allow_cleartext: false,
    };

    let ok_apk = build_zip(
        &[
            ("AndroidManifest.xml", b"manifest", 0),
            ("resources.arsc", b"res", 0),
            ("classes.dex", &dex, 0),
            ("assets/app.plan", minimal_plan_bytes(), 0),
            (
                "assets/font-stacks.json",
                br#"{"8":["CustomHeavy","sans-serif"]}"#,
                0,
            ),
            (
                "assets/app_assets/fonts/CustomHeavy.ttf",
                b"\x00\x01\x00\x00sfnt",
                0,
            ),
            ("assets/app_assets/fonts/Display.otf", b"OTTOfont", 0),
            ("lib/arm64-v8a/libexact_android.so", &so, 0),
        ],
        true,
    );
    let sizes = verify_hybrid_with(
        &ok_apk,
        &HybridVerifyOptions::default(),
        &exp,
        &MockTools::plain("com.exact.fonts", false),
    )
    .expect("uncompressed .ttf/.otf bundled fonts and font-stacks.json must pass verify-hybrid");
    assert!(sizes.resources >= 16);

    // Seed 1: compressed .ttf refused.
    let deflated = build_zip(
        &[
            ("AndroidManifest.xml", b"manifest", 0),
            ("resources.arsc", b"res", 0),
            ("classes.dex", &dex, 0),
            ("assets/app.plan", minimal_plan_bytes(), 0),
            (
                "assets/app_assets/fonts/CustomHeavy.ttf",
                b"\x00\x01\x00\x00sfnt",
                8,
            ),
            ("lib/arm64-v8a/libexact_android.so", &so, 0),
        ],
        true,
    );
    let err = verify_hybrid_with(
        &deflated,
        &HybridVerifyOptions::default(),
        &exp,
        &MockTools::plain("com.exact.fonts", false),
    )
    .unwrap_err();
    assert!(err.contains("uncompressed"), "{err}");

    // Seed 2: empty .ttf refused.
    let empty_font = build_zip(
        &[
            ("AndroidManifest.xml", b"manifest", 0),
            ("resources.arsc", b"res", 0),
            ("classes.dex", &dex, 0),
            ("assets/app.plan", minimal_plan_bytes(), 0),
            ("assets/app_assets/fonts/CustomHeavy.ttf", b"", 0),
            ("lib/arm64-v8a/libexact_android.so", &so, 0),
        ],
        true,
    );
    let err = verify_hybrid_with(
        &empty_font,
        &HybridVerifyOptions::default(),
        &exp,
        &MockTools::plain("com.exact.fonts", false),
    )
    .unwrap_err();
    assert!(err.contains("is empty"), "{err}");

    // Seed 3: empty font-stacks.json refused.
    let empty_stacks = build_zip(
        &[
            ("AndroidManifest.xml", b"manifest", 0),
            ("resources.arsc", b"res", 0),
            ("classes.dex", &dex, 0),
            ("assets/app.plan", minimal_plan_bytes(), 0),
            ("assets/font-stacks.json", b"", 0),
            ("lib/arm64-v8a/libexact_android.so", &so, 0),
        ],
        true,
    );
    let err = verify_hybrid_with(
        &empty_stacks,
        &HybridVerifyOptions::default(),
        &exp,
        &MockTools::plain("com.exact.fonts", false),
    )
    .unwrap_err();
    assert!(err.contains("font-stacks.json is empty"), "{err}");

    // Seed 4: traversal in bundled font path refused.
    let traversal = build_zip(
        &[
            ("AndroidManifest.xml", b"manifest", 0),
            ("resources.arsc", b"res", 0),
            ("classes.dex", &dex, 0),
            ("assets/app.plan", minimal_plan_bytes(), 0),
            ("assets/app_assets/../evil.ttf", b"\x00\x01\x00\x00sfnt", 0),
            ("lib/arm64-v8a/libexact_android.so", &so, 0),
        ],
        true,
    );
    let err = verify_hybrid_with(
        &traversal,
        &HybridVerifyOptions::default(),
        &exp,
        &MockTools::plain("com.exact.fonts", false),
    )
    .unwrap_err();
    assert!(err.contains("unexpected hybrid APK entry"), "{err}");

    // Seed 5: compressed font-stacks.json must be refused fail-closed (never skip JSON validation).
    let compressed_stacks = build_zip(
        &[
            ("AndroidManifest.xml", b"manifest", 0),
            ("resources.arsc", b"res", 0),
            ("classes.dex", &dex, 0),
            ("assets/app.plan", minimal_plan_bytes(), 0),
            ("assets/font-stacks.json", b"{bad json", 8),
            ("lib/arm64-v8a/libexact_android.so", &so, 0),
        ],
        true,
    );
    let err = verify_hybrid_with(
        &compressed_stacks,
        &HybridVerifyOptions::default(),
        &exp,
        &MockTools::plain("com.exact.fonts", false),
    )
    .unwrap_err();
    assert!(
        err.contains("font-stacks.json") && err.contains("uncompressed"),
        "{err}"
    );

    // Seed 6: malformed uncompressed font-stacks.json refused.
    let malformed_stacks = build_zip(
        &[
            ("AndroidManifest.xml", b"manifest", 0),
            ("resources.arsc", b"res", 0),
            ("classes.dex", &dex, 0),
            ("assets/app.plan", minimal_plan_bytes(), 0),
            ("assets/font-stacks.json", b"{not-json", 0),
            ("lib/arm64-v8a/libexact_android.so", &so, 0),
        ],
        true,
    );
    let err = verify_hybrid_with(
        &malformed_stacks,
        &HybridVerifyOptions::default(),
        &exp,
        &MockTools::plain("com.exact.fonts", false),
    )
    .unwrap_err();
    assert!(err.contains("is not valid JSON"), "{err}");

    // Seed 7: package-apk.sh stores .json uncompressed so font-stacks.json is verified on real APKs.
    assert!(
        include_str!("../../../hybrid/package-apk.sh").contains("-0 .json"),
        "android/hybrid/package-apk.sh must pass `-0 .json` to aapt2 link"
    );
}

#[test]
fn the_files_that_an_app_lists_reach_its_apk() {
    let app = tempfile::tempdir().unwrap();
    let write = |name: &str, bytes: &[u8]| {
        let file = app.path().join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, bytes).unwrap();
    };
    write("assets/words/en.wav", b"RIFF");
    write("assets/words/order.json", b"[]");
    write("assets/words/night.shaders", b"data");
    write("assets/draft.json", b"[]");
    write(
        "app.json",
        br#"{"app":{"id":"com.exact.shop","name":"Shop"},"assets":["assets/words"]}"#,
    );
    let options = HybridVerifyOptions {
        app_dir: Some(app.path().into()),
        ..HybridVerifyOptions::default()
    };
    let expected = resolve_expectations(&options).unwrap();
    let (so, dex) = (elf(PAGE), minimal_dex("Lexact/android/ExactActivity;"));
    let verify = |files: &[(&str, &[u8], u16)]| {
        let mut entries = vec![
            ("AndroidManifest.xml", &b"manifest"[..], 0),
            ("resources.arsc", b"res", 0),
            ("classes.dex", &dex, 0),
            ("assets/app.plan", minimal_plan_bytes(), 0),
            ("lib/arm64-v8a/libexact_android.so", &so, 0),
        ];
        entries.extend(files);
        let tools = MockTools::plain(&expected.package, false);
        verify_hybrid_with(&build_zip(&entries, true), &options, &expected, &tools).map(drop)
    };
    let sound = ("assets/app_assets/words/en.wav", &b"RIFF"[..], 0);
    let order = ("assets/app_assets/words/order.json", &b"[]"[..], 8);
    let shaders = ("assets/app_assets/words/night.shaders", &b"data"[..], 0);
    verify(&[sound, order, shaders]).unwrap();
    let why = verify(&[sound, shaders]).unwrap_err();
    assert!(why.contains("assets/words/order.json"), "{why}");
    let draft = ("assets/app_assets/draft.json", &b"[]"[..], 0);
    let why = verify(&[sound, order, shaders, draft]).unwrap_err();
    assert!(why.contains("draft.json"), "{why}");
    let why = verify(&[sound, order, shaders, sound]).unwrap_err();
    assert!(why.contains("duplicate"), "{why}");
    // A file outside `app_assets` belongs to an Android library, whatever the app lists.
    let library = ("assets/words/en.wav", &b"RIFF"[..], 0);
    let why = verify(&[library, order, shaders]).unwrap_err();
    assert!(why.contains("assets/words/en.wav"), "{why}");
    let why = verify(&[sound, order, shaders, library]).unwrap_err();
    assert!(
        why.contains("no asset of a selected Android library"),
        "{why}"
    );

    let plan = exact_plan::Plan::decode(minimal_plan_bytes()).unwrap();
    let out = tempfile::tempdir().unwrap();
    let stage = crate::windows_host::stage(app.path(), out.path(), &plan, &[]).unwrap();
    let staged = |name: &str| std::fs::read(stage.join("assets/app_assets").join(name));
    assert_eq!(staged("words/order.json").unwrap(), b"[]");
    assert!(staged("draft.json").is_err());
}
