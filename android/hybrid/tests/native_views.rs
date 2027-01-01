//! Hostless integration and W1 seeded tests for Android app-owned native views
//! (`Kind::NativeView`, `Table::NativeViewData`, `EXNV` delta wire tail, `NativeEvent` routing
//! including `Key`/`HoverEnter`/`HoverLeave`, fail-closed unlinked refusal, and JVM host suite;
//! `LLP 1024`).

#[cfg(all(exact_native, exact_native_views))]
#[path = "jvm/tools.rs"]
mod tools;
#[cfg(all(exact_native, exact_native_views))]
#[path = "jvm/video_playback.rs"]
mod video_playback;
mod wire;

fn compile_module_app(manifest_json: &str, source: &str) -> Vec<u8> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let unique = format!(
        "exact-android-nv-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    );
    let app = std::env::temp_dir().join(unique);
    let _ = std::fs::remove_dir_all(&app);
    std::fs::create_dir_all(&app).expect("mkdir temp app");
    std::fs::write(app.join("app.json"), manifest_json).expect("write app.json");
    std::fs::write(app.join("app.contract"), source).expect("write app.contract");
    let compiled = contract::compile_path(&app.join("app.contract"));
    let _ = std::fs::remove_dir_all(&app);
    compiled.expect("compile module contract").encode()
}

#[cfg(all(exact_native, any(exact_local_calls, exact_native_views)))]
fn viewport() -> exact_engine_api::Viewport {
    exact_engine_api::Viewport {
        width: 390.0,
        height: 844.0,
        font: 16.0,
    }
}

#[cfg(all(exact_native, exact_local_calls))]
#[path = "native_views/calls.rs"]
mod native_call_tests;

#[cfg(all(exact_native, exact_native_views))]
#[path = "native_views/slots.rs"]
mod slot_tests;

#[cfg(all(exact_native, exact_native_views))]
mod native_view_tests {
    use super::wire::Mirror;
    use super::{compile_module_app, tools, viewport};
    use exact_android::native_views::{decode_native_views_tail, NATIVE_VIEW_TAIL_MAGIC};
    use exact_android::{FixedMeasure, Session};
    use exact_engine_api::SafeAreaInsets;
    use exact_scene::NativeEvent;
    use std::path::PathBuf;

    const MANIFEST: &str = r#"{"name":"MapDemo","app":{"id":"dev.exact.mapdemo","name":"MapDemo"},"modules":["map-box"]}"#;

    const MAP_APP: &str = r#"component App:
  state level = 10
  state showMap = true
  state note = "init"
  state events = ""
  action onLoad:
    events = `${events}L;`
  action onMsg(payload: string):
    events = `${events}M:${payload};`
  action onChange(value: string):
    events = `${events}C:${value};`
  action onSubmit:
    events = `${events}S;`
  action onFocus:
    events = `${events}F;`
  action onBlur:
    events = `${events}B;`
  action onPress:
    events = `${events}P;`
  action onKey(k: string):
    events = `${events}K:${k};`
  action onHover(over: bool):
    if over:
      events = `${events}H1;`
    else:
      events = `${events}H0;`
  action bumpLevel:
    level = level + 1
  action toggleMap:
    showMap = !showMap
  action bumpNote:
    note = `${note}!`
  view:
    column width="100%" height="100%":
      if showMap:
        map-box city="sf-EXNV" level=level role="button" load=onLoad message=onMsg change=onChange submit=onSubmit focus=onFocus blur=onBlur press=onPress keydown=onKey hover=onHover width=280 height=180 border-radius=12 aria-label="City Map" testId="hero-map"
      button press=bumpLevel testId="bump-level":
        text "BumpLevel"
      button press=toggleMap testId="toggle-map":
        text "ToggleMap"
      button press=bumpNote testId="bump-note":
        text "BumpNote"
      text `${note}|${events}|${level}` testId="status"
"#;

