//! Web projection for plan operations and standard functions (LLP 1177.010 W1).
//! Exhaustive matches require a disposition for each new Opcode and Stdlib row.
//! expr_tests.rs checks these against the runner and web/tests/expr-chrome.json.

use crate::control_emission::{choose, pick};
use crate::diagnostic::reject_if;
use crate::plan::Plan;
use crate::projection::props::idref::IdText;
use crate::resource::{guarded, quote, slots, transactional};
use crate::visit_writes::finite_writes;
use exact_plan::{Code, Opcode, Stdlib, TypeKind, TypesId, Value};

#[path = "expr_alternatives.rs"]
mod alternatives;
#[path = "expr_analysis.rs"]
mod analysis;
#[path = "expr_calls.rs"]
mod calls;
#[path = "expr_component_derives.rs"]
pub(crate) mod component_derives;
#[path = "expr_finite.rs"]
mod finite_eval;
#[path = "expr_fns.rs"]
pub(crate) mod fns;
use finite_eval::StyleType;
pub(crate) use finite_eval::{
    alternative_path, finite_lower as finite_style, start_strings, StyleChoice, StyleFacts, Swatch,
};
#[path = "expr_lower.rs"]
mod lowered;
pub(crate) use lowered::{collect, collect_with_sites, expr, finite, lower, CollectedError};
#[path = "expr_print.rs"]
mod printer;
#[path = "expr_scope.rs"]
mod scope;
#[path = "expr_script.rs"]
mod scripts;
pub(crate) use analysis::{
    capture_thunk, constant, constant_guards, id_text, indexed, navigation_hints,
};
use analysis::{hint_values, reused, Navigation};
pub(crate) use calls::{
    arithmetic_call, arithmetic_fn, can_refuse as call_can_refuse, check as call_check, function,
    opcode, scalar_math, CallCheck,
};
pub(crate) use printer::{
    action_arguments, can_refuse, conditional, event_arguments, fold_function, fold_values,
    page_read, primitive, primitive_arity, print, request_expr, request_refusal,
};
use printer::{call, literal, merge_entries, optional_result};
pub(crate) use scripts::{finite_helper, script, SCRIPT_START};

#[path = "dataset.rs"]
pub(crate) mod dataset;

