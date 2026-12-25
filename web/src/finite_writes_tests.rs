fn page(action: &str, press: &str) -> String {
    let (_dir, mut request) = crate::regressions_tests::fixture(&format!(
        r#"type Stats = {{ average: number, label: string }}
type Row = {{ id: number, name: string }}
component App:
  state total = 5
  state count = 1
  state next = 1
  state stats = Stats(average=1, label="")
  state best: Stats? = none
  state rows = [Row(id=0, name="a")]
  state marks = [1]
  state names = ["a"]
  derive share = total / count
  derive shared = Stats(average=total / count, label="")
  action keep(value: Stats):
    stats = value
  action more:
    count = 2
  action run:
    {action}
  view:
    column:
      button "Run" press={press}
      button "More" press=more
      if count > 0:
        text "Counted"
      text `${{share}} ${{shared.average}} ${{stats.average}} ${{best?.average ?? 0}}`
      text `${{next}} ${{rows.length}} ${{marks.length}} ${{names.length}}`
"#
    ));
    request.development = false;
    let site = crate::prepare(&request).unwrap();
    String::from_utf8(site.files["index.html"].to_vec()).unwrap()
}

#[test]
fn only_a_value_that_arithmetic_can_make_infinite_is_checked() {
    let checked = |name| Some(format!("{name:?})"));
    for (action, check) in [
        (
            "stats = Stats(average=total / count, label=\"\")",
            checked("stats"),
        ),
        (
            "stats = stats with { average: stats.average * total }",
            checked("stats"),
        ),
        (
            "best = some(Stats(average=total / count, label=\"\"))",
            checked("best"),
        ),
        (
            "rows = rows.map(row => row with { id: row.id * total })",
            checked("rows"),
        ),
        ("marks = marks.concat([total / count])", checked("marks")),
        ("marks = [sum(marks)]", checked("marks")),
        ("marks = [sqrt(-total)]", checked("marks")),
        ("marks = [exp(total)]", checked("marks")),
        ("marks = [log(total)]", checked("marks")),
        ("marks = [pow(total, count)]", checked("marks")),
        ("marks = [atan2(total, count), cbrt(total)]", None),
        ("stats = shared", checked("stats")),
        (
            "marks = sortBy(marks.concat([total / count]), n => n)",
            checked("marks"),
        ),
        (
            "stats = count > 0 ? Stats(average=total / count, label=\"\") : stats",
            checked("stats"),
        ),
        // A finite number stays finite here.
        ("stats = stats with { average: stats.average + 1 }", None),
        ("stats = stats with { average: stats.average / 2 }", None),
        ("marks = marks.map(mark => mark * (-1))", None),
        // The page checks each of these numbers before the write.
        (
            "rows = rows.concat([Row(id=next, name=\"b\")])\n    next = next + total",
            None,
        ),
        ("stats = Stats(average=share, label=\"\")", None),
        // Arithmetic gives the bound or the key, not a number in the list.
        ("rows = rows.slice(0, total / count)", None),
        ("rows = sortBy(rows, row => row.id * total)", None),
        // The result of the arithmetic is a condition or a text.
        ("rows = rows.filter(row => row.id % count == 0)", None),
        (
            "stats = stats with { label: (total / count).toString() }",
            None,
        ),
        ("names = names.concat([(total / count).toString()])", None),
    ] {
        let html = page(action, "run");
        // The page also checks its own derive, `shared`.
        let slots = ["stats", "best", "rows", "marks", "names"];
        let stored = slots.map(|name| format!("{name:?})"));
        let found = stored.iter().any(|check| html.contains(check));
        assert_eq!(found, check.is_some(), "{action}");
        if let Some(check) = check {
            assert!(html.contains(&check), "{action}");
        }
    }
    let argument = page(
        "count = 1",
        "keep(Stats(average=total / count, label=\"\"))",
    );
    assert!(argument.contains(r#""value")"#));
    let finite = page("count = 1", "keep(Stats(average=total, label=\"\"))");
    assert!(!finite.contains(r#""value")"#));
}

#[test]
fn only_a_computed_number_that_a_component_receives_brings_the_check() {
    for (ty, bound, checked) in [
        ("number", "1 / count", true),
        ("string", "(1 / count).toString()", false),
        ("Stats", "Stats(average=1 / count)", false),
        ("number", "count", false),
    ] {
        let (_dir, mut request) = crate::regressions_tests::fixture(&format!(
            r#"type Stats = {{ average: number }}
component App:
  state count = 1
  state pressed = false
  action keep(value: {ty}):
    pressed = true
  view:
    column:
      Press(name="One", hit=keep({bound}))
      Press(name="Two", hit=keep({bound}))
      text `${{pressed.toString()}}`

component Press
  props
    name: string
    hit: action()
  view
    button name press=hit
"#
        ));
        request.development = false;
        let site = crate::prepare(&request).unwrap();
        let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
        assert_eq!(html.contains("finite(("), checked, "{ty} {bound}");
        assert_eq!(html.contains("function finite("), checked, "{ty} {bound}");
    }
}

#[test]
fn a_route_that_checks_a_number_defines_the_check_or_takes_it_from_the_session() {
    let more: String = (0..8)
        .map(|i| format!("  extra{i} \"/extra{i}/:value{i}\" render=request\n"))
        .collect();
    let (_dir, mut request) = crate::regressions_tests::fixture(&format!(
        r#"type Stats = {{ average: number }}
routes nav:
  home "/" render=build
  item "/items/:id" render=request
{more}
component App:
  state count = 1
  state label = ""
  action keep(value: Stats):
    label = value.average.toString()
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=top(nav).id.toString() navigate=follow:
      link href=path("item", "one"):
        text "Open"
      if top(nav).name == "item":
        button "Hit" press=keep(Stats(average=sum([count])))
        Badge(x=1 / count)
        Badge(x=2 / count)
      text label

component Badge
  props
    x: number
  view
    text `${{x}}`
"#
    ));
    request.development = false;
    let site = crate::prepare(&request).unwrap();
    let mut templates = 0;
    for (name, file) in &site.files {
        let text = String::from_utf8_lossy(file);
        if name.starts_with("regions/") && text.contains("$finite(") {
            let taken = text
                .split("}=$c")
                .next()
                .is_some_and(|names| names.contains("finite,"));
            assert!(taken || text.contains("function finite("), "{name}");
            templates += 1;
        }
    }
    assert!(templates > 0);
}
