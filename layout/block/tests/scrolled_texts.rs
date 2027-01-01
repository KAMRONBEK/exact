//! Rows of a scroller that hold texts which the block solver breaks into lines. An edit of one
//! leaves the others, and a row that follows the height of the port follows it after edits too.
#![forbid(unsafe_code)]
use crate::common::{block, px, registry, sized, space};
use exact_layout::*;
use exact_layout_block::BlockFrame;
use std::{cell::RefCell, rc::Rc};

/// The least number of rows from which the others are not looked at.
const FEW: usize = 8;

#[derive(Clone)]
enum Content {
    Boxes(Vec<Part>),
    Words(usize),
    /// A text with a limit on its lines.
    Limited(usize),
    Measured(Rc<dyn MeasureLeaf>),
}

#[derive(Clone)]
struct Part(BoxStyle, Content);

/// As wide as it is high when its height is given, like a text in letters that fit it.
struct Fitted;

impl MeasureLeaf for Fitted {
    fn measure(&self, known: [Option<LayoutUnit>; 2]) -> Result<LeafMetrics, LeafFailure> {
        let high = known[1].unwrap_or(px(10));
        let mut metrics = LeafMetrics::fixed([known[0].unwrap_or(high), high]);
        metrics.contributions = [MinMaxSizes::fixed(high), MinMaxSizes::fixed(px(10))];
        Ok(metrics)
    }
}

fn picture() -> Part {
    let size = LeafMetrics::fixed([px(20), px(15)]);
    Part(block(), Content::Measured(Rc::new(size)))
}

fn words(count: usize) -> String {
    vec!["ab"; count].join(" ")
}

fn display(display: Display) -> BoxStyle {
    BoxStyle { display, ..block() }
}

fn column() -> BoxStyle {
    BoxStyle {
        flex_direction: FlexDirection::Column,
        ..display(Display::Flex)
    }
}

fn high(height: LengthValue) -> BoxStyle {
    let mut s = block();
    s.size[1] = height;
    s
}

fn text() -> Part {
    Part(block(), Content::Words(2))
}

/// Rows that are as high as their content in a port of any height.
fn standing() -> Vec<(&'static str, Part)> {
    let holding = |s, parts| Part(s, Content::Boxes(parts));
    let mut padded = block();
    padded.padding = [LengthValue::Px(3.); 4];
    let mut narrow = block();
    narrow.size[0] = LengthValue::Percent(0.9);
    vec![
        ("text", text()),
        ("narrow text", Part(narrow, Content::Words(2))),
        ("limited text", Part(block(), Content::Limited(2))),
        ("block", holding(padded, vec![text(), text()])),
        ("column", holding(column(), vec![text(), text()])),
        (
            "row",
            holding(display(Display::Flex), vec![picture(), text()]),
        ),
        (
            "grid",
            holding(display(Display::Grid), vec![text(), text()]),
        ),
    ]
}

/// Rows that are as high as the port says.
fn following() -> Vec<(&'static str, Part)> {
    let part = LengthValue::Percent(0.5);
    let stretched = LengthValue::Keyword(SizeKeyword::Stretch);
    let (mut least, mut flex) = (block(), column());
    least.min_size[1] = part;
    flex.size[1] = part;
    let mut grid = display(Display::Grid);
    grid.size[1] = part;
    let (own, boxes) = (Content::Words(2), Content::Boxes(vec![text(), text()]));
    vec![
        ("part", Part(high(part), own.clone())),
        ("stretched", Part(high(stretched), own.clone())),
        ("least", Part(least, own)),
        ("column", Part(flex, boxes.clone())),
        ("grid", Part(grid, boxes)),
        (
            "fitted",
            Part(high(part), Content::Measured(Rc::new(Fitted))),
        ),
    ]
}

#[derive(Clone)]
struct Page {
    height: f32,
    /// Lines so low that they reach past their box, with which a scroller saves no rows.
    tight: bool,
    rows: Vec<Part>,
}

#[derive(Clone)]
enum Edit {
    /// The first text in the row at the index gets so many words.
    Words(usize, usize),
    /// The port gets this height.
    Height(f32),
    /// A text comes to the end, with so many words.
    Add(usize),
    Remove(usize),
    /// The row at the first index goes to the second.
    Move(usize, usize),
}

