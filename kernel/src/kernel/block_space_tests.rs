//! Where a host shows a block (LLP 1123 D2): in a container of its own, its subtree's frames in the
//! block's space; in the document's surface, in its parent's, at the parent's border box, with every
//! owner-space quantity still the block's.
use super::*;
use crate::generated::StyleProps;
use crate::kernel::{BlockAxis, HostBlock, ScrollTerms};
use crate::wire::Op;
use crate::{NodeType, Offer, StyleId, StyleValue};

/// A page whose root holds a field 62 points tall, then a column filling the rest that holds the
/// route 2, an owner with a 390 by 782 block, and 5, a scroller filling the route.
fn page() -> Kernel {
    page_with(&[], &[5])
}

/// [`page`] with `more` made and styled, and the route holding `route` in order.
fn page_with(more: &[(ViewId, &[(StyleId, &str)])], route: &[ViewId]) -> Kernel {
    let mut k = Kernel::with_monospace();
    let mut ops: Vec<Op> = [1, 2, 3, 4]
        .into_iter()
        .map(|id| Op::CreateView {
            id,
            node_type: NodeType::View,
        })
        .collect();
    for id in std::iter::once(5).chain(more.iter().map(|(id, _)| *id)) {
        ops.push(Op::CreateView {
            id,
            node_type: NodeType::View,
        });
    }
    let column = [
        (StyleId::Display, "flex"),
        (StyleId::FlexDirection, "column"),
    ];
    ops.push(style(
        1,
        &[&column[..], &[(StyleId::Height, "844")]].concat(),
    ));
    ops.push(style(3, &[(StyleId::Height, "62")]));
    ops.push(style(
        4,
        &[
            (StyleId::FlexGrow, "1"),
            (StyleId::PositionType, "relative"),
        ],
    ));
    ops.push(style(2, &column));
    ops.push(style(
        5,
        &[(StyleId::FlexGrow, "1"), (StyleId::OverflowY, "scroll")],
    ));
    for (id, rows) in more {
        ops.push(style(*id, rows));
    }
    ops.extend([children(1, &[3, 4]), children(4, &[2]), children(2, route)]);
    ops.push(Op::AttachRoot { id: 1 });
    k.apply(0, 1, &ops).unwrap();
    let block = HostBlock {
        tactic: Default::default(),
        width: BlockAxis::Is(390.0),
        height: BlockAxis::Is(782.0),
    };
    k.set_host_block(2, Some(block)).unwrap();
    lay_out(&mut k);
    k
}

fn style(id: ViewId, texts: &[(StyleId, &str)]) -> Op {
    let mut patch = StyleProps::default();
    for (row, text) in texts {
        let value = match text.parse::<f64>() {
            Ok(n) => StyleValue::Number(n),
            Err(_) => StyleValue::Text((*text).into()),
        };
        patch.set_dynamic(*row, &value).unwrap();
    }
    Op::SetStyle {
        id,
        patch: Box::new(patch),
    }
}

fn children(id: ViewId, children: &[ViewId]) -> Op {
    Op::SetChildren {
        id,
        children: children.to_vec(),
    }
}

fn lay_out(k: &mut Kernel) {
    k.compute_layout(1, Offer::definite(390.0, 844.0)).unwrap();
}

fn origin(k: &Kernel, id: ViewId) -> (f32, f32) {
    let f = k.node(id).unwrap().frame;
    (f.x, f.y)
}

fn terms(k: &Kernel, id: ViewId) -> ScrollTerms {
    let key = k.arena.key(k.arena.slot_of(id).unwrap());
    k.scroll_terms(key).unwrap()
}

#[test]
fn a_block_in_the_document_lies_at_its_parent_and_one_of_its_own_at_its_origin() {
    // In a space of its own, as the native hosts show it, the route is at the block's origin; in
    // the document's surface it is where its parent lies, below the field, and so is what it holds
    let mut k = page();
    assert_eq!((origin(&k, 2), origin(&k, 5)), ((0.0, 0.0), (0.0, 0.0)));
    assert_eq!(k.set_block_space(2, BlockSpace::Document), Ok(true));
    assert_eq!(k.set_block_space(2, BlockSpace::Document), Ok(false));
    lay_out(&mut k);
    assert_eq!((origin(&k, 2), origin(&k, 5)), ((0.0, 62.0), (0.0, 62.0)));
    // Its owner's space is the block's still, as the geometry facts read it
    assert_eq!(k.frame_space(5), Some((Some(2), (0.0, -62.0))));
    // A parent that moves takes the block with it
    k.apply(1, 2, &[style(3, &[(StyleId::Height, "100")])])
        .unwrap();
    lay_out(&mut k);
    assert_eq!((origin(&k, 2), origin(&k, 5)), ((0.0, 100.0), (0.0, 100.0)));
}

#[test]
fn a_scrollers_terms_are_the_blocks_wherever_the_block_shows() {
    // Under a 47-point top band and a 34-point bottom one, the scroller in the route reaches the
    // top band and takes the same in either space
    let band = Some([47.0, 0.0, 34.0, 0.0]);
    let mut own = page();
    own.set_owner_band(2, band, &[]).unwrap();
    lay_out(&mut own);
    let mut document = page();
    document.set_owner_band(2, band, &[]).unwrap();
    document.set_block_space(2, BlockSpace::Document).unwrap();
    lay_out(&mut document);
    assert_eq!(terms(&own, 5).reach[0], 47.0);
    assert_eq!(terms(&own, 5), terms(&document, 5));
    assert_eq!(origin(&document, 2).1 - origin(&own, 2).1, 62.0);
}

