//! What a build does for each route of a large site, and for a view that no route shows.
use crate::regressions_tests::fixture;

/// A site whose routes each show a page of their own, in one chain of conditions. With `live`,
/// each page also lists live posts and has a button.
pub(crate) fn site(routes: usize, live: bool) -> String {
    use std::fmt::Write;
    let mut source = String::from("type Post = { id: number, title: string }\n");
    if live {
        source.push_str("source posts() -> Post[]:\n  url \"https://api.example/posts\"\n");
    }
    source.push_str("routes nav:\n  p0 \"/\" render=build\n");
    for i in 1..routes {
        writeln!(source, "  p{i} \"/p{i}\" render=build").unwrap();
    }
    source.push_str("component App:\n");
    if live {
        source.push_str("  resource latest = posts() as shape Post[] else empty()\n  state n = 0\n  action add:\n    n = n + 1\n");
    }
    source.push_str("  view:\n    main:\n");
    for i in 0..routes {
        let next = (i + 1) % routes;
        let next = if next == 0 {
            "/".into()
        } else {
            format!("/p{next}")
        };
        write!(
            source,
            "      {} top(nav).name == \"p{i}\":\n        column:\n          h1 \"Page {i}\"\n          text \"Text of page {i}\"\n          link \"Next\" href=\"{next}\"\n",
            if i > 0 { "elif" } else { "if" }
        )
        .unwrap();
        if live {
            source.push_str("          button `${n}` press=add\n          for p in latest key=p.id:\n            text p.title\n");
        }
    }
    source
}

/// The steps from arm to arm in a build of the site on one thread, for each page and route, and
/// the walks over everything its pages reach.
fn work(routes: usize, live: bool) -> (usize, usize) {
    let (_temp, mut request) = fixture(&site(routes, live));
    request.development = false;
    let mut census = crate::census::Census::default();
    std::rc::Rc::get_mut(&mut census.publication_work)
        .unwrap()
        .available_threads = Some(1);
    crate::prepare_recorded(&request, &mut census).unwrap();
    let work = &census.publication_work;
    (
        work.arm_visits.get() / (routes * routes),
        work.reach_walks.get(),
    )
}

/// The view of the last route in a chain stands inside an arm of every other route.
#[test]
fn a_page_visits_each_arm_as_often_however_long_the_chain_of_routes_is() {
    for live in [false, true] {
        let (few, walks) = work(12, live);
        let (many, more_walks) = work(36, live);
        assert!(
            many <= few + few / 4,
            "live {live}: {few} steps, then {many}"
        );
        assert_eq!((walks, more_walks), (1, 1), "live {live}");
    }
}

/// The nodes, action bodies and records that a build reads, for each route, for what every page
/// asks about the app. With `apart`, each page finds the answers for itself. The pages have
/// buttons and no live data: a document that reads its own data has a plan of its own (`page_data`).
fn shared_visits(routes: usize, apart: bool) -> usize {
    let source = site(routes, true)
        .replace(
            "  resource latest = posts() as shape Post[] else empty()\n",
            "",
        )
        .replace(
            "          for p in latest key=p.id:\n            text p.title\n",
            "",
        );
    let (_temp, mut request) = fixture(&source);
    request.development = false;
    let mut census = crate::census::Census::default();
    let work = std::rc::Rc::get_mut(&mut census.publication_work).unwrap();
    work.available_threads = Some(1);
    work.rebuild_view_index = apart;
    crate::prepare_recorded(&request, &mut census).unwrap();
    census.publication_work.shared_visits.get() / routes
}

#[test]
fn the_pages_of_an_app_share_what_they_ask_about_all_of_it() {
    let [few, many] = [12, 36].map(|routes| shared_visits(routes, false));
    assert!(
        few > 0 && many <= few + few / 4,
        "{few} visits for each route, then {many}"
    );
    // Without the shared answers the visits grow with the square of the app.
    let [few, many] = [12, 36].map(|routes| shared_visits(routes, true));
    assert!(many > 2 * few, "{few} visits for each route, then {many}");
}

/// A chain of two routes, then `last`.
fn ending(last: &str) -> String {
    format!(
        r#"routes nav:
  home "/" render=build
  about "/about" render=build
component App:
  state n = 0
  action add:
    n = n + 1
  view:
    main:
      if top(nav).name == "home":
        link "About" href="/about"
      elif top(nav).name == "about":
        text "About"
{last}component Missing:
  state m = 0
  action more:
    m = m + 1
  view:
    button `Again ${{m}}` press=more
"#
    )
}

fn built(source: &str) -> (tempfile::TempDir, exact_op::Envelope) {
    let (temp, mut request) = fixture(source);
    request.development = false;
    let envelope = crate::build_unmeasured(&request);
    (temp, envelope)
}

