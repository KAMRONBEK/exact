//! Link app-owned Android providers from the resolved plan (LLP 1172.008.003 D2–D3).
//! Kotlin checks the generated references against isolated provider sources.
mod account;
use crate::Result;
use exact_module_schema::{local, BundleContribution, ModuleSchema, Target, TypeRef};
use exact_pkg_device as device;
use exact_pkg_in_app_browser as browser;
use exact_pkg_location as location;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::Path;
use std::process::Command;

const RUNTIME: &str = include_str!("../../../modules/android-runtime/ExactModules.kt");
const API: &str = "package exact.android.app\n\nimport exact.android.*\n\n";

/// The Kotlin type, reader and writer for one wire value.
fn codec(t: &TypeRef, value: &str, depth: usize) -> Result<(String, String, String)> {
    use TypeRef::*;
    let scalar = |ty: &str, method: &str| {
        (
            ty.into(),
            format!("args.{method}()"),
            format!("out.{method}({value})"),
        )
    };
    let var = format!("item{depth}");
    Ok(match t {
        Unit => scalar("Unit", "unit"),
        Bool => scalar("Boolean", "boolean"),
        Int { .. } => scalar("Long", "integer"),
        Float { .. } => scalar("Double", "number"),
        Id { .. } | String { .. } => scalar("String", "text"),
        Bytes { .. } => scalar("ByteArray", "bytes"),
        Handle { .. } => return Err("Android local calls cannot encode handles".into()),
        Named { name } => (
            format!("`{name}`"),
            format!("get_{name}(args)"),
            format!("put_{name}(out, {value})"),
        ),
        Option { inner } => {
            if matches!(**inner, Option { .. }) {
                return Err("Android providers cannot distinguish nested options".into());
            }
            let (ty, read, write) = codec(inner, &var, depth + 1)?;
            (
                format!("{ty}?"),
                format!("args.option {{ {read} }}"),
                format!("out.option({value}) {{ {var} -> {write} }}"),
            )
        }
        List { item, max_len } => {
            let limit = max_len.unwrap_or(u32::MAX).min(i32::MAX as u32);
            let (ty, read, write) = codec(item, &var, depth + 1)?;
            (
                format!("List<{ty}>"),
                format!("args.list({limit}) {{ {read} }}"),
                format!("out.list({value}, {limit}) {{ {var} -> {write} }}"),
            )
        }
    })
}

