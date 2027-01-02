//! Standard packages use the same bindings as app-owned modules. Their
//! interfaces come from the declarations shipped with the toolchain.

use exact_module_schema::{local, ModuleSchema, Target};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;

macro_rules! declarations {
    ($($name:literal),* $(,)?) => {
        &[$((
            concat!("@exact/", $name),
            include_str!(concat!("../../../../modules/registry/declarations/", $name, ".json")),
        )),*]
    };
}

/// Every declaration with operations. A view has no call to bind.
pub(super) const DECLARATIONS: &[(&str, &str)] = declarations![
    "age-range",
    "app-icon",
    "auth-session",
    "background",
    "barcode-scanner",
    "bluetooth",
    "clipboard",
    "contacts",
    "device",
    "dictionary",
    "in-app-browser",
    "keyboard",
    "language-model",
    "local-auth",
    "local-server",
    "location",
    "login-item",
    "media",
    "notifications",
    "oauth",
    "passkeys",
    "photos",
    "sign-in",
    "translation",
    "vision",
    "webview",
];

/// The declarations of the other packages, which only tell the hosts that have them.
const WITHOUT_OPERATIONS: &[(&str, &str)] = declarations![
    "calls",
    "local-network",
    "maps",
    "pencil",
    "sensors",
    "shader",
];

fn without_operations(id: &str) -> Option<&'static str> {
    let mut rows = WITHOUT_OPERATIONS.iter();
    rows.find_map(|(name, text)| (*name == id).then_some(*text))
}

fn declaration(id: &str) -> Option<&'static str> {
    DECLARATIONS
        .iter()
        .find_map(|(name, text)| (*name == id).then_some(*text))
}

/// The first package whose declaration here does not have the SHA-256 in `hashes`.
pub fn other_declaration(hashes: &BTreeMap<String, String>) -> Option<&str> {
    use sha2::{Digest, Sha256};
    let same = |id: &str, hash: &str| {
        declaration(id).is_some_and(|text| format!("{:x}", Sha256::digest(text)) == hash)
    };
    hashes
        .iter()
        .find_map(|(id, hash)| (!same(id, hash)).then_some(id.as_str()))
}

/// The source of a package that is TypeScript itself. It has no operation that a host performs.
pub(crate) fn written(id: &str) -> Option<&'static str> {
    match id {
        exact_js_admit::CONVEX => {
            Some(include_str!("../../../../modules/packages/convex/index.ts"))
        }
        exact_js_admit::CONVEX_UPLOAD => Some(include_str!(
            "../../../../modules/packages/convex/upload.ts"
        )),
        exact_js_admit::CONVEX_STORAGE => Some(include_str!(
            "../../../../modules/packages/convex/storage.ts"
        )),
        exact_js_admit::CONVEX_COOKIE => Some(include_str!(
            "../../../../modules/packages/convex/cookie.ts"
        )),
        _ => None,
    }
}

/// An option that TypeScript cannot use. The checks of each host read it from the Contract call.
pub(super) fn contract_only(id: &str, field: &str) -> bool {
    matches!(id, local::NOTIFICATIONS | local::clipboard::PACKAGE_ID)
        && local::records_presence(id, field)
}

/// Whether the build generates the module behind this import.
pub(crate) fn generated(id: &str) -> bool {
    id.starts_with("local/") || declaration(id).is_some()
}

/// Whether a host and not TypeScript answers this import.
pub(crate) fn hosted(id: &str) -> bool {
    generated(id) || without_operations(id).is_some()
}

pub(super) fn interface(app: &Path, id: &str) -> Result<ModuleSchema, String> {
    match declaration(id) {
        Some(text) => read(text).map_err(|e| format!("{id}: {e}")),
        None => local::interface(app, id),
    }
}

