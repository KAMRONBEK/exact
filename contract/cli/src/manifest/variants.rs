//! What a build of a variant keeps apart, and the rules of `variants` in `app.json`. The identity
//! itself is [`exact_module_schema::local::variant`], which the readers of native modules share.

use crate::preflight::{segment, Issues};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

pub use exact_module_schema::local::variant::{apply_variant, variant, VARIANT};

/// `name`, or a name of its own for the output of the chosen variant.
pub fn for_variant(name: &str) -> String {
    match variant() {
        Some(variant) => format!("{name}-{variant}"),
        None => name.to_owned(),
    }
}

/// Where the app declares its signed updates: `delivery.json`, or `delivery.<variant>.json`.
pub fn delivery_file(app: &Path) -> PathBuf {
    app.join(match variant() {
        Some(variant) => format!("delivery.{variant}.json"),
        None => "delivery.json".to_owned(),
    })
}

/// Check the signed root against the identities and keys of the other builds.
#[cfg(feature = "exact-delivery")]
pub fn delivery_bootstrap(
    app: &Path,
    raw: &[u8],
) -> Result<exact_delivery::DeliveryBootstrap, String> {
    exact_delivery::DeliveryBootstrap::parse_and_validate(raw).map_err(|e| {
        let e = e.to_string();
        match e.contains("RootExpired") {
            true => format!("{e}. Renew the root with `exact keys renew` and copy the new delivery.json into the app"),
            false => e,
        }
    })?;
    shipped_bootstrap(app, raw)
}

/// The same checks for the file of a shipped build, whose root can have run out.
#[cfg(feature = "exact-delivery")]
pub fn shipped_bootstrap(
    app: &Path,
    raw: &[u8],
) -> Result<exact_delivery::DeliveryBootstrap, String> {
    use exact_delivery::DeliveryBootstrap;
    use std::io::Read;
    let (boot, root) = DeliveryBootstrap::parse_for_launch(raw).map_err(|e| e.to_string())?;
    let (manifest, bytes) = super::Manifest::read_with_source(app)?;
    if !manifest.declared {
        return Ok(boot);
    }
    let json: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let Some(variants) = json["variants"].as_object() else {
        return Ok(boot);
    };
    let chosen = variant();
    let id = manifest.id;
    if let Some(name) = chosen.as_ref().filter(|_| boot.domain != id) {
        return Err(format!(
            "Match the domain of delivery.{name}.json to {id}, the id of the variant."
        ));
    }
    let keys = [root.root, root.targets, root.timestamp]
        .into_iter()
        .flat_map(|role| role.keys)
        .map(|k| k.public_key)
        .collect::<std::collections::BTreeSet<_>>();
    for name in std::iter::once(None).chain(variants.keys().map(Some)) {
        if name == chosen.as_ref() {
            continue;
        }
        let file = match name {
            None => "delivery.json".to_string(),
            Some(name) => {
                let suffix = variants[name]["idSuffix"].as_str().unwrap();
                if chosen.is_none() && boot.domain == format!("{id}{suffix}") {
                    return Err(format!(
                        "The domain {id}{suffix} belongs to delivery.{name}.json. Sign delivery.json for {id}."
                    ));
                }
                format!("delivery.{name}.json")
            }
        };
        let mut bytes = Vec::new();
        match std::fs::File::open(app.join(&file)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(format!("Read {file}: {e}")),
            Ok(f) => f
                .take(exact_delivery::BOOTSTRAP_LIMIT as u64 + 1)
                .read_to_end(&mut bytes)
                .map_err(|e| format!("Read {file}: {e}"))?,
        };
        let (_, other) = DeliveryBootstrap::parse_for_launch(&bytes)
            .map_err(|e| format!("Check {file}: {e}"))?;
        if other.domain == boot.domain
            || [other.root, other.targets, other.timestamp]
                .into_iter()
                .flat_map(|role| role.keys)
                .any(|k| keys.contains(&k.public_key))
        {
            return Err(format!(
                "Use a different update domain and signing keys from {file}."
            ));
        }
    }
    Ok(boot)
}

#[path = "../../../../host/windows/api/src/filename.rs"]
mod filename;

/// The Mac executable and bundle stem, or the fallback identifier derived from a folder name.
pub fn macos_name(raw: &str, extra: char, fallback: &str) -> String {
    let mut name: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == extra)
        .collect();
    if name.is_empty() {
        name.push_str(fallback);
    }
    name
}

fn product_names(name: &str) -> [String; 2] {
    [
        macos_name(name, '_', "ExactApp").to_ascii_lowercase(),
        filename::windows_name(name).to_lowercase(),
    ]
}

/// What the schema cannot say: that no two builds install over each other, and that `env` gives
/// values only to settings of the app.
pub(super) fn check(json: &Value, issues: &mut Issues<'_>) {
    let Some(variants) = json["variants"].as_object() else {
        return;
    };
    let settings: Vec<_> = json["env"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.as_str().or(entry["name"].as_str()))
        .collect();
    let mut names: Vec<_> = [&json["app"]["name"], &json["name"], &json["short_name"]]
        .into_iter()
        .filter_map(|name| name.as_str().map(product_names))
        .collect();
    let mut suffixes = Vec::new();
    for (key, variant) in variants {
        let at = format!("/variants/{}", segment(key));
        // Android ignores the difference between a hyphen and an underscore, a Mac's disk that of
        // letter case.
        let suffix = variant["idSuffix"].as_str().unwrap_or_default();
        let suffix = suffix.to_ascii_lowercase().replace('-', "_");
        if suffixes.contains(&suffix) {
            let why = "Give each variant an idSuffix of its own. Two apps with one id replace each other.";
            issues.add("manifest-value", format!("{at}/idSuffix"), why);
        }
        suffixes.push(suffix);
        let name = product_names(variant["name"].as_str().unwrap_or_default());
        if names
            .iter()
            .any(|other| other[0] == name[0] || other[1] == name[1])
        {
            let why = "Choose a different name. Two builds produce the same .app or .exe filename.";
            issues.add("manifest-value", format!("{at}/name"), why);
        }
        names.push(name);
        for setting in variant["env"].as_object().into_iter().flat_map(Map::keys) {
            if !settings.contains(&setting.as_str()) {
                let why = format!("Add {setting:?} to `env` of the app, or remove it here.");
                issues.add(
                    "manifest-value",
                    format!("{at}/env/{}", segment(setting)),
                    why,
                );
            }
        }
    }
}

#[cfg(test)]
#[path = "variants_tests.rs"]
mod tests;
