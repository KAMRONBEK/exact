//! A background read from a record accepts every colour the app writes into it.
use crate::component_factories::component_dom;
use crate::expr_tests::build;

/// Rows whose fill is `a` until a press writes `b`.
fn rows(a: &str, b: &str) -> String {
    filled_rows(&format!(r#"(i == on ? "{a}" : "{b}")"#))
}

fn filled_rows(fill: &str) -> String {
    format!(
        r##"type Face = {{ id: number, fill: string }}
component App:
  state on = 0
  derive faces = range(2).map(i => Face(id=i, fill={fill}))
  action pick(i: number):
    on = i
  view:
    column:
      for f in faces key=f.id:
        button `${{f.id}}` press=pick(f.id) background-color=f.fill
"##
    )
}

#[test]
fn a_record_field_paints_every_colour_the_app_writes() {
    let html = build(&rows("light-dark(#fff3c4, #3d3a26)", "red")).unwrap();
    assert!(html.contains("color-scheme:light dark"), "{html}");
    component_dom::run(
        &component_dom::extract_scripts(&html),
        r#"
function expectFills(...fills) {
  buttons(root).forEach((b, i) => {
    const style = b.getAttribute('style');
    if (!style.includes('background-color:' + fills[i])) throw Error(style);
  });
}
expectFills('light-dark(', '#ff0000');
buttons(root)[1].onclick(ev());
expectFills('#ff0000', 'light-dark(');
"#,
    );
}

#[test]
fn seeded_a_string_that_is_not_a_colour_is_refused_before_a_press_meets_it() {
    let state = r##"component App:
  state fill = "#112233"
  action change:
    fill = "none"
  view:
    column:
      button "Change" press=change
      view background-color=fill
"##;
    for source in [rows("#112233", "none"), state.into()] {
        let refusal = build(&source).err().expect("a refusal");
        assert!(
            refusal.contains(r#"background-color can receive "none""#),
            "{refusal}"
        );
    }
}

#[test]
fn palette_groups_keep_the_colour_and_its_declaration_together() {
    let colours = (0..17)
        .map(|n| format!(r##""#{n:06x}ff""##))
        .collect::<Vec<_>>();
    let html = build(&filled_rows(&format!(
        r##"([{}].at(i * 16 + on) ?? "#ab45CD")"##,
        colours.join(",")
    )))
    .unwrap();
    assert_eq!(html.matches(".indexOf(v);if(i>=0)return [").count(), 2);
    component_dom::run(
        &component_dom::extract_scripts(&html),
        r#"
function fills() {
  return buttons(root).map(b => b.getAttribute('style')).join(' ');
}
if (!/color:#000000ff.*color:#000010ff/.test(fills())) throw Error(fills());
buttons(root)[1].onclick(ev());
if (!/color:#000001ff.*color:#ab45CD/.test(fills())) throw Error(fills());
"#,
    );
}

#[test]
fn enum_fields_select_their_own_theme_colours_in_each_row() {
    let source = r#"enum Ink = "warning.main" | "info.main"
type Lane = { title: string, ink: Ink }
component App:
  view:
    column:
      for lane in [Lane(title="Waiting", ink="warning.main"), Lane(title="Active", ink="info.main")] key=lane.title:
        Header(lane=lane)

component Header(lane: Lane):
  view:
    text lane.title color=lane.ink
"#;
    let (_dir, mut request) = crate::regressions_tests::fixture(source);
    std::fs::write(request.app.join("app.forma"), "forma board\ntheme\n  warning.main = light-dark(#9e5209, #fb9d59)\n  info.main = light-dark(#0288d1, #4fc3f7)\n").unwrap();
    for development in [true, false] {
        request.development = development;
        let site = crate::prepare(&request).unwrap();
        let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
        assert!(html.contains("color-scheme:light dark"));
        for pair in ["#9e5209ff, #fb9d59ff", "#0288d1ff, #4fc3f7ff"] {
            assert!(html.contains(pair), "{pair}");
        }
    }
}

#[test]
fn enum_styles_follow_nested_fields_optional_values_and_forwarded_props() {
    let source = r#"enum Ink = "red" | "blue"
type Badge = { ink: Ink, fill: Ink? }
type Row = { id: number, badge: Badge }
component App:
  state rows: Row[] = [Row(id=1, badge=Badge(ink="red", fill=none)), Row(id=2, badge=Badge(ink="blue", fill=some("red")))]
  action flip:
    rows = [Row(id=1, badge=Badge(ink="blue", fill=some("blue")))]
  view:
    column:
      button "Flip" press=flip
      for row in rows key=row.id:
        view border-color=row.badge.ink:
          Header(row=row)
component Header(row: Row):
  derive tint = row.badge.ink
  view:
    Label(ink=tint, fill=row.badge.fill)
component Label(ink: Ink, fill: Ink?):
  view:
    button ink color=ink background-color=fill
"#;
    let html = build(source).unwrap();
    component_dom::run(
        &component_dom::extract_scripts(&html),
        r#"
const assert = require('node:assert/strict');
function check(button,ink,fill) {
    const style=button.getAttribute('style');
    assert.ok(style.includes('color:'+ink),style);
    assert.equal(style.includes('background-color:'),!!fill,style);
    if(fill) assert.ok(style.includes('background-color:'+fill),style);
    const border=button.parentElement.getAttribute('style');
    assert.ok(border.includes('border-top-color:'+ink),border);
}
const [flip,a,b]=buttons(root);
check(a,'#ff0000');
check(b,'#0000ff','#ff0000');
flip.onclick(ev());
check(buttons(root)[1],'#0000ff','#0000ff');
"#,
    );
}

#[test]
fn a_mixed_list_cannot_use_just_the_first_enum() {
    let app = |items: &str| {
        format!(
            r#"enum Ink = "red" | "blue"
enum Other = "green" | "yellow"
component App:
  state inks: Ink[] = ["red"]
  state others: Other[] = ["green"]
  state names: string[] = ["yellow"]
  state ink: Ink = "blue"
  state other: Other = "green"
  state flag = true
  action flip:
    flag = !flag
    inks = ["blue"]
    ink = "red"
  view:
    column:
      button "Flip" press=flip
      for x, i in {items} key=i:
        text "T" color=x
"#
        )
    };
    build(&app("inks.concat([ink])")).unwrap();
    build(&app("[ink, other]")).unwrap();
    for items in [
        "inks.concat(names)",
        "inks.concat(others)",
        "(flag ? inks : others)",
        "[ink, names.at(0) ?? other]",
        "inks.map(x => flag ? x : other)",
    ] {
        let error = build(&app(items)).err().expect(items);
        assert!(
            error.contains("finite constant alternatives"),
            "{items}: {error}"
        );
    }
}

#[test]
fn each_style_checks_even_an_unused_enum_member_at_the_binding() {
    for (style, first, second) in [
        ("color", "red", "blue"),
        ("background-color", "red", "blue"),
        ("border-color", "red", "blue"),
        ("display", "flex", "none"),
        ("text-align", "left", "right"),
    ] {
        let source = format!(
            r#"enum Word = "{first}" | "{second}"
type Row = {{ id: number, word: Word }}
component App:
  view:
    column:
      for row in [Row(id=1, word="{first}"), Row(id=2, word="{second}")] key=row.id:
        Label(row=row)
component Label(row: Row):
  view:
    text "Test" {style}=row.word
"#
        );
        build(&source).unwrap();
        let bad = source.replacen('\n', " | \"bad-value\"\n", 1);
        let (_dir, request) = crate::regressions_tests::fixture(&bad);
        let d = crate::regressions_tests::refused(&request, "bad-value");
        assert!(d.message.contains(style), "{}", d.message);
        assert!(d.actual.unwrap().contains(style), "{style}");
        assert_eq!(d.range.unwrap().line, source.lines().count());
    }
}

#[test]
fn numeric_styles_name_the_string_enum_member_they_refuse() {
    let source = r#"enum Weight = "bold" | "normal"
type Row = { weight: Weight }
component App:
  view:
    column:
      for row in [Row(weight="bold")] key="only":
        Title(weight=row.weight)
component Title(weight: Weight):
  view:
    text "Title" font-weight=weight
"#;
    let optional = source
        .replace(": Weight", ": Weight?")
        .replace("weight=\"bold\"", "weight=some(\"bold\")");
    for app in [source, &optional] {
        let error = contract::compile(app).err().unwrap();
        assert!(
            error.message.contains("font-weight") && error.message.contains("bold"),
            "{error:?}"
        );
        assert_eq!(error.span.line, 10);
    }
    let arm = r#"enum Weight = "bold" | "normal"
type Row = { weight: Weight }
component App:
  state row: Row = Row(weight="bold")
  state flag = false
  view:
    text "T" font-weight=(flag ? 700 : row.weight)
"#;
    let error = contract::compile(arm).err().unwrap();
    assert!(error.message.contains("bold"), "{error:?}");
    assert_eq!((error.span.line, error.span.col), (7, 44));
}

#[test]
fn an_enum_refusal_can_name_its_style_without_a_suggested_fix() {
    let (_dir, request) = crate::regressions_tests::fixture(
        "component App:\n  view:\n    text \"T\" color=\"red\"\n",
    );
    let (raw, map) = contract::compile_path_mapped(&request.app.join("app.contract")).unwrap();
    let plan = crate::plan::Plan::new(&raw);
    let mut census = crate::census::Census::default();
    for (id, b) in plan.bindings.iter().enumerate() {
        if b.kind == exact_plan::BindingKind::Style
            && b.id == exact_kernel_style::StyleId::TextColor as u16
        {
            census.record_refusal(
                format!("binding:{id}"),
                exact_diag::Diagnostic::new(
                    crate::diagnostic::STATIC,
                    "Invalid enum member \"oops\"",
                ),
            );
        }
    }
    let diagnostics = census.diagnostics(&plan, &map, &request.app);
    assert!(diagnostics
        .iter()
        .any(|d| d.message.contains("`color` cannot use enum member")));
}

#[test]
fn a_reply_can_select_any_declared_ink_and_has_no_fallback_member() {
    let raw = contract::compile(
        r#"enum Ink = "red" | "blue" | "green"
type Lane = { ink: Ink }
source load() -> Lane:
  url "https://sources.example/ink"
component App:
  resource lane = load() as shape Lane
  view:
    text "Title" color=lane.ink
"#,
    )
    .unwrap();
    let plan = crate::plan::Plan::new(&raw);
    let binding = plan
        .bindings
        .iter()
        .find(|b| {
            b.kind == exact_plan::BindingKind::Style
                && b.id == exact_kernel_style::StyleId::TextColor as u16
        })
        .unwrap();
    let mut scope = crate::expr::Scope::default();
    scope.string_choices = true;
    scope.optional_style = true;
    let (js, _) = crate::expr::finite(&plan, binding.expr, &scope, &mut |value| {
        Ok(crate::resource::quote(value.as_str().unwrap()))
    })
    .unwrap();
    // Bypass the decoder to check the selection itself on a malformed answer.
    crate::tests::run_js(&format!(
        r#"
const select = ink => {{
    const resources = [{{value:[ink]}}];
    return {js};
}};
for (const ink of ['red','blue','green']) if (select(ink)!==ink) throw Error(ink);
for (const ink of ['other','#123456']) {{
    try {{ select(ink) }} catch {{ continue }}
    throw Error('accepted '+ink);
}}
"#
    ));
}

#[test]
fn enum_props_keep_the_callers_literal_colour_arms() {
    let source = r#"enum Ink = "red" | "blue"
component App:
  state n = 0
  action hit:
    n = n + 1
  view:
    column:
      text `total ${n}`
      Press(fg=(n == 0 ? "red" : "blue"), press=hit)
      Press(fg=(n == 0 ? "red" : "blue"), press=hit)
      Press(fg=(n == 0 ? "red" : "blue"), press=hit)
      Press(fg=(n == 0 ? "red" : "blue"), press=hit)
component Press(fg: Ink, press: action()):
  state clicks = 0
  action act:
    clicks = clicks + 1
    press()
  view:
    button press=act color=fg:
      text `${clicks}`
"#;
    let html = build(source).unwrap();
    assert!(!html.contains("expected an enum member"));
    let bad = source.replace("\"blue\"\ncomponent", "\"blue\" | \"bad-ink\"\ncomponent");
    assert!(build(&bad).unwrap_err().contains("bad-ink"));
}

#[test]
fn a_list_of_fields_checks_every_colour_in_both_enums() {
    let source = r#"type A = {first: enum<"red", "blue", "purple">}
type B = {second: enum<"green", "gold", "navy">}
component App:
  state a = A(first="red")
  state b = B(second="green")
  action switchColours:
    a = A(first="purple")
    b = B(second="navy")
  view:
    column:
      button "Change" press=switchColours
      for x, i in [a.first, b.second] key=i:
        text "Colour" color=x
"#;
    build(source).unwrap();
    for unused in ["blue", "gold"] {
        let bad = source.replace(unused, "bad-colour");
        let error = build(&bad).err().unwrap();
        assert!(error.contains("bad-colour"), "{error}");
    }
}
