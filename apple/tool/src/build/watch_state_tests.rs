use super::*;

#[test]
fn an_app_with_its_own_id_embeds_its_watch_app_and_links_the_declared_states() {
    let watch = serde_json::json!({
        "source": "watch.contract", "component": "Workout", "sync": {"state": ["routine"]}
    });
    let link = |action: BuildAction<'_>, json: serde_json::Value| {
        let manifest = contract::Manifest {
            json,
            ..Default::default()
        };
        let mut own = Selected::of(&action);
        let selected = own.select_watch(&action, &manifest);
        let (mut registry, mut sources) = (String::new(), Vec::new());
        own.link_watch_state(&mut registry, &mut sources);
        assert_eq!(own.config.uikit.watch_state, sources.len() == 2);
        assert!(!own.config.uikit.watch_state || own.is_core());
        selected.map(|()| (own.watch.is_some(), registry))
    };
    let app = serde_json::json!({"id": "dev.exact.workout", "name": "Workout"});
    let synced = serde_json::json!({ "app": app, "watch": watch });
    let path = |core| BuildAction::LinkPath { core, out: None };
    for action in [BuildAction::LinkSimulatorApp, path(true), path(false)] {
        let (embeds, registry) = link(action, synced.clone()).unwrap();
        let sends = r#"PhoneState(app: "dev.exact.workout", names: ["routine"], receive: [])"#;
        assert!(embeds && registry.contains(sends), "{registry}");
    }
    let back = serde_json::json!({"app":app,"watch":{"source":"watch.contract","component":"Workout","sync":{"watchState":["finished"]}}});
    assert!(link(path(true), back)
        .unwrap()
        .1
        .contains(r#"names: [], receive: ["finished"]"#));
    let alone = serde_json::json!({"watch": {"source": "watch.contract", "component": "Workout"}});
    let without = serde_json::json!({ "app": app });
    for (action, json, embeds) in [
        (BuildAction::Link, synced, false),
        (path(true), alone, true),
        (path(true), without, false),
    ] {
        assert_eq!(link(action, json).unwrap(), (embeds, String::new()));
    }
    let tasks = serde_json::json!([{"id": "refresh"}]);
    let both = serde_json::json!({"app": app, "watch": watch, "background_tasks": tasks});
    assert!(link(path(true), both).is_err());
}

#[test]
fn a_canvas_drawer_cannot_receive_watch_state() {
    let action = BuildAction::LinkSimulatorApp;
    let mut own = Selected::of(&action);
    let manifest = contract::Manifest {
        json: serde_json::json!({
            "app": {"id":"dev.exact.workout","name":"Workout"},
            "watch": {"source":"watch.contract","component":"Workout","sync":{"watchState":["finished"]}}
        }),
        ..Default::default()
    };
    own.select_watch(&action, &manifest).unwrap();
    let plan = contract::compile(
        "component App\n  state finished = 0 persist\n  view\n    text \"Workout\"\n",
    )
    .unwrap();
    let error = own
        .configure_plan_providers(&plan, &manifest.json, (true, false, false))
        .unwrap_err();
    assert!(error.to_string().contains("watch.sync"));
}

#[test]
fn a_build_refuses_shared_secrets_until_the_phone_sends_them() {
    let manifest = contract::Manifest {
        json: serde_json::json!({
            "app": {"id":"dev.exact.codes","name":"Codes"},
            "watch": {"source":"watch.contract","component":"Codes","sync":{"secrets":["totp.entries"]}}
        }),
        ..Default::default()
    };
    for action in [
        BuildAction::LinkSimulatorApp,
        BuildAction::Link,
        BuildAction::LinkOwn(Own::Core),
        BuildAction::Compile,
    ] {
        let error = Selected::of(&action)
            .select_watch(&action, &manifest)
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains(contract::Manifest::WATCH_SECRETS_UNAVAILABLE),
            "{error}"
        );
    }
}
