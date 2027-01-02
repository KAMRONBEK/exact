//! A development build of an app beside the released one (`variants` in app.json).

use crate::mobile::{common::Fixture, linux_bootstrap};
use crate::Scratch;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

const SOURCE: &[u8] = b"api notes:
  url \"{env:API_URL}\"
  source first() -> string:
    get \"/first\"
component App:
  state draft = \"\" persist
  resource note = notes.first() else empty()
  action save:
    draft = note
  view:
    column:
      text draft
      button \"Save\" press=save
";

const HOSTS: [&str; 5] = ["ios", "macos", "android", "linux", "web"];

fn manifest() -> Value {
    json!({
        "app": { "id": "org.example.notes", "name": "Notes" },
        "name": "Notes",
        "id": "/notes",
        "host": {
            "ios": { "bundleId": "org.example.notes-ios" },
            "android": { "applicationId": "org.example.notes_android" }
        },
        "start_url": "/",
        "icons": [{ "src": "assets/icon.svg", "type": "image/svg+xml" }],
        "env": ["API_URL"],
        "protocol_handlers": [{ "protocol": "notes", "url": "/?u=%s" }],
        "variants": {
            "dev": {
                "idSuffix": ".dev",
                "name": "Notes Dev",
                "env": { "API_URL": "https://staging.example/v1" }
            }
        }
    })
}

const ICON: &[u8] =
    b"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 8 8\"><path d=\"M0 0h8v8z\"/></svg>";

/// Only the command process can choose a variant for all its readers.
fn exact(app: &Path, args: &[&str]) -> (bool, Value) {
    exact_with("", app, args)
}

/// [`exact`] with `variant` in the environment and an empty standard input.
fn exact_with(variant: &str, app: &Path, args: &[&str]) -> (bool, Value) {
    let out = Command::new(env!("CARGO_BIN_EXE_exact"))
        .args(args)
        .arg("--json")
        .current_dir(app)
        .env("EXACT_VARIANT", variant)
        .output()
        .unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    let json = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{args:?}: {e}: {text}"));
    (out.status.success(), json)
}

const HI: &[u8] = b"component App:\n  view:\n    text \"Hi\"\n";
const PLAIN: &[u8] = br#"{"app":{"id":"org.example.notes","name":"Notes"}}"#;

fn notes(source: &[u8]) -> Scratch {
    Scratch::new(&[
        ("app.contract", source),
        ("app.json", manifest().to_string().as_bytes()),
        (".env", b"API_URL=https://notes.example/v1"),
        ("assets/icon.svg", ICON),
    ])
}

/// Each host reads the same app in the two environments that the builds inherit.
#[test]
fn a_variant_is_another_app_on_every_host() {
    const CHILD: &str = "EXACT_TEST_VARIANT_CHILD";
    if std::env::var_os(CHILD).is_some() {
        identities::linux_data_and_compiled_plans();
        identities::windows_data();
        identities::apple_keychain_and_extensions();
        identities::android_package();
        return;
    }
    for variant in ["", "dev"] {
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "--nocapture"])
            .arg("variants::a_variant_is_another_app_on_every_host")
            .env(CHILD, "1")
            .env("EXACT_VARIANT", variant)
            .status()
            .unwrap();
        assert!(status.success(), "EXACT_VARIANT={variant}");
    }
}

mod identities {
    use super::*;

    fn build() -> (Scratch, &'static str, &'static str) {
        match std::env::var("EXACT_VARIANT").as_deref() {
            Ok("dev") => (notes(SOURCE), ".dev", "Notes Dev"),
            _ => (notes(SOURCE), "", "Notes"),
        }
    }

    pub fn linux_data_and_compiled_plans() {
        let (app, suffix, name) = build();
        let id = format!("org.example.notes{suffix}");
        let source = app.0.join("app.contract");
        for host in HOSTS {
            let contract::PortCompiled::Ordinary(plan, _) =
                contract::compile_path_ported_for_target(&source, host).unwrap()
            else {
                panic!("a collection")
            };
            assert_eq!(plan.app_id, id, "{host}");
            let staging = format!("{plan:?}").contains("https://staging.example/v1/first");
            assert_eq!(staging, suffix == ".dev", "{host}");
            if host == "linux" {
                let linux = exact_linux_api::describe(&app.0, &plan, false).unwrap();
                assert_eq!(linux.name, name);
                let data = exact_linux_api::app_dir(&app.0, &linux.id, linux.dev);
                assert_eq!(data, app.0.join("apps").join(&id));
            }
        }
    }

