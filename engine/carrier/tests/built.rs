//! The carrier built from Caltrain's data crate, as a session builds it: cold, then from its
//! cache, and answering `defaultLocation` over the pipe. Hourly: the cold build compiles the
//! runner.
use exact_data_seam::Value;
use exact_engine_api::Reply;
use exact_engine_carrier::{
    built, built_drawing_in, built_queries, Answered, Asked, Carrier, Heard, Supply,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

fn sdk() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    root.canonicalize().unwrap()
}

fn caltrain_app(app: &Path) {
    let tree = sdk();
    let data = app.join("data");
    fs::create_dir_all(data.join("src")).unwrap();
    let fixture = tree.join("apps/caltrain/data/src");
    for entry in fs::read_dir(fixture).unwrap() {
        let entry = entry.unwrap();
        fs::copy(entry.path(), data.join("src").join(entry.file_name())).unwrap();
    }
    let seam = toml::Value::try_from(tree.join("data/seam")).unwrap();
    let schedule = toml::Value::try_from(tree.join("apps/caltrain/schedule")).unwrap();
    fs::write(
        data.join("Cargo.toml"),
        format!(
            r#"[package]
name = "caltrain-data"
version = "0.1.0"
edition = "2021"
[dependencies]
caltrain-schedule = {{ path = {schedule} }}
exact-data-seam = {{ path = {seam} }}
"#
        ),
    )
    .unwrap();
}

#[test]
#[ignore = "hourly: a cold build of the runner"]
fn caltrains_carrier_builds_once_and_answers() {
    let scratch = tempfile::tempdir().unwrap();
    let app = scratch.path().join("Caltrain app");
    caltrain_app(&app);
    let cold = Instant::now();
    let exe = built(&app, &sdk()).unwrap();
    let cold = cold.elapsed();
    let warm = Instant::now();
    assert_eq!(built(&app, &sdk()).unwrap(), exe);
    let warm = warm.elapsed();
    eprintln!("carrier build: cold {cold:?}, warm {warm:?}");
    let (tell, heard) = std::sync::mpsc::channel();
    let mut carrier = Carrier::start(Command::new(&exe), move |h| drop(tell.send(h))).unwrap();
    let args = Value::list(vec![]).to_bytes();
    let asked = Asked {
        key: 7,
        source: "defaultLocation".into(),
        args,
    };
    carrier.ask(&asked).unwrap();
    let at = Value::record(vec![Value::Number(37.3947), Value::Number(-122.0763)]);
    let answered = Answered {
        key: 7,
        reply: Reply::Called(Ok(at.to_bytes())),
    };
    let heard = heard.recv_timeout(Duration::from_secs(30)).unwrap();
    assert_eq!(heard, Heard::Answered(answered));
    drop(carrier);
}

/// The app's own registry has one crate, `tides`, vendored beside it, so the test needs no network.
fn harbor_app(app: &Path) -> impl Fn(&str, &str) + '_ {
    let file = |path: &str, text: &str| {
        let path = app.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    file(
        ".cargo/config.toml",
        r#"[registries.harbor]
index = "https://harbor.invalid/index"
[source.harbor]
registry = "https://harbor.invalid/index"
replace-with = "vendored"
[source.vendored]
directory = "vendor"
"#,
    );
    file("vendor/tides/.cargo-checksum.json", r#"{"files":{}}"#);
    file(
        "vendor/tides/Cargo.toml",
        "[package]\nname = \"tides\"\nversion = \"1.2.0\"\nedition = \"2021\"\n",
    );
    file("vendor/tides/src/lib.rs", "pub const HIGH: f64 = 4.0;\n");
    let seam = toml::Value::try_from(sdk().join("data/seam")).unwrap();
    let workspace = format!(
        r#"[workspace]
members = ["data", "clock"]
[workspace.package]
version = "0.3.0"
edition = "2021"
[workspace.dependencies]
clock = {{ path = "clock" }}
tides = {{ version = "1", registry = "harbor" }}
exact-data-seam = {{ path = {seam} }}
"#
    );
    file("Cargo.toml", &workspace);
    let inherited = "version.workspace = true\nedition.workspace = true\n";
    file(
        "clock/Cargo.toml",
        &format!(
            "[package]\nname = \"clock\"\n{inherited}[dependencies]\ntides.workspace = true\n"
        ),
    );
    file("clock/src/lib.rs", "pub fn high() -> f64 { tides::HIGH }\n");
    file(
        "data/Cargo.toml",
        &format!(
            r#"[package]
name = "harbor-data"
{inherited}
[package.metadata.exact]
data-source = "feeds::Feeds"
[dependencies]
clock.workspace = true
exact-data-seam.workspace = true
"#
        ),
    );
    file(
        "data/build.rs",
        r#"fn main() {
    println!("cargo:rerun-if-changed=../depth.txt");
    let depth = std::fs::read_to_string("../depth.txt").unwrap();
    println!("cargo:rustc-env=DEPTH={}", depth.trim());
}
"#,
    );
    file("depth.txt", "10\n");
    file("data/src/lib.rs", "pub mod feeds;\n");
    file(
        "data/src/feeds.rs",
        r#"use exact_data_seam::{DataError, DataSource, Value};
#[derive(Default)]
pub struct Feeds { asked: f64 }
impl DataSource for Feeds {
    fn query(&mut self, _: &str, _: &[Value]) -> Result<Value, DataError> {
        self.asked += 1.0;
        let depth: f64 = env!("DEPTH").parse().unwrap();
        Ok(Value::list([self.asked, clock::high(), depth].map(Value::Number).to_vec()))
    }
}
"#,
    );
    file
}

