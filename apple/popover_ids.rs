//! The ids that popovers and menus have, and the nodes that can have one.
use super::all_closed_words;
use exact_plan::{BindingsRow, NodesId, Opcode, Plan, Stdlib, StrId};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum IdPiece {
    Lit(String),
    Any,
}

const MAX_ID_PATTERN_BYTES: usize = 4096;
const MAX_ID_PATTERN_PIECES: usize = 64;

fn concat_id_pieces(mut left: Vec<IdPiece>, right: Vec<IdPiece>) -> Vec<IdPiece> {
    for piece in right {
        match (left.last_mut(), piece) {
            (_, IdPiece::Lit(s)) if s.is_empty() => {}
            (Some(IdPiece::Lit(a)), IdPiece::Lit(b)) => a.push_str(&b),
            (Some(IdPiece::Any), IdPiece::Any) => {}
            (_, piece) => left.push(piece),
        }
    }
    left
}

/// Extract the alternating literal/wildcard pattern of a straight-line template `id`
/// binding, returning `None` (unconstrained wildcard) for branches, unsupported flow,
/// or expressions exceeding the allocation budget
pub(super) fn id_pattern_with_budget(
    plan: &Plan,
    binding: &BindingsRow,
    mut rem_bytes: usize,
    mut rem_pieces: usize,
) -> Option<Vec<IdPiece>> {
    use exact_plan::bytecode::instructions_of;
    use Opcode as Op;
    let (mut stack, mut locals): (Vec<Vec<IdPiece>>, Vec<Vec<IdPiece>>) = (Vec::new(), Vec::new());
    let (body, _) = plan.read_code_at(binding.expr);
    let mut code = instructions_of(body);
    let charge = |rem_bytes: &mut usize, rem_pieces: &mut usize, bytes: usize, pieces: usize| {
        *rem_bytes = rem_bytes.checked_sub(bytes)?;
        *rem_pieces = rem_pieces.checked_sub(pieces)?;
        Some(())
    };
    while let Some(ins) = code.next() {
        let ins = ins.ok()?;
        match ins.op {
            Op::Str => {
                let text = plan.str(StrId(u32::try_from(ins.args[0]).ok()?));
                if text.is_empty() {
                    stack.push(Vec::new());
                } else {
                    charge(&mut rem_bytes, &mut rem_pieces, text.len(), 1)?;
                    stack.push(vec![IdPiece::Lit(text.to_owned())]);
                }
            }
            Op::Concat => {
                let (right, left) = (stack.pop()?, stack.pop()?);
                let merge_bytes = match (left.last(), right.first()) {
                    (Some(IdPiece::Lit(a)), Some(IdPiece::Lit(b))) => {
                        a.len().saturating_add(b.len())
                    }
                    _ => 0,
                };
                charge(&mut rem_bytes, &mut rem_pieces, merge_bytes, right.len())?;
                stack.push(concat_id_pieces(left, right));
            }
            Op::BindLocal => locals.push(stack.pop()?),
            Op::LoadLocal => {
                let local = locals.get(usize::try_from(ins.args[0]).ok()?)?;
                let bytes = local
                    .iter()
                    .map(|p| if let IdPiece::Lit(s) = p { s.len() } else { 0 })
                    .sum();
                charge(&mut rem_bytes, &mut rem_pieces, bytes, local.len())?;
                stack.push(local.clone());
            }
            Op::DropLocal => _ = locals.pop()?,
            Op::Pop => _ = stack.pop()?,
            Op::Return if stack.len() == 1 && code.next().is_none() => return stack.pop(),
            op => {
                let arity = match op {
                    Op::Number
                    | Op::Bool
                    | Op::Unit
                    | Op::None
                    | Op::LoadSlot
                    | Op::LoadDerive
                    | Op::LoadResource
                    | Op::LoadParam
                    | Op::LoadItem
                    | Op::LoadIndex
                    | Op::LoadBound => 0,
                    Op::Field | Op::Neg | Op::Not | Op::Some => 1,
                    Op::Add
                    | Op::Sub
                    | Op::Mul
                    | Op::Div
                    | Op::Rem
                    | Op::Eq
                    | Op::Ne
                    | Op::Lt
                    | Op::Le
                    | Op::Gt
                    | Op::Ge => 2,
                    Op::Call => u8::try_from(ins.args[0])
                        .ok()
                        .and_then(Stdlib::from_wire)?
                        .arity(),
                    _ => return None,
                };
                stack.truncate(stack.len().checked_sub(arity)?);
                charge(&mut rem_bytes, &mut rem_pieces, 0, 1)?;
                stack.push(vec![IdPiece::Any]);
            }
        }
    }
    None
}

