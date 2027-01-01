//! Shader canvases (LLP 1181), mounted as a bundled game's are. The bundle is the
//! same for every shader; what a canvas draws is in its options.
use super::bundle::Delivery;
use crate::diagnostic::{refusal, STATIC};
use crate::plan::Plan;
use exact_plan::Code;
use exact_plan_analysis::surface_record::SHADER;
use exact_shader_build::{read_from_two_places, Canvas, FIX, ONE_PLACE};
use serde_json::json;
use std::{collections::BTreeMap, path::Path};

type Files = BTreeMap<String, Vec<u8>>;

/// The canvas behind a shader's children. It takes no input, so touches scroll the page.
pub(super) const STYLE: &str =
    "position:absolute;inset:0;width:100%;height:100%;display:block;pointer-events:none;z-index:-1;";

const RUNTIME: [(&str, &str); 2] = [
    (
        "embed.mjs",
        include_str!("../../modules/packages/shader/web/shader-canvas.mjs"),
    ),
    (
        "timeline.mjs",
        include_str!("../../modules/packages/shader/web/shader-timeline.mjs"),
    ),
];

/// The WebGPU executor.
pub(super) const RING: [(&str, &str); 5] = [
    ("ring.mjs", include_str!("../../gpu/ring/ring.mjs")),
    (
        "command-reader.mjs",
        include_str!("../../gpu/ring/command-reader.mjs"),
    ),
    (
        "frame-schema.mjs",
        include_str!("../../gpu/ring/frame-schema.mjs"),
    ),
    (
        "reply-schema.mjs",
        include_str!("../../gpu/ring/reply-schema.mjs"),
    ),
    (
        "shared/replies.mjs",
        include_str!("../../gpu/web/shared/replies.mjs"),
    ),
];

pub(super) fn is(name: &str) -> bool {
    name.starts_with(SHADER)
}

/// Read, check and publish the shader of each canvas that draws one.
pub(super) fn init(
    plan: &mut Plan,
    map: &contract::SourceMap,
    app: &Path,
    inputs: &mut Files,
    assets: &mut Files,
    static_only: bool,
) -> Result<(), Box<exact_diag::Diagnostic>> {
    let root = crate::embed_build::root(plan);
    let mut worlds = std::mem::take(&mut plan.facts.worlds);
    for (site, node) in plan.nodes.iter().enumerate() {
        let Some(id) = node.surface else { continue };
        let name = plan.str(plan.surface(id).name);
        if !is(name) {
            continue;
        }
        let read = if static_only {
            Err("a shader canvas needs a live standalone document".into())
        } else if read_from_two_places(plan, site, name) {
            Err(ONE_PLACE.into())
        } else {
            options(plan, id, app, inputs, assets)
        };
        let (options, live) = read.map_err(|why| {
            let mut error = refusal(STATIC, format!("shader: {why}"), FIX);
            error.id = "analyze-surface-shader".into();
            error.range = crate::provenance::range(map, site, app).ok();
            error
        })?;
        worlds.options.insert(site, options);
        if !live.is_empty() {
            worlds.live.insert(id.0, live);
        }
        worlds.names.insert(name.to_owned());
        let delivery = worlds.bundles.entry(name.to_owned());
        delivery.or_insert_with(|| Delivery {
            url: {
                let runtime = RUNTIME.iter().chain(&RING);
                let runtime =
                    runtime.map(|(name, text)| ((*name).to_owned(), text.as_bytes().to_vec()));
                publish(root, "embed.mjs", runtime.collect(), assets)
            },
            messages: BTreeMap::new(),
            worker: false,
            mixer: false,
            shake: false,
            models: false,
        });
    }
    plan.facts.worlds = worlds;
    Ok(())
}

/// The address of the file `first`, in a directory named by the contents of them all.
pub(super) fn publish(root: &str, first: &str, files: Files, assets: &mut Files) -> String {
    let digest = crate::witness::canonical_artifact_digest(&files);
    for (name, bytes) in files {
        assets.insert(format!("worlds/{digest}/{name}"), bytes);
    }
    format!("{root}worlds/{digest}/{first}")
}

/// One canvas's options, and its computed arguments.
fn options(
    plan: &Plan,
    surface: exact_plan::SurfacesId,
    app: &Path,
    inputs: &mut Files,
    assets: &mut Files,
) -> Result<(String, Vec<(String, Code)>), String> {
    let Canvas {
        src,
        wgsl,
        shader,
        alpha,
        values,
        live,
    } = Canvas::read(plan, surface, app)?;
    let members: Vec<_> = shader
        .members
        .iter()
        .map(|m| json!([m.name, [m.kind, m.offset]]))
        .collect();
    let wgsl = wgsl.into_bytes();
    let options = json!({
        "wgsl": publish(crate::embed_build::root(plan), "shader.wgsl", [("shader.wgsl".into(), wgsl.clone())].into(), assets), "entry": shader.entry,
        "size": shader.size, "members": members, "values": values, "alphaMode": alpha,
        "live": live.iter().map(|(name, _)| name).collect::<Vec<_>>(),
    });
    inputs.insert(src, wgsl);
    Ok((options.to_string(), live))
}

#[cfg(test)]
#[path = "world_shader_tests.rs"]
mod tests;
