//! What each native host admits of an `iframe`.
use super::*;

#[test]
fn bundled_page_refuses_navigation_without_changing_its_sandbox() {
    let source = r#"component App
  state note = ""
  action receive(data: string)
    note = data
  action went(e: FrameNavigation)
    note = e.destination
  view
    iframe "/deck/index.html" sandbox="allow-scripts allow-same-origin" message=receive navigate=went
"#;
    let check =
        |src: &str| crate::reader::bundled_entry(&contract::compile(src).unwrap()).map(|_| ());
    let error = check(source).unwrap_err();
    assert!(
        error.contains("does not support the `navigate=` handler") && !error.contains("sandbox"),
        "{error}"
    );
    check(&source.replace(" navigate=went", "")).unwrap();
}

#[test]
fn automatic_document_navigation_requires_an_unconditional_veto() {
    let source = r#"component App
  state last = ""
  action went(e: FrameNavigation)
    preventDefault()
    last = e.navigationType
  view
    iframe "data:text/html,Hello" sandbox="" navigate=went -exact-navigation="all"
"#;
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for host in ["iOS", "macOS", "Windows", "Linux"] {
        let check = |s: &str| {
            let plan = contract::compile(s).unwrap();
            crate::reader::documents(
                &plan,
                app,
                false,
                host,
                &[exact_plan::EventKind::Navigate],
                None,
            )
        };
        check(source).unwrap();
        check(&source.replace(r#"sandbox="""#, r#"sandbox="allow-scripts""#)).unwrap();
        for bad in [
            source.replace(" navigate=went", ""),
            source.replace("    preventDefault()\n", ""),
            source.replace(
                "preventDefault()",
                "if e.url == last\n      preventDefault()",
            ),
        ] {
            let error = check(&bad).unwrap_err();
            assert!(
                error.contains("-exact-navigation") && error.contains("preventDefault"),
                "{error}"
            );
        }
    }
}

#[test]
fn android_frames_require_an_unconditional_veto_in_a_sandbox_or_tab() {
    let source = r#"component App
  state last = ""
  action went(e: FrameNavigation)
    last = e.destination
  action moved(e: FrameNavigation)
    last = e.url
  view
    iframe "data:text/html,Hello" sandbox="allow-scripts" navigate=went currententrychange=moved navigatesuccess=moved navigateerror=moved
"#;
    let vetoed = source.replace("    last = e.destination", "    preventDefault()");
    let passive = vetoed.replace("allow-scripts", "");
    let check = |src: &str| {
        require_presenters(&contract::compile(src).unwrap(), Some(android_targets()[0]))
    };
    let all = |s: &str| s.replace("navigate=went", r#"navigate=went -exact-navigation="all""#);
    check(&all(&passive)).unwrap();
    check(&all(&vetoed)).unwrap();
    assert!(check(&all(source))
        .unwrap_err()
        .contains("-exact-navigation"));
    assert!(contract::compile(&all(source).replace(r#""all""#, r#""some""#)).is_err());
    check(&passive).unwrap();
    for page in [&passive, &vetoed] {
        check(&page.replace("data:text/html,Hello", "https://example.com/")).unwrap();
    }
    let tab = passive.replace(
        r#""data:text/html,Hello" sandbox="""#,
        r#""https://example.com/" partition="persist:work""#,
    );
    check(&tab).unwrap();
    for bad in [
        tab.replace("https://example.com/", "http://example.com/"),
        tab.replace(
            "  view\n",
            "  action window(e: FrameNewWindow)\n    last = e.url\n  view\n",
        )
        .replace("navigate=went", "navigate=went newwindow=window"),
        tab.replace(
            "preventDefault()",
            "if e.url == last\n      preventDefault()",
        ),
        passive.replace("data:text/html,Hello", "http://example.com/"),
        passive.replace(r#" sandbox="""#, ""),
        passive.replace(
            "preventDefault()",
            "if e.url == last\n      preventDefault()",
        ),
    ] {
        assert!(check(&bad).unwrap_err().contains("preventDefault"));
    }
    let [plan, vetoed] = [source, &vetoed].map(|src| contract::compile(src).unwrap());
    for target in android_targets() {
        require_presenters(&plan, Some(target)).unwrap();
        require_presenters(&vetoed, Some(target)).unwrap();
    }
}

#[test]
fn android_refuses_a_frame_command_in_an_app_without_an_iframe() {
    // A computed id and a shared component keep the compiler from naming the iframe.
    let plan = |command: &str, frame: &str| {
        contract::compile(&format!(
            r#"component App
  state tab = "tab"
  action go
    {command}
  action pick
    tab = "other"
  view
    column
      button "Go" press=go
      button "Pick" press=pick
      Row(label="a")
      Row(label="b")
{frame}
component Row
  props
    label: string
  view
    row
      text label
      text "more"
"#
        ))
        .unwrap()
    };
    let frame = "      iframe id=tab src=\"data:text/html,Hello\" height=20\n";
    for command in [
        r#"navigate(tab, "https://example.com/")"#,
        "traverseHistory(tab, -1)",
        "stopLoading(tab)",
        "clearStorageData(tab)",
        r#"replyMessage(tab, "yes")"#,
    ] {
        let name = command.split('(').next().unwrap();
        for target in android_targets() {
            let error = require_presenters(&plan(command, ""), Some(target)).unwrap_err();
            assert!(
                error.contains(&format!("`{name}` needs an `iframe`")),
                "{error}"
            );
            require_presenters(&plan(command, frame), Some(target)).unwrap();
        }
    }
}

#[test]
fn android_frames_admit_only_served_pages_and_commands() {
    let source = r#"component App:
  state count = 0
  action loaded:
    count = count + 1
  action received(data: string):
    count = 0
  action again:
    reload("tab")
  view:
    column:
      iframe id="tab" src="https://example.com/" sandbox="allow-scripts" load=loaded height=200
      button "Reload" press=again
      text count.toString()
"#;
    let check = |src: &str| {
        let plan = contract::compile(src).unwrap();
        require_presenters(&plan, Some(android_targets()[0]))
    };
    check(source).unwrap();
    let canvas = source
        .replace(
            "      iframe",
            "      canvas surface=world() width=100 height=100\n      iframe",
        )
        .replace(r#"reload("tab")"#, r#"postMessage("hi", "world")"#);
    check(&canvas).unwrap();
    let url = "https://example.com/";
    check(
        &source
            .replace(url, "data:text/html,Credits")
            .replace("allow-scripts", ""),
    )
    .unwrap();
    for (from, to, key) in [
        (url, "file:///deck/index.html", "src"),
        (url, "/deck/index.html", "src"),
        (url, "javascript:run()", "src"),
        (url, "data:text/html", "src"),
        ("allow-scripts", "allow-popups", "sandbox"),
        ("load=loaded", "message=received", "message="),
        (
            r#"reload("tab")"#,
            r#"postMessage("hi", "tab")"#,
            "postMessage",
        ),
        (
            r#"reload("tab")"#,
            r#"reload("tab", ignoreCache=true)"#,
            "ignoreCache",
        ),
        (
            r#"reload("tab")"#,
            r#"reload("tab", ignoreCache=(count > 0))"#,
            "ignoreCache",
        ),
    ] {
        let error = check(&source.replace(from, to)).unwrap_err();
        assert!(error.contains(key) && error.contains("iframe"), "{error}");
    }
}

#[test]
fn a_web_page_lets_the_app_decide_before_and_in_a_branch() {
    let source = r#"component App
  state last = ""
  action went(e: FrameNavigation)
    preventDefault()
    last = e.navigationType
    if e.destination == "https://example.com/end"
      navigate("tab", e.destination)
  view
    iframe id="tab" src="https://example.com/" sandbox="" navigate=went height=200
"#;
    let late = source
        .replace("    preventDefault()\n", "")
        .replace("      navigate", "      preventDefault()\n      navigate");
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let web = crate::reader::Web {
        allows: &[],
        moves: true,
    };
    for host in ["Windows", "Linux"] {
        let read = |source: &str| {
            let plan = contract::compile(source).unwrap();
            crate::reader::documents(&plan, app, false, host, &[], Some(web))
        };
        for source in [source, &late] {
            assert!(read(source).unwrap().is_empty(), "{host}");
        }
    }
}

const TAB: &str = r#"component App
  state last = ""
  action heard(e: FrameMessage)
    last = e.origin
    replyMessage(e.id, "yes")
  view
    iframe id="tab" src="https://example.com/" partition="persist:work" messageOrigins="https://pay.example.com" message=heard
"#;

#[test]
fn android_takes_a_kept_partition_and_messages_from_named_origins() {
    let plan = |src: &str| contract::compile(src).unwrap();
    let check = |src: &str| require_presenters(&plan(src), Some(android_targets()[0]));
    let partition = r#"partition="persist:work""#;
    let origins = r#"messageOrigins="https://pay.example.com""#;
    let sandbox = r#"sandbox="allow-scripts""#;
    let hears = format!(" {origins} message=heard");
    let alone = TAB
        .replace(&hears, "")
        .replace("    replyMessage(e.id, \"yes\")\n", "");
    let plain = alone.replace(partition, sandbox);
    for (src, tabs) in [
        (TAB, true),
        (&alone, true),
        (&TAB.replace(partition, sandbox), true),
        (
            &TAB.replace(
                "pay.example.com",
                "pay.example.com:8443 http://localhost:3000 http://localhost",
            ),
            true,
        ),
        (&plain, false),
        // The page host checks a name that only the running app knows.
        (&TAB.replace("\"persist:work\"", "`persist:${last}`"), true),
    ] {
        check(src).unwrap();
        assert_eq!(crate::reader::tabs(&plan(src)), tabs, "{src}");
    }
    for name in [
        "work",
        "persist:",
        "persist:a b",
        "persist:../a",
        "persist:é",
    ] {
        let error = check(&TAB.replace("persist:work", name)).unwrap_err();
        assert!(
            error.contains(r#"partition="persist:work""#),
            "{name}: {error}"
        );
    }
    let long = "a".repeat(65);
    assert!(check(&TAB.replace("work", &long)).is_err());
    check(&TAB.replace("work", &long[1..])).unwrap();
    for origin in [
        "",
        "*",
        "https://*.example.com",
        "https://pay.example.com/",
        "https://pay.example.com/pay",
        "https://Pay.example.com",
        "https://pay.example.com:443",
        "https://user@pay.example.com",
        "http://pay.example.com",
        "http://localhost.example.com",
        "http://localhost:3000@example.com",
        "https://a.example,https://b.example",
        "https://ok.example.com pay.example.com",
        "null",
    ] {
        let result = check(&TAB.replace("https://pay.example.com", origin));
        let error = result.expect_err(origin);
        assert!(
            error.contains("each origin in `messageOrigins`"),
            "{origin}: {error}"
        );
    }
    let window = "  action window(e: FrameNewWindow)\n    last = e.url\n  view\n";
    let window = alone
        .replace("  view\n", window)
        .replace(partition, &format!("{partition} newwindow=window"));
    check(&window).unwrap();
    let silent = TAB.replace(" message=heard", "");
    let data = TAB.replace("https://example.com/", "data:text/html,Hello");
    let data = data.replace(partition, sandbox);
    let broken = TAB.replace("https://example.com/", r"https://example.com/\n");
    for (src, says) in [
        (
            TAB.replace(
                "\"persist:work\"",
                r#"(last == "" ? "persist:work" : "work")"#,
            ),
            r#"partition="persist:work""#,
        ),
        (
            TAB.replace("\"https://pay.example.com\"", "last"),
            "as a literal",
        ),
        (silent, "Add `message=` or remove `messageOrigins`"),
        (TAB.replace(partition, "sandbox=\"\""), "runs no script"),
        (window.replace(partition, sandbox), "Add a `partition`"),
        (data, "Use an HTTPS address on one line."),
        (broken, "Use an HTTPS address on one line."),
    ] {
        let error = check(&src).unwrap_err();
        assert!(error.contains(says) && error.contains("iframe"), "{error}");
    }
}

#[test]
fn other_hosts_refuse_a_partition_and_message_origins_by_name() {
    use exact_plan::EventKind::{Load, Message, Navigate};
    let only = TAB.replace(r#"partition="persist:work""#, r#"sandbox="allow-scripts""#);
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for (src, name) in [(TAB, "`partition`"), (&only, "`messageOrigins`")] {
        let plan = contract::compile(src).unwrap();
        let web = |moves| Some(crate::reader::Web { allows: &[], moves });
        for (host, web) in [
            ("macOS", None),
            ("Windows", web(true)),
            ("Linux", web(false)),
        ] {
            let heard = [Load, Navigate, Message];
            let read = crate::reader::documents(&plan, app, false, host, &heard, web);
            let error = read.unwrap_err();
            assert!(error.contains(name) && error.contains(host), "{error}");
        }
        let error = crate::reader::bundled_entry(&plan).unwrap_err();
        assert!(error.contains(name), "{error}");
    }
}
