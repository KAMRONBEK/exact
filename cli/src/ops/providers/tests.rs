use super::*;

#[test]
fn seeded_sdk_replacement_cannot_reuse_the_previous_presenter_build() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let sdk = root.join("linux-sdk");
    fs::create_dir(&sdk).unwrap();
    let source = sdk.join("lib.rs");
    let write = |bytes: &[u8]| {
        fs::write(&source, bytes).unwrap();
        fs::File::options()
            .write(true)
            .open(&source)
            .unwrap()
            .set_modified(std::time::SystemTime::UNIX_EPOCH)
            .unwrap();
        exact_native_cache::workspace(&root.join("builds"), sdk_identity(&sdk).unwrap(), 4)
            .unwrap()
            .0
    };
    let first = write(b"pub const REVISION: u8 = 1;");
    assert_ne!(write(b"pub const REVISION: u8 = 2;"), first);
    assert_eq!(write(b"pub const REVISION: u8 = 1;"), first);
}

#[test]
fn seeded_a_provider_that_reads_another_file_is_refused() {
    let temp = tempfile::tempdir().unwrap();
    let record = temp.path().join("inputs.d");
    let files = ["src/main.rs", "src/provider0/implementation.rs"];
    let stage = Stage {
        files: files.map(|name| (name.into(), Vec::new())).into(),
        ..Stage::default()
    };
    let read = |inputs: &str| {
        fs::write(&record, format!("inputs.d: {inputs}\n\n{inputs}:\n")).unwrap();
        stage.verify_inputs(&record)
    };
    read("src/main.rs src/provider0/implementation.rs").unwrap();
    // The compiler on Windows writes its own separators.
    let windows = r"src\main.rs src\provider0\implementation.rs";
    read(windows).unwrap();
    for other in [
        r"C:\Users\ada\notes.txt",
        r"src\provider0\other.rs",
        "/etc/hosts",
    ] {
        let error = read(&format!("{windows} {other}")).unwrap_err();
        assert!(error.contains("self-contained"), "{error}");
    }
    assert!(read("src/main.rs").unwrap_err().contains("omitted"));
}

