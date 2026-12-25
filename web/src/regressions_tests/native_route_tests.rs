use crate::native_route::{prove, Proof, Reason, SlotReason};
use crate::plan::Plan;
use std::path::Path;

#[test]
fn prove_computes_route_invariants_once_per_plan() {
    let source = r#"routes nav:
  a "/" render=build
  b "/b" render=build
  c "/c" render=build
  notfound render=build
component Routes:
  state prefs = 0 persist
  state count = 0
  action bump:
    count = count + 1
  view:
    column:
      if top(nav).name == "a":
        text "A"
      if top(nav).name == "b":
        button "Add" press=bump
      if top(nav).name == "c":
        text `${prefs}`
"#;
    let app = Path::new(".");
    let (raw, map) =
        contract::compile_path_source_mapped(&app.join("app.contract"), source).unwrap();
    let plan = Plan::new(&raw);
    assert_eq!(prove(&plan, &map, app, "/", None), Proof::Static);
    assert!(matches!(
        prove(&plan, &map, app, "/b", None),
        Proof::Refused(Reason::Handler { .. })
    ));
    assert_eq!(
        prove(&plan, &map, app, "/c", None),
        Proof::Refused(Reason::Slot {
            slot: "prefs".into(),
            why: SlotReason::Persist,
        })
    );
    assert_eq!(plan.facts.publication_work.native_route_invariants.get(), 1);
}

#[test]
fn only_visible_handlers_extend_post_boot_writes() {
    let source = r#"source save() -> bool:
  url "https://example.test/save"
  method "POST"
routes nav:
  home "/" render=build
  edit "/edit" render=build
component App:
  state armed = false
  state wide = false
  mutation saved as shape bool then arm
  action submit:
    send saved = save()
  action arm:
    armed = true
  action widen:
    wide = true
  task reveal when armed:
    after(20, widen)
  view:
    column width=(wide ? 240 : 120):
      text "Details"
      if top(nav).name == "edit":
        button "Save" press=submit
        button "Retry" press=submit
"#;
    let app = Path::new(".");
    let (raw, map) =
        contract::compile_path_source_mapped(&app.join("app.contract"), source).unwrap();
    let plan = Plan::new(&raw);
    let work = &plan.facts.publication_work;
    assert!(matches!(
        prove(&plan, &map, app, "/edit", None),
        Proof::Refused(Reason::StateBinding { slot, .. }) if slot == "wide"
    ));
    // Both buttons reach the same chain. Its writes stay local to the editor.
    assert_eq!(prove(&plan, &map, app, "/", None), Proof::Static);
    assert_eq!(work.native_route_actions.get(), 3);
    assert_eq!(work.native_route_timer_checks.get(), 2);
}
