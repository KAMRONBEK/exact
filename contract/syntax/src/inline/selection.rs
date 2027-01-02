//! Expand the page and each retained component in its own scope (LLP 1243.002 D4).

use super::*;

/// Filter calls by name, span, whether the nearest element is a popover, and the enclosing
/// instance ancestry (`(instances, parent_instance)`). An inlined helper can put one call
/// in both clean and tainted contexts. Without a parent, whether the call is retained wherever it
/// stands.
pub type KeepSite<'a> = dyn Fn(&str, crate::Span, bool, &[Instance], Option<u32>) -> bool + 'a;

/// Retain calls to `compiled` components that pass the site filter and inline
/// the rest (LLP 1243.002 D4). As in the `checked` expansion, keep the arms
/// [`expand_pruned`] omits in the root and in shared component bodies, and
/// share every retained call.
pub fn expand_selective_sites(
    file: &File,
    compiled: &BTreeSet<String>,
    sites: Option<&KeepSite<'_>>,
    capture_callers: bool,
    checked: &Expanded,
) -> (Expanded, Vec<Component>, Vec<SyntaxError>) {
    expand_selective_sites_with_guards(
        file,
        compiled,
        sites,
        capture_callers,
        checked,
        &BTreeMap::new(),
        false,
    )
}

/// [`expand_selective_sites`], where every retained call of a component in `dead_empty_guards`
/// passes `""` or `false` for the props named there. The arms that need more leave its body.
/// With `repeats`, places can share the nodes of a fill ([`Expanded::repeats`]), here also those in
/// a shared body.
pub fn expand_selective_sites_with_guards(
    file: &File,
    compiled: &BTreeSet<String>,
    sites: Option<&KeepSite<'_>>,
    capture_callers: bool,
    checked: &Expanded,
    dead_empty_guards: &BTreeMap<String, BTreeSet<String>>,
    repeats: bool,
) -> (Expanded, Vec<Component>, Vec<SyntaxError>) {
    Selection::new(file, capture_callers, checked).expand(
        compiled,
        sites,
        dead_empty_guards,
        repeats,
    )
}

/// Successive passes of one admission. Only the root can outlive a change in the
/// retained components. Each body sees the new set and its own guards.
pub struct Selection<'a> {
    file: &'a File,
    capture_callers: bool,
    checked: &'a Expanded,
    read: Option<BTreeSet<String>>,
    root_repeats: bool,
    root: Option<Box<Expanded>>,
}

impl<'a> Selection<'a> {
    /// Start with the checked page.
    pub fn new(file: &'a File, capture_callers: bool, checked: &'a Expanded) -> Self {
        Self {
            file,
            capture_callers,
            checked,
            read: None,
            root_repeats: false,
            root: None,
        }
    }

    /// Whether every name the root considered is still retained.
    pub fn unchanged(&self, next: &BTreeSet<String>) -> bool {
        self.read
            .as_ref()
            .is_some_and(|names| names.is_subset(next))
    }

    /// Keep the last successful root for another unfiltered pass with the same
    /// placement policy and a subset of the components it could have retained.
    pub fn keep_root(&mut self, mut root: Expanded) {
        root.body_instances.clear();
        root.body_use_parents.clear();
        root.repeats = self.root_repeats;
        self.root = Some(Box::new(root));
    }

    /// Whether the next pass can start with the retained root.
    pub fn has_root(&self) -> bool {
        self.root.is_some()
    }

