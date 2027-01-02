#[path = "publication_tests/constant_conditions_tests.rs"]
mod constant_conditions;

#[path = "publication_tests/background_tests.rs"]
mod backgrounds;
#[path = "publication_tests/drawing_tests.rs"]
mod drawings;
#[path = "publication_tests/early_media_tests.rs"]
mod early_media;
#[path = "publication_tests/files_tests.rs"]
mod files;

#[test]
fn native_button_style_adds_no_fields_to_live_buttons() {
    let source = r#"component App:
  state picked = 0
  action pick(i: number):
    picked = i
  view:
    main:
      for i in [0, 1] key=i:
        button "Pick" press=pick(i) buttonStyle="filled" aria-pressed=(i == picked)
"#;
    let plain = source.replace(r#" buttonStyle="filled""#, "");
    let build = |source| crate::expr_tests::build(source).unwrap();
    assert_eq!(build(source), build(&plain));
}

#[test]
fn appending_tab_keys_does_not_double_a_large_document() {
    let size = 256 * 1024;
    let mut html = vec![b'x'; size];
    let script = crate::tab_keys::Script {
        keys: Some(crate::tab_keys::Keys::Tabs),
        groups: [true; exact_kernel_style::ROLE_KEYS.len()],
        segments: false,
        press: false,
        menu: false,
        fieldset: false,
        inert: Default::default(),
        dialogs: false,
        returns: false,
        replace: false,
        menu_ends: false,
        widgets: false,
        tree: false,
        listbox: false,
        rows: false,
        popups: false,
        grid: false,
        own_grid: false,
        own_groups: false,
        group_keys: false,
    };
    crate::tab_keys::emit(&mut html, None, script, None);
    html.extend_from_slice(super::DOCUMENT_END.as_bytes());
    assert!(html.capacity() < 2 * size);
}

#[test]
fn web_open_reports_publication_progress_without_measuring_compression() {
    use exact_session_host::stage;
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("web");
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/hello");
    let mut design = crate::Design::read_session(
        app.canonicalize().unwrap(),
        std::fs::read_to_string(app.join("app.contract")).unwrap(),
        None,
        String::new(),
        Default::default(),
    );
    stage::write(&dir, "compile").unwrap();
    let result = design.publish(&dir.join("publication"));
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    assert_eq!(result.result["compression_work"]["bytes"], 0);
    assert_eq!(stage::read(&dir).unwrap().name, "publish");
}

#[test]
fn identical_artifacts_share_brotli_measurement() {
    use super::{brotli_bytes, publish};
    let output = tempfile::tempdir().unwrap();
    let out = output.path().join("site");
    let one = b"home and the other route render the same HTML".to_vec();
    let two = b"different route bytes".to_vec();
    let files = [
        ("a.html".into(), one.clone()),
        ("b.html".into(), one.clone()),
        ("c.html".into(), two.clone()),
    ];
    let result = publish(&out, files.clone().into()).unwrap();
    assert_eq!(result.result["compression_work"]["artifacts"], 2);
    assert_eq!(
        result.result["compression_work"]["bytes"],
        one.len() + two.len()
    );
    for ((file, bytes), measured) in files.iter().zip(result.result["files"].as_array().unwrap()) {
        assert_eq!(std::fs::read(out.join(file)).unwrap(), *bytes);
        assert_eq!(measured["brotli"], brotli_bytes(bytes).unwrap());
    }
    assert_eq!(result.artifacts[0].revision, result.artifacts[1].revision);
    assert_ne!(result.artifacts[0].revision, result.artifacts[2].revision);
}

#[test]
fn unmeasured_publication_compresses_nothing() {
    use super::{publish_with_measure, Measure};
    let output = tempfile::tempdir().unwrap();
    let out = output.path().join("site");
    let a = b"<html><body>dev page A</body></html>".to_vec();
    let b = b"<html><body>dev page B</body></html>".to_vec();
    let files = [("a.html".into(), a.clone()), ("b.html".into(), b.clone())];
    let result = publish_with_measure(&out, files.into(), Measure::RawOnly).unwrap();
    assert_eq!(result.result["compression_work"]["artifacts"], 0);
    assert_eq!(result.result["compression_work"]["bytes"], 0);
    for row in result.result["files"].as_array().unwrap() {
        assert!(
            row.get("brotli").is_none(),
            "RawOnly must omit `brotli` instead of fabricating 0: {row}"
        );
        assert!(row["raw"].as_u64().unwrap() > 0);
    }
    assert_eq!(std::fs::read(out.join("a.html")).unwrap(), a);
    assert_eq!(std::fs::read(out.join("b.html")).unwrap(), b);
}

#[test]
fn a_site_goes_into_an_empty_folder_and_into_no_other() {
    use super::{publish_with_measure, Measure};
    let output = tempfile::tempdir().unwrap();
    let publish = |name: &str| {
        let files = [("index.html".into(), b"<html></html>".to_vec())];
        publish_with_measure(&output.path().join(name), files.into(), Measure::RawOnly)
    };
    for name in ["empty", "used"] {
        std::fs::create_dir(output.path().join(name)).unwrap();
    }
    std::fs::write(output.path().join("used/notes.txt"), "keep").unwrap();
    publish("empty").unwrap();
    assert!(output.path().join("empty/index.html").exists());
    let error = publish("used").unwrap_err();
    assert!(error.message.contains("cannot erase unrelated files"));
    assert!(output.path().join("used/notes.txt").exists());
}

#[test]
fn one_job_runs_on_the_caller_in_input_order() {
    let caller = std::thread::current().id();
    let sizes = [1, 3, 2];
    let results = crate::output_measure::in_parallel(
        &sizes,
        &crate::CheckJobs {
            limit: std::num::NonZeroUsize::new(1),
            ..Default::default()
        },
        |&size| size,
        |&size| {
            assert_eq!(std::thread::current().id(), caller);
            size
        },
    );
    assert_eq!(results, sizes);
}

#[test]
fn parallel_measure_matches_sequential() {
    use super::{brotli_bytes, measure_brotli_parallel};
    let payloads: Vec<(String, Vec<u8>)> = (0..12)
        .map(|i| {
            let text = format!(
                "route-{i}: {}",
                "exact3 static web payload ".repeat(100 + i * 73)
            );
            (format!("rev-{i:02}"), text.into_bytes())
        })
        .collect();
    let seq: std::collections::BTreeMap<String, usize> = payloads
        .iter()
        .map(|(rev, bytes)| (rev.clone(), brotli_bytes(bytes).unwrap()))
        .collect();
    let (par, total) = measure_brotli_parallel(
        payloads
            .iter()
            .map(|(rev, bytes)| (rev.clone(), bytes.as_slice()))
            .collect(),
    )
    .unwrap();
    assert_eq!(
        par, seq,
        "parallel Brotli-11 must match sequential byte-for-byte"
    );
    assert_eq!(total, payloads.iter().map(|(_, b)| b.len()).sum::<usize>());
}

#[test]
fn hello_and_notes_build_without_a_runtime_on_path() {
    const CHILD: &str = "EXACT_BROTLI_NO_RUNTIME_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let empty = tempfile::tempdir().unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "output::tests::hello_and_notes_build_without_a_runtime_on_path",
                "--nocapture",
            ])
            .env("PATH", empty.path())
            .env(CHILD, "1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    assert_eq!(
        std::process::Command::new("bun")
            .status()
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::NotFound
    );
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    for app in ["hello", "notes"] {
        let temp = tempfile::tempdir().unwrap();
        let source = root.join("apps").join(app);
        let result = crate::build(&crate::tests::options(&source, &temp.path().join("site")));
        assert_eq!(result.exit_code, 0, "{app}: {:?}", result.findings);
        let files = result.result["files"].as_array().unwrap();
        // Notes publishes three documents, its route table and four shared modules.
        assert_eq!(files.len(), if app == "hello" { 2 } else { 8 });
        for file in files {
            assert!(file["brotli"].as_u64().unwrap() > 0, "{app}: {file}");
        }
    }
}

