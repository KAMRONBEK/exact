//! Selected Contract instructions. Evaluation only visits function pointers in the body.
#![cfg_attr(exact_core_no_std, no_std)]
#![forbid(unsafe_code)]
extern crate alloc;
#[cfg(not(exact_core_no_std))]
use core::primitive::f64 as float;
#[cfg(exact_core_no_std)]
use libm as float;

use alloc::{borrow::ToOwned, boxed::Box, format, string::String, vec::Vec};
mod bounds;
pub use bounds::Size as ValueSize;
mod callback;
mod equality;
#[cfg(exact_send_keys)]
mod keys;
mod pixels;
mod row_number;
use equality::{any_number, normalize};
pub use equality::{equal, equivalent, one_nan, same};
pub use pixels::{Pixels, MOST_BYTES as PIXELS_BYTES};
pub use row_number::{row_number, RowNumber};
pub mod calls;
mod expressions;
pub mod native;
pub mod native_props;
/// Write records positionally, integers below 10^15 in magnitude as integers
/// and other finite numbers as their shortest decimal. Escape only quotes,
/// backslashes and control bytes in strings.
pub use exact_plan::value::untyped_json as untyped;
/// The `en-US` and localized formatters, owned by `exact-core-eval`.
#[allow(dead_code)]
pub mod format;
pub use format::formatting;
pub mod lists;
pub use exact_core_route as routes;
pub use exact_route::PATH_PARAMETER_ERROR;
mod shared;
mod steps;
pub mod strings;
#[cfg(exact_shared_derives)]
pub use shared::Shareable;
pub use shared::{shares, Shared};
pub use steps::{
    instruction, linked_name, lower, lower_linked, resolve_symbols, write_linked_body,
};

/// Format a number as JavaScript's `String(n)` (ECMA-262 §6.1.6.1.20).
pub fn format_number(n: f64) -> String {
    let mut s = String::new();
    exact_num::push_js(n, &mut s);
    s
}
use exact_plan::{bytes::Reader, ActionsId, Opcode, Plan, SlotsId, Stdlib, StrId, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuestionSite {
    Gate,
    Argument(usize),
    List,
    Key,
    PageKey,
    Continuation,
}

/// The plan expression whose evaluation refused settlement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadSite {
    Derive(exact_plan::DerivesId),
    Binding(exact_plan::BindingsId),
    Resource(usize),
    Region(u32),
}

// Instruction traps carry the failing program counter before any operands.
macro_rules! instruction_traps {
    ($( $(#[$doc:meta])* $name:ident $({ $field:ident: $ty:ty })?, )*) => {
        #[derive(Debug, Clone, PartialEq)]
        pub enum Trap {
            Question {
                site: QuestionSite,
                cause: Box<Trap>,
            },
            Reader {
                site: ReadSite,
                cause: Box<Trap>,
            },
            NonFiniteSourceArgument {
                /// The send instruction, absent for a resource question.
                pc: Option<usize>,
                argument: usize,
            },
            $( $(#[$doc])* $name { pc: usize, $($field: $ty,)? }, )*
            NoResult,
            /// A selected region's refusal key, followed by a sentence with the repair.
            Constraint(&'static str),
            /// The evaluator's reason for refusing a body on first entry to an arm.
            ArmBindings(String),
            /// The language whose message table failed on first lookup.
            InvalidCatalog(String),
            /// A row's initializer left its slot a value the slot does not hold: a number that
            /// is not finite when the value is otherwise of the slot's type, else another kind.
            SlotValue {
                slot: usize,
                typed: bool,
            },
            /// A marked action write site refused capture (e.g. draw mismatch, row/set shape, bound).
            MissingCapability {
                pc: usize,
                capability: &'static str,
            },
        }
    };
}

instruction_traps! {
    Malformed,
    StackUnderflow,
    UnwrapNone,
    TypeMismatch { op: Opcode },
    WriteNotDeclared { slot: u32 },
    BadParam { index: u16 },
    BadScope { depth: u16 },
    BadField { index: u16 },
    BadJump { target: u32 },
    StringTooLong,
    ValueTooLarge,
    ValueTooDeep,
    RangeCount { non_finite: bool },
    PathParameter,
    IterationLimit,
    Arity { expected: usize },
    CallDepth,
    CallLimit,
    /// A row key evaluated to a number that is not finite.
    NonFiniteKey,
}

impl Trap {
    /// An enclosing region preserves the inner binding or region that raised the trap.
    pub fn at(self, site: ReadSite) -> Self {
        match self {
            Self::Reader { .. } | Self::SlotValue { .. } => self,
            cause => Self::Reader {
                site,
                cause: Box::new(cause),
            },
        }
    }

    pub fn asking(self, site: QuestionSite) -> Self {
        Self::Question {
            site,
            cause: Box::new(self),
        }
    }

    fn bound(&self) -> &'static str {
        match self {
            Self::StringTooLong { .. } => ": past the 64 MiB a string may hold",
            Self::ValueTooLarge { .. } => ": past the 16,777,216 nodes or 64 MiB a value may hold",
            Self::ValueTooDeep { .. } => ": past 64 levels",
            Self::IterationLimit { .. } => ": past the 65,536 list steps one evaluation may take",
            Self::CallLimit { .. } => {
                ": past the 65,536 calls of derives and functions one evaluation may take"
            }
            Self::CallDepth { .. } => {
                ": past 64 levels of derive calls, or 97 levels of derive and function calls"
            }
            _ => "",
        }
    }

    /// The evaluation recorded in a failed request's public message.
    pub fn request_message(&self, plan: &Plan) -> String {
        match self {
            Self::Reader {
                site: ReadSite::Derive(id),
                cause,
            } => {
                format!(
                    "Trap({cause:?}) in derive {:?}{}",
                    plan.str(plan.derive(*id).name),
                    cause.bound()
                )
            }
            Self::Reader {
                site: ReadSite::Resource(index),
                cause,
            } => {
                let name = plan.str(plan.resources[*index].name);
                match &**cause {
                    Self::Question { site, cause } => {
                        let place = match site {
                            QuestionSite::Gate => "gate".into(),
                            QuestionSite::Argument(n) => format!("argument {}", n + 1),
                            QuestionSite::List => "each subject".into(),
                            QuestionSite::Key => "each key".into(),
                            QuestionSite::PageKey => "query identity".into(),
                            QuestionSite::Continuation => "next cursor".into(),
                        };
                        format!(
                            "Trap({cause:?}) in resource {name:?} {place}{}",
                            cause.bound()
                        )
                    }
                    Self::NonFiniteKey { .. } => format!("ResourceKey {{ resource: {name:?} }}"),
                    _ => self.message(plan),
                }
            }
            Self::Reader {
                site: ReadSite::Region(region),
                cause,
            } if matches!(**cause, Self::NonFiniteKey { .. }) => {
                format!("Instance(KeyKind {{ region: RegionsId({region}) }})")
            }
            _ => self.message(plan),
        }
    }

    pub fn constraint(&self) -> Option<&'static str> {
        match self {
            Self::ArmBindings(_) => Some("regions.arm-bindings"),
            Self::Constraint(message) => {
                Some(message.split_once(". ").map_or(*message, |(key, _)| key))
            }
            Self::Reader { cause, .. } | Self::Question { cause, .. } => cause.constraint(),
            _ => None,
        }
    }

    #[cfg(all(
        not(exact_core_no_std),
        any(not(exact_core_product), exact_core_dynamic)
    ))]
    pub fn report_unset_href(&self, plan: &Plan, field: exact_core::scene_delta::Field, node: u32) {
        use exact_core::scene_delta::{Field, StringProperty};
        if field == Field::String(StringProperty::Href) {
            let reason = self.message(plan);
            eprintln!("Unset href on node {node}: {reason}");
        }
    }

    /// Format a trap against the plan that supplied its expression and instruction offset.
    pub fn message(&self, plan: &Plan) -> String {
        match self {
            Self::Question { cause, .. } => cause.message(plan),
            Self::Constraint(message) => (*message).to_owned(),
            Self::InvalidCatalog(tag) => {
                format!("Invalid language table `{tag}`. Rebuild the plan.")
            }
            Self::ArmBindings(reason) => format!(
                "regions.arm-bindings. Rebuild the plan and its evaluator together ({reason})."
            ),
            Self::Reader { site, cause } => {
                let place = match *site {
                    ReadSite::Derive(id) => format!("derive `{}`", plan.str(plan.derive(id).name)),
                    ReadSite::Resource(i) => {
                        format!("resource `{}`", plan.str(plan.resources[i].name))
                    }
                    ReadSite::Binding(id) => format!("binding {}", id.0),
                    ReadSite::Region(i) => format!("region {i}"),
                };
                format!("{place} refused because {}", cause.message(plan))
            }
            Self::NonFiniteSourceArgument { pc, argument } => {
                let detail = format!(
                    "source argument {} contains a non-finite number",
                    argument + 1
                );
                match pc {
                    Some(pc) => format!("{detail} at byte {pc}"),
                    None => detail,
                }
            }
            Self::IterationLimit { .. } => format!("{self:?}{}", self.bound()),
            Self::RangeCount { pc, .. } => {
                format!("range requires a finite, nonnegative whole count at byte {pc}")
            }
            Self::NonFiniteKey { pc } => {
                format!("the row key contains a non-finite number at byte {pc}")
            }
            Self::PathParameter { pc } => {
                format!("invalid or reserved path at byte {pc}. {PATH_PARAMETER_ERROR}")
            }
            Self::SlotValue { slot, typed } => {
                let name = plan.str(plan.slots[*slot].name);
                let held = if *typed {
                    "a number that is not finite"
                } else {
                    "a value of the wrong type"
                };
                format!("slot `{name}` initialized with {held}")
            }
            Self::MissingCapability { pc, capability } => {
                format!("{capability} at byte {pc}")
            }
            e => format!("{e:?}"),
        }
    }

    /// A refusal under the reference's rules, which a text or test-id binding
    /// turns into an unset value instead of failing its turn.
    pub fn refused(&self) -> bool {
        matches!(
            self,
            Self::PathParameter { .. }
                | Self::StringTooLong { .. }
                | Self::ValueTooLarge { .. }
                | Self::ValueTooDeep { .. }
                | Self::RangeCount { .. }
                | Self::IterationLimit { .. }
        )
    }
}

