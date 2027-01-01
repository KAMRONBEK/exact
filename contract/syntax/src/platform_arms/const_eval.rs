//! Scalar expressions shared by class choices and bounded helper evaluation. Unknown operands keep the call at runtime.
use super::{Fact, Facts, Platform};
use crate::{BinOp, Expr, FnDecl, Span, TemplatePart, UnOp};

#[derive(Clone, PartialEq)]
enum Value {
    Bool(bool),
    Str(String),
    Number(f64),
    Empty,
    Present(Box<Value>),
    Page,
    Platform,
}

impl Value {
    fn literal(self, span: Span) -> Option<Expr> {
        Some(match self {
            Self::Bool(b) => Expr::Bool(b, span),
            Self::Str(s) => Expr::Str(s, span),
            Self::Number(n) => Expr::Number(n, span),
            _ => return None,
        })
    }
}

/// Fold comparisons of literal props, leaving conditions that read state intact.
pub fn eval_const_bool(expr: &Expr) -> Option<bool> {
    // Without calls the expression tree itself bounds the work.
    let mut eval = Eval {
        lookup: None,
        target: None,
        facts: None,
        steps: LIMIT,
        uses_fact: false,
    };
    match eval.value(expr, &[], 0)? {
        Value::Bool(b) => Some(b),
        _ => None,
    }
}

/// Fold a pure function of literals. The caller supplies the visible declarations.
pub fn constant_call<'a>(
    name: &str,
    args: &[Expr],
    span: Span,
    lookup: impl Fn(&str) -> Option<&'a FnDecl>,
) -> Option<Expr> {
    let mut eval = Eval {
        lookup: Some(&|name, _| lookup(name)),
        target: None,
        facts: None,
        steps: LIMIT,
        uses_fact: false,
    };
    eval.call(name, args, span, &[], 0)?.literal(span)
}

impl Platform<'_> {
    fn evaluate<T>(&self, facts: &Facts, run: impl FnOnce(&mut Eval<'_, '_>) -> T) -> T {
        run(&mut Eval {
            lookup: Some(&|name, span| self.function(name, span)),
            target: Some(self),
            facts: Some(facts),
            steps: LIMIT,
            uses_fact: false,
        })
    }

    pub(super) fn known_argument(&self, expr: &Expr, facts: &Facts) -> bool {
        self.evaluate(facts, |eval| eval.value(expr, &[], 0).is_some())
    }

    pub(super) fn helper(
        &self,
        name: &str,
        args: &[Expr],
        facts: &Facts,
        span: Span,
    ) -> Option<Expr> {
        let crate::TypeExpr::Named(ty, _) = &self.function(name, span)?.ret else {
            return None;
        };
        if !matches!(ty.as_str(), "bool" | "number" | "string") {
            return None;
        }
        self.evaluate(facts, |eval| {
            let value = eval.call(name, args, span, &[], 0)?;
            // Leave unrelated calls for ordinary lowering.
            if !eval.uses_fact {
                return None;
            }
            value.literal(span)
        })
    }
}

const LIMIT: u8 = 128;

struct Eval<'a, 'f> {
    lookup: Option<&'a dyn Fn(&str, Span) -> Option<&'f FnDecl>>,
    target: Option<&'a Platform<'a>>,
    facts: Option<&'a Facts>,
    steps: u8,
    uses_fact: bool,
}

impl Eval<'_, '_> {
    fn call(
        &mut self,
        name: &str,
        args: &[Expr],
        span: Span,
        env: &[(&str, Value)],
        depth: usize,
    ) -> Option<Value> {
        let f = (self.lookup?)(name, span)?;
        if f.params.len() != args.len() || args.len() > self.steps as usize {
            return None;
        }
        let mut inner = Vec::with_capacity(args.len());
        for (param, arg) in f.params.iter().zip(args) {
            inner.push((param.name.as_str(), self.value(arg, env, depth)?));
        }
        // Function bodies see only their parameters, even for a zero-argument call.
        let facts = self.facts.take();
        let result = self.value(&f.body, &inner, depth);
        self.facts = facts;
        result
    }

