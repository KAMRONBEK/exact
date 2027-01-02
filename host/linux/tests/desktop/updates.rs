use super::*;
use exact_delivery::encode_hex;
use serde_json::json;

#[allow(dead_code)]
#[path = "../../../../delivery/tests/common/mod.rs"]
pub(super) mod common;
use common::{blob, Fixture, NOW};

fn bytes(id: &str, text: &str, dev: bool) -> Vec<u8> {
    bytes_from_source(
        id,
        text,
        dev,
        &format!("component App:\n  view:\n    text \"{text}\"\n"),
    )
}

pub(in crate::desktop) fn bytes_from_source(
    id: &str,
    text: &str,
    dev: bool,
    source: &str,
) -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    std::fs::write(
        path.join("app.json"),
        json!({"app":{"id":id,"name":text}}).to_string(),
    )
    .unwrap();
    let entry = path.join("app.contract");
    std::fs::write(&entry, source).unwrap();
    let plan = contract::compile_path(&entry).unwrap();
    let app = api::describe(path, &plan, dev).unwrap();
    api::encode_update(&app, &plan).unwrap()
}

/// A release of an app that takes updates at its next launch.
pub(in crate::desktop) fn updated_bytes(source: &str) -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    let manifest = json!({"app":{"id":"test.app","name":"Board"}}).to_string();
    std::fs::write(dir.path().join("app.json"), manifest).unwrap();
    let plan = contract::compile(source).unwrap();
    let app = api::delivery::updated_product(dir.path(), &plan, None).unwrap();
    api::encode_update(&app, &plan).unwrap()
}

/// Sign and install an update for the next launch.
pub(in crate::desktop) fn renew(f: &Fixture, install: &Installation, data: &[u8]) -> ReleaseId {
    install
        .install_at(&signed(f, 1, data), data, || Some(NOW))
        .unwrap()
}

pub(super) fn bootstrap(f: &Fixture) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "domain":f.root.domain, "channel":f.root.channel,
        "origin":"https://example.invalid", "root_version":1,
        "root_text":String::from_utf8(f.bootstrap().root_bytes).unwrap(),
        "target":f.envelope.target,"runtime_abi":1,
        "plan_format":exact_plan::FORMAT_VERSION,"schema_version":1,
        "embedded_bundle_id":f.envelope.embedded_bundle_id,
    }))
    .unwrap()
}

pub(in crate::desktop) fn app(
    provider: api::Provider,
    contents: Vec<u8>,
) -> (Fixture, Installation) {
    let (f, install) = opened(provider, contents, None);
    (f, install.unwrap())
}

