//! The app.ts whose `dataActor` keeps a client for its window (LLP 1192 D1).
use super::*;
use exact_js_ts_build::{unapplied_policy, Reservations};

/// Refuses `dataActor` beside `what`, whose window has no place for the kept client.
pub(super) fn refusal(what: &str) -> String {
    format!("A Linux app cannot use {what} with `dataActor` yet. Remove one of the two. `dataActor` is in app.json.")
}

/// Refuses `dataActor` beside `what`, whose window runs no app.ts at all.
pub(super) fn without_script(what: &str) -> String {
    format!("A Linux app cannot use {what} with `dataActor`, because its window runs no app.ts. Remove one of the two. `dataActor` is in app.json.")
}

/// The sources that share the client, after the refusal of an app whose window cannot keep it.
pub(super) fn sources(
    map: &contract::SourceMap,
    plan: &exact_plan::Plan,
) -> Result<Vec<String>, String> {
    let root = map.compiled_app_root();
    let manifest = contract::Manifest::read(root)?;
    let mut sources = manifest.data_actor();
    sources.retain(|name| !map.omitted_exports().contains(name));
    if sources.is_empty() {
        return Ok(sources);
    }
    if drawing::setting(root)?.is_some() {
        return Err(without_script("`host.linux.drawing`"));
    }
    if api::services::sends(plan) {
        return Err(without_script("live activities"));
    }
    if manifest.json.pointer("/rust/module").is_some() {
        return Err(refusal("`rust.module`"));
    }
    if !root.join("app.ts").is_file() {
        return Err("`dataActor` in app.json shares the state of app.ts. Add app.ts, or remove `dataActor`.".into());
    }
    Ok(sources)
}

pub(super) fn compile(
    map: &contract::SourceMap,
    plan: &exact_plan::Plan,
    actor: &[String],
    store: Option<&api::documents::Binding>,
    code: Option<&exact_library_build::DesktopAppCode>,
    release: bool,
) -> Result<Vec<u8>, String> {
    let stored = store.map_or(&[][..], |store| &store.sources);
    if let Some(name) = actor.iter().find(|name| stored.contains(name)) {
        return Err(format!(
            "`dataActor` in app.json names `{name}`, which the document store answers. Remove `{name}` from `dataActor`."
        ));
    }
    let owned = code.map_or(&[][..], |code| &code.owned);
    let native = &[stored, owned].concat();
    if let Some((name, code)) = code.and_then(|code| {
        let name = actor.iter().find(|name| owned.contains(name))?;
        Some((name, code))
    }) {
        return Err(format!(
            "`dataActor` in app.json names `{name}`, which {} answers. Remove `{name}` from `dataActor`, or move it to app.ts.",
            code.file_name()
        ));
    }
    let direct = match code {
        Some(code) => stage::direct_surface(
            exact_library_build::Host::Linux,
            map.compiled_app_root(),
            code.uses_direct,
        )?,
        None => None,
    };
    let reserved = Reservations {
        auth: None,
        headers: exact_core_plan::secret_header_names(plan),
    };
    // These name the sources that may answer with an iterator.
    let declarations = map
        .publication_declarations_excluding(plan, true, false, native)?
        .ok_or("missing TypeScript declarations for app.ts")?;
    let env = PublicEnv::for_app(map.app_settings()?, map.api_bases().keys().cloned())
        .with_omitted_exports(map.omitted_exports());
    let bytes = calls::compile_app_with_direct(
        map.compiled_app_root(),
        &declarations.text,
        &calls::partition(exact_core_plan::app_sources(plan), native)?,
        release,
        &env,
        actor,
        &reserved,
        direct.as_ref(),
    )?;
    let kept = api::script::secret_grants(&bytes).map_err(|e| format!("app.ts: {e:?}"))?;
    match unapplied_policy("linux", &kept) {
        Some(why) => Err(format!("app.ts: {why}")),
        None => Ok(bytes),
    }
}
