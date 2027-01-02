//! Which member of its component each name reads.
use super::*;

/// The names that each component reads and that nothing inside it binds.
#[derive(Default)]
pub(crate) struct Reads {
    /// The component that the walk is in.
    component: String,
    /// Where the bindings inside its members begin in `locals`.
    inner: usize,
    names: HashMap<String, HashSet<String>>,
}

impl Reads {
    /// Whether something reads the resource `name` of `component`.
    pub(crate) fn resource(&self, component: &str, name: &str) -> bool {
        let names = self.names.get(component);
        names.is_some_and(|names| names.contains(name))
    }
}

impl Rewriter<'_> {
    /// From here, a name that nothing further in binds is a member of `component`.
    pub(super) fn reads_in(&mut self, component: &str) {
        if let Some(seen) = self.seen.as_deref_mut() {
            seen.reads.component = component.to_owned();
            seen.reads.inner = self.locals.len();
        }
    }

    /// Record `name` unless a parameter or another inner binding has it.
    pub(super) fn reads(&mut self, name: &str) {
        let Some(seen) = self.seen.as_deref_mut() else {
            return;
        };
        let reads = &mut seen.reads;
        if !self.locals[reads.inner..].iter().any(|local| local == name) {
            let names = reads.names.entry(reads.component.clone()).or_default();
            if !names.contains(name) {
                names.insert(name.to_owned());
            }
        }
    }

    pub(super) fn reads_guard(&mut self, condition: &Expr) {
        let mut names = Default::default();
        crate::inline::routes::collect_expr_idents(condition, &mut Default::default(), &mut names);
        for name in &names {
            self.reads(name);
        }
    }
}
