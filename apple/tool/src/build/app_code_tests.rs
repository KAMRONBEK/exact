use super::*;
use exact_library_build::FILE;

const APP: &str = r#"use exact_app::Error;

#[derive(Default)]
struct Notes;

exact_app::export!(Notes: notes, addNote);

impl Notes {
    async fn notes(&self) -> Result<String, Error> {
        Ok(String::new())
    }

    async fn add_note(&self) -> Result<String, Error> {
        Ok(String::new())
    }
}
"#;

const APP_CONTRACT: &str = "component App:\n  resource a = notes() as shape string\n  resource b = addNote() as shape string\n  view:\n    text a\n";

const APP_C: &str = r#"#include "exact_types.h"

typedef struct { int unused; } Notes;

static void notes(Notes *app, exact_call *call) {
    (void)app;
    exact_answer_notes(call, exact_str_lit(""));
}

static void addNote(Notes *app, exact_call *call) {
    (void)app;
    exact_answer_addNote(call, exact_str_lit(""));
}

EXACT_EXPORT(Notes, notes, addNote);
"#;

#[cfg(target_os = "macos")]
const APP_SWIFT: &str = r#"import ExactApp

final class Notes {
  func notes() -> String { "hello" }
  func addNote() -> String { "hello" }
}

let exactApp = exactExport(Notes.self, "notes", "addNote")
"#;

fn app(text: &str) -> tempfile::TempDir {
    let app = tempfile::tempdir().unwrap();
    fs::write(app.path().join("app.contract"), APP_CONTRACT).unwrap();
    fs::write(app.path().join(FILE), text).unwrap();
    app
}

fn notes_plan() -> exact_plan::Plan {
    contract::compile(APP_CONTRACT).unwrap()
}

/// Shared C host harness: links the release `entry.o` + isolated `AppCode.o`, checks `count`,
/// `version`, `grants`, `sources`, actually calls `open` + `close`, checks exported symbols with
/// `nm`, and verifies a signed dev dylib when requested.
#[cfg(target_os = "macos")]
fn verify_macos_release_and_dev(
    file: &str,
    body: &str,
    minimum: &str,
    manifest: &serde_json::Value,
    expected_grants: &str,
    expected_nm: &[&str],
    swift_runtime: bool,
    rust_iconv: bool,
) {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("app.contract"), APP_CONTRACT).unwrap();
    fs::write(dir.path().join(file), body).unwrap();
    let work = tempfile::tempdir().unwrap();
    let target = &format!("{}-apple-darwin", std::env::consts::ARCH);
    let build = Build {
        app: dir.path(),
        manifest,
        work: work.path().to_owned(),
        target,
        minimum,
        plan: None,
    };
    let objs = build.objects(true).unwrap();
    let (entry, object) = (&objs[0], &objs[1]);
    let host = work.path().join("host.c");
    let abi_include = root().join("app-library/abi/include");
    let text = r#"#include <stdio.h>
#include <stdint.h>
#include "exact_library.h"
struct libraries {
  const exact_library *(*const *entries)(const exact_platform *);
  size_t count;
  const char *grants;
  size_t length;
  const char *sources;
  size_t sources_length;
};
const struct libraries *exact_app_libraries(void);
static void noop_wake(void *c, uint64_t o) { (void)c; (void)o; }
int main(void) {
  const struct libraries *app = exact_app_libraries();
  exact_platform p = {0};
  const exact_library *lib = app->entries[0](&p);
  exact_host h = {1, NULL, noop_wake};
  void *inst = lib->open(&h);
  if (!inst) return 2;
  lib->close(inst);
  printf("%zu %u %.*s|%.*s", app->count, lib->version, (int)app->length, app->grants, (int)app->sources_length, app->sources);
}
"#;
    fs::write(&host, text).unwrap();
    let mut link = build.clang().unwrap();
    link.arg("-I")
        .arg(&abi_include)
        .args([&host, &entry, &object]);
    if rust_iconv {
        link.arg("-liconv");
    }
    if swift_runtime {
        let sdk = xcrun_sdk_path("macosx").unwrap();
        link.arg("-L").arg(sdk.join("usr/lib/swift")).args([
            "-L",
            "/usr/lib/swift",
            "-Wl,-rpath,/usr/lib/swift",
        ]);
    }
    link.arg("-o").arg(work.path().join("host"));
    run(link, "link").unwrap();
    assert_eq!(
        crate::run(&work.path().join("host").display().to_string(), &[]).unwrap(),
        format!("1 1 {expected_grants}|notes\naddNote")
    );
    let names = crate::run(
        "xcrun",
        &strings(&["nm", "-gUj", &object.display().to_string()]),
    )
    .unwrap();
    let mut names: Vec<_> = names.lines().collect();
    names.sort_unstable();
    assert_eq!(names, expected_nm);

    let bundle = work.path().join("Dev.app");
    let files = build.bundle(&bundle).unwrap();
    let src = dir.path().canonicalize().unwrap().join(file);
    assert!(
        files
            .iter()
            .filter_map(|p| p.canonicalize().ok())
            .any(|p| p == src),
        "{file}: {files:?}"
    );
    let library = bundle.join(BUNDLED).display().to_string();
    crate::run("codesign", &strings(&["--verify", "--strict", &library])).unwrap();
}

