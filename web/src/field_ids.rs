//! The published ids of the fields in a generated form.
//!
//! A form exposes each of its fields as a property named by the field's id,
//! and that property hides the form's own
//! (<https://html.spec.whatwg.org/multipage/forms.html#htmlformelement>).
//! With a field `children`, `form.children` is the field. So an id takes a
//! suffix when it names a property that the emitted scripts use on a form.
use super::{binding, quote, IdText, Plan, PropId};
use crate::expr::Scope;
use exact_plan::{ArmsId, Code, NodesId, Opcode, Value};
use std::collections::{BTreeMap, BTreeSet};

const SUFFIX: &str = "@field";

/// The DOM properties and methods that an emitted script may use on an element
/// that can be a form. A form has no `disabled`, but scripts ask any target of
/// an event or of the focus whether it is. No script uses a form's `name`, `title`, `action`,
/// `method`, `target`, `length` or `role`, so fields keep these ids.
const USED: &str = "addEventListener animate append appendChild blur checkVisibility \
    childElementCount childNodes children click clientHeight clientLeft \
    clientTop clientWidth cloneNode closest contains currentCSSZoom dataset \
    disabled dispatchEvent firstChild firstElementChild focus getAnimations \
    getAttribute getAttributeNames getBoundingClientRect getClientRects \
    getRootNode hasAttribute hasPointerCapture hidden id inert innerHTML \
    insertBefore isConnected isContentEditable lastElementChild localName \
    matches namespaceURI nextElementSibling nextSibling nodeType \
    offsetHeight offsetWidth onclick ownerDocument parentElement parentNode \
    popover previousElementSibling querySelector querySelectorAll \
    releasePointerCapture remove removeAttribute removeEventListener \
    replaceChildren replaceWith requestSubmit scroll scrollBy scrollHeight \
    scrollIntoView scrollLeft scrollTo scrollTop scrollWidth setAttribute \
    setPointerCapture shadowRoot style tabIndex tagName textContent \
    toggleAttribute";

/// The names in `USED` that the id of each field in a form can take.
pub(super) type Names = BTreeMap<usize, Vec<&'static str>>;

pub(super) fn find(plan: &Plan) -> Names {
    // Helpers that a proof selects must stay out of the page's script.
    let plan = &plan.unselected();
    // The end of a range in a viewport list; the script looks for it on every parent.
    let range = crate::viewport_list::enabled(plan);
    let fields = (0..plan.nodes.len()).filter(|site| crate::control::submit::owns(plan, *site));
    let fields = fields.filter(|site| shown(plan, plan.node(NodesId(*site as u32)).arm));
    fields
        .filter_map(|site| {
            let id = binding(plan, site, PropId::Id)?;
            let arm = plan.node(NodesId(site as u32)).arm;
            let mut texts = Vec::new();
            collect(plan, arm, id.expr, &mut BTreeSet::new(), &mut texts);
            let names = USED.split_ascii_whitespace().chain(range.then_some("end"));
            let names = names.filter(|name| texts.iter().any(|text| text.could_be(name)));
            Some((site, names.collect::<Vec<_>>())).filter(|(_, names)| !names.is_empty())
        })
        .collect()
}

/// Some arms are in no document.
fn shown(plan: &Plan, arm: Option<ArmsId>) -> bool {
    let guards = crate::expr::constant_guards(plan);
    let taken = |arm, region: exact_plan::RegionsId| {
        let guard = guards.iter().find(|(id, _)| *id == region.0);
        guard.is_none_or(|(_, taken)| plan.region(region).arms.iter().nth(*taken) == Some(arm))
    };
    plan.baked_path(arm) && plan.arm_path(arm).all(|(arm, region)| taken(arm, region))
}

fn hiding<'a>(plan: &'a Plan, site: usize) -> &'a [&'static str] {
    // A constant id in a repeated row is scoped to its row.
    if super::repeated_id(plan, site).is_some() {
        return &[];
    }
    let names = super::declarations(plan).field_names(plan);
    names.get(&site).map(Vec::as_slice).unwrap_or_default()
}

