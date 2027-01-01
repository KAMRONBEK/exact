use super::*;
use exact_plan::{Code, Opcode, Stdlib, Value};
use std::{collections::BTreeSet, path::Path};

#[path = "admission_drawing_tests.rs"]
mod admission_drawing_tests;
#[path = "admission_tests.rs"]
mod admission_tests;
#[path = "code_pool_tests.rs"]
mod code_pool_tests;
#[path = "component_frame_tests.rs"]
mod component_frame_tests;
#[path = "computed_tests.rs"]
mod computed_tests;
#[path = "../../core-link/src/style.rs"]
mod dynamic_style;
#[path = "../../core-link/src/grid.rs"]
mod grid;
#[path = "inspection_tests.rs"]
mod inspection_tests;
#[path = "paint_tests.rs"]
mod paint_tests;
#[path = "schema_wire_tests.rs"]
mod schema_wire_tests;

/// The dynamic loader's links, for this crate's own tests.
pub(crate) const DYNAMIC: Links = Links {
    decoder: Decoder::with_timer_delays(u32::MAX, true, true).with_functions(),
    product: None,
    clipboard: Some(admit_clipboard::<true>),
    opcodes: exact_core_eval::supports,
    property_mask: PAINT_ORDER
        | VIEWPORT_MINIMA
        | PROPERTY_WORDS
        | LISTS
        | UNREAD_ROWS
        | GUARD_CALLS
        | DISPLAY_TOGGLE
        | OPTIONAL_DISPLAY
        | NATIVE_BAR
        | TABS
        | WINDOWS
        | SCROLL_ACTIONS
        | TIMERS,
    style_column: Some(StyleColumn::Web),
    uikit_row_inset: None,
    layout: Some(exact_core_layout::driver_all_without_inline),
    body: Bodies {
        admits: None,
        lower: exact_core_eval::lower,
    },
    run: Some(exact_core_eval::run),
    styles: Some(&StyleUnit {
        borders: Some(exact_core::layout_seam::read_border),
        block: Some(unsupported_blocks::<true>),
        display_scope: Some(style_in_scope::<true, true, 2>),
        grid: Some(grid::LINK),
        offsets: Some(&OFFSET_BASES),
        math: Some(dynamic_style::math::attach),
        font_math: Some(dynamic_style::math::resolve_font),
        typography: Some(exact_core_layout::with_text_fit),
        insets: Some(exact_core::layout_seam::enable_insets),
        named: Some(NAMED_STYLES),
        metric: Some(dynamic_style::metric),
        baked: Some(baked::prepare_with::<{ GUARD_CALLS | DISPLAY_TOGGLE | OPTIONAL_DISPLAY }>),
        paint: Some(
            const {
                &paint::loader_with::<{ UNREAD_ROWS | GUARD_CALLS }, true>()
                    .rotation_checks::<{ presentation::ROTATION_GUARDS }, true>()
                    .with_scale_origin()
            },
        ),
        parse: dynamic_style::parse,
        line_height: Some(LineHeights::with_theme(dynamic_style::parse)),
        bind: Some(bind_painted_style),
    }),
    routes: Some(ROUTES),
    regions: Some(KEYED_REGIONS.with_descriptions()),
    clips: Some(chosen_clips::<true>()),
    data: Some(
        &SOURCES
            .with_members()
            .with_visit_inputs()
            .with_failures()
            .with_mutation_owners()
            .with_viewport()
            .with_host_facts()
            .with_page(),
    ),
    fetches: None,
    theme: Some(THEME),
    columns: Some(&COLUMNS),
    native: Some(const { &native_tables::NativeTables::select::<{ u8::MAX }>() }),
};

pub(crate) fn admit(plan: &Plan) -> Result<Admission, String> {
    DYNAMIC.admit(plan)
}

pub(crate) fn boot(plan: &Plan, session_id: u64, space: Constraints) -> Result<Session, String> {
    boot_selected(plan, session_id, space, "/", 0.0, DYNAMIC)
}

#[test]
fn mounted_handlers_keep_distinct_programs_across_slot_pages() {
    use exact_plan::{EventKind, SlotsId};
    let mut source = String::from(
        r#"component App
  state total = 0
  action set(n: number)
    total = n
  action add(n: number)
    total = total + n
  view
    column
      button "Set" press=set(5) testId="set"
"#,
    );
    for _ in 0..exact_core::slot::PAGE_SIZE {
        source.push_str("      text \"gap\"\n");
    }
    source.push_str("      button \"Add\" press=add(total + 2) testId=\"add\"\n");
    let plan = contract::compile(&source).unwrap();
    let mut session = boot(&plan, 1, Constraints::new(20480, 40960)).unwrap();
    let set = session.target("set").unwrap();
    let add = session.target("add").unwrap();
    assert!(add.slot - set.slot >= exact_core::slot::PAGE_SIZE as u32);
    let stale = exact_core::SlotId {
        generation: add.generation + 1,
        ..add
    };
    assert_eq!(session.node_site(stale), None);
    for (site, want) in [(set, 5.), (add, 12.), (add, 26.), (set, 5.)] {
        session.dispatch(site, EventKind::Press, None).unwrap();
        assert_eq!(session.slot(SlotsId(0)), Some(&Value::Number(want)));
    }
}

fn inspect(
    p: &Plan,
    lookup: impl Fn(&str) -> Option<Lower>,
    scan: &mut code::Scan,
    links: Links,
) -> Result<Admission, String> {
    inspect_selected::<true, { u32::MAX }, false>(
        p.into(),
        lookup,
        Links::admission_host,
        scan,
        links,
        |_, _| {},
    )
}

fn hello() -> Plan {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/hello/app.contract");
    Plan::decode(&contract::compile_path(&path).unwrap().encode()).unwrap()
}

#[test]
fn list_seeks_leave_element_reveals_in_order_with_field_commands() {
    let plan = contract::compile(
        "component App:\n  state count = 0\n  view:\n    text `Count ${count}`\n",
    )
    .unwrap();
    let mut session = boot(&plan, 1, Constraints::new(640, 640)).unwrap();
    let command = |name: &str, n: usize| (name.to_owned(), vec![Value::Number(0.); n]);
    let focus = command("focus", 1);
    let reveal = command("scrollIntoView", 4);
    let seek = command("scrollIntoView", 7);
    let blur = command("blur", 0);
    session.restore_commands(vec![
        focus.clone(),
        seek.clone(),
        reveal.clone(),
        blur.clone(),
    ]);
    let seeks = session.drain_command_overloads(|name, n| name == "scrollIntoView" && n == 7);
    assert_eq!(seeks, [seek]);
    assert_eq!(session.drain_commands(), [focus, reveal, blur]);
}

