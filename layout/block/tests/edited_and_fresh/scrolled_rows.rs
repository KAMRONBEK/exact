//! An edit of one row of a scroller lays out that row, and places the others from what it saved.
use super::random::Random;
use super::*;

/// The least number of rows from which the others are not looked at.
const FEW: usize = 8;

fn port(size: [LengthValue; 2]) -> BoxStyle {
    BoxStyle {
        size,
        overflow: [Overflow::Auto; 2],
        padding: [px(3.); 4],
        ..style(Display::Block)
    }
}

/// A scroller that gets this size from the page around it, which one must to save its rows.
fn placed(width: f32, height: f32) -> BoxStyle {
    BoxStyle {
        position: Position::Absolute,
        inset: [px(0.), px(320. - width), px(200. - height), px(0.)],
        ..port([LengthValue::Auto; 2])
    }
}

/// As wide as its content, in a block.
fn button() -> BoxStyle {
    let mut s = style(Display::Block);
    exact_layout_block::configure_button_content(&mut s).unwrap();
    s
}

/// The scroller is the box at 1, a row at `2 + 2 * row` and its text next.
fn page(port: BoxStyle, row: &BoxStyle, rows: usize) -> Node {
    let row = || node(row.clone(), vec![text(style(Display::Block), 2)]);
    let list = node(port, (0..rows).map(|_| row()).collect());
    let beside = text(style(Display::Block), 1);
    node(window(200.), vec![list, beside])
}

fn window(height: f32) -> BoxStyle {
    BoxStyle {
        position: Position::Relative,
        ..sized(LengthValue::Auto, px(height))
    }
}

/// The page gives a scroller that was `placed` this height.
fn port_height(height: f32) -> Edit {
    Edit::Style(0, window(140. + height))
}

fn words(row: usize, words: i32) -> Edit {
    Edit::Text(3 + 2 * row, words)
}

/// Rows with a margin at the end, whose box can reach past the port with it.
fn kinds() -> [BoxStyle; 3] {
    let spaced = |s: BoxStyle| BoxStyle {
        margin: [px(2.), px(30.), px(5.), px(1.)],
        ..s
    };
    [
        style(Display::Block),
        spaced(button()),
        spaced(sized(LengthValue::Percent(1.), LengthValue::Auto)),
    ]
}

/// A row keeps its height, grows, shrinks, is the widest, and is not any more.
fn edits(rows: usize) -> Vec<Edit> {
    vec![
        words(3, 1),
        words(3, 5),
        words(4, 20),
        words(rows - 1, 20),
        words(4, 1),
        words(3, 7),
        words(0, 3),
        words(3, 2),
        words(rows - 1, 1),
    ]
}

#[test]
fn an_edited_row_of_a_scroller_has_the_boxes_of_a_fresh_layout() {
    for row in kinds() {
        let widest = LengthValue::Keyword(SizeKeyword::MaxContent);
        for port in [
            placed(320., 60.),
            port([LengthValue::Auto, px(60.)]),
            // As tall as its rows, and as wide.
            port([LengthValue::Auto; 2]),
            port([px(200.), LengthValue::Auto]),
            port([widest, LengthValue::Auto]),
            // No scroller.
            style(Display::Block),
        ] {
            for rows in [FEW - 1, FEW, 40] {
                assert_fresh(page(port.clone(), &row, rows), &edits(rows));
            }
        }
    }
}

/// What each edit is charged, in a list of eight rows and in longer ones.
#[test]
fn an_edited_row_of_a_scroller_leaves_the_others() {
    let mut kept = vec![];
    for row in kinds() {
        let edited = |rows: usize| {
            let edits = [words(3, 1), words(4, 2), words(3, 3), words(2, 1)];
            let [work, _] = assert_fresh(page(placed(320., 60.), &row, rows), &edits);
            work[1..].to_vec()
        };
        let few = edited(FEW);
        assert_eq!(few, edited(100));
        kept.push(few[1]);
    }
    // The second edit keeps the size of a row that the first one left, and ends there.
    assert_eq!(kept, [kept[0]; 3]);
}