impl Part {
    fn first_words(&mut self) -> Option<&mut usize> {
        match &mut self.1 {
            Content::Words(n) | Content::Limited(n) => Some(n),
            Content::Boxes(parts) => parts.iter_mut().find_map(Self::first_words),
            Content::Measured(_) => None,
        }
    }
    /// The box, and the first text in it.
    fn insert(
        &self,
        tree: &mut SimpleTree,
        parent: NodeKey,
        lines: &TextStyle,
    ) -> (NodeKey, Option<NodeKey>) {
        let node = tree.insert(Some(parent), self.0.clone());
        let mut first = None;
        match &self.1 {
            Content::Boxes(parts) => {
                for part in parts {
                    let text = part.insert(tree, node, lines).1;
                    first = first.or(text);
                }
            }
            Content::Words(n) | Content::Limited(n) => {
                tree.set_text(node, words(*n));
                tree.set_text_style(node, lines.clone());
                first = Some(node);
            }
            Content::Measured(leaf) => {
                let epoch = tree.epoch(node);
                tree.set_measured_leaf(node, epoch, Some(leaf.clone()))
                    .unwrap();
            }
        }
        if matches!(self.1, Content::Limited(_)) {
            tree.set_paragraph_limit(node, core::num::NonZeroU32::new(3));
        }
        (node, first)
    }
}

/// Gives the port all its height: a scroller must get its size from the box around it to save its
/// rows.
fn window(height: f32) -> BoxStyle {
    let mut s = column();
    s.size = sized(200., height).size;
    s
}

fn port() -> BoxStyle {
    BoxStyle {
        overflow: [Overflow::Auto; 2],
        flex_grow: 1.,
        flex_basis: LengthValue::Px(0.),
        ..block()
    }
}

/// The baselines only of boxes without others inside: nothing reads those of the page, which can be
/// old (LLP 1186).
type Boxes = Vec<(LayoutPoint, LayoutSize, LayoutRect, Option<Baselines>)>;

fn boxes(job: &LayoutSession, id: FragmentId, at: LayoutPoint, out: &mut Boxes) {
    let id = job.published_child(id);
    let children: Vec<_> = job.arena().with(id, |f| {
        let baselines = f.children.is_empty().then_some(f.baselines);
        out.push((at, f.size, f.overflow, baselines));
        f.children.iter().copied().collect()
    });
    for child in children {
        boxes(job, child.fragment, child.offset, out);
    }
}

struct Laid {
    job: LayoutSession,
    page: NodeKey,
    port: NodeKey,
    lines: TextStyle,
    /// Each row, and the first text in it.
    rows: Vec<(NodeKey, Option<NodeKey>)>,
    /// The boxes that went to frames in the last turn.
    framed: Rc<RefCell<Vec<NodeKey>>>,
}

impl Laid {
    fn new(page: &Page) -> (Self, Boxes) {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, window(page.height));
        let scroller = tree.insert(Some(root), port());
        let rows = page.rows.iter();
        let lines = TextStyle {
            line_height: (!page.tight).then_some(px(20)),
            ..Default::default()
        };
        let rows = rows
            .map(|row| row.insert(&mut tree, scroller, &lines))
            .collect();
        let framed = Rc::new(RefCell::new(vec![]));
        let seen = framed.clone();
        let mut registry = registry().with_factory_beside_fast_paths(move |q| {
            seen.borrow_mut().push(q.node);
            (q.solver == Solver::Block).then(|| {
                let shaper = Box::new(DeterministicShaper::default());
                let frame = BlockFrame::new(&q.kind).with_font_services(shaper);
                Ok(Box::new(frame.with_paragraph_clamping()) as Box<dyn SolverFrame>)
            })
        });
        registry.register_measured_leaves();
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry);
        job.set_shaper(Some(Box::new(DeterministicShaper::default())));
        let mut laid = Laid {
            job,
            page: root,
            port: scroller,
            lines,
            rows,
            framed,
        };
        let boxes = laid.turn(&[], false, u32::MAX).0;
        laid.job.settle();
        (laid, boxes)
    }

    /// The boxes after the edits, and how many polls they took.
    fn turn(&mut self, edits: &[Edit], undone: bool, each: u32) -> (Boxes, u32) {
        self.framed.take();
        self.job.begin_txn();
        let mut rows = self.rows.clone();
        for edit in edits {
            match edit {
                Edit::Words(row, n) => {
                    self.job.txn_set_text(rows[*row].1.unwrap(), words(*n));
                }
                Edit::Height(height) => self.job.txn_set_style(self.page, window(*height)),
                Edit::Add(n) => {
                    let text = self.job.txn_insert(Some(self.port), block());
                    self.job.txn_set_text(text, words(*n));
                    self.job.txn_set_text_style(text, self.lines.clone());
                    rows.push((text, Some(text)));
                }
                Edit::Remove(row) => {
                    self.job.txn_remove_begin(rows.remove(*row).0);
                    while !self.job.txn_remove_step() {}
                }
                Edit::Move(from, to) => {
                    let row = rows.remove(*from);
                    self.job.txn_reparent(row.0, self.port, *to);
                    rows.insert(*to, row);
                }
            }
        }
        let slices = LayoutCheckpoints::default();
        let roots = [(self.page, space(300), Solver::Flex)];
        let mut task = self.job.txn_revalidate_roots(&roots, &slices);
        let mut polls = 1;
        if each == u32::MAX {
            let mut budget = Budget::new(each);
            let all = slices.run_to_completion(task.as_mut(), &mut budget);
            all.unwrap();
        } else {
            while slices
                .poll(task.as_mut(), &mut Budget::new(each))
                .is_pending()
            {
                polls += 1;
            }
        }
        drop(task);
        let mut out = vec![];
        let root = self.job.accepted_fragment(self.page).unwrap();
        boxes(&self.job, root, LayoutPoint::default(), &mut out);
        let mut left = Budget::new(u32::MAX);
        if undone {
            while self.job.rollback_txn(&mut left).is_none() {}
        } else {
            while !self.job.commit_txn(&mut left) {}
            self.rows = rows;
        }
        (out, polls)
    }
}

