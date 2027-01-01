//! `-exact-view-that-fits`: boxes that choose inside one another, and changes that reach only the
//! natural width of a version.
use super::*;
use exact_core::layout_seam::{enable_layout_env, LayoutEnv, OwnerBlock};
use exact_core_layout::{
    driver_all_with_inline,
    math::{eval_table, MathOp, MathTable, ViewportAxis},
    templates::{self, Breadth, Track},
    with_math,
};
use exact_layout::{
    DeterministicShaper, FontId, FontMetrics, FontStyle, Lang, Segmentation, ShapeRequest,
    ShapedRun, Shaper, ShaperCapabilities,
};
use std::collections::BTreeMap;

const CHOOSES: (StylePropId, StyleValue) = (StylePropId::VIEW_THAT_FITS, StyleValue::Keyword(1));

type Declared = (StylePropId, StyleValue);

fn width(units: i32) -> (StylePropId, StyleValue) {
    (StylePropId::WIDTH, px(units))
}

fn height(units: i32) -> (StylePropId, StyleValue) {
    (StylePropId::HEIGHT, px(units))
}

fn window(units: i32) -> Constraints {
    Constraints::new(units * 64, 400 * 64)
}

/// A page that is a box with one version of `kind` and an empty last one, 5 high. The root and
/// the versions.
fn page(
    mut s: CoreSession,
    wide: i32,
    kind: LayoutKind,
    text: &str,
    style: &[(StylePropId, StyleValue)],
) -> (CoreSession, [SlotId; 3]) {
    let ids = s.turn(|t| {
        let root = t.layout_node("", None, LayoutKind::Container, window(wide), site(&[]))?;
        let mut add = |parent, kind, text, style: &[_]| {
            t.layout_node(text, Some(parent), kind, NONE, site(style))
        };
        let chooses = add(root, LayoutKind::Container, "", &[CHOOSES])?;
        let first = add(chooses, kind, text, style)?;
        let last = add(chooses, LayoutKind::Container, "", &[height(5)])?;
        if kind == LayoutKind::Svg {
            t.set_svg_view_box(first, Some((20., 10.)))?;
        }
        Ok([root, first, last])
    });
    (s, ids.unwrap())
}

/// Half the window's width, the left and the top inset at the box's own place, and
/// `max(50%, 60px)`, and the right inset.
const HALF: StyleValue = StyleValue::Math(1);
const INSET: StyleValue = StyleValue::Math(2);
const TOP: StyleValue = StyleValue::Math(3);
const HALF_OR_60: StyleValue = StyleValue::Math(4);
const RIGHT: StyleValue = StyleValue::Math(5);
const TABLE: MathTable = MathTable {
    roots: &[0, 1, 2, 5, 6],
    ops: &[
        MathOp::Viewport(ViewportAxis::Width, 50.),
        MathOp::LocalInset(3),
        MathOp::LocalInset(0),
        MathOp::Percent(50.),
        MathOp::Points(60.),
        MathOp::Max(3, 2),
        MathOp::LocalInset(1),
    ],
};

/// A letter is 8 wide.
fn session_with_math() -> CoreSession {
    let mut s = CoreSession::new(1);
    let shaper = Letters(Default::default(), Rc::new(Cell::new(8.)));
    let driver = driver_all_with_inline(Rc::new(RefCell::new(shaper)));
    let driver = with_math(driver, |id, env, signed, intern| {
        eval_table(&TABLE, id, env, signed, intern)
    });
    s.set_layout_driver(Some(driver.unwrap()));
    s
}

/// Whether the first and the last version have a box.
fn shown(s: &CoreSession, ids: [SlotId; 3]) -> [bool; 2] {
    [ids[1], ids[2]].map(|id| rect(s, id).height != 0)
}

const FIRST: [bool; 2] = [true, false];
const LAST: [bool; 2] = [false, true];

#[test]
fn a_box_with_a_width_of_its_own_chooses_inside_a_version() {
    // Such a version is as wide at its natural width as when it is shown.
    let mut s = session();
    let [outer, wide, fits, last, below] = s
        .turn(|t| {
            let root = t.layout_node("", None, LayoutKind::Container, window(200), site(&[]))?;
            let mut add = |parent, style: &[_]| {
                t.layout_node("", Some(parent), LayoutKind::Container, NONE, site(style))
            };
            let outer = add(root, &[CHOOSES])?;
            let inner = add(outer, &[CHOOSES, width(100)])?;
            let wide = add(inner, &[width(160), height(10)])?;
            let fits = add(inner, &[width(80), height(10)])?;
            let last = add(inner, &[height(10)])?;
            Ok([outer, wide, fits, last, add(root, &[height(10)])?])
        })
        .unwrap();
    assert_eq!([wide, last].map(|id| rect(&s, id)), [in_px(0, 0, 0, 0); 2]);
    assert_eq!(rect(&s, fits), in_px(0, 0, 80, 10));
    assert_eq!(rect(&s, outer), in_px(0, 0, 200, 10));
    assert_eq!(rect(&s, below), in_px(0, 10, 200, 10));
}

#[test]
fn a_hidden_version_with_a_viewport_length_comes_back() {
    for property in [
        StylePropId::WIDTH,
        StylePropId::MIN_WIDTH,
        StylePropId::PAD_LEFT,
        StylePropId::MARGIN_LEFT,
    ] {
        let style = [height(10), (property, HALF)];
        let (mut s, ids) = page(session_with_math(), 300, LayoutKind::Container, "", &style);
        // The box stays 200 wide.
        let resize = |s: &mut CoreSession, wide| {
            s.turn(|t| {
                t.set_layout_style(ids[0], site(&[width(200)]))?;
                t.constrain_root(ids[0], window(wide))
            })
            .unwrap()
        };
        resize(&mut s, 300);
        assert_eq!(shown(&s, ids), FIRST, "{property:?}");
        resize(&mut s, 600);
        assert_eq!(shown(&s, ids), LAST, "{property:?}");
        resize(&mut s, 300);
        assert_eq!(shown(&s, ids), FIRST, "{property:?}");
    }
}

/// A tree of blocks in a window 150 wide, in which 1 is an `auto 1fr` template. Each box names the
/// place of its parent.
fn blocks(
    boxes: &[(usize, LayoutKind, &[(StylePropId, StyleValue)])],
) -> (CoreSession, Vec<SlotId>) {
    let mut s = CoreSession::new(1);
    let columns = [Breadth::Auto, Breadth::Fr(1.)].map(Track::Size);
    let tracks = BTreeMap::from([(1, columns.into())]);
    let driver = templates::install(driver_all_without_inline(), tracks);
    s.set_layout_driver(Some(driver.unwrap()));
    let ids = s.turn(|t| {
        let mut ids =
            vec![t.layout_node("", None, LayoutKind::Container, window(150), site(&[]))?];
        for &(parent, kind, style) in boxes {
            ids.push(t.layout_node("", Some(ids[parent]), kind, NONE, site(style))?);
        }
        Ok(ids)
    });
    (s, ids.unwrap())
}

