use super::*;

fn app_plan(name: &str) -> exact_plan::Plan {
    contract::compile_path_mapped(&crate::root().join(format!("apps/{name}/app.contract")))
        .unwrap()
        .0
}

#[test]
fn uikit_live_roles_and_separator_are_admitted_and_timer_is_still_refused() {
    use exact_scene::{Authored, Host, Item, Kind, Node, Producer, Role, Tables};

    let revision = |role: Role| {
        let mut tables = Tables {
            roots: vec![1],
            items: vec![Item {
                node: Node {
                    node: 1,
                    generation: 1,
                    kind: Kind::Text as u32,
                    ..Node::default()
                },
                children: vec![],
            }],
            ..Tables::default()
        };
        tables
            .sides
            .roles
            .insert(1, (Authored::new(1, role as u32, 0, 0), String::new()));
        Producer::new(1, 1).unwrap().next(tables).unwrap().unwrap()
    };
    assert_eq!(
        revision(Role::Timer).presentable(Host::Uikit).unwrap_err(),
        "uikit does not present timer (node 1); see scene/tables/scene.json"
    );
    revision(Role::Separator).presentable(Host::Uikit).unwrap();
    revision(Role::Status).presentable(Host::Uikit).unwrap();
    revision(Role::Alert).presentable(Host::Uikit).unwrap();
}

#[test]
fn field_submit_is_selected_only_for_an_authored_field_handler() {
    let field = r#"component App
  state value = ""
  action edit(text: string)
    value = text
  action submit
    value = ""
  view
    input value=value input=edit aria-label="Value"
"#;
    let bound = contract::compile(field).unwrap();
    let submitted = contract::compile(&format!("{} submit=submit\n", field.trim_end())).unwrap();
    let pad = format!("{} inputmode=\"numeric\"\n", field.trim_end());
    let pad_without_handler = contract::compile(&pad).unwrap();
    let pad_with_handler =
        contract::compile(&format!("{} submit=submit\n", pad.trim_end())).unwrap();
    let no_fields = contract::compile("component App\n  view\n    text \"Hello\"\n").unwrap();
    assert!(field_submit(&submitted));
    assert!(field_submit(&pad_with_handler));
    assert!(!field_submit(&pad_without_handler));
    assert!(native_hints(&pad_without_handler));
    assert!(!field_submit(&bound));
    assert!(!field_submit(&no_fields));
    assert!(!field_policy(&bound));
    assert!(!native_hints(&bound));
}

#[test]
fn image_hit_selection_follows_control_ancestry() {
    let nested = contract::compile(include_str!(
        "../tests/scene_admission/image-button.contract"
    ))
    .unwrap();
    assert!(image_control_hit(&nested));

    let siblings =
        contract::compile_path(&crate::root().join("apps/apple-images/app.contract")).unwrap();
    assert!(native(&siblings, "Image") && native(&siblings, "Button"));
    assert!(!image_control_hit(&siblings));
}

#[test]
fn hello_links_core_and_notes_links_only_its_admitted_capabilities() {
    for (app, expected) in [("hello", vec![]), ("notes", vec!["requests", "router"])] {
        let plan = app_plan(app);
        let (_, source) = swift(&plan.encode()).unwrap();
        let calls: Vec<_> = NAMES
            .iter()
            .filter(|name| source.contains(&format!("exact_links_{name}(links)")))
            .copied()
            .collect();
        assert_eq!(calls, expected, "{app}");
    }
}

#[test]
fn uikit_settings_link_follows_only_persisted_slots() {
    for (marker, required) in [(" persist", true), ("", false)] {
        let plan = contract::compile(&format!(
            "component App\n  state size = 12{marker}\n  view\n    text `Size ${{size}}`\n"
        ))
        .unwrap();
        let (header, source) = swift(&plan.encode()).unwrap();
        assert_eq!(source.contains("exact_links_settings(links)"), required);
        assert_eq!(header.contains("exact_links_settings("), required);
    }
}

