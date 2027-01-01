//! The panels and anchored popovers of a plan, for the hosts that place them.
use super::is_popover_hide_action;
use crate::sites::{node_bindings, BindingKey};
use alloc::{borrow::Cow, string::String, vec::Vec};
use exact_plan::bytecode::{instructions_of, Instruction};
use exact_plan::{
    BindingsRow, Code, ComponentDefsId, ComponentUsesId, ComponentUsesRow, DerivesId, NodesRow,
    Opcode, Plan, Stdlib, StrId,
};
use exact_schema::{NodeType, PropId};

/// Whether a popover stands beside a box that `position-anchor` names.
pub fn popover_anchor(plan: &Plan) -> bool {
    plan.bindings
        .unique_iter()
        .any(|b| b.is_prop(PropId::PositionAnchor))
}

/// Only a panel can request a side. UIKit chooses the side of a menu.
fn uikit_panel_has(plan: &Plan, placed: impl Fn(&BindingsRow) -> bool) -> bool {
    plan.nodes.iter().any(|node| {
        let bindings = || node_bindings(plan, &node);
        bindings().any(|b| placed(&b))
            && bindings().any(|b| b.is_prop(PropId::Popover))
            && bindings().all(|b| {
                !b.is_prop(PropId::AccessibilityRole)
                    || crate::code::word_domain::<true>(plan, &b, uikit_panel_role)
            })
    })
}

pub fn popover_range(plan: &Plan) -> bool {
    crate::code::any_instruction(plan, |ins| {
        ins.op == Opcode::Command
            && ins.args[1] == 4
            && plan.str(StrId(ins.args[0] as u32)) == "showPopover"
    })
}

pub fn popover_rect(plan: &Plan) -> bool {
    crate::code::any_instruction(plan, |ins| {
        ins.op == Opcode::Command
            && matches!(ins.args[1], 3 | 4)
            && matches!(
                plan.str(StrId(ins.args[0] as u32)),
                "showPopover" | "togglePopover"
            )
    })
}

pub fn uikit_popover_anchor(plan: &Plan) -> bool {
    uikit_panel_has(plan, |b| b.is_prop(PropId::PositionAnchor))
}

/// The presenter of a named anchor is built on the one of a side.
pub fn uikit_popover_side(plan: &Plan) -> bool {
    let side = |b: &BindingsRow| b.is_style(exact_schema::StyleId::PositionArea);
    popover_rect(plan)
        || uikit_popover_anchor(plan)
        || uikit_panel_has(plan, side)
        || plan.bindings.unique_iter().any(|b| side(&b)) && button_opens_anchored(plan)
}

/// Whether a button can open a menu at a named box. Such an app links the code for sides, and the
/// engine refuses a plan that writes a side which its links lack.
fn button_opens_anchored(plan: &Plan) -> bool {
    let word = |node: &NodesRow, prop| crate::literal_text(plan, node, prop);
    let has = |node: &NodesRow, prop| node_bindings(plan, node).any(|b| b.is_prop(prop));
    plan.nodes.iter().any(|menu| {
        has(&menu, PropId::PositionAnchor)
            && plan.nodes.iter().any(|button| {
                has(&button, PropId::Popovertarget)
                    && !word(&button, PropId::Popovertargetaction)
                        .is_some_and(is_popover_hide_action)
                    && word(&button, PropId::Popovertarget)
                        .is_none_or(|target| word(&menu, PropId::Id) == Some(target))
            })
    })
}

/// The boxes a panel can be. One that scrolls is a `ScrollView` or a `List`.
pub fn uikit_panel_box(node: &NodesRow) -> bool {
    [NodeType::View, NodeType::ScrollView, NodeType::List]
        .iter()
        .any(|&kind| node.node_type == kind as u8)
}

pub fn uikit_panel_role(role: &str) -> bool {
    matches!(role, "dialog" | "group" | "generic" | "alert" | "status")
}

pub fn uikit_panel_mode(mode: &str) -> bool {
    matches!(mode, "auto" | "manual")
}

pub struct PanelCommand<'a> {
    pub target: Cow<'a, str>,
    pub source: Option<Cow<'a, str>>,
    pub opens: bool,
    pub range: bool,
}

/// Collect literal modal targets for source checks or panel calls for UIKit admission.
/// A jump into an argument list means the last arm alone cannot prove its value.
pub fn panel_commands(
    plan: &Plan,
    #[cfg(not(exact_core_product))] modals: bool,
) -> Option<alloc::vec::Vec<PanelCommand<'_>>> {
    collect_commands(
        plan,
        #[cfg(not(exact_core_product))]
        modals,
        false,
        |opens, count, [first, last]| {
            let (target, source) = match (opens, count) {
                (true, 2) => (first?, last),
                (true, 3 | 4) => (first?, Some(last?)),
                (false, 1) => (last?, None),
                _ => return None,
            };
            Some(PanelCommand {
                target,
                source,
                opens,
                range: count == 4,
            })
        },
    )
}

