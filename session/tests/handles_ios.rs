//! The real simulator leg of handle opens, including warm stage timings and contention.
mod support;
use exact_session::{
    api::{parse_checkpoint, Answer, Op},
    client::Client,
};
use serde_json::{json, Value};
use std::{
    path::Path,
    time::{Duration, Instant},
};
fn exact(app: &Path, words: &[&str]) -> Value {
    support::exact(app, words).unwrap()
}
fn answer(value: &Value) -> Value {
    let mut result = value["result"].clone();
    let checkpoint = result["checkpoint"].as_str().unwrap();
    let (turns, _) = parse_checkpoint(checkpoint).expect("the open returned a checkpoint");
    result["checkpoint"] = json!(turns);
    json!([
        result,
        value["findings"],
        value["verdict"],
        value["exit_code"]
    ])
}

fn assert_current_checkpoint(app: &Path, opened: &Value) {
    let shown = exact(app, &["show", "ios"]);
    assert_eq!(shown["verdict"], "pass", "{shown}");
    assert_eq!(
        shown["result"]["checkpoint"],
        opened["result"]["checkpoint"]
    );
}

#[test]
#[ignore = "creates and deletes dedicated iOS simulators"]
fn hourly_notes_and_hello_handle_opens() {
    let scratch = support::Scratch::new("ios-handles");
    support::exact_binary();
    for name in ["notes", "hello"] {
        let app = scratch.0.join(name);
        exact_session::copy_app(
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../apps")
                .join(name),
            &app,
        )
        .unwrap();
        assert_eq!(exact(&app, &["open", "/"])["verdict"], "pass");
        let blocking = exact(&app, &["open", "ios", "/"]);
        assert_eq!(blocking["verdict"], "pass", "{blocking}");
        assert_current_checkpoint(&app, &blocking);
        assert_eq!(exact(&app, &["close", "ios"])["verdict"], "pass");
        let dir = exact_session::default_dir(&app).unwrap();
        let client = Client::connect(&dir).unwrap();
        let start = Instant::now();
        let opened = exact(&app, &["open", "ios", "/", "--handle"]);
        let returned = start.elapsed();
        assert!(
            returned < Duration::from_millis(200),
            "{returned:?}: {opened}"
        );
        let handle = opened["result"]["handle"]["handle"].as_str().unwrap();
        let miss = exact(&app, &["wait", handle, "--within", "1"]);
        assert_eq!(miss["findings"][0]["id"], "session.wait-missed", "{miss}");
        let message = miss["findings"][0]["message"].as_str().unwrap();
        assert!(!message.contains("compile"), "{miss}");
        assert!(
            [
                "bundle assembly",
                "simulator lease",
                "simulator create",
                "simulator boot",
                "install",
                "launch"
            ]
            .iter()
            .any(|stage| message.contains(stage)),
            "{miss}"
        );
        let busy = exact(&app, &["show", "ios", "title"]);
        assert!(
            busy["findings"][0]["message"]
                .as_str()
                .unwrap()
                .contains(handle),
            "{busy}"
        );
        let mut stages = std::collections::BTreeMap::new();
        let mut device = None;
        loop {
            let listing = exact(&app, &["handles"]);
            let info = listing["result"]["handles"]
                .as_array()
                .unwrap()
                .iter()
                .find(|i| i["handle"] == handle)
                .unwrap();
            stages.insert(
                info["stage"].as_str().unwrap().to_owned(),
                info["stage_elapsed_ms"].as_u64().unwrap(),
            );
            if let Ok(bytes) = std::fs::read(
                dir.join("ios")
                    .join(dir.file_name().unwrap())
                    .join("lease.json"),
            ) {
                let lease: Value = serde_json::from_slice(&bytes).unwrap();
                if let Some(id) = lease["device"].as_str() {
                    device = Some(id.to_owned());
                }
            }
            if info["state"] != "running" {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(300), "open timeout");
            std::thread::sleep(Duration::from_millis(5));
        }
        let done = exact(&app, &["wait", handle, "--within", "1000"]);
        assert_eq!(answer(&done), answer(&blocking), "{done}");
        assert_current_checkpoint(&app, &done);
        let previous = blocking["result"]["checkpoint"].as_str().unwrap();
        let stale = exact(&app, &["reopen", "ios", previous]);
        assert_eq!(
            stale["findings"][0]["id"], "session.unknown-checkpoint",
            "{stale}"
        );
        assert_current_checkpoint(&app, &done);
        // LLP 1172.025 A7: a booted simulator is leased exclusively across opens.
        // Claim this device, so the pool's other slot and its neighbours are irrelevant.
        let device = device.expect("the owned simulator is recorded");
        let resource = format!("simulator:pool:{device}");
        let registry = exact_session_host::lease::Registry::machine().unwrap();
        let leases = exact(&app, &["leases"]);
        let lease = leases["result"]["leases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["resource"] == resource)
            .expect("the actual device is listed");
        let session = dir.file_name().unwrap().to_str().unwrap();
        assert_eq!(lease["holder"]["session"], session);
        assert_eq!(
            lease["holder"]["app"],
            app.canonicalize().unwrap().display().to_string()
        );
        assert_eq!(lease["alive"], true);
        let contender = exact_session_host::lease::Holder::current("contender", &app).unwrap();
        let refused = registry.claim(&resource, contender, None).err().unwrap();
        assert!(
            refused.contains(session)
                && refused.contains("held by session")
                && refused.contains("until released"),
            "{refused}"
        );
        assert!(!stages.contains_key("compile"), "{stages:?}");
        for stage in [
            "bundle assembly",
            "simulator lease",
            "install",
            "launch",
            "first scene",
        ] {
            assert!(stages.contains_key(stage), "{stages:?}");
        }
        let Answer::Handles(stored) = client.call(Op::Handles).unwrap() else {
            panic!("no handles")
        };
        eprintln!(
            "{name}: handle {} ms; warm stages (ms) {stages:?}; stored {} handles",
            returned.as_millis(),
            stored.len()
        );
        assert_eq!(exact(&app, &["close"])["verdict"], "pass");
        assert!(
            !registry
                .list()
                .unwrap()
                .iter()
                .any(|l| l.resource == resource && l.holder.session == session),
            "close releases this session's device lease"
        );
    }
}

fn presentation_app(root: &Path, name: &str) -> std::path::PathBuf {
    let app = root.join(name);
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../apps")
        .join(name);
    exact_session::copy_app(&fixture, &app).unwrap();
    let path = app.join("app.contract");
    let source = if name == "apple-list" {
        r#"use Badge from "exact:content"
style Vertical:
  flex-direction="column"
component App:
  state flag = false
  state other: string? = none
  action toggle:
    flag = !flag
  view:
    list listStyle="inset-grouped":
      section:
        row testId="meaning":
          text "Meaning"
          text "Cat"
        row testId="wrapped":
          column:
            text "Meaning"
          text "Cat"
        row testId="extra":
          text "Meaning"
          text "Cat"
          text "Dog"
        row testId="swipe" delete=toggle:
          text "Meaning"
          text "Cat"
      section background-color="transparent":
        row testId="cardless":
          text "Meaning"
          text "Cat"
        button testId="button" press=toggle:
          text "Meaning"
          text "Cat"
        link testId="link" href="/":
          text "Meaning"
          text "Cat"
        column testId="column":
          text "Meaning"
          text "Cat"
        label testId="label":
          text "Meaning"
          input type="checkbox" checked=flag
        row testId="vertical" class=Vertical:
          text "Meaning"
          text "Cat"
        row testId="conditional":
          if flag:
            text "Word"
          else:
            text "Meaning"
          match other:
            some(word):
              text word
            none:
              text "Cat"
        row testId="optional":
          text "Meaning"
          if flag:
            text "Cat"
        row testId="library":
          Badge(label="Meaning", tint=none)
          text "Cat"
"#
        .into()
    } else {
        std::fs::read_to_string(&path).unwrap().replacen(
            "header background",
            "header testId=\"title\" background",
            1,
        )
    };
    std::fs::write(path, source).unwrap();
    app
}

#[test]
fn inspect_grouped_layout_before_the_generated_wrapper() {
    let scratch = support::Scratch::new("row-layout");
    let app = presentation_app(&scratch.0, "apple-list");
    let opened = exact(&app, &["open", "/"]);
    let inspect = |id| {
        let read = exact(&app, &["inspect", id]);
        assert_eq!(read["verdict"], "pass", "{read}");
        assert_eq!(read["result"]["checkpoint"], opened["result"]["checkpoint"]);
        read["result"]["presentation"].clone()
    };
    let direct = inspect("meaning");
    let wrapped = inspect("wrapped");
    let extra = inspect("extra");
    for id in ["button", "link", "cardless", "conditional"] {
        assert_eq!(inspect(id)["layout"], "value-row", "{id}");
    }
    for id in ["column", "label", "vertical"] {
        assert_eq!(inspect(id)["layout"], "custom", "{id}");
    }
    let swipe = inspect("swipe");
    let library = inspect("library");
    let optional = inspect("optional");
    assert_eq!(optional["layout"], "value-row");
    assert!(optional["reason"].as_str().unwrap().contains("optional"));
    assert_eq!(swipe["layout"], "custom");
    assert!(swipe["reason"].as_str().unwrap().contains("swipe"));
    assert_eq!(library["layout"], "custom");
    assert_eq!(library["incompatible"]["file"], "exact:content");
    exact(&app, &["close"]);
    assert_eq!(direct["layout"], "value-row", "{direct}");
    assert_eq!(direct["presenter"], "Exact labels");
    assert_eq!(wrapped["layout"], "custom");
    assert_eq!(wrapped["incompatible"]["child"], "column", "{wrapped}");
    assert_eq!(wrapped["incompatible"]["line"], 16);
    assert_eq!(wrapped["incompatible"]["col"], 11);
    assert_eq!(extra["layout"], "custom");
    assert_eq!(extra["incompatible"]["line"], 22, "{extra}");
}

#[test]
fn inspect_header_requires_a_mounted_entry() {
    let scratch = support::Scratch::new("bar-entry");
    let app = presentation_app(&scratch.0, "apple-navigation");
    for key in [None, Some("77"), Some("other")] {
        let header = r#"header testId="title":
        h1 "Home""#;
        let body = match key {
            None => header.to_string(),
            Some(key) => format!(
                "column navigationKey=\"{key}\":\n        {}",
                header.replace('\n', "\n  ")
            ),
        };
        let source = format!(
            r#"routes nav:
  home "/"
component App:
  view:
    main navigationKey="0" navigationBack="back":
      {body}
"#
        );
        std::fs::write(app.join("app.contract"), source).unwrap();
        let opened = exact(&app, &["open", "/"]);
        assert_eq!(opened["verdict"], "pass", "{opened}");
        let read = exact(&app, &["inspect", "title"]);
        exact(&app, &["close"]);
        assert_eq!(read["result"]["presentation"]["layout"], "custom", "{read}");
    }
}

#[test]
fn inspect_header_follows_the_mounted_route() {
    let scratch = support::Scratch::new("bar-layout");
    let app = presentation_app(&scratch.0, "apple-navigation");
    let path = app.join("app.contract");
    let original = std::fs::read_to_string(&path).unwrap();
    for spacer in [false, true] {
        if spacer {
            std::fs::write(
                &path,
                original.replace("header testId", "view height=10\n            header testId"),
            )
            .unwrap();
        }
        let inspect = || exact(&app, &["inspect", "title"])["result"]["presentation"].clone();
        assert_eq!(exact(&app, &["open", "/"])["verdict"], "pass");
        let p = inspect();
        if spacer {
            assert_eq!(p["layout"], "custom", "{p}");
            assert_eq!(p["incompatible"]["child"], "view");
        } else {
            assert_eq!(p["layout"], "navigation-bar", "{p}");
            for layout in ["navigation-bar", "custom"] {
                assert_eq!(exact(&app, &["press", "chrome"])["verdict"], "pass");
                assert_eq!(inspect()["layout"], layout);
            }
        }
        exact(&app, &["close"]);
    }
}

#[test]
#[ignore = "observes UIKit on the leased iOS simulator"]
fn hourly_inspect_presenters_at_both_text_sizes() {
    let scratch = support::Scratch::new("presentation");
    for name in ["apple-list", "apple-navigation"] {
        let app = presentation_app(&scratch.0, name);
        let opened = exact(&app, &["open", "ios", "/"]);
        assert_eq!(opened["verdict"], "pass", "{opened}");
        let dir = exact_session::default_dir(&app).unwrap();
        let lease = dir
            .join("ios")
            .join(dir.file_name().unwrap())
            .join("lease.json");
        let lease: Value = serde_json::from_slice(&std::fs::read(lease).unwrap()).unwrap();
        let device = lease["device"].as_str().unwrap();
        let size = |category| {
            assert!(std::process::Command::new("xcrun")
                .args(["simctl", "ui", device, "content_size", category])
                .status()
                .unwrap()
                .success());
        };
        let observed = std::panic::catch_unwind(|| {
            for accessibility in [false, true] {
                size(if accessibility {
                    "accessibility-extra-extra-extra-large"
                } else {
                    "large"
                });
                let inspect = |id| {
                    let until = Instant::now() + Duration::from_secs(10);
                    loop {
                        let read = exact(&app, &["inspect", "ios", id]);
                        let p = &read["result"]["presentation"];
                        if p["accessibility_size"] == accessibility {
                            return p.clone();
                        }
                        assert!(Instant::now() < until, "{read}");
                        std::thread::sleep(Duration::from_millis(80));
                    }
                };
                if name == "apple-list" {
                    for (id, layout) in [
                        ("meaning", "value-row"),
                        ("wrapped", "custom"),
                        ("swipe", "custom"),
                        ("cardless", "value-row"),
                    ] {
                        let p = inspect(id);
                        assert_eq!(p["layout"], layout, "{p}");
                        assert_eq!(p["presenter"], "Exact labels (UILabel)");
                        assert_eq!(p["labels"], 2);
                    }
                } else {
                    let p = inspect("title");
                    assert_eq!(p["layout"], "navigation-bar", "{p}");
                    assert_eq!(p["presenter"], "UINavigationItem in UINavigationBar");
                }
            }
            if name == "apple-navigation" {
                size("large");
                let press = |id| {
                    let r = exact(&app, &["press", "ios", id]);
                    assert_eq!(r["verdict"], "pass", "{r}");
                };
                let title =
                    || exact(&app, &["inspect", "ios", "title"])["result"]["presentation"].clone();
                press("chrome");
                press("chrome");
                let inline = title();
                assert_eq!(inline["layout"], "custom", "{inline}");
                assert_ne!(inline["presenter"], "UINavigationItem in UINavigationBar");
                press("reset");
                // The press answers with the last turn, which can be one that UIKit sends
                // after the push. The open page shows that the link was followed.
                exact(&app, &["press", "ios", "detail"]);
                let opened = exact(&app, &["inspect", "ios", "detail-moves"]);
                assert_eq!(opened["verdict"], "pass", "{opened}");
                let background = title();
                assert_eq!(background["layout"], "navigation-bar", "{background}");
                assert_eq!(background["presenter"], "unmounted");
            }
        });
        size("large");
        exact(&app, &["close"]);
        if let Err(error) = observed {
            std::panic::resume_unwind(error);
        }
    }
}