fn list_plan(command: &str) -> Vec<u8> {
    let source = format!(
        r#"component App
  state count = 0
  action go
    count = count + 1
{command}  view
    column
      button "Go" press=go testId="go"
      list id="feed" virtualized=true width=180 height=80 estimated-item-height=20
        for i in range(81) key=i
          text `${{i}}` height=20 testId=`row-${{i}}`
"#
    );
    contract::compile(&source).unwrap().encode()
}

fn list_calls(source: &str) -> Vec<&str> {
    source
        .lines()
        .filter_map(|line| line.trim().strip_prefix("exact_links_"))
        .filter_map(|line| line.strip_suffix("(links)"))
        .filter(|name| matches!(*name, "lists" | "list_seek"))
        .collect()
}

fn check_list_calls(registry: &(String, String), expected: &[&str]) {
    assert_eq!(list_calls(&registry.1), expected);
    for name in ["lists", "list_seek"] {
        assert_eq!(
            registry
                .0
                .contains(&format!("void exact_links_{name}(void *);")),
            expected.contains(&name),
            "header declaration for {name}"
        );
    }
}

const ROW_SEEK: &str = "    scrollIntoView(\"feed\", 80)\n";

#[test]
fn list_seek_registry_emits_only_the_window_for_an_ordinary_list() {
    let plan = list_plan("");
    check_list_calls(&swift(&plan).unwrap(), &["lists"]);
}

#[test]
fn list_seek_registry_emits_the_window_before_the_seek() {
    check_list_calls(
        &swift(&list_plan(ROW_SEEK)).unwrap(),
        &["lists", "list_seek"],
    );
}

#[test]
fn list_seek_registry_emits_neither_row_for_hello() {
    let plan = contract::compile("component App\n  view\n    text \"Hello\"\n").unwrap();
    check_list_calls(&swift(&plan.encode()).unwrap(), &[]);
}

#[test]
#[should_panic(expected = "left: [\"lists\", \"list_seek\"]")]
fn list_seek_registry_seed_adds_seek_to_an_ordinary_list() {
    let registry = emit(&["lists", "list_seek"], false).unwrap();
    check_list_calls(&registry, &["lists"]);
}

#[test]
#[should_panic(expected = "left: [\"lists\"]")]
fn list_seek_registry_seed_adds_a_list_to_hello() {
    let registry = emit(&["lists"], false).unwrap();
    check_list_calls(&registry, &[]);
}

#[test]
#[should_panic(expected = "left: [\"list_seek\", \"lists\"]")]
fn list_seek_registry_seed_reverses_the_rows() {
    let registry = emit(&["list_seek", "lists"], false).unwrap();
    check_list_calls(&registry, &["lists", "list_seek"]);
}

