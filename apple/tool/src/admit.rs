//! Pure iOS target admission check shared with `exact check ios` (`LLP 1258.003` D4.2/D4.3).

use crate::build::native_views::local;
use crate::{build, selection};
use contract::binding_declarations;
use exact_apple_stamp::classify::{touch_action_refusal, TOUCH_ACTION_HINT};
pub use exact_apple_stamp::popovers::last_prop;
use exact_apple_stamp::popovers::{self, all_closed_words, node_scope, single_constant_word};
use exact_core_link::{self as link, PaintGap, COMPUTED, FILTER_VALUE};
use exact_core_plan::{AdmissionSite, BindingKey};
use exact_diag::Range;
use exact_module_schema::local as modules;
use exact_plan::{NodesId, NodesRow, Plan};
use exact_scene::{Host, Kind, Role};
use exact_schema::{ControlKind, NodeType, PropId, StyleId};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use AdmissionSite::{Binding, NodeBinding};

/// One structured iOS target admission refusal with actionable guidance.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IosAdmissionRefusal {
    pub key: Option<String>,
    /// A manifest value has an app-relative source range instead of plan nodes.
    pub range: Option<Range>,
    pub message: String,
    pub guidance: Option<String>,
    pub nodes: Vec<exact_plan::NodesId>,
    /// Specific operand of a single-node refusal, when the compiler knows it.
    pub binding: Option<exact_plan::BindingsId>,
    /// An engine refusal can identify a binding, handler or resource without a node.
    pub site: Option<AdmissionSite>,
}

impl IosAdmissionRefusal {
    /// Preserve a compiler-selected operand while mapping the other refusals to their nodes.
    pub fn sites(&self) -> impl Iterator<Item = AdmissionSite> + '_ {
        self.site
            .into_iter()
            .chain(self.nodes.iter().map(|&node| match self.binding {
                Some(id) => NodeBinding(node, id),
                None => AdmissionSite::Node(node),
            }))
    }
}

pub(crate) const STANDALONE_BUILD: &str = "From an Exact checkout, build a standalone app with `cargo run --locked -p exact-apple-tool -- build simulator --app <path/to/app.contract> development`.";

const WRAP_HINT: &str = "Write a literal `overflow-wrap=\"anywhere\"` or `\"break-word\"` on the outermost `text` of the paragraph.";

const TIMELINE_HINT: &str = "This host cannot drive keyframes from a scroll offset. Remove the timeline declarations to use timed keyframes, or target iOS.";

const ROTATION_HINT: &str = "Use one `rotate` declaration with a finite number of degrees, a literal angle or a choice between literal angles. On macOS and on iOS gesture nodes, rotate around the z axis. If the guard reads a component prop, rotate a wrapper in the caller. Give the dataset literal keys and vary only their values. Move nonzero rotations off the transformDragFor handle and its ancestors.";

const TRANSITION_HINT: &str = "Use a literal transition list or `none`. On iOS, you can choose among literal lists with the same properties and delay per property. Vary only duration and supported easing, such as `linear` or `ease-out`.";

const SCALE_ORIGIN_HINT: &str = "Remove `transform-origin` from this node. For a scale pivot on iOS or macOS, put `scale` and a literal `transform-origin` on a wrapper. Keep rotation, translation, gestures and layout transitions on the child.";

pub const CONTROL_SIZE_HINT: &str = "Choose mini, small, regular or large on a native button.";

