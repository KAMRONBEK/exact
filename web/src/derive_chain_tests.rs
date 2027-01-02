//! A derive that reads the one before it twice doubles in print at each link. A build holds each
//! derive once, whether the page is published or refused. A check of a style reads it once too.
use crate::component_factories::component_dom;
use crate::expr::component_derives::REPEATED;
use crate::expr_tests::{build, days::BUILD_ROUTE, engine, pages};
use crate::plan::Plan;
use crate::regressions_tests::{fixture, refused};

// Long enough to pass each bound, and short enough that a build without them ends.
const LINKS: usize = 14;
const PROBED: usize = 20;

fn chain(links: usize, first: &str, link: impl Fn(String) -> String) -> String {
    chain_of("d", links, first, link)
}

fn chain_of(name: &str, links: usize, first: &str, link: impl Fn(String) -> String) -> String {
    let link = |i| {
        format!(
            "  derive {name}{i} = {}\n",
            link(format!("{name}{}", i - 1))
        )
    };
    let links = (2..=links).map(link).collect::<String>();
    format!("  derive {name}1 = {first}\n{links}")
}

fn doubled(links: usize) -> String {
    chain(links, "n + n", |before| format!("{before} + {before}"))
}

#[test]
fn a_refusal_names_its_resource_after_a_long_chain_of_derives() {
    let source = format!(
        r#"type Post = {{ id: number, title: string }}
source posts(after: number) -> Post[]:
  url "https://api.example/posts?after={{after}}"
routes nav:
  home "/" render=build
  about "/about" render=build
component App:
  state n: number = 1
{}  resource latest = posts(d{PROBED}) as shape Post[] else empty()
  resource other = undeclared(n) as shape Post[] else empty()
  action more:
    n = n + 1
  view:
    column:
      button "More" press=more
      for p in latest key=p.id:
        text p.title
      for p in other key=p.id:
        text p.title
"#,
        doubled(PROBED)
    );
    let plan = contract::compile(&source).unwrap();
    let plan = Plan::new(&plan);
    let latest = plan.resource(exact_plan::ResourcesId(0));
    let stopped = crate::resource::sources::refusal(&plan, latest).unwrap();
    assert!(stopped.contains("than the build can check"), "{stopped}");

    let (_temp, mut request) = fixture(&source);
    request.development = false;
    let refusal = refused(&request, "App source undeclared needs a carrier");
    let line = refusal.range.unwrap().line as usize;
    let line = source.lines().nth(line - 1).unwrap();
    assert!(line.starts_with("  resource other"), "{line}");
}

#[test]
fn a_page_holds_each_derive_of_a_long_chain_once() {
    let ids = ["value".to_owned()];
    let mut published = Vec::new();
    let mut expected = Vec::new();
    for (first, link) in [
        ("n + n", "{} + {}"),
        ("n > 0 ? n : 2", "{} > 90 ? {} : {} + 1"),
    ] {
        let chain = chain(LINKS, first, |before| link.replace("{}", &before));
        for route in ["", BUILD_ROUTE] {
            let source = format!(
                r#"{route}component App:
  state n: number = 1
{chain}  action more:
    n = n + 1
  view:
    column:
      button "More" press=more testId="run"
      text `${{d{LINKS}}}` testId="value"
"#
            );
            let html = build(&source).unwrap();
            assert!(html.len() < 20_000, "{} bytes", html.len());
            let value = |source: &str| engine(source, &ids)["value"].clone();
            let pressed = value(&source.replace("number = 1", "number = 2"));
            // The small DOM has no history, which a routed page reads.
            if route.is_empty() {
                component_dom::run(
                    &component_dom::extract_scripts(&html),
                    &format!(
                        "buttons(root)[0].onclick(ev());if(!walk(root).includes('{pressed}'))throw Error(walk(root));"
                    ),
                );
            }
            expected.push(value(&source));
            published.push(html);
        }
    }
    for (page, value) in pages(&published, &ids).iter().zip(&expected) {
        assert_eq!(&page["value"], value);
    }
}

