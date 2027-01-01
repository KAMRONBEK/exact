//! A `style` is checked where it is declared, whether or not an element applies it: its
//! parameters, the names and types in its rows, and the rows' own names.
use crate::folder::Folder;

/// The `id line:col` of each refusal of `styles` in an app with a state `size`, whose column
/// has the attribute `applied`.
fn refused(styles: &str, applied: &str) -> Vec<String> {
    let dir = Folder::new();
    let path = dir.join("app.contract");
    let app = format!(
        "{styles}component App:\n  state size = 6\n  view:\n    column({applied}):\n      text \"{{size}}\"\n"
    );
    std::fs::write(&path, app).unwrap();
    let errors = contract::compile_path_all(&path, false).err();
    (errors.into_iter().flatten())
        .map(|e| format!("{} {}:{}", e.id, e.span.line, e.span.col))
        .collect()
}

#[test]
fn a_mistake_is_refused_whether_or_not_the_style_is_applied() {
    for (style, call, expected) in [
        (
            "style s(k: number):\n  width=(size * k)\n",
            "s(1)",
            "type-unknown-name 2:10",
        ),
        (
            "style s(k: number):\n  height=(kk + 1)\n",
            "s(1)",
            "type-unknown-name 2:11",
        ),
        (
            "style s(k: Nope):\n  width=2\n",
            "s(1)",
            "type-unknown 1:12",
        ),
        (
            "style s(k: string):\n  width=(k * 2)\n",
            "s(\"a\")",
            "type-operand 2:10",
        ),
        (
            "style s(k: number):\n  width=(k ? 1 : 2)\n",
            "s(1)",
            "type-condition 2:10",
        ),
        (
            "style s(k: number):\n  nosuch=k\n",
            "s(1)",
            "lower-unknown-attr 2:3",
        ),
        (
            "style s(k: number):\n  :active:\n    nosuch=k\n",
            "s(1)",
            "lower-unknown-attr 3:5",
        ),
        (
            "style s(k: number):\n  @media (min-width: 600px):\n    width=(size * k)\n",
            "s(1)",
            "type-unknown-name 3:12",
        ),
        (
            "style s(k: number):\n  @media (min-width: 600px):\n    nosuch=k\n",
            "s(1)",
            "lower-unknown-attr 3:5",
        ),
        (
            "style s:\n  when env.reducedMotion:\n    nosuch=1\n",
            "s",
            "lower-unknown-attr 3:5",
        ),
        (
            "style base:\n  width=2\nstyle s = base with:\n  height=(size * 2)\n",
            "s",
            "type-unknown-name 4:11",
        ),
    ] {
        assert_eq!(refused(style, ""), [expected], "{style}");
        // The element that applies the row can also refuse it there.
        let (_, place) = expected.split_once(' ').unwrap();
        let applied = refused(style, &format!("style={call}"));
        assert!(
            !applied.is_empty() && applied.iter().all(|e| e.ends_with(place)),
            "{style}: {applied:?}"
        );
    }
}

#[test]
fn every_mistake_in_the_styles_is_reported_at_once() {
    let styles = "style a(k: Nope):\n  width=(size * k)  height=(other + 1)\nstyle b(k: number):\n  width=(k ? 1 : 2)\n";
    assert_eq!(
        refused(styles, ""),
        [
            "type-unknown 1:12",
            "type-unknown-name 2:10",
            "type-unknown-name 2:29",
            "type-condition 4:10"
        ]
    );
}

#[test]
fn a_parameter_name_is_declared_once() {
    let source =
        "style s(k: number, k: number):\n  width=k\ncomponent App:\n  view:\n    column()\n";
    let e = contract::compile(source).unwrap_err();
    assert_eq!(
        (e.id.as_str(), e.message.as_str(), e.span.col),
        (
            "syntax-duplicate-declaration",
            "style parameter `k` is declared twice; first declared at 1:9",
            20
        )
    );
}