    pub fn windows_data() {
        let (app, suffix, _) = build();
        let windows = exact_windows_api::describe(&app.0, false).unwrap();
        let data = app.0.join(format!("Exact/apps/org.example.notes{suffix}"));
        assert_eq!(windows.data_dir(&app.0), data);
    }

    pub fn apple_keychain_and_extensions() {
        use exact_apple_stamp::{
            plist::{declared_bundle_id, Entitlements},
            SdkTarget,
        };
        let (app, suffix, name) = build();
        let mac = exact_macos::MacosAppConfig::load(&app.0).unwrap();
        assert_eq!(mac.name, name);
        assert_eq!(mac.url_schemes, [format!("notes{suffix}")]);
        // The Keychain implementation needs a POSIX clock.
        #[cfg(unix)]
        assert_eq!(
            exact_apple_keychain::kept_service(&mac.bundle_id),
            format!("org.example.notes{suffix}/exact.secrets")
        );
        let manifest = contract::Manifest::read(&app.0).unwrap();
        let ios = declared_bundle_id(&manifest).unwrap();
        let signed = Entitlements::new(&manifest, ios, SdkTarget::Device, false, false, false);
        let id = format!("org.example.notes-ios{suffix}");
        assert_eq!(
            signed.widget_extension(&manifest).bundle_id(),
            format!("{id}.widgets")
        );
        assert_eq!(
            signed.share_extension(&manifest).bundle_id(),
            format!("{id}.share")
        );
    }

    pub fn android_package() {
        let (app, suffix, name) = build();
        let settings = || exact_android_tool::hybrid_settings(&app.0, false);
        let android = settings().unwrap();
        assert_eq!(
            android.split(':').nth(1).unwrap(),
            format!("org.example.notes_android{suffix}")
        );
        assert!(android.ends_with(name));
        if suffix.is_empty() {
            return;
        }
        // The last settings read before exact dev android installs a rebuilt APK.
        let path = app.0.join("app.json");
        for edited in [
            br#"{"app":{"id":"org.example.notes","name":"Notes"},"variants":{}}"#.as_slice(),
            PLAIN,
        ] {
            std::fs::write(&path, edited).unwrap();
            let why = settings().unwrap_err();
            assert!(why.contains("app.json declares no variant `dev`"), "{why}");
        }
        std::fs::remove_file(path).unwrap();
        assert!(settings().is_err());
        assert!(exact_macos::MacosAppConfig::load(&app.0).is_err());
    }
}

#[test]
fn both_builds_of_a_page_stand_beside_each_other() {
    let dir = notes(SOURCE);
    let built = |args: &[&str]| {
        let (passed, out) = exact(&dir.0, args);
        assert!(passed, "{out}");
        PathBuf::from(out["result"]["bundle"].as_str().unwrap())
    };
    let identity = |bundle: &Path| {
        let assets = std::fs::read_dir(bundle.join("assets")).unwrap();
        let mut files = assets.map(|entry| entry.unwrap().path());
        let page = files.find(|path| path.extension().is_some_and(|e| e == "webmanifest"));
        let page: Value = serde_json::from_slice(&std::fs::read(page.unwrap()).unwrap()).unwrap();
        (page["id"].clone(), page["name"].clone())
    };
    let dev = built(&["build", "web", "--variant", "dev"]);
    let app = built(&["build", "web"]);
    // The second build leaves the first in place.
    assert_eq!(
        identity(&dev),
        (json!("/notes?variant=dev"), json!("Notes Dev"))
    );
    assert_eq!(identity(&app), (json!("/notes"), json!("Notes")));

    let before = files_of(&app);
    for (bundle, id) in [(&app, "org.example.notes"), (&dev, "org.example.notes.dev")] {
        let page = std::fs::read_to_string(bundle.join("index.html")).unwrap();
        assert!(page.contains(&format!("exact:persist:v1:{id}:")), "{id}");
    }
    let mut json = manifest();
    json.as_object_mut().unwrap().remove("variants");
    std::fs::write(dir.0.join("app.json"), json.to_string()).unwrap();
    assert!(
        before == files_of(&built(&["build", "web"])),
        "the key changed the released app"
    );
}

