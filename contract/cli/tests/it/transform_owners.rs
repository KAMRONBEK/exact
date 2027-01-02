//! Handles that compete for one transform target (`lower-transform-drag-owners`).
use super::transform_binding::{NoData, GEOMETRY, RELEASE};
use crate::exact_runner::{Kernel, Runner};

const OWNERS: &str = "lower-transform-drag-owners";

fn ownership_source(view: &str) -> String {
    let view: String = view.lines().map(|line| format!("      {line}\n")).collect();
    format!(
        "component App\n  state n = 0\n  state on = true\n  state choice = some(1)\n  state rows = [1, 2]\n  action geometry({GEOMETRY})\n    n = 1\n  action release({RELEASE})\n    n = 2\n  view\n    column\n{view}"
    )
}

fn photo(name: &str) -> String {
    format!(
        "column overflow=\"hidden\"\n  column id={name} width=\"100%\" height=\"100%\" box-sizing=\"border-box\"\n    column transformDragFor={name} transformgeometry=geometry transformrelease=release"
    )
}

fn indented(body: &str) -> String {
    body.lines().map(|line| format!("  {line}\n")).collect()
}

fn nested_transform_targets(body: &str) -> String {
    ownership_source(&format!(
        "column overflow=\"hidden\"\n  column id=\"outer\" width=\"100%\" height=\"100%\" box-sizing=\"border-box\" overflow=\"hidden\"\n    column id=\"inner\" width=\"100%\" height=\"100%\" box-sizing=\"border-box\"\n{}",
        indented(&indented(&indented(body)))
    ))
}

fn transform_choice(condition: &str) -> String {
    format!("if {condition}\n  column transformDragFor=\"outer\" transformgeometry=geometry transformrelease=release\nelse\n  column transformDragFor=\"inner\" transformgeometry=geometry transformrelease=release")
}

/// The lines of the ownership warnings `src` earns; a target that cannot bind
/// earns its own warning, which these cases do not count.
fn owner_warnings(src: &str) -> Vec<u32> {
    super::warnings::warned(src)
        .into_iter()
        .filter(|(id, _)| id == OWNERS)
        .map(|(_, line)| line)
        .collect()
}

#[test]
fn simultaneous_transform_targets_name_both_binding_sites() {
    // The id is scoped to strict ancestors: equal spellings can name different targets.
    for other in ["\"other\"", "\"photo\""] {
        let src = ownership_source(&format!("{}\n{}", photo("\"photo\""), photo(other)));
        assert_eq!(owner_warnings(&src), [14, 17]);
        let (_, warnings) = contract::compile_warned(&src);
        for w in warnings {
            assert!(w.message.contains("first valid target"), "{w}");
            assert!(w.message.contains("never stolen"), "{w}");
            assert!(
                w.message
                    .contains("Mount handles only for the active target"),
                "{w}"
            );
        }
    }
}

#[test]
fn constant_templates_and_strings_resolve_to_the_same_transform_target() {
    for (id, binding) in [
        ("\"first\"", "`first`"),
        ("`first`", "\"first\""),
        ("\"first\"", "`fir${\"st\"}`"),
    ] {
        let first = photo(id).replace(
            &format!("transformDragFor={id}"),
            &format!("transformDragFor={binding}"),
        );
        let src = ownership_source(&format!("{first}\n{}", photo("\"second\"")));
        assert_eq!(owner_warnings(&src), [14, 17], "{src}");
        assert!(owner_warnings(&ownership_source(&first)).is_empty());
    }
}

/// The checks can hold a fill once for several places. `Row` has a shared body, so that the
/// warnings read the view of the checks.
#[test]
fn handles_in_a_repeated_fill_compete_if_two_places_can_show() {
    let page = nested_transform_targets(
        "Frame(wide=on, mode=Mode.B)\n  Handle(by=n, move=geometry, done=release)\nRow(name=\"a\")\nRow(name=\"b\")\nRow(name=\"c\")",
    );
    for (places, lines) in [
        ("children\nchildren", 2),
        (
            "for row in [1, 2] key=row\n  if row == 1\n    children\n  else\n    children",
            2,
        ),
        // No row takes the first arm, so only the later places show their handles.
        (
            "for row in [1, 2] key=row\n  if row == 9\n    if wide\n      children\n  elif row == 1\n    children\n  else\n    children",
            2,
        ),
        ("if wide\n  children\nelse\n  children", 0),
        ("match mode\n  A\n    children\n  B\n    children", 0),
        ("if wide\n  if far(1)\n    children\nelse\n  children", 0),
    ] {
        for shown in ["open", "far(by)"] {
            let places = indented(&indented(&indented(places)));
            let source = format!(
                "enum Mode = A | B
fn far(n: number) -> bool = n * n > 4
{page}component Frame(wide: bool, mode: Mode)
  slot
  view
    column
{places}component Handle(by: number, move: action(number, number, number, number), done: action(number, number, number, number, number, number))
  state open = false
  view
    if {shown}
      column transformDragFor=\"outer\" transformgeometry=move transformrelease=done
    else
      column transformDragFor=\"inner\" transformgeometry=move transformrelease=done
component Row(name: string)
  view
    row
      text name
      text \"row\"
"
            );
            assert_eq!(owner_warnings(&source).len(), lines, "{shown} {places}");
        }
    }
}

