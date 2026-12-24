//! An app's native modules, linked as its own program links them (LLP 1271.008).
#![cfg(feature = "modules")]
mod support;
use exact_module_schema::{local, Target};
use exact_plan::Plan;
use exact_windows::Display;
use exact_windows_api::{admit, describe, encode, keeps, App, Art};
use exact_windows_app::{check, check_linked, modules::*, saved::Folder, Standard};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use support::*;

const BUILT: &str = "this build";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/meter")
}

fn package(change: fn(&mut App)) -> (Vec<u8>, Runner) {
    let compiled = contract::CompileSession::new()
        .compile_path_ported_for_target(&root().join("app.contract"), "windows")
        .unwrap_or_else(|errors| panic!("{}", contract::format_compile_errors(&errors)));
    let contract::PortCompiled::Ordinary(plan, _) = compiled else {
        panic!("the fixture has no collection")
    };
    let mut app = App {
        providers: Some(BUILT.into()),
        ..describe(&root(), false).unwrap()
    };
    assert!(keeps(&app, &plan));
    change(&mut app);
    let runner = admit(&plan, &app).unwrap();
    (encode(&app, &plan, &Art::default()).unwrap(), runner)
}

/// Stands in for the fixture's `windows/lib.rs`, which only its own build compiles.
struct Meter;

impl Service for Meter {
    fn invoke(&mut self, context: &Context, name: &str, args: &Fields) -> Result<Json, String> {
        if name == "read" {
            let label = match context.call.foreground {
                true => "In front".into(),
                false => args["label"].clone(),
            };
            let fields = [("process".into(), 7.into()), ("label".into(), label)];
            return Ok(Json::Object(fields.into_iter().collect()));
        }
        if name == "unit" {
            return Ok(format!("{} m", args["count"].as_f64().unwrap()).into());
        }
        let folder = context.data_dir()?;
        fs::create_dir_all(folder).unwrap();
        fs::write(folder.join("held"), "").unwrap();
        while !context.cancelled() {
            std::thread::park_timeout(Duration::from_millis(1));
        }
        fs::write(folder.join("cancelled"), "").unwrap();
        Ok(true.into())
    }
}

fn packages() -> Result<Vec<Package>, String> {
    let schema = local::load(&root(), "local/meter", Target::Windows)?;
    let schema = serde_json::to_vec(&schema).unwrap();
    Ok(vec![Package::linked(&schema, || Box::new(Meter))?])
}

type Loaded = Result<(App, Plan, Standard), String>;

fn load(
    built: &'static str,
    packages: fn() -> Result<Vec<Package>, String>,
    data: &Path,
) -> Loaded {
    load_changed(|_| (), built, packages, data)
}

fn load_changed(
    change: fn(&mut App),
    built: &'static str,
    packages: fn() -> Result<Vec<Package>, String>,
    data: &Path,
) -> Loaded {
    let (bytes, runner) = package(change);
    check_linked(&bytes, runner, link(built, packages, |_| Some(data.into())))
}

fn open(data: &Path) -> Page {
    show(load(BUILT, packages, data))
}

fn show(loaded: Loaded) -> Page {
    let (_, plan, page) = loaded.unwrap();
    Page::open(|wake| Display::with_calls(plan, page, SIZE, 96, wake).unwrap())
}

fn appears(file: &Path) {
    let start = Instant::now();
    while !file.exists() {
        assert!(start.elapsed() < Duration::from_secs(20), "no {file:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn seeded_a_press_calls_the_provider_and_its_reply_reaches_the_page() {
    let data = tempfile::tempdir().unwrap();
    let mut page = open(data.path());
    page.says("Nothing read");
    click(&mut page.display, "read");
    page.says("Process 7");
}

#[test]
fn seeded_a_resource_reads_from_the_provider_again_when_its_argument_changes() {
    let data = tempfile::tempdir().unwrap();
    let mut page = open(data.path());
    page.says("1 m");
    click(&mut page.display, "more");
    page.says("2 m");
}

/// No window of a test is in front, so a call that did not ask again would say "In front".
#[test]
fn seeded_each_call_asks_whether_the_app_is_in_front() {
    let data = tempfile::tempdir().unwrap();
    let loaded = load(BUILT, packages, data.path()).unwrap();
    let foreground = loaded.2.modules.as_ref().unwrap().foreground.clone();
    let mut page = show(Ok(loaded));
    // The page calls once when it opens, and that call asked already.
    page.says("1 m");
    foreground.set(true);
    click(&mut page.display, "read");
    page.says("Process 7");
}

#[test]
fn seeded_the_folder_of_a_closed_page_is_free_only_after_the_process_ends() {
    let state = Path::new(env!("CARGO_TARGET_TMPDIR")).join("modules-state");
    let open = || Folder::open(state.clone()).unwrap();
    let mut loaded = load(BUILT, packages, &state).unwrap();
    let folder = open().expect("no other process of this test");
    loaded.2.keep(folder, |_| ()).unwrap();
    drop(loaded);
    assert!(open().is_none());
}

#[test]
fn seeded_a_call_needs_every_grant_of_its_module() {
    let data = tempfile::tempdir().unwrap();
    for without in [
        |app: &mut App| app.grants.retain(|grant| grant != "clipboard.write"),
        |app: &mut App| app.grants.retain(|grant| grant != "device.meter"),
    ] {
        let mut page = show(load_changed(without, BUILT, packages, data.path()));
        click(&mut page.display, "read");
        page.says("Failed");
    }
}

#[test]
fn seeded_a_call_that_its_action_cancels_never_starts() {
    let data = tempfile::tempdir().unwrap();
    let mut page = open(data.path());
    click(&mut page.display, "skip");
    click(&mut page.display, "read");
    page.says("Process 7");
    assert!(!data.path().join("modules/meter/held").exists());
}

#[test]
fn seeded_closing_the_page_cancels_a_running_call() {
    let data = tempfile::tempdir().unwrap();
    let folder = data.path().join("modules/meter");
    let mut page = open(data.path());
    click(&mut page.display, "hold");
    appears(&folder.join("held"));
    assert!(!folder.join("cancelled").exists());
    drop(page);
    appears(&folder.join("cancelled"));
}

#[test]
fn seeded_a_program_opens_only_the_app_it_was_built_with() {
    let data = Path::new("unused");
    let error = |loaded: Loaded| loaded.err().expect("a refusal");
    assert!(load(BUILT, packages, data).is_ok());
    assert!(error(load("another build", packages, data)).contains("other native modules"));
    assert!(error(load(BUILT, || Ok(Vec::new()), data)).contains("unlinked"));
    let (bytes, runner) = package(|_| ());
    assert!(error(check(&bytes, runner)).contains("cannot load native modules"));
}
