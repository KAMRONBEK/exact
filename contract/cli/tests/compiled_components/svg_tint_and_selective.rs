//! Differential inline-vs-Frames, diagnostic-span, boundary, and W1 seeded-failure checks
//! for direct SVG string-prop tint retention, selective nested-parent fallback, and opt-in
//! framing census (`LLP 1191` S4a, `LLP 1243.002` D4).

use super::{boot, compare, find_by_test_id, snap_tree, Event, Outcome, Runner, StubData};
use exact_plan::{Plan, Value};

fn parse_with_design(src: &str, design: Option<&str>) -> contract_syntax::File {
    let mut file = contract_syntax::parse(src).unwrap();
    file.design = design.map(|text| contract_syntax::DesignSource {
        path: "app.forma".into(),
        home: "app.forma".into(),
        text: text.into(),
        source_id: 1,
        bindable: false,
        package: None,
        root: None,
    });
    let tokens = contract_lower::var_tokens::Tokens::of(design, &[], file.theme.as_ref());
    let rewritten = contract_lower::var_tokens::rewrite(&mut file, &tokens);
    assert!(rewritten.refused.is_empty(), "{:?}", rewritten.refused);
    file
}

fn lower_frames_and_inline(
    src: &str,
    design: Option<&str>,
) -> (
    Result<Plan, contract_lower::LowerError>,
    Result<Plan, contract_lower::LowerError>,
) {
    lower_file(parse_with_design(src, design))
}

fn lower_file(
    file: contract_syntax::File,
) -> (
    Result<Plan, contract_lower::LowerError>,
    Result<Plan, contract_lower::LowerError>,
) {
    let checked = contract_types::check(&file, contract_lower::is_module_tag).unwrap();
    let analysis = contract_analyze::check(&checked).unwrap();
    let frames = contract_lower::lower_at_tier(
        &checked,
        &analysis,
        None,
        contract_lower::ComponentTier::Frames,
    );
    let inline = contract_lower::lower_inline(&checked, &analysis, None);
    (frames, inline)
}

#[test]
fn svg_tint_tints_match_inline_across_hex_token_light_dark_current_color_and_toggle() {
    let design = "forma app\n\ntheme\n  brand = #2563eb\n";
    let src = r##"component App:
  state active = false
  action flip:
    active = !active
  view:
    column:
      button "Flip" testId="flip" press=flip
      ShellIcon(size=16, color="#ef4444")
      ShellIcon(size=16, color="brand")
      ShellIcon(size=16, color="var(--brand)")
      ShellIcon(size=16, color="light-dark(#111111, #eeeeee)")
      ShellIcon(size=16, color="currentColor")
      ShellIcon(size=16, color=(active ? "#16a34a" : "#64748b"))
      PathIcon(size=16, color="#0ea5e9")
      PathIcon(size=16, color="brand")

component ShellIcon(size: number, color: string):
  view:
    svg width=size height=size viewBox="0 0 24 24" color=color:
      path d="M2 2h20v20H2z" fill="currentColor"

component PathIcon(size: number, color: string):
  view:
    svg width=size height=size viewBox="0 0 24 24":
      path d="M2 2h20v20H2z" color=color fill="currentColor"
"##;
    let (framed, inline) = lower_frames_and_inline(src, Some(design));
    let framed = framed.expect("framed accepts proved SVG tints");
    let inline = inline.expect("inline accepts SVG tints");
    let defs: Vec<&str> = framed
        .component_defs
        .iter()
        .map(|d| framed.str(d.name))
        .collect();
    assert_eq!(defs, vec!["PathIcon", "ShellIcon"]);
    assert_eq!(framed.component_uses.len(), 8);
    assert!(
        framed.component_def_frames.is_empty(),
        "pure display SVG tint icons stay on Slice-A pure display defs"
    );

    let mut r_f = boot(framed.redecode().unwrap()).unwrap();
    let mut r_i = boot(inline.redecode().unwrap()).unwrap();
    assert_eq!(snap_tree(&r_f), snap_tree(&r_i), "boot tree matches inline");

    let tap = |r: &mut Runner<StubData>| {
        let view = find_by_test_id(r, "flip").unwrap();
        r.dispatch(view, Event::Press).unwrap();
    };
    tap(&mut r_f);
    tap(&mut r_i);
    assert_eq!(
        snap_tree(&r_f),
        snap_tree(&r_i),
        "post-toggle tree matches inline"
    );
}

#[test]
fn svg_tint_invalid_and_mixed_call_sites_preserve_exact_diagnostic_id_and_span() {
    let invalid_all = r#"component App:
  view:
    column:
      ShellIcon(size=16, color="not-a-color")
      ShellIcon(size=16, color="also-bad")

component ShellIcon(size: number, color: string):
  view:
    svg width=size height=size viewBox="0 0 24 24" color=color:
      path d="M2 2h20v20H2z" fill="currentColor"
"#;
    let (f_err, i_err) = lower_frames_and_inline(invalid_all, None);
    let f_err = f_err.expect_err("framed must refuse invalid tint literal");
    let i_err = i_err.expect_err("inline must refuse invalid tint literal");
    assert_eq!(f_err.id, i_err.id, "diagnostic id must match inline");
    assert_eq!(
        f_err.span, i_err.span,
        "diagnostic span must match inline identically (P19)"
    );

    let mixed_valid_invalid = r##"component App:
  view:
    column:
      ShellIcon(size=16, color="#ef4444")
      ShellIcon(size=16, color="#2563eb")
      ShellIcon(size=16, color="definitely-not-a-color")

component ShellIcon(size: number, color: string):
  view:
    svg width=size height=size viewBox="0 0 24 24" color=color:
      path d="M2 2h20v20H2z" fill="currentColor"
"##;
    let (mf_err, mi_err) = lower_frames_and_inline(mixed_valid_invalid, None);
    let mf_err = mf_err.expect_err("framed must refuse mixed valid+invalid tint");
    let mi_err = mi_err.expect_err("inline must refuse mixed valid+invalid tint");
    assert_eq!(mf_err.id, mi_err.id);
    assert_eq!(mf_err.span, mi_err.span);
}