#[test]
fn a_hidden_version_inside_a_hidden_one_is_measured_again() {
    let (mut s, ids) = blocks(&[
        (0, LayoutKind::Container, &[CHOOSES]),
        (1, LayoutKind::Container, &[CHOOSES]),
        (2, LayoutKind::Container, &[width(100), height(10)]),
        (2, LayoutKind::Container, &[height(6)]),
        (1, LayoutKind::Container, &[height(5)]),
    ]);
    let seen = |s: &CoreSession| [3, 4, 5].map(|i| rect(s, ids[i]).height / 64);
    assert_eq!(seen(&s), [10, 0, 0]);
    s.turn(|t| t.constrain_root(ids[0], window(90))).unwrap();
    assert_eq!(seen(&s), [0, 0, 5]);
    s.turn(|t| t.set_layout_style(ids[3], site(&[width(80), height(10)])))
        .unwrap();
    assert_eq!(seen(&s), [10, 0, 0]);
}

#[test]
fn a_dialog_in_a_hidden_version_chooses() {
    // Its versions do not wait for the ones around it, whose widths do not hold it.
    let (s, ids) = blocks(&[
        (0, LayoutKind::Container, &[CHOOSES]),
        (1, LayoutKind::Container, &[width(40), height(10)]),
        (1, LayoutKind::Container, &[]),
        (1, LayoutKind::Container, &[]),
        (3, LayoutKind::Container, &[CHOOSES]),
        (5, LayoutKind::Container, &[]),
        (6, LayoutKind::Dialog, &[CHOOSES]),
        (7, LayoutKind::Container, &[height(10)]),
    ]);
    assert_eq!(rect(&s, ids[2]), in_px(0, 0, 40, 10));
    assert_eq!(rect(&s, ids[8]).width, rect(&s, ids[7]).width);
}

/// The first version is tall, so the square beside its box leaves it too little room, and enough
/// again beside the second one. A choice goes only forward, also with a hidden box that waits.
#[test]
fn a_box_that_waits_in_a_hidden_version_lets_the_others_settle() {
    let square = (
        StylePropId::ASPECT_RATIO,
        StyleValue::Ratio([1f32.to_bits(); 2]),
    );
    let columns = (StylePropId::GRID_COLUMNS, StyleValue::GridTracks(1));
    for waits in [false, true] {
        let inner: &[_] = if waits { &[CHOOSES] } else { &[] };
        let (s, ids) = blocks(&[
            (0, LayoutKind::Container, &[CHOOSES]),
            (1, LayoutKind::Container, &[width(40), height(10)]),
            (1, LayoutKind::Container, inner),
            (1, LayoutKind::Container, &[]),
            (3, LayoutKind::Container, &[width(20), height(10)]),
            (3, LayoutKind::Container, &[width(5), height(10)]),
            (0, LayoutKind::Container, &[GRID, columns]),
            (7, LayoutKind::Container, &[square]),
            (7, LayoutKind::Container, &[CHOOSES]),
            (9, LayoutKind::Container, &[width(100), height(60)]),
            (9, LayoutKind::Container, &[width(50), height(10)]),
            (9, LayoutKind::Container, &[width(10), height(10)]),
        ]);
        let heights = [10, 11, 12].map(|i| rect(&s, ids[i]).height / 64);
        assert_eq!(heights, [0, 10, 0], "waits: {waits}");
    }
}

/// The deterministic shaper with every letter as wide as the cell says.
struct Letters(DeterministicShaper, Rc<Cell<f32>>);

impl Shaper for Letters {
    fn shape(&mut self, request: &ShapeRequest<'_>) -> ShapedRun {
        let mut run = self.0.shape(request);
        for glyph in &mut run.glyphs {
            glyph.advance = self.1.get();
        }
        run
    }
    fn metrics(&mut self, font: FontId) -> FontMetrics {
        self.0.metrics(font)
    }
    fn fallback(
        &mut self,
        text: &str,
        style: &FontStyle,
        lang: Lang,
    ) -> Vec<(std::ops::Range<usize>, FontId)> {
        self.0.fallback(text, style, lang)
    }
    fn word_boundaries(&mut self, text: &str, lang: Lang) -> Option<Segmentation> {
        self.0.word_boundaries(text, lang)
    }
    fn capabilities(&self) -> ShaperCapabilities {
        self.0.capabilities()
    }
}

#[test]
fn new_letters_choose_again() {
    let advance = Rc::new(Cell::new(8.));
    let shaper = Letters(Default::default(), advance.clone());
    let mut s = CoreSession::new(1);
    let driver = driver_all_with_inline(Rc::new(RefCell::new(shaper)));
    s.set_layout_driver(Some(driver));
    let (mut s, ids) = page(s, 100, LayoutKind::Text, "ten labels", &[]);
    assert_eq!(shown(&s, ids), FIRST);
    for (revision, letter, version) in [(1, 12., LAST), (2, 8., FIRST)] {
        advance.set(letter);
        s.set_layout_env_revision(revision);
        assert_eq!(shown(&s, ids), version, "letters {letter} wide");
    }
}

#[test]
fn an_image_with_only_a_ratio_adds_no_width_to_a_version() {
    let at = |wide, style: &[_]| page(session(), wide, LayoutKind::Svg, "", style);
    let smallest = StyleValue::Keyword(1);
    for style in [&[][..], &[(StylePropId::WIDTH, smallest)]] {
        let (mut s, ids) = at(200, style);
        for wide in [150, 200, 90] {
            s.turn(|t| t.constrain_root(ids[0], window(wide))).unwrap();
            assert_eq!(rect(&s, ids[1]), in_px(0, 0, wide, wide / 2));
            assert_eq!(shown(&s, ids), FIRST);
        }
    }
    // A height gives it a width of 40.
    for (wide, version) in [(50, FIRST), (30, LAST)] {
        let (s, ids) = at(wide, &[height(20)]);
        assert_eq!(shown(&s, ids), version);
    }
    // Its minimum and its padding count.
    for property in [StylePropId::MIN_WIDTH, StylePropId::PAD_LEFT] {
        let (s, ids) = at(200, &[(property, px(120))]);
        assert_eq!(shown(&s, ids), FIRST);
        let (s, ids) = at(100, &[(property, px(120))]);
        assert_eq!(shown(&s, ids), LAST);
    }
}

