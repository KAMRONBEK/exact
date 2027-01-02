use super::*;

#[test]
fn generates_every_shipped_package_in_rust_and_c_and_only_used_ones() {
    let empty = BTreeSet::new();
    let empty_rs = render_packages_rust(&empty).unwrap();
    assert!(
        !empty_rs.contains("pub mod "),
        "P9: empty used set emits zero modules"
    );
    let empty_c = render_packages_c(&empty).unwrap();
    assert!(
        !empty_c.contains("exact_pkg_"),
        "P9: empty used set emits zero C wrappers"
    );

    let only_loc: BTreeSet<String> = ["@exact/location".to_owned()].into_iter().collect();
    let loc_rs = render_packages_rust(&only_loc).unwrap();
    assert!(loc_rs.contains("pub mod location"));
    assert!(loc_rs.contains("pub async fn get_current_position"));
    assert!(loc_rs.contains("pub async fn current"));
    assert!(
        !loc_rs.contains("pub mod device"),
        "P9: unused packages omitted"
    );

    let all: BTreeSet<String> = PACKAGE_DECLARATIONS
        .iter()
        .map(|&(pkg, _, _)| pkg.to_owned())
        .collect();
    let all_rs = render_packages_rust(&all).unwrap();
    assert!(all_rs.contains("pub mod bluetooth"));
    assert!(all_rs.contains("pub mod clipboard"));
    for name in [
        "actions",
        "at",
        "daily",
        "tap_url",
        "sensitive",
        "expires_in",
        "local_only",
    ] {
        assert!(all_rs.contains(&format!("pub {name}: ")), "missing {name}");
        assert!(
            all_rs.contains(&format!("options.{name}")),
            "not sending {name}"
        );
    }
    assert!(all_rs.contains("pub fn network_changes"));
    let all_c = render_packages_c(&all).unwrap();
    assert!(all_c.contains("exact_pkg_location_get_current_position"));
    assert!(all_c.contains("exact_pkg_bluetooth_scan"));

    // Verify the generated Rust crate for ALL packages compiles cleanly with zero errors.
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let pkg_dir = tmp.path().join("packages");
    fs::create_dir_all(pkg_dir.join("src")).unwrap();
    let sdk_toml = toml::Value::try_from(root.join("app-library/sdk")).unwrap();
    fs::write(
        pkg_dir.join("Cargo.toml"),
        format!(
            "[package]\nname = \"exact-packages\"\nversion = \"0.0.0\"\nedition = \"2021\"\npublish = false\n\n\
             [dependencies]\nexact-app = {{ path = {sdk_toml} }}\n\n[workspace]\n"
        ),
    )
    .unwrap();
    fs::write(pkg_dir.join("src/lib.rs"), &all_rs).unwrap();
    let status = std::process::Command::new("cargo")
        .current_dir(root)
        .args(["check", "--offline", "--quiet", "--manifest-path"])
        .arg(pkg_dir.join("Cargo.toml"))
        .arg("--target-dir")
        .arg(tmp.path().join("target"))
        .env("CARGO_ENCODED_RUSTFLAGS", "")
        .status()
        .unwrap();
    assert!(
        status.success(),
        "generated exact-packages for all packages failed to compile"
    );

    // Verify the generated C header for ALL packages passes clang -std=c11 -Werror.
    let c_header = tmp.path().join("exact_packages.h");
    fs::write(&c_header, &all_c).unwrap();
    let c_probe = tmp.path().join("probe.c");
    fs::write(&c_probe, "#include \"exact_packages.h\"\n").unwrap();
    let c_status = std::process::Command::new("clang")
        .args(["-std=c11", "-Wall", "-Wextra", "-Werror", "-fsyntax-only"])
        .arg("-I")
        .arg(tmp.path())
        .arg("-I")
        .arg(root.join("app-library/abi/include"))
        .arg("-I")
        .arg(root.join("app-library/c"))
        .arg(&c_probe)
        .status()
        .unwrap();
    assert!(
        c_status.success(),
        "generated exact_packages.h for all packages failed clang"
    );
}

