#[allow(dead_code)]
mod common;
use common::*;
use exact_delivery::{prepare::*, *};
use std::fs;

fn setup() -> (Fixture, DeliveryBootstrap) {
    let mut f = Fixture::new();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    f.root.issued_at = now - 60;
    f.root.expires_at = now + 3600;
    f.envelope.target = MAC_TARGET.into();
    f.envelope.linked_capabilities.clear();
    f.envelope.linked_capabilities.insert(MAC_HOST.into());
    let boot=serde_json::from_value(serde_json::json!({
        "domain":f.root.domain,"channel":f.root.channel,"origin":"https://updates.example/app",
        "root_version":1,"root_text":String::from_utf8(f.bootstrap().root_bytes).unwrap(),
        "target":MAC_TARGET,"runtime_abi":f.envelope.runtime_abi,"plan_format":f.envelope.plan_format,"schema_version":1,
        "grants":f.envelope.grants,"linked_capabilities":f.envelope.linked_capabilities
    })).unwrap();
    (f, boot)
}

#[test]
fn a_shipped_mac_plan_must_match_its_bootstrap() {
    let (f, mut boot) = setup();
    let path = f.dir.path().join("delivery.json");
    fs::write(path.with_file_name("plan.bin"), b"shipped").unwrap();
    boot.linked_capabilities
        .insert(format!("{MAC_PLAN}{}", exact_trust::sha256_hex(b"shipped")));
    assert_eq!(mac_embedded_plan(&path, &boot).unwrap(), b"shipped");
    fs::write(path.with_file_name("plan.bin"), b"another build").unwrap();
    assert!(mac_embedded_plan(&path, &boot)
        .unwrap_err()
        .to_string()
        .contains("same shipped Mac build"));
}

fn reads(old: &[u8], new: &[u8], newest: Option<&[u8]>) -> std::result::Result<bool, String> {
    if old == b"required" && new == b"short" && newest != Some(new) {
        return Err("cart.rating cannot be read".into());
    }
    Ok(old != b"unknown")
}

/// The roots of a stream that was never renewed.
fn only(app: &DeliveryBootstrap) -> RootList {
    RootList::first(app.root_text.clone()).unwrap()
}

const NEEDS: PlanNeeds = PlanNeeds {
    installed: |_, _, _, _, _, _| Ok(true),
    persisted: reads,
};

fn signed(f: &Fixture, sequence: u64, manifest: &BundleManifest) -> Vec<u8> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let signed = f.signed_with(
        sequence,
        manifest,
        |t| {
            t.issued_at = now - 2;
            t.expires_at = now + 600;
        },
        |t| {
            t.issued_at = now - 1;
            t.expires_at = now + 600;
        },
    );
    serde_json::to_vec(&host::SignedUpdateMetadata {
        root_chain: vec![],
        timestamp: Some(String::from_utf8(signed.timestamp).unwrap()),
        targets: String::from_utf8(signed.targets).unwrap(),
        manifest: String::from_utf8(signed.manifest).unwrap(),
    })
    .unwrap()
}

