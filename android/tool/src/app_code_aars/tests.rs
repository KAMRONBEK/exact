use super::*;

#[test]
fn manifest_merger_merges_startup_provider_and_expands_placeholders() {
    let base = r#"<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="EXACT_PACKAGE">
<uses-sdk android:minSdkVersion="29" android:targetSdkVersion="36" />
<application android:label="EXACT_APP_NAME">
    <activity android:name="exact.android.ExactActivity" android:exported="true" />
</application>
</manifest>"#;
    let dir = tempfile::tempdir().unwrap();
    let m1 = dir.path().join("m1.xml");
    let m2 = dir.path().join("m2.xml");
    fs::write(
        &m1,
        r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android"
xmlns:tools="http://schemas.android.com/tools"
package="com.squareup.okhttp3">
  <application>
<provider android:name="androidx.startup.InitializationProvider"
    android:authorities="${applicationId}.androidx-startup"
    android:exported="false"
    tools:node="merge">
  <meta-data android:name="okhttp3.internal.platform.android.AndroidPlatformInitializer"
      android:value="androidx.startup" />
</provider>
  </application>
</manifest>"#,
    )
    .unwrap();
    fs::write(
        &m2,
        r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android"
xmlns:tools="http://schemas.android.com/tools"
package="androidx.room">
  <application>
<provider android:name="androidx.startup.InitializationProvider"
    android:authorities="${applicationId}.androidx-startup"
    android:exported="false"
    tools:node="merge">
  <meta-data android:name="androidx.room.RoomInitializer"
      android:value="androidx.startup" />
</provider>
<service android:name=".MultiInstanceInvalidationService" android:exported="false" />
  </application>
</manifest>"#,
    )
    .unwrap();

    let mk = |coord: &str, m: &Path| DepArtifact {
        coordinate: coord.into(),
        group: "g".into(),
        artifact: "a".into(),
        version: "1.0".into(),
        packaging: "aar".into(),
        jars: vec![],
        manifest: Some(m.display().to_string()),
        res_dir: None,
        assets_dir: None,
        services_dir: None,
        proguard_files: vec![],
        jni_libs: BTreeMap::new(),
    };
    let merged = merge_manifests(
        base,
        &[mk("okhttp:5.5.1", &m1), mk("room:2.8.5", &m2)],
        "dev.exact.demo",
        29,
    )
    .unwrap();
    assert!(merged.changed);
    assert_eq!(
        merged
            .xml
            .matches("androidx.startup.InitializationProvider")
            .count(),
        1,
        "{}",
        merged.xml
    );
    assert!(merged.xml.contains("dev.exact.demo.androidx-startup"));
    assert!(merged.xml.contains("AndroidPlatformInitializer"));
    assert!(merged.xml.contains("androidx.room.RoomInitializer"));
    assert!(merged
        .xml
        .contains("androidx.room.MultiInstanceInvalidationService"));
    assert!(!merged.xml.contains("tools:node"));
    assert!(merged
        .keep_classes
        .contains("androidx.startup.InitializationProvider"));
    assert!(merged
        .keep_classes
        .contains("okhttp3.internal.platform.android.AndroidPlatformInitializer"));
    assert!(merged
        .keep_classes
        .contains("androidx.room.MultiInstanceInvalidationService"));
}

#[test]
fn manifest_merger_refuses_conflicting_component_attributes_naming_packages() {
    let base = r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="EXACT_PACKAGE"><application></application></manifest>"#;
    let dir = tempfile::tempdir().unwrap();
    let m1 = dir.path().join("m1.xml");
    let m2 = dir.path().join("m2.xml");
    fs::write(
        &m1,
        r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="com.a">
  <application><service android:name="com.shared.Svc" android:exported="true" /></application>
</manifest>"#,
    )
    .unwrap();
    fs::write(
        &m2,
        r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="com.b">
  <application><service android:name="com.shared.Svc" android:exported="false" /></application>
</manifest>"#,
    )
    .unwrap();
    let mk = |coord: &str, m: &Path| DepArtifact {
        coordinate: coord.into(),
        group: "g".into(),
        artifact: "a".into(),
        version: "1.0".into(),
        packaging: "aar".into(),
        jars: vec![],
        manifest: Some(m.display().to_string()),
        res_dir: None,
        assets_dir: None,
        services_dir: None,
        proguard_files: vec![],
        jni_libs: BTreeMap::new(),
    };
    let err = merge_manifests(
        base,
        &[mk("pkg-a:1.0", &m1), mk("pkg-b:1.0", &m2)],
        "dev.exact.demo",
        29,
    )
    .err()
    .unwrap();
    assert!(
        err.contains("pkg-a:1.0") && err.contains("pkg-b:1.0"),
        "{err}"
    );
}

#[test]
fn jar_deduplication_keeps_first_winner_and_strips_duplicate_classes() {
    let dir = tempfile::tempdir().unwrap();
    let j1 = dir.path().join("winner.jar");
    let j2 = dir.path().join("partial.jar");
    let j3 = dir.path().join("alldup.jar");
    fs::write(
        &j1,
        build_stored_zip(&[("com/a/Shared.class", b"v2".to_vec())]),
    )
    .unwrap();
    fs::write(
        &j2,
        build_stored_zip(&[
            ("com/a/Shared.class", b"v1".to_vec()),
            ("com/a/OnlyInPartial.class", b"keep".to_vec()),
        ]),
    )
    .unwrap();
    fs::write(
        &j3,
        build_stored_zip(&[("com/a/Shared.class", b"v0".to_vec())]),
    )
    .unwrap();

    let mut seen = BTreeSet::new();
    let dedup_dir = dir.path().join("dedup");
    let r1 = deduplicate_jar(&j1, 0, &dedup_dir, &mut seen)
        .unwrap()
        .unwrap();
    assert_eq!(r1, j1);
    let r2 = deduplicate_jar(&j2, 1, &dedup_dir, &mut seen)
        .unwrap()
        .unwrap();
    assert_ne!(r2, j2);
    let r2_bytes = fs::read(&r2).unwrap();
    let r2_entries = verify::library_entries(&r2_bytes).unwrap();
    assert!(!r2_entries.contains_key("com/a/Shared.class"));
    assert!(r2_entries.contains_key("com/a/OnlyInPartial.class"));
    assert!(deduplicate_jar(&j3, 2, &dedup_dir, &mut seen)
        .unwrap()
        .is_none());
}