/// Install the app of `contents`, with its compiled `library`, and open it.
pub(in crate::desktop) fn opened(
    provider: api::Provider,
    contents: Vec<u8>,
    library: Option<&Path>,
) -> (Fixture, Result<Installation, String>) {
    let mut f = Fixture::new();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(f.dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    f.envelope.target = provider.protocol();
    f.envelope.runtime_abi = 1;
    f.envelope.plan_format = exact_plan::FORMAT_VERSION;
    f.envelope.grants.clear();
    f.envelope.linked_capabilities.clear();
    f.envelope.embedded_bundle_id = encode_hex(blob(&contents).sha256);
    std::fs::write(f.embedded.directory.join("app.exact"), &contents).unwrap();
    #[cfg(feature = "signed-live")]
    if provider == api::Provider::Live {
        std::fs::write(f.embedded.directory.join("evolution.json"), EVOLUTION).unwrap();
    }
    if let Some(library) = library {
        let file = f.embedded.directory.join(library.file_name().unwrap());
        std::fs::copy(library, file).unwrap();
    }
    let instance = Installation::open(
        &bootstrap(&f),
        blob(&contents),
        &f.embedded.directory,
        f.dir.path(),
    );
    (f, instance)
}

/// Save what [`reopened`] needs in another process.
#[cfg(all(feature = "script-actor", feature = "tray"))]
pub(in crate::desktop) fn keep(f: &Fixture) -> std::path::PathBuf {
    std::fs::write(f.embedded.directory.join("delivery.json"), bootstrap(f)).unwrap();
    f.dir.path().to_owned()
}

#[cfg(all(feature = "script-actor", feature = "tray"))]
pub(in crate::desktop) fn reopened(dir: &std::path::Path) -> Installation {
    let embedded = dir.join("embedded");
    let read = |name| std::fs::read(embedded.join(name)).unwrap();
    let receipt = blob(&read("app.exact"));
    Installation::open(&read("delivery.json"), receipt, &embedded, dir).unwrap()
}

fn plain() -> (Fixture, Installation) {
    app(api::Provider::Plain, bytes("test.app", "First", false))
}

fn signed(f: &Fixture, seq: u64, data: &[u8]) -> Vec<u8> {
    metadata(f, seq, &[("app.exact", data)])
}

pub(super) fn metadata(f: &Fixture, seq: u64, assets: &[(&str, &[u8])]) -> Vec<u8> {
    let signed = f.signed(seq, &f.manifest(assets));
    serde_json::to_vec(&SignedUpdateMetadata {
        root_chain: Vec::new(),
        timestamp: Some(String::from_utf8(signed.timestamp).unwrap()),
        targets: String::from_utf8(signed.targets).unwrap(),
        manifest: String::from_utf8(signed.manifest).unwrap(),
    })
    .unwrap()
}

#[test]
fn seeded_signed_gtk_only_compatible_content_reaches_the_next_opening() {
    let (f, install) = plain();
    let old = install.launch().unwrap();
    let data = bytes("test.app", "Second", false);
    let update = signed(&f, 1, &data);
    let release = install.install_at(&update, &data, || Some(NOW)).unwrap();
    assert_eq!(old.active_release(), ActiveRelease::Embedded);
    assert_ne!(old.open_asset("app.exact").unwrap(), data);
    let mut current = install.launch().unwrap();
    assert_eq!(current.active_release(), ActiveRelease::Staged(release));
    assert_eq!(current.open_asset("app.exact").unwrap(), data);
    assert!(install.launch().is_err());
    current.mark_first_pixel(0).unwrap();
    current.mark_healthy(30_000).unwrap();
    current.mark_clean_exit().unwrap();
    drop(current);
    for (i, bad) in [
        bytes("wrong.app", "Third", false),
        bytes("test.app", "Dev", true),
        vec![0; 42],
    ]
    .iter()
    .enumerate()
    {
        let metadata = signed(&f, 2 + i as u64, bad);
        assert!(install.install_at(&metadata, bad, || Some(NOW)).is_err());
        let mut h = install.launch().unwrap();
        assert_eq!(h.active_release(), ActiveRelease::Staged(release));
        h.mark_clean_exit().unwrap();
    }
}

#[cfg(all(feature = "commands", feature = "origin"))]
#[test]
#[ignore = "requires a GTK display"]
fn seeded_before_unload_keeps_the_window_of_a_signed_release() {
    use crate::desktop::close_tests::{window_tests::use_guard, GUARD};
    layers::tests::in_app(
        "updates::tests::seeded_before_unload_keeps_the_window_of_a_signed_release",
        contract::compile(GUARD).unwrap(),
        use_guard(),
        |_, _| {
            let data = bytes_from_source("test.app", "Draft", false, GUARD);
            app(api::Provider::Plain, data).1.run()
        },
    );
}

#[test]
fn seeded_an_update_cannot_add_reports_to_a_program_without_their_reader() {
    let source = |report: &str| {
        let text = format!(
            r#"component App:
  collect:
    saving: bool = any
  action leave:
    if saving:
      preventDefault()
  view:
    column beforeunload=leave:
      Editor()
component Editor:
{report}  view:
    text "Draft"
"#
        );
        bytes_from_source("test.app", "Draft", false, &text)
    };
    let (f, install) = app(api::Provider::Plain, source(""));
    let held = select(&f, &install, 1, &source(""));
    let reports = source("  report:\n    saving = true\n");
    let missing = option_env!("EXACT_DESKTOP_REPORTS") == Some("0");
    let meta = signed(&f, 2, &reports);
    let installed = install.install_at(&meta, &reports, || Some(NOW));
    let opened = install.mounted(&reports, held);
    for refusal in [
        installed.err().map(|e| e.detail),
        opened.err().map(|e| e.to_string()),
    ] {
        assert_eq!(refusal.is_some(), missing, "{refusal:?}");
        assert!(refusal.is_none_or(|e| e.contains("mounted report reader")));
    }
    // The link checked the installed plan, so its launch does not look for reports again.
    assert!(install.mounted(&reports, ActiveRelease::Embedded).is_ok());
}

pub(in crate::desktop) fn select(
    f: &Fixture,
    install: &Installation,
    seq: u64,
    data: &[u8],
) -> ActiveRelease {
    let meta = signed(f, seq, data);
    ActiveRelease::Staged(install.install_at(&meta, data, || Some(NOW)).unwrap())
}

fn finish(mut session: HostSession, paint: bool, stable: bool, clean: bool) {
    use health::Event;
    use std::time::Duration;
    let (tx, rx) = mpsc::channel();
    let start = Instant::now();
    let deadline = start + Duration::from_millis(exact_delivery::host::STABILITY_MS);
    if paint {
        tx.send(Event::First(start, futures_channel::mpsc::unbounded().0))
            .unwrap();
    }
    let end = if stable {
        tx.send(Event::Stable(deadline)).unwrap();
        deadline
    } else {
        deadline - Duration::from_millis(1)
    };
    tx.send(Event::End(end, clean)).unwrap();
    drop(tx);
    health::observe(
        &mut session,
        rx,
        #[cfg(feature = "signed-network")]
        None,
    )
    .unwrap();
}

#[test]
fn seeded_signed_gtk_remembers_the_healthy_release_and_ignores_retired_paint() {
    let (f, install) = plain();
    let a = select(&f, &install, 1, &bytes("test.app", "A", false));
    finish(install.launch().unwrap(), true, true, true);
    let old = install.launch().unwrap();
    let b = select(&f, &install, 2, &bytes("test.app", "B", false));
    let first = install.launch().unwrap();
    assert_eq!(first.active_release(), b);
    finish(old, true, true, true);
    finish(first, true, false, false);
    let recovered = install.launch().unwrap();
    assert_eq!(recovered.active_release(), a);
    finish(recovered, true, false, true);
}

#[test]
fn seeded_signed_gtk_two_failed_starts_recover_but_clean_close_resets_the_count() {
    let (f, install) = plain();
    let a = select(&f, &install, 1, &bytes("test.app", "A", false));
    drop(install.launch().unwrap());
    finish(install.launch().unwrap(), false, false, true);
    finish(install.launch().unwrap(), false, false, false);
    let retry = install.launch().unwrap();
    assert_eq!(retry.active_release(), a);
    drop(retry);
    let recovered = install.launch().unwrap();
    assert_eq!(recovered.active_release(), ActiveRelease::Embedded);
}

fn facts_package(version: &str, build: &str) -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::write(
        root.join("app.json"),
        r#"{"app":{"id":"test.app","name":"Status"}}"#,
    )
    .unwrap();
    let entry = root.join("app.contract");
    std::fs::write(
        &entry,
        r#"type Release = { version: string, buildNumber: string, seq: number, stream: string }
component App:
  resource status = exactDelivery() as shape Release
  view:
    text status.version
"#,
    )
    .unwrap();
    let plan = contract::compile_path(&entry).unwrap();
    let release = api::delivery::Release {
        version,
        build_number: Some(build),
    };
    let app = api::delivery::product(root, &plan, false, Some(release)).unwrap();
    api::encode_update(&app, &plan).unwrap()
}

