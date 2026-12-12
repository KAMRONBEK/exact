//! Stage 5 activation ops emitted by `reach.rs` (LLP 1123 D11, D12, D15):
//! `scrollportBars`, `barEdgeEffects`, `ownerWrites`, and `nativeTerms`, including
//! diffing and withdrawal when authored properties or owner blocks go away.

use crate::host::{view, NoData};
use exact_apple::{host::OwnerReports, Host};
use exact_kernel::{
    BlockAxis, HostBlock, Keyboard, KeyboardPolicy, KeyboardReport, MonospaceMeasurer, OwnerUpdate,
    SessionUpdate,
};
use exact_runner::Event;
use serde_json::Value;

fn block_of(w: f32, h: f32) -> HostBlock {
    HostBlock {
        tactic: Default::default(),
        width: BlockAxis::Is(w),
        height: BlockAxis::Is(h),
    }
}

fn ops_named(batch: &str, name: &str) -> Vec<Value> {
    let json: Value = serde_json::from_str(batch).unwrap();
    json["ops"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|op| op["op"] == name)
        .cloned()
        .collect()
}

#[test]
fn scrollport_bars_and_bar_edge_effects_emit_and_clear() {
    let plan = contract::compile(
        r#"component Page
  state active = true
  action toggle
    active = not active
  view
    column width="100%" height="100%"
      button press=toggle testId="toggle" height=30
        text "Toggle"
      scroll testId="list" flex=1 min-height=0
        if active
          row testId="bar" -exact-safe-area-bar="top edge-effect" height=44
            text "Header"
        column height=900 flex-shrink=0
          text "Body"
"#,
    )
    .unwrap();
    let (mut host, first) = Host::boot(
        &plan.encode(),
        NoData,
        Box::new(MonospaceMeasurer::default()),
        390.0,
        844.0,
    )
    .unwrap();
    let list = view(&host, "list");
    let bar = view(&host, "bar");

    let bars = ops_named(&first, "scrollportBars");
    assert_eq!(
        bars,
        vec![serde_json::json!({"op": "scrollportBars", "bars": [bar]})]
    );
    let effects = ops_named(&first, "barEdgeEffects");
    assert_eq!(
        effects,
        vec![serde_json::json!({"op": "barEdgeEffects", "bars": [[bar, 0, list]]})]
    );

    // Resizing without changing bar slots or edge effects does not re-emit unchanged ops.
    let resized = host.resize(390.0, 800.0);
    assert!(
        ops_named(&resized, "scrollportBars").is_empty(),
        "{resized}"
    );
    assert!(
        ops_named(&resized, "barEdgeEffects").is_empty(),
        "{resized}"
    );

    // Removing the bar emits empty lists to clear host state.
    let cleared = host.dispatch_at(view(&host, "toggle"), Event::Press, 0.0);
    assert_eq!(
        ops_named(&cleared, "scrollportBars"),
        vec![serde_json::json!({"op": "scrollportBars", "bars": []})]
    );
    assert_eq!(
        ops_named(&cleared, "barEdgeEffects"),
        vec![serde_json::json!({"op": "barEdgeEffects", "bars": []})]
    );
}

#[test]
fn owner_writes_emit_for_owner_root_insets_and_withdraw_when_unset() {
    let plan = contract::compile(
        r#"component Page
  state pad = true
  action toggle
    pad = not pad
  view
    column width="100%" height="100%"
      button press=toggle testId="toggle" height=30
        text "Toggle"
      column testId="route" width="100%" flex=1 -exact-additional-safe-area=(pad ? "10px 0px 20px 0px" : "0px") -exact-safe-area-padding=(pad ? "4px 6px 8px 12px" : "0px")
        text "Body"
"#,
    )
    .unwrap();
    let (mut host, _first) = Host::boot(
        &plan.encode(),
        NoData,
        Box::new(MonospaceMeasurer::default()),
        390.0,
        844.0,
    )
    .unwrap();
    let route = view(&host, "route");
    let update = OwnerUpdate {
        band: Some([44.0, 0.0, 34.0, 0.0]),
        ..OwnerUpdate::default()
    };
    let placed = host.set_claims(
        &[],
        &[(route, Some(block_of(390.0, 800.0)))],
        &[],
        &[],
        &[],
        &[],
        &[],
        &[],
        OwnerReports {
            updates: vec![(route, update)],
            ..Default::default()
        },
    );
    assert_eq!(
        ops_named(&placed, "ownerWrites"),
        vec![serde_json::json!({
            "op": "ownerWrites",
            "id": route,
            "additional": [10, 0, 20, 0],
            "padding": [4, 6, 8, 12]
        })]
    );

    // Zeroing both properties withdraws the owner's writes.
    let cleared = host.dispatch_at(view(&host, "toggle"), Event::Press, 0.0);
    assert_eq!(
        ops_named(&cleared, "ownerWrites"),
        vec![serde_json::json!({"op": "ownerWrites", "id": route})]
    );
}

