use super::app;
use exact_core_engine::{CoreEngine, HostInputs};
use exact_engine_api::{Engine, Event, Verdict, Viewport};
use exact_linux_api::{decode, describe, desktop_links, encode};
use exact_plan::Plan;

const COMMANDS: [&str; 3] = ["aim_left", "fire", "aim_right"];

const WEAPON: &str = r##"component Weapon(name: string, press: action):
  view:
    button press=press(name) background-color="#1d324d" testId=name:
      text name
"##;

/// ChronoBounce with a control for each command and one for a panel of the HUD, all calls
/// of one component.
fn hud(call: &str, components: &str) -> String {
    let (root, _) = app("chronobounce");
    let page = std::fs::read_to_string(root.join("app.contract")).unwrap();
    let row = "      row position=\"absolute\" bottom=12";
    assert!(page.contains(row));
    let calls = COMMANDS.map(|name| format!("        {}\n", call.replace("NAME", name)));
    let panel = call.replace("say", "show").replace("NAME", "inventory");
    let controls = format!(
        "      row position=\"absolute\" top=200 left=12:\n{}        {panel}\n{row}",
        calls.concat()
    );
    let show = "  state panel = \"\"\n  action show(name: string):\n    panel = name\n  view:";
    let page = page
        .replacen("  view:", show, 1)
        .replacen(row, &controls, 1);
    format!("{page}\n{components}")
}

/// Give `WEAPON` an action of its own, which its button runs.
fn own_action(action: &str, press: &str) -> String {
    WEAPON
        .replace("press: action", "press: action(string)")
        .replace("  view:", &format!("  {action}\n  view:"))
        .replace("press=press(name)", press)
}

/// What each control posts to the game.
fn posted(plan: Plan, controls: [&str; 3]) -> Vec<String> {
    let inputs = HostInputs {
        viewport: Viewport {
            width: 540.,
            height: 840.,
            font: exact_linux::font::SIZE,
        },
        platform: exact_linux::font::platform(&plan).unwrap(),
        column: exact_core_plan::StyleColumn::Neutral,
    };
    let mut engine: CoreEngine = CoreEngine::product(plan, 1, inputs, desktop_links()).unwrap();
    engine.open("/").unwrap();
    let (_, display) = engine.take_revision_with_display(None).unwrap().unwrap();
    for id in controls {
        let mut nodes = display.nodes.iter();
        let button = nodes.find(|(_, meta)| meta.test_id.as_deref() == Some(id));
        let node = *button.unwrap().0;
        assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
    }
    let messages = engine.take_surface_messages().into_iter();
    messages.map(|m| m.text).collect()
}

#[test]
fn seeded_shared_hud_controls_post_the_commands_of_inline_copies() {
    const BARE: &str = r#"Weapon(name="NAME", press=say)"#;
    const BOUND: &str = r#"Weapon(name="NAME", press=say("NAME"))"#;
    let (root, original) = app("chronobounce");
    let nested = WEAPON
        .replace("Weapon", "Inner")
        .replace("press: action", "press: action(string)")
        + r#"
component Weapon(name: string, press: action(string)):
  view:
    column:
      Inner(name=name, press=press)
"#;
    let without = own_action("action go:\n    press()", "press=go").replace("(string)", "()");
    let with = own_action("action go:\n    press(name)", "press=go");
    let param = own_action("action go(to: string):\n    press(to)", "press=go(name)");
    for (call, components) in [
        (BARE, WEAPON),
        (BOUND, &WEAPON.replace("press(name)", "press")),
        (BARE, &nested),
        (BOUND, &without),
        (BARE, &with),
        (BARE, &param),
    ] {
        let source = hud(call, components);
        let plan = contract::compile(&source).unwrap();
        assert!(plan.component_use_actions.len() >= 3, "{components}");
        let game = describe(&root, &plan, false).unwrap();
        let (_, plan) = decode(&encode(&game, &plan).unwrap()).unwrap();
        assert_eq!(posted(plan, COMMANDS), COMMANDS, "{components}");
        let inline = contract::compile_inline(&source).unwrap();
        assert_eq!(posted(inline, COMMANDS), COMMANDS, "{components}");

        // One call with a command that the game does not have.
        let bad = source.replace(&call.replace("NAME", "fire"), &call.replace("NAME", "fyre"));
        let bad = contract::compile(&bad).unwrap();
        let refusal = describe(&root, &bad, true).unwrap_err();
        assert!(refusal.contains("declared postMessage"), "{components}");
        let package = encode(&describe(&root, &original, false).unwrap(), &bad).unwrap();
        assert!(decode(&package).is_err(), "{components}");
    }
    // The text of a field is not a command.
    let typed = WEAPON.replace("press: action", "press: action(string)")
        + "    input aria-label=name input=press\n";
    let typed = typed.replace("  view:\n", "  view:\n   column:\n");
    let plan = contract::compile(&hud(BARE, &typed)).unwrap();
    assert!(plan.component_use_actions.len() >= 3);
    let refusal = describe(&root, &plan, true).unwrap_err();
    assert!(refusal.contains("declared postMessage"));
}

