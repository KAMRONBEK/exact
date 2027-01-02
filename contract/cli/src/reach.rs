//! What `app.json` adds to a compiled plan: the app's identity, its hatch
//! words, and the system's ways into the app (LLP 1133.023): the manifest's
//! `shortcuts` and the packages that publish shortcuts and content open a
//! URL at the navigation root, so an app with any of them and no
//! `navigate=` root is refused (`quick-actions-root`, `search-index-root`).
//! The manifest's `intents` faces (D8) are checked against the tools they
//! name and stored on the tools' rows.

use crate::{native, CompileError, Manifest};
use contract_syntax::{File, Node, Span};
use exact_plan::Plan;
use serde_json::{json, Value};
use std::path::Path;

/// The source tree retains the component that owns each lifted route resource.
/// Every branch and slot fill is possible. A provider's requests belong to
/// its component even when a descendant reads the answers through inject.
fn check_prerender(
    app_root: &Path,
    file: &File,
    plan: &Plan,
    actor: &[String],
) -> Result<(), String> {
    use contract_syntax::inline::routes::{ROUTE_ENTRY_VAR, ROUTE_TAB_VAR};
    use contract_syntax::{Attr, Expr};
    use std::collections::{BTreeMap, BTreeSet};

    fn layouts(fields: &[Attr]) -> impl Iterator<Item = &str> {
        fields
            .iter()
            .filter_map(|field| match (&*field.name, &field.value) {
                ("shell" | "pending" | "empty", Expr::Ident(name, _)) => Some(name.as_str()),
                _ => None,
            })
    }

    let Some(routes) = &file.routes else {
        return Ok(());
    };
    let mut built = plan
        .routes
        .iter()
        .enumerate()
        .filter(|(_, r)| r.render == exact_plan::RenderPolicy::Build)
        .peekable();
    if built.peek().is_none() {
        return Ok(());
    }
    let components: BTreeMap<_, _> = file
        .components
        .iter()
        .map(|c| (c.name.as_str(), c))
        .collect();
    let app: BTreeSet<_> = exact_core_plan::app_source_names(plan).collect();
    // Opening a top-level page or the fallback puts it above the first
    // stack root. Each tab starts its own stack.
    let first = routes.rows.iter().position(|r| r.tab).unwrap_or(0);
    let mut checked = BTreeSet::new();
    for (index, route) in built {
        let name = plan.str(route.name);
        let mut sources = BTreeSet::from([plan.str(route.pages).to_owned()]);
        let Some(root) = file.components.first() else {
            return Err(format!("Cannot check route `{name}` for session source `{}` without an app root. Declare the root component.", actor.join("`, `")));
        };
        let mut pending = vec![root.name.as_str()];
        pending.extend(layouts(&routes.fields));
        let mut row = routes.rows.get(index).filter(|r| r.name == name);
        if row.is_none() {
            return Err(format!("Cannot determine whether route `{name}` reaches `{}` during render=build. Use render=client.", actor.join("`, `")));
        }
        while let Some(screen) = row {
            pending.extend(screen.component.as_deref());
            pending.extend(layouts(&screen.fields));
            row = screen.parent.map(|i| &routes.rows[i]).or_else(|| {
                let root = &routes.rows[first];
                (!screen.tab && !root.notfound && screen.name != root.name).then_some(root)
            });
        }
        while let Some(next) = pending.pop() {
            if !checked.insert(next) {
                continue;
            }
            let Some(component) = components.get(next).copied() else {
                return Err(format!("Cannot determine whether `{next}` on route `{name}` reaches `{}` during render=build. Use render=client.", actor.join("`, `")));
            };
            sources.extend(contract_syntax::scope::component_sources(
                &mut component.clone(),
            ));
            // localId expands the outlet before admission. Its generated
            // loops contain every screen. The route above selects the live ones.
            let mut views = vec![component.view.as_slice()];
            let mut seen = BTreeSet::new();
            while let Some(view) = views.pop() {
                if !seen.insert(view.as_ptr()) {
                    continue;
                }
                for node in view {
                    match node {
                        Node::Each { var, .. }
                            if matches!(var.as_str(), ROUTE_ENTRY_VAR | ROUTE_TAB_VAR) =>
                        {
                            continue
                        }
                        Node::Use { name, .. } => pending.push(name.as_str()),
                        _ => {}
                    }
                    views.extend(node.child_lists());
                }
            }
        }
        if let Some(source) = actor.iter().find(|source| sources.contains(*source)) {
            return Err(format!("Route `{name}` reaches session source `{source}` during render=build. Use render=client or move the request to a client route."));
        }
        // The web launcher can initialize app.ts alongside compiled exports.
        if let Some(source) = sources.iter().find(|s| app.contains(s.as_str())) {
            let owner =
                exact_library_build::sources_by_language(app_root, exact_library_build::Host::Web)?
                    .into_iter()
                    .find(|(_, names)| names.contains(source))
                    .map_or("app.ts", |(language, _)| language.file_name());
            return Err(format!("Route `{name}` reaches `{source}` in {owner} during render=build. Loading the app module may run session source `{}`. Use render=client or move the request to a client route.", actor.join("`, `")));
        }
    }
    Ok(())
}

