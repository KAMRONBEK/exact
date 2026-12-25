//! The bake refuses an unbounded scroll and a control without an area.
use super::*;

#[test]
fn bake_refuses_a_scroll_that_only_a_row_could_have_bounded_and_did_not() {
    // The compiler's rule lets this through (the parent is a `row`, whose
    // stretch could bound it); at the first frame the row is content-sized,
    // so the scroll is exactly as tall as its children.
    let src = "component A\n  view\n    row testId=\"root\"\n      scroll testId=\"rows\"\n        column\n          text \"one\"\n          text \"two\"\n          text \"three\"\n";
    let plan = contract::compile(src).unwrap();
    let e = contract::bake(plan, NoData).unwrap_err();
    match e {
        BakeError::Lint { id, message, .. } => {
            assert_eq!(id, "bake-scroll-unbounded");
            assert!(message.contains("testId=\"rows\""), "{message}");
        }
        other => panic!("{other:?}"),
    }
    let src = src.replace("scroll testId", "scroll max-height=\"max-content\" testId");
    let plan = contract::compile(&src).unwrap();
    assert!(matches!(
        contract::bake(plan, NoData),
        Err(BakeError::Lint {
            id: "bake-scroll-unbounded",
            ..
        })
    ));
    // Bounded by the row: fine.
    let src = "component A\n  view\n    row height=40 testId=\"root\"\n      scroll testId=\"rows\"\n        column\n          text \"one\"\n          text \"two\"\n          text \"three\"\n";
    let plan = contract::compile(src).unwrap();
    contract::bake(plan, NoData).unwrap();
}

#[test]
fn a_scroll_is_bounded_when_more_content_leaves_its_height() {
    let bake = |row: &str, scroll: &str, child: &str| {
        let src = format!("component A\n  view\n    row width=200 {row}\n      scroll width=200 {scroll}\n        view {child}\n");
        match contract::bake(contract::compile(&src).unwrap(), NoData) {
            Ok(_) => None,
            Err(BakeError::Lint { id, .. }) => Some(id),
            Err(other) => panic!("{other:?}"),
        }
    };
    // As tall as the scroll, which the row bounds.
    for height in [
        "height=\"100%\"",
        "height=\"env(viewport-segment-height 1 0, 100%)\"",
        "height=100",
    ] {
        assert_eq!(bake("height=100", "", height), None, "{height}");
    }
    // The row can still grow, but not without end.
    assert_eq!(bake("max-height=100", "", "height=60"), None);
    // A padding that is no plain number counts as well.
    for padding in [
        "10%",
        "env(viewport-segment-height 1 0, 10%)",
        "calc(4px + 5%)",
    ] {
        let padding = format!("padding-bottom=\"{padding}\"");
        assert_eq!(
            bake("align-items=\"flex-start\"", &padding, "height=40"),
            Some("bake-scroll-unbounded"),
            "{padding}"
        );
    }
}

#[test]
fn an_owners_variable_without_a_fallback_bakes() {
    let src = "component A\n  view\n    row width=\"var(--exact-safe-area-inset-start)\" height=\"var(--exact-safe-area-inset-end)\"\n      text \"one\"\n";
    contract::bake(contract::compile(src).unwrap(), NoData).unwrap();
}

#[test]
fn a_horizontal_scroll_can_grow_vertically_with_its_contents() {
    let src = "component A\n  view\n    column width=200\n      scroll width=200 overflow-x=\"scroll\" overflow-y=\"hidden\" scroll-snap-type=\"x mandatory\"\n        row width=400\n          box width=200 height=80 scroll-snap-align=\"start\"\n          box width=200 height=80\n";
    contract::bake(contract::compile(src).unwrap(), NoData).unwrap();
}

#[test]
fn bake_refuses_a_pressable_with_zero_area() {
    for attrs in ["width=0 height=0", "flex-grow=0", "flex-basis=0"] {
        let src = format!("component A\n  state n = 0\n  action go\n    n = 1\n  view\n    row height=44\n      button press=go {attrs} testId=\"go\" aria-label=\"Go\"\n");
        let plan = contract::compile(&src).unwrap();
        let e = contract::bake(plan, NoData).unwrap_err();
        match e {
            BakeError::Lint { id, message, .. } => {
                assert_eq!(id, "bake-zero-size", "{attrs}: {message}");
                assert!(message.contains("testId=\"go\""), "{message}");
            }
            other => panic!("{attrs}: {other:?}"),
        }
    }
}