/// An inset at a box's own place is known only after a layout.
#[test]
fn a_version_is_measured_with_its_own_inset() {
    for (wide, version) in [(140, FIRST), (170, LAST)] {
        let s = session_with_inset();
        let content_box = (StylePropId::BOX_SIZING, StyleValue::Keyword(0));
        let inset = (StylePropId::PAD_LEFT, INSET);
        let style = [height(10), width(wide), content_box, inset];
        let (s, ids) = page(s, 200, LayoutKind::Container, "", &style);
        assert_eq!(shown(&s, ids), version, "{wide} wide");
    }
}

/// The document's root asked for the box while it was absolute. As a dialog it has a root of its
/// own, which has no records yet when the letters come.
#[test]
fn a_box_that_has_just_become_a_dialog_chooses_for_new_letters() {
    let advance = Rc::new(Cell::new(8.));
    let shaper = Letters(Default::default(), advance.clone());
    let mut s = CoreSession::new(1);
    let driver = driver_all_with_inline(Rc::new(RefCell::new(shaper)));
    s.set_layout_driver(Some(driver));
    let absolute = (StylePropId::POSITION, StyleValue::Keyword(2));
    let ids = s.turn(|t| {
        let mut add = |parent: Option<SlotId>, kind, text, style: &[_]| {
            let space = parent.map_or(window(100), |_| NONE);
            t.layout_node(text, parent, kind, space, site(style))
        };
        let root = add(None, LayoutKind::Container, "", &[])?;
        let chooses = add(
            Some(root),
            LayoutKind::Container,
            "",
            &[width(100), absolute, CHOOSES],
        )?;
        let first = add(Some(chooses), LayoutKind::Text, "ten labels", &[])?;
        let last = add(Some(chooses), LayoutKind::Container, "", &[height(5)])?;
        Ok([chooses, first, last])
    });
    let ids = ids.unwrap();
    assert_eq!(shown(&s, ids), FIRST);
    s.turn(|t| t.dialog_block(ids[0], true)).unwrap();
    for (revision, letter, version) in [(1, 12., LAST), (2, 8., FIRST)] {
        advance.set(letter);
        s.set_layout_env_revision(revision);
        assert_eq!(shown(&s, ids), version, "letters {letter} wide");
    }
}

/// A window 200 wide with a safe area of 50 at its left and its top.
fn session_with_inset() -> CoreSession {
    let mut s = session_with_math();
    let env = LayoutEnv {
        safe_area: [50., 0., 0., 50.],
        viewport: [200., 400.],
        ..Default::default()
    };
    enable_layout_env(&mut s, env);
    s
}

/// A sidebar takes the place of the safe area, so the content keeps its room of 150. With the
/// padding from before it opened, the first version seems too wide.
#[test]
fn a_sidebar_in_the_safe_area_keeps_the_first_version() {
    let mut s = session_with_inset();
    let bar = |units| {
        let shrink = (StylePropId::SHRINK, StyleValue::Factor(0f32.to_bits()));
        site(&[width(units), height(5), shrink])
    };
    let row = (StylePropId::DISPLAY, StyleValue::Display(Display::Flex));
    let grow = (StylePropId::FLEX_GROW, StyleValue::Factor(1f32.to_bits()));
    let ids = s.turn(|t| {
        let root = t.layout_node("", None, LayoutKind::Container, window(200), site(&[row]))?;
        let mut add =
            |parent, style| t.layout_node("", Some(parent), LayoutKind::Container, NONE, style);
        let side = add(root, bar(0))?;
        let inset = (StylePropId::PAD_LEFT, INSET);
        let min = (StylePropId::MIN_WIDTH, px(0));
        let main = add(root, site(&[grow, min, inset]))?;
        let chooses = add(main, site(&[CHOOSES]))?;
        let first = add(chooses, site(&[width(140), height(10)]))?;
        Ok([side, first, add(chooses, site(&[height(5)]))?])
    });
    let ids = ids.unwrap();
    assert_eq!(shown(&s, ids), FIRST);
    for (wide, version) in [(40, FIRST), (70, LAST), (50, FIRST)] {
        s.turn(|t| t.set_layout_style(ids[0], bar(wide))).unwrap();
        assert_eq!(shown(&s, ids), version, "sidebar {wide} wide");
    }
}

/// The first inset, around the box, its own or in its version, moves the others out of the safe
/// area. So only one of them takes room, and 150 is left for the contents.
#[test]
fn only_the_outermost_inset_counts_for_a_version() {
    let inset = (StylePropId::PAD_LEFT, INSET);
    for outer in 0..3 {
        for (wide, version) in [(150, FIRST), (151, LAST)] {
            let mut s = session_with_inset();
            let ids = s.turn(|t| {
                let root =
                    t.layout_node("", None, LayoutKind::Container, window(200), site(&[]))?;
                let mut add = |parent, style: &[_]| {
                    t.layout_node("", Some(parent), LayoutKind::Container, NONE, site(style))
                };
                let own = [CHOOSES, inset];
                let around = add(root, &own[1..][..usize::from(outer == 0)])?;
                let chooses = add(around, &own[..=usize::from(outer == 1)])?;
                let first = add(chooses, &[inset])?;
                let inside = add(first, &[inset])?;
                add(inside, &[width(wide), height(10)])?;
                Ok([root, first, add(chooses, &[height(5)])?])
            });
            let shown = shown(&s, ids.unwrap());
            assert_eq!(shown, version, "{wide} wide, outermost {outer}");
        }
    }
}

/// The page starts to keep its content out of the safe area. The hidden version then needs no inset
/// and fits, though its inset was measured where it does not.
#[test]
fn a_hidden_version_measures_its_inset_where_the_box_is_now() {
    let mut s = session_with_inset();
    let inset = (StylePropId::PAD_LEFT, INSET);
    let ids = s.turn(|t| {
        let root = t.layout_node("", None, LayoutKind::Container, window(200), site(&[]))?;
        let mut add = |parent, style: &[_]| {
            t.layout_node("", Some(parent), LayoutKind::Container, NONE, site(style))
        };
        let chooses = add(root, &[CHOOSES, width(100)])?;
        let first = add(chooses, &[inset])?;
        add(first, &[width(60), height(10)])?;
        Ok(([root, first, add(chooses, &[height(5)])?], root))
    });
    let (ids, root) = ids.unwrap();
    assert_eq!(shown(&s, ids), LAST);
    for (style, version) in [(&[inset][..], FIRST), (&[], LAST)] {
        s.turn(|t| t.set_layout_style(root, site(style))).unwrap();
        assert_eq!(shown(&s, ids), version);
    }
}

