//! `store OrderDesk(id: string):`, the state, reads, mutations and actions of one feature
//! (LLP 1035.005.004).
//!
//! The component that writes `store desk = OrderDesk(id)` owns one instance, whose members are
//! lifted into it as `desk.draft` before anything else is expanded. Every later pass sees a
//! component with more members. `provide: desk` becomes one binding for each member that some
//! component reads, and `inject: desk: OrderDesk` one inject for each member that this one does.
//! `.` cannot appear in an authored name, so no name can collide with these.

use crate::ast::{
    Action, Binding, Component, Expr, File, MutationDecl, Param, ResourceDecl, TypeExpr,
};
use crate::members::Splice;
use crate::parser::SyntaxError;
use crate::{Span, VisitSpans};
use std::collections::{BTreeMap, BTreeSet};

/// What a component has to do with stores.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Stores {
    /// It is a `store`, not a component.
    pub declared: bool,
    /// Its `store alias = Name(args)` lines, until their members are lifted.
    pub owned: Vec<StoreUse>,
    /// The same lines afterwards, whose arguments are still to be checked, and the lines of each
    /// of those stores, as `desk.inner`.
    pub lifted: Vec<StoreUse>,
    /// The stores that it takes with `inject:`.
    pub injected: Vec<Injected>,
    /// The `api`s of this file whose names are read as a store's.
    pub apis: Vec<String>,
}

impl Stores {
    /// The `store` lines. What runs before their members are lifted knows a store by these.
    pub fn lines(&self) -> impl Iterator<Item = &StoreUse> {
        self.owned.iter().chain(&self.lifted)
    }

    pub(crate) fn lines_mut(&mut self) -> impl Iterator<Item = &mut StoreUse> {
        self.owned.iter_mut().chain(&mut self.lifted)
    }

    /// The component's own lines once their members are lifted, without those of its stores.
    pub fn written(&self) -> impl Iterator<Item = &StoreUse> {
        self.lifted.iter().filter(|used| !used.alias.contains('.'))
    }

    /// The name of each store that it owns or injects.
    pub fn uses(&self) -> impl Iterator<Item = &str> + Clone {
        (self.lifted.iter().map(|used| used.store.as_str()))
            .chain(self.injected.iter().map(|i| i.store.as_str()))
    }

    /// The name of each store that the component reads through.
    pub(crate) fn aliases(&self) -> impl Iterator<Item = &str> {
        (self.lines().map(|used| &used.alias))
            .chain(self.injected.iter().map(|i| &i.alias))
            .map(String::as_str)
    }
}

/// `store alias = Name(args)`.
#[derive(Debug, Clone, PartialEq)]
pub struct StoreUse {
    /// The name that members are read through.
    pub alias: String,
    /// The store.
    pub store: String,
    /// One argument for each parameter.
    pub args: Vec<Expr>,
    /// Its place among the component's own members.
    pub at: Splice,
    /// How many `members` lines stand above it.
    pub below: usize,
    /// Where the store is named.
    pub named: Span,
    /// Where.
    pub span: Span,
}

/// In a preview, `provide: desk = Desk("sample")` makes the preview root the owner.
pub fn preview_store(file: &File, binding: &Binding) -> Option<StoreUse> {
    let Expr::Call(name, args, named) = &binding.expr else {
        return None;
    };
    let mut declarations = file.stores().iter().chain(&file.components);
    declarations
        .any(|c| c.stores.declared && &c.name == name)
        .then(|| StoreUse {
            alias: binding.name.clone(),
            store: name.clone(),
            args: args.to_vec(),
            at: Splice::default(),
            below: 0,
            named: *named,
            span: binding.span,
        })
}

/// `inject: alias: Name`.
#[derive(Debug, Clone, PartialEq)]
pub struct Injected {
    /// The name that members are read through.
    pub alias: String,
    /// The store.
    pub store: String,
    /// What this component reads of it. Each has an inject named [`Read::name`].
    pub reads: BTreeSet<Read>,
    /// The alias of the store that wrote the `inject:`, if the component owns one that did.
    pub via: Option<String>,
    /// Where the store is named.
    pub named: Span,
    /// Where.
    pub span: Span,
}

/// Something that a component reads of a store.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Read {
    /// The member. A resource with a second source has `order@first` too.
    pub member: String,
    /// What is read of it.
    pub of: Of,
}

/// What [`Read`] reads of a member.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Of {
    /// Its value, or the action itself.
    Value,
    /// `pending(desk.saved)` and the other status calls.
    Status(&'static str),
    /// Whether a resource's `when` holds.
    Gate,
    /// `operation(desk.saved)`.
    Operation,
}

/// The refusal of a use of a store's member.
pub(crate) const ACCESS: &str = "syntax-store-access";

const GATE: &str = "__gate_";
const OPERATION: &str = "@operation:";

impl Read {
    /// Its name in a component where the store is `alias`.
    pub fn name(&self, alias: &str) -> String {
        let member = &self.member;
        match self.of {
            Of::Value => format!("{alias}.{member}"),
            Of::Status(call) => format!("{alias}.{member}:{call}"),
            Of::Gate => format!("{GATE}{alias}.{member}"),
            Of::Operation => format!("{alias}.{member}:operation"),
        }
    }

    /// Its value where the store's members are in scope, each after `prefix`.
    pub fn value(&self, prefix: &str, span: Span) -> Expr {
        let member = format!("{prefix}{}", self.member);
        match self.of {
            Of::Value => Expr::Ident(member, span),
            Of::Status(call) => {
                Expr::Call(call.into(), vec![Expr::Ident(member, span)].into(), span)
            }
            Of::Gate => Expr::Ident(format!("{GATE}{member}"), span),
            Of::Operation => Expr::Ident(format!("{OPERATION}{member}"), span),
        }
    }

    /// The read that an expanded expression's `name` makes through `alias`.
    pub(crate) fn of_name(name: &str, alias: &str) -> Option<Self> {
        let (name, of) = if let Some(name) = name.strip_prefix(GATE) {
            (name, Of::Gate)
        } else if let Some(name) = name.strip_prefix(OPERATION) {
            (name, Of::Operation)
        } else {
            (name, Of::Value)
        };
        let member = member_of(name, alias)?.to_owned();
        Some(Read { member, of })
    }
}

