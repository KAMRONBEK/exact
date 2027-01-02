use super::*;

pub(crate) const COLLECTION_CALL_WINDOW: (&str, &str) = (
    "A collection with callEvents requires one iOS window.",
    "Remove openWindow and links that open new windows, or remove callEvents.",
);

pub(crate) const CONFIRM_LEAVE_REFUSAL: (&str, &str) = (
    "`-exact-confirm-leave` needs a standalone UIKit session.",
    "Keep the pending move in root state and apply it on Discard.",
);

/// What a passed check says about `apple.permissions`.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct PurposeAdvice {
    /// The keys that no selected provider writes to `Info.plist`.
    pub unused: Vec<String>,
    /// The fields that [`local::Packages::short_purposes`] names, with its messages.
    pub short: Vec<(String, String)>,
}

pub(crate) fn push_wakes(plan: &Plan, standalone: bool) -> Result<bool, &'static str> {
    let enabled = modules::push_messages(plan);
    if enabled && (!standalone || exact_apple_stamp::plist::supports_multiple_scenes(plan)) {
        return Err(modules::PUSH_MESSAGE_REFUSAL);
    }
    Ok(enabled)
}

/// Only a checked account partition has a door to fill stream headers.
pub fn check_ios_product(
    plan: &Plan,
    app_dir: &Path,
    is_origin: bool,
    account: bool,
    check_links: bool,
    release: bool,
) -> Result<PurposeAdvice, Vec<IosAdmissionRefusal>> {
    check_ios_bundles(
        plan,
        app_dir,
        is_origin,
        account,
        check_links,
        release,
        None,
    )
}