/// `provider` is the package and class of a standard provider, which has its own types.
fn bindings(
    schema: &ModuleSchema,
    pkg: &str,
    provider: Option<(&str, &str)>,
) -> Result<Option<String>> {
    // Generate the whole selected slice in wire name order, including unused operations.
    fn arg(f: &exact_module_schema::FieldDecl) -> (&str, &TypeRef) {
        (&f.name, &f.ty)
    }
    let receiver = if provider.is_some() { "this" } else { pkg };
    let mut calls = BTreeMap::new();
    for op in &schema.operations {
        let args = op.args.iter().map(arg).collect();
        calls.insert(op.name.clone(), (args, &op.result, None));
    }
    for value in &schema.published_values {
        calls.insert(value.name.clone(), (Vec::new(), &value.ty, None));
    }
    for stream in &schema.streams {
        let name = &stream.name;
        let (ty, _, encode) = codec(&stream.item, "sample", 0)?;
        use exact_module_schema::StreamContract;
        let latest = matches!(stream.contract, StreamContract::LatestValue { .. });
        let call = format!("{receiver}.`{name}`(context) {{ sample: {ty} ->\n            val out = Answer()\n            {encode}\n            emit(out.finish(), {latest})\n        }}");
        calls.insert(name.clone(), (Vec::new(), &stream.item, Some(call)));
    }
    for view in &schema.views {
        let tag = local::view_tag(&schema.package_id, &view.name);
        for cmd in &view.commands {
            let mut fields: Vec<_> = cmd.args.iter().map(arg).collect();
            let pairs = fields
                .iter()
                .enumerate()
                .map(|(i, (key, _))| format!("\"{key}\" to a{i}"))
                .collect::<Vec<_>>()
                .join(", ");
            let operation = &cmd.name;
            let target = fields.len();
            let call = format!("command(\"{tag}\", a{target}, \"{operation}\", mapOf({pairs}))");
            fields.push(("target", &TypeRef::String { max_bytes: None }));
            let name = format!("{}.{}", view.name, cmd.name);
            calls.insert(name, (fields, &TypeRef::Unit, Some(call)));
        }
    }
    if calls.is_empty() {
        return Ok(None);
    }
    let mut src = format!("package {pkg}\n\nimport exact.android.ExactModuleContext\nimport exact.android.ExactCommand\nimport exact.android.app.Arguments\nimport exact.android.app.Answer\n\n");
    if let Some((package, _)) = provider {
        src.push_str(&format!("import {package}.*\n\n"));
    }
    if provider.is_some() {
        let slices: Vec<_> = schema.slices.iter().map(|s| s.name.as_str()).collect();
        for e in exact_module_schema::codegen::reachable_types(schema, &slices).enums {
            let name = &e.name;
            src.push_str(&format!(
                "private fun put_{name}(out: Answer, v: {name}) = out.text(v.wire)\n"
            ));
        }
    } else {
        for name in schema.enums.iter().map(|e| &e.name) {
            src.push_str(&format!("private fun put_{name}(out: Answer, v: String) = out.text(v)\nprivate fun get_{name}(args: Arguments) = args.text()\ninternal typealias `{name}` = String\n"));
        }
    }
    for shape in &schema.shapes {
        let name = &shape.name;
        let count = shape.fields.len();
        let mut fields = Vec::new();
        let mut read = Vec::new();
        let mut write = Vec::new();
        let mut wire_fields = shape.fields.iter().collect::<Vec<_>>();
        wire_fields.sort_by_key(|f| &f.name);
        for f in wire_fields {
            let (ty, get, put) = codec(&f.ty, &format!("v.`{}`", f.name), 0)?;
            fields.push(format!("val `{}`: {ty}", f.name));
            read.push(get);
            write.push(put);
        }
        if provider.is_none() {
            let class = if count == 0 { "class" } else { "data class" };
            src.push_str(&format!(
                "{class} `{name}`({})\nprivate fun get_{name}(args: Arguments) = args.record({count}) {{ `{name}`({}) }}\n",
                fields.join(", "), read.join(", ")
            ));
        }
        src.push_str(&format!(
            "private fun put_{name}(out: Answer, v: `{name}`) = out.record({count}) {{\n    {}\n}}\n",
            write.join("\n    ")
        ));
    }
    let owner = provider.map_or(String::new(), |(_, name)| format!("{name}."));
    src.push_str(&format!("internal suspend fun {owner}invokeExact(context: ExactModuleContext, operation: String, bytes: ByteArray, command: ExactCommand, emit: suspend (ByteArray, Boolean) -> Unit): ByteArray {{\n    val args = Arguments(bytes)\n    val out = Answer()\n    when (operation) {{\n"));
    for (name, (args, result, command)) in calls {
        let count = args.len();
        src.push_str(&format!(
            "        \"{name}\" -> {{\n            args.start({count})\n"
        ));
        let mut params = vec!["context".to_string()];
        // Contract lowers keyword arguments to one record, ordered by public field name.
        let mut wire = args.iter().enumerate().collect::<Vec<_>>();
        wire.sort_by_key(|(_, (name, _))| *name);
        for (i, (_, field)) in wire {
            let (ty, read, _) = codec(field, "", 0)?;
            src.push_str(&format!("            val a{i}: {ty} = {read}\n"));
        }
        params.extend((0..args.len()).map(|i| format!("a{i}")));
        let invoke =
            command.unwrap_or_else(|| format!("{receiver}.`{name}`({})", params.join(", ")));
        let (ty, _, put) = codec(result, "value", 0)?;
        src.push_str(&format!(
            "            args.end()\n            val value: {ty} = {invoke}\n            {put}\n        }}\n"
        ));
    }
    src.push_str(
        "        else -> error(\"Unknown local operation\")\n    }\n    return out.finish()\n}\n",
    );
    Ok(Some(src))
}

