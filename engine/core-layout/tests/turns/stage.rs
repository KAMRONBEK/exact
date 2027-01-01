//! The core's layout driver over one page, called as the core calls it in a turn.
use exact_core::layout_seam::{Constraints, LayoutDelta, LayoutDriver, LayoutKind, TextSource};
use exact_core::style_ir::{self, ComputedStyle, StyleValue};
use exact_core::SlotId;
use exact_core_layout::CoreLayoutDriver;
use exact_layout::*;

const ROWS: u32 = 40;
/// The children of the box whose unmount takes several calls.
const WIDE: u32 = 150;

pub fn viewport(width: i32) -> Constraints {
    Constraints::new(width * 64, 844 * 64)
}

fn px(n: i32) -> StyleValue {
    StyleValue::Length(n * 64)
}

/// A flex row of a fixed size: a boundary that holds when its text changes.
fn row(padding: i32) -> ComputedStyle {
    let mut s = ComputedStyle::default();
    s.display = style_ir::Display::Flex;
    (s.width, s.height) = (px(200), px(24));
    s.padding[0] = px(padding);
    s
}

pub struct Stage {
    pub driver: CoreLayoutDriver,
    pub root: SlotId,
    pub rows: Vec<SlotId>,
    pub texts: Vec<SlotId>,
    pub wide: SlotId,
    pub kids: Vec<SlotId>,
    /// A button, and the caption in it.
    pub button: SlotId,
    pub caption: SlotId,
    next: u32,
}

impl Stage {
    /// Every box mounted and laid out in a turn kept.
    pub fn new() -> Stage {
        let mut stage = Stage {
            driver: exact_core_layout::inspectable_driver(),
            root: SlotId::initial(1),
            rows: vec![],
            texts: vec![],
            wide: SlotId::initial(1),
            kids: vec![],
            button: SlotId::initial(1),
            caption: SlotId::initial(1),
            next: 1,
        };
        stage.driver.begin();
        let plain = ComputedStyle::default();
        stage.root = stage.mount(None, LayoutKind::Container, &plain, "");
        let page = stage.root;
        for at in 0..ROWS {
            let above = stage.mount(Some(page), LayoutKind::Container, &row(0), "");
            let text = stage.mount(Some(above), LayoutKind::Text, &plain, &format!("{at}"));
            stage.rows.push(above);
            stage.texts.push(text);
        }
        stage.wide = stage.mount(Some(page), LayoutKind::Container, &plain, "");
        for _ in 0..WIDE {
            let kid = stage.mount(Some(stage.wide), LayoutKind::Container, &row(1), "");
            stage.kids.push(kid);
        }
        stage.button = stage.mount(Some(page), LayoutKind::Button, &plain, "");
        stage.caption = stage.mount(Some(stage.button), LayoutKind::Text, &plain, "press");
        stage.flush(1);
        while !stage.driver.commit_step(&mut Budget::new(1)) {}
        stage.driver.settle();
        stage
    }

    pub fn mount(
        &mut self,
        parent: Option<SlotId>,
        kind: LayoutKind,
        style: &ComputedStyle,
        text: &str,
    ) -> SlotId {
        let id = SlotId::initial(self.next);
        self.next += 1;
        let offer = parent.is_none().then(|| viewport(390));
        while !self
            .driver
            .mount(id, parent, kind, style, text, offer)
            .unwrap()
        {}
        id
    }

    /// The flush's deltas, each poll offered `units`.
    pub fn flush(&mut self, units: u32) -> Vec<LayoutDelta> {
        self.flush_until(units, usize::MAX).expect("the flush ends")
    }

