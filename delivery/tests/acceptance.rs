mod closure;
mod common;
#[cfg(unix)]
mod fifo;
mod repair;
mod stolen_key;

use common::*;
use exact_delivery::*;
use exact_trust::{TrustError, CLOCK_SKEW_SECS};
use std::io::{self, Read};

#[test]
fn signed_update_resumes_then_demotes_on_second_pre_pixel_exit() {
    let fixture = Fixture::new();
    let mut store = fixture.open();
    assert_eq!(store.select_launch().unwrap(), ActiveRelease::Embedded);
    let a = b"plan";
    let b = b"asset";
    let signed = fixture.signed(1, &fixture.manifest(&[("plan", a), ("assets/a", b)]));
    let id = store.stage_update(signed.input(), SCHEMA).unwrap();
    store.stage_blob(id, blob(a).sha256, &a[..]).unwrap();
    let before = fixture.record();
    let mut interrupted = (&b[..2]).chain(Broken);
    assert!(matches!(
        store.stage_blob(id, blob(b).sha256, &mut interrupted),
        Err(Error::Io(_))
    ));
    assert_eq!(before, fixture.record());
    assert!(!fixture.blob_path(b).exists());
    drop(store);

    let mut store = fixture.open();
    assert_eq!(store.missing_blobs(id).unwrap(), [blob(b)]);
    assert!(store.activate_at(id, SCHEMA, || Some(NOW)).is_err());
    assert_eq!(before, fixture.record());
    store.stage_blob(id, blob(b).sha256, &b[..]).unwrap();
    store.activate_at(id, SCHEMA, || Some(NOW)).unwrap();
    assert_eq!(store.select_launch().unwrap(), ActiveRelease::Staged(id));
    let first = boot(&mut store, id);
    drop(store);

    let mut store = fixture.open();
    let retry = boot(&mut store, id);
    assert_ne!(first, retry);
    assert!(store.mark_first_pixel(first, 1).is_err());
    drop(store);

    let mut store = fixture.open();
    assert_demoted(&fixture, &mut store, id, "abnormal-exits");
    let before = fixture.record();
    assert!(matches!(
        store.stage_update(signed.input(), SCHEMA),
        Err(Error::Quarantined)
    ));
    assert_eq!(fixture.record(), before);
}

struct Broken;

impl Read for Broken {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::other("transfer interrupted"))
    }
}

fn assert_demoted(fixture: &Fixture, store: &mut Delivery, id: ReleaseId, reason: &str) {
    assert_eq!(
        store.begin_launch(SCHEMA).unwrap().active,
        ActiveRelease::Embedded,
        "second abnormal exit must restore embedded"
    );
    assert_eq!(store.select_launch().unwrap(), ActiveRelease::Embedded);
    assert_eq!(
        store.quarantined().unwrap(),
        [QuarantinedRelease {
            release: id,
            reason: reason.into()
        }]
    );
    assert_eq!(
        fixture.open().select_launch().unwrap(),
        ActiveRelease::Embedded
    );
}

#[test]
fn explicit_post_pixel_crashes_demote_but_unmarked_and_clean_exits_break_the_streak() {
    let fixture = Fixture::new();
    let mut store = fixture.open();
    let id = fixture.install(&mut store, 1, &[]);
    let attempt = boot(&mut store, id);
    store.mark_first_pixel(attempt, 100).unwrap();
    store.mark_abnormal_exit(attempt, 29_999).unwrap();

    store = fixture.restart(store);
    let attempt = boot(&mut store, id);
    store.mark_first_pixel(attempt, 100).unwrap();
    store = fixture.restart(store);
    let attempt = boot(&mut store, id);
    store.mark_backgrounded(attempt).unwrap();

    store = fixture.restart(store);
    let attempt = boot(&mut store, id);
    store.mark_first_pixel(attempt, 100).unwrap();
    store.mark_abnormal_exit(attempt, 110).unwrap();
    store = fixture.restart(store);
    let attempt = boot(&mut store, id);
    store.mark_clean_exit(attempt).unwrap();

    let attempt = boot(&mut store, id);
    store.mark_first_pixel(attempt, 100).unwrap();
    store.mark_abnormal_exit(attempt, 30_100).unwrap();
    store = fixture.restart(store);
    let attempt = boot(&mut store, id);
    store.mark_first_pixel(attempt, 100).unwrap();
    store.mark_abnormal_exit(attempt, 30_099).unwrap();
    store = fixture.restart(store);
    let attempt = boot(&mut store, id);
    store.mark_first_pixel(attempt, 500).unwrap();
    store.mark_abnormal_exit(attempt, 501).unwrap();
    store = fixture.restart(store);
    assert_demoted(&fixture, &mut store, id, "abnormal-exits");
}

#[test]
fn promotion_waits_for_stability_then_explicit_demotion_restores_last_healthy() {
    let fixture = Fixture::new();
    let mut store = fixture.open();
    let healthy = fixture.install(&mut store, 2, &[("plan", b"healthy")]);
    let attempt = boot(&mut store, healthy);
    store.mark_first_pixel(attempt, 10).unwrap();
    let before = fixture.record();
    assert!(store.mark_healthy(attempt, 30_009).is_err());
    assert_eq!(fixture.record(), before);
    store.mark_healthy(attempt, 30_010).unwrap();
    let bad = fixture.install(&mut store, 3, &[("plan", b"bad")]);
    let attempt = boot(&mut store, bad);
    store.mark_first_pixel(attempt, 0).unwrap();
    let before = fixture.record();
    assert!(store
        .report_unhealthy(attempt, "bad-route", SCHEMA + 1, 1)
        .is_err());
    assert_eq!(fixture.record(), before);
    assert_eq!(
        store
            .report_unhealthy(attempt, "bad-route", SCHEMA, 1)
            .unwrap(),
        ActiveRelease::Staged(healthy)
    );
    assert_eq!(
        store.select_launch().unwrap(),
        ActiveRelease::Staged(healthy)
    );
    assert_eq!(
        store.quarantined().unwrap(),
        [QuarantinedRelease {
            release: bad,
            reason: "bad-route".into()
        }]
    );
}

