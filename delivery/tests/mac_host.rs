//! A Mac or Android build lists the host features it linked, and an update must carry a list
//! within the installed one (LLP 1172.014 E2). The signer also checks the plan the list names.

#[allow(dead_code)]
mod common;

use common::*;
use exact_delivery::*;

const PLAN: &[u8] = b"candidate plan";

fn linked<'a>(host: &'a FeatureHost, names: &'a [&str]) -> impl Iterator<Item = String> + 'a {
    let name = host.name;
    std::iter::once(name.to_owned()).chain(names.iter().map(move |n| format!("{name}.{n}")))
}

/// The fixture's manifest less the installed build's host list.
fn plain(fixture: &Fixture, host: &FeatureHost) -> BundleManifest {
    let mut manifest = fixture.manifest(&[(host.asset, PLAN)]);
    let caps = &mut manifest.linked_capabilities;
    caps.retain(|cap| !cap.starts_with("host."));
    manifest
}

fn candidate(fixture: &Fixture, host: &FeatureHost, names: &[&str], plan: &[u8]) -> BundleManifest {
    let mut manifest = plain(fixture, host);
    manifest.linked_capabilities.extend(linked(host, names));
    let digest = encode_hex(blob(plan).sha256);
    manifest
        .linked_capabilities
        .insert(format!("{}{digest}", host.plan));
    manifest
}

#[test]
fn an_update_needing_an_unlinked_host_feature_is_refused_before_staging() {
    for host in &FEATURE_HOSTS {
        refuses_unlinked_features(host);
    }
}

fn refuses_unlinked_features(host: &FeatureHost) {
    let mut fixture = Fixture::new();
    let installed = fixture.envelope.linked_capabilities.iter().cloned();
    let installed: Vec<_> = installed.chain(linked(host, &["field"])).collect();
    fixture.envelope.linked_capabilities.extend(installed);
    // The installed build's own plan binding never matches a candidate.
    let own = encode_hex(blob(b"installed plan").sha256);
    let caps = &mut fixture.envelope.linked_capabilities;
    caps.insert(format!("{}{own}", host.plan));
    let mut store = fixture.open();

    let mut sequence = 1;
    let mut refuse = |manifest: &BundleManifest, reason: &str| {
        sequence += 1;
        let signed = fixture.signed(sequence, manifest);
        let error = store
            .stage_update(signed.input(), SCHEMA)
            .expect_err(reason);
        assert!(error.to_string().contains(reason), "{reason}: {error}");
        assert_eq!(store.select_launch().unwrap(), ActiveRelease::Embedded);
    };
    refuse(
        &candidate(&fixture, host, &["field", "tooltips"], PLAN),
        &format!("capability {}.tooltips", host.name),
    );

    refuse(
        &plain(&fixture, host),
        &format!("capability {} ", host.name),
    );

    for names in [&["field"][..], &[]] {
        sequence += 1;
        let manifest = candidate(&fixture, host, names, PLAN);
        let signed = fixture.signed(sequence, &manifest);
        store.stage_update(signed.input(), SCHEMA).unwrap();
    }
}

#[test]
fn a_binary_without_host_requirements_keeps_its_rules() {
    for host in &FEATURE_HOSTS {
        let fixture = Fixture::new();
        let mut store = fixture.open();
        let mut refuse = |sequence, manifest: &BundleManifest, reason: String| {
            let signed = fixture.signed(sequence, manifest);
            let error = store.stage_update(signed.input(), SCHEMA).unwrap_err();
            assert!(error.to_string().contains(&reason), "{reason}: {error}");
        };
        let listed = candidate(&fixture, host, &[], PLAN);
        refuse(2, &listed, format!("capability {} ", host.name));
        // Only a host with a list exempts the entry that names a plan.
        let mut named = fixture.manifest(&[(host.asset, PLAN)]);
        let digest = encode_hex(blob(PLAN).sha256);
        let caps = &mut named.linked_capabilities;
        caps.insert(format!("{}{digest}", host.plan));
        refuse(3, &named, format!("capability {}", host.plan));

        let plain = fixture.manifest(&[(host.asset, PLAN)]);
        let signed = fixture.signed(4, &plain);
        store.stage_update(signed.input(), SCHEMA).unwrap();
    }
}