#[test]
fn exact_overlap_resolution_keeps_higher_version_in_both_directions() {
    for (kotlin_ver, expect_drop_nv) in [("1.12.1", false), ("1.18.0", true)] {
        let dir = tempfile::tempdir().unwrap();
        let kotlin_work = dir.path().join("kotlin");
        let nv_src = dir.path().join("nv_src");
        let stage = dir.path().join("stage");
        fs::create_dir_all(&kotlin_work).unwrap();
        fs::create_dir_all(&nv_src).unwrap();
        fs::create_dir_all(&stage).unwrap();

        let stdlib = dir.path().join("stdlib.jar");
        fs::write(
            &stdlib,
            build_stored_zip(&[("kotlin/Unit.class", b"u".to_vec())]),
        )
        .unwrap();
        let nv_jar = nv_src.join("deadbeef.jar");
        fs::write(
            &nv_jar,
            build_stored_zip(&[("androidx/webkit/WebViewCompat.class", b"1.16.0".to_vec())]),
        )
        .unwrap();
        fs::write(
            nv_src.join("ExactLibraries.json"),
            r#"{"artifacts":[{"module":"androidx.webkit:webkit","version":"1.16.0","jars":{"classes.jar":"deadbeef"}}]}"#,
        )
        .unwrap();

        let kt_jar = dir.path().join("kt-webkit.jar");
        fs::write(
            &kt_jar,
            build_stored_zip(&[(
                "androidx/webkit/WebViewCompat.class",
                kotlin_ver.as_bytes().to_vec(),
            )]),
        )
        .unwrap();
        fs::write(
            kotlin_work.join("kotlin-deps.json"),
            serde_json::json!({
                "artifacts": [{
                    "coordinate": format!("androidx.webkit:webkit:{kotlin_ver}"),
                    "group": "androidx.webkit",
                    "artifact": "webkit",
                    "version": kotlin_ver,
                    "packaging": "aar",
                    "jars": [kt_jar.display().to_string()],
                    "manifest": null,
                    "res_dir": null,
                    "assets_dir": null,
                    "services_dir": null,
                    "proguard_files": [],
                    "jni_libs": {}
                }]
            })
            .to_string(),
        )
        .unwrap();
        let base_manifest = dir.path().join("AndroidManifest.xml");
        fs::write(
            &base_manifest,
            r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="EXACT_PACKAGE"><application /></manifest>"#,
        )
        .unwrap();

        merge_kotlin_aars(&MergeArgs {
            app_dir: None,
            kotlin_work: &kotlin_work,
            nv_src: &nv_src,
            stage: &stage,
            base_manifest: &base_manifest,
            package: "dev.exact.overlap",
            api_level: 29,
            abis: "arm64-v8a",
            lib_secrets: false,
            lib_bg: false,
            kotlin_stdlib: &stdlib,
        })
        .unwrap();

        let dropped = fs::read_to_string(stage.join("kotlin-aars/drop-nv-jars.list")).unwrap();
        let kept = fs::read_to_string(stage.join("kotlin-aars/r8-jars.list")).unwrap();
        assert_eq!(
            dropped.contains("deadbeef.jar"),
            expect_drop_nv,
            "ver={kotlin_ver} dropped={dropped:?}"
        );
        assert_eq!(
            kept.contains("kt-webkit.jar"),
            expect_drop_nv,
            "ver={kotlin_ver} kept={kept:?}"
        );
    }
}

fn mk_dep(coord: &str, manifest: &Path) -> DepArtifact {
    DepArtifact {
        coordinate: coord.into(),
        group: "g".into(),
        artifact: "a".into(),
        version: "1.0".into(),
        packaging: "aar".into(),
        jars: vec![],
        manifest: Some(manifest.display().to_string()),
        res_dir: None,
        assets_dir: None,
        services_dir: None,
        proguard_files: vec![],
        jni_libs: BTreeMap::new(),
    }
}

const STD_BASE_MANIFEST: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android"
package="EXACT_PACKAGE">
<uses-sdk android:minSdkVersion="29" android:targetSdkVersion="36" />
<uses-permission android:name="android.permission.INTERNET" />
<application
    android:name="exact.android.ExactApplication"
    android:label="EXACT_APP_NAME"
    android:extractNativeLibs="false">
    <activity android:name="exact.android.ExactActivity" android:exported="true" />
</application>
</manifest>"#;

#[test]
fn manifest_merger_refuses_unknown_root_and_merges_valid_extra_root_elements() {
    let dir = tempfile::tempdir().unwrap();
    let bad_xml = dir.path().join("bad.xml");
    fs::write(
        &bad_xml,
        r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="com.bad">
  <instrumentation android:name="com.bad.Runner" android:targetPackage="${applicationId}" />
</manifest>"#,
    )
    .unwrap();
    let err = merge_manifests(
        STD_BASE_MANIFEST,
        &[mk_dep("com.bad:runner:1.0", &bad_xml)],
        "dev.exact.demo",
        29,
    )
    .err()
    .expect("unknown/unsupported root element must be refused");
    assert!(
        err.contains("com.bad:runner:1.0") && err.contains("instrumentation"),
        "{err}"
    );

    let g1 = dir.path().join("g1.xml");
    let g2 = dir.path().join("g2.xml");
    fs::write(
        &g1,
        r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="com.g1">
  <permission-group android:name="com.g1.GROUP" />
  <permission-tree android:name="com.g1.tree" />
  <supports-gl-texture android:name="GL_OES_compressed_ETC1_RGB8_texture" />
  <supports-screens android:largeScreens="true" />
  <uses-configuration android:reqFiveWayNav="true" />
  <uses-feature android:glEsVersion="0x00020000" android:required="false" />
</manifest>"#,
    )
    .unwrap();
    fs::write(
        &g2,
        r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="com.g2">
  <uses-feature android:glEsVersion="0x00030000" android:required="true" />
  <uses-feature android:name="android.hardware.bluetooth" android:required="false" />
</manifest>"#,
    )
    .unwrap();
    let merged = merge_manifests(
        STD_BASE_MANIFEST,
        &[mk_dep("com.g1:a:1.0", &g1), mk_dep("com.g2:b:1.0", &g2)],
        "dev.exact.demo",
        29,
    )
    .unwrap();
    assert!(merged.xml.contains("permission-group"), "{}", merged.xml);
    assert!(merged.xml.contains("permission-tree"), "{}", merged.xml);
    assert!(merged.xml.contains("supports-gl-texture"), "{}", merged.xml);
    assert!(merged.xml.contains("supports-screens"), "{}", merged.xml);
    assert!(merged.xml.contains("uses-configuration"), "{}", merged.xml);
    assert!(merged.xml.contains("0x00030000"), "{}", merged.xml);
    assert!(!merged.xml.contains("0x00020000"), "{}", merged.xml);
    assert!(
        merged.xml.contains("android.hardware.bluetooth"),
        "{}",
        merged.xml
    );
}

