//! What the Android host relies on in [`Updates`] (LLP 1030.006): the release a launch runs,
//! the files it reads, and when a release is dropped.

#[allow(dead_code)]
#[path = "../../../delivery/tests/common/mod.rs"]
mod common;

use common::{blob, Fixture, Signed};
use exact_android_delivery::Updates;
use exact_delivery::host::{prior_crash, prior_from_boot_id};
use exact_delivery::{encode_hex, Error, PriorTermination};
use ring::signature::Ed25519KeyPair;
use std::time::{SystemTime, UNIX_EPOCH};

const EMBEDDED_CODE: &[u8] = b"embedded bytecode";

struct App {
    fixture: Fixture,
    now: u64,
}

type Files<'a> = &'a [(&'a str, &'a [u8])];

impl App {
    fn new() -> Self {
        let mut fixture = Fixture::new();
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let now = now.as_secs();
        fixture.root.issued_at = now - 10;
        fixture.root.expires_at = now + 3600;
        Self { fixture, now }
    }

    fn launch(&self) -> Updates {
        self.launch_after(PriorTermination::Unknown)
    }

    fn launch_after(&self, prior: PriorTermination) -> Updates {
        let trust = self.fixture.bootstrap();
        let envelope = &self.fixture.envelope;
        let bootstrap = serde_json::json!({
            "domain": trust.domain,
            "channel": trust.channel,
            "origin": "https://updates.example/app/update.json",
            "root_version": trust.root_version,
            "root_text": String::from_utf8(trust.root_bytes).unwrap(),
            "target": envelope.target,
            "runtime_abi": envelope.runtime_abi,
            "plan_format": envelope.plan_format,
            "schema_version": common::SCHEMA,
            "grants": envelope.grants,
            "linked_capabilities": envelope.linked_capabilities,
        });
        let embedded = serde_json::json!({ "app.ibc": blob(EMBEDDED_CODE) });
        Updates::open(
            bootstrap.to_string().as_bytes(),
            embedded.to_string().as_bytes(),
            &self.fixture.dir.path().join("updates"),
            prior,
        )
        .unwrap()
    }

    fn signed(&self, sequence: u64, files: Files) -> Signed {
        let now = self.now;
        self.fixture.signed_with(
            sequence,
            &self.fixture.manifest(files),
            |targets| {
                targets.issued_at = now - 2;
                targets.expires_at = now + 600;
            },
            |timestamp| {
                timestamp.issued_at = now - 1;
                timestamp.expires_at = now + 600;
            },
        )
    }

    /// Writes `bytes` where the host leaves a download and hands them over as `wanted`.
    fn hand_over(
        &self,
        updates: &Updates,
        wanted: &[u8],
        bytes: &[u8],
    ) -> exact_delivery::Result<()> {
        let file = self.fixture.dir.path().join("download");
        std::fs::write(&file, bytes).unwrap();
        updates.blob(&encode_hex(blob(wanted).sha256), &file)
    }

    fn update(&self, updates: &Updates, sequence: u64, files: Files) {
        updates
            .stage(&metadata(&self.signed(sequence, files)))
            .unwrap();
        for (_, bytes) in files {
            self.hand_over(updates, bytes, bytes).unwrap();
        }
        updates.activate().unwrap();
    }
}

fn metadata(signed: &Signed) -> Vec<u8> {
    let text = |bytes: &[u8]| String::from_utf8(bytes.to_vec()).unwrap();
    serde_json::json!({
        "timestamp": text(&signed.timestamp),
        "targets": text(&signed.targets),
        "manifest": text(&signed.manifest),
    })
    .to_string()
    .into_bytes()
}

/// What the host opens for a launch, or `None` when it reads the APK.
fn running(updates: &Updates) -> Option<Vec<Option<Vec<u8>>>> {
    let names = ["app.plan", "app.ibc"].map(str::to_owned);
    updates.files(&names).unwrap()
}

fn pair(plan: &[u8], code: &[u8]) -> Option<Vec<Option<Vec<u8>>>> {
    Some(vec![Some(plan.to_vec()), Some(code.to_vec())])
}

const ONE: Files = &[("app.plan", b"plan one"), ("app.ibc", b"code one")];
const TWO: Files = &[("app.plan", b"plan two"), ("app.ibc", b"code two")];

