use exact_painted::presenter::{PainterChoice, Presenter, PAGE};
use std::path::PathBuf;

fn boot_raster(source: &str, size: (f32, f32)) -> Presenter<()> {
    let (p, error) = Presenter::boot_with(
        &contract::compile(source).unwrap().encode(),
        (),
        size,
        1.,
        PathBuf::new(),
        PainterChoice::Cpu,
    )
    .unwrap();
    assert!(error.is_none(), "{error:?}");
    p
}

fn pixel(pixmap: &tiny_skia::Pixmap, x: u32, y: u32) -> [u8; 4] {
    let p = pixmap.pixel(x, y).unwrap();
    [p.red(), p.green(), p.blue(), p.alpha()]
}

fn tap(p: &mut Presenter<()>, x: f32, y: f32, at: f64) {
    assert!(p.pointer_down(x, y, at).is_ok());
    assert!(p.pointer_up(x, y, at + 16.).is_ok());
    let _ = p.frame();
}

fn text_of(p: &Presenter<()>, id: &str) -> String {
    let key = p.host().kernel().find_by_test_id(id)[0];
    p.host()
        .kernel()
        .node_by_key(key)
        .unwrap()
        .props
        .str(exact_kernel::PropId::Text)
        .unwrap_or("")
        .to_owned()
}

fn id_of(p: &Presenter<()>, name: &str) -> u32 {
    let k = p.host().kernel();
    k.node_by_key(k.find_by_test_id(name)[0]).unwrap().id
}

/// The travel of the scroller `id` (`PAGE` for the page) under `(x, y)`;
/// zero when it does not scroll.
fn travel(p: &mut Presenter<()>, id: u32, (x, y): (f32, f32)) -> (f32, f32) {
    p.scrollers_at(x, y)
        .chain
        .into_iter()
        .find(|s| s.id == id)
        .map_or((0., 0.), |s| s.max)
}

/// The page's extent is the roots' frames (LLP 1010 §3): what a root's
/// descendants draw past it adds no travel, transformed or not, so a scale
/// elsewhere on the page changes nothing.
#[test]
fn the_page_extent_is_the_roots_frames_whatever_is_transformed() {
    for (child, why) in [
        (
            r#"box width=100 height=100 transform="skewX(45deg)" transform-origin="0 0""#,
            "a sheared child drawn past the root",
        ),
        ("box width=300 height=20", "a child wider than the root"),
    ] {
        for sibling in ["", "\n      box width=10 height=10 scale=1.1"] {
            let source = format!(
                "component App\n  view\n    box width=100 height=100\n      {child}{sibling}\n"
            );
            let mut p = boot_raster(&source, (100., 100.));
            let _ = p.frame();
            assert_eq!(
                travel(&mut p, PAGE, (5., 5.)),
                (0., 0.),
                "{why}, scaled sibling {:?}",
                !sibling.is_empty()
            );
        }
    }
}

