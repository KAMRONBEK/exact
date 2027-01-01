use super::*;

pub(in crate::build) fn swift_bindings(
    schema: &exact_module_schema::ModuleSchema,
    sources: &[PathBuf],
    bindings: &mut String,
) -> Result<(), String> {
    let mut protocols = super::super::calls::RecordProtocols::default();
    if local::app_owned(&schema.package_id) && !schema.shapes.is_empty() {
        let module = codegen::pascal_slug(&schema.package_id);
        for path in sources {
            let source =
                fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
            protocols.read(&module, path, &source);
        }
    }
    let records = protocols.selected();
    let slices: Vec<_> = schema.slices.iter().map(|s| s.name.as_str()).collect();
    for file in codegen::generate_swift6_provider(schema, &slices, "ExactModules", &records)? {
        bindings.push_str(&file.content);
    }
    bindings.push_str("import Foundation\nimport ExactAppModules\n");
    Ok(())
}

pub(in crate::build) fn apple_provider(
    app: &Path,
    target: Target,
    plan: &Plan,
    id: &str,
) -> Result<local::AppleProvider, local::AppleAccessError> {
    let schemas = (
        exact_pkg_media::schema,
        exact_pkg_notifications::schema,
        exact_pkg_in_app_browser::schema,
        exact_pkg_clipboard::schema,
        exact_pkg_contacts::schema,
        exact_pkg_device::schema,
        exact_pkg_local_auth::schema,
        exact_pkg_local_network::schema,
        exact_pkg_location::schema,
        exact_pkg_sign_in::schema,
        exact_pkg_passkeys::schema,
        exact_pkg_photos::schema,
        exact_pkg_background::schema,
    );
    local::apple_provider(app, target, plan, id, &root(), schemas)
}

