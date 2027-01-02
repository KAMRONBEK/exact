//! The findings of one check: the compiler's, then those of the host that the request names.

use super::*;
use crate::ops::{dev, linux, platform_arms, release, windows};

fn android_uses_pack(request: &Request) -> bool {
    request.args.get("host-pack").is_some_and(Option::is_some)
        || request.flags.get("export-host-pack") == Some(&true)
        || (cfg!(windows) && request.verb == "build")
        || std::env::var_os("EXACT_TOOLCHAIN_ROOT").is_some_and(|root| {
            let root = std::path::PathBuf::from(root);
            !root.join("app-library/sdk/Cargo.toml").is_file()
                && !exact_toolchain::manifest(&root)
                    .is_ok_and(|core| core.parts.contains_key("android-builder"))
        })
}

pub(super) fn check_report(
    request: &Request,
    target: &str,
    path: std::path::PathBuf,
    session: &mut contract::CompileSession,
    report: &mut contract::CheckReport,
) -> (Outcome, Option<Diagnostic>) {
    let mut tools = None;
    let mut requirements = Value::Null;
    // Every host refuses these. The compiler only warns when it has no host.
    for d in &mut report.diagnostics {
        if contract_lower::undescribed(&d.error.id).is_some() {
            d.error.pass = "lower";
        }
    }
    report.ok = report.error_count() == 0;
    let is_error = |d: &Diagnostic| d.severity == exact_diag::Severity::Error;
    let mut findings = Vec::with_capacity(report.diagnostics.len());
    if report.ok && request.verb == "check" {
        let host = exact_library_build::Host::for_target(request.host);
        if let Some(root) = path.parent() {
            if let Err(why) = exact_library_build::delivery::validate_inputs(root, host) {
                findings.push(Diagnostic::new(ids::CHECK_FINDING, why));
            }
        }
    }
    let calculations = |ctx: &admit::AdmissionContext, errors: &mut Vec<Diagnostic>| {
        let links = contract::target_links(ctx.host, ctx.plan).0;
        let mut summary = None;
        for issue in exact_core_link::length_refusals(ctx.plan, links) {
            summary.get_or_insert_with(|| format!("{} {}", issue.message, issue.repair));
            let ranges = admit::refusal_ranges(ctx, Some(&issue.key), &issue.sites);
            errors.push(admit::host_finding(
                issue.message,
                Some(issue.key),
                Some(issue.repair),
                ranges,
            ));
        }
        summary
    };
    let mut target_findings = Vec::new();
    let preview = request.host.is_none() && request.flag("strict");
    let host = request.host.or(preview.then_some("preview"));
    let mut unchecked = None;
    let admission_plan = host.and_then(|host| {
        // A named target checks grants again after selecting the account product.
        // Keep the original error unless admission supplies a more specific refusal.
        // The web publisher reports an image or dialog that nothing describes with its own fix.
        let blocks_admission = |d: &contract::CheckDiagnostic| {
            !d.error.is_warning()
                && d.error.id != "app-auth-source-secret"
                && contract_lower::undescribed(&d.error.id).is_none()
        };
        if !report.ok && (preview || report.diagnostics.iter().any(blocks_admission)) {
            // An empty identifier can fail the manifest schema before host admission.
            if host == "android"
                && report
                    .diagnostics
                    .iter()
                    .any(|d| d.error.id == "app-manifest")
            {
                let root = path.parent().unwrap_or(&request.cwd);
                if exact_apple_tool::build::keeps_secrets(root)
                    && contract::Manifest::read_diagnostics(root).is_err_and(|errors| {
                        errors.iter().any(|e| {
                            matches!(
                                e.pointer.as_str(),
                                "/app" | "/app/id" | "/host/android/applicationId"
                            )
                        })
                    })
                {
                    findings.push(Diagnostic::new(
                        ids::CHECK_FINDING,
                        exact_android_tool::SECRET_OWNER,
                    ));
                }
            }
            unchecked = request.host;
            return None;
        }
        // Admission needs the same entry the editor checked, even before the first save.
        session.set_contract_overlay(&path, report.files[&report.file].as_str());
        if host == "web" {
            let pack = (request.args.get("host-pack")).and_then(|_| request.string("host-pack"));
            if pack.is_some() {
                target_findings = vec![Diagnostic::new(
                    ids::CHECK_FINDING,
                    "Web builds do not use a host pack; omit --host-pack.",
                )];
                return None;
            }
            target_findings = check_web(request, &path, session, Default::default());
            let app = path.parent().unwrap_or(&request.cwd);
            if request.verb == "check"
                && contract::delivery_file(app).is_file()
                && !target_findings.iter().any(is_error)
            {
                if let Err(message) =
                    check_rust_app_code(app, None, Some("web"), request.flag("release"))
                {
                    target_findings.push(Diagnostic::new(ids::CHECK_FINDING, message));
                }
            }
            let manifest = (path.parent()).and_then(|app| contract::Manifest::read(app).ok());
            target_findings.extend(manifest.and_then(|m| widgets_elsewhere(host, &m.json)));
            // The web refuses what the compile for no host only warns about.
            (report.diagnostics).retain(|d| contract_lower::undescribed(&d.error.id).is_none());
            if !report.ok && target_findings.iter().any(is_error) {
                report.diagnostics.retain(|d| d.error.is_warning());
            }
            return None;
        }
        let compiled = session.check_target(&path, request.host, &mut report.files);
        let mut account = false;
        let (plan, map, is_origin) = match compiled {
            Ok(compiled) if host == "tvos" => {
                use exact_apple_tool::build::tvos;
                let admitted = match compiled {
                    Ordinary(plan, map) => tvos::admit(map.compiled_app_root(), &plan),
                    Collection(_) => Err(tvos::COLLECTION.into()),
                };
                if let Err(reason) = admitted {
                    target_findings.push(Diagnostic::new(ids::CHECK_FINDING, reason.to_string()));
                }
                None
            }
            Ok(Ordinary(mut plan, map)) if host == "ios" => {
                match exact_apple_tool::build::admit_ordinary(&mut plan, &map) {
                    Ok(()) => Some((plan, map, false)),
                    Err(why) => {
                        target_findings.push(Diagnostic::new(ids::CHECK_FINDING, why));
                        None
                    }
                }
            }
            Ok(Ordinary(plan, map)) => Some((plan, map, false)),
            Ok(Collection(coll)) if host == "ios" => {
                account = coll.plan.account_partition().is_some();
                match exact_apple_tool::build::admit_ios_collection(&path, coll) {
                    Ok((plan, map)) => Some((plan, map, true)),
                    Err(failure) => {
                        target_findings = failure.outcome().findings;
                        None
                    }
                }
            }
            Ok(Collection(coll)) => {
                account = coll.plan.account_partition().is_some();
                let admission: Result<(), exact_linux_api::Refusals> = match host {
                    "linux" => linux::check_collection(&coll.map, coll.envelope, &coll.plan),
                    "macos" => exact_macos::admit::admit_collection(&coll).map_err(Into::into),
                    "windows" => {
                        windows::check_collection(coll.map.compiled_app_root(), coll.plan.plan())
                            .map_err(Into::into)
                    }
                    "android" => exact_android_tool::app_code::check_android(
                        coll.map.compiled_app_root(),
                        coll.plan.plan(),
                        true,
                        android_uses_pack(request),
                    )
                    .and_then(|()| contract::check_android_collection(&coll.plan))
                    .map_err(Into::into),
                    _ => Ok(()),
                };
                match admission {
                    Ok(()) => {}
                    Err(message) => {
                        if matches!(host, "macos" | "linux") {
                            let ctx = admit::AdmissionContext {
                                plan: coll.plan.plan(),
                                map: &coll.map,
                                cwd: &request.cwd,
                                host,
                            };
                            // Replace the account product's first link error with all its binding sites.
                            if (host == "linux"
                                && admit::linux_findings(&ctx, &message, &mut findings))
                                || (host == "macos"
                                    && calculations(&ctx, &mut findings).as_deref()
                                        == Some(&*message))
                            {
                                return None;
                            }
                        }
                        let mut finding =
                            Diagnostic::new(ids::CHECK_FINDING, String::from(message));
                        finding.range =
                            exact_apple_tool::build::collection_declaration_range(&coll.map);
                        target_findings.push(finding);
                        return None;
                    }
                }
                // The Android host draws this plan as it draws any other.
                Some((coll.plan.into_plan(), coll.map, host != "android"))
            }
            Err(errors) => {
                report.diagnostics.retain(|d| d.error.is_warning());
                session.add_target_errors(&path, report, errors);
                None
            }
        }?;
        if host == "macos"
            && (!direct_profile(request) || request.flags.get("unsigned") == Some(&true))
        {
            if let Err(why) = exact_macos::build::require_no_helper(map.compiled_app_root()) {
                target_findings.push(Diagnostic::new(ids::CHECK_FINDING, why));
                return None;
            }
        }
        Some((host, plan, map, is_origin, account))
    });
    session.add_target_warnings(&path, report);
    let mut holes = Vec::new();
    let mut unmapped = Vec::new();
    let mut activities = None;
    let mut regions = None;

    let mut ranges = std::collections::BTreeMap::<&Path, _>::new();
    let mut locate = |file, text, span: contract_syntax::Span| {
        let lookup = ranges.entry(file).or_insert_with_key(|path| {
            let name = rel_display(&request.cwd, &path.to_string_lossy());
            contract::edits::diagnostic_ranges(name, text)
        });
        lookup(span)
    };
    if let Some(text) = report.files.get(&report.file) {
        let root = path.parent().unwrap_or(&request.cwd);
        let (test_file, errors) = test_steps(text, root, target, request.host);
        for (span, why) in errors {
            let mut diag = Diagnostic::new(ids::CHECK_FINDING, why);
            diag.range = locate(&path, text, span);
            findings.push(diag);
        }
        // A test file gets its root component from the app. It must still check something.
        let named = target.ends_with(".test.contract");
        let empty = named
            && contract::tests(text).is_ok_and(|tests| tests.is_empty())
            && contract::properties(text).is_ok_and(|properties| properties.is_empty());
        if empty {
            for item in &mut report.diagnostics {
                if item.error.id == "analyze-no-component" {
                    item.error.message = "a test file needs a test or a property".into();
                }
            }
        } else if named || test_file || !findings.is_empty() {
            report
                .diagnostics
                .retain(|d| d.error.id != "analyze-no-component");
            report.ok = report.error_count() == 0;
        }
    }
    let mut source_range = |file, span| {
        let text = report.files.get(Path::to_string_lossy(file).as_ref())?;
        locate(file, text.as_str(), span)
    };
    for item in &report.diagnostics {
        let err = &item.error;
        // It asks for no change, so it must not fail a check that counts warnings.
        if request.flag("strict") && contract::information(err) {
            continue;
        }
        if let Some(finding) = err.module_finding() {
            findings.push(finding);
            continue;
        }
        let id = diag_id_for(err);
        let is_generic = id == ids::CHECK_FINDING || id == ids::CHECK_WARNING;
        let mut diag = compiler_diagnostic(id, err);
        let file = err.file.as_deref().unwrap_or(Path::new(&report.file));
        let key = file.to_string_lossy();
        if let Some(info) = &item.hole {
            diag = diag.expected(info.expected.clone()).actual("?");
            let mut h = contract::edits::hole_info_json(info);
            h["file"] = json!(rel_display(&request.cwd, &key));
            h["line"] = json!(err.span.line);
            h["col"] = json!(err.span.col);
            h["end_col"] = json!(err.span.end_col);
            holes.push(h);
        }
        diag.range = source_range(file, err.span);
        for related in &err.related {
            let path = related.file.as_deref().unwrap_or(file);
            if let Some(range) = source_range(path, related.span) {
                diag = diag.related(range, &related.note);
            }
        }

        if item.fixes.is_empty() && diag.fixes.is_empty() && !is_generic {
            diag = diag.fix(Fix::command(
                format!("Explain `{}`", id.name),
                Applicability::None,
                ["exact", "explain", id.name],
            ));
        }
        diag.fixes
            .extend(item.fixes.iter().map(|fix| to_diag_fix(&request.cwd, fix)));
        if diag.range.is_none() {
            let rel_file = rel_display(&request.cwd, &key);
            unmapped.push(format!("{rel_file}:{}: {}", err.span.line, id.name));
        }
        findings.push(diag);
    }

    for mut diagnostic in target_findings {
        if let Some(range) = &mut diagnostic.range {
            if !range.file.starts_with("exact:") {
                let file = path.parent().unwrap_or(&request.cwd).join(&range.file);
                range.file = rel_display(&request.cwd, &file.to_string_lossy());
            }
        }
        findings.push(diagnostic);
    }
    if let Some((host, mut plan, ref map, is_origin, account)) = admission_plan {
        if !is_origin {
            match host {
                "macos" => exact_macos::admit::select_scroll_views(&mut plan, map),
                "android" => map.select_native_scroll_views(&mut plan, host, |_, _| ()),
                "linux" => linux::select_scroll_views(map, &mut plan),
                "windows" => windows::select_scroll_views(map.compiled_app_root(), map, &mut plan),
                _ => (),
            }
        }
        let app_dir = map.compiled_app_root();
        let release = request.flags.get("release") == Some(&true);
        let manifest_file;
        if let Some((manifest, bytes)) = map.admitted_manifest().filter(|_| host == "android") {
            // Play's worker takes the icon from `--icon` and sets its own version.
            let play = profile(request).is_some_and(|p| p.eq_ignore_ascii_case("play"));
            if matches!(request.verb, "check" | "build") {
                use exact_android_tool::HybridVerifyOptions;
                let checked = if play {
                    HybridVerifyOptions::check_play_renderer(manifest)
                } else {
                    findings.extend(icon_warning(manifest, app_dir, "Android"));
                    HybridVerifyOptions::check_apk_version(manifest)
                };
                if let Err(message) = checked {
                    findings.push(Diagnostic::new(ids::CHECK_FINDING, message));
                }
            }
            let surfaces = manifest.json["surfaces"].as_object();
            let draws = manifest.json.pointer("/worlds/world").is_some()
                || surfaces.is_some_and(|rows| !rows.is_empty());
            match exact_android_tool::minimum_sdk(&manifest.json, draws) {
                // Packaging checks these alongside the libraries produced by Gradle.
                Ok(api) if request.verb == "check" || request.flags.get("plan") == Some(&true) => {
                    if let Err(message) = exact_android_tool::check_manifests(&plan, app_dir, api) {
                        findings.push(Diagnostic::new(ids::CHECK_FINDING, message));
                    }
                }
                Ok(_) => {}
                Err(message) => {
                    manifest_file = app_dir.join("app.json");
                    let mut finding = Diagnostic::new(ids::CHECK_FINDING, message);
                    let at = contract::Manifest::ANDROID_MINIMUM;
                    finding.range = contract::Manifest::span_of(bytes, at).and_then(|span| {
                        locate(&manifest_file, std::str::from_utf8(bytes).ok()?, span)
                    });
                    findings.push(finding);
                }
            }
        } else if host == "ios" && request.verb == "check" && !release && !is_origin {
            if let Some((mut warning, bytes)) = map.admitted_manifest().and_then(|(m, bytes)| {
                fixed_answers(app_dir, &plan, m).map(|warning| (warning, bytes))
            }) {
                manifest_file = app_dir.join("app.json");
                warning.range = contract::Manifest::span_of(bytes, "/rust/module/package")
                    .and_then(|span| {
                        locate(&manifest_file, std::str::from_utf8(bytes).ok()?, span)
                    });
                findings.push(warning);
            }
        }
        let mut bundles = None;
        match check_standalone(request, host, &plan, map, &mut bundles) {
            Ok(missing) => tools = missing,
            Err(why) => findings.push(Diagnostic::new(ids::CHECK_FINDING, why)),
        }
        let settings = map.admitted_manifest().map(|(manifest, _)| &manifest.json);
        if host == "macos" && profile(request).is_some_and(|p| p.eq_ignore_ascii_case("app-store"))
        {
            if let Some(reason) = settings.and_then(exact_macos::build::store_grant_refusal) {
                findings.push(Diagnostic::new(ids::CHECK_FINDING, reason).actual("grants"));
            }
        }
        for key in ["shortcuts", "file_handlers"] {
            if host == "web"
                || (host == "macos" && key == "file_handlers")
                || (host == "ios" && key == "shortcuts")
            {
                continue;
            }
            if settings.is_some_and(|m| m[key].get(0).is_some()) {
                let message = format!("`{key}` in app.json has no effect on {host}.");
                findings.push(Diagnostic::new(ids::CHECK_WARNING, message).actual(key));
            }
        }
        findings.extend(settings.and_then(|m| widgets_elsewhere(host, m)));
        let unused = settings.and_then(|m| contract::native::unused_share_target(m, host));
        findings.extend(
            unused.map(|why| Diagnostic::new(ids::CHECK_WARNING, why).actual("share_target")),
        );
        if let Some(message) =
            exact_macos::admit::unsaved(&plan).filter(|_| host == "macos" && !is_origin)
        {
            findings.push(Diagnostic::new(ids::CHECK_WARNING, message).actual("app.id"));
        }
        let blank = |m: &Value| {
            let icon = exact_apple_stamp::icons::catalog(app_dir, m, false);
            m["icons"].get(0).is_some() && icon.is_ok_and(|sets| sets.is_empty())
        };
        if host == "ios" && settings.is_some_and(blank) {
            let message = "No PNG in `icons` of app.json has `\"sizes\": \"1024x1024\"`, so the app that `exact build ios` links whole has a blank icon. List an opaque PNG of 1024 × 1024 pixels with that size.";
            findings.push(Diagnostic::new(ids::CHECK_WARNING, message).actual("icons"));
        }
        let system = match host {
            "macos" => Some("macOS"),
            "windows" => Some("Windows"),
            _ => None,
        };
        if let Some(system) = system.filter(|_| request.verb == "check") {
            findings.extend(
                map.admitted_manifest()
                    .and_then(|(m, _)| icon_warning(m, app_dir, system)),
            );
        }
        let manifest = map.admitted_manifest().filter(|_| host == "ios");
        if let Some((manifest, _)) = manifest.filter(|_| request.verb == "check") {
            findings.extend(minimum_os(request, manifest));
        }
        let instead = match host {
            "web" | "android" | "ios" => None,
            _ => Some("A world there receives one pointer, which its game reads with `pointers()`: remove this key."),
        };
        if let Some(instead) =
            instead.filter(|_| settings.is_some_and(|m| m["multiTouchWorlds"].get(0).is_some()))
        {
            let message =
                format!("`multiTouchWorlds` in app.json is not supported on {host}. {instead}");
            findings.push(Diagnostic::new(ids::CHECK_FINDING, message).actual("multiTouchWorlds"));
        }
        // The other views of the app that the iPhone build carries.
        let ios = map.admitted_manifest().filter(|_| host == "ios");
        let widgets =
            ios.map(|(m, _)| widgets(app_dir, &m.clone().for_ios(), &plan, is_origin, account));
        let android = map.admitted_manifest().filter(|_| host == "android");
        let unshown = android.map(|(manifest, _)| android_activities(app_dir, manifest));
        let android = android.map(|(manifest, _)| android_widgets(app_dir, manifest, &plan));
        let mut refused = match widgets.or(android).unwrap_or_else(|| Ok(Vec::new())) {
            Ok(warnings) => {
                findings.extend(warnings);
                Vec::new()
            }
            Err(refused) => refused,
        };
        refused.extend(unshown.unwrap_or_default());
        let watch = ios
            .filter(|_| request.flags.get("release") != Some(&true))
            .and_then(|(manifest, _)| manifest.watch().ok().flatten());
        let watch =
            watch.map(|entry| exact_apple_tool::build::compile_watch(app_dir, &entry, true));
        let watch = watch.and_then(|result| match result {
            Ok(product) => Some(product),
            Err(errors) => {
                refused.extend(errors);
                None
            }
        });
        for err in refused {
            let mut finding = compiler_diagnostic(ids::CHECK_FINDING, &err);
            let source = err.file.as_deref();
            let source = source.and_then(|file| Some((file, std::fs::read_to_string(file).ok()?)));
            finding.range = source.and_then(|(file, text)| {
                let name = rel_display(&request.cwd, &file.to_string_lossy());
                contract::edits::diagnostic_ranges(name, &text)(err.span)
            });
            findings.push(finding);
        }
        let ctx = admit::AdmissionContext {
            plan: &plan,
            map,
            cwd: &request.cwd,
            host,
        };
        if request.verb == "check"
            && !request.flag("strict")
            && exact_core_plan::host_facts::reads_frames(&plan)
        {
            findings.push(Diagnostic::new(
                ids::CHECK_WARNING,
                contract::frame_counts_note(host),
            ));
        }
        if host == "macos" && exact_core_plan::text_size_limit(&plan) {
            let key = "style.max_text_size";
            let message = "macOS ignores `-exact-max-text-size` because Exact uses a fixed body size there. Keep the limit for iOS or omit it on macOS.";
            let mut warning = Diagnostic::new(ids::CHECK_WARNING, message).actual(key);
            warning.range = admit::refusal_ranges(&ctx, Some(key), &Default::default())
                .into_iter()
                .next();
            findings.push(warning);
        }
        let android_url = (host == "android")
            .then(|| exact_core_link::android_open_url(&plan, app_dir, is_origin))
            .and_then(Result::err);
        let mut gaps = None;
        if !matches!(host, "linux" | "windows") && (preview || !is_origin) {
            let mut sites = admit::Sites::new();
            let (links, admission_host) = if preview {
                let accounts = is_origin && plan.needs_account_classification();
                let links = exact_core_plan::Links {
                    native: Some(&exact_core_plan::native_tables::NativeTables::PREVIEW),
                    ..exact_core_link::development(
                        &plan,
                        exact_core_plan::StyleColumn::Web,
                        accounts,
                    )
                }
                .with_clipboard_writer(exact_core_plan::clipboard_writer_required(&plan));
                (links, AdmissionHost::CURRENT)
            } else {
                contract::target_links(host, &plan)
            };
            let mut admission = links.admit_on(admission_host, &plan, |id, key| {
                sites.entry(key.to_owned()).or_default().insert(id);
            });
            if host == "ios" {
                if let (Ok(adm), Some((manifest, _))) = (&mut admission, map.admitted_manifest()) {
                    match exact_apple_tool::build::lower_app_intents(manifest, &plan, true, app_dir)
                    {
                        Ok(None) => {}
                        result => {
                            adm.missing.remove("table.tools");
                            if let Err((index, why)) = result {
                                let mut finding = Diagnostic::new(ids::CHECK_FINDING, why);
                                finding.range = admit::refusal_ranges(
                                    &ctx,
                                    Some("table.tools"),
                                    &Default::default(),
                                )
                                .into_iter()
                                .nth(index);
                                findings.push(finding);
                            }
                        }
                    }
                }
            }
            match admission {
                Ok(adm) if !adm.missing.is_empty() => gaps = Some((adm.missing, sites)),
                Err(err) => findings.push(Diagnostic::new(ids::CHECK_FINDING, err.to_string())),
                _ => {}
            }
        }
        let engine_admitted = gaps.is_none() && !findings.iter().any(is_error);
        if host == "ios" && !engine_admitted {
            calculations(&ctx, &mut findings);
        }
        let mut ios_refusals = Vec::new();
        // Prepared archives supply their own Info.plist and pictures, checked at export.
        let from_source = request.verb == "check"
            || (request.verb == "build" && request.string("store-input").is_none());
        if from_source && matches!(host, "ios" | "macos") {
            if let Err(message) = exact_apple_tool::build::drag_reads(&plan, map) {
                findings.push(Diagnostic::new(ids::CHECK_FINDING, message));
            }
            let refused = exact_apple_stamp::stamp::picture_refusals(app_dir, &plan, map);
            findings.extend(
                refused
                    .into_iter()
                    .map(|message| Diagnostic::new(ids::CHECK_FINDING, message)),
            );
        }
        if host == "ios" {
            if let Some((manifest, _)) = map
                .admitted_manifest()
                .filter(|(m, _)| from_source && exact_apple_stamp::icons::has_alternates(&m.json))
            {
                if let Err(message) =
                    exact_apple_stamp::icons::catalog(app_dir, &manifest.json, false)
                {
                    findings.push(
                        Diagnostic::new(ids::CHECK_FINDING, message).actual("alternate_icons"),
                    );
                }
            }
            match ios::check_ios_bundles(
                &plan,
                app_dir,
                is_origin,
                account,
                engine_admitted,
                release,
                bundles.as_mut(),
            ) {
                Err(errors) => {
                    for error in errors {
                        if let Some(mut range) = error.range {
                            range.file = rel_display(
                                &request.cwd,
                                &app_dir.join(range.file).to_string_lossy(),
                            );
                            findings.push(admit::host_finding(
                                error.message,
                                error.key,
                                error.guidance,
                                vec![range],
                            ));
                        } else {
                            ios_refusals.push(error);
                        }
                    }
                }
                Ok(advice) if from_source => {
                    findings.extend(advice.short.into_iter().map(|(field, message)| {
                        Diagnostic::new(ids::CHECK_WARNING, message).actual(field)
                    }));
                    for key in advice.unused {
                        if watch.as_ref().is_some_and(|w| w.uses_purpose(&key)) {
                            continue;
                        }
                        if key == "NSFaceIDUsageDescription"
                            && map.admitted_manifest().is_some_and(|(m, _)| {
                                exact_library_build::services_need(
                                    app_dir,
                                    &m.json,
                                    exact_library_build::Host::for_target(Some(host)),
                                )
                                .secrets
                            })
                        {
                            continue;
                        }
                        let field = format!("apple.permissions.{key}");
                        let message = format!(
                            "No selected iOS or watchOS provider copies {field:?} from app.json to Info.plist. Check the supported grants in modules/AUTHORING.md or remove the unused entry."
                        );
                        findings.push(Diagnostic::new(ids::CHECK_WARNING, message).actual(field));
                    }
                }
                Ok(_) => {}
            }
        }
        let macos = if host == "macos" {
            exact_macos::admit::check_macos_product(
                &plan,
                app_dir,
                Some(map),
                is_origin,
                account,
                engine_admitted,
                release,
            )
        } else {
            Ok(())
        };
        if let Some((mut missing, mut sites)) = gaps {
            if host == "ios" {
                admit::prefer_style_refusals(&plan, &mut missing, &mut sites, &mut ios_refusals);
            } else if let Err(refusals) = &macos {
                admit::prefer_keyframe_refusal(&mut missing, &mut sites, refusals);
            }
            admit::push_admission_missing(
                &ctx,
                &missing,
                &sites,
                |k, count, remaining| {
                    match (preview, host, k) {
                    (true, _, "command.openURL.reply") => Some(
                        "The preview cannot report whether a URL opened. Call openURL(url).".into(),
                    ),
                    (true, _, "command.canOpenURL") => ios::format_refusal_guidance(k).1,
                    (true, _, _) => None,
                    (_, "ios", "style-binding.computed") => {
                        exact_core_link::uikit_filter_repair(&plan, count, remaining?)
                    }
                    (_, "android", "command.openURL.reply") => {
                        android_url.as_ref().map(|(_, message)| message.clone())
                    }
                    (_, "android", "value.style.rotate" | "value.style.rotate_axis") => {
                        ios::rotation_guidance(&plan, remaining.into_iter().flatten())
                            .or_else(|| Some(CANVAS_ROTATION.into()))
                    }
                    (_, "android", "value.style.text_shadow" | "value.style.shadow_clip" | "value.style.shadow_pair") => {
                        Some("Apply `text-shadow` to a single text label with visible overflow and no filter.".into())
                    }
                    (_, "android", "value.style.filter") => {
                        Some(exact_core_link::ANDROID_FILTER_REPAIR.into())
                    }
                    (_, "android", "style-binding.computed") => {
                        exact_core_link::uikit_filter_repair(&plan, count, remaining?)
                            .map(|_| exact_core_link::ANDROID_FILTER_REPAIR.into())
                    }
                    (_, "android", "prop.navigationDetent") => Some(ANDROID_DETENT.into()),
                    // The repair for every other host follows.
                    (_, "android", "value.style.fit") => None,
                    (_, "ios", _) => {
                        ios::refusal_guidance(&plan, k, remaining.into_iter().flatten())
                    }
                    (_, "macos", _) => {
                        exact_macos::refusal_guidance(&plan, k, remaining.into_iter().flatten())
                    }
                    _ => ios::format_refusal_guidance(k).1,
                }
                },
                &mut findings,
            );
        }
        if !is_origin {
            findings.extend(admit::app_module(&ctx, request, bundles.as_mut()));
            findings.extend(admit::android_tools(&ctx, request.verb));
        }
        if host == "linux" {
            if !is_origin {
                match linux::check(map, &plan) {
                    Ok(app) => {
                        if app.provider(&plan).has_activities() {
                            use exact_linux_api::activity;
                            activities = Some((activity::summary(&app), activity::report(&app)));
                        }
                        regions = app.regions;
                    }
                    Err(message) => {
                        if !admit::linux_findings(&ctx, &message, &mut findings) {
                            let message = String::from(message);
                            findings.push(Diagnostic::new(ids::CHECK_FINDING, message));
                        }
                    }
                }
            }
        }
        let mut android_queries = false;
        let previous = findings.len();
        let mut in_app_module = Vec::new();
        let mut refuse = |message: String, key: Option<String>, hint: Option<String>, sites| {
            // The desktop presenters group unsupported engine bindings in one message.
            let (message, key, hint, sites) =
                if key.is_none() && message.contains("layout.position.fixed") {
                    let sites = plan
                        .bindings
                        .iter()
                        .enumerate()
                        .filter(|(_, b)| exact_core_plan::fixed_position(&plan, b))
                        .map(|(i, _)| AdmissionSite::Binding(exact_plan::BindingsId(i as u32)))
                        .collect();
                    let hint = admit::FIXED_REPAIR;
                    (
                        format!("{message}. {hint}"),
                        Some("layout.position.fixed".into()),
                        Some(hint.into()),
                        sites,
                    )
                } else {
                    (message, key, hint, sites)
                };
            let ranges = admit::refusal_ranges(&ctx, key.as_deref(), &sites);
            if admit::reported_host_style(&findings[..previous], key.as_deref(), &ranges) {
                return;
            }
            findings.push(admit::host_finding(message, key, hint, ranges));
        };
        if !matches!(host, "ios" | "macos") {
            for (id, key) in exact_core_plan::native_tables::media_parts(&plan, true) {
                let name = key.trim_start_matches("prop.");
                let hint = format!(
                    "Remove `{name}` from the audio or build a standalone iOS or macOS app."
                );
                refuse(
                    format!("The `{host}` host cannot play part of an audio file. {hint}"),
                    Some(key.into()),
                    Some(hint),
                    [AdmissionSite::Binding(id)].into(),
                );
            }
        }
        if host == "windows" {
            for refusal in windows::check(
                app_dir,
                map,
                &plan,
                request.args.get("host-pack").is_some_and(Option::is_some),
            ) {
                refuse(
                    refusal.message,
                    None,
                    None,
                    refusal.sites.into_iter().collect(),
                );
            }
        } else if host == "android" {
            let session = map
                .admitted_manifest()
                .and_then(|(manifest, _)| manifest.json["audio_session"].as_str());
            if let Err(message) = exact_core_link::android_background_playback(&plan, session) {
                refuse(
                    message.into(),
                    Some("prop.audiovisualBackgroundPlaybackPolicy".into()),
                    Some(message.into()),
                    Default::default(),
                );
            }
            let pack = request.args.get("host-pack").is_some_and(Option::is_some);
            let has_app_code = exact_android_tool::app_code::present(app_dir);
            let root_manifest = app_dir.join("AndroidManifest.xml").is_file();
            if has_app_code
                || root_manifest
                || map
                    .admitted_manifest()
                    .is_some_and(|(m, _)| m.json.pointer("/code/kotlin").is_some())
            {
                if let Err(message) = exact_android_tool::app_code::check_android(
                    app_dir,
                    &plan,
                    map.collection_source().is_some(),
                    android_uses_pack(request),
                ) {
                    let key = if message.contains("AndroidManifest.xml") {
                        "AndroidManifest.xml".into()
                    } else if !has_app_code {
                        "app.json".into()
                    } else {
                        exact_android_tool::app_code::detect_all_for(
                            app_dir,
                            exact_library_build::Host::Android,
                        )
                        .ok()
                        .and_then(|v| v.into_iter().next())
                        .map(|(lang, _)| lang.file_name().to_owned())
                        .unwrap_or_else(|| "app.rs".into())
                    };
                    refuse(message, Some(key), None, Default::default());
                }
            }
            if let Err(message) =
                exact_core_link::android_picture_cache(&plan, &app_dir.join("app.json"))
            {
                refuse(
                    message,
                    Some("host.android.pictureCache".into()),
                    None,
                    Default::default(),
                );
            }
            let queries = admit::android_queries(&ctx, request, pack, is_origin);
            let streams = (map.admitted_manifest())
                .map_or(Ok(String::new()), |(m, _)| m.android_streams(&plan, !pack));
            if let Err(refusal) = streams {
                let key = Some("event_streams".into());
                let site = refusal.resource.map(AdmissionSite::Resource);
                refuse(refusal.message, key, None, site.into_iter().collect());
            }
            if pack {
                let mut unsupported = |feature: &str| {
                    refuse(
                        format!("Android host packs do not support {feature}."),
                        None,
                        Some("Build this app on macOS or Linux without --host-pack.".into()),
                        Default::default(),
                    );
                };
                if !has_app_code && queries.is_ok() && exact_core_plan::has_app_sources(&plan) {
                    unsupported("app sources");
                }
                if exact_core_link::plan_uses_native_views(&plan) {
                    unsupported("native views");
                }
                for row in &plan.modules {
                    let id = plan.str(row.package);
                    if id.starts_with("local/") {
                        let name = plan.str(row.declared);
                        let package = exact_module_schema::local::provider_interface(id);
                        unsupported(&format!("{name} from {package}"));
                    }
                }
            }
            android_queries = matches!(queries, Ok(true));
            if let Err(message) = queries {
                refuse(
                    message,
                    Some("rust.module.package".into()),
                    None,
                    Default::default(),
                );
            }
            if plan.account_call().is_some() {
                if let Err(reason) = exact_android_tool::account_provider(app_dir) {
                    refuse(reason, Some("auth.android".into()), None, [].into());
                }
            }
            for issue in exact_core_link::android_presenter_refusals(&plan) {
                refuse(
                    issue.message,
                    Some(issue.key),
                    Some(issue.repair),
                    issue.sites,
                );
            }
            if exact_core_link::plan_uses_vectors(&plan) {
                let (_, issues) = exact_vector::lower::lower_catalogue(
                    &plan,
                    None,
                    exact_vector::Catalogue::Android,
                );
                for issue in issues {
                    let node = exact_plan::NodesId(issue.site);
                    let site = issue.binding.map_or(AdmissionSite::Node(node), |id| {
                        AdmissionSite::NodeBinding(node, id)
                    });
                    refuse(
                        format!(
                            "Android cannot draw this SVG ({}). {}",
                            issue.what, issue.fix
                        ),
                        Some("host.android.vector".into()),
                        Some(issue.fix),
                        [site].into(),
                    );
                }
            }
            for (node, message) in exact_android_tool::shader_refusals(&plan, app_dir) {
                refuse(
                    message,
                    Some("surface.shader".into()),
                    Some(exact_android_tool::SHADER_FIX.into()),
                    [AdmissionSite::Node(node)].into(),
                );
            }
            if let Err(message) = exact_android_tool::check_videos(app_dir, &plan) {
                refuse(message, None, None, [].into());
            }
            if !is_origin {
                if let Err(refusal) = exact_android_tool::canvas_capture(&plan, app_dir) {
                    refuse(refusal.message, Some(refusal.key.into()), None, [].into());
                }
                if let Err(message) = exact_android_tool::show_file(&plan, app_dir) {
                    let key = exact_android_tool::SHOW_FILE.into();
                    refuse(message, Some(key), None, [].into());
                }
            }
            if let Some((key, message)) = android_url {
                if is_origin || key != "command.openURL.reply" {
                    refuse(message, Some(key.into()), None, [].into());
                }
            }
        } else if host == "macos" {
            if let Err(refusals) = macos {
                for r in refusals {
                    if let Some(mut range) = r.range {
                        let file = app_dir.join(&range.file);
                        range.file = rel_display(&request.cwd, &file.to_string_lossy());
                        let ranges = vec![range];
                        let finding = admit::host_finding(r.message, r.key, r.guidance, ranges);
                        in_app_module.push(finding);
                        continue;
                    }
                    refuse(r.message, r.key, r.guidance, r.sites);
                }
            } else if settings.is_some_and(|m| m["file_handlers"].get(0).is_some())
                && !standalone::is_standalone(request, host)
            {
                refuse(
                    exact_macos::admit::VIEWER_STANDALONE.into(),
                    Some("file_handlers".into()),
                    None,
                    [].into(),
                );
            } else if let Err(message) = exact_macos::MacosAppConfig::load(app_dir)
                .and_then(|config| config.check_containers(app_dir))
            {
                refuse(message, Some("host.macos.manifest".into()), None, [].into());
            }
        }
        if preview || host == "android" {
            if let Err(message) =
                exact_core_link::app_clipboard_writer(&plan, &app_dir.join("app.json"))
            {
                refuse(message, Some("command.copyText".into()), None, [].into());
            }
        }
        admit::name_bar_buttons(&ctx, &mut ios_refusals);
        for r in ios_refusals {
            let sites = r.sites().collect();
            refuse(r.message, r.key, r.guidance, sites);
        }
        findings.append(&mut in_app_module);
        admit::join_rotations(&mut findings);
        if (release
            || host == "ios"
                && exact_apple_tool::build::app_code::file(
                    app_dir,
                    exact_library_build::Host::for_target(Some(host)),
                )
                .is_some())
            && !findings.iter().any(is_error)
        {
            findings.extend(admit::release_inputs(&ctx, is_origin, android_queries));
        }
        let files = map.admitted_manifest().map(|(m, _)| {
            m.check_files(app_dir, host)
                .and_then(|()| m.check_assets(app_dir, host, &plan))
        });
        if let Some(Err(why)) = files {
            findings.push(Diagnostic::new(ids::CHECK_FINDING, why));
        } else if matches!(host, "ios" | "macos" | "android") {
            findings.extend(admit::missing_files(&ctx));
        }
        if request.verb == "check"
            && matches!(host, "macos" | "ios" | "android" | "linux" | "windows")
            && !findings.iter().any(is_error)
        {
            if let Err(message) = check_rust_app_code(app_dir, Some(&plan), Some(host), release) {
                findings.push(Diagnostic::new(ids::CHECK_FINDING, message));
            }
        }
        // Another command that runs this check has no such argument.
        let pack = (request.args.get("host-pack")).and_then(|_| request.string("host-pack"));
        let admitted = host == "ios" && !findings.iter().any(is_error);
        if let Some(pack) = pack.filter(|_| admitted && request.verb == "check") {
            findings.extend(release::check_host_pack(
                request,
                app_dir,
                pack,
                &mut requirements,
            ));
        } else if let Some(bundles) = bundles.filter(|_| admitted && from_source) {
            let report = if request.verb == "build" && !request.flag("plan") {
                bundles.validate_groups().map(|()| Value::Null)
            } else {
                bundles.checked(
                    map,
                    &plan,
                    watch.as_ref(),
                    account,
                    !release,
                    release::ios_overrides(request),
                )
            };
            match report {
                Ok(rows) => requirements = rows,
                Err(error) => findings.push(Diagnostic::new(ids::CHECK_FINDING, error.to_string())),
            }
        }
        // `--strict` fails on a warning, so it omits what a shipped app runs without.
        let warn = request.verb == "check" && !request.flag("strict");
        if warn && !findings.iter().any(is_error) {
            let own = |id: &&str| id.starts_with("local/");
            let modules = host == "ios" && plan.package_extensions().values().any(own);
            let refusal = modules.then(|| dev::module_refusal(app_dir, false));
            if let Some(Err((message, setting))) = refusal {
                // Built from a checkout, `exact dev ios` links the whole app instead.
                let fix = Fix::command(
                    "On a Mac, a CLI built from an Exact checkout links this app whole and opens it",
                    Applicability::None,
                    ["exact", "dev", "ios"],
                );
                let finding = Diagnostic::new(ids::CHECK_WARNING, message);
                findings.push(finding.actual(setting.unwrap_or("modules".into())).fix(fix));
            }
            let (mut warned, mut sources) = (contract::unheeded_uses(&plan, host), None);
            if host == "ios" && !is_origin {
                warned.extend(ios::development_styles(&plan, false));
                let manifest = map.admitted_manifest().map(|(m, _)| m);
                warned.extend(ios::unplaced_tabs(&plan, manifest));
                warned.extend(ios::menu_warnings(&plan));
                sources = exact_apple_tool::build::resident::unlinked_sources(&plan, app_dir);
            }
            let warned = contract::by_message(warned).into_iter();
            for (sites, message) in warned.chain(sources.map(|why| ([].into(), why))) {
                let mut ranges = admit::refusal_ranges(&ctx, None, &sites).into_iter();
                let mut warning = Diagnostic::new(ids::CHECK_WARNING, message);
                warning.range = ranges.next();
                findings.push(ranges.fold(warning, |w, range| w.related(range, "Here too.")));
            }
            for (range, message) in map.backdrop_notes(host) {
                let mut note = Diagnostic::new(ids::CHECK_WARNING, message);
                note.range = Some(range);
                findings.push(note);
            }
        }
    }

    // Without an admission the errors are those of a check for no host.
    if request.verb == "check"
        && request.host.is_none()
        && report.ok
        && !findings.iter().any(is_error)
    {
        let app_dir = path.parent().unwrap_or(&request.cwd);
        if path.file_name().and_then(|s| s.to_str()) == Some("app.contract") {
            let manifest_json = contract::Manifest::read(app_dir)
                .ok()
                .map(|m| m.json)
                .unwrap_or(serde_json::Value::Null);
            if let Err(message) = exact_library_build::check_service_grants(
                app_dir,
                &manifest_json,
                exact_library_build::Host::Hostless,
            ) {
                findings.push(Diagnostic::new(ids::CHECK_FINDING, message));
            } else {
                for warning in crate::ops::release::service_probes::app_machine_service_warnings(
                    app_dir,
                    &manifest_json,
                    request.host.as_deref(),
                ) {
                    findings.push(Diagnostic::new(ids::CHECK_WARNING, warning));
                }
                // `exact lsp` and `exact verify` run this check too, and declare no `--release`.
                let release = request.flags.get("release") == Some(&true);
                if let Err(message) = check_rust_app_code(app_dir, None, None, release) {
                    findings.push(Diagnostic::new(ids::CHECK_FINDING, message));
                }
            }
        }
    }
    if let Some(host) = request.host.filter(|_| unchecked.is_none()) {
        platform_arms::explain((&request.cwd, &path, host), session, &mut findings);
    }
    let error_count = findings.iter().filter(|d| is_error(d)).count();
    let overall_ok = report.ok && error_count == 0;
    let mut text = if overall_ok && findings.is_empty() {
        match request.host.as_deref() {
            Some(host) => format!("{target} ({host}): ok"),
            None => format!("{target}: ok"),
        }
    } else {
        unmapped.join("\n")
    };
    if let Some(host) = unchecked {
        text = format!("Fix these errors to see what {host} refuses.\n{text}");
    }
    let mut result = json!({ "file": target, "ok": overall_ok, "errors": error_count, "holes": holes, "grammar": null });
    if let Some((message, report)) = activities {
        text.push('\n');
        text.push_str(&message);
        result["activities"] = report;
    }
    if let Some(profile) = regions {
        text.push('\n');
        text.push_str(&profile.summary());
        result["regions"] = profile.report();
    }
    let mut out = Outcome::new(result, text);
    if overall_ok && requirements.is_object() {
        out.result["bundle_requirements"] = requirements;
        if request.verb == "check" {
            super::show_bundle_requirements(&mut out);
        }
    }
    out.findings = findings;
    (out, tools)
}