fn output(cmd: &mut Command, label: &str) -> Result<Vec<u8>> {
    let output = cmd.output().map_err(|e| format!("{label}: {e}"))?;
    if !output.status.success() {
        bail!("{label}: {}", String::from_utf8_lossy(&output.stderr));
    }
    Ok(output.stdout)
}

fn write(dir: &Path, name: &str, src: impl AsRef<[u8]>) -> Result<()> {
    fs::write(dir.join(name), src).map_err(|e| format!("staging {name}: {e}"))
}

fn kotlin_literals<'a>(values: impl IntoIterator<Item = &'a String>) -> Result<String> {
    let names = values.into_iter().map(|s| protocol::literal(s));
    Ok(names.collect::<Result<Vec<_>>>()?.join(", "))
}

fn needs_window_extensions(plan: &exact_plan::Plan) -> bool {
    use exact_plan::{bytecode::instructions, BindingKind, Opcode, StrId};

    if !plan.route_splits.is_empty() {
        return true;
    }
    let reads_fold = |id| {
        matches!(
            plan.str(plan.field(id).name),
            "devicePosture"
                | "horizontalViewportSegments"
                | "verticalViewportSegments"
                | "segments"
        )
    };
    if plan.resources.iter().any(|res| {
        plan.str(res.source) == "exactViewport" && plan.type_(res.ty).fields.iter().any(reads_fold)
    }) {
        return true;
    }

    // A style can interpolate a live value into a segment length. Follow its
    // inputs so a literal in a label alone never opts the app in.
    let mut pending: Vec<_> = plan
        .bindings
        .iter()
        .filter(|b| b.kind == BindingKind::Style)
        .map(|b| b.expr)
        .collect();
    let mut seen = HashSet::new();
    while let Some(code) = pending.pop() {
        if !seen.insert(code) {
            continue;
        }
        for ins in instructions(plan.code(code)).flatten() {
            let id = ins.args[0] as u32;
            match ins.op {
                Opcode::Str if plan.str(StrId(id)).contains("viewport-segment-") => return true,
                Opcode::LoadDerive => pending.push(plan.derives[id as usize].body),
                Opcode::LoadSlot => pending.push(plan.slots[id as usize].init),
                _ => {}
            }
        }
    }
    false
}

/// The schema of a standard provider that asks for a permission. The app must grant
/// its capability and explain the request.
fn permitted(plan: &exact_plan::Plan, id: &str, root: &Path) -> Result<(ModuleSchema, String)> {
    let mut schema = match local::provider_interface(id) {
        device::PACKAGE_ID => local::device_provider(plan, id, device::schema()),
        location::PACKAGE_ID => local::location_provider(plan, id, location::schema()),
        _ => local::recording_schema(plan, id, exact_pkg_media::schema(), Target::Android),
    }?;
    let config = crate::hybrid_verify::app_config(root)?;
    let slice = &schema.slices[0];
    let permission = slice
        .contributions
        .iter()
        .find_map(|entry| match entry {
            BundleContribution::AndroidPermission { name } => Some(name.clone()),
            _ => None,
        })
        .ok_or_else(|| format!("Missing permission declaration in {id}"))?;
    for grant in &slice.grants {
        if let exact_module_schema::GrantSpec::Capability { name } = grant {
            reject_if!(!config["grants"].as_array().is_some_and(|v| v.iter().any(|g| g == name)) =>
                "Add {name} to app.json grants for {id}");
        }
    }
    reject_if!(!config["permissions"][&permission].as_str().is_some_and(|v| !v.trim().is_empty()) =>
        "Explain {permission} in app.json permissions for {id}");
    // The app call codec represents optional fields as option values.
    for field in schema.shapes.iter_mut().flat_map(|shape| &mut shape.fields) {
        if field.optional && !matches!(field.ty, TypeRef::Option { .. }) {
            field.ty = TypeRef::Option {
                inner: Box::new(field.ty.clone()),
            };
        }
        field.optional = false;
    }
    Ok((schema, permission))
}