/// What a build contains. `provenance.json` is a receipt with a digest of the sources.
fn files_of(bundle: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    let mut folders = vec![bundle.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if !path.ends_with("provenance.json") {
                files.insert(path.clone(), std::fs::read(path).unwrap());
            }
        }
    }
    files
}

#[test]
fn a_variant_that_no_one_declared_starts_nothing() {
    let dir = Scratch::new(&[("app.contract", HI), ("app.json", PLAIN)]);
    for verb in [
        &["build", "web"][..],
        &["dev", "web", "--once"],
        &["check", "app.contract"],
    ] {
        let (passed, out) = exact(&dir.0, &[verb, &["--variant", "dev"]].concat());
        assert!(!passed, "{verb:?}");
        let refusal = &out["findings"][0]["message"];
        assert_eq!(refusal, "app.json declares no variant `dev`", "{verb:?}");
    }
    assert!(!dir.0.join(".exact").exists());
}

#[test]
fn the_environment_chooses_a_variant_only_for_commands_about_an_app() {
    let dir = Scratch::new(&[
        ("plain/app.contract", HI),
        ("plain/app.json", PLAIN),
        ("lone/app.contract", HI),
        ("app/app.contract", HI),
        ("app/app.json", manifest().to_string().as_bytes()),
    ]);
    // These verbs have no `--variant`, and `verify` has no host.
    for args in [&["push"][..], &["verify"], &["open", "/"]] {
        let (passed, out) = exact_with("dev", &dir.0.join("plain"), args);
        let refusal = &out["findings"][0]["message"];
        assert!(!passed, "{args:?}");
        assert_eq!(refusal, "app.json declares no variant `dev`", "{args:?}");
    }
    let (_, out) = exact_with("dev", &dir.0, &["test", "plain"]);
    let refusal = &out["findings"][0]["message"];
    assert_eq!(refusal, "app.json declares no variant `dev`");
    let lone = dir.0.join("lone");
    for args in [
        &["check", "--grammar-textmate"][..],
        &["check", "--grammar-treesitter"],
        &["check", "app.contract"],
    ] {
        let (passed, out) = exact_with("dev", &lone, args);
        assert!(passed, "{args:?}: {out}");
    }
    let (passed, out) = exact_with("dev", &lone, &["build", "web"]);
    assert!(!passed, "{out}");
    // Here the word is the text to type.
    let (_, out) = exact(&lone, &["type", "field", "--text", "--variant"]);
    assert_eq!(out["verb"], "type");
    // An editor checks its buffer from the folder above the app.
    let buffer = ["check", "--stdin", "--stdin-as", "app/app.contract"];
    let (_, out) = exact(&dir.0, &[&buffer[..], &["--variant", "dev"]].concat());
    assert!(!out.to_string().contains("declares no variant"), "{out}");
}

#[test]
fn a_windows_build_of_a_variant_has_a_folder_of_its_own() {
    let dir = notes(HI);
    let program = |args: &[&str]| {
        let (passed, out) = exact(&dir.0, &[&["build", "windows", "--plan"], args].concat());
        assert!(passed, "{out}");
        let path = PathBuf::from(out["result"]["product_path"].as_str().unwrap());
        path.strip_prefix(&dir.0).unwrap().to_owned()
    };
    let folder = Path::new("target/exact-windows");
    assert_eq!(program(&[]), folder.join("build/Notes/Notes.exe"));
    assert_eq!(
        program(&["--variant", "dev"]),
        folder.join("build-dev/Notes Dev/Notes Dev.exe")
    );
}