#[cfg(target_os = "macos")]
#[test]
fn releases_link_rust_c_and_swift_with_grants_hide_other_names_and_open_cleanly() {
    let manifest = serde_json::json!({"grants": ["net.fetch https://notes.example", "x \"y\""]});
    assert!(sends(
        &serde_json::json!({"grants": ["net.fetch\thttps://x"]})
    ));
    assert!(sends(&manifest) && !sends(&serde_json::json!({"grants": ["x"]})));

    verify_macos_release_and_dev(
        FILE,
        APP,
        "14.0",
        &manifest,
        "net.fetch https://notes.example\nx \"y\"",
        &["_exact_library_rust", "_rust_eh_personality"],
        false,
        true,
    );
    let http_manifest = serde_json::json!({"grants": ["net.fetch http://127.0.0.1:4799"]});
    verify_macos_release_and_dev(
        "app.c",
        APP_C,
        "15.0",
        &http_manifest,
        "net.fetch http://127.0.0.1:4799",
        &["_exact_library_c"],
        false,
        false,
    );
    verify_macos_release_and_dev(
        "app.swift",
        APP_SWIFT,
        "15.0",
        &http_manifest,
        "net.fetch http://127.0.0.1:4799",
        &["_exact_library_swift"],
        true,
        false,
    );
}

#[test]
fn an_error_in_app_rs_is_the_compilers_own() {
    let app = app(&APP.replace("String::new()", "missing"));
    let work = tempfile::tempdir().unwrap();
    let build = Build {
        app: app.path(),
        manifest: &serde_json::Value::Null,
        work: work.path().to_owned(),
        target: &format!("{}-apple-darwin", std::env::consts::ARCH),
        minimum: "14.0",
        plan: None,
    };
    let lock = exact_library_build::lock_work(&build.work).unwrap();
    let error = build
        .compile_all(&[Language::Rust], false, &lock, None)
        .err()
        .unwrap();
    assert!(
        error.starts_with("compile app.rs:\nerror[E0425]"),
        "{error}"
    );
    assert!(error.contains("app.rs:10:"), "{error}");
}

