//! Which edits the development hosts survive without a native build (LLP 1258.002 D2).
use super::{emit_links, prebuilt::recipe_args, select::dynamic_dev_selection};
use super::{select_for_plan, MacosAppConfig, SelectedPlan};

fn select(state: &str, view: &str) -> SelectedPlan {
    let source = format!(
        "component App:\n  state n = 0{state}\n  action more:\n    n = n + 1\n  view:\n    column:\n      button \"More\" press=more\n      {view}\n"
    );
    let plan = contract::compile(&source).unwrap_or_else(|e| panic!("{source}: {e:?}"));
    select_for_plan(&plan, &MacosAppConfig::defaults_for("trial"), false)
}

#[test]
fn the_shared_host_restores_persisted_state() {
    let app = select(" persist", "text \"Saved {n}\"");
    assert!(app.capabilities().contains("core.root_settings"));
    let host = dynamic_dev_selection(crate::DEFAULT_MIN_OS);
    assert!(app.capabilities().is_subset(&host.capabilities()));
    let flags = recipe_args(&host, None).unwrap().join(" ");
    for flag in [
        "exact_core_dynamic",
        "exact_core_product",
        "exact_root_settings",
        "exact_shared_settings",
        "exact_host_appkit",
        "exact_no_scene_colours",
        "exact_bound_path",
        "exact_wall_clock",
        "exact_select_control",
        "exact_mac_paragraph_menus",
        "exact_mac_selection",
        "exact_mac_focus",
        "exact_mac_characters",
        "exact_selection_events",
        "exact_composition",
        "exact_field_length",
        "exact_date_input",
        "exact_interest",
        "exact_geometry_observers",
    ] {
        assert_eq!(
            flags.matches(&format!("'{flag}'")).count(),
            1,
            "{flag} in {flags}"
        );
    }
    for ios in [
        "advisory",
        "live_options",
        "file_",
        "key_routes",
        "section_reorder",
    ] {
        assert!(!flags.contains(&format!("exact_{ios}")), "{flags}");
    }
    assert!(!flags.contains("EXACT_CORE_LINKS"));
}

#[test]
fn seeded_a_dedicated_host_survives_an_edit_that_uses_another_feature() {
    let build = |view: &str| {
        let mut app = select("", view);
        // The app runs app.ts, which the shared host has no runtime for.
        app.archive_plan.ibex_carrier = true;
        let narrow = recipe_args(&app, None).unwrap();
        app.widen(crate::DEFAULT_MIN_OS);
        let recipe = recipe_args(&app, None).unwrap();
        assert!(recipe.iter().any(|arg| arg.contains("ibex-carrier")));
        (narrow, (recipe, emit_links(&app)))
    };
    let (narrow, wide) = build("text \"{n}\"");
    let mut changed = false;
    for view in [
        "text \"{n}\" opacity=(n > 3 ? 0.5 : 1)",
        "image \"https://example.org/a.png\" width=20 height=20 aria-label=\"A\"",
        "input type=\"date\" aria-label=\"Day\" value=\"2026-12-24\"",
        "input aria-label=\"Name\" value=\"\"",
        "select aria-label=\"Size\" value=\"a\":\n        option \"A\" value=\"a\"",
    ] {
        let (other, host) = build(view);
        changed |= other != narrow;
        assert!(host == wide, "{view} changes the host");
    }
    assert!(changed, "no edit asks for another archive");
}

#[test]
fn a_bundled_svg_is_drawn_for_the_image_loader() {
    let app = tempfile::tempdir().unwrap();
    let file = |name: &str, text: &str| std::fs::write(app.path().join(name), text).unwrap();
    std::fs::create_dir_all(app.path().join("assets")).unwrap();
    std::fs::create_dir_all(app.path().join("Contents/Resources")).unwrap();
    file(
        "assets/mark.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><path d="M0 0h8v8z"/></svg>"#,
    );
    file(
        "app.contract",
        "component App:\n  view:\n    image \"assets/mark.svg\" width=8 height=8 alt=\"Mark\"\n",
    );
    let compiled = super::compile_presented_app(app.path(), None, false)
        .map_err(|e| e.to_string())
        .unwrap();
    let contents = app.path().join("Contents");
    let config = MacosAppConfig::defaults_for("Mark");
    compiled.stage(app.path(), &contents, &config).unwrap();
    let drawn = contents.join("Resources/ExactImages/assets/mark.svg.3x.png");
    assert!(drawn.is_file(), "the loader finds no picture for the SVG");
}
