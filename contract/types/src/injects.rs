//! Provider checks along component paths, bounded by emitted site depth. Each view and each
//! fill is read once for the providers it can see (LLP 1243.000 D2).

use super::{err, infer, Ref, Scope, Ty, TypeError, Types};
use crate::checks::can_unify;
use contract_syntax::{Binding, File, Node, Nodes};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::{Hash, Hasher};
use std::rc::Rc;

/// Component calls and emitted sites, the two measures of depth.
type Depth = (u32, usize);

const MAX_DEPTH: Depth = (32, 256);

fn below(at: Depth, by: Depth) -> Depth {
    (at.0 + by.0, at.1 + by.1)
}

fn deeper(a: Depth, b: Depth) -> Depth {
    (a.0.max(b.0), a.1.max(b.1))
}

/// Nodes that are checked as one: a component's view, or what a call puts into one of its slots,
/// by the address of the call's children.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Body<'a> {
    View(usize),
    Fill(*const Node, Option<&'a str>),
}

/// What a checked body adds to the depth at which it stands. The slots it draws are its
/// caller's, so they are named here and measured apart.
#[derive(Default)]
struct Reach<'a> {
    own: Depth,
    draws: BTreeMap<Option<&'a str>, Depth>,
}

struct InjectCache<'a> {
    component_index: HashMap<&'a str, usize>,
    scopes: HashMap<usize, Rc<Scope>>,
    /// The bodies that were checked without an error, each with the signature of the providers
    /// around it. Together they decide every check in a body but those of depth and of the
    /// slots that it draws.
    checked: HashMap<(Body<'a>, u64), Rc<Reach<'a>>>,
    /// The body being checked, and the depth at which it stands.
    reach: Reach<'a>,
    start: Depth,
    /// Closed-interface components kept unexpanded during frontend checking (`LLP 1243.002`
    /// D4): their bodies have no `provide` or `inject` and nest at most 16 deep, so what
    /// fills their slots is checked in the caller's scope.
    unexpanded: &'a BTreeSet<String>,
    /// With an unexpanded component, those that draw their children. Children passed to
    /// another are drawn nowhere and need no provider.
    drawing: BTreeSet<&'a str>,
    #[cfg(test)]
    visits: usize,
    /// Walk every path, as the oracle of the tests.
    #[cfg(test)]
    every_path: bool,
}

/// The providers in scope, with O(1) lookup by name and an O(1) signature.
struct ProvideEnv<'a> {
    stack: Vec<Provider<'a>>,
    by_name: HashMap<&'a str, Vec<usize>>,
    /// The hashes of the visible providers, the innermost of each name, combined.
    sig: u64,
}

impl<'a> ProvideEnv<'a> {
    fn from_vec(items: Vec<Provider<'a>>) -> Self {
        let mut env = Self {
            stack: Vec::with_capacity(items.len()),
            by_name: HashMap::with_capacity(items.len()),
            sig: 0,
        };
        for p in items {
            env.push(p);
        }
        env
    }

    fn snapshot(&self) -> Vec<Provider<'a>> {
        self.stack.clone()
    }

    fn len(&self) -> usize {
        self.stack.len()
    }

    fn visible_hash(&self, name: &str) -> u64 {
        self.get(name).map_or(0, |p| p.hash)
    }

    fn push(&mut self, p: Provider<'a>) {
        let name = p.binding.name.as_str();
        self.sig ^= self.visible_hash(name) ^ p.hash;
        self.by_name.entry(name).or_default().push(self.stack.len());
        self.stack.push(p);
    }

    fn truncate(&mut self, len: usize) {
        while self.stack.len() > len {
            let p = self.stack.pop().unwrap();
            let name = p.binding.name.as_str();
            self.by_name.get_mut(name).unwrap().pop();
            self.sig ^= p.hash ^ self.visible_hash(name);
        }
    }

    fn get(&self, name: &str) -> Option<&Provider<'a>> {
        let idx = *self.by_name.get(name)?.last()?;
        Some(&self.stack[idx])
    }
}