#[test]
fn seeded_signed_gtk_rejects_changed_identity_expiry_and_damaged_assets() {
    let data = facts_package("2.1", "009");
    let (f, install) = app(api::Provider::Facts, data.clone());
    let original = install.launch().unwrap();
    let meta = signed(&f, 1, &data);
    assert!(install.install_at(&meta, &data, || Some(NOW + 11)).is_err());
    let mut damaged = data.clone();
    damaged[1] ^= 1;
    assert!(install.install_at(&meta, &damaged, || Some(NOW)).is_err());
    assert_eq!(
        install.launch().unwrap().active_release(),
        ActiveRelease::Embedded
    );
    let release = select(&f, &install, 2, &data);
    for (seq, bad) in [
        (3, facts_package("3.0", "009")),
        (4, facts_package("2.1", "010")),
    ] {
        assert!(install
            .install_at(&signed(&f, seq, &bad), &bad, || Some(NOW))
            .is_err());
    }
    let next = install.launch().unwrap();
    assert_eq!(next.active_release(), release);
    let old = install.load(&original).unwrap().facts;
    assert_eq!(old.seq, 0);
    let current = install.load(&next).unwrap().facts;
    assert_eq!(current.seq, 2);
    assert_eq!(current.version, "2.1");
    assert_eq!(current.build_number, "009");
    assert_eq!(current.stream, format!("stable/{}", f.envelope.target));
    std::fs::write(f.embedded.directory.join("app.exact"), damaged).unwrap();
    assert!(Installation::open(
        &bootstrap(&f),
        blob(&data),
        &f.embedded.directory,
        f.dir.path()
    )
    .is_err());
}