#[test]
fn seeded_shared_hud_controls_supply_the_number_of_a_command() {
    let (root, _) = app("plant-life");
    let source = std::fs::read_to_string(root.join("app.contract")).unwrap();
    let (types, _) = source.split_once("component PlantLifeHud:").unwrap();
    let page = r##"component App:
  resource hud = exactSurface("world") as shape Hud
  action buy(kind: number):
    postMessage(`buy ${kind}`, "world")
  view:
    canvas surface=world() width="100%" height="100%":
      row:
        Shelf(kind=1, press=buy)
        Shelf(kind=2, press=buy)
        Shelf(kind=3, press=buy)
component Shelf(kind: number, press: action):
  view:
    button press=press(kind) background-color="#1d3326" testId=`shelf-${kind}`:
      text `${kind}`
"##;
    let plan = contract::compile(&format!("{types}{page}")).unwrap();
    assert!(plan.component_use_actions.len() >= 3);
    describe(&root, &plan, false).unwrap();
    let sent = posted(plan, ["shelf-1", "shelf-2", "shelf-3"]);
    assert_eq!(sent, ["buy 1", "buy 2", "buy 3"]);
}

#[test]
fn a_game_cannot_silently_drop_keys_on_the_hud() {
    let (root, _) = app("chronobounce");
    let source = std::fs::read_to_string(root.join("app.contract")).unwrap();
    let keys = source
        .replace(
            "  view:",
            "  state key = \"\"\n  action hear(k: string):\n    key = k\n  view:",
        )
        .replacen("row position", "row KEY=hear position", 1);
    for event in ["keydown", "keyup", "keycapture"] {
        let plan = contract::compile(&keys.replace("KEY", event)).unwrap();
        let why = describe(&root, &plan, false).unwrap_err();
        assert!(why.contains(&format!("`{event}`")), "{why}");
    }
}

fn asking(send: &str) -> (std::path::PathBuf, Plan) {
    asking_then(send, "")
}

/// ChronoBounce with a button that runs `send` and shows its answer. `clause` belongs to
/// the mutation.
fn asking_then(send: &str, clause: &str) -> (std::path::PathBuf, Plan) {
    let (root, _) = app("chronobounce");
    let page = std::fs::read_to_string(root.join("app.contract")).unwrap();
    let ask =
        format!("  mutation answer as shape string\n{clause}  action ask:\n    {send}\n  view:\n");
    let row = "      row position=\"absolute\" bottom=12";
    assert!(page.contains(row));
    let button = r#"      button press=ask testId="ask":
        text (failed(answer) ? "failed" : answer ?? "waiting") testId="answer"
"#;
    let page = page.replacen("  view:\n", &ask, 1);
    let page = page.replacen(row, &format!("{button}{row}"), 1);
    (root, contract::compile(&page).unwrap())
}