/// A row reaches past the port with its margin, and then another one instead of it.
#[test]
fn a_scroller_is_as_wide_as_its_widest_row_after_an_edit() {
    for of in kinds() {
        let row = |at: usize, width| {
            let size = [px(width), LengthValue::Auto];
            Edit::Style(2 + 2 * at, BoxStyle { size, ..of.clone() })
        };
        let edits = [
            words(3, 1),
            row(3, 310.),
            words(4, 1),
            row(3, 100.),
            row(5, 312.),
            Edit::AtOnce(vec![row(5, 90.), row(6, 300.)]),
            row(6, 40.),
        ];
        assert_fresh(page(placed(320., 60.), &of, 20), &edits);
    }
}

/// Another padding moves the rows that an edit of the same turn leaves.
#[test]
fn a_scroller_gets_another_padding_with_an_edit_of_a_row() {
    let padded = |padding| {
        let padding = [px(padding), px(3.), px(padding), px(3.)];
        let s = placed(320., 60.);
        Edit::Style(1, BoxStyle { padding, ..s })
    };
    for row in kinds() {
        let edits = [
            words(3, 3),
            Edit::AtOnce(vec![padded(8.), words(3, 1)]),
            Edit::AtOnce(vec![words(5, 20), padded(1.)]),
        ];
        assert_fresh(page(placed(320., 60.), &row, 20), &edits);
    }
}

/// The rows after an edited one still do not follow the height of the port when that changes, or
/// do so if an edit made them.
#[test]
fn a_scroller_gets_another_height_after_edits_of_its_rows() {
    for row in kinds() {
        let half = BoxStyle {
            size: [row.size[0], LengthValue::Percent(0.5)],
            ..row.clone()
        };
        // Half as tall as its section, which is as tall as its rows.
        let inside = Edit::Style(3, sized(LengthValue::Auto, LengthValue::Percent(0.5)));
        let edits = [
            inside,
            words(3, 20),
            port_height(80.),
            words(3, 1),
            words(5, 2),
            Edit::Style(12, half),
            words(3, 20),
            port_height(32.),
            words(7, 20),
            Edit::Together(vec![words(3, 1), port_height(90.), words(4, 3)]),
            Edit::AtOnce(vec![words(3, 9), port_height(60.)]),
        ];
        assert_fresh(page(placed(320., 60.), &row, 20), &edits);
    }
}

/// Rows that keep their size while their texts change are laid out alone. They stay when another row
/// is edited, whether they are 70 high or hold a box of half their height, which is automatic.
#[test]
fn rows_that_were_laid_out_alone_stay_after_an_edit_of_another() {
    let mut least = style(Display::Block);
    least.min_size[1] = px(70.);
    let half = sized(LengthValue::Auto, LengthValue::Percent(0.5));
    for (row, half) in [(least, None), (style(Display::Block), Some(half))] {
        let edited = |rows: usize| {
            let row = || {
                let texts = [1, 9].map(|words| text(style(Display::Block), words));
                let half = half.clone().map(|half| node(half, vec![]));
                node(row.clone(), texts.into_iter().chain(half).collect())
            };
            let each = 3 + usize::from(half.is_some());
            let text = |row: usize, at, words| Edit::Text(3 + each * row + at, words);
            let list = node(placed(320., 60.), (0..rows).map(|_| row()).collect());
            let edits = [
                // One text takes the line that the other loses.
                Edit::AtOnce(vec![text(3, 0, 9), text(3, 1, 1)]),
                text(rows - 1, 0, 40),
                port_height(90.),
                text(2, 0, 40),
            ];
            let beside = super::text(style(Display::Block), 1);
            let [work, _] = assert_fresh(node(window(200.), vec![list, beside]), &edits);
            work[2]
        };
        assert_eq!(edited(FEW), edited(100));
    }
}

/// A list this long does not keep its rows at another height, but it does after an edit.
#[test]
fn a_list_of_thousands_of_rows_is_edited_and_gets_another_height() {
    const ROWS: usize = 2100;
    let edits = [
        // These have baselines, for which not all rows are searched.
        Edit::AtOnce(vec![words(0, -2), words(ROWS - 1, -2)]),
        words(3, 3),
        port_height(90.),
        words(ROWS - 3, 1),
        words(ROWS - 2, 20),
    ];
    let [work, _] = assert_fresh(page(placed(320., 60.), &button(), ROWS), &edits);
    assert!([2, 4, 5].iter().all(|&edit| work[edit] < 40), "{work:?}");
}

/// After each edit, the record of each box holds what a fresh layout answers.
#[test]
fn a_scroller_records_what_it_asked_an_edited_row() {
    for row in kinds() {
        let root = page(placed(320., 60.), &row, 20);
        assert_kept(&root, &edits(20));
    }
}

