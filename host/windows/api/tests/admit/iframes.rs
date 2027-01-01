use super::*;

#[test]
fn seeded_an_iframe_shows_a_passive_document_of_the_app() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("terms.html"), "<p>Terms").unwrap();
    std::fs::write(dir.path().join("long.html"), "a".repeat(1_000_001)).unwrap();
    let frame = |frame: &str| view(&format!("iframe {frame}"));
    let app = App::default();
    let packed = |body: &str| {
        let plan = frame(body);
        assert_eq!(admit(&plan, &app).unwrap(), Runner::Web, "{body}");
        Art::collect(dir.path(), &plan)
            .map(|art| art.documents.into_values().collect::<Vec<_>>())
            .map_err(|all| all[0].message.clone())
    };
    let documents = packed(r#""terms.html" sandbox="" border-width=1"#).unwrap();
    assert_eq!(documents, [b"<p>Terms"]);
    let fits = packed(r#""terms.html" sandbox="" frame-sizing="content-height" max-height=90"#);
    assert_eq!(fits.unwrap(), [b"<p>Terms"]);
    let more = frame(r#""terms.html" sandbox="" frame-sizing="content-height" data-kind="mail""#);
    assert!(refused(&more).contains("the property `data-*`"));
    // A `data:` source is in the plan.
    let data = packed(r#""data:text/html,<p>A" sandbox="" width=90 height=90"#);
    assert!(data.unwrap().is_empty());
    for (body, reason) in [
        (r#""terms.html""#, "needs sandbox=\"\""),
        (
            r#""terms.html" sandbox="allow-scripts""#,
            "with a message handler",
        ),
        (r#""http://example.com" sandbox="""#, "an HTTPS address"),
        (r#""../terms.html" sandbox="""#, "a local HTML file"),
        (r#""missing.html" sandbox="""#, "cannot read"),
        (r#""long.html" sandbox="""#, "at most 1 MB"),
    ] {
        let found = packed(body).unwrap_err();
        assert!(found.contains(reason), "{body}: {found}");
    }
    for (style, reason) in [
        ("opacity=0.5", "`opacity` on this element"),
        ("padding=4", "`padding-top` on this element"),
        ("border-radius=4", "` on this element"),
    ] {
        let found = refused(&frame(&format!(r#""terms.html" sandbox="" {style}"#)));
        assert!(found.contains(reason), "{style}: {found}");
    }
    let mut overlay = App::default();
    overlay.window.kind = WindowKind::Overlay;
    let found = admit(&frame(r#""terms.html" sandbox="""#), &overlay).unwrap_err();
    assert!(
        found[0].message.contains("a window with a frame"),
        "{found:?}"
    );
}

#[test]
fn seeded_an_iframe_shows_a_web_page_that_the_app_names() {
    let page = |frame: &str| {
        let source = format!("component App:\n  state first = true\n  state note = \"\"\n  action hear(data: string):\n    note = data\n    first = false\n  action went(e: FrameNavigation):\n    note = e.url\n  action stays:\n    preventDefault()\n  action late:\n    if first:\n      preventDefault()\n  view:\n    iframe {frame} width=300 height=200\n");
        contract::compile(&source).unwrap()
    };
    let packed = |frame: &str| {
        let plan = page(frame);
        let runner = admit(&plan, &App::default()).unwrap();
        assert_eq!(runner, Runner::Web, "{frame}");
        Art::collect(Path::new(env!("CARGO_MANIFEST_DIR")), &plan)
            .map(|art| assert!(art.documents.is_empty(), "{frame}"))
            .map_err(|all| all[0].message.clone())
    };
    for frame in [
        r#""https://example.com" sandbox="""#,
        r#""https://example.com/a?b#c" sandbox="allow-scripts" load=hear("loaded")"#,
        r#""https://example.com" sandbox="" navigate=went currententrychange=went navigatesuccess=went navigateerror=went"#,
        r#"src=(first ? "https://example.com/a" : "https://example.com/b") sandbox="""#,
        r#""https://example.com" sandbox="allow-scripts" navigate=stays"#,
        r#""https://example.com" sandbox="" navigate=late"#,
        r#""data:text/html,A" sandbox="" navigate=went"#,
        r#""data:text/html,A" sandbox="" navigate=stays"#,
    ] {
        packed(frame).unwrap_or_else(|e| panic!("{frame}: {e}"));
    }
    // The browser keeps cookies for the app.
    let shows = page(r#""https://example.com" sandbox="""#);
    let folder = tempfile::tempdir().unwrap();
    let mut app = describe(folder.path(), false).unwrap();
    let found = encode(&app, &shows, &Art::default()).err();
    assert!(found.as_ref().is_some_and(|e| e.contains("Set app.id")));
    app.id = "org.example.status".into();
    encode(&app, &shows, &Art::default()).unwrap();
    for (frame, reason) in [
        (r#""https://example.com""#, "with a web page needs sandbox"),
        (
            r#""https://example.com" sandbox="" frame-sizing="content-height""#,
            "only from a document of the app",
        ),
        (
            r#""https://example.com" sandbox="allow-scripts" message=hear"#,
            "Only a document of the app exchanges messages",
        ),
        (
            r#""https://example.com" sandbox="allow-scripts allow-same-origin""#,
            "with a web page needs sandbox",
        ),
        (
            r#""data:text/html,A" sandbox="" navigateerror=went"#,
            "reports `navigateerror=` only of a web page",
        ),
        (
            r#""data:text/html,A" sandbox="" currententrychange=went"#,
            "reports `currententrychange=` only of a web page",
        ),
    ] {
        let found = packed(frame).unwrap_err();
        assert!(found.contains(reason), "{frame}: {found}");
    }
}

#[test]
fn seeded_only_an_iframe_with_a_web_page_moves() {
    let plan = |call: &str, shows: &str| {
        let source = format!("component App:\n  state tab = \"tab\"\n  state address = \"\"\n  action go:\n    {call}\n  view:\n    column:\n      button \"Go\" press=go\n      {shows}\n");
        contract::compile(&source).unwrap()
    };
    let frame = |src: &str| format!("iframe {src} id=\"tab\" sandbox=\"\" width=300 height=200");
    for call in [
        "navigate(tab, address)",
        "traverseHistory(tab, -1)",
        "stopLoading(tab)",
    ] {
        let moves = plan(call, &frame(r#""https://example.com""#));
        assert_eq!(admit(&moves, &App::default()).unwrap(), Runner::Web);
        for shows in [&frame(r#""data:text/html,A""#), "text \"No page\""] {
            let found = refused(&plan(call, shows));
            assert!(found.contains("This app has none"), "{call}: {found}");
        }
    }
}

#[test]
fn seeded_an_iframe_with_scripts_needs_a_message_or_navigate_handler() {
    let page = |frame: &str| {
        let source = format!("component App:\n  state note = \"\"\n  action hear(data: string):\n    note = data\n    postMessage(data, \"page\")\n  view:\n    iframe \"data:text/html,A\" id=\"page\" {frame}\n");
        contract::compile(&source).unwrap()
    };
    let packed = |frame: &str| {
        let plan = page(frame);
        assert_eq!(
            admit(&plan, &App::default()).unwrap(),
            Runner::Web,
            "{frame}"
        );
        Art::collect(Path::new(env!("CARGO_MANIFEST_DIR")), &plan)
            .map_err(|all| all[0].message.clone())
    };
    packed(r#"sandbox="allow-scripts" message=hear close=hear("closed")"#).unwrap();
    // The app can take the links of such a document, with or without its messages.
    packed(r#"sandbox="allow-scripts" message=hear navigate=hear("gone")"#).unwrap();
    packed(r#"sandbox="allow-scripts" navigate=hear("gone")"#).unwrap();
    for (frame, reason) in [
        (r#"sandbox="" message=hear"#, "with a message handler"),
        (
            r#"sandbox="allow-scripts allow-same-origin" message=hear"#,
            "with a message handler",
        ),
        (
            r#"sandbox="" message=hear navigate=hear("gone")"#,
            "or `navigate=`",
        ),
    ] {
        let found = packed(frame).unwrap_err();
        assert!(found.contains(reason), "{frame}: {found}");
    }
}