impl Page {
    fn of(rows: impl Iterator<Item = Part>) -> Self {
        let rows = rows.collect();
        Page {
            height: 100.,
            tight: false,
            rows,
        }
    }
    fn edited(&self, edits: &[Edit]) -> Self {
        let mut page = self.clone();
        for edit in edits {
            match edit {
                Edit::Words(row, n) => *page.rows[*row].first_words().unwrap() = *n,
                Edit::Height(height) => page.height = *height,
                Edit::Add(n) => page.rows.push(Part(block(), Content::Words(*n))),
                Edit::Remove(row) => drop(page.rows.remove(*row)),
                Edit::Move(from, to) => {
                    let row = page.rows.remove(*from);
                    page.rows.insert(*to, row);
                }
            }
        }
        page
    }
}

/// Lays the page out after each turn, `each` charges a poll, and compares it with a new one. Returns
/// the polls of each turn. Without a limit each turn is also made once and undone first.
fn assert_fresh(name: &str, mut page: Page, turns: &[&[Edit]], each: u32) -> Vec<u32> {
    let (mut kept, _) = Laid::new(&page);
    let mut spent = vec![];
    for (at, turn) in turns.iter().enumerate() {
        let now = page.edited(turn);
        let fresh = Laid::new(&now).1;
        if each == u32::MAX {
            assert_eq!(
                kept.turn(turn, true, each).0,
                fresh,
                "{name}: turn {at}, undone"
            );
        }
        let made = kept.turn(turn, false, each);
        assert_eq!(made.0, fresh, "{name}: turn {at}");
        spent.push(made.1);
        page = now;
    }
    spent
}

/// The edits change the height of the last row, so that no other one moves.
#[test]
fn an_edited_text_in_a_row_of_a_scroller_leaves_the_others() {
    for (name, row) in standing() {
        let polls = [FEW, 100].map(|rows| {
            let page = Page::of(core::iter::repeat_n(row.clone(), rows));
            let words = |n| [Edit::Words(rows - 1, n)];
            let polls = assert_fresh(name, page, &[&words(20), &words(1), &words(40)], 1);
            // The first edit saves the rows.
            polls[1..].to_vec()
        });
        assert_eq!(polls[0], polls[1], "{name}");
    }
}

/// A removed row moves those below it. A charge places more than one of them and ends after a few.
#[test]
fn a_charge_moves_several_rows() {
    for (name, row) in standing() {
        let polls = [100, 420].map(|rows| {
            let page = Page::of(core::iter::repeat_n(row.clone(), rows));
            let turns: [&[Edit]; 2] = [&[Edit::Words(0, 20)], &[Edit::Remove(1)]];
            assert_fresh(name, page, &turns, 1)[1]
        });
        let more = polls[1] - polls[0];
        assert!((10..=40).contains(&more), "{name}: {polls:?}");
    }
}

