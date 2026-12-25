//! LLP 1172.011.001 §3.1: which boxes the page's own scroll admits, and what others publish.
use crate::regressions_tests::fixture;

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

#[test]
fn page_scroll_prints_style_only_where_a_scroller_says_document() {
    let on = publish(&page("height=\"100%\"", "", "document", "", ""), false).unwrap();
    assert!(on.contains("{overflow:clip visible!important"), "{on}");
    for word in ["", "document=false"] {
        let off = publish(&page("height=\"100%\"", "", word, "", ""), false).unwrap();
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
    for (root, before, words, inside, after, reason) in [
        (
            full,
            "",
            "document=(n == 0)",
            "",
            "",
            "`document` is written",
        ),
        (
            full,
            "",
            "document refresh=hear",
            "",
            "",
            "reports no `refresh`",
        ),
        (
            full,
            "",
            "document overflow-x=\"auto\"",
            "",
            "",
            "up and down",
        ),
        ("height=300", "", "document", "", "", "fills the window"),
        (
            "height=\"100%\" padding=20",
            "",
            "document",
            "",
            "",
            "move the other styles into the scroller",
        ),
        (
            "height=\"100%\" transform=\"translate(0px, 40px)\"",
            "",
            "document",
            "",
            "",
            "move the other styles into the scroller",
        ),
        (
            "height=\"100%\" aspect-ratio=\"2 / 1\"",
            "",
            "document",
            "",
            "",
            "move the other styles into the scroller",
        ),
        (
            "height=\"100%\" flex-direction=\"row\"",
            header,
            "document",
            "",
            "",
            "write `column`",
        ),
        (
            full,
            "",
            "document aspect-ratio=\"2 / 1\"",
            "",
            "",
            "as tall as its content",
        ),
        (
            full,
            &header.replace("header", "header order=1"),
            "document",
            "",
            "",
            "leave out `order`",
        ),
        (
            full,
            "",
            "document position=\"absolute\" inset=0",
            "",
            "",
            "on a box around the page's scroller",
        ),
        (
            full,
            "",
            "document position=\"relative\" inset-block-start=-48",
            "",
            "",
            "on a box around the page's scroller",
        ),
        (full, bar, "document", "", "", "would scroll away"),
        (
            full,
            &bar.replace("row", "row position=(n == 1 ? \"fixed\" : \"static\")"),
            "document",
            "",
            "",
            "would scroll away",
        ),
        (full, "", "document", "", bar, "would scroll away"),
        (full, badges, "document", "", badge, "would scroll away"),
        (
            full,
            header,
            "document",
            &badges.replace("      B", "        B"),
            &badge.replace("row", "row position=\"sticky\" top=0"),
            "hide under the page's `header`",
        ),
        (full, "", "document", tall, "", "height in percent"),
        (
            full,
            "",
            "document",
            "        Badge(label=\"A\")\n        Badge(label=\"B\")\n",
            &badge.replace(
                "row",
                "row min-height=(label == \"A\" ? \"50%\" : \"auto\")",
            ),
            "height in percent",
        ),
        (
            full,
            "",
            "document overflow-y=(n == 1 ? \"hidden\" : \"auto\")",
            "",
            "",
            "up and down",
        ),
        (
            full,
            "",
            "document scroll-restoration=\"manual\"",
            "",
            "",
            "belongs to the browser's history",
        ),
        (
            "height=\"100%\" margin-left=16",
            "",
            "document",
            "",
            "",
            "move the other styles into the scroller",
        ),
        (
            full,
            "",
            "document width=\"100%\" padding=16",
            "",
            "",
            "wider than the window",
        ),
        (
            full,
            "",
            "document min-width=600",
            "",
            "",
            "wider than the window",
        ),
        (
            "height=\"100%\" align-items=\"flex-start\"",
            "",
            "document min-width=\"100%\"",
            "",
            "",
            "wider than the window",
        ),
    ] {
        let source = page(root, before, words, inside, after);
        let error = publish(&source, false).expect_err(&source);
        assert!(error.contains(reason), "{source}\n{error}");
        assert!(error.contains("web.static-required"), "{error}");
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
    let coarse =
        "height=\"100%\" overflow-y=(viewport.pointer == \"coarse\" ? \"hidden\" : \"visible\")";
    let coarse = page(coarse, header, "document", "", "").replace("component App:\n", "type Viewport = {\n  pointer: string,\n}\n\ncomponent App:\n  resource viewport = exactViewport() as shape Viewport\n");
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
        (coarse, "move the other styles into the scroller"),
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
