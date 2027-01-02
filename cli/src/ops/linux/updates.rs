//! Opt-in Linux delivery (LLP 1231.000 D30).
use super::*;
use api::delivery::package::{self, Stamp};
use exact_delivery::{encode_hex, DeliveryBootstrap};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    io::{Read, Write},
};

#[derive(Deserialize)]
#[serde(tag = "mode", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum Setting {
    NextLaunch {},
    Live { slots: BTreeMap<String, String> },
}

pub(super) fn setting(root: &Path, plan: &exact_plan::Plan) -> Result<Option<Setting>, String> {
    let manifest = contract::Manifest::read(root)?;
    // A variant takes updates once it has a stream of its own.
    let stream = contract::variant().is_none() || contract::delivery_file(root).exists();
    let setting = manifest
        .json
        .pointer("/host/linux/updates")
        .filter(|_| stream);
    if setting.is_some() && api::providers::reminders(plan) {
        return Err(
            "To use @exact/notifications on Linux, omit host.linux.updates from app.json.".into(),
        );
    }
    if setting.is_some() && api::sounds::used(plan) {
        return Err(api::sounds::UPDATES.into());
    }
    setting
        .map(|value| Setting::deserialize(value).map_err(|e| format!("host.linux.updates: {e}")))
        .transpose()
}

pub(super) struct Package {
    boot: DeliveryBootstrap,
    bytes: Option<Vec<u8>>,
    live: bool,
}

const NATIVE: &str = "linux-native.json";

