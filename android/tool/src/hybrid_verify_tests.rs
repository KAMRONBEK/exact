//! Hostless unit and W1 seeded failure tests for `hybrid_verify` (`LLP 1224.000` D3).

use crate::game::check_platform_needed;
pub(crate) use crate::hybrid_fixture::{build_zip, compile_android_plan_bytes, minimal_plan_bytes};
use crate::hybrid_verify::{
    check_cleartext, check_vulkan, no_naga_symbols, no_wgsl_payload, resolve_expectations,
    verify_hybrid_with, HybridExpectation, HybridTools, HybridVerifyOptions,
};
use crate::native_views::library::is_library;
use crate::tests::elf;
use crate::world_table::WorldPackage;
use crate::{Result, PAGE, TARGET_SDK};
use std::path::Path;

const BACKUP_FILES: [&str; 2] = ["res/xml/exact_backup.xml", "res/xml/exact_extraction.xml"];

pub(crate) struct MockTools {
    backup: [String; 2],
    pub(crate) languages: Option<String>,
    pub(crate) badge: String,
    pub(crate) tree: String,
    pub(crate) android_needed: String,
    pub(crate) android_exports: String,
    /// What the library of a module in Rust needs, and what it exports.
    pub(crate) module: [String; 2],
    pub(crate) surface_needed: String,
    pub(crate) android_dynamic_symbols: Option<String>,
    pub(crate) android_symbols: String,
    pub(crate) surface_symbols: String,
    inspections: std::cell::Cell<usize>,
    pub(crate) inspect_err: Option<String>,
    pub(crate) shader_err: Option<String>,
}

/// The row by which a store offers an app only to devices with Vulkan 1.1.
pub(crate) const VULKAN: &str = "      E: uses-feature (line=2)
        A: http://schemas.android.com/apk/res/android:name(0x01010003)=\"android.hardware.vulkan.version\" (Raw: \"android.hardware.vulkan.version\")
        A: http://schemas.android.com/apk/res/android:required(0x0101028e)=true
        A: http://schemas.android.com/apk/res/android:version(0x01010519)=0x00401000
";

impl MockTools {
    pub(crate) fn plain(package: &str, cleartext: bool) -> Self {
        Self::new(package, 29, cleartext, false)
    }

    pub(crate) fn with_android_exports(mut self, exports: &str) -> Self {
        self.android_exports = exports.into();
        self
    }

    pub(crate) fn world(package: &str, cleartext: bool) -> Self {
        let mut tools = Self::new(package, 33, cleartext, false);
        let application = "      E: application ";
        let vulkan = format!("{VULKAN}{application}");
        tools.tree = tools.tree.replacen(application, &vulkan, 1);
        tools
    }

    fn new(package: &str, min_sdk: u32, cleartext: bool, debuggable: bool) -> Self {
        let mut badge = format!(
            "package: name='{package}' versionCode='1'\nminSdkVersion:'{min_sdk}'\ntargetSdkVersion:'{TARGET_SDK}'\nlaunchable-activity: name='exact.android.ExactActivity'\n"
        );
        if debuggable {
            badge.push_str("application-debuggable\n");
        }
        let clear = if cleartext {
            "        A: http://schemas.android.com/apk/res/android:usesCleartextTraffic(0x010104ec)=true\n"
        } else {
            ""
        };
        let tree = format!(
            "N: android=http://schemas.android.com/apk/res/android (line=1)\n  E: manifest (line=1)\n      E: application (line=2)\n        A: http://schemas.android.com/apk/res/android:extractNativeLibs(0x010104ea)=false\n{clear}"
        );
        Self {
            backup: Default::default(),
            languages: None,
            badge,
            tree,
            android_needed: " 0x0000000000000001 (NEEDED) Shared library: [libc.so]\n 0x0000000000000001 (NEEDED) Shared library: [libm.so]\n".into(),
            android_exports: "Java_exact_android_Native_sessionCreate T 00001000 00000010\n".into(),
            module: Default::default(),
            surface_needed: " 0x0000000000000001 (NEEDED) Shared library: [libandroid.so]\n 0x0000000000000001 (NEEDED) Shared library: [libdl.so]\n 0x0000000000000001 (NEEDED) Shared library: [libc.so]\n".into(),
            android_dynamic_symbols: None,
            android_symbols: "0000000000001000 T Java_exact_android_Native_sessionCreate\n".into(),
            surface_symbols: "0000000000001000 T JNI_OnLoad\n0000000000002000 t exact_game_core::development::delivery\n0000000000002100 t exact_game_core::development::reserved\n".into(),
            inspections: Default::default(),
            inspect_err: None,
            shader_err: None,
        }
    }
}

impl HybridTools for MockTools {
    fn inspect(&self) -> Result<(String, String)> {
        self.inspections.set(self.inspections.get() + 1);
        if let Some(err) = &self.inspect_err {
            return Err(err.clone());
        }
        Ok((self.badge.clone(), self.tree.clone()))
    }

    fn resource_table(&self) -> Result<String> {
        Ok("    resource 0x7f010000 xml/exact_locales
      () (file) res/xml/exact_locales.xml type=XML
    resource 0x7f010001 xml/automotive_app_desc
      () (file) res/xml/automotive_app_desc.xml type=XML
    resource 0x7f010002 xml/exact_backup
      () (file) res/xml/exact_backup.xml type=XML
    resource 0x7f010003 xml/exact_extraction
      () (file) res/xml/exact_extraction.xml type=XML
"
        .into())
    }

    fn compiled_xml(&self, file: &str) -> Result<String> {
        if let Some(i) = BACKUP_FILES.iter().position(|f| *f == file) {
            return Ok(self.backup[i].clone());
        }
        if file == crate::activity::LOCALES {
            if let Some(xml) = &self.languages {
                return Ok(xml.clone());
            }
        }
        if file == crate::native_views::car::FILE {
            return Ok(r#"E: automotiveApp (line=1)
    E: uses (line=1)
      A: name="notification" (Raw: "notification")
"#
            .into());
        }
        Err(format!("no test reads {file}"))
    }

    fn needed(&self, entry_name: &str, _library: &[u8]) -> Result<String> {
        if entry_name.contains("surface") {
            Ok(self.surface_needed.clone())
        } else if is_library(entry_name) {
            Ok(self.module[0].clone())
        } else {
            Ok(self.android_needed.clone())
        }
    }

