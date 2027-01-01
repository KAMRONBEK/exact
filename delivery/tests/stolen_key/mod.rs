//! What an installed app does after a release key was stolen and the next root replaced it
//! (LLP 1193 D1).
use super::common::*;
use exact_delivery::*;
use exact_trust::*;
use ring::signature::{Ed25519KeyPair, KeyPair};

const ROOT: u8 = 9;
const A: u8 = 7;
const B: u8 = 8;
/// The last sequence that root 1 opens, and the first that root 2 opens.
const TOP: u64 = (2 << 40) - 1;
const NEXT: u64 = TOP + 1;

fn key(seed: u8) -> Ed25519KeyPair {
    Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap()
}

fn role(seed: u8) -> RoleKeys {
    let public_key = key(seed).public_key().as_ref().try_into().unwrap();
    RoleKeys {
        threshold: 1,
        keys: vec![PublicKeyEntry {
            key_id: key_id(&public_key),
            public_key,
        }],
    }
}

const DATA: &[u8] = b"data";

/// An automated stream whose binary has root 1, with release keys A.
struct Stream {
    app: Fixture,
    chain: Vec<Vec<u8>>,
}

impl Stream {
    fn new() -> Self {
        let mut app = Fixture::new();
        app.key = key(ROOT);
        app.root.root = role(ROOT);
        (app.root.targets, app.root.timestamp) = (role(A), role(A));
        Self { app, chain: vec![] }
    }

    fn root(&self, version: u64, release_key: u8) -> RootMetadata {
        RootMetadata {
            version,
            targets: role(release_key),
            timestamp: role(release_key),
            ..self.app.root.clone()
        }
    }

    fn renew(&mut self, release_key: u8) {
        let next = self.root(self.chain.len() as u64 + 2, release_key);
        self.chain.push(self.app.sign(&serialize_root(&next)));
    }

    fn manifest(&self, schema: Schema) -> BundleManifest {
        BundleManifest {
            schema,
            ..self.app.manifest(&[])
        }
    }

    /// The timestamp has the sequence of the release, as `exact sign` writes it.
    fn release(&mut self, release_key: u8, sequence: u64) -> Signed {
        let manifest = self.manifest(schema());
        self.release_with(release_key, sequence, sequence, &manifest)
    }

    fn release_with(
        &mut self,
        release_key: u8,
        sequence: u64,
        timestamp: u64,
        manifest: &BundleManifest,
    ) -> Signed {
        self.app.key = key(release_key);
        let signed = self.app.signed_with(
            sequence,
            manifest,
            |_| {},
            |head| head.timestamp_seq = timestamp,
        );
        self.app.key = key(ROOT);
        signed
    }

    fn take(&self, store: &mut Delivery, release: &Signed) -> Result<ReleaseId> {
        self.take_at(store, release, SCHEMA)
    }

    fn take_at(&self, store: &mut Delivery, release: &Signed, schema: u32) -> Result<ReleaseId> {
        let chain: Vec<_> = self.chain.iter().map(Vec::as_slice).collect();
        let mut input = release.input();
        input.root_chain = &chain;
        let id = store.stage_published_update(input, schema)?;
        for blob in store.missing_blobs(id)? {
            store.stage_blob(id, blob.sha256, DATA)?;
        }
        store.activate_at(id, schema, || Some(NOW))?;
        Ok(id)
    }

    fn take_healthy(&self, store: Delivery, release: &Signed) -> Delivery {
        let mut store = store;
        let id = self.take(&mut store, release).unwrap();
        let attempt = boot(&mut store, id);
        store.mark_first_pixel(attempt, 0).unwrap();
        store.mark_healthy(attempt, 30_000).unwrap();
        self.app.restart(store)
    }

    /// What starts after two launches of `id` that ended before the first pixel.
    fn after_two_failures(&self, mut store: Delivery, id: ReleaseId) -> ActiveRelease {
        for _ in 0..2 {
            boot(&mut store, id);
            store = self.app.restart(store);
        }
        store.begin_launch(SCHEMA).unwrap().active
    }
}

/// Reads the data of the embedded release and of the next version.
fn wide(writes: u32) -> Schema {
    Schema {
        min_read: SCHEMA,
        max_read: SCHEMA + 1,
        writes,
    }
}

