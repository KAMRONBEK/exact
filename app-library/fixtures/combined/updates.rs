// Exercise the host's signed update store with the files from the release it launched.
#[allow(dead_code)]
#[path = "../../../delivery/tests/common/mod.rs"]
mod signed;

use exact_delivery::{host::HostSession, BundleManifest, DeliveryBootstrap};
use std::{collections::BTreeMap, fs, path::Path};

fn fixture(target: &str) -> signed::Fixture {
    let mut fixture = signed::Fixture::new();
    fixture.root.domain = "dev.exact.combined".into();
    fixture.root.issued_at = 1704067200;
    fixture.root.expires_at = 4102444800;
    fixture.envelope.target = target.into();
    fixture
}

pub fn prepare(app: &Path, ext: &str, target: &str) {
    super::combined::score(app, ext, Some(target));
    let file = app.join("delivery.json");
    let mut config: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    config["root_text"] = String::from_utf8(fixture(target).bootstrap().root_bytes)
        .unwrap()
        .into();
    fs::write(file, config.to_string()).unwrap();
}

pub fn check(app: &Path, ext: &str, resources: &Path, plan_name: &str, prefix: &str) {
    let bootstrap = fs::read(resources.join("delivery.json")).unwrap();
    let config: DeliveryBootstrap = serde_json::from_slice(&bootstrap).unwrap();
    let assets = fs::read(resources.join("delivery-assets.json")).unwrap();
    let directory = tempfile::tempdir().unwrap();
    let launch = || {
        HostSession::launch_bootstrap_assets_json(
            &bootstrap,
            directory.path().join("store"),
            resources.to_owned(),
            &assets,
            Default::default(),
        )
        .unwrap()
    };
    let mut session = launch();
    let signer = fixture(&config.target);
    let mut manifest = BundleManifest {
        target: config.target,
        runtime_abi: config.runtime_abi,
        plan_format: config.plan_format,
        grants: config.grants,
        linked_capabilities: config.linked_capabilities,
        schema: signed::schema(),
        assets: serde_json::from_slice(&assets).unwrap(),
        plan_requirements: None,
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let sign = |seq, m: &BundleManifest| {
        signer.signed_with(
            seq,
            m,
            |v| {
                v.issued_at = now - 2;
                v.expires_at = now + 600;
            },
            |t| {
                t.issued_at = now - 1;
                t.expires_at = now + 600;
            },
        )
    };
    let mut bytes = fs::read(resources.join(plan_name)).unwrap();
    let at = bytes
        .windows(4)
        .position(|b| b == b"Bump")
        .expect("button title");
    bytes[at..at + 4].copy_from_slice(b"Plus");
    let plan = exact_plan::Plan::decode(&bytes).unwrap();
    let source = app.join(format!("app.{ext}"));
    let json = serde_json::from_slice(&fs::read(app.join("app.json")).unwrap()).unwrap();
    let host = exact_library_build::Host::for_target(manifest.target.split('-').next());
    let digest = || {
        format!(
            "{prefix}{}",
            exact_library_build::delivery_digest(app, host, &plan, &json)
                .unwrap()
                .unwrap()
        )
    };
    let pinned = digest();
    assert!(
        manifest.linked_capabilities.contains(&pinned),
        "{manifest:?}"
    );
    manifest
        .assets
        .insert(plan_name.into(), signed::blob(&bytes));
    if let Some(host) = exact_delivery::FEATURE_HOSTS
        .iter()
        .find(|h| h.target == manifest.target)
    {
        manifest
            .linked_capabilities
            .retain(|c| !c.starts_with(host.plan));
        manifest
            .linked_capabilities
            .extend(host.plan_files(&manifest.assets));
    }
    let blobs = BTreeMap::from([(manifest.assets[plan_name].sha256, bytes.clone())]);
    let update = sign(1, &manifest);
    let mut input = update.input();
    input.now = Some(now);
    session
        .stage_and_activate(input, &blobs, || Some(now))
        .unwrap();
    session.mark_clean_exit().unwrap();
    drop(session);
    let mut session = launch();
    assert_eq!(session.open_asset(plan_name).unwrap(), bytes);
    let original = fs::read_to_string(&source).unwrap();
    fs::write(&source, original.replace(" * 10", " * 20")).unwrap();
    manifest.linked_capabilities.remove(&pinned);
    let changed = digest();
    fs::write(source, original).unwrap();
    assert_ne!(pinned, changed);
    manifest.linked_capabilities.insert(changed);
    let wrong = sign(2, &manifest);
    let mut input = wrong.input();
    input.now = Some(now);
    let why = session
        .stage_and_activate(input, &blobs, || Some(now))
        .unwrap_err();
    assert!(why.to_string().contains("compiled app code"), "{why}");
    assert_eq!(session.open_asset(plan_name).unwrap(), bytes);
    session.mark_clean_exit().unwrap();
}