/// Each arm is for one row, and the state of one row says nothing of the other's.
#[test]
fn the_states_of_two_rows_do_not_exclude_each_other() {
    let page = nested_transform_targets(
        "for n in [1, 2] key=n\n  Pair(n=n, all=on, move=geometry, done=release)",
    );
    for (read, lines) in [("open", 4), ("all", 0)] {
        let handle = |target: &str| {
            format!("          column transformDragFor=\"{target}\" transformgeometry=move transformrelease=done")
        };
        let choice = format!(
            "        if {read}\n{}\n        else\n{}",
            handle("outer"),
            handle("inner")
        );
        let source = format!(
            "{page}component Pair(n: number, all: bool, move: action(number, number, number, number), done: action(number, number, number, number, number, number))
  state open = false
  view
    column
      if n == 1
{choice}
      else
{choice}
"
        );
        assert_eq!(owner_warnings(&source).len(), lines, "{source}");
    }
}

#[test]
fn a_transform_target_repeated_by_a_row_template_is_warned_once() {
    for name in ["\"photo\"", "`photo-${row}`"] {
        for list in ["rows", "[1, 2]"] {
            let src = ownership_source(&format!(
                "list id=\"photos\"\n  for row in {list} key=row\n{}",
                indented(&indented(&photo(name)))
            ));
            assert_eq!(owner_warnings(&src), [16]);
            let (_, warnings) = contract::compile_warned(&src);
            assert!(warnings[0].message.contains("`for` template"));
        }
    }
}

#[test]
fn one_transform_target_can_have_several_handles_even_in_a_loop() {
    for handles in [
        "column transformDragFor=\"photo\" transformgeometry=geometry transformrelease=release",
        "column transformDragFor=\"photo\" transformgeometry=geometry transformrelease=release\ncolumn transformDragFor=\"photo\" transformgeometry=geometry transformrelease=release",
        "for row in rows key=row\n  column transformDragFor=\"photo\" transformgeometry=geometry transformrelease=release",
    ] {
        let src = ownership_source(&format!(
            "column overflow=\"hidden\"\n  column id=\"photo\" width=\"100%\" height=\"100%\" box-sizing=\"border-box\"\n{}",
            indented(&indented(handles))
        ));
        assert!(owner_warnings(&src).is_empty(), "{src}");
    }
    let src = ownership_source(&format!(
        "for row in [1] key=row\n{}",
        indented(&photo("\"photo\""))
    ));
    assert!(owner_warnings(&src).is_empty(), "{src}");
}

#[test]
fn mutually_exclusive_transform_targets_do_not_compete() {
    let first = indented(&photo("\"first\""));
    let second = indented(&photo("\"second\""));
    for view in [
        format!("if on\n{first}else\n{second}"),
        format!(
            "match choice\n  case some(value)\n{}  case none\n{}",
            indented(&first),
            indented(&second)
        ),
    ] {
        assert!(
            owner_warnings(&ownership_source(&view)).is_empty(),
            "{view}"
        );
        // A sibling outside the choice can compete with either arm.
        let src = ownership_source(&format!("{view}{}", photo("\"third\"")));
        assert_eq!(owner_warnings(&src).len(), 3);
    }
}

#[test]
fn hidden_or_unresolved_transform_bindings_are_not_competitors() {
    for other in [
        photo("\"other\"").replacen("column ", "column display=\"none\" ", 1),
        photo("\"other\"").replacen("column ", "column inert=true ", 1),
        photo("\"other\"").replace("transformDragFor=\"other\"", "transformDragFor=\"missing\""),
        photo("\"other\"").replacen("column ", "column id=\"other\" ", 1),
        photo("\"other\"").replace("transformDragFor=\"other\"", "transformDragFor=\"\""),
    ] {
        let src = ownership_source(&format!("{}\n{other}", photo("\"photo\"")));
        assert!(owner_warnings(&src).is_empty(), "{src}");
    }
}

