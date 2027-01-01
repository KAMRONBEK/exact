//! `variants` in `app.json`: the app under another identity, installed beside the released one.

use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

/// The variant that this process builds. The command line sets it before the first thread starts,
/// and the tools of a build inherit it.
pub const VARIANT: &str = "EXACT_VARIANT";

/// Schemes that many apps serve by design. The others are the app's own.
const SHARED_SCHEMES: [&str; 28] = [
    "bitcoin",
    "file",
    "ftp",
    "ftps",
    "geo",
    "http",
    "https",
    "im",
    "irc",
    "ircs",
    "magnet",
    "mailto",
    "matrix",
    "mms",
    "news",
    "nntp",
    "openpgp4fpr",
    "sftp",
    "sip",
    "sips",
    "sms",
    "smsto",
    "ssh",
    "tel",
    "urn",
    "webcal",
    "wtai",
    "xmpp",
];

/// Members that can spell an id of the app. The id in them follows the variant.
const NAMES_THE_APP: [&str; 6] = [
    "/auth/callback",
    "/host/ios/appGroups",
    "/host/ios/keychainGroups",
    "/host/ios/urlSchemes",
    "/host/macos/appGroups",
    "/host/macos/urlSchemes",
];

/// The name in [`VARIANT`], if any.
pub fn variant() -> Option<String> {
    std::env::var(VARIANT).ok().filter(|name| !name.is_empty())
}

/// Where the app declares its signed updates: `delivery.json`, or `delivery.<variant>.json`.
pub fn delivery_file(app: &Path) -> PathBuf {
    app.join(match variant() {
        Some(variant) => format!("delivery.{variant}.json"),
        None => "delivery.json".to_owned(),
    })
}

/// Gives `json`, a parsed `app.json`, the identity of the chosen variant.
pub fn apply_variant(json: &mut Value) -> Result<(), String> {
    apply(json, variant().as_deref())
}

/// Gives `json` the identity of the variant `name`, and takes `variants` out of it.
pub fn apply(json: &mut Value, name: Option<&str>) -> Result<(), String> {
    let variants = json
        .as_object_mut()
        .and_then(|m| m.remove("variants"))
        .unwrap_or_default();
    let Some(name) = name else { return Ok(()) };
    let variant = selected(&variants, name)?;
    let suffix = variant["idSuffix"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("Set variants.{name}.idSuffix in app.json."))?;
    let id = |json: &Value, at: &str| json.pointer(at)?.as_str().map(str::to_owned);
    let mut ids: Vec<_> = ["/app/id", "/host/ios/bundleId"]
        .into_iter()
        .filter_map(|at| id(json, at))
        .collect();
    // An id can start with the other one.
    ids.sort_by_key(|id| std::cmp::Reverse(id.len()));
    for at in NAMES_THE_APP {
        if let Some(value) = json.pointer_mut(at) {
            follow(value, &ids, suffix);
        }
    }
    let plain = |s: &str| s.trim_end_matches(':').to_ascii_lowercase();
    let mut schemes: std::collections::BTreeSet<_> =
        ["/host/ios/urlSchemes", "/host/macos/urlSchemes"]
            .into_iter()
            .filter_map(|at| json.pointer(at)?.as_array())
            .flatten()
            .filter_map(|v| v.as_str().map(plain))
            .collect();
    if let Some(handlers) = json
        .get_mut("protocol_handlers")
        .and_then(Value::as_array_mut)
    {
        let originals = handlers.iter().filter_map(|h| h["protocol"].as_str());
        schemes.extend(originals.map(plain));
        for handler in handlers {
            let Some(original) = handler["protocol"].as_str().map(plain) else {
                continue;
            };
            if original.starts_with("web+") || SHARED_SCHEMES.contains(&original.as_str()) {
                continue;
            }
            // Only an actual id substitution counts. A literal ending in the suffix is still the original.
            follow(handler, &ids, suffix);
            let Value::String(scheme) = &mut handler["protocol"] else {
                continue;
            };
            if plain(scheme) == original {
                *scheme = format!("{}{suffix}", scheme.trim_end_matches(':'));
            }
            if !schemes.insert(plain(scheme)) {
                return Err(format!(
                    "The scheme {scheme} is already declared. Change variants.{name}.idSuffix or the scheme."
                ));
            }
        }
    }
    json["id"] = format!("{}?variant={name}", web_path(json)).into();
    for at in ["/app/id", "/host/ios/bundleId"] {
        if let Some(Value::String(id)) = json.pointer_mut(at) {
            id.push_str(suffix);
        }
    }
    if let Some(Value::String(id)) = json.pointer_mut("/host/android/applicationId") {
        id.push_str(&suffix.replace('-', "_"));
    }
    if let Some(name) = variant.get("name") {
        for at in ["/app/name", "/name", "/short_name"] {
            if let Some(shown) = json.pointer_mut(at) {
                *shown = name.clone();
            }
        }
    }
    if let Some(icons) = variant.get("icons") {
        json["icons"] = icons.clone();
        for at in ["/color_scheme_dark", "/host/ios"] {
            if let Some(Value::Object(members)) = json.pointer_mut(at) {
                members.remove("icons");
                members.remove("icon");
            }
        }
    }
    if let Some(icon) = variant.pointer("/host/ios/icon") {
        json["host"]["ios"]["icon"] = icon.clone();
    }
    let settings = json.pointer_mut("/env").and_then(Value::as_array_mut);
    for entry in settings.into_iter().flatten() {
        let name = entry.as_str().or(entry["name"].as_str());
        let Some(value) = name.and_then(|name| variant["env"].get(name)) else {
            continue;
        };
        if let Value::String(name) = entry {
            *entry = Value::Object(Map::from_iter([("name".into(), name.as_str().into())]));
        }
        entry["value"] = value.clone();
    }
    Ok(())
}