#[test]
fn the_witness_leaves_out_a_body_that_repeats_its_derives() {
    // A conjunction prints its first operand once, however many tests follow it.
    let tests = (0..24).map(|i| format!("d1 != {i}")).collect::<Vec<_>>();
    let source = format!(
        "component App:\n  state n: number = 1\n{}  derive all = {}\n  view:\n    text \"Static\"\n",
        doubled(LINKS),
        tests.join(" && ")
    );
    let plan = contract::compile(&source).unwrap();
    let witness = crate::witness::build_witness(&plan, b"", "");
    let recorded = |name: &str| witness.bodies.iter().any(|body| body.body == name);
    let left_out = |name: &str| witness.unvalidated.iter().any(|body| body == name);
    for name in ["derive d8", "derive all"] {
        assert!(recorded(name) && !left_out(name), "{name}: {witness:?}");
    }
    let last = format!("derive d{LINKS}");
    assert!(left_out(&last) && !recorded(&last));
}

#[test]
fn sharing_witness_expressions_respects_the_depth_limit() {
    let links = chain(34, "n + 1", |before| format!("{before} + 1"));
    let source = format!("component App:\n  state n = 1\n{links}  view:\n    text \"Static\"\n");
    let plan = contract::compile(&source).unwrap();
    let witness = crate::witness::build_witness(&plan, b"", "");
    assert_eq!(witness.unvalidated, ["derive d34"]);
}

#[test]
fn a_chain_of_locals_or_checked_strings_stays_bounded() {
    let locals = (2..=LINKS).map(|i| format!("    let l{i} = l{0} + l{0}\n", i - 1));
    let source = format!(
        "component App:\n  state n: number = 1\n  state s: string = \"\"\n{}  action more:\n    let l1 = n + n\n{}    n = l{LINKS}\n  view:\n    button \"More\" press=more\n",
        chain(LINKS, "`${s}${s}`", |before| format!("`${{{before}}}${{{before}}}`")),
        locals.collect::<String>()
    );
    let plan = contract::compile(&source).unwrap();
    let plan = Plan::new(&plan);
    let last = plan.derives.last().unwrap().body;
    let action = plan.actions.last().unwrap().body;
    for refusal in [
        crate::lowering::lower(&plan, last).err(),
        crate::lowering::parameters(&plan, action, &[]).err(),
    ] {
        assert_eq!(refusal.as_deref(), Some(crate::lowering::REPEATS));
    }
}

const CHAINS: [usize; 3] = [15, 30, 200];

/// A page whose width, colour, text, branch and rows read the last of `links` derives.
/// The chain is 0 while `cur` is "home", and more than 0 while it is "shop".
fn conditions(routed: bool, links: usize) -> String {
    let (routes, state, go) = if routed {
        (
            "routes nav:\n  home \"/\" render=build\n  shop \"/shop\" render=build\n",
            "  derive cur = top(nav).name\n",
            "a href=\"/shop\" testId=\"go\":\n        text \"Shop\"",
        )
    } else {
        (
            "",
            "  state cur = \"home\"\n  action go:\n    cur = \"shop\"\n",
            "button \"Shop\" press=go testId=\"go\"",
        )
    };
    let twice = |before| format!("{before} + {before}");
    let changing = chain(links, "cur == \"shop\" ? 1 : 0", twice);
    let constant = chain_of("c", links, "1", twice);
    // Both keep their first value. The small-stack test covers longer optional chains.
    let compared = chain_of("e", links, "cur == \"shop\"", |before| {
        format!("({before} == {before}) == {before}")
    });
    let optional = links.min(30);
    let options = chain_of(
        "o",
        optional,
        "cur == \"shop\" ? some(120) : none",
        |before| format!("({before} ?? 0) > ({before} ?? 1) ? none : {before}"),
    );
    format!(
        r##"{routes}component App:
{state}{changing}{constant}{compared}{options}  derive yes = d{links} > 0 && c{links} > 1
  view:
    column align-items="start":
      {go}
      view width=(d{links} > 0 ? 120 : 80) height=10 testId="width"
      view width=(cur == "shop" && c{links} > 1 ? 120 : 80) height=10 testId="fixed"
      view width=(e{links} ? 120 : 80) height=10 testId="compared"
      view width=(o{optional} ?? 80) height=10 testId="optional"
      text (d{links} > 0 ? "yes" : "no") color=(yes ? "#ff0000" : "#0000ff") testId="text"
      if d{links} > 0:
        text "open" testId="branch"
      for x in [1, 2] key=x:
        view width=(d{links} > x ? 120 : 80) height=10 testId="row"
"##
    )
}