/// Read `app.json` beside the app, where there is one, into `plan`.
pub(crate) fn from_manifest(
    path: &Path,
    app_root: &Path,
    file: &File,
    plan: &mut Plan,
    manifest: &Manifest,
    sources: &crate::sources::Sources,
    host: exact_library_build::Host,
    collection_actor: bool,
) -> Result<(), Vec<CompileError>> {
    let refused = |id: &str, message: String| {
        vec![CompileError {
            pass: "app",
            id: id.into(),
            message,
            span: Span::default(),
            file: Some(path.into()),
            related: Box::new([]),
        }]
    };
    crate::manifest::auth::check_build(
        path,
        app_root,
        file,
        plan,
        manifest.declared.then_some(manifest),
        sources,
    )?;
    if !manifest.declared {
        return Ok(());
    }
    if sources.watch_entry
        && app_root.join("app.ts").is_file()
        && !app_root.join("watchos.ts").is_file()
    {
        crate::watch::check_app_sources(file, plan, sources)?;
    }
    let actor = manifest.data_actor();
    if !actor.is_empty() && !sources.watch_entry {
        let error = |message: String| {
            let mut errors = refused("app-manifest", format!("/dataActor: {message}"));
            errors[0].file = Some(app_root.join("app.json").into());
            errors
        };
        if !file.collections().is_empty() && !collection_actor {
            return Err(error("This target cannot use dataActor beside this collection. On macOS use an origin collection, on iOS use an account collection, and on Linux or Android keep the collection on the device. Remove dataActor or the collection.".into()));
        }
        check_prerender(app_root, file, plan, &actor).map_err(error)?;
        let gated = |name: &String| sources.omitted_exports.contains(name);
        for name in actor.into_iter().filter(|name| !gated(name)) {
            let runs_closed = |rows: &str, key: &str| {
                let rows = manifest.json[rows].as_array();
                rows.is_some_and(|rows| rows.iter().any(|row| row[key] == name))
            };
            if runs_closed("background_tasks", "handler") || runs_closed("live_activities", "press")
            {
                return Err(error(format!(
                    "`{name}` needs a foreground session. Use a separate background handler."
                )));
            }
            if !exact_core_plan::app_source_names(plan).any(|s| s == name)
                || !app_root.join("app.ts").is_file()
            {
                if exact_library_build::file(app_root, host).is_some()
                    && !app_root.join("app.ts").is_file()
                {
                    let files = exact_library_build::detect_all_for(app_root, host)
                        .ok()
                        .filter(|v| !v.is_empty())
                        .map(|v| {
                            v.into_iter()
                                .map(|(lang, _)| lang.file_name())
                                .collect::<Vec<_>>()
                                .join(", ")
                        })
                        .unwrap_or_else(|| exact_library_build::FILE.to_owned());
                    return Err(error(format!(
                        "Remove dataActor from app.json, or move its sources to app.ts; a data actor is for app.ts ({files} keeps its own state)."
                    )));
                }
                return Err(error(format!(
                    "Declare `{name}` as an app source in Contract and export it from app.ts."
                )));
            }
        }
    }
    if !plan.app_id.is_empty() && plan.app_id != manifest.id {
        return Err(refused(
            "app-identity",
            format!(
                "the plan names app {}, but app.json names {}",
                plan.app_id, manifest.id
            ),
        ));
    }
    // @ref LLP 1075.003.000.001 §4.3 — each hatch word with the platforms
    // that handle it, under the plan's signature: a host calls a word only
    // where the plan says its platform handles it.
    let rows = native::hatch_rows(manifest).map_err(|m| refused("app-manifest", m))?;
    for (word, platforms) in rows {
        plan.add_hatch(&word, platforms);
    }
    // Manifest launch URLs and tool faces describe the main app. A separate
    // entry still owns its own modules and shares the app's identity.
    let main_entry = !sources.watch_entry && plan.surface != "terminal";
    let shortcuts = (manifest.json.get("shortcuts").and_then(|s| s.as_array()))
        .filter(|s| main_entry && !s.is_empty())
        .cloned();
    let uses = |extension: &str| (plan.modules.iter()).any(|m| plan.str(m.extension) == extension);
    let root = navigation_root(file);
    if !root && (shortcuts.is_some() || uses("quick-actions")) {
        return Err(refused(
            "quick-actions-root",
            "a quick action opens its url at the navigation root, and the root component's outermost node has no `navigate=` (`contract vocab navigation-stack`)".into(),
        ));
    }
    if !root && uses("search-index") {
        return Err(refused(
            "search-index-root",
            "a search result opens its entry's url at the navigation root, and the root component's outermost node has no `navigate=` (`contract vocab navigation-stack`)".into(),
        ));
    }
    // The agent's substitute shows the manifest's items before the app's
    // (LLP 1133.023 §10), as the platform does.
    if let Some(shortcuts) = shortcuts {
        for i in 0..plan.modules.len() {
            let row = &plan.modules[i];
            if plan.str(row.extension) != "quick-actions" {
                continue;
            }
            let mut sub: serde_json::Value =
                serde_json::from_str(plan.str(row.substitute)).unwrap_or_default();
            if sub["shortcuts"].is_null() {
                continue;
            }
            sub["manifest"] = serde_json::Value::Array(shortcuts.clone());
            plan.set_module_substitute(i, &sub.to_string());
        }
    }
    // The synthetic store's catalogue (LLP 1133.015 §9): the products the
    // agent's purchases sell, which each name's substitute carries and the
    // runner hands the implementation bound under the agent.
    if let Some(at) = manifest.json.pointer("/purchases/catalog") {
        let catalog = catalog(app_root, at).map_err(|m| refused("purchases-catalog", m))?;
        for i in 0..plan.modules.len() {
            if plan.str(plan.modules[i].extension) != "purchases" {
                continue;
            }
            let mut sub: serde_json::Value =
                serde_json::from_str(plan.str(plan.modules[i].substitute)).unwrap_or_default();
            sub["catalog"] = catalog.clone();
            plan.set_module_substitute(i, &sub.to_string());
        }
    }
    if let Some(intents) = manifest.json.get("intents").filter(|_| main_entry) {
        faces(intents, plan).map_err(|(id, m)| refused(id, m))?;
    }
    plan.app_id.clone_from(&manifest.id);
    Ok(())
}