/// An edit makes one row higher, and the next turn gives the list a new width. None of the rows that
/// the list saved is as wide, so the fast path lays them out as in a resize without an edit. The
/// general solver asks one question less of each row.
#[test]
#[cfg(debug_assertions)]
fn a_scroller_of_a_new_width_lays_out_its_rows_as_before_an_edit() {
    let asked = [FEW, 40].map(|count| {
        let mut title = flex(FlexDirection::Column);
        (title.flex_grow, title.flex_basis) = (1., LengthValue::Percent(0.));
        let rows = (0..count).map(|_| {
            let image = node(sized(px(40.), px(40.)), vec![]);
            let lines = [1, 2].map(|words| text(style(Display::Block), words));
            let title = node(title.clone(), lines.into());
            node(flex(FlexDirection::Row), vec![image, title])
        });
        let list = node(placed(320., 60.), rows.collect());
        let root = node(window(200.), vec![list, text(style(Display::Block), 1)]);
        let edits = [Edit::Window(300), Edit::Text(6, 20), Edit::Window(290)];
        QUESTIONS.take();
        assert_fresh(root, &edits);
        QUESTIONS.take()
    });
    let of_more_rows = |turn: usize| asked[1][turn] - asked[0][turn];
    assert_eq!(of_more_rows(3), of_more_rows(1));
    // The edit itself goes on from the saved rows.
    assert_eq!(of_more_rows(2), 0);
}

/// Rows of several kinds, edited, restyled, added, taken out and moved, in a scroller that gets
/// other sizes.
fn random_rows(seed: u64) {
    let mut random = Random::new(seed);
    let styles: Vec<BoxStyle> = {
        let mut sticky = style(Display::Block);
        (sticky.position, sticky.inset[0]) = (Position::Sticky, px(0.));
        let mut relative = style(Display::Block);
        relative.position = Position::Relative;
        let mut limited = button();
        (limited.min_size[0], limited.max_size[0]) = (px(70.), px(150.));
        let mut raised = style(Display::Block);
        raised.margin[0] = px(-4.);
        let half = sized(LengthValue::Auto, LengthValue::Percent(0.5));
        let hidden = style(Display::None);
        let mut least = style(Display::Block);
        least.min_size[1] = px(70.);
        let plain = [flex(FlexDirection::Row), sticky, relative, limited, least];
        let unusual = [raised, half, hidden];
        let common = core::iter::repeat_n(kinds(), 3).flatten();
        common.chain(plain).chain(unusual).collect()
    };
    let row = |random: &mut Random| {
        // The unusual ones come with an edit.
        let s = styles[random.below(14)].clone();
        node(s, vec![text(style(Display::Block), random.of(&[1, 2, 9]))])
    };
    let ports = [placed(320., 60.), placed(200., 60.)];
    let count = 6 + random.below(40);
    // Of each row, and its text if it has one.
    let mut rows: Vec<_> = (0..count).map(|at| [2 + 2 * at, 3 + 2 * at]).collect();
    let mut next = 3 + 2 * count;
    let list = (0..count).map(|_| row(&mut random)).collect();
    let root = node(
        window(200.),
        vec![node(ports[0].clone(), list), text(style(Display::Block), 1)],
    );
    let mut restyled = vec![];
    let mut edits = vec![];
    for _ in 0..12 {
        let at = random.below(rows.len());
        let [row, inside] = rows[at];
        let words = |row: [usize; 2], words| Edit::Text(row[1], words);
        edits.push(match random.below(29) {
            20 | 21 => port_height(random.of(&[30., 60., 90.])),
            22 | 23 => {
                // At the end, or moved from there.
                let s = styles[random.below(14)].clone();
                let mut added = vec![Edit::Add(1, s), Edit::Add(next, sized(px(20.), px(9.)))];
                if random.below(2) == 0 {
                    added.push(Edit::Move(next, 1, at));
                    rows.insert(at, [next, next + 1]);
                } else {
                    rows.push([next, next + 1]);
                }
                restyled.push(next + 1);
                next += 2;
                Edit::AtOnce(added)
            }
            26..=28 => Edit::Window(random.of(&[290, 305, 320])),
            24 | 25 if rows.len() > 3 => {
                rows.remove(at);
                Edit::AtOnce(vec![Edit::Remove(inside), Edit::Remove(row)])
            }
            0 => Edit::Style(1, ports[random.below(2)].clone()),
            1 | 2 => Edit::Style(row, styles[random.below(styles.len())].clone()),
            3 => {
                let to = random.below(rows.len());
                let moved = rows.remove(at);
                rows.insert(to, moved);
                Edit::Move(row, 1, to)
            }
            _ if restyled.contains(&inside) => {
                let height = random.of(&[8., 9., 30.]);
                Edit::Style(inside, sized(px(20.), px(height)))
            }
            4 => Edit::Undone(vec![words(rows[at], random.of(&[1, 9, 20]))]),
            5 => {
                restyled.push(inside);
                Edit::Style(inside, sized(px(20.), px(8.)))
            }
            6 | 7 => {
                let other = rows[random.below(rows.len())];
                if restyled.contains(&other[1]) {
                    words(rows[at], 9)
                } else {
                    Edit::AtOnce(vec![words(rows[at], 9), words(other, 3)])
                }
            }
            _ => words(rows[at], random.of(&[1, 1, 2, 3, 9, 20])),
        });
    }
    std::println!("seed {seed}, {count} rows");
    assert_fresh(root, &edits);
}

