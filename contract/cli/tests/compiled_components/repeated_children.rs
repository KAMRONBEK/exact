//! Pages whose component draws its `children` twice.

use super::{boot, compare, snap_tree, Outcome};

/// `Frame` draws its fill twice, and `Save` needs a copy of its action for each place. The
/// fill beside it keeps the style, the bounds and the label of each place, as it does
/// inline, and a page the expansion refuses is refused.
#[test]
fn a_fill_drawn_twice_keeps_what_each_place_gives_it() {
    let twice = "children\n      children";
    let styled = "with style(color=\"#112233\"):\n        children\n      children";
    let merged = "row a11y-merge=true:\n        children\n      children";
    for (places, fill, refusal) in [
        (styled, "Tag(name=\"x\")", None),
        (styled, "text \"x\"", None),
        (merged, "Save(done=add)", None),
        (twice, "Box():\n          Scrolls(done=add)", None),
        (
            twice,
            "scroll:\n          text \"long\"",
            Some("lower-scroll-unbounded"),
        ),
    ] {
        let src = format!(
            r#"component App:
  state count = 0
  action add:
    count = count + 1
  view:
    row height=90:
      Frame():
        Save(done=add)
      Frame():
        {fill}
      Frame():
        text "plain"

component Frame:
  slot
  state taps = 0
  action tap:
    taps = taps + 1
  view:
    column:
      button `${{taps}}` press=tap
      {places}

component Save(done: action):
  action send:
    done()
  view:
    row role="group" aria-label="save":
      button "Save" press=send

component Tag(name: string):
  view:
    row:
      text name

component Box:
  slot
  view:
    column height=90:
      children

component Scrolls(done: action):
  action send:
    done()
  view:
    scroll role="group" aria-label="s":
      button "Save" press=send
"#
        );
        let [shared, inline] =
            [contract::compile(&src), contract::compile_inline(&src)].map(|plan| {
                plan.map(|plan| snap_tree(&boot(plan.redecode().unwrap()).unwrap()))
                    .map_err(|e| e.id)
            });
        assert_eq!(shared, inline, "{fill} in {places}");
        assert_eq!(shared.err().as_deref(), refusal, "{fill} in {places}");
    }
}

/// Each place that draws a fill needs a copy of its own, so the calls to `Frame` stay inline.
/// The cards beside them and in them still share one body. A card shows its state in a text,
/// because a style snapshot decides a shared body's conditions from their first values.
#[test]
fn a_fill_drawn_twice_leaves_the_other_components_shared() {
    let arms = "if wide:\n        row:\n          children\n      else:\n        children";
    for places in [arms, "children\n      children"] {
        let src = format!(
            r#"component App:
  state count = 0
  action add:
    count = count + 1
  view:
    column:
      text `${{count}}`
      Frame():
        Save(done=add)
        Card(name="in a frame")
      Panel():
        Save(done=add)
      Frame():
        text "plain"
{}
component Frame:
  slot
  state wide = false
  action turn:
    wide = !wide
  view:
    column:
      button "turn" press=turn
      {places}

component Panel:
  slot
  view:
    column:
      Frame():
        children

component Save(done: action):
  action send:
    done()
  view:
    row role="group" aria-label="save":
      button "Save" press=send

component Card(name: string):
  state open = false
  action flip:
    open = !open
  view:
    column:
      button name press=flip
      text (open ? "Open" : "Closed")
"#,
            "      Card(name=\"beside\")\n".repeat(20),
        );
        let shared = contract::compile(&src).unwrap();
        let bodies = shared.component_defs.iter().map(|def| shared.str(def.name));
        assert_eq!(bodies.collect::<Vec<_>>(), ["Card"], "{places}");
        let inline = contract::compile_inline(&src).unwrap();
        let both = (Outcome::Accepted(shared), Outcome::Accepted(inline));
        compare(places, both, &[]).unwrap();
    }
}