#[test]
fn a_store_package_keeps_the_identity_of_its_approved_input() {
    let dir = notes(HI);
    let digest = "a".repeat(64);
    let approved = ["--store-input", "input", "--expect", &digest];
    let build = ["build", "ios", "--release", "--profile", "app-store"];
    let export = ["--from-export", "export", "--eas", "eas.json"];
    for args in [
        [&build[..], &approved].concat(),
        [&["release", "ios"], &approved[..]].concat(),
        [&["release", "android", "--expect", &digest], &export[..]].concat(),
    ] {
        let refused = |variant| {
            let (passed, out) = exact_with(variant, &dir.0, &args);
            assert!(!passed, "{args:?}");
            let message = out["findings"][0]["message"].as_str().unwrap();
            message.contains("identity of its approved input")
        };
        assert!(refused("dev"), "{args:?}");
        assert!(!refused(""), "{args:?}");
    }
}

/// Each build takes updates from a stream of its own, so that neither installs one of the other.
#[cfg(target_os = "linux")]
#[test]
fn a_variant_refuses_the_update_stream_of_the_app() {
    let app = json!({
        "app": { "id": "test.app", "name": "Example" },
        "host": { "linux": { "updates": { "mode": "nextLaunch" } } },
        "variants": { "dev": { "idSuffix": ".dev", "name": "Example Dev" } }
    })
    .to_string();
    let plan = |variant: &[&str], streams: crate::Files| {
        let mut files = vec![("app.contract", HI), ("app.json", app.as_bytes())];
        files.extend(streams);
        let dir = Scratch::new(&files);
        let line = [&["build", "linux", "--release", "--plan"], variant].concat();
        let (passed, out) = exact(&dir.0, &line);
        (
            passed,
            out["result"]["host"]["updates"]["domain"].clone(),
            out,
        )
    };
    let (base, own) = (
        stream("test.app", 7, "linux"),
        stream("test.app.dev", 8, "linux"),
    );
    let (base, own) = (base.as_bytes(), own.as_bytes());
    let dev = &["--variant", "dev"][..];

    let (passed, domain, out) = plan(&[], &[("delivery.json", base)]);
    assert!(passed && domain == "test.app", "{out}");
    let (passed, domain, out) = plan(dev, &[("delivery.json", base), ("delivery.dev.json", own)]);
    assert!(passed && domain == "test.app.dev", "{out}");
    let (passed, _, out) = plan(dev, &[("delivery.json", base), ("delivery.dev.json", base)]);
    assert!(
        !passed && out.to_string().contains("test.app.dev, the id"),
        "{out}"
    );
    // A variant without a stream of its own takes no updates.
    let (passed, domain, out) = plan(dev, &[("delivery.json", base)]);
    assert!(passed && domain.is_null(), "{out}");
}

#[test]
fn a_bundle_override_cannot_undo_a_variant() {
    let dir = notes(HI);
    for args in [&["build", "macos", "--plan"][..], &["dev", "ios", "--once"]] {
        let both = ["--bundle-id", "org.example.notes", "--variant", "dev"];
        let (passed, out) = exact(&dir.0, &[args, &both].concat());
        assert!(!passed && out.to_string().contains("idSuffix"), "{out}");
    }
}

fn stream(domain: &str, seed: u8, target: &str) -> String {
    use ring::signature::{Ed25519KeyPair, KeyPair};
    let mut f = Fixture::new();
    f.root.domain = domain.into();
    f.key = Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap();
    for role in [&mut f.root.root, &mut f.root.targets, &mut f.root.timestamp] {
        let key = &mut role.keys[0];
        key.public_key = f.key.public_key().as_ref().try_into().unwrap();
        key.key_id = exact_trust::key_id(&key.public_key);
    }
    let mut boot = linux_bootstrap(&mut f);
    boot["target"] = json!(target);
    boot.to_string()
}