pub(super) fn open_id_pattern(plan: &Plan, binding: &BindingsRow) -> Vec<IdPiece> {
    id_pattern_with_budget(plan, binding, MAX_ID_PATTERN_BYTES, MAX_ID_PATTERN_PIECES)
        .unwrap_or_else(|| vec![IdPiece::Any])
}

/// Sound match check for strictly alternating non-empty `Lit` and `Any` segments
pub(super) fn pattern_may_match(pieces: &[IdPiece], mut word: &str) -> bool {
    let mut slice = pieces;
    if let Some((IdPiece::Lit(first), rest)) = slice.split_first() {
        let_or_return!(Some(tail) = word.strip_prefix(first.as_str()) => false);
        (word, slice) = (tail, rest);
    }
    if let Some((IdPiece::Lit(last), rest)) = slice.split_last() {
        let_or_return!(Some(head) = word.strip_suffix(last.as_str()) => false);
        (word, slice) = (head, rest);
    }
    return_if!(slice.is_empty() => word.is_empty());
    slice.iter().all(|piece| match piece {
        IdPiece::Any => true,
        IdPiece::Lit(lit) => word.find(lit.as_str()).is_some_and(|pos| {
            word = &word[pos + lit.len()..];
            true
        }),
    })
}

/// Can the target and id have a common value, including in repeated content?
pub fn may_target(plan: &Plan, target: &BindingsRow, id: &BindingsRow) -> bool {
    let a = open_id_pattern(plan, target);
    let b = open_id_pattern(plan, id);
    !patterns_apart(&a, &b)
        && !all_closed_words(plan, id, |s| !pattern_may_match(&a, s))
        && !all_closed_words(plan, target, |s| !pattern_may_match(&b, s))
}

/// Whether the fixed text at either end keeps two patterns from naming the same id.
pub(super) fn patterns_apart(a: &[IdPiece], b: &[IdPiece]) -> bool {
    use IdPiece::Lit;
    matches!((a.first(), b.first()), (Some(Lit(a)), Some(Lit(b)))
        if !a.starts_with(b.as_str()) && !b.starts_with(a.as_str()))
        || matches!((a.last(), b.last()), (Some(Lit(a)), Some(Lit(b)))
            if !a.ends_with(b.as_str()) && !b.ends_with(a.as_str()))
}

/// The nodes of a plan by the one word of a binding, so that a menu reads no others.
pub(super) struct ByWord {
    fixed: BTreeMap<String, Vec<NodesId>>,
    /// The nodes whose word is computed or a choice.
    open: Vec<NodesId>,
}

impl ByWord {
    pub(super) fn new(
        nodes: impl Iterator<Item = NodesId>,
        word: impl Fn(NodesId) -> Option<String>,
    ) -> Self {
        let (mut fixed, mut open) = (BTreeMap::<_, Vec<_>>::new(), Vec::new());
        for id in nodes {
            match word(id) {
                Some(word) => fixed.entry(word).or_default().push(id),
                None => open.push(id),
            }
        }
        Self { fixed, open }
    }

    /// The nodes that `word` can name, or every node for a word that is not fixed.
    pub(super) fn may_be<'a>(
        &'a self,
        word: Option<&str>,
        visit: impl Fn() + Copy + 'a,
    ) -> impl Iterator<Item = NodesId> + 'a {
        let known = word
            .and_then(|word| self.fixed.get(word))
            .into_iter()
            .inspect(move |_| visit());
        let all = word
            .is_none()
            .then(|| self.fixed.values().inspect(move |_| visit()));
        let fixed = known.chain(all.into_iter().flatten()).flatten();
        fixed.chain(&self.open).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_menu_reads_only_the_nodes_that_its_id_can_name() {
        let words = [Some("a"), None, Some("b"), Some("a")];
        let word = |id: NodesId| words[id.0 as usize].map(str::to_owned);
        let index = ByWord::new((0..4).map(NodesId), word);
        let may_be = |word| index.may_be(word, || {}).map(|id| id.0).collect::<Vec<_>>();
        assert_eq!(may_be(Some("a")), [0, 3, 1]);
        assert_eq!(may_be(Some("c")), [1]);
        assert_eq!(may_be(None), [0, 3, 2, 1]);
    }
}
