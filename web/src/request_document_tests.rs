use super::*;
use std::{io::Cursor, time::Duration};

const FIXTURE: &str = include_str!("../tests/request-adoption/app.contract");
const LIMITS: Limits = Limits {
    requests: 4,
    waves: 3,
    reply_bytes: 1 << 20,
    total_bytes: 1 << 21,
    fetch_timeout: Duration::from_secs(10),
    render_timeout: Duration::from_secs(30),
};

/// The longest answer that a document holds.
const LONG: usize = 512 * 1024;

fn app(source: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("app.contract"), source).unwrap();
    let manifest = include_str!("../tests/request-adoption/app.json");
    std::fs::write(dir.path().join("app.json"), manifest).unwrap();
    dir
}

fn server(source: &str) -> Server {
    prepare(app(source).path()).unwrap_or_else(|errors| panic!("{errors:?}"))
}

fn answer(url: &str) -> String {
    match url.rsplit_once('/').unwrap() {
        ("https://shop.example/api/product", id) => {
            json!({"name": format!("Lamp {id}"), "price": 40}).to_string()
        }
        ("https://shop.example/api/stock", _) => json!({"left": 3}).to_string(),
        _ => panic!("unexpected request {url}"),
    }
}

fn replaced(edits: &[(&str, &str)]) -> String {
    edits.iter().fold(FIXTURE.to_owned(), |source, (from, to)| {
        assert_eq!(source.matches(from).count(), 1, "{from}");
        source.replacen(from, to, 1)
    })
}

fn render<'a>(
    server: &Server,
    url: impl Into<Target<'a>>,
    limits: Limits,
    reply: impl Fn(&str) -> (u16, String) + Sync,
) -> Answer {
    render_interactive(server, url, limits, |get| {
        let (status, body) = reply(get.url);
        Ok(Upstream {
            status,
            headers: vec![],
            body: Cursor::new(body.into_bytes()),
        })
    })
    .expect("a request route")
}

fn found(url: &str) -> (u16, String) {
    (200, answer(url))
}

/// The data in a document, as a browser reads it, with the attributes of its element.
fn data(html: &str) -> (String, serde_json::Value) {
    let (_, rest) = html
        .split_once("<script type=\"application/json\"")
        .unwrap();
    let (attributes, rest) = rest.split_once('>').unwrap();
    let (text, _) = rest.split_once("</script>").unwrap();
    (attributes.to_owned(), serde_json::from_str(text).unwrap())
}

const SCROLL: &str = include_str!("../tests/request-adoption/scroll.contract");

/// The publisher checks the action and event signatures. The document graph must never
/// require a presenter for any of them, even when a new one joins the vocabulary.
#[test]
fn request_graph_leaves_every_event_and_command_to_the_publisher() {
    use exact_core_engine::style_snapshot::PlanIndex;

    let plan = contract::compile(
        r#"routes nav:
  home "/" render=request
component App:
  action run:
    focus("field")
  view:
    button "Run" id="field" press=run
"#,
    )
    .unwrap();
    let admit = |plan, what| {
        let index = PlanIndex::new(Arc::new(plan));
        RequestPlan::new(index.tables().clone(), snapshot::host().column)
            .unwrap_or_else(|why| panic!("{what}: {why}"));
    };
    for event in exact_plan::EventKind::ALL {
        let mut edited = plan.clone();
        edited.handlers[0].event = event;
        admit(edited, event.name());
    }
    let id = plan
        .strings
        .iter()
        .position(|name| name == "focus")
        .unwrap();
    for &command in contract_syntax::HOST_COMMANDS {
        let mut edited = plan.clone();
        edited.strings.set(id, command);
        admit(edited, command);
    }
}

#[test]
fn request_actions_can_read_geometry_offer_a_tool_play_a_sound_and_share() {
    let source = SCROLL
        .replace(
            "  action nudge:",
            r#"  tool clear writes "Clear the result." = clear
  action clear:
    result = ""
  state note = ""
  mutation saved as shape RangeResult
  action saveRange(range: TextRange):
    send saved = commitTextRange(range=range, replacement=none)
  mutation outcome as shape string
  action shareItem:
    send outcome = share(url="/products/7")
  action inspect:
    let metrics = scrollMetrics("items")
    let rect = rangeFrame("end", 0, 1)
    let topId = elementFromPoint(10, 10)
    let ids = elementsFromPoint(10, 10).concat(querySelectorAll("[data-testid~=\"item\"]"))
    result = `${metrics == none}-${rect.width}-${topId == none}-${ids.length}`
  action nudge:
    playSound("assets/tick.wav")"#,
        )
        .replace(
            "      text result",
            r#"      button "Inspect" press=inspect
      button "Share" press=shareItem
      textarea aria-label="Note" bind=note selectionchange=saveRange
      text (outcome ?? result)"#,
        );
    let source = format!("sound \"assets/tick.wav\"\n{source}");
    let dir = app(&source);
    let assets = dir.path().join("assets");
    std::fs::create_dir(&assets).unwrap();
    // One silent sample of 8 kHz mono PCM.
    let wav = b"RIFF&\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data\x02\0\0\0\0\0";
    std::fs::write(assets.join("tick.wav"), wav).unwrap();
    let check = crate::check_source(&dir.path().join("app.contract"), &source);
    assert!(check.is_empty(), "{check:?}");
    let server = prepare(dir.path()).unwrap_or_else(|errors| panic!("{errors:?}"));
    let page = render(&server, "/products/7", LIMITS, found);
    assert_eq!((page.status, page.refusal), (200, None));
    assert!(page.html.contains(">Lamp 7</h1>"));
}

