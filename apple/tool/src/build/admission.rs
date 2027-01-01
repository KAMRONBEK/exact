//! Compile an app's plan for a build and refuse what the chosen product cannot do.
use super::*;
use crate::admit::Unlinked;
use contract::SourceMap;
use exact_plan::Plan;

/// The command that a refusal names to build the app again.
pub(super) fn build_fix(platform: &str) -> [&str; 7] {
    let tool = "exact-apple-tool";
    ["cargo", "run", "-p", tool, "--", "build", platform]
}

pub(super) struct Request<'a> {
    pub(super) source: &'a Path,
    pub(super) app_dir: &'a Path,
    pub(super) manifest: &'a contract::Manifest,
    pub(super) options: Options,
    pub(super) platform: &'a str,
    pub(super) compile_only: bool,
    pub(super) qualify_origin: bool,
    pub(super) shared_host: bool,
    pub(super) resident: Option<(&'a str, &'a Path, &'a prebuilt::Recipe)>,
    pub(super) selected_canvas: Option<&'a canvas::CanvasProduct>,
    pub(super) app_worlds: &'a mut BTreeMap<String, String>,
    pub(super) given: &'a mut GivenToSurfaces,
}

pub(super) struct Admitted {
    /// The plan and its source map, the plan's bytes and its vectors. The reference app has none.
    pub(super) compiled: Option<((Plan, SourceMap), Vec<u8>, Option<Vec<u8>>)>,
    pub(super) origin: Option<origin::Origin>,
    pub(super) haptics: haptics::Patterns,
    pub(super) app_bytecode: Option<Vec<u8>>,
    pub(super) share_handler: Option<Box<share_target::Handler>>,
    pub(super) app_canvas: selection::CanvasSelection,
}

