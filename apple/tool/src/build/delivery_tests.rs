use super::*;
use ring::signature::{Ed25519KeyPair, KeyPair};

#[test]
fn signed_local_updates_check_the_linked_provider_and_restore_the_last_good_plan() {
    use super::signed::{blob, boot, Fixture, NOW, SCHEMA};
    use exact_delivery::{ActiveRelease, Error};
    use exact_module_schema::{local, Target};
    use std::io::Read;

    let mut fixture = Fixture::new();
    let source = root().join("apps/frame");
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    let module = Path::new("modules/camera");
    fs::create_dir_all(app.join(module).join("ios")).unwrap();
    for item in [
        "app.json",
        "modules/camera/module.contract",
        "modules/camera/ios/Camera.swift",
        "modules/camera/ios/Capture.swift",
        "modules/camera/ios/Sample.swift",
        "modules/camera/ios/Viewfinder.swift",
    ] {
        fs::copy(source.join(item), app.join(item)).unwrap();
    }
    let original = fs::read_to_string(source.join("app.contract")).unwrap();
    let compile = |color: &str| {
        fs::write(app.join("app.contract"), original.replace("#FF582D", color)).unwrap();
        let plan = contract::compile_path(&app.join("app.contract")).unwrap();
        let receipt = local::inspect(app, &plan, Target::Ios).unwrap();
        (plan, receipt)
    };
    let (plan, linked) = compile("#FF582D");
    let packages = native_views::local::ios(&plan, app).unwrap();
    let config = bootstrap(&signed_root());
    let mut forged = config.clone();
    forged["linked_capabilities"] = serde_json::json!(["exact.module.v1.injected"]);
    fs::write(app.join("delivery.json"), forged.to_string()).unwrap();
    let err = prepare(app, &mut String::new(), &mut vec![], &packages).unwrap_err();
    assert!(err
        .to_string()
        .contains("cannot grant native module capabilities"));
    fs::write(app.join("delivery.json"), config.to_string()).unwrap();
    let bytes = prepare(app, &mut String::new(), &mut vec![], &packages)
        .unwrap()
        .unwrap();
    let cfg: exact_delivery::DeliveryBootstrap = serde_json::from_slice(&bytes).unwrap();
    fixture.envelope.target = cfg.target;
    fixture.envelope.plan_format = exact_plan::FORMAT_VERSION;
    fixture.envelope.linked_capabilities = cfg.linked_capabilities;
    assert_eq!(
        fixture.envelope.linked_capabilities,
        linked.delivery_capabilities()
    );
    assert!(!fixture.envelope.linked_capabilities.is_empty());
    let mut store = fixture.open();
    let update = |sequence, color| {
        let (plan, receipt) = compile(color);
        let bytes = plan.encode();
        let mut manifest = fixture.manifest(&[("hello.plan", &bytes)]);
        manifest.linked_capabilities = receipt.delivery_capabilities();
        (fixture.signed(sequence, &manifest), bytes)
    };
    let install = |store: &mut exact_delivery::Delivery, seq, color| {
        let (signed, bytes) = update(seq, color);
        let id = store.stage_update(signed.input(), SCHEMA).unwrap();
        store
            .stage_blob(id, blob(&bytes).sha256, &bytes[..])
            .unwrap();
        store.activate_at(id, SCHEMA, || Some(NOW)).unwrap();
        (id, bytes)
    };
    let (healthy, bytes) = install(&mut store, 1, "#010203");
    let attempt = boot(&mut store, healthy);
    store.mark_first_pixel(attempt, 1).unwrap();
    store.mark_healthy(attempt, 30_001).unwrap();
    let (bad, _) = install(&mut store, 2, "#A0B0C0");
    let attempt = boot(&mut store, bad);
    store.mark_first_pixel(attempt, 1).unwrap();
    let restored = store
        .report_unhealthy(attempt, "regression", SCHEMA, 2)
        .unwrap();
    assert_eq!(restored, ActiveRelease::Staged(healthy));
    fs::write(app.join(module).join("ios/Sample.swift"), "// new provider").unwrap();
    let (changed, _) = update(3, "#112233");
    assert!(matches!(
        store.stage_update(changed.input(), SCHEMA),
        Err(Error::Envelope(_))
    ));
    let mut store = fixture.restart(store);
    assert_eq!(store.select_launch().unwrap(), restored);
    let mut saved = vec![];
    store
        .open_generation(restored)
        .unwrap()
        .open_asset("hello.plan")
        .unwrap()
        .read_to_end(&mut saved)
        .unwrap();
    assert_eq!(saved, bytes);
    assert_ne!(saved, plan.encode());
}

#[test]
fn signed_map_update_requires_the_linked_mapkit_view() {
    use exact_module_schema::local;

    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let source = root().join("modules/packages/maps/tests/places");
    fs::create_dir(app.join("assets")).unwrap();
    for file in [
        "app.contract",
        "app.json",
        "assets/cafe.png",
        "assets/cafe-on.png",
        "assets/places.geojson",
        "points.contract",
    ] {
        fs::copy(source.join(file), app.join(file)).unwrap();
    }
    let map = contract::compile_path(&app.join("app.contract")).unwrap();
    let plain = contract::compile("component App:\n  view:\n    text \"Places\"\n").unwrap();
    let candidate = check_signed_update(app, &plain, &map);
    let view = candidate.surface.entries.first().unwrap();
    assert_eq!(view.package_id, local::MAPS);
    assert_eq!(view.symbol_name, "Map");
    assert!(candidate.implementations.contains_key(local::MAPS));
    let points = contract::compile_path(&app.join("points.contract")).unwrap();
    let full = check_signed_update(app, &map, &points);
    let key = format!("{}/points", local::MAPS);
    assert!(!candidate.implementations.contains_key(&key));
    assert!(full.implementations.contains_key(&key));
    assert!(candidate
        .delivery_capabilities()
        .is_subset(&full.delivery_capabilities()));
}

#[test]
fn signed_pushmessage_needs_a_delegate_that_sends_action() {
    use super::signed::{Fixture, SCHEMA};
    use exact_module_schema::{local::Release, Target};

    let app = root().join("modules/packages/notifications/tests/wake");
    let contract::PortCompiled::Ordinary(plan, _) =
        contract::compile_path_ported_for_target(&app.join("app.contract"), "ios").unwrap()
    else {
        panic!()
    };
    let candidate = native_views::local::inspect(&app, &plan, Target::Ios).unwrap();
    let mut receipt = serde_json::to_value(&candidate).unwrap();
    receipt.as_object_mut().unwrap().remove("push_action");
    let old: Release = serde_json::from_value(receipt).unwrap();
    let mut fixture = Fixture::new();
    fixture.envelope.plan_format = exact_plan::FORMAT_VERSION;
    let mut manifest = fixture.manifest(&[("hello.plan", &plan.encode())]);
    manifest.linked_capabilities = candidate.delivery_capabilities();
    let update = fixture.signed(1, &manifest);
    for (binary, compatible) in [(&candidate, true), (&old, false)] {
        fixture.envelope.linked_capabilities = binary.delivery_capabilities();
        let result = fixture.open().stage_update(update.input(), SCHEMA);
        assert_eq!(result.is_ok(), compatible, "{result:?}");
    }
}