impl<'a> InjectCache<'a> {
    fn new(file: &'a File, unexpanded: &'a BTreeSet<String>) -> Self {
        let mut component_index = HashMap::with_capacity(file.components.len());
        for (idx, c) in file.components.iter().enumerate() {
            component_index.entry(c.name.as_str()).or_insert(idx);
        }
        Self {
            component_index,
            scopes: HashMap::new(),
            checked: HashMap::new(),
            reach: Reach::default(),
            start: (0, 0),
            unexpanded,
            drawing: match unexpanded.is_empty() {
                true => Default::default(),
                false => file.child_renderers(),
            },
            #[cfg(test)]
            visits: 0,
            #[cfg(test)]
            every_path: false,
        }
    }

    fn scope(&mut self, target: usize, types: &Types, file: &File) -> Rc<Scope> {
        self.scopes
            .entry(target)
            .or_insert_with(|| {
                Rc::new(types.component_scope(&file.components[target], &types.components[target]))
            })
            .clone()
    }

    fn reached(&mut self, at: Depth) {
        let by = (at.0 - self.start.0, at.1 - self.start.1);
        self.reach.own = deeper(self.reach.own, by);
    }

    fn drew(&mut self, slot: Option<&'a str>, at: Depth) {
        let by = (at.0 - self.start.0, at.1 - self.start.1);
        let most = self.reach.draws.entry(slot).or_default();
        *most = deeper(*most, by);
    }

