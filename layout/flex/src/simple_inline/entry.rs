//! The cold flex path's entry: which questions it takes.
use super::*;

#[inline(never)]
pub(crate) fn try_answer_simple_flex(
    kind: &QuestionKind,
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
) -> Option<Result<FrameAnswer, LayoutRefusal>> {
    #[cfg(debug_assertions)]
    if budget.flex_paths.is_some() {
        return None;
    }
    if ctx.provisional.is_some() || !cold.has_builtin(Solver::Flex) {
        return None;
    }
    if let QuestionKind::Intrinsic(input) = kind {
        if cold.recording_obs() {
            return None;
        }
        return crate::intrinsic::try_answer_simple_intrinsic(ctx.node, input, ctx, cold, budget)
            .map(|sizes| Ok(FrameAnswer::Intrinsic(sizes)));
    }
    if cold.is_declined(ctx.node) {
        return None;
    }
    let (QuestionKind::Layout(space) | QuestionKind::Measure(space)) = kind else {
        return None;
    };
    let id = solve_simple_flex(
        ctx.node,
        space,
        ctx.key,
        ctx.provisional,
        ctx,
        cold,
        budget,
        MAX_INLINE_DEPTH,
        false,
    )?;
    Some(Ok(FrameAnswer::Layout(id)))
}
