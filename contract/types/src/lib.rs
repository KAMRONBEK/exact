//! Closed-type inference for Contract.
//!
//! @ref LLP 1004 D3 (closed inferred types; `Option`-only absence) / LLP 0508
//! §4 (research)
//!
//! Types come from initializers, shapes, props, and the stdlib roster; there
//! are no annotations on state. `none` alone has the type `option<?>`, and the
//! `?` is filled in by the first write that says what it holds; a `?` that
//! nothing fills is a rejection, never a guess. Every rejection carries a
//! stable id and a span.
//!
//! This crate also owns [`Scope`] and [`Ref`]: how a name resolves to a slot,
//! derive, resource, prop, parameter, action, `for` item, or `match`
//! binding. Later passes resolve names through the same code, so a name means
//! one thing everywhere.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod account;
mod actions;
mod activities;
mod text_ranges;
pub use activities::option_type as activity_option_type;
mod bounds;
mod calls;
pub use calls::{
    optional_choice, resolve_stdlib, BUILTIN_FLAT, BUILTIN_MAP, BUILTIN_REPLACE_ALL, BUILTIN_SOME,
};
mod checks;
pub use checks::{can_unify, offset_param, style_value, surface_color};
mod closed;
pub use closed::page_roots;
mod collections;
pub use collections::collection_count_error;
mod component;
mod declared;
mod decorations;
mod each;
mod enums;
mod failure;
pub use failure::StatusRef;
mod frame;
mod frame_commands;
mod frames;
mod geometry;
mod held;
/// Bidirectional typed-hole inference and candidate ranking (`LLP 1223.003` D1).
pub mod holes;
mod ids;
mod inference;
pub(crate) use inference::{arms, disagree};
pub use inference::{infer, infer_recording_ternaries};
mod injects;
mod list_maximum;
mod lists;
mod literals;
mod match_arms;
pub use match_arms::each_arm as each_match_arm;
mod media;
mod mutations;
pub mod native_view;
mod optional_chain;
mod owned;
mod pages;
pub use pages::page_status;
mod payload;
mod persist;
/// Router declaration checking and compile-time path expansion (LLP 1038 D2/D3).
pub mod placeholder;
mod posts;
mod prop_defaults;
mod properties;
pub mod records;
mod refinements;
pub mod routes;
mod selection;
mod shadows;
mod sink;
pub use sink::TypeError;
pub(crate) use sink::{err, err_dependent, err_for_type, Sink};
mod slots;
mod static_data;
mod styles;
mod surface_arguments;
use surface_arguments::SurfaceArguments;
mod tagged_enums;
mod tasks;
pub use bounds::{free_type_name, MAX_TYPE_DEPTH};
pub use exact_plan::{PERMISSION_SEND, SHARE_SEND, TEXT_RANGE};
pub use holes::HoleInfo;
pub use payload::{
    handler_accepts, handler_arity, handler_arity_message, handler_parameters, handler_payload,
    handler_signature, is_handler, HANDLERS,
};
pub use selection::{
    alternate_event_record, defaults_to_empty, event_hands, event_record, optional_field,
    takes_image_load_size, OPTIONAL_EVENT_FIELDS,
};
pub use url::normalize_http_origin;
/// The strings call and the tables it is checked against (LLP 1060).
pub mod stores;
pub mod strings;
/// Cross-host URL-scheme admission table (LLP 1191 D2.4).
pub mod url;
mod uses;
mod visits;
mod vnext;
pub use vnext::{visit_commands, visit_scoped};

use checks::check_shape_cycles;
use contract_syntax::{
    BinOp, Component, Expr, File, IdCarrier, Span, TemplatePart, TypeExpr, UnOp,
};
use exact_plan::Stdlib;
use frame::Frame;
use injects::check_injects;
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

/// A closed type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ty {
    /// A finite vocabulary of strings.
    Enum(Vec<String>),
    /// An opaque nominal identifier with an explicit wire carrier (`Id<T[, string|number]>`).
    Id(String, IdCarrier),
    /// A declared payload-bearing tagged enum (`enum Name`).
    TaggedEnum(String),
    /// `number`
    Number,
    /// `string`
    String,
    /// `bool`
    Bool,
    /// `unit`
    Unit,
    /// `option<T>`
    Option(Box<Ty>),
    /// `list<T>`
    List(Box<Ty>),
    /// A list with a statically known maximum.
    BoundedList(Box<Ty>, u32),
    /// A shape, by name.
    Record(String),
    /// An action reference with optional explicit parameter types (`None` = bare `action` wildcard; `Some([])` = explicit `action()`).
    Action(Option<Vec<Ty>>),
    /// Not yet known (only inside an `option` from `none`, a `list` from
    /// `[]`, or an untyped parameter).
    Unknown,
}

impl std::fmt::Display for Ty {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        ids::fmt_ty(self, f)
    }
}

impl Ty {
    /// Whether a finite vocabulary is present, including under option/list/action.
    pub fn contains_enum(&self) -> bool {
        enums::contains(self)
    }
    /// An ordinary string, including a finite string vocabulary.
    pub fn is_string(&self) -> bool {
        matches!(self, Ty::String | Ty::Enum(_))
    }
    /// Whether any `?` remains.
    pub fn is_complete(&self) -> bool {
        match self {
            Ty::Unknown => false,
            Ty::Option(t) | Ty::List(t) | Ty::BoundedList(t, _) => t.is_complete(),
            Ty::Action(ps) => ps.as_deref().unwrap_or(&[]).iter().all(Ty::is_complete),
            _ => true,
        }
    }
    /// The most specific type both agree on, or `None` when they conflict.
    pub fn unify(&self, other: &Ty) -> Option<Ty> {
        ids::unify_ty(self, other)
    }
    /// Whether a value of this type may be passed where the roster spells `spec`.
    pub fn matches_roster(&self, spec: &str) -> bool {
        ids::matches_roster_ty(self, spec)
    }
    /// The roster's return spelling as a type.
    pub fn from_roster(spec: &str) -> Ty {
        ids::from_roster_ty(spec)
    }
}

type TaggedEnumVariant = (String, Vec<(String, Ty)>);

