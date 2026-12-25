//! The packaged provider DEX answers for the modules, notices, services and rules of the app.
use super::multi_class_dex;
use crate::hybrid_verify::{verify_hybrid_with, HybridExpectation, HybridVerifyOptions};
use crate::native_views::{release_class, stage_android_native_views, Services};
use crate::{tests::elf, PAGE};
use std::fs;

#[test]
fn seeded_module_abi_notices_services_and_consumer_rules_must_match_the_provider_dex() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("app");
    let module = root.join("modules/meter");
    fs::create_dir_all(module.join("android")).unwrap();
    fs::write(root.join("app.json"), r#"{"app":{"id":"example.meter","name":"Meter"},"packages":["local/meter"],"link":["local/meter"]}"#).unwrap();
    fs::write(
        root.join("app.contract"),
        "component App:\n  view:\n    text \"Meter\"\n",
    )
    .unwrap();
    fs::write(
        module.join("android/Meter.kt"),
        "package exact.local.meter\n",
    )
    .unwrap();
    let aar = crate::tests::zip(
        &[
            ("AndroidManifest.xml", b"<manifest/>", 0),
            ("third_party_licenses.txt", b"Terms", 8),
        ],
        false,
        None,
    );
    fs::write(module.join("android/meter.aar"), aar).unwrap();
    let stage = |ty: &str| {
        fs::write(
            module.join("module.contract"),
            format!("module:\n  async read() -> {ty}\n"),
        )
        .unwrap();
        let plan = contract::compile_path(&root.join("app.contract")).unwrap();
        let out = tmp.path().join(ty);
        stage_android_native_views(&plan, &root, &out).unwrap();
        let marker = fs::read_to_string(out.join("release.kt")).unwrap();
        let class = marker.split_whitespace().last().unwrap();
        let dex = multi_class_dex(&[
            &format!("Lexact/android/app/{class};"),
            "Lexact/android/app/GeneratedLocalCalls;",
            "Lexact/android/LocalCalls;",
        ]);
        (
            plan.encode(),
            fs::read(out.join("ExactModules.json")).unwrap(),
            dex,
        )
    };

    let expected = HybridExpectation {
        manifest: None,
        package: "example.meter".into(),
        world: None,
        min_sdk: 29,
        allow_cleartext: false,
    };
    let mut tools = crate::hybrid_verify_tests::MockTools::plain(&expected.package, false);
    for method in ["take", "complete", "sample"] {
        tools.android_symbols.push_str(&format!(
            "0000000000001100 T Java_exact_android_LocalCalls_{method}\n"
        ));
    }
    let verify = |plan: &[u8], release: &[u8], dex: &[u8], extra: &[(&str, &[u8], u16)]| {
        let so = elf(PAGE);
        let mut entries = vec![
            ("AndroidManifest.xml", &b"manifest"[..], 0),
            ("resources.arsc", b"res", 0),
            ("classes.dex", dex, 0),
            ("assets/app.plan", plan, 0),
            ("assets/ExactModules.json", release, 0),
            ("lib/arm64-v8a/libexact_android.so", &so, 0),
        ];
        entries.extend_from_slice(extra);
        let apk = crate::tests::zip(&entries, true, None);
        verify_hybrid_with(&apk, &HybridVerifyOptions::default(), &expected, &tools)
    };
    let (old_plan, old, before) = stage("string");
    let (new_plan, new, after) = stage("number");
    let notices = &[("assets/ExactNotices.txt", &b"meter.aar\nTerms\n"[..], 8)];
    verify(&old_plan, &old, &before, notices).unwrap();
    verify(&new_plan, &new, &after, notices).unwrap();
    for result in [
        verify(&new_plan, &new, &before, notices),
        verify(&old_plan, &old, &after, notices),
        verify(&new_plan, &new, &after, &[]),
        verify(
            &new_plan,
            &new,
            &after,
            &[("assets/ExactNotices.txt", b"Other terms", 8)],
        ),
    ] {
        let err = result.unwrap_err();
        assert!(err.contains("provider DEX disagrees"), "{err}");
    }

    let services = Services::from([(
        "sdk.Probe".into(),
        vec!["sdk.First".into(), "sdk.Second".into()],
    )]);
    let receipt = br#"["digest",["sdk.Bridge"],[]]"#;
    let marker = release_class(&new, None, None, None, &services, Some(receipt));
    let marker = format!("Lexact/android/app/{marker};");
    let classes = [
        marker.as_str(),
        "Lexact/android/app/GeneratedLocalCalls;",
        "Lexact/android/LocalCalls;",
        "Lsdk/Probe;",
        "Lsdk/First;",
        "Lsdk/Second;",
        "Lsdk/Bridge;",
    ];
    let dex = multi_class_dex(&classes);
    let keep = ("assets/ExactKeep.json", &receipt[..], 0);
    let descriptor = (
        "META-INF/services/sdk.Probe",
        &b"sdk.First\nsdk.Second\n"[..],
        0,
    );
    let valid = [keep, descriptor];
    verify(&new_plan, &new, &dex, &valid).unwrap();
    for extra in [
        vec![keep],
        vec![descriptor],
        vec![(keep.0, br#"["other",["sdk.Bridge"],[]]"#, 0), descriptor],
        vec![keep, (descriptor.0, b"sdk.Second\nsdk.First\n", 0)],
        vec![keep, (descriptor.0, b"sdk.First\nsdk.Second", 0)],
        vec![(keep.0, keep.1, 8), descriptor],
        vec![keep, (descriptor.0, descriptor.1, 8)],
    ] {
        assert!(verify(&new_plan, &new, &dex, &extra).is_err(), "{extra:?}");
    }
    for (index, name) in classes.iter().enumerate().skip(3) {
        let mut missing = classes;
        missing[index] = "Lsdk/Other;";
        let err = verify(&new_plan, &new, &multi_class_dex(&missing), &valid).unwrap_err();
        assert!(
            err.contains(&name[1..name.len() - 1].replace('/', ".")),
            "{err}"
        );
    }
}