#[test]
fn an_android_update_brings_the_files_its_features_need() {
    let mut fixture = Fixture::new();
    let host = FEATURE_HOSTS
        .iter()
        .find(|host| host.name == ANDROID_HOST)
        .unwrap();
    let installed = linked(host, &["app-sources", "vectors", "collection"]);
    fixture.envelope.linked_capabilities.extend(installed);
    let mut store = fixture.open();
    let mut sequence = 1;
    let mut stage = |features: &[&str], files: &[&str]| {
        sequence += 1;
        let mut manifest = candidate(&fixture, host, features, PLAN);
        manifest.assets = files.iter().map(|f| (f.to_string(), blob(PLAN))).collect();
        let signed = fixture.signed(sequence, &manifest);
        store
            .stage_update(signed.input(), SCHEMA)
            .map(drop)
            .map_err(|error| error.to_string())
    };
    let all = ["app-sources", "vectors"];
    for (features, files, reason) in [
        (
            &all[..],
            &["app.ibc", "vectors.bin"][..],
            "without app.plan",
        ),
        (
            &all,
            &["app.plan", "app.ibc"],
            "vectors without vectors.bin",
        ),
        (
            &all,
            &["app.plan", "vectors.bin"],
            "app-sources without app.ibc",
        ),
        // The installed host reads the bytecode of every plan, and icons only for one that has them.
        (&[], &["app.plan"], "app-sources without app.ibc"),
        (
            &[],
            &["app.plan", "app.ibc"],
            "collection without app.collection",
        ),
    ] {
        let error = stage(features, files).expect_err(reason);
        assert!(error.contains(reason), "{reason}: {error}");
    }
    stage(
        &all,
        &["app.plan", "app.ibc", "vectors.bin", "app.collection"],
    )
    .unwrap();
    stage(&[], &["app.plan", "app.ibc", "app.collection"]).unwrap();
}

/// An update brings nothing of a widget, so its widgets have to be the installed ones.
#[test]
fn an_ios_update_with_another_widget_is_refused_by_its_name() {
    let both = &["card#1", "pot#1"][..];
    let refused = Some("widget pot, which only a new binary can change");
    let activity = Some("live activity tea, which only a new binary can change");
    for (installed, listed, refused) in [
        (both, both, None),
        (both, &["card#1", "pot#2"], refused),
        (both, &["card#1"], refused),
        (&["card#1"], both, refused),
        (&[], &["pot#1"], refused),
        (&["tea"], &["tea"], None),
        (&["tea"], &[], activity),
    ] {
        let mut fixture = Fixture::new();
        let named = |rows: &[&str]| {
            let rows = rows.iter().map(|row| match *row {
                "tea" => format!("{IOS_ACTIVITY}tea#1"),
                _ => format!("{IOS_WIDGET}{row}"),
            });
            rows.collect::<Vec<_>>()
        };
        let mut manifest = plain(&fixture, &FEATURE_HOSTS[0]);
        manifest.linked_capabilities.extend(named(listed));
        let caps = &mut fixture.envelope.linked_capabilities;
        caps.retain(|cap| !cap.starts_with("host."));
        caps.extend(named(installed));
        let signed = fixture.signed(2, &manifest);
        let staged = fixture.open().stage_update(signed.input(), SCHEMA);
        let error = staged.map(drop).err().map(|error| error.to_string());
        let said = |error: &String| refused.is_some_and(|reason| error.contains(reason));
        assert_eq!(error.is_some(), refused.is_some(), "{listed:?}: {error:?}");
        assert!(error.as_ref().is_none_or(said), "{listed:?}: {error:?}");
    }
}