#[test]
fn signed_translation_update_requires_more_than_status() {
    use exact_module_schema::local::translation::PACKAGE_ID;

    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let reader = root().join("modules/packages/translation/tests/reader");
    fs::copy(reader.join("app.json"), app.join("app.json")).unwrap();
    let compile = |source: &str| {
        let path = app.join("app.contract");
        fs::write(&path, source).unwrap();
        let contract::PortCompiled::Ordinary(plan, _) =
            contract::compile_path_ported_for_target(&path, "ios").unwrap()
        else {
            panic!("expected an ordinary reader")
        };
        plan
    };
    let status = compile(&format!(
        r#"use translationStatus from "{PACKAGE_ID}"
component App:
  mutation pair as shape string
  action check:
    send pair = translationStatus(source="ja", target="en")
  view:
    button "Check" press=check
"#,
    ));
    let full = compile(&fs::read_to_string(reader.join("app.contract")).unwrap());
    let candidate = check_signed_update(app, &status, &full);
    let subset =
        native_views::local::inspect(app, &status, exact_module_schema::Target::Ios).unwrap();
    let entries = &subset.surface.entries;
    assert_eq!(entries.len(), 1);
    assert_eq!(entries.first().unwrap().symbol_name, "translationStatus");
    assert_eq!(candidate.surface.entries.len(), 3);
    assert!(subset.check(&candidate).unwrap_err().contains(PACKAGE_ID));
    candidate.check(&subset).unwrap();
    assert!(subset
        .delivery_capabilities()
        .is_subset(&candidate.delivery_capabilities()));
}

/// What a build fixes in the app beside its modules. An update may keep or drop it.
#[test]
fn seeded_an_update_cannot_change_what_the_build_fixed() {
    use super::signed::{Fixture, SCHEMA};
    use exact_module_schema::{local::Release, Target};
    use native_views::local;
    use serde_json::json;

    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let config = bootstrap(&signed_root()).to_string();
    fs::write(app.join("delivery.json"), config).unwrap();
    for host in ["ios", "macos"] {
        let module = app.join("modules/pace").join(host);
        fs::create_dir_all(&module).unwrap();
        fs::write(module.join("Pace.swift"), "").unwrap();
    }
    let schema = "module:\n  async steps() -> string\n";
    fs::write(app.join("modules/pace/module.contract"), schema).unwrap();
    let entry = app.join("app.contract");
    let routes = "routes nav:\n  home \"/\"\n  first \"/p\" ?source: string = \"\"\n  second \"/q\" ?source: string = \"\"\n";
    let media = "video src=\"https://example.com/a.mp4\" controls=true audiovisualBackgroundPlaybackPolicy=\"continuesIfPossible\"";
    let plain = format!("{routes}component App:\n  view:\n    {media}\n");
    let linked = format!(
        "use steps from \"local/pace\"\n{routes}component App:\n  mutation count as shape string\n  \
         action read:\n    send count = steps()\n  view:\n    column:\n      {media}\n      \
         button \"Count\" press=read\n"
    );
    let route = |to| json!({"protocol_handlers":[{"protocol":"sample","url":to}]});
    for (host, target, select) in [
        ("ios", Target::Ios, local::ios as fn(&_, &_) -> _),
        ("macos", Target::Macos, local::macos),
    ] {
        let set = |name: &str, value: serde_json::Value| json!({"host":{(host):{(name):value}}});
        let mut settings = vec![
            [
                set("infoPlist", json!({"SdkAppId":"a1"})),
                set("infoPlist", json!({"SdkAppId":"a2"})),
            ],
            [route("/p?source=%s"), route("/q?source=%s")],
        ];
        if target == Target::Ios {
            let audio = set("backgroundModes", json!(["audio"]));
            settings.push([audio.clone(), audio]);
        }
        for (source, module) in [(&plain, false), (&linked, true)] {
            fs::write(&entry, source).unwrap();
            let plan = contract::compile_path(&entry).unwrap();
            // The module entries of the bundled delivery.json. A publisher takes the list
            // of an update from there or from `exact module inspect`.
            let built = |setting: &serde_json::Value| {
                let mut doc = json!({
                    "app":{"id":"test.keys","name":"Keys"},"packages":["local/pace"]
                });
                doc.as_object_mut()
                    .unwrap()
                    .extend(setting.as_object().unwrap().clone());
                fs::write(app.join("app.json"), doc.to_string()).unwrap();
                let packages = select(&plan, app).unwrap();
                let bytes = prepare(app, &mut String::new(), &mut vec![], &packages);
                let cfg: exact_delivery::DeliveryBootstrap =
                    serde_json::from_slice(&bytes.unwrap().unwrap()).unwrap();
                let mut list = cfg.linked_capabilities;
                list.retain(|name| name.starts_with(Release::CAPABILITY_PREFIX));
                let inspected = local::inspect(app, &plan, target).unwrap();
                assert_eq!(list, inspected.delivery_capabilities(), "{host} {setting}");
                if !module {
                    // This only writes the file that `exact push --check` reads.
                    let out = tempfile::tempdir().unwrap();
                    let ctx = local::Build {
                        out: out.path(),
                        cache: out.path(),
                        resources: out.path(),
                        sdk: "",
                        sdk_name: "",
                        triple: "",
                        has_exact_modules: false,
                    };
                    packages.attach(&ctx, &mut vec![]).unwrap();
                    let record = fs::read(out.path().join("ExactModules.json")).ok();
                    assert_eq!(record, packages.receipt);
                    assert_eq!(record.is_none(), list.is_empty());
                }
                list
            };
            let none = json!({});
            for [first, second] in &settings {
                for installed in [&none, first] {
                    let mut fixture = Fixture::new();
                    fixture.envelope.plan_format = exact_plan::FORMAT_VERSION;
                    fixture.envelope.linked_capabilities = built(installed);
                    for (sequence, update) in (1..).zip([&none, first, second]) {
                        let mut manifest = fixture.manifest(&[("hello.plan", &plan.encode())]);
                        manifest.linked_capabilities = built(update);
                        let signed = fixture.signed(sequence, &manifest);
                        let staged = fixture.open().stage_update(signed.input(), SCHEMA);
                        let accepted = update == &none || update == installed;
                        assert_eq!(
                            staged.is_ok(),
                            accepted,
                            "{host}, module {module}: {installed} to {update}: {staged:?}"
                        );
                    }
                }
            }
        }
    }
}