#[test]
fn trust_rejections_preserve_active_and_record() {
    let mut fixture = Fixture::new();
    let mut store = fixture.open();
    let active = fixture.install(&mut store, 3, &[("plan", b"current")]);
    let manifest = fixture.manifest(&[]);
    let expired = fixture.signed_with(5, &manifest, |_| {}, |t| t.expires_at = NOW);
    let future = fixture.signed_with(
        4,
        &manifest,
        |_| {},
        |t| {
            t.issued_at = NOW + CLOCK_SKEW_SECS + 1;
            t.expires_at = t.issued_at + 1;
        },
    );
    let rollback = fixture.signed_with(2, &manifest, |_| {}, |t| t.timestamp_seq = 5);
    let conflict = fixture.signed_with(
        4,
        &manifest,
        |t| t.commit = "changed".into(),
        |t| t.timestamp_seq = 5,
    );
    let unbound = fixture.signed_with(5, &manifest, |_| {}, |t| t.targets_sha256 = [0; 32]);
    let staged = store
        .stage_update(fixture.signed(4, &manifest).input(), SCHEMA)
        .unwrap();
    let before = fixture.trust();
    for (signed, check) in [
        (
            &expired,
            (|e| matches!(e, TrustError::TimestampExpired { .. })) as fn(&TrustError) -> bool,
        ),
        (&future, |e| matches!(e, TrustError::FutureTimestamp { .. })),
        (&rollback, |e| {
            matches!(e, TrustError::TargetsRollback { .. })
        }),
        (&conflict, |e| {
            matches!(e, TrustError::ImmutableConflict { .. })
        }),
        (&unbound, |e| {
            matches!(e, TrustError::TimestampBindingMismatch { .. })
        }),
    ] {
        match store.stage_update(signed.input(), SCHEMA).unwrap_err() {
            Error::Trust(error) => assert!(check(&error), "{error:?}"),
            error => panic!("unexpected refusal: {error}"),
        }
        assert_eq!(fixture.trust(), before);
        assert_eq!(
            store.select_launch().unwrap(),
            ActiveRelease::Staged(active)
        );
    }
    let signed = fixture.signed(4, &manifest);
    let mut expired_root = signed.input();
    expired_root.now = Some(fixture.root.expires_at);
    assert!(matches!(
        store.stage_update(expired_root, SCHEMA),
        Err(Error::Trust(TrustError::RootExpired { .. }))
    ));
    assert_eq!(fixture.trust(), before);

    let mut successor = fixture.root.clone();
    successor.version += 1;
    successor.expires_at += 100;
    let successor = fixture.sign(&exact_trust::serialize_root(&successor));
    let mut rotated = expired.input();
    let chain = [successor.as_slice()];
    rotated.root_chain = &chain;
    assert!(matches!(
        store.stage_update(rotated, SCHEMA),
        Err(Error::Trust(TrustError::TimestampExpired { .. }))
    ));
    assert_ne!(fixture.trust(), before);
    let rotated_record = fixture.trust();
    assert!(matches!(
        store.activate_at(staged, SCHEMA, || Some(NOW)),
        Err(Error::StaleTrust)
    ));
    assert_eq!(fixture.trust(), rotated_record);
    assert_eq!(
        store.select_launch().unwrap(),
        ActiveRelease::Staged(active)
    );
    drop(store);
    fixture.root.expires_at = NOW;
    let mut store = fixture.open();
    assert!(
        store.stage_update(signed.input(), SCHEMA).is_ok(),
        "reopened store must use persisted successor"
    );
}

#[test]
fn classifier_refusals_keep_the_active_record_and_consume_the_metadata() {
    let fixture = Fixture::new();
    let mut store = fixture.open();
    let active = fixture.install(&mut store, 1, &[("keep", b"active")]);
    let original = fixture.manifest(&[]);
    let before = fixture.record();
    let mutate: [(fn(&mut BundleManifest), &str); 7] = [
        (|m| m.target = "other".into(), "target"),
        (|m| m.runtime_abi += 1, "runtime ABI"),
        (|m| m.plan_format += 1, "plan format"),
        (
            |m| {
                m.grants.insert("outside".into());
            },
            "grant outside",
        ),
        (
            |m| {
                m.linked_capabilities.insert("other".into());
            },
            "capability other",
        ),
        (
            |m| {
                m.schema.max_read += 1;
                m.schema.writes += 1;
            },
            "recovery",
        ),
        (
            |m| {
                m.assets.insert("../escape".into(), blob(b"escape"));
            },
            "../escape",
        ),
    ];
    for (i, (change, reason)) in mutate.into_iter().enumerate() {
        let mut manifest = original.clone();
        change(&mut manifest);
        let error = store
            .stage_update(fixture.signed(2 + i as u64, &manifest).input(), SCHEMA)
            .expect_err(reason);
        assert!(error.to_string().contains(reason), "{error}");
        assert_only_targets_floor_changed(&before, &fixture.record(), 2 + i as u64);
        assert_eq!(
            store.select_launch().unwrap(),
            ActiveRelease::Staged(active)
        );
        assert_eq!(
            std::fs::read(fixture.blob_path(b"active")).unwrap(),
            b"active"
        );
    }

    let mut signed = fixture.signed(9, &original);
    signed.manifest[0] = b'!';
    assert!(matches!(
        store.stage_update(signed.input(), SCHEMA),
        Err(Error::ManifestDigest)
    ));
    assert_only_targets_floor_changed(&before, &fixture.record(), 9);
    let signed = fixture.signed_with(10, &original, |targets| targets.manifest_bytes += 1, |_| {});
    assert!(matches!(
        store.stage_update(signed.input(), SCHEMA),
        Err(Error::ManifestLength)
    ));
    assert_only_targets_floor_changed(&before, &fixture.record(), 10);
    assert!(matches!(
        store.stage_update(fixture.signed(10, &original).input(), SCHEMA),
        Err(Error::Trust(TrustError::ImmutableConflict { seq: 10 }))
    ));
}

#[test]
fn bad_blob_bytes_leave_record_and_existing_blobs_unchanged() {
    let fixture = Fixture::new();
    let mut store = fixture.open();
    let active = fixture.install(&mut store, 1, &[("keep", b"active")]);
    assert_hash_refusal(&fixture, &mut store, active);
}

fn assert_hash_refusal(fixture: &Fixture, store: &mut Delivery, active: ReleaseId) {
    let declared = blob(b"good");
    let manifest = fixture.manifest(&[("asset", b"good")]);
    let id = store
        .stage_update(fixture.signed(2, &manifest).input(), SCHEMA)
        .unwrap();
    let before = fixture.record();
    let result = store.stage_blob(id, declared.sha256, &b"evil"[..]);
    assert!(
        matches!(result, Err(Error::BlobDigest)),
        "tampered bytes must fail the digest check: {result:?}"
    );
    for data in [&b"go"[..], &b"good!"[..]] {
        assert!(matches!(
            store.stage_blob(id, declared.sha256, data),
            Err(Error::BlobLength)
        ));
    }
    assert_eq!(fixture.record(), before);
    assert!(!fixture.blob_path(b"good").exists());
    assert_eq!(
        std::fs::read(fixture.blob_path(b"active")).unwrap(),
        b"active"
    );
    assert_eq!(
        store.select_launch().unwrap(),
        ActiveRelease::Staged(active)
    );
}