#[test]
fn static_class_visibility_respects_inline_overrides_for_transform_targets() {
    for (attrs, count) in [
        ("class=Hidden", 0),
        ("class=Hidden display=\"block\"", 2),
        ("class=Visible display=\"none\"", 0),
        ("class=Hidden display=(on ? \"block\" : \"none\")", 2),
    ] {
        for suffix in ["overflow", "id"] {
            let other = photo("\"other\"").replacen(
                &format!("column {suffix}"),
                &format!("column {attrs} {suffix}"),
                1,
            );
            let src = format!(
                "{}style Hidden\n  display=\"none\"\nstyle Visible\n  display=\"block\"\n",
                ownership_source(&format!("{}\n{other}", photo("\"photo\"")))
            );
            assert_eq!(owner_warnings(&src).len(), count, "{src}");
        }
    }
}

#[test]
fn shared_conditions_keep_transform_handles_exclusive_across_rows() {
    let handle = |name| {
        format!("column transformDragFor=\"{name}\" transformgeometry=geometry transformrelease=release")
    };
    for choice in [
        transform_choice("on"),
        transform_choice("selected"),
        transform_choice("!on || n > 0"),
        format!(
            "match choice\n  case some(value)\n{}  case none\n{}",
            indented(&indented(&handle("outer"))),
            indented(&indented(&handle("inner")))
        ),
    ] {
        let src =
            nested_transform_targets(&format!("for row in rows key=row\n{}", indented(&choice)))
                .replace("  view\n", "  derive selected = on\n  view\n");
        assert!(owner_warnings(&src).is_empty(), "{src}");
    }
    let src = nested_transform_targets(&format!(
        "for row in rows key=row\n  for item, position in [row] key=item\n{}",
        indented(&indented(&transform_choice("position == 0")))
    ));
    assert!(owner_warnings(&src).is_empty(), "{src}");
}

#[test]
fn opposite_arms_in_different_rows_can_bind_different_transform_targets() {
    for condition in ["row == 1", "position == 0"] {
        let src = nested_transform_targets(&format!(
            "for row, position in rows key=row\n{}",
            indented(&transform_choice(condition))
        ));
        assert_eq!(owner_warnings(&src), [17, 19]);
    }
}

#[test]
fn child_transform_choices_can_vary_with_row_state_and_props() {
    for (declaration, count) in [
        ("state active = true", 2),
        ("derive active = row == 1", 2),
        ("derive active = shared", 0),
    ] {
        let src = format!(
            "{}component Handle\n  props\n    row: number\n    shared: bool\n    geometry: action\n    release: action\n  {declaration}\n  view\n{}",
            nested_transform_targets("for row in rows key=row\n  Handle(row=row, shared=on, geometry=geometry, release=release)"),
            indented(&indented(&transform_choice("active")))
        );
        assert_eq!(owner_warnings(&src).len(), count, "{src}");
    }
}

#[test]
fn a_guard_can_limit_a_transform_target_to_one_literal_row() {
    for (list, condition) in [
        ("[1, 2]", "position == 0"),
        ("[1, 2]", "row == 1"),
        ("rows", "position == 0"),
    ] {
        for guard_handle in [false, true] {
            let photo = photo("\"photo\"");
            let body = if guard_handle {
                photo.replace(
                    "    column transformDragFor",
                    &format!("    if {condition}\n      column transformDragFor"),
                )
            } else {
                format!("if {condition}\n{}", indented(&photo))
            };
            let src = ownership_source(&format!(
                "for row, position in {list} key=row\n{}",
                indented(&body)
            ));
            assert!(owner_warnings(&src).is_empty(), "{src}");
        }
    }
    let src = ownership_source(&format!(
        "for row, position in [1, 2, 3] key=row\n  if position < 2\n{}",
        indented(&indented(&photo("\"photo\"")))
    ));
    assert_eq!(owner_warnings(&src).len(), 1, "{src}");
}

#[test]
fn separate_handles_in_different_rows_can_own_distinct_transform_targets() {
    let src = ownership_source(&format!(
        "for row, position in [1, 2] key=row\n{}",
        indented(&photo("\"photo\"").replace(
            "    column transformDragFor=\"photo\" transformgeometry=geometry transformrelease=release",
            "    if position == 0\n      column transformDragFor=\"photo\" transformgeometry=geometry transformrelease=release\n    else\n      column transformDragFor=\"photo\" transformgeometry=geometry transformrelease=release"
        ))
    ));
    assert_eq!(owner_warnings(&src).len(), 2, "{src}");
}

