//! Build an app-specific Linux presenter from the installed SDK (LLP 1231.000 D29).
use crate::ops::providers::{quoted, sdk_identity, Sdk, Stage};
use exact_linux_api as api;
use exact_module_schema::{codegen, local, Target};
use exact_plan::Plan;
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

#[derive(Default)]
struct Sources {
    camera: bool,
    clipboard: bool,
    stage: Stage,
}

impl Sources {
    fn collect(root: &Path, plan: &Plan) -> Result<Self, String> {
        let mut out = Self {
            clipboard: exact_core_link::app_clipboard_writer(plan, &root.join("app.json"))?,
            ..Self::default()
        };
        let (release, reminders) = local::linux_providers(
            root,
            plan,
            exact_pkg_notifications::schema,
            include_bytes!("../../../../host/linux/src/providers/notifications.rs"),
        )?;
        if let Some(schema) = reminders {
            out.stage.files.insert(
                "src/reminders.json".into(),
                serde_json::to_vec(&schema).map_err(|e| e.to_string())?,
            );
        }
        if !release.protocol_routes.is_empty() {
            return Err("Linux modules do not support protocol callbacks".into());
        }
        for id in release
            .implementations
            .keys()
            .filter(|id| id.as_str() != local::NOTIFICATIONS)
        {
            let schema = local::load(root, id, Target::Linux)?;
            out.camera |= local::linux_access(&schema)? == local::LinuxAccess::Camera;
            let api = codegen::generate_linux(&schema)?;
            out.stage
                .add(root, &schema, Target::Linux, (PACKAGE, api))?;
        }
        if release.implementations.is_empty() && !out.clipboard {
            return Err("no Linux packages selected".into());
        }
        out.stage.files.insert(
            "src/release.json".into(),
            serde_json::to_vec(&release).map_err(|e| e.to_string())?,
        );
        Ok(out)
    }

    fn verified(root: &Path, plan: &Plan, app: &api::App) -> Result<(Self, [u8; 32]), String> {
        let sources = Self::collect(root, plan)?;
        let input = sources.identity();
        if !matches!(&app.payload, Some(api::Payload::Providers(id)) if *id == input) {
            return Err("Linux provider inputs changed during the build".into());
        }
        Ok((sources, input))
    }

    fn identity(&self) -> [u8; 32] {
        self.stage.identity(&api::Provider::Providers.protocol())
    }

    fn main(&mut self, data: &[u8]) {
        let mut main = String::new();
        let mut packages = String::new();
        let mut views = String::new();
        let reminders = self.stage.files.contains_key("src/reminders.json");
        if reminders {
            packages.push_str("reminders,");
        }
        for name in &self.stage.packages {
            main.push_str(&format!("mod {name};\n"));
            views.push_str(&format!("{name}::api::UI,"));
            packages.push_str(&format!("{name}::package()?,\n"));
        }
        let digest: [u8; 32] = Sha256::digest(data).into();
        let run = format!(
            r#"exact_linux::desktop::run_providers(
        {digest:?},
        include_bytes!("release.json"),
        vec![{packages}],
        &[{views}],
    )"#
        );
        let run = if reminders {
            format!(
                r#"exact_linux::providers::Package::with_reminders(include_bytes!("reminders.json"), |reminders| {run})"#
            )
        } else {
            run
        };
        main.push_str(&format!(
            "fn main() -> Result<(), String> {{\n    {run}\n}}\n"
        ));
        self.stage
            .files
            .insert("src/main.rs".into(), main.into_bytes());
    }
}

const PACKAGE: &str = r#"
pub mod api;
mod implementation;
use exact_linux::providers::Package;
pub fn package()->Result<Package,String>{
    Package::linked(include_bytes!("schema.json"),||Box::new(api::Provider::default()))
}
"#;

pub(super) fn describe(root: &Path, plan: &Plan, dev: bool) -> Result<api::App, String> {
    if root.join("app.ts").exists() || root.join("app.ibc").exists() {
        return Err("Linux module packages cannot yet be combined with an app worker".into());
    }
    api::providers::describe(root, plan, dev, Sources::collect(root, plan)?.identity())
}

const MANIFEST: &str = r#"
[workspace]
resolver = "2"

[package]
name = "exact-linux-provider"
version = "0.1.0"
edition = "2021"
publish = false

[dependencies]
exact-linux = { path = HOSTPATH, features = ["providers", "TRANSPORT"] }

[profile.dev]
debug = 0
panic = "unwind"
incremental = false

[profile.release]
opt-level = 2
panic = "unwind"
strip = true
"#;

pub(super) fn camera(root: &Path, plan: &Plan, app: &api::App) -> Result<bool, String> {
    let (sources, _) = Sources::verified(root, plan, app)?;
    Ok(sources.camera)
}

pub(super) fn link(
    root: &Path,
    app: &api::App,
    plan: &Plan,
    release: bool,
    output: &Path,
) -> Result<(), String> {
    let (mut sources, input) = Sources::verified(root, plan, app)?;
    let sdk = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name("linux-sdk");
    let io = |e: std::io::Error| format!("Linux module SDK {}: {e}", sdk.display());
    let host = sdk.join("host/linux");
    use api::providers::Transport;
    let (extra, lock) = match api::providers::transport(app, plan) {
        Transport::Offline => ("desktop", "Provider.lock"),
        Transport::Reads => ("reads", "reads.lock"),
        Transport::Sends => ("sends", "sends.lock"),
    };
    let mut features = extra.to_owned();
    if sources.stage.files.contains_key("src/reminders.json") {
        features.push_str(r#"", "notifications"#);
    }
    let mut lock = lock.to_owned();
    for (name, needed) in [("camera", sources.camera), ("clipboard", sources.clipboard)] {
        if needed {
            features.push_str(&format!(r#"", "{name}"#));
            lock = format!("{name}-{lock}");
        }
    }
    let manifest = MANIFEST
        .replace("TRANSPORT", &features)
        .replace("HOSTPATH", &quoted(&host)?);
    let lock = fs::read(sdk.join(&lock)).map_err(|e| format!("Linux SDK {lock}: {e}"))?;
    let toolchain = fs::read(sdk.join("rust-toolchain.toml")).map_err(io)?;
    let version = sdk_identity(&sdk).map_err(io)?;
    let mut hash = Sha256::new();
    for part in [
        &input[..],
        &lock,
        &toolchain,
        &version,
        features.as_bytes(),
        MANIFEST.as_bytes(),
        &[release as u8, !plan.views.is_empty() as u8],
    ] {
        hash.update(Sha256::digest(part));
    }
    let mut bound = app.clone();
    bound.payload = Some(api::Payload::Providers(hash.finalize().into()));
    let data = api::encode(&bound, plan)?;
    sources.main(&data);
    let sdk = Sdk {
        host: "Linux",
        root: &sdk,
        lock: &lock,
        manifest: &manifest,
        builds: &root.join("target/exact-linux/modules/v1"),
        key: version,
    };
    let built = ("exact-linux-provider", &*output.join("app"));
    sdk.build(&sources.stage, "cargo".as_ref(), release, built, |cargo| {
        cargo.arg("--locked");
        if !plan.views.is_empty() {
            cargo.env("RUSTFLAGS", "--cfg exact_native");
        }
    })?;
    fs::write(output.join("app.exact"), data).map_err(|e| format!("app.exact: {e}"))
}