#[test]
fn an_update_runs_from_the_next_launch_with_both_its_files() {
    let app = App::new();
    let updates = app.launch();
    assert_eq!(running(&updates), None);
    app.update(&updates, 1, ONE);
    assert_eq!(running(&updates), None, "an update never enters a launch");
    drop(updates);

    let updates = app.launch();
    assert_eq!(running(&updates), pair(b"plan one", b"code one"));
    app.update(&updates, 2, TWO);
    assert_eq!(
        running(&updates),
        pair(b"plan one", b"code one"),
        "both files stay those of the release that launched"
    );
}

#[test]
fn a_file_the_update_leaves_out_is_not_taken_from_the_apk() {
    let app = App::new();
    let updates = app.launch();
    app.update(&updates, 1, &[("app.plan", b"plan alone")]);
    drop(updates);
    assert_eq!(
        running(&app.launch()),
        Some(vec![Some(b"plan alone".to_vec()), None])
    );
}

#[test]
fn a_file_already_in_the_apk_is_named_and_not_downloaded() {
    let app = App::new();
    let updates = app.launch();
    let files: Files = &[("app.plan", b"plan one"), ("app.ibc", EMBEDDED_CODE)];
    let missing = updates.stage(&metadata(&app.signed(1, files))).unwrap();
    let line = |bytes: &[u8]| format!("{} {}", encode_hex(blob(bytes).sha256), bytes.len());
    let mut lines: Vec<_> = missing.lines().map(str::to_owned).collect();
    let mut expected = vec![
        line(b"plan one"),
        format!("{} app.ibc", line(EMBEDDED_CODE)),
    ];
    lines.sort();
    expected.sort();
    assert_eq!(lines, expected);
}

/// Signs an envelope's payload again with `key`, still under the name of the trusted key.
fn signed_by(key: &Ed25519KeyPair, envelope: &[u8]) -> Vec<u8> {
    let text = String::from_utf8(envelope.to_vec()).unwrap();
    let (payload, signature) = text.rsplit_once("\n---\n").unwrap();
    let (name, _) = signature.rsplit_once(' ').unwrap();
    let forged = encode_hex_all(key.sign(payload.as_bytes()).as_ref());
    format!("{payload}\n---\n{name} {forged}\n").into_bytes()
}