#[test]
fn a_mac_publish_compares_only_the_shipped_build_and_newest_release() {
    let (f, boot) = setup();
    let resources = f.dir.path().join("resources");
    let origin = f.dir.path().join("origin");
    fs::create_dir(&resources).unwrap();
    fs::create_dir(&origin).unwrap();
    // Unfinished and unrelated files do not describe a published release.
    fs::create_dir(origin.join("archive")).unwrap();
    fs::write(origin.join("archive/stray"), b"unfinished").unwrap();
    for (seq, plan) in [
        (1, b"required".as_slice()),
        (2, b"bridge".as_slice()),
        (3, b"short".as_slice()),
        (4, b"required".as_slice()),
    ] {
        let assets = [("plan.bin", plan), (VECTORS, b"".as_slice())];
        let mut manifest = f.manifest(&assets);
        manifest
            .linked_capabilities
            .extend(FEATURE_HOSTS[0].plan_files(&manifest.assets));
        for (name, bytes) in assets {
            fs::write(resources.join(name), bytes).unwrap();
        }
        let result = publish_mac(
            &origin,
            &resources,
            &boot,
            b"shipped",
            &manifest,
            NEEDS,
            &only(&boot),
            |_| Ok(signed(&f, seq, &manifest)),
        )
        .unwrap();
        assert_eq!(
            result,
            if seq == 1 {
                "shipped build"
            } else {
                "shipped build and newest release"
            }
        );
    }
    assert_eq!(fs::read_dir(origin.join("archive")).unwrap().count(), 1);
    let head = fs::read(origin.join("update.json")).unwrap();
    let manifest = f.manifest(&[("plan.bin", b"short"), (VECTORS, b"")]);
    fs::write(resources.join("plan.bin"), b"short").unwrap();
    let error = publish_mac(
        &origin,
        &resources,
        &boot,
        b"shipped",
        &manifest,
        NEEDS,
        &only(&boot),
        |_| panic!("must compare before signing"),
    )
    .unwrap_err();
    assert!(error.to_string().contains("cart.rating"));
    assert_eq!(fs::read(origin.join("update.json")).unwrap(), head);
}

#[test]
fn a_mac_build_can_name_the_published_sequence_as_its_floor() {
    let (f, mut boot) = setup();
    let last = 20_270_101_120_000;
    boot.targets_seq_floor = last;
    let resources = f.dir.path().join("resources");
    let origin = f.dir.path().join("origin");
    fs::create_dir(&resources).unwrap();
    fs::create_dir_all(origin.join("blobs")).unwrap();
    let assets = [("plan.bin", b"short".as_slice()), (VECTORS, b"".as_slice())];
    let mut manifest = f.manifest(&assets);
    let files = FEATURE_HOSTS[0].plan_files(&manifest.assets);
    manifest.linked_capabilities.extend(files);
    for (name, bytes) in assets {
        fs::write(resources.join(name), bytes).unwrap();
        let hash = exact_trust::sha256_hex(bytes);
        fs::write(origin.join("blobs").join(hash), bytes).unwrap();
    }
    fs::write(origin.join("update.json"), signed(&f, last, &manifest)).unwrap();
    let candidate = (&manifest, &b"short"[..]);
    let checked = mac_saved_states(&origin, &boot, b"shipped", candidate, NEEDS, &only(&boot));
    let compared = "shipped build and newest release".to_owned();
    assert_eq!(checked.unwrap(), (compared.clone(), Some(last)));
    let published = publish_mac(
        &origin,
        &resources,
        &boot,
        b"shipped",
        &manifest,
        NEEDS,
        &only(&boot),
        |before| {
            assert_eq!(before.unwrap().0, last);
            Ok(signed(&f, last + 1, &manifest))
        },
    );
    assert_eq!(published.unwrap(), compared);
}

#[test]
fn a_mac_receipt_names_the_releases_it_compares() {
    let (f, boot) = setup();
    let origin = f.dir.path().join("origin");
    fs::create_dir_all(origin.join("blobs")).unwrap();
    let candidate = f.manifest(&[("plan.bin", b"short"), (VECTORS, b"")]);
    let head = |bytes: &[u8], runnable: bool| {
        let mut manifest = f.manifest(&[("plan.bin", bytes), (VECTORS, b"")]);
        manifest
            .linked_capabilities
            .extend(FEATURE_HOSTS[0].plan_files(&manifest.assets));
        if !runnable {
            manifest
                .linked_capabilities
                .insert("host.macos.v1.kind.absent".into());
        }
        fs::write(
            origin.join("blobs").join(exact_trust::sha256_hex(bytes)),
            bytes,
        )
        .unwrap();
        fs::write(origin.join("update.json"), signed(&f, 7, &manifest)).unwrap();
    };
    head(b"unknown", true);
    let check = || {
        mac_saved_states(
            &origin,
            &boot,
            b"required",
            (&candidate, b"short"),
            NEEDS,
            &only(&boot),
        )
    };
    assert!(check().unwrap_err().to_string().contains("cart.rating"));
    let check = || {
        mac_saved_states(
            &origin,
            &boot,
            b"shipped",
            (&candidate, b"short"),
            NEEDS,
            &only(&boot),
        )
    };
    assert_eq!(
        check().unwrap().0,
        "shipped build; newest release not compared (plan cannot be read)"
    );
    head(b"required", false);
    assert_eq!(
        check().unwrap().0,
        "shipped build; newest release not compared (installed binary cannot run it)"
    );
    head(b"short", true);
    assert_eq!(
        mac_saved_states(
            &origin,
            &boot,
            b"required",
            (&candidate, b"short"),
            NEEDS,
            &only(&boot)
        )
        .unwrap()
        .0,
        "shipped build and newest release"
    );
}