#[test]
fn signed_updates_require_distinct_domains_and_keys() {
    let released = stream("org.example.notes", 7, "web");
    let dev = stream("org.example.notes.dev", 8, "web");
    let shared = stream("org.example.notes", 8, "web");
    let dir = notes(HI);
    // The domain is reserved even before the variant has its own signed file.
    std::fs::write(dir.0.join("delivery.json"), &dev).unwrap();
    let (passed, out) = exact(&dir.0, &["build", "web"]);
    assert!(
        !passed && out.to_string().contains("delivery.dev.json"),
        "{out}"
    );
    std::fs::write(dir.0.join("delivery.dev.json"), &dev).unwrap();
    for (root, expected) in [(&released, true), (&dev, false), (&shared, false)] {
        std::fs::write(dir.0.join("delivery.json"), root).unwrap();
        let (passed, out) = exact(&dir.0, &["build", "web"]);
        assert_eq!(passed, expected, "{out}");
        if !passed {
            assert!(out.to_string().contains("delivery.dev.json"), "{out}");
        }
        let (passed, out) = exact_with("dev", &dir.0, &["build", "web"]);
        assert_eq!(passed, expected, "{out}");
    }
}

/// Signed updates cannot replace the Rust code of live queries. A variant has its own file.
#[cfg(target_os = "macos")]
#[test]
fn live_rust_queries_refuse_the_delivery_file_of_their_own_variant() {
    let source = b"component App:\n  resource count = articles(1) as shape number\n  view:\n    text count.toString()\n";
    let manifest = json!({
        "app": { "id": "org.example.live", "name": "Live" },
        "rust": { "module": { "package": "sample-logic" } },
        "variants": { "dev": { "idSuffix": ".dev", "name": "Live Dev" } }
    })
    .to_string();
    for (variant, file, id, refused) in [
        ("", "delivery.json", "org.example.live", true),
        ("dev", "delivery.dev.json", "org.example.live.dev", true),
        ("", "delivery.dev.json", "org.example.live.dev", false),
        ("dev", "delivery.json", "org.example.live", false),
    ] {
        let updates = stream(id, 8, "ios-arm64");
        let mut files = super::authored::live_files(source, manifest.as_bytes());
        files.push((file, updates.as_bytes()));
        let dir = Scratch::new(&files);
        let (passed, out) = exact_with(variant, &dir.0, &["check", "ios"]);
        assert_eq!(passed, !refused, "{variant} {file}: {out}");
        let why = format!("needs a build without {file}");
        assert_eq!(out.to_string().contains(&why), refused, "{variant}: {out}");
    }
}

/// An update for a shipped Mac app carries the build that `EXACT_VARIANT` chooses.
#[test]
fn a_mac_update_goes_only_to_the_build_it_was_made_from() {
    let dir = notes(HI);
    for (name, id, seed) in [("app", "", 7), ("dev", ".dev", 8)] {
        let own = stream(&format!("org.example.notes{id}"), seed, "macos-arm64");
        let mut shipped: Value = serde_json::from_str(&own).unwrap();
        shipped["linked_capabilities"] = json!(["host.macos.v1"]);
        let file = if id.is_empty() {
            "delivery.json"
        } else {
            "delivery.dev.json"
        };
        std::fs::write(dir.0.join(file), own).unwrap();
        std::fs::write(
            dir.0.join(format!("{name}-shipped.json")),
            shipped.to_string(),
        )
        .unwrap();
    }
    for (variant, against) in [("", "app"), ("dev", "dev"), ("", "dev"), ("dev", "app")] {
        let own = (variant == "dev") == (against == "dev");
        // On a Mac the matching update goes on to a build.
        if own && cfg!(target_os = "macos") {
            continue;
        }
        let shipped = format!("{against}-shipped.json");
        let line = ["push", "macos", "--against", &shipped, "--check"];
        let (passed, out) = exact_with(variant, &dir.0, &line);
        let why = out["findings"][0]["message"].as_str().unwrap();
        assert!(!passed);
        let other = why.contains("EXACT_VARIANT");
        assert_eq!(other, !own, "{variant:?} against {against}: {why}");
        assert_eq!(why.contains("on macOS"), own, "{why}");
    }
}

