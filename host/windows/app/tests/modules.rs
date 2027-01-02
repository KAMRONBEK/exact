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

#[cfg(feature = "surfaces")]
#[test]
fn the_surface_examples_open_in_a_linked_program_without_native_modules() {
    for name in ["surface-meter", "surface-terminal"] {
        let dir = contract::root::checkout().join("apps").join(name);
        let compiled = contract::CompileSession::new()
            .compile_path_ported_for_target(&dir.join("app.contract"), "windows")
            .unwrap();
        let contract::PortCompiled::Ordinary(plan, _) = compiled else {
            panic!("the surface examples have no collection")
        };
        let mut app = describe(&dir, false).unwrap();
        app.providers = Some(BUILT.into());
        let runner = admit(&plan, &app).unwrap();
        let bytes = encode(&app, &plan, &Art::default()).unwrap();
        let providers = link(BUILT, || Ok(Vec::new()), |_| None);
        let (_, plan, _) = check_linked(&bytes, runner, providers).unwrap();
        assert_eq!(plan.surfaces.len(), 1);
    }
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
        if name == "turns" {
            let ended = context.data_dir()?.join("ended");
            return turns(context.sender()?, args["step"].as_f64().unwrap(), ended);
        }
        if name == "beats" {
            let sender = context.sender::<f64>()?;
            let last = args["last"].as_f64().unwrap();
            appears(&context.data_dir()?.join("begin"));
            (1..=last as u32).try_for_each(|value| sender.send(value.into()))?;
            return match last < 0. {
                true => Err("no meter".into()),
                false => Ok(Json::Null),
            };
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

fn turn(label: String) -> Json {
    let fields = [("process".into(), 7.into()), ("label".into(), label.into())];
    Json::Object(fields.into_iter().collect())
}

/// Send without a pause until the page closes the stream, and leave a file then. The third step sends once and stops,
/// and the fourth sends what is no reading.
fn turns(sender: Sender<Json>, step: f64, ended: PathBuf) -> Result<Json, String> {
    if step == 3. {
        return sender.send(turn("Stopped".into())).map(|()| Json::Null);
    }
    std::thread::spawn(move || {
        for count in 1.. {
            let turned = match step < 4. {
                true => turn(format!("Turn {count} at step {step}")),
                false => "no reading".into(),
            };
            if sender.send(turned).is_err() {
                fs::create_dir_all(&ended).unwrap();
                return fs::write(ended.join(step.to_string()), "").unwrap();
            }
        }
    });
    Ok(Json::Null)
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

#[test]
fn seeded_a_stream_that_never_pauses_leaves_the_page_in_use_until_its_gate_closes() {
    let data = tempfile::tempdir().unwrap();
    let mut page = open(data.path());
    page.says(" of 1, 0 stops");
    click(&mut page.display, "spin");
    page.says("Turn ");
    click(&mut page.display, "read");
    page.says("Process 7");
    let ended = data.path().join("modules/meter/ended");
    assert!(!ended.exists());
    // Another argument opens another stream.
    click(&mut page.display, "more");
    appears(&ended.join("1"));
    page.says("at step 2");
    assert!(!ended.join("2").exists());
    // Two resources that ask the same question show each value together.
    page.says("at step 2, parted 0 times");
    click(&mut page.display, "spin");
    appears(&ended.join("2"));
    click(&mut page.display, "more");
    click(&mut page.display, "spin");
    // The value stays after the stream has ended, and the page acts on it once.
    page.says("Stopped of 3, 1 stops");
    page.says("Stopped, parted 0 times");
    click(&mut page.display, "more");
    page.says("No turns of 4");
    appears(&ended.join("4"));
    click(&mut page.display, "read");
    page.says("Process 7");
}

#[test]
fn seeded_the_page_acts_on_every_value_and_a_shown_frame_brings_none() {
    let data = tempfile::tempdir().unwrap();
    let mut page = open(data.path());
    click(&mut page.display, "beat");
    // The page is shown before the first value is sent.
    let folder = data.path().join("modules/meter");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("begin"), "").unwrap();
    let mut asked = false;
    loop {
        while page.woken.try_recv().is_ok() {}
        let host = &mut page.display.host;
        host.settle().unwrap();
        let text = host.text("beats");
        asked |= host.take_window() == Some(true);
        if text.as_deref() == Some("9 of 9, heard 123456789") {
            break;
        }
        let next = page.woken.recv_timeout(Duration::from_secs(20));
        next.unwrap_or_else(|_| panic!("stopped at {text:?}"));
        while host.stale() {
            host.frame().unwrap();
        }
        assert_eq!(host.text("beats"), text, "a frame brought a value");
    }
    assert!(asked, "the action that follows a value calls focus()");
    // A stream that ends without a value, and one that never begins.
    for last in ["0", "-1"] {
        click(&mut page.display, "fail");
        page.says(&format!("Failed at {last}"));
    }
}

#[test]
fn seeded_the_action_after_an_answer_can_bring_the_window_back() {
    let data = tempfile::tempdir().unwrap();
    let mut page = open(data.path());
    page.says(" of 1, 0 stops");
    page.display.host.take_window();
    click(&mut page.display, "read");
    page.says("Process 7");
    assert_eq!(page.display.host.take_window(), Some(true));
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

/// What the build makes of an app.ts that awaits `read` of the module.
#[cfg(feature = "script")]
const FUNCTION: &str = r#"
let settle;
export function label(word) {
    return new Promise((resolve, reject) => {
        settle = [resolve, reject];
        __exact_turn_host("local/meter#read", JSON.stringify({ label: word }));
    });
}
export function __exactLocalPump() {
    const text = __exact_turn_host("poll", "");
    if (!text) return false;
    const [, kind, body] = /^\d+:(.)(.*)$/.exec(text);
    kind === "+" ? settle[0](JSON.parse(body).label) : settle[1](new Error(body));
    return true;
}
"#;

#[cfg(feature = "script")]
#[test]
fn seeded_a_function_of_app_ts_awaits_the_provider() {
    let source = r#"use hold from "local/meter"
component App:
  mutation shown as shape string
  mutation held as shape bool
  action go:
    send shown = label("Meter")
  action wait:
    send held = hold()
  view:
    column align-items="start":
      button "Go" press=go testId="go"
      button "Hold" press=wait testId="hold"
      text match shown { case some(t) => `Read ${t}`, case none => "Nothing" }
"#;
    let dir = tempfile::tempdir().unwrap();
    let files = [
        "app.json",
        "modules/meter/module.contract",
        "modules/meter/windows/lib.rs",
    ];
    fs::create_dir_all(dir.path().join("modules/meter/windows")).unwrap();
    for file in files {
        fs::copy(root().join(file), dir.path().join(file)).unwrap();
    }
    let path = dir.path().join("app.contract");
    fs::write(&path, source).unwrap();
    // The compiler links what the file imports.
    let import = "import { read } from 'local/meter';";
    fs::write(dir.path().join("app.ts"), import).unwrap();
    let compiled = contract::CompileSession::new()
        .compile_path_ported_for_target(&path, "windows")
        .unwrap_or_else(|errors| panic!("{}", contract::format_compile_errors(&errors)));
    let contract::PortCompiled::Ordinary(plan, _) = compiled else {
        panic!("the page has no collection")
    };
    let open = |source: &str| {
        let module = exact_js_ibex_compile::compile_module("app.ts", source).unwrap();
        let app = App {
            providers: Some(BUILT.into()),
            script: true,
            module: module.bytes,
            ..describe(dir.path(), false).unwrap()
        };
        let runner = admit(&plan, &app).unwrap();
        let bytes = encode(&app, &plan, &Art::default()).unwrap();
        let data = dir.path().join("data");
        check_linked(&bytes, runner, link(BUILT, packages, |_| Some(data)))
    };
    let mut page = show(open(FUNCTION));
    page.says("Nothing");
    click(&mut page.display, "go");
    page.says("Read Meter");
    // The page still calls the module itself.
    click(&mut page.display, "hold");
    appears(&dir.path().join("data/modules/meter/held"));
    let error = open("export const other = 1;").err().unwrap();
    assert!(error.contains("label"), "{error}");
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

#[test]
fn a_program_without_the_data_crate_names_the_unanswered_query() {
    let plan = contract::compile(
        "component App:\n  resource title = article(1) as shape string\n  view:\n    text title\n",
    )
    .unwrap();
    let app = App {
        providers: Some("queries:reader".into()),
        ..describe(&root(), false).unwrap()
    };
    let runner = admit(&plan, &app).unwrap();
    assert_eq!(runner, Runner::Standard);
    let bytes = encode(&app, &plan, &Art::default()).unwrap();
    let error = check(&bytes, runner).err().unwrap();
    assert!(error.contains("article"), "{error}");
}

#[cfg(feature = "provider-images")]
#[test]
fn a_module_without_a_decoder_registers_none_for_its_pictures() {
    let data = tempfile::tempdir().unwrap();
    let (_, _, page) = load(BUILT, packages, data.path()).unwrap();
    assert!(page.artwork.unwrap().decoders.is_none());
}

#[test]
fn a_call_needs_every_grant_including_the_computed_program() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for (file, source) in local::install::files("process").unwrap() {
        let path = root.join("modules/process").join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, source).unwrap();
    }
    fs::write(root.join("app.json"),r#"{"app":{"id":"example.setup","name":"Setup"},"packages":["local/process"],"grants":["process.run node"]}"#).unwrap();
    let path = root.join("app.contract");
    fs::write(&path,r#"use run, ProcessResult from "local/process"

component App:
  mutation setup as shape ProcessResult
  action install(tool: string):
    send setup = run(command=tool, args=["setup.mjs"], cwd="C:/work/site", env="login", timeoutMs=30000)
  view:
    column:
      button "Set up" press=install("node") testId="allowed"
      button "Other" press=install("node.exe") testId="denied"
      match setup:
        case some(result):
          text ("Ran " + result.stdout)
        case none:
          text (failed(setup) ? "Refused" : "")
"#).unwrap();
    let compiled = contract::CompileSession::new()
        .compile_path_ported_for_target(&path, "windows")
        .unwrap_or_else(|errors| panic!("{}", contract::format_compile_errors(&errors)));
    let contract::PortCompiled::Ordinary(plan, _) = compiled else {
        panic!()
    };
    let plans = contract::app_code_plans(root, Some(&plan), Some("windows")).unwrap();
    assert_eq!(plans.process_programs, ["node"]);
    assert!(!plans
        .process_programs
        .iter()
        .any(|program| program == "node.exe"));
}