pub fn check_ios_bundles(
    plan: &Plan,
    app_dir: &Path,
    is_origin: bool,
    account: bool,
    check_links: bool,
    release: bool,
    mut bundles: Option<&mut build::extensions::Bundles>,
) -> Result<PurposeAdvice, Vec<IosAdmissionRefusal>> {
    let app_error = |key, message, guidance| IosAdmissionRefusal {
        key,
        message,
        guidance,
        ..Default::default()
    };
    let manifest = contract::Manifest::read(app_dir).map_err(|message| {
        vec![app_error(
            None,
            message,
            Some("repair app.json before checking iOS".into()),
        )]
    })?;
    let manifest = manifest.for_ios();
    let mut refusals = Vec::new();
    if let Err((pointer, error)) = exact_apple_stamp::stamp::ios_resources(app_dir, &manifest, None)
    {
        refusals.push(IosAdmissionRefusal {
            range: build::manifest_range(app_dir, &pointer),
            ..app_error(Some("host.ios.resources".into()), error.message, None)
        });
    }
    if let Err(message) = build::images::PictureCache::read(&manifest.json, "ios")
        .and_then(|cache| cache.map_or(Ok(()), |c| c.check_ios(plan, is_origin, account)))
    {
        refusals.push(app_error(
            Some("host.ios.pictureCache".into()),
            message,
            None,
        ));
    }
    if let Err(message) = fresh_entry(plan, &manifest.json) {
        refusals.push(app_error(
            Some("start_url".into()),
            message,
            Some("use a path declared in the app's routes".into()),
        ));
    }
    if let Err(message) = build::haptics::Patterns::for_plan(app_dir, &manifest.json, plan) {
        refusals.push(app_error(
            Some("apple.haptics".into()),
            message,
            Some("check the cue and bundle-relative resource paths in app.json".into()),
        ));
    }
    let tier2 = !is_origin && selection::needs_tier2_text(plan);
    match build::check_worlds(app_dir, &manifest.json) {
        Ok((mut rows, _)) => {
            match build::apple_shaders(plan, app_dir, !is_origin) {
                Ok(shaders) => rows.extend(shaders.rows()),
                Err(why) => refusals.push(app_error(Some("shader".into()), why, None)),
            }
            if let Err(message) = build::check_model_calls(app_dir, plan, &rows, "ios") {
                refusals.push(app_error(Some("worlds".into()), message, None));
            }
            if let Err(message) = build::capture_folders(plan, &manifest.json, &rows) {
                refusals.push(app_error(
                    Some("command.captureScreenshot".into()),
                    message,
                    None,
                ));
            }
            refusals.extend(
                build::canvas_refusals(plan, &rows)
                    .into_iter()
                    .map(|message| app_error(Some("surfaces".into()), message, None)),
            );
        }
        Err(finding) => {
            let mut error = app_error(finding.actual, finding.message, finding.expected);
            error.range = finding.range;
            refusals.push(error);
        }
    }
    if let Err(message) = build::queries::ios(app_dir, &manifest, plan, is_origin) {
        refusals.push(app_error(Some("rust.module.package".into()), message, None));
    }
    let gpu = build::draws_with_gpu(&manifest, plan);
    let standalone_drawing = build::standalone_drawing(&manifest.json);
    let canvas = !gpu && selection::app_drawers_requested(plan, app_dir, false);
    if let Err(message) = build::app_code::check_ios(app_dir, plan, &manifest, is_origin, canvas) {
        let key = build::app_code::file_name_in(app_dir).to_owned();
        refusals.push(app_error(Some(key), message, None));
    }
    let standalone = !is_origin && !canvas && standalone_drawing;
    if let Err(message) = push_wakes(plan, standalone) {
        refusals.push(app_error(
            Some(modules::PUSH_MESSAGE.into()),
            message.into(),
            None,
        ));
    }
    if !standalone && exact_core_plan::confirms_leave(plan) {
        refusals.push(app_error(
            Some("prop.confirmLeave".into()),
            CONFIRM_LEAVE_REFUSAL.0.into(),
            Some(CONFIRM_LEAVE_REFUSAL.1.into()),
        ));
    }
    if release || !standalone || build::widgets::alarms::other_widgets(&manifest) {
        if let Err(message) = classify::alarm_countdown(app_dir, plan, false) {
            refusals.push(app_error(Some("local/alarms".into()), message, None));
        }
    }
    if let Err(message) = build::widgets::check(&manifest, plan, standalone) {
        refusals.push(app_error(Some("controls".into()), message, None));
    }
    if let Err(error) = build::widgets::own::check(app_dir, &manifest) {
        refusals.push(app_error(
            Some("widgetBundle".into()),
            error.to_string(),
            None,
        ));
    }
    let shares = standalone || (account && !canvas && !gpu);
    if let Err(message) = build::share_target::check(&manifest.json, plan, shares) {
        refusals.push(app_error(Some("share_target".into()), message, None));
    }
    if let Err(message) = manifest.admit_data_actor(shares, true) {
        refusals.push(app_error(Some("dataActor".into()), message, None));
    }
    let stream =
        build::streams::ios_refusal(&manifest, plan, standalone, shares && account, release);
    refusals.extend(stream);
    if let Err(message) = build::clipboard::select(plan, &manifest.json, standalone) {
        let key = if exact_core_plan::copy_image_required(plan) {
            "command.copyImage"
        } else {
            "command.copyText"
        };
        refusals.push(app_error(Some(key.into()), message, None));
    }
    if let Some((key, message)) =
        build::delivery::check_ios(plan, || build::delivery::configured(app_dir))
    {
        refusals.push(app_error(Some(key.into()), message, None));
    }
    let mut check = |refusal: Option<(&str, &str)>| {
        if let Some((key, message)) = refusal {
            refusals.push(app_error(Some(key.into()), message.into(), None));
        }
    };
    if !standalone_drawing && exact_core_plan::show_file_required(plan) {
        check(Some(build::sharing::SHOW_FILE));
    }
    if !standalone_drawing && !canvas && !is_origin {
        check(classify::unlinked_editor_find(plan));
    }
    check(build::sharing::command_refusal(plan, canvas, is_origin));
    if selection::tab_targets(plan).any(|id| {
        last_prop(plan, &plan.node(id), PropId::DropAccept)
            .and_then(|b| b.direct_text(plan))
            .is_some_and(|t| t != "x-exact/file" && exact_core_plan::file_drop_filter(t))
    }) {
        check(Some(("dropAccept", "Put the file filter on a view. A native iOS tab takes only a local type such as `x-exact/card`.")));
    }
    if !standalone {
        check(classify::unlinked_list_strip(plan));
    }
    if canvas || is_origin {
        check(selection::unlinked_file_drops(plan));
    }
    if canvas {
        if let Err(message) = uikit_motion(plan, canvas) {
            check(Some(("animation", message)));
        }
        for refusal in selection::canvas_traits(plan) {
            check(Some(refusal));
        }
    }
    if canvas || !standalone_drawing {
        check(classify::unlinked_list_pins(plan));
        check(classify::unlinked_list_selection(plan));
        check(classify::unlinked_geometry(plan));
    }
    if standalone && tier2 {
        check(classify::tier2_atom_faces(plan));
    }
    if !standalone {
        match classify::local_push_registration(app_dir, &manifest, plan) {
            Ok(true) => check(Some(("grants", "A module with `requires notifications.push` needs a standalone iOS app. Remove the requirement or build without collections, Canvas or a world."))),
            Err(message) => check(Some(("packages", &message))),
            Ok(false) => {}
        }
        if manifest.handles_background_url_sessions() {
            check(Some(("grants", "app.background-url-session needs a standalone iOS app. Remove the provider or build without collections, Canvas or a world.")));
        }
        if manifest.maps_spotlight() {
            check(Some(("grants", "app.spotlight needs a standalone iOS app. Remove the provider or build without collections, Canvas or a world.")));
        }
        check(classify::unlinked_wakelock(plan));
        check(classify::unlinked_brightness(plan));
        check(classify::unlinked_scene_capture(plan));
        check(classify::unlinked_sounds(plan));
        check(classify::unlinked_field_decorations(plan));
        check(classify::unlinked_atom_faces(plan));
        check(classify::unlinked_orientationlock(plan));
        check(classify::unlinked_pane_choice(plan));
        check(classify::unlinked_visible_visits(plan));
        check(classify::unlinked_inspector_width(plan));
        check(classify::unlinked_sidebar(plan));
        check(classify::unlinked_reader(plan));
    }
    if is_origin
        && links_incoming_calls(plan)
        && exact_apple_stamp::plist::supports_multiple_scenes(plan)
    {
        refusals.push(app_error(
            Some("modules.send".into()),
            COLLECTION_CALL_WINDOW.0.into(),
            Some(COLLECTION_CALL_WINDOW.1.into()),
        ));
    }
    if is_origin {
        refusals.extend(
            exact_module_schema::local::standalone_ios_refusals(plan)
                .map(|(message, fix)| app_error(Some("modules.send".into()), message, Some(fix))),
        );
    }
    let session = match (is_origin, account) {
        (true, true) => Some(Unlinked::AccountCollection),
        (true, false) => Some(Unlinked::Collection),
        _ => canvas.then_some(Unlinked::Drawers),
    };
    if let Some((node, message)) = build::button_metrics::target_error(plan, &manifest) {
        let binding = plan
            .node(node)
            .bindings
            .iter()
            .find(|&id| exact_core_plan::button_size_binding(&plan.binding(id)));
        refusals.push(IosAdmissionRefusal {
            nodes: vec![node],
            binding,
            key: Some("style.control_size".into()),
            message: message.into(),
            guidance: Some(message.into()),
            ..Default::default()
        });
    }
    if exact_core_plan::opens_find(plan)
        && !exact_core_link::reader::selected(plan)
        && !exact_core_plan::native_tables::editor_find(plan)
    {
        refusals.push(app_error(
            Some("command.openFind".into()),
            "On iOS, `openFind` needs an `iframe` or a `textarea -exact-find=true`.".into(),
            Some("Give the requested id to a searchable document or remove `openFind`.".into()),
        ));
    }
    if standalone {
        if let Err(message) = build::reader::uikit_documents(plan, app_dir) {
            let nodes = plan.nodes.iter().enumerate();
            let frames = nodes.filter(|(_, n)| n.node_type == NodeType::WebView as u8);
            refusals.push(IosAdmissionRefusal {
                // The message speaks of one of them.
                nodes: match frames.map(|(id, _)| NodesId(id as u32)).collect::<Vec<_>>() {
                    one if one.len() == 1 => one,
                    _ => Vec::new(),
                },
                key: Some("host.ios.unpresented-iframe".into()),
                message,
                guidance: Some(FRAME_HINT.into()),
                ..Default::default()
            });
        }
    }
    refusals.extend(paste_refusals(plan, canvas, is_origin));
    refusals.extend(inspect_scene(plan, canvas, gpu).refusals);
    if selection::has_node(plan, NodeType::Svg) {
        let (_, vector_refusals) = exact_vector::lower::lower_plan(plan, None);
        refusals.extend(
            vector_refusals
                .into_iter()
                .map(|issue| IosAdmissionRefusal {
                    key: Some("host.ios.vector".into()),
                    message: format!("UIKit cannot draw {}", issue.what),
                    guidance: Some(issue.fix),
                    nodes: vec![NodesId(issue.site)],
                    binding: issue.binding,
                    ..Default::default()
                }),
        );
    }
    let styles = selection::style_refusals_for_product(plan, tier2, canvas);
    let mut styles: BTreeSet<_> = styles.into_iter().collect();
    if is_origin {
        // An origin product links no Tier-2 renderer, so its build refuses each promotion.
        let promotions = selection::tier2_text_promotions(plan);
        styles.extend(promotions.iter().map(|p| (p.node, p.property)));
    }
    for (site, name) in styles {
        let action = touch_action_refusal(plan, site, name);
        let touch_binding = action.as_ref().map(|&(id, _)| id);
        let style = match name {
            "content_transition" => "-exact-content-transition".into(),
            _ => name.replace('_', "-"),
        };
        let binding = touch_binding.or_else(|| style_binding(plan, site, name));
        refusals.push(IosAdmissionRefusal {
            nodes: binding.map(|_| NodesId(site)).into_iter().collect(),
            binding,
            key: Some(format!("host.ios.node.{site}.style.{name}")),
            message: match action {
                Some((_, message)) => message,
                None if binding.is_some() => format!("UIKit cannot present `{style}` here"),
                None => format!("UIKit cannot present `{style}` on plan node {site}"),
            },
            guidance: Some(match name {
                _ if touch_binding.is_some() => TOUCH_ACTION_HINT.into(),
                _ if name.ends_with("DragFor") => format!("Give {name} one literal ancestor id and bind its release action on the handle. A photo also needs transformgeometry and a clipping parent."),
                "rotate" | "rotate_axis" | "layout_transition" if canvas => {
                    let attr = if name == "layout_transition" { "-exact-layout-transition" } else { "rotate" };
                    format!("Remove {attr} from this node or use a product without a Canvas drawer.")
                }
                "rotate" | "rotate_axis" => ROTATION_HINT.into(),
                "visibility" => VISIBILITY_HINT.into(),
                "transition" => {
                    transition_guidance(plan, binding.map(|id| plan.binding(id)).into_iter())
                }
                "transform_origin" => SCALE_ORIGIN_HINT.into(),
                "content_transition" => exact_apple_stamp::classify::NUMERIC_HINT.into(),
                "overflow_wrap" => WRAP_HINT.into(),
                _ => format!("remove `{style}` from this node"),
            }),
            ..Default::default()
        });
    }
    let mut advice = PurposeAdvice {
        unused: if exact_library_build::file(app_dir, exact_library_build::Host::Ios).is_some() {
            Vec::new()
        } else {
            manifest.json["apple"]["permissions"]
                .as_object()
                .map(|entries| entries.keys().cloned().collect())
                .unwrap_or_default()
        },
        short: Vec::new(),
    };
    let mut requests = local::legacy_requests(plan, exact_module_schema::Target::Ios);
    if is_origin {
        requests.uses.clear();
    }
    let first_mode = refusals.len();
    refusals.extend(
        modules::refused_background_modes(&manifest.json).map(|(index, message)| {
            let entry = format!("/host/ios/backgroundModes/{index}");
            IosAdmissionRefusal {
                range: build::manifest_range(app_dir, &entry),
                ..app_error(Some("host.ios.backgroundModes".into()), message, None)
            }
        }),
    );
    // The checks below name the first refused mode again, after their other findings.
    let named = refusals.get(first_mode).map(|r| r.message.clone());
    let is_new = |message: &String| named.as_ref() != Some(message);
    let background = modules::requests_background_audio(&manifest.json);
    // `playback` stops at the background mode of a shared player.
    if background && !standalone {
        refusals.extend(
            classify::unlinked_video_poster(plan)
                .into_iter()
                .chain(classify::unlinked_video_cuts(plan))
                .chain(classify::unlinked_automatic_picture(plan))
                .map(|(key, m)| app_error(Some(key.into()), m.into(), Some(m.into()))),
        );
    }
    let mode_error = match playback(plan, &manifest.json, standalone) {
        Err((_, message)) if background => Some(message.to_owned()),
        Err((key, message)) => {
            refusals.push(app_error(
                Some(key.into()),
                message.into(),
                Some(message.into()),
            ));
            None
        }
        Ok(elements) if background => modules::ios_background_audio(
            &manifest.json,
            modules::provider_ids(plan),
            elements.audio || elements.video_policy || elements.picture,
        )
        .err(),
        Ok(_) => None,
    }
    .filter(is_new);
    let info_keys = exact_apple_stamp::plist::ios_info_keys(&manifest.json);
    let swift_entitlements =
        exact_apple_stamp::plist::swift_code_dict(&manifest.json, "ios", "entitlements");
    let has_watch = manifest.watch().ok().flatten().is_some()
        || manifest.json["code"]["swift"].get("watchos").is_some();
    let watch_info_err = if has_watch {
        exact_apple_stamp::plist::swift_code_dict(&manifest.json, "watchos", "infoPlist").err()
    } else {
        None
    };
    let watch_entitlements_err = if has_watch {
        exact_apple_stamp::plist::swift_code_dict(&manifest.json, "watchos", "entitlements").err()
    } else {
        None
    };
    let mut transport = None;
    let invalid = [
        ("host.ios.backgroundModes", mode_error),
        ("host.ios.infoPlist", info_keys.err()),
        ("code.swift.entitlements", swift_entitlements.err()),
        ("code.swift.watchos.infoPlist", watch_info_err),
        ("code.swift.watchos.entitlements", watch_entitlements_err),
    ];
    if invalid.iter().any(|(_, message)| message.is_some()) {
        for (key, message) in invalid {
            refusals.extend(message.map(|m| app_error(Some(key.into()), m, None)));
        }
        // Package resolution would report the invalid setting again. Check links
        // with the same provider declarations as the iOS build plan.
        if let Err(message) = classify::check_protocols(app_dir, &manifest, plan) {
            refusals.push(app_error(Some("protocol_handlers".into()), message, None));
        }
    } else if bundles.is_some()
        || build::widgets::own::product(&manifest).is_some()
        || !requests.hatches.is_empty()
        || !requests.uses.is_empty()
        || manifest.json.get("protocol_handlers").is_some()
        || manifest.json["share_target"]["claim"] == "acknowledged"
        || (is_origin
            && (links_incoming_calls(plan) || !account && local::calls(plan).any(|row| row.live)))
        || (!is_origin
            && (link::plan_uses_native_views(plan)
                || local::has_calls(plan)
                || local::has_views(plan)))
    {
        match local::check_with_requests(
            plan,
            app_dir,
            exact_module_schema::Target::Ios,
            requests,
            None,
            bundles.as_deref_mut().map(|b| &mut b.modules),
        ) {
            Ok(mut packages) => {
                if let Err(message) = build::widgets::check_shortcuts(
                    &build::activities::for_plan(&manifest, plan, is_origin),
                    plan,
                    &packages,
                ) {
                    refusals.push(app_error(Some("packages".into()), message, None));
                }
                if let Err(message) = packages.check_widget_product(&manifest) {
                    refusals.push(app_error(
                        Some("widgetBundle.product".into()),
                        message,
                        None,
                    ));
                }
                if let Err(message) = packages.select_share_claim(plan, &manifest.json, is_origin) {
                    refusals.push(app_error(Some("share_target.claim".into()), message, None));
                }
                advice
                    .unused
                    .retain(|key| !packages.purposes.contains_key(key));
                advice.short = packages.short_purposes();
                transport = packages.call_transport.take();
                if packages.has_hatches() && !standalone {
                    refusals.push(app_error(
                        Some("host.ios.hatches.standalone".into()),
                        "UIKit element hatches require a standalone UIKit app".into(),
                        Some(
                            "remove `modules/apple/*.swift` hatches or build a standalone UIKit app"
                                .into(),
                        ),
                    ));
                }
                if let Some(bundles) = bundles {
                    bundles.packages = packages;
                }
            }
            Err(errors) => {
                let errors = errors.into_iter().filter(|error| is_new(&error.message));
                refusals.extend(errors.map(IosAdmissionRefusal::from));
            }
        }
    } else if let Err(message) = modules::check_ios_background(&manifest.json, &BTreeSet::new())
        .and_then(|()| modules::ios_remote_notification(&manifest.json, plan))
    {
        if is_new(&message) {
            refusals.push(app_error(None, message, None));
        }
    }
    if let Some(session) = session {
        refusals.extend(unlinked_providers(
            transport.as_deref(),
            plan,
            &manifest,
            session,
        ));
    }
    if standalone && !check_links {
        if let Err(message) = link::check_decorations(plan, exact_core_plan::AdmissionHost::UIKit) {
            refusals.push(app_error(Some("prop.decorations".into()), message, None));
        }
        if let Err(message) = link::check_atoms(plan) {
            refusals.push(app_error(Some("prop.atomFaces".into()), message, None));
        }
    }
    let intents = !is_origin
        && (gpu || check_links)
        && build::lower_app_intents(&manifest, plan, standalone, app_dir)
            .is_ok_and(|v| v.is_some());
    if gpu && !is_origin {
        refusals.extend(unlinked_drawing(plan, DRAWING_LINKS, intents, !check_links));
    }
    return_if!(is_origin || !check_links => refusals.is_empty().then_some(advice).ok_or(refusals));
    let images = build::images::uses_images(plan) || selection::native(plan, "Svg");
    let scene_admission = selection::native(plan, "Head")
        || selection::landmarks(plan)
        || selection::colour_scopes(plan)
        || link::plan_uses_set_scheme(plan);
    // Preflight discards the generated tables. The shared selector covers
    // every presenter that the linker requires on UIKit.
    let native_hints = scene_admission
        || selection::native_hints(plan)
        || classify::unlinked_geometry(plan).is_some();

    let mut paint_gaps = link::ProductGaps::default();
    if let Err(raw) = link::emit_apple_product(
        plan,
        images,
        tier2,
        exact_core_plan::AdmissionHost::UIKit,
        native_hints.then_some(scene_admission),
        link::Reach::Plan,
        intents,
        &mut paint_gaps,
    ) {
        reject_if!(collect_product_refusals(plan, &paint_gaps, &mut refusals) => refusals);
        let (key, guidance) = format_refusal_guidance(&raw);
        let message = match &guidance {
            Some(hint) => format!("exact-core-link did not admit plan whole: {raw}; fix: {hint}"),
            None => format!("exact-core-link did not admit plan whole: {raw}"),
        };
        refusals.push(app_error(key, message, guidance));
    }

    refusals.is_empty().then_some(advice).ok_or(refusals)
}

