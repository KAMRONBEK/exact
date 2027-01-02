//! What a page shows and what the host's log holds when a read fails.
use super::*;
use std::{io::Cursor, time::Duration};

const FIXTURE: &str = include_str!("../tests/request-adoption/app.contract");
const PUBLIC: &str = include_str!("../tests/request-public/app.contract");
const MANIFEST: &str = include_str!("../tests/request-adoption/app.json");
const LIMITS: Limits = Limits {
    requests: 2,
    waves: 3,
    reply_bytes: 1 << 20,
    total_bytes: 1 << 21,
    fetch_timeout: Duration::from_secs(10),
    render_timeout: Duration::from_secs(30),
};
const SHELF: &str = "stock(route.params.id) when open as shape Stock else empty()";

fn edit(source: &str, edits: &[(&str, &str)]) -> String {
    edits.iter().fold(source.to_owned(), |source, (from, to)| {
        assert_eq!(source.matches(from).count(), 1, "{from}");
        source.replacen(from, to, 1)
    })
}

/// Shows the code and the message of a failed read of the stock.
fn told(edits: &[(&str, &str)]) -> String {
    let left = r#"text failed(shelf) ? "Ask in the shop" : `${shelf.left} left`"#;
    let why = r#"text (match failure(shelf) { case some(f) => `${f.code}:${f.message}`, case none => `${shelf.left} left` })"#;
    edit(&edit(FIXTURE, &[(left, why)]), edits)
}

/// Shows whether the stock failed, and asks for it with the number `argument`.
fn numbered(source: &str, argument: &str) -> String {
    let shelf = SHELF.replace("route.params.id", argument);
    let number = "source stock(id: number)";
    edit(
        source,
        &[(SHELF, &shelf), ("source stock(id: string)", number)],
    )
}

fn prepared(source: &str, app: Option<&str>, public: &[&str]) -> Server {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("app.contract"), source).unwrap();
    std::fs::write(dir.path().join("app.json"), MANIFEST).unwrap();
    if let Some(app) = app {
        std::fs::write(dir.path().join("app.ts"), app).unwrap();
    }
    prepare_public(dir.path(), public).unwrap_or_else(|errors| panic!("{errors:?}"))
}

type Response = io::Result<Upstream<Cursor<Vec<u8>>>>;

fn response(status: u16, body: &str) -> Response {
    Ok(Upstream {
        status,
        headers: vec![],
        body: Cursor::new(body.as_bytes().to_vec()),
    })
}

