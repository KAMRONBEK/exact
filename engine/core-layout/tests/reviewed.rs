//! The kept job against a fresh layout and the browser's recording, at shapes the
//! generated laws do not reach. Each test names one behaviour and fails on a driver
//! without it.
#![forbid(unsafe_code)]
use exact_core::{
    layout_seam::{
        Constraints, Grid, GridMeasure, LayoutDelta, LayoutDriver, LayoutFlush, LayoutKind,
        MeasureFont, Measurement, Rect, TextSource, BASELINE_NOT_KNOWN,
    },
    style_ir::*,
    CoreFault, CoreSession, CoreVerdict, RefusalCause, SlotId,
};
use exact_core_layout::{driver_all_without_inline, with_typography};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[path = "reviewed/filling_text_areas.rs"]
mod filling_text_areas;
#[path = "reviewed/grid_templates.rs"]
mod grid_templates;
#[path = "reviewed/images.rs"]
mod images;
#[path = "reviewed/versions.rs"]
mod versions;
#[path = "reviewed/vertical_text.rs"]
mod vertical_text;

fn site(rules: &[(StylePropId, StyleValue)]) -> StyleSite {
    let rules: Vec<_> = rules
        .iter()
        .map(|&(property, value)| StyleRule {
            selector: Selector::default(),
            specificity: 1,
            order: 0,
            property,
            operand: StyleOperand::Value(value),
        })
        .collect();
    StyleSite::new(StyleIr::compile(&rules).unwrap())
}

fn px(units: i32) -> StyleValue {
    StyleValue::Length(units * 64)
}

fn session() -> CoreSession {
    let mut s = CoreSession::new(1);
    s.set_layout_factory(Some(driver_all_without_inline));
    s
}

fn rect(s: &CoreSession, id: SlotId) -> Rect {
    s.reader().get(id).unwrap().layout.unwrap().rect
}

fn in_px(x: i32, y: i32, width: i32, height: i32) -> Rect {
    Rect {
        x: x * 64,
        y: y * 64,
        width: width * 64,
        height: height * 64,
    }
}

const NONE: Constraints = Constraints {
    width: 0,
    height: 0,
};

#[test]
fn a_native_overlay_fills_its_opposing_insets() {
    let mut s = session();
    let space = Constraints::new(300 * 64, 200 * 64);
    let frame = site(&[
        (StylePropId::POSITION, StyleValue::Keyword(1)),
        (StylePropId::WIDTH, px(300)),
        (StylePropId::HEIGHT, px(200)),
    ]);
    let overlay = site(&[
        (StylePropId::POSITION, StyleValue::Keyword(2)),
        (StylePropId::TOP, px(10)),
        (StylePropId::RIGHT, px(20)),
        (StylePropId::BOTTOM, px(30)),
        (StylePropId::LEFT, px(40)),
    ]);
    let native = s
        .turn(|t| {
            let root = t.layout_node("", None, LayoutKind::Container, space, frame)?;
            t.layout_node("", Some(root), LayoutKind::NativeView, NONE, overlay)
        })
        .unwrap();
    assert_eq!(rect(&s, native), in_px(40, 10, 240, 160));
}

/// The browser's recording `position/abs_left_top` puts a sole absolutely positioned
/// box of 30 by 40 with `left: 10` and `top: 20` at its insets in the viewport.
#[test]
fn a_sole_positioned_root_is_placed_at_its_insets() {
    let mut s = session();
    let style = site(&[
        (StylePropId::POSITION, StyleValue::Keyword(2)),
        (StylePropId::LEFT, px(10)),
        (StylePropId::TOP, px(20)),
        (StylePropId::WIDTH, px(30)),
        (StylePropId::HEIGHT, px(40)),
    ]);
    let space = Constraints::new(800 * 64, 600 * 64);
    let root = s
        .turn(|t| t.layout_node("", None, LayoutKind::Container, space, style))
        .unwrap();
    assert_eq!(rect(&s, root), in_px(10, 20, 30, 40));
}

/// A root 30 wide in a viewport 800 wide stays at the viewport's left edge whether it
/// is mounted right-to-left or restyled so: the pinned browser records it there
/// (`position/579/direction:rtl;width:30px;height:40px`), a box's own direction not
/// placing it.
#[test]
fn a_roots_own_direction_does_not_move_it() {
    let narrow = |direction| {
        site(&[
            (StylePropId::WIDTH, px(30)),
            (StylePropId::HEIGHT, px(10)),
            (StylePropId::DIRECTION, StyleValue::Direction(direction)),
        ])
    };
    let space = Constraints::new(800 * 64, 600 * 64);
    let mut kept = session();
    let root = kept
        .turn(|t| {
            t.layout_node(
                "",
                None,
                LayoutKind::Container,
                space,
                narrow(Direction::Ltr),
            )
        })
        .unwrap();
    assert_eq!(rect(&kept, root), in_px(0, 0, 30, 10));
    kept.turn(|t| t.set_layout_style(root, narrow(Direction::Rtl)))
        .unwrap();
    let mut fresh = session();
    let fresh_root = fresh
        .turn(|t| {
            t.layout_node(
                "",
                None,
                LayoutKind::Container,
                space,
                narrow(Direction::Rtl),
            )
        })
        .unwrap();
    assert_eq!(rect(&fresh, fresh_root), in_px(0, 0, 30, 10));
    assert_eq!(rect(&kept, root), rect(&fresh, fresh_root));
}

/// An automatic-width button box holding a 30-wide box, under a flex container 400
/// wide: when only the container's display changes to block, the button takes its
/// contents' width, as a button mounted under a block does.
#[test]
fn a_button_box_follows_its_parents_display() {
    let container = |display| {
        site(&[
            (StylePropId::DISPLAY, StyleValue::Display(display)),
            (StylePropId::WIDTH, px(400)),
        ])
    };
    let build = |s: &mut CoreSession, display| {
        s.turn(|t| {
            let space = Constraints::new(800 * 64, 600 * 64);
            let parent =
                t.layout_node("", None, LayoutKind::Container, space, container(display))?;
            let none = StyleSite::default();
            let button = t.layout_node("", Some(parent), LayoutKind::ButtonBox, NONE, none)?;
            let inner = site(&[(StylePropId::WIDTH, px(30)), (StylePropId::HEIGHT, px(10))]);
            t.layout_node("", Some(button), LayoutKind::Container, NONE, inner)?;
            Ok((parent, button))
        })
        .unwrap()
    };
    let mut kept = session();
    let (parent, button) = build(&mut kept, Display::Flex);
    kept.turn(|t| t.set_layout_style(parent, container(Display::Block)))
        .unwrap();
    let mut fresh = session();
    let (_, fresh_button) = build(&mut fresh, Display::Block);
    assert_eq!(rect(&fresh, fresh_button).width, 30 * 64);
    assert_eq!(rect(&kept, button), rect(&fresh, fresh_button));
}