#[test]
fn a_page_table_requires_explicit_admission_even_without_tail_opcodes() {
    let plan = contract::compile(
        "component App:\n  resource feed = fetch() pages c: string next p => none limit 3 as shape string\n  view:\n    text \"ready\"\n",
    ).unwrap();
    let links = Links {
        property_mask: DYNAMIC.property_mask | CONTROLS,
        ..DYNAMIC
    };
    assert!(links.admit(&plan).is_err());

    let key = "table.resource_pages";
    assert!(support::lookup(key).is_none());
    let pages = Links {
        property_mask: links.property_mask | PAGINATED,
        data: Some(const { &SOURCES.with_pages() }),
        ..links
    };
    assert!(pages.lookup::<0>()(key).is_none());
    let admission = pages.admit(&plan).unwrap();
    assert_eq!(admission.used.get(key), Some(&1));
    assert!(!admission.missing.contains_key(key));
}

#[test]
fn seeded_opcode_claim_is_refused_by_translation() {
    let mut p = Plan::decode(
        &contract::compile(
            "type R = {\n  x: string,\n}\ncomponent App:\n  resource r = items() as shape R\n  view:\n    text \"hi\"\n",
        )
        .unwrap()
        .encode(),
    )
    .unwrap();
    let start = p.code.len();
    // An opcode refused by a restricted link set, then claimed without a matching lowerer.
    p.code.to_mut().extend([
        Opcode::CurrentResource as u8,
        0,
        0,
        0,
        0,
        Opcode::Return as u8,
    ]);
    p.bindings.to_mut()[0].expr = Code {
        offset: start as u32,
        len: 6,
    };
    let plan = Plan::decode(&p.encode()).unwrap();
    let without = Links {
        opcodes: |name| name != "CurrentResource" && exact_core_eval::supports(name),
        ..DYNAMIC
    };
    let report = without.admit(&plan).unwrap();
    assert_eq!(
        report.missing,
        Counts::from([("opcode.CurrentResource".into(), 1)])
    );
    // Links that claim the opcode while their lowerer refuses it: admission accepts an opcode
    // by the links' names, and translation refuses the body.
    let claimed = Links {
        opcodes: |name| name == "CurrentResource" || exact_core_eval::supports(name),
        body: Bodies {
            admits: None,
            lower: |bytes| {
                if bytes.first() == Some(&(Opcode::CurrentResource as u8)) {
                    Err("translation lacks opcode.CurrentResource".into())
                } else {
                    exact_core_eval::lower(bytes)
                }
            },
        },
        ..DYNAMIC
    };
    assert!(inspect(
        &plan,
        support::lookup,
        &mut code::Scan::default(),
        Links {
            styles: None,
            regions: None,
            ..claimed
        }
    )
    .unwrap()
    .missing
    .is_empty());
    let reason = translate::scene::<{ u32::MAX }>(
        &plan,
        Constraints::new(640, 640),
        support::lookup,
        claimed,
        false,
        &translate::mount_order(&plan, claimed.regions),
    )
    .err();
    assert_eq!(
        reason.as_deref(),
        Some("translation lacks opcode.CurrentResource")
    );
}

const APPKIT_WHEEL_KEYS: &str =
    "prop.navigationHistory handlers.event.wheel handlers.event.historyswipe";

#[test]
fn writing_tools_follow_the_selected_reader_and_repairs_stay_in_tools() {
    assert_eq!(
        catalog::PROPS
            .iter()
            .any(|&(_, name)| name == "writingTools"),
        crate::support::WRITING_SUGGESTIONS
    );
    for key in ["prop.writingTools", "prop.writingSuggestions"] {
        assert_eq!(
            crate::lists::repair_for(key).is_some(),
            !cfg!(exact_core_product)
        );
    }
}