#[test]
fn request_check_and_preparation_agree_on_first_html_refusals() {
    let dir = app(SCROLL);
    let entry = dir.path().join("app.contract");
    let compare = |source: &str, expected: Option<&str>| {
        let checked = crate::check_source(&entry, source);
        std::fs::write(&entry, source).unwrap();
        let prepared = prepare(dir.path()).err().unwrap_or_default();
        assert_eq!(
            checked.len(),
            usize::from(expected.is_some()),
            "{checked:?} {expected:?}"
        );
        assert_eq!(prepared.len(), checked.len(), "{prepared:?}");
        if let Some(what) = expected {
            let error = &checked[0];
            assert_eq!(error.id, prepared[0].id);
            assert_eq!(error.message, prepared[0].message);
            assert!(!error.fixes.is_empty());
            assert!(
                error.message.contains("request renderer") && error.message.contains(what),
                "{error:?}"
            );
            assert!(!error.message.contains("scrollBy"), "{error:?}");
        }
    };
    for field in [
        "activate=never",
        "activate=idle",
        "activate=interaction",
        "paint=boot",
    ] {
        let source = SCROLL.replace("render=request", &format!("render=request {field}"));
        compare(&source, Some(field));
    }
    compare(
        &format!("color-profile --brand src=\"assets/press.icc\"\n{SCROLL}"),
        Some("color-profile"),
    );
    // The empty value for a binary tree of depth 12 exceeds the engine's 4096-value limit.
    let mut types = "type T0 = { a: string, b: string }\n".to_owned();
    for i in 0..11 {
        types += &format!("type T{} = {{ a: T{i}, b: T{i} }}\n", i + 1);
    }
    let large = SCROLL.replace(
        "type Product = {",
        &format!("{types}type Product = {{ tree: T11,"),
    );
    compare(&large, Some("resources.stand-in"));
    compare(&large.replace("render=request", "render=client"), None);
    compare(SCROLL, None);
}

#[test]
fn request_pages_still_need_commands_that_the_web_can_run() {
    let source = SCROLL.replace(
        "scrollBy(\"items\", 0, 10)",
        "restartSession(path(\"shop\"))",
    );
    let dir = app(&source);
    let checked = crate::check_source(&dir.path().join("app.contract"), &source);
    let prepared = prepare(dir.path()).err().unwrap();
    assert_eq!(checked[0].message, prepared[0].message);
    assert!(checked[0]
        .message
        .contains("the web does not run restartSession"));
}

#[test]
fn the_document_is_the_published_page_with_the_settled_markup_and_its_answers() {
    let server = server(FIXTURE);
    for id in ["7", "8"] {
        let page = render(&server, &format!("/products/{id}"), LIMITS, found);
        assert_eq!((page.status, &page.refusal), (200, &None));
        assert!(page.html.contains(&format!(">Lamp {id}</h1>")), "{page:?}");
        let (attributes, answers) = data(&page.html);
        assert!(attributes.contains(&format!("data-exact-url=\"/products/{id}\"")));
        assert_eq!(
            answers["1"][format!("https://shop.example/api/stock/{id}")],
            json!({"status": 200, "body": "{\"left\":3}"})
        );
        // Everything after the data is the published page's own.
        let (_, scripts) = page
            .html
            .rsplit_once("</script><script data-exact-route")
            .unwrap();
        let shell = server
            .interactive
            .values()
            .next()
            .unwrap()
            .1
            .as_ref()
            .unwrap();
        assert!(shell.parts[4].ends_with(scripts));
        let headers: BTreeMap<_, _> = page.headers().collect();
        assert_eq!(headers["Cache-Control"], "no-store");
    }
}

#[test]
fn a_paused_request_places_a_box_at_the_settled_offset() {
    let source = replaced(&[
        (
            "component App:",
            "type Viewport = {width: number}
component App:
  resource port = exactViewport() as shape Viewport",
        ),
        (
            "        SaveButton()",
            r#"        scroll height=80 scrollTop=item.price:
          column height=600:
            text `Width ${port.width}`
        for i in range(600) key=i:
          row:
            text `Line ${i}`
        SaveButton()"#,
        ),
    ]);
    let page = render(&server(&source), "/products/7", LIMITS, found);
    assert_eq!((page.status, &page.refusal), (200, &None));
    let (box_html, rest) = page.html.split_once("Line 599").unwrap();
    assert!(box_html.contains("data-exact-top=\"40\""));
    assert!(box_html.contains(&projection::placement_script()));
    assert!(rest.contains("<script type=\"application/json\""));
}

