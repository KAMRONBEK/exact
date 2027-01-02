//! The views packages serve (LLP 1133.001 D1, LLP 1133.008 D8 item 1). A
//! tag is declared, not imported: the bake finds it in the `exact.json` of
//! each package the app depends on directly, as it finds the app's own in
//! `app.json` `modules`. An interface declares each view, its props and
//! events, whether it hears that it is displayed (`"displayed": true`) and
//! which props bind a device (`"binds": true`); an implementation lists the
//! tags it serves, or declares a view of its own the same way.
//!
//! View discovery reads the `dependencies` of the app's own `package.json`
//! (`own_dependencies`), while the desktop host builders still consult the
//! nearest enclosing `package.json` (`dependencies`).

pub(crate) use crate::resolve::export;
use contract_syntax::{Attr, Expr, FieldDefaults, Span};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// One package view, as the plan's `views` table carries it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageView {
    pub tag: String,
    /// The extension whose implementation makes it in each session: the
    /// interface's name after its scope.
    pub extension: String,
    /// The full interface identity.
    pub package: String,
    pub displayed: bool,
    pub binds: Vec<String>,
    /// The interface's agent vocabulary, including interfaces with no names.
    pub agent: String,
    /// The prop and event types checked at each use (LLP 1133.021 §9).
    pub declared: contract_lower::DeclaredView,
}

impl crate::sources::Sources {
    pub(crate) fn map_view(&self) -> Option<&PackageView> {
        let mut views = self.views.values();
        views.find(|v| v.package == exact_module_schema::local::MAPS_PROVIDER)
    }

    /// Link the layers of the map that `file` draws, once [`map_children`] made its lists.
    pub(crate) fn select_map_layers(&mut self, file: &contract_syntax::File) {
        let mut views = self.views.values_mut();
        let Some(map) = views.find(|v| v.package == exact_module_schema::local::MAPS_PROVIDER)
        else {
            return;
        };
        let level = map_layers(file, &map.tag);
        let digest = map.extension.rsplit(':').next().unwrap_or_default();
        map.extension = format!("{}{digest}", level.prefix());
    }
}

/// Tags in the lowered program, including deferred branches but excluding
/// components never instantiated. Declarations alone do not link a view.
pub(crate) fn placed(plan: &exact_plan::Plan) -> BTreeSet<String> {
    use exact_plan::{BindingKind, Opcode, StrId};
    plan.nodes
        .iter()
        .flat_map(|n| n.bindings.iter())
        .filter_map(|id| {
            let binding = plan.binding(id);
            if binding.kind != BindingKind::Prop
                || binding.id != exact_kernel_style::PropId::NativeViewModuleName as u16
            {
                return None;
            }
            match exact_plan::bytecode::instructions(plan.read_code(plan.code(binding.expr)).0)
                .collect::<Result<Vec<_>, _>>()
                .as_deref()
            {
                Ok([value, end]) if value.op == Opcode::Str && end.op == Opcode::Return => {
                    Some(plan.str(StrId(value.args[0] as u32)).to_owned())
                }
                _ => None,
            }
        })
        .collect()
}