#[test]
fn fixed_descendants_follow_containing_block_for_transformed_overflow() {
    // Viewport-fixed grandchild inside an ordinary wrapper must not expand an unrelated scroller.
    let viewport_fixed = r##"component App
  view
    scroll testId="scroller" width=100 height=100 overflow="auto"
      box width=20 height=20
        box position="fixed" left=180 top=0 width=20 height=20 transform="skewX(45deg)" transform-origin="0 0"
"##;
    let mut p = boot_raster(viewport_fixed, (100., 100.));
    let _ = p.frame();
    let scroller = id_of(&p, "scroller");
    let max = p
        .scrollers_at(10., 10.)
        .chain
        .into_iter()
        .find(|s| s.id == scroller)
        .map_or((0., 0.), |s| s.max);
    assert_eq!(max, (0., 0.), "viewport-fixed grandchild must add zero");

    // Fixed grandchild whose fixed CB is the transformed scroller escapes an intermediate overflow:hidden wrapper.
    let escaping_fixed = r##"component App
  view
    scroll testId="scroller" width=100 height=100 overflow="auto" transform="translate(0px)"
      box width=100 height=100 overflow="hidden"
        box position="fixed" left=0 top=0 width=100 height=100 transform="skewX(45deg)" transform-origin="0 0"
"##;
    let mut pe = boot_raster(escaping_fixed, (100., 100.));
    let _ = pe.frame();
    let scroller = id_of(&pe, "scroller");
    let max = pe
        .scrollers_at(10., 10.)
        .chain
        .into_iter()
        .find(|s| s.id == scroller)
        .expect("scroller scrolls")
        .max;
    assert!(
        (max.0 - 100.).abs() < 1.0 && max.1.abs() < 1.0,
        "fixed descendant escaping overflow:hidden wrapper reaches 200px: {max:?}"
    );

    // When the overflow:hidden wrapper itself establishes a fixed CB, it traps the fixed child.
    let trapped_fixed = r##"component App
  view
    scroll testId="scroller" width=100 height=100 overflow="auto" transform="translate(0px)"
      box width=100 height=100 overflow="hidden" transform="translate(0px)"
        box position="fixed" left=0 top=0 width=100 height=100 transform="skewX(45deg)" transform-origin="0 0"
"##;
    let mut pt = boot_raster(trapped_fixed, (100., 100.));
    let _ = pt.frame();
    let scroller = id_of(&pt, "scroller");
    let max = pt
        .scrollers_at(10., 10.)
        .chain
        .into_iter()
        .find(|s| s.id == scroller)
        .map_or((0., 0.), |s| s.max);
    assert_eq!(
        max,
        (0., 0.),
        "transformed overflow:hidden wrapper traps fixed child"
    );
}

#[test]
fn tiny_determinant_invertible_matrix_still_takes_hits() {
    let source = r##"component App
  state hits = 0
  action hit
    hits = hits + 1
  view
    box width=40 height=40 background-color="#ffffff"
      box testId="tiny" width=1000000 height=1000000 background-color="#2563eb" transform="matrix(0.000003, 0, 0.000003, 0.000003, 0, 0)" transform-origin="0 0" press=hit
      text testId="hits" `hits: ${hits}`
"##;
    let mut p = boot_raster(source, (40., 40.));
    let _ = p.frame();
    let tiny = id_of(&p, "tiny");
    // Center (500_000, 500_000) maps to (3.0, 1.5); outside (0.5, 2.5) misses.
    assert_eq!(p.hit(3.0, 1.5), Some(tiny));
    assert_ne!(p.hit(0.5, 2.5), Some(tiny));
    tap(&mut p, 3.0, 1.5, 0.);
    assert_eq!(text_of(&p, "hits"), "hits: 1");
}

#[test]
fn filter_reach_includes_3d_child_box_transform() {
    let source = r##"component App
  view
    box width=200 height=80 background-color="#ffffff"
      box width=10 height=10 filter="brightness(0.9)"
        box width=40 height=40 rotate="30deg y" transform="translateX(120px)" background-color="#ff0000"
"##;
    let mut p = boot_raster(source, (200., 80.));
    let pixmap = p.frame();
    // `rotate="30deg y"` + `translateX(120px)` projects the 40×40 child across x ∈ [106.6, 141.2].
    let px = pixel(&pixmap, 124, 20);
    assert!(
        px[0] > 200 && px[1] < 30 && px[2] < 30,
        "filtered 3D child with box transform paints dark red at (124, 20): {px:?}"
    );
}

#[test]
fn collapsed_transform_axis_drops_empty_scroll_overflow() {
    let source = r##"component App
  view
    scroll testId="port" width=120 height=120 overflow="auto" position="relative"
      box width=100 height=100 transform="scaleY(0)"
        box width=160 height=400
"##;
    let mut p = boot_raster(source, (120., 120.));
    let _ = p.frame();
    let port = id_of(&p, "port");
    let max = p
        .scrollers_at(10., 10.)
        .chain
        .into_iter()
        .find(|s| s.id == port)
        .map_or((0., 0.), |s| s.max);
    assert_eq!(max, (0., 0.), "collapsed scaleY(0) drops empty overflow");
}