fn check_signed_update(
    app: &Path,
    unlinked: &exact_plan::Plan,
    linked: &exact_plan::Plan,
) -> exact_module_schema::local::Release {
    use super::signed::{Fixture, SCHEMA};
    use exact_delivery::{DeliveryBootstrap, Error};
    use exact_module_schema::Target;

    fs::write(
        app.join("delivery.json"),
        bootstrap(&signed_root()).to_string(),
    )
    .unwrap();
    let candidate = native_views::local::inspect(app, linked, Target::Ios).unwrap();
    let mut fixture = Fixture::new();
    fixture.envelope.plan_format = exact_plan::FORMAT_VERSION;
    let mut manifest = fixture.manifest(&[("hello.plan", &linked.encode())]);
    manifest.linked_capabilities = candidate.delivery_capabilities();
    let update = fixture.signed(1, &manifest);
    for (plan, linked) in [(unlinked, false), (linked, true)] {
        let packages = native_views::local::ios(plan, app).unwrap();
        let bytes = prepare(app, &mut String::new(), &mut vec![], &packages)
            .unwrap()
            .unwrap();
        let cfg: DeliveryBootstrap = serde_json::from_slice(&bytes).unwrap();
        fixture.envelope.linked_capabilities = cfg.linked_capabilities;
        let result = fixture.open().stage_update(update.input(), SCHEMA);
        if linked {
            result.unwrap();
            assert_eq!(
                fixture.envelope.linked_capabilities,
                manifest.linked_capabilities
            );
        } else {
            assert!(matches!(result, Err(Error::Envelope(_))), "{result:?}");
        }
    }
    candidate
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A self-signed root for `app.exact.apple`/`prod`, valid for the next 90 days.
fn signed_root() -> String {
    let key = Ed25519KeyPair::from_seed_unchecked(&[9; 32]).unwrap();
    let public = key.public_key().as_ref();
    let entry = format!("{} {}", hex(&Sha256::digest(public)), hex(public));
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let payload = format!(
        "exact-trust-v1:root\ndomain app.exact.apple\nchannel prod\nversion 1\n\
         issued_at {}\nexpires_at {}\nfreshness automated:86400\n\
         max_targets_validity 86400\nroot_threshold 1\nroot_keys 1\n{entry}\n\
         targets_threshold 1\ntargets_keys 1\n{entry}\ntimestamp_threshold 1\n\
         timestamp_keys 1\n{entry}",
        now - 60,
        now + 86_400 * 90
    );
    let sig = key.sign(payload.as_bytes());
    let key_id = hex(&Sha256::digest(public));
    format!("{payload}\n---\nsig {key_id} {}\n", hex(sig.as_ref()))
}

fn bootstrap(root_text: &str) -> serde_json::Value {
    serde_json::json!({
        "domain": "app.exact.apple",
        "channel": "prod",
        "origin": "https://updates.exact.example/app/metadata.json",
        "root_version": 1,
        "root_text": root_text,
        "target": "ios-arm64",
        "runtime_abi": 1,
        "plan_format": 1,
        "schema_version": 1
    })
}

#[test]
fn a_scroll_release_can_credit_the_first_safe_area_padding_in_an_update() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("delivery.json"),
        bootstrap(&signed_root()).to_string(),
    )
    .unwrap();
    let source = app.join("app.contract");
    let cover = "component App:\n  view:\n    scroll height=400 viewport-fit=\"cover\":\n      text \"Today\"\n";
    let editor =
        "component App:\n  view:\n    scroll height=400:\n      textarea aria-label=\"Notes\"\n";
    for (view, any, credit) in [
        (cover, false, false),
        (cover, true, true),
        (editor, true, false),
    ] {
        fs::write(&source, view).unwrap();
        let mut manifest = serde_json::json!({"app":{"id":"org.example.scroll","name":"Scroll"}});
        if any {
            manifest["host"] = serde_json::json!({"ios":{"updates":{"expressions":"any"}}});
        }
        fs::write(app.join("app.json"), manifest.to_string()).unwrap();
        let build = BuildAction::LinkOwn(core_product::Own::Core);
        let selected = prebuilt_reader_tests::Linked::of(
            build,
            Options::release(false),
            &source,
            &BTreeMap::new(),
        )
        .unwrap();
        let links = fs::read_to_string(selected.out.path().join("Links.swift")).unwrap();
        for hook in [
            "usesScrollPadding",
            "scrollPaddingHook",
            "refreshUnpublishedPadding",
        ] {
            assert_eq!(
                links.contains(&format!("func {hook}(")),
                credit,
                "{hook} for {view}"
            );
        }
    }
}

#[test]
fn mac_builds_record_their_host_features_and_authors_cannot() {
    use exact_delivery::{DeliveryBootstrap, MAC_HOST, MAC_PLAN};
    let bundle = tempfile::tempdir().unwrap();
    let source = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    let mut config = bootstrap(&signed_root());
    config["linked_capabilities"] = serde_json::json!(["host.macos.v1.tooltips"]);
    let err = record_mac_host(
        config.to_string().as_bytes(),
        [],
        bundle.path(),
        (&source, b"plan"),
        b"",
    )
    .unwrap_err();
    assert!(
        err.to_string().contains("cannot declare host.macos"),
        "{err}"
    );

    config["linked_capabilities"] = serde_json::json!(["scanner"]);
    let bytes = record_mac_host(
        config.to_string().as_bytes(),
        ["field", "tooltips"],
        bundle.path(),
        (&source, b"plan"),
        b"shapes",
    )
    .unwrap();
    let (cfg, _) = DeliveryBootstrap::parse_and_validate(&bytes).unwrap();
    let plan = format!("{MAC_PLAN}{}", hex(&Sha256::digest(b"plan")));
    let vectors = format!("{MAC_PLAN}vectors.bin#{}", hex(&Sha256::digest(b"shapes")));
    let expected = [
        "scanner",
        MAC_HOST,
        "host.macos.v1.field",
        "host.macos.v1.tooltips",
        &plan,
        &vectors,
    ];
    assert_eq!(cfg.linked_capabilities, expected.map(String::from).into());

    // The bootstrap limit applies to the generated file.
    let many: Vec<_> = (0..2_000).map(|i| format!("feature_{i:04}")).collect();
    let names = many.iter().map(String::as_str);
    let err = record_mac_host(
        config.to_string().as_bytes(),
        names,
        bundle.path(),
        (&source, b"plan"),
        b"",
    )
    .unwrap_err();
    assert!(err.to_string().contains("exceeds"), "{err}");
}

#[test]
fn prepare_selects_delivery_only_for_a_valid_signed_bootstrap() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut header, mut sources) = (String::new(), Vec::new());
    let packages = native_views::local::Packages::default();
    assert!(prepare(tmp.path(), &mut header, &mut sources, &packages)
        .unwrap()
        .is_none());
    assert!(header.is_empty() && sources.is_empty());

    // Only the signature differs from a valid bootstrap, so the refusal is the signature's.
    let root = signed_root();
    let sig = root.rfind(' ').unwrap() + 1;
    let flipped = if &root[sig..sig + 1] == "0" { "1" } else { "0" };
    let forged = format!("{}{flipped}{}", &root[..sig], &root[sig + 1..]);
    let path = tmp.path().join("delivery.json");
    fs::write(&path, bootstrap(&forged).to_string()).unwrap();
    let err = prepare(tmp.path(), &mut header, &mut sources, &packages).unwrap_err();
    assert!(
        err.to_string().contains("InsufficientSignatures"),
        "a forged root must be refused by its signature, got: {err}"
    );
    assert!(header.is_empty() && sources.is_empty());

    fs::write(&path, bootstrap(&root).to_string()).unwrap();
    let canonical = prepare(tmp.path(), &mut header, &mut sources, &packages)
        .unwrap()
        .unwrap();
    let parsed: serde_json::Value = serde_json::from_slice(&canonical).unwrap();
    assert_eq!(parsed["origin"], bootstrap(&root)["origin"]);
    assert_eq!(header, C_HEADER);
    assert!(header.contains("exact_delivery_crash_marker_retain"));
    assert!(sources[0].ends_with("apple/delivery/swift/DeliveryHost.swift"));
}

