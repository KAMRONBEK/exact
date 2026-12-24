use super::*;

#[test]
fn only_the_trials_phone_build_links_the_declared_states() {
    let watch = serde_json::json!({
        "source": "watch.contract", "component": "Workout", "sync": {"state": ["routine"]}
    });
    let link = |action: BuildAction<'_>, json: serde_json::Value| {
        let manifest = contract::Manifest {
            json,
            ..Default::default()
        };
        let mut own = Selected::of(&action);
        let selected = own.select_watch_state(&action, &manifest);
        let (mut registry, mut sources) = (String::new(), Vec::new());
        own.link_watch_state(&mut registry, &mut sources);
        assert_eq!(own.config.watch_state, sources.len() == 1);
        selected.map(|()| registry)
    };
    let app = serde_json::json!({"id": "dev.exact.workout", "name": "Workout"});
    let synced = serde_json::json!({ "app": app, "watch": watch });
    let registry = link(BuildAction::LinkSimulatorApp, synced.clone()).unwrap();
    assert!(
        registry.contains(r#"PhoneState(app: "dev.exact.workout", names: ["routine"])"#),
        "{registry}"
    );
    let ordinary = BuildAction::LinkPath {
        core: true,
        out: None,
    };
    assert_eq!(link(ordinary, synced).unwrap(), "");
    let alone = serde_json::json!({"watch": {"source": "watch.contract", "component": "Workout"}});
    assert_eq!(link(BuildAction::LinkSimulatorApp, alone).unwrap(), "");
    let tasks = serde_json::json!([{"id": "refresh"}]);
    let both = serde_json::json!({"app": app, "watch": watch, "background_tasks": tasks});
    assert!(link(BuildAction::LinkSimulatorApp, both).is_err());
}