#[test]
fn manifest_merger_merges_application_attributes_and_refuses_conflicts() {
    let dir = tempfile::tempdir().unwrap();
    let m1 = dir.path().join("m1.xml");
    fs::write(
        &m1,
        r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="com.a">
  <application android:largeHeap="true" android:allowBackup="false"
      android:dataExtractionRules="@xml/sdk_rules" android:fullBackupContent="@xml/sdk_backup"
      android:networkSecurityConfig="@xml/net" android:usesCleartextTraffic="false" />
</manifest>"#,
    )
    .unwrap();
    let merged = merge_manifests(
        STD_BASE_MANIFEST,
        &[mk_dep("com.a:lib:1.0", &m1)],
        "dev.exact.demo",
        29,
    )
    .unwrap();
    for expected in [
        r#"android:largeHeap="true""#,
        r#"android:networkSecurityConfig="@xml/net""#,
        r#"android:usesCleartextTraffic="false""#,
    ] {
        assert!(
            merged.xml.contains(expected),
            "missing `{expected}` in:\n{}",
            merged.xml
        );
    }

    assert!(
        !merged.xml.contains("Backup") && !merged.xml.contains("dataExtractionRules"),
        "{}",
        merged.xml
    );

    // Conflicting application attributes between two AARs must refuse naming both packages.
    let m2 = dir.path().join("m2.xml");
    fs::write(
        &m2,
        r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="com.b">
  <application android:largeHeap="false" />
</manifest>"#,
    )
    .unwrap();
    let err = merge_manifests(
        STD_BASE_MANIFEST,
        &[mk_dep("com.a:lib:1.0", &m1), mk_dep("com.b:lib:1.0", &m2)],
        "dev.exact.demo",
        29,
    )
    .err()
    .expect("conflicting largeHeap must fail");
    assert!(
        err.contains("com.a:lib:1.0") && err.contains("com.b:lib:1.0"),
        "{err}"
    );

    // Conflicting against Exact's base `<application>` attribute must refuse naming the AAR.
    let m3 = dir.path().join("m3.xml");
    fs::write(
        &m3,
        r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="com.c">
  <application android:extractNativeLibs="true" />
</manifest>"#,
    )
    .unwrap();
    let err_base = merge_manifests(
        STD_BASE_MANIFEST,
        &[mk_dep("com.c:lib:1.0", &m3)],
        "dev.exact.demo",
        29,
    )
    .err()
    .expect("conflicting extractNativeLibs against base must fail");
    assert!(err_base.contains("com.c:lib:1.0"), "{err_base}");
}