/// The member that `name` is of the store `alias`.
pub(crate) fn member_of<'a>(name: &'a str, alias: &str) -> Option<&'a str> {
    name.strip_prefix(alias)?.strip_prefix('.')
}

/// A member's name as its author reads it, without the marks of the compiler.
fn member_shown(name: &str) -> &str {
    let name = name.rsplit(':').next().unwrap_or(name);
    name.split(['@', '#']).next().unwrap_or(name)
}

fn holds<T: VisitSpans + Clone>(part: &T, span: Span) -> bool {
    let mut found = false;
    (part.clone()).visit_spans(&mut |at| found |= *at == span);
    found
}

/// Whether an inject or a provided binding is a store's own status, which no author wrote as a
/// name.
pub fn is_status(name: &str) -> bool {
    // An author can begin a name with `__gate_` but cannot write a dot in one.
    name.contains(':') || (name.strip_prefix(GATE)).is_some_and(|name| name.contains('.'))
}

/// The binding of `alias` itself, which says which store it is. No component reads it.
fn marker(store: &str, alias: &str, span: Span) -> Binding {
    Binding {
        name: alias.to_owned(),
        expr: Expr::Typed(
            Box::new(Expr::Str(store.to_owned(), span)),
            TypeExpr::Named("string".into(), span),
            span,
        ),
        span,
    }
}

/// The store that a provided value stands for, if it is one.
pub fn store_of(value: &Expr) -> Option<&str> {
    // An author cannot write a type on a provided value.
    match value {
        Expr::Typed(value, TypeExpr::Named(ty, _), _) if ty == "string" => match &**value {
            Expr::Str(store, _) => Some(store),
            _ => None,
        },
        _ => None,
    }
}

impl File {
    /// The `store` declarations, once their members are lifted.
    pub fn stores(&self) -> &[Component] {
        self.names.vnext().map_or(&[], |v| &v.stores)
    }

    /// The stores that no component or store owns, with their places in [`File::stores`]. No owner
    /// has a copy of their members, so what checks the members of the components checks these too.
    pub fn unowned_stores(&self) -> impl Iterator<Item = (usize, &Component)> {
        let owners = self.components.iter().chain(self.stores());
        let lines = owners.flat_map(|c| &c.stores.lifted);
        let owned: BTreeSet<&str> = lines.map(|used| used.store.as_str()).collect();
        let stores = self.stores().iter().enumerate();
        stores.filter(move |(_, store)| !owned.contains(store.name.as_str()))
    }

    /// Each call in a store to something that is not an action of its own. No action of the
    /// component that owns the store takes it, although it stands among that one's members.
    pub fn store_function_calls(&self) -> impl Iterator<Item = (&str, Span)> {
        self.stores().iter().flat_map(|store| {
            let defaults =
                (store.props.iter()).filter_map(|p| self.prop_default(&store.name, &p.name));
            let exprs = crate::inline::store::exprs(store)
                .into_iter()
                .chain(defaults);
            exprs.flat_map(Expr::walk).filter_map(|e| match e {
                Expr::Call(name, _, span) if store.actions.iter().all(|a| a.name != *name) => {
                    Some((name.as_str(), *span))
                }
                _ => None,
            })
        })
    }

    /// The refusal of the member `name` of `c` because of where it stands: `rule`, and after it
    /// `by_hand` for a member that `c` wrote. One of a store cannot be moved alone, so the refusal
    /// names the `store` line that put it there.
    pub fn misplaced(&self, c: &Component, name: &str, rule: String, by_hand: &str) -> String {
        match member_shown(name).split_once('.') {
            Some((alias, _)) if c.stores.written().any(|used| used.alias == alias) => {
                self.with_lines(c, &[member_shown(name)], rule)
            }
            _ => rule + by_hand,
        }
    }

    /// `message`, which a pass over `c` gives at `span`. The same pass has accepted each store
    /// alone, so if `span` lies in members of a store, it is their place that is refused: the
    /// message names them and the lines that put them there.
    pub fn placed(&self, c: &Component, span: Span, message: String) -> String {
        fn holding<'a, T: VisitSpans + Clone>(
            parts: &'a [T],
            name: fn(&T) -> &str,
            span: Span,
        ) -> impl Iterator<Item = &'a str> {
            let of_store = move |part: &&T| member_shown(name(part)).contains('.');
            (parts.iter().filter(of_store))
                .filter(move |part| holds(*part, span))
                .map(move |part| member_shown(name(part)))
        }
        // An argument stands in the members too, but `c` itself wrote it in its `store` line. Those
        // that a store passes to one inside it are not among these.
        if c.stores.written().next().is_none()
            || c.stores.written().any(|used| holds(&used.args, span))
        {
            return message;
        }
        let mut members: Vec<&str> = holding(&c.states, |b| &b.name, span)
            .chain(holding(&c.derives, |b| &b.name, span))
            .chain(holding(&c.resources, |r| &r.name, span))
            .chain(holding(&c.mutations, |m| &m.name, span))
            .chain(holding(&c.actions, |a| &a.name, span))
            .chain(holding(&c.tasks, |t| &t.name, span))
            .collect();
        members.dedup();
        self.with_lines(c, &members, message)
    }

    /// `message` about `member` of `component`, with the `store` line that put it there.
    pub fn with_line(&self, component: &str, member: &str, message: String) -> String {
        let c = self.components.iter().find(|c| c.name == component);
        let line = c.and_then(|c| self.lines(c, &[member_shown(member)]).pop());
        match line {
            Some(line) => format!("{message}. {line}"),
            None => message,
        }
    }

    /// The lines of `c` that put `members` into it.
    fn lines(&self, c: &Component, members: &[&str]) -> Vec<String> {
        let mut lines = Vec::new();
        for member in members {
            let used = (c.stores.written()).find(|used| member_of(member, &used.alias).is_some());
            if let Some(used) = used {
                let (alias, store) = (&used.alias, self.store_name(&used.store));
                lines.push(format!(
                    "`{member}` comes from the line `store {alias} = {store}(…)`"
                ));
            }
        }
        lines
    }

    /// `message` with the lines of `c` that put `members` into it.
    fn with_lines(&self, c: &Component, members: &[&str], mut message: String) -> String {
        let lines = self.lines(c, members);
        if lines.is_empty() {
            return message;
        }
        if !message.ends_with('.') {
            message.push('.');
        }
        let (name, move_it) = (
            c.declared_name(),
            match lines.len() {
                1 => "that line",
                _ => "each line",
            },
        );
        message + &format!(
            " {} in `{name}`. Move {move_it} to the component that can own it, `provide` the store there and take it here with `inject`.",
            lines.join(" and ")
        )
    }

    /// Run `pass`, which rewrites the members of components, with the stores as the last of them.
    pub fn with_stores<T>(&mut self, pass: impl FnOnce(&mut File) -> T) -> T {
        if self.stores().is_empty() {
            return pass(self);
        }
        let stores = std::mem::take(&mut self.names.vnext_mut().stores);
        self.components.extend(stores);
        let passed = pass(self);
        set_apart(self);
        passed
    }

    /// The name that a store was declared by.
    pub fn store_name<'a>(&'a self, name: &'a str) -> &'a str {
        (self.stores().iter())
            .find(|c| c.name == name)
            .map_or(name, Component::declared_name)
    }
}