/// The app holds these tables by the numbers of its own plan, and an update brings none.
#[test]
fn an_apple_update_with_another_numbered_table_is_refused() {
    for (prefix, what) in [
        (IOS_ROUTES, "route settings"),
        (MAC_ROUTES, "route settings"),
        (MAC_WORKSPACE_SAVE, "workspace Save binding"),
        (IOS_WORLDS, "canvas worlds"),
        (MAC_WORLDS, "canvas worlds"),
    ] {
        let own = &["a"][..];
        for (installed, listed, taken) in [
            (own, own, true),
            (&[], &[], true),
            (own, &["b"], false),
            (own, &[], false),
            (&[], own, false),
        ] {
            let mut fixture = Fixture::new();
            let host = prefix.starts_with(MAC_HOST).then_some(MAC_HOST);
            let named = |rows: &[&str]| {
                let rows = rows.iter().map(|row| format!("{prefix}{row}"));
                rows.chain(host.map(str::to_owned)).collect::<Vec<_>>()
            };
            let mut manifest = plain(&fixture, &FEATURE_HOSTS[0]);
            manifest.linked_capabilities.extend(named(listed));
            let caps = &mut fixture.envelope.linked_capabilities;
            caps.retain(|cap| !cap.starts_with("host."));
            caps.extend(named(installed));
            let signed = fixture.signed(2, &manifest);
            let staged = fixture.open().stage_update(signed.input(), SCHEMA);
            let error = staged.map(drop).err().map(|error| error.to_string());
            assert_eq!(error.is_none(), taken, "{prefix} {listed:?}: {error:?}");
            let reason = format!("{what}, which only a new binary can change");
            assert!(error.is_none_or(|error| error.contains(&reason)));
        }
    }
}

/// The release of an earlier binary would give the new one's widgets values of another shape.
#[test]
fn a_new_binary_with_another_widget_starts_with_its_own_release() {
    for (kind, kept) in [("card#1", true), ("card#2", false)] {
        let mut fixture = Fixture::new();
        let widget = |row: &str| format!("{IOS_WIDGET}{row}");
        let caps = &mut fixture.envelope.linked_capabilities;
        caps.retain(|cap| !cap.starts_with("host."));
        caps.insert(widget("card#1"));
        let id = fixture.install(&mut fixture.open(), 2, &[("hello.plan", PLAN)]);
        let caps = &mut fixture.envelope.linked_capabilities;
        caps.remove(&widget("card#1"));
        caps.insert(widget(kind));
        let selected = match kept {
            true => ActiveRelease::Staged(id),
            false => ActiveRelease::Embedded,
        };
        assert_eq!(fixture.open().select_launch().unwrap(), selected, "{kind}");
    }
}

