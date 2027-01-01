use super::{parse_nm_symbol_line, HashSet, Result};
use exact_core_plan::{
    lists, needs_date_picker, needs_file_picker, needs_time_picker, open_url_required,
    orientationlock_required, share_required, show_file_required, uses_show_picker,
    wakelock_required, window_requests_required,
};
use exact_plan::Plan;

pub(super) fn product(
    plan: &Plan,
    host_dev: bool,
    dex: &HashSet<String>,
    symbols: &str,
) -> Result<()> {
    use exact_core_plan::{
        node_bindings,
        vocab::{NodeType, PropId},
        BindingKey,
    };
    let required = host_dev || crate::needs_gestures(plan);
    let mut exports = symbols.lines().filter_map(parse_nm_symbol_line);
    // Both variants declare native methods. Only the full controller reads eight sample values.
    let fix = if required { "add" } else { "remove" };
    if dex.contains("exact.android.GestureController$StyleSlot") != required {
        return Err(format!("{fix} the DEX gesture controller for this plan"));
    }
    for name in [
        "Java_exact_android_Native_gestureCreate",
        "Java_exact_android_Native_gestureSetBoxStyle",
    ] {
        if exports.clone().any(super::exports(name)) != required {
            return Err(format!("{fix} JNI export {name}"));
        }
    }
    if !exports.any(|s| s == ('R', "EXACT_MARKDOWN"))
        && plan.nodes.iter().any(|node| {
            node.node_type == NodeType::Text as u8
                && node_bindings(plan, &node)
                    .any(|b| b.is_prop(PropId::Markup) && b.direct_text(plan) != Some("none"))
        })
    {
        return Err("Rebuild the Android library with Markdown for this plan.".into());
    }
    Ok(())
}

/// The view and the calls of an app's own surfaces are in that app alone.
pub(crate) fn surfaces(
    required: bool,
    plan: &Plan,
    dex: &HashSet<String>,
    symbols: &str,
) -> Result<()> {
    let models = crate::world_table::sends_models(plan)?;
    // R8 can inline the download controller. Both JNI classes keep their names.
    reject_if!(!models && dex.contains("dev.exact.shell.ModelDownloads") =>
        "remove DEX class dev.exact.shell.ModelDownloads for this app's surfaces");
    let editor = required && crate::plan::surface_keyboard(plan);
    for (class, needed) in [
        ("dev.exact.shell.WorldModels", models),
        ("exact.android.WorldModelNative", models),
        (super::APP_SURFACE_CLASS, required),
        ("exact.android.SurfaceNative", required),
        ("dev.exact.shell.ExactSurfaceText", editor),
        ("exact.android.SurfaceKeyboard", editor),
    ] {
        if dex.contains(class) != needed {
            let fix = if needed { "add" } else { "remove" };
            return Err(format!("{fix} DEX class {class} for this app's surfaces"));
        }
    }
    for (class, methods, needed) in [
        ("SurfaceNative", ["takeShown", "report"], required),
        ("WorldModelNative", ["take", "answer"], models),
    ] {
        for method in methods {
            let name = format!("Java_exact_android_{class}_{method}");
            let mut exports = symbols.lines().filter_map(parse_nm_symbol_line);
            if exports.any(super::exports(&name)) != needed {
                let fix = if needed { "add" } else { "remove" };
                return Err(format!(
                    "{fix} JNI export {name} for the surfaces of app.json"
                ));
            }
        }
    }
    Ok(())
}

