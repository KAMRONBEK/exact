//! The reader index (LLP 1123 D9 "Cost", D5 "Captures"): a change reaches
//! the boxes that read it, through captures and the declarations that read
//! them, and the values the readers share follow what they depend on.
use super::super::owner::tests::{children, create, style};
use super::*;
use crate::id::Offer;
use crate::wire::Op;
use crate::{Kernel, StyleId, ViewId};

const TOP: StyleId = StyleId::PaddingTop;
const PROPERTIES: StyleId = StyleId::SafeAreaProperties;

/// `ops` applied to a new tree rooted at 1, 844 points tall.
fn kernel(ops: Vec<Op>) -> Kernel {
    let mut k = Kernel::with_monospace();
    let mut ops = ops;
    ops.push(style(1, &[(StyleId::Height, "844")]));
    ops.push(Op::AttachRoot { id: 1 });
    k.apply(0, 1, &ops).unwrap();
    k
}

fn y(k: &mut Kernel, id: ViewId) -> f32 {
    k.compute_layout(1, Offer::definite(390.0, 844.0)).unwrap();
    k.node(id).unwrap().frame.y
}

#[test]
fn a_moved_declaration_reads_its_new_parents() {
    // 2 declares --a 8, 3 declares --a 20; 4, in 2, declares --b as twice
    // --a; 5, in 4, pads by --b; 6 in 5
    let mut ops = create(1..=6);
    ops.push(style(2, &[(PROPERTIES, "--a: 8px")]));
    ops.push(style(3, &[(PROPERTIES, "--a: 20px")]));
    ops.push(style(4, &[(PROPERTIES, "--b: calc(var(--a) * 2)")]));
    ops.push(style(5, &[(TOP, "var(--b)")]));
    ops.push(style(6, &[(StyleId::Height, "10")]));
    ops.extend([
        children(1, &[2, 3]),
        children(2, &[4]),
        children(4, &[5]),
        children(5, &[6]),
    ]);
    let mut k = kernel(ops);
    assert_eq!(y(&mut k, 6), 16.0);
    k.apply(0, 2, &[children(2, &[]), children(3, &[4])])
        .unwrap();
    assert_eq!(y(&mut k, 6), 40.0, "--b is resolved where it is declared");
}

#[test]
fn an_inset_reaches_a_reader_through_a_declaration_below_its_capture() {
    // 2 an owner that ignores the container and captures its top; 3 declares twice the capture;
    // 4 pads by that; 5 in 4
    let mut ops = create(1..=5);
    ops.push(style(
        2,
        &[
            (StyleId::SafeAreaIgnore, "container"),
            (PROPERTIES, "--top: var(--exact-safe-area-inset-top)"),
        ],
    ));
    ops.push(style(3, &[(PROPERTIES, "--twice: calc(var(--top) * 2)")]));
    ops.push(style(4, &[(TOP, "var(--twice)")]));
    ops.push(style(5, &[(StyleId::Height, "10")]));
    ops.extend([
        children(1, &[2]),
        children(2, &[3]),
        children(3, &[4]),
        children(4, &[5]),
    ]);
    let mut k = kernel(ops);
    let block = crate::HostBlock {
        tactic: Default::default(),
        width: crate::BlockAxis::Is(390.0),
        height: crate::BlockAxis::Is(844.0),
    };
    k.set_host_block(2, Some(block)).unwrap();
    k.set_owner_band(2, Some([10.0, 0.0, 0.0, 0.0]), &[])
        .unwrap();
    assert_eq!(y(&mut k, 5), 20.0);
    assert!(k
        .set_owner_band(2, Some([15.0, 0.0, 0.0, 0.0]), &[])
        .unwrap());
    assert_eq!(y(&mut k, 5), 30.0);
    // The capture removed: --twice reads nothing defined, and no observer remains
    let clear = Op::ClearStyle {
        id: 2,
        mask: crate::StyleMask::of(PROPERTIES),
        written: false,
    };
    k.apply(0, 2, &[clear]).unwrap();
    assert_eq!(y(&mut k, 5), 0.0);
    assert!(!k
        .set_owner_band(2, Some([25.0, 0.0, 0.0, 0.0]), &[])
        .unwrap());
}

