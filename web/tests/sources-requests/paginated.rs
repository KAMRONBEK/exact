//! Paginated requests: the page list, its cursor and the requests that depend on it.
use super::*;

#[test]
fn paginated_requests_keep_their_cursor_after_unread_host_facts_are_removed() {
    for (unused, after, releases) in [
        ("exactTime()", "", &[0, 2][..]),
        (
            "exactViewport() as shape Window",
            "  resource other = read(\"other\") when feed.length == 2 else empty()\n",
            &[0, 2, 3],
        ),
    ] {
        let source = format!(
            r#"type Window = {{ width: number }}
source read(after: string) -> string:
  url "https://requests.example/{{after}}"
component App:
  resource unused = {unused}
  resource feed = read(cursor ?? "first")
    pages cursor: string
    next p => some(p)
    limit 3
{after}  action advance:
    more feed
  view:
    column:
      text feed.join(",") testId="state"
      button "More" press=advance testId="more"
"#
        );
        let steps = json!([
            {"deliver":0,"body":"next"},
            {"press":"more"},
            {"deliver":1,"body":"last"}
        ]);
        let frames = compare_page_dependencies(&source, steps, &[], releases);
        assert_eq!(frames[3]["state"], "next,last");
    }
}

#[test]
fn paginated_requests_use_the_browser_platform_after_an_unread_page_is_removed() {
    let source = r#"type Window = { hasFocus: bool }
type Host = { platform: string }
source read(host: string, after: string) -> string:
  url "https://requests.example/{host}/{after}"
component App:
  resource unused = exactPage() as shape Window
  resource device = exactPage() as shape Host
  resource feed = read(device.platform, cursor ?? "first")
    pages cursor: string
    next p => some(p)
    limit 2
  action advance:
    more feed
  view:
    column:
      text feed.join(",") testId="state"
      button "More" press=advance testId="more"
"#;
    let (result, out, _dir) = publication(source);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let html = std::fs::read_to_string(out.join("index.html")).unwrap();
    let observed = page_input(&json!({
        "html": html,
        "ids": ["state"],
        "steps": [{"deliver":0,"body":"next"}, {"press":"more"}, {"deliver":1,"body":"last"}]
    }));
    assert_eq!(observed["releases"], json!([0, 2]));
    assert_eq!(observed["requests"][0]["path"], "/web/first");
    assert_eq!(observed["requests"][1]["path"], "/web/next");
    assert_eq!(observed["frames"][3]["state"], "next,last");
}

#[test]
fn paginated_requests_distinguish_signed_zero_in_the_query_key() {
    let steps = json!([
        {"press":"flip"},
        {"deliver":0,"body":"stale"},
        {"deliver":1,"body":"current"}
    ]);
    let frames = compare_page_dependencies(pages::SIGNED_ZERO, steps, &[[1, 0]], &[0, 1]);
    assert_eq!(frames[2]["state"], "0");
    assert_eq!(frames[3]["state"], "1");
}

#[test]
fn paginated_requests_close_with_their_dependency_and_report_invalid_headers() {
    let source = r#"
type Page = { token: string? }
source lookup() -> number:
  url "https://requests.example/meta"
source catalog(after: string) -> Page:
  url "https://requests.example/catalog"
  header "X-After" "{after}"
  method "POST"
  body json
component App:
  resource meta = lookup()
  resource feed = catalog(cursor ?? "")
    pages cursor: string
    next page => page.token
    limit 3
    when !pending(meta)
  action update:
    refresh meta
  action advance:
    more feed
  view:
    column:
      text `${pending(meta)} ${feed.length} ${pendingMore(feed)} ${failedMore(feed)}` testId="state"
      button "Update" press=update testId="update"
      button "More" press=advance testId="more"
"#;
    let steps = json!([
        {"deliver":0,"body":1},
        {"deliver":1,"body":{"token":"a"}},
        {"press":"more"},
        {"press":"update"},
        {"deliver":3,"body":2},
        {"deliver":2,"body":{"token":null}},
        {"deliver":4,"body":{"token":"two\nlines"}},
        {"press":"more"}
    ]);
    let frames = compare_page_dependencies(source, steps, &[[4, 2]], &[0, 1, 3, 4, 5]);
    assert_eq!(frames[4]["state"], "true 0 false false");
    assert_eq!(frames.last().unwrap()["state"], "false 1 false true");
}