    /// Expand the root if needed, then prepare the bodies of the retained components.
    pub fn expand(
        &mut self,
        compiled: &BTreeSet<String>,
        sites: Option<&KeepSite<'_>>,
        dead_empty_guards: &BTreeMap<String, BTreeSet<String>>,
        repeats: bool,
    ) -> (Expanded, Vec<Component>, Vec<SyntaxError>) {
        let Self {
            file,
            checked,
            capture_callers,
            ..
        } = *self;
        let (called, mut errors) = calls::expand_file(file);
        let mut called = called.into_owned();
        if checked.too_large {
            called.names.vnext_mut().share_all_calls = true;
        }
        let places = if repeats { Places::Shared } else { Places::Own };
        let mode = match (checked.decided_arms, checked.owning_arms) {
            (true, true) => Expansion::Full(places),
            (_, owning) => Expansion::Pruned { owning, places },
        };
        let flags = (capture_callers, mode);
        // Inlining a prepared body would substitute caller actions into nested defaults.
        let reused = self.root.is_some();
        let (mut expanded, root_errors) = if let Some(root) = self.root.take() {
            (*root, Vec::new())
        } else {
            let read = std::cell::RefCell::new(BTreeSet::new());
            // A call can influence the placement of a fill even if it ends up inline.
            // Record every retention decision, including the look ahead into children.
            let observe = |name: &str, span, popover, instances: &[Instance], parent| {
                let mut names = read.borrow_mut();
                if !names.contains(name) {
                    names.insert(name.to_owned());
                }
                sites.is_none_or(|keep| keep(name, span, popover, instances, parent))
            };
            let filter = sites.map(|_| &observe as &KeepSite<'_>);
            let result = owned::expand_prepared(
                &called,
                flags,
                Some(compiled),
                filter,
                Root::Selection(&checked.root.view),
            );
            self.read = sites.map(|_| read.into_inner());
            result
        };
        if called.excess().is_some() {
            return (expanded, called.components, root_errors);
        }
        if !dead_empty_guards.is_empty() {
            for c in called.components.iter_mut().skip(1) {
                if compiled.contains(&c.name) {
                    if let Some(props) = dead_empty_guards.get(&c.name) {
                        let visible = props
                            .iter()
                            .filter(|p| visible_prop(c, p, &[]).is_some())
                            .cloned()
                            .collect();
                        vnext::prune_empty_guard_arms(&mut c.view, &visible);
                    }
                }
            }
        }
        let (body_instances, body_use_parents, body_repeats, body_errors) =
            vnext::inline_non_compiled_body_uses(&mut called, compiled, sites, flags);
        self.root_repeats = expanded.repeats;
        expanded.repeats |= body_repeats;
        let records = record_constructors(&called);
        let declarations: BTreeMap<_, _> = file
            .components
            .iter()
            .skip(1)
            .filter(|c| compiled.contains(&c.name))
            .map(|c| (c.name.as_str(), c))
            .collect();
        let discarded = use_node::discarded_slots(file);
        let keyed = called.vnext().is_some_and(|v| v.keep_keyed_calls);
        for c in called.components.iter_mut().skip(1) {
            if compiled.contains(&c.name) {
                // A style can cross the frame of a keyed call. Rename the view's names apart, as in
                // the expanded root, so that it cannot read another value of the same name.
                if keyed && !body_instances.contains_key(&c.name) {
                    c.view = rename_nodes(&c.view, &BTreeMap::new(), 0, &discarded);
                }
                calls::hygiene(&mut c.actions, &records);
                drop_undrawn_fills(&mut c.view, &discarded);
                ascribe_use_args(&mut c.view, file, &declarations);
            }
        }
        expanded.body_instances = body_instances;
        expanded.body_use_parents = body_use_parents;
        if !reused {
            calls::hygiene(&mut expanded.root.actions, &records);
        }
        errors.extend(body_errors);
        errors.extend(root_errors);
        (expanded, called.components, errors)
    }
}

/// A kept body can stay as written. A call in it to a component that draws no `children` needs no
/// fill, as in the expanded root: no host would mount the fill's nodes or its handlers.
fn drop_undrawn_fills(nodes: &mut [Node], discarded: &BTreeSet<String>) {
    Nodes::change_once(nodes, &mut |node| {
        if let Node::Use { name, children, .. } = node {
            if discarded.contains(name) {
                *children = Nodes::new();
            }
        }
    });
}