/// The shapes a file declares.
#[derive(Debug, Clone, Default)]
pub struct Shapes {
    /// Checked app route table, when declared. @ref LLP 1038 D2/D3.
    pub routes: Option<exact_route::Table>,
    /// Declared router slot name (`routes <slot>`), when declared.
    pub route_slot: Option<String>,
    route_returns: BTreeMap<Span, Ty>,
    /// Split rows in plan order, independent of the position of their parent route.
    pub route_splits: BTreeMap<String, usize>,
    /// Components bound directly to declarative routes (`LLP 1212` D2).
    pub route_components: std::collections::BTreeSet<String>,
    /// Components that `empty=` names. They read the router and do not assign it.
    pub route_empties: std::collections::BTreeSet<String>,
    /// All route occurrences of a screen, when the table includes fragments.
    pub route_mounts: BTreeMap<String, Vec<usize>>,
    /// Declared typed path parameters `(route_name, param_name) -> kind` (`LLP 1209` D2).
    pub route_param_kinds: BTreeMap<(String, String), contract_syntax::RouteParamKindAst>,
    /// Declared typed query parameters `(route_name, query_name) -> kind` (`LLP 1212` D2).
    pub route_query_kinds: BTreeMap<(String, String), contract_syntax::RouteParamKindAst>,
    /// Declared tab root route names (`LLP 1212` E5).
    pub route_tabs: std::collections::BTreeSet<String>,
    /// Root resource slot and record type behind the reserved media name.
    media_viewport: Option<Box<(u32, String)>>,
    /// The names besides `map`'s and `tagged_enums`' that a new type could not take.
    taken: std::collections::BTreeSet<String>,
    /// Each loaded file's own names for others' types ([`File::call_scopes`]).
    call_scopes: BTreeMap<u32, Vec<(String, String)>>,
    /// Shape name → fields in order.
    pub map: BTreeMap<String, Vec<(String, Ty)>>,
    /// Lazily populated field-name → position index per wide shape (`records::ShapeFieldIndexes`).
    pub(crate) field_indexes: Arc<std::sync::Mutex<records::ShapeFieldIndexes>>,
    /// Declared payload-bearing `enum`s: name → variants `(variant, [(field, ty)])`.
    pub tagged_enums: BTreeMap<String, Vec<TaggedEnumVariant>>,
    /// The shapes the app declares, which `Shape(field=…)` builds
    /// (LLP 1035.005.000 D3); the compiler's own are left out.
    pub declared: std::collections::BTreeSet<String>,
    /// `fn` name → (parameter types, result type) (LLP 1017 P5).
    pub fns: BTreeMap<String, (Vec<Ty>, Ty)>,
    /// A declared `source`'s name → its parameters' types (`declared.rs`).
    pub(crate) declared_sources: BTreeMap<String, Vec<Option<Ty>>>,
    /// Validated build-time `data` bindings: name → (resolved type, canonical `Value::to_bytes()`) (`LLP 1234`).
    /// Stored as `Arc<[u8]>` so `Shapes` / `Checked` remain `Send + Sync` across thread boundaries.
    pub static_data: BTreeMap<String, (Ty, Arc<[u8]>)>,
    /// Calls that name no component's action wherever expansion copies them: those in prop
    /// defaults, and those another component writes to a standard function the root shadows.
    unbound_calls: std::collections::BTreeSet<Span>,
    /// Input reads by the span of the type annotation or substituted string.
    defaulted_inputs: BTreeMap<Span, Ty>,
    /// Which attribute names set style rows (lowering's table): their
    /// branches may mix a number and a string, one CSS value space.
    pub style_attr: Option<fn(&str) -> bool>,
    /// The app's strings tables, when it has them (LLP 1060 D1).
    pub strings: Option<Arc<strings::Strings>>,
    /// Action name → the first component that declares it: a statement
    /// naming one out of its scope is told where it is (LLP 1089 D10).
    pub actions: BTreeMap<String, String>,
    /// An action or `fn` named like a standard function → what it is and
    /// where it is declared (`shadows`).
    pub shadows: BTreeMap<(String, String), (&'static str, Span)>,
    /// Shape name → how deep its values can nest (LLP 1090 D2), once every
    /// shape's fields are known.
    pub depths: BTreeMap<String, u32>,
    /// Call statements refused as ambiguous (LLP 1089 D1): never checked as
    /// host commands too, so their refusal is the only one.
    pub ambiguous: std::collections::BTreeSet<Span>,
    /// The sounds the app declares, by path (LLP 1096 D1): a literal
    /// `playSound` source names one.
    pub sounds: std::collections::BTreeSet<String>,
    /// The native modules' sends that answer nothing, by program-unique
    /// name: a statement naming one sends it (LLP 1133.004 D5).
    pub effects: std::collections::BTreeSet<String>,
    view_events: BTreeMap<String, contract_syntax::ViewEvents>,
    /// Where `x.length` reads a record's field (`lists::LengthReads`).
    pub(crate) lengths: Arc<std::sync::Mutex<lists::LengthReads>>,
    /// Nominal shape resolved for each `base with { ... }` span (`records::RecordUpdateShapes`).
    pub(crate) record_updates: Arc<std::sync::Mutex<records::RecordUpdateShapes>>,
    /// Which `?.` reads an option (`optional_chain::OptionalReads`).
    pub(crate) optional_reads: Arc<std::sync::Mutex<optional_chain::OptionalReads>>,
    /// Set while the expanded root is checked: a comparison or route value in a
    /// substituted child body is flagged here, and judged as written
    /// (`enums::check_authored_root`).
    pub(crate) expanded_comparison: Option<Arc<AtomicBool>>,
    /// Expression spans where a number-carried `Id<T, number>` widens to string.
    pub(crate) id_prints: Arc<std::sync::Mutex<std::collections::BTreeSet<Span>>>,
    /// Set by a read of each of `selection::OPTIONAL_EVENT_FIELDS` (`selection::drop_unread_fields`).
    pub(crate) reads_optional: Arc<[AtomicBool; selection::OPTIONAL_EVENT_FIELDS.len()]>,
    /// Set where the app names `Picked.relativePath` or takes a folder
    /// (`selection::drop_unread_fields`).
    pub(crate) keeps_paths: Arc<AtomicBool>,
    /// Set by reads of the built-in `ExactTime`'s optional fields; `None` when the app
    /// declares the record itself.
    pub(crate) reads_clock: Option<Arc<selection::ClockReads>>,
    track_list_maxima: bool,
    shadows_array: bool,
    collections: Option<Box<collections::Collections>>,
    /// Declarations refused without stopping the check: each field of an origin
    /// collection's row the origin cannot hold, and what a style gets wrong. A full check
    /// reports them with its own; a reader of the declarations alone reports them as its
    /// refusals.
    pub refused: Vec<TypeError>,
}

impl Shapes {
    /// Whether a view of this component reads the router by its declared name.
    pub fn reads_router(&self, component: &str) -> bool {
        self.route_components.contains(component) || self.route_empties.contains(component)
    }