    /// What a flush is charged.
    pub fn charged(&mut self) -> (Vec<LayoutDelta>, u32) {
        let (text, slices) = (TextSource::default(), LayoutCheckpoints::default());
        let (mut deltas, mut budget) = (vec![], Budget::new(u32::MAX));
        let mut emit = |delta| {
            deltas.push(delta);
            Ok(())
        };
        let mut work = Box::pin(self.driver.flush_at(&text, &mut emit, &slices));
        while !matches!(
            slices.poll(work.as_mut(), &mut budget),
            std::task::Poll::Ready(Ok(_))
        ) {}
        drop(work);
        (deltas, u32::MAX - budget.remaining)
    }

    /// `flush`, dropped after `limit` polls where it has not answered by then.
    pub fn flush_until(&mut self, units: u32, limit: usize) -> Option<Vec<LayoutDelta>> {
        let (text, slices) = (TextSource::default(), LayoutCheckpoints::default());
        let mut deltas = vec![];
        let mut emit = |delta| {
            deltas.push(delta);
            Ok(())
        };
        let mut work = Box::pin(self.driver.flush_at(&text, &mut emit, &slices));
        let answer =
            (0..limit).find_map(
                |_| match slices.poll(work.as_mut(), &mut Budget::new(units)) {
                    std::task::Poll::Ready(answer) => Some(answer),
                    std::task::Poll::Pending => None,
                },
            );
        drop(work);
        answer.map(|stats| {
            stats.expect("the flush is laid out");
            deltas
        })
    }

    /// The unmount of a box, polled to its end as the core does.
    pub fn unmount(&mut self, slot: SlotId) {
        while !self.driver.unmount(slot).unwrap() {}
    }

    /// The edits of a turn, one of each kind the core makes.
    pub fn edit(&mut self, turn: usize) {
        let page = self.root;
        self.driver
            .set_text(self.texts[0], "a longer text")
            .unwrap();
        self.driver.set_text(self.caption, "pressed").unwrap();
        for at in 1..ROWS as usize {
            let style = row(1 + turn as i32 + at as i32 % 3);
            self.driver.set_style(self.rows[at], &style).unwrap();
        }
        let added = self.mount(Some(page), LayoutKind::Container, &row(2), "");
        self.mount(
            Some(added),
            LayoutKind::Text,
            &ComputedStyle::default(),
            "new",
        );
        self.driver
            .place_before(added, page, Some(self.rows[2 + turn]))
            .unwrap();
        let kind = [LayoutKind::Container, LayoutKind::Text][turn % 2];
        self.driver.set_kind(self.texts[5], kind).unwrap();
        let width = viewport(400 + turn as i32);
        self.driver.constrain_root(page, width).unwrap();
        self.driver.set_insets([0, 0, 0, 0]).unwrap();
        self.driver
            .set_env(&exact_core::layout_seam::LayoutEnv::default())
            .unwrap();
        self.driver.set_covered(self.texts[5], false).unwrap();
        #[cfg(target_os = "macos")]
        self.driver.set_scroll_gutters(page, [0, 0]).unwrap();
    }

    /// The canonical tree of each box that is a root, by its slot.
    pub fn trees(&self) -> Vec<(SlotId, CanonicalTree)> {
        let slots = (1..self.next).map(SlotId::initial);
        let laid_out = |slot| {
            let (job, key) = self.driver.solver_box(slot)?;
            let parent = job.tree().parent(key)?;
            let id = job.accepted_fragment(match job.tree().parent(parent) {
                None => parent,
                Some(_) => return None,
            })?;
            Some((slot, canonicalize_fragment_tree(job.arena(), id)))
        };
        slots.filter_map(laid_out).collect()
    }

    /// Drops the driver: a step of its owner at a time frees it, and nothing is left.
    pub fn drop_bounded(self) -> usize {
        let (job, _) = self
            .driver
            .solver_box(self.texts[0])
            .expect("a mounted box");
        let arena = job.arena().clone();
        let (owner, freed) = super::heap::freed(|| self.driver.retire());
        assert!(freed <= 64, "retire frees {freed} blocks");
        let steps = super::drops::drained(owner);
        assert_eq!(arena.fragment_count(), 0, "fragments of no job are left");
        steps
    }
}