#[test]
fn schema_entries_have_one_disposition_and_no_stale_positive_rows() {
    use exact_core::style_ir::StylePropId;
    let format: serde_json::Value =
        serde_json::from_str(include_str!("../../../plan/tables/format.json")).unwrap();
    let p = hello();
    let mut keys = BTreeSet::new();
    for (kind, group) in [
        ("opcode", "opcodes"),
        ("stdlib", "stdlib"),
        ("table", "tables"),
        ("header", "header"),
    ] {
        for row in format[group].as_array().unwrap() {
            assert!(keys.insert(format!("{kind}.{}", row["name"].as_str().unwrap())));
        }
    }
    for (kind, schema) in [
        ("node", catalog::NODES),
        ("style", catalog::STYLES),
        ("prop", catalog::PROPS),
    ] {
        for &(id, name) in schema {
            assert!(keys.insert(ordinal(kind, schema, id)));
            assert_eq!(catalog::name(schema, id), Some(name));
        }
    }
    keys.extend(["pool.code", "pool.strings", "pool.data"].map(String::from));
    for op in Opcode::ALL {
        assert!(keys.contains(&format!("opcode.{op:?}")));
    }
    for f in Stdlib::ALL {
        assert!(keys.contains(&format!("stdlib.{}", f.name())));
    }
    let sections = p.section_counts();
    let known: BTreeSet<_> = keys
        .iter()
        .map(String::as_str)
        .filter(|key| key.starts_with("table.") || key.starts_with("pool."))
        .collect();
    assert_eq!(
        sections
            .iter()
            .map(|(key, _)| *key)
            .collect::<BTreeSet<_>>(),
        known
    );
    // The corpus independently inventories active field values and derived constructs.
    keys.extend(
        include_str!("../tests/census.tsv")
            .lines()
            .filter_map(|line| {
                let mut columns = line.split('\t');
                (columns.next()? == "used").then(|| columns.next().unwrap().to_owned())
            })
            .filter(|key| support::keys().any(|name| name == key)),
    );
    let source = include_str!("../tests/fixtures/declared-source.contract");
    let plan = contract::compile(source).unwrap();
    let plan = Plan::decode(&plan.encode()).unwrap();
    let fixture = Links {
        fetches: Some(exact_core_fetch::FETCHES),
        ..DYNAMIC
    }
    .admit(&plan)
    .unwrap();
    assert!(fixture.missing.is_empty(), "{:?}", fixture.missing);
    for key in ["fetches.document", "mutations.mode.parallel"] {
        assert_eq!(fixture.used.get(key), Some(&1), "{key}");
        keys.insert(key.into());
    }
    let transfer = contract::compile(
        r#"component App:
  state label = "Bay & Ridge"
  resource receipt = preview() with escapeHtml(label) as shape string else empty()
  state x = 0
  action settled:
    x = 0
  action measured(w: number, h: number, pw: number, ph: number):
    x = w
  action released(dx: number, dy: number, scale: number, vx: number, vy: number, vs: number):
    x = dx
  view:
    main keyboardgeometrychange=settled:
      list height=120 scrollend=settled:
        text receipt
      link href="/detail" draggable=true dragstart=settled dragend=settled dataTransfer=DataTransfer(text=label, type="x-exact/thread", data=label):
        text label
      row dropAccept="x-exact/thread" dragenter=settled dragover=settled dragleave=settled drop=settled:
        text "Move here"
      column overflow="hidden":
        column id="photo" width="100%" height="100%" box-sizing="border-box":
          column transformDragFor="photo" transformgeometry=measured transformrelease=released
"#,
    )
    .unwrap();
    let transfer = Plan::decode(&transfer.encode()).unwrap();
    let transfer = DYNAMIC.admit(&transfer).unwrap();
    assert!(transfer.missing.is_empty(), "{:?}", transfer.missing);
    for key in [
        "resources.context",
        "stdlib.escapeHtml",
        "handlers.event.scrollend",
        "handlers.event.keyboardgeometrychange",
        "handlers.event.transformgeometry",
        "handlers.event.dragstart",
        "handlers.event.dragend",
        "handlers.event.dragenter",
        "handlers.event.dragover",
        "handlers.event.dragleave",
        "handlers.event.drop",
    ] {
        assert_eq!(transfer.used.get(key), Some(&1), "{key}");
        keys.insert(key.into());
    }
    // Exercise declarative typed routing metadata rows and commands (`LLP 1212`, `LLP 1212.000`).
    let route_src = r#"
enum Sort = Top
routes nav:
  home "/" split Home width=300 minWidth=600
    sheet "/s" modal Sheet detents="medium"
    full "/f" fullscreen Full
    compact "/c" modal-on-compact Compact
    item "/i/:id: uint" ?flag: bool = false & offset: int = 0 & sort: Sort = Top & q: string = "" Item window=reuse
      when ok else redirect home
    page "/p/:slug" render=build pages=["intro"] Page
    cached "/cached/:slug" render=cached pages=["intro"] Page
  redirect "/old/:id: uint" -> item status=301
component App
  state ok = true
  action goOut(id: number)
    openWindow(path("item", id))
  action quit
    close()
  view
    main navigationKey=`${top(nav).id}`
      button press=quit
        text "Close"
      outlet
component Home
  view
    text "Home"
component Sheet
  view
    text "Sheet"
component Full
  view
    text "Full"
component Compact
  view
    text "Compact"
component Item
  props
    id: number
  view
    text `${id}`
component Page
  props
    slug: string
  view
    text slug
"#;
    let route_plan = Plan::decode(&contract::compile(route_src).unwrap().encode()).unwrap();
    let route_adm = DYNAMIC.admit(&route_plan).unwrap();
    assert!(route_adm.missing.is_empty(), "{:?}", route_adm.missing);
    keys.extend(
        route_adm
            .used
            .keys()
            .filter(|k| support::keys().any(|name| name == k.as_str()))
            .cloned(),
    );
    let peers = contract::compile(
        "routes nav:\n  tab feed \"/\"\n    newest \"/new\" peer\ncomponent App:\n  view:\n    main:\n      outlet\ncomponent Feed:\n  view:\n    text \"Feed\"\n",
    )
    .unwrap();
    let peers = DYNAMIC.admit(&peers).unwrap();
    assert!(peers.missing.is_empty(), "{:?}", peers.missing);
    let peer = "routes.presentation.peer";
    assert_eq!(peers.used.get(peer), Some(&1));
    keys.insert(peer.into());
    let poll_src = r#"
type Reading = {
  timestamp: number,
}
component App:
  state count = 0
  resource reading = readClock() with count as shape Reading else empty() transient
  action tick:
    count = count + 1
  task changed key=1:
    change(tick)
  task frameBeat mount:
    every(frame, tick)
  task retry key=count:
    after(count + 1, tick)
  view:
    column contextmenu=tick:
      text `${count}/${reading.timestamp}`
"#;
    let mut poll_plan = contract::compile(poll_src).unwrap();
    poll_plan.slots[0].persist = true;
    let source_index = poll_plan
        .sources
        .iter()
        .position(|row| poll_plan.str(row.name) == "readClock")
        .unwrap();
    let mut poll_builder = exact_plan::builder::PlanBuilder::from_plan(poll_plan);
    let reading = exact_plan::generated::ResourcesId(0);
    poll_builder.set_resource_initial(reading, &Value::record(vec![Value::Number(0.0)]));
    poll_builder.set_resource_initial_args(reading, &[Value::Number(0.0)]);
    poll_builder.module(
        exact_plan::generated::SourcesId(source_index as u32),
        ("fixture", "@fixture/meters"),
        "readClock",
        false,
        true,
        "always",
        "",
        r#"{"takes":[],"default":{"timestamp":0},"poll":{"option":"period","default":5},"samples":{"rate":1000}}"#,
    );
    poll_builder.set_resource_reader(reading, true);
    let poll_plan = Plan::decode(&poll_builder.finish().unwrap().encode()).unwrap();
    let clock = &poll_plan.resources[0];
    assert_eq!((clock.args.len, clock.context), (1, 1));
    const LITERAL_TIMERS: Decoder = Decoder::new(TIMERS, false);
    let literals = Links {
        decoder: LITERAL_TIMERS,
        ..DYNAMIC
    };
    assert_eq!(
        literals.admitted_tables_mask() & exact_plan::table_id::TIMER_MASK,
        0
    );
    assert!(literals.admit(&poll_plan).is_err());
    let poll_adm = DYNAMIC.admit(&poll_plan).unwrap();
    assert_eq!(poll_adm.used.get("table.timer_delays"), Some(&1));
    assert_eq!(poll_adm.used.get("resources.context"), Some(&1));
    assert_eq!(poll_adm.used.get("resources.transient"), Some(&1));
    assert!(poll_adm.missing.is_empty(), "{:?}", poll_adm.missing);
    keys.extend(
        poll_adm
            .used
            .keys()
            .filter(|k| support::keys().any(|name| name == k.as_str()))
            .cloned(),
    );
    let refresh_src = r#"
component App:
  state busy = false
  action reload:
    busy = true
    haptic("success")
  view:
    scroll refresh=reload refreshing=busy height=200:
      text "Feed"
"#;
    let refresh_plan = Plan::decode(&contract::compile(refresh_src).unwrap().encode()).unwrap();
    let refresh_adm = DYNAMIC.admit(&refresh_plan).unwrap();
    assert!(refresh_adm.missing.is_empty(), "{:?}", refresh_adm.missing);
    keys.extend(
        refresh_adm
            .used
            .keys()
            .filter(|k| support::keys().any(|name| name == k.as_str()))
            .cloned(),
    );
    let popover = contract::compile(
        r#"component App:
  state count = 0
  action show:
    showPopover("options", source="anchor")
    togglePopover("options", source="anchor", sourceRect=DOMRect(x=count, y=32, width=64, height=18))
  action hide:
    hidePopover("options")
  action changed:
    count = count + 1
  action measure(w: number, h: number):
    count = w + h
  action observe(e: IntersectionObserverEntry):
    count = e.intersectionRatio
  action cut(truncated: bool):
    count = 0
  view:
    column resize=measure intersect=observe:
      text "Meaning" line-clamp=2 truncationchange=cut
      button id="anchor" press=show:
        text "Open"
      column id="options" popover="auto" toggle=changed:
        button press=hide:
          text "Close"
"#,
    )
    .unwrap();
    let popover = DYNAMIC
        .admit_on(AdmissionHost::AppKit, &popover, |_, _| {})
        .unwrap();
    assert!(popover.missing.is_empty(), "{:?}", popover.missing);
    let toggles = |view: &str| {
        let action = "component App:\n  state seen = \"\"\n  action changed(e: ToggleEvent):\n    seen = e.newState\n";
        let plan = contract::compile(&format!("{action}  view:\n    column:\n{view}")).unwrap();
        let admitted = DYNAMIC.admit_on(AdmissionHost::UIKit, &plan, |_, _| {});
        admitted.unwrap().missing
    };
    let search = r#"      header:
        input type="search" aria-label="Find" toggle=changed
"#;
    assert!(toggles(search).is_empty(), "{:?}", toggles(search));
    let list = "      column popover=\"auto\" toggle=changed:\n        text \"Open\"\n";
    assert!(toggles(list).contains_key("handlers.toggle-target"));
    let apple_keys = [
        "command.showPopover",
        "command.togglePopover",
        "command.hidePopover",
        "handlers.event.toggle",
        "handlers.event.resize",
        "handlers.event.intersect",
        "handlers.event.truncationchange",
    ];
    for key in apple_keys {
        assert_eq!(popover.used.get(key), Some(&1), "{key}");
        keys.insert(key.into());
    }
    let local_keys = admission_drawing_tests::local_drawing_rows();
    keys.extend(local_keys.map(String::from));
    keys.insert("command.setMode".into());
    let mut positive = BTreeSet::new();
    let stale: Vec<_> = support::keys().filter(|key| !keys.contains(*key)).collect();
    assert!(stale.is_empty(), "stale support declarations {stale:?}");
    for key in support::keys() {
        assert!(
            positive.insert(key.to_owned()),
            "duplicate support declaration {key}"
        );
    }
    positive.extend(
        Opcode::ALL
            .into_iter()
            .filter(|op| exact_core_eval::handler(*op).is_some())
            .map(|op| format!("opcode.{op:?}")),
    );
    positive.insert("opcode.Call".into());
    positive.insert("table.mutation_failures".into());
    positive.insert("table.page_targets".into());
    positive.insert("table.functions".into());
    positive.insert("table.time_zones".into());
    positive.insert("table.scalar_counts".into());
    positive.insert("table.send_keys".into());
    positive.insert("table.skipped_lists".into());
    positive.extend(
        Stdlib::ALL
            .into_iter()
            .filter(|f| exact_core_eval::calls::handler(*f).is_some())
            .map(|f| format!("stdlib.{}", f.name())),
    );
    let pan = ["handlers.event.pan", "handlers.event.pancancel"];
    keys.insert("command.setLocale".into());
    keys.extend(pan.map(String::from));
    keys.extend(APPKIT_WHEEL_KEYS.split_whitespace().map(String::from));
    for host in [
        AdmissionHost::AppKit,
        AdmissionHost::UIKit,
        AdmissionHost::Gtk,
        AdmissionHost::AndroidCanvas,
        AdmissionHost::Portable,
    ] {
        let lookup = DYNAMIC.target_lookup::<{ UNREAD_ROWS | STATEFUL }>(host);
        let mut classified = Admission::default();
        for k in &keys {
            let supported = match k.strip_prefix("opcode.") {
                Some(name) => (DYNAMIC.opcodes)(name),
                None => lookup(k).is_some(),
            };
            classified.count(k.clone(), 1, supported);
        }
        for key in [
            "style.r",
            "style.stroke_width",
            "style.stroke_opacity",
            "style.stroke_dashoffset",
        ] {
            if cfg!(any(not(exact_core_product), exact_vectors)) {
                assert!(matches!(lookup(key), Some(Lower::Paint(_))), "{key}");
            } else {
                assert!(lookup(key).is_none(), "{key}");
            }
        }
        let mut expected = positive.clone();
        if host != AdmissionHost::UIKit {
            for key in local_keys {
                expected.remove(key);
            }
        }
        assert!(expected.remove("style.writing_mode"));
        expected.extend(support::LOCALIZED.iter().copied().map(String::from));
        if matches!(host, AdmissionHost::UIKit | AdmissionHost::AndroidCanvas)
            && cfg!(any(
                not(exact_core_product),
                all(exact_native, exact_video_policy)
            ))
        {
            expected.insert("prop.audiovisualBackgroundPlaybackPolicy".into());
        }
        let apple = matches!(host, AdmissionHost::UIKit | AdmissionHost::AppKit);
        if cfg!(any(not(exact_core_product), exact_vectors)) {
            let drawn = matches!(lookup("style.transform"), Some(Lower::Paint(_)));
            assert_eq!(
                drawn,
                (matches!(host, AdmissionHost::Gtk | AdmissionHost::AndroidCanvas) || apple)
                    && cfg!(not(exact_core_product))
            );
        } else {
            expected.remove("style.transform");
            assert!(lookup("style.transform").is_none());
        }
        if apple || host == AdmissionHost::AndroidCanvas {
            expected.extend(pan.map(String::from));
        }
        if apple {
            assert!(matches!(lookup("style.transition"), Some(Lower::Paint(_))));
        } else {
            assert!(matches!(lookup("style.transition"), Some(Lower::Metadata)));
        }
        if matches!(host, AdmissionHost::Portable | AdmissionHost::Gtk) {
            for key in [
                "style.background_image",
                "style.field_sizing",
                "style.layout_transition",
            ] {
                assert!(expected.remove(key), "{key}");
                assert!(lookup(key).is_none(), "{key}");
            }
            // A GTK window turns a box, and the portable preview does not.
            for key in ["style.rotate", "style.rotate_axis"] {
                let turns = host == AdmissionHost::Gtk;
                assert_eq!(lookup(key).is_some(), turns, "{key}");
                assert!(turns || expected.remove(key), "{key}");
            }
        } else {
            assert!(matches!(
                lookup("style.field_sizing"),
                Some(Lower::Style(StylePropId::FIELD_SIZING))
            ));
            for key in [
                "style.background_image",
                "style.layout_transition",
                "style.rotate",
            ] {
                assert!(matches!(lookup(key), Some(Lower::Paint(_))), "{key}");
            }
            assert!(matches!(lookup("style.rotate_axis"), Some(Lower::Metadata)));
        }
        assert!(matches!(
            lookup("style.control_size"),
            Some(Lower::Style(StylePropId::CONTROL_SIZE))
        ));
        for key in ["style.cursor", "style.font_smoothing"] {
            // The table of an AppKit build draws both, whichever host asks.
            if host == AdmissionHost::AppKit || cfg!(exact_host_appkit) {
                assert!(matches!(lookup(key), Some(Lower::Paint(_))), "{key}");
            } else {
                assert_eq!(lookup(key), Some(Lower::Metadata), "{key}");
            }
        }
        if host == AdmissionHost::AppKit {
            assert!(matches!(
                lookup("style.press_haptic"),
                Some(Lower::Paint(_))
            ));
        } else if host != AdmissionHost::UIKit {
            assert_eq!(lookup("style.press_haptic"), Some(Lower::Metadata));
        }
        if host != AdmissionHost::UIKit {
            for key in ["style.filter", "style.text_shadow", "style.scroll_behavior"] {
                if host == AdmissionHost::AppKit && key == "style.scroll_behavior" {
                    assert_eq!(lookup(key), Some(Lower::Metadata));
                    continue;
                }
                // The Android canvas blurs images and shades the text of a label.
                if host == AdmissionHost::AndroidCanvas && key != "style.scroll_behavior"
                    || host == AdmissionHost::AppKit && key == "style.text_shadow"
                {
                    assert!(matches!(lookup(key), Some(Lower::Paint(_))), "{key}");
                    continue;
                }
                assert!(expected.remove(key), "{key}");
                assert_eq!(lookup(key), None, "{key}");
            }
            if !apple && cfg!(any(not(exact_core_product), exact_native)) {
                let scrolls = [
                    "style.scroll_timeline_name",
                    "style.scroll_timeline_axis",
                    "style.view_timeline_name",
                    "style.view_timeline_axis",
                    "style.view_timeline_inset",
                ];
                let follows = [
                    "style.animation_timeline",
                    "style.animation_range",
                    "style.timeline_scope",
                    "style.drag_timeline",
                ];
                // Android and GTK follow a drag but no scroller.
                let drags = !matches!(host, AdmissionHost::AndroidCanvas | AdmissionHost::Gtk);
                for key in (scrolls.iter()).chain(follows.iter().filter(|_| drags)) {
                    let key = *key;
                    assert!(expected.remove(key), "{key}");
                    assert_eq!(lookup(key), None, "{key}");
                }
            }
        }
        let stop = "style.scroll_snap_stop";
        if apple || matches!(host, AdmissionHost::AndroidCanvas | AdmissionHost::Gtk) {
            assert_eq!(
                lookup(stop),
                Some(Lower::Style(StylePropId::SCROLL_SNAP_STOP))
            );
        } else {
            assert!(expected.remove(stop));
            assert_eq!(lookup(stop), None);
        }
        if apple || matches!(host, AdmissionHost::AndroidCanvas | AdmissionHost::Gtk) {
            assert!(expected.insert("prop.decorations".into()));
        } else {
            assert!(expected.remove("style.caret_color"));
        }
        if host == AdmissionHost::AndroidCanvas {
            assert!(expected.insert("prop.screencapture".into()));
        }
        let mobile = matches!(host, AdmissionHost::AndroidCanvas | AdmissionHost::UIKit);
        if mobile {
            assert!(expected.insert("prop.screenbrightness".into()));
        }
        let apple_canvas = apple || host == AdmissionHost::AndroidCanvas;
        if apple_canvas {
            assert!(expected.insert("prop.textAxis".into()));
            assert!(expected.insert("prop.atomFaces".into()));
            assert!(expected.insert("table.sounds".into()));
        }
        assert!(lookup("style.text_decoration_color").is_some());
        let offset = matches!(host, AdmissionHost::AndroidCanvas | AdmissionHost::Portable);
        assert_eq!(lookup("style.text_underline_offset").is_some(), offset);
        assert!(offset || expected.remove("style.text_underline_offset"));
        let start = "style.animation_start_time";
        let starts = apple_canvas || host == AdmissionHost::Gtk;
        assert_eq!(lookup(start).is_some(), starts);
        assert!(starts || expected.remove(start));
        for key in [
            "style.text_stroke_color",
            "style.text_stroke_width",
            "style.max_text_size",
            "style.content_transition",
            "style.font_variant_caps",
            "style.symbol_variant",
            "style.symbol_effect",
            "style.symbol_scale",
            "style.symbol_color_rendering_mode",
            "style.symbol_variable_value_mode",
            "style.symbol_value",
            "style.allows_tightening",
        ] {
            assert_eq!(lookup(key).is_some(), apple, "{key}");
            assert!(apple || expected.remove(key), "{key}");
        }
        if host == AdmissionHost::UIKit && crate::support::KEYBOARD_CONTEXT {
            assert!(expected.insert("prop.keyboardContext".into()));
        }
        if host == AdmissionHost::UIKit && crate::support::KEYBOARD_ACCESSORY {
            assert!(expected.insert("prop.keyboardAccessory".into()));
        }
        if apple && crate::support::WRITING_SUGGESTIONS {
            assert!(expected.insert("prop.writingTools".into()));
            assert!(expected.insert("prop.writingSuggestions".into()));
        }
        for key in ["stdlib.rangeFrame", "stdlib.scrollMetrics"]
            .into_iter()
            .chain(crate::support::POINT_KEYS)
        {
            expected.remove(key);
            let reads = apple && !crate::support::POINT_KEYS.contains(&key)
                || host == AdmissionHost::Gtk
                || host == AdmissionHost::AndroidCanvas && key != "stdlib.rangeFrame";
            assert_eq!(lookup(key).is_some(), reads, "{key}");
            if reads {
                expected.insert(key.into());
            }
        }
        if host != AdmissionHost::AppKit {
            let reads = |key: &str| match host {
                AdmissionHost::UIKit => true,
                AdmissionHost::AndroidCanvas => {
                    matches!(
                        key,
                        "handlers.event.resize"
                            | "handlers.event.toggle"
                            | "handlers.event.truncationchange"
                    )
                }
                _ => false,
            };
            for key in apple_keys.into_iter().filter(|key| !reads(key)) {
                assert!(expected.remove(key), "{key}");
                assert!(lookup(key).is_none(), "{key}");
            }
            if host != AdmissionHost::UIKit {
                assert!(expected.remove("style.resize"));
                assert!(lookup("style.resize").is_none());
            } else {
                assert!(matches!(lookup("style.resize"), Some(Lower::Metadata)));
            }
            let contains = "style.overscroll_behavior_y";
            if host == AdmissionHost::Gtk {
                assert!(lookup(contains).is_some());
            } else {
                assert!(expected.remove(contains));
                assert!(lookup(contains).is_none());
            }
        } else {
            if cfg!(any(not(exact_core_product), exact_native)) {
                expected.extend(APPKIT_WHEEL_KEYS.split_whitespace().map(String::from));
            }
            if cfg!(any(not(exact_core_product), exact_host_appkit)) {
                expected.insert("prop.scrollerStyle".into());
            }
            if cfg!(any(not(exact_core_product), exact_mac_type_select)) {
                expected.insert("prop.typeSelect".into());
            }
            assert!(matches!(lookup("style.resize"), Some(Lower::Metadata)));
        }
        if cfg!(exact_confirm_leave)
            && matches!(
                host,
                AdmissionHost::AppKit | AdmissionHost::UIKit | AdmissionHost::Portable
            )
        {
            expected.insert("prop.confirmLeave".into());
        }
        if cfg!(exact_kept_mutations) {
            assert!(expected.insert("table.kept_mutations".into()));
        }
        assert!(expected.insert("table.restoration_state".into()));
        assert!(expected.insert("table.dials".into()));
        if apple || matches!(host, AdmissionHost::AndroidCanvas | AdmissionHost::Gtk) {
            assert!(expected.insert("table.surface_colors".into()));
        }
        if host == AdmissionHost::Portable {
            for edge in ["top", "right", "bottom", "left"] {
                assert!(expected.remove(&format!("style.scroll_margin_{edge}")));
                assert!(expected.remove(&format!("style.scroll_padding_{edge}")));
            }
        }
        for prop in catalog::PROPS {
            if lookup(&format!("prop.{}", prop.1)) == Some(Lower::Metadata) {
                a_note_needs_no_link(host, prop.0);
            }
        }
        assert_eq!(classified.used.len(), keys.len());
        assert_eq!(
            classified.missing.keys().cloned().collect::<BTreeSet<_>>(),
            keys.difference(&expected).cloned().collect(),
            "appkit={}, uikit={}, gtk={}",
            host == AdmissionHost::AppKit,
            host == AdmissionHost::UIKit,
            host == AdmissionHost::Gtk
        );
    }
}

