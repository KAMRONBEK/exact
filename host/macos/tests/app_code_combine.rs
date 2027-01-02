//! macOS build-and-run combination tests for compiled app code alongside collections,
//! `dataActor` + direct functions, `delivery.json` signed updates, `host.macos.store`, and
//! `rust.module.package` (LLP 1279).
#![cfg(target_os = "macos")]

use exact_macos::{build_app, MacosBuildOptions};
use std::{
    fs,
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

fn run_probe(exec: &Path, probe: &Path, script: Option<&str>, extra: &[&str]) -> serde_json::Value {
    let _ = fs::remove_file(probe);
    let mut cmd = Command::new(exec);
    cmd.env("CFFIXED_USER_HOME", probe.parent().unwrap());
    cmd.args([
        "--exact-background",
        "--exact-probe",
        probe.to_str().unwrap(),
        "--exact-exit-after-probe",
    ])
    .args(extra);
    if let Some(script) = script {
        cmd.args(["--exact-script", script]);
    }
    let mut child = cmd
        .spawn()
        .unwrap_or_else(|e| panic!("spawn {}: {e}", exec.display()));
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut peak = 0;
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        let mut usage = std::mem::MaybeUninit::<libc::rusage_info_v4>::zeroed();
        // SAFETY: the kernel writes the requested version on success.
        unsafe {
            if libc::proc_pid_rusage(
                child.id() as _,
                libc::RUSAGE_INFO_V4,
                usage.as_mut_ptr().cast(),
            ) == 0
            {
                peak = usage.assume_init().ri_lifetime_max_phys_footprint;
            }
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("timed out waiting for probe {}", probe.display());
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    eprintln!("App peak physical footprint during probe: {peak} bytes");
    let text = fs::read_to_string(probe)
        .unwrap_or_else(|e| panic!("read probe {} (status {status}): {e}", probe.display()));
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert!(status.success(), "app exited {status}: {json}");
    json
}

/// The hourly guard refuses a compiler wrapper outside the checkout's target directory.
fn build_folder() -> tempfile::TempDir {
    tempfile::tempdir_in(exact_apple_tool::root().join("target")).unwrap()
}

fn collect_texts(value: &serde_json::Value, out: &mut Vec<String>) {
    match value {
        serde_json::Value::Object(map) => {
            if let Some(s) = map.get("text").and_then(|v| v.as_str()) {
                out.push(s.to_owned());
            }
            if let Some(s) = map.get("title").and_then(|v| v.as_str()) {
                out.push(s.to_owned());
            }
            if let Some(arr) = map.get("texts").and_then(|v| v.as_array()) {
                for item in arr {
                    if let Some(s) = item.as_str() {
                        out.push(s.to_owned());
                    }
                }
            }
            for v in map.values() {
                collect_texts(v, out);
            }
        }
        serde_json::Value::Array(items) => {
            for v in items {
                collect_texts(v, out);
            }
        }
        _ => {}
    }
}

fn signed_root(domain: &str, channel: &str) -> String {
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use sha2::{Digest, Sha256};
    let pair = |seed: u8| Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap();
    let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let key_id = |k: &Ed25519KeyPair| hex(&Sha256::digest(k.public_key().as_ref()));
    let key_line = |k: &Ed25519KeyPair| format!("{} {}", key_id(k), hex(k.public_key().as_ref()));
    let (root_k, targets_k, ts_k) = (pair(41), pair(42), pair(43));
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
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

fn probe_texts(probe: &serde_json::Value) -> Vec<String> {
    let mut texts = Vec::new();
    collect_texts(probe, &mut texts);
    texts
}

#[test]
#[ignore = "builds and runs real macOS .app bundles combining app.rs with collections, dataActor, delivery.json, and host.macos.store"]
fn macos_builds_and_runs_app_rs_with_collections_data_actor_delivery_and_store() {
    // 1. Local collection + app.rs: writes via notes.add and reads collection rows back in app.rs.
    {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        fs::write(
            app.join("app.json"),
            r#"{"app":{"id":"dev.exact.mac.colrs","name":"ColRs"}}"#,
        )
        .unwrap();
        fs::write(
            app.join("app.contract"),
            r#"type Note = { id: string, title: string }
collection notes: Note key id origin:
  order (id)
component App:
  state chosen = ""
  resource summary = summarize(chosen) as shape string
  mutation clean as shape string then commitNote
  mutation tagged as shape Note then saveTagged
  action add:
    send clean = normalize("tea")
  action commitNote:
    match clean:
      case some(title):
        write added = notes.add(Note(title=title))
      case none:
        chosen = chosen
  action tagRow(n: Note):
    chosen = n.title
    send tagged = tagNote(n)
  action saveTagged:
    match tagged:
      case some(updated):
        write saved = notes.put(Note(id=updated.id, title=updated.title))
      case none:
        chosen = chosen
  view:
    column:
      text summary testId="summary"
      button "Add" press=add testId="add"
      list virtualized=true height=160 estimated-item-height=40:
        for note in notes:
          row height=40:
            button press=tagRow(note) appearance="none" testId=`note-${note.title}`:
              text note.title
"#,
        )
        .unwrap();
        fs::write(
            app.join("app.rs"),
            r#"use exact_app::Error;
use exact_types::Note;

#[derive(Default)]
struct ColApp;

exact_app::export!(ColApp: normalize, summarize, tagNote);

impl ColApp {
    async fn normalize(&self, text: String) -> Result<String, Error> {
        Ok(format!("note-{}", text.trim()))
    }

    async fn summarize(&self, chosen: String) -> Result<String, Error> {
        if chosen.is_empty() {
            Ok("none".into())
        } else {
            Ok(format!("picked:{chosen}"))
        }
    }

    async fn tag_note(&self, note: Note) -> Result<Note, Error> {
        Ok(Note {
            id: note.id,
            title: format!("{}-ok", note.title),
        })
    }
}
"#,
        )
        .unwrap();
        let out = build_folder();
        let product = build_app(
            app,
            &MacosBuildOptions {
                release: true,
                unsigned: true,
                out_dir: Some(out.path().to_path_buf()),
                ..Default::default()
            },
        )
        .expect("build macOS collection + app.rs");
        let probe_file = out.path().join("col-probe.json");
        let store_dir = out.path().join("origin-store");
        let probe = run_probe(
            &product.executable,
            &probe_file,
            Some("press:add;wait-for:note-note-tea:5000;press:note-note-tea;wait-for:note-note-tea-ok:5000"),
            &["--exact-origin-dir", store_dir.to_str().unwrap()],
        );
        let texts = probe_texts(&probe);
        assert!(
            texts.iter().any(|t| t == "picked:note-tea")
                && texts.iter().any(|t| t == "note-tea-ok"),
            "expected collection + app.rs summary `picked:note-tea` and updated row `note-tea-ok`, got {texts:?}\n{probe}"
        );
    }

    // 2. dataActor in app.ts + app.rs + direct function `scale` from exact:app.
    if exact_js_ts_build::Tools::resolve().is_ok() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        fs::write(
            app.join("app.json"),
            r#"{"app":{"id":"dev.exact.mac.actorrs","name":"ActorRs"},"dataActor":{"scope":"session-reset","sources":["actorScore"]}}"#,
        )
        .unwrap();
        fs::write(
            app.join("app.contract"),
            r#"component App:
  resource rs = fromRs() as shape string
  resource actor = actorScore(4) as shape string
  view:
    column:
      if rs != "" && actor != "":
        text `${rs}|${actor}` testId="combined"
"#,
        )
        .unwrap();
        fs::write(
            app.join("app.rs"),
            r#"use exact_app::Error;

#[derive(Default)]
struct Combo;

exact_app::export!(Combo: fromRs; scale);

fn scale(n: f64) -> f64 {
    n * 10.0
}

impl Combo {
    async fn from_rs(&self) -> Result<String, Error> {
        Ok("rs:ok".into())
    }
}
"#,
        )
        .unwrap();
        fs::write(
            app.join("app.ts"),
            r#"import { scale } from "exact:app";
let calls = 0;
export function actorScore(n: number): string {
  calls += 1;
  return `actor#${calls}:${scale(n)}`;
}
"#,
        )
        .unwrap();
        let out = build_folder();
        let product = build_app(
            app,
            &MacosBuildOptions {
                release: false,
                unsigned: true,
                out_dir: Some(out.path().to_path_buf()),
                ..Default::default()
            },
        )
        .expect("build macOS dataActor + app.rs");
        let probe_file = out.path().join("actor-probe.json");
        let probe = run_probe(
            &product.executable,
            &probe_file,
            Some("wait-for:combined:5000"),
            &[],
        );
        let texts = probe_texts(&probe);
        assert!(
            texts.iter().any(|t| t == "rs:ok|actor#1:40"),
            "expected `rs:ok|actor#1:40`, got {texts:?}\n{probe}"
        );
    }

    // 3. delivery.json signed updates + app.rs: builds real .app with pinned app-code digest.
    {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        fs::write(
            app.join("app.json"),
            r#"{"app":{"id":"dev.exact.mac.updrs","name":"UpdRs"}}"#,
        )
        .unwrap();
        let root_text = signed_root("dev.exact.mac.updrs", "stable");
        fs::write(
            app.join("delivery.json"),
            serde_json::json!({
                "domain": "dev.exact.mac.updrs",
                "channel": "stable",
                "origin": "https://updates.example.com",
                "root_version": 1,
                "root_text": root_text,
                "target": "macos-arm64",
                "runtime_abi": 1,
                "plan_format": exact_plan::FORMAT_VERSION,
                "schema_version": 1
            })
            .to_string(),
        )
        .unwrap();
        fs::write(
            app.join("app.contract"),
            r#"component App:
  resource msg = greeting() as shape string
  view:
    column:
      if msg != "":
        text msg testId="msg"
"#,
        )
        .unwrap();
        fs::write(
            app.join("app.rs"),
            r#"use exact_app::Error;
#[derive(Default)]
struct UpdApp;
exact_app::export!(UpdApp: greeting);
impl UpdApp {
    async fn greeting(&self) -> Result<String, Error> { Ok("signed:ok".into()) }
}
"#,
        )
        .unwrap();
        let out = build_folder();
        let product = build_app(
            app,
            &MacosBuildOptions {
                release: true,
                unsigned: true,
                out_dir: Some(out.path().to_path_buf()),
                ..Default::default()
            },
        )
        .expect("build macOS delivery.json + app.rs");
        let bundled = fs::read(product.bundle.join("Contents/Resources/delivery.json")).unwrap();
        let boot: exact_delivery::DeliveryBootstrap = serde_json::from_slice(&bundled).unwrap();
        assert!(
            boot.linked_capabilities
                .iter()
                .any(|c| c.starts_with(exact_delivery::MAC_APP_CODE)),
            "missing {} in {:?}",
            exact_delivery::MAC_APP_CODE,
            boot.linked_capabilities
        );
        let probe_file = out.path().join("upd-probe.json");
        let probe = run_probe(
            &product.executable,
            &probe_file,
            Some("wait-for:msg:5000"),
            &[],
        );
        let texts = probe_texts(&probe);
        assert!(
            texts.iter().any(|t| t == "signed:ok"),
            "expected `signed:ok`, got {texts:?}\n{probe}"
        );
    }

    // 4. host.macos.store (store.rs) + app.rs in one real macOS .app.
    {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        fs::write(
            app.join("app.json"),
            r#"{"app":{"id":"dev.exact.mac.storers","name":"StoreRs"},"host":{"macos":{"store":true,"storeSources":["fromStore"]}}}"#,
        )
        .unwrap();
        fs::write(
            app.join("app.contract"),
            r#"component App:
  resource a = fromRs() as shape string
  resource b = fromStore() as shape string
  view:
    column:
      if a != "" && b != "":
        text `${a}|${b}` testId="both"
"#,
        )
        .unwrap();
        fs::write(
            app.join("app.rs"),
            r#"use exact_app::Error;
#[derive(Default)]
struct StoreCombo;
exact_app::export!(StoreCombo: fromRs);
impl StoreCombo {
    async fn from_rs(&self) -> Result<String, Error> { Ok("rs:yes".into()) }
}
"#,
        )
        .unwrap();
        write_store(app);
        let out = build_folder();
        let product = build_app(
            app,
            &MacosBuildOptions {
                release: true,
                unsigned: true,
                out_dir: Some(out.path().to_path_buf()),
                ..Default::default()
            },
        )
        .expect("build macOS host.macos.store + app.rs");
        let probe_file = out.path().join("store-probe.json");
        let probe = run_probe(
            &product.executable,
            &probe_file,
            Some("wait-for:both:5000"),
            &[],
        );
        let texts = probe_texts(&probe);
        assert!(
            texts.iter().any(|t| t == "rs:yes|store:yes"),
            "expected `rs:yes|store:yes`, got {texts:?}\n{probe}"
        );
    }
}

#[allow(dead_code)]
#[path = "../../../delivery/tests/common/mod.rs"]
mod signed;

#[test]
#[ignore = "builds and launches an AppKit release against a signed loopback feed"]
fn open_window_observes_signed_updates() {
    use exact_delivery::prepare::{mac_build, mac_manifest, RootList, MAC_TARGET};
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::time::{SystemTime, UNIX_EPOCH};

    let now = || {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let mut fixture = signed::Fixture::new();
    fixture.root.issued_at = now() - 60;
    fixture.root.expires_at = now() + 3600;
    fixture.envelope.target = MAC_TARGET.into();
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"test.app","name":"Updates"}}"#,
    )
    .unwrap();
    fs::write(app.join("delivery.json"), serde_json::json!({
        "domain": fixture.root.domain, "channel": fixture.root.channel,
        "origin": format!("http://{address}/feed"),
        "root_version": 1, "root_text": String::from_utf8(fixture.bootstrap().root_bytes).unwrap(),
        "target": MAC_TARGET, "runtime_abi": 1, "plan_format": exact_plan::FORMAT_VERSION, "schema_version": 1
    }).to_string()).unwrap();
    fs::write(
        app.join("app.contract"),
        r#"source pressed() -> string:
  url "http://ADDRESS/pressed"
type Update = { checkStatus: string, staged: bool, seq: number }
component App:
  resource release = exactDelivery() as shape Update
  state tapped = false
  resource receipt = pressed() when tapped
  action check:
    deliveryCheck()
    tapped = true
  view:
    column:
      text receipt testId=receipt
      button "Check Now" press=check testId="check"
      text release.checkStatus testId=release.checkStatus
      if release.staged:
        text "Restart to update" testId="ready"
      if release.seq == 1:
        text "Running update" testId="running"
"#
        .replace("ADDRESS", &address.to_string()),
    )
    .unwrap();
    let out = build_folder();
    let product = build_app(
        app,
        &MacosBuildOptions {
            release: true,
            unsigned: true,
            out_dir: Some(out.path().to_owned()),
            ..Default::default()
        },
    )
    .unwrap();
    let resources = product.bundle.join("Contents/Resources");
    let installed = mac_build(&resources.join("delivery.json")).unwrap();
    let roots = RootList::first(installed.root_text.clone()).unwrap();
    let manifest = mac_manifest(&installed, &resources, &resources, &roots).unwrap();
    let time = now();
    let update = fixture.signed_with(
        1,
        &manifest,
        |t| {
            t.issued_at = time - 2;
            t.expires_at = time + 600;
        },
        |t| {
            t.issued_at = time - 1;
            t.expires_at = time + 600;
        },
    );
    let metadata = serde_json::to_vec(&exact_delivery::host::SignedUpdateMetadata {
        root_chain: vec![],
        timestamp: Some(String::from_utf8(update.timestamp).unwrap()),
        targets: String::from_utf8(update.targets).unwrap(),
        manifest: String::from_utf8(update.manifest).unwrap(),
    })
    .unwrap();
    let mut blobs = std::collections::BTreeMap::new();
    for name in manifest.assets.keys() {
        let bytes = fs::read(resources.join(name)).unwrap();
        blobs.insert(format!("/blobs/{}", exact_trust::sha256_hex(&bytes)), bytes);
    }
    let probe = |steps| {
        let report = out.path().join("updates.json");
        probe_texts(&run_probe(&product.executable, &report, Some(steps), &[]))
    };
    let server = std::thread::spawn(move || {
        let mut replies = [200, 404, 503, 404].into_iter();
        let mut pending = None;
        let mut pressed = false;
        let reply = |mut stream: std::net::TcpStream, status: &str, body: &[u8]| {
            write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )
            .unwrap();
            stream.write_all(body).unwrap();
        };
        for stream in listener.incoming() {
            let stream = stream.unwrap();
            let mut line = String::new();
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            let mut input = BufReader::new(&stream);
            input.read_line(&mut line).unwrap();
            for header in input.lines() {
                if header.unwrap().is_empty() {
                    break;
                }
            }
            let path = line.split_whitespace().nth(1).unwrap();
            match path {
                // Keep the automatic check in flight until the button action runs.
                "/pressed" => {
                    pressed = true;
                    reply(stream, "200 OK", br#""joined""#);
                    if let Some(feed) = pending.take() {
                        reply(feed, "200 OK", &metadata);
                    }
                }
                "/feed" => match replies.next().expect("extra metadata fetch") {
                    200 if !pressed => pending = Some(stream),
                    200 => reply(stream, "200 OK", &metadata),
                    404 => reply(stream, "404 Not Found", &[]),
                    503 => reply(stream, "503 Service Unavailable", &[]),
                    status => panic!("unexpected status {status}"),
                },
                "/done" => break,
                _ => reply(stream, "200 OK", &blobs[path]),
            }
        }
        assert_eq!(replies.len(), 0);
    });
    let failed = probe(concat!(
        "wait-for:checking:5000;press:check;wait-for:joined:5000;",
        "wait-for:selected:5000;wait-for:ready:5000;",
        "press:check;wait-for:current:5000;press:check;wait-for:failed:5000"
    ));
    assert!(failed.contains(&"Restart to update".into()), "{failed:?}");
    let running = probe("wait-for:current:5000;wait-for:running:5000");
    std::net::TcpStream::connect(address)
        .unwrap()
        .write_all(b"GET /done HTTP/1.1\r\n\r\n")
        .unwrap();
    server.join().unwrap();
    assert!(
        !running.contains(&"Restart to update".into()),
        "{running:?}"
    );
}

