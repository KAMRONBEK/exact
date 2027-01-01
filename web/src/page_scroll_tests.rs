//! LLP 1172.011.001 §3.1: which boxes the page's own scroll admits, and what others publish.
use crate::regressions_tests::fixture;
use crate::route_embed::HistoryMode;

fn publish(source: &str, fragment: bool) -> Result<String, String> {
    let (_dir, mut request) = fixture(source);
    request.development = false;
    request.fragment = fragment.then(|| "embedded".into());
    let built = crate::prepare(&request).map_err(|e| format!("{e:?}"))?;
    let text = |bytes: &Vec<u8>| String::from_utf8_lossy(bytes).into_owned();
    Ok(built.files.values().map(text).collect())
}

fn page(root: &str, before: &str, words: &str, inside: &str, after: &str) -> String {
    format!(
        "component App:\n  state n = 0\n  action hear:\n    n = n + 1\n  view:\n    column {root}:\n{before}      scroll {words} flex=1 min-height=0:\n        text `${{n}}`\n{inside}{after}"
    )
}

/// Two pages side by side in one box, each with its own header. The second shows when `own` holds.
fn pages(own: &str) -> String {
    let page = |own: &str| {
        format!("      if {own}:\n        header:\n          link \"A\" href=\"/\"\n        scroll document flex=1 min-height=0:\n          button `${{n}}` press=hear\n")
    };
    format!(
        "routes nav:\n  a \"/\" render=build\n  b \"/b\" render=build\n  notfound render=build\n\ncomponent App:\n  state n = 0\n  action hear:\n    n = n + 1\n  action follow(url: string):\n    nav = go(nav, url)\n  view:\n    column height=\"100%\" navigationKey=`${{top(nav).id}}` navigate=follow:\n{}{}",
        page("top(nav).name == \"a\""),
        page(own)
    )
}

fn embed(source: &str, history: HistoryMode) -> Result<String, String> {
    let (_dir, mut request) = fixture(source);
    request.development = false;
    let custom_element = None;
    let options = crate::EmbedBuild {
        history,
        custom_element,
    };
    let built = crate::build_embed(&request, &options);
    if built.exit_code != 0 {
        return Err(format!("{:?}", built.findings));
    }
    Ok(std::fs::read_to_string(request.out.join("index.js")).unwrap())
}

#[test]
fn page_scroll_gives_an_embedded_app_the_window_with_the_document_history() {
    let source = page("height=\"100%\"", "", "document", "", "");
    let by = page(
        "height=\"100%\"",
        "",
        "id=\"feed\"",
        "        button \"Go\" press=hear\n",
        "",
    )
    .replace("n = n + 1", "scrollBy(0, 200)");
    for source in [&source, &by] {
        for history in [HistoryMode::Memory, HistoryMode::Hash] {
            let error = embed(source, history).unwrap_err();
            assert!(error.contains("the page that embeds this app"), "{error}");
            assert!(error.contains("`--history document`"), "{error}");
        }
        embed(source, HistoryMode::Document).unwrap_or_else(|e| panic!("{e}"));
    }
    let module = embed(&source, HistoryMode::Document).unwrap();
    for outside in ["html:has", "body:has", "scrollbar-gutter"] {
        assert!(!module.contains(outside), "{outside}: {module}");
    }
    // Moving to the start of a route needs no scroll port or offset binding.
    let module = embed(&pages("top(nav).name == \"b\""), HistoryMode::Document).unwrap();
    assert!(!module.contains("__page"), "{module}");
}