#[test]
fn prune_keeps_embedded_active_fallback_staged_and_open_generations() {
    let mut fixture = Fixture::new();
    fixture.embedded.assets = std::sync::Arc::new(std::collections::BTreeMap::from([(
        "embedded".into(),
        blob(b"embedded"),
    )]));
    let mut store = fixture.open();
    store
        .import_embedded_blob(blob(b"embedded").sha256, &b"embedded"[..])
        .unwrap();
    fixture.install(&mut store, 1, &[("old", b"open")]);
    let open = store
        .open_generation(store.select_launch().unwrap())
        .unwrap();
    let fallback = fixture.install(&mut store, 2, &[("fallback", b"fallback")]);
    let attempt = boot(&mut store, fallback);
    store.mark_first_pixel(attempt, 0).unwrap();
    store.mark_healthy(attempt, 30_000).unwrap();
    fixture.install(&mut store, 3, &[("active", b"active")]);
    let signed = fixture.signed(4, &fixture.manifest(&[("next", b"staged")]));
    let staged = store.stage_update(signed.input(), SCHEMA).unwrap();
    store
        .stage_blob(staged, blob(b"staged").sha256, &b"staged"[..])
        .unwrap();
    std::fs::write(fixture.blob_path(b"trash"), b"trash").unwrap();

    drop(store);
    let mut store = fixture.open();
    let removed = store.prune_unreferenced().unwrap();
    assert_eq!(
        std::fs::read(fixture.blob_path(b"fallback")).expect("fallback blob must remain reachable"),
        b"fallback"
    );
    assert_eq!(removed, 1);
    for bytes in [&b"embedded"[..], b"active", b"fallback", b"staged"] {
        assert_eq!(std::fs::read(fixture.blob_path(bytes)).unwrap(), bytes);
    }
    let mut first = open.open_asset("old").unwrap();
    let mut prefix = [0; 1];
    first.read_exact(&mut prefix).unwrap();
    let mut contents = Vec::new();
    open.open_asset("old")
        .unwrap()
        .read_to_end(&mut contents)
        .unwrap();
    assert_eq!(contents, b"open");
    let mut tail = Vec::new();
    first.read_to_end(&mut tail).unwrap();
    assert_eq!((prefix, tail.as_slice()), ([b'o'], &b"pen"[..]));
    drop(open);
    assert_eq!(store.prune_unreferenced().unwrap(), 1);
    assert!(!fixture.blob_path(b"open").exists());
    let attempt = store.begin_launch(SCHEMA).unwrap().boot_id.unwrap();
    store.mark_first_pixel(attempt, 0).unwrap();
    store
        .report_unhealthy(attempt, "bad-route", SCHEMA, 1)
        .unwrap();
    let restored = store
        .open_generation(ActiveRelease::Staged(fallback))
        .unwrap();
    let mut contents = Vec::new();
    restored
        .open_asset("fallback")
        .unwrap()
        .read_to_end(&mut contents)
        .unwrap();
    assert_eq!(contents, b"fallback");
}

#[test]
fn crash_after_blob_commit_resumes_without_downloading_that_blob_again() {
    let fixture = Fixture::new();
    let mut store = fixture.open();
    let signed = fixture.signed(1, &fixture.manifest(&[("a", b"first"), ("b", b"second")]));
    let id = store.stage_update(signed.input(), SCHEMA).unwrap();
    let before_blob_commit = fixture.record();
    let before_checkpoint = std::fs::read(fixture.dir.path().join("stage.json")).unwrap();
    store
        .stage_blob(id, blob(b"first").sha256, &b"first"[..])
        .unwrap();
    drop(store);
    assert_eq!(fixture.record(), before_blob_commit);
    assert_eq!(
        std::fs::read(fixture.dir.path().join("stage.json")).unwrap(),
        before_checkpoint
    );

    let mut store = fixture.open();
    assert_eq!(store.missing_blobs(id).unwrap(), [blob(b"second")]);
    let replacement = fixture.signed(2, &fixture.manifest(&[("a", b"first"), ("c", b"third")]));
    let replacement = store.stage_update(replacement.input(), SCHEMA).unwrap();
    let before = fixture.record();
    assert!(matches!(
        store.stage_blob(id, blob(b"second").sha256, &b"second"[..]),
        Err(Error::StaleRelease)
    ));
    assert!(matches!(
        store.activate_at(id, SCHEMA, || Some(NOW)),
        Err(Error::StaleRelease)
    ));
    assert_eq!(fixture.record(), before);
    assert!(!fixture.blob_path(b"second").exists());
    assert_eq!(store.missing_blobs(replacement).unwrap(), [blob(b"third")]);
}

#[test]
fn compatible_migration_rolls_back_after_two_crashes_at_the_migrated_version() {
    let mut fixture = Fixture::new();
    fixture.embedded.schema.max_read = SCHEMA + 1;
    let mut store = fixture.open();
    let mut fallback = fixture.manifest(&[("plan", b"fallback")]);
    fallback.schema.max_read = SCHEMA + 1;
    let id = store
        .stage_update(fixture.signed(1, &fallback).input(), SCHEMA)
        .unwrap();
    store
        .stage_blob(id, blob(b"fallback").sha256, &b"fallback"[..])
        .unwrap();
    store.activate_at(id, SCHEMA, || Some(NOW)).unwrap();
    let attempt = boot(&mut store, id);
    store.mark_first_pixel(attempt, 0).unwrap();
    store.mark_healthy(attempt, 30_000).unwrap();

    let mut next = fixture.manifest(&[]);
    next.schema.max_read = SCHEMA + 1;
    next.schema.writes = SCHEMA + 1;
    let next = store
        .stage_update(fixture.signed(2, &next).input(), SCHEMA)
        .unwrap();
    store.activate_at(next, SCHEMA, || Some(NOW)).unwrap();
    assert_eq!(
        store.begin_launch(SCHEMA + 1).unwrap().active,
        ActiveRelease::Staged(next)
    );
    store = fixture.restart(store);
    assert_eq!(
        store.begin_launch(SCHEMA + 1).unwrap().active,
        ActiveRelease::Staged(next)
    );
    store = fixture.restart(store);
    let restored = store.begin_launch(SCHEMA + 1).unwrap();
    assert_eq!(restored.active, ActiveRelease::Staged(id));
    assert_eq!(store.select_launch().unwrap(), restored.active);
    let restored = restored.boot_id.unwrap();
    store.mark_first_pixel(restored, 0).unwrap();
    store.mark_healthy(restored, 30_000).unwrap();
    let record = fixture.record();
    let quarantine = store.quarantined().unwrap();
    assert!(
        matches!(
            store.report_unhealthy(restored, "late failure", SCHEMA + 1, 7_200_000),
            Err(Error::BootStage)
        ),
        "a healthy boot must refuse a late unhealthy report"
    );
    assert_eq!(fixture.record(), record);
    assert_eq!(store.quarantined().unwrap(), quarantine);
    assert_eq!(store.select_launch().unwrap(), ActiveRelease::Staged(id));
}

#[test]
fn open_generation_allows_another_store_and_checks_bytes_at_resolution() {
    let fixture = Fixture::new();
    let mut store = fixture.open();
    let id = fixture.install(&mut store, 1, &[("plan", b"good")]);
    let generation = store.open_generation(ActiveRelease::Staged(id)).unwrap();
    let second = fixture.try_open_at(fixture.dir.path()).unwrap();
    assert_eq!(second.select_launch().unwrap(), ActiveRelease::Staged(id));
    drop(second);
    std::fs::write(fixture.blob_path(b"good"), b"evil").unwrap();
    assert!(matches!(
        generation.open_asset("plan"),
        Err(Error::BlobDigest)
    ));
    drop(store);
    let second = fixture.try_open_at(fixture.dir.path()).unwrap();
    assert_eq!(second.select_launch().unwrap(), ActiveRelease::Staged(id));
    drop(generation);
    assert_eq!(
        fixture.open().select_launch().unwrap(),
        ActiveRelease::Staged(id)
    );
}