#[test]
fn list_seek_registry_refuses_a_replacement_that_adds_a_seek() {
    use exact_apple_images::captured;
    use exact_apple_session as session;
    use exact_engine_api::{Acknowledgement, Answered, Engine, Event, Metrics, Question, Verdict};
    use session::links::{exact_links_create, list_seek, lists};

    fn seek_last_row<E: Engine>(engine: &mut E) {
        let find = |engine: &mut E, name: &str| {
            engine
                .sync(Question::Find {
                    test_id: name.into(),
                })
                .unwrap()
        };
        let first = engine.take_revision().unwrap().unwrap().header;
        assert_eq!(
            engine.acknowledge(Acknowledgement::new(
                first.session,
                first.revision,
                first.generation
            )),
            Verdict::Accepted
        );
        assert!(matches!(find(engine, "row-80"), Answered::Node(None)));
        let Answered::Node(Some(node)) = find(engine, "go") else {
            panic!("find the seek button");
        };
        assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        assert!(matches!(find(engine, "row-80"), Answered::Node(Some(_))));
        assert!(engine.take_revision().unwrap().is_some());
    }

    unsafe extern "C" fn measure(_: *const u8, _: usize, size: f32, _: f32, out: *mut Metrics) {
        *out = Metrics {
            width: size,
            height: size,
            baseline: size * 0.8,
        };
    }

    let original = list_plan("");
    let replacement = list_plan(ROW_SEEK);
    check_list_calls(&swift(&original).unwrap(), &["lists"]);
    type Row = unsafe extern "C" fn(*mut std::ffi::c_void);
    let load = |plan: &[u8], rows: &[Row], seek: bool| unsafe {
        let links = exact_links_create();
        for select in rows {
            select(links);
        }
        let raw = session::create::<true>(
            (plan.as_ptr(), plan.len()),
            1,
            390.,
            700.,
            17.,
            Some(measure),
            links,
        );
        let mut len = 0;
        let error = session::exact_session_error(raw, &mut len);
        let error = std::str::from_utf8(std::slice::from_raw_parts(error, len))
            .unwrap()
            .to_owned();
        let saw_revision = if seek {
            seek_last_row((&mut *raw.cast::<session::Session>()).engine().unwrap());
            true
        } else {
            let revision = session::exact_session_take(raw);
            session::exact_revision_release(revision);
            !revision.is_null()
        };
        session::exact_session_free(raw);
        (error, saw_revision)
    };
    let window: &[Row] = &[lists::select];
    let replaced_seek: &[Row] = &[list_seek::select, lists::select];
    for rows in [window, replaced_seek] {
        assert_eq!(load(&original, rows, false), (String::new(), true));
        assert_eq!(
            load(&replacement, rows, false),
            (
                "missing links: seek; supply these capability links".into(),
                false
            )
        );
    }
    assert_eq!(
        load(&replacement, &[lists::select, list_seek::select], true),
        (String::new(), true)
    );
    unsafe {
        let links = captured::exact_links_create();
        lists::select(links);
        captured::exact_links_list_seek(links);
        let raw = captured::both::plain_scroll(
            replacement.as_ptr(),
            replacement.len(),
            2,
            390.,
            700.,
            17.,
            Some(measure),
            links,
        );
        type Captured = session::captured_session::Session<captured::both::E>;
        seek_last_row((&mut *raw.cast::<Captured>()).engine().unwrap());
        captured::both::exact_session_free(raw);
    }
}

include!("archive_selection_tests.rs");

#[test]
fn unknown_admission_name_refuses_generation() {
    assert!(emit(&["unrecognised"], false).is_err());
}

#[test]
fn all_links_seed_is_refused_by_hello_selection() {
    let plan = app_plan("hello");
    let (_, expected) = swift(&plan.encode()).unwrap();
    let (_, seeded) = emit(NAMES, false).unwrap();
    assert_ne!(
        seeded, expected,
        "linking every capability must fail the same generated-source comparison"
    );
}

#[test]
fn route_free_presenter_omits_navigation_source() {
    let plan = app_plan("hello");
    let (_, source) = swift(&plan.encode()).unwrap();
    assert!(
        source.contains("func presentEntries() throws {}"),
        "route-free presenter still compiles navigation"
    );
}

#[test]
fn tab_roots_select_the_native_catalogue_without_property_hints() {
    let plan = contract::compile(include_str!("../tests/navigation/tab_roots.contract")).unwrap();
    assert!(swift_registry(&plan.encode()).unwrap().1);
    let check = |select: fn(&exact_plan::Plan) -> bool| {
        select(&plan)
            .then_some(())
            .ok_or("two tab roots need the native catalogue")
    };
    check(native_hints).unwrap();
    assert_eq!(
        check(authored_native_hints),
        Err("two tab roots need the native catalogue")
    );
    for app in ["hello", "notes"] {
        let plan = contract::compile_path(&crate::root().join(format!("apps/{app}/app.contract")))
            .unwrap();
        assert_eq!(native_hints(&plan), authored_native_hints(&plan), "{app}");
    }
}

