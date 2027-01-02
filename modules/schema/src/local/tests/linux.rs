use super::*;

#[test]
fn seeded_linux_provider_needs_its_own_clipboard_grant() {
    let app = App::new();
    let id = "local/board";
    let source = "module:\n  requires clipboard.write\n  present copy(text: string) -> bool\n";
    app.file("modules/board/module.contract", source);
    app.file("modules/board/linux/lib.rs", "");
    app.file("modules/other/linux/lib.rs", "");
    app.file(
        "modules/other/module.contract",
        "module:\n  present pick() -> bool\n",
    );
    let release = || release_for(&app.0, Target::Linux, "test.app", &[id, "local/other"]);
    app.file("app.json", r#"{"packages":["local/board","local/other"]}"#);
    assert!(release().unwrap_err().contains("clipboard.write"));
    app.file(
        "app.json",
        r#"{"packages":["local/board","local/other"],"grants":["clipboard.write","media.camera"]}"#,
    );
    let receipt = release().unwrap();
    assert_eq!(receipt.grants.len(), 1);
    let load_board = || load(&app.0, id, Target::Linux).unwrap();
    let mut board = load_board();
    let mut other = load(&app.0, "local/other", Target::Linux).unwrap();
    assert!(crate::codegen::generate_linux(&board)
        .unwrap()
        .contains("WriteText"));
    let granted = receipt.linux_capabilities(&[&board, &other]).unwrap();
    assert_eq!(granted, ["clipboard.write".to_string()].into());
    let mut missing = receipt.clone();
    missing.grants.clear();
    assert!(missing.linux_capabilities(&[&board, &other]).is_err());
    let mut foreign = receipt.clone();
    let mut extra = foreign.surface.entries.first().unwrap().clone();
    extra.package_id = "local/foreign".into();
    foreign.surface.entries.insert(extra);
    assert!(foreign.linux_capabilities(&[&board, &other]).is_err());
    std::mem::swap(&mut board.slices[0].grants, &mut other.slices[0].grants);
    assert!(receipt.linux_capabilities(&[&board, &other]).is_err());
    for bad in [
        source.replace("clipboard.write", "clipboard.read"),
        source.replace("present copy", "async copy"),
        source.replace("-> bool", "-> string"),
    ] {
        app.file("modules/board/module.contract", &bad);
        assert!(
            crate::codegen::generate_linux(&load_board()).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn seeded_linux_view_command_requires_a_single_delivery_and_typed_fields() {
    let app = App::new();
    app.file("app.json", r#"{"packages":["local/lens"]}"#);
    app.file("modules/lens/linux/lib.rs", "");
    app.file(
        "modules/lens/module.contract",
        "module:\n  view lens-finder:\n    command focus(delay: boolean) once\n    command reset() once\n",
    );
    let mut schema = load(&app.0, "local/lens", Target::Linux).unwrap();
    let generated = crate::codegen::generate_linux(&schema).unwrap();
    assert!(generated.contains("fn command(&mut self, command: Command)"));
    assert!(generated.contains("delay: bool"));
    assert!(generated.contains("Command::Reset"));
    schema.views[0].commands[0].replay = ViewReplayPolicy::ReplaySafe;
    assert!(crate::codegen::generate_linux(&schema).is_err());
    schema.views[0].commands[0].replay = ViewReplayPolicy::Once;
    schema.views[0].commands[0].args[0].optional = true;
    assert!(crate::codegen::generate_linux(&schema).is_err());
}

#[test]
fn seeded_linux_view_command_answers_with_fields_that_linux_carries() {
    let app = App::new();
    app.file("app.json", r#"{"packages":["local/item-entry"]}"#);
    app.file("modules/item-entry/linux/lib.rs", "");
    let generate = |command: &str, field: &str| {
        app.file("modules/item-entry/module.contract", &format!(
            "type Detail = {{ note: {field} }}\ntype Entry = {{ value: string, detail: Detail }}\nmodule:\n  view item-entry:\n    prop prompt: string\n    command {command}() -> Entry once\n"
        ));
        crate::codegen::generate_linux(&load(&app.0, "local/item-entry", Target::Linux)?)
    };
    let binding = generate("take", "string").unwrap();
    assert!(binding.contains("fn take(&mut self, args: TakeArgs) -> Result<super::Entry, String>;"));
    assert!(!binding.contains("enum Command"));
    let refusal = generate("take", "bytes").unwrap_err();
    assert!(refusal.contains("Detail.note for take"), "{refusal}");
    let refusal = generate("update", "string").unwrap_err();
    assert!(
        refusal.contains("a Linux view has a method named `update`"),
        "{refusal}"
    );
    // Another host has no such method.
    app.file("modules/item-entry/web/index.js", "");
    load(&app.0, "local/item-entry", Target::Web).unwrap();
}

#[test]
fn seeded_linux_provider_camera_needs_a_press_and_its_own_grant() {
    let app = App::new();
    let id = "local/lens";
    let source = "module:\n  requires media.camera\n  present allow() -> bool\n  view lens-finder:\n    event scanned(value: string)\n";
    app.file("modules/lens/module.contract", source);
    app.file("modules/lens/linux/lib.rs", "");
    let release = || release_for(&app.0, Target::Linux, "test.lens", &[id]);
    app.file(
        "app.json",
        r#"{"packages":["local/lens"],"grants":["clipboard.write"]}"#,
    );
    assert!(release().is_err());
    app.file(
        "app.json",
        r#"{"packages":["local/lens"],"grants":["media.camera"]}"#,
    );
    let receipt = release().unwrap();
    let mut schema = load(&app.0, id, Target::Linux).unwrap();
    assert_eq!(
        receipt.linux_capabilities(&[&schema]).unwrap(),
        ["media.camera".to_string()].into()
    );
    let binding = crate::codegen::generate_linux(&schema).unwrap();
    assert!(binding.contains("RequestCamera<bool>"));
    assert!(binding.contains("pub fn camera("));
    schema.operations[0].requires_user_activation = false;
    assert!(crate::codegen::generate_linux(&schema).is_err());
    schema.operations[0].requires_user_activation = true;
    schema.operations[0].requires_foreground = false;
    assert!(crate::codegen::generate_linux(&schema).is_err());
    schema.operations[0].requires_foreground = true;
    let mut missing = schema.clone();
    missing.views.clear();
    assert!(crate::codegen::generate_linux(&missing).is_err());
    schema.operations[0].affinity = ExecutionAffinity::Pool;
    assert!(crate::codegen::generate_linux(&schema).is_err());
}

#[test]
fn seeded_a_provider_result_holds_lists_and_records_but_no_bytes() {
    let app = App::new();
    app.file("modules/barcode/linux/lib.rs", "");
    app.file("modules/barcode/windows/lib.rs", "");
    let declare = |kind: &str, field: &str| {
        app.file("modules/barcode/module.contract", &format!(
            "type Shop = {{ name: string }}\ntype Code = {{\n  value: string,\n  index: {field},\n}}\nmodule:\n  {kind} findCode(query: string) -> Code\n"
        ));
    };
    let linux = || crate::codegen::generate_linux(&load(&app.0, "local/barcode", Target::Linux)?);
    let generate = |kind: &str, field: &str| {
        declare(kind, field);
        linux()
    };
    let binding = generate("read", "number").unwrap();
    assert!(binding.contains("fn find_code("));
    assert_eq!(binding, generate("async", "number").unwrap());
    let error = generate("read", "bytes").unwrap_err();
    assert!(
        error.contains("Code.index")
            && error.contains("findCode")
            && error.contains("also optional")
    );
    declare("read", "Shop[]?");
    let windows = load(&app.0, "local/barcode", Target::Windows).unwrap();
    for binding in [linux(), crate::codegen::generate_windows(&windows)] {
        let binding = binding.unwrap();
        assert!(binding.contains("index: Option<Vec<Shop>>"), "{binding}");
        assert!(binding.contains("From<Shop> for Json"), "{binding}");
    }
    app.file(
        "modules/barcode/module.contract",
        "module:\n  present pick() -> string\n",
    );
    let schema = load(&app.0, "local/barcode", Target::Linux).unwrap();
    crate::codegen::generate_linux(&schema).unwrap();
}

#[test]
fn seeded_linux_provider_is_one_rooted_source_bound_to_the_release() {
    let app = App::new();
    let id = "local/barcode";
    let linux = || load(&app.0, id, Target::Linux);
    let record = || release_for(&app.0, Target::Linux, "shop", &[id]).unwrap();
    assert!(linux().is_err());
    let file = "modules/barcode/linux/lib.rs";
    app.file(file, "pub struct First;");
    let schema = linux().unwrap();
    let binding = schema.providers[0]
        .targets
        .iter()
        .find(|t| t.target == Target::Linux)
        .unwrap();
    assert_eq!(binding.binding.as_deref(), Some("linux/lib.rs"));
    assert!(inputs(&app.0, id)
        .unwrap()
        .contains(&app.0.join(file).canonicalize().unwrap()));
    let original = record();
    app.file("modules/barcode/web/index.mjs", "// unrelated");
    assert_eq!(record(), original);
    app.file(file, "pub struct Second;");
    assert!(original.check(&record()).is_err());

    let dir = app.0.join("modules/barcode/linux");
    for extra in ["Cargo.toml", "build.rs", "other.rs", "extra/file"] {
        app.file(&format!("modules/barcode/linux/{extra}"), "");
        assert!(linux().is_err(), "{extra}");
        assert!(load(&app.0, id, Target::Web).is_ok());
        fs::remove_file(dir.join(extra)).unwrap();
    }
    assert!(linux().is_err());
    fs::remove_dir(dir.join("extra")).unwrap();
    fs::remove_file(dir.join("lib.rs")).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("../module.contract", dir.join("lib.rs")).unwrap();
        assert!(linux().is_err());
    }
}

#[test]
fn a_program_joins_the_grant_only_with_a_new_release() {
    let app = App::new();
    let declare = |operation: &str| {
        let text = format!("module:\n  requires process.run\n  async {operation} -> string\n");
        app.file("modules/scanner/module.contract", &text);
    };
    app.file("modules/scanner/linux/lib.rs", "");
    let record = |grants: &[&str]| {
        let doc = serde_json::json!({"packages":["local/scanner"],"grants":grants});
        app.file("app.json", &doc.to_string());
        release_for(&app.0, Target::Linux, "shop", &["local/scanner"])
    };
    declare("scan(command: string)");
    let linked = record(&["process.run git node"]).unwrap();
    let programs: Vec<_> = linked.programs.iter().collect();
    assert_eq!(programs, ["git", "node"]);
    assert!(linked
        .check(&record(&["process.run node"]).unwrap())
        .is_ok());
    let more = record(&["process.run git node", "process.run sh"]).unwrap();
    assert!(linked.check(&more).unwrap_err().contains("adding sh"));
    let capabilities = more.delivery_capabilities();
    assert!(!capabilities.is_subset(&linked.delivery_capabilities()));
    assert!(record(&["process.run"]).is_err());

    let access = || linux_access(&load(&app.0, "local/scanner", Target::Linux).unwrap());
    assert_eq!(access(), Ok(LinuxAccess::Plain));
    for operation in ["scan()", "scan(command: string?)", "scan(program: string)"] {
        declare(operation);
        assert!(access().unwrap_err().contains("`command: string`"));
    }
}

#[test]
fn missing_desktop_code_names_the_compiled_entry() {
    let app = App::new();
    for target in [Target::Linux, Target::Windows] {
        let entry = format!("modules/barcode/{}/app.rs", target.as_str());
        for extra in [false, true] {
            if extra {
                app.file(
                    &format!("modules/barcode/{}/helper.rs", target.as_str()),
                    "",
                );
            }
            let why = load(&app.0, "local/barcode", target)
                .err()
                .unwrap()
                .replace('\\', "/");
            assert!(why.contains(&entry) && !why.contains("lib.rs"), "{why}");
        }
    }
}
