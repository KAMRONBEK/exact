//! A dynamic parse pass borrows one immutable plan. Keep its table for the
//! pass, but bind it only during the row setter, just as for a single parse.
use exact_core_plan::BindingKey;
use exact_kernel_style::style::theme::{self, typeface};
use exact_plan::Plan;
use std::cell::RefCell;

/// How the table has a colour that follows a dial.
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Read {
    /// At the dial's default.
    #[default]
    Default,
    /// As a mark that tells which token it is, in one of two sets that share no colour.
    #[cfg(exact_dials)]
    Mark(bool),
}

struct Batch {
    plan: *const Plan,
    /// The tuple of modes the pass reads now, and the table of each it has read.
    now: (usize, Read),
    tables: Vec<((usize, Read, bool), theme::Table)>,
    accent_scope: Option<bool>,
}

thread_local! {
    static ACTIVE: RefCell<Option<Batch>> = const { RefCell::new(None) };
}

pub(crate) struct Guard(Option<Batch>);

impl Drop for Guard {
    fn drop(&mut self) {
        ACTIVE.replace(self.0.take());
    }
}

pub(crate) fn enter(plan: &Plan) -> Option<Guard> {
    // Admission can call back into another plan. The pointer is only compared
    // while this borrow is live, and is never dereferenced.
    let batch = || Batch {
        plan,
        now: Default::default(),
        tables: Vec::new(),
        accent_scope: None,
    };
    (!ACTIVE.with_borrow(|active| active.as_ref().is_some_and(|b| std::ptr::eq(b.plan, plan))))
        .then(|| Guard(ACTIVE.replace(Some(batch()))))
}

pub(crate) fn run(plan: &Plan, parse: &mut dyn FnMut()) {
    let _guard = enter(plan);
    parse();
}

pub(crate) fn bind(plan: &Plan) -> theme::ThemeScope {
    bind_paint(plan, false)
}

/// A gradient needs each stop's name until its colours can be mixed.
pub(super) fn bind_paint(plan: &Plan, gradient: bool) -> theme::ThemeScope {
    ACTIVE.with_borrow_mut(|active| {
        let Some(batch) = active.as_mut().filter(|b| std::ptr::eq(b.plan, plan)) else {
            return theme::bind(&plan_theme_table(plan, 0, Read::Default, gradient));
        };
        let now = (batch.now.0, batch.now.1, gradient);
        let known = batch.tables.iter().position(|(read, _)| *read == now);
        let at = known.unwrap_or_else(|| {
            let table = plan_theme_table(plan, now.0, now.1, gradient);
            batch.tables.push((now, table));
            batch.tables.len() - 1
        });
        theme::bind(&batch.tables[at].1)
    })
}

/// Whether the plan sets `accent-color`. Each declaration that names a role asks.
pub(super) fn has_accent_scope(plan: &Plan) -> bool {
    let scan = || {
        #[cfg(test)]
        super::ACCENT_SCANS.set(super::ACCENT_SCANS.get() + 1);
        // The tests of exact-core-plan include this file, so it cannot name `predicates`.
        (plan.bindings.unique_iter()).any(|b| b.is_style(super::StyleId::AccentColor))
    };
    ACTIVE.with_borrow_mut(
        |active| match active.as_mut().filter(|b| std::ptr::eq(b.plan, plan)) {
            Some(batch) => *batch.accent_scope.get_or_insert_with(scan),
            None => scan(),
        },
    )
}

/// The original spelling of a platform colour, before substitution of its fallback.
pub(super) fn platform<'a>(plan: &'a Plan, word: &'a str) -> Option<&'a str> {
    if word.starts_with("-exact-platform-color(") {
        return Some(word);
    }
    let row = plan
        .theme
        .iter()
        .find(|r| r.kind == 0 && plan.str(r.name) == word)?;
    #[cfg(exact_theme_modes)]
    let text = exact_core_plan::modes::slice(plan, row, now(plan).0);
    #[cfg(not(exact_theme_modes))]
    let text = plan.str(row.value);
    if !text.starts_with("-exact-platform-color(") {
        return None;
    }
    theme::note(word);
    Some(text)
}