#[test]
fn a_mac_build_whose_root_ran_out_takes_releases_under_a_renewed_root() {
    let (mut f, _) = setup();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    f.root.issued_at = now - 200;
    f.root.expires_at = now - 100;
    let root = |f: &Fixture| String::from_utf8(f.bootstrap().root_bytes).unwrap();
    let shipped = root(&f);
    f.root.version = 2;
    f.root.issued_at = now - 50;
    f.root.expires_at = now + 3600;
    let renewed = root(&f);

    let resources = f.dir.path().join("resources");
    let origin = f.dir.path().join("origin");
    fs::create_dir(&resources).unwrap();
    fs::create_dir(&origin).unwrap();
    let assets = [("plan.bin", b"short".as_slice()), (VECTORS, b"".as_slice())];
    let mut manifest = f.manifest(&assets);
    let plan = FEATURE_HOSTS[0].plan_files(&manifest.assets);
    manifest.linked_capabilities.extend(plan);
    for (name, bytes) in assets {
        fs::write(resources.join(name), bytes).unwrap();
    }
    let boot = |version: u64, root: &str| {
        serde_json::to_vec(&serde_json::json!({
            "domain":f.root.domain,"channel":f.root.channel,"origin":"https://updates.example/app",
            "root_version":version,"root_text":root,"target":MAC_TARGET,
            "runtime_abi":f.envelope.runtime_abi,"plan_format":f.envelope.plan_format,
            "schema_version":1,"grants":f.envelope.grants,
            "linked_capabilities":manifest.linked_capabilities
        }))
        .unwrap()
    };
    let path = f.dir.path().join("delivery.json");
    fs::write(&path, boot(1, &shipped)).unwrap();
    let installed = mac_build(&path).unwrap();
    // The source of the app has the renewed root.
    fs::write(resources.join("delivery.json"), boot(2, &renewed)).unwrap();
    let listed = serde_json::to_vec(&manifest.assets).unwrap();
    fs::write(resources.join("delivery-assets.json"), listed).unwrap();
    let first = only(&installed);
    let mut roots = only(&installed);
    roots.push(renewed.clone()).unwrap();
    let built = mac_manifest(&installed, f.dir.path(), &resources, &roots).unwrap();
    assert_eq!(built.assets, manifest.assets);
    // Another root 1 is not a renewal.
    let mut other = Fixture::new();
    other.root.issued_at += 1;
    fs::write(resources.join("delivery.json"), boot(1, &root(&other))).unwrap();
    let error = mac_manifest(&installed, f.dir.path(), &resources, &roots).unwrap_err();
    assert!(error.to_string().contains("same delivery.json"), "{error}");

    // A later version number alone is no renewal, whatever signed it.
    fs::write(resources.join("delivery.json"), boot(2, &renewed)).unwrap();
    assert!(mac_manifest(&installed, f.dir.path(), &resources, &first).is_err());
    let mut forged = f.root.clone();
    forged.issued_at -= 1;
    let forged = String::from_utf8(f.sign(&exact_trust::serialize_root(&forged))).unwrap();
    fs::write(resources.join("delivery.json"), boot(2, &forged)).unwrap();
    let error = mac_manifest(&installed, f.dir.path(), &resources, &roots).unwrap_err();
    assert!(error.to_string().contains("same delivery.json"), "{error}");

    // A source with an earlier root than the shipped build is not a renewal either.
    fs::write(&path, boot(2, &renewed)).unwrap();
    fs::write(resources.join("delivery.json"), boot(1, &shipped)).unwrap();
    let error =
        mac_manifest(&mac_build(&path).unwrap(), f.dir.path(), &resources, &roots).unwrap_err();
    assert!(error.to_string().contains("same delivery.json"), "{error}");

    let signatures = std::cell::Cell::new(0);
    let publish = |sequence: u64, roots: &RootList| {
        let bytes = signed(&f, sequence, &manifest);
        let mut update: host::SignedUpdateMetadata = serde_json::from_slice(&bytes).unwrap();
        update.root_chain = roots.published().cloned().collect();
        publish_mac(
            &origin,
            &resources,
            &installed,
            b"shipped",
            &manifest,
            NEEDS,
            roots,
            |_| {
                signatures.set(signatures.get() + 1);
                Ok(serde_json::to_vec(&update).unwrap())
            },
        )
    };
    publish(1, &roots).unwrap();
    assert_eq!(
        publish(2, &roots).unwrap(),
        "shipped build and newest release"
    );
    let error = publish(3, &first).unwrap_err();
    assert!(error.to_string().contains("newest roots.json"), "{error}");
    assert_eq!(signatures.get(), 2, "a refusal must not use up a sequence");
}