fn check_rust_app_code(
    app: &Path,
    host_plan: Option<&exact_plan::Plan>,
    host: Option<&str>,
    release: bool,
) -> Result<(), String> {
    let langs =
        exact_library_build::detect_all_for(app, exact_library_build::Host::for_target(host))?;
    if !langs.iter().any(|(l, _)| l.needs_plans()) {
        return Ok(());
    }
    if !app.join("app.contract").is_file() {
        return Ok(());
    }
    let plans = contract::app_code_plans(app, host_plan, host)?;
    let sdk = contract::root::sdk_root();
    let root = if sdk.join("app-library/sdk/Cargo.toml").is_file() {
        sdk.canonicalize().unwrap_or_else(|_| sdk.to_path_buf())
    } else if host == Some("android") && std::env::var_os("EXACT_TOOLCHAIN_ROOT").is_some() {
        exact_toolchain::manifest(sdk)
            .ok()
            .and_then(|core| {
                exact_toolchain::install_core_parts(
                    sdk,
                    &core,
                    exact_toolchain::Use::AndroidBuild,
                    app,
                )
                .ok()
            })
            .and_then(|mut parts| parts.remove("android-builder").map(|p| p.directory))
            .filter(|dir| dir.join("app-library/sdk/Cargo.toml").is_file())
            .unwrap_or_else(contract::root::checkout)
    } else {
        contract::root::checkout()
    };
    let work = exact_library_build::check_work_dir(app);
    let has_rust = langs
        .iter()
        .any(|(l, _)| *l == exact_library_build::Language::Rust);
    let target = check_rust_target(host, has_rust);
    let crate_type = if host == Some("web") || (host.is_none() && !has_rust) {
        exact_library_build::CrateType::Cdylib
    } else {
        exact_library_build::CrateType::StaticLib
    };
    exact_library_build::Package {
        app,
        root: &root,
        work: &work,
        target: &target,
        crate_type,
        env: &[],
        plans: Some(&plans),
    }
    .check_all(release)
}

