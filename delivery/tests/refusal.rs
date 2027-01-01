//! What a store keeps about the last refused update (LLP 1172.014 E8).
#[allow(dead_code)]
mod common;

use common::{Fixture, Signed, SCHEMA};
use exact_delivery::RefusedReason::{self, *};
use exact_delivery::{ActiveRelease, Delivery, Error, Refusal, ReleaseId};
use ring::signature::Ed25519KeyPair;

const ONE: &[(&str, &[u8])] = &[("main.plan", b"plan one")];

fn metadata(signed: &Signed) -> Vec<u8> {
    let text = |bytes: &[u8]| String::from_utf8(bytes.to_vec()).unwrap();
    serde_json::to_vec(&serde_json::json!({
        "timestamp": text(&signed.timestamp),
        "targets": text(&signed.targets),
        "manifest": text(&signed.manifest),
    }))
    .unwrap()
}

/// Stages `signed` as a host does, which keeps a refusal.
fn stage(store: &mut Delivery, signed: &Signed) -> Result<ReleaseId, Error> {
    let staged = store.stage_update(signed.input(), SCHEMA);
    if let Err(error) = &staged {
        let refusal = store.refusal(error, &metadata(signed));
        store.set_refused(Some(refusal)).unwrap();
    }
    staged
}

fn refused(store: &Delivery) -> Option<(RefusedReason, u64)> {
    let refusal = store.refused().unwrap()?;
    Some((refusal.reason, refusal.sequence))
}

fn select(fixture: &Fixture, store: &mut Delivery, sequence: u64) -> ReleaseId {
    let id = fixture.install(store, sequence, ONE);
    store.set_refused(None).unwrap();
    id
}

#[test]
fn a_refused_release_gives_its_reason_and_a_trusted_sequence() {
    let mut fixture = Fixture::new();
    let mut store = fixture.open();
    assert_eq!(refused(&store), None);
    select(&fixture, &mut store, 5);
    assert_eq!(refused(&store), None);

    let forged = |mut signed: Signed| {
        let end = signed.timestamp.len() - 2;
        signed.timestamp[end] = if signed.timestamp[end] == b'0' {
            b'1'
        } else {
            b'0'
        };
        signed
    };
    stage(
        &mut store,
        &forged(fixture.signed(6, &fixture.manifest(ONE))),
    )
    .unwrap_err();
    assert_eq!(refused(&store), Some((Signature, 0)));

    // The first copy of an old publication has an old timestamp too. The second was signed again.
    for timestamp in [4, 7] {
        let old = fixture.signed_with(
            4,
            &fixture.manifest(ONE),
            |_| {},
            |meta| meta.timestamp_seq = timestamp,
        );
        stage(&mut store, &old).unwrap_err();
        assert_eq!(refused(&store), Some((Sequence, 4)), "{timestamp}");
        store.set_refused(None).unwrap();
    }
    // Other content under the running sequence.
    let other = fixture.manifest(&[("main.plan", b"plan two")]);
    let again = fixture.signed_with(5, &other, |_| {}, |meta| meta.timestamp_seq = 9);
    stage(&mut store, &again).unwrap_err();
    assert_eq!(refused(&store), Some((Sequence, 5)));

    let mut needs = fixture.manifest(ONE);
    needs.linked_capabilities.insert("unknown part".into());
    stage(&mut store, &fixture.signed(10, &needs)).unwrap_err();
    assert_eq!(refused(&store), Some((Incompatible, 10)));

    let mut signed = fixture.signed(11, &fixture.manifest(ONE));
    signed.manifest[0] ^= 1;
    stage(&mut store, &signed).unwrap_err();
    assert_eq!(refused(&store), Some((Content, 11)));

    // Root 1 does not open this one.
    stage(&mut store, &fixture.signed(2 << 40, &fixture.manifest(ONE))).unwrap_err();
    assert_eq!(refused(&store), Some((Sequence, 2 << 40)));

    fixture.key = Ed25519KeyPair::from_seed_unchecked(&[8; 32]).unwrap();
    stage(&mut store, &fixture.signed(12, &fixture.manifest(ONE))).unwrap_err();
    assert_eq!(refused(&store), Some((Signature, 0)));
}

