//! The extension that draws the `widgets` and `live_activities` of app.json (LLP 1126.000).
use super::*;
use contract::snapshot::{
    compile_drawn, row_lists, timelines, Declaration, Entry, RowList, Timeline,
};
use exact_apple_stamp::plist::{Entitlements, PlistOptions};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;

#[path = "mac.rs"]
pub mod mac;

/// The first iOS whose widgets have a container background. An older iPhone runs the app alone.
const MINIMUM_OS: &str = "17.0";

type Entries = std::collections::BTreeMap<String, Entry>;

/// The build calls this once before the app's link, which takes minutes.
pub(crate) fn entries(app_dir: &Path, manifest: &contract::Manifest) -> Result<Entries> {
    compile_drawn(app_dir, manifest)
        .map_err(|errors| Failure::check(contract::format_compile_errors(&errors)))
}

/// The table of the `live_activities`, or nothing for an app without one.
fn activities(entries: &Entries) -> String {
    let mut rows = String::new();
    for (kind, entry) in entries {
        if let Declaration::Activity(_) = entry.declaration {
            let shape = contract::snapshot::shape_digest(&entry.plan);
            let shown = entry.public;
            let viewport =
                entry.plan.resources.iter().any(|resource| {
                    entry.plan.str(resource.name) == contract::snapshot::VIEWPORT_SLOT
                });
            let _ = writeln!(
                rows,
                "  {kind:?}: DeclaredActivity(shape: {shape:?}, shown: {shown:?}, viewport: {viewport}),"
            );
        }
    }
    return_if!(rows.is_empty() => rows);
    format!("let declaredActivities: [String: DeclaredActivity] = [\n{rows}]\n")
}

/// How the extension answers a widget's `refresh` function.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RefreshLink {
    /// Emit an inline nil stub so `WidgetProvider` reads only App Group `saved()`.
    None,
    /// Caller supplies `refreshWidget(_:at:)` (macOS `app.ts` or macOS nil stub).
    External,
    /// Link the app's compiled library directly into the extension.
    Library { http: bool },
    /// Link both compiled app code and `app.ts` refreshes; caller dispatches by widget kind.
    Mixed { http: bool },
}

/// Widget kinds in `entries` whose `refresh` source is exported by compiled app code.
pub(in crate::build) fn library_refreshes(
    app_dir: &Path,
    entries: &Entries,
    host: app_code::Host,
) -> Result<Vec<String>> {
    if app_code::detect_all_for(app_dir, host)
        .map_err(Failure::check)?
        .is_empty()
    {
        return Ok(Vec::new());
    }
    let exported = app_code::sources(app_dir, host).map_err(Failure::check)?;
    Ok(entries
        .iter()
        .filter_map(|(kind, entry)| match &entry.declaration {
            Declaration::Widget(widget)
                if exported.iter().any(|source| source == &widget.refresh) =>
            {
                Some(kind.clone())
            }
            _ => None,
        })
        .collect())
}

fn write_refreshes(resources: &Path, entries: &Entries, kinds: &[String]) -> Result<()> {
    for kind in kinds {
        let mut snapshot = format!("{kind}\0").into_bytes();
        snapshot.extend(entries[kind].plan.encode());
        fs::write(resources.join(format!("{kind}.refresh")), snapshot)?;
    }
    Ok(())
}

