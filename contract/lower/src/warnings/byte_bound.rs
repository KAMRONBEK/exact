//! `lower-byte-bound`: text that a person types goes to a server that bounds its UTF-8 bytes,
//! and nothing counts them. The server refuses a longer text each time, which the app sees as
//! a failed request.
//!
//! The bounds are those that a generated client writes after a field. One warning names every
//! such field of the app. A `maxlength` of a third of the bound is quiet, since a UTF-16 unit
//! takes at most 3 bytes (more once normalized or uppercased, see [`growth`]), and so is an
//! app that counts bytes or reads `InvalidArguments`.

use super::{clock::visit_statements, first_page::exprs, launch::authored};
use crate::repeats::Repeats;
use crate::LowerError;
use contract_syntax::{Component, Expr, Node, Span, Stmt, TemplatePart};
use contract_types::Checked;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn check(checked: &Checked<'_>, repeats: &Repeats, out: &mut Vec<LowerError>) {
    let root = &checked.expanded.root;
    let Some(syntax) = checked.file.vnext().filter(|v| !v.byte_bounds.is_empty()) else {
        return;
    };
    let typed = typed(root, repeats);
    let mut found: Vec<(Span, String, String, u32, &str, f64)> = Vec::new();
    for action in &root.actions {
        let of = |s: &Stmt, locals: &[(String, Carried)]| match s {
            Stmt::Let { expr, .. } => texts(checked, expr, locals),
            _ => Carried::new(),
        };
        visit_statements(&action.body, &mut Vec::new(), &of, &mut |s, locals| {
            let Stmt::Send {
                target,
                source,
                args,
                ..
            } = s
            else {
                return;
            };
            if !checked.file.sources.iter().any(|s| s.name == *source) {
                return;
            }
            for e in args.iter().flat_map(Expr::walk) {
                let Expr::Call(shape, fields, _) = e else {
                    continue;
                };
                for field in fields {
                    let Expr::NamedArg(name, value, span) = field else {
                        continue;
                    };
                    let bound = syntax.byte_bounds.get(&(shape.clone(), name.clone()));
                    let Some(&most) = bound else {
                        continue;
                    };
                    let long = texts(checked, value, locals)
                        .into_iter()
                        .filter_map(|(text, (cut, growth))| {
                            let length = (typed.get(&text)? * growth).min(cut);
                            (length * 3.0 > f64::from(most)).then_some(growth)
                        })
                        .reduce(f64::max);
                    if let Some(growth) = long {
                        let shape = authored(shape).to_owned();
                        found.push((*span, shape, name.clone(), most, target, growth));
                    }
                }
            }
        });
    }
    let mut said = BTreeSet::new();
    found.retain(|(_, shape, name, ..)| said.insert((shape.clone(), name.clone())));
    let Some((span, shape, name, most, target, growth)) = found.first() else {
        return;
    };
    if counts(checked, repeats) {
        return;
    }
    let others = found[1..]
        .iter()
        .map(|(_, shape, name, most, ..)| format!("`{shape}.{name}` ({most})"));
    let others = others.collect::<Vec<_>>().join(", ");
    let also = match others.is_empty() {
        true => String::new(),
        false => format!(". The same goes for {others}"),
    };
    let (bytes, target) = (3 * *growth as u32, authored(target));
    let once = match bytes {
        3 => "",
        6 => " once it is uppercased",
        _ => " once it is normalized",
    };
    let set = match most / bytes {
        0 => "Refuse".to_owned(),
        fits => format!("Set `maxlength={fits}`, which always fits, or refuse"),
    };
    out.push(LowerError {
        id: "lower-byte-bound",
        message: format!(
            "the server takes at most {most} bytes for `{shape}.{name}`, and nothing here counts the bytes of what a person types. `maxlength` counts letters, and one letter can take {bytes} bytes{once}. The server refuses a longer text every time, and the app sees only `failed({target})`, so trying again never helps. {set} more than {most} bytes before the `send`: `fn byteLength(text: string) -> number = 2 * encodeURIComponent(text).replaceAll(\"%\", \"\").length - encodeURIComponent(text).length`{also}"
        ),
        span: *span,
    });
}

/// The states that a text carries. Each has the most that the text keeps of it, counted in
/// 3 bytes, the most that a UTF-16 unit takes, and the most of these that one unit becomes.
type Carried = BTreeMap<String, (f64, f64)>;

/// What [`Carried`] counts for one UTF-16 unit once `name` changed it: 6 bytes in upper case
/// (U+0390), 9 in a canonical form (U+0CCB) and 33 in a compatibility form (U+FDFA). A unit
/// that several of these calls change takes at most what the largest of them allows.
fn growth(name: &str, form: Option<&Expr>) -> Option<f64> {
    match (name, form) {
        ("normalize", Some(Expr::Str(form, _))) if form.starts_with("NFK") => Some(11.0),
        ("normalize" | "foldAccents" | "foldLatinAccents", _) => Some(3.0),
        ("toUpperCase", _) => Some(2.0),
        _ => None,
    }
}