    fn exported(&self, entry_name: &str, _library: &[u8]) -> Result<String> {
        Ok(if is_library(entry_name) {
            self.module[1].clone()
        } else {
            self.android_exports.clone()
        })
    }

    fn dynamic_symbols(&self, _entry_name: &str, _library: &[u8]) -> Result<String> {
        Ok(self
            .android_dynamic_symbols
            .clone()
            .unwrap_or_else(|| self.android_symbols.clone()))
    }

    fn unstripped_symbols(&self, label: &str, _path: &Path) -> Result<String> {
        if label.contains("surface") {
            Ok(self.surface_symbols.clone())
        } else {
            Ok(self.android_symbols.clone())
        }
    }

    fn verify_shader_bundle(
        &self,
        _world: &WorldPackage,
        _entry_name: &str,
        _bytes: &[u8],
        _assets: Option<(&str, &[u8])>,
    ) -> Result<()> {
        if let Some(err) = &self.shader_err {
            return Err(err.clone());
        }
        Ok(())
    }
}

const PLANT_ASSETS: &[u8] = b"EXASBND1\x01data";

fn plant_life_expectation() -> HybridExpectation {
    resolve_expectations(&HybridVerifyOptions {
        world_override: Some(Some("plant-life".into())),
        package_override: Some("org.exact3.plant_life".into()),
        ..Default::default()
    })
    .unwrap()
}

pub(crate) fn minimal_dex(class_descriptor: &str) -> Vec<u8> {
    let mut dex = vec![0u8; 256];
    dex[..8].copy_from_slice(b"dex\n039\0");
    // Declared file_size, header_size (0x70), and little-endian tag.
    dex[0x20..0x24].copy_from_slice(&256u32.to_le_bytes());
    dex[0x24..0x28].copy_from_slice(&0x70u32.to_le_bytes());
    dex[0x28..0x2c].copy_from_slice(&0x1234_5678u32.to_le_bytes());
    // string_ids: 1 entry at 0x70
    dex[0x38..0x3c].copy_from_slice(&1u32.to_le_bytes());
    dex[0x3c..0x40].copy_from_slice(&0x70u32.to_le_bytes());
    // type_ids: 1 entry at 0x74 pointing to string 0
    dex[0x40..0x44].copy_from_slice(&1u32.to_le_bytes());
    dex[0x44..0x48].copy_from_slice(&0x74u32.to_le_bytes());
    // class_defs: 1 entry at 0x80 (32 bytes) with class_idx = 0
    dex[0x60..0x64].copy_from_slice(&1u32.to_le_bytes());
    dex[0x64..0x68].copy_from_slice(&0x80u32.to_le_bytes());
    // string_data at 0xa0
    dex[0x70..0x74].copy_from_slice(&0xa0u32.to_le_bytes());
    dex[0x74..0x78].copy_from_slice(&0u32.to_le_bytes());
    let mut at = 0xa0;
    dex[at] = class_descriptor.len() as u8;
    at += 1;
    dex[at..at + class_descriptor.len()].copy_from_slice(class_descriptor.as_bytes());
    dex[at + class_descriptor.len()] = 0;
    dex
}

pub(crate) fn valid_shader_bundle() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"EXGSKEY1");
    out.extend_from_slice(&1u32.to_le_bytes()); // 1 row
    out.extend_from_slice(&4u32.to_le_bytes()); // name len
    out.extend_from_slice(b"main");
    out.extend_from_slice(&0u32.to_le_bytes()); // 0 extra words
    out.extend_from_slice(&[0u8; 40]); // 40-byte key digest/meta
    out.extend_from_slice(b"EXVKMNF1");
    out.extend_from_slice(&3u64.to_le_bytes()); // abi len
    out.extend_from_slice(b"vk1");
    out.extend_from_slice(&1u64.to_le_bytes()); // 1 entry
    out.extend_from_slice(&0x0723_0203u32.to_le_bytes()); // payload
    out
}