#[test]
fn filter_reach_projects_3d_child_descendants_through_spatial_matrix() {
    // A `rotate="60deg y"` parent at `(0,0)` with `origin 0 0` and an overflowing red child at `top=100`.
    let source_a = r##"component App
  state hits = 0
  action hit
    hits = hits + 1
  view
    box width=120 height=160 background-color="#ffffff"
      box width=10 height=10 filter="brightness(0.9)"
        box width=10 height=10 rotate="60deg y" transform-origin="0 0"
          box testId="child" position="absolute" left=0 top=100 width=30 height=20 background-color="#ff0000" press=hit
      text testId="hits" `hits: ${hits}`
"##;
    let mut pa = boot_raster(source_a, (120., 160.));
    let pixmap_a = pa.frame();
    let px_a = pixel(&pixmap_a, 5, 110);
    assert!(
        px_a[0] > 200 && px_a[1] < 30 && px_a[2] < 30,
        "filtered 60deg-y grandchild paints dark red at (5, 110): {px_a:?}"
    );
    tap(&mut pa, 5., 110., 0.);
    assert_eq!(text_of(&pa, "hits"), "hits: 1");

    // `rotate="180deg y"` mirrors X and keeps y ∈ [40..160] rather than Z-rotating to y ∈ [-60..60].
    let source_b = r##"component App
  view
    box width=120 height=200 background-color="#ffffff"
      box position="absolute" left=40 top=40 width=40 height=40 filter="brightness(0.9)"
        box width=20 height=20 rotate="180deg y"
          box width=20 height=120 background-color="#ff0000"
"##;
    let mut pb = boot_raster(source_b, (120., 200.));
    let pixmap_b = pb.frame();
    let px_b = pixel(&pixmap_b, 50, 140);
    assert!(
        px_b[0] > 200 && px_b[1] < 30 && px_b[2] < 30,
        "filtered 180deg-y grandchild paints dark red at (50, 140): {px_b:?}"
    );
}

#[test]
fn bordered_scroller_reaches_sheared_edge_past_trailing_border() {
    let source = r##"component App
  view
    scroll testId="port" width=100 height=100 box-sizing="border-box" border-width=10 border-style="solid" border-color="#cccccc" overflow="auto" background-color="#ffffff"
      box width=80 height=60 background-color="#2563eb" transform="skewX(45deg)" transform-origin="0 0"
"##;
    let mut p = boot_raster(source, (120., 120.));
    let _ = p.frame();
    let port = id_of(&p, "port");
    let max = p
        .scrollers_at(20., 20.)
        .chain
        .into_iter()
        .find(|s| s.id == port)
        .expect("bordered scroller scrolls")
        .max;
    assert!(
        (max.0 - 60.0).abs() < 0.5 && max.1.abs() < 0.5,
        "bordered scroller max scroll must reach 60px (Chromium), got {max:?}"
    );
}

#[test]
fn sheared_scroller_retains_in_flow_child_trailing_margin() {
    let source = r##"component App
  view
    scroll testId="port" width=100 height=100 overflow="auto"
      box width=80 height=100 margin-bottom=30 transform="skewX(1deg)" background-color="#ef4444"
"##;
    let mut p = boot_raster(source, (120., 120.));
    let _ = p.frame();
    let port = id_of(&p, "port");
    let max = p
        .scrollers_at(10., 10.)
        .chain
        .into_iter()
        .find(|s| s.id == port)
        .expect("scroller scrolls")
        .max;
    assert!(
        (max.1 - 30.0).abs() < 0.5,
        "horizontal shear must retain 30px vertical margin travel, got {max:?}"
    );

    let abs_source = r##"component App
  view
    scroll testId="port" width=100 height=100 overflow="auto" position="relative"
      box position="absolute" left=0 top=0 width=80 height=100 margin-bottom=30 transform="skewX(1deg)"
"##;
    let mut pa = boot_raster(abs_source, (120., 120.));
    let _ = pa.frame();
    let port_a = id_of(&pa, "port");
    let max_a = pa
        .scrollers_at(10., 10.)
        .chain
        .into_iter()
        .find(|s| s.id == port_a)
        .map_or((0., 0.), |s| s.max);
    assert!(
        max_a.1.abs() < 0.5,
        "out-of-flow child margin must not inflate vertical scroll, got {max_a:?}"
    );
}

