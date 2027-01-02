use crate::regressions_tests::fixture;
use serde_json::json;

/// A site of two built pages. The first shows `home`, and the second only a link back.
fn site(sources: &str, data: &str, home: &str) -> String {
    format!(
        r#"type Post = {{ id: number, title: string }}
{sources}routes nav:
  home "/" render=build
  about "/about" render=build
component App:
{data}  view:
    main:
      if top(nav).name == "home":
        column:
          h1 "Home"
          link "About" href="/about"
{home}      else:
        column:
          h1 "About"
          link "Home" href="/"
"#
    )
}

const POSTS: &str = "source posts() -> Post[]:\n  url \"https://api.example/posts\"\n";
const LATEST: &str = "  resource latest = posts() as shape Post[] else empty()\n";
const ROWS: &str = "          for p in latest key=p.id:\n            text p.title\n";
const STREAM: &str = "source changes() -> Post:\n  origin serving\n  url \"/changes\"\n";
const RECORD: &str = "  state titles: string[] = []
  resource change = changes() as shape Post else empty()
  action record:
    titles = titles.concat([change.title])
";
const TITLES: &str = "          for title in titles key=title:\n            text title\n";

fn published(source: &str) -> (tempfile::TempDir, crate::Build, exact_op::Envelope) {
    let (temp, mut request) = fixture(source);
    request.development = false;
    let manifest = request.app.join("app.json");
    let mut app: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&manifest).unwrap()).unwrap();
    if source.contains("markup=") {
        app["web_live_markdown"] = json!(true);
    }
    if source.contains("changes()") {
        app["event_streams"] = json!({"change": {"on_event": "record", "idle_ms": 60000}});
        if source.contains("wss:") {
            app["event_streams"]["last"] = json!({"on_event": "record", "idle_ms": 60000});
            app["grants"] = json!(["net.websocket wss://stream.example"]);
        }
    }
    std::fs::write(manifest, app.to_string()).unwrap();
    let envelope = crate::build_unmeasured(&request);
    (temp, request, envelope)
}

