//! Pure iOS target admission check shared with `exact check ios` (`LLP 1258.003` D4.2/D4.3).

use crate::build::native_views::local;
use crate::{build, selection};
use contract::binding_declarations;
use exact_apple_stamp::classify::{
    self, style_binding, touch_action_refusal, TOUCH_ACTION_HINT, WRAP_HINT,
};
pub use exact_apple_stamp::popovers::last_prop;
use exact_apple_stamp::popovers::{self, all_closed_words, node_scope, single_constant_word};
use exact_core_link::{self as link, PaintGap, COMPUTED, FILTER_VALUE};
use exact_core_plan::{hosts_spinbutton, AdmissionSite, BindingKey};
use exact_diag::Range;
use exact_module_schema::local as modules;
use exact_plan::{BindingsRow, NodesId, NodesRow, Plan};
use exact_scene::{Host, Kind, Role};
use exact_schema::{ControlKind, NodeType, PropId};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use AdmissionSite::{Binding, NodeBinding};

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

pub(crate) const STANDALONE_BUILD: &str =
    "On a Mac with an Exact checkout, `exact dev ios` builds that app and opens it.";

const SCROLL_HINT: &str = "This host cannot drive keyframes from a scroll offset. Remove the scroll timeline to use timed keyframes, or target iOS.";
pub const VIEW_TIMELINE_HINT: &str = "Remove the view timeline and its animation. Use a `scroll` handler to update the style or set a static style.";
const TIMELINE_HINT: &str = "This host cannot drive keyframes from a scroll offset or a drag. Remove the timeline declarations to use timed keyframes, or target iOS.";

const ROTATION_HINT: &str = "Use one `rotate` declaration with a finite number of degrees, a literal angle or a choice between literal angles. On macOS and on iOS gesture nodes, rotate around the z axis. If the guard reads a component prop, rotate a wrapper in the caller. Give the dataset literal keys and vary only their values. Move nonzero rotations off the transformDragFor handle and its ancestors.";

const ROTATION_CONDITION_HINT: &str = "The angles are fine, but this host cannot follow the condition that chooses between them. It follows a state, a field of `exactViewport()`, `trim()`, `isEmpty()`, comparisons of these and a `derive` of them. It does not follow another call such as `includes()`, a `length`, or a prop or an injected value of a component that is used outside a keyed `for`. Write `if` and `else` around two elements, each with a literal `rotate`.";

const VISIBILITY_HINT: &str = "Set `visibility` on a page box or a whole button, link or paragraph. Keep fields, scrollers, separate surfaces, native bars and menu commands outside the box. Use an `if` to remove one text run.";

const TRANSITION_HINT: &str = "Use a literal transition list or `none`. On iOS, you can choose among literal lists with the same properties and delay per property. Vary only duration and supported easing, such as `linear` or `ease-out`.";

const SCALE_ORIGIN_HINT: &str = "Remove `transform-origin` from this node. For a scale pivot on iOS or macOS, put `scale` and a literal `transform-origin` on a wrapper. Keep rotation, translation, gestures and layout transitions on the child.";

pub const CONTROL_SIZE_HINT: &str = "Choose mini, small, regular, large or extra-large for `-exact-control-size`. Use a literal or a choice between these sizes.";
pub const AUDIO_BUFFER_HINT: &str = "Use `waiting` on an `audio` in a standalone iOS or macOS app or on the web. Remove it from other native elements.";

pub const TEXT_FIT_HINT: &str = r#"Put `text-fit` on a `text` without `markup`. Inside it, use only `text` elements without `markup`. For a native title, put `text-fit` on the `button` or its first `text`. Use `buttonStyle` or `appearance="auto"`, a literal `white-space="nowrap"` and no subtitle. To cut off a long line at full size, use `white-space="nowrap" overflow="hidden" text-overflow="ellipsis"`."#;

