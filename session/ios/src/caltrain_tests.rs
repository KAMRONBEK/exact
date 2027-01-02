use super::*;
use exact_apple_tool::calls_wire::{AppCallCause, AppCallRequest, AppCallTurn};
use exact_engine_api::{Cause, Verdict};

pub(super) struct Scratch(pub(super) PathBuf, pub(super) exact_session::CarrierStarts);

impl Scratch {
    pub(super) fn new() -> Self {
        Self::at(Path::new("/tmp").join(format!(
            "ex-ios-home-{}-{}",
            std::process::id(),
            exact_session_host::lease::now_ms()
        )))
    }

    pub(super) fn at(path: PathBuf) -> Self {
        #[cfg(debug_assertions)]
        let starts = exact_session::CarrierStarts::counting();
        #[cfg(not(debug_assertions))]
        let starts = exact_session::CarrierStarts::default();
        Self(path, starts)
    }

    fn launch(&self, app: &str) -> Result<Ios, String> {
        let source = exact_apple_tool::root().join("apps").join(app);
        let staged = stage_app(&source, self.0.join("app"));
        self.launch_from(app, &staged)
    }

    pub(super) fn launch_from(&self, id: &str, app: &Path) -> Result<Ios, String> {
        Ios::launch_on(id, app, &self.0, true, self.1.clone(), || {
            self.0.join("host.sock")
        })
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
#[ignore = "opens Caltrain on a dedicated iOS simulator"]
fn resident_caltrain_home() {
    run_caltrain_home(std::env::var_os("EXACT_CALTRAIN_CHECK_CENSUS").is_some());
}

#[test]
#[ignore = "checks iPhone surfaces, station input and the iPad pointer"]
fn resident_caltrain_home_remaining_coverage() {
    run_caltrain_home(true);
}

fn run_caltrain_home(check_coverage: bool) {
    let root = exact_apple_tool::root();
    let source = root.join("apps/caltrain");
    // Keep data/Cargo.toml at the same depth so its runner path still reaches the workspace.
    let staged = Scratch::at(root.join(format!(
        "target/session-ios-caltrain-home-{}",
        std::process::id()
    )));
    let app = stage_app(&source, staged.0.clone());
    let entries = |path: &Path| {
        fs::read_dir(path)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect::<std::collections::BTreeSet<_>>()
    };
    let before = entries(&source);
    let before_in_place = entries(&app);
    let scratch = Scratch::new();
    let launched = scratch.launch_from("caltrain", &app);
    assert_eq!(
        entries(&source),
        before,
        "Caltrain checkout changed during launch"
    );
    let mut host = match launched {
        Ok(host) => host,
        Err(refusal) => {
            assert!(
                !scratch.0.join("caltrain/lease.json").exists(),
                "a refused launch keeps a lease: {refusal}"
            );
            assert!(
                app.join(".exact/carrier").is_dir(),
                "Caltrain carrier did not reach its staged app: {refusal}"
            );
            assert_ne!(
                entries(&app),
                before_in_place,
                "the in-place carrier write must be visible to the checkout check"
            );
            panic!("launch Caltrain: {refusal}");
        }
    };
    host.seed = if std::env::var_os("EXACT_CALTRAIN_HIDDEN_BAR_SEED").is_some() {
        "measure-caltrain-home-hidden-bar"
    } else {
        "measure-caltrain-home"
    }
    .into();
    host.restart(None)
        .expect("start the Canvas measurements before opening");
    let opened = host.send(Record::Open("/".into()));
    assert!(
        matches!(opened.result, Ok(Answered::Opened(Ok(ref url))) if url == "/"),
        "{opened:?}"
    );
    let shown = host.send(Record::Texts(String::new()));
    assert!(
        matches!(shown.result, Ok(Answered::Texts(ref texts)) if texts.iter().any(|s| s == "Mountain View")),
        "awaited UIKit Home: {shown:?}"
    );
    // The Home heading reads the station resource. The nearby resource has its own delivery.
    let station = host.send(Record::Texts("station-name".into()));
    assert!(
        matches!(station.result, Ok(Answered::Texts(ref texts)) if texts == &["Mountain View"]),
        "awaited UIKit station name: {station:?}"
    );
    let observed = host
        .call_exchange(AppCallRequest::Inspect)
        .unwrap()
        .inspection
        .unwrap();
    let calls = observed.calls;
    let turns = observed.turns;
    let call = |source: &str| {
        calls
            .iter()
            .find(|c| c.source == source && c.settled.as_deref() == Some("answered"))
            .unwrap_or_else(|| panic!("{source} was not answered: {calls:?}"))
    };
    let location = call("defaultLocation");
    let nearest = call("nearest");
    assert_eq!(location.target, "location");
    assert_eq!(nearest.target, "nearby");
    let opening = turns
        .iter()
        .find(|t| {
            matches!(&t.cause, AppCallCause::Engine(Cause::Open(url)) if url == "/")
                && t.released.contains(&location.ticket)
        })
        .expect("Open releases defaultLocation");
    assert!(!opening.released.contains(&nearest.ticket));
    let location_answer = turns
        .iter()
        .find(|t| t.cause == AppCallCause::Engine(Cause::Deliver(location.ticket)))
        .expect("defaultLocation needs a separate delivery turn");
    assert!(location_answer.index > opening.index);
    assert_eq!(
        location_answer.verdict,
        exact_session_host::Verdict::Accepted
    );
    assert!(location_answer.released.contains(&nearest.ticket));
    assert!(turns.iter().any(|t| {
        t.index > location_answer.index
            && t.cause == AppCallCause::Engine(Cause::Deliver(nearest.ticket))
            && t.writes.iter().any(|w| w.slot == "nearby")
    }));
    let board = texts(&mut host, "board-north");
    let expected_north = departure(&turns, "northBoard");
    assert!(
        board.iter().any(|line| line.contains(&expected_north)),
        "the carrier's first northbound departure {expected_north} is absent in {board:?}"
    );
    eprintln!("Home station Mountain View with first northbound departure {expected_north}");
    let before_map = map_ink(&mut host);
    assert!(before_map["line"].as_u64().unwrap() > 0, "{before_map}");
    assert!(before_map["train"].as_u64().unwrap() > 0, "{before_map}");
    eprintln!("Home map pixels {before_map}");
    let pictures = std::env::var_os("EXACT_CALTRAIN_PICTURES");
    capture_home(&mut host, pictures.as_deref().map(Path::new));
    measure_minutes(&mut host);

    host.send(Record::Url);
    let home = canvas_work(&host);
    assert_eq!(home["refused"], 0, "{home}");
    press(&mut host, "change-station");
    assert!(matches!(host.send(Record::Url).result, Ok(Answered::Url(url)) if url == "/stations"));
    assert_eq!(texts(&mut host, "station-search"), [""]);
    let picker = canvas_work(&host);
    eprintln!("Station control opens the picker: {home} -> {picker}");
    search_palo_alto(&mut host);
    let before_selection = canvas_work(&host);
    eprintln!("Station search finds the result: {picker} -> {before_selection}");
    press(&mut host, "station-paloalto");
    assert!(matches!(host.send(Record::Url).result, Ok(Answered::Url(url)) if url == "/"));
    assert_eq!(texts(&mut host, "station-name"), ["Palo Alto"]);
    let after_map = map_ink(&mut host);
    let after = canvas_work(&host);
    assert_eq!(after["refused"], 0, "{after}");
    assert_eq!(
        after["draws"].as_u64().unwrap() - before_selection["draws"].as_u64().unwrap(),
        1,
        "station selection should redraw the map once: {before_selection} -> {after}"
    );
    assert_ne!(
        before_map["trainRow"], after_map["trainRow"],
        "{before_map} -> {after_map}"
    );
    eprintln!("Station Palo Alto with updated map pixels {after_map}");
    assert_eq!(
        entries(&source),
        before,
        "Caltrain checkout changed during Home"
    );
    if check_coverage {
        check_remaining_coverage(host, &app);
    } else if host.seed == "measure-caltrain-home" {
        seed_automatic_insets(&mut host);
        seed_broken_board_mask(&mut host);
    }
}

fn seed_broken_board_mask(host: &mut Ios) {
    host.seed = "measure-caltrain-home-broken-board-mask".into();
    host.restart(None)
        .expect("reopen with the broken board mask");
    let opened = host.send(Record::Open("/".into()));
    assert!(matches!(opened.result, Ok(Answered::Opened(Ok(ref url))) if url == "/"));
    texts(host, "caltrain-main");
    let boards = &host.presentation["home"]["boards"];
    let refusal = serde_json::json!({"error": "mounted board mask has no readable shape path"});
    assert_eq!(
        boards,
        &serde_json::json!([refusal, refusal]),
        "the pathless masks must refuse both boards"
    );
    eprintln!("pathless board masks refused: {boards}");
}

fn seed_automatic_insets(host: &mut Ios) {
    host.seed = "measure-caltrain-home-automatic-insets".into();
    host.restart(None)
        .expect("reopen with UIKit's automatic insets");
    let opened = host.send(Record::Open("/".into()));
    assert!(matches!(opened.result, Ok(Answered::Opened(Ok(ref url))) if url == "/"));
    texts(host, "caltrain-main");
    let reading = &host.presentation["home"]["scroll"];
    let mut failures = Vec::new();
    check_home_scroll("automatic-insets seed", "portrait", reading, &mut failures);
    assert_eq!(failures.len(), 1, "{reading}");
    assert_eq!(reading["adjustment"], 0, "{reading}");
    assert_ne!(reading["inset"], reading["adjustedInset"], "{reading}");
    assert_ne!(
        reading["marker"]["committed"], reading["marker"]["presented"],
        "{reading}"
    );
    eprintln!("automatic insets refused: {}", failures[0]);
}

#[test]
fn caltrain_census_requires_changed_pixels_and_the_observed_key() {
    use serde_json::json;

    let turns = [surface_turn(Verdict::Accepted)];
    let findings = |row| census_findings(serde_json::from_value(row).unwrap(), &turns);
    assert_eq!(
        findings(
            json!({"station":true, "glass":0, "stack":{"card":"card-departure", "pixels":25}})
        ),
        ["glass pixels"],
    );
    assert_eq!(
        findings(
            json!({"station":false, "glass":25, "stack":{"card":"card-departure", "pixels":0}})
        ),
        ["station key", "stack pixels"],
    );
    assert_eq!(
        findings(json!({
            "station":{"error":"search field is not hittable"},
            "glass":{"error":"no screenshot image before interaction"},
            "stack":{"error":"the surface kept changing after interaction"},
        })),
        [
            "station key: search field is not hittable",
            "glass pixels: no screenshot image before interaction",
            "stack pixels: the surface kept changing after interaction",
        ],
    );
    assert_eq!(
        findings(json!({"station":true, "glass":25, "stack":{"error":"card is not hittable"}})),
        ["stack pixels: card is not hittable"],
    );
    assert!(
        serde_json::from_value::<Census>(json!({"station":true, "glass":25, "stack":null}))
            .is_err()
    );
}

#[test]
fn caltrain_census_reports_uncommitted_surface_taps() {
    for (pixels, turns) in [
        (0, vec![]),
        (25, vec![surface_turn(Verdict::CommitRefused)]),
    ] {
        let census = serde_json::from_value(serde_json::json!({
            "station": true, "glass": pixels, "stack": {"card": "card-departure", "pixels": pixels},
        }))
        .unwrap();
        assert_eq!(
            census_findings(census, &turns),
            [
                "glass pixels: the Ink tap did not commit a material change",
                "stack pixels: the departure card tap did not commit a focus change",
            ],
        );
    }
}

#[test]
fn caltrain_census_refuses_a_different_departures_focus_write() {
    let census = serde_json::from_value(serde_json::json!({
        "station": true, "glass": 25, "stack": {"card": "card-other", "pixels": 0},
    }))
    .unwrap();
    assert_eq!(
        census_findings(census, &[surface_turn(Verdict::Accepted)]),
        ["stack pixels: the departure card tap did not commit a focus change"],
    );
}

fn surface_turn(verdict: Verdict) -> AppCallTurn {
    use exact_engine_api::{Event, Write};
    AppCallTurn {
        index: 0,
        cause: AppCallCause::Engine(Cause::Event(Event::Press { node: 1 })),
        reads: vec![],
        writes: [("material", r#""ink""#), ("focus", r#""departure""#)]
            .into_iter()
            .map(|(slot, value)| Write {
                slot: slot.into(),
                value: value.into(),
                source: None,
            })
            .collect(),
        verdict,
        released: vec![],
        cancelled: vec![],
        url: "/".into(),
    }
}

#[derive(Debug, serde::Deserialize)]
#[serde(untagged)]
enum Observation<T> {
    Observed(T),
    Failed { error: String },
}

#[derive(Debug, serde::Deserialize)]
struct Census {
    station: Observation<bool>,
    glass: Observation<u64>,
    stack: Observation<StackReading>,
}

#[derive(Debug, serde::Deserialize)]
struct StackReading {
    card: String,
    pixels: u64,
}

fn committed_focus(turns: &[AppCallTurn], card: &str) -> bool {
    let Some(departure) = card.strip_prefix("card-").filter(|id| !id.is_empty()) else {
        return false;
    };
    turns
        .iter()
        .rev()
        .filter(|turn| turn.verdict == Verdict::Accepted)
        .flat_map(|turn| turn.writes.iter().rev())
        .find(|write| write.slot == "focus")
        .is_some_and(|write| {
            serde_json::from_str::<String>(&write.value).is_ok_and(|value| value == departure)
        })
}

fn census_findings(census: Census, turns: &[AppCallTurn]) -> Vec<String> {
    let mut failures = Vec::new();
    match census.station {
        Observation::Observed(true) => {}
        Observation::Observed(false) => failures.push("station key".into()),
        Observation::Failed { error } => failures.push(format!("station key: {error}")),
    }
    let committed_writes = || {
        turns
            .iter()
            .filter(|turn| turn.verdict == Verdict::Accepted)
            .flat_map(|turn| &turn.writes)
    };
    let (stack, focused) = match census.stack {
        Observation::Observed(reading) => (
            Observation::Observed(reading.pixels),
            committed_focus(turns, &reading.card),
        ),
        Observation::Failed { error } => (Observation::Failed { error }, false),
    };
    for (name, observation, witnessed, missing) in [
        (
            "glass pixels",
            census.glass,
            committed_writes().any(|write| write.slot == "material" && write.value == r#""ink""#),
            "the Ink tap did not commit a material change",
        ),
        (
            "stack pixels",
            stack,
            focused,
            "the departure card tap did not commit a focus change",
        ),
    ] {
        match observation {
            Observation::Observed(_) if !witnessed => failures.push(format!("{name}: {missing}")),
            Observation::Observed(0) => failures.push(name.into()),
            Observation::Observed(_) => {}
            Observation::Failed { error } => failures.push(format!("{name}: {error}")),
        }
    }
    failures
}

fn check_remaining_coverage(mut host: Ios, app: &Path) {
    let dir = Scratch::at(census_observer_path().unwrap());
    let observer = build_observer(&dir.0, &host.product.identifier).unwrap();
    let command = observer(host.device_id().unwrap(), "testCaltrainCensus").unwrap();
    check_phone(&mut host, &dir.0, command);
    host.stop().unwrap();
    host.close().unwrap();

    // Install the same product on the iPad, with a fresh simulator and turn record.
    let pad = Simulator::pad(&format!("caltrain-pad-{}", std::process::id())).unwrap();
    let mut host = host;
    let holder = exact_session_host::lease::Holder::current("caltrain", app).unwrap();
    let mut device = pool::Device::borrow_ready(holder, &pad.id).unwrap();
    exact_apple_tool::simulator::record_lease(&host.lease, "caltrain", Some(&pad.id)).unwrap();
    device.install(&host.product).unwrap();
    host.device = Some(device);
    host.start_with("").unwrap();
    check_pad(&mut host, observer(&pad.id, "testResultHover").unwrap());
}

fn search_palo_alto(host: &mut Ios) {
    let typed = host.send(Record::Type {
        test_id: "station-search".into(),
        text: "Palo".into(),
    });
    assert!(
        matches!(
            typed.result,
            Ok(Answered::Input {
                verdict: Verdict::Accepted,
                ..
            })
        ),
        "{typed:?}"
    );
    assert_eq!(texts(host, "station-search"), ["Palo"]);
}

fn check_pad(host: &mut Ios, command: std::process::Command) {
    let opened = host.send(Record::Open("/stations".into()));
    assert!(matches!(opened.result, Ok(Answered::Opened(Ok(ref url))) if url == "/stations"));
    search_palo_alto(host);
    let before = read_turns(host).unwrap();
    crate::control_session_tests::xcode(command).unwrap();
    let after = read_turns(host).unwrap();
    let turns = after.strip_prefix(before.as_slice()).unwrap();
    let hover = turns
        .iter()
        .filter(|turn| turn.verdict == Verdict::Accepted)
        .filter_map(|turn| {
            use exact_apple_tool::calls_wire::{NativeCause, NativeInput};
            let AppCallCause::Native(NativeCause::Event(NativeInput::Native {
                kind, target, ..
            })) = &turn.cause
            else {
                return None;
            };
            let value = |slot: &str| {
                turn.writes
                    .iter()
                    .find(|w| w.slot == slot)
                    .map(|w| w.value.as_str())
            };
            Some((
                kind.as_str(),
                target.node,
                value("hoverId"),
                value("hoverOn")?,
            ))
        })
        .collect::<Vec<_>>();
    let [("HoverEnter", entered, Some(r#""paloalto""#), "true"), ("HoverLeave", left, _, "false")] =
        hover.as_slice()
    else {
        panic!("expected pointer entry and exit on Palo Alto: {turns:?}")
    };
    assert_eq!(entered, left, "the pointer left a different station row");
    eprintln!("Palo Alto pointer events: {hover:?}");
}

fn check_phone(host: &mut Ios, dir: &Path, command: std::process::Command) {
    let deck = host.send(Record::Open("/web-deck".into()));
    assert!(matches!(deck.result, Ok(Answered::Opened(Ok(ref url))) if url == "/web-deck"));
    assert_eq!(texts(host, "deck-loaded"), ["false"]);
    press(host, "deck-card");
    assert_eq!(texts(host, "deck-message"), ["deck-tapped"]);
    let home = host.send(Record::Open("/".into()));
    assert!(matches!(home.result, Ok(Answered::Opened(Ok(ref url))) if url == "/"));
    let (observation, turns) = observe_caltrain(host, &dir.join("focus-witness"), command)
        .expect("read Caltrain pixels, key and committed turns");
    eprintln!("Caltrain UIKit census: {observation:?}");
    let failures = census_findings(observation, &turns);
    assert!(
        failures.is_empty(),
        "UIKit census observation failed:\n{}",
        failures.join("\n"),
    );
}

fn census_observer_path() -> Result<PathBuf, String> {
    let parent = exact_apple_tool::build::product_directory("caltrain-census-observer");
    let stamp = checked(std::time::SystemTime::UNIX_EPOCH.elapsed())?.as_nanos();
    let path = parent.join(format!("{}-{stamp}", std::process::id()));
    checked(fs::create_dir_all(&parent))?;
    fs::create_dir(&path).map_err(|error| format!("create census observer {path:?}: {error}"))?;
    Ok(path)
}

#[test]
fn caltrain_census_observers_own_distinct_projects() {
    let first = census_observer_path().unwrap();
    let second = census_observer_path().unwrap();
    assert_ne!(first, second, "separate runs may not share DerivedData");
    let first = Scratch::at(first);
    let second = Scratch::at(second);
    let witness = second.0.join("build");
    fs::create_dir(&witness).unwrap();
    drop(first);
    assert!(
        witness.is_dir(),
        "releasing one project removed the next run's DerivedData"
    );
}

fn build_observer(
    dir: &Path,
    identifier: &str,
) -> Result<impl Fn(&str, &str) -> Result<std::process::Command, String>, String> {
    use crate::control_session_tests::{xcode, xcode_command};
    use exact_apple_tool::{root, run, strings};

    let developer = match std::env::var("DEVELOPER_DIR") {
        Ok(directory) => directory,
        Err(_) => checked(run("xcode-select", &strings(&["-p"])))?,
    };
    let project = dir.join("Observe.xcodeproj");
    let scheme = "xcshareddata/xcschemes/Observe.xcscheme";
    checked(fs::create_dir_all(project.join(scheme).parent().unwrap()))?;
    let template = root().join("apple/tool/tests/dialog_access/Observe.xcodeproj");
    for path in ["project.pbxproj", scheme] {
        checked(fs::copy(template.join(path), project.join(path)))?;
    }
    let source = include_str!("../tests/caltrain-observation/Observe.swift");
    let bundle = checked(serde_json::to_string(identifier))?;
    let witness = dir.join("focus-witness");
    checked(fs::create_dir(&witness))?;
    let pictures = std::env::var_os("EXACT_CALTRAIN_PICTURES")
        .map(|path| checked(serde_json::to_string(&checked(fs::canonicalize(path))?)))
        .transpose()?
        .unwrap_or_else(|| "nil".into());
    let witness_path = checked(serde_json::to_string(&witness))?;
    checked(fs::write(
        dir.join("Observe.swift"),
        format!(
            "{source}\nprivate let bundleIdentifier = {bundle}\nprivate let focusWitnessPath = {witness_path}\nprivate let picturePath: String? = {pictures}\n"
        ),
    ))?;
    let derived = dir.join("build");
    let mut build = xcode_command(
        &developer,
        &project,
        &derived,
        "generic/platform=iOS Simulator",
        "build-for-testing",
    )?;
    build.arg("TARGETED_DEVICE_FAMILY=1,2");
    xcode(build)?;
    Ok(move |device: &str, test: &str| {
        let mut command = xcode_command(
            &developer,
            &project,
            &derived,
            &format!("id={device}"),
            "test-without-building",
        )?;
        command.arg(format!("-only-testing:Observe/Observe/{test}"));
        Ok(command)
    })
}

fn read_turns(host: &mut Ios) -> Result<Vec<AppCallTurn>, String> {
    let response = host
        .call_exchange(AppCallRequest::Inspect)
        .map_err(|error| error.message)?;
    Ok(response
        .inspection
        .ok_or("Caltrain returned no turn record")?
        .turns)
}

fn observe_caltrain(
    host: &mut Ios,
    witness: &Path,
    command: std::process::Command,
) -> Result<(Census, Vec<AppCallTurn>), String> {
    use crate::control_session_tests::xcode;
    let before = read_turns(host)?;
    let log = std::thread::scope(|scope| {
        let run = scope.spawn(move || xcode(command));
        witness_focus_tap(witness, || run.is_finished(), || read_turns(host))?;
        run.join().map_err(|_| "the Caltrain observer panicked")?
    })?;
    let mut records = log
        .lines()
        .filter_map(|line| line.trim().strip_prefix("CALTRAIN-CENSUS "));
    let record = records.next().ok_or("XCTest wrote no Caltrain census")?;
    if records.next().is_some() {
        return Err("XCTest wrote more than one Caltrain census".into());
    }
    let after = read_turns(host)?;
    let turns = after
        .strip_prefix(before.as_slice())
        .ok_or("Caltrain's turn history changed during the observation")?;
    Ok((checked(serde_json::from_str(record))?, turns.to_vec()))
}

fn witness_focus_tap(
    witness: &Path,
    finished: impl Fn() -> bool,
    mut read_turns: impl FnMut() -> Result<Vec<AppCallTurn>, String>,
) -> Result<(), String> {
    let request = witness.join("request");
    let pause = Duration::from_millis(50);
    while !finished() && !request.is_file() {
        std::thread::sleep(pause);
    }
    if finished() {
        return Ok(());
    }
    let card = checked(fs::read_to_string(request))?;
    let before = read_turns()?;
    checked(fs::write(witness.join("ready"), []))?;
    let end = Instant::now() + Duration::from_secs(6);
    while !finished() && Instant::now() < end {
        let turns = read_turns()?;
        let since_tap = turns
            .strip_prefix(before.as_slice())
            .ok_or("Caltrain's turn history changed during the card tap")?;
        if committed_focus(since_tap, &card) {
            return checked(fs::write(witness.join("committed"), []));
        }
        std::thread::sleep(pause);
    }
    Ok(())
}

fn texts(host: &mut Ios, id: &str) -> Vec<String> {
    let reply = host.send(Record::Texts(id.into()));
    match reply.result {
        Ok(Answered::Texts(texts)) => texts,
        _ => panic!("read {id}: {reply:?}"),
    }
}

fn press(host: &mut Ios, id: &str) {
    let reply = host.send(Record::Press(id.into()));
    assert!(
        matches!(
            reply.result,
            Ok(Answered::Input {
                verdict: Verdict::Accepted,
                ..
            })
        ),
        "press {id}: {reply:?}"
    );
}

fn departure(turns: &[AppCallTurn], target: &str) -> String {
    let write = turns
        .iter()
        .flat_map(|turn| &turn.writes)
        .find(|write| write.slot == target)
        .unwrap_or_else(|| panic!("the app did not answer {target}"));
    let board: serde_json::Value = serde_json::from_str(&write.value).unwrap();
    format!(
        "Train {} · {} to {}",
        board[0][1].as_f64().unwrap() as u64,
        board[0][2].as_str().unwrap(),
        board[0][3].as_str().unwrap()
    )
}

fn canvas_work(host: &Ios) -> serde_json::Value {
    assert!(
        host.presentation["draws"].is_u64(),
        "the resident Canvas work reading is missing"
    );
    host.presentation.clone()
}

fn map_ink(host: &mut Ios) -> serde_json::Value {
    let start = Instant::now();
    loop {
        let _ = host.send(Record::Texts("line-map".into()));
        let work = canvas_work(host);
        assert!(
            work["drawerFailure"].is_null() || work["drawerFailure"] == "",
            "{work}"
        );
        if (work["map"]["line"].as_u64().unwrap_or(0) > 0
            && work["map"]["train"].as_u64().unwrap_or(0) > 0)
            || start.elapsed() > Duration::from_secs(4)
        {
            return work["map"].clone();
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn measure_minutes(host: &mut Ios) {
    let calls = |host: &mut Ios| {
        host.call_exchange(AppCallRequest::Inspect)
            .unwrap()
            .inspection
            .unwrap()
            .calls
            .len()
    };
    for minute in 1..=2 {
        let _ = host.send(Record::Url);
        let start_work = canvas_work(host);
        let first_call = calls(host);
        let start = Instant::now();
        let mut reading = 0.;
        for _ in 0..60 {
            let tick = host.send(Record::Clock { by_ms: Some(1000.) });
            let Ok(Answered::Clocked { now_ms }) = tick.result else {
                panic!("tick: {tick:?}")
            };
            reading = now_ms;
        }
        assert_eq!(reading, minute as f64 * 60_000.);
        let _ = host.send(Record::Url);
        let end = canvas_work(host);
        assert_eq!(end["refused"], 0, "{end}");
        let delta = |key: &str| end[key].as_u64().unwrap() - start_work[key].as_u64().unwrap();
        eprintln!(
            "Home minute {minute}: {} app calls, {} draws, {} drawing rows, {} updated nodes, {} retained-root visits, {} acknowledged revisions, {:.1} ms elapsed",
            calls(host) - first_call, delta("draws"), delta("drawingRows"), delta("updatedNodes"),
            delta("rootVisits"), delta("revision"), start.elapsed().as_secs_f64() * 1000.
        );
    }
}

fn capture_home(host: &mut Ios, path: Option<&Path>) {
    if let Some(path) = path {
        fs::create_dir_all(path).expect("create the Caltrain picture directory");
    }
    let device = host.device_id().unwrap().to_owned();
    let mut failures = Vec::new();
    for appearance in ["light", "dark"] {
        checked(exact_apple_tool::run(
            "xcrun",
            &exact_apple_tool::strings(&["simctl", "ui", &device, "appearance", appearance]),
        ))
        .unwrap();
        let started = Instant::now();
        let mut stable_since = None;
        let dark = appearance == "dark";
        loop {
            let _ = host.send(Record::Texts("line-map".into()));
            let work = canvas_work(host);
            if work["dark"] == dark
                && work["mapGround"].as_f64().is_some_and(|ground| {
                    if dark {
                        ground < 40.
                    } else {
                        ground > 240.
                    }
                })
            {
                let stable = stable_since.get_or_insert_with(Instant::now);
                if stable.elapsed() >= Duration::from_millis(300) {
                    eprintln!("Home {appearance} map background {}", work["mapGround"]);
                    let map = &work["map"];
                    let count = |key: &str| map[key].as_f64().expect("UIKit map bitmap");
                    let scale =
                        count("pixelWidth") / work["mapWidth"].as_f64().expect("UIKit map width");
                    let offset = count("trainColumn") - count("railColumn");
                    assert!((offset + 18. * scale).abs() <= 1., "{appearance}: {map}");
                    assert!(
                        ((count("trainRow") + 0.5) / scale - 190.5).abs() <= 0.5,
                        "{appearance}: {map}"
                    );
                    break;
                }
            } else {
                stable_since = None;
            }
            assert!(
                started.elapsed() < Duration::from_secs(4),
                "capture {appearance}: {work}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        texts(host, "caltrain-main");
        let home = &host.presentation["home"];
        check_home_scroll(appearance, "portrait", &home["scroll"], &mut failures);
        let header = &home["header"];
        let controls = header["controls"]
            .as_array()
            .expect("UIKit header controls");
        assert_eq!(controls.len(), 9, "{appearance}: {header}");
        for control in controls {
            assert!(
                inside(&control["frame"], &header["content"]),
                "{appearance}: {control} leaves {}",
                header["content"]
            );
        }
        let departure = &home["departure"];
        assert!(
            inside(&departure["frame"], &departure["row"]),
            "{appearance}: {departure}"
        );
        assert_eq!(departure["lines"], 2, "{appearance}: {departure}");
        assert_eq!(departure["limit"], 0, "{appearance}: {departure}");
        assert_eq!(departure["breakMode"], 0, "{appearance}: {departure}");
        let accent = if dark { "#ff9b90ff" } else { "#a92d21ff" };
        for (index, id) in ["brand", "board-north", "deck-toggle", "map-mv"]
            .into_iter()
            .enumerate()
        {
            let ink = &home["ink"][index];
            assert_eq!(ink["tint"], accent, "{appearance} {id}: {ink}");
            assert_eq!(ink["paint"], accent, "{appearance} {id}: {ink}");
        }
        for (index, rows) in [28, 32].into_iter().enumerate() {
            let board = &home["boards"][index];
            let id = ["board-north", "board-south"][index];
            assert_eq!(board["rows"], rows, "{appearance} {id}: {board}");
            assert_eq!(
                board["radii"],
                serde_json::json!([16, 16, 16, 16]),
                "{appearance} {id}: {board}"
            );
            assert_eq!(
                board["clip"], board["viewport"],
                "{appearance} {id} viewport clipped: {board}"
            );
        }
        home_screenshot(&device, path, appearance, "portrait");
        if host.seed == "measure-caltrain-home" {
            for (request, state) in [("landscape", "landscape"), ("portrait", "restored")] {
                host.exchange_wire(&serde_json::json!({ "homeRotate": request }))
                    .unwrap();
                let started = Instant::now();
                let mut stable_since = None;
                loop {
                    // The navigation and viewport samples can settle on different display turns.
                    host.send(Record::Texts("caltrain-main".into()));
                    let reading = &host.presentation["home"]["scroll"];
                    let dimension = |index| reading["window"][index].as_f64().unwrap_or(0.);
                    assert!(reading["rotationError"].is_null(), "{reading}");
                    let rotated = (dimension(2) > dimension(3)) == (request == "landscape");
                    if dimension(2) > 0. && rotated && reading["window"] == reading["presented"] {
                        if stable_since.get_or_insert_with(Instant::now).elapsed()
                            >= Duration::from_millis(300)
                        {
                            check_home_scroll(appearance, state, reading, &mut failures);
                            break;
                        }
                    } else {
                        stable_since = None;
                    }
                    assert!(
                        started.elapsed() < Duration::from_secs(5),
                        "{state}: {reading}"
                    );
                    std::thread::sleep(Duration::from_millis(20));
                }
                home_screenshot(&device, path, appearance, state);
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn check_home_scroll(appearance: &str, state: &str, reading: &Value, failures: &mut Vec<String>) {
    eprintln!("Home {appearance} {state} scroll geometry {reading}");
    // UIKit puts a frame on whole pixels, at most a quarter of a point away on a 2x screen.
    let marker = &reading["marker"];
    let on_grid = (0..4).all(|i| {
        let at = |key: &str| marker[key][i].as_f64().unwrap_or(f64::NAN);
        (at("committed") - at("presented")).abs() <= 0.25
    });
    if reading["checked"].as_u64().unwrap_or(0) == 0
        || reading["offset"] != serde_json::json!([0, 0])
        || reading["inset"] != reading["adjustedInset"]
        || reading["committed"] != reading["presented"]
        || !on_grid
        || !reading["mismatch"].is_null()
    {
        failures.push(format!(
            "untouched Home must sit at its committed geometry ({appearance} {state}): {reading}"
        ));
    }
}

fn home_screenshot(device: &str, path: Option<&Path>, appearance: &str, state: &str) {
    let Some(path) = path else { return };
    let file = path.join(format!("caltrain-home.{appearance}.{state}.png"));
    checked(exact_apple_tool::run(
        "xcrun",
        &exact_apple_tool::strings(&["simctl", "io", device, "screenshot", file.to_str().unwrap()]),
    ))
    .unwrap();
}

fn inside(frame: &Value, container: &Value) -> bool {
    let read = |rect: &Value, index: usize| rect[index].as_f64().expect("UIKit rectangle");
    (0..2).all(|axis| {
        let min = read(frame, axis);
        let edge = read(container, axis);
        min >= edge - 0.5 && min + read(frame, axis + 2) <= edge + read(container, axis + 2) + 0.5
    })
}

#[cfg(debug_assertions)]
fn no_carrier(starts: &exact_session::CarrierStarts) -> Result<(), String> {
    match starts.count() {
        0 => Ok(()),
        count => Err(format!("Hello observed {count} app-source carrier starts")),
    }
}

#[cfg(debug_assertions)]
fn seed_exited_carrier(scratch: &Scratch) {
    use exact_engine_api::{Call, Reply};
    use std::process::Command;

    let exited = scratch.0.join("exited");
    let marker = exited.clone();
    let mut channel = exact_session::CarrierChannel::with_starts(
        Box::new(move || {
            let mut command = Command::new("/bin/sh");
            command
                .args([
                    "-c",
                    r#"IFS= read -r request || exit 4; (exit 3) & wait "$!"; [ "$?" = 3 ] && : > "$1""#,
                    "carrier-seed",
                ])
                .arg(&marker);
            command
        }),
        scratch.1.clone(),
    );
    let capability = serde_json::from_value(serde_json::json!({
        "session": 1, "generation": 1, "owner": 0, "ticket": 1, "kind": "OneShot"
    }))
    .unwrap();
    assert!(channel
        .ask(Call {
            capability,
            target: "first".into(),
            source: "greet".into(),
            args: exact_plan::Value::list(vec![exact_plan::Value::from("Terminate")]).to_bytes(),
        })
        .is_empty());
    let replies = channel.receive(Duration::from_secs(5));
    assert!(
        matches!(replies.as_slice(), [(_, Reply::Called(Err(_)))]),
        "{replies:?}"
    );
    assert!(
        exited.is_file(),
        "the carrier grandchild must exit before counting"
    );
}

#[test]
#[ignore = "opens Hello on a pooled iOS simulator and counts its carrier starts"]
fn resident_hello_starts_no_carrier() {
    let scratch = Scratch::new();
    let mut host = scratch.launch("hello").expect("launch Hello");
    let opened = host.send(Record::Open("/".into()));
    assert!(
        matches!(opened.result, Ok(Answered::Opened(Ok(_)))),
        "{opened:?}"
    );
    let shown = host.send(Record::Texts(String::new()));
    assert!(
        matches!(shown.result, Ok(Answered::Texts(ref texts)) if texts.iter().any(|s| s == "Hello world")),
        "{shown:?}"
    );
    #[cfg(debug_assertions)]
    {
        no_carrier(&scratch.1).unwrap();
        eprintln!(
            "Hello observed {} app-source carrier starts",
            scratch.1.count()
        );
        seed_exited_carrier(&scratch);
        assert_eq!(
            no_carrier(&scratch.1).unwrap_err(),
            "Hello observed 1 app-source carrier starts"
        );
    }

    let device = host.device_id().unwrap().to_string();
    assert!(matches!(
        host.send(Record::Close).result,
        Ok(Answered::Closed)
    ));
    let devices = checked(exact_apple_tool::run(
        "xcrun",
        &exact_apple_tool::strings(&["simctl", "list", "devices", "-j"]),
    ))
    .unwrap();
    assert!(
        !devices.contains(&device),
        "the dedicated simulator survived close"
    );
}
