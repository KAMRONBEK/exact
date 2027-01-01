//! What a root that settles keeps of its first layout: the lines of its texts.
use super::*;

fn styled(display: Display) -> BoxStyle {
    BoxStyle { display, ..block() }
}

/// A text, a text with words in a box of their own, and a row with a text. Returns the root, the
/// two texts that ask no box, and the one that does.
pub(super) fn page() -> (LayoutSession, NodeKey, [NodeKey; 2], NodeKey) {
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, block());
    let text = |tree: &mut SimpleTree, around, display| {
        let text = tree.insert(Some(around), styled(display));
        tree.set_text(text, "one two three four".into());
        text
    };
    let plain = text(&mut tree, root, Display::Block);
    let around = text(&mut tree, root, Display::Block);
    text(&mut tree, around, Display::InlineBlock);
    let row = tree.insert(Some(root), styled(Display::Flex));
    let item = text(&mut tree, row, Display::Block);
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
    job.set_shaper(Some(Box::new(DeterministicShaper::default())));
    (job, root, [plain, item], around)
}

fn whole(job: &mut LayoutJob, root: NodeKey) {
    revalidated(job, root, true);
}

pub(super) fn accept(job: &mut LayoutJob) {
    while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
}

fn layouts<const N: usize>(job: &LayoutJob, nodes: [NodeKey; N]) -> [FragmentId; N] {
    nodes.map(|node| job.accepted_fragment(node).unwrap())
}

/// Every box is as in a new page with these edits.
#[track_caller]
fn assert_fresh(job: &LayoutJob, edits: impl Fn(&mut LayoutJob)) {
    assert_fresh_at(job, 600, edits);
}

#[track_caller]
pub(super) fn assert_fresh_at(job: &LayoutJob, width: i32, edits: impl Fn(&mut LayoutJob)) {
    let (mut fresh, root, ..) = page();
    fresh.begin_txn();
    edits(&mut fresh);
    lay_out(&mut fresh, root, space(width), true);
    let [mut now, mut new] = [Vec::new(), Vec::new()];
    boxes(job, job.accepted_root().unwrap(), &mut now);
    boxes(&fresh, fresh.accepted_root().unwrap(), &mut new);
    assert_eq!(now, new);
}

/// A text keeps its layout, and an edit of it reaches the page. One with a box among its words
/// is laid out again, and so records the box: an edit there reaches it.
#[test]
fn a_root_settles_with_the_lines_of_its_first_layout() {
    let (mut job, root, texts, around) = page();
    job.begin_txn();
    whole(&mut job, root);
    accept(&mut job);
    let (kept, asks) = (layouts(&job, texts), layouts(&job, [around]));
    job.settle();
    assert_eq!(layouts(&job, texts), kept);
    assert_ne!(layouts(&job, [around]), asks);
    let inside = job.tree().children(around)[0];
    let edited = [inside, texts[0], texts[1]];
    let longer = |job: &mut LayoutJob, text| {
        job.txn_set_text(text, "one two three four five six".into());
    };
    for (i, &text) in edited.iter().enumerate() {
        job.begin_txn();
        longer(&mut job, text);
        revalidated(&mut job, root, false);
        accept(&mut job);
        assert_fresh(&job, |job| {
            edited[..=i].iter().for_each(|&text| longer(job, text))
        });
    }
}

/// The page waits in another environment, and a turn lays it out there. If the turn is undone, the
/// page settles there or back in its own, and no box keeps a layout of that turn. If not, none
/// keeps one of before. The job can hear of the other environment before the page is laid out.
#[test]
fn a_root_that_waited_keeps_no_lines() {
    let rounds = [
        [true, false, false],
        [true, true, false],
        [false, false, false],
        [true, false, true],
    ];
    for [undone, back, early] in rounds {
        let (mut job, root, texts, _) = page();
        if early {
            job.set_environment(EnvRevision(2));
        }
        // Its words are a box of their own in the row.
        job.begin_txn();
        let row = job.txn_insert(Some(root), styled(Display::Flex));
        job.txn_set_text(row, "one two".into());
        whole(&mut job, root);
        accept(&mut job);
        let texts = [texts[0], texts[1], row];
        let before = layouts(&job, texts);

        job.set_environment(EnvRevision(2));
        job.begin_txn();
        let later = ConstraintSpace {
            env: EnvRevision(2),
            ..space(600)
        };
        let slices = LayoutCheckpoints::default();
        let roots = [(root, later, Solver::Block)];
        let mut turn = job.txn_revalidate_roots(&roots, &slices);
        slices
            .run_to_completion(turn.as_mut(), &mut Budget::new(u32::MAX))
            .unwrap();
        drop(turn);
        let mut gone = before;
        if undone {
            gone = layouts(&job, texts);
            while job.rollback_txn(&mut Budget::new(u32::MAX)).is_none() {}
        } else {
            accept(&mut job);
        }
        if back {
            job.set_environment(EnvRevision(1));
        }
        job.begin_txn();
        assert_eq!(gone.map(|id| job.arena().contains(id)), [false; 3]);
        accept(&mut job);
    }
}

