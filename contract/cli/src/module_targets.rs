//! Target admission for the exact declaration recorded by the compiler.

use crate::{
    map::SurfaceCalls,
    plan_digest, resolve,
    sources::{name_error, Sources},
    CompileError, Origin, SourceMap,
};
use contract_syntax::Span;
use exact_core_plan::clipboard_identity::{PACKAGE_ID as CLIPBOARD, WRITE_TEXT};
use exact_kernel_style::PropId;
use exact_module_schema::local;
use exact_plan::{Opcode, Plan, StrId};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

mod compiled;
mod refusals;
mod web_provider;
use compiled::{compiled_calls, compiled_events, declares_call, declares_event};
pub use refusals::*;
use web_provider::select_web_provider;
pub(crate) use web_provider::source_web_providers;

/// Targets accepted by the Contract build command.
pub const MODULE_TARGETS: &[&str] = &["ios", "macos", "tvos", "android", "web", "linux", "windows"];

pub(crate) fn name_operation_in_refusal(package: &str, slice: &str) -> bool {
    matches!(
        (package, slice),
        (local::NOTIFICATIONS, "badge" | "push")
            | ("local/documents", "android")
            | ("local/speech-synthesis", "ios")
    )
}

struct ModuleName<'a> {
    source: &'a str,
    declared: &'a str,
}

fn reached(plan: &Plan) -> impl Iterator<Item = (&str, ModuleName<'_>, &str, &str)> {
    let calls = plan.modules.iter().filter_map(|row| {
        // Legacy declarations can set substitutes, but cannot set this request mode.
        let schema = plan.str(row.request).strip_prefix("schema:")?;
        let (slice, digest) = schema.split_once(':')?;
        let name = ModuleName {
            source: plan.str(plan.source(row.source).name),
            declared: plan.str(row.declared),
        };
        let package = local::provider_interface(plan.str(row.package));
        Some((package, name, slice, digest))
    });
    calls.chain(plan.views.iter().filter_map(|view| {
        let provider = plan.str(view.package);
        let extension = plan.str(view.extension);
        let (slice, digest) = match provider {
            local::MAPS_PROVIDER => (
                "core",
                extension.strip_prefix(local::maps::Level::from_extension(extension).prefix()),
            ),
            _ => {
                let view = local::standard_view(provider)?;
                (view.slice, view.digest(extension))
            }
        };
        let tag = if provider == local::MEDIA_PROVIDER {
            local::media::VIEW
        } else {
            plan.str(view.tag)
        };
        Some((
            local::provider_interface(provider),
            ModuleName {
                source: tag,
                declared: tag,
            },
            slice,
            digest.unwrap_or_default(),
        ))
    }))
}

/// Sorted, deduplicated package and slice identities used by a plan.
pub fn reached_module_slices(plan: &Plan) -> Vec<(String, String)> {
    reached(plan)
        .map(|(pkg, _, slice, _)| (pkg.into(), slice.into()))
        .chain(plan.views.iter().filter_map(|view| {
            let pkg = plan.str(view.package);
            local::provider_interface(pkg)
                .starts_with("local/")
                .then(|| (pkg.into(), "core".into()))
        }))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// The sources of a plan whose calls open a screen of the system, which only a press can do.
pub fn presenting_sources(plan: &Plan, map: &SourceMap) -> BTreeSet<String> {
    let sources = map.parts().1;
    reached(plan)
        .filter(|(_, name, _, digest)| {
            let declaration = declaration_text(sources, digest)
                .and_then(|text| serde_json::from_str::<Value>(text).ok());
            declaration.is_some_and(|d| {
                let mut operations = d["operations"].as_array().into_iter().flatten();
                operations.any(|op| op["name"] == name.declared && op["activation"] == true)
            })
        })
        .map(|(_, name, _, _)| name.source.into())
        .collect()
}

impl SourceMap {
    /// Project only the settings required by the compiled slices and their web target.
    pub fn web_module_config(&self, plan: &Plan, package: &str) -> Result<Option<Value>, String> {
        let (manifest, _) = self
            .admitted_manifest()
            .ok_or("missing admitted manifest")?;
        let mut settings = manifest.json["packages"][package].get("web").cloned();
        let Some(config) = manifest.json["config"][package].as_object() else {
            return Ok(settings);
        };
        let mut declarations = BTreeMap::<_, BTreeSet<_>>::new();
        for (pkg, _, slice, digest) in reached(plan) {
            if pkg == package {
                declarations.entry(digest).or_default().insert(slice);
            }
        }
        for (digest, slices) in declarations {
            let text = declaration_text(self.parts().1, digest)
                .ok_or_else(|| format!("Cannot read the compiled declaration for {package}"))?;
            let schema: crate::preflight::ModuleRequirements =
                serde_json::from_str(text).map_err(|e| e.to_string())?;
            for key in schema.web_config_keys(&slices) {
                let value = config
                    .get(key)
                    .ok_or_else(|| format!("Set {key} for {package}"))?;
                settings.get_or_insert_with(|| json!({}))[key] = value.clone();
            }
        }
        Ok(settings)
    }
}

type Location = (PathBuf, [u32; 3]);

/// Where the app imports the source of this name.
pub(crate) fn import(sources: &Sources, name: &str) -> Option<Span> {
    Some(sources.imports.iter().find(|i| i.name == name)?.span)
}

fn module_use(sources: &Sources, name: &str) -> Option<Location> {
    let resolved = sources
        .event_names
        .iter()
        .find(|(declared, _)| declared == name)
        .map_or(name, |(_, resolved)| resolved.as_str());
    let at = import(sources, resolved)?;
    Some((sources.path(at).into(), [at.line, at.col, at.end_col]))
}

pub(crate) fn module_uses<'p>(plan: &'p Plan, map: &SourceMap) -> BTreeMap<&'p str, Location> {
    let events = plan.module_events.iter().map(|e| plan.str(e.declared));
    reached(plan)
        .map(|(_, name, _, _)| name.source)
        .chain(events)
        .filter_map(|name| Some((name, module_use(map.parts().1, name)?)))
        .collect()
}