/// A block-level button fits its contents between their narrowest and widest sizes (HTML
/// §15.5.3), a column's too. The contents wrap at 50 to 100 px. The widths are the pinned
/// browser's.
#[test]
fn a_button_laid_out_as_a_column_fits_the_width_it_is_offered() {
    let column = [
        FLEX,
        (
            StylePropId::FLEX_DIRECTION,
            StyleValue::FlexDirection(FlexDirection::Column),
        ),
    ];
    let limited = [
        &column[..],
        &[
            (StylePropId::MAX_WIDTH, px(80)),
            (StylePropId::MARGIN_RIGHT, px(10)),
        ],
    ]
    .concat();
    for (style, widths) in [
        (&column[..], [50, 60, 80, 100]),
        (&limited[..], [50, 50, 70, 80]),
    ] {
        for (offer, width) in [40, 60, 80, 130].into_iter().zip(widths) {
            let mut s = session();
            let button = s
                .turn(|t| {
                    let space = Constraints::new(offer * 64, 400 * 64);
                    let parent =
                        t.layout_node("", None, LayoutKind::Container, space, site(&[]))?;
                    let kind = LayoutKind::ButtonBox;
                    let button = t.layout_node("", Some(parent), kind, NONE, site(style))?;
                    let wrap = site(&[FLEX, (StylePropId::WRAP, StyleValue::Keyword(1))]);
                    let row = t.layout_node("", Some(button), LayoutKind::Container, NONE, wrap)?;
                    for _ in 0..2 {
                        let part = [(StylePropId::WIDTH, px(50)), (StylePropId::HEIGHT, px(10))];
                        t.layout_node("", Some(row), LayoutKind::Container, NONE, site(&part))?;
                    }
                    Ok(button)
                })
                .unwrap();
            assert_eq!(rect(&s, button).width, width * 64, "offered {offer} px");
        }
    }
}

#[test]
fn a_sized_button_caption_reflows_its_glyphs_in_a_flex_row() {
    let mut s = CoreSession::new(1);
    let shaper = Rc::new(RefCell::new(exact_layout::DeterministicShaper::default()));
    s.set_layout_driver(Some(exact_core_layout::driver_all_with_inline(shaper)));
    let caption_style = |width| {
        site(&[
            (StylePropId::WIDTH, px(width)),
            (StylePropId::HEIGHT, px(100)),
        ])
    };
    let label = "Meal plan for Friday";
    let (button, caption) = s
        .turn(|t| {
            let row = t.layout_node(
                "",
                None,
                LayoutKind::Container,
                Constraints::new(320 * 64, 130 * 64),
                site(&[
                    (StylePropId::DISPLAY, StyleValue::Display(Display::Flex)),
                    (
                        StylePropId::FLEX_DIRECTION,
                        StyleValue::FlexDirection(FlexDirection::Row),
                    ),
                ]),
            )?;
            let button = t.layout_node(
                "",
                Some(row),
                LayoutKind::ButtonBox,
                NONE,
                site(&[
                    (StylePropId::WIDTH, px(160)),
                    (StylePropId::HEIGHT, px(130)),
                ]),
            )?;
            let caption = t.layout_node(
                label,
                Some(button),
                LayoutKind::Text,
                NONE,
                caption_style(150),
            )?;
            Ok((button, caption))
        })
        .unwrap();
    let lines = |s: &CoreSession| {
        let doc = exact_scene::exgl::decode_base64(&s.glyph_lines(caption).unwrap()).unwrap();
        assert_eq!(doc.source_text, label);
        doc.lines.len()
    };
    let frame = rect(&s, button);
    assert_eq!((frame.width, frame.height), (160 * 64, 130 * 64));
    let before = lines(&s);
    s.turn(|t| t.set_layout_style(caption, caption_style(100)))
        .unwrap();
    let resized = rect(&s, caption);
    assert_eq!((resized.width, resized.height), (100 * 64, 100 * 64));
    assert_eq!(rect(&s, button), frame);
    assert!(lines(&s) > before);
}

/// A host whose first line sits at 8 for a text beginning with `b` and at 12
/// otherwise, in a box of one size.
struct Host;
impl GridMeasure for Host {
    fn measure(
        &self,
        text: &str,
        font: MeasureFont<'_>,
        width: i32,
    ) -> Result<Measurement, CoreFault> {
        let font = font.size.units;
        Ok(Measurement {
            width: (font / 2).min(width),
            height: font,
            baseline: if text.starts_with('b') {
                font / 2
            } else {
                font - font / 4
            },
        })
    }
}

/// [`Host`], and how often it was asked.
struct Counted(Rc<Cell<u32>>);
impl GridMeasure for Counted {
    fn measure(
        &self,
        text: &str,
        font: MeasureFont<'_>,
        width: i32,
    ) -> Result<Measurement, CoreFault> {
        self.0.set(self.0.get() + 1);
        Host.measure(text, font, width)
    }
}

/// A driver double that keeps every frame the driver emits.
struct Recorder {
    inner: Box<dyn LayoutDriver>,
    frames: Rc<RefCell<Vec<LayoutDelta>>>,
}
impl LayoutDriver for Recorder {
    fn set_root_font(
        &mut self,
        body: exact_core::style_ir::BodyFont,
    ) -> Result<bool, exact_core::CoreFault> {
        self.inner.set_root_font(body)
    }
    fn set_text_source(&mut self, source: &TextSource) {
        self.inner.set_text_source(source);
    }

    fn retire(self: Box<Self>) -> exact_core::layout_seam::LayoutRetirement {
        self.inner.retire()
    }

    fn begin(&mut self) {
        self.inner.begin()
    }
    fn commit(&mut self) -> bool {
        self.inner.commit()
    }
    fn rollback(&mut self) -> Option<u64> {
        self.inner.rollback()
    }
    fn mount(
        &mut self,
        id: SlotId,
        parent: Option<SlotId>,
        kind: LayoutKind,
        style: &ComputedStyle,
        text: &str,
        root_space: Option<Constraints>,
    ) -> Result<bool, CoreFault> {
        self.inner.mount(id, parent, kind, style, text, root_space)
    }
    fn unmount(&mut self, id: SlotId) -> Result<bool, CoreFault> {
        self.inner.unmount(id)
    }
    fn place_before(
        &mut self,
        id: SlotId,
        parent: SlotId,
        before: Option<SlotId>,
    ) -> Result<(), CoreFault> {
        self.inner.place_before(id, parent, before)
    }
    fn set_style(&mut self, id: SlotId, style: &ComputedStyle) -> Result<(), CoreFault> {
        self.inner.set_style(id, style)
    }
    fn set_text(&mut self, id: SlotId, text: &str) -> Result<bool, CoreFault> {
        self.inner.set_text(id, text)
    }
    fn set_kind(&mut self, id: SlotId, kind: LayoutKind) -> Result<(), CoreFault> {
        self.inner.set_kind(id, kind)
    }
    fn text_baseline(&self, id: SlotId) -> Option<i32> {
        self.inner.text_baseline(id)
    }
    fn constrain_root(&mut self, id: SlotId, space: Constraints) -> Result<(), CoreFault> {
        self.inner.constrain_root(id, space)
    }
    fn flush<'a>(
        &'a mut self,
        text: &'a TextSource,
        emit: &'a mut dyn FnMut(LayoutDelta) -> Result<(), CoreFault>,
    ) -> LayoutFlush<'a> {
        Box::pin(async move {
            let frames = self.frames.clone();
            self.inner
                .flush(text, &mut |delta| {
                    frames.borrow_mut().push(delta);
                    emit(delta)
                })
                .await
        })
    }
}