#[test]
fn seeded_signed_gtk_reserves_zero_for_embedded_and_requires_the_installed_signer() {
    let (f, install) = plain();
    let data = bytes("test.app", "Data", false);
    let zero = signed(&f, 0, &data);
    assert!(install.install_at(&zero, &data, || Some(NOW)).is_err());
    let mut other = Fixture::new();
    other.envelope = f.envelope.clone();
    other.key = ring::signature::Ed25519KeyPair::from_seed_unchecked(&[8; 32]).unwrap();
    assert!(install
        .install_at(&signed(&other, 1, &data), &data, || Some(NOW))
        .is_err());
    assert_eq!(
        install.launch().unwrap().active_release(),
        ActiveRelease::Embedded
    );
}

#[cfg(feature = "signed-live")]
#[path = "handoff.rs"]
pub(in crate::desktop) mod handoff;

#[cfg(feature = "signed-network")]
mod discovery;

#[test]
fn seeded_entry_rejection_preserves_the_selected_attempt_and_its_recovery() {
    let (f, mut install) = plain();
    let entry = LaunchUrl::split(&["--url".into(), "/board".into()])
        .unwrap()
        .0;
    let routed = bytes_from_source(
        "test.app",
        "Board",
        false,
        r#"routes nav:
  home "/":
    details "/board"
component App:
  view:
    column:
      text (top(nav).name == "home" ? "Home" : "Board")
"#,
    );
    let a = select(&f, &install, 1, &routed);
    install.entry = entry.clone();
    let first = install.launch().unwrap();
    assert_eq!(first.active_release(), a);
    finish(first, true, true, true);
    let b = select(&f, &install, 2, &bytes("test.app", "Next", false));
    let file = install.config.store_root.join("record.json");
    let record = || std::fs::read(&file).unwrap();
    for _ in 0..2 {
        let before = record();
        assert!(install.launch().is_err());
        assert_eq!(record(), before);
        install.entry = LaunchUrl::default();
        let attempt = install.launch().unwrap();
        assert_eq!(attempt.active_release(), b);
        drop(attempt);
        install.entry = entry.clone();
    }
    let fallback = install.launch().unwrap();
    assert_eq!(fallback.active_release(), a);
    assert_eq!(fallback.open_asset(ASSET).unwrap(), routed);
    finish(fallback, true, true, true);
}

#[test]
fn seeded_entry_rechecks_selection_after_the_host_reads_the_pinned_plan() {
    let (f, install) = plain();
    let initial = bytes("test.app", "First update", false);
    select(&f, &install, 1, &initial);
    let mut successor = None;
    let result = HostSession::launch_admitting(
        install.config.clone(),
        PriorTermination::Unknown,
        |generation| {
            let mut opened = Vec::new();
            generation
                .open_asset(ASSET)
                .unwrap()
                .read_to_end(&mut opened)
                .unwrap();
            assert_eq!(opened, initial);
            successor = Some(select(
                &f,
                &install,
                2,
                &bytes("test.app", "Second update", false),
            ));
            true
        },
    );
    assert!(matches!(result, Err(exact_delivery::Error::StaleRelease)));
    let replacement = install.launch().unwrap();
    assert_eq!(replacement.active_release(), successor.unwrap());
    finish(replacement, true, true, true);
}

