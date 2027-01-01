//! Compile the same examples as the guide tests through each named target's
//! presenter or web publisher. A syntax check alone accepts a sequence clock.
use super::examples::{self, Block};
use super::{finding, run, Scratch};
use std::fs;
use std::path::Path;

#[test]
fn recipe_targets() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../contract/reference/docs/recipes");
    let mut docs: Vec<_> = fs::read_dir(root)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    docs.sort();
    let mut failures = Vec::new();
    let mut checked = 0;
    for doc in docs
        .iter()
        .filter(|p| p.extension().is_some_and(|ext| ext == "md"))
    {
        checked += check_recipe(&examples::read(doc, doc), &mut failures);
    }
    assert!(checked > 0);
    assert!(
        failures.is_empty(),
        "{} of {checked} target checks failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn indented_apps_use_named_targets_or_all_three_beta_targets() {
    for info in ["contract", "contract Drums", "contract sequencer.contract"] {
        let doc = format!(
            r#"  ```{info}
  component App
    state playing = false
    sequence groove when playing
      play([], bpm=120)
    view
      text "Drums"
  ```

1. **Targets** iOS

    ~~~contract
    component App
      view
        text "Title"
    ~~~
"#
        );
        let blocks = examples::parse(&doc, Path::new("sequencer.md"));
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].targets, ["web", "ios", "android"]);
        assert_eq!(blocks[1].targets, ["ios"]);
        contract::compile(&blocks[0].body).unwrap();
        let mut failures = Vec::new();
        assert_eq!(check_recipe(&blocks, &mut failures), 4, "{info}");
        assert_eq!(failures.len(), 3, "{failures:?}");
        for (host, failure) in blocks[0].targets.iter().zip(failures) {
            assert!(
                failure.starts_with(&format!("sequencer.md:1 on {host}:"))
                    && failure.contains("sequence"),
                "{failure}"
            );
        }
    }
}

fn check_recipe(blocks: &[Block], failures: &mut Vec<String>) -> usize {
    let mut checked = 0;
    let parts: Vec<_> = blocks
        .iter()
        .filter_map(|b| Some((b.check.as_deref()?, b.body.as_str())))
        .collect();
    let mut assembled = false;
    for block in blocks {
        if !block.is_app() {
            continue;
        }
        let source = match block.check.as_deref() {
            Some("app") if !assembled => {
                assembled = true;
                let (app, errors) = examples::assemble(&parts);
                assert!(errors.is_empty(), "{}: {errors:?}", block.at());
                app
            }
            Some(_) => continue,
            None => block.body.clone(),
        };
        let dir = recipe_app(blocks, block, &source);
        for host in &block.targets {
            let out = exact_cli::run(
                &["check".into(), host.clone(), "app.contract".into()],
                &dir.0,
            );
            checked += 1;
            if out.exit_code != 0 {
                let messages = out
                    .findings
                    .iter()
                    .map(|d| d.message.as_str())
                    .collect::<Vec<_>>();
                failures.push(format!("{} on {host}: {}", block.at(), messages.join(", ")));
            }
        }
    }
    checked
}

fn recipe_app(blocks: &[Block], block: &Block, source: &str) -> Scratch {
    let dir = Scratch::new(&[("app.contract", source.as_bytes())]);
    let mut manifest = serde_json::json!({"app":{"id":"org.example.recipe", "name":"Recipe"}});
    if block.doc.ends_with("native-module.md") {
        manifest["packages"] = serde_json::json!(["@exact/clipboard"]);
        manifest["grants"] = serde_json::json!(["clipboard.write"]);
    }
    if block.doc.ends_with("sentry.md") {
        // Exercise the recipe against its real module contract without installing the SDKs.
        // The checkout browser test runs the full web provider.
        manifest["packages"] = serde_json::json!(["local/reporter"]);
        let app: String = blocks
            .iter()
            .filter(|b| b.info == "ts app.ts")
            .map(|b| b.body.as_str())
            .collect();
        examples::write(&dir.0, "app.ts", app);
        let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/sentry");
        for file in [
            "report.ts",
            "build-id.ts",
            "modules/reporter/module.contract",
            "modules/reporter/apple/Reporter.swift",
            "modules/reporter/android/Reporter.kt",
        ] {
            examples::write(&dir.0, file, fs::read(sample.join(file)).unwrap());
        }
        examples::write(
            &dir.0,
            "modules/reporter/web/index.mjs",
            "export function implementation() { return { async initialize() {}, async captureException() { return 'test'; } }; }",
        );
    }
    if block.doc.ends_with("combobox.md") {
        manifest["web_mounted_references"] = true.into();
    }
    examples::write_data(&dir.0, blocks);
    block.write_assets(&dir.0, source);
    if block.doc.ends_with("corner-overlay.md") {
        fs::create_dir(dir.0.join("assets")).unwrap();
        fs::write(
            dir.0.join("assets/profile.png"),
            include_bytes!("../../../contract/tests/reference/apps/markdown/assets/monitor.png"),
        )
        .unwrap();
    }
    for b in blocks {
        if b.info == "json app.json" && b.contract.as_deref() == Some(source) {
            manifest = serde_json::from_str(&b.body).unwrap();
        }
        if let Some(shader) = b.info.strip_prefix("wgsl ") {
            examples::write(&dir.0, shader, &b.body);
        }
        if b.language() == "ts" && b.contract.as_deref() == Some(source) {
            fs::write(dir.0.join("app.ts"), &b.body).unwrap();
        }
        if b.info == "json" && block.doc.ends_with("tools.md") {
            manifest["intents"] =
                serde_json::from_str::<serde_json::Value>(&b.body).unwrap()["intents"].take();
        }
    }
    let packages = block.write_modules(&dir.0, blocks, source);
    if !packages.is_empty() {
        manifest["packages"] = packages.into();
    }
    fs::write(dir.0.join("app.json"), manifest.to_string()).unwrap();
    dir
}

/// The first `tag` block after the start of `text`.
fn block(text: &'static str, tag: &str) -> &'static [u8] {
    let (_, code) = text.split_once(&format!("```{tag}\n")).expect(tag);
    code.split_once("\n```").unwrap().0.as_bytes()
}

#[test]
fn translated_text_guide_distinguishes_launch_from_switching() {
    let guide = include_str!("../../../docs/site/pages/contract.md");
    let (_, section) = guide.split_once("### Translated text\n").unwrap();
    let app = Scratch::new(&[
        ("app.json", block(guide, "json app.json")),
        ("app.contract", block(section, "contract")),
        ("strings/en.json", block(section, "json strings/en.json")),
        ("strings/de.json", block(section, "json strings/de.json")),
    ]);
    let check = |host: &str| exact_cli::run(&["check".into(), host.into()], &app.0);
    let hosts = [
        "ios", "android", "macos", "linux", "windows", "web", "--strict",
    ];
    for host in hosts {
        let out = check(host);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
    }

    let switch = block(section, "contract app.contract");
    std::fs::write(app.0.join("app.contract"), switch).unwrap();
    for host in hosts {
        let out = check(host);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
    }
}

#[test]
fn mac_workspace_guide_names_elements_of_its_view() {
    let guide = include_str!("../../../docs/site/pages/platforms/macos.md");
    let (_, section) = guide
        .split_once("## Lay out a window with panes and a table\n")
        .expect("workspace section");
    let app = Scratch::new(&[
        ("app.json", block(section, "json app.json")),
        ("app.contract", block(section, "contract")),
    ]);
    let out = exact_cli::run(&["check".into(), "macos".into()], &app.0);
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
}

#[test]
fn window_width_style_guide_changes_the_card_on_every_host() {
    let guide = include_str!("../../../docs/site/pages/styles.md");
    let (_, section) = guide
        .split_once("### Change a style with the width of the window\n")
        .expect("window width section");
    let widths = [(480, 8), (481, 16), (1023, 16), (1024, 32)]
        .map(|(window, left)| {
            format!("test \"{window}\":\n  size {window}x800\n  expect layout \"milk\" left == {left}\n")
        })
        .join("\n");
    let app = Scratch::new(&[
        (
            "app.json",
            br#"{"name":"Card","app":{"name":"Card","id":"org.example.card"}}"#,
        ),
        ("app.contract", block(section, "contract")),
        ("app.test.contract", widths.as_bytes()),
    ]);
    for args in [
        &["check", "web"][..],
        &["check", "ios"],
        &["check", "android"],
        &["check", "macos"],
        &["check", "linux"],
        &["check", "windows"],
        &["test"],
    ] {
        let out = exact_cli::run(
            &args.iter().map(|a| (*a).into()).collect::<Vec<_>>(),
            &app.0,
        );
        assert_eq!(out.exit_code, 0, "{args:?}: {:?}", out.findings);
    }
}

#[test]
fn a_live_weekday_takes_the_language_of_the_app() {
    let source = |call: &str| {
        format!(
            "component App:\n  state day = \"2026-12-24\"\n  action next:\n    \
             day = calendarAdd(day, 1, \"days\") ?? day\n  view:\n    \
             button press=next aria-label=formatDate(day, 0, \"weekday\"):\n      text {call}\n"
        )
    };
    let app = Scratch::new(&[
        (
            "app.json",
            br#"{"name":"Week","app":{"id":"dev.exact.week","name":"Week"}}"#,
        ),
        ("strings/en.json", b"{}"),
        ("strings/ja.json", b"{}"),
    ]);
    let day = r#"formatDate(day, 0, "weekday-narrow")"#;
    for call in [day, r#"formatDay(0, 0, 0, "day")"#] {
        std::fs::write(app.0.join("app.contract"), source(call)).unwrap();
        for host in ["ios", "macos", "web", "android", "linux", "windows"] {
            let out = exact_cli::run(&["check".into(), host.into()], &app.0);
            assert_eq!(out.exit_code, 0, "{host}, {call}: {:?}", out.findings);
        }
    }
}

#[test]
fn a_total_in_units_follows_the_count_and_the_language_on_every_host() {
    let app = Scratch::new(&[
        (
            "app.json",
            br#"{"name":"Saved","app":{"id":"dev.exact.saved","name":"Saved"}}"#,
        ),
        ("strings/en.json", b"{}"),
        ("strings/fr.json", b"{}"),
        (
            "app.contract",
            br#"component App:
  state sizes = [1500000, 999]
  derive spent = sizes.length * 1830000
  action save:
    sizes = sizes.concat([1228500000])
  action choose(tag: string):
    setLocale(tag)
  view:
    column:
      for size in sizes key=size.toString():
        text formatNumber(size, "file") testId=`size-${size}`
      text formatNumber(sum(sizes), "file") testId="total"
      text formatDuration(spent, "short") aria-label=formatDuration(spent, "long") testId="spent"
      button "Save" press=save testId="save"
      button "French" press=choose("fr") testId="fr"
"#,
        ),
        (
            "app.test.contract",
            "test \"units\":\n  expect text \"size-999\" == \"999 bytes\"\n  \
             expect text \"total\" == \"1.5 MB\"\n  tap \"save\"\n  \
             expect text \"total\" == \"1.23 GB\"\n  \
             expect text \"spent\" == \"1 hr 31 min\"\n  tap \"fr\"\n  \
             expect text \"size-999\" == \"999\u{a0}octets\"\n  \
             expect text \"total\" == \"1,23\u{202f}Go\"\n  \
             expect text \"spent\" == \"1\u{202f}h et 31\u{a0}min\"\n"
                .as_bytes(),
        ),
    ]);
    for host in ["ios", "macos", "web", "android", "linux", "windows"] {
        let out = exact_cli::run(&["check".into(), host.into()], &app.0);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
    }
    let out = exact_cli::run(&["test".into()], &app.0);
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
}

#[test]
fn a_due_time_follows_the_shared_clock_and_the_language_on_every_host() {
    let app = Scratch::new(&[
        (
            "app.json",
            br#"{"name":"Review","app":{"id":"dev.exact.review","name":"Review"}}"#,
        ),
        ("strings/en.json", b"{}"),
        ("strings/ja.json", b"{}"),
        (
            "app.contract",
            br#"component App:
  state now = 1700000000000
  state cards = [1700000300000, 1700086400000]
  action later:
    now = now + 300000
  action choose(tag: string):
    setLocale(tag)
  view:
    column:
      for due in cards key=due.toString():
        text relativeTime(due - now) testId=`due-${due}`
      button "Later" press=later testId="later"
      button "Japanese" press=choose("ja") testId="ja"
      button "English" press=choose("en") testId="en"
"#,
        ),
        (
            "app.test.contract",
            r#"test "due":
  expect text "due-1700000300000" == "in 5 minutes"
  expect text "due-1700086400000" == "in 1 day"
  tap "ja"
  expect text "due-1700000300000" == "5 分後"
  tap "later"
  expect text "due-1700000300000" == "今"
  tap "later"
  expect text "due-1700000300000" == "5 分前"
  tap "en"
  expect text "due-1700000300000" == "5 minutes ago"
"#
            .as_bytes(),
        ),
    ]);
    for host in ["ios", "macos", "web", "android", "linux", "windows"] {
        let out = exact_cli::run(&["check".into(), host.into()], &app.0);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
    }
    let out = exact_cli::run(&["test".into()], &app.0);
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
}

#[test]
fn the_long_live_list_guide_keeps_each_row_once_as_rows_move() {
    let guide = include_str!("../../../docs/site/pages/contract.md");
    let (_, section) = guide
        .split_once("### Keep a long list up to date\n")
        .expect("long live list section");
    let post = |id: u32, at: u32| format!(r#"{{"id":"{id}","at":{at},"text":"{id} at {at}"}}"#);
    let answer = |path: &str, posts: &[(u32, u32)], next: &str| {
        let items: Vec<_> = posts.iter().map(|&(id, at)| post(id, at)).collect();
        format!(
            "  answer fetch \"https://api.example.com/{path}\" with 200 {{\"items\":[{}],\"next\":{next}}}\n",
            items.join(",")
        )
    };
    let begin = answer("newest", &[(4, 4), (3, 3)], "\"3\"")
        + &answer("posts?after=3", &[(2, 2), (1, 1)], "null")
        + "  reload\n  clock settle\n";
    let moves = [
        "test \"moves\":\n".to_owned() + &begin,
        // 3 leaves the first page.
        answer("newest", &[(5, 5), (4, 4)], "\"4\"") + "  clock +1000\n",
        "  expect text \"post-3\" == \"3 at 3\"\n  expect state count == 5\n".into(),
        // 1 moves up from the older page, and 4 leaves.
        answer("newest", &[(1, 6), (5, 5)], "\"5\"") + "  clock +1000\n",
        "  expect text \"post-1\" == \"1 at 6\"\n  expect text \"post-4\" == \"4 at 4\"\n  expect state count == 5\n".into(),
        // 5 is deleted, and 4 comes back.
        answer("newest", &[(1, 6), (4, 4)], "\"4\"") + "  clock +1000\n",
        "  expect tree missing \"post-5\"\n  expect text \"post-4\" == \"4 at 4\"\n".into(),
        "  expect text \"post-3\" == \"3 at 3\"\n  expect state count == 4\n".into(),
        // Nothing of the last first page is left, so the older pages start again.
        answer("posts?after=8", &[(7, 7), (1, 6)], "null"),
        answer("newest", &[(9, 9), (8, 8)], "\"8\"") + "  clock +1000\n  clock +0\n",
        "  expect text \"post-7\" == \"7 at 7\"\n  expect tree missing \"post-3\"\n  expect state count == 4\n".into(),
    ]
    .concat();
    let source = std::str::from_utf8(block(section, "contract")).unwrap();
    let source = source.replace(
        "  derive newer",
        "  derive count = rows.length\n  derive newer",
    );
    let app = Scratch::new(&[
        (
            "app.json",
            br#"{"name":"Posts","app":{"id":"org.example.posts","name":"Posts"}}"#,
        ),
        ("app.contract", source.as_bytes()),
        ("app.test.contract", block(section, "contract-test")),
        ("moves.test.contract", moves.as_bytes()),
    ]);
    for args in [
        &["check", "--strict"][..],
        &["test"],
        &["test", "moves.test.contract"],
    ] {
        let args: Vec<_> = args.iter().map(|a| (*a).into()).collect();
        let out = exact_cli::run(&args, &app.0);
        assert_eq!(out.exit_code, 0, "{args:?}: {:?}", out.findings);
    }
}

#[test]
fn the_guide_reads_an_amount_of_money_as_one_sum_or_refuses_it() {
    let guide = include_str!("../../../docs/site/pages/controls.md");
    let (_, section) = guide
        .split_once("### Read an amount of money\n")
        .expect("money section");
    let app = Scratch::new(&[
        (
            "app.json",
            br#"{"name":"Amount","app":{"name":"Amount","id":"org.example.amount"}}"#,
        ),
        ("app.contract", block(section, "contract")),
        ("app.test.contract", block(section, "contract-test")),
    ]);
    for args in [
        &["check", "--strict"][..],
        &["check", "web", "--strict"],
        &["check", "ios", "--strict"],
        &["check", "android", "--strict"],
        &["test"],
    ] {
        let args: Vec<_> = args.iter().map(|a| (*a).into()).collect();
        let out = exact_cli::run(&args, &app.0);
        assert_eq!(out.exit_code, 0, "{args:?}: {:?}", out.findings);
    }
}

#[test]
fn the_guides_split_a_mail_app_and_answer_the_server_of_an_api() {
    for (guide, heading, hosts) in [
        (
            include_str!("../../../docs/site/pages/navigation.md"),
            "### Three panes that become two, then one\n",
            &["web", "ios", "android", "macos", "linux", "windows"][..],
        ),
        (
            include_str!("../../../docs/site/pages/testing.md"),
            "### Answer the server of an `api`\n",
            &["web"],
        ),
    ] {
        let (_, section) = guide.split_once(heading).expect(heading);
        let app = Scratch::new(&[
            (
                "app.json",
                br#"{"name":"Letters","app":{"name":"Letters","id":"org.example.letters"}}"#,
            ),
            ("app.contract", block(section, "contract")),
            ("app.test.contract", block(section, "contract-test")),
        ]);
        let checks = hosts.iter().map(|host| vec!["check", host, "--strict"]);
        for args in checks.chain([vec!["test"]]) {
            let args: Vec<_> = args.iter().map(|a| (*a).into()).collect();
            let out = exact_cli::run(&args, &app.0);
            assert_eq!(out.exit_code, 0, "{args:?}: {:?}", out.findings);
        }
    }
}

#[test]
fn the_guide_formats_a_markdown_draft_with_a_toolbar() {
    let guide = include_str!("../../../docs/site/pages/controls.md");
    let (_, section) = guide
        .split_once("### Format a Markdown draft with a toolbar\n")
        .expect("toolbar section");
    let app = Scratch::new(&[
        (
            "app.json",
            br#"{"name":"Draft","app":{"name":"Draft","id":"org.example.draft"}}"#,
        ),
        ("app.contract", block(section, "contract")),
    ]);
    for host in ["web", "linux"] {
        let out = exact_cli::run(&["check".into(), host.into(), "--strict".into()], &app.0);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
    }
}

#[test]
fn the_controls_guide_lists_the_set_roles_that_ios_refuses() {
    let guide = include_str!("../../../docs/site/pages/controls.md");
    let (_, table) = guide.split_once("| Roles | Refused on |\n").unwrap();
    let (table, _) = table.split_once("\n\n").unwrap();
    let refused: Vec<_> = table.lines().filter(|row| row.ends_with("iOS |")).collect();
    let app = |item: &str| {
        format!(
            r#"component App:
  state picked = false
  action pick:
    picked = true
  view:
    column role="group" aria-label="Teas":
      {item}
"#
        )
    };
    let button = |role| format!(r#"button "Assam" role="{role}" press=pick"#);
    let row = |role| format!("row role=\"{role}\" press=pick:\n        text \"Assam\"");
    let group = r#"row role="listbox" aria-label="Teas""#.to_owned();
    for (role, listed, items) in [
        ("option", false, vec![button("option"), row("option")]),
        ("treeitem", false, vec![button("treeitem"), row("treeitem")]),
        ("listbox", false, vec![group]),
        ("gridcell", false, vec![button("gridcell")]),
        ("columnheader", true, vec![button("columnheader")]),
        ("rowheader", true, vec![button("rowheader")]),
    ] {
        let named = refused.iter().any(|row| row.contains(&format!("`{role}`")));
        assert_eq!(named, listed, "{role}");
        for item in items {
            let source = app(&item);
            let (out, _) = run("exact check ios", &[("app.contract", source.as_bytes())]);
            let refusal = finding(&out, &format!("host.ios.unpresented-role.{role}"));
            assert_eq!(refusal.is_some(), listed, "{item}: {:?}", out.findings);
            assert_eq!(out.exit_code == 0, !listed, "{item}: {:?}", out.findings);
        }
    }
}

#[test]
fn a_custom_button_can_stack_its_titles_on_every_host() {
    let guide = include_str!("../../../docs/site/pages/styles.md");
    let (_, section) = guide
        .split_once("### Keep a button as wide as its longest title\n")
        .expect("button sizing section");
    let app = Scratch::new(&[
        (
            "app.json",
            br#"{"name":"Player","app":{"name":"Player","id":"org.example.player"}}"#,
        ),
        ("app.contract", block(section, "contract")),
    ]);
    for host in ["web", "ios", "android", "macos", "linux", "windows"] {
        let out = exact_cli::run(&["check".into(), host.into()], &app.0);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
    }
}