/// A text box 5 high whose text changes keeps its size, and nobody reads its baseline. The driver
/// publishes that it does not know it. Asked for it, the driver has the first line of the text at
/// that time, 12 and then 8, from one question for each text.
#[test]
fn a_first_line_that_moves_inside_a_box_of_given_height_is_known_when_asked() {
    let frames = Rc::new(RefCell::new(Vec::new()));
    let asked = Rc::new(Cell::new(0));
    let mut s = CoreSession::with_text_measurer(1, Box::new(Grid(Counted(asked.clone()))));
    s.set_layout_driver(Some(Box::new(Recorder {
        inner: driver_all_without_inline(),
        frames: frames.clone(),
    })));
    let space = Constraints::new(200 * 64, 200 * 64);
    let short = site(&[(StylePropId::HEIGHT, px(5))]);
    let (root, id) = s
        .turn(|t| {
            let root =
                t.layout_node("", None, LayoutKind::Container, space, StyleSite::default())?;
            let text = t.layout_node("a", Some(root), LayoutKind::Text, NONE, short)?;
            Ok((root, text))
        })
        .unwrap();
    let last = |frames: &Rc<RefCell<Vec<LayoutDelta>>>| {
        let frames = frames.borrow();
        frames.iter().rfind(|d| d.id == id).copied()
    };
    let line = |s: &CoreSession| s.layout_driver().unwrap().text_baseline(id);
    let not_known = (BASELINE_NOT_KNOWN, BASELINE_NOT_KNOWN);
    let first = last(&frames).expect("the text box is published");
    assert_eq!((first.baseline, first.first_line), not_known);
    for (text, at) in [("a", 12), ("b", 8), ("a", 12)] {
        s.turn(|t| t.set_text(id, text)).unwrap();
        assert_eq!(last(&frames).unwrap(), first, "{text}");
        let before = asked.get();
        assert_eq!([line(&s), line(&s)], [Some(at * 64); 2], "{text}");
        assert!(asked.get() <= before + 1, "{text}");
    }

    // A row that aligns its items by their baselines has the first line published.
    s.turn(|t| {
        let flex = StyleOperand::Value(StyleValue::Display(Display::Flex));
        t.set_style_value(root, StylePropId::DISPLAY, Some(flex))?;
        let baseline = StyleOperand::Value(StyleValue::Align(Align::Baseline));
        t.set_style_value(root, StylePropId::ALIGN, Some(baseline))
    })
    .unwrap();
    let read = last(&frames).unwrap();
    assert_eq!((read.baseline, read.first_line), (5 * 64, 12 * 64));
    s.turn(|t| t.set_text(id, "b")).unwrap();
    assert_eq!(last(&frames).unwrap().first_line, 8 * 64);
    assert_eq!(line(&s), Some(8 * 64));
}

/// A driver that shrinks no text publishes the same first line when an edit adds `text-fit` or
/// removes it, for a text and for a control.
#[test]
fn text_fit_moves_no_first_line_of_a_driver_without_it() {
    use LayoutKind::*;
    let sized = [(StylePropId::WIDTH, px(30)), (StylePropId::HEIGHT, px(40))];
    let fit = StyleValue::Factor(50_f32.to_bits());
    for kind in [Text, Field, Checkbox, Select, ProgressBar, Time] {
        let frames = Rc::new(RefCell::new(Vec::<LayoutDelta>::new()));
        let mut s = CoreSession::with_text_measurer(1, Box::new(Grid(Host)));
        s.set_layout_driver(Some(Box::new(Recorder {
            inner: driver_all_without_inline(),
            frames: frames.clone(),
        })));
        let space = Constraints::new(200 * 64, 200 * 64);
        let boxes = s.turn(|t| {
            let root = t.layout_node("", None, Container, space, StyleSite::default())?;
            let mut node = |rules: &[_]| t.layout_node("a", Some(root), kind, NONE, site(rules));
            let fits = [&sized[..], &[(StylePropId::TEXT_FIT, fit)]].concat();
            Ok([node(&sized)?, node(&fits)?])
        });
        let boxes = boxes.unwrap();
        for value in [None, Some(StyleOperand::Value(fit)), None] {
            let lines = boxes.map(|id| {
                let frames = frames.borrow();
                frames.iter().rfind(|d| d.id == id).unwrap().first_line
            });
            assert_eq!(lines[1], lines[0], "{kind:?}, before {value:?}");
            s.turn(|t| t.set_style_value(boxes[1], StylePropId::TEXT_FIT, value))
                .unwrap();
        }
    }
}

/// With typography on, the kept session publishes of that text what a fresh one does, and both
/// answer the same first line when asked.
#[cfg(exact_typography)]
#[test]
fn a_kept_session_and_a_fresh_one_agree_on_a_moved_first_line() {
    let build = |text: &str| {
        let mut s = CoreSession::with_text_measurer(1, Box::new(Grid(Host)));
        s.set_layout_factory(Some(driver_all_without_inline));
        let space = Constraints::new(200 * 64, 200 * 64);
        let short = site(&[(StylePropId::HEIGHT, px(5))]);
        let id = s
            .turn(|t| {
                let root =
                    t.layout_node("", None, LayoutKind::Container, space, StyleSite::default())?;
                t.layout_node(text, Some(root), LayoutKind::Text, NONE, short)
            })
            .unwrap();
        (s, id)
    };
    let (mut kept, id) = build("a");
    kept.turn(|t| t.set_text(id, "b")).unwrap();
    let (fresh, fresh_id) = build("b");
    let output = |s: &CoreSession, id| {
        let mut layout = s.reader().get(id).unwrap().layout.unwrap();
        layout.parent = None;
        format!("{layout:?}")
    };
    assert_eq!(output(&kept, id), output(&fresh, fresh_id));
    let line = |s: &CoreSession, id| s.layout_driver().unwrap().text_baseline(id);
    assert_eq!([line(&kept, id), line(&fresh, fresh_id)], [Some(8 * 64); 2]);
}