/// Keep package-use locations beside the plan, tied to its bytes.
pub fn module_plan_map(plan: &Plan, bytes: &[u8], map: &SourceMap, full: bool) -> Option<String> {
    let uses = module_uses(plan, map);
    if uses.is_empty() {
        return full.then(|| map.json(bytes));
    }
    let mut doc = if full {
        serde_json::from_str(&map.json(bytes)).expect("compiler map is JSON")
    } else {
        json!({"digest": plan_digest(bytes)})
    };
    doc["moduleUses"] = json!(uses);
    Some(doc.to_string())
}

fn encoded_use(plan: &Plan, input: &Path) -> Option<BTreeMap<String, Location>> {
    let doc = crate::package_views::read(&input.with_extension("plan.map.json"))?;
    if doc["digest"] != plan_digest(&plan.encode()) {
        return None;
    }
    serde_json::from_value(doc["moduleUses"].clone()).ok()
}

fn declaration_text<'a>(sources: &'a Sources, digest: &str) -> Option<&'a str> {
    let index = sources.digests.iter().position(|hash| hash == digest)?;
    Some(&sources.texts[index])
}

fn declaration(pkg: &str, digest: &str, sources: Option<&Sources>, input: &Path) -> Option<Value> {
    if let Some(sources) = sources {
        return serde_json::from_str(declaration_text(sources, digest)?).ok();
    }
    // Saved source locations are for display. Resolve through the encoded
    // plan's directory and require the bytes the compiler selected.
    let dir = crate::app_root(input).ok()?;
    let resolved = resolve::resolve(pkg, &dir, &Origin::App, &dir, &mut Vec::new()).ok()?;
    let text = resolved.read(&dir).ok()?;
    (plan_digest(text.as_bytes()) == digest).then(|| serde_json::from_str(&text).ok())?
}

/// Refuse a plan that holds only what another platform shows. `chosen` is the platform whose
/// files `use … by platform` lines selected.
fn check_platform(
    plan: &Plan,
    chosen: Option<&str>,
    target: &str,
) -> Result<(), Vec<CompileError>> {
    if plan.check_page_target(target).is_ok() && chosen.is_none_or(|known| known == target) {
        return Ok(());
    }
    Err(vec![name_error(
        "page-platform-target",
        format!("This plan is for another platform. Rebuild it for {target}."),
        Span::default(),
    )])
}

/// Check the reached package declarations for the build's target.
pub fn check_plan_target(
    plan: &Plan,
    target: &str,
    map: Option<&SourceMap>,
    input: &Path,
) -> Result<(), Vec<CompileError>> {
    if let Some(error) = kept_mutation_refusal(plan, target, map) {
        return Err(vec![error]);
    }
    check_platform(plan, None, target)?;
    if map.is_none()
        && !matches!(target, "ios" | "macos")
        && exact_core_plan::native_tables::plan_uses_return_default(plan)
    {
        return Err(vec![SourceMap::return_default_error(
            target,
            Span::default(),
        )]);
    }
    if map.is_none() {
        let refused = APPLE_ONLY.iter().filter(|only| (only.used)(plan));
        if let Some(error) = refused
            .filter_map(|only| only.refusal(target, Span::default()))
            .next()
        {
            return Err(vec![error]);
        }
    }
    if map.is_none() && exact_core_plan::declares_text_language(plan) {
        if let Some(error) = text_language_refusal(target, Span::default()) {
            return Err(vec![error]);
        }
    }
    if map.is_none() {
        if let Some(error) = saved_suggestions_refusal(plan, target) {
            return Err(vec![error]);
        }
    }
    if map.is_none() && exact_core_plan::has_bottom_bar(plan) {
        if let Some(error) = bottom_bar_refusal(target, Span::default()) {
            return Err(vec![error]);
        }
    }
    if map.is_none() && exact_core_plan::scroller_style(plan) {
        if let Some(error) = scroller_style_refusal(target, Span::default()) {
            return Err(vec![error]);
        }
    }
    if map.is_none() && exact_core_plan::scroll_clip_margin(plan) {
        if let Some(error) = scroll_clip_margin_refusal(target, Span::default()) {
            return Err(vec![error]);
        }
    }
    if map.is_none() && exact_core_plan::max_zoom(plan) {
        if let Some(error) = max_zoom_refusal(target, Span::default()) {
            return Err(vec![error]);
        }
    }
    if map.is_none() && exact_core_plan::image_fade(plan) {
        if let Some(error) = image_fade_refusal(target, Span::default()) {
            return Err(vec![error]);
        }
    }
    check_target(plan, target, map.map(|m| m.parts().1), input)
}

pub(crate) fn event_target_refusal(
    plan: &Plan,
    target: &str,
    map: Option<&SourceMap>,
) -> Option<CompileError> {
    use exact_plan::EventKind::{ExactDetentChange, Pointerdowncapture};
    let event = plan
        .handlers
        .iter()
        .map(|h| h.event)
        .find(|event| match event {
            ExactDetentChange => target != "ios",
            Pointerdowncapture => !matches!(target, "web" | "ios" | "macos" | "android"),
            _ => false,
        })?;
    let span = map
        .and_then(|map| map.parts().0.binding_spans.as_ref())
        .and_then(|spans| {
            spans
                .events
                .iter()
                .find_map(|(&(_, kind), &span)| (kind == event as u32).then_some(span))
        })
        .unwrap_or_default();
    if event == Pointerdowncapture {
        return Some(name_error(
            "lower-attr-tag",
            format!(
                "`{target}` does not send `pointerdowncapture`. Handle `pointerdown` on the child."
            ),
            span,
        ));
    }
    Some(name_error("route-detent-target", format!("Remove -exact-detent-change on {target} and display the requested stop or use responsive layout."), span))
}