    /// Whether a style operand can share an inference result across source locations.
    /// Calls, field reads and conversions can also record facts at that location.
    pub fn site_independent(&self, expr: &Expr) -> bool {
        expr.walk().all(|part| match part {
            Expr::Number(..) | Expr::Bool(..) | Expr::Unary(..) | Expr::Ternary(..) => true,
            Expr::Str(_, span) => !self.defaulted_inputs.contains_key(span),
            Expr::Ident(..) => self.collections.is_none(),
            Expr::Binary(op, ..) => !matches!(op, BinOp::Eq | BinOp::Ne),
            _ => false,
        })
    }

    /// Whether an authored declaration enables tracking list maxima.
    pub fn tracks_list_maxima(&self) -> bool {
        self.track_list_maxima
    }

    /// Resolve a written type, refusing one no value of could cross every
    /// target ([`Shapes::bounded`]).
    pub fn resolve(&self, t: &TypeExpr) -> Result<Ty, TypeError> {
        let ty = self.resolve_unbounded(t)?;
        self.bounded(&ty, t.span())?;
        Ok(ty)
    }

    /// A field's position and borrowed type in a shape.
    pub fn field(&self, shape: &str, name: &str) -> Option<(usize, &Ty)> {
        if let Some(field) = selection::optional_field(shape, name) {
            self.reads_optional[field].store(true, Ordering::Relaxed);
        }
        selection::read_clock(self, shape, name);
        selection::name_path(self, shape, name);
        records::field(self, shape, name)
    }
}

/// What a name refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ref {
    /// A state slot, by index in the component.
    Slot(u32),
    /// A derive, by index.
    Derive(u32),
    /// A resource, by index.
    Resource(u32),
    /// A mutation, by index (its value is `option<T>`).
    Mutation(u32),
    /// An action, by index.
    Action(u32),
    /// A prop, by index.
    Prop(u32),
    /// An action parameter, by index.
    Param(u32),
    /// A `for` item, `depth` region frames out (0 = innermost).
    Item(u32),
    /// A `for` item's position, `depth` region frames out (LLP 1062 D8).
    Index(u32),
    /// A `match` binding, `depth` region frames out.
    Bound(u32),
    /// A name an inline `match` expression binds; the index is lowering's.
    Local(u32),
}

/// A stack of scopes: component declarations at the bottom, then action
/// parameters or region frames.
#[derive(Debug, Clone, Default)]
pub struct Scope {
    // Branches own their stacks, and shared frames remain immutable.
    frames: Vec<Arc<Frame>>,
    probing: bool,
    // Inside an action's body, where geometry reads are allowed (LLP 1051.000 D2).
    action: bool,
    // The component whose declarations are the bottom frame; empty for a
    // scope of values alone.
    component: Arc<str>,
    // Authored sites of earlier named origin adds and their local indices.
    // Bare reads and status calls still use the ordinary frames.
    write_ids: Vec<(Span, u32)>,
    action_captures: Option<Arc<[usize]>>,
    paginated: Arc<[u32]>,
    send_keys: Arc<BTreeMap<usize, Ty>>,
}

impl Scope {
    /// A caller that discards error messages can skip spelling searches throughout inference.
    pub fn for_probe(mut self) -> Self {
        self.probing = true;
        self
    }

    /// Infer for a decision that can use the refusal's kind and location alone.
    pub fn probe(&self, expr: &Expr, shapes: &Shapes) -> Result<Ty, (&'static str, Span)> {
        let probe;
        let scope =
            if self.probing || matches!(expr, Expr::Number(..) | Expr::Str(..) | Expr::Bool(..)) {
                self
            } else {
                probe = self.clone().for_probe();
                &probe
            };
        infer(expr, scope, shapes).map_err(|e| (e.id, e.span))
    }

    /// The component this scope belongs to, for a refusal that names it.
    pub fn component(&self) -> &str {
        &self.component
    }

    /// Bind an origin `add` write's made key for expressions after the write in this
    /// action block (LLP 1203.001 §9).
    pub fn push_write_id(&mut self, site: Span, local: u32) {
        self.write_ids.push((site, local));
    }

    /// The local index holding the id drawn by an earlier write in scope.
    pub fn write_id(&self, site: Span) -> Option<u32> {
        self.write_ids
            .iter()
            .rev()
            .find_map(|&(at, local)| (at == site).then_some(local))
    }

    /// Mark this scope as an action's body: geometry reads are allowed here
    /// and nowhere else (LLP 1051.000 D2).
    pub fn enter_action(&mut self) {
        self.action = true;
    }

    /// Leave an action's body (a walker reusing one scope across bodies).
    pub fn leave_action(&mut self) {
        self.action = false;
    }

    /// Whether this scope is an action's body.
    pub fn in_action(&self) -> bool {
        self.action
    }

    /// Push a non-region frame (component declarations, action parameters).
    pub fn push(&mut self, names: Vec<(String, Ref, Ty)>) {
        self.frames.push(Arc::new(Frame::new(names, false)));
    }

    /// Push a region frame binding at most one name (`for` item or `match` binding).
    pub fn push_region(&mut self, name: Option<(String, Ref, Ty)>) {
        self.frames
            .push(Arc::new(Frame::new(name.into_iter().collect(), true)));
    }

    /// Push a `for` row's frame: its item, and its position when named.
    pub fn push_each(&mut self, item: &str, index: Option<&str>, ty: Ty) {
        let mut names = vec![(item.to_string(), Ref::Item(0), ty)];
        names.extend(index.map(|i| (i.to_string(), Ref::Index(0), Ty::Number)));
        self.frames.push(Arc::new(Frame::new(names, true)));
    }

    /// The one value name in scope `name` most plausibly misspells. Actions
    /// are the driver's to suggest (it knows the handler's position), and a
    /// generated name (`count#2`, `x@1`) is never offered.
    pub fn suggest(&self, name: &str) -> Option<&str> {
        let names = self
            .frames
            .iter()
            .flat_map(|f| f.names.iter())
            .filter_map(|(n, _, t)| {
                (!matches!(t, Ty::Action(_)) && !n.contains(['#', '@'])).then_some(n.as_str())
            });
        contract_syntax::suggestion(name, names)
    }

