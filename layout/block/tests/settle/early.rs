//! A root is resized before it settles: it is laid out as in a first layout, and waits on.
use super::kept::{accept, assert_fresh_at, page};
use super::*;

const WORDS: &str = "one two three four five six";

fn resize(job: &mut LayoutJob, root: NodeKey, width: i32) -> u32 {
    lay_out(job, root, space(width), true).1
}

/// Resizes of a page before it settles, each in its own turn. Returns what they cost.
fn resized(job: &mut LayoutJob, root: NodeKey, widths: &[i32]) -> Vec<u32> {
    let turn = |&width: &i32| {
        job.begin_txn();
        let spent = resize(job, root, width);
        accept(job);
        spent
    };
    widths.iter().map(turn).collect()
}

/// The resize does not settle the page, and the next edit does it once, at the last width.
#[test]
fn an_edit_after_early_resizes_ends_in_its_text() {
    let (mut job, root, texts, _) = page();
    resized(&mut job, root, &[600]);
    let (mut fresh, new, ..) = page();
    let spent = resized(&mut job, root, &[120])[0];
    assert!(spent <= resized(&mut fresh, new, &[120])[0]);
    assert_fresh_at(&job, 120, |_| ());
    let before = job.accepted_root().unwrap();
    job.begin_txn();
    assert_eq!(job.accepted_root(), Some(before));
    job.txn_set_text(texts[0], "one two three five".into());
    assert_ne!(job.accepted_root(), Some(before));
    let held = lay_out(&mut job, root, space(120), true).0;
    assert_eq!((held.full_roots, held.short_circuits), (0, 1));
    accept(&mut job);
    assert_fresh_at(&job, 120, |job| {
        job.txn_set_text(texts[0], "one two three five".into())
    });
}

/// A root can get its size in a style, as where other boxes share it. That is a resize too.
#[test]
fn a_root_that_waits_gets_another_style() {
    let (mut job, root, texts, _) = page();
    resized(&mut job, root, &[600]);
    let mut waits = job.accepted_root();
    let narrow = |padding| {
        let mut style = block();
        style.size[0] = LengthValue::Px(150.);
        style.padding = [LengthValue::Px(padding); 4];
        style
    };
    for padding in [0., 7.] {
        job.begin_txn();
        job.txn_set_style(root, narrow(padding));
        assert_eq!(job.accepted_root(), waits, "it has not settled");
        resize(&mut job, root, 600);
        accept(&mut job);
        assert_fresh_at(&job, 600, |job| job.txn_set_style(root, narrow(padding)));
        waits = job.accepted_root();
    }
    job.begin_txn();
    job.txn_set_text(texts[0], WORDS.into());
    resize(&mut job, root, 600);
    accept(&mut job);
    assert_fresh_at(&job, 600, |job| {
        job.txn_set_style(root, narrow(7.));
        job.txn_set_text(texts[0], WORDS.into());
    });
}

/// A turn both resizes the page and edits it. An edit before the resize settles the page first.
#[test]
fn a_turn_resizes_and_edits_a_page_that_waits() {
    for edits_first in [false, true] {
        for within in [0, 1, 2] {
            let (mut job, root, texts, around) = page();
            let inside = job.tree().children(around)[0];
            let text = [texts[0], texts[1], inside][within];
            resized(&mut job, root, &[600]);
            let waits = job.accepted_root();
            job.begin_txn();
            if edits_first {
                job.txn_set_text(text, WORDS.into());
            }
            // The page is laid out at a width that it does not keep.
            resize(&mut job, root, 300);
            assert_eq!(
                waits.is_some_and(|id| job.arena().contains(id)),
                !edits_first
            );
            if !edits_first {
                job.txn_set_text(text, WORDS.into());
            }
            resize(&mut job, root, 90);
            accept(&mut job);
            assert_fresh_at(&job, 90, |job| job.txn_set_text(text, WORDS.into()));
            job.settle();
            job.begin_txn();
            job.txn_set_text(text, "one".into());
            resize(&mut job, root, 90);
            accept(&mut job);
            assert_fresh_at(&job, 90, |job| job.txn_set_text(text, "one".into()));
        }
    }
}