/// Maps well-known refused admission keys to concrete author guidance (`LLP 1258.003` D4.3).
pub fn format_refusal_guidance(raw: &str) -> (Option<String>, Option<String>) {
    for (key, hint) in [
        ("value.style.animation_timeline", r#"On iOS, give the scroller a name with `scroll-timeline="--feed y"` and use `animation-timeline="--feed"` on the animated view."#),
        ("style.animation_timeline", TIMELINE_HINT),
        ("style.animation_range", TIMELINE_HINT),
        ("style.scroll_timeline_name", TIMELINE_HINT),
        ("style.scroll_timeline_axis", TIMELINE_HINT),
        ("style.timeline_scope", TIMELINE_HINT),
        ("value.style.transition", TRANSITION_HINT),
        ("value.style.rotate_axis", ROTATION_HINT),
        ("value.style.rotate", ROTATION_HINT),
        ("value.style.transform_origin", SCALE_ORIGIN_HINT),
        ("value.style.control_size", CONTROL_SIZE_HINT),
        (FILTER_VALUE, link::UIKIT_FILTER_REPAIR),
        ("value.style.background_image", r#"Use a literal linear gradient on a view, as in background-image="linear-gradient(white, black)"."#),
        ("value.style.field_sizing", "use literal `field-sizing=\"content\"` on a textarea with `value` and an `input` handler that updates it, or use fixed sizing"),
        ("value.style.resize", "use literal `resize=\"none\"` on a textarea or omit `resize` to leave sizing to layout"),
        ("value.style.scroll_behavior", r#"On iOS, set `scroll-behavior` to the literal "auto" or "smooth" on a `scroll`."#),
        ("style.scroll_behavior", "Omit `scroll-behavior` on this host. Use `scrollLeft` or `scrollTop` for an immediate update."),
        ("style.backdrop_filter", "use `backgroundMaterial=\"thin\"` (or `\"regular\"` / `\"thick\"` / `\"ultra-thin\"`) for a system material or its translucent fallback"),
        ("list.window-insets", "put padding and gap on the row wrapper inside the virtualized `<list>` rather than `padding`/`gap` directly on `<list>`"),
        ("handlers.contextmenu-conditional", "AppKit must decide whether to show the text menu before `contextmenu` runs. Move `preventDefault()` before any branch or omit it."),
        ("handlers.event.intersect", "Build a standalone UIKit app for visibility events. For paging, put `reachend=` on a `list virtualized=true` with one direct keyed `for`. To read offsets, put `scroll=` on the scroller."),
        ("handlers.event.transformgeometry", r#"If you only need the release, remove `transformDragFor` and `transformgeometry`. Put `gesture="photo-transform()"` and `transformrelease=` on the moving element."#),
        ("handlers.scrolldragstart-target", "attach `scrolldragstart=` to a `scroll` or `list`"),
        ("handlers.player-target", "On iOS, only `audio` reports its playback. Remove this handler from the `video`."),
        ("handlers.refresh-target", "attach `refresh=` only on `<scroll>` or `<list>` nodes"),
        ("value.prop.navigationDetent", "use ascending space-separated sheet heights such as `medium large`, `45% large`, `300 large` or `fit-content large` in every branch"),
        ("value.prop.navigationGrabber", "choose `visible`, `hidden` or `auto` in every branch"),
        ("prop.navigationDetent", "set `navigationDetent` on a dialog sheet or named panel, or declare `detents` on a modal route. An adaptive panel needs explicit sheet heights without fit-content"),
        ("prop.navigationGrabber", "set `navigationGrabber` on a dialog sheet, an adaptive panel with explicit heights or a keyed sheet route"),
        ("prop.refreshing-target", "attach `refreshing=` only on `<scroll>` or `<list>` nodes"),
    ] {
        return_if!(raw.contains(key) => (Some(key.into()), Some(hint.into())));
    }
    (None, None)
}

/// The iOS archive omits the scene colour table, even when the build host has one.
#[cfg(test)]
pub(crate) use link::emit_uikit as ios_links;

/// Report missing paint readers once per declaration, after the host's own checks.
pub fn collect_paint_refusals(
    plan: &Plan,
    gaps: impl IntoIterator<Item = PaintGap>,
    reported: impl IntoIterator<Item = AdmissionSite>,
    refusals: &mut Vec<IosAdmissionRefusal>,
) -> bool {
    let gaps: BTreeSet<_> = gaps.into_iter().collect();
    return_if!(gaps.is_empty() => false);
    // A literal choice cannot repair a declaration the host cannot present.
    let mut covered: BTreeSet<_> = reported.into_iter().collect();
    covered.extend(refusals.iter().flat_map(IosAdmissionRefusal::sites));
    let uses = gaps.iter().map(|&(_, s)| s).collect();
    for (node, id) in binding_declarations(plan, uses) {
        let site = node.map_or(Binding(id), |node| NodeBinding(node, id));
        if covered.contains(&site) || covered.contains(&Binding(id)) {
            continue;
        }
        let gap = [(FILTER_VALUE, site), (FILTER_VALUE, Binding(id))]
            .into_iter()
            .find(|g| gaps.contains(g))
            .unwrap_or((COMPUTED, site));
        let (message, hint) = link::paint_refusal(plan, &[gap]);
        refusals.push(IosAdmissionRefusal {
            key: Some(gap.0.into()),
            message,
            guidance: Some(hint.into()),
            nodes: node.into_iter().collect(),
            binding: Some(id),
            site: node.is_none().then_some(site),
            ..Default::default()
        });
    }
    true
}

fn collect_product_refusals(
    plan: &Plan,
    gaps: &link::ProductGaps,
    refusals: &mut Vec<IosAdmissionRefusal>,
) -> bool {
    let start = refusals.len();
    for issue in &gaps.calculations {
        refusals.extend(issue.sites.iter().map(|&site| IosAdmissionRefusal {
            key: Some(issue.key.clone()),
            message: issue.message.clone(),
            guidance: Some(issue.repair.clone()),
            site: Some(site),
            ..Default::default()
        }));
    }
    let mut shared = BTreeMap::<exact_plan::BindingsId, Vec<&str>>::new();
    let mut report = |key: &str, site| {
        refusals.push(IosAdmissionRefusal {
            key: Some(key.into()),
            site,
            message: format!("The iOS product does not support `{key}` here."),
            guidance: format_refusal_guidance(key).1,
            ..Default::default()
        })
    };
    for (key, site) in &gaps.other {
        if let Some(Binding(id)) = site {
            shared.entry(*id).or_default().push(key);
        } else {
            report(key, *site);
        }
    }
    let uses = shared.keys().copied().map(Binding).collect();
    for (node, id) in binding_declarations(plan, uses) {
        let site = node.map_or(Binding(id), |n| NodeBinding(n, id));
        for &key in &shared[&id] {
            report(key, Some(site));
        }
    }
    collect_paint_refusals(plan, gaps.paint.iter().copied(), [], refusals)
        || refusals.len() != start
}

pub(crate) fn paint_failure(
    plan: &Plan,
    map: &contract::SourceMap,
    gaps: &link::ProductGaps,
) -> Option<crate::Failure> {
    let mut refusals = Vec::new();
    collect_product_refusals(plan, gaps, &mut refusals)
        .then(|| product_failure(plan, map, refusals, Vec::new(), &["exact", "check", "ios"]))
}

fn minute_picker_supported(plan: &Plan, node: &NodesRow) -> bool {
    let bound = |id, fallback| match last_prop(plan, node, id) {
        None => Some(fallback),
        Some(b) => exact_core_plan::clock_minutes(&single_constant_word(plan, &b)?),
    };
    last_prop(plan, node, PropId::Step).is_none()
        && matches!((bound(PropId::Min, 0), bound(PropId::Max, 1439)), (Some(min), Some(max)) if min <= max)
        && [PropId::Value, PropId::Start].into_iter().all(|id| {
            last_prop(plan, node, id)
                .and_then(|b| single_constant_word(plan, &b))
                .is_none_or(|v| exact_core_plan::clock_minutes(&v).is_some())
        })
}

/// A site under a fixed, unselected arm cannot request a native presentation.
/// Keep the full plan for the engine, including original diagnostic sites.
pub fn inactive_site(plan: &Plan, node: NodesId) -> bool {
    node_scope(plan, node).is_some_and(|(_, arms)| {
        arms.into_iter()
            .any(|arm| exact_static_web::rust_snapshot::excludes_arm(plan, arm))
    })
}

pub(crate) fn product_menus(plan: &Plan) -> crate::Result<bool> {
    let admission = popovers::inspect(plan, inactive_site);
    if let Some(message) = admission.message() {
        return Err(crate::Failure::finding(message, &["exact", "check", "ios"]));
    }
    Ok(!admission.menus.is_empty())
}

pub(crate) const CANVAS_SVG: &str =
    "this Canvas 2D catalogue has no Svg companion; separate those compositions";

pub(crate) fn canvas_conflict(name: &str) -> String {
    format!("plans combining Canvas and {name} are not yet supported on Apple")
}

pub(crate) fn canvas_refusals(plan: &Plan, has_canvas: bool) -> Vec<String> {
    return_if!(!has_canvas => Vec::new());
    exact_apple_stamp::vectors::needed(plan)
        .then(|| CANVAS_SVG.to_owned())
        .into_iter()
        .chain(canvas_hosts(plan, false))
        .collect()
}

pub(crate) fn canvas_hosts(plan: &Plan, resident: bool) -> impl Iterator<Item = String> {
    [
        (link::plan_uses_material(plan), "native glass/materials"),
        (link::plan_uses_video(plan), "<video>"),
        (
            resident && link::plan_uses_native_tab_bar(plan),
            "native UITabBarController",
        ),
        (resident && link::plan_uses_refresh(plan), "pull-to-refresh"),
    ]
    .into_iter()
    .filter_map(|(used, name)| used.then(|| canvas_conflict(name)))
}

/// A linked window can start at an in-app path. Keep redirects, parameter
/// validation and URL spelling with the router that opens the window.
pub(crate) fn fresh_entry(
    plan: &Plan,
    manifest: &serde_json::Value,
) -> Result<Option<String>, String> {
    let_or_return!(Some(raw) = manifest["start_url"].as_str() => Ok(None));
    return_if!(plan.router.is_none() || matches!(raw, "" | "/") => Ok(None));
    reject_if!(!raw.starts_with('/')
        || raw.starts_with("//")
        || raw.contains('\\')
        || raw.chars().any(char::is_control) =>
        "/start_url must be a same-origin path beginning with one slash".into());
    exact_core_route::canonical_url(plan, Some(raw))
        .map(Some)
        .map_err(|error| format!("/start_url {error}"))
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Playback {
    pub audio: bool,
    /// The app follows or moves the player, which then watches its item.
    pub audio_reports: bool,
    pub audio_ticks: bool,
    pub video_policy: bool,
    pub background: bool,
    pub exclusive: bool,
}

pub(crate) fn playback(
    plan: &Plan,
    manifest: &serde_json::Value,
    standalone: bool,
) -> Result<Playback, (&'static str, &'static str)> {
    use exact_apple_stamp::classify::{unlinked_audio, unlinked_video_policy};
    let mode = modules::requests_background_audio(manifest);
    if mode && !standalone {
        return Err((
            "host.ios.backgroundModes",
            "Remove audio from host.ios.backgroundModes or build a standalone UIKit app.",
        ));
    }
    let audio = unlinked_audio(plan);
    let is_audio = |n: &_| exact_core_plan::native_tables::is_audio(plan, n);
    let players = || plan.nodes.iter().filter(is_audio);
    let seeks = exact_core_plan::any_command(plan, |name, _| name == "fastSeek");
    reject_if!(seeks && (audio.is_none() || seeks_video(plan)) => (
        "command.fastSeek",
        "Give fastSeek the id of an audio. Bind currentTime to move a video.",
    ));
    let policy = unlinked_video_policy(plan);
    let_or_return!(Some(reason) = policy.or(audio) => Ok(Playback::default()));
    reject_if!(!standalone => reason);
    if players().any(|n| !exact_core_plan::native_tables::foreground_audio(plan, &n)) {
        return Err(("node.Audio", "Use audio without controls. Bind src, paused, autoplay, loop, muted, volume, playbackRate or currentTime, and handle play, pause, ended, error, timeupdate or durationchange."));
    }
    let continues = policy.is_some()
        && plan.nodes.iter().enumerate().any(|(i, node)| {
            last_prop(plan, &node, PropId::AudiovisualBackgroundPlaybackPolicy).is_some_and(|b| {
                !all_closed_words(plan, &b, |word| matches!(word, "automatic" | "pauses"))
                    && !inactive_site(plan, NodesId(i as u32))
            })
        });
    let session = manifest["audio_session"].as_str();
    let background = continues || (audio.is_some() && mode);
    if background && !(mode && matches!(session, Some("playback" | "playback-mix"))) {
        return Err((reason.0, "For background audio or audiovisualBackgroundPlaybackPolicy set to continuesIfPossible, set audio_session to playback or playback-mix and include audio in host.ios.backgroundModes."));
    }
    Ok(Playback {
        audio: audio.is_some(),
        audio_reports: seeks
            || players().any(|n| {
                !n.handlers.is_empty() || last_prop(plan, &n, PropId::CurrentTime).is_some()
            }),
        audio_ticks: players()
            .any(|n| exact_core_plan::handles(plan, &n, exact_plan::EventKind::Timeupdate)),
        video_policy: policy.is_some(),
        background,
        exclusive: mode && session == Some("playback"),
    })
}

/// Whether a `fastSeek` starts with the literal `id` of a video. Only an audio takes it here.
fn seeks_video(plan: &Plan) -> bool {
    use exact_plan::{bytecode::instructions_of, bytecode::Instruction, Opcode as O, StrId};
    let names_video = |id: &str| {
        plan.nodes.iter().any(|n| {
            n.node_type == NodeType::Video as u8
                && !exact_core_plan::native_tables::is_audio(plan, &n)
                && exact_core_plan::literal_text(plan, &n, PropId::Id) == Some(id)
        })
    };
    // `a && b` and `a || b` bind `a`, and drop it again where it is the answer.
    let joined = |ops: &[Instruction]| {
        let branch = ops.iter().skip(2).find(|op| op.op != O::Not)?;
        let kept = ops.iter().position(|op| op.pc as u64 == branch.args[0])?;
        let drops = ops.get(kept + 1)?.op == O::DropLocal;
        (branch.op == O::JumpIfFalse && ops[kept].op == O::LoadLocal && drops)
            .then_some(ops[kept + 1].pc)
    };
    plan.actions.iter().any(|action| {
        let ops: Vec<_> = instructions_of(plan.code_at(action.body))
            .flatten()
            .collect();
        // The text that the running statement, or its last branch, starts with.
        let (mut first, mut starts, mut answer) = (None, true, None);
        ops.iter().enumerate().any(|(at, ins)| {
            if ins.op == O::BindLocal && answer.is_none() {
                answer = joined(&ops[at..]);
            }
            if let Some(pc) = answer {
                answer = Some(pc).filter(|pc| ins.pc < *pc);
                return false;
            }
            let word = || plan.str(StrId(ins.args[0] as u32));
            if ins.op == O::Str && starts {
                first = Some(word());
            }
            let ends = matches!(
                ins.op,
                O::Command | O::Send | O::StoreSlot | O::Pop | O::BindLocal | O::DropLocal
            );
            starts = ends || matches!(ins.op, O::Jump | O::JumpIfFalse);
            let target = if ends { first.take() } else { None };
            ins.op == O::Command && word() == "fastSeek" && target.is_some_and(names_video)
        })
    })
}

/// Checks whether `plan` is admitted for native iOS without spawning Cargo or Swift.
pub fn admit_ios_plan(
    plan: &Plan,
    app_dir: &Path,
    is_origin: bool,
) -> Result<(), Vec<IosAdmissionRefusal>> {
    check_ios_plan(plan, app_dir, is_origin, true).map(drop)
}

/// Apply the same whole-plan checks to a scroll view for builds and target checks.
pub fn select_scroll_views(plan: &mut Plan, map: &contract::SourceMap) {
    map.select_native_scroll_views(plan, "ios", |p, linked| {
        check_ios_plan(p, map.compiled_app_root(), false, linked)
    });
}

/// Run UIKit presentation checks even when shared engine admission already refused the plan.
/// Return the keys in `apple.permissions` that no selected provider writes to `Info.plist`.
pub fn check_ios_plan(
    plan: &Plan,
    app_dir: &Path,
    is_origin: bool,
    check_links: bool,
) -> Result<Vec<String>, Vec<IosAdmissionRefusal>> {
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
    let mut refusals = Vec::new();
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
    if let Err(finding) = build::check_worlds(app_dir, &manifest.json) {
        let mut error = app_error(finding.actual, finding.message, finding.expected);
        error.range = finding.range;
        refusals.push(error);
    }
    let has_world = manifest.json["worlds"]
        .as_object()
        .is_some_and(|worlds| !worlds.is_empty());
    let canvas = !has_world && selection::app_drawers_requested(plan, app_dir, false);
    let standalone = !is_origin && !canvas && !has_world;
    if let Err(message) = build::widgets::check(&manifest, plan, standalone) {
        refusals.push(app_error(Some("controls".into()), message, None));
    }
    if let Err(message) = build::share_target::check(&manifest.json, plan, standalone) {
        refusals.push(app_error(Some("share_target".into()), message, None));
    }
    if let Err(message) = manifest.admit_data_actor(standalone, true) {
        refusals.push(app_error(Some("dataActor".into()), message, None));
    }
    if let Err(message) = build::clipboard::select(plan, &manifest.json, standalone) {
        refusals.push(app_error(Some("command.copyText".into()), message, None));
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
    check(build::sharing::command_refusal(plan, canvas, is_origin));
    if canvas || is_origin {
        check(exact_apple_stamp::classify::unlinked_list_placement(plan));
    }
    if canvas || has_world {
        check(exact_apple_stamp::classify::unlinked_list_selection(plan));
    }
    if !standalone {
        check(exact_apple_stamp::classify::unlinked_intersect(plan));
        check(exact_apple_stamp::classify::unlinked_wakelock(plan));
        check(exact_apple_stamp::classify::unlinked_field_decorations(
            plan,
        ));
        check(exact_apple_stamp::classify::unlinked_orientationlock(plan));
        refusals.extend(
            exact_module_schema::local::standalone_ios_refusals(plan)
                .map(|(message, fix)| app_error(Some("modules.send".into()), message, Some(fix))),
        );
    }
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
    refusals.extend(inspect_scene(plan, canvas, has_world).refusals);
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
        let binding = touch_binding.or_else(|| style_binding(plan, site, name));
        refusals.push(IosAdmissionRefusal {
            nodes: binding.map(|_| NodesId(site)).into_iter().collect(),
            binding,
            key: Some(format!("host.ios.node.{site}.style.{name}")),
            message: match action {
                Some((_, message)) => message,
                None => format!("UIKit cannot present {name} on plan node {site}"),
            },
            guidance: Some(match name {
                _ if touch_binding.is_some() => TOUCH_ACTION_HINT.into(),
                _ if name.ends_with("DragFor") => format!("Give {name} one literal ancestor id and bind its release action on the handle. A photo also needs transformgeometry and a clipping parent."),
                "rotate" | "rotate_axis" | "layout_transition" if canvas => {
                    let attr = if name == "layout_transition" { "-exact-layout-transition" } else { "rotate" };
                    format!("Remove {attr} from this node or use a product without a Canvas drawer.")
                }
                "rotate" | "rotate_axis" => ROTATION_HINT.into(),
                "transition" => TRANSITION_HINT.into(),
                "transform_origin" => SCALE_ORIGIN_HINT.into(),
                _ => format!("remove {name} from this node"),
            }),
            ..Default::default()
        });
    }
    let mut omitted = manifest.json["apple"]["permissions"]
        .as_object()
        .map(|entries| entries.keys().cloned().collect::<Vec<_>>())
        .unwrap_or_default();
    let mut requests = local::legacy_requests(plan, exact_module_schema::Target::Ios);
    if is_origin {
        requests.uses.clear();
    }
    let background = modules::requests_background_audio(&manifest.json);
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
            elements.audio || elements.video_policy,
        )
        .err(),
        Ok(_) => None,
    };
    if let Some(message) = mode_error {
        refusals.push(app_error(
            Some("host.ios.backgroundModes".into()),
            message,
            None,
        ));
        // Package resolution would report the invalid mode again. Check links
        // with the same provider declarations as the iOS build plan.
        if let Err(message) = exact_apple_stamp::classify::check_protocols(app_dir, &manifest, plan)
        {
            refusals.push(app_error(Some("protocol_handlers".into()), message, None));
        }
    } else if !requests.hatches.is_empty()
        || !requests.uses.is_empty()
        || manifest.json.get("protocol_handlers").is_some()
        || (!is_origin
            && (link::plan_uses_native_views(plan)
                || local::has_calls(plan)
                || local::has_views(plan)))
    {
        match local::check_with_requests(plan, app_dir, exact_module_schema::Target::Ios, requests)
        {
            Ok(packages) => {
                omitted.retain(|key| !packages.purposes.contains_key(key));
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
            }
            Err(errors) => refusals.extend(errors.into_iter().map(IosAdmissionRefusal::from)),
        }
    } else if let Err(message) = modules::check_ios_background(&manifest.json, &BTreeSet::new()) {
        refusals.push(app_error(None, message, None));
    }
    if standalone && !check_links {
        if let Err(message) = link::check_uikit_decorations(plan) {
            refusals.push(app_error(Some("prop.decorations".into()), message, None));
        }
    }
    return_if!(is_origin || !check_links => refusals.is_empty().then_some(omitted).ok_or(refusals));
    let images = selection::native(plan, "Image") || selection::native(plan, "Svg");
    let scene_admission = selection::native(plan, "Head")
        || selection::landmarks(plan)
        || selection::colour_scopes(plan)
        || link::plan_uses_set_scheme(plan);
    // Preflight discards the generated tables. The shared selector covers
    // every presenter that the linker requires on UIKit.
    let native_hints = scene_admission
        || selection::native_hints(plan)
        || exact_apple_stamp::classify::unlinked_intersect(plan).is_some();

    let mut paint_gaps = link::ProductGaps::default();
    if let Err(raw) = link::emit_apple_with_sites(
        plan,
        images,
        tier2,
        exact_core_plan::AdmissionHost::UIKit,
        native_hints.then_some(scene_admission),
        false,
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

    refusals.is_empty().then_some(omitted).ok_or(refusals)
}

fn style_binding(plan: &Plan, site: u32, name: &str) -> Option<exact_plan::BindingsId> {
    let style = StyleId::from_name(name)?;
    let ids = plan.node(NodesId(site)).bindings;
    ids.iter().find(|&id| plan.binding(id).is_style(style))
}

/// Styles the prebuilt development host refuses. `exact check ios` warns about each
/// one that a standalone app draws, before `exact dev ios` stops on it.
pub fn development_styles(plan: &Plan, canvas: bool) -> Vec<(AdmissionSite, String)> {
    let refused = |tier2| selection::style_refusals_for_product(plan, tier2, canvas);
    // Only a standalone app without a canvas links the inline text renderer.
    let linked = selection::needs_tier2_text(plan) && !selection::has_node(plan, NodeType::Canvas);
    let standalone = refused(linked);
    let describe = |(site, name): (u32, &str)| {
        let (node, style) = (NodesId(site), name.replace('_', "-"));
        let binding = style_binding(plan, site, name);
        let value = binding.and_then(|id| plan.binding(id).direct_text(plan));
        let value = value.map_or(String::new(), |v| format!("=\"{v}\""));
        let wrap = (name == "overflow_wrap").then_some(WRAP_HINT);
        let fix = wrap.unwrap_or("Remove the style.");
        let mut text = format!("The iOS development app cannot present `{style}{value}`. {fix}");
        if !standalone.contains(&(site, name)) {
            text += &format!(" A standalone app presents it. {STANDALONE_BUILD}");
        }
        let site = binding.map_or(AdmissionSite::Node(node), |id| NodeBinding(node, id));
        (site, text)
    };
    refused(false).into_iter().map(describe).collect()
}

struct SceneAdmission {
    refusals: Vec<IosAdmissionRefusal>,
    bar_menus: bool,
}

/// Whether the reader can scroll the box. A bound overflow can change to one that scrolls.
fn scrolls(plan: &Plan, node: &NodesRow) -> bool {
    use exact_core_plan::BindingKey as _;
    use exact_schema::StyleId::{OverflowX, OverflowY};

    NodeType::from_wire(node.node_type).is_some_and(NodeType::scrolls_by_default)
        || exact_core_plan::node_bindings(plan, node).any(|b| {
            (b.is_style(OverflowX) || b.is_style(OverflowY))
                && !all_closed_words(plan, &b, |word| {
                    matches!(word, "visible" | "hidden" | "clip")
                })
        })
}

fn inspect_scene(plan: &Plan, canvas: bool, has_world: bool) -> SceneAdmission {
    use exact_plan::EventKind::{Pan, Pancancel, Panrelease};

    let mut refusals = Vec::new();
    // Keep the more specific guidance for controls refused by the scene catalogue.
    let mut catalogued = BTreeSet::new();
    for r in selection::kind_refusals(plan, canvas || has_world) {
        catalogued.extend(r.nodes.iter().copied());
        refusals.push(IosAdmissionRefusal {
            message: r.message(),
            key: Some(r.key),
            guidance: Some(r.guidance),
            nodes: r.nodes,
            ..Default::default()
        });
    }
    let select_control = selection::select_control(plan, canvas, false);
    let slider = selection::slider(plan, canvas, false);
    let switch_control = selection::switch_control(plan, canvas, false);
    let file_picker = selection::file_picker(plan, canvas, false);
    let date_picker = selection::date_picker(plan, canvas, false);
    let bridge = exact_apple_stamp::gesture::needs_gesture_bridge(plan);
    let popovers = popovers::inspect(plan, inactive_site);
    if popovers.invalid_command || !popovers.refused.is_empty() {
        refusals.push(IosAdmissionRefusal {
            key: Some("host.ios.unpresented-popover".into()),
            message: popovers::MESSAGE.into(),
            guidance: Some(popovers::GUIDANCE.into()),
            nodes: popovers.refused,
            ..Default::default()
        });
    }
    let faded: Vec<_> = link::progressive_blur_bindings(plan).collect();
    for (idx, node) in plan.nodes.iter().enumerate() {
        let node_id = NodesId(idx as u32);
        let role_binding = last_prop(plan, &node, PropId::AccessibilityRole);
        let mut refuse = |key: String, message: String, guidance: &str| {
            return_if!(inactive_site(plan, node_id));
            if let Some(r) = refusals
                .iter_mut()
                .find(|r| r.key.as_ref() == Some(&key) && r.guidance.as_deref() == Some(guidance))
            {
                if r.nodes.last() != Some(&node_id) {
                    r.nodes.push(node_id);
                }
            } else {
                refusals.push(IosAdmissionRefusal {
                    key: Some(key),
                    message,
                    guidance: Some(guidance.into()),
                    nodes: vec![node_id],
                    ..Default::default()
                });
            }
        };
        if faded
            .iter()
            .any(|&id| node.bindings.iter().any(|b| b == id))
            && scrolls(plan, &node)
        {
            refuse(
                "host.ios.progressive-blur".into(),
                "UIKit would scroll a box's own `progressive-blur` away with its content".into(),
                "Put the material on a box around the one that scrolls, or on one over it.",
            );
        }
        if !bridge && !node.handlers.is_empty() {
            let events = || node.handlers.iter().map(|id| plan.handler(id).event);
            let layout_pan = events().any(|event| event == Pan);
            for event in events().filter(|&event| build::is_gesture_commit(event)) {
                if layout_pan && matches!(event, Pan | Pancancel | Panrelease) {
                    continue;
                }
                refuse(
                    format!("handlers.event.{}", event.name()),
                    format!("UIKit needs a gesture to deliver `{}`", event.name()),
                    "Add a matching gesture to the element or remove the handler.",
                );
            }
        }
        let control = node.node_type == NodeType::Control as u8;
        let mut native_role = None;
        if control {
            if catalogued.contains(&node_id) {
                continue;
            }
            let has_value_or_start = last_prop(plan, &node, PropId::Value).is_some()
                || last_prop(plan, &node, PropId::Start).is_some();
            let is_switch = role_binding
                .as_ref()
                .is_some_and(|b| all_closed_words(plan, b, |r| r == "switch"));
            let role_hint = is_switch.then_some("switch");
            let mut has_time = false;
            let mut bad_type: Option<String> = None;
            let ty = last_prop(plan, &node, PropId::Type);
            let type_ok = ty.is_some_and(|tb| {
                all_closed_words(plan, &tb, |ty| {
                    let presented = ControlKind::from_parts(
                        NodeType::Control,
                        Some(ty),
                        role_hint,
                        has_value_or_start,
                    )
                    .and_then(|c| exact_scene::kind_of_schema(NodeType::Control, Some(c)))
                    .is_some_and(|k| {
                        // These controls and their implicit roles live in the native catalogue.
                        has_time |= k == Kind::Time;
                        let linked = match k {
                            Kind::Select => select_control,
                            Kind::Range => slider,
                            Kind::Switch => switch_control,
                            Kind::File => file_picker,
                            Kind::Date | Kind::Time => date_picker,
                            _ => return k.presented(Host::Uikit),
                        };
                        native_role = Some(k.role());
                        linked
                    });
                    if !presented {
                        bad_type.get_or_insert_with(|| ty.to_owned());
                    }
                    presented
                })
            });
            if type_ok && has_time && !minute_picker_supported(plan, &node) {
                refuse(
                    "host.ios.time-precision".into(),
                    "UIKit time inputs use minute precision and same-day bounds".into(),
                    "use HH:mm, omit step, and specify constant min and max in chronological order",
                );
                continue;
            }
            if !type_ok {
                let kind_name = is_switch
                    .then_some("Switch")
                    .or(bad_type.as_deref())
                    .unwrap_or("checkbox");
                let host = if canvas { "UIKit with Canvas" } else { "UIKit" };
                refuse(
                    format!("host.ios.unpresented-control.{kind_name}"),
                    format!("{host} cannot present a native `{kind_name}` control."),
                    "use a styled pressable toggle/control or target `macos` / `web`",
                );
                continue;
            }
        }
        if let Some(ref rb) = role_binding {
            let presented = |role| match role {
                Role::Toolbar => {
                    last_prop(plan, &node, PropId::ToolbarPlacement)
                        .and_then(|b| single_constant_word(plan, &b))
                        .as_deref()
                        == Some("bottom")
                }
                Role::Combobox | Role::Slider => native_role == Some(role),
                Role::Menu | Role::Menuitem | Role::Menuitemradio | Role::Menuitemcheckbox => {
                    role.presented(Host::Uikit) && popovers.menus.contains(&node_id)
                }
                _ => role.presented(Host::Uikit),
            };
            let closed =
                exact_core_plan::closed_string_words(plan, rb, |raw| match Role::authored(raw) {
                    Ok(Some(role)) if !presented(role) => {
                        let name = role.name();
                        let key = format!("host.ios.unpresented-role.{name}");
                        if !rb.written && role == Role::Paragraph {
                            refuse(
                                key,
                                "UIKit cannot present the `paragraph` role implied by `p`.".into(),
                                "Replace `p` with `text` and keep its contents.",
                            );
                        } else {
                            refuse(
                                key,
                                format!("UIKit cannot present `role=\"{name}\"`."),
                                &format!(
                                    "remove `role=\"{name}\"` or use a role supported by UIKit"
                                ),
                            );
                        }
                    }
                    Ok(_) => {}
                    Err(err) => refuse(
                        "host.ios.invalid-role".into(),
                        format!("iOS (UIKit) refuses invalid `role=\"{raw}\"`: {err}"),
                        "use a valid UIKit-presented role from `scene/tables/scene.json`",
                    ),
                });
            if !closed {
                refuse(
                    "host.ios.unproven-role".into(),
                    "UIKit needs to know every possible `role` value at build time.".into(),
                    "use a literal or closed conditional of UIKit-presented roles from `scene/tables/scene.json`",
                );
            }
        }
    }
    SceneAdmission {
        refusals,
        bar_menus: !popovers.menus.is_empty(),
    }
}

impl From<local::ViewRefusal> for IosAdmissionRefusal {
    fn from(error: local::ViewRefusal) -> Self {
        use local::RefusalCause;
        let (key, guidance) = match error.cause {
            RefusalCause::MissingProvider => (
                "host.ios.native-views.missing-module".into(),
                Some("Add the Swift provider for this view under `modules/apple/`.".into()),
            ),
            RefusalCause::MissingPurpose(permission) => {
                let key = format!("apple.permissions.{permission}");
                let hint = format!(
                    "In app.json, set `{key}` to a nonempty string explaining why the app needs access."
                );
                (key, Some(hint))
            }
            RefusalCause::ProtocolHandler => ("protocol_handlers".into(), None),
            RefusalCause::Configuration => ("host.ios.native-views.configuration".into(), None),
        };
        Self {
            nodes: error.node.into_iter().collect(),
            key: Some(key),
            message: error.message,
            guidance,
            ..Default::default()
        }
    }
}

pub(crate) fn ios_packages(
    plan: &Plan,
    app_dir: &Path,
) -> Result<local::Packages, Vec<IosAdmissionRefusal>> {
    local::check(plan, app_dir, exact_module_schema::Target::Ios)
        .map_err(|errors| errors.into_iter().map(IosAdmissionRefusal::from).collect())
}

pub(crate) fn check_product(
    (plan, map): &(Plan, contract::SourceMap),
    app_dir: &Path,
    canvas: bool,
    has_world: bool,
    other: Vec<String>,
    fix: &[&str],
) -> crate::Result<(bool, local::Packages)> {
    if let Some((full, sites)) = map.unpruned() {
        if let Err(refusals) = admit_ios_plan(full, app_dir, false) {
            return Err(product_failure(full, sites, refusals, Vec::new(), fix));
        }
    }
    let mut scene = inspect_scene(plan, canvas, has_world);
    match ios_packages(plan, app_dir) {
        Ok(packages) if scene.refusals.is_empty() && other.is_empty() => {
            return Ok((scene.bar_menus, packages));
        }
        Ok(_) => {}
        Err(errors) => scene.refusals.extend(errors),
    }
    Err(product_failure(plan, map, scene.refusals, other, fix))
}

fn product_failure(
    plan: &Plan,
    map: &contract::SourceMap,
    refusals: Vec<IosAdmissionRefusal>,
    other: Vec<String>,
    fix: &[&str],
) -> crate::Failure {
    let failed = |message| crate::failure::check_failed(message, fix);
    let mut findings = Vec::new();
    for refusal in refusals {
        let sites: BTreeSet<_> = refusal.sites().collect();
        let mut finding = failed(refusal.message);
        finding.actual = refusal.key;
        finding.expected = refusal.guidance;
        finding.range = refusal.range;
        let ranges = match finding.actual.as_deref() {
            Some(key) if sites.is_empty() && finding.range.is_none() => {
                map.admission_key_ranges(plan, "ios", key)
            }
            _ => map.admission_ranges(plan, &sites),
        };
        for range in ranges {
            finding = if finding.range.is_none() {
                finding.range(range)
            } else {
                finding.related(range, "Another use.")
            };
        }
        findings.push(finding);
    }
    if !other.is_empty() {
        findings.push(failed(format!("UIKit cannot present {}", other.join(". "))));
    }
    crate::Failure::Admission(findings)
}

#[cfg(test)]
#[path = "admit_tests.rs"]
mod tests;