pub use exact_core::vm::action::{held_bits, ValueError, ONE_NAN};

/// Values crossing a state or authored argument boundary must be finite.
/// A compiler capture keeps the expression's ordinary type.
pub fn check_value(
    p: &Plan,
    ty: exact_plan::TypesId,
    v: &Value,
    capture: bool,
) -> Result<(), ValueError> {
    if capture {
        return v.typed(p, ty).then_some(()).ok_or(ValueError::Type);
    }
    if !v.conforms(p, ty) {
        return Err(if v.typed(p, ty) {
            ValueError::NonFinite
        } else {
            ValueError::Type
        });
    }
    if v.text_len() > exact_plan::strings::MAX_STRING {
        return Err(ValueError::StringTooLong);
    }
    Ok(())
}

/// Resolve the lexical payload and cut from a frame's saved instance context.
#[macro_export]
macro_rules! context_reads {
    () => {
        fn cut(&self, region: Option<u32>) -> Option<u16> {
            self.context.cut(region)
        }
        fn bound(&self, depth: u16, pc: usize) -> Result<Value, Trap> {
            self.context
                .bound(depth)
                .cloned()
                .ok_or(Trap::BadScope { pc, depth })
        }
        fn item(&self, depth: u16, pc: usize) -> Result<Value, Trap> {
            self.context
                .item(depth)
                .map(|(v, _)| v.clone())
                .ok_or(Trap::BadScope { pc, depth })
        }
        fn index(&self, depth: u16, pc: usize) -> Result<Value, Trap> {
            self.context
                .item(depth)
                .map(|(_, i)| Value::Number(i as f64))
                .ok_or(Trap::BadScope { pc, depth })
        }
    };
}

/// Delegate selected Scope methods to a field. A key observer marks reads outside
/// its item before forwarding them. Omitted methods retain Scope's defaults.
#[macro_export]
macro_rules! forward_scope {
    ($field:tt $(, $observe:ident)?; $($name:ident),+ $(,)?) => {
        $crate::forward_scope!(@list ($field $(, $observe)?) $($name),+);
    };
    (@list $target:tt $($name:ident),+) => {
        $($crate::scope_method!($target $name);)+
    };
    (@call $this:ident ($field:tt $(, $observe:ident)?) $name:ident($($arg:ident),*)) => {{
        $($this.$observe();)?
        $this.$field.$name($($arg),*)
    }};
}

macro_rules! scope_methods {
    ($($name:ident(&$($mutable:ident)? $(, $arg:ident: $ty:ty)*) -> $result:ty;)+) => {
        #[doc(hidden)]
        #[macro_export]
        macro_rules! scope_method {
            $(($target:tt $name) => {
                fn $name(&$($mutable)? self, $($arg: $ty),*) -> $result {
                    $crate::forward_scope!(@call self $target $name($($arg),*))
                }
            };)+
        }
    };
}