/// The page that people have open outlives the declaration, but not a mistake elsewhere.
#[test]
fn exact_dev_keeps_the_last_page_while_its_variant_is_undeclared() {
    use std::io::{BufRead, BufReader, Read, Write};
    struct Running(std::process::Child);
    impl Drop for Running {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let dir = notes(HI);
    let mut dev = Running(
        Command::new(env!("CARGO_BIN_EXE_exact"))
            .args(["dev", "web", "--variant", "dev", "--port", "0"])
            .arg("--no-interactive")
            .current_dir(&dir.0)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let (send, lines) = std::sync::mpsc::channel();
    let stderr = dev.0.stderr.take().unwrap();
    std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            let _ = send.send(line);
        }
    });
    let wait = |text: &str| loop {
        let line = lines.recv_timeout(std::time::Duration::from_secs(60));
        let line = line.unwrap_or_else(|e| panic!("{e}: {text}"));
        if line.contains(text) {
            return line;
        }
    };
    let serving = wait("serving http://");
    let host = serving.split("http://").nth(1).unwrap();
    let host = host.trim_end_matches('/').to_owned();
    let shown = || {
        let mut page = std::net::TcpStream::connect(&host).unwrap();
        let ask = "GET /__exact_dev/version HTTP/1.1";
        write!(page, "{ask}\r\nHost: {host}\r\nConnection: close\r\n\r\n").unwrap();
        let mut answer = String::new();
        page.read_to_string(&mut answer).unwrap();
        answer.split("\r\n\r\n").nth(1).unwrap().to_owned()
    };
    wait("built (");
    let good = shown();

    let file = dir.0.join("app.json");
    std::fs::write(&file, PLAIN).unwrap();
    wait("app.json declares no variant `dev`");
    assert_eq!(shown(), good);

    let mut mistaken = manifest();
    mistaken["display"] = json!("sideways");
    std::fs::write(&file, mistaken.to_string()).unwrap();
    wait("display");
    assert_ne!(shown(), good, "the page shows the mistake");

    std::fs::write(&file, manifest().to_string()).unwrap();
    wait("built (");
}

#[test]
fn policy_warning_renews_the_selected_variant() {
    let app = notes(HI);
    let dev = stream("org.example.notes.dev", 8, "macos-arm64");
    std::fs::write(app.0.join("delivery.dev.json"), dev).unwrap();
    let (ok, out) = exact_with("dev", &app.0, &["push", "--check"]);
    let warning = &out["findings"][0];
    assert!(
        ok && warning["actual"] == "delivery.dev.json"
            && warning["message"]
                .as_str()
                .unwrap()
                .contains("exact keys renew delivery.dev.json")
            && !warning.to_string().contains("delivery.json"),
        "{out}"
    );
}

fn ios_stream_app() -> Scratch {
    let app = json!({
        "app": {"id": "org.example.notes", "name": "Notes"},
        "packages": ["local/recorder"],
        "variants": {"dev": {"idSuffix": ".dev", "name": "Notes Dev"}}
    });
    Scratch::new(&[
        ("app.json", app.to_string().as_bytes()),
        (
            "app.contract",
            br#"type Note = { id: string }
collection notes: Note key id origin:
  order (id)
component App:
  resource title = heading() as shape string else empty()
  view:
    column:
      text title
      list virtualized=true height=180 estimated-item-height=40:
        for note in notes:
          row height=40:
            text note.id
"#,
        ),
        (
            "modules/recorder/module.contract",
            b"module:\n  stream titles: string lossless(2)\n",
        ),
        ("modules/recorder/ios/Recorder.swift", b""),
        (
            "app.ts",
            br#"import { titles } from "local/recorder"
export async function* heading() {
  for await (const title of titles()) yield title
}
"#,
        ),
    ])
}

#[test]
fn ios_collection_streams_check_only_the_selected_delivery_file() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let dir = ios_stream_app();
    let selected = dir.0.join("delivery.dev.json");
    std::fs::write(&selected, stream("org.example.notes.dev", 7, "ios")).unwrap();
    let check = || exact_with("dev", &dir.0, &["check", "ios"]);
    let plan = || {
        exact_with(
            "dev",
            &dir.0,
            &["build", "ios", "--plan", "--sdk", "simulator"],
        )
    };
    let refused = [check(), plan()];
    std::fs::remove_file(selected).unwrap();
    std::fs::write(
        dir.0.join("delivery.json"),
        stream("org.example.notes", 8, "ios"),
    )
    .unwrap();
    let accepted = [check(), plan()];
    for (ok, out) in refused {
        assert!(
            !ok && out.to_string().contains("delivery.dev.json"),
            "{out}"
        );
    }
    for (ok, out) in accepted {
        assert!(ok, "{out}");
    }
}

