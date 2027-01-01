use super::Interner;
use crate::{Available, ConstraintSpace, LayoutUnit, SubtreeHints};

#[test]
fn space_interner_shrinks_after_post_burst_release() {
    let mut interner = Interner::default();
    let ids: Vec<_> = (0..256)
        .map(|i| {
            let space = ConstraintSpace {
                available: [
                    Available::Definite(LayoutUnit::from_raw(i * 64)),
                    Available::MaxContent,
                ],
                ..Default::default()
            };
            interner.intern(space)
        })
        .collect();
    let peak = interner.by_value.capacity();
    assert!(peak >= 256);
    for id in ids {
        assert!(interner.release(id));
    }
    assert_eq!(
        interner.by_value.capacity(),
        0,
        "retained {} slots when empty",
        interner.by_value.capacity()
    );
    let space = ConstraintSpace {
        available: [
            Available::Definite(LayoutUnit::from_raw(640)),
            Available::MaxContent,
        ],
        ..Default::default()
    };
    let reused = interner.intern(space);
    assert_eq!(reused, 0, "empty interner rewinds space id allocator");
    assert_eq!(interner.get(reused), Some(&space));
    assert!(interner.release(reused));
    assert_eq!(interner.by_value.capacity(), 0);
}

#[test]
fn space_interner_shrinks_after_burst_above_256_persistent_entries() {
    let mut interner = Interner::default();
    let make = |i: i32| ConstraintSpace {
        available: [
            Available::Definite(LayoutUnit::from_raw(i * 64)),
            Available::MaxContent,
        ],
        ..Default::default()
    };
    let persistent: Vec<_> = (0..400).map(|i| interner.intern(make(i))).collect();
    let burst: Vec<_> = (400..4_400).map(|i| interner.intern(make(i))).collect();
    let peak = interner.by_value.capacity();
    assert!(peak >= 4_400);
    for id in burst {
        assert!(interner.release(id));
    }
    assert!(
        interner.by_value.capacity() * 2 < peak,
        "expected capacity to shrink well below peak {peak}, kept {}",
        interner.by_value.capacity()
    );
    for (i, id) in persistent.into_iter().enumerate() {
        assert_eq!(interner.get(id), Some(&make(i as i32)));
        assert!(interner.release(id));
    }
}

#[test]
fn tail_reuse_waits_for_the_last_reference_and_forgets_the_old_lookup() {
    let mut spaces = Interner::default();
    let base = ConstraintSpace::default();
    let first = spaces.intern_hashed(base, 7);
    let mut changed = base;
    changed.available[0] = Available::Definite(LayoutUnit::from_raw(32));
    let tail = spaces.intern_hashed(changed, 7);
    spaces.retain(tail);
    assert!(!spaces.release(tail));
    assert_eq!(spaces.intern_hashed(changed, 7), tail);
    assert!(!spaces.release(tail));
    assert!(spaces.release(tail));
    changed.available[0] = Available::Definite(LayoutUnit::from_raw(64));
    assert_eq!(spaces.intern_hashed(changed, 7), tail);
    assert_eq!(spaces.intern_hashed(base, 7), first);
    assert_eq!(spaces.get(tail), Some(&changed));
}

#[test]
fn a_packed_space_is_the_normalized_one_and_unpacks_to_it() {
    use super::*;
    let u = LayoutUnit::from_raw(128);
    let deps_list = [
        SubtreeDeps::default(),
        SubtreeDeps {
            percentage: [1, 1],
            available_block: 1,
            ..Default::default()
        },
    ];
    let at_most = |width| SubtreeHints {
        node_flags: SubtreeHints::NODE_ONLY_WIDTH_READS_BASIS
            | SubtreeHints::hold(LayoutUnit::from_raw(width)),
        ..Default::default()
    };
    let hints_list = [
        SubtreeHints::UNPROVEN,
        at_most(64),
        at_most(256),
        SubtreeHints {
            node_flags: SubtreeHints::NODE_NO_OWN_INLINE_BASIS | SubtreeHints::NODE_PX_INLINE,
            ..Default::default()
        },
        SubtreeHints {
            node_flags: SubtreeHints::NODE_NO_OWN_BLOCK_BASIS,
            ..Default::default()
        },
        SubtreeHints {
            node_flags: SubtreeHints::NODE_NO_OWN_BLOCK_OFFER,
            ..Default::default()
        },
    ];
    for mode in [
        WritingMode::HorizontalTb,
        WritingMode::VerticalRl,
        WritingMode::VerticalLr,
        WritingMode::SidewaysRl,
        WritingMode::SidewaysLr,
    ] {
        for direction in [Direction::Ltr, Direction::Rtl] {
            let fixed = Some((u, Definite(true)));
            let narrow = LayoutUnit::from_raw(32);
            for (offer, fixed) in [(u, None), (u, fixed), (narrow, None), (narrow, fixed)] {
                let sp = ConstraintSpace {
                    available: [offer, u].map(Available::Definite),
                    fixed: [fixed, None],
                    percent_basis: [Some(u), Some(u)],
                    writing: Writing { mode, direction },
                    env: EnvRevision(3),
                    ..Default::default()
                };
                for deps in &deps_list {
                    for &hints in &hints_list {
                        let norm = sp.normalize_for(deps, hints);
                        let packed = SpaceId::of_normal_form(&sp, deps, hints)
                            .or_else(|| SpaceId::of_held(&sp, deps, hints))
                            .unwrap();
                        assert_eq!(Some(packed), SpaceId::of(&norm));
                        assert_eq!(packed.unpack(), norm);
                    }
                }
            }
        }
    }
}

