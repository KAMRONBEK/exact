//! Which optional Swift parts a plan links into the Mac host. The suites share one binary
//! because each test binary links the whole compiler.
mod geometry_observers;
mod hidden_views;
mod motion_admission;
mod page_zoom;
mod popover_commands;
mod settings;
mod text_commands;
mod updates;
mod video_controls;
mod wheel_history;

#[test]
fn only_bound_lists_link_selection_and_mouse_modifiers() {
    use exact_macos::build::{emit_links, preview_recipe_args};
    let config = exact_macos::MacosAppConfig::defaults_for("List");
    for bind in ["", " bind=selected"] {
        let plan = contract::compile(&format!(
            r#"component App:
  state selected: number[] = []
  view:
    list virtualized=true{bind} height=120:
      for i in [0, 1, 2] key=i:
        button "Select" height=40
"#
        ))
        .unwrap();
        let (selected, args) = preview_recipe_args(&plan, &config, true).unwrap();
        let bound = !bind.is_empty();
        assert_eq!(
            args.iter().any(|a| a.contains("exact_list_selection")),
            bound
        );
        let (_, swift) = emit_links(&selected);
        assert!(swift.contains(&format!("let macMouseValues: Bool = {bound}")));
    }
}

#[test]
fn a_context_menu_measures_its_event_only_for_an_action_that_takes_it() {
    use exact_macos::build::{emit_links, preview_recipe_args};
    let config = exact_macos::MacosAppConfig::defaults_for("Menu");
    for (event, read, taken) in [("", "1", false), ("(e: PointerEvent)", "e.offsetX", true)] {
        let plan = contract::compile(&format!(
            "component App:\n  state x = 0\n  action inspect{event}:\n    x = {read}\n  view:\n    column contextmenu=inspect:\n      text x.toString()\n"
        ))
        .unwrap();
        let (selected, _) = preview_recipe_args(&plan, &config, true).unwrap();
        let (_, swift) = emit_links(&selected);
        assert!(swift.contains(&format!("let macContextEvents: Bool = {taken}")));
    }
}

#[test]
fn an_app_links_the_text_menu_and_the_character_test_only_when_it_uses_them() {
    use exact_macos::build::{emit_links, preview_recipe_args};
    let config = exact_macos::MacosAppConfig::defaults_for("Menu");
    for (read, on_box, on_text, characters, text_menu) in [
        ("e.offsetX", "contextmenu=inspect", "", false, false),
        (
            "e.offsetX",
            "",
            "user-select=\"text\" contextmenu=inspect",
            false,
            false,
        ),
        // The engine shapes this app's text, and shaped text has no menu of its own.
        (
            "e.offsetX",
            "",
            "text-wrap-style=\"balance\" user-select=\"text\" contextmenu=inspect",
            false,
            true,
        ),
        ("e.offsetX", "", "contextmenu=inspect", false, true),
        (
            "e.characterRange?.start ?? -1",
            "",
            "contextmenu=inspect",
            true,
            true,
        ),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  state x = 0\n  action inspect(e: PointerEvent):\n    x = {read}\n  view:\n    column {on_box}:\n      text x.toString() {on_text}\n"
        ))
        .unwrap();
        let (selected, _) = preview_recipe_args(&plan, &config, true).unwrap();
        let (_, swift) = emit_links(&selected);
        assert_eq!(
            !swift.contains("func macCharacterRange("),
            characters,
            "{read} {on_text}"
        );
        assert_eq!(
            swift.contains("text.frame.contains(point)"),
            text_menu,
            "{on_text}"
        );
    }
}
