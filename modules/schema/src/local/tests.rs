use super::*;
use std::fs;

mod arguments;
mod grants;
mod info_keys;
#[cfg(unix)]
mod linked;
mod linux;
mod names;
mod rust;
#[cfg(unix)]
mod rust_build;
mod window_capture;

struct App(PathBuf);
impl App {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "local-module-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        fs::create_dir(&root).unwrap();
        let app = Self(root);
        app.file(
            "app.json",
            r#"{"packages":["local/barcode","local/scanner"]}"#,
        );
        app.file("modules/barcode/module.contract", "type Code = {\n  value: string,\n  format: string,\n}\nmodule:\n  async decode(image: bytes) -> option<Code>\n");
        app.file(
            "modules/barcode/web/index.mjs",
            "export function decode() { return null }",
        );
        app.file(
            "modules/scanner/module.contract",
            r#"use Code from "local/barcode"

module:
  stream scans: Code lossless(12)
  value ready: boolean
  view barcode-scanner:
    prop paused: boolean = false
    event scanned(code: Code)
    command focus() once
"#,
        );
        app.file("modules/scanner/ios/Scanner.swift", "struct Scanner {}");
        app
    }
    fn file(&self, path: &str, value: &str) {
        let out = self.0.join(path);
        fs::create_dir_all(out.parent().unwrap()).unwrap();
        fs::write(out, value).unwrap();
    }
}
impl Drop for App {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap()
    }
}