#[test]
fn staging_refuses_an_optional_asset_it_cannot_remove() {
    for name in ["app.ibc", "launch.exls"] {
        let bundle = tempfile::tempdir().unwrap();
        let path = bundle.path().join(name);
        let stage = || stage_bundle_assets(bundle.path(), None, None, b"plan", None, true);
        fs::write(&path, b"stale").unwrap();
        stage().unwrap();
        assert!(!path.exists());
        fs::create_dir(&path).unwrap();
        assert!(stage().unwrap_err().to_string().contains(name));
    }
}

#[test]
fn bundle_records_the_plan_digest_only_for_delivery_apps() {
    let tmp = tempfile::tempdir().unwrap();
    write_bundle(tmp.path(), None, None, b"plan", None, None).unwrap();
    assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 0);

    write_bundle(tmp.path(), Some(b"{}"), None, b"plan", None, None).unwrap();
    let assets: BTreeMap<String, exact_delivery::Blob> =
        serde_json::from_slice(&fs::read(tmp.path().join("delivery-assets.json")).unwrap())
            .unwrap();
    assert_eq!(
        assets.keys().collect::<Vec<_>>(),
        ["hello.plan", "vectors.bin"]
    );
    // A binary with drawings asks every update for the file, also one that draws nothing. A
    // build into the bundle of an app that drew something leaves no old file.
    let vectors = tmp.path().join("vectors.bin");
    assert_eq!(fs::read(&vectors).unwrap(), NO_VECTORS);
    publication::stage_vectors(tmp.path(), Some(b"shapes")).unwrap();
    assert_eq!(fs::read(&vectors).unwrap(), b"shapes");
    publication::stage_vectors(tmp.path(), None).unwrap();
    assert!(!vectors.exists());
    let plan = assets["hello.plan"];
    assert_eq!(plan.bytes, 4);
    assert_eq!(plan.sha256, <[u8; 32]>::from(Sha256::digest(b"plan")));
    assert_eq!(fs::read(tmp.path().join("delivery.json")).unwrap(), b"{}");

    // When an app bundles `app.ibc` and `launch.exls`, delivery-assets.json records all digests atomically.
    let with_ibc = tempfile::tempdir().unwrap();
    write_bundle(
        with_ibc.path(),
        Some(b"{}"),
        None,
        b"plan",
        Some(b"IBC2-payload"),
        Some(b"EXLS-bytes"),
    )
    .unwrap();
    let assets: BTreeMap<String, exact_delivery::Blob> =
        serde_json::from_slice(&fs::read(with_ibc.path().join("delivery-assets.json")).unwrap())
            .unwrap();
    assert_eq!(
        assets.keys().collect::<Vec<_>>(),
        ["app.ibc", "hello.plan", "launch.exls", "vectors.bin"]
    );
    assert_eq!(assets["app.ibc"].bytes, 12);
    assert_eq!(assets["launch.exls"].bytes, 10);
    assert_eq!(
        assets["app.ibc"].sha256,
        <[u8; 32]>::from(Sha256::digest(b"IBC2-payload"))
    );

    // An origin product launches from its envelope, so that is the asset recorded.
    let origin = tempfile::tempdir().unwrap();
    fs::write(origin.path().join("vectors.bin"), b"shapes").unwrap();
    record(
        origin.path(),
        Some(b"{}"),
        origin_product::RESOURCE,
        b"envelope",
        None,
        None,
    )
    .unwrap();
    let assets: BTreeMap<String, exact_delivery::Blob> =
        serde_json::from_slice(&fs::read(origin.path().join("delivery-assets.json")).unwrap())
            .unwrap();
    assert_eq!(
        assets.keys().collect::<Vec<_>>(),
        ["origin.plan", "vectors.bin"]
    );
    assert_eq!(assets["origin.plan"].bytes, 8);
    assert_eq!(assets["vectors.bin"], blob(b"shapes"));

    let mut args = vec!["libexact_apple_session.a".to_string()];
    link(&mut args, false, true, false).unwrap();
    assert_eq!(
        args,
        ["libexact_apple_session.a"],
        "no delivery, no link unit"
    );
}

#[test]
fn only_the_linked_release_leaves_an_expression_record_beside_the_app() {
    use core_product::{Own, Selected};
    let plan =
        contract::compile("component App:\n  state n = 1\n  view:\n    text \"Count\" padding-top=\"env(safe-area-inset-top)\"\n").unwrap();
    let mut linked = Selected::of(&BuildAction::LinkOwn(Own::Core));
    linked
        .register(
            &plan,
            None,
            false,
            false,
            false,
            false,
            &mut String::new(),
            &mut String::new(),
        )
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let bundle = dir.path().join("App.app");
    fs::create_dir(&bundle).unwrap();
    let executable = bundle.join("App");
    fs::write(&executable, b"release").unwrap();
    let product = Product {
        bundle,
        executable,
        identifier: "app".into(),
        executable_bytes: 7,
        bundle_bytes: 7,
        ledger: BTreeMap::new(),
    };
    let path = dir.path().join(EXPRESSION_RECORD);
    fs::hard_link(&product.executable, &path).unwrap();
    record_links(&product, Some(b"bootstrap"), linked.delivery.as_ref()).unwrap();
    let record: BuildRecord = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert!(!record.links.bodies.is_empty());
    assert!(!record.links.styles.is_empty());
    record
        .each_missing_style(&plan, |name, _| panic!("missing {name}"))
        .unwrap();
    assert_eq!(
        record.executable_sha256,
        format!("{:x}", Sha256::digest(b"release"))
    );
    assert_eq!(
        record.bootstrap_sha256.unwrap(),
        format!("{:x}", Sha256::digest(b"bootstrap"))
    );
    assert_eq!(fs::read(&product.executable).unwrap(), b"release");
    assert!(!product.bundle.join(EXPRESSION_RECORD).exists());
    record_links(&product, None, None).unwrap();
    assert!(!path.exists());
}

#[test]
fn archive_forces_its_own_evaluator_even_with_inherited_core_links() {
    let plan = CoreArchivePlan {
        catalogue: "rust".into(),
        piece: "session".into(),
        target: "aarch64-apple-ios".into(),
        ..Default::default()
    };
    let args = core_archive_recipe("out", &plan, Some("Single.rs")).unwrap();
    for setting in [
        r#"env.EXACT_CORE_LINKS.value="Single.rs""#,
        "env.EXACT_CORE_LINKS.force=true",
    ] {
        assert!(
            args.windows(2).any(|pair| pair == ["--config", setting]),
            "{args:?}"
        );
    }
}

#[test]
fn world_archive_does_not_claim_the_generated_body_table() {
    use core_product::{Own, Selected};
    let plan = contract::compile("component App:\n  state n = 1\n  view:\n    text n\n").unwrap();
    let mut world = Selected::of(&BuildAction::LinkOwn(Own::Core));
    world.set_worlds(true);
    world
        .register(
            &plan,
            None,
            false,
            false,
            false,
            false,
            &mut String::new(),
            &mut String::new(),
        )
        .unwrap();
    assert!(world.delivery.is_none());
}

#[test]
fn expression_records_match_the_apple_builder_fixtures() {
    let mut dirs = vec![root().join("apple/tool/tests")];
    let mut checked = 0;
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                dirs.push(path);
                continue;
            }
            if path.extension().is_none_or(|ext| ext != "contract") {
                continue;
            }
            // Fragments, templates and refusal cases have no standalone release links.
            let Ok(plan) = contract::compile_path(&path) else {
                continue;
            };
            let Ok(links) = exact_core_link::emit_uikit(&plan, true, true, true, true) else {
                continue;
            };
            let keys = LinkedValues::collect(&plan, true, false).unwrap();
            launch_link_tests::check_expression_record(&links, &keys.bodies);
            check_style_record(&links, &keys);
            checked += 1;
        }
    }
    assert!(
        checked >= 110,
        "only {checked} fixtures emitted UIKit links"
    );
}