/// The first version gets the padding that its row had for the safe area. That moves the row out of
/// it, so the version needs 150 of the 180 as before, and not 200.
#[test]
fn a_new_inset_around_another_takes_its_place() {
    let mut s = session_with_inset();
    let inset = (StylePropId::PAD_LEFT, INSET);
    let ids = s.turn(|t| {
        let root = t.layout_node("", None, LayoutKind::Container, window(200), site(&[]))?;
        let mut add = |parent, style: &[_]| {
            t.layout_node("", Some(parent), LayoutKind::Container, NONE, site(style))
        };
        let chooses = add(root, &[CHOOSES, width(180)])?;
        let first = add(chooses, &[])?;
        let row = add(first, &[inset])?;
        add(row, &[width(100), height(10)])?;
        Ok([root, first, add(chooses, &[height(5)])?])
    });
    let ids = ids.unwrap();
    assert_eq!(shown(&s, ids), FIRST);
    s.turn(|t| t.set_layout_style(ids[1], site(&[inset])))
        .unwrap();
    assert_eq!(shown(&s, ids), FIRST);
}

/// A bar beside the page comes and goes. Only the hidden version reads its width, so no box moves.
#[test]
fn a_hidden_version_follows_the_band_of_its_owner() {
    let mut s = session_with_math();
    let ids = s.turn(|t| {
        let root = t.layout_node("", None, LayoutKind::Container, window(200), site(&[]))?;
        let mut add = |parent, style: &[_]| {
            t.layout_node("", Some(parent), LayoutKind::Container, NONE, site(style))
        };
        let chooses = add(root, &[CHOOSES, width(100)])?;
        let first = add(chooses, &[(StylePropId::PAD_LEFT, INSET)])?;
        add(first, &[width(60), height(10)])?;
        Ok([root, first, add(chooses, &[height(5)])?])
    });
    let ids = ids.unwrap();
    for (left, version) in [(0, FIRST), (50, LAST), (0, FIRST)] {
        let owner = OwnerBlock {
            size: window(200),
            band: [0, 0, 0, left * 64],
            cover: true,
            ..Default::default()
        };
        s.turn(|t| t.set_owner(ids[0], Some(owner), None)).unwrap();
        assert_eq!(shown(&s, ids), version, "a bar {left} wide");
    }
}

/// The margin of the box below moves it out of the inset that it reads, so the page comes to the
/// limit of rounds and starts again without insets. The hidden version then gets a narrower one.
#[test]
fn a_hidden_version_is_measured_again_when_the_page_starts_again() {
    let mut s = session_with_math();
    let bar = |left: i32| OwnerBlock {
        size: window(200),
        band: [0, 0, 0, left * 64],
        cover: true,
        ..Default::default()
    };
    let ids = s.turn(|t| {
        let root = t.layout_node("", None, LayoutKind::Container, window(200), site(&[]))?;
        t.set_owner(root, Some(bar(60)), None)?;
        let mut add = |parent, style: &[_]| {
            t.layout_node("", Some(parent), LayoutKind::Container, NONE, site(style))
        };
        let chooses = add(root, &[CHOOSES, width(160)])?;
        let first = add(chooses, &[(StylePropId::PAD_LEFT, INSET)])?;
        add(first, &[width(125), height(10)])?;
        let last = add(chooses, &[height(5)])?;
        add(root, &[(StylePropId::MARGIN_LEFT, INSET)])?;
        Ok([root, first, last])
    });
    let ids = ids.unwrap();
    for (left, version) in [(50, LAST), (0, FIRST)] {
        s.turn(|t| t.set_owner(ids[0], Some(bar(left)), None))
            .unwrap();
        assert_eq!(shown(&s, ids), version, "a bar {left} wide");
    }
}

/// The width of the box follows its first version, which is measured without its inset and then with
/// it. That moves the end of the box each time, and the page must settle all the same.
#[test]
fn a_box_as_wide_as_its_first_version_settles() {
    let work = |of_its_own: &[_]| {
        let mut s = session_with_inset();
        let ids = s.turn(|t| {
            let root = t.layout_node("", None, LayoutKind::Container, window(120), site(&[]))?;
            let mut add = |parent, style: &[_]| {
                t.layout_node("", Some(parent), LayoutKind::Container, NONE, site(style))
            };
            let flex = (StylePropId::DISPLAY, StyleValue::Display(Display::Flex));
            let row = add(root, &[flex])?;
            let chooses = add(row, &[&[CHOOSES], of_its_own].concat())?;
            let first = add(chooses, &[(StylePropId::PAD_LEFT, INSET)])?;
            add(first, &[width(91), height(10)])?;
            Ok([root, first, add(chooses, &[height(5)])?])
        });
        let ids = ids.unwrap();
        assert_eq!(shown(&s, ids), LAST);
        let new = s.layout_counters().solver_work;
        s.turn(|t| t.constrain_root(ids[0], window(119))).unwrap();
        assert_eq!(shown(&s, ids), LAST);
        [new, s.layout_counters().solver_work]
    };
    // Three layouts instead of one, and not as many as the limit allows.
    for (follows, fixed) in work(&[]).into_iter().zip(work(&[width(120)])) {
        assert!(follows <= 3 * fixed, "{follows} against {fixed}");
    }
}

/// The work of a new page and of a resize to `wide`. In a row that centers it, a box with the style
/// `title` has a first version with an inset, which holds a box of `content` and one 60 wide.
fn work_in_the_middle(wide: i32, title: &[Declared], content: &[Declared]) -> [usize; 2] {
    let mut s = session_with_inset();
    let ids = s.turn(|t| {
        let root = t.layout_node("", None, LayoutKind::Container, window(wide), site(&[]))?;
        let mut add = |parent, style: &[_]| {
            t.layout_node("", Some(parent), LayoutKind::Container, NONE, site(style))
        };
        let center = (StylePropId::JUSTIFY, StyleValue::Keyword(3));
        let flex = (StylePropId::DISPLAY, StyleValue::Display(Display::Flex));
        let row = add(root, &[flex, center])?;
        let chooses = add(row, title)?;
        let first = add(chooses, &[(StylePropId::PAD_LEFT, INSET)])?;
        add(first, content)?;
        add(first, &[width(60), height(10)])?;
        Ok([root, first, add(chooses, &[height(5)])?])
    });
    let root = ids.unwrap()[0];
    let new = s.layout_counters().solver_work;
    s.turn(|t| t.constrain_root(root, window(wide + 10)))
        .unwrap();
    s.turn(|t| t.constrain_root(root, window(wide))).unwrap();
    [new, s.layout_counters().solver_work].map(|work| work as usize)
}