/// A plan names a drawing by number, so an Apple app takes the drawings of the plan it runs.
#[test]
fn an_apple_update_brings_the_drawings_of_its_plan() {
    let mac = [MAC_HOST, MAC_VECTORS];
    for (host, needs) in [(None, &[IOS_VECTORS][..]), (Some(&FEATURE_HOSTS[0]), &mac)] {
        let plan = host.map_or("hello.plan", |host| host.asset);
        let vectors = *needs.last().unwrap();
        // The app that is installed, the list and the files of its update, and the refusal.
        let old = &needs[..needs.len() - 1];
        for (installed, listed, files, refusal) in [
            (
                old,
                needs,
                &[VECTORS][..],
                Some(format!("capability {vectors} ")),
            ),
            (old, old, &[], None),
            (
                needs,
                needs,
                &[],
                Some(format!("{vectors} without {VECTORS}")),
            ),
            // The plan may draw nothing now, but the installed app still opens the file.
            (
                needs,
                old,
                &[],
                Some(format!("{vectors} without {VECTORS}")),
            ),
            (needs, old, &[VECTORS], None),
            (needs, needs, &[VECTORS], None),
        ] {
            let mut fixture = Fixture::new();
            let own = |names: &[&str]| {
                names
                    .iter()
                    .map(|name| name.to_string())
                    .collect::<Vec<_>>()
            };
            let caps = &mut fixture.envelope.linked_capabilities;
            caps.retain(|cap| !cap.starts_with("host."));
            caps.extend(own(installed));
            let mut assets = vec![(plan, PLAN)];
            assets.extend(files.iter().map(|name| (*name, PLAN)));
            let mut manifest = fixture.manifest(&assets);
            manifest
                .linked_capabilities
                .retain(|cap| !cap.starts_with("host."));
            manifest.linked_capabilities.extend(own(listed));
            let signed = fixture.signed(2, &manifest);
            let staged = fixture
                .open()
                .stage_update(signed.input(), SCHEMA)
                .map(drop);
            match refusal {
                None => staged.unwrap(),
                Some(reason) => {
                    let error = staged.unwrap_err().to_string();
                    assert!(error.contains(&reason), "{reason}: {error}");
                }
            }
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "linux", windows))]
#[test]
fn publishing_names_the_missing_expression_without_listing_body_digests() {
    use exact_delivery::prepare::{mac_manifest, RootList, MAC_TARGET};
    let mut fixture = Fixture::new();
    fixture.root.expires_at = u64::from(u32::MAX);
    let root = String::from_utf8(fixture.bootstrap().root_bytes).unwrap();
    let installed: DeliveryBootstrap = serde_json::from_value(serde_json::json!({
        "domain": fixture.root.domain, "channel": fixture.root.channel,
        "origin": "https://example.com", "root_version": 1, "root_text": root,
        "target": MAC_TARGET, "runtime_abi": 1, "plan_format": 7, "schema_version": 1,
        "linked_capabilities": [MAC_HOST, "host.macos.v1.kind.node.Text"]
    }))
    .unwrap();
    let roots = RootList::first(installed.root_text.clone()).unwrap();
    let mut candidate = installed.clone();
    let digest = encode_hex(blob(PLAN).sha256);
    candidate
        .linked_capabilities
        .insert(format!("{MAC_HOST}.expression#{digest}"));
    let dir = fixture.dir.path();
    std::fs::write(dir.join("delivery-assets.json"), "{}").unwrap();
    let refusal = |candidate: &DeliveryBootstrap| {
        std::fs::write(
            dir.join("delivery.json"),
            serde_json::to_vec(candidate).unwrap(),
        )
        .unwrap();
        mac_manifest(&installed, dir, dir, &roots)
            .unwrap_err()
            .to_string()
    };
    candidate
        .linked_capabilities
        .insert(format!("{MAC_HOST}.expression_other"));
    candidate
        .linked_capabilities
        .insert(format!("{MAC_HOST}.expressions#{digest}"));
    candidate.linked_capabilities.extend([
        format!("{MAC_HOST}.kind.prop.title"),
        ".kind.external".into(),
        ".expression#external".into(),
        ".expressions#external".into(),
    ]);
    let repeated = refusal(&candidate);
    let features = repeated.split_once("Mac app lacks ").unwrap().1;
    for name in [
        "host.macos.v1.expression_other",
        "prop.title",
        ".kind.external",
        ".expression#external",
        ".expressions#external",
    ] {
        assert!(features.split(", ").any(|item| item == name), "{repeated}");
    }
    assert!(!repeated.contains(&digest), "{repeated}");
    assert_eq!(
        repeated.matches("the expression code").count(),
        1,
        "{repeated}"
    );
    candidate.grants.insert("clipboard.write".into());
    let grant = refusal(&candidate);
    assert!(grant.contains("grant clipboard.write"), "{grant}");
}

