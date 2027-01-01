//! `host.ios.updates` in a release and in the record of what it linked.
use super::*;
use core_product::{Own, Selected};
use exact_core_link::Reach;
use exact_plan::Plan;

#[path = "../../../../plan/build/product.rs"]
#[allow(dead_code)]
mod product;

fn app(condition: &str) -> Plan {
    contract::compile(&format!(
        "component App:\n  state count = 1\n  view:\n    column padding-top=24:\n      text ({condition} ? \"Today\" : \"Away\")\n"
    ))
    .unwrap()
}

/// The generated links and the record of a release of `plan`.
fn release(plan: &Plan, any: bool) -> (String, BuildRecord) {
    let mut own = Selected::of(&BuildAction::LinkOwn(Own::Core));
    own.config.any_expression = any;
    let (mut header, mut registry) = (String::new(), String::new());
    own.register(
        plan,
        None,
        false,
        false,
        false,
        false,
        &mut header,
        &mut registry,
    )
    .unwrap();
    let record = BuildRecord::new(b"release", None, own.delivery.take().unwrap());
    (own.links.take().unwrap(), record)
}

fn missing(record: &BuildRecord, plan: &Plan) -> usize {
    let mut count = 0;
    record.each_missing(plan, |_| count += 1).unwrap();
    count
}

#[test]
fn seeded_the_setting_links_every_reader_that_an_expression_needs() {
    let plan = app("count == 1");
    let (own, any) = (release(&plan, false).0, release(&plan, true).0);
    assert_eq!(
        own,
        exact_core_link::emit_uikit(&plan, false, false, false, false).unwrap()
    );
    let selected = product::Selection::fixed(&any);
    let readers = [
        ("functions", selected.functions),
        ("scalars", selected.scalars),
        ("zones", selected.zones),
        ("dates", selected.dates),
        ("send_keys", selected.send_keys),
        ("shared_derives", selected.shared_derives),
    ];
    for (name, linked) in readers {
        assert!(linked, "{name}");
    }
    use exact_plan::code_links::{FILE_SIZES, FULL_DATES};
    for marker in [FULL_DATES, FILE_SIZES, "with_timer_delays("] {
        assert!(any.contains(marker), "{marker}");
        assert!(!own.contains(marker), "{marker}");
    }
    assert!(any.contains("update_lengths::parse"));
    assert!(!own.contains("update_lengths::parse"));
    // The full style parser stays out of a release.
    assert!(any.contains("lower: exact_core_eval::lower"));
    assert!(!any.contains("exact_core_link::"));
}

#[test]
fn the_length_reader_trims_only_css_whitespace() {
    let plan = app("count == 1");
    let padding = plan
        .bindings
        .iter()
        .find(|b| b.written && b.kind == exact_plan::BindingKind::Style)
        .unwrap();
    let accepts = |s: &str| {
        exact_core_plan::update_lengths::parse(&plan, &padding, &exact_plan::Value::from(s))
            .is_some()
    };
    assert!(accepts(
        "\t\ncalc(\u{c}env( safe-area-inset-top\r) + 8px ) "
    ));
    for s in [
        "\u{b}1px",
        "env(safe-area-inset-top\u{b})",
        "calc(\u{b}50% + 8px)",
        "calc(50% + 8px\u{b} )",
        "2rem\u{a0}",
    ] {
        assert!(!accepts(s), "{s:?}");
    }
}

#[test]
fn the_length_reader_matches_the_linker_for_each_edge_and_leaves_other_math_closed() {
    let (_, record) = release(&app("count == 1"), true);
    for (property, value, covered) in [
        ("top", "env(safe-area-inset-top)", true),
        ("padding-right", "env(safe-area-inset-right)", true),
        (
            "margin-bottom",
            "calc(8px + env(safe-area-inset-bottom))",
            true,
        ),
        ("left", "calc(env(safe-area-inset-left) - 1px)", true),
        ("width", "calc(50% - 5px)", true),
        ("max-height", "1.5rem", true),
        ("padding-top", "2em", true),
        ("margin-left", "-10%", true),
        ("width", "calc(-50% - 10px)", true),
        ("padding-top", "calc(-50% + 8px)", true),
        ("padding-top", "calc(0% - 10px)", true),
        ("padding-top", "calc(50% + 0px)", true),
        ("padding-top", "calc(50% - 0px)", true),
        ("padding-top", "calc(50% + -5px)", true),
        ("padding-top", "calc(env(safe-area-inset-top) + 0px)", false),
        ("top", "calc(0px + env(safe-area-inset-top))", false),
        ("height", "calc(25vh + 8px)", false),
    ] {
        let source = format!(
            "component App:\n  view:\n    column {property}=\"{value}\":\n      text \"Today\"\n"
        );
        let plan = contract::compile(&source).unwrap();
        let row = plan
            .bindings
            .iter()
            .find(|b| b.kind == exact_plan::BindingKind::Style && b.written)
            .unwrap();
        let literal = exact_core_plan::literal_value(&plan, &row).unwrap();
        let read = exact_core_plan::update_lengths::parse(&plan, &row, &literal);
        assert_eq!(read.is_some(), covered, "{source} {read:?}");
        let mut missing = Vec::new();
        record
            .each_missing_style(&plan, |name, _| missing.push(name))
            .unwrap();
        assert_eq!(missing.is_empty(), covered, "{source} {missing:?}");
    }
}

