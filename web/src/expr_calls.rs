//! Refusal effects of the runner's standard calls, over admitted arguments
//! and linked capabilities. The plan roster supplies the exhaustive domain.

use super::Disposition;
use exact_plan::bytecode::{stdlib_checks_string_extent, stdlib_list_stepped};
use exact_plan::{Opcode, Stdlib};

const ACTION: &str = "an action's parameter or effect, lowered into the page's turn; compared by the press, feed and saves fixtures";
const GEOMETRY: &str = "an action's layout read; the page carries no layout reader";

pub(crate) fn scalar_math(f: Stdlib) -> bool {
    use Stdlib::*;
    matches!(
        f,
        Floor | Ceil | Round | Max | Min | Sin | Cos | Sqrt | Cbrt | Atan2 | Exp | Log | Pow
    )
}

/// The disposition of operation `op`.
#[rustfmt::skip]
pub(crate) const fn opcode(op: Opcode) -> Disposition {
    use Disposition::*;
    use Opcode as O;
    match op {
        O::Number | O::Bool | O::Str => Lowered("a literal"),
        O::None => Lowered("null"),
        O::Some => Lowered("its value; an option inside an option is refused"),
        O::Unit => Lowered("undefined"),
        O::LoadSlot => Lowered("the page's state variable"),
        O::LoadDerive => Lowered("a kept derive slot, pulled from its declared inputs"),
        O::LoadResource => Lowered("resources[i].value"),
        O::LoadItem | O::LoadIndex | O::LoadBound => Lowered("the name its enclosing row or arm binds, by depth"),
        O::Field => Lowered("{0}[i]"),
        O::Record | O::List => Lowered("[{0},{1}]"),
        O::Add | O::Concat => Lowered("({0}+{1})"),
        O::Sub => Lowered("({0}-{1})"),
        O::Mul => Lowered("({0}*{1})"),
        O::Div => Lowered("({0}/{1})"),
        O::Rem => Lowered("({0}%{1})"),
        O::CountScalars => Lowered("$scalars({0})"),
        O::Neg => Lowered("(-{0})"),
        O::Eq | O::Ne => Lowered("({0}==={1}) beside a scalar, else equal({0},{1})"),
        O::Lt => Lowered("({0}<{1})"),
        O::Le => Lowered("({0}<={1})"),
        O::Gt => Lowered("({0}>{1})"),
        O::Ge => Lowered("({0}>={1})"),
        O::Not => Lowered("(!{0})"),
        O::Jump | O::JumpIfFalse | O::JumpIfNone => Lowered("a conditional expression or statements, with equal arm stack shapes"),
        O::Unwrap | O::Pop | O::BindLocal | O::DropLocal | O::Return => Lowered("the stack discipline it states"),
        O::LoadLocal => Lowered("the local, by its index from the first"),
        O::CallFn => Elsewhere("arithmetic functions, checked by the scalar and mapped score pages"),
        O::Call => Lowered("by the function's own disposition"),
        O::Map => Lowered("{0}.map((x,i)=>body)"),
        O::Filter => Lowered("{0}.filter((x,i)=>body)"),
        O::PendingResource => Lowered("resources[i].pending"),
        O::FailedResource => Lowered("resources[i].failed"),
        O::FailureResource => Lowered("resources[i].failure"),
        O::PendingKey => Lowered("sendKeys(mutations[i]).includes({0})"),
        O::LoadParam | O::StoreSlot | O::Send | O::SendKey | O::Refresh | O::PendingMutation | O::FailedMutation
        | O::FailureMutation => Elsewhere(ACTION),
        O::HasMoreResource | O::CappedResource | O::FailedMoreResource | O::PendingMoreResource
        | O::FailureMoreResource | O::MoreResource | O::RetryResource
        | O::CurrentResource => Elsewhere("the paginated source schedule and its host differential"),
        O::Command => Elsewhere("the declared browser command table, released after commit"),
        O::CallActionProp => Elsewhere("the component factory callback, checked by the framed press fixture"),
        O::NativeProps => Refused("a native host's command or attributes, with no web carrier"),
    }
}