#[test]
fn a_capture_below_a_capture_follows_each_owner() {
    // 2 an owner (band 100) captures --a; 3 an owner in it (band 30)
    // declares --b as --a plus its own top; 4 pads by --b; 5 in 4
    let mut ops = create(1..=5);
    ops.push(style(
        2,
        &[
            (StyleId::SafeAreaIgnore, "container"),
            (PROPERTIES, "--a: var(--exact-safe-area-inset-top)"),
        ],
    ));
    ops.push(style(
        3,
        &[
            (StyleId::SafeAreaIgnore, "container"),
            (
                PROPERTIES,
                "--b: calc(var(--a) + var(--exact-safe-area-inset-top))",
            ),
        ],
    ));
    ops.push(style(4, &[(TOP, "var(--b)")]));
    ops.push(style(5, &[(StyleId::Height, "10")]));
    ops.extend([
        children(1, &[2]),
        children(2, &[3]),
        children(3, &[4]),
        children(4, &[5]),
    ]);
    let mut k = kernel(ops);
    let block = crate::HostBlock {
        tactic: Default::default(),
        width: crate::BlockAxis::Is(390.0),
        height: crate::BlockAxis::Is(844.0),
    };
    k.set_host_block(2, Some(block)).unwrap();
    k.set_host_block(3, Some(block)).unwrap();
    k.set_owner_band(2, Some([100.0, 0.0, 0.0, 0.0]), &[])
        .unwrap();
    k.set_owner_band(3, Some([30.0, 0.0, 0.0, 0.0]), &[])
        .unwrap();
    assert_eq!(y(&mut k, 5), 130.0);
    assert!(k
        .set_owner_band(2, Some([90.0, 0.0, 0.0, 0.0]), &[])
        .unwrap());
    assert_eq!(y(&mut k, 5), 120.0);
    assert!(k
        .set_owner_band(3, Some([10.0, 0.0, 0.0, 0.0]), &[])
        .unwrap());
    assert_eq!(y(&mut k, 5), 100.0);
}

#[test]
fn kept_values_follow_a_reader_and_a_declaration_through_their_lives() {
    // 2 declares --a; 3 in it reads it as a length, an observation or a
    // literal in turn; 4 in 3
    let mut ops = create(1..=4);
    ops.push(style(2, &[(PROPERTIES, "--a: 8px")]));
    ops.push(style(3, &[(TOP, "var(--a)")]));
    ops.push(style(4, &[(StyleId::Height, "10")]));
    ops.extend([children(1, &[2]), children(2, &[3]), children(3, &[4])]);
    let mut k = kernel(ops);
    assert_eq!(y(&mut k, 4), 8.0);
    k.apply(
        0,
        2,
        &[style(3, &[(TOP, "var(--exact-safe-area-inset-top)")])],
    )
    .unwrap();
    k.set_session_band([12.0, 0.0, 0.0, 0.0]).unwrap();
    assert_eq!(y(&mut k, 4), 12.0);
    k.apply(0, 3, &[style(3, &[(TOP, "5px")])]).unwrap();
    assert_eq!(y(&mut k, 4), 5.0);
    k.apply(0, 4, &[style(3, &[(TOP, "var(--a)")])]).unwrap();
    assert_eq!(y(&mut k, 4), 8.0);
    // The reader's row cleared, then read again
    let clear = |id, row| Op::ClearStyle {
        id,
        mask: crate::StyleMask::of(row),
        written: false,
    };
    k.apply(0, 40, &[clear(3, TOP)]).unwrap();
    assert_eq!(y(&mut k, 4), 0.0);
    k.apply(0, 41, &[style(3, &[(TOP, "var(--a, 2px)")])])
        .unwrap();
    assert_eq!(y(&mut k, 4), 8.0);
    // The declaration removed, so the fallback, and declared again
    k.apply(0, 42, &[clear(2, PROPERTIES)]).unwrap();
    assert_eq!(y(&mut k, 4), 2.0);
    k.apply(0, 43, &[style(2, &[(PROPERTIES, "--a: 8px")])])
        .unwrap();
    k.apply(0, 44, &[style(3, &[(TOP, "var(--a)")])]).unwrap();
    assert_eq!(y(&mut k, 4), 8.0);
    // A cycle warmed, broken and formed again
    k.apply(
        0,
        5,
        &[style(2, &[(PROPERTIES, "--a: calc(var(--a) + 1px)")])],
    )
    .unwrap();
    assert_eq!(y(&mut k, 4), 0.0);
    k.apply(0, 6, &[style(2, &[(PROPERTIES, "--a: 9px")])])
        .unwrap();
    assert_eq!(y(&mut k, 4), 9.0);
    k.apply(0, 7, &[style(2, &[(PROPERTIES, "--a: var(--a)")])])
        .unwrap();
    assert_eq!(y(&mut k, 4), 0.0);
    // Destroyed, then a new declaring node in the freed slot
    let slot = k.arena.slot_of(2).unwrap();
    k.apply(0, 8, &[children(1, &[]), Op::DestroyView { id: 2 }])
        .unwrap();
    let mut ops = create([12, 13, 14]);
    ops.push(style(12, &[(PROPERTIES, "--a: 20px")]));
    ops.push(style(13, &[(TOP, "var(--a)")]));
    ops.push(style(14, &[(StyleId::Height, "10")]));
    ops.extend([children(1, &[12]), children(12, &[13]), children(13, &[14])]);
    k.apply(0, 9, &ops).unwrap();
    assert!(
        k.arena.slot_of(14) == Some(slot)
            || k.arena.slot_of(12) == Some(slot)
            || k.arena.slot_of(13) == Some(slot),
        "a freed slot is reused"
    );
    assert_eq!(y(&mut k, 14), 20.0);
    // A reset, and the tree built again
    k.reset();
    let mut ops = create(1..=3);
    ops.push(style(
        1,
        &[(StyleId::Height, "844"), (PROPERTIES, "--a: 6px")],
    ));
    ops.push(style(2, &[(TOP, "var(--a)")]));
    ops.push(style(3, &[(StyleId::Height, "10")]));
    ops.extend([
        children(1, &[2]),
        children(2, &[3]),
        Op::AttachRoot { id: 1 },
    ]);
    k.apply(0, 1, &ops).unwrap();
    assert_eq!(y(&mut k, 3), 6.0);
}

