//! Style and ARIA values that the engine refuses at launch are refused by the compiler, at the
//! value or the attribute that holds it.

use crate::exact_runner::{DataError, DataSource, Kernel, Runner};
use exact_plan::Value;

struct NoData;

impl DataSource for NoData {
    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        Err(DataError::UnknownSource(source.into()))
    }
}

fn starts(src: &str) {
    let plan = contract::compile(src).unwrap_or_else(|e| panic!("{e}\n{src}"));
    let viewport = Default::default();
    if let Err(e) = Runner::boot(plan, NoData, Kernel::with_monospace(), viewport, "/") {
        panic!("{e:?}\n{src}");
    }
}

/// The id, the line and column, and the message of the refusal.
fn refused(src: &str) -> (String, (u32, u32), String) {
    let e = contract::compile(src).expect_err(src);
    (e.id.to_string(), (e.span.line, e.span.col), e.message)
}

/// The forms that put `value` in a row, each with the place where the value stands.
fn forms(property: &str, value: &str, other: &str) -> Vec<(String, (u32, u32))> {
    let ty = if value.starts_with('"') {
        "string"
    } else {
        "number"
    };
    let lines = [
        format!("      text \"a\" {property}={value}\n"),
        format!("      text \"a\" {property}=(on ? {other} : {value})\n"),
        format!("      text \"a\" {property}=(match word {{ case some(_) => {other}, case none => {value} }})\n"),
        format!("      text \"a\" {property}=(match kind {{ case One => {other}, case Two => {value} }})\n"),
        format!("      G(n={other})\n      G(n={value})\n"),
    ];
    let place = |view: &str| {
        let (before, _) = view.rsplit_once(value).unwrap();
        let line = before.matches('\n').count() as u32 + 8;
        let col = before.rsplit('\n').next().unwrap().len() as u32 + 1;
        (line, col)
    };
    lines
        .iter()
        .map(|view| {
            let src = format!(
                "enum Kind = One | Two\ncomponent App\n  state on = true\n  state kind = Kind.One\n  state word = some(\"x\")\n  view\n    column\n{view}component G\n  props\n    n: {ty}\n  view\n    text \"a\" {property}=n\n"
            );
            (src, place(view))
        })
        .collect()
}

/// The largest value of each range starts, and the next one is refused where it is written.
#[test]
fn a_value_outside_the_engines_range_is_refused_where_it_is_written() {
    let length = "`: this length is at most 33,554,430 pixels (2,097,151rem)";
    let size = "`: a font size is at most 3,355,443 pixels (209,715rem)";
    let weight = "`: a weight is a whole number from 1 to 1000";
    for (property, held, refusals, says) in [
        (
            "font-weight",
            &["1", "1000"][..],
            &["0", "1001"][..],
            weight,
        ),
        (
            "font-size",
            &[
                "3355443",
                "\"3355443px\"",
                "\"max(209715rem, 1px)\"",
                "\"min(300000rem, 1px)\"",
            ],
            &[
                "3355444",
                "100000000",
                "\"3355444px\"",
                "\"300000rem\"",
                "\"calc(3355443px + 1px)\"",
                "\"min(4000000px, 5000000px)\"",
                "\"max(300000rem, 1px)\"",
                "\"calc(300000rem - 1px)\"",
                "\"300000em\"",
            ],
            size,
        ),
        (
            "row-gap",
            &["33554430", "\"33554430px\""],
            &[
                "33554431",
                "\"33554432px\"",
                "\"3000000rem\"",
                "\"2097152em\"",
                "\"calc(33554430px + 9px)\"",
            ],
            length,
        ),
        (
            "column-gap",
            &["33554430", "\"2097151em\""],
            &["33554431", "\"2097152em\""],
            length,
        ),
        (
            "gap",
            &["33554430", "\"2097151em\""],
            &["33554431", "\"2097152em\""],
            length,
        ),
        ("border-width", &["33554430"], &["33554431"], length),
        (
            "line-height",
            &["\"33554430px\"", "\"2097151em\""],
            &[
                "\"33554432px\"",
                "\"2097152em\"",
                "\"calc(3000000rem + 1px)\"",
            ],
            length,
        ),
        (
            "line-height",
            &["\"209715187%\"", "\" 209715187% \""],
            &["\"209715200%\"", "\" 209715200% \""],
            "`: this percentage is at most 209,715,187%",
        ),
    ] {
        for value in held {
            for (src, _) in forms(property, value, value) {
                starts(&src);
            }
        }
        for value in refusals {
            let other = if value.starts_with('"') {
                "\"2px\""
            } else {
                "2"
            };
            for (src, place) in forms(property, value, other) {
                let (id, at, message) = refused(&src);
                assert_eq!(
                    (id.as_str(), at),
                    ("lower-attr-value", place),
                    "{message}\n{src}"
                );
                assert!(message.contains(says), "{message}\n{src}");
            }
        }
    }
}

