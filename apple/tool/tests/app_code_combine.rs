#![cfg(target_os = "macos")]
//! iOS Simulator build-and-run combination tests for compiled app code (`app.rs`) alongside
//! collections + background tasks, `dataActor` + direct functions, `delivery.json` signed updates,
//! and Rust 3D worlds (LLP 1279).

#[allow(dead_code)]
#[path = "carrier/http_symbols.rs"]
mod http_symbols;

use exact_apple_tool::{
    build::{self, Options},
    simulator::Simulator,
    Result,
};
use ring::signature::{Ed25519KeyPair, KeyPair};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

struct SimGuard(Option<Simulator>);

impl SimGuard {
    fn new(name: &str) -> Result<Self> {
        Ok(Self(Some(Simulator::named(name)?)))
    }

    fn get(&mut self) -> &mut Simulator {
        self.0.as_mut().expect("simulator still open")
    }

    fn finish(mut self) -> Result<()> {
        if let Some(mut sim) = self.0.take() {
            sim.delete()?;
        }
        Ok(())
    }
}

impl Drop for SimGuard {
    fn drop(&mut self) {
        if let Some(mut sim) = self.0.take() {
            let _ = sim.delete();
        }
    }
}

fn signed_root(domain: &str, channel: &str) -> String {
    let pair = |seed: u8| Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap();
    let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let key_id = |k: &Ed25519KeyPair| hex(&Sha256::digest(k.public_key().as_ref()));
    let key_line = |k: &Ed25519KeyPair| format!("{} {}", key_id(k), hex(k.public_key().as_ref()));
    let (root_k, targets_k, ts_k) = (pair(41), pair(42), pair(43));
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let body = format!(
        "exact-trust-v1:root\ndomain {domain}\nchannel {channel}\nversion 1\n\
         issued_at {now}\nexpires_at {}\nfreshness automated:86400\n\
         max_targets_validity 86400\nroot_threshold 1\nroot_keys 1\n{}\n\
         targets_threshold 1\ntargets_keys 1\n{}\ntimestamp_threshold 1\n\
         timestamp_keys 1\n{}",
        now + 86_400 * 90,
        key_line(&root_k),
        key_line(&targets_k),
        key_line(&ts_k),
    );
    let sig = root_k.sign(body.as_bytes());
    format!(
        "{body}\n---\nsig {} {}\n",
        key_id(&root_k),
        hex(sig.as_ref())
    )
}