/// A large word that joins the first line of a wide text lowers that line's baseline. A trial at a
/// wide size leaves the narrow text its own.
#[test]
fn a_trial_at_another_width_keeps_the_first_line_of_a_text() {
    struct Mixed;
    impl GridMeasure for Mixed {
        fn measure(
            &self,
            _: &str,
            _: MeasureFont<'_>,
            width: i32,
        ) -> Result<Measurement, CoreFault> {
            Ok(Measurement {
                width: width.min(500 * 64),
                height: 40 * 64,
                baseline: if width > 300 * 64 { 30 * 64 } else { 12 * 64 },
            })
        }
    }
    let mut s = CoreSession::with_text_measurer(1, Box::new(Grid(Mixed)));
    s.set_layout_factory(Some(driver_all_without_inline));
    let space = |width| Constraints::new(width * 64, 200 * 64);
    let (root, post, text) = s
        .turn(|t| {
            let root = t.layout_node(
                "",
                None,
                LayoutKind::Container,
                space(200),
                StyleSite::default(),
            )?;
            let row = site(&[
                (StylePropId::DISPLAY, StyleValue::Display(Display::Flex)),
                (StylePropId::ALIGN, StyleValue::Align(Align::Baseline)),
            ]);
            let row = t.layout_node("", Some(root), LayoutKind::Container, NONE, row)?;
            let column = t.layout_node("", Some(row), LayoutKind::Container, NONE, site(&[]))?;
            let post = t.layout_node("", Some(column), LayoutKind::Container, NONE, site(&[]))?;
            let text = t.layout_node("a", Some(column), LayoutKind::Text, NONE, site(&[]))?;
            Ok((root, post, text))
        })
        .unwrap();
    let line = |s: &CoreSession| s.layout_driver().unwrap().text_baseline(text);
    assert_eq!(line(&s), Some(12 * 64));
    let width = s.trial(|t| {
        t.constrain_root(root, space(400))?;
        t.outer_size(root, 0, exact_core_layout::root_margins)
    });
    assert_eq!(width, Ok([400 * 64, 40 * 64]));
    // The text moves in its next turn and is published again without another measurement.
    let height = StyleOperand::Value(px(20));
    s.turn(|t| t.set_style_value(post, StylePropId::HEIGHT, Some(height)))
        .unwrap();
    assert_eq!(rect(&s, text), in_px(0, 20, 200, 40));
    assert_eq!(line(&s), Some(12 * 64));
}

fn refused(verdict: Result<SlotId, CoreVerdict>) -> Option<&'static str> {
    match verdict {
        Err(CoreVerdict::Refused(RefusalCause::Fault(CoreFault::LayoutRefused(key)))) => {
            Some(key.key())
        }
        _ => None,
    }
}

/// `flex-basis` applies only to flex items (CSS Flexbox 1 §7.2.3): a block's child
/// fills its width whatever the basis says.
#[test]
fn an_intrinsic_flex_basis_outside_a_flex_container_is_ignored() {
    let mut s = session();
    let child = s
        .turn(|t| {
            let space = Constraints::new(90 * 64, 400 * 64);
            let parent = t.layout_node("", None, LayoutKind::Container, space, site(&[]))?;
            let child = site(&[
                (StylePropId::FLEX_BASIS, StyleValue::Keyword(1)),
                (StylePropId::HEIGHT, px(10)),
            ]);
            t.layout_node("", Some(parent), LayoutKind::Container, NONE, child)
        })
        .unwrap();
    assert_eq!(rect(&s, child), in_px(0, 0, 90, 10));
}

/// Lays out one child in a box 300 px wide, and answers the child's box.
fn only_child(
    parent: &[(StylePropId, StyleValue)],
    kind: LayoutKind,
    style: &[(StylePropId, StyleValue)],
    natural: Option<(f32, f32)>,
) -> Rect {
    let mut s = session();
    let child = s
        .turn(|t| {
            let space = Constraints::new(300 * 64, 400 * 64);
            let parent = t.layout_node("", None, LayoutKind::Container, space, site(parent))?;
            let child = t.layout_node("a", Some(parent), kind, NONE, site(style))?;
            if natural.is_some() {
                t.set_intrinsic_size(child, natural)?;
            }
            Ok(child)
        })
        .unwrap();
    rect(&s, child)
}

const GRID: (StylePropId, StyleValue) = (StylePropId::DISPLAY, StyleValue::Display(Display::Grid));
const FLEX: (StylePropId, StyleValue) = (StylePropId::DISPLAY, StyleValue::Display(Display::Flex));

/// Text with a preferred ratio is sized as a block with one is (CSS Sizing 4 §5.1).
#[test]
fn text_with_a_ratio_is_sized_as_a_block() {
    let text = |parent: &[_], style: &[_]| only_child(parent, LayoutKind::Text, style, None);
    let ratio = |w: f32, h: f32| {
        let pair = [w.to_bits(), h.to_bits()];
        (StylePropId::ASPECT_RATIO, StyleValue::Ratio(pair))
    };
    let stretch = (StylePropId::ALIGN_SELF, StyleValue::Keyword(7));
    assert_eq!(text(&[], &[ratio(1., 2.)]), in_px(0, 0, 300, 600));
    assert_eq!(text(&[GRID], &[ratio(1., 2.)]), in_px(0, 0, 300, 600));
    assert_eq!(
        text(&[GRID], &[ratio(1., 2.), stretch]),
        in_px(0, 0, 300, 600)
    );
    let tall = [ratio(1., 2.), (StylePropId::HEIGHT, px(60))];
    assert_eq!(text(&[], &tall), in_px(0, 0, 30, 60));
    // A percentage height without a basis takes the ratio's size, not the content's.
    let flat = [
        ratio(100., 1.),
        (StylePropId::WIDTH, px(100)),
        (StylePropId::HEIGHT, StyleValue::Percent(5_000)),
    ];
    assert_eq!(text(&[], &flat), in_px(0, 0, 100, 1));
    assert!(text(&[], &flat[..2]).height > 64);
}

/// Without a basis the percentage in a minimum counts as zero and its pixels still hold
/// (CSS Sizing 3 §5.2.1). A width gets its basis once the container has its own, and a
/// height once its grid row does: a quarter of 12 px is 3.
#[test]
fn a_minimum_keeps_its_pixels_without_a_percentage_basis() {
    let least = StyleValue::Calc(CalcExpr {
        length: 12 * 64,
        basis_points: 2_500,
    });
    let absolute = (StylePropId::POSITION, StyleValue::Keyword(2));
    for (display, height) in [(Display::Block, 12), (Display::Grid, 15)] {
        let display = (StylePropId::DISPLAY, StyleValue::Display(display));
        for kind in [LayoutKind::Container, LayoutKind::Image] {
            let child = |parent: &[_], style: &[_]| only_child(parent, kind, style, None);
            let tall = child(&[display], &[(StylePropId::MIN_HEIGHT, least)]);
            assert_eq!(tall.height, height * 64);
            let wide = [(StylePropId::MIN_WIDTH, least)];
            assert_eq!(child(&[display, absolute], &wide).width, 15 * 64);
        }
    }
}