#[test]
fn a_recovery_release_replaces_the_thief_and_never_falls_back_to_it() {
    let mut stream = Stream::new();
    let genuine = stream.release(A, 1);
    let mut store = stream.take_healthy(stream.app.open(), &genuine);
    for refused in [NEXT, u64::MAX] {
        let forged = stream.release(A, refused);
        let refusal = stream.take(&mut store, &forged);
        assert!(
            matches!(
                refusal,
                Err(Error::Trust(TrustError::SequenceRange { seq, end: NEXT })) if seq == refused
            ),
            "root 1 must refuse {refused}: {refusal:?}"
        );
    }
    let forged = stream.release(A, TOP);
    let mut store = stream.take_healthy(store, &forged);
    stream.renew(B);
    let recovery = stream.release(B, NEXT);
    let id = stream.take(&mut store, &recovery).unwrap();
    assert_eq!(
        recovery.manifest, forged.manifest,
        "the same bytes under a new range are another release"
    );
    assert_eq!(
        stream.after_two_failures(store, id),
        ActiveRelease::Embedded,
        "the thief's release must not come back"
    );
    let refusal = stream.take(&mut stream.app.open(), &forged);
    assert!(
        matches!(
            refusal,
            Err(Error::Trust(TrustError::InsufficientSignatures { .. }))
        ),
        "{refusal:?}"
    );

    // The same publication on a clean app.
    let clean = tempfile::tempdir().unwrap();
    let mut store = stream.app.open_at(clean.path());
    assert_eq!(stream.take(&mut store, &recovery).unwrap(), id);
}

#[test]
fn an_app_without_the_rule_takes_the_same_publication() {
    let mut stream = Stream::new();
    let verify = |state: &TrustState, chain: &[&[u8]], release: &Signed| {
        let input = release.input();
        verify_update(
            state,
            input.now,
            chain,
            input.timestamp,
            input.targets,
            &RingEd25519Verifier,
            VerifierPolicy::default(),
        )
        .map(|verified| verified.next_state)
    };
    let forged = stream.release(A, TOP);
    let held = verify(&stream.app.bootstrap(), &[], &forged).unwrap();
    stream.renew(B);
    let recovery = stream.release(B, NEXT);
    let taken = verify(&held, &[&stream.chain[0]], &recovery).unwrap();
    assert_eq!(taken.targets_seq_floor, NEXT);
}

#[test]
fn a_thief_kept_as_the_fallback_by_an_older_host_is_dropped() {
    let mut stream = Stream::new();
    let forged = stream.release(A, TOP);
    let mut store = stream.take_healthy(stream.app.open(), &forged);
    let path = stream.app.dir.path().join("record.json");
    let record = |bytes: Vec<u8>| serde_json::from_slice::<serde_json::Value>(&bytes).unwrap();
    let thief = record(stream.app.record())["a"].clone();
    stream.renew(B);
    let recovery = stream.release(B, NEXT);
    let id = stream.take(&mut store, &recovery).unwrap();
    drop(store);
    let mut written = record(stream.app.record());
    assert!(written["h"].is_null());
    written["h"] = thief;
    std::fs::write(path, format!("{:<1024}", written.to_string())).unwrap();
    assert_eq!(
        stream.after_two_failures(stream.app.open(), id),
        ActiveRelease::Embedded,
        "a stored fallback of another range must not come back"
    );
}

#[test]
fn an_app_follows_from_the_first_root_to_the_fifth_past_a_thief() {
    let mut stream = Stream::new();
    let forged = stream.release(A, TOP);
    let mut store = stream.take_healthy(stream.app.open(), &forged);
    for release_key in [B, B, 10, 10] {
        stream.renew(release_key);
    }
    let refusal = stream.release(10, 6 << 40);
    assert!(stream.take(&mut store, &refusal).is_err());
    let recovery = stream.release(10, 4 << 40);
    assert_eq!(
        stream.take(&mut store, &recovery).unwrap().sequence,
        4 << 40
    );
}

