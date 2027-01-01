//! A derive that reads the one before it twice doubles in print at each link. A build holds each
//! derive once, whether the page is published or refused.
use crate::component_factories::component_dom;
use crate::expr_tests::{build, days::BUILD_ROUTE, engine, pages};
use crate::plan::Plan;
use crate::regressions_tests::{fixture, refused};

// Long enough to pass each bound, and short enough that a build without them ends.
const LINKS: usize = 14;
const PROBED: usize = 20;

fn chain(links: usize, first: &str, link: impl Fn(String) -> String) -> String {
    let links = (2..=links).map(|i| format!("  derive d{i} = {}\n", link(format!("d{}", i - 1))));
    format!("  derive d1 = {first}\n{}", links.collect::<String>())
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
    assert!(stopped.contains("work budget"), "{stopped}");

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
