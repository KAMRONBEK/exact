//! Chunk-shared single-range incremental patch for plain horizontal block containers
//! in cold-inline mode, with the 4-condition margin-strut early stop.
use super::{in_flow_space, simple_child_ok, solve_simple_child, ChildSolvers};
use crate::geometry::*;
#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;
use exact_layout::*;

/// Lays out only the children of `node` that changed since `pf`, and moves the ones after
/// them. The caller drops the observations of a patch that returns `None`.
#[allow(clippy::too_many_arguments)]
pub(super) fn try_patch_prev_block(
    node: NodeKey,
    sp: &ConstraintSpace,
    key: Option<(SpaceId, Epoch)>,
    info: &NodeInfo<'_>,
    pf: FragmentId,
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
    depth: u8,
    solvers: ChildSolvers,
) -> Option<FragmentId> {
    let tree = ctx.tree;
    let calc = tree.calc_table();
    let (s, kids) = (info.style, info.children);
    let metrics = Metrics::new(s, sp, calc).ok()?;
    let separate = tree.parent(node).is_none() || sp.new_formatting_context || crate::separate(s);
    // A patch can skip the entire prefix, but baseline collection reads
    // it. A leading legend belongs to the border, outside that scan.
    if !crate::resume::container(&metrics, s, sp, separate)
        || !crate::resume::child_style_ok(tree.style(*kids.first()?))
    {
        return None;
    }
    let inner_w = metrics.inner(0)?;
    let target_w = metrics.used(0, Z);
    let norm = sp.normalize_for(info.deps, info.hints);
    let prev_space_id = ctx.arena.with(pf, |f| {
        let ok = f.node == node
            && info.style_epoch <= f.key.1
            && f.children.len() == kids.len()
            && f.padding == metrics.padding
            && f.border == s.border
            && f.size.width == target_w
            && f.proof == HeightProof::Measured
            && f.provisional == ctx.provisional
            && f.out_of_flow.is_empty()
            && f.overflow == border_box(f.size);
        ok.then_some(f.key.0)
    })?;
    if ctx.arena.space(prev_space_id) != norm {
        return None;
    }
    let mut first_dirty: Option<usize> = None;
    let mut last_dirty = 0usize;
    for (i, &ch) in kids.iter().enumerate() {
        let clean = !cold.has_patched(ch)
            && ctx
                .arena
                .prev_child_at(pf, i, ch)
                .is_some_and(|(_, epoch)| epoch == tree.epoch(ch));
        if !clean {
            if first_dirty.is_none() {
                first_dirty = Some(i);
            }
            last_dirty = i;
            if last_dirty - first_dirty.unwrap() >= 16 {
                return None;
            }
        }
    }
    let first = first_dirty?;
    let needed = ((kids.len() - first).min(32) as u32)
        .saturating_mul(3)
        .saturating_add(4);
    if budget.remaining < needed {
        return None;
    }
    let (mut cursor, mut pending) = if let Some(prev_i) = first.checked_sub(1) {
        let p = ctx.arena.with(pf, |f| f.children.get(prev_i).copied())?;
        let prev_key = kids[prev_i];
        let prev_style = tree.style(prev_key);
        if !crate::resume::child_style_ok(prev_style) {
            return None;
        }
        let prev_m = block_margins(prev_style, Some(inner_w), calc).ok()?;
        if prev_m.top < Z || prev_m.bottom < Z {
            return None;
        }
        let (prev_h, prev_end, prev_sc) = ctx.arena.with(p.fragment, |f| {
            (f.size.height, f.end_margin_strut, f.self_collapsing)
        });
        if prev_sc {
            return None;
        }
        (
            LayoutSum::ZERO.add_unit(p.offset.y).add_unit(prev_h),
            margin(prev_end, prev_m.bottom),
        )
    } else {
        (
            LayoutSum::ZERO.add_unit(metrics.start.y),
            MarginStrut::default(),
        )
    };
    let rec_obs = cold.recording_obs();
    let prev_serial = if rec_obs {
        Some(cold.prev_serial(node)?)
    } else {
        None
    };
    let mut list = ctx.arena.with(pf, |f| f.children.clone());
    let basis = [Some(inner_w), None];
    let mut touched = 0u32;
    for i in first..=last_dirty {
        let ch = kids[i];
        let cinfo = tree.node_info(ch);
        let cs = cinfo.style;
        if !crate::resume::child_style_ok(cs) {
            return None;
        }
        let m = block_margins(cs, basis[0], calc).ok()?;
        if m.top < Z || m.bottom < Z {
            return None;
        }
        let strut = margin(pending, m.top);
        let base = cursor.saturate_to_unit();
        let child_space = in_flow_space(cs, &cinfo, m, inner_w, None, strut, sp.env, calc);
        let reused = cold.reuse_child(ctx.arena, None, (ch, &cinfo), &child_space);
        let (child_id, child_run, child) = if let Some((id, _)) = reused {
            (id, 0, ctx.arena.read_child(id, cs)?)
        } else {
            if !simple_child_ok(tree, ch, &cinfo, depth, solvers) {
                return None;
            }
            let child_prev = ctx.arena.prev_child_at(pf, i, ch).map(|(id, _)| id);
            solve_simple_child(
                (ch, &cinfo),
                &child_space,
                child_prev,
                ctx,
                cold,
                budget,
                depth,
            )?
        };
        let x = metrics.start.x + m.left;
        let placed_ok = ctx.arena.with(child_id, |f| {
            crate::resume::child_placed_ok(f, cs, m, x, inner_w, metrics.start.x)
        });
        if child.self_collapsing || !placed_ok {
            ctx.arena.release(child_id);
            return None;
        }
        let lead = if child_space.new_formatting_context {
            sum(strut)
        } else {
            child.bfc_block_offset.unwrap_or_else(|| sum(strut))
        };
        let offset_y = base + lead;
        if let Some(pser) = prev_serial {
            cold.record_obs(ColdObs::layout(
                ctx.arena,
                (node, Solver::Block, pser),
                (ch, cs.display.child_solver(), child_run),
                child_id,
            ));
        }
        list.replace(
            ctx.arena,
            i,
            PlacedChild {
                fragment: child_id,
                offset: point(x, offset_y),
            },
        );
        ctx.arena.release(child_id);
        cursor = cursor.add_unit(offset_y - base).add_unit(child.size.height);
        pending = margin(child.end_margin_strut, m.bottom);
        touched += 1;
    }
    for i in (last_dirty + 1)..kids.len() {
        let ch = kids[i];
        let cs = tree.style(ch);
        if !crate::resume::child_style_ok(cs) {
            return None;
        }
        let m = block_margins(cs, basis[0], calc).ok()?;
        if m.top < Z || m.bottom < Z {
            return None;
        }
        let old = *list.get(i)?;
        let (old_space_id, old_h, old_end, old_sc, old_bfc_off, old_ok) =
            ctx.arena.with(old.fragment, |f| {
                (
                    f.key.0,
                    f.size.height,
                    f.end_margin_strut,
                    f.self_collapsing,
                    f.bfc_block_offset,
                    crate::resume::child_placed_ok(
                        f,
                        cs,
                        m,
                        old.offset.x,
                        inner_w,
                        metrics.start.x,
                    ),
                )
            });
        if old_sc || !old_ok {
            return None;
        }
        let child_bfc = crate::separate(cs) || tree.has_measured_leaf(ch);
        let strut = margin(pending, m.top);
        if !child_bfc && ctx.arena.space(old_space_id).margin_strut != strut {
            return None;
        }
        let base = cursor.saturate_to_unit();
        let lead = if child_bfc {
            sum(strut)
        } else {
            old_bfc_off.unwrap_or_else(|| sum(strut))
        };
        let offset_y = base + lead;
        if i > 0 && offset_y == old.offset.y {
            break;
        }
        if budget.remaining < 3 {
            return None;
        }
        list.replace(
            ctx.arena,
            i,
            PlacedChild {
                fragment: old.fragment,
                offset: point(metrics.start.x + m.left, offset_y),
            },
        );
        cursor = cursor.add_unit(offset_y - base).add_unit(old_h);
        pending = margin(old_end, m.bottom);
        touched += 1;
    }
    let last = *list.get(kids.len() - 1)?;
    let last_style = tree.style(kids[kids.len() - 1]);
    // The end of the flow is read from its offset, which a relative inset moves.
    if !crate::resume::child_style_ok(last_style) {
        return None;
    }
    let last_m = block_margins(last_style, basis[0], calc).ok()?;
    let (last_h, last_end, last_sc) = ctx.arena.with(last.fragment, |f| {
        (f.size.height, f.end_margin_strut, f.self_collapsing)
    });
    if last_sc {
        return None;
    }
    let end_cursor = LayoutSum::ZERO
        .add_unit(last.offset.y)
        .add_unit(last_h)
        .add_unit(sum(margin(last_end, last_m.bottom)));
    let height = metrics.used(1, end_cursor.sub_unit(metrics.start.y).saturate_to_unit());
    if height < ctx.arena.with(pf, |f| f.size.height)
        && !ctx.arena.holds_overflow(tree, &list, last_dirty, height)
    {
        return None;
    }
    let baselines = crate::resume::compute_baselines(ctx.arena, tree, kids, &list)?;
    let size = LayoutSize {
        width: target_w,
        height,
    };
    budget.charge(touched.saturating_mul(3).saturating_add(3));
    let frag = Fragment {
        node,
        size,
        children: list,
        padding: metrics.padding,
        border: s.border,
        baselines,
        overflow: border_box(size),
        bfc_block_offset: Some(sp.bfc_offset.map_or(sum(sp.margin_strut), |p| p.y)),
        proof: HeightProof::Measured,
        provisional: ctx.provisional,
        ..Default::default()
    };
    let id = ctx.arena.insert_box(key, sp, info, frag);
    if let Some(pser) = prev_serial {
        cold.set_last_serial(pser);
        cold.record_bookmark(node, id, pser);
    }
    Some(id)
}