pub(crate) fn check_target(
    plan: &Plan,
    target: &str,
    sources: Option<&Sources>,
    input: &Path,
) -> Result<(), Vec<CompileError>> {
    if let Some(error) = visible_visits_refusal(plan, target, None) {
        return Err(vec![error]);
    }
    if let Some(error) = event_target_refusal(plan, target, None) {
        return Err(vec![error]);
    }
    if !plan.route_sheet_placements.is_empty() {
        if let Some(error) = placement_refusal(target, Span::default()) {
            return Err(vec![error]);
        }
    }
    if !plan.route_inspector_widths.is_empty() {
        if let Some(error) = inspector_width_refusal(target, Span::default()) {
            return Err(vec![error]);
        }
    }
    if !plan.route_form_widths.is_empty() {
        if let Some(error) = form_width_refusal(target, Span::default()) {
            return Err(vec![error]);
        }
    }
    if !can_read_split(target) && plan.reads_split() {
        return Err(vec![name_error(
            "route-split-target",
            Plan::SPLIT_REMEDY.into(),
            Span::default(),
        )]);
    }
    if !can_read_split(target) && plan.visits_follow_split() {
        return Err(vec![name_error(
            "route-split-target",
            Plan::VISIT_SPLIT_REMEDY.into(),
            Span::default(),
        )]);
    }
    check_target_with(plan, target, sources, input, |pkg, digest| {
        declaration(pkg, digest, sources, input)
    })
}

/// Whether a native view with this tag receives the named property.
pub fn uses_view_prop(plan: &Plan, tag: &str, prop: &str) -> bool {
    use exact_core_plan::BindingKey;
    use exact_plan::bytecode::stack::{Detail, StackTypes};
    plan.nodes.iter().any(|node| {
        let binding = |id| {
            node.bindings
                .iter()
                .map(|id| plan.binding(id))
                .find(|b| b.is_prop(id))
                .map(|b| b.expr)
        };
        let name = binding(PropId::NativeViewModuleName)
            .and_then(|code| exact_core_plan::native_tables::literal_string(plan, code));
        if name != Some(tag) {
            return false;
        }
        let Some(code) = binding(PropId::NativeViewProps) else {
            return false;
        };
        // A value expression can mention a property by name. Check the keys
        // passed to NativeProps, falling back to literals for opaque code.
        let mut found = None;
        StackTypes::<0>::default().trace(
            plan,
            &plan.code_at(code),
            |step| exact_core_link::loaded_input(plan, node.arm, step),
            |step, stack| {
                if step.op == Opcode::NativeProps {
                    found = Some(stack.iter().step_by(2).any(
                        |(_, key)| matches!(key, Detail::Literal(id) if plan.str(*id) == prop),
                    ));
                }
            },
        );
        found.unwrap_or_else(|| {
            exact_plan::bytecode::instructions(plan.code(code))
                .flatten()
                .any(|i| i.op == Opcode::Str && plan.str(StrId(i.args[0] as u32)) == prop)
        })
    })
}

pub(crate) const RESTORE_REMEDY: &str =
    "`restore` requires the web, macOS, iOS, iPadOS, Android or Linux. Use ordinary `state` for local values on this host.";

/// Whether `target` admits a root state that says `restore`.
pub(crate) fn restores(target: &str) -> bool {
    matches!(target, "web" | "ios" | "macos" | "android" | "linux")
}