/// A kind of member, by what other components may do with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    State,
    Resource,
    Value,
    Action,
}

/// The members of one store that other components can name.
pub(crate) type Members = BTreeMap<String, Kind>;

fn members(c: &Component) -> Members {
    let values = (c.derives.iter().map(|d| &d.name))
        .chain(c.mutations.iter().map(|m| &m.name))
        .map(|name| (name.clone(), Kind::Value))
        .chain((c.resources.iter()).map(|r| (r.name.clone(), Kind::Resource)));
    (c.states.iter().map(|s| (s.name.clone(), Kind::State)))
        .chain(values)
        .chain(c.actions.iter().map(|a| (a.name.clone(), Kind::Action)))
        .filter(|(name, _)| !name.starts_with('@'))
        .collect()
}

pub(crate) fn refuse<T>(
    id: &'static str,
    message: impl Into<String>,
    span: Span,
) -> Result<T, SyntaxError> {
    Err(SyntaxError {
        id,
        message: message.into(),
        span,
    })
}

/// The refusal of something that would change a store's member from outside it. `known` says
/// whether `alias` is known to be a store: an inject's type can be a record of another file.
pub(crate) fn outside(written: &str, alias: &str, known: bool, span: Span) -> SyntaxError {
    let action =
        format!("Write an action for it in the store and call it here, as in `{alias}.change()`");
    SyntaxError {
        id: ACCESS,
        message: match known {
            true => format!(
                "`{written}` changes a member of the store `{alias}`, which only the store's own actions can do. {action}"
            ),
            false => format!(
                "`{written}` cannot change a member of `{alias}` here. If `{alias}` is a store, only its own actions can do that. {action}. If it is a record, assign a copy to its state, as in `{alias} = {alias} with {{ … }}`, in the component that declares the state"
            ),
        },
        span,
    }
}

/// Whether the stores of `file` are still to be lifted, if it has any.
fn unlifted(file: &File) -> bool {
    file.names.vnext().is_none_or(|v| !v.stores_lifted)
        && (file.names.vnext().is_some_and(|v| v.store_calls)
            || (file.components.iter()).any(|c| c.stores.declared || !c.stores.owned.is_empty()))
}

/// Lift the members of each store into the components that own one, and name every read of a
/// member by the alias it is read through. This is the first pass over the merged program, so
/// that every other sees what it sees of members written by hand. It does nothing a second time.
pub fn lift(file: &mut File) -> Result<(), SyntaxError> {
    if !unlifted(file) {
        return Ok(());
    }
    crate::normalize_vnext::root_first(file)?;
    check_type_names(&[&*file])?;
    let mut stores = BTreeMap::new();
    for c in file.components.iter().filter(|c| c.stores.declared) {
        check(c)?;
        let mut writes = file.names.collection_writes();
        if let Some((at, write)) =
            writes.find(|(_, write)| c.actions.iter().any(|a| a.span == write.action))
        {
            let what = format!("a store cannot have a `write`. Write `{}` in an action of the component that owns `{}`", write.target, c.declared_name());
            return refuse("syntax-store-member", what, *at);
        }
        stores.insert(c.name.clone(), members(c));
    }
    check_owners(file, &stores)?;
    for binding in file.previews().iter().flat_map(|p| &p.provides) {
        if let Some(used) = preview_store(file, binding) {
            let store = file
                .components
                .iter()
                .find(|c| c.name == used.store)
                .unwrap();
            arguments(&used, store, file)?;
        }
    }
    let mut reads = Reads {
        imported: (file.uses.iter())
            .filter_map(|u| u.namespace.clone())
            .chain(file.collections().iter().map(|c| c.name.clone()))
            .collect(),
        ..Reads::default()
    };
    for c in &mut file.components {
        let injects = std::mem::take(&mut c.injects);
        for p in injects {
            let store = match &p.ty {
                Some(TypeExpr::Named(ty, at)) => {
                    stores.get_key_value(ty).map(|(store, _)| (store, *at))
                }
                _ => None,
            };
            let Some((store, named)) = store else {
                c.injects.push(p);
                continue;
            };
            c.stores.injected.push(Injected {
                alias: p.name,
                store: store.clone(),
                reads: BTreeSet::new(),
                via: None,
                named,
                span: p.span,
            });
        }
        let owned = (c.stores.owned.iter()).map(|used| (&used.alias, &used.store));
        let injected = (c.stores.injected.iter()).map(|i| (&i.alias, &i.store));
        let aliases: BTreeMap<_, _> = (owned.chain(injected))
            .map(|(alias, store)| (alias.clone(), store.clone()))
            .collect();
        // A provided store is not a value; `settle` writes its members out.
        for b in c.provides.iter_mut().chain(&mut c.exposes) {
            if let Expr::Ident(alias, span) = &b.expr {
                if let Some(store) = aliases.get(alias) {
                    b.expr = Expr::NamedArg(
                        PROVIDED.into(),
                        Box::new(Expr::Str(format!("{alias}.{store}"), *span)),
                        *span,
                    );
                }
            }
        }
        reads.aliases.insert(c.name.clone(), aliases);
    }
    let order = owned_first(&file.components)?;
    bound_members(&file.components, &order)?;
    file.names.vnext_mut().stores_lifted = true;
    reads.stores = stores;
    // Before the members are spliced in, while every name in a component is its author's.
    crate::scope::read_stores(file, &mut reads)?;
    for index in order {
        lift_into(file, index)?;
    }
    Ok(())
}