#[test]
#[ignore = "builds and runs real iOS Simulator apps combining app.rs with collections, background tasks, dataActor, delivery.json, and worlds"]
fn ios_simulator_combines_app_rs_with_collections_background_data_actor_delivery_and_worlds(
) -> Result<()> {
    let sim_name = format!("app-code-combine-{}", std::process::id());
    let mut sim = SimGuard::new(&sim_name)?;

    // 1a. Local collection + app.rs (no app.ts -> no JS engine linked).
    {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let origin = format!("http://127.0.0.1:{port}");

        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        fs::write(
            app.join("app.json"),
            format!(
                r#"{{
              "app":{{"id":"dev.exact.ios.colrs","name":"ColRs"}},
              "grants":["net.fetch {origin}"]
            }}"#
            ),
        )?;
        let source = app.join("app.contract");
        fs::write(
            &source,
            r#"type Note = { id: string, title: string }
collection notes: Note key id origin:
  order (id)
component App:
  state chosen = ""
  resource reported = reportState(chosen) when chosen != "" as shape string else empty()
  mutation clean as shape string then commitNote
  action add:
    send clean = normalize("tea")
  action commitNote:
    match clean:
      case some(title):
        chosen = title
        write added = notes.add(Note(title=title))
      case none:
        chosen = chosen
  task start mount:
    after(50, add)
  view:
    column padding=16 gap=8:
      text reported testId="reported"
      list virtualized=true height=160 estimated-item-height=40 testId="notes":
        for note in notes:
          text note.title height=40 testId=`row-${note.title}`
"#,
        )?;
        fs::write(
            app.join("app.rs"),
            format!(
                r#"use exact_app::{{http, Error}};
#[derive(Default)]
struct ColApp;
exact_app::export!(ColApp: normalize, reportState);
impl ColApp {{
    async fn normalize(&self, text: String) -> Result<String, Error> {{
        Ok(format!("note-{{}}", text.trim()))
    }}
    async fn report_state(&self, chosen: String) -> Result<String, Error> {{
        let reply = http::post("{origin}/done")
            .body(format!("picked:{{chosen}}"))
            .send()
            .await?;
        Ok(format!("sent:{{}}", reply.status))
    }}
}}
"#
            ),
        )?;
        let name = "combine-col-rs";
        let product = build::build_app_from(
            Options {
                simulator: true,
                development: false,
                reference: false,
            },
            &name,
            &source,
        )?;
        http_symbols::check_js_engine(&product, false)?;

        let device = sim.get();
        device.install(&product)?;
        let pid = device.start(&product, &[])?;
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut received = String::new();
        while Instant::now() < deadline {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
                    let mut raw = Vec::new();
                    let mut chunk = [0u8; 4096];
                    loop {
                        let n = stream.read(&mut chunk)?;
                        if n == 0 {
                            break;
                        }
                        raw.extend_from_slice(&chunk[..n]);
                        if let Some(split) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                            let headers = String::from_utf8_lossy(&raw[..split]);
                            let want: usize = headers
                                .lines()
                                .find_map(|line| {
                                    let (k, v) = line.split_once(':')?;
                                    k.eq_ignore_ascii_case("content-length")
                                        .then(|| v.trim().parse().ok())
                                        .flatten()
                                })
                                .unwrap_or(0);
                            if raw.len() >= split + 4 + want {
                                break;
                            }
                        }
                    }
                    received = String::from_utf8_lossy(&raw).into_owned();
                    let _ = stream.write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
                    );
                    break;
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(e) => return Err(e.into()),
            }
        }
        // Give the collection writer a moment to flush the row to Application Support/Origin.
        let origin_dir = device
            .documents(&product)?
            .parent()
            .unwrap()
            .join("Library/Application Support/Origin");
        let flush_deadline = Instant::now() + Duration::from_secs(5);
        while !origin_dir.is_dir() && Instant::now() < flush_deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        device.stop(pid)?;
        assert!(
            received.contains("POST /done") && received.contains("picked:note-tea"),
            "expected live Simulator app.rs POST with collection mutation result `picked:note-tea`, got:\n{received}"
        );
        assert!(
            origin_dir.is_dir(),
            "expected origin collection store at {}",
            origin_dir.display()
        );
    }

    // 1b. background_tasks + app.rs in a standalone UIKit app (no app.ts -> no JS engine linked).
    {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        fs::write(
            app.join("app.json"),
            r#"{
              "app":{"id":"dev.exact.ios.bgrs","name":"BgRs"},
              "background_tasks":[{"id":"refresh","kind":"refresh","handler":"bgRefresh"}]
            }"#,
        )?;
        let source = app.join("app.contract");
        fs::write(
            &source,
            r#"component App:
  resource bg = bgRefresh() as shape bool else empty()
  view:
    column:
      text (bg ? "bg:ok" : "bg:wait") testId="bg"
"#,
        )?;
        fs::write(
            app.join("app.rs"),
            r#"use exact_app::Error;
#[derive(Default)]
struct BgApp;
exact_app::export!(BgApp: bgRefresh);
impl BgApp {
    async fn bg_refresh(&self) -> Result<bool, Error> { Ok(true) }
}
"#,
        )?;
        let name = "combine-bg-rs";
        let product = build::build_path(
            Options {
                simulator: true,
                development: false,
                reference: false,
            },
            &name,
            &source,
            true,
        )?;
        let plist = fs::read_to_string(product.bundle.join("Info.plist"))?;
        assert!(
            plist.contains("BGTaskSchedulerPermittedIdentifiers") && plist.contains("refresh"),
            "missing background task registration in Info.plist:\n{plist}"
        );
        http_symbols::check_js_engine(&product, false)?;
        let device = sim.get();
        device.install(&product)?;
        let file = format!("{name}.json");
        let expected = "bg:ok";
        let pid = device.start(&product, &["--tree", &file, "--main-stall-probe", expected])?;
        let tree = device.tree(&product, &file, pid)?;
        device.stop(pid)?;
        assert_eq!(tree["sessions"][0]["refusal"], "", "{tree}");
        let nodes = tree["sessions"][0]["nodes"].as_array().unwrap();
        assert!(nodes.iter().any(|n| n["text"] == expected), "{tree}");
    }

    // 2. dataActor in app.ts + app.rs + direct function `scale` (dev Simulator build).
    if exact_js_ts_build::Tools::resolve().is_ok() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        fs::write(
            app.join("app.json"),
            r#"{"app":{"id":"dev.exact.ios.actorrs","name":"ActorRs"},"dataActor":{"scope":"session-reset","sources":["actorScore"]}}"#,
        )?;
        let source = app.join("app.contract");
        fs::write(
            &source,
            r#"component App:
  resource rs = fromRs() as shape string
  resource actor = actorScore(4) as shape string
  view:
    column:
      text `${rs}|${actor}` testId="combined"
"#,
        )?;
        fs::write(
            app.join("app.rs"),
            r#"use exact_app::Error;
#[derive(Default)]
struct Combo;
exact_app::export!(Combo: fromRs; scale);
fn scale(n: f64) -> f64 { n * 10.0 }
impl Combo {
    async fn from_rs(&self) -> Result<String, Error> { Ok("rs:ok".into()) }
}
"#,
        )?;
        fs::write(
            app.join("app.ts"),
            r#"import { scale } from "exact:app";
let calls = 0;
export function actorScore(n: number): string {
  calls += 1;
  return `actor#${calls}:${scale(n)}`;
}
"#,
        )?;
        let name = "combine-actor-rs";
        let product = build::build_path(
            Options {
                simulator: true,
                development: true,
                reference: false,
            },
            &name,
            &source,
            true,
        )?;
        let device = sim.get();
        device.install(&product)?;
        let file = format!("{name}.json");
        let expected = "rs:ok|actor#1:40";
        let pid = device.start(&product, &["--tree", &file, "--main-stall-probe", expected])?;
        let tree = device.tree(&product, &file, pid)?;
        device.stop(pid)?;
        assert_eq!(tree["sessions"][0]["refusal"], "", "{tree}");
        let nodes = tree["sessions"][0]["nodes"].as_array().unwrap();
        assert!(nodes.iter().any(|n| n["text"] == expected), "{tree}");
    }

    // 3. delivery.json signed updates + app.rs + app.ts (release Simulator build).
    if exact_js_ts_build::Tools::resolve().is_ok() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        fs::write(
            app.join("app.json"),
            r#"{"app":{"id":"dev.exact.ios.updrs","name":"UpdRs"}}"#,
        )?;
        let root_text = signed_root("dev.exact.ios.updrs", "stable");
        fs::write(
            app.join("delivery.json"),
            serde_json::json!({
                "domain": "dev.exact.ios.updrs",
                "channel": "stable",
                "origin": "https://updates.example.com",
                "root_version": 1,
                "root_text": root_text,
                "target": "ios-simulator",
                "runtime_abi": 1,
                "plan_format": exact_plan::FORMAT_VERSION,
                "schema_version": 1
            })
            .to_string(),
        )?;
        let source = app.join("app.contract");
        fs::write(
            &source,
            r#"component App:
  resource rs = fromRs() as shape string
  resource ts = fromTs() as shape string
  view:
    column:
      text `${rs}|${ts}` testId="upd"
"#,
        )?;
        fs::write(
            app.join("app.rs"),
            r#"use exact_app::Error;
#[derive(Default)]
struct UpdApp;
exact_app::export!(UpdApp: fromRs);
impl UpdApp {
    async fn from_rs(&self) -> Result<String, Error> { Ok("rs:upd".into()) }
}
"#,
        )?;
        fs::write(
            app.join("app.ts"),
            "export function fromTs(): string { return 'ts:upd'; }\n",
        )?;
        let name = "combine-upd-rs";
        let product = build::build_path(
            Options {
                simulator: true,
                development: false,
                reference: false,
            },
            &name,
            &source,
            true,
        )?;
        let bundled = fs::read(product.bundle.join("delivery.json"))?;
        let boot: exact_delivery::DeliveryBootstrap = serde_json::from_slice(&bundled)?;
        assert!(
            boot.linked_capabilities
                .iter()
                .any(|c| c.starts_with(exact_delivery::IOS_APP_CODE)),
            "missing {} in {:?}",
            exact_delivery::IOS_APP_CODE,
            boot.linked_capabilities
        );
        let device = sim.get();
        device.install(&product)?;
        let file = format!("{name}.json");
        let expected = "rs:upd|ts:upd";
        let pid = device.start(&product, &["--tree", &file, "--main-stall-probe", expected])?;
        let tree = device.tree(&product, &file, pid)?;
        device.stop(pid)?;
        assert_eq!(tree["sessions"][0]["refusal"], "", "{tree}");
        let nodes = tree["sessions"][0]["nodes"].as_array().unwrap();
        assert!(nodes.iter().any(|n| n["text"] == expected), "{tree}");
    }

    // 4. Rust 3D world (`worlds`) + app.rs (release Simulator build, no app.ts -> no JS engine).
    {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        fs::write(
            app.join("app.json"),
            r#"{"app":{"id":"dev.exact.ios.worldrs","name":"WorldRs"},"worlds":{"world":"exact-game-vector-swarm"}}"#,
        )?;
        let source = app.join("app.contract");
        fs::write(
            &source,
            r#"component App:
  resource msg = greeting() as shape string
  view:
    column width="100%" height="100%":
      text msg testId="world-msg"
      canvas surface=world() width="100%" height=240 testId="world-canvas"
"#,
        )?;
        fs::write(
            app.join("app.rs"),
            r#"use exact_app::Error;
use std::cell::Cell;
#[derive(Default)]
struct WorldApp {
    calls: Cell<u32>,
}
exact_app::export!(WorldApp: greeting);
impl WorldApp {
    async fn greeting(&self) -> Result<String, Error> {
        let n = self.calls.get() + 1;
        self.calls.set(n);
        Ok(format!("world:rs:{n}"))
    }
}
"#,
        )?;
        let name = "combine-world-rs";
        let product = build::build_path(
            Options {
                simulator: true,
                development: false,
                reference: false,
            },
            &name,
            &source,
            true,
        )?;
        http_symbols::check_js_engine(&product, false)?;
        let device = sim.get();
        device.install(&product)?;
        let file = format!("{name}.json");
        let expected = "world:rs:1";
        let pid = device.start(&product, &["--tree", &file, "--main-stall-probe", expected])?;
        let tree = device.tree(&product, &file, pid)?;
        device.stop(pid)?;
        assert_eq!(tree["sessions"][0]["refusal"], "", "{tree}");
        let nodes = tree["sessions"][0]["nodes"].as_array().unwrap();
        assert!(nodes.iter().any(|n| n["text"] == expected), "{tree}");
    }

    sim.finish()
}