#[test]
fn seeded_a_record_names_every_instruction_and_misses_one_that_is_left_out() {
    let plan = app("count == 1");
    let next = app("count > 0 && count < 3");
    assert_eq!(missing(&release(&plan, false).1, &next), 1);
    let mut record = release(&plan, true).1;
    assert_eq!(missing(&record, &next), 0);
    assert!(record.links.bodies.is_empty());
    let names = &mut record.links.any_expression.as_mut().unwrap().instructions;
    let at = names.binary_search(&"opcode.Lt".to_owned()).unwrap();
    names.remove(at);
    assert_eq!(missing(&record, &next), 1);
}

#[test]
fn a_record_leaves_out_instructions_whose_table_the_build_cannot_read() {
    let names = |plan| Reach::instructions(plan);
    let plain = names(&app("count == 1"));
    assert!(plain.is_sorted());
    let absent = ["opcode.HasMoreResource"];
    for name in absent {
        assert!(!plain.contains(&name.to_owned()), "{name}");
    }
    for op in exact_plan::Opcode::ALL {
        let name = exact_core_link::instruction(op, None);
        let table = op.requires_pages() || absent.contains(&name.as_str());
        let call = op == exact_plan::Opcode::Call;
        assert_eq!(plain.contains(&name), !table && !call, "{name}");
    }
    // The compiler writes the functions that take a callback as instructions.
    let calls: Vec<_> = exact_plan::Stdlib::ALL
        .into_iter()
        .filter(|&f| {
            let name = exact_core_link::instruction(exact_plan::Opcode::Call, Some(f));
            !plain.contains(&name)
        })
        .map(|f| f.name())
        .collect();
    assert_eq!(calls, ["map", "filter", "querySelectorAll", "sharedFiles"]);
}

/// An update can share an action body where the build's plan has none.
#[test]
fn an_update_can_call_an_action_that_the_build_does_not_share() {
    let steps: String = (0..16).map(|i| format!("    let n{i} = {i}\n")).collect();
    let app = |steps: &str| {
        contract::compile(&format!(
            "component App:\n  state count = 1\n  action add:\n{steps}    count = count + 1\n  action more:\n    add()\n  view:\n    button \"More\" press=more\n"
        ))
        .unwrap()
    };
    let (links, record) = release(&app(""), true);
    // The core that checks the kinds of an update also runs a direct call.
    assert!(links.contains(exact_plan::code_links::KINDS));
    assert_eq!(missing(&record, &app(&steps)), 0);
}

#[test]
fn the_setting_takes_one_spelling() {
    let read = |updates: serde_json::Value| {
        let mut manifest = contract::Manifest::default();
        manifest.json = serde_json::json!({"host": {"ios": {"updates": updates}}});
        manifest.updates_use_any_expression("ios")
    };
    assert_eq!(read(serde_json::json!({"expressions": "any"})), Ok(true));
    for wrong in [
        serde_json::json!({"expressions": true}),
        serde_json::json!({"expressions": "any", "styles": "any"}),
        serde_json::json!({}),
        serde_json::json!("any"),
    ] {
        let why = read(wrong).unwrap_err();
        assert!(why.starts_with("host.ios.updates takes"), "{why}");
    }
}