/// The `WidgetBundle` that names each entry of app.json.
fn bundle(
    widgets: &[&contract::Widget],
    kinds: &[contract::EntityKind],
    activities: &str,
    watch_families: bool,
) -> String {
    let hidden = exact_scene::state::HIDDEN;
    let mut swift =
        format!("import SwiftUI\nimport WidgetKit\nlet hiddenState: UInt32 = {hidden}\n");
    if chooses(widgets) {
        swift += "import AppIntents\n";
    } else {
        swift += "struct WidgetSelection { func apply(_ session: UnsafeMutableRawPointer) -> Bool { true } }\n";
    }
    for kind in kinds {
        swift += &choices::entity(kind, widgets);
    }
    for (index, widget) in widgets.iter().enumerate() {
        let words = || widget.words();
        let name = widget.title.clone().unwrap_or_else(words);
        let description = widget.description.clone().unwrap_or_else(words);
        let list = if watch_families {
            &widget.watch_families
        } else {
            &widget.families
        };
        let families = list.iter().map(|family| format!(".{family}"));
        let families = families.collect::<Vec<_>>().join(", ");
        let kind = &widget.kind;
        let source = if let Some(configuration) = &widget.configuration {
            swift += &choices::swift(widget, configuration, kinds);
            let intent = choices::intent(widget);
            format!("AppIntentConfiguration(kind: {kind:?}, intent: {intent}.self, provider: ChoicesProvider<{intent}>(kind: {kind:?}))")
        } else {
            format!("StaticConfiguration(kind: {kind:?}, provider: WidgetProvider(kind: {kind:?}))")
        };
        let _ = write!(
            swift,
            "private struct Widget{index}: Widget {{\n\
             \x20 var body: some WidgetConfiguration {{\n\
             \x20   {source} {{\n\
             \x20     WidgetContent(entry: $0)\n\
             \x20   }}.declared({}, {}, [{families}])\n\
             \x20 }}\n\
             }}\n",
            literal(&name),
            literal(&description),
        );
    }
    // A bundle takes at most ten widgets, or bundles of widgets.
    let groups: Vec<_> = (0..widgets.len()).collect();
    let mut body = String::new();
    for (index, group) in groups.chunks(10).enumerate() {
        let rows: String = group.iter().map(|i| format!("    Widget{i}()\n")).collect();
        let _ = write!(
            swift,
            "private struct Group{index}: WidgetBundle {{\n\x20 var body: some Widget {{\n{rows}\x20 }}\n}}\n"
        );
        let _ = writeln!(body, "    Group{index}().body");
    }
    if !activities.is_empty() {
        body += "    ActivityWidget()\n";
        swift += activities;
    }
    let _ = write!(
        swift,
        "@main struct {NAME}: WidgetBundle {{\n\x20 var body: some Widget {{\n{body}\x20 }}\n}}\n"
    );
    swift
}

/// Whether an activity has buttons.
fn presses(entries: &Entries) -> bool {
    entries
        .values()
        .any(|entry| matches!(&entry.declaration, Declaration::Activity(a) if a.press.is_some()))
}

fn widgets(entries: &Entries) -> Vec<&contract::Widget> {
    entries
        .values()
        .filter_map(|entry| match &entry.declaration {
            Declaration::Widget(widget) => Some(widget),
            _ => None,
        })
        .collect()
}

/// Whether the Edit Widget sheet of a widget has a row.
fn chooses(widgets: &[&contract::Widget]) -> bool {
    widgets.iter().any(|widget| widget.configuration.is_some())
}

