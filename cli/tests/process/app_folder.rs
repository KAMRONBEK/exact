use std::process::Command;

#[test]
fn verify_reads_the_settings_of_the_command_that_asks() {
    const BASE: &str = "EXACT_TEST_VERIFY_BASE";
    let dir = tempfile::tempdir().unwrap();
    let write = |file: &str, text: &str| std::fs::write(dir.path().join(file), text).unwrap();
    write(
        "app.json",
        r#"{"app":{"id":"org.example.settings","name":"Settings"},"env":["EXACT_TEST_VERIFY_BASE"]}"#,
    );
    write(".env", "EXACT_TEST_VERIFY_BASE=https://two.example");
    write(
        "app.contract",
        r#"api demo:
  url "{env:EXACT_TEST_VERIFY_BASE}"
  source ping() -> string:
    get "/ping"
component App:
  resource pong = demo.ping()
  view:
    text(pong)
"#,
    );
    write(
        "app.test.contract",
        "test \"asks the second server\":\n  expect request GET \"https://two.example/ping\"\n",
    );
    let exact = |verb: &str, base: Option<&str>| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_exact"));
        command.current_dir(dir.path()).args([verb, "--json"]);
        match base {
            Some(base) => command.env(BASE, base),
            None => command.env_remove(BASE),
        };
        let out = command.output().unwrap();
        serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap()
    };
    let one = Some("https://one.example");
    for order in [[one, None], [None, one]] {
        let verdicts = order.map(|base| {
            let report = exact("verify", base);
            report["result"]["properties"][0]["verdict"].clone()
        });
        exact("close", None);
        let expected = order.map(|base| if base.is_none() { "held" } else { "false" });
        assert_eq!(verdicts, expected, "{order:?}");
    }
}

#[test]
fn check_test_and_verify_take_the_apps_folder() {
    let root = tempfile::tempdir().unwrap();
    let app = root.path().join("app");
    std::fs::create_dir(&app).unwrap();
    let write = |file: &str, text: &str| std::fs::write(app.join(file), text).unwrap();
    write(
        "app.contract",
        "component App:\n  view:\n    text(\"Hello\", testId=\"hello\")\n",
    );
    write(
        "app.test.contract",
        "test \"greets\":\n  expect text \"hello\" == \"Bye\"\n",
    );
    let exact = |cwd: &std::path::Path, args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_exact"))
            .current_dir(cwd)
            .args(args)
            .arg("--json")
            .output()
            .unwrap();
        serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap()
    };
    let greeting = |report: &serde_json::Value| report["result"]["properties"][0].clone();
    let outside = [("app", root.path()), (".", app.as_path())].map(|(folder, cwd)| {
        let reports = ["check", "test", "verify"].map(|verb| exact(cwd, &[verb, folder]));
        (folder, reports)
    });
    exact(&app, &["close"]);
    let missing = exact(&app, &["verify", "absent"]);

    for (folder, [checked, tested, verified]) in outside {
        let entry = if folder == "." {
            "app.contract"
        } else {
            "app/app.contract"
        };
        assert_eq!(checked["result"]["file"], entry, "{checked}");
        assert_eq!(checked["result"]["ok"], true, "{checked}");
        assert_eq!(tested["result"]["tests"][0]["name"], "greets", "{tested}");
        assert_eq!(greeting(&verified)["fact"], "greets", "{verified}");
        assert_eq!(greeting(&verified)["verdict"], "false", "{verified}");
        let next = verified["next"].as_array().unwrap();
        let replay = next.iter().find(|n| n["argv"][1] == "open").unwrap();
        let from = format!("from `{folder}`");
        assert!(replay["why"].as_str().unwrap().ends_with(&from), "{replay}");
    }
    let refusal = &missing["findings"][0];
    assert_eq!(refusal["id"], "session.no-app");
    assert_eq!(refusal["message"], "no app.contract in `absent`");
}

#[test]
fn misspelt_test_steps_point_to_the_test_source() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("app.contract"),
        "component App\n  view\n    text \"ok\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("app.test.contract"),
        "test \"typo\"\n  tapp \"send\"\n",
    )
    .unwrap();
    let parent = dir.path().parent().unwrap();
    let folder = dir.path().file_name().unwrap().to_str().unwrap();
    let within = format!("{folder}/app.test.contract:2:3");
    let exact = |cwd: &std::path::Path, args: &[&str]| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_exact"));
        command.current_dir(cwd).args(args).output().unwrap()
    };
    let runs: [(&std::path::Path, &[&str], &str); 4] = [
        (dir.path(), &["test"], "app.test.contract:2:3"),
        (dir.path(), &["verify"], "app.test.contract:2:3"),
        (parent, &["test", folder], &within),
        (parent, &["verify", folder], &within),
    ];
    let ended = runs.map(|(cwd, args, at)| (exact(cwd, args), at));
    exact(dir.path(), &["close"]);
    for (out, at) in ended {
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{err}");
        for part in ["error[check.finding]", "[syntax-expected-step]", at] {
            assert!(err.contains(part), "{err}");
        }
        assert!(!err.contains("session.refused"), "{err}");
    }
}