/// The box moves by half of its padding, which grows in steps of 15, 7.5, 3.75 and so on, to 30.
#[test]
fn a_box_in_the_middle_settles_in_a_few_layouts() {
    for title in [&[][..], &[CHOOSES]] {
        let [once, _] = work_in_the_middle(300, title, &[height(10)]);
        for work in work_in_the_middle(130, title, &[height(10)]) {
            assert!(work <= 6 * once, "{work} against {once} without an inset");
        }
    }
}

/// The inset of the content changes the steps of the one around it, until both are at their end.
/// Taking an end from such steps would only add a layout.
#[test]
fn insets_that_change_each_other_settle_without_another_layout() {
    let content = [height(10), width(60), (StylePropId::PAD_LEFT, INSET)];
    let [once, _] = work_in_the_middle(300, &[], &content);
    let [work, _] = work_in_the_middle(80, &[], &content);
    assert!(work <= 5 * once, "{work} against {once} without an inset");
}

/// The margin moves the box out of its inset, and without the inset it is back. The same two rounds
/// follow each other until the limit, so they are laid out once.
#[test]
fn a_box_that_goes_to_and_fro_settles_in_a_few_layouts() {
    let works = |safe: i32| {
        let mut s = session_with_inset();
        let mut env = LayoutEnv {
            safe_area: [0., 0., 0., safe as f32],
            viewport: [200., 400.],
            ..Default::default()
        };
        s.turn(|t| t.set_layout_env(env)).unwrap();
        let ids = s.turn(|t| {
            let root = t.layout_node("", None, LayoutKind::Container, window(200), site(&[]))?;
            let margin = [(StylePropId::MARGIN_LEFT, INSET), height(10)];
            let id = t.layout_node("", Some(root), LayoutKind::Container, NONE, site(&margin))?;
            Ok([root, id])
        });
        let [root, id] = ids.unwrap();
        let new = s.layout_counters().solver_work;
        env.viewport[0] = 210.;
        s.turn(|t| {
            t.set_layout_env(env)?;
            t.constrain_root(root, window(210))
        })
        .unwrap();
        assert_eq!(rect(&s, id).x, safe * 64);
        [new, s.layout_counters().solver_work]
    };
    let ([new_once, kept_once], [new, kept]) = (works(0), works(50));
    assert!(new <= 6 * new_once && kept <= 11 * kept_once);
}

/// The first version grows to its inset, is too wide with it, is hidden and measured without it, and
/// grows again. That ends when it is as wide as before. A kept page begins with the hidden version and
/// a new one without insets, so an end must be found as early in both.
#[test]
fn a_version_that_grows_too_wide_settles_in_a_kept_page_too() {
    let mut s = session_with_inset();
    let ids = s.turn(|t| {
        let root = t.layout_node("", None, LayoutKind::Container, window(240), site(&[]))?;
        let mut add = |parent, style: &[_]| {
            t.layout_node("", Some(parent), LayoutKind::Container, NONE, site(style))
        };
        let center = (StylePropId::JUSTIFY, StyleValue::Keyword(3));
        let flex = (StylePropId::DISPLAY, StyleValue::Display(Display::Flex));
        let row = add(root, &[flex, center])?;
        let chooses = add(row, &[CHOOSES])?;
        let first = add(chooses, &[(StylePropId::PAD_LEFT, INSET)])?;
        add(first, &[width(150), height(10)])?;
        let ids = [root, first, add(chooses, &[height(10)])?];
        add(
            row,
            &[width(44), (StylePropId::MIN_WIDTH, px(44)), height(10)],
        )?;
        Ok(ids)
    });
    let ids = ids.unwrap();
    assert_eq!(shown(&s, ids), LAST);
    let new = s.layout_counters().solver_work;
    s.turn(|t| {
        t.set_layout_env(LayoutEnv {
            safe_area: [50., 20., 0., 50.],
            viewport: [200., 400.],
            ..Default::default()
        })
    })
    .unwrap();
    assert_eq!(shown(&s, ids), LAST);
    let kept = s.layout_counters().solver_work;
    assert!(kept <= new, "{kept} against {new} for a new page");
}

/// The row runs from the right, so the padding of the first version takes the box further into the
/// safe area, by 8 in each round. It is too wide only in the last round but one before the limit.
#[test]
fn a_version_that_seems_to_fit_until_shortly_before_the_limit_is_hidden() {
    let mut s = session_with_inset();
    let ids = s.turn(|t| {
        let root = t.layout_node("", None, LayoutKind::Container, window(80), site(&[]))?;
        let mut add = |parent, style: &[_]| {
            t.layout_node("", Some(parent), LayoutKind::Container, NONE, site(style))
        };
        let rtl = StyleValue::Direction(Direction::Rtl);
        let flex = (StylePropId::DISPLAY, StyleValue::Display(Display::Flex));
        let row = add(root, &[flex, (StylePropId::DIRECTION, rtl)])?;
        let chooses = add(row, &[CHOOSES])?;
        let first = add(chooses, &[(StylePropId::PAD_LEFT, INSET)])?;
        add(first, &[width(38), height(10)])?;
        Ok([root, first, add(chooses, &[height(5)])?])
    });
    assert_eq!(shown(&s, ids.unwrap()), LAST);
}

/// The box above is as high as the top inset, which moves this one below the safe area. The first
/// version is as wide as its own top inset, 50 at first and then nothing.
#[test]
fn a_version_is_measured_again_each_time_its_box_moves() {
    let mut s = session_with_inset();
    let ids = s.turn(|t| {
        let root = t.layout_node("", None, LayoutKind::Container, window(200), site(&[]))?;
        let mut add = |parent, style: &[_]| {
            t.layout_node("", Some(parent), LayoutKind::Container, NONE, site(style))
        };
        add(root, &[(StylePropId::HEIGHT, TOP)])?;
        let chooses = add(root, &[CHOOSES, width(40)])?;
        let first = add(chooses, &[(StylePropId::WIDTH, TOP), height(10)])?;
        Ok([root, first, add(chooses, &[height(5)])?])
    });
    assert_eq!(shown(&s, ids.unwrap()), FIRST);
}