#[test]
#[ignore = "builds a Mac collection app with TypeScript and an app-owned Swift module"]
fn a_local_collection_receives_swift_and_typescript_replies() {
    rooms(false, false);
}

#[test]
#[ignore = "opens an AppKit collection window with two TypeScript stream readers"]
fn a_local_collection_keeps_reading_after_the_preview_returns() {
    rooms(true, false);
}

#[test]
#[ignore = "opens an AppKit collection window with an actor and an ordinary stream reader"]
fn a_local_collection_keeps_reading_in_the_actor_after_the_preview_returns() {
    rooms(true, true);
}

fn rooms(streams: bool, actor: bool) {
    let dir = build_folder();
    let app = dir.path();
    let module = app.join("modules/recorder");
    fs::create_dir_all(module.join("macos")).unwrap();
    fs::write(
        app.join("app.json"),
        if actor {
            r#"{"app":{"id":"org.example.rooms","name":"Rooms"},"packages":["local/recorder"],"dataActor":{"scope":"session-reset","sources":["heading"]}}"#
        } else {
            r#"{"app":{"id":"org.example.rooms","name":"Rooms"},"packages":["local/recorder"]}"#
        },
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        r#"use record from "local/recorder"
type Room = { id: string, title: string }
collection rooms: Room key id origin:
  order (id)
component App:
  resource name = heading("general") as shape string
  state error = ""
  mutation clip as shape string then save
  action add:
    send clip = record(title=name)
  action save:
    match clip:
      case some(value):
        write rooms.add(Room(title=value))
      case none:
        error = "Failed"
  view:
    column:
      button "Record" -exact-menu="status" press=add
      if current(name):
        button "Add" press=add testId="add"
      text error
      list virtualized=true height=180 estimated-item-height=40:
        for r in rooms:
          row height=40:
            text r.title testId=r.title
"#,
    )
    .unwrap();
    fs::write(
        app.join("app.ts"),
        r#"export function heading(room: string): string { return "room-" + room }"#,
    )
    .unwrap();
    fs::write(
        module.join("module.contract"),
        "module:\n  async record(title: string) -> string\n",
    )
    .unwrap();
    fs::write(
        module.join("macos/Recorder.swift"),
        r#"import ExactAppModules
import struct ExactModules.CallContext

final class RecorderModule: ExactModule {
  private var count = 0

  func record(context: CallContext, args: LocalRecorder_RecordArgs) async throws -> String {
    count += 1
    return "\(args.title)-\(count)"
  }
}
"#,
    )
    .unwrap();
    if streams {
        let page = app.join("app.contract");
        let source = fs::read_to_string(&page).unwrap();
        fs::write(
            &page,
            source
                .replace(
                    "  state error",
                    "  resource first = preview() as shape string\n  state error",
                )
                .replace(
                    "if current(name):",
                    r#"if first == "preview" && name == "room-general":"#,
                ),
        )
        .unwrap();
        fs::write(
            app.join("app.ts"),
            r#"import { titles } from "local/recorder"
export async function preview() {
  for await (const title of titles()) return title
  return ""
}
export async function* heading(room: string) {
  for await (const title of titles()) yield title + room
}
"#,
        )
        .unwrap();
        fs::write(module.join("module.contract"),
            "module:\n  async record(title: string) -> string\n  stream titles: string lossless(2)\n").unwrap();
        let swift = module.join("macos/Recorder.swift");
        let provider = fs::read_to_string(&swift).unwrap();
        fs::write(
            swift,
            provider.replace(
                "  private var count",
                r#"  func titles(context: CallContext) -> AsyncThrowingStream<String, Error> {
    AsyncThrowingStream { reader in
      reader.yield("preview")
      reader.yield("room-")
    }
  }

  private var count"#,
            ),
        )
        .unwrap();
    }
    let product = build_app(
        app,
        &MacosBuildOptions {
            release: true,
            ..Default::default()
        },
    )
    .unwrap();
    let probe = run_probe(
        &product.executable,
        &app.join("probe.json"),
        Some("wait-for:add:5000;press:add;wait-for:room-general-1:5000;press:add;wait-for:room-general-2:5000"),
        &["--exact-origin-dir", app.join("store").to_str().unwrap()],
    );
    let texts = probe_texts(&probe);
    for text in ["room-general-1", "room-general-2"] {
        assert!(texts.iter().any(|t| t == text), "{probe}");
    }
}