scope_methods! {
    component_prop(&mut, plan: &exact_plan::Plan, derive: u32, pc: usize, depth: usize)
        -> Result<Option<Value>, Trap>;
    note_route_reset(&mut) -> ();
    geometry(&mut, op: exact_plan::Stdlib, args: &[Value], pc: usize) -> Result<Value, Trap>;
    command(&mut, name: exact_plan::StrId, args: Vec<Value>, pc: usize) -> Result<(), Trap>;
    routes(&) -> Option<&exact_core_eval::routes::Routes>;
    clock(&mut) -> Option<f64>;
    slot(&mut, id: exact_plan::SlotsId, pc: usize) -> Result<Value, Trap>;
    slot_changes(&) -> Option<exact_core_eval::SlotChanges<'_>>;
    derive(&mut, id: u32, pc: usize) -> Result<Value, Trap>;
    projected_derive(&mut, id: u32, field: u16, pc: usize) -> Result<Value, Trap>;
    projected_resource(&mut, id: u32, field: u16, pc: usize) -> Result<Value, Trap>;
    resource(&mut, id: u32, part: exact_core_eval::ResourcePart, pc: usize) -> Result<Value, Trap>;
    mutation(&mut, id: usize, failed: bool, pc: usize) -> Result<Value, Trap>;
    resource_failure(&mut, id: usize, pc: usize) -> Result<Value, Trap>;
    mutation_failure(&mut, id: usize, pc: usize) -> Result<Value, Trap>;
    executable(&, id: u32) -> Option<alloc::rc::Rc<[exact_core_eval::Step]>>;
    shareable(&) -> Option<&exact_core_eval::Shareable>;
    values(&mut, region: Option<u32>) -> Option<&mut exact_core_eval::Shared>;
    cut(&, region: Option<u32>) -> Option<u16>;
    param(&, index: u16, pc: usize) -> Result<Value, Trap>;
    index(&, depth: u16, pc: usize) -> Result<Value, Trap>;
    bound(&, depth: u16, pc: usize) -> Result<Value, Trap>;
    item(&, depth: u16, pc: usize) -> Result<Value, Trap>;
    refuse(&mut, intent: &str, message: &str) -> ();
    reads(&mut) -> Option<&mut alloc::collections::BTreeSet<usize>>;
    store(&mut, slot: exact_plan::SlotsId, value: Value, pc: usize) -> Result<(), Trap>;
    demand(&mut, resource: usize, demand: exact_core_eval::Demand, pc: usize) -> Result<(), Trap>;
    send(&mut, index: usize, source: exact_plan::StrId, args: Vec<Value>, pc: usize) -> Result<(), Trap>;
}

/// Marks the row of a function in the id that [`Scope::executable`] takes.
pub const FUNCTION: u32 = 1 << 31;

/// The code that [`Scope::executable`] answers for `id`.
pub fn executable_code(plan: &Plan, id: u32) -> Option<exact_plan::Code> {
    #[cfg(exact_functions)]
    if id & FUNCTION != 0 {
        return Some(plan.functions.get((id ^ FUNCTION) as usize)?.body);
    }
    Some(plan.derives.get(id as usize)?.body)
}

/// Committed sources and their settled changes, borrowed without subscribing.
pub type SlotChanges<'a> = (
    &'a [exact_core::demand::bindings::Source<Value>],
    &'a alloc::collections::BTreeMap<usize, Value>,
);

/// A body reads its caller's snapshot. Only an action has a write set.
pub trait Scope {
    /// If `derive` is a value-prop placeholder of the active compiled-once component frame,
    /// evaluate the caller's argument expression in the caller's lexical scope (`LLP 1243.002` D2).
    /// A scope can also answer another at-read derive whose value it can look up.
    /// `Ok(None)` leaves the derive's body to run.
    fn component_prop(
        &mut self,
        _plan: &Plan,
        _derive: u32,
        _pc: usize,
        _depth: usize,
    ) -> Result<Option<Value>, Trap> {
        Ok(None)
    }
    /// Whether [`Scope::component_prop`] can answer derives in a plan without components.
    fn indexes_derives(&self) -> bool {
        false
    }
    fn routes(&self) -> Option<&routes::Routes> {
        None
    }
    fn note_route_reset(&mut self) {}
    fn clock(&mut self) -> Option<f64> {
        None
    }
    fn geometry(
        &mut self,
        _op: exact_plan::Stdlib,
        _args: &[Value],
        pc: usize,
    ) -> Result<Value, Trap> {
        Err(Trap::MissingCapability {
            pc,
            capability: "geometry",
        })
    }
    /// Enter one visit before its gate and arguments run. A local edit can skip
    /// unchanged members. Only the selected visit reader admits this operation.
    fn enter_visit(&mut self, _entry: &Value) -> Result<bool, Trap> {
        Err(Trap::Malformed { pc: 0 })
    }
    fn slot(&mut self, slot: SlotsId, pc: usize) -> Result<Value, Trap>;
    fn slot_changes(&self) -> Option<SlotChanges<'_>> {
        None
    }
    fn derive(&mut self, _index: u32, pc: usize) -> Result<Value, Trap> {
        Err(Trap::Malformed { pc })
    }
    /// Read a settled record for an immediate field access. The field step still checks it.
    fn projected_derive(&mut self, id: u32, _field: u16, pc: usize) -> Result<Value, Trap> {
        self.derive(id, pc)
    }
    /// Read a resource record for an immediate field access.
    fn projected_resource(&mut self, id: u32, _field: u16, pc: usize) -> Result<Value, Trap> {
        self.resource(id, ResourcePart::Value, pc)
    }
    fn resource(&mut self, _index: u32, _part: ResourcePart, pc: usize) -> Result<Value, Trap> {
        Err(Trap::Malformed { pc })
    }
    /// The lowered body of a derive, or of a function when `id` has [`FUNCTION`] set. The
    /// scope that owns the plan's derives holds both. [`executable_code`] finds the code.
    fn executable(&self, id: u32) -> Option<alloc::rc::Rc<[Step]>>;
    /// Which expressions this session can share.
    #[cfg(exact_shared_derives)]
    fn shareable(&self) -> Option<&Shareable> {
        None
    }
    /// The values held in the frame of `region`, or at the root for derives that read no frame.
    #[cfg(exact_shared_derives)]
    fn values(&mut self, _region: Option<u32>) -> Option<&mut Shared> {
        None
    }
    /// The frame depth a region's owner sits at; `None` region names the root.
    fn cut(&self, region: Option<u32>) -> Option<u16>;
    fn param(&self, index: u16, pc: usize) -> Result<Value, Trap> {
        Err(Trap::BadParam { pc, index })
    }
    fn index(&self, depth: u16, pc: usize) -> Result<Value, Trap> {
        Err(Trap::BadScope { pc, depth })
    }
    fn bound(&self, depth: u16, pc: usize) -> Result<Value, Trap> {
        Err(Trap::BadScope { pc, depth })
    }
    fn item(&self, depth: u16, pc: usize) -> Result<Value, Trap> {
        Err(Trap::BadScope { pc, depth })
    }
    fn store(&mut self, slot: SlotsId, _: Value, pc: usize) -> Result<(), Trap> {
        Err(Trap::WriteNotDeclared { pc, slot: slot.0 })
    }
    fn demand(&mut self, _resource: usize, _demand: Demand, pc: usize) -> Result<(), Trap> {
        Err(Trap::Malformed { pc })
    }
    fn mutation(&mut self, _index: usize, _failed: bool, pc: usize) -> Result<Value, Trap> {
        Err(Trap::Malformed { pc })
    }
    fn resource_failure(&mut self, _index: usize, pc: usize) -> Result<Value, Trap> {
        Err(Trap::Malformed { pc })
    }
    fn mutation_failure(&mut self, _index: usize, pc: usize) -> Result<Value, Trap> {
        Err(Trap::Malformed { pc })
    }
    fn send(
        &mut self,
        _index: usize,
        _source: StrId,
        _args: Vec<Value>,
        pc: usize,
    ) -> Result<(), Trap> {
        Err(Trap::Malformed { pc })
    }
    /// The local key of the send that follows.
    #[cfg(exact_send_keys)]
    fn send_key(&mut self, _key: Value, pc: usize) -> Result<(), Trap> {
        Err(Trap::Malformed { pc })
    }
    fn command(&mut self, _name: StrId, _args: Vec<Value>, pc: usize) -> Result<(), Trap> {
        Err(Trap::Malformed { pc })
    }
    /// Only an action scope can run another action in the same turn (LLP 1243.002).
    fn call_action_prop(
        &mut self,
        _prop: ActionsId,
        _args: Vec<Value>,
        pc: usize,
    ) -> Result<(), Trap> {
        Err(Trap::Malformed { pc })
    }
    /// Journal a refused intent; the caller keeps it only when its turn commits.
    fn refuse(&mut self, _intent: &str, _message: &str) {}
    /// Whole renders may isolate each static site's reads from its siblings.
    fn siblings(
        &mut self,
    ) -> Option<(
        &mut exact_core::keyed::tree::Siblings<Value>,
        &mut alloc::collections::BTreeSet<usize>,
    )> {
        None
    }
    /// The cells this scope's reads are recorded in, for a scope that records them; a
    /// nested scope answers with its outer scope's.
    fn reads(&mut self) -> Option<&mut alloc::collections::BTreeSet<usize>> {
        None
    }
}