#[test]
fn every_packed_field_unpacks() {
    use super::*;
    let unit = LayoutUnit::from_raw;
    let base = ConstraintSpace::default();
    assert_eq!(SpaceId::of(&base), Some(SpaceId::default()));
    let changes: [fn(&mut ConstraintSpace, usize); 6] = [
        |s, i| s.available[i] = Available::MinContent,
        |s, i| s.available[i] = Available::Definite(LayoutUnit::MIN),
        |s, i| s.fixed[i] = Some((LayoutUnit::MAX, Definite(i == 0))),
        |s, i| s.percent_basis[i] = Some(LayoutUnit::from_raw(-1)),
        |s, i| s.ignore_own_size[i] = true,
        |s, i| s.ignore_own_bounds[i] = true,
    ];
    let mut spaces = vec![base];
    for change in changes {
        for axis in 0..2 {
            let mut space = base;
            change(&mut space, axis);
            spaces.push(space);
        }
    }
    spaces.extend([
        ConstraintSpace {
            layout_root: true,
            ..base
        },
        ConstraintSpace {
            late_block: true,
            ..base
        },
        ConstraintSpace {
            new_formatting_context: true,
            ..base
        },
        ConstraintSpace {
            env: EnvRevision(u64::from(u32::MAX)),
            ..base
        },
    ]);
    let packed: Vec<_> = spaces.iter().map(|s| SpaceId::of(s).unwrap()).collect();
    for (i, (space, one)) in spaces.iter().zip(&packed).enumerate() {
        assert_eq!(one.unpack(), *space);
        assert!(packed[..i].iter().all(|other| other != one), "{space:?}");
    }
    for named in [
        ConstraintSpace {
            env: EnvRevision(1 << 32),
            ..base
        },
        ConstraintSpace {
            margin_origin: unit(1),
            ..base
        },
    ] {
        assert_eq!(SpaceId::of(&named), None);
    }
}

/// A flex container answers for any height offered to it with one layout, whatever is below it.
/// The least height and a height to measure against are questions of their own, and so is every
/// height for a container that reads it or passes it on.
#[test]
fn a_flex_container_is_asked_once_for_every_height_offered() {
    use super::*;
    let text_below = SubtreeDeps {
        available_block: 1,
        ..Default::default()
    };
    let flex = SubtreeHints {
        node_flags: SubtreeHints::NODE_NO_OWN_BLOCK_OFFER,
        ..Default::default()
    };
    let offered = |height, fits| ConstraintSpace {
        available: [Available::MaxContent, height],
        ignore_own_size: [false, fits],
        ..Default::default()
    };
    let [low, high] = [64, 128].map(|v| Available::Definite(LayoutUnit::from_raw(v)));
    let same = |hints, a: ConstraintSpace, b: ConstraintSpace| {
        a.normalize_for(&text_below, hints) == b.normalize_for(&text_below, hints)
    };
    for (one, other, once) in [
        (offered(low, false), offered(high, false), true),
        (
            offered(low, false),
            offered(Available::MaxContent, false),
            true,
        ),
        (
            offered(low, false),
            offered(Available::MinContent, false),
            false,
        ),
        (offered(low, true), offered(high, true), false),
    ] {
        assert_eq!(same(flex, one, other), once, "{one:?} {other:?}");
        assert!(!same(SubtreeHints::default(), one, other));
    }
}

#[test]
fn a_node_holds_every_greatest_width_it_can() {
    let px = |px: i32, parts: i32| LayoutUnit::from_raw(px * 64 + parts);
    let held = |width| {
        let mut hints = SubtreeHints {
            node_flags: SubtreeHints::hold(width),
            ..Default::default()
        };
        let held = hints.held_width();
        assert_eq!(hints.node_px_inline(), held.is_some());
        hints.let_go();
        assert_eq!((hints.held_width(), hints.node_px_inline()), (None, false));
        held
    };
    for width in [
        px(0, 1),
        px(1_200, 0),
        px(32_767, 63),
        px(32_768, 0),
        px(100_000, 16),
        px(524_287, 48),
    ] {
        assert_eq!(held(width), Some(width));
    }
    for width in [
        px(-1, 0),
        px(0, 0),
        px(32_768, 1),
        px(524_288, 0),
        px(33_554_431, 0),
    ] {
        assert_eq!(held(width), None, "{width:?}");
    }
}

/// A scroller may leave a row where it is at every height exactly when the record of the row
/// answers for every height.
#[test]
fn a_box_keeps_no_outer_height_where_one_record_answers_for_all() {
    use super::*;
    let at = |height| ConstraintSpace {
        available: [Available::MaxContent, Available::Definite(height)],
        percent_basis: [None, Some(height)],
        ..Default::default()
    };
    let [low, high] = [64, 128].map(LayoutUnit::from_raw).map(at);
    let flags = [
        0,
        SubtreeHints::NODE_NO_OWN_BLOCK_OFFER,
        SubtreeHints::NODE_NO_OWN_BLOCK_BASIS,
        SubtreeHints::NODE_NO_OWN_BLOCK_OFFER | SubtreeHints::NODE_NO_OWN_BLOCK_BASIS,
    ];
    for (available_block, percentage, calc) in [(0, 0, 0), (1, 0, 0), (1, 1, 0), (1, 0, 1)] {
        let deps = SubtreeDeps {
            available_block,
            percentage: [0, percentage],
            calc: [0, calc],
            ..Default::default()
        };
        for node_flags in flags {
            let hints = SubtreeHints {
                node_flags,
                ..Default::default()
            };
            assert_eq!(
                ConstraintSpace::keeps_no_outer_height(&deps, hints),
                low.normalize_for(&deps, hints) == high.normalize_for(&deps, hints)
            );
        }
    }
}