#[test]
fn native_terms_emit_for_native_views_under_an_owner_and_clear_on_hide() {
    let plan = contract::compile(
        r#"component Page
  state ignoreTop = false
  state hidden = false
  action toggleIgnore
    ignoreTop = not ignoreTop
  action hide
    hidden = true
  view
    column width="100%" height="100%"
      button press=toggleIgnore testId="ignore" height=20
        text "Ignore"
      button press=hide testId="hide" height=20
        text "Hide"
      column testId="route" width="100%" height="100%" -exact-safe-area-ignore="container keyboard" -exact-safe-area-padding="20px 0px 0px 0px"
        demo-map testId="cam" width="100%" height="100%" display=(hidden ? "none" : "block") -exact-safe-area-ignore=(ignoreTop ? "container top" : "none")
"#,
    )
    .unwrap();
    let (mut host, first) = Host::boot(
        &plan.encode(),
        NoData,
        Box::new(MonospaceMeasurer::default()),
        390.0,
        844.0,
    )
    .unwrap();
    let route = view(&host, "route");
    let cam = view(&host, "cam");

    // Boot emits initial `nativeTerms` for the laid-out `NativeView`.
    let boot_ops = ops_named(&first, "nativeTerms");
    assert_eq!(boot_ops.len(), 1, "{first}");
    assert_eq!(boot_ops[0]["id"], cam);
    assert_eq!(
        boot_ops[0]["scrollTerms"]["container"],
        serde_json::json!([true, true, true, true])
    );
    assert_eq!(
        boot_ops[0]["scrollTerms"]["bandReaches"],
        serde_json::json!([true, true, true, true])
    );

    // Placing `route` as an owner with a docked keyboard updates `nativeTerms.keyboard`.
    let update = OwnerUpdate {
        band: Some([50.0, 0.0, 34.0, 0.0]),
        keyboard: KeyboardReport::Shown(Keyboard {
            frame: [0.0, 544.0, 390.0, 300.0],
            docked: true,
        }),
        holds_editor: true,
        bounds: Some((390.0, 844.0)),
        ..OwnerUpdate::default()
    };
    let placed = host.set_claims(
        &[],
        &[(route, Some(block_of(390.0, 844.0)))],
        &[],
        &[],
        &[],
        &[],
        &[],
        &[],
        OwnerReports {
            updates: vec![(route, update)],
            sessions: vec![SessionUpdate {
                keyboard_policy: Some(KeyboardPolicy::ResizesVisual),
                ..Default::default()
            }],
            ..Default::default()
        },
    );
    let placed_ops = ops_named(&placed, "nativeTerms");
    assert_eq!(placed_ops.len(), 1, "{placed}");
    assert_eq!(
        placed_ops[0]["scrollTerms"]["keyboard"],
        serde_json::json!([0, 0, 300, 0])
    );
    assert_eq!(
        placed_ops[0]["scrollTerms"]["reserved"],
        serde_json::json!([70, null, null, null])
    );

    // Ignoring `container top` updates `nativeTerms.container`.
    let ignored = host.dispatch_at(view(&host, "ignore"), Event::Press, 0.0);
    let ignored_ops = ops_named(&ignored, "nativeTerms");
    assert_eq!(ignored_ops.len(), 1, "{ignored}");
    assert_eq!(
        ignored_ops[0]["scrollTerms"]["container"],
        serde_json::json!([false, true, true, true])
    );

    // Hiding the live native view withdraws its `nativeTerms` with no payload.
    let withdrawn = host.dispatch_at(view(&host, "hide"), Event::Press, 0.0);
    assert_eq!(
        ops_named(&withdrawn, "nativeTerms"),
        vec![serde_json::json!({"op": "nativeTerms", "id": cam})]
    );
}