#[path = "../../../app-library/fixtures/combined/cases.rs"]
mod combined;

#[path = "../../../app-library/fixtures/combined/pixel.rs"]
mod pixel;
#[path = "../../../app-library/fixtures/combined/updates.rs"]
mod updates;

fn write_store(app: &Path) {
    fs::write(
        app.join("store.rs"),
        r#"use exact_engine_api::Reply;
use exact_plan::Value;
use std::path::PathBuf;

pub struct Store;

impl Store {
    pub fn open(_root: PathBuf) -> Result<Self, String> {
        Ok(Self)
    }

    pub fn call(&mut self, source: &str, _args: &[u8]) -> Reply {
        if source == "fromStore" {
            Reply::Called(Ok(Value::from("store:yes").to_bytes()))
        } else {
            Reply::Called(Err(exact_engine_api::CallFailure::new(
                exact_engine_api::CallFailureKind::Unavailable,
                format!("unknown {source}"),
            )))
        }
    }
}
"#,
    )
    .unwrap();
}

fn add_canvas_capture(app: &Path) {
    let json = app.join("app.json");
    let mut config: serde_json::Value = serde_json::from_slice(&fs::read(&json).unwrap()).unwrap();
    config["grants"] = serde_json::json!(["fs.write app:/data/score.png"]);
    fs::write(json, config.to_string()).unwrap();
    let file = app.join("app.contract");
    let contract = fs::read_to_string(&file)
        .unwrap()
        .replace(
            "  action bump:\n    step = step + 1",
            r#"  state picture = ""
  resource fx = exactSurface("score") as shape ShaderState
  action bump:
    captureScreenshot("score", "app:/data/score.png")
  action saved(e: FrameCapture):
    picture = e.error == "" ? e.path : e.message"#,
        )
        .replace("current(score):", "current(score) && fx.ready:")
        .replace(
            "canvas surface=",
            r#"if picture != "":
        text picture testId="shot"
      canvas id="score" capture=saved surface="#,
        );
    fs::write(file, contract).unwrap();
}

