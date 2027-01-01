//! A derive that reads the one before it twice doubles in print at each link. A build holds each
//! derive once, whether the page is published or refused. A check of a style reads it once too.
use crate::component_factories::component_dom;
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
    // Both keep their first value. A debug build has no stack for 200 optional values.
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

/// The stack that `exact` has, which a debug build needs for the longest chain.
fn on_the_program_stack<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new().stack_size(8 << 20);
        thread.spawn_scoped(scope, work).unwrap().join().unwrap()
    })
}

/// Publishes the pages that `web/tests/baked-guards-browser.test.mjs` opens.
pub(crate) fn publish_conditions(root: &std::path::Path) {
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
                "  derive size{i} = `${{size{}}}${{b{i} ? \" \" : \"  \"}}`\n",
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
    let line = refusal.range.unwrap().line as usize;
    assert!(source
        .lines()
        .nth(line - 1)
        .unwrap()
        .contains("background-color=box"));
}