/// Refuse the second of two linked packages that share a short name, the name after the scope.
/// A host finds a package by this name, so one would replace the other.
pub(crate) fn check_names(
    plan: &exact_plan::Plan,
    file: &contract_syntax::File,
    sources: &crate::sources::Sources,
) -> Result<(), contract_lower::LowerError> {
    use exact_module_schema::local::provider_interface;
    let rows = (plan.modules.iter().map(|m| m.package))
        .chain(plan.module_events.iter().map(|e| e.package))
        .chain(plan.views.iter().map(|v| v.package));
    let linked: BTreeSet<&str> = rows.map(|id| provider_interface(plan.str(id))).collect();
    let mut named: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for package in linked {
        // An app's own module keeps its `local/` id.
        let name = match package.starts_with("local/") {
            true => package.to_owned(),
            false => extension_of(package),
        };
        named.entry(name).or_default().push(package);
    }
    let Some((name, packages)) = named.into_iter().find(|(_, all)| all.len() > 1) else {
        return Ok(());
    };
    let tags = contract_lower::module_tags(file);
    // Only a `use` or a view has a place in Contract. A package of `app.ts` alone has none.
    let place = |package: &str| {
        let imported = |id: &str| provider_interface(id) == package;
        let mut calls = file.modules.iter().filter(|m| imported(&m.package));
        let mut views = plan.views.iter().filter(|v| imported(plan.str(v.package)));
        calls
            .find_map(|m| Some(sources.imports.iter().find(|i| i.name == m.name)?.span))
            .or_else(|| {
                views.find_map(|v| Some(tags.iter().find(|(tag, _)| tag == plan.str(v.tag))?.1))
            })
            .unwrap_or_default()
    };
    let mut uses: Vec<_> = packages.into_iter().map(|p| (place(p), p)).collect();
    uses.sort_by_key(|(span, _)| (span.source_id, span.line, span.col));
    let (first, (span, second)) = (uses[0].1, uses[1]);
    Err(contract_lower::LowerError {
        id: "bake-package-twice",
        message: format!(
            "`{first}` and `{second}` share the short name `{name}`: a host finds a package by this name, so the app uses one of them"
        ),
        span,
    })
}

pub struct DeclarationError {
    pub id: &'static str,
    pub message: String,
}

/// Every view the listed direct dependencies declare, by tag. Layout prop
/// names and two packages declaring one tag are refused.
pub(crate) fn declared_with(
    names: impl IntoIterator<Item = String>,
    mut selected: impl FnMut(&str) -> Option<(PathBuf, Value)>,
) -> Result<BTreeMap<String, PackageView>, DeclarationError> {
    let mut out: BTreeMap<String, PackageView> = BTreeMap::new();
    for name in names {
        let Some((root, json)) = selected(&name) else {
            continue;
        };
        let mut found = Vec::new();
        match json["kind"].as_str() {
            Some("interface") => {
                let extension = extension_of(json["name"].as_str().unwrap_or(&name));
                found.extend(views(
                    &json,
                    &extension,
                    json["name"].as_str().unwrap_or(&name),
                    &json["agent"],
                )?);
                for implementation in carried(&root) {
                    found.extend(views(
                        &implementation,
                        &extension,
                        json["name"].as_str().unwrap_or(&name),
                        &json["agent"],
                    )?);
                }
            }
            Some("implementation") => {
                let implements = json["implements"].as_str().unwrap_or_default();
                let interface = implements.rsplit_once('@').map_or(implements, |(i, _)| i);
                let interface = if interface.is_empty() {
                    implements
                } else {
                    interface
                };
                let declaration = selected(interface)
                    .map(|(_, json)| json)
                    .unwrap_or_default();
                let agent = &declaration["agent"];
                let extension = extension_of(interface);
                let shared = views(&declaration, &extension, interface, agent)?;
                for view in views(&json, &extension, interface, agent)? {
                    // A served tag takes its interface's declaration regardless
                    // of which dependency is read first.
                    found.push(
                        shared
                            .iter()
                            .find(|decl| decl.tag == view.tag)
                            .cloned()
                            .unwrap_or(view),
                    );
                }
            }
            _ => {}
        }
        for view in found {
            match out.get(&view.tag) {
                // An interface's tag its implementation lists is the one view.
                Some(seen) if seen.package == view.package => {}
                Some(seen) => {
                    return Err(DeclarationError {
                        id: "bake-view-twice",
                        message: format!(
                            "`{}` is declared by {} and by {}: a tag is one per document, so the app depends on one of them",
                            view.tag, seen.package, view.package
                        ),
                    })
                }
                None => {
                    out.insert(view.tag.clone(), view);
                }
            }
        }
    }
    Ok(out)
}

/// The tag a standard module serves, for the line `exact add` writes, and
/// that module's short name.
pub fn standard_with(tag: &str) -> Option<String> {
    let packages = crate::root::sdk_root().join("packages");
    let mut names: Vec<_> = std::fs::read_dir(packages).ok()?.flatten().collect();
    names.sort_by_key(|e| e.file_name());
    names.into_iter().find_map(|entry| {
        let text = std::fs::read_to_string(entry.path().join("exact.json")).ok()?;
        let json: Value = serde_json::from_str(&text).ok()?;
        (json["kind"] == "interface" && json["views"].get(tag).is_some())
            .then(|| entry.file_name().to_string_lossy().into_owned())
    })
}