/// Beside such a fill a component is shared under the same rules as on any other page: the
/// name that a caller leaves empty is refused, and a title used once still labels its input.
#[test]
fn a_page_with_a_fill_drawn_twice_is_admitted_like_any_other() {
    for (calls, refusal) in [
        ("Named(name=\"\")", Some("lower-control-unnamed")),
        (
            "Title()\n      input bind=mail aria-labelledby=\"mail\"",
            None,
        ),
    ] {
        let src = format!(
            r#"component App:
  state count = 0
  state mail = ""
  action add:
    count = count + 1
  view:
    column:
      Twice():
        Save(done=add)
      Twice():
        text "plain"
      Named(name="a")
      Named(name="b")
      {calls}

component Twice:
  slot
  state taps = 0
  action tap:
    taps = taps + 1
  view:
    column:
      button `${{taps}}` press=tap
      children
      children

component Save(done: action):
  action send:
    done()
  view:
    row role="group" aria-label="save":
      button "Save" press=send

component Named(name: string):
  view:
    button name appearance="none"

component Title:
  view:
    text "Email" id="mail"
"#
        );
        let [shared, inline] =
            [contract::compile(&src), contract::compile_inline(&src)].map(|plan| {
                plan.map(|plan| snap_tree(&boot(plan.redecode().unwrap()).unwrap()))
                    .map_err(|e| e.id)
            });
        assert_eq!(shared, inline, "{calls}");
        assert_eq!(shared.err().as_deref(), refusal, "{calls}");
    }
}

/// A merged label includes the text of `children`, which only the caller has.
pub const MERGED: &str = r#"component App:
  state n = 0
  action go:
    n = n + 1
  view:
    column:
      Merged(go=go, id="a"):
        text "A"
      Merged(go=go, id="b"):
        text `${n}`
component Merged(go: action, id: string):
  slot
  view:
    button appearance="none" a11y-merge=true press=go testId=id:
      text "Item"
      children
test "names":
  expect name "a" == "Item, A"
  expect name "b" == "Item, 0"
  tap "a"
  expect name "b" == "Item, 1"
"#;

/// A shared component bounds a `scroll` among its `children` as the same boxes do in place.
#[test]
fn a_scroll_among_children_is_bounded_by_the_boxes_of_the_component() {
    let unbounded = Some("lower-scroll-unbounded");
    let inner = "\ncomponent Inner:\n  slot\n  view:\n    column min-height=0:\n      children\n";
    for (panel, refusal) in [
        ("column height=300:\n      children", None),
        ("column class=Tall:\n      children", None),
        ("column height=300:\n      Inner():\n        children", None),
        // A row bounds one place, and a column with a height the other.
        (
            "column height=300:\n      row:\n        children\n      children",
            None,
        ),
        ("column:\n      children", unbounded),
        ("column:\n      Inner():\n        children", unbounded),
        (
            "column height=300:\n      column flex-shrink=0:\n        children\n      children",
            unbounded,
        ),
        // The caller bounds a column that can shrink.
        ("column min-height=0:\n      children", None),
    ] {
        let calls = "        Panel():\n          scroll:\n            text \"long\"\n".repeat(2);
        let src = format!(
            "style Tall:\n  height=300\ncomponent App:\n  view:\n    column:\n      column height=600:\n{calls}component Panel:\n  slot\n  view:\n    {panel}\n{inner}"
        );
        let shared = contract::compile(&src);
        let inline = contract::compile_inline(&src).map_err(|e| e.id);
        assert_eq!(inline.err().as_deref(), refusal, "{panel}");
        match shared {
            Ok(plan) => assert_eq!((refusal, plan.component_uses.is_empty()), (None, false)),
            Err(e) => assert_eq!(Some(e.id.as_ref()), refusal, "{panel}"),
        }
    }
}