#[test]
#[ignore = "builds and launches Swift and Kotlin AppKit releases"]
fn compiled_releases_run_with_collections_actors_and_signed_updates() {
    use exact_library_build::Language;
    let out = tempfile::tempdir().unwrap();
    let languages = [(Language::Kotlin, "kt"), (Language::Swift, "swift")]
        .into_iter()
        .filter(|(lang, _)| exact_library_build::test_compiler(*lang))
        .collect::<Vec<_>>();
    for name in ["query", "delivery", "store", "actor", "collection"] {
        for &(lang, ext) in &languages {
            eprintln!("{} {name}", lang.id());
            let dir = tempfile::tempdir().unwrap();
            let app = dir.path();
            let tag = lang.id();
            let expected = match name {
                "collection" => {
                    combined::collection(app, ext);
                    "note:tea".to_owned()
                }
                "query" => {
                    combined::query(app, ext);
                    add_canvas_capture(app);
                    format!("{tag}:macos:1:42")
                }
                "delivery" => {
                    updates::prepare(app, ext, "macos-arm64");
                    format!("{tag}:macos:1:10")
                }
                "store" => {
                    combined::score(app, ext, None);
                    fs::remove_file(app.join("app.ts")).unwrap();
                    let json = app.join("app.json");
                    let mut config: serde_json::Value =
                        serde_json::from_slice(&fs::read(&json).unwrap()).unwrap();
                    config.as_object_mut().unwrap().remove("dataActor");
                    config["host"] = serde_json::json!({"macos": {"store": true, "storeSources": ["fromStore"]}});
                    fs::write(json, config.to_string()).unwrap();
                    let contract = fs::read_to_string(app.join("app.contract")).unwrap();
                    fs::write(
                        app.join("app.contract"),
                        contract.replace(
                            "nextScore(step) as shape number",
                            "fromStore() as shape string",
                        ),
                    )
                    .unwrap();
                    write_store(app);
                    format!("{tag}:macos:1:store:yes")
                }
                _ => {
                    combined::score(app, ext, None);
                    format!("{tag}:macos:2:30")
                }
            };
            let product = build_app(
                app,
                &MacosBuildOptions {
                    release: true,
                    unsigned: true,
                    out_dir: Some(out.path().to_owned()),
                    ..Default::default()
                },
            )
            .unwrap();
            let store = app.join("store");
            let mut args = vec!["--exact-origin-dir", store.to_str().unwrap()];
            let window = app.join("window.png");
            if name == "query" {
                // Keep the offscreen window drawable. The release app reads its own canvas
                // with captureScreenshot, since the window snapshot omits Metal pixels.
                args.extend(["--exact-snapshot-png", window.to_str().unwrap()]);
            }
            let script = match name {
                "query" => "wait-for:status-1:12000;press:bump;wait-for:shot:12000",
                "collection" => "wait-for:stored:30000",
                "actor" => "wait-for:status-1:30000;press:bump;wait-for:status-2:30000",
                _ => "wait-for:status-1:30000",
            };
            let probe = run_probe(
                &product.executable,
                &app.join("probe.json"),
                Some(script),
                &args,
            );
            assert!(probe_texts(&probe).contains(&expected), "{name}: {probe}");
            if name == "query" {
                assert!(
                    probe_texts(&probe).contains(&"app:/data/score.png".to_owned()),
                    "{probe}"
                );
                assert!(
                    pixel::blue_surface(
                        &fs::read(
                            app.join(
                                "Library/Application Support/dev.exact.combined/data/score.png"
                            )
                        )
                        .unwrap()
                    ),
                    "shader missing"
                );
            }
            if name == "delivery" {
                updates::check(
                    app,
                    ext,
                    &product.bundle.join("Contents/Resources"),
                    "plan.bin",
                    exact_delivery::MAC_APP_CODE,
                );
            }
        }
    }
}