/// Inspect selected modules without running Gradle or publishing provider files.
pub fn check_manifests(plan: &exact_plan::Plan, app: &Path, min_sdk: u32) -> Result<()> {
    let root = app.canonicalize().map_err(|e| e.to_string())?;
    let packages = local::native_packages(plan)?;
    let routes = local::protocol_routes(&root)?;
    contract::native::check_protocol_routes(plan, &routes)?;
    let mut libraries = if packages.values().any(|id| local::app_owned(id)) {
        libraries::Libraries::for_app(&root, &routes)?
    } else {
        Default::default()
    };
    for id in packages.into_values().filter(|id| id.starts_with("local/")) {
        if let local::media::PACKAGE_ID | device::PACKAGE_ID | location::PACKAGE_ID =
            local::provider_interface(id)
        {
            permitted(plan, id, &root)?;
            continue;
        }
        if !local::app_owned(id) {
            continue;
        }
        let module = root.join("modules").join(local::slug(id)?);
        let mut schema = local::load(&root, id, Target::Android)?;
        local::check_operation_modes(plan, &schema)?;
        if let Err(error) = libraries.inspect(&root, &module, None, &mut schema, min_sdk) {
            libraries.refusals.push(error);
        }
    }
    let config = crate::hybrid_verify::app_config(app)?;
    libraries.check(&crate::hybrid_verify::hybrid_package(&config)?)
}

/// Stage a fresh directory outside the app. Publish it only after every provider passed.
pub fn stage_android_native_views(
    plan: &exact_plan::Plan,
    app: &Path,
    out: &Path,
) -> Result<usize> {
    stage_hybrid(plan, app, out).map(|(count, _)| count)
}