#[test]
fn check_ios_allows_combined_features_and_checks_source_ownership() {
    let dir = app(APP);
    let plan = notes_plan();
    let plain = contract::Manifest::default();
    assert_eq!(
        check_ios(dir.path(), &plan, &plain, false, false).unwrap(),
        ["notes", "addNote"]
    );
    // Collections and canvases combine cleanly with compiled app code on iOS.
    assert_eq!(
        check_ios(dir.path(), &plan, &plain, true, false).unwrap(),
        ["notes", "addNote"]
    );
    assert_eq!(
        check_ios(dir.path(), &plan, &plain, false, true).unwrap(),
        ["notes", "addNote"]
    );

    let with_manifest = |mut json: serde_json::Value| {
        json["app"] = serde_json::json!({"id": "dev.exact.test", "name": "Test"});
        fs::write(dir.path().join("app.json"), json.to_string()).unwrap();
        contract::Manifest::read(dir.path()).unwrap()
    };
    // rust.module.package (both drawing-only and live query crates) combines with app.rs.
    assert_eq!(
        check_ios(
            dir.path(),
            &plan,
            &with_manifest(serde_json::json!({"rust": {"module": {"package": "data"}}})),
            false,
            false
        )
        .unwrap(),
        ["notes", "addNote"]
    );
    // dataActor combines with app.rs for disjoint app.ts sources, and refuses overlapping sources.
    assert_eq!(
        check_ios(
            dir.path(),
            &plan,
            &with_manifest(
                serde_json::json!({"dataActor": {"scope": "session-reset", "sources": ["tsOnly"]}})
            ),
            false,
            false
        )
        .unwrap(),
        ["notes", "addNote"]
    );
    let actor_overlap = check_ios(
        dir.path(),
        &plan,
        &with_manifest(
            serde_json::json!({"dataActor": {"scope": "session-reset", "sources": ["notes"]}}),
        ),
        false,
        false,
    )
    .unwrap_err();
    assert!(
        actor_overlap.contains("dataActor") && actor_overlap.contains("notes"),
        "{actor_overlap}"
    );
    // Worlds, background_tasks, and delivery.json combine with compiled app code.
    assert_eq!(
        check_ios(
            dir.path(),
            &plan,
            &with_manifest(serde_json::json!({"worlds": {"world": "game"}})),
            false,
            false
        )
        .unwrap(),
        ["notes", "addNote"]
    );
    assert_eq!(
        check_ios(
            dir.path(),
            &plan,
            &with_manifest(serde_json::json!({
                "background_tasks": [{"id": "sync", "kind": "refresh", "handler": "notes"}]
            })),
            false,
            false
        )
        .unwrap(),
        ["notes", "addNote"]
    );

    fs::write(dir.path().join("delivery.json"), "{}").unwrap();
    assert_eq!(
        check_ios(dir.path(), &plan, &plain, false, false).unwrap(),
        ["notes", "addNote"]
    );
    fs::remove_file(dir.path().join("delivery.json")).unwrap();

    // Extra source exported for another host or preview is allowed, and `uses_any` tells whether
    // this plan needs the compiled file.
    let small_plan = contract::compile(
        "component App:\n  resource a = notes() as shape string\n  view:\n    text a\n",
    )
    .unwrap();
    assert_eq!(
        check_ios(dir.path(), &small_plan, &plain, false, false).unwrap(),
        ["notes", "addNote"]
    );
    assert!(uses_any(dir.path(), &small_plan));
    let unused_plan = contract::compile(
        "component App:\n  resource a = other() as shape string\n  view:\n    text a\n",
    )
    .unwrap();
    assert!(!uses_any(dir.path(), &unused_plan));

    // Overlap with app.ts is refused.
    fs::write(
        dir.path().join("app.ts"),
        "export function notes() { return 'ts'; }\n",
    )
    .unwrap();
    let overlap = check_ios(dir.path(), &plan, &plain, false, false).unwrap_err();
    assert!(
        overlap.contains("notes") && overlap.contains("both"),
        "{overlap}"
    );
    fs::remove_file(dir.path().join("app.ts")).unwrap();

    // app.c combines with collections too.
    fs::remove_file(dir.path().join(FILE)).unwrap();
    fs::write(dir.path().join("app.c"), APP_C).unwrap();
    assert_eq!(
        check_ios(dir.path(), &plan, &plain, true, false).unwrap(),
        ["notes", "addNote"]
    );

    // Direct-only app.rs and unused-source + direct app.rs stay linked when app.ts imports
    // exact:app; app.c and app.swift beside exact:app or exact:table are refused naming the file.
    fs::remove_file(dir.path().join("app.c")).unwrap();
    for header in [
        "exact_app::export!(direct: best);\nfn best() -> f64 { 1.0 }\n",
        "exact_app::export!(Notes: desktopOnly; best);\nfn best() -> f64 { 1.0 }\n",
    ] {
        fs::write(dir.path().join(FILE), header).unwrap();
        fs::write(
            dir.path().join("app.ts"),
            "export function other() { return 'ts'; }\n",
        )
        .unwrap();
        assert!(!uses_any(dir.path(), &unused_plan));
        fs::write(
            dir.path().join("app.ts"),
            "import { best } from 'exact:app';\nexport function other() { return String(best()); }\n",
        )
        .unwrap();
        assert!(uses_any(dir.path(), &unused_plan));
    }
    fs::remove_file(dir.path().join(FILE)).unwrap();
    fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"dev.exact.x","name":"X"}}"#,
    )
    .unwrap();
    let ios16 = contract::Manifest::read(dir.path()).unwrap();
    fs::write(dir.path().join("app.c"), APP_C).unwrap();
    check_ios(dir.path(), &unused_plan, &ios16, false, false).unwrap();
    fs::remove_file(dir.path().join("app.c")).unwrap();
    fs::write(
        dir.path().join("app.swift"),
        "func best() -> Double { 1.0 }\nlet exactApp = exactExport(direct: \"best\")\n",
    )
    .unwrap();
    assert!(uses_any(dir.path(), &unused_plan));
    check_ios(dir.path(), &unused_plan, &ios16, false, false).unwrap();
    fs::remove_file(dir.path().join("app.swift")).unwrap();
}