#[test]
fn route_free_viewport_selects_its_adapter_without_navigation_chrome() {
    let plan = contract::compile(include_str!(
        "../tests/navigation/route_free_viewport.contract"
    ))
    .unwrap();
    assert!(viewport(&plan));
    assert!(!swift_registry(&plan.encode()).unwrap().1);
    let check = |selected| match selected {
        false => Ok(()),
        true => Err("a route-free viewport selected navigation chrome"),
    };
    check(navigation_chrome(&plan)).unwrap();
    assert_eq!(
        check(viewport(&plan)),
        Err("a route-free viewport selected navigation chrome")
    );
}

#[test]
fn unused_appearance_is_absent_from_hello_and_reached_by_notes() {
    for (app, wanted) in [("hello", false), ("notes", true)] {
        let plan = app_plan(app);
        assert_eq!(appearance(&plan), wanted, "{app}");
    }
    let z_stacked = contract::compile(
        "component App\n  view\n    box position=\"relative\" width=300 height=200\n      box position=\"absolute\" inset=0 width=300 height=200\n        text \"Back\"\n      column position=\"relative\" z-index=2 width=300 height=200\n        text \"Front\"\n",
    )
    .unwrap();
    assert!(appearance(&z_stacked));
    let static_only = contract::compile(
        "component App\n  view\n    box position=\"static\" width=300 height=200\n      text \"Plain\"\n",
    )
    .unwrap();
    assert!(!appearance(&static_only));
}

#[test]
fn navigation_and_ancestor_paint_are_selected_from_plan_records() {
    let marker =
        contract::compile("component App\n  view\n    text \"exact_links_router(\"\n").unwrap();
    assert!(!swift_registry(&marker.encode()).unwrap().1);
    let notes = contract::compile_path(&crate::root().join("apps/notes/app.contract")).unwrap();
    assert!(swift_registry(&notes.encode()).unwrap().1);
    assert!(appearance(&notes));
    assert!(
        !emits_paint(&notes),
        "foreground colour alone selects no ancestor paint"
    );
    let painted =
        contract::compile(include_str!("../tests/navigation/painted_toggle.contract")).unwrap();
    assert!(swift_registry(&painted.encode()).unwrap().1);
    assert!(emits_paint(&painted));
}

#[test]
fn device_box_paint_follows_the_plan_and_refuses_a_general_appearance_selection() {
    let apps = [
        ("hello", false),
        ("notes", false),
        ("apple-images", false),
        ("apple-list", false),
        ("apple-navigation", true),
    ];
    let plans: Vec<_> = apps
        .iter()
        .map(|(app, _)| {
            contract::compile_path(&crate::root().join(format!("apps/{app}/app.contract"))).unwrap()
        })
        .collect();
    let mismatches = |selected: fn(&exact_plan::Plan) -> bool| {
        apps.iter()
            .zip(&plans)
            .filter_map(|(&(app, wanted), plan)| (selected(plan) != wanted).then_some(app))
            .collect::<Vec<_>>()
    };
    assert_eq!(mismatches(emits_paint), Vec::<&str>::new());
    assert_eq!(mismatches(appearance), ["notes", "apple-images"]);
}

#[test]
fn hello_reaches_no_heading_adapter() {
    let plan = app_plan("hello");
    assert!(!heading(&plan));
}

#[test]
fn native_sources_follow_the_control_kinds_the_plan_reaches() {
    for (body, button, field) in [
        ("text \"Hello\"", false, false),
        ("button\n      text \"Action\"", true, false),
        ("input value=\"Value\" aria-label=\"Value\"", false, true),
    ] {
        let plan = contract::compile(&format!("component Test\n  view\n    {body}\n")).unwrap();
        assert_eq!(
            (native(&plan, "Button"), native(&plan, "Field")),
            (button, field)
        );
    }
}