#[test]
fn shadowed_row_names_do_not_resolve_to_an_outer_transform_target() {
    let src = ownership_source(
        "for row in [\"a\", \"b\"] key=row\n  column overflow=\"hidden\"\n    column id=row width=\"100%\" height=\"100%\" box-sizing=\"border-box\"\n      for row in [\"c\"] key=row\n        column transformDragFor=row transformgeometry=geometry transformrelease=release",
    );
    assert!(owner_warnings(&src).is_empty(), "{src}");
}

#[test]
fn literal_number_and_boolean_template_parts_resolve_transform_targets() {
    for (id, binding) in [
        ("`photo-${1}`", "`photo-${1}`"),
        ("`photo-${1}`", "\"photo-1\""),
        ("\"photo-true\"", "`photo-${true}`"),
        ("`photo-${false}`", "\"photo-false\""),
        ("`photo-${-0}`", "\"photo-0\""),
        ("\"photo-1e+21\"", "`photo-${1e21}`"),
    ] {
        let first = photo(id).replace(
            &format!("transformDragFor={id}"),
            &format!("transformDragFor={binding}"),
        );
        let src = ownership_source(&format!("{first}\n{}", photo("\"second\"")));
        assert_eq!(owner_warnings(&src), [14, 17], "{src}");
    }
}

#[test]
fn statically_unreachable_match_arms_cannot_own_a_transform_drag() {
    for (subject, reachable, unreachable) in [
        ("some(1)", "\"outer\"", "\"inner\""),
        ("none", "\"inner\"", "\"outer\""),
    ] {
        let body = format!(
            "match {subject}\n  case some(value)\n{}  case none\n{}",
            indented(&indented(&photo("\"outer\""))),
            indented(&indented(&photo("\"inner\"")))
        );
        let src = ownership_source(&format!("{body}{}", photo("\"side\"")));
        let (_, warnings) = contract::compile_warned(&src);
        let lines = owner_warnings(&src);
        assert_eq!(lines.len(), 2, "{src}: {warnings:?}");
        let handle = |id| format!("transformDragFor={id}");
        assert!(lines.iter().any(|line| src
            .lines()
            .nth(*line as usize - 1)
            .unwrap()
            .contains(&handle(reachable))));
        assert!(lines.iter().all(|line| !src
            .lines()
            .nth(*line as usize - 1)
            .unwrap()
            .contains(&handle(unreachable))));
    }
}

#[test]
fn a_template_target_cannot_equal_a_shorter_literal_ancestor_id() {
    let src = ownership_source(&format!(
        "column id=\"photo\" overflow=\"hidden\"\n  for row in [1, 2] key=row\n{}",
        indented(&indented(&photo("`photo-${row}`")))
    ));
    assert_eq!(owner_warnings(&src), [16]);
}

#[test]
fn complementary_sibling_guards_keep_transform_targets_exclusive() {
    let first = indented(&photo("\"first\""));
    let second = indented(&photo("\"second\""));
    for (a, b) in [("on", "!on"), ("!on", "on"), ("n == 1", "n != 1")] {
        let src = ownership_source(&format!("if {a}\n{first}if {b}\n{second}"));
        assert!(owner_warnings(&src).is_empty(), "{src}");
    }
    let src = ownership_source(&format!("if on\n{first}if n > 0\n{second}"));
    assert_eq!(owner_warnings(&src).len(), 2, "{src}");
    // A row-dependent guard can take both arms in different rows.
    let handle = |name| {
        format!("column transformDragFor=\"{name}\" transformgeometry=geometry transformrelease=release")
    };
    let src = nested_transform_targets(&format!(
        "for row in rows key=row\n  if row == 1\n{}  if row != 1\n{}",
        indented(&indented(&handle("outer"))),
        indented(&indented(&handle("inner")))
    ));
    assert_eq!(owner_warnings(&src).len(), 2, "{src}");
}

#[test]
fn a_match_arm_limits_a_transform_target_to_the_rows_that_take_it() {
    let arms = |subject: &str| {
        format!(
            "  match {subject}\n    case some(value)\n{}    case none\n      text \"x\"\n",
            indented(&indented(&indented(&photo("\"photo\""))))
        )
    };
    for (list, subject, count) in [
        ("[some(1), none]", "row", 0),
        ("[1, 2]", "(position == 0 ? some(1) : none)", 0),
        ("[some(1), some(2)]", "row", 1),
    ] {
        let src = ownership_source(&format!(
            "for row, position in {list} key=position\n{}",
            arms(subject)
        ));
        // A position key draws its own advice.
        let owners = super::warnings::warned(&src)
            .into_iter()
            .filter(|(id, _)| *id == OWNERS)
            .count();
        assert_eq!(owners, count, "{src}");
    }
}