#[allow(dead_code)]
#[path = "../../../apple/tool/tests/support/socket.rs"]
mod socket;

#[test]
#[ignore = "opens an AppKit collection window and two loopback WebSockets"]
fn local_rows_between_actor_frames() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let dir = build_folder();
    let app = dir.path();
    fs::write(app.join("app.json"), r#"{"app":{"id":"org.example.live","name":"Live"},"dataActor":{"scope":"session-reset","sources":["connect","next"]}}"#).unwrap();
    fs::write(
        app.join("app.contract"),
        r#"type Room = { id: string, title: string }
collection rooms: Room key id origin:
  order (id)
component App:
  resource ready = connect() as shape string
  state error = ""
  mutation reply as shape string then save
  action add:
    send reply = next()
  action save:
    match reply:
      case some(value):
        write rooms.add(Room(title=value))
      case none:
        error = "failed"
  view:
    column:
      text error
      if current(ready):
        button "Add" press=add testId="add"
      list virtualized=true height=180 estimated-item-height=40:
        for r in rooms:
          row height=40:
            text r.title testId=r.title
"#,
    )
    .unwrap();
    fs::write(
        app.join("app.ts"),
        r#"import { fetch } from "exact:http"
export const grants = "net.websocket ws://ADDRESS\nnet.fetch http://ADDRESS"
let workspace: WebSocket
let room: WebSocket
let rounds = 0
function open(path: string): Promise<WebSocket> {
  return new Promise<WebSocket>(resolve => {
    const socket = new WebSocket("ws://ADDRESS/" + path)
    socket.onopen = () => resolve(socket)
  })
}
async function join(): Promise<WebSocket> {
  const ticket = await fetch("http://ADDRESS/ticket", {
    headers: { Authorization: "Bearer fixture" }
  })
  return open("room?ticket=" + new Uint8Array(ticket.body)[0])
}
export function connect(): AsyncIterator<string> {
  let connected = false
  return {
    async next() {
      if (connected) return { done: true as const, value: undefined }
      workspace = await open("workspace")
      room = await join()
      connected = true
      return { done: false as const, value: "ready" }
    }
  }
}
function read(socket: WebSocket): Promise<string> {
  return new Promise<string>(resolve => {
    socket.onmessage = event => resolve(String(event.data))
    socket.send("next")
  })
}
export async function next(): Promise<string> {
  if (++rounds === 3) {
    room.close()
    room = await join()
  }
  return await read(workspace) + await read(room)
}
"#
        .replace("ADDRESS", &address.to_string()),
    )
    .unwrap();
    let product = build_app(app, &MacosBuildOptions::default()).unwrap();
    let server = std::thread::spawn(move || {
        use std::io::Write;
        let request = |path: &str| {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(30)))
                .unwrap();
            let request = socket::Request::read(&mut stream).unwrap();
            assert_eq!(request.path, path);
            (stream, request)
        };
        let (mut workspace, upgrade) = request("/workspace");
        upgrade.accept(&mut workspace, "").unwrap();
        for (ticket, rounds) in [(1, 1..=2), (2, 3..=3)] {
            let (mut http, get) = request("/ticket");
            assert_eq!(get.header("Authorization"), Some("Bearer fixture"));
            http.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\nConnection: close\r\n\r\n")
                .unwrap();
            http.write_all(&[ticket]).unwrap();
            drop(http);
            let (mut room, upgrade) = request(&format!("/room?ticket={ticket}"));
            upgrade.accept(&mut room, "").unwrap();
            for i in rounds {
                for (name, stream) in [("workspace", &mut workspace), ("room", &mut room)] {
                    assert_eq!(socket::receive(stream).unwrap().1, b"next");
                    socket::send(stream, socket::TEXT, format!("{name}{i}").as_bytes()).unwrap();
                }
            }
            if ticket == 1 {
                let (kind, body) = socket::receive(&mut room).unwrap();
                assert_eq!(kind, socket::CLOSE);
                socket::send(&mut room, socket::CLOSE, &body).unwrap();
            }
        }
    });
    let script = concat!(
        "wait-for:add:5000;press:add;wait-for:workspace1room1:5000;",
        "press:add;wait-for:workspace2room2:5000;",
        "press:add;wait-for:workspace3room3:5000"
    );
    let probe = run_probe(
        &product.executable,
        &app.join("probe.json"),
        Some(script),
        &["--exact-origin-dir", app.join("store").to_str().unwrap()],
    );
    let texts = probe_texts(&probe);
    for row in ["workspace1room1", "workspace2room2", "workspace3room3"] {
        assert!(texts.iter().any(|text| text == row), "{probe}");
    }
    server.join().unwrap();
}

