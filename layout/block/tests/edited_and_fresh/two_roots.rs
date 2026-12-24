//! Two roots in one tree, as an app with two windows has, each resized on its own.
use super::*;

type Change = Box<dyn Fn(&mut LayoutSession, &[NodeKey])>;

fn change(change: impl Fn(&mut LayoutSession, &[NodeKey]) + 'static) -> Change {
    Box::new(change)
}

/// A new job of two rows, each around a row 220 wide, that one around a box 50 tall, which fills it,
/// and this around a text. The boxes come in tree order.
fn two_roots() -> (LayoutSession, Vec<NodeKey>) {
    let held = BoxStyle {
        flex_grow: 1.,
        ..sized(px(60.), px(50.))
    };
    let row = BoxStyle {
        size: [px(220.), LengthValue::Auto],
        ..style(Display::Flex)
    };
    let list = || {
        let words = text(style(Display::Block), 6);
        node(row.clone(), vec![node(held.clone(), vec![words])])
    };
    let (mut tree, mut all) = (SimpleTree::default(), vec![]);
    for _ in 0..2 {
        let root = node(style(Display::Flex), vec![list()]);
        insert(&mut tree, None, &root, &mut all);
    }
    let mut registry = SolverRegistry::new(exact_layout_block::block_factory_with_measured_leaves);
    registry.flex = exact_layout_flex::flex_factory;
    exact_layout_grid::register_grid(&mut registry);
    registry.table = registry.grid;
    registry.register_measured_leaves();
    let job = LayoutReleases::default().into_job(1, 1, tree, registry);
    (job, all)
}

/// The boxes of both roots, laid out at these widths after `changes`.
fn turn(job: &mut LayoutSession, all: &[NodeKey], changes: &[(Change, [i32; 2])]) -> [Boxes; 2] {
    job.begin_txn();
    changes.iter().for_each(|(change, _)| change(job, all));
    let widths = changes.last().unwrap().1;
    let roots = [(all[0], widths[0]), (all[4], widths[1])].map(|(root, width)| {
        let space = ConstraintSpace {
            available: [Available::Definite(units(width)), Available::MaxContent],
            percent_basis: [Some(units(width)), None],
            new_formatting_context: true,
            ..Default::default()
        };
        (root, space, Solver::Flex)
    });
    let slices = LayoutCheckpoints::default();
    let mut task = job.txn_revalidate_roots(&roots, &slices);
    let done = slices.run_to_completion(task.as_mut(), &mut Budget::new(u32::MAX));
    drop(task);
    done.unwrap();
    while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
    roots.map(|(root, ..)| {
        let (accepted, mut now) = (job.accepted_fragment(root).unwrap(), vec![]);
        boxes(job, accepted, LayoutPoint::default(), &mut now, &mut vec![]);
        now
    })
}

/// The edit ends at a box of fixed size. The first resize after it that lays out the box's root
/// takes nothing from before the edit, though the other root was resized in between, and though
/// the box was moved, removed or hidden.
#[test]
fn a_root_resized_after_the_other_shows_an_edit_made_before() {
    for after in 0..4 {
        let (mut job, all) = two_roots();
        let text = |n| change(move |job, all| job.txn_set_leaf(all[3], Some(Rc::new(Words(n)))));
        let none = || change(|_, _| {});
        let moved = change(move |job, all| match after {
            0 => {}
            1 => job.txn_reparent(all[2], all[5], 1),
            2 => {
                job.txn_remove_begin(all[2]);
                while !job.txn_remove_step() {}
            }
            _ => job.txn_set_style(all[2], style(Display::None)),
        });
        let changes = [
            (none(), [300, 300]),
            (none(), [280, 300]),
            (none(), [300, 300]),
            (text(1), [300, 300]),
            (none(), [300, 280]),
            (none(), [280, 280]),
            (none(), [300, 280]),
            (text(12), [300, 280]),
            (moved, [300, 280]),
            (none(), [300, 300]),
            (none(), [280, 300]),
            (none(), [300, 300]),
            (none(), [300, 280]),
        ];
        for n in 0..changes.len() {
            let edited = turn(&mut job, &all, &changes[n..=n]);
            let (mut new, all) = two_roots();
            assert_eq!(
                edited,
                turn(&mut new, &all, &changes[..=n]),
                "{after}, turn {n}"
            );
        }
    }
}