/// The installed core compares the same list.
#[test]
fn seeded_a_record_names_what_native_code_covers() {
    let app = |state: &str, view: &str| {
        contract::compile(&format!(
            "component App:\n  state count = 1\n{state}  action more:\n    count = 2\n  view:\n    column:\n      button \"More\" aria-label=\"More\" press=more\n      text (count == 1 ? \"Today\" : \"Away\")\n{view}"
        ))
        .unwrap()
    };
    let record = release(&app("", ""), true).1;
    let update = root().join("engine/core-products/fixtures/any-expression.contract");
    let update = contract::compile_path(&update).unwrap();
    assert_eq!(record.missing_kinds(&update, None).unwrap(), [""; 0]);
    for (state, view, kind) in [
        ("", "      text \"New\" testId=\"new\"\n", None),
        (
            "",
            "      input aria-label=\"Name\"\n",
            Some("node.TextInput"),
        ),
        (
            "",
            "      input type=\"date\" aria-label=\"Day\"\n",
            Some("prop.type.date"),
        ),
        (
            "",
            "      text:\n        text \"a\"\n        text \"b\" padding-left=4\n",
            Some("layout.run-padding"),
        ),
        (
            "",
            "      if count > 1:\n        text \"Two\"\n",
            Some("regions.kind.when"),
        ),
        (
            "",
            "      for i in [count] key=i:\n        text `${i}`\n",
            Some("regions.kind.each"),
        ),
        (
            "",
            "      button \"B\" press=more disabled=(count > 1)\n",
            Some("prop.disabled"),
        ),
        (
            "",
            "      button \"B\" press=more longpress=more\n",
            Some("handlers.event.longpress"),
        ),
        (
            "  task tick mount:\n    every(1000, more)\n",
            "",
            Some("timers.interval_ms"),
        ),
        (
            "  action go:\n    openURL(\"https://example.com\")\n",
            "      button \"Go\" press=go\n",
            Some("command.openURL"),
        ),
    ] {
        let missing = record.missing_kinds(&app(state, view), None).unwrap();
        match kind {
            Some(kind) => assert!(
                missing.iter().any(|name| name == kind),
                "{kind}: {missing:?}"
            ),
            None => assert!(missing.is_empty(), "{missing:?}"),
        }
    }
}

/// The record must name the expression readers selected by the archive.
#[test]
fn seeded_the_setting_opens_a_collections_archive() {
    let update = root().join("engine/core-products/fixtures/any-expression.contract");
    let mut needs = exact_core_link::archive_code(&contract::compile_path(&update).unwrap());
    // The compiler shares no function body in a collection.
    needs.functions = false;
    let own = exact_core_link::archive_code(&app("count == 1"));
    let lacks = |archive: exact_plan::code_links::Archive| {
        let (needs, has) = (needs.to_string(), archive.to_string());
        let has: Vec<_> = has.split('+').collect();
        let lacks = needs.split('+').skip(1).filter(|flag| !has.contains(flag));
        lacks.map(str::to_owned).collect::<Vec<_>>()
    };
    assert_eq!(lacks(own), ["dates", "full-dates", "file-sizes"]);
    assert!(lacks(own.with_any_expression()).is_empty());
    let readers = |code| crate::selection::account_readers(code).collect::<Vec<_>>();
    let open = readers(own.with_any_expression());
    let required = readers(needs);
    assert_eq!(
        required,
        ["archive.dates", "archive.full-dates", "archive.file-sizes"]
    );
    assert!(required.iter().all(|name| open.contains(name)));
}

#[test]
fn only_a_release_with_a_dial_links_the_dial_reader() {
    use exact_plan::code_links::{DIALS, THEME_MODES};

    for (path, follows) in [
        ("apps/hello/app.contract", false),
        ("engine/core-products/fixtures/dials/app.contract", true),
    ] {
        let plan = contract::compile_path(&root().join(path)).unwrap();
        let links = release(&plan, false).0;
        let archive = exact_core_link::archive_code(&plan);
        assert_eq!(links.contains(DIALS), follows);
        assert_eq!(links.contains(THEME_MODES), follows);
        assert_eq!(archive.to_string().ends_with("+theme-modes+dials"), follows);
        assert_eq!(archive.dials, follows);
    }
}

fn saved_record(plan: &Plan, any: bool) -> BuildRecord {
    let record = release(plan, any).1;
    serde_json::from_slice(&serde_json::to_vec(&record).unwrap()).unwrap()
}

#[test]
fn a_swipe_toggle_needs_row_reporting_even_with_another_toggle() {
    let source = include_str!("../../tests/delivery/search.contract");
    let before = contract::compile(source).unwrap();
    let next = contract::compile(&source.replace("delete=go", "delete=go toggle=changed")).unwrap();
    for any in [true, false] {
        let old = saved_record(&before, any);
        assert_eq!(missing(&old, &next), 0);
        assert_eq!(
            old.missing_kinds(&next, None).unwrap(),
            ["handlers.swipe-toggle"]
        );
        assert!(saved_record(&next, any)
            .missing_kinds(&next, None)
            .unwrap()
            .is_empty());
    }
}