/// Lift the members of each store that the component at `index` owns into it. Each of those
/// stores has those of its own by now.
fn lift_into(file: &mut File, index: usize) -> Result<(), SyntaxError> {
    let owned = std::mem::take(&mut file.components[index].stores.owned);
    let mut inner = Vec::new();
    // Later lines first, so that the place of each still counts the component's own members.
    for used in owned.iter().rev() {
        let store = (file.components.iter()).find(|c| c.stores.declared && c.name == used.store);
        let store = store.expect("the owner is checked").clone();
        let mut args = arguments(used, &store, file)?;
        let owner = &file.components[index];
        refreshed_arguments(file, owner, &owned, used, &store, &args)?;
        bound_arguments(used, &store, &args)?;
        args.extend(file.hidden_data(owner, &store, used.span));
        let instance = crate::inline::store::instance(&store, &used.alias, &args);
        bounds(file, index, &store, &used.alias, &instance);
        inner.extend(instance.stores.lifted.iter().cloned());
        let owner = &mut file.components[index];
        inject_above(owner, &owned, used, &store)?;
        crate::members::splice(owner, used.at, instance);
    }
    let lifted = &mut file.components[index].stores.lifted;
    lifted.extend(owned);
    lifted.extend(inner);
    Ok(())
}

/// The name that `value` is, whatever type a parameter gave it.
pub(crate) fn name_alone(value: &Expr) -> Option<&str> {
    match value {
        Expr::Typed(value, ..) => name_alone(value),
        Expr::Ident(name, _) => Some(name),
        _ => None,
    }
}

/// Refuse an argument of `used` that a mutation of `store` refreshes, unless it names a resource of
/// `owner` or of a store that `owner` reads. What a parameter or an inject of `owner` stands for is
/// known, and checked, where `owner` is used.
fn refreshed_arguments(
    file: &File,
    owner: &Component,
    owned: &[StoreUse],
    used: &StoreUse,
    store: &Component,
    args: &BTreeMap<String, Expr>,
) -> Result<(), SyntaxError> {
    let is_resource = |name: &str| {
        let inputs = owner.props.iter().chain(&owner.injects);
        if (owner.resources.iter().map(|r| &r.name))
            .chain(inputs.map(|p| &p.name))
            .any(|own| own == name)
        {
            return true;
        }
        let Some((alias, member)) = name.split_once('.') else {
            return false;
        };
        let of = (owned.iter().map(|used| (&used.alias, &used.store)))
            .chain((owner.stores.injected.iter()).map(|i| (&i.alias, &i.store)))
            .find(|(own, _)| *own == alias);
        of.and_then(|(_, of)| file.components.iter().find(|c| c.name == *of))
            .is_some_and(|c| c.resources.iter().any(|r| r.name == member))
    };
    for m in &store.mutations {
        for (param, _) in &m.refreshes {
            let Some(at) = store.props.iter().position(|p| p.name == *param) else {
                continue;
            };
            if name_alone(&args[param]).is_some_and(is_resource) {
                continue;
            }
            let of = store.declared_name();
            return refuse(
                "type-refreshes-not-resource",
                format!("The mutation `{}` of `{of}` refreshes `{param}`, so `{param}` takes the name of a resource alone, as in `store {} = {of}(order)`", m.name, used.alias),
                used.args.get(at).map_or(used.span, Expr::span),
            );
        }
    }
    Ok(())
}

/// Give `owner` the stores that `store`, which it owns at `used`, takes with `inject:`. They are
/// those above `owner`, as the injects of its members written by hand are.
fn inject_above(
    owner: &mut Component,
    owned: &[StoreUse],
    used: &StoreUse,
    store: &Component,
) -> Result<(), SyntaxError> {
    for injected in &store.stores.injected {
        let alias = &injected.alias;
        let clash = |has: &str| {
            let (name, of) = (owner.declared_name(), store.declared_name());
            refuse(
                "syntax-store-inject",
                format!("`{of}` injects `{alias}`, which it takes from above `{name}`, and `{name}` has {has} of that name. Rename one of the two, pass the values that `{of}` needs as arguments, or write `store {} = {of}(…)` in a component below `{name}`", used.alias),
                used.span,
            )
        };
        if owned.iter().any(|own| own.alias == *alias) {
            return clash("a store");
        }
        match owner.stores.injected.iter().find(|i| i.alias == *alias) {
            Some(own) if own.store == injected.store => continue,
            Some(_) => return clash("an inject of another store"),
            None => {}
        }
        owner.stores.injected.push(Injected {
            via: Some(used.alias.clone()),
            ..injected.clone()
        });
    }
    Ok(())
}