fn encode_hex_all(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[test]
fn an_update_someone_else_signed_selects_nothing() {
    let mut app = App::new();
    let updates = app.launch();
    let other = Ed25519KeyPair::from_seed_unchecked(&[8; 32]).unwrap();
    let real = app.signed(1, ONE);

    let mut timestamp = app.signed(1, ONE);
    timestamp.timestamp = signed_by(&other, &real.timestamp);
    // The trusted key signs the digest of the forged targets, so only their signature is wrong.
    let mut targets = app.signed(1, ONE);
    targets.targets = signed_by(&other, &real.targets);
    let text = String::from_utf8(real.timestamp.clone()).unwrap();
    let digest = |envelope: &[u8]| encode_hex(blob(envelope).sha256);
    let text = text.replace(&digest(&real.targets), &digest(&targets.targets));
    let payload = text.rsplit_once("\n---\n").unwrap().0;
    targets.timestamp = app.fixture.sign(payload);
    app.fixture.key = other;
    let both = app.signed(1, ONE);

    for (forged, what) in [
        (timestamp, "timestamp"),
        (targets, "targets"),
        (both, "key"),
    ] {
        let refusal = updates.stage(&metadata(&forged));
        assert!(
            matches!(refusal, Err(Error::Trust(_))),
            "{what}: {refusal:?}"
        );
        assert!(updates.activate().is_err(), "{what}: nothing was staged");
    }
    updates.stage(&metadata(&real)).unwrap();
}

#[test]
fn a_changed_file_and_a_missing_file_select_nothing() {
    let app = App::new();
    let updates = app.launch();
    updates.stage(&metadata(&app.signed(1, ONE))).unwrap();
    let refusal = app.hand_over(&updates, b"plan one", b"plan 0ne");
    assert!(matches!(refusal, Err(Error::BlobDigest)), "{refusal:?}");
    let refusal = app.hand_over(&updates, b"plan one", b"plan one and more");
    assert!(matches!(refusal, Err(Error::BlobLength)), "{refusal:?}");
    app.hand_over(&updates, b"plan one", b"plan one").unwrap();
    let refusal = updates.activate();
    assert!(matches!(refusal, Err(Error::MissingBlobs)), "{refusal:?}");
    drop(updates);
    assert_eq!(running(&app.launch()), None);
}

#[test]
fn each_channel_keeps_its_own_updates_and_trust() {
    let mut app = App::new();
    app.update(&app.launch(), 1, ONE);
    app.update(&app.launch(), 2, TWO);
    app.fixture.root.channel = "beta".into();
    let beta = app.launch();
    assert_eq!(running(&beta), None, "no update of the other channel runs");
    app.update(&beta, 1, ONE);
    drop(beta);
    assert_eq!(running(&app.launch()), pair(b"plan one", b"code one"));

    app.fixture.root.channel = "stable".into();
    let stable = app.launch();
    assert_eq!(running(&stable), pair(b"plan two", b"code two"));
    let refusal = stable.stage(&metadata(&app.signed(1, ONE)));
    assert!(matches!(refusal, Err(Error::Trust(_))), "{refusal:?}");
}

#[test]
fn a_refused_release_is_dropped_in_the_same_launch_and_not_selected_again() {
    let app = App::new();
    app.update(&app.launch(), 1, ONE);
    let updates = app.launch();
    updates.refuse().unwrap();
    assert_eq!(running(&updates), None);
    let refusal = updates.stage(&metadata(&app.signed(1, ONE))).unwrap_err();
    assert!(matches!(refusal, Error::Quarantined), "{refusal:?}");
    drop(updates);
    assert_eq!(running(&app.launch()), None);
}

#[test]
fn two_early_crashes_in_a_row_drop_an_update_and_one_does_not() {
    for shown in [false, true] {
        let app = App::new();
        app.update(&app.launch(), 1, ONE);
        for _ in 0..2 {
            let updates = app.launch();
            assert_eq!(running(&updates), pair(b"plan one", b"code one"));
            if shown {
                updates.shown().unwrap();
                assert!(updates.crashed());
            }
        }
        assert_eq!(running(&app.launch()), None, "shown: {shown}");
    }
}

#[test]
fn an_exit_after_the_first_frame_without_a_crash_keeps_the_update() {
    let app = App::new();
    app.update(&app.launch(), 1, ONE);
    for _ in 0..4 {
        let updates = app.launch();
        assert_eq!(running(&updates), pair(b"plan one", b"code one"));
        updates.shown().unwrap();
    }
}

/// Launches an update three times, each ending as `end` says after its first frame if `shown`,
/// and tells whether the update still runs. A launch that shows a frame finds the same update
/// at the origin again.
fn survives(shown: bool, end: impl Fn(u64) -> PriorTermination) -> bool {
    let app = App::new();
    app.update(&app.launch(), 1, ONE);
    let mut prior = PriorTermination::Unknown;
    for _ in 0..3 {
        let updates = app.launch_after(prior);
        if running(&updates).is_none() {
            return false;
        }
        if shown {
            updates.shown().unwrap();
            let again = updates.stage(&metadata(&app.signed(1, ONE))).unwrap();
            assert_eq!(again, "", "every file is in the store");
            updates.activate().unwrap();
        }
        prior = end(updates.boot());
    }
    true
}

#[test]
fn how_the_system_says_a_launch_ended_decides_whether_it_counts() {
    for shown in [false, true] {
        assert!(survives(shown, prior_from_boot_id), "ended by the system");
        assert!(!survives(shown, |boot| prior_crash(boot, 2_000)), "crashed");
    }
    // A report counts only for the launch it names, and a crash only in the first 30 seconds.
    assert!(!survives(false, |boot| prior_from_boot_id(boot + 1)));
    assert!(survives(true, |boot| prior_crash(boot + 1, 2_000)));
    assert!(survives(true, |boot| prior_crash(boot, 60_000)));
}

#[test]
fn the_embedded_release_has_no_launch_to_name() {
    let app = App::new();
    assert_eq!(app.launch().boot(), 0);
}
