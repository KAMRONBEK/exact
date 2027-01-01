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
fn only_the_callback_receiving_the_quotient_checks_its_number() {
    let forwarded = r#"      Pair(divisor=count, first=computed, second=literal)
      Pair(divisor=count + 1, first=computed, second=literal)"#;
    let direct = r#"      Press(value=1 / count, hit=computed)
      Press(value=7, hit=literal)"#;
    for (buttons, next) in [(forwarded, "count + 1"), (forwarded, "0"), (direct, "0")] {
        let (_dir, mut request) = crate::regressions_tests::fixture(&format!(
            r#"component App:
  state count = 2
  state saved = 0
  action computed(quotient: number):
    saved = quotient
  action literal(constant: number):
    saved = constant
  action next:
    count = {next}
  view:
    column:
{buttons}
      button "Next" press=next
      text saved.toString()

component Pair(divisor: number, first: action(number), second: action(number)):
  view:
    column:
      Press(value=1 / divisor, hit=first)
      Press(value=7, hit=second)

component Press(value: number, hit: action(number)):
  action submit:
    hit(value)
  view:
    button "Go" press=submit
"#
        ));
        request.development = false;
        let site = crate::prepare(&request).unwrap();
        let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
        assert!(html.contains(r#""quotient")"#), "{buttons}");
        assert!(!html.contains(r#""constant")"#), "{buttons}");
    }
}

#[test]
fn arithmetic_in_a_component_argument_adds_a_check_only_where_an_action_receives_it() {
    for (label, derive, shown, sent, checked) in [
        ("1 / count", "", "label", "3", false),
        ("1 / count", "", "label", "label", true),
        ("sum(marks)", "", "label", "3", false),
        ("sum(marks)", "", "label", "label", true),
        ("1 / count", "label > 0 ? label : 0", "shown", "3", false),
        ("1 / count", "label > 0 ? label : 0", "shown", "shown", true),
        ("1 / count", "[label]", "shown.length", "3", false),
        (
            "1 / count",
            "[label]",
            "shown.length",
            "shown.at(0) ?? 0",
            true,
        ),
    ] {
        let derive = match derive {
            "" => String::new(),
            body => format!("  derive shown = {body}\n"),
        };
        let (_dir, mut request) = crate::regressions_tests::fixture(&format!(
            r#"component App:
  state count = 2
  state marks = [1, 2]
  action set(value: number):
    count = value
  view:
    column:
      Press(label={label}, hit=set)
      Press(label=7, hit=set)
      text marks.length.toString()

component Press(label: number, hit: action(number)):
{derive}  view:
    button ({shown}).toString() press=hit({sent})
"#
        ));
        request.development = false;
        let site = crate::prepare(&request).unwrap();
        let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
        let found = html.contains("function finite(");
        assert_eq!(found, checked, "{label} {derive} {sent}");
    }
}

#[test]
fn cached_derives_check_only_possible_numbers() {
    let (_dir, mut request) = crate::regressions_tests::fixture(
        r#"type Label = { title: string, count: number }
routes nav:
  home "/" render=build
  notfound render=build
component App:
  state count = 64
  state selected = 0
  state label = ""
  action advance:
    selected = (selected + 1) % count
  view:
    main:
      input bind=label aria-label="Prefix"
      button "Next" press=advance
      for i in range(min(count, 64)) key=i:
        Entry(position=i, chosen=i == selected, prefix=label)
component Entry(position: number, chosen: bool, prefix: string):
  derive title = `Item ${position} ${prefix}`
  derive ready = chosen && prefix != ""
  derive info = Label(title=title, count=position)
  derive labels = [info.title]
  derive maybe = chosen ? some(position / prefix.length) : none
  derive share = position / prefix.length
  view:
    text `${title} ${title} ${ready} ${ready} ${share} ${share} ${info.count} ${labels.length} ${maybe ?? 0}`
"#,
    );
    request.development = false;
    let site = crate::prepare(&request).unwrap();
    let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
    assert!(html.contains("derived("));
    for (name, checked) in [
        ("title", false),
        ("ready", false),
        ("info", false),
        ("labels", false),
        ("maybe", true),
        ("share", true),
    ] {
        // The published name of a component's derive ends in `#` and a number.
        assert_eq!(html.contains(&format!(",\"{name}#")), checked, "{name}");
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

#[test]
fn checking_route_writes_reuses_the_parent_links() {
    use super::*;
    let mut counts = Vec::new();
    for routes in [12, 96] {
        let source = crate::many_routes_tests::site(routes, true).replace(
            "  action add:",
            "  state marks = [1]\n  action add:\n    marks = [pow(n, n)]",
        );
        let compiled = contract::compile(&source).unwrap();
        let plan = Plan::new(&compiled);
        let visits = &plan.facts.publication_work.arm_visits;
        visits.set(0);
        assert_eq!(reached(&plan).unwrap().len(), 1);
        counts.push(visits.get());
    }
    assert_eq!(counts, [0, 0]);
}

/// Children of a call read the rows around the call at every depth, also when that call is itself
/// among the children of another.
#[test]
fn nested_children_read_the_rows_around_their_calls() {
    use super::*;
    let source = r#"component App:
  state rows = [1, 2]
  view:
    column:
      for a in rows key=a:
        Outer():
          for b in rows key=b:
            Outer():
              Outer():
                for c in rows key=c:
                  if c > a:
                    Outer():
                      text (a + b + c).toString()
              text (a + b).toString()
          Outer():
            text a.toString()
      Outer():
        Outer():
          text "Top"

component Outer:
  slot
  view:
    column:
      for n in [1, 2] key=n:
        Inner():
          children
      Inner():
        children

component Inner:
  slot
  view:
    column:
      if true:
        children
"#;
    let compiled = contract::compile(source).unwrap();
    let plan = Plan::new(&compiled);
    let graph = Graph::new(&plan).unwrap();
    let (mut fills, mut deepest) = (0, 0);
    for id in (0..plan.arms.len()).map(|id| exact_plan::ArmsId(id as u32)) {
        let path = plan.lexical_arms(Some(id));
        fills += usize::from(plan.fill_call(id).is_some());
        deepest = deepest.max(path.len());
        for depth in 0..path.len() + 2 {
            let arm = path.get(depth);
            let arm = arm.map_or(graph.clean, |(arm, _)| graph.arms + arm.0 as usize);
            assert_eq!(
                graph.frame_at(graph.scope(Some(id)), depth),
                arm,
                "{id:?} {depth}"
            );
        }
    }
    assert!(fills >= 8 && deepest >= 4);
}

#[test]
fn a_send_of_text_and_a_literal_needs_no_check_even_when_the_action_divides() {
    let (_dir, mut request) = crate::regressions_tests::fixture(
        r#"component App:
  state count = 10
  mutation saved as shape string
  action run(d: number):
    count = count / d
    send saved = save("note", 17)
  view:
    column:
      button "Run" press=run(2)
      text count
      text match saved { case some(s) => s, case none => "idle" }
"#,
    );
    std::fs::write(
        request.app.join("app.ts"),
        "export function save(s: string, n: number) { return s; }",
    )
    .unwrap();
    request.development = false;
    let site = crate::prepare(&request).unwrap();
    let page = std::str::from_utf8(&site.files["index.html"]).unwrap();
    assert!(page.contains("NonFiniteValue"));
    assert!(!page.contains("args.forEach(finite)"));
    assert!(!page.contains("finite(17)"));
}