#[test]
fn svg_tint_mixed_proved_and_unproved_sites_selectively_inline_unproved_site() {
    let src = r##"component App:
  state dyn_tint = "#ef4444"
  action swap:
    dyn_tint = "#16a34a"
  view:
    column:
      button "Swap" testId="swap" press=swap
      ShellIcon(size=16, color="#2563eb")
      ShellIcon(size=16, color="#64748b")
      ShellIcon(size=16, color=dyn_tint)

component ShellIcon(size: number, color: string):
  view:
    svg width=size height=size viewBox="0 0 24 24" color=color:
      path d="M2 2h20v20H2z" fill="currentColor"
"##;
    let (framed, inline) = lower_frames_and_inline(src, None);
    let framed = framed.unwrap();
    let inline = inline.unwrap();
    assert_eq!(framed.component_defs.len(), 1);
    assert_eq!(
        framed.component_uses.len(),
        2,
        "only the two proved call sites stay compiled once; dynamic state site falls back inline"
    );

    let mut r_f = boot(framed.redecode().unwrap()).unwrap();
    let mut r_i = boot(inline.redecode().unwrap()).unwrap();
    assert_eq!(snap_tree(&r_f), snap_tree(&r_i));
    let v_f = find_by_test_id(&r_f, "swap").unwrap();
    let v_i = find_by_test_id(&r_i, "swap").unwrap();
    r_f.dispatch(v_f, Event::Press).unwrap();
    r_i.dispatch(v_i, Event::Press).unwrap();
    assert_eq!(snap_tree(&r_f), snap_tree(&r_i));
}

#[test]
fn conditional_svg_geometry_stays_inline_and_matches_inline() {
    let src = r##"component App:
  view:
    column:
      CondIcon(size=16, color="#ef4444", filled=true)
      CondIcon(size=16, color="#2563eb", filled=false)

component CondIcon(size: number, color: string, filled: bool):
  view:
    svg width=size height=size viewBox="0 0 24 24" color=color:
      if filled:
        path d="M2 2h20v20H2z" fill="currentColor"
      else:
        path d="M4 4h16v16H4z" fill="none" stroke="currentColor"
"##;
    let (framed, inline) = lower_frames_and_inline(src, None);
    let framed = framed.unwrap();
    let inline = inline.unwrap();
    assert!(
        framed.component_defs.is_empty(),
        "conditional SVG geometry must stay inline for build-time vector baking"
    );
    compare(
        "conditional svg geometry",
        (Outcome::Accepted(framed), Outcome::Accepted(inline)),
        &[],
    )
    .unwrap();
}

#[test]
fn selective_nested_parent_fallback_preserves_unrelated_siblings_and_matches_inline() {
    let src = r##"component App:
  state dyn_tint = "#ef4444"
  view:
    column:
      BadButtonParent(label="bad-a")
      BadButtonParent(label="bad-b")
      BadTintParent(tint=dyn_tint)
      BadTintParent(tint="#2563eb")
      Counter(id="c1")
      Counter(id="c2")
      Badge(label="ok-a")
      Badge(label="ok-b")
      ShellIcon(size=16, color="#ef4444")
      ShellIcon(size=16, color="#2563eb")

component Badge(label: string):
  view:
    text label

component ShellIcon(size: number, color: string):
  view:
    svg width=size height=size viewBox="0 0 24 24" color=color:
      path d="M2 2h20v20H2z" fill="currentColor"

component BadButtonParent(label: string):
  view:
    button:
      Badge(label=label)

component BadTintParent(tint: string):
  view:
    row:
      ShellIcon(size=16, color=tint)

component Counter(id: string):
  state count = 0
  action inc:
    count = count + 1
  view:
    button appearance="none" testId=`inc-${id}` press=inc:
      Badge(label=`${id}:${count}`)
"##;
    let (framed, inline) = lower_frames_and_inline(src, None);
    let framed = framed.unwrap();
    let inline = inline.unwrap();
    let defs: Vec<&str> = framed
        .component_defs
        .iter()
        .map(|d| framed.str(d.name))
        .collect();
    assert_eq!(defs, vec!["Badge", "Counter", "ShellIcon"]);

    let mut r_f = boot(framed.redecode().unwrap()).unwrap();
    let mut r_i = boot(inline.redecode().unwrap()).unwrap();
    assert_eq!(snap_tree(&r_f), snap_tree(&r_i));
    let b_f = find_by_test_id(&r_f, "inc-c1").unwrap();
    let b_i = find_by_test_id(&r_i, "inc-c1").unwrap();
    r_f.dispatch(b_f, Event::Press).unwrap();
    r_i.dispatch(b_i, Event::Press).unwrap();
    assert_eq!(snap_tree(&r_f), snap_tree(&r_i));
}

#[test]
fn nested_depth_16_and_17_boundary_matches_inline_and_validates() {
    let chain = |depth: usize| -> String {
        let mut s = String::from(
            "component App:\n  view:\n    column:\n      D0(label=\"first\")\n      D0(label=\"second\")\n",
        );
        for i in 0..depth {
            if i + 1 < depth {
                s.push_str(&format!(
                    "component D{i}(label: string):\n  view:\n    column:\n      D{}(label=label)\n",
                    i + 1
                ));
            } else {
                s.push_str(&format!(
                    "component D{i}(label: string):\n  view:\n    text label\n"
                ));
            }
        }
        s
    };

    for (depth, expected_defs) in [(16usize, 16usize), (17usize, 16usize)] {
        let src = chain(depth);
        let (framed, inline) = lower_frames_and_inline(&src, None);
        let framed = framed.unwrap();
        let inline = inline.unwrap();
        assert_eq!(framed.component_defs.len(), expected_defs, "depth={depth}");
        framed
            .redecode()
            .expect("plan encodes and validates within MAX_COMPONENT_DEPTH=16");
        compare(
            &format!("depth-{depth}"),
            (Outcome::Accepted(framed), Outcome::Accepted(inline)),
            &[],
        )
        .unwrap();
    }
}