/// Lines that show outside their text's box extend the scroller around it (CSS
/// Overflow 3 §2.2), on a first layout and after an edit that keeps the box's size.
#[test]
fn text_outside_its_box_extends_the_scroller() {
    const SCROLL: (StylePropId, StyleValue) = (StylePropId::OVERFLOW_X, StyleValue::Keyword(3));
    const NOWRAP: (StylePropId, StyleValue) = (StylePropId::WHITE_SPACE, StyleValue::Keyword(2));
    const HELD: (StylePropId, StyleValue) = (StylePropId::SHRINK, StyleValue::Factor(0));
    let [width, height] = [(StylePropId::WIDTH, px(20)), (StylePropId::HEIGHT, px(4))];
    let sizes = [[width, height, NOWRAP], [width, height, HELD], [NOWRAP; 3]];
    for (display, size) in [Display::Block, Display::Flex, Display::Grid]
        .into_iter()
        .flat_map(|display| sizes.map(|size| (display, size)))
    {
        let mut s = CoreSession::new(1);
        s.set_layout_factory(Some(|| {
            with_typography(driver_all_without_inline()).unwrap()
        }));
        let (scroller, text) = s
            .turn(|t| {
                let space = Constraints::new(20 * 64, 400 * 64);
                let scroller = site(&[
                    (StylePropId::DISPLAY, StyleValue::Display(display)),
                    (StylePropId::WIDTH, px(20)),
                    SCROLL,
                ]);
                let scroller = t.layout_node("", None, LayoutKind::Container, space, scroller)?;
                let text = site(&[size[0], size[1], size[2], NOWRAP]);
                let text = t.layout_node("abcd", Some(scroller), LayoutKind::Text, NONE, text)?;
                Ok((scroller, text))
            })
            .unwrap();
        let extent = |s: &CoreSession| {
            let scroll = s.layout_extended(scroller).unwrap().scroll().unwrap();
            [scroll.overflow_width, scroll.overflow_height].map(|v| v / 64)
        };
        // A character is 8 px wide and a line 16 px high.
        assert_eq!(extent(&s), [32, 16]);
        for (label, width) in [("ab", 20), ("abcdef", 48), ("abc", 24)] {
            s.turn(|t| t.set_text(text, label)).unwrap();
            assert_eq!(extent(&s), [width, 16], "{label} in {display:?}");
        }
    }
}

/// A field's sample is measured at the width it is offered: with the monospace grid and
/// a 16 px font the 20-character sample takes four lines at 40 px and one at 160 px, so
/// a field restyled from 40 px wide to 160 is 16 px high, as a fresh session lays it
/// out.
#[test]
fn a_field_is_measured_again_at_a_new_width() {
    let wide = |width: i32| site(&[(StylePropId::WIDTH, px(width))]);
    let mount = |s: &mut CoreSession, width: i32| {
        let space = Constraints::new(800 * 64, 600 * 64);
        s.turn(|t| {
            let p = t.layout_node("", None, LayoutKind::Container, space, site(&[]))?;
            t.layout_node("", Some(p), LayoutKind::Field, NONE, wide(width))
        })
        .unwrap()
    };
    let mut kept = session();
    let f = mount(&mut kept, 40);
    assert_eq!(rect(&kept, f), in_px(0, 0, 40, 64));
    kept.turn(|t| t.set_layout_style(f, wide(160))).unwrap();
    let mut fresh = session();
    let g = mount(&mut fresh, 160);
    assert_eq!(
        (rect(&kept, f), rect(&fresh, g)),
        (in_px(0, 0, 160, 16), in_px(0, 0, 160, 16))
    );
}

/// A root button box of automatic width holding a 30-wide box, in a viewport 400 wide,
/// takes its contents' width as it does under a 400-wide block: its solver places it in
/// its viewport, a block. So too when it is restyled, and when its parent is removed
/// and it becomes a root.
#[test]
fn a_root_button_box_reads_its_viewport_as_its_parent() {
    let space = Constraints::new(400 * 64, 600 * 64);
    let inner = || site(&[(StylePropId::WIDTH, px(30)), (StylePropId::HEIGHT, px(10))]);
    let mut s = session();
    let (button, other) = s
        .turn(|t| {
            let none = StyleSite::default();
            let button = t.layout_node("", None, LayoutKind::ButtonBox, space, none.clone())?;
            t.layout_node("", Some(button), LayoutKind::Container, NONE, inner())?;
            let flex = site(&[(StylePropId::DISPLAY, StyleValue::Display(Display::Flex))]);
            let holder = t.layout_node("", None, LayoutKind::Container, space, flex)?;
            let other = t.layout_node("", Some(holder), LayoutKind::ButtonBox, NONE, none)?;
            t.layout_node("", Some(other), LayoutKind::Container, NONE, inner())?;
            t.remove(holder)?;
            t.constrain_root(other, space)?;
            Ok((button, other))
        })
        .unwrap();
    assert_eq!(rect(&s, button).width, 30 * 64);
    assert_eq!(rect(&s, other).width, 30 * 64);
    let padded = site(&[(StylePropId::PADDING, px(1))]);
    s.turn(|t| t.set_layout_style(button, padded)).unwrap();
    assert_eq!(rect(&s, button).width, 32 * 64);
}

/// A native button's caption is no box of the solvers; when only the button is removed
/// the core makes the caption a root, and the driver lays it out as one: a 30 by 10
/// text, as a fresh root of the same text is. A caption holding a caption brings it
/// along as its child.
#[test]
fn a_caption_left_by_its_removed_button_is_laid_out_as_a_root() {
    let sized = || site(&[(StylePropId::WIDTH, px(30)), (StylePropId::HEIGHT, px(10))]);
    let space = Constraints::new(400 * 64, 600 * 64);
    let mut s = session();
    let (button, caption, nested) = s
        .turn(|t| {
            let none = StyleSite::default();
            let button = t.layout_node("", None, LayoutKind::Button, space, none.clone())?;
            let caption = t.layout_node("ok", Some(button), LayoutKind::Text, NONE, sized())?;
            let holder = t.layout_node("", Some(button), LayoutKind::Container, NONE, none)?;
            let nested = t.layout_node("ok", Some(holder), LayoutKind::Text, NONE, sized())?;
            Ok((button, caption, nested))
        })
        .unwrap();
    s.turn(|t| t.remove(button)).unwrap();
    let mut fresh = session();
    let alone = fresh
        .turn(|t| t.layout_node("ok", None, LayoutKind::Text, NONE, sized()))
        .unwrap();
    assert_eq!(rect(&fresh, alone), in_px(0, 0, 30, 10));
    assert_eq!(rect(&s, caption), rect(&fresh, alone));
    assert_eq!(rect(&s, nested), in_px(0, 0, 30, 10));
}