#[test]
fn random_rows_of_a_scroller_are_laid_out_after_edits_as_fresh_ones() {
    (1..=60).for_each(random_rows);
}

/// `EXACT_LAYOUT_SEEDS=1000..2000` sets other pages than these.
#[test]
#[ignore = "takes minutes: more random rows"]
fn many_random_rows_of_a_scroller_are_laid_out_after_edits_as_fresh_ones() {
    let seeds = std::env::var("EXACT_LAYOUT_SEEDS").unwrap_or("61..5000".into());
    let (from, to) = seeds.split_once("..").expect("FROM..TO");
    (from.parse().unwrap()..to.parse().unwrap()).for_each(random_rows);
}

/// Seeded: takes the places that a scroller saved for right after a row above them has changed
/// its height.
struct RowsStay {
    frame: Box<dyn SolverFrame>,
    saved: Option<ChildList>,
}

impl SolverFrame for RowsStay {
    fn resume(&mut self, saved: &SavedChildren<'_>) -> bool {
        let rows = saved.placements().filter(|rows| rows.scroll.is_some());
        self.saved = rows.map(|rows| rows.children);
        self.frame.resume(saved)
    }
    fn finished_children(&self, run: CompletedChildren<'_>) {
        self.frame.finished_children(run);
    }
    fn allows_cold_inline_dispatch(&self) -> bool {
        self.frame.allows_cold_inline_dispatch()
    }
    fn try_answer_cold_inline(
        &self,
        kind: &QuestionKind,
        ctx: &StepContext<'_>,
        cold: &mut ColdContext<'_>,
        budget: &mut Budget,
    ) -> Option<Result<FrameAnswer, LayoutRefusal>> {
        self.frame.try_answer_cold_inline(kind, ctx, cold, budget)
    }
    fn step(&mut self, ctx: &mut StepContext<'_>, budget: &mut Budget) -> FrameStep {
        let step = self.frame.step(ctx, budget);
        let (FrameStep::Finish(FrameAnswer::Layout(id)), Some(saved)) = (&step, &self.saved) else {
            return step;
        };
        let mut layout = (*ctx.arena.get(*id)).clone();
        for (at, saved) in saved.iter().enumerate() {
            let fragment = layout.children.get(at).unwrap().fragment;
            let offset = saved.offset;
            let row = PlacedChild { fragment, offset };
            layout.children.replace(ctx.arena, at, row);
        }
        FrameStep::Finish(FrameAnswer::Layout(ctx.arena.insert(layout)))
    }
}

pub fn rows_stay(registry: SolverRegistry) -> SolverRegistry {
    registry.with_factory_beside_fast_paths(|q| {
        (q.solver == Solver::Block).then(|| {
            let frame = exact_layout_block::block_factory(q.node, &q.kind)?;
            Ok(Box::new(RowsStay { frame, saved: None }) as Box<dyn SolverFrame>)
        })
    })
}

#[test]
fn rows_that_stay_below_one_of_another_height_are_refused() {
    let root = || page(placed(320., 60.), &button(), 20);
    let same = |edit: Edit| {
        let edits = [edit];
        let of = |how| turns(&in_width(320), &root(), &edits, how).0.pop().unwrap();
        of(Lay::RowsStay) == of(Lay::Fresh)
    };
    assert!(same(words(3, 1)));
    assert!(!same(words(3, 20)));
}