/// The rows whose `rem`, `em` and percentages the engine turns into whole numbers of 32 bits.
#[test]
fn a_relative_length_outside_the_engines_range_is_refused_where_it_is_written() {
    let length = "`: this length is at most 33,554,430 pixels (2,097,151rem)";
    let share = "`: this percentage is at most 21,474,836.47%";
    let sizes = [
        "width",
        "height",
        "min-width",
        "min-height",
        "max-width",
        "max-height",
        "flex-basis",
        "padding",
        "padding-inline",
        "scroll-padding",
    ];
    let signed = [
        "margin",
        "margin-inline",
        "top",
        "inset",
        "inset-inline-start",
        "inset-inline-end",
        "text-underline-offset",
    ];
    let without_percent = ["letter-spacing", "scroll-margin"];
    let lengths = ["\"2097151rem\"", "\"2097151em\""];
    let shares = ["\"21474836%\"", "\"50%\"", "\" 21474836% \""];
    let rows = (sizes.iter().map(|p| (p, false, true)))
        .chain(signed.iter().map(|p| (p, true, true)))
        .chain(without_percent.iter().map(|p| (p, true, false)));
    for (property, negative, percent) in rows {
        let held = lengths.iter().chain(shares.iter().filter(|_| percent));
        for value in held {
            for (src, _) in forms(property, value, value) {
                starts(&src);
            }
        }
        let mut refusals = vec![("\"1e8rem\"", length), ("\"2097152em\"", length)];
        if negative {
            refusals.push(("\"-1e8rem\"", length));
        }
        if percent {
            refusals.extend([("\"1e8%\"", share), ("\" 1e8% \"", share)]);
        }
        if negative && percent {
            refusals.push(("\"-21474837%\"", share));
        }
        for (value, says) in refusals {
            for (src, place) in forms(property, value, "\"2px\"") {
                let (id, at, message) = refused(&src);
                assert_eq!(
                    (id.as_str(), at),
                    ("lower-attr-value", place),
                    "{message}\n{src}"
                );
                assert!(message.contains(says), "{message}\n{src}");
            }
        }
    }
    // Pixels and the rows that keep a length as written have no such limit.
    for (property, value) in [
        ("width", "\"1e8px\""),
        ("letter-spacing", "\"1e8px\""),
        ("border-radius", "\"1e8rem\""),
        ("text-indent", "\"1e8rem\""),
    ] {
        for (src, _) in forms(property, value, "\"2px\"") {
            starts(&src);
        }
    }
}

