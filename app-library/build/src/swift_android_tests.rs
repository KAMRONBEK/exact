//! Tests for `app.swift` on Android with the official swift.org 6.4.4 toolchain and
//! Android SDK: toolchain/SDK discovery errors, `check_swift_android` typechecking and
//! Apple-only refusals, SwiftPM local Swift + C++ package cross-compilation, and `armv7` builds
//! (LLP 1279 D6).

use crate::{
    check_swift_android_tools, codegen::ContractPlans, find_swift_android_sdk,
    find_swift_org_toolchain, find_swift_wasm_sdk, swift_sdk, CrateType, Language, Package,
};
use exact_plan::{builder::PlanBuilder, TypeKind};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

fn simple_string_plans(sources: &[&str]) -> ContractPlans {
    let mut b = PlanBuilder::new(0, 0);
    let str_ty = b.primitive(TypeKind::String);
    for &name in sources {
        b.source(name, &[], str_ty);
    }
    ContractPlans::from_plan(b.finish().unwrap())
}

fn android_ndk_env(target: &str) -> Vec<(String, String)> {
    let Ok(ndk) = swift_sdk::find_android_ndk(&[]) else {
        return Vec::new();
    };
    let host = if cfg!(target_os = "macos") {
        "darwin-x86_64"
    } else if cfg!(windows) {
        "windows-x86_64"
    } else {
        "linux-x86_64"
    };
    let bin = ndk.join(format!("toolchains/llvm/prebuilt/{host}/bin"));
    let clang_prefix = match target {
        "aarch64-linux-android" => "aarch64-linux-android",
        "armv7-linux-androideabi" => "armv7a-linux-androideabi",
        _ => return Vec::new(),
    };
    let lower = target.replace('-', "_");
    let clang = bin.join(format!("{clang_prefix}29-clang"));
    let ar = bin.join("llvm-ar");
    if !clang.is_file() || !ar.is_file() {
        return Vec::new();
    }
    vec![
        (format!("CC_{lower}"), clang.display().to_string()),
        (format!("AR_{lower}"), ar.display().to_string()),
        ("ANDROID_API_LEVEL".into(), "29".into()),
    ]
}

fn require_swift_android() -> bool {
    if check_swift_android_tools().is_ok() {
        return true;
    }
    assert!(
        std::env::var_os("EXACT_REQUIRE_ALL_LANGS").is_none_or(|v| v != "1"),
        "EXACT_REQUIRE_ALL_LANGS=1 requires Swift 6.4.4 toolchain and Android SDK"
    );
    eprintln!("skipped: Swift 6.4.4 toolchain or Android SDK not configured");
    false
}

#[test]
fn swift_android_toolchain_and_sdk_discovery_errors() {
    let missing_tc = find_swift_org_toolchain(
        &[("EXACT_SWIFT_TOOLCHAIN", "/nonexistent/swift-6.4.4")],
        true,
    )
    .unwrap_err();
    assert!(
        missing_tc.contains(swift_sdk::REQUIRED_SWIFT_VERSION)
            && missing_tc.contains("EXACT_SWIFT_TOOLCHAIN"),
        "{missing_tc}"
    );

    if cfg!(target_os = "macos") && Path::new("/usr/bin/swiftc").is_file() {
        let apple_err =
            find_swift_org_toolchain(&[("EXACT_SWIFT_TOOLCHAIN", "/usr/bin/swiftc")], true)
                .unwrap_err();
        assert!(
            apple_err.contains(swift_sdk::REQUIRED_SWIFT_VERSION),
            "expected Swift 6.4.4 refusal for Apple swiftc, got: {apple_err}"
        );
    }

    let missing_android =
        find_swift_android_sdk(&[("EXACT_SWIFT_ANDROID_SDK", "/nonexistent/android-sdk")])
            .unwrap_err();
    assert!(
        missing_android.contains("swift sdk install")
            && missing_android.contains(swift_sdk::SWIFT_ANDROID_SDK_URL)
            && missing_android.contains(swift_sdk::SWIFT_ANDROID_SDK_SHA256),
        "{missing_android}"
    );

    let missing_wasm =
        find_swift_wasm_sdk(&[("EXACT_SWIFT_WASM_SDK", "/nonexistent/wasm-sdk")]).unwrap_err();
    assert!(
        missing_wasm.contains("swift sdk install")
            && missing_wasm.contains(swift_sdk::SWIFT_WASM_SDK_URL)
            && missing_wasm.contains(swift_sdk::SWIFT_WASM_SDK_SHA256),
        "{missing_wasm}"
    );
}

