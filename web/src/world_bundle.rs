//! Publish a game's listed delivery under one address so its relative imports stay together.
use crate::plan::Plan;
use exact_filesystem::Directory;
use exact_plan::{SurfaceArgsMode, SurfacesRow, Value};
use std::{collections::BTreeMap, path::Path};

type Files = BTreeMap<String, Vec<u8>>;

#[derive(Debug, Clone)]
pub(super) struct Delivery {
    /// The file `embed.mjs`, or for a late bundle the one that will name it. The address of the
    /// publication comes before it.
    pub(super) url: String,
    pub(super) messages: BTreeMap<String, serde_json::Value>,
    /// Whether it lists `worker.mjs`, which a built game starts. A late one lists it before it is there.
    pub(super) worker: bool,
    /// Whether it lists `mixer.wasm`, which a built game with sound compiles on the page itself.
    pub(super) mixer: bool,
    /// Whether the game reads the motion of the device, to take a shake.
    pub(super) shake: bool,
    /// Whether the game reserves places for models.
    pub(super) models: bool,
}

pub(super) struct Selected {
    pub(super) site: usize,
    pub(super) options: String,
    pub(super) scale: Option<exact_plan::Code>,
    pub(super) delivery: Delivery,
}

pub(super) fn select(
    plan: &Plan,
    name: &str,
    row: &serde_json::Value,
    app: &Path,
    inputs: &mut Files,
    assets: &mut Files,
    static_only: bool,
) -> Result<Option<Selected>, String> {
    let mut sites = plan.nodes.iter().enumerate().filter_map(|(site, node)| {
        let surface = plan.surface(node.surface?);
        (plan.str(surface.name) == name).then_some((site, surface))
    });
    let Some((site, surface)) = sites.next() else {
        return Ok(None);
    };
    if static_only {
        return Err("a bundled world needs a live standalone document".into());
    }
    if sites.next().is_some() || crate::projection::props::idref::repeated_site(plan, site) {
        return Err(exact_shader_build::ONE_PLACE.into());
    }
    let dir = row["dir"].as_str().ok_or("declare a bundle directory")?;
    let (options, scale) = options(plan, surface)?;
    Ok(Some(Selected {
        site,
        options,
        scale,
        delivery: publish(app, dir, row["wait_for_bundle"] == true, inputs, assets)?,
    }))
}

pub(super) fn url_prefix(path: &str) -> Result<&str, String> {
    if path == "/" {
        return Ok("");
    }
    let prefix = path.strip_suffix('/').unwrap_or(path);
    let valid = prefix.strip_prefix('/').is_some_and(|rest| {
        rest.split('/').all(|part| {
            !matches!(part, "" | "." | "..")
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.~".contains(&b))
        })
    });
    if !valid {
        return Err("invalid url_prefix".into());
    }
    Ok(prefix)
}

fn options(
    plan: &Plan,
    surface: &SurfacesRow,
) -> Result<(String, Option<exact_plan::Code>), String> {
    if surface.args.is_empty() {
        return Ok((String::new(), None));
    }
    if surface.mode != SurfaceArgsMode::Named {
        return Err("a bundled world takes named literal options".into());
    }
    let mut options = serde_json::Map::new();
    let mut scale = None;
    for id in surface.args.iter() {
        let arg = plan.surface_arg(id);
        let name = plan.str(arg.name);
        let why = || format!("world option {name} needs a literal number, boolean or string");
        if !exact_plan::is_literal(plan, plan.code(arg.expr)) {
            if name == "renderScale" {
                scale = Some(arg.expr);
                continue;
            }
            return Err(why());
        }
        let value = crate::bindings::constant_value(plan, arg.expr).ok_or_else(why)?;
        let value = match value {
            Value::Number(n) if n.is_finite() => serde_json::json!(n),
            Value::Bool(b) => b.into(),
            v => v.as_str().ok_or_else(why)?.into(),
        };
        options.insert(name.to_owned(), value);
    }
    Ok((serde_json::Value::Object(options).to_string(), scale))
}

pub(super) fn publish(
    app: &Path,
    dir: &str,
    late: bool,
    inputs: &mut Files,
    assets: &mut Files,
) -> Result<Delivery, String> {
    let root = Directory::root(app.to_str().ok_or("app path must be UTF-8")?, false)
        .map_err(|e| e.to_string())?;
    let (parent, leaf) = root.parent(dir, false).map_err(|e| format!("{dir}: {e}"))?;
    let bundle = parent
        .child(&leaf, false)
        .map_err(|e| format!("{dir}: {e}"))?;
    let manifest = bundle
        .read("bridge.json")
        .map_err(|e| format!("{dir}/bridge.json: {e}"))?;
    #[derive(serde::Deserialize)]
    struct Bridge {
        files: Vec<String>,
        #[serde(default, rename = "messagesIn")]
        messages: BTreeMap<String, serde_json::Value>,
        #[serde(default)]
        shake: bool,
        #[serde(default)]
        models: bool,
    }
    let bridge: Bridge =
        serde_json::from_slice(&manifest).map_err(|e| format!("{dir}/bridge.json: {e}"))?;
    if !bridge.files.iter().any(|name| name == "embed.mjs") {
        return Err("bridge.json must list embed.mjs".into());
    }
    let lists = |file: &str| bridge.files.iter().any(|name| name == file);
    let (worker, mixer) = (lists("worker.mjs"), lists("mixer.wasm"));
    let mut files = Files::new();
    let mut names = std::collections::BTreeSet::new();
    let mut pending = false;
    for name in bridge.files {
        if !names.insert(name.clone()) {
            return Err(format!("bridge.json lists {name} twice"));
        }
        let read = bundle.parent(&name, false).and_then(|(parent, leaf)| {
            if name == "bridge.json" {
                Ok(manifest.clone())
            } else {
                parent.read(&leaf)
            }
        });
        match read {
            Ok(bytes) => {
                inputs.insert(format!("{dir}/{name}"), bytes.clone());
                files.insert(name, bytes);
            }
            Err(e) if late && e.kind() == std::io::ErrorKind::NotFound => pending = true,
            Err(e) => return Err(format!("{dir}/{name}: {e}")),
        }
    }
    let address = (!pending).then(|| crate::witness::canonical_artifact_digest(&files));
    let mut url = String::new();
    if late {
        let declaration = Files::from([(dir.to_string(), manifest.clone())]);
        let key = crate::witness::canonical_artifact_digest(&declaration);
        let marker = format!("worlds/ready/{key}.json");
        assets.insert(marker.clone(), serde_json::to_vec(&address).unwrap());
        url = marker;
    }
    if let Some(address) = address {
        let prefix = format!("worlds/{address}");
        for (name, bytes) in files {
            assets.insert(format!("{prefix}/{name}"), bytes);
        }
        url = format!("{prefix}/embed.mjs");
    }
    inputs.insert(format!("{dir}/bridge.json"), manifest);
    Ok(Delivery {
        url,
        messages: bridge.messages,
        worker,
        mixer,
        shake: bridge.shake,
        models: bridge.models,
    })
}

#[cfg(test)]
#[path = "world_bundle_tests.rs"]
mod tests;