#[cfg(feature = "mac-collection")]
#[test]
fn mac_collection_launch_and_rollback_keep_the_envelope_and_script_together() {
    let mut fixture = Fixture::new();
    let host = &FEATURE_HOSTS[0];
    fixture.envelope.target = host.target.into();
    fixture.envelope.linked_capabilities.extend(linked(
        host,
        &["origin", "core.ibex_carrier", "collection#rooms"],
    ));
    let files = [
        ("origin.plan", PLAN),
        ("app.ibc", b"script"),
        (VECTORS, b"drawings"),
    ];
    let mut release = fixture.manifest(&files);
    release
        .linked_capabilities
        .extend(host.plan_files(&release.assets));
    let mut store = fixture.open();
    for (i, name) in ["origin.plan", "app.ibc", VECTORS].iter().enumerate() {
        let mut wrong = release.clone();
        wrong.assets.remove(*name);
        if *name == "origin.plan" {
            wrong.assets.insert("plan.bin".into(), blob(PLAN));
        }
        wrong
            .linked_capabilities
            .retain(|name| !name.starts_with(MAC_PLAN));
        wrong
            .linked_capabilities
            .extend(host.plan_files(&wrong.assets));
        assert!(
            store
                .stage_update(fixture.signed(2 + i as u64, &wrong).input(), SCHEMA)
                .is_err(),
            "accepted without {name}"
        );
    }
    let mut other = release.clone();
    other
        .assets
        .insert("origin.plan".into(), blob(b"another envelope"));
    assert!(store
        .stage_update(fixture.signed(5, &other).input(), SCHEMA)
        .is_err());
    let mut migrated = release.clone();
    migrated.schema.max_read += 1;
    migrated.schema.writes += 1;
    assert!(matches!(
        store.stage_update(fixture.signed(6, &migrated).input(), SCHEMA),
        Err(Error::Schema(_))
    ));
    let mut renamed = release.clone();
    renamed
        .linked_capabilities
        .remove("host.macos.v1.collection#rooms");
    assert!(store
        .stage_update(fixture.signed(7, &renamed).input(), SCHEMA)
        .is_err());
    let id = store
        .stage_update(fixture.signed(8, &release).input(), SCHEMA)
        .unwrap();
    for (name, bytes) in files {
        store.stage_blob(id, blob(bytes).sha256, bytes).unwrap();
        assert_eq!(store.staged_asset(id, name).unwrap().as_ref(), bytes);
    }
    store.activate_at(id, SCHEMA, || Some(NOW)).unwrap();
    for _ in 0..2 {
        let attempt = boot(&mut store, id);
        store.mark_abnormal_exit(attempt, 0).unwrap();
        store = fixture.restart(store);
    }
    assert_eq!(
        store.begin_launch(SCHEMA).unwrap().active,
        ActiveRelease::Embedded
    );
}

#[cfg(not(feature = "mac-collection"))]
#[test]
fn ordinary_hosts_skip_mac_collection_checks() {
    let host = &FEATURE_HOSTS[0];
    assert!(!host.files.iter().any(|file| file.feature == MAC_ORIGIN));
    let caps = linked(host, &["collection#rooms"]).collect();
    assert!(missing_capabilities(&Default::default(), &caps).is_ok());
}

#[cfg(all(
    not(feature = "mac-collection"),
    any(target_os = "macos", target_os = "linux", windows)
))]
#[test]
fn a_signer_without_the_collection_checks_refuses_a_mac_collection() {
    let mut fixture = Fixture::new();
    let host = &FEATURE_HOSTS[0];
    fixture.envelope.target = host.target.into();
    fixture
        .envelope
        .linked_capabilities
        .extend(linked(host, &["origin"]));
    let files = [("origin.plan", PLAN), (VECTORS, b"drawings")];
    let mut release = fixture.manifest(&files);
    release
        .linked_capabilities
        .extend(host.plan_files(&release.assets));
    let error = fixture
        .open()
        .stage_update(fixture.signed(2, &release).input(), SCHEMA)
        .unwrap_err();
    assert!(error.to_string().contains("mac-collection"), "{error}");
}