/// A Swift string literal. The manifest admits no control character in a label.
pub(super) fn literal(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// A session opens a plan that names no entry. The file has the entry's name.
fn plan(entry: &Entry) -> Vec<u8> {
    let mut plan = entry.plan.clone();
    plan.snapshot_entry.clear();
    plan.snapshot_refresh = None;
    plan.activity_slots.clear();
    plan.encode()
}

fn write_plans(resources: &Path, entries: &Entries) -> Result<()> {
    fs::create_dir_all(resources)?;
    for (kind, entry) in entries {
        fs::write(resources.join(format!("{kind}.plan")), plan(entry))?;
    }
    Ok(())
}

/// The files the app saves in its App Group, the widgets that read them and the values to save.
pub(in crate::build) fn app_swift(
    entries: &Entries,
    manifest: &contract::Manifest,
    widgets: &[contract::Widget],
    plan: &exact_plan::Plan,
) -> Result<String> {
    let (rows, offered) = saved_values(entries, manifest, plan)?;
    Ok(values_swift(widgets, rows, offered))
}

fn saved_values(
    entries: &Entries,
    manifest: &contract::Manifest,
    plan: &exact_plan::Plan,
) -> Result<(Vec<Timeline>, Vec<RowList>)> {
    let refused = |errors: Vec<_>| Failure::check(contract::format_compile_errors(&errors));
    let rows = timelines(entries, plan).map_err(refused)?;
    let offered = row_lists(manifest, plan).map_err(refused)?;
    Ok((rows, offered))
}

fn values_swift(
    widgets: &[contract::Widget],
    rows: Vec<Timeline>,
    offered: Vec<RowList>,
) -> String {
    let mut swift =
        String::from("let widgetValues: [(file: String, kinds: [String], names: String)] = [\n");
    for row in rows {
        let names = [vec![row.value], row.resources].concat().join("\0");
        let kind = row.kind;
        let _ = writeln!(swift, "  (\"{kind}.values\", [{kind:?}], {names:?}),");
    }
    for row in offered {
        let names = [vec![row.value], row.resources].concat().join("\0");
        let kinds = widgets.iter().filter(|widget| widget.offers(&row.kind));
        let kinds: Vec<_> = kinds.map(|widget| &widget.kind).collect();
        let _ = writeln!(swift, "  (\"{}.rows\", {kinds:?}, {names:?}),", row.kind);
    }
    swift += "]\n";
    swift
}

/// The name of each widget and Live Activity in the list that an update is compared with (LLP 1126.000 D13). The digest
/// covers what the binary alone holds: the entry of app.json, the drawing, and the names that the
/// app saves the values by.
pub(crate) fn digests(
    app_dir: &Path,
    manifest: &contract::Manifest,
    app: &exact_plan::Plan,
) -> Result<Vec<String>> {
    use exact_delivery::{IOS_ACTIVITY, IOS_WIDGET};
    let keys = [("widgets", IOS_WIDGET), ("live_activities", IOS_ACTIVITY)];
    return_if!(keys.iter().all(|(key, _)| manifest.json[key].get(0).is_none()) => Ok(Vec::new()));
    let manifest = crate::build::activities::for_plan(manifest, app, false);
    let entries = entries(app_dir, &manifest)?;
    let refused = |errors: Vec<_>| Failure::check(contract::format_compile_errors(&errors));
    let saved = timelines(&entries, app).map_err(refused)?;
    let widgets = manifest.widgets()?;
    let kinds = manifest.entity_kinds(&widgets)?;
    let lists = row_lists(&manifest, app).map_err(refused)?;
    let declared = keys.iter().flat_map(|(key, name)| {
        let rows = manifest.json[key].as_array().into_iter().flatten();
        rows.map(move |widget| (name, widget))
    });
    let names = declared.filter_map(|(name, widget)| {
        let kind = widget["kind"].as_str()?;
        let saved = saved.iter().find(|row| row.kind == kind);
        let saved = saved.map(|row| (&row.value, &row.resources));
        // Without a row of the app the digest is that of an entry alone.
        let mut binary = vec![json!(widget), json!(saved)];
        let widget = widgets.iter().find(|widget| widget.kind == kind);
        for (kind, list) in kinds.iter().zip(&lists) {
            if widget.is_some_and(|widget| widget.offers(&kind.kind)) {
                let words = (&kind.kind, &kind.title, &kind.within);
                binary.push(json!([words, list.value, list.resources]));
            }
        }
        let mut digest = Sha256::new_with_prefix(json!(binary).to_string());
        digest.update(plan(entries.get(kind)?));
        let digest = digest.finalize();
        Some(format!("{name}{kind}#{digest:x}"))
    });
    Ok(names.collect())
}

/// Write the generated sources to `work`, and compile them with the extension's own.
#[allow(clippy::too_many_arguments)]
fn module(
    work: &Path,
    entries: &Entries,
    kinds: &[contract::EntityKind],
    sdk_name: &str,
    sdk: &str,
    triple: &str,
    watch_families: bool,
    refresh: RefreshLink,
) -> Result<(Vec<String>, bool)> {
    fs::create_dir_all(work)?;
    let (header, scene) = scene_headers(false, false, true, true, true, false);
    fs::write(work.join("Scene.h"), header)?;
    fs::write(work.join("Scene.swift"), scene)?;
    let widgets = widgets(entries);
    let activities = if watch_families {
        String::new()
    } else {
        activities(entries)
    };
    let presses = !watch_families && presses(entries);
    let mut bundle = bundle(&widgets, kinds, &activities, watch_families);
    if refresh == RefreshLink::None {
        bundle +=
            "@inline(__always) func refreshWidget(_: String, at _: Date) -> String? { nil }\n";
    }
    if presses {
        let _ = writeln!(bundle, "let pressPath = {:?}", contract::snapshot::PRESS);
    } else {
        bundle += r#"struct WidgetTarget: Sendable {
  let link: URL?
  init(_ address: String?) { link = address.flatMap { URL(string: "exact3://" + $0) } }
}
"#;
    }
    if !activities.is_empty() && !presses {
        bundle += "func activityButtons(_: [WidgetItem], _: String, _: String) -> some View { EmptyView() }\n";
    }
    let progress = entries
        .values()
        .any(|entry| exact_core_link::plan_uses_android_progress(&entry.plan));
    if !progress {
        bundle += r#"struct WidgetProgress: Sendable {
  var accent: WidgetColour? { nil }
  init(_ session: UnsafeMutableRawPointer, _ node: UInt32, _ value: UInt32) {}
  func draw(_ item: WidgetItem) -> EmptyView { EmptyView() }
}
"#;
    }
    fs::write(work.join("Declared.swift"), bundle)?;

    let mut args = strings(&["--sdk", sdk_name]);
    args.extend(swift_link::optimized_module(NAME, "6", sdk, triple));
    args.push("-I".into());
    args.push(work.display().to_string());
    let bridge = match refresh {
        RefreshLink::Library { http } | RefreshLink::Mixed { http } => {
            let mut declarations = fs::read_to_string(root().join("apple/include/Session.h"))?;
            declarations.push_str(app_code::WIDGET_LIBRARY_HEADER);
            if http {
                declarations.push_str(app_code::WIDGET_LIBRARY_HTTP_HEADER);
                declarations.push_str(http_links::LIBRARY_HTTP_HEADER);
            }
            let path = work.join("Widget.h");
            fs::write(&path, declarations)?;
            path
        }
        RefreshLink::None | RefreshLink::External => root().join("apple/include/Session.h"),
    };
    args.push("-import-objc-header".into());
    args.push(bridge.display().to_string());
    for name in ["WidgetDriver", "WidgetProvider", "WidgetText", "WidgetView"] {
        let file = root().join(format!("apple/widget/{name}.swift"));
        args.push(file.display().to_string());
    }
    let mut optional = Vec::new();
    if progress {
        optional.push("widget/WidgetProgress");
    }
    if let RefreshLink::Library { http } | RefreshLink::Mixed { http } = refresh {
        optional.push("widget/WidgetLibraryRefresh");
        if matches!(refresh, RefreshLink::Mixed { .. }) {
            args.extend(strings(&["-D", "EXACT_WIDGET_MIXED_REFRESH"]));
        }
        if http {
            args.extend(strings(&["-D", "EXACT_WIDGET_LIBRARY_HTTP"]));
            optional.push("native-views/LibraryHttp");
            optional.push("transport/RequestProof");
        }
    }
    let choices = chooses(&widgets);
    if choices {
        optional.push("widget/WidgetChoices");
    }
    if !kinds.is_empty() {
        optional.push("widget/WidgetRows");
    }
    if !activities.is_empty() {
        optional.extend(["activities/Attributes", "widget/ActivityView"]);
    }
    if presses {
        optional.extend(["activities/Press", "widget/ActivityPress"]);
    }
    for name in optional {
        let file = root().join(format!("apple/{name}.swift"));
        args.push(file.display().to_string());
    }
    for name in ["Scene.swift", "Declared.swift"] {
        args.push(work.join(name).display().to_string());
    }
    Ok((args, choices))
}