/// Single-chain Tier-2 boot (`LLP 1236.000` D1): a Tier-2 Contract plan combining
/// `grid-template-columns`, `calc(12px + env(safe-area-inset-bottom))`, dynamic
/// `min(100px, 50vw)`, bound `text-wrap=(bal ? "balance" : "auto")`, `<time>`
/// reservation, and Arabic RTL text boots and lays out cleanly through the ONE
/// `driver -> attach_shaper -> grid -> math -> typography` pipeline.
#[cfg(exact_tier2_text)]
#[test]
fn single_chain_tier2_boot_grid_math_env_bound_wrap_time_and_rtl() {
    use exact_core::layout_seam::SessionInputs;
    use exact_core_plan::{Admitted, StyleColumn};
    use exact_layout::{DeterministicShaper, Shaper};
    use exact_plan::ActionsId;

    let src = r#"
component App
  state bal = true
  state eventAt = 1796774400000
  action toggle
    bal = !bal
  view
    view display="grid" grid-template-columns="120px 1fr" padding-bottom="calc(12px + env(safe-area-inset-bottom))" width="100%"
      view width="min(100px, 50vw)" height=40 testId="math-box"
      view testId="col-right"
        text "Balanced headlines avoid an awkward short orphan word across widths." text-wrap=(bal ? "balance" : "auto") testId="bound-wrap"
        text "يدعم المحرك تشكيل النصوص العربية من اليمين إلى اليسار" direction="rtl" testId="rtl-text"
        time datetime=eventAt format="relative" testId="live-time"
"#;
    let plan = exact_plan::Plan::decode(&contract::compile(src).unwrap().encode()).unwrap();
    assert!(exact_core_plan::needs_tier2_text(&plan));

    let links = exact_core_link::dynamic(StyleColumn::Web);
    let admitted = Admitted::<true, { u32::MAX }>::new(plan, links).unwrap();
    let shaper: Rc<RefCell<dyn Shaper>> = Rc::new(RefCell::new(DeterministicShaper::default()));

    // Dynamic host supplies driver_all_with_inline via driver_instance and STILL receives
    // grid.configure + math + typography in the single pipeline.
    let mut inputs = SessionInputs::with_column(1, 0).unwrap();
    inputs.insets = [0, 0, 20 * 64, 0]; // bottom safe-area inset = 20px
    inputs.driver_instance = Some(exact_core_layout::driver_all_with_inline(shaper.clone()));
    let mut session = admitted
        .boot(inputs, Constraints::new(360 * 64, 600 * 64), "/", 0.0)
        .unwrap();

    // 1. Grid columns installed (`grid.configure` ran!): second column starts at x == 120px.
    let right_id = session.target("col-right").expect("col-right");
    let right_rect = session.core().layout_output(right_id).unwrap().rect;
    assert_eq!(
        right_rect.x,
        120 * 64,
        "grid-template-columns must place col-right at 120px"
    );
    assert_eq!(
        right_rect.width,
        240 * 64,
        "1fr second track must span 360 - 120 = 240px"
    );

    // 2. Dynamic math + env(safe-area-inset-bottom) resolved (`math` decorator ran!).
    let math_id = session.target("math-box").expect("math-box");
    assert_eq!(
        session.core().layout_output(math_id).unwrap().rect.width,
        100 * 64,
        "min(100px, 50vw) at 360px viewport must resolve to 100px"
    );
    let root_id = session.reader().node_at(0).unwrap().id;
    let root_h = session.core().layout_output(root_id).unwrap().rect.height;
    let content_bottom = right_rect.y + right_rect.height;
    assert!(
        root_h >= content_bottom + 32 * 64,
        "padding-bottom calc(12px + 20px inset) must add 32px: root_h={} content_bottom={}",
        root_h / 64,
        content_bottom / 64
    );

    // 3. Bound `text-wrap=(bal ? "balance" : "auto")` toggles cleanly and produces EXGL glyph lines.
    let wrap_id = session.target("bound-wrap").expect("bound-wrap");
    assert_eq!(
        session
            .core()
            .computed_style(wrap_id)
            .unwrap()
            .typography()
            .text_wrap_style,
        1
    );
    assert!(
        session.core().glyph_lines(wrap_id).is_some(),
        "Tier-2 bound-wrap text must emit EXGL glyph lines"
    );
    session.action(ActionsId(0), &[]).unwrap();
    assert_eq!(
        session
            .core()
            .computed_style(wrap_id)
            .unwrap()
            .typography()
            .text_wrap_style,
        0
    );
    assert!(session.core().glyph_lines(wrap_id).is_some());

    // 4. Arabic RTL + live `<time>` reservation both emit Tier-2 EXGL glyph lines cleanly.
    let rtl_id = session.target("rtl-text").expect("rtl-text");
    assert!(session.core().glyph_lines(rtl_id).is_some());
    let time_id = session.target("live-time").expect("live-time");
    assert!(
        session.core().glyph_lines(time_id).is_some(),
        "<time> with reservation must stay on Tier-2 inline pipeline"
    );

    // 5. Same plan booted via `shaper_attach` on a `driver_grid_tier2` factory (as generated
    // Tier-2 products do) produces identical grid + RTL + glyph-lines layout!
    let mut prod_links = links;
    prod_links.layout = Some(exact_core_layout::driver_grid_tier2);
    let prod_admitted = Admitted::<true, { u32::MAX }>::new(admitted.plan(), prod_links).unwrap();
    let mut prod_inputs = SessionInputs::with_column(2, 0).unwrap();
    prod_inputs.insets = [0, 0, 20 * 64, 0];
    prod_inputs.shaper_attach = Some(Box::new(move |d| {
        exact_core_layout::attach_shaper(d, shaper)
    }));
    let prod_session = prod_admitted
        .boot(prod_inputs, Constraints::new(360 * 64, 600 * 64), "/", 0.0)
        .unwrap();
    let prod_right = prod_session.target("col-right").unwrap();
    assert_eq!(
        prod_session.core().layout_output(prod_right).unwrap().rect,
        right_rect
    );
    let prod_rtl = prod_session.target("rtl-text").unwrap();
    assert!(prod_session.core().glyph_lines(prod_rtl).is_some());
}