/// Maps well-known refused admission keys to concrete author guidance (`LLP 1258.003` D4.3).
pub fn format_refusal_guidance(raw: &str) -> (Option<String>, Option<String>) {
    for (key, hint) in [
        ("command.showPopover.sourceRect", "On Android, omit `sourceRect` and name the element in `source`."),
        ("command.togglePopover.sourceRect", "On Android, omit `sourceRect` and name the element in `source`."),
        ("command.showPopover.selectionStart", "On Android, omit `selectionStart` and `selectionEnd` to open the panel next to the whole field."),
        ("command.canOpenURL", "Check the link in a standalone iOS or macOS app or offer a web link here."),
        ("command.openURL.reply", "Use openURL(url, id) in a standalone iOS or macOS app or offer a web link here."),
        ("value.style.animation_timeline", r#"On iOS, use `animation-timeline="view()"` to follow the animated view. For insets, use `view-timeline="--card" view-timeline-inset="10%" animation-timeline="--card"`. To follow a scroller, put `scroll-timeline="--feed y"` on it and `animation-timeline="--feed"` on the animated view. On Android, an animation can follow only a drag, which `-exact-drag-timeline` names."#),
        ("style.animation_timeline", TIMELINE_HINT),
        ("style.animation_range", TIMELINE_HINT),
        ("style.scroll_timeline_name", SCROLL_HINT),
        ("style.scroll_timeline_axis", SCROLL_HINT),
        ("style.view_timeline_name", VIEW_TIMELINE_HINT),
        ("style.view_timeline_axis", VIEW_TIMELINE_HINT),
        ("style.view_timeline_inset", VIEW_TIMELINE_HINT),
        ("style.timeline_scope", TIMELINE_HINT),
        ("style.drag_timeline", TIMELINE_HINT),
        ("value.style.animation", "Use a named keyframes rule. On Android, iOS and macOS, set visibility at every stop on a page box outside SVG drawings and use a whole number of plays. Use a keyword easing such as `linear` on the animation and omit easing on the stops. iOS and macOS also accept `steps(2, end)`. Only opacity can share the visibility track. On Android, combine them only in a single two-stop fade from visible to hidden, as in `fadeAway 600ms both`. Remove other animations, `transition` and any `motion(..., then=...)` wait on that box."),
        ("value.style.visibility", VISIBILITY_HINT),
        ("value.style.transition", TRANSITION_HINT),
        ("value.style.rotate_axis", ROTATION_HINT),
        ("value.style.rotate", ROTATION_HINT),
        ("value.style.transform_origin", SCALE_ORIGIN_HINT),
        ("value.style.transform", "Put the `transform` of an `svg` on a `box` around it. On a `g` or a shape inside the `svg`, write a literal `transform`."),
        ("value.style.control_size", CONTROL_SIZE_HINT),
        ("value.style.shadow_pair", "UIKit draws one alpha shadow per element. To combine filter and text-shadow, put the shadow on an element around it."),
        ("value.style.shadow_clip", "UIKit clips drop-shadow() and text-shadow when overflow is hidden or clip. Keep overflow visible or put the shadow on an element around it."),
        ("value.style.fit", TEXT_FIT_HINT),
        (FILTER_VALUE, link::UIKIT_FILTER_REPAIR),
        ("value.style.background_image", r#"Use one to four literal gradients on a view, as in background-image="linear-gradient(white, black)". Keep stops within 16777216px of the start. On Android, use only linear and radial gradients with percentage stops."#),
        ("value.style.text_stroke", "Apply `-webkit-text-stroke` to a standalone horizontal text label. Remove selection, markup, ellipsis and rolling digits."),
        ("style.text_stroke_", "Remove `-webkit-text-stroke` or use a standalone AppKit, UIKit or web label."),
        ("value.style.text_shadow", "Apply `text-shadow` to a single text label. Use `drop-shadow()` on a container."),
        ("value.style.field_sizing", "use literal `field-sizing=\"content\"` on a `textarea`, or on an `input` with `-exact-text-axis=\"vertical\"`. Give it `value` and an `input` handler that updates it, or use fixed sizing"),
        ("value.style.resize", "use literal `resize=\"none\"` on a textarea or omit `resize` to leave sizing to layout"),
        ("value.style.symbol_effect", r#"Use `-exact-symbol-effect="replace"` on a symbol image or omit the effect."#),
        ("style.symbol_effect", "Remove `-exact-symbol-effect` on this host. The image will change immediately."),
        ("value.style.clip_path", "On iOS, put clip-path on the enclosing text or button. Use a literal rectangular inset() or none. SVG shapes and groups accept a local url(#id)."),
        ("style.clip_path", "Remove `clip-path` on this host. Keep the control visible to preserve its accessible name and action."),
        ("value.style.scroll_behavior", r#"On iOS and macOS, set `scroll-behavior` to the literal "auto" or "smooth" on a `scroll`."#),
        ("style.scroll_behavior", "Omit `scroll-behavior` on this host. Use `scrollLeft` or `scrollTop` for an immediate update."),
        ("style.backdrop_filter", "use `backgroundMaterial=\"thin\"` (or `\"regular\"` / `\"thick\"` / `\"ultra-thin\"`) for a system material or its translucent fallback"),
        ("list.window-insets", "put padding and gap on the row wrapper inside the virtualized `<list>` rather than `padding`/`gap` directly on `<list>`"),
        ("value.style.border_style-run", "Give the border of an element inside a paragraph a literal `solid`, `inset` or `none` line style."),
        ("handlers.hover-event", "Take only `inside: bool` in this action. The web, iOS, macOS and Linux send a `HoverEvent`."),
        ("nodes.image-in-text", "On iOS, macOS and Linux an `image` inside a `text` is a literal `symbol:` with a `width` and a `height` in pixels, and takes `color`, a label and no handler. Put any other image beside the `text`."),
        ("handlers.contextmenu-conditional", "AppKit must decide whether to show the text menu before `contextmenu` runs. Move `preventDefault()` before any branch or omit it."),
        ("handlers.event.intersect", "Build a standalone UIKit app for visibility events. For paging, put `reachend=` on a `list virtualized=true` with one direct keyed `for`. To read offsets, put `scroll=` on the scroller."),
        ("handlers.event.resize", "Build a standalone UIKit app to hear the size of an element. For the size of the window, read `exactViewport()`."),
        ("handlers.event.truncationchange", "Build a standalone UIKit app to hear whether a text is cut, or always offer the full text."),
        ("handlers.event.transformgeometry", r#"If you only need the release, remove `transformDragFor` and `transformgeometry`. Put `gesture="photo-transform()"` and `transformrelease=` on the moving element."#),
        ("handlers.toggle-target", "Use `toggle` on an element with `popover`. On iOS, omit its `role` or use `dialog`, `alertdialog`, `group`, `alert`, `status` or `menu`."),
        ("handlers.scrolldragend-target", "attach `scrolldragend=` to a `scroll` or `list`"),
        ("handlers.scrolldragstart-target", "attach `scrolldragstart=` to a `scroll` or `list`"),
        ("handlers.drop-target", "Add `dropAccept` with one type of your app, such as `x-exact/card`. A bare `drop` takes files on the web and local items on iOS. On Linux and on standalone iOS and macOS views, use `dropAccept=\"x-exact/file\"` for any file or a filter such as `text/csv,.csv`."),
        ("handlers.dragend-event", "Take no `DragEvent` in this action. On iOS, macOS and Linux it carries `dropEffect`. Here, let the `drop` action record what happened."),
        ("value.prop.dataTransfer", "Only iOS, macOS and Linux keep a dragged item inside the app. Add `text` to `DataTransfer` and remove `effectAllowed` for a copy that other apps can also take, or offer a Move button here."),
        ("value.prop.dropAccept", "Use one type of your app here, such as `x-exact/card`. A bare `drop` takes files on the web and local items on iOS. On Linux and on standalone iOS and macOS views, use `dropAccept=\"x-exact/file\"` for any file or a list such as `text/csv,.csv`. Only Windows and the web take dragged text and links."),
        ("handlers.seeked-target", "Put `seeked` on a `video` in a standalone iOS or macOS app."),
        ("handlers.ratechange-target", "Put `ratechange` on a `video`. The speed of an `audio` changes only when the app binds another `playbackRate`."),
        ("handlers.audio-target", AUDIO_BUFFER_HINT),
        ("handlers.player-target", "Put this handler on a `video` or an `audio`."),
        ("handlers.picture-target", "Put this handler on a `video`."),
        ("handlers.refresh-target", "attach `refresh=` only on `<scroll>` or `<list>` nodes"),
        ("value.prop.navigationDetent-stops", "in every branch, name one or more stops of the route's `detents` line, spelled as there and each once, such as `medium large` with `detents=\"120 medium large\"`. Add a missing stop to that line, which can hold 32. If the value is computed, choose between literal lists"),
        ("value.prop.navigationDetent", "use ascending space-separated sheet heights such as `medium large`, `45% large`, `300 large` or `fit-content large` in every branch"),
        ("value.prop.navigationGrabber", "choose `visible`, `hidden` or `auto` in every branch"),
        ("navigationDetent.page-height", "A modal page with `navigationDetent=\"fit-content\"` measures its children. Remove the page's `height` or full-height `min-height`, or choose `navigationDetent=\"large\"`. If the route declares `detents`, those apply and the page needs no `navigationDetent`."),
        ("prop.navigationDetent", "declare the heights of a sheet route on its line, as in `modal detents=\"120 medium large\"`. On iOS, Android and the web its page can then choose among them with `navigationDetent`. Otherwise set a literal `navigationDetent` on a keyed iOS page with `navigationPresentation=\"modal\"`, a dialog sheet or named panel. For an adaptive iOS panel use `auto` or explicit heights without fit-content"),
        ("prop.navigationGrabber", "set `navigationGrabber` on a dialog sheet, an adaptive panel with explicit heights or a keyed sheet route"),
        ("prop.refreshing-target", "attach `refreshing=` only on `<scroll>` or `<list>` nodes"),
    ] {
        return_if!(raw.contains(key) => (Some(key.into()), Some(hint.into())));
    }
    (None, None)
}

/// The hint for rotations whose angles the host can show and whose conditions it cannot follow.
pub fn rotation_guidance<'a>(
    plan: &Plan,
    sites: impl IntoIterator<Item = &'a AdmissionSite>,
) -> Option<String> {
    let mut sites = sites.into_iter().peekable();
    sites.peek()?;
    sites
        .all(|&site| exact_core_plan::presentation::refuses_condition(plan, site))
        .then(|| ROTATION_CONDITION_HINT.into())
}

/// For a refused transition, name the properties at `sites` that the host cannot animate. For a
/// refused rotation, tell a condition from an angle.
pub fn refusal_guidance<'a>(
    plan: &Plan,
    key: &str,
    sites: impl IntoIterator<Item = &'a AdmissionSite>,
) -> Option<String> {
    if key == "value.style.transition" {
        let bindings = sites.into_iter().filter_map(|site| site.binding(plan));
        return Some(transition_guidance(plan, bindings));
    }
    let hint = format_refusal_guidance(key).1;
    if key.starts_with("value.style.rotate") {
        return rotation_guidance(plan, sites).or(hint);
    }
    hint
}

fn transition_guidance(plan: &Plan, bindings: impl Iterator<Item = BindingsRow>) -> String {
    let names: BTreeSet<_> = bindings
        .flat_map(|b| exact_core_plan::presentation::refused_transitions(plan, &b))
        .collect();
    if names.len() == 1 && names.contains("visibility") {
        if exact_core_plan::uses_motion_results(plan) {
            return "Set visibility on the same box and choose between visible and hidden. A motion(..., then=...) action cannot wait for a visibility deadline. Remove the wait or target a separate layer by its literal id.".into();
        }
        return "Set visibility on the same box and choose between visible and hidden. Use a literal transition list or a choice of lists. For example, use visibility 0s 600ms to delay a change.".into();
    }
    if names.is_empty() {
        return TRANSITION_HINT.into();
    }
    let list = Vec::from_iter(names.iter().map(|name| format!("`{name}`"))).join(", ");
    format!("This host cannot transition {list}. It can transition `transform`, `translate`, `scale`, `rotate`, `opacity`, `background-color` and a numeric `height`. Remove the other properties from the list.")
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
            guidance: refusal_guidance(plan, key, &site),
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
    matches!((bound(PropId::Min, 0), bound(PropId::Max, 1439)), (Some(min), Some(max)) if min <= max)
        && [PropId::Value, PropId::Start].into_iter().all(|id| {
            last_prop(plan, node, id)
                .and_then(|b| single_constant_word(plan, &b))
                .is_none_or(|v| exact_core_plan::clock_minutes(&v).is_some())
        })
}

pub const SPINBUTTON_REPAIR: &str = "Write the role on a `column`, `row` or `view` with `tabindex=0` and a `keydown` handler for `ArrowUp` and `ArrowDown`, and without `press`.";
pub const OWN_SET_REPAIR: &str =
    "Put `role=\"row\"` on a layout row and `press` on a button inside it.";
pub const DATE_TIME_REPAIR: &str =
    "Write literal values as YYYY-MM-DDTHH:mm and put min before max.";

/// Each literal of a local date and time must be written `YYYY-MM-DDTHH:mm`, and the bounds must
/// be in order.
pub fn date_time_picker_supported(plan: &Plan, node: &NodesRow) -> bool {
    let stamp = |word: &str| {
        let (day, time) = word.split_once('T')?;
        Some((
            exact_stdlib::time::iso_day(day)?,
            exact_core_plan::clock_minutes(time)?,
        ))
    };
    let literals = [PropId::Min, PropId::Max, PropId::Value, PropId::Start].map(|id| {
        last_prop(plan, node, id)
            .and_then(|b| single_constant_word(plan, &b))
            .filter(|word| !word.is_empty())
            .map(|word| stamp(&word))
    });
    !literals.contains(&Some(None)) && !matches!(literals, [Some(min), Some(max), ..] if min > max)
}

/// A `step` that no system picker can keep.
pub struct UnkeptStep {
    pub binding: exact_plan::BindingsId,
    /// The last part of the finding's key.
    pub key: &'static str,
    pub reason: &'static str,
    pub repair: &'static str,
}

/// Both Apple hosts count whole days from min and minutes from the hour.
pub fn unkept_step(plan: &Plan, node: &NodesRow) -> Option<UnkeptStep> {
    let ids = node.bindings.iter();
    let binding = ids
        .filter(|&id| plan.binding(id).is_prop(PropId::Step))
        .last()?;
    let step = single_constant_word(plan, &plan.binding(binding)).and_then(|s| s.parse().ok());
    match exact_scene::kind_of_schema(NodeType::Control, selection::control_kind(plan, node))? {
        // The scene carries whole days exactly through 2^24.
        Kind::Date => (!matches!(step, Some(1..=16_777_216))).then_some(UnkeptStep {
            binding,
            key: "date-step",
            reason: "calendars need a fixed step in whole days",
            repair:
                "Set `step` to a whole number from 1 to 16777216, or omit it to offer every day.",
        }),
        Kind::Time | Kind::DateTimeLocal => {
            let min = match last_prop(plan, node, PropId::Min) {
                None => Some(0),
                Some(b) => single_constant_word(plan, &b)
                    .and_then(|word| exact_core_plan::clock_minutes(word.rsplit('T').next()?)),
            };
            let kept = step.is_some_and(|step: u32| {
                (60..3600).contains(&step)
                    && step % 60 == 0
                    && 3600 % step == 0
                    && min.is_some_and(|min| u32::from(min) * 60 % step == 0)
            });
            (!kept).then_some(UnkeptStep {
                binding,
                key: "time-step",
                reason: "inputs with a time count whole minutes from the hour, so they cannot keep this step",
                repair: "Divide the hour into whole minutes, such as `step=\"900\"` for 15 minutes, and start at a literal `min` on a step.",
            })
        }
        _ => None,
    }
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

pub(crate) fn uikit_motion(plan: &Plan, canvas: bool) -> Result<(bool, bool), &'static str> {
    let animations = link::plan_uses_animations(plan)
        || (!canvas && exact_core_plan::page_motion::has_page_motion(plan));
    if canvas && animations {
        return Err("Remove element animations from Canvas plans or use a UIKit app.");
    }
    Ok((
        animations,
        animations || link::plan_uses_press_feedback(plan),
    ))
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
    .chain(selection::canvas_traits(plan).map(|(_, message)| message.to_owned()))
}

/// The iOS sessions that link no Swift provider.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unlinked {
    /// A Canvas session with the drawers of `data/`.
    Drawers,
    Collection,
    /// `check_files` in `build/origin.rs` answers for the calls.
    AccountCollection,
}

pub(crate) fn links_incoming_calls(plan: &Plan) -> bool {
    local::calls(plan)
        .any(|row| modules::provider_interface(plan.str(row.package)) == modules::calls::PACKAGE_ID)
}

/// Use the same provider rows as `Selected::select_app_providers`, including
/// standard packages that the compiler binds to a local Swift provider.
fn unlinked_providers(
    transport: Option<&str>,
    plan: &Plan,
    manifest: &contract::Manifest,
    session: Unlinked,
) -> Vec<IosAdmissionRefusal> {
    if !local::has_calls(plan) && !local::has_views(plan) {
        return Vec::new();
    }
    let (place, other) = match session {
        Unlinked::Drawers => (
            "in the Canvas session that links drawers from `data/`",
            "each `canvas` that `data/` draws",
        ),
        _ => ("in an iOS app with a collection", "the collection"),
    };
    let refusal = |key: &str, what: String, package| {
        let package = modules::provider_interface(plan.str(package));
        let guidance = if manifest.linked_locals().any(|id| id == package) {
            format!("Remove `{package}` from `link` in app.json and remove its uses, or remove {other}.")
        } else {
            format!("Remove {what} or {other}.")
        };
        IosAdmissionRefusal {
            key: Some(key.into()),
            message: format!("{what} from `{package}` cannot run {place}."),
            guidance: Some(guidance),
            ..Default::default()
        }
    };
    // Resolving ExactCalls always selects a transport. Until then we cannot
    // distinguish its operations from other local providers.
    let unresolved = transport.is_none() && links_incoming_calls(plan);
    let calls = local::calls(plan).filter(|row| {
        let id = modules::provider_interface(plan.str(row.package));
        match session {
            Unlinked::AccountCollection if transport.is_none() => false,
            Unlinked::Drawers => true,
            Unlinked::Collection if unresolved || row.live => false,
            Unlinked::Collection | Unlinked::AccountCollection => transport
                .is_none_or(|transport| id != modules::calls::PACKAGE_ID && id != transport),
        }
    });
    let calls = calls.map(|row| IosAdmissionRefusal {
        site: Some(AdmissionSite::ModuleSource(
            plan.sources[row.source.0 as usize].name,
        )),
        ..refusal(
            "modules.send",
            format!("`{}`", plan.str(row.declared)),
            row.package,
        )
    });
    let mut placements = BTreeMap::<_, Vec<_>>::new();
    if local::has_views(plan) {
        for (id, node) in (0u32..).map(NodesId).zip(plan.nodes.iter()) {
            if let Some(tag) =
                exact_core_plan::literal_text(plan, &node, PropId::NativeViewModuleName)
            {
                placements.entry(tag).or_default().push(id);
            }
        }
    }
    let views = local::views(plan).map(|view| {
        let tag = plan.str(view.tag);
        let prefix = modules::view_tag(plan.str(view.package), "");
        let name = tag.strip_prefix(&prefix).unwrap_or(tag);
        IosAdmissionRefusal {
            nodes: placements.remove(tag).unwrap_or_default(),
            ..refusal(
                "host.ios.native-views",
                format!("the `{name}` view"),
                view.package,
            )
        }
    });
    calls.chain(views).collect()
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

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Playback {
    pub audio: bool,
    /// The app follows or moves the player, which then watches its item.
    pub audio_reports: bool,
    pub audio_ticks: bool,
    pub audio_part: bool,
    pub audio_buffering: bool,
    pub remote_seek: bool,
    /// The app reads how loud its audio plays.
    pub audio_level: bool,
    pub video_seek: bool,
    pub video_reports: bool,
    pub video_ticks: bool,
    pub video_seeked: bool,
    pub video_policy: bool,
    /// A video plays the part of its file between `startTime` and `endTime`.
    pub part: bool,
    pub video_cuts: bool,
    pub video_start: bool,
    pub poster: bool,
    /// A video can float above other apps, for the app's command or the system's own button.
    pub picture: bool,
    pub background: bool,
    pub exclusive: bool,
    /// A player can name a picture for the system's controls.
    pub artwork: bool,
}

impl Playback {
    /// Whether an action moves a video or hears of its playback.
    pub(crate) fn drives_video(self) -> bool {
        self.video_seek || self.video_reports
    }

    /// Whether a player answers the app on its own.
    pub(crate) fn reports(self) -> bool {
        self.audio_reports || self.video_reports || self.picture
    }

    /// Whether a host that several apps share lacks this playback.
    pub(crate) fn needs_own_app(self) -> bool {
        self.audio
            || self.video_policy
            || self.part
            || self.video_cuts
            || self.video_start
            || self.poster
            || self.picture
            || self.drives_video()
    }
}

/// Why a video of this app cannot float for one of its commands.
pub fn picture_refusal(plan: &Plan) -> Option<(&'static str, &'static str)> {
    let calls = |wrong: fn(&str, u64) -> bool| exact_core_plan::any_command(plan, wrong);
    let repair = if calls(|name, args| name == "requestPictureInPicture" && args != 1) {
        "Pass requestPictureInPicture the id of a video alone. Remove the image window options."
    } else if !link::plan_uses_video(plan) && calls(|name, _| name.ends_with("PictureInPicture")) {
        "Give requestPictureInPicture the id of a video."
    } else {
        return None;
    };
    Some(("command.requestPictureInPicture", repair))
}

pub fn reads_audio_level(plan: &Plan) -> Result<bool, &'static str> {
    exact_core_plan::native_tables::reads_audio_level(plan, modules::reads_level)
}

pub(crate) fn playback(
    plan: &Plan,
    manifest: &serde_json::Value,
    standalone: bool,
) -> Result<Playback, (&'static str, &'static str)> {
    use exact_apple_stamp::classify::{
        unlinked_audio, unlinked_video_events, unlinked_video_part, unlinked_video_picture,
        unlinked_video_policy, unlinked_video_seek, video_handles,
    };
    let mode = modules::requests_background_audio(manifest);
    if mode && !standalone {
        return Err((
            "host.ios.backgroundModes",
            "Remove audio from host.ios.backgroundModes or build a standalone UIKit app.",
        ));
    }
    let audio = unlinked_audio(plan);
    let buffering =
        |h: &exact_plan::HandlersRow| exact_core_plan::native_tables::buffer_event(h.event);
    reject_if!(!standalone && audio.is_none() && plan.handlers.iter().any(buffering) => (
        "handlers.audio-target", AUDIO_BUFFER_HINT,
    ));
    let is_audio = |n: &_| exact_core_plan::native_tables::is_audio(plan, n);
    let players = || plan.nodes.iter().filter(is_audio);
    let seeks = exact_core_plan::any_command(plan, |name, _| name == "fastSeek");
    let video_seek = unlinked_video_seek(plan);
    reject_if!(seeks && audio.is_none() && video_seek.is_none() => (
        "command.fastSeek",
        "Give fastSeek the id of a video or an audio.",
    ));
    let audio_level = reads_audio_level(plan).map_err(|repair| ("module.playbackLevel", repair))?;
    let policy = unlinked_video_policy(plan);
    let events = unlinked_video_events(plan);
    let part = unlinked_video_part(plan);
    let picture = unlinked_video_picture(plan);
    let button = mode && exact_core_plan::native_tables::picture_button(plan, false);
    let reason = policy
        .or(audio)
        .or(video_seek)
        .or(events)
        .or(part)
        .or(exact_apple_stamp::classify::unlinked_video_cuts(plan))
        .or(exact_apple_stamp::classify::unlinked_video_start(plan))
        .or(exact_apple_stamp::classify::unlinked_video_poster(plan))
        .or(picture);
    reject_if!(!standalone && reason.is_some() => reason.unwrap_or_default());
    if picture.is_some() {
        picture_refusal(plan).map_or(Ok(()), Err)?;
        reject_if!(!mode => (
            "host.ios.backgroundModes",
            r#"A floating video plays on behind other apps. Set "host": { "ios": { "backgroundModes": ["audio"] } } in app.json."#,
        ));
    }
    let Some(reason) = reason else {
        return Ok(Playback {
            picture: button,
            ..Default::default()
        });
    };
    if players().any(|n| !exact_core_plan::native_tables::foreground_audio(plan, &n)) {
        return Err(("node.Audio", "Use audio without controls. Bind src, paused, autoplay, loop, muted, volume, playbackRate, currentTime, startTime or endTime, and handle play, waiting, playing, pause, ended, error, timeupdate or durationchange."));
    }
    let continues = policy.is_some()
        && plan.nodes.iter().enumerate().any(|(i, node)| {
            link::may_continue_video(plan, &node) && !inactive_site(plan, NodesId(i as u32))
        });
    let session = manifest["audio_session"].as_str();
    let background = continues || (audio.is_some() && mode);
    if background && !(mode && matches!(session, Some("playback" | "playback-mix"))) {
        return Err((reason.0, "For background audio or audiovisualBackgroundPlaybackPolicy set to continuesIfPossible, set audio_session to playback or playback-mix and include audio in host.ios.backgroundModes."));
    }
    Ok(Playback {
        remote_seek: background
            && session == Some("playback")
            && players().any(|n| last_prop(plan, &n, PropId::CurrentTime).is_some()),
        audio_level,
        video_seek: video_seek.is_some(),
        video_reports: events.is_some() || exact_core_plan::native_tables::video_cuts(plan),
        video_seeked: video_handles(plan, exact_plan::EventKind::Seeked),
        video_ticks: video_handles(plan, exact_plan::EventKind::Timeupdate),
        video_policy: policy.is_some(),
        video_cuts: exact_core_plan::native_tables::video_cuts(plan),
        video_start: exact_core_plan::native_tables::video_start(plan),
        poster: exact_core_plan::native_tables::video_poster(plan),
        part: part.is_some(),
        picture: picture.is_some() || button,
        background,
        exclusive: mode && session == Some("playback"),
        artwork: link::plan_uses_media_artwork(plan),
        ..Playback::foreground_audio(plan, seeks)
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
    map.select_presented_scroll_views(plan, "ios", |p, linked, site| {
        let checked = check_ios_plan(p, map.compiled_app_root(), false, linked);
        for refusal in checked.as_ref().err().into_iter().flatten() {
            refusal.sites().for_each(|id| site(id, &refusal.message));
        }
        checked
    });
}

/// Run UIKit presentation checks even when shared engine admission already refused the plan.
pub fn check_ios_plan(
    plan: &Plan,
    app_dir: &Path,
    is_origin: bool,
    check_links: bool,
) -> Result<PurposeAdvice, Vec<IosAdmissionRefusal>> {
    check_ios_product(plan, app_dir, is_origin, false, check_links, false)
}

mod ios_product;
pub use ios_product::*;

/// Styles the prebuilt development host refuses. `exact check ios` warns about each
/// one that a standalone app draws.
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
        let mut text = format!("The iOS development app and a build with `--host-pack` cannot present `{style}{value}`. {fix}");
        if !standalone.contains(&(site, name)) {
            text += &format!(" A standalone app presents it. {STANDALONE_BUILD}");
        }
        let site = binding.map_or(AdmissionSite::Node(node), |id| NodeBinding(node, id));
        (site, text)
    };
    refused(false).into_iter().map(describe).collect()
}

/// The tabs with a menu, a `contextmenu` action or a drop that do nothing on the oldest iOS of the
/// app. UIKit says where its bar draws a tab from iOS 17.
pub fn unplaced_tabs(
    plan: &Plan,
    manifest: Option<&contract::Manifest>,
) -> Vec<(AdmissionSite, String)> {
    let oldest = manifest
        .and_then(|m| exact_apple_stamp::plist::minimum_os(m, Some("16.0")).ok())
        .unwrap_or("16.0".into());
    if oldest.split('.').next() != Some("16") {
        return Vec::new();
    }
    let text = "On iOS 16 the native tab bar cannot locate this tab for `contextPopover`, `contextmenu` or drag and drop. UIKit reports tab positions from iOS 17. Set `host.ios.minimumOS` to \"17.0\" in app.json to leave iOS 16 out, or offer the action in the page too.";
    selection::tab_targets(plan)
        .map(|node| (AdmissionSite::Node(node), text.to_owned()))
        .collect()
}

/// The parts of an authored menu that UIKit cannot display.
pub fn menu_warnings(plan: &Plan) -> Vec<(AdmissionSite, String)> {
    popovers::unread_menu_bindings(plan, inactive_site)
        .into_iter()
        .map(|(node, binding)| {
            let value = plan.binding(binding);
            let warning = if value.is_prop(PropId::PositionAnchor) {
                "On iOS only a page button can open a menu at its `position-anchor`. Open this menu with `popovertarget` on a page button or omit `position-anchor`."
            } else {
                "UIKit chooses the side of a menu. Omit `position-area` or use a popover without `role=\"menu\"` to request a side on iOS."
            };
            (NodeBinding(node, binding), warning.to_owned())
        })
        .collect()
}

struct SceneAdmission {
    refusals: Vec<IosAdmissionRefusal>,
    bar_menus: bool,
}

/// What to do about an `iframe` that iOS cannot show.
const FRAME_HINT: &str = "For an HTTPS page, set `height`, `sandbox` and `navigate=`. To run scripts, use sandbox=\"allow-scripts\" with `navigate=`. For messages, use an app-owned widget, see “Build a widget” in `modules/AUTHORING.md`. To keep the `iframe` on other platforms, move it to a component file that you import `by platform`, and add an `.ios.contract` file without it.";

/// A field reports a paste only where the app links its own editor for it.
fn paste_refusals(
    plan: &Plan,
    canvas: bool,
    is_origin: bool,
) -> impl Iterator<Item = IosAdmissionRefusal> + '_ {
    let paste = exact_plan::EventKind::Paste;
    let alerts = selection::alert_nodes(plan, |n| exact_core_plan::handles(plan, n, paste));
    let mut unlinked = Vec::new();
    let mut other = Vec::new();
    for (id, node) in exact_core_plan::native_tables::listeners(plan, paste) {
        if inactive_site(plan, id) {
            continue;
        }
        if canvas || is_origin {
            unlinked.push(id);
        } else if (!exact_core_plan::hears_paste(plan, &node)
            && exact_core_plan::lists::selection(plan, &node).is_none())
            || alerts.contains(&id)
        {
            other.push(id);
        }
    }
    [
        (
            unlinked,
            if is_origin {
                "an iOS Origin app cannot hand pasted files to its server"
            } else {
                "UIKit with Canvas cannot report `paste`"
            },
            "Use `input` or `change` to read the updated field value, including pasted text.",
        ),
        (
            other,
            "`paste=` needs a bound `list`, a `textarea` or a one-line text `input` on iOS",
            "Add `bind=` to the virtualized list or move `paste=` to the `textarea` or `input` that takes the keyboard. Password, search and `multiple` inputs and the fields of an alert keep UIKit's paste.",
        ),
    ]
    .into_iter()
    .filter(|(nodes, ..)| !nodes.is_empty())
    .map(|(nodes, message, guidance)| IosAdmissionRefusal {
        key: Some("handlers.event.paste".into()),
        message: message.into(),
        guidance: Some(guidance.into()),
        nodes,
        ..Default::default()
    })
}

pub(crate) fn keyboard_context_refusal(plan: &Plan) -> Option<IosAdmissionRefusal> {
    let mut nodes = selection::unsupported_keyboard_contexts(plan);
    nodes.retain(|&id| !inactive_site(plan, id));
    (!nodes.is_empty()).then(|| IosAdmissionRefusal {
        key: Some("host.ios.keyboard-context".into()),
        message: "Use `-exact-keyboard-context` on a text input or textarea outside alert prompts and system search bars.".into(),
        guidance: Some("Remove `-exact-keyboard-context` here or move the editor into the page.".into()),
        nodes,
        ..Default::default()
    })
}

const CONTROL_REPAIR: &str = "use a styled pressable toggle/control or target `macos` / `web`";

fn inspect_scene(plan: &Plan, canvas: bool, has_world: bool) -> SceneAdmission {
    let mut refusals = Vec::new();
    refusals.extend(keyboard_context_refusal(plan));
    if has_world {
        if let Some((key, message)) = classify::unlinked_template(plan) {
            refusals.push(IosAdmissionRefusal {
                key: Some(key.into()),
                message: message.into(),
                ..Default::default()
            });
        }
    }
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
    let stepper = selection::stepper(plan, canvas, false);
    let switch_control = selection::switch_control(plan, canvas, false);
    let checkbox = !canvas && exact_core_plan::needs_checkbox(plan);
    let file_picker = selection::file_picker(plan, canvas, false);
    let date_picker = selection::date_picker(plan, canvas, false);
    let bridge = exact_apple_stamp::gesture::needs_gesture_bridge(plan);
    let popovers = popovers::inspect(plan, inactive_site);
    if !popovers.invalid_previews.is_empty() {
        refusals.push(IosAdmissionRefusal {
            key: Some("host.ios.context-preview".into()),
            message: popovers::PREVIEW_MESSAGE.into(),
            guidance: Some(popovers::PREVIEW_GUIDANCE.into()),
            nodes: popovers.invalid_previews,
            ..Default::default()
        });
    }
    if !popovers.silent_menus.is_empty() {
        refusals.push(IosAdmissionRefusal {
            key: Some("host.ios.menu-toggle".into()),
            message: popovers::TOGGLE_MESSAGE.into(),
            guidance: Some(popovers::TOGGLE_GUIDANCE.into()),
            nodes: popovers.silent_menus,
            ..Default::default()
        });
    }
    if popovers.invalid_command || !popovers.refused.is_empty() {
        refusals.push(IosAdmissionRefusal {
            key: Some("host.ios.unpresented-popover".into()),
            message: popovers::MESSAGE.into(),
            guidance: Some(popovers::GUIDANCE.into()),
            nodes: popovers.refused,
            ..Default::default()
        });
    }
    let drags = contract::drags::uikit_refusals(plan);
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
        if classify::scrolling_material(plan, &node) {
            let key = if node.bindings.iter().any(|id| faded.contains(&id)) {
                "host.ios.progressive-blur"
            } else {
                "host.ios.scrolling-material"
            };
            refuse(
                key.into(),
                classify::SCROLLING_MATERIAL.into(),
                classify::MATERIAL_HINT,
            );
        }
        for r in drags.iter().filter(|r| r.node == node_id) {
            refuse(format!("host.ios.{}", r.key), r.message.into(), r.hint);
        }
        if !bridge && !node.handlers.is_empty() {
            for event in build::bridge_events(plan, &node) {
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
            // These roles choose the control. A role chosen at run time does not.
            let role_hint = ["switch", "spinbutton"].into_iter().find(|hint| {
                role_binding
                    .as_ref()
                    .is_some_and(|b| all_closed_words(plan, b, |r| r == *hint))
            });
            let is_switch = role_hint == Some("switch");
            let (mut has_time, mut has_date_time) = (false, false);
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
                        has_date_time |= k == Kind::DateTimeLocal;
                        let linked = match k {
                            Kind::Select => select_control,
                            Kind::Range => slider,
                            Kind::Stepper => stepper,
                            Kind::Switch => switch_control,
                            Kind::Checkbox => checkbox,
                            Kind::File => file_picker,
                            Kind::Date | Kind::Time | Kind::DateTimeLocal => date_picker,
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
            if let Some(step) = unkept_step(plan, &node).filter(|_| type_ok) {
                if !inactive_site(plan, node_id) {
                    refusals.push(IosAdmissionRefusal {
                        key: Some(format!("host.ios.{}", step.key)),
                        message: format!("UIKit {}", step.reason),
                        guidance: Some(step.repair.into()),
                        nodes: vec![node_id],
                        binding: Some(step.binding),
                        ..Default::default()
                    });
                }
                continue;
            }
            if type_ok && has_time && !minute_picker_supported(plan, &node) {
                refuse(
                    "host.ios.time-precision".into(),
                    "UIKit time inputs use minute precision and same-day bounds".into(),
                    "use HH:mm, and specify constant min and max in chronological order",
                );
                continue;
            }
            if type_ok && has_date_time && !date_time_picker_supported(plan, &node) {
                refuse(
                    "host.ios.time-precision".into(),
                    "UIKit inputs for a date and time use minute precision".into(),
                    DATE_TIME_REPAIR,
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
                    CONTROL_REPAIR,
                );
                continue;
            }
        }
        if canvas && selection::control_kind(plan, &node) == Some(ControlKind::Color) {
            refuse(
                "host.ios.unpresented-control.color".into(),
                "UIKit with Canvas cannot present a native `color` control.".into(),
                CONTROL_REPAIR,
            );
            continue;
        }
        if let Some(ref rb) = role_binding {
            let presented = |role| match role {
                Role::Row | Role::Toolbar => {
                    node.node_type == NodeType::View as u8
                        && !exact_core_plan::has_press_action(plan, &node)
                        && (role == Role::Row
                            || last_prop(plan, &node, PropId::ToolbarPlacement).is_none_or(|b| {
                                single_constant_word(plan, &b).as_deref() == Some("bottom")
                            }))
                }
                Role::Spinbutton if hosts_spinbutton(plan, &node) => true,
                Role::Combobox if node.node_type == NodeType::TextInput as u8 => {
                    !exact_core_plan::vertical_input(plan, &node)
                        && last_prop(plan, &node, PropId::SemanticTag).is_none_or(|b| {
                            selection::literal_string(plan, b.expr) != Some("textarea")
                        })
                        && last_prop(plan, &node, PropId::Type)
                            .is_none_or(|b| selection::literal_string(plan, b.expr) == Some("text"))
                }
                Role::Combobox | Role::Slider | Role::Spinbutton => native_role == Some(role),
                Role::Menu | Role::Menuitem | Role::Menuitemradio | Role::Menuitemcheckbox => {
                    role.presented(Host::Uikit) && popovers.menus.contains(&node_id)
                }
                _ => role.presented(Host::Uikit),
            };
            let closed = exact_core_plan::closed_string_words(
                plan,
                rb,
                |raw| match Role::authored(raw) {
                    Ok(Some(role)) if !presented(role) => {
                        let name = role.name();
                        let key = format!("host.ios.unpresented-role.{name}");
                        if role == Role::Spinbutton {
                            refuse(
                                key,
                                "UIKit cannot adjust this `role=\"spinbutton\"`.".into(),
                                SPINBUTTON_REPAIR,
                            );
                        } else if !rb.written && role == Role::Paragraph {
                            refuse(
                                key,
                                "UIKit cannot present the `paragraph` role implied by `p`.".into(),
                                "Replace `p` with `text` and keep its contents.",
                            );
                        } else if role == Role::Toolbar {
                            refuse(
                                key,
                                "UIKit needs a container for `role=\"toolbar\"`.".into(),
                                "Put the role on a row or column and the press action on each button. Omit `toolbarPlacement` in the page or use `bottom` for the native bar.",
                            );
                        } else if role == Role::Combobox {
                            refuse(
                                key,
                                r#"UIKit needs a text field for `role="combobox"`."#.into(),
                                r#"Put role="combobox" on a single-line input with type="text" or no type."#,
                            );
                        } else if role == Role::Row {
                            refuse(
                                key,
                                format!("UIKit cannot present `role=\"{name}\"`."),
                                OWN_SET_REPAIR,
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
                },
            );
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
    intents: bool,
    unlinked: Option<(&contract::Manifest, Unlinked)>,
    other: Vec<String>,
    fix: &[&str],
) -> crate::Result<(bool, local::Packages)> {
    if let Some((full, sites)) = map.unpruned() {
        if let Err(refusals) = admit_ios_plan(full, app_dir, false) {
            return Err(product_failure(full, sites, refusals, Vec::new(), fix));
        }
    }
    let mut scene = inspect_scene(plan, canvas, has_world);
    scene.refusals.extend(paste_refusals(plan, canvas, false));
    if has_world && unlinked.is_none() {
        scene
            .refusals
            .extend(unlinked_drawing(plan, DRAWING_LINKS, intents, false));
    }
    let packages = ios_packages(plan, app_dir);
    if let Some((manifest, session)) = unlinked {
        let transport = packages
            .as_ref()
            .ok()
            .and_then(|p| p.call_transport.as_deref());
        let refusals = unlinked_providers(transport, plan, manifest, session);
        scene.refusals.extend(refusals);
    }
    match packages {
        Ok(packages) if scene.refusals.is_empty() && other.is_empty() => {
            packages.warn_short_purposes();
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