#[cfg(feature = "app-code")]
#[test]
fn seeded_signed_gtk_app_code_accepts_ui_updates_and_refuses_code_change() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::write(
        root.join("app.json"),
        r#"{"app":{"id":"test.app","name":"AppCodeUpd"}}"#,
    )
    .unwrap();
    let lib_bytes = b"fake-compiled-so-v1";
    let lib_file = root.join(api::app_code::FILE);
    std::fs::write(&lib_file, lib_bytes).unwrap();
    let pack = |label: &str, rs_body: &str| {
        std::fs::write(
            root.join("app.contract"),
            format!(
                "component App:\n  resource g = greeting() as shape string\n  view:\n    column:\n      text \"{label}\"\n      text g\n"
            ),
        )
        .unwrap();
        std::fs::write(root.join("app.rs"), rs_body).unwrap();
        let plan = contract::compile_path(&root.join("app.contract")).unwrap();
        let mut meta = api::app_code::AppCode::new(false, vec!["greeting".into()]);
        meta.seal(&lib_file).unwrap();
        let app = api::app_code::describe(root, &plan, false, meta).unwrap();
        let bytes = api::encode_update(&app, &plan).unwrap();
        let manifest: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(root.join("app.json")).unwrap()).unwrap();
        let digest = exact_library_build::delivery_digest(
            root,
            exact_library_build::Host::Linux,
            &plan,
            &manifest,
        )
        .unwrap()
        .unwrap();
        (bytes, digest)
    };
    let rs_v1 = r#"use exact_app::Error;
#[derive(Default)]
struct App;
exact_app::export!(App: greeting);
impl App {
    async fn greeting(&self) -> Result<String, Error> { Ok("hi v1".into()) }
}
"#;
    let (v1_bytes, digest1) = pack("First UI", rs_v1);
    let mut f = Fixture::new();
    std::fs::set_permissions(f.dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    f.envelope.target = api::Provider::AppCode.protocol();
    f.envelope.runtime_abi = 1;
    f.envelope.plan_format = exact_plan::FORMAT_VERSION;
    f.envelope.grants.clear();
    f.envelope.linked_capabilities = [format!("{}{digest1}", exact_delivery::LINUX_APP_CODE)]
        .into_iter()
        .collect();
    f.envelope.embedded_bundle_id = encode_hex(blob(&v1_bytes).sha256);
    std::fs::write(f.embedded.directory.join("app.exact"), &v1_bytes).unwrap();
    std::fs::write(f.embedded.directory.join(api::app_code::FILE), lib_bytes).unwrap();

    let boot = serde_json::to_vec(&json!({
        "domain": f.root.domain, "channel": f.root.channel,
        "origin": "https://example.invalid", "root_version": 1,
        "root_text": String::from_utf8(f.bootstrap().root_bytes).unwrap(),
        "target": f.envelope.target, "runtime_abi": 1,
        "plan_format": exact_plan::FORMAT_VERSION, "schema_version": 1,
        "linked_capabilities": f.envelope.linked_capabilities,
        "embedded_bundle_id": f.envelope.embedded_bundle_id,
    }))
    .unwrap();
    let install =
        Installation::open(&boot, blob(&v1_bytes), &f.embedded.directory, f.dir.path()).unwrap();

    // Tampering with on-disk libexact_app_code.so is refused at inspect time.
    std::fs::write(f.embedded.directory.join(api::app_code::FILE), b"tampered").unwrap();
    assert!(
        Installation::open(&boot, blob(&v1_bytes), &f.embedded.directory, f.dir.path()).is_err()
    );
    std::fs::write(f.embedded.directory.join(api::app_code::FILE), lib_bytes).unwrap();

    // Contract-UI-only edit keeps the identical compiled app-code digest -> accepted!
    let (v2_bytes, digest2) = pack("Second UI", rs_v1);
    assert_eq!(digest1, digest2);
    let mut m2 = f.manifest(&[("app.exact", &v2_bytes)]);
    m2.linked_capabilities = [format!("{}{digest2}", exact_delivery::LINUX_APP_CODE)]
        .into_iter()
        .collect();
    let s2 = f.signed(1, &m2);
    let meta2 = serde_json::to_vec(&SignedUpdateMetadata {
        root_chain: Vec::new(),
        timestamp: Some(String::from_utf8(s2.timestamp).unwrap()),
        targets: String::from_utf8(s2.targets).unwrap(),
        manifest: String::from_utf8(s2.manifest).unwrap(),
    })
    .unwrap();
    let rel = install.install_at(&meta2, &v2_bytes, || Some(NOW)).unwrap();
    let mut launched = install.launch().unwrap();
    assert_eq!(launched.active_release(), ActiveRelease::Staged(rel));
    launched.mark_clean_exit().unwrap();
    drop(launched);

    // Editing app.rs changes the digest -> refused by exact-delivery (LLP 1172.014 E7)!
    let (v3_bytes, digest3) = pack("Second UI", &rs_v1.replace("hi v1", "hi v2"));
    assert_ne!(digest1, digest3);
    let mut m3 = f.manifest(&[("app.exact", &v3_bytes)]);
    m3.linked_capabilities = [format!("{}{digest3}", exact_delivery::LINUX_APP_CODE)]
        .into_iter()
        .collect();
    let s3 = f.signed(2, &m3);
    let meta3 = serde_json::to_vec(&SignedUpdateMetadata {
        root_chain: Vec::new(),
        timestamp: Some(String::from_utf8(s3.timestamp).unwrap()),
        targets: String::from_utf8(s3.targets).unwrap(),
        manifest: String::from_utf8(s3.manifest).unwrap(),
    })
    .unwrap();
    let err = install
        .install_at(&meta3, &v3_bytes, || Some(NOW))
        .unwrap_err();
    assert!(
        err.detail
            .contains("compiled app code, which only a new binary can change"),
        "{}",
        err.detail
    );
}