/// The disposition of standard function `f`.
#[rustfmt::skip]
pub(crate) const fn function(f: Stdlib) -> Disposition {
    use Disposition::*;
    use Stdlib as F;
    match f {
        F::Length => Lowered("{0}.length"),
        F::IsEmpty => Lowered("({0}.length===0)"),
        F::ToString => Lowered("String({0})"),
        F::Floor => Lowered("Math.floor({0})"),
        F::Ceil => Lowered("Math.ceil({0})"),
        F::Round => Lowered("Math.round({0})"),
        F::Max => Lowered("Math.max({0},{1})"),
        F::Min => Lowered("Math.min({0},{1})"),
        F::Includes => Lowered("{0}.includes({1})"),
        F::IndexOf => Lowered("{0}.indexOf({1})"),
        F::StartsWith => Lowered("{0}.startsWith({1})"),
        F::EndsWith => Lowered("{0}.endsWith({1})"),
        F::Trim => Lowered("{0}.trim()"),
        F::ToLowerCase => Lowered("{0}.toLowerCase()"),
        F::ToUpperCase => Lowered("{0}.toUpperCase()"),
        F::Normalize => Lowered("{0}.normalize({1})"),
        F::Graphemes => Lowered("$segments({0})"),
        F::IsIdeographic => Lowered("/\\p{Ideographic}/u.test({0})"),
        F::FoldAccents => Lowered("$foldAccents({0})"),
        F::FoldLatinAccents => Lowered("$foldLatinAccents({0})"),
        F::FirstGraphemes => Lowered("$graphemes({0},{1})"),
        F::CanonicalLocale => Lowered("$locale({0})"),
        F::EncodeURIComponent => Lowered("encodeURIComponent({0})"),
        F::Join => Lowered("{0}.join({1})"),
        F::Concat => Lowered("{0}.concat({1})"),
        F::Flat => Lowered("{0}.flat()"),
        F::Sum => Lowered("{0}.reduce((s,x)=>s+x,0)"),
        F::First => Lowered("({0}[0]??null)"),
        F::At => Lowered("({0}.at({1})??null)"),
        F::EscapeHtml => Lowered("$escapeHtml({0})"),
        F::ReplaceAll => Lowered("{0}.replaceAll({1},{2}).toWellFormed()"),
        F::Split => Lowered("{0}.split({1}).map(p=>p.toWellFormed())"),
        F::Slice => Lowered("$slice({0},{1},{2})"),
        F::ParseNumber => Lowered("$num({0})"),
        F::ToFixed => Lowered("$fixed({0},{1})"),
        F::Range => Lowered("$range({0})"),
        F::SortBy => Lowered("$sort({0},{1},{2})"),
        F::Sin => Lowered("$sin({0})"),
        F::Cos => Lowered("$cos({0})"),
        F::Sqrt => Lowered("Math.sqrt({0})"),
        F::Cbrt => Lowered("$cbrt({0})"),
        F::Atan2 => Lowered("$atan2({0},{1})"),
        F::Exp => Lowered("$exp({0})"),
        F::Log => Lowered("$log({0})"),
        F::Pow => Lowered("$pow({0},{1})"),
        F::Map | F::Filter => Refused("never a call: the compiler writes the Map and Filter operations"),
        F::Push | F::Replace | F::ReplaceCovered | F::Go | F::Open | F::Reset | F::Stack | F::Top | F::Depth | F::SearchParam | F::EncodeRouteSegment
        | F::Params | F::Fragment | F::Back | F::Select => Elsewhere("a route function, lowered by routes::call where the page carries a router; compared by the routes check"),
        F::UtcOffsetAt => Lowered("$utcOffsetAt({0},{1})"),
        F::FormatShortcut => Lowered("$shortcut({0},{1})"),
        F::TimestampAt => Lowered("$timestampAt({0},{1},{2})"),
        F::FormatTime => Lowered("$time({0},{1},{2})"),
        F::FormatDate => Lowered("$date({0},{1},{2})"),
        F::FormatDateRange => Lowered("$dateRange({0},{1},{2})"),
        F::FormatDuration => Lowered("$duration({0},{1},{2})"),
        F::RelativeTime => Lowered("$relativeTime({0},{1})"),
        F::FormatDay => Lowered("$day({0},{1},{2},{3})"),
        F::FormatNumber => Lowered("$decimal({0})"),
        F::CalendarAdd => Lowered("$calendarAdd({0},{1},{2})"),
        F::CalendarDiff => Lowered("$calendarDiff({0},{1},{2})"),
        F::FormatDecimal => Lowered("$units({0},{1})"),
        F::T => Lowered("$t({0},{1},{2})"),
        F::PerformanceNow => Elsewhere("the elapsed time sampled once for an admitted timer action"),
        F::Frame | F::Measure | F::RangeFrame | F::ScrollMetrics | F::LangOf => Refused(GEOMETRY),
        F::ElementFromPoint | F::ElementsFromPoint => Elsewhere("the elements under a point, read in an action"),
        F::QuerySelectorAll => Elsewhere("a mounted data selector scoped to the action root"),
        F::SharedFiles => Refused("a received share's files, which the web host does not receive"),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum CallCheck {
    Total,
    Refuses,
    ListWork,
    StringExtent,
}

pub(crate) const fn check(function: Stdlib) -> CallCheck {
    use CallCheck::*;
    use Stdlib::*;
    if stdlib_checks_string_extent(function) {
        return StringExtent;
    }
    if stdlib_list_stepped(function) {
        return match function {
            Slice | Includes | IndexOf => ListWork,
            _ => Refuses,
        };
    }
    match function {
        SortBy | ToFixed | FormatNumber | FormatDecimal | Map | Filter | Frame | RangeFrame
        | Measure | ElementFromPoint | ElementsFromPoint | QuerySelectorAll | ScrollMetrics
        | LangOf => Refuses,
        // Route verbs return the previous value and report a declined move
        // through the router, separately from the expression evaluator.
        Open | Push | Replace | ReplaceCovered | Back | Select | Go | Reset | SharedFiles
        | PerformanceNow | FormatShortcut | FormatTime | Length | IsEmpty | ToString | Floor
        | Max | Min | Stack | Top | Depth | Params | SearchParam | Trim | First | At
        | FormatDate | FormatDateRange | FormatDuration | RelativeTime | StartsWith | EndsWith
        | ParseNumber | Ceil | Round | CalendarDiff | CalendarAdd | UtcOffsetAt | TimestampAt
        | FormatDay | Sin | Cos | Sqrt | Cbrt | Atan2 | Exp | Log | Pow | FirstGraphemes
        | CanonicalLocale | IsIdeographic | Fragment => Total,
        // Handled by `stdlib_checks_string_extent` / `stdlib_list_stepped` above.
        Join | Concat | Flat | Sum | Split | Graphemes | Range | Slice | Includes | IndexOf
        | EncodeRouteSegment | EncodeURIComponent | ReplaceAll | EscapeHtml | ToLowerCase
        | ToUpperCase | Normalize | FoldAccents | FoldLatinAccents | T => {
            unreachable!()
        }
    }
}

pub(crate) fn can_refuse(function: Stdlib) -> bool {
    check(function) != CallCheck::Total
}

#[cfg(test)]
#[path = "expr_calls_tests.rs"]
mod tests;

/// Use the same numbered placeholders as the standard arithmetic forms.
pub(crate) fn arithmetic_fn(
    plan: &super::Plan,
    row: &exact_plan::FunctionsRow,
) -> super::Checked<String> {
    let scope = super::Scope {
        fn_arity: row.arity,
        ..Default::default()
    };
    super::lower(plan, row.body, &scope)
}

/// Substitute names and unsigned integers directly. Bind each computed argument
/// once in source order. The dollar prefix cannot capture a substituted name.
pub(crate) fn arithmetic_call(form: &str, mut args: Vec<String>) -> String {
    let mut params = Vec::new();
    let mut inputs = Vec::new();
    for (i, arg) in args.iter_mut().enumerate() {
        if arg.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
            continue;
        }
        let name = format!("$f{i}");
        inputs.push(std::mem::replace(arg, name.clone()));
        params.push(name);
    }
    let body = super::print(form, &args);
    if params.is_empty() {
        body
    } else {
        format!("(({})=>{body})({})", params.join(","), inputs.join(","))
    }
}
