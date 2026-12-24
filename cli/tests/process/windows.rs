use std::process::Command;

/// Building needs Windows and the installed programs. Checking and planning do not.
#[test]
fn seeded_a_windows_plan_names_its_program_and_what_blocks_it() {
    let app = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| std::fs::write(app.path().join(name), text).unwrap();
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_exact"))
            .args(args)
            .current_dir(app.path())
            .output()
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        (out.status.code().unwrap(), json)
    };
    write(
        "app.json",
        r#"{"app":{"id":"org.example.hi","name":"Hi"},"host":{"windows":{}}}"#,
    );
    write("app.contract", "component App:\n  view:\n    text \"Hi\"\n");
    assert_eq!(run(&["check", "windows", "--json"]).0, 0);
    let (status, plan) = run(&["build", "windows", "--plan", "--json"]);
    assert_eq!(status, 0, "{plan}");
    let result = &plan["result"];
    assert_eq!(result["host"]["runner"], "exact-windows-plain");
    assert_eq!(result["build_mode"], "local-stamp");
    if result["state"] == "blocked" {
        assert!(result["blockers"][0].is_string(), "{plan}");
        let (status, refusal) = run(&["build", "windows", "--json"]);
        assert_eq!(status, 1, "{refusal}");
        assert!(!app.path().join("target").exists());
    }
    let foreign = ["build", "windows", "--plan", "--host-pack", "ios", "--json"];
    assert_eq!(run(&foreign).0, 2);

    // Plain `check` includes Windows because app.json has the host.
    write(
        "app.contract",
        "component App:\n  view:\n    text \"Hi\" text-transform=\"uppercase\"\n",
    );
    for args in [&["check", "windows", "--json"][..], &["check", "--json"]] {
        let (status, refusal) = run(args);
        assert_eq!(status, 1, "{refusal}");
        let finding = &refusal["findings"][0];
        assert!(
            finding["message"].as_str().unwrap().contains("Windows"),
            "{refusal}"
        );
        assert_eq!(finding["range"]["file"], "app.contract", "{refusal}");
    }
    let plan = ["build", "windows", "--plan", "--json"];
    assert_eq!(run(&plan).0, 1);
    // The compiler leaves out what a literal argument never shows.
    write(
        "app.contract",
        "component App:\n  view:\n    Note(loud=false)\ncomponent Note(loud: bool):\n  view:\n    column:\n      text \"Hi\"\n      if loud:\n        text \"Ho\" text-transform=\"uppercase\"\n",
    );
    let (status, refusal) = run(&plan);
    assert_eq!(status, 1, "{refusal}");
    let message = refusal["findings"][0]["message"].as_str().unwrap();
    assert!(message.contains("text-transform"), "{refusal}");
}

/// Hello compiles its program, so its plan needs the linker as well.
#[cfg(windows)]
#[test]
fn seeded_the_plan_of_hello_names_a_missing_linker() {
    let empty = tempfile::tempdir().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_exact"))
        .args(["build", "windows", "--plan", "--json"])
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../apps/hello"))
        .env_remove("VCINSTALLDIR")
        .env_remove("LIB")
        .env("ProgramFiles(x86)", empty.path())
        .output()
        .unwrap();
    let plan: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(plan["result"]["state"], "blocked", "{plan}");
    let blockers = plan["result"]["blockers"].to_string();
    assert!(blockers.contains("Desktop development with C++"), "{plan}");
}
