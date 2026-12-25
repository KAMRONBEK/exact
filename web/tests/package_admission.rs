use exact_static_web::{build, Build};
use std::fs;

#[test]
fn static_publication_preserves_manifest_admission_issues() {
    let fixture = std::env::temp_dir().join(format!(
        "exact-static-package-admission-{}",
        std::process::id()
    ));
    fs::create_dir(&fixture).unwrap();
    let result = std::panic::catch_unwind(|| {
        let app = fixture.join("app");
        fs::create_dir(&app).unwrap();
        let root = contract::root::sdk_root();
        let package = |name| -> String {
            let path = root.join(format!("modules/registry/declarations/{name}.json"));
            let declaration: serde_json::Value =
                serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
            declaration["name"].as_str().unwrap().into()
        };
        let clipboard = package("clipboard");
        let device = package("device");
        let source = root.join("contract/cli/tests/fixtures/standard_modules/clipboard.contract");
        fs::copy(source, app.join("app.contract")).unwrap();
        let manifest = serde_json::json!({
            "app": {"id": "example.static-admission", "name": "Static"},
            "packages": [clipboard, device]
        });
        fs::write(app.join("app.json"), manifest.to_string()).unwrap();
        for development in [false, true] {
            let out = fixture.join("site");
            let envelope = build(&Build {
                app: app.clone(),
                out: out.clone(),
                development,
                fragment: None,
            });
            for (id, pointer, remedy) in [
                ("manifest-grant-missing", "/grants/-", "clipboard.read"),
                ("manifest-package-unused", "/packages/1", device.as_str()),
            ] {
                let error = envelope
                    .findings
                    .iter()
                    .find(|row| row.id == id)
                    .unwrap_or_else(|| panic!("{:#?}", envelope.findings));
                assert_eq!(error.range.as_ref().unwrap().file, "app.json");
                assert_eq!(error.actual.as_deref(), Some(pointer));
                assert!(
                    serde_json::to_string(&error.fixes[0])
                        .unwrap()
                        .contains(remedy),
                    "{error:?}"
                );
            }
            assert!(!out.exists());
        }
    });
    fs::remove_dir_all(fixture).unwrap();
    if let Err(error) = result {
        std::panic::resume_unwind(error);
    }
}

#[test]
fn a_rostered_clipboard_writer_ships_only_when_the_page_can_call_it() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.json"),
        serde_json::json!({
            "app": {"id": "example.copy", "name": "Copy"},
            "grants": ["clipboard.write"],
            "packages": {(exact_pkg_clipboard::PACKAGE_ID): {}}
        })
        .to_string(),
    )
    .unwrap();
    for (view, active) in [
        (r#"button "Copy" press=copy"#, true),
        (r#"text "Hello""#, false),
    ] {
        let source = format!(
            r#"app App uses [clipboard]
component App:
  action copy:
    copyText("hello")
  view:
    {view}
"#
        );
        fs::write(app.path().join("app.contract"), source).unwrap();
        let out = app.path().join(if active { "active" } else { "quiet" });
        let result = build(&Build {
            app: app.path().into(),
            out: out.clone(),
            development: false,
            fragment: None,
        });
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        let adapter = include_bytes!("../../modules/packages/clipboard/web/clipboard.mjs");
        let html = fs::read_to_string(out.join("index.html")).unwrap();
        assert_eq!(html.contains("import(\"./exact-modules."), active);
        let published = html
            .split_once("import(\"./exact-pkg/clipboard/")
            .map(|(_, rest)| {
                let name = rest.split('"').next().unwrap();
                fs::read(out.join("exact-pkg/clipboard").join(name)).unwrap()
            });
        assert_eq!(published.as_deref(), active.then_some(adapter.as_slice()));
    }
}

#[test]
fn an_installed_package_keeps_its_provider_when_it_shares_a_standard_name() {
    let app = tempfile::tempdir().unwrap();
    let write = |path: &str, text: String| {
        let path = app.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    let provider = "export const install = () => ({where: async () => 'vendor'});\n";
    for (name, declaration) in [
        (
            "@vendor/location",
            serde_json::json!({
                "kind": "interface", "name": "@vendor/location", "version": "1.0.0",
                "names": [{"source": "where", "answers": "string"}]
            }),
        ),
        (
            "@vendor/location-web",
            serde_json::json!({
                "kind": "implementation", "name": "@vendor/location-web", "version": "1.0.0",
                "implements": "@vendor/location@^1.0.0", "targets": ["web"],
                "sources": {"javascript": ["index.mjs"]}
            }),
        ),
    ] {
        let package =
            serde_json::json!({"name": name, "version": "1.0.0", "exports": "./exact.json"});
        write(
            &format!("node_modules/{name}/package.json"),
            package.to_string(),
        );
        write(
            &format!("node_modules/{name}/exact.json"),
            declaration.to_string(),
        );
    }
    write(
        "node_modules/@vendor/location-web/index.mjs",
        provider.into(),
    );
    write(
        "package.json",
        serde_json::json!({"dependencies": {"@vendor/location": "1.0.0", "@vendor/location-web": "1.0.0"}})
            .to_string(),
    );
    write(
        "app.json",
        serde_json::json!({
            "app": {"id": "example.vendor", "name": "Vendor"}, "packages": ["@vendor/location"]
        })
        .to_string(),
    );
    write(
        "app.contract",
        "use where from \"@vendor/location\"\ncomponent App:\n  resource place = where() as shape string\n  view:\n    text `${place}`\n".into(),
    );
    let out = app.path().join("site");
    let result = build(&Build {
        app: app.path().into(),
        out: out.clone(),
        development: false,
        fragment: None,
    });
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    // Each published script's address changes with its bytes.
    let inside = |dir: std::path::PathBuf| fs::read_dir(dir).unwrap().map(|f| f.unwrap().path());
    let packages: Vec<_> = inside(out.join("exact-pkg")).flat_map(inside).collect();
    assert!(!out.join("exact-pkg/location").exists(), "{packages:?}");
    let text = |path: &std::path::PathBuf| fs::read_to_string(path).unwrap();
    assert!(packages.iter().any(|f| text(f) == provider), "{packages:?}");
    let host = inside(out.clone())
        .find(|f| f.to_string_lossy().contains("/exact-modules."))
        .unwrap();
    assert!(!text(&host).contains("extension === \"location\""));
}