/// The published page asks for no image here, so it marks no place for them.
#[test]
fn an_image_of_an_answer_is_asked_for_where_a_published_page_asks() {
    let image = "        image `https://shop.example/${item.name}.png` alt=\"Lamp\" fetchpriority=\"high\"\n        SaveButton()\n";
    let source = replaced(&[("        SaveButton()\n", image)]);
    let page = render(&server(&source), "/products/7", LIMITS, found);
    let (before, after) = page
        .html
        .split_once(r#"<link rel="preload" as="image" href="https://shop.example/Lamp"#)
        .unwrap_or_else(|| panic!("{page:?}"));
    assert!(before.contains("<meta name=\"viewport\""));
    assert!(before.contains(r#"<link rel="preconnect" href="https://shop.example""#));
    let (link, _) = after.split_once("<style").unwrap();
    assert_eq!(link.matches('<').count(), 0, "{link}");
}

#[test]
fn a_failure_keeps_what_the_upstream_said_out_of_the_document() {
    let server = server(FIXTURE);
    let page = render(&server, "/products/7", LIMITS, |url| {
        if url.contains("/stock/") {
            (503, "internal detail".into())
        } else {
            found(url)
        }
    });
    assert!(page.html.contains("Ask in the shop"), "{page:?}");
    assert!(!page.html.contains("internal detail"));
    let (_, answers) = data(&page.html);
    assert_eq!(
        answers["1"]["https://shop.example/api/stock/7"],
        json!({"status": 503})
    );
}

/// What the document says of the stock, whose request got `reply`.
fn failed_stock(source: &str, reply: (u16, &str), shown: &str) -> serde_json::Value {
    let page = render(&server(source), "/products/7", LIMITS, |url| {
        if url.contains("/stock/") {
            (reply.0, reply.1.into())
        } else {
            found(url)
        }
    });
    assert_eq!((page.status, &page.left_out), (200, &BTreeSet::new()));
    assert!(page.html.contains(&format!(">{shown}</div>")), "{page:?}");
    assert!(!page.html.contains("internal detail"), "{page:?}");
    data(&page.html).1["1"]["https://shop.example/api/stock/7"].clone()
}

#[test]
fn a_reply_that_does_not_decode_stays_out_of_the_document() {
    for body in [
        "<!doctype html><title>internal detail</title>",
        r#"{"left":"internal detail"}"#,
        r#"{"right":3,"why":"internal detail"}"#,
        "\u{feff}{\"left\":3,\"why\":\"internal detail\"}",
    ] {
        for body in [body.to_owned(), body.repeat(LONG / body.len() + 1)] {
            let sent = failed_stock(FIXTURE, (200, &body), "Ask in the shop");
            assert_eq!(sent, json!({"kind": "Decode"}), "{}", body.len());
        }
    }
}

#[test]
fn a_document_gives_the_reason_of_a_failure_that_the_app_reads() {
    let told = replaced(&[(
        r#"text failed(shelf) ? "Ask in the shop" : `${shelf.left} left`"#,
        r#"text (match failure(shelf) { case some(f) => `${f.code}:${f.reason}`, case none => "none" })"#,
    )]);
    let body = r#"{"reason":"Sold out","why":"internal detail"}"#;
    for (reply, shown, sent) in [
        (
            (503, body),
            "Sold out:Sold out",
            json!({"status": 503, "code": "Sold out", "reason": "Sold out"}),
        ),
        (
            (503, "internal detail"),
            "error:",
            json!({"status": 503, "code": "error", "reason": ""}),
        ),
        (
            (200, body),
            "shape:",
            json!({"kind": "Decode", "code": "shape", "reason": ""}),
        ),
    ] {
        assert_eq!(failed_stock(&told, reply, shown), sent);
    }
    let sent = failed_stock(FIXTURE, (503, body), "Ask in the shop");
    assert_eq!(sent, json!({"status": 503}), "no view reads the reason");
    let long = "internal detail".repeat(LONG / 15 + 1);
    let stock = json!({"left": 3, "why": long}).to_string();
    for body in [long, stock] {
        let sent = failed_stock(&told, (503, &body), "error:");
        assert_eq!(sent, json!({"status": 503, "code": "error", "reason": ""}));
    }
}

/// A guard that waits for an answer.
fn guarded() -> String {
    replaced(&[
        (
            "render=request\n",
            "render=request:\n      when access.open else redirect shop\n",
        ),
        (
            "type Stock",
            "type Access = {\n  open: bool,\n  note: string,\n}\ntype Stock",
        ),
        (
            "source stock",
            "source gate() -> Access:\n  url \"https://shop.example/api/access/now\"\nsource stock",
        ),
        (
            "  action again",
            "  resource access = gate() as shape Access else empty()\n  action again",
        ),
    ])
}

/// The published page hides itself until its guard has decided. The server's page shows what the
/// guard allowed, but only at the address that the server decided for.
#[test]
fn a_guarded_document_hides_itself_at_another_address() {
    let open = |url: &str| match url.contains("/access/") {
        true => (200, json!({"open": true, "note": ""}).to_string()),
        false => found(url),
    };
    let server = server(&guarded());
    // The page that a parameter of somebody else comes with is the same one.
    for (url, at) in [
        ("/products/7", "/products/7"),
        ("/products/7?", "/products/7"),
        (
            "/products/7?utm_source=a&b=%22c%22",
            "/products/7?utm_source=a&amp;b=%22c%22",
        ),
    ] {
        let page = render(&server, url, LIMITS, open);
        let (head, body) = page.html.split_once("</head>").unwrap();
        let (_, hides) = head.split_once("<script data-exact-at=\"").expect(head);
        assert!(hides.starts_with(&format!("{at}\">")), "{hides}");
        assert!(!body.contains("s.opacity=0"));
        assert!(data(&page.html)
            .0
            .contains("data-exact-url=\"/products/7\""));
    }
    let open = render(&self::server(FIXTURE), "/products/7", LIMITS, found);
    assert!(!open.html.contains("data-exact-at"));
}

/// The published page of a large app leaves the keys of repeated buttons out only when its script
/// stays in the page. The script of a page with HTTP data moves to a file.
#[test]
fn a_page_with_many_equal_buttons_renders_for_a_request() {
    let row = "        SaveButton()\n";
    let many = replaced(&[(
        row,
        "        for i in range(80) key=i:\n          SaveButton()\n",
    )]);
    let page = render(&server(&many), "/products/7", LIMITS, found);
    assert_eq!((page.status, &page.refusal), (200, &None));
    assert_eq!(page.html.matches(">Save<").count(), 80);
    assert!(page.html.matches("<button data-k=\"n").count() >= 80);
}

#[test]
fn an_answer_that_a_guard_waits_for_is_in_the_document_at_any_length() {
    let note = json!({"open": true, "note": "x".repeat(LONG)});
    let page = render(&server(&guarded()), "/products/7", LIMITS, |url| {
        if url.contains("/access/") {
            (200, note.to_string())
        } else {
            found(url)
        }
    });
    assert_eq!((page.status, &page.left_out), (200, &BTreeSet::new()));
    assert!(page.html.contains(">Lamp 7</h1>"));
    let (attributes, answers) = data(&page.html);
    assert!(attributes.starts_with(" data-exact-answers=\"0 1 2\""));
    assert_eq!(
        answers["2"]["https://shop.example/api/access/now"]["body"],
        note.to_string()
    );
}

/// The browser stores the answer of a `keep` resource, unless a header forbids it.
#[test]
fn a_document_gives_the_headers_that_decide_whether_an_answer_is_stored() {
    let kept = replaced(&[(
        "as shape Stock else empty()",
        "as shape Stock else empty() keep",
    )]);
    let page = render_interactive(&server(&kept), "/products/7", LIMITS, |get| {
        let header = |(name, value): (&str, &str)| (name.to_owned(), value.to_owned());
        let headers = [
            ("Cache-Control", "private"),
            ("cache-control", "no-store"),
            ("Vary", "Cookie"),
            ("X-Trace", "internal detail"),
        ];
        Ok(Upstream {
            status: 200,
            headers: headers.map(header).to_vec(),
            body: Cursor::new(answer(get.url).into_bytes()),
        })
    });
    let page = page.expect("a request route");
    let (_, answers) = data(&page.html);
    assert_eq!(
        answers["1"]["https://shop.example/api/stock/7"],
        json!({"status": 200, "body": "{\"left\":3}", "cc": "private,no-store", "vary": "Cookie"})
    );
    let item = &answers["0"]["https://shop.example/api/product/7"];
    assert!(item.get("cc").is_none() && item.get("vary").is_none());
    assert!(!page.html.contains("internal detail"));
}

/// The metadata of the settled view stands where the published page has its own.
#[test]
fn the_title_and_the_metadata_are_those_of_the_settled_view() {
    let title = r#"head title=(item.name == "" ? "Product" : item.name)"#;
    let about = "description=`About ${item.name}`";
    for (head, published) in [
        (format!("        {title} {about}\n"), "About "),
        (
            format!("        {title}\n        if item.name != \"\":\n          head {about}\n"),
            "",
        ),
    ] {
        let source = replaced(&[("      if open:\n", &format!("      if open:\n{head}"))]);
        // The head entries of the app follow the metadata of a page.
        let manifest = r#"{"app":{"id":"dev.exact.web.request-adoption","name":"Request adoption"},"host":{"web":{"head":[{"meta":{"name":"shop","content":"lamps"}}]}}}"#;
        let app = tempfile::tempdir().unwrap();
        std::fs::write(app.path().join("app.contract"), &source).unwrap();
        std::fs::write(app.path().join("app.json"), manifest).unwrap();
        let built = crate::prepare(&crate::Build {
            app: app.path().into(),
            out: app.path().join("site"),
            development: false,
            fragment: None,
        });
        let head = |html: &str| html.split_once("</head>").unwrap().0.to_owned();
        let files = built.unwrap().files;
        let mut heads = files
            .iter()
            .filter(|(name, _)| name.ends_with(".html"))
            .map(|(_, html)| head(std::str::from_utf8(html).unwrap()));
        let shell = heads
            .find(|head| head.contains("<title>Product</title>"))
            .expect("the published page of the route");
        assert!(shell.ends_with(r#"name="shop">"#), "{shell}");
        let server = prepare(app.path()).unwrap_or_else(|errors| panic!("{errors:?}"));
        let page = render(&server, "/products/7", LIMITS, |url| {
            if url.contains("/product/") {
                (200, json!({"name": "A & <b>", "price": 40}).to_string())
            } else {
                found(url)
            }
        });
        let tags = |name: &str, description: &str| {
            [
                format!("<title>{name}</title>"),
                format!(r#"<meta name="description" content="{description}">"#),
            ]
        };
        let name = "A &amp; &lt;b&gt;";
        let [title, description] = tags(name, &format!("About {name}"));
        let [old_title, old_description] = tags("Product", published);
        let old_description = if published.is_empty() {
            ""
        } else {
            &old_description
        };
        let head = head(&page.html);
        assert!(
            head.contains(&title) && head.contains(&description),
            "{head}"
        );
        let head = head.replace(&title, &old_title);
        assert_eq!(head.replace(&description, old_description), shell);
    }
}

#[test]
fn an_answer_over_the_limit_is_named_and_left_to_the_browser() {
    let server = server(FIXTURE);
    let sized = |bytes: usize| {
        let frame = json!({"name": "", "price": 1}).to_string().len();
        let body = json!({"name": "x".repeat(bytes - frame), "price": 1}).to_string();
        assert_eq!(body.len(), bytes);
        render(&server, "/products/7", LIMITS, move |url| {
            if url.contains("/product/") {
                (200, body.clone())
            } else {
                found(url)
            }
        })
    };
    assert!(sized(LONG).left_out.is_empty());
    let page = sized(LONG + 1);
    assert_eq!(page.left_out, BTreeSet::from(["item".to_owned()]));
    let (attributes, answers) = data(&page.html);
    assert!(
        attributes.starts_with(" data-exact-answers=\"1\"")
            && attributes.contains("data-exact-rest")
    );
    assert_eq!(answers.as_object().unwrap().len(), 1);
}

#[test]
fn the_bounds_and_refusals_of_a_document_without_scripts_hold() {
    let server = server(FIXTURE);
    let limits = Limits {
        requests: 1,
        ..LIMITS
    };
    let over = render(&server, "/products/7", limits, |_| panic!("no request"));
    assert_eq!(over.status, 502);
    assert!(render_interactive(
        &server,
        "/",
        LIMITS,
        |_| -> io::Result<Upstream<Cursor<Vec<u8>>>> { panic!("a build route") }
    )
    .is_none());
    // The form without scripts still refuses the button.
    let plain = render_compiled(
        &server,
        "/products/7",
        LIMITS,
        |_| -> io::Result<Upstream<Cursor<Vec<u8>>>> { panic!("no request") },
    );
    assert!(plain.unwrap().refusal.unwrap().contains("event handlers"));
}

/// A page without the scripts of the app marks no entry, so it compares none.
#[test]
fn a_document_without_scripts_compares_no_mark() {
    let server = server(
        r#"
routes nav:
  home "/"
  product "/products/:id: uint" render=request
  notfound render=build
component App:
  action goHome:
    nav = reset(nav, "/")
  view:
    column:
      if top(nav).name == "home":
        button "Reset" press=goHome
      if top(nav).name == "product":
        text "Lamp"
"#,
    );
    let fetch = |_: Get<'_>| -> io::Result<Upstream<Cursor<Vec<u8>>>> { panic!("no request") };
    let plain = render_compiled(&server, "/products/7", LIMITS, fetch).unwrap();
    assert_eq!((plain.status, &plain.refusal), (200, &None));
    assert!(server.options.fresh.is_some() && !plain.html.contains("<plaintext"));
}

/// The first values are those of the published page. The browser puts its own there, and asks for
/// what depends on them.
#[test]
fn a_page_that_reads_the_window_the_clock_kept_state_and_a_timer_starts_like_the_published_one() {
    let server = server(include_str!("../tests/request-adoption/platform.contract"));
    let page = render(&server, "/products/7", LIMITS, |url| {
        assert!(url.ends_with("/7") || url.ends_with("/stock/EUR"), "{url}");
        found(url)
    });
    assert_eq!((page.status, &page.refusal), (200, &None));
    for text in [
        "Lamp 7",
        "40 EUR",
        "offer EUR",
        "narrow",
        "no clock",
        "0 ticks",
        "near",
        "3 left",
    ] {
        assert!(
            page.html.contains(&format!(">{text}<")),
            "{text}: {}",
            page.html
        );
    }
    // The published view is narrow, so nothing asked for `rest`. Only the browser knows whether it
    // needs `small`.
    let names = ["near", "sizes", "small"].map(str::to_owned);
    assert_eq!(page.left_out, BTreeSet::from(names));
    assert!(data(&page.html).0.contains("data-exact-rest"));
}

#[test]
fn a_guard_that_starts_from_kept_state_keeps_the_published_page() {
    let guarded = |persist: &str| {
        let states = format!("  state signed = true{persist}\n  state allowed = signed\n");
        replaced(&[
            (
                "render=request\n",
                "render=request:\n      when allowed else redirect shop\n",
            ),
            ("  action again", &format!("{states}  action again")),
        ])
    };
    let asked = |source: &str| {
        render_interactive(&server(source), "/products/7", LIMITS, |get| {
            Ok(Upstream {
                status: 200,
                headers: vec![],
                body: Cursor::new(answer(get.url).into_bytes()),
            })
        })
    };
    assert_eq!(asked(&guarded("")).unwrap().status, 200);
    assert!(asked(&guarded(" persist")).is_none());
}

/// There is nothing to fetch, so the published page is complete.
#[test]
fn an_app_with_only_the_facts_of_the_browser_keeps_its_page_and_script() {
    let source = r#"
routes nav:
  shop "/" render=build:
    product "/products/:id" render=request
component App:
  resource local = exactTime()
  view:
    text local.timeZone
"#;
    let page = render_interactive(&server(source), "/products/7", LIMITS, |_| {
        panic!("no request") as io::Result<Upstream<Cursor<Vec<u8>>>>
    });
    assert!(page.is_none());
    let plan = contract::compile(source).unwrap();
    assert!(!crate::request_answers::enabled(
        &Plan::new(&plan),
        &Census::default()
    ));
}

#[test]
fn an_app_without_a_request_route_keeps_its_script() {
    let plan = |source: &str| contract::compile(source).unwrap();
    let census = Census::default();
    let on = plan(FIXTURE);
    assert!(crate::request_answers::enabled(&Plan::new(&on), &census));
    let off = plan(&FIXTURE.replace("render=request", "render=client"));
    assert!(!crate::request_answers::enabled(&Plan::new(&off), &census));
}

/// Each request renders markup alone into a published document, which has the script already.
#[test]
fn the_markup_of_a_request_computes_no_head_script_of_a_kept_dial() {
    let (_dir, request) = crate::regressions_tests::fixture(
        "component App:\n  view:\n    row background-color=\"brand.wash\" height=8\n",
    );
    let design = "forma test\n\ndials\n  hue: number = 295  in 0..360  step=1  runtime persist\n\ntheme\n  brand.wash = light-dark(oklch(0.5 0.1 hue), oklch(0.8 0.1 hue))\n";
    std::fs::write(request.app.join("app.forma"), design).unwrap();
    let (plan, _) = contract::compile_path_mapped(&request.app.join("app.contract")).unwrap();
    let plan = Plan::new(&plan);
    let mut census = Census::default();
    let published = crate::dial::head(&plan, &census).unwrap();
    assert!(published.contains("#dial.hue"), "{published}");
    census.markup_only = true;
    assert_eq!(crate::dial::head(&plan, &census).unwrap(), "");
}

#[test]
fn a_served_api_uses_the_deployment_origin_only_for_relative_reads() {
    let source = replaced(&[
        ("source stock(id: string) -> Stock:\n  url \"https://shop.example/api/stock/{id}\"",
         "api shop:\n  origin serving\n  source stock(id: string) -> Stock:\n    get \"/api/stock/{id}\""),
        ("= stock(", "= shop.stock("),
    ]);
    let dir = app(&source);
    let check = crate::check_source(&dir.path().join("app.contract"), &source);
    assert!(check.is_empty(), "{check:?}");
    let target = tempfile::tempdir().unwrap();
    let site = crate::Build {
        app: dir.path().into(),
        out: target.path().join("dist"),
        development: false,
        fragment: None,
    };
    let built = build_public(&site, None, &[]);
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    let private = &built.result["request_server"];
    let file = Path::new(private["path"].as_str().unwrap());
    let pin = private["sha256"].as_str().unwrap();
    let why = load_public(&site.out, file, pin, &[]).err().unwrap();
    assert!(
        why.contains("stock") && why.contains("load_public_at"),
        "{why}"
    );
    assert!(load_public_at(&site.out, file, pin, &[], "http://shop.example").is_err());
    for origin in ["https://store.example:8443", "http://127.0.0.1:8080"] {
        let stock = format!("{origin}/api/stock/7");
        let render = |server: &Server| {
            render_interactive(server, "/products/7", LIMITS, |get| {
                assert_eq!(get.headers, &[("Accept".into(), "application/json".into())]);
                let body = if get.url == stock {
                    json!({"left": 3}).to_string()
                } else {
                    assert_eq!(get.url, "https://shop.example/api/product/7");
                    answer(get.url)
                };
                Ok(Upstream {
                    status: 200,
                    headers: vec![],
                    body: Cursor::new(body),
                })
            })
            .unwrap()
        };
        let page = render(&prepare_at(dir.path(), origin).unwrap());
        let loaded = load_public_at(&site.out, file, pin, &[], origin).unwrap();
        let answer = render(&loaded);
        assert_eq!(answer.status, 200, "{:?}", answer.refusal);
        assert!(answer.html == page.html);
        assert_eq!(page.status, 200, "{page:?}");
        assert!(page.failures.is_empty());
        assert_eq!(data(&page.html).1["1"][&stock]["status"], 200);
    }
    let bad = source.replace("render=request", "render=request paint=boot");
    let check = crate::check_source(&dir.path().join("app.contract"), &bad);
    assert!(check[0].message.contains("paint=boot"), "{check:?}");
    let errors = prepare_at(app(&bad).path(), "https://store.example")
        .err()
        .unwrap();
    assert_eq!(check[0].message, errors[0].message);
}

#[test]
fn serving_origin_accepts_only_an_origin_and_limits_plain_http_to_loopback() {
    for invalid in [
        "http://shop.example",
        "ftp://localhost",
        "https://shop.example/",
        "https://shop.example/a/..",
        "https://shop.example?q",
        "https://shop.example#",
        "https://name@shop.example",
        "https://shop.example:99999",
        "//shop.example",
        "https://shop.example\\other",
        "https://shop.example\n",
    ] {
        assert_eq!(serving_origin(invalid), None, "{invalid}");
    }
    assert_eq!(
        serving_origin("https://SHOP.example:443").as_deref(),
        Some("https://shop.example")
    );
    assert_eq!(
        serving_origin("http://[::1]:8080").as_deref(),
        Some("http://[::1]:8080")
    );
}

#[test]
fn release_preserves_the_picture_cache_key() {
    let source = replaced(&[
        (
            "component App:",
            r#"source thumb(id: string, token: string) -> Image:
  url "https://shop.example/{id}"
  header "Authorization" "Bearer {token}"

component App:
  state userId = "one"
  resource cover = thumb("a", "demo") when !open"#,
        ),
        (
            "        link href=\"/products/7\"",
            "        image cover.src alt=\"Cover\"\n        link href=\"/products/7\"",
        ),
    ]);
    let settings =
        json!({"host":{"web":{"pictureCache":{"account":"userId","sources":["thumb"]}}}});
    compare_release(&source, settings, |plan, _, _| {
        let kept = plan.facts.kept_pictures.as_ref().expect("picture cache");
        let mark = kept.mark(plan, plan.fetch_named("thumb").unwrap());
        assert!(mark.contains("thumb"));
        (kept.account, mark)
    });
}

#[test]
fn release_preserves_the_scheme_cookie() {
    let source = replaced(&[(
        "    refresh item",
        "    setScheme(\"dark\")\n    refresh item",
    )]);
    compare_release(&source, json!({}), |_, census, html| {
        let cookie = census.scheme_cookie.as_ref().expect("scheme cookie");
        let script = crate::commands::scheme_head(Some(cookie));
        assert!(html.contains(&script));
        (script, cookie.path.clone())
    });
}

#[test]
fn release_preserves_shortcut_hints() {
    let source = replaced(&[(
        "        SaveButton()",
        r#"        button "Refresh" aria-controls="hint" aria-keyshortcuts="K" press=again
        box id="hint" role="tooltip" popover="manual" backgroundMaterial="progressive-blur":
          text "Reload"
        SaveButton()"#,
    )]);
    compare_release(
        &source,
        json!({"web_tooltips":{"show_shortcuts":true}}),
        |_, census, html| {
            assert!(html.contains("[data-tooltip-shortcut]::after"));
            census.tooltips.show_shortcuts
        },
    );
}

fn compare_release<T: std::fmt::Debug + PartialEq>(
    source: &str,
    settings: Json,
    feature: impl Fn(&Plan, &Census, &str) -> T,
) {
    let dir = app(source);
    let mut manifest: Json =
        serde_json::from_str(include_str!("../tests/request-adoption/app.json")).unwrap();
    manifest
        .as_object_mut()
        .unwrap()
        .extend(settings.as_object().unwrap().clone());
    std::fs::write(dir.path().join("app.json"), manifest.to_string()).unwrap();
    let project = |server: &Server| {
        let url = "/products/7";
        let engine = server
            .request
            .as_ref()
            .unwrap()
            .engine(snapshot::host())
            .unwrap();
        let plan = Plan::with_facts(engine.plan(), (server.recipe.facts)());
        let reply = render(server, url, LIMITS, found);
        assert_eq!(reply.status, 200, "{:?}", reply.refusal);
        // The HTML reuses published scripts. Check the inputs that selected them as well.
        (
            feature(&plan, &(server.recipe.census)(), &reply.html),
            reply.html,
        )
    };
    let expected = project(&prepare(dir.path()).unwrap());
    let loaded = project(&load_release(dir.path()));
    assert_eq!(loaded.0, expected.0);
    assert!(loaded.1 == expected.1);
}

pub(super) fn load_release(app: &Path) -> Server {
    let site = crate::Build {
        app: app.into(),
        out: app.join("dist"),
        development: false,
        fragment: None,
    };
    let built = build_public(&site, None, &[]);
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    let private = &built.result["request_server"];
    let file = Path::new(private["path"].as_str().unwrap());
    let pin = private["sha256"].as_str().unwrap();
    load_public(&site.out, file, pin, &[]).unwrap()
}

#[test]
fn request_recorders_skip_other_routes_and_false_autoplay() {
    let state = r#"  state checked = false
  action tick(value: bool):
    checked = value
  action fail(message: string):
    checked = false
  action again"#;
    let shop = r#"      if top(nav).name == "shop":
        input type="checkbox" checked=checked change=tick aria-label="Ready"
        image "/missing.png" alt="Missing" error=fail"#;
    let product = r#"        if item.name != "":
          video src="/clip.mp4" autoplay=false paused=false muted=true width=100 height=60
          image "/picture.svg" alt="Picture" load=again
        SaveButton()"#;
    let source = replaced(&[
        ("  action again", state),
        ("      else:", shop),
        ("        SaveButton()", product),
    ]);
    let page = render(&server(&source), "/products/7", LIMITS, found);
    assert_eq!(page.status, 200);
    assert!(page.html.contains("<video"));
    let extra: Vec<_> = ["r._picks=", "e._media={error}", "navigator.userActivation"]
        .into_iter()
        .filter(|part| page.html.contains(part))
        .collect();
    assert!(extra.is_empty(), "{extra:?}");
}

#[test]
fn an_unconditional_choice_needs_no_answer_to_replay() {
    let state = r#"  state checked = false
  action tick(value: bool):
    checked = value
  action again"#;
    let view = r#"      input type="checkbox" checked=checked change=tick aria-label="Ready"
      if open:"#;
    let source = replaced(&[("  action again", state), ("      if open:", view)]);
    let page = render(&server(&source), "/products/7", LIMITS, found);
    assert_eq!(page.status, 200);
    assert!(page.html.contains("r._picks="));
    assert!(!page.html.contains("p.request.answered"));
}

#[test]
fn a_request_chooses_the_language_before_the_first_read() {
    let source = replaced(&[
        (
            r#"link href="/" testId="back""#,
            r#"link href=(item.name == "bad" ? "/missing" : "/") testId="back""#,
        ),
        ("product(route.params.id)", "product(t(\"id\"))"),
        (
            "        SaveButton()",
            "        text t(\"label\")\n        SaveButton()",
        ),
    ]);
    let dir = app(FIXTURE);
    let manifest = dir.path().join("app.json");
    let config = std::fs::read_to_string(&manifest).unwrap();
    std::fs::write(manifest, config.replacen('{', r#"{"lang":"en-GB","#, 1)).unwrap();
    let target = || Target {
        url: "/products/7",
        languages: &["ja"],
    };
    let plain = render(&prepare(dir.path()).unwrap(), target(), LIMITS, found);
    assert!(plain.html.contains(r#"<html lang="en-GB">"#));
    assert!(!plain.html.contains("data-exact-language"));

    std::fs::write(dir.path().join("app.contract"), source).unwrap();
    let strings = dir.path().join("strings");
    std::fs::create_dir(&strings).unwrap();
    std::fs::write(
        strings.join("en.json"),
        r#"{"label":"English label","id":"1"}"#,
    )
    .unwrap();
    std::fs::write(strings.join("ar.json"), r#"{"label":"مصباح","id":"2"}"#).unwrap();
    let server = prepare(dir.path()).unwrap();
    let arabic = || Target {
        url: "/products/7",
        languages: &["ja", "ar-EG"],
    };
    let expired = render(
        &server,
        arabic(),
        Limits {
            render_timeout: Duration::ZERO,
            ..LIMITS
        },
        |_| panic!("expired before the first read"),
    );
    assert_eq!(expired.status, 504);
    let log = expired.log.unwrap();
    assert!(
        log.contains("/products/:id") && log.contains("component App"),
        "{log}"
    );
    assert!(
        expired.html.contains(r#"<html lang="ar" dir="rtl">"#),
        "{}",
        expired.html
    );
    assert!(expired.html.contains("الصفحة غير متاحة"));
    let refused = render(&server, arabic(), LIMITS, |url| {
        (200, answer(url).replace("Lamp 2", "bad"))
    });
    assert_eq!(refused.status, 500, "{refused:?}");
    assert!(refused.html.contains("<title>500</title>"));
    assert!(refused.html.contains("الصفحة غير متاحة"));
    let fallback = render(
        &server,
        target(),
        Limits {
            render_timeout: Duration::ZERO,
            ..LIMITS
        },
        |_| panic!(),
    );
    assert_eq!(fallback.status, 504);
    assert!(
        fallback.html.contains(r#"<html lang="en-GB">"#),
        "{}",
        fallback.html
    );
    let page = render(&server, arabic(), LIMITS, found);
    assert_eq!(page.status, 200, "{:?}", page.refusal);
    assert!(page.html.contains("Lamp 2"));
    assert!(page.html.contains(r#"<html lang="ar" dir="rtl">"#));
    assert!(page.html.contains("مصباح"));
    assert!(!page.html.contains("English label"));
    let base = render(&server, target(), LIMITS, found);
    assert!(base.html.contains(r#"<html lang="en-GB">"#));
    assert!(base.html.contains(r#"data-exact-language="en""#));
}

#[test]
fn an_untranslated_error_page_uses_english() {
    let dir = app(FIXTURE);
    let manifest = dir.path().join("app.json");
    let config = std::fs::read_to_string(&manifest).unwrap();
    std::fs::write(manifest, config.replacen('{', r#"{"lang":"nl","#, 1)).unwrap();
    let page = render(
        &prepare(dir.path()).unwrap(),
        "/products/7",
        Limits {
            render_timeout: Duration::ZERO,
            ..LIMITS
        },
        found,
    );
    assert_eq!(page.status, 504);
    assert!(page.html.contains(r#"<html lang="en">"#));
    assert!(page.html.contains("This route cannot be served"));
}