/// A frame costs a box with few others inside more than the rows that it saved spare it, so the fast
/// path gets such a box first.
#[test]
fn an_edited_column_of_few_texts_goes_to_no_frame() {
    let row = Part(column(), Content::Boxes(vec![text(), text()]));
    let page = Page::of(core::iter::repeat_n(row, FEW));
    let (mut kept, _) = Laid::new(&page);
    for n in [20, 1, 40] {
        kept.turn(&[Edit::Words(3, n)], false, u32::MAX);
        let framed = kept.framed.borrow();
        assert!(!framed.contains(&kept.rows[3].0), "{n} words: {framed:?}");
    }
}

/// Each row that follows the port stands between rows that do not, which are edited.
#[test]
fn a_row_that_follows_the_height_of_the_port_does_so_after_edits_of_others() {
    for (name, row) in following() {
        for (beside, other) in standing() {
            let rows = (0..20).map(|at| if at % 5 == 4 { &row } else { &other });
            let page = Page::of(rows.cloned());
            let height = |height| Laid::new(&page.edited(&[Edit::Height(height)])).1;
            assert!(height(100.) != height(160.), "{name} follows");
            let turns: [&[Edit]; 6] = [
                &[Edit::Words(2, 20)],
                &[Edit::Height(160.)],
                &[Edit::Words(5, 40)],
                &[Edit::Words(0, 9), Edit::Height(60.)],
                &[Edit::Height(100.)],
                &[Edit::Words(5, 1)],
            ];
            assert_fresh(&format!("{name} beside {beside}"), page, &turns, u32::MAX);
        }
    }
}

/// Rows of every kind, mostly those that stand, in turns of up to three edits.
fn random_turns(seed: u64) {
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let mut below = |n: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 32) as usize % n
    };
    let (standing, following) = (standing(), following());
    let rows = 6 + below(40);
    let mut page = Page::of((0..rows).map(|_| match below(8) {
        0 => following[below(following.len())].1.clone(),
        _ => standing[below(standing.len())].1.clone(),
    }));
    page.tight = seed % 4 == 0;
    let mut now = page.clone();
    let mut turns = vec![];
    for _ in 0..12 {
        let mut turn = vec![];
        for _ in 0..1 + below(3) {
            let (at, len) = (below(now.rows.len()), now.rows.len());
            let edit = match below(12) {
                0 | 1 => Edit::Height([60., 100., 160.][below(3)]),
                2 => Edit::Add(1 + below(20)),
                3 if len > 4 => Edit::Remove(at),
                4 => Edit::Move(at, below(len)),
                _ if now.rows[at].first_words().is_some() => {
                    Edit::Words(at, [1, 2, 3, 9, 20, 40][below(6)])
                }
                _ => continue,
            };
            now = now.edited(core::slice::from_ref(&edit));
            turn.push(edit);
        }
        turns.push(turn);
    }
    let turns: Vec<_> = turns.iter().map(Vec::as_slice).collect();
    if std::env::var("SHOW").is_ok() {
        eprintln!(
            "{:?}",
            turns
                .iter()
                .map(|t| t
                    .iter()
                    .map(|e| match e {
                        Edit::Words(a, b) => format!("W{a}:{b}"),
                        Edit::Height(h) => format!("H{h}"),
                        Edit::Add(n) => format!("A{n}"),
                        Edit::Remove(a) => format!("R{a}"),
                        Edit::Move(a, b) => format!("M{a}>{b}"),
                    })
                    .collect::<Vec<_>>())
                .collect::<Vec<_>>()
        );
    }
    assert_fresh(&format!("seed {seed}"), page, &turns, u32::MAX);
}

#[test]
fn random_turns_leave_the_boxes_of_a_fresh_layout() {
    (1..=60).for_each(random_turns);
}

/// `EXACT_LAYOUT_SEEDS=1000..2000` sets other pages than these.
#[test]
#[ignore = "takes minutes: more random turns"]
fn many_random_turns_leave_the_boxes_of_a_fresh_layout() {
    let seeds = std::env::var("EXACT_LAYOUT_SEEDS").unwrap_or("61..5000".into());
    let (from, to) = seeds.split_once("..").expect("FROM..TO");
    (from.parse().unwrap()..to.parse().unwrap()).for_each(random_turns);
}