/// The session library that lays the widgets out. An activity's state arrives as JSON.
fn session(simulator: bool, activities: bool, app_code: bool, app_http: bool) -> Result<PathBuf> {
    let target = catalogue::target(simulator);
    let base = Path::new("target/skelios");
    let mut flags = Vec::new();
    let mut dir = "target/skelios/rust-widget".to_owned();
    if activities {
        dir += "-activities";
        flags.extend(["--cfg", "exact_activities"]);
    }
    if app_code {
        dir += "-app";
        flags.extend(["--cfg", "exact_app_library"]);
        if app_http {
            dir += "-http";
            flags.extend(["--cfg", "exact_app_http"]);
        }
    }
    let mut args = rust_archive_in(target, &dir, "exact-apple-session");
    catalogue_flags(&mut flags, "rust-native", true);
    flags.extend_from_slice(release_size_flags(target, false));
    push_rustflags(&mut args, &flags);
    push_own_std(&mut args, target, false);
    args.push("--message-format=json-render-diagnostics".into());
    let cargo = catalogue::device_cargo(&root(), base, &mut args)?;
    core_product::run_archive(cargo, &args, "exact_apple_session")
}

/// The watchOS session library for the watch widget extension.
pub(crate) fn watch_session(simulator: bool, app_code: bool, app_http: bool) -> Result<PathBuf> {
    let target = if simulator {
        "aarch64-apple-watchos-sim"
    } else {
        "aarch64-apple-watchos"
    };
    let base = Path::new("target/skelios");
    let mut flags = Vec::new();
    let mut dir = "target/skelios/rust-watch-widget".to_owned();
    if app_code {
        dir += "-app";
        flags.extend(["--cfg", "exact_app_library"]);
        if app_http {
            dir += "-http";
            flags.extend(["--cfg", "exact_app_http"]);
        }
    }
    flags.extend(["--cfg", "exact_canvas_images", "--cfg", "exact_typography"]);
    let mut args = rust_archive_in(target, &dir, "exact-apple-session");
    push_rustflags(&mut args, &flags);
    args.push("--message-format=json-render-diagnostics".into());
    let mut cargo = catalogue::device_cargo(&root(), base, &mut args)?;
    cargo.env("WATCHOS_DEPLOYMENT_TARGET", "26.0");
    core_product::run_archive(cargo, &args, "exact_apple_session")
}