#[test]
fn an_action_beyond_the_small_script_brings_the_script_with_turns() {
    let scale = "action pick(n: number, by: number):\n    count = n * by";
    let sheet = "if false:\n        column id=\"sheet\" height=width:\n          \
                 column heightDragFor=\"sheet\" heightrelease=pick\n      \
                 button `${count}` press=pick(2, 3)";
    for (column, action, button, turns) in [
        (
            "column width=width",
            "action pick(n: number):\n    count = n",
            "button `${count}` press=pick(2)",
            false,
        ),
        (
            "column width=width",
            scale,
            "button `${count}` press=pick(2, 3)",
            true,
        ),
        // The page leaves out this sheet, so its drag does not bring the script.
        ("column", scale, sheet, true),
        (
            "column width=width",
            "action pick:\n    if count < 2:\n      count = count + 1",
            "button `${count}` press=pick",
            true,
        ),
        // The page leaves out this arm, and the action with it.
        (
            "column width=width",
            scale,
            "if false:\n        button `${count}` press=pick(2, 3)",
            false,
        ),
        (
            "column",
            scale,
            "if false:\n        button `${count}` press=pick(2, 3)",
            false,
        ),
    ] {
        let (_dir, mut request) = crate::regressions_tests::fixture(&format!(
            r#"component App:
  state count = 0
  state width = 100
  {action}
  view:
    {column}:
      text "Count"
      {button}
"#
        ));
        request.development = false;
        let site = crate::prepare(&request).unwrap();
        let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
        assert_eq!(html.contains("function turn("), turns, "{button}");
    }
}

#[test]
fn a_change_to_a_record_or_an_option_or_an_event_record_alone_brings_the_script_with_turns() {
    for app in [
        r#"type Book = { rating: number }
component App:
  state book = Book(rating=1)
  action rate:
    book = book with { rating: 5 }
  view:
    button `${book.rating}` press=rate
"#,
        r#"component App:
  state x = 0
  action open(event: PointerEvent):
    x = event.offsetX
  view:
    column contextmenu=open:
      text x
"#,
        r#"component App:
  state note: string? = none
  action mark:
    note = some("ready")
  view:
    button "Mark" press=mark
"#,
    ] {
        let (_dir, mut request) = crate::regressions_tests::fixture(app);
        request.development = false;
        let site = crate::prepare(&request).unwrap();
        let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
        assert!(html.contains("function turn("), "{app}");
    }
}