#[test]
fn a_refusal_survives_a_restart_until_an_update_is_selected() {
    let fixture = Fixture::new();
    let store = fixture.open();
    let last = Refusal::new(&Error::BlobDigest, 3);
    store.set_refused(Some(last)).unwrap();
    let mut store = fixture.restart(store);
    assert_eq!(refused(&store), Some((Content, 3)));
    select(&fixture, &mut store, 4);
    assert_eq!(refused(&fixture.restart(store)), None);
}

#[test]
fn a_rollback_is_the_last_refusal_until_the_next_one() {
    let fixture = Fixture::new();
    let mut store = fixture.open();
    let id = select(&fixture, &mut store, 1);
    for _ in 0..2 {
        assert_eq!(refused(&store), None);
        let launch = store.begin_launch(SCHEMA).unwrap();
        assert_eq!(launch.active, ActiveRelease::Staged(id));
        store = fixture.restart(store);
    }
    let launch = store.begin_launch(SCHEMA).unwrap();
    assert_eq!(launch.active, ActiveRelease::Embedded);
    assert_eq!(refused(&store), Some((Boot, 1)));
    let mut store = fixture.restart(store);
    assert_eq!(refused(&store), Some((Boot, 1)));

    // The origin still offers the release.
    let offered = fixture.signed(1, &fixture.manifest(ONE));
    let refusal = stage(&mut store, &offered).unwrap_err();
    assert!(matches!(refusal, Error::Quarantined), "{refusal:?}");
    assert_eq!(refused(&store), Some((Boot, 1)));

    store
        .set_refused(Some(Refusal {
            reason: Network,
            sequence: 0,
        }))
        .unwrap();
    assert_eq!(refused(&store), Some((Network, 0)));
    select(&fixture, &mut store, 2);
    assert_eq!(refused(&store), None);
}

/// A store that a build without refusals wrote has no record of them.
#[test]
fn a_rollback_is_named_in_the_store_of_an_earlier_build_only_if_it_follows_the_upgrade() {
    let fixture = Fixture::new();
    let record = fixture.dir.path().join("refused.json");
    let mut store = fixture.open();
    for (sequence, last) in [(1, None), (2, Some((Boot, 2)))] {
        fixture.install(&mut store, sequence, ONE);
        for _ in 0..2 {
            store.begin_launch(SCHEMA).unwrap();
            store = fixture.restart(store);
        }
        if last.is_none() {
            store.begin_launch(SCHEMA).unwrap();
        }
        std::fs::remove_file(&record).ok();
        store = fixture.restart(store);
        store.begin_launch(SCHEMA).unwrap();
        assert_eq!(store.select_launch().unwrap(), ActiveRelease::Embedded);
        assert_eq!(refused(&store), last);
    }
}

#[test]
fn a_host_reads_each_reason_by_its_name() {
    let names = RefusedReason::ALL.map(RefusedReason::as_str);
    let listed = [
        "network",
        "signature",
        "sequence",
        "incompatible",
        "content",
        "storage",
        "boot",
    ];
    assert_eq!(names, listed);
    for reason in RefusedReason::ALL {
        assert_eq!(serde_json::to_value(reason).unwrap(), reason.as_str());
    }
}

#[test]
fn incompatible_stage_keeps_its_reason_on_restart_and_reoffer() {
    let fixture = Fixture::new();
    let mut store = fixture.open();
    fixture.install(&mut store, 1, ONE);
    let offered = fixture.signed(2, &fixture.manifest(ONE));
    let id = stage(&mut store, &offered).unwrap();
    store.reject_staged(id).unwrap();
    let mut store = fixture.restart(store);
    let restarted = refused(&store);
    stage(&mut store, &offered).unwrap_err();
    let incompatible = Some((Incompatible, 2));
    assert_eq!((restarted, refused(&store)), (incompatible, incompatible));
}
