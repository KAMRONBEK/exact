//! Embedded game world surfaces (`"worlds"`, `exactSurface`, `postMessage`) on `web/` (LLP 1241 D2).
//! Standalone app providers share the record decoder and need no canvas runtime.
use crate::control_emission::{optional, pick};
use crate::diagnostic::input_error;
use crate::diagnostic::reject_if;
use crate::events::Template;
use crate::projection::styles::Sides;
use crate::routes::select_template;
use crate::{plan::Plan, resource::quote};
use exact_kernel_style::NodeType;
use exact_plan::{NodesRow, ResourcesRow, TypeKind, TypesId};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

#[path = "world_bundle.rs"]
mod bundle;
#[path = "world_message.rs"]
mod message;
#[path = "world_model.rs"]
pub(crate) mod model;
#[path = "world_permission.rs"]
pub(crate) mod permission;
#[path = "world_shader.rs"]
mod shader;
#[path = "world_surface.rs"]
mod surface;
pub(crate) use message::send;
pub(crate) use surface::Compiler;
pub use surface::{Compile, Module};

/// Inline style for the world backing canvas inside its positioned wrapper.
pub(crate) const CANVAS_STYLE: &str =
    "position:absolute;inset:0;width:100%;height:100%;display:block;touch-action:none;z-index:-1;";

#[derive(Clone, Default)]
pub(crate) struct Worlds {
    names: BTreeSet<String>,
    host_records: bool,
    navigation_record: bool,
    input_outcomes: BTreeSet<String>,
    bundles: BTreeMap<String, bundle::Delivery>,
    options: BTreeMap<usize, String>,
    scales: BTreeMap<String, exact_plan::Code>,
    /// The arguments that a mounted canvas is sent, by its surface row.
    live: BTreeMap<u32, Vec<(String, exact_plan::Code)>>,
    /// The nodes whose own `touch-action` their canvas takes.
    touch: BTreeSet<usize>,
    /// The declarations of the colours that a canvas passes its surface, by its node, and what the
    /// colours say about the scheme of a page that has the canvas.
    colours: BTreeMap<usize, (String, Sides)>,
    /// The nodes whose surface hears the drafts of an input method.
    typed: BTreeSet<usize>,
    /// Whether a canvas is drawn from a worker of the page's origin.
    workers: bool,
    /// Whether a game compiles its sound mixer on the page.
    mixer: bool,
    /// Whether the app grants its pages the motion of the device.
    motion: bool,
}

impl Worlds {
    pub(crate) fn types(&self, site: usize) -> bool {
        self.typed.contains(&site)
    }

    pub(crate) fn read(manifest: Option<&Value>, plan: &exact_plan::Plan) -> Result<Self, String> {
        let Some(manifest) = manifest else {
            return Ok(Self::default());
        };
        let rows = manifest
            .as_object()
            .ok_or("worlds needs an object keyed by surface name")?;
        let mut names = BTreeSet::new();
        for (name, value) in rows {
            if value.as_str().is_none_or(str::is_empty) {
                return Err(format!("World {name}: declare a non-empty crate name"));
            }
            if plan
                .surfaces
                .iter()
                .any(|surface| plan.str(surface.name) == name)
            {
                names.insert(name.clone());
            }
        }
        Ok(Self {
            names,
            ..Self::default()
        })
    }

