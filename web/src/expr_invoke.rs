use super::*;
use exact_plan::bytecode::Instruction;

#[allow(clippy::too_many_arguments)]
pub(super) fn lower(
    plan: &Plan,
    ops: &[Instruction],
    scope: &Scope,
    stack: &mut Slots,
    indexed: &mut Option<(usize, u64)>,
    navigation: Option<&mut Navigation<'_>>,
    callback_reads: &mut std::collections::BTreeSet<String>,
    traps: &mut bool,
    ordered: bool,
    budget: Option<bool>,
    checked: impl FnOnce(&mut Entry),
) -> Checked<Entry> {
    let i = &ops[0];
    let id = i.args[0] as u32;
    Ok(match i.op {
        Opcode::CallFn => {
            let row = plan.functions.get(id as usize).ok_or("function index")?;
            let at =
                (stack.len().checked_sub(usize::from(row.arity))).ok_or("call_fn arguments")?;
            let scalar_text = stack[at..].iter().all(|a| a.scalar_text);
            let args = stack.write_from(at).drain(at..).map(|arg| arg.js).collect();
            let form = arithmetic_fn(plan, row)?;
            let mut value = entry(arithmetic_call(&form, args), true);
            value.scalar_text = scalar_text;
            if ordered {
                checked(&mut value);
            }
            value
        }
        _ if indexed.is_some_and(|(pc, _)| pc == i.pc) => {
            let (_, field) = indexed.take().unwrap();
            let key = pop(stack)?.js;
            let rows = pop(stack)?.js;
            let mut index = printer::search_field(&rows, field, &key);
            if ordered {
                checked(&mut index);
            }
            index
        }
        _ if id == Stdlib::RangeFrame as u32 => {
            let end = pop(stack)?.js;
            let start = pop(stack)?.js;
            let target = pop(stack)?.js;
            entry(
                format!("rangeFrame({target},{start},{end},typeof k==='undefined'?null:k)"),
                false,
            )
        }
        _ if id == Stdlib::ScrollMetrics as u32 => {
            let target = pop(stack)?.js;
            let js = format!("scrollMetrics({target},typeof k==='undefined'?null:k)");
            let option = true;
            Entry {
                option,
                ..entry(js, false)
            }
        }
        _ if id == Stdlib::LangOf as u32 => {
            let page = pop(stack)?.js;
            let target = pop(stack)?.js;
            let js = format!("langOf({target},typeof k==='undefined'?null:k,{page})");
            entry(js, false)
        }
        _ if id == Stdlib::Frame as u32 || id == Stdlib::Measure as u32 => {
            let target = pop(stack)?;
            let measure = id == Stdlib::Measure as u32;
            entry(
                format!(
                    "elementGeometry({},typeof k==='undefined'?null:k,{measure})",
                    target.js
                ),
                false,
            )
        }
        _ if scope.numeric_style.is_some() && id == Stdlib::ToString as u32 => {
            let arg = pop(stack)?;
            finite_eval::Template::slot(arg)
        }
        _ if scope.timer_clock && id == Stdlib::PerformanceNow as u32 => {
            entry("$clockAt".into(), true)
        }
        _ if id == Stdlib::PerformanceNow as u32 && crate::admission::clock::action_clock(plan) => {
            entry("actionElapsed()".into(), true)
        }
        _ => {
            let function = Stdlib::from_wire(id as u8).ok_or("resource standard function")?;
            let mut forwards = false;
            if let Some(nav) = navigation {
                if matches!(
                    function,
                    Stdlib::Go
                        | Stdlib::Push
                        | Stdlib::Replace
                        | Stdlib::ReplaceCovered
                        | Stdlib::Open
                        | Stdlib::Reset
                ) {
                    if let Some(address) = stack.last() {
                        hint_values(address, nav.hints);
                        forwards = address.carried && matches!(function, Stdlib::Go | Stdlib::Push);
                    }
                }
            }
            let known = scope
                .credential_alternatives
                .is_some()
                .then(|| alternatives::call(plan, id, stack))
                .flatten();
            let list = stack.iter().nth_back(1);
            let among = list
                .filter(|_| function == Stdlib::At)
                .and_then(|list| list.value.clone());
            let short_encode = id == Stdlib::EncodeRouteSegment as u32
                && stack.last().is_some_and(|a| a.number_text || a.bool_text);
            let membership = list
                .filter(|_| function == Stdlib::Includes)
                .and_then(|list| list.callback_list);
            let mut printed = if let Some((kind, source)) = membership {
                let key = pop(stack)?;
                let list = pop(stack)?;
                let name = format!("$members{kind}{source}");
                callback_reads.insert(name.clone());
                Helper::Membership.require(plan);
                entry(
                    format!("({name}??=$membership({}))({})", list.js, key.js),
                    true,
                )
            } else {
                Entry {
                    forwards,
                    among,
                    ..call(
                        plan,
                        stack.arguments(function.arity()),
                        function,
                        traps,
                        ordered,
                        budget,
                        known.as_ref(),
                    )?
                }
            };
            // An immediate mapping checks the range and produces the
            // final list at this same point, even for a discarded result.
            let mapped = budget.is_none()
                && id == Stdlib::Range as u32
                && ops.get(1).is_some_and(|next| next.op == Opcode::Map);
            if ordered
                && !mapped
                && !short_encode
                && printer::can_refuse(plan, i)
                && printed.value.is_none()
            {
                checked(&mut printed);
            }
            if let Some(known) = known {
                alternatives::attach(printed, known)
            } else {
                printed
            }
        }
    })
}
