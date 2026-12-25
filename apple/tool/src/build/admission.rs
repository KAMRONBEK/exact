//! Compile an app's plan for a build and refuse what the chosen product cannot do.
use super::*;
use contract::SourceMap;
use exact_plan::Plan;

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
    pub(super) app_worlds: &'a BTreeMap<String, String>,
}

pub(super) struct Admitted {
    /// The plan and its source map, the plan's bytes and its vectors. The reference app has none.
    pub(super) compiled: Option<((Plan, SourceMap), Vec<u8>, Option<Vec<u8>>)>,
    pub(super) origin: Option<origin::Origin>,
    pub(super) haptics: haptics::Patterns,
    pub(super) app_bytecode: Option<Vec<u8>>,
    pub(super) share_code: Option<share_target::ShareCode>,
    pub(super) standalone_drawers: Vec<String>,
}

pub(super) fn admit(
    own: &mut core_product::Selected,
    action: &BuildAction<'_>,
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
    } = request;
    let Options {
        development,
        reference,
        ..
    } = options;
    let mut standalone_drawers = Vec::new();
    let mut origin = None;
    let mut haptics = haptics::Patterns::default();
    let mut app_bytecode = None;
    let mut share_code = None;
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
            BuildAction::ModuleHost(_)
            | BuildAction::LinkPath { core: true, .. }
            | BuildAction::LinkSimulatorApp
            | BuildAction::LinkOwn(core_product::Own::Core | core_product::Own::DynamicCore)
            | BuildAction::LinkObserved(core_product::Own::Core) => origin::Target::Core,
            #[cfg(test)]
            BuildAction::ListSwift(..) => origin::Target::Core,
            _ => origin::Target::Standalone(app_dir, compile_only),
        };
        let (compiled, selected) =
            origin::compile_for_build(None, source, target, qualify_origin, |errors| {
                Failure::compilation_refusals(errors, &fix)
            })?;
        reject_if!(qualify_origin && selected.is_none() =>
            "origin qualification requires a collection envelope".into());

        haptics = haptics::Patterns::for_plan(app_dir, &manifest.json, &compiled.0)
            .map_err(|e| Failure::finding(e, &["exact", "check", "ios"]))?;
        origin = selected;
        let standalone = !shared_host
            && origin.is_none()
            && selected_canvas.is_none()
            && app_worlds.is_empty()
            && !selection::app_drawers_requested(&compiled.0, app_dir, compile_only);
        manifest
            .admit_data_actor(standalone, development)
            .map_err(|why| Failure::finding(why, &fix))?;
        own.config.data_actor = manifest.data_actor().map(str::to_owned);
        let bytes = compiled.0.encode();
        if origin.as_ref().is_none_or(|o| o.account_sources) {
            app_bytecode = app_bytecode::resolve(
                app_dir,
                &compiled.0,
                &compiled.1,
                development,
                resident.is_some(),
            )
            .map_err(|why| Failure::finding(why, &fix))?;
        }
        widgets::check(manifest, &compiled.0, standalone && development).map_err(Failure::check)?;
        if resident.is_none() && (!compile_only || manifest.json.get("share_target").is_some()) {
            publication::check_extensions(&manifest.json, &compiled.0, standalone)?;
            share_code = share_target::handler(&manifest.json, &compiled.1, true, development)
                .map_err(Failure::check)?;
        }
        let has_world = !app_worlds.is_empty();
        reject_if!(has_world && resident.is_some() =>
            "resident iOS sessions cannot mount declared worlds; build a standalone iOS app instead".into());
        own.set_worlds(has_world);
        // Before the kind refusals: this one names each canvas and its surface.
        if selected_canvas.is_none() && !has_world {
            standalone_drawers = selection::app_canvas(&compiled.0, app_dir, compile_only)?;
        }
        let has_canvas = selected_canvas.is_some() || !standalone_drawers.is_empty();
        if let Some((_, message)) = button_metrics::target_error(&compiled.0, manifest) {
            return Err(Failure::finding(message, &fix));
        }
        if !has_canvas && !has_world {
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
            if origin.is_some() || has_canvas {
                let kind = if origin.is_some() { "origin" } else { "Canvas" };
                refusals.push(format!(
                    "{diagnostic} ({kind} products do not link Tier-2 text archives yet)"
                ));
            } else if own.promote_tier2() {
                eprintln!("exact-apple-tool: {diagnostic}");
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
        (own.config.bar_menus, own.packages) = crate::admit::check_product(
            &compiled, app_dir, has_canvas, has_world, refusals, &check,
        )?;
        if origin.as_ref().is_some_and(|o| o.account_files) {
            own.account_files = true;
            own.packages = Default::default();
        }
        own.configure_plan_providers(
            &compiled.0,
            &manifest.json,
            (has_canvas, resident.is_some(), origin.is_some()),
        )
        .map_err(|message| Failure::finding(message.to_string(), &fix))?;
        if resident.is_none() {
            origin::admit_mapped(&compiled, origin.as_ref(), |reason| {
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
        share_code,
        standalone_drawers,
    })
}
