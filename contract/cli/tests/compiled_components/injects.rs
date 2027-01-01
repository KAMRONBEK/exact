use crate::compiled_components::{accepted, boot, Event};
use exact_kernel_style::Dimension;

#[test]
fn root_inject_default_reads_file_data_and_respects_action_parameters() {
    let src = r#"data initial: number = 12
component Word:
  inject:
    inset: number = initial
  state initial = 4
  state pad = inset
  action set(inset: number):
    pad = inset
  view:
    button "Word" press=set(initial) appearance="none" padding=pad
"#;
    let mut r = boot(contract::compile(src).unwrap()).unwrap();
    let id = r.roots()[0];
    assert_eq!(
        r.kernel().node(id).unwrap().style.padding_top,
        Dimension::Points(12.)
    );
    r.dispatch(id, Event::Press).unwrap();
    assert_eq!(
        r.kernel().node(id).unwrap().style.padding_top,
        Dimension::Points(4.)
    );
}

#[test]
fn inject_defaults_and_nearer_false_and_none_match_inline() {
    let src = r#"component App:
  provide:
    compact = false
  view:
    column:
      Word()
      CompactPane()
component CompactPane:
  provide:
    compact = true
    inset = some(20)
  view:
    Word()
    Inner()
component Inner:
  provide:
    compact = false
    inset = none
  view:
    Word()
component Word:
  inject:
    compact: bool = true
    inset: number? = some(12)
  state label = compact ? "Short" : "Word"
  view:
    text label padding=(compact ? 4 : ((inset ?? 0) > 0 ? 12 : 8))
preview "Standalone":
  Word()
"#;
    let (shared, inline) = accepted(src);
    assert_eq!(shared.component_def_frames.len(), 1);
    assert_eq!(shared.component_uses.len(), 3);
    for plan in [shared, inline] {
        let r = boot(plan).unwrap();
        let k = r.kernel();
        let words = k.node(k.roots()[0]).unwrap().children();
        assert_eq!(words.len(), 3);
        for (word, points) in words.into_iter().zip([12., 4., 8.]) {
            let s = k.node(word).unwrap().style;
            for side in [
                &s.padding_top,
                &s.padding_right,
                &s.padding_bottom,
                &s.padding_left,
            ] {
                assert_eq!(*side, Dimension::Points(points));
            }
        }
    }
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("app.contract");
    let report = contract::verify_previews_path_json(&path, None, Some(src)).unwrap();
    assert_eq!(report["ok"], true, "{report}");
    assert_eq!(report["previews"][0]["a11y_tree"][0]["label"], "Short");
}

pub(super) const BADGES: &str = r#"component App:
  state dark = false
  action flip:
    dark = !dark
  provide:
    tone = dark ? "dark" : "light"
    pressed = dark
  view:
    column:
      button "flip" press=flip testId="flip"
      Badge(label="a")
      Frame():
        Badge(label="b")
      Badge(label="c")
component Frame:
  slot
  provide:
    tone = "frame"
    pressed = true
  view:
    row:
      children
component Badge:
  props:
    label: string
  inject:
    tone: string
    pressed: bool
  derive caption = `${label} ${tone}`
  view:
    row gap=4:
      text caption testId=label aria-pressed=pressed
test "flip":
  expect text "a" == "a light"
  tap "flip"
  expect text "b" == "b dark"
  tap "flip"
  expect text "c" == "c light"
"#;

pub(super) const CHOICES: &str = r#"component App:
  state selected = ""
  action choose(label: string):
    selected = label
  provide:
    current = selected
    pick = choose
  view:
    column:
      Wrap(label="a")
      Wrap(label="b")
      Choice(label="c")
component Wrap(label: string):
  view:
    row:
      Choice(label=label)
component Choice(label: string):
  inject:
    pick: action(string)
    current: string
  action select:
    pick(label)
  view:
    column:
      button appearance="none" press=pick(label) testId=label:
        text `${label}/${current}` testId=`text-${label}`
      button "select" appearance="none" press=select testId=`select-${label}`
test "pick":
  tap "a"
  expect text "text-b" == "b/a"
  tap "select-b"
  expect text "text-c" == "c/b"
  tap "c"
  expect text "text-a" == "a/c"
"#;