fn render(server: &Server, stock: impl Fn(&str) -> Response + Sync) -> Answer {
    render_interactive(server, "/products/7", LIMITS, |get| match get.resource {
        "item" => response(200, r#"{"name":"Lamp","price":40}"#),
        _ => stock(get.url),
    })
    .expect("a request route")
}

/// The answers in a document, as the browser reads them.
fn data(page: &Answer) -> Json {
    let (_, rest) = (page.html)
        .split_once("<script type=\"application/json\"")
        .unwrap_or_else(|| panic!("{page:?}"));
    let (_, rest) = rest.split_once('>').unwrap();
    serde_json::from_str(rest.split_once("</script>").unwrap().0).unwrap()
}

/// The browser that takes the page over has no message for these failures either.
#[test]
fn a_page_shows_no_text_of_an_internal_error() {
    let server = prepared(&told(&[]), None, &[]);
    let refused = "connect 192.0.2.7:5432: Connection refused (os error 111)";
    for (stock, shown, logged) in [
        (Err(io::ErrorKind::ConnectionRefused), "offline:", refused),
        (Err(io::ErrorKind::TimedOut), "timeout:", refused),
        (Ok(r#"{"left":"192.0.2.7"}"#), "shape:", "left"),
        (Ok("<title>192.0.2.7</title>"), "error:", ""),
    ] {
        let page = render(&server, |_| match stock {
            Ok(body) => response(200, body),
            Err(kind) => Err(io::Error::new(kind, refused)),
        });
        assert_eq!((page.status, &page.refusal), (200, &None));
        assert!(page.html.contains(&format!(">{shown}<")), "{page:?}");
        for secret in ["192.0.2.7", "os error", "onnection refused"] {
            assert!(!page.html.contains(secret), "{secret}: {page:?}");
        }
        let [why] = &page.failures[..] else {
            panic!("{:?}", page.failures);
        };
        assert!(why.starts_with("shelf: ") && why.contains(logged), "{why}");
    }
}

/// The browser builds this message from the declared source and the status in the document.
#[test]
fn a_page_shows_the_message_of_an_http_status() {
    let message = "stock: HTTP 503 from https://shop.example";
    let page = render(&prepared(&told(&[]), None, &[]), |_| {
        response(503, "192.0.2.7 is down")
    });
    assert!(
        page.html.contains(&format!(">error:{message}<")),
        "{page:?}"
    );
    assert!(!page.html.contains("192.0.2.7"));
    assert_eq!(page.failures, [format!("shelf: {message}")]);
}

/// This message names only what the source declares, and no reply exists that could tell more.
#[test]
fn a_page_shows_why_a_request_cannot_be_made() {
    let source = told(&[
        (
            "api/stock/{id}\"",
            "api/stock\"\n  header \"X-Tag\" \"{id}\"",
        ),
        (SHELF, &SHELF.replace("route.params.id", r#""a\nb""#)),
    ]);
    let page = render(&prepared(&source, None, &[]), |url| panic!("{url}"));
    let message = "stock: the header `X-Tag` would have a line break";
    assert!(
        page.html.contains(&format!(">error:{message}<")),
        "{page:?}"
    );
    assert_eq!(page.failures, [format!("shelf: {message}")]);
}

#[test]
fn a_page_that_handles_no_failure_leaves_its_reason_in_the_log() {
    let source = edit(FIXTURE, &[(r#"failed(shelf) ? "Ask in the shop" : "#, "")]);
    let page = render(&prepared(&source, None, &[]), |_| {
        Err(io::Error::other("no route to 192.0.2.7"))
    });
    assert_eq!(page.status, 502);
    assert!(page.html.contains("This route cannot be served"));
    assert_eq!(page.failures, ["shelf: no route to 192.0.2.7"]);
}

/// The page and the log give the reason. Only the valid read has an answer to adopt.
#[test]
fn an_argument_that_is_not_finite_fails_its_read_alone() {
    for argument in [
        "(0 / 0)",
        "(1 / 0)",
        "(-1 / 0)",
        // The argument stops being finite when the other answer arrives.
        "(item.price == 40 ? 0 / 0 : 1)",
    ] {
        let page = render(
            &prepared(&numbered(&told(&[]), argument), None, &[]),
            |url| {
                assert!(url.ends_with("/1"), "{url}");
                response(200, r#"{"left":3}"#)
            },
        );
        assert_eq!((page.status, &page.refusal), (200, &None), "{argument}");
        assert!(page.html.contains(">Lamp</h1>"), "{page:?}");
        let message = "stock: source argument is not finite";
        assert!(
            page.html.contains(&format!(">error:{message}<")),
            "{page:?}"
        );
        if let Some(answers) = data(&page)["1"].as_object() {
            assert!(answers.keys().all(|url| url.ends_with("/1")));
        }
        assert_eq!(page.failures, [format!("shelf: {message}")]);
    }
}

#[test]
fn one_item_of_a_list_can_fail() {
    let many = "  resource many = stock(n == 2 ? 0 / 0 : n) for n in (open ? [1, 2] : []) as shape Stock\n  action again";
    let shown = r#"text `${many.map(m => `${m.left}`).join(",")} ${failed(many)}`"#;
    let source = numbered(FIXTURE, "5");
    let left = r#"text failed(shelf) ? "Ask in the shop" : `${shelf.left} left`"#;
    let source = edit(&source, &[("  action again", many), (left, shown)]);
    let server = prepared(&source, None, &[]);
    let limits = Limits {
        requests: 3,
        ..LIMITS
    };
    let page = render_interactive(&server, "/products/7", limits, |get| match get.resource {
        "item" => response(200, r#"{"name":"Lamp","price":40}"#),
        _ => response(200, r#"{"left":3}"#),
    })
    .unwrap();
    assert_eq!((page.status, &page.refusal), (200, &None));
    assert!(page.html.contains(">3,0 true<"), "{page:?}");
}

#[test]
fn a_page_without_a_script_follows_the_same_rules() {
    let source = include_str!("../tests/route-requests/app.contract");
    let first = "text first.value testId=\"first\"";
    let why = r#"text (match failure(first) { case some(f) => `${f.code}:${f.message}.`, case none => first.value })"#;
    let item = "source item(id: string)";
    let ask = "resource first = item(id) when";
    let source = edit(source, &[(first, why)]);
    let number = [
        (item, "source item(id: number)"),
        (ask, "resource first = item(0 / 0) when"),
    ];
    for (source, shown) in [
        (source.clone(), "offline:."),
        (
            edit(&source, &number),
            "error:item: source argument is not finite.",
        ),
    ] {
        let page = render_compiled(
            &prepared(&source, None, &[]),
            "/items/7?q=blue",
            LIMITS,
            |get| match get.resource {
                "first" => Err(io::Error::other("connect 192.0.2.7:5432")),
                _ => response(200, r#"{"value":"second"}"#),
            },
        )
        .unwrap();
        assert_eq!((page.status, &page.refusal), (200, &None));
        assert!(page.html.contains(&format!(">{shown}<")), "{page:?}");
        assert!(!page.html.contains("192.0.2.7"));
        assert_eq!(page.failures.len(), 1);
    }
}

#[test]
fn a_host_is_not_asked_with_an_argument_that_is_not_finite() {
    let cost = "  resource cost = price([0 / 0]) when open as shape number\n  action again";
    let state = r#"text failed(item) ? "No answer" : "Answered""#;
    let why = r#"text (match failure(cost) { case some(f) => `${f.code}:${f.message}`, case none => `${cost}` })"#;
    let source = edit(PUBLIC, &[("  action again", cost), (state, why)]);
    let app = "export async function lookup(id: string) { return {title: id}; }\nexport async function price(of: number[]) { return of[0]; }\n";
    let server = prepared(&source, Some(app), &["lookup", "price"]);
    let get = |get: Get<'_>| -> io::Result<Upstream<io::Empty>> { panic!("{}", get.url) };
    let page = render_public(&server, "/details/7", LIMITS, get, |ask| match ask.source {
        "lookup" => Ok(json!({"title": "Lamp"})),
        source => panic!("{source}"),
    })
    .unwrap();
    assert_eq!((page.status, &page.refusal), (200, &None));
    assert!(
        page.html
            .contains(">error:price: source argument is not finite<"),
        "{page:?}"
    );
    assert!(data(&page).get("1").is_none());
    assert_eq!(
        page.failures,
        ["cost: price: source argument is not finite"]
    );
}

#[test]
fn a_list_keeps_the_answer_to_none_when_a_sibling_has_no_number() {
    let costs = "  resource costs = price(n == 1 ? none : n == 2 ? some(0 / 0) : some(1)) for n in (open ? LIST : []) as shape number\n  action again";
    let shown = r#"text `${costs.map(c => `${c}`).join(",")} ${failed(costs)}`"#;
    let state = r#"text failed(item) ? "No answer" : "Answered""#;
    let app = "export async function lookup(id: string) { return {title: id}; }\nexport async function price(of: number | null) { return of ?? 5; }\n";
    let get = |get: Get<'_>| -> io::Result<Upstream<io::Empty>> { panic!("{}", get.url) };
    for (list, expected) in [
        ("[1, 2]", "5,0 true"),
        ("[2, 1]", "0,5 true"),
        ("[2, 3]", "0,5 true"),
    ] {
        let source = edit(
            PUBLIC,
            &[
                ("  action again", &costs.replace("LIST", list)),
                (state, shown),
            ],
        );
        let server = prepared(&source, Some(app), &["lookup", "price"]);
        let limits = Limits {
            requests: 3,
            ..LIMITS
        };
        let page = render_public(&server, "/details/7", limits, get, |ask| match ask.source {
            "lookup" => Ok(json!({"title": "Lamp"})),
            _ => Ok(json!(5)),
        })
        .unwrap();
        assert_eq!((page.status, &page.refusal), (200, &None), "{page:?}");
        assert!(page.html.contains(&format!(">{expected}<")), "{page:?}");
        assert_eq!(
            page.failures,
            ["costs: price: source argument is not finite"]
        );
    }
}

/// The message of a host's own failure stays with the host too.
#[test]
fn the_log_has_the_message_of_the_host() {
    let server = prepared(
        PUBLIC,
        Some(include_str!("../tests/request-public/app.ts")),
        &["lookup"],
    );
    let get = |get: Get<'_>| -> io::Result<Upstream<io::Empty>> { panic!("{}", get.url) };
    let page = render_public(&server, "/details/7", LIMITS, get, |_| {
        Err(CallFailure::new(
            CallFailureKind::Unavailable,
            "no row in vault",
        ))
    })
    .unwrap();
    assert!(!page.html.contains("vault"));
    assert_eq!(page.failures, ["item: no row in vault"]);
}

/// The refusal names the link, which holds a part of the address or of a reply.
#[test]
fn a_page_refused_while_it_settles_shows_and_logs_nothing_of_the_request() {
    let link = "link href=\"/\" testId=\"list-link\"";
    let fixture = include_str!("../tests/route-requests/app.contract");
    for (value, url, reply) in [
        (
            r#"(id.includes("vault") ? `/${id}` : "/")"#,
            "/items/vault-7?q=blue",
            "first",
        ),
        ("first.value", "/items/7?q=blue", "/vault-7"),
    ] {
        let source = edit(fixture, &[(link, &link.replace("\"/\"", value))]);
        let server = prepared(&source, None, &[]);
        let at = source
            .lines()
            .position(|l| l.contains("list-link"))
            .unwrap();
        let column = source.lines().nth(at).unwrap().find("href").unwrap() + 1;
        let place = format!("app.contract:{}:{column}: web.static-required", at + 1);
        let fetch = |_: Get<'_>| response(200, &json!({"value": reply}).to_string());
        for page in [
            render_compiled(&server, url, LIMITS, fetch).unwrap(),
            render_interactive(&server, url, LIMITS, fetch).unwrap(),
        ] {
            assert_eq!(page.status, 500, "{page:?}");
            assert!(
                page.html.contains("This route cannot be served"),
                "{page:?}"
            );
            assert!(page.refusal.as_ref().unwrap().contains("/vault-7"));
            let mut log = Vec::new();
            let page = page.logged(&mut log);
            let log = String::from_utf8(log).unwrap();
            assert!(log.starts_with("Cannot serve /items/:id: "), "{log}");
            assert!(log.ends_with(&format!("{place}\n")), "{log} {place}");
            assert_eq!(log.lines().count(), 1);
            for text in [&page.html, &log] {
                assert!(!text.contains("vault") && !text.contains("blue"), "{text}");
            }
        }
    }
}

#[test]
fn gateway_errors_identify_the_read_without_disclosing_the_request_or_reply() {
    let source = edit(FIXTURE, &[(r#"failed(shelf) ? "Ask in the shop" : "#, "")]);
    let source = source.replace("stock(route.params.id)", "stock(item.name)");
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("app.contract"), source).unwrap();
    let manifest = MANIFEST.replacen('{', r#"{"lang":"fr-CA","#, 1);
    std::fs::write(dir.path().join("app.json"), manifest).unwrap();
    let server = prepare(dir.path()).unwrap();
    for (status, requests, reason) in [
        (502, 8, "The view did not handle a failed resource"),
        (502, LIMITS.requests, "Read request limit exceeded"),
        (504, 8, "The request deadline expired"),
    ] {
        let limits = Limits { requests, ..LIMITS };
        let start = Instant::now();
        let now = std::sync::Mutex::new(start);
        let fetch = |get: Get<'_>| {
            if get.resource == "item" {
                return response(200, r#"{"name":"reply-secret","price":40}"#);
            }
            // The stock is also asked for before the product is there.
            if status == 504 && get.url.contains("reply-secret") {
                *now.lock().unwrap() = start + LIMITS.render_timeout;
            }
            response(503, "reply-secret")
        };
        let page = server
            .respond(
                "/products/param-secret?token=query-secret",
                limits,
                fetch,
                None,
                || *now.lock().unwrap(),
                true,
            )
            .unwrap();
        assert_eq!(page.status, status);
        assert!(page.html.contains("Page indisponible"), "{page:?}");
        let mut log = Vec::new();
        let page = page.logged(&mut log);
        let log = String::from_utf8(log).unwrap();
        assert_eq!(log.lines().count(), 1);
        for part in [
            "/products/:id",
            &status.to_string(),
            "shelf",
            "app.contract:22:",
            if status == 504 { "30000 ms" } else { "0 ms" },
            reason,
        ] {
            assert!(log.contains(part), "{part}: {log}");
        }
        for text in [&page.html, &log] {
            assert!(!text.contains("secret"), "{text}");
        }
    }
}

#[test]
fn a_scriptless_refusal_names_the_control_with_the_handler() {
    let server = prepared(FIXTURE, None, &[]);
    let at = FIXTURE
        .lines()
        .position(|l| l.contains("press=save"))
        .unwrap();
    let page =
        render_compiled(&server, "/products/7", LIMITS, |_| -> Response { panic!() }).unwrap();
    let log = page.log.unwrap();
    assert!(
        log.contains(&format!("app.contract:{}:", at + 1)) && log.contains("/products/:id"),
        "{log}"
    );
}

#[test]
fn a_deadline_without_a_declaration_names_the_root_instance() {
    let source = r#"routes nav:
  shop "/" render=build:
    product "/products/:id" render=request
component App:
  view:
    Child()
component Child():
  view:
    text "Shop"
"#;
    let limits = Limits {
        render_timeout: Duration::ZERO,
        ..LIMITS
    };
    // No read has started when the time is up, so none is to blame.
    for (source, interactive) in [(source, false), (FIXTURE, true)] {
        let server = prepared(source, None, &[]);
        let page = server
            .respond(
                "/products/7",
                limits,
                |_: Get<'_>| -> Response { panic!() },
                None,
                Instant::now,
                interactive,
            )
            .unwrap();
        assert_eq!(page.status, 504);
        let log = page.log.unwrap();
        assert!(log.contains(" ms: component App: "), "{log}");
    }
}

#[test]
fn the_first_unhandled_declaration_wins_when_the_second_fails_first() {
    let source = edit(FIXTURE, &[(r#"failed(shelf) ? "Ask in the shop" : "#, "")]);
    let server = prepared(&source, None, &[]);
    // Release the first read only after the server consumes the second 503.
    struct Body(Option<std::sync::mpsc::Sender<()>>);
    impl io::Read for Body {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Ok(0)
        }
    }
    impl Drop for Body {
        fn drop(&mut self) {
            if let Some(done) = &self.0 {
                let _ = done.send(());
            }
        }
    }
    let (done, wait) = std::sync::mpsc::channel();
    let wait = std::sync::Mutex::new(wait);
    let page = render_interactive(&server, "/products/7", LIMITS, |get| {
        let body = match get.resource {
            "item" => {
                wait.lock()
                    .unwrap()
                    .recv_timeout(LIMITS.fetch_timeout)
                    .unwrap();
                Body(None)
            }
            "shelf" => Body(Some(done.clone())),
            name => panic!("unexpected read {name}"),
        };
        Ok(Upstream {
            status: 503,
            headers: vec![],
            body,
        })
    })
    .unwrap();
    assert_eq!(page.status, 502);
    let log = page.log.unwrap();
    assert!(
        log.contains("resource item") && log.contains("app.contract:21:"),
        "{log}"
    );
}