/// The archive of an app that draws with the GPU, with the readers that the build selects for each
/// plan. The checks above answer for those.
pub(crate) const DRAWING_LINKS: exact_core_plan::Links =
    link::drawing_window(exact_core_plan::StyleColumn::Ios, true)
        .with_clipboard_writer(true)
        .with_wakelock(true)
        .with_orientationlock(true);

/// What a GPU session cannot open. Every app with a GPU canvas has the same links, so the links
/// that Exact generates for the plan do not answer for it.
pub(crate) fn unlinked_drawing(
    plan: &Plan,
    links: exact_core_plan::Links,
    intents: bool,
    shared_refused: bool,
) -> Vec<IosAdmissionRefusal> {
    let refusal = |key: Option<&str>, message, site| IosAdmissionRefusal {
        guidance: key
            .and_then(|key| format_refusal_guidance(key).1)
            .or_else(|| Some("Remove its use or the canvas.".into())),
        key: key.map(Into::into),
        message,
        site,
        ..Default::default()
    };
    let mut sites = BTreeMap::<String, BTreeSet<AdmissionSite>>::new();
    let host = exact_core_plan::AdmissionHost::UIKit;
    let mut admission = match links.admit_on(host, plan, |site, key| {
        sites.entry(key.to_owned()).or_default().insert(site);
    }) {
        Ok(admission) => admission,
        Err(message) => return vec![refusal(None, message, None)],
    };
    // Swift consumes these descriptors before the session opens the plan.
    if intents {
        admission.missing.remove("table.tools");
    }
    // The target check already reports its own gaps. Keep the extra sites that only the GPU lacks.
    if shared_refused && !admission.missing.is_empty() {
        let (target, host) = contract::target_links("ios", plan);
        if let Ok(shared) = target.admit_on(host, plan, |site, key| {
            if let Some(uses) = sites.get_mut(key) {
                uses.remove(&site);
            }
        }) {
            admission.missing.retain(|key, _| {
                !shared.missing.contains_key(key) || sites.get(key).is_some_and(|s| !s.is_empty())
            });
        }
    }
    let mut errors = Vec::new();
    for key in admission.missing.keys() {
        let at = |site| {
            let message = format!("An iOS app with a GPU canvas does not support `{key}`.");
            refusal(Some(key), message, site)
        };
        if let Some(uses) = sites.get(key).filter(|s| !s.is_empty()) {
            errors.extend(uses.iter().map(|&site| at(Some(site))));
        } else {
            errors.push(at(None));
        }
    }
    errors
}