#[test]
fn scroll_maintenance_follows_the_scroll_kind_admission() {
    for (body, scroll, hints) in [
        ("text \"Hello\"", false, false),
        ("scroll height=80\n      text \"Overflow\"", true, false),
        ("scroll height=8 scrollLeft=1\n      text \"A\"", true, true),
        ("scroll height=8 scrollTop=1\n      text \"B\"", true, true),
    ] {
        let plan = contract::compile(&format!("component Test\n  view\n    {body}\n")).unwrap();
        assert_eq!(native(&plan, "Scroll"), scroll);
        assert_eq!(native_hints(&plan), hints);
    }
}

#[test]
fn text_styles_link_for_authored_text_styles_and_headings() {
    for (app, expected) in [("hello", false), ("notes", true)] {
        let plan = contract::compile_path(&crate::root().join(format!("apps/{app}/app.contract")))
            .unwrap();
        assert_eq!(text_styles(&plan), expected, "{app}");
    }
    for (body, expected) in [
        ("text \"Hello\"", false),
        ("h1 \"Title\"", false),
        (
            "dialog id=\"sheet\"\n      header\n        text \"Title\" role=\"heading\"",
            true,
        ),
        ("h1 \"Title\" font-weight=600", true),
        ("text \"Medium\" font-weight=500", true),
        ("text \"Centered\" text-align=\"center\"", true),
        ("view direction=\"rtl\"\n      text \"Reading\"", true),
    ] {
        let plan = contract::compile(&format!("component App\n  view\n    {body}\n")).unwrap();
        assert_eq!(text_styles(&plan), expected, "{body}");
        assert!(style_refusals(&plan).is_empty(), "{body}");
    }
}
#[test]
fn unsupported_styles_are_all_refused_by_name() {
    let plan = contract::compile(
        "component App\n  view\n    text \"Label\" font-family=\"monospace\" overflow-wrap=\"normal\" opacity=0.5\n",
    )
    .unwrap();
    let refused = style_refusals(&plan);
    assert!(!refused.iter().any(|r| r.1 == "font_family"));
    assert!(refused.iter().any(|r| r.1 == "overflow_wrap"));
    assert!(!refused.iter().any(|r| r.1 == "opacity"));
    assert!(appearance_effects(&plan));
}

#[test]
fn a_heading_class_selects_styled_measurement() {
    let plan = contract::compile(
        "style Title\n  font-weight=600\ncomponent App\n  view\n    h1 \"Title\" class=Title\n",
    )
    .unwrap();
    assert!(text_styles(&plan));
}

#[test]
fn line_height_selects_optional_typography_without_changing_notes_or_hello() {
    for app in ["hello", "notes"] {
        let plan = contract::compile_path(&crate::root().join(format!("apps/{app}/app.contract")))
            .unwrap();
        assert!(!typography(&plan), "{app}");
    }
    for height in ["1.5", "\"40px\"", "\"normal\""] {
        let plan = contract::compile(&format!(
            "component App\n  view\n    text \"Ag\" line-height={height}\n"
        ))
        .unwrap();
        assert!(typography(&plan));
        assert!(style_refusals(&plan).is_empty());
    }
}

#[test]
fn protocol_links_preserve_the_walking_publisher() {
    let accepts = |source: &str| source.contains("exact_links_accessibility_walk(links)");
    for selected in [
        vec!["requests"],
        vec!["transport"],
        vec!["requests", "transport"],
    ] {
        let (_, source) = emit(&selected, true).unwrap();
        assert!(
            accepts(&source),
            "protocol links select a different scene publisher: {source}"
        );
    }
    let (_, seed) = emit(&["router"], true).unwrap();
    assert!(
        !accepts(&seed),
        "the presenter-link seed must be refused by the same publisher check"
    );
}