/// Each state that a text field shows, with the field's literal `maxlength`.
fn typed(root: &Component, repeats: &Repeats) -> BTreeMap<String, f64> {
    let mut found = BTreeMap::new();
    for node in repeats.walk(&root.view) {
        let Node::Element { tag, attrs, .. } = node else {
            continue;
        };
        let attr = |name: &str| attrs.iter().find(|a| a.name == name).map(|a| &a.value);
        // What these types hold is ASCII of a fixed form.
        let fixed = matches!(attr("type"), Some(Expr::Str(kind, _)) if matches!(&**kind, "number" | "date" | "time" | "datetime-local" | "month" | "week" | "color"));
        if !matches!(&**tag, "input" | "textarea") || fixed {
            continue;
        }
        let Some(state) = attr("value").and_then(path) else {
            continue;
        };
        let most = match attr("maxlength") {
            Some(Expr::Number(n, _)) => *n,
            _ => f64::INFINITY,
        };
        let length = found.entry(state).or_insert(most);
        *length = length.max(most);
    }
    found
}

/// `draft.title` as written.
fn path(e: &Expr) -> Option<String> {
    match e {
        Expr::Ident(name, _) => Some(name.clone()),
        Expr::Member(of, field, _) => Some(format!("{}.{field}", path(of)?)),
        _ => None,
    }
}

/// The states whose text `e` carries, through derives and `let`s.
fn texts(checked: &Checked<'_>, e: &Expr, locals: &[(String, Carried)]) -> Carried {
    let root = &checked.expanded.root;
    let mut found = Carried::new();
    let mut add = |text: &str, (cut, grown): (f64, f64)| {
        let most = found.entry(text.to_owned()).or_insert((cut, grown));
        *most = (most.0.max(cut), most.1.max(grown));
    };
    let (mut next, mut read) = (vec![(e, (f64::INFINITY, 1.0))], BTreeSet::new());
    while let Some((e, most)) = next.pop() {
        let (cut, grown) = most;
        match e {
            Expr::Ident(name, _) => {
                if let Some((_, texts)) = locals.iter().rev().find(|(local, _)| local == name) {
                    for (text, (n, g)) in texts {
                        add(text, (cut.min(n * grown), grown.max(*g)));
                    }
                } else if let Some(derive) = root.derives.iter().find(|d| d.name == *name) {
                    next.extend(
                        read.insert((name, grown as u32))
                            .then_some((&derive.expr, most)),
                    );
                } else {
                    add(name, most);
                }
            }
            Expr::Member(..) => path(e).iter().for_each(|text| add(text, most)),
            Expr::Template(parts, _) => next.extend(parts.iter().filter_map(|part| match part {
                TemplatePart::Expr(e) => Some((e, most)),
                _ => None,
            })),
            Expr::Ternary(_, then, otherwise, _) => {
                next.extend([(&**then, most), (&**otherwise, most)])
            }
            Expr::Some(of, _) | Expr::Typed(of, ..) => next.push((of, most)),
            Expr::Binary(contract_syntax::BinOp::Add, a, b, _) => {
                next.extend([(&**a, most), (&**b, most)])
            }
            // An app's own function of a standard name.
            Expr::Call(name, ..) if checked.file.fns.iter().any(|f| f.name == *name) => {}
            Expr::Call(name, args, _) if growth(name, args.get(1)).is_some() => {
                let grown = growth(name, args.get(1)).map_or(grown, |g| g.max(grown));
                next.extend(args.first().map(|text| (text, (cut, grown))));
            }
            Expr::Call(name, args, _)
                if matches!(&**name, "trim" | "toLowerCase" | "replaceAll") =>
            {
                next.extend(args.first().map(|text| (text, most)));
            }
            Expr::Call(name, args, _) if name == "slice" => {
                if let [text, Expr::Number(from, _), Expr::Number(to, _)] = &args[..] {
                    next.push((text, (cut.min((to - from) * grown), grown)));
                }
            }
            _ => {}
        }
    }
    found
}

/// Whether an expression that the app uses escapes text to count its bytes, or names the
/// server's answer to an argument out of bounds.
fn counts(checked: &Checked<'_>, repeats: &Repeats) -> bool {
    let (mut found, mut called) = (false, Vec::new());
    let mut read = |e: &Expr, called: &mut Vec<String>| {
        for e in e.walk() {
            match e {
                Expr::Str(text, _) => found |= text == "InvalidArguments",
                Expr::Call(name, args, _) => {
                    let escaped = |e: &Expr| matches!(e, Expr::Call(name, ..) if name == "encodeURIComponent");
                    found |= name == "length" && args.iter().flat_map(Expr::walk).any(escaped);
                    called.push(name.clone());
                }
                _ => {}
            }
        }
    };
    exprs(&checked.expanded.root, repeats, &mut |e| {
        read(e, &mut called)
    });
    let mut seen = BTreeSet::new();
    while let Some(name) = called.pop() {
        if let Some(f) = checked.file.fns.iter().find(|f| f.name == name) {
            if seen.insert(name) {
                read(&f.body, &mut called);
            }
        }
    }
    found
}