#[test]
fn a_view_that_no_route_shows_is_left_out() {
    for last in [
        "      else:\n        button `Missing ${n}` press=add\n",
        "      else:\n        Missing()\n",
    ] {
        let (temp, envelope) = built(&ending(last));
        assert_eq!(envelope.exit_code, 0, "{last}{:?}", envelope.findings);
        for file in ["index.html", "about/index.html"] {
            let html = std::fs::read_to_string(temp.path().join("site").join(file)).unwrap();
            assert!(
                !html.contains("Missing") && !html.contains("Again"),
                "{html}"
            );
        }
    }
}

/// The build does not evaluate these conditions for each route.
#[test]
fn a_view_that_a_route_might_show_is_refused_at_its_condition() {
    for test in [
        "top(nav).name.length > 20",
        "[\"x\", \"y\"].includes(top(nav).name)",
    ] {
        let source = ending(&format!(
            "      if {test}:\n        button `Missing ${{n}}` press=add\n"
        ));
        let (_temp, envelope) = built(&source);
        let finding = &envelope.findings[0];
        assert!(
            finding
                .message
                .contains(&format!("which routes show the view under `if {test}`")),
            "{finding:?}"
        );
        let line = source.lines().position(|line| line.contains(test));
        let range = finding.range.as_ref().unwrap();
        assert_eq!(range.line as usize, line.unwrap() + 1, "{finding:?}");
    }
}

/// A branch that a literal argument omits is checked on every page, in the routes' order and with
/// its own place, although the check keeps no page. `Mark` is reached only from that branch and
/// `Both` from the published view too. The menu has a script in the head of each published page.
fn check_reports_places(field: bool, shell: bool) {
    const MISSING: &str = "aria-labelledby=\"missing\"";
    let source = |branch: &str, mark: &str, both: &str| {
        let mut source = String::from("routes nav:\n  home \"/\" Home\n");
        for i in 0..20 {
            source += &format!("  page{i} \"/page/{i}\" Page{i}\n");
        }
        source += "component App:\n  view:\n    column:\n      button \"Sort\" popovertarget=\"sort\"\n      column id=\"sort\" role=\"menu\" popover=\"auto\":\n        button \"Name\" role=\"menuitem\"\n      main:\n        outlet\ncomponent Home:\n";
        if field {
            source += "  state draft = \"\"\n  action write(next: string):\n    draft = next\n";
        }
        source += "  view:\n    column:\n";
        if field {
            source +=
                "      textarea aria-label=\"Draft\" markup=\"markdown\" value=draft input=write\n";
        }
        for i in 0..20 {
            source += &format!("      link \"Page {i}\" href=\"/page/{i}\"\n");
        }
        for i in 0..20 {
            source += &format!("component Page{i}:\n  state count = 0\n  action more:\n    count = count + 1\n  view:\n    column:\n      head title=\"Page {i}\"\n      button `{i}: ${{count}}` press=more\n      Both(loading=false, press=more)\n      Item(loading=false, press=more)\n");
        }
        source
            + &format!(
                r#"component Item(loading: bool, press: action):
  provide:
    busy = loading
  view:
    column:
      if loading:
        text "branch" {branch}
        Mark(press=press)
        Both(loading=true, press=press)
      button "Press" press=press
component Mark(press: action):
  view:
    column:
      text "mark" {mark}
      button "Mark" press=press
component Both(loading: bool, press: action):
  provide:
    both = loading
  view:
    column:
      if loading:
        text "both" {both}
      button "Both" press=press
"#
            )
    };
    for development in [true, false] {
        let places = |source: &str| {
            let (_temp, mut request) = crate::regressions_tests::fixture(source);
            request.development = development;
            let manifest = format!(
                r#"{{"app":{{"id":"dev.exact.omitted","name":"Omitted"}},"web_routes":{{"client_shell":{shell}}}}}"#
            );
            std::fs::write(request.app.join("app.json"), manifest).unwrap();
            let result = crate::build(&request);
            let documents = result
                .artifacts
                .iter()
                .filter(|a| a.path.ends_with(".html"));
            assert!(result.exit_code != 0 || documents.count() > 20);
            let places: Vec<_> = (result.findings.iter())
                .map(|d| {
                    assert!(d.message.contains("\"missing\""), "{d:?}");
                    d.range.as_ref().expect("a place in the source").line
                })
                .collect();
            assert_eq!(result.exit_code != 0, !places.is_empty());
            places
        };
        assert!(places(&source("", "", "")).is_empty());
        for (at, text) in ["\"branch\"", "\"mark\"", "\"both\""]
            .into_iter()
            .enumerate()
        {
            let mut seeds = [""; 3];
            seeds[at] = MISSING;
            let source = source(seeds[0], seeds[1], seeds[2]);
            let line = source.lines().position(|l| l.contains(text)).unwrap() + 1;
            let found = places(&source);
            assert!(!found.is_empty(), "{text}, development {development}");
            assert!(
                found.iter().all(|at| *at as usize == line),
                "{text}: {found:?}"
            );
        }
        let all = source(MISSING, MISSING, MISSING);
        let found: std::collections::BTreeSet<_> = places(&all).into_iter().collect();
        assert_eq!(found.len(), 3, "development {development}: {found:?}");
    }
}

