use super::*;

#[test]
fn seeded_world_runtime_hooks_require_exact_anchors() {
    let compiled = contract::compile(
        "type Hud = {\n  coins: number,\n}\ncomponent App:\n  resource hud = exactSurface(\"world\") as shape Hud\n  view:\n    canvas surface=world():\n      text `${hud.coins}`\n",
    )
    .unwrap();
    let manifest = serde_json::json!({ "worlds": { "world": "exact-game-plant-life" } });
    let mut plan = Plan::new(&compiled);
    plan.facts.worlds = Worlds::read(manifest.get("worlds"), &compiled).unwrap();
    assert!(plan.facts.worlds.enabled());
    assert!(!runtime(&plan, false).contains("data-world-cursor"));
    assert!(resource(&plan, &plan.resources[0]));
    plan.facts.modules.app_sources = true;
    link_host_records(&mut plan, true);
    assert!(!plan.facts.worlds.host_records);
    let full = crate::mutation::full_transaction();
    assert!(wire(&plan, full.clone()).is_ok());
    let anchor = "addEventListener('pagehide',event=>{if(event.persisted)return;hidden=true;";
    for broken in [String::new(), anchor.repeat(2)] {
        assert!(
            wire(&plan, full.replace(anchor, &broken)).is_err(),
            "{anchor}"
        );
    }
}

#[test]
fn a_slot_that_a_mounted_canvas_receives_redraws_the_view() {
    let compiled = contract::compile(
        "component App:\n  state word = \"a\"\n  action next:\n    word = `${word}b`\n  view:\n    column:\n      button \"Next\" press=next\n      canvas surface=world(word) width=40 height=40\n      for i in range(3) key=i:\n        text word\n",
    )
    .unwrap();
    for live in [false, true] {
        let mut plan = Plan::new(&compiled);
        plan.facts.binding_graph.set(true);
        if live {
            let word = plan.surface_args[0].expr;
            let values = vec![("word".into(), word)];
            plan.facts.worlds.live.insert(0, values);
        }
        assert_eq!(crate::leaf_updates::enabled(&plan), !live);
    }
}

#[test]
fn reading_a_host_record_requires_a_provider_in_a_live_document() {
    let source = "type Pick = { word: string }\ncomponent App:\n  resource pick = exactSurface(\"pick\") as shape Pick\n  view:\n    text pick.word\n";
    let compiled = contract::compile(source).unwrap();
    let mut plan = Plan::new(&compiled);
    for (provider, live) in [(false, true), (true, false), (true, true)] {
        plan.facts.modules.app_sources = provider;
        link_host_records(&mut plan, live);
        assert_eq!(resource(&plan, &plan.resources[0]), provider && live);
    }
}

#[test]
fn a_record_without_a_provider_is_refused_with_its_remedy() {
    let source = "type Pick = { word: string }\ncomponent App:\n  resource pick = exactSurface(\"pick\") as shape Pick\n  view:\n    text pick.word\n";
    let (_dir, request) = crate::regressions_tests::fixture(source);
    let findings = crate::check_source(&request.app.join("app.contract"), source);
    let finding = findings
        .iter()
        .find(|finding| {
            finding
                .message
                .contains("supplies the `exactSurface` record")
        })
        .unwrap_or_else(|| panic!("{findings:?}"));
    assert_eq!(finding.range.as_ref().unwrap().line, 3);
    assert!(format!("{finding:?}").contains("app-sources"));
}

#[test]
fn plant_life_builds_on_static_web_with_world_surface() {
    let html = crate::tests::app_index("plant-life");
    assert!(html.contains("data-exact-world=\"world\""), "{html}");
    assert!(
        html.contains("worldExact.surfaceRecord=worldApplyRecord"),
        "{html}"
    );
    assert!(html.contains("worldPost("), "{html}");
    assert!(html.contains("worldMount("), "{html}");
    assert!(html.contains("worldStart();"), "{html}");
    assert!(
        html.contains("<script type=\"module\">") || html.contains("<script>"),
        "{html}"
    );
}

#[test]
fn only_a_page_that_hears_a_models_animations_lists_them() {
    let app = "component App:\n  mutation shown as shape bool\n  mutation kept as shape LoadedModel\n  action open:\n    send shown = loadModel(\"world\", \"stage\", \"/a.model\")\n  view:\n    column:\n      canvas surface=world() width=40 height=40\n      button \"Open\" press=open\n";
    let lists = |source: &str| {
        let compiled = contract::compile(source).unwrap();
        model::script(&Plan::new(&compiled)).contains("clips")
    };
    assert!(lists(&app.replace("send shown", "send kept")));
    // The mutation of that shape loads no model, with the built-in type or the app's own.
    assert!(!lists(app));
    assert!(!lists(&format!(
        "type LoadedModel = {{ id: string }}\n{app}"
    )));
}

#[test]
fn measuring_visits_requires_a_router_and_a_live_reader() {
    let routed = include_str!("../tests/support/route-allocations.contract");
    for (source, reason) in [
        (
            "component App:\n  view:\n    text \"Hello\"\n",
            "no routes to measure",
        ),
        (routed, "requires a live standalone app-sources page"),
    ] {
        let (_dir, request) = crate::regressions_tests::fixture(source);
        let manifest = serde_json::json!({
            "app": {"id": "dev.example.seat", "name": "Reading desk"},
            "web_routes": {"report_visible_visits": true}
        });
        std::fs::write(request.app.join("app.json"), manifest.to_string()).unwrap();
        let findings = crate::check_source(&request.app.join("app.contract"), source);
        assert!(
            findings.iter().any(|f| f.message.contains(reason)),
            "{findings:?}"
        );
    }
}

#[test]
fn measuring_visits_requires_a_reader_and_a_pane_the_browser_can_find() {
    for (surface, view, reason) in [
        ("exact.navigation", "text top(nav).name", "no visit pane"),
        // The root has no key to compare the pane's with.
        (
            "exact.navigation",
            "column navigationKey=top(nav).url",
            "no visit pane",
        ),
        (
            "seat.map",
            "column navigationKey=top(nav).url",
            "No resource reads",
        ),
    ] {
        let source = format!(
            r#"type Placement = {{ id: string, interactive: bool, width: number }}
type Allocation = {{ entries: Placement[] }}
routes nav:
  home "/" render=build:
    detail "/detail" render=build
component App:
  resource allocation = exactSurface("{surface}") as shape Allocation
  view:
    main:
      {view}
"#
        );
        let compiled = contract::compile(&source).unwrap();
        let mut plan = Plan::new(&compiled);
        plan.facts.modules.app_sources = true;
        link_host_records(&mut plan, true);
        let refusal = link_navigation_record(&mut plan).unwrap_err();
        assert!(refusal.contains(reason), "{refusal:?}");
        assert!(!plan.facts.worlds.reports_navigation());
    }
}