/// Every text that this code can give an id. Text that only the page knows
/// counts with its literal start and end.
fn collect(
    plan: &Plan,
    arm: Option<ArmsId>,
    code: Code,
    props: &mut BTreeSet<u32>,
    texts: &mut Vec<IdText>,
) {
    let read = crate::plan::direct(plan, code).filter(|op| op.op == Opcode::LoadDerive);
    let passed = read.and_then(|op| {
        let prop = op.args[0] as u32;
        let mut defs = plan.component_defs.iter().map(|def| def.props);
        let def = defs.position(|p| (p.start..p.start + p.len).contains(&prop))?;
        Some((prop, def))
    });
    if let Some((prop, def)) = passed {
        // Each call of the component passes its own text, and a prop that is
        // passed on to the same component adds none.
        if props.insert(prop) {
            let calls = plan.component_uses.iter();
            for call in calls.filter(|call| call.def.0 as usize == def) {
                let caller = plan.caller_arm(call);
                if !shown(plan, caller) {
                    continue;
                }
                let own = plan.component_def(call.def).props;
                let mut args = own.iter().zip(call.args.iter());
                if let Some((_, arg)) = args.find(|(own, _)| own.0 == prop) {
                    collect(plan, caller, plan.arg(arg).expr, props, texts);
                }
            }
        }
        return;
    }
    let mut scope = Scope::in_body(plan, arm);
    scope.finite_items = true;
    scope.validate_only = true;
    let known = texts.len();
    let finite = crate::expr::finite(plan, code, &scope, &mut |value| {
        let text = match value {
            Value::Option(None) => return Ok(String::new()),
            Value::Option(Some(text)) => text.as_str(),
            text => text.as_str(),
        };
        let text = text.ok_or("id needs text")?;
        texts.push(IdText::Constant(text.to_owned()));
        Ok(String::new())
    });
    if finite.is_err() {
        texts.truncate(known);
        texts.push(
            crate::expr::id_text(plan, code, &scope).unwrap_or(IdText::Edges {
                prefix: String::new(),
                suffix: String::new(),
            }),
        );
    }
}

/// The id attribute for an authored id whose value is known.
pub(crate) fn published(plan: &Plan, site: usize, id: &str) -> String {
    let suffix = if hiding(plan, site).contains(&id) {
        SUFFIX
    } else {
        ""
    };
    format!("{id}{suffix}")
}

/// The id attribute for an expression in the page's script.
pub(crate) fn live(plan: &Plan, site: usize, id: String) -> String {
    if let Ok(id) = serde_json::from_str::<String>(&id) {
        return quote(&published(plan, site, &id));
    }
    let names = hiding(plan, site).join("|");
    if names.is_empty() {
        return id;
    }
    format!("(id=>/^(?:{names})$/.test(id)?id+'{SUFFIX}':id)({id})")
}

/// The names that some field of the page can take, as alternatives of a pattern.
pub(crate) fn names(plan: &Plan) -> Option<String> {
    let fields = super::declarations(plan).field_names(plan).iter();
    // With mounted references, the only row of a list gets its ids without their scope.
    let bare = |site| plan.facts.mounted_refs || super::repeated_id(plan, site).is_none();
    let names: BTreeSet<_> = fields
        .filter(|(site, _)| bare(**site))
        .flat_map(|(_, names)| names)
        .collect();
    (!names.is_empty()).then(|| Vec::from_iter(names.into_iter().copied()).join("|"))
}

/// A method call that turns a published id into the authored one. The ids of an
/// embedded page have a prefix.
pub(crate) fn authored(plan: &Plan) -> Option<String> {
    let names = names(plan)?;
    Some(format!(".replace(/^(ex\\d+-)?({names}){SUFFIX}$/,'$1$2')"))
}

/// The app gets authored ids from the page, and commands compare with them.
pub(crate) fn read_authored(plan: &Plan, script: &str) -> String {
    let mut script = script.to_owned();
    if let Some(authored) = authored(plan) {
        for id in ["node.id", "e.target.id", "e.relatedTarget?.id"] {
            script = script.replace(id, &format!("{id}?{authored}"));
        }
    }
    script
}

#[cfg(test)]
#[path = "field_ids_tests.rs"]
mod tests;