/// Root `version` of the fixture's stream, all signed by one root key.
fn later(f: &Fixture, version: u64, new_targets: bool) -> String {
    let mut root = f.root.clone();
    root.version = version;
    if new_targets {
        let public_key = [9; 32];
        root.targets.keys = vec![exact_trust::PublicKeyEntry {
            key_id: exact_trust::key_id(&public_key),
            public_key,
        }];
    }
    String::from_utf8(f.sign(&exact_trust::serialize_root(&root))).unwrap()
}

#[test]
fn a_new_mac_build_verifies_a_release_under_an_earlier_root() {
    let (f, shipped) = setup();
    let origin = f.dir.path().join("origin");
    fs::create_dir_all(origin.join("blobs")).unwrap();
    let plan = exact_trust::sha256_hex(b"required");
    fs::write(origin.join("blobs").join(plan), b"required").unwrap();
    let mut manifest = f.manifest(&[("plan.bin", b"required"), (VECTORS, b"")]);
    let files = FEATURE_HOSTS[0].plan_files(&manifest.assets);
    manifest.linked_capabilities.extend(files);

    // The release was signed under root `signed`, for a build that held root `held`.
    for (held, signed_under, version, new_targets) in [
        (1, 1, 2, true),
        (1, 2, 3, false),
        (1, 2, 3, true),
        (2, 2, 3, true),
    ] {
        let mut roots = only(&shipped);
        for v in 2..=version {
            let root = later(&f, v, new_targets && v == version);
            roots.push(root).unwrap();
        }
        let mut update: host::SignedUpdateMetadata =
            serde_json::from_slice(&signed(&f, 7, &manifest)).unwrap();
        let chain = &roots.roots()[held..signed_under];
        update.root_chain = chain.iter().map(|(text, _)| text.clone()).collect();
        let mut boot = shipped.clone();
        boot.root_version = version;
        boot.root_text.clone_from(&roots.newest().0);
        let check = |update: &host::SignedUpdateMetadata, roots: &RootList| {
            let head = serde_json::to_vec(update).unwrap();
            fs::write(origin.join("update.json"), head).unwrap();
            let candidate = (&manifest, &b"required"[..]);
            mac_saved_states(&origin, &boot, b"shipped", candidate, NEEDS, roots)
        };
        let (compared, sequence) = check(&update, &roots).unwrap();
        assert_eq!(compared, "shipped build and newest release");
        assert_eq!(sequence, Some(7));

        // Without the list nothing vouches for that release.
        let error = check(&update, &only(&boot)).unwrap_err().to_string();
        assert!(error.contains("newest roots.json"), "{error}");
        let mut forged: host::SignedUpdateMetadata =
            serde_json::from_slice(&signed(&f, 7, &manifest)).unwrap();
        forged.root_chain.clone_from(&update.root_chain);
        forged.targets = forged.targets.replace("sequence 7", "sequence 8");
        assert_ne!(forged.targets, update.targets);
        let error = check(&forged, &roots).unwrap_err().to_string();
        assert!(error.contains("no known root"), "{error}");
        // The files of that release still have to be the ones it names.
        update.manifest = update.manifest.replace("\"schema\"", " \"schema\"");
        assert!(check(&update, &roots).is_err());
    }
}

