use super::*;

#[test]
fn an_ios_update_needs_the_menu_picture_reader() {
    let source = r#"component App:
  state picked = false
  action pick:
    picked = true
  view:
    column:
      image "assets/mark.png" alt=""
      button "Open" popovertarget="more"
      column id="more" popover="auto" role="menu":
        button press=pick popovertarget="more" popovertargetaction="hide":
          image "symbol:star" alt=""
          text "Choose"
"#;
    let (before, installed) = drawing(source);
    let (after, update) = drawing(&source.replace("symbol:star", "assets/mark.png"));
    let needs = &update.linked_capabilities;
    let refused = stage(&installed.linked_capabilities, &after, needs.clone());
    assert!(refused.contains("host.ios.v1.menu_pictures"), "{refused}");
    let reason = check_ios_update(Some(&before), &after, &installed).unwrap_err();
    assert!(reason.contains("menu pictures"), "{reason}");
    check_ios_update(Some(&before), &after, &update).unwrap();
    assert_eq!(stage(needs, &after, needs.clone()), "staged");
}

#[test]
fn a_signed_update_needs_row_toggle_reporting() {
    let source = include_str!("../../tests/delivery/search.contract");
    let before = contract::compile(source).unwrap();
    let after =
        contract::compile(&source.replace("delete=go", "delete=go toggle=changed")).unwrap();
    let needed = ios_needs(&after);
    let refused = stage(&ios_needs(&before), &after, needed.clone());
    assert!(refused.contains("swipe_toggles"), "{refused}");
    assert_eq!(stage(&needed, &after, needed.clone()), "staged");
    let legacy = signed::Fixture::new().manifest(&[]);
    let reason = check_ios_update(Some(&before), &after, &legacy).unwrap_err();
    assert!(reason.contains("handlers.swipe-toggle"), "{reason}");
    check_ios_update(Some(&after), &after, &legacy).unwrap();
}

#[test]
fn an_ios_update_needs_the_window_counter_in_the_binary() {
    let plan = contract::compile(
        r#"type Counts = { late: number }
component App:
  resource frames = exactFrames() as shape Counts
  view:
    text `${frames.late}`
"#,
    )
    .unwrap();
    let needs = ios_needs(&plan);
    let mut update = signed::Fixture::new().manifest(&[]);
    update.linked_capabilities.clear();
    let error = check_ios_update(None, &plan, &update).unwrap_err();
    assert!(error.contains("exactFrames()"), "{error}");
    check_ios_update(Some(&plan), &plan, &update).unwrap();
    assert_ne!(stage(&Names::new(), &plan, needs.clone()), "staged");
    assert_eq!(stage(&needs, &plan, needs.clone()), "staged");
}

#[test]
fn only_a_binary_with_a_store_can_stage_a_secret_call() {
    use crate::build::{core_product::Own, prebuilt_reader_tests::Linked};
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"org.example.notes","name":"Notes"}}"#,
    )
    .unwrap();
    let source = app.join("app.contract");
    fs::write(&source, "component App:\n  view:\n    text \"Ready\"\n").unwrap();
    let plan = contract::compile_path(&source).unwrap();
    let script = exact_js_ibex_compile::compile_module(
        "app.ts",
        "export function label() { return 'Ready' }",
    )
    .unwrap();
    let linked = |bytes: &[u8], delivery| {
        fs::write(app.join("app.ibc"), bytes).unwrap();
        let build = Linked::of(
            BuildAction::LinkOwn(Own::Core),
            Options::release(true),
            &source,
            &Default::default(),
        )
        .unwrap();
        let out = build.out.path();
        for file in ["Links.swift", "Links.h"] {
            let links = fs::read_to_string(out.join(file)).unwrap();
            assert_eq!(
                links.contains("exact_ibex_update_loads("),
                delivery,
                "{file}"
            );
        }
        fs::read(out.join("Notes.app/delivery.json"))
            .ok()
            .map(|boot| {
                serde_json::from_slice::<exact_delivery::DeliveryBootstrap>(&boot)
                    .unwrap()
                    .linked_capabilities
            })
    };
    assert!(linked(&script.bytes, false).is_none());
    fs::write(
        app.join("delivery.json"),
        bootstrap(&signed_root()).to_string(),
    )
    .unwrap();
    let plain = linked(&script.bytes, true).unwrap();
    let kept = script.with_secret_grants(&["secret.keep example".into()]);
    let needed = linked(&kept.bytes, true).unwrap();
    let reason = stage(&plain, &plan, needed.clone());
    assert!(reason.contains("exact:secrets"), "{reason}");
    assert_eq!(stage(&needed, &plan, needed.clone()), "staged");
}