/// A page shares a component whose chain is this short. It writes the others out at each call.
const SHARED: usize = 14;
const COMPONENT_CHAINS: [usize; 3] = [SHARED, 30, 90];

/// A page that calls one component twice. Its styles, text, branch, rows and action read the last
/// of `links` derives, which is 0 while `cur` is "home" and grows with `base` while it is "shop".
/// The action `fail` reads a chain that traps, and so does a branch that is never taken.
fn component_chain(links: usize) -> String {
    let twice = |before| format!("{before} + {before}");
    let changing = chain(links, "cur == \"shop\" ? base : 0", twice);
    let trapping = chain_of("t", links, "1 % (base - base)", twice);
    let optional = links.min(30);
    let options = chain_of(
        "o",
        optional,
        "cur == \"shop\" ? some(120) : none",
        |before| format!("({before} ?? 0) > ({before} ?? 1) ? none : {before}"),
    );
    format!(
        r##"component App:
  state cur = "home"
  action go:
    cur = "shop"
  view:
    column align-items="start":
      button "Shop" press=go testId="go"
      Chain(cur=cur, base=1)
      Chain(cur=cur, base=3)

component Chain:
  props:
    cur: string
    base: number
  state kept = 0
{changing}{trapping}{options}  action keep:
    kept = d{links} + d{links}
  action fail:
    kept = t{links}
  view:
    column align-items="start":
      button "Keep" press=keep testId="keep"
      button "Fail" press=fail testId="fail"
      text `${{kept}}` testId="kept"
      view width=(d{links} > 0 ? 120 : 80) height=10 testId="width"
      text `${{o{optional} ?? 80}}` testId="optional"
      text `${{d{links}}}` color=(d{links} > 0 ? "#ff0000" : "#0000ff") testId="text"
      if d{links} > 0:
        text "open" testId="branch"
      if base == 2:
        text `${{t{links}}}`
      for x in [1, 2] key=x:
        view width=(d{links} > x ? 120 : 80) height=10 testId="row"
"##
    )
}

/// The stack that `exact` has, which a debug build needs for the longest chain.
fn on_the_program_stack<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new().stack_size(8 << 20);
        thread.spawn_scoped(scope, work).unwrap().join().unwrap()
    })
}

fn tabs(count: usize) -> String {
    fn balanced(parts: &[String], op: &str) -> String {
        if let [part] = parts {
            return part.clone();
        }
        let (a, b) = parts.split_at(parts.len() / 2);
        format!("({} {op} {})", balanced(a, op), balanced(b, op))
    }
    let rows = (0..count)
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let guards = (0..count)
        .map(|i| format!("(mayAct && x == {i})"))
        .collect::<Vec<_>>();
    // Stay within the component's limit on repeated reads.
    let tests = (2..=count.min(200))
        .map(|i| format!("chosen < {i}"))
        .collect::<Vec<_>>();
    let guards = balanced(&guards, "||");
    let tests = balanced(&tests, "&&");
    format!(
        r##"type User = {{ signedIn: bool, verified: bool }}
routes nav:
  home "/" render=build
  shop "/shop" render=build
  profile "/profile" render=build
component App:
  state user = User(signedIn=true, verified=false)
  action toggle:
    user = User(signedIn=true, verified=!user.verified)
  view:
    column:
      button "Toggle" press=toggle
      Tabs(person=user):
        text top(nav).name
      Tabs(person=user):
        text "Other"
component Tabs(person: User):
  slot
  derive mayAct = person.signedIn && person.verified
  derive tabs = [{rows}].filter(x => x > 0 || {guards}).map(x => mayAct ? x : x + 1)
  derive chosen = tabs.at(0) ?? 1
  derive selected = chosen == 0 && {tests}
  view:
    column:
      children
      text "Tab" color=(selected ? "#ff0000" : "#0000ff") testId="tab"
"##
    )
}

#[test]
fn shared_tabs_have_two_colours() {
    for count in [40, 400] {
        let (_temp, mut request) = fixture(&tabs(count));
        request.development = false;
        let built = on_the_program_stack(|| crate::build(&request));
        assert!(built.findings.is_empty(), "{built:?}");
        let page = std::fs::read_to_string(request.out.join("index.html")).unwrap();
        assert!(page.matches(".filter(").count() <= 2);
    }
}