/// The boxes of a layout, and where each line of its texts stands.
fn seen(job: &LayoutJob, texts: [NodeKey; 3]) -> impl PartialEq + std::fmt::Debug + use<> {
    let mut all = Vec::new();
    boxes(job, job.accepted_root().unwrap(), &mut all);
    let lines = layouts(job, texts).map(|text| {
        let lines = job.arena().with(text, |it| it.lines).unwrap();
        let lines = job.arena().lines(lines);
        let line =
            |line: &LineRecord| (line.source.clone(), line.origin, line.height, line.baseline);
        lines.iter().map(line).collect::<Vec<_>>()
    });
    (all, lines)
}

/// A text cut at the edges of its letters, one with room between its lines, and one with both keep
/// their lines when the page settles. An edit and another width then give what a new page has.
#[test]
fn a_trimmed_text_and_one_with_room_between_lines_settle_as_they_are() {
    const WORDS: &str = "one two three four five six seven";
    let at = |job: &mut LayoutJob, root, width| {
        let slices = LayoutCheckpoints::default();
        let roots = [(root, space(width), Solver::Block)];
        let mut turn = job.txn_revalidate_roots(&roots, &slices);
        let mut budget = Budget::new(u32::MAX);
        slices
            .run_to_completion(turn.as_mut(), &mut budget)
            .unwrap();
        drop(turn);
        accept(job);
    };
    let first = |words: [&str; 3], width| {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, block());
        let mut nth = 0;
        let texts = words.map(|words| {
            let text = tree.insert(Some(root), block());
            tree.set_text(text, words.into());
            let mut style = TextStyle::default();
            let rows = style.properties_mut();
            if nth != 1 {
                rows.trim = [Some(px(9)), Some(px(1))];
            }
            if nth != 0 {
                rows.line_room = px(6);
            }
            tree.set_text_style(text, style);
            nth += 1;
            text
        });
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
        job.set_shaper(Some(Box::new(DeterministicShaper::default())));
        job.begin_txn();
        at(&mut job, root, width);
        (job, root, texts)
    };
    let (mut job, root, texts) = first([WORDS; 3], 100);
    let (kept, before) = (layouts(&job, texts), seen(&job, texts));
    let [trimmed, roomy, both] = kept.map(|it| job.arena().with(it, |it| it.size.height));
    let room = (0..6).fold(trimmed, |height, _| height + px(6));
    assert!(
        both == room && roomy > both,
        "seven lines, two texts trimmed"
    );
    job.settle();
    assert_eq!(layouts(&job, texts), kept);
    assert_eq!(seen(&job, texts), before);
    let mut words = [WORDS; 3];
    for (nth, width) in [(0, 100), (1, 100), (2, 100), (0, 70), (1, 160), (2, 70)] {
        words[nth] = match words[nth] == WORDS {
            true => "one two three four five six seven eight nine ten",
            false => "one",
        };
        job.begin_txn();
        job.txn_set_text(texts[nth], words[nth].into());
        at(&mut job, root, 100);
        let (fresh, _, new) = first(words, 100);
        assert_eq!(seen(&job, texts), seen(&fresh, new));
        job.begin_txn();
        at(&mut job, root, width);
        let (fresh, _, new) = first(words, width);
        assert_eq!(seen(&job, texts), seen(&fresh, new));
    }
}

/// A page that settles leaves another one its answers, so an edit there costs what it did. The
/// general solver lays out the row in both, and asks each item for its width again.
#[test]
fn a_root_settles_beside_one_that_keeps_its_answers() {
    let costs = [false, true].map(|beside| {
        let mut tree = SimpleTree::default();
        let page = tree.insert(None, block());
        let mut row = styled(Display::Flex);
        row.flex_wrap = FlexWrap::WrapReverse;
        let row = tree.insert(Some(page), row);
        let items = [(); 6].map(|()| {
            let item = tree.insert(Some(row), styled(Display::Flex));
            tree.insert(Some(item), sized(30., 10.))
        });
        let other = tree.insert(None, block());
        tree.insert(Some(other), sized(30., 10.));
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
        for root in [Some(page), beside.then_some(other)].into_iter().flatten() {
            job.begin_txn();
            whole(&mut job, root);
            accept(&mut job);
            job.settle();
        }
        job.begin_txn();
        job.txn_set_style(items[0], sized(35., 10.));
        let (edit, spent) = revalidated(&mut job, page, true);
        (edit.child_questions, spent)
    });
    assert_eq!(costs[0], costs[1]);
}