#[test]
fn car_messaging_matches_dex_without_a_module() {
    let exp = HybridExpectation {
        manifest: None,
        package: "com.exact.hello".into(),
        world: None,
        surfaces: false,
        min_sdk: 29,
        allow_cleartext: false,
    };
    let verify = |declared: bool, class| {
        let mut tools = MockTools::plain(&exp.package, false);
        let dex = minimal_dex(class);
        let so = elf(PAGE);
        let mut entries = vec![
            ("AndroidManifest.xml", b"manifest".as_slice(), 0),
            ("resources.arsc", b"res", 0),
            ("classes.dex", &dex, 0),
            ("assets/app.plan", minimal_plan_bytes(), 0),
            ("lib/arm64-v8a/libexact_android.so", &so, 0),
        ];
        if declared {
            tools.tree.push_str(r#"          E: service (line=26)
            A: http://schemas.android.com/apk/res/android:name(0x01010003)="dev.exact.car.CarMessagingService" (Raw: "dev.exact.car.CarMessagingService")
            A: http://schemas.android.com/apk/res/android:exported(0x01010010)=true
              E: intent-filter (line=26)
                  E: action (line=26)
                    A: http://schemas.android.com/apk/res/android:name(0x01010003)="androidx.car.app.messaging.action.HANDLE_CAR_MESSAGING" (Raw: "androidx.car.app.messaging.action.HANDLE_CAR_MESSAGING")
          E: meta-data (line=26)
            A: http://schemas.android.com/apk/res/android:name(0x01010003)="com.google.android.gms.car.application" (Raw: "com.google.android.gms.car.application")
            A: http://schemas.android.com/apk/res/android:resource(0x01010025)=@0x7f010001
"#);
            entries.push((crate::native_views::car::FILE, b"xml", 0));
        }
        verify_hybrid_with(
            &build_zip(&entries, true),
            &HybridVerifyOptions::default(),
            &exp,
            &tools,
        )
    };
    let service = "Ldev/exact/car/CarMessagingService;";
    verify(true, service).unwrap();
    for result in [
        verify(true, "Lexact/android/ExactActivity;"),
        verify(false, service),
    ] {
        let error = result.unwrap_err();
        assert!(
            error.contains("messaging service must match the DEX"),
            "{error}"
        );
    }
}

#[test]
fn hybrid_verify_accepts_plain_and_asset_backed_world_apks() {
    let so = elf(PAGE);
    let opts = HybridVerifyOptions {
        unstripped_android: Some("android.so".into()),
        ..Default::default()
    };
    let exp = HybridExpectation {
        manifest: None,
        package: "com.exact.hello".into(),
        world: None,
        surfaces: false,
        min_sdk: 29,
        allow_cleartext: false,
    };
    let tools = MockTools::plain(&exp.package, false);
    let verify_as = |opts: &_, descriptor, plan: &[u8]| {
        let apk = build_zip(
            &[
                ("AndroidManifest.xml", b"manifest", 0),
                ("resources.arsc", b"res", 0),
                ("classes.dex", &minimal_dex(descriptor), 0),
                ("assets/app.plan", plan, 0),
                ("lib/arm64-v8a/libexact_android.so", &so, 0),
            ],
            true,
        );
        verify_hybrid_with(&apk, opts, &exp, &tools)
    };
    let verify = |descriptor, plan: &[u8]| verify_as(&opts, descriptor, plan);
    // Only a development host has features that its plan does not use.
    let mut development = opts.clone();
    development.all_features = true;
    for (unused, name) in [
        ("Lexact/android/HapticNative;", "HapticNative"),
        ("Lexact/android/SceneOverflowIndex;", "SceneOverflowIndex"),
    ] {
        let refused = verify(unused, minimal_plan_bytes()).unwrap_err();
        assert!(refused.contains(name), "{refused}");
        verify_as(&development, unused, minimal_plan_bytes()).unwrap();
    }
    let overflow = "Lexact/android/SceneOverflowIndex$Child;";
    assert!(verify(overflow, minimal_plan_bytes())
        .unwrap_err()
        .contains("SceneOverflowIndex"));
    let cards = r#"component App:
  view:
    scroll overflow-x="auto" overflow-y="hidden":
      row gap=12:
        for label in ["One", "Two", "Three", "Four"] key=label:
          column width=240 height=100 flex-shrink=0:
            text label
"#;
    let list = r#"component App:
  view:
    list listStyle="none":
      for label in ["One", "Two"] key=label:
        text label
"#;
    let reveal = include_str!("../../../engine/core-engine/tests/fixtures/nested-reveal.contract");
    for source in [cards, list, reveal] {
        let plan = compile_android_plan_bytes(source);
        let missing = verify("Lexact/android/ExactActivity;", &plan).unwrap_err();
        assert!(missing.contains("SceneOverflowIndex"), "{missing}");
        verify("Lexact/android/SceneOverflowIndex;", &plan).unwrap();
    }
    let sizes = verify("Lexact/android/ExactActivity;", minimal_plan_bytes()).unwrap();
    assert_eq!(sizes.surface_library, 0);
    assert_eq!(sizes.shaders, 0);
    assert_eq!(sizes.android_library, so.len() as u64);

    let dex_world = minimal_dex("Ldev/exact/shell/ExactWorldSurface;");
    let bundle = valid_shader_bundle();
    let arm = arm_elf32();
    let package = |surface: &[u8]| {
        build_zip(
            &[
                ("AndroidManifest.xml", b"manifest", 0),
                ("resources.arsc", b"res", 0),
                ("classes.dex", &dex_world, 0),
                ("assets/app.plan", minimal_plan_bytes(), 0),
                ("assets/world.name", b"plant-life", 0),
                ("assets/plant-life.shaders", &bundle, 0),
                ("assets/plant-life.assets", PLANT_ASSETS, 0),
                ("lib/arm64-v8a/libexact_android.so", &so, 0),
                ("lib/arm64-v8a/libexact_surface.so", &so, 0),
                ("lib/armeabi-v7a/libexact_android.so", &arm, 0),
                ("lib/armeabi-v7a/libexact_surface.so", surface, 0),
            ],
            true,
        )
    };
    let world_apk = package(&arm);
    let opts_world = HybridVerifyOptions {
        unstripped_android: Some("android.so".into()),
        unstripped_surface: Some("surface.so".into()),
        ..Default::default()
    };
    let exp_world = plant_life_expectation();
    let tools = MockTools::world("org.exact3.plant_life", false);
    let wrong = verify_hybrid_with(&package(&so), &opts_world, &exp_world, &tools).unwrap_err();
    assert!(wrong.contains("ELF32 ARM"), "{wrong}");
    let sizes_w = verify_hybrid_with(&world_apk, &opts_world, &exp_world, &tools)
        .expect("Plant Life with both Arm ABIs");
    let library_bytes = (so.len() + arm.len()) as u64;
    assert_eq!(sizes_w.android_library, library_bytes);
    assert_eq!(sizes_w.surface_library, library_bytes);
    assert_eq!(sizes_w.shaders, (bundle.len() + PLANT_ASSETS.len()) as u64);

    let mut silent = MockTools::world("org.exact3.plant_life", false);
    silent.tree = silent.tree.replace(VULKAN, "");
    let why = verify_hybrid_with(&world_apk, &opts_world, &exp_world, &silent).unwrap_err();
    assert!(
        why.contains("one uses-feature row for android.hardware.vulkan.version"),
        "{why}"
    );
}

#[test]
fn an_app_that_draws_with_vulkan_says_whether_it_needs_it() {
    let tree = MockTools::world("org.example.fog", false).tree;
    let optional = tree.replace("required(0x0101028e)=true", "required(0x0101028e)=false");
    check_vulkan(&tree, true).unwrap();
    check_vulkan(&optional, false).unwrap();
    let camera = VULKAN.replace("vulkan.version", "camera");
    check_vulkan(&tree.replace(VULKAN, &format!("{camera}{VULKAN}")), true).unwrap();
    for (tree, required) in [
        (tree.clone(), false),
        (optional, true),
        (tree.replace("0x00401000", "0x00400003"), true),
        (tree.replace(VULKAN, ""), true),
        (tree.replace(VULKAN, &VULKAN.repeat(2)), true),
    ] {
        let why = check_vulkan(&tree, required).unwrap_err();
        assert!(
            why.contains(&format!("android:required=\"{required}\"")),
            "{why}"
        );
    }
}

#[test]
fn hybrid_verify_package_override_preserves_the_declared_world_and_minimum() {
    let dir = tempfile::tempdir().unwrap();
    let mut manifest = serde_json::json!({
        "app": {"id":"org.exact3.plant-life", "name":"Plant Life"},
        "worlds": {"world":"exact-game-plant-life"}
    });
    let resolve = |json: &serde_json::Value, package_override| {
        std::fs::write(dir.path().join("app.json"), json.to_string()).unwrap();
        resolve_expectations(&HybridVerifyOptions {
            app_dir: Some(dir.path().to_owned()),
            package_override,
            ..Default::default()
        })
    };
    let exp = resolve(&manifest, None).unwrap();
    assert_eq!(exp.package, "org.exact3.plant_life");
    assert_eq!(exp.world.as_ref().unwrap().spec.stem, "plant-life");
    assert_eq!(exp.min_sdk, 33);

    manifest["host"]["android"]["applicationId"] = "org.example.play_app".into();
    let store = resolve(&manifest, None).unwrap();
    assert_eq!(store.package, "org.example.play_app");
    assert_eq!(store.world, exp.world);

    // Explicit --package overrides package only, preserving app.json world detection.
    let exp_override = resolve(&manifest, Some("com.custom.plant-demo".into())).unwrap();
    assert_eq!(exp_override.package, "com.custom.plant_demo");
    assert_eq!(exp_override.world, exp.world);

    manifest["host"]["android"]["minSdkVersion"] = 29.into();
    assert!(resolve(&manifest, None).unwrap_err().contains("30"));
    for api in [30, 33, 34] {
        manifest["host"]["android"]["minSdkVersion"] = api.into();
        assert_eq!(resolve(&manifest, None).unwrap().min_sdk, api);
    }
    manifest["host"]["android"]["minSdkVersion"] = 30.into();
    manifest.as_object_mut().unwrap().remove("worlds");
    let plain = resolve(&manifest, Some("org.example.override".into())).unwrap();
    assert_eq!(plain.min_sdk, 30);
    for bad in ["28", "37", "30.5", "null", "true", r#""30""#] {
        manifest["host"]["android"]["minSdkVersion"] = serde_json::from_str(bad).unwrap();
        assert!(resolve(&manifest, None)
            .unwrap_err()
            .contains("host.android.minSdkVersion"));
    }

    for (bad, remedy) in [
        (
            serde_json::json!({"id":"org.bad"}),
            "host.android.applicationId",
        ),
        (
            serde_json::json!({"applicationId":"org.bad-id"}),
            "/host/android/applicationId",
        ),
    ] {
        manifest["host"]["android"] = bad;
        assert!(resolve(&manifest, None).unwrap_err().contains(remedy));
    }
}

#[test]
fn seeded_hybrid_verify_refuses_every_packaging_p9_and_release_violation() {
    let so = elf(PAGE);
    let bad_align_so = elf(4096);
    let mut wgsl_so = elf(PAGE);
    wgsl_so.extend_from_slice(b"@vertex fn vs_main() {}");
    let dex_plain = minimal_dex("Lexact/android/ExactActivity;");
    let dex_world = minimal_dex("Ldev/exact/shell/ExactWorldSurface;");
    let bundle = valid_shader_bundle();

    let plain_exp = HybridExpectation {
        manifest: None,
        package: "com.exact.hello".into(),
        world: None,
        surfaces: false,
        min_sdk: 29,
        allow_cleartext: false,
    };
    let world_exp = plant_life_expectation();

    // 1. Compressed .so (method 8) refused.
    let compressed = build_zip(
        &[
            ("AndroidManifest.xml", b"manifest", 0),
            ("resources.arsc", b"res", 0),
            ("classes.dex", &dex_plain, 0),
            ("assets/app.plan", minimal_plan_bytes(), 0),
            ("lib/arm64-v8a/libexact_android.so", &so, 8),
        ],
        true,
    );
    assert!(verify_hybrid_with(
        &compressed,
        &HybridVerifyOptions::default(),
        &plain_exp,
        &MockTools::plain("com.exact.hello", false)
    )
    .is_err());

    // 2. 4 KiB PT_LOAD alignment refused.
    let unaligned = build_zip(
        &[
            ("AndroidManifest.xml", b"manifest", 0),
            ("resources.arsc", b"res", 0),
            ("classes.dex", &dex_plain, 0),
            ("assets/app.plan", minimal_plan_bytes(), 0),
            ("lib/arm64-v8a/libexact_android.so", &bad_align_so, 0),
        ],
        true,
    );
    assert!(verify_hybrid_with(
        &unaligned,
        &HybridVerifyOptions::default(),
        &plain_exp,
        &MockTools::plain("com.exact.hello", false)
    )
    .is_err());

    // 3. Leaked libexact_surface.so in non-world APK refused (P9).
    let leaked_so = build_zip(
        &[
            ("AndroidManifest.xml", b"manifest", 0),
            ("resources.arsc", b"res", 0),
            ("classes.dex", &dex_plain, 0),
            ("assets/app.plan", minimal_plan_bytes(), 0),
            ("lib/arm64-v8a/libexact_android.so", &so, 0),
            ("lib/arm64-v8a/libexact_surface.so", &so, 0),
        ],
        true,
    );
    assert!(verify_hybrid_with(
        &leaked_so,
        &HybridVerifyOptions::default(),
        &plain_exp,
        &MockTools::plain("com.exact.hello", false)
    )
    .is_err());

    // 4. Leaked ExactWorldSurface class in non-world DEX refused (P9).
    let leaked_dex = build_zip(
        &[
            ("AndroidManifest.xml", b"manifest", 0),
            ("resources.arsc", b"res", 0),
            ("classes.dex", &dex_world, 0),
            ("assets/app.plan", minimal_plan_bytes(), 0),
            ("lib/arm64-v8a/libexact_android.so", &so, 0),
        ],
        true,
    );
    assert!(verify_hybrid_with(
        &leaked_dex,
        &HybridVerifyOptions::default(),
        &plain_exp,
        &MockTools::plain("com.exact.hello", false)
    )
    .is_err());

    // 4b. Leaked ExactWorldGlyphs class in non-world DEX refused (P9).
    let dex_glyphs = minimal_dex("Ldev/exact/shell/ExactWorldGlyphs;");
    let leaked_glyphs_dex = build_zip(
        &[
            ("AndroidManifest.xml", b"manifest", 0),
            ("resources.arsc", b"res", 0),
            ("classes.dex", &dex_glyphs, 0),
            ("assets/app.plan", minimal_plan_bytes(), 0),
            ("lib/arm64-v8a/libexact_android.so", &so, 0),
        ],
        true,
    );
    assert!(verify_hybrid_with(
        &leaked_glyphs_dex,
        &HybridVerifyOptions::default(),
        &plain_exp,
        &MockTools::plain("com.exact.hello", false)
    )
    .is_err());

    // 5. Stripped WGSL payload in libexact_surface.so refused.
    let wgsl_apk = build_zip(
        &[
            ("AndroidManifest.xml", b"manifest", 0),
            ("resources.arsc", b"res", 0),
            ("classes.dex", &dex_world, 0),
            ("assets/app.plan", minimal_plan_bytes(), 0),
            ("assets/world.name", b"plant-life", 0),
            ("assets/plant-life.shaders", &bundle, 0),
            ("assets/plant-life.assets", PLANT_ASSETS, 0),
            ("lib/arm64-v8a/libexact_android.so", &so, 0),
            ("lib/arm64-v8a/libexact_surface.so", &wgsl_so, 0),
        ],
        true,
    );
    assert!(verify_hybrid_with(
        &wgsl_apk,
        &HybridVerifyOptions::default(),
        &world_exp,
        &MockTools::world("org.exact3.plant_life", false)
    )
    .is_err());
    assert!(no_wgsl_payload(&wgsl_so).is_err());

    // 5b. Compute-only raw WGSL markers in libexact_surface.so are refused (LLP 1232.002 D2).
    let mut compute_so = so.clone();
    compute_so.extend_from_slice(b"@compute fn kernel_main() {}");
    let err = no_wgsl_payload(&compute_so).unwrap_err();
    assert!(err.contains("@compute"), "{err}");

    let mut workgroup_so = so.clone();
    workgroup_so.extend_from_slice(b"@workgroup_size(64) fn k() {}");
    let err = no_wgsl_payload(&workgroup_so).unwrap_err();
    assert!(err.contains("@workgroup_size"), "{err}");

    // 6. Pre-strip naga::, 4naga (mangled), libnaga, and empty symbol tables refused.
    assert!(no_naga_symbols("000 T naga::front::wgsl::parse_str\n").is_err());
    assert!(no_naga_symbols("000 T _ZN4naga5front4wgsl9parse_str17h1234E\n").is_err());
    assert!(no_naga_symbols("000 T libnaga_entry\n").is_err());
    assert!(no_naga_symbols("").is_err());

    // 7. Non-platform NEEDED library refused.
    assert!(check_platform_needed(
        "libexact_android.so",
        "0x1 (NEEDED) Shared library: [libc++_shared.so]\n"
    )
    .is_err());

    // 8. Default cleartext traffic refused unless allow_cleartext is true.
    let clear_tools = MockTools::plain("com.exact.hello", true);
    let valid_plain = build_zip(
        &[
            ("AndroidManifest.xml", b"manifest", 0),
            ("resources.arsc", b"res", 0),
            ("classes.dex", &dex_plain, 0),
            ("assets/app.plan", minimal_plan_bytes(), 0),
            ("lib/arm64-v8a/libexact_android.so", &so, 0),
        ],
        true,
    );
    assert!(verify_hybrid_with(
        &valid_plain,
        &HybridVerifyOptions::default(),
        &plain_exp,
        &clear_tools
    )
    .is_err());
    let mut allow_exp = plain_exp.clone();
    allow_exp.allow_cleartext = true;
    assert!(verify_hybrid_with(
        &valid_plain,
        &HybridVerifyOptions::default(),
        &allow_exp,
        &clear_tools
    )
    .is_ok());
    assert!(check_cleartext(&clear_tools.tree, false).is_err());

    // 8b. The local-dev origin rewrite is refused in a release APK and admitted only with
    // allow_cleartext.
    let with_origin = build_zip(
        &[
            ("AndroidManifest.xml", b"manifest", 0),
            ("resources.arsc", b"res", 0),
            ("classes.dex", &dex_plain, 0),
            ("assets/app.plan", minimal_plan_bytes(), 0),
            (
                "assets/exact-origin.txt",
                b"https://notes.example\nhttp://127.0.0.1:8790\n",
                0,
            ),
            ("lib/arm64-v8a/libexact_android.so", &so, 0),
        ],
        true,
    );
    let plain_tools = MockTools::plain("com.exact.hello", false);
    let err = verify_hybrid_with(
        &with_origin,
        &HybridVerifyOptions::default(),
        &plain_exp,
        &plain_tools,
    )
    .unwrap_err();
    assert!(err.contains("exact-origin.txt"), "unexpected: {err}");
    assert!(verify_hybrid_with(
        &with_origin,
        &HybridVerifyOptions::default(),
        &allow_exp,
        &clear_tools
    )
    .is_ok());

    // 9. Corrupt cryptographic signature refused even behind valid ZIP signature block framing.
    let mut bad_sig_tools = MockTools::plain("com.exact.hello", false);
    bad_sig_tools.inspect_err = Some("apksigner verify failed: digest mismatch".into());
    assert!(verify_hybrid_with(
        &valid_plain,
        &HybridVerifyOptions::default(),
        &plain_exp,
        &bad_sig_tools
    )
    .is_err());

    // 10. Corrupt SPIR-V payload behind valid EXGSKEY1/EXVKMNF1 framing refused.
    let valid_world = build_zip(
        &[
            ("AndroidManifest.xml", b"manifest", 0),
            ("resources.arsc", b"res", 0),
            ("classes.dex", &dex_world, 0),
            ("assets/app.plan", minimal_plan_bytes(), 0),
            ("assets/world.name", b"plant-life", 0),
            ("assets/plant-life.shaders", &bundle, 0),
            ("assets/plant-life.assets", PLANT_ASSETS, 0),
            ("lib/arm64-v8a/libexact_android.so", &so, 0),
            ("lib/arm64-v8a/libexact_surface.so", &so, 0),
        ],
        true,
    );
    let mut bad_spv_tools = MockTools::world("org.exact3.plant_life", false);
    bad_spv_tools.shader_err = Some("spirv-val rejected corrupt module".into());
    let error = verify_hybrid_with(
        &valid_world,
        &HybridVerifyOptions::default(),
        &world_exp,
        &bad_spv_tools,
    )
    .unwrap_err();
    assert!(
        error.contains("exact-game-plant-life") && error.contains("spirv-val"),
        "{error}"
    );

    // 10b. Compressed classes.dex refused (must be stored uncompressed).
    let deflated_dex_apk = build_zip(
        &[
            ("AndroidManifest.xml", b"manifest", 0),
            ("resources.arsc", b"res", 0),
            ("classes.dex", &dex_plain, 8),
            ("assets/app.plan", minimal_plan_bytes(), 0),
            ("lib/arm64-v8a/libexact_android.so", &so, 0),
        ],
        true,
    );
    let err = verify_hybrid_with(
        &deflated_dex_apk,
        &HybridVerifyOptions::default(),
        &plain_exp,
        &MockTools::plain("com.exact.hello", false),
    )
    .unwrap_err();
    assert!(err.contains("stored uncompressed"), "unexpected: {err}");

    // 10c. Compressed shader bundle refused (must be stored uncompressed).
    let deflated_shader_apk = build_zip(
        &[
            ("AndroidManifest.xml", b"manifest", 0),
            ("resources.arsc", b"res", 0),
            ("classes.dex", &dex_world, 0),
            ("assets/app.plan", minimal_plan_bytes(), 0),
            ("assets/world.name", b"plant-life", 0),
            ("assets/plant-life.shaders", &bundle, 8),
            ("lib/arm64-v8a/libexact_android.so", &so, 0),
            ("lib/arm64-v8a/libexact_surface.so", &so, 0),
        ],
        true,
    );
    let err = verify_hybrid_with(
        &deflated_shader_apk,
        &HybridVerifyOptions::default(),
        &world_exp,
        &MockTools::world("org.exact3.plant_life", false),
    )
    .unwrap_err();
    assert!(err.contains("stored uncompressed"), "unexpected: {err}");

    // 10d. Surface development-only command symbol refused (only delivery guards allowed).
    let mut bad_dev_surface = MockTools::world("org.exact3.plant_life", false);
    bad_dev_surface
        .surface_symbols
        .push_str("0000000000003000 t exact_game_core::development::event\n");
    assert!(verify_hybrid_with(
        &valid_world,
        &HybridVerifyOptions {
            unstripped_android: Some("a.so".into()),
            unstripped_surface: Some("s.so".into()),
            ..Default::default()
        },
        &world_exp,
        &bad_dev_surface
    )
    .is_err());

    // 11. Debuggable manifest refused.
    let debug_tools = MockTools::new("com.exact.hello", 29, false, true);
    assert!(verify_hybrid_with(
        &valid_plain,
        &HybridVerifyOptions::default(),
        &plain_exp,
        &debug_tools
    )
    .is_err());
}

#[test]
fn seeded_hybrid_verify_refuses_non_world_key_and_cross_world_symbol_leaks() {
    use crate::hybrid_verify::check_surface_world_isolation;

    for bad_json in [
        r#"{"app":{"id":"org.exact3.bad"},"worlds":{"garden":"exact-game-plant-life"}}"#,
        r#"{"app":{"id":"org.exact3.bad"},"worlds":{"world":"exact-game-plant-life","extra":"exact-game-drift"}}"#,
        r#"{"app":{"id":"org.exact3.bad"},"worlds":["exact-game-plant-life"]}"#,
        r#"{"app":{"id":"org.exact3.bad"},"worlds":{"world":""}}"#,
    ] {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("app.json"), bad_json).unwrap();
        let err = resolve_expectations(&HybridVerifyOptions {
            app_dir: Some(dir.path().to_path_buf()),
            ..Default::default()
        })
        .expect_err("malformed or unsupported worlds map must fail closed");
        assert!(!err.is_empty());
    }

    // Each of the 5 worlds admits its own symbols while refusing any of the other 4 worlds.
    let all_five = [
        (
            "exact-game-plant-life",
            "exact_game_plant_life::hosted_world",
        ),
        (
            "exact-game-vector-swarm",
            "exact_game_vector_swarm::hosted_world",
        ),
        ("chronobounce", "chronobounce::hosted_world"),
        ("exact-game-drift", "exact_game_drift::hosted_from_args"),
        ("exact-game-greybox", "exact_game_greybox::hosted_from_args"),
    ];
    for (package, own_sym) in all_five {
        let ok_syms = format!("0000 T JNI_OnLoad\n0001 t {own_sym}\n");
        check_surface_world_isolation(package, &[], &ok_syms).unwrap();
        for (other, other_sym) in all_five {
            if other != package {
                let mixed = format!("{ok_syms}0002 t {other_sym}\n");
                let err = check_surface_world_isolation(package, &[], &mixed).unwrap_err();
                assert!(err.contains(other_sym.split_once("::").unwrap().0), "{err}");
            }
        }
    }
    let leaked_apple = "0000 T JNI_OnLoad\n0001 t exact_apple_world::ffi::exact_world_mount\n";
    let err =
        check_surface_world_isolation("exact-game-plant-life", &[], leaked_apple).unwrap_err();
    assert!(err.contains("exact_apple_world"), "{err}");
}