/// An undone turn leaves its answers in the caches. The page settles before the next turn, which
/// finds none of them.
#[test]
fn a_page_settles_after_an_early_resize_that_is_undone() {
    for edited in [false, true] {
        let (mut job, root, texts, _) = page();
        resized(&mut job, root, &[600]);
        let before = job.accepted_root();
        job.begin_txn();
        resize(&mut job, root, 90);
        if edited {
            job.txn_set_text(texts[1], WORDS.into());
            resize(&mut job, root, 90);
        }
        while job.rollback_txn(&mut Budget::new(u32::MAX)).is_none() {}
        assert_eq!(job.accepted_root(), before);
        job.begin_txn();
        assert_ne!(job.accepted_root(), before);
        resize(&mut job, root, 90);
        accept(&mut job);
        assert_fresh_at(&job, 90, |_| ());
    }
}

/// A box of a given width is as it was, so the resize keeps its layout, as does the next one.
#[test]
fn an_early_resize_keeps_the_layout_of_a_box_of_a_given_width() {
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, block());
    let list = tree.insert(Some(root), sized(200., 100.));
    let item = tree.insert(Some(list), sized(40., 10.));
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
    resized(&mut job, root, &[600]);
    let kept = [list, item].map(|node| job.accepted_fragment(node));
    for width in [500, 700] {
        resized(&mut job, root, &[width]);
        let now = [list, item].map(|node| job.accepted_fragment(node));
        assert_eq!(now, kept, "{width}");
    }
}

/// The content widths that the turn before found answer again, as they do once the page has settled.
/// The page has rows of boxes as wide as their content, each with a list in it.
#[test]
fn an_early_resize_asks_for_no_content_width() {
    let new = || {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, block());
        let row = BoxStyle {
            display: Display::Flex,
            ..block()
        };
        let row = tree.insert(Some(root), row);
        for _ in 0..3 {
            let item = BoxStyle {
                flex_shrink: 0.,
                ..block()
            };
            let item = tree.insert(Some(row), item);
            for _ in 0..20 {
                tree.insert(Some(item), sized(40., 10.));
            }
        }
        let job = LayoutReleases::default().into_job(1, 1, tree, registry());
        (job, root)
    };
    let (mut job, root) = new();
    let mut spent = resized(&mut job, root, &[600, 590, 580]);
    let first = spent.remove(0);
    assert!(
        spent.iter().all(|&spent| 2 * spent <= first),
        "{first} {spent:?}"
    );
}

/// A turn resizes a page that waits, gives it boxes of a page that has settled, and is undone. The
/// boxes were laid out where nothing is recorded, and keep no answer of that once they are back.
#[test]
fn an_undone_turn_leaves_no_answer_in_boxes_it_gave_a_page_that_waits() {
    let styled = |display| BoxStyle { display, ..block() };
    let mut tree = SimpleTree::default();
    let settled = tree.insert(None, block());
    let moved = tree.insert(Some(settled), styled(Display::Flex));
    let text = tree.insert(Some(moved), styled(Display::Flex));
    tree.set_text(text, WORDS.into());
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
    job.set_shaper(Some(Box::new(DeterministicShaper::default())));
    resized(&mut job, settled, &[320]);
    job.begin_txn();
    let waits = job.txn_insert(None, block());
    resize(&mut job, settled, 320);
    resize(&mut job, waits, 320);
    accept(&mut job);
    let before = job.accepted_fragment(text);

    job.begin_txn();
    resize(&mut job, waits, 90);
    job.txn_reparent(moved, waits, 0);
    resize(&mut job, settled, 320);
    resize(&mut job, waits, 320);
    while job.rollback_txn(&mut Budget::new(u32::MAX)).is_none() {}
    assert_eq!(job.accepted_fragment(text), before);

    // A debug build looks for such answers here.
    job.begin_txn();
    job.txn_set_text(text, "one".into());
    resize(&mut job, settled, 320);
    accept(&mut job);
    let height = |of| {
        job.arena()
            .get(job.accepted_fragment(of).unwrap())
            .size
            .height
    };
    assert_eq!(height(settled), height(text));
}