#[test]
fn bad_manifest_does_not_discard_authenticated_root() {
    let mut fixture = Fixture::new();
    let mut store = fixture.open();
    let mut successor = fixture.root.clone();
    successor.version += 1;
    successor.expires_at += 100;
    let successor = fixture.sign(&exact_trust::serialize_root(&successor));
    let chain = [successor.as_slice()];
    let mut bad = fixture.signed(12, &fixture.manifest(&[]));
    bad.manifest[0] = b'!';
    let mut input = bad.input();
    input.root_chain = &chain;
    assert!(matches!(
        store.stage_update(input, SCHEMA),
        Err(Error::ManifestDigest)
    ));
    drop(store);
    fixture.root.expires_at = NOW;
    bad.manifest[0] = b'{';
    assert!(
        fixture.open().stage_update(bad.input(), SCHEMA).is_ok(),
        "a reopened store must verify with the authenticated successor"
    );
}

#[test]
fn truncated_manifest_keeps_the_accepted_floors_and_the_active_release() {
    let fixture = Fixture::new();
    let mut store = fixture.open();
    let active = fixture.install(&mut store, 10, &[]);
    let manifest = fixture.manifest(&[]);
    let mut truncated = fixture.signed_with(
        12,
        &manifest,
        |t| t.issued_at = NOW + 1,
        |t| {
            t.issued_at = NOW + 1;
            t.timestamp_seq = 30;
        },
    );
    truncated.manifest.pop();
    let mut input = truncated.input();
    input.now = Some(NOW + 1);
    assert!(matches!(
        store.stage_update(input, SCHEMA),
        Err(Error::ManifestLength)
    ));
    drop(store);
    let mut store = fixture.open();
    assert_eq!(
        store.select_launch().unwrap(),
        ActiveRelease::Staged(active)
    );
    let older = fixture.signed_with(11, &manifest, |_| {}, |t| t.timestamp_seq = 31);
    assert!(matches!(
        store.stage_update(older.input(), SCHEMA),
        Err(Error::Trust(TrustError::TargetsRollback {
            seq: 11,
            floor: 12
        }))
    ));
    let old_timestamp = fixture.signed(13, &manifest);
    assert!(matches!(
        store.stage_update(old_timestamp.input(), SCHEMA),
        Err(Error::Trust(TrustError::TimestampRollback { .. }))
    ));
    let mut wrong_clock = older.input();
    wrong_clock.now = Some(NOW - CLOCK_SKEW_SECS);
    assert!(
        matches!(store.stage_update(wrong_clock, SCHEMA), Err(Error::Trust(TrustError::ClockRollback { time_floor, .. })) if time_floor == NOW + 1)
    );
}

#[test]
fn backgrounding_after_a_crash_preserves_the_abnormal_streak() {
    let fixture = Fixture::new();
    let mut store = fixture.open();
    let id = fixture.install(&mut store, 1, &[]);
    for _ in 0..2 {
        let attempt = boot(&mut store, id);
        store.mark_first_pixel(attempt, 0).unwrap();
        store.mark_abnormal_exit(attempt, 1).unwrap();
        store.mark_backgrounded(attempt).unwrap();
        store = fixture.restart(store);
    }
    assert_demoted(&fixture, &mut store, id, "abnormal-exits");
}

#[test]
fn first_activation_checks_all_metadata_expiries_and_allows_offline_recovery() {
    let fixture = Fixture::new();
    let mut store = fixture.open();
    let healthy = fixture.install(&mut store, 1, &[]);
    let attempt = boot(&mut store, healthy);
    store.mark_first_pixel(attempt, 0).unwrap();
    store.mark_healthy(attempt, 30_000).unwrap();
    let signed = fixture.signed_with(
        2,
        &fixture.manifest(&[]),
        |_| {},
        |t| {
            t.expires_at = NOW + 80;
        },
    );
    let staged = store.stage_update(signed.input(), SCHEMA).unwrap();
    let before = fixture.record();
    store = fixture.restart(store);
    assert!(matches!(
        store.activate(staged, SCHEMA),
        Err(Error::Trust(TrustError::RootExpired { .. }))
    ));
    assert!(matches!(
        store.activate_at(staged, SCHEMA, || Some(NOW + 100)),
        Err(Error::Trust(TrustError::RootExpired { .. }))
    ));
    assert!(matches!(
        store.activate_at(staged, SCHEMA, || Some(NOW + 80)),
        Err(Error::Trust(TrustError::TimestampExpired { .. }))
    ));
    assert!(matches!(
        store.activate_at(staged, SCHEMA, || Some(NOW + 20)),
        Err(Error::Trust(TrustError::TargetsExpired { .. }))
    ));
    assert_eq!(fixture.record(), before);
    store
        .activate_at(staged, SCHEMA, || Some(NOW + 19))
        .unwrap();
    let attempt = boot(&mut store, staged);
    store.mark_first_pixel(attempt, 0).unwrap();
    assert_eq!(
        store
            .report_unhealthy(attempt, "offline", SCHEMA, 1)
            .unwrap(),
        ActiveRelease::Staged(healthy)
    );
    // The restored release's metadata has expired on the platform clock.
    store.activate(healthy, SCHEMA).unwrap();
    boot(&mut store, healthy);
}

#[test]
fn newer_accepted_metadata_blocks_an_already_staged_older_release() {
    let fixture = Fixture::new();
    let mut store = fixture.open();
    let manifest = fixture.manifest(&[]);
    let id = store
        .stage_update(fixture.signed(1, &manifest).input(), SCHEMA)
        .unwrap();
    let mut bad = fixture.signed(2, &manifest);
    bad.manifest.pop();
    assert!(matches!(
        store.stage_update(bad.input(), SCHEMA),
        Err(Error::ManifestLength)
    ));
    assert!(matches!(
        store.activate_at(id, SCHEMA, || Some(NOW)),
        Err(Error::Trust(
            TrustError::TimestampRollback { .. } | TrustError::TargetsRollback { .. }
        ))
    ));
    assert_eq!(store.select_launch().unwrap(), ActiveRelease::Embedded);
}