#[test]
fn sheared_box_drop_shadow_applies_in_box_coordinates() {
    let source = r##"component App
  state hits = 0
  action hit
    hits = hits + 1
  view
    box width=120 height=100 background-color="#ffffff"
      box testId="sheared" position="absolute" left=20 top=20 width=10 height=10 background-color="#2563eb" transform-origin="0 0" transform="skewX(45deg)" filter="drop-shadow(0px 30px 0px #000000)" press=hit
      text testId="hits" `hits: ${hits}`
"##;
    let mut p = boot_raster(source, (120., 100.));
    let pixmap = p.frame();
    // Under `skewX(45deg)` about `(20, 20)`, a `(0, 30)` shadow in box coordinates lands centered at `(60, 55)`, not `(30, 55)`.
    let shadow = pixel(&pixmap, 60, 55);
    let wrong = pixel(&pixmap, 30, 55);
    assert!(
        shadow[0] < 20 && shadow[1] < 20 && shadow[2] < 20,
        "drop-shadow must paint black at (60, 55): {shadow:?}"
    );
    assert!(
        wrong[0] > 230 && wrong[1] > 230 && wrong[2] > 230,
        "old screen-space shadow at (30, 55) must be white: {wrong:?}"
    );
    // Hit testing inside the sheared box still works.
    tap(&mut p, 28., 25., 0.);
    assert_eq!(text_of(&p, "hits"), "hits: 1");
}

#[test]
fn transformed_range_maps_pointer_through_inverse_transform() {
    let source = r##"component App
  state level = 50
  action set(v: number)
    level = v
  view
    box width=220 height=120 background-color="#ffffff"
      input type="range" testId="r" min=0 max=100 step=1 value=level input=set change=set width=200 height=20 transform="matrix(-1, 0, 0, 1, 0, 0)"
      text testId="val" `${level}`
"##;
    let mut p = boot_raster(source, (220., 120.));
    let _ = p.frame();
    // Under horizontal reflection, minimum thumb is on the right (x=195) and maximum on the left (x=5).
    tap(&mut p, 195., 10., 0.);
    assert_eq!(
        text_of(&p, "val"),
        "0",
        "pressing reflected minimum thumb at right must select 0"
    );
    tap(&mut p, 5., 10., 50.);
    assert_eq!(
        text_of(&p, "val"),
        "100",
        "pressing reflected maximum thumb at left must select 100"
    );

    // 90-degree rotation turns the horizontal track vertical, requiring both x and y inversion.
    let rot_source = r##"component App
  state level = 50
  action set(v: number)
    level = v
  view
    box width=240 height=240 background-color="#ffffff"
      input type="range" testId="r" position="absolute" left=20 top=110 min=0 max=100 step=1 value=level input=set change=set width=200 height=20 transform="rotate(90deg)"
      text testId="val" `${level}`
"##;
    let mut pr = boot_raster(rot_source, (240., 240.));
    let _ = pr.frame();
    // Rotated 90deg clockwise about center (120, 120): local left (min) maps to top (120, 25), local right (max) to bottom (120, 215).
    tap(&mut pr, 120., 25., 0.);
    assert_eq!(
        text_of(&pr, "val"),
        "0",
        "pressing rotated range top must select 0"
    );
    tap(&mut pr, 120., 215., 50.);
    assert_eq!(
        text_of(&pr, "val"),
        "100",
        "pressing rotated range bottom must select 100"
    );
}