/// The places of `components`, each after the stores that it owns. A store that needs itself,
/// inside it or above it, could never be made. A chain of more than [`MAX_CHAIN`] is refused
/// before the walk, which recurses, descends it.
fn owned_first(components: &[Component]) -> Result<Vec<usize>, SyntaxError> {
    struct Walk<'a> {
        components: &'a [Component],
        order: Vec<usize>,
        path: Vec<usize>,
        /// How many stores the longest chain from each walked store has, with itself.
        chains: BTreeMap<usize, usize>,
    }
    impl Walk<'_> {
        fn visit(&mut self, index: usize) -> Result<(), SyntaxError> {
            let components = self.components;
            self.path.push(index);
            let c = &components[index];
            let owned = (c.stores.owned.iter()).map(|used| (&used.store, used.span, "owns"));
            let injected = c.stores.injected.iter();
            let injected = injected.map(|i| (&i.store, i.span, "injects"));
            // Only a store is needed, so a component can stand only at the top.
            let above = self.path.len() - usize::from(!components[self.path[0]].stores.declared);
            let mut longest = 0;
            for (store, span, needs) in owned.chain(injected) {
                let store = components.iter().position(|c| c.name == *store);
                let store = store.expect("the owners are checked");
                if let Some(at) = self.path.iter().position(|on| *on == store) {
                    return refuse(
                        "syntax-store-cycle",
                        cycle(components, &self.path[at..], needs),
                        span,
                    );
                }
                let chain = self.chains.get(&store).copied();
                if above + chain.unwrap_or(1) > MAX_CHAIN {
                    return refuse(
                        "syntax-store-size",
                        format!("the chain of stores through `{}` has more than {MAX_CHAIN} stores that each own or inject the next, and {MAX_CHAIN} is the most. Pass values as arguments, or let one store own several of them side by side", components[store].declared_name()),
                        span,
                    );
                }
                if chain.is_none() {
                    self.visit(store)?;
                }
                longest = longest.max(self.chains[&store]);
            }
            self.chains.insert(index, longest + 1);
            self.path.pop();
            self.order.push(index);
            Ok(())
        }
    }
    let mut walk = Walk {
        components,
        order: Vec::new(),
        path: Vec::new(),
        chains: BTreeMap::new(),
    };
    for index in 0..components.len() {
        if !walk.chains.contains_key(&index) {
            walk.visit(index)?;
        }
    }
    Ok(walk.order)
}

/// Names each store of a cycle, whose last one `needs` the first.
fn cycle(components: &[Component], path: &[usize], needs: &str) -> String {
    let name = |index: usize| components[index].declared_name();
    let links: Vec<_> = (path.windows(2))
        .map(|pair| {
            let owns = (components[pair[0]].stores.owned.iter())
                .any(|used| used.store == components[pair[1]].name);
            let needs = if owns { "owns" } else { "injects" };
            format!("`{}` {needs} `{}`", name(pair[0]), name(pair[1]))
        })
        .chain([format!(
            "`{}` {needs} `{}`",
            name(*path.last().expect("a cycle has a store")),
            name(path[0])
        )])
        .collect();
    format!("{}, so none of them can be made first. Move what they share into a store of its own, or pass values as arguments", links.join(" and "))
}

/// The most stores in one chain in which each owns or injects the next.
const MAX_CHAIN: usize = 64;
/// The most members that one component or store can have of the stores that it owns. Each `store`
/// line is a copy, so a few stores that each own two of the one before would fill the memory.
const MAX_MEMBERS: usize = 4096;
/// The most parts that the expressions of one instance can have, for the same reason: an argument
/// is written out wherever the store reads its parameter.
const MAX_PARTS: usize = 65536;

/// Refuse a component that would get more than [`MAX_MEMBERS`], before any member is copied.
/// `order` has each store before those that own it.
fn bound_members(components: &[Component], order: &[usize]) -> Result<(), SyntaxError> {
    let mut sizes: BTreeMap<&str, usize> = BTreeMap::new();
    for &index in order {
        let c = &components[index];
        let mut taken = 0;
        for used in &c.stores.owned {
            // Every size is under the limit or was refused, so no sum overflows.
            taken += 1 + sizes[used.store.as_str()];
            if taken > MAX_MEMBERS {
                let store = components.iter().find(|s| s.name == used.store);
                let store = store.expect("the owners are checked").declared_name();
                return refuse(
                    "syntax-store-size",
                    format!("`{}` would have {taken} members of stores with this `{store}`, and {MAX_MEMBERS} is the most. Each `store` line makes all the members again, also those of the stores inside. Own `{store}` once, above its readers, and take it with `inject:`", c.declared_name()),
                    used.span,
                );
            }
        }
        if c.stores.declared {
            let own = [
                c.states.len(),
                c.derives.len(),
                c.resources.len(),
                c.mutations.len(),
                c.actions.len(),
                c.tasks.len(),
            ];
            sizes.insert(&c.name, taken + own.iter().sum::<usize>());
        }
    }
    Ok(())
}

/// Refuse the instance of `store` at `used` whose expressions would have more than [`MAX_PARTS`]
/// with `args` in them.
fn bound_arguments(
    used: &StoreUse,
    store: &Component,
    args: &BTreeMap<String, Expr>,
) -> Result<(), SyntaxError> {
    let sizes: BTreeMap<&str, usize> = (args.iter())
        .map(|(name, value)| (name.as_str(), value.walk().count()))
        .collect();
    let parts = crate::inline::store::exprs(store)
        .into_iter()
        .flat_map(Expr::walk);
    let parts: usize = parts
        .map(|e| match e {
            Expr::Ident(name, _) => sizes.get(name.as_str()).copied().unwrap_or(1),
            _ => 1,
        })
        .sum();
    if parts <= MAX_PARTS {
        return Ok(());
    }
    let store = store.declared_name();
    refuse(
        "syntax-store-size",
        format!("the expressions of `{store}` would have {parts} parts with these arguments in them, and {MAX_PARTS} is the most. An argument is written out wherever the store reads it. Compute the value in a `derive` of the store that needs it, or pass a shorter one"),
        used.span,
    )
}