#[test]
fn preopened_crash_marker_flags_only_its_boot_and_only_within_the_window() {
    let fixture = Fixture::new();
    let mut store = fixture.open();
    let id = fixture.install(&mut store, 1, &[]);
    let first = boot(&mut store, id);
    store.mark_first_pixel(first, 100).unwrap();
    let old_marker = store.crash_marker(first).unwrap();
    assert!(!old_marker.mark(30_100));
    drop(store);

    let mut store = fixture.open();
    let second = boot(&mut store, id);
    store.mark_first_pixel(second, 100).unwrap();
    let second_marker = store.crash_marker(second).unwrap();
    assert!(old_marker.mark(101));
    drop(store);

    let mut store = fixture.open();
    for _ in 0..2 {
        let attempt = boot(&mut store, id);
        store.mark_first_pixel(attempt, 100).unwrap();
        let marker = store.crash_marker(attempt).unwrap();
        assert!(marker.mark(30_099));
        assert!(matches!(
            store.mark_healthy(attempt, 30_100),
            Err(Error::BootStage)
        ));
        store.mark_backgrounded(attempt).unwrap();
        store = fixture.restart(store);
    }
    drop(second_marker);
    drop(store);
    assert_demoted(&fixture, &mut fixture.open(), id, "abnormal-exits");
}

#[test]
fn binary_upgrade_revalidates_ota_and_keeps_quarantine_and_trust() {
    let mut fixture = Fixture::new();
    let mut store = fixture.open();
    let bad = fixture.install(&mut store, 1, &[]);
    let attempt = boot(&mut store, bad);
    store.mark_first_pixel(attempt, 0).unwrap();
    store.report_unhealthy(attempt, "bad", SCHEMA, 1).unwrap();
    let active = fixture.install(&mut store, 5, &[("plan", b"old OTA")]);
    let trust = fixture.trust();
    drop(store);

    fixture.envelope.embedded_bundle_id = "entry-zero-two".into();
    let mut store = fixture.open();
    assert_eq!(
        store.begin_launch(SCHEMA).unwrap().active,
        ActiveRelease::Staged(active)
    );
    drop(store);
    fixture.envelope.runtime_abi += 1;
    let mut store = fixture.open();
    assert_eq!(
        store.begin_launch(SCHEMA).unwrap().active,
        ActiveRelease::Embedded
    );
    assert_eq!(fixture.trust(), trust);
    assert_eq!(store.quarantined().unwrap()[0].release, bad);
    let stale = fixture.signed(4, &fixture.manifest(&[]));
    assert!(matches!(
        store.stage_update(stale.input(), SCHEMA),
        Err(Error::Trust(TrustError::TimestampRollback { .. }))
    ));
    drop(store);

    fixture.root.channel = "other".into();
    assert!(matches!(
        fixture.try_open_at(fixture.dir.path()),
        Err(Error::StoreOwner)
    ));
}

#[test]
fn embedded_assets_resolve_from_the_binary_after_fresh_install_and_demotion() {
    let mut fixture = Fixture::new();
    fixture.embedded.assets = std::sync::Arc::new(std::collections::BTreeMap::from([
        ("plan".into(), blob(b"entry zero")),
        ("../unused".into(), blob(b"unused")),
    ]));
    std::fs::write(fixture.embedded.directory.join("plan"), b"entry zero").unwrap();
    let mut store = fixture.open();
    let read = |store: &mut Delivery| {
        let mut bytes = Vec::new();
        store
            .open_generation(ActiveRelease::Embedded)
            .unwrap()
            .open_asset("plan")
            .unwrap()
            .read_to_end(&mut bytes)
            .unwrap();
        assert_eq!(bytes, b"entry zero");
        assert!(!fixture.blob_path(b"entry zero").exists());
    };
    read(&mut store);
    assert!(matches!(
        store
            .open_generation(ActiveRelease::Embedded)
            .unwrap()
            .open_asset("../unused"),
        Err(Error::AssetPath(_))
    ));
    let id = fixture.install(&mut store, 1, &[("plan", b"OTA")]);
    let attempt = boot(&mut store, id);
    store.mark_first_pixel(attempt, 0).unwrap();
    assert_eq!(
        store
            .report_unhealthy(attempt, "offline", SCHEMA, 1)
            .unwrap(),
        ActiveRelease::Embedded
    );
    read(&mut fixture.open());
}

#[test]
fn compatible_healthy_recovery_covers_migration_without_embedded() {
    let fixture = Fixture::new();
    let mut store = fixture.open();
    let mut recovery = fixture.manifest(&[("plan", b"recovery")]);
    recovery.schema.max_read = SCHEMA + 1;
    let recovery_id = store
        .stage_update(fixture.signed(1, &recovery).input(), SCHEMA)
        .unwrap();
    let mut candidate = fixture.manifest(&[]);
    candidate.schema.max_read = SCHEMA + 1;
    candidate.schema.writes = SCHEMA + 1;
    store
        .stage_blob(recovery_id, blob(b"recovery").sha256, &b"recovery"[..])
        .unwrap();
    store
        .activate_at(recovery_id, SCHEMA, || Some(NOW))
        .unwrap();
    let attempt = boot(&mut store, recovery_id);
    store.mark_first_pixel(attempt, 0).unwrap();
    store.mark_healthy(attempt, 30_000).unwrap();
    drop(store);

    let mut store = fixture.open();
    let id = store
        .stage_update(fixture.signed(2, &candidate).input(), SCHEMA)
        .unwrap();
    store.activate_at(id, SCHEMA, || Some(NOW)).unwrap();
    store.prune_unreferenced().unwrap();
    let launch = store.begin_launch(SCHEMA + 1).unwrap();
    assert_eq!(launch.active, ActiveRelease::Staged(id));
    store.mark_first_pixel(launch.boot_id.unwrap(), 0).unwrap();
    assert_eq!(
        store
            .report_unhealthy(
                launch.boot_id.unwrap(),
                "offline after migration",
                SCHEMA + 1,
                1,
            )
            .unwrap(),
        ActiveRelease::Staged(recovery_id)
    );
    let mut bytes = Vec::new();
    store
        .open_generation(ActiveRelease::Staged(recovery_id))
        .unwrap()
        .open_asset("plan")
        .unwrap()
        .read_to_end(&mut bytes)
        .unwrap();
    assert_eq!(bytes, b"recovery");
}

#[test]
fn an_authenticated_root_prefix_revokes_keys_even_if_the_chain_later_fails() {
    use exact_trust::{key_id, serialize_root, PublicKeyEntry};
    use ring::signature::{Ed25519KeyPair, KeyPair};

    let mut fixture = Fixture::new();
    let mut store = fixture.open();
    let manifest = fixture.manifest(&[]);
    let revoked = fixture.signed(12, &manifest);
    let new_key = Ed25519KeyPair::from_seed_unchecked(&[8; 32]).unwrap();
    let public_key = new_key.public_key().as_ref().try_into().unwrap();
    let mut successor = fixture.root.clone();
    successor.version += 1;
    let new_role_key = PublicKeyEntry {
        key_id: key_id(&public_key),
        public_key,
    };
    successor.timestamp.keys = vec![new_role_key.clone()];
    successor.targets.keys = vec![new_role_key];
    let successor = fixture.sign(&serialize_root(&successor));
    let chain = [successor.as_slice(), b"broken next root"];
    let mut update = revoked.input();
    update.root_chain = &chain;
    let refusal = store.stage_update(update, SCHEMA).unwrap_err();
    assert!(matches!(refusal, Error::Trust(_)));
    drop(store);

    let mut reopened = fixture.open();
    let revoked = reopened.stage_update(revoked.input(), SCHEMA);
    assert!(
        matches!(
            revoked,
            Err(Error::Trust(TrustError::InsufficientSignatures {
                role: "timestamp",
                ..
            }))
        ),
        "{revoked:?}"
    );
    fixture.key = new_key;
    assert!(reopened
        .stage_update(fixture.signed(12, &manifest).input(), SCHEMA)
        .is_ok());
}

