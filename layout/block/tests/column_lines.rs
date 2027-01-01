//! Which lines of a paragraph each column takes, as Chromium gives them for the same pages.
use crate::common;

use common::{block, px};
use exact_layout::*;
use std::collections::VecDeque;
use std::num::{NonZeroU16, NonZeroU8};

struct Paragraph {
    lines: usize,
    orphans: u8,
    widows: u8,
    avoid: bool,
    /// It starts a column, after a box that its margin lifts out of the one before.
    after_lifted: bool,
}

const fn paragraph(lines: usize, orphans: u8, widows: u8) -> Paragraph {
    Paragraph {
        lines,
        orphans,
        widows,
        avoid: false,
        after_lifted: false,
    }
}

/// The lines of each paragraph in each column that it has lines in. Every line is 20 px high. A
/// container with a height is filled in order, another one is balanced.
fn lines(count: u16, height: Option<f32>, paragraphs: &[Paragraph]) -> Vec<Vec<usize>> {
    let mut registry = common::registry();
    exact_layout_columns::register_columns(&mut registry);
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, block());
    let mut style = block();
    style.column_style_mut().count = NonZeroU16::new(count);
    if let Some(height) = height {
        style.size[1] = LengthValue::Px(height);
        style.column_style_mut().fill = ColumnFill::Auto;
    }
    let columns = tree.insert(Some(root), style);
    let keys: Vec<_> = paragraphs
        .iter()
        .map(|p| {
            let mut style = block();
            style.column_style_mut().avoid_inside = p.avoid;
            if p.after_lifted {
                style.column_style_mut().breaks[0] = ColumnBreak::Force;
                let mut lifted = block();
                lifted.size[1] = LengthValue::Px(50.);
                lifted.margin[0] = LengthValue::Px(-50.);
                tree.insert(Some(columns), lifted);
            }
            let key = tree.insert(Some(columns), style);
            let limit = |n| LineCount(NonZeroU8::new(n).unwrap());
            let text = TextStyle {
                white_space: WhiteSpace::PreWrap,
                line_height: Some(px(20)),
                orphans: limit(p.orphans),
                widows: limit(p.widows),
                ..Default::default()
            };
            tree.set_text_style(key, text);
            tree.set_text(key, vec!["x"; p.lines].join("\n"));
            key
        })
        .collect();
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry);
    job.set_shaper(Some(Box::new(DeterministicShaper::default())));
    let layout = common::run(&mut job, root, 800, u32::MAX);
    let mut boxes = VecDeque::from([layout.root]);
    let mut taken = vec![vec![]; keys.len()];
    while let Some(id) = boxes.pop_front() {
        let f = job.arena().get(id);
        if let Some(i) = keys.iter().position(|&key| key == f.node) {
            taken[i].push(f.lines.map_or(0, |id| job.arena().lines(id).len()));
        }
        boxes.extend(f.children.iter().map(|c| c.fragment));
    }
    taken
}

#[test]
fn a_paragraph_keeps_orphans_and_widows_as_far_as_its_columns_allow() {
    // No column holds four widows: no line moves for them after the first column.
    assert_eq!(lines(2, Some(65.), &[paragraph(8, 1, 4)]), [[3, 3, 2]]);
    assert_eq!(lines(2, Some(65.), &[paragraph(5, 1, 4)]), [[1, 3, 1]]);
    let after_lifted = Paragraph {
        after_lifted: true,
        ..paragraph(5, 1, 4)
    };
    assert_eq!(lines(2, Some(65.), &[after_lifted]), [[3, 2]]);
    let second = [paragraph(2, 3, 1), paragraph(8, 3, 5)];
    assert_eq!(lines(1, Some(85.), &second), [vec![2], vec![4, 4]]);
    // Six lines are too few for three orphans and four widows.
    assert_eq!(lines(2, Some(105.), &[paragraph(6, 3, 4)]), [[3, 3]]);
    // The widows also hold where no break is allowed and one is needed.
    let avoid = Paragraph {
        avoid: true,
        ..paragraph(4, 2, 2)
    };
    assert_eq!(lines(2, Some(65.), &[avoid]), [[2, 2]]);
}

#[test]
fn balanced_columns_are_as_high_as_the_lines_that_stay_together() {
    assert_eq!(lines(2, None, &[paragraph(2, 2, 1)]), [[2]]);
    assert_eq!(lines(3, None, &[paragraph(6, 1, 3)]), [[3, 3]]);
    assert_eq!(lines(3, None, &[paragraph(4, 1, 4)]), [[1, 3]]);
    assert_eq!(lines(3, None, &[paragraph(13, 1, 6)]), [[6, 1, 6]]);
}

#[test]
fn a_paragraph_with_its_own_height_is_refused_where_a_column_ends_between_its_lines() {
    let mut registry = common::registry();
    exact_layout_columns::register_columns(&mut registry);
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, block());
    let mut style = block();
    style.column_style_mut().count = NonZeroU16::new(2);
    let columns = tree.insert(Some(root), style);
    let words = tree.insert(Some(columns), common::sized(1., 80.));
    let text = TextStyle {
        line_height: Some(px(20)),
        ..Default::default()
    };
    tree.set_text_style(words, text);
    tree.set_text(words, "a a a a".into());
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry);
    job.set_shaper(Some(Box::new(DeterministicShaper::default())));
    job.begin_txn();
    let slices = LayoutCheckpoints::default();
    let roots = [(root, common::space(800), Solver::Block)];
    let mut task = job.txn_revalidate_roots(&roots, &slices);
    let answer = slices.run_to_completion(task.as_mut(), &mut Budget::new(u32::MAX));
    let expected = "line break within a paragraph of independent block size";
    let expected = LayoutRefusal::UnsupportedFragmentation(expected);
    assert_eq!(answer.map(|_| ()), Err(expected));
}