fn ios_check_and_plan(dir: &Scratch, refusal: Option<&str>) {
    for args in [
        &["check", "ios"][..],
        &["build", "ios", "--plan", "--sdk", "simulator"],
    ] {
        let (ok, out) = exact_with("", &dir.0, args);
        assert_eq!(ok, refusal.is_none(), "{args:?} {refusal:?}: {out}");
        if let Some(name) = refusal {
            assert!(out.to_string().contains(name), "{args:?} {name}: {out}");
        } else {
            let bundle = &out["result"]["bundle_requirements"]["org.example.notes"];
            assert_eq!(bundle["grants"], json!([]), "{out}");
        }
    }
}

#[test]
fn ios_account_refuses_a_direct_module_stream_by_name() {
    let dir = ios_stream_app();
    let page = dir.0.join("app.contract");
    let source = std::fs::read_to_string(&page).unwrap()
        .replace("type Note", "use titles from \"local/recorder\"\ntype Account = { state: string, subject: string, error: string }\ntype Note")
        .replace("component App:", "  partition account keep-sealed\ncomponent App:\n  resource account = exactAccount() as shape Account")
        .replace("heading()", "titles()");
    std::fs::write(page, source).unwrap();
    std::fs::remove_file(dir.0.join("app.ts")).unwrap();
    let manifest = dir.0.join("app.json");
    let mut app: Value = serde_json::from_slice(&std::fs::read(&manifest).unwrap()).unwrap();
    app["auth"] = json!({
        "kind":"oauth2-pkce", "issuer":"http://127.0.0.1:8787",
        "authorizationEndpoint":"http://127.0.0.1:8787/oauth/authorize",
        "tokenEndpoint":"http://127.0.0.1:8787/oauth/token", "clientId":"notes",
        "scopes":["openid","profile"], "callback":"org.example.notes:/oauth", "secret":"auth.access_token"
    });
    std::fs::write(manifest, app.to_string()).unwrap();
    ios_check_and_plan(&dir, Some("titles"));
}

#[test]
fn ios_collection_checks_only_bundled_stream_scripts() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    for (feature, imports, call) in [
        ("exact:secrets", "import { read } from \"exact:secrets\"\nexport const grants = \"secret.keep notes.data\"", "await read(\"notes.data\")"),
        ("net.fetch", "import { fetch } from \"exact:http\"\nexport const grants = \"net.fetch https://api.example.test\"", "await fetch(\"https://api.example.test\")"),
        ("exact:app", "import { twice } from \"exact:app\"", "twice(2)"),
        ("delivery.json", "", ""),
    ] {
        let dir = ios_stream_app();
        let ts = dir.0.join("app.ts");
        let script = std::fs::read_to_string(&ts).unwrap().replace("  for await", &format!("  {call}\n  for await"));
        std::fs::write(ts, format!("{imports}\n{script}")).unwrap();
        if feature == "delivery.json" {
            std::fs::write(dir.0.join(feature), stream("org.example.notes", 8, "ios")).unwrap();
        }
        ios_check_and_plan(&dir, Some(feature));
        let rust = dir.0.join("app.rs");
        let code = r#"#[derive(Default)]
struct Notes;
exact_app::export!(Notes: caption; twice);
fn twice(x: f64) -> f64 { x * 2.0 }
impl Notes {
    async fn caption(&self) -> Result<String, exact_app::Error> { Ok(String::new()) }
}"#;
        let page = dir.0.join("app.contract");
        let source = std::fs::read_to_string(&page).unwrap();
        std::fs::write(&page, source.replace("  view:", "  resource label = caption() as shape string else empty()\n  view:").replace("text title", "text title\n      text label")).unwrap();
        std::fs::write(&rust, code).unwrap();
        ios_check_and_plan(&dir, Some(feature));
        std::fs::write(page, source.replace("heading()", "caption()")).unwrap();
        ios_check_and_plan(&dir, None);
    }
}
