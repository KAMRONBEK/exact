use super::*;

#[cfg(exact_focus_look)]
#[test]
fn keyboard_paint_is_separate_from_the_pointer_on_the_same_box() {
    use exact_scene::{FocusFeedback, Item, Node, Producer, Side, Tables, motion::hover_flag};
    let mut page = Tables::default();
    page.roots.push(1);
    page.items.push(Item {
        node: Node {
            node: 1,
            generation: 1,
            ..Default::default()
        },
        children: vec![],
    });
    #[cfg(exact_hover_look)]
    {
        use exact_scene::HoverFeedback;
        let hover = HoverFeedback {
            node: 1,
            flags: hover_flag::HAS_OPACITY | hover_flag::HAS_INK,
            ink_light: 0x112233ff,
            ink_dark: 0x445566ff,
            opacity: 0.25,
            ..Default::default()
        };
        HoverFeedback::of_mut(&mut page.sides).insert(1, (hover, String::new()));
    }
    let press = PressFeedback {
        node: 1,
        flags: press_flag::HAS_BG,
        bg_light: 0x339966ff,
        bg_dark: 0x664433ff,
        ..Default::default()
    };
    PressFeedback::of_mut(&mut page.sides).insert(1, (press, String::new()));
    let focus = FocusFeedback {
        node: 1,
        flags: hover_flag::HAS_OPACITY | hover_flag::HAS_BG,
        opacity: 0.75,
        bg_light: 0xfacc15ff,
        bg_dark: 0x854d0eff,
        ..Default::default()
    };
    FocusFeedback::of_mut(&mut page.sides).insert(1, (focus, String::new()));
    let mut scene = Snapshot::default();
    scene
        .apply(&Producer::new(1, 1).unwrap().next(page).unwrap().unwrap())
        .unwrap();
    let expected = |state, other| Look {
        node: 1,
        element: 1,
        state,
        other,
    };
    let system = System {
        #[cfg(exact_platform_paint)]
        named: Some(Box::new(Named {
            pairs: HashMap::from([((1, true), [0xabcdefff; 2]), ((1, false), [0xfedcbaff; 2])]),
            ..Default::default()
        })),
        ..Default::default()
    };
    #[cfg(exact_platform_paint)]
    {
        let (of, _) = system.of(&scene, PaintPass::Resting { idle: false });
        assert_eq!(of(1, Use::Ground, 0, [0; 2]), Some([0xfedcbaff; 2]));
        assert_eq!(of(1, Use::Ink, 0, [0; 2]), Some([0xabcdefff; 2]));
    }
    assert_eq!(
        looks(&scene, &system),
        [
            #[cfg(exact_hover_look)]
            expected(State::Over, Other::Opacity(0.25)),
            #[cfg(exact_hover_look)]
            expected(State::Over, Other::Ink([0x112233ff, 0x445566ff])),
            expected(
                State::Keyed,
                Other::Background([focus.bg_light, focus.bg_dark])
            ),
            expected(State::Keyed, Other::Opacity(0.75)),
            expected(
                State::Held,
                Other::Background([press.bg_light, press.bg_dark])
            ),
        ]
    );
}

#[cfg(all(target_os = "macos", exact_canvas_images))]
pub(crate) fn white(side: usize) -> Encoded {
    use objc2_core_graphics::*;
    let mut pixels = vec![255_u8; side * side * 4];
    // SAFETY: `pixels` has the rows and outlives the context.
    let image = unsafe {
        let context = CGBitmapContextCreate(
            pixels.as_mut_ptr().cast(),
            side,
            side,
            8,
            side * 4,
            Some(&crate::display::srgb()),
            CGImageAlphaInfo::NoneSkipLast.0,
        );
        CGBitmapContextCreateImage(context.as_deref()).unwrap()
    };
    Encoded::new(image).unwrap()
}