#[test]
fn swift_android_check_and_refusals() {
    if !require_swift_android() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    let work = dir.path().join("work");
    fs::create_dir_all(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{
  "app": { "id": "dev.exact.swift.check", "name": "SwiftCheck" },
  "code": {
    "swift": {
      "ios": { "frameworks": ["UIKit"] }
    }
  }
}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        "component App:\n  resource g = greet() as shape string\n  view:\n    text g\n",
    )
    .unwrap();
    fs::write(
        app.join("app.swift"),
        r#"import Android
import ExactApp
import ExactTypes
import Foundation

final class App {
  func greet() async throws -> String {
    let pid = Android.getpid()
    let data = Data("ok-\(pid)".utf8)
    return String(decoding: data, as: UTF8.self)
  }
}

let exactApp = exactExport(App.self, "greet")
"#,
    )
    .unwrap();

    let plans = simple_string_plans(&["greet"]);
    let env_owned = android_ndk_env("aarch64-linux-android");
    let env: Vec<(&str, &str)> = env_owned
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let pkg = Package {
        app: &app,
        root: repo_root(),
        work: &work,
        target: "aarch64-linux-android",
        crate_type: CrateType::StaticLib,
        env: &env,
        plans: Some(&plans),
    };
    // Valid Android Swift (including `import Android`, `import Foundation`, and iOS-scoped frameworks) passes.
    pkg.check_all(false).unwrap();

    // Type mismatch is caught by `check_swift_android`.
    fs::write(
        app.join("app.swift"),
        r#"import ExactApp
final class App {
  func greet() -> Double { 1.0 }
}
let exactApp = exactExport(App.self, "greet")
"#,
    )
    .unwrap();
    assert!(
        pkg.check_all(false).is_err(),
        "wrong return type must fail check_all on Android"
    );

    // Apple-only `import UIKit` fails typechecking on Android.
    fs::write(
        app.join("app.swift"),
        r#"import ExactApp
import UIKit
final class App {
  func greet() -> String { "no" }
}
let exactApp = exactExport(App.self, "greet")
"#,
    )
    .unwrap();
    assert!(
        pkg.check_all(false).is_err(),
        "import UIKit must fail check_all on Android"
    );

    // Top-level Apple framework in `code.swift.frameworks` is refused with an actionable sentence.
    fs::write(
        app.join("app.swift"),
        r#"import ExactApp
final class App {
  func greet() -> String { "ok" }
}
let exactApp = exactExport(App.self, "greet")
"#,
    )
    .unwrap();
    fs::write(
        app.join("app.json"),
        r#"{
  "app": { "id": "dev.exact.swift.check", "name": "SwiftCheck" },
  "code": { "swift": { "frameworks": ["UIKit"] } }
}"#,
    )
    .unwrap();
    let fw_err = pkg.check_all(false).unwrap_err();
    assert!(
        fw_err.contains("UIKit") && fw_err.contains("Android"),
        "{fw_err}"
    );
}

