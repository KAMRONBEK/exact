//! How an element looks: its shadows, borders and blur, and its look under a press or a pointer.

use super::*;

fn toggle_frames(style: &str) -> [wire::Node; 3] {
    frames(&format!("testId=\"box\" {style}"), "")
}

/// The "box" node before and after two presses of a button that flips `on`.
fn frames(main: &str, child: &str) -> [wire::Node; 3] {
    frames_of("box", main, child)
}

fn frames_of(node: &str, main: &str, child: &str) -> [wire::Node; 3] {
    let plan = compile_plan(&format!(
        r#"component App:
  state on = true
  action toggle:
    on = !on
  view:
    main width="100%" height="100%" viewport-fit="cover" {main}:
      button "Toggle" press=toggle testId="toggle"
{child}"#
    ));
    let viewport = exact_engine_api::DEFAULT_VIEWPORT;
    let mut session =
        Session::boot(&plan, 1, viewport, SafeAreaInsets::default(), FixedMeasure).unwrap();
    let mut scene = wire::Mirror::default();
    std::array::from_fn(|step| {
        if step != 0 {
            let id = scene.by_test_id("toggle").unwrap();
            assert!(session.press(scene.revision, id, scene.nodes[&id].generation, step as u64));
        }
        let delta = scene.apply(&session.take_and_acknowledge_delta().unwrap());
        assert_eq!(delta.whole, step == 0);
        scene.nodes[&scene.by_test_id(node).unwrap()].clone()
    })
}