/// The copy that runs has the name and does not answer. Delivery goes back to an earlier update,
/// whose one failed start stays as it was: two would leave this update too.
#[test]
#[cfg(all(feature = "script-actor", feature = "tray"))]
#[ignore = "requires a GTK display and a session bus"]
fn a_launch_that_cannot_hand_over_changes_no_count_of_failed_starts() {
    use crate::desktop::script::actor::tests::{released, with_status_item};
    let plain = with_status_item().replace(" -exact-menu=\"status\"", "");
    let [plain, item] = [plain, with_status_item()].map(|source| released(&source).unwrap());
    let (f, install) = app(api::Provider::ScriptActor, plain.clone());
    let directory = keep(&f);
    let healthy = select(&f, &install, 1, &item);
    finish(install.launch().unwrap(), true, true, true);
    let _running = tray::Launches::first(&LaunchUrl::default()).unwrap();
    select(&f, &install, 2, &plain);
    for _ in 0..3 {
        finish(install.launch().unwrap(), false, false, false);
    }
    let error = reopened(&directory).run().unwrap_err();
    assert!(error.contains("does not answer"), "{error}");
    let next = install.launch().unwrap();
    assert_eq!(next.active_release(), healthy);
    finish(next, false, false, false);
    let next = install.launch().unwrap();
    assert_eq!(next.active_release(), ActiveRelease::Embedded);
}

/// Every presenter that can open an app with `dataActor` refuses it without the client.
#[test]
#[cfg(all(
    feature = "documents",
    feature = "app-code",
    feature = "data-actor",
    not(feature = "script-actor")
))]
#[ignore = "requires the feature exact-linux-api/data-actor"]
fn a_presenter_without_the_client_refuses_data_actor() {
    use crate::data_actor::tests::{module, TALK};
    let root = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| std::fs::write(root.path().join(name), text).unwrap();
    let sources = ["live", "reply", "more", "hold"];
    let manifest = json!({
        "app": { "id": "test.app", "name": "Talk" },
        "dataActor": { "scope": "session-reset", "sources": sources }
    });
    write("app.json", &manifest.to_string());
    write("app.ts", "export {};");
    write("app.contract", CLIENT);
    let plan = contract::compile_path(&root.path().join("app.contract")).unwrap();
    let origin = "wss://127.0.0.1:9";
    let script = TALK.replace("ws://ADDRESS", origin);
    let module = module(&script, &[format!("net.websocket {origin}")], &[]);
    let app = api::script::describe(root.path(), &plan, false, module);
    let app = app.map_err(String::from).unwrap();
    let package = api::encode_update(&app, &plan).unwrap();
    let install = opened(app.provider(&plan), package, None).1;
    let entry = LaunchUrl::default;
    let errors = [
        install.err().unwrap(),
        documents::open::<false>(app.clone(), plan.clone(), entry(), false).unwrap_err(),
        documents::open_app_code::<false, false>(app, plan, entry(), false).unwrap_err(),
    ];
    assert_eq!(errors, [api::CLIENT_REPAIR; 3]);
}