#[test]
fn a_box_with_no_block_has_no_block_space() {
    let mut k = page();
    assert!(k.set_block_space(4, BlockSpace::Document).is_err());
}

#[test]
fn a_scrollers_own_bar_is_the_blocks_wherever_the_block_shows() {
    // A 44-point top bar on the scroller's scrollport, under the 47-point band, is its inset in
    // either space, its slot published where its block's frames are
    let bar = [(StyleId::SafeAreaBar, "top"), (StyleId::Height, "44")];
    let at = |space: BlockSpace| {
        let mut k = page_with(&[(6, &bar)], &[5]);
        k.apply(1, 2, &[children(5, &[6])]).unwrap();
        k.set_owner_band(2, Some([47.0, 0.0, 34.0, 0.0]), &[])
            .unwrap();
        k.set_block_space(2, space).unwrap();
        lay_out(&mut k);
        terms(&k, 5)
    };
    let own = at(BlockSpace::Own);
    assert_eq!(own.reserved[0], Some(91.0));
    assert_eq!(at(BlockSpace::Document), own);
}

#[test]
fn a_block_in_the_document_inside_another_lies_at_its_parent_whichever_was_given_first() {
    // 7, a route in 8 below a 30-point header in the route 2, is given its block before 2: it is
    // published after 2, where 8 lies, and follows 2 when the field above 2 grows
    let header = [(StyleId::Height, "30")];
    let holder = [
        (StyleId::FlexGrow, "1"),
        (StyleId::PositionType, "relative"),
    ];
    let mut k = page_with(&[(9, &header), (8, &holder), (7, &[])], &[9, 8]);
    k.apply(1, 2, &[children(8, &[7])]).unwrap();
    let block = |height| HostBlock {
        tactic: Default::default(),
        width: BlockAxis::Is(390.0),
        height: BlockAxis::Is(height),
    };
    k.set_host_block(2, None).unwrap();
    k.set_host_block(7, Some(block(752.0))).unwrap();
    k.set_host_block(2, Some(block(782.0))).unwrap();
    for id in [2, 7] {
        k.set_block_space(id, BlockSpace::Document).unwrap();
    }
    lay_out(&mut k);
    assert_eq!((origin(&k, 2), origin(&k, 7)), ((0.0, 62.0), (0.0, 92.0)));
    k.apply(2, 3, &[style(3, &[(StyleId::Height, "100")])])
        .unwrap();
    lay_out(&mut k);
    assert_eq!((origin(&k, 2), origin(&k, 7)), ((0.0, 100.0), (0.0, 130.0)));
}

#[test]
fn a_block_back_in_its_own_space_or_given_anew_is_at_its_origin() {
    let mut k = page();
    k.set_block_space(2, BlockSpace::Document).unwrap();
    lay_out(&mut k);
    assert_eq!(k.set_block_space(2, BlockSpace::Own), Ok(true));
    lay_out(&mut k);
    assert_eq!(origin(&k, 2), (0.0, 0.0));
    // A block given anew, as a split's pane takes a route, is its own until its host says otherwise
    k.set_block_space(2, BlockSpace::Document).unwrap();
    let pane = HostBlock {
        tactic: Default::default(),
        width: BlockAxis::Is(200.0),
        height: BlockAxis::Is(782.0),
    };
    k.set_host_block(2, Some(pane)).unwrap();
    lay_out(&mut k);
    assert_eq!(origin(&k, 2), (0.0, 0.0));
}

#[test]
fn owner_block_returns_a_content_owners_allocation() {
    let mut k = page();
    lay_out(&mut k);
    assert_eq!(
        k.owner_block(2),
        Some(crate::Frame {
            x: 0.0,
            y: 0.0,
            width: 390.0,
            height: 782.0,
        })
    );
    assert_eq!(k.owner_block(5), None, "descendant is not an owner");
    k.set_block_space(2, BlockSpace::Document).unwrap();
    lay_out(&mut k);
    assert_eq!(
        k.owner_block(2),
        Some(crate::Frame {
            x: 0.0,
            y: 62.0,
            width: 390.0,
            height: 782.0,
        })
    );
    // An open top-layer popover with a host block is not a content owner (D2)
    k.apply(
        2,
        3,
        &[
            Op::CreateView {
                id: 9,
                node_type: NodeType::View,
            },
            Op::SetProp {
                id: 9,
                prop: crate::PropId::Popover,
                value: crate::PropValue::Str("manual".into()),
            },
            Op::SetChildren {
                id: 2,
                children: vec![5, 9],
            },
        ],
    )
    .unwrap();
    k.set_host_block(
        9,
        Some(HostBlock {
            tactic: Default::default(),
            width: BlockAxis::Is(120.0),
            height: BlockAxis::Is(80.0),
        }),
    )
    .unwrap();
    lay_out(&mut k);
    assert_eq!(k.owner_block(9), None, "top-layer popover is not an owner");
    // An owner under a `display: none` ancestor is hidden (`held.hidden`) and returns None
    k.apply(3, 4, &[style(4, &[(StyleId::Display, "none")])])
        .unwrap();
    lay_out(&mut k);
    assert_eq!(k.owner_block(2), None, "hidden owner block returns None");
}