#[path = "../../../app-library/fixtures/combined/cases.rs"]
mod combined;

#[path = "../../../app-library/fixtures/combined/pixel.rs"]
mod pixel;
#[path = "../../../app-library/fixtures/combined/updates.rs"]
mod updates;

#[path = "support/ui.rs"]
mod ui;

#[test]
#[ignore = "builds and runs Swift and Kotlin releases in a fresh iOS simulator"]
fn compiled_releases_run_with_collections_actors_delivery_and_activity_handlers() -> Result<()> {
    use exact_library_build::Language;
    let mut apps = Vec::new();
    for (lang, ext) in [(Language::Swift, "swift"), (Language::Kotlin, "kt")] {
        if !exact_library_build::test_compiler(lang) {
            continue;
        }
        for name in ["delivery", "query", "actor", "collection", "activity"] {
            let tmp = tempfile::tempdir()?;
            let app = tmp.path();
            let tag = lang.id();
            let expected = match name {
                "collection" => {
                    combined::collection(app, ext);
                    "note:tea".to_owned()
                }
                "query" => {
                    combined::query(app, ext);
                    format!("{tag}:ios:1:42")
                }
                "delivery" => {
                    updates::prepare(app, ext, "ios-simulator");
                    format!("{tag}:ios:1:10")
                }
                "activity" => {
                    if lang != Language::Swift {
                        continue;
                    }
                    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join("../../app-library/fixtures/activity");
                    for file in ["app.json", "app.contract", "app.swift"] {
                        fs::copy(dir.join(file), app.join(file))?;
                    }
                    "score:ready".to_owned()
                }
                _ => {
                    combined::score(app, ext, None);
                    format!("{tag}:ios:1:10")
                }
            };
            eprintln!("{tag} {name}");
            let product = build::build_path(
                Options {
                    simulator: true,
                    development: false,
                    reference: false,
                },
                &format!("{tag}-combine-{name}"),
                &app.join("app.contract"),
                true,
            )?;
            if name == "activity" {
                let plist = fs::read_to_string(product.bundle.join("Info.plist"))?;
                assert!(
                    plist.contains("dev.exact.swiftactivity.refresh")
                        && plist.contains("NSSupportsLiveActivities")
                );
                http_symbols::check_js_engine(&product, false)?;
            }
            if name == "delivery" {
                updates::check(
                    app,
                    ext,
                    &product.bundle,
                    "hello.plan",
                    exact_delivery::IOS_APP_CODE,
                );
            }
            apps.push((name, product, expected, tmp, tag));
        }
    }
    let pid = std::process::id();
    let mut sim = SimGuard(Some(Simulator::fresh_named(&format!(
        "compiled-combinations-{pid}"
    ))?));
    for (name, product, expected, _tmp, tag) in apps {
        let device = sim.get();
        device.install(&product)?;
        if name == "actor" {
            let test = format!("testScore{pid}");
            let source = format!(
                r#"import XCTest
final class Observe: XCTestCase {{
  @MainActor func {test}() {{
    let app = XCUIApplication(bundleIdentifier: "{}")
    app.launch()
    defer {{ app.terminate() }}
    XCTAssertTrue(app.staticTexts["status-1"].waitForExistence(timeout: 30))
    XCTAssertEqual(app.staticTexts["status-1"].label, "{expected}")
    app.buttons["bump"].tap()
    XCTAssertTrue(app.staticTexts["status-2"].waitForExistence(timeout: 30))
    XCTAssertEqual(app.staticTexts["status-2"].label, "{tag}:ios:2:30")
  }}
}}
"#,
                product.identifier
            );
            ui::run_xctest(device, &test, &source)?;
            continue;
        }
        let file = format!("{tag}-combine-{name}.json");
        let launch = device.start(
            &product,
            &["--tree", &file, "--main-stall-probe", &expected],
        )?;
        let tree = device.tree(&product, &file, launch)?;
        if name == "collection" {
            assert_eq!(tree["firstRowText"], expected, "{tree}");
        } else {
            let session = &tree["sessions"][0];
            assert_eq!(session["refusal"], "", "{tree}");
            let nodes = session["nodes"].as_array().unwrap();
            assert!(nodes.iter().any(|n| n["text"] == expected), "{tree}");
            if name == "query" {
                assert!(nodes.iter().any(|n| n["class"] == "SurfaceView"), "{tree}");
                let deadline = Instant::now() + Duration::from_secs(30);
                while !pixel::blue_surface(&fs::read(
                    device.screenshot(&format!("{tag}-{pid}.png"))?,
                )?) {
                    assert!(Instant::now() < deadline, "shader missing");
                }
            }
        }
        device.stop(launch)?;
    }
    sim.finish()
}