/// A box around `children` that reads a prop bounds a `scroll` by the value at the call.
#[test]
fn a_box_that_reads_a_prop_bounds_a_scroll_by_the_value_of_the_call() {
    let unbounded = Some("lower-scroll-unbounded");
    let page = |props: &str, call: &str, panel: &str| {
        let calls = format!("      {call}:\n        scroll:\n          text \"long\"\n").repeat(2);
        format!(
            "style Tall:
  height=300
style Flat:
  min-height=0
component App:
  view:
    column height=600:
{calls}component Panel({props}):
  slot
  {panel}
component Inner(low: number):
  slot
  view:
    column min-height=low:
      children
"
        )
    };
    for (props, call, panel, refusal) in [
        (
            "low: number",
            "Panel(low=0)",
            "view:\n    column min-height=low:\n      children",
            None,
        ),
        (
            "shrink: number",
            "Panel(shrink=0)",
            "view:\n    column min-height=0 flex-shrink=shrink:\n      children",
            unbounded,
        ),
        (
            "tall: bool",
            "Panel(tall=false)",
            "view:\n    column class=(tall ? Tall : none):\n      children",
            unbounded,
        ),
        (
            "tall: bool",
            "Panel(tall=true)",
            "view:\n    column class=(tall ? Tall : none):\n      children",
            None,
        ),
        (
            "low: number",
            "Panel(low=0)",
            "derive least = low\n  view:\n    column min-height=least:\n      children",
            None,
        ),
        (
            "low: number",
            "Panel(low=0)",
            "view:\n    column min-height=0:\n      Inner(low=low):\n        children",
            None,
        ),
        (
            "style: sizing?",
            "Panel(style=[Flat])",
            "view:\n    column style=[style]:\n      children",
            None,
        ),
    ] {
        let src = page(props, call, panel);
        for plan in [contract::compile(&src), contract::compile_inline(&src)] {
            assert_eq!(plan.err().map(|e| e.id).as_deref(), refusal, "{panel}");
        }
    }
    // A call with `key=` stays shared, so the bake measures a height that the body cannot read.
    let keyed = page(
        "low: number",
        "Panel(low=0) key=\"a\"",
        "view:\n    column min-height=low:\n      children",
    );
    contract::compile(&keyed.replacen("\"a\"", "\"b\"", 1)).unwrap();
}

/// Eight uses let the checker keep a component shared. A component that draws no `children`
/// drops them there too.
#[test]
fn children_that_a_component_drops_compile_at_any_number_of_uses() {
    for uses in [3, 8, 20] {
        let calls = "      Fold():\n        Discard():\n          Ask()\n".repeat(uses);
        let src = format!(
            "component App:
  view:
    column:
{calls}component Fold:
  slot
  view:
    column:
      children
component Discard:
  slot
  view:
    text \"kept\"
component Ask:
  view:
    text \"dropped\"
"
        );
        let [shared, inline] =
            [contract::compile(&src), contract::compile_inline(&src)].map(|plan| {
                let plan = plan.unwrap_or_else(|e| panic!("{uses} uses: {e}"));
                snap_tree(&boot(plan.redecode().unwrap()).unwrap())
            });
        assert_eq!(shared, inline, "{uses} uses");
    }
}

/// A call-sized slot wrapper (like ButtonCore/CardSurface/FieldLabel) shares its frame for
/// callers whose `children` hold no `scroll`, while keeping scroll-bearing callers inline
/// so `lower-scroll-unbounded` and height propagation match inline expansion identically.
#[test]
fn sized_children_frames_scroll_free_callers_and_keeps_scroll_callers_inline() {
    let src = r#"component App:
  state clicks = 0
  action bump:
    clicks = clicks + 1
  view:
    column:
      BtnWrap(h=40, press=bump):
        text "Save"
      BtnWrap(h=48, press=bump):
        text "Cancel"
      BtnWrap(h=36, press=bump):
        text `${clicks}`

component BtnWrap(h: number, press: action):
  slot
  view:
    BtnCore(height=h, press=press):
      children

component BtnCore(height: number, press: action):
  slot
  view:
    button appearance="none" height=height min-height=height press=press:
      row:
        children
"#;
    let shared = contract::compile(src).expect("framed compile");
    let inline = contract::compile_inline(src).expect("inline compile");
    assert!(
        !shared.component_uses.is_empty(),
        "scroll-free sized-children callers should frame"
    );
    let r_shared = boot(shared.redecode().unwrap()).unwrap();
    let r_inline = boot(inline.redecode().unwrap()).unwrap();
    assert_eq!(snap_tree(&r_shared), snap_tree(&r_inline));
    // Mixed callers: two plain callers share the frame, while a scroll caller with shrink=0
    // stays inline and is still refused with `lower-scroll-unbounded`.
    let mixed_bad = r#"component App:
  view:
    column height=600:
      BoxWrap(shrink=1):
        text "One"
      BoxWrap(shrink=1):
        text "Two"
      BoxWrap(shrink=0):
        scroll:
          text "Unbounded"

component BoxWrap(shrink: number):
  slot
  view:
    column min-height=0 flex-shrink=shrink:
      children
"#;
    assert_eq!(
        contract::compile(mixed_bad).unwrap_err().id,
        "lower-scroll-unbounded"
    );
    assert_eq!(
        contract::compile_inline(mixed_bad).unwrap_err().id,
        "lower-scroll-unbounded"
    );
    // Mixed valid callers: plain callers share the frame, bounded scroll caller stays inline.
    let mixed_ok = mixed_bad.replace("BoxWrap(shrink=0):", "BoxWrap(shrink=1):");
    let m_shared = contract::compile(&mixed_ok).expect("mixed ok framed");
    let m_inline = contract::compile_inline(&mixed_ok).expect("mixed ok inline");
    assert_eq!(
        m_shared.component_uses.len(),
        2,
        "only the 2 scroll-free callers frame"
    );
    assert_eq!(
        snap_tree(&boot(m_shared.redecode().unwrap()).unwrap()),
        snap_tree(&boot(m_inline.redecode().unwrap()).unwrap()),
    );
}