#[test]
fn uses_that_read_an_inject_share_one_body() {
    let (compiled, _) = accepted(BADGES);
    assert_eq!(compiled.component_defs.len(), 1);
    assert_eq!(compiled.component_uses.len(), 3);
}

#[test]
fn nested_uses_keep_the_callers_injected_value_and_action() {
    let (plan, _) = accepted(CHOICES);
    assert_eq!(plan.component_defs.len(), 1);
    assert_eq!(plan.str(plan.component_defs[0].name), "Choice");
    assert_eq!(plan.component_uses.len(), 3);
    assert_eq!(plan.component_use_actions.len(), 3);
}

#[test]
fn a_shared_wrapper_forwards_its_required_injects() {
    let page = CHOICES.replace(
        "component Wrap(label: string):",
        "component Wrap(label: string):\n  inject:\n    pick: action(string)\n    current: string",
    );
    crate::compiled_components::bare_actions::shares_alike(
        "forwarded injects",
        &page,
        &[("Choice", 2), ("Wrap", 2)],
    );
}

#[test]
fn injected_svg_tints_need_the_same_literal_proof_as_props() {
    let src = r##"component App:
  state color = "#ef4444"
  provide:
    tint = color
  view:
    column:
      Icon()
      Icon()
component Icon:
  inject:
    tint: string
  view:
    svg width=16 height=16 viewBox="0 0 24 24" color=tint:
      path d="M2 2h20v20H2z" fill="currentColor"
"##;
    let (dynamic, inline) = accepted(src);
    assert_eq!(dynamic.encode(), inline.encode());
    let literal = src.replace("tint = color", r##"tint = "#ef4444""##);
    let (shared, _) = accepted(&literal);
    assert_eq!(shared.component_uses.len(), 2);
}

const GROUPS: &str = include_str!("../../../../semantics/corpus/components/slot-bindings.contract");

#[test]
fn why_traces_slot_bindings_from_state_to_inject() {
    use serde_json::json;
    let file = contract_syntax::parse(GROUPS).unwrap();
    let why = |query| contract::why_json(&file, query)["matches"][0].clone();
    let binding = why("Group.chosen");
    assert_eq!(binding["kind"], "slot");
    assert_eq!(binding["reads"], json!(["current"]));
    assert_eq!(binding["injectedBy"], json!(["Item"]));
    assert_eq!(why("Item.chosen")["providedBy"], json!(["Group"]));
    let current = why("Group.current");
    assert_eq!(current["readBy"], json!(["slot:chosen"]));
    assert_eq!(
        current["blastRadius"],
        json!(["Group.slot:chosen", "Item.inject:chosen"])
    );
    assert_eq!(why("Group")["exposes"], json!(["chosen", "pick"]));
    assert_eq!(why("Group.select")["injectedBy"], json!(["Item"]));
}

#[test]
fn slot_bindings_supply_preview_actions() {
    let src = format!(
        r#"{GROUPS}
component Standalone:
  inject:
    pick: action()
  view:
    button "Pick" press=pick

preview "Group":
  provide:
    prefix = "preview"
  column:
    Group():
      Item(label="one")
    Standalone()
preview "Collision":
  provide:
    prefix = "preview"
    pick = 0
  Group():
    Item(label="one")
"#
    );
    let report =
        contract::verify_previews_path_json("app.contract".as_ref(), None, Some(&src)).unwrap();
    let group = &report["previews"][0];
    assert_eq!(group["status"], "ok", "{report}");
    assert_eq!(group["a11y_tree"][0]["label"], "preview/none");
    assert_eq!(
        report["previews"][1]["diagnostics"][0]["id"],
        "syntax-slot-name-taken"
    );
}

#[test]
fn slot_bindings_trace_action_typos_to_the_group() {
    let src = GROUPS.replace("pick = select", "pick = selct");
    let errors = contract::compile_path_source_all("app.contract".as_ref(), &src, false)
        .err()
        .unwrap();
    let handler = errors
        .iter()
        .find(|e| e.id == "type-unknown-function")
        .unwrap();
    assert!(
        handler.message.ends_with("did you mean `select`?"),
        "{handler}"
    );
    assert_eq!(handler.related.len(), 1);
    let span = handler.related[0].span;
    let line = src.lines().nth(span.line as usize - 1).unwrap();
    assert_eq!(
        &line[span.col as usize - 1..span.end_col as usize - 1],
        "selct"
    );
}

#[test]
fn slot_bindings_follow_the_nearest_group_and_keep_other_caller_providers() {
    use crate::compiled_components::{boot, find_by_test_id, Event, PropId};
    // The accessible button lowers inline. A plain button also exercises
    // slot arguments passed to a shared body.
    let plain = GROUPS.replace("aria-pressed=(chosen == label)", "appearance=\"none\"");
    let (shared, inline) = accepted(&plain);
    assert_eq!(shared.component_uses.len(), 4);
    for plan in [contract::compile(GROUPS).unwrap(), shared, inline] {
        let mut runner = boot(plan.redecode().unwrap()).unwrap();
        for id in ["two", "three", "four"] {
            let item = find_by_test_id(&runner, id).unwrap();
            runner.dispatch(item, Event::Press).unwrap();
        }
        for (id, value) in [
            ("one", "three"),
            ("two", "two"),
            ("three", "three"),
            ("four", "four"),
        ] {
            let text = find_by_test_id(&runner, &format!("value-{id}")).unwrap();
            let props = &runner.kernel().node(text).unwrap().props;
            assert_eq!(props.str(PropId::Text).unwrap(), format!("caller/{value}"));
        }
    }
}

#[test]
fn a_slot_binding_wins_over_an_inject_default() {
    use crate::compiled_components::find_by_test_id;
    let src = r#"component App:
  view:
    column:
      Word(id="outside")
      Compact():
        Word(id="inside")
component Compact:
  slot:
    compact = true
  view:
    column:
      children
component Word(id: string):
  inject:
    compact: bool = false
  view:
    text "Word" testId=id padding=(compact ? 4 : 12)
"#;
    let (shared, inline) = accepted(src);
    assert_eq!(shared.component_uses.len(), 2);
    for plan in [shared, inline] {
        let r = boot(plan).unwrap();
        for (id, points) in [("outside", 12.), ("inside", 4.)] {
            let word = find_by_test_id(&r, id).unwrap();
            let style = &r.kernel().node(word).unwrap().style;
            assert_eq!(style.padding_top, Dimension::Points(points), "{id}");
        }
    }
}

#[test]
fn a_root_default_reaches_fills_and_providers_as_a_value() {
    use crate::compiled_components::{find_by_test_id, PropId};
    let src = r#"component App:
  inject:
    min: number = 3
    compact: bool = false
  provide:
    compact = compact
  view:
    column:
      Frame():
        text `${min(4, 9)} ${min}` testId="fill"
      Word()
component Frame:
  slot
  view:
    row:
      children
component Word:
  inject:
    compact: bool = true
  view:
    text "Word" testId="word" padding=(compact ? 4 : 12)
"#;
    let (shared, inline) = accepted(src);
    for plan in [shared, inline] {
        let r = boot(plan).unwrap();
        let node = |id| r.kernel().node(find_by_test_id(&r, id).unwrap()).unwrap();
        assert_eq!(node("fill").props.str(PropId::Text).unwrap(), "4 3");
        assert_eq!(node("word").style.padding_top, Dimension::Points(12.));
    }
}

#[test]
fn a_root_default_is_compared_as_its_declared_type() {
    contract::compile(
        r#"component App:
  inject:
    filter: string = "all"
  state status: enum<"open", "done"> = "open"
  action finish:
    status = "done"
  view:
    column:
      button status press=finish
      if filter == "all" || status == filter:
        text "Shown"
"#,
    )
    .unwrap();
}

/// Read the input at the root and in children, with and without a caller's value.
fn default_inputs(name: &str, ty: &str, value: &str, body: &str) -> [String; 5] {
    let parent = |provide: &str, arg: &str| {
        format!("component App:\n{provide}  view:\n    column:\n      Child({arg})\n      Child({arg})\n")
    };
    let input = format!("{name}: {ty} = {value}");
    let inject = format!("component Child:\n  inject:\n    {input}\n{body}");
    let prop = format!("component Child({input}):\n{body}");
    let provide = format!("  provide:\n    {name} = {value}\n");
    let arg = format!("{name}={value}");
    [
        format!("{}{inject}", parent("", "")),
        format!("{}{inject}", parent(&provide, "")),
        format!("{}{prop}", parent("", "")),
        format!("{}{prop}", parent("", &arg)),
        inject,
    ]
}

#[test]
fn a_string_input_widens_an_enum_returned_by_its_default() {
    let body = r#"  state draft = initial
  action edit:
    draft = "custom"
  view:
    button draft press=edit
"#;
    let first = r#"fn first() -> enum<"open", "done"> = "open""#;
    for src in default_inputs("initial", "string", "first()", body) {
        accepted(&format!("{first}\n{src}"));
    }
}

#[test]
fn an_input_list_limit_applies_to_the_state_only_if_redeclared() {
    let body = r#"  state ids = initial
  action grow:
    ids = [1, 2]
  view:
    column:
      button "Grow" press=grow
      for n in ids key=n:
        text n.toString()
"#;
    for src in default_inputs("initial", "number[1]", "[]", body) {
        accepted(&src);
        let bounded = src.replace("state ids", "state ids: number[1]");
        let refusal = contract::compile(&bounded).unwrap_err();
        assert_eq!(refusal.id, "type-assign", "{refusal}");
    }
}

#[test]
fn a_string_input_with_a_literal_default_cannot_fill_an_enum() {
    let body = r#"  state status: enum<"open", "done"> = "done"
  action reset:
    status = initial
  view:
    button status press=reset
"#;
    for value in [r#""open""#, r#"true ? "open" : "done""#] {
        for src in default_inputs("initial", "string", value, body) {
            let refusal = contract::compile(&src).unwrap_err();
            assert_eq!(refusal.id, "type-assign", "{refusal}");
        }
    }
}

#[test]
fn a_map_default_gets_its_empty_lists_element_type_from_the_input() {
    let body = r#"  derive rows = groups
  view:
    text rows.length.toString()
"#;
    for src in default_inputs("groups", "number[][]", "[1, 2].map(n => [])", body) {
        accepted(&src);
    }
}

#[test]
fn scalar_inputs_lower_like_the_literal_at_the_use_site() {
    let rows = "      for name in [\"a\", \"b\"] key=name:\n        text name";
    let list = format!("list virtualized=v height=144:\n{rows}");
    let estimated = format!("list virtualized=v height=144 estimated-item-height=48:\n{rows}");
    let heading = r#"text "Title" role="heading" aria-level=v"#;
    let video = r#"video "https://example.com/clip.mp4" volume=v"#;
    let input = r#"input type=v aria-label="Email""#;
    let file = r#"input type="file" accept=v aria-label="Import""#;
    let kind = r#"enum<"email", "password">"#;
    let compile = |src: &str| contract::compile(src).map(|p| p.encode()).map_err(|e| e.id);
    for (view, ty, literal, other, valid) in [
        (input, "string", r#""email""#, r#""password""#, true),
        (input, kind, r#""email""#, r#""password""#, true),
        (file, "string", r#""image/*""#, r#""video/*""#, true),
        (video, "number", "0.5", "1", true),
        (video, "number", "-0.25", "1", false),
        (video, "number", "2", "1", false),
        (heading, "number", "1", "2", true),
        (heading, "number", "1.5", "2", false),
        (&list, "bool", "true", "false", true),
        (&estimated, "bool", "true", "false", true),
    ] {
        let direct = view.replace("=v", &format!("={literal}"));
        let expected = compile(&format!("component App:\n  view:\n    {direct}\n"));
        if valid {
            assert!(expected.is_ok(), "{direct}: {expected:?}");
        } else {
            assert_eq!(expected, Err("lower-attr-value".into()), "{direct}");
        }
        let inject = |value| format!("component Card:\n  inject:\n    v: {ty} = {value}");
        let prop = |value| format!("component Card(v: {ty} = {value}):");
        let app = "component App:\n  view:\n    Card()";
        let provided = format!(
            "component App:\n  inject:\n    selected: {ty} = {literal}\n  provide:\n    v = selected\n  view:\n    Card()"
        );
        for header in [
            inject(literal),
            format!("{app}\n{}", inject(literal)),
            format!("{provided}\n{}", inject(other)),
            format!("{app}\n{}", prop(literal)),
            format!(
                "component App:\n  view:\n    Card(v={literal})\n{}",
                prop(other)
            ),
        ] {
            let src = format!("{header}\n  view:\n    {view}\n");
            assert_eq!(compile(&src), expected, "{src}");
        }
    }
}

#[test]
fn an_invalid_role_points_to_the_literal_that_supplied_it() {
    for (arg, default, inject) in [
        ("kind=\"buton\"", "button", ""),
        ("", "buton", ""),
        (
            "kind=pick",
            "button",
            "  inject:\n    pick: string = \"buton\"\n",
        ),
    ] {
        let src = format!(
            r#"component App:
{inject}  view:
    Card({arg})
component Card(kind: string = "{default}"):
  view:
    text "Label" role=kind
"#
        );
        let err = contract::compile(&src).unwrap_err();
        assert_eq!(err.id, "lower-unknown-role", "{err}");
        let span = err.span;
        let line = src.lines().nth(span.line as usize - 1).unwrap();
        assert_eq!(
            &line[span.col as usize - 1..span.end_col as usize - 1],
            r#""buton""#
        );
    }
}

#[test]
fn a_choice_of_literal_styles_survives_an_override() {
    let src = r#"component App:
  state wide = false
  view:
    Card(inset=(wide ? "4px 8px" : "8px 4px"), size=(wide ? "2 0 10px" : "1 1 20px"))
component Card(inset: string = "0px", size: string = "none"):
  view:
    view padding=inset flex=size
"#;
    let plain = src.replace(" = \"0px\"", "").replace(" = \"none\"", "");
    let plan = |s| contract::compile(s).unwrap().encode();
    assert_eq!(plan(src), plan(&plain));
}

#[test]
fn literal_defaults_keep_style_checks_without_adding_derives() {
    let src = r#"component App:
  view:
    column:
      Label()
component Label:
  inject:
    caption: string = "hello"
    padding: string = "4px 8px"
    flex: string = "2 0 10px"
    enabled: bool = false
  view:
    button caption padding=padding flex=flex disabled=enabled
"#;
    let bad = src.replace("4px 8px", "nonsense");
    let err = contract::compile_inline(&bad).unwrap_err();
    assert_eq!(err.id, "lower-attr-value", "{err}");
    let plan = contract::compile_inline(src).unwrap();
    assert!(plan.derives.is_empty());
}

#[test]
fn a_root_without_a_default_is_told_to_write_one() {
    let err = contract::compile(
        "component Label:\n  inject:\n    accent: string\n  view:\n    text accent\n",
    )
    .unwrap_err();
    assert_eq!(err.id, "syntax-missing-provide", "{err}");
    assert!(err.message.contains("write a default"), "{err}");
}

#[test]
fn a_provided_list_does_not_bound_a_state_it_starts() {
    contract::compile(
        r#"component App:
  state ready = false
  provide:
    initial = ready ? [1] : []
  view:
    column:
      Child()
component Child:
  inject:
    initial: number[1]
  state ids = initial
  action grow:
    ids = [1, 2]
  view:
    button "Grow" press=grow
"#,
    )
    .unwrap();
}

#[test]
fn a_provided_none_needs_no_derive() {
    let src = r#"component App:
  state fallback = "none"
  provide:
    label = none
  view:
    column:
      Child(fallback)
component Child(fallback: string):
  inject:
    label: string?
  view:
    text (label ?? fallback)
"#;
    assert!(contract::compile(src).unwrap().derives.is_empty());
}

#[test]
fn a_provided_enum_state_needs_no_derive() {
    let src = r#"component App:
  state tone: enum<"dark", "light"> = "dark"
  action lighten:
    tone = "light"
  provide:
    tone = tone
  view:
    column:
      button "Light" press=lighten
      Badge()
component Badge:
  inject:
    tone: enum<"dark", "light">
  view:
    text "Badge" padding=(tone == "dark" ? 4 : 12)
"#;
    let (_, inline) = accepted(src);
    assert!(inline.derives.is_empty());
}

#[test]
fn a_preview_stub_supplies_only_action_injects() {
    let src = r#"component App:
  view:
    text "app"
component Opener:
  inject:
    open: action()
  view:
    button "Open" press=open
component Panel:
  inject:
    open: bool = false
  view:
    text (open ? "Shown" : "Hidden")
preview "Both":
  column:
    Opener()
    Panel()
"#;
    let report =
        contract::verify_previews_path_json("app.contract".as_ref(), None, Some(src)).unwrap();
    assert_eq!(report["ok"], true, "{report}");
    let tree = report["previews"][0]["a11y_tree"].as_array().unwrap();
    assert!(tree.iter().any(|node| node["label"] == "Hidden"));
}

#[test]
fn slot_bindings_cannot_replace_caller_or_other_slot_bindings() {
    let source = GROUPS.replacen(
        "    prefix =",
        "    chosen = 1\n    pick = 2\n    prefix =",
        1,
    );
    let other = GROUPS.replace("        Group():", "        Other():")
        + "component Other:\n  slot:\n    chosen = 1\n    pick = 2\n  view:\n    children\n";
    for src in [source, other] {
        let err = contract::compile(&src).unwrap_err();
        assert_eq!(err.id, "syntax-slot-name-taken", "{err}");
        assert!(
            err.message.contains("chosen") && err.message.contains("pick"),
            "{err}"
        );
    }
}

#[test]
fn slot_bindings_are_typed_and_only_reach_injects_in_the_fill() {
    let named = GROUPS
        .replace("component Group:", "component Group(@footer?: view):")
        .replace("      children", "      children\n      @footer")
        .replace(
            "        Item(label=\"one\")",
            "        @footer:\n          Item(label=\"one\")",
        );
    let err = contract::compile(&named).unwrap_err();
    assert_eq!(err.id, "syntax-missing-provide", "{err}");

    for (from, to, id) in [
        (
            "chosen = current",
            "chosen = current\n    chosen = current",
            "syntax-duplicate-declaration",
        ),
        ("pick = select", "pick = 42", "type-action-provide-shape"),
        (
            "      children",
            "      Item(label=\"body\")\n      children",
            "syntax-missing-provide",
        ),
        (
            "    column:",
            "    column:\n      Item(label=\"outside\")",
            "syntax-missing-provide",
        ),
        ("Item(label=\"one\")", "text chosen", "type-unknown-name"),
    ] {
        let err = contract::compile(&GROUPS.replace(from, to)).unwrap_err();
        assert_eq!(err.id, id, "{err}");
    }
}

#[test]
fn a_misspelled_slot_action_has_the_same_hint_at_binding_and_handler() {
    let source = GROUPS
        .replace("pick = select", "pick = selct")
        .replace("select(value: string)", "select")
        .replace("current = value", "current = \"here\"")
        .replace("action(string)", "action()")
        .replace("press=pick(label)", "press=pick");
    let errors = contract::compile_path_source_all("app.contract".as_ref(), &source, false)
        .err()
        .unwrap();
    assert_eq!(errors.len(), 2, "{errors:?}");
    for error in &errors {
        assert!(error.message.ends_with("did you mean `select`?"), "{error}");
    }
    assert_eq!(errors[1].related[0].span, errors[0].span);
}

#[test]
fn supplied_action_calls_only_suggest_actions_at_the_binding_and_handler() {
    let slot = GROUPS
        .replace("action(string)", "action()")
        .replace("press=pick(label)", "press=pick")
        .replace("pick = select", r#"pick = selct("a")"#);
    let provide = r#"component App:
  state current = "none"
  action select(value: string):
    current = value
  provide:
    pick = selct("a")
  view:
    Item()
component Item:
  inject:
    pick: action()
  view:
    button "Go" press=pick()
"#;
    for (source, count, hint) in [
        (slot, 1, true),
        (provide.to_owned(), 2, true),
        (provide.replace("selct", "roun"), 2, false),
    ] {
        let errors = contract::compile_path_source_all("app.contract".as_ref(), &source, false)
            .err()
            .unwrap();
        assert_eq!(errors.len(), count, "{errors:?}");
        for error in errors {
            assert_eq!(error.id, "type-unknown-function", "{error}");
            let suggestion = error.message.split_once("; did you mean ").map(|(_, s)| s);
            assert_eq!(suggestion, hint.then_some("`select`?"), "{error}");
        }
    }
}

#[test]
fn braced_slot_and_provide_bindings_share_the_indentation_repair() {
    for section in ["slot", "provide"] {
        let src = format!("component App:\n  {section} {{ x = 1 }}\n  view:\n    text \"ok\"\n");
        let err = contract::compile(&src).unwrap_err();
        assert_eq!(err.id, "syntax-legacy-brace-block", "{err}");
        assert!(err.message.contains("indented block"), "{err}");
    }
}

#[test]
fn repacked_fields_follow_state_and_keep_the_callers_scope() {
    let source = r#"type Pair = { a: number, b: number }
component App:
  state first = 4
  state second = 9
  action change:
    second = 16
  view:
    column:
      button "Change" press=change
      Swap(pair=Pair(a=first, b=second))
component Swap(pair: Pair):
  provide:
    swapped = pair with { a: pair.b, b: pair.a }
  view:
    Reader()
component Reader:
  inject:
    swapped: Pair
  state second = 1
  action keep:
    second = swapped.a
  view:
    button "Keep" press=keep appearance="none" padding=second
"#;
    let mixed = source.replace("a: pair.b", "a: pair.b + 1");
    for (program, values) in [(source, [9., 16.]), (mixed.as_str(), [10., 17.])] {
        let mut runtime = boot(contract::compile(program).unwrap()).unwrap();
        let children = runtime
            .kernel()
            .node(runtime.roots()[0])
            .unwrap()
            .children();
        let (change, keep) = (children[0], children[1]);
        for (step, expected) in values.into_iter().enumerate() {
            if step == 1 {
                runtime.dispatch(change, Event::Press).unwrap();
            }
            runtime.dispatch(keep, Event::Press).unwrap();
            assert_eq!(
                runtime.kernel().node(keep).unwrap().style.padding_top,
                Dimension::Points(expected)
            );
        }
    }
    let bad = source.replace("a=first", "a=false");
    assert_eq!(contract::compile(&bad).unwrap_err().id, "type-argument");
}

/// The arm that is not taken is not evaluated, and an action keeps the record that it was given.
#[test]
fn a_condition_around_a_provided_record_follows_state() {
    let source = r#"type Pair = { a: number, b: number }
component App:
  state first = 4
  state on = true
  action turn:
    on = !on
  view:
    column:
      button "Turn" press=turn
      Outer(pair=Pair(a=first, b=9), on=on)
component Outer(pair: Pair, on: bool):
  derive more = pair.a + 1
  provide:
    next = on ? Pair(a=more, b=pair.b + pair.a) : pair with { b: more }
    on
  view:
    Inner()
component Inner:
  inject:
    next: Pair
    on: bool
  state kept = 0
  derive sum = next.a + next.b
  action keep(pair: Pair, extra: number):
    kept = pair.a * 100 + pair.b + extra
  provide:
    store = keep(Pair(a=next.b, b=sum + next.a))
    shown = kept
  view:
    Reader()
component Reader:
  inject:
    store: action(number)
    shown: number
  view:
    button "Store" press=store(1000) appearance="none" padding=shown
"#;
    let mut runtime = boot(contract::compile(source).unwrap()).unwrap();
    let root = runtime.kernel().node(runtime.roots()[0]).unwrap();
    let (turn, store) = (root.children()[0], root.children()[1]);
    // `next` is (5, 13), then (4, 5).
    for expected in [1300. + 23. + 1000., 500. + 13. + 1000.] {
        runtime.dispatch(store, Event::Press).unwrap();
        let padding = &runtime.kernel().node(store).unwrap().style.padding_top;
        assert_eq!(*padding, Dimension::Points(expected));
        runtime.dispatch(turn, Event::Press).unwrap();
    }
}

#[test]
fn repacking_a_root_inject_preserves_duplicate_field_errors() {
    let src = r#"type Pair = { a: string, b: string }
data x: string = "first"
data y: string = "second"
component App:
  inject:
    p: Pair = Pair(a=x, b=y)
  view:
    text((p with { a: p.b, a: p.a }).a)
"#;
    assert_eq!(
        contract::compile(src).unwrap_err().id,
        "type-record-duplicate"
    );
}

#[test]
fn lean_keeps_the_declared_input_and_update_shape() {
    let src = r#"type Pair = { a: string, b: string }
data x: string = "first"
data y: string = "second"
component App:
  inject:
    p: Pair = Pair(a=x, b=y)
  view:
    text((p with { a: p.b }).a)
"#;
    let lean = contract::lean::lean(src, "PairUpdate").unwrap();
    assert!(lean.contains("(.record \"Pair\" (.some (.typed "), "{lean}");
}