#[test]
fn files_install_requires_private_storage_and_picker_access_on_mac() {
    let app = App::new();
    for (path, content) in install::files("files").unwrap() {
        app.file(&format!("modules/files/{path}"), &content);
    }
    let check = |target, grants| {
        app.file(
            "app.json",
            &format!(r#"{{"packages":["local/files"],"grants":[{grants}]}}"#),
        );
        release_for(&app.0, target, "clips", &["local/files"])
    };
    let both = r#""storage.files","fs.read app:/tmp""#;
    check(Target::Macos, both).unwrap();
    for (grant, missing) in [
        (r#""storage.files""#, "fs.read"),
        (r#""fs.read app:/tmp""#, "storage.files"),
    ] {
        let error = check(Target::Macos, grant).unwrap_err();
        assert!(error.contains(missing), "{error}");
    }
    for target in [Target::Ios, Target::Android, Target::Web] {
        let error = check(target, both).unwrap_err();
        assert!(error.contains("files"), "{error}");
    }
}

#[test]
fn kv_storage_install_loads_on_apple_android_and_web_with_storage_files_grant() {
    let app = App::new();
    for (path, content) in install::files("kv-storage").unwrap() {
        app.file(&format!("modules/kv-storage/{path}"), &content);
    }
    app.file(
        "app.json",
        r#"{"packages":["local/kv-storage"],"grants":["storage.files"]}"#,
    );
    for target in [Target::Ios, Target::Macos, Target::Android, Target::Web] {
        let schema = load(&app.0, "local/kv-storage", target).unwrap();
        assert_eq!(schema.package_id, "local/kv-storage");
        let names: Vec<_> = schema.operations.iter().map(|o| o.name.as_str()).collect();
        assert_eq!(names, ["getItem", "setItem", "removeItem", "listKeys"]);
        release_for(&app.0, target, "kv", &["local/kv-storage"]).unwrap();
    }
    app.file("app.json", r#"{"packages":["local/kv-storage"]}"#);
    let err = release_for(&app.0, Target::Ios, "kv", &["local/kv-storage"]).unwrap_err();
    assert!(err.contains("storage.files"), "{err}");
}

#[test]
fn type_only_import_shares_the_contract_without_pulling_in_a_provider() {
    let app = App::new();
    let barcode = load(&app.0, "local/barcode", Target::Web).unwrap();
    assert_eq!(barcode.kind, ModuleKind::AppLocal);
    assert!(matches!(
        barcode.operations[0].args[0].ty,
        TypeRef::Bytes { .. }
    ));
    assert!(matches!(
        barcode.operations[0].result,
        TypeRef::Option { .. }
    ));
    let schema = load(&app.0, "local/scanner", Target::Ios).unwrap();
    assert_eq!(schema.shapes.len(), 1);
    assert_eq!(schema.shapes[0].name, "Code");
    assert!(schema.operations.is_empty());
    assert_eq!(
        schema.streams[0].contract,
        StreamContract::Lossless { capacity: 12 }
    );
    assert_eq!(schema.published_values[0].ty, TypeRef::Bool);
    assert_eq!(schema.views[0].name, "barcode-scanner");
    // Lowering writes the default into every placement, so a provider always gets a value.
    assert!(!schema.views[0].props[0].optional);
    assert_eq!(schema.views[0].commands[0].replay, ViewReplayPolicy::Once);
    let exported: serde_json::Value =
        serde_json::from_str(&declaration(&app.0, "local/scanner").unwrap()).unwrap();
    assert_eq!(exported["shapeOrigins"]["Code"], "local/barcode");
    assert_eq!(
        exported["views"]["barcode-scanner"]["events"][0]["name"],
        "scanned"
    );
    let defaults = &exported["views"]["barcode-scanner"]["defaults"];
    assert_eq!(defaults["paused"], false);
    assert!(inputs(&app.0, "local/scanner")
        .unwrap()
        .iter()
        .any(|p| p.ends_with("barcode/module.contract")));
    assert!(load(&app.0, "local/scanner", Target::Web)
        .unwrap_err()
        .contains("web"));
}

#[test]
fn seeded_ambiguous_identity_invalid_member_and_cycles_fail_at_the_source() {
    let app = App::new();
    for id in [
        "local/../scanner",
        "@exact/barcode",
        "local//scanner",
        "local/SCANNER",
    ] {
        assert!(declaration(&app.0, id).is_err(), "{id}");
    }
    for member in [
        "async read(value: Unknown) -> string",
        "async read() -> string\n  async read() -> string",
        "stream scans: string lossless(0)",
        "stream scans(): string latest-value",
        "stream scans(key: string, key: number): string lossless(2)",
        "stream scans(key: string)more: string latest-value",
        "view wrong:\n    command focus() twice",
        "unknown read()",
    ] {
        app.file(
            "modules/barcode/module.contract",
            &format!("module:\n  {member}\n"),
        );
        let why = declaration(&app.0, "local/barcode").unwrap_err();
        assert!(why.contains("module.contract"), "{why}");
    }
    app.file(
        "modules/barcode/module.contract",
        "use Code from \"local/scanner\"\nmodule:\n  async read() -> Code\n",
    );
    assert!(declaration(&app.0, "local/scanner")
        .unwrap_err()
        .contains("cycle"));
}

#[test]
fn named_choices_reach_calls_records_and_importing_modules() {
    let app = App::new();
    let declare = |head: &str, member: &str| {
        app.file(
            "modules/barcode/module.contract",
            &format!("{head}\nmodule:\n  {member}\n"),
        );
        interface(&app.0, "local/barcode")
    };
    let mode = r#"enum Mode = "read-only" | "write""#;
    let head = format!("{mode}\ntype Code = {{ mode: Mode }}");
    let schema = declare(&head, "async open(mode: Mode) -> Code").unwrap();
    assert_eq!(schema.enums[0].name, "Mode");
    assert_eq!(schema.enums[0].members, ["read-only", "write"]);
    let copy: ModuleSchema =
        serde_json::from_str(&serde_json::to_string(&schema).unwrap()).unwrap();
    assert_eq!(copy, schema);
    let exported: Value =
        serde_json::from_str(&declaration(&app.0, "local/barcode").unwrap()).unwrap();
    assert_eq!(exported["enums"]["Mode"][0], "read-only");
    let argument = &exported["operations"][0]["options"]["mode"];
    assert_eq!(argument["type"], "enum<read-only|write>");

    // A record brings the choices that it names.
    let scanner = interface(&app.0, "local/scanner").unwrap();
    assert_eq!(scanner.enums, schema.enums);

    for (head, member, message) in [
        (
            "enum Mode = Read | Write",
            "async open() -> Mode",
            "line 1: write the choices",
        ),
        (
            r#"enum Mode = "a" | *"b""#,
            "async open() -> Mode",
            "line 1: remove `*`",
        ),
        (
            r#"enum Mode = "a|b""#,
            "async open() -> Mode",
            "distinct identifiers",
        ),
        (
            r#"enum str = "a" | "b""#,
            "async open() -> str",
            "conflicts with the generated Rust binding `str`",
        ),
        (
            "",
            r#"async open(mode: enum<"a", "b">) -> string"#,
            "name the choices above `module:`",
        ),
        ("", mode, "write `enum Mode` above `module:`"),
        (
            r#"enum Mode = "a""#,
            r#"async open(mode: Modes) -> string"#,
            "unknown named type",
        ),
        (
            mode,
            "view mode-view:\n    prop mode: Mode = \"append\"",
            "default has wrong type for mode of mode-view",
        ),
        (
            "type Mode = { name: string }",
            "view mode-view:\n    prop mode: Mode = \"write\"",
            "default has wrong type for mode of mode-view",
        ),
    ] {
        let error = declare(head, member).unwrap_err();
        assert!(error.contains(message), "{head}: {error}");
    }
    declare(mode, "view mode-view:\n    prop mode: Mode = \"write\"").unwrap();

    let import = |default: &str| {
        app.file(
            "modules/scanner/module.contract",
            &format!("use Mode from \"local/barcode\"\nmodule:\n  view scan-view:\n    prop mode: Mode = {default}\n"),
        );
        interface(&app.0, "local/scanner")
    };
    import("\"write\"").unwrap();
    let error = import("\"append\"").unwrap_err();
    assert!(error.contains("mode of scan-view"), "{error}");
}

#[cfg(unix)]
#[test]
fn seeded_symlink_and_unlisted_package_cannot_supply_a_provider() {
    let app = App::new();
    let entry = app.0.join("modules/barcode/web/index.mjs");
    fs::remove_file(&entry).unwrap();
    std::os::unix::fs::symlink(app.0.join("app.json"), &entry).unwrap();
    assert!(load(&app.0, "local/barcode", Target::Web).is_err());
    app.file("app.json", r#"{"packages":[]}"#);
    assert!(load(&app.0, "local/scanner", Target::Ios).is_err());
}

#[test]
fn platform_dependencies_are_inputs_and_permissions_need_app_approval() {
    let app = App::new();
    for name in [
        "Reader.kt",
        "Library.jar",
        "Camera.aar",
        "AndroidManifest.xml",
    ] {
        app.file(&format!("modules/barcode/android/{name}"), "");
    }
    let mut schema = load(&app.0, "local/barcode", Target::Android).unwrap();
    let name = "android.permission.CAMERA".to_owned();
    let requests = BTreeSet::from([(name.clone(), "Camera.aar!/AndroidManifest.xml".into())]);
    assert!(android_permissions(&app.0, &mut schema, &requests).is_err());
    app.file(
        "app.json",
        r#"{"packages":["local/barcode"],"android":{"permissions":["android.permission.CAMERA"]}}"#,
    );
    android_permissions(&app.0, &mut schema, &requests).unwrap();
    assert!(schema.slices[0]
        .contributions
        .contains(&BundleContribution::AndroidPermission { name }));
    let files = inputs(&app.0, "local/barcode").unwrap();
    for name in [
        "Reader.kt",
        "Library.jar",
        "Camera.aar",
        "AndroidManifest.xml",
    ] {
        assert!(files.iter().any(|p| p.ends_with(name)));
    }
}

#[test]
fn unused_implementations_stay_out_of_the_target_record_and_changed_libraries_require_rebuild() {
    let app = App::new();
    let apple = "modules/scanner/ios/SDK/Camera/Sources/Camera.swift";
    app.file(apple, "// first");
    let id = "local/scanner";
    let record = || release_for(&app.0, Target::Ios, "shop", &[id]).unwrap();
    let first = record();
    assert!(first
        .surface
        .entries
        .iter()
        .any(|r| r.symbol_name == "barcode-scanner"));
    assert!(!first
        .surface
        .entries
        .iter()
        .any(|r| r.package_id == "local/barcode"));
    app.file("modules/scanner/android/Other.kt", "// unrelated");
    assert_eq!(first, record());
    // The browser provider is ambiguous. This must not change a signed iOS build.
    app.file("modules/scanner/web/index.ts", "");
    app.file("modules/scanner/web/index.mjs", "");
    assert_eq!(first, record());
    assert!(load(&app.0, id, Target::Web).is_err());
    app.file(apple, "// second");
    assert!(first.check(&record()).is_err());
    let mut dropped = first.clone();
    dropped.surface.entries.clear();
    assert!(first.check(&dropped).is_ok());
    let mut private = first.clone();
    let mut symbol = private.surface.entries.first().unwrap().clone();
    symbol.symbol_name = "private".into();
    private.surface.entries.insert(symbol);
    assert!(first.check(&private).is_err());
    let mut extension = first.clone();
    extension.surface.artifact_id = "widget".into();
    assert!(first.check(&extension).is_err());
}

#[test]
fn a_changed_shader_or_header_requires_a_new_binary() {
    let app = App::new();
    for name in ["apple/Wave.metal", "ios/Dots.h"] {
        let file = format!("modules/scanner/{name}");
        let record = |text: &str| {
            app.file(&file, text);
            release_for(&app.0, Target::Ios, "shop", &["local/scanner"]).unwrap()
        };
        let first = record("// first");
        assert!(first.check(&record("// first")).is_ok());
        assert!(first.check(&record("// second")).is_err(), "{name}");
    }
    fs::create_dir(app.0.join("modules/scanner/ios/Blur.metal")).unwrap();
    assert!(release_for(&app.0, Target::Ios, "shop", &["local/scanner"]).is_err());
}

#[test]
fn imported_interfaces_are_validated_even_without_a_provider() {
    let app = App::new();
    app.file(
        "modules/barcode/module.contract",
        "type Code = {value: string}\nmodule:\n  async broken() -> Missing\n",
    );
    assert!(interface(&app.0, "local/scanner").is_err());
    assert_eq!(kotlin_package("when"), "exact.local.`when`");
}

#[cfg(unix)]
#[test]
fn versioned_framework_aliases_are_local_and_part_of_the_receipt() {
    use std::os::unix::fs::symlink;
    let app = App::new();
    let base = "modules/scanner/macos/Frameworks/macosx/Camera.framework";
    app.file("modules/scanner/macos/Camera.swift", "// adapter");
    for version in ["A", "B"] {
        app.file(&format!("{base}/Versions/{version}/Camera"), "image");
        app.file(
            &format!("{base}/Versions/{version}/Resources/Info.plist"),
            "resource",
        );
    }
    let dir = app.0.join(base);
    let current = dir.join("Versions/Current");
    symlink("A", &current).unwrap();
    for name in ["Camera", "Resources"] {
        symlink(format!("Versions/Current/{name}"), dir.join(name)).unwrap();
    }
    let record = || release_for(&app.0, Target::Macos, "shop", &["local/scanner"]);
    let first = record().unwrap();
    for alias in ["B", "Missing", "../../..", "../Versions/A"] {
        fs::remove_file(&current).unwrap();
        symlink(alias, &current).unwrap();
        if alias == "B" {
            assert!(first.check(&record().unwrap()).is_err());
        } else {
            assert!(record().is_err(), "{alias}");
        }
    }
    fs::remove_file(&current).unwrap();
    symlink("A", &current).unwrap();
    fs::remove_file(dir.join("Camera")).unwrap();
    symlink("Versions/A/Camera", dir.join("Camera")).unwrap();
    assert!(record().is_err());
}

#[test]
fn removing_a_swift_dependency_preserves_the_remaining_pins() {
    let app = App::new();
    let record = || release_for(&app.0, Target::Ios, "shop", &["local/scanner"]).unwrap();
    let file = "modules/Package.resolved";
    app.file("modules/scanner/ios/SDK/Camera/Package.swift", "// package");
    app.file(file,r#"{"pins":[{"identity":"vendor","state":{"revision":"abc"}},{"identity":"other","state":{"revision":"x"}}]}"#);
    let linked = record();
    app.file(
        file,
        r#"{"pins":[{"identity":"vendor","state":{"revision":"abc"}}]}"#,
    );
    assert!(linked.check(&record()).is_ok());
    app.file(
        file,
        r#"{"pins":[{"identity":"vendor","state":{"revision":"xyz"}}]}"#,
    );
    assert!(linked.check(&record()).is_err());
}

#[test]
fn android_library_source_and_locks_are_selected_but_gradle_outputs_are_not() {
    let app = App::new();
    let id = "local/barcode";
    let src = "modules/barcode/android/SDK";
    app.file("modules/barcode/android/Barcode.kt", "// adapter");
    let record = || release_for(&app.0, Target::Android, "shop", &[id]).unwrap();
    let baseline = record();
    for file in [
        "build.gradle.kts",
        "gradle.lockfile",
        "gradle/verification-metadata.xml",
        "src/main/java/app/Decoder.java",
    ] {
        app.file(&format!("{src}/{file}"), "pinned");
        assert!(
            inputs(&app.0, id)
                .unwrap()
                .iter()
                .any(|p| p.ends_with(file)),
            "{file}"
        );
    }
    let linked = record();
    assert!(baseline.check(&linked).is_err());
    app.file(&format!("{src}/build/outputs/classes.jar"), "temporary");
    app.file(&format!("{src}/.gradle/lock"), "temporary");
    assert_eq!(linked, record());
    app.file(
        &format!("{src}/src/main/java/com/build/Decoder.java"),
        "source",
    );
    assert!(linked.check(&record()).is_err());
    let linked = record();
    app.file(&format!("{src}/gradle.lockfile"), "changed");
    assert!(linked.check(&record()).is_err());
}

#[test]
fn apple_receipt_includes_only_the_used_permission_purposes_and_schemes() {
    let app = App::new();
    app.file(
        "modules/scanner/module.contract",
        "module:\n  requires media.camera\n  requires auth.redirect\n  present scan() -> string\n",
    );
    let manifest = |camera: &str, microphone: &str, scheme: &str| {
        let doc = serde_json::json!({
            "packages":["local/scanner"],"grants":["media.camera","auth.redirect"],
            "host":{"ios":{"urlSchemes":[scheme]}},
            "apple":{"permissions":{"NSCameraUsageDescription":camera,"NSMicrophoneUsageDescription":microphone}}
        });
        app.file("app.json", &doc.to_string());
    };
    let record = || release_for(&app.0, Target::Ios, "shop", &["local/scanner"]);
    manifest("Scan", "Input", "auth");
    let linked = record().unwrap();
    manifest("Scan", "Updated", "auth");
    assert_eq!(linked, record().unwrap());
    manifest("Scan", "Input", "changed");
    assert!(linked.check(&record().unwrap()).is_err());
    manifest("Other", "Input", "auth");
    assert!(linked.check(&record().unwrap()).is_err());
    manifest("", "Input", "auth");
    assert!(record().unwrap_err().contains("NSCameraUsageDescription"));
    manifest("Scan", "Input", "");
    assert!(record().unwrap_err().contains("host.ios.urlSchemes"));
}

#[test]
fn a_new_protocol_or_changed_destination_needs_a_new_native_release() {
    let app = App::new();
    let put = |routes: Value| {
        app.file(
            "app.json",
            &serde_json::json!({
                "packages":["local/scanner","local/barcode"], "protocol_handlers":routes
            })
            .to_string(),
        )
    };
    let record = || release_for(&app.0, Target::Ios, "shop", &["local/scanner"]);
    let original = record().unwrap();
    put(serde_json::json!([{"protocol":"Shop+Demo","url":"/receipt?from=%s"}]));
    let linked = record().unwrap();
    assert!(original.check(&linked).is_err());
    assert!(linked.check(&original).is_ok());
    put(serde_json::json!([{"protocol":"shop+demo","url":"/receipt?from=%s"}]));
    linked.check(&record().unwrap()).unwrap();
    put(serde_json::json!([{"protocol":"shop+demo","url":"/order/%s"}]));
    assert!(linked.check(&record().unwrap()).is_err());
    for bad in [
        "//domain/%s",
        "/open/%s#fragment",
        "/empty",
        "/%s/%s",
        "/\n%s",
    ] {
        put(serde_json::json!([{"protocol":"demo","url":bad}]));
        assert!(record().is_err(), "{bad:?}");
    }
    put(serde_json::json!([{"protocol":"Demo","url":"/%s"},{"protocol":"demo","url":"/other/%s"}]));
    assert!(record().is_err());
    put(serde_json::json!([{"protocol":"shop","url":"/%s","distribution_only":true}]));
    original.check(&record().unwrap()).unwrap();
}

#[test]
fn callback_schemes_are_disjoint_from_app_navigation() {
    let app = App::new();
    app.file(
        "modules/scanner/module.contract",
        "module:\n  requires auth.redirect\n  present scan() -> string\n",
    );
    app.file("modules/scanner/macos/Scanner.swift", "struct Scanner {}");
    for target in [Target::Ios, Target::Macos] {
        let record = |scheme: &str| {
            let doc = serde_json::json!({
                "packages":["local/scanner"],"grants":["auth.redirect"],
                "host":{(target.as_str()):{"urlSchemes":[scheme]}},
                "protocol_handlers":[{"protocol":"ret","url":"/callback/%s"},{"protocol":"shop","url":"/nav/%s"}]
            });
            app.file("app.json", &doc.to_string());
            release_for(&app.0, target, "shop", &["local/scanner"])
        };
        for invalid in ["http", "HTTPS", "auth/return", "1auth", ""] {
            assert!(record(invalid).is_err(), "{invalid:?}");
        }
        let linked = record("RET").unwrap();
        assert_eq!(
            linked.protocol_routes,
            BTreeMap::from([("shop".into(), "/nav/%s".into())])
        );
        assert_eq!(linked, record("ret").unwrap());
    }
}

#[test]
fn shared_swift_sources_bind_both_apple_receipts_and_neither_other_host() {
    let app = App::new();
    let id = "local/scanner";
    let record = |target| release_for(&app.0, target, "shop", &[id]).unwrap();
    app.file("modules/scanner/android/Scan.kt", "// Android");
    app.file("modules/scanner/web/index.mjs", "export {}");
    let android = record(Target::Android);
    let web = record(Target::Web);
    app.file("modules/scanner/apple/Code.swift", "// one");
    let ios = record(Target::Ios);
    let mac = record(Target::Macos);
    let ios_schema = load(&app.0, id, Target::Ios).unwrap();
    assert_eq!(
        ios_schema.slices[0].adapter_sources(Target::Ios).unwrap(),
        ["apple/Code.swift", "ios/Scanner.swift"]
    );
    app.file("modules/scanner/apple/Code.swift", "// two");
    assert!(ios.check(&record(Target::Ios)).is_err());
    assert!(mac.check(&record(Target::Macos)).is_err());
    assert_eq!(android, record(Target::Android));
    assert_eq!(web, record(Target::Web));
    app.file(
        "modules/scanner/apple/Scanner.swift",
        "// duplicate basename",
    );
    assert!(load(&app.0, id, Target::Ios).is_err());
    assert!(load(&app.0, id, Target::Macos).is_ok());
}

#[test]
fn another_source_file_for_a_host_leaves_the_declaration_as_it_is() {
    let app = App::new();
    let id = "local/scanner";
    app.file("modules/scanner/macos/Scanner.swift", "struct Scanner {}");
    let before = declaration(&app.0, id).unwrap();
    app.file("modules/scanner/macos/Table.swift", "struct Table {}");
    assert_eq!(declaration(&app.0, id).unwrap(), before);
    app.file("modules/scanner/android/Scan.kt", "// Android");
    assert_ne!(declaration(&app.0, id).unwrap(), before);
}

#[test]
fn seeded_a_refused_operation_says_what_would_work() {
    let app = App::new();
    app.file("app.json", r#"{"packages":["local/board"]}"#);
    app.file("modules/board/windows/lib.rs", "");
    app.file(
        "modules/board/module.contract",
        "module:\n  requires clipboard.write\n  async copy(text: string) -> bool\n  async names() -> bytes\n",
    );
    let mut board = load(&app.0, "local/board", Target::Windows).unwrap();
    let error = crate::codegen::generate_windows(&board).unwrap_err();
    assert!(error.contains("names. Return a scalar"), "{error}");
    assert!(!error.contains("grants"), "{error}");
    board.operations.retain(|op| op.name == "copy");
    crate::codegen::generate_windows(&board).unwrap();
    board.operations[0].grants = board.slices[0].grants.clone();
    let error = crate::codegen::generate_windows(&board).unwrap_err();
    assert!(error.contains("whole module"), "{error}");
}

#[test]
fn seeded_streams_take_arguments_except_on_tvos() {
    let app = App::new();
    app.file("app.json", r#"{"packages":["local/board"]}"#);
    app.file("modules/board/windows/lib.rs", "");
    let declare = |members: &str| {
        let text = format!("module:\n{members}");
        app.file("modules/board/module.contract", &text);
        load(&app.0, "local/board", Target::Windows)
    };
    let board = declare("  stream presses(keys: string): number lossless(4)\n").unwrap();
    let api = crate::codegen::generate_windows(&board).unwrap();
    let opens = "fn presses(&mut self, context: &Context, args: PressesArgs, sender: Sender<f64>) -> Result<(), String>;";
    assert!(api.contains(opens), "{api}");
    let linux = crate::codegen::generate_linux(&board).unwrap();
    assert!(linux.contains(opens) && linux.contains("providers::Sender;"));
    let value = declare("  value ready: bool\n").unwrap();
    for api in [
        crate::codegen::generate_windows(&value),
        crate::codegen::generate_linux(&value),
    ] {
        assert!(api.unwrap_err().contains("`latest-value` stream"));
    }
    let error =
        crate::codegen::generate_windows(&declare("  stream rows: bytes latest-value\n").unwrap());
    assert!(error.unwrap_err().contains("Return a scalar"));

    // The adapter of tvOS reads no arguments. The build says so.
    declare("  stream presses(keys: string): number lossless(4)\n").unwrap();
    for target in [
        Target::Android,
        Target::Linux,
        Target::Tvos,
        Target::Web,
        Target::Ios,
        Target::Macos,
    ] {
        let (path, reads) = match target {
            Target::Web => ("web/index.js", true),
            Target::Android => ("android/Board.kt", true),
            Target::Linux => ("linux/lib.rs", true),
            Target::Tvos => ("tvos/Board.swift", false),
            _ => ("apple/Board.swift", true),
        };
        app.file(&format!("modules/board/{path}"), "");
        let refusal = format!("cannot take stream arguments on {}", target.as_str());
        match load(&app.0, "local/board", target) {
            Ok(_) => assert!(reads, "{refusal}"),
            Err(error) => assert!(!reads && error.contains(&refusal), "{error}"),
        }
    }
}

#[test]
fn seeded_a_view_command_answers_once_on_each_view_host() {
    let app = App::new();
    app.file("app.json", r#"{"packages":["local/ink"]}"#);
    for path in [
        "web/index.js",
        "android/Ink.kt",
        "linux/lib.rs",
        "apple/Ink.swift",
        "tvos/Ink.swift",
    ] {
        app.file(&format!("modules/ink/{path}"), "");
    }
    let declare = |command: &str| {
        let text = format!(
            "type UndoResult = {{ changed: boolean, remaining: number }}\nmodule:\n  view ink-canvas:\n    {command}\n"
        );
        app.file("modules/ink/module.contract", &text);
    };
    let slice = |schema: &ModuleSchema| {
        crate::digest::target_schema_digest(schema, "default", "core", Target::Web).unwrap()
    };
    declare("command undo() once");
    let unit = load(&app.0, "local/ink", Target::Web).unwrap();
    // An answer adds nothing to the declaration of a command without one.
    let exported = serde_json::to_value(&unit.views[0].commands[0]).unwrap();
    assert_eq!(
        exported,
        serde_json::json!({"name":"undo","args":[],"replay":"once","doc":""})
    );
    load(&app.0, "local/ink", Target::Ios).unwrap();

    declare("command undo() -> UndoResult once");
    let ink = load(&app.0, "local/ink", Target::Web).unwrap();
    assert_eq!(
        ink.views[0].commands[0].result,
        TypeRef::Named {
            name: "UndoResult".into()
        }
    );
    assert_ne!(slice(&unit), slice(&ink));
    let types = crate::codegen::reachable_types(&ink, &["core"]);
    assert_eq!(types.shapes[0].name, "UndoResult");
    for target in [
        Target::Ios,
        Target::Macos,
        Target::Web,
        Target::Android,
        Target::Linux,
    ] {
        load(&app.0, "local/ink", target).unwrap();
    }

    let error = load(&app.0, "local/ink", Target::Tvos).unwrap_err();
    assert!(
        error.contains("`ink-canvas.undo` cannot answer its caller on tvos"),
        "{error}"
    );

    for (wrong, message) in [
        ("command undo() -> UndoResult replay-safe", "runs once"),
        ("command undo() -> UndoResult", "runs once"),
        ("command undo() -> unit once", "omit `-> unit`"),
        ("command undo() -> unit  once", "omit `-> unit`"),
        ("command undo() -> Missing once", "Missing"),
    ] {
        declare(wrong);
        let error = load(&app.0, "local/ink", Target::Web).unwrap_err();
        assert!(error.contains(message), "{wrong}: {error}");
    }
    // A package that states its schema in Rust meets the same rule.
    let mut replayed = ink;
    replayed.views[0].commands[0].replay = ViewReplayPolicy::ReplaySafe;
    let errors = replayed.validate().unwrap_err();
    assert_eq!(errors[0].code, "module.schema.view-command-answer");
}

#[test]
fn answering_view_commands_must_fit_the_swift_view() {
    let app = App::new();
    app.file("app.json", r#"{"packages":["local/ink"]}"#);
    app.file("modules/ink/apple/Ink.swift", "");
    app.file("modules/ink/web/index.js", "");
    let declare = |command: &str| {
        app.file(
            "modules/ink/module.contract",
            &format!("module:\n  view ink-canvas:\n    event tick()\n    command {command} once\n"),
        );
    };
    for name in [
        "destroy",
        "view",
        "Props",
        "emitTick",
        "keyView",
        "viewController",
        "contentScrollView",
        "containerAutoresizingMask",
    ] {
        declare(&format!("{name}() -> boolean"));
        for target in [Target::Ios, Target::Macos] {
            let result = load(&app.0, "local/ink", target);
            if matches!(
                (target, name),
                (Target::Ios, "keyView")
                    | (
                        Target::Macos,
                        "viewController" | "contentScrollView" | "containerAutoresizingMask"
                    )
            ) {
                result.unwrap();
            } else {
                let reason = result.unwrap_err();
                assert!(
                    reason.contains(&format!("ink-canvas.{name}")) && reason.contains("Rename"),
                    "{reason}"
                );
            }
        }
        load(&app.0, "local/ink", Target::Web).unwrap();
    }
    for signature in [
        "destroy()",
        "destroy(id: string) -> boolean",
        "update() -> boolean",
        "emitTick(self: string) -> boolean",
    ] {
        declare(signature);
        load(&app.0, "local/ink", Target::Ios).unwrap();
    }
}

#[test]
fn seeded_the_answer_of_a_view_command_reserves_names_as_a_result_does() {
    let refusal = |name: &str, answer: &str| {
        meter_schema(&format!(
            "type {name} = {{ text: string }}\nmodule:\n  view ink-canvas:\n    command undo() -> {answer} once\n"
        ))
        .validate()
        .err()
        .map(|errors| errors[0].path.clone())
    };
    for (name, answer) in [
        ("Option", "Option?"),
        ("Vec", "Vec[]"),
        ("Default", "Default"),
    ] {
        assert_eq!(refusal(name, answer), Some(format!("shapes.{name}")));
    }
    // The generated code does not name these types here.
    assert_eq!(refusal("Option", "Option"), None);
    assert_eq!(refusal("Vec", "Vec"), None);
}

fn meter_schema(source: &str) -> ModuleSchema {
    let mut schema = parse::read(source, "local/meter").unwrap().0.schema;
    schema.providers[0].targets = crate::tests::all_targets(&Target::ALL);
    schema
}

#[test]
fn installed_web_providers_follow_their_inputs() {
    let dir = tempfile::tempdir().unwrap();
    for (file, source) in install::files("gamepad").unwrap() {
        let path = dir.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, source).unwrap();
    }
    let gamepad = dir.path().join("web/shortcuts.test.mjs");
    fs::copy("src/local/install/gamepad/shortcuts.mjs", &gamepad).unwrap();
    let output = std::process::Command::new("bun")
        .args([
            "test",
            "./src/local/install/speech-synthesis/range.test.mjs",
            "./src/local/install/audio/transport.test.mjs",
            "./src/local/install/kv-storage/storage.test.mjs",
            "./src/local/install/midi/input.test.mjs",
            "./src/local/install/microphone/tap.test.mjs",
            "./src/local/install/speech/listen.test.mjs",
            "./src/local/install/camera/preview.test.mjs",
        ])
        .arg(gamepad)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
}

#[test]
fn switching_to_a_read_changes_both_digests_but_keeps_the_provider_signature() {
    let app = App::new();
    let projection = |kind: &str| {
        app.file(
            "modules/barcode/module.contract",
            &format!(
                "type Code = {{ text: string }}\nmodule:\n  {kind} decode(image: string) -> Code\n"
            ),
        );
        let schema = load(&app.0, "local/barcode", Target::Web).unwrap();
        (
            declaration(&app.0, "local/barcode").unwrap(),
            crate::digest::target_schema_digest(&schema, "default", "core", Target::Web).unwrap(),
            codegen::generate_swift6(&schema, "core", "ExactModules").unwrap(),
        )
    };
    let send = projection("async");
    let read = projection("read");
    assert_ne!(send.0, read.0);
    assert_ne!(send.1, read.1);
    assert_eq!(send.2, read.2);
    let schema = interface(&app.0, "local/barcode").unwrap();
    assert_eq!(codegen::generate_vocab_and_docs(&schema).0[0].kind, "read");
    assert!(!codegen::generate_typescript_dts(&schema)
        .content
        .contains("function decode"));
    app.file(
        "modules/barcode/module.contract",
        "module:\n  read erase() -> unit\n",
    );
    let error = interface(&app.0, "local/barcode").unwrap_err();
    assert!(error.contains("erase") && error.contains("unit"), "{error}");
}

#[test]
fn stream_keys_reach_their_types_and_change_the_provider_digest() {
    let source = "type Filter = { text: string }
module:
  stream samples(query: option<Filter>): number latest-value";
    let schema = meter_schema(source);
    schema.validate().unwrap();
    let reached = codegen::reachable_types(&schema, &["core"]);
    assert_eq!(reached.shapes[0].name, "Filter");
    let digest = |s: &ModuleSchema| {
        crate::digest::target_schema_digest(s, "default", "core", Target::Ios).unwrap()
    };
    for change in [
        source.replace("text: string", "text: number"),
        source.replace("query:", "search:"),
        source.replace("option<Filter>", "Filter"),
    ] {
        assert_ne!(digest(&schema), digest(&meter_schema(&change)));
    }
    let invalid = meter_schema(&source.replace("option<Filter>", "Missing"));
    assert!(invalid
        .validate()
        .unwrap_err()
        .iter()
        .any(|e| e.path == "streams.samples.args.query"));
}

#[test]
fn parameterless_streams_keep_their_wire_format() {
    for (mode, policy) in [
        ("latest-value", r#"{"kind":"latest-value","window_ms":16}"#),
        ("lossless(2)", r#"{"kind":"lossless","capacity":2}"#),
        (
            "loss-tolerant(3)",
            r#"{"kind":"loss-tolerant","capacity":3}"#,
        ),
    ] {
        let schema = meter_schema(&format!("module:\n  stream samples: string {mode}"));
        let old = format!(
            r#"{{"name":"samples","slice":"core","item":{{"kind":"string","max_bytes":null}},"contract":{policy},"grants":[],"doc":""}}"#
        );
        assert_eq!(serde_json::to_string(&schema.streams[0]).unwrap(), old);
        let export = export::export_declaration_json(&schema).unwrap();
        let doc: Value = serde_json::from_str(&export).unwrap();
        assert_eq!(
            doc["streams"]["samples"],
            serde_json::from_str::<Value>(&old).unwrap()
        );
        assert_eq!(
            serde_json::from_str::<StreamDecl>(&old).unwrap(),
            schema.streams[0]
        );
    }
}

#[cfg(unix)]
#[test]
fn sdk_binary_aliases_and_bytes_enter_the_provider_receipt() {
    use std::os::unix::fs::symlink;
    let app = App::new();
    for target in [Target::Ios, Target::Macos] {
        let provider = format!("modules/scanner/{}", target.as_str());
        app.file(&format!("{provider}/Camera.swift"), "// adapter");
        let base = format!("{provider}/SDK/Kit/Camera.xcframework/macos-arm64/Camera.framework");
        let image = format!("{base}/Versions/A/Camera");
        app.file(&image, "first");
        let dir = app.0.join(base);
        symlink("A", dir.join("Versions/Current")).unwrap();
        symlink("Versions/Current/Camera", dir.join("Camera")).unwrap();
        let record = || release_for(&app.0, target, "shop", &["local/scanner"]);
        let first = record().unwrap();
        app.file(&image, "second");
        assert!(first.check(&record().unwrap()).is_err());
        fs::remove_file(dir.join("Camera")).unwrap();
        symlink("../../outside", dir.join("Camera")).unwrap();
        assert!(record().is_err());
    }
}

#[test]
fn shared_swift_package_tracks_migrations_and_pins_on_both_hosts() {
    let app = App::new();
    let record = |target| release_for(&app.0, target, "shop", &["local/scanner"]).unwrap();
    app.file("modules/scanner/apple/Words.swift", "import Lexicon");
    app.file(
        "modules/scanner/apple/SDK/Lexicon/Package.swift",
        "// package",
    );
    let migration = "modules/scanner/apple/SDK/Lexicon/Sources/Migration.swift";
    app.file(migration, "let version = 1");
    let pin = |rev| {
        app.file(
            "modules/Package.resolved",
            &format!(r#"{{"pins":[{{"identity":"vendor","state":{{"revision":"{rev}"}}}}]}}"#),
        )
    };
    pin("abc");
    let ios = record(Target::Ios);
    let mac = record(Target::Macos);
    app.file(migration, "let version = 2");
    assert!(ios.check(&record(Target::Ios)).is_err());
    assert!(mac.check(&record(Target::Macos)).is_err());
    app.file(migration, "let version = 1");
    pin("xyz");
    assert!(ios.check(&record(Target::Ios)).is_err());
    assert!(mac.check(&record(Target::Macos)).is_err());
    pin("abc");
    app.file("modules/scanner/ios/Scanner.swift", "struct Phone {}");
    assert!(ios.check(&record(Target::Ios)).is_err());
    mac.check(&record(Target::Macos)).unwrap();
}

#[cfg(target_os = "macos")]
#[test]
fn live_watch_pulse_follows_one_workout() {
    use std::process::Command;
    let app = App::new();
    let binary = app.0.join("pulse");
    // Build both delegates against the session doubles in the same Swift file.
    let mut providers = String::new();
    for name in [
        "watch-pulse/Provider.swift",
        "watch-workout/Provider.swift",
        "watch-workout/Workout.swift",
    ] {
        let source = fs::read_to_string(format!("src/local/install/{name}")).unwrap();
        for line in source.lines().filter(|line| !line.starts_with("import ")) {
            providers.push_str(line);
            providers.push('\n');
        }
    }
    providers.push_str(include_str!("tests/WatchSessions.swift"));
    app.file("Providers.swift", &providers);
    assert!(Command::new("swiftc")
        .arg(app.0.join("Providers.swift"))
        .args([
            "src/local/install/watch-pulse/Pulse.swift",
            "src/local/install/watch-pulse/Subscription.swift",
            "src/local/install/watch-workout/Feed.swift",
            "src/local/tests/WatchPulse.swift",
            "-o",
        ])
        .arg(&binary)
        .status()
        .unwrap()
        .success());
    assert!(Command::new(binary).status().unwrap().success());
}
