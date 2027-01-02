use contract::SourceMap;
use exact_diag::{Applicability, Diagnostic, Fix, Range};
use exact_js_ts_build::{calls, PublicEnv, Reservations};
use exact_plan::Plan;
use std::{fs, path::Path};

/// Refuse unbound app calls and loose sidecars on collection builds.
pub(super) fn admit_origin(plan: &Plan, map: &SourceMap) -> super::Result<()> {
    let refusal = |reason: String, remedy: &str, range: Option<Range>| {
        let mut finding =
            Diagnostic::new(crate::failure::CHECK_FAILED, format!("{reason} {remedy}"))
                .lost("No Apple app was built.")
                .fix(Fix::command(
                    remedy,
                    Applicability::None,
                    ["exact", "check", "ios"],
                ));
        finding.range = range.or_else(|| super::origin::collection_declaration_range(map));
        finding
    };
    let own = super::app_code::sources(map.compiled_app_root(), exact_library_build::Host::Ios)
        .unwrap_or_default();
    let mut findings = Vec::new();
    let reads_stream =
        map.imports_module_stream() && map.compiled_app_root().join("app.ts").is_file();
    for name in exact_core_plan::app_source_names(plan) {
        if reads_stream || own.iter().any(|s| s == name) {
            continue;
        }
        let range = map.collection_call(name).map(|(file, text, range)| {
            Range::in_text(file.to_string_lossy(), text, range.start, range.end)
        });
        findings.push(refusal(
            format!("No app code answers `{name}`."),
            &format!("For an iOS account collection, export `{name}` from `app.ts` beside `app.contract`. For a local collection, export `{name}` from compiled app code or from an `app.ts` that imports a module stream."),
            range,
        ));
    }
    if map.compiled_app_root().join("app.ibc").is_file() {
        findings.push(refusal(
            "An iOS collection cannot use a loose `app.ibc`.".into(),
            "Remove `app.ibc` or build without an origin collection.",
            None,
        ));
    }
    if findings.is_empty() {
        Ok(())
    } else {
        Err(super::Failure::Findings(findings))
    }
}

/// Hold the grants that the bytecode carries to the rules of `exact:secrets`, because they alone
/// select the store. A precompiled module can be older than the names that `app.json` and the
/// plan reserve now, and `app.ts` can import a file that the check of the Contract does not read.
/// `host` names the platform in a refusal of a presence policy.
pub fn admit_kept(host: &str, bytes: &[u8], reserved: &Reservations) -> Result<(), String> {
    let kept = &exact_js_ibex::secret_grants(bytes).unwrap_or_default();
    return_if!(kept.is_empty() => Ok(()));
    let names = kept
        .iter()
        .filter_map(|line| line.split_whitespace().nth(1));
    reserved
        .admit(kept, (), names.map(|name| (name.to_owned(), ())))
        .map_err(|refusal| refusal.message)?;
    exact_js_ts_build::unapplied_policy(host, kept).map_or(Ok(()), Err)
}

pub fn admit_release_sockets(module: &Path, bytes: &[u8]) -> Result<(), String> {
    let lines = exact_js_ibex::socket_grants(bytes).map_err(|why| format!("{why:?}"))?;
    contract::Manifest::admit_release_sockets(module, lines)
}

pub fn admit_account_actor(bytes: &[u8]) -> Result<(), String> {
    reject_if!(super::app_secrets(Some(bytes)) =>
        "An account dataActor cannot load `exact:secrets`. The account keeps the login and adds it to requests at the issuer origin. Remove the import.");
    if super::app_upload(Some(bytes)) || super::app_download(Some(bytes)) {
        return Err("An account dataActor cannot transfer files. Remove exactBodyFrom and exactBodyTo and use an in-memory body.".into());
    }
    Ok(())
}

/// Select one byte stream for both the delivery manifest and the installed carrier.
pub fn resolve(
    dir: &Path,
    plan: &Plan,
    map: &SourceMap,
    development: bool,
    resident: bool,
) -> Result<Option<Vec<u8>>, String> {
    resolve_for_host(dir, plan, map, development, resident, false, "ios")
}

/// The calls left for app.ts or its bytecode after compiled app code has answered its own.
pub(super) fn remaining_sources(plan: &Plan, own: &[String]) -> Vec<String> {
    let mut sources = exact_core_plan::app_sources(plan);
    sources.retain(|source| !own.contains(source));
    sources
}