/// A product links no part for a property that the host only notes, so the smallest one admits it,
/// also in a branch.
fn a_note_needs_no_link(host: AdmissionHost, prop: u16) {
    let mut plan = contract::compile(
        r#"component App:
  state open = true
  view:
    column:
      input aria-label="First" testId="first"
      if open:
        input aria-label="Second" testId="second"
"#,
    )
    .unwrap();
    let mut links = DYNAMIC;
    links.property_mask = 0;
    links.columns = None;
    let missing = |plan: &Plan| {
        let admitted = links.admit_linked_on::<false, { STATEFUL | STYLED }>(host, plan, |_, _| {});
        admitted.unwrap().missing
    };
    let before = missing(&plan);
    for b in plan.bindings.to_mut() {
        if b.is_prop(exact_schema::PropId::TestId) {
            b.id = prop;
        }
    }
    assert_eq!(missing(&plan), before, "property {prop}");
}

#[test]
fn image_errors_require_a_provider_and_an_image_target() {
    let source = r#"component App:
  state result = ""
  action failed(message: string):
    result = message
  view:
    column:
      image "https://example.com/photo.png" error=failed
      text result
"#;
    let image = contract::compile(source).unwrap();
    let mut images = DYNAMIC;
    images.property_mask |= IMAGES;
    let mut driver = images;
    driver.property_mask |= IMAGE_ERRORS;
    let iframe = contract::compile(&source.replace("image \"", "iframe src=\"")).unwrap();
    let file = source.replace(
        "image \"https://example.com/photo.png\"",
        "input type=\"file\" aria-label=\"Import\"",
    );
    let file = contract::compile(&file).unwrap();
    let canvas = source.replace("image \"", "canvas surface=meter() aria-label=\"");
    let canvas = contract::compile(&canvas).unwrap();
    for (host, links) in [
        (AdmissionHost::UIKit, DYNAMIC),
        (AdmissionHost::AppKit, DYNAMIC),
        (AdmissionHost::Gtk, DYNAMIC),
        (AdmissionHost::Portable, driver),
        (AdmissionHost::AndroidCanvas, images),
        (AdmissionHost::AndroidCanvas, driver),
    ] {
        let inspect = |plan: &Plan| links.admit_on(host, plan, |_, _| {}).unwrap();
        let accepted = inspect(&image);
        assert_eq!(accepted.used.get("handlers.event.error"), Some(&1));
        assert!(!accepted.missing.contains_key("handlers.event.error"));
        assert!(!accepted.missing.contains_key("handlers.error-target"));
        assert_eq!(
            inspect(&iframe).missing.get("handlers.error-target"),
            Some(&1)
        );
        let refused = inspect(&file).missing;
        assert_eq!(
            refused.contains_key("handlers.file-error"),
            host == AdmissionHost::Portable
        );
        assert!(!refused.contains_key("handlers.error-target"));
        let draws = host != AdmissionHost::Portable;
        assert_eq!(
            inspect(&canvas)
                .missing
                .contains_key("handlers.error-target"),
            !draws
        );
    }
    for (host, links) in [
        (AdmissionHost::Portable, DYNAMIC),
        (AdmissionHost::Portable, images),
    ] {
        let refused = links.admit_on(host, &image, |_, _| {}).unwrap();
        assert_eq!(refused.missing.get("handlers.event.error"), Some(&1));
    }
    #[cfg(exact_file_error)]
    {
        let target = source.replace(
            "image \"https://example.com/photo.png\" error=failed",
            "column dropAccept=\"image/*\" drop=receive error=failed:\n        text \"Drop here\"",
        ).replace("  view:", "  action receive(e: DragEvent):\n    result = e.files.length.toString()\n  view:");
        let drop = contract::compile(&target).unwrap();
        for plan in [&file, &drop] {
            let android = DYNAMIC
                .admit_on(AdmissionHost::AndroidCanvas, plan, |_, _| {})
                .unwrap();
            assert!(!android.missing.contains_key("handlers.event.error"));
        }
    }
    // A player brings the event to an app without images.
    let player = contract::compile(&source.replace("image \"", "video \"")).unwrap();
    for (plan, refused) in [(&image, !IMAGE_NODES), (&player, false)] {
        let android = DYNAMIC
            .admit_on(AdmissionHost::AndroidCanvas, plan, |_, _| {})
            .unwrap();
        assert_eq!(
            android.missing.contains_key("handlers.event.error"),
            refused
        );
    }
}