#[test]
fn seeded_check_cleartext_fails_closed_on_bool_ref_raw_aapt2_and_duplicate_application() {
    let base = "N: android=http://schemas.android.com/apk/res/android (line=1)\n  E: manifest (line=1)\n      E: application (line=2)\n        A: http://schemas.android.com/apk/res/android:extractNativeLibs(0x010104ea)=false\n";
    let explicit_false = format!(
        "{base}        A: http://schemas.android.com/apk/res/android:usesCleartextTraffic(0x010104ec)=false\n"
    );
    assert!(check_cleartext(base, false).is_ok());
    assert!(check_cleartext(&explicit_false, false).is_ok());

    // Fail closed on literal true, @bool resource reference, raw aapt2 boolean encodings,
    // and duplicate <application> elements when allow_cleartext is false.
    let bool_ref = format!(
        "{base}        A: http://schemas.android.com/apk/res/android:usesCleartextTraffic(0x010104ec)=@0x7f030001\n"
    );
    let raw_true = format!(
        "{base}        A: http://schemas.android.com/apk/res/android:usesCleartextTraffic(0x010104ec)=(type 0x12)0xffffffff\n"
    );
    let dup_app = format!(
        "{base}      E: application (line=9)\n        A: http://schemas.android.com/apk/res/android:usesCleartextTraffic(0x010104ec)=true\n"
    );
    for (label, tree) in [
        ("@bool resource ref", &bool_ref),
        ("raw aapt2 boolean true", &raw_true),
        ("duplicate application", &dup_app),
    ] {
        assert!(
            check_cleartext(tree, false).is_err(),
            "{label} must fail closed when allow_cleartext=false"
        );
    }
    // Duplicate <application> fails closed even when allow_cleartext=true (malformed manifest).
    assert!(check_cleartext(&dup_app, true).is_err());
    // Explicit allow_cleartext=true admits @bool and raw true on a single <application>.
    assert!(check_cleartext(&bool_ref, true).is_ok());
    assert!(check_cleartext(&raw_true, true).is_ok());
}