#[test]
fn expression_record_matches_generated_links_with_an_empty_row() {
    let mut plan = contract::compile(
        "component App:\n  state a = 1\n  state b = 1\n  view:\n    text a + b\n",
    )
    .unwrap();
    let links = exact_core_link::emit_uikit(&plan, false, false, false, false).unwrap();
    let usage = exact_core_link::admit_ios(&plan, false).unwrap().used;
    // Admission rejects empty ranges. Replace one duplicate after admission
    // so the set of nonempty keys still matches the generated source.
    plan.slots[0].init = Default::default();
    let mut keys = std::collections::BTreeSet::new();
    each_expression(&plan, &usage, exact_core_link::DYNAMIC.opcodes, |_, key| {
        keys.insert(key.to_vec());
    });
    launch_link_tests::check_expression_record(&links, &keys.into_iter().collect::<Vec<_>>());
}

fn check_style_record(links: &str, keys: &LinkedValues) {
    for arm in links.lines().map(str::trim).filter(|s| {
        (s.contains(" if b.written") || s.contains(" if !b.written"))
            && !s.contains("grid_template_id")
            && !s.contains("Some(Set(Math(")
    }) {
        let hash = format!("{:x}", Sha256::digest(arm.as_bytes()));
        assert!(
            keys.styles.binary_search(&hash).is_ok(),
            "unrecorded arm {arm}"
        );
    }
}