#[test]
fn native_metadata_and_appearance_follow_plan_records() {
    let prose = contract::compile(
        "component App:\n  view:\n    text \"Head, region, accent-color, color-scheme and Canvas\"\n",
    )
    .unwrap();
    assert!(!native(&prose, "Head"));
    assert!(!landmarks(&prose));
    assert!(!colour_scopes(&prose));
    assert!(kind_refusals(&prose, false).is_empty());

    let fixture = contract::compile(include_str!("../tests/scene_admission/app.contract")).unwrap();
    assert!(native(&fixture, "Head"));
    assert!(landmarks(&fixture));
    assert!(colour_scopes(&fixture));
    assert!(kind_refusals(&fixture, false).is_empty());
}

#[test]
fn a_non_image_product_refuses_the_live_image_constructor() {
    let symbols = "0000000100000040 T _exact_images_clock_shown_create_styled_inputs\n";
    assert_eq!(
        image_roots(symbols).unwrap(),
        ["exact_images_clock_shown_create"]
    );
}

#[test]
fn ordinary_bound_editors_use_the_existing_text_entry_without_a_policy_slot() {
    let required = |app| {
        let path = crate::root().join(format!("apps/{app}/app.contract"));
        field_policy(&contract::compile_path(&path).unwrap())
    };
    for app in [
        "hello",
        "apple-images",
        "apple-navigation",
        "apple-list",
        "notes",
    ] {
        assert!(!required(app), "{app} installed a field policy");
    }
    assert!(required("apple-fields"));
    let password = contract::compile(
        "component App\n  state saved = \"\"\n  action save(value: string)\n    saved = value\n  view\n    input type=\"password\" value=saved input=save aria-label=\"Password\"\n",
    )
    .unwrap();
    assert!(field_policy(&password));
}

#[test]
fn test_identifier_selection_reads_the_compiled_property() {
    for (attributes, expected) in [("", false), (" testId=\"a\"", true)] {
        let source = format!("component App\n  view\n    text \"testId\"{attributes}\n");
        let plan = contract::compile(&source).unwrap();
        assert_eq!(test_identifiers(&plan), expected);
    }
}

#[test]
fn accessibility_hidden_follows_the_hidden_state_binding() {
    for (body, selected) in [
        ("    text \"Hidden\" aria-hidden=true\n", false),
        ("    text \"aria-hidden\" testId=\"hidden\"\n", false),
        ("    scroll height=100 testId=\"scroll\"\n      text \"Visible\"\n", false),
        ("    row aria-hidden=concealed\n      text \"Leaf\"\n", true),
        (
            "    scroll height=100\n      row aria-hidden=concealed\n        text \"Leaf\"\n",
            true,
        ),
        (
            "    scroll height=100 role=\"group\" testId=\"group\"\n      row aria-hidden=concealed\n        text \"Leaf\" aria-hidden=false\n",
            true,
        ),
    ] {
        let source = format!("component App\n  state concealed = true\n  view\n{body}");
        let plan = contract::compile(&source).unwrap();
        assert_eq!(accessibility_hidden(&plan), selected, "{body}");
    }
}

#[test]
fn display_none_on_a_container_selects_hidden_projection() {
    for (body, hidden) in [
        ("text \"Leaf\" display=(off ? \"none\" : \"block\")", false),
        // The words of a flex text stand in a box of their own, so the text is a container.
        ("text \"Leaf\" display=(off ? \"none\" : \"flex\")", true),
        ("column display=\"flex\":\n      text \"Leaf\"", false),
        (
            "column display=(off ? \"none\" : \"flex\"):\n      text \"Leaf\"",
            true,
        ),
        (
            "view -exact-view-that-fits=\"horizontal\":\n      text \"Leaf\"\n      text \"L\"",
            true,
        ),
    ] {
        let source = format!("component App:\n  state off = false\n  view:\n    {body}\n");
        let plan = contract::compile(&source).unwrap();
        assert_eq!(accessibility_hidden(&plan), hidden, "{body}");
        if hidden {
            assert!(accessibility(&plan), "{body}");
        }
    }
}