#[test]
#[ignore = "opens a collection window and streams 250 MB to a loopback server"]
fn collection_files() {
    use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
    const PART: u64 = 10 << 20;
    const SIZE: u64 = 250_000_000;
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    for (name, source) in exact_module_schema::local::install::files("files").unwrap() {
        let path = app.join("modules/files").join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, source).unwrap();
    }
    let data = app.join("Library/Application Support/org.example.parts/data");
    fs::create_dir_all(&data).unwrap();
    std::os::unix::fs::symlink(app, data.join("escape")).unwrap();
    let mut file = fs::File::create(data.join("movie")).unwrap();
    file.set_len(SIZE).unwrap();
    for i in 0..SIZE.div_ceil(PART) {
        file.seek(SeekFrom::Start(i * PART)).unwrap();
        file.write_all(&[i as u8]).unwrap();
    }
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    fs::write(app.join("app.json"), r#"{"app":{"id":"org.example.parts","name":"Parts"},"packages":["local/files"],"grants":["storage.files","fs.read app:/tmp"],"dataActor":{"scope":"session-reset","sources":["sendMovie","progress"]}}"#).unwrap();
    fs::write(
        app.join("app.contract"),
        r#"type Clip = { id: string, title: string }
collection clips: Clip key id origin:
  order (id)
component App:
  resource sent = sendMovie() as shape string
  resource loaded = progress() as shape number
  task tick mount:
    every(20, poll)
  action poll:
    refresh loaded
  view:
    column:
      text loaded
      text sent testId=sent
      list virtualized=true height=180 estimated-item-height=40:
        for clip in clips:
          row height=40:
            text clip.title
"#,
    )
    .unwrap();
    fs::write(app.join("app.ts"), r#"import { fetch, uploadProgress } from "exact:http"
import { readFile, atomicWriteFile, copyFile, fileSize, mkdir, rm } from "local/files"
export const grants = "net.fetch http://ADDRESS\nfs.read app:/data"
let observed = false
export function progress(): number {
  const p = uploadProgress()
  if (!p) return 0
  if (p.total === 10485760 && p.loaded > 0 && p.loaded < p.total) observed = true
  return p.loaded
}
async function saveClip(path: string): Promise<number> {
  const destination = "app:/data/clip";
  await copyFile({ path, destination });
  const size = await fileSize({ path: destination });
  if (size === 0) return 0;
  const header = await readFile({ path: destination, start: 0, end: 1 });
  return header[0];
}
// Publish the first frame so the probe can wait for the upload as remote work.
export function sendMovie(): AsyncIterator<string> {
  let step = 0
  return {
    async next() {
      step++
      if (step === 1) return { done: false as const, value: "uploading" }
      if (step === 2) return { done: false as const, value: await upload() }
      return { done: true as const, value: undefined }
    }
  }
}
async function upload(): Promise<string> {
  const folder = "app:/data/clips"
  await mkdir({path: folder})
  const name = folder + "/one"
  await atomicWriteFile({path: name, data: new Uint8Array([9])})
  await atomicWriteFile({path: name, data: new Uint8Array([1, 2, 3])})
  await copyFile({path: name, destination: folder + "/two"})
  if (await saveClip(name) !== 1) return "header"
  const bytes = await readFile({path: folder + "/two", start: 1, end: 3})
  if (bytes.length !== 2 || bytes[0] !== 2 || bytes[1] !== 3 || !await rm({path: name})) return "bytes"
  try {
    await atomicWriteFile({path: "app:/data/escape/out", data: bytes})
    return "escaped"
  } catch {}
  try {
    await fileSize({path: "app:/data/escape/app.json"})
    return "read outside"
  } catch {}
  const path = "app:/data/movie"
  try {
    await readFile({path, start: 0, end: 1048577})
    return "oversized"
  } catch {}
  const size = await fileSize({path})
  for (let start = 0; start < size; start += 10485760) {
    const end = Math.min(start + 10485760, size)
    for (let attempt = 0; attempt < 2; attempt++) {
      const r = await fetch("http://ADDRESS/" + start, {method:"PUT", exactBodyFrom:{path,start,end}})
      if (r.status === 200) break
      if (attempt) return "failed"
    }
  }
  return observed ? "uploaded" : "no-progress"
}
"#.replace("ADDRESS",&address.to_string())).unwrap();
    let product = build_app(app, &MacosBuildOptions::default()).unwrap();
    let server = std::thread::spawn(move || {
        let mut retried = false;
        for i in (0..=3).chain(3..SIZE.div_ceil(PART)) {
            let mut stream = BufReader::new(listener.accept().unwrap().0);
            stream
                .get_ref()
                .set_read_timeout(Some(Duration::from_secs(20)))
                .unwrap();
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert!(stream.read_line(&mut headers).unwrap() > 0);
            }
            let start = i * PART;
            let len = PART.min(SIZE - start);
            assert!(headers.starts_with(&format!("PUT /{start} ")), "{headers}");
            assert!(headers
                .to_lowercase()
                .contains(&format!("content-length: {len}\r\n")));
            let mut body = vec![0; len as usize];
            if i == 0 {
                // Give the polling resource several turns while the socket applies backpressure.
                for chunk in body.chunks_mut(256 * 1024) {
                    stream.read_exact(chunk).unwrap();
                    std::thread::sleep(Duration::from_millis(10));
                }
            } else {
                stream.read_exact(&mut body).unwrap();
            }
            assert_eq!(body[0], i as u8);
            assert!(body[1..].iter().all(|b| *b == 0));
            let status = if i == 3 && !retried {
                retried = true;
                503
            } else {
                200
            };
            write!(
                stream.get_mut(),
                "HTTP/1.1 {status} Reply\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
        }
    });
    let probe = run_probe(
        &product.executable,
        &app.join("probe.json"),
        Some("wait-for:uploaded:20000"),
        &["--exact-origin-dir", app.join("store").to_str().unwrap()],
    );
    assert!(
        probe_texts(&probe).iter().any(|s| s == "uploaded"),
        "{probe}"
    );
    assert!(!app.join("out").exists());
    server.join().unwrap();
}

#[test]
#[ignore = "builds and runs a macOS collection with compiled streams"]
fn local_collection_delivers_both_stream_modes() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.mac.rooms","name":"Rooms"},"host":{"macos":{"minimumOS":"14.0"}}}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        r#"type Room = { id: string, label: string }
collection rooms: Room key id origin:
  order (id)
component App:
  resource caption = transcript("general") as shape string else empty()
  resource title = title() as shape string else empty()
  resource tick = ticks() as shape number else empty()
  resource count = updates() as shape number else empty()
  task record when count > 0 key=count:
    change(save)
  action save:
    if count == 1:
      write rooms.put(Room(id="general", label="draft"))
    if count == 2:
      write rooms.set("general", label="published")
  view:
    column:
      text `${title}-${tick}` testId=`room-${title}-${tick}`
      text caption testId=`caption-${caption}`
      text `${count}` testId=`count-${count}`
      list virtualized=true height=160 estimated-item-height=40:
        for room in rooms:
          row height=40:
            text room.label testId=room.label
"#,
    )
    .unwrap();
    fs::write(
        app.join("app.rs"),
        "mod feed { pub mod captions; }\nexact_app::export!(feed::captions::Rooms: transcript);\n",
    )
    .unwrap();
    fs::create_dir(app.join("feed")).unwrap();
    fs::write(
        app.join("feed/captions.rs"),
        r#"use exact_app::{Error, Stream};

#[derive(Default)]
pub struct Rooms {
    feed: std::sync::Mutex<Option<Stream<String>>>,
}

impl Rooms {
    pub async fn transcript(&self, room: String, out: Stream<String>) -> Result<(), Error> {
        out.send(format!("{room}-draft")).await?;
        out.send(format!("{room}-done")).await?;
        *self.feed.lock().unwrap() = Some(out);
        Ok(())
    }
}
"#,
    )
    .unwrap();
    fs::write(
        app.join("app.swift"),
        r#"import ExactApp

class BaseCounts {
  func updates(_ out: EveryStream<Double>) async throws {
    try await out.send(1)
    try await out.send(2)
    out.close()
  }
}

final class Counts: BaseCounts {}
let exactApp = exactExport(Counts.self, "updates")
"#,
    )
    .unwrap();
    fs::write(
        app.join("app.cpp"),
        r#"#include "exact_types.hpp"

struct Rooms {
    exact::Task<std::string> title() { co_return "Room"; }

    exact::Task<void> ticks(exact::EveryStream<double> out) {
        co_await out.send(1.0);
        co_await out.send(2.0);
        out.close();
    }
};

EXACT_EXPORT(Rooms, title, ticks);
"#,
    )
    .unwrap();
    let out = build_folder();
    let product = build_app(
        app,
        &MacosBuildOptions {
            release: true,
            unsigned: true,
            out_dir: Some(out.path().to_owned()),
            ..Default::default()
        },
    )
    .unwrap();
    let probe = run_probe(
        &product.executable,
        &out.path().join("rooms.json"),
        Some("wait-for:count-2:10000;wait-for:caption-general-done:10000;wait-for:published:10000;wait-for:room-Room-2:10000"),
        &[
            "--exact-origin-dir",
            out.path().join("store").to_str().unwrap(),
        ],
    );
    let texts = probe_texts(&probe);
    assert!(
        texts.contains(&"general-done".into())
            && texts.contains(&"2".into())
            && texts.contains(&"published".into())
            && texts.contains(&"Room-2".into()),
        "{probe}"
    );
}