#[test]
fn census_and_lowering_counts_charge_each_reference_to_a_shared_body() {
    let mut p = hello();
    let one = p.bindings.get(0).unwrap();
    for n in [8, 64] {
        p.bindings.to_mut().resize(n, one);
        p.nodes.to_mut()[0].bindings.len = n as u32;
        // Both the census and the literal check recognize a scalar directly.
        let mut scan = code::Scan::default();
        let probes = std::cell::Cell::new(0);
        let lookup = |key: &str| {
            if key == "prop.text" {
                probes.set(probes.get() + 1);
            }
            support::lookup(key)
        };
        let usage = inspect(&p, lookup, &mut scan, DYNAMIC).unwrap().used;
        assert_eq!(usage["opcode.Str"], n);
        assert_eq!(usage["opcode.Return"], n);
        assert_eq!(usage["prop.text"], n);
        // One support check and one lowering lookup for the shared property.
        assert!(
            probes.get() <= 2,
            "{} probes for {n} bindings",
            probes.get()
        );
        assert_eq!(scan.instructions, 0);
        p.each_code(&mut |c| scan.walk(p.code(c), |_| {}));
        assert!(
            scan.instructions > 0,
            "walking every scalar again exceeds the binding budget"
        );
    }
}

#[test]
fn request_and_timer_features_follow_active_plan_fields() {
    let source = r#"type Result = {
  value: string,
}