    /// Add a name at the end of frame `at`, copying the frame only when
    /// another scope shares it.
    pub(crate) fn push_name_at(&mut self, at: usize, entry: (String, Ref, Ty)) {
        Arc::make_mut(&mut self.frames[at]).push_name(entry);
    }

    /// Pop the innermost frame.
    pub fn pop(&mut self) {
        self.frames.pop();
    }

    /// How many region frames are on the stack.
    pub fn region_depth(&self) -> u32 {
        self.frames.iter().filter(|f| f.region).count() as u32
    }

    /// Resolve a name. `Item`/`Bound` come back with their depth from the
    /// innermost region frame. The type borrows its immutable scope frame.
    pub fn lookup(&self, name: &str) -> Option<(Ref, &Ty)> {
        let mut depth = 0u32;
        for frame in self.frames.iter().rev() {
            if let Some(i) = frame.find(name) {
                let (_, r, t) = &frame.names[i];
                let r = match r {
                    Ref::Item(_) => Ref::Item(depth),
                    Ref::Index(_) => Ref::Index(depth),
                    Ref::Bound(_) => Ref::Bound(depth),
                    other => *other,
                };
                return Some((r, t));
            }
            if frame.region {
                depth += 1;
            }
        }
        None
    }
}

/// The inferred types of one component's declarations.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ComponentTypes {
    /// The component's name.
    pub name: String,
    /// Prop types, in declaration order.
    pub props: Vec<Ty>,
    /// Slot types.
    pub slots: Vec<Ty>,
    /// Derive types.
    pub derives: Vec<Ty>,
    /// Resource types (their declared shapes).
    pub resources: Vec<Ty>,
    /// Mutation reply types, `T` (the name reads as `option<T>`).
    pub mutations: Vec<Ty>,
    /// Scalar send keys by mutation index.
    pub send_keys: Arc<BTreeMap<usize, Ty>>,
    /// Action parameter types, per action.
    pub actions: Vec<Vec<Ty>>,
    /// The data seam's signatures (LLP 1027 D2): for each source name a
    /// `resource` or a `send` uses, its parameter types and result type,
    /// unified across every use — a disagreement is `type-source-signature`.
    pub sources: BTreeMap<String, (Vec<Ty>, Ty)>,
    surfaces: SurfaceArguments,
}

/// Record one use of data source `source` in the component's signature
/// table, unifying with the uses before it: one source, one signature.
pub(crate) fn record_source(
    ct: &mut ComponentTypes,
    source: &str,
    params: Vec<Ty>,
    result: Ty,
    span: Span,
) -> Result<(), TypeError> {
    // Runner sources and the host account reader each fill their reader's shape.
    // The source table names the source with the first reader's signature.
    if source == "exactAccount" || exact_plan::runner_owned_source(source) {
        ct.sources
            .entry(source.to_string())
            .or_insert((params, result));
        return Ok(());
    }
    let used = (params, result);
    // The optional copy of a source and the source are one to the author.
    let other = contract_syntax::other_copy(source);
    if let Some(have) = ct.sources.get(&other) {
        unified(
            contract_syntax::copied_source(source).unwrap_or(source),
            &as_declared(&other, have),
            &as_declared(source, &used),
            span,
        )?;
    }
    let used = match ct.sources.get(source) {
        Some(have) => unified(source, have, &used, span)?,
        None => used,
    };
    ct.sources.insert(source.to_string(), used);
    Ok(())
}

/// A source's parameters and its answer.
type Signature = (Vec<Ty>, Ty);

/// The signature that the author declares for `source`, which can be an optional copy.
fn as_declared(source: &str, (params, result): &Signature) -> Signature {
    let result = match result {
        Ty::Option(answer) if contract_syntax::copied_source(source).is_some() => answer,
        _ => result,
    };
    (params.clone(), result.clone())
}

/// What two uses of `source` agree on.
fn unified(
    source: &str,
    (have_params, have_result): &Signature,
    (params, result): &Signature,
    span: Span,
) -> Result<Signature, TypeError> {
    if have_params.len() != params.len() {
        return err(
            "type-source-signature",
            format!(
                "`{source}` takes {} arguments here and {} elsewhere: one source, one signature",
                params.len(),
                have_params.len()
            ),
            span,
        );
    }
    let mut unified = Vec::with_capacity(params.len());
    for (i, (a, b)) in have_params.iter().zip(params).enumerate() {
        match a.unify(b) {
            Some(u) => unified.push(u),
            None => {
                return err(
                    "type-source-signature",
                    format!("`{source}` takes `{b}` as argument {i} here and `{a}` elsewhere: one source, one signature"),
                    span,
                )
            }
        }
    }
    let result = match have_result.unify(result) {
        Some(u) => u,
        None => {
            return err(
                "type-source-signature",
                format!("`{source}` answers `{result}` here and `{have_result}` elsewhere: one source, one signature"),
                span,
            )
        }
    };
    Ok((unified, result))
}

/// A checked component file and the exact expansion its types describe.
/// Later passes borrow this result instead of repeating component expansion.
pub struct Checked<'a> {
    /// Authored declarations, retained for scopes and source locations.
    pub file: &'a File,
    /// Inferred types, including the expanded root's lifted declarations.
    pub types: Types,
    /// The root and row ownership used during inference.
    pub expanded: contract_syntax::Expanded,
}

/// Everything the checker learned.
#[derive(Debug, Clone, Default)]
pub struct Types {
    /// Shapes.
    pub shapes: Shapes,
    /// Per component, in file order.
    pub components: Vec<ComponentTypes>,
    /// Per store, in the order of [`File::stores`].
    pub stores: Vec<ComponentTypes>,
    /// The stores themselves as they were checked, each call of an own action expanded.
    pub called_stores: Vec<Component>,
}