/// Whether an action opens a popover at an element that it names. A call without a source ends
/// with `none`, whatever its target is.
pub fn names_popover_source(plan: &Plan) -> bool {
    plan.actions.iter().any(|row| {
        let mut none = false;
        let mut code = exact_plan::bytecode::instructions_of(plan.code_at(row.body));
        code.any(|ins| {
            let Ok(ins) = ins else { return true };
            let before = core::mem::replace(&mut none, ins.op == Opcode::None);
            !before
                && ins.op == Opcode::Command
                && matches!(
                    plan.str(StrId(ins.args[0] as u32)),
                    "showPopover" | "togglePopover"
                )
        })
    })
}

/// AppKit only needs to prove the identities of range anchors.
#[cfg(not(exact_core_product))]
pub fn range_sources(plan: &Plan) -> Option<alloc::vec::Vec<&str>> {
    collect_commands(
        plan,
        false,
        true,
        |opens, _, [target, source]| match source {
            Some(Cow::Borrowed(s)) if opens && target.as_deref() != Some(s) => Some(s),
            _ => None,
        },
    )
}

/// A string argument is a sequence of literal and prop fragments. Substitute
/// both arguments at the same call before following a forwarding wrapper.
#[derive(Clone, Copy)]
enum Part<'a> {
    Text(&'a str),
    Prop(ComponentDefsId, u32),
}

type Word<'a> = Vec<Part<'a>>;

fn push<'a>(
    plan: &'a Plan,
    stack: &mut Vec<Option<Word<'a>>>,
    ins: &Instruction,
    budget: &mut usize,
    depth: usize,
) -> Option<()> {
    *budget = budget.checked_sub(1)?;
    let arg = ins.args[0] as u32;
    let word = match ins.op {
        Opcode::None => None,
        Opcode::Str => Some(Vec::from([Part::Text(plan.str(StrId(arg)))])),
        Opcode::LoadDerive => Some(if let Some((def, index)) = plan.component_prop(arg) {
            Vec::from([Part::Prop(def, index)])
        } else {
            expression(plan, plan.derive(DerivesId(arg)).body, budget, depth + 1)?
        }),
        Opcode::Call if arg == Stdlib::ToString as u32 => {
            stack.last()?.as_ref()?;
            return Some(());
        }
        Opcode::Concat => {
            let right = stack.pop()??;
            stack.last_mut()?.as_mut()?.extend(right);
            return Some(());
        }
        _ => return None,
    };
    stack.push(word);
    Some(())
}

fn expression<'a>(
    plan: &'a Plan,
    code: Code,
    budget: &mut usize,
    depth: usize,
) -> Option<Word<'a>> {
    if depth > 64 {
        return None;
    }
    let mut stack = Vec::new();
    let mut steps = instructions_of(plan.code_at(code));
    while let Some(step) = steps.next() {
        let ins = step.ok()?;
        if ins.op == Opcode::Return && stack.len() == 1 && steps.next().is_none() {
            return stack.pop()?;
        }
        push(plan, &mut stack, &ins, budget, depth)?;
    }
    None
}

fn substitute<'a>(
    plan: &'a Plan,
    word: &[Part<'a>],
    call: &ComponentUsesRow,
    budget: &mut usize,
) -> Option<Word<'a>> {
    *budget = budget.checked_sub(word.len())?;
    let mut out = Vec::new();
    for &part in word {
        match part {
            Part::Text(_) => out.push(part),
            Part::Prop(def, index) => {
                if call.def != def {
                    return None;
                }
                let arg = call.args.iter().nth(index as usize)?;
                out.extend(expression(plan, plan.arg(arg).expr, budget, 0)?);
            }
        }
    }
    Some(out)
}

fn text<'a>(word: &[Part<'a>]) -> Option<Cow<'a, str>> {
    if let [Part::Text(s)] = word {
        return Some(Cow::Borrowed(s));
    }
    let mut out = String::new();
    for &part in word {
        let Part::Text(s) = part else { return None };
        if out.len().saturating_add(s.len()) > 4096 {
            return None;
        }
        out.push_str(s);
    }
    Some(Cow::Owned(out))
}

/// Resolve an ID from its innermost call out to the page.
pub fn panel_id<'a>(plan: &'a Plan, code: Code, path: &[ComponentUsesId]) -> Option<Cow<'a, str>> {
    let mut budget = 4096;
    let mut word = expression(plan, code, &mut budget, 0)?;
    for &call in path {
        word = substitute(plan, &word, plan.component_use(call), &mut budget)?;
    }
    text(&word)
}