fn check_target_with(
    plan: &Plan,
    target: &str,
    sources: Option<&Sources>,
    input: &Path,
    declaration: impl Fn(&str, &str) -> Option<Value>,
) -> Result<(), Vec<CompileError>> {
    if let Some(error) = kept_mutation_refusal(plan, target, None) {
        return Err(vec![error]);
    }
    if target != "ios" && plan.publishes_handoff() {
        return Err(vec![name_error(
            "route-handoff-target",
            format!("Remove handoff=true on {target} or build for iOS."),
            Span::default(),
        )]);
    }
    if plan.has_restoration_state() && !restores(target) {
        return Err(vec![name_error(
            "lower-window-restore",
            RESTORE_REMEDY.into(),
            Span::default(),
        )]);
    }
    if let Some(error) =
        reminder_refusal(plan, target).or_else(|| crate::shader::target_refusal(plan, target))
    {
        return Err(vec![error]);
    }
    if !can_select_rows(target) && exact_core_plan::lists::uses_selection(plan) {
        return Err(vec![list_selection_refusal(target, Span::default())]);
    }
    if plan.pane_slots().next().is_some() {
        let names = "`showPane`, `hidePane` and `paneHidden`";
        if let Some(error) = pane_choice_refusal(target, names, Span::default()) {
            return Err(vec![error]);
        }
    }
    if matches!(target, "android" | "web") && uses_view_prop(plan, "exact-map", "mapType") {
        let message = "`mapType` picks a MapKit look and needs iOS or macOS. On Android and the web, the style file of `styleUrl` sets the look.";
        return Err(vec![name_error(
            "contract-view-prop",
            message.into(),
            Span::default(),
        )]);
    }
    if sources.is_none() && !can_bind_dialog(target) && binds_dialog(plan) {
        return Err(vec![dialog_bind_refusal(target, Span::default())]);
    }
    let mut seen = BTreeSet::new();
    let mut reported = BTreeSet::new();
    let mut errors = Vec::new();
    if sources.is_none() && plan.params.iter().any(|p| plan.str(p.name) == "@list") {
        errors.extend(list_action_refusal(target, Span::default()));
    }
    let saved = std::cell::LazyCell::new(|| encoded_use(plan, input).unwrap_or_default());
    let at_use = |name: &str, id, message| {
        let location = match sources {
            Some(sources) => module_use(sources, name),
            None => saved.get(name).cloned(),
        };
        let (file, [line, col, end]) = location.unwrap_or_else(|| (input.into(), [0; 3]));
        let mut error = name_error(id, message, Span::at(line, col, end, 0));
        error.file = Some(file.into());
        error
    };
    if !matches!(target, "web" | "ios" | "macos") && local::hears_reminders(plan).is_some() {
        let message = format!(
            "Remove `{}` from `{}` on `{target}`. {}",
            local::NOTIFICATION_SHOW,
            local::NOTIFICATIONS,
            local::SHOW_REFUSAL
        );
        errors.push(at_use(
            local::NOTIFICATION_SHOW,
            "contract-module-target-unsupported",
            message,
        ));
    }
    let preview = plan
        .views
        .iter()
        .any(|v| plan.str(v.package) == local::MEDIA_PROVIDER);
    if !preview && matches!(target, "ios" | "android") {
        for name in [local::media::PHOTO, local::media::STILL_PHOTO] {
            if name == local::media::STILL_PHOTO && target != "android" {
                continue;
            }
            if plan.modules.iter().any(|m| {
                local::provider_interface(plan.str(m.package)) == local::media::PACKAGE_ID
                    && plan.str(m.declared) == name
            }) {
                errors.push(at_use(
                    name,
                    "contract-module-target-unsupported",
                    format!(
                        "Place a Viewfinder from @exact/media to call {name} on the active camera."
                    ),
                ));
            }
        }
    }
    // Each reached slice is checked: a package can be admitted on a target while one of
    // its slices is refused there. A package-wide finding is reported once.
    for (pkg, name, slice, digest) in
        reached(plan).filter(|(pkg, _, slice, digest)| seen.insert((*pkg, *slice, *digest)))
    {
        let (id, message) = match declaration(pkg, digest)
            .filter(|d| d["kind"] == "module-schema" && d["name"] == pkg)
        {
            Some(decl) => {
                let package_reason = decl["targetRefusals"][target].as_str();
                let slice_reason = decl["slices"][slice]["targetRefusals"][target].as_str();
                let Some(why) = package_reason.or(slice_reason) else {
                    continue;
                };
                // The loop below names each of its calls.
                if pkg == CLIPBOARD && package_reason.is_none() {
                    continue;
                }
                if package_reason.is_some() && !reported.insert((pkg, digest)) {
                    continue;
                }
                let message = if (pkg, slice) == (local::webview::PACKAGE_ID, local::webview::BROWSER) {
                    browser_refusal(target)
                } else if package_reason.is_none() && name_operation_in_refusal(pkg, slice) {
                    format!("Remove `{}` from `{pkg}` on `{target}`. {why}", name.declared)
                } else if package_reason.is_some() {
                    let names = || {
                        reached(plan)
                            .filter(|(p, _, _, d)| (*p, *d) == (pkg, digest))
                            .map(|(_, name, _, _)| name.declared)
                    };
                    let usage = package_usage(pkg, names());
                    let why = refusal_for_calls(pkg, names(), why, target);
                    format!("{usage} is not supported on `{target}`: {why}")
                } else {
                    format!("`{pkg}` slice `{slice}` is not supported on `{target}`: {why}")
                };
                ("contract-module-target-unsupported", message)
            }
            None if !reported.insert((pkg, digest)) => continue,
            None => ("contract-use-standard-unavailable", format!("cannot verify `{pkg}`'s compiled declaration; restore it or rebuild from source")),
        };
        errors.push(at_use(name.source, id, message));
    }
    // Some of these share a slice with `writeText`, which these targets have.
    for row in &plan.modules {
        let package = local::provider_interface(plan.str(row.package));
        if let Some(message) = call_refusal(package, plan.str(row.declared), target) {
            let name = plan.str(plan.source(row.source).name);
            errors.push(at_use(name, "contract-module-target-unsupported", message));
        }
    }
    for (name, message) in option_refusals(plan, target) {
        errors.push(at_use(name, "contract-module-target-unsupported", message));
    }
    errors.is_empty().then_some(()).ok_or(errors)
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct PackageStep {
    specifier: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    view: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    from_app: bool,
    /// A data import's directory below the source root, where it resolves.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    within: String,
}

impl PackageStep {
    pub(crate) fn source(specifier: &str) -> Self {
        Self {
            specifier: specifier.into(),
            view: false,
            from_app: false,
            within: String::new(),
        }
    }

    pub(crate) fn view(specifier: &str) -> Self {
        Self {
            view: true,
            ..Self::source(specifier)
        }
    }

    pub(crate) fn data(specifier: &str, within: String) -> Self {
        Self {
            from_app: true,
            within,
            ..Self::source(specifier)
        }
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct SavedPackage {
    pub(crate) name: String,
    pub(crate) digest: String,
    pub(crate) operations: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) events: BTreeSet<(String, String)>,
    pub(crate) path: Vec<PackageStep>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) implementations: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) web_provider: Option<ProviderIdentity>,
    #[serde(skip)]
    pub(crate) selected_provider: Option<Result<WebProvider, String>>,
    #[serde(skip)]
    pub(crate) owner: Option<String>,
}

#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct ProviderIdentity {
    name: String,
    digest: String,
}