fn extension_of(package: &str) -> String {
    package.rsplit('/').next().unwrap_or(package).to_owned()
}

/// The views `json` declares: an object of declarations, or a list of the
/// tags it serves, which declare nothing of their own.
fn views(
    json: &Value,
    extension: &str,
    package: &str,
    agent: &Value,
) -> Result<Vec<PackageView>, DeclarationError> {
    let agent = crate::declaration::agent_words(agent).map_err(|message| DeclarationError {
        id: "contract-use-declaration",
        message: format!("{package}: {message}"),
    })?;
    let made = |tag: &str, decl: Option<&Map<String, Value>>| {
        Ok(PackageView {
            tag: tag.to_owned(),
            extension: extension.to_owned(),
            package: package.to_owned(),
            agent: agent.clone(),
            displayed: decl.is_some_and(|d| d.get("displayed") == Some(&Value::Bool(true))),
            binds: decl
                .and_then(|d| d.get("props"))
                .and_then(Value::as_object)
                .map(|props| {
                    (props.iter())
                        .filter(|(_, p)| p["binds"] == true)
                        .map(|(name, _)| name.clone())
                        .collect()
                })
                .unwrap_or_default(),
            declared: contract_lower::DeclaredView {
                extension: extension.to_owned(),
                package: package.to_owned(),
                ..decl
                    .map(|d| declared_view(d, tag, package))
                    .transpose()?
                    .unwrap_or_default()
            },
        })
    };
    match &json["views"] {
        Value::Object(map) => map
            .iter()
            .filter(|(tag, _)| contract_lower::is_module_tag(tag))
            .map(|(tag, decl)| made(tag, decl.as_object()))
            .collect(),
        Value::Array(tags) => (tags.iter())
            .filter_map(Value::as_str)
            .filter(|tag| contract_lower::is_module_tag(tag))
            .map(|tag| made(tag, None))
            .collect(),
        _ => Ok(Vec::new()),
    }
}

/// A view declaration's props, each `"type"` or `{"type": …}`, and its
/// events written `{"event": name, "args": [types]}`.
fn declared_view(
    decl: &Map<String, Value>,
    tag: &str,
    package: &str,
) -> Result<contract_lower::DeclaredView, DeclarationError> {
    let mut props = BTreeMap::new();
    for (name, p) in decl
        .get("props")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        // Resolve shorthands through the attribute table; layout membership
        // comes from the schema's generated StyleIds. A string selects CSS
        // where an attribute name can also name a handler (`resize`).
        let attr = Attr {
            name: name.clone(),
            value: Expr::Str(String::new(), Span::default()),
            span: Span::default(),
            written: true,
        };
        // On these views the authored zoom controls the camera. Style rules still scale the box.
        let camera = name == "zoom"
            && matches!(
                package,
                exact_module_schema::local::MAPS_PROVIDER
                    | exact_module_schema::local::MEDIA_PROVIDER
            );
        if !camera
            && contract_lower::tags::rows(&attr)
                .iter()
                .any(|row| row.affects_layout())
        {
            return Err(DeclarationError {
                id: "bake-view-prop-layout",
                message: format!(
                    "{package} declares prop `{name}` for view `{tag}`, but `{name}` is a layout attribute of the box; give the view prop another name"
                ),
            });
        }
        if let Some(ty) = p.as_str().or_else(|| p["type"].as_str()) {
            props.insert(name.clone(), ty.to_owned());
        }
    }
    let events = (decl
        .get("events")
        .and_then(Value::as_array)
        .into_iter()
        .flatten())
    .filter_map(|e| {
        let name = e["event"].as_str()?;
        let args = (e["args"].as_array().into_iter().flatten())
            .filter_map(|a| a.as_str().map(str::to_owned))
            .collect();
        Some((name.to_owned(), args))
    })
    .collect();
    Ok(contract_lower::DeclaredView {
        props,
        events: std::sync::Arc::new(events),
        ..Default::default()
    })
}