#[test]
fn a_style_name_is_declared_once() {
    for (first, second) in [
        ("(k: number)", "(k: number)"),
        ("", "(k: number)"),
        ("(k: number)", ""),
    ] {
        let styles = format!("style s{first}:\n  width=2\nstyle s{second}:\n  height=2\n");
        assert_eq!(
            refused(&styles, ""),
            ["lower-style-duplicate 3:1"],
            "{styles}"
        );
    }
}

#[test]
fn an_unknown_name_says_what_a_row_reads() {
    let message = |styles: &str| {
        let app = "component App:\n  state size = 6\n  view:\n    text \"{size}\"\n";
        contract::compile(&format!("{styles}{app}"))
            .unwrap_err()
            .message
    };
    assert_eq!(
        message("style s(wide: bool, amount: number):\n  width=(wide ? size : 1)\n"),
        "unknown name `size` in `style s`: a bare name here is a parameter (`wide`, `amount`)"
    );
    assert_eq!(
        message("style s(amount: number):\n  width=(amuont * 2)\n"),
        "unknown name `amuont` in `style s`: a bare name here is a parameter (`amount`); did you mean `amount`?"
    );
}

#[test]
fn a_style_keeps_what_its_element_accepts() {
    let styles = "enum Tone = *\"calm\" | \"loud\"
type Box = {
  w: number,
  note: string?,
}
data GAP: number = 4
fn twice(n: number) -> number:
  n * 2
style s(t: Tone, b: Box, w: number?):
  max-width=w  width=twice(b.w)  padding=(GAP + 1)
  opacity=(t == \"loud\" ? 1 : 0.5)
  flex-basis=(b.w > 2 ? \"auto\" : 4)
  testId=(b.note ?? \"none\")
  a11y-merge=true
  @media (min-width: 600px):
    width=(b.w * 3)
  when env.reducedMotion:
    opacity=(b.w > 2 ? 1 : 0.25)
style parts(c: string):
  ::backdrop:
    background-color=c
  ::selection:
    background-color=c
";
    for applied in ["", "style=s(\"loud\", Box(w=3, note=none), some(4))"] {
        assert_eq!(refused(styles, applied), [""; 0], "{applied}");
    }
}

#[test]
fn a_link_keeps_the_window_requested_by_its_style() {
    let source = r#"routes nav:
  home "/"
  article "/article"
style open(w: number):
  window="new"  width=w
component App:
  view:
    link "Open" href="/article" style=open(40)
"#;
    let plan = contract::compile(source).unwrap();
    assert!(plan.strings.iter().any(|s| s == "_exact_new"));
}

/// These rows have a value or a name that only the element knows.
#[test]
fn a_style_keeps_a_row_that_only_its_element_reads() {
    for (row, element) in [
        (
            "press=pick(3)",
            "button(\"{n}\", style=s(1))",
        ),
        (
            "zoomLevel=k",
            "my-map(style=s(1), aria-label=\"{n}\")",
        ),
        (
            "draggable=true  dataTransfer=DataTransfer(text=\"a\")",
            "link(\"{n}\", href=\"/a\", style=s(1))",
        ),
        (
            "surface=world(seed=3, tint=color(\"red\"))",
            "canvas(style=s(1), aria-label=\"{n}\")",
        ),
        (
            "-exact-rotor=Rotor(name=\"Sheet\", keys=[\"a\"])",
            "list(style=s(1)):\n        for r in rows key=r:\n          text(r)",
        ),
        (
            "swipeContent=\"word\"  swipeTrailing=SwipeActions(ids=[\"go\"])  overflow-x=\"scroll\"  overflow-y=\"hidden\"  scroll-snap-type=\"x mandatory\"",
            "scroll(style=s(200)):\n        column(id=\"word\", width=200, scroll-snap-align=\"start\"):\n          text(\"{n}\")\n        button(\"Go\", id=\"go\", press=pick(1), scroll-snap-align=\"end\")",
        ),
    ] {
        let source = format!(
            "style s(k: number):\n  {row}  width=k\ncomponent App:\n  state n = 0\n  state rows = [\"a\", \"b\"]\n  action pick(x: number):\n    n = x\n  view:\n    main:\n      {element}\n"
        );
        if let Err(e) = contract::compile(&source) {
            panic!("{row}: {} {}", e.id, e.message);
        }
    }
}