#[test]
fn sheared_multicolumn_fragments_hit_through_local_point() {
    let source = r##"component App
  view
    box width=600 height=120 background-color="#ffffff"
      view testId="flow" width=420 height=60 column-count=2 column-gap=20 column-fill="auto" column-rule="4px solid #ff0000" transform="skewX(45deg)" transform-origin="0 0"
        text testId="para" "line one\nline two\nline three\nline four\nline five\nline six" white-space="pre" line-height=15 font-size=12
"##;
    let mut p = boot_raster(source, (600., 120.));
    let _ = p.frame();
    let para = id_of(&p, "para");
    // Two 200px columns + 20px gap under skewX(45deg) about (0,0):
    // (220, 10) -> local (210, 10) lies in the gap (on the column rule), so it must miss `para`.
    assert_ne!(
        p.hit(220., 10.),
        Some(para),
        "(220, 10) lands on the sheared column gap and must miss para"
    );
    // (215, 30) -> local (185, 30) lies inside the first column fragment, so it must hit `para`.
    assert_eq!(
        p.hit(215., 30.),
        Some(para),
        "(215, 30) lands inside the sheared first fragment and must hit para"
    );
}

#[test]
fn reflected_3d_box_with_hidden_backface_paints_and_hits() {
    let source = r##"component App
  view
    box width=340 height=120 background-color="#ffffff"
      box testId="reflect" position="absolute" left=0 top=0 width=100 height=100 background-color="#ff0000" translate="0px 0px 1px" transform="matrix(-1, 0, 0, 1, 0, 0)" backface-visibility="hidden"
      box testId="back" position="absolute" left=110 top=0 width=100 height=100 background-color="#00ff00" rotate="180deg y" backface-visibility="hidden"
      box testId="back-reflect" position="absolute" left=220 top=0 width=100 height=100 background-color="#0000ff" rotate="180deg y" transform="matrix(-1, 0, 0, 1, 0, 0)" backface-visibility="hidden"
"##;
    let mut p = boot_raster(source, (340., 120.));
    let pixmap = p.frame();
    let reflect = id_of(&p, "reflect");
    let back = id_of(&p, "back");
    let back_reflect = id_of(&p, "back-reflect");

    // 2D reflection + translateZ(1px) stays front-facing: red pixels and hit at (15, 15).
    let px = pixel(&pixmap, 15, 15);
    assert!(
        px[0] > 230 && px[1] < 20 && px[2] < 20,
        "reflected box with hidden backface must paint red at (15, 15): {px:?}"
    );
    assert_eq!(p.hit(15., 15.), Some(reflect));

    // rotateY(180deg) (with or without 2D reflection) is back-facing and hidden.
    let px_back = pixel(&pixmap, 150, 50);
    assert!(
        px_back[0] > 230 && px_back[1] > 230 && px_back[2] > 230,
        "rotateY(180deg) must stay hidden: {px_back:?}"
    );
    assert_ne!(p.hit(150., 50.), Some(back));

    let px_br = pixel(&pixmap, 260, 50);
    assert!(
        px_br[0] > 230 && px_br[1] > 230 && px_br[2] > 230,
        "rotateY(180deg) + 2D reflection must stay hidden: {px_br:?}"
    );
    assert_ne!(p.hit(260., 50.), Some(back_reflect));
}

#[test]
fn sheared_drop_shadow_preserves_3d_rotated_child_shadow() {
    let source = r##"component App
  view
    box width=120 height=80 background-color="#ffffff"
      box position="absolute" left=-32 top=20 width=20 height=20 transform="skewX(5deg)" transform-origin="0 0" filter="drop-shadow(80px 0px 0px #000000)"
        box width=20 height=20 background-color="#ff0000" rotate="20deg y"
"##;
    let mut p = boot_raster(source, (120., 80.));
    let pixmap = p.frame();
    let px = pixel(&pixmap, 57, 30);
    assert!(
        px[0] < 20 && px[1] < 20 && px[2] < 20,
        "drop-shadow of 3D-rotated child inside offscreen sheared filter box must paint black at (57, 30): {px:?}"
    );
}