#[cfg(all(
    exact_native,
    any(not(exact_core_product), all(exact_hint_size, exact_field_sizing))
))]
#[test]
fn growing_hint_rolls_back_and_releases_its_last_reservation() {
    use exact_core::style_ir::{StyleOperand, StylePropId};

    let mut session = exact_core::CoreSession::new(1);
    session.set_layout_factory(Some(exact_core_layout::driver_all_without_inline));
    let space = Constraints::new(6400, 6400);
    let id = session
        .turn(|turn| {
            let id = turn.layout_node("", None, LayoutKind::TextArea, space, Default::default())?;
            turn.set_style_value(
                id,
                StylePropId::FIELD_SIZING,
                Some(StyleOperand::Value(StyleValue::Keyword(1))),
            )?;
            Ok(id)
        })
        .unwrap();
    let mut stage = Stage::new();
    stage.driver.begin();
    let style = session.computed_style(id).unwrap();
    let field = stage.mount(Some(stage.root), LayoutKind::TextArea, &style, "");
    stage.driver.set_hint_size(field, Some(12)).unwrap();
    stage
        .driver
        .set_text_reservation(field, Some("A\nB\nC"))
        .unwrap();
    stage.flush(1);
    while !stage.driver.commit_step(&mut Budget::new(1)) {}
    stage.driver.settle();

    let before = stage.driver.state_text();
    stage.driver.begin();
    stage.driver.set_hint_size(field, Some(28)).unwrap();
    assert!(stage.flush(1).iter().any(|delta| delta.id == field));
    stage.driver.set_text_reservation(field, None).unwrap();
    stage.driver.set_hint_size(field, None).unwrap();
    // A second clear must have nothing left to remove or record for undo.
    let cleared = stage.driver.state_text();
    stage.driver.set_text_reservation(field, None).unwrap();
    assert_eq!(stage.driver.state_text(), cleared);
    stage.flush(1);
    while stage.driver.rollback_step(&mut Budget::new(1)).is_none() {}
    assert_eq!(stage.driver.state_text(), before);
}

#[test]
fn text_and_environment_edits_roll_back_together() {
    let mut stage = Stage::new();
    let text = stage.texts[0];
    stage.driver.expect_env_revision(1);
    stage.driver.set_env_revision(1);
    let before = (stage.trees(), stage.driver.state_text());
    stage.driver.begin();
    #[cfg(exact_button_metrics)]
    let symbol = stage.mount(
        Some(stage.button),
        LayoutKind::Image,
        &ComputedStyle::default(),
        "star",
    );
    let driver = &mut stage.driver;
    #[cfg(exact_button_metrics)]
    assert!(driver.set_button_symbol(symbol, "heart").unwrap());
    driver.set_and_retain_style(stage.rows[0], &row(4)).unwrap();
    driver.set_owner(text, None, Some((200 * 64, None)));
    driver.set_view_regions(
        text,
        exact_core::layout_seam::driver::ViewReport {
            generation: 1,
            edges: 1,
            bands: Some([[0; 4]; 4]),
            guide: None,
        },
    );
    driver
        .set_root_font(style_ir::BodyFont::from_points(19.).unwrap())
        .unwrap();
    driver.set_text_reservation(text, Some("0000")).unwrap();
    for page in [1, 2] {
        driver.set_aside(stage.rows[page], true).unwrap();
    }
    while !driver.unmount(stage.rows[2]).unwrap() {}
    assert!(driver.set_markdown(text, true).unwrap());
    #[cfg(any(exact_host_appkit, exact_button_metrics))]
    driver.remeasure_text();
    stage.flush(1);
    let _ = stage.driver.tight_text_width(text, 200 * 64, 1);
    assert_ne!(stage.driver.state_text(), before.1);
    while stage.driver.rollback_step(&mut Budget::new(1)).is_none() {}
    assert!(stage.trees() == before.0);
    assert_eq!(stage.driver.state_text(), before.1);
}

