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
fn a_chain_of_fixed_sources_stays_on_the_server() {
    let mut source = String::from("source item(id: string) -> string:\n  url \"https://shop.example/{id}\"\ncomponent App:\n  state v0 = \"start\"\n");
    for i in 1..=40 {
        source.push_str(&format!(
            "  resource v{i} = item(v{}) else empty()\n",
            i - 1
        ));
    }
    source.push_str("  view:\n    text v40\n");
    let raw = contract::compile(&source).unwrap();
    let plan = Plan::new(&raw);
    assert!(!needs_browser(&plan, &plan.resources[39], &BTreeSet::new()));
}

/// A visitor must not choose the address that the server asks.
#[test]
fn a_source_whose_server_is_an_argument_stays_with_the_browser() {
    let source = edit(&[
        ("component App:", "type Stock = {\n  left: number,\n}\nsource stock(server: string) -> Stock:\n  url \"{server}/stock\"\nsource price(left: number) -> Stock:\n  url \"https://shop.example/price/{left}\"\ncomponent App:"),
        ("  action again", "  resource shelf = stock(`https://${route.params.id}.example`) when open as shape Stock else empty()\n  resource asked = price(shelf.left) when open as shape Stock else empty()\n  resource later = price(asked.left) when open as shape Stock else empty()\n  action again"),
        ("        SaveButton()", "        text `${shelf.left} ${asked.left} ${later.left}`\n        SaveButton()"),
    ]);
    let page = ask(&server(&source), LIMITS, |_| Ok(json!({"title": "Lamp"})));
    assert_eq!((page.status, &page.refusal), (200, &None));
    assert_eq!(
        page.left_out,
        ["shelf", "asked", "later"].map(str::to_owned).into()
    );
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
    let answer = |manifest: &str, lookup: &str| {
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

    let one = format!("export async function lookup(id: string): Promise<{{title: string}}> {{ {each} return {{ title }}; return {{ title: id }}; }}\n");
    let owned = manifest.replacen('{', r#"{"modules":["app-sources"],"#, 1);
    for (manifest, why) in [
        (manifest, "only a function of app.ts"),
        (&owned, "async iterator"),
    ] {
        let error = answer(manifest, &many).unwrap_err();
        assert!(error.contains(why), "{error}");
    }
    assert_eq!(answer(manifest, &one), Ok(()));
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
        let refused: Vec<_> = server.refusals().collect();
        assert_eq!(refused, [("/details/:id", why.as_str())]);
    }
}

fn seven(server: &Server) {
    let page = ask(server, LIMITS, |ask| {
        assert_eq!(ask.source, "lookup");
        Ok(json!({ "title": "Seven" }))
    });
    assert_eq!((page.status, &page.refusal), (200, &None));
    assert!(page.html.contains(">Seven</h1>"));
    assert!(page.left_out.is_empty());
}

#[test]
fn app_source_control() {
    seven(&server(FIXTURE));
}

#[test]
fn app_source_manifest_only() {
    let server = prepared_with(OWNED, FIXTURE, &[("app.ts", APP)], &["lookup"]).unwrap();
    seven(&server);
}

#[test]
fn app_source_rust_export_in_the_same_bundle_is_not_public() {
    let manifest = OWNED.replacen('{', r#"{"rust":{"module":{"package":"letters"}},"#, 1);
    let source = edit(&[(
        "  action again:",
        "  resource count = letters(route.params.id) when open as shape number else empty()\n  action again:",
    )]);
    let files = [
        ("app.ts", APP),
        (
            "logic/Cargo.toml",
            "[package]\nname = \"letters\"\nedition = \"2021\"\n[workspace]\n",
        ),
        (
            "logic/src/lib.rs",
            "#[no_mangle]\npub extern \"C\" fn letters() {}\n",
        ),
    ];
    let app = app_of(&manifest, &source, &files);
    let error = prepare_public(app.path(), &["letters"]).err().unwrap();
    let why =
        "A host can answer only a function of app.ts that returns one value, unlike letters()";
    assert_eq!(error[0].message, why);
}

fn notifications(gate: &str) -> String {
    let read = format!("  resource status = notificationStatus() when {gate} as shape NotificationStatus else empty()\n  action again:");
    let source = edit(&[("  action again:", &read)]);
    let import = PACKAGE.lines().next().unwrap();
    format!("{import}\n\n{source}")
}

#[test]
fn app_source_other_package() {
    let source = notifications("!open");
    let server = prepared_with(PACKAGES, &source, &[("app.ts", APP)], &["lookup"]).unwrap();
    seven(&server);
}

#[test]
fn app_source_active_package_names_the_read_and_route() {
    let refused = |server: &Server, url: &str, route: &str| {
        let page =
            render_public(server, url, LIMITS, no_get, |_| panic!("unexpected call")).unwrap();
        assert!(page.html.is_empty());
        let why = page.refusal.unwrap();
        let needs = format!("{route} needs notificationStatus()");
        assert!(why.starts_with(&needs) && why.contains("package"), "{why}");
    };
    let settings = (
        "render=request\n",
        "render=request\n    settings \"/settings\" render=request\n",
    );
    for (gate, url, route, others) in [
        ("open", "/details/8", "detail", false),
        // A path parameter is never empty, so the route alone opens this gate.
        ("route.params.id != \"\"", "/details/8", "detail", false),
        ("route.params.id == \"8\"", "/details/8", "/details/8", true),
        ("route.name == \"settings\"", "/settings", "settings", true),
    ] {
        let source = notifications(gate).replacen(settings.0, settings.1, 1);
        let server = prepared_with(PACKAGES, &source, &[("app.ts", APP)], &["lookup"]).unwrap();
        refused(&server, url, route);
        if others {
            seven(&server);
            // The other gate depends on the address, which only a request has.
            let refusals: Vec<_> = server.refusals().map(|(path, _)| path).collect();
            let expected = (route == "settings").then_some("/settings");
            assert_eq!(refusals, Vec::from_iter(expected));
        }
    }
    let server = prepared_with(PACKAGES, PACKAGE, &[], &[]).unwrap();
    refused(&server, "/details/7", "detail");
}

#[test]
fn app_source_reply_opens_a_package_read() {
    let source = notifications("item.title == \"Seven\"");
    let server = prepared_with(PACKAGES, &source, &[("app.ts", APP)], &["lookup"]).unwrap();
    let page = ask(&server, LIMITS, |_| Ok(json!({ "title": "Eight" })));
    assert_eq!((page.status, page.refusal), (200, None));
    let page = ask(&server, LIMITS, |_| Ok(json!({ "title": "Seven" })));
    assert!(page.html.is_empty());
    let why = page.refusal.unwrap();
    assert!(
        why.starts_with("/details/7 needs notificationStatus()"),
        "{why}"
    );
}

#[test]
fn app_source_private_argument_leaves_an_open_package_read_refused() {
    let source = edit(&[(
        "  action again:",
        "  resource hidden = privateFlag() as shape bool else empty()\n  resource kind = kindOf(x=hidden) when route.params.id == \"8\" as shape string else empty()\n  action again:",
    )]);
    let source = format!("use kindOf from \"local/link\"\n\n{source}");
    let manifest = MANIFEST.replacen('{', r#"{"packages":["local/link"],"#, 1);
    let app = format!("{APP}export async function privateFlag() {{ return true; }}\n");
    let files = [
        ("app.ts", app.as_str()),
        (
            "modules/link/module.contract",
            "module:\n  read kindOf(x: bool) -> string\n",
        ),
        (
            "modules/link/web/index.mjs",
            "export const kindOf = async x => String(x);\n",
        ),
    ];
    let server = prepared_with(&manifest, &source, &files, &["lookup"]).unwrap();
    let page = ask(&server, LIMITS, |_| Ok(json!({ "title": "Seven" })));
    assert_eq!((page.status, page.refusal), (200, None));
    let page = render_public(&server, "/details/8", LIMITS, no_get, |_| {
        panic!("unexpected call")
    });
    let why = page.unwrap().refusal.expect("an open package read");
    assert!(why.starts_with("/details/8 needs kindOf()"), "{why}");
}

#[test]
fn app_source_answers_beside_the_package_actions_of_a_reader() {
    let source = notifications("!open")
        .replace("NotificationStatus from", "NotificationStatus, requestNotificationPermission, scheduleLocal from")
        .replace("  action again:", "  mutation answer as shape NotificationStatus refreshes status\n  action allow:\n    send answer = requestNotificationPermission()\n  action remind:\n    scheduleLocal(id=\"lamp\", title=\"Ready\", tapUrl=path(\"list\"))\n  action again:")
        .replace("        text item.title", "        button \"Allow\" press=allow\n        button \"Remind\" press=remind\n        text item.title");
    let server = prepared_with(PACKAGES, &source, &[("app.ts", APP)], &["lookup"]).unwrap();
    seven(&server);
}

#[test]
fn app_source_private_gate_stays_in_the_browser() {
    let source = notifications("!open")
        .replace(
            "  resource item",
            "  resource hidden = privateFlag() as shape bool else empty()\n  resource item",
        )
        .replace("when open as shape Detail", "when !hidden as shape Detail");
    let app = format!("{APP}export async function privateFlag() {{ return true; }}\n");
    let server = prepared_with(PACKAGES, &source, &[("app.ts", &app)], &["lookup"]).unwrap();
    let page = ask(&server, LIMITS, |_| {
        panic!("a private gate reached the host")
    });
    assert_eq!((page.status, page.refusal), (200, None));
    assert_eq!(
        page.left_out,
        BTreeSet::from(["hidden".into(), "item".into()])
    );

    let source = notifications("!hidden").replace(
        "  resource item",
        "  resource hidden = privateFlag() as shape bool else empty()\n  resource item",
    );
    let server = prepared_with(PACKAGES, &source, &[("app.ts", &app)], &["lookup"]).unwrap();
    let page = ask(&server, LIMITS, |_| Ok(json!({ "title": "Seven" })));
    assert_eq!((page.status, page.refusal), (200, None));
    assert_eq!(
        page.left_out,
        BTreeSet::from(["hidden".into(), "status".into()])
    );
}

#[test]
fn app_source_read_that_waits_for_a_package_stays_in_the_browser() {
    let source = notifications("!open").replace(
        "when open as shape Detail",
        "when status.state != \"granted\" as shape Detail",
    );
    let server = prepared_with(PACKAGES, &source, &[("app.ts", APP)], &["lookup"]).unwrap();
    let page = ask(&server, LIMITS, |_| {
        panic!("a package gate reached the host")
    });
    assert_eq!((page.status, page.refusal), (200, None));
    assert_eq!(page.left_out, BTreeSet::from(["item".into()]));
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

fn release_at(app: &Path, out: std::path::PathBuf) -> crate::Build {
    crate::Build {
        app: app.into(),
        out,
        development: false,
        fragment: None,
    }
}

#[test]
fn a_private_server_belongs_to_one_publication_and_can_only_narrow_its_sources() {
    use sha2::{Digest, Sha256};
    use std::fs;
    let source = edit(&[("render=build", "render=cached")]);
    let app = app_of(MANIFEST, &source, &[("app.ts", APP)]);
    let temp = tempfile::tempdir().unwrap();
    let build = |out: &str| release_at(app.path(), temp.path().join(out));
    let site = build("dist");
    let ordinary = crate::build_unmeasured(&build("ordinary"));
    let built = build_public(&site, None, &["lookup"]);
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    assert_eq!(ordinary.result["files"], built.result["files"]);
    for file in &built.artifacts {
        let path = Path::new(&file.path);
        let relative = path.strip_prefix(&site.out).unwrap();
        assert_eq!(
            fs::read(path).unwrap(),
            fs::read(build("ordinary").out.join(relative)).unwrap()
        );
    }
    let archive = &built.result["request_server"];
    let file = Path::new(archive["path"].as_str().unwrap());
    let pin = archive["sha256"].as_str().unwrap();
    let load = |names: &[&str]| load_public(&site.out, file, pin, names);
    let server = load(&["lookup"]).unwrap();
    seven(&server);
    assert!(render_public(&server, "/", LIMITS, no_get, |_| panic!()).is_none());
    let private = ask(&load(&[]).unwrap(), LIMITS, |_| {
        panic!("lookup was withdrawn")
    });
    assert!(private.left_out.contains("item"));
    assert!(load(&["lookup", "price"])
        .err()
        .unwrap()
        .contains("did not allow price"));

    let original = fs::read(file).unwrap();
    let mut edited: Json = serde_json::from_slice(&original).unwrap();
    edited["public"] = json!(["lookup", "price"]);
    fs::write(file, edited.to_string()).unwrap();
    assert!(load(&["lookup", "price"])
        .err()
        .unwrap()
        .contains("changed"));
    // Even an independently pinned file must pass the same eligibility checks as preparation.
    let edited_pin = format!("{:x}", Sha256::digest(edited.to_string()));
    let why = load_public(&site.out, file, &edited_pin, &["price"])
        .err()
        .unwrap();
    assert!(why.contains("No resource reads"), "{why}");
    edited["version"] = json!("other");
    let bytes = edited.to_string();
    fs::write(file, &bytes).unwrap();
    let other = format!("{:x}", Sha256::digest(&bytes));
    let version = load_public(&site.out, file, &other, &[]).err().unwrap();
    assert!(version.contains("version"), "{version}");
    fs::write(file, original).unwrap();

    fs::write(
        app.path().join("app.contract"),
        source.replace("All details", "All items"),
    )
    .unwrap();
    let other = build("other");
    assert_eq!(crate::build_unmeasured(&other).exit_code, 0);
    assert!(load_public(&other.out, file, pin, &[])
        .err()
        .unwrap()
        .contains("publication"));
    let extra = site.out.join("extra");
    fs::write(&extra, "unexpected").unwrap();
    assert!(load(&[]).err().unwrap().contains("Unexpected file extra"));
    fs::rename(extra, temp.path().join("extra")).unwrap();
    let module = built
        .artifacts
        .iter()
        .find(|a| a.path.ends_with(".mjs"))
        .unwrap();
    let bytes = fs::read(&module.path).unwrap();
    fs::write(&module.path, "changed").unwrap();
    assert!(load(&[]).err().unwrap().contains(".mjs changed"));
    fs::write(&module.path, bytes).unwrap();
    let path = site.out.join("routes/1.html");
    fs::write(&path, "changed").unwrap();
    assert!(load(&[]).err().unwrap().contains("routes/1.html"));
    fs::rename(path, temp.path().join("removed")).unwrap();
    assert!(load(&[]).err().unwrap().contains("missing"));
}

#[test]
fn request_export_refuses_a_scalar_split_and_a_cached_only_publication() {
    let source = r#"routes nav:
  home "/"
  second "/second/:id" render=request
component App:
  state n = 0
  action step:
    n = n + 1
  view:
    column:
      if top(nav).name == "home":
        link "Second" href="/second/item"
      if top(nav).name == "second":
        link "Home" href="/"
      button `Step ${n}` press=step
"#;
    let cached = FIXTURE.replace("render=request", "render=cached");
    for (source, word) in [(source, "regions"), (cached.as_str(), "render=cached")] {
        let app = app_of(MANIFEST, source, &[("app.ts", APP)]);
        let site = release_at(app.path(), app.path().join("site"));
        let result = build_public(&site, None, &[]);
        assert_ne!(result.exit_code, 0);
        assert!(
            result.findings[0].message.contains(word),
            "{:?}",
            result.findings
        );
        assert!(!site.out.exists());
    }
}

#[test]
fn request_export_leaves_editors_on_the_client_route() {
    let source = edit(&[
        ("routes nav:", "atom mention prefix=\"@\"\nroutes nav:"),
        (
            "render=request",
            "render=request\n    compose \"/compose\" render=client",
        ),
        ("component App:", "component App:\n  state draft = \"\""),
        (
            "      else:",
            r#"      elif route.name == "compose":
        textarea aria-label="Draft" bind=draft markup="markdown" atoms="mention"
      else:"#,
        ),
    ]);
    let server = export_editor_app(MANIFEST, &source);
    seven(&server);
    assert!(render_public(&server, "/compose", LIMITS, no_get, |_| panic!()).is_none());
}

#[test]
fn request_export_with_root_handles() {
    let source = edit(&[
        ("render=build", "render=client"),
        ("component App:", "component App:\n  state draft = \"\""),
        (
            "      else:",
            r#"      else:
        textarea aria-label="Draft" bind=draft markup="markdown" -exact-block-handles=true"#,
        ),
    ]);
    let mut manifest: serde_json::Value = serde_json::from_str(MANIFEST).unwrap();
    manifest["web_routes"] = json!({"client_shell":true});
    let app = app_of(&manifest.to_string(), &source, &[("app.ts", APP)]);
    check_answered_markup(app.path());
}

fn export_editor_app(manifest: &str, source: &str) -> Server {
    let app = app_of(manifest, source, &[("app.ts", APP)]);
    let site = release_at(app.path(), app.path().join("site"));
    let built = build_public(&site, None, &["lookup"]);
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    let archive = &built.result["request_server"];
    let file = Path::new(archive["path"].as_str().unwrap());
    let pin = archive["sha256"].as_str().unwrap();
    load_public(&site.out, file, pin, &["lookup"]).unwrap()
}

#[test]
fn request_export_guarded_editor() {
    let source = edit(&[
        ("render=request", "render=request\n    compose \"/compose\" render=request:\n      when allowed else redirect list"),
        ("component App:", "component App:\n  state draft = \"\"\n  resource allowed = access() as shape bool else empty()"),
        ("      else:", r#"      elif route.name == "compose":
        textarea aria-label="Draft" bind=draft markup="markdown" -exact-block-handles=true
      else:"#),
    ]);
    let code =
        format!("{APP}export async function access(): Promise<boolean> {{ return true; }}\n");
    let app = app_of(MANIFEST, &source, &[("app.ts", &code)]);
    let site = release_at(app.path(), app.path().join("site"));
    let built = build_public(&site, None, &["lookup"]);
    assert_ne!(built.exit_code, 0);
    assert_eq!(
        built.findings[0].message,
        "--request-server cannot export live Markdown"
    );
}

#[test]
fn request_export_covered_editor() {
    let source = FIXTURE
        .split_once("  view:")
        .unwrap()
        .0
        .replace("render=build", "render=client")
        + r#"  state draft = ""
  view:
    main height="100%" navigationKey=`${top(nav).id}` navigate=follow:
      for visit in stack(nav) key=visit.id:
        column navigationKey=`${visit.id}` height="100%":
          if visit.name == "list":
            textarea aria-label="Draft" bind=draft markup="markdown"
          else:
            scroll document scrollTop=300 flex=1 min-height=0:
              text item.title
"#;
    let app = app_of(MANIFEST, &source, &[("app.ts", APP)]);
    let site = release_at(app.path(), app.path().join("site"));
    let built = build_public(&site, None, &["lookup"]);
    assert_ne!(built.exit_code, 0);
    assert_eq!(
        built.findings[0].message,
        "--request-server cannot export live Markdown"
    );
    assert!(!site.out.exists());
}

#[test]
fn request_export_no_data_editor() {
    let source = r#"routes nav:
  list "/" render=build:
    compose "/compose" render=request
component App:
  state draft = ""
  view:
    textarea aria-label="Draft" bind=draft markup="markdown"
"#;
    let app = app_of(MANIFEST, source, &[]);
    let site = release_at(app.path(), app.path().join("site"));
    let built = build_public(&site, None, &[]);
    assert_ne!(built.exit_code, 0);
    assert!(!site.out.exists());
    assert_eq!(
        built.findings[0].message,
        "--request-server cannot export live Markdown"
    );
}

#[test]
fn request_export_names_unsupported_features_before_publishing() {
    let source = include_str!("../tests/request-adoption/app.contract");
    let surface = r#"canvas surface=meter() height=80 aria-label="Meter""#;
    let cases = [
        (
            "text fields with atoms",
            json!({}),
            r#"textarea bind=draft atoms="mention" aria-label="Draft""#,
        ),
        (
            "live Markdown",
            json!({"web_live_markdown":true}),
            r#"text item.name markup="markdown""#,
        ),
        (
            "live Markdown",
            json!({}),
            r#"if item.name == "Seven":
          textarea bind=draft markup="markdown" aria-label="Draft""#,
        ),
        (
            "server-driven surfaces",
            json!({}),
            "remote-surface:\n          text \"Slot\"",
        ),
        (
            "game surfaces",
            json!({"surfaces":{"meter":"m::Meter"}}),
            surface,
        ),
        (
            "drawing surfaces",
            json!({"web_drawers":{"meter":{"wasm":"drawer.wasm","memory_pages":1}}}),
            surface,
        ),
    ];
    for (name, mut manifest, view) in cases {
        manifest["app"] = json!({"id":"dev.exact.web.export","name":"Export"});
        let source = source.replace(
            "        SaveButton()",
            &format!("        {view}\n        SaveButton()"),
        );
        let source = if view.contains("textarea") {
            source.replace(
                "component App:",
                "atom mention prefix=\"@\"\ncomponent App:\n  state draft = \"\"",
            )
        } else {
            source
        };
        let app = app_of(&manifest.to_string(), &source, &[]);
        if name == "drawing surfaces" {
            let drawer = wat::parse_str(
                r#"(module
                (@custom "exact.drawer.layout" "{\"version\":3,\"args\":[]}")
                (memory (export "memory") 1 1)
                (global (export "__heap_base") i32 (i32.const 8))
                (func (export "draw_layout") (result i32) i32.const 1826105702)
                (func (export "draw_run") (param i32 i32 i32) (result i32) i32.const 0))"#,
            )
            .unwrap();
            std::fs::write(app.path().join("drawer.wasm"), drawer).unwrap();
        }
        let site = release_at(app.path(), app.path().join("site"));
        let recording = crate::build_record::Recording {
            toolchain: "test",
            previous: None,
            app_source_maps: false,
            surfaces: Some(|_, _, _, _| crate::SurfaceModule {
                files: Ok([("surface.wasm".into(), b"compiled".to_vec())].into()),
                sources: Vec::new(),
            }),
        };
        let result = build_public(&site, Some(&recording), &[]);
        assert_ne!(result.exit_code, 0, "{name}");
        assert_eq!(
            result.findings[0].message,
            format!("--request-server cannot export {name}")
        );
        assert!(!site.out.exists());
        assert!(app.path().read_dir().unwrap().all(|entry| {
            !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with("exact-request-")
        }));
    }
}

#[test]
fn request_export_refuses_event_streams_without_markdown() {
    // A router that replaces the page refuses streams before export sees them.
    let source = r#"routes nav:
  stock "/" render=build
source updates() -> number:
  url "https://shop.example/updates"
component App:
  state count = 0
  resource shelf = updates()
  action record:
    count = shelf
  view:
    text count.toString()
"#;
    let manifest = json!({
        "app":{"id":"dev.exact.web.export","name":"Export"},
        "event_streams":{"shelf":{"on_event":"record"}}
    });
    let app = app_of(&manifest.to_string(), source, &[]);
    let parent = tempfile::tempdir().unwrap();
    let site = release_at(app.path(), parent.path().join("dist"));
    let result = build_public(&site, None, &[]);
    assert_ne!(result.exit_code, 0);
    assert_eq!(
        result.findings[0].message,
        "--request-server cannot export event streams"
    );
    assert_eq!(parent.path().read_dir().unwrap().count(), 0);
}

#[cfg(unix)]
#[test]
fn request_export_refuses_non_utf8_paths_before_publishing() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let app = app_of(MANIFEST, FIXTURE, &[("app.ts", APP)]);
    let temp = tempfile::tempdir().unwrap();
    let invalid = temp.path().join(OsStr::from_bytes(b"build-\xff"));
    for site in [
        release_at(app.path(), invalid.join("dist")),
        release_at(app.path(), invalid.clone()),
        release_at(&invalid, temp.path().join("dist")),
    ] {
        let result = build_public(&site, None, &["lookup"]);
        assert_ne!(result.exit_code, 0);
        assert_eq!(result.findings[0].id, "web.usage");
        assert!(
            result.findings[0].message.contains("UTF-8"),
            "{:?}",
            result.findings
        );
        assert_eq!(temp.path().read_dir().unwrap().count(), 0);
    }
}

#[cfg(unix)]
#[test]
fn a_build_refuses_non_utf8_paths_by_name_before_writing() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let app = app_of(MANIFEST, FIXTURE, &[("app.ts", APP)]);
    let temp = tempfile::tempdir().unwrap();
    // The app exists, so only its name can be refused.
    let odd = temp.path().join(OsStr::from_bytes(b"app-\xff"));
    std::fs::create_dir(&odd).unwrap();
    for name in ["app.contract", "app.json", "app.ts"] {
        std::fs::copy(app.path().join(name), odd.join(name)).unwrap();
    }
    let link = temp.path().join("link");
    std::os::unix::fs::symlink(&odd, &link).unwrap();
    let out = temp.path().join("dist");
    let odd_out = temp.path().join(OsStr::from_bytes(b"site-\xff"));
    for (site, place, name) in [
        (release_at(&odd, out.clone()), "app", "app-\u{fffd}"),
        (release_at(&link, out.clone()), "app", "app-\u{fffd}"),
        (release_at(app.path(), odd_out), "output", "site-\u{fffd}"),
    ] {
        let results = [
            crate::build(&site),
            crate::build_dev(&site, &mut crate::DevSession::default()),
        ];
        for result in results {
            assert_ne!(result.exit_code, 0);
            let finding = &result.findings[0];
            assert_eq!(finding.id, "web.usage");
            let start = format!("The {place} path is not UTF-8: ");
            assert!(finding.message.starts_with(&start), "{finding:?}");
            assert!(finding.message.contains(name), "{finding:?}");
        }
        assert_eq!(temp.path().read_dir().unwrap().count(), 2);
        assert_eq!(odd.read_dir().unwrap().count(), 3);
    }
}

#[cfg(unix)]
#[test]
fn request_export_rollback_leaves_a_completed_sibling_loadable() {
    use sha2::{Digest, Sha256};
    let app = app_of(MANIFEST, FIXTURE, &[("app.ts", APP)]);
    let parent = tempfile::tempdir().unwrap();
    let site = |name: &str| release_at(app.path(), parent.path().join(name));
    let first = site("blocked");
    let second = site("dist");
    std::os::unix::fs::symlink("absent", &first.out).unwrap();

    // Pause the first build after staging its private file, before the directory rename.
    let mut census = Census::default();
    census.offline = true;
    census.prepare_requests = Some(Preparation::for_export(&["lookup"]));
    let prepared = crate::prepare_recorded(&first, &mut census).unwrap();
    let digests = prepared
        .files
        .iter()
        .map(|(name, data)| (name.clone(), format!("{:x}", Sha256::digest(data))))
        .collect();
    let archive = prepared
        .server
        .unwrap()
        .archive(&census, &prepared.plan)
        .unwrap();
    let pending = archive.stage(parent.path(), &digests).unwrap();
    let built = build_public(&second, None, &["lookup"]);
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    let error = output::publish_with_measure(&first.out, prepared.files, crate::Measure::RawOnly)
        .err()
        .unwrap();
    assert!(
        error.message.contains("publish staging directory"),
        "{error:?}"
    );
    drop(pending);

    let private = &built.result["request_server"];
    let file = Path::new(private["path"].as_str().unwrap());
    let pin = private["sha256"].as_str().unwrap();
    seven(&load_public(&second.out, file, pin, &["lookup"]).unwrap());
    assert_eq!(parent.path().read_dir().unwrap().count(), 3);
}

#[cfg(unix)]
#[test]
fn request_export_removes_only_its_own_private_file_on_failure() {
    use std::{
        fs,
        os::unix::fs::{symlink, PermissionsExt},
    };
    let app = app_of(MANIFEST, FIXTURE, &[("app.ts", APP)]);
    let temp = tempfile::tempdir().unwrap();
    let publish = |out| {
        build_public(
            &release_at(app.path(), temp.path().join(out)),
            None,
            &["lookup"],
        )
    };
    // The destination appears absent until rename tries to replace a link with a directory.
    symlink("absent", temp.path().join("blocked")).unwrap();
    let failed = || {
        let result = publish("blocked");
        assert_ne!(result.exit_code, 0);
        assert!(
            result.findings[0]
                .message
                .contains("publish staging directory"),
            "{:?}",
            result.findings
        );
    };
    failed();
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);

    let built = publish("dist");
    let private = Path::new(built.result["request_server"]["path"].as_str().unwrap());
    let bytes = fs::read(private).unwrap();
    failed();
    assert_eq!(fs::read(private).unwrap(), bytes);
    fs::set_permissions(private, fs::Permissions::from_mode(0o644)).unwrap();
    let again = publish("second");
    assert_eq!(again.exit_code, 0, "{:?}", again.findings);
    let other = Path::new(again.result["request_server"]["path"].as_str().unwrap());
    assert_ne!(other, private);
    assert_eq!(
        again.result["request_server"]["sha256"],
        built.result["request_server"]["sha256"]
    );
    assert_eq!(fs::read(other).unwrap(), bytes);
    assert_eq!(
        fs::metadata(other).unwrap().permissions().mode() & 0o777,
        0o600
    );
}

#[test]
fn request_export_restores_the_file_picker_and_managed_frame_display() {
    let picker = format!("{APP}\nexport function pickFiles(files: File[]) {{ return []; }}");
    let frames = MANIFEST.replacen(
        '{',
        r#"{"web_previews":{"origin":"https://preview.example"},"#,
        1,
    );
    let frame = edit(&[
        (
            "  derive route",
            "  state url = \"https://preview.example/view\"\n  derive route",
        ),
        (
            "        SaveButton()",
            r#"        SaveButton()
        iframe src=url sandbox="" frame-sizing="content-height" display="block" max-height=240"#,
        ),
    ]);
    let file = edit(&[(
        "        SaveButton()",
        r#"        input type="file" aria-label="Import""#,
    )]);
    for (manifest, source, ts) in [
        (OWNED, file, picker.as_str()),
        (frames.as_str(), frame, APP),
    ] {
        let app = app_of(manifest, &source, &[("app.ts", ts)]);
        check_answered_markup(app.path());
    }
}

#[test]
fn request_export_keeps_the_published_element_and_its_styles() {
    let cases = [
        (
            "media players",
            json!({}),
            r#"video src="/movie.mp4" aria-label="Movie""#,
        ),
        (
            "module views",
            json!({"modules":["map-view"]}),
            "map-view width=200 height=120",
        ),
        (
            "pointer",
            json!({}),
            r#"text "Touch" padding=(device.pointer == "coarse" ? 20 : 10)"#,
        ),
        (
            "size",
            json!({}),
            r#"text "Size" padding=(device.width >= 840 ? 20 : 10)"#,
        ),
    ];
    for (name, mut manifest, view) in cases {
        manifest["app"] = json!({"id":"dev.exact.web.export","name":"Export"});
        let mut source = FIXTURE.replace(
            "        SaveButton()",
            &format!("        {view}\n        SaveButton()"),
        );
        let mut files = vec![("app.ts", APP)];
        match name {
            "module views" => files.push(("modules/web/index.js", r#"
                export const abi = 1;
                export const roster = {'map-view': {}};
                export function create() {}
                export function setProps() {}
                export function destroy() {}
            "#)),
            "pointer" | "size" => source = source.replace(
                "component App:",
                "type Device = { pointer: string, width: number }\ncomponent App:\n  resource device = exactViewport() as shape Device",
            ),
            _ => {}
        }
        let app = app_of(&manifest.to_string(), &source, &files);
        check_answered_markup(app.path());
    }
}

fn check_answered_markup(app: &Path) {
    let site = release_at(app, app.join("dist"));
    let resolve = |s: &Server| ask(s, LIMITS, |_| Ok(json!({"title":"Seven"})));
    let expected = resolve(&prepare_public(app, &["lookup"]).unwrap());
    assert_eq!(expected.status, 200, "{:?}", expected.refusal);
    let built = build_public(&site, None, &["lookup"]);
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    let private = &built.result["request_server"];
    let file = Path::new(private["path"].as_str().unwrap());
    let pin = private["sha256"].as_str().unwrap();
    let answer = resolve(&load_public(&site.out, file, pin, &["lookup"]).unwrap());
    assert_eq!(answer.status, 200, "{:?}", answer.refusal);
    assert_eq!(answer.html, expected.html);
}

/// Pages that read their query, so the published scripts find each row by its whole path.
#[test]
fn a_list_with_a_query_answers_with_the_row_keys_of_the_published_page() {
    let source = include_str!("../../apps/web-fixture/app.contract");
    let edits = [
        (
            "type Product = {",
            "type Detail = {\n  title: string,\n}\ntype Product = {",
        ),
        (
            "  derive current = top(nav)\n",
            "  derive current = top(nav)\n  resource item = lookup(\"7\") as shape Detail else empty()\n",
        ),
        (
            "            h1 \"Objects for an invented room\"\n",
            "            h1 \"Objects for an invented room\"\n            text item.title\n",
        ),
        // Two rows with one key differ by their ordinals.
        ("id=\"loop-tray\"", "id=\"fold-box\""),
    ];
    let source = edits.iter().fold(source.to_owned(), |source, (from, to)| {
        assert_eq!(source.matches(from).count(), 1, "{from}");
        source.replacen(from, to, 1)
    });
    let article = include_str!("../../apps/web-fixture/article.contract");
    let picture = include_str!("../../apps/web-fixture/assets/object.svg");
    let files = [
        ("app.ts", APP),
        ("article.contract", article),
        ("assets/hero.svg", picture),
        ("assets/object.svg", picture),
    ];
    let manifest = include_str!("../../apps/web-fixture/app.json");
    let app = app_of(manifest, &source, &files);
    let parent = tempfile::tempdir().unwrap();
    let site = release_at(app.path(), parent.path().join("dist"));
    let built = build_public(&site, None, &["lookup"]);
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    let private = &built.result["request_server"];
    let file = Path::new(private["path"].as_str().unwrap());
    let pin = private["sha256"].as_str().unwrap();
    let loaded = load_public(&site.out, file, pin, &["lookup"]).unwrap();
    let prepared = prepare_public(app.path(), &["lookup"]).unwrap();
    for server in [&prepared, &loaded] {
        assert_eq!(server.refusals().count(), 0);
        for (url, rows) in [
            (
                "/products",
                &["fold-box:0", "fold-box:1", "paper-lamp:0"][..],
            ),
            ("/products?category=light", &["paper-lamp:0"]),
            ("/products?category=absent", &[]),
            ("/products/fold-box", &["fold-box:0", "fold-box:1"]),
        ] {
            let page = render_public(server, url, LIMITS, no_get, |_| {
                Ok(json!({"title": "From the host"}))
            })
            .unwrap();
            assert_eq!((page.status, &page.refusal), (200, &None), "{url}");
            for row in ["fold-box:0", "fold-box:1", "paper-lamp:0"] {
                let (id, ordinal) = row.split_once(':').unwrap();
                let key = format!("&quot;\\&quot;{id}\\&quot;:{ordinal}&quot;]]\"");
                assert_eq!(page.html.contains(&key), rows.contains(&row), "{url} {row}");
            }
        }
    }
}

#[test]
fn request_markup_keeps_the_row_targets_of_the_published_script() {
    let source = edit(&[
        (
            "  action again:",
            r#"  action edit:
    focus("entry")
    showPopover("tip", source="anchor")
  action again:"#,
        ),
        (
            "        SaveButton()",
            r#"        for key in ["a", "b"] key=key:
          button key id="anchor" press=edit
          input id="entry" aria-label="Entry"
          column id="tip" popover="manual":
            text key"#,
        ),
    ]);
    let page = ask(&server(&source), LIMITS, |_| Ok(json!({"title":"Lamp"})));
    assert_eq!((page.status, &page.refusal), (200, &None));
    for name in ["entry", "anchor", "tip"] {
        assert_eq!(page.html.matches(&format!(r#"id="{name}@"#)).count(), 2);
    }
}