#[test]
fn accessibility_hidden_follows_each_region_parent() {
    for (form, region) in [
        ("if", "if present"),
        ("for", "for index in range(2) key=index"),
    ] {
        let source = format!(
            "component App\n  state concealed = true\n  state present = true\n  view\n    row aria-hidden=concealed\n      {region}\n        text \"Leaf\"\n"
        );
        let mut plan = contract::compile(&source).expect("compile one region form");
        assert_eq!(plan.regions.len(), 1, "{form}");
        assert!(
            accessibility_hidden(&plan),
            "{form} needs hidden projection"
        );

        // Drop the region's parent edge without changing either authored node.
        assert!(plan.regions[0].parent.take().is_some(), "{form}");
        assert!(
            !accessibility_hidden(&plan),
            "{form} accepted the missing parent seed"
        );
    }
}

#[test]
fn a_self_hidden_prompt_field_needs_no_descendant_projection() {
    let plan = contract::compile(include_str!(
        "../tests/accessibility/self-hidden-prompt.contract"
    ))
    .expect("compile the self-hidden prompt");
    assert!(alerts(&plan));
    assert!(native(&plan, "Field"));
    assert!(!accessibility_hidden(&plan));
}

#[test]
fn prompt_adoption_is_selected_only_for_fields_inside_alerts() {
    check_prompt_fields(prompt_fields);
}

#[test]
#[should_panic(expected = "prompt adoption selection")]
fn a_field_beside_an_alert_cannot_select_prompt_adoption() {
    check_prompt_fields(|plan| alerts(plan) && native(plan, "Field"));
}

fn check_prompt_fields(select: impl Fn(&exact_plan::Plan) -> bool) {
    let check = |source, selected| {
        let plan = contract::compile(source).unwrap();
        assert!(alerts(&plan) && native(&plan, "Field"));
        assert_eq!(select(&plan), selected, "prompt adoption selection");
    };
    check(
        include_str!("../tests/accessibility/self-hidden-prompt.contract"),
        true,
    );
    check(
        include_str!("../tests/accessibility/field-beside-alert.contract"),
        false,
    );
    check(
        r#"component App
  state shown = true
  action save
    shown = false
  view
    dialog id="notice" role="alertdialog"
      text "Enter a value."
      if shown
        input aria-label="Prompt"
      button "Save" press=save command="close" commandfor="notice"
      button "Cancel" command="close" commandfor="notice"
"#,
        true,
    );
}

#[path = "access_selection_tests.rs"]
mod access;
#[path = "image_hit_selection_tests.rs"]
mod image_hit;
#[path = "outline_selection_tests.rs"]
mod outline;
#[path = "registry_selection_tests.rs"]
mod registry;
#[path = "suspension_selection_tests.rs"]
mod suspension;
#[path = "tier2_selection_tests.rs"]
mod tier2;

#[test]
fn status_bar_declarations_select_native_rows_without_a_router() {
    let selects = |attr| {
        let plan = contract::compile(&format!(
            "component App\n  state night = true\n  view\n    column {attr}\n"
        ))
        .unwrap();
        assert!(!navigation_chrome(&plan));
        native_hints(&plan)
            && exact_core_plan::native_tables::selection_for_native(&plan, false) != 0
    };
    assert!(!selects(""));
    assert!(!selects("status-bar-animation=\"fade\""));
    assert!(selects("status-bar-style=\"auto\""));
    assert!(selects(
        "status-bar-style=(night ? \"light-content\" : \"dark-content\")"
    ));
    assert!(selects("system-bars-hidden=false"));
    assert!(selects(r#"-exact-defer-system-gestures="bottom""#));
    assert!(selects("system-bars-hidden=night"));
}