source get() -> Result:
  url "https://requests.example/read"

component App:
  state tick = 0
  resource result = get() as shape Result
  action advance:
    tick = tick + 1
  task beat mount:
    every(1000, advance)
  view:
    text result.value
"#;
    let inspect = |source: &str| {
        let plan = contract::compile(source).unwrap();
        admit(&Plan::decode(&plan.encode()).unwrap()).unwrap().used
    };
    let plain = inspect(source);
    let request = source.replace(
        "read\"\n",
        "read\"\n  method \"POST\"\n  header \"X-Client\" \"page\"\n  body json\n  pointer \"/value\"\n",
    );
    let active =
        inspect(&request.replace("task beat mount:\n", "task beat when tick < 2 key=tick:\n"));
    for feature in [
        "fetches.method",
        "fetches.headers",
        "fetches.body",
        "fetches.pointer",
        "timers.gate",
        "timers.key",
    ] {
        assert_eq!(plain.get(feature), None, "plain {feature}");
        assert_eq!(active.get(feature), Some(&1), "active {feature}");
    }
}

/// Boot takes admission only from the plan it admitted: counts are held with the plan and
/// links that made them, so a plan whose kernel schema digest differs is refused at
/// admission as at a direct boot, and the admitted plan is the one that boots.
#[test]
fn boot_takes_admission_only_from_the_plan_it_admitted() {
    let p = crate::PlanRef::new(hello());
    let admitted = Admitted::<true, { u32::MAX }>::new(&p, DYNAMIC).unwrap();
    let mut other = Plan::clone(&p);
    other.kernel_schema_digest ^= 1;
    let space = Constraints::new(640, 640);
    let refused = boot_linked::<true, { u32::MAX }>(&other, 1, space, "/", 0., DYNAMIC);
    let why = refused.err().expect("the changed digest is refused");
    assert!(why.contains("schema digest"), "{why}");
    let refused = Admitted::<true, { u32::MAX }>::new(&other, DYNAMIC);
    assert_eq!(refused.err().as_deref(), Some(why.as_str()));
    assert!(std::ptr::eq(admitted.plan(), &*p));
    admitted.boot(1, space, "/", 0.).unwrap();
}