fn check_control(before: &Plan, next: &Plan, kind: &str) {
    let mut manifest = signed::Fixture::new().manifest(&[]);
    let error = check_ios_update(Some(before), next, &manifest).unwrap_err();
    assert!(error.contains(kind), "{error}");
    check_ios_update(Some(next), next, &manifest).unwrap();
    manifest.linked_capabilities = ios_needs(next);
    assert!(manifest
        .linked_capabilities
        .iter()
        .any(|name| name.ends_with(kind)));
    check_ios_update(Some(before), next, &manifest).unwrap();
}

#[test]
fn inline_and_standalone_presses_need_their_own_presenters_even_with_other_buttons() {
    let source = r#"component App:
  state count = 1
  action more:
    count = 2
  view:
    column:
      button "More" role="button" press=more
      text "More"
      text:
        text "See "
        text "more"
"#;
    let before = contract::compile(source).unwrap();
    for (label, kind) in [
        ("more", "layout.run-control"),
        ("More", "layout.text-control"),
    ] {
        let text = format!("text {label:?}");
        let next = contract::compile(
            &source.replace(&text, &format!("{text} role=\"button\" press=more")),
        )
        .unwrap();
        check_control(&before, &next, kind);
        for any in [true, false] {
            let old = saved_record(&before, any);
            assert_eq!(missing(&old, &next), 0);
            assert_eq!(old.missing_kinds(&next, None).unwrap(), [kind]);
            assert!(saved_record(&next, any)
                .missing_kinds(&next, None)
                .unwrap()
                .is_empty());
        }
    }
}

#[test]
fn a_fixed_evaluator_can_reuse_every_body_for_a_first_input() {
    let source = r#"component App:
  state count = 1
  action more:
    count = 2
  view:
    column:
      button "Name" aria-label="Name" press=more
"#;
    let before = contract::compile(source).unwrap();
    let next = contract::compile(&format!("{source}      input aria-label=\"Name\"\n")).unwrap();
    check_control(&before, &next, "node.TextInput.field");
    let mut old = saved_record(&before, false);
    assert_eq!(missing(&old, &next), 0);
    assert_eq!(
        old.missing_kinds(&next, None).unwrap(),
        ["node.TextInput", "node.TextInput.field"]
    );
    assert!(saved_record(&next, false)
        .missing_kinds(&next, None)
        .unwrap()
        .is_empty());
    old.links.kinds = None;
    let legacy: BuildRecord = serde_json::from_slice(&serde_json::to_vec(&old).unwrap()).unwrap();
    assert!(legacy
        .missing_kinds(&next, None)
        .unwrap_err()
        .contains("Rebuild"));
    let mut archive = core_archive::CoreArchivePlan::default();
    archive.uikit.delivery_check = true;
    let links = archive
        .emit_links(&before, false, None, &mut Default::default())
        .unwrap();
    assert!(links.contains(exact_plan::code_links::KINDS));
    assert!(!links.contains("node.TextInput"));
    assert!(!links.contains("lower: exact_core_eval::lower"));
}

#[test]
fn a_color_well_and_a_text_field_need_distinct_presenters() {
    let input = |ty: &str| {
        contract::compile(&format!(
            "component App:\n  view:\n    input {ty}aria-label=\"Name\"\n"
        ))
        .unwrap()
    };
    let color = input("type=\"color\" ");
    let field = input("");
    for (before, next, kind) in [
        (&color, &field, "node.TextInput.field"),
        (&field, &color, "node.TextInput.color"),
    ] {
        check_control(before, next, kind);
        for any in [true, false] {
            let old = saved_record(before, any);
            let missing = old.missing_kinds(next, None).unwrap();
            assert!(missing.iter().any(|name| name == kind), "{missing:?}");
            assert!(old.missing_kinds(before, None).unwrap().is_empty());
        }
    }
}

/// The setting links no reader for a marked list, so the first one needs a new binary.
#[test]
fn a_first_marked_list_is_a_missing_kind() {
    let app = |mark: &str| {
        contract::compile(&format!(
            r#"source names() -> string[]{mark}:
  url "https://a.test/names"
component App:
  resource names = names() as shape string[]
  view:
    text "{{names.length}}"
"#
        ))
        .unwrap()
    };
    let (before, next) = (app(""), app(" skip invalid"));
    for any in [true, false] {
        let old = saved_record(&before, any);
        assert_eq!(
            old.missing_kinds(&next, None).unwrap(),
            ["table.skipped_lists"]
        );
        let marked = saved_record(&next, any);
        assert!(marked.missing_kinds(&next, None).unwrap().is_empty());
        assert!(marked.missing_kinds(&before, None).unwrap().is_empty());
    }
}