fn answers(exe: &Path, count: u64) -> Vec<Reply> {
    let (tell, heard) = std::sync::mpsc::channel();
    let mut carrier = Carrier::start(Command::new(exe), move |h| drop(tell.send(h))).unwrap();
    let mut answer = |key| {
        let (source, args) = ("high".into(), Value::list(vec![]).to_bytes());
        carrier.ask(&Asked { key, source, args }).unwrap();
        match heard.recv_timeout(Duration::from_secs(30)).unwrap() {
            Heard::Answered(answered) => answered.reply,
            other => panic!("{other:?}"),
        }
    };
    (0..count).map(&mut answer).collect()
}

#[test]
#[ignore = "hourly: a cold build of the runner"]
fn a_data_crate_keeps_its_workspace_lock_build_script_and_state() {
    let scratch = tempfile::tempdir().unwrap();
    let app = scratch.path().join("Harbor app");
    let file = harbor_app(&app);
    let answer = |values: [f64; 3]| {
        let values = values.map(Value::Number).to_vec();
        Reply::Called(Ok(Value::list(values).to_bytes()))
    };

    // As a Linux package has it built.
    let packaged = || {
        let (data, root) = (app.join("data"), app.join(".exact/linux-queries"));
        let supply = Supply::SdkAndApp;
        built_queries(
            &data,
            "harbor-data",
            "feeds::Feeds",
            &sdk(),
            &root,
            supply,
            false,
        )
    };

    let expected = "does not use tides 1.2.0. Run cargo generate-lockfile --manifest-path";
    for refused in [built(&app, &sdk()), packaged()] {
        let refused = refused.unwrap_err();
        assert!(refused.contains(expected), "{refused}");
    }
    // The crates of the registry come from Cargo's cache, as for Exact's own build.
    let locked = Command::new("cargo")
        .args(["generate-lockfile", "--offline"])
        .current_dir(&app)
        .status();
    assert!(locked.unwrap().success());
    let lock = fs::read_to_string(app.join("Cargo.lock")).unwrap();

    let first = built(&app, &sdk()).unwrap();
    assert_eq!(built(&app, &sdk()).unwrap(), first);
    let expected = [answer([1.0, 4.0, 10.0]), answer([2.0, 4.0, 10.0])];
    assert_eq!(answers(&first, 2), expected);
    let package = packaged().unwrap();
    assert_eq!(packaged().unwrap(), package);
    assert_eq!(answers(&package, 2), expected);
    assert_eq!(fs::read_to_string(app.join("Cargo.lock")).unwrap(), lock);

    file("depth.txt", "12\n");
    file(
        "clock/src/lib.rs",
        "pub fn high() -> f64 { tides::HIGH + 1.0 }\n",
    );
    let second = built(&app, &sdk()).unwrap();
    assert_eq!(answers(&second, 1), [answer([1.0, 5.0, 12.0])]);
    file("depth.txt", "15\n");
    for third in [built(&app, &sdk()), packaged()] {
        assert_eq!(answers(&third.unwrap(), 1), [answer([1.0, 5.0, 15.0])]);
    }
}

#[test]
#[ignore = "hourly: a cold build of the drawing worker"]
fn a_private_worker_reads_caltrain_drawers_and_reuses_its_executable() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("Caltrain source");
    let target = dir.path().join("Private build");
    caltrain_app(&app);
    let worker = built_drawing_in(&app, &sdk(), &target).unwrap();
    assert!(worker.starts_with(&target));
    let output = Command::new(&worker).arg("--drawers").output().unwrap();
    assert!(output.status.success(), "{output:?}");
    let drawers: Vec<(String, usize)> = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(drawers, [("map".into(), 5)]);
    assert_eq!(built_drawing_in(&app, &sdk(), &target).unwrap(), worker);
    assert!(!app.join(".exact").exists());
}

#[test]
fn an_app_without_a_data_crate_is_refused_with_the_fix() {
    let dir = tempfile::tempdir().unwrap();
    let refused = built(dir.path(), &sdk()).unwrap_err();
    assert!(
        refused.contains(
            &dir.path()
                .join("data")
                .join("Cargo.toml")
                .display()
                .to_string()
        ) && refused.contains("impl DataSource for"),
        "{refused}"
    );
}