#[derive(Clone, serde::Serialize)]
pub(crate) struct WebProvider {
    #[serde(flatten)]
    identity: ProviderIdentity,
    file: PathBuf,
    declaration: Value,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct SavedAdmission<T> {
    digest: String,
    role: String,
    importer: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    source_root: String,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    linked_locals: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    used_elsewhere: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    platform: Option<String>,
    packages: T,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    declarations: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text_template: Option<String>,
    #[serde(default, skip_serializing_if = "SurfaceCalls::is_empty")]
    surface_calls: SurfaceCalls,
}

/// The build-only package record for a saved plan.
pub fn package_admission_path(plan: &Path) -> PathBuf {
    let mut path = plan.as_os_str().to_os_string();
    path.push(".admission.json");
    path.into()
}

/// Encode the package roster independently of the runtime plan.
pub fn saved_package_admission(
    bytes: &[u8],
    map: &SourceMap,
    declarations: Option<String>,
    surface_calls: SurfaceCalls,
) -> String {
    let sources = map.parts().1;
    encode_admission(
        bytes,
        sources,
        "app",
        None,
        (declarations, None, surface_calls),
    )
}

/// The surface calls in the record beside a saved plan.
pub fn saved_surface_calls(plan: &Path) -> Result<SurfaceCalls, String> {
    let path = package_admission_path(plan);
    let failed = |e: &dyn std::fmt::Display| format!("cannot read {}: {e}", path.display());
    let text = std::fs::read(&path).map_err(|e| failed(&e))?;
    let saved: SavedAdmission<serde::de::IgnoredAny> =
        serde_json::from_slice(&text).map_err(|e| failed(&e))?;
    Ok(saved.surface_calls)
}

pub(crate) fn saved_entry_admission(
    plan: &Plan,
    sources: &Sources,
    role: &str,
    template: Option<String>,
) -> String {
    let extra = (None, template, SurfaceCalls::new());
    encode_admission(&plan.encode(), sources, role, Some(plan), extra)
}

/// A saved action keeps a built-in command's opcode even when it has no module row.
fn uses_clipboard_writer(plan: &Plan, package: &str) -> bool {
    if package != CLIPBOARD {
        return false;
    }
    let image = exact_core_plan::COPY_IMAGE;
    let commands = [
        exact_core_plan::builtin_clipboard_command(plan),
        plan.module_named(image).is_none().then_some(image),
    ];
    plan.actions.iter().any(|action| {
        let code = plan.read_code(plan.code(action.body)).0;
        exact_plan::bytecode::instructions(code)
            .flatten()
            .any(|op| {
                op.op == Opcode::Command
                    && plan.strings.get(op.args[0] as usize).is_some_and(|name| {
                        commands.iter().flatten().any(|command| name == *command)
                    })
            })
    })
}

#[test]
fn a_saved_copy_action_without_a_handler_needs_no_native_writer() {
    for command in [r#"copyText("tea")"#, r##"copyImage("#tea")"##] {
        let mut plan = crate::compile(&format!(
            r#"component App:
  action copy:
    {command}
  view:
    button "Copy" id="tea" press=copy
"#
        ))
        .unwrap();
        assert!(exact_core_plan::clipboard_writer_required(&plan));
        plan.handlers.clear();
        assert!(!exact_core_plan::clipboard_writer_required(&plan));
        assert!(uses_clipboard_writer(&plan, CLIPBOARD));
    }
}

fn encode_admission(
    bytes: &[u8],
    sources: &Sources,
    role: &str,
    entry: Option<&Plan>,
    (declarations, text_template, surface_calls): (Option<String>, Option<String>, SurfaceCalls),
) -> String {
    let mut packages = sources.package_admission.clone();
    if let Some(plan) = entry {
        let events: BTreeSet<_> = compiled_events(plan)
            .map(|event| (event.package, event.name))
            .collect();
        for row in &mut packages {
            row.events
                .retain(|(interface, name)| events.contains(&(interface.as_str(), name.as_str())));
            let operations: BTreeSet<_> = compiled_calls(plan)
                .filter(|call| {
                    call.schema.is_none_or(|digest| digest == row.digest)
                        && call
                            .owner
                            .as_deref()
                            .map_or(call.package == row.name, |owner| {
                                row.owner.as_deref() == Some(owner)
                            })
                })
                .map(|call| call.operation)
                .chain(row.events.iter().map(|(_, name)| name.as_str()))
                .collect();
            row.operations.retain(|name| {
                operations.contains(name.as_str())
                    || plan.views.iter().any(|view| {
                        let provider = plan.str(view.package);
                        local::provider_interface(provider) == row.name
                            && plan.str(view.tag) == local::view_tag(provider, name)
                    })
                    || (name == WRITE_TEXT && uses_clipboard_writer(plan, &row.name))
            });
        }
    }
    serde_json::to_string(&SavedAdmission {
        digest: plan_digest(bytes),
        role: role.into(),
        importer: portable_path(&sources.admission_importer),
        source_root: portable_path(&sources.admission_root),
        linked_locals: sources.linked_locals.clone(),
        used_elsewhere: sources.used_elsewhere.clone(),
        platform: sources.platform.clone(),
        packages,
        declarations,
        text_template,
        surface_calls,
    })
    .expect("package admission is serializable")
}

pub(crate) fn operation_owner(substitute: &str) -> Option<String> {
    owner_of(&serde_json::from_str::<Value>(substitute).ok()?)
}

fn owner_of(substitute: &Value) -> Option<String> {
    substitute["owner"].as_str().map(str::to_owned)
}

pub(crate) fn portable_path(path: &Path) -> String {
    path.iter()
        .map(|part| part.to_str().expect("captured source path is UTF-8"))
        .collect::<Vec<_>>()
        .join("/")
}

pub(crate) fn relative_source_root(app: &Path, source: &Path) -> Option<PathBuf> {
    let (a, b) = (app.components(), source.components());
    let shared = a.clone().zip(b.clone()).take_while(|(a, b)| a == b).count();
    if shared == 0
        || !b
            .clone()
            .skip(shared)
            .all(|part| matches!(part, std::path::Component::Normal(_)))
    {
        return None;
    }
    Some(
        a.skip(shared)
            .map(|_| std::ffi::OsStr::new(".."))
            .chain(b.skip(shared).map(|part| part.as_os_str()))
            .collect(),
    )
}

fn read_package_admission(
    plan: &Plan,
    bytes: &[u8],
    input: &Path,
    role: &str,
) -> Result<SavedAdmission<Vec<SavedPackage>>, CompileError> {
    let path = package_admission_path(input);
    let refuse = |reason: &str| {
        let mut error = name_error(
            "contract-use-declaration",
            format!("cannot verify compiled package admission: {reason}; rebuild from source"),
            Span::default(),
        );
        error.file = Some(path.clone().into());
        error
    };
    if plan
        .strings
        .iter()
        .zip(plan.strings.iter().skip(1))
        .any(|(a, b)| a == "exact.package-admission.v1" && a == b)
    {
        return Err(refuse(
            "this plan uses an obsolete package record in its runtime bytes",
        ));
    }
    let record = match std::fs::read(&path) {
        Ok(record) => record,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(refuse("the sidecar is missing"));
        }
        Err(error) => return Err(refuse(&error.to_string())),
    };
    let record: SavedAdmission<Vec<SavedPackage>> =
        serde_json::from_slice(&record).map_err(|error| refuse(&error.to_string()))?;
    if record.digest != plan_digest(bytes) {
        return Err(refuse("the sidecar belongs to different plan bytes"));
    }
    if record.role != role {
        return Err(refuse(&format!(
            "the sidecar has entry role `{}`, expected `{role}`",
            record.role
        )));
    }
    if !portable_relative(&record.importer, false)
        || !portable_relative(&record.source_root, true)
        || !record
            .packages
            .iter()
            .flat_map(|row| &row.path)
            .all(|step| portable_relative(&step.within, true))
    {
        return Err(refuse(
            "the source root or an importer directory is not portable",
        ));
    }
    Ok(record)
}

