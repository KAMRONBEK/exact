//! Generated programs keep their meaning: substitution is capture-free, and a shared value is
//! evaluated where its copies were. The expressions draw their binders and free names from one
//! small pool. Each is evaluated before and after the change.

use super::subst::substituted;
use crate::ast::{BinOp, Expr};
use crate::{Node, Span};
use std::collections::{BTreeMap, BTreeSet};

const NAMES: [&str; 4] = ["a", "b", "o", "p"];

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
    fn name(&mut self) -> String {
        NAMES[self.below(NAMES.len() as u64) as usize].to_owned()
    }
}

fn expr(rng: &mut Rng, depth: u32) -> Expr {
    let s = Span::default();
    let pick = if depth == 0 {
        rng.below(3)
    } else {
        rng.below(8)
    };
    match pick {
        0 => Expr::Number(rng.below(4) as f64, s),
        1 | 2 => Expr::Ident(rng.name(), s),
        3 => Expr::Some(Box::new(expr(rng, depth - 1)), s),
        4 => Expr::None(s),
        5 => Expr::Binary(
            BinOp::Add,
            Box::new(expr(rng, depth - 1)),
            Box::new(expr(rng, depth - 1)),
            s,
        ),
        6 => Expr::Ternary(
            Box::new(Expr::Binary(
                BinOp::Eq,
                Box::new(expr(rng, depth - 1)),
                Box::new(expr(rng, depth - 1)),
                s,
            )),
            Box::new(expr(rng, depth - 1)),
            Box::new(expr(rng, depth - 1)),
            s,
        ),
        _ => Expr::Match {
            subject: Box::new(expr(rng, depth - 1)),
            var: rng.name(),
            some: Box::new(expr(rng, depth - 1)),
            none: Box::new(expr(rng, depth - 1)),
            span: s,
        },
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum V {
    Num(f64),
    Opt(Option<Box<V>>),
    Rec(BTreeMap<String, V>),
    /// A type error or an unbound name: poisons whatever reads it.
    Wrong,
}

fn eval(e: &Expr, env: &BTreeMap<String, V>) -> V {
    match e {
        Expr::Number(n, _) => V::Num(*n),
        Expr::Ident(n, _) => env.get(n).cloned().unwrap_or(V::Wrong),
        Expr::Some(x, _) => match eval(x, env) {
            V::Wrong => V::Wrong,
            v => V::Opt(Some(Box::new(v))),
        },
        Expr::None(_) => V::Opt(None),
        Expr::Binary(BinOp::Add, a, b, _) => match (eval(a, env), eval(b, env)) {
            (V::Num(a), V::Num(b)) => V::Num(a + b),
            _ => V::Wrong,
        },
        Expr::Ternary(c, a, b, _) => {
            let Expr::Binary(BinOp::Eq, l, r, _) = &**c else {
                unreachable!()
            };
            match (eval(l, env), eval(r, env)) {
                (V::Wrong, _) | (_, V::Wrong) => V::Wrong,
                (l, r) if l == r => eval(a, env),
                _ => eval(b, env),
            }
        }
        Expr::Match {
            subject,
            var,
            some,
            none,
            ..
        } => match eval(subject, env) {
            V::Opt(Some(v)) => {
                let mut inner = env.clone();
                inner.insert(var.clone(), *v);
                eval(some, &inner)
            }
            V::Opt(None) => eval(none, env),
            _ => V::Wrong,
        },
        other => unreachable!("not generated: {other:?}"),
    }
}

fn value(rng: &mut Rng) -> V {
    match rng.below(3) {
        0 => V::Num(rng.below(4) as f64),
        1 => V::Opt(None),
        _ => V::Opt(Some(Box::new(V::Num(rng.below(4) as f64)))),
    }
}

#[test]
fn substitution_never_captures_a_replacements_free_name() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut renamed = 0;
    for _ in 0..20_000 {
        let e = expr(&mut rng, 4);
        let mut subst = BTreeMap::new();
        for name in NAMES {
            if rng.below(2) == 0 {
                subst.insert(name.to_owned(), expr(&mut rng, 2));
            }
        }
        let env: BTreeMap<String, V> = NAMES
            .iter()
            .map(|n| (n.to_string(), value(&mut rng)))
            .collect();
        let mut bound = env.clone();
        for (name, replacement) in &subst {
            bound.insert(name.clone(), eval(replacement, &env));
        }
        let result = substituted(&e, &subst, &Default::default());
        renamed += format!("{result:?}").contains('@') as u32;
        assert_eq!(
            eval(&result, &env),
            eval(&e, &bound),
            "\n{e:?}\nunder {subst:?}\nbecame {result:?}"
        );
    }
    // The generator does produce captures for the renaming to avoid.
    assert!(renamed > 1_000, "{renamed} renamed binders");
}

/// A derive DAG in source form: each derive reads props, earlier derives,
/// branches, `and`, `match`, and `fail()` (which traps where evaluated).
fn derive_source(rng: &mut Rng, derives: usize) -> String {
    fn expr(rng: &mut Rng, depth: u32, earlier: usize) -> String {
        let pick = if depth == 0 {
            rng.below(4)
        } else {
            rng.below(10)
        };
        let sub = |rng: &mut Rng| expr(rng, depth.saturating_sub(1), earlier);
        match pick {
            0 => rng.below(3).to_string(),
            1 => "p".into(),
            2 if earlier > 0 => format!("d{}", rng.below(earlier as u64)),
            2 | 3 => "fail()".into(),
            4 | 5 => format!("({} + {})", sub(rng), sub(rng)),
            6 => format!(
                "({} == {} ? {} : {})",
                sub(rng),
                sub(rng),
                sub(rng),
                sub(rng)
            ),
            7 => format!("({} == {} && {} == 0)", sub(rng), sub(rng), sub(rng)),
            8 => format!(
                "match o {{ case some(v) => (v + {}), case none => {} }}",
                sub(rng),
                sub(rng)
            ),
            _ => format!(
                "(d{} + d{})",
                rng.below(earlier.max(1) as u64),
                rng.below(earlier.max(1) as u64)
            )
            .replace("d0", if earlier == 0 { "p" } else { "d0" }),
        }
    }
    let mut src = String::from("component C\n  props\n    p: number\n    o: option<number>\n");
    for i in 0..derives {
        src.push_str(&format!("  derive d{i} = {}\n", expr(rng, 3, i)));
    }
    let reads: Vec<String> = (0..derives).map(|i| format!("${{d{i}}}")).collect();
    src + &format!("  view\n    text `{}`\n", reads.join(" "))
}

/// Evaluate with a trap for `fail()` and for any operand a trap produced,
/// reading a derive by evaluating its authored body where it is read (the
/// meaning resolution must keep), or by what a `let` bound.
pub(super) fn run(
    e: &Expr,
    env: &BTreeMap<String, V>,
    bodies: &BTreeMap<String, Expr>,
) -> Result<V, ()> {
    let num = |v: V| match v {
        V::Num(n) => Ok(n),
        _ => Err(()),
    };
    Ok(match e {
        Expr::Number(n, _) => V::Num(*n),
        Expr::Bool(b, _) => V::Num(*b as u8 as f64),
        Expr::Some(x, _) => V::Opt(Some(Box::new(run(x, env, bodies)?))),
        Expr::None(_) => V::Opt(None),
        Expr::Ident(n, _) => match env.get(n) {
            Some(v) => v.clone(),
            None => run(bodies.get(n).ok_or(())?, env, bodies)?,
        },
        Expr::Call(name, fields, _) if name == "R" => V::Rec(written(fields, env, bodies)?),
        Expr::Call(..) => return Err(()),
        Expr::RecordUpdate { base, fields, .. } => match run(base, env, bodies)? {
            V::Rec(mut record) => {
                record.extend(written(fields, env, bodies)?);
                V::Rec(record)
            }
            _ => return Err(()),
        },
        Expr::Member(base, field, _) => match run(base, env, bodies)? {
            V::Rec(record) => record.get(field).cloned().ok_or(())?,
            _ => return Err(()),
        },
        Expr::Binary(BinOp::Add, a, b, _) => {
            V::Num(num(run(a, env, bodies)?)? + num(run(b, env, bodies)?)?)
        }
        Expr::Binary(BinOp::Eq, a, b, _) => {
            V::Num((run(a, env, bodies)? == run(b, env, bodies)?) as u8 as f64)
        }
        Expr::Binary(BinOp::And, a, b, _) => match run(a, env, bodies)? {
            V::Num(n) if n != 0.0 => run(b, env, bodies)?,
            other => other,
        },
        Expr::Ternary(c, a, b, _) => match run(c, env, bodies)? {
            V::Num(n) if n != 0.0 => run(a, env, bodies)?,
            _ => run(b, env, bodies)?,
        },
        Expr::Match {
            subject,
            var,
            some,
            none,
            ..
        } => match run(subject, env, bodies)? {
            V::Opt(Some(v)) => {
                let mut inner = env.clone();
                inner.insert(var.clone(), *v);
                run(some, &inner, bodies)?
            }
            _ => run(none, env, bodies)?,
        },
        Expr::Let {
            name, value, body, ..
        } => {
            let mut inner = env.clone();
            inner.insert(name.clone(), run(value, env, bodies)?);
            run(body, &inner, bodies)?
        }
        other => unreachable!("not generated: {other:?}"),
    })
}

fn written(
    fields: &[Expr],
    env: &BTreeMap<String, V>,
    bodies: &BTreeMap<String, Expr>,
) -> Result<BTreeMap<String, V>, ()> {
    let field = |field: &Expr| match field {
        Expr::NamedArg(name, value, _) => Ok((name.clone(), run(value, env, bodies)?)),
        other => unreachable!("not generated: {other:?}"),
    };
    fields.iter().map(field).collect()
}

#[test]
fn shared_prop_reads_preserve_substitution_under_branches_and_binders() {
    let mut rng = Rng(0x6a09_e667_f3bc_c909);
    let names = NAMES.iter().map(|n| n.to_string()).collect();
    let empty = BTreeMap::new();
    let records = Default::default();
    let mut shared = 0;
    for _ in 0..3_000 {
        let e = expr(&mut rng, 4);
        let replacements = NAMES
            .iter()
            .map(|n| {
                let value = if rng.below(4) == 0 {
                    Expr::Call("fail".into(), Default::default(), Span::default())
                } else {
                    expr(&mut rng, 2)
                };
                (n.to_string(), value)
            })
            .collect();
        let bound = super::derives::share_props(&e, &names, "C").unwrap();
        shared += bound
            .walk()
            .filter(|e| matches!(e, Expr::Let { .. }))
            .count();
        let expected = substituted(&e, &replacements, &records);
        let actual = substituted(&bound, &replacements, &records);
        let env = NAMES
            .iter()
            .map(|n| (n.to_string(), value(&mut rng)))
            .collect();
        assert_eq!(
            run(&actual, &env, &empty),
            run(&expected, &env, &empty),
            "{e:?} under {replacements:?} became {actual:?}"
        );
    }
    assert!(shared > 100, "{shared} repeated prop reads were bound");
}

#[test]
fn a_shared_derive_is_evaluated_exactly_where_its_readers_evaluated_it() {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let (mut shared, mut traps) = (0, 0);
    for _ in 0..3_000 {
        let derives = 1 + rng.below(5) as usize;
        let src = derive_source(&mut rng, derives);
        let file = crate::parse(&src).unwrap_or_else(|e| panic!("{e}\n{src}"));
        let c = &file.components[0];
        let resolved = super::resolved_derives(c).unwrap();
        let authored: BTreeMap<String, Expr> = c
            .derives
            .iter()
            .map(|d| (d.name.clone(), d.expr.clone()))
            .collect();
        for p in [0.0, 1.0, 2.0] {
            for o in [V::Opt(None), V::Opt(Some(Box::new(V::Num(1.0))))] {
                let env = BTreeMap::from([("p".to_owned(), V::Num(p)), ("o".to_owned(), o)]);
                for (derive, expr) in &resolved {
                    let lazily = run(&derive.expr, &env, &authored);
                    // Every derive a resolved form reads is bound by a `let`.
                    let now = run(expr, &env, &BTreeMap::new());
                    assert_eq!(
                        now, lazily,
                        "\n{src}\n`{}` resolved to {expr:?}",
                        derive.name
                    );
                    traps += lazily.is_err() as u32;
                }
            }
        }
        shared += resolved
            .iter()
            .filter(|(_, e)| format!("{e:?}").contains("Let {"))
            .count() as u32;
    }
    // The generator does share values, and does skip traps.
    assert!(
        shared > 500 && traps > 500,
        "{shared} shared, {traps} traps"
    );
}

/// What one component of a chain derives from the record `r` and provides to the next: one of
/// `derives` a name, and a record that an update, a condition or a `match` can surround.
fn provider(rng: &mut Rng) -> (Vec<String>, String) {
    fn number(rng: &mut Rng, depth: u32, derives: u64) -> String {
        let sub = |rng: &mut Rng| number(rng, depth - 1, derives);
        match rng.below(if depth == 0 { 6 } else { 10 }) {
            0 => rng.below(3).to_string(),
            1 => "p".into(),
            2 | 3 => format!("r.{}", if rng.below(2) == 0 { "a" } else { "b" }),
            4 if derives > 0 => format!("d{}", rng.below(derives)),
            4 => "r.a".into(),
            5 => if rng.below(4) == 0 { "fail()" } else { "r.b" }.into(),
            6 | 7 => format!("({} + {})", sub(rng), sub(rng)),
            8 => format!(
                "({} == {} ? {} : {})",
                sub(rng),
                sub(rng),
                sub(rng),
                sub(rng)
            ),
            _ => {
                let var = ["v", "p", "d0", "d1"][rng.below(4) as usize];
                let (some, none) = (sub(rng), sub(rng));
                format!("match o {{ case some({var}) => ({var} + {some}), case none => {none} }}")
            }
        }
    }
    fn record(rng: &mut Rng, depth: u32, derives: u64) -> String {
        let sub = |rng: &mut Rng| record(rng, depth - 1, derives);
        match rng.below(if depth == 0 { 4 } else { 6 }) {
            0 => "r".into(),
            1 => format!("r with {{ a: {} }}", number(rng, 1, derives)),
            2 | 3 => {
                let (a, b) = (number(rng, 2, derives), number(rng, 1, derives));
                format!("R(a={a}, b={b})")
            }
            4 => {
                let (a, b) = (number(rng, 1, derives), number(rng, 0, derives));
                format!("({a} == {b} ? {} : {})", sub(rng), sub(rng))
            }
            _ => format!(
                "match o {{ case some(v) => {}, case none => {} }}",
                sub(rng),
                sub(rng)
            ),
        }
    }
    let count = rng.below(3);
    let mut derives: Vec<_> = (0..count).map(|i| number(rng, 2, i)).collect();
    let mut value = record(rng, 2, count);
    if rng.below(3) == 0 {
        derives.push(value);
        value = format!("d{count}");
    }
    (derives, value)
}

/// The reader at the end of a chain shows what it would if each component wrote out the value
/// that it receives at every read.
#[test]
fn a_chain_of_providers_keeps_the_values_of_written_out_copies() {
    let mut rng = Rng(0xbb67_ae85_84ca_a73b);
    let (mut smaller, mut traps, mut numbers) = (0, 0, 0);
    let records = BTreeSet::from(["R".to_owned()]);
    for _ in 0..2_000 {
        let mut source = String::from(
            "type R = { a: number, b: number }\ncomponent App:\n  state p = 1\n  state o: number? = none\n  view:\n    Stage0(r0=R(a=p + 1, b=2), p=p, o=o)\n",
        );
        let stages = 2 + rng.below(2) as usize;
        let mut written =
            crate::parse("component C\n  derive r = R(a=p + 1, b=2)\n  view\n    text \"\"\n")
                .unwrap()
                .components[0]
                .derives[0]
                .expr
                .clone();
        for stage in 0..stages {
            let (derives, mut value) = provider(&mut rng);
            if rng.below(2) == 0 {
                value = value.replace("r.", &format!("r{stage}."));
            }
            source += &if stage == 0 {
                "component Stage0(r0: R, p: number, o: number?):\n".into()
            } else {
                format!("component Stage{stage}:\n  inject:\n    r{stage}: R\n    p: number\n    o: number?\n")
            };
            source += &format!("  derive r = r{stage}\n");
            for (i, derive) in derives.iter().enumerate() {
                source += &format!("  derive d{i} = {derive}\n");
            }
            let next = stage + 1;
            source += &format!(
                "  provide:\n    r{next} = {value}\n    p\n    o\n  view:\n    Stage{next}()\n"
            );
        }
        source += &format!("component Stage{stages}:\n  inject:\n    r{stages}: R\n  view:\n    column:\n      text(r{stages}.a)\n      text(r{stages}.b)\n");
        let file = crate::parse(&source).unwrap_or_else(|e| panic!("{e}\n{source}"));
        for (stage, c) in file.components[1..=stages].iter().enumerate() {
            let mut scope = BTreeMap::from([
                ("r".to_owned(), written.clone()),
                (format!("r{stage}"), written),
            ]);
            for d in &c.derives[1..] {
                let value = substituted(&d.expr, &scope, &records);
                scope.insert(d.name.clone(), value);
            }
            written = substituted(&c.provides[0].expr, &scope, &records);
        }
        let (expanded, errors) = super::expand_checked(&file, false);
        assert!(errors.is_empty(), "{errors:?}\n{source}");
        let reads: Vec<_> = Node::walk(&expanded.root.view)
            .flat_map(Node::exprs)
            .collect();
        assert_eq!(reads.len(), 2, "{source}");
        smaller += (reads[0].walk().count() < written.walk().count()) as u32;
        for (read, field) in reads.into_iter().zip(["a", "b"]) {
            let copies = Expr::Member(Box::new(written.clone()), field.into(), Span::default());
            for p in [0.0, 1.0, 2.0] {
                for o in [V::Opt(None), V::Opt(Some(Box::new(V::Num(1.0))))] {
                    let env = BTreeMap::from([("p".to_owned(), V::Num(p)), ("o".to_owned(), o)]);
                    let bodies = BTreeMap::new();
                    let expected = run(&copies, &env, &bodies);
                    assert_eq!(
                        run(read, &env, &bodies),
                        expected,
                        "{source}\nbecame {read:?}"
                    );
                    match expected {
                        Ok(_) => numbers += 1,
                        Err(()) => traps += 1,
                    }
                }
            }
        }
    }
    assert!(
        smaller > 500 && traps > 500 && numbers > 5_000,
        "{smaller} shared, {traps} traps, {numbers} numbers"
    );
}