#[test]
fn superseded_transfer_cannot_commit_and_does_not_hold_the_writer_lock() {
    let fixture = Fixture::new();
    let mut download = fixture.open();
    let id = download
        .stage_update(
            fixture
                .signed(1, &fixture.manifest(&[("a", b"first")]))
                .input(),
            SCHEMA,
        )
        .unwrap();
    let bytes = fixture.signed(2, &fixture.manifest(&[("b", b"second")]));
    let mut writer = fixture.open();
    let mut replacement = None;
    let input = CallbackReader {
        action: Some(|| replacement = Some(writer.stage_update(bytes.input(), SCHEMA).unwrap())),
        bytes: b"first",
    };
    assert!(matches!(
        download.stage_blob(id, blob(b"first").sha256, input),
        Err(Error::StaleRelease)
    ));
    assert!(!fixture.blob_path(b"first").exists());
    drop(download);
    let store = fixture.open();
    assert_eq!(
        store.missing_blobs(replacement.unwrap()).unwrap(),
        [blob(b"second")]
    );
    assert_eq!(store.select_launch().unwrap(), ActiveRelease::Embedded);
}

#[test]
fn signed_head_does_not_checkpoint_unused_timestamp_bytes() {
    let mut fixture = Fixture::new();
    fixture.root.freshness = exact_trust::FreshnessPolicy::SignedHead { max_age_secs: 100 };
    let mut store = fixture.open();
    let signed = fixture.signed(1, &fixture.manifest(&[("plan", b"one")]));
    let ignored = vec![b'!'; 64 * 1024];
    let mut update = signed.input();
    update.timestamp = Some(&ignored);
    let id = store.stage_update(update, SCHEMA).unwrap();
    assert!(
        std::fs::metadata(fixture.dir.path().join("stage.json"))
            .unwrap()
            .len()
            < ignored.len() as u64
    );
    store
        .stage_blob(id, blob(b"one").sha256, &b"one"[..])
        .unwrap();
    store.activate_at(id, SCHEMA, || Some(NOW)).unwrap();
    assert_eq!(store.select_launch().unwrap(), ActiveRelease::Staged(id));
}

#[test]
fn stored_manifest_matches_signed_digest_at_each_use() {
    let fixture = Fixture::new();
    let mut store = fixture.open();
    let signed = fixture.signed(1, &fixture.manifest(&[]));
    let release = fixture
        .dir
        .path()
        .join("releases")
        .join(exact_trust::sha256_hex(&signed.manifest));
    let path = release.join("manifest.json");
    let mut changed = fixture.manifest(&[]);
    changed.schema.max_read += 1;
    let changed = serde_json::to_vec(&changed).unwrap();
    assert_eq!(changed.len(), signed.manifest.len());
    std::fs::create_dir_all(&release).unwrap();
    std::fs::write(release.join("pin"), []).unwrap();
    std::fs::write(release.join("envelope.json"), &signed.manifest).unwrap();
    std::fs::write(&path, &changed).unwrap();
    let before = fixture.record();
    assert!(
        matches!(
            store.stage_update(signed.input(), SCHEMA),
            Err(Error::ManifestDigest)
        ),
        "staging must reject a preexisting manifest with the wrong digest"
    );
    assert_only_targets_floor_changed(&before, &fixture.record(), 1);
    assert!(!fixture.dir.path().join("stage.json").exists());

    std::fs::remove_dir_all(&release).unwrap();
    let id = store.stage_update(signed.input(), SCHEMA).unwrap();
    let before = fixture.record();
    std::fs::write(&path, &changed).unwrap();
    assert!(
        matches!(
            store.activate_at(id, SCHEMA, || Some(NOW)),
            Err(Error::ManifestDigest)
        ),
        "activation must reject a stored manifest with the wrong digest"
    );
    assert_eq!(fixture.record(), before);

    std::fs::write(&path, &signed.manifest).unwrap();
    store.activate_at(id, SCHEMA, || Some(NOW)).unwrap();
    let active = fixture.record();
    std::fs::write(&path, &changed).unwrap();
    assert!(
        matches!(
            store.open_generation(ActiveRelease::Staged(id)),
            Err(Error::ManifestDigest)
        ),
        "generation opening must reject a stored manifest with the wrong digest"
    );
    assert_eq!(fixture.record(), active);
}

#[test]
fn embedded_root_upgrade_revokes_old_keys_and_preserves_floors() {
    use exact_trust::{key_id, PublicKeyEntry};
    use ring::signature::{Ed25519KeyPair, KeyPair};

    let mut fixture = Fixture::new();
    let manifest = fixture.manifest(&[]);
    let mut store = fixture.open();
    fixture.install(&mut store, 12, &[]);
    let old = fixture.signed(13, &manifest);
    let old_ext = fixture.open();
    drop(store);

    fixture.root.version = 2;
    fixture.key = Ed25519KeyPair::from_seed_unchecked(&[8; 32]).unwrap();
    let public_key = fixture.key.public_key().as_ref().try_into().unwrap();
    let key = PublicKeyEntry {
        key_id: key_id(&public_key),
        public_key,
    };
    fixture.root.root.keys = vec![key.clone()];
    fixture.root.targets.keys = vec![key.clone()];
    fixture.root.timestamp.keys = vec![key];
    let mut store = fixture.open();
    assert!(matches!(
        store.begin_launch(SCHEMA).unwrap().active,
        ActiveRelease::Staged(_)
    ));
    drop(store);
    let mut store = old_ext;
    assert!(
        matches!(
            store.stage_update(old.input(), SCHEMA),
            Err(Error::Trust(TrustError::InsufficientSignatures {
                role: "timestamp",
                ..
            }))
        ),
        "the embedded root must revoke the previous binary's keys"
    );
    drop(store);
    let mut store = fixture.open();
    let lower = fixture.signed_with(11, &manifest, |_| {}, |t| t.timestamp_seq = 13);
    assert!(matches!(
        store.stage_update(lower.input(), SCHEMA),
        Err(Error::Trust(TrustError::TargetsRollback {
            seq: 11,
            floor: 12
        }))
    ));
    // The timestamp keys are new, so their numbers start again, as after an online root.
    let lower = fixture.signed_with(13, &manifest, |_| {}, |t| t.timestamp_seq = 11);
    store.stage_update(lower.input(), SCHEMA).unwrap();
    let next = fixture.signed(13, &manifest);
    let mut rolled_back = next.input();
    rolled_back.now = Some(NOW - CLOCK_SKEW_SECS - 2);
    assert!(matches!(
        store.stage_update(rolled_back, SCHEMA),
        Err(Error::Trust(TrustError::ClockRollback { .. }))
    ));
    assert!(store.stage_update(next.input(), SCHEMA).is_ok());
}