/// Direct `dependencies` declared by `app_root`'s own `package.json`, never
/// walking into an enclosing directory's manifest.
pub(crate) fn own_dependencies(
    app_root: &Path,
    policy: Option<&mut crate::workspace_policy::ActivePolicy>,
    bounded: bool,
) -> Vec<String> {
    let path = app_root.join("package.json");
    let text = if bounded || policy.is_some() {
        let Ok(bound) = app_root.canonicalize() else {
            return Vec::new();
        };
        if policy
            .as_ref()
            .is_some_and(|active| !bound.starts_with(&active.root))
        {
            return Vec::new();
        }
        let Ok(canonical) = path.canonicalize() else {
            return Vec::new();
        };
        if !canonical.starts_with(&bound) {
            return Vec::new();
        }
        let Ok(text) = crate::resolve::read_under_in(policy, &bound, &canonical) else {
            return Vec::new();
        };
        text
    } else {
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Vec::new();
        };
        text
    };
    let json: Value = serde_json::from_str(&text).unwrap_or_default();
    (json["dependencies"].as_object())
        .map(|deps| deps.keys().cloned().collect())
        .unwrap_or_default()
}

/// The nearest `package.json` above `app_root`: its `dependencies`' names.
pub(crate) fn dependencies(app_root: &Path) -> Vec<String> {
    let Some(text) = app_root
        .ancestors()
        .find_map(|dir| std::fs::read_to_string(dir.join("package.json")).ok())
    else {
        return Vec::new();
    };
    let json: Value = serde_json::from_str(&text).unwrap_or_default();
    (json["dependencies"].as_object())
        .map(|deps| deps.keys().cloned().collect())
        .unwrap_or_default()
}

/// Package `name` installed above `app_root`: its directory and the
/// `exact.json` its `exports` `"."` names; `None` for a package that is not a
/// module (a Contract library, a JavaScript one).
pub(crate) fn located(app_root: &Path, name: &str) -> Option<(PathBuf, Value)> {
    let root = app_root
        .ancestors()
        .map(|a| a.join("node_modules").join(name))
        .find(|candidate| candidate.join("package.json").is_file())?;
    let manifest = read(&root.join("package.json"))?;
    let main = export(&manifest["exports"], ".")?;
    if !main.ends_with("exact.json") {
        return None;
    }
    Some((root.clone(), read(&root.join(main))?))
}

/// The implementations an interface's own package carries (its `exports`
/// subpaths that name an implementation's `exact.json`).
fn carried(root: &Path) -> Vec<Value> {
    let Some(manifest) = read(&root.join("package.json")) else {
        return Vec::new();
    };
    let Some(exports) = manifest["exports"].as_object() else {
        return Vec::new();
    };
    (exports.keys())
        .filter(|k| k.as_str() != ".")
        .filter_map(|k| export(&manifest["exports"], k))
        .filter(|at| at.ends_with("/exact.json"))
        .filter_map(|at| read(&root.join(at)))
        .filter(|json| json["kind"] == "implementation")
        .collect()
}