/// Demand is collected for one turn. The resource decides which requests
/// are eligible after its query inputs have settled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Demand {
    Observe,
    More,
    Retry,
    MoreOrRetry,
    /// Ask again for this live member, even if its list position changes in the turn.
    Member(usize),
    Refresh,
    /// Forget every answer, show the first value and ask again. The answers can be the last person's.
    Restart,
}

impl Demand {
    pub fn merge(self, other: Self) -> Self {
        match (self, other) {
            (Self::Restart, _) | (_, Self::Restart) => Self::Restart,
            (Self::Refresh, _) | (_, Self::Refresh) => Self::Refresh,
            (Self::Observe, d) | (d, Self::Observe) => d,
            (a, b) if a == b => a,
            // A row or visit asks for one member. A wider demand covers the family.
            (Self::Member(_), _) | (_, Self::Member(_)) => Self::Refresh,
            _ => Self::MoreOrRetry,
        }
    }
}

macro_rules! resource_parts {
    ($($part:ident => $op:ident,)+) => {
        #[derive(Clone, Copy)]
        pub enum ResourcePart {
            $($part,)+
        }

        impl ResourcePart {
            pub fn opcode(self) -> Opcode {
                match self {
                    $(Self::$part => Opcode::$op,)+
                }
            }

            pub fn from_opcode(op: Opcode) -> Option<Self> {
                match op {
                    $(Opcode::$op => Some(Self::$part),)+
                    _ => None,
                }
            }
        }
    };
}

resource_parts! {
    Value => LoadResource,
    Pending => PendingResource,
    Failed => FailedResource,
    Current => CurrentResource,
    HasMore => HasMoreResource,
    Capped => CappedResource,
    PendingMore => PendingMoreResource,
    FailedMore => FailedMoreResource,
    FailureMore => FailureMoreResource,
}

/// FailureResource reads through Scope::resource_failure, separately from the part cells.
pub fn reads_resource(op: Opcode) -> bool {
    op == Opcode::FailureResource || ResourcePart::from_opcode(op).is_some()
}

#[derive(Clone)]
pub struct Step {
    pub run: fn(&mut Frame<'_>, &Step) -> Result<(), Trap>,
    pub pc: usize,
    pub operand: u64,
}
impl Step {
    fn mismatch(&self, op: Opcode) -> Trap {
        Trap::TypeMismatch { pc: self.pc, op }
    }

    /// Replace the load in a direct page or projected-list length read. Leave the
    /// call in place for branches that reach it with another list.
    pub fn projected_length(&mut self, slot: SlotsId, index: u32) {
        fn read(f: &mut Frame<'_>, s: &Step) -> Result<(), Trap> {
            let slot = SlotsId((s.operand >> 32) as u32);
            let Value::List(lengths) = f.scope.slot(slot, s.pc)? else {
                return Err(Trap::Malformed { pc: s.pc });
            };
            let n = if lengths.is_empty() {
                0.
            } else {
                lengths
                    .get(s.operand as u32 as usize)
                    .and_then(Value::as_number)
                    .ok_or(Trap::Malformed { pc: s.pc })?
            };
            f.stack.push(Value::Number(n));
            f.next += 1;
            Ok(())
        }
        self.operand = (u64::from(slot.0) << 32) | u64::from(index);
        self.run = read;
    }
}

#[derive(Default)]
struct Evaluation {
    callbacks: Vec<callback::Callback>,
    fuel: Fuel,
}

pub struct Frame<'a> {
    steps: &'a [Step],
    pub plan: &'a Plan,
    pub scope: &'a mut dyn Scope,
    stack: &'a mut Vec<Value>,
    locals: &'a mut Vec<Value>,
    callbacks: &'a mut Vec<callback::Callback>,
    fuel: &'a mut Fuel,
    next: usize,
    callback_end: usize,
    stack_base: usize,
    locals_base: usize,
    callback_base: usize,
    depth: usize,
    cut: u16,
    done: bool,
}
impl<'a> Frame<'a> {
    #[inline]
    fn new(
        steps: &'a [Step],
        plan: &'a Plan,
        scope: &'a mut dyn Scope,
        scratch: &'a mut Scratch,
        eval: &'a mut Evaluation,
    ) -> Self {
        Self {
            steps,
            plan,
            scope,
            stack: &mut scratch.stack,
            locals: &mut scratch.locals,
            callbacks: &mut eval.callbacks,
            fuel: &mut eval.fuel,
            next: 0,
            callback_end: usize::MAX,
            stack_base: 0,
            locals_base: 0,
            callback_base: 0,
            depth: 0,
            cut: 0,
            done: false,
        }
    }
    fn wire(&self, index: usize) -> u32 {
        self.steps.get(index).map_or_else(
            || self.steps.last().map_or(0, |s| s.pc as u32 + 1),
            |s| s.pc as u32,
        )
    }
    // An eager Trap can run its recursive drop code on every successful operand read.
    /// A table operand of a plan that may not be the one the body came from.
    #[inline]
    fn index(&self, s: &Step, len: usize) -> Result<u32, Trap> {
        (s.operand < len as u64)
            .then_some(s.operand as u32)
            .ok_or_else(|| Trap::Malformed { pc: s.pc })
    }
    #[inline]
    fn arguments(&self, count: usize) -> Option<usize> {
        self.stack
            .len()
            .checked_sub(count)
            .filter(|&at| at >= self.stack_base)
    }
    /// Send, command and action prop instructions store the arity in the low 16 bits.
    fn intent_args(&mut self, s: &Step) -> Result<Vec<Value>, Trap> {
        if self.depth != 0 {
            return Err(Trap::Malformed { pc: s.pc });
        }
        let start = self
            .arguments(s.operand as u16 as usize)
            .ok_or(Trap::StackUnderflow { pc: s.pc })?;
        Ok(self.stack.split_off(start))
    }
    #[inline]
    fn pop(&mut self, pc: usize) -> Result<Value, Trap> {
        if self.stack.len() == self.stack_base {
            return Err(Trap::StackUnderflow { pc });
        }
        self.stack.pop().ok_or_else(|| Trap::StackUnderflow { pc })
    }
    #[inline]
    fn top_mut(&mut self, pc: usize) -> Result<&mut Value, Trap> {
        self.stack[self.stack_base..]
            .last_mut()
            .ok_or_else(|| Trap::StackUnderflow { pc })
    }
    fn active_callback(&self) -> Option<&callback::Callback> {
        self.callbacks[self.callback_base..].last()
    }
}