/// The row is as high as its own place leaves of the inset, and so is the box in it, so the two
/// take several rounds to settle. The first version is narrow enough all the while.
#[test]
fn a_box_can_still_choose_after_insets_that_settle_slowly() {
    let mut s = session_with_inset();
    let ids = s.turn(|t| {
        let root = t.layout_node(
            "",
            None,
            LayoutKind::Container,
            window(200),
            site(&[CHOOSES]),
        )?;
        let mut add =
            |parent, kind, style: &[_]| t.layout_node("", Some(parent), kind, NONE, site(style));
        let first = add(root, LayoutKind::Table, &[])?;
        let row = add(first, LayoutKind::TableRow, &[])?;
        let high = (StylePropId::HEIGHT, TOP);
        let cell = add(row, LayoutKind::TableCell, &[high])?;
        add(cell, LayoutKind::Scroll, &[(StylePropId::WIDTH, TOP), high])?;
        Ok([root, first, add(root, LayoutKind::Table, &[])?])
    });
    assert_eq!(shown(&s, ids.unwrap()), FIRST);
}

/// A page with a box on the bottom edge of the window, as wide as its top inset. Its first version
/// has this style and a box of this width and height in it, the last one is `high`.
fn on_the_bottom_edge(
    units: i32,
    style: &[(StylePropId, StyleValue)],
    [wide, low, high]: [i32; 3],
) -> (CoreSession, [SlotId; 3]) {
    let mut s = session_with_inset();
    let ids = s.turn(|t| {
        let window = Constraints::new(200 * 64, units * 64);
        let page = t.layout_node("", None, LayoutKind::Container, window, root(units))?;
        let mut add = |parent, style: &[_]| {
            t.layout_node("", Some(parent), LayoutKind::Container, NONE, site(style))
        };
        let absolute = (StylePropId::POSITION, StyleValue::Keyword(2));
        let bottom = (StylePropId::BOTTOM, px(0));
        let around = add(page, &[absolute, bottom, (StylePropId::WIDTH, TOP)])?;
        let chooses = add(around, &[CHOOSES])?;
        let first = add(chooses, style)?;
        add(first, &[width(wide), height(low)])?;
        Ok([page, first, add(chooses, &[height(high)])?])
    });
    (s, ids.unwrap())
}

fn root(units: i32) -> StyleSite {
    let relative = (StylePropId::POSITION, StyleValue::Keyword(1));
    site(&[height(units), relative])
}

fn resize_height(s: &mut CoreSession, page: SlotId, units: i32) {
    s.turn(|t| {
        t.set_layout_style(page, root(units))?;
        t.constrain_root(page, Constraints::new(200 * 64, units * 64))
    })
    .unwrap();
}

/// Below the safe area the box is too narrow for its first version, and the last one is so high that
/// it reaches into the safe area, where the first one fits. So neither can stay.
#[test]
fn a_version_that_changes_the_inset_it_needs_comes_to_rest() {
    let (mut s, ids) = on_the_bottom_edge(60, &[], [30, 5, 55]);
    let fresh = shown(&s, ids);
    assert!(fresh == FIRST || fresh == LAST);
    let changes = |s: &CoreSession| s.layout_driver().unwrap().inset_changes().len();
    assert_eq!(changes(&s), 1, "a development build names the inset");
    for units in [160, 60] {
        resize_height(&mut s, ids[0], units);
    }
    assert_eq!(shown(&s, ids), fresh);
}

/// At the limit of rounds the page starts again, and is then laid out as a new one.
#[test]
fn a_page_that_starts_again_measures_its_versions_as_a_new_one() {
    let inset = [(StylePropId::PAD_LEFT, TOP)];
    let sizes = [10, 20, 30];
    let (mut s, ids) = on_the_bottom_edge(60, &inset, sizes);
    let fresh = shown(&s, ids);
    for units in [100, 60] {
        resize_height(&mut s, ids[0], units);
    }
    assert_eq!(shown(&s, ids), fresh);
}

/// The page is the version, which takes the style on the root of the navigation itself. It chooses
/// while the page is set aside.
#[test]
fn a_page_that_was_set_aside_is_measured_when_it_returns() {
    let mut s = session_with_math();
    let ids = s.turn(|t| {
        let root = t.layout_node("", None, LayoutKind::Container, window(200), site(&[]))?;
        let mut add =
            |style: &[_]| t.layout_node("", Some(root), LayoutKind::Container, NONE, site(style));
        Ok([root, add(&[height(10)])?, add(&[height(5)])?])
    });
    let ids = ids.unwrap();
    s.turn(|t| t.set_aside(ids[1], true)).unwrap();
    s.turn(|t| t.set_layout_style(ids[0], site(&[CHOOSES, width(100)])))
        .unwrap();
    s.turn(|t| t.set_aside(ids[1], false)).unwrap();
    assert_eq!(shown(&s, ids), FIRST);
}

/// A label is 80 wide on one line and 48 at least. The narrowest box that shows it is as wide as
/// it is by nature.
#[test]
fn a_limit_of_a_version_does_not_follow_the_box() {
    const MIN: StylePropId = StylePropId::MIN_WIDTH;
    const MAX: StylePropId = StylePropId::MAX_WIDTH;
    let fit_content = StyleValue::Keyword(2);
    let half = StyleValue::Percent(5_000);
    let half_and_60 = StyleValue::Calc(CalcExpr {
        length: 60 * 64,
        basis_points: 5_000,
    });
    for (own, property, value, natural) in [
        (None, MAX, fit_content, 80),
        (Some(200), MAX, fit_content, 80),
        (Some(40), MAX, fit_content, 40),
        (Some(40), MIN, fit_content, 80),
        // A percentage is zero in a minimum, and a maximum with one is none.
        (Some(40), MIN, half, 40),
        (Some(40), MIN, half_and_60, 60),
        (Some(40), MIN, HALF_OR_60, 60),
        (None, MAX, half, 80),
        (None, MAX, half_and_60, 80),
        (None, MAX, HALF_OR_60, 80),
    ] {
        for (wide, version) in [(natural - 1, LAST), (natural, FIRST)] {
            let mut style = vec![(property, value)];
            style.extend(own.map(width));
            let (s, ids) = page(
                session_with_math(),
                wide,
                LayoutKind::Text,
                "ten labels",
                &style,
            );
            let case = (own, property, value, wide);
            assert_eq!(shown(&s, ids), version, "{case:?}");
        }
    }
}

