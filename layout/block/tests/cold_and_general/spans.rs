//! A box with a layout of its own that becomes a span of the lines around it, and one that was.
use super::{resized_lines::lines, *};

/// The parent, the display and the position, and the words of each box. The first is the page.
type Page = Vec<(usize, Kind, &'static str)>;
type Kind = (Display, Position);
type Row = (NodeKey, LayoutPoint, LayoutSize, Vec<LineRecord>);

fn read(job: &LayoutSession, id: FragmentId, at: LayoutPoint, out: &mut Vec<Row>) {
    let f = job.arena().get(job.published_child(id));
    let lines = f.lines.map(|l| job.arena().with_lines(l, |l| l.to_vec()));
    out.push((f.node, at, f.size, lines.unwrap_or_default()));
    for child in f.children.iter() {
        read(job, child.fragment, child.offset, out);
    }
}

fn styled((display, position): Kind) -> BoxStyle {
    let mut s = style(display);
    s.position = position;
    s
}

/// A line that holds its letters: a block goes on only from boxes that hold theirs.
fn text_style() -> TextStyle {
    TextStyle {
        line_height: Some(units(20)),
        ..Default::default()
    }
}

struct Shown {
    job: LayoutSession,
    keys: Vec<NodeKey>,
    restyle: fn(&mut BoxStyle),
}

impl Shown {
    fn new(page: &Page, fast: bool) -> Self {
        Self::restyled(page, fast, |_| {})
    }
    /// Every style goes through `restyle`.
    fn restyled(page: &Page, fast: bool, restyle: fn(&mut BoxStyle)) -> Self {
        let mut tree = SimpleTree::default();
        let mut keys: Vec<NodeKey> = vec![];
        for &(parent, kind, words) in page {
            let mut style = styled(kind);
            restyle(&mut style);
            let key = tree.insert(keys.get(parent).copied(), style);
            tree.set_text(key, words.into());
            tree.set_text_style(key, text_style());
            keys.push(key);
        }
        let solvers = match fast {
            true => registry().with_factory_beside_fast_paths(lines),
            false => registry().with_configured_factory(lines),
        };
        let mut job = LayoutReleases::default().into_job(1, 1, tree, solvers);
        job.set_shaper(Some(Box::new(DeterministicShaper::default())));
        Self { job, keys, restyle }
    }
    /// A turn that sets all that differs between the pages, lays the second out, and can undo it.
    /// A box changes before the ones around it: an item can become inline while it still is one.
    fn turn(&mut self, from: &Page, to: &Page, width: i32, undone: bool) -> Vec<Row> {
        self.job.begin_txn();
        let rows = self.lay_out(from, to, width);
        if undone {
            while self.job.rollback_txn(&mut Budget::new(u32::MAX)).is_none() {}
        } else {
            while !self.job.commit_txn(&mut Budget::new(u32::MAX)) {}
            self.job.settle();
        }
        rows
    }
    /// One layout of a turn, which can have several. Adds the boxes that only `to` has.
    fn lay_out(&mut self, from: &Page, to: &Page, width: i32) -> Vec<Row> {
        for (i, (was, now)) in from.iter().zip(to).enumerate().rev() {
            let key = self.keys[i];
            if was.0 != now.0 {
                let last = self.job.tree().children(self.keys[now.0]).len();
                self.job.txn_reparent(key, self.keys[now.0], last);
            }
            if was.1 != now.1 {
                let mut style = styled(now.1);
                (self.restyle)(&mut style);
                self.job.txn_set_style(key, style);
            }
            if was.2 != now.2 {
                self.job.txn_set_text(key, now.2.into());
            }
        }
        for &(parent, kind, words) in &to[self.keys.len()..] {
            let key = (self.job).txn_insert(Some(self.keys[parent]), styled(kind));
            self.job.txn_set_text(key, words.into());
            self.job.txn_set_text_style(key, text_style());
            self.keys.push(key);
        }
        let space = ConstraintSpace {
            available: [Available::Definite(units(width)), Available::MaxContent],
            percent_basis: [Some(units(width)), None],
            ..viewport()
        };
        let slices = LayoutCheckpoints::default();
        let roots = [(self.keys[0], space, to[0].1 .0.child_solver())];
        let mut task = self.job.txn_revalidate_roots(&roots, &slices);
        (slices.run_to_completion(task.as_mut(), &mut Budget::new(u32::MAX))).unwrap();
        drop(task);
        let mut rows = vec![];
        let page = self.job.accepted_fragment(self.keys[0]).unwrap();
        read(&self.job, page, LayoutPoint::default(), &mut rows);
        rows
    }
}

/// The lines hold a span's words. A record from the time that it had a layout of its own must not
/// let an edit of the words end at it: the lines would keep the old ones.
#[test]
fn an_edit_of_a_span_that_was_a_box_reaches_its_lines() {
    let [block, flex, grid, span_kind] = [
        Display::Block,
        Display::Flex,
        Display::Grid,
        Display::Inline,
    ]
    .map(|d| (d, Position::Static));
    let absolute = (Display::Block, Position::Absolute);
    let edit = |of: &Page, change: &dyn Fn(&mut Page)| {
        let mut next = of.clone();
        change(&mut next);
        next
    };
    for kind in [block, flex, grid, absolute] {
        // In the page, whose lines the span then stands in, or in a block of it.
        for (inside, beside) in [(0, None), (0, Some((0, block, "beside"))), (2, None)] {
            let mut page = vec![(0, block, ""), (0, block, "first"), (0, block, "")];
            page.extend([(2, block, "second"), (inside, kind, "one two three")]);
            page.extend(beside);
            // More lines: the page is laid out again, and can go on from that layout.
            let long = "one two three four five six seven eight nine ten";
            let longer = edit(&page, &|p| p[4].2 = long);
            let span = edit(&longer, &|p| p[4].1 = span_kind);
            let words = edit(&span, &|p| p[4].2 = "a");
            let moved = edit(&span, &|p| p[4].0 = 2 - inside);
            let there = edit(&moved, &|p| p[4].2 = "a");
            let boxed = edit(&words, &|p| p[4].1 = kind);
            let again = edit(&boxed, &|p| p[4].2 = long);
            // What each turn shows, in which width, and whether it is undone.
            let histories: [&[(&Page, i32, bool)]; 6] = [
                &[(&span, 300, false), (&words, 300, false)],
                &[(&span, 300, false), (&span, 60, false), (&words, 60, false)],
                &[
                    (&span, 300, false),
                    (&words, 300, true),
                    (&words, 300, false),
                ],
                &[
                    (&span, 300, true),
                    (&words, 300, false),
                    (&boxed, 300, false),
                ],
                &[
                    (&words, 300, false),
                    (&boxed, 300, false),
                    (&again, 300, false),
                ],
                &[
                    (&span, 300, false),
                    (&moved, 300, false),
                    (&there, 300, false),
                ],
            ];
            for (history, fast) in histories.iter().flat_map(|h| [(h, true), (h, false)]) {
                let mut shown = Shown::new(&page, fast);
                shown.turn(&page, &page, 300, false);
                shown.turn(&page, &longer, 300, false);
                let mut at = &longer;
                for (turn, &(next, width, undone)) in history.iter().enumerate() {
                    let edited = shown.turn(at, next, width, undone);
                    let fresh = Shown::new(next, fast).turn(next, next, width, false);
                    assert_eq!(
                        edited, fresh,
                        "{kind:?} {inside} {beside:?} {turn} of {history:?}"
                    );
                    at = if undone { at } else { next };
                }
            }
        }
    }
}

/// A box in a span stands on a line by its baseline. The page, which asks the box, reads that for
/// the span.
#[test]
fn a_box_in_a_span_moves_with_its_baseline() {
    let [block, flex, span, none] = [
        Display::Block,
        Display::Flex,
        Display::Inline,
        Display::None,
    ]
    .map(|d| (d, Position::Static));
    for holder in [block, flex] {
        let two_lines = "one two three four five six seven eight";
        let mut page = vec![(0, block, "word"), (0, span, ""), (1, holder, "")];
        page.extend([(2, block, "one"), (2, block, two_lines)]);
        // None changes the size of the holder.
        let edits: [&dyn Fn(&mut Page); 5] = [
            &|p| p[3].2 = "",
            &|p| p[3].1 = none,
            &|p| p[4].1 = flex,
            &|p| p[4].1 = block,
            &|p| p[3] = (2, block, "one"),
        ];
        for fast in [true, false] {
            let mut shown = Shown::new(&page, fast);
            shown.turn(&page, &page, 300, false);
            let mut at = page.clone();
            for (n, edit) in edits.iter().enumerate() {
                let mut next = at.clone();
                edit(&mut next);
                let edited = shown.turn(&at, &next, 300, false);
                let fresh = Shown::new(&next, fast).turn(&next, &next, 300, false);
                assert_eq!(edited, fresh, "{holder:?} edit {n}");
                at = next;
            }
        }
    }
}

/// Lays out `pages` in one job, one turn each, and compares each with a new job's.
fn assert_turns(pages: &[&Page]) {
    assert_turns_restyled(pages, |_| {});
}

fn assert_turns_restyled(pages: &[&Page], restyle: fn(&mut BoxStyle)) {
    for fast in [true, false] {
        let mut shown = Shown::restyled(pages[0], fast, restyle);
        let mut at = pages[0];
        for (turn, &next) in pages.iter().enumerate() {
            let edited = shown.turn(at, next, 300, false);
            let fresh = Shown::restyled(next, fast, restyle).turn(next, next, 300, false);
            assert_eq!(edited, fresh, "turn {turn} of {pages:?}, fast paths {fast}");
            at = next;
        }
    }
}

/// While a span stands in lines, an edit in it goes to the box around them and tells the span
/// nothing. As an item again, it must not give the size it had before the edit.
#[test]
fn an_item_that_was_a_span_for_a_while_has_its_new_size() {
    let still = |display| (display, Position::Static);
    let [block, flex, grid, span, contents] = [
        Display::Block,
        Display::Flex,
        Display::Grid,
        Display::Inline,
        Display::Contents,
    ]
    .map(still);
    for container in [flex, grid] {
        for wrapper in [span, contents] {
            let mut item: Page = vec![(0, block, ""), (0, container, ""), (0, block, "")];
            item.extend([(1, wrapper, ""), (3, span, ""), (4, block, "one")]);
            let edited = |of: &Page| {
                let mut page = of.clone();
                page[5].2 = "one two three";
                page
            };
            let [mut moved, mut in_block, mut in_wrapper] = [0; 3].map(|_| item.clone());
            moved[3].0 = 2;
            in_block[1].1 = block;
            in_wrapper[3].1 = block;
            for lines in [moved, in_block, in_wrapper] {
                assert_turns(&[&item, &lines, &edited(&lines), &edited(&item)]);
            }
        }
    }
}

/// The next containing block asks for an absolute box in a relative span. An inline box that floats,
/// has `clear` or is an item below a `display: contents` is no span, and asks for it itself.
#[test]
fn an_edit_in_an_absolute_box_moved_into_a_span_is_laid_out() {
    let still = |display| (display, Position::Static);
    let relative = |display| (display, Position::Relative);
    let absolute = (Display::Block, Position::Absolute);
    for words in ["", "word"] {
        for block in [still(Display::Block), relative(Display::Block)] {
            let mut page: Page = vec![(0, still(Display::Block), ""), (0, block, "")];
            page.extend([(1, relative(Display::Inline), words), (1, absolute, "")]);
            page.extend([(3, block, ""), (3, still(Display::Block), "one")]);
            page.extend([(0, block, ""), (6, block, "")]);
            // The absolute box moves, or a box in one that is in the span already.
            let mut moved = page.clone();
            moved[3].0 = 2;
            let mut inside = moved.clone();
            inside[5].0 = 4;
            for page in [&mut moved, &mut inside] {
                page[5].2 = "one two three";
            }
            // An edit beside a move elsewhere.
            let mut beside = inside.clone();
            (beside[5].2, beside[7].0) = ("one", 0);
            let pages = [&page, &moved, &inside, &beside];
            assert_turns(&pages);
            assert_turns_restyled(&pages, |s| {
                if s.display == Display::Inline {
                    s.float = FloatSide::Left;
                }
            });
            assert_turns_restyled(&pages, |s| {
                if s.display == Display::Inline {
                    s.clear = ClearSide::Left;
                }
            });
            let items = pages.map(|page| {
                let mut page = page.clone();
                (page[0].1, page[1].1) = (still(Display::Flex), still(Display::Contents));
                page
            });
            assert_turns(&items.each_ref());
        }
    }
}

/// The record of an absolute item names the containing block around the flex container. As a span of
/// what was that container, the item is edited in the lines there.
#[test]
fn an_absolute_item_that_becomes_a_span_with_its_container_is_edited_in_the_lines() {
    let still = |display| (display, Position::Static);
    let block = still(Display::Block);
    let mut page: Page = vec![(0, block, ""), (0, still(Display::Flex), "")];
    page.push((1, (Display::Block, Position::Absolute), "one"));
    let mut span = page.clone();
    (span[1].1, span[2].1) = (block, still(Display::Inline));
    let mut edited = span.clone();
    edited[2].2 = "one two three";
    assert_turns(&[&page, &span, &edited]);
}

/// A turn that moves boxes goes up by the tree, and so through a span, whose record is from the time
/// that it was an item. An edit must not end there.
#[test]
fn an_edit_after_a_move_does_not_end_at_a_span_that_was_an_item() {
    let still = |display| (display, Position::Static);
    let [block, span] = [Display::Block, Display::Inline].map(still);
    for container in [Display::Flex, Display::Grid].map(still) {
        let mut before: Page = vec![(0, block, ""), (0, span, ""), (1, container, "")];
        before.extend([(2, span, ""), (0, block, ""), (4, block, "")]);
        let mut item = before.clone();
        item[4].0 = 3;
        let mut in_lines = item.clone();
        in_lines[2].1 = block;
        in_lines.push((5, block, "one"));
        let mut longer = in_lines.clone();
        longer.push((5, block, "two"));
        for fast in [true, false] {
            let mut shown = Shown::new(&before, fast);
            shown.turn(&before, &before, 300, false);
            shown.job.begin_txn();
            shown.lay_out(&before, &item, 300);
            shown.lay_out(&item, &in_lines, 300);
            let edited = shown.lay_out(&in_lines, &longer, 300);
            let fresh = Shown::new(&longer, fast).turn(&longer, &longer, 300, false);
            assert_eq!(edited, fresh, "{container:?}, fast paths {fast}");
        }
    }
}

/// The box around the lines asks for a block in a span. Once the span is a box of its own again, an
/// edit in the block must reach it, and not go to the box that asked last.
#[test]
fn an_edit_in_a_block_of_a_former_span_reaches_the_box_around_it() {
    let still = |display| (display, Position::Static);
    let [block, flex, grid, span, contents] = [
        Display::Block,
        Display::Flex,
        Display::Grid,
        Display::Inline,
        Display::Contents,
    ]
    .map(still);
    let long = "one two three four five six seven eight nine ten";
    for first in [None, Some(span), Some(block)] {
        for kind in [block, flex, grid, (Display::Inline, Position::Absolute)] {
            for inner in [None, Some(span), Some(contents)] {
                for around in [span, contents] {
                    let mut page: Page = vec![(0, block, ""), (0, block, ""), (1, kind, "")];
                    page.extend(inner.map(|inner| (2, inner, "")));
                    page.push((page.len() - 1, block, ""));
                    page.push((page.len() - 1, block, long));
                    page.extend(first.map(|first| (1, first, "")));
                    let words = page.iter().position(|b| b.2 == long).unwrap();
                    let [mut in_lines, mut short] = [0; 2].map(|_| page.clone());
                    in_lines[2].1 = around;
                    short[words].2 = "one";
                    assert_turns(&[&page, &in_lines, &page, &short]);
                    assert_turns(&[&in_lines, &page, &short, &page]);
                    // The container around the inline box makes it an item, or a span.
                    let [mut item, mut edited] = [in_lines.clone(), in_lines.clone()];
                    item[1].1 = flex;
                    (edited[1].1, edited[words].2) = (flex, "one");
                    assert_turns(&[&item, &in_lines, &item, &edited]);
                }
            }
        }
    }
}

/// A `display: contents` box makes no box to place, whatever its `position`: an edit in it reaches
/// the box around it, and does not go on to a containing block.
#[test]
fn a_box_in_positioned_contents_shows_again_after_it_was_hidden() {
    let still = |display| (display, Position::Static);
    let [block, flex, span, none] = [
        Display::Block,
        Display::Flex,
        Display::Inline,
        Display::None,
    ]
    .map(still);
    for position in [Position::Absolute, Position::Fixed] {
        let contents = (Display::Contents, position);
        for words in ["", "one two"] {
            let mut page: Page = vec![(0, block, ""), (0, block, ""), (1, contents, "")];
            page.extend([(2, flex, ""), (3, block, words), (1, span, "")]);
            let mut hidden = page.clone();
            hidden[3].1 = none;
            let [mut row, mut shown] = [hidden.clone(), page.clone()];
            (row[1].1, shown[1].1) = (flex, flex);
            assert_turns(&[&page, &hidden, &page]);
            assert_turns(&[&page, &hidden, &row, &shown]);
        }
    }
}

/// Lays out all `pages` in one turn after the first, and compares the last layout with a new job's.
fn assert_layouts_of_a_turn(pages: &[&Page]) {
    let (first, last) = (pages[0], pages[pages.len() - 1]);
    for fast in [true, false] {
        let mut shown = Shown::new(first, fast);
        shown.turn(first, first, 300, false);
        shown.job.begin_txn();
        let rows = pages.windows(2).map(|p| shown.lay_out(p[0], p[1], 300));
        let edited = rows.last().unwrap();
        while !shown.job.commit_txn(&mut Budget::new(u32::MAX)) {}
        let fresh = Shown::new(last, fast).turn(last, last, 300, false);
        assert_eq!(edited, fresh, "{pages:?}, fast paths {fast}");
    }
}

/// An item of a flex container that is a span or `display: contents` holds the boxes in it
/// otherwise, and a turn can lay out both.
#[test]
fn an_item_becomes_contents_or_a_span_between_two_layouts_of_a_turn() {
    let still = |display| (display, Position::Static);
    let [block, flex, span, contents] = [
        Display::Block,
        Display::Flex,
        Display::Inline,
        Display::Contents,
    ]
    .map(still);
    for (kind, other) in [(contents, span), (span, contents)] {
        let mut page: Page = vec![(0, block, ""), (0, flex, ""), (1, kind, ""), (2, span, "")];
        page.push((3, block, "one two"));
        let [mut between, mut short, mut both] = [0; 3].map(|_| page.clone());
        between[2].1 = other;
        short[4].2 = "one";
        (both[2].1, both[4].2) = (other, "one");
        assert_layouts_of_a_turn(&[&page, &between, &short]);
        assert_layouts_of_a_turn(&[&page, &between, &both]);
    }
}

/// The position alone ends a span, whose absolute box then has another containing block.
#[test]
fn a_span_becomes_absolute_between_two_layouts_of_a_turn() {
    let block = (Display::Block, Position::Static);
    let absolute = (Display::Block, Position::Absolute);
    let page: Page = vec![
        (0, block, ""),
        (0, absolute, ""),
        (1, absolute, ""),
        (2, block, ""),
    ];
    let [mut span, mut boxed] = [0; 2].map(|_| page.clone());
    span[1].1 = (Display::Inline, Position::Static);
    boxed[1].1 = (Display::Inline, Position::Absolute);
    let mut longer = boxed.clone();
    longer.push((2, block, ""));
    assert_layouts_of_a_turn(&[&page, &span, &boxed, &longer]);
}