#[test]
fn an_ios_update_needs_the_screen_orientation_reader() {
    let screen = |field: &str, ty: &str| {
        contract::compile(&format!(
            "type Screen = {{ {field}: {ty} }}\ncomponent App:\n  resource v = exactViewport() as shape Screen\n  view:\n    text `${{v.{field}}}`\n"
        )).unwrap()
    };
    let width = screen("width", "number");
    let kind = screen("orientationType", "string");
    let angle = screen("orientationAngle", "number");
    let installed = ios_needs(&width);
    let check = |next: &exact_plan::Plan, fields: &[&str]| {
        let mut update = signed::Fixture::new().manifest(&[]);
        let error = check_ios_update(Some(&width), next, &update).unwrap_err();
        assert!(fields.iter().all(|field| error.contains(field)), "{error}");
        update.linked_capabilities = ios_needs(next);
        check_ios_update(Some(&width), next, &update).unwrap();
    };
    let glass = screen("liquidGlassAvailable", "bool");
    let needs = ios_needs(&glass);
    assert!(stage(&installed, &glass, needs.clone()).contains("glass_availability"));
    assert_eq!(stage(&needs, &glass, needs.clone()), "staged");
    check(&glass, &["liquidGlassAvailable"]);
    for next in [&angle, &kind] {
        let needs = ios_needs(next);
        let refusal = stage(&installed, next, needs.clone());
        assert!(refusal.contains("screen_turn"), "{refusal}");
        assert_eq!(stage(&ios_needs(&angle), next, needs.clone()), "staged");
        check(next, &["orientationType", "orientationAngle"]);
    }
}

#[test]
fn field_defaults_need_no_capability() {
    let compile = |persist: &str, default: &str| {
        contract::compile(&format!(
        "type Item = {{ id: number, rating: number{default} }}\ncomponent App:\n  state cart: Item[5] = []{persist}\n  view:\n    text cart.length.toString()\n"
    )).unwrap()
    };
    let ordinary = compile("", " = 4");
    let saved = compile(" persist", " = 4");
    let old = compile(" persist", "");
    const WITHOUT_DEFAULTS: u128 = u128::MAX & !exact_plan::table_id::DEFAULT_MASK;
    assert!(exact_plan::Plan::decode_admitted::<WITHOUT_DEFAULTS>(&old.encode()).is_ok());
    assert!(exact_plan::Plan::decode_admitted::<WITHOUT_DEFAULTS>(&saved.encode()).is_err());
    let manifest = signed::Fixture::new().manifest(&[]);
    for prior in [&ordinary, &saved] {
        assert_eq!(
            stage(&ios_needs(prior), &saved, ios_needs(&saved)),
            "staged"
        );
        check_ios_update(Some(prior), &saved, &manifest).unwrap();
    }
    assert!(check_ios_update(Some(&old), &saved, &manifest)
        .unwrap_err()
        .contains("new iOS build"));
    check_ios_update(None, &saved, &manifest).unwrap();
}

#[test]
fn an_ios_update_needs_model_calls_in_the_installed_game() {
    let source = r#"component App:
  mutation shown as shape bool
  action open:
    send shown = unloadModel("world", "stage")
  view:
    column:
      canvas surface=world()
      button "Open" press=open
"#;
    let (before, installed) = drawing("component App:\n  view:\n    canvas surface=world()\n");
    for change in [
        source.to_owned(),
        source.replace(
            "unloadModel(\"world\", \"stage\")",
            "loadModel(\"world\", \"stage\", \"https://example.org/fox.model\")",
        ),
    ] {
        let (after, update) = drawing(&change);
        let reason = check_ios_update(Some(&before), &after, &installed).unwrap_err();
        assert!(reason.contains("loadModel"), "{reason}");
        let needed = update.linked_capabilities.clone();
        let refused = stage(&installed.linked_capabilities, &after, needed.clone());
        assert!(refused.contains("world_models"), "{refused}");
        check_ios_update(Some(&before), &after, &update).unwrap();
        assert_eq!(stage(&needed, &after, needed.clone()), "staged");
    }
}