/// A panel in a column is as high as its small version. Its own height does not tell when what is
/// around it leaves more room.
#[test]
fn a_box_as_high_as_its_version_sees_new_room_around_it() {
    let vertical = (StylePropId::VIEW_THAT_FITS, StyleValue::Keyword(2));
    let column = [
        (
            StylePropId::DISPLAY,
            StyleValue::Display(exact_core::style_ir::Display::Flex),
        ),
        (
            StylePropId::FLEX_DIRECTION,
            StyleValue::FlexDirection(exact_core::style_ir::FlexDirection::Column),
        ),
    ];
    let of = |more: &[Declared]| [&column[..], more].concat();
    let padding = (StylePropId::PAD_BOTTOM, px(40));
    let small = [20, 0, 20];
    for (edited, new, seen) in [
        (1, of(&[height(100)]), [50, 50, 0]),
        (1, of(&[height(140), padding]), [50, 50, 0]),
        (5, vec![height(5)], [50, 50, 0]),
        (6, vec![height(20)], small),
        (3, vec![height(25)], [25, 25, 0]),
    ] {
        let (mut s, ids) = blocks(&[
            (0, LayoutKind::Container, &of(&[height(100), padding])),
            (
                1,
                LayoutKind::Container,
                &[vertical, (StylePropId::MIN_HEIGHT, px(0))],
            ),
            (2, LayoutKind::Container, &[height(50)]),
            (2, LayoutKind::Container, &[height(20)]),
            (1, LayoutKind::Container, &[height(35)]),
            (5, LayoutKind::Container, &[height(10)]),
            (0, LayoutKind::Container, &[height(20)]),
            (7, LayoutKind::Container, &[height(10)]),
        ]);
        let heights = |s: &CoreSession| [2, 3, 4].map(|i| rect(s, ids[i]).height / 64);
        assert_eq!(heights(&s), small);
        s.turn(|t| t.set_layout_style(ids[edited], site(&new)))
            .unwrap();
        assert_eq!(heights(&s), seen, "box {edited}, {new:?}");
        // The same again and an edit elsewhere start no new choice.
        for (id, style) in [(ids[edited], site(&new)), (ids[8], site(&[height(5)]))] {
            s.turn(|t| t.set_layout_style(id, style)).unwrap();
            assert_eq!(heights(&s), seen);
            let work = s.layout_counters().solver_work;
            assert!(work < 20, "box {edited}: {work}");
        }
    }
}

/// Flex boxes alone stand between the box and a header. An edit of the header moves the frame around
/// the box, and a height of its own keeps the room in that frame.
#[test]
fn a_box_in_a_frame_of_its_own_height_ignores_an_edit_outside_it() {
    let vertical = (StylePropId::VIEW_THAT_FITS, StyleValue::Keyword(2));
    let column = [
        (
            StylePropId::DISPLAY,
            StyleValue::Display(exact_core::style_ir::Display::Flex),
        ),
        (
            StylePropId::FLEX_DIRECTION,
            StyleValue::FlexDirection(exact_core::style_ir::FlexDirection::Column),
        ),
    ];
    let of = |more: &[Declared]| [&column[..], more].concat();
    let padding = (StylePropId::PAD_BOTTOM, px(10));
    let whole = (StylePropId::BOX_SIZING, StyleValue::Keyword(1));
    for frame in [vec![height(40), padding], vec![height(50), padding, whole]] {
        let (mut s, ids) = blocks(&[
            (0, LayoutKind::Container, &of(&[height(200)])),
            (1, LayoutKind::Container, &[height(20)]),
            (1, LayoutKind::Container, &of(&frame)),
            (
                3,
                LayoutKind::Container,
                &[vertical, (StylePropId::MIN_HEIGHT, px(0))],
            ),
            (4, LayoutKind::Container, &[height(50)]),
            (4, LayoutKind::Container, &[height(20)]),
        ]);
        let heights = |s: &CoreSession| [4, 5, 6].map(|i| rect(s, ids[i]).height / 64);
        assert_eq!(heights(&s), [20, 0, 20]);
        for tall in [30, 10] {
            s.turn(|t| t.set_layout_style(ids[2], site(&[height(tall)])))
                .unwrap();
            assert_eq!(heights(&s), [20, 0, 20]);
            let work = s.layout_counters().solver_work;
            assert!(work < 20, "{frame:?}: {work}");
        }
    }
}

/// The box shrinks beside one that is as high as the column, so each version offers it another
/// height. It needs every layout that a choice may take, also when it starts again.
#[test]
fn a_box_that_starts_again_ends_as_on_a_new_page() {
    let vertical = (StylePropId::VIEW_THAT_FITS, StyleValue::Keyword(2));
    let column = |tall| {
        [
            (
                StylePropId::DISPLAY,
                StyleValue::Display(exact_core::style_ir::Display::Flex),
            ),
            (
                StylePropId::FLEX_DIRECTION,
                StyleValue::FlexDirection(exact_core::style_ir::FlexDirection::Column),
            ),
            height(tall),
        ]
    };
    let page = |tall| {
        blocks(&[
            (0, LayoutKind::Container, &column(tall)),
            (
                1,
                LayoutKind::Container,
                &[vertical, (StylePropId::MIN_HEIGHT, px(0))],
            ),
            (2, LayoutKind::Container, &[height(60)]),
            (2, LayoutKind::Container, &[height(20)]),
            (2, LayoutKind::Container, &[]),
            (2, LayoutKind::Container, &[height(5)]),
            (
                1,
                LayoutKind::Container,
                &[(StylePropId::HEIGHT, StyleValue::Percent(10000))],
            ),
        ])
    };
    let rects =
        |(s, ids): &(CoreSession, Vec<_>)| ids.iter().map(|&id| rect(s, id)).collect::<Vec<_>>();
    let mut kept = page(200);
    for tall in [220, 200, 100, 200] {
        let id = kept.1[1];
        kept.0
            .turn(|t| t.set_layout_style(id, site(&column(tall))))
            .unwrap();
        assert_eq!(rects(&kept), rects(&page(tall)), "{tall}");
    }
}