pub(super) fn resolve_packages(
    plan: &Plan,
    app: &Path,
    target: Target,
    mut result: Packages,
    bundles: Option<&mut local::IosBundles>,
) -> Result<Packages, ViewRefusal> {
    let mut seen = BTreeMap::new();
    check_unbound_calls(plan)?;
    let mut calls = vec![];
    let mut transport = None;
    // App targets can import linked packages. Keep sibling imports in plan order.
    let mut ids: Vec<_> = local::provider_ids(plan).collect();
    ids.sort_by_key(|id| local::app_owned(id));
    let images: Vec<_> = plan
        .nodes
        .iter()
        .filter_map(|n| exact_core_link::reader::illustration(plan, &n).map(|pair| pair.0))
        .collect();
    for id in ids {
        let mut provider = apple_provider(app, target, plan, id)?;
        let mut schema = provider.schema.clone();
        if schema.package_id == local::media::PACKAGE_ID {
            for view in &mut schema.views {
                let tag = local::view_tag(id, &view.name);
                result.preview_report = exact_core_plan::native_tables::handles_view_event(
                    plan,
                    &tag,
                    "settingschange",
                );
                result.preview_rate = contract::uses_view_prop(plan, &tag, "frameRate");
                view.events
                    .retain(|event| result.preview_report || event.name != "settingschange");
                view.props
                    .retain(|prop| result.preview_rate || prop.name != "frameRate");
            }
            // The record keeps the whole view and pins each compiled option apart, so an
            // update can drop one but cannot add it.
            for (linked, name) in [
                (result.preview_report, "settingschange"),
                (result.preview_rate, "frameRate"),
            ] {
                if linked {
                    provider.implementations.insert(
                        format!("{id}/{name}"),
                        exact_module_schema::digest::sha256_hex(name.as_bytes()),
                    );
                }
            }
        }
        // A standard schema was checked as it was linked.
        if local::app_owned(id) {
            local::check_operation_modes(plan, &schema)?;
        }
        #[cfg(test)]
        if schema.package_id == local::media::PACKAGE_ID {
            let tests = root().join("modules/packages/media/tests");
            let recording = tests.join("ios");
            if app == recording || app == tests.join("record-control") {
                provider.sources.push(recording.join("AudioInput.swift"));
                // The test reads its clips as an app's own provider would.
                provider.picked_files = true;
            }
            if app == recording {
                result.capture_access = Some(recording.join("CaptureAccess.swift"));
            }
        }
        let module = codegen::pascal_slug(&schema.package_id);
        let mut bindings = String::new();
        let provider_type = super::super::calls::provider_type(&schema, &module, &mut bindings);
        if schema.package_id == local::media::PACKAGE_ID {
            result.playback_level |= schema.slice(local::media::PLAYBACK).is_some();
        }
        if let Some(first) = seen.insert(module.clone(), id) {
            return Err(format!("Swift target {module} belongs to both {first} and {id}").into());
        }
        let access = provider.access;
        sign_in_bindings(app, &schema, &provider_type, &mut bindings)?;
        result.apple_sign_in |= access.names.iter().any(|name| name == APPLE_SIGN_IN);
        for name in &access.names {
            if target == Target::Ios
                || (target == Target::Macos && local::ICLOUD_GRANTS.contains(&name.as_str()))
            {
                result
                    .signing_grants
                    .insert(name.clone(), access.container(name).map(str::to_owned));
            }
        }
        result.temporary_files |= provider.temporary_files;
        result.picked_files |= provider.picked_files;
        result.launch_file |= access.names.iter().any(|name| name == "fs.read doc:/");
        result.safari_services |=
            target == Target::Ios && schema.package_id == local::browser::PACKAGE_ID;
        result.purposes.extend(access.optional_purposes);
        result.purposes.extend(access.purposes);
        if local::app_owned(id) && access.background_modes.iter().any(|mode| mode == "voip") {
            transport = Some((module.clone(), schema.package_id.clone()));
        }
        result.background_modes.extend(access.background_modes);
        result.flags.extend(access.flags);
        result.entitlements.extend(access.entitlements);
        result.live_activities |= access.live_activities;
        result.passkey_domain = result.passkey_domain.or(access.passkey_domain);
        result.service_types.extend(access.service_types);
        result.callbacks.extend(access.schemes);
        let grants = access
            .names
            .iter()
            // On macOS the app approves native writes. The SDK uses this name for removeFile.
            .filter(|name| target != Target::Macos || *name != "fs.write")
            .map(|name| format!("{name:?}"))
            .collect::<Vec<_>>()
            .join(", ");
        let library = if provider.library.is_empty() {
            None
        } else {
            let folder = provider.directory.with_file_name("rust");
            let manifest;
            let programs = if access.names.iter().any(|name| name == local::PROCESS_RUN) {
                manifest = contract::Manifest::read(app)?;
                local::programs(&manifest.json).collect::<Vec<_>>()
            } else {
                Vec::new()
            };
            Some(Library::new(
                &schema,
                target,
                folder,
                provider.library,
                &programs,
            )?)
        };
        let launches = access.names.iter().any(|name| name == local::LAUNCH);
        reject_if!(launches && library.is_some() =>
            "{id} requires {}, which needs a provider written in Swift", local::LAUNCH);
        reject_if!(library.is_some() && images.iter().any(|key| key.starts_with(&format!("{id}."))) =>
            "Use a Swift provider for `fetch=` in {id}.");
        if let Some(library) = &library {
            bindings = library.swift(&module)
        } else {
            if id == local::MAPS_PROVIDER {
                let level = local::maps::Level::of(plan);
                if level == local::maps::Level::Camera {
                    bindings.push_str("typealias MapSurface = MapCamera\n");
                } else if !level.has_points() {
                    let name = if level.has_user() {
                        "MapContent"
                    } else {
                        "MapSurface"
                    };
                    writeln!(bindings, "typealias {name} = MapLayers").unwrap();
                }
            }
            swift_bindings(&schema, &provider.sources, &mut bindings)?;
            writeln!(
                bindings,
                "@MainActor public func {module}Provider() -> ExactModule.Type {{ {provider_type}.self }}"
            )
            .unwrap();
            super::super::calls::adapter_for(
                &schema,
                &module,
                &provider_type,
                &images,
                &mut bindings,
            );
            super::super::views::emit(
                &schema,
                &module,
                &provider_type,
                result.slots,
                &mut bindings,
            );
        }
        if local::provider_interface(id) == local::NOTIFICATIONS
            && schema
                .operations
                .iter()
                .any(|op| op.name == local::SCHEDULE)
        {
            // It shows the reminders of an earlier run while the app is in front.
            writeln!(result.start, "  start({module}Provider())").unwrap();
        }
        if local::app_owned(id)
            && access
                .names
                .iter()
                .any(|name| name == local::PUSH_REGISTRATION)
        {
            writeln!(
                bindings,
                "@MainActor public func {module}PushRegistration(_ module: ExactModule, _ result: Result<Data, Error>) {{ (module as? {provider_type})?.pushRegistration(result) }}"
            )
            .unwrap();
            writeln!(
                result.push_handlers,
                "  if let module = resolve({module}Provider()) {{ {module}PushRegistration(module, result) }}"
            )
            .unwrap();
        }
        if access.names.iter().any(|name| name == local::SPOTLIGHT) {
            reject_if!(library.is_some() =>
                "{id} requires app.spotlight. Supply spotlightRoute(for:) in a Swift provider.");
            reject_if!(plan.router.is_none() =>
                "{id} requires app.spotlight. Declare routes in app.contract or remove the requirement.");
            reject_if!(result.spotlight.is_some() =>
                "Only one module can require app.spotlight. Keep it on the module that maps search results.");
            result.spotlight = Some(module.clone());
            writeln!(
                bindings,
                "@MainActor public func {module}SpotlightRoute(_ id: String) -> String {{ {provider_type}.spotlightRoute(for: id) }}"
            )
            .unwrap();
        }
        if launches {
            // A provider without `launch()` fails to compile here.
            writeln!(
                bindings,
                "@MainActor public func {module}Launch(_ module: ExactModule) {{ (module as? {provider_type})?.launch() }}"
            )
            .unwrap();
            writeln!(
                result.launch,
                "  if let module = resolve({module}Provider()) {{ {module}Launch(module) }}"
            )
            .unwrap();
        }
        // Updates may use any public sibling of this package. Generate the
        // complete dispatch table while keeping unselected packages absent.
        result.views |= !schema.views.is_empty();
        for decl in &schema.views {
            let tag = local::view_tag(id, &decl.name);
            writeln!(
                result.bindings,
                "  case {tag:?}: return ({module}Provider(), {:?})",
                decl.name
            )
            .unwrap();
            for command in &decl.commands {
                let key = format!("{id}.{}.{}", decl.name, command.name);
                writeln!(
                    result.commands,
                    "  case {key:?}: return ({tag:?}, {:?})",
                    command.name
                )
                .unwrap();
            }
        }
        for view in plan.views.iter().filter(|v| plan.str(v.package) == id) {
            let tag = plan.str(view.tag);
            reject_if!(!schema
                .views
                .iter()
                .any(|d| local::view_tag(id, &d.name) == tag) =>
                "{id} has no view for {tag}");
        }
        if bindings.contains("ExactByteLayout.") {
            bindings.push_str(include_str!("../../../../native-views/NativeBytes.swift"));
        }
        for row in plan.modules.iter().filter(|m| plan.str(m.package) == id) {
            let name = plan.str(row.declared);
            reject_if!(schema.streams.iter().any(|s| s.name == name) != row.live =>
                "{id}.{name} has an incompatible subscription mode");
            if row.live {
                continue;
            }
            if let Some((view, method)) = name.split_once('.') {
                let tag = local::view_tag(id, view);
                let metadata: serde_json::Value = serde_json::from_str(plan.str(row.substitute))
                    .map_err(|e| format!("{id}.{name}: {e}"))?;
                reject_if!(metadata["viewCommand"]["tag"] != tag
                    || metadata["viewCommand"]["command"] != method
                    || !schema
                        .views
                        .iter()
                        .any(|v| v.name == view && v.commands.iter().any(|c| c.name == method)) =>
                    "{id} does not declare view command {name}");
                continue;
            }
            if schema.operations.iter().any(|op| op.name == name) {
                result.background_calls |= row.send && schema.package_id.starts_with("local/");
            } else if !schema.published_values.iter().any(|v| v.name == name) {
                return Err(format!("{id} does not provide {name}").into());
            }
        }
        for name in schema
            .operations
            .iter()
            .map(|op| &op.name)
            .chain(schema.published_values.iter().map(|v| &v.name))
            .chain(schema.streams.iter().map(|s| &s.name))
        {
            result.operations.push(super::super::calls::Operation {
                key: format!("{id}.{name}"),
                module: module.clone(),
                name: name.clone(),
                grants: grants.clone(),
                stream: schema.streams.iter().any(|s| s.name == *name),
                reads_picks: provider.picked_files && access.names.iter().any(|g| g == "fs.read"),
            });
        }
        #[cfg(test)]
        if schema.package_id == local::calls::PACKAGE_ID
            && app.starts_with(root().join("modules/packages/calls/tests/ios"))
        {
            let tests = root().join("modules/packages/calls/tests");
            provider.sources.push(tests.join("Doubles.swift"));
            provider.sources.push(tests.join("Simulator.swift"));
        }
        result.graph.select(&provider.directory)?;
        result.providers.push(Provider {
            package: schema.package_id.clone(),
            module,
            sources: provider.sources,
            directory: provider.directory,
            library,
            bindings,
        });
        if !provider.implementations.is_empty() {
            calls.push((provider.schema, provider.implementations));
        }
    }
    if result.has_module("ExactCalls") {
        let (transport, id) =
            transport.ok_or_else(|| "Keep device.calls on the iOS transport.".to_owned())?;
        result.call_transport = Some(id);
        let account = plan.account_call().is_some();
        let (configure, owner) = if account {
            ("requireCallRegistration(module)", "accountCallHost(host)")
        } else {
            ("", "host")
        };
        writeln!(
            result.call_launch,
            r#"  if let module = resolve(ExactCallsProvider()) {{
    {configure}
    configureCallReceiver(module, open: {{ [weak host] failed in
      openCallSession(host, failed: failed)
    }}, audio: {{ [weak host] session, active in
      let transport = {owner}?.module({transport}Provider()) as? ExactCallAudio
      transport?.callAudio(session, active: active)
    }})
  }}"#
        )
        .unwrap();
        #[cfg(test)]
        if !account && app.starts_with(root().join("modules/packages/calls/tests/ios")) {
            result
                .call_launch
                .push_str("  simulateCall(resolve(ExactCallsProvider())!)");
            if app != root().join("modules/packages/calls/tests/ios") {
                result.call_launch.push_str(
                    r#" { window in
    let startup = connectingOrigin(OriginStartup())
    startup.window = window
    window.rootViewController = startup
  }"#,
                );
            }
            result.call_launch.push('\n');
        }
    }
    result.calls |= !result.operations.is_empty() || !result.commands.is_empty();
    result
        .routes
        .retain(|scheme, _| !result.callbacks.contains(scheme));
    contract::native::check_protocol_routes(plan, &result.routes).map_err(|message| {
        ViewRefusal {
            node: None,
            message,
            cause: RefusalCause::ProtocolHandler,
        }
    })?;
    if result.background_modes.contains("voip") {
        let manifest = contract::Manifest::read(app)?;
        exact_apple_stamp::classify::check_call_audio(plan, &manifest.json)?;
    }
    if let Some(record) = local::release_with_bundles(app, plan, target, calls, bundles)? {
        if record.remote_notification {
            result
                .background_modes
                .insert(local::REMOTE_NOTIFICATION.into());
        }
        if record.background_audio {
            result.background_modes.insert("audio".into());
        }
        result.receipt = Some(serde_json::to_vec_pretty(&record).map_err(|e| e.to_string())?);
    }
    result.reminder_paths |= result.push_notifications();
    Ok(result)
}

pub(in crate::build) fn sign_in_bindings(
    app: &Path,
    schema: &exact_module_schema::ModuleSchema,
    provider_type: &str,
    bindings: &mut String,
) -> Result<(), String> {
    if schema.package_id == local::SIGN_IN {
        let base = if schema.slice("google").is_some() {
            let manifest = contract::Manifest::read(app).map_err(|e| e.to_string())?;
            let (server, ios) = local::google_clients(&manifest.json)?;
            writeln!(
                bindings,
                "let googleServerClient = {server:?}\nlet googleIosClient = {ios:?}"
            )
            .unwrap();
            "GoogleSignInModule"
        } else {
            "ExactModule"
        };
        let name = if schema.slice("apple").is_some() {
            "SignInBase"
        } else {
            provider_type
        };
        writeln!(bindings, "typealias {name} = {base}").unwrap();
    }
    Ok(())
}