#[test]
fn w1_seeded_svg_tint_arg_mutation_fails_differential_oracle() {
    let src = r##"component App:
  view:
    column:
      ShellIcon(size=16, color="#ef4444")
      ShellIcon(size=16, color="#2563eb")

component ShellIcon(size: number, color: string):
  view:
    svg width=size height=size viewBox="0 0 24 24" color=color:
      path d="M2 2h20v20H2z" fill="currentColor"
"##;
    let (framed, inline) = lower_frames_and_inline(src, None);
    let mut mutated = framed.unwrap();
    let inline = inline.unwrap();
    // Seeded mutation (TESTING.md W1): swap the tint arg of use 0 with use 1's tint arg.
    let u0_color = mutated.component_uses[0].args.start as usize + 1;
    let u1_color = mutated.component_uses[1].args.start as usize + 1;
    mutated.args.swap(u0_color, u1_color);

    let r_m = boot(mutated.redecode().unwrap()).unwrap();
    let r_i = boot(inline.redecode().unwrap()).unwrap();
    assert_ne!(
        snap_tree(&r_m),
        snap_tree(&r_i),
        "W1 seed: mutating a compiled SVG tint argument must be refused by the differential oracle"
    );

    // Seeded W1 wire mutation: depth-17 nested component def chain must be rejected by Plan::validate.
    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let unit = b.constant(&Value::Unit);
    let mut arms = Vec::new();
    for i in 0..17u32 {
        let arm = b
            .region(exact_plan::RegionKind::When, None, None, 0, unit, unit, 1)
            .1[0];
        b.component_def(
            &format!("SeedD{i}"),
            arm,
            exact_plan::DerivesRange::default(),
        );
        arms.push(arm);
    }
    for i in 0..16u32 {
        b.component_use(
            exact_plan::ComponentUsesRow {
                def: exact_plan::ComponentDefsId(i + 1),
                parent: None,
                arm: Some(arms[i as usize]),
                order: 0,
                args: exact_plan::ArgsRange::default(),
            },
            &[],
        );
    }
    assert!(
        b.finish().is_err(),
        "W1 seed: depth-17 nested component chain must be rejected by Plan::validate"
    );
}

