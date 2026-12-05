//! A literal passed to an inline `enum<…>` prop lowers as that literal
//! written in its place, as it does through a `string` or a named `enum`
//! prop (docs/contract-grammar.md: "A named enum is interchangeable with an
//! inline `enum<…>` of the same members").

use crate::source::{NoData, Source, boxed};
use exact_kernel::{Kernel, StyleProps};
use exact_runner::Runner;

fn boot(src: &str) -> Runner<Source> {
    let plan = contract::compile(src).unwrap_or_else(|e| panic!("{e}"));
    let plan = contract::bake(plan, boxed(NoData)).unwrap();
    Runner::boot(
        plan,
        boxed(NoData),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap()
}

fn style_of(r: &Runner<Source>, id: &str) -> StyleProps {
    let k = r.kernel();
    k.node_by_key(k.find_by_test_id(id)[0])
        .unwrap()
        .style
        .clone()
}

/// `T(p=value)` with `p` declared as `ty`, bound to `attr` on a box.
fn through(ty: &str, attr: &str, value: &str) -> String {
    format!(
        "enum Named\n  \"{value}\"\n  \"zz\"\ncomponent App\n  view\n    T(p=\"{value}\")\ncomponent T\n  props\n    p: {ty}\n  view\n    view testId=\"t\" {attr}=p width=100 height=50\n"
    )
}

fn inline(value: &str) -> String {
    format!("enum<\"{value}\", \"zz\">")
}

#[test]
fn a_box_shorthand_through_an_inline_enum_prop_splits_into_its_sides() {
    for (attr, value) in [
        ("padding", "4px 8px"),
        ("margin", "1px 2px 3px"),
        ("border-radius", "4px 8px"),
        ("gap", "4px 8px"),
    ] {
        let want = style_of(&boot(&through("string", attr, value)), "t");
        let named = style_of(&boot(&through("Named", attr, value)), "t");
        let got = style_of(&boot(&through(&inline(value), attr, value)), "t");
        assert_eq!(format!("{named:?}"), format!("{want:?}"), "{attr}: named");
        assert_eq!(format!("{got:?}"), format!("{want:?}"), "{attr}: inline");
    }
}

#[test]
fn a_split_shorthand_through_an_inline_enum_prop_builds() {
    for (attr, value) in [
        ("text-decoration", "underline"),
        ("border", "1px solid -exact-separator"),
        ("flex", "1 1 0"),
        ("transform", "rotate(10deg) scale(1.2)"),
    ] {
        let want = style_of(&boot(&through("string", attr, value)), "t");
        let got = contract::compile(&through(&inline(value), attr, value))
            .map(|_| style_of(&boot(&through(&inline(value), attr, value)), "t"));
        match got {
            Ok(got) => assert_eq!(format!("{got:?}"), format!("{want:?}"), "{attr}"),
            Err(e) => panic!("{attr}=\"{value}\" through an inline enum prop: {e}"),
        }
    }
}