/// Temporary storage for a group of independent bindings. Share only
/// stack capacity and one immutable collection's size after a successful
/// return. Each binding starts with fresh budgets and reads.
#[derive(Default)]
pub struct Scratch {
    sizes: bounds::Sizes,
    stack: Vec<Value>,
    locals: Vec<Value>,
}

impl Scratch {
    pub fn run(
        &mut self,
        steps: &[Step],
        plan: &Plan,
        scope: &mut dyn Scope,
    ) -> Result<Value, Trap> {
        self.evaluate::<false>(steps, plan, scope)
    }

    /// A computed region subject, normalized before retention (LLP 1190 C10).
    pub fn run_retained(
        &mut self,
        steps: &[Step],
        plan: &Plan,
        scope: &mut dyn Scope,
    ) -> Result<Value, Trap> {
        self.evaluate::<true>(steps, plan, scope)
    }

    fn evaluate<const RETAIN: bool>(
        &mut self,
        steps: &[Step],
        plan: &Plan,
        scope: &mut dyn Scope,
    ) -> Result<Value, Trap> {
        let mut eval = Evaluation::default();
        eval.fuel.sizes = core::mem::take(&mut self.sizes);
        let result = execute(&mut Frame::new(steps, plan, scope, self, &mut eval));
        self.stack.clear();
        self.locals.clear();
        let mut value = result?;
        let sizes = eval.fuel.sizes;
        if RETAIN {
            value = normalize(value, sizes.clean());
        }
        if !sizes.provisional {
            self.sizes = sizes;
        }
        Ok(value)
    }
}

pub fn run(steps: &[Step], plan: &Plan, scope: &mut dyn Scope) -> Result<Value, Trap> {
    run_at_depth(steps, plan, scope, 0)
}

/// Maximum number of nested derive and component argument evaluations.
pub const MAX_CALL_DEPTH: usize = 64;
/// List steps, and calls of derives and functions, one evaluation may take.
const MAX_LISTS: usize = exact_plan::bytecode::MAX_LIST_STEPS as usize;
const MAX_CALLS: usize = 65_536;

/// Evaluate an argument at its caller's depth plus one.
pub fn run_at_depth(
    steps: &[Step],
    plan: &Plan,
    scope: &mut dyn Scope,
    depth: usize,
) -> Result<Value, Trap> {
    let mut scratch = Scratch {
        sizes: bounds::Sizes::default(),
        stack: Vec::with_capacity(steps.len().min(16)),
        locals: Vec::new(),
    };
    let mut eval = Evaluation::default();
    let mut f = Frame::new(steps, plan, scope, &mut scratch, &mut eval);
    f.depth = depth;
    execute(&mut f)
}

/// Evaluate an expression unit with pre-populated outer locals (used for marked write arguments).
pub fn run_with_locals(
    steps: &[Step],
    plan: &Plan,
    scope: &mut dyn Scope,
    locals: &[Value],
) -> Result<Value, Trap> {
    let mut scratch = Scratch {
        sizes: bounds::Sizes::default(),
        stack: Vec::new(),
        locals: locals.to_vec(),
    };
    let mut eval = Evaluation::default();
    execute(&mut Frame::new(steps, plan, scope, &mut scratch, &mut eval))
}

/// Run `steps` while observing marked bytecode offsets (`markers`, ascending) in the outer frame.
/// When a marker binds a local (`code[pc + 1] == BindLocal`), `at` returns the bound key which
/// is pushed in place of the marker's `None` step.
pub fn run_marked<F>(
    steps: &[Step],
    code: &[u8],
    plan: &Plan,
    scope: &mut dyn Scope,
    markers: &[u32],
    mut at: F,
) -> Result<Value, Trap>
where
    F: FnMut(usize, &mut dyn Scope, &[Value], bool) -> Result<Option<Value>, Trap>,
{
    let (mut scratch, mut eval) = <(Scratch, Evaluation)>::default();
    let mut f = Frame::new(steps, plan, scope, &mut scratch, &mut eval);
    execute_with(&mut f, |f, step| {
        if f.callbacks.is_empty() {
            if let Ok(index) = markers.binary_search(&(step.pc as u32)) {
                let binds_id = code.get(step.pc + 1) == Some(&(Opcode::BindLocal as u8));
                let made = at(index, f.scope, f.locals, binds_id)?;
                if binds_id {
                    let key = made.ok_or(Trap::Malformed { pc: step.pc })?;
                    f.stack.push(key);
                    return Ok(());
                }
            }
        }
        (step.run)(f, step)
    })
}

#[derive(Default)]
struct Fuel {
    sizes: bounds::Sizes,
    lists: usize,
    calls: usize,
    /// The deepest call since the innermost shared body began.
    #[cfg(exact_shared_derives)]
    deepest: usize,
    #[cfg(exact_shared_derives)]
    inputs: Option<Vec<shared::Input>>,
}

