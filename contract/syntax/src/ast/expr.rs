//! Expressions.

use super::{EnumMatchArm, IdCarrier, OutcomeSubject, OutcomeVariant, TypeExpr};
use crate::Span;
use std::num::NonZeroU32;

/// A binary operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    /// `+`
    Add,
    /// `-`
    Sub,
    /// `*`
    Mul,
    /// `/`
    Div,
    /// `%`
    Rem,
    /// `==`
    Eq,
    /// `!=`
    Ne,
    /// `<`
    Lt,
    /// `<=`
    Le,
    /// `>`
    Gt,
    /// `>=`
    Ge,
    /// `and` / `&&`
    And,
    /// `or` / `||`
    Or,
}

/// A unary operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    /// `-`
    Neg,
    /// `not` / `!`
    Not,
}

/// An expression.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    /// A number literal.
    Number(f64, Span),
    /// A string literal.
    Str(String, Span),
    /// A template string: literal and expression parts in order.
    Template(Vec<TemplatePart>, Span),
    /// `true` / `false`.
    Bool(bool, Span),
    /// `none`.
    None(Span),
    /// `[a, b, c]`: a list of its items, which unify as the arms of `?:`
    /// do (LLP 1088 §9.1). `[]`'s element type comes from where it is
    /// written (the other arm of a `match` or `?:`, a declared `T[]`,
    /// a write into the state it initializes).
    List(Vec<Expr>, Span),
    /// `some(expr)`.
    Some(Box<Expr>, Span),
    /// A name.
    Ident(String, Span),
    /// `expr.field`.
    Member(Box<Expr>, String, Span),
    /// `base with { field: expr, ... }`: immutable nominal record update (`LLP 1249` D1).
    RecordUpdate {
        /// Base record expression (inferred as `Ty::Record(shape)`).
        base: Box<Expr>,
        /// Updated fields stored as `Expr::NamedArg(field, value, field_span)` in source order.
        fields: Vec<Expr>,
        /// Span anchored at `with`.
        span: Span,
    },
    /// `name(args)`.
    Call(String, Vec<Expr>, Span),
    /// An authored named surface argument.
    NamedArg(String, Box<Expr>, Span),
    /// A unary operation.
    Unary(UnOp, Box<Expr>, Span),
    /// A binary operation.
    Binary(BinOp, Box<Expr>, Box<Expr>, Span),
    /// `cond ? a : b`.
    Ternary(Box<Expr>, Box<Expr>, Box<Expr>, Span),
    /// `match subject { case some(x) => a, case none => b }`.
    Match {
        /// Subject.
        subject: Box<Expr>,
        /// Bound name in the `some` arm.
        var: String,
        /// `some` arm.
        some: Box<Expr>,
        /// `none` arm.
        none: Box<Expr>,
        /// Where.
        span: Span,
    },
    /// Explicit ingress cast `parseId<Entity[, string|number]>(expr)` (LLP 1196 D2a).
    ParseId {
        /// Entity tag name.
        entity: String,
        /// Wire carrier.
        carrier: IdCarrier,
        /// Underlying raw value expression.
        expr: Box<Expr>,
        /// Where.
        span: Span,
    },
    /// Tagged enum constructor `Enum.Variant` or `Enum.Variant(args…)` (LLP 1196 D2b).
    EnumVariant {
        /// Enum type name.
        enum_name: String,
        /// Variant name.
        variant: String,
        /// Positional payload arguments (empty for a unit variant).
        args: Vec<Expr>,
        /// Where.
        span: Span,
    },
    /// Exhaustive `match subject { case Variant(a, b) => expr, … }` over a payload enum,
    /// string-vocab enum, or `Outcome` (LLP 1196 D2b, LLP 1223.001 D6).
    EnumMatch {
        /// Subject expression.
        subject: Box<Expr>,
        /// Populated during normalization when matching an unshadowed `resource` or `mutation`.
        outcome: Option<Box<OutcomeSubject>>,
        /// Match arms in source order.
        arms: Vec<EnumMatchArm>,
        /// Where.
        span: Span,
    },
    /// Dev-only typed hole `?` (`LLP 1223.001` D1).
    Hole(Span),
    /// First-class `expr is Ok|Pending|Failed|Idle` predicate (`LLP 1223.001` D1/D6).
    OutcomeIs {
        /// Subject expression.
        subject: Box<Expr>,
        /// Variant tested.
        variant: OutcomeVariant,
        /// Where.
        span: Span,
    },
    /// `(item, index) => body`: a callback, only ever the second argument
    /// of `map`, `filter` or `sortBy` (LLP 1017.003 D1, LLP 1116.016 §5). Its
    /// zero to two parameters are the item and its index.
    Arrow {
        /// Parameter names, in order.
        params: Vec<String>,
        /// The one expression it returns.
        body: Box<Expr>,
        /// Where.
        span: Span,
    },
    /// `value` evaluated once and bound to `name` in `body`. Compiler-only:
    /// no surface syntax spells it. Expansion introduces it so a child's
    /// derive read twice, or a `fn` call repeated, is computed and emitted
    /// once rather than copied into every place it is read.
    Let {
        /// The bound name.
        name: String,
        /// Evaluated first, once.
        value: Box<Expr>,
        /// Where `name` is in scope.
        body: Box<Expr>,
        /// Where.
        span: Span,
    },
    /// `value` as the declared type it fills. Compiler-only: no surface
    /// syntax spells it. Expansion wraps a use's argument that holds a
    /// `none` or a `[]` in the prop's declared type, so `C(o=none)` for
    /// `o: option<number>` is an `option<number>` wherever the child reads it.
    Typed(Box<Expr>, TypeExpr, Span),
}

