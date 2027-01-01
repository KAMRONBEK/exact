//! What a page holds of a record that one component builds and many others read.

use contract_syntax::{Expanded, Expr, Node};
use std::collections::HashSet;
use std::fmt::Write as _;

const PARTS: usize = 4;
const FIELDS: usize = 6;
const READERS: usize = 4;

/// How a component that is not the root hands `PARTS * FIELDS` values to the components in it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Form {
    Single,
    Record,
    Derive,
    DerivedParts,
    Update,
    Prop,
    /// For `chain`: each component provides to the fill that its caller writes.
    Slot,
    /// A provider passes a record to a chain of prop reads. Its prop shadows a root clock derive.
    ProviderThenProps,
}

/// `calls` calls of components that read two of the values each: in the view, in a derive and in
/// an action.
fn page(form: Form, calls: usize) -> String {
    let value = |part, field| format!("(dark ? \"{part}{field}\" : base)");
    let list =
        |count, item: &dyn Fn(usize) -> String| (0..count).map(item).collect::<Vec<_>>().join(", ");
    let part = |p| {
        let fields = list(FIELDS, &|f| format!("f{f}={}", value(p, f)));
        format!("P{p}({fields})")
    };
    let theme = format!("Theme({})", list(PARTS, &|p| format!("p{p}={}", part(p))));
    let mut source = String::new();
    for p in 0..PARTS {
        let fields = list(FIELDS, &|f| format!("f{f}: string"));
        writeln!(source, "type P{p} = {{ {fields} }}").unwrap();
    }
    let parts = list(PARTS, &|p| format!("p{p}: P{p}"));
    writeln!(source, "type Theme = {{ {parts} }}").unwrap();
    source += "component App:
  state dark = false
  action flip:
    dark = !dark
  view:
    column:
      button press=flip:
        text \"flip\"
      Shell(dark=dark, base=\"base\")
component Shell(dark: bool, base: string):
";
    source += &match form {
        Form::Single => (0..PARTS * FIELDS).fold("  provide:\n".to_owned(), |all, at| {
            let (p, f) = (at / FIELDS, at % FIELDS);
            format!("{all}    v{p}x{f} = {}\n", value(p, f))
        }),
        Form::Record => format!("  provide:\n    theme = {theme}\n"),
        Form::Derive => format!("  derive theme = {theme}\n  provide:\n    theme\n"),
        Form::DerivedParts => {
            let parts: String = (0..PARTS)
                .map(|p| format!("  derive d{p} = {}\n", part(p)))
                .collect();
            let fields = list(PARTS, &|p| format!("p{p}=d{p}"));
            format!("{parts}  derive theme = Theme({fields})\n  provide:\n    theme\n")
        }
        Form::Update => format!(
            "  derive first = {theme}\n  derive theme = first with {{ p0: first.p0 with {{ f0: base }} }}\n  provide:\n    theme\n"
        ),
        Form::Prop => format!("  derive theme = {theme}\n"),
        Form::Slot | Form::ProviderThenProps => unreachable!("only used by `chain`"),
    };
    source += "  view:\n    column:\n";
    let passed = if form == Form::Prop {
        ", theme=theme"
    } else {
        ""
    };
    for call in 0..calls {
        writeln!(
            source,
            "      R{}(label=\"{call}\"{passed})",
            call % READERS
        )
        .unwrap();
    }
    for reader in 0..READERS {
        let read = |p: usize, f: usize| match form {
            Form::Single => format!("v{}x{}", p % PARTS, f % FIELDS),
            _ => format!("theme.p{}.f{}", p % PARTS, f % FIELDS),
        };
        let (a, b) = (read(reader, reader), read(reader + 1, reader + 2));
        let (prop, inject) = match form {
            Form::Single => ("", format!("  inject:\n    {a}: string\n    {b}: string\n")),
            Form::Prop => (", theme: Theme", String::new()),
            _ => ("", "  inject:\n    theme: Theme\n".to_owned()),
        };
        write!(
            source,
            "component R{reader}(label: string{prop}):
{inject}  state kept = \"\"
  derive both = `${{{a}}}/${{{b}}}`
  action keep:
    kept = {a}
  view:
    column aria-label={a}:
      text both
      text {b}
      button press=keep:
        text label
"
        )
        .unwrap();
    }
    source
}

/// The expressions in the view, the instance values and the actions. With `once`, a list that
/// several expressions share counts once.
fn held(expanded: &Expanded, once: bool) -> usize {
    fn count(e: &Expr, seen: &mut Option<HashSet<*const Expr>>) -> usize {
        let shared = match e {
            Expr::Call(_, list, _) | Expr::List(list, _) => Some(list),
            Expr::RecordUpdate { fields, .. } => Some(fields),
            _ => None,
        };
        let again = shared
            .filter(|list| !list.is_empty())
            .zip(seen.as_mut())
            .is_some_and(|(list, seen)| !seen.insert(list.as_ptr()));
        if again {
            return 1;
        }
        1 + e.operands().map(|e| count(e, seen)).sum::<usize>()
    }
    let mut seen = once.then(HashSet::new);
    let view = Node::walk(&expanded.root.view).flat_map(Node::exprs);
    let values = expanded.thunks.iter().map(|thunk| &thunk.expr);
    view.chain(values).map(|e| count(e, &mut seen)).sum()
}

/// A page that provides or passes a record holds about what it holds with single values, in the
/// checked view and in the one that lowering reads.
#[test]
fn readers_share_a_record() {
    const CALLS: usize = 48;
    let views = |form| {
        let source = page(form, CALLS);
        let file = contract_syntax::parse(&source).unwrap_or_else(|e| panic!("{e:?}\n{source}"));
        let checked = super::check_all_expanded(&file, false, |_| false, None)
            .unwrap_or_else(|e| panic!("{e:?}\n{source}"));
        [checked.expanded, contract_syntax::expand(&file).unwrap()]
    };
    let single = views(Form::Single).map(|view| held(&view, true));
    for form in [
        Form::Record,
        Form::Derive,
        Form::DerivedParts,
        Form::Update,
        Form::Prop,
    ] {
        for (view, single) in views(form).iter().zip(single) {
            let [shared, written] = [true, false].map(|once| held(view, once));
            assert!(
                shared * 5 <= single * 6,
                "{form:?}: {shared} held, {single} with single values"
            );
            // The bound means something only where the readers repeat the record.
            assert!(
                written > single * 5,
                "{form:?}: {written} written, {single}"
            );
        }
    }
}

fn chain(depth: usize, form: Form, row: bool) -> String {
    let list = |f: &dyn Fn(usize) -> String| (0..10).map(f).collect::<Vec<_>>().join(", ");
    let fields = list(&|i| format!("f{i}: string"));
    let mut source = format!("type R = {{ {fields} }}\ncomponent App:\n  state s = \"first\"\n");
    if form == Form::ProviderThenProps {
        source += "  derive r = performanceNow()\n";
    }
    source += "  view:\n    column:\n";
    let passes_prop = |stage| form == Form::Prop || (form == Form::ProviderThenProps && stage > 0);
    let (indent, input) = if row {
        source += "      for item in [s, \"second\"] key=item:\n";
        ("        ", "item")
    } else {
        ("      ", "s")
    };
    let initial = list(&|i| format!("f{i}={input}"));
    write!(source, "{indent}Stage0(r=R({initial}))").unwrap();
    if form == Form::Slot {
        for stage in 1..depth {
            write!(source, ":\n{indent}{}Stage{stage}()", "  ".repeat(stage)).unwrap();
        }
    }
    source.push('\n');
    let args = list(&|i| format!("f{i}=r.f{}", if row { 9 - i } else { i }));
    let updates = list(&|i| format!("f{i}: r.f{}", 9 - i));
    for stage in 0..depth {
        let next = stage + 1;
        if stage == 0 || passes_prop(stage - 1) {
            writeln!(source, "component Stage{stage}(r: R):").unwrap();
        } else {
            writeln!(
                source,
                "component Stage{stage}:\n  inject:\n    r{stage}: R\n  derive r = r{stage}"
            )
            .unwrap();
        }
        if next == depth {
            source += "  view:\n    column:\n";
            for i in 0..10 {
                writeln!(source, "      text(r.f{i})").unwrap();
            }
        } else if passes_prop(stage) {
            writeln!(
                source,
                "  view:\n    column:\n      Stage{next}(r=R({args}))"
            )
            .unwrap();
        } else if form == Form::Slot {
            writeln!(
                source,
                "  slot:\n    r{next} = R({args})\n  view:\n    column:\n      children"
            )
            .unwrap();
        } else {
            match form {
                Form::Derive => writeln!(
                    source,
                    "  derive packed = R({args})\n  provide:\n    r{next} = packed"
                ),
                Form::Update => {
                    writeln!(source, "  provide:\n    r{next} = r with {{ {updates} }}")
                }
                _ => writeln!(source, "  provide:\n    r{next} = R({args})"),
            }
            .unwrap();
            writeln!(source, "  view:\n    column:\n      Stage{next}()").unwrap();
        }
    }
    source
}

#[test]
fn repacking_visits_each_stage_once() {
    for (form, row) in [
        (Form::Record, false),
        (Form::Prop, false),
        (Form::Derive, false),
        (Form::Update, false),
        (Form::Record, true),
    ] {
        let visits = |depth| {
            let source = chain(depth, form, row);
            let file = contract_syntax::parse(&source).unwrap();
            let checked = super::check_all_expanded(&file, false, |_| false, None).unwrap();
            [checked.expanded, contract_syntax::expand(&file).unwrap()]
                .map(|view| held(&view, false))
        };
        let five = visits(5);
        assert!(five.iter().all(|&n| n < 5000), "{form:?} {row} {five:?}");
        let ten = visits(10);
        for (a, b) in five.into_iter().zip(ten) {
            assert!(b <= 2 * a, "{form:?} {row} {a} -> {b}");
        }
    }
}

#[test]
fn each_computed_record_read_grows_linearly() {
    for (form, from, to) in [
        (Form::ProviderThenProps, "f0=s", "f0=\"first\""),
        (Form::Record, "f0=s", "f0=\"first\""),
        (Form::Record, "f0=r.f0", "f0=r.f0 + \"!\""),
        (Form::Prop, "f0=r.f0", "f0=r.f0 + \"!\""),
        (Form::Update, "f0: r.f9", "f0: r.f9 + \"!\""),
        (Form::Slot, "f0=s", "f0=\"first\""),
        (Form::Slot, "f0=r.f0", "f0=r.f0 + \"!\""),
    ] {
        let visits = |depth| {
            let source = chain(depth, form, false).replace(from, to);
            let file = contract_syntax::parse(&source).unwrap();
            let checked = super::check_all_expanded(&file, false, |_| false, None).unwrap();
            [checked.expanded, contract_syntax::expand(&file).unwrap()].map(|view| {
                Node::walk(&view.root.view)
                    .flat_map(Node::exprs)
                    .chain(view.thunks.iter().map(|t| &t.expr))
                    .map(|e| e.walk().count())
                    .max()
                    .unwrap()
            })
        };
        let small = visits(4);
        assert!(small.iter().all(|&n| n < 5000), "{form:?} {to} {small:?}");
        let large = visits(12);
        for (a, b) in small.into_iter().zip(large) {
            assert!(b <= 3 * a + 100, "{form:?} {to} {a} -> {b}");
        }
    }
}

/// What each component of a chain derives and provides from the record `r` that it receives.
/// `REST` passes on the fields from `f1`.
const STAGES: [(&str, &str, &str); 9] = [
    ("literal", "", "R(f0=\"lit\", REST)"),
    ("inline", "", "R(f0=r.f0 + \"!\", REST)"),
    ("derive", "title = r.f0 + \"!\"", "R(f0=title, REST)"),
    (
        "two derives",
        "title = r.f0 + r.f1\n  derive sub = title + r.f2",
        "r with { f0: title + sub, f1: r.f2 }",
    ),
    ("condition", "", "on ? R(f0=r.f0 + \"!\", REST) : r"),
    (
        "condition and derive",
        "title = r.f0 + \"!\"",
        "on ? R(f0=title, REST) : R(f0=r.f0, REST)",
    ),
    (
        "match",
        "",
        "match opt { case some(v) => R(f0=v + r.f0, REST), case none => r }",
    ),
    (
        "derived match",
        "packed = match opt { case some(v) => R(f0=v + r.f0, REST), case none => R(f0=r.f0 + \"?\", REST) }",
        "packed",
    ),
    ("typed default", "", "on ? R(f0=r.f0 + \"!\", REST) : r"),
];

fn staged(depth: usize, (form, derive, provided): (&str, &str, &str)) -> String {
    let fields = |from: usize, field: &dyn Fn(usize) -> String| {
        (from..10).map(field).collect::<Vec<_>>().join(", ")
    };
    let rest = |text: &str| text.replace("REST", &fields(1, &|i| format!("f{i}=r.f{i}")));
    let default = match form {
        "typed default" => format!(" = R({})", fields(0, &|i| format!("f{i}=\"d\""))),
        _ => String::new(),
    };
    let mut source = format!(
        "type R = {{ {} }}\ncomponent App:\n  state s = \"first\"\n  state on = false\n  state opt: string? = none\n  view:\n    column:\n      button \"Turn\" press=turn\n      Stage0(r0=R({}), on=on, opt=opt)\n  action turn:\n    on = !on\n",
        fields(0, &|i| format!("f{i}: string")),
        fields(0, &|i| format!("f{i}=s")),
    );
    for stage in 0..depth {
        source += &match stage {
            0 => "component Stage0(r0: R, on: bool, opt: string?):\n".to_owned(),
            _ => format!("component Stage{stage}:\n  inject:\n    r{stage}: R{default}\n    on: bool\n    opt: string?\n"),
        };
        source += &format!("  derive r = r{stage}\n");
        let next = stage + 1;
        if next == depth {
            source += "  view:\n    column:\n";
            source.extend((0..10).map(|i| format!("      text(r.f{i})\n")));
            continue;
        }
        if !derive.is_empty() {
            source += &format!("  derive {}\n", rest(derive));
        }
        let value = rest(provided);
        source += &format!("  provide:\n    r{next} = {value}\n    on\n    opt\n  view:\n    column:\n      Stage{next}()\n");
    }
    source
}

/// Each component adds a fixed amount to the largest value. The values together add up the chain
/// before each of them.
#[test]
fn a_value_grows_by_the_same_amount_at_each_component() {
    for stage in STAGES {
        let sizes = [4, 8, 12, 20].map(|depth| {
            let source = staged(depth, stage);
            let file =
                contract_syntax::parse(&source).unwrap_or_else(|e| panic!("{e:?}\n{source}"));
            let checked = super::check_all_expanded(&file, false, |_| false, None)
                .unwrap_or_else(|e| panic!("{e:?}\n{source}"));
            [checked.expanded, contract_syntax::expand(&file).unwrap()].map(|view| {
                let values = view.thunks.iter().map(|thunk| &thunk.expr);
                let read = Node::walk(&view.root.view).flat_map(Node::exprs);
                let largest = read.chain(values).map(|e| e.walk().count()).max().unwrap();
                assert!(largest <= 75 * depth, "{} {depth}: {largest}", stage.0);
                let all = held(&view, false);
                assert!(all <= 260 * depth * depth, "{} {depth}: {all}", stage.0);
                (largest, all)
            })
        });
        for [(four, _), (eight, _), (twelve, _), (twenty, _)] in
            [0, 1].map(|view| sizes.map(|size| size[view]))
        {
            let step = eight - four;
            assert_eq!(
                [twelve, twenty],
                [eight + step, eight + 3 * step],
                "{}",
                stage.0
            );
        }
    }
}