#[test]
fn a_filter_guard_needs_the_reader_for_its_row_source() {
    let source = r#"component App:
  state query = " "
  state places = ["Lake"]
  view:
    column:
      for place, i in places key=place:
        text place filter=(query.trim().isEmpty() ? "none" : "blur(2px)")
"#;
    let row = source.replace("query.trim()", "i == 0 && query.trim()");
    let slice = row.replace("in places key", "in places.slice(0, 1) key");
    let plans = [source, &row, &slice].map(|s| contract::compile(s).unwrap());
    for (level, installed) in plans.iter().enumerate() {
        let (links, record) = release(installed, true);
        assert!(links.contains(&format!("style_in_scope::<false, false, {level}>")));
        for (needed, candidate) in plans.iter().enumerate() {
            let mut missing = Vec::new();
            record
                .each_missing_style(candidate, |name, _| missing.push(name))
                .unwrap();
            let expected = if needed > level { &["filter"][..] } else { &[] };
            assert_eq!(missing, expected, "installed {level}, needed {needed}");
        }
    }
}

#[test]
fn the_full_evaluator_already_links_calls_in_style_conditions() {
    let source = r#"component App:
  state query = " "
  view:
    column display=(query == " " ? "flex" : "none"):
      text "Lake"
"#;
    let before = contract::compile(source).unwrap();
    let after =
        contract::compile(&source.replace(r#"query == " ""#, "query.trim().isEmpty()")).unwrap();
    for any in [false, true] {
        let record = saved_record(&before, any);
        let mut missing = Vec::new();
        record
            .each_missing_style(&after, |name, _| missing.push(name))
            .unwrap();
        let expected = if any { &[][..] } else { &["display"][..] };
        assert_eq!(missing, expected);
        let mut keys = Vec::new();
        exact_core_link::each_appkit_style(&after, any, &mut |_, key| keys.push(key.to_owned()))
            .unwrap();
        let guard = exact_core_link::StyleReader::GuardCalls.name();
        assert_eq!(keys.iter().any(|key| key == guard), !any, "{keys:?}");
    }
}

fn style_record(plan: &Plan) -> BuildRecord {
    let links = LinkedValues::collect(plan, false, true).unwrap();
    let record = BuildRecord::new(b"release", None, links);
    serde_json::from_slice(&serde_json::to_vec(&record).unwrap()).unwrap()
}

#[test]
fn a_length_reader_does_not_supply_the_first_rectangle_edges() {
    let source = r#"component App:
  view:
    svg width=100 height=100:
      circle cx=5 cy=5 r=5
"#;
    let installed = contract::compile(source).unwrap();
    let next = contract::compile(&format!("{source}      rect width=10 height=10\n")).unwrap();
    let mut missing = Vec::new();
    style_record(&installed)
        .each_missing_style(&next, |name, _| missing.push(name))
        .unwrap();
    assert_eq!(missing, ["width", "height"]);
    style_record(&next)
        .each_missing_style(&next, |name, _| panic!("missing {name}"))
        .unwrap();
    let edges = |plan| {
        let mut keys = Vec::new();
        exact_core_link::each_appkit_style(plan, true, &mut |_, key| {
            if key.starts_with("edge ") {
                keys.push(key.to_owned());
            }
        })
        .unwrap();
        keys
    };
    assert!(edges(&installed).is_empty());
    assert_eq!(edges(&next).len(), 2);
}

#[test]
fn a_rotation_guard_can_start_reading_the_viewport_without_changing_angles() {
    let source = r#"type Screen = { prefersReducedMotion: bool, width: number }
component App:
  resource screen = exactViewport() as shape Screen
  derive wide = screen.width >= 600
  view:
    text("A", rotate=wide ? "-90deg" : "90deg")
"#;
    let viewport = contract::compile(source).unwrap();
    let state = contract::compile(
        &source.replace("derive wide = screen.width >= 600", "state wide = false"),
    )
    .unwrap();
    let mut missing = Vec::new();
    style_record(&state)
        .each_missing_style(&viewport, |name, _| missing.push(name))
        .unwrap();
    assert!(missing.contains(&"rotate"), "{missing:?}");
    style_record(&viewport)
        .each_missing_style(&state, |name, _| panic!("missing {name}"))
        .unwrap();
}