#[test]
fn page_scroll_makes_a_block_box_around_the_page_a_column() {
    let shown = |display: &str| {
        let root = format!("height=\"100%\" display={display}");
        publish(&page(&root, "", "document", "", ""), false)
    };
    let column = ":not([hidden]){display:flex!important}";
    for (display, block) in [
        ("\"block\"", true),
        ("(n == 0 ? \"block\" : \"flex\")", true),
        ("(n == 0 ? \"none\" : \"flex\")", false),
    ] {
        let html = shown(display).unwrap_or_else(|e| panic!("{display}: {e}"));
        assert_eq!(html.contains(column), block, "{display}: {html}");
    }
    for display in ["\"grid\"", "(n == 0 ? \"block\" : \"none\")"] {
        let error = shown(display).expect_err(display);
        assert!(error.contains("leave out `display`"), "{error}");
    }
    // The rule reaches only the box that holds the page, so a box further out can say either word.
    let hides = "(n == 0 ? \"flex\" : \"none\")";
    for (outer, holder, block) in [("\"block\"", hides, false), (hides, "\"block\"", true)] {
        let source = format!("component App:\n  state n = 0\n  action hear:\n    n = n + 1\n  view:\n    column height=\"100%\" display={outer}:\n      column flex=1 min-height=0 display={holder}:\n        scroll document flex=1 min-height=0:\n          button `${{n}}` press=hear\n");
        let html = publish(&source, false).unwrap_or_else(|e| panic!("{outer}: {e}"));
        assert_eq!(html.contains(column), block, "{outer}: {html}");
    }
}

#[test]
fn page_scroll_keeps_paint_text_and_timeline_styles_on_ancestors() {
    let root = r#"width="100%" position="relative" outline="none" timeline-scope="--drawer" -webkit-font-smoothing="antialiased" box-shadow="0px 2px 4px #000000" cursor="pointer""#;
    let html = publish(&page(root, "", "document", "", ""), false).unwrap();
    for css in [
        "outline-style:none",
        "timeline-scope:--drawer",
        "-webkit-font-smoothing:antialiased",
        "box-shadow:",
        "cursor:pointer",
    ] {
        assert!(html.contains(css), "{css}: {html}");
    }
}

#[test]
fn page_scroll_skips_siblings_that_take_no_space() {
    let source = |sibling: &str| {
        let before = format!("      {sibling}\n");
        let app = page("width=\"100%\"", &before, "document", "", "");
        format!("style Hidden:\n  display=\"none\"\n\n{app}")
    };
    for sibling in [
        r#"view display="none" aria-hidden=true"#,
        r#"row role="tablist" class=Hidden"#,
        r#"header display="none""#,
        r#"view display=(n == 0 ? "none" : "flex") position="absolute" top=0"#,
        r#"dialog id="sheet" aria-label="Sheet""#,
        r#"view popover="auto" id="tip""#,
    ] {
        let html = publish(&source(sibling), false).unwrap_or_else(|e| panic!("{sibling}: {e}"));
        assert!(!html.contains("--exact-page-bar"), "{sibling}");
    }
    for sibling in [
        "view aria-hidden=true",
        r#"view visibility="hidden""#,
        r#"view class=Hidden display="flex""#,
        r#"view class=(n == 0 ? Hidden : none)"#,
        r#"view display=(n == 0 ? "none" : "flex")"#,
    ] {
        let error = publish(&source(sibling), false).expect_err(sibling);
        assert!(error.contains("would scroll away"), "{sibling}: {error}");
    }
}

#[test]
fn page_scroll_prints_style_only_where_a_scroller_says_document() {
    let pin = "        text \"Top\" position=\"sticky\" top=0\n";
    let on = publish(&page("height=\"100%\"", "", "document", pin, ""), false).unwrap();
    assert!(on.contains("overflow-anchor:none"), "{on}");
    assert!(on.contains("{overflow:clip visible!important"), "{on}");
    for word in ["", "document=false"] {
        let off = publish(&page("height=\"100%\"", "", word, pin, ""), false).unwrap();
        assert!(!off.contains("overflow-anchor"), "{word}: {off}");
        assert!(!off.contains("scroll-document"), "{word}: {off}");
        assert!(!off.contains("scrollbar-gutter"), "{word}: {off}");
    }
}

