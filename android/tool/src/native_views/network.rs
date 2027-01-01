//! Offline builds and plain HTTP (LLP 1133.036 D5). Android refuses plain HTTP to every host that
//! the network security configuration does not name, and a configuration cannot name a range of
//! addresses. `app.ts` sends such a request under one name that no server can have, through the
//! host's relay, to the address that the worker checked. Compiled code sends with the system's
//! client, so the configuration names each address in its grants. A grant for the whole local
//! network opens plain HTTP for the app, and `services/http` still refuses it elsewhere.

use super::{write, Result};
use exact_grants::PlainHttp;
use std::collections::HashMap;
use std::path::Path;

/// The name in `AppHttp.kt`. `.invalid` never resolves (RFC 6761 §6.4).
const NAME: &str = "plain-http.exact.invalid";
const LOOPBACK: &str = "127.0.0.1";
const RESOURCE: &str = "@xml/exact_network";
pub(super) const FILE: &str = "res/xml/exact_network.xml";

#[cfg(test)]
pub(super) fn check_offline(plan: &exact_plan::Plan, module: Option<&[u8]>) -> Result<()> {
    check_offline_with_app_code(plan, module, false, false)
}

pub(super) fn check_offline_with_app_code(
    plan: &exact_plan::Plan,
    module: Option<&[u8]>,
    has_app_code: bool,
    app_code_sends: bool,
) -> Result<()> {
    let refuse = |feature: &str| Err(format!("Remove {feature} or omit --offline."));
    if !plan.fetches.is_empty() {
        return refuse("remote data fetches");
    }
    if crate::world_table::downloads_models(plan)? {
        return refuse("loadModel downloads");
    }
    if app_code_sends {
        return refuse("app.rs network requests");
    }
    if module.is_none() && !has_app_code && exact_core_plan::has_app_sources(plan) {
        return Err("Supply app.ibc to check network grants or omit --offline.".into());
    }
    if let Some(bytes) = module {
        if !exact_js_ibex::fetch_grants(bytes)
            .map_err(|e| e.to_string())?
            .is_empty()
        {
            return refuse("app.ts network requests");
        }
        if !exact_js_ibex::socket_grants(bytes)
            .map_err(|e| e.to_string())?
            .is_empty()
        {
            return refuse("the WebSockets of app.ts");
        }
    }
    if super::push::used(plan) {
        return refuse("push notifications");
    }
    if super::maps::used(plan) {
        return refuse("network maps");
    }
    if plan.account_call().is_some() {
        return refuse("account calls");
    }
    if exact_core_plan::any_command(plan, |name, _| name == "navigate") {
        return refuse("iframe navigate calls");
    }
    if contract::needs_network_source(plan) {
        return Err("Use a bundled image, media file or frame with a known local source, or omit --offline.".into());
    }
    Ok(())
}

// Check contributions before assembly folds a module's request into the host's declaration.
pub(super) fn omit_permissions(
    base: &mut String,
    contributions: &[super::BundleContribution],
) -> Result<()> {
    const NETWORK: [&str; 2] = [
        "android.permission.INTERNET",
        "android.permission.ACCESS_NETWORK_STATE",
    ];
    for item in contributions {
        if let super::BundleContribution::AndroidPermission { name } = item {
            if NETWORK.contains(&name.as_str()) {
                return Err(format!(
                    "Remove the module request for {name} or omit --offline."
                ));
            }
        }
    }
    let xml = roxmltree::Document::parse(base).map_err(|e| e.to_string())?;
    let android = "http://schemas.android.com/apk/res/android";
    let declarations: Vec<_> = xml
        .root_element()
        .children()
        .filter(|node| node.has_tag_name("uses-permission"))
        .filter(|node| {
            node.attribute((android, "name"))
                .is_some_and(|name| NETWORK.contains(&name))
        })
        .map(|node| node.range())
        .collect();
    for range in declarations.into_iter().rev() {
        base.replace_range(range, "");
    }
    Ok(())
}

/// MediaPlayer reads a reordered HLS master once from IPv4 loopback (LLP 1042).
pub(crate) fn with_video(mut http: PlainHttp, start: bool) -> PlainHttp {
    if let PlainHttp::Hosts(hosts) = &mut http {
        if start {
            hosts.insert(LOOPBACK.into());
        }
    }
    http
}