    pub(crate) fn init(
        manifest: &Value,
        plan: &mut Plan,
        map: &contract::SourceMap,
        app: &Path,
        inputs: &mut BTreeMap<String, Vec<u8>>,
        assets: &mut BTreeMap<String, Vec<u8>>,
        static_only: bool,
    ) -> Result<(), Box<exact_diag::Diagnostic>> {
        plan.facts.worlds = Self::read(manifest.get("worlds"), plan).map_err(input_error(
            "Declare app.json \"worlds\" as an object mapping surface names to world crate names",
        ))?;
        let delivered = manifest.get("web_worlds").and_then(Value::as_object);
        // A game of `web_worlds` starts with its canvas's arguments.
        let passed = plan.nodes.iter().enumerate().find_map(|(site, node)| {
            let name = plan.facts.worlds.surface_name(plan, &node)?;
            let own = delivered.is_none_or(|rows| !rows.contains_key(name));
            (own && plan.surface(node.surface?).args.len != 0).then_some((site, name))
        });
        if let Some((site, name)) = passed {
            let mut error = crate::diagnostic::refusal(
                crate::diagnostic::INPUT,
                contract::surfaces::game_arguments(name),
                "Remove the arguments from the canvas",
            );
            error.range = crate::provenance::range(map, site, app).ok();
            return Err(error.into());
        }
        if let Some(rows) = delivered {
            for (name, row) in rows {
                let selection = bundle::select(plan, name, row, app, inputs, assets, static_only)
                    .map_err(|why| {
                    crate::diagnostic::refusal(
                        crate::diagnostic::INPUT,
                        format!("World {name}: {why}"),
                        "Declare an app-local game delivery with its bridge.json and embed.mjs",
                    )
                })?;
                let Some(mut bundle) = selection else {
                    continue;
                };
                if row["input_outcomes"] == true {
                    plan.facts.worlds.input_outcomes.insert(name.clone());
                }
                let mut root = crate::embed_build::root(plan).to_owned();
                if let Some(path) = row["url_prefix"].as_str() {
                    let prefix = bundle::url_prefix(path).map_err(|why| {
                        crate::diagnostic::refusal(
                            crate::diagnostic::INPUT,
                            format!("World {name}: {why}"),
                            format!("Set web_worlds.{name}.url_prefix to / or a path such as /games/vfx/"),
                        )
                    })?;
                    // An embedded app is served from wherever its module is.
                    if !plan.facts.route_options.embedded {
                        root.insert_str(0, prefix);
                    }
                }
                bundle.delivery.url.insert_str(0, &root);
                if !bundle.options.is_empty() {
                    plan.facts
                        .worlds
                        .options
                        .insert(bundle.site, bundle.options);
                }
                if let Some(expr) = bundle.scale {
                    plan.facts.worlds.scales.insert(name.clone(), expr);
                }
                plan.facts.worlds.names.insert(name.clone());
                plan.facts.worlds.workers |= bundle.delivery.worker;
                plan.facts.worlds.mixer |= bundle.delivery.mixer;
                plan.facts
                    .worlds
                    .bundles
                    .insert(name.clone(), bundle.delivery);
            }
        }
        plan.facts.worlds.motion = permission::granted(manifest);
        shader::init(plan, map, app, inputs, assets, static_only)?;
        Ok(())
    }

    pub(crate) fn reports_navigation(&self) -> bool {
        self.navigation_record
    }

    pub(crate) fn reads_records(&self) -> bool {
        self.host_records || self.enabled()
    }

    pub(crate) fn enabled(&self) -> bool {
        !self.names.is_empty()
    }

    pub(crate) fn admits(&self, plan: &Plan, node: &NodesRow) -> bool {
        self.surface_name(plan, node).is_some()
    }

    pub(crate) fn has_live_scale(&self) -> bool {
        !self.scales.is_empty()
    }

    pub(crate) fn scale(&self, plan: &Plan, node: &NodesRow) -> Option<exact_plan::Code> {
        let name = plan.str(plan.surface(node.surface?).name);
        self.scales.get(name).copied()
    }

    pub(crate) fn has_workers(&self) -> bool {
        self.workers
    }

    /// Whether the page compiles a game's mixer, so that its policy must admit Wasm.
    pub(crate) fn links_wasm(&self) -> bool {
        self.mixer
    }

    pub(crate) fn has_live_values(&self) -> bool {
        !self.live.is_empty()
    }

    /// The arguments that a mounted canvas is sent, in the order its options list them.
    pub(crate) fn live(&self, node: &NodesRow) -> impl Iterator<Item = exact_plan::Code> + '_ {
        let live = node.surface.and_then(|id| self.live.get(&id.0));
        live.into_iter().flatten().map(|(_, code)| *code)
    }

    pub(crate) fn contains(&self, name: &str) -> bool {
        self.names.contains(name)
    }

    pub(crate) fn surface_name<'a>(&self, plan: &'a Plan, node: &NodesRow) -> Option<&'a str> {
        (node.node_type == NodeType::Canvas as u8).then_some(())?;
        let name = plan.str(plan.surface(node.surface?).name);
        self.contains(name).then_some(name)
    }

    fn canvas_attrs(
        &self,
        name: &str,
        site: usize,
        tabindex: &str,
        options: impl FnOnce(&str) -> String,
    ) -> String {
        optional(self.bundles.contains_key(name), || {
            let mut attrs = optional(!shader::is(name), || tabindex.to_owned());
            if let Some(value) = self.options.get(&site) {
                attrs.push_str(&options(value));
            }
            attrs
        })
    }
}

fn canvas_style(plan: &Plan, name: &str, site: usize) -> String {
    let colours = plan.facts.worlds.colours.get(&site);
    let mut style = canvas_box(plan, name, site);
    style.push_str(colours.map_or("", |(css, _)| css));
    style
}