#[test]
fn chained_and_resource_guarded_computed_styles_admit_and_refuse_open_arms() {
    let source = r##"type Status = {
  ready: bool,
}

source status() -> Status:
  url "https://status.example/read"

component App:
  state stage = 0
  derive active = stage != 0
  resource state_res = status() as shape Status
  view:
    view background-color=(stage == 0 ? "#111111" : stage < 2 ? "#222222" : "#333333"):
      text "ok" color=(active ? "#444444" : "#555555")
      text "res" color=(pending(state_res) ? "#666666" : failed(state_res) ? "#777777" : "#888888")
"##;
    let plan = Plan::decode(&contract::compile(source).unwrap().encode()).unwrap();
    let report = Links {
        fetches: Some(exact_core_fetch::FETCHES),
        ..DYNAMIC
    }
    .admit(&plan)
    .unwrap();
    assert!(report.missing.is_empty(), "{:?}", report.missing);

    // An open computed paint expression is now admitted dynamically, while an open
    // unsupported style (such as overflow-x) is still refused as style-binding.computed.
    let open = r##"component App
  state stage = 0
  state custom = "#999999"
  view
    view background-color=(stage == 0 ? "#111111" : custom)
"##;
    let open_plan = Plan::decode(&contract::compile(open).unwrap().encode()).unwrap();
    let open_report = admit(&open_plan).unwrap();
    assert!(open_report.missing.is_empty(), "{:?}", open_report.missing);

    let refused_open = r##"component App
  state stage = 0
  state custom = "visible"
  view
    view overflow-x=(stage == 0 ? "hidden" : custom)
"##;
    let refused_plan = Plan::decode(&contract::compile(refused_open).unwrap().encode()).unwrap();
    let refused_report = admit(&refused_plan).unwrap();
    assert_eq!(
        refused_report.missing.get("style-binding.computed"),
        Some(&1),
        "{:?}",
        refused_report.missing
    );

    // web-fixture/viewport-pointer is now admitted whole and boots cleanly.
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../apps/web-fixture/viewport-pointer/app.contract");
    let vp = Plan::decode(&contract::compile_path(&path).unwrap().encode()).unwrap();
    let vp_report = admit(&vp).unwrap();
    assert!(vp_report.missing.is_empty(), "{:?}", vp_report.missing);
    let space = Constraints::new(640, 640);
    boot_linked::<true, { u32::MAX }>(&vp, 1, space, "/", 0., DYNAMIC).unwrap();
}

/// LLP 1172.008.001, Delivery 1: `wakelock` is admitted only where a consumer of the wake
/// result is linked and the target delivers it.
#[test]
fn wakelock_is_admitted_only_beside_a_linked_consumer() {
    let plan = contract::compile(
        "component App\n  state on = true\n  view\n    column wakelock=(on ? \"screen\" : \"none\")\n      text \"a\"\n",
    )
    .unwrap();
    assert!(wakelock_required(&plan));
    for (name, host) in SCREEN_HOSTS {
        for linked in [false, true] {
            let links = DYNAMIC.with_wakelock(linked);
            let missing = links
                .admit_on(host, &plan, |_, _| {})
                .unwrap()
                .missing
                .contains_key("prop.wakelock");
            let admitted = linked && support::WAKE_ROWS && host != AdmissionHost::Gtk;
            assert_eq!(missing, !admitted, "{name} linked={linked}");
        }
    }
    check_screen_column(crate::vocab::PropId::Wakelock, support::WAKE_ROWS);
}

#[test]
fn each_host_answers_what_an_element_asks_of_the_window() {
    for (request, key) in [
        ("screencapture=\"none\"", "prop.screencapture"),
        ("screenbrightness=1", "prop.screenbrightness"),
    ] {
        let source = format!("component App\n  view\n    column {request}\n      text \"a\"\n");
        let plan = contract::compile(&source).unwrap();
        assert!(window_requests_required(&plan));
        for (name, host) in SCREEN_HOSTS {
            let missing = DYNAMIC.admit_on(host, &plan, |_, _| {}).unwrap().missing;
            let admitted = support::WINDOW_REQUESTS
                && (host == AdmissionHost::AndroidCanvas
                    || (key == "prop.screenbrightness" && host == AdmissionHost::UIKit));
            assert_eq!(!missing.contains_key(key), admitted, "{name} {key}");
        }
    }
    check_screen_column(
        crate::vocab::PropId::Screencapture,
        support::WINDOW_REQUESTS,
    );
}

const SCREEN_HOSTS: [(&str, AdmissionHost); 5] = [
    ("UIKit", AdmissionHost::UIKit),
    ("hostless", AdmissionHost::Portable),
    ("AppKit", AdmissionHost::AppKit),
    ("Android", AdmissionHost::AndroidCanvas),
    ("GTK", AdmissionHost::Gtk),
];

fn check_screen_column(prop: crate::vocab::PropId, available: bool) {
    let column = prop as u16;
    assert!(support::carried(column).is_none());
    assert_eq!(
        support::held_kind(column),
        available.then_some(exact_core::scene_delta::columns::Kind::Str)
    );
}