    #[cfg(exact_local_calls)]
    #[test]
    fn local_view_releases_one_typed_call_and_consumes_its_ticket_once() {
        let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/native-views-demo/app.contract");
        let plan = contract::compile_path(&source).unwrap();
        let mut session = Session::boot(
            &plan.encode(),
            71,
            viewport(),
            SafeAreaInsets::default(),
            FixedMeasure,
        )
        .unwrap();
        let mut mirror = Mirror::default();
        mirror.apply(&session.take_and_acknowledge_delta().unwrap());
        let node = mirror.by_test_id("nv-counter").unwrap();
        let gen = mirror.nodes[&node].generation;
        let nv = &mirror.native_views.as_ref().unwrap().upserts[0];
        assert_eq!(nv.tag, "local-s7-counter-counter-box");
        assert!(session.native_event(
            mirror.revision,
            node,
            gen,
            NativeEvent::Load as u32,
            String::new(),
            10
        ));
        use exact_plan::Value;
        let (ticket, activation) = super::wire::local_call(
            &session.take_local_calls(),
            "local/counter",
            "read",
            Value::list(vec![Value::record(vec![Value::from("Shop")])]),
        );
        assert_eq!(activation, 0, "load events cannot activate presentations");
        assert!(session.take_local_calls().is_empty());
        assert!(!session.complete_local_call(ticket + 1, None, 15));
        assert!(session.complete_local_call(
            ticket,
            Some(Value::from("Hello Shop").to_bytes()),
            20
        ));
        assert!(!session.complete_local_call(ticket, None, 25));
        mirror.apply(&session.take_and_acknowledge_delta().unwrap());
        let reply = mirror.by_test_id("reply").unwrap();
        assert_eq!(mirror.nodes[&reply].text, "Hello Shop");
        #[cfg(feature = "app-modules")]
        {
            assert!(session.native_event(
                mirror.revision,
                node,
                gen,
                NativeEvent::Message as u32,
                r#"{"exact:event":"changed","args":["tap:1"]}"#.into(),
                30
            ));
            mirror.apply(&session.take_and_acknowledge_delta().unwrap());
            let status = mirror.by_test_id("status").unwrap();
            assert_eq!(mirror.nodes[&status].text, "Loads:1 Msg:tap:1");
            for (event, error) in [
                (r#"{"exact:event":"unheard","args":[]}"#, ""),
                (
                    r#"{"exact:event":"changed","args":[7]}"#,
                    "event changed does not match its declaration",
                ),
            ] {
                session.native_event(
                    mirror.revision,
                    node,
                    gen,
                    NativeEvent::Message as u32,
                    event.into(),
                    40,
                );
                assert_eq!(session.last_error(), error, "{event}");
            }
        }
    }

    /// A view gets the scheme and the accent of its place, and again only when they change.
    #[test]
    fn native_views_follow_the_colours_of_the_page() {
        let source = r##"component App:
  state warm = false
  action turn:
    warm = !warm
  view:
    column width=300 height=300:
      column color-scheme="light" accent-color=(warm ? "#cc3300" : "#336699"):
        map-box city="kept" level=1 width=100 height=80 testId="forced"
      map-box city="free" level=1 width=100 height=80 testId="free"
      button press=turn testId="turn":
        text "Turn"
"##;
        let bytes = compile_module_app(MANIFEST, source);
        let mut session = Session::boot(
            &bytes,
            1,
            viewport(),
            SafeAreaInsets::default(),
            FixedMeasure,
        )
        .unwrap();
        let mut mirror = Mirror::default();
        mirror.apply(&session.take_and_acknowledge_delta().unwrap());
        let [forced, free, turn] =
            ["forced", "free", "turn"].map(|id| mirror.by_test_id(id).unwrap());
        assert_eq!(
            mirror.native_colours,
            [(forced, false, Some(0xff33_6699)), (free, false, None)]
        );

        session.set_dark(true);
        mirror.apply(&session.take_and_acknowledge_delta().unwrap());
        assert!(mirror.native_colours.contains(&(free, true, None)));
        assert!(!mirror
            .native_colours
            .contains(&(forced, true, Some(0xff33_6699))));

        let generation = mirror.nodes[&turn].generation;
        assert!(session.press(mirror.revision, turn, generation, 1));
        mirror.apply(&session.take_and_acknowledge_delta().unwrap());
        assert_eq!(mirror.native_colours, [(forced, false, Some(0xffcc_3300))]);
        assert!(mirror.native_views.is_none(), "new colours are no props");
    }

    #[test]
    fn native_view_mounts_updates_props_routes_all_events_omits_unrelated_tail_and_retires() {
        let plan_bytes = compile_module_app(MANIFEST, MAP_APP);
        let decoded = exact_plan::Plan::decode(&plan_bytes).unwrap();
        assert!(exact_core_link::plan_uses_native_views(&decoded));
        assert!(!exact_core_link::plan_uses_video(&decoded));

        let mut session = Session::boot(
            &plan_bytes,
            1,
            viewport(),
            SafeAreaInsets::default(),
            FixedMeasure,
        )
        .unwrap();

        let mut mirror = Mirror::default();
        let d1 = session
            .take_and_acknowledge_delta()
            .expect("initial whole delta")
            .to_vec();
        mirror.apply(&d1);

        let map_id = mirror.by_test_id("hero-map").expect("hero-map node");
        assert_eq!(
            mirror.nodes[&map_id].kind, 9,
            "NativeView wire kind must equal KIND_NATIVE_VIEW (9)"
        );
        assert_eq!(mirror.nodes[&map_id].label, "City Map");
        let tail1 = mirror
            .native_views
            .clone()
            .expect("initial whole delta carries EXNV tail");
        assert!(tail1.whole);
        assert!(tail1.removals.is_empty());
        assert_eq!(tail1.upserts.len(), 1);
        assert_eq!(tail1.upserts[0].node, map_id);
        assert_eq!(tail1.upserts[0].tag, "map-box");
        assert_eq!(
            tail1.upserts[0].props_json,
            r#"{"city":"sf-EXNV","level":"10"}"#
        );

        // Unrelated text state mutation emits zero EXNV tail bytes (P1), even when props contain "EXNV".
        let bump_note = mirror.by_test_id("bump-note").expect("bump-note");
        assert!(session.press(
            mirror.revision,
            bump_note,
            mirror.nodes[&bump_note].generation,
            10,
        ));
        let d_unrelated = session
            .take_and_acknowledge_delta()
            .expect("delta after unrelated state change")
            .to_vec();
        mirror.apply(&d_unrelated);
        assert!(
            mirror.native_views.is_none(),
            "unrelated state delta must emit zero EXNV bytes"
        );

        // Reactive prop change emits incremental EXNV upsert with updated props JSON.
        let bump_level = mirror.by_test_id("bump-level").expect("bump-level");
        assert!(session.press(
            mirror.revision,
            bump_level,
            mirror.nodes[&bump_level].generation,
            20,
        ));
        let d_level = session
            .take_and_acknowledge_delta()
            .expect("delta after level bump")
            .to_vec();
        mirror.apply(&d_level);
        let tail_level = mirror
            .native_views
            .as_ref()
            .expect("incremental EXNV tail after prop change");
        assert!(!tail_level.whole);
        assert!(tail_level.removals.is_empty());
        assert_eq!(tail_level.upserts.len(), 1);
        assert_eq!(tail_level.upserts[0].node, map_id);
        assert_eq!(
            tail_level.upserts[0].props_json,
            r#"{"city":"sf-EXNV","level":"11"}"#
        );

        // All 10 native-to-Contract event wire ordinals route end-to-end (including Key & Hover).
        for (idx, (kind, payload)) in [
            (NativeEvent::Load, ""),
            (NativeEvent::Message, "pin:37.77"),
            (NativeEvent::ControlChange, "sat"),
            (NativeEvent::Submit, ""),
            (NativeEvent::Focus, ""),
            (NativeEvent::Blur, ""),
            (NativeEvent::Activate, ""),
            (NativeEvent::Key, "Enter"),
            (NativeEvent::HoverEnter, ""),
            (NativeEvent::HoverLeave, ""),
        ]
        .into_iter()
        .enumerate()
        {
            let gen = mirror.nodes[&map_id].generation;
            assert!(
                session.native_event(
                    mirror.revision,
                    map_id,
                    gen,
                    kind as u32,
                    payload.to_owned(),
                    30 + idx as u64 * 10,
                ),
                "native_event {:?} should be accepted",
                kind
            );
            let delta = session
                .take_and_acknowledge_delta()
                .expect("delta after native_event")
                .to_vec();
            mirror.apply(&delta);
        }
        let status_id = mirror.by_test_id("status").expect("status");
        assert_eq!(
            mirror.nodes[&status_id].text,
            "init!|L;M:pin:37.77;C:sat;S;F;B;P;K:Enter;H1;H0;|11"
        );

        // Conditional unmount emits incremental EXNV removal.
        let toggle_map = mirror.by_test_id("toggle-map").expect("toggle-map");
        assert!(session.press(
            mirror.revision,
            toggle_map,
            mirror.nodes[&toggle_map].generation,
            200,
        ));
        let d_unmount = session
            .take_and_acknowledge_delta()
            .expect("delta after unmount")
            .to_vec();
        mirror.apply(&d_unmount);
        let tail_unmount = mirror.native_views.as_ref().expect("EXNV removal tail");
        assert!(!tail_unmount.whole);
        assert_eq!(tail_unmount.removals, vec![map_id]);
        assert!(tail_unmount.upserts.is_empty());

        // Remount restores EXNV upsert, and flight refusal forces a fresh whole EXNV recovery.
        let toggle_map = mirror.by_test_id("toggle-map").expect("toggle-map");
        assert!(session.press(
            mirror.revision,
            toggle_map,
            mirror.nodes[&toggle_map].generation,
            210,
        ));
        let raw_remount = session
            .take_delta()
            .expect("in-flight remount delta")
            .to_vec();
        let seq = session.in_flight_seq();
        let rev = u64::from_le_bytes(raw_remount[0..8].try_into().unwrap());
        let gen = u32::from_le_bytes(raw_remount[8..12].try_into().unwrap());
        assert!(session.refuse_delta(seq, rev, gen));

        let d_recover = session
            .take_and_acknowledge_delta()
            .expect("whole recovery delta after refuse_delta")
            .to_vec();
        mirror.apply(&d_recover);
        let tail_recover = mirror
            .native_views
            .as_ref()
            .expect("whole EXNV recovery tail");
        assert!(tail_recover.whole);
        assert_eq!(tail_recover.upserts.len(), 1);
        assert_eq!(tail_recover.upserts[0].tag, "map-box");
        assert_eq!(
            tail_recover.upserts[0].props_json,
            r#"{"city":"sf-EXNV","level":"11"}"#
        );
    }

    #[cfg(exact_dialogs)]
    #[test]
    fn native_view_and_dialog_tails_coexist_in_same_delta() {
        const BOTH_APP: &str = r#"component App:
  view:
    column width="100%" height="100%":
      map-box city="nyc" width=200 height=120 testId="map"
      dialog id="info-dlg":
        text "Info"
"#;
        let plan_bytes = compile_module_app(MANIFEST, BOTH_APP);
        let mut session = Session::boot(
            &plan_bytes,
            1,
            viewport(),
            SafeAreaInsets::default(),
            FixedMeasure,
        )
        .unwrap();
        let delta = session
            .take_and_acknowledge_delta()
            .expect("initial delta with dialog + native view")
            .to_vec();
        let mut mirror = Mirror::default();
        mirror.apply(&delta);
        assert!(mirror.dialogs.is_some(), "EXDG dialog tail must decode");
        let nv = mirror
            .native_views
            .as_ref()
            .expect("EXNV native-view tail must decode after EXDG");
        assert_eq!(nv.upserts.len(), 1);
        assert_eq!(nv.upserts[0].tag, "map-box");
        assert_eq!(nv.upserts[0].props_json, r#"{"city":"nyc"}"#);
    }

    #[test]
    fn native_view_covered_flag_updates_on_incremental_route_push_and_pop() {
        const ROUTE_APP: &str = r##"routes nav:
  home "/" Home:
    modal "/modal" modal Modal
  notfound NotFound

component App:
  action openModal:
    nav = push(nav, "/modal")
  action closeModal:
    nav = back(nav)
  view:
    column width="100%" height="100%":
      button press=openModal testId="open-modal":
        text "Open"
      button press=closeModal testId="close-modal":
        text "Close"
      outlet

component Home:
  view:
    column width="100%" height=240:
      column width="100%" height=200:
        map-box city="sf" width=240 height=160 testId="route-map"

component Modal:
  view:
    column width="100%" height="100%" background-color="#ffffff":
      text "Covering"

component NotFound:
  view:
    text "404"
"##;
        let plan_bytes = compile_module_app(MANIFEST, ROUTE_APP);
        let mut session = Session::boot(
            &plan_bytes,
            1,
            viewport(),
            SafeAreaInsets::default(),
            FixedMeasure,
        )
        .unwrap();
        let mut mirror = Mirror::default();
        let d0 = session
            .take_and_acknowledge_delta()
            .expect("initial route delta")
            .to_vec();
        mirror.apply(&d0);
        let map_id = mirror.by_test_id("route-map").expect("route-map node");
        let has_covered_ancestor = |m: &Mirror, start: u32| -> bool {
            let mut cur = start;
            for _ in 0..256 {
                let Some(n) = m.nodes.get(&cur) else { break };
                if n.flags & super::wire::COVERED != 0 {
                    return true;
                }
                if n.parent == 0 {
                    break;
                }
                cur = n.parent;
            }
            false
        };
        let has_inert_ancestor = |m: &Mirror, start: u32| -> bool {
            let mut cur = start;
            for _ in 0..256 {
                let Some(n) = m.nodes.get(&cur) else { break };
                if n.inert {
                    return true;
                }
                if n.parent == 0 {
                    break;
                }
                cur = n.parent;
            }
            false
        };
        assert!(
            !has_covered_ancestor(&mirror, map_id),
            "uncovered route native view must start uncovered"
        );

        let open_btn = mirror.by_test_id("open-modal").expect("open-modal");
        assert!(session.press(
            mirror.revision,
            open_btn,
            mirror.nodes[&open_btn].generation,
            10,
        ));
        let d_push = session
            .take_and_acknowledge_delta()
            .expect("incremental push delta")
            .to_vec();
        let applied_push = mirror.apply(&d_push);
        assert!(!applied_push.whole);
        assert!(
            has_covered_ancestor(&mirror, map_id),
            "covering modal route must mark the covered route root FLAG_COVERED"
        );
        assert!(has_inert_ancestor(&mirror, map_id));

        // Force a whole snapshot refresh while covered (theme flip), then pop incrementally.
        assert!(session.set_dark(true));
        let d_whole_covered = session
            .take_and_acknowledge_delta()
            .expect("whole refresh while covered")
            .to_vec();
        let applied_whole = mirror.apply(&d_whole_covered);
        assert!(applied_whole.whole);
        assert!(has_covered_ancestor(&mirror, map_id));

        let close_btn = mirror.by_test_id("close-modal").expect("close-modal");
        assert!(session.press(
            mirror.revision,
            close_btn,
            mirror.nodes[&close_btn].generation,
            20,
        ));
        let d_pop = session
            .take_and_acknowledge_delta()
            .expect("incremental pop delta")
            .to_vec();
        let applied_pop = mirror.apply(&d_pop);
        assert!(!applied_pop.whole);
        assert!(
            !has_covered_ancestor(&mirror, map_id),
            "popping covering modal route after covered whole refresh must clear FLAG_COVERED on route root"
        );
        assert!(!has_inert_ancestor(&mirror, map_id));
    }

    #[test]
    fn native_view_authored_inert_ancestor_toggle_updates_descendant_and_events() {
        const INERT_APP: &str = r#"component App:
  state locked = true
  state msg = "none"
  action toggle:
    locked = !locked
  action onMsg(payload: string):
    msg = payload
  view:
    column width="100%" height="100%":
      button press=toggle testId="toggle-lock":
        text "Toggle"
      column inert=locked width="100%" height=220 testId="lock-wrap":
        column width="100%" height=180 testId="inner-wrap":
          map-box city="sf" message=onMsg width=200 height=140 testId="inert-map"
      text msg testId="msg-text"
"#;
        let plan_bytes = compile_module_app(MANIFEST, INERT_APP);
        let mut session = Session::boot(
            &plan_bytes,
            1,
            viewport(),
            SafeAreaInsets::default(),
            FixedMeasure,
        )
        .unwrap();
        let mut mirror = Mirror::default();
        let d0 = session
            .take_and_acknowledge_delta()
            .expect("initial delta")
            .to_vec();
        mirror.apply(&d0);

        let map_id = mirror.any_by_test_id("inert-map")[0];
        let inner_id = mirror.any_by_test_id("inner-wrap")[0];
        assert!(
            mirror.nodes[&map_id].inert,
            "starts inert under locked ancestor"
        );
        assert!(mirror.nodes[&inner_id].inert);

        // Unlock ordinary non-entry ancestor: both intermediate wrapper and native view clear inert.
        let toggle_btn = mirror.by_test_id("toggle-lock").expect("toggle-lock");
        assert!(session.press(
            mirror.revision,
            toggle_btn,
            mirror.nodes[&toggle_btn].generation,
            10,
        ));
        let d_unlock = session
            .take_and_acknowledge_delta()
            .expect("unlock incremental delta")
            .to_vec();
        let applied_unlock = mirror.apply(&d_unlock);
        assert!(!applied_unlock.whole);
        assert!(
            !mirror.nodes[&map_id].inert,
            "clearing authored inert on non-entry ancestor must clear native view inert"
        );
        assert!(!mirror.nodes[&inner_id].inert);

        // Native event now delivers through CoreEngine.
        assert!(session.native_event(
            mirror.revision,
            map_id,
            mirror.nodes[&map_id].generation,
            NativeEvent::Message as u32,
            "unlocked".to_owned(),
            20,
        ));
        let d_msg = session
            .take_and_acknowledge_delta()
            .expect("delta after message")
            .to_vec();
        mirror.apply(&d_msg);
        let msg_id = mirror.by_test_id("msg-text").expect("msg-text");
        assert_eq!(mirror.nodes[&msg_id].text, "unlocked");

        // Re-locking sets inert back to true on both inner wrapper and native view.
        let toggle_btn = mirror.by_test_id("toggle-lock").expect("toggle-lock");
        assert!(session.press(
            mirror.revision,
            toggle_btn,
            mirror.nodes[&toggle_btn].generation,
            30,
        ));
        let d_relock = session
            .take_and_acknowledge_delta()
            .expect("relock incremental delta")
            .to_vec();
        mirror.apply(&d_relock);
        assert!(mirror.nodes[&map_id].inert);
        assert!(mirror.nodes[&inner_id].inert);
    }

    #[test]
    fn native_view_late_first_mount_refreshes_stale_ancestors_after_route_pop_and_inert_unlock() {
        // Scenario A: Covered whole refresh while native view is unmounted, incremental modal pop,
        // then first conditional mount of the native view under an untouched intermediate wrapper.
        const LATE_ROUTE_MOUNT_APP: &str = r##"routes nav:
  home "/" Home:
    modal "/modal" modal Modal
  notfound NotFound

component App:
  action openModal:
    nav = push(nav, "/modal")
  action closeModal:
    nav = back(nav)
  view:
    column width="100%" height="100%":
      button press=openModal testId="open-modal":
        text "Open"
      button press=closeModal testId="close-modal":
        text "Close"
      outlet

component Home:
  state showMap = false
  action show:
    showMap = true
  view:
    column width="100%" height=260 testId="outer-wrap":
      button press=show testId="show-map":
        text "Show"
      column width="100%" height=200 testId="inner-wrap":
        if showMap:
          map-box city="sf" width=200 height=120 testId="late-map"

component Modal:
  view:
    column width="100%" height="100%" background-color="#ffffff":
      text "Covering"

component NotFound:
  view:
    text "404"
"##;
        let plan_a = compile_module_app(MANIFEST, LATE_ROUTE_MOUNT_APP);
        let mut s_a = Session::boot(
            &plan_a,
            1,
            viewport(),
            SafeAreaInsets::default(),
            FixedMeasure,
        )
        .unwrap();
        let mut m_a = Mirror::default();
        let d0 = s_a.take_and_acknowledge_delta().unwrap().to_vec();
        m_a.apply(&d0);
        let outer_a = m_a.by_test_id("outer-wrap").expect("outer-wrap");
        let inner_a = m_a.by_test_id("inner-wrap").expect("inner-wrap");
        assert!(m_a.by_test_id("late-map").is_none());

        // Push covering modal, force whole refresh while covered, then pop incrementally.
        let open_a = m_a.by_test_id("open-modal").expect("open-modal");
        assert!(s_a.press(m_a.revision, open_a, m_a.nodes[&open_a].generation, 10));
        let d_push = s_a.take_and_acknowledge_delta().unwrap().to_vec();
        m_a.apply(&d_push);
        assert!(s_a.set_dark(true));
        let d_whole = s_a.take_and_acknowledge_delta().unwrap().to_vec();
        m_a.apply(&d_whole);
        let has_covered_ancestor = |m: &Mirror, start: u32| -> bool {
            let mut cur = start;
            for _ in 0..256 {
                let Some(n) = m.nodes.get(&cur) else { break };
                if n.flags & super::wire::COVERED != 0 {
                    return true;
                }
                if n.parent == 0 {
                    break;
                }
                cur = n.parent;
            }
            false
        };
        assert!(has_covered_ancestor(&m_a, inner_a));

        let close_a = m_a.by_test_id("close-modal").expect("close-modal");
        assert!(s_a.press(m_a.revision, close_a, m_a.nodes[&close_a].generation, 20));
        let d_pop = s_a.take_and_acknowledge_delta().unwrap().to_vec();
        m_a.apply(&d_pop);

        // Now conditionally mount the native view for the first time: no ancestor carries COVERED/inert.
        let show_a = m_a.any_by_test_id("show-map")[0];
        assert!(s_a.press(m_a.revision, show_a, m_a.nodes[&show_a].generation, 30));
        let d_mount = s_a.take_and_acknowledge_delta().unwrap().to_vec();
        let applied_mount = m_a.apply(&d_mount);
        assert!(!applied_mount.whole);
        let late_id = m_a.by_test_id("late-map").expect("late-map mounted");
        assert!(!has_covered_ancestor(&m_a, late_id));
        assert!(!m_a.nodes[&late_id].inert);
        assert!(!m_a.nodes[&inner_a].inert);
        assert!(!m_a.nodes[&outer_a].inert);

        // Scenario B: Authored inert=true ancestor unlocked BEFORE conditional first mount under
        // an untouched intermediate wrapper.
        const LATE_INERT_APP: &str = r#"component App:
  state locked = true
  state showMap = false
  action unlock:
    locked = false
  action mountMap:
    showMap = true
  view:
    column width="100%" height="100%":
      button press=unlock testId="unlock-btn":
        text "Unlock"
      button press=mountMap testId="mount-btn":
        text "Mount"
      column inert=locked width="100%" height=220 testId="lock-wrap":
        column width="100%" height=180 testId="mid-wrap":
          column width="100%" height=160 testId="leaf-wrap":
            if showMap:
              map-box city="sf" width=200 height=120 testId="late-inert-map"
"#;
        let plan_b = compile_module_app(MANIFEST, LATE_INERT_APP);
        let mut s_b = Session::boot(
            &plan_b,
            1,
            viewport(),
            SafeAreaInsets::default(),
            FixedMeasure,
        )
        .unwrap();
        let mut m_b = Mirror::default();
        let db0 = s_b.take_and_acknowledge_delta().unwrap().to_vec();
        m_b.apply(&db0);
        let mid_b = m_b.any_by_test_id("mid-wrap")[0];
        let leaf_b = m_b.any_by_test_id("leaf-wrap")[0];
        assert!(m_b.nodes[&mid_b].inert);
        assert!(m_b.nodes[&leaf_b].inert);

        let unlock_b = m_b.by_test_id("unlock-btn").expect("unlock-btn");
        assert!(s_b.press(m_b.revision, unlock_b, m_b.nodes[&unlock_b].generation, 10));
        let db1 = s_b.take_and_acknowledge_delta().unwrap().to_vec();
        m_b.apply(&db1);

        let mount_b = m_b.by_test_id("mount-btn").expect("mount-btn");
        assert!(s_b.press(m_b.revision, mount_b, m_b.nodes[&mount_b].generation, 20));
        let db2 = s_b.take_and_acknowledge_delta().unwrap().to_vec();
        let applied_b = m_b.apply(&db2);
        assert!(!applied_b.whole);
        let late_b = m_b.by_test_id("late-inert-map").expect("late-inert-map");
        assert!(!m_b.nodes[&late_b].inert);
        assert!(!m_b.nodes[&mid_b].inert);
        assert!(!m_b.nodes[&leaf_b].inert);
    }

    #[test]
    fn seeded_native_view_tail_decoder_rejects_corrupt_frames() {
        assert!(decode_native_views_tail(b"EXNV").is_none());
        assert!(decode_native_views_tail(&[0u8; 16]).is_none());

        let mut valid = Vec::new();
        valid.extend_from_slice(&NATIVE_VIEW_TAIL_MAGIC.to_le_bytes());
        valid.push(1);
        valid.extend_from_slice(&0u32.to_le_bytes());
        valid.extend_from_slice(&0u32.to_le_bytes());
        assert!(decode_native_views_tail(&valid).is_some());

        // Non-canonical whole byte (2) refused.
        let mut bad_whole = valid.clone();
        bad_whole[4] = 2;
        assert!(decode_native_views_tail(&bad_whole).is_none());

        let mut trailing = valid.clone();
        trailing.push(0xAA);
        assert!(decode_native_views_tail(&trailing).is_none());

        let mut trunc = Vec::new();
        trunc.extend_from_slice(&NATIVE_VIEW_TAIL_MAGIC.to_le_bytes());
        trunc.push(0);
        trunc.extend_from_slice(&0u32.to_le_bytes());
        trunc.extend_from_slice(&1u32.to_le_bytes());
        trunc.extend_from_slice(&7u32.to_le_bytes());
        trunc.extend_from_slice(&10u32.to_le_bytes());
        trunc.extend_from_slice(b"short");
        assert!(decode_native_views_tail(&trunc).is_none());

        let mut bad_utf8 = Vec::new();
        bad_utf8.extend_from_slice(&NATIVE_VIEW_TAIL_MAGIC.to_le_bytes());
        bad_utf8.push(0);
        bad_utf8.extend_from_slice(&0u32.to_le_bytes());
        bad_utf8.extend_from_slice(&1u32.to_le_bytes());
        bad_utf8.extend_from_slice(&7u32.to_le_bytes());
        bad_utf8.extend_from_slice(&2u32.to_le_bytes());
        bad_utf8.extend_from_slice(&[0xFF, 0xFE]);
        bad_utf8.extend_from_slice(&2u32.to_le_bytes());
        bad_utf8.extend_from_slice(b"{}");
        assert!(decode_native_views_tail(&bad_utf8).is_none());

        // Duplicate upsert node IDs in one frame must be refused to match Kotlin's fail-closed parser.
        let mut dup = Vec::new();
        dup.extend_from_slice(&NATIVE_VIEW_TAIL_MAGIC.to_le_bytes());
        dup.push(0);
        dup.extend_from_slice(&0u32.to_le_bytes());
        dup.extend_from_slice(&2u32.to_le_bytes());
        for tag in [b"a".as_slice(), b"b".as_slice()] {
            dup.extend_from_slice(&7u32.to_le_bytes());
            dup.extend_from_slice(&(tag.len() as u32).to_le_bytes());
            dup.extend_from_slice(tag);
            dup.extend_from_slice(&2u32.to_le_bytes());
            dup.extend_from_slice(b"{}");
        }
        assert!(decode_native_views_tail(&dup).is_none());

        // Duplicate removal node IDs and removal+upsert overlap must both be refused.
        let mut dup_rem = Vec::new();
        dup_rem.extend_from_slice(&NATIVE_VIEW_TAIL_MAGIC.to_le_bytes());
        dup_rem.push(0);
        dup_rem.extend_from_slice(&2u32.to_le_bytes());
        dup_rem.extend_from_slice(&7u32.to_le_bytes());
        dup_rem.extend_from_slice(&7u32.to_le_bytes());
        dup_rem.extend_from_slice(&0u32.to_le_bytes());
        assert!(decode_native_views_tail(&dup_rem).is_none());

        let mut overlap = Vec::new();
        overlap.extend_from_slice(&NATIVE_VIEW_TAIL_MAGIC.to_le_bytes());
        overlap.push(0);
        overlap.extend_from_slice(&1u32.to_le_bytes());
        overlap.extend_from_slice(&7u32.to_le_bytes());
        overlap.extend_from_slice(&1u32.to_le_bytes());
        overlap.extend_from_slice(&7u32.to_le_bytes());
        overlap.extend_from_slice(&1u32.to_le_bytes());
        overlap.extend_from_slice(b"a");
        overlap.extend_from_slice(&2u32.to_le_bytes());
        overlap.extend_from_slice(b"{}");
        assert!(decode_native_views_tail(&overlap).is_none());
    }

    struct ScratchDir(PathBuf);
    impl Drop for ScratchDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Compiles `ExactNativeViewHost.kt`, `Scene.kt`, `CanvasAccessibility.kt`, and
    /// `tests/jvm/NativeViewHost*.kt` against `android.jar` and runs the Kotlin JVM suites
    /// with wire ordinals derived directly from `exact_scene::NativeEvent`.
    #[test]
    #[ignore = "requires the Android SDK, Kotlin and Java 17 or newer"]
    fn jvm_native_view_host_suite_runs() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let jdk = tools::Jdk::resolve(&["java", "javac"]);
        let android_jar = tools::android_jar(36, true);
        let (kotlinc, kotlin_stdlib) = tools::kotlin(&jdk);

        let scratch = ScratchDir(
            std::env::temp_dir().join(format!("exact-android-nv-jvm-{}", std::process::id())),
        );
        let _ = std::fs::remove_dir_all(&scratch.0);
        let prod_classes = scratch.0.join("prod");
        let stub_classes = scratch.0.join("stubs");
        let test_classes = scratch.0.join("tests");
        std::fs::create_dir_all(&prod_classes).unwrap();
        std::fs::create_dir_all(&stub_classes).unwrap();
        std::fs::create_dir_all(&test_classes).unwrap();

        let stub_kt = scratch.0.join("TestStubs.kt");
        std::fs::write(
            &stub_kt,
            r#"package exact.android
class TextMeasurer
class ExactActivity
class LaunchQueueActivity
class ExactFieldHost {
    internal fun settle() {}
    class ExactEditText(context: android.content.Context) : android.widget.EditText(context) {
        var port = 0
        var portX = 0f
        var portY = 0f
        var portScale = 1f
        var portScaleY = 1f
        val drawInPort get() = port != 0
        val drawnBounds = android.graphics.RectF()
        var viewportClip: android.graphics.Rect? = null
    }
    class FieldBinding
    val scene = SceneState()
}
// ShortcutsStub.kt names them.
open class AudioActivity : android.app.Activity()
class ExactDialogHost
typealias LabelPaint = android.text.TextPaint
internal const val FONT_LINES = false
internal inline val android.widget.TextView.linePitchPx: Int get() = lineHeight
internal val SceneNode.isRound get() = radiusTL > 0f || radiusTR > 0f || radiusBR > 0f || radiusBL > 0f
class CanvasPrimitives {
    val themeState = this
    fun surfaceArgb(dark: Boolean) = if (dark) android.graphics.Color.BLACK else android.graphics.Color.WHITE
    fun leading(node: SceneNode, paint: LabelPaint) = 0f
    var clipContent: (android.graphics.Canvas, SceneNode, Float, Float) -> Unit = { _, _, _, _ -> }
}
class OwnerGate { fun post(block: Runnable) = false }
internal enum class DrainOutcome { IDLE, WITHHELD, DELTA }
class Tier2Host {
    fun clear() {}
    fun removeNode(id: Int) {}
    fun applyTail(buf: java.nio.ByteBuffer, scene: SceneState, markDirty: (Int) -> Unit) {}
    fun render(canvas: android.graphics.Canvas, node: SceneNode, l: Float, t: Float, r: Float, b: Float) {}
    fun invalidate(id: Int) {}
}
internal const val PAGE_KEYFRAMES = false
internal typealias PageParts = Any
internal fun SceneState.readPageMotion(buf: java.nio.ByteBuffer) = Unit
internal const val ROUTE_ZOOM = false
internal fun SceneState.readRouteSources(buf: java.nio.ByteBuffer) = Unit
internal const val GESTURE_TRANSFORMS = true
class GestureController : CanvasGestureState() {
    var scene = SceneState()
    var canvasRoot = 0
    var density = 1f
    var onCommit: (Int, Int, String) -> Unit = { _, _, _ -> }
    class TransformState : GestureTransform()
    var hiddenReorderRowId: Int = 0
    var testTransforms: Map<Int, TransformState> = emptyMap()
    fun transformFor(id: Int): TransformState? = testTransforms[id]
    fun reorderAvailableActions(id: Int): Array<String>? = null
    fun performReorderAction(id: Int, kind: Int, target: Long): Boolean = false
}
internal const val APP_SURFACES = false
internal const val SURFACE_KEYBOARD = false
internal fun SurfaceCanvas.blurSurface(id: Int) {}
internal typealias CanvasOwner = MotionOwner
internal fun SceneState.isSurface(node: SceneNode) = false
typealias SurfaceCanvas = android.view.View
class ExactCanvasView(context: android.content.Context) : InterestCanvas(context) {
    internal fun hasSurface(node: SceneNode) = false
    internal fun describeSurface(node: SceneNode, info: android.view.accessibility.AccessibilityNodeInfo) {}
    override fun onInitializeAccessibilityNodeInfo(info: android.view.accessibility.AccessibilityNodeInfo) {
        super.onInitializeAccessibilityNodeInfo(info)
        info.isFocusable = true
    }
    class ScrollAxisLock(val nodeId: Int, val axis: Int)
    class ScrollStepResult(val nextX: Float, val nextY: Float)
    var renderRootOverride: Int = 0
    internal val scene = SceneState()
    internal var fieldHost: ExactFieldHost? = null
    internal val edges = ScrollEdges(context)
    val touchSlop = 16
    internal var fieldTouch: (android.view.MotionEvent, CanvasHitResult?) -> Boolean = { _, _ -> false }
    val density = 2f
    internal fun handleTouch(event: android.view.MotionEvent, hit: CanvasHitResult?, origin: Int = 0) =
        if (origin == 0) fieldTouch(event, hit) else nativeTouch(origin, event)
    override fun onTouchEvent(event: android.view.MotionEvent) = fieldTouch(event, null)
    internal fun oldPageTakes(event: android.view.MotionEvent) = false
    var isAnnouncementSurfaceActive: () -> Boolean = { true }
    val primitives = CanvasPrimitives()
    var isDarkMode = false
    fun becomeGround() {}
    var passThroughUnclaimedTouches = false
    internal var videoPaint: VideoPaint? = null
    internal var filmShows: ((Int) -> Boolean)? = null
    var videoLiveSpecCheck: ((Int) -> Boolean)? = null
    var nativeViewAncestorCheck: ((Int) -> Boolean)? = null
    var nativeViewSpecAncestorCheck: ((Int) -> Boolean)? = null
    var nativeViewPreLayerPunch: NativeViewPreLayerPunch? = null
    var nativeViewPunchClipOut: ((android.graphics.Canvas, Int, Float, Float, Float) -> Int)? = null
    var hasVisibleNativeViewAt: ((Float, Float) -> Boolean)? = null
    var hardwareLayerAcquireCount: Int = 0
    var exposedIdsForTest: Set<Int> = emptySet()
    var samples = emptyMap<Int, GestureController.TransformState>()
    var pressed = emptyMap<Int, GestureController.TransformState>()
    fun restingTransform(id: Int): GestureController.TransformState? = samples[id]
    fun gestureTransform(id: Int): GestureController.TransformState? = pressed[id] ?: samples[id]
    fun hasActiveGestureTransforms(): Boolean = samples.isNotEmpty()
    fun hiddenReorderRowId(): Int = 0
    fun setNativeViewTransformListener(listener: (() -> Unit)?) {}
    val inputs = ArrayList<String>()
    fun commitGesture(id: Int, kind: Int, payload: String) { inputs += "$id $kind $payload" }
    fun acquireHardwareLayer() { hardwareLayerAcquireCount++ }
    fun releaseHardwareLayer() { if (hardwareLayerAcquireCount > 0) hardwareLayerAcquireCount-- }
    fun exposedAccessibilityIds(): Set<Int> = exposedIdsForTest
    internal val ax by lazy {
        CanvasAccessibility(this, scene, GestureController(), { _, _, _ -> }, { _, _ -> })
    }
    var nativeTouch: (Int, android.view.MotionEvent) -> Boolean = { _, _ -> false }
    fun dispatchNativeViewHandoffTouch(origin: Int, event: android.view.MotionEvent) = nativeTouch(origin, event)
    companion object {
        const val PUNCH_SKIP_HIDDEN = -2
        const val SCROLL_AXIS_NONE = 0
        const val SCROLL_AXIS_Y = 1
        const val SCROLL_AXIS_X = 2
        fun exceededTouchSlop(totalDxPx: Float, totalDyPx: Float, touchSlopPx: Float): Boolean =
            totalDxPx * totalDxPx + totalDyPx * totalDyPx > touchSlopPx * touchSlopPx
        fun accessibilityScrollAxis(node: SceneNode, forward: Boolean, preferredAxis: Int = SCROLL_AXIS_NONE): Int =
            computeCanvasAccessibilityScrollAxis(node, forward, preferredAxis)
        fun computeAccessibilityScrollStep(node: SceneNode, forward: Boolean, preferredAxis: Int = SCROLL_AXIS_NONE): ScrollStepResult? =
            computeCanvasAccessibilityScrollStep(node, forward, preferredAxis)
    }
}
"#,
        )
        .unwrap();

        // The renderer's stub names the picture type, whose own file needs the image store.
        let picture = scratch.0.join("Decoded.kt");
        std::fs::write(
            &picture,
            "package exact.android.images\n\ninternal typealias Decoded = android.graphics.Bitmap\n",
        )
        .unwrap();

        // 1. Compile production Kotlin sources strictly against the real Android SDK android.jar.
        let status = kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(std::env::join_paths([&android_jar, &kotlin_stdlib]).unwrap())
            .arg("-d")
            .arg(&prod_classes)
            .arg(&stub_kt)
            .arg(&picture)
            .arg(root.join("app/src/main/java/exact/android/Scene.kt"))
            .arg(root.join("app/src/main/java/exact/android/ScenePositions.kt"))
            .arg(root.join("app/src/main/java/exact/android/order/ChildOrder.kt"))
            .arg(root.join("app/src/main/java/exact/android/order/NodeViews.kt"))
            .arg(root.join("app/src/main/java/exact/android/ExactControlsStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/ProgressStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/ExactPickerHostStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/ExactPredictiveBackStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/SelectMenuStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/TextLanguageStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/TextLineInkStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/NativeSlotsStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/ScrollClipStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/TextSelectionStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/TextGroupsStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/ContextPressStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/PointerInputStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/controls/Toggles.kt"))
            .arg(root.join("app/src/main/java/exact/android/SliderStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/ListStripStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/ScrollSnapStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/PullRefreshStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/ScrollZoomStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/SwipeRowsStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/WheelScrollStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/SceneMetadata.kt"))
            .arg(root.join("app/src/main/java/exact/android/CaretStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/MaterialBackdropStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/BorderPatternStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/BoxShadowStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/ImageBlurStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/ImageFadeStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/HitSlopStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/PressFeedbackStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/KeyframesStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/HoverLookStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/press/ElementActions.kt"))
            .arg(root.join("app/src/main/java/exact/android/controls/AccessSets.kt"))
            .arg(root.join("app/src/main/java/exact/android/controls/Spinbutton.kt"))
            .arg(root.join("app/src/main/java/exact/android/controls/ButtonValue.kt"))
            .arg(root.join("app/src/main/java/exact/android/controls/StateWords.kt"))
            .arg(root.join("app/src/main/java/exact/android/InterestStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/DescriptionStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/StatusBarStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/FieldLengthStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/HintSizeStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/GrowingFieldStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/SceneCommands.kt"))
            .arg(root.join("app/src/main/java/exact/android/GestureTransform.kt"))
            .arg(root.join("app/src/main/java/exact/android/SceneOcclusion.kt"))
            .arg(root.join("app/src/main/java/exact/android/CanvasTouchMath.kt"))
            .arg(root.join("app/src/main/java/exact/android/RtlStripStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/CornerRadii.kt"))
            .arg(root.join("app/src/main/java/exact/android/ExactVideoHostStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/VideoAlphaStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/VideoCutsStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/VideoPartStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/VideoPosterStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/ExactFrameHostStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/FieldScrollLayout.kt"))
            .arg(root.join("app/src/main/java/exact/android/pan/LayoutPan.kt"))
            .arg(root.join("app/src/main/java/exact/android/CanvasHitTest.kt"))
            .arg(root.join("app/src/main/java/exact/android/CanvasMotion.kt"))
            .arg(root.join("app/src/main/java/exact/android/BoxListsStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/ListTransitionsStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/ExactTransformsStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/ExactGradientsStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/AtomsStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/LineRoomStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/FieldDecorationsStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/FieldToolbarStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/MarkdownFieldStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/ExactBackdropBlurStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/CanvasEffects.kt"))
            .arg(root.join("app/src/main/java/exact/android/LayoutMotionStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/SharedElementsStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/MotionResultsStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/MotionTransactionStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/ExitMotionStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/KeyboardMotionStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/KeyboardDismissalStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/ScrollDragsStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/TileReorderStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/SnapChangesStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/PinchesStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/KeySurfaceStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/EventFactsStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/ChoiceKeysStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/FocusGroupsStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/FocusPairsStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/FocusStopsStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/ShortcutsStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/ExactWindowInsets.kt"))
            .arg(root.join("app/src/main/java/exact/android/DisplayCornerStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/ScreenTurnStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/PointersStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/WindowFont.kt"))
            .arg(root.join("app/src/main/java/exact/android/UniformStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/FileDropsStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/FilePickerStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/ListRevealsStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/RevealResultsStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/PlacementStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/DisclosureStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/FieldCommandsStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/ParagraphStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/InlineControlsStub.kt"))
            .arg(root.join("app/src/main/java/exact/android/geometry/VirtualHitTest.kt"))
            .arg(root.join("app/src/main/java/exact/android/LiveRegionTracker.kt"))
            .arg(root.join("app/src/main/java/exact/android/CanvasAccessibility.kt"))
            .arg(root.join("app/src/main/java/exact/android/links/LinkRole.kt"))
            .arg(root.join("app/src/main/java/exact/android/nativeviews/ExactNativeApi.kt"))
            .arg(root.join("app/src/main/java/exact/android/nativeviews/ExactNativeContainer.kt"))
            .arg(root.join("app/src/main/java/exact/android/nativeviews/ExactNativeViewWire.kt"))
            .arg(root.join("app/src/main/java/exact/android/nativeviews/NativePlacement.kt"))
            .arg(root.join("app/src/main/java/exact/android/scroll/SceneOverflow.kt"))
            .arg(root.join("app/src/main/java/exact/android/scroll/RoundedClips.kt"))
            .arg(root.join("app/src/main/java/exact/android/nativeviews/NativeViewGeometry.kt"))
            .arg(root.join("app/src/main/java/exact/android/nativeviews/NativeViewBackdrop.kt"))
            .arg(root.join("app/src/main/java/exact/android/nativeviews/OcclusionSyncCache.kt"))
            .arg(root.join("app/src/main/java/exact/android/nativeviews/ExactNativeViewHost.kt"))
            .arg(root.join("app/src/main/java/exact/android/nativeviews/NativeAccessibility.kt"))
            .arg(root.join("app/src/main/java/exact/android/localcalls/ExactLocalCalls.kt"))
            .output()
            .expect("invoke kotlinc for prod sources");
        assert!(
            status.status.success(),
            "kotlinc prod failed:\nstdout: {}\nstderr: {}",
            tools::diagnostic(&status.stdout),
            tools::diagnostic(&status.stderr)
        );

        // 2. Compile JVM framework shims (Matrix + View/FrameLayout/Canvas/Accessibility stubs).
        let mut java_stubs = [
            "graphics/Matrix",
            "widget/CompoundButton",
            "widget/CheckBox",
            "widget/RadioButton",
            "widget/Switch",
        ]
        .map(|name| root.join(format!("tests/jvm/stubs/android/{name}.java")))
        .to_vec();
        fn collect_java_files(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let p = entry.unwrap().path();
                if p.is_dir() {
                    collect_java_files(&p, out);
                } else if p.extension().is_some_and(|e| e == "java") {
                    out.push(p);
                }
            }
        }
        collect_java_files(&root.join("tests/jvm/nv_stubs"), &mut java_stubs);
        collect_java_files(&root.join("tests/jvm/stubs/android/os"), &mut java_stubs);
        java_stubs.sort();
        let mut javac = jdk.command("javac");
        javac
            .args(["--release", "17", "-cp"])
            .arg(&android_jar)
            .arg("-d")
            .arg(&stub_classes)
            .args(&java_stubs);
        let stub_out = javac.output().expect("invoke javac for JVM stubs");
        assert!(
            stub_out.status.success(),
            "javac JVM stubs failed:\nstdout: {}\nstderr: {}",
            tools::diagnostic(&stub_out.stdout),
            tools::diagnostic(&stub_out.stderr)
        );

        // 3. Compile JVM test suites against stubs + compiled production classes + android.jar.
        let test_cp =
            std::env::join_paths([&stub_classes, &prod_classes, &android_jar, &kotlin_stdlib])
                .unwrap();
        let test_status = kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(&test_cp)
            .arg(format!("-Xfriend-paths={}", prod_classes.display()))
            .arg("-d")
            .arg(&test_classes)
            .arg(root.join("tests/jvm/NativeViewHostTest.kt"))
            .arg(root.join("tests/jvm/NativeModuleContextTest.kt"))
            .arg(root.join("tests/jvm/NativeViewOcclusionAndLifecycleTest.kt"))
            .arg(root.join("tests/jvm/NativeViewHostLifecycleTest.kt"))
            .arg(root.join("tests/jvm/NativeOcclusionTest.kt"))
            .arg(root.join("tests/jvm/NativeViewImages.kt"))
            .arg(root.join("app/src/main/java/exact/android/images/ImageResults.kt"))
            .arg(root.join("tests/jvm/NativeHandoffTest.kt"))
            .arg(root.join("tests/jvm/NativeViewHardeningTest.kt"))
            .arg(root.join("tests/jvm/NativeViewCoverTest.kt"))
            .arg(root.join("tests/jvm/NativeServiceTest.kt"))
            .arg(root.join("tests/jvm/Activity.kt"))
            .arg(root.join("tests/jvm/NativeStretchTest.kt"))
            .arg(root.join("tests/jvm/NativeHoleTest.kt"))
            .arg(root.join("tests/jvm/NamedGroupTest.kt"))
            .arg(root.join("tests/jvm/ReturnFocusTest.kt"))
            .arg(root.join("tests/jvm/SvgNameTest.kt"))
            .arg(root.join("tests/jvm/ToggleStateTest.kt"))
            .arg(root.join("tests/jvm/ElementActionsTest.kt"))
            .arg(root.join("tests/jvm/AccessSetsTest.kt"))
            .arg(root.join("tests/jvm/SpinbuttonTest.kt"))
            .arg(root.join("tests/jvm/ButtonValueTest.kt"))
            .output()
            .expect("invoke kotlinc for JVM tests");
        assert!(
            test_status.status.success(),
            "kotlinc tests failed:\nstdout: {}\nstderr: {}",
            tools::diagnostic(&test_status.stdout),
            tools::diagnostic(&test_status.stderr)
        );

        std::fs::remove_file(prod_classes.join("exact/android/ExactGradientsStubKt.class"))
            .unwrap();
        std::fs::remove_file(prod_classes.join("exact/android/AtomsStubKt.class")).unwrap();
        std::fs::remove_file(prod_classes.join("exact/android/FieldDecorationsStubKt.class"))
            .unwrap();
        std::fs::remove_file(prod_classes.join("exact/android/FieldToolbarStubKt.class")).unwrap();
        std::fs::remove_file(prod_classes.join("exact/android/MarkdownFieldStubKt.class")).unwrap();
        // D8 keeps field reads even when every backdrop has a null gradient.
        let plan = jdk
            .command("javap")
            .args(["-p", "-c"])
            .arg(prod_classes.join("exact/android/NativeViewBackdropKt.class"))
            .output()
            .expect("inspect the native backdrop without gradients");
        assert!(plan.status.success(), "{}", tools::diagnostic(&plan.stderr));
        let code = tools::diagnostic(&plan.stdout);
        assert!(
            !code.contains("BackdropLayer.getGradient:")
                && !code.contains("BackdropLayer.gradient:"),
            "the solid backdrop must not read a gradient"
        );
        // A keep rule for the setters of every view keeps a method that nothing calls. R8 drops
        // the unused private ones, and javap without -p leaves private code out.
        let mut calls = jdk.command("javap");
        calls.arg("-c");
        for entry in std::fs::read_dir(prod_classes.join("exact/android")).unwrap() {
            let class = entry.unwrap().path();
            if class.extension().is_some_and(|ext| ext == "class") {
                calls.arg(class);
            }
        }
        let calls = calls
            .output()
            .expect("inspect the calls of the native host");
        assert!(
            calls.status.success(),
            "{}",
            tools::diagnostic(&calls.stderr)
        );
        let calls = tools::diagnostic(&calls.stdout);
        assert!(calls.contains("Compiled from \"ExactNativeViewWire.kt\""));
        let removed = |class: &str| {
            let build = concat!(
                include_str!("../build.sh"),
                include_str!("../host-sources.sh")
            );
            [" ", "/"]
                .iter()
                .any(|before| build.contains(&format!("{before}{class}.class")))
        };
        let mut source = "";
        for line in calls.lines() {
            if let Some(file) = line.strip_prefix("Compiled from ") {
                source = file.trim_matches('"').trim_end_matches(".kt");
            }
            // A comment names the method, field or class that an instruction uses.
            let used = line
                .split_once("// ")
                .and_then(|(_, used)| used.split(' ').nth(1));
            if let Some(used) = used.and_then(|used| used.strip_prefix("exact/android/")) {
                let class = used.split(['.', ':']).next().unwrap();
                assert!(
                    !removed(class) || removed(&format!("{source}Kt")),
                    "{source} uses {used}, which build.sh removes before R8 runs"
                );
            }
        }
        let cp = std::env::join_paths([
            &test_classes,
            &prod_classes,
            &stub_classes,
            &kotlin_stdlib,
            &android_jar,
        ])
        .unwrap();
        let ordinals = [
            NativeEvent::Activate as u32,
            NativeEvent::Focus as u32,
            NativeEvent::Blur as u32,
            NativeEvent::Key as u32,
            NativeEvent::HoverEnter as u32,
            NativeEvent::HoverLeave as u32,
            NativeEvent::ControlChange as u32,
            NativeEvent::Load as u32,
            NativeEvent::Message as u32,
            NativeEvent::Submit as u32,
        ];
        let invoke = |values: &[u32]| {
            jdk.command("java")
                .arg("-cp")
                .arg(&cp)
                .arg("exact.android.NativeViewHostTest")
                .args(values.iter().map(u32::to_string))
                .output()
                .expect("invoke java")
        };
        let refuse = |values: &[u32], reason: &str| {
            let out = invoke(values);
            let stderr = tools::diagnostic(&out.stderr);
            assert!(
                out.status.code() == Some(1) && stderr.contains(reason),
                "NativeViewHostTest expected {reason}, got {}\nstdout: {}\nstderr: {stderr}",
                out.status,
                tools::diagnostic(&out.stdout)
            );
        };
        refuse(
            &[],
            "IllegalArgumentException: Expected ten NativeEvent ordinals from Rust",
        );
        let mut wrong = ordinals;
        wrong[0] = wrong[0].wrapping_add(1);
        refuse(
            &wrong,
            "AssertionError: wire ordinals match exact_scene::NativeEvent",
        );
        let run = invoke(&ordinals);
        let stdout = tools::diagnostic(&run.stdout);
        assert!(
            run.status.success()
                && stdout
                    .lines()
                    .any(|line| line == "NativeViewHostTest: all suites passed"),
            "NativeViewHostTest did not finish all suites:\nstdout: {stdout}\nstderr: {}",
            tools::diagnostic(&run.stderr)
        );
        super::video_playback::check(&kotlinc, &jdk, &scratch.0, &test_cp, &prod_classes);
    }
}

#[path = "native_views/contracts.rs"]
mod contracts;