#[test]
fn omitted_branches_report_their_own_places() {
    check_reports_places(false, false);
}

#[test]
fn omitted_branches_beside_a_markdown_field_report_their_own_places() {
    check_reports_places(true, false);
}

#[test]
fn omitted_branches_of_a_client_shell_report_their_own_places() {
    check_reports_places(false, true);
}

#[test]
fn large_plans_use_two_workers_for_checks_and_publication() {
    let (_temp, mut request) = fixture(&site(32, false));
    request.development = true;
    let workers = [(true, true), (true, false), (false, true)].map(|(check_only, large)| {
        let mut census = crate::census::Census::default();
        census.check_only = check_only;
        let work = std::rc::Rc::get_mut(&mut census.publication_work).unwrap();
        work.available_threads = Some(8);
        work.large_plan = large;
        crate::prepare_recorded(&request, &mut census).unwrap();
        let threads = census.publication_work.projection_threads.borrow();
        threads.len()
    });
    assert_eq!(workers, [2, 8, 2]);
}

/// The page of `Item` is projected again to keep its early presses. The refusal that this finds
/// leaves the page without a script.
#[test]
fn a_page_refused_when_projected_again_reports_why() {
    let source = r#"routes nav:
  home "/" Home
  item "/item" Item
component App:
  view:
    column id="sort" role="menu" popover="auto":
      outlet
component Home:
  view:
    link "Item" href="/item"
component Item:
  action flip:
  view:
    column:
      head title="Item"
      Field(label="A", loading=false, act=flip)
      Flip(label="B", loading=false, act=flip)
component Flip(label: string, loading: bool, act: action):
  action flip:
  view:
    column:
      if loading:
        text "on"
      else:
        button "b" id="twice" press=flip
component Field(label: string, loading: bool, act: action):
  state typed = "red"
  action more:
  action write(next: string):
  view:
    column:
      button press=more:
        text label
      Flip(label=label, loading=false, act=act)
      input aria-label="Name" value=typed input=write
      button press=more:
        text label
"#;
    let (_temp, mut request) = fixture(source);
    request.development = false;
    let manifest =
        r#"{"app":{"id":"dev.exact.item","name":"Item"},"web_routes":{"client_shell":true}}"#;
    std::fs::write(request.app.join("app.json"), manifest).unwrap();
    let result = crate::build(&request);
    assert_eq!(result.exit_code, 1);
    assert!(result.findings.iter().any(|d| d.message.contains("twice")));
}

/// The documents of `page` are projected again, because only some of them record a media event.
/// By then the app is refused, which leaves them without a script.
#[test]
fn a_refused_app_with_early_media_events_reports_only_the_refusal() {
    for media in [
        r#"image "https://example.com/a.svg" alt="" load=hear"#,
        r#"iframe src="https://example.com/a" sandbox="" title="A" load=hear"#,
    ] {
        let source = format!(
            r#"routes nav:
  home "/" render=build
  page "/page/:slug" render=build pages=["one", "two"]
  last "/last" render=build
component App:
  state heard = 0
  state name = ""
  action hear:
    heard = heard + 1
  action write(value: string):
    name = value
  view:
    column:
      if top(nav).name == "page" && top(nav).params.slug == "one":
        {media}
      text `${{heard}} ${{name}}`
      input value=name input=write aria-label="Name"
      if top(nav).name == "last":
        button "Hear" press=hear aria-labelledby="missing"
"#
        );
        let (_temp, mut request) = fixture(&source);
        request.development = false;
        let manifest = r#"{"app":{"id":"dev.exact.media","name":"Media"},"web_previews":{"origin":"https://example.com"}}"#;
        std::fs::write(request.app.join("app.json"), manifest).unwrap();
        let found = crate::build(&request).findings;
        assert_eq!(found.len(), 1, "{media}: {found:?}");
        assert!(found[0].message.contains("\"missing\""), "{found:?}");
    }
}

#[test]
fn checking_each_reply_reads_the_navigation_bindings_once() {
    let raw = contract::compile(&site(3, true)).unwrap();
    let plan = crate::plan::Plan::new(&raw);
    let visits = &plan.facts.publication_work.shared_visits;
    for _ in 0..3 {
        let page = plan.selection();
        assert!(!crate::routes::split::selected(&page));
        assert!(!crate::route_window::has_link_window(&page));
        assert_eq!(visits.get(), 2 * plan.bindings.len());
    }
}