/// Publishes the pages that `web/tests/baked-guards-browser.test.mjs` opens.
pub(crate) fn publish_conditions(root: &std::path::Path) {
    for count in [4, 40, 400] {
        let source = tabs(count).replace("selected ?", "mayAct && selected ?");
        let (_temp, mut request) = fixture(&source);
        request.development = false;
        request.out = root.join("tabs").join(count.to_string());
        let built = on_the_program_stack(|| crate::build(&request));
        assert!(built.findings.is_empty(), "{built:?}");
    }
    for (mode, development) in [("release", false), ("development", true)] {
        for links in COMPONENT_CHAINS {
            let (_temp, mut request) = fixture(&component_chain(links));
            request.development = development;
            request.out = root.join("component").join(mode).join(links.to_string());
            let built = on_the_program_stack(|| crate::build(&request));
            assert!(built.findings.is_empty(), "{mode} {links}: {built:?}");
        }
    }
    for (kind, routed) in [("routed", true), ("local", false)] {
        for (mode, development) in [("release", false), ("development", true)] {
            for links in CHAINS {
                let (_temp, mut request) = fixture(&conditions(routed, links));
                request.development = development;
                request.out = root.join(kind).join(mode).join(links.to_string());
                let built = on_the_program_stack(|| crate::build(&request));
                assert!(
                    built.findings.is_empty(),
                    "{kind} {mode} {links}: {built:?}"
                );
            }
        }
    }
}

#[test]
fn a_style_reads_a_long_chain_of_derives_once() {
    for routed in [true, false] {
        let sizes = CHAINS.map(|links| {
            let (_temp, mut request) = fixture(&conditions(routed, links));
            request.development = false;
            let built = on_the_program_stack(|| crate::build(&request));
            assert!(built.findings.is_empty(), "{routed} {links}: {built:?}");
            let files = std::fs::read_dir(&request.out).unwrap();
            files
                .map(|file| file.unwrap().metadata().unwrap().len())
                .sum::<u64>()
        });
        let [short, _, long] = sizes;
        let links = (CHAINS[2] - CHAINS[0]) as u64;
        assert!(long - short < 200 * links, "{routed}: {sizes:?}");
    }
}

#[test]
fn a_shared_component_holds_each_derive_of_a_long_chain_once() {
    let publish = |repeated, development, links| {
        let (_temp, mut request) = fixture(&component_chain(links));
        request.development = development;
        on_the_program_stack(|| {
            REPEATED.set(repeated);
            let built = crate::build(&request);
            assert!(built.findings.is_empty(), "{links}: {built:?}");
        });
        let html = std::fs::read_to_string(request.out.join("index.html")).unwrap();
        assert_eq!(html.contains("function _c0("), links <= SHARED, "{links}");
        html.len()
    };
    let short = publish(true, false, 9);
    assert!(short > 2 * publish(false, false, 9), "{short}");
    for development in [false, true] {
        let sizes = COMPONENT_CHAINS.map(|links| publish(false, development, links));
        let [first, _, last] = sizes;
        let links = COMPONENT_CHAINS[2] - COMPONENT_CHAINS[0];
        assert!(last < first + 300 * links, "{development}: {sizes:?}");
        assert!(first < 60_000, "{development}: {sizes:?}");
    }
}

/// The style joins two halves that test the same condition. Only "pointer" and "progress" are
/// cursors, so the build must see that the halves take the same arm.
#[test]
fn a_component_knows_a_long_condition_from_its_written_out_form() {
    let long = format!("size > ({})", vec!["size * size"; 24].join(" + "));
    let not = format!("!({long})");
    for (derive, first, second) in [
        (&long, "value", format!("({long})")),
        (&not, "value", format!("!({long})")),
        (&not, "!value", format!("({long})")),
    ] {
        let source = format!(
            r#"component App:
  state size = 1
  action next:
    size = size + 1
  view:
    column:
      button "Next" press=next
      Pointer(size=size)
      Pointer(size=size + 1)

component Pointer:
  props:
    size: number
  derive value = {derive}
  view:
    column:
      text `${{value}} ${{value}}`
      view cursor=`${{{first} ? "point" : "progress"}}${{{second} ? "er" : ""}}`
"#
        );
        for development in [false, true] {
            let (_temp, mut request) = fixture(&source);
            request.development = development;
            let built = on_the_program_stack(|| crate::build(&request));
            assert!(
                built.findings.is_empty(),
                "{first}, {development}: {built:?}"
            );
            let html = std::fs::read_to_string(request.out.join("index.html")).unwrap();
            assert!(html.contains("const g01"), "{first}, {development}");
        }
    }
}