pub(in crate::build) fn options(
    manifest: &contract::Manifest,
    opts: &PlistOptions,
) -> Option<PlistOptions> {
    if manifest.json["widgets"].get(0).is_none()
        && manifest.json["live_activities"].get(0).is_none()
    {
        return None;
    }
    let mut opts = opts.clone();
    let major = opts
        .minimum_os
        .split('.')
        .next()
        .and_then(|s| s.parse::<u32>().ok());
    if major.is_none_or(|version| version < 17) {
        opts.minimum_os = MINIMUM_OS.into();
    }
    Some(opts)
}

pub(super) fn package(
    ctx: &SwiftLinkInputs<'_>,
    opts: &PlistOptions,
    app: &Entitlements,
) -> Result<()> {
    let Some(opts) = options(ctx.manifest, opts) else {
        return Ok(());
    };
    let entries = entries(ctx.app_dir, ctx.manifest)?;
    let refreshes = library_refreshes(ctx.app_dir, &entries, app_code::Host::Ios)?;
    let has_library = !refreshes.is_empty();
    let app_http = has_library && app_code::sends(&ctx.manifest.json);
    if has_library {
        exact_library_build::grants(&ctx.manifest.json).map_err(Failure::check)?;
    }
    let extension = ctx.bundle.join(EXTENSION);
    let minimum_os = opts.minimum_os.as_str();
    let info = extension_info(&opts, ctx.options.simulator);
    publication::prepare_extension(&extension, &info)?;
    write_plans(&extension, &entries)?;
    write_refreshes(&extension, &entries, &refreshes)?;

    let work = ctx.out.join("widgets");
    let triple = ctx.triple.replace(ctx.minimum_os, minimum_os);
    let kinds = ctx.manifest.entity_kinds(&ctx.manifest.widgets()?)?;
    let refresh_link = if has_library {
        RefreshLink::Library { http: app_http }
    } else {
        RefreshLink::None
    };
    let (mut args, choices) = module(
        &work,
        &entries,
        &kinds,
        ctx.sdk_name,
        ctx.sdk,
        &triple,
        false,
        refresh_link,
    )?;
    let presses = presses(&entries);
    let session = session(
        ctx.options.simulator,
        ctx.manifest.json["live_activities"].get(0).is_some(),
        has_library,
        app_http,
    )?;
    args.push(session.display().to_string());
    if has_library {
        let code = app_code::Build {
            app: ctx.app_dir,
            manifest: &ctx.manifest.json,
            work: ctx.out.join("app-code"),
            target: catalogue::target(ctx.options.simulator),
            minimum: minimum_os,
            plan: None,
        };
        let (objects, flags) = code
            .objects_with_flags(!ctx.options.development)
            .map_err(Failure::check)?;
        args.extend(objects.iter().map(|path| path.display().to_string()));
        args.extend(flags);
    }
    if choices || presses {
        fs::write(ctx.out.join("protocols.json"), INTENTS)?;
        collect(ctx, &mut args, "widget");
    }
    let executable = extension.join(NAME);
    args.extend(strings(&["-Xlinker", "-dead_strip", "-o"]));
    args.push(executable.display().to_string());
    let sections = swift_link::link_extension(
        &mut args,
        &extension,
        ctx.options.simulator,
        &app.widget_extension(ctx.manifest),
    )?;
    run_swift(&args, ctx.swift_cache_root)?;
    sections.remove()?;
    if choices || presses {
        let system = (minimum_os, triple.as_str());
        let mut intents = vec![work.join("Declared.swift")];
        if presses {
            intents.push(root().join("apple/activities/Press.swift"));
        }
        extract(ctx, system, &extension, NAME, "widget", &intents)?;
    }
    publication::finish_extension(&extension, &executable, ctx.options.simulator)
}