fn check_rust_target(host: Option<&str>, has_rust: bool) -> String {
    let native = exact_library_build::host_target();
    let want = match host {
        Some("ios") if cfg!(target_os = "macos") => Some(if cfg!(target_arch = "aarch64") {
            "aarch64-apple-ios-sim"
        } else {
            "x86_64-apple-ios"
        }),
        Some("android") => Some("aarch64-linux-android"),
        Some("web") => Some("wasm32-unknown-unknown"),
        _ => None,
    };
    let Some(want) = want else {
        return native;
    };
    if !has_rust {
        return want.to_owned();
    }
    static SYSROOT: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    let sysroot = SYSROOT.get_or_init(|| {
        std::process::Command::new("rustc")
            .args(["--print", "sysroot"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| std::path::PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()))
    });
    if sysroot
        .as_ref()
        .is_some_and(|s| s.join("lib/rustlib").join(want).is_dir())
    {
        want.to_owned()
    } else {
        native
    }
}

fn fixed_answers(
    app: &Path,
    plan: &exact_plan::Plan,
    manifest: &contract::Manifest,
) -> Option<Diagnostic> {
    let package = manifest.json.pointer("/rust/module/package")?.as_str()?;
    if !exact_core_plan::has_app_sources(plan)
        || !app.join("rust").is_dir()
        || app.join("app.ts").is_file()
        || app.join("app.ibc").is_file()
        || exact_apple_tool::build::app_code::file(app, exact_library_build::Host::Ios).is_some()
    {
        return None;
    }
    let calls = exact_core_plan::app_sources(plan).join(", ");
    let message = format!("iOS ignores the fixed answers for `{package}` in `rust/answers.json`. Use live Rust queries or export {calls} from `app.ts` beside `app.contract`.");
    Some(Diagnostic::new(ids::CHECK_WARNING, message).actual("rust.module.package"))
}