#[test]
fn scaled_child_inside_sheared_wrapper_does_not_inflate_scroll_overflow() {
    let source = r##"component App
  view
    scroll testId="port" width=100 height=100 overflow="auto"
      box width=10 height=10 transform="skewX(45deg)" transform-origin="0 0"
        box width=100 height=100 scale=0.5 transform-origin="0 0"
"##;
    let mut p = boot_raster(source, (120., 120.));
    let _ = p.frame();
    let port = id_of(&p, "port");
    let max = p
        .scrollers_at(10., 10.)
        .chain
        .into_iter()
        .find(|s| s.id == port)
        .map_or((0., 0.), |s| s.max);
    assert_eq!(
        max,
        (0., 0.),
        "50x50 scaled child sheared by 45deg spans [0..100] and must add zero travel"
    );

    // Same hierarchy inside a 50x50 scroller: sheared 50x50 reaches x=100 (50px X travel) and y=50 (0px Y travel).
    let small = source.replace(
        "width=100 height=100 overflow=\"auto\"",
        "width=50 height=50 overflow=\"auto\"",
    );
    let mut ps = boot_raster(&small, (120., 120.));
    let _ = ps.frame();
    let port_s = id_of(&ps, "port");
    let max_s = ps
        .scrollers_at(10., 10.)
        .chain
        .into_iter()
        .find(|s| s.id == port_s)
        .expect("50x50 scroller scrolls horizontally")
        .max;
    assert!(
        (max_s.0 - 50.0).abs() < 0.5 && max_s.1.abs() < 0.5,
        "50x50 scroller must report (50, 0) travel without unscaled child height, got {max_s:?}"
    );
}

/// A 100×100 scroller holding `child`, and its travel. Each expectation is
/// Chromium's `scrollWidth`/`scrollHeight` for the same markup less the port.
fn port_travel(child: &str) -> (f32, f32) {
    let source = format!(
        "component App\n  view\n    scroll testId=\"port\" width=100 height=100 overflow=\"auto\" position=\"relative\"\n{child}"
    );
    let mut p = boot_raster(&source, (120., 120.));
    let _ = p.frame();
    let port = id_of(&p, "port");
    travel(&mut p, port, (5., 5.))
}

/// CSS Overflow 3 §2.2: a box whose transformed border box and overflow lie
/// wholly before the scroll origin adds nothing on either axis; one that
/// reaches past it counts whole.
#[test]
fn transformed_overflow_wholly_before_the_scroll_origin_adds_no_travel() {
    let left = r#"      box position="absolute" left=0 top=0 width=30 height=20 transform="matrix(1,0,0.1,1,-120,170)" transform-origin="0 0""#;
    assert_eq!(port_travel(&format!("{left}\n")), (0., 0.));
    let reaching =
        format!("{left}\n        box position=\"absolute\" left=150 top=0 width=10 height=10\n");
    assert_eq!(port_travel(&reaching), (0., 90.));
    let above = r#"      box position="absolute" left=0 top=0 width=30 height=20 transform="matrix(1,0,0,1,170,-40)""#;
    assert_eq!(port_travel(&format!("{above}\n")), (0., 0.));
}

/// An in-flow child's margin box counts as laid out, its sign kept, and
/// its border box where the transform draws it.
#[test]
fn a_negative_trailing_margin_shrinks_a_transformed_childs_layout_contribution() {
    let child = r#"      box width=180 height=20 margin-right=-80 transform="matrix(0.5,0,0,0.5,0,0)" transform-origin="0 0""#;
    assert_eq!(port_travel(&format!("{child}\n")), (0., 0.));
}

/// A transformed box whose border box and overflow have no area adds
/// nothing; one with content counts its border box's extent with it.
#[test]
fn an_empty_transformed_box_adds_no_travel_unless_it_holds_content() {
    let empty = r#"      box position="absolute" left=0 top=0 width=50 height=0 transform="matrix(1,0,0,1,0,110)""#;
    assert_eq!(port_travel(&format!("{empty}\n")), (0., 0.));
    let holding = format!("{empty}\n        box width=10 height=10\n");
    assert_eq!(port_travel(&holding), (0., 20.));
    let wide = r#"      box position="absolute" left=0 top=0 width=300 height=0 transform="matrix(1,0,0,1,0,50)"
        box width=10 height=10
"#;
    assert_eq!(port_travel(wide), (200., 0.));
}