#[test]
fn clip_rule_needs_a_literal_on_a_vector_node() {
    let inspect = |body: &str| {
        let plan = contract::compile(&format!(
            "component App:\n  state rule = \"evenodd\"\n  view:\n    {body}\n"
        ))
        .unwrap();
        DYNAMIC
            .admit_on(AdmissionHost::AppKit, &plan, |_, _| {})
            .unwrap()
            .missing
    };
    let svg = |rule| {
        format!(
            r#"svg width=24 height=24 viewBox="0 0 24 24" clip-rule="nonzero":
      path d="M0 0H1V1Z" clip-rule={rule}"#
        )
    };
    let accepted = inspect(&svg(r#""evenodd""#));
    assert!(accepted.is_empty(), "{accepted:?}");
    for body in [svg("rule"), r#"view clip-rule="nonzero""#.into()] {
        let missing = inspect(&body);
        assert_eq!(
            missing.get("value.style.clip_rule"),
            Some(&1),
            "{missing:?}"
        );
    }
}

#[test]
fn bundled_actions_borrow_the_validated_pool_through_dispatch() {
    use exact_plan::{ActionsId, SlotsId};
    const TABLES: u128 = DYNAMIC.inspection_tables::<{ u32::MAX }>();
    let mut plan = contract::compile(
        r#"component App
  state n = 0
  action add
    n = n + 1
  action reset
    n = 0
  view
    text "Ready"
"#,
    )
    .unwrap();
    plan.data.to_mut().extend(Value::Number(7.).to_bytes());
    let bytes: &'static [u8] = plan.encode().leak();
    let input = PlanInput::decode_mapped::<TABLES>(bytes).unwrap();
    let admitted = Admitted::<true, { u32::MAX }>::new(input, DYNAMIC).unwrap();
    let decoded = admitted.plan();
    assert!(bytes.as_ptr_range().contains(&decoded.code.as_ptr()));
    assert!(bytes.as_ptr_range().contains(&decoded.data.as_ptr()));
    assert!(decoded.strings.is_lent());
    assert!(decoded
        .strings
        .iter()
        .all(|s| bytes.as_ptr_range().contains(&s.as_ptr())));
    assert!(decoded.nodes.is_lent() && !decoded.bindings.is_lent());
    assert_eq!(decoded.encode(), bytes);
    plan.each_code(&mut |range| {
        assert_eq!(decoded.code(range), plan.code(range));
    });
    let mut session = admitted
        .boot(1, Constraints::new(20480, 40960), "/", 0.)
        .unwrap();
    drop(admitted);
    for (id, expected) in [(0, 1.), (0, 2.), (1, 0.), (0, 1.)] {
        session.action(ActionsId(id), &[]).unwrap();
        assert_eq!(session.slot(SlotsId(0)), Some(&Value::Number(expected)));
    }

    let pc = plan.actions[1].body.offset as usize;
    plan.code.to_mut()[pc] = u8::MAX;
    for offset in [pc as u32, plan.code.len() as u32, u32::MAX] {
        plan.actions[1].body.offset = offset;
        let bad: &'static [u8] = plan.encode().leak();
        let expected = PlanInput::decode::<TABLES>(bad).err().unwrap();
        assert_eq!(
            PlanInput::decode_mapped::<TABLES>(bad).err(),
            Some(expected)
        );
    }
}

#[test]
fn decoded_input_rechecks_the_selected_mask_and_any_detached_plan() {
    use exact_plan::table_id::ALL_MASK;
    type Product = Admitted<true, { u32::MAX }>;
    const TABLES: u128 = DYNAMIC.inspection_tables::<{ u32::MAX }>();
    let bytes = hello().encode();
    let input = PlanInput::decode::<TABLES>(&bytes).unwrap();
    let mut copy = input.plan().clone();
    PlanRef::make_mut(&mut copy).bindings.to_mut()[0].expr.len = u32::MAX;
    let refused = Product::new(copy, DYNAMIC).err().unwrap();
    assert!(refused.contains("invalid format-7 plan"), "{refused}");
    let admitted = Product::new(input, DYNAMIC).unwrap();
    assert_eq!(admitted.used(), &DYNAMIC.admit(&hello()).unwrap().used);
    let mut extracted = PlanInput::decode::<TABLES>(&bytes).unwrap().into_plan();
    PlanRef::make_mut(&mut extracted).nodes.to_mut()[0].parent =
        Some(exact_plan::NodesId(u32::MAX));
    assert!(Product::new(extracted, DYNAMIC).is_err());

    let mut bad = hello();
    bad.kernel_schema_digest ^= 1;
    let wrong_schema = PlanInput::decode::<TABLES>(&bad.encode()).unwrap();
    assert!(Product::new(wrong_schema, DYNAMIC)
        .err()
        .unwrap()
        .contains("schema digest"));
    let pc = bad.binding(exact_plan::BindingsId(0)).expr.offset as usize;
    bad.code.to_mut()[pc] = u8::MAX;
    assert!(matches!(
        PlanInput::decode::<TABLES>(&bad.encode()),
        Err(exact_plan::PlanError::BadCode { .. })
    ));

    let pages = contract::compile(
        r#"type Page = { token: string? }
source feed(c: string?) -> Page:
  url "https://requests.example/feed"
component App:
  resource rows = feed(c) pages c: string next p => p.token limit 2
  view:
    text "Feed"
"#,
    )
    .unwrap()
    .encode();
    assert!(PlanInput::decode::<TABLES>(&pages).is_err());
    let wide = PlanInput::decode::<ALL_MASK>(&pages).unwrap();
    let expected = DYNAMIC.admit(wide.plan()).err().unwrap();
    assert!(expected.contains("resource_pages"), "{expected}");
    assert_eq!(Product::new(wide, DYNAMIC).err(), Some(expected));
}

#[test]
fn departure_alone_needs_no_pane_requests() {
    let plan = contract::compile(
        r#"
routes nav:
  home "/" Home:
    edit "/edit" Editor
component App:
  view:
    main navigationKey=`${top(nav).id}`:
      outlet
component Home:
  view:
    text "Home"
component Editor:
  view:
    column -exact-confirm-leave=true:
      text "Draft"
"#,
    )
    .unwrap();
    let session = boot(&plan, 1, Constraints::new(20480, 40960)).unwrap();
    let (routes, _) = session.route().unwrap();
    assert!(session.split_panes(routes).requests.is_none());
}

#[test]
fn input_keeps_caret_affinity_separate_from_selection_direction() {
    for (wire, direction, affinity) in [
        ("upstream", "none", "upstream"),
        ("downstream", "none", "downstream"),
        ("none", "none", "automatic"),
        ("backward", "backward", "automatic"),
    ] {
        let Value::Record(fields) =
            input_record(&Value::str("a"), false, [1, 1], wire, "", None, false)
        else {
            panic!()
        };
        assert_eq!(fields[4].as_str(), Some(direction));
        assert_eq!(fields[9].as_str(), Some(affinity));
    }
}