#[test]
fn swift_android_local_package_swift_and_cxx_and_armv7() {
    if !require_swift_android() {
        return;
    }
    let env_arm64 = android_ndk_env("aarch64-linux-android");
    let env_armv7 = android_ndk_env("armv7-linux-androideabi");
    if env_arm64.is_empty() || env_armv7.is_empty() {
        eprintln!("skipped: Android NDK compilers not installed");
        return;
    }

    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    let work = dir.path().join("work");
    let pkg_dir = app.join("Packages/DemoKit");
    fs::create_dir_all(pkg_dir.join("Sources/DemoCxx/include")).unwrap();
    fs::create_dir_all(pkg_dir.join("Sources/DemoKit")).unwrap();

    fs::write(
        pkg_dir.join("Package.swift"),
        r#"// swift-tools-version: 6.0
import PackageDescription
let package = Package(
  name: "DemoKit",
  products: [.library(name: "DemoKit", targets: ["DemoKit"])],
  targets: [
    .target(name: "DemoCxx", publicHeadersPath: "include"),
    .target(name: "DemoKit", dependencies: ["DemoCxx"]),
  ]
)
"#,
    )
    .unwrap();
    fs::write(
        pkg_dir.join("Sources/DemoCxx/include/demo_cxx.h"),
        "#ifdef __cplusplus\nextern \"C\" {\n#endif\nint demo_cxx_sum(void);\n#ifdef __cplusplus\n}\n#endif\n",
    )
    .unwrap();
    fs::write(
        pkg_dir.join("Sources/DemoCxx/demo_cxx.cpp"),
        "#include \"demo_cxx.h\"\n#include <vector>\nextern \"C\" int demo_cxx_sum(void) { std::vector<int> v = {40, 2}; return v[0] + v[1]; }\n",
    )
    .unwrap();
    fs::write(
        pkg_dir.join("Sources/DemoKit/DemoKit.swift"),
        "import DemoCxx\npublic func demoSummary() -> String { \"cxx=\\(demo_cxx_sum())\" }\n",
    )
    .unwrap();

    fs::write(
        app.join("app.json"),
        r#"{
  "app": { "id": "dev.exact.swift.pkg", "name": "SwiftPkg" },
  "code": {
    "swift": {
      "packages": [{ "path": "Packages/DemoKit" }]
    }
  }
}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        "component App:\n  resource g = greet() as shape string\n  view:\n    text g\n",
    )
    .unwrap();
    fs::write(
        app.join("app.swift"),
        r#"import DemoKit
import ExactApp
import ExactTypes

final class App {
  func greet() async throws -> String { demoSummary() }
}

let exactApp = exactExport(App.self, "greet")
"#,
    )
    .unwrap();

    let plans = simple_string_plans(&["greet"]);
    let env64: Vec<(&str, &str)> = env_arm64
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let built64 = Package {
        app: &app,
        root: repo_root(),
        work: &work,
        target: "aarch64-linux-android",
        crate_type: CrateType::StaticLib,
        env: &env64,
        plans: Some(&plans),
    }
    .build_lang(Language::Swift, false)
    .unwrap();
    assert!(built64.library.is_file());
    let kit_canon = pkg_dir
        .join("Sources/DemoKit/DemoKit.swift")
        .canonicalize()
        .unwrap();
    assert!(
        built64.files.contains(&kit_canon),
        "expected local SwiftPM source in watch list: {:?}",
        built64.files
    );

    // Also compile a core app for 32-bit `armv7-linux-androideabi`.
    let app32 = dir.path().join("app32");
    fs::create_dir_all(&app32).unwrap();
    fs::write(
        app32.join("app.json"),
        r#"{"app":{"id":"dev.exact.swift.v7","name":"SwiftV7"}}"#,
    )
    .unwrap();
    fs::write(
        app32.join("app.contract"),
        "component App:\n  resource g = greet() as shape string\n  view:\n    text g\n",
    )
    .unwrap();
    fs::write(
        app32.join("app.swift"),
        "import ExactApp\nfinal class App { func greet() -> String { \"armv7-ok\" } }\nlet exactApp = exactExport(App.self, \"greet\")\n",
    )
    .unwrap();
    let env32: Vec<(&str, &str)> = env_armv7
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let built32 = Package {
        app: &app32,
        root: repo_root(),
        work: &work,
        target: "armv7-linux-androideabi",
        crate_type: CrateType::StaticLib,
        env: &env32,
        plans: Some(&plans),
    }
    .build_lang(Language::Swift, false)
    .unwrap();
    assert!(built32.library.is_file());
    let _: PathBuf = built32.library;
}

#[test]
fn a_toolchain_on_the_path_has_its_whole_address() {
    let shell = swift_sdk::on_path(if cfg!(windows) { "cmd.exe" } else { "sh" }).unwrap();
    assert!(shell.is_absolute() && shell.is_file());
    assert_eq!(swift_sdk::on_path("no-such-tool"), None);
}

#[test]
fn members_with_one_name_all_stay_in_a_repacked_archive() {
    let ar = if cfg!(target_os = "linux") {
        PathBuf::from("ar")
    } else {
        let Ok(ndk) = swift_sdk::find_android_ndk(&[]) else {
            return eprintln!("skipped: no Android NDK");
        };
        let hosts = fs::read_dir(ndk.join("toolchains/llvm/prebuilt")).unwrap();
        let host = hosts.flatten().next().unwrap().path();
        host.join(format!("bin/llvm-ar{}", std::env::consts::EXE_SUFFIX))
    };
    let ar = ar.to_str().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("lib.a");
    // `q` adds a member beside one that has its name.
    for (folder, file) in [("a", "utils.o"), ("b", "utils.o"), ("b", "other.o")] {
        let member = dir.path().join(folder).join(file);
        fs::create_dir_all(member.parent().unwrap()).unwrap();
        fs::write(&member, format!("{folder}/{file}")).unwrap();
        let added = std::process::Command::new(ar)
            .arg("qc")
            .arg(&archive)
            .arg(&member)
            .status()
            .unwrap();
        assert!(added.success());
    }
    let out = dir.path().join("out.a");
    let objects = crate::swift_cross::repack_android_archive(
        ar,
        dir.path(),
        &[],
        std::slice::from_ref(&archive),
        &out,
    )
    .unwrap();
    let mut texts: Vec<_> = objects
        .iter()
        .map(|object| fs::read_to_string(object).unwrap().trim_end().to_owned())
        .collect();
    texts.sort();
    assert_eq!(texts, ["a/utils.o", "b/other.o", "b/utils.o"]);
}
