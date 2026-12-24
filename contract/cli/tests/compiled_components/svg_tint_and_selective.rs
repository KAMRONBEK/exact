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
    let file = parse_with_design(src, design);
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
            Some(0),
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