pub(super) fn resolve_for_host(
    dir: &Path,
    plan: &Plan,
    map: &SourceMap,
    development: bool,
    resident: bool,
    host_answers: bool,
    target: &str,
) -> Result<Option<Vec<u8>>, String> {
    let store = exact_js_ts_build::secret_store(target, map.collection_source().is_some());
    let sidecar = dir.join("app.ibc");
    let own = if resident {
        Vec::new()
    } else {
        super::app_code::sources(dir, exact_library_build::Host::for_target(Some(target)))?
    };
    let sources = remaining_sources(plan, &own);
    let authored = !resident && dir.join("app.ts").is_file();
    let manifest = map.admitted_manifest().map(|(m, _)| m);
    let actor = manifest.map_or_else(Vec::new, |m| m.data_actor());
    // The account door keeps its own secrets. `exact:secrets` keeps the other names.
    let reserved = || -> Result<_, String> {
        let auth = manifest.map(|m| m.auth()).transpose()?.flatten();
        Ok(Reservations {
            auth: auth.map(|auth| auth.secret),
            headers: exact_core_plan::secret_header_names(plan),
        })
    };
    if authored && !sources.is_empty() {
        let mut declarations = map
            .publication_declarations_excluding(plan, true, false, &own)?
            .ok_or("missing TypeScript declarations for app.ts")?;
        map.declare_stream_reads(plan, &mut declarations.text, true);
        let expected =
            remaining_sources(declarations.widget_sources.as_ref().unwrap_or(plan), &own);
        let env = PublicEnv::for_app(map.app_settings()?, map.api_bases().keys().cloned());
        let env = if matches!(target, "ios" | "android") {
            env.with_system_locale()
        } else {
            env
        };
        let reserved = reserved()?;
        let direct_surface =
            if super::app_code::file(dir, exact_library_build::Host::for_target(Some(target)))
                .is_some()
            {
                let inspected = super::app_code::direct::inspect(
                    dir,
                    exact_library_build::Host::for_target(Some(target)),
                )?;
                Some(exact_js_ts_build::direct::DirectSurface {
                    tables: inspected.tables,
                    functions: inspected.functions,
                })
            } else {
                None
            };
        let bytes = calls::compile_app_with_direct(
            dir,
            &declarations.text,
            &expected,
            !development,
            &env,
            &actor,
            &reserved,
            direct_surface.as_ref(),
        )?;
        admit_kept(store, &bytes, &reserved).map_err(|why| format!("app.ts: {why}"))?;
        if target == "ios" && map.collection_source().is_some() && map.imports_module_stream() {
            let code = Some(bytes.as_slice());
            for (used, feature) in [
                (super::app_secrets(code), "exact:secrets"),
                (super::app_http(code), "net.fetch"),
                (super::app_direct(code), "exact:app"),
            ] {
                reject_if!(used => "An iOS device collection cannot use {feature} in app.ts. Remove {feature} or build without the collection.");
            }
            let delivery = contract::delivery_file(dir);
            reject_if!(delivery.is_file() =>
                "An iOS device collection reads app.ts from its bundle. Remove {} or build without the collection.",
                delivery.display());
        }
        if target == "ios" && !development && !actor.is_empty() {
            admit_release_sockets(&dir.join("app.ts"), &bytes)?;
        }
        if map.collection_source().is_some() && !actor.is_empty() {
            admit_account_actor(&bytes)?;
        }
        return Ok(Some(bytes));
    }
    if !authored && (!sources.is_empty() || own.is_empty()) && sidecar.is_file() {
        let bytes = if host_answers {
            super::EmbeddedSwift::read_bytecode(&sidecar, plan)?
        } else {
            fs::read(&sidecar).map_err(|e| format!("read {}: {e}", sidecar.display()))?
        };
        admit_kept(store, &bytes, &reserved()?)
            .map_err(|why| format!("app.ibc keeps a secret this app cannot give it. {why}"))?;
        return Ok(Some(bytes));
    }
    if !host_answers && !sources.is_empty() && !(development && resident) {
        let flavor = if development {
            "standalone development"
        } else {
            "release"
        };
        return Err(format!("iOS {flavor} cannot answer app-source calls from {}. Supply app.ts or precompiled app.ibc beside app.contract.", sources.join(", ")));
    }
    Ok(None)
}

#[cfg(test)]
#[path = "app_bytecode_tests.rs"]
mod tests;