#[test]
fn scans_rust_and_c_package_references() {
    let mut refs = BTreeMap::new();
    scan_rust_exact_packages(
        "use exact_packages::location::current;\nlet x = exact_packages::device::get_info().await?;",
        &mut refs,
    );
    assert!(refs["@exact/location"].contains("getCurrentPosition"));
    assert!(refs["@exact/device"].contains("getInfo"));

    let mut crefs = BTreeMap::new();
    scan_c_exact_packages(
        "exact_pkg_local_auth_can_authenticate(call, cb, NULL, ud);",
        &mut crefs,
    );
    assert!(crefs["@exact/local-auth"].contains("canAuthenticate"));
}

#[test]
fn generates_activation_operations_in_rust_and_c() {
    let pkgs: BTreeSet<String> = [
        "@exact/clipboard",
        "@exact/photos",
        "@exact/local-auth",
        "@exact/notifications",
        "@exact/passkeys",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    let rs = render_packages_rust(&pkgs).unwrap();
    assert!(
        rs.contains("pub async fn read_text"),
        "clipboard::read_text must be generated for Rust"
    );
    assert!(
        rs.contains("pub async fn pick_media"),
        "photos::pick_media must be generated for Rust"
    );
    assert!(
        rs.contains("pub async fn authenticate"),
        "local_auth::authenticate must be generated for Rust"
    );
    assert!(
        rs.contains("pub async fn request_notification_permission"),
        "notifications::request_notification_permission must be generated for Rust"
    );
    assert!(
        rs.contains("pub async fn create") && rs.contains("pub async fn get"),
        "passkeys::create/get must be generated for Rust"
    );
    let c = render_packages_c(&pkgs).unwrap();
    assert!(
        c.contains("exact_pkg_clipboard_read_text"),
        "clipboard read_text must be generated for C"
    );
    assert!(
        c.contains("exact_pkg_photos_pick_media"),
        "photos pick_media must be generated for C"
    );
    assert!(
        c.contains("exact_pkg_local_auth_authenticate"),
        "local_auth authenticate must be generated for C"
    );
}

#[test]
fn generates_and_scans_packages_for_cpp_zig_laser_and_blood() {
    let empty = BTreeSet::new();
    assert!(!render_packages_cpp(&empty)
        .unwrap()
        .contains("namespace exact::packages::"));
    assert!(!render_packages_zig(&empty)
        .unwrap()
        .contains("pub const device"));
    assert!(!render_packages_laser(&empty).unwrap().contains("fn pkg_"));
    assert!(!render_packages_blood(&empty)
        .unwrap()
        .contains("pub fn device_"));

    let only_dev: BTreeSet<String> = ["@exact/device".to_owned()].into_iter().collect();
    let dev_cpp = render_packages_cpp(&only_dev).unwrap();
    assert!(dev_cpp.contains("namespace exact::packages::device"));
    assert!(dev_cpp.contains("exact_pkg_device_get_info"));
    assert!(!dev_cpp.contains("namespace exact::packages::location"));

    let dev_zig = render_packages_zig(&only_dev).unwrap();
    assert!(dev_zig.contains("pub const device = struct"));
    assert!(dev_zig.contains("pub fn getInfo("));
    assert!(!dev_zig.contains("pub const location"));

    let dev_lsr = render_packages_laser(&only_dev).unwrap();
    assert!(dev_lsr.contains("record DeviceInfo:"));
    assert!(dev_lsr.contains("fn pkg_device_get_info("));
    assert!(!dev_lsr.contains("pkg_location_"));

    let dev_bld = render_packages_blood(&only_dev).unwrap();
    assert!(dev_bld.contains("pub struct DeviceInfo"));
    assert!(dev_bld.contains("pub fn device_get_info("));
    assert!(!dev_bld.contains("location_"));

    // Every shipped package renders cleanly in all four languages, disambiguating
    // `DetectedBarcode` across `@exact/barcode-scanner` and `@exact/vision`.
    let all: BTreeSet<String> = PACKAGE_DECLARATIONS
        .iter()
        .map(|&(pkg, _, _)| pkg.to_owned())
        .collect();
    let all_cpp = render_packages_cpp(&all).unwrap();
    let all_zig = render_packages_zig(&all).unwrap();
    let all_lsr = render_packages_laser(&all).unwrap();
    let all_bld = render_packages_blood(&all).unwrap();
    assert!(all_cpp.contains("namespace exact::packages::barcode_scanner"));
    assert!(all_zig.contains("pub const barcode_scanner = struct"));
    assert!(all_lsr.contains("record BarcodeScanner_DetectedBarcode:"));
    assert!(all_lsr.contains("record Vision_DetectedBarcode:"));
    assert!(all_bld.contains("pub struct BarcodeScanner_DetectedBarcode"));
    assert!(all_bld.contains("pub struct Vision_DetectedBarcode"));

    // Verify the generated C++ header for ALL packages passes clang++ -std=c++20 -Werror.
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let cpp_tmp = tempfile::tempdir().unwrap();
    let all_c = render_packages_c(&all).unwrap();
    fs::write(cpp_tmp.path().join("exact_packages.h"), &all_c).unwrap();
    fs::write(cpp_tmp.path().join("exact_packages.hpp"), &all_cpp).unwrap();
    let cpp_probe = cpp_tmp.path().join("probe.cpp");
    fs::write(&cpp_probe, "#include \"exact_packages.hpp\"\n").unwrap();
    let cpp_status = std::process::Command::new("clang++")
        .args(["-std=c++20", "-Wall", "-Wextra", "-Werror", "-fsyntax-only"])
        .arg("-I")
        .arg(cpp_tmp.path())
        .arg("-I")
        .arg(root.join("app-library/abi/include"))
        .arg("-I")
        .arg(root.join("app-library/c"))
        .arg("-I")
        .arg(root.join("app-library/cpp"))
        .arg(&cpp_probe)
        .status()
        .unwrap();
    assert!(
        cpp_status.success(),
        "generated exact_packages.hpp for all packages failed clang++ -std=c++20 -Werror"
    );

    // Verify the generated Zig C shim for ALL packages passes clang -std=c11 -Werror,
    // and the generated `exact_packages.zig` passes `zig ast-check` when zig is installed.
    let zig_pkgs_c = render_zig_packages_c(&all).unwrap();
    let zig_c_path = cpp_tmp.path().join("exact_zig_pkgs.c");
    fs::write(&zig_c_path, &zig_pkgs_c).unwrap();
    let zig_c_status = std::process::Command::new("clang")
        .args(["-std=c11", "-Wall", "-Wextra", "-Werror", "-fsyntax-only"])
        .arg("-I")
        .arg(cpp_tmp.path())
        .arg("-I")
        .arg(root.join("app-library/abi/include"))
        .arg("-I")
        .arg(root.join("app-library/c"))
        .arg(&zig_c_path)
        .status()
        .unwrap();
    assert!(
        zig_c_status.success(),
        "generated exact_zig_pkgs.c for all packages failed clang -std=c11 -Werror"
    );
    let zig_pkgs_path = cpp_tmp.path().join("exact_packages.zig");
    fs::write(&zig_pkgs_path, &all_zig).unwrap();
    if let Ok(zig_st) = std::process::Command::new("zig")
        .arg("ast-check")
        .arg(&zig_pkgs_path)
        .status()
    {
        assert!(
            zig_st.success(),
            "generated exact_packages.zig for all packages failed zig ast-check"
        );
    }

    // Verify the generated Laser S C shim for ALL packages passes clang -std=c11 -Werror.
    let lsr_pkgs_c = format!(
        "#include \"exact_laser_bridge.h\"\n{}\n",
        render_laser_packages_c(&all).unwrap()
    );
    let lsr_c_path = cpp_tmp.path().join("exact_lsr_pkgs.c");
    fs::write(&lsr_c_path, &lsr_pkgs_c).unwrap();
    let lsr_c_status = std::process::Command::new("clang")
        .args([
            "-std=c11",
            "-D_GNU_SOURCE", // sigsetjmp, which strict C hides
            "-Wall",
            "-Wextra",
            "-Werror",
            "-Wno-unused-function",
            "-Wno-undefined-internal",
            "-fsyntax-only",
        ])
        .arg("-I")
        .arg(cpp_tmp.path())
        .arg("-I")
        .arg(root.join("app-library/abi/include"))
        .arg("-I")
        .arg(root.join("app-library/c"))
        .arg("-I")
        .arg(root.join("app-library/laser"))
        .arg(&lsr_c_path)
        .status()
        .unwrap();
    assert!(
        lsr_c_status.success(),
        "generated Laser S packages C shim for all packages failed clang -std=c11 -Werror"
    );

    // Verify the generated Blood C shim for ALL packages passes clang -std=c11 -Werror.
    let bld_pkgs_c = format!(
        "#include \"exact_blood_bridge.h\"\n{}\n",
        render_blood_packages_c(&all).unwrap()
    );
    let bld_c_path = cpp_tmp.path().join("exact_bld_pkgs.c");
    fs::write(&bld_c_path, &bld_pkgs_c).unwrap();
    let bld_c_status = std::process::Command::new("clang")
        .args([
            "-std=c11",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-Wno-unused-function",
            "-Wno-undefined-internal",
            "-fsyntax-only",
        ])
        .arg("-I")
        .arg(cpp_tmp.path())
        .arg("-I")
        .arg(root.join("app-library/abi/include"))
        .arg("-I")
        .arg(root.join("app-library/c"))
        .arg("-I")
        .arg(root.join("app-library/blood"))
        .arg(&bld_c_path)
        .status()
        .unwrap();
    assert!(
        bld_c_status.success(),
        "generated Blood packages C shim for all packages failed clang -std=c11 -Werror"
    );

    // Verify scanner picks up C++, Zig (including import alias), Laser S, and Blood.
    let tmp = tempfile::tempdir().unwrap();
    fs::write(
        tmp.path().join("app.cpp"),
        "auto x = co_await exact::packages::device::get_info();\n",
    )
    .unwrap();
    fs::write(
        tmp.path().join("app.zig"),
        "const pkgs = @import(\"exact_packages\");\npkgs.location.current(call, null, cb, null);\n",
    )
    .unwrap();
    fs::write(
        tmp.path().join("app.lsr"),
        "pkg_local_auth_can_authenticate(call, 1, 0)\n",
    )
    .unwrap();
    fs::write(
        tmp.path().join("app.blood"),
        "exact_packages.clipboard_read_text(call, 1, 0)\n",
    )
    .unwrap();
    let refs = scan_compiled_package_refs(tmp.path(), crate::Host::Hostless, None);
    assert!(refs["@exact/device"].contains("getInfo"));
    assert!(refs["@exact/location"].contains("getCurrentPosition"));
    assert!(refs["@exact/local-auth"].contains("canAuthenticate"));
    assert!(refs["@exact/clipboard"].contains("readText"));
}

#[test]
fn zig_exact_app_import_does_not_match_packages() {
    let tmp = tempfile::tempdir().unwrap();
    fs::write(
        tmp.path().join("app.zig"),
        concat!(
            "const std = @import(\"std\");\n",
            "const exact = @import(\"exact_app\");\n",
            "const pkgs = @import(\"exact_packages\");\n",
            "// const fake = @import(\"exact_packages\");\n",
            "pub fn run(call: *exact.Call) void {\n",
            "    exact.background.availability(call, null, cb, null);\n",
            "    pkgs.device.getInfo(call, null, cb2, null);\n",
            "}\n",
        ),
    )
    .unwrap();
    let refs = scan_compiled_package_refs(tmp.path(), crate::Host::Hostless, None);
    assert!(
        refs.contains_key("@exact/device") && refs["@exact/device"].contains("getInfo"),
        "expected @exact/device::getInfo, got {refs:?}"
    );
    assert!(
        !refs.contains_key("@exact/background"),
        "exact.background from @import(\"exact_app\") must not trigger @exact/background: {refs:?}"
    );
}

/// The Blood and Laser S compilers read the generated file of all packages, whose parameters and
/// fields must not be words of the language.
#[test]
fn every_package_compiles_in_blood_and_laser() {
    let mut plan = exact_plan::builder::PlanBuilder::new(0, 0);
    let text = plan.primitive(exact_plan::TypeKind::String);
    plan.source("probe", &[], text);
    let plans = crate::codegen::ContractPlans::from_plan(plan.finish().unwrap());
    let packages: Vec<&str> = PACKAGE_DECLARATIONS.iter().map(|(id, _, _)| *id).collect();
    let manifest = serde_json::json!({
        "app": { "id": "dev.exact.packages", "name": "Packages" },
        "packages": packages,
    });
    for (language, code) in [
        (
            Language::Blood,
            "namespace app\n\npub const EXACT_SOURCES: str = \"probe\"\n\npub struct App { pub n: u32 }\n\npub fn app_init() -> App { App { n: 0 } }\n\npub fn probe(mut app: App, call: exact.Call) needs { exact.Host } {\n    exact_packages.device_get_info(call, 1, 0)\n    exact_types.answer_probe(call, \"x\")\n}\n\npub fn on_package(mut app: App, call: exact.Call, tag: u64, ctx: u64, reply: exact.PkgReply) needs { exact.Host } {\n}\n",
        ),
        (
            Language::Laser,
            "use exact_app\nuse exact_types\nuse exact_packages\n\nconst EXACT_SOURCES = \"probe\"\n\nrecord App:\n\tn: u32\n\nfn probe(edit app: App, call: u64):\n\tpkg_device_get_info(call, 1, 0)\n\tanswer_probe(call, \"x\")\n\nfn on_package(edit app: App, call: u64, tag: u64, ctx: u64, reply: PkgReply):\n\tpass\n",
        ),
    ] {
        if !crate::test_compiler(language) {
            continue;
        }
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("app");
        fs::create_dir_all(&app).unwrap();
        fs::write(app.join("app.json"), manifest.to_string()).unwrap();
        fs::write(app.join(language.file_name()), code).unwrap();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap();
        let built = crate::Package {
            app: &app,
            root,
            work: &dir.path().join("work"),
            target: &crate::host_target(),
            crate_type: crate::CrateType::StaticLib,
            env: &[],
            plans: Some(&plans),
        }
        .build_lang(language, false);
        assert!(built.is_ok(), "{language:?}: {:?}", built.err());
    }
}

#[test]
fn compiled_reminders_use_the_full_provider_record() {
    let id = "@exact/notifications";
    let pkg = parse_package(id, "notifications", declaration_json(id).unwrap()).unwrap();
    let schedule = pkg
        .operations
        .iter()
        .find(|op| op.wire_name == "scheduleLocal")
        .unwrap();
    let fields: Vec<_> = schedule
        .options
        .iter()
        .map(|f| f.wire_name.as_str())
        .collect();
    assert_eq!(
        fields,
        [
            "actions",
            "at",
            "body",
            "channelId",
            "daily",
            "group",
            "groupSummary",
            "id",
            "requestPermission",
            "tapUrl",
            "title"
        ]
    );
}