/// One part of a template string.
#[derive(Debug, Clone, PartialEq)]
pub enum TemplatePart {
    /// Literal text.
    Text(String),
    /// `${expr}`.
    Expr(Expr),
}

impl Expr {
    pub(crate) fn expression_id(&self) -> Option<NonZeroU32> {
        match self {
            Self::Let { .. } | Self::Typed(..) => None,
            _ => self.site().expression,
        }
    }

    /// The parser represents a negative literal as a negation.
    pub fn numeric_literal(&self) -> Option<f64> {
        match self {
            Self::Number(n, _) => Some(*n),
            Self::Unary(UnOp::Neg, inner, _) => inner.numeric_literal().map(|n| -n),
            _ => None,
        }
    }

    /// Visit the possible values of a choice, leaving its condition alone.
    pub(crate) fn all_results(&self, check: &mut impl FnMut(&Expr) -> bool) -> bool {
        match self {
            Self::Ternary(_, a, b, _)
            | Self::Match {
                some: a, none: b, ..
            } => a.all_results(check) && b.all_results(check),
            _ => check(self),
        }
    }

    /// A scalar whose value needs no further type information to lower.
    pub(crate) fn is_literal_of(&self, ty: &TypeExpr) -> bool {
        match (self, ty) {
            (Self::Str(s, _), TypeExpr::Enum(values, _)) => values.contains(s),
            (Self::Str(..), TypeExpr::Named(name, _)) => name == "string",
            (Self::Bool(..), TypeExpr::Named(name, _)) => name == "bool",
            (
                Self::EnumVariant {
                    enum_name, args, ..
                },
                TypeExpr::Named(name, _),
            ) => enum_name == name && args.is_empty(),
            (_, TypeExpr::Named(name, _)) => name == "number" && self.numeric_literal().is_some(),
            _ => false,
        }
    }

    /// The existing token range used by diagnostics and source identities.
    pub fn span(&self) -> Span {
        self.site().token()
    }

    /// `$` avoids authored names. An `@` prefix would exempt the payload from argument checks.
    pub const BIND_PARAM: &str = "__bind$";

    /// Generated option binders contain `$`, which cannot occur in an authored
    /// identifier. Inlining can append a suffix without losing this distinction.
    pub const OPT_BINDER: &str = "__opt$";

    /// The value unwrapped by `?.` or a field read from that value.
    pub fn in_optional_chain(&self) -> bool {
        let mut e = self;
        while let Expr::Member(obj, ..) = e {
            e = obj;
        }
        matches!(e, Expr::Ident(name, _) if name.starts_with(Self::OPT_BINDER))
    }

    pub(crate) fn mark_expression(&mut self, id: NonZeroU32) {
        match self {
            Expr::Number(_, s)
            | Expr::Str(_, s)
            | Expr::Template(_, s)
            | Expr::Bool(_, s)
            | Expr::None(s)
            | Expr::List(_, s)
            | Expr::Some(_, s)
            | Expr::Ident(_, s)
            | Expr::Member(_, _, s)
            | Expr::RecordUpdate { span: s, .. }
            | Expr::Call(_, _, s)
            | Expr::NamedArg(_, _, s)
            | Expr::Unary(_, _, s)
            | Expr::Binary(_, _, _, s)
            | Expr::Ternary(_, _, _, s)
            | Expr::Match { span: s, .. }
            | Expr::ParseId { span: s, .. }
            | Expr::EnumVariant { span: s, .. }
            | Expr::EnumMatch { span: s, .. }
            | Expr::Hole(s)
            | Expr::OutcomeIs { span: s, .. }
            | Expr::Arrow { span: s, .. } => s.expression = Some(id),
            Expr::Let { .. } | Expr::Typed(..) => {
                unreachable!("the parser emits authored expressions")
            }
        }
    }

    pub(super) fn site(&self) -> &Span {
        match self {
            Expr::Number(_, s)
            | Expr::Str(_, s)
            | Expr::Template(_, s)
            | Expr::Bool(_, s)
            | Expr::None(s)
            | Expr::List(_, s)
            | Expr::Some(_, s)
            | Expr::Ident(_, s)
            | Expr::Member(_, _, s)
            | Expr::RecordUpdate { span: s, .. }
            | Expr::Call(_, _, s)
            | Expr::NamedArg(_, _, s)
            | Expr::Unary(_, _, s)
            | Expr::Binary(_, _, _, s)
            | Expr::Ternary(_, _, _, s)
            | Expr::Match { span: s, .. }
            | Expr::ParseId { span: s, .. }
            | Expr::EnumVariant { span: s, .. }
            | Expr::EnumMatch { span: s, .. }
            | Expr::Hole(s)
            | Expr::OutcomeIs { span: s, .. }
            | Expr::Arrow { span: s, .. }
            | Expr::Let { span: s, .. }
            | Expr::Typed(_, _, s) => s,
        }
    }
}