/// Filter `manifest` to widgets declaring `watchFamilies`, returning `None` when the app has none.
pub(in crate::build) fn watch_manifest(
    manifest: &contract::Manifest,
) -> Option<contract::Manifest> {
    let mut filtered = manifest.clone();
    let widgets = filtered.json.get_mut("widgets")?.as_array_mut()?;
    widgets.retain(|w| {
        w.get("watchFamilies")
            .and_then(serde_json::Value::as_array)
            .is_some_and(|list| !list.is_empty())
    });
    if widgets.is_empty() {
        return None;
    }
    let object = filtered.json.as_object_mut()?;
    object.remove("live_activities");
    object.remove("watch");
    Some(filtered)
}

/// Embed `PlugIns/ExactWidgets.appex` inside the watch companion app when any widget declares
/// `watchFamilies` (LLP 1126.001, LLP 1279 step 4).
#[allow(clippy::too_many_arguments)]
pub(in crate::build) fn package_watch(
    app_dir: &Path,
    manifest: &contract::Manifest,
    watch_bundle: &Path,
    phone: &PlistOptions,
    phone_entitlements: &Entitlements,
    simulator: bool,
    sdk_name: &str,
    platform_name: &str,
    sdk: &str,
    triple: &str,
    minimum_os: &str,
    work: &Path,
    swift_cache_root: &Path,
    app_code: Option<(&[PathBuf], &[String])>,
) -> Result<()> {
    let Some(filtered) = watch_manifest(manifest) else {
        return Ok(());
    };
    let entries = entries(app_dir, &filtered)?;
    let refreshes = library_refreshes(app_dir, &entries, app_code::Host::Watchos)?;
    let has_library = !refreshes.is_empty();
    let app_http = has_library && app_code::sends(&manifest.json);
    if has_library {
        exact_library_build::grants(&manifest.json).map_err(Failure::check)?;
    }

    let watch_id = manifest.watch_bundle_id(&phone.bundle_id);
    let mut info = json!({
        "CFBundleIdentifier": format!("{watch_id}.widgets"),
        "CFBundleName": NAME,
        "CFBundleDisplayName": phone.display_name.as_ref().unwrap_or(&phone.bundle_name),
        "CFBundlePackageType": "XPC!",
        "CFBundleExecutable": NAME,
        "CFBundleShortVersionString": phone.short_version,
        "CFBundleVersion": phone.build_version,
        "CFBundleSupportedPlatforms": [platform_name],
        "DTPlatformName": sdk_name,
        "MinimumOSVersion": minimum_os,
        "UIDeviceFamily": [4],
        "NSExtension": {"NSExtensionPointIdentifier": "com.apple.widgetkit-extension"},
    });
    if !simulator {
        info["UIRequiredDeviceCapabilities"] = json!(["arm64"]);
    }
    publication::declare_languages(&mut info, phone);

    let extension = watch_bundle.join(EXTENSION);
    publication::prepare_extension(&extension, &info)?;
    write_plans(&extension, &entries)?;
    write_refreshes(&extension, &entries, &refreshes)?;

    let widget_work = work.join("watch-widgets");
    let kinds = filtered.entity_kinds(&filtered.widgets()?)?;
    let refresh_link = if has_library {
        RefreshLink::Library { http: app_http }
    } else {
        RefreshLink::None
    };
    let (mut args, choices) = module(
        &widget_work,
        &entries,
        &kinds,
        sdk_name,
        sdk,
        triple,
        true,
        refresh_link,
    )?;
    let session = watch_session(simulator, has_library, app_http)?;
    args.push(session.display().to_string());
    if has_library {
        let (objects, flags) =
            app_code.ok_or("missing compiled app code objects for watch widget extension")?;
        args.extend(objects.iter().map(|path| path.display().to_string()));
        args.extend(flags.iter().cloned());
    }
    if choices {
        fs::write(widget_work.join("protocols.json"), INTENTS)?;
        collect_values(&widget_work, &mut args, "widget", "protocols.json");
    }
    let executable = extension.join(NAME);
    args.extend(strings(&["-Xlinker", "-dead_strip", "-o"]));
    args.push(executable.display().to_string());
    let sections = swift_link::link_extension(
        &mut args,
        &extension,
        simulator,
        &phone_entitlements.watch_widget_extension(manifest),
    )?;
    run_swift(&args, swift_cache_root)?;
    sections.remove()?;
    if choices {
        IntentTarget {
            out: &widget_work,
            sdk,
            platform: "watchOS",
            minimum_os,
            triple,
            bundle: &extension,
            executable: None,
        }
        .write(NAME, "widget", &[widget_work.join("Declared.swift")])?;
    }
    publication::finish_extension(&extension, &executable, simulator)
}

#[cfg(test)]
#[path = "declared_tests.rs"]
mod tests;