#[test]
fn a_page_without_live_data_keeps_its_bytes() {
    let pages = |source: &str| {
        let (_temp, request, envelope) = published(source);
        assert_eq!(envelope.exit_code, 0, "{source}\n{:?}", envelope.findings);
        ["index.html", "about/index.html"]
            .map(|file| std::fs::read_to_string(request.out.join(file)).unwrap())
    };
    // The keys of the elements follow their place in the whole app.
    let unkeyed = |html: &str| {
        let mut parts = html.split(" data-k=\"n");
        let first = parts.next().unwrap().to_owned();
        parts.fold(first, |html, part| html + part.split_once('"').unwrap().1)
    };
    let [_, plain] = pages(&site("", "", ""));
    assert!(!plain.contains("<script"));

    let send = "source add(title: string) -> number:
  method \"POST\"
  url \"https://api.example/posts\"
  body \"json\"
";
    let press = "  state sent = 0
  mutation added as shape number refreshes latest
  action press:
    sent = sent + 1
    send added = add(\"Third\")
  action again:
    sent = sent + 1
    refresh latest
";
    let buttons = "          button \"Add\" press=press\n          button \"Again\" press=again\n";
    let list = "          list virtualized=true height=300 estimated-item-height=40:
            for p in latest key=p.id:
              text p.title height=40
";
    for source in [
        site(POSTS, LATEST, ROWS),
        site(
            &format!("{POSTS}{send}"),
            &format!("{LATEST}{press}"),
            &format!("{ROWS}{buttons}"),
        ),
        site(POSTS, LATEST, list),
        site(STREAM, RECORD, TITLES),
    ] {
        let [home, about] = pages(&source);
        assert!(home.contains("<script"), "{source}");
        assert_eq!(unkeyed(&about), unkeyed(&plain), "{source}");
    }
}

#[test]
fn a_page_reads_only_its_own_resources() {
    let source = site(
        &format!("{POSTS}source count() -> number:\n  url \"https://api.example/count\"\n"),
        &format!("{LATEST}  resource total = count() as shape number else empty()\n"),
        ROWS,
    )
    .replace("h1 \"About\"", "text `${total}`");
    let (_temp, request, envelope) = published(&source);
    assert_eq!(envelope.exit_code, 0, "{:?}", envelope.findings);
    for (file, own, other) in [
        ("index.html", "example/posts", "example/count"),
        ("about/index.html", "example/count", "example/posts"),
    ] {
        let html = std::fs::read_to_string(request.out.join(file)).unwrap();
        assert!(
            html.contains(own) && !html.contains(other),
            "{file}: {html}"
        );
    }
}

/// Each app gives its first page something that the second page must not take over.
#[test]
fn a_page_takes_nothing_from_another() {
    let about = |source: &str| {
        let (_temp, request, envelope) = published(source);
        assert_eq!(envelope.exit_code, 0, "{source}\n{:?}", envelope.findings);
        std::fs::read_to_string(request.out.join("about/index.html")).unwrap()
    };
    let second = |source: String, view: &str| {
        source.replace("h1 \"About\"", &format!("h1 \"About\"\n          {view}"))
    };

    // Only the data of the second page changes `note`, so the first page folds the long text.
    let long = "word ".repeat(120);
    let filler = "          text \"filler\"\n".repeat(48);
    let folded = second(
        site(
            &format!("{POSTS}source count() -> number:\n  url \"https://api.example/count\"\n"),
            &format!(
                "{LATEST}  resource total = count() as shape number else empty()
  derive note = total == 0 ? \"{long}\" : \"short\"
  state n = 0
  action first:
    n = n + 1
    refresh latest
  action second:
    n = n + 1
    refresh total
"
            ),
            &format!("{ROWS}          button \"Again\" press=first\n{filler}"),
        ),
        "text note\n          text `${note}!`\n          button \"Again\" press=second",
    );
    let html = about(&folded);
    assert!(html.contains("function d0("), "{html}");
    assert!(!html.contains("d0_v"), "{html}");

    // The first page formats Markdown as it changes, and the second shows the same text plain.
    let reader = second(
        site(
            "source body() -> string:\n  url \"https://api.example/body\"\n",
            "  resource doc = body() as shape string else empty()
  state n = 0
  action again:
    n = n + 1
    refresh doc
",
            "          text doc markup=\"markdown\"\n",
        ),
        "for w in doc.split(\" \") key=w:
            text doc
          button \"Again\" press=again",
    );
    assert!(!about(&reader).contains("liveReader"));

    // The first page follows a stream, and the second sends on a socket.
    let socket = second(
        site(
            &format!(
                "{STREAM}source book() -> Post:
  url \"wss://stream.example/ws\"
source subscribe(method: string) -> bool:
  socket book
  body json
"
            ),
            &format!(
                "{RECORD}  mutation joined as shape bool queue
  resource last = book() as shape Post?
  action join:
    send joined = subscribe(\"JOIN\")
"
            ),
            TITLES,
        ),
        "button \"Join\" press=join",
    );
    assert!(about(&socket).contains("socketTargets"));
}

/// The page without live data shows no arm for a route that does not exist, so this handler
/// belongs to no page.
#[test]
fn a_page_without_live_data_leaves_out_the_arm_of_no_route() {
    let data = format!("{LATEST}  state n = 0\n  action more:\n    n = n + 1\n");
    let source = site(POSTS, &data, ROWS)
        .replace("      else:\n", "      elif top(nav).name == \"about\":\n")
        + "      else:\n        button `Missing ${n}` press=more\n";
    let (_temp, _, envelope) = published(&source);
    assert_eq!(envelope.exit_code, 0, "{:?}", envelope.findings);
}

#[test]
fn a_refusal_names_the_line_of_the_resource() {
    let routed = site(STREAM, RECORD, TITLES)
        .replace("\"/about\" render=build", "\"/about/:id\"")
        .replace("href=\"/about\"", "href=\"/about/1\"");
    let undeclared = site(POSTS, &LATEST.replace("= posts(", "= undeclared("), ROWS);
    for (source, resource, why) in [
        (routed, "resource change", "The event stream `change`"),
        (
            undeclared,
            "resource latest",
            "App source undeclared needs a carrier",
        ),
    ] {
        let (_temp, _, envelope) = published(&source);
        let finding = &envelope.findings[0];
        assert!(finding.message.contains(why), "{finding:?}");
        let line = source
            .lines()
            .position(|line| line.contains(resource))
            .unwrap()
            + 1;
        assert_eq!(
            finding.range.as_ref().unwrap().line as usize,
            line,
            "{finding:?}"
        );
    }
}

#[test]
fn documents_that_read_the_same_view_select_its_data_once() {
    let source = site(POSTS, LATEST, ROWS).replace(
        "component App:",
        "  news \"/news\" render=build\ncomponent App:",
    );
    let (_temp, mut request) = fixture(&source);
    request.development = false;
    let mut census = crate::census::Census::default();
    let site = crate::prepare_recorded(&request, &mut census).unwrap();
    assert_eq!(census.publication_work.data_plans.get(), 2);
    for file in ["index.html", "about/index.html", "news/index.html"] {
        let page = String::from_utf8_lossy(&site.files[file]);
        assert_eq!(page.contains("api.example/posts"), file == "index.html");
    }
}

#[test]
fn documents_with_unique_views_build_plans_only_as_needed() {
    let raw = contract::compile(&site(POSTS, LATEST, ROWS)).unwrap();
    let plan = crate::plan::Plan::new(&raw);
    let docs = [
        ("/".into(), "index.html".into()),
        ("/about".into(), "about/index.html".into()),
    ];
    let selected = super::Selected::new(&plan, &docs, docs.len());
    let plans = &plan.facts.publication_work.data_plans;
    assert_eq!(plans.get(), 0);
    for (index, (url, _)) in docs.iter().enumerate() {
        let route = plan.route_pattern(url).unwrap();
        let data = selected.single(&plan, route).unwrap();
        assert_eq!(plans.get(), index + 1);
        assert_eq!(data.raw.resources.len(), usize::from(url == "/"));
    }
}