impl Types {
    /// The component's declaration scope: props, slots, derives, resources, actions.
    pub fn component_scope(&self, c: &Component, ct: &ComponentTypes) -> Scope {
        #[cfg(test)]
        component::SCOPE_BUILDS.with(|count| count.set(count.get() + 1));
        let mut names = Vec::with_capacity(component::declaration_count(c));
        for (i, p) in c.props.iter().enumerate() {
            names.push((p.name.clone(), Ref::Prop(i as u32), ct.props[i].clone()));
        }
        for (j, p) in c.injects.iter().enumerate() {
            let i = c.props.len() + j;
            names.push((p.name.clone(), Ref::Prop(i as u32), ct.props[i].clone()));
        }
        for (i, s) in c.states.iter().enumerate() {
            names.push((s.name.clone(), Ref::Slot(i as u32), ct.slots[i].clone()));
        }
        for (i, d) in c.derives.iter().enumerate() {
            names.push((d.name.clone(), Ref::Derive(i as u32), ct.derives[i].clone()));
        }
        for (i, r) in c.resources.iter().enumerate() {
            names.push((
                r.name.clone(),
                Ref::Resource(i as u32),
                ct.resources[i].clone(),
            ));
        }
        for (i, m) in c.mutations.iter().enumerate() {
            names.push((
                m.name.clone(),
                Ref::Mutation(i as u32),
                Ty::Option(Box::new(ct.mutations[i].clone())),
            ));
        }
        if let Some((slot, shape)) = self.shapes.media_viewport.as_deref() {
            // Children type-check before inlining. Only the root owns the answer.
            if !names
                .iter()
                .any(|(n, _, _)| n == contract_syntax::EXACT_RM_RESOURCE)
            {
                let root = self
                    .components
                    .first()
                    .is_some_and(|first| first.name == c.name);
                names.push((
                    contract_syntax::EXACT_RM_RESOURCE.into(),
                    Ref::Resource(if root { *slot } else { u32::MAX }),
                    Ty::Record(shape.clone()),
                ));
            }
        }
        if self.shapes.reads_router(&c.name) {
            if let Some(slot) = &self.shapes.route_slot {
                if !names.iter().any(|(n, _, _)| n == slot) {
                    names.push((
                        slot.clone(),
                        Ref::Slot(u32::MAX),
                        Ty::Record("Router".into()),
                    ));
                }
            }
        }
        for (i, a) in c.actions.iter().enumerate() {
            names.push((
                a.name.clone(),
                Ref::Action(i as u32),
                Ty::Action(Some(ct.actions[i].clone())),
            ));
        }
        let mut scope = Scope {
            component: Arc::from(c.name.as_str()),
            action_captures: calls::captures(c),
            paginated: pages::indices(c),
            send_keys: ct.send_keys.clone(),
            ..Scope::default()
        };
        scope.push(names);
        scope
    }
}

/// `exactGeometry("words", threshold=0.5)`: the share of a row that has to show before
/// `scroll.visibleKeys` holds its key. Hosts read it from the plan before the first frame, so it
/// is a literal.
fn geometry_threshold(arg: &Expr, index: usize) -> Result<Ty, TypeError> {
    let literal = match arg {
        Expr::NamedArg(name, value, _) if index == 1 && name == "threshold" => match **value {
            Expr::Number(share, _) => Some(share),
            _ => None,
        },
        _ => {
            return err(
                "type-geometry-argument",
                "after the element's id, `exactGeometry` takes one more argument, by its name: `threshold=0.5`, the share of a row that has to show before `scroll.visibleKeys` holds its key",
                arg.span(),
            )
        }
    };
    if literal.is_some_and(|share| (0.0..=1.0).contains(&share)) {
        return Ok(Ty::Number);
    }
    err(
        "type-geometry-threshold",
        "`threshold` is a number from 0 to 1 written in place, such as `threshold=0.5` for half of a row. Without it, any part of a row counts",
        arg.span(),
    )
}

/// A source's argument. The seam's signature (LLP 1027 D2) is built from
/// the call sites, so a literal `[]` or `none` (or `some(…)` of one) passed
/// to a source with no declared parameter to type it has nothing to complete
/// its `?` and is refused here, at the argument. Any other argument is
/// inferred as it stands: a state a later action writes is `?` now and
/// complete once every body has been checked, which the seam's final pass
/// confirms.
pub(crate) fn source_argument(
    arg: &Expr,
    index: usize,
    source: &str,
    scope: &Scope,
    shapes: &Shapes,
) -> Result<Ty, TypeError> {
    fn untyped_literal(e: &Expr) -> bool {
        match e {
            Expr::None(_) => true,
            Expr::List(items, _) => items.iter().all(untyped_literal),
            Expr::Some(inner, _) => untyped_literal(inner),
            _ => false,
        }
    }
    if source == "exactGeometry" && index > 0 {
        return geometry_threshold(arg, index);
    }
    if let Expr::NamedArg(_, _, span) = arg {
        if !shapes.declared_sources.contains_key(source) {
            return err(
                "type-named-argument",
                format!("`{source}` is not a name of this file, and only a module's operation takes named arguments here. If a module of the app declares `{source}`, add it to the names of that module's `use` line, as in `use {source} from \"local/name\"`. A function of the app's own code takes its arguments in order, without names"),
                *span,
            );
        }
    }
    let t = infer(arg, scope, shapes)?;
    if let Some(declared) = declared::argument(arg, index, source, &t, scope, shapes) {
        return Ok(declared);
    }
    if t.is_complete() || !untyped_literal(arg) {
        return Ok(t);
    }
    err(
        "type-cannot-infer",
        format!(
            "cannot infer what `{t}` passes to `{source}`: nothing here says its type; pass a typed value (a state, `some(x)`, a list from a source or `map`/`filter`)"
        ),
        arg.span(),
    )
}

/// `t`, a use's argument, as the declared type of the prop it fills
/// ([`Expr::Typed`]): `none`'s `option<?>` becomes the declared option. A
/// state's declared type, which is an `Expr::Typed` too, is refused in its
/// own words by `component::state_type` before this runs.
pub fn ascribe(
    t: &Ty,
    expr: &Expr,
    declared: &TypeExpr,
    shapes: &Shapes,
    span: Span,
    scope: &Scope,
) -> Result<Ty, TypeError> {
    // Defaults, providers and arguments are checked at their own sites.
    // Rechecking a read here would report a bad provider as a bad prop too.
    if let Some(input) = shapes.defaulted_inputs.get(&declared.span()) {
        return Ok(input.clone());
    }
    let declared = shapes.resolve(declared)?;
    match fits(&declared, t, expr, scope, shapes) {
        Some(t) => Ok(t),
        None => err(
            "type-prop",
            format!("this argument is `{t}`, where the prop is declared `{declared}`"),
            span,
        ),
    }
}