fn portable_relative(path: &str, allow_parents: bool) -> bool {
    let mut parents = allow_parents;
    path.is_empty()
        || path.split('/').all(|part| {
            if part == ".." && parents {
                return true;
            }
            parents = false;
            !matches!(part, "" | "." | "..") && !part.contains(['\\', ':', '\0'])
        })
}

/// Check a saved web plan and every plan it carries against one manifest.
pub fn admit_saved_web_plan(
    plan: &Plan,
    bytes: &[u8],
    input: &Path,
    app: &Path,
    captured: Option<crate::CapturedManifest<'_>>,
    carried: &[(String, PathBuf)],
) -> Result<(crate::Manifest, Value, String, Option<String>), Vec<CompileError>> {
    let root = app.canonicalize().map_err(|error| {
        vec![name_error(
            "contract-use-unreadable",
            format!("{}: {error}", app.display()),
            Span::default(),
        )]
    })?;
    let document = crate::Manifest::inspect_captured(&root, captured);
    let primary = saved_requirements(&root, &document, plan, bytes, input, "app")?;
    let mut entries = Vec::new();
    for (kind, path) in carried {
        let refuse = |reason: String| {
            let mut error = name_error("contract-use-declaration", reason, Span::default());
            error.file = Some(path.clone().into());
            vec![error]
        };
        let Some(role) = carried_role(&document.0, kind) else {
            return Err(refuse(format!(
                "saved entry `{kind}` is no longer declared; rebuild the bake"
            )));
        };
        let bytes = std::fs::read(path).map_err(|error| refuse(error.to_string()))?;
        let plan = if kind == crate::manifest::WATCH_KIND {
            Plan::decode(&bytes)
        } else {
            Plan::decode_snapshot(&bytes, kind)
        }
        .map_err(|error| refuse(error.to_string()))?;
        if let Some(refusal) = crate::Manifest::web_account_of(&plan, None, path) {
            return Err(vec![refusal]);
        }
        let mut sanitized = plan.clone();
        sanitized.clear_account_initials(&sanitized.resource_sources());
        if sanitized.encode() != plan.encode() {
            let mut error = name_error(
                "web-plan-account-answers",
                format!(
                    "saved entry `{kind}` carries baked answers from an account-scoped source; rebuild the bake without account answers"
                ),
                Span::default(),
            );
            error.file = Some(path.clone().into());
            return Err(vec![error]);
        }
        entries.push(saved_requirements(
            &root, &document, &plan, &bytes, path, role,
        )?);
    }
    let uses: Vec<_> = std::iter::once(&primary)
        .chain(&entries)
        .flat_map(|entry| entry.packages.iter())
        .flat_map(|package| {
            // The selected web provider's requirements apply to the operations
            // the plan reaches through its interface.
            std::iter::once(&package.requirements)
                .chain(&package.provider_requirements)
                .map(|requirements| crate::preflight::PackageUse {
                    name: &package.name,
                    metadata: Some(requirements),
                    operations: package
                        .operations
                        .iter()
                        .map(|op| (op.as_str(), None))
                        .collect(),
                })
        })
        // A saved plan has no sources to say that another target uses a package.
        .chain(
            std::iter::once(&primary)
                .chain(&entries)
                .flat_map(|entry| &entry.record.used_elsewhere)
                .filter(|name| crate::preflight::lists_package(&document.0, name))
                .map(|name| crate::preflight::PackageUse {
                    name,
                    metadata: None,
                    operations: BTreeMap::new(),
                }),
        )
        .collect();
    let carried_watch = carried
        .iter()
        .any(|(kind, _)| kind == crate::manifest::WATCH_KIND);
    let manifest = crate::sources::preflight_saved(&root, document, "web", &uses, carried_watch)
        .map_err(|errors| {
            errors
                .into_iter()
                .map(crate::PreflightDiagnostic::compile_error)
                .collect::<Vec<_>>()
        })?;
    if let Some(refusal) = crate::Manifest::web_account_of(plan, Some(&manifest.json), input) {
        return Err(vec![refusal]);
    }
    let bindings = bindings(plan, &manifest, |package| {
        primary.packages.iter().rev().find_map(|selected| {
            (selected.name == package && selected.declaration.json["kind"] == "interface")
                .then_some((&selected.declaration, selected.provider.as_ref()))
        })
    });
    let sidecar =
        serde_json::to_string(&primary.record).expect("package admission is serializable");
    Ok((manifest, bindings, sidecar, primary.record.declarations))
}

fn carried_role(manifest: &crate::Manifest, kind: &str) -> Option<&'static str> {
    if kind == crate::manifest::WATCH_KIND {
        return manifest.watch().ok().flatten().map(|_| "watch");
    }
    if manifest
        .widgets()
        .unwrap_or_default()
        .iter()
        .any(|entry| entry.kind == kind)
    {
        return Some("widget");
    }
    manifest
        .live_activities()
        .unwrap_or_default()
        .iter()
        .any(|entry| entry.kind == kind)
        .then_some("activity")
}

struct AdmittedEntry {
    record: SavedAdmission<Vec<SavedPackage>>,
    packages: Vec<AdmittedPackage>,
}

struct AdmittedPackage {
    name: String,
    declaration: SelectedDeclaration,
    requirements: crate::preflight::PackageRequirements,
    operations: BTreeSet<String>,
    provider: Option<Result<WebProvider, String>>,
    provider_requirements: Option<crate::preflight::PackageRequirements>,
}