#[test]
fn a_clone_keeps_values_of_its_own() {
    let mut ops = create(1..=3);
    ops.push(style(2, &[(PROPERTIES, "--a: 8px")]));
    ops.push(style(3, &[(TOP, "var(--a)")]));
    ops.extend([children(1, &[2]), children(2, &[3])]);
    let mut k = kernel(ops);
    y(&mut k, 3);
    let mut copy = k.arena.clone();
    let (two, three) = (k.arena.slot_of(2).unwrap(), k.arena.slot_of(3).unwrap());
    let mut patch = StyleProps::default();
    patch
        .set_dynamic(PROPERTIES, &crate::StyleValue::Text("--a: 20px".into()))
        .unwrap();
    copy.patch_style(two, &patch);
    let key = (two, Arc::from("--a"));
    assert!(
        copy.readers.value(&key).is_none(),
        "the copy's declaration changed"
    );
    assert!(
        k.arena.readers.value(&key).is_some(),
        "the original keeps its own"
    );
    let read = |arena: &NodeArena| {
        let resolved = owner::properties_at(arena, three, arena.style(three));
        resolved.get("--a").cloned()
    };
    assert_ne!(read(&copy), read(&k.arena));
}

/// The walk down from a changed declaration and the walk up from each
/// reader find the same readers, over generated trees: declarations that
/// read one another, shadow one another or form cycles, and readers with
/// and without fallbacks.
#[test]
fn the_walks_down_and_up_find_the_same_readers() {
    const NAMES: [&str; 4] = ["a", "b", "c", "d"];
    let mut seed = 0x9e37_79b9_u64;
    let mut next = |n: u64| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) % n
    };
    let mut found = 0;
    for _ in 0..40 {
        let count = 30;
        let mut ops = create(1..=count);
        let mut kids: Vec<Vec<ViewId>> = vec![Vec::new(); count as usize + 1];
        for id in 2..=count {
            let parent = 1 + next(u64::from(id - 1)) as ViewId;
            kids[parent as usize].push(id);
        }
        for id in 1..=count {
            if next(3) == 0 {
                let mut declared = Vec::new();
                for _ in 0..=next(2) {
                    let name = NAMES[next(4) as usize];
                    let value = match next(3) {
                        0 => format!("{}px", next(9)),
                        _ => format!("calc(var(--{}) + 1px)", NAMES[next(4) as usize]),
                    };
                    declared.push(format!("--{name}: {value}"));
                }
                ops.push(style(id, &[(PROPERTIES, &declared.join("; "))]));
            }
            if next(3) == 0 {
                let read = match next(2) {
                    0 => format!("var(--{})", NAMES[next(4) as usize]),
                    _ => format!("var(--{}, 2px)", NAMES[next(4) as usize]),
                };
                ops.push(style(id, &[(StyleId::MarginTop, &read)]));
            }
        }
        for (id, list) in kids.iter().enumerate().skip(1) {
            if !list.is_empty() {
                ops.push(children(id as ViewId, list));
            }
        }
        let mut k = Kernel::with_monospace_on_demand();
        ops.push(Op::AttachRoot { id: 1 });
        k.apply(0, 1, &ops).unwrap();
        let arena = &k.arena;
        for id in 1..=count {
            let slot = arena.slot_of(id).unwrap();
            let changed: Vec<Arc<str>> = (NAMES.iter())
                .filter(|_| next(2) == 0)
                .map(|n| Arc::from(format!("--{n}")))
                .collect();
            if changed.is_empty() {
                continue;
            }
            let down = declared_at(arena, slot, &changed).down(arena, usize::MAX);
            let up = declared_at(arena, slot, &changed).up(arena);
            let mut down = down.expect("an unbounded walk ends");
            down.sort_unstable();
            assert_eq!(down, up, "node {id}, {changed:?}");
            found += up.len();
            let mut chosen = of_declarations(arena, slot, changed);
            chosen.sort_unstable();
            assert_eq!(chosen, up);
        }
    }
    assert!(
        found > 100,
        "the trees hold readers of what changes: {found}"
    );
}