#[cfg(target_os = "macos")]
#[test]
fn ios_simulator_bundles_a_reusable_dylib_and_device_isolates_static_objects() {
    let app = app(APP);
    let work = tempfile::tempdir().unwrap();
    let manifest = serde_json::json!({"grants": ["net.fetch http://127.0.0.1:9"]});

    let sim_build = Build {
        app: app.path(),
        manifest: &manifest,
        work: work.path().join("sim"),
        target: "aarch64-apple-ios-sim",
        minimum: "16.0",
        plan: None,
    };
    let first = work.path().join("First.app");
    let second = work.path().join("Second.app");
    sim_build.bundle(&first).unwrap();
    sim_build.bundle(&second).unwrap();
    let dylib = first.join(IOS_BUNDLED);
    assert!(dylib.is_file());
    assert_eq!(
        fs::read(&dylib).unwrap(),
        fs::read(second.join(IOS_BUNDLED)).unwrap()
    );
    let exported = crate::run(
        "xcrun",
        &strings(&["nm", "-gUj", &dylib.display().to_string()]),
    )
    .unwrap();
    assert_eq!(
        exported.lines().collect::<Vec<_>>(),
        ["_exact_app_libraries"]
    );

    let device_build = Build {
        app: app.path(),
        manifest: &manifest,
        work: work.path().join("device"),
        target: "aarch64-apple-ios",
        minimum: "16.0",
        plan: None,
    };
    for release in [false, true] {
        let objs = device_build.objects(release).unwrap();
        let (entry, object) = (&objs[0], &objs[1]);
        assert!(entry.is_file());
        let names = crate::run(
            "xcrun",
            &strings(&["nm", "-gUj", &object.display().to_string()]),
        )
        .unwrap();
        let mut names: Vec<_> = names.lines().collect();
        names.sort_unstable();
        assert_eq!(names, ["_exact_library_rust", "_rust_eh_personality"]);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn a_development_library_is_signed_and_names_what_it_was_compiled_from() {
    let app = app(&APP.replace(
        "use exact_app::Error;",
        "use exact_app::Error;\n#[path = \"shared part.rs\"]\nmod shared;",
    ));
    let app = app.path().canonicalize().unwrap();
    fs::write(app.join("shared part.rs"), "").unwrap();
    let work = tempfile::tempdir().unwrap();
    let build = Build {
        app: &app,
        manifest: &serde_json::Value::Null,
        work: work.path().to_owned(),
        target: &format!("{}-apple-darwin", std::env::consts::ARCH),
        minimum: "14.0",
        plan: None,
    };
    let bundle = work.path().join("A.app");
    let files = build.bundle(&bundle).unwrap();
    assert!(files.contains(&app.join("shared part.rs")), "{files:?}");
    let library = bundle.join(BUNDLED).display().to_string();
    crate::run("codesign", &strings(&["--verify", "--strict", &library])).unwrap();
}

#[cfg(target_os = "macos")]
#[test]
fn ios_simulator_and_device_build_c_and_swift_with_minimum_os_checks() {
    let plan = notes_plan();
    let c_manifest = serde_json::json!({"grants": ["net.fetch http://127.0.0.1:9"]});
    let swift_manifest = serde_json::json!({
        "grants": ["net.fetch http://127.0.0.1:9"],
        "host": {"ios": {"minimumOS": "16.0"}}
    });
    for (file, body, minimum, manifest, expected_sym) in [
        ("app.c", APP_C, "16.0", &c_manifest, "_exact_library_c"),
        (
            "app.swift",
            APP_SWIFT,
            "16.0",
            &swift_manifest,
            "_exact_library_swift",
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("app.contract"), APP_CONTRACT).unwrap();
        fs::write(dir.path().join(file), body).unwrap();
        if file == "app.swift" {
            // Omitting host.ios.minimumOS defaults to iOS 16.0, which app.swift now supports.
            assert_eq!(
                check_ios(
                    dir.path(),
                    &plan,
                    &contract::Manifest::default(),
                    false,
                    false,
                )
                .unwrap(),
                ["notes", "addNote"]
            );
            fs::write(
                dir.path().join("app.json"),
                r#"{"app":{"id":"dev.exact.sw","name":"Sw"},"host":{"ios":{"minimumOS":"15.0"}}}"#,
            )
            .unwrap();
            let ios15 = contract::Manifest::read(dir.path()).unwrap();
            let err15 = check_ios(dir.path(), &plan, &ios15, false, false).unwrap_err();
            assert!(
                err15.contains("host.ios.minimumOS") && err15.contains("16.0"),
                "{err15}"
            );
            fs::write(
                dir.path().join("app.json"),
                r#"{"app":{"id":"dev.exact.sw","name":"Sw"},"host":{"ios":{"minimumOS":"16.0"}}}"#,
            )
            .unwrap();
        }
        let parsed = if file == "app.swift" {
            contract::Manifest::read(dir.path()).unwrap()
        } else {
            contract::Manifest::default()
        };
        assert_eq!(
            check_ios(dir.path(), &plan, &parsed, false, false).unwrap(),
            ["notes", "addNote"]
        );

        let work = tempfile::tempdir().unwrap();
        let sim_build = Build {
            app: dir.path(),
            manifest,
            work: work.path().join("sim"),
            target: "aarch64-apple-ios-sim",
            minimum,
            plan: None,
        };
        let bundle = work.path().join("Sim.app");
        let files = sim_build.bundle(&bundle).unwrap();
        let canonical = dir.path().canonicalize().unwrap().join(file);
        assert!(
            files
                .iter()
                .filter_map(|p| p.canonicalize().ok())
                .any(|p| p == canonical),
            "{file}: {files:?}"
        );
        let dylib = bundle.join(IOS_BUNDLED);
        assert!(dylib.is_file(), "{file}: missing dylib");
        let exported = crate::run(
            "xcrun",
            &strings(&["nm", "-gUj", &dylib.display().to_string()]),
        )
        .unwrap();
        assert_eq!(
            exported.lines().collect::<Vec<_>>(),
            ["_exact_app_libraries"],
            "{file}"
        );

        let device_build = Build {
            app: dir.path(),
            manifest,
            work: work.path().join("device"),
            target: "aarch64-apple-ios",
            minimum,
            plan: None,
        };
        let objs = device_build.objects(true).unwrap();
        let (entry, object) = (&objs[0], &objs[1]);
        assert!(entry.is_file(), "{file}: missing entry");
        let names = crate::run(
            "xcrun",
            &strings(&["nm", "-gUj", &object.display().to_string()]),
        )
        .unwrap();
        assert_eq!(names.lines().collect::<Vec<_>>(), [expected_sym], "{file}");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn resident_preflight_and_check_enforce_app_swift_minimum_os_and_stamp_plist() {
    use crate::build::resident::{InteractiveHost, Resident};
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("app.contract"),
        "component App:\n  resource greeting = notes() as shape string\n  resource extra = addNote() as shape string\n  view:\n    text greeting\n",
    )
    .unwrap();
    fs::write(dir.path().join("app.swift"), APP_SWIFT).unwrap();

    // Resident::check and Resident::preflight refuse app.swift below iOS 16.0, and accept default
    // (16.0) or explicit >= 16.0.
    fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"dev.exact.swift.resident","name":"SwiftResident"},"host":{"ios":{"minimumOS":"15.0"}}}"#,
    )
    .unwrap();
    let check_err = Resident::check("test-swift", dir.path())
        .unwrap_err()
        .to_string();
    assert!(
        check_err.contains("host.ios.minimumOS") && check_err.contains("16.0"),
        "Resident::check should refuse app.swift below iOS 16.0: {check_err}"
    );
    let preflight_err = Resident::preflight_interactive("test-swift", dir.path())
        .unwrap_err()
        .to_string();
    assert!(
        preflight_err.contains("host.ios.minimumOS") && preflight_err.contains("16.0"),
        "Resident::preflight should refuse app.swift below iOS 16.0: {preflight_err}"
    );

    fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"dev.exact.swift.resident","name":"SwiftResident"}}"#,
    )
    .unwrap();
    Resident::check("test-swift", dir.path()).unwrap();
    let preview = Resident::preflight_interactive("test-swift", dir.path()).unwrap();
    assert!(
        matches!(preview.host, InteractiveHost::Resident),
        "expected Resident host for app.swift, got {:?}",
        preview.host
    );
    let manifest = contract::Manifest::read(dir.path()).unwrap();
    assert_eq!(
        exact_apple_stamp::plist::minimum_os(
            &manifest,
            Some(exact_apple_stamp::plist::LINKED_MINIMUM),
        )
        .unwrap(),
        "16.0"
    );

    // A sibling `.swift` file beside `app.swift` is compiled alongside it, and `code.swift`
    // Info.plist + entitlements entries propagate cleanly into iOS stamping.
    fs::write(dir.path().join("Helper.swift"), "struct Helper {}\n").unwrap();
    Resident::check("test-swift", dir.path()).unwrap();
    let preview_sib = Resident::preflight_interactive("test-swift", dir.path()).unwrap();
    assert!(matches!(preview_sib.host, InteractiveHost::Resident));

    fs::write(
        dir.path().join("app.json"),
        r#"{
            "app": {"id": "dev.exact.swift.resident", "name": "SwiftResident"},
            "code": {
                "swift": {
                    "infoPlist": {"NSHealthShareUsageDescription": "Read workouts"},
                    "entitlements": {"com.apple.developer.healthkit": true}
                }
            }
        }"#,
    )
    .unwrap();
    let health_manifest = contract::Manifest::read(dir.path()).unwrap();
    let ios_keys = exact_apple_stamp::plist::ios_info_keys(&health_manifest.json).unwrap();
    assert_eq!(
        ios_keys.get("NSHealthShareUsageDescription"),
        Some(&serde_json::Value::String("Read workouts".into()))
    );
    let ents = exact_apple_stamp::plist::Entitlements::new(
        &health_manifest,
        "dev.exact.swift.resident",
        exact_apple_stamp::SdkTarget::Device,
        false,
        false,
        false,
    );
    let ents_xml = ents.plist(false);
    assert!(
        ents_xml.contains("<key>com.apple.developer.healthkit</key><true/>"),
        "expected HealthKit entitlement in iOS entitlements plist:\n{ents_xml}"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn mixed_rust_and_c_link_and_bundle_on_macos_and_ios() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("app.contract"), APP_CONTRACT).unwrap();
    fs::write(
        dir.path().join("app.rs"),
        r#"use exact_app::Error;
#[derive(Default)]
struct RustPart;
exact_app::export!(RustPart: notes);
impl RustPart {
    async fn notes(&self) -> Result<String, Error> { Ok("from-rust".into()) }
}
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.c"),
        r#"#include "exact_types.h"
typedef struct { int unused; } CPart;
static void addNote(CPart *app, exact_call *call) {
    (void)app;
    exact_answer_addNote(call, exact_str_lit("from-c"));
}
EXACT_EXPORT(CPart, addNote);
"#,
    )
    .unwrap();

    let manifest = serde_json::json!({"grants": ["net.fetch http://127.0.0.1:4799"]});
    let work = tempfile::tempdir().unwrap();
    let mac_target = format!("{}-apple-darwin", std::env::consts::ARCH);
    let mac = Build {
        app: dir.path(),
        manifest: &manifest,
        work: work.path().join("mac"),
        target: &mac_target,
        minimum: "14.0",
        plan: None,
    };
    let objs = mac.objects(true).unwrap();
    assert_eq!(objs.len(), 3, "entry.o + rust.o + c.o: {objs:?}");
    let dylib = mac.compile_bundle().unwrap();
    let exported = crate::run(
        "xcrun",
        &strings(&["nm", "-gUj", &dylib.library.display().to_string()]),
    )
    .unwrap();
    assert_eq!(
        exported.lines().collect::<Vec<_>>(),
        ["_exact_app_libraries"]
    );

    let ios = Build {
        app: dir.path(),
        manifest: &manifest,
        work: work.path().join("ios"),
        target: "aarch64-apple-ios-sim",
        minimum: "16.0",
        plan: None,
    };
    let ios_bundle = ios.compile_bundle().unwrap();
    assert!(ios_bundle.library.is_file());
}

