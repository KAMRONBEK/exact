//! The compiler's own process, as `host/web-js/build.mjs` runs it.

#[cfg(unix)]
#[path = "../../../contract/cli/tests/it/nonblocking_output.rs"]
mod nonblocking_output;

/// A parent that left `O_NONBLOCK` on the pipes it shares gets them back
/// blocking and receives every byte of a > 64 KiB diagnostic burst (#1337, #3584).
#[cfg(unix)]
#[test]
fn a_nonblocking_stderr_pipe_is_made_blocking_and_delivers_all_output() {
    let dir = std::env::temp_dir().join(format!("exact-web-js-nonblocking-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(dir.clone());
    let source = dir.join("app.contract");
    let out = dir.join("out");
    std::fs::write(&source, nonblocking_output::many_contract_errors()).unwrap();

    nonblocking_output::assert_nonblocking_matches_blocking(
        || {
            let mut cmd = std::process::Command::new(env!("CARGO_BIN_EXE_exact-web-js"));
            cmd.arg("js").arg(&source).arg("-o").arg(&out);
            cmd
        },
        nonblocking_output::Stream::Stderr,
    );
}

#[test]
fn web_js_refuses_listed_input_from_contract_and_plan_and_admits_scalar_input() {
    let dir = std::env::temp_dir().join(format!("exact-web-js-listed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let pkg = dir.join("node_modules/@scratch/listed");
    std::fs::create_dir_all(&pkg).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(dir.clone());
    std::fs::write(
        pkg.join("package.json"),
        r#"{"name":"@scratch/listed","version":"1.0.0","exports":{".":"./exact.json"}}"#,
    )
    .unwrap();
    let source = dir.join("app.contract");
    std::fs::write(
        &source,
        "use peek from \"@scratch/listed\"\ncomponent App\n  resource r = peek() as shape string\n  view\n    text r\n",
    )
    .unwrap();
    let out = dir.join("out");
    let run = |input: &std::path::Path| {
        std::process::Command::new(env!("CARGO_BIN_EXE_exact-web-js"))
            .arg("js")
            .arg(input)
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap()
    };

    // Listed `"origin": {"input": ["window"]}` refused from both `.contract` and `.plan`.
    std::fs::write(
        pkg.join("exact.json"),
        r#"{"kind":"interface","name":"@scratch/listed","names":[{"source":"peek","answers":"string","origin":{"input":["window"]}}]}"#,
    )
    .unwrap();
    let plan_path = dir.join("app.plan");
    let plan = contract::compile_path(&source).expect("native plan compiles");
    std::fs::write(&plan_path, plan.encode()).unwrap();

    for (label, input) in [("contract", &source), ("plan", &plan_path)] {
        let res = run(input);
        assert!(!res.status.success(), "{label}: must refuse listed input");
        let stderr = String::from_utf8_lossy(&res.stderr);
        assert!(
            stderr.contains("[web-listed-input]") && stderr.contains("@scratch/listed.peek"),
            "{label}: unexpected stderr:\n{stderr}"
        );
    }

    // Scalar `"origin": "input"` still compiles on the web JS target.
    std::fs::write(
        pkg.join("exact.json"),
        r#"{"kind":"interface","name":"@scratch/listed","names":[{"source":"peek","answers":"string","origin":"input"}]}"#,
    )
    .unwrap();
    let ok = run(&source);
    assert!(
        ok.status.success(),
        "scalar input must succeed:\n{}\n{}",
        String::from_utf8_lossy(&ok.stdout),
        String::from_utf8_lossy(&ok.stderr)
    );
    assert!(out.join("app.js").is_file());
}

#[test]
fn web_js_check_web_plan_covers_main_and_snapshot_entries_and_declarations_accepts_listed() {
    let dir = std::env::temp_dir().join(format!("exact-web-js-check-plan-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let pkg = dir.join("node_modules/@scratch/listed");
    std::fs::create_dir_all(&pkg).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(dir.clone());
    std::fs::write(
        pkg.join("package.json"),
        r#"{"name":"@scratch/listed","version":"1.0.0","exports":{".":"./exact.json"}}"#,
    )
    .unwrap();
    std::fs::write(
        pkg.join("exact.json"),
        r#"{"kind":"interface","name":"@scratch/listed","names":[{"source":"peek","answers":"string","origin":{"input":["window"]}}]}"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("app.json"),
        r#"{"name":"MacOnly","app":{"id":"com.example.maconly","name":"MacOnly"},"host":{"macos":{}},"widgets":[{"kind":"card","families":["systemSmall"],"component":"Card","props":"Props","refresh":"refreshCard","preview":{"title":"Hi"}}]}"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("app.ts"),
        "import { peek } from \"@scratch/listed\";\nexport async function refreshCard() { return { title: String(peek) }; }\n",
    )
    .unwrap();
    let app_src = dir.join("app.contract");
    std::fs::write(
        &app_src,
        "use peek from \"@scratch/listed\"\nshape Props\n  title: string\ncomponent App\n  resource r = peek() as shape string\n  view\n    text r\ncomponent Card\n  props\n    title: string\n  view\n    text title\n",
    )
    .unwrap();
    let listed_main = dir.join("listed.plan");
    std::fs::write(
        &listed_main,
        contract::compile_path(&app_src).unwrap().encode(),
    )
    .unwrap();
    let entries = contract::snapshot::entries(&dir).unwrap();
    let listed_widget = dir.join("card.plan");
    std::fs::write(&listed_widget, entries["card"].plan.encode()).unwrap();

    // `check-web-plan` refuses listed main plans and listed widget snapshot plans.
    for (label, plan_path) in [("main", &listed_main), ("widget", &listed_widget)] {
        let res = std::process::Command::new(env!("CARGO_BIN_EXE_exact-web-js"))
            .arg("check-web-plan")
            .arg(plan_path)
            .output()
            .unwrap();
        assert!(!res.status.success(), "{label}: must refuse listed plan");
        let stderr = String::from_utf8_lossy(&res.stderr);
        assert!(
            stderr.contains("[web-listed-input]") && stderr.contains("@scratch/listed.peek"),
            "{label}: unexpected stderr:\n{stderr}"
        );
    }

    // `declarations` accepts a listed `.contract` for native-only `--check` without web refusal.
    let decl_out = dir.join("decl");
    let decl = std::process::Command::new(env!("CARGO_BIN_EXE_exact-web-js"))
        .args([
            "declarations",
            app_src.to_str().unwrap(),
            "-o",
            decl_out.to_str().unwrap(),
            "--app",
            dir.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        decl.status.success(),
        "declarations must succeed for listed contract:\n{}",
        String::from_utf8_lossy(&decl.stderr)
    );
    assert!(decl_out.join("app.contract.d.ts").is_file());
    assert!(decl_out.join("app.plan").is_file());

    // Plain main and widget snapshot plans pass `check-web-plan`.
    std::fs::write(
        dir.join("app.ts"),
        "export async function refreshCard() { return { title: \"ok\" }; }\n",
    )
    .unwrap();
    std::fs::write(
        &app_src,
        "shape Props\n  title: string\ncomponent App\n  view\n    text \"ok\"\ncomponent Card\n  props\n    title: string\n  view\n    text title\n",
    )
    .unwrap();
    let plain_main = dir.join("plain.plan");
    std::fs::write(
        &plain_main,
        contract::compile_path(&app_src).unwrap().encode(),
    )
    .unwrap();
    let plain_entries = contract::snapshot::entries(&dir).unwrap();
    let plain_dir = dir.join("plain-entries");
    std::fs::create_dir_all(&plain_dir).unwrap();
    let plain_card = plain_dir.join("card.plan");
    std::fs::write(&plain_card, plain_entries["card"].plan.encode()).unwrap();
    let ok = std::process::Command::new(env!("CARGO_BIN_EXE_exact-web-js"))
        .args([
            "check-web-plan",
            plain_main.to_str().unwrap(),
            plain_card.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        ok.status.success(),
        "plain main + widget must pass check-web-plan:\n{}",
        String::from_utf8_lossy(&ok.stderr)
    );

    // A JS build from source with a plain app.contract and a manifest-declared watch.contract
    // carrying a listed source must fail with [web-listed-input] without creating output, while
    // `declarations` succeeds for native-only checks.
    std::fs::write(
        dir.join("app.json"),
        r#"{"name":"WatchListed","app":{"id":"com.example.watchlisted","name":"WatchListed"},"watch":{"source":"watch.contract","component":"Watch"}}"#,
    )
    .unwrap();
    std::fs::write(&app_src, "component App\n  view\n    text \"ok\"\n").unwrap();
    std::fs::write(
        dir.join("watch.contract"),
        "use peek from \"@scratch/listed\"\ncomponent Watch\n  resource r = peek() as shape string\n  view\n    text r\n",
    )
    .unwrap();
    let js_out = dir.join("watch-js-out");
    let refused_watch = std::process::Command::new(env!("CARGO_BIN_EXE_exact-web-js"))
        .args([
            "js",
            app_src.to_str().unwrap(),
            "-o",
            js_out.to_str().unwrap(),
            "--app",
            dir.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        !refused_watch.status.success(),
        "js --app must refuse listed watch.contract"
    );
    let watch_err = String::from_utf8_lossy(&refused_watch.stderr);
    let at_watch = format!(
        "{}:0:0 [web-listed-input]",
        dir.join("watch.contract").display()
    );
    assert!(
        watch_err.starts_with(&at_watch) && watch_err.contains("@scratch/listed.peek"),
        "the refusal must name the watch's source file:\n{watch_err}"
    );
    assert!(
        !js_out.exists(),
        "refused js --app must not create output dir"
    );
    // Without `--app`, an `app.contract` is the app of its own directory: its entries are checked too.
    let bare = std::process::Command::new(env!("CARGO_BIN_EXE_exact-web-js"))
        .current_dir(&dir)
        .args(["js", "app.contract", "-o", js_out.to_str().unwrap()])
        .output()
        .unwrap();
    let bare_err = String::from_utf8_lossy(&bare.stderr);
    assert!(
        !bare.status.success()
            && bare_err.starts_with("./watch.contract:0:0 [web-listed-input]")
            && bare_err.contains("@scratch/listed.peek"),
        "js without --app must refuse the listed watch:\n{bare_err}"
    );
    assert!(!js_out.exists());
    let watch_decl = dir.join("watch-decl");
    let ok_decl = std::process::Command::new(env!("CARGO_BIN_EXE_exact-web-js"))
        .args([
            "declarations",
            app_src.to_str().unwrap(),
            "-o",
            watch_decl.to_str().unwrap(),
            "--app",
            dir.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        ok_decl.status.success(),
        "declarations --app must allow listed watch.contract:\n{}",
        String::from_utf8_lossy(&ok_decl.stderr)
    );
    assert!(watch_decl.join("app.contract.d.ts").is_file());

    // `--plan` with `--entries` validates staged entry plans, not live mutated sources on disk:
    // plain main + staged plain watch succeeds even when `watch.contract` on disk uses a listed source.
    let plain_watch_src = dir.join("plain-watch.contract");
    std::fs::write(
        &plain_watch_src,
        "component Watch\n  view\n    text \"ok\"\n",
    )
    .unwrap();
    let plain_watch_plan = contract::compile_path(&plain_watch_src).unwrap().encode();
    let listed_watch_plan = contract::compile_path(&dir.join("watch.contract"))
        .unwrap()
        .encode();
    let plan_ok_out = dir.join("plan-ok-out");
    let ok_entries = plan_ok_out.join("entry-plans");
    std::fs::create_dir_all(ok_entries.join("plans")).unwrap();
    std::fs::write(ok_entries.join("plans/watch.plan"), &plain_watch_plan).unwrap();
    let plan_ok = std::process::Command::new(env!("CARGO_BIN_EXE_exact-web-js"))
        .args([
            "js",
            plain_main.to_str().unwrap(),
            "-o",
            plan_ok_out.to_str().unwrap(),
            "--app",
            dir.to_str().unwrap(),
            "--entries",
            ok_entries.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        plan_ok.status.success(),
        "js --plan with staged plain watch must not fail on mutated listed watch.contract:\n{}",
        String::from_utf8_lossy(&plan_ok.stderr)
    );
    assert!(plan_ok_out.join("app.js").is_file());

    // Conversely, `--plan` with a staged listed watch plan fails even when `watch.contract` on disk is plain.
    std::fs::write(
        dir.join("watch.contract"),
        "component Watch\n  view\n    text \"ok\"\n",
    )
    .unwrap();
    let plan_bad_out = dir.join("plan-bad-out");
    let bad_entries = plan_bad_out.join("entry-plans");
    std::fs::create_dir_all(bad_entries.join("plans")).unwrap();
    std::fs::write(bad_entries.join("plans/watch.plan"), &listed_watch_plan).unwrap();
    let plan_bad = std::process::Command::new(env!("CARGO_BIN_EXE_exact-web-js"))
        .args([
            "js",
            plain_main.to_str().unwrap(),
            "-o",
            plan_bad_out.to_str().unwrap(),
            "--app",
            dir.to_str().unwrap(),
            "--entries",
            bad_entries.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        !plan_bad.status.success(),
        "js --plan must refuse staged listed watch plan"
    );
    let plan_bad_err = String::from_utf8_lossy(&plan_bad.stderr);
    assert!(
        plan_bad_err.contains("[web-listed-input]")
            && plan_bad_err.contains("@scratch/listed.peek"),
        "unexpected stderr:\n{plan_bad_err}"
    );
    assert!(
        !plan_bad_out.join("app.js").exists(),
        "refused js --plan must not emit app.js"
    );

    // Without `--entries`, an empty `entry-plans/` in `-o` must NOT mask sibling `plans/watch.plan`.
    let sibling_dir = dir.join("sibling-plan");
    std::fs::create_dir_all(sibling_dir.join("plans")).unwrap();
    let sibling_main = sibling_dir.join("app.plan");
    std::fs::copy(&plain_main, &sibling_main).unwrap();
    std::fs::write(sibling_dir.join("plans/watch.plan"), &listed_watch_plan).unwrap();
    let masked_out = dir.join("masked-out");
    std::fs::create_dir_all(masked_out.join("entry-plans")).unwrap();
    let unmasked = std::process::Command::new(env!("CARGO_BIN_EXE_exact-web-js"))
        .args([
            "js",
            sibling_main.to_str().unwrap(),
            "-o",
            masked_out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        !unmasked.status.success(),
        "empty entry-plans/ in -o must not mask sibling plans/watch.plan"
    );
    let unmasked_err = String::from_utf8_lossy(&unmasked.stderr);
    assert!(
        unmasked_err.contains("[web-listed-input]")
            && unmasked_err.contains("@scratch/listed.peek"),
        "unexpected stderr:\n{unmasked_err}"
    );
    assert!(!masked_out.join("app.js").exists());

    // `--entries` with a `.contract` input or missing directory is refused.
    let bad_flag = std::process::Command::new(env!("CARGO_BIN_EXE_exact-web-js"))
        .args([
            "js",
            app_src.to_str().unwrap(),
            "-o",
            dir.join("bad-flag-out").to_str().unwrap(),
            "--entries",
            ok_entries.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!bad_flag.status.success());
    let missing_entries = std::process::Command::new(env!("CARGO_BIN_EXE_exact-web-js"))
        .args([
            "js",
            plain_main.to_str().unwrap(),
            "-o",
            dir.join("missing-entries-out").to_str().unwrap(),
            "--entries",
            dir.join("does-not-exist").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!missing_entries.status.success());

    // An output directory holding an entry plan this compiler did not write (a native bake's) is
    // refused, even for an app with no entries, and the plan is kept: a build from the `app.plan`
    // written beside it would read it as the app's watch.
    std::fs::write(
        dir.join("app.json"),
        r#"{"name":"Plain","app":{"id":"com.example.plain","name":"Plain"}}"#,
    )
    .unwrap();
    let reused = dir.join("reused-out");
    std::fs::create_dir_all(reused.join("plans")).unwrap();
    std::fs::write(reused.join("plans/watch.plan"), &listed_watch_plan).unwrap();
    let collided = std::process::Command::new(env!("CARGO_BIN_EXE_exact-web-js"))
        .args([
            "js",
            app_src.to_str().unwrap(),
            "-o",
            reused.to_str().unwrap(),
            "--app",
            dir.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    let collided_err = String::from_utf8_lossy(&collided.stderr);
    assert!(
        !collided.status.success() && collided_err.contains("unowned entry `watch.plan`"),
        "{collided_err}"
    );
    assert_eq!(
        std::fs::read(reused.join("plans/watch.plan")).unwrap(),
        listed_watch_plan
    );
    assert!(!reused.join("app.plan").exists());
}

#[test]
fn entry_plan_writes_preserve_unowned_trees_and_replace_only_generated_files() {
    let dir =
        std::env::temp_dir().join(format!("exact-web-js-entry-safety-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(dir.clone());
    let app = dir.join("app");
    std::fs::create_dir_all(app.join("plans")).unwrap();
    std::fs::create_dir_all(app.join("activities")).unwrap();
    let app_src = app.join("app.contract");
    std::fs::write(
        &app_src,
        "shape Props\n  title: string\ncomponent App\n  view\n    text \"ok\"\ncomponent Card\n  props\n    title: string\n  view\n    text title\n",
    )
    .unwrap();
    std::fs::write(
        app.join("app.json"),
        r#"{"name":"Safe","app":{"id":"com.example.safe","name":"Safe"}}"#,
    )
    .unwrap();
    std::fs::write(app.join("plans/roadmap.md"), "keep roadmap\n").unwrap();
    std::fs::write(app.join("activities/notes.md"), "keep notes\n").unwrap();

    // Even with no declared entries, `js` and `declarations` refuse an unowned file in `plans/` or
    // `activities/` before writing anything: a build from the `app.plan` they write would read it.
    for (cmd, foreign) in [("js", "plans"), ("declarations", "activities")] {
        let other = if foreign == "plans" {
            "activities"
        } else {
            "plans"
        };
        let parked = dir.join(format!("parked-{other}"));
        std::fs::rename(app.join(other), &parked).unwrap();
        let r = std::process::Command::new(env!("CARGO_BIN_EXE_exact-web-js"))
            .args([
                cmd,
                app_src.to_str().unwrap(),
                "--app",
                app.to_str().unwrap(),
                "-o",
                app.to_str().unwrap(),
            ])
            .output()
            .unwrap();
        std::fs::rename(&parked, app.join(other)).unwrap();
        let stderr = String::from_utf8_lossy(&r.stderr);
        assert!(
            !r.status.success(),
            "{cmd} must refuse an unowned {foreign}/"
        );
        assert!(stderr.contains("unowned entry"), "{cmd} stderr:\n{stderr}");
        assert_eq!(
            std::fs::read_to_string(app.join("plans/roadmap.md")).unwrap(),
            "keep roadmap\n"
        );
        assert_eq!(
            std::fs::read_to_string(app.join("activities/notes.md")).unwrap(),
            "keep notes\n"
        );
        assert!(!app.join("app.js").exists() && !app.join("app.plan").exists());
    }

    // An ownership manifest naming a file the compiler never writes is refused before anything is written or removed.
    std::fs::write(
        app.join(".exact-entry-plans.json"),
        r#"["plans/roadmap.md"]"#,
    )
    .unwrap();
    let forged = std::process::Command::new(env!("CARGO_BIN_EXE_exact-web-js"))
        .args([
            "js",
            app_src.to_str().unwrap(),
            "--app",
            app.to_str().unwrap(),
        ])
        .args(["-o", app.to_str().unwrap()])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&forged.stderr);
    assert!(
        !forged.status.success(),
        "a forged manifest must be refused"
    );
    assert!(stderr.contains("plans/roadmap.md"), "{stderr}");
    assert_eq!(
        std::fs::read_to_string(app.join("plans/roadmap.md")).unwrap(),
        "keep roadmap\n"
    );
    assert!(!app.join("app.js").exists());
    std::fs::remove_file(app.join(".exact-entry-plans.json")).unwrap();

    // With a widget entry, an unowned `plans/` tree is refused BEFORE writing any files.
    let unowned = dir.join("unowned-widget");
    std::fs::create_dir_all(unowned.join("plans")).unwrap();
    let unowned_src = unowned.join("app.contract");
    std::fs::copy(&app_src, &unowned_src).unwrap();
    std::fs::write(
        unowned.join("app.json"),
        r#"{"name":"Safe","app":{"id":"com.example.safe","name":"Safe"},"widgets":[{"kind":"card","families":["systemSmall"],"component":"Card","props":"Props","refresh":"refreshCard","preview":{"title":"Hi"}}]}"#,
    )
    .unwrap();
    std::fs::write(unowned.join("plans/roadmap.md"), "keep roadmap\n").unwrap();
    for cmd in ["js", "declarations"] {
        let r = std::process::Command::new(env!("CARGO_BIN_EXE_exact-web-js"))
            .args([
                cmd,
                unowned_src.to_str().unwrap(),
                "--app",
                unowned.to_str().unwrap(),
                "-o",
                unowned.to_str().unwrap(),
            ])
            .output()
            .unwrap();
        assert!(!r.status.success(), "{cmd} must refuse unowned plans/");
        let stderr = String::from_utf8_lossy(&r.stderr);
        assert!(stderr.contains("roadmap.md"), "{cmd} stderr:\n{stderr}");
        assert_eq!(
            std::fs::read_to_string(unowned.join("plans/roadmap.md")).unwrap(),
            "keep roadmap\n"
        );
        assert!(!unowned.join("app.js").exists());
        assert!(!unowned.join("app.plan").exists());
        assert!(!unowned.join("app.contract.d.ts").exists());
    }

    // Into an owned output directory, repeated compiles replace stale generated plans and,
    // when entries are removed, delete only compiler-generated files while preserving user files.
    let owned_out = dir.join("owned-out");
    let first = std::process::Command::new(env!("CARGO_BIN_EXE_exact-web-js"))
        .args([
            "js",
            unowned_src.to_str().unwrap(),
            "--app",
            unowned.to_str().unwrap(),
            "-o",
            owned_out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    assert!(owned_out.join("plans/card.plan").is_file());
    assert!(owned_out.join("plans/widgets.json").is_file());

    // Hard-linked backups outside `-o` must stay untouched when widget plans or the entry manifest are replaced.
    let v1_plan = std::fs::read(owned_out.join("plans/card.plan")).unwrap();
    let v1_manifest = std::fs::read(owned_out.join(".exact-entry-plans.json")).unwrap();
    let backup_plan = dir.join("backup-card.plan");
    let backup_manifest = dir.join("backup-manifest.json");
    std::fs::hard_link(owned_out.join("plans/card.plan"), &backup_plan).unwrap();
    std::fs::hard_link(owned_out.join(".exact-entry-plans.json"), &backup_manifest).unwrap();
    std::fs::write(
        &unowned_src,
        "shape Props\n  title: string\ncomponent App\n  view\n    text \"ok\"\ncomponent Card\n  props\n    title: string\n  view\n    text `${title}-v2`\n",
    )
    .unwrap();
    let rebuilt = std::process::Command::new(env!("CARGO_BIN_EXE_exact-web-js"))
        .args([
            "js",
            unowned_src.to_str().unwrap(),
            "--app",
            unowned.to_str().unwrap(),
            "-o",
            owned_out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        rebuilt.status.success(),
        "{}",
        String::from_utf8_lossy(&rebuilt.stderr)
    );
    let v2_plan = std::fs::read(owned_out.join("plans/card.plan")).unwrap();
    assert_ne!(v2_plan, v1_plan, "rebuilt widget plan must reflect edit");
    assert_eq!(
        std::fs::read(&backup_plan).unwrap(),
        v1_plan,
        "hard-linked backup plan must remain untouched"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        assert_ne!(
            std::fs::metadata(owned_out.join("plans/card.plan"))
                .unwrap()
                .ino(),
            std::fs::metadata(&backup_plan).unwrap().ino(),
            "replacement must install a fresh inode"
        );
        assert_ne!(
            std::fs::metadata(owned_out.join(".exact-entry-plans.json"))
                .unwrap()
                .ino(),
            std::fs::metadata(&backup_manifest).unwrap().ino(),
            "manifest replacement must install a fresh inode"
        );
    }

    // Case-only widget rename (`card` -> `Card`) removes the stale name before installing the replacement.
    std::fs::write(
        unowned.join("app.json"),
        r#"{"name":"Safe","app":{"id":"com.example.safe","name":"Safe"},"widgets":[{"kind":"Card","families":["systemSmall"],"component":"Card","props":"Props","refresh":"refreshCard","preview":{"title":"Hi"}}]}"#,
    )
    .unwrap();
    let renamed = std::process::Command::new(env!("CARGO_BIN_EXE_exact-web-js"))
        .args([
            "js",
            unowned_src.to_str().unwrap(),
            "--app",
            unowned.to_str().unwrap(),
            "-o",
            owned_out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        renamed.status.success(),
        "{}",
        String::from_utf8_lossy(&renamed.stderr)
    );
    assert!(owned_out.join("plans/Card.plan").is_file());
    assert_eq!(
        std::fs::read(&backup_manifest).unwrap(),
        v1_manifest,
        "hard-linked backup manifest must remain untouched"
    );

    std::fs::write(
        unowned.join("app.json"),
        r#"{"name":"Safe","app":{"id":"com.example.safe","name":"Safe"},"widgets":[{"kind":"card2","families":["systemSmall"],"component":"Card","props":"Props","refresh":"refreshCard","preview":{"title":"Hi"}}]}"#,
    )
    .unwrap();
    let second = std::process::Command::new(env!("CARGO_BIN_EXE_exact-web-js"))
        .args([
            "js",
            unowned_src.to_str().unwrap(),
            "--app",
            unowned.to_str().unwrap(),
            "-o",
            owned_out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        second.status.success(),
        "{}",
        String::from_utf8_lossy(&second.stderr)
    );
    assert!(!owned_out.join("plans/Card.plan").exists());
    assert!(owned_out.join("plans/card2.plan").is_file());

    std::fs::write(owned_out.join("plans/roadmap.md"), "user note\n").unwrap();
    std::fs::write(
        unowned.join("app.json"),
        r#"{"name":"Safe","app":{"id":"com.example.safe","name":"Safe"}}"#,
    )
    .unwrap();
    let third = || {
        std::process::Command::new(env!("CARGO_BIN_EXE_exact-web-js"))
            .args([
                "js",
                unowned_src.to_str().unwrap(),
                "--app",
                unowned.to_str().unwrap(),
                "-o",
                owned_out.to_str().unwrap(),
            ])
            .output()
            .unwrap()
    };
    // A file the compiler did not write is refused before any owned one is removed.
    let refused = third();
    assert!(!refused.status.success());
    assert!(owned_out.join("plans/card2.plan").is_file());
    assert_eq!(
        std::fs::read_to_string(owned_out.join("plans/roadmap.md")).unwrap(),
        "user note\n"
    );
    // Without it, the build removes exactly the files it owned.
    std::fs::remove_file(owned_out.join("plans/roadmap.md")).unwrap();
    let removed = third();
    assert!(
        removed.status.success(),
        "{}",
        String::from_utf8_lossy(&removed.stderr)
    );
    assert!(!owned_out.join("plans").exists());
    assert!(!owned_out.join(".exact-entry-plans.json").exists());
}

#[cfg(unix)]
#[test]
fn non_regular_plan_leaves_are_refused_without_blocking() {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let dir = std::env::temp_dir().join(format!("exact-web-js-fifo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(dir.clone());
    std::fs::create_dir_all(dir.join("plans")).unwrap();
    let src = dir.join("app.contract");
    std::fs::write(&src, "component App\n  view\n    text \"ok\"\n").unwrap();
    let app_plan = dir.join("app.plan");
    std::fs::write(&app_plan, contract::compile_path(&src).unwrap().encode()).unwrap();

    let fifo = dir.join("plans/watch.plan");
    let c_fifo = CString::new(fifo.as_os_str().as_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(c_fifo.as_ptr(), 0o600) }, 0);

    let out = dir.join("out");
    let res = std::process::Command::new(env!("CARGO_BIN_EXE_exact-web-js"))
        .args([
            "js",
            app_plan.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!res.status.success(), "FIFO entry plan must be refused");
    let stderr = String::from_utf8_lossy(&res.stderr);
    assert!(
        stderr.contains("watch.plan") && stderr.contains("expected a regular file"),
        "unexpected stderr:\n{stderr}"
    );
    assert!(!out.join("app.js").exists());

    // A directory where an entry plan's name belongs is refused, not read as an empty tree.
    let as_dir = dir.join("as-dir");
    std::fs::create_dir_all(as_dir.join("plans/watch.plan")).unwrap();
    std::fs::copy(&app_plan, as_dir.join("app.plan")).unwrap();
    let res = std::process::Command::new(env!("CARGO_BIN_EXE_exact-web-js"))
        .args(["js", as_dir.join("app.plan").to_str().unwrap()])
        .args(["-o", out.to_str().unwrap()])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&res.stderr);
    assert!(
        !res.status.success(),
        "a directory entry plan must be refused"
    );
    assert!(
        stderr.contains("watch.plan") && stderr.contains("expected a regular file"),
        "unexpected stderr:\n{stderr}"
    );
    assert!(!out.join("app.js").exists());

    // Direct FIFO `.plan` input and `check-web-plan` on a FIFO also refuse without blocking.
    for args in [
        vec!["js", fifo.to_str().unwrap(), "-o", out.to_str().unwrap()],
        vec!["check-web-plan", fifo.to_str().unwrap()],
    ] {
        let r = std::process::Command::new(env!("CARGO_BIN_EXE_exact-web-js"))
            .args(&args)
            .output()
            .unwrap();
        assert!(!r.status.success(), "{args:?} must refuse FIFO");
        let err = String::from_utf8_lossy(&r.stderr);
        assert!(
            err.contains("watch.plan") && err.contains("expected a regular file"),
            "{args:?} stderr:\n{err}"
        );
    }
}

#[test]
fn dev_reload_records_watch_entry_packages_in_dev_sources_even_when_refused() {
    let dir = std::env::temp_dir().join(format!("exact-web-js-watch-dev-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(dir.clone());
    let app = dir.join("app");
    let ext = dir.join("ext-listed");
    std::fs::create_dir_all(app.join("node_modules/@scratch")).unwrap();
    std::fs::create_dir_all(&ext).unwrap();
    std::fs::write(
        ext.join("package.json"),
        r#"{"name":"@scratch/listed","version":"1.0.0","exports":{".":"./exact.json"}}"#,
    )
    .unwrap();
    std::fs::write(
        ext.join("exact.json"),
        r#"{"kind":"interface","name":"@scratch/listed","names":[{"source":"peek","answers":"string","origin":{"input":["window"]}}]}"#,
    )
    .unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&ext, app.join("node_modules/@scratch/listed")).unwrap();
    #[cfg(not(unix))]
    {
        let dst = app.join("node_modules/@scratch/listed");
        std::fs::create_dir_all(&dst).unwrap();
        std::fs::copy(ext.join("package.json"), dst.join("package.json")).unwrap();
        std::fs::copy(ext.join("exact.json"), dst.join("exact.json")).unwrap();
    }
    std::fs::write(
        app.join("app.json"),
        r#"{"name":"WatchDev","app":{"id":"com.example.watchdev","name":"WatchDev"},"watch":{"source":"watch.contract","component":"Watch"}}"#,
    )
    .unwrap();
    let app_src = app.join("app.contract");
    std::fs::write(&app_src, "component App\n  view\n    text \"ok\"\n").unwrap();
    let watch_src = app.join("watch.contract");
    std::fs::write(
        &watch_src,
        "use peek from \"@scratch/listed\"\ncomponent Watch\n  resource r = peek() as shape string\n  view\n    text r\n",
    )
    .unwrap();

    let out = dir.join("out");
    let refused = std::process::Command::new(env!("CARGO_BIN_EXE_exact-web-js"))
        .args([
            "js",
            app_src.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
            "--app",
            app.to_str().unwrap(),
            "--dev-reload",
        ])
        .output()
        .unwrap();
    assert!(!refused.status.success(), "must refuse listed watch entry");
    let err = String::from_utf8_lossy(&refused.stderr);
    assert!(
        err.contains("[web-listed-input]"),
        "unexpected stderr:\n{err}"
    );

    let dev_sources: serde_json::Value =
        serde_json::from_slice(&std::fs::read(out.join("dev-sources.json")).unwrap()).unwrap();
    let ext_real = ext.canonicalize().unwrap();
    let pkgs: Vec<&str> = dev_sources["packages"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    let srcs: Vec<&str> = dev_sources["sources"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    assert!(
        pkgs.iter().any(|p| *p == ext_real.to_str().unwrap()),
        "packages must include watch-only external package:\n{dev_sources}"
    );
    assert!(
        srcs.iter()
            .any(|s| *s == ext_real.join("exact.json").to_str().unwrap()),
        "sources must include watch-only exact.json:\n{dev_sources}"
    );
    assert!(
        srcs.iter()
            .any(|s| *s == ext_real.join("package.json").to_str().unwrap()),
        "sources must include watch-only package.json:\n{dev_sources}"
    );
    assert!(
        srcs.iter()
            .any(|s| *s == watch_src.canonicalize().unwrap().to_str().unwrap()),
        "sources must include watch.contract:\n{dev_sources}"
    );

    // Changing the watched external package back to scalar origin unblocks the rebuild.
    std::fs::write(
        ext.join("exact.json"),
        r#"{"kind":"interface","name":"@scratch/listed","names":[{"source":"peek","answers":"string","origin":"input"}]}"#,
    )
    .unwrap();
    let ok = std::process::Command::new(env!("CARGO_BIN_EXE_exact-web-js"))
        .args([
            "js",
            app_src.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
            "--app",
            app.to_str().unwrap(),
            "--dev-reload",
        ])
        .output()
        .unwrap();
    assert!(
        ok.status.success(),
        "scalar origin in external watch package must rebuild cleanly:\n{}",
        String::from_utf8_lossy(&ok.stderr)
    );
}