/// `Note` stays inline for its role. A shared `Card` would hold a copy that lowers without
/// the caller's values, so `Card` stays inline too when the copy would need them. Then a
/// value the expansion refuses is refused.
#[test]
fn a_body_stays_inline_when_its_child_needs_the_callers_values() {
    // The child's element, the prop both calls pass down, and the shared uses, or `None`
    // when the page is refused.
    let cases = [
        (r#"text "x" padding=v"#, "number", ["1", "2"], Some(2)),
        (r#"text "x" padding=v"#, "number", ["1", "-4"], None),
        ("strong v", "string", [r#""a""#, r#""b""#], Some(2)),
        (
            r#"text "x" aria-hidden=v"#,
            "bool",
            ["true", "false"],
            Some(0),
        ),
        (
            r#"image "/a.png" alt="" loading=v"#,
            "string",
            [r#""lazy""#, r#""eager""#],
            Some(0),
        ),
        (
            r#"image v alt="""#,
            "string",
            [r#""symbol:gear""#, r#""symbol:gear""#],
            Some(0),
        ),
        (
            r#"text "x" color=v"#,
            "string",
            [r#""red""#, r#""blue""#],
            Some(0),
        ),
        (
            r#"input id="entry" aria-label="e" value=v"#,
            "string",
            [r#""a""#, r#""b""#],
            Some(2),
        ),
        (
            r#"input type=v aria-label="e""#,
            "string",
            [r#""email""#, r#""password""#],
            Some(0),
        ),
        (
            "row a11y-merge=v:\n        text \"x\"",
            "bool",
            ["true", "false"],
            Some(0),
        ),
        (
            "svg viewBox=\"0 0 9 9\" width=9 height=9:\n        circle r=3 opacity=v",
            "number",
            ["1", "0.5"],
            Some(0),
        ),
        (
            r#"text v popover="auto""#,
            "string",
            [r#""a""#, r#""b""#],
            Some(0),
        ),
        (
            "scroll:\n        text v",
            "string",
            [r#""a""#, r#""b""#],
            Some(0),
        ),
        (
            "with style(color=v):\n        text \"x\"",
            "string",
            [r##""#ff0000""##, r#""blue""#],
            Some(0),
        ),
        (
            "with style(color-scheme=v):\n        text \"x\"",
            "string",
            [r#""light""#, r#""system""#],
            None,
        ),
        (
            "with style(font-size=v):\n        text \"x\"",
            "number",
            ["12", "14"],
            Some(2),
        ),
        (
            "with style(font-size=v):\n        text \"x\"",
            "number",
            ["12", "-4"],
            None,
        ),
        (
            "column role=\"tabpanel\" padding=v:\n        text \"x\"",
            "number",
            ["1", "2"],
            Some(0),
        ),
        (
            r#"text "x" width=v.w"#,
            "Box",
            ["Box(w=1)", "Box(w=2)"],
            Some(2),
        ),
        (
            r#"text "x" width=match v { case some(b) => b.w, case none => 1 }"#,
            "Box?",
            ["some(Box(w=2))", "none"],
            Some(2),
        ),
        (
            r#"text "x" width=v.label"#,
            "Named",
            [r#"Named(label="1px")"#, r#"Named(label="2px")"#],
            Some(0),
        ),
    ];
    for (child, ty, [a, b], uses) in cases {
        let src = format!(
            r#"type Box = {{
  w: number,
}}
type Named = {{
  label: string,
}}
component App:
  action go:
    focus("entry")
  view:
    column height=600:
      button "go" press=go
      Card(v={a})
      Card(v={b})

component Card(v: {ty}):
  view:
    column min-height=0 a11y-merge=true:
      text "card"
      Note(v=v)

component Note(v: {ty}):
  view:
    column min-height=0 role="note":
      {child}
"#
        );
        let (framed, inline) = lower_frames_and_inline(&src, None);
        assert_eq!(framed.as_ref().err(), inline.as_ref().err(), "{child}");
        assert_eq!(
            framed.as_ref().ok().map(|p| p.component_uses.len()),
            uses,
            "{child}"
        );
        let (Ok(framed), Ok(inline)) = (framed, inline) else {
            continue;
        };
        let [framed, inline] =
            [framed, inline].map(|plan| snap_tree(&boot(plan.redecode().unwrap()).unwrap()));
        assert_eq!(framed, inline, "{child}");
    }
}

/// `Card` is used twice and holds the only call that places `Item`. Its body cannot show
/// `Item` what surrounds the card, so a place that `Item` may not have is refused as it is
/// when the calls expand.
#[test]
fn a_copied_child_is_refused_where_its_place_does_not_allow_it() {
    let menu = r#"column popover="auto" id="menu""#;
    for (place, item, refusal) in [
        (menu, r#"button appearance="auto""#, "lower-button-context"),
        (menu, "button class=Native", "lower-button-context"),
        (
            "column",
            r#"column wrap-flow="both" position="absolute""#,
            "lower-attr-value",
        ),
    ] {
        let src = format!(
            r#"style Native
  appearance="auto"
component App:
  view:
    column:
      {place}:
        view:
          Card()
          Card()
component Card:
  view:
    column:
      Item()
component Item:
  view:
    column role="note":
      {item}:
        text "x"
"#
        );
        let (shared, inline) = lower_frames_and_inline(&src, None);
        assert_eq!(shared.as_ref().err(), inline.as_ref().err(), "{item}");
        assert_eq!(inline.unwrap_err().id, refusal, "{item}");
    }
}

/// Lowering reads these values as written, so a component that takes one from a prop
/// stays inline. A choice between text fields can still share a body.
#[test]
fn a_value_that_lowers_only_as_a_literal_keeps_a_component_inline() {
    for (element, ty, [a, b], uses) in [
        (
            r#"input type=v aria-label="e""#,
            "string",
            [r#""email""#, r#""password""#],
            0,
        ),
        (
            r#"input type=(v ? "text" : "password") aria-label="e""#,
            "bool",
            ["true", "false"],
            2,
        ),
        (
            r#"input type="file" accept=v aria-label="Media""#,
            "string",
            [r#""image/*""#, r#""video/*""#],
            0,
        ),
        (
            r#"text "x" width=match v { case some(n) => n, case none => 1 }"#,
            "number?",
            ["some(2)", "none"],
            0,
        ),
        (
            r#"image "/a.png" alt="" -exact-safe-area-extend=v"#,
            "string",
            [r#""top""#, r#""bottom""#],
            0,
        ),
        (
            "row a11y-merge=v:\n        text \"x\"",
            "bool",
            ["true", "false"],
            0,
        ),
    ] {
        let src = format!(
            r#"component App:
  view:
    column:
      Card(v={a})
      Card(v={b})

component Card(v: {ty}):
  view:
    column:
      {element}
"#
        );
        let (framed, inline) = lower_frames_and_inline(&src, None);
        let (framed, inline) = (framed.expect(element), inline.expect(element));
        assert_eq!(framed.component_uses.len(), uses, "{element}");
        let [framed, inline] =
            [framed, inline].map(|plan| snap_tree(&boot(plan.redecode().unwrap()).unwrap()));
        assert_eq!(framed, inline, "{element}");
    }
}

/// `with style` gives its values to what the caller lowers under it. A shared body lowers
/// apart from its calls, so a call under `with style` expands.
#[test]
fn with_style_reaches_a_component_used_under_it() {
    let red = "with style(color=\"#ff0000\"):";
    let blue = "with style(color=\"#0000ff\"):";
    let slot = |body: &str| format!("component Tinted:\n  slot\n  view:\n    row:\n      {body}\n");
    let line = "component Line(name: string):\n  view:\n    row:\n      text name\n";
    let uses = |component: &str| {
        format!("      {component}(name=\"one\")\n      {component}(name=\"two\")\n")
    };
    let filled = "      Tinted():\n        text \"one\"\n      Tinted():\n        text \"two\"\n";
    // The calls, the components, and how many calls share a body. In the fourth app, each
    // `Tinted` body holds a copy of `Line`, under its own `with style`.
    for (calls, components, shared) in [
        (
            format!("      {red}\n        Line(name=\"one\")\n      {blue}\n        Line(name=\"two\")\n"),
            line.to_owned(),
            0,
        ),
        (
            format!("      {red}\n        Line(name=\"three\")\n{}", uses("Line")),
            line.to_owned(),
            2,
        ),
        (
            uses("Tinted"),
            format!("component Tinted(name: string):\n  view:\n    row:\n      {red}\n        text name\n"),
            2,
        ),
        (
            uses("Tinted"),
            format!("component Tinted(name: string):\n  view:\n    row:\n      {red}\n        Line(name=name)\n{line}"),
            2,
        ),
        (filled.to_owned(), slot(&format!("{red}\n        children")), 0),
        (filled.to_owned(), slot("children"), 2),
    ] {
        let src = format!("component App:\n  view:\n    column:\n{calls}\n{components}");
        let (framed, inline) = lower_frames_and_inline(&src, None);
        let (framed, inline) = (framed.expect(&src), inline.expect(&src));
        assert_eq!(framed.component_uses.len(), shared, "{src}");
        let [framed, inline] =
            [framed, inline].map(|plan| snap_tree(&boot(plan.redecode().unwrap()).unwrap()));
        assert_eq!(framed, inline, "{src}");
    }
}

/// Two calls of a `Card(v, on)` whose view is `view`, after `derives`.
fn two_cards((ty, one, two): (&str, &str, &str), derives: &str, view: &str) -> String {
    format!("style Timed\n  animation-timeline=\"--drag\"\nkeyframes fade\n  from opacity=0\n  to opacity=1\nfn pad(n: number) -> string = n == 1 ? \"4px\" : \"8px\"\ncomponent App\n  view\n    column\n      Card(v={one}, on=true)\n      Card(v={two}, on=false)\ncomponent Card(v: {ty}, on: bool)\n{derives}  view\n    {view}\n")
}

/// Whether the two calls share a body, which must then draw what expansion does.
fn shares(
    name: &str,
    (framed, inline): (
        Result<Plan, contract_lower::LowerError>,
        Result<Plan, contract_lower::LowerError>,
    ),
) -> bool {
    let (framed, inline) = match (framed, inline) {
        (Ok(framed), Ok(inline)) => (framed, inline),
        (framed, inline) => {
            let [framed, inline] =
                [framed, inline].map(|plan| plan.map(|_| ()).map_err(|e| (e.id, e.span)));
            assert_eq!(framed, inline, "{name}");
            return false;
        }
    };
    let shared = !framed.component_defs.is_empty();
    let [framed, inline] =
        [framed, inline].map(|plan| boot(plan.redecode().unwrap()).map(|r| snap_tree(&r)));
    assert_eq!(framed, inline, "{name}");
    shared
}

/// A box shorthand with one value for every side, and a `flex` whose results are literals, need no
/// expansion. Any other value stays inline, where it is split or refused.
#[test]
fn a_shorthand_that_a_derive_supplies_shares_the_body_when_lowering_can_split_it() {
    const N: (&str, &str, &str) = ("number", "1", "2");
    const S: (&str, &str, &str) = ("string", r#""1px 2px""#, r#""3px""#);
    const O: (&str, &str, &str) = ("option<string>", r#"some("1px 2px")"#, "none");
    for (props, derives, rows, shared) in [
        (
            N,
            "  derive t = on ? \"12px\" : \"4px\"\n",
            "border-radius=t",
            true,
        ),
        (N, "", "padding=`${v}px`", true),
        (N, "", "padding=pad(v)", true),
        (N, "  derive t = \"1\" + \"2px\"\n", "padding=t", true),
        (
            N,
            "  derive t = on ? \"12px 2px\" : \"4px\"\n",
            "border-radius=t",
            false,
        ),
        (
            N,
            "  derive t = on ? \"10px / 4px\" : \"4px\"\n",
            "border-radius=t",
            false,
        ),
        (
            N,
            "  derive t = on ? \"12zz\" : \"4px\"\n",
            "border-radius=t",
            false,
        ),
        (
            N,
            "",
            "border-radius=(on ? `${v}%` : \"calc(1ch + 2px)\")",
            true,
        ),
        (N, "", "padding=`${v}px 2px`", false),
        // The web prints no other template with a live number.
        (N, "", "padding=`calc(${v}rem + 1px)`", false),
        (N, "", "padding=`1${v}px`", false),
        // A shared page stops at a padding below zero, and an expanded one ignores it.
        (("number", "-1", "2"), "", "padding=`${v}px`", false),
        (S, "", "padding=v", false),
        (S, "  derive t = on ? v : \"3px\"\n", "padding=t", false),
        (S, "  state own = \"1px\"\n", "padding=own", false),
        (
            O,
            "  derive t = \"4px\"\n",
            "padding=(match v { case some(t) => t, case none => \"2px\" })",
            false,
        ),
        (N, "  derive t = \"0 1 auto\"\n", "flex=t", true),
        (
            N,
            "  derive t = \"0 1 auto\"\n",
            "flex=(on ? t : \"1\")",
            true,
        ),
        (N, "  derive t = 2\n", "flex=t", true),
        (N, "  derive t = -2\n", "flex=t", false),
        (N, "  derive t = \"nope\"\n", "flex=t", false),
        (
            N,
            "  derive t = on ? \"1\" : \"0 1 auto\"\n",
            "flex=t",
            false,
        ),
        (
            O,
            "  derive t = \"1\"\n",
            "flex=(match v { case some(t) => t, case none => \"2\" })",
            false,
        ),
        // A name of a `keyframes` and the literal regions are checked where they are expanded.
        (
            N,
            "  derive t = on ? \"nofade 1s\" : \"none\"\n",
            "animation=t",
            false,
        ),
        (
            N,
            "  derive t = \"none\"\n",
            "-exact-safe-area-ignore=t",
            false,
        ),
    ] {
        let source = two_cards(props, derives, &format!("column {rows}\n      text \"x\""));
        let name = format!("{derives}{rows}");
        assert_eq!(
            shares(&name, lower_frames_and_inline(&source, None)),
            shared,
            "{name}"
        );
    }
    let hidden =
        "column\n      for t in [v] key=t\n        column flex=t padding=t\n          text \"x\"";
    let source = two_cards(("number", "3", "4"), "  derive t = \"1\"\n", hidden);
    assert!(!shares(
        "a loop hides the derive",
        lower_frames_and_inline(&source, None)
    ));
}

/// A page with a call that has a key compiles again and shares more bodies. The other calls keep
/// the words, the animations and the tokens that only expansion, or a native host, can read.
#[test]
fn a_page_that_keeps_keyed_calls_still_expands_what_needs_a_literal() {
    let design = "forma app\n\ntheme\n  duration.fast = 120ms\n  card-min = 90px\n";
    for (one, two, view, shared) in [
        (
            "1px",
            "2px",
            "column outline-width=v\n      text \"x\"",
            true,
        ),
        // A host refuses this word, and must see it.
        (
            "self-start",
            "center",
            "column align-items=v\n      text \"x\"",
            false,
        ),
        // Only a literal selects the renderer that can justify the text.
        ("justify", "center", "text \"x\" text-align=v", false),
        (
            "pan-x",
            "none",
            "column touch-action=v\n      text \"x\"",
            false,
        ),
        ("flex", "none", "column display=v\n      text \"x\"", false),
        (
            "sticky",
            "relative",
            "column position=v\n      text \"x\"",
            false,
        ),
        (
            "scroll",
            "hidden",
            "column overflow-y=v height=40\n      text \"x\"",
            false,
        ),
        (
            "fade 1s",
            "none",
            "column animation=v\n      text \"x\"",
            false,
        ),
        (
            "opacity duration.fast",
            "none",
            "column transition=v\n      text \"x\"",
            false,
        ),
        (
            "minmax(card-min, 1fr) 1fr",
            "1fr",
            "column display=\"grid\" grid-template-columns=v\n      text \"x\"",
            false,
        ),
    ] {
        let source = two_cards(
            ("string", &format!("{one:?}"), &format!("{two:?}")),
            "",
            view,
        );
        let mut file = parse_with_design(&source, Some(design));
        file.names.vnext_mut().keep_keyed_calls = true;
        assert_eq!(shares(view, lower_file(file)), shared, "{view}");
    }
}

/// A call with a key keeps its frame where the component reads motion or grid tracks from a prop,
/// and checks the strings that it supplies.
#[test]
fn a_call_with_a_key_supplies_motion_and_tracks() {
    let design = "forma app\n\ntheme\n  duration.fast = 120ms\n  card-min = 90px\n";
    let svg = "svg width=10 height=10 viewBox=\"0 0 10 10\"\n      path d=\"M0 0h9\" transition=`opacity ${v}`";
    for (one, view, refusal) in [
        (
            "opacity 120ms",
            "column transition=v\n      text \"x\"",
            None,
        ),
        ("120ms", svg, None),
        ("fade 1s", "column animation=v\n      text \"x\"", None),
        (
            "40px 1fr",
            "column display=\"grid\" grid-template-columns=v\n      text \"x\"",
            None,
        ),
        (
            "nofade 1s",
            "column animation=v\n      text \"x\"",
            Some(("lower-animation-name", "keyframes nofade")),
        ),
        (
            "fade 1s infinite",
            "column animation=v class=Timed\n      text \"x\"",
            Some(("lower-timeline-endless", "")),
        ),
        (
            "wide 1s",
            "column transition=v\n      text \"x\"",
            Some(("lower-attr-value", "`wide`")),
        ),
        (
            "opacity duration.fast",
            "column transition=v\n      text \"x\"",
            Some(("lower-attr-value", "Write \"opacity 120ms\"")),
        ),
        (
            "duration.fast",
            svg,
            Some(("lower-attr-value", "Write \"120ms\"")),
        ),
        (
            "minmax(card-min, 1fr)",
            "column display=\"grid\" grid-template-columns=v\n      text \"x\"",
            Some(("lower-attr-value", "Write \"minmax(90px, 1fr)\"")),
        ),
        // A call can choose the part of a template that its component writes.
        (r#"(wide ? "90ms" : "120ms")"#, svg, None),
        (
            r#"(wide ? "120ms" : "duration.fast")"#,
            svg,
            Some(("lower-attr-value", "Write \"120ms\"")),
        ),
        (
            "duration.fast",
            "column transition=`opacity ${v} linear ${wait}ms`\n      text \"x\"",
            Some(("lower-attr-value", "Write \"120ms\"")),
        ),
        (
            "minmax(card-min, 1fr)",
            "column display=\"grid\" grid-template-columns=`${v} ${wait}px`\n      text \"x\"",
            Some(("lower-attr-value", "Write \"minmax(90px, 1fr)\"")),
        ),
        (
            r#"(wide ? "fade" : "nofade")"#,
            "column animation=`${v} 1s`\n      text \"x\"",
            Some(("lower-animation-name", "keyframes nofade")),
        ),
        // `transform` lowers to rows that depend on what the `transition` names.
        (
            "transform 1s",
            "column transform=\"translate(4px, 0)\" transition=v\n      text \"x\"",
            Some(("lower-component-key", "")),
        ),
    ] {
        let one = if one.starts_with('(') {
            one.to_owned()
        } else {
            format!("{one:?}")
        };
        let source = two_cards(("string", &one, &one), "  state wait = 40\n", view).replacen(
            "  view\n",
            "  state wide = true\n  view\n",
            1,
        );
        let lower = |source: &str| {
            let mut file = parse_with_design(source, Some(design));
            file.names.vnext_mut().keep_keyed_calls = true;
            lower_file(file)
        };
        let keyed = lower(
            &source
                .replace("on=true)", "on=true) key=1")
                .replace("on=false)", "on=false) key=2"),
        )
        .0;
        match (keyed, refusal) {
            (Ok(keyed), None) => {
                assert_eq!(keyed.component_uses.len(), 2, "{view}");
                // The core that these tests boot draws no computed tracks.
                if !view.contains("grid") {
                    let inline = lower(&source).1.unwrap();
                    let [keyed, inline] =
                        [keyed, inline].map(|plan| snap_tree(&boot(plan).unwrap()));
                    assert_eq!(keyed, inline, "{view}");
                }
            }
            (Err(e), Some((id, words))) => {
                assert_eq!(e.id, id, "{view}: {e}");
                assert!(e.message.contains(words), "{e}");
            }
            (keyed, _) => panic!("{one} {view}: {:?}", keyed.map(|_| ())),
        }
    }
}

/// A call with a key keeps its frame when a derive chooses how a box is placed or clipped.
#[test]
fn a_call_with_a_key_keeps_a_box_that_a_derive_chooses() {
    let mut compared = 0;
    for (row, yes, no) in [
        ("position", "absolute", "relative"),
        ("overflow-x", "scroll", "hidden"),
        ("overflow-y", "hidden", "visible"),
        ("display", "none", "flex"),
    ] {
        for word in [format!("{yes:?}"), format!("on ? {yes:?} : {no:?}")] {
            let source = two_cards(
                ("number", "1", "2"),
                &format!("  derive word = {word}\n"),
                &format!("column {row}=word\n      text \"x\""),
            );
            let lower = |source: &str| {
                let mut file = parse_with_design(source, None);
                file.names.vnext_mut().keep_keyed_calls = true;
                lower_file(file)
            };
            let keyed = source
                .replace("on=true)", "on=true) key=1")
                .replace("on=false)", "on=false) key=2");
            let keyed = lower(&keyed)
                .0
                .unwrap_or_else(|e| panic!("{row}={word}: {e}"));
            assert_eq!(keyed.component_uses.len(), 2, "{row}={word}");
            // The core that these tests boot refuses to compute some of these rows.
            if let Ok(keyed) = boot(keyed) {
                compared += 1;
                assert_eq!(
                    snap_tree(&keyed),
                    snap_tree(&boot(lower(&source).1.unwrap()).unwrap()),
                    "{row}={word}"
                );
            }
        }
    }
    assert!(compared > 0);
}

#[test]
fn aria_bools_and_literal_choices_share_a_body() {
    // Each element and whether its component's calls can share a body.
    for (element, shared) in [
        (r#"button "x" aria-pressed=(on ? "true" : "mixed")"#, true),
        (r#"button "x" aria-current=(on ? "page" : "")"#, true),
        (r#"button "x" aria-sort=(on ? "ascending" : "none")"#, true),
        (
            r#"button "x" aria-pressed=(on ? "mixed" : spoken(on))"#,
            true,
        ),
        (r#"button "x" aria-hidden=(count > 1)"#, true),
        (r#"button "x" aria-expanded=opened"#, true),
        (
            r#"button "x" aria-expanded=(match open { case some(v) => v, case none => false })"#,
            true,
        ),
        (
            r#"button "x" aria-pressed=(match kind { case On => "true", case Off => "false" })"#,
            true,
        ),
        (r#"button "x" aria-live=(on ? "polite" : "off")"#, true),
        (r#"button "x" aria-live=word"#, false),
        (r#"button "x" tabindex=(on ? 0 : -1)"#, true),
        (
            r##"view background-color=(match kind { case On => "#112233", case Off => "#445566" })"##,
            true,
        ),
        (
            r#"button "x" backgroundMaterial=(on ? "glass" : "none")"#,
            true,
        ),
        (
            r#"image "/a.png" alt="" decoding=(on ? "SYNC" : "async")"#,
            true,
        ),
        (
            r#"image "/a.png" alt="" loading=(on ? "lazy" : "eager")"#,
            true,
        ),
        (r#"button "x" outline-style=(on ? "none" : "unset")"#, false),
    ] {
        let src = format!(
            r#"enum Kind = On | Off
fn spoken(on: bool) -> string:
  on ? "true" : "false"
component App:
  view:
    column:
      Item(on=true, open=some(true), word="polite", count=1, kind=Kind.On)
      Item(on=false, open=none, word="off", count=2, kind=Kind.Off)
component Item(on: bool, open: bool?, word: string, count: number, kind: Kind):
  state opened = false
  view:
    column:
      {element}
"#
        );
        let (framed, inline) = lower_frames_and_inline(&src, None);
        let (framed, inline) = (framed.expect(element), inline.expect(element));
        assert_eq!(!framed.component_defs.is_empty(), shared, "{element}");
        let tree = |plan: Plan| snap_tree(&boot(plan.redecode().unwrap()).unwrap());
        assert_eq!(tree(framed), tree(inline), "{element}");
    }
}

/// An authored test runs without a presenter and does not read the outline.
#[test]
fn a_computed_outline_style_starts_in_an_authored_test() {
    use exact_core_plan::{native_tables::NativeTables, StyleColumn};
    let src = r#"component App:
  view:
    column:
      Item(on=true)
      Item(on=false)
component Item(on: bool):
  view:
    column:
      button "x" outline-style=(on ? "none" : "unset")
"#;
    let (framed, inline) = lower_frames_and_inline(src, None);
    for plan in [framed.unwrap(), inline.unwrap()] {
        let plan = plan.redecode().unwrap();
        let links = exact_core_link::development(&plan, StyleColumn::Ios, false);
        let mut links = exact_core_link::lenient(links);
        links.native = Some(&NativeTables::UNPAINTED);
        exact_core_plan::boot_selected(plan, 1, Default::default(), "/", 0., links).unwrap();
    }
}

#[test]
fn a_word_from_the_caller_keeps_the_inline_refusal() {
    for element in [
        "image \"/a.png\" alt=\"\" loading=word",
        "button \"x\" aria-pressed=word",
        "button \"x\" aria-live=word",
        "button \"x\" backgroundMaterial=word",
    ] {
        let src = format!(
            r#"component App:
  view:
    column:
      Item(on=true, word="bogus")
      Item(on=false, word="bogus")
component Item(on: bool, word: string):
  view:
    {element}
"#
        );
        let (framed, inline) = lower_frames_and_inline(&src, None);
        let refusal = inline.expect_err(element);
        assert_eq!(refusal.id, "lower-attr-value", "{element}");
        assert_eq!(framed.expect_err(element), refusal, "{element}");
    }
}

#[test]
fn a_view_binding_does_not_read_as_the_bool_prop_it_hides() {
    let src = r#"component App:
  view:
    column:
      Row(flag=true, label=some("true"))
      Row(flag=false, label=some("mixed"))
component Row(flag: bool, label: string?):
  view:
    column:
      match label:
        case some(flag):
          button "x" aria-pressed=flag
        case none:
          text "none"
"#;
    let (framed, inline) = lower_frames_and_inline(src, None);
    let (framed, inline) = (framed.unwrap(), inline.unwrap());
    assert!(framed.component_defs.is_empty());
    let tree = |plan: Plan| snap_tree(&boot(plan.redecode().unwrap()).unwrap());
    assert_eq!(tree(framed), tree(inline));
}

/// A shared page refuses a bad size as it starts, and an expanded page can ignore it. A body
/// is shared when each value of the `bool`s and enums that its number reads is a good one.
#[test]
fn a_number_chosen_by_a_bounded_input_shares_a_body_when_every_choice_is_valid() {
    let sizes = [r#"size="ok""#, r#"size="odd""#];
    let all = |value: &str| {
        let flags: Vec<_> = "abcdef".chars().map(|c| format!("{c}={value}")).collect();
        flags.join(", ")
    };
    let (on, off) = (all("true"), all("false"));
    let flags = "a: bool, b: bool, c: bool, d: bool, e: bool, f: bool";
    let sum: Vec<_> = "abcdef".chars().map(|c| format!("({c} ? 1 : 2)")).collect();
    let sum = sum.join(" + ");
    let text = |value: &str| format!("  view:\n    text \"a\" font-size={value}\n");
    let derive = |value: &str| format!("  derive px = {value}\n{}", text("px"));
    // The inputs, what two calls pass, the body, and how many calls share it.
    for (inputs, calls, body, shared) in [
        ("size: Size", sizes, text("good(size)"), 2),
        ("size: Size", sizes, derive("good(size)"), 2),
        ("size: Size", sizes, text("bad(size)"), 0),
        ("size: Size", sizes, derive("bad(size)"), 0),
        // No call passes the word whose number is refused.
        ("size: Size", [sizes[0]; 2], text("bad(size)"), 0),
        (
            "size: Size",
            sizes,
            "  view:\n    text \"a\" z-index=(good(size) / 32)\n".into(),
            0,
        ),
        ("large: bool", ["large=true", "large=false"], derive("large ? 24 : 16"), 2),
        ("n: number", ["n=1", "n=5"], derive("n > 3 ? 24 : 16"), 2),
        // A constant that the row refuses.
        ("n: number", ["n=1", "n=5"], derive("4 - 8"), 0),
        // A style's argument is a typed local.
        (
            "size: Size",
            sizes,
            "  view:\n    text \"a\" style=[Sized(size)]\n".into(),
            2,
        ),
        // The state multiplies the choices of the prop.
        (
            "size: Size",
            sizes,
            "  state on = false\n  action go:\n    on = !on\n  view:\n    button \"a\" press=go font-size=(good(size) + (on ? 1 : 0))\n".into(),
            2,
        ),
        // The item `px` hides the derive.
        (
            "size: Size",
            sizes,
            "  derive px = good(size)\n  view:\n    column:\n      for px in [16, -4] key=px:\n        text \"a\" font-size=px\n".into(),
            0,
        ),
        // Sixty-four combinations are checked, and more are not.
        (flags, [&on, &off], text(&format!("({sum})")), 2),
        (
            &format!("{flags}, size: Size"),
            [&format!("{on}, {}", sizes[0]), &format!("{off}, {}", sizes[1])],
            text(&format!("({sum} + good(size))")),
            0,
        ),
    ] {
        let src = format!(
            r#"enum Size = "ok" | "odd"
fn good(size: Size) -> number = size == "ok" ? 16 : 24
fn bad(size: Size) -> number = size == "ok" ? 16 : -4
style Sized(size: Size):
  font-size=good(size)
component App:
  view:
    column:
      Glyph({})
      Glyph({})
component Glyph({inputs}):
{body}"#,
            calls[0], calls[1]
        );
        let (framed, inline) = lower_frames_and_inline(&src, None);
        let (framed, inline) = (framed.expect(&src), inline.expect(&src));
        assert_eq!(framed.component_uses.len(), shared, "{src}");
        let [framed, inline] = [framed, inline].map(|plan| {
            let page = boot(plan.redecode().unwrap());
            page.map(|page| snap_tree(&page)).ok()
        });
        assert_eq!(framed, inline, "{src}");
    }
}

/// `Icon` reads its size from a record, so it has no shared body of its own. `Card` holds a copy.
#[test]
fn a_shared_body_copies_an_svg_that_omits_its_defaulted_tint() {
    let omitted = r##"type Box = { w: number }
component App:
  view:
    column:
      Card(box=Box(w=24))
      Card(box=Box(w=16))
component Card(box: Box):
  view:
    row:
      Icon(box=box)
      text "card"
component Icon(box: Box, tint: string = "currentColor"):
  view:
    svg viewBox="0 0 24 24" width=box.w height=24 color=tint aria-hidden=true:
      path d="M0 0 L24 24" stroke="currentColor" fill="none"
"##;
    let (framed, inline) = lower_frames_and_inline(omitted, None);
    let (framed, inline) = (framed.unwrap(), inline.unwrap());
    assert_eq!(framed.component_uses.len(), 2);
    assert_eq!(
        snap_tree(&boot(framed.redecode().unwrap()).unwrap()),
        snap_tree(&boot(inline.redecode().unwrap()).unwrap()),
    );
    let supplied = omitted.replace("Icon(box=box)", r#"Icon(box=box, tint="currentColor")"#);
    let (supplied, _) = lower_frames_and_inline(&supplied, None);
    assert_eq!(framed.encode(), supplied.unwrap().encode());

    // A default that is not one color is refused where the expanded page refuses it.
    for bad in ["#111 #222", "-#111"] {
        let src = omitted.replace(r#"= "currentColor""#, &format!("= \"{bad}\""));
        let (framed, inline) = lower_frames_and_inline(&src, None);
        assert_eq!(framed.expect_err(bad), inline.expect_err(bad));
    }
}