#[test]
fn page_scroll_measures_a_header_in_every_document_that_shows_one() {
    let header = "      header:\n        text \"Top\"\n";
    let full = "height=\"100%\"";
    // Without state the document needs no other script.
    let quiet = page(full, header, "document", "", "")
        .replace("  state n = 0\n  action hear:\n    n = n + 1\n", "")
        .replace("`${n}`", "\"Still\"");
    let html = publish(&quiet, false).unwrap();
    assert_eq!(html.matches("<script").count(), 1, "{html}");
    assert!(html.contains("--exact-page-bar"), "{html}");
    // The start finds the page's boxes by their places, and a press from before it with them.
    let button = "        button \"More\" press=hear\n";
    let live = publish(&page(full, header, "document", button, ""), false).unwrap();
    assert!(
        live.contains("document.currentScript.remove();</script><script>"),
        "{live}"
    );
    // A pinned box takes no space beside the page, so no one measures it.
    let pinned = "      header position=\"fixed\" top=0 left=0 right=0:\n        text \"Top\"\n      button \"Add\" press=hear position=\"fixed\" bottom=16 right=16\n";
    for (before, words) in [("", "document"), (header, ""), (pinned, "document")] {
        let html = publish(&page(full, before, words, "", ""), false).unwrap();
        assert!(!html.contains("--exact-page-bar"), "{html}");
    }
}

#[test]
fn page_scroll_keeps_the_session_that_places_a_bound_offset() {
    // Without the offset this route is a page of links that needs no script.
    let site = "routes nav:\n  a \"/\" render=build\n  b \"/b\" render=build\n  notfound render=build\n\ncomponent App:\n  action follow(url: string):\n    nav = go(nav, url)\n  view:\n    column height=\"100%\" navigationKey=`${top(nav).id}` navigate=follow:\n      scroll document scrollTop=300 flex=1 min-height=0:\n        link \"B\" href=\"/b\"\n";
    // Beside a request route the pages keep only the part of the session that they need.
    let split = site.replace("\"/b\" render=build", "\"/b\" render=request");
    // One shell serves every address of a route, and nothing else on it needs the session.
    let shell = "routes nav:\n  home \"/\" render=build\n  a \"/a/:id\" render=request\n  notfound render=build\n\ncomponent App:\n  view:\n    column height=\"100%\":\n      scroll document scrollTop=300 flex=1 min-height=0:\n        text top(nav).name\n";
    for (source, places) in [
        (site.to_owned(), true),
        (split, true),
        (shell.to_owned(), true),
        (site.replace(" scrollTop=300", ""), false),
    ] {
        let html = publish(&source, false).unwrap();
        assert_eq!(html.contains("document.scrollingElement"), places, "{html}");
    }
    let quiet = page("height=\"100%\"", "", "document scrollTop=300", "", "");
    let (_dir, mut request) = fixture(&quiet);
    request.development = false;
    let states = r#"{"app":{"id":"dev.exact.test","name":"Test"},"web":{"url_states":["/"],"snapshots":{}}}"#;
    std::fs::write(request.app.join("app.json"), states).unwrap();
    let error = format!("{:?}", crate::prepare(&request).map(|_| ()).unwrap_err());
    assert!(error.contains("no session that could place it"), "{error}");
}

#[test]
fn page_scroll_knows_a_visit_under_a_condition() {
    // The page behind must be marked, or it would stay in the document's flow.
    let site = "routes nav:\n  a \"/\" render=build:\n    b \"/b\" render=build\n  notfound render=build\n\ncomponent App:\n  state n = 0\n  action hear:\n    n = n + 1\n  action follow(url: string):\n    nav = go(nav, url)\n  view:\n    column height=\"100%\" navigationKey=`${top(nav).id}` navigate=follow:\n      for e in stack(nav) key=e.id:\n        if e.name == \"a\":\n          column navigationKey=`${e.id}` position=\"absolute\" inset=0:\n            scroll document flex=1 min-height=0:\n              button `${n}` press=hear\n              link \"B\" href=\"/b\"\n        if e.name == \"b\":\n          column navigationKey=`${e.id}` position=\"absolute\" inset=0:\n            text \"B\"\n";
    let html = publish(site, false).unwrap();
    assert!(html.contains("'data-route-pane':"), "{html}");
    let text = site.replace("key=e.id", "key=e.id.toString()");
    assert_ne!(text, site);
    let bare = site.replacen(" navigationKey=`${e.id}`", "", 1);
    assert_ne!(bare, site);
    let derived = site
        .replace("  view:\n", "  derive visits = stack(nav)\n  view:\n")
        .replace("in stack(nav)", "in visits");
    for source in [derived, text] {
        let html = publish(&source, false).unwrap();
        assert!(html.contains("'data-route-pane':"), "{html}");
    }
    let error = publish(&bare, false).expect_err(&bare);
    assert!(error.contains("when another page covers"), "{error}");
}