#[path = "hybrid_verify_dynamic_tests.rs"]
mod dynamic_colour_tests;
#[path = "hybrid_verify/options_tests.rs"]
mod project_path_tests;

#[test]
fn hybrid_entry_diagnostics() {
    let expected = plant_life_expectation();
    let tools = MockTools::world(&expected.package, false);
    let refusal = |name, data: &[u8], method, descriptor| {
        let entry = (name, data, method);
        let apk = crate::tests::zip(&[entry; 4], true, descriptor);
        verify_hybrid_with(&apk, &HybridVerifyOptions::default(), &expected, &tools).unwrap_err()
    };
    let manifest = "AndroidManifest.xml";
    assert_eq!(
        refusal(manifest, b"xml", 0, Some(manifest)),
        "hybrid APK ZIP data descriptors are unsupported; rebuild with the SDK pipeline"
    );
    for (name, error) in [
        (
            "resources.arsc",
            "resources.arsc must be stored uncompressed",
        ),
        (
            "assets/ExactResources.json",
            "ExactResources.json must be uncompressed",
        ),
        (
            "assets/world.name",
            "assets/world.name must be stored uncompressed",
        ),
        (
            "assets/ExactModules.json",
            "assets/ExactModules.json must be nonempty and stored uncompressed",
        ),
    ] {
        assert_eq!(refusal(name, b"data", 8, None), error);
    }
    assert_eq!(
        refusal("assets/ExactModules.json", b"", 0, None),
        "assets/ExactModules.json must be nonempty and stored uncompressed"
    );
    assert_eq!(
        refusal("assets/launch.exls", b"", 0, None),
        "assets/launch.exls is empty (violates P9)"
    );
}

