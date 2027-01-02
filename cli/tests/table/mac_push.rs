use super::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::process::Command;
use std::time::{Duration, Instant};

struct Running(std::process::Child);
impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Answers one waiting request and returns its path.
fn serve_one(
    listener: &TcpListener,
    files: &BTreeMap<String, Vec<u8>>,
    corrupt: bool,
) -> Option<String> {
    if let Ok((mut stream, _)) = listener.accept() {
        stream.set_nonblocking(false).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut line = String::new();
        BufReader::new(&stream).read_line(&mut line).unwrap();
        let path = line.split_whitespace().nth(1).unwrap();
        let data = &files[path];
        let mut bytes = data.clone();
        if corrupt && line.contains("/blobs/") && !bytes.is_empty() {
            bytes[0] ^= 1;
        }
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            bytes.len()
        )
        .unwrap();
        stream.write_all(&bytes).unwrap();
        return Some(path.to_owned());
    }
    std::thread::sleep(Duration::from_millis(50));
    None
}

/// A published release that the release key of root 1 signed with a sequence root 1 does not open.
fn beyond_the_range(dir: &std::path::Path, root: &exact_trust::RootMetadata) -> Vec<u8> {
    use exact_trust::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};
    let manifest = json!({
        "target":"macos-arm64", "runtime_abi":1, "plan_format":7, "grants":[],
        "linked_capabilities":[], "schema":{"min_read":1, "max_read":1, "writes":1}, "assets":{}
    })
    .to_string();
    let targets = serialize_targets(&TargetsMetadata {
        domain: root.domain.clone(),
        channel: root.channel.clone(),
        sequence: 3 << 40,
        issued_at: root.issued_at,
        expires_at: root.issued_at + 3600,
        target: "macos-arm64".into(),
        commit: "stolen".into(),
        manifest_sha256: sha256_bytes(manifest.as_bytes()),
        manifest_bytes: manifest.len() as u64,
        core_sha256: None,
        qualification_sha256: None,
    });
    let key = fs::read(dir.join("private/release/targets.pk8")).unwrap();
    let key = Ed25519KeyPair::from_pkcs8(&key).unwrap();
    let signature = SignatureEntry {
        key_id: key_id(key.public_key().as_ref().try_into().unwrap()),
        signature: key.sign(targets.as_bytes()).as_ref().try_into().unwrap(),
    };
    let targets = encode_envelope(&targets, &[signature]);
    json!({"root_chain":[], "targets":targets, "manifest":manifest})
        .to_string()
        .into_bytes()
}

/// The first sequence of root 2, whose release keys are new.
const FIRST: u64 = 2 << 40;