#[cfg(target_os = "macos")]
#[test]
fn app_cpp_links_and_bundles_on_macos_and_ios() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("app.contract"), APP_CONTRACT).unwrap();
    fs::write(
        dir.path().join("app.cpp"),
        r#"#include "exact_types.hpp"
struct CppApp {
    exact::Task<std::string> notes() { co_return std::string("from-cpp"); }
    exact::Task<std::string> addNote() { co_return std::string("added-cpp"); }
};
EXACT_EXPORT(CppApp, notes, addNote);
"#,
    )
    .unwrap();

    let manifest = serde_json::json!({"grants": ["net.fetch http://127.0.0.1:4799"]});
    let work = tempfile::tempdir().unwrap();
    let mac_target = format!("{}-apple-darwin", std::env::consts::ARCH);
    let mac = Build {
        app: dir.path(),
        manifest: &manifest,
        work: work.path().join("mac"),
        target: &mac_target,
        minimum: "14.0",
        plan: None,
    };
    let (objs, flags) = mac.objects_with_flags(true).unwrap();
    assert_eq!(objs.len(), 2, "entry.o + cpp.o: {objs:?}");
    assert!(
        flags.iter().any(|f| f == "-lc++"),
        "missing -lc++: {flags:?}"
    );
    let dylib = mac.compile_bundle().unwrap();
    let exported = crate::run(
        "xcrun",
        &strings(&["nm", "-gUj", &dylib.library.display().to_string()]),
    )
    .unwrap();
    assert_eq!(
        exported.lines().collect::<Vec<_>>(),
        ["_exact_app_libraries"]
    );

    let ios = Build {
        app: dir.path(),
        manifest: &manifest,
        work: work.path().join("ios"),
        target: "aarch64-apple-ios-sim",
        minimum: "16.0",
        plan: None,
    };
    let ios_bundle = ios.compile_bundle().unwrap();
    assert!(ios_bundle.library.is_file());
}