/// A native button with a symbol, whose host reports one size for the whole face.
#[test]
fn a_reported_face_beside_named_titles_rolls_back_with_its_turn() {
    let mut stage = Stage::new();
    stage.driver.set_native_button_sizing(true);
    let style = ComputedStyle::default();
    stage.driver.begin();
    let symbol = stage.mount(
        Some(stage.button),
        LayoutKind::Image,
        &style,
        "symbol:search",
    );
    let named = Some("press\nthe longest title");
    stage
        .driver
        .set_text_reservation(stage.caption, named)
        .unwrap();
    let report = |stage: &mut Stage, size| stage.driver.set_intrinsic_size(symbol, size).unwrap();
    report(&mut stage, Some((90., 34.)));
    stage.flush(1);
    while !stage.driver.commit_step(&mut Budget::new(1)) {}
    stage.driver.settle();
    let before = (stage.trees(), stage.driver.state_text());
    let edits: [&dyn Fn(&mut Stage); 3] = [
        &|stage| report(stage, Some((140., 34.))),
        &|stage| report(stage, None),
        &|stage| while !stage.driver.unmount(symbol).unwrap() {},
    ];
    for (at, edit) in edits.iter().enumerate() {
        stage.driver.begin();
        edit(&mut stage);
        stage.flush(1);
        let state = stage.driver.state_text();
        assert_ne!(state, before.1);
        // Nothing of a face is kept without a report.
        assert_eq!(state.contains("faces [{}]"), at > 0);
        while stage.driver.rollback_step(&mut Budget::new(1)).is_none() {}
        assert!(stage.trees() == before.0);
        assert_eq!(stage.driver.state_text(), before.1);
    }
}

/// A box of a fixed size, one that its insets stretch, and a second child of each.
#[test]
fn a_moved_box_is_laid_out_as_a_restyled_one_and_rolls_back() {
    let placed = |left: i32, stretched: bool| {
        let mut style = ComputedStyle::default();
        style.position = 2;
        style.insets = [px(9), StyleValue::Auto, StyleValue::Auto, px(left)];
        style.height = px(20);
        if stretched {
            style.insets[1] = px(30);
        } else {
            style.width = px(20);
        }
        std::rc::Rc::new(style)
    };
    let laid_out = |direct: bool, undone: bool| {
        let mut stage = Stage::new();
        let page = stage.root;
        stage.driver.begin();
        let boxes = [false, true].map(|stretched| {
            let id = stage.mount(Some(page), LayoutKind::Container, &placed(4, stretched), "");
            stage.mount(Some(id), LayoutKind::Container, &row(0), "");
            let held = stage.driver.set_and_retain_style(id, &placed(5, stretched));
            (id, stretched, held.unwrap().unwrap())
        });
        stage.flush(64);
        while !stage.driver.commit_step(&mut Budget::new(64)) {}
        stage.driver.settle();
        let before = (stage.trees(), stage.driver.state_text());
        stage.driver.begin();
        for (id, stretched, held) in boxes {
            let style = placed(70, stretched);
            // Any other value of the same style proves nothing about the box.
            assert!(!stage
                .driver
                .move_box(id, &held.as_ref().clone(), &style)
                .unwrap());
            if direct {
                assert!(stage.driver.move_box(id, &held, &style).unwrap());
            } else {
                stage.driver.set_style(id, &style).unwrap();
            }
        }
        let deltas = stage.flush(64);
        if undone {
            while stage.driver.rollback_step(&mut Budget::new(64)).is_none() {}
            assert!(stage.trees() == before.0);
            assert_eq!(stage.driver.state_text(), before.1);
        }
        (format!("{deltas:?}"), stage.trees())
    };
    let (moved, restyled) = (laid_out(true, false), laid_out(false, false));
    assert_eq!(moved.0, restyled.0);
    assert!(moved.1 == restyled.1);
    laid_out(true, true);
}