fn each_pair<'a>(
    plan: &'a Plan,
    ids: [Option<Word<'a>>; 2],
    visit: &mut impl FnMut([Option<Cow<'a, str>>; 2]) -> Option<()>,
) -> Option<()> {
    let mut pending = Vec::from([ids]);
    let mut budget = 1 << 20;
    while let Some(ids) = pending.pop() {
        let owner = ids.iter().flatten().flatten().find_map(|part| match part {
            Part::Prop(def, _) => Some(*def),
            _ => None,
        });
        if let Some(def) = owner {
            let mut calls = plan
                .component_uses
                .iter()
                .filter(|u| u.def == def)
                .peekable();
            calls.peek()?;
            for call in calls {
                let mut pair = [None, None];
                for (i, word) in ids.iter().enumerate() {
                    if let Some(word) = word {
                        pair[i] = Some(substitute(plan, word, call, &mut budget)?);
                    }
                }
                pending.push(pair);
            }
        } else {
            let mut pair = [None, None];
            for (i, word) in ids.iter().enumerate() {
                if let Some(word) = word {
                    pair[i] = Some(text(word)?);
                }
            }
            visit(pair)?;
        }
    }
    Some(())
}

fn collect_commands<'a, T>(
    plan: &'a Plan,
    #[cfg(not(exact_core_product))] modals: bool,
    ranges_only: bool,
    command: impl Fn(bool, u64, [Option<Cow<'a, str>>; 2]) -> Option<T>,
) -> Option<alloc::vec::Vec<T>> {
    let mut commands = alloc::vec::Vec::new();
    let candidate = |name: &str| matches!(name, "showPopover" | "togglePopover" | "hidePopover");
    #[cfg(not(exact_core_product))]
    let candidate = |s: &str| (modals && s == "showModal") || (!modals && candidate(s));
    if !plan.strings.iter().any(candidate) {
        return Some(commands);
    }
    for row in plan.actions.iter() {
        let mut joins = alloc::collections::BTreeSet::new();
        let mut args: Vec<Option<Word>> = Vec::new();
        let mut budget = 4096;
        for ins in exact_plan::bytecode::instructions_of(plan.code_at(row.body)) {
            let ins = ins.ok()?;
            if joins.remove(&ins.pc) {
                args.clear();
                budget = 4096;
            }
            let word = || plan.str(StrId(ins.args[0] as u32));
            match ins.op {
                Opcode::Jump | Opcode::JumpIfFalse | Opcode::JumpIfNone => {
                    joins.insert(ins.args[0] as usize);
                }
                Opcode::Command if (!ranges_only || ins.args[1] == 4) && candidate(word()) => {
                    #[cfg(not(exact_core_product))]
                    if modals
                        && !matches!(args.last(), Some(Some(parts)) if matches!(&parts[..], [Part::Text(_)]))
                    {
                        continue;
                    }
                    let opens = matches!(word(), "showPopover" | "togglePopover");
                    let last = args.pop()?;
                    // AppKit needs the editor even when the target is read from state.
                    // UIKit also requires the first word for every sourced command.
                    let first = if ins.args[1] == 1 {
                        None
                    } else {
                        args.pop().flatten()
                    };
                    each_pair(plan, [first, last], &mut |words| {
                        commands.push(command(opens, ins.args[1], words)?);
                        Some(())
                    })?;
                }
                _ if push(plan, &mut args, &ins, &mut budget, 0).is_some() => continue,
                _ => {}
            }
            args.clear();
            budget = 4096;
        }
    }
    Some(commands)
}

#[cfg(not(exact_core_product))]
#[test]
fn panel_ids_must_be_literal_at_every_call() {
    let page = r#"component App:
  state other = "two"
  view:
    column:
      Menu(panel="one", anchor="left")
      Menu(panel="two", anchor="right")
component Menu(panel: string, anchor: string):
  action open:
    showPopover(panel, source=anchor)
  action dismiss:
    hidePopover(panel)
  view:
    row:
      button "Open" press=open appearance="none"
      button "Hide" press=dismiss appearance="none"
"#;
    let plan = contract::compile(page).unwrap();
    assert_eq!(plan.component_uses.len(), 2);
    let ids = panel_commands(&plan, false).unwrap();
    let mut pairs: Vec<_> = ids
        .iter()
        .map(|c| (c.target.as_ref(), c.source.as_deref(), c.opens))
        .collect();
    pairs.sort();
    assert_eq!(
        pairs,
        [
            ("one", None, false),
            ("one", Some("left"), true),
            ("two", None, false),
            ("two", Some("right"), true)
        ]
    );
    for invalid in [r#"panel="two""#, r#"anchor="right""#] {
        let dynamic = page.replace(
            invalid,
            &format!("{}=other", invalid.split('=').next().unwrap()),
        );
        let plan = contract::compile(&dynamic).unwrap();
        assert!(panel_commands(&plan, false).is_none(), "{dynamic}");
    }
}