#[test]
fn a_pressable_with_a_percentage_and_a_line_has_an_area() {
    let src = "component A\n  state n = 0\n  action go\n    n = 1\n  view\n    row width=200 height=44\n      button press=go width=\"calc(50% - 1lh)\" height=44 padding=0 border-width=0 aria-label=\"Go\"\n";
    contract::bake(contract::compile(src).unwrap(), NoData).unwrap();
}

#[test]
fn a_pressable_as_tall_as_a_percentage_fallback_has_an_area() {
    let src = "component A\n  state n = 0\n  action go\n    n = 1\n  view\n    row height=44\n      button press=go width=44 height=\"env(viewport-segment-height 1 0, 50%)\" padding=0 border-width=0 aria-label=\"Go\"\n";
    contract::bake(contract::compile(src).unwrap(), NoData).unwrap();
}

fn empty_controls_sized_by_flex(attrs: &str, width: f32) {
    for control in ["button press=go", "link href=\"/close\""] {
        for applied in [attrs, "class=Size"] {
            let src = format!(
                "style Size\n  {attrs}\ncomponent App\n  action go\n  view\n    column width=300\n      row height=44\n        {control} {applied} aria-label=\"Close\" testId=\"close\"\n"
            );
            let plan = contract::compile(&src).unwrap_or_else(|e| panic!("{src}\n{e}"));
            contract::check(&plan).unwrap();
            let plan = contract::bake(plan, NoData).unwrap();
            let mut runner = crate::exact_runner::Runner::boot(
                plan,
                NoData,
                crate::exact_runner::Kernel::with_monospace(),
                Default::default(),
                "/",
            )
            .unwrap();
            let root = runner.kernel().roots()[0];
            runner
                .kernel_mut()
                .compute_layout(root, crate::exact_runner::Offer::definite(300.0, 100.0))
                .unwrap();
            let kernel = runner.kernel();
            let key = kernel.find_by_test_id("close")[0];
            let frame = kernel.node_by_key(key).unwrap().frame;
            assert_eq!((frame.width, frame.height), (width, 44.0), "{src}");
        }
    }
}

#[test]
fn empty_controls_can_take_their_size_from_flex_grow() {
    empty_controls_sized_by_flex("flex=1", 300.0);
    empty_controls_sized_by_flex("flex-grow=1", 300.0);
}

#[test]
fn empty_controls_can_take_their_size_from_flex_basis() {
    empty_controls_sized_by_flex("flex-basis=40", 40.0);
}

#[test]
fn empty_controls_can_take_their_size_from_logical_padding() {
    let source = |control: &str, attrs: &str| {
        format!("component App\n  action go\n  view\n    column\n      {control} {attrs} aria-label=\"Close\"\n")
    };
    for control in ["button press=go", "link href=\"/close\""] {
        for attrs in [
            "padding-inline=12",
            "padding-inline-start=12",
            "padding-inline-end=12",
            "padding-block=8",
        ] {
            if let Err(e) = contract::compile(&source(control, attrs)) {
                panic!("{control} {attrs}: {e}");
            }
        }
        let both = source(control, "padding-inline=12 padding-block=8");
        contract::bake(contract::compile(&both).unwrap(), NoData).unwrap();
        // A margin is outside the box that takes the press.
        let margins = source(control, "margin-inline=12 margin-block=8");
        let e = contract::compile(&margins).unwrap_err();
        assert_eq!(e.id, "lower-zero-size", "{control}: {e}");
    }
}

/// an absolutely positioned button is sized by its insets
/// (a modal's backdrop, `inset=0`), so neither the compiler's check nor
/// the bake's refuses it; a relatively positioned one with `inset` still has
/// no size, and one with only `top` and `bottom` keeps its zero width.
#[test]
fn an_inset_sized_button_has_area() {
    for attrs in [
        "position=\"absolute\" inset=0",
        "position=\"absolute\" top=0 bottom=0 left=0 right=0",
        "position=(open ? \"absolute\" : \"sticky\") inset=0",
    ] {
        let src = format!("component A\n  state open = true\n  action close\n    open = false\n  view\n    column position=\"relative\" width=200 height=200\n      button press=close {attrs} background-color=\"rgba(0,0,0,0.4)\" testId=\"backdrop\" aria-label=\"Close\"\n");
        let plan = contract::compile(&src).unwrap_or_else(|e| panic!("{attrs}: {e}"));
        contract::check(&plan).unwrap_or_else(|e| panic!("{attrs}: {e:?}"));
    }
    let e = contract::compile("component A\n  action close\n    let x = 1\n  view\n    button press=close position=\"relative\" inset=0\n")
        .unwrap_err();
    assert!(format!("{e}").contains("zero area"), "{e}");
}