#[test]
fn status_style_reaches_the_window_without_a_fill_change() {
    let frames = toggle_frames(r#"status-bar-style=(on ? "light-content" : "dark-content")"#);
    let icons = frames.map(|n| n.light_icons);
    assert_eq!(icons, [Some(true), Some(false), Some(true)]);
}

#[test]
fn navigation_icons_change_independently_and_clear_on_an_invalid_binding() {
    let frames = toggle_frames(
        r#"status-bar-style="dark-content" -exact-navigation-bar-style=(on ? "light-content" : "dark-content")"#,
    );
    assert!(frames.iter().all(|n| n.light_icons == Some(false)));
    assert_eq!(
        frames.map(|n| n.light_navigation),
        [Some(true), Some(false), Some(true)]
    );

    let frames = toggle_frames(r#"-exact-navigation-bar-style=(on ? "light-content" : "")"#);
    assert!(frames.iter().all(|n| n.light_icons.is_none()));
    assert_eq!(
        frames.map(|n| n.light_navigation),
        [Some(true), None, Some(true)]
    );
}

#[test]
fn glyph_shadow_changes_without_moving_the_label() {
    let frames = frames_of(
        "label",
        "",
        r##"      text "78" testId="label" font-size=26 text-shadow=(on ? "0 1px 3px #000000CC" : "none")"##,
    );
    let shadow = Some(([0., 1., 3., 0.], 0xcc000000));
    assert!(frames
        .iter()
        .all(|n| n.frame == frames[0].frame && n.shadows.is_empty()));
    assert_eq!(frames.map(|n| n.glyph_shadow), [shadow, None, shadow]);
}

#[test]
fn outer_shadow_changes_without_a_fill_change() {
    let frames = toggle_frames(r##"box-shadow=(on ? "0 12px 22px #06445AC0" : "none")"##);
    let expected = vec![(false, [0., 12., 22., 0.], 0xc006445a)];
    let expected = [expected.clone(), vec![], expected];
    assert_eq!(frames.map(|n| n.shadows), expected);
}

#[test]
fn every_shadow_layer_arrives_in_order() {
    let frames = toggle_frames(
        r##"box-shadow=(on ? "0 1px 2px #000, inset 1px 2px 3px 4px #06445AC0, 0 0 0 6px #fff" : "inset 0 0 8px #000")"##,
    );
    let layers = vec![
        (false, [0., 1., 2., 0.], 0xff000000),
        (true, [1., 2., 3., 4.], 0xc006445a),
        (false, [0., 0., 0., 6.], 0xffffffff),
    ];
    let inset = vec![(true, [0., 0., 8., 0.], 0xff000000)];
    let expected = [layers.clone(), inset, layers];
    assert_eq!(frames.map(|n| n.shadows), expected);
}

#[test]
fn border_patterns_arrive_between_shadows_and_hit_slop() {
    let frames = toggle_frames(
        r##"border="2px dashed #000" border-left-style=(on ? "dotted" : "solid") border-top-style=(on ? "dashed" : "none") box-shadow="0 1px 2px #000" -exact-hit-slop="4px""##,
    );
    let slop = Some([4.; 4]);
    assert!(frames
        .iter()
        .all(|n| n.shadows.len() == 1 && n.hit_slop == slop));
    let expected = [0x04050505, 0x00050500, 0x04050505];
    assert_eq!(frames.map(|n| n.border_patterns), expected);
}

#[test]
fn a_solid_border_clears_its_pattern() {
    let frames = toggle_frames(
        r##"border-width=1 border-color="#000" border-style=(on ? "dotted" : "solid")"##,
    );
    let dotted = 0x04040404;
    assert_eq!(frames.map(|n| n.border_patterns), [dotted, 0, dotted]);
}

#[test]
#[cfg(exact_canvas_images)]
fn an_image_blur_arrives_after_the_shadow_and_returns_to_zero() {
    let image = r##"      image "assets/a.png" testId="photo" box-shadow="0 1px 2px #000000" filter=(on ? "blur(6px)" : "none")
"##;
    let frames = frames_of("photo", "", image);
    assert!(frames.iter().all(|n| n.shadows.len() == 1));
    assert_eq!(frames.map(|n| n.image_blur), [Some(6.), Some(0.), Some(6.)]);
}

#[cfg(exact_scene_admission)]
const PRESSED: &str = r##"      button testId="box" press=toggle:
        :active:
          scale=0.97
          opacity=0.6
          background-color="light-dark(#06445AC0, #ABCDEF)"
        text "Go"
"##;

/// The canvas plays a press without asking the app, so the style has to arrive before the touch.
#[test]
fn press_style_reaches_the_canvas_and_clears() {
    let frames =
        toggle_frames(r##"-exact-press-opacity=(on ? 0.5 : 1) box-shadow="0 1px 2px #000000""##);
    assert!(frames.iter().all(|n| n.shadows.len() == 1));
    let expected = Some((1, [0.5, 1.], 0));
    assert_eq!(frames.map(|n| n.press), [expected, None, expected]);
}

#[test]
#[cfg(exact_scene_admission)]
fn press_style_carries_the_effective_scheme() {
    let held = |argb| Some((0b1111, [0.6, 0.97], argb));
    let (light, dark) = (held(0xc006445a), held(0xffabcdef));
    let frames = frames(r#"color-scheme=(on ? "dark" : "light")"#, PRESSED);
    assert_eq!(frames.map(|n| n.press), [dark, light, dark]);
}

/// The canvas learns which control moves a child, however many boxes lie between them.
#[test]
#[cfg(exact_scene_admission)]
fn a_named_childs_press_arrives_with_its_control() {
    let plan = compile_plan(
        r##"component App:
  state open = true
  action toggle:
    open = !open
  view:
    button press=toggle aria-label="Pick" testId="pick":
      :active:
        #dot:
          scale=1
          background-color="light-dark(#112233, #445566)"
      view:
        if open:
          view#dot testId="dot" scale=0
        else:
          view:
            view#dot testId="dot" scale=0.5
"##,
    );
    let viewport = exact_engine_api::DEFAULT_VIEWPORT;
    let mut session =
        Session::boot(&plan, 1, viewport, SafeAreaInsets::default(), FixedMeasure).unwrap();
    let mut scene = wire::Mirror::default();
    for step in 0..3 {
        scene.apply(&session.take_and_acknowledge_delta().unwrap());
        let pick = scene.by_test_id("pick").unwrap();
        let dot = &scene.nodes[&scene.by_test_id("dot").unwrap()];
        assert_eq!(dot.press, Some((0b1100, [1., 1.], 0xff112233)));
        assert_eq!(dot.press_control, pick);
        assert_eq!(scene.nodes[&pick].press, None);
        assert!(session.press(scene.revision, pick, scene.nodes[&pick].generation, step));
    }
}

/// The canvas shows a look without asking the app, so the row names the elements that it belongs to.
#[test]
#[cfg(exact_scene_admission)]
fn a_hover_look_arrives_with_the_elements_that_the_pointer_is_over() {
    if !cfg!(any(exact_hover_look, not(exact_no_scene_colours))) {
        return;
    }
    let plan = compile_plan(
        r##"component App:
  state dark = false
  state open = true
  action toggle:
    dark = !dark
  action close:
    open = false
  view:
    column color-scheme=(dark ? "dark" : "light"):
      button press=toggle testId="box" color="#000000" border-width=1:
        :hover:
          color="light-dark(#112233, #445566)"
          background-color="AccentColor"
          border-top-color="#abcdef"
          opacity=0.6
          #dot:
            scale=1
        view:
          view#dot testId="dot" scale=0
          text "Go" testId="go"
          text "Own" testId="own" color="#010203"
      if open:
        button press=close testId="close":
          text "Close"
"##,
    );
    let viewport = exact_engine_api::DEFAULT_VIEWPORT;
    let mut session =
        Session::boot(&plan, 1, viewport, SafeAreaInsets::default(), FixedMeasure).unwrap();
    let mut scene = wire::Mirror::default();
    for step in 0..3 {
        scene.apply(&session.take_and_acknowledge_delta().unwrap());
        let id = |name| scene.by_test_id(name).unwrap();
        let hover = |name| scene.nodes[&id(name)].hover;
        let ink = if step == 1 { 0xff445566 } else { 0xff112233 };
        let (flags, owners, factors, colours) = hover("box").unwrap();
        // Opacity, background, text colour and the top side of its own. The other sides follow the text.
        assert_eq!(flags, 0b1110_0001_1101);
        assert_eq!((owners, factors), ([id("box"); 2], [0.6, 1., 1.]));
        assert_eq!((colours[1], colours[5]), (0xffabcdef, ink));
        assert_eq!(colours[0] >> 24, 0xff, "the accent colour of this system");
        let (flags, owners, factors, _) = hover("dot").unwrap();
        assert_eq!((flags & 0xff, owners[0]), (0b1010, id("box")));
        assert_eq!(factors, [1.; 3]);
        let (flags, owners, _, colours) = hover("go").unwrap();
        assert_eq!((flags & 0xff, owners[1], colours[5]), (8, id("box"), ink));
        assert_eq!(hover("own"), None);
        let id = id("box");
        assert!(session.press(scene.revision, id, scene.nodes[&id].generation, step));
    }
}

#[test]
#[cfg(exact_scene_admission)]
fn local_scheme_updates_auto_icons_and_shadow_ink() {
    let frames = toggle_frames(
        r#"color-scheme=(on ? "dark" : "light") status-bar-style="auto" -exact-navigation-bar-style="auto" box-shadow="0 0 0 6px light-dark(#123456,#abcdef)""#,
    );
    let paint = |dark, ink| (Some(dark), vec![(false, [0., 0., 0., 6.], ink)]);
    let dark = paint(true, 0xffabcdef);
    assert!(frames.iter().all(|n| n.light_navigation == n.light_icons));
    assert_eq!(
        frames.map(|n| (n.light_icons, n.shadows)),
        [dark.clone(), paint(false, 0xff123456), dark]
    );
}

#[test]
#[cfg(any(exact_text_line_ink, not(exact_native)))]
fn a_line_colour_follows_the_scheme_and_leaves_the_other_line_to_the_letters() {
    let around = frames_of(
        "text",
        r#"color-scheme=(on ? "dark" : "light")"#,
        r##"      text testId="around" text-decoration="underline light-dark(#123456,#abcdef)":
        text "Read" testId="text" text-decoration="line-through"
"##,
    );
    let dark = (Some([0xffabcdef, 0]), 0);
    assert_eq!(
        around.map(|n| (n.line_inks, n.text_flags & 4)),
        [dark, (Some([0xff123456, 0]), 0), dark]
    );
    // A transparent line is not one in the colour of the letters.
    let clear = frames(
        "",
        r##"      text "Read" testId="box" text-decoration=(on ? "underline transparent" : "underline")
"##,
    );
    assert_eq!(
        clear.map(|n| n.line_inks),
        [Some([1, 0]), None, Some([1, 0])]
    );
}

#[test]
#[cfg(any(exact_text_line_ink, not(exact_native)))]
fn a_plain_underline_on_a_parent_sends_its_size_and_the_start_of_the_inner_line() {
    for kind in ["column", "button"] {
        let body = format!(
            r#"      {kind} testId="owner" font-size=48 text-decoration=(on ? "underline" : "none"):
        text "Read" testId="text" font-size=20 text-decoration="underline"
"#
        );
        let outer = frames_of("owner", "", &body);
        assert_eq!(outer[0].font_size, 48.);
        assert_eq!(outer.map(|n| n.text_flags & 4), [4, 0, 4]);
        let inner = frames_of("text", "", &body);
        assert_eq!(inner.map(|n| n.underlines_again), [true, false, true]);
    }
}

#[test]
#[cfg(any(exact_text_line_ink, not(exact_native)))]
fn a_text_says_that_it_underlines_again_what_a_text_around_it_underlines() {
    let inner = frames_of(
        "text",
        "",
        r##"      text testId="around" text-decoration="underline #123456":
        text "Read" testId="text" text-decoration=(on ? "underline" : "none")
"##,
    );
    let own = (Some([0, 0]), 4, true);
    assert_eq!(
        inner.map(|n| (n.line_inks, n.text_flags & 4, n.underlines_again)),
        [own, (Some([0xff123456, 0]), 0, false), own]
    );
}

#[test]
#[cfg(any(exact_text_line_ink, not(exact_native)))]
fn a_text_out_of_the_flow_says_that_its_underline_is_alone() {
    let apart = frames_of(
        "text",
        "",
        r##"      text testId="around" text-decoration="underline #123456":
        text "Read" testId="text" position="absolute" text-align="right" text-decoration=(on ? "underline" : "none")
"##,
    );
    assert_eq!(
        apart.map(|n| (
            n.text_align,
            n.text_flags & 4,
            n.underlines_again,
            n.underlines_apart
        )),
        [
            (2, 4, false, true),
            (2, 0, false, false),
            (2, 4, false, true)
        ]
    );
}

#[test]
#[cfg(any(exact_text_line_ink, not(exact_native)))]
fn an_underline_at_a_distance_is_not_one_that_the_letters_draw() {
    let frames = frames(
        "",
        r##"      text "Read" testId="box" text-decoration="underline line-through" text-underline-offset=(on ? "4px" : "auto")
"##,
    );
    let apart = (Some([0, 0]), Some(4.), 8);
    assert_eq!(
        frames.map(|n| (n.line_inks, n.underline_offset, n.text_flags & 12)),
        [apart, (None, None, 12), apart]
    );
}

#[test]
#[cfg(any(exact_text_line_ink, not(exact_native)))]
fn a_strike_starts_again_or_outside_the_flow() {
    let frames = frames_of(
        "text",
        "",
        r#"      column text-decoration="line-through underline":
        text "Read" testId="text" text-decoration="line-through" position=(on ? "absolute" : "relative")
"#,
    );
    assert_eq!(
        frames.map(|n| (n.strike_start, n.underlines_again, n.underlines_apart)),
        [(2, false, false), (1, false, false), (2, false, false)]
    );
}