    fn value(&mut self, expr: &Expr, env: &[(&str, Value)], depth: usize) -> Option<Value> {
        use Value::*;
        if self.lookup.is_some() {
            self.steps = self.steps.checked_sub(1)?;
            if depth >= 16 {
                return None;
            }
        }
        let mut read = |e: &Expr| self.value(e, env, depth + 1);
        Some(match expr {
            Expr::Bool(b, _) => Bool(*b),
            Expr::Str(s, _) => Str(s.clone()),
            Expr::Number(n, _) if n.is_finite() => Number(*n),
            Expr::Typed(inner, _, _) => read(inner)?,
            Expr::Template(parts, _) => {
                let mut text = String::new();
                for part in parts {
                    let TemplatePart::Text(s) = part else {
                        return None;
                    };
                    text.push_str(s);
                }
                Str(text)
            }
            Expr::None(_) => Empty,
            Expr::Some(inner, _) => Present(Box::new(read(inner)?)),
            Expr::Let {
                name, value, body, ..
            } => {
                let mut next = env.to_vec();
                next.push((name.as_str(), read(value)?));
                self.value(body, &next, depth + 1)?
            }
            Expr::Ident(name, _) => {
                if let Some((_, value)) = env.iter().rev().find(|(key, _)| *key == name) {
                    return Some(value.clone());
                }
                let fact = self.facts?.get(name)?;
                match fact {
                    Fact::Is(b) => {
                        self.uses_fact = true;
                        Bool(*b)
                    }
                    Fact::Runtime(_) => return None,
                    Fact::Page => Page,
                    Fact::Platform => Platform,
                }
            }
            Expr::Member(page, field, _) if field == "platform" && read(page)? == Page => Platform,
            Expr::Unary(op, e, _) => match (op, read(e)?) {
                (UnOp::Not, Bool(b)) => Bool(!b),
                (UnOp::Neg, Number(n)) => Number(-n),
                _ => return None,
            },
            Expr::Binary(op, a, b, _) => match op {
                BinOp::And | BinOp::Or => {
                    let Bool(left) = read(a)? else { return None };
                    if left == (*op == BinOp::Or) {
                        Bool(left)
                    } else {
                        let Bool(right) = read(b)? else { return None };
                        Bool(right)
                    }
                }
                BinOp::Eq | BinOp::Ne => {
                    let equal = match (read(a)?, read(b)?) {
                        (Platform, Str(s)) | (Str(s), Platform) if self.target?.names(&s) => {
                            self.uses_fact = true;
                            self.target?.name == s
                        }
                        (Page | Platform, _) | (_, Page | Platform) => return None,
                        (Empty, b) | (b, Empty) => b == Empty,
                        (a, b) if std::mem::discriminant(&a) == std::mem::discriminant(&b) => {
                            a == b
                        }
                        _ => return None,
                    };
                    Bool(equal == (*op == BinOp::Eq))
                }
                BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                    let (Number(x), Number(y)) = (read(a)?, read(b)?) else {
                        return None;
                    };
                    Bool(match op {
                        BinOp::Lt => x < y,
                        BinOp::Le => x <= y,
                        BinOp::Gt => x > y,
                        _ => x >= y,
                    })
                }
                _ => return None,
            },
            Expr::Ternary(c, a, b, _) => {
                let Bool(yes) = read(c)? else { return None };
                read(if yes { a } else { b })?
            }
            Expr::Call(name, args, span) => self.call(name, args, *span, env, depth + 1)?,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folds(source: &str) -> bool {
        let file = crate::parse(source).unwrap();
        let first = &file.fns[0];
        constant_call(&first.name, &[], first.span, |name| {
            file.fns.iter().find(|f| f.name == name)
        })
        .is_some()
    }

    #[test]
    fn logical_operands_must_be_boolean() {
        for body in ["true && \"a\"", "false || 1"] {
            assert!(!folds(&format!("fn test() -> bool = {body}\n")), "{body}");
        }
    }

    #[test]
    fn helper_depth_is_bounded() {
        let chain = |n| {
            let mut source = String::new();
            for i in 0..n {
                source += &format!("fn f{i}() -> bool = f{}()\n", i + 1);
            }
            folds(&format!("{source}fn f{n}() -> bool = true\n"))
        };
        assert!(chain(15));
        assert!(!chain(17));
    }

    #[test]
    fn helper_visits_are_bounded() {
        let mut body = "true".to_string();
        for _ in 0..6 {
            body = format!("({body} && {body})");
        }
        assert!(folds(&format!("fn test() -> bool = {body}\n")));
        assert!(!folds(&format!("fn test() -> bool = {body} && true\n")));
    }
}