#[test]
fn a_published_sequence_that_no_root_opens_counts_for_nothing() {
    let (mut f, boot) = setup();
    let resources = f.dir.path().join("resources");
    fs::create_dir(&resources).unwrap();
    let assets = [("plan.bin", b"short".as_slice()), (VECTORS, b"".as_slice())];
    let mut manifest = f.manifest(&assets);
    let files = FEATURE_HOSTS[0].plan_files(&manifest.assets);
    manifest.linked_capabilities.extend(files);
    for (name, bytes) in assets {
        fs::write(resources.join(name), bytes).unwrap();
    }
    // Root 2 is dated after the release, by more than the clock skew.
    f.root.issued_at += 460;
    for (sequence, new_targets, counted) in [
        ((2 << 40) - 1, true, (2 << 40) - 1),
        (2 << 40, true, 0),
        (3 << 40, true, 0),
        // An app under root 2 still trusts a key that the renewal kept.
        (2 << 40, false, 2 << 40),
        (3 << 40, false, 0),
    ] {
        let case = format!("origin-{sequence}-{new_targets}");
        let origin = f.dir.path().join(case);
        fs::create_dir_all(origin.join("blobs")).unwrap();
        for (name, bytes) in assets {
            let hash = encode_hex(manifest.assets[name].sha256);
            fs::write(origin.join("blobs").join(hash), bytes).unwrap();
        }
        let head = signed(&f, sequence, &manifest);
        fs::write(origin.join("update.json"), head).unwrap();
        let mut roots = only(&boot);
        roots.push(later(&f, 2, new_targets)).unwrap();
        let publish = |needs: PlanNeeds, shipped: &[u8]| {
            publish_mac(
                &origin,
                &resources,
                &boot,
                shipped,
                &manifest,
                needs,
                &roots,
                |before| {
                    assert_eq!(before, Some((counted, boot.root_text.as_str())));
                    Ok(signed(&f, 2 << 40, &manifest))
                },
            )
        };
        // Its plan is still compared.
        let refuse = PlanNeeds {
            persisted: |_, _, newest| newest.map_or(Ok(true), |_| Err("compared".into())),
            ..NEEDS
        };
        let error = publish(refuse, b"shipped").unwrap_err().to_string();
        assert!(error.contains("compared"), "{error}");
        publish(NEEDS, b"shipped").unwrap();
    }
}

