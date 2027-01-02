//! Exercise the installed provider through the same compiled library as a release.
use exact_linux::{
    app_code::{AppCode, AppIdentity},
    Host,
};
use exact_module_schema::local;
use exact_plan::Plan;
use std::{
    fs,
    path::Path,
    sync::mpsc,
    time::{Duration, Instant},
};

const LIMIT: Duration = Duration::from_secs(5);

fn until(mut event: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + LIMIT;
    while !event() && Instant::now() < end {
        std::thread::yield_now();
    }
    event()
}

fn write(app: &Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = app.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

#[test]
#[ignore = "hourly: builds a module's library with Cargo"]
fn a_page_shows_each_line_of_a_command_while_it_runs() {
    // A second process has the login shell, which does not answer.
    const APP: &str = "EXACT_PROCESS_APP";
    let Some(app) = std::env::var_os(APP) else {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let shell = dir.path().join("shell");
        fs::write(&shell, "#!/bin/sh\necho $$ > \"$0.id\"\nsleep 60\n").unwrap();
        fs::set_permissions(&shell, fs::Permissions::from_mode(0o755)).unwrap();
        let name = "process::a_page_shows_each_line_of_a_command_while_it_runs";
        let mut test = std::process::Command::new(std::env::current_exe().unwrap());
        test.args(["--ignored", "--exact", name]);
        let ran = test.env("SHELL", shell).env(APP, dir.path()).status();
        return assert!(ran.unwrap().success());
    };
    let app = Path::new(&app);
    let page = include_str!("../../../../modules/schema/src/local/install/process/build.contract");
    // The page names the shell as text. It computes the other program, which the check lets pass.
    let page = page
        .replace("/srv/site", app.to_str().unwrap())
        .replace(r#"command="node", args=["build.mjs"]"#, r#"command="sh", args=["build"]"#)
        .replace(r#"command="git""#, r#"command="g" + "it""#)
        .replace("press=list", "id=\"list\" press=list")
        .replace("press=stop", "id=\"stop\" press=stop")
        .replace("press=build", "id=\"build\" press=build")
        .replace("          text (failed(listed)", "          text id=\"listed\" (failed(listed)")
        + "      text id=\"shown\" (current(line) ? `${lines.length} ${line.stream} ${line.text}` : \"\")\n";
    // The lines after the first wait for a file that the test writes.
    let build = "echo $$\nuntil [ -e go ]; do sleep 0.05; done\necho two\necho two\nexit 3\n";
    let manifest = r#"{"app":{"id":"org.example.site","name":"Site"},"packages":["local/process"],"grants":["process.run sh"]}"#;
    write(
        app,
        &[
            ("app.json", manifest),
            ("app.contract", &page),
            ("build", build),
        ],
    );
    for (name, text) in local::install::files("process").unwrap() {
        write(&app.join("modules/process"), &[(&name, &text)]);
    }
    let compile = || {
        let page = app.join("app.contract");
        match contract::compile_path_ported_for_target(&page, "linux").unwrap() {
            contract::PortCompiled::Ordinary(plan, _) => plan,
            _ => panic!(),
        }
    };
    let plan = compile();
    let (wake, ready) = mpsc::channel();
    let boot = |plan: Plan| {
        let plans = contract::app_code_plans(app, Some(&plan), Some("linux")).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let lib = dir.path().join("calls.so");
        exact_library_build::build_shared(
            app,
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .canonicalize()
                .unwrap(),
            &app.join("target"),
            exact_library_build::Host::Linux,
            exact_toolchain_api::TARGET,
            &serde_json::from_str(manifest).unwrap(),
            Some(&plans),
            false,
            &lib,
        )
        .unwrap();
        let calls = AppCode::open_file(
            &lib,
            None,
            &plan,
            false,
            AppIdentity::new(&plan.app_id, false),
        )
        .unwrap();
        let mut host = Host::boot(plan, "/", calls, (), (480, 360)).unwrap();
        let wake = wake.clone();
        host.wake_with(Box::new(move || {
            let _ = wake.send(());
        }));
        host.frame().unwrap();
        host
    };
    let mut host = boot(plan);
    let press = |host: &mut Host<AppCode, ()>, name| {
        host.press(host.find(name).unwrap()).unwrap();
        host.frame().unwrap();
    };
    let shows = |host: &mut Host<AppCode, ()>, name: &str, prefix: &str| loop {
        match host.text(name) {
            Some(text) if text.starts_with(prefix) => return text,
            shown => ready
                .recv_timeout(3 * LIMIT)
                .unwrap_or_else(|_| panic!("{shown:?} instead of {prefix:?}")),
        }
        host.settle().unwrap();
        host.frame().unwrap();
    };
    for _ in 0..2 {
        press(&mut host, "build");
        shows(&mut host, "shown", "2 stdout ");
        fs::write(app.join("go"), "").unwrap();
        shows(&mut host, "shown", "5 exit 3");
        fs::remove_file(app.join("go")).unwrap();
    }
    press(&mut host, "build");
    let first = shows(&mut host, "shown", "2 stdout ");
    let shell = fs::read_to_string(app.join("shell.id")).unwrap();
    assert!(until(|| !Path::new("/proc").join(shell.trim()).exists()));
    let process = Path::new("/proc").join(first.rsplit(' ').next().unwrap());
    assert!(process.exists());
    press(&mut host, "stop");
    assert!(until(|| !process.exists()));

    press(&mut host, "list");
    shows(&mut host, "listed", "git did not run");

    let sums = include_str!("../../../../modules/schema/src/local/install/process/sums.contract");
    let sums = sums
        .replace(r#"command="bc""#, r#"command="sh""#)
        .replace("args=[]", &format!("args=[{:?}]", app.join("sums")))
        .replace("press=ask", "id=\"ask\" press=ask")
        .replace("press=finish", "id=\"finish\" press=finish")
        .replace("        text (line", "        text id=\"shown\" (line")
        .replace("        text \"bc", "        text id=\"failed\" \"bc");
    let script = "while read -r sum; do echo \"$sum = $(($sum))\"; done\nexit 3\n";
    write(app, &[("app.contract", &sums), ("sums", script)]);
    let mut host = boot(compile());
    press(&mut host, "ask");
    shows(&mut host, "shown", "6 * 7 = 42");
    press(&mut host, "finish");
    shows(&mut host, "shown", "Ended with 3");
    press(&mut host, "ask");
    shows(&mut host, "failed", "bc did not take the sum");
}