fn canvas_box(plan: &Plan, name: &str, site: usize) -> String {
    if shader::is(name) {
        shader::STYLE.into()
    } else if plan.facts.worlds.touch.contains(&site) {
        CANVAS_STYLE.replace("touch-action:none", "touch-action:inherit")
    } else {
        CANVAS_STYLE.into()
    }
}

/// Link a host only after the publisher has found its provider. In a canvas
/// app, an unmatched name still means a missing world.
pub(crate) fn link_host_records(plan: &mut Plan, live_document: bool) {
    plan.facts.worlds.host_records = live_document
        && plan.facts.modules.app_sources
        && plan.surfaces.is_empty()
        && !plan.facts.worlds.enabled()
        && !crate::admission::auth::declared(plan)
        && plan
            .resources
            .iter()
            .any(|r| plan.str(r.source) == exact_plan_analysis::surface_record::SOURCE);
}

/// Select the browser as the provider only when the author has asked it to measure visits.
pub(crate) fn link_navigation_record(plan: &mut Plan) -> Result<(), String> {
    reject_if(plan.router.is_none(), "This page has no routes to measure")?;
    let reads = plan.resources.iter().any(|r| {
        plan.str(r.source) == exact_plan_analysis::surface_record::SOURCE
            && exact_plan_analysis::surface_record::surface_name(plan, &r)
                == Some("exact.navigation")
    });
    reject_if(!reads, "No resource reads the exact.navigation record")?;
    reject_if(
        !plan.facts.worlds.host_records,
        "Measuring visits requires a live standalone app-sources page with no canvas or account operations",
    )?;
    // A pane is found by comparing its key with the root's. The compiler keys both for an outlet.
    let has_pane = crate::resource::outlet_key(plan).is_some()
        && plan
            .view_nodes()
            .any(|(site, _)| crate::routes::split::pane(plan, site));
    reject_if(
        !has_pane,
        "This router has no visit pane to measure. Use an outlet, or a navigationKey pane in a root that has a navigationKey too.",
    )?;
    plan.facts.worlds.navigation_record = true;
    Ok(())
}

/// Emit a combined runtime check for skipping quiet cold-action opening when worlds, modules, motion, or app.ts ESM are active.
pub(crate) fn active_surface_runtime(plan: &Plan) -> bool {
    plan.facts.worlds.enabled()
        || plan.facts.modules.enabled()
        || plan.facts.motion.enabled()
        || plan.facts.media.enabled()
        || plan.facts.app_module.enabled()
}
pub(crate) fn resource(plan: &Plan, row: &ResourcesRow) -> bool {
    if !plan.facts.worlds.reads_records() {
        return false;
    }
    let Some(name) = exact_plan_analysis::surface_record::surface_name(plan, row) else {
        return false;
    };
    match plan.str(row.source) {
        exact_plan_analysis::surface_record::SOURCE => {
            plan.facts.worlds.contains(name) || (plan.facts.worlds.host_records && !name.is_empty())
        }
        exact_plan_analysis::canvas_performance::SOURCE => {
            plan.facts.worlds.bundles.contains_key(name)
        }
        _ => false,
    }
}

fn press_cursor(plan: &Plan, node: &NodesRow) -> bool {
    crate::mode::style(plan, node, exact_kernel_style::StyleId::PressCursor).is_some()
}

/// Cold HTML canvas element emitted as the first child of a world canvas wrapper.
pub(crate) fn cold_canvas_html(plan: &Plan, node: &NodesRow, site: usize, live: bool) -> String {
    let worlds = &plan.facts.worlds;
    let Some(name) = worlds.surface_name(plan, node) else {
        return String::new();
    };
    let key = optional(live, || format!(" data-k=\"w{site}\""));
    let attrs = worlds.canvas_attrs(name, site, " tabindex=\"0\"", |s| {
        format!(" data-world-options=\"{}\"", crate::projection::escape(s))
    });
    let cursor = pick(press_cursor(plan, node), " data-world-cursor");
    format!(
        "<canvas{key}{attrs}{cursor} data-exact-world=\"{}\" style=\"{}\"></canvas>",
        crate::projection::escape(name),
        canvas_style(plan, name, site)
    )
}