#[test]
fn a_mac_release_leads_on_from_the_newest_root_of_the_one_before() {
    let (f, shipped) = setup();
    let resources = f.dir.path().join("resources");
    fs::create_dir(&resources).unwrap();
    let assets = [("plan.bin", b"short".as_slice()), (VECTORS, b"".as_slice())];
    let mut manifest = f.manifest(&assets);
    let files = FEATURE_HOSTS[0].plan_files(&manifest.assets);
    manifest.linked_capabilities.extend(files);
    for (name, bytes) in assets {
        fs::write(resources.join(name), bytes).unwrap();
    }
    let mut roots = only(&shipped);
    for version in 2..=20 {
        roots.push(later(&f, version, false)).unwrap();
    }
    let mut boot = shipped;
    boot.root_version = 20;
    boot.root_text.clone_from(&roots.newest().0);
    // The chain names roots 5 to 20, so it serves an app with root 4 but none before.
    for (before, reason) in [(4, None), (3, Some("Ship a new binary"))] {
        let origin = f.dir.path().join(format!("origin-{before}"));
        fs::create_dir(&origin).unwrap();
        let mut prior: host::SignedUpdateMetadata =
            serde_json::from_slice(&signed(&f, 1, &manifest)).unwrap();
        prior.root_chain = vec![roots.roots()[before - 1].0.clone()];
        fs::create_dir(origin.join("blobs")).unwrap();
        for (name, bytes) in assets {
            let hash = encode_hex(manifest.assets[name].sha256);
            fs::write(origin.join("blobs").join(hash), bytes).unwrap();
        }
        let head = serde_json::to_vec(&prior).unwrap();
        fs::write(origin.join("update.json"), head).unwrap();
        let signatures = std::cell::Cell::new(0);
        let result = publish_mac(
            &origin,
            &resources,
            &boot,
            b"shipped",
            &manifest,
            NEEDS,
            &roots,
            |held| {
                // The signer checks its own list against the same root.
                assert_eq!(held, Some((1, prior.root_chain[0].as_str())));
                signatures.set(1);
                Ok(signed(&f, 2, &manifest))
            },
        );
        match reason {
            None => assert_eq!(result.unwrap(), "shipped build and newest release"),
            Some(reason) => {
                let error = result.unwrap_err().to_string();
                assert!(error.contains(reason), "{error}");
                assert_eq!(signatures.get(), 0, "a refusal must not use up a sequence");
            }
        }
    }
}

#[test]
fn a_release_that_several_roots_verify_counts_for_the_oldest() {
    let (f, shipped) = setup();
    let resources = f.dir.path().join("resources");
    fs::create_dir(&resources).unwrap();
    let assets = [("plan.bin", b"short".as_slice()), (VECTORS, b"".as_slice())];
    let mut manifest = f.manifest(&assets);
    let files = FEATURE_HOSTS[0].plan_files(&manifest.assets);
    manifest.linked_capabilities.extend(files);
    for (name, bytes) in assets {
        fs::write(resources.join(name), bytes).unwrap();
    }
    // No renewal changed the release keys. The chain reaches root 1 up to root 17.
    for (newest, reaches) in [(17, true), (18, false)] {
        let mut roots = only(&shipped);
        for version in 2..=newest {
            roots.push(later(&f, version, false)).unwrap();
        }
        let mut boot = shipped.clone();
        boot.root_version = newest;
        boot.root_text.clone_from(&roots.newest().0);
        let origin = f.dir.path().join(format!("origin-{newest}"));
        fs::create_dir_all(origin.join("blobs")).unwrap();
        for (name, bytes) in assets {
            let hash = encode_hex(manifest.assets[name].sha256);
            fs::write(origin.join("blobs").join(hash), bytes).unwrap();
        }
        // The first release, under root 1, so it names no root.
        let head = signed(&f, 1, &manifest);
        fs::write(origin.join("update.json"), &head).unwrap();
        let signatures = std::cell::Cell::new(0);
        let publish = |roots: &RootList| {
            publish_mac(
                &origin,
                &resources,
                &boot,
                b"shipped",
                &manifest,
                NEEDS,
                roots,
                |_| {
                    signatures.set(signatures.get() + 1);
                    Ok(signed(&f, 2, &manifest))
                },
            )
        };
        // A list that starts later cannot tell which root that release had.
        let error = publish(&only(&boot)).unwrap_err().to_string();
        assert!(error.contains("names no root"), "{error}");
        if reaches {
            publish(&roots).unwrap();
        } else {
            let error = publish(&roots).unwrap_err().to_string();
            assert!(error.contains("Ship a new binary"), "{error}");
            assert_eq!(fs::read(origin.join("update.json")).unwrap(), head);
        }
        assert_eq!(signatures.get(), u32::from(reaches));
    }
}