#[test]
fn paginated_requests_invalidate_a_scalar_reading_the_page_count() {
    let source = r#"
type Page = { token: string? }
type Count = { value: number }
source lookup(n: number) -> Count:
  url "https://requests.example/count/{n}"
source catalog(after: string?) -> Page:
  url "https://requests.example/catalog"
  method "POST"
  body json
component App:
  state shown = true
  resource feed = catalog(cursor)
    pages cursor: string
    next page => page.token
    limit 3
    when shown
  resource count = lookup(feed.length) when current(feed) else empty()
  action toggle:
    shown = !shown
  action advance:
    more feed
  view:
    column:
      text `${feed.length} ${pending(count)} ${count.value}` testId="state"
      button "More" press=advance testId="more"
      button "Toggle" press=toggle testId="toggle"
"#;
    let steps = json!([
        {"deliver":0,"body":{"token":"a"}},
        {"press":"more"},
        {"deliver":2,"body":{"token":null}},
        {"deliver":1,"body":{"value":1}},
        {"deliver":3,"body":{"value":2}},
        {"press":"toggle"},
        {"press":"toggle"},
        {"deliver":4,"body":{"token":null}},
        {"press":"toggle"},
        {"deliver":5,"body":{"value":1}}
    ]);
    let frames = compare_page_dependencies(source, steps, &[[3, 1], [9, 5]], &[0, 1, 2, 3, 7, 8]);
    assert_eq!(frames[4]["state"], "2 true 0");
    assert_eq!(frames[5]["state"], "2 false 2");

    // A changed argument need not change the in-flight HTTP request.
    let shared = source.replace("/count/{n}", "/count");
    let steps = json!([
        {"deliver":0,"body":{"token":"a"}},
        {"press":"more"},
        {"deliver":2,"body":{"token":null}},
        {"deliver":1,"body":{"value":2}}
    ]);
    let frames = compare_page_dependencies(&shared, steps, &[], &[0, 1, 2]);
    assert_eq!(frames[4]["state"], "2 false 2");
}

#[test]
fn paginated_requests_keep_the_tail_when_a_later_dependency_preserves_the_gate() {
    let source = r#"
type Page = { token: string? }
source catalog(after: string) -> Page:
  url "https://requests.example/catalog/{after}"
source lookup() -> number:
  url "https://requests.example/meta"
component App:
  state pinned = true
  resource feed = catalog(cursor ?? "first")
    pages cursor: string
    next page => page.token
    limit 3
    when visible
  resource meta = lookup()
  derive visible = pinned || pending(meta)
  action advance:
    more feed
  action update:
    pinned = false
    refresh meta
  view:
    column:
      text `${feed.length} ${pendingMore(feed)} ${pending(meta)}` testId="state"
      button "More" press=advance testId="more"
      button "Update" press=update testId="update"
"#;
    let steps = json!([
        {"deliver":0,"body":{"token":"next"}},
        {"deliver":1,"body":1},
        {"press":"more"},
        {"press":"update"},
        {"deliver":2,"body":{"token":null}},
        {"deliver":3,"body":2}
    ]);
    let frames = compare_page_dependencies(source, steps.clone(), &[], &[0, 0, 3, 4]);
    assert_eq!(frames[4]["state"], "1 true true");
    assert_eq!(frames[5]["state"], "2 false true");
    assert_eq!(frames[6]["state"], "0 false false");
    let routed = format!(
        "routes nav:\n  home \"/\"\n{}",
        source.replace("    column:", "    column:\n      text top(nav).url")
    );
    let keyed = source.replace(
        "  derive visible",
        "  resource spare = lookup() for id in feed.map(p => p.token ?? \"end\").filter(id => false) as shape number\n  derive visible",
    );
    for variant in [routed, keyed] {
        assert_eq!(
            compare_page_dependencies(&variant, steps.clone(), &[], &[0, 0, 3, 4]),
            frames
        );
    }
}