/// The hosts that have the package `id`, and the reason if the web does not. Both are empty if its
/// declaration cannot be read.
pub fn package_hosts(app: &Path, id: &str) -> (Vec<&'static str>, Option<String>) {
    let text = match declaration(id).or_else(|| without_operations(id)) {
        Some(text) => Ok(text.to_owned()),
        None => local::declaration(app, id),
    };
    let doc = text
        .and_then(|text| serde_json::from_str::<Value>(&text).map_err(|error| error.to_string()));
    let Ok(doc) = doc else {
        return Default::default();
    };
    let refusals = &doc["targetRefusals"];
    let hosts = Target::ALL.into_iter().map(Target::as_str);
    (
        hosts.filter(|host| refusals[*host].is_null()).collect(),
        refusals["web"].as_str().map(str::to_owned),
    )
}

/// Restore the types and calls that a declaration exports. Leave out an
/// operation that needs a live press, which a TypeScript call cannot carry.
fn read(text: &str) -> Result<ModuleSchema, serde_json::Error> {
    let doc: Value = serde_json::from_str(text)?;
    let entries = |v: &Value| v.as_object().cloned().unwrap_or_default();
    let fields = |v: &Value| -> Vec<Value> {
        entries(v)
            .iter()
            .map(|(name, f)| json!({"name": name, "type": f["wire"], "optional": f["optional"]}))
            .collect()
    };
    let shapes: Vec<_> = entries(&doc["shapes"])
        .iter()
        .map(|(name, shape)| json!({"name": name, "fields": fields(shape)}))
        .collect();
    let enums: Vec<_> = entries(&doc["enums"])
        .iter()
        .map(|(name, members)| json!({"name": name, "members": members}))
        .collect();
    let operations: Vec<_> = doc["operations"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|op| op["activation"] != true)
        .map(|op| {
            json!({
                "name": op["name"], "slice": op["slice"], "affinity": "pool",
                "args": fields(&op["options"]), "result": op["result"],
                "read_only": op["readOnly"] == true,
            })
        })
        .collect();
    serde_json::from_value(json!({
        "package_id": doc["name"], "kind": "first-party", "slices": [], "providers": [],
        "shapes": shapes, "enums": enums, "operations": operations,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn every_shipped_package_with_operations_has_an_interface() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../modules/registry/declarations");
        let mut shipped = BTreeSet::new();
        let mut others = BTreeSet::new();
        for entry in std::fs::read_dir(dir).unwrap() {
            let text = std::fs::read_to_string(entry.unwrap().path()).unwrap();
            let doc: Value = serde_json::from_str(&text).unwrap();
            let operations = doc["operations"].as_array().is_some_and(|o| !o.is_empty());
            if doc["kind"] == "module-schema" {
                let name = doc["name"].as_str().unwrap().to_owned();
                let list = if operations {
                    &mut shipped
                } else {
                    &mut others
                };
                list.insert(name);
            }
        }
        let names = |rows: &[(&str, &str)]| -> BTreeSet<_> {
            rows.iter().map(|(id, _)| (*id).to_owned()).collect()
        };
        assert_eq!(names(DECLARATIONS), shipped);
        assert_eq!(names(WITHOUT_OPERATIONS), others);
        for (id, text) in DECLARATIONS {
            assert_eq!(read(text).unwrap().package_id, *id);
        }
    }

    #[test]
    fn a_call_that_needs_a_live_press_has_no_binding() {
        let names = |id| {
            let schema = read(declaration(id).unwrap()).unwrap();
            let names = schema.operations.into_iter().map(|op| op.name);
            names.collect::<Vec<_>>()
        };
        assert_eq!(
            names("@exact/clipboard"),
            [
                "hasProbableWebURL",
                "writeHtml",
                "writeImage",
                "writePng",
                "writeText",
                "writeUrl"
            ]
        );
        assert_eq!(
            names("@exact/age-range"),
            ["isEligibleForAgeFeatures", "requiredRegulatoryFeatures"]
        );
        assert_eq!(names("@exact/dictionary"), ["hasDefinition"]);
        assert!(names("@exact/in-app-browser").is_empty());
        assert!(names("@exact/contacts").is_empty());
    }
}