#[test]
fn a_page_adopts_the_rows_of_a_fixed_list() {
    let rows = "for row in [1, 2] key=row:\n        input aria-label=`Note ${row}`";
    let feed = "source read(kind: string) -> number[]:\n  url \"https://rows.example/{kind}\"\n\n";
    let read = "\n  resource feed = read(\"a\") as shape number[] else empty()";
    let late = format!("{rows}\n      if picked > 0:\n        text `${{feed.length}}`");
    let image =
        format!("{rows}\n      image \"https://rows.example/a.png\" alt=\"\" load=pick(1, 1)");
    let failed = image.replace("load=pick(1, 1)", "error=fail");
    let outside =
        "for row in [1, 2] key=row:\n        text `${row}`\n      input aria-label=\"Note\"";
    let never = "if false:\n        for row in [1, 2] key=row:\n          text `${row}`";
    for (name, source, state, part, adopts) in [
        ("rows", "", "", rows, true),
        ("restored state", "", " persist", rows, false),
        ("a resource", feed, read, late.as_str(), false),
        ("a load", "", "", image.as_str(), true),
        ("an error", "", "", failed.as_str(), true),
        ("a field outside the rows", "", "", outside, true),
        ("rows that are never drawn", "", "", never, false),
        ("no rows", "", "", "input aria-label=\"Note\"", false),
    ] {
        let (_dir, mut request) = crate::regressions_tests::fixture(&format!(
            r#"{source}component App:
  state picked = 0{state}
  action pick(row: number, by: number):
    picked = row * by
  action fail(message: string):
    picked = 0
  view:
    column:
      button "Pick" press=pick(2, 3) -exact-press-haptic="selection"
      {part}
      text `${{picked}}`
"#
        ));
        request.development = false;
        let site = crate::prepare(&request).unwrap();
        let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
        assert!(html.contains("adopt(r,view());"), "{name}");
        let waits = "if(r._log?.length)adopt(r,view());";
        assert_eq!(!html.contains(waits), adopts, "{name}");
        // The haptic's script stands among the elements that adoption counts.
        let leaves = html.contains("document.currentScript.remove();</script>");
        assert_eq!(leaves, adopts, "{name}");
        if name == "rows" {
            let built = crate::build_embed(&request, &Default::default());
            assert_eq!(built.exit_code, 0, "{:?}", built.findings);
            let module = std::fs::read_to_string(request.out.join("index.js")).unwrap();
            assert!(module.contains(waits), "an embed");
        }
    }
}

#[test]
fn an_anchor_script_leaves_the_boxes_that_a_restored_page_adopts() {
    let (_dir, mut request) = crate::regressions_tests::fixture(
        r#"component App:
  state picked = 0 persist
  action pick:
    picked = picked + 1
  view:
    column:
      button "Pick" press=pick
      text `${picked}`
      for row in [1, 2] key=row:
        input aria-label=`Note ${row}`
      row anchor-name="--field":
        button "Choose" popovertarget="panel"
      column id="panel" popover="auto" position-anchor="--field":
        text "Shown"
"#,
    );
    request.development = false;
    let site = crate::prepare(&request).unwrap();
    let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
    // A press before activation makes the page adopt its boxes by their places.
    assert!(html.contains("if(r._log?.length)adopt(r,view());"));
    let (script, _) = html
        .split_once("setProperty('position-anchor'")
        .unwrap()
        .1
        .split_once("</script>")
        .unwrap();
    assert!(script.ends_with("document.currentScript.remove();"));
}

#[test]
fn a_tab_script_leaves_the_boxes_that_a_split_page_adopts() {
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/navigation-forms");
    let source = std::fs::read_to_string(app.join("app.contract")).unwrap();
    let (_dir, mut request) = crate::regressions_tests::fixture(&source);
    request.development = false;
    let site = crate::prepare(&request).unwrap();
    let html = std::str::from_utf8(&site.files["settings/index.html"]).unwrap();
    let (_, imports) = html.split_once("import(\"regions/").unwrap();
    let (_, tabs) = imports.split_once("[role=tab]").unwrap();
    let (script, _) = tabs.split_once("</script>").unwrap();
    assert!(script.ends_with("document.currentScript.remove();"));
}