/// `purchases.catalog`'s file, beside `app.json`: a list of `ItemDetails`,
/// each with its `itemId`, `title`, `type` and `price`, ids unique.
fn catalog(app_root: &Path, at: &Value) -> Result<Value, String> {
    let file = at
        .as_str()
        .ok_or("`purchases.catalog` names a JSON file beside app.json")?;
    let text = std::fs::read_to_string(app_root.join(file))
        .map_err(|e| format!("`purchases.catalog`: {file}: {e}"))?;
    let items: Value =
        serde_json::from_str(&text).map_err(|e| format!("`purchases.catalog`: {file}: {e}"))?;
    let list = items
        .as_array()
        .ok_or_else(|| format!("`purchases.catalog`: {file} is a list of ItemDetails"))?;
    let mut ids = std::collections::BTreeSet::new();
    for item in list {
        let id = item["itemId"].as_str().unwrap_or_default();
        let typed = matches!(item["type"].as_str(), Some("product" | "subscription"));
        let priced = item["price"]["currency"].is_string() && item["price"]["value"].is_string();
        if id.is_empty() || !item["title"].is_string() || !typed || !priced || !ids.insert(id) {
            return Err(format!("`purchases.catalog`: {file}: each item has a unique `itemId`, a `title`, a `type` (product or subscription) and a `price` {{currency, value}}; `{item}` does not"));
        }
    }
    Ok(items)
}

/// The doors a face reaches when it names none (§9's cells).
const DOORS: [&str; 3] = ["apple", "android", "web"];