#[test]
fn sticky_position_preserves_sticky_style_insets_and_constraints_without_relative_shift() {
    use exact_layout::LayoutTree as _;

    let mut driver = exact_core_layout::inspectable_driver();
    let root = SlotId {
        slot: 0,
        generation: 1,
    };
    let scroll = SlotId {
        slot: 1,
        generation: 1,
    };
    let section = SlotId {
        slot: 2,
        generation: 1,
    };
    let sticky = SlotId {
        slot: 3,
        generation: 1,
    };
    let body = SlotId {
        slot: 4,
        generation: 1,
    };

    let mut root_style = ComputedStyle::default();
    root_style.width = px(200);
    root_style.height = px(200);

    let mut scroll_style = ComputedStyle::default();
    scroll_style.width = px(200);
    scroll_style.height = px(100);
    scroll_style.overflow[1] = 2; // Overflow::Scroll

    let mut section_style = ComputedStyle::default();
    section_style.height = px(300);

    let mut sticky_style = ComputedStyle::default();
    sticky_style.position = 3; // position: sticky
    sticky_style.insets[0] = px(12); // top: 12px
    sticky_style.height = px(32);

    let mut body_style = ComputedStyle::default();
    body_style.height = px(200);

    driver.begin();
    assert!(driver
        .mount(
            root,
            None,
            LayoutKind::Container,
            &root_style,
            "",
            Some(Constraints::new(200 * 64, 200 * 64)),
        )
        .unwrap());
    assert!(driver
        .mount(
            scroll,
            Some(root),
            LayoutKind::Scroll,
            &scroll_style,
            "",
            None,
        )
        .unwrap());
    assert!(driver
        .mount(
            section,
            Some(scroll),
            LayoutKind::Container,
            &section_style,
            "",
            None,
        )
        .unwrap());
    assert!(driver
        .mount(
            sticky,
            Some(section),
            LayoutKind::Container,
            &sticky_style,
            "",
            None,
        )
        .unwrap());
    assert!(driver
        .mount(
            body,
            Some(section),
            LayoutKind::Container,
            &body_style,
            "",
            None,
        )
        .unwrap());
    let mut deltas = Vec::new();
    let text = TextSource::default();
    driver
        .flush_sync(&text, &mut |d| {
            deltas.push(d);
            Ok(())
        })
        .unwrap();
    while !driver.commit() {}

    // At scroll 0, `position: sticky; top: 12px` keeps its normal-flow origin (not shifted by
    // `position: relative` top: 12px).
    let sticky_rect = deltas
        .iter()
        .rfind(|d| d.id == sticky)
        .expect("sticky delta")
        .rect;
    assert_eq!(sticky_rect, in_px(0, 0, 200, 32));

    // Its solver style keeps `Position::Sticky` and its authored `top: 12px` inset so
    // `LayoutJob::sticky_constraints` projects the real constraint and scroll offset.
    let (job, key) = driver.solver_box(sticky).expect("sticky solver box");
    let solved_style = job.tree().style(key);
    assert_eq!(solved_style.position, exact_layout::Position::Sticky);
    assert_eq!(
        solved_style.inset,
        [
            exact_layout::LengthValue::Px(12.),
            exact_layout::LengthValue::Auto,
            exact_layout::LengthValue::Auto,
            exact_layout::LengthValue::Auto,
        ]
    );

    let constraints = job
        .sticky_constraints(
            exact_layout::LayoutSize {
                width: exact_layout::LayoutUnit::from_raw(200 * 64),
                height: exact_layout::LayoutUnit::from_raw(200 * 64),
            },
            exact_layout::LayoutPoint::default(),
        )
        .unwrap();
    let c = constraints
        .get(&key)
        .expect("sticky constraint must be projected for sticky box");
    assert_eq!(
        c.insets[0],
        Some(exact_layout::LayoutUnit::from_raw(12 * 64))
    );
    // Scrolling down 50px pins the sticky header to `scroll.y + top = 62px`.
    let offset = c.offset(exact_layout::LayoutPoint {
        x: exact_layout::LayoutUnit::ZERO,
        y: exact_layout::LayoutUnit::from_raw(50 * 64),
    });
    assert_eq!(offset.y, exact_layout::LayoutUnit::from_raw(62 * 64));

    // A sticky box inside a flex container and a grid container also preserves normal-flow
    // layout without applying a `position: relative` offset, while projecting sticky constraints.
    for (display, extra_rule) in [
        (Display::Flex, Some(FlexDirection::Column)),
        (Display::Grid, None),
    ] {
        let mut d = exact_core_layout::inspectable_driver();
        let mut container_style = ComputedStyle::default();
        container_style.display = display;
        if let Some(dir) = extra_rule {
            container_style.flex_direction = dir;
        }
        container_style.height = px(300);

        d.begin();
        assert!(d
            .mount(
                root,
                None,
                LayoutKind::Container,
                &root_style,
                "",
                Some(Constraints::new(200 * 64, 200 * 64)),
            )
            .unwrap());
        assert!(d
            .mount(
                scroll,
                Some(root),
                LayoutKind::Scroll,
                &scroll_style,
                "",
                None
            )
            .unwrap());
        assert!(d
            .mount(
                section,
                Some(scroll),
                LayoutKind::Container,
                &container_style,
                "",
                None,
            )
            .unwrap());
        assert!(d
            .mount(
                sticky,
                Some(section),
                LayoutKind::Container,
                &sticky_style,
                "",
                None,
            )
            .unwrap());
        assert!(d
            .mount(
                body,
                Some(section),
                LayoutKind::Container,
                &body_style,
                "",
                None,
            )
            .unwrap());
        let mut out = Vec::new();
        d.flush_sync(&text, &mut |delta| {
            out.push(delta);
            Ok(())
        })
        .unwrap();
        while !d.commit() {}
        let r = out.iter().rfind(|delta| delta.id == sticky).unwrap().rect;
        assert_eq!(r, in_px(0, 0, 200, 32), "display {display:?}");
        let (job, key) = d.solver_box(sticky).unwrap();
        assert_eq!(
            job.tree().style(key).position,
            exact_layout::Position::Sticky
        );
        let sc = job
            .sticky_constraints(
                exact_layout::LayoutSize {
                    width: exact_layout::LayoutUnit::from_raw(200 * 64),
                    height: exact_layout::LayoutUnit::from_raw(200 * 64),
                },
                exact_layout::LayoutPoint::default(),
            )
            .unwrap();
        assert_eq!(
            sc[&key].insets[0],
            Some(exact_layout::LayoutUnit::from_raw(12 * 64))
        );
    }

    // A sticky box holding an absolutely positioned child still acts as its containing block.
    let mut d = exact_core_layout::inspectable_driver();
    let abs = SlotId {
        slot: 5,
        generation: 1,
    };
    let mut abs_style = ComputedStyle::default();
    abs_style.position = 2; // position: absolute
    abs_style.insets[3] = px(7); // left: 7px
    abs_style.insets[0] = px(5); // top: 5px
    abs_style.width = px(20);
    abs_style.height = px(10);

    d.begin();
    assert!(d
        .mount(
            root,
            None,
            LayoutKind::Container,
            &root_style,
            "",
            Some(Constraints::new(200 * 64, 200 * 64)),
        )
        .unwrap());
    assert!(d
        .mount(
            scroll,
            Some(root),
            LayoutKind::Scroll,
            &scroll_style,
            "",
            None
        )
        .unwrap());
    assert!(d
        .mount(
            section,
            Some(scroll),
            LayoutKind::Container,
            &section_style,
            "",
            None,
        )
        .unwrap());
    assert!(d
        .mount(
            sticky,
            Some(section),
            LayoutKind::Container,
            &sticky_style,
            "",
            None,
        )
        .unwrap());
    assert!(d
        .mount(
            abs,
            Some(sticky),
            LayoutKind::Container,
            &abs_style,
            "",
            None
        )
        .unwrap());
    let mut out = Vec::new();
    d.flush_sync(&text, &mut |delta| {
        out.push(delta);
        Ok(())
    })
    .unwrap();
    while !d.commit() {}
    let abs_rect = out.iter().rfind(|delta| delta.id == abs).unwrap().rect;
    assert_eq!(abs_rect, in_px(7, 5, 20, 10));
}

fn tier2_session(plan: exact_plan::Plan) -> exact_core_plan::Session<true, { u32::MAX }> {
    use exact_core_plan::{Admitted, StyleColumn};
    assert!(exact_core_link::plan_needs_tier2_text(&plan));
    let mut links = exact_core_link::dynamic(StyleColumn::Web);
    links.layout = Some(|| {
        let shaper = Rc::new(RefCell::new(exact_layout::DeterministicShaper::default()));
        exact_core_layout::attach_shaper(exact_core_layout::driver_flex_buttons_tier2(), shaper)
            .unwrap()
    });
    Admitted::<true, { u32::MAX }>::new(plan, links)
        .unwrap()
        .boot(1, Constraints::new(390 * 64, 844 * 64), "/", 0.0)
        .unwrap()
}