/// What the web does with one operation or function.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Disposition {
    /// Emit reached helpers only. Fold constant calls with the runner at build time.
    Lowered(&'static str),
    /// Lowered, and compared by another fixture, which the reason names.
    Elsewhere(&'static str),
    /// Not lowered; the reason says what lowering it waits on.
    Refused(&'static str),
}

#[path = "expr_helpers.rs"]
mod helpers;
pub(crate) use helpers::{call_form, checked_concat, concat_fits, Helper, Helpers};

/// The names the rows and arms around an expression bind, outermost first,
/// one frame a row or arm, as the runner pushes them (LoadItem, LoadIndex and
/// LoadBound count frames from the innermost).
type Frame = (Option<String>, Option<String>, bool, Option<u32>);

// Cloned lexical scopes in a row contribute to one set of lazy reads.
pub(crate) type RangeReads = std::rc::Rc<std::cell::RefCell<std::collections::BTreeSet<u32>>>;

// Only a taken read fills a local. Each walk starts with fresh values.
pub(crate) fn range_locals(reads: &RangeReads) -> String {
    let mut setup = String::new();
    for read in reads.borrow().iter() {
        setup.push_str(&format!("let $d{read};"));
    }
    setup
}

impl Scope {
    pub(crate) fn initializer() -> Self {
        Self {
            initializing: true,
            ..Self::default()
        }
    }
}

// Quoted strings escape control characters. NUL already marks shared literals.
pub(crate) const REPLY_READ: char = '\x02';

#[derive(Clone, Default)]
pub(crate) struct Scope {
    fn_arity: u16,
    /// The script lands beside the page's functions, so it can call them.
    pub(crate) shares_fns: bool,
    /// A shared function uses the action's list counter.
    pub(crate) inherits_steps: bool,
    initializing: bool,
    pub turns: bool,
    proofs: Option<std::rc::Rc<analysis::ProofCache>>,
    proof_kind: Option<analysis::ProofKind>,
    inline: Option<std::rc::Rc<printer::Inline>>,
    unfolded: Option<std::rc::Rc<finite_eval::Unfolded>>,
    pub(crate) pending_derives: Option<crate::derive::Pending>,
    /// Compiler-owned callee capture used during single-pass derive lowering.
    pub(crate) derive_callees: Option<crate::derive::CalleeMap>,
    /// This is the function of a derive, which has the values found so far.
    in_derive_function: bool,
    pub(crate) gesture: bool,
    pub(crate) ordered: bool,
    pub(crate) page: bool,
    pub(crate) timer_clock: bool,
    pub(crate) timer_gate: bool,
    /// The body runs for a caller that is not the person, so it leaves their view alone.
    pub(crate) tool: bool,
    pub(crate) root_background: bool,
    pub(crate) swatch: Option<Swatch>,
    pub(crate) svg_length: Option<exact_kernel_style::StyleId>,
    pub(crate) numeric_style: Option<exact_kernel_style::StyleId>,
    pub(crate) block_gutter: bool,
    pub(crate) flat: bool,
    pub(crate) named_frames: bool,
    pub(crate) direct_rows: bool,
    pub(crate) shared_press: bool,
    pub(crate) root_text: bool,
    pub(crate) fixed_fields: bool,
    pub(crate) range_reads: Option<RangeReads>,
    pub(crate) instances: bool,
    /// The visit whose own state a request reads, by name.
    pub(crate) visit: Option<&'static str>,
    /// Mark reads of this mutation's result until its handler has a caller.
    pub(crate) reply_slot: Option<u32>,
    pub(crate) qualified_keys: bool,
    pub alternatives: bool,
    pub(crate) lazy_conditions: bool,
    pub(crate) string_choices: bool,
    pub(crate) validate_only: bool,
    unprinted: bool,
    pub(crate) optional_style: bool,
    pub(crate) finite_items: bool,
    credential_alternatives: Option<fn(&str) -> bool>,
    // Recursive probes share a counter. Ordinary script emission has none.
    budget: Option<std::rc::Rc<std::cell::Cell<usize>>>,
    pub(crate) command_site: Option<crate::commands::HandlerSite>,
    /// The action whose body this is.
    pub(crate) action: Option<exact_plan::ActionsId>,
    /// The body runs in a component's callback, whose last parameter is the event `e`.
    pub(crate) callback_event: bool,
    command_args: Option<exact_plan::ArgsRange>,
    /// The actions of `then=` around this body.
    results: Vec<u32>,
    authored_data: dataset::Scope,
    pub(crate) guarded_resource: bool,
    /// Active compiled-once component def `(def_id, props_start, props_len, carrier_region)`
    /// while lowering inside `_c<def_id>(k, $p, $a, $s)` (`LLP 1243.002` D3).
    pub(crate) component_def: Option<(u32, u32, u32, u32)>,
    /// Whether the active compiled-once component def receives `$a` (action props) or `$s` (slot).
    pub(crate) component_def_has_actions: bool,
    pub(crate) component_def_has_slot: bool,
    pub(crate) enclosing_list: Option<std::rc::Rc<str>>,
    pub(crate) enclosing_kept: Option<std::rc::Rc<str>>,
    /// A direct call appends writes to its caller's turn.
    pub(crate) shared_stores: bool,
    /// A caller of this action can lengthen a list that the action reads.
    counts_steps: bool,
    frames: Vec<Frame>,
    // The innermost frames still exist where an owner's expression runs.
    shift: u32,
}

/// A printed value: its script, whether it is a number, string, bool or null,
/// whether it is an option, a failure record, and its value when the build
/// knows it.
#[derive(Clone, Default)]
struct Entry {
    js: String,
    template: Option<Box<finite_eval::Template>>,
    style_type: Option<StyleType>,
    // This sequence has no elements on the current expression path.
    empty: bool,
    condition_key: Option<String>,
    condition_taken: Option<bool>,
    subject: Option<std::rc::Rc<printer::Subject>>,
    scalar: bool,
    /// A closed literal or a reference to one. Reading it cannot fail or observe a write.
    const_literal: bool,
    option: bool,
    option_tag: Option<bool>,
    failure: bool,
    needs_resource_projection: bool,
    value: Option<Value>,
    // A literal `#id` in this list.
    picture: Option<String>,
    fragments: Option<std::rc::Rc<Vec<String>>>,
    credential: alternatives::Evidence,
    id_text: Option<Box<IdText>>,
    choice: Option<std::rc::Rc<(Condition, Entry, Entry)>>,
    negates: Option<Box<Condition>>,
    binding: Option<(String, usize)>,
    projection: Option<(String, u32)>,
    slot: Option<u32>,
    /// Literal alternatives from a lookup, a fixed list or a component’s calls.
    among: Option<Value>,
    /// A row or prop always has one of these values. A lookup can also miss.
    closed: bool,
    carried: bool,
    forwards: bool,
    // Static UTF-8 byte upper bound for strings and scalar number/bool proof for short path segments.
    text_bound: Option<usize>,
    number_text: bool,
    bool_text: bool,
    scalar_text: bool,
    bool_val: bool,
    lazy_derive: Option<(u32, Option<exact_plan::ArmsId>)>,
    // A root list already held for the lifetime of a callback's enclosing derive.
    callback_list: Option<(char, u32)>,
}

#[derive(Clone, Default)]
struct Condition {
    js: String,
    key: Option<String>,
    taken: Option<bool>,
    subject: Option<std::rc::Rc<printer::Subject>>,
}

impl Condition {
    fn key(&self) -> &str {
        self.key.as_deref().unwrap_or(&self.js)
    }
}

impl Entry {
    // A known result can still wrap a binding that must run. Only a bare
    // literal can be discarded when printing a timer gate.
    fn literal_bool(&self) -> Option<bool> {
        match self.js.as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        }
    }

    fn selected_arm(&self, scope: &Scope) -> Option<bool> {
        if scope.timer_gate {
            self.literal_bool()
        } else if scope.finite_items || scope.string_choices {
            self.value.as_ref()?.as_bool()
        } else {
            None
        }
    }

    fn condition_identity(&self) -> &str {
        self.condition_key.as_deref().unwrap_or(&self.js)
    }

    /// The bytes of its script or of its key, which can grow without the script.
    fn longest(&self) -> usize {
        self.js.len().max(self.condition_identity().len())
    }

    fn condition(&self) -> Condition {
        Condition {
            js: self.js.clone(),
            key: self.condition_key.clone(),
            taken: self.condition_taken,
            subject: self.subject.clone(),
        }
    }

    fn id_text(&mut self) -> Option<IdText> {
        self.id_text
            .take()
            .map(|proof| *proof)
            .or_else(|| Some(IdText::Constant(self.value.as_ref()?.as_str()?.into())))
    }
}

fn entry(js: String, scalar: bool) -> Entry {
    Entry {
        js,
        scalar,
        ..Entry::default()
    }
}

/// A store or the second of two literal suffixes can consume a checked join
/// directly. Keep a computed pair available to share across choice arms.
fn consumes_concat(
    next: &[exact_plan::bytecode::Instruction],
    args: &[Entry],
    scope: &Scope,
    call: Option<usize>,
    join: Option<usize>,
    callback: Option<usize>,
) -> bool {
    match next {
        [store, ..] if store.op == Opcode::StoreSlot => true,
        [suffix, outer, ..] if suffix.op == Opcode::Str && outer.op == Opcode::Concat => {
            !scope.page
                && scope.budget.is_none()
                && !scope.string_choices
                && args[1].const_literal
                && !args[0].js.starts_with("$concat(")
                && [call, join, callback]
                    .into_iter()
                    .flatten()
                    .all(|end| outer.pc < end)
        }
        _ => false,
    }
}

/// Maximum UTF-8 byte length for folding two literal strings at compile time.
const FOLD_CONCAT_MAX: usize = 256;

fn fold_concat(args: &[Entry]) -> Option<Entry> {
    let a = args[0].value.as_ref()?.as_str()?;
    let b = args[1].value.as_ref()?.as_str()?;
    if a.len().checked_add(b.len())? > FOLD_CONCAT_MAX {
        return None;
    }
    known(Value::str(&format!("{a}{b}")))
}

/// A value the build knows, printed as its literal.
fn known(v: Value) -> Option<Entry> {
    let option = matches!(v, Value::Option(_));
    let bool_val = matches!(v, Value::Bool(_));
    let scalar_text = bool_val || matches!(v, Value::Number(_));
    let text_bound = v.as_str().map(str::len);
    Some(Entry {
        js: literal(&v)?,
        scalar: !option,
        const_literal: true,
        option,
        option_tag: match &v {
            Value::Option(payload) => Some(payload.is_some()),
            _ => None,
        },
        scalar_text,
        bool_val,
        text_bound,
        value: Some(v),
        ..Entry::default()
    })
}

impl AsRef<str> for Entry {
    fn as_ref(&self) -> &str {
        &self.js
    }
}

type Checked<T> = Result<T, String>;

pub(crate) use alternatives::matches as any_finite_alternative;

fn lower_checked(
    plan: &Plan,
    code: Code,
    scope: &Scope,
    errors: Option<&mut Vec<CollectedError>>,
    traps: &mut bool,
    navigation: Option<&mut Navigation<'_>>,
) -> Checked<Entry> {
    let ops = crate::plan::decode(plan, code).map_err(|e| format!("{e:?}"))?;
    let calls = fns::calls(plan, code, scope);
    let locals = (0..scope.fn_arity)
        .map(|i| entry(format!("{{{i}}}"), true))
        .collect();
    lower_ops(
        plan, code, &ops, calls, locals, scope, errors, traps, navigation,
    )
}

#[path = "expr_ops.rs"]
mod ops;
use ops::lower_ops;
#[cfg(test)]
#[path = "expr_fn_tests.rs"]
mod fn_tests;

#[cfg(test)]
#[path = "expr_shared_fns_tests.rs"]
pub(crate) mod shared_fn_tests;