#[cfg(target_os = "macos")]
#[test]
fn app_zig_links_and_bundles_on_macos_and_ios() {
    if !exact_library_build::test_compiler(exact_library_build::Language::Zig) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("app.contract"), APP_CONTRACT).unwrap();
    fs::write(
        dir.path().join("app.zig"),
        r#"const exact = @import("exact_app");
pub const exact_sources = .{ "notes", "addNote" };
pub const App = struct {
    pub fn notes(_: *App, call: *exact.Call) void { call.answer("from-zig"); }
    pub fn addNote(_: *App, call: *exact.Call) void { call.answer("added-zig"); }
};
"#,
    )
    .unwrap();

    let manifest = serde_json::json!({"grants": ["net.fetch http://127.0.0.1:4799"]});
    let work = tempfile::tempdir().unwrap();
    let mac_target = format!("{}-apple-darwin", std::env::consts::ARCH);
    let mac = Build {
        app: dir.path(),
        manifest: &manifest,
        work: work.path().join("mac"),
        target: &mac_target,
        minimum: "14.0",
        plan: None,
    };
    let (objs, _flags) = mac.objects_with_flags(true).unwrap();
    assert_eq!(objs.len(), 2, "entry.o + zig.o: {objs:?}");
    let dylib = mac.compile_bundle().unwrap();
    let exported = crate::run(
        "xcrun",
        &strings(&["nm", "-gUj", &dylib.library.display().to_string()]),
    )
    .unwrap();
    assert_eq!(
        exported.lines().collect::<Vec<_>>(),
        ["_exact_app_libraries"]
    );

    let ios = Build {
        app: dir.path(),
        manifest: &manifest,
        work: work.path().join("ios"),
        target: "aarch64-apple-ios-sim",
        minimum: "16.0",
        plan: None,
    };
    let ios_bundle = ios.compile_bundle().unwrap();
    assert!(ios_bundle.library.is_file());
}