#[test]
fn a_release_key_that_returns_brings_none_of_its_old_releases_back() {
    let mut stream = Stream::new();
    let old = stream.release(A, 5);
    let mut store = stream.take_healthy(stream.app.open(), &old);
    stream.renew(B);
    let second = stream.release(B, NEXT);
    store = stream.take_healthy(store, &second);
    stream.renew(A);
    let third = stream.release(A, 3 << 40);
    store = stream.take_healthy(store, &third);
    let replay = stream.take(&mut store, &old);
    assert!(
        matches!(
            replay,
            Err(Error::Trust(
                TrustError::TargetsRollback { .. } | TrustError::TimestampRollback { .. }
            ))
        ),
        "an old release of a key that returned must stay refused: {replay:?}"
    );
    // A new timestamp cannot carry it either.
    let manifest = stream.manifest(schema());
    let replay = stream.release_with(A, 5, 4 << 40, &manifest);
    let refusal = stream.take(&mut store, &replay);
    assert!(
        matches!(
            refusal,
            Err(Error::Trust(TrustError::TargetsRollback { .. }))
        ),
        "the release floor must outlive a change of keys: {refusal:?}"
    );
}

#[test]
fn a_recovery_release_is_not_refused_because_only_the_thief_reads_the_data() {
    let mut stream = Stream::new();
    let manifest = stream.manifest(wide(SCHEMA));
    let forged = stream.release_with(A, TOP, TOP, &manifest);
    let mut store = stream.take_healthy(stream.app.open(), &forged);
    stream.renew(B);
    let manifest = stream.manifest(wide(SCHEMA + 1));
    let recovery = stream.release_with(B, NEXT, NEXT, &manifest);
    let id = stream
        .take(&mut store, &recovery)
        .expect("the range alone must not refuse the recovery release");
    drop(store);
    // The embedded release cannot read what this one writes, so it goes on after failures.
    for _ in 0..3 {
        let launch = stream.app.open().begin_launch(SCHEMA + 1).unwrap();
        assert_eq!(launch.active, ActiveRelease::Staged(id));
    }
}

#[test]
fn a_lost_file_of_an_older_range_does_not_lock_the_recovery_release_out() {
    let mut stream = Stream::new();
    let mut manifest = stream.app.manifest(&[("main.plan", DATA)]);
    manifest.schema = wide(SCHEMA);
    let forged = stream.release_with(A, TOP, TOP, &manifest);
    let mut store = stream.take_healthy(stream.app.open(), &forged);
    std::fs::remove_file(stream.app.blob_path(DATA)).unwrap();
    stream.renew(B);
    let manifest = stream.manifest(wide(SCHEMA + 1));
    let recovery = stream.release_with(B, NEXT, NEXT, &manifest);
    let taken = stream.take(&mut store, &recovery);
    assert!(taken.is_ok(), "nobody can repair the old range: {taken:?}");
}

#[test]
fn a_release_that_fails_without_a_recovery_gives_way_in_its_third_launch() {
    for renewed in [false, true] {
        let mut stream = Stream::new();
        let manifest = stream.manifest(wide(SCHEMA));
        let forged = stream.release_with(A, TOP, TOP, &manifest);
        let mut store = stream.take_healthy(stream.app.open(), &forged);
        stream.renew(B);
        let manifest = stream.manifest(wide(SCHEMA + 1));
        let broken = stream.release_with(B, NEXT, NEXT, &manifest);
        let id = stream.take(&mut store, &broken).unwrap();
        let (key, sequence) = if renewed {
            stream.renew(10);
            (10, 3 << 40)
        } else {
            (B, NEXT + 1)
        };
        let fixed = stream.release_with(key, sequence, sequence, &manifest);
        // The data is migrated, so the embedded release cannot take over.
        for launch in 1..=3 {
            store = stream.app.restart(store);
            let active = store.begin_launch(SCHEMA + 1).unwrap().active;
            assert_eq!(active, ActiveRelease::Staged(id));
            let taken = stream.take_at(&mut store, &fixed, SCHEMA + 1);
            assert_eq!(
                taken.is_ok(),
                launch == 3,
                "launch {launch}, renewed {renewed}: {taken:?}"
            );
        }
    }
}