/// Give the members of `store` in the component at `index` the `where` of the declaration.
fn bounds(file: &mut File, index: usize, store: &Component, alias: &str, instance: &Component) {
    use crate::ast::vnext::RefinementTarget::{ActionParam, State};
    let owner = &file.components[index].name;
    let Some(vnext) = file.names.vnext.as_deref_mut() else {
        return;
    };
    // A parameter with the name of something in an argument was renamed.
    let renamed = |action: &str, param: &str| {
        let at = store.actions.iter().position(|a| a.name == action)?;
        let params = store.actions[at].params.iter();
        let (_, now) = (params.zip(&instance.actions[at].params)).find(|(p, _)| p.name == param)?;
        Some(now.name.clone())
    };
    let mut lifted = Vec::new();
    for bound in &vnext.refinements {
        let (component, target) = match &bound.target {
            State { component, state } => {
                let target = State {
                    component: owner.clone(),
                    state: format!("{alias}.{state}"),
                };
                (component, target)
            }
            ActionParam {
                component,
                action,
                param,
            } => {
                let target = ActionParam {
                    component: owner.clone(),
                    action: format!("{alias}.{action}"),
                    param: renamed(action, param).unwrap_or_else(|| param.clone()),
                };
                (component, target)
            }
            _ => continue,
        };
        if *component == store.name {
            lifted.push(crate::ast::vnext::ScalarRefinement {
                target,
                ..bound.clone()
            });
        }
    }
    vnext.refinements.extend(lifted);
}

/// Refuse a store with the name of a type in any file: `inject: desk: Desk` would mean both.
pub fn check_type_names(files: &[&File]) -> Result<(), SyntaxError> {
    let a_type = |file: &&File, name: &str| {
        let vocabs = file.names.vnext().map(|v| &v.enum_vocabs);
        file.shapes.iter().any(|s| s.name == name)
            || file.enums.iter().any(|e| e.name == name)
            || vocabs.is_some_and(|v| v.contains_key(name))
    };
    let declared = files.iter().flat_map(|file| &file.components);
    let mut stores = declared.filter(|c| c.stores.declared);
    let Some(c) = stores.find(|c| files.iter().any(|file| a_type(file, &c.name))) else {
        return Ok(());
    };
    let name = c.declared_name();
    refuse(
        "syntax-store-name",
        format!("`{name}` is the name of a store and of a type in this app, and `inject:` takes either by its name. Rename one of them"),
        c.span,
    )
}

/// Check what each `store` line and each inject of a store names, and that its alias is free (D1).
fn check_owners(file: &File, stores: &BTreeMap<String, Members>) -> Result<(), SyntaxError> {
    for c in &file.components {
        for p in &c.injects {
            if matches!(&p.ty, Some(TypeExpr::Named(ty, _)) if stores.contains_key(ty)) {
                free(c, &p.name, p.span)?;
                if let Some(default) = file.prop_default(&c.name, &p.name) {
                    return refuse(
                        "syntax-store-inject",
                        format!("`{0}` is a store, and no default can stand for one. Remove the default, and write `provide: {0}` in the component that owns the store", p.name),
                        default.span(),
                    );
                }
            } else if c.stores.declared {
                return refuse(
                    "syntax-store-member",
                    format!("`{0}` is a value, and a store injects only stores. Write it as a parameter, as in `store {1}({0}: …):`, and pass the value where the store is made", p.name, c.declared_name()),
                    p.span,
                );
            }
        }
        for used in &c.stores.owned {
            let store = &used.store;
            if !stores.contains_key(store) {
                let is = match file.components.iter().any(|c| c.name == *store) {
                    true => "is a component, not a store",
                    false => "is not a store that this file declares or imports",
                };
                return refuse(
                    "syntax-store-unknown",
                    format!("`{store}` {is}. A `store` line names a declaration that begins `store Name:`"),
                    used.span,
                );
            }
            free(c, &used.alias, used.span)?;
        }
    }
    Ok(())
}

/// Marks a provided store until every read of it is known. `@` cannot begin an authored name.
const PROVIDED: &str = "@store";

/// Refuse `alias` where the component gives the name to something else, or this file to an
/// `api`, which is read with a dot too.
fn free(c: &Component, alias: &str, span: Span) -> Result<(), SyntaxError> {
    let same = |(name, ..): &(&str, bool, Span)| *name == alias;
    if crate::members::declared(c).filter(same).count() > 1 {
        let name = c.declared_name();
        return refuse(
            "syntax-store-name",
            format!("`{name}` already has a `{alias}`. Give the store another name"),
            span,
        );
    }
    if alias.starts_with(GATE) {
        return refuse(
            "syntax-store-name",
            format!("`{alias}` begins with `{GATE}`, which the compiler writes before the names of its own values. Give the store another name"),
            span,
        );
    }
    if !c.stores.apis.iter().any(|api| api == alias) {
        return Ok(());
    }
    refuse(
        "syntax-store-name",
        format!("`{alias}` is an `api` of this file. Give the store another name, so that `{alias}.` means one thing"),
        span,
    )
}

/// What the members of a store may be (D1).
fn check(c: &Component) -> Result<(), SyntaxError> {
    let member = |what: String, span| refuse("syntax-store-member", what, span);
    if let Some(q) = c.sequences.first() {
        return member(
            format!(
                "a store cannot have a `sequence`. Write `sequence {}` in the root component",
                q.name
            ),
            q.span,
        );
    }
    if let Some(p) = c.props.iter().find(|p| {
        matches!(&p.ty, Some(TypeExpr::Action(..)))
            || matches!(&p.ty, Some(TypeExpr::Named(ty, _)) if ty == "action")
    }) {
        return member(format!("`{}` is an action, and a store takes values. Call it in the component, after the store's action", p.name), p.span);
    }
    // The parameters and the injects come first. They are private, so nobody writes `desk.`
    // before one.
    for (member_name, _, span) in crate::members::declared(c).skip(c.props.len() + c.injects.len())
    {
        let called = crate::idioms::is_method(member_name)
            || matches!(
                member_name,
                "length"
                    | "find"
                    | "some"
                    | "every"
                    | "isSome"
                    | "isNone"
                    | "prepend"
                    | "append"
                    | "toggle"
                    | "getModifierState"
            );
        if called {
            return member(format!("rename `{member_name}`: `desk.{member_name}` would be the built-in method or property of that name"), span);
        }
    }
    Ok(())
}