/// Check each of `intents.tools`' faces against its tool and store it on
/// the tool's row, with the doors it reaches spelled out and its digest.
fn faces(intents: &Value, plan: &mut Plan) -> Result<(), (&'static str, String)> {
    let kinds = intents.get("entities").and_then(Value::as_object);
    let Some(tools) = intents.get("tools").and_then(Value::as_object) else {
        return Ok(());
    };
    for (name, face) in tools {
        let Some(i) = (plan.tools.iter()).position(|t| plan.str(t.name) == name) else {
            return Err((
                "intents-tool",
                format!("intents.tools names `{name}`, and the app has no `tool {name}` line"),
            ));
        };
        let signature = crate::faces::tool_signature(plan, i);
        let destroys = signature["consequence"] == "destroys";
        let doors: Vec<String> = match face.get("doors").and_then(Value::as_array) {
            Some(doors) => doors
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect(),
            None if destroys => vec!["apple".into()],
            None => DOORS.map(str::to_owned).to_vec(),
        };
        if let Some(door) = doors.iter().find(|d| !DOORS.contains(&d.as_str())) {
            return Err(("intents-door", format!("tool `{name}`'s face names door `{door}`; the doors are apple, android and web")));
        }
        let web = doors.iter().any(|d| d == "web");
        let confirm = face.get("confirm");
        if confirm.is_some() && !(destroys && web) {
            return Err(("intents-confirm", format!("tool `{name}`'s face has `confirm`, which a web page asks before a tool that destroys: remove it, or declare the tool `destroys` and name web in the face's `doors`")));
        }
        if let Some(confirm) = confirm {
            let blank = |key: &str| confirm[key].as_str().is_some_and(|t| t.trim().is_empty());
            if blank("message") || blank("cancel") {
                return Err(("intents-confirm", format!("tool `{name}`'s `confirm` has blank text, and the person reads its `message` and `cancel`: write what the tool deletes in `message`, and leave `cancel` out for \"Cancel\"")));
            }
        } else if destroys && web {
            return Err(("intents-destroys-door", format!("tool `{name}` destroys, so a web page asks the person first: write the question in its face, as `\"confirm\": {{ \"message\": \"Remove every item?\" }}`, or leave web out of the face's `doors`")));
        }
        if let Some(door) = doors.iter().find(|d| destroys && *d == "android") {
            return Err(("intents-destroys-door", format!("tool `{name}` destroys, and the {door} door has no confirmation the person answers, so its face may not name it")));
        }
        // WebMCP's limits (https://webmachinelearning.github.io/webmcp/);
        // App Intents takes an empty `IntentDescription` and any name. A
        // `tool` line's name is already within WebMCP's characters.
        if web {
            let description = signature["description"].as_str().unwrap_or_default();
            if description.trim().is_empty() {
                return Err(("intents-web-description", format!("tool `{name}`'s face reaches the web door, and its description is blank: write what the tool does between its `tool` line's quotes, which an agent reads to choose it (WebMCP §4.2 requires a description), or leave web out of the face's `doors`")));
            }
            let length = name.chars().count();
            if length > 128 {
                return Err(("intents-web-name", format!("tool `{name}`'s face reaches the web door, and its name is {length} characters: a WebMCP tool name is at most 128 (WebMCP §3, tool definition), so shorten the `tool` line's name, or leave web out of the face's `doors`")));
            }
        }
        let declared = face.get("parameters").and_then(Value::as_object);
        let params = signature["parameters"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        for p in &params {
            let (pname, ty) = (
                p[0].as_str().unwrap_or_default(),
                p[1].as_str().unwrap_or_default(),
            );
            let said = declared.and_then(|d| d.get(pname));
            let entity = said.and_then(|s| s.get("entity")).and_then(Value::as_str);
            let integer = said.and_then(|s| s.get("type")).and_then(Value::as_str);
            let wrong = match (ty, entity, integer) {
                (_, _, Some(t)) if t != "integer" || ty != "number" => {
                    Some("`type` may only be `integer`, on a number")
                }
                ("string", Some(kind), _) if !kinds.is_some_and(|k| k.contains_key(kind)) => {
                    Some("its entity kind is not in intents.entities")
                }
                (_, Some(_), _) if ty != "string" => Some("only a string may name an entity"),
                ("string" | "number" | "bool", _, _) => None,
                _ => Some("a face's parameter is a string, number or bool"),
            };
            if let Some(why) = wrong {
                return Err((
                    "intents-face-type",
                    format!("tool `{name}`'s parameter `{pname}` ({ty}): {why}"),
                ));
            }
        }
        if let Some(extra) =
            declared.and_then(|d| d.keys().find(|k| !params.iter().any(|p| p[0] == **k)))
        {
            return Err(("intents-face-type", format!("tool `{name}`'s face names parameter `{extra}`, which its action does not take")));
        }
        if let Some(ty) = signature["returns"]
            .as_str()
            .filter(|t| !["string", "number", "bool"].contains(t))
        {
            return Err((
                "intents-face-type",
                format!(
                    "tool `{name}` returns {ty}; a face's tool returns a string, number or bool"
                ),
            ));
        }
        let mut face = face.clone();
        face["doors"] = json!(doors);
        face["digest"] = json!(crate::faces::face_digest(plan, i, &face));
        plan.set_tool_face(i, &face.to_string());
    }
    Ok(())
}

/// Whether the root component's outermost node hears `navigate`.
fn navigation_root(file: &File) -> bool {
    let Some(root) = file.components.first() else {
        return false;
    };
    (root.view.iter()).any(|n| match n {
        Node::Element { attrs, .. } => attrs.iter().any(|a| a.name == "navigate"),
        _ => false,
    })
}