/// Begins a turn that changes nothing and returns whether the roots still wait in it.
fn still_wait(job: &mut LayoutJob, roots: &[NodeKey]) -> bool {
    let layouts = |job: &LayoutJob| -> Vec<_> {
        let layout = |&root| job.accepted_fragment(root).unwrap();
        roots.iter().map(layout).collect()
    };
    let before = layouts(job);
    job.begin_txn();
    let after = layouts(job);
    accept(job);
    let kept = core::iter::zip(before, after).map(|(a, b)| a == b);
    let kept: Vec<_> = kept.collect();
    assert!(kept.iter().all(|&k| k == kept[0]), "only some have settled");
    kept[0]
}

/// A page whose host shows none of its sizes is laid out again in two turns, and settles before the
/// next. Each resize from there costs what it does in a page that its host has settled.
#[test]
fn a_page_settles_before_its_third_early_resize() {
    let (mut job, root, texts, _) = page();
    let (mut settled, same, ..) = page();
    for width in [600, 300, 120] {
        for _ in 0..4 {
            // Turns that lay nothing out do not count.
            assert!(width == 600 || still_wait(&mut job, &[root]), "{width}");
        }
        resized(&mut job, root, &[width]);
        resized(&mut settled, same, &[width]);
    }
    settled.settle();
    assert!(!still_wait(&mut job, &[root]), "it waits for a third");
    let widths = [90, 300, 500, 90, 250];
    let spent = resized(&mut job, root, &widths[..1]);
    assert_fresh_at(&job, 90, |_| ());
    assert_eq!(spent, resized(&mut settled, same, &widths[..1]));
    for width in &widths[1..] {
        let now = resized(&mut job, root, core::slice::from_ref(width));
        assert_eq!(now, resized(&mut settled, same, &[*width]), "{width}");
        assert_fresh_at(&job, *width, |_| ());
    }
    assert!(still_wait(&mut job, &[root]), "it settles once");
    job.begin_txn();
    job.txn_set_text(texts[0], WORDS.into());
    resize(&mut job, root, 250);
    accept(&mut job);
    assert_fresh_at(&job, 250, |job| job.txn_set_text(texts[0], WORDS.into()));
}

/// The turns count, not the roots that one lays out, and the roots settle together. A root that is
/// new then waits as long as they did.
#[test]
fn roots_that_wait_settle_before_the_third_turn_that_resizes_any() {
    let mut tree = SimpleTree::default();
    let root = |tree: &mut SimpleTree| {
        let root = tree.insert(None, block());
        let text = tree.insert(Some(root), block());
        tree.set_text(text, WORDS.into());
        root
    };
    let roots = [root(&mut tree), root(&mut tree)];
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
    job.set_shaper(Some(Box::new(DeterministicShaper::default())));
    let turn = |job: &mut LayoutSession, roots: &[NodeKey], width| {
        job.begin_txn();
        for &root in roots {
            resize(job, root, width);
        }
        accept(job);
    };
    turn(&mut job, &roots, 600);
    turn(&mut job, &roots, 300);
    assert!(still_wait(&mut job, &roots));
    turn(&mut job, &roots[1..], 90);
    assert!(!still_wait(&mut job, &roots));

    job.begin_txn();
    let new = job.txn_insert(None, block());
    let text = job.txn_insert(Some(new), block());
    job.txn_set_text(text, WORDS.into());
    resize(&mut job, new, 600);
    accept(&mut job);
    for width in [300, 90] {
        assert!(still_wait(&mut job, &[new]), "{width}");
        turn(&mut job, &[new], width);
    }
    assert!(!still_wait(&mut job, &[new]));
}