impl Setting {
    pub(super) fn prepare(
        self,
        map: &contract::SourceMap,
        plan: &exact_plan::Plan,
        release: Option<api::delivery::Release<'_>>,
    ) -> Result<(api::App, Package), api::Refusals> {
        let root = map.compiled_app_root();
        let mut data = Vec::new();
        let file = contract::delivery_file(root);
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        fs::File::open(&file)
            .and_then(|file| {
                file.take(exact_delivery::BOOTSTRAP_LIMIT as u64 + 1)
                    .read_to_end(&mut data)
            })
            .map_err(|e| format!("{name}: {e}"))?;
        let mut boot =
            contract::delivery_bootstrap(root, &data).map_err(|e| format!("{name}: {e}"))?;
        if drawing::setting(root)?.is_some() {
            let live = match self {
                Self::NextLaunch {} => false,
                Self::Live { slots } if slots.is_empty() => true,
                Self::Live { .. } => {
                    return Err("A live drawing retains its session. Set slots to {}.".into())
                }
            };
            if has_script(map, plan) || root.join("app.ibc").exists() {
                return Err(
                    "Use only the installed Linux drawing worker for signed updates.".into(),
                );
            }
            package::validate(&boot)?;
            let native = if boot.target == "linux" {
                if boot.embedded_bundle_id.is_some() || root.join(NATIVE).exists() {
                    return Err("Start a new Linux drawing release without a prior receipt or linux-native.json.".into());
                }
                None
            } else {
                if package::presenter(&boot)? != api::Provider::DrawingActivities {
                    return Err("Use delivery.json from the installed drawing release.".into());
                }
                let mut data = String::new();
                fs::File::open(root.join(NATIVE))
                    .and_then(|f| f.take(4097).read_to_string(&mut data))
                    .map_err(|e| format!("{NATIVE}: {e}"))?;
                if data.len() > 4096 {
                    return Err("Oversized linux-native.json".into());
                }
                let native: api::delivery::linked::Native =
                    serde_json::from_str(&data).map_err(|e| format!("{NATIVE}: {e}"))?;
                if release.is_some_and(|v| v.version != native.version) {
                    return Err("Build content with the installed Linux version.".into());
                }
                Some(native)
            };
            let identity = release.or_else(|| {
                native.as_ref().map(|n| api::delivery::Release {
                    version: &n.version,
                    build_number: None,
                })
            });
            let (app, _) = ordinary(map, plan, false, identity)?;
            if boot.domain != app.id {
                return Err(
                    format!("Match `domain` of {name} to {}, the id of the app.", app.id).into(),
                );
            }
            let bytes = if let Some(native) = native {
                drawing::check_sources(root, &app, &native)?;
                let (profile, bytes) = api::delivery::linked::build(app.clone(), plan, native)?;
                if profile != boot.target {
                    return Err("Keep the installed native files, roles, activities, page, version and logic. Reinstall for changes beyond literal labels and styles.".into());
                }
                if bytes.len() > exact_delivery::host::BUNDLE_JSON_LIMIT {
                    return Err("Linux drawing update exceeds the package limit.".into());
                }
                Some(bytes)
            } else {
                None
            };
            return Ok((app, Package { boot, bytes, live }));
        }
        let actor = actor::sources(map, plan)?;
        if !actor.is_empty() && matches!(self, Self::Live { .. }) {
            return Err("Use mode nextLaunch in host.linux.updates with `dataActor`.".into());
        }
        if api::documents::read(root, plan)?.is_some() {
            return Err("A Linux app with `host.linux.store` takes no signed updates. Remove `host.linux.store` or `host.linux.updates` from app.json.".into());
        }
        let app_code = stage::check_app_code(root, exact_library_build::Host::Linux, plan)?;
        let used_code = app_code.as_ref().filter(|c| c.used);
        if let Some(code) = used_code {
            if matches!(self, Self::Live { .. }) {
                return Err(
                    "Use mode nextLaunch in host.linux.updates with compiled app code.".into(),
                );
            }
            if root.join("app.ibc").exists()
                || exact_static_web::rust_snapshot::package(root)
                    .map_err(|e| e.detail)?
                    .is_some()
            {
                return Err(
                    "Linux updates do not support app.ibc or rust.module.package beside compiled app code."
                        .into(),
                );
            }
            let manifest = contract::Manifest::read(root)?;
            let meta = api::app_code::AppCode::new(code.sends_http, code.owned.clone())
                .with_services(code.service_names());
            let mut app = if !actor.is_empty() {
                let bytes = actor::compile(map, plan, &actor, None, Some(code), true)?;
                api::app_code::describe_script(root, plan, false, meta, bytes)?
            } else if code.script_sources.is_empty() {
                api::app_code::describe(root, plan, false, meta)?
            } else {
                let direct = stage::direct_surface(
                    exact_library_build::Host::Linux,
                    root,
                    code.uses_direct,
                )?;
                let bytes = compile_script_with_direct(
                    calls::compile_with_direct,
                    map,
                    plan,
                    &code.owned,
                    direct.as_ref(),
                    true,
                )?;
                api::app_code::describe_script(root, plan, false, meta, bytes)?
            };
            finish(map, plan, &mut app)?;
            let digest = exact_library_build::delivery_digest(
                root,
                exact_library_build::Host::Linux,
                plan,
                &manifest.json,
            )?
            .ok_or("Missing compiled app code digest for Linux updates.")?;
            let cap = format!("{}{digest}", exact_delivery::LINUX_APP_CODE);
            if boot.linked_capabilities.is_empty() {
                boot.linked_capabilities.insert(cap);
            } else if boot.linked_capabilities != std::collections::BTreeSet::from([cap]) {
                return Err(
                    "Keep the installed compiled app code, exported types, and network grants in a Linux update."
                        .into(),
                );
            }
            let provider = app.provider(plan);
            if boot.target == "linux" {
                boot.target = provider.protocol();
            }
            package::validate(&boot)?;
            if boot.domain != app.id || boot.target != provider.protocol() {
                return Err(
                    "Match delivery.json to app.id and the installed Linux presenter.".into(),
                );
            }
            let package = Package {
                boot,
                bytes: None,
                live: false,
            };
            package.validate_size()?;
            return Ok((app, package));
        }
        if actor.is_empty() && has_script(map, plan)
            || root.join("app.ibc").exists()
            || exact_static_web::rust_snapshot::package(root)
                .map_err(|e| e.detail)?
                .is_some()
        {
            return Err(
                "Linux updates require a self-contained Contract app without a worker.".into(),
            );
        }
        let app = match &self {
            Self::NextLaunch {} if !actor.is_empty() => {
                let bytes = actor::compile(map, plan, &actor, None, None, true)?;
                let mut app = api::script::prepared(root, plan, false, bytes, None)?;
                finish(map, plan, &mut app)?;
                app
            }
            Self::NextLaunch {} => api::delivery::updated_product(root, plan, release)?,
            Self::Live { slots } => api::delivery::live_product(
                root,
                plan,
                release.unwrap_or(api::delivery::Release {
                    version: env!("CARGO_PKG_VERSION"),
                    build_number: None,
                }),
                &slots
                    .iter()
                    .map(|(name, id)| (name.as_str(), id.as_str()))
                    .collect::<Vec<_>>(),
            )?,
        };
        let bytes = api::encode_update(&app, plan)?;
        let embedded = package::blob(&bytes);
        let provider = app.provider(plan);
        if boot.target == "linux" {
            boot.target = provider.protocol();
        }
        boot.embedded_bundle_id
            .get_or_insert_with(|| encode_hex(embedded.sha256));
        if boot.domain != app.id || package::installed_profile(&boot, embedded)? != provider {
            return Err(format!(
                "Match {name} to {}, the id of the app, and to the installed Linux presenter.",
                app.id
            )
            .into());
        }
        let package = Package {
            boot,
            bytes: Some(bytes),
            live: provider == api::Provider::Live,
        };
        package.validate_size()?;
        Ok((app, package))
    }
}