#[test]
fn a_check_refuses_a_chain_that_starts_too_late_as_the_publication_does() {
    let (f, shipped) = setup();
    let resources = f.dir.path().join("resources");
    fs::create_dir(&resources).unwrap();
    let assets = [("plan.bin", b"short".as_slice()), (VECTORS, b"".as_slice())];
    let mut manifest = f.manifest(&assets);
    let files = FEATURE_HOSTS[0].plan_files(&manifest.assets);
    manifest.linked_capabilities.extend(files);
    for (name, bytes) in assets {
        fs::write(resources.join(name), bytes).unwrap();
    }
    let mut roots = only(&shipped);
    for version in 2..=18 {
        roots.push(later(&f, version, false)).unwrap();
    }
    // The chain holds roots 3 to 18, so it serves an app with root 2 but not one with root 1.
    for (held, published, refused) in [
        (1, None, Some(1)),
        (2, None, None),
        (18, Some(1), Some(1)),
        (18, Some(2), None),
    ] {
        let mut boot = shipped.clone();
        boot.root_version = held;
        boot.root_text
            .clone_from(&roots.roots()[held as usize - 1].0);
        let origin = f.dir.path().join(format!("origin-{held}-{published:?}"));
        fs::create_dir_all(origin.join("blobs")).unwrap();
        for (name, bytes) in assets {
            let hash = encode_hex(manifest.assets[name].sha256);
            fs::write(origin.join("blobs").join(hash), bytes).unwrap();
        }
        if let Some(version) = published {
            let mut prior: host::SignedUpdateMetadata =
                serde_json::from_slice(&signed(&f, 1, &manifest)).unwrap();
            let chain = &roots.roots()[1..version];
            prior.root_chain = chain.iter().map(|(text, _)| text.clone()).collect();
            let head = serde_json::to_vec(&prior).unwrap();
            fs::write(origin.join("update.json"), head).unwrap();
        }
        let candidate = (&manifest, &b"short"[..]);
        let check = mac_saved_states(&origin, &boot, b"shipped", candidate, NEEDS, &roots);
        let publication = publish_mac(
            &origin,
            &resources,
            &boot,
            b"shipped",
            &manifest,
            NEEDS,
            &roots,
            |_| Ok(signed(&f, 2, &manifest)),
        );
        let check = check.map(|(compared, _)| compared);
        let [check, publication] =
            [check, publication].map(|result| result.map_err(|error| error.to_string()));
        assert_eq!(check, publication);
        assert_eq!(check.is_err(), refused.is_some(), "{check:?}");
        if let (Err(error), Some(root)) = (check, refused) {
            let reason = format!("root {root} is more than 16 renewals behind root 18");
            assert!(error.contains(&reason), "{error}");
            assert!(error.contains("Ship a new binary"), "{error}");
        }
    }
}

#[test]
fn a_mac_publisher_cannot_skip_an_extensionless_picture() {
    let (f, boot) = setup();
    let resources = f.dir.path().join("resources");
    let origin = f.dir.path().join("origin");
    fs::create_dir_all(resources.join("assets")).unwrap();
    fs::create_dir(&origin).unwrap();
    let png = b"\x89PNG\r\n\x1a\n";
    let files = [("plan.bin", b"new".as_slice()), ("assets/mark", png)];
    let manifest = f.manifest(&files);
    for (name, bytes) in files {
        fs::write(resources.join(name), bytes).unwrap();
    }
    let roots = only(&boot);
    let check = mac_saved_states(&origin, &boot, b"old", (&manifest, b"new"), NEEDS, &roots);
    let publish = publish_mac(
        &origin,
        &resources,
        &boot,
        b"old",
        &manifest,
        NEEDS,
        &roots,
        |_| Ok(signed(&f, 1, &manifest)),
    );
    for result in [check.map(drop), publish.map(drop)] {
        let error = result.unwrap_err().to_string();
        assert!(
            error.contains("assets/mark") && error.contains(MAC_PICTURES),
            "{error}"
        );
    }
    assert!(!origin.join("update.json").exists());
}