    /// Check `body` at `at`, and keep what it reaches.
    fn body(
        &mut self,
        body: (Body<'a>, u64),
        at: Depth,
        check: impl FnOnce(&mut Self) -> Result<(), TypeError>,
    ) -> Result<(), TypeError> {
        let start = std::mem::replace(&mut self.start, at);
        let outer = std::mem::take(&mut self.reach);
        check(self)?;
        self.start = start;
        let reach = std::mem::replace(&mut self.reach, outer);
        self.checked.insert(body, Rc::new(reach));
        Ok(())
    }

    /// What `body` and the slots it draws from `fill` add to its depth, if all were checked.
    fn reach_of(&self, body: (Body<'a>, u64), fill: Option<&Fill<'a, '_>>) -> Option<Depth> {
        #[cfg(test)]
        if self.every_path {
            return None;
        }
        let reach = self.checked.get(&body)?;
        let mut most = reach.own;
        for (slot, by) in &reach.draws {
            let Some(fill) = fill else { break };
            let known = fill.reach.borrow().get(slot).copied();
            let filled = match known {
                Some(filled) => filled,
                None => {
                    let filled = self.reach_of(fill.body(*slot), fill.outer)?;
                    fill.reach.borrow_mut().insert(*slot, filled);
                    filled
                }
            };
            most = deeper(most, below(*by, filled));
        }
        Some(most)
    }

    /// Whether another check of `body` at `at` would find nothing. A body that would pass a
    /// limit here is walked again, which names the node that passes it first.
    fn passes(&self, body: (Body<'a>, u64), fill: Option<&Fill<'a, '_>>, at: Depth) -> bool {
        self.reach_of(body, fill).is_some_and(|by| {
            let end = below(at, by);
            end.0 <= MAX_DEPTH.0 && end.1 <= MAX_DEPTH.1
        })
    }

    /// Count a checked call at `at` into the body that makes it. What fills the slots is
    /// written there, so the slots that it draws are those of this body.
    fn called(&mut self, view: (Body<'a>, u64), fill: Option<&Fill<'a, '_>>, at: Depth) {
        let view = self.checked[&view].clone();
        self.reached(below(at, view.own));
        for (slot, by) in &view.draws {
            let Some(fill) = fill else { break };
            let filled = self.checked[&fill.body(*slot)].clone();
            let at = below(at, *by);
            self.reached(below(at, filled.own));
            for (slot, by) in &filled.draws {
                self.drew(*slot, below(at, *by));
            }
        }
    }
}

#[derive(Clone)]
struct Provider<'a> {
    binding: &'a Binding,
    ty: Ty,
    hash: u64,
    computed_action: bool,
}

impl<'a> Provider<'a> {
    fn new(
        binding: &'a Binding,
        scope: &Scope,
        types: &Types,
        file: &File,
    ) -> Result<Self, TypeError> {
        let ty = infer(&binding.expr, scope, &types.shapes)?;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let computed_action = super::uses::computed_action(&binding.expr, scope, types, file);
        binding.name.hash(&mut h);
        binding.span.hash(&mut h);
        computed_action.hash(&mut h);
        format!("{ty:?}").hash(&mut h);
        Ok(Self {
            binding,
            ty,
            hash: h.finish(),
            computed_action,
        })
    }
}

/// What a call puts into the slots of its component.
/// Only explicit slot bindings augment the caller's providers (LLP 1243.002 D4).
struct Fill<'a, 'f> {
    nodes: &'a [Node],
    scope: &'f Scope,
    provides: Vec<Provider<'a>>,
    /// The signature of `provides`.
    sig: u64,
    exposes: Vec<Provider<'a>>,
    outer: Option<&'f Fill<'a, 'f>>,
    /// What each slot adds to the depth where it is drawn, once that is known.
    reach: RefCell<BTreeMap<Option<&'a str>, Depth>>,
}

impl<'a> Fill<'a, '_> {
    /// The call decides its component, so its children stand for `exposes` too.
    fn body(&self, slot: Option<&'a str>) -> (Body<'a>, u64) {
        (Body::Fill(self.nodes.as_ptr(), slot), self.sig)
    }
}

/// Check the concrete provider path to every inject after component typing:
/// `provides` is the root's `provide` section, `scope` its scope.
pub(super) fn check_injects<'a>(
    nodes: &'a [Node],
    provides: &'a [Binding],
    scope: &Scope,
    types: &Types,
    file: &'a File,
    unexpanded: &'a BTreeSet<String>,
) -> Result<(), TypeError> {
    let mut cache = InjectCache::new(file, unexpanded);
    let checked = check_paths(nodes, provides, scope, types, file, &mut cache);
    #[cfg(test)]
    tests::same_as_every_path(&checked, nodes, provides, scope, types, file, unexpanded);
    checked
}

fn check_paths<'a>(
    nodes: &'a [Node],
    provides: &'a [Binding],
    scope: &Scope,
    types: &Types,
    file: &'a File,
    cache: &mut InjectCache<'a>,
) -> Result<(), TypeError> {
    // Fast path: if the file has no `provide`/`inject` anywhere and only one component
    // (the root, so no component inlining depth or slot fills exist), `check_injects` is a
    // no-op — avoid 254+ recursive `Node::Match` frames on small debug stacks.
    if file.components.len() <= 1 && provides.is_empty() {
        return Ok(());
    }
    let mut provided = Vec::with_capacity(provides.len());
    for b in provides {
        provided.push(Provider::new(b, scope, types, file)?);
    }
    let mut env = ProvideEnv::from_vec(provided);
    if let Some(routes) = &file.routes {
        for row in &routes.rows {
            let Some(parent) = contract_syntax::inline::routes::providing_parent(file, routes, row)
            else {
                continue;
            };
            let owner = cache.component_index[routes.rows[parent].component.as_deref().unwrap()];
            let child = row.component.as_deref().unwrap();
            let outer = env.len();
            let owner_scope = cache.scope(owner, types, file);
            for b in &file.components[owner].provides {
                env.push(Provider::new(b, &owner_scope, types, file)?);
            }
            check_inject_use(
                child,
                &[],
                row.span,
                scope,
                types,
                file,
                &mut env,
                None,
                0,
                0,
                cache,
            )?;
            env.truncate(outer);
        }
    }
    check_inject_nodes(nodes, scope, types, file, &mut env, None, 0, 0, cache)
}