#[test]
fn paginated_requests_release_scalars_and_pages_before_members() {
    let source = r#"
type Page = { label: string, token: string? }
source lookup() -> number:
  url "https://requests.example/meta"
source catalog(after: string) -> Page:
  url "https://requests.example/catalog/{after}"
source detail(label: string) -> number:
  url "https://requests.example/detail/{label}"
component App:
  resource meta = lookup()
  resource feed = catalog(cursor ?? "first")
    pages cursor: string
    next page => page.token
    limit 3
  resource labels = detail(label) for label in feed.map(p => p.label) as shape number
  action advance:
    refresh meta
    more feed
  view:
    column:
      text `${pending(meta)} ${feed.length} ${labels.length} ${pending(labels)}` testId="state"
      button "More" press=advance testId="more"
"#;
    let steps = json!([
        {"deliver":0,"body":1},
        {"deliver":1,"body":{"label":"a","token":"next"}},
        {"deliver":2,"body":10},
        {"press":"more"},
        {"deliver":4,"body":{"label":"b","token":null}},
        {"deliver":3,"body":2},
        {"deliver":5,"body":20}
    ]);
    let releases = &[0, 0, 2, 4, 4, 5];
    let frames = compare_page_dependencies(source, steps.clone(), &[], releases);
    assert_eq!(frames[4]["state"], "true 1 1 false");
    assert_eq!(frames[7]["state"], "false 2 2 false");
    let routed = format!(
        "routes nav:\n  home \"/\"\n{}",
        source.replace("    column:", "    column:\n      text top(nav).url")
    );
    assert_eq!(
        compare_page_dependencies(&routed, steps, &[], releases),
        frames
    );
}