/// `t`, `expr`'s inferred type, as `declared` when it fits.
pub fn fits(declared: &Ty, t: &Ty, expr: &Expr, scope: &Scope, shapes: &Shapes) -> Option<Ty> {
    checks::accepts_expr(declared, expr, t, scope, shapes).then(|| {
        if declared.contains_enum() || declared.contains_list_maximum() {
            declared.clone()
        } else {
            declared.unify(t).expect("accepted types unify")
        }
    })
}

/// Check shared shapes and functions, including a module without a root component.
/// Navigation uses the same declaration rules as executable compilation.
/// `strings` are the app's tables, which a `t(...)` in a `fn` body is checked against.
pub fn check_declarations(
    file: &File,
    strings: Option<Arc<strings::Strings>>,
) -> Result<Shapes, TypeError> {
    let mut shapes = Shapes {
        strings,
        view_events: file.view_events.clone(),
        track_list_maxima: list_maximum::declared_in(file),
        media_viewport: vnext::media_viewport(file),
        taken: bounds::taken(file),
        call_scopes: file.call_scopes.clone(),
        ..Shapes::default()
    };
    for c in &file.components {
        for a in &c.actions {
            shapes
                .actions
                .entry(a.name.clone())
                .or_insert_with(|| c.name.clone());
        }
    }
    shadows::declare(file, &mut shapes);
    shapes.sounds = file.sounds.iter().map(|s| s.source.clone()).collect();
    shapes.effects = (file.modules.iter())
        .filter(|m| m.kind == contract_syntax::ModuleKind::Send && m.answers.is_none())
        .map(|m| m.name.clone())
        .collect();
    routes::declare(file, &mut shapes)?;
    selection::declare(file, &mut shapes);
    geometry::declare(file, &mut shapes);
    geometry::declare_grapheme(file, &mut shapes);
    decorations::declare(&mut shapes);
    text_ranges::declare(file, &mut shapes);
    checks::models::declare(file, &mut shapes);
    failure::declare(&mut shapes);
    for s in &file.shapes {
        if shapes.map.contains_key(&s.name) {
            // A compiler-declared shape (`Geometry`, `Failure`, `Router`, …) is not a second declaration
            // of the app's own.
            let message = if shapes.declared.contains(&s.name) {
                format!("shape `{}` declared twice", s.name)
            } else {
                format!(
                    "`{}` is a shape the compiler declares; name the app's shape another way",
                    s.name
                )
            };
            return err("type-duplicate-shape", message, s.span);
        }
        shapes.map.insert(s.name.clone(), Vec::new());
        shapes.declared.insert(s.name.clone());
    }
    tagged_enums::register_names(file, &mut shapes)?;
    check_shape_cycles(file, &shapes)?;
    tagged_enums::declare(file, &mut shapes)?;
    for s in &file.shapes {
        let mut fields = Vec::with_capacity(s.fields.len());
        for f in &s.fields {
            let ty = shapes.resolve_value_with(&f.ty, || {
                format!("field `{}` of shape `{}`", f.name, s.name)
            })?;
            fields.push((f.name.clone(), ty));
        }
        shapes.map.insert(s.name.clone(), fields);
    }
    // Built-in host resource shapes (`LLP 1259.004`): registered after `file.shapes` so user
    // declarations shadow cleanly, and excluded from `shapes.declared` so apps cannot construct
    // fake host records.
    selection::declare_host_shapes(file, &mut shapes);
    if let Some(routes) = &file.routes {
        routes::results::declare(file, routes, &mut shapes)?;
    }
    shapes.measure_shapes();
    for s in &file.shapes {
        shapes.bounded(&Ty::Record(s.name.clone()), s.span)?;
    }
    for decl in &file.enums {
        shapes.bounded(&Ty::TaggedEnum(decl.name.clone()), decl.span)?;
    }
    shapes.collections = collections::declare(file, &shapes)?;
    shapes.refused = collections::unheld_fields(file, &shapes);
    prop_defaults::check_fields(file, &shapes)?;
    static_data::declare(file, &mut shapes)?;
    declared::record(file, &mut shapes);
    // Declare all signatures first so a file `fn` shadows even a later
    // addition to the roster. Each body sees only its parameters. Expansion
    // at the call site requires an acyclic call graph (LLP 1017 P5).
    for f in &file.fns {
        // @ref LLP 1035.005.000 D3 — `Name(…)` builds a declared shape.
        if shapes.declared.contains(&f.name) || records::COMPILER_RECORDS.contains(&f.name.as_str())
        {
            return err(
                "type-fn-shape-name",
                format!(
                    "`fn {}` has a shape's name, and `{}(field=…)` builds that shape: pick another",
                    f.name, f.name
                ),
                f.span,
            );
        }
        if shapes.static_data.contains_key(&f.name) {
            return err(
                "type-duplicate-data",
                format!("`fn {}` collides with `data {}`", f.name, f.name),
                f.span,
            );
        }
        if shapes.fns.contains_key(&f.name) {
            return err(
                "type-duplicate-fn",
                format!("`fn {}` declared twice", f.name),
                f.span,
            );
        }
        let mut params = Vec::with_capacity(f.params.len());
        for p in &f.params {
            let Some(t) = &p.ty else {
                return err(
                    "type-fn-param",
                    format!("parameter `{}` of `fn {}` needs a type", p.name, f.name),
                    p.span,
                );
            };
            params.push(
                shapes.resolve_value_with(t, || {
                    format!("parameter `{}` of `fn {}`", p.name, f.name)
                })?,
            );
        }
        let ret = shapes.resolve_value_with(&f.ret, || format!("the result of `fn {}`", f.name))?;
        shapes.fns.insert(f.name.clone(), (params, ret));
    }
    shapes.shadows_array = shapes.data("Array").is_some()
        || shapes.fns.contains_key("Array")
        || shapes.tagged_enums.contains_key("Array")
        || shapes.declared.contains("Array")
        || file
            .vnext()
            .is_some_and(|v| v.enum_vocabs.contains_key("Array"));
    for f in &file.fns {
        let (params, ret) = &shapes.fns[&f.name];
        let mut scope = Scope::default();
        scope.push(
            f.params
                .iter()
                .enumerate()
                .map(|(i, p)| (p.name.clone(), Ref::Local(i as u32), params[i].clone()))
                .collect(),
        );
        let t = infer(&f.body, &scope, &shapes)?;
        if !checks::accepts_expr(ret, &f.body, &t, &scope, &shapes) {
            return err(
                "type-fn-return",
                format!("`fn {}` declares `{ret}` but its body is `{t}`", f.name),
                f.body.span(),
            );
        }
    }
    checks::check_function_cycles(file)?;
    let refused = styles::check(file, &shapes);
    shapes.refused.extend(refused);
    Ok(shapes)
}