/// Live view children wrapper prepending the backing canvas row for a world surface.
pub(crate) fn children(
    plan: &Plan,
    node: &NodesRow,
    site: usize,
    scope: &crate::expr::Scope,
    census: &mut crate::census::Census,
    children: String,
) -> String {
    let worlds = &plan.facts.worlds;
    let Some(name) = worlds.surface_name(plan, node) else {
        return children;
    };
    if let Some((_, sides)) = worlds.colours.get(&site) {
        census.sides |= *sides;
    }
    let attrs = worlds.canvas_attrs(name, site, ",tabindex:'0'", |s| {
        format!(",'data-world-options':{}", quote(s))
    });
    let cursor = pick(press_cursor(plan, node), ",'data-world-cursor':''");
    let scale = worlds
        .scales
        .get(name)
        .map(|&code| {
            let value = census.expression(plan, code, scope, &format!("node:{site}"));
            format!(",worldScale:{value}")
        })
        .unwrap_or_default();
    let live: Vec<_> = worlds
        .live(node)
        .map(|code| census.expression(plan, code, scope, &format!("node:{site}")))
        .collect();
    let live = optional(!live.is_empty(), || {
        format!(",worldValues:JSON.stringify([{}])", live.join(","))
    });
    format!(
        "[{{tag:'canvas',key:'w{site}'+k,attrs:{{'data-exact-world':{},style:{}{attrs}{cursor}}},children:[],world:{}{scale}{live}}},...{children}]",
        quote(name),
        quote(&canvas_style(plan, name, site)),
        quote(name),
    )
}

/// Emit the missing value and its decoder together so each record's
/// defaults follow the same field order as `exact_plan_analysis::surface_record::decode`.
fn surface_decode(
    plan: &Plan,
    ty: TypesId,
    value: &str,
    path: &str,
    depth: usize,
) -> Result<(String, String), String> {
    reject_if(depth > 32, "exactSurface shape exceeds depth 32")?;
    let row = plan.type_(ty);
    let scalar = |zero: String, kind: &str, check: &str| {
        let error = if kind == "boolean" { "bool" } else { kind };
        let decode = format!("({value}===undefined?{zero}:typeof {value}==='{kind}'{check}?{value}:(()=>{{throw Error('expected {error}')}})())");
        (zero, decode)
    };
    Ok(match row.kind {
        TypeKind::Number => scalar("0".into(), "number", &format!("&&Number.isFinite({value})")),
        TypeKind::Bool => scalar("false".into(), "boolean", ""),
        TypeKind::String => {
            let default = row
                .fields
                .iter()
                .next()
                .map_or("", |f| plan.str(plan.field(f).name));
            scalar(quote(default), "string", "")
        }
        TypeKind::Unit | TypeKind::Option => {
            let inner = if row.kind == TypeKind::Unit {
                "(()=>{throw Error('expected unit')})()".into()
            } else {
                let elem = row.elem.ok_or("exactSurface option element")?;
                surface_decode(plan, elem, value, path, depth + 1)?.1
            };
            (
                "null".into(),
                format!("({value}===undefined||{value}===null?null:{inner})"),
            )
        }
        TypeKind::List => {
            let elem = row.elem.ok_or("exactSurface list element")?;
            let (_, inner) = surface_decode(plan, elem, "v", &format!("{path}[]"), depth + 1)?;
            let checked = format!(
                "(Array.isArray({value})?{value}:(()=>{{throw Error('expected list')}})())"
            );
            let bounded = crate::list_maximum::limit(plan, ty, &checked, Some(path));
            (
                "[]".into(),
                format!("({value}===undefined?[]:{bounded}.map(v=>{inner}))"),
            )
        }
        TypeKind::Record => {
            let mut defaults = Vec::new();
            let mut fields = Vec::new();
            for id in row.fields.iter() {
                let field = plan.field(id);
                let name = plan.str(field.name);
                let key = quote(name);
                let read = format!("(Object.hasOwn(o,{key})?o[{key}]:undefined)");
                let (zero, decode) =
                    surface_decode(plan, field.ty, &read, &format!("{path}.{name}"), depth + 1)?;
                defaults.push(zero);
                fields.push(decode);
            }
            let zero = format!("[{}]", defaults.join(","));
            let fields = fields.join(",");
            let decode = format!(
                "(o=>{{if(o===undefined)return {zero};if(!o||typeof o!=='object'||Array.isArray(o))throw Error('expected object');return [{fields}]}})({value})"
            );
            (zero, decode)
        }
    })
}