/// Return the API used to admit providers so the remaining build steps use the same minimum.
pub fn stage_hybrid(plan: &exact_plan::Plan, app: &Path, out: &Path) -> Result<(usize, u32)> {
    let config = crate::hybrid_verify::app_config(app)?;
    let world = crate::world_table::parse_worlds_value(&config)?;
    let min_sdk = crate::hybrid_verify::minimum_sdk(&config, world.is_some())?;
    let packages = local::native_packages(plan)?;
    let mut providers = String::new();
    let mut views = String::new();
    let mut calls = String::new();
    let mut presentations = String::new();
    let mut destroy = String::new();
    let mut sources = 0;
    let has_views = exact_core_link::plan_uses_native_views(plan);
    let routes = local::protocol_routes(app)?;
    let open_url = exact_core_link::android_open_url(plan, app, false)
        .map_err(|(key, message)| format!("{key}: {message}"))?;
    let orientation = crate::activity::orientation(app)?;
    let document = protocol::validate(plan, &routes)?;
    let has_local = packages.values().any(|id| id.starts_with("local/"));
    let has_account = plan.account_call().is_some();
    let folds = needs_window_extensions(plan);
    let needs_activity = orientation.is_some() || open_url.is_some() || folds;
    if !has_account && !has_views && !has_local && routes.is_empty() && !needs_activity {
        return Ok((0, min_sdk));
    }
    let root = app.canonicalize().map_err(|e| e.to_string())?;
    let parent = out
        .parent()
        .ok_or("missing staging parent")?
        .canonicalize()
        .map_err(|e| e.to_string())?;
    if parent.starts_with(&root) || out.symlink_metadata().is_ok() {
        return Err("Android staging requires a fresh directory outside the app".into());
    }
    let tmp = tempfile::tempdir_in(&parent).map_err(|e| e.to_string())?;
    let dir = tmp.path();
    let account = if has_account {
        sources += 1;
        account::stage(&root, plan, dir, &mut calls, &mut presentations)?
    } else {
        String::new()
    };
    let mut custom_tabs = false;
    let mut prompts = String::new();
    let mut permissions = BTreeSet::new();
    let mut held = String::new();
    let mut closes = Vec::new();
    let mut libraries = if packages.values().any(|id| local::app_owned(id)) {
        libraries::Libraries::for_app(&root, &routes)?
    } else {
        Default::default()
    };
    for (idx, (&ext, &id)) in packages.iter().enumerate() {
        if !id.starts_with("local/") {
            continue;
        }
        if local::provider_interface(id) == local::media::PACKAGE_ID {
            let (schema, permission) = permitted(plan, id, &root)?;
            let interface =
                exact_module_schema::codegen::generate_kotlin(&schema, local::media::AUDIO)?;
            write(dir, "MediaSlice.kt", &interface.content)?;
            write(dir, "ModuleRuntime.kt", RUNTIME)?;
            write(
                dir,
                "ExactMedia.kt",
                include_str!("../../../modules/packages/media/android/ExactMedia.kt"),
            )?;
            write(
                dir,
                "RecordingProvider.kt",
                include_str!("../../../modules/packages/media/android/RecordingProvider.kt"),
            )?;
            let metered = !schema.streams.is_empty();
            let class = if metered {
                write(
                    dir,
                    "RecordingLevel.kt",
                    include_str!("../../../modules/packages/media/android/RecordingLevel.kt"),
                )?;
                "MeteredRecordingProvider"
            } else {
                "RecordingProvider"
            };
            held.push_str(&format!(
                "    private val recorder = exact.modules.exact_media.{class}()\n"
            ));
            closes.push("recorder.close()");
            let provider = Some(("exact.modules.exact_media", class));
            let bindings = bindings(&schema, "exact.android.app", provider)?
                .ok_or("Missing recording operations")?;
            write(dir, "MediaBindings.kt", &bindings)?;
            sources += 5 + usize::from(metered);
            let start = local::media::START;
            presentations.push_str(&format!(
                "        \"{id}/{start}\" -> setOf(\"{permission}\")\n"
            ));
            permissions.insert(permission);
            calls.push_str(&format!("        \"{id}\" -> recorder.invokeExact(context, operation, arguments, command) {{ bytes, latest -> emitSample(context, bytes, latest) }}\n"));
            continue;
        }
        if local::provider_interface(id) == device::PACKAGE_ID {
            let (schema, permission) = permitted(plan, id, &root)?;
            // The permission is granted at install, so no call asks for it.
            permissions.insert(permission);
            let interface = exact_module_schema::codegen::generate_kotlin(&schema, device::CORE)?;
            write(dir, "DeviceSlice.kt", &interface.content)?;
            write(dir, "ModuleRuntime.kt", RUNTIME)?;
            for (name, source) in device::ANDROID_SOURCES {
                write(dir, name, source)?;
            }
            held.push_str("    private val device = exact.modules.exact_device.DeviceProvider()\n");
            closes.push("device.close()");
            let provider = Some(("exact.modules.exact_device", "DeviceProvider"));
            let bindings = bindings(&schema, "exact.android.app", provider)?
                .ok_or("Missing device operations")?;
            write(dir, "DeviceBindings.kt", &bindings)?;
            sources += 5;
            calls.push_str(&format!("        \"{id}\" -> device.invokeExact(context, operation, arguments, command) {{ bytes, latest -> emitSample(context, bytes, latest) }}\n"));
            continue;
        }
        let (schema, pkg, approved) = if local::provider_interface(id) == browser::PACKAGE_ID {
            let schema = local::browser_provider(plan, id, browser::schema())?;
            write(dir, "Browser.kt", browser::ANDROID_SOURCE)?;
            custom_tabs = true;
            sources += 1;
            (schema, browser::KOTLIN_PACKAGE.into(), Vec::new())
        } else if local::provider_interface(id) == location::PACKAGE_ID {
            let (schema, permission) = permitted(plan, id, &root)?;
            write(dir, "Location.kt", location::ANDROID_SOURCE)?;
            sources += 1;
            prompts = format!("    override fun prompts(packageId: String, operation: String): Set<String>? = if (\"$packageId/$operation\" == \"{id}/{}\") setOf(\"{permission}\") else null\n", location::POSITION);
            (schema, location::KOTLIN_PACKAGE.into(), vec![permission])
        } else {
            if ext != id {
                bail!("invalid local Android binding for {id}");
            }
            let mut schema = local::load(&root, id, Target::Android)?;
            local::check_operation_modes(plan, &schema)?;
            let slug = local::slug(id)?;
            let module = root.join("modules").join(slug);
            let pkg = local::kotlin_package(slug);
            let paths = schema.slices[0]
                .adapter_sources(Target::Android)
                .ok_or_else(|| format!("missing Android source for {id}"))?;
            // Keep source names in stack traces and R8 maps even when two modules use the same name.
            let provider = dir.join(format!("provider_{slug}"));
            fs::create_dir(&provider).map_err(|e| e.to_string())?;
            for path in paths {
                let src = fs::read_to_string(module.join(path))
                    .map_err(|e| format!("{id}/{path}: {e}"))?;
                let (_, name) = path.rsplit_once('/').ok_or("missing Kotlin file name")?;
                write(&provider, name, &src)?;
                sources += 1;
            }
            let approved = match libraries.inspect(&root, &module, Some(dir), &mut schema, min_sdk)
            {
                Ok(names) => names,
                Err(error) => {
                    libraries.refusals.push(error);
                    continue;
                }
            };
            (schema, pkg, approved)
        };
        let names = kotlin_literals(&approved)?;
        for op in &schema.operations {
            if op.requires_user_activation {
                let name = &op.name;
                presentations.push_str(&format!(
                    "        \"{id}/{name}\" -> setOf<String>({names})\n"
                ));
            }
        }
        permissions.extend(approved);
        for view in &schema.views {
            let tag = local::view_tag(id, &view.name);
            views.push_str(&format!(
                "            \"{tag}\" to ExactNativeFactory.bind(m{idx}, \"{}\"),\n",
                view.name
            ));
        }
        if !schema.views.is_empty() {
            providers.push_str(&format!(
                "        private val m{idx} = lazy<ExactModule> {{ {pkg}.exactModule(context) }}\n"
            ));
            destroy.push_str(&format!("            if (m{idx}.isInitialized()) runCatching {{ m{idx}.value.destroy() }}\n"));
        }
        if let Some(src) = bindings(&schema, &pkg, None)? {
            write(dir, &format!("bindings_{idx}.kt"), &src)?;
            calls.push_str(&format!(
                "        \"{id}\" -> {pkg}.invokeExact(context, operation, arguments, command) {{ bytes, latest -> emitSample(context, bytes, latest) }}\n"
            ));
        }
    }
    let playback =
        exact_core_link::android_background_playback(plan, config["audio_session"].as_str())?;
    let (mut contributions, package) = libraries.publish(dir, permissions, playback)?;
    if has_views && views.is_empty() {
        return Err("A native view tag alone has no Android implementation. Import the view from local/<slug> and add its provider under modules/<slug>/android/".into());
    }
    if !views.is_empty() {
        write(dir, "nv_entry.kt", &format!(
            "{API}class GeneratedExactModuleEntry : ExactModuleEntry {{\n    override fun create(context: ExactModuleContext) = object : ExactModule(context) {{\n{providers}        override val views = mapOf(\n{views}        )\n        override fun destroy() {{\n{destroy}        }}\n    }}\n}}\n"
        ))?;
    }
    if !calls.is_empty() {
        write(dir, "LocalValues.kt", include_str!("LocalValues.kt"))?;
        let header = if held.is_empty() {
            " {".to_string()
        } else {
            let closes = closes.join("; ");
            format!(", AutoCloseable {{\n{held}    override fun close() {{ {closes} }}\n")
        };
        write(dir, "calls.kt", &format!("{API}class GeneratedLocalCalls : ExactOperationEntry{header}\n{account}{prompts}    override fun presentation(packageId: String, operation: String): Set<String>? = when (\"$packageId/$operation\") {{\n{presentations}        else -> null\n    }}\n    override suspend fun invoke(context: ExactModuleContext, packageId: String, operation: String, arguments: ByteArray, command: ExactCommand): ByteArray = when (packageId) {{\n{calls}        else -> error(\"Unknown local package\")\n    }}\n}}\n"))?;
    }
    if has_local && views.is_empty() && calls.is_empty() {
        return Err("no supported Android call or view for the selected local package".into());
    }
    if folds {
        contributions.push(BundleContribution::AndroidManifestFragment {
            path: "src/native_views/window-extensions.xml".into(),
            xml: include_str!("native_views/window-extensions.xml").into(),
        });
    }
    let base = crate::hybrid_verify::hybrid_manifest(min_sdk);
    let mut manifest =
        exact_module_schema::android::assemble_android_manifest(&base, &contributions)?;
    if let Some(package) = &package {
        manifest = manifest.replace("${applicationId}", package);
    }
    if custom_tabs {
        let query = format!("{}\n    <application", browser::SERVICE_QUERY);
        manifest =
            manifest
                .replacen("<application", &query, 1)
                .replacen("</queries><queries>", "", 1);
    }
    if let Some((name, _)) = orientation {
        let launch = r#"android:name="exact.android.ExactActivity""#;
        let (before, after) = manifest
            .split_once(launch)
            .ok_or("missing Android launch activity")?;
        manifest = format!(r#"{before}{launch} android:screenOrientation="{name}"{after}"#);
        if name == "nosensor" {
            write(dir, "natural-orientation", "")?;
        }
    }
    if let Some(grants) = open_url {
        // Direct startActivity needs no package queries, even on Android 11+.
        // Only registered inbound protocols also get a VIEW filter.
        let schemes = grants.iter().chain(routes.keys()).collect::<BTreeSet<_>>();
        let names = kotlin_literals(schemes)?;
        let grants = format!(
            "package exact.android\n\ninternal const val OPENS_URLS = {}\ninternal val openUrlGrants: Set<String> = setOf({names})\n",
            exact_core_plan::open_url_required(plan)
        );
        fs::create_dir(dir.join("url")).map_err(|e| e.to_string())?;
        write(dir, "url/OpenUrlGrants.kt", &grants)?;
    }
    let manifest = protocol::stage(dir, manifest, &routes, document)?;
    write(dir, "AndroidManifest.xml", &manifest)?;
    if let Some(release) = local::release(&root, plan, Target::Android)? {
        let linked = libraries.resources.link(dir, &release, package.is_some())?;
        let notices = if libraries.notices.is_empty() {
            None
        } else {
            write(dir, "ExactNotices.txt", &libraries.notices)?;
            Some(Sha256::digest(&libraries.notices).into())
        };
        libraries.runtime.add_resources(dir, &libraries.resources)?;
        let receipt = libraries.runtime.receipt(dir)?;
        let marker = release_class(
            &release,
            linked.inventory.as_deref(),
            notices,
            linked.components,
            &libraries.runtime.services,
            receipt.as_deref(),
        );
        if let Some(digest) = linked.components {
            write(dir, "component-digest", digest)?;
        }
        if receipt.is_some() {
            write(dir, "consumer-marker", &marker)?;
        }
        let class = libraries::release_source(&marker, &contributions);
        write(dir, "release.kt", &class)?;
        write(dir, "ExactModules.json", release)?;
    }
    fs::rename(dir, out).map_err(|e| format!("cannot publish Android sources: {e}"))?;
    Ok((sources, min_sdk))
}

// The APK must contain the carrier compiled for these native inputs, even when a
// previous build used the same provider package and the same Kotlin entry names.
const RELEASE_CLASS: &str = "ExactModuleRelease_";
const CONSUMER_CLASS: &str = "ExactConsumerRelease_";
pub(crate) const SERVICES: &str = "META-INF/services/";
pub(crate) type Services = BTreeMap<String, Vec<String>>;

/// `assets/ExactKeep.json`: the digest of the consumer rules, the classes that they keep by name,
/// the rules that no build applies and the SHA-256 of each native library from an archive.
#[derive(serde::Deserialize, serde::Serialize)]
pub(crate) struct Receipt(
    pub String,
    pub Vec<String>,
    pub Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")] pub BTreeMap<String, String>,
);

pub(crate) fn receipt(bytes: &[u8]) -> Result<Receipt> {
    serde_json::from_slice(bytes)
        .map_err(|_| "Invalid ExactKeep.json. Rebuild with the approved Android libraries.".into())
}

pub(crate) fn release_class(
    release: &[u8],
    resources: Option<&[u8]>,
    notices: Option<[u8; 32]>,
    components: Option<[u8; 32]>,
    services: &Services,
    receipt: Option<&[u8]>,
) -> String {
    let mut hash = Sha256::new();
    hash.update(release);
    hash.update([0]);
    hash.update(resources.unwrap_or_default());
    if let Some(digest) = notices {
        hash.update([0]);
        hash.update(digest);
    }
    if let Some(digest) = components {
        hash.update(b"\0components\0");
        hash.update(digest);
    }
    if !services.is_empty() {
        hash.update(b"\0services\0");
        hash.update(serde_json::to_vec(services).expect("string map"));
    }
    if let Some(bytes) = receipt {
        hash.update(b"\0consumer\0");
        hash.update(bytes);
        return format!("{CONSUMER_CLASS}{:x}", hash.finalize());
    }
    format!("{RELEASE_CLASS}{:x}", hash.finalize())
}

pub(crate) fn check_release_class(
    classes: &HashSet<String>,
    release: Option<&[u8]>,
    resources: Option<&[u8]>,
    notices: Option<[u8; 32]>,
    components: Option<[u8; 32]>,
    services: &Services,
    receipt: Option<&[u8]>,
) -> Result<()> {
    if components.is_some() && release.is_none() {
        bail!("Unexpected Android component, protocol filter or exported activity. Rebuild with approved libraries.");
    }
    if !services.is_empty() && release.is_none() {
        bail!("Unexpected service descriptor without Android providers. Remove the service.");
    }
    for name in services.keys().chain(services.values().flatten()) {
        if !classes.contains(name) {
            bail!(
                "Missing service class {name} in Android DEX. Rebuild the app with its providers."
            );
        }
    }
    if let Some(bytes) = receipt {
        let Receipt(_, required, ..) = self::receipt(bytes)?;
        if let Some(name) = required.iter().find(|name| !classes.contains(*name)) {
            bail!(
                "Consumer rule requires {name} in Android DEX. Rebuild with the library's rules."
            );
        }
        if release.is_none() {
            bail!("Unexpected ExactKeep.json without Android providers. Rebuild the app.");
        }
    }
    let expected = release
        .map(|bytes| release_class(bytes, resources, notices, components, services, receipt));
    let mut markers = classes
        .iter()
        .filter_map(|name| name.strip_prefix("exact.android.app."))
        .filter(|name| name.starts_with(RELEASE_CLASS) || name.starts_with(CONSUMER_CLASS));
    if markers.next() != expected.as_deref() || markers.next().is_some() {
        return Err(
            "Android provider DEX disagrees with the module release, manifest components, services, resources or ExactNotices.txt. Rebuild the app.".into(),
        );
    }
    Ok(())
}

mod gradle;
mod libraries;
pub(crate) mod protocol;
pub(crate) mod resources;

#[cfg(test)]
mod sdk_tests;