/// Check a file: shared declarations, then every component. The first
/// refusal, as [`check_all`] orders them.
pub fn check(file: &File, style_attr: fn(&str) -> bool) -> Result<Checked<'_>, TypeError> {
    check_with_sites(file, (false, true, Copies::Calls), style_attr, None)
        .0
        .map_err(|mut all| all.swap_remove(0))
}

/// Check a file and report every independent refusal, call sites first; `mapped` retains source provenance.
/// `style_attr` says which attribute names set style rows; `strings` are the
/// app's tables, which `t(...)` is checked against.
pub fn check_all(
    file: &File,
    mapped: bool,
    style_attr: fn(&str) -> bool,
    strings: Option<Arc<strings::Strings>>,
) -> Result<Checked<'_>, Vec<TypeError>> {
    check_with_sites(file, (mapped, true, Copies::Calls), style_attr, strings).0
}

/// Like [`check_all`], forcing full syntactic expansion of all components (used by explicit
/// inline-oracle lowering and differential checks).
pub fn check_all_expanded(
    file: &File,
    mapped: bool,
    style_attr: fn(&str) -> bool,
    strings: Option<Arc<strings::Strings>>,
) -> Result<Checked<'_>, Vec<TypeError>> {
    check_with_sites(file, (mapped, true, Copies::All), style_attr, strings).0
}

/// Check every written arm for the structural comparison with the Lean expander.
pub fn check_written(
    file: &File,
    style_attr: fn(&str) -> bool,
    strings: Option<Arc<strings::Strings>>,
) -> Result<Checked<'_>, Vec<TypeError>> {
    check_with_sites(file, (false, true, Copies::Written), style_attr, strings).0
}

/// [`check_all`] for a compile. Places that draw the same fill can share its nodes, and so can
/// equal calls, which lowering expands again where it needs each place
/// ([`contract_syntax::Expanded::repeats`]). A finding on the result that
/// [stands for others](contract_syntax::inline::Shared::standing) needs these calls apart.
/// Also returns the typed [`HoleInfo`] map collected directly by the hole pass so callers
/// (`contract check`, `exact check`) never re-parse diagnostic prose.
pub fn check_all_with_holes(
    file: &File,
    mapped: bool,
    style_attr: fn(&str) -> bool,
    strings: Option<Arc<strings::Strings>>,
) -> (
    Result<Checked<'_>, Vec<TypeError>>,
    BTreeMap<Span, HoleInfo>,
) {
    check_with_sites(file, (mapped, true, Copies::Places), style_attr, strings)
}

/// Check with declaration provenance and ownership identities, omitting caller spans.
pub fn check_all_for_verification(
    file: &File,
    style_attr: fn(&str) -> bool,
    strings: Option<Arc<strings::Strings>>,
) -> Result<Checked<'_>, Vec<TypeError>> {
    check_with_sites(file, (true, false, Copies::All), style_attr, strings).0
}

/// Which copies the checked expansion leaves out.
#[derive(Clone, Copy, PartialEq)]
enum Copies {
    /// Keep every arm, even when a slot wrapper has a known choice.
    Written,
    /// Give each call and each surviving place its own nodes.
    All,
    /// Those of closed components ([`closed::select_unexpanded`]).
    Calls,
    /// Also those of a fill that several places draw.
    Places,
}

