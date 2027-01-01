use super::*;
use std::{io::Cursor, sync::Barrier, sync::Mutex, time::Duration};

const FIXTURE: &str = include_str!("../tests/request-public/app.contract");
const APP: &str = include_str!("../tests/request-public/app.ts");
const MANIFEST: &str = include_str!("../tests/request-public/app.json");
const LIMITS: Limits = Limits {
    requests: 4,
    waves: 3,
    reply_bytes: 1 << 20,
    total_bytes: 1 << 21,
    fetch_timeout: Duration::from_secs(10),
    render_timeout: Duration::from_secs(30),
};

fn prepared(source: &str, app: &str, public: &[&str]) -> Result<Server, String> {
    prepared_with(MANIFEST, source, &[("app.ts", app)], public)
}

fn app_of(manifest: &str, source: &str, files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let own = [("app.contract", source), ("app.json", manifest)];
    for (name, text) in own.iter().chain(files) {
        let path = dir.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    dir
}

fn prepared_with(
    manifest: &str,
    source: &str,
    files: &[(&str, &str)],
    public: &[&str],
) -> Result<Server, String> {
    let dir = app_of(manifest, source, files);
    prepare_public(dir.path(), public).map_err(|errors| errors[0].message.clone())
}

fn server(source: &str) -> Server {
    prepared(source, APP, &["lookup"]).unwrap()
}

fn edit(edits: &[(&str, &str)]) -> String {
    edits.iter().fold(FIXTURE.to_owned(), |source, (from, to)| {
        assert_eq!(source.matches(from).count(), 1, "{from}");
        source.replacen(from, to, 1)
    })
}

fn no_get(get: Get<'_>) -> io::Result<Upstream<io::Empty>> {
    panic!("unexpected GET {}", get.url)
}

fn ask(
    server: &Server,
    limits: Limits,
    resolve: impl Fn(Ask<'_>) -> Result<Json, CallFailure> + Sync,
) -> Answer {
    render_public(server, "/details/7", limits, no_get, resolve).expect("a request route")
}

fn data(html: &str) -> Json {
    let (_, rest) = html
        .split_once("<script type=\"application/json\"")
        .unwrap();
    let (_, rest) = rest.split_once('>').unwrap();
    serde_json::from_str(rest.split_once("</script>").unwrap().0).unwrap()
}

#[test]
fn two_requests_at_once_each_show_the_answer_of_their_own_host() {
    let server = server(FIXTURE);
    let both = Barrier::new(2);
    std::thread::scope(|scope| {
        for (id, title) in [("7", "Lamp"), ("8", "Chair")] {
            let (server, both) = (&server, &both);
            scope.spawn(move || {
                let titles = BTreeMap::from([(id, title)]);
                let url = format!("/details/{id}");
                let page = render_public(server, &url, LIMITS, no_get, |ask| {
                    both.wait();
                    assert_eq!((ask.source, ask.resource), ("lookup", "item"));
                    Ok(json!({"title": titles[ask.args[0].as_str().unwrap()]}))
                })
                .unwrap();
                assert_eq!((page.status, &page.refusal), (200, &None));
                assert!(page.html.contains(&format!(">{title}</h1>")), "{page:?}");
                let body = json!({"title": title}).to_string();
                let sent = json!({"0": {format!("[\"{id}\"]"): {"status": 200, "body": body}}});
                assert_eq!(data(&page.html), sent);
                assert!(page.left_out.is_empty());
                let headers: BTreeMap<_, _> = page.headers().collect();
                assert_eq!(headers["Cache-Control"], "no-store");
            });
        }
    });
}

#[test]
fn the_document_holds_only_declared_fields_and_no_markup_of_an_answer() {
    let title = "</script><img src=x>";
    let page = ask(&server(FIXTURE), LIMITS, |_| {
        Ok(json!({"title": title, "owner": "the owner"}))
    });
    assert_eq!(page.status, 200, "{page:?}");
    assert!(!page.html.contains("the owner"));
    assert!(!page.html.contains("<img"));
    let body = data(&page.html)["0"]["[\"7\"]"]["body"].clone();
    assert_eq!(body, json!({"title": title}).to_string());
}

/// A page that shows the code and the message of a failed read.
fn told() -> Server {
    let code = r#"text (match failure(item) { case some(f) => `${f.code}:${f.message}`, case none => "Answered" })"#;
    server(&edit(&[(
        r#"text failed(item) ? "No answer" : "Answered""#,
        code,
    )]))
}

#[test]
fn a_misfit_or_a_failure_shows_as_a_failed_read_without_its_text() {
    let told = told();
    let refused = |code: &str| {
        CallFailure::with_source_code(
            CallFailureKind::Unavailable,
            "at the vault",
            Some(code.into()),
        )
    };
    for (answer, code) in [
        (Ok(json!({"title": 7, "note": "the vault"})), "shape"),
        (Ok(json!({"name": "the vault"})), "shape"),
        (Ok(Json::Null), "shape"),
        (Err(refused("gone")), "gone"),
    ] {
        let page = ask(&told, LIMITS, |_| answer.clone());
        assert_eq!(page.status, 200, "{page:?}");
        assert!(page.html.contains(&format!(">{code}:<")), "{page:?}");
        assert!(!page.html.contains("the vault"));
        let sent = data(&page.html)["0"]["[\"7\"]"].clone();
        assert_eq!((&sent["code"], sent.get("body")), (&json!(code), None));
    }
    let unhandled = edit(&[(r#"failed(item) ? "No answer" : "Answered""#, "\"Shown\"")]);
    let page = ask(&server(&unhandled), LIMITS, |_| Err(refused("gone")));
    assert_eq!(page.status, 502);
}

#[test]
fn a_read_of_the_host_counts_against_every_limit() {
    let server = server(FIXTURE);
    let answer = |_: Ask<'_>| Ok(json!({"title": "Lamp"}));
    let size = json!({"title": "Lamp"}).to_string().len();
    for (limits, status) in [
        (LIMITS, 200),
        (
            Limits {
                reply_bytes: size,
                ..LIMITS
            },
            200,
        ),
        (
            Limits {
                reply_bytes: size - 1,
                ..LIMITS
            },
            502,
        ),
        (
            Limits {
                total_bytes: size - 1,
                ..LIMITS
            },
            502,
        ),
        (
            Limits {
                requests: 0,
                ..LIMITS
            },
            502,
        ),
        (Limits { waves: 0, ..LIMITS }, 502),
    ] {
        assert_eq!(ask(&server, limits, answer).status, status);
    }
    let long = ask(&server, LIMITS, |_| {
        Ok(json!({"title": "x".repeat(600_000)}))
    });
    assert_eq!(long.status, 200);
    assert_eq!(long.left_out, BTreeSet::from(["item".to_owned()]));
    assert!(long.html.len() < 600_000);
}

#[test]
fn a_late_answer_fails_the_read_and_a_late_page_is_not_sent() {
    let server = told();
    let start = Instant::now();
    for (render_timeout, status) in [(LIMITS.render_timeout, 200), (LIMITS.fetch_timeout, 504)] {
        let clock = Mutex::new(start);
        let resolve = |ask: Ask<'_>| {
            *clock.lock().unwrap() = ask.deadline;
            Ok(json!({"title": "Late"}))
        };
        let limits = Limits {
            render_timeout,
            ..LIMITS
        };
        let now = || *clock.lock().unwrap();
        let page = server
            .respond("/details/7", limits, no_get, Some(&resolve), now, true)
            .unwrap();
        assert_eq!(page.status, status, "{page:?}");
        assert!(!page.html.contains("Late"));
        assert_eq!(page.html.contains(">timeout:<"), status == 200);
        if status == 200 {
            assert_eq!(data(&page.html)["0"]["[\"7\"]"]["code"], "timeout");
            assert_eq!(page.failures, ["item: timed out"]);
        }
    }
}

/// The browser asks for `price` and for the GET that depends on it. The server never does.
#[test]
fn a_source_that_the_host_does_not_name_stays_with_the_browser() {
    let source = edit(&[
        (
            "component App:",
            "type Size = {\n  width: number,\n  unit: string,\n  note: string?,\n}\ntype Stock = {\n  left: number,\n}\nsource stock(price: number) -> Stock:\n  url \"https://shop.example/api/{price}\"\ncomponent App:",
        ),
        (
            "  action again",
            "  resource cost = price(route.params.id, Size(width=2, unit=\"cm\", note=none)) when open as shape number\n  resource shelf = stock(cost) when open && current(cost) as shape Stock else empty()\n  action again",
        ),
        (
            "        SaveButton()",
            "        text `${cost} ${shelf.left}`\n        SaveButton()",
        ),
    ]);
    // Without its gate the GET is due before its argument has arrived.
    let early = source.replacen(" && current(cost)", "", 1);
    let page = ask(&server(&early), LIMITS, |ask| {
        assert_eq!(ask.source, "lookup");
        Ok(json!({"title": "Lamp"}))
    });
    assert_eq!((page.status, &page.refusal), (200, &None));
    assert!(page.html.contains(">Lamp</h1>"));
    let rest = BTreeSet::from(["cost".to_owned(), "shelf".to_owned()]);
    assert_eq!(page.left_out, rest);

    // Without a resolver the browser asks for the named sources too, and for what depends on them.
    let named = prepared(&early, APP, &["lookup", "price"]).unwrap();
    let page = render_interactive(&named, "/details/7", LIMITS, no_get).unwrap();
    let all = ["cost", "item", "shelf"].map(str::to_owned);
    assert_eq!((page.status, page.left_out), (200, BTreeSet::from(all)));

    let both = prepared(&source, APP, &["lookup", "price"]).unwrap();
    let page = render_public(
        &both,
        "/details/7",
        LIMITS,
        |get| {
            assert_eq!(get.url, "https://shop.example/api/40.5");
            Ok(Upstream {
                status: 200,
                headers: vec![],
                body: Cursor::new(b"{\"left\":3}".to_vec()),
            })
        },
        |ask| match ask.source {
            "lookup" => Ok(json!({"title": "Lamp"})),
            _ => {
                assert_eq!(ask.args[1], json!({"width": 2, "unit": "cm", "note": null}));
                Ok(json!(40.5))
            }
        },
    )
    .unwrap();
    assert_eq!((page.status, page.left_out.len()), (200, 0), "{page:?}");
    assert!(page.html.contains(">40.5 3<"), "{page:?}");
}

#[test]
fn a_list_whose_next_page_depends_on_a_read_of_the_browser_stays_there() {
    let source = edit(&[
        ("component App:", "type Page = {\n  next: string?,\n}\nsource reviews(cursor: string) -> Page:\n  url \"https://shop.example/api/{cursor}\"\ncomponent App:"),
        ("  action again", "  resource cost = price(route.params.id, Size(width=2, unit=\"cm\", note=none)) when open as shape number\n  resource feed = reviews(cursor ?? \"first\")\n    pages cursor: string\n    next page => cost > 0 ? page.next : none\n    limit 3\n    when open\n  action again"),
        ("type Detail = {", "type Size = {\n  width: number,\n  unit: string,\n  note: string?,\n}\ntype Detail = {"),
        ("        SaveButton()", "        text `${cost} ${feed.length}`\n        SaveButton()"),
    ]);
    let page = ask(&server(&source), LIMITS, |_| Ok(json!({"title": "Lamp"})));
    assert_eq!((page.status, &page.refusal), (200, &None));
    let rest = BTreeSet::from(["cost".to_owned(), "feed".to_owned()]);
    assert_eq!(page.left_out, rest);
}

#[test]
fn a_page_without_a_host_for_its_source_leaves_the_read_to_the_browser() {
    for public in [&[][..], &["lookup"]] {
        let server = prepared(FIXTURE, APP, public).unwrap();
        let page = render_interactive(&server, "/details/7", LIMITS, |_| {
            Err::<Upstream<io::Empty>, _>(io::ErrorKind::Unsupported.into())
        })
        .unwrap();
        assert_eq!((page.status, &page.refusal), (200, &None));
        assert_eq!(page.left_out, BTreeSet::from(["item".to_owned()]));
        assert!(page.html.contains("></h1>"), "{page:?}");
    }
}

#[test]
fn a_guard_waits_for_the_answer_of_the_host() {
    let guarded = edit(&[
        (
            "render=request\n",
            "render=request:\n      when allowed else redirect list\n",
        ),
        (
            "  resource item",
            "  resource allowed = access() as shape bool else empty()\n  resource item",
        ),
    ]);
    let app = format!("{APP}export async function access(): Promise<boolean> {{ return true; }}\n");
    let server = prepared(&guarded, &app, &["lookup", "access"]).unwrap();
    for allowed in [true, false] {
        let asked = Mutex::new(Vec::new());
        let page = ask(&server, LIMITS, |ask| {
            asked.lock().unwrap().push(ask.source.to_owned());
            Ok(match ask.source {
                "access" => json!(allowed),
                _ => json!({"title": "Lamp"}),
            })
        });
        let asked = asked.into_inner().unwrap();
        if allowed {
            assert_eq!((page.status, &page.refusal), (200, &None));
            assert!(page.html.contains(">Lamp</h1>"), "{page:?}");
            assert_eq!(asked, ["access", "lookup"]);
        } else {
            assert_eq!((page.status, page.location.as_deref()), (302, Some("/")));
            assert_eq!(asked, ["access"], "the item stays unread");
        }
    }
    // Without an answer of the host the browser asks its guard.
    assert!(render_interactive(&server, "/details/7", LIMITS, no_get).is_none());
    let unnamed = prepared(&guarded, &app, &["lookup"]).unwrap();
    let page = render_public(&unnamed, "/details/7", LIMITS, no_get, |_| {
        panic!("the browser asks its guard")
    });
    assert!(page.is_none());
}

/// The document holds the first page, and the browser asks `app.ts` for the next one.
#[test]
fn a_host_answers_the_first_page_of_a_list() {
    let (paged, app) = paged();
    let server = prepared(&paged, &app, &["lookup"]).unwrap();
    let page = ask(&server, LIMITS, |ask| {
        assert_eq!(ask.args, [json!("7")]);
        Ok(json!({"title": "Lamp", "next": "two"}))
    });
    assert_eq!((page.status, &page.refusal), (200, &None));
    assert!(page.html.contains(">Lamp</h1>"), "{page:?}");
    assert!(page.left_out.is_empty());
    let body = json!({"title": "Lamp", "next": "two"}).to_string();
    let sent = json!({"0": {"[\"7\"]": {"status": 200, "body": body}}});
    assert_eq!(data(&page.html), sent);
}

#[test]
fn preparation_refuses_a_name_that_a_host_cannot_answer() {
    let refusal = |source: &str, name| prepared(source, APP, &[name]).err().unwrap();
    assert!(refusal(FIXTURE, "price").contains("No resource reads the public source price()"));
    let http = edit(&[
        ("component App:", "source lookup(id: string) -> Detail:\n  url \"https://shop.example/api/{id}\"\ncomponent App:"),
    ]);
    assert!(refusal(&http, "lookup").contains("only a function of app.ts"));
    let live = live();
    let error = prepared_with(SHARED, &live, &[("app.ts", APP)], &["lookup"])
        .err()
        .unwrap();
    assert!(error.contains("only a function of app.ts"), "{error}");
}

const SHARED: &str = r#"{"name":"Shared","app":{"id":"dev.exact.web.shared","name":"Shared"},"dataActor":{"scope":"session-reset","sources":["lookup"]}}"#;
const OWNED: &str = r#"{"name":"Owned","app":{"id":"dev.exact.web.owned","name":"Owned"},"modules":["app-sources"]}"#;
const MODULE: &str =
    "export function implementation() { return { lookup: id => ({ title: id }) }; }\n";
const RUST: &str = r#"use exact_app::Error;
use exact_types::Detail;

#[derive(Default)]
struct App;

exact_app::export!(App: lookup);

impl App {
    async fn lookup(&self, id: String) -> Result<Detail, Error> {
        Ok(Detail { title: id })
    }
}
"#;

/// The fixture for a build that cannot run its sources.
fn live() -> String {
    edit(&[("render=build", "render=client")])
}

/// The fixture and an `app.ts` whose `lookup` answers one page of a list.
fn paged() -> (String, String) {
    let source = edit(&[
        ("  title: string,", "  title: string,\n  next: string?,"),
        (
            "lookup(route.params.id) when open as shape Detail else empty()",
            "lookup(cursor ?? route.params.id)\n    pages cursor: string\n    next page => page.next\n    limit 3\n    when open\n    as shape Detail",
        ),
        ("text item.title", "text item.map(page => page.title).join(\" \")"),
    ]);
    let app = APP.replace("{title: string}", "{title: string, next: string | null}");
    let app = app.replace("${id}`", "${id}`, next: null");
    (source, app)
}

/// An app that reads an operation of a package and nothing of `app.ts`.
const PACKAGE: &str =
    include_str!("../../modules/packages/notifications/tests/request/app.contract");
const PACKAGES: &str = include_str!("../../modules/packages/notifications/tests/request/app.json");

#[test]
fn preparation_refuses_what_app_ts_does_not_answer_with_one_value() {
    let mut wrong = Vec::new();
    let mut refused = |manifest: &str, source: &str, files: &[(&str, &str)], name| {
        let prepared = prepared_with(manifest, source, files, &[name]).map(drop);
        if !matches!(&prepared, Err(error) if error.contains("only a function of app.ts")) {
            wrong.push((manifest.to_owned(), prepared));
        }
    };
    refused(PACKAGES, PACKAGE, &[], "notificationStatus");

    refused(MANIFEST, FIXTURE, &[("app.rs", RUST)], "lookup");

    let live = live();
    refused(OWNED, &live, &[("modules/web/index.mjs", MODULE)], "lookup");
    assert_eq!(wrong, []);
}

/// Only an app whose `app.ts` imports a stream can answer a resource with an iterator.
#[test]
fn preparation_refuses_a_function_that_can_return_an_iterator() {
    let manifest = r#"{"name":"Stream","app":{"id":"dev.exact.web.stream","name":"Stream"},"packages":["local/link"]}"#;
    let live = edit(&[("render=build", "render=client")]);
    let answer = |lookup: &str| {
        let app = format!("import {{ titles }} from \"local/link\";\n{lookup}");
        let files = [
            ("app.ts", app.as_str()),
            (
                "modules/link/module.contract",
                "module:\n  stream titles: string latest-value\n",
            ),
            (
                "modules/link/web/index.mjs",
                "export async function* titles() { yield 'Lamp'; }\n",
            ),
        ];
        prepared_with(manifest, &live, &files, &["lookup"]).map(drop)
    };
    let each = "for await (const title of titles())";
    let many =
        format!("export async function* lookup(id: string) {{ {each} yield {{ title }}; }}\n");
    let error = answer(&many).unwrap_err();
    assert!(error.contains("only a function of app.ts"), "{error}");
    let one = format!("export async function lookup(id: string): Promise<{{title: string}}> {{ {each} return {{ title }}; return {{ title: id }}; }}\n");
    assert_eq!(answer(&one), Ok(()));
}

#[test]
fn a_marked_list_leaves_out_what_does_not_match() {
    let marked = edit(&[
        (
            "  title: string,",
            "  title: string,\n  tags: string[] skip invalid,",
        ),
        ("text item.title", r#"text item.tags.join(" ")"#),
    ]);
    let app = APP.replace("{title: string}", "{title: string, tags: string[]}");
    let app = app.replace("${id}`", "${id}`, tags: []");
    let server = prepared(&marked, &app, &["lookup"]).unwrap();
    let page = ask(&server, LIMITS, |_| {
        Ok(json!({"title": "Lamp", "tags": ["new", 7, "red"]}))
    });
    assert_eq!(page.status, 200, "{page:?}");
    assert!(page.html.contains(">new red</h1>"), "{page:?}");
    let body = data(&page.html)["0"]["[\"7\"]"]["body"].clone();
    let sent: Json = serde_json::from_str(body.as_str().unwrap()).unwrap();
    assert_eq!(sent, json!({"title": "Lamp", "tags": ["new", "red"]}));
}

/// The text of every file that the release of an app publishes.
fn published(manifest: &str, source: &str, files: &[(&str, &str)]) -> String {
    let app = app_of(manifest, source, files);
    let out = tempfile::tempdir().unwrap();
    crate::tests::publish(app.path(), out.path());
    let text = texts(out.path());
    assert!(text.contains("function readAnswers("));
    text
}

fn texts(out: &std::path::Path) -> String {
    let mut pending = vec![out.to_owned()];
    let mut text = String::new();
    while let Some(path) = pending.pop() {
        if path.is_dir() {
            pending.extend(std::fs::read_dir(path).unwrap().map(|e| e.unwrap().path()));
        } else if let Ok(script) = std::fs::read_to_string(path) {
            text += &script;
        }
    }
    text
}

/// The reader finds the answers of a host, lets the first turn ask again for the reads of a queue,
/// and finds the first page of a list of `app.ts`.
#[test]
fn an_app_publishes_only_the_parts_of_the_reader_that_its_reads_need() {
    let reader = [
        "row.signature??row.lastKey",
        "row.lastKey=row.signature=row.previousArgs=null",
        "JSON.stringify(entry.request.pageArgs)",
    ];
    let (paged, pages) = paged();
    let source = "source lookup(id: string) -> Detail:\n  url \"https://shop.example/api/{id}\"\ncomponent App:";
    let http = paged.replacen("component App:", source, 1);
    let live = live();
    let mut wrong = Vec::new();
    for (what, manifest, source, files, parts) in [
        (
            "app.ts",
            MANIFEST,
            FIXTURE,
            &[("app.ts", APP)][..],
            [true, true, false],
        ),
        (
            "dataActor",
            SHARED,
            &live,
            &[("app.ts", APP)],
            [false, true, false],
        ),
        (
            "pages",
            MANIFEST,
            &paged,
            &[("app.ts", &*pages)],
            [false, false, true],
        ),
        ("pages of a GET", MANIFEST, &http, &[], [false; 3]),
        ("app.rs", MANIFEST, FIXTURE, &[("app.rs", RUST)], [false; 3]),
        (
            "modules/web",
            OWNED,
            &live,
            &[("modules/web/index.mjs", MODULE)],
            [false; 3],
        ),
        ("package", PACKAGES, PACKAGE, &[], [false; 3]),
    ] {
        let text = published(manifest, source, files);
        let found = reader.map(|part| text.contains(part));
        if found != parts {
            wrong.push((what, found));
        }
    }
    assert_eq!(wrong, []);
}

#[test]
fn documents_and_fragments_both_check_source_arguments() {
    let (source, pages) = paged();
    let app = app_of(MANIFEST, &source, &[("app.ts", &pages)]);
    for fragment in [None, Some("app".to_owned())] {
        let out = tempfile::tempdir().unwrap();
        let mut options = crate::tests::options(app.path(), out.path());
        options.fragment = fragment;
        let built = crate::build(&options);
        assert_eq!(built.exit_code, 0, "{:?}", built.findings);
        let text = texts(out.path());
        assert!(text.contains("source argument is not finite"));
        assert!(text.contains("pageSame("));
    }
}

#[test]
fn an_app_with_app_rs_or_modules_web_keeps_the_published_shell() {
    for (manifest, source, file) in [
        (MANIFEST, FIXTURE.to_owned(), ("app.rs", RUST)),
        (OWNED, live(), ("modules/web/index.mjs", MODULE)),
    ] {
        let server = prepared_with(manifest, &source, &[file], &[]).unwrap();
        let page = render_interactive(&server, "/details/7", LIMITS, no_get).unwrap();
        assert_eq!(page.status, 500, "{page:?}");
        let why = page.refusal.unwrap();
        assert_eq!(why, "Serve the published shell for lookup()");
    }
}

#[test]
fn a_scalar_route_checks_arguments_in_one_place() {
    let source = include_str!("../tests/request-adoption/app.contract")
        .replace("source stock(id: string)", "source stock(id: number)")
        .replace("stock(route.params.id)", "stock(0 / item.price)");
    let text = published(MANIFEST, &source, &[]);
    assert!(text.contains("function pageScalarGate("));
    assert!(text.contains("function routeGates("));
    assert!(!text.contains("function gates("));
}