#[allow(clippy::too_many_arguments)]
fn check_inject_nodes<'a>(
    nodes: &'a [Node],
    scope: &Scope,
    types: &Types,
    file: &'a File,
    provides: &mut ProvideEnv<'a>,
    fill: Option<&Fill<'a, '_>>,
    depth: u32,
    site_depth: usize,
    cache: &mut InjectCache<'a>,
) -> Result<(), TypeError> {
    for node in nodes {
        #[cfg(test)]
        {
            cache.visits += 1;
        }
        let is_site = !matches!(node, Node::Use { .. } | Node::Children { .. });
        if is_site && site_depth >= MAX_DEPTH.1 {
            return err(
                "syntax-inline-depth",
                "inlined views nest more than 256 sites deep",
                node.span(),
            );
        }
        let next_site_depth = site_depth + usize::from(is_site);
        cache.reached((depth, next_site_depth));
        match node {
            Node::Element { children, .. } => {
                check_inject_nodes(
                    children,
                    scope,
                    types,
                    file,
                    provides,
                    fill,
                    depth,
                    next_site_depth,
                    cache,
                )?;
            }
            Node::Use {
                name,
                children,
                span,
                ..
            } => check_inject_use(
                name,
                children,
                *span,
                scope,
                types,
                file,
                provides,
                fill,
                depth,
                next_site_depth,
                cache,
            )?,
            Node::Children { .. } | Node::Slot { .. } => {
                let name = match node {
                    Node::Slot { name, .. } => name.as_deref(),
                    _ => None,
                };
                cache.drew(name, (depth, next_site_depth));
                if let Some(fill) = fill {
                    check_inject_fill(fill, name, types, file, depth, next_site_depth, cache)?;
                }
            }
            Node::When {
                then, otherwise, ..
            } => {
                check_inject_nodes(
                    then,
                    scope,
                    types,
                    file,
                    provides,
                    fill,
                    depth,
                    next_site_depth,
                    cache,
                )?;
                check_inject_nodes(
                    otherwise,
                    scope,
                    types,
                    file,
                    provides,
                    fill,
                    depth,
                    next_site_depth,
                    cache,
                )?;
            }
            Node::Each {
                var,
                index,
                list,
                body,
                ..
            } => check_inject_each(
                var,
                index.as_deref(),
                list,
                body,
                scope,
                types,
                file,
                provides,
                fill,
                depth,
                next_site_depth,
                cache,
            )?,
            Node::Match {
                subject,
                some,
                none,
                ..
            } => check_inject_match(
                subject,
                some,
                none,
                scope,
                types,
                file,
                provides,
                fill,
                depth,
                next_site_depth,
                cache,
            )?,
            Node::MatchArms {
                subject,
                outcome,
                arms,
                ..
            } => check_inject_match_arms(
                subject,
                outcome.as_deref(),
                arms,
                scope,
                types,
                file,
                provides,
                fill,
                depth,
                next_site_depth,
                cache,
            )?,
            Node::Let {
                name, value, body, ..
            } => check_inject_let(
                name,
                value,
                body,
                scope,
                types,
                file,
                provides,
                fill,
                depth,
                next_site_depth,
                cache,
            )?,
            Node::WithStyle { body, .. } | Node::Section { body, .. } => {
                check_inject_nodes(
                    body,
                    scope,
                    types,
                    file,
                    provides,
                    fill,
                    depth,
                    next_site_depth,
                    cache,
                )?;
            }
            Node::Empty(_) | Node::Hole(_) => {}
        }
    }
    Ok(())
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn check_inject_use<'a>(
    name: &str,
    children: &'a [Node],
    span: contract_syntax::Span,
    scope: &Scope,
    types: &Types,
    file: &'a File,
    provides: &mut ProvideEnv<'a>,
    fill: Option<&Fill<'a, '_>>,
    depth: u32,
    next_site_depth: usize,
    cache: &mut InjectCache<'a>,
) -> Result<(), TypeError> {
    // A use of an unknown component was refused and never expanded.
    let Some(&target) = cache.component_index.get(name) else {
        return Ok(());
    };
    let target_c = &file.components[target];
    let target_t = &types.components[target];
    for (j, inject) in target_c.injects.iter().enumerate() {
        let want = &target_t.props[target_c.props.len() + j];
        let action = matches!(want, Ty::Action(_));
        let provider = provides
            .get(&inject.name)
            .filter(|p| action || !file.is_preview_fallback(p.binding));
        let Some(provider) = provider else {
            // Defaults are checked once at their declarations. Expansion
            // reports missing required providers across all paths to a use.
            continue;
        };
        let Provider {
            binding,
            ty: got,
            computed_action,
            ..
        } = provider;
        if let Some(store) = contract_syntax::stores::store_of(&binding.expr) {
            let (alias, name) = (&inject.name, target_c.declared_name());
            let store = file.store_name(store);
            return err(
                "syntax-store-inject",
                format!("`{name}` injects `{alias}: {want}`, and the nearest `provide` of `{alias}` is the store `{store}`, not a value. Write `{alias}: {store}` there and read a member, as in `{alias}.name`, or rename one of the two"),
                inject.span,
            );
        }
        if action {
            super::uses::check_action_binding(
                &binding.name,
                &binding.expr,
                binding.span,
                *computed_action,
                true,
            )?;
        }
        if !can_unify(want, got) {
            let mut message = format!(
                "the provided `{}` is `{got}`, but `{name}` injects `{want}`",
                inject.name
            );
            if let (Ty::BoundedList(a, most), Ty::List(b) | Ty::BoundedList(b, _)) = (want, got) {
                if can_unify(a, b) {
                    message += &format!(
                        ". Provide at most {most} values, as in `{} = list.slice(0, {most})`",
                        inject.name
                    );
                }
            }
            return err("type-provide", message, binding.span);
        }
    }
    if depth >= MAX_DEPTH.0 {
        return err(
            "syntax-inline-depth",
            format!("component `{name}` nests too deeply (a cycle?)"),
            span,
        );
    }
    let at = (depth + 1, next_site_depth);
    cache.reached(at);
    if cache.unexpanded.contains(name) {
        if !children.is_empty() && cache.drawing.contains(name) {
            check_inject_nodes(
                children,
                scope,
                types,
                file,
                provides,
                fill,
                depth + 1,
                next_site_depth,
                cache,
            )?;
        }
        return Ok(());
    }
    let target_scope = cache.scope(target, types, file);
    let exposes = target_c
        .exposes
        .iter()
        .map(|b| Provider::new(b, &target_scope, types, file))
        .collect::<Result<_, _>>()?;
    let child_fill = target_c.slot.then(|| Fill {
        nodes: children,
        scope,
        provides: provides.snapshot(),
        sig: provides.sig,
        exposes,
        outer: fill,
        reach: RefCell::default(),
    });
    let child_fill = child_fill.as_ref();
    let view = (Body::View(target), provides.sig);
    if !cache.passes(view, child_fill, at) {
        let outer = provides.len();
        for b in &target_c.provides {
            provides.push(Provider::new(b, &target_scope, types, file)?);
        }
        cache.body(view, at, |cache| {
            check_inject_nodes(
                &target_c.view,
                &target_scope,
                types,
                file,
                provides,
                child_fill,
                at.0,
                at.1,
                cache,
            )
        })?;
        provides.truncate(outer);
    }
    cache.called(view, child_fill, at);
    Ok(())
}