fn saved_requirements(
    root: &Path,
    document: &crate::manifest::Inspected,
    plan: &Plan,
    bytes: &[u8],
    input: &Path,
    role: &str,
) -> Result<AdmittedEntry, Vec<CompileError>> {
    let record = read_package_admission(plan, bytes, input, role).map_err(|error| vec![error])?;
    if plan.app_id != document.0.id {
        let mut error = name_error(
            "manifest-app-id-mismatch",
            format!("saved plan names app `{}` but the selected manifest names `{}`; select its app or rebuild from source", plan.app_id, document.0.id),
            Span::default(),
        );
        error.file = Some(document.1.clone().into());
        return Err(vec![error]);
    }
    if role == "app"
        && document
            .0
            .linked_locals()
            .map(str::to_owned)
            .collect::<BTreeSet<_>>()
            != record.linked_locals
    {
        let mut error = name_error(
            "manifest-link-changed",
            "The saved plan links a different set of app-owned packages. Rebuild from source."
                .into(),
            Span::default(),
        );
        error.file = Some(document.1.clone().into());
        return Err(vec![error]);
    }
    let source_root = resolve::lexical(&root.join(&record.source_root));
    let importer = source_root.join(&record.importer);
    let selected: Vec<_> = record
        .packages
        .iter()
        .map(|row| {
            (
                row,
                resolved_declaration(&source_root, &importer, &row.path).filter(|declaration| {
                    declaration.digest == row.digest && declaration.name == row.name
                }),
            )
        })
        .collect();
    if role == "app" {
        check_platform(plan, record.platform.as_deref(), "web")?;
        let target = check_target_with(plan, "web", None, input, |pkg, digest| {
            selected.iter().find_map(|(row, declaration)| {
                let declaration = declaration.as_ref()?;
                (row.name == pkg && declaration.digest == digest).then(|| declaration.json.clone())
            })
        });
        crate::map::check_saved_host_support(plan, "web", input, target)?;
    }

    let mut packages = Vec::new();
    let mut errors = Vec::new();
    let mut declarations = crate::declaration::DeclarationFiles::default();
    let calls: Vec<_> = compiled_calls(plan).collect();
    let extensions: BTreeSet<_> = plan.package_extensions().into_values().collect();
    let mut verified = vec![false; calls.len()];
    let compiled: Vec<_> = compiled_events(plan).collect();
    let mut events: BTreeSet<_> = compiled.iter().map(|e| (e.package, e.name)).collect();
    for (row, declaration) in selected {
        let refuse = |message: String, path: &Path| {
            let mut error = name_error("contract-use-declaration", message, Span::default());
            error.file = Some(path.into());
            error
        };
        let Some(mut declaration) = declaration else {
            errors.push(refuse(
                format!(
                    "cannot verify `{}`'s compiled declaration; restore it or rebuild from source",
                    row.name
                ),
                input,
            ));
            continue;
        };
        match admission_requirements(&mut declaration, row, &mut declarations) {
            Ok(requirements) => {
                let mut operations = row.operations.clone();
                if uses_clipboard_writer(plan, &row.name) {
                    operations.insert(WRITE_TEXT.into());
                }
                let kind = declaration.json["kind"].as_str();
                let interface = match kind {
                    Some("implementation") => {
                        declaration.json["implements"]
                            .as_str()
                            .and_then(|implements| {
                                implements.rsplit_once('@').map(|(interface, _)| interface)
                            })
                    }
                    _ => Some(row.name.as_str()),
                };
                let mut provider = None;
                let mut provider_requirements = None;
                // Every entry role, and an interface the plan reaches without
                // an extension, binds the provider its build recorded.
                if kind == Some("interface") {
                    match select_web_provider(root, &document.0, &declaration, None).transpose() {
                        Ok(current)
                            if current.as_ref().map(|provider| &provider.identity)
                                == row.web_provider.as_ref() =>
                        {
                            if let Some(current) = &current {
                                match crate::preflight::PackageRequirements::provider(
                                    &current.declaration,
                                ) {
                                    Ok(requirements) => provider_requirements = Some(requirements),
                                    Err(message) => errors.push(refuse(message, &current.file)),
                                }
                            }
                            provider = current.map(Ok);
                        }
                        result => {
                            let expected = row
                                .web_provider
                                .as_ref()
                                .map_or("none", |provider| provider.name.as_str());
                            let detail = result
                                .err()
                                .map_or(String::new(), |error| format!(" ({error})"));
                            errors.push(refuse(
                                format!("cannot verify `{}`'s compiled web provider `{expected}`{detail}; restore it or rebuild from source", row.name),
                                &declaration.file,
                            ));
                        }
                    }
                }
                // The plan names an event's interface, not its declaration. Each
                // admitted declaration whose entry compiles to the same row could
                // have provided it, so each one's requirements apply.
                for event in &compiled {
                    if Some(event.package) == interface && declares_event(&declaration.json, event)
                    {
                        operations.insert(event.name.to_owned());
                    }
                }
                for (event_interface, name) in &row.events {
                    if Some(event_interface.as_str()) == interface
                        && compiled.iter().any(|event| {
                            event.package == event_interface
                                && event.name == name
                                && declares_event(&declaration.json, event)
                        })
                    {
                        events.remove(&(event_interface.as_str(), name.as_str()));
                    } else {
                        errors.push(refuse(
                            format!("cannot verify `{}`'s compiled event `{name}`; restore its declaration or rebuild from source", row.name),
                            &declaration.file,
                        ));
                    }
                }
                for (call, verified) in calls.iter().zip(&mut verified) {
                    if Some(call.package) == interface
                        && call.owner == declaration.owner
                        && call.schema
                            == (kind == Some("module-schema")).then_some(row.digest.as_str())
                        && declares_call(&declaration.json, call)
                    {
                        *verified = true;
                        operations.insert(call.operation.to_owned());
                    }
                }
                packages.push(AdmittedPackage {
                    name: row.name.clone(),
                    declaration,
                    requirements,
                    operations,
                    provider,
                    provider_requirements,
                });
            }
            Err(message) => errors.push(refuse(message, &declaration.file)),
        }
    }
    for (package, event) in events {
        let mut error = name_error(
            "contract-use-declaration",
            format!("cannot verify the compiled provider of `{package}` event `{event}`; rebuild from source"),
            Span::default(),
        );
        error.file = Some(input.into());
        errors.push(error);
    }
    for package in extensions.into_iter().map(local::provider_interface) {
        if record.packages.iter().all(|row| row.name != package) {
            let mut error = name_error(
                "contract-use-declaration",
                format!("cannot verify `{package}`'s compiled declaration; rebuild from source"),
                Span::default(),
            );
            error.file = Some(input.into());
            errors.push(error);
        }
    }
    for (call, verified) in calls.iter().zip(verified) {
        if !verified {
            let owner = call.owner.as_deref().unwrap_or(call.package);
            let mut error = name_error(
                "contract-use-declaration",
                format!(
                    "cannot verify `{owner}`'s compiled declaration for `{}`; rebuild from source",
                    call.operation
                ),
                Span::default(),
            );
            error.file = Some(input.into());
            errors.push(error);
        }
    }
    if errors.is_empty() {
        Ok(AdmittedEntry { record, packages })
    } else {
        Err(errors)
    }
}