/// CSS applies a box's `translate`, `rotate` and `scale` before `transform`,
/// so any list that those rows cannot express stays one value.
#[test]
fn a_box_takes_css_transform_lists() {
    let rows = |attrs: &str| {
        let source = format!("component App:\n  view:\n    box {attrs}\n");
        contract::compile(&source).unwrap().encode()
    };
    // The rows in their order are the rows, so such an app keeps its plan.
    assert_eq!(
        rows("transform=\"translate(10px) rotate(45deg) scale(2)\""),
        rows("scale=2 rotate=\"45deg\" translate=\"10px\""),
    );
    let source = r#"keyframes sway:
  from transform="skewX(-3deg) scaleY(1.06)"
  to transform="none"
style Sheared:
  transform="skewX(12deg)"
component App:
  state on = true
  view:
    column:
      box testId="tilt" transform="perspective(800px) rotateY(-0.25turn)"
      box testId="skew" transform="skewX(-3deg) scaleY(106%)"
      box testId="order" transform="scale(2) translate(10px) rotateZ(0.25turn)"
      box testId="matrix" transform="matrix(1, 0, 0.5, 1, 0, 0)"
      box testId="both" translate="50% 0" scale=3 transform="scale(2)"
      box testId="class" class=Sheared
      box testId="mixed" transform=(on ? "scale(2)" : "skew(1deg)")
      box testId="moves" transform=(on ? "rotate(5deg)" : "none") transition="transform 300ms ease"
      box testId="all" transform=(on ? "scale(5)" : "none") transition="all 300ms ease"
      box testId="sways" transform="rotate(5deg)" animation="sway 1s"
      box testId="leaves" transform="rotate(5deg)" -exact-exit-animation="sway 1s"
"#;
    let r = Runner::boot(
        contract::compile(source).unwrap(),
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    for (id, list, scale) in [
        ("tilt", "perspective(800px) rotateY(-90deg)", 1.),
        ("skew", "skewX(-3deg) scale(1, 1.06)", 1.),
        (
            "order",
            "scale(2, 2) translate(10px, 0px) rotate(90deg)",
            1.,
        ),
        ("matrix", "matrix(1, 0, 0.5, 1, 0, 0)", 1.),
        ("both", "scale(2, 2)", 3.),
        ("class", "skewX(12deg)", 1.),
        ("mixed", "scale(2, 2)", 1.),
        // As a row, the rotation would not move, or would add to the keyframes'.
        ("moves", "rotate(5deg)", 1.),
        ("all", "none", 5.),
        ("sways", "rotate(5deg)", 1.),
        ("leaves", "rotate(5deg)", 1.),
    ] {
        let k = r.kernel();
        let style = &k.node_by_key(k.find_by_test_id(id)[0]).unwrap().style;
        assert_eq!(style.transform.css(), list, "{id}");
        assert_eq!(style.scale.x, scale, "{id}");
    }
}

#[test]
fn an_explicit_transform_transition_can_mix_different_lists() {
    let rule = |to: &str| {
        format!("keyframes k:\n  from transform=\"skewX(5deg)\"\n  to transform=\"{to}\"\ncomponent App:\n  view:\n    box animation=\"k 1s\"\n")
    };
    let choice = |other: &str, transition: &str| {
        format!("component App:\n  state on = true\n  view:\n    box transform=(on ? \"skewX(5deg)\" : \"{other}\") transition=\"{transition} 1s\"\n")
    };
    for source in [
        rule("skewX(0deg)"),
        rule("none"),
        choice("none", "transform"),
        choice("skewX(9deg)", "all"),
        choice("skewY(5deg)", "opacity"),
        choice("skewY(5deg)", "transform"),
    ] {
        contract::compile(&source).unwrap();
    }
    for source in [
        rule("skewY(0deg)"),
        rule("skewX(0deg) scaleY(1)"),
        choice("scaleY(2)", "all"),
    ] {
        let error = contract::compile(&source).unwrap_err().to_string();
        let same = "Give each stop the same functions in the same order";
        assert!(error.contains(same), "{source}{error}");
    }
    for (value, clause) in [
        ("skewX(5)", "takes one angle"),
        ("rotateY(5deg)", "is a 3D function"),
    ] {
        let error = contract::compile(&rule(value)).unwrap_err().to_string();
        assert!(error.contains(clause), "{error}");
    }
}
