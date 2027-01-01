use super::*;

fn links(worlds: &str, canvases: &str) -> String {
    let source = format!("component App:\n  view:\n    column:\n{canvases}");
    let plan = contract::compile(&source).unwrap();
    let app = format!(r#"{{"app":{{"id":"dev.exact.game","name":"Game"}},"worlds":{worlds}}}"#);
    let config = MacosAppConfig::parse_json(&app, "game").unwrap();
    let mut selected = select_for_plan(&plan, &config, true);
    selected.worlds = true;
    emit_links(&selected).1
}

#[test]
fn a_canvas_that_names_no_world_shows_the_first_one() {
    let canvases = "      canvas width=10\n      canvas surface=dice() width=10\n";
    let swift = links(r#"{"board": "game-board"}"#, canvases);
    assert!(swift.contains(r#"case 1: return "board""#), "{swift}");
    assert!(swift.contains(r#"case 2: return "dice""#), "{swift}");
    let swift = links(r#"{"world": "game-a", "arena": "game-b"}"#, canvases);
    assert!(swift.contains(r#"case 1: return "arena""#), "{swift}");
}

/// Swift refuses to make a view outside the main actor.
#[test]
fn a_game_without_surfaces_makes_its_view_on_the_main_actor() {
    let swift = links(r#"{"board": "game-board"}"#, "      canvas width=10\n");
    assert!(swift.contains("@MainActor func makeAppWorldView("));
}

#[test]
fn only_products_with_model_sends_link_the_download_controller() {
    let mut selected = exact_macos::build::SelectedPlan::default();
    selected.worlds = true;
    selected.archive_plan.worlds = true;
    for enabled in [false, true] {
        selected.archive_plan.world_models = enabled;
        let (header, swift) = emit_links(&selected);
        let flags = selected.archive_plan.product_rustflags();
        assert_eq!(flags.contains(&"exact_world_models"), enabled);
        assert_eq!(header.contains("exact_session_answer_model"), enabled);
        assert_eq!(swift.contains("return ModelCanvas(frame:"), enabled);
        let drain = swift.split_once("func drainAppHostCommands(").unwrap().1;
        let body = drain.split_once("\n}").unwrap().0;
        assert_eq!(body.contains("host.drainModelCalls()"), enabled);
        assert_eq!(
            swift.matches("host.drainModelCalls()").count(),
            usize::from(enabled)
        );
    }
}

#[test]
fn a_game_without_model_places_names_the_worlds_entry() {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.json"),
        r#"{"app":{"id":"org.example.preview","name":"Preview"},"worlds":{"game":"exact-game-plant-life"}}"#,
    ).unwrap();
    let plan = contract::compile(
        r#"component App:
  mutation shown as shape bool
  action clear:
    send shown = unloadModel("game", "stage")
  view:
    column:
      canvas surface=game() width=80 height=48
      button "Clear" press=clear
"#,
    )
    .unwrap();
    let why =
        exact_macos::admit::check_macos_plan(&plan, app.path(), None, false, false).unwrap_err();
    let refusal = why
        .iter()
        .find(|r| r.message.contains("models = true"))
        .unwrap();
    assert_eq!(refusal.key.as_deref(), Some("worlds"));
    let origin =
        exact_macos::admit::check_macos_plan(&plan, app.path(), None, true, false).unwrap_err();
    assert!(
        origin
            .iter()
            .any(|r| r.message.contains("unloadModel") && r.message.contains("origin collection")),
        "{origin:?}"
    );
}