/// An enum `match` may leave a row unset in every arm, as a ternary may.
#[test]
fn an_enum_match_takes_the_values_of_a_ternary() {
    let app = |view: &str| {
        format!(
            "enum Kind = One | Two\ncomponent App\n  state on = true\n  state kind = Kind.Two\n  view\n    {view}\n      text \"a\"\n"
        )
    };
    for (row, one, two) in [
        ("opacity", "\"unset\"", "\"unset\""),
        ("z-index", "\"unset\"", "\"unset\""),
        ("contain-intrinsic-height", "\"auto 36px\"", "\"none\""),
        ("contain-intrinsic-height", "\"auto 36px\"", "\"unset\""),
        ("content-visibility", "\"auto\"", "\"visible\""),
    ] {
        starts(&app(&format!("column {row}=(on ? {one} : {two})")));
        starts(&app(&format!(
            "column {row}=(match kind {{ case One => {one}, case Two => {two} }})"
        )));
    }
    for (one, two) in [
        (r#"(on ? "unset" : 0.5)"#, "true"),
        ("on", r#"(on ? 0.5 : "unset")"#),
        (r#"(on ? "unset" : 0.5)"#, "[1]"),
    ] {
        let src = app(&format!(
            "column opacity=(match kind {{ case One => {one}, case Two => {two} }})"
        ));
        assert_eq!(refused(&src).0, "type-branches", "{src}");
    }
    for (row, one, two, says) in [
        (
            "contain-intrinsic-height",
            "\"none\"",
            "\"36px\"",
            "write `auto 36px`",
        ),
        (
            "content-visibility",
            "\"auto\"",
            "\"hidden\"",
            "Write one of visible, auto",
        ),
    ] {
        let src = app(&format!(
            "column {row}=(match kind {{ case One => {one}, case Two => {two} }})"
        ));
        let (id, (line, col), message) = refused(&src);
        let written = src.lines().nth(5).unwrap().find(two).unwrap() as u32 + 1;
        assert_eq!((id.as_str(), line, col), ("lower-attr-value", 6, written));
        assert!(message.contains(says), "{message}");
    }
}

#[test]
fn a_negative_track_cannot_be_repaired_by_rounding() {
    let src = r#"component App
  view
    box display="grid" grid-template-columns="-33.333% 1fr"
"#;
    let (id, _, message) = refused(src);
    assert_eq!(id, "lower-attr-value");
    assert!(message.contains("CSS grid tracks"), "{message}");
}

#[test]
fn a_z_index_that_is_no_integer_is_refused_at_its_value() {
    for value in ["1.5", "\"top\""] {
        let (id, at, _) = refused(&format!(
            "component App\n  view\n    text \"a\" z-index={value}\n"
        ));
        assert_eq!((id.as_str(), at), ("lower-attr-value", (3, 22)), "{value}");
    }
}

/// `a11y-merge=true` hides the text that its label carries, and still refuses the author's
/// `aria-hidden` as it is refused without the merge.
#[test]
fn a_merged_text_keeps_the_type_of_its_aria_hidden() {
    let app = |merge: &str, hidden: &str| {
        format!(
            "component App\n  state on = true\n  state word = \"true\"\n  state n = 1\n  view\n    column{merge}\n      text \"a\"\n      text \"b\" aria-hidden={hidden}\n"
        )
    };
    for hidden in [
        "(on ? \"true\" : \"false\")",
        "(match some(n) { case some(_) => \"true\", case none => \"false\" })",
        "word",
        "n",
    ] {
        let plain = refused(&app("", hidden));
        assert_eq!((plain.0.as_str(), plain.1), ("lower-attr-type", (8, 16)));
        assert_eq!(refused(&app(" a11y-merge=true", hidden)), plain);
    }
    for hidden in [
        "on",
        "(on ? true : false)",
        "!on",
        "\"true\"",
        "\"false\"",
        "true",
    ] {
        starts(&app("", hidden));
        starts(&app(" a11y-merge=true", hidden));
    }
    let shared = |ty: &str, value: &str| {
        format!(
            "component App\n  state on = true\n  view\n    column a11y-merge=true\n      G(h={value})\n      G(h={value})\ncomponent G\n  props\n    h: {ty}\n  view\n    column\n      text \"a\"\n      text \"b\" aria-hidden=h\n"
        )
    };
    let (id, _, message) = refused(&shared("string", "(on ? \"true\" : \"false\")"));
    assert_eq!(id, "lower-attr-type", "{message}");
    starts(&shared("bool", "on"));
}