#[test]
fn page_scroll_refuses_what_the_window_cannot_do() {
    let full = "height=\"100%\"";
    let bar = "      row height=40:\n        text \"Tools\"\n";
    let header = "      header:\n        text \"Top\"\n";
    // Two calls share one body.
    let badges = "      Badge(label=\"A\")\n      Badge(label=\"B\")\n";
    let badge = "\ncomponent Badge(label: string):\n  view:\n    row:\n      text label\n";
    let tall = "        column height=\"50%\":\n          text \"Half\"\n";
    let refused = |source: String, reason: &str| {
        let error = publish(&source, false).expect_err(&source);
        assert!(error.contains(reason), "{source}\n{error}");
        assert!(error.contains("web.static-required"), "{error}");
    };
    let scroll = |attrs: &str, reason| {
        let words = format!("document{attrs}");
        refused(page(full, "", &words, "", ""), reason);
    };
    scroll("=(n == 0)", "`document` is written");
    scroll(" refresh=hear", "reports no `refresh`");
    scroll(" overflow-x=\"auto\"", "up and down");
    scroll(
        " overflow-y=(n == 1 ? \"hidden\" : \"auto\")",
        "up and down",
    );
    scroll(" aspect-ratio=\"2 / 1\"", "as tall as its content");
    scroll(
        " scroll-restoration=\"manual\"",
        "belongs to the browser's history",
    );
    for width in [" width=\"100%\" padding=16", " min-width=600"] {
        scroll(width, "wider than the window");
    }
    for position in [
        " position=\"absolute\" inset=0",
        " position=\"relative\" inset-block-start=-48",
    ] {
        scroll(position, "on a box around the page's scroller");
    }
    let surrounding =
        |root: &str, before: &str, after: &str| page(root, before, "document", "", after);
    for style in [
        "padding=20",
        "transform=\"translate(0px, 40px)\"",
        "scale=0",
        "overflow-y=\"hidden\"",
        "border-top-width=1",
        "border-style=\"solid\"",
        "filter=\"blur(2px)\"",
        "content-visibility=\"auto\"",
        "aspect-ratio=\"2 / 1\"",
        "margin-left=16",
    ] {
        let root = format!("{full} {style}");
        refused(
            surrounding(&root, "", ""),
            "from that box or move it into the scroller",
        );
    }
    let hover = "      :hover:\n        scale=0.5\n";
    refused(surrounding(full, hover, ""), "scale");
    let animated = |property| {
        let app = surrounding(r#"animation="fade 1s""#, "", "");
        format!("keyframes fade:\n  from {property}=0.5\n  to {property}=1\n\n{app}")
    };
    publish(&animated("opacity"), false).unwrap();
    refused(animated("scale"), "animation");
    refused(surrounding("height=300", "", ""), "fills the window");
    let row = format!("{full} flex-direction=\"row\"");
    refused(surrounding(&row, header, ""), "write `column`");
    let ordered = header.replace("header", "header order=1");
    refused(surrounding(full, &ordered, ""), "leave out `order`");
    let narrow_root = format!("{full} align-items=\"flex-start\"");
    refused(
        page(&narrow_root, "", "document min-width=\"100%\"", "", ""),
        "wider than the window",
    );

    let moving = bar.replace("row", "row position=(n == 1 ? \"fixed\" : \"static\")");
    for (before, after) in [(bar, ""), (&moving[..], ""), ("", bar), (badges, badge)] {
        refused(surrounding(full, before, after), "would scroll away");
    }
    let hidden = badge.replace("row:", "row display=\"none\":");
    publish(&surrounding(full, badges, &hidden), false).unwrap();
    let inside = badges.replace("      B", "        B");
    let sticky = badge.replace("row", "row position=\"sticky\" top=0");
    refused(
        page(full, header, "document", &inside, &sticky),
        "hide under the page's `header`",
    );
    let percent = badge.replace(
        "row",
        "row min-height=(label == \"A\" ? \"50%\" : \"auto\")",
    );
    for (body, extra) in [(tall, ""), (inside.as_str(), percent.as_str())] {
        refused(page(full, "", "document", body, extra), "height in percent");
    }
    let half = page(
        full,
        "",
        "document",
        "        column height=half:\n          text \"A\"\n",
        "",
    );
    let half = half.replace(
        "  view:\n",
        "  derive half = n == 1 ? \"50%\" : \"auto\"\n  view:\n",
    );
    let pointer = |root, before| {
        surrounding(root, before, "").replace("component App:\n", "type Viewport = { pointer: string }\ncomponent App:\n  resource viewport = exactViewport() as shape Viewport\n")
    };
    let coarse = pointer(
        r#"overflow-y=(viewport.pointer == "coarse" ? "hidden" : "visible")"#,
        header,
    );
    let hidden = pointer(
        full,
        "      view display=(viewport.pointer == \"coarse\" ? \"flex\" : \"none\")\n",
    );
    let positioned = pointer(
        full,
        "      view position=(viewport.pointer == \"coarse\" ? \"relative\" : \"fixed\")\n",
    );
    let responsive = hidden.replace("view display", "header display");
    assert!(publish(&responsive, false)
        .unwrap()
        .contains("--exact-page-bar"));
    // Fixed at some widths only: a header stays at the top all the same, and another box is refused.
    let narrow = |tag: &str| {
        let position = "position=(viewport.width < 700 ? \"relative\" : \"fixed\")";
        page(full, &header.replace("header", &format!("{tag} {position}")), "document", "", "").replace("component App:\n", "type Viewport = {\n  width: number,\n}\n\ncomponent App:\n  resource viewport = exactViewport() as shape Viewport\n")
    };
    let html = publish(&narrow("header"), false).unwrap();
    assert!(html.contains("--exact-page-bar"), "{html}");
    for (source, reason) in [
        (half, "height in percent"),
        (narrow("column"), "would scroll away"),
        (coarse, "Remove `overflow-y`"),
        (hidden, "would scroll away"),
        (positioned, "would scroll away"),
    ] {
        let error = publish(&source, false).expect_err(&source);
        assert!(error.contains(reason), "{source}\n{error}");
    }
    let pane = pages("top(nav).name == \"b\"").replace(
        "scroll document",
        "scroll document navigationKey=`${top(nav).id}`",
    );
    let error = publish(&pane, false).unwrap_err();
    assert!(
        error.contains("on a box around the page's scroller"),
        "{error}"
    );
    let mixed = pages("top(nav).name == \"b\"").replacen("header", "header position=\"fixed\"", 1);
    let error = publish(&mixed, false).unwrap_err();
    assert!(error.contains("or on none"), "{error}");
    let error = publish(&pages("true"), false).unwrap_err();
    assert!(error.contains("would scroll away"), "{error}");
    for own in ["top(nav).name == \"b\"", "top(nav).name != \"a\""] {
        publish(&pages(own), false).unwrap_or_else(|e| panic!("{own}: {e}"));
    }
    // One body, first in the header and then under it.
    let pinned = "\ncomponent Bar(label: string):\n  view:\n    row position=\"sticky\" top=0:\n      text label\n";
    let (top, low) = (
        "      header:\n        Bar(label=\"A\")\n",
        "        column:\n          Bar(label=\"B\")\n",
    );
    let error = publish(&page(full, top, "document", low, pinned), false).unwrap_err();
    assert!(error.contains("hide under"), "{error}");
    let foot = pinned.replace("top=0", "bottom=0");
    let centred = "height=\"100%\" max-width=600 margin-left=\"auto\" margin-right=\"auto\"";
    for (root, before, words) in [
        (full, top, "document padding=16"),
        (
            centred,
            "",
            "document width=\"100%\" padding=16 box-sizing=\"border-box\"",
        ),
    ] {
        let source = page(root, before, words, low, &foot);
        publish(&source, false).unwrap_or_else(|e| panic!("{source}: {e}"));
    }
    let error = publish(&page(full, "", "document", "", ""), true).unwrap_err();
    assert!(error.contains("the page that embeds this app"), "{error}");
    let go = "        button \"Go\" press=hear\n";
    let by = page(full, "", "id=\"feed\"", go, "").replace("n = n + 1", "scrollBy(0, 200)");
    let error = publish(&by, true).unwrap_err();
    assert!(error.contains("name a scroller of the app"), "{error}");
    let own = by.replace("(0, 200)", "(\"feed\", 0, 200)");
    publish(&own, true).unwrap_or_else(|e| panic!("{own}: {e}"));
}

#[test]
fn only_a_routed_app_with_pages_in_the_flow_takes_covered_pages_out_of_it() {
    let shell = "routes nav:\n  tab home \"/\" render=build:\n    far \"/far\" render=build\n  tab other \"/other\" render=build\n  notfound render=build\ncomponent App:\n  action go:\n    nav = push(nav, \"/far\")\n  action leave:\n    nav = back(nav)\n  action pick(name: string):\n    nav = select(nav, name)\n  view:\n    column navigationKey=`${top(nav).id}`:\n      button \"Go\" press=go\n      button \"Leave\" press=leave\n";
    let stack = |page: &str| {
        format!("{shell}      for e in stack(nav) key=e.id:\n        {page} navigationKey=`${{e.id}}`:\n          text e.name\n")
    };
    let table = format!("{}    table navigationKey=`${{top(nav).id}}`:\n      for e in stack(nav) key=e.id:\n        tbody navigationKey=`${{e.id}}`:\n          tr:\n            td:\n              button e.name press=go\n", shell.split_once("    column navigationKey").unwrap().0);
    let literal = |style: &str| {
        format!("{shell}      column navigationKey=(top(nav).name == \"far\" ? \"0\" : `${{top(nav).id}}`){style}:\n        text \"Home\"\n      column navigationKey=(top(nav).name == \"far\" ? `${{top(nav).id}}` : \"far\") position=\"absolute\":\n        text \"Far\"\n")
    };
    let tabs = |style: &str| {
        format!("{shell}      row role=\"tablist\":\n        button \"Home\" role=\"tab\" aria-controls=\"panel-home\" aria-selected=(nav.tab == \"home\") press=pick(\"home\")\n        button \"Other\" role=\"tab\" aria-controls=\"panel-other\" aria-selected=(nav.tab == \"other\") press=pick(\"other\")\n      for t in nav.tabs key=t.name:\n        column role=\"tabpanel\" id=`panel-${{t.name}}`{style}:\n          for e in t.stack key=e.id:\n            column navigationKey=`${{e.id}}` position=\"absolute\":\n              text e.name\n")
    };
    let declared = |root: &str| {
        format!("routes nav:\n  home \"/\" split Home width=280 minWidth=600 empty=Nothing render=build:\n    far \"/far\" Far render=build\n  notfound Nothing render=build\ncomponent App:\n  action go:\n    nav = push(nav, \"/far\")\n  view:\n    main:\n      button \"Go\" press=go\n      outlet\ncomponent Home:\n  view:\n    column{root}:\n      text \"Home\"\ncomponent Far:\n  view:\n    column{root}:\n      text \"Far\"\ncomponent Nothing:\n  view:\n    column{root}:\n      text \"Nothing\"\n")
    };
    for (source, flows) in [
        (declared(""), true),
        (declared(" position=\"absolute\""), false),
        (stack("column"), true),
        (stack("column position=\"relative\""), true),
        (
            stack("column navigationPresentation=(e.name == \"far\" ? \"modal\" : \"none\")"),
            true,
        ),
        (stack("column position=\"absolute\""), false),
        (stack("column position=\"fixed\""), false),
        (table, false),
        (
            stack("column navigationSplit=(e.name == \"home\" ? \"280\" : \"none\")"),
            true,
        ),
        (literal(""), true),
        (literal(" position=\"absolute\""), false),
        (tabs(" position=\"absolute\""), false),
        (tabs(""), true),
        (stack("column inert=(e.name == \"home\")"), true),
        // Elements without styles of their own.
        (declared("").replace("    column:", "    section:"), true),
        (stack("section"), true),
        (tabs("").replace("column role", "section role"), true),
        (stack("column overflow=\"hidden\""), true),
        // These can have a scroll bar.
        (stack("scroll max-height=400"), true),
        (declared(" overflow-y=\"auto\""), true),
        (tabs(" overflow-y=\"auto\""), true),
    ] {
        for development in [false, true] {
            let (_dir, mut build) = crate::regressions_tests::fixture(&source);
            build.development = development;
            let site = crate::prepare(&build).unwrap();
            let found = |text: &str| {
                site.files
                    .values()
                    .any(|file| String::from_utf8_lossy(file).contains(text))
            };
            // A page that stays visible while it is covered may not hold a size of its own.
            let below = ["navigationPresentation", "navigationSplit", " split "];
            let below = below.iter().any(|name| source.contains(name));
            // Only without these does `inert` mean that a page is covered.
            let inert = source.contains(" inert=");
            let scrolls = source.contains("  scroll ") || source.contains("overflow-y");
            for (part, expected) in [
                ("n._box=';", flows),
                ("if(!n.inert)", flows && !below && !inert),
                ("style:row._attrs.style+node._box", flows),
                ("--exact-page-w", flows && below),
                ("?';scrollbar-width:none':''", scrolls && !below),
                ("?';--exact-page-bars:0':''", scrolls && below),
                ("{scrollbar-width:none!important}", scrolls && below),
            ] {
                assert_eq!(found(part), expected, "{part}: {source}");
            }
            // A row without a style would keep the held size after its page returns.
            for file in site.files.values().filter(|_| flows) {
                for row in String::from_utf8_lossy(file).split("{tag:").skip(1) {
                    let attrs = &row[..row.find('}').unwrap()];
                    let page = ["'data-route-pane':", "'data-route-top':"];
                    let page = page.iter().any(|mark| attrs.contains(mark));
                    assert!(!page || attrs.contains("style:"), "{attrs}: {source}");
                }
            }
        }
    }
}

#[test]
fn page_scroll_marks_modal_presenter_only_for_apps_with_overlays() {
    // Non-modal app with scroll document pays zero presenter overhead.
    let plain = "routes nav:\n  home \"/\" render=build\n  detail \"/detail\" render=build\n  notfound render=build\n\ncomponent App:\n  action follow(url: string):\n    nav = go(nav, url)\n  view:\n    column height=\"100%\" navigationKey=`${top(nav).id}` navigate=follow:\n      for e in stack(nav) key=e.id:\n        if e.name == \"home\":\n          column navigationKey=`${e.id}` position=\"absolute\" inset=0:\n            scroll document flex=1 min-height=0:\n              link \"Detail\" href=\"/detail\"\n              list virtualized=true display=\"block\" max-height=\"none\":\n                for i in range(200) key=i:\n                  text `${i}` height=40\n        if e.name == \"detail\":\n          column navigationKey=`${e.id}` position=\"absolute\" inset=0:\n            text \"Detail\"\n";
    let plain_html = publish(plain, false).unwrap();
    assert!(!plain_html.contains("data-route-presenter"), "{plain_html}");
    assert!(!plain_html.contains("routePresenters"), "{plain_html}");
    assert!(
        !plain_html.contains("+[data-route-modal]:not([navigationpresentation=fullscreen])"),
        "{plain_html}"
    );

    // Modal route marks its immediate presenter in cold HTML and runtime, while fullscreen does not.
    let modal = "routes nav:\n  home \"/\" render=build Home:\n    sheet \"/sheet\" render=build Sheet\n    full \"/full\" render=build Full\n  notfound render=build Home\n\ncomponent App:\n  action follow(url: string):\n    nav = go(nav, url)\n  action open(url: string):\n    nav = push(nav, url)\n  action close:\n    nav = back(nav)\n  provide:\n    open\n    close\n  view:\n    view navigationKey=`${top(nav).id}` navigate=follow width=\"100%\" min-height=\"100dvh\":\n      outlet\n\ncomponent Home(entry: Entry):\n  inject:\n    open: action(string)\n  view:\n    view width=\"100%\" min-height=\"100dvh\":\n      scroll document width=\"100%\" height=\"100dvh\":\n        button \"Sheet\" press=open(\"/sheet\")\n\ncomponent Sheet(entry: Entry):\n  inject:\n    close: action\n  view:\n    view navigationPresentation=\"modal\" position=\"fixed\" inset=0:\n      button \"Close\" press=close\n\ncomponent Full(entry: Entry):\n  inject:\n    close: action\n  view:\n    view navigationPresentation=\"fullscreen\" position=\"fixed\" inset=0:\n      button \"Close\" press=close\n";
    let sheet = modal.replace(
        r#"navigationPresentation="modal""#,
        r#"navigationPresentation="modal" navigationDetent="large""#,
    );
    let error = publish(&sheet, false).unwrap_err();
    assert!(error.contains("two visits at once"), "{error}");

    let local = modal.replace(
        r#"button "Sheet""#,
        r#"dialog id="sheet" aria-label="Sheet" navigationDetent="large":
          text "Content"
        button "Sheet""#,
    );
    let html = publish(&local, false).unwrap();
    assert!(html.contains("<dialog"));
    assert!(html.contains("data-exact-scroll-document"));

    // Fullscreen visits alone add nothing either, and a computed presentation can be a modal.
    let presents = |value: &str| {
        let source = modal.replace("\"modal\"", value);
        let (_dir, mut request) = fixture(&source);
        request.development = false;
        let built = crate::prepare(&request).unwrap();
        String::from_utf8_lossy(&built.files["index.html"]).into_owned()
    };
    let fullscreen = presents("\"fullscreen\"");
    for part in [
        "route-presenter",
        "routePresenters",
        "+[data-route-modal]:not([navigationpresentation=fullscreen])",
    ] {
        assert!(!fullscreen.contains(part), "{part}: {fullscreen}");
    }
    let computed = presents("(entry.name == \"sheet\" ? \"modal\" : \"\")");
    assert!(computed.contains("routePresenters()"), "{computed}");

    let boxed = modal.replace("scroll document", "view").replace(
        "        button \"Sheet\"",
        "        list virtualized=true height=400 estimated-item-height=40:\n          for i in range(100) key=i:\n            text `Row ${i}`\n        button \"Sheet\"",
    );
    for source in [modal, &boxed] {
        let (_dir, mut request) = fixture(source);
        request.development = false;
        let built = crate::prepare(&request).unwrap();
        let read = |path: &str| String::from_utf8_lossy(&built.files[path]).into_owned();
        let home = read("index.html");
        let sheet = read("sheet/index.html");
        let full = read("full/index.html");
        assert!(home.contains("routePresenters()"), "{home}");
        if source == modal {
            assert!(home.contains(":not([data-route-presenter])"), "{home}");
        }
        assert!(
            sheet.contains("data-route-pane data-route-presenter inert"),
            "{sheet}"
        );
        assert!(
            !full.contains("data-route-pane data-route-presenter inert"),
            "{full}"
        );
    }
}