#[path = "hybrid_verify/bundled_tests.rs"]
mod bundled_tests;
#[path = "hybrid_verify/rtl_tests.rs"]
mod rtl_tests;

#[path = "hybrid_verify/playback_tests.rs"]
mod playback_tests;

#[path = "hybrid_verify/television_tests.rs"]
mod television_tests;
#[path = "hybrid_verify/widgets_tests.rs"]
mod widgets_tests;

fn arm_elf32() -> Vec<u8> {
    let mut arm = vec![0; 84];
    arm[..7].copy_from_slice(b"\x7fELF\x01\x01\x01");
    for (at, value) in [
        (16, 3),
        (18, 40),
        (28, 52),
        (42, 32),
        (44, 1),
        (52, 1),
        (80, 4096u16),
    ] {
        arm[at..at + 2].copy_from_slice(&value.to_le_bytes());
    }
    arm
}

#[test]
fn hybrid_verify_arm_folders() {
    let arm = arm_elf32();
    let so = elf(PAGE);
    let exp = HybridExpectation {
        manifest: None,
        package: "com.exact.hello".into(),
        world: None,
        surfaces: false,
        min_sdk: 29,
        allow_cleartext: false,
    };
    let tools = MockTools::plain(&exp.package, false);
    let apk = |name: &str, data: &[u8]| {
        build_zip(
            &[
                ("AndroidManifest.xml", b"manifest", 0),
                ("resources.arsc", b"res", 0),
                (
                    "classes.dex",
                    &minimal_dex("Lexact/android/ExactActivity;"),
                    0,
                ),
                ("assets/app.plan", minimal_plan_bytes(), 0),
                ("lib/arm64-v8a/libexact_android.so", &so, 0),
                (name, data, 0),
            ],
            true,
        )
    };
    let verify = |name: &str, data: &[u8]| {
        verify_hybrid_with(&apk(name, data), &Default::default(), &exp, &tools)
    };
    let path = "lib/armeabi-v7a/libexact_android.so";
    let parsed = |list: &str| {
        crate::parse_verify_hybrid_args(&["test.apk", "--abis", list].map(Into::into), "").unwrap()
    };
    let both = apk(path, &arm);
    let one = apk("assets/other", &arm);
    let check = |bytes: &[u8], opts: &HybridVerifyOptions, expected: &HybridExpectation| {
        let error = verify_hybrid_with(bytes, opts, expected, &tools).unwrap_err();
        assert!(error.contains("expected Android ABIs"), "{error}");
    };
    check(&both, &parsed("arm64-v8a"), &exp);
    check(&one, &parsed("armeabi-v7a,arm64-v8a"), &exp);
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("app.json"),r#"{"app":{"name":"Test","id":"com.exact.hello"},"host":{"android":{"abis":["arm64-v8a","armeabi-v7a"]}}}"#).unwrap();
    let mut configured = exp.clone();
    configured.manifest = Some(contract::Manifest::read(tmp.path()).unwrap());
    check(&one, &Default::default(), &configured);
    assert!(crate::hybrid_settings(tmp.path(), false)
        .unwrap()
        .starts_with("arm64-v8a,armeabi-v7a:"));
    let paths = HybridVerifyOptions {
        unstripped_android: Some("bare/android.so".into()),
        unstripped_surface: Some("bare/surface.so".into()),
        ..Default::default()
    };
    for abi in ["armeabi-v7a", "arm64-v8a"] {
        let selected = crate::hybrid_verify::abis::for_folder(&paths, abi).unwrap();
        let dir = Path::new("bare").join(abi);
        assert_eq!(selected.unstripped_android, Some(dir.join("android.so")));
        assert_eq!(selected.unstripped_surface, Some(dir.join("surface.so")));
    }
    assert_eq!(
        verify(path, &arm).unwrap().android_library,
        (arm.len() + so.len()) as u64
    );
    assert_eq!(tools.inspections.get(), 1);
    for (name, bytes, reason) in [
        (path, &so, "ELF32"),
        ("lib/armeabi-v7a/libother.so", &arm, "same libraries"),
        ("lib/unknown/libexact_android.so", &arm, "unknown"),
    ] {
        let error = verify(name, bytes).unwrap_err();
        assert!(error.contains(reason), "{error}");
    }
}