/// The reader of `event_streams` is in an app that carries `rows` for it, and in no other. Its
/// WebSocket client is in an app with a row that ends in `socket`, and in no other. `declared` has
/// the rows of `app.json`, when the check knows the app's folder.
pub(crate) fn streams(
    rows: Option<&crate::verify::Entry>,
    declared: Option<&str>,
    dex: &HashSet<String>,
    symbols: &str,
) -> Result<()> {
    let required = rows.is_some();
    let mut text = Vec::new();
    if let Some(rows) = rows {
        rows.extract(&mut text)?;
        reject_if!(text.is_empty() => "{} is empty", rows.name);
    }
    reject_if!(declared.is_some_and(|rows| rows.as_bytes() != text) =>
        "assets/event-streams disagrees with app.json. Rebuild the APK.");
    let sockets = (text.split(|&byte| byte == b'\n')).any(|row| row.ends_with(b" socket"));
    for (name, required) in [("StreamNative", required), ("SocketStream", sockets)] {
        let class = format!("exact.android.{name}");
        if dex.contains(&class) != required {
            let fix = if required { "add" } else { "remove" };
            return Err(format!("{fix} DEX class {class} for event_streams"));
        }
    }
    let fix = if required { "add" } else { "remove" };
    for method in ["declare", "take", "input"] {
        let name = format!("Java_exact_android_StreamNative_{method}");
        let mut exports = symbols.lines().filter_map(parse_nm_symbol_line);
        if exports.any(super::exports(&name)) != required {
            return Err(format!("{fix} JNI export {name} for event_streams"));
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn verify(plan: &Plan, calls: bool, dex: &HashSet<String>, symbols: &str) -> Result<()> {
    bridges(plan, &[], calls, false, dex, symbols)
}

/// The bridge of an app that shows live activities (LLP 1126.001 WP12).
pub(super) const LIVE_UPDATES: &str = "exact.android.LiveUpdateNative";

fn bridge_classes(
    plan: &Plan,
    widgets: &[Plan],
    calls: bool,
    dex: &HashSet<String>,
) -> impl IntoIterator<Item = (&'static str, bool, &'static [&'static str])> {
    let placement = lists::places(plan);
    let settings = plan.root_settings_required();
    let delivery = dex.contains(super::delivery::APPLICATION);
    let refusals = delivery && exact_core_plan::host_facts::reads_delivery_refusal(plan);
    let wall_clock = exact_core_link::plan_uses_android_wall_clock(plan)
        || exact_core_plan::host_facts::reads_bundle_version(plan);
    let sounds = exact_core_plan::sounds_required(plan);
    let progress =
        (std::iter::once(plan).chain(widgets)).any(exact_core_link::plan_uses_android_progress);
    let widgets = dex.contains(super::widgets::NATIVE);
    // `verify_hybrid` compares a plan that uses activities with app.json, which declares them.
    let live_updates = exact_core_plan::uses_activities(plan) && dex.contains(LIVE_UPDATES);
    let page = exact_core_plan::host_facts::reads_window_visibility(plan);
    let picture = exact_core_plan::native_tables::android_picture(plan);
    let players = exact_core_plan::native_tables::uses_player_events(plan);
    let scheme = exact_core_link::plan_uses_set_scheme(plan);
    let motion = exact_core_link::plan_uses_reduced_motion(plan);
    let pointers = (plan.resources.iter()).any(|r| exact_core_plan::reads_pointers(plan, &r));
    let layers = exact_core_plan::reads_points(plan)
        && (exact_core_link::plan_uses_dialogs(plan)
            || exact_core_link::plan_uses_route_sheets(plan));
    let screen_sample = exact_core_plan::plan_reads_orientation(plan)
        || exact_core_link::plan_uses_large_text(plan);
    // These bridges use the JNI short name. No identifier needs escaping.
    let classes: [(&str, bool, &[&str]); _] = [
        ("ProgressKt", progress, &[]),
        ("ProgressStubKt", false, &[]),
        ("TogglesKt", exact_core_plan::needs_toggle(plan), &[]),
        ("TogglesStubKt", false, &[]),
        ("StateWordsKt", exact_core_plan::two_states(plan), &[]),
        ("StateWordsStubKt", false, &[]),
        ("SliderKt", exact_core_plan::needs_slider(plan), &[]),
        ("SliderStubKt", false, &[]),
        ("SpinbuttonKt", exact_core_plan::own_spinbutton(plan), &[]),
        ("SpinbuttonStubKt", false, &[]),
        ("ButtonValueKt", exact_core_plan::button_value(plan), &[]),
        ("ButtonValueStubKt", false, &[]),
        ("InterestKt", exact_core_plan::interest_hints(plan), &[]),
        ("InterestStubKt", false, &[]),
        ("DescriptionKt", exact_core_plan::descriptions(plan), &[]),
        ("DescriptionStubKt", false, &[]),
        ("ExactPickerHost", needs_date_picker(plan), &[]),
        ("ExactPickerHostStubKt", false, &[]),
        ("FileInputHost", needs_file_picker(plan), &[]),
        ("DropHost", exact_core_plan::needs_file_drops(plan), &[]),
        ("FileDropsStubKt", false, &[]),
        ("FilePickerStubKt", false, &[]),
        ("FileFoldersKt", exact_core_plan::folder_input(plan), &[]),
        ("FileFoldersStubKt", false, &[]),
        ("ShowPickerKt", uses_show_picker(plan), &[]),
        ("ShowPickerStubKt", false, &[]),
        ("TimePickerKt", needs_time_picker(plan), &[]),
        ("TimePickerStubKt", false, &[]),
        ("SelectHost", exact_core_link::plan_uses_select(plan), &[]),
        ("SelectMenuStubKt", false, &[]),
        (
            "KeyframesNative",
            exact_core_link::plan_uses_entry_keyframes(plan),
            &["play", "fill"],
        ),
        ("KeyframesStubKt", false, &[]),
        (
            "AnimationStartKt",
            exact_core_link::plan_uses_animation_start(plan),
            &[],
        ),
        ("AnimationStartStubKt", false, &[]),
        (
            "ListNative",
            exact_core_link::plan_uses_box_lists(plan)
                && exact_core_plan::presentation::uses_list_transition(plan),
            &["observe"],
        ),
        ("ListTransitionsStubKt", false, &[]),
        (
            "ExitNative",
            exact_core_link::plan_uses_exits(plan),
            &["play", "sample", "address", "turn", "back", "end"],
        ),
        ("ExitMotionStubKt", false, &[]),
        ("PlacementNative", placement, &["scale", "answer", "scroll"]),
        ("SettingsNative", settings, &["createApp"]),
        ("ExactDelivery", delivery, &["bindRelease"]),
        ("RefusalNative", refusals, &["set", "show"]),
        (
            "ReminderClicks",
            exact_module_schema::local::notification_clicks(plan),
            &["activate"],
        ),
        ("LocalCalls", calls, &["take", "complete", "sample"]),
        ("app.GeneratedLocalCalls", calls, &[]),
        (
            "orientation.OrientationNative",
            orientationlock_required(plan),
            &["observe"],
        ),
        ("power.WakeNative", wakelock_required(plan), &["takeDelta"]),
        (
            "power.WindowNative",
            window_requests_required(plan),
            &["capture", "brightness"],
        ),
        (
            "LiveUpdateNative",
            live_updates,
            &["take", "answer", "running"],
        ),
        ("LiveUpdateStubKt", false, &[]),
        (
            "MarkdownNative",
            exact_core_link::plan_uses_markdown_field(plan),
            &["style", "format"],
        ),
        ("FieldToolbarStubKt", false, &[]),
        ("MarkdownFieldStubKt", false, &[]),
        ("PageNative", page, &["set"]),
        ("ExactPageStubKt", false, &[]),
        (
            "SlotNative",
            exact_core_link::plan_uses_native_slots(plan),
            &["offer"],
        ),
        ("NativeSlotsStubKt", false, &[]),
        (
            "FrameCountNative",
            exact_core_plan::host_facts::reads_frames(plan),
            &["open", "add", "close", "refresh"],
        ),
        ("FrameCountsStubKt", false, &[]),
        ("PlayerNative", players, &["report"]),
        ("PlayerReportsStubKt", false, &[]),
        ("MediaSeekStubKt", false, &[]),
        // It holds the only PNG encoder of the host.
        (
            "CanvasCaptures",
            exact_core_plan::uses_canvas_capture(plan),
            &[],
        ),
        ("CanvasCaptureStubKt", false, &[]),
        ("MotionTransactionStubKt", false, &[]),
        // Without a player there is only a layout or an exit to follow.
        (
            "MotionResultsNative",
            exact_core_plan::uses_motion_results(plan) && crate::needs_gestures(plan),
            &["tracks"],
        ),
        ("MotionResultsStubKt", false, &[]),
        ("PlaybackLevelStubKt", false, &[]),
        ("VideoAlphaStubKt", false, &[]),
        ("VideoCutsStubKt", false, &[]),
        ("VideoPartStubKt", false, &[]),
        ("PictureNative", picture, &["unavailable"]),
        ("VideoPictureStubKt", false, &[]),
        ("VideoPosterStubKt", false, &[]),
        ("VideoStartStubKt", false, &[]),
        ("SchemeNative", scheme, &["take"]),
        ("AppSchemeStubKt", false, &[]),
        ("MotionNative", motion, &["set"]),
        ("MotionPreferenceStubKt", false, &[]),
        (
            "CornerNative",
            exact_core_plan::uses_display_corner(plan),
            &["set"],
        ),
        ("DisplayCornerStubKt", false, &[]),
        ("ScreenTurnNative", screen_sample, &["set"]),
        ("ScreenTurnStubKt", false, &[]),
        ("PointersNative", pointers, &["set"]),
        ("PointersStubKt", false, &[]),
        ("LayerNative", layers, &["show"]),
        ("LayerPlacesStubKt", false, &[]),
        ("WallClockNative", wall_clock, &["create", "refresh"]),
        (
            "HapticNative",
            exact_core_plan::haptic_commands_required(plan),
            &["take"],
        ),
        ("HapticsStubKt", false, &[]),
        ("SoundNative", sounds, &["take", "files"]),
        ("SoundOutput", sounds, &[]),
        ("SoundsStubKt", false, &[]),
        ("WidgetValuesNative", widgets, &["read", "placed"]),
        ("WidgetValuesStubKt", false, &[]),
        (
            "OpenUrlNative",
            open_url_required(plan) || share_required(plan) || show_file_required(plan),
            &["take"],
        ),
        // The sheet reads from OpenUrlNative too, so its own class tells the two readers apart.
        ("ShareKt", share_required(plan), &[]),
        ("ShareStubKt", false, &[]),
        ("SharePicturesStubKt", false, &[]),
        ("ShowFileKt", crate::lends_files(plan), &[]),
        ("ShowFileStubKt", false, &[]),
        ("LaunchQueueStubKt", false, &[]),
    ];
    classes
}

/// `widgets` has the plans of the home screen widgets, which can draw a progress the app does not.
pub(crate) fn bridges(
    plan: &Plan,
    widgets: &[Plan],
    calls: bool,
    all_features: bool,
    dex: &HashSet<String>,
    symbols: &str,
) -> Result<()> {
    let exports: HashSet<_> = symbols
        .lines()
        .filter_map(parse_nm_symbol_line)
        .filter_map(|(ty, name)| matches!(ty, 'T' | 'W').then_some(name))
        .collect();
    for (class, required, methods) in bridge_classes(plan, widgets, calls, dex) {
        let name = format!("exact.android.{class}");
        let fix = if required { "add" } else { "remove" };
        if dex.contains(&name) != required && (required || !all_features) {
            return Err(format!("{fix} DEX class {name}"));
        }
        for method in methods {
            let symbol = format!("Java_{}_{method}", name.replace('.', "_"));
            if exports.contains(symbol.as_str()) != required && (required || !all_features) {
                return Err(format!("{fix} JNI export {symbol}"));
            }
        }
    }
    use crate::native_views::sharing;
    let sanitizes = |call| exact_module_schema::local::sanitizes_clipboard(plan, call);
    let html = sanitizes(exact_pkg_clipboard::WRITE_HTML);
    let png = sanitizes(exact_pkg_clipboard::WRITE_PNG);
    let class = "exact.modules.exact_clipboard.ExactClipboardSanitizer";
    let fix = |needed| if needed { "add" } else { "remove" };
    for (class, needed) in [
        (class, html || png),
        (sharing::CLASS, sharing::used(plan)),
        (sharing::SHOWN_CLASS, crate::lends_files(plan)),
    ] {
        if dex.contains(class) != needed {
            return Err(format!("{} DEX class {class}", fix(needed)));
        }
    }
    if let Some(symbol) = exports.iter().find(|s| s.starts_with("exact_clipboard_")) {
        return Err(format!("remove unused clipboard export {symbol}"));
    }
    for (method, needed) in [
        ("sanitizeHtml", html),
        ("plainText", html),
        ("sanitizePng", png),
    ] {
        let symbol =
            format!("Java_exact_modules_exact_1clipboard_ExactClipboardSanitizer_{method}");
        if exports.contains(symbol.as_str()) != needed {
            let fix = fix(needed);
            return Err(format!("{fix} JNI export {symbol}"));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "wake_tests.rs"]
mod tests;