#[test]
fn a_thief_that_never_becomes_healthy_is_no_reason_to_go_without_a_recovery() {
    let mut stream = Stream::new();
    let manifest = stream.manifest(wide(SCHEMA));
    let forged = stream.release_with(A, TOP, TOP, &manifest);
    let mut store = stream.app.open();
    let thief = stream.take(&mut store, &forged).unwrap();
    stream.renew(B);
    // No app can go back from this one, also a clean one.
    let manifest = stream.manifest(wide(SCHEMA + 1));
    let migrating = stream.release_with(B, NEXT, NEXT, &manifest);
    let refusal = stream.take(&mut store, &migrating);
    assert!(
        matches!(refusal, Err(Error::Schema(_))),
        "an unproven release must not count as a recovery: {refusal:?}"
    );
    assert_eq!(
        stream.after_two_failures(store, thief),
        ActiveRelease::Embedded
    );
    let mut store = stream.app.open();
    assert!(stream.take(&mut store, &migrating).is_err());
    // One that the embedded release can follow does not have to wait for the failures.
    let recovery = stream.release(B, NEXT + 1);
    let clean = tempfile::tempdir().unwrap();
    for mut store in [store, stream.app.open_at(clean.path())] {
        stream.take(&mut store, &recovery).unwrap();
    }
}

#[test]
fn a_binary_that_names_higher_numbers_keeps_its_stream_open() {
    let date = 20_270_101_120_000;
    let mut stream = Stream::new();
    stream.app.targets_floor = date;
    let release = stream.release(A, date + 1);
    let mut store = stream.app.open();
    stream.take(&mut store, &release).unwrap();
    let over = stream.release(A, 19 << 40);
    assert!(stream.take(&mut store, &over).is_err());

    // Only the binary can say it. A floor that a stolen key raised in the store does not.
    let mut stream = Stream::new();
    let forged = stream.release(A, TOP);
    let mut store = stream.take_healthy(stream.app.open(), &forged);
    let over = stream.release(A, NEXT);
    assert!(
        stream.take(&mut store, &over).is_err(),
        "the stored floor must open nothing"
    );
}

#[test]
fn a_stage_of_an_older_binary_is_refused_again_when_it_is_activated() {
    let mut stream = Stream::new();
    let genuine = stream.release(A, 1);
    let store = stream.take_healthy(stream.app.open(), &genuine);
    let running = store.select_launch().unwrap();
    drop(store);
    // A binary without the limit stages the sequence, as one with a high floor does.
    let forged = stream.release(A, NEXT);
    stream.app.targets_floor = NEXT;
    let id = stream
        .app
        .open()
        .stage_update(forged.input(), SCHEMA)
        .unwrap();
    stream.app.targets_floor = 0;
    let mut store = stream.app.open();
    let refusal = store.activate_at(id, SCHEMA, || Some(NOW));
    assert!(
        matches!(
            refusal,
            Err(Error::Trust(TrustError::SequenceRange {
                seq: NEXT,
                end: NEXT
            }))
        ),
        "an activation must check the range again: {refusal:?}"
    );
    store = stream.app.restart(store);
    assert_eq!(store.select_launch().unwrap(), running);
    stream.renew(B);
    let next = stream.release(B, NEXT + 1);
    let taken = stream.take(&mut store, &next).unwrap();
    store = stream.app.restart(store);
    assert_eq!(store.select_launch().unwrap(), ActiveRelease::Staged(taken));
}

#[test]
fn new_timestamp_keys_start_again_below_the_highest_timestamp() {
    for binary_upgrade in [false, true] {
        let mut stream = Stream::new();
        let manifest = stream.manifest(schema());
        let forged = stream.release_with(A, TOP, u64::MAX, &manifest);
        let store = stream.take_healthy(stream.app.open(), &forged);
        drop(store);
        stream.renew(B);
        let recovery = stream.release(B, NEXT);
        if binary_upgrade {
            stream.app.root = stream.root(2, B);
        }
        let taken = stream.take(&mut stream.app.open(), &recovery);
        assert!(
            taken.is_ok(),
            "new timestamp keys must restart, in a new binary: {binary_upgrade}: {taken:?}"
        );
    }
}