#[test]
fn desktop_errors_name_the_source_of_the_staged_provider() {
    for target in [Target::Linux, Target::Windows] {
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path();
        fs::write(app.join("app.json"), r#"{"packages":["local/reader"]}"#).unwrap();
        let dir = app.join("modules/reader");
        let host = target.as_str();
        let file = format!("modules/reader/{host}/lib.rs");
        fs::create_dir_all(dir.join(host)).unwrap();
        fs::write(
            dir.join("module.contract"),
            "module:\n  async read() -> string\n",
        )
        .unwrap();
        fs::write(
            app.join(&file),
            "pub fn call() {\n    \"name\".missing_method();\n}\n",
        )
        .unwrap();
        let schema = local::load(app, "local/reader", target).unwrap();
        let mut stage = Stage::default();
        stage.packages.push("provider0".into());
        stage
            .add(app, &schema, target, ("", String::new()))
            .unwrap();
        let copied = if target == Target::Windows {
            r"src\provider1\implementation.rs"
        } else {
            "src/provider1/implementation.rs"
        };
        let stdout = serde_json::json!({"reason":"compiler-message", "message":{
            "level":"error", "message":"no method named `missing_method` found",
            "spans":[{"is_primary":true, "file_name":copied, "line_start":2, "column_start":12}]
        }});
        let stderr =
            format!("error[E0599]: no method named `missing_method` found\n --> {copied}:2:12");
        let error = stage.failure(&stdout.to_string(), &stderr);
        let log = format!("out: {host} module compilation failed: {error}");
        let d = crate::module_error(app, &log, ["exact", "build", host]).unwrap();
        assert_eq!(d.id, "build.module-error");
        assert_eq!(
            exact_op::Verdict::of(std::slice::from_ref(&d), false).exit_code(),
            1
        );
        let at = d.range.unwrap();
        assert_eq!((at.file, at.line, at.column), (file, 2, 12));
    }
}

#[test]
#[cfg(target_os = "linux")]
#[ignore = "builds the app's provider libraries with Cargo"]
fn a_picture_loads_only_a_provider_with_a_decoder() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path();
    let mut stage = Stage::default();
    for (name, decoder) in [
        ("meter", ""),
        (
            "photo",
            "const IMAGE_DECODER: Option<super::api::picture::ImageDecoder> = Some(|_, _| None);",
        ),
    ] {
        let module = app.join("modules").join(name);
        fs::create_dir_all(module.join("rust")).unwrap();
        fs::write(
            module.join("module.contract"),
            "module:\n  async take() -> string\n",
        )
        .unwrap();
        let provider = format!(
            "use super::api::{{Context, Operations, TakeArgs}};
            #[derive(Default)]
            pub struct Provider;
            impl Operations for Provider {{
                fn take(&mut self, _: &Context, _: TakeArgs) -> Result<String, String> {{ Ok(String::new()) }}
                {decoder}
            }}"
        );
        fs::write(module.join("rust/lib.rs"), provider).unwrap();
        let package = format!("name = \"{name}\"\nversion = \"0.1.0\"\n");
        let manifest = format!("[package]\n{package}edition = \"2021\"\n");
        fs::write(module.join("rust/Cargo.toml"), manifest).unwrap();
        let lock = format!("version = 4\n\n[[package]]\n{package}");
        fs::write(module.join("rust/Cargo.lock"), lock).unwrap();
    }
    let packages = r#"{"packages":["local/meter","local/photo"]}"#;
    fs::write(app.join("app.json"), packages).unwrap();
    for id in ["local/meter", "local/photo"] {
        let schema = local::load(app, id, Target::Linux).unwrap();
        let host = "exact_linux::providers";
        assert!(stage.load(&schema, Target::Linux, "digest", host).unwrap());
    }
    stage.compile(app, &app.join("target"), app).unwrap();
    for (name, plain) in [("provider0", true), ("provider1", false)] {
        let source = String::from_utf8_lossy(&stage.files[&format!("src/{name}/mod.rs")]);
        assert_eq!(
            source.contains("library_without_decoder("),
            plain,
            "{source}"
        );
    }
}

/// Every Linux and Windows program for one app compiles through `Sdk::build`. This Cargo only tells
/// what it was asked for.
#[cfg(unix)]
#[test]
fn desktop_programs_link_only_the_reports_a_close_guard_can_read() {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempfile::tempdir().unwrap();
    let cargo = temp.path().join("cargo");
    let script = "#!/bin/sh\necho \"reports=$EXACT_DESKTOP_REPORTS\" >&2\nexit 1\n";
    fs::write(&cargo, script).unwrap();
    fs::set_permissions(&cargo, fs::Permissions::from_mode(0o755)).unwrap();
    let source = r#"component App:
  collect:
    dirty: bool = any
  action leave:
    if dirty:
      preventDefault()
  view:
    column beforeunload=leave:
      Draft()
component Draft:
  report:
    dirty = true
  view:
    text "Draft"
"#;
    let check = |source: &str, expected: &str| {
        let plan = contract::compile(source).unwrap();
        let sdk = Sdk {
            host: "Linux",
            root: &contract::root::sdk_root(),
            lock: b"",
            manifest: "",
            plan: &plan,
            builds: &temp.path().join("builds"),
            key: [0; 32],
        };
        let output = temp.path().join("app");
        let built = sdk.build(
            &Stage::default(),
            &cargo,
            true,
            ("app", &output),
            |_, _, _| Ok(()),
        );
        let refusal = built.unwrap_err();
        assert!(
            refusal.ends_with(&format!("reports={expected}\n")),
            "{refusal}"
        );
    };
    check(source, "1");
    check(&source.replace("  report:\n    dirty = true\n", ""), "0");
    check(
        &source
            .replace(" beforeunload=leave", "")
            .replace("if dirty:", "if false:"),
        "0",
    );
}