fn admission_requirements(
    declaration: &mut SelectedDeclaration,
    row: &SavedPackage,
    files: &mut crate::declaration::DeclarationFiles,
) -> Result<crate::preflight::PackageRequirements, String> {
    use crate::preflight::{ModuleRequirements, PackageRequirements};
    match declaration.json["kind"].as_str() {
        Some("module-schema") => {
            ModuleRequirements::read(&declaration.json).map(PackageRequirements::Module)
        }
        Some("implementation") => PackageRequirements::interface(&declaration.json),
        Some("interface") => {
            let implementations = crate::declaration::endorsed(&declaration.root, files)?;
            let digests: BTreeMap<_, _> = implementations
                .iter()
                .map(|row| (row.subpath.clone(), row.digest.clone()))
                .collect();
            if digests != row.implementations {
                return Err(format!("cannot verify `{}`'s compiled implementation declaration digest; restore it or rebuild from source", row.name));
            }
            declaration.endorsed = implementations;
            PackageRequirements::interface(&declaration.json)
        }
        _ => Err(format!(
            "cannot verify `{}`'s compiled declaration; rebuild from source",
            row.name
        )),
    }
}

struct SelectedDeclaration {
    name: String,
    file: PathBuf,
    root: PathBuf,
    version: String,
    json: Value,
    digest: String,
    owner: Option<String>,
    endorsed: Vec<crate::declaration::Endorsed>,
}

fn resolved_declaration(
    app: &Path,
    importer: &Path,
    path: &[PackageStep],
) -> Option<SelectedDeclaration> {
    let mut dir = importer.to_path_buf();
    let mut origin = Origin::App;
    let mut resolved = None;
    for step in path {
        let next = if step.view {
            resolve::resolve_view(&step.specifier, app, &mut Vec::new(), true)
        } else {
            let from = if step.from_app {
                resolve::lexical(&app.join(&step.within))
            } else {
                dir.clone()
            };
            resolve::resolve_within(&step.specifier, &from, &origin, app, &mut Vec::new(), true)
        }
        .ok()?;
        dir = next.key.parent()?.to_path_buf();
        origin = next.origin.clone();
        resolved = Some(next);
    }
    let resolved = resolved?;
    let text = resolved.read(app).ok()?;
    let json: Value = serde_json::from_str(&text).ok()?;
    let (name, root, version, owner) = match resolved.origin {
        Origin::Package {
            name,
            root,
            version,
            manifest,
        } => {
            let owner = if json["kind"] == "implementation" {
                let package =
                    serde_json::from_str(&resolve::read_under(&root, &manifest).ok()?).ok()?;
                Some(
                    crate::declaration::exported_owner(&name, &root, &resolved.key, &package)
                        .ok()?,
                )
            } else {
                None
            };
            (name, root, version, owner)
        }
        Origin::Pinned(name) => (
            name,
            resolved.key.parent()?.to_path_buf(),
            String::new(),
            None,
        ),
        _ => return None,
    };
    Some(SelectedDeclaration {
        name,
        file: resolved.key,
        root,
        version,
        json,
        digest: plan_digest(text.as_bytes()),
        owner,
        endorsed: Vec::new(),
    })
}

/// The web packager's interface declarations and settings, from the compiler's
/// selected files and the manifest that admission accepted.
pub fn web_package_bindings(plan: &Plan, map: &SourceMap, manifest: &crate::Manifest) -> Value {
    let sources = map.parts().1;
    let selected = source_interfaces(sources);
    bindings(plan, manifest, |package| {
        let declaration = selected.get(package)?;
        let row = sources
            .package_admission
            .iter()
            .find(|row| row.digest == declaration.digest && row.name == package);
        Some((
            declaration,
            row.and_then(|row| row.selected_provider.as_ref()),
        ))
    })
}

fn source_interfaces(sources: &Sources) -> BTreeMap<&str, SelectedDeclaration> {
    (0..sources.origins.len())
        .filter_map(|index| source_interface(sources, index))
        .collect()
}

fn source_interface(sources: &Sources, index: usize) -> Option<(&str, SelectedDeclaration)> {
    let Origin::Package {
        name,
        root,
        version,
        ..
    } = &sources.origins[index]
    else {
        return None;
    };
    let file = &sources.paths()[index];
    if file.file_name()? != "exact.json" {
        return None;
    }
    let json: Value = serde_json::from_str(&sources.texts[index]).ok()?;
    (json["kind"] == "interface").then(|| {
        (
            name.as_str(),
            SelectedDeclaration {
                name: name.clone(),
                file: file.clone(),
                root: root.clone(),
                version: version.clone(),
                json,
                digest: sources.digests[index].clone(),
                owner: None,
                endorsed: sources.endorsed.get(&index).cloned().unwrap_or_default(),
            },
        )
    })
}

fn bindings<'a>(
    plan: &Plan,
    manifest: &crate::Manifest,
    selected: impl Fn(
        &str,
    ) -> Option<(
        &'a SelectedDeclaration,
        Option<&'a Result<WebProvider, String>>,
    )>,
) -> Value {
    let interfaces = plan
        .package_extensions()
        .into_iter()
        .filter_map(|(extension, package)| {
            let (d, provider) = selected(package)?;
            let (provider, error) = match provider {
                Some(Ok(provider)) => (Some(provider), None),
                Some(Err(error)) => (None, Some(error)),
                None => (None, None),
            };
            Some((
                extension.into(),
                json!({
                    "name": package,
                    "version": d.version,
                    "declaration": d.json,
                    "settings": manifest.json["packages"][package]["web"],
                    "provider": provider,
                    "providerError": error,
                }),
            ))
        })
        .collect();
    Value::Object(interfaces)
}