pub(crate) fn read(path: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

/// Local views share the component namespace. Resolve their record names
/// through the same scope as the package's calls and their arguments.
pub(crate) fn local(
    package: &str,
    declaration: &Value,
    own: &std::collections::HashMap<(contract_syntax::scope::Kind, String), String>,
) -> Result<Vec<(String, PackageView)>, String> {
    use contract_syntax::scope::Kind;
    use exact_module_schema::TypeRef;
    let enums: BTreeMap<String, Vec<String>> = match &declaration["enums"] {
        Value::Null => BTreeMap::new(),
        rows => serde_json::from_value(rows.clone()).map_err(|e| e.to_string())?,
    };
    let enums = enums
        .iter()
        .map(|(name, members)| (name.as_str(), members.as_slice()))
        .collect();
    let ty = |mut ty: TypeRef| -> Result<String, String> {
        let mut inner = &mut ty;
        while let TypeRef::Option { inner: t } | TypeRef::List { item: t, .. } = inner {
            inner = t;
        }
        let shape = match inner {
            TypeRef::Named { name } if !declaration["enums"][name.as_str()].is_array() => {
                Some(name)
            }
            TypeRef::Id { entity } if declaration["shapes"].get(entity.as_str()).is_some() => {
                Some(entity)
            }
            _ => None,
        };
        if let Some(name) = shape {
            if let Some(unique) = own.get(&(Kind::Call, name.clone())) {
                name.clone_from(unique);
            }
        }
        exact_module_schema::export::type_string(&ty, &enums)
    };
    let mut exported = Vec::new();
    for (name, value) in declaration["views"].as_object().into_iter().flatten() {
        let view: exact_module_schema::ViewDecl =
            serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
        let tag = exact_module_schema::local::view_tag(package, name);
        if !contract_lower::is_module_tag(&tag) {
            return Err(format!("invalid view tag `{name}` in `{package}`"));
        }
        let mut props = BTreeMap::new();
        let mut required = Vec::new();
        for field in view.props {
            if field.name == "id" {
                return Err(format!("`{name}` reserves `id` for its mount"));
            }
            let default = &value["defaults"][&field.name];
            if !field.optional && default.is_null() && !matches!(field.ty, TypeRef::Option { .. }) {
                required.push(field.name.clone());
            }
            props.insert(field.name, ty(field.ty)?);
        }
        let mut events = Vec::new();
        for event in view.events {
            let args = match event.payload {
                TypeRef::Unit => Vec::new(),
                payload => vec![ty(payload)?],
            };
            events.push(serde_json::json!({"event": event.name, "args": args}));
        }
        let interface = serde_json::json!({"views": {&tag: {"props": props, "events": events}}});
        let mut bound = views(&interface, package, package, &Value::Null)
            .map_err(|e| e.message)?
            .remove(0);
        bound.declared.slot = view.slot;
        bound.declared.required = required;
        bound.declared.defaults = value["defaults"].as_object().cloned().unwrap_or_default();
        exported.push((name.clone(), bound));
    }
    Ok(exported)
}

/// Check for a reachable item without removing untaken branches before type checking.
fn drawn(list: &Expr) -> bool {
    match list {
        Expr::List(items, _) => items.iter().any(drawn),
        Expr::Ternary(test, then, other, _) => match **test {
            Expr::Bool(true, _) => drawn(then),
            Expr::Bool(false, _) => drawn(other),
            _ => drawn(then) || drawn(other),
        },
        Expr::Match { some, none, .. } => drawn(some) || drawn(none),
        Expr::Call(name, args, _) if name == contract_types::BUILTIN_FLAT => {
            args.first().is_some_and(drawn)
        }
        Expr::Call(name, args, _) if name == contract_types::BUILTIN_MAP => match args.get(1) {
            Some(Expr::Arrow { body, .. }) => drawn(body),
            _ => true,
        },
        _ => true,
    }
}

/// Check every component, but link layers only for placements reachable
/// from the entry or a route. Both arms of a live condition can appear.
fn map_layers(file: &contract_syntax::File, tag: &str) -> exact_module_schema::local::maps::Level {
    use contract_syntax::Node;
    use exact_module_schema::local::maps::Level;
    let (mut layers, mut points, mut user) = (false, false, false);
    let mut views: BTreeMap<_, _> = file
        .components
        .iter()
        .map(|c| (c.name.as_str(), &c.view))
        .collect();
    let mut nodes = Vec::new();
    if let Some(root) = file.components.first() {
        nodes.extend(&root.view);
    }
    if let Some(routes) = &file.routes {
        for (name, _) in routes.components() {
            nodes.extend(views.remove(name).into_iter().flatten());
        }
    }
    while let Some(node) = nodes.pop() {
        match node {
            Node::Use { name, .. } => {
                nodes.extend(views.remove(name.as_str()).into_iter().flatten())
            }
            Node::When {
                cond: Expr::Bool(test, _),
                then,
                otherwise,
                ..
            } => {
                nodes.extend(if *test { then } else { otherwise });
                continue;
            }
            Node::Element {
                tag: name, attrs, ..
            } if name == tag => {
                for attr in attrs {
                    match attr.name.as_str() {
                        "users" => user |= drawn(&attr.value),
                        "points" => points |= drawn(&attr.value),
                        "markers" | "polylines" | "polygons" => layers |= drawn(&attr.value),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        nodes.extend(node.children());
    }
    match (points, user) {
        (true, true) => Level::PointsAndUser,
        (true, false) => Level::Points,
        (false, true) => Level::User,
        _ if layers => Level::Layers,
        _ => Level::Camera,
    }
}

/// A map is one native leaf. Bind its children to the provider's scoped record
/// names before type checking, so no child owns a layout box or a native view.
pub(crate) fn map_children(
    view: &PackageView,
    file: &mut contract_syntax::File,
) -> Result<(), crate::CompileError> {
    let defaults = file.vnext().map(|v| v.field_defaults.clone());
    let defaults = defaults.unwrap_or_default();
    let mut components = file.components.iter_mut();
    components.try_for_each(|c| map_nodes(view, &defaults, &mut c.view))
}

fn map_nodes(
    view: &PackageView,
    defaults: &FieldDefaults,
    nodes: &mut [contract_syntax::Node],
) -> Result<(), crate::CompileError> {
    use contract_syntax::Node;
    for node in nodes {
        let (parent, children) = match node {
            Node::Element {
                tag,
                attrs,
                children,
                ..
            } if *tag == view.tag => (attrs, children),
            _ => {
                for branch in node.child_lists_mut() {
                    map_nodes(view, defaults, branch)?;
                }
                continue;
            }
        };
        if children.is_empty() {
            continue;
        }
        let lists = map_lists((view, defaults), std::mem::take(children), None)?;
        for (name, value) in lists {
            let span = value.span();
            if parent.iter().any(|a| a.name == name) {
                return Err(crate::sources::name_error(
                    "contract-view-prop",
                    format!("Give map either `{name}` or the corresponding children."),
                    span,
                ));
            }
            parent.push(Attr {
                name: name.into(),
                span,
                value,
                written: true,
            });
        }
    }
    Ok(())
}

/// The lists of two arms by name. An arm without children of a kind has an empty list for it.
fn map_arms(
    view: (&PackageView, &FieldDefaults),
    (then, other): (Vec<contract_syntax::Node>, Vec<contract_syntax::Node>),
    key: Option<&Expr>,
    span: Span,
) -> Result<Vec<(&'static str, Expr, Expr)>, crate::CompileError> {
    let (mut then, mut other) = (map_lists(view, then, key)?, map_lists(view, other, key)?);
    let names: BTreeSet<_> = then.keys().chain(other.keys()).copied().collect();
    let mut take = |name| {
        let list = |of: &mut BTreeMap<_, _>| {
            let empty = || Expr::List(Default::default(), span);
            of.remove(name).unwrap_or_else(empty)
        };
        (name, list(&mut then), list(&mut other))
    };
    Ok(names.into_iter().map(&mut take).collect())
}

/// The records that a map's children stand for, one list per prop of the view. A loop maps its
/// list and a condition chooses between lists, so a record comes and goes with its child.
fn map_lists(
    view: (&PackageView, &FieldDefaults),
    nodes: Vec<contract_syntax::Node>,
    key: Option<&Expr>,
) -> Result<BTreeMap<&'static str, Expr>, crate::CompileError> {
    use contract_syntax::Node;
    let mut chunks = BTreeMap::<&'static str, Vec<Expr>>::new();
    for node in nodes {
        match node {
            Node::When {
                cond,
                then,
                otherwise,
                span,
                ..
            } => {
                let pairs = map_arms(view, (then.into(), otherwise.into()), key, span)?;
                for (name, then, other) in pairs {
                    let (cond, then, other) = (Box::new(cond.clone()), then.into(), other.into());
                    let list = Expr::Ternary(cond.into(), then, other, span);
                    chunks.entry(name).or_default().push(list);
                }
            }
            Node::Match {
                subject,
                some: (local, some),
                none,
                span,
                ..
            } => {
                for (name, some, none) in map_arms(view, (some.into(), none.into()), key, span)? {
                    let list = Expr::Match {
                        subject: contract_syntax::Part::new(subject.clone()),
                        var: local.clone(),
                        some: contract_syntax::Part::new(some),
                        none: contract_syntax::Part::new(none),
                        span,
                    };
                    chunks.entry(name).or_default().push(list);
                }
            }
            Node::Each {
                var,
                index,
                list,
                key,
                body,
                span,
                ..
            } => {
                for (name, items) in map_lists(view, body.into(), Some(&key))? {
                    let (body, nested) = match items {
                        Expr::List(mut items, _) if items.len() == 1 => (items.remove(0), false),
                        items => (items, true),
                    };
                    let row = Expr::Arrow {
                        params: std::iter::once(var.clone()).chain(index.clone()).collect(),
                        body: Box::new(body),
                        span,
                    };
                    let rows = Expr::Call(
                        contract_types::BUILTIN_MAP.into(),
                        vec![list.clone(), row].into(),
                        span,
                    );
                    chunks.entry(name).or_default().push(if nested {
                        Expr::Call(contract_types::BUILTIN_FLAT.into(), vec![rows].into(), span)
                    } else {
                        rows
                    });
                }
            }
            node => {
                let (name, item) = map_record(view, node, key)?;
                let chunks = chunks.entry(name).or_default();
                if let Some(Expr::List(items, _)) = chunks.last_mut() {
                    items.push(item);
                } else {
                    let span = item.span();
                    chunks.push(Expr::List(vec![item].into(), span));
                }
            }
        }
    }
    let join = |mut chunks: Vec<Expr>| {
        if chunks.len() == 1 {
            return chunks.remove(0);
        }
        let span = chunks[0].span();
        let lists = Expr::List(chunks.into(), span);
        Expr::Call(
            contract_types::BUILTIN_FLAT.into(),
            vec![lists].into(),
            span,
        )
    };
    Ok(chunks.into_iter().map(|(k, v)| (k, join(v))).collect())
}

/// A loop key supplies a missing ID for markers, lines and polygons.
fn map_record(
    (view, defaults): (&PackageView, &FieldDefaults),
    node: contract_syntax::Node,
    key: Option<&Expr>,
) -> Result<(&'static str, Expr), crate::CompileError> {
    let span = node.span();
    let invalid = || {
        crate::sources::name_error("contract-view-prop",
        "Use map-marker, map-polyline, map-polygon, map-points or map-user under map. An if, a for or a match on an optional value can hold them, and nothing can be inside them.".into(), span)
    };
    let contract_syntax::Node::Element {
        tag,
        positional,
        attrs,
        children,
        ..
    } = node
    else {
        return Err(invalid());
    };
    if !positional.is_empty() || !children.is_empty() {
        return Err(invalid());
    }
    let prop = match tag.as_str() {
        "map-polyline" => "polylines",
        "map-polygon" => "polygons",
        "map-marker" => "markers",
        "map-user" => "users",
        "map-points" => "points",
        _ => return Err(invalid()),
    };
    let record = view
        .declared
        .props
        .get(prop)
        .and_then(|s| s.strip_prefix("option<")?.strip_suffix("[]>"))
        .ok_or_else(invalid)?;
    let id =
        key.filter(|_| !matches!(prop, "users" | "points") && attrs.iter().all(|a| a.name != "id"));
    let fields = attrs
        .into_iter()
        .map(|a| {
            let optional = defaults
                .get(&(record.to_owned(), a.name.clone()))
                .is_some_and(|d| d.optional);
            let value = if optional {
                Expr::Call(
                    contract_types::BUILTIN_SOME.into(),
                    vec![a.value].into(),
                    a.span,
                )
            } else {
                a.value
            };
            Expr::NamedArg(a.name, Box::new(value), a.span)
        })
        .chain(id.map(|key| Expr::NamedArg("id".into(), Box::new(key.clone()), key.span())))
        .collect();
    Ok((prop, Expr::Call(record.into(), fields, span)))
}