#[test]
fn style_record_follows_generated_cases_across_math_table_order() {
    let source = r#"style Cards:
  listStyle="inset-grouped"
component App:
  state active = true
  state n = 1
  state ink = "red"
  action change:
    ink = "blue"
    n = n + 1
    active = !active
  view:
    column:
      text "Value" padding-top="calc(10vw + 1px)"
      text "Other" padding-bottom="calc(20vw + 1px)"
      text "Live" padding-top=`calc(env(safe-area-inset-top) + ${n}px)`
      view display="grid" grid-template-columns=(active ? "1fr" : "2fr")
      text "Open" line-height=`${n}px` color=(active ? ink : "AccentColor")
      text "Closed" padding-left=(active ? "env(safe-area-inset-left)" : "env(safe-area-inset-right)")
      list class=Cards cardInset=8:
        section:
          header:
            text "Card"
          row:
            text "Amount"
"#;
    let build = |source: &str| {
        let plan = contract::compile(source).unwrap();
        let links = exact_core_link::emit_uikit(&plan, false, true, true, false).unwrap();
        let keys = LinkedValues::collect(&plan, false, false).unwrap();
        check_style_record(&links, &keys);
        (links, keys.styles)
    };
    let (links, keys) = build(source);
    for marker in [
        "LineHeights::PLAIN",
        "AccentColor",
        "grid_template_id::<true>",
        "Ios) if !b.written",
        "-exact-grouped-row-inset+8",
        "inset-right",
    ] {
        assert!(links.contains(marker), "missing {marker}");
    }
    let mut swapped = source.lines().collect::<Vec<_>>();
    let first = swapped.iter().position(|s| s.contains("10vw")).unwrap();
    swapped.swap(first, first + 1);
    let (other, reordered) = build(&swapped.join("\n"));
    assert!(links.contains(r#""calc(10vw + 1px)") => Some(Set(Math(1)))"#));
    assert!(other.contains(r#""calc(10vw + 1px)") => Some(Set(Math(2)))"#));
    assert_eq!(keys, reordered);
    for (from, to) in [
        ("cardInset=8", "cardInset=4"),
        ("2fr", "3fr"),
        ("20vw", "30vw"),
        (" + ${n}px)", " + ${n}px + 8px)"),
        ("AccentColor", "CanvasText"),
        ("inset-right", "inset-bottom"),
        ("line-height=`${n}px`", "line-height=1"),
    ] {
        assert_ne!(keys, build(&source.replace(from, to)).1, "{from}");
    }
}

fn drawing(source: &str) -> (exact_plan::Plan, exact_delivery::BundleManifest) {
    let plan = contract::compile(source).unwrap();
    let vectors = exact_apple_stamp::vectors::bake(&plan).unwrap();
    let mut manifest = signed::Fixture::new().manifest(&[]);
    manifest.linked_capabilities = ios_needs(&plan);
    manifest.assets = [("vectors.bin".to_owned(), blob(&vectors))].into();
    (plan, manifest)
}

#[test]
fn an_ios_update_needs_each_placed_widget_kind_it_reads() {
    let source = r#"type Placed = { readAt: number? }
component App:
  resource first = placedWidgets(kind="forecast") as shape Placed
  view:
    text "Weather"
"#;
    let (before, installed) = drawing(source);
    let (after, update) = drawing(&source.replace(
        "  view:",
        "  resource second = placedWidgets(kind=\"rain\") as shape Placed\n  view:",
    ));
    let mut fixture = signed::Fixture::new();
    fixture.envelope.linked_capabilities = installed.linked_capabilities.clone();
    let mut manifest = fixture.manifest(&[("hello.plan", &after.encode())]);
    manifest.linked_capabilities = update.linked_capabilities.clone();
    let candidate = fixture.signed(1, &manifest);
    let staged = fixture
        .open()
        .stage_update(candidate.input(), signed::SCHEMA);
    assert!(
        matches!(staged, Err(exact_delivery::Error::Envelope(ref reason))
        if reason == "capability host.ios.v1.placed:rain"),
        "{staged:?}"
    );

    let error = check_ios_update(Some(&before), &after, &installed).unwrap_err();
    assert!(error.contains("host.ios.v1.placed:rain"), "{error}");
    check_ios_update(Some(&before), &after, &update).unwrap();
    check_ios_update(Some(&after), &before, &installed).unwrap();
}

#[test]
fn an_ios_update_brings_the_drawings_of_its_own_plan() {
    let source = "component App:\n  view:\n    column:\n      svg width=24 height=24 viewBox=\"0 0 24 24\":\n        path d=\"M5 12h14\"\n      svg width=24 height=24 viewBox=\"0 0 24 24\":\n        path d=\"M12 5v14\"\n";
    let (old, installed) = drawing(source);
    // The new text gives each drawing another number, so the installed file has the wrong rows.
    let source = source.replace("    column:\n", "    column:\n      text \"New\"\n");
    let (plan, update) = drawing(&source);
    assert_eq!(
        update.linked_capabilities,
        [exact_delivery::IOS_VECTORS.to_owned()].into()
    );
    check_ios_update(None, &plan, &update).unwrap();
    let mut unlisted = update.clone();
    unlisted.linked_capabilities.clear();
    // With the numbers of the installed drawings, an app that keeps its own file draws the same.
    check_ios_update(Some(&plan), &plan, &unlisted).unwrap();
    unlisted.assets.clear();
    check_ios_update(Some(&plan), &plan, &unlisted).unwrap();
    unlisted.assets.clone_from(&update.assets);
    for prior in [None, Some(&old)] {
        let error = check_ios_update(prior, &plan, &unlisted).unwrap_err();
        assert!(error.contains("lists no host.ios.v1.vectors"), "{error}");
    }
    for assets in [BTreeMap::new(), installed.assets] {
        let stale = exact_delivery::BundleManifest {
            assets,
            ..update.clone()
        };
        let error = check_ios_update(Some(&old), &plan, &stale).unwrap_err();
        assert!(error.contains("no vectors.bin of its own plan"), "{error}");
    }
}

#[test]
fn an_ios_update_names_the_parts_of_the_drawing_code_that_it_needs() {
    let source = |shape: &str| {
        format!("component App:\n  state r = 4\n  action go:\n    r = 9\n  view:\n    column:\n      button \"Go\" press=go\n      svg width=24 height=24:\n        {shape}\n")
    };
    let (still, installed) = drawing(&source("circle cx=12 cy=12 r=r"));
    for (shape, parts) in [
        (
            "circle cx=12 cy=12 r=r transition=\"r 200ms\"",
            &["moving"][..],
        ),
        (
            "circle cx=12 cy=12 r=r stroke=\"red\" stroke-dasharray=4",
            &["moving"],
        ),
        (
            "circle r=4 stroke=\"red\" stroke-dasharray=`${r} 9`",
            &["moving"],
        ),
        (
            "circle r=4 clip-path=\"url(#c)\"\n        clipPath id=\"c\":\n          circle r=2",
            &["clips"],
        ),
        (
            "circle r=4 fill=\"url(#g)\"\n        linearGradient id=\"g\":\n          stop stop-color=\"red\"\n          stop offset=1 stop-color=\"blue\"",
            &["gradients"],
        ),
        (
            "for x in [4, 9] key=x:\n          circle cx=x r=4",
            &["loops"],
        ),
        (
            "circle r=4 fill=\"-exact-system-red\"",
            &["color:system-red"],
        ),
        (
            r#"circle r=4 fill=(r > 5 ? "-exact-system-red" : "blue")"#,
            &["color:system-red"],
        ),
        (
            "circle r=4 stroke=\"red\" stroke-dasharray=4 pathLength=9",
            &[],
        ),
    ] {
        let (plan, mut update) = drawing(&source(shape));
        let new: Vec<_> = update
            .linked_capabilities
            .difference(&installed.linked_capabilities)
            .map(|name| name.strip_prefix("host.ios.v1.vectors-").unwrap())
            .collect();
        assert_eq!(new, parts, "{shape}");
        check_ios_update(None, &plan, &update).unwrap();
        update.linked_capabilities = installed.linked_capabilities.clone();
        check_ios_update(Some(&plan), &plan, &update).unwrap();
        let refused = check_ios_update(Some(&still), &plan, &update);
        assert_eq!(refused.is_err(), !parts.is_empty());
        if let Some(part) = parts.first() {
            let error = refused.unwrap_err();
            assert!(error.contains(&format!("vectors-{part}, ")), "{error}");
        }
    }
}

#[test]
fn an_ios_update_keeps_the_font_table_of_the_installed_app() {
    let plan = |families: &str| {
        let source = format!("component App:\n  view:\n    column:\n{families}");
        contract::compile(&source).unwrap()
    };
    let one = "      text \"A\" font-family=\"Georgia, serif\"\n";
    let other = "      text \"B\" font-family=\"Courier, monospace\"\n";
    let plain = plan("      text \"A\"\n");
    assert!(ios_needs(&plain).is_empty(), "{:?}", ios_needs(&plain));
    let before = plan(one);
    let installed = ios_needs(&before);
    assert_eq!(installed.len(), 1);
    assert_eq!(
        installed,
        ios_needs(&plan(&(one.to_owned() + "      row\n")))
    );
    // Its first stack takes the number of the installed one.
    let moved = plan(&(other.to_owned() + one));
    assert_ne!(installed, ios_needs(&moved));
    let mut update = signed::Fixture::new().manifest(&[]);
    update.linked_capabilities = installed;
    check_ios_update(None, &before, &update).unwrap();
    let error = check_ios_update(Some(&before), &moved, &update).unwrap_err();
    assert!(error.contains("file:font-stacks.json#"), "{error}");
    update.linked_capabilities.clear();
    check_ios_update(Some(&before), &before, &update).unwrap();
}

/// Routes with settings of each kind that `Links.swift` holds by number.
const ROUTES: &str = r#"routes nav:
  home "/" split Home width=240 minWidth=600:
    item "/item"
    draft "/draft" modal detents="medium,large" sizing="form" width=420 undimmed="medium"
component App:
  view:
    main:
      outlet
component Home:
  view:
    text "Home"
component Item:
  view:
    text "Item"
component Draft:
  view:
    text "Draft"
"#;

type Names = std::collections::BTreeSet<String>;

/// What an app with the list `installed` says to an update with the plan `after`.
fn stage(installed: &Names, after: &exact_plan::Plan, listed: Names) -> String {
    let mut fixture = signed::Fixture::new();
    fixture.envelope.linked_capabilities = installed.clone();
    let mut update = fixture.manifest(&[("hello.plan", &after.encode())]);
    update.linked_capabilities = listed;
    let signed = fixture.signed(1, &update);
    let staged = fixture.open().stage_update(signed.input(), signed::SCHEMA);
    staged.map_or_else(|error| error.to_string(), |_| "staged".into())
}

#[test]
fn an_ios_update_needs_the_departure_prompt_in_the_binary() {
    let source = include_str!("../../tests/navigation/departure/app.contract");
    let (before, installed) =
        drawing(&source.replace(r#" -exact-confirm-leave=(draft != "")"#, ""));
    let (after, update) = drawing(source);
    let needs = &update.linked_capabilities;
    let refused = stage(&installed.linked_capabilities, &after, needs.clone());
    assert!(refused.contains("host.ios.v1.confirm_leave"), "{refused}");
    let error = check_ios_update(Some(&before), &after, &installed).unwrap_err();
    assert!(error.contains("-exact-confirm-leave"), "{error}");
    check_ios_update(Some(&before), &after, &update).unwrap();
    assert_eq!(stage(needs, &after, needs.clone()), "staged");
}

#[test]
fn an_ios_update_needs_the_refusal_reader_in_the_binary() {
    let after = contract::compile(
        r#"type Release = { refusedSeq: number }
component App:
  resource release = exactDelivery() as shape Release
  view:
    text `Refused ${release.refusedSeq}`
"#,
    )
    .unwrap();
    let needs = ios_needs(&after);
    let mut update = signed::Fixture::new().manifest(&[]);
    update.linked_capabilities.clear();
    let error = check_ios_update(None, &after, &update).unwrap_err();
    assert!(error.contains("update refusal reader"), "{error}");
    update.linked_capabilities = needs.clone();
    check_ios_update(None, &after, &update).unwrap();
    assert_ne!(stage(&Names::new(), &after, needs.clone()), "staged");
    assert_eq!(stage(&needs, &after, needs.clone()), "staged");
}

#[test]
fn an_ios_update_keeps_the_placed_sheet_at_its_installed_route_number() {
    let source = ROUTES
        .replace(" split Home width=240 minWidth=600", "")
        .replace(
            r#"detents="medium,large" sizing="form" width=420 undimmed="medium""#,
            r#"-exact-sheet-placement="leading""#,
        );
    let installed = ios_needs(&contract::compile(&source).unwrap());
    let above = source.replace("    draft", "    info \"/info\"\n    draft")
        + "component Info:\n  view:\n    text \"Info\"\n";
    let after = contract::compile(&above).unwrap();
    let refused = stage(&installed, &after, ios_needs(&after));
    assert!(
        refused.contains("route settings, which only a new binary can change"),
        "{refused}"
    );
}

#[test]
fn an_ios_update_keeps_the_route_settings_of_the_installed_app() {
    let before = contract::compile(ROUTES).unwrap();
    let installed = ios_needs(&before);
    let mut update = signed::Fixture::new().manifest(&[]);
    let new_page = "component Info:\n  view:\n    text \"Info\"\n";
    let text = ROUTES.replace("text \"Home\"", "text \"New\"\n    text \"Home\"");
    let below = ROUTES.replace("component App:", "  info \"/info\"\ncomponent App:") + new_page;
    for source in [text, below] {
        let after = contract::compile(&source).unwrap();
        assert_eq!(
            stage(&installed, &after, ios_needs(&after)),
            "staged",
            "{source}"
        );
        update.linked_capabilities = installed.clone();
        check_ios_update(Some(&before), &after, &update).unwrap();
        // An app from before the name keeps settings that fit the plan.
        update.linked_capabilities.clear();
        check_ios_update(Some(&before), &after, &update).unwrap();
    }
    let above = ROUTES.replace("  home", "  info \"/info\"\n  home") + new_page;
    let plain = ROUTES
        .replace(" split Home width=240 minWidth=600", "")
        .replace(
            " detents=\"medium,large\" sizing=\"form\" width=420 undimmed=\"medium\"",
            "",
        );
    for source in [
        above,
        plain,
        ROUTES.replace("width=240", "width=250"),
        ROUTES.replace("\"medium,large\"", "\"medium,50%\""),
        ROUTES.replace("width=420", "width=430"),
        ROUTES.replace("sizing=\"form\" width=420", "sizing=\"page\""),
        ROUTES.replace("undimmed=\"medium\"", "undimmed=\"large\""),
    ] {
        assert_ne!(source, ROUTES);
        let after = contract::compile(&source).unwrap();
        let refused = stage(&installed, &after, ios_needs(&after));
        let reason = "route settings, which only a new binary can change";
        assert!(refused.contains(reason), "{refused}: {source}");
        // A copied list would pass on the device.
        update.linked_capabilities = installed.clone();
        let error = check_ios_update(Some(&before), &after, &update).unwrap_err();
        assert!(error.contains("settings of another plan"), "{error}");
        update.linked_capabilities.clear();
        let error = check_ios_update(Some(&before), &after, &update).unwrap_err();
        assert!(error.contains("Ship a new binary"), "{error}");
    }
}

/// `Links.swift` holds the stops of a page by the place of its element in the plan.
#[test]
fn an_ios_update_keeps_the_page_detents_of_the_installed_app() {
    let source = r#"component App:
  view:
    column:
      column navigationKey="details" navigationPresentation="modal" navigationDetent="medium large":
        text "Details"
      text "Below"
"#;
    let needs = |source: &str| {
        let plan = contract::compile(source).unwrap();
        let names = ios_needs(&plan);
        (plan, names)
    };
    let (_, installed) = needs(source);
    let above = source.replacen("column:\n", "column:\n      row\n", 1);
    let stops = source.replace("medium large", "large");
    let plain = source.replace(" navigationDetent=\"medium large\"", "");
    for changed in [above, stops, plain] {
        assert_ne!(changed, source);
        let (after, listed) = needs(&changed);
        let refused = stage(&installed, &after, listed);
        let reason = "route settings, which only a new binary can change";
        assert!(refused.contains(reason), "{refused}: {changed}");
    }
    let (after, listed) = needs(&source.replace("\"Below\"", "\"Under\"\n      row"));
    assert_eq!(stage(&installed, &after, listed), "staged");
}

#[test]
fn an_ios_update_keeps_the_canvas_worlds_of_the_installed_app() {
    let source = r#"component App:
  view:
    column:
      canvas surface=garden()
      canvas surface=arena()
      text "Below"
"#;
    let bundle = tempfile::tempdir().unwrap();
    let names = |plan: &exact_plan::Plan, worlds: &str| {
        let mut manifest = contract::Manifest::default();
        manifest.json = serde_json::json!({});
        for name in worlds.split_whitespace() {
            manifest.json["worlds"][name] = name.into();
        }
        let data = bootstrap(&signed_root()).to_string().into_bytes();
        let path = bundle.path();
        let bytes = record_ios_needs(path, Some(data), plan, path, &manifest, false, false);
        let recorded: exact_delivery::DeliveryBootstrap =
            serde_json::from_slice(&bytes.unwrap().unwrap()).unwrap();
        let mut names = recorded.linked_capabilities;
        names.retain(|name| name.starts_with("host.ios."));
        names
    };
    let compile = |source: &str| contract::compile(source).unwrap();
    let before = compile(source);
    let installed = names(&before, "arena garden");
    assert_eq!(installed.len(), 1);
    assert!(names(&before, "").is_empty());

    let mut update = signed::Fixture::new().manifest(&[]);
    update.linked_capabilities = installed.clone();
    let text = compile(&source.replace("Below", "Under"));
    let listed = names(&text, "arena garden");
    assert_eq!(stage(&installed, &text, listed), "staged");
    check_ios_update(Some(&before), &text, &update).unwrap();

    let reason = "canvas worlds, which only a new binary can change";
    // One row gives the first canvas the number that the second had.
    let above = source.replace("column:\n", "column:\n      row\n");
    let swapped = source.replace("garden()", "arena()");
    let plain = "component App:\n  view:\n    text \"Hello\"\n";
    for source in [&above, &swapped, plain] {
        let after = compile(source);
        let refused = stage(&installed, &after, names(&after, "arena garden"));
        assert!(refused.contains(reason), "{refused}: {source}");
        let error = check_ios_update(Some(&before), &after, &update).unwrap_err();
        assert!(error.contains("canvas worlds of another plan"), "{error}");
    }
    // A canvas that names no world shows the first one.
    let unnamed = compile(&source.replace(" surface=garden()", ""));
    let refused = stage(
        &names(&unnamed, "arena"),
        &unnamed,
        names(&unnamed, "alps arena"),
    );
    assert!(refused.contains(reason), "{refused}");
}

/// Names that a host reads from the app's bundle, and why an update cannot make one wrong. Add
/// a file here only if no number of a plan picks a row in it. Otherwise a release has to bring
/// it (`record`) or the list has to name its digest (`record_ios_needs`).
const BUNDLED: [(&str, &str); 13] = [
    ("score.plan", "the tvOS host takes no iOS updates"),
    ("delivery.json", "describes the installed app"),
    ("delivery-assets.json", "describes the installed app"),
    ("hello.sites", "a development build only"),
    ("app.sites", "the Mac development control server only"),
    ("ExactPhone.json", "pairs a development phone with the Mac"),
    ("fixtures.json", "a development build only"),
    ("share.ibc", "Info.plist names its one function"),
    ("kind.refresh", "Mac widget extensions take no updates"),
    ("widget.ibc", "Mac widget extensions take no updates"),
    ("ExactImages/\\(name)\\(suffix)", "an asset, by name"),
    ("name", "an asset, by name"),
    (
        "String(document).html",
        "a build with an iframe takes no update",
    ),
];

/// The files that the list of an iOS build names with a digest. An update that comes with
/// another one is refused. The kinds are the variables of the extension that hold them.
fn listed() -> std::collections::BTreeSet<String> {
    let app = tempfile::tempdir().unwrap();
    let source = r#"type Props = { title: string }
type Entry = { date: number, props: Props }
type Facts = { linked: bool }
component App
  resource activities = exactActivities() as shape Facts
  state card = [Entry(date=0, props=Props(title="Tea"))]
  view
    link href="/" draggable=true dataTransfer=DataTransfer(files=["app:/data/a"], names=["A"])
      text `Tea ${activities.linked}` font-family="Georgia, serif"
component Card
  props
    title: string
  view
    text title
component Status
  props
    title: string
  view
    view slot="lockScreen"
      text title
    view slot="compactLeading"
      text title
    view slot="compactTrailing"
      text title
    view slot="minimal"
      text title
    view slot="expanded"
      view slot="leading"
        text title
      view slot="trailing"
        text title
      view slot="center"
        text title
      view slot="bottom"
        text title
"#;
    let manifest = serde_json::json!({
        "app": {"id": "example.card", "name": "Card"},
        "live_activities": [{"kind": "activity", "component": "Status", "state": "Props",
            "preview": {"title": "Tea"}}],
        "widgets": [{"kind": "kind", "families": ["systemSmall"], "component": "Card",
            "props": "Props", "refresh": "card", "preview": {"title": "Tea"}}]
    });
    fs::write(app.path().join("app.contract"), source).unwrap();
    fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
    let manifest = contract::Manifest::read(app.path()).unwrap();
    let plan = contract::compile_path(&app.path().join("app.contract")).unwrap();
    for table in ["ExactDragReads.json", "ExactShareReads.json"] {
        fs::write(app.path().join(table), r#"["app:/data"]"#).unwrap();
    }
    let bootstrap = bootstrap(&signed_root()).to_string().into_bytes();
    let bytes = record_ios_needs(
        app.path(),
        Some(bootstrap),
        &plan,
        app.path(),
        &manifest,
        false,
        false,
    )
    .unwrap();
    let list: exact_delivery::DeliveryBootstrap = serde_json::from_slice(&bytes.unwrap()).unwrap();
    let source = ios_source_needs(app.path(), &plan).unwrap();
    let mut missing =
        exact_delivery::missing_capabilities(&source, &list.linked_capabilities).unwrap();
    assert_eq!(missing.next(), None);
    let names = list.linked_capabilities.iter().filter_map(|name| {
        let (name, _digest) = name.split_once('#')?;
        let kinds = [exact_delivery::IOS_WIDGET, exact_delivery::IOS_ACTIVITY];
        match kinds.iter().find_map(|prefix| name.strip_prefix(prefix)) {
            Some(kind) => Some(format!("{kind}.plan")),
            None => name.strip_prefix("host.ios.v1.file:").map(str::to_owned),
        }
    });
    names.collect()
}

/// Every file that Swift asks the main bundle for by name.
fn bundle_reads(dir: &Path, found: &mut BTreeMap<String, PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap();
        if path.is_dir() {
            if !matches!(name, "tests" | "target" | ".build" | "fixtures") {
                bundle_reads(&path, found);
            }
            continue;
        }
        if path.extension().is_none_or(|ext| ext != "swift") {
            continue;
        }
        let text = fs::read_to_string(&path).unwrap();
        for read in ["resources?", "resources"] {
            for call in text
                .split(&format!(r#"{read}.appendingPathComponent(""#))
                .skip(1)
            {
                let file = call.split('"').next().unwrap();
                found.entry(file.to_owned()).or_insert_with(|| path.clone());
            }
        }
        for call in text.split("forResource:").skip(1) {
            let word = |text: &str| {
                let text = text.trim_start();
                let end = match text.strip_prefix('"') {
                    Some(quoted) => return quoted.split('"').next().unwrap().to_owned(),
                    None => text.find([',', '\n']).unwrap(),
                };
                let end = if text[..end].ends_with(')') && !text[..end].contains('(') {
                    end - 1
                } else {
                    end
                };
                text[..end].to_owned()
            };
            let mut name = word(call);
            let kind = ["withExtension:", "ofType:"].iter().find_map(|label| {
                let (before, after) = call.split_once(label)?;
                (before.len() < 80).then(|| word(after))
            });
            if let Some(kind) = kind.filter(|kind| !kind.starts_with("nil")) {
                name = format!("{name}.{kind}");
            }
            found.entry(name).or_insert_with(|| path.clone());
        }
    }
}

#[test]
fn a_release_brings_every_file_that_a_plan_points_into() {
    let mut read = BTreeMap::new();
    for dir in ["apple", "host/macos/swift", "modules/packages"] {
        bundle_reads(&root().join(dir), &mut read);
    }
    let bundle = tempfile::tempdir().unwrap();
    let mut delivered = std::collections::BTreeSet::new();
    for plan in ["hello.plan", "origin.plan", "plan.bin"] {
        let (ibc, exls) = (Some(&b"code"[..]), Some(&b"requests"[..]));
        record(bundle.path(), Some(b"{}"), plan, b"plan", ibc, exls).unwrap();
        let assets = fs::read(bundle.path().join("delivery-assets.json")).unwrap();
        let assets: BTreeMap<String, exact_delivery::Blob> =
            serde_json::from_slice(&assets).unwrap();
        delivered.extend(assets.into_keys());
    }
    assert!(read.contains_key("ExactDragReads.json"));
    delivered.extend(listed());
    let kept = |name: &str| BUNDLED.iter().any(|(bundled, _)| *bundled == name);
    for (name, path) in &read {
        assert!(
            delivered.contains(name) ^ kept(name),
            "{} reads {name} from the app's bundle. An update with a new plan must bring it, the list must name its digest, or BUNDLED must say why neither is needed",
            path.display()
        );
    }
    for name in delivered
        .iter()
        .map(String::as_str)
        .chain(BUNDLED.map(|(name, _)| name))
    {
        assert!(read.contains_key(name), "no host reads {name}");
    }
}

#[path = "delivery_read_tests.rs"]
mod reads;

#[path = "delivery_link_tests.rs"]
mod links;

#[test]
#[ignore = "links a dynamic iOS host with the device SDK"]
fn dynamic_core_links_delivery() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("app.contract");
    fs::write(&source, "component App:\n  view:\n    text \"Hello\"\n").unwrap();
    fs::write(
        dir.path().join("delivery.json"),
        bootstrap(&signed_root()).to_string(),
    )
    .unwrap();
    let product = Options::development(false)
        .link_standalone(
            "dynamic-delivery",
            &source,
            BuildAction::LinkOwn(core_product::Own::DynamicCore),
        )
        .unwrap();
    assert!(product.bundle.join("delivery.json").is_file());
    let work = product.bundle.parent().unwrap();
    let links = fs::read_to_string(work.join("Links.swift")).unwrap();
    assert!(
        links.contains(r#"private let deliveryKinds = """#),
        "the placeholder plan must not restrict the dynamic core"
    );
    let header = fs::read_to_string(work.join("Links.h")).unwrap();
    assert!(header.contains("delivery_checked(void *, ExactDeliveryStatus,"));
}