#[test]
fn a_game_that_asks_for_a_motion_sensor_hears_that_there_is_none() {
    let (root, plan) = asking(r#"send answer = requestPermission("accelerometer", "world")"#);
    let game = describe(&root, &plan, false).unwrap();
    let (_, plan) = decode(&encode(&game, &plan).unwrap()).unwrap();
    let mut host: exact_linux::Host =
        exact_linux::Host::boot_product(plan, "/", (), (), (540, 840), desktop_links()).unwrap();
    host.frame().unwrap();
    assert_eq!(host.text("answer").as_deref(), Some("waiting"));
    host.press(host.find("ask").unwrap()).unwrap();
    host.frame().unwrap();
    assert_eq!(host.text("answer").as_deref(), Some("unavailable"));
}

#[test]
fn a_game_cannot_send_another_mutation() {
    let (root, plan) = asking(r#"send answer = exactSurface("world")"#);
    let why = describe(&root, &plan, false).unwrap_err();
    assert!(why.contains("can send only requestPermission"), "{why}");
}

#[test]
fn a_game_cannot_be_sent_the_answer_about_the_sensor() {
    let ask = r#"send answer = requestPermission("accelerometer", "world")
  action told(answered: string):
    postMessage(PAYLOAD, "world")"#;
    for (payload, admitted) in [("answered", false), ("\"fire\"", true)] {
        let (root, plan) = asking_then(&ask.replace("PAYLOAD", payload), "    then told\n");
        let told = describe(&root, &plan, false);
        assert_eq!(told.is_ok(), admitted, "{payload}: {:?}", told.err());
    }
}

#[test]
fn only_a_game_with_places_takes_a_model() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = root.join("../../game/trials/linux/preview");
    let page = std::fs::read_to_string(root.join("app.contract")).unwrap();
    let plan = contract::compile(&page).unwrap();
    let game = describe(&root, &plan, false).unwrap();
    assert_eq!(
        game.provider(&plan).runner(),
        "exact-linux-animated-preview"
    );
    assert!(game.world.unwrap().descriptor().models);
    decode(&encode(&game, &plan).unwrap()).unwrap();

    // A page can show the game and change nothing.
    let shows = "component App:\n  view:\n    canvas surface=world() width=\"100%\" height=\"100%\":\n      text \"Stage\"\n";
    let shows = contract::compile(shows).unwrap();
    let game = describe(&root, &shows, false).unwrap();
    decode(&encode(&game, &shows).unwrap()).unwrap();

    // The preview publishes nothing to read.
    let reads = "component App:\n  resource hud = exactSurface(\"world\") as shape string\n";
    let reads = contract::compile(&page.replacen("component App:\n", reads, 1)).unwrap();
    let why = describe(&root, &reads, false).unwrap_err();
    assert!(why.contains("publishes no record"), "{why}");

    let (other, _) = app("chronobounce");
    assert!(describe(&other, &plan, false).is_err());
    let why = describe(&other, &shows, false).unwrap_err();
    assert!(why.contains("exactSurface"), "{why}");
    let (_, asks) = asking(r#"send answer = requestPermission("accelerometer", "world")"#);
    assert!(describe(&root, &asks, false).is_err());
}

#[test]
fn only_a_game_with_places_links_an_http_client() {
    let client = |game: &str| {
        let output = std::process::Command::new(env!("CARGO"))
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .args(["tree", "--offline", "--locked", "--edges", "normal"])
            .args(["--target", "x86_64-unknown-linux-gnu"])
            .args(["--prefix", "none", "--format", "{p}", "--features", game])
            .output()
            .unwrap();
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(
            text.contains("gtk4 "),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        ["ureq ", "rustls "].map(|name| text.lines().any(|line| line.starts_with(name)))
    };
    assert_eq!(client("preview-trial"), [true, true]);
    for game in ["world-trial", "swarm-trial", "plant-trial"] {
        assert_eq!(client(game), [false, false], "{game}");
    }
}