#[test]
fn a_component_style_tests_a_long_chain_of_derives() {
    for (first, link, test) in [
        ("on", "({} == {}) == {}", "{}"),
        ("on ? 1 : 0", "{} > 90 ? {} : {} + 1", "{} > 1"),
        (
            "on ? some(120) : none",
            "({} ?? 0) > ({} ?? 1) ? none : {}",
            "({} ?? 0) > 3",
        ),
    ] {
        let links = chain(SHARED, first, |before| link.replace("{}", &before));
        let test = test.replace("{}", &format!("d{SHARED}"));
        let source = format!(
            r#"component App:
  state on = false
  action flip:
    on = !on
  view:
    column:
      button "Flip" press=flip
      Box(on=on, size=10)
      Box(on=on, size=20)

component Box:
  props:
    on: bool
    size: number
{links}  view:
    column:
      view width=({test} ? 120 : 80) height=size
"#
        );
        let (_temp, mut request) = fixture(&source);
        request.development = false;
        let built = on_the_program_stack(|| crate::build(&request));
        assert!(built.findings.is_empty(), "{first}: {built:?}");
        let html = std::fs::read_to_string(request.out.join("index.html")).unwrap();
        assert!(html.len() < 10_000, "{first}: {} bytes", html.len());
    }
}

#[test]
fn a_style_reads_a_constant_that_traps_as_a_call() {
    // The first divides by zero, and the second grows past the largest number.
    for (first, operator) in [("1 % 0", '+'), ("10", '*')] {
        let chain = chain(30, first, |before| format!("{before} {operator} {before}"));
        let source = format!(
            r#"component App:
  state on = false
{chain}  action flip:
    on = !on
  view:
    column:
      button "Flip" press=flip
      view width=(on && d30 > 1 ? 120 : 80) height=10
"#
        );
        let (_temp, request) = fixture(&source);
        let built = on_the_program_stack(|| crate::build(&request));
        assert!(built.findings.is_empty(), "{first}: {built:?}");
    }
}

#[test]
fn too_many_alternatives_name_the_value_that_has_them() {
    let states = (0..30)
        .map(|i| format!("  state b{i} = false\n"))
        .collect::<String>();
    let writes = (0..30)
        .map(|i| format!("    b{i} = !b{i}\n"))
        .collect::<String>();
    // Each link adds a test and two texts, so the last has 2^30 different texts.
    let links = (1..30)
        .map(|i| {
            format!(
                "  derive size{i} = `${{size{}}}${{b{i} ? \"0\" : \"1\"}}`\n",
                i - 1
            )
        })
        .collect::<String>();
    let source = format!(
        "component App:\n{states}  derive size0 = b0 ? \"1\" : \"2\"\n{links}  derive box = size29\n  action next:\n{writes}  view:\n    column:\n      button \"Next\" press=next\n      view width=(b0 ? 80 : 120)\n      view background-color=box\n"
    );
    let (_temp, request) = fixture(&source);
    let why = "more combinations of alternatives than the build can check";
    let refusal = on_the_program_stack(|| refused(&request, why));
    let (name, _) = refusal.message.split_once(" has ").unwrap();
    assert!(name.starts_with("`size"), "{}", refusal.message);
    let actual = refusal.actual.unwrap();
    assert!(
        actual.contains("`background-color` → `box` → `size29`"),
        "{actual}"
    );
    let line = refusal.range.unwrap().line as usize;
    assert!(source
        .lines()
        .nth(line - 1)
        .unwrap()
        .contains("background-color=box"));
}

#[test]
fn optional_width_on_a_small_stack() {
    let links = chain(300, "on ? some(120) : none", |p| {
        format!("({p} ?? 0) > ({p} ?? 1) ? none : {p}")
    });
    let source = format!(
        r#"component App:
  state on = false
  action flip:
    on = !on
{links}  view:
    column:
      button "Flip" press=flip
      view width=(d300 ?? 80) height=10
"#
    );
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || {
            let html = build(&source).unwrap();
            assert!(html.contains("width:80px;") && html.contains("width:120px;"));
            assert!(html.len() < 100_000);
        })
        .unwrap()
        .join()
        .unwrap();
}
