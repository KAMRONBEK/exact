//! The widgets a Mac app can offer on the desktop (LLP 1126.001 WP16).
use super::{Entries, IntentTarget, INTENTS, NAME};
use exact_plan::Plan;
use serde_json::Value;
use std::{fs, path::Path};

#[path = "../../../../src/widget_grants.rs"]
mod widget_grants;

#[derive(Debug)]
pub struct MacWidgets {
    entries: Entries,
    kinds: Vec<contract::EntityKind>,
    refreshes: Option<Refreshes>,
    library_refreshes: Vec<String>,
    library_http: bool,
    requires_secrets: bool,
    app_swift: String,
}

#[derive(Debug)]
struct Refreshes {
    kinds: Vec<String>,
    code: Vec<u8>,
}

/// Compile only the entries the Mac can display, before linking either executable.
pub fn select(app_dir: &Path, plan: &Plan) -> Result<Option<MacWidgets>, String> {
    select_mapped(app_dir, plan, None)
}

pub(crate) fn select_mapped(
    app_dir: &Path,
    plan: &Plan,
    map: Option<&contract::SourceMap>,
) -> Result<Option<MacWidgets>, String> {
    let mut manifest = match map.and_then(|m| m.admitted_manifest()) {
        Some((manifest, _)) => manifest.clone(),
        None => contract::Manifest::read(app_dir)?,
    };
    let Some(Value::Array(widgets)) = manifest.json.get_mut("widgets") else {
        return Ok(None);
    };
    widgets.retain_mut(|widget| {
        // Manifest::read has already checked the object and each WidgetKit family.
        widget.as_object_mut().unwrap().remove("watchFamilies");
        let families = widget["families"].as_array_mut().unwrap();
        families.retain(|f| f.as_str().unwrap().starts_with("system"));
        !families.is_empty()
    });
    if widgets.is_empty() {
        return Ok(None);
    }
    if contract::delivery_file(app_dir).is_file() {
        return Err(
            "Mac widget plans ship in the app extension. Remove delivery.json or the Mac widgets."
                .into(),
        );
    }
    let object = manifest.json.as_object_mut().unwrap();
    object.remove("live_activities");
    object.remove("watch");
    let widgets = manifest.widgets()?;
    let entries = super::entries(app_dir, &manifest).map_err(|e| e.to_string())?;
    let (saved, offered) =
        super::saved_values(&entries, &manifest, plan).map_err(|e| e.to_string())?;
    let library_refreshes =
        super::library_refreshes(app_dir, &entries, crate::build::app_code::Host::Macos)
            .map_err(|e| e.to_string())?;
    let library_http =
        !library_refreshes.is_empty() && crate::build::app_code::sends(&manifest.json);
    if !library_refreshes.is_empty() {
        exact_library_build::grants(&manifest.json)?;
    }
    let mut standalone = Vec::new();
    for widget in &widgets {
        if library_refreshes.iter().any(|kind| kind == &widget.kind) {
            if widget.requires_secrets {
                return Err(format!(
                    "Widget {} runs compiled app code. Remove requiresSecrets.",
                    widget.kind
                ));
            }
            continue;
        }
        if !saved.iter().any(|row| row.kind == widget.kind) {
            standalone.push(widget);
        } else if widget.requires_secrets {
            return Err(format!(
                "Widget {} reads a saved app value. Remove requiresSecrets. Only a standalone \
                 app.ts refresh can request keychain access.",
                widget.kind
            ));
        }
    }
    // Every standalone app.ts kind runs the same module with the same grants.
    let requires_secrets = standalone.iter().any(|w| w.requires_secrets);
    if requires_secrets && standalone.iter().any(|w| !w.requires_secrets) {
        return Err(
            "All standalone Mac widgets share app.ts. Set requiresSecrets on every \
            standalone widget or remove it and the grants from app.ts."
                .into(),
        );
    }
    let app_swift = if saved.is_empty() && offered.is_empty() {
        String::new()
    } else {
        super::values_swift(&widgets, saved, offered)
    };
    let refreshes = if standalone.is_empty() {
        None
    } else {
        let names = standalone
            .iter()
            .map(|w| {
                format!(
                    "{} (`{}(now: number): {{ date: number, props: {} }}[]`)",
                    w.kind, w.refresh, w.props
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        let code = compile_refreshes(app_dir, &entries, plan, &manifest, map, requires_secrets)
            .map_err(|why| {
                let limits = if requires_secrets {
                    ""
                } else {
                    " without grants, network access or secrets"
                };
                format!(
                    "Mac widget refresh {names}: {why} Export the refresh from app.ts{limits}. \
             Use Unix milliseconds for both times. \
             Alternatively, set `refresh` to the name of a root app value."
                )
            })?;
        for widget in &standalone {
            check_refresh(&entries[&widget.kind].plan, &code, requires_secrets).map_err(|why| {
                let failure = if requires_secrets {
                    "has an invalid signature"
                } else {
                    "failed at Unix time zero"
                };
                format!(
                    "Mac widget {}: `{}` in app.ts {failure}. \
                     Return the declared list of dated {} values. {why}",
                    widget.kind, widget.refresh, widget.props
                )
            })?;
        }
        Some(Refreshes {
            kinds: standalone
                .into_iter()
                .map(|widget| widget.kind.clone())
                .collect(),
            code,
        })
    };
    Ok(Some(MacWidgets {
        entries,
        kinds: manifest.entity_kinds(&widgets)?,
        refreshes,
        library_refreshes,
        library_http,
        requires_secrets,
        app_swift,
    }))
}

pub fn public_env(
    map: Option<&contract::SourceMap>,
) -> Result<exact_js_ts_build::PublicEnv, String> {
    Ok(match map {
        Some(map) => exact_js_ts_build::PublicEnv::for_app(
            map.app_settings()?,
            map.api_bases().keys().cloned(),
        ),
        None => Default::default(),
    })
}

fn compile_refreshes(
    dir: &Path,
    entries: &Entries,
    app: &Plan,
    manifest: &contract::Manifest,
    map: Option<&contract::SourceMap>,
    authenticated: bool,
) -> Result<Vec<u8>, String> {
    use exact_js_ts_build::{
        build_app, calls, check_app_grants, compile_to_ibc, BuildMode, BuildRequest,
    };
    let text =
        fs::read_to_string(dir.join("app.ts")).map_err(|e| format!("Cannot read app.ts: {e}."))?;
    let grants = check_app_grants(&text)
        .map_err(|e| e.message)?
        .map(|g| g.lines)
        .unwrap_or_default();
    let sources = contract::snapshot::source_plan(entries, app)?;
    let mut native = crate::build::app_code::sources(dir, exact_library_build::Host::Macos)?;
    if let Some(store) = manifest
        .host("macos")
        .get("storeSources")
        .and_then(Value::as_array)
    {
        native.extend(store.iter().filter_map(Value::as_str).map(str::to_owned));
    }
    let declarations = contract::typescript_exporting(&sources, None, &native)?;
    let mut expected = exact_core_plan::app_sources(&sources);
    expected.retain(|name| !native.contains(name));
    let env = public_env(map)?.with_system_locale();
    if authenticated {
        if !manifest.data_actor().is_empty() {
            return Err("Remove dataActor to run a stateless widget refresh.".into());
        }
        widget_grants::check(&grants)?;
        let reserved = calls::Reservations {
            auth: manifest.auth()?.map(|auth| auth.secret),
            headers: exact_core_plan::secret_header_names(app),
        };
        let bytes = calls::compile_app_with_direct(
            dir,
            &declarations,
            &expected,
            true,
            &env,
            &[],
            &reserved,
            None,
        )?;
        // The compiler drops unused capabilities and names reserved by the app.
        widget_grants::check_module(&bytes)?;
        return Ok(bytes);
    }
    if !grants.trim().is_empty() {
        return Err("Remove the grants from app.ts.".into());
    }
    let bundle = build_app(
        &BuildRequest {
            app_dir: dir,
            entry_file: "app.ts",
            contract_dts: &declarations,
            expected_sources: &expected,
            dep_root: None,
            grants: Default::default(),
            mode: BuildMode::Release,
        },
        &env,
    )?;
    if bundle.needs_host_capabilities() {
        return Err("Remove host capabilities and exact: imports from app.ts.".into());
    }
    Ok(compile_to_ibc(&bundle)?)
}

fn check_refresh(plan: &Plan, code: &[u8], requires_secrets: bool) -> Result<(), String> {
    use exact_js_ibex::{signatures_from_plan, IbexRuntime};
    let source = plan.source(
        plan.snapshot_refresh
            .expect("a compiled widget has a refresh"),
    );
    let signatures = signatures_from_plan(plan).map_err(|e| e.to_string())?;
    let name = plan.str(source.name);
    if !signatures.contains_key(name) {
        return Err("Choose a refresh name outside the reserved `exact` prefix.".into());
    }
    // A build has neither the user's keychain nor permission to send a request.
    if requires_secrets {
        return Ok(());
    }
    let config = exact_js_api::EngineConfig {
        memory_limit_bytes: 8 << 20,
        runaway_timeout_ms: 500,
        grant_limit: Some(Default::default()),
        ..Default::default()
    };
    let mut runtime = IbexRuntime::from_bytecode("widget.ibc", code.to_vec(), signatures, config)
        .map_err(|e| e.to_string())?;
    let value = runtime
        .call(name, &[exact_plan::Value::Number(0.0)])
        .map_err(|e| e.to_string())?;
    if !value.conforms(plan, source.ty) {
        return Err("The returned value does not match the refresh signature.".into());
    }
    Ok(())
}

impl MacWidgets {
    /// The app and extension typecheck the same exports of app.ts.
    pub fn source_plan(&self, plan: &Plan) -> Result<Plan, String> {
        contract::snapshot::source_plan(&self.entries, plan)
    }

    pub fn has_refresh(&self) -> bool {
        self.refreshes.is_some()
    }

    pub fn has_library_refresh(&self) -> bool {
        !self.library_refreshes.is_empty()
    }

    pub fn library_refresh_kinds(&self) -> &[String] {
        &self.library_refreshes
    }

    pub fn library_http(&self) -> bool {
        self.library_http
    }

    pub fn requires_secrets(&self) -> bool {
        self.requires_secrets
    }

    pub fn saves_values(&self) -> bool {
        !self.app_swift.is_empty()
    }

    /// The app's table of values and choice rows to save.
    pub fn app_swift(&self) -> &str {
        &self.app_swift
    }

    /// Package the plans and return the Swift driver arguments and whether to extract App Intents.
    pub fn module(
        &self,
        work: &Path,
        resources: &Path,
        sdk: &str,
        triple: &str,
    ) -> Result<(Vec<String>, bool), String> {
        super::write_plans(resources, &self.entries).map_err(|e| e.to_string())?;
        if let Some(refreshes) = &self.refreshes {
            fs::write(resources.join("widget.ibc"), &refreshes.code).map_err(|e| e.to_string())?;
            super::write_refreshes(resources, &self.entries, &refreshes.kinds)
                .map_err(|e| e.to_string())?;
        }
        if !self.library_refreshes.is_empty() {
            super::write_refreshes(resources, &self.entries, &self.library_refreshes)
                .map_err(|e| e.to_string())?;
        }
        let refresh_link = match (self.refreshes.is_some(), !self.library_refreshes.is_empty()) {
            (true, true) => super::RefreshLink::Mixed {
                http: self.library_http,
            },
            (false, true) => super::RefreshLink::Library {
                http: self.library_http,
            },
            (_, false) => super::RefreshLink::External,
        };
        let (mut args, choices) = super::module(
            work,
            &self.entries,
            &self.kinds,
            "macosx",
            sdk,
            triple,
            false,
            refresh_link,
        )
        .map_err(|e| e.to_string())?;
        if choices {
            fs::write(work.join("protocols.json"), INTENTS).map_err(|e| e.to_string())?;
            super::collect_values(work, &mut args, "widget", "protocols.json");
        }
        Ok((args, choices))
    }
}

/// Write the Edit Widget metadata after linking a configurable widget extension.
pub fn extract(
    work: &Path,
    resources: &Path,
    sdk: &str,
    triple: &str,
    minimum_os: &str,
) -> Result<(), String> {
    IntentTarget {
        out: work,
        sdk,
        platform: "macOS",
        minimum_os,
        triple,
        bundle: resources,
        executable: None,
    }
    .write(NAME, "widget", &[work.join("Declared.swift")])
    .map_err(|e| e.to_string())
}

#[cfg(test)]
#[path = "mac_tests.rs"]
mod tests;