#[inline(never)]
fn resume_callback(f: &mut Frame<'_>) -> Result<(), Trap> {
    let c = f.active_callback().ok_or(Trap::NoResult)?;
    (c.resume)(f, f.wire(c.end) as usize)
}

fn execute(f: &mut Frame<'_>) -> Result<Value, Trap> {
    execute_with(f, |f, step| (step.run)(f, step))
}

fn execute_with(
    f: &mut Frame<'_>,
    mut dispatch: impl FnMut(&mut Frame<'_>, &Step) -> Result<(), Trap>,
) -> Result<Value, Trap> {
    let steps = f.steps;
    loop {
        if f.next == f.callback_end {
            resume_callback(f)?;
            continue;
        }
        let Some(step) = steps.get(f.next) else {
            return if f.done {
                Ok(f.pop(0).unwrap_or(Value::Unit))
            } else {
                Err(Trap::NoResult)
            };
        };
        f.next += 1;
        dispatch(f, step)?;
    }
}

pub mod op {
    #[cfg(exact_send_keys)]
    pub use super::keys::{pending_key, send_key};
    use super::*;
    pub use crate::callback::{bind, drop_local, filter, local, map, membership_count};
    pub use crate::expressions::equal;
    pub use crate::expressions::*;
    #[cfg(exact_count_scalars)]
    pub use crate::strings::count_scalars;
    pub fn number(f: &mut Frame<'_>, s: &Step) -> Result<(), Trap> {
        f.stack.push(Value::Number(f64::from_bits(s.operand)));
        Ok(())
    }
    pub fn string(f: &mut Frame<'_>, s: &Step) -> Result<(), Trap> {
        let text = f.plan.strings.get(s.operand as usize);
        f.stack.push(Value::str(
            text.ok_or_else(|| Trap::Malformed { pc: s.pc })?,
        ));
        Ok(())
    }
    pub fn load_slot(f: &mut Frame<'_>, s: &Step) -> Result<(), Trap> {
        let slot = f.index(s, f.plan.slots.len())?;
        if f.depth != 0 {
            if let Some(owner) = f.plan.slot(SlotsId(slot)).owner {
                #[cfg(exact_shared_derives)]
                f.fuel.record(shared::Input::Slot(SlotsId(slot)));
                let region = f.plan.arm(owner).region.0;
                if !f.scope.cut(Some(region)).is_some_and(|cut| cut >= f.cut) {
                    return Err(Trap::BadScope { pc: s.pc, depth: 0 });
                }
            }
        }
        f.stack.push(f.scope.slot(SlotsId(slot), s.pc)?);
        Ok(())
    }
    /// The step for a plan in which no derive [`shares`](super::shares) its value.
    pub fn load_derive(f: &mut Frame<'_>, s: &Step) -> Result<(), Trap> {
        load::<false>(f, s)
    }
    pub fn load_shared_derive(f: &mut Frame<'_>, s: &Step) -> Result<(), Trap> {
        load::<true>(f, s)
    }
    fn load<const SHARE: bool>(f: &mut Frame<'_>, s: &Step) -> Result<(), Trap> {
        let derive = s.operand as u32;
        if derive as usize >= f.plan.derives.len() {
            return Err(Trap::Malformed { pc: s.pc });
        }
        let value = derive_value::<SHARE>(f, derive, s.operand >> 32, s.pc)?;
        f.stack.push(value);
        Ok(())
    }

    /// A standalone load shares the bytecode evaluator's lexical cut and call limits.
    pub fn direct_derive(
        plan: &Plan,
        scope: &mut dyn Scope,
        id: u32,
        depth: usize,
    ) -> Result<Value, Trap> {
        let (mut scratch, mut eval) = <(Scratch, Evaluation)>::default();
        if id as usize >= plan.derives.len() {
            return Err(Trap::Malformed { pc: 0 });
        }
        let mut frame = Frame::new(&[], plan, scope, &mut scratch, &mut eval);
        frame.depth = depth;
        derive_value::<false>(&mut frame, id, 0, 0)
    }

    fn derive_value<const SHARE: bool>(
        f: &mut Frame<'_>,
        derive: u32,
        field: u64,
        pc: usize,
    ) -> Result<Value, Trap> {
        if let Some(row) = f.plan.unsettled_body(derive) {
            // Only a component has props. A scope with an index can answer other derives.
            if !f.plan.component_defs.is_empty() || f.scope.indexes_derives() {
                if let Some(prop_val) = f.scope.component_prop(f.plan, derive, pc, f.depth)? {
                    #[cfg(exact_shared_derives)]
                    f.fuel.record(shared::Input::Prop(derive));
                    return Ok(prop_val);
                }
            }
            let region = row.owner.map(|id| f.plan.arm(id).region.0);
            let cut = f
                .scope
                .cut(region)
                .filter(|cut| *cut >= f.cut)
                .ok_or_else(|| Trap::BadScope { pc, depth: 0 })?;
            #[cfg(exact_shared_derives)]
            if SHARE {
                return shared::read(f, derive, region, cut, |f| derive_body(f, derive, cut, pc));
            }
            derive_body(f, derive, cut, pc)
        } else if field != 0 && f.next < f.callback_end {
            f.scope.projected_derive(derive, (field - 1) as u16, pc)
        } else {
            f.scope.derive(derive, pc)
        }
    }
    fn derive_body(f: &mut Frame<'_>, derive: u32, cut: u16, pc: usize) -> Result<Value, Trap> {
        let body = call_body(f, derive, super::MAX_CALL_DEPTH, pc)?;
        let locals = f.locals.len();
        enter(f, &body, locals, cut)
    }
    /// Count one call and find its body, for a caller above depth `deepest`.
    fn call_body(
        f: &mut Frame<'_>,
        id: u32,
        deepest: usize,
        pc: usize,
    ) -> Result<alloc::rc::Rc<[Step]>, Trap> {
        if f.depth >= deepest {
            return Err(Trap::CallDepth { pc });
        }
        f.fuel.calls += 1;
        if f.fuel.calls > MAX_CALLS {
            return Err(Trap::CallLimit { pc });
        }
        #[cfg(exact_shared_derives)]
        {
            f.fuel.deepest = f.fuel.deepest.max(f.depth + 1);
        }
        f.scope.executable(id).ok_or(Trap::Malformed { pc })
    }
    /// Run a body one call deeper, with the caller's locals from `locals_base` on as its own.
    fn enter(
        f: &mut Frame<'_>,
        steps: &[Step],
        locals_base: usize,
        cut: u16,
    ) -> Result<Value, Trap> {
        // A body starts above the caller's values and suspended callbacks.
        // Whoever began the evaluation clears the storage, after a trap too.
        let mut child = Frame {
            stack_base: f.stack.len(),
            locals_base,
            callback_base: f.callbacks.len(),
            stack: f.stack,
            locals: f.locals,
            callbacks: f.callbacks,
            steps,
            plan: f.plan,
            scope: f.scope,
            fuel: f.fuel,
            next: 0,
            done: false,
            callback_end: usize::MAX,
            depth: f.depth + 1,
            cut,
        };
        let result = execute(&mut child)?;
        child.stack.truncate(child.stack_base);
        child.locals.truncate(child.locals_base);
        Ok(result)
    }
    // Keep one independently linkable step for each part a product reads or requests.
    macro_rules! data_steps {
        ($($name:ident => $operation:ident($arg:expr)),+ $(,)?) => {
            $(
                pub fn $name(f: &mut Frame<'_>, s: &Step) -> Result<(), Trap> {
                    $operation(f, s, $arg)
                }
            )+
        };
    }
    data_steps! {
        pending_resource => resource(ResourcePart::Pending),
        failed_resource => resource(ResourcePart::Failed),
        current_resource => resource(ResourcePart::Current),
        has_more_resource => resource(ResourcePart::HasMore),
        capped_resource => resource(ResourcePart::Capped),
        pending_more_resource => resource(ResourcePart::PendingMore),
        failed_more_resource => resource(ResourcePart::FailedMore),
        failure_more_resource => resource(ResourcePart::FailureMore),
        refresh => demand(Demand::Refresh),
        more => demand(Demand::More),
        retry => demand(Demand::Retry),
        pending_mutation => mutation(false),
        failed_mutation => mutation(true),
    }

    /// A general body runs on its own steps, with the arguments as its first locals. For an
    /// arithmetic one, keep the arguments below a private stack floor. Arithmetic uses the caller's
    /// existing storage and handlers without entering a derive or a callback.
    #[cfg(exact_functions)]
    pub fn call_fn(f: &mut Frame<'_>, s: &Step) -> Result<(), Trap> {
        let id = f.index(s, f.plan.functions.len())?;
        let row = &f.plan.functions[id as usize];
        let malformed = || Trap::Malformed { pc: s.pc };
        let at = f.arguments(usize::from(row.arity)).ok_or_else(malformed)?;
        if row.form() != exact_plan::FunctionForm::Arithmetic {
            // A function reads no derive, so its calls stack on the deepest derive.
            let deepest = super::MAX_CALL_DEPTH + exact_plan::MAX_FUNCTION_DEPTH;
            let body = call_body(f, FUNCTION | id, deepest, s.pc)?;
            let locals = f.locals.len();
            f.locals.extend(f.stack.drain(at..));
            let result = enter(f, &body, locals, f.cut)?;
            // Admission took the kind from the row.
            if !matches!(
                (row.form(), &result),
                (exact_plan::FunctionForm::Number, Value::Number(_))
                    | (exact_plan::FunctionForm::Bool, Value::Bool(_))
            ) {
                return Err(s.mismatch(Opcode::CallFn));
            }
            f.stack.push(result);
            return Ok(());
        }
        if !f.stack[at..].iter().all(|v| matches!(v, Value::Number(_))) {
            return Err(s.mismatch(Opcode::CallFn));
        }
        let base = f.stack_base;
        f.stack_base = f.stack.len();
        let body = f.plan.code_at(row.body);
        for ins in exact_plan::bytecode::instructions(&body) {
            let ins = ins.map_err(|_| malformed())?;
            match ins.op {
                Opcode::Number => f.stack.push(Value::Number(ins.number)),
                Opcode::LoadLocal => {
                    let arg = f.stack[at..f.stack_base]
                        .get(ins.args[0] as usize)
                        .ok_or_else(malformed)?;
                    f.stack.push(arg.clone());
                }
                Opcode::Neg => neg(f, s)?,
                Opcode::Add => add(f, s)?,
                Opcode::Sub => sub(f, s)?,
                Opcode::Mul => mul(f, s)?,
                Opcode::Div => div(f, s)?,
                Opcode::Rem => rem(f, s)?,
                Opcode::Return if f.stack.len() == f.stack_base + 1 => {
                    let result = f.pop(s.pc)?;
                    f.stack_base = base;
                    f.stack.truncate(at);
                    f.stack.push(result);
                    return Ok(());
                }
                _ => return Err(malformed()),
            }
        }
        Err(malformed())
    }
    pub fn load_resource(f: &mut Frame<'_>, s: &Step) -> Result<(), Trap> {
        let id = s.operand as u32;
        if id as usize >= f.plan.resources.len() {
            return Err(Trap::Malformed { pc: s.pc });
        }
        // A callback returns its last value before the enclosing expression resumes.
        let field = s.operand >> 32;
        let value = if field != 0 && f.next < f.callback_end {
            f.scope.projected_resource(id, (field - 1) as u16, s.pc)?
        } else {
            f.scope.resource(id, ResourcePart::Value, s.pc)?
        };
        f.stack.push(value);
        Ok(())
    }

    fn resource(f: &mut Frame<'_>, s: &Step, part: ResourcePart) -> Result<(), Trap> {
        let index = f.index(s, f.plan.resources.len())?;
        f.stack.push(f.scope.resource(index, part, s.pc)?);
        Ok(())
    }
    pub fn failure_resource(f: &mut Frame<'_>, s: &Step) -> Result<(), Trap> {
        let index = f.index(s, f.plan.resources.len())?;
        f.stack
            .push(f.scope.resource_failure(index as usize, s.pc)?);
        Ok(())
    }
    fn demand(f: &mut Frame<'_>, s: &Step, demand: Demand) -> Result<(), Trap> {
        let index = f.index(s, f.plan.resources.len())?;
        if f.depth != 0 {
            return Err(Trap::Malformed { pc: s.pc });
        }
        f.scope.demand(index as usize, demand, s.pc)
    }
    pub fn failure_mutation(f: &mut Frame<'_>, s: &Step) -> Result<(), Trap> {
        let index = f.index(s, f.plan.mutations.len())? as usize;
        f.stack.push(f.scope.mutation_failure(index, s.pc)?);
        Ok(())
    }
    fn mutation(f: &mut Frame<'_>, s: &Step, failed: bool) -> Result<(), Trap> {
        let index = f.index(s, f.plan.mutations.len())? as usize;
        let value = f.scope.mutation(index, failed, s.pc)?;
        #[cfg(exact_send_keys)]
        let value = match value {
            Value::List(keys) => Value::Bool(!keys.is_empty()),
            flag => flag,
        };
        f.stack.push(value);
        Ok(())
    }
    pub fn send(f: &mut Frame<'_>, s: &Step) -> Result<(), Trap> {
        let index = (s.operand >> 40) as usize;
        let source = StrId(((s.operand >> 16) & 0xff_ffff) as u32);
        if index >= f.plan.mutations.len() || source.0 as usize >= f.plan.strings.len() {
            return Err(Trap::Malformed { pc: s.pc });
        }
        let args = f.intent_args(s)?;
        f.scope.send(index, source, args, s.pc)
    }
    pub fn command(f: &mut Frame<'_>, s: &Step) -> Result<(), Trap> {
        let name = StrId((s.operand >> 16) as u32);
        if name.0 as usize >= f.plan.strings.len() {
            return Err(Trap::Malformed { pc: s.pc });
        }
        let args = f.intent_args(s)?;
        f.scope.command(name, args, s.pc)
    }
    pub fn call_action_prop(f: &mut Frame<'_>, s: &Step) -> Result<(), Trap> {
        let prop = ActionsId((s.operand >> 16) as u32);
        if (prop.0 as usize) >= f.plan.actions.len() {
            return Err(Trap::Malformed { pc: s.pc });
        }
        let args = f.intent_args(s)?;
        f.scope.call_action_prop(prop, args, s.pc)
    }
    pub fn store_slot(f: &mut Frame<'_>, s: &Step) -> Result<(), Trap> {
        let slot = f.index(s, f.plan.slots.len())?;
        if f.depth != 0 {
            return Err(Trap::WriteNotDeclared { pc: s.pc, slot });
        }
        let value = f.pop(s.pc)?;
        f.scope.store(SlotsId(slot), value, s.pc)
    }
    pub fn native_props(f: &mut Frame<'_>, s: &Step) -> Result<(), Trap> {
        let count = (s.operand as usize)
            .checked_mul(2)
            .ok_or(Trap::StackUnderflow { pc: s.pc })?;
        let start = f
            .arguments(count)
            .ok_or(Trap::StackUnderflow { pc: s.pc })?;
        let json = native_props::serialize(&f.stack[start..]).ok_or(Trap::TypeMismatch {
            pc: s.pc,
            op: Opcode::NativeProps,
        })?;
        if json.len() > exact_plan::strings::MAX_STRING {
            return Err(Trap::StringTooLong { pc: s.pc });
        }
        f.stack.truncate(start);
        f.stack.push(Value::str(&json));
        Ok(())
    }
    pub fn finish(f: &mut Frame<'_>, s: &Step) -> Result<(), Trap> {
        if f.callbacks.len() != f.callback_base {
            return Err(Trap::Malformed { pc: s.pc });
        }
        f.done = true;
        f.next = f.steps.len();
        Ok(())
    }
}

type Handler = fn(&mut Frame<'_>, &Step) -> Result<(), Trap>;
/// The compiler's selection table. The runtime receives only the selected steps.
macro_rules! handlers {
    (local $local:tt reads $reads:tt other { $($other:tt)* } #[cfg($reader:ident)] { $($ops:tt)* }) => {
        #[cfg($reader)]
        handlers!(local $local reads $reads other { $($other)* $($ops)* });
        #[cfg(not($reader))]
        handlers!(local $local reads $reads other { $($other)* });
    };
    (local { $($locals:tt)* } #[cfg($reader:ident)] $arity:expr => { $($ops:tt)* } $($rest:tt)*) => {
        #[cfg($reader)]
        handlers!(local { $($locals)* $arity => { $($ops)* } } $($rest)*);
        #[cfg(not($reader))]
        handlers!(local { $($locals)* } $($rest)*);
    };
    (
        local { $($arity:expr => { $($local:ident => $step:ident,)+ })+ }
        reads { $($read:ident => $load:ident,)+ }
        other { $($other:ident => $run:ident,)+ }
    ) => {
        /// Straight-line operations on constants, locals and stack values shared by
        /// conditional guards and region keys. Keys also admit Unit and Return.
        #[inline]
        pub fn local_expression(op: Opcode) -> bool {
            matches!(op, $($(Opcode::$local)|+)|+)
        }

        /// Fixed stack inputs for a step that leaves one value. The caller handles
        /// variable arity, control flow, local bindings and writes.
        pub fn fixed_inputs(op: Opcode) -> Option<usize> {
            match op {
                $($(Opcode::$local)|+ => $arity,)+
                $(Opcode::$read)|+ => Some(0),
                Opcode::Call | $(Opcode::$other)|+ => None,
            }
        }
        handlers!($($($local => $step,)+)+ $($read => $load,)+ $($other => $run,)+);
    };
    ($($op:ident => $run:ident),+ $(,)?) => {
        fn select(op: Opcode) -> Option<(Handler, &'static str)> {
            match op { $(Opcode::$op => Some((op::$run, concat!("op::", stringify!($run)))),)+ _ => None }
        }
        pub fn supported_opcode(op:Opcode)->bool{matches!(op,Opcode::Call|$(Opcode::$op)|+)}
        pub fn handler(op: Opcode) -> Option<Handler> {
            select(op).map(|(run, _)| run)
        }
        #[inline(never)]
        pub fn supports(name: &str) -> bool {
            matches!(name, "Call" | $(stringify!($op))|+)
        }
    };
}
handlers! {
    local {
        Some(0) => {
            Number => number, Str => string, Bool => boolean, None => none, LoadLocal => local,
        }
        Some(1) => {
            Field => field, Neg => neg, Not => not, Unwrap => unwrap, Some => some,
        }
        Some(2) => {
            Add => add, Sub => sub, Mul => mul, Div => div, Rem => rem,
            Concat => concat, Eq => equal, Ne => equal,
            Lt => less, Le => at_most, Gt => greater, Ge => at_least,
        }
        None => {
            Pop => pop, BindLocal => bind, DropLocal => drop_local,
            Record => record, List => list,
        }
    }
    #[cfg(exact_count_scalars)] Some(1) => {
        CountScalars => count_scalars,
    }
    #[cfg(exact_functions)] None => {
        CallFn => call_fn,
    }
    reads {
        Unit => unit, LoadSlot => load_slot, LoadDerive => load_shared_derive,
        LoadItem => item, LoadBound => bound, LoadIndex => index, LoadParam => param,
        LoadResource => load_resource, PendingResource => pending_resource,
        FailedResource => failed_resource, FailureResource => failure_resource,
        CurrentResource => current_resource, HasMoreResource => has_more_resource,
        CappedResource => capped_resource,
        PendingMoreResource => pending_more_resource,
        FailedMoreResource => failed_more_resource,
        FailureMoreResource => failure_more_resource,
        PendingMutation => pending_mutation, FailedMutation => failed_mutation,
        FailureMutation => failure_mutation,
    }
    other {
        StoreSlot => store_slot, Return => finish,
        Refresh => refresh, MoreResource => more, RetryResource => retry,
        Command => command, Send => send, CallActionProp => call_action_prop,
        Jump => jump, JumpIfFalse => conditional, JumpIfNone => if_none,
        Map => map, Filter => filter, NativeProps => native_props,
    }
    #[cfg(exact_send_keys)] {
        SendKey => send_key, PendingKey => pending_key,
    }
}