#[test]
fn a_vertical_panel_shares_its_scroll_across_calls() {
    let source = r#"component App:
  view:
    column:
      Panel(message="first")
      Panel(message="second")
component Panel(message: string):
  view:
    view -exact-view-that-fits="vertical" height=240:
      view height=300
      scroll:
        text message
"#;
    let plan = contract::compile(source).unwrap();
    assert_eq!(plan.component_uses.len(), 2);
}

#[test]
fn a_keyed_panel_gives_its_height_to_the_scroll_in_its_slot() {
    let source = r#"component App:
  view:
    column:
      Panel(tall=60) key="a":
        scroll testId="first":
          view height=500
      Panel(tall=80) key="b":
        scroll testId="second":
          view height=500
component Panel(tall: number):
  slot
  view:
    view -exact-view-that-fits="vertical" height=tall:
      children
"#;
    let plan = contract::compile(source).unwrap();
    assert_eq!(plan.component_uses.len(), 2);
    let runner = boot(plan).unwrap();
    for id in ["first", "second"] {
        let view = super::find_by_test_id(&runner, id).unwrap();
        let node = runner.kernel().node(view).unwrap();
        assert_eq!(
            node.style.height,
            exact_kernel_style::Dimension::Percent(100.)
        );
    }
}

#[test]
fn a_scroll_drawn_twice_needs_a_bound_at_each_placement() {
    let source = r#"component App:
  view:
    column:
      Panel():
        scroll:
          view height=500
      Panel():
        scroll:
          view height=500
component Panel:
  slot
  view:
    column height=300:
      view -exact-view-that-fits="vertical" height=60:
        children
      children
"#;
    let inline = boot(contract::compile_inline(source).unwrap()).unwrap();
    let shared = boot(contract::compile(source).unwrap()).unwrap();
    assert_eq!(snap_tree(&shared), snap_tree(&inline));

    // A keyed call keeps one fill. Its other placement must still bound the scroll.
    let keyed = source
        .replacen("Panel():", "Panel() key=\"a\":", 1)
        .replacen("Panel():", "Panel() key=\"b\":", 1);
    assert_eq!(contract::compile(&keyed).unwrap().component_uses.len(), 2);
    let unbounded = keyed.replace("column height=300:", "column:");
    assert_eq!(
        contract::compile(&unbounded).unwrap_err().id,
        "lower-scroll-unbounded"
    );
}

#[test]
fn a_keyed_flex_panel_needs_a_column_even_with_a_height_prop() {
    let source = r#"component App:
  view:
    column:
      Panel(tall=240) key="a":
        scroll:
          view height=500
      Panel(tall=240) key="b":
        scroll:
          view height=500
component Panel(tall: number):
  slot
  view:
    view height=tall:
      view -exact-view-that-fits="vertical" flex=1 min-height=0:
        children
"#;
    assert_eq!(
        contract::compile(source).err().map(|e| e.id).as_deref(),
        Some("lower-scroll-unbounded")
    );
    contract::compile(&source.replace("view height=tall", "column height=tall")).unwrap();
}