/// The first two versions take turns while the box shrinks, and it takes more than eight layouts
/// until the second one stays.
#[test]
fn a_box_that_shrinks_ends_at_the_version_that_a_new_page_has() {
    let column = [
        (
            StylePropId::DISPLAY,
            StyleValue::Display(exact_core::style_ir::Display::Flex),
        ),
        (
            StylePropId::FLEX_DIRECTION,
            StyleValue::FlexDirection(exact_core::style_ir::FlexDirection::Column),
        ),
        height(60),
    ];
    let chooses = [
        (StylePropId::VIEW_THAT_FITS, StyleValue::Keyword(2)),
        (StylePropId::MIN_HEIGHT, px(0)),
    ];
    let page = |second| {
        blocks(&[
            (0, LayoutKind::Container, &column),
            (1, LayoutKind::Container, &[height(40)]),
            (1, LayoutKind::Container, &chooses),
            (3, LayoutKind::Container, &[height(20)]),
            (3, LayoutKind::Container, &[height(second)]),
            (3, LayoutKind::Container, &[height(5)]),
            (1, LayoutKind::Container, &[height(5)]),
        ])
    };
    let heights =
        |(s, ids): &(CoreSession, Vec<SlotId>)| [4, 5, 6].map(|i| rect(s, ids[i]).height / 64);
    let mut kept = page(60);
    assert_eq!(heights(&kept), [0, 0, 5]);
    let id = kept.1[5];
    kept.0
        .turn(|t| t.set_layout_style(id, site(&[height(10)])))
        .unwrap();
    assert_eq!(heights(&kept), [0, 10, 0]);
    assert_eq!(heights(&kept), heights(&page(10)));
}

/// Two boxes share a row. When the wide first version of one leaves, the other has room for its own.
#[test]
fn a_version_that_leaves_makes_room_in_the_box_beside_it() {
    let row = (
        StylePropId::DISPLAY,
        StyleValue::Display(exact_core::style_ir::Display::Flex),
    );
    let (mut s, ids) = blocks(&[
        (0, LayoutKind::Container, &[row]),
        (1, LayoutKind::Container, &[CHOOSES]),
        (2, LayoutKind::Container, &[width(60), height(10)]),
        (2, LayoutKind::Container, &[height(5)]),
        (1, LayoutKind::Container, &[CHOOSES]),
        (5, LayoutKind::Container, &[width(200), height(10)]),
        (5, LayoutKind::Container, &[width(40), height(5)]),
        (5, LayoutKind::Container, &[height(5)]),
    ]);
    assert_eq!(rect(&s, ids[3]).height, 0);
    s.turn(|t| t.remove(ids[6])).unwrap();
    assert_eq!(rect(&s, ids[3]), in_px(0, 0, 60, 10));
}

/// The box is as high as the version that it shows, and higher while it measures the edited one. The
/// other hidden version has not changed.
#[test]
fn an_edit_in_one_hidden_version_keeps_what_another_measured() {
    let vertical = (StylePropId::VIEW_THAT_FITS, StyleValue::Keyword(2));
    for edited in [3, 4] {
        let (mut s, ids) = blocks(&[
            (0, LayoutKind::Container, &[vertical]),
            (1, LayoutKind::Container, &[height(20)]),
            (1, LayoutKind::Container, &[height(30)]),
            (1, LayoutKind::Container, &[height(40)]),
            (1, LayoutKind::Container, &[height(5)]),
        ]);
        let heights = |s: &CoreSession| [1, 2, 3, 4, 5].map(|i| rect(s, ids[i]).height / 64);
        assert_eq!(heights(&s), [20, 20, 0, 0, 0]);
        s.turn(|t| t.set_layout_style(ids[edited], site(&[height(50)])))
            .unwrap();
        assert_eq!(heights(&s), [20, 20, 0, 0, 0], "version {edited}");
    }
}

#[test]
fn a_peer_keeps_its_fallback_while_a_long_label_is_measured_again() {
    let group = (StylePropId::VIEW_THAT_FITS, StyleValue::Keyword(3));
    let work = |peer_width| {
        let (mut s, ids) = blocks(&[
            (0, LayoutKind::Container, &[width(100)]),
            (1, LayoutKind::Container, &[group]),
            (2, LayoutKind::Container, &[width(101), height(10)]),
            (2, LayoutKind::Container, &[height(5)]),
            (0, LayoutKind::Container, &[width(100)]),
            (5, LayoutKind::Container, &[group]),
            (6, LayoutKind::Container, &[width(peer_width), height(10)]),
            (6, LayoutKind::Container, &[height(5)]),
        ]);
        let heights = |s: &CoreSession| [3, 4, 7, 8].map(|i| rect(s, ids[i]).height / 64);
        assert_eq!(heights(&s), [0, 5, 0, 5]);
        s.turn(|t| t.set_layout_style(ids[3], site(&[width(102), height(10)])))
            .unwrap();
        assert_eq!(heights(&s), [0, 5, 0, 5]);
        s.layout_counters().solver_work
    };
    // Neither edit needs to lay out the other control's hidden version.
    assert_eq!(work(90), work(110));
}

/// A box whose style no longer reads the inset measures none. Otherwise a box inside it waits a round
/// with its own, and the page needs one more than a new one.
#[test]
fn a_box_that_no_longer_reads_an_inset_does_not_hold_back_another() {
    let band = |on: bool| OwnerBlock {
        size: window(181),
        band: if on { [0, 24 * 64, 0, 50 * 64] } else { [0; 4] },
        cover: true,
        ..Default::default()
    };
    let inset = [(StylePropId::PAD_LEFT, INSET)];
    let page = |outer: &[_], on| {
        let mut s = session_with_math();
        let ids = s.turn(|t| {
            let root = t.layout_node("", None, LayoutKind::Container, window(181), site(&[]))?;
            t.set_owner(root, Some(band(on)), None)?;
            let mut add = |parent, style: &[_]| {
                t.layout_node("", Some(parent), LayoutKind::Container, NONE, site(style))
            };
            let flex = (StylePropId::DISPLAY, StyleValue::Display(Display::Flex));
            let to_left = (
                StylePropId::DIRECTION,
                StyleValue::Direction(Direction::Rtl),
            );
            let row = add(root, &[flex, to_left])?;
            let chooses = add(row, &[CHOOSES])?;
            let first = add(chooses, &[(StylePropId::PAD_RIGHT, RIGHT)])?;
            add(first, &[width(16), height(10)])?;
            add(chooses, &[height(5)])?;
            add(row, &[width(80)])?;
            let other = add(row, &[CHOOSES])?;
            let outer = add(other, outer)?;
            let inner = add(outer, &inset)?;
            add(inner, &[width(40), height(10)])?;
            Ok([root, chooses, other, outer])
        });
        (s, ids.unwrap())
    };
    let (mut kept, ids) = page(&inset, false);
    kept.turn(|t| t.set_layout_style(ids[3], site(&[])))
        .unwrap();
    kept.turn(|t| t.set_owner(ids[0], Some(band(true)), None))
        .unwrap();
    let (new, new_ids) = page(&[], true);
    assert_eq!(
        [1, 2].map(|i| rect(&kept, ids[i])),
        [1, 2].map(|i| rect(&new, new_ids[i]))
    );
}