#[test]
fn missing_trust_cannot_reset_an_initialized_store() {
    let fixture = Fixture::new();
    let mut store = fixture.open();
    let path = fixture.dir.path().join("trust.json");
    assert!(path.is_file(), "a new store must persist initial trust");
    let current = fixture.install(&mut store, 12, &[]);
    drop(store);
    std::fs::remove_file(&path).unwrap();
    let mut store = fixture.open();
    let before = fixture.record();
    let refusal = store.stage_update(fixture.signed(1, &fixture.manifest(&[])).input(), SCHEMA);
    assert!(
        refusal.is_err() && !path.exists(),
        "an initialized store must refuse online updates without trust"
    );
    assert_eq!(
        store.select_launch().unwrap(),
        ActiveRelease::Staged(current)
    );
    assert_eq!(fixture.record(), before);
}

#[test]
fn activation_commits_the_reverified_clock_floor() {
    let mut fixture = Fixture::new();
    fixture.root.expires_at = NOW + 1000;
    let mut store = fixture.open();
    let manifest = fixture.manifest(&[]);
    let signed = fixture.signed_with(
        12,
        &manifest,
        |t| {
            t.issued_at = NOW + 100;
            t.expires_at = NOW + 200;
        },
        |t| {
            t.issued_at = NOW + 100;
            t.expires_at = NOW + 200;
        },
    );
    let id = store.stage_update(signed.input(), SCHEMA).unwrap();
    store.activate_at(id, SCHEMA, || Some(NOW + 100)).unwrap();
    drop(store);

    let mut store = fixture.open();
    let next = fixture.signed(13, &manifest);
    let mut input = next.input();
    input.now = Some(NOW - 250);
    assert!(
        matches!(
            store.stage_update(input, SCHEMA),
            Err(Error::Trust(TrustError::ClockRollback {
                now: 9750,
                time_floor: 10100
            }))
        ),
        "activation must persist the reverified clock floor"
    );
    assert_eq!(store.select_launch().unwrap(), ActiveRelease::Staged(id));
}

#[test]
fn retry_replaces_a_corrupt_blob() {
    let fixture = Fixture::new();
    let mut store = fixture.open();
    let bytes = b"good";
    let signed = fixture.signed(1, &fixture.manifest(&[("a", bytes)]));
    let id = store.stage_update(signed.input(), SCHEMA).unwrap();
    store
        .stage_blob(id, blob(bytes).sha256, &bytes[..])
        .unwrap();
    std::fs::write(fixture.blob_path(bytes), b"evil").unwrap();
    assert!(
        store.stage_blob(id, blob(bytes).sha256, &bytes[..]).is_ok(),
        "retry must replace the corrupt inode with the verified bytes"
    );
    assert_eq!(std::fs::read(fixture.blob_path(bytes)).unwrap(), bytes);
    store.activate_at(id, SCHEMA, || Some(NOW)).unwrap();
}

#[test]
fn asset_reader_stops_at_the_verified_length_after_append() {
    use std::io::{Seek, SeekFrom, Write};
    let fixture = Fixture::new();
    let mut store = fixture.open();
    let id = fixture.install(&mut store, 1, &[("plan", b"good")]);
    let generation = store.open_generation(ActiveRelease::Staged(id)).unwrap();
    let mut asset = generation.open_asset("plan").unwrap();
    std::fs::OpenOptions::new()
        .append(true)
        .open(fixture.blob_path(b"good"))
        .unwrap()
        .write_all(b"!")
        .unwrap();
    let mut bytes = Vec::new();
    asset.read_to_end(&mut bytes).unwrap();
    assert_eq!(bytes, b"good", "asset reader must stop at verified length");
    asset.seek(SeekFrom::Start(5)).unwrap();
    assert_eq!(asset.read(&mut [0]).unwrap(), 0);
    assert!(matches!(
        generation.open_asset("plan"),
        Err(Error::BlobLength)
    ));
    std::fs::write(fixture.blob_path(b"good"), b"good").unwrap();
    let mut asset = generation.open_asset("plan").unwrap();
    std::fs::OpenOptions::new()
        .write(true)
        .open(fixture.blob_path(b"good"))
        .unwrap()
        .write_all(b"evil")
        .unwrap();
    bytes.clear();
    asset.read_to_end(&mut bytes).unwrap();
    assert_eq!(
        bytes, b"good",
        "asset reader must preserve the verified snapshot"
    );
}

#[test]
fn overlapping_launches_leave_the_original_attempt_in_charge() {
    let fixture = Fixture::new();
    let mut app = fixture.open();
    let id = fixture.install(&mut app, 1, &[]);
    let owner = boot(&mut app, id);
    let record = fixture.record();
    let mut extension = fixture.open();
    for _ in 0..2 {
        let launch = extension.begin_launch(SCHEMA).unwrap();
        assert_eq!(launch.active, ActiveRelease::Staged(id));
        assert_eq!(
            launch.boot_id, None,
            "a live launch owner must keep its boot attempt"
        );
        assert_eq!(fixture.record(), record);
    }
    app.mark_first_pixel(owner, 0).unwrap();
    app.mark_healthy(owner, 30_000).unwrap();
    drop(app);
    assert_ne!(boot(&mut extension, id), owner);
    assert!(extension.quarantined().unwrap().is_empty());
}

#[test]
fn marker_installed_before_pixel_classifies_a_signal_across_the_transition() {
    let fixture = Fixture::new();
    let mut store = fixture.open();
    let id = fixture.install(&mut store, 1, &[]);
    let first = boot(&mut store, id);
    let marker = store
        .crash_marker(first)
        .expect("a crash marker must be available before first pixel");
    assert!(marker.mark(99));
    store.mark_first_pixel(first, 100).unwrap();
    drop(store);

    let mut store = fixture.open();
    let second = boot(&mut store, id);
    let marker = store.crash_marker(second).unwrap();
    store.mark_first_pixel(second, 100).unwrap();
    assert!(marker.mark(101));
    drop(store);

    assert_demoted(&fixture, &mut fixture.open(), id, "abnormal-exits");
}

