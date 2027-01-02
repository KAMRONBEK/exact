//! Which apps may draw a canvas with their own Rust types, and what others keep (LLP 1009).
use exact_linux_api::{describe, surfaces, App};
use std::{fs, path::Path};

const METER: &str = r#","surfaces":{"meter":"meter::Meter"}"#;

fn check(root: &Path, more: &str, view: &str) -> Result<App, String> {
    let manifest = format!(r#"{{"app":{{"id":"org.example.meter","name":"Meter"}}{more}}}"#);
    fs::write(root.join("app.json"), manifest).unwrap();
    let source = format!("component App:\n  view:\n    column:\n      {view}\n");
    Ok(describe(root, &contract::compile(&source).unwrap(), false)?)
}

#[cfg(not(feature = "surfaces"))]
#[test]
fn seeded_a_presenter_without_surfaces_names_the_feature() {
    let root = tempfile::tempdir().unwrap();
    let refused = check(
        root.path(),
        METER,
        "canvas surface=meter width=100 height=40",
    );
    assert_eq!(refused.unwrap_err(), surfaces::REPAIR);
}

#[cfg(feature = "surfaces")]
#[test]
fn seeded_a_canvas_needs_a_row_of_its_name() {
    let root = tempfile::tempdir().unwrap();
    let canvas = "canvas surface=meter width=100 height=40 message=heard";
    let view = |surface: &str| {
        canvas
            .replace("meter", surface)
            .replace(" message=heard", "")
    };
    let app = check(root.path(), METER, &view("meter")).unwrap();
    assert!(app.surfaces.unwrap().names.contains("meter"));
    let refused = check(root.path(), METER, &view("log")).unwrap_err();
    let wanted =
        "surface \"log\" has no drawer. Name its Rust type under \"surfaces\", or its game under \"worlds\", in app.json.";
    assert_eq!(refused, wanted);
    // No row at all leaves the refusal that a canvas had.
    let refused = check(root.path(), "", &view("meter")).unwrap_err();
    assert!(refused.contains("embedded surfaces"), "{refused}");
    let fails = canvas.replace("message=heard", "error=heard");
    let source = |view: &str| {
        format!("component App:\n  state why = \"\"\n  action heard(text: string):\n    why = text\n  view:\n    {view}\n")
    };
    let plan = contract::compile(&source(&fails)).unwrap();
    let refused = describe(root.path(), &plan, false).unwrap_err();
    assert_eq!(
        refused,
        "surface \"meter\" raises no error. Remove error= from its canvas."
    );
}

/// The worker of the queries and the library of the surfaces are two files beside the app.
#[cfg(all(feature = "surfaces", feature = "queries"))]
#[test]
fn seeded_an_app_draws_beside_its_queries() {
    use exact_linux_api::{decode, encode, live, Provider};
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    let describe = |name: &str| {
        let canvas = format!("canvas surface={name} width=100 height=40");
        let asked = name.split('(').next().unwrap();
        let source = format!(
            r#"type Seen = {{ level: number }}
component App:
  resource status = status() as shape string else empty()
  resource level = exactSurface("meter") as shape Seen
  mutation answer as shape string
  action ask:
    send answer = requestPermission("accelerometer", "{asked}")
  view:
    column:
      text status
      button "Shake" press=ask
      {canvas}
"#
        );
        let entry = root.join("app.contract");
        fs::write(&entry, source).unwrap();
        let plan = contract::compile_path(&entry).unwrap();
        (live::describe(root, &plan, false, "meter-logic"), plan)
    };
    let canvas = "meter(1, 2)";
    let manifest = |more| {
        let app = format!(r#"{{"app":{{"id":"org.example.meter","name":"Meter"}}{more}}}"#);
        fs::write(root.join("app.json"), app).unwrap();
    };
    // Without a row, no part of the app draws the canvas.
    manifest("");
    let refused = describe(canvas).0.unwrap_err();
    assert!(refused.contains("drawing surfaces"), "{refused}");
    manifest(METER);
    let refused = describe("log").0;
    assert!(refused.unwrap_err().contains("\"log\" has no drawer"));

    let (app, plan) = describe(canvas);
    let mut app = app.unwrap();
    let [worker, library] = [live::FILE, surfaces::FILE].map(|file| root.join(file));
    fs::write(&worker, "worker").unwrap();
    fs::write(&library, "library").unwrap();
    app.surfaces.as_mut().unwrap().seal(&library).unwrap();
    live::seal(&mut app, &plan, &worker).unwrap();
    let bytes = encode(&app, &plan).unwrap();
    assert!(decode(&bytes).is_err());
    let (read, _) = live::decode(&bytes, &worker, Provider::Queries).unwrap();
    read.surfaces.unwrap().check(&library).unwrap();
}

#[cfg(feature = "surfaces")]
#[test]
fn seeded_an_app_draws_beside_its_collection() {
    use exact_linux_api::{encode, origin};
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    let source = r#"type Note = { id: string }
type Seen = { level: number }
collection notes: Note key id origin:
  order (id)
component App:
  state said = ""
  resource level = exactSurface("meter") as shape Seen
  action heard(text: string):
    said = text
  action ask:
    postMessage("level", "meter")
  view:
    column:
      canvas surface=meter(1) width=100 height=40 message=heard error=heard
      button "Ask" press=ask
      list virtualized=true height=200 estimated-item-height=48:
        for note in notes:
          text note.id height=48
"#;
    let entry = root.join("app.contract");
    let describe = |source: &str, more: &str| {
        fs::write(&entry, source).unwrap();
        let app = format!(r#"{{"app":{{"id":"org.example.meter","name":"Meter"}}{more}}}"#);
        fs::write(root.join("app.json"), app).unwrap();
        let compiled = contract::compile_path_collection_mapped(&entry).unwrap();
        origin::describe(root, compiled.envelope, false)
    };
    let refused = describe(source, "").unwrap_err();
    assert!(
        refused.contains("under \"surfaces\", or its game"),
        "{refused}"
    );
    let refused = describe(source, r#","surfaces":{"log":"meter::Log"}"#).unwrap_err();
    assert!(refused.contains("\"meter\" has no drawer"), "{refused}");
    let canvas = "      canvas surface=meter(1) width=100 height=40 message=heard error=heard\n";
    let without = source
        .replace(canvas, "")
        .replace("postMessage(\"level\", \"meter\")", "said = \"\"");
    let refused = describe(&without, METER).unwrap_err();
    assert!(refused.contains("has no canvas"), "{refused}");
    // The canvas has no row either when the app asks it for nothing but the sensor.
    let asking = source
        .replace(
            "  resource level = exactSurface(\"meter\") as shape Seen\n",
            "",
        )
        .replace(
            "  state said",
            "  mutation answer as shape string\n  state said",
        )
        .replace(
            "postMessage(\"level\", \"meter\")",
            "send answer = requestPermission(\"accelerometer\", \"meter\")",
        );
    let refused = describe(&asking, "").unwrap_err();
    assert!(
        refused.contains("requestPermission() asks for a game"),
        "{refused}"
    );
    describe(&asking, METER).unwrap();
    let (app, plan) = describe(source, METER).unwrap();
    let (read, _) = origin::decode(&encode(&app, &plan).unwrap()).unwrap();
    assert!(read.surfaces.unwrap().names.contains("meter"));
}

#[cfg(feature = "surfaces")]
#[test]
fn seeded_a_canvas_takes_the_scrolls_that_a_surface_can_leave() {
    let root = tempfile::tempdir().unwrap();
    let canvas = "canvas surface=meter width=100 height=40 touch-action=";
    for action in ["auto", "none", "pan-x", "pan-y"] {
        check(root.path(), METER, &format!("{canvas}{action:?}")).unwrap();
    }
    for action in [
        r#""pinch-zoom""#,
        r#""manipulation""#,
        r#"(1 > 2 ? "pan-x" : "pan-y")"#,
    ] {
        let refused = check(root.path(), METER, &format!("{canvas}{action}")).unwrap_err();
        assert!(refused.contains("touch-action"), "{refused}");
    }
}

#[test]
fn seeded_an_app_without_surfaces_keeps_its_bytes() {
    let root = tempfile::tempdir().unwrap();
    let app = check(root.path(), "", r#"text "Hello""#).unwrap();
    assert!(!serde_json::to_string(&app).unwrap().contains("surfaces"));
}

#[test]
fn seeded_a_game_takes_no_arguments_or_animation_start() {
    let root = tempfile::tempdir().unwrap();
    let manifest =
        r#"{"app":{"id":"org.example.game","name":"Game"},"worlds":{"world":"chronobounce"}}"#;
    fs::write(root.path().join("app.json"), manifest).unwrap();
    let game = |canvas: &str, style: &str| {
        let source = format!(
            r#"type Hud = {{
  score: number, combo: number, bestStreak: number, shotsLeft: number, chimesRemaining: number,
  aimDeg: number, shardsCarried: number, inFlight: bool, won: bool, note: string,
}}
component App:
  resource hud = exactSurface("world") as shape Hud
  view:
    canvas surface={canvas} width="100%" height="100%":
      text hud.note{style}
"#
        );
        describe(root.path(), &contract::compile(&source).unwrap(), false)
    };
    game("world()", "").unwrap();
    let why = game("world()", " -exact-animation-start-time=500").unwrap_err();
    assert!(why.contains("-exact-animation-start-time"), "{why}");
    assert_eq!(game("world(seed=7)", "").unwrap_err(), "surface \"world\" is a game, which takes no arguments. Write surface=world(), and send each value with postMessage(text, \"world\").");
}

/// A game that Exact provides has a window of its own. Every other one is drawn by the library
/// beside the app, on a canvas of any name.
#[cfg(feature = "surfaces")]
#[test]
fn seeded_an_app_brings_its_own_games() {
    let root = tempfile::tempdir().unwrap();
    let canvas = |name: &str| format!("canvas surface={name}() width=100 height=40");
    let own = r#","worlds":{"world":"my-game"},"surfaces":{"meter":"meter::Meter"}"#;
    let app = check(root.path(), own, &canvas("world")).unwrap();
    assert!(app.world.is_none());
    let names = app.surfaces.unwrap().names;
    assert_eq!(names.iter().collect::<Vec<_>>(), ["meter", "world"]);
    check(
        root.path(),
        r#","worlds":{"arena":"chronobounce"}"#,
        &canvas("arena"),
    )
    .unwrap();
    let refused = check(root.path(), own, &canvas("arena")).unwrap_err();
    assert!(
        refused.contains("or its game under \"worlds\""),
        "{refused}"
    );
    for worlds in [r#"["my-game"]"#, r#"{"world":123}"#, r#"{"arena":" "}"#] {
        let worlds = format!(r#","worlds":{worlds}"#);
        let refused = check(root.path(), &worlds, r#"text "Hello""#).unwrap_err();
        assert!(refused.contains("worlds must name"), "{refused}");
    }
    let provided = r#","worlds":{"world":"chronobounce"}"#;
    let refused = check(root.path(), provided, &canvas("arena"));
    assert!(refused.is_err());
}

/// A page that changes the models of its game needs more of the presenter than one that does not.
#[cfg(feature = "surfaces")]
#[test]
fn seeded_a_page_with_models_needs_the_presenter_for_them() {
    let root = tempfile::tempdir().unwrap();
    let manifest = r#"{"app":{"id":"org.example.own","name":"Own"},"worlds":{"arena":"my-game"}}"#;
    fs::write(root.path().join("app.json"), manifest).unwrap();
    let page = |call: &str| {
        let source = format!(
            r#"type Page = {{ platform: string }}
component App:
  resource page = exactPage() as shape Page
  state opened = false
  mutation model as shape bool
  action change:
    {call}
  view:
    column:
      canvas surface=arena() width=100 height=40
      button "Change" press=change
"#
        );
        describe(root.path(), &contract::compile(&source).unwrap(), false)
    };
    assert!(!surfaces::models(&page("opened = true").unwrap()));
    let elsewhere = r#"if page.platform == "web":
      send model = unloadModel("arena", "stage")"#;
    assert!(!surfaces::models(&page(elsewhere).unwrap()));
    for call in [
        r#"send model = loadModel("arena", "stage", "https://example.org/fox.model")"#,
        r#"send model = unloadModel("arena", "stage")"#,
    ] {
        let app = page(call);
        if cfg!(feature = "surface-models") {
            assert!(surfaces::models(&app.unwrap()));
        } else {
            assert_eq!(app.unwrap_err(), surfaces::MODELS_REPAIR);
        }
    }
}

/// `app.json` serves every host, and the Linux entry can leave the canvas out.
#[test]
fn seeded_an_entry_without_a_canvas_has_no_surfaces() {
    let root = tempfile::tempdir().unwrap();
    let app = check(root.path(), METER, r#"text "Hello""#).unwrap();
    assert!(app.surfaces.is_none());
}

#[test]
fn seeded_the_library_of_another_build_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join(surfaces::FILE);
    fs::write(&file, "one build").unwrap();
    let mut surfaces = surfaces::Surfaces {
        names: Default::default(),
        sha256: String::new(),
        models: false,
    };
    surfaces.seal(&file).unwrap();
    surfaces.check(&file).unwrap();
    fs::write(&file, "another build").unwrap();
    let refused = surfaces.check(&file).unwrap_err();
    assert!(
        refused.ends_with("surface.so is of another build of this app"),
        "{refused}"
    );
}