/// Emit a typed record for a host, game, or canvas measurement.
pub(crate) fn resource_row(plan: &Plan, row: &ResourcesRow) -> Result<String, String> {
    let name = exact_plan_analysis::surface_record::surface_name(plan, row)
        .ok_or("exactSurface takes one string-literal surface name")?;
    if !resource(plan, row) {
        return Err(format!(
            "exactSurface({name:?}) needs a linked host or a matching world"
        ));
    }
    if plan.type_(row.ty).kind != TypeKind::Record {
        return Err("exactSurface expects a record shape".into());
    }
    let key = if plan.str(row.source) == exact_plan_analysis::canvas_performance::SOURCE {
        exact_plan_analysis::canvas_performance::validate(plan, row.ty)?;
        "worldSize"
    } else {
        "world"
    };
    let (zero, decode) = surface_decode(plan, row.ty, "v", plan.str(row.name), 0)?;
    Ok(format!(
        "{{{key}:{},value:{zero},zero:()=>{zero},decode:v=>{decode},pending:false,failed:false,failure:null,active:null,gate:()=>false}}",
        quote(name),
    ))
}

/// Runtime JS bridge exposing `globalThis.exact.{views,surfaceRecord,gpu,pendingSurfaces,pendingPosts}`.
pub(crate) fn runtime(plan: &Plan, development: bool) -> String {
    if !plan.facts.worlds.reads_records() {
        return String::new();
    }
    let bundles = &plan.facts.worlds.bundles;
    let mut js = String::new();
    if !bundles.is_empty() {
        let names: Vec<_> = bundles
            .iter()
            .map(|(name, bundle)| format!("[{},{}]", quote(name), quote(&bundle.url)))
            .collect();
        js.push_str(&format!(
            "const gameBundles=new Map([{}]);",
            names.join(",")
        ));
        let metrics = plan.resources.iter().any(|row| {
            plan.str(row.source) == exact_plan_analysis::canvas_performance::SOURCE
                && resource(plan, &row)
        });
        // The page around an embedded app can be on another origin. A browser starts no worker from
        // there, but a worker of the page can import one. WebKit can read the address of that worker
        // after its constructor returns, so it stays until the game fails or closes. A shader
        // has no worker.
        let beside =
            plan.facts.route_options.embedded && bundles.keys().any(|name| !shader::is(name));
        let mount = select_template(include_str!("world-mount.js"), "beside", beside);
        let mount = select_template(&mount, "metrics", metrics);
        let mount = select_template(&mount, "scale", plan.facts.worlds.has_live_scale());
        let mount = select_template(&mount, "values", plan.facts.worlds.has_live_values());
        let mount = select_template(
            &mount,
            "shader",
            bundles.keys().any(|name| shader::is(name)),
        );
        let mount = select_template(&mount, "shortcuts", plan.facts.shortcuts.is_some());
        let mount = select_template(
            &mount,
            "late",
            bundles.values().any(|b| b.url.ends_with(".json")),
        );
        let mount = select_template(&mount, "frames", development);
        let selected = crate::commands::selected(plan);
        let mount = select_template(
            &mount,
            "ask",
            selected.permission_send || selected.model_send,
        );
        let mount = select_template(&mount, "models", selected.model_send);
        let sending = selected.game_message;
        js.push_str(&select_template(&mount, "send", sending));
        js.push_if(sending, include_str!("world-send.js"));
    }
    let world = select_template(include_str!("world.js"), "bundle", !bundles.is_empty());
    let cursor = plan
        .view_nodes()
        .any(|(_, node)| plan.facts.worlds.admits(plan, &node) && press_cursor(plan, &node));
    let world = select_template(&world, "cursor", cursor);
    js.push_str(&select_template(
        &world,
        "canvas",
        plan.facts.worlds.enabled(),
    ));
    if plan.facts.worlds.reports_navigation() {
        // A routed pane can open as a modal even when the app declares no dialog element.
        let pane_inert = crate::control::Inert::modal(plan);
        js.push_str(&pane_inert.guard(include_str!("route-allocation.js")));
    } else {
        js.push_str("worldExact.surfaceRecord=worldApplyRecord;");
    }
    js.lines().map(str::trim).collect()
}

/// Retire every mounted world when its owning page closes.
pub(crate) fn wire(plan: &Plan, runtime: String) -> Result<String, String> {
    if !plan.facts.worlds.enabled() {
        return Ok(runtime);
    }
    crate::active::events::replace_once(
        &runtime,
        "addEventListener('pagehide',event=>{if(event.persisted)return;hidden=true;",
        "addEventListener('pagehide',event=>{if(event.persisted)return;hidden=true;worldDestroyAll();",
    )
}

#[cfg(test)]
#[path = "world_tests.rs"]
mod tests;
