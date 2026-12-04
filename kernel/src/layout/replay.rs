//! The boundaries a layout's changes stay inside (`prepare_boundaries`), replayed deepest first.
use super::*;

// A non-visible overflow on both axes establishes a formatting context and
// prevents descendants' scrollable overflow/margins from escaping the box.
// Whether its size depends on its content is the engine's record to prove.
pub(super) fn boundary_style(s: &taffy::Style) -> bool {
    s.display != taffy::Display::None
        && !s.position.is_out_of_flow()
        && matches!(
            s.overflow.x,
            taffy::Overflow::Hidden | taffy::Overflow::Scroll
        )
        && matches!(
            s.overflow.y,
            taffy::Overflow::Hidden | taffy::Overflow::Scroll
        )
}

/// Whether `s` is a box that does not clip whose replay may stand for its
/// layout (`boundary_for`): in flow, a flex or grid container, so its
/// children's margins stay inside it, its width and height lengths and its
/// bounds none of its parent's percentages or a keyword. Its replay is kept
/// only where its size, baselines and overflow reach stand (`replay`), and
/// not while columns or pages fragment boxes (`boundary_for`), which a
/// replay would not.
pub(super) fn fixed(s: &taffy::Style) -> bool {
    let length = |d: taffy::Dimension| d.into_option().is_some();
    let bound = |d: taffy::Dimension| d.is_auto() || length(d);
    matches!(s.display, taffy::Display::Flex | taffy::Display::Grid)
        && !s.position.is_out_of_flow()
        && length(s.size.width)
        && length(s.size.height)
        && [s.min_size, s.max_size]
            .iter()
            .all(|b| bound(b.width) && bound(b.height))
}

/// Replay each boundary from its saved input. Where a replay's parent-facing
/// output changed, its parent is marked and the root pass lays it out. A
/// boundary no other change reached (`placing`, `resizing`) keeps its flow's
/// layout: only what it holds absolutely, or its `resized` items' cross
/// sizes, changed (`place_with_measure`). Returns the replays that held.
pub(super) fn replay(
    taffy: &mut TaffyTree<MeasureContext>,
    baselines_unread: &IdSet<NodeId>,
    changes: &mut absolute::Changes,
    boundaries: Vec<(NodeId, LayoutInput, taffy::tree::LayoutOutput)>,
    measure: &mut MeasureFn<'_>,
) -> Result<usize, LayoutError> {
    let (mut held, mut kept) = (0, 0);
    // In debug, every box placed so in a small tree is checked, the first in
    // a large one (each check copies the tree).
    #[cfg(debug_assertions)]
    let (mut check, small) = (true, taffy.total_node_count() <= 512);
    for (node, input, previous) in boundaries {
        let (placing, resizing, resized) = (&changes.placing, &changes.resizing, &changes.resized);
        let alone = placing.contains(&node) || resizing.contains(&node);
        let placed = (alone && !taffy.dirty(node).unwrap_or(true))
            .then(|| {
                let resized = |c| resizing.contains(&node) && resized.contains(&c);
                taffy.place_with_measure(node, input, previous, resized, &mut *measure)
            })
            .flatten();
        // In debug, the general way: the box laid out whole, as it now holds.
        #[cfg(debug_assertions)]
        if let Some(placed) = placed.filter(|_| std::mem::take(&mut check) || small) {
            let mut general = taffy.clone();
            general.mark_dirty_to(node, node);
            let whole = general.compute_boundary_with_measure(node, input, &mut *measure);
            assert_eq!(placed, whole, "a box laid out whole agrees");
            // A hidden child's order is whatever its cache last kept.
            let shown = |c: &NodeId| {
                taffy
                    .style(*c)
                    .is_ok_and(|s| s.display != taffy::Display::None)
            };
            for child in taffy.child_ids(node).filter(shown) {
                assert_eq!(
                    taffy.unrounded_layout(child),
                    general.unrounded_layout(child),
                    "its children are where its layout puts them"
                );
            }
        }
        let mut output = match placed {
            Some(output) => output,
            None => {
                if alone {
                    taffy.mark_dirty_to(node, node);
                }
                taffy.compute_boundary_with_measure(node, input, &mut *measure)
            }
        };
        // Both axes clip here; the changed internal extent is published on
        // this box but cannot contribute to an ancestor's scrollable extent.
        // A containing block that does not clip (`absolute.rs`) contributes
        // only where its overflow passes its border box.
        let border = taffy.unrounded_layout(node).border;
        if taffy.style(node).is_ok_and(boundary_style)
            || absolute::same_reach(&output, &previous, border)
        {
            output.scrollable_overflow_rect = previous.scrollable_overflow_rect;
        }
        if baselines_unread.contains(&node) {
            output.baselines = previous.baselines;
        }
        if output != previous {
            if let Some(parent) = taffy.parent(node) {
                taffy
                    .mark_dirty(parent)
                    .map_err(|e| LayoutError::Engine(format!("boundary: {e:?}")))?;
            }
        } else {
            held += 1;
            kept += usize::from(placed.is_some());
            #[cfg(debug_assertions)]
            if taffy.style(node).is_ok_and(|s| !boundary_style(s)) {
                changes.kept_fixed.push(node);
            }
        }
    }
    #[cfg(test)]
    {
        changes.placed_alone = kept;
    }
    #[cfg(not(test))]
    let _ = kept;
    for set in [&mut changes.resized, &mut changes.resizing] {
        if set.capacity() > 64 {
            *set = IdSet::default();
        } else {
            set.clear();
        }
    }
    Ok(held)
}

/// In debug, each box that does not clip kept as its replay left it, in a
/// tree of up to 512 boxes, against its tree laid out from nothing, after
/// the root pass.
pub(super) fn check(
    taffy: &TaffyTree<MeasureContext>,
    (root, available): (NodeId, taffy::Size<taffy::AvailableSpace>),
    changes: &mut absolute::Changes,
    measure: &mut MeasureFn<'_>,
) {
    #[cfg(debug_assertions)]
    {
        let kept = std::mem::take(&mut changes.kept_fixed);
        if kept.is_empty() || taffy.total_node_count() > 512 {
            return;
        }
        let mut general = taffy.clone();
        let mut boxes = vec![root];
        while let Some(n) = boxes.pop() {
            let _ = general.mark_dirty(n);
            boxes.extend(general.child_ids(n));
        }
        let _ = general.compute_layout_with_measure(root, available, &mut *measure);
        let shown = |c: &NodeId| {
            taffy
                .style(*c)
                .is_ok_and(|s| s.display != taffy::Display::None)
        };
        for node in kept {
            let mut boxes = vec![node];
            while let Some(n) = boxes.pop() {
                assert_eq!(
                    taffy.unrounded_layout(n),
                    general.unrounded_layout(n),
                    "a replay kept where a layout from nothing puts it"
                );
                boxes.extend(taffy.child_ids(n).filter(shown));
            }
        }
    }
    #[cfg(not(debug_assertions))]
    let _ = (taffy, root, available, changes, measure);
}