#[test]
#[ignore = "builds Mac releases and runs the installed app against a loopback origin"]
fn mac_push() {
    let app = Scratch::new(&[]);
    let dir = &app.0;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let id = format!("org.example.push{}", std::process::id());
    let config = json!({
        "domain":id, "channel":"direct", "target":"macos-arm64",
        "origin": format!("http://{}/update.json", listener.local_addr().unwrap()),
        "runtime_abi":1, "plan_format":7, "schema_version":1, "targets_seq_floor":1
    });
    fs::write(dir.join("config.json"), config.to_string()).unwrap();
    let manifest = json!({"app":{"id":id, "name":"Reader"},
        "host":{"macos":{"updates":{"expressions":"any"}}}});
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
    fs::create_dir(dir.join("assets")).unwrap();
    let edit = |label: &str, value: u32, attribute: &str| {
        let photo = fs::File::create(dir.join("assets/mark.png")).unwrap();
        png::Encoder::new(photo, value, 1)
            .write_header()
            .unwrap()
            .write_image_data(&vec![0; value as usize])
            .unwrap();
        fs::write(
            dir.join("app.ts"),
            format!("export function answer(): number {{ return {value}; }}"),
        )
        .unwrap();
        fs::write(
            dir.join("app.contract"),
            format!(
                r#"type Release = {{ refusedReason: string, refusedSeq: number, staged: bool }}
component App:
  resource release = exactDelivery() as shape Release
  resource reply = answer() as shape number
  state width = 0
  action loaded(e: ImageLoadEvent):
    width = e.naturalWidth
  view:
    column:
      image "assets/mark.png" width=24 height=24 alt="" load=loaded
      if width > 0:
        text `Picture ${{width}}` testId="mark"
      if release.refusedReason == "content" && release.refusedSeq == {FIRST}:
        text `Refused ${{release.refusedReason}} ${{release.refusedSeq}}` testId="refusal"
      if release.refusedReason == "incompatible" && release.refusedSeq == {FIRST}:
        text `Incompatible ${{release.refusedSeq}}` testId="incompatible"
      if release.staged:
        text `Selected ${{release.refusedReason}}-${{release.refusedSeq}}` testId="selected"
      if current(reply):
        text `{label} ${{reply}}` testId="answer"{attribute}
"#
            ),
        )
        .unwrap();
    };
    let run = |line: &str, pass: bool| {
        let args = line
            .split_whitespace()
            .map(String::from)
            .collect::<Vec<_>>();
        let out = exact_cli::run(&args, dir);
        assert_eq!(
            out.verdict == Verdict::Pass,
            pass,
            "{line}: {:?}",
            out.findings
        );
        if pass {
            let op = exact_cli::operation(out.verb.as_deref().unwrap()).unwrap();
            let errors = validate(&exact_cli::schema::output(op), &json!(out));
            assert!(errors.is_empty(), "{errors:?}");
        }
        out
    };
    run("keys config.json --out private --signed-head", true);
    fs::copy(dir.join("private/delivery.json"), dir.join("delivery.json")).unwrap();
    edit("Before", 1, "");
    run("build macos --release --out installed", true);
    let bundle = dir.join("installed/Reader.app");
    let resources = bundle.join("Contents/Resources");
    let file = resources.join("delivery.json");
    let mut shipped: exact_delivery::DeliveryBootstrap =
        serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    let reader = exact_delivery::prepare::MAC_PICTURES;
    assert!(shipped.linked_capabilities.remove(reader));
    fs::write(&file, serde_json::to_vec(&shipped).unwrap()).unwrap();
    edit("Text only", 1, "");
    run("push macos --against installed/Reader.app --keys private/release --commit text --out legacy", true);
    let update: Value =
        serde_json::from_slice(&fs::read(dir.join("legacy/update.json")).unwrap()).unwrap();
    let text: exact_delivery::BundleManifest =
        serde_json::from_str(update["manifest"].as_str().unwrap()).unwrap();
    assert!(!text.assets.contains_key("assets/mark.png"));
    assert!(!text.linked_capabilities.contains(reader));
    let mark = dir.join("assets/mark.png");
    let mut png = fs::read(&mark).unwrap();
    png[0] ^= 1;
    fs::write(mark, png).unwrap();
    let refusal = run("push macos --against installed/Reader.app --check", false);
    let why = format!("{:?}", refusal.findings);
    assert!(
        why.contains("assets/mark.png") && why.contains(reader),
        "{why}"
    );
    shipped.linked_capabilities.insert(reader.into());
    // Date the shipped root 91 days back before signing the app. The host and
    // publisher then see the same expired root without setting the machine clock.
    let old = signing::expired_first_root(dir);
    shipped.root_text = old.root_text;
    let (_, first_root) = exact_trust::parse_root(shipped.root_text.as_bytes()).unwrap();
    let installed = serde_json::to_vec(&shipped).unwrap();
    fs::write(&file, &installed).unwrap();
    assert!(Command::new("/usr/bin/python3")
        .args(["-IB", "tests/build_ios/development.py", "delivery"])
        .arg(&bundle)
        .status()
        .unwrap()
        .success());
    let renew = |options: &str| {
        run(
            &format!("keys renew delivery.json --keys private {options}"),
            true,
        );
        fs::copy(dir.join("private/delivery.json"), dir.join("delivery.json")).unwrap();
    };
    renew("--new-release-keys");
    let mut incomplete: Value = serde_json::from_slice(&installed).unwrap();
    incomplete
        .as_object_mut()
        .unwrap()
        .remove("linked_capabilities");
    fs::write(dir.join("missing.json"), incomplete.to_string()).unwrap();
    let refusal = run("push macos --against missing.json --check", false);
    assert!(
        format!("{:?}", refusal.findings).contains("linked_capabilities"),
        "{refusal:?}"
    );

    let head = dir.join("origin/update.json");
    let publish = |sequence: u64, against: &str| {
        run(
            &format!(
                "push macos --against {against} --keys private/release \
                 --commit release-{sequence} --out origin"
            ),
            true,
        );
        let published = fs::read(&head).unwrap();
        let update: Value = serde_json::from_slice(&published).unwrap();
        assert!(update["timestamp"].is_null());
        let (_, targets) =
            exact_trust::parse_targets(update["targets"].as_str().unwrap().as_bytes()).unwrap();
        assert_eq!(targets.sequence, sequence);
        assert_eq!(
            targets.expires_at - targets.issued_at,
            exact_trust::DEFAULT_SIGNED_HEAD_MAX_AGE
        );
        let release: exact_delivery::BundleManifest =
            serde_json::from_str(update["manifest"].as_str().unwrap()).unwrap();
        let mut files = BTreeMap::from([("/update.json".to_owned(), published)]);
        for name in ["app.ibc", "vectors.bin", "plan.bin", "assets/mark.png"] {
            let blob = *release
                .assets
                .get(name)
                .unwrap_or_else(|| panic!("missing {name}"));
            let file = format!("blobs/{}", exact_delivery::encode_hex(blob.sha256));
            let bytes = fs::read(dir.join("origin").join(&file)).unwrap();
            exact_delivery::verify_blob(&bytes[..], blob).unwrap();
            files.insert(format!("/{file}"), bytes);
        }
        files
    };
    edit("Overflow", 2, r#" margin-top="-33.333%""#);
    let refused = run("push macos --against installed/Reader.app --check", false);
    let why = format!("{:?}", refused.findings);
    assert!(why.contains("margin-top") && why.contains("Text"), "{why}");

    // Sign for a different release that has this calculation in its math table.
    edit("Unlinked", 2, r#" padding-top="calc(33.333% + 8px)""#);
    let refused = run("push macos --against installed/Reader.app --check", false);
    let why = format!("{:?}", refused.findings);
    assert!(why.contains("padding-top") && why.contains("Text"), "{why}");
    run("build macos --release --out other", true);
    fs::create_dir_all(dir.join("origin/blobs")).unwrap();
    fs::write(&head, beyond_the_range(dir, &first_root)).unwrap();
    let unlinked = publish(FIRST, "other/Reader.app");
    assert_eq!(
        fs::read(resources.join("delivery.json")).unwrap(),
        installed
    );
    let launch = |name: &str, script: &str| {
        let mut cmd = Command::new(bundle.join("Contents/MacOS/Reader"));
        cmd.env("HOME", dir)
            .env("CFFIXED_USER_HOME", dir)
            .args([
                "--exact-background",
                "--exact-script",
                script,
                "--exact-probe",
            ])
            .arg(dir.join(name));
        cmd
    };
    let read = |name: &str| {
        fs::read(dir.join(name))
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
    };
    listener.set_nonblocking(true).unwrap();
    let serve = |files: &BTreeMap<String, Vec<u8>>, name: &str, script: &str, corrupt: bool| {
        let log = fs::File::create(dir.join(format!("{name}.log"))).unwrap();
        let mut app = Running(launch(name, script).stderr(log).spawn().unwrap());
        let deadline = Instant::now() + Duration::from_secs(30);
        while read(name).is_none() {
            assert!(
                app.0.try_wait().unwrap().is_none(),
                "{name} exited before the probe"
            );
            assert!(Instant::now() < deadline, "{name} timed out");
            serve_one(&listener, files, corrupt);
        }
        let probe = read(name).unwrap();
        assert_eq!(probe["script"]["missed"], json!([]), "{probe}");
        probe["texts"].clone()
    };
    let failed = serve(&unlinked, "failed", "wait-for:refusal:15000", true);
    assert!(
        failed
            .as_array()
            .unwrap()
            .contains(&json!(format!("Refused content {FIRST}"))),
        "{failed}"
    );
    let first = serve(
        &unlinked,
        "first",
        "wait-for:incompatible:15000;wait-for:answer:10000",
        false,
    );
    assert!(
        first
            .as_array()
            .unwrap()
            .contains(&json!(format!("Incompatible {FIRST}"))),
        "{first}"
    );
    assert!(first.as_array().unwrap().contains(&json!("Before 1")));
    assert!(!first.to_string().contains("Selected"), "{first}");
    edit("After", 3, r#" padding-top="env(safe-area-inset-top)""#);
    let mut fixed = manifest.clone();
    fixed["host"]["macos"] = json!({});
    fs::write(dir.join("app.json"), fixed.to_string()).unwrap();
    let mismatch = run("push macos --against installed/Reader.app --check", false);
    let why = format!("{:?}", mismatch.findings);
    assert!(why.contains("expression code"), "{why}");
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
    let check = || {
        run(
            "push macos --check --against installed/Reader.app --keys private/release --out origin",
            true,
        );
    };
    check();
    let earlier = dir.join("earlier");
    fs::create_dir(&earlier).unwrap();
    fs::copy(resources.join("plan.bin"), earlier.join("plan.bin")).unwrap();
    let reader = exact_delivery::prepare::MAC_PICTURES;
    assert!(shipped.linked_capabilities.remove(reader));
    fs::write(
        earlier.join("delivery.json"),
        serde_json::to_vec(&shipped).unwrap(),
    )
    .unwrap();
    let refused = run("push macos --against earlier/delivery.json --check", false);
    let why = format!("{:?}", refused.findings);
    assert!(
        why.contains("assets/mark.png") && why.contains(reader),
        "{why}"
    );
    let valid = publish(FIRST + 1, "installed/Reader.app");
    let published = fs::read(&head).unwrap();
    let restored = serve(
        &valid,
        "restored",
        "wait-for:answer:10000;wait-for:selected:15000",
        false,
    );
    let log = fs::read_to_string(dir.join("first.log")).unwrap();
    assert!(
        log.contains("style.value-unlinked") && log.contains("padding-top") && log.contains("Text"),
        "{log}"
    );
    assert!(
        restored.as_array().unwrap().contains(&json!("Before 1")),
        "{restored}"
    );
    let offline = |name: &str, expected: &str| {
        assert!(launch(name, "wait-for:answer:10000;wait-for:mark:10000")
            .arg("--exact-exit-after-probe")
            .status()
            .unwrap()
            .success());
        let probe = read(name).unwrap();
        assert!(
            probe["texts"]
                .as_array()
                .unwrap()
                .contains(&json!("Picture 4")),
            "{probe}"
        );
        assert!(
            probe["texts"]
                .as_array()
                .unwrap()
                .contains(&json!(expected)),
            "{probe}"
        );
    };

    edit("Later", 4, r#" title="Tip""#);
    let refused = run(
        "push --against installed/Reader.app/Contents/Resources/delivery.json \
         --keys private/release --commit fourth --out origin",
        false,
    );
    let reason = format!("{:?}", refused.findings);
    assert!(
        reason.contains("tooltips") && reason.contains("ship a new executable"),
        "{reason}"
    );
    assert_eq!(fs::read(&head).unwrap(), published);
    assert_eq!(
        fs::read_to_string(dir.join("private/release/sequence")).unwrap(),
        (FIRST + 1).to_string()
    );

    renew("");
    edit("Renewed", 4, "");
    check();
    let next = publish(FIRST + 2, "installed/Reader.app");
    let update: Value = serde_json::from_slice(&fs::read(&head).unwrap()).unwrap();
    assert_eq!(update["root_chain"].as_array().unwrap().len(), 2);
    let staged = serve(
        &next,
        "fourth",
        "wait-for:answer:10000;wait-for:selected:15000",
        false,
    );
    assert!(
        staged.as_array().unwrap().contains(&json!("After 3")),
        "{staged}"
    );
    drop(listener);
    offline("second", "Renewed 4");
    offline("third", "Renewed 4");
    assert_eq!(fs::read(file).unwrap(), installed);
}

#[test]
fn relaunch_needs_signed_mac_updates() {
    let files: Files = &[("app.contract", include_bytes!("relaunch.contract"))];
    for command in ["exact check macos", "exact build macos --release"] {
        let (out, _) = run(command, files);
        let why = format!("{:?}", out.findings);
        assert!(
            why.contains("relaunch") && why.contains("delivery.json"),
            "{why}"
        );
    }
}

#[test]
#[ignore = "stages a signed release and cancels a restart in AppKit"]
fn relaunch_after_cancel() {
    restart("stayed");
}

#[test]
#[ignore = "reopens two AppKit windows from an installed release"]
fn relaunch_windows() {
    restart("two windows");
}

#[test]
#[ignore = "checks for an update and reopens two AppKit windows that share a collection"]
fn relaunch_collection() {
    restart("two rooms");
}

fn restart(expected: &str) {
    let (cancel, rooms) = (expected == "stayed", expected == "two rooms");
    let driver: &[u8] = if rooms {
        include_bytes!("RelaunchRooms.swift")
    } else {
        include_bytes!("Relaunch.swift")
    };
    let app = Scratch::new(&[("modules/check/apple/launch/Check.swift", driver)]);
    let dir = &app.0;
    let origin = TcpListener::bind("127.0.0.1:0").unwrap();
    let id = format!(
        "org.example.reader{}.p{}",
        std::process::id(),
        origin.local_addr().unwrap().port()
    );
    fs::write(
        dir.join("config.json"),
        json!({
            "domain":id, "channel":"direct", "target":"macos-arm64",
            "origin":format!("http://{}/update.json", origin.local_addr().unwrap()),
            "runtime_abi":1, "plan_format":7, "schema_version":1, "targets_seq_floor":1
        })
        .to_string(),
    )
    .unwrap();
    fs::write(
        dir.join("app.json"),
        json!({"app":{"id":id,"name":"Reader"},"launch":["check"]}).to_string(),
    )
    .unwrap();
    let run = |line: &str| {
        let args = line
            .split_whitespace()
            .map(String::from)
            .collect::<Vec<_>>();
        let out = exact_cli::run(&args, dir);
        assert_eq!(out.verdict, Verdict::Pass, "{line}: {:?}", out.findings);
    };
    run("keys config.json --out private --signed-head");
    fs::copy(dir.join("private/delivery.json"), dir.join("delivery.json")).unwrap();
    let source = include_str!("relaunch.contract");
    let source = if rooms {
        source
            .replace(
                "component App:",
                "routes nav:\n  home \"/\"\ntype Room = { id: string, title: string }\ncollection rooms: Room key id origin:\n  order (id)\ncomponent App:",
            )
            .replace(
                "  view:",
                "  action another:\n    openWindow(\"/\", reuse=false)\n  action add:\n    write rooms.add(Room(title=\"General\"))\n  action check:\n    deliveryCheck()\n  view:",
            )
            + r#"      button "Another" press=another testId="another"
      button "Add" press=add testId="add"
      button "Check" press=check testId="check"
      text release.checkStatus testId="status"
      list virtualized=true height=200 estimated-item-height=48:
        for room in rooms:
          row height=48:
            text room.title testId="room"
"#
    } else if cancel {
        source
            .replace("    column:", "    column beforeunload=review:")
            .replace(
                "  view:",
                r#"  state stopped = false
  action review:
    preventDefault()
    if stopped:
      close()
    else:
      stopped = true
      cancelClose()
  view:"#,
            )
            + "      if stopped:\n        text \"Stayed\" testId=\"stayed\"\n"
    } else {
        String::from("routes nav:\n  home \"/\":\n    settings \"/settings\"\n    account \"/settings/account\"\n")
            + &source.replace(
                "  view:",
                "  action another:\n    openWindow(\"/\", reuse=false)\n  action account:\n    nav = go(nav, \"/settings/account\")\n  view:",
            )
            + r#"      button "Another" press=another testId="another"
      link "Settings" href="/settings" target="settings" testId="settings"
      button "Account" press=account testId="account"
      text top(nav).url testId="url"
      text release.checkStatus testId="status"
"#
    };
    fs::write(dir.join("app.contract"), &source).unwrap();
    run("check macos");
    run("build macos --release --out installed");
    fs::write(dir.join("app.contract"), source.replace("Before", "After")).unwrap();
    run("push macos --against installed/Reader.app --keys private/release --commit second --out origin");
    let mut files = BTreeMap::from([(
        "/update.json".to_owned(),
        fs::read(dir.join("origin/update.json")).unwrap(),
    )]);
    for blob in fs::read_dir(dir.join("origin/blobs")).unwrap() {
        let blob = blob.unwrap();
        files.insert(
            format!("/blobs/{}", blob.file_name().to_str().unwrap()),
            fs::read(blob.path()).unwrap(),
        );
    }
    let mut child = Running(
        Command::new(dir.join("installed/Reader.app/Contents/MacOS/Reader"))
            .env("HOME", dir)
            .env("CFFIXED_USER_HOME", dir)
            .arg("--exact-background")
            .args(
                rooms
                    .then(|| ["--exact-origin-dir".into(), dir.join("store")])
                    .into_iter()
                    .flatten(),
            )
            .spawn()
            .unwrap(),
    );
    origin.set_nonblocking(true).unwrap();
    let deadline = Instant::now() + Duration::from_secs(75);
    while !dir.join("done").exists() {
        assert!(Instant::now() < deadline, "installed app did not relaunch");
        if let Some(status) = child.0.try_wait().unwrap() {
            assert!(status.success(), "{status}");
        }
        if dir.join("unstaged").exists() {
            serve_one(&origin, &files, false);
        } else {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    assert!(child.0.wait().unwrap().success());
    assert_eq!(fs::read_to_string(dir.join("done")).unwrap(), expected);
}

#[test]
#[ignore = "runs a signed update and two refused starts of an installed Mac collection"]
fn mac_collection_update_keeps_records_through_recovery() {
    let app = Scratch::new(&[]);
    let dir = &app.0;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let id = format!("org.example.rooms{}", std::process::id());
    let config = json!({
        "domain":id, "channel":"direct", "target":"macos-arm64",
        "origin": format!("http://{}/update.json", listener.local_addr().unwrap()),
        "runtime_abi":1, "plan_format":7, "schema_version":1
    });
    fs::write(dir.join("config.json"), config.to_string()).unwrap();
    let manifest = json!({"app":{"id":id, "name":"Rooms"},
        "host":{"macos":{"updates":{"expressions":"any"}}}});
    let edit = |view: &str, script: &str, room: &str, field: &str, detail: &str| {
        fs::write(
            dir.join("app.ts"),
            format!("export function heading(): string {{ return \"{script}\" }}"),
        )
        .unwrap();
        fs::write(
            dir.join("app.contract"),
            format!(
                r#"type Room = {{ id: string, title: string }}
type Release = {{ staged: bool, seq: number, refusedReason: string{field} }}
collection rooms: Room key id origin:
  order (id)
component Rooms:
  resource release = exactDelivery() as shape Release
  resource title = heading() as shape string
  action check:
    deliveryCheck()
  action add:
    write rooms.add(Room(title="{room}"))
  view:
    column:
      text "{view}"
      {detail}
      if release.refusedReason == "incompatible":
        text "Refused" testId="refused"
      if release.staged:
        text "Ready" testId="ready"
      button "Check" press=check testId="check"
      if current(title):
        text title testId="title"
      button "Add room" press=add testId="add"
      list virtualized=true height=200 estimated-item-height=48:
        for room in rooms:
          row height=48:
            text room.title testId=room.title
"#
            ),
        )
        .unwrap();
    };
    let run = |line: &str| {
        let args = line
            .split_whitespace()
            .map(String::from)
            .collect::<Vec<_>>();
        let out = exact_cli::run(&args, dir);
        assert_eq!(out.verdict, Verdict::Pass, "{line}: {:?}", out.findings);
    };
    run("keys config.json --out private");
    fs::copy(dir.join("private/delivery.json"), dir.join("delivery.json")).unwrap();
    edit("Before", "One", "General", "", "text release.refusedReason");
    // An archive without the readers for new expressions stays in the same build cache.
    fs::write(
        dir.join("app.json"),
        json!({"app":{"id":id, "name":"Rooms"}}).to_string(),
    )
    .unwrap();
    run("build macos --release --out installed");
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
    run("build macos --release --out installed");
    let launch = |probe: &str| {
        let mut cmd = Command::new(dir.join("installed/Rooms.app/Contents/MacOS/Rooms"));
        cmd.env("HOME", dir)
            .env("CFFIXED_USER_HOME", dir)
            .args(["--exact-background", "--exact-probe"])
            .arg(dir.join(probe));
        cmd
    };
    let check = |name: &str, expected: &[&str]| {
        let data: Value = serde_json::from_slice(&fs::read(dir.join(name)).unwrap()).unwrap();
        assert_eq!(data["script"]["missed"], json!([]), "{data}");
        for text in expected {
            assert!(
                data["texts"].as_array().unwrap().contains(&json!(text)),
                "{text}: {data}"
            );
        }
    };
    // Sign a release whose bytecode cannot load. Its plan is the shipped one.
    let resources = dir.join("installed/Rooms.app/Contents/Resources");
    let read = |name: &str| fs::read(resources.join(name)).unwrap();
    let shipped: Value = serde_json::from_slice(&read("delivery.json")).unwrap();
    let mut assets: BTreeMap<String, exact_delivery::Blob> =
        serde_json::from_slice(&read("delivery-assets.json")).unwrap();
    let script = b"invalid bytecode";
    let binding = |bytes: &[u8]| exact_delivery::mac_plan_binding("app.ibc", bytes);
    let (old, new) = (binding(&read("app.ibc")), binding(script));
    let hash = new.rsplit('#').next().unwrap().to_owned();
    assets.insert(
        "app.ibc".into(),
        exact_delivery::Blob {
            sha256: exact_trust::sha256_bytes(script),
            bytes: script.len() as u64,
        },
    );
    let mut caps: Vec<_> = shipped["linked_capabilities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|name| name.as_str().unwrap().replace(&old, &new))
        .collect();
    caps.sort();
    let manifest = json!({
        "target": shipped["target"], "plan_format": shipped["plan_format"],
        "runtime_abi": shipped["runtime_abi"], "grants": shipped["grants"],
        "schema": {"min_read":1, "max_read":1, "writes":1},
        "assets": assets, "linked_capabilities": caps,
    })
    .to_string();
    let blobs = dir.join("broken/blobs");
    fs::create_dir_all(&blobs).unwrap();
    for (name, blob) in &assets {
        let data = if name == "app.ibc" {
            script.to_vec()
        } else {
            read(name)
        };
        fs::write(blobs.join(exact_delivery::encode_hex(blob.sha256)), data).unwrap();
    }
    fs::write(dir.join("broken/manifest.json"), &manifest).unwrap();
    let digest = exact_delivery::encode_hex(exact_trust::sha256_bytes(manifest.as_bytes()));
    run(&format!("sign broken/manifest.json --keys private/release --bootstrap installed/Rooms.app/Contents/Resources/delivery.json --sha256 {digest} --sequence 2 --commit broken"));
    // The next one reads a size and the app's version, which the shipped plan does not.
    edit(
        "After",
        "Two",
        "Random",
        ", version: string",
        r#"if release.version != "" && release.seq == 3:
        text formatNumber(release.seq * 2000, "file") testId="size""#,
    );
    run("push macos --against installed/Rooms.app --keys private/release --commit third --sequence 3 --out origin");
    let mut files = BTreeMap::from([(
        "/update.json".into(),
        fs::read(dir.join("broken/update.json")).unwrap(),
    )]);
    for blob in ["broken/blobs", "origin/blobs"]
        .into_iter()
        .flat_map(|folder| fs::read_dir(dir.join(folder)).unwrap())
    {
        let file = blob.unwrap();
        files.insert(
            format!("/blobs/{}", file.file_name().to_str().unwrap()),
            fs::read(file.path()).unwrap(),
        );
    }
    listener.set_nonblocking(true).unwrap();
    let record = dir.join(format!(
        "Library/Application Support/{id}/ExactDelivery/record.json"
    ));
    let mut running = Running(
        launch("installed.json")
            .args([
                "--exact-script",
                "wait-for:title:10000;press:add;wait-for:General:10000;wait-for:refused:20000;press:check;wait-for:ready:20000",
            ])
            .spawn()
            .unwrap(),
    );
    let broken = format!("/blobs/{hash}");
    let deadline = Instant::now() + Duration::from_secs(60);
    while !dir.join("installed.json").is_file() {
        assert!(running.0.try_wait().unwrap().is_none() && Instant::now() < deadline);
        if serve_one(&listener, &files, false).as_ref() == Some(&broken) {
            let next = fs::read(dir.join("origin/update.json")).unwrap();
            files.insert("/update.json".into(), next);
        }
    }
    check("installed.json", &["Before", "One", "General", "Ready"]);
    let boot: Value = serde_json::from_slice(&fs::read(&record).unwrap()).unwrap();
    assert_eq!(boot["a"]["i"], 3, "{boot}");
    drop(running);
    drop(listener);
    let probe = |name: &str, steps: &str, expected: &[&str]| {
        assert!(launch(name)
            .args(["--exact-exit-after-probe", "--exact-script", steps])
            .status()
            .unwrap()
            .success());
        check(name, expected);
    };
    probe(
        "updated.json",
        "wait-for:title:10000;press:add;wait-for:Random:10000;wait-for:size:20000",
        &["After", "6 KB", "Two", "General", "Random"],
    );
    for _ in 0..2 {
        let refused = launch("refused.json")
            .arg("--exact-origin-dir")
            .arg(dir.join("config.json"))
            .output()
            .unwrap();
        let message = String::from_utf8_lossy(&refused.stderr);
        assert!(
            !refused.status.success() && message.contains("origin refusal"),
            "{message}"
        );
    }
    probe(
        "recovered.json",
        "wait-for:title:10000;wait-for:Random:10000",
        &["Before", "One", "General", "Random"],
    );
}