/// The value of each parameter of `store` at `used`.
fn arguments(
    used: &StoreUse,
    store: &Component,
    file: &File,
) -> Result<BTreeMap<String, Expr>, SyntaxError> {
    let bad = |message: String, span| refuse("syntax-store-arguments", message, span);
    if let Some(Expr::NamedArg(name, _, span)) =
        used.args.iter().find(|a| matches!(a, Expr::NamedArg(..)))
    {
        return bad(
            format!("pass the value of `{name}` without its name: a store takes its arguments in the order of its parameters"),
            *span,
        );
    }
    if used.args.len() > store.props.len() {
        return bad(
            format!(
                "`{}` has no parameter for argument {}",
                store.declared_name(),
                store.props.len() + 1
            ),
            used.span,
        );
    }
    let mut args = used.args.iter();
    let mut out = BTreeMap::new();
    for p in &store.props {
        let value = args
            .next()
            .cloned()
            .or_else(|| file.filled_default(&store.name, &p.name));
        let Some(value) = value else {
            return bad(
                format!("`{}` needs a value for `{}`", store.declared_name(), p.name),
                used.span,
            );
        };
        let defaulted = file.prop_default(&store.name, &p.name).is_some();
        let value = match &p.ty {
            Some(ty) => crate::inline::ascribe::ascribe_argument(value, ty, defaulted),
            None => value,
        };
        out.insert(p.name.clone(), value);
    }
    Ok(out)
}

/// What the walk of `scope::read_stores` knows and finds.
#[derive(Default)]
pub(crate) struct Reads {
    stores: BTreeMap<String, Members>,
    /// The stores of each component, by the component's name and the alias.
    aliases: BTreeMap<String, BTreeMap<String, String>>,
    /// The `use * as` names and the collections, which calls are written through in the same way.
    pub(crate) imported: BTreeSet<String>,
    /// Those of the component being walked.
    here: BTreeMap<String, String>,
    /// Once outcomes are written out: what each store is read for.
    found: Option<BTreeMap<String, BTreeSet<Read>>>,
}

impl Reads {
    /// Read the stores of `component`, and return their aliases.
    pub(crate) fn enter(&mut self, component: Option<&str>) -> Vec<String> {
        let aliases = component.and_then(|name| self.aliases.get(name));
        self.here = aliases.cloned().unwrap_or_default();
        self.here.keys().cloned().collect()
    }

    /// Whether `name` is a store where no more than `bound` bindings have the name.
    pub(crate) fn is_store(&self, name: &str, bound: usize) -> bool {
        bound <= 1 && self.found.is_none() && self.here.contains_key(name)
    }

    /// Check a read of `alias.member`, and name it.
    pub(crate) fn member(
        &self,
        alias: &str,
        member: &str,
        called: bool,
        span: Span,
    ) -> Result<String, SyntaxError> {
        let store = &self.here[alias];
        let members = &self.stores[store];
        match members.get(member) {
            Some(Kind::Action) => {}
            Some(_) if called => {
                return refuse(
                    ACCESS,
                    format!(
                        "`{alias}.{member}` is a value, not an action. Read it without parentheses"
                    ),
                    span,
                )
            }
            Some(_) => {}
            None if self
                .aliases
                .get(store)
                .is_some_and(|a| a.contains_key(member)) =>
            {
                return refuse(
                    ACCESS,
                    format!("`{alias}.{member}` is a store that only `{alias}` uses. Give `{alias}` a derive for the value or an action for the change, and use that here"),
                    span,
                );
            }
            None => {
                let near = crate::suggestion(member, members.keys().map(String::as_str));
                let hint = match near {
                    Some(near) => format!(" Did you mean `{alias}.{near}`?"),
                    None if members.is_empty() => String::new(),
                    None => {
                        let names: Vec<_> = members.keys().map(|m| format!("`{m}`")).collect();
                        format!(" It has {}.", names.join(", "))
                    }
                };
                return refuse(
                    ACCESS,
                    format!("the store `{alias}` has no member `{member}`.{hint}"),
                    span,
                );
            }
        }
        Ok(format!("{alias}.{member}"))
    }

    /// Check the resource that a mutation refreshes as `alias.member`.
    pub(crate) fn refreshed(
        &self,
        alias: &str,
        member: &str,
        span: Span,
    ) -> Result<(), SyntaxError> {
        let name = self.member(alias, member, false, span)?;
        if self.stores[&self.here[alias]][member] == Kind::Resource {
            return Ok(());
        }
        refuse(
            "type-refreshes-not-resource",
            format!(
                "`{name}` is not a resource of the store, and only a resource can be refreshed"
            ),
            span,
        )
    }

    /// Refuse a store where a value is expected.
    pub(crate) fn whole(&self, alias: &str, span: Span) -> Result<(), SyntaxError> {
        refuse(
            ACCESS,
            format!("`{alias}` is a store, not a value. Read a member, as in `{alias}.{}`, or write `{alias}` alone under `provide:`", self.first(alias)),
            span,
        )
    }

    fn first(&self, alias: &str) -> &str {
        let members = &self.stores[&self.here[alias]];
        members.keys().next().map_or("name", String::as_str)
    }

    /// Whether `bind=` would write to a store's member.
    pub(crate) fn bound(&self, alias: &str, member: &str, span: Span) -> SyntaxError {
        let state = self.stores[&self.here[alias]].get(member) == Some(&Kind::State);
        let written = format!("bind={alias}.{member}");
        if !state {
            return outside(&written, alias, true, span);
        }
        SyntaxError {
            id: ACCESS,
            message: format!(
                "`{written}` changes a member of the store `{alias}`, which only the store's own actions can do. Write an action such as `setValue(value: string)` in the store, and pass `value={alias}.{member}` and `input={alias}.setValue` here"
            ),
            span,
        }
    }

    /// Whether reads are being collected.
    pub(crate) fn collects(&self) -> bool {
        self.found.is_some()
    }

    /// Record the read that `name` makes, if it is one of a store taken with `inject:`.
    pub(crate) fn record(&mut self, name: &str, status: Option<&'static str>) -> Option<String> {
        let found = self.found.as_mut()?;
        let (alias, read) =
            (self.here.keys()).find_map(|alias| Some((alias, Read::of_name(name, alias)?)))?;
        let read = match status {
            Some(call) => Read {
                of: Of::Status(call),
                ..read
            },
            None => read,
        };
        let name = read.name(alias);
        found.entry(alias.clone()).or_default().insert(read);
        Some(name)
    }
}