/// The configuration that an app needs, or none if all of its plain HTTP stays closed.
pub(super) fn config(relay: bool, app_code: &PlainHttp) -> Option<String> {
    let opened = match app_code {
        PlainHttp::LocalNetwork => "<base-config cleartextTrafficPermitted=\"true\"/>".to_owned(),
        PlainHttp::Hosts(hosts) if relay || !hosts.is_empty() => {
            let relay =
                relay.then(|| format!("<domain includeSubdomains=\"true\">{NAME}</domain>"));
            let hosts = hosts.iter().map(|host| format!("<domain>{host}</domain>"));
            let domains: String = relay.into_iter().chain(hosts).collect();
            format!("<domain-config cleartextTrafficPermitted=\"true\">{domains}</domain-config>")
        }
        PlainHttp::Hosts(_) => return None,
    };
    Some(format!(
        "<network-security-config>{opened}</network-security-config>"
    ))
}

/// Put the configuration beside the app's other small resources and name it in `manifest`.
pub(super) fn stage(resources: &Path, manifest: &str, config: &str) -> Result<String> {
    let folder = resources.join("xml");
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    write(&folder, "exact_network.xml", config)?;
    let application = format!("<application android:networkSecurityConfig=\"{RESOURCE}\"");
    Ok(manifest.replacen("<application", &application, 1))
}

/// Whether the app's bytecode may send plain HTTP.
pub(super) fn sends(module: Option<&[u8]>) -> Result<bool> {
    let sends = module.map(exact_js_ibex::grants_plain_http).transpose();
    Ok(sends.map_err(|e| e.to_string())? == Some(true))
}

#[cfg(test)]
pub(crate) fn verify(
    tree: &str,
    entries: &HashMap<&str, &[u8]>,
    module: Option<&[u8]>,
    allow_cleartext: bool,
    read: impl FnOnce(&str) -> Result<String>,
) -> Result<()> {
    verify_with_app_code(
        tree,
        entries,
        module,
        &PlainHttp::NONE,
        allow_cleartext,
        read,
    )
}

/// An APK has the configuration exactly when it needs plain HTTP, and it opens what
/// [`config`] says. An APK that permits all plain HTTP for local development has none,
/// because Android would obey only the configuration. `read` returns the text of a compiled XML
/// file.
pub(crate) fn verify_with_app_code(
    tree: &str,
    entries: &HashMap<&str, &[u8]>,
    module: Option<&[u8]>,
    app_code: &PlainHttp,
    allow_cleartext: bool,
    read: impl FnOnce(&str) -> Result<String>,
) -> Result<()> {
    let config = match allow_cleartext {
        true => None,
        false => config(sends(module)?, app_code),
    };
    let needed = config.is_some();
    let key = "networkSecurityConfig(0x01010527)";
    let named = crate::verify::attribute(tree, "      E: application ", key);
    let named = named.is_some_and(|values| !values.is_empty());
    if (named, entries.contains_key(FILE)) != (needed, needed) {
        return Err(if needed {
            format!("the app needs plain HTTP and the APK lacks {FILE}. Rebuild the APK.")
        } else {
            "the APK has a network security configuration that the app does not need. Rebuild the APK.".into()
        });
    }
    if let Some(config) = config {
        let text = read(FILE)?;
        let parts = text.lines().map(str::trim_start).filter_map(|line| {
            let tag = line
                .strip_prefix("E: ")
                .and_then(|tag| tag.split(' ').next());
            tag.or_else(|| line.strip_prefix("T: '")?.strip_suffix('\''))
        });
        let ours = roxmltree::Document::parse(&config).map_err(|e| e.to_string())?;
        let ours = ours.root_element().descendants();
        let ours = ours.map(|node| {
            node.text()
                .filter(|_| node.is_text())
                .unwrap_or(node.tag_name().name())
        });
        if !parts.eq(ours) {
            return Err(format!(
                "{FILE} in the APK is not the one that Exact writes:\n{text}"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
pub(super) mod tests;