#[test]
fn tier2_reveals_a_button_with_sized_labels() {
    use exact_plan::EventKind;

    let plan = contract::compile(
        r#"component App:
  state show = false
  action reveal:
    show = true
  view:
    column:
      text "Heading" overflow-wrap="anywhere"
      button "Reveal" press=reveal testId="reveal"
      if show:
        button appearance="none" display="flex" testId="card":
          row:
            text "Item" flex=1
            text "A" width=18 testId="tag"
        button width="100%" padding=12 box-sizing="border-box":
          column width="100%" align-items="flex-start":
            text "Item"
            text "A long note" width="50%" white-space="nowrap" overflow="hidden" text-overflow="ellipsis" testId="note"
        button width="100%" appearance="none":
          row gap=8 align-items="center" width="100%":
            column flex=1 min-width=0 align-items="flex-start":
              text "Name"
              text "from a branch with a long name" width="100%" white-space="nowrap" overflow="hidden" text-overflow="ellipsis" testId="from"
            view width=22 height=10
        row align-items="baseline":
          view testId="shifted-item":
            button appearance="none" display="flex" position="relative" top=4 overflow="hidden" testId="shifted":
              text "Shifted"
          text "A" padding-top=10 testId="shifted-beside"
        row align-items="baseline":
          view testId="still-item":
            button appearance="none" display="flex" testId="still":
              text "Still"
          text "A" padding-top=10 testId="still-beside"
"#,
    )
    .unwrap();
    let mut session = tier2_session(plan);
    assert!(session.target("card").is_none());
    let reveal = session.target("reveal").unwrap();
    session.dispatch(reveal, EventKind::Press, None).unwrap();
    let card = rect(session.core(), session.target("card").unwrap());
    let tag = session.target("tag").unwrap();
    assert!(card.width > 0 && card.height > 0);
    let note = session.target("note").unwrap();
    let from = session.target("from").unwrap();
    let labels = [(tag, 18), (note, (390 - 2 * 12) / 2), (from, 390 - 8 - 22)];
    for (label, width) in labels {
        assert_eq!(rect(session.core(), label).width, width * 64);
        assert!(session.core().glyph_lines(label).is_some());
    }
    // The button stands below the padding of the text beside it. A shift moves it from there
    // and leaves the row's baseline.
    let y = |id| rect(session.core(), session.target(id).unwrap()).y;
    let below = |button, item, beside| y(item) + y(button) - y(beside);
    let still = below("still", "still-item", "still-beside");
    assert_eq!(still, 10 * 64);
    assert_eq!(
        below("shifted", "shifted-item", "shifted-beside"),
        still + 4 * 64
    );
}

#[test]
fn tile_caption_uses_its_own_positioned_button_in_a_row() {
    let mut s = CoreSession::new(1);
    let shaper = Rc::new(RefCell::new(exact_layout::DeterministicShaper::default()));
    s.set_layout_driver(Some(exact_core_layout::driver_all_with_inline(shaper)));
    let tile = |width| {
        site(&[
            (StylePropId::WIDTH, width),
            (StylePropId::HEIGHT, px(96)),
            (StylePropId::POSITION, StyleValue::Keyword(1)),
        ])
    };
    let (button, caption) = s
        .turn(|t| {
            let row = t.layout_node(
                "",
                None,
                LayoutKind::Container,
                Constraints::new(360 * 64, 100 * 64),
                site(&[
                    (StylePropId::DISPLAY, StyleValue::Display(Display::Flex)),
                    (
                        StylePropId::FLEX_DIRECTION,
                        StyleValue::FlexDirection(FlexDirection::Row),
                    ),
                ]),
            )?;
            t.layout_node(
                "",
                Some(row),
                LayoutKind::Container,
                NONE,
                site(&[(StylePropId::WIDTH, px(90))]),
            )?;
            let button = t.layout_node("", Some(row), LayoutKind::ButtonBox, NONE, tile(px(90)))?;
            let caption = t.layout_node(
                "Cell",
                Some(button),
                LayoutKind::Text,
                NONE,
                site(&[
                    (StylePropId::POSITION, StyleValue::Keyword(2)),
                    (StylePropId::LEFT, px(4)),
                    (StylePropId::TOP, px(6)),
                ]),
            )?;
            Ok((button, caption))
        })
        .unwrap();
    assert_eq!(rect(&s, button), in_px(90, 0, 90, 96));
    let label = rect(&s, caption);
    assert_eq!((label.x, label.y), (4 * 64, 6 * 64));
    assert!(label.width > 0 && label.height > 0);
    assert!(s.glyph_lines(caption).is_some());
    // The viewport places the caption of a static button.
    let unpositioned = site(&[(StylePropId::WIDTH, px(90)), (StylePropId::HEIGHT, px(96))]);
    s.turn(|t| t.set_layout_style(button, unpositioned))
        .unwrap();
    let label = rect(&s, caption);
    assert_eq!((label.x, label.y), ((4 - 90) * 64, 6 * 64));
}

#[test]
fn tile_caption_recomputes_its_percentage_from_the_button() {
    let mut s = CoreSession::new(1);
    let shaper = Rc::new(RefCell::new(exact_layout::DeterministicShaper::default()));
    s.set_layout_driver(Some(exact_core_layout::driver_all_with_inline(shaper)));
    let tile = |width| site(&[(StylePropId::WIDTH, width), (StylePropId::HEIGHT, px(96))]);
    let (button, caption) = s
        .turn(|t| {
            let button = t.layout_node(
                "",
                None,
                LayoutKind::ButtonBox,
                Constraints::new(360 * 64, 120 * 64),
                tile(px(160)),
            )?;
            let caption = t.layout_node(
                "One two three",
                Some(button),
                LayoutKind::Text,
                NONE,
                site(&[(StylePropId::WIDTH, StyleValue::Percent(5000))]),
            )?;
            Ok((button, caption))
        })
        .unwrap();
    assert_eq!(rect(&s, caption).width, 80 * 64);
    s.turn(|t| t.set_layout_style(button, tile(px(100))))
        .unwrap();
    assert_eq!(rect(&s, caption).width, 50 * 64);
    // An automatic button fits the text, and the caption takes its share of that width.
    s.turn(|t| t.set_layout_style(button, tile(StyleValue::Auto)))
        .unwrap();
    assert_eq!(rect(&s, caption).width * 2, rect(&s, button).width);
}

/// An absolute box too large for the space between its insets can reach past the bottom of
/// the viewport, which scrolls there, but not past its top. The numbers are Chromium's.
#[test]
fn an_absolute_box_overflows_the_viewport_only_where_it_scrolls() {
    // Keywords of `align-self` and `position`.
    let [start, end, center] = [2, 3, 4];
    let absolute = StyleValue::Keyword(2);
    let cases = [
        (start, 160, 20),
        (center, 100, 10),
        (center, 160, 0),
        (end, 100, 0),
    ];
    for (align, height, y) in cases {
        let mut s = session();
        let style = site(&[
            (StylePropId::POSITION, absolute.clone()),
            (StylePropId::ALIGN_SELF, StyleValue::Keyword(align)),
            (StylePropId::HEIGHT, px(height)),
            (StylePropId::TOP, px(20)),
            (StylePropId::BOTTOM, px(0)),
        ]);
        let child = s
            .turn(|t| {
                let space = Constraints::new(240 * 64, 100 * 64);
                let flex = site(&[(StylePropId::DISPLAY, StyleValue::Display(Display::Flex))]);
                let root = t.layout_node("", None, LayoutKind::Container, space, flex)?;
                t.layout_node("", Some(root), LayoutKind::Container, NONE, style)
            })
            .unwrap();
        assert_eq!(rect(&s, child).y, y * 64, "{align} {height}");
    }
}