fn check_with_sites(
    file: &File,
    (capture_sites, capture_callers, copies): (bool, bool, Copies),
    style_attr: fn(&str) -> bool,
    strings: Option<Arc<strings::Strings>>,
) -> (
    Result<Checked<'_>, Vec<TypeError>>,
    BTreeMap<Span, HoleInfo>,
) {
    if file.components.is_empty() {
        let mut errors = vec![TypeError::new(
            "analyze-no-component",
            "a file needs a component".into(),
            Span::point(1, 1),
        )];
        if let Some(shown) = stores::beside_a_root(file) {
            errors.extend(
                check_all(&shown, false, style_attr, strings)
                    .err()
                    .unwrap_or_default(),
            );
        }
        return (Err(errors), BTreeMap::new());
    }
    let mut shapes = match check_declarations(file, strings) {
        Ok(s) => s,
        Err(e) => return (Err(vec![e]), BTreeMap::new()),
    };
    if let Err(e) = account::partition(file) {
        return (Err(vec![e]), BTreeMap::new());
    }
    if let Err(e) = mutations::check_file(file, &shapes) {
        return (Err(vec![e]), BTreeMap::new());
    }
    shapes.style_attr = Some(style_attr);
    // A call naming both a host command and an action in its component's
    // scope, refused before anything expands (LLP 1089 D1).
    let ambiguous = contract_syntax::inline::calls::ambiguous(file);
    shapes.ambiguous = ambiguous.iter().map(|a| a.span).collect();
    let mut types = Types {
        shapes,
        components: Vec::new(),
        stores: Vec::new(),
        called_stores: Vec::new(),
    };
    let root = &file.components[0];
    // The root's entry stands in until the root itself is checked.
    types.components.push(ComponentTypes {
        name: root.name.clone(),
        props: root
            .props
            .iter()
            .chain(&root.injects)
            .map(|p| {
                p.ty.as_ref()
                    .and_then(|t| types.shapes.resolve(t).ok())
                    .unwrap_or(Ty::Unknown)
            })
            .collect(),
        ..ComponentTypes::default()
    });
    let mut sink = Sink::default();
    for (index, component) in file.components.iter().enumerate() {
        for slot in &component.states {
            if index != 0 && slot.name.starts_with("@collect:") {
                sink.push(TypeError::new(
                    "syntax-expected-section",
                    "Move `collect:` to the root component.".into(),
                    slot.span,
                ));
            }
            if let Some(name) = slot.name.strip_prefix("@report:") {
                if index == 0
                    || !root
                        .states
                        .iter()
                        .any(|s| s.name.strip_prefix("@collect:") == Some(name))
                {
                    sink.push(TypeError::new(
                        "syntax-expected-section",
                        format!("Declare `{name}: bool = any` under `collect:` in the root and report `{name}` from a descendant."),
                        slot.span,
                    ));
                }
            }
        }
    }
    for refusal in std::mem::take(&mut types.shapes.refused) {
        sink.push(refusal);
    }
    // Each owner has a copy of a store's members, which would repeat its errors.
    let Some(stores) = stores::check(file, &mut types, &mut sink) else {
        return (Err(sink.errors), sink.holes);
    };
    (types.called_stores, types.stores) = stores.into_iter().unzip();
    for a in &ambiguous {
        sink.push(TypeError::new(
            contract_syntax::inline::calls::Ambiguous::ID,
            a.message(),
            a.span,
        ));
    }
    posts::check_targets(file, &types.shapes.ambiguous, &mut sink);
    // Each component's calls of its own actions, expanded in its own scope
    // before any body is checked (LLP 1089 D7): a child's body holds them.
    let (mut called, refused) = contract_syntax::inline::calls::expand_file(file);
    if !refused.is_empty() {
        for e in refused {
            sink.push(TypeError::new(e.id, e.message, e.span));
        }
        // Unexpanded action calls still look like unknown host commands.
        return (Err(sink.errors), sink.holes);
    }
    vnext::check_children(&called, &mut types, &mut sink);
    prop_defaults::check(&mut called, &mut types, &mut sink);
    // The root is checked against its inlined view, so a handler's real call
    // site (behind a child's prop) types the action's parameters.
    // The expanded root (LLP 1017 P4c): the inlined view plus every stateful
    // child's own declarations, lifted in — what lowering will lower.
    // A use that cannot be expanded is refused and left out; the rest of the
    // root is still checked, what it lacked reading as `?`.
    // Classify strictly closed-interface components that can stay unexpanded during frontend
    // checking (`LLP 1243.002` D4 / Wave 4), preventing O(2^D) slot blowup and O(U * |C|)
    // expansion cost before lowering.
    let selective = matches!(copies, Copies::Calls | Copies::Places);
    let unexpanded = if selective && sink.errors.is_empty() {
        closed::select_unexpanded(&called, &types)
    } else {
        std::collections::BTreeSet::new()
    };
    let phase = contract_syntax::progress::phase("check", || {
        let rows = called.routes.as_ref().map_or(&[][..], |r| &r.rows);
        [
            ("unexpanded", unexpanded.len()),
            ("routes", rows.len()),
            (
                "screens",
                rows.iter().filter(|r| r.component.is_some()).count(),
            ),
            (
                "arms",
                contract_syntax::inline::routes::screen_arms(&called),
            ),
        ]
    });
    let (mut expanded, refused) = if copies == Copies::Written {
        contract_syntax::inline::expand_written(&called)
    } else if selective {
        // A collection tells apart the places that read it.
        let repeats = copies == Copies::Places && types.shapes.collections.is_none();
        contract_syntax::inline::expand_checked_selective(
            &called,
            capture_callers,
            &unexpanded,
            repeats,
        )
    } else if capture_callers {
        contract_syntax::expand_checked(&called, capture_sites)
    } else {
        contract_syntax::inline::expand_checked_for_verification(&called)
    };
    if file.excess().is_some() {
        return (Err(Vec::new()), sink.holes);
    }
    for e in refused {
        // Only the expanded view knows this is a row. Its refusal explains how
        // to use a second source, so drop the earlier placeholder diagnosis.
        if e.id == "syntax-child-request-place" {
            sink.errors.retain(|error| {
                error.id != "type-placeholder-reads"
                    || !called
                        .components
                        .iter()
                        .flat_map(|c| &c.resources)
                        .filter(|r| r.span == e.span)
                        .filter_map(|r| r.placeholder.as_ref())
                        .flat_map(|p| &p.args)
                        .flat_map(Expr::walk)
                        .any(|arg| arg.span() == error.span)
            });
        }
        sink.push(TypeError::new(e.id, e.message, e.span));
    }
    // The checks would visit every copy.
    if contract_syntax::inline::Refusal::names(&sink.errors, contract_syntax::inline::COPIES) {
        return (Err(sink.errors), sink.holes);
    }
    owned::host_rows_by_placement(&called, &types, &expanded, &mut sink);
    if let Some(collections) = &types.shapes.collections {
        if let Err(e) = collections::check_placements(collections, &expanded, file) {
            sink.push(e);
            return (Err(sink.errors), sink.holes);
        }
    }
    sink.surfaces = capture_sites.then(BTreeMap::new);
    for e in tasks::starts_from_request(&called, &expanded) {
        sink.push(e);
    }
    // A comparison in the expanded root is judged where it was written.
    if called.components.len() > 1 || !called.components[0].injects.is_empty() {
        types.shapes.expanded_comparison = Some(Arc::default());
    }
    let independent = vnext::check_root(file, &mut types, &expanded, &mut sink);
    types.components[0].surfaces = sink.surfaces.take().unwrap_or_default();
    enums::check_authored_root(&called, &expanded, &mut types, &mut sink);
    persist::check(file, &types, &expanded, &mut sink);
    enums::as_written(&mut types, |types| {
        vnext::check_file(file, types, &expanded, &mut sink)
    });
    // What lowering lowers: each caller's names renamed apart from what its
    // callees read, after the checks spoke in the author's (LLP 1089 D7).
    contract_syntax::hygiene(&mut expanded, file);
    phase.end(|| expanded.counts());
    expanded.own_layouts();
    let shared = expanded.shared_calls();
    let errors = sink.errors.iter();
    let at = errors.flat_map(|e| shared.standing(e.span, &e.message));
    let at = shared.alike(at.collect());
    if !at.is_empty() {
        let mut apart = file.clone();
        contract_syntax::inline::keep_calls_apart(&mut apart, at);
        let kind = (capture_sites, capture_callers, copies);
        let strings = types.shapes.strings.clone();
        if let (Err(errors), holes) = check_with_sites(&apart, kind, style_attr, strings) {
            return (Err(errors), holes);
        }
    }
    let holes = sink.holes;
    if sink.errors.is_empty() {
        selection::drop_unread_fields(&mut types.shapes);
        selection::drop_unread_clock(&mut types.shapes);
        (
            Ok(Checked {
                file,
                types,
                expanded,
            }),
            holes,
        )
    } else {
        let mut errors = uses::prefer_call_sites(sink.errors, independent, file, &types, &expanded);
        stores::caused_by_arguments(file, file.components.iter(), &mut errors);
        for e in &mut errors {
            records::nominal(e, &types.shapes, file);
        }
        (Err(errors), holes)
    }
}

#[cfg(test)]
mod provided_tests;
#[cfg(test)]
mod repeats_tests;
#[cfg(test)]
mod scope_tests;