#[test]
fn manifest_merger_checks_uses_sdk_max_sdk_version() {
    let dir = tempfile::tempdir().unwrap();
    let too_low = dir.path().join("low.xml");
    fs::write(
        &too_low,
        r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="com.old">
  <uses-sdk android:minSdkVersion="21" android:maxSdkVersion="28" />
</manifest>"#,
    )
    .unwrap();
    let err = merge_manifests(
        STD_BASE_MANIFEST,
        &[mk_dep("com.old:legacy:1.0", &too_low)],
        "dev.exact.demo",
        29,
    )
    .err()
    .expect("maxSdkVersion < api_level must fail");
    assert!(
        err.contains("com.old:legacy:1.0") && err.contains("maxSdkVersion"),
        "{err}"
    );

    let cap35 = dir.path().join("cap35.xml");
    let cap33 = dir.path().join("cap33.xml");
    fs::write(
        &cap35,
        r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="com.p1">
  <uses-sdk android:maxSdkVersion="35" />
</manifest>"#,
    )
    .unwrap();
    fs::write(
        &cap33,
        r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="com.p2">
  <uses-sdk android:maxSdkVersion="33" />
</manifest>"#,
    )
    .unwrap();
    let ab = merge_manifests(
        STD_BASE_MANIFEST,
        &[
            mk_dep("com.p1:a:1.0", &cap35),
            mk_dep("com.p2:b:1.0", &cap33),
        ],
        "dev.exact.demo",
        29,
    )
    .unwrap();
    let ba = merge_manifests(
        STD_BASE_MANIFEST,
        &[
            mk_dep("com.p2:b:1.0", &cap33),
            mk_dep("com.p1:a:1.0", &cap35),
        ],
        "dev.exact.demo",
        29,
    )
    .unwrap();
    assert!(
        ab.xml.contains(r#"android:maxSdkVersion="33""#),
        "{}",
        ab.xml
    );
    assert_eq!(ab.xml, ba.xml);
}

#[test]
fn manifest_merger_refuses_unresolved_placeholders_naming_package() {
    let dir = tempfile::tempdir().unwrap();
    let m = dir.path().join("ph.xml");
    fs::write(
        &m,
        r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="net.openid.appauth">
  <application>
<activity android:name=".RedirectUriReceiverActivity" android:exported="true">
  <intent-filter>
    <data android:scheme="${appAuthRedirectScheme}" />
  </intent-filter>
</activity>
  </application>
</manifest>"#,
    )
    .unwrap();
    let err = merge_manifests(
        STD_BASE_MANIFEST,
        &[mk_dep("net.openid:appauth:0.11.1", &m)],
        "dev.exact.demo",
        29,
    )
    .err()
    .expect("unresolved placeholder must be refused");
    assert!(
        err.contains("net.openid:appauth:0.11.1") && err.contains("appAuthRedirectScheme"),
        "{err}"
    );
}

#[test]
fn manifest_merger_compares_against_base_components_and_keeps_activity_alias_target() {
    let base_with_module = r#"<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android"
package="EXACT_PACKAGE">
<uses-sdk android:minSdkVersion="29" android:targetSdkVersion="36" />
<application android:name="exact.android.ExactApplication" android:label="EXACT_APP_NAME">
    <activity android:name="exact.android.ExactActivity" android:exported="true" />
    <provider
        android:name="androidx.startup.InitializationProvider"
        android:authorities="dev.exact.demo.androidx-startup"
        android:exported="false">
        <meta-data android:name="exact.module.ModuleInit" android:value="androidx.startup" />
    </provider>
</application>
</manifest>"#;
    let dir = tempfile::tempdir().unwrap();
    let m = dir.path().join("m.xml");
    fs::write(
        &m,
        r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="com.example.share">
  <application>
<provider
    android:name="androidx.startup.InitializationProvider"
    android:authorities="${applicationId}.androidx-startup"
    android:exported="false">
  <meta-data android:name="com.example.share.ShareInit" android:value="androidx.startup" />
</provider>
<activity-alias
    android:name=".ShareAlias"
    android:targetActivity=".TargetActivity"
    android:exported="false" />
  </application>
</manifest>"#,
    )
    .unwrap();
    let merged = merge_manifests(
        base_with_module,
        &[mk_dep("com.example:share:1.0", &m)],
        "dev.exact.demo",
        29,
    )
    .unwrap();
    assert_eq!(
        merged
            .xml
            .matches("androidx.startup.InitializationProvider")
            .count(),
        1,
        "InitializationProvider must not be declared twice:\n{}",
        merged.xml
    );
    assert!(
        merged.xml.contains("exact.module.ModuleInit"),
        "{}",
        merged.xml
    );
    assert!(
        merged.xml.contains("com.example.share.ShareInit"),
        "{}",
        merged.xml
    );
    assert!(
        merged
            .xml
            .contains(r#"android:targetActivity="com.example.share.TargetActivity""#),
        "{}",
        merged.xml
    );
    assert!(
        merged
            .keep_classes
            .contains("com.example.share.TargetActivity"),
        "activity-alias targetActivity must be kept for R8: {:?}",
        merged.keep_classes
    );

    // Conflicting with ExactActivity in base must fail naming the AAR.
    let conflict = dir.path().join("conflict.xml");
    fs::write(
        &conflict,
        r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="com.clash">
  <application>
<activity android:name="exact.android.ExactActivity" android:exported="false" />
  </application>
</manifest>"#,
    )
    .unwrap();
    let err = merge_manifests(
        base_with_module,
        &[mk_dep("com.clash:bad:1.0", &conflict)],
        "dev.exact.demo",
        29,
    )
    .err()
    .expect("conflicting ExactActivity against base must fail");
    assert!(err.contains("com.clash:bad:1.0"), "{err}");
}

#[test]
fn manifest_merger_is_order_independent_for_tools_remove_and_merges() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.xml");
    let b = dir.path().join("b.xml");
    fs::write(
        &a,
        r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android"
xmlns:tools="http://schemas.android.com/tools"
package="com.alpha">
  <uses-permission android:name="android.permission.CAMERA" />
  <uses-feature android:name="android.hardware.camera" android:required="false" />
  <application>
<provider android:name="com.alpha.RemovedProv" android:authorities="${applicationId}.rm" android:exported="false" />
<provider android:name="androidx.startup.InitializationProvider" android:authorities="${applicationId}.androidx-startup" android:exported="false">
  <meta-data android:name="com.alpha.OldInit" android:value="androidx.startup" />
  <meta-data android:name="com.alpha.KeepInit" android:value="androidx.startup" />
</provider>
  </application>
</manifest>"#,
    )
    .unwrap();
    fs::write(
        &b,
        r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android"
xmlns:tools="http://schemas.android.com/tools"
package="com.beta">
  <uses-permission android:name="android.permission.CAMERA" tools:node="remove" />
  <uses-feature android:name="android.hardware.camera" android:required="true" />
  <application>
<provider android:name="com.alpha.RemovedProv" tools:node="remove" />
<provider android:name="androidx.startup.InitializationProvider" android:authorities="${applicationId}.androidx-startup" android:exported="false" tools:node="merge">
  <meta-data android:name="com.alpha.OldInit" tools:node="remove" />
</provider>
  </application>
</manifest>"#,
    )
    .unwrap();

    let dep_a = mk_dep("com.alpha:a:1.0", &a);
    let dep_b = mk_dep("com.beta:b:1.0", &b);
    let ab = merge_manifests(
        STD_BASE_MANIFEST,
        &[dep_a.clone(), dep_b.clone()],
        "dev.exact.demo",
        29,
    )
    .unwrap();
    let ba = merge_manifests(STD_BASE_MANIFEST, &[dep_b, dep_a], "dev.exact.demo", 29).unwrap();

    assert_eq!(
        ab.xml, ba.xml,
        "order-dependent XML!\nAB:\n{}\nBA:\n{}",
        ab.xml, ba.xml
    );
    assert_eq!(ab.keep_classes, ba.keep_classes);
    assert!(!ab.xml.contains("RemovedProv"), "{}", ab.xml);
    assert!(!ab.xml.contains("OldInit"), "{}", ab.xml);
    assert!(ab.xml.contains("KeepInit"), "{}", ab.xml);
    assert!(!ab.xml.contains("android.permission.CAMERA"), "{}", ab.xml);
    assert!(
        ab.xml
            .contains(r#"android:name="android.hardware.camera" android:required="true""#),
        "{}",
        ab.xml
    );
}

#[test]
fn author_manifest_schema_placeholders_and_conflict_resolution() {
    std::env::set_var("EXACT_TEST_ANDROID_MAPS_KEY", "AIza-android-test-key");
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("app.json"),
        r#"{
            "app": {"id": "dev.exact.author", "name": "Author"},
            "code": {
                "kotlin": {
                    "manifestPlaceholders": {
                        "mapsApiKey": {"env": "EXACT_TEST_ANDROID_MAPS_KEY"},
                        "appAuthRedirectScheme": "dev.exact.author"
                    },
                    "android": {
                        "manifestPlaceholders": {
                            "extraFlag": "enabled"
                        }
                    }
                }
            }
        }"#,
    )
    .unwrap();
    // 1. Schema MUST admit `code.kotlin[.android].manifestPlaceholders` with literals & `{"env": ...}`.
    contract::Manifest::read(dir.path())
        .expect("app.schema.json must allow code.kotlin.manifestPlaceholders");

    // 2. Placeholder resolver expands literals, env vars, and host overrides.
    let phs = exact_library_build::kotlin_manifest_placeholders(dir.path()).unwrap();
    assert_eq!(
        phs.get("mapsApiKey").map(String::as_str),
        Some("AIza-android-test-key")
    );
    assert_eq!(
        phs.get("appAuthRedirectScheme").map(String::as_str),
        Some("dev.exact.author")
    );
    assert_eq!(phs.get("extraFlag").map(String::as_str), Some("enabled"));

    // 3. Author `AndroidManifest.xml` resolves AAR conflicts (`tools:replace`, `tools:remove`,
    //    `tools:node="remove"`, `tools:overrideLibrary`), adds API keys via placeholders, and sets
    //    `<application>` attributes.
    let aar_a = dir.path().join("aar_a.xml");
    let aar_b = dir.path().join("aar_b.xml");
    fs::write(
        &aar_a,
        r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="com.vendor.a">
  <uses-sdk android:minSdkVersion="31" />
  <uses-permission android:name="android.permission.RECORD_AUDIO" />
  <application android:allowBackup="true">
    <service android:name="com.shared.SyncService" android:exported="true" />
    <activity android:name=".AuthRedirect" android:exported="true">
      <intent-filter><data android:scheme="${appAuthRedirectScheme}" /></intent-filter>
    </activity>
  </application>
</manifest>"#,
    )
    .unwrap();
    fs::write(
        &aar_b,
        r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="com.vendor.b">
  <application android:allowBackup="false">
    <service android:name="com.shared.SyncService" android:exported="false" />
  </application>
</manifest>"#,
    )
    .unwrap();
    let author_xml = dir.path().join("AndroidManifest.xml");
    fs::write(
        &author_xml,
        r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android"
    xmlns:tools="http://schemas.android.com/tools">
  <uses-sdk tools:overrideLibrary="com.vendor.a" />
  <uses-permission android:name="android.permission.RECORD_AUDIO" tools:node="remove" />
  <application
      android:allowBackup="false"
      android:largeHeap="true"
      android:networkSecurityConfig="@xml/custom_net"
      tools:replace="android:allowBackup">
    <meta-data
        android:name="com.google.android.geo.API_KEY"
        android:value="${mapsApiKey}" />
    <service
        android:name="com.shared.SyncService"
        android:exported="false"
        tools:replace="android:exported" />
  </application>
</manifest>"#,
    )
    .unwrap();

    let merged = merge_manifests_with_author(
        STD_BASE_MANIFEST,
        &[
            mk_dep("com.vendor:a:1.0", &aar_a),
            mk_dep("com.vendor:b:1.0", &aar_b),
        ],
        Some(&author_xml),
        &phs,
        "dev.exact.author",
        29,
    )
    .unwrap();
    assert!(merged.changed);
    assert!(merged.custom_network_security_config);
    assert!(!merged.author_cleartext);
    assert!(
        merged.xml.contains("AIza-android-test-key"),
        "{}",
        merged.xml
    );
    assert!(
        merged.xml.contains(r#"android:scheme="dev.exact.author""#),
        "{}",
        merged.xml
    );
    assert!(
        merged.xml.contains(r#"android:allowBackup="false""#),
        "{}",
        merged.xml
    );
    assert!(
        merged.xml.contains(r#"android:largeHeap="true""#),
        "{}",
        merged.xml
    );
    assert!(
        merged
            .xml
            .contains(r#"android:networkSecurityConfig="@xml/custom_net""#),
        "{}",
        merged.xml
    );
    assert!(
        !merged.xml.contains("android.permission.RECORD_AUDIO"),
        "{}",
        merged.xml
    );
    assert!(
        merged
            .xml
            .contains(r#"android:exported="false" android:name="com.shared.SyncService""#),
        "{}",
        merged.xml
    );

    // 4. Author `AndroidManifest.xml` also works with ZERO Maven dependencies (`artifacts = []`).
    let standalone = merge_manifests_with_author(
        STD_BASE_MANIFEST,
        &[],
        Some(&author_xml),
        &phs,
        "dev.exact.author",
        29,
    )
    .unwrap();
    assert!(standalone.changed);
    assert!(
        standalone.xml.contains("com.google.android.geo.API_KEY")
            && standalone.xml.contains("AIza-android-test-key"),
        "{}",
        standalone.xml
    );

    // 5. Missing environment variable for a placeholder must refuse loudly.
    let bad_dir = tempfile::tempdir().unwrap();
    fs::write(
        bad_dir.path().join("app.json"),
        r#"{"app":{"id":"dev.exact.bad","name":"Bad"},"code":{"kotlin":{"manifestPlaceholders":{"k":{"env":"EXACT_TEST_UNSET_ANDROID_PH"}}}}}"#,
    )
    .unwrap();
    let err = exact_library_build::kotlin_manifest_placeholders(bad_dir.path())
        .err()
        .expect("missing env var placeholder must fail");
    assert!(
        err.contains("EXACT_TEST_UNSET_ANDROID_PH") && err.contains("manifestPlaceholders.k"),
        "{err}"
    );
    std::env::remove_var("EXACT_TEST_ANDROID_MAPS_KEY");
}

#[test]
fn seeded_a_kotlin_archive_cannot_remove_app_backup_exclusions() {
    let dir = tempfile::tempdir().unwrap();
    let peer = dir.path().join("peer.xml");
    let author = dir.path().join("AndroidManifest.xml");
    let write = |file: &Path, attrs| {
        fs::write(file, format!(r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android"
        xmlns:tools="http://schemas.android.com/tools" package="sdk.one"><application {attrs}/></manifest>"#)).unwrap();
    };
    write(
        &peer,
        r#"tools:remove="android:allowBackup,android:fullBackupContent,android:dataExtractionRules""#,
    );
    let base = STD_BASE_MANIFEST.replace("<application", r#"<application android:fullBackupContent="@xml/exact_backup" android:dataExtractionRules="@xml/exact_extraction""#);
    let merge = || {
        merge_manifests_with_author(
            &base,
            &[mk_dep("sdk.one:lib:1", &peer)],
            Some(&author),
            &BTreeMap::new(),
            "dev.exact.demo",
            29,
        )
    };
    let xml = merge().unwrap().xml;
    assert!(
        xml.contains("@xml/exact_backup") && xml.contains("@xml/exact_extraction"),
        "{xml}"
    );
    for attrs in [
        r#"android:fullBackupContent="@xml/own""#,
        r#"android:dataExtractionRules="@xml/own""#,
        r#"tools:remove="android:fullBackupContent""#,
        r#"android:dataExtractionRules="@xml/own" tools:replace="android:dataExtractionRules""#,
    ] {
        write(&author, attrs);
        let why = merge().err().expect("conflicting backup rules");
        assert!(why.contains("backupExcludes"), "{why}");
    }
}

const EMPTY_MODULES: &[u8] = br#"{"target":"android","surface":{"artifact_kind":"main-executable","artifact_id":"app","entries":[],"surface_digest":""},"grants":[],"implementations":{}}"#;

#[test]
fn kotlin_merge_records_the_component_digest_of_the_module_marker() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let nv_src = root.join("nv_src");
    let stage = root.join("stage");
    let work = root.join("kotlin");
    let assets = work.join("assets");
    fs::create_dir(&nv_src).unwrap();
    fs::create_dir_all(&assets).unwrap();
    let digest: [u8; 32] = Sha256::digest(b"module components").into();
    fs::write(nv_src.join("component-digest"), digest).unwrap();
    let marker = crate::native_views::release_class(
        EMPTY_MODULES,
        None,
        None,
        Some(digest),
        &BTreeMap::new(),
        None,
    );
    fs::write(assets.join("style.json"), "{}").unwrap();
    let deps = serde_json::json!({"artifacts": [{
        "coordinate": "g:a:1", "group": "g", "artifact": "a", "version": "1",
        "packaging": "aar", "jars": [], "proguard_files": [], "assets_dir": assets
    }]});
    fs::write(work.join("kotlin-deps.json"), deps.to_string()).unwrap();
    let manifest = nv_src.join("AndroidManifest.xml");
    fs::write(&manifest, STD_BASE_MANIFEST).unwrap();
    let stdlib = root.join("stdlib.jar");
    fs::write(&stdlib, build_stored_zip(&[("kotlin/Unit.class", vec![1])])).unwrap();
    merge_kotlin_aars(&MergeArgs {
        app_dir: None,
        kotlin_work: &work,
        nv_src: &nv_src,
        stage: &stage,
        base_manifest: &manifest,
        package: "dev.exact.demo",
        api_level: 29,
        abis: "arm64-v8a",
        lib_secrets: false,
        lib_bg: false,
        kotlin_stdlib: &stdlib,
    })
    .unwrap();

    fs::write(stage.join("assets/ExactModules.json"), EMPTY_MODULES).unwrap();
    fs::write(stage.join("component-digest"), digest).unwrap();
    let dex = [
        "ExactAppEntry".into(),
        format!("exact.android.app.{marker}"),
    ]
    .into();
    let mut receipt = crate::hybrid_verify::check_play_providers(&stage, &dex)
        .unwrap()
        .unwrap();
    assert_eq!(receipt.module_components, Some(digest));

    let check_apk = |receipt: &KotlinAarsReceipt, components| {
        verify_components_and_services(
            &dex,
            Some(EMPTY_MODULES),
            None,
            None,
            Some(components),
            &BTreeMap::new(),
            None,
            Some(receipt),
        )
    };
    check_apk(&receipt, digest).unwrap();
    receipt.module_components = None;
    check_apk(&receipt, digest).unwrap();
    assert!(check_apk(&receipt, [0; 32])
        .unwrap_err()
        .contains("provider DEX"));
}

#[test]
fn play_checks_kotlin_services_alongside_the_module_marker() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir_all(dir.join("assets")).unwrap();
    fs::create_dir_all(dir.join("META-INF/services")).unwrap();
    let descriptor = dir.join("META-INF/services/sdk.Probe");
    fs::write(&descriptor, "sdk.Provider\n").unwrap();
    fs::write(
        dir.join(RECEIPT_ASSET),
        br#"{"service_order":"module-first","services":{"sdk.Probe":["sdk.Provider"]}}"#,
    )
    .unwrap();
    let mut dex = std::collections::HashSet::from(["sdk.Probe".into(), "sdk.Provider".into()]);
    let check = |classes: &std::collections::HashSet<String>| {
        crate::hybrid_verify::check_play_providers(dir, classes)
    };
    check(&dex).unwrap();
    dex.insert("exact.app.JniBridge".into());
    assert!(check(&dex).unwrap_err().contains("ExactAppEntry"));
    dex.insert("ExactAppEntry".into());
    check(&dex).unwrap();
    let missing_order = br#"{"services":{"sdk.Probe":["sdk.Provider"]}}"#;
    fs::write(dir.join(RECEIPT_ASSET), missing_order).unwrap();
    for result in [check(&dex), parse_receipt(Some(missing_order), None, &dex)] {
        assert!(result
            .unwrap_err()
            .contains("Rebuild the APK with this version"));
    }

    let modules = EMPTY_MODULES;
    fs::write(dir.join("assets/ExactModules.json"), modules).unwrap();
    let services = BTreeMap::from([(
        "sdk.Probe".into(),
        vec!["sdk.Zed".into(), "sdk.First".into()],
    )]);
    let marker = crate::native_views::release_class(modules, None, None, None, &services, None);
    dex.extend(["sdk.Zed".into(), "sdk.First".into()]);
    fs::write(
        &descriptor,
        "# module\n sdk.Zed # first\n\nsdk.First\nsdk.Zed\n",
    )
    .unwrap();
    let deps = dir.join("deps");
    fs::create_dir(&deps).unwrap();
    fs::write(
        deps.join("sdk.Probe"),
        "sdk.First\n# library\n\nsdk.Provider # new\n",
    )
    .unwrap();
    let mut dep = mk_dep("g:a:1", dir);
    dep.services_dir = Some(deps.display().to_string());
    let mut receipt = KotlinAarsReceipt::default();
    merge_services(&[dep], dir, dir, &mut receipt, &mut String::new()).unwrap();
    assert_eq!(receipt.service_order, Some(ServiceOrder::ModuleFirst));
    fs::write(
        dir.join(RECEIPT_ASSET),
        serde_json::to_vec(&receipt).unwrap(),
    )
    .unwrap();
    assert_eq!(
        fs::read_to_string(&descriptor).unwrap(),
        "sdk.Zed\nsdk.First\nsdk.Provider\n"
    );
    assert!(check(&dex).unwrap_err().contains("provider DEX"));
    dex.insert(format!("exact.android.app.{marker}"));
    check(&dex).unwrap();
    dex.remove("sdk.Provider");
    assert!(check(&dex).unwrap_err().contains("sdk.Provider"));
    dex.insert("sdk.Provider".into());
    fs::write(&descriptor, "sdk.Other\n").unwrap();
    assert!(check(&dex).is_err());
}

#[test]
fn apk_checks_the_module_marker_before_kotlin_components_and_providers() {
    let original = [1; 32];
    let merged = [2; 32];
    let providers = |names: &[&str]| {
        BTreeMap::from([(
            "sdk.Probe".into(),
            names.iter().map(|s| s.to_string()).collect(),
        )])
    };
    let module = providers(&["sdk.Module"]);
    let services = providers(&["sdk.Module", "sdk.Kotlin"]);
    let marker = |components| {
        let name = crate::native_views::release_class(
            EMPTY_MODULES,
            None,
            None,
            Some(components),
            &module,
            None,
        );
        format!("exact.android.app.{name}")
    };
    let check = |receipt: &KotlinAarsReceipt, components, marker: Option<String>| {
        let mut dex = std::collections::HashSet::from([
            "ExactAppEntry".into(),
            "sdk.Probe".into(),
            "sdk.Module".into(),
            "sdk.Kotlin".into(),
        ]);
        dex.extend(marker);
        verify_components_and_services(
            &dex,
            Some(EMPTY_MODULES),
            None,
            None,
            Some(components),
            &services,
            None,
            Some(receipt),
        )
    };
    let mut receipt = KotlinAarsReceipt {
        components: Some(hex(&merged)),
        module_components: Some(original),
        services: providers(&["sdk.Kotlin"]),
        service_order: Some(ServiceOrder::ModuleFirst),
        ..Default::default()
    };
    check(&receipt, merged, Some(marker(original))).unwrap();
    for wrong in [Some(marker(merged)), None] {
        assert!(check(&receipt, merged, wrong)
            .unwrap_err()
            .contains("provider DEX"));
    }
    receipt.components = None;
    check(&receipt, original, Some(marker(original))).unwrap();
    receipt.module_components = Some(merged);
    assert!(check(&receipt, original, Some(marker(original)))
        .unwrap_err()
        .contains("module components"));
}

#[test]
fn seeded_a_kotlin_library_has_its_native_code_for_every_chosen_abi() {
    let temp = tempfile::tempdir().unwrap();
    let library = temp.path().join("libkit.so");
    std::fs::write(&library, b"arm").unwrap();
    let merge = |folders: &[&str], abis: &str| {
        let mut dep = mk_dep("com.example:kit:1.0", temp.path());
        let libs = vec![library.display().to_string()];
        dep.jni_libs = folders
            .iter()
            .map(|abi| (abi.to_string(), libs.clone()))
            .collect();
        merge_jni(&[dep], temp.path(), abis, &mut Default::default())
    };
    for (folders, abis, missing) in [
        (&["arm64-v8a"][..], "arm64-v8a,armeabi-v7a", "armeabi-v7a"),
        (&["armeabi-v7a"], "armeabi-v7a, arm64-v8a", "arm64-v8a"),
    ] {
        let refusal = merge(folders, abis).unwrap_err();
        let reason = format!("com.example:kit:1.0 has no libkit.so for {missing}");
        assert!(refusal.contains(&reason), "{refusal}");
    }
    assert!(!temp.path().join("lib").exists());
    merge(&["armeabi-v7a", "x86"], "armeabi-v7a").unwrap();
    assert!(temp.path().join("lib/armeabi-v7a/libkit.so").is_file());
}

#[test]
fn kotlin_consumer_rules_reach_r8_only_in_library_scope() {
    let tmp = tempfile::tempdir().unwrap();
    let work = tmp.path();
    let manifest = work.join("AndroidManifest.xml");
    fs::write(&manifest, STD_BASE_MANIFEST).unwrap();
    let jar = work.join("dep-00-classes.jar");
    let pg = work.join("proguard.txt");
    let stage = work.join("stage");
    let deps = serde_json::json!({"artifacts": [{
        "coordinate": "g:a:1", "group": "g", "artifact": "a", "version": "1",
        "packaging": "aar", "jars": [jar], "proguard_files": [pg]
    }]});
    fs::write(work.join("kotlin-deps.json"), deps.to_string()).unwrap();
    let merge = || {
        merge_kotlin_aars(&MergeArgs {
            app_dir: None,
            kotlin_work: work,
            nv_src: &work.join("nv"),
            stage: &stage,
            base_manifest: &manifest,
            package: "dev.exact.demo",
            api_level: 29,
            abis: "arm64-v8a",
            lib_secrets: false,
            lib_bg: false,
            kotlin_stdlib: &work.join("stdlib.jar"),
        })
    };
    let rules = "META-INF/proguard/sdk.pro";
    let write = |rule: &[u8]| {
        fs::write(
            &jar,
            build_stored_zip(&[("sdk/Api.class", vec![1]), (rules, rule.to_vec())]),
        )
        .unwrap()
    };
    write(b"-keep class **");
    let err = merge().unwrap_err();
    assert!(
        err.contains("g:a:1!/proguard.txt") && !err.contains("Traceback"),
        "{err}"
    );
    fs::write(&pg, "# sdk\n-dontobfuscate").unwrap();
    let err = merge().unwrap_err();
    assert!(
        err.contains("g:a:1!/proguard.txt:2:") && err.contains("-dontobfuscate"),
        "{err}"
    );
    fs::write(&pg, "-dontwarn **").unwrap();
    write(b"\n-dontshrink");
    let err = merge().unwrap_err();
    assert!(
        err.contains("g:a:1!/classes.jar!/META-INF/proguard/sdk.pro:2:"),
        "{err}"
    );
    write(b"-keep class **");
    merge().unwrap();
    merge().unwrap();
    let list = |name| fs::read_to_string(stage.join("kotlin-aars").join(name)).unwrap();
    let pg = list("proguard.list")
        .lines()
        .map(|p| fs::read_to_string(p).unwrap())
        .collect::<String>();
    assert!(
        pg.contains("-keep class sdk.Api")
            && pg.contains("-dontwarn sdk.Api")
            && !pg.contains("**"),
        "{pg}"
    );
    let bytes = fs::read(list("r8-jars.list").trim()).unwrap();
    let entries = verify::library_entries(&bytes).unwrap();
    assert!(entries.contains_key("sdk/Api.class"));
    assert!(!entries.contains_key(rules));
    fs::write(
        work.join("app.jar"),
        build_stored_zip(&[
            ("app/Callback.class", b"Lsdk/Anno;".to_vec()),
            ("app/Unused.class", vec![1]),
        ]),
    )
    .unwrap();
    write(b"-keep class **\n-if @sdk.Anno class **\n-keep class <1>");
    merge().unwrap();
    let rules = list("consumer.pro");
    assert!(
        rules.contains("-keep class app.Callback") && !rules.contains("app.Unused"),
        "{rules}"
    );
    for (file, entry) in [
        ("exact-types.jar", "app/Record.CLASS"),
        ("exact-app.jar", "app/Bridge.class"),
        ("dep-01-exact-packages.jar", "app/Package.class"),
    ] {
        fs::write(
            work.join(file),
            build_stored_zip(&[(entry, b"Lsdk/Anno;".to_vec())]),
        )
        .unwrap();
    }
    fs::write(
        work.join("dep-02-runtime.jar"),
        build_stored_zip(&[
            ("runtime/Plugin.CLASS", vec![1]),
            ("META-INF/proguard/legacy.pro", b"-dontshrink".to_vec()),
            (
                "META-INF/com.android.tools/r8-from-1.0/rules.pro",
                b"-keep class **".to_vec(),
            ),
        ]),
    )
    .unwrap();
    write(
        b"-keepclassmembers interface * { @sdk.http.* <methods>; }\n\
            -keep @sdk.Anno class !app.Package\n\
            -keep class app.Package\n\
            -keep class !app.Callback, **",
    );
    merge().unwrap();
    let rules = list("consumer.pro");
    let expected = [
        "-keepclassmembers interface sdk.Api { @sdk.http.* <methods>; }",
        "-keep @sdk.Anno class app.Bridge,app.Callback,app.Record",
        "-keep class sdk.Api",
        "-keep class app.Package",
        "-keep class runtime.Plugin",
    ];
    assert!(
        expected
            .iter()
            .all(|line| rules.lines().any(|r| r == *line)),
        "{rules}"
    );
    assert!(!rules.contains("app.Unused"), "{rules}");
}

#[test]
fn stripping_metadata_preserves_classless_resources() {
    let tmp = tempfile::tempdir().unwrap();
    let jar = tmp.path().join("sdk.jar");
    fs::write(
        &jar,
        build_stored_zip(&[
            ("sdk.properties", b"id=sdk".to_vec()),
            ("META-INF/services/sdk.Api", b"sdk.Provider".to_vec()),
        ]),
    )
    .unwrap();
    let filtered = deduplicate_jar(&jar, 0, tmp.path(), &mut BTreeSet::new())
        .unwrap()
        .unwrap();
    let bytes = fs::read(filtered).unwrap();
    let entries = verify::library_entries(&bytes).unwrap();
    assert_eq!(entries.len(), 1);
    assert!(entries.contains_key("sdk.properties"));
}

#[test]
fn kotlin_merge_receives_the_release_shrinker() {
    let build = include_str!("../../../hybrid/build.sh");
    let invocation = build
        .split_once("host_tool exact-android-tool merge-kotlin-aars")
        .unwrap()
        .0;
    assert!(invocation
        .rsplit_once("fi\n")
        .unwrap()
        .1
        .contains(r#"R8_JAR="$r8_jar""#));
    assert!(!build.contains("$app_code_work/kotlin/proguard"));
}

#[test]
fn combine_refuses_different_classes_in_two_libraries() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path();
    let folders = [PathBuf::from("deck"), PathBuf::from("hand")];
    let write = |folder: &Path, value: u8| {
        let root = work.join(folder);
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("app.jar"),
            build_stored_zip(&[("util/Helper.class", vec![value])]),
        )
        .unwrap();
    };
    for folder in &folders {
        write(folder, 31);
    }
    let combine_pair = || combine(work, Path::new("both"), &folders);
    combine_pair().unwrap();
    write(&folders[1], 42);
    let why = combine_pair().unwrap_err();
    for name in ["deck", "hand", "util/Helper.class"] {
        assert!(why.contains(name), "{why}");
    }
}

#[test]
fn root_manifest_or_libraries_justify_a_receipt() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let bytes = serde_json::to_vec(&KotlinAarsReceipt {
        author_cleartext: true,
        ..Default::default()
    })
    .unwrap();
    let dex = Default::default();
    let read = || parse_receipt(Some(&bytes), Some(app), &dex);
    assert!(read().unwrap_err().contains("P9"));
    for (name, text) in [
        ("AndroidManifest.xml", "<manifest/>"),
        (
            "app.json",
            r#"{"code":{"kotlin":{"dependencies":["dev.test:a:1"]}}}"#,
        ),
    ] {
        let file = app.join(name);
        fs::write(&file, text).unwrap();
        assert!(read().unwrap().is_some());
        for check in [crate::check_contract_app, crate::check_plain_app] {
            assert!(check(app).unwrap_err().contains(name));
        }
        fs::remove_file(file).unwrap();
    }
}