/// For each component, the resources and mutations of the stores that it injects, by the names
/// that it reads them by.
pub(crate) fn injected_members(
    components: &[Component],
) -> Vec<(Vec<ResourceDecl>, Vec<MutationDecl>)> {
    let members = |c: &Component| {
        let (mut read, mut sent) = (Vec::new(), Vec::new());
        for injected in &c.stores.injected {
            let store = components.iter().find(|c| c.name == injected.store);
            let Some(store) = store else { continue };
            let name = |member: &str| format!("{}.{member}", injected.alias);
            read.extend(store.resources.iter().map(|r| ResourceDecl {
                name: name(&r.name),
                ..r.clone()
            }));
            sent.extend(store.mutations.iter().map(|m| MutationDecl {
                name: name(&m.name),
                ..m.clone()
            }));
        }
        (read, sent)
    };
    components.iter().map(members).collect()
}

/// Once the outcomes of every component are written out: give each store that is provided one
/// binding for each thing that some component reads of it, give each of those components the
/// injects, and take the `store` declarations out of the components.
pub(crate) fn settle(file: &mut File) -> Result<(), SyntaxError> {
    let mut of_store: BTreeMap<String, BTreeSet<Read>> = BTreeMap::new();
    for index in 0..file.components.len() {
        let c = &file.components[index];
        if c.stores.injected.is_empty() {
            continue;
        }
        let stores: BTreeMap<_, _> = (c.stores.injected.iter())
            .map(|i| (i.alias.clone(), i.store.clone()))
            .collect();
        let mut reads = Reads {
            aliases: BTreeMap::from([(c.name.clone(), stores)]),
            found: Some(BTreeMap::new()),
            ..Reads::default()
        };
        crate::scope::collect_store_reads(file, index, &mut reads)?;
        let mut found = reads.found.take().expect("the walk collects");
        for injected in &mut file.components[index].stores.injected {
            injected.reads = found.remove(&injected.alias).unwrap_or_default();
            of_store
                .entry(injected.store.clone())
                .or_default()
                .extend(injected.reads.iter().cloned());
        }
    }
    // A component that provides an injected store again needs every read of it.
    for c in &mut file.components {
        for (alias, store) in provided_stores(c) {
            if let Some(injected) = c.stores.injected.iter_mut().find(|i| i.alias == alias) {
                injected
                    .reads
                    .extend(of_store.get(&store).into_iter().flatten().cloned());
            }
        }
    }
    let gated: BTreeMap<&str, Vec<&str>> = (of_store.iter())
        .map(|(store, reads)| {
            let gates = reads.iter().filter(|r| r.of == Of::Gate);
            (store.as_str(), gates.map(|r| r.member.as_str()).collect())
        })
        .collect();
    for c in &mut file.components {
        if c.stores.declared {
            for member in gated.get(c.name.as_str()).into_iter().flatten() {
                crate::normalize_vnext::hoist_gate(c, member);
            }
        }
        for used in c.stores.written().cloned().collect::<Vec<_>>() {
            for member in gated.get(used.store.as_str()).into_iter().flatten() {
                crate::normalize_vnext::hoist_gate(c, &format!("{}.{member}", used.alias));
            }
        }
        for injected in &c.stores.injected {
            let params = injected.reads.iter().map(|read| Param {
                name: read.name(&injected.alias),
                ty: Some(TypeExpr::Infer(injected.span)),
                span: injected.span,
            });
            c.injects.extend(params);
        }
        let injected = &c.stores.injected;
        for bindings in [&mut c.provides, &mut c.exposes] {
            let written = std::mem::take(bindings);
            for b in written {
                let Some((alias, store)) = whole(&b) else {
                    bindings.push(b);
                    continue;
                };
                bindings.push(marker(store, &b.name, b.span));
                let forwards = injected.iter().any(|i| i.alias == alias);
                bindings.extend(
                    of_store
                        .get(store)
                        .into_iter()
                        .flatten()
                        .map(|read| Binding {
                            name: read.name(&b.name),
                            expr: match forwards {
                                true => Expr::Ident(read.name(alias), b.span),
                                false => read.value(&format!("{alias}."), b.span),
                            },
                            span: b.span,
                        }),
                );
            }
        }
    }
    set_apart(file);
    Ok(())
}

/// Take the `store` declarations out of the components.
fn set_apart(file: &mut File) {
    let (stores, components) = std::mem::take(&mut file.components)
        .into_iter()
        .partition::<Vec<_>, _>(|c| c.stores.declared);
    file.components = components;
    file.names.vnext_mut().stores = stores;
}

/// The alias and the store of a binding that provides a whole store.
pub(crate) fn whole(b: &Binding) -> Option<(&str, &str)> {
    match &b.expr {
        Expr::NamedArg(tag, value, _) if tag == PROVIDED => match &**value {
            Expr::Str(named, _) => named.split_once('.'),
            _ => None,
        },
        _ => None,
    }
}

/// The name of each action that `c` has of a store that it provides.
pub(crate) fn provided_actions(c: &Component) -> impl Iterator<Item = &str> {
    let stores: Vec<_> = c.provider_bindings().filter_map(whole).collect();
    let names = c.actions.iter().map(|a| a.name.as_str());
    names.filter(move |name| (stores.iter()).any(|(alias, _)| member_of(name, alias).is_some()))
}

fn provided_stores(c: &Component) -> Vec<(String, String)> {
    c.provider_bindings()
        .filter_map(whole)
        .map(|(alias, store)| (alias.to_owned(), store.to_owned()))
        .collect()
}

/// Each place in `store` that reads one of its parameters, with the parameter's name.
pub fn parameter_uses(store: &Component) -> Vec<(String, Span)> {
    crate::inline::store::parameter_uses(store)
}

/// The action of `store` that `read` takes, if it takes one.
pub fn action<'a>(store: &'a Component, read: &Read) -> Option<&'a Action> {
    let of_value = read.of == Of::Value;
    (store.actions.iter()).find(|a| of_value && a.name == read.member)
}