/// The tuple of modes that the pass over `plan` reads now, and how it reads a dial.
#[cfg(exact_theme_modes)]
pub(super) fn now(plan: &Plan) -> (usize, Read) {
    ACTIVE.with_borrow(|active| {
        let batch = active.as_ref().filter(|b| std::ptr::eq(b.plan, plan));
        batch.map_or_else(Default::default, |batch| batch.now)
    })
}

/// Parse with each colour as `tuple` has it.
#[cfg(exact_theme_modes)]
pub(super) fn at<R>(plan: &Plan, tuple: usize, read: Read, parse: impl FnOnce() -> R) -> R {
    struct Restore;
    impl Drop for Restore {
        fn drop(&mut self) {
            ACTIVE.with_borrow_mut(|active| {
                if let Some(batch) = active {
                    batch.now = Default::default();
                }
            });
        }
    }
    let _guard = enter(plan);
    ACTIVE.with_borrow_mut(|active| active.as_mut().expect("the pass above").now = (tuple, read));
    let _restore = Restore;
    parse()
}

pub(super) fn stack_keys(plan: &Plan) -> impl Iterator<Item = (String, u16)> + '_ {
    plan.stacks.iter().enumerate().map(|(id, stack)| {
        let names = stack.members.iter().map(|m| {
            let member = plan.stack_member(m);
            match member.family {
                Some(f) => (true, plan.str(plan.familie(f).name)),
                None => (false, member.kind.name()),
            }
        });
        (typeface::family_key(names), id as u16)
    })
}

/// The theme as `tuple` of the design's modes has it. The first is the default.
fn plan_theme_table(
    plan: &Plan,
    tuple: usize,
    #[cfg_attr(not(exact_dials), allow(unused_variables))] read: Read,
    gradient: bool,
) -> exact_kernel_style::style::theme::Table {
    #[cfg(test)]
    super::THEME_BUILDS.set(super::THEME_BUILDS.get() + 1);
    use exact_kernel_style::style::theme::{self, Kind};
    use std::borrow::Cow;
    let stacks: Vec<_> = stack_keys(plan).collect();
    let stack = |family: &str| {
        let key = typeface::family_key_of(family);
        stacks.iter().find(|(k, _)| *k == key).map(|(_, id)| *id)
    };
    let mut entries = Vec::new();
    #[cfg_attr(not(exact_dials), allow(unused_variables))]
    for (index, row) in plan.theme.iter().enumerate() {
        let Some(kind) = Kind::of(row.kind) else {
            continue;
        };
        let role = plan.str(row.role);
        if super::roles::role(role).is_some_and(super::roles::tint) {
            continue;
        }
        let varies = row.slices.len > 0;
        let raw = if varies {
            plan.str(plan.theme_slices[row.slices.start as usize + tuple].value)
        } else {
            plan.str(row.value)
        };
        let raw = if gradient {
            raw
        } else {
            exact_core_plan::platform_fallback(raw).unwrap_or(raw)
        };
        let value = match kind {
            Kind::Type | Kind::Family => {
                typeface::entry(kind, raw, stack).map_or(Cow::Borrowed(raw), Cow::Owned)
            }
            #[cfg(exact_dials)]
            Kind::Color => {
                super::dials::read(plan, index, raw, read).map_or(Cow::Borrowed(raw), Cow::Owned)
            }
            _ => Cow::Borrowed(raw),
        };
        entries.push((plan.str(row.name), value, false, kind, varies));
        if kind == Kind::Color && !role.is_empty() {
            entries.push((role, Cow::Borrowed(raw), true, kind, varies));
        }
    }
    theme::kinded(
        entries
            .iter()
            .map(|(n, v, r, k, va)| (*n, v.as_ref(), *r, *k, *va)),
    )
}