#[test]
fn paginated_requests_bound_continuation_work_before_committing_the_page() {
    let source = r#"
type Page = { n: number }
source catalog(n: number) -> Page:
  url "https://requests.example/catalog/{n}"
component App:
  state width = 2
  derive offset = range(width).length
  resource feed = catalog(cursor ?? 0)
    pages cursor: number
    next page => some(range(page.n).length)
    limit 3
  action advance:
    more feed
  action again:
    retry feed
  view:
    column:
      text `${feed.length} ${pendingMore(feed)} ${failedMore(feed)}` testId="state"
      button "More" press=advance testId="more"
      button "Retry" press=again testId="retry"
"#;
    for (expr, limit) in [
        ("range(page.n).length", 65536),
        ("range(page.n).length + offset", 65536),
        ("range(page.n).length + range(page.n).length", 32768),
        ("range(page.n).map(i => i).length", 32768),
        ("range(page.n).filter(i => i >= 0).length", 32768),
        ("range(page.n).map(i => range(2).length).length", 16384),
        ("range(page.n).slice(0, page.n).length", 32768),
        ("range(page.n).concat(range(page.n)).length", 16384),
        ("[range(page.n)].flat().length", 32767),
        ("sum(range(page.n))", 32768),
        ("range(page.n).includes(-1) ? 0 : page.n", 32768),
        ("range(page.n).indexOf(page.n - 1)", 32768),
        (r#"range(page.n).join(",").length"#, 32768),
        (r#"range(page.n).length + "a,b".split(",").length"#, 65534),
    ] {
        let source = source.replace("range(page.n).length", expr);
        let steps = json!([
            {"deliver":0,"body":{"n":limit}},
            {"press":"more"},
            {"deliver":1,"body":{"n":limit+1},"refused":true},
            {"press":"retry"},
            {"deliver":2,"body":{"n":1}}
        ]);
        let frames = compare_page_dependencies(&source, steps, &[], &[0, 2, 4]);
        assert_eq!(frames[1]["state"], "1 false false", "{expr}");
        assert_eq!(frames[3]["state"], "1 false true", "{expr}");
        assert_eq!(frames[5]["state"], "2 false false", "{expr}");
    }
}

#[test]
fn paginated_requests_bound_dependent_inputs() {
    let source = r#"
type Page = { n: number, token: number? }
source catalog(n: number) -> Page:
  url "https://requests.example/catalog/{n}"
component App:
  resource feed = catalog(cursor ?? 0)
    pages cursor: number
    next page => page.token
    limit 3
  resource detail = catalog(total) when current(feed) else empty()
  action again:
    retry feed
  view:
    column:
      text `${feed.length} ${failed(feed)} ${pending(detail)}` testId="state"
      button "Retry" press=again testId="retry"
"#;
    let count = "range(first(feed)?.n ?? 0).map(i => i).length";
    let steps = json!([
        {"deliver":0,"body":{"n":32769,"token":null},"refused":true},
        {"press":"retry"},
        {"deliver":1,"body":{"n":32768,"token":null}}
    ]);
    let cached = source
        .replace("  resource detail", &format!("  derive total = {count}\n  resource detail"))
        .replace("      button", "      text total.toString()\n      button")
        .replace("catalog(total) when current(feed) else empty()", "catalog(cursor ?? total) pages cursor: number next page => page.token limit 3 when current(feed)");
    for source in [
        cached,
        source.replace("total", count),
        source
            .replace("total", "1")
            .replace("current(feed)", &format!("current(feed) && {count} > 0")),
    ] {
        let frames = compare_page_dependencies(&source, steps.clone(), &[], &[0, 2, 3]);
        assert_eq!(frames[1]["state"], "0 true false");
        assert_eq!(frames[3]["state"], "1 false true");
    }
}

#[test]
fn paginated_requests_measure_the_page_list_returned_by_a_map_callback() {
    let source = r#"
type Page = { n: number, label: string, token: number? }
source catalog(n: number) -> Page:
  url "https://requests.example/catalog/{n}"
component App:
  resource prior = catalog(cursor ?? 0)
    pages cursor: number
    next page => page.token
    limit 3
  resource feed = catalog(cursor ?? 1)
    pages cursor: number
    next page => some(range(page.n).map(i => prior).length)
    limit 3
    when current(prior)
  action again:
    retry feed
  view:
    column:
      text `${feed.length} ${failed(feed)}` testId="state"
      button "Retry" press=again testId="retry"
"#;
    let steps = json!([
        {"deliver":0,"body":{"n":0,"label":"a".repeat(4096),"token":null}},
        {"deliver":1,"body":{"n":16385,"label":"","token":null},"refused":true},
        {"press":"retry"},
        {"deliver":2,"body":{"n":16384,"label":"","token":null}}
    ]);
    let frames = compare_page_dependencies(source, steps, &[], &[0, 1, 3]);
    assert_eq!(frames[2]["state"], "0 true");
    assert_eq!(frames[4]["state"], "1 false");
}

#[test]
fn paginated_requests_fail_only_the_tail_for_a_nonfinite_argument() {
    let source = r#"
type Page = { token: number? }
source catalog(n: number) -> Page:
  url "https://requests.example/catalog/{n}"
component App:
  resource feed = catalog(1 / (cursor ?? 1))
    pages cursor: number
    next page => page.token
    limit 3
  action advance:
    more feed
  action update:
    refresh feed
  view:
    column:
      text `${feed.length} ${pendingMore(feed)} ${failedMore(feed)}` testId="state"
      button "More" press=advance testId="more"
      button "Update" press=update testId="update"
"#;
    let steps = json!([
        {"deliver":0,"body":{"token":0}},
        {"press":"more"},
        {"press":"update"},
        {"deliver":1,"body":{"token":2}},
        {"press":"more"},
        {"deliver":2,"body":{"token":null}}
    ]);
    let frames = compare_page_dependencies(source, steps, &[], &[0, 3, 5]);
    assert_eq!(frames[2]["state"], "1 false true");
    assert_eq!(frames[6]["state"], "2 false false");
}

#[test]
fn paginated_requests_keep_the_page_when_a_dependent_header_is_invalid() {
    let source = r#"
type Page = { label: string, token: string? }
source lookup(label: string) -> number:
  url "https://requests.example/meta"
  header "X-Label" "{label}"
source catalog(after: string?) -> Page:
  url "https://requests.example/catalog"
  method "POST"
  body json
component App:
  resource feed = catalog(cursor)
    pages cursor: string
    next page => page.token
    limit 3
  resource meta = lookup(first(feed)?.label ?? "") when current(feed) else empty()
  action update:
    refresh feed
  view:
    column:
      text `${feed.length} ${failed(feed)} ${pending(meta)} ${failed(meta)}` testId="state"
      button "Update" press=update testId="update"
"#;
    let steps = json!([
        {"deliver":0,"body":{"label":"two\nlines","token":null}},
        {"press":"update"},
        {"deliver":1,"body":{"label":"valid","token":null}},
        {"deliver":2,"body":1}
    ]);
    let frames = compare_page_dependencies(source, steps.clone(), &[], &[0, 2, 3]);
    assert_eq!(frames[1]["state"], "1 false false true");
    assert_eq!(frames[4]["state"], "1 false false false");
    let keyed = source.replace(
        "lookup(first(feed)?.label ?? \"\") when current(feed) else empty()",
        "lookup(label) for label in feed.map(p => p.label) as shape number",
    );
    let routed = format!(
        "routes nav:\n  home \"/\"\n{}",
        source.replace("    column:", "    column:\n      text top(nav).url")
    );
    for variant in [keyed, routed] {
        assert_ne!(variant, source);
        assert_eq!(
            compare_page_dependencies(&variant, steps.clone(), &[], &[0, 2, 3]),
            frames
        );
    }
}

fn compare_page_dependencies(
    source: &str,
    steps: Value,
    cancelled: &[[usize; 2]],
    released: &[usize],
) -> Vec<Value> {
    let mut core = pages::boot(source);
    let mut work = Vec::<Work<_>>::new();
    let mut frames = Vec::new();
    let mut releases = Vec::new();
    let mut aborts = Vec::<[usize; 2]>::new();
    for (turn, step) in std::iter::once(&Value::Null)
        .chain(steps.as_array().unwrap())
        .enumerate()
    {
        if let Some(id) = step["press"].as_str() {
            if step["refused"] == true {
                let Answered::Node(Some(node)) =
                    core.sync(Question::Find { test_id: id.into() }).unwrap()
                else {
                    panic!("missing {id}")
                };
                assert_eq!(core.post(Event::Press { node }), Verdict::Queued);
                assert_eq!(core.run(), Verdict::CommitRefused);
            } else {
                pages::press(&mut core, id);
            }
        } else if let Some(id) = step["deliver"].as_u64() {
            let reply = Reply::Response {
                status: 200,
                headers: vec![],
                body: serde_json::to_vec(&step["body"]).unwrap(),
            };
            let expected = if aborts.iter().any(|&[_, i]| i == id as usize) {
                Verdict::Cancelled
            } else if step["refused"] == true {
                Verdict::CommitRefused
            } else {
                Verdict::Accepted
            };
            assert_eq!(core.deliver(&work[id as usize].capability, reply), expected);
        }
        for request in core.take_work() {
            releases.push(turn);
            work.push(request);
        }
        for ticket in core.take_cancelled() {
            let index = work
                .iter()
                .position(|w| w.capability.ticket() == ticket)
                .unwrap();
            aborts.push([turn, index]);
        }
        pages::present(&mut core);
        let Answered::Node(Some(node)) = core
            .sync(Question::Find {
                test_id: "state".into(),
            })
            .unwrap()
        else {
            panic!("missing state")
        };
        let Answered::Texts(text) = core.sync(Question::Text { node }).unwrap() else {
            panic!("missing text")
        };
        frames.push(json!({"state":text.join("")}));
    }
    assert_eq!(aborts, cancelled);
    assert_eq!(releases, released);
    let (result, out, _dir) = publication(source);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let html = std::fs::read_to_string(out.join("index.html")).unwrap();
    let observed = page_input(&json!({"html":html,"steps":steps,"ids":["state"]}));
    assert_eq!(observed["aborts"], json!(aborts));
    assert_eq!(observed["releases"], json!(releases));
    assert_eq!(observed["frames"], json!(frames));
    for (index, request) in work.iter().enumerate() {
        assert_eq!(observed["requests"][index]["url"], request.url);
    }
    frames
}

#[test]
fn paginated_requests_match_core_engine() {
    let expected = pages::journey();
    let (result, out, _dir) = publication(pages::APP);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let html = std::fs::read_to_string(out.join("index.html")).unwrap();
    let steps = expected["steps"].as_array().unwrap();
    let replay = |html: &str, steps: &[Value]| {
        page_input(&json!({"html": html, "steps": steps, "ids": ["state"]}))
    };
    let observed = replay(&html, steps);
    let requests: Vec<Value> = observed["requests"]
        .as_array()
        .unwrap()
        .iter()
        .map(|request| {
            assert_eq!(request["method"], "POST");
            assert_eq!(request["url"], "https://requests.example/catalog");
            serde_json::from_str(request["body"].as_str().unwrap()).unwrap()
        })
        .collect();
    assert_eq!(json!(requests), expected["requests"]);
    for field in ["releases", "aborts", "frames"] {
        assert_eq!(observed[field], expected[field], "{field}");
    }

    // Dropping obsolete replies can preserve every frame even if the
    // transport never stops. The signal comparison must catch that defect.
    let no_abort = html.replace(
        "new AbortController()",
        "new (class extends AbortController { abort() {} })()",
    );
    let seeded = replay(&no_abort, steps);
    assert_eq!(seeded["frames"], expected["frames"]);
    assert_ne!(seeded["aborts"], expected["aborts"]);

    // Stop at the first incorrect append before later request indices diverge.
    let repeated = steps
        .iter()
        .position(|s| s["body"]["items"][0] == "bad")
        .unwrap();
    let guard = "if(tail&&!failure&&equal(next,entry.cursor))";
    assert_eq!(html.matches(guard).count(), 1);
    let stuck = html.replace(guard, "if(false)");
    let seeded = replay(&stuck, &steps[..=repeated]);
    let frame = &seeded["frames"][repeated + 1];
    assert!(frame["state"].as_str().unwrap().contains("[A,bad]"));
    assert_ne!(frame, &expected["frames"][repeated + 1]);
}
