//! The canvases of a GTK window that an app's own Rust types and games draw (LLP 1009,
//! LLP 1231.000 D11).
use super::{App, Plan};
use exact_plan::EventKind;
use exact_schema::{NodeType, StyleId};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, fs, path::Path};

/// The library beside the app that holds the types, the games and their shaders.
pub const FILE: &str = "surface.so";

/// Ends the protocol of a presenter that links app surfaces.
pub const PART: &str = "+surface";
pub const REPAIR: &str =
    "This presenter was built without app surfaces. Install it again with the `surfaces` Cargo feature.";

/// Ends the protocol of a presenter that loads models into the games of an app.
pub const MODELS: &str = "+models";
pub const MODELS_REPAIR: &str =
    "This presenter was built without the models of an app's own game. Install it again with the `surface-models` Cargo feature.";

pub const REFUSAL: &str = "This Linux window has no app surface. An app has none with an account, live activities, build facts, signed updates, server regions or a game that Exact provides. Leave the canvas out of the Linux entry.";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Surfaces {
    pub names: BTreeSet<String>,
    /// The digest of [`FILE`], which the build fills in.
    pub sha256: String,
    /// Whether the page loads or unloads a model of a game on Linux.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub models: bool,
}

fn digest(file: &Path) -> Result<String, String> {
    let bytes = fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

impl Surfaces {
    /// The names in `app.json`, or none for an entry that leaves each canvas out. The build reads
    /// what each names. A game that the toolchain provides has a window of its own.
    pub(super) fn declared(manifest: &serde_json::Value, plan: &Plan) -> Option<Self> {
        let own = matches!(super::world::provided(manifest), Ok(None));
        let tables = [Some("surfaces"), own.then_some("worlds")];
        let tables = tables.into_iter().flatten();
        let rows = tables.filter_map(|table| manifest.get(table)?.as_object());
        let names: BTreeSet<_> = rows.flat_map(|rows| rows.keys().cloned()).collect();
        (!names.is_empty() && !plan.surfaces.is_empty()).then(|| Self {
            names,
            sha256: String::new(),
            models: calls(plan),
        })
    }

    /// Ties the package to the library that the build put beside it.
    pub fn seal(&mut self, file: &Path) -> Result<(), String> {
        self.sha256 = digest(file)?;
        Ok(())
    }

    /// Refuses a library of another build.
    pub fn check(&self, file: &Path) -> Result<(), String> {
        if digest(file)? != self.sha256 {
            return Err(format!(
                "{} is of another build of this app",
                file.display()
            ));
        }
        Ok(())
    }
}

/// Whether a window with the app's canvases supplies `source`: the record of a canvas, the models of
/// its game, and the answer that this host has no motion sensor.
pub(super) fn answers(source: &str) -> bool {
    matches!(source, "exactSurface" | exact_plan::PERMISSION_SEND) || loads(source)
}

fn loads(source: &str) -> bool {
    matches!(
        source,
        exact_plan::LOAD_MODEL_SEND | exact_plan::UNLOAD_MODEL_SEND
    )
}

/// Whether a call runs on this host. The build refuses one that the analysis cannot read.
#[cfg(feature = "surfaces")]
fn calls(plan: &Plan) -> bool {
    let call = exact_plan_analysis::arguments::model_call(plan, "linux", |_, _| Ok(()));
    call != Ok(None)
}
/// [`admit`] refuses the canvas itself.
#[cfg(not(feature = "surfaces"))]
fn calls(_: &Plan) -> bool {
    false
}

/// Whether the page loads or unloads the models of a game that the app brings.
pub fn models(app: &App) -> bool {
    app.surfaces
        .as_ref()
        .is_some_and(|surfaces| surfaces.models)
}

pub(super) fn admit(app: &App, p: &Plan) -> Result<(), String> {
    // A session without collections checks its sources itself.
    let collection = match &app.payload {
        Some(super::Payload::Device(_)) => true,
        #[cfg(feature = "script")]
        Some(super::Payload::DeviceScript(..)) => true,
        #[cfg(feature = "providers")]
        Some(super::Payload::Providers(linked)) => linked.collection.is_some(),
        _ => false,
    };
    let Some(surfaces) = &app.surfaces else {
        let mut sources = p.sources.iter().map(|s| p.str(s.name));
        if let Some(source) = sources.find(|name| collection && answers(name)) {
            return Err(match source {
                "exactSurface" if p.surfaces.is_empty() => "exactSurface() reads what a canvas of the app publishes, and the Linux entry has no canvas. Add the canvas, or leave exactSurface() out.",
                "exactSurface" => "exactSurface() reads what a canvas of the app publishes. Name the canvas's Rust type under \"surfaces\", or its game under \"worlds\", in app.json.",
                source if loads(source) => "loadModel() and unloadModel() ask for a game on a canvas of the app. Name the game under \"worlds\" in app.json.",
                _ => "requestPermission() asks for a game on a canvas of the app. Name the game under \"worlds\" in app.json.",
            }
            .into());
        }
        // The canvas of a game or a drawer cannot fail alone.
        let mut fails = exact_core_plan::native_tables::listeners(p, EventKind::Error);
        let name = fails.find_map(|(id, _)| Some(p.str(p.surface(p.node(id).surface?).name)));
        return name.map_or(Ok(()), |name| {
            Err(format!(
                "surface {name:?} raises no error. Remove error= from its canvas."
            ))
        });
    };
    let window = match app.payload {
        None => true,
        #[cfg(feature = "script")]
        Some(super::Payload::Script(_) | super::Payload::Documents(..)) => true,
        #[cfg(feature = "queries")]
        Some(super::Payload::Queries(_)) => true,
        #[cfg(feature = "providers")]
        Some(super::Payload::Providers(_)) => true,
        Some(_) => collection,
    };
    if !window || app.world.is_some() || app.regions.is_some() {
        return Err(REFUSAL.into());
    }
    if cfg!(not(feature = "surfaces")) {
        return Err(REPAIR.into());
    }
    if cfg!(not(feature = "surface-models")) && surfaces.models {
        return Err(MODELS_REPAIR.into());
    }
    for node in p
        .nodes
        .iter()
        .filter(|n| n.node_type == NodeType::Canvas as u8)
    {
        let Some(id) = node.surface else {
            return Err("Name the surface= of each canvas.".into());
        };
        let name = p.str(p.surface(id).name);
        if !surfaces.names.contains(name) {
            return Err(format!(
                "surface {name:?} has no drawer. Name its Rust type under \"surfaces\", or its game under \"worlds\", in app.json."
            ));
        }
        let mut styles = node.bindings.iter().map(|id| p.binding(id));
        let action = styles.find(touch_action);
        let value = action.and_then(|b| exact_core_plan::literal_value(p, &b));
        let value = value.as_ref().and_then(|value| value.as_str());
        if action.is_some() && !matches!(value, Some("auto" | "none" | "pan-x" | "pan-y")) {
            return Err(format!(
                "surface {name:?} needs a literal touch-action: \"auto\", \"none\", \"pan-x\" or \"pan-y\"."
            ));
        }
    }
    Ok(())
}

fn touch_action(binding: &exact_plan::BindingsRow) -> bool {
    binding.kind == exact_plan::BindingKind::Style && binding.id == StyleId::TouchAction as u16
}

/// Whether the binding is the `touch-action` of a surface's canvas, which [`admit`] has checked.
/// It goes to the canvas itself and is no style of its box.
pub(super) fn ignores(app: &App, kind: NodeType, binding: &exact_plan::BindingsRow) -> bool {
    app.surfaces.is_some() && kind == NodeType::Canvas && touch_action(binding)
}