#[cfg(target_os = "macos")]
#[test]
fn app_laser_links_and_bundles_on_macos_and_ios() {
    if !exact_library_build::test_compiler(exact_library_build::Language::Laser) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("app.contract"), APP_CONTRACT).unwrap();
    fs::write(
        dir.path().join("app.lsr"),
        "use exact_app\nuse exact_types\n\nconst EXACT_SOURCES = \"notes, addNote\"\n\nrecord App:\n\t_unused: u32\n\nfn notes(edit app: App, call: u64):\n\tanswer_notes(call, \"from-laser\")\n\nfn addNote(edit app: App, call: u64):\n\tanswer_addNote(call, \"added-laser\")\n",
    )
    .unwrap();

    let manifest = serde_json::json!({"grants": ["net.fetch http://127.0.0.1:4799"]});
    let work = tempfile::tempdir().unwrap();
    let mac_target = format!("{}-apple-darwin", std::env::consts::ARCH);
    let mac = Build {
        app: dir.path(),
        manifest: &manifest,
        work: work.path().join("mac"),
        target: &mac_target,
        minimum: "14.0",
        plan: None,
    };
    let (objs, _flags) = mac.objects_with_flags(true).unwrap();
    assert_eq!(objs.len(), 2, "entry.o + laser.o: {objs:?}");
    let dylib = mac.compile_bundle().unwrap();
    let exported = crate::run(
        "xcrun",
        &strings(&["nm", "-gUj", &dylib.library.display().to_string()]),
    )
    .unwrap();
    assert_eq!(
        exported.lines().collect::<Vec<_>>(),
        ["_exact_app_libraries"]
    );

    let ios = Build {
        app: dir.path(),
        manifest: &manifest,
        work: work.path().join("ios"),
        target: "aarch64-apple-ios-sim",
        minimum: "16.0",
        plan: None,
    };
    let ios_bundle = ios.compile_bundle().unwrap();
    assert!(ios_bundle.library.is_file());
}

#[cfg(target_os = "macos")]
#[test]
fn app_blood_links_and_bundles_on_macos_and_ios() {
    if !exact_library_build::test_compiler(exact_library_build::Language::Blood) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("app.contract"), APP_CONTRACT).unwrap();
    fs::write(
        dir.path().join("app.blood"),
        "namespace app\n\npub const EXACT_SOURCES: str = \"notes, addNote\"\n\npub struct App { pub unused: u32 }\n\npub fn app_init() -> App { App { unused: 0 } }\n\npub fn notes(mut app: App, call: exact.Call) needs { exact.Host } {\n    exact_types.answer_notes(call, \"from-blood\")\n}\n\npub fn addNote(mut app: App, call: exact.Call) needs { exact.Host } {\n    exact_types.answer_addNote(call, \"added-blood\")\n}\n",
    )
    .unwrap();

    let manifest = serde_json::json!({"grants": ["net.fetch http://127.0.0.1:4799"]});
    let work = tempfile::tempdir().unwrap();
    let mac_target = format!("{}-apple-darwin", std::env::consts::ARCH);
    let mac = Build {
        app: dir.path(),
        manifest: &manifest,
        work: work.path().join("mac"),
        target: &mac_target,
        minimum: "14.0",
        plan: None,
    };
    let (objs, _flags) = mac.objects_with_flags(true).unwrap();
    assert_eq!(objs.len(), 2, "entry.o + blood.o: {objs:?}");
    let dylib = mac.compile_bundle().unwrap();
    let exported = crate::run(
        "xcrun",
        &strings(&["nm", "-gUj", &dylib.library.display().to_string()]),
    )
    .unwrap();
    assert_eq!(
        exported.lines().collect::<Vec<_>>(),
        ["_exact_app_libraries"]
    );

    let ios = Build {
        app: dir.path(),
        manifest: &manifest,
        work: work.path().join("ios"),
        target: "aarch64-apple-ios-sim",
        minimum: "16.0",
        plan: None,
    };
    let ios_bundle = ios.compile_bundle().unwrap();
    assert!(ios_bundle.library.is_file());
}