/// The path of the web manifest's `id`. Without one, a browser takes the start URL
/// (<https://www.w3.org/TR/appmanifest/#id-member>).
fn web_path(json: &Value) -> String {
    let id = ["id", "start_url"]
        .into_iter()
        .filter_map(|key| json.get(key)?.as_str())
        .find(|id| !id.is_empty())
        .unwrap_or("/");
    let path = id.split(['?', '#']).next().unwrap_or_default();
    let path = match path.split_once("//") {
        Some((scheme, rest)) if scheme.is_empty() || scheme.ends_with(':') => {
            rest.split_once('/').map_or("", |(_, path)| path)
        }
        _ => path.trim_start_matches('/'),
    };
    format!("/{path}")
}

/// Command startup and every rebuild must agree even if the declaration disappears.
pub fn selected<'a>(variants: &'a Value, name: &str) -> Result<&'a Value, String> {
    variants.get(name).ok_or_else(|| {
        let mut message = format!("app.json declares no variant `{name}`");
        let names: Vec<_> = variants
            .as_object()
            .into_iter()
            .flat_map(Map::keys)
            .map(|n| format!("`{n}`"))
            .collect();
        if !names.is_empty() {
            message.push_str(&format!(
                ". Choose {} or declare it in `variants`.",
                names.join(", ")
            ));
        }
        message
    })
}

/// Puts `suffix` after each of `ids` in the strings of `value`, where it stands as a whole.
fn follow(value: &mut Value, ids: &[String], suffix: &str) {
    match value {
        Value::String(text) => {
            let part = |c: char| c.is_ascii_alphanumeric() || c == '-';
            let found = ids.iter().find_map(|id| {
                text.match_indices(id.as_str())
                    .map(|(at, id)| (at, at + id.len()))
                    .find(|&(at, end)| {
                        !text[..at].ends_with(part) && !text[end..].starts_with(part)
                    })
            });
            if let Some((_, end)) = found {
                text.insert_str(end, suffix);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|v| follow(v, ids, suffix)),
        Value::Object(members) => members.values_mut().for_each(|v| follow(v, ids, suffix)),
        _ => {}
    }
}