#[inline(never)]
fn check_inject_fill<'a>(
    fill: &Fill<'a, '_>,
    name: Option<&'a str>,
    types: &Types,
    file: &'a File,
    depth: u32,
    next_site_depth: usize,
    cache: &mut InjectCache<'a>,
) -> Result<(), TypeError> {
    let (body, at) = (fill.body(name), (depth, next_site_depth));
    if cache.passes(body, fill.outer, at) {
        return Ok(());
    }
    let mut env = ProvideEnv::from_vec(fill.provides.clone());
    if name.is_none() {
        for p in &fill.exposes {
            env.push(p.clone());
        }
    }
    cache.body(body, at, |cache| {
        for node in fill.nodes {
            let nodes = match (node, name) {
                (Node::Section { name, body, .. }, Some(slot)) if name == slot => body.as_slice(),
                (Node::Section { .. }, _) | (_, Some(_)) => continue,
                _ => std::slice::from_ref(node),
            };
            check_inject_nodes(
                nodes,
                fill.scope,
                types,
                file,
                &mut env,
                fill.outer,
                depth,
                next_site_depth,
                cache,
            )?;
        }
        Ok(())
    })
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn check_inject_each<'a>(
    var: &str,
    index: Option<&str>,
    list: &contract_syntax::Expr,
    body: &'a [Node],
    scope: &Scope,
    types: &Types,
    file: &'a File,
    provides: &mut ProvideEnv<'a>,
    fill: Option<&Fill<'a, '_>>,
    depth: u32,
    next_site_depth: usize,
    cache: &mut InjectCache<'a>,
) -> Result<(), TypeError> {
    let ty = infer(list, scope, &types.shapes)?;
    let (Ty::List(item) | Ty::BoundedList(item, _)) = ty else {
        return err(
            "type-each-list",
            format!("`for` needs a list, given `{ty}`"),
            list.span(),
        );
    };
    let mut inner = scope.clone();
    inner.push_each(var, index, *item);
    check_inject_nodes(
        body,
        &inner,
        types,
        file,
        provides,
        fill,
        depth,
        next_site_depth,
        cache,
    )
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn check_inject_match<'a>(
    subject: &contract_syntax::Expr,
    some: &'a (String, Nodes),
    none: &'a [Node],
    scope: &Scope,
    types: &Types,
    file: &'a File,
    provides: &mut ProvideEnv<'a>,
    fill: Option<&Fill<'a, '_>>,
    depth: u32,
    next_site_depth: usize,
    cache: &mut InjectCache<'a>,
) -> Result<(), TypeError> {
    let ty = infer(subject, scope, &types.shapes)?;
    let Ty::Option(item) = ty else {
        return err(
            "type-match-subject",
            format!("`match` needs an option, given `{ty}`"),
            subject.span(),
        );
    };
    let mut inner = scope.clone();
    inner.push_region(Some((some.0.clone(), Ref::Bound(0), *item)));
    check_inject_nodes(
        &some.1,
        &inner,
        types,
        file,
        provides,
        fill,
        depth,
        next_site_depth,
        cache,
    )?;
    let mut none_scope = scope.clone();
    none_scope.push_region(None);
    check_inject_nodes(
        none,
        &none_scope,
        types,
        file,
        provides,
        fill,
        depth,
        next_site_depth,
        cache,
    )
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn check_inject_match_arms<'a>(
    subject: &contract_syntax::Expr,
    outcome: Option<&contract_syntax::ast::vnext::OutcomeSubject>,
    arms: &'a [contract_syntax::ViewMatchArm],
    scope: &Scope,
    types: &Types,
    file: &'a File,
    provides: &mut ProvideEnv<'a>,
    fill: Option<&Fill<'a, '_>>,
    depth: u32,
    next_site_depth: usize,
    cache: &mut InjectCache<'a>,
) -> Result<(), TypeError> {
    let kind = crate::match_arms::classify(subject, outcome, scope, &types.shapes)?;
    for arm in arms {
        let mut inner = scope.clone();
        inner.push_region(None);
        let binds = crate::match_arms::arm_bindings_lenient(&kind, &arm.pattern, &types.shapes);
        if !binds.is_empty() {
            inner.push(
                binds
                    .into_iter()
                    .enumerate()
                    .map(|(i, (b, t))| (b, Ref::Local(i as u32), t))
                    .collect(),
            );
        }
        check_inject_nodes(
            &arm.body,
            &inner,
            types,
            file,
            provides,
            fill,
            depth,
            next_site_depth,
            cache,
        )?;
    }
    Ok(())
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn check_inject_let<'a>(
    name: &str,
    value: &contract_syntax::Expr,
    body: &'a [Node],
    scope: &Scope,
    types: &Types,
    file: &'a File,
    provides: &mut ProvideEnv<'a>,
    fill: Option<&Fill<'a, '_>>,
    depth: u32,
    next_site_depth: usize,
    cache: &mut InjectCache<'a>,
) -> Result<(), TypeError> {
    let ty = scope.probe(value, &types.shapes).unwrap_or(Ty::Unknown);
    let mut inner = scope.clone();
    inner.push(vec![(name.to_owned(), Ref::Local(0), ty)]);
    check_inject_nodes(
        body,
        &inner,
        types,
        file,
        provides,
        fill,
        depth,
        next_site_depth,
        cache,
    )
}

#[cfg(test)]
mod tests;