fn check_development_documents_share_scripts(field: bool) {
    let mut source = String::from(
        "routes nav:\n  tab home \"/\" render=build\n  about \"/about\" render=build\n  notfound render=build\n\
         component App:\n",
    );
    if field {
        source.push_str("  state draft = \"\"\n  action write(next: string):\n    draft = next\n");
    }
    source.push_str("  view:\n    column:\n      text top(nav).url\n");
    if field {
        source.push_str(
            "      textarea aria-label=\"Draft\" markup=\"markdown\" value=draft input=write\n",
        );
    }
    let (_temp, small) = crate::regressions_tests::fixture(&source);
    let inline = crate::prepare(&small).unwrap();
    for file in ["index.html", "about/index.html", "404.html"] {
        let html = std::str::from_utf8(&inline.files[file]).unwrap();
        // The script of a Markdown field is always long enough to share.
        assert_eq!(html.contains("r.sessionHost="), !field);
        assert_eq!(html.contains(r#"src="/regions/"#), field);
    }

    source.push_str(&"      text \"Row\"\n".repeat(1024));
    let (_temp, request) = crate::regressions_tests::fixture(&source);
    let mut census = crate::census::Census::default();
    let site = crate::prepare_recorded(&request, &mut census).unwrap();
    let copies = |bytes: &[u8]| {
        std::str::from_utf8(bytes)
            .unwrap()
            .matches(r#""origins":"#)
            .count()
    };
    let rows = census.sites.len();
    assert_eq!(rows, 1026 + usize::from(field));
    assert_eq!(site.files.values().map(|b| copies(b)).sum::<usize>(), rows);
    let (path, script) = site.files.iter().find(|(_, b)| copies(b) == rows).unwrap();
    assert_eq!(
        path,
        &format!("regions/{}.js", crate::chunk_api::digest(script))
    );
    let documents = ["index.html", "about/index.html", "404.html"];
    let retained: usize = documents.iter().map(|file| site.files[*file].len()).sum();
    assert!(retained < 256 * 1024, "{retained} bytes of HTML");
    let mut scripts = site.files.iter().filter(|(_, bytes)| {
        std::str::from_utf8(bytes)
            .unwrap()
            .contains("let hostSites=")
    });
    let (activation, body) = scripts.next().unwrap();
    assert!(scripts.next().is_none());
    assert_eq!(
        activation,
        &format!("regions/{}.js", crate::chunk_api::digest(body))
    );
    for file in documents {
        let html = std::str::from_utf8(&site.files[file]).unwrap();
        let (_, after) = html.split_once(&format!(r#"src="/{path}""#)).unwrap();
        let sri = crate::regions::sri_of(activation);
        let (_, recovery) = after
            .split_once(&format!(r#"src="/{activation}" integrity="{sri}""#))
            .unwrap();
        assert!(recovery.contains("<script data-exact-retry src="));
    }
}

#[test]
fn development_documents_share_the_inspector_and_activation() {
    check_development_documents_share_scripts(false);
}

#[test]
fn development_documents_with_a_markdown_field_share_the_inspector_and_activation() {
    check_development_documents_share_scripts(true);
}

#[test]
fn constant_launch_shares_its_activation_and_keeps_the_request_marker() {
    let (_temp, request) = crate::regressions_tests::fixture(include_str!(
        "../../apps/web-fixture/turn-shop/app.contract"
    ));
    let entries: Vec<_> = (1..=8).map(|id| format!("/products/{id}")).collect();
    let manifest = serde_json::json!({
        "app": {"id": "dev.exact.shop", "name": "Shop"},
        "web_entries": entries,
    });
    std::fs::write(request.app.join("app.json"), manifest.to_string()).unwrap();
    let site = crate::prepare(&request).unwrap();
    let routes: Vec<serde_json::Value> =
        serde_json::from_slice(&site.files["routes.json"]).unwrap();
    let mut scripts = std::collections::BTreeSet::new();
    for entry in entries {
        let row = routes.iter().find(|row| row["url"] == entry).unwrap();
        let html = std::str::from_utf8(&site.files[row["document"].as_str().unwrap()]).unwrap();
        let (_, tag) = html
            .split_once("<script data-exact-route-requests")
            .unwrap();
        let path = tag
            .strip_prefix(" src=\"/")
            .expect("shared launch")
            .split_once('"')
            .unwrap()
            .0;
        scripts.insert(path);
    }
    assert_eq!(scripts.len(), 1);
    let body = std::str::from_utf8(&site.files[*scripts.first().unwrap()]).unwrap();
    assert!(body.contains("r.sessionHost="));
    assert!(body.contains("exactLaunchScript=document.currentScript"));
}

#[test]
fn markdown_publication_selects_marker_styles_once_per_document() {
    let publish = |text: &str| {
        crate::expr_tests::build(&format!(
            "component App:\n  view:\n    text {text:?} markup=\"markdown\""
        ))
        .unwrap()
    };
    assert!(!publish("## Title").contains("::marker"));
    let ordinary = publish("- one\n- two\n\n1. three\n2. four");
    assert_eq!(ordinary.matches("::marker").count(), 1);
    assert!(!ordinary.contains("<li style="));
    assert!(!ordinary.contains("<li value="));
    assert!(!ordinary.contains("<script"));
    let quoted = publish("> - one\n> - two");
    assert!(quoted.contains("list-style-position:inside"));
    assert!(!quoted.contains("color-mix("));
}

/// The page can hold both branches of a pointer condition and hide the boxes of one. A component or
/// a fill at the top of a branch has no box to hide and would show in both.
#[test]
fn a_pointer_condition_draws_a_component_in_its_own_branch_only() {
    for (branch, held, drawn) in [
        ("text \"Tap\"", true, 2),
        ("column:\n          Dot()", true, 3),
        ("column:\n          if true:\n            Dot()", true, 3),
        ("Dot()", false, 2),
    ] {
        let page = crate::expr_tests::build(&format!(
            r#"type Device = {{ pointer: string }}
component App:
  resource device = exactViewport() as shape Device
  view:
    column:
      Dot()
      Dot()
      if device.pointer == "coarse":
        {branch}
      else:
        text "Click"
component Dot:
  view:
    text "dot"
"#
        ))
        .unwrap();
        assert_eq!(page.contains("@media (pointer: coarse)"), held, "{branch}");
        assert_eq!(page.matches(">dot<").count(), drawn, "{branch}");
    }
    let page = crate::expr_tests::build(
        r#"type Device = { pointer: string }
component App:
  view:
    column:
      Touch():
        text "first"
      Touch():
        text "second"
component Touch:
  slot
  resource device = exactViewport() as shape Device
  view:
    column:
      if device.pointer == "coarse":
        children
      else:
        text "Click"
"#,
    )
    .unwrap();
    assert!(!page.contains(">first<") && !page.contains(">second<"));
}

#[test]
fn server_driven_documents_do_not_copy_the_hoisted_background() {
    let html = crate::expr_tests::build(
        r##"component App:
  state on = false
  action flip:
    on = !on
  view:
    column background-color=(on ? "#102a43" : "#f0b429"):
      button "Flip" press=flip
      remote-surface:
        text "Waiting"
"##,
    )
    .unwrap();
    assert!(html.contains("x3s-0"));
    assert!(!html.contains("body{background-color:"));
    assert!(!html.contains("new MutationObserver("));
}

#[test]
fn markdown_selects_only_the_requested_block_controls() {
    use base64::Engine;
    let publish = |action: &str, markup: &str| {
        crate::expr_tests::build(&format!(
            r#"component App:
  state body = "moveBlockUp"
  action apply:
    {action}
  view:
    column:
      textarea {markup} aria-label="Draft" id="draft" bind=body
      button "Format" press=apply
"#
        ))
    };
    let markup = r#"markup="markdown""#;
    let ordinary = publish(r#"format("draft", "quote")"#, markup).unwrap();
    let down = r#"format("draft", "moveBlockDown")"#;
    let moves = publish(down, markup).unwrap();
    let both = publish(
        &format!("{down}\n    setRangeText(\"draft\", \"x\")"),
        markup,
    )
    .unwrap();
    assert!(both.contains("move_block") && both.contains("fieldCommand"));
    for result in [
        publish(r#"format("draft", "moveBlockUp", "extra")"#, markup),
        publish(r#"format("draft", "moveBlockUp")"#, ""),
    ] {
        assert!(result.is_err_and(
            |error| error.contains(r#"Use format(id, "moveBlockUp") with a Markdown textarea"#)
        ));
    }
    let editor = base64::engine::general_purpose::STANDARD.encode(exact_web_readers::editor());
    assert!(ordinary.contains(&editor));
    assert!(!ordinary.contains("move_block"));
    assert!(ordinary.contains("fieldCommand"));
    assert!(!moves.contains(&editor));
    assert!(moves.contains("move_block"));
    assert!(!moves.contains("fieldCommand"));
    let handles = |option: &str| publish(down, &format!("{markup} -exact-block-handles={option}"));
    assert_eq!(moves, handles("false").unwrap());
    assert!(!moves.contains("Move block up"));
    assert!(handles("true").unwrap().contains("Move block up"));
    for result in [handles("body"), publish(down, "-exact-block-handles=true")] {
        assert!(result.is_err_and(|e| e.contains("-exact-block-handles=true")));
    }
}

#[test]
fn an_embed_carries_the_state_that_its_visits_keep() {
    let (_dir, mut request) = crate::regressions_tests::fixture(
        r#"routes nav
  home "/" Page
  far "/far" Page
  notfound Page
component App
  provide
    open = open
  action open
    nav = push(nav, path("far"))
  view
    column
      outlet
component Page
  inject
    open: action
  state count = 0
  action add
    count = count + 1
  view
    column
      button "Open" press=open
      button count.toString() press=add
"#,
    );
    for development in [false, true] {
        request.development = development;
        request.out = request.out.with_file_name(format!("site-{development}"));
        let built = crate::build_embed(&request, &Default::default());
        assert_eq!(built.exit_code, 0, "{:?}", built.findings);
        let js = std::fs::read_to_string(request.out.join("index.js")).unwrap();
        assert!(js.contains("keptVersion===version"), "{development}");
        assert!(js.contains("let keptVersion=0"), "{development}");
    }
}

/// A visit keeps one value for each of its states. A component in a slot that shows more
/// than once has a state for each place.
#[test]
fn a_visit_keeps_the_state_of_a_slot_that_shows_once() {
    let app = r#"routes nav
  home "/" Home
    render=build
  far "/far" Far
    render=build
  notfound Miss
    render=build
component App
  action open
    nav = push(nav, path("far"))
  action leave
    nav = back(nav)
  view
    column
      button "Open" press=open
      button "Leave" press=leave
      outlet
component Frame
  slot
  view
    column
      CHILDREN
component Counter
  state count = 0
  action add
    count = count + 1
  view
    button count.toString() press=add
component Home
  view
    column
      Frame()
        Counter()
component Far
  view
    column
      Frame()
        Counter()
component Miss
  view
    text "Miss"
"#;
    for (children, kept) in [
        ("children", true),
        ("row\n        children", true),
        ("for n in [\"a\", \"b\"] key=n\n        children", false),
        ("children\n      children", false),
    ] {
        let source = app.replace("CHILDREN", children);
        let (_temp, mut request) = crate::regressions_tests::fixture(&source);
        request.development = false;
        let site = crate::prepare(&request).unwrap();
        let page = std::str::from_utf8(&site.files["index.html"]).unwrap();
        assert_eq!(page.contains("function keptValue("), kept, "{children}");
    }
}

#[test]
fn a_match_that_joins_string_cases_publishes() {
    let html = crate::expr_tests::build(
        r#"component App:
  state kind: enum<"new", "top", "old"> = "top"
  action next:
    kind = "old"
  view:
    column:
      button "Next" press=next
      text(match kind { case "new" | "top" => "First", case "old" => "Last" })
      match kind:
        "new" | "top":
          text "Shown"
        "old":
          text "Hidden"
"#,
    )
    .unwrap();
    assert!(html.contains(">First</") && html.contains(">Shown</"));
}

#[test]
fn each_string_of_a_match_case_takes_one_test() {
    for (case, tests) in [
        (r#""new""#, 1),
        (r#""new" | "top""#, 2),
        (r#""new" | "top" | "old""#, 3),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state kind = "top"
  action next:
    kind = "old"
  view:
    column:
      button "Next" press=next
      text(match kind {{ case {case} => "First", case _ => "Last" }})
"#
        ))
        .unwrap();
        let plan = crate::plan::Plan::new(&plan);
        let code = plan.bindings.iter().map(|row| row.expr).collect();
        let jumps = crate::active::walk(&plan, code)
            .iter()
            .filter(|step| step.op == exact_plan::Opcode::JumpIfFalse)
            .count();
        assert_eq!(jumps, tests, "{case}");
    }
}

#[test]
fn the_accent_is_written_where_the_app_or_its_design_sets_one() {
    let (_temp, mut request) = crate::regressions_tests::fixture(
        "component App\n  state on = true\n  action flip\n    on = !on\n  view\n    column accent-color=\"#224466\" color-scheme=\"dark\"\n      button press=flip\n        text on ? \"On\" : \"Off\" background-color=\"AccentColor\"\n",
    );
    let page = |request: &crate::Build| {
        let site = crate::prepare(request).unwrap();
        String::from_utf8(site.files["index.html"].clone()).unwrap()
    };
    // Without a design, text and fills in the role take the accent around them. An app that does not
    // use both has no use for the variable.
    let local = "accent-color:#224466ff;--exact-accent:#224466ff;";
    assert!(page(&request).contains(local));
    // A link keeps the accent of the page.
    let link = ":root{--exact-linktext:var(--exact-accent, light-dark(#0b66d6ff, #68a5feff))}";
    assert!(page(&request).contains(link));
    let source = request.app.join("app.contract");
    let both = std::fs::read_to_string(&source).unwrap();
    for (used, other) in [("AccentColor", "Canvas"), (" accent-color=\"#224466\"", "")] {
        assert!(both.contains(used));
        std::fs::write(&source, both.replace(used, other)).unwrap();
        let html = page(&request);
        assert!(!html.contains("--exact-accent:"), "{used}");
        assert!(!html.contains("--exact-linktext:"), "{used}");
    }
    std::fs::write(&source, both).unwrap();
    std::fs::write(
        request.app.join("app.forma"),
        "forma plain\ntheme\n  AccentColor = light-dark(#654321, #cba987)\n",
    )
    .unwrap();
    let html = page(&request);
    for rule in [
        ":root{--exact-accent:light-dark(#654321ff, #cba987ff);--exact-linktext:var(--exact-accent);",
        "html,body{accent-color:var(--exact-accent)}",
        "html{color-scheme:light dark}",
        local,
    ] {
        assert!(html.contains(rule), "{rule}\n{html}");
    }
    assert!(
        !html.contains("accent-color:var(--exact-accent,auto);"),
        "{html}"
    );
    // A live fragment keeps its sheet, which no development edit can replace.
    request.fragment = Some("host".into());
    let html = page(&request);
    for part in [
        "<style data-exact-sheet>@scope{",
        ":scope{accent-color:var(--exact-accent)}",
        "if(node!==sheet)",
    ] {
        assert!(html.contains(part), "{part}\n{html}");
    }
    let fragment = crate::tokens::Design::read_fragment(&request.app, "host").unwrap();
    let refusal = fragment.prepare_token_edit("AccentColor", "#006400");
    assert!(refusal.err().unwrap().contains("a fragment's accent"));
    let design = crate::tokens::Design::read(&request.app).unwrap();
    let edit = design.prepare_token_edit("AccentColor", "#006400").unwrap();
    let sheet = edit.table["edit_css"].as_str().unwrap();
    assert!(sheet.contains(":root{--exact-accent:#006400ff;"), "{sheet}");
}

pub(crate) const COMPARED: &str = r#"component App:
  state picked = 1
  state same = [picked] == [1]
  state seen = false
  action run:
    picked = 5
    seen = true
  view:
    column:
      button "Run" press=run testId="run"
      text same.toString() testId="same"
      text picked.toString() testId="picked"
      if seen:
        text "Seen" testId="seen"
"#;

#[test]
fn a_comparison_at_the_start_of_a_page_finds_its_helper() {
    let later = COMPARED
        .replace("same = [picked] == [1]", "same = true")
        .replace(
            "picked = 5\n    seen = true",
            "seen = [picked] == [1]\n    picked = 5",
        );
    let guarded = r#"routes nav:
  home "/"
  private "/private":
    when [draft] == [saved] else redirect home
  notfound render=build
component App:
  state draft = 1
  state saved = 1
  action edit:
    draft = 2
  view:
    column:
      for tab in nav.tabs key=tab.name:
        for entry in tab.stack key=entry.id:
          column navigationKey=`${entry.id}`:
            button "Edit" press=edit
"#;
    let opening = crate::routes::requests::guard_opening(false, false, false);
    for (app, first, early) in [
        (COMPARED, "let s0=", true),
        (&later, "let s0=", false),
        (guarded, opening.as_str(), true),
    ] {
        for development in [false, true] {
            let (_dir, mut request) = crate::regressions_tests::fixture(app);
            request.development = development;
            let site = crate::prepare(&request).unwrap();
            let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
            assert_eq!(html.matches("const equal=").count(), 1);
            let helper = html.find("const equal=").unwrap();
            assert_eq!(helper < html.find(first).unwrap(), early, "{app}");
        }
    }
}

#[test]
fn a_guarded_page_that_cannot_change_still_asks_its_guard() {
    const APP: &str = r#"routes nav:
  home "/" render=request
  private "/private" render=request
    when "no" == "yes" else redirect home
component App:
  view:
    column:
      h1 top(nav).name
"#;
    let (_dir, request) = crate::regressions_tests::fixture(APP);
    let site = crate::prepare(&request).unwrap();
    let page = std::str::from_utf8(&site.files["private/index.html"]).unwrap();
    assert!(page.contains(&crate::routes::requests::guard_opening(false, false, false)));
}

#[test]
fn markdown_documents_above_a_page_with_an_open_guard_are_published_settled() {
    const APP: &str = r#"routes nav:
  home "/" render=client
    when fragment(top(nav)) == "" else redirect login
  article "/a/:slug" render=build pages=["first", "second"]
  login "/login" render=client
component App:
  view:
    column:
      if top(nav).name == "home":
        h1 "home"
      elif top(nav).name == "article":
        text(top(nav).params.slug, markup="markdown")
      else:
        h1 "login"
"#;
    let (_dir, mut request) = crate::regressions_tests::fixture(APP);
    request.development = false;
    let site = crate::prepare(&request).unwrap();
    for slug in ["first", "second"] {
        let article = &site.files[&format!("a/{slug}/index.html")];
        let article = std::str::from_utf8(article).unwrap();
        let end = format!("<span>{slug}</span></div></div></body></html>");
        assert!(article.ends_with(&end), "{article}");
    }
}

#[test]
fn two_apps_on_one_origin_keep_their_own_scripts() {
    let temp = tempfile::tempdir().unwrap();
    let [first, second] = ["first", "second"].map(|name| {
        let app = temp.path().join(name);
        std::fs::create_dir_all(app.join("modules/web")).unwrap();
        let write = |file: &str, text: &str| std::fs::write(app.join(file), text).unwrap();
        let id = format!("dev.exact.{name}");
        let manifest = serde_json::json!({"app": {"id": id, "name": name}, "modules": ["map-view"]});
        write("app.json", &manifest.to_string());
        write("modules/web/index.js", "export * from './helper.js';\n");
        write("modules/web/helper.js", &format!("export const roster = '{name}';\n"));
        write("modules/web/map.svg", "<svg xmlns=\"http://www.w3.org/2000/svg\"/>");
        write(
            "app.contract",
            "component App:\n  view:\n    column:\n      map-view testId=\"map\"\n      image \"/exact-app-modules/map.svg\" alt=\"Map\"\n",
        );
        let out = temp.path().join(format!("{name}-site"));
        let html = crate::tests::publish(&app, &out);
        let entry = crate::tests::addressed(&out, "exact-app-modules/*/index.js").unwrap();
        let directory = entry.parent().unwrap().strip_prefix(&out).unwrap();
        assert!(html.contains(&format!("import(\"./{}/index.js\")", directory.display())));
        assert!(out.join(directory).join("helper.js").is_file());
        assert!(out.join("exact-app-modules/map.svg").is_file());
        directory.to_owned()
    });
    // The entries are alike. The scripts that they load are not.
    assert_ne!(first, second);
}

#[test]
fn scripts_that_import_one_another_move_together() {
    let mut modules = crate::modules::Modules::default();
    let local = format!("exact-pkg/local/clock/{}.mjs", "a".repeat(64));
    for (name, path) in [
        ("notes", "exact-pkg/notes.mjs"),
        ("cache", "exact-pkg/cache.mjs"),
        ("push", "exact-pkg/notifications/push.mjs"),
        ("clock", &local),
        ("app", "exact-app-modules/index.mjs"),
    ] {
        modules.loaders.insert(name.into(), path.into());
    }
    let kept = [
        crate::modules::PUSH_WORKER,
        &local,
        "exact-app-modules/img/Map.SVG",
        "assets/a.mjs",
    ];
    let mut assets: std::collections::BTreeMap<String, Vec<u8>> = modules
        .loaders
        .values()
        .map(String::as_str)
        .chain(kept)
        .chain(["exact-app-modules/work.mjs"])
        .map(|path| (path.to_owned(), path.into()))
        .collect();
    modules.address(&mut assets);
    for (name, path) in &modules.loaders {
        assert!(assets.contains_key(path), "{name}: {path}");
    }
    let beside = |name: &str, file: &str| {
        let (directory, _) = modules.loaders[name].rsplit_once('/').unwrap();
        assets.contains_key(&format!("{directory}/{file}"))
    };
    assert!(beside("notes", "cache.mjs") && !beside("notes", "push.mjs"));
    assert!(beside("app", "work.mjs") && beside("app", "img/Map.SVG"));
    assert_eq!(modules.loaders["clock"], local);
    for path in kept {
        assert!(assets.contains_key(path), "{path}");
    }
}

#[test]
fn capture_redirect_uses_the_canonical_positions() {
    let source = r#"routes nav:
  home "/" render=build
  photo "/:dir/green.64abf93fb4c1.png" render=request
  redirect "/old/../:dir/%72ed.png" -> photo
  notfound render=build
component App:
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=top(nav).id.toString() navigate=follow:
      text "Ready"
"#;
    let (_dir, mut request) = crate::regressions_tests::fixture(source);
    request.development = false;
    let built = crate::build_unmeasured(&request);
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    std::fs::write(
        request.out.with_extension("json"),
        serde_json::to_vec(&built).unwrap(),
    )
    .unwrap();
    let run = crate::tests::bun::run(&format!(
        r#"import {{staticPublication}} from './serve/static-publication.mjs';
const serve = staticPublication({});
const result = await serve('/assets/red.png?v=1');
if (result.redirect !== '/assets/green.64abf93fb4c1.png?v=1') throw Error(JSON.stringify(result));"#,
        serde_json::json!(request.out)
    ));
    let checked = contract::check_path(&request.app.join("app.contract"));
    assert!(
        checked.ok && run.status.success(),
        "{:?} {}",
        checked.diagnostics,
        String::from_utf8_lossy(&run.stderr)
    );
}

#[test]
fn a_capture_redirect_that_loses_its_capture_is_not_found() {
    let source = r#"routes nav:
  home "/" render=build
  photo "/photos/:dir" render=request
  redirect "/:dir/../fixed/:other" -> photo
  notfound render=build
component App:
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=top(nav).id.toString() navigate=follow:
      text "Ready"
"#;
    let (_dir, mut request) = crate::regressions_tests::fixture(source);
    request.development = false;
    let built = crate::build_unmeasured(&request);
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    std::fs::write(
        request.out.with_extension("json"),
        serde_json::to_vec(&built).unwrap(),
    )
    .unwrap();
    let run = crate::tests::bun::run(&format!(
        r#"import {{staticPublication}} from './serve/static-publication.mjs';
const result = await staticPublication({})('/fixed/cats');
if (JSON.stringify(result) !== '{{"status":404}}') throw Error(JSON.stringify(result));"#,
        serde_json::json!(request.out)
    ));
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
}

#[test]
fn only_an_app_that_hears_a_reminder_publishes_the_code_for_it() {
    let scoped = |text: &str| text.replace("{scope}", "@exact");
    let quiet = r#"use scheduleLocal from "{scope}/notifications"
component App:
  action remind:
    scheduleLocal(id="r", title="Read")
  view:
    column:
      button "Remind" press=remind
"#;
    let hears = r#"use scheduleLocal, notificationshow, NotificationEvent from "{scope}/notifications"
fn wrap(a: string) -> string = a.length > 3 ? `long reminder ${a} here` : `short reminder ${a} there`
component App:
  state heard = ""
  action remind:
    scheduleLocal(id="r", title="Read")
  action arrived(e: NotificationEvent):
    heard = wrap(e.title) + wrap(e.body) + wrap(e.id)
  view:
    column notificationshow=arrived:
      text heard
      button "Remind" press=remind
"#;
    for (source, heard) in [(quiet, false), (hears, true)] {
        let (_dir, mut request) = crate::regressions_tests::fixture(&scoped(source));
        request.development = false;
        let manifest = r#"{"app":{"id":"dev.exact.test","name":"Test"},
            "packages":["{scope}/notifications"],"grants":["notifications.deliver"]}"#;
        std::fs::write(request.app.join("app.json"), scoped(manifest)).unwrap();
        let site = crate::prepare(&request).unwrap();
        let text = |file: &str| {
            let (_, bytes) = site
                .files
                .iter()
                .find(|(name, _)| name.ends_with(file))
                .unwrap();
            String::from_utf8(bytes.to_vec()).unwrap()
        };
        let page = text("index.html");
        assert_eq!(page.matches("long reminder").count(), usize::from(heard));
        assert_eq!(page.matches("notifications.mjs").count(), 1);
        assert_eq!(page.contains("moduleEvents"), heard, "{page}");
        let adapter = text("/notifications.mjs");
        assert_eq!(adapter.contains("onshow"), heard, "{adapter}");
        assert!(!adapter.contains("/*show{*/"), "{adapter}");
    }
}

#[test]
fn a_reminder_can_start_the_only_turn_on_the_page() {
    let source = r#"use notificationshow from "{scope}/notifications"
component App:
  state heard = "waiting"
  action arrived:
    heard = "shown"
  view:
    column notificationshow=arrived:
      text heard
"#;
    let resource = source
        .replace(
            "component App:",
            r#"source read(kind: string) -> number[]:
  url "https://rows.example/{kind}"
component App:
  resource feed = read("a") as shape number[] else empty()"#,
        )
        .replace("text heard", "text heard\n      text `${feed.length}`");
    let clock = source.replace(r#""shown""#, r#"`${performanceNow()}`"#);
    for (app, development) in [
        (source, false),
        (source, true),
        (&resource, false),
        (&clock, false),
        (&clock, true),
    ] {
        let scoped = |text: &str| text.replace("{scope}", "@exact");
        let (_dir, mut request) = crate::regressions_tests::fixture(&scoped(app));
        request.development = development;
        let manifest = r#"{"app":{"id":"dev.exact.test","name":"Test"},
            "packages":["{scope}/notifications"],"grants":["notifications.deliver"]}"#;
        std::fs::write(request.app.join("app.json"), scoped(manifest)).unwrap();
        let site = crate::prepare(&request).unwrap();
        let page = std::str::from_utf8(&site.files["index.html"]).unwrap();
        assert_eq!(page.matches("notifications.mjs").count(), 1);
        let (_, event) = page
            .split_once("notifications.notificationshow")
            .expect("the package event");
        let (handler, _) = event.split_once("};").expect("the handler body");
        assert!(
            handler.contains("turn(") && handler.contains("write("),
            "{handler}"
        );
        assert_eq!(
            handler.contains("actionElapsed()"),
            app == clock,
            "{handler}"
        );
    }
}