pub(super) fn admit(
    own: &mut core_product::Selected,
    action: &mut BuildAction<'_>,
    request: Request<'_>,
) -> Result<Admitted> {
    let Request {
        source,
        app_dir,
        manifest,
        options,
        platform,
        compile_only,
        qualify_origin,
        shared_host,
        resident,
        selected_canvas,
        app_worlds,
        given,
    } = request;
    let Options {
        development,
        reference,
        ..
    } = options;
    let mut app_canvas = selection::CanvasSelection::default();
    let mut origin = None;
    let mut haptics = haptics::Patterns::default();
    let mut app_bytecode = None;
    let mut share_handler = None;
    let compiled = if reference {
        reject_if!(manifest.json.get("controls").is_some() =>
            Failure::check("Remove controls from the reference app or build a standalone app."));
        reject_if!(manifest.json.get("share_target").is_some() =>
            Failure::check("Remove share_target from the reference app or build a standalone app."));
        None
    } else {
        let fix = build_fix(platform);
        let target = match action {
            _ if resident.is_some() => origin::Target::Resident,
            BuildAction::ModuleHost(..)
            | BuildAction::ModulePreview(..)
            | BuildAction::PhoneHost
            | BuildAction::LinkSimulatorApp
            | BuildAction::LinkOwn(core_product::Own::Core | core_product::Own::DynamicCore)
            | BuildAction::LinkObserved(core_product::Own::Core) => origin::Target::Core,
            #[cfg(test)]
            BuildAction::ListSwift(..) if own.is_core() => origin::Target::Core,
            _ => origin::Target::Standalone(app_dir, compile_only),
        };
        let errors = |errors| Failure::compilation_refusals(errors, &fix);
        let (mut compiled, selected) = if let BuildAction::Embed { compiled, .. } = action {
            let (plan, map) = *compiled.take().expect("one admission per build");
            origin::admit_compiled(
                contract::PortCompiled::Ordinary(plan, map),
                source,
                target,
                qualify_origin,
                errors,
            )?
        } else {
            origin::compile_for_build(None, source, target, qualify_origin, errors)?
        };
        if own.embedded {
            reject_if!(clipboard::clipboard_writer(&compiled.0, &manifest.json)? =>
                Failure::check("Remove copyText, writeText and copyImage or build a standalone iOS app with ExactClipboardAdapter."));
            reject_if!(manifest.json["renderer"] == "uniform" =>
                Failure::check("Remove the uniform renderer from app.json. An embedded session needs native text."));
        }

        haptics = haptics::Patterns::for_plan(app_dir, &manifest.json, &compiled.0)
            .map_err(|e| Failure::finding(e, &["exact", "check", "ios"]))?;
        origin = selected;
        if let Some(cache) =
            images::PictureCache::read(&manifest.json, "ios").map_err(Failure::check)?
        {
            reject_if!(own.embedded =>
                Failure::check("Remove host.ios.pictureCache or build a standalone app. An embedded session supplies its own transport."));
            cache
                .check_ios(
                    &compiled.0,
                    origin.is_some(),
                    origin.as_ref().is_some_and(|o| o.account.is_some()),
                )
                .map_err(Failure::check)?;
            own.config.picture_cache = true;
        }
        if let Some(origin) = &mut origin {
            own.leave_core(manifest)?;
            // An account needs a sign-out path that clears the shared snapshots.
            own.config.uikit.widget_values &= origin.account.is_none();
            origin.archive.widget_values = own.config.uikit.widget_values;
        }
        *given = given_to_surfaces(&compiled.0, &compiled.1);
        given
            .read_shaders(
                &compiled.0,
                app_dir,
                origin.is_none() && !shared_host && selected_canvas.is_none(),
            )
            .map_err(Failure::check)?;
        app_worlds.extend(given.shaders.rows());
        let gpu = !app_worlds.is_empty();
        let canvas = selected_canvas.is_some()
            || (!gpu && selection::app_drawers_requested(&compiled.0, app_dir, compile_only));
        let app = !shared_host && !canvas;
        let standalone = app && origin.is_none() && standalone_drawing(&manifest.json);
        // Only the scene of an account origin opens the inbox.
        let shares =
            standalone || (app && !gpu && origin.as_ref().is_some_and(|o| o.account.is_some()));
        manifest
            .admit_data_actor(shares, development)
            .map_err(|why| Failure::finding(why, &fix))?;
        own.config.data_actor = manifest.data_actor();
        own.config.event_streams = (streams::rows(
            manifest,
            &compiled.0,
            standalone,
            shares && !standalone,
            development,
        ))
        .map_err(|why| Failure::finding(why, &fix))?;
        if let Some(origin) = &mut origin {
            origin.account_streams.clone_from(&own.config.event_streams);
        }
        own.set_tools(
            widgets::tools::lower(manifest, &compiled.0, standalone, app_dir)
                .map_err(|(_, why)| Failure::check(why))?,
        );
        // Only the wire plan omits the descriptors consumed by Swift.
        let bytes = if own.tools.is_some() {
            let tools = std::mem::take(&mut compiled.0.tools);
            let bytes = compiled.0.encode();
            compiled.0.tools = tools;
            bytes
        } else {
            compiled.0.encode()
        };
        if !shared_host {
            app_code::check_ios(app_dir, &compiled.0, manifest, origin.is_some(), canvas)
                .map_err(|why| Failure::finding(why, &fix))?;
            own.config.queries = queries::ios(app_dir, manifest, &compiled.0, origin.is_some())
                .map_err(|why| Failure::finding(why, &fix))?;
        }
        if own.config.queries.is_none() && origin.as_ref().is_none_or(|o| o.account_sources) {
            let host_answers = own.embedded && origin.is_none();
            app_bytecode = app_bytecode::resolve_for_host(
                app_dir,
                &compiled.0,
                &compiled.1,
                development,
                resident.is_some(),
                host_answers,
                "ios",
            )
            .map_err(|why| Failure::finding(why, &fix))?;
        }
        if let Some(account) = origin.as_mut().filter(|o| o.account_sources) {
            account.account_secrets = super::app_secrets(app_bytecode.as_deref());
        }
        if !compile_only {
            exact_apple_stamp::classify::alarm_countdown(app_dir, &compiled.0, false)
                .map_err(Failure::check)?;
        }
        widgets::check(manifest, &compiled.0, standalone && development).map_err(Failure::check)?;
        if resident.is_none() && (!compile_only || manifest.json.get("share_target").is_some()) {
            publication::check_extensions(app_dir, manifest, &compiled.0, shares)?;
            share_handler = share_target::handler(&manifest.json, &compiled.1)
                .map_err(Failure::check)?
                .map(Box::new);
        }
        reject_if!(gpu && resident.is_some() =>
            Failure::check(super::resident::DRAWS_IN_RUST));
        own.set_worlds(gpu);
        own.config.world_models =
            check_model_calls(app_dir, &compiled.0, app_worlds, "ios").map_err(Failure::check)?;
        if let Some(why) = canvas_refusals(&compiled.0, app_worlds).into_iter().next() {
            return Err(Failure::check(why));
        }
        // Before the kind refusals: this one names each canvas and its surface.
        if selected_canvas.is_none() && !gpu {
            app_canvas = selection::app_canvas(
                &compiled.0,
                app_dir,
                compile_only,
                own.config.queries.as_deref(),
            )?;
        }
        let has_canvas = selected_canvas.is_some() || !app_canvas.drawers.is_empty();
        own.config.uikit.widget_values &= selected_canvas.is_none();
        if let Some((_, message)) = button_metrics::target_error(&compiled.0, manifest) {
            return Err(Failure::finding(message, &fix));
        }
        if !has_canvas && !gpu {
            crate::recorded_canvas::check_plan(&compiled.0)
                .map_err(|error| Failure::finding(error, &fix))?;
        }
        let mut refusals = crate::admit::canvas_refusals(&compiled.0, has_canvas);
        let tier2_promotions = if resident.is_none() && !reference {
            selection::tier2_text_promotions(&compiled.0)
        } else {
            Vec::new()
        };
        if !tier2_promotions.is_empty() && !own.is_tier2() {
            let diagnostic = selection::format_tier2_promotion_diagnostic(&tier2_promotions);
            reject_if!(own.embedded => Failure::check(format!(
                "{diagnostic}. Remove these styles or build a standalone iOS app with Tier-2 text."
            )));
            if origin.is_some() || has_canvas {
                let kind = if origin.is_some() { "origin" } else { "Canvas" };
                refusals.push(format!(
                    "{diagnostic} ({kind} products do not link Tier-2 text archives yet)"
                ));
            } else if own.promote_tier2() {
                eprintln!("exact-apple-tool: {diagnostic}");
            }
        }
        if manifest.json["renderer"] == "uniform" && resident.is_none() && !reference {
            if let Some(message) = crate::admit::uniform_stroke_refusal(&compiled.0) {
                refusals.push(message.into());
            }
            let ordinary = origin.is_none() && !has_canvas && !gpu;
            if ordinary && (own.is_tier2() || own.promote_tier2()) {
                own.config.uniform = true;
            } else {
                refusals.push(
                    "The uniform renderer draws no iOS app with a canvas or a collection yet. \
                     Remove `renderer` from app.json."
                        .into(),
                );
            }
        }
        let styles = selection::style_refusals_for_product(&compiled.0, own.is_tier2(), has_canvas);
        if !styles.is_empty() {
            let names: Vec<_> = styles
                .iter()
                .map(|(node, name)| format!("{name} on plan node {node}"))
                .collect();
            refusals.push(format!(
                "{}; remove those styles or add their scene and applier translation",
                names.join(", ")
            ));
        }
        let check = ["exact", "check", "ios", &source.to_string_lossy()];
        let session = match &origin {
            Some(origin) if origin.account.is_some() => Some(Unlinked::AccountCollection),
            Some(_) => Some(Unlinked::Collection),
            None => has_canvas.then_some(Unlinked::Drawers),
        };
        (own.config.uikit.bar_menus, own.packages) = crate::admit::check_product(
            &compiled,
            app_dir,
            has_canvas,
            gpu,
            own.tools.is_some(),
            session.map(|session| (manifest, session)),
            refusals,
            &check,
        )?;
        let manifest = &*activities::for_plan(manifest, &compiled.0, origin.is_some());
        own.config.script_streams = compiled.1.imports_module_stream();
        own.packages.script_streams = own.config.script_streams;
        own.activity_presses = activities::pressed(manifest);
        widgets::check_shortcuts(manifest, &compiled.0, &own.packages).map_err(Failure::check)?;
        own.packages
            .check_widget_product(manifest)
            .map_err(Failure::check)?;
        own.packages
            .select_share_claim(&compiled.0, &manifest.json, origin.is_some())
            .map_err(Failure::check)?;
        if origin.as_ref().is_some_and(|o| o.account_files) {
            own.account_files = true;
            // The host keeps the files itself. The record still names what an update may call.
            let receipt = own.packages.receipt.take();
            own.packages = Default::default();
            own.packages.receipt = receipt;
        }
        #[cfg(target_os = "macos")]
        if development && !compile_only && !shared_host && resident.is_none() {
            own.packages
                .prepare_editor(app_dir, exact_module_schema::Target::Ios)
                .map_err(Failure::check)?;
        }
        own.configure_plan_providers(
            &compiled.0,
            &manifest.json,
            (has_canvas, resident.is_some(), origin.is_some()),
        )
        .map_err(|message| Failure::finding(message.to_string(), &fix))?;
        if resident.is_none() {
            origin::admit_mapped(&compiled, origin.as_ref(), own.tools.is_some(), |reason| {
                Failure::finding(format!("iOS core engine cannot admit plan: {reason}"), &fix)
            })?;
        }
        let vector_data = own.vector_data(&compiled.0, resident.is_some(), has_canvas)?;
        Some((compiled, bytes, vector_data))
    };
    Ok(Admitted {
        compiled,
        origin,
        haptics,
        app_bytecode,
        share_handler,
        app_canvas,
    })
}