#[cfg(all(target_os = "macos", exact_canvas_images))]
#[test]
fn a_page_that_rests_lends_its_pictures_to_the_system() {
    use exact_scene::{
        ClipRect, ImageSource, Item, Kind, Node, Producer, ScrollExtent, Side, Tables,
    };
    const SIDE: usize = 200;
    const VIEW: [f32; 2] = [200., 640.];
    // A scroller with a photo that is past the tiles drawn ahead, and less than a screen away.
    let node = |node, kind: Kind, y, height, children| Item {
        node: Node {
            node,
            generation: 1,
            kind: kind as u32,
            y,
            width: SIDE as f32,
            height,
            ..Default::default()
        },
        children,
    };
    let mut scene = Tables::default();
    scene.roots.push(1);
    let photo = node(2, Kind::Image, 1100., SIDE as f32, vec![]);
    let scroller = node(1, Kind::Scroll, 0., VIEW[1], vec![2]);
    scene.items.extend([scroller, photo]);
    let clip = ClipRect {
        node: 1,
        x: 0.,
        y: 0.,
        width: VIEW[0],
        height: VIEW[1],
    };
    ClipRect::of_mut(&mut scene.sides).insert(1, (clip, String::new()));
    let extent = ScrollExtent::new(1, VIEW[0], 2000., 0, 0);
    ScrollExtent::of_mut(&mut scene.sides).insert(1, (extent, String::new()));
    let source = ImageSource {
        node: 2,
        ..Default::default()
    };
    ImageSource::of_mut(&mut scene.sides).insert(2, (source, "photo".into()));
    let mut view = View::open(CALayer::new()).unwrap();
    let scene = Producer::new(1, 1).unwrap().next(scene).unwrap().unwrap();
    view.apply(&scene).unwrap();
    view.picture("photo", white(SIDE));
    let refresh = |view: &mut View| {
        let [width, height] = VIEW.map(|side| side as u32);
        let (size, space) = (Size { width, height }, crate::display::srgb());
        let again = view.refresh(PAGE, size, 1., Scheme::Light, Some([0; 3]), &space);
        view.draw();
        std::thread::sleep(std::time::Duration::from_millis(1));
        again
    };
    refresh(&mut view);
    view.scroll(1, [0., 10.]);
    while refresh(&mut view) == Again::Next {}
    assert!(view.tidy());
    // A step of a scroll is no rest either, though nothing is refreshed for it.
    view.scroll(1, [0., 11.]);
    assert!(view.tidy());
    assert_eq!(view.gpu.lent.len(), 1, "the page moved a moment ago");
    while view.tidy() {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(view.gpu.lent.is_empty());
}

#[test]
fn the_picture_before_stays_while_another_comes_over_it() {
    use exact_scene::{ImageSource, Item, Kind, Node, Producer, Side, Tables};
    let mut scene = Tables::default();
    scene.roots.push(1);
    let node = Node {
        node: 1,
        generation: 1,
        kind: Kind::Image as u32,
        width: 20.,
        height: 20.,
        ..Default::default()
    };
    let children = vec![];
    scene.items.push(Item { node, children });
    let source = ImageSource {
        node: 1,
        ..Default::default()
    };
    ImageSource::of_mut(&mut scene.sides).insert(1, (source, "photo".into()));
    let mut view = View::open(CALayer::new()).unwrap();
    let scene = Producer::new(1, 1).unwrap().next(scene).unwrap().unwrap();
    view.apply(&scene).unwrap();
    let rests = |view: &mut View| {
        let side = Size {
            width: 20,
            height: 20,
        };
        view.refresh(PAGE, side, 1., Scheme::Light, None, &crate::display::srgb());
        view.draw();
        while view.tidy() {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        view.pictures.size(&before(1)).is_some()
    };
    view.picture("photo", white(20));
    assert!(!rests(&mut view));
    view.arrives(1, 60.);
    view.picture("photo", white(20));
    assert!(rests(&mut view));
    view.arrives(1, 0.);
    assert!(!rests(&mut view));

    // What the scene no longer names goes, and what comes last stays a while.
    let side = (SPARE as f64 / 2.).sqrt() as usize;
    for name in ["1", "2", "3"] {
        view.picture(name, white(side));
    }
    let mut gone = vec![];
    view.forget(|source| gone.push(source.to_string()));
    assert_eq!(gone, ["1"]);
}

#[test]
fn a_raised_contrast_changes_colours_but_not_those_of_a_shadow() {
    unsafe extern "C" fn raise(_: *mut c_void, both: *mut [u32; 2]) {
        let both = unsafe { &mut *both };
        if *both == [1, 2] {
            *both = [3, 4];
        }
    }
    let system = System {
        raise: Some((std::ptr::null_mut(), raise)),
        ..Default::default()
    };
    let scene = Snapshot::default();
    let (of, all) = system.of(&scene, PaintPass::Resting { idle: false });
    assert!(all);
    assert_eq!(of(1, Use::Ground, 0, [1, 2]), Some([3, 4]));
    assert_eq!(of(1, Use::Ink, 0, [5, 6]), Some([5, 6]));
    assert_eq!(of(1, Use::Own, 0, [1, 2]), Some([1, 2]));
}

#[cfg(all(exact_native, exact_tier2_text))]
#[test]
fn a_link_in_a_text_has_its_colour_for_the_scheme() {
    use exact_scene::{GlyphLines, Item, Kind, Node, Producer, Side, Tables, exgl};
    let glyph = |source_start| exgl::ExglGlyph {
        source_start,
        source_end: source_start + 1,
        ..Default::default()
    };
    let run = exgl::ExglRun {
        glyphs: (0..3).map(glyph).collect(),
        ..Default::default()
    };
    let line = exgl::ExglLine {
        runs: vec![run],
        ..Default::default()
    };
    let text = exgl::ExglDocument {
        version: exgl::MAX_VERSION,
        source_text: "see".into(),
        lines: vec![line],
        ..Default::default()
    };
    let node = Node {
        node: 1,
        generation: 1,
        kind: Kind::Text as u32,
        width: 100.,
        height: 20.,
        ..Default::default()
    };
    let mut scene = Tables::default();
    scene.roots.push(1);
    scene.items.push(Item {
        node,
        children: vec![],
    });
    let lines = exgl::encode_base64(&exgl::encode_v3(&text));
    let row = GlyphLines {
        node: 1,
        ..Default::default()
    };
    GlyphLines::of_mut(&mut scene.sides).insert(1, (row, lines));
    let links = "1:2:https://example.org/\n".into();
    ParagraphLinks::of_mut(&mut scene.sides).insert(1, (ParagraphLinks::new(1), links));
    let mut view = View::open(CALayer::new()).unwrap();
    let scene = Producer::new(1, 1).unwrap().next(scene).unwrap().unwrap();
    view.apply(&scene).unwrap();
    for (scheme, ink) in [(Scheme::Light, 0x0000_eeff), (Scheme::Dark, 0x9e9e_ffff)] {
        let (size, space) = (
            Size {
                width: 100,
                height: 20,
            },
            crate::display::srgb(),
        );
        view.refresh(PAGE, size, 1., scheme, None, &space);
        let (read, _) = view.surfaces[&PAGE].read.as_ref().unwrap();
        let runs = &read.display[0].glyphs.as_ref().unwrap().lines[0].runs;
        let shown = runs.iter().map(|run| (run.glyphs.len(), run.color_rgba));
        assert_eq!(shown.collect::<Vec<_>>(), [(1, 0), (2, ink)]);
    }
}

#[test]
fn a_box_that_only_curves_its_corners_is_no_part() {
    use exact_scene::{Item, Node, Producer, Side, Tables};
    let mut scene = Tables::default();
    scene.roots.push(1);
    for node in 1..=4 {
        let children = (node < 4).then_some(node + 1).into_iter().collect();
        let node = Node {
            node,
            generation: 1,
            ..Default::default()
        };
        scene.items.push(Item { node, children });
        let transitions = u32::from(node.node == 3);
        let row = Transform {
            node: node.node,
            scale: 1.,
            scale_y: 1.,
            continuous: 1,
            transitions,
            ..Default::default()
        };
        Transform::of_mut(&mut scene.sides).insert(node.node.into(), (row, Default::default()));
    }
    // The handle in box 2 drags that.
    let handle = Gesture {
        node: 4,
        target_depth: 2,
        ..Default::default()
    };
    Gesture::of_mut(&mut scene.sides).insert(4, (handle, String::new()));
    let mut view = View::open(CALayer::new()).unwrap();
    let scene = Producer::new(1, 1).unwrap().next(scene).unwrap().unwrap();
    view.apply(&scene).unwrap();
    assert_eq!(view.apart(), [2, 3]);
}

#[test]
fn what_a_state_sets_takes_its_time() {
    use exact_scene::{Item, Node, Producer, Side, Tables};
    const SIDE: u32 = 20;
    let mut scene = Tables::default();
    for node in [1, 2] {
        let node = Node {
            node,
            generation: 1,
            width: SIDE as f32,
            height: SIDE as f32,
            ..Default::default()
        };
        scene.roots.push(node.node);
        scene.items.push(Item {
            node,
            children: vec![],
        });
    }
    let press = PressFeedback {
        node: 1,
        flags: press_flag::HAS_BG,
        bg_light: 0xff,
        ..Default::default()
    };
    PressFeedback::of_mut(&mut scene.sides).insert(1, (press, String::new()));
    let mut moves = Transform {
        node: 2,
        scale: 1.,
        scale_y: 1.,
        ..Default::default()
    };
    // `transition: background-color 0.2s linear`
    moves.background_timing.duration = 0.2;
    Transform::of_mut(&mut scene.sides).insert(2, (moves, String::new()));
    let mut view = View::open(CALayer::new()).unwrap();
    let scene = Producer::new(1, 1).unwrap().next(scene).unwrap().unwrap();
    view.apply(&scene).unwrap();
    let time = |state, other| {
        let look = Look {
            node: 2,
            element: 2,
            state,
            other,
        };
        let timing = view.timing(&look).filter(Transition::starts);
        timing.map_or(0., |timing| timing.duration as f32)
    };
    let ground = Other::Background([0xff; 2]);
    assert_eq!(time(State::Over, ground), 0.2);
    assert_eq!(time(State::Over, Other::Opacity(0.5)), 0.);
    assert_eq!(time(State::Held, Other::Opacity(0.5)), PRESS as f32);
    // The view asks for the next frame until the colour is there.
    let refresh = |view: &mut View| {
        let (size, space) = (
            Size {
                width: SIDE,
                height: SIDE,
            },
            crate::display::srgb(),
        );
        let again = view.refresh(PAGE, size, 1., Scheme::Light, None, &space);
        view.draw();
        (again, view.surfaces[&PAGE].turning.is_some())
    };
    assert!(view.state(State::Held, 1, true, true));
    let start = CACurrentMediaTime();
    while let (again, true) = refresh(&mut view) {
        assert!(matches!(again, Again::Next | Again::Moves));
    }
    let took = CACurrentMediaTime() - start;
    assert!((PRESS - 0.01..PRESS + 1.).contains(&took), "{took} s");
    assert!(view.state(State::Held, 1, false, false));
    assert!(!refresh(&mut view).1, "a still press moves");
}

#[test]
fn a_box_that_a_finger_moves_is_a_part() {
    use exact_scene::{Item, Node, Producer, Side, Tables};
    let mut scene = Tables::default();
    scene.roots.push(1);
    for node in 1..=4 {
        let children = (node < 4).then_some(node + 1).into_iter().collect();
        let node = Node {
            node,
            generation: 1,
            ..Default::default()
        };
        scene.items.push(Item { node, children });
    }
    let mut add = |node: u32, target_depth: u32, clauses: &str| {
        let row = Gesture {
            node,
            target_depth,
            ..Default::default()
        };
        Gesture::of_mut(&mut scene.sides).insert(node.into(), (row, clauses.into()));
    };
    add(1, 0, "tap(taps=2)");
    add(2, 0, "swipe(both, knee=64)");
    add(4, 1, "");
    let mut view = View::open(CALayer::new()).unwrap();
    let scene = Producer::new(1, 1).unwrap().next(scene).unwrap().unwrap();
    view.apply(&scene).unwrap();
    assert_eq!(view.apart(), [2, 3]);
}

#[test]
fn a_view_opens_after_the_gpu_was_readied_and_without_that() {
    View::prepare();
    for _ in 0..2 {
        View::open(CALayer::new()).unwrap();
        assert!(PREPARES.lock().unwrap().is_none());
    }
}

fn exit_on_second_box(scene: &mut exact_scene::Tables) {
    use exact_scene::{Side, motion};
    let exit = motion::WireAnim {
        name: "leave".into(),
        duration_ms: 200.,
        delay_ms: 0.,
        iterations: 1.,
        infinite: false,
        paused: false,
        direction: 0,
        fill_mode: 1,
        easing: motion::WireEasing::Linear,
        stops: vec![],
    };
    let row = KeyframeAnim::new(2, motion::anim_flag::HAS_EXIT, 0);
    let wire = motion::encode_base64_wire(&[], &[exit]).unwrap();
    KeyframeAnim::of_mut(&mut scene.sides).insert(2, (row, wire));
}

#[test]
fn a_box_with_only_an_exit_is_drawn_in_its_part_alone() {
    use exact_painted::APART;
    use exact_scene::{Item, Node, Paint, Producer, Side, Tables};
    let mut scene = Tables::default();
    scene.roots.push(1);
    for node in [1, 2] {
        let children = (node == 1).then_some(2).into_iter().collect();
        let node = Node {
            node,
            generation: 1,
            width: 20.,
            height: 20.,
            ..Default::default()
        };
        scene.items.push(Item { node, children });
    }
    let paint = Paint {
        node: 2,
        background_light: 0xff00_00ff,
        ..Default::default()
    };
    Paint::of_mut(&mut scene.sides).insert(2, (paint, String::new()));
    exit_on_second_box(&mut scene);
    let mut view = View::open(CALayer::new()).unwrap();
    let scene = Producer::new(1, 1).unwrap().next(scene).unwrap().unwrap();
    view.apply(&scene).unwrap();
    assert_eq!(view.apart(), [2]);
    view.part(2, Some([CALayer::new(), CALayer::new()]), true);
    let mut shown = |top| {
        let (size, space) = (
            Size {
                width: 20,
                height: 20,
            },
            crate::display::srgb(),
        );
        view.refresh(top, size, 1., Scheme::Light, None, &space);
        let (read, _) = view.surfaces[&top].read.as_ref().unwrap();
        let own = read.display.iter().filter(|drawing| drawing.node == 2);
        own.map(|drawing| drawing.unread).collect::<Vec<_>>()
    };
    assert_eq!([shown(PAGE), shown(2)], [vec![Some(APART)], vec![None]]);
}

#[test]
fn a_part_that_ended_is_drawn_until_its_layer_leaves() {
    use exact_scene::{Item, Node, Paint, Producer, Side, Tables};
    use std::time::{Duration, Instant};
    let mut scene = Tables::default();
    scene.roots.push(1);
    let node = Node {
        node: 1,
        generation: 1,
        width: 20.,
        height: 20.,
        ..Default::default()
    };
    scene.items.push(Item {
        node,
        children: vec![],
    });
    let paint = Paint {
        node: 1,
        background_light: 0xff00_00ff,
        ..Default::default()
    };
    Paint::of_mut(&mut scene.sides).insert(1, (paint, String::new()));
    let scene = Producer::new(1, 1).unwrap().next(scene).unwrap().unwrap();
    let mut view = View::open(CALayer::new()).unwrap();
    view.apply(&scene).unwrap();
    let size = Size {
        width: 20,
        height: 20,
    };
    let space = crate::display::srgb();
    for stays in [true, false] {
        let (around, root) = (CALayer::new(), CALayer::new());
        around.addSublayer(&root);
        view.part(1, Some([root.clone(), around.clone()]), false);
        view.refresh(1, size, 1., Scheme::Light, None, &space);
        view.draw();
        let drawn = || unsafe { root.sublayers() }.map_or(0, |layers| layers.len());
        assert_eq!(drawn(), 1);
        if !stays {
            root.removeFromSuperlayer();
        }
        view.part(1, None, false);
        assert_eq!(drawn(), usize::from(stays));
        root.removeFromSuperlayer();
        let end = Instant::now() + Duration::from_secs(5);
        while view.tidy() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!((drawn(), view.closing.len()), (0, 0));
    }
}

#[test]
fn a_view_casts_the_shadow_of_what_scrolls_in_it() {
    use exact_scene::{
        Acknowledgement, BoxShadow, Item, Node, Paint, Producer, Side, Tables,
        shadow::{ShadowLayer, encode_base64_wire},
    };
    const SIDE: u32 = 20;
    let layer = ShadowLayer {
        offset_y: 6.,
        blur: 4.,
        drop: true,
        light_rgba: 0x0000_0080,
        dark_rgba: 0xffff_ffff,
        ..Default::default()
    };
    let wire = encode_base64_wire(&[layer]).unwrap();
    // Box 2 has a shadow and a scroller, and so has box 4, whose scroller has a ground of its own.
    let scene = |casts: bool| {
        let mut scene = Tables::default();
        scene.roots.push(1);
        for (node, children) in [
            (1, vec![2, 4]),
            (2, vec![3]),
            (3, vec![]),
            (4, vec![5]),
            (5, vec![]),
        ] {
            let node = Node {
                node,
                generation: 1,
                width: SIDE as f32,
                height: SIDE as f32,
                flags: if matches!(node, 3 | 5) {
                    flag::SCROLLS
                } else {
                    0
                },
                ..Default::default()
            };
            scene.items.push(Item { node, children });
        }
        for node in [3, 5] {
            let row = ClipRect {
                node,
                ..Default::default()
            };
            ClipRect::of_mut(&mut scene.sides).insert(node.into(), (row, Default::default()));
        }
        for node in [2, 4].into_iter().filter(|_| casts) {
            let row = BoxShadow {
                node,
                ..Default::default()
            };
            BoxShadow::of_mut(&mut scene.sides).insert(node.into(), (row, wire.clone()));
        }
        let ground = Paint {
            node: 5,
            background_light: 0xffff_ffff,
            background_dark: 0xffff_ffff,
            ..Default::default()
        };
        Paint::of_mut(&mut scene.sides).insert(5, (ground, String::new()));
        scene
    };
    let mut view = View::open(CALayer::new()).unwrap();
    let mut from = Producer::new(1, 1).unwrap();
    view.apply(&from.next(scene(true)).unwrap().unwrap())
        .unwrap();
    assert_eq!(view.apart(), [2]);
    let whole = CALayer::new();
    view.part(2, Some([CALayer::new(), whole.clone()]), true);
    let size = Size {
        width: SIDE,
        height: SIDE,
    };
    let space = crate::display::srgb();
    let shown = |view: &mut View, scheme| {
        view.refresh(2, size, 1., scheme, None, &space);
        let (read, _) = view.surfaces[&2].read.as_ref().unwrap();
        assert!(read.display.iter().all(|drawing| drawing.faded.is_none()));
        whole.shadowOpacity()
    };
    assert_eq!(shown(&mut view, Scheme::Light), 128. / 255.);
    assert_eq!(
        (whole.shadowOffset().height, whole.shadowRadius()),
        (6., 4.)
    );
    assert_eq!(shown(&mut view, Scheme::Dark), 1.);
    let seen = Acknowledgement {
        session: 1,
        generation: 1,
        revision: 1,
    };
    from.acknowledge(&seen).unwrap();
    view.apply(&from.next(scene(false)).unwrap().unwrap())
        .unwrap();
    assert!(view.apart().is_empty());
    view.part(2, None, false);
    assert_eq!(whole.shadowOpacity(), 0.);
}

#[test]
fn an_open_dialog_has_no_place_among_what_the_page_draws() {
    use exact_scene::{Item, Node, Paint, Producer, Side, Tables};
    let mut scene = Tables::default();
    scene.roots.push(1);
    for node in 1..=3 {
        let children = if node == 1 { vec![2, 3] } else { vec![] };
        let row = Node {
            node,
            generation: 1,
            width: 20.,
            height: 20.,
            ..Default::default()
        };
        scene.items.push(Item {
            node: row,
            children,
        });
        let paint = Paint {
            node,
            background_light: 0xff00_00ff,
            ..Default::default()
        };
        Paint::of_mut(&mut scene.sides).insert(node.into(), (paint, String::new()));
    }
    let dialog = Dialog {
        node: 2,
        ..Default::default()
    };
    Dialog::of_mut(&mut scene.sides).insert(2, (dialog, String::new()));
    let mut view = View::open(CALayer::new()).unwrap();
    let scene = Producer::new(1, 1).unwrap().next(scene).unwrap().unwrap();
    view.apply(&scene).unwrap();
    let size = Size {
        width: 20,
        height: 20,
    };
    let space = crate::display::srgb();
    // One that moves in the page has its place there.
    for (moves, drawn) in [(false, &[1, 3][..]), (true, &[1, 2, 3])] {
        view.part(2, None, false);
        view.part(2, Some([CALayer::new(), CALayer::new()]), moves);
        view.refresh(PAGE, size, 1., Scheme::Light, None, &space);
        let (read, _) = view.surfaces[&PAGE].read.as_ref().unwrap();
        let nodes: Vec<u32> = read.display.iter().map(|drawing| drawing.node).collect();
        assert_eq!(nodes, drawn);
    }
}

#[test]
fn a_translated_leaf_without_a_layer_moves_with_the_page() {
    use exact_scene::{Item, Kind, Node, Paint, Producer, Side, Tables};
    let mut scene = Tables::default();
    for node in 1..=3 {
        scene.roots.push(node);
        scene.items.push(Item {
            node: Node::new(node, 1, Kind::Box as u32, 0, 5., 6., 8., 8.),
            children: vec![],
        });
        let paint = Paint {
            node,
            background_light: 0xff00_00ff,
            ..Default::default()
        };
        Paint::of_mut(&mut scene.sides).insert(node.into(), (paint, String::new()));
        let row = Transform {
            node,
            tx: 10.,
            ty: -3.,
            scale: 1.,
            scale_y: 1.,
            axis_z: 1.,
            angle: if node == 3 { 45. } else { 0. },
            ..Default::default()
        };
        Transform::of_mut(&mut scene.sides).insert(node.into(), (row, String::new()));
    }
    let mut producer = Producer::new(1, 1).unwrap();
    let mut view = View::open(CALayer::new()).unwrap();
    view.apply(&producer.next(scene.clone()).unwrap().unwrap())
        .unwrap();
    assert_eq!(view.apart(), [1, 2, 3]);
    // The host has room for one layer. It moves that box itself.
    view.part(1, Some([CALayer::new(), CALayer::new()]), true);
    let check = |view: &mut View, x| {
        let size = Size {
            width: 48,
            height: 32,
        };
        view.refresh(PAGE, size, 1., Scheme::Light, None, &crate::display::srgb());
        let (read, _) = view.surfaces[&PAGE].read.as_ref().unwrap();
        let rows = &read.display;
        assert_eq!(rows[0].unread, Some(APART));
        assert_eq!(rows[1].unread, None);
        assert_eq!(rows[1].rectangle, (x, 3., 8., 8.));
        assert_eq!(rows[2].unread, Some("a transform"));
    };
    check(&mut view, 15.);
    producer
        .acknowledge(&exact_scene::Acknowledgement {
            session: 1,
            generation: 1,
            revision: 1,
        })
        .unwrap();
    Transform::of_mut(&mut scene.sides)
        .get_mut(&2)
        .unwrap()
        .0
        .tx = 20.;
    view.apply(&producer.next(scene).unwrap().unwrap()).unwrap();
    check(&mut view, 25.);
}

fn translated_siblings() -> exact_scene::Tables {
    use exact_scene::{Item, Kind, Node, Paint, Side, Tables};
    let mut scene = Tables::default();
    scene.roots.push(1);
    for node in 1..=101 {
        let children = if node == 1 {
            (2..=101).collect()
        } else {
            vec![]
        };
        scene.items.push(Item {
            node: Node::new(node, 1, Kind::Box as u32, 0, 0., 0., 8., 8.),
            children,
        });
        if node > 1 {
            let row = Transform {
                node,
                tx: 10.,
                ty: 3.,
                scale: 1.,
                scale_y: 1.,
                axis_z: 1.,
                ..Default::default()
            };
            Transform::of_mut(&mut scene.sides).insert(node.into(), (row, String::new()));
            let paint = Paint {
                node,
                background_light: 0x2233_44ff,
                ..Default::default()
            };
            Paint::of_mut(&mut scene.sides).insert(node.into(), (paint, String::new()));
        }
    }
    scene
}

#[test]
fn a_dense_run_of_plain_leaves_shares_its_page() {
    use exact_scene::{Producer, Side, Tables};
    let scene = translated_siblings();
    let snapshot = |table: Tables| {
        let r = Producer::new(1, 1).unwrap().next(table).unwrap().unwrap();
        let mut snapshot = Snapshot::default();
        snapshot.apply(&r).unwrap();
        snapshot
    };
    let parts = |table| apart(&snapshot(table), &[]);
    assert!(parts(scene.clone()).is_empty());
    let mut small = scene.clone();
    Transform::of_mut(&mut small.sides).remove(&2);
    assert_eq!(parts(small).len(), 99);
    let mut animated = scene.clone();
    exit_on_second_box(&mut animated);
    assert_eq!(parts(animated).len(), 100);
    let mut faded = scene.clone();
    let effect = Effect {
        node: 2,
        opacity: 0.5,
        interactive: 1,
        disabled_styled: 0,
    };
    Effect::of_mut(&mut faded.sides).insert(2, (effect, String::new()));
    assert_eq!(parts(faded).len(), 100);
    let mut mixed_parent = scene.clone();
    mixed_parent.items[0].children.pop();
    mixed_parent.roots.push(101);
    assert_eq!(parts(mixed_parent).len(), 100);
    let mut interactive = scene.clone();
    interactive.items[1].node.flags |= flag::PRESSABLE;
    let interactive = snapshot(interactive);
    assert_eq!(apart(&interactive, &[]).len(), 100);
    assert_eq!(interactive.hit(4., 4., &|_| (0., 0.)), Some(2));
    let mut mixed_siblings = scene.clone();
    let mut button = mixed_siblings.items[1].clone();
    button.node.node = 102;
    button.node.flags = flag::PRESSABLE;
    mixed_siblings.items.push(button);
    mixed_siblings.items[0].children.push(102);
    assert_eq!(parts(mixed_siblings).len(), 100);
    let mut mixed = scene.clone();
    Transform::of_mut(&mut mixed.sides)
        .get_mut(&2)
        .unwrap()
        .0
        .angle = 10.;
    assert_eq!(parts(mixed).len(), 100);
    let mut label = scene.clone();
    exact_scene::Label::of_mut(&mut label.sides).insert(
        2,
        (
            exact_scene::Label {
                node: 2,
                ..Default::default()
            },
            "Badge".into(),
        ),
    );
    let label = snapshot(label);
    assert_eq!(apart(&label, &[]).len(), 100);
    assert_eq!(label.name(2).as_deref(), Some("Badge"));
}

#[test]
fn changing_the_layer_count_preserves_overlap_and_clipping() {
    use exact_scene::{Acknowledgement, Paint, PaintOrder, Producer, Side};
    let mut scene = translated_siblings();
    let clip = ClipRect {
        node: 1,
        x: 0.,
        y: 0.,
        width: 16.,
        height: 8.,
    };
    ClipRect::of_mut(&mut scene.sides).insert(1, (clip, String::new()));
    let order = PaintOrder {
        node: 2,
        rank: 1,
        ..Default::default()
    };
    PaintOrder::of_mut(&mut scene.sides).insert(2, (order, String::new()));
    let mut producer = Producer::new(1, 1).unwrap();
    let mut view = View::open(CALayer::new()).unwrap();
    let last = Transform::of_mut(&mut scene.sides).remove(&101).unwrap();
    for (i, shared) in [false, true, true, false].into_iter().enumerate() {
        if shared {
            Transform::of_mut(&mut scene.sides).insert(101, last.clone());
        } else {
            Transform::of_mut(&mut scene.sides).remove(&101);
        }
        let x = 10. + i as f32;
        Transform::of_mut(&mut scene.sides)
            .get_mut(&2)
            .unwrap()
            .0
            .tx = x;
        let ink = 0xee00_0080 + (i as u32) * 256;
        Paint::of_mut(&mut scene.sides)
            .get_mut(&2)
            .unwrap()
            .0
            .background_light = ink;
        view.apply(&producer.next(scene.clone()).unwrap().unwrap())
            .unwrap();
        assert_eq!(view.apart().len(), if shared { 0 } else { 99 });
        assert_eq!(view.scene.hit(12., 4., &|_| (0., 0.)), None);
        // Give the top box its own layer only when requested by the renderer.
        let layers = (!shared).then(|| [CALayer::new(), CALayer::new()]);
        view.part(2, layers, !shared);
        view.refresh(
            PAGE,
            Size {
                width: 32,
                height: 32,
            },
            1.,
            Scheme::Light,
            None,
            &crate::display::srgb(),
        );
        let (read, _) = view.surfaces[&PAGE].read.as_ref().unwrap();
        let top = read.display.last().unwrap();
        assert_eq!(top.node, 2);
        if shared {
            assert_eq!(top.unread, None);
            assert_eq!(top.rectangle, (x, 3., 8., 8.));
            assert_eq!(top.paint.unwrap().background_light, ink);
            assert_eq!(top.within, Some(1));
            assert_eq!(read.clippers[0].clip, (0., 0., 16., 8.));
        } else {
            assert_eq!(top.unread, Some(APART));
        }
        producer
            .acknowledge(&Acknowledgement {
                session: 1,
                generation: 1,
                revision: i as u64 + 1,
            })
            .unwrap();
    }
}