#[cfg(all(
    feature = "documents",
    feature = "app-code",
    feature = "data-actor",
    not(feature = "script-actor")
))]
const CLIENT: &str = r#"component App:
  resource line = live() as shape string else empty()
  mutation told as shape string
  mutation other as shape string
  mutation more as shape string
  mutation held as shape string
  action ask:
    send told = reply()
    send other = plain()
    send more = more()
    send held = hold()
  view:
    column:
      button "Ask" press=ask
      text line
"#;

/// A release of an app whose app.rs answers `greeting()`, and its plan.
#[cfg(feature = "app-code")]
fn greeting(root: &Path, title: &str) -> exact_plan::Plan {
    let manifest = json!({"app":{"id":"test.app","name":"Greeting"}}).to_string();
    std::fs::write(root.join("app.json"), manifest).unwrap();
    let source = format!("component App:\n  resource hello = greeting() as shape string else empty()\n  view:\n    column:\n      text \"{title}\"\n      text hello\n");
    std::fs::write(root.join("app.contract"), source).unwrap();
    contract::compile_path(&root.join("app.contract")).unwrap()
}

#[cfg(all(feature = "app-code", feature = "commands"))]
#[test]
#[ignore = "requires Xvfb with xdotool and no window manager"]
fn an_update_shows_the_answers_of_compiled_code() {
    use layers::tests::{alone, Hand};
    let hand = async {
        let hand = Hand::opened("After").await;
        hand.shows("Hello from app.rs").await;
        hand.0.close();
    };
    let name = "updates::tests::an_update_shows_the_answers_of_compiled_code";
    alone(name, hand, |_| {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let plan = greeting(root, "Before");
        std::fs::write(root.join("app.rs"), app_code::tests::GREETER).unwrap();
        let (code, (_, library)) = app_code::tests::built(root, &plan)?;
        let release = |plan: &exact_plan::Plan| {
            let app = api::app_code::describe(root, plan, false, code.clone())?;
            api::encode_update(&app, plan)
        };
        let (f, install) = opened(api::Provider::AppCode, release(&plan)?, Some(&library));
        let install = install?;
        renew(&f, &install, &release(&greeting(root, "After"))?);
        install.run()
    });
}

/// The program cannot send the requests of app.rs, so it takes neither the app nor an update.
#[cfg(all(feature = "app-code", not(feature = "app-code-http")))]
#[test]
fn a_presenter_refuses_compiled_code_that_it_cannot_run() {
    let dir = tempfile::tempdir().unwrap();
    let plan = greeting(dir.path(), "Before");
    let library = dir.path().join(api::app_code::FILE);
    std::fs::write(&library, b"compiled").unwrap();
    let mut code = api::app_code::AppCode::new(true, vec!["greeting".into()]);
    code.seal(&library).unwrap();
    let app = api::app_code::describe(dir.path(), &plan, false, code).unwrap();
    let release = api::encode_update(&app, &plan).unwrap();
    let (_, install) = opened(api::Provider::AppCodeHttp, release, Some(&library));
    let error = install.err().unwrap();
    assert!(error.contains("`desktop-app-code-http`"), "{error}");
}

/// Damage the drawings once they are parsed. Only the parsed ones can open the window.
#[cfg(feature = "commands")]
#[test]
#[ignore = "requires Xvfb with xdotool and no window manager"]
fn the_windows_of_a_release_take_its_parsed_drawings() {
    use layers::tests::{alone, Hand};
    let hand = async { Hand::opened("Drawn").await.0.close() };
    let name = "updates::tests::the_windows_of_a_release_take_its_parsed_drawings";
    alone(name, hand, |_| {
        let source = "component App:\n  view:\n    column:\n      svg viewBox=\"0 0 8 8\" width=8 height=8:\n        rect width=8 height=8\n      text \"Drawn\"\n";
        let data = bytes_from_source("test.app", "Drawn", false, source);
        let mut content = decode(&data, api::Provider::Plain, "test.app")?;
        assert_eq!(content.app.vectors.len(), 1);
        content
            .app
            .vectors
            .values_mut()
            .for_each(|drawing| *drawing = Default::default());
        let release = Release {
            witness: None,
            catalogue: content.catalogue,
        };
        let (app, plan, entry) = (content.app, content.plan, LaunchUrl::default());
        windows::run_as::<false, _>(app, plan, entry, false, Some(release), |_| Ok(()))
    });
}
