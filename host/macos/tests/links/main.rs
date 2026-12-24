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