/// Gives `app` what its manifest declares. An update carries one file, so it has no library of
/// canvases.
fn finish(
    map: &contract::SourceMap,
    plan: &exact_plan::Plan,
    app: &mut api::App,
) -> Result<(), String> {
    if app.surfaces.is_some() {
        return Err(api::surfaces::REFUSAL.into());
    }
    declare(map, plan, false, app)
}

impl Package {
    pub(super) fn live(&self) -> bool {
        self.live
    }

    fn validate_size(&self) -> Result<(), String> {
        if serde_json::to_vec(&self.boot)
            .map_err(|e| e.to_string())?
            .len()
            > exact_delivery::BOOTSTRAP_LIMIT
        {
            return Err("Shorten delivery.json so the resolved bootstrap fits in 32 KiB.".into());
        }
        Ok(())
    }

    pub(super) fn bind(
        &mut self,
        dir: &Path,
        app: &api::App,
        plan: &exact_plan::Plan,
        native: api::delivery::linked::Native,
    ) -> Result<(), String> {
        let (profile, bytes) = api::delivery::linked::build(app.clone(), plan, native.clone())?;
        if self.live != package::live_target(&profile) {
            return Err("The Linux drawing update mode changed during the build.".into());
        }
        self.boot.target = profile;
        let embedded = package::blob(&bytes);
        self.boot.embedded_bundle_id = Some(encode_hex(embedded.sha256));
        package::installed_profile(&self.boot, embedded)?;
        self.validate_size()?;
        self.bytes = Some(bytes);
        fs::write(
            dir.join(NATIVE),
            serde_json::to_vec(&native).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        self.write(dir).map_err(|e| e.to_string())
    }

    pub(super) fn bind_app_code(
        &mut self,
        dir: &Path,
        app: &api::App,
        plan: &exact_plan::Plan,
    ) -> Result<(), String> {
        let bytes = api::encode_update(app, plan)?;
        let embedded = package::blob(&bytes);
        self.boot.embedded_bundle_id = Some(encode_hex(embedded.sha256));
        package::installed_profile(&self.boot, embedded)?;
        self.validate_size()?;
        self.bytes = Some(bytes);
        self.write(dir).map_err(|e| e.to_string())
    }

    pub(super) fn content(&self) -> Option<&[u8]> {
        self.bytes.as_deref()
    }

    pub(super) fn report(&self) -> serde_json::Value {
        let boot = &self.boot;
        json!({"mode":if self.live {"live"}else{"nextLaunch"},"target":self.bytes.as_ref().map(|_|&boot.target),
              "channel":boot.channel,"domain":boot.domain,"root_version":boot.root_version,
              "embedded_bundle_id":boot.embedded_bundle_id,"bytes":self.bytes.as_ref().map(Vec::len),
              "bootstrap":"delivery.json","trust":"installed executable"})
    }

    pub(super) fn write(&self, dir: &Path) -> std::io::Result<()> {
        let bytes = self
            .content()
            .ok_or_else(|| std::io::Error::other("Link the Linux drawing presenter first."))?;
        let stamp = Stamp {
            bootstrap: self.boot.clone(),
            embedded: package::blob(bytes),
        };
        fs::write(dir.join("app.exact"), bytes)?;
        fs::write(dir.join("delivery.json"), serde_json::to_vec(&self.boot)?)?;
        if self.live {
            fs::write(dir.join("evolution.json"), package::EVOLUTION)?;
        }
        fs::OpenOptions::new()
            .append(true)
            .open(dir.join("app"))?
            .write_all(&stamp.encode().map_err(std::io::Error::other)?)
    }
}