#[test]
fn automatic_recovery_keeps_the_only_schema_compatible_release() {
    let mut fixture = Fixture::new();
    fixture.embedded.schema.max_read = SCHEMA + 1;
    let mut store = fixture.open();
    let mut manifest = fixture.manifest(&[]);
    manifest.schema.max_read = SCHEMA + 1;
    manifest.schema.writes = SCHEMA + 1;
    let id = store
        .stage_update(fixture.signed(1, &manifest).input(), SCHEMA)
        .unwrap();
    store.activate_at(id, SCHEMA, || Some(NOW)).unwrap();
    drop(store);

    fixture.embedded.schema = schema();
    fixture.envelope.embedded_bundle_id = "other entry zero".into();
    let mut prior = None;
    for _ in 0..3 {
        let launch = fixture
            .open()
            .begin_launch(SCHEMA + 1)
            .expect("recovery must allow launch when only the active release reads the schema");
        assert_eq!(launch.active, ActiveRelease::Staged(id));
        assert!(launch.boot_id.is_some());
        assert_ne!(launch.boot_id, prior);
        prior = launch.boot_id;
    }
    let record: serde_json::Value = serde_json::from_slice(&fixture.record()).unwrap();
    assert_eq!(record["fr"], serde_json::to_value(prior).unwrap());
    assert!(fixture.open().quarantined().unwrap().is_empty());
}

#[test]
fn gc_reclaims_abandoned_transfers_and_keeps_a_live_transfer() {
    let fixture = Fixture::new();
    let mut store = fixture.open();
    let signed = fixture.signed(1, &fixture.manifest(&[("a", b"first")]));
    let id = store.stage_update(signed.input(), SCHEMA).unwrap();
    let mut collector = fixture.open();
    let tmp = fixture.dir.path().join("tmp");
    std::fs::create_dir_all(&tmp).unwrap();
    let abandoned = tmp.join("abandoned");
    std::fs::create_dir(&abandoned).unwrap();
    std::fs::write(abandoned.join("payload"), b"abandoned").unwrap();
    let input = CallbackReader {
        action: Some(|| {
            let live: Vec<_> = std::fs::read_dir(&tmp)
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .filter(|path| *path != abandoned)
                .collect();
            assert_eq!(live.len(), 1, "a live transfer must be staged inside tmp");
            collector.prune_unreferenced().unwrap();
            assert!(
                !abandoned.exists(),
                "collection must reclaim an abandoned transfer"
            );
            assert!(
                live[0].exists(),
                "collection must keep an in-progress transfer"
            );
        }),
        bytes: b"first",
    };
    store.stage_blob(id, blob(b"first").sha256, input).unwrap();
    assert_eq!(
        std::fs::read(fixture.blob_path(b"first")).unwrap(),
        b"first"
    );
    assert_eq!(std::fs::read_dir(&tmp).unwrap().count(), 0);
}

#[cfg(target_os = "linux")]
#[test]
fn opening_many_assets_holds_one_generation_pin() {
    let fixture = Fixture::new();
    let mut store = fixture.open();
    let entries: Vec<_> = (0u16..128)
        .map(|i| (format!("asset-{i}"), i.to_le_bytes()))
        .collect();
    let assets: Vec<_> = entries
        .iter()
        .map(|(name, data)| (name.as_str(), data.as_slice()))
        .collect();
    let id = fixture.install(&mut store, 1, &assets);
    let descriptors = || {
        std::fs::read_dir("/proc/self/fd")
            .unwrap()
            .filter_map(|entry| std::fs::read_link(entry.ok()?.path()).ok())
            .filter(|name| name.starts_with(fixture.dir.path()))
            .count()
    };
    let before = descriptors();
    let generation = store.open_generation(ActiveRelease::Staged(id)).unwrap();
    assert_eq!(
        descriptors(),
        before + 1,
        "a generation must hold exactly one pin"
    );
    let mut asset = generation.open_asset("asset-127").unwrap();
    assert_eq!(descriptors(), before + 1);
    fixture.install(&mut store, 2, &[]);
    store.prune_unreferenced().unwrap();
    assert_eq!(generation.open_asset("asset-0").unwrap().bytes().count(), 2);
    drop(generation);
    store.prune_unreferenced().unwrap();
    assert_eq!(descriptors(), before);
    let mut bytes = Vec::new();
    asset.read_to_end(&mut bytes).unwrap();
    assert_eq!(bytes, 127u16.to_le_bytes());
    assert!(!fixture.blob_path(&bytes).exists());
}

#[test]
fn portable_verification_reports_both_trust_commits_before_manifest_refusal() {
    use exact_trust::RingEd25519Verifier;

    let fixture = Fixture::new();
    let mut successor = fixture.root.clone();
    successor.version = 2;
    let successor = fixture.sign(&exact_trust::serialize_root(&successor));
    let chain = [successor.as_slice()];
    let mut signed = fixture.signed(12, &fixture.manifest(&[]));
    signed.manifest.pop();

    let root = verify_root_chain(
        &fixture.bootstrap(),
        Some(NOW),
        &chain,
        &RingEd25519Verifier,
        Default::default(),
    )
    .unwrap();
    let mut persisted = root.next_state.clone();
    assert!(root.rotated);
    assert_eq!(persisted.root_version, 2);
    assert_eq!(persisted.root_bytes, successor);
    assert_eq!(persisted.targets_seq_floor, 0);

    let release = verify_release(
        &root,
        Some(NOW),
        Some(&signed.timestamp),
        &signed.targets,
        &RingEd25519Verifier,
        Default::default(),
    )
    .unwrap();
    persisted.clone_from(&release.next_state);
    assert_eq!(persisted.root_version, 2);
    assert_eq!(persisted.targets_seq_floor, 12);
    assert_eq!(persisted.timestamp_seq_floor, 12);
    assert!(
        matches!(
            verify_head(&release, &signed.manifest, &fixture.envelope),
            Err(Error::ManifestLength)
        ),
        "portable content refusal must report the signed manifest length mismatch"
    );
    assert_eq!(persisted.targets_seq_floor, 12);
}

#[test]
fn compact_receipt_remains_bound_to_the_activated_manifest() {
    let mut fixture = Fixture::new();
    let mut store = fixture.open();
    let manifest = fixture.manifest(&[]);
    let signed = fixture.signed(1, &manifest);
    let id = store.stage_update(signed.input(), SCHEMA).unwrap();
    let path = fixture
        .dir
        .path()
        .join("releases")
        .join(exact_trust::sha256_hex(&signed.manifest))
        .join("envelope.json");
    let mut changed = manifest;
    changed.schema.max_read += 1;
    let before = fixture.record();
    std::fs::write(&path, serde_json::to_vec(&changed).unwrap()).unwrap();
    assert!(
        matches!(
            store.activate_at(id, SCHEMA, || Some(NOW)),
            Err(Error::CompatibilityReceipt)
        ),
        "activation must bind the compatibility receipt to the verified manifest"
    );
    assert_eq!(fixture.record(), before);
    std::fs::write(&path, &signed.manifest).unwrap();
    store.activate_at(id, SCHEMA, || Some(NOW)).unwrap();
    drop(store);

    let installed = fixture.record();
    fixture.envelope.embedded_bundle_id = "next binary".into();
    std::fs::write(&path, serde_json::to_vec(&changed).unwrap()).unwrap();
    assert!(
        matches!(
            fixture.open().begin_launch(SCHEMA),
            Err(Error::CompatibilityReceipt)
        ),
        "binary upgrade must refuse a replaced compatibility receipt"
    );
    assert_eq!(fixture.record(), installed);
}