#[cfg(target_os = "macos")]
#[test]
fn app_alien_links_and_bundles_on_macos_and_ios() {
    if !exact_library_build::test_compiler(exact_library_build::Language::Alien) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("app.contract"), APP_CONTRACT).unwrap();
    fs::write(
        dir.path().join("app.aln"),
        "(import exact_app)\n(def exact-sources () -> str \"notes, addNote\")\n(def notes () -> Task (task-ok \"from-alien\"))\n(def add-note () -> Task (task-ok \"added-alien\"))\n",
    )
    .unwrap();

    let manifest = serde_json::json!({"grants": ["net.fetch http://127.0.0.1:4799"]});
    let work = tempfile::tempdir().unwrap();
    let mac_target = format!("{}-apple-darwin", std::env::consts::ARCH);
    let mac = Build {
        app: dir.path(),
        manifest: &manifest,
        work: work.path().join("mac"),
        target: &mac_target,
        minimum: "14.0",
        plan: None,
    };
    let (objs, _flags) = mac.objects_with_flags(true).unwrap();
    assert_eq!(objs.len(), 2, "entry.o + alien.o: {objs:?}");
    let dylib = mac.compile_bundle().unwrap();
    let exported = crate::run(
        "xcrun",
        &strings(&["nm", "-gUj", &dylib.library.display().to_string()]),
    )
    .unwrap();
    assert_eq!(
        exported.lines().collect::<Vec<_>>(),
        ["_exact_app_libraries"]
    );

    let ios = Build {
        app: dir.path(),
        manifest: &manifest,
        work: work.path().join("ios"),
        target: "aarch64-apple-ios-sim",
        minimum: "16.0",
        plan: None,
    };
    let ios_bundle = ios.compile_bundle().unwrap();
    assert!(ios_bundle.library.is_file());
}

#[test]
fn multi_language_compiled_apps_combine_and_name_owning_file_on_overlap() {
    let plan = contract::compile(
        "component App:\n  resource a = fromRust() as shape string\n  resource b = fromOther() as shape string\n  resource c = fromActor() as shape string\n  view:\n    column:\n      text a\n      text b\n      text c\n",
    )
    .unwrap();
    let cases = [
        ("app.cpp", "EXACT_EXPORT(App, fromOther);\n"),
        ("app.zig", "pub const exact_sources = .{\"fromOther\"};\n"),
        ("app.lsr", "const EXACT_SOURCES = \"fromOther\"\n"),
        (
            "app.blood",
            "pub const EXACT_SOURCES: str = \"fromOther\"\n",
        ),
        (
            "app.aln",
            "(import exact_app)\n(def exact-sources () -> str \"fromOther\")\n",
        ),
    ];
    for (file, code) in cases {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(file), code).unwrap();
        fs::write(
            dir.path().join("app.rs"),
            "exact_app::export!(RsApp: fromRust);\n",
        )
        .unwrap();
        fs::write(dir.path().join("delivery.json"), "{}").unwrap();
        let combined = contract::Manifest {
            json: serde_json::json!({
                "app": {"id": "dev.exact.ios.mix", "name": "IosMix"},
                "worlds": {"world": "game"},
                "dataActor": {"scope": "session-reset", "sources": ["fromActor"]}
            }),
            ..Default::default()
        };
        let owned = check_ios(dir.path(), &plan, &combined, true, true)
            .unwrap_or_else(|e| panic!("{file}: {e}"));
        assert!(owned.iter().any(|s| s == "fromRust"), "{file}: {owned:?}");
        assert!(owned.iter().any(|s| s == "fromOther"), "{file}: {owned:?}");

        // dataActor overlap names the exact second compiled file, not `app.rs`.
        let bad = contract::Manifest {
            json: serde_json::json!({
                "app": {"id": "dev.exact.ios.mix", "name": "IosMix"},
                "dataActor": {"scope": "session-reset", "sources": ["fromOther"]}
            }),
            ..Default::default()
        };
        let err = check_ios(dir.path(), &plan, &bad, true, true).unwrap_err();
        assert!(
            err.contains(file) && err.contains("fromOther") && !err.contains("app.rs"),
            "{file}: {err}"
        );
    }
}