#[test]
fn android_abis_validate_options_and_manifest() {
    let tmp = tempfile::tempdir().unwrap();
    for names in ["x86", "armeabi-v7a,armeabi-v7a"] {
        let args = ["test.apk", "--abis", names].map(Into::into);
        assert!(crate::parse_verify_hybrid_args(&args, "").is_err());
    }
    for host in [
        r#"null"#,
        r#"{"android":null}"#,
        r#"{"android":{"abis":["x86"]}}"#,
        r#"{"android":{"abis":["armeabi-v7a","armeabi-v7a"]}}"#,
    ] {
        std::fs::write(
            tmp.path().join("app.json"),
            format!(r#"{{"app":{{"name":"Test","id":"com.exact.test"}},"host":{host}}}"#),
        )
        .unwrap();
        assert!(crate::hybrid_settings(tmp.path(), false).is_err(), "{host}");
    }
}

#[test]
fn seeded_hybrid_verify_checks_the_app_backup_policy() {
    let attrs = "        A: http://schemas.android.com/apk/res/android:fullBackupContent(0x010104eb)=@0x7f010002
        A: http://schemas.android.com/apk/res/android:dataExtractionRules(0x0101063e)=@0x7f010003
";
    let legacy = r#"E: full-backup-content (line=1)
    E: exclude (line=1)
      A: domain="file" (Raw: "file")
      A: path="id" (Raw: "id")
"#;
    let entry = legacy
        .lines()
        .skip(1)
        .map(|line| format!("    {line}\n"))
        .collect::<String>();
    let modern = format!("E: data-extraction-rules (line=1)\n    E: cloud-backup (line=1)\n{entry}    E: device-transfer (line=1)\n{entry}");
    let so = elf(PAGE);
    let dex = minimal_dex("Lexact/android/ExactActivity;");
    let check = |declared: bool, files: &[&str], attributes: &str, old: &str, new: &str| {
        let mut manifest = contract::Manifest::default();
        manifest.json = serde_json::json!({});
        if declared {
            manifest.json["host"]["android"]["backupExcludes"] =
                serde_json::json!([{"domain":"file","path":"id"}]);
        }
        let exp = HybridExpectation {
            manifest: Some(manifest),
            package: "com.exact.hello".into(),
            world: None,
            surfaces: false,
            min_sdk: 29,
            allow_cleartext: false,
        };
        let mut tools = MockTools::plain(&exp.package, false);
        tools.tree += attributes;
        tools.backup = [old.into(), new.into()];
        let mut entries = vec![
            ("AndroidManifest.xml", b"manifest".as_slice(), 0),
            ("resources.arsc", b"res", 0),
            ("classes.dex", &dex, 0),
            ("assets/app.plan", minimal_plan_bytes(), 0),
            ("lib/arm64-v8a/libexact_android.so", &so, 0),
        ];
        entries.extend(files.iter().map(|f| (*f, b"xml".as_slice(), 0)));
        verify_hybrid_with(
            &build_zip(&entries, true),
            &HybridVerifyOptions::default(),
            &exp,
            &tools,
        )
        .map(|_| ())
    };
    let files = &BACKUP_FILES;
    let modern = modern.as_str();
    check(false, &[], "", "", "").unwrap();
    check(true, files, attrs, legacy, modern).unwrap();
    let wrong_id = attrs.replace("7f010002", "7f010003");
    let wrong_path = legacy.replace("id", "other");
    let wrong_domain = modern.replace("file", "root");
    let wrong_section = modern.replace("device-transfer", "cloud-backup");
    let extra = format!("{modern}{entry}");
    for result in [
        check(false, files, "", legacy, modern),
        check(false, &[], attrs, "", ""),
        check(true, &[], "", "", ""),
        check(true, &files[..1], attrs, legacy, modern),
        check(true, files, "", legacy, modern),
        check(true, files, &wrong_id, legacy, modern),
        check(true, files, attrs, &wrong_path, modern),
        check(true, files, attrs, legacy, &wrong_domain),
        check(true, files, attrs, legacy, &wrong_section),
        check(true, files, attrs, legacy, &extra),
    ] {
        let why = result.unwrap_err();
        assert!(why.contains("backupExcludes"), "{why}");
    }
}

#[test]
fn seeded_kotlin_backup_requires_the_apps_own_declaration() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    std::fs::write(app.join("app.kt"), "").unwrap();
    std::fs::write(app.join("app.json"), "{}").unwrap();
    let declare = |value| {
        let xml = format!(
            r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android">
            <application android:fullBackupContent="{value}"/></manifest>"#
        );
        std::fs::write(app.join("AndroidManifest.xml"), xml).unwrap();
    };
    let tools = MockTools::plain("com.exact.hello", false);
    let check = |value| {
        let tree = format!("{}        A: http://schemas.android.com/apk/res/android:fullBackupContent(0x010104eb)={value}\n", tools.tree);
        let entries = [(crate::activity::LOCALES, b"xml".as_slice())].into();
        crate::native_views::backup::verify(&tree, &entries, None, Some(app), &tools)
    };
    declare("false");
    check("false").unwrap();
    assert!(check("true").is_err());
    declare("@xml/exact_locales");
    check("@0x7f010000").unwrap();
    assert!(check("@0x7f010001").is_err());
}
