//! Pay-for-use composable gesture, `motion.wasm`, and drag-to-reorder admission (`LLP 1241` D4, `LLP 1215.001`–`1215.004`).
use crate::plan::Plan;
use crate::{control_emission::pick, projection::Page};
use exact_kernel_style::{PropId, StyleId};
use exact_motion::animation::{Animations, FillMode};
use exact_plan::EventKind;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    process::Command,
};

#[path = "drag_timelines.rs"]
pub(crate) mod drags;

/// The start of the attribute that names an element's layout timing. Quotes in text are escaped,
/// so only the attribute can contain it.
pub(crate) const LAYOUT_MARK: &str = "data-exact-move=\"";

pub(crate) fn check(
    raw: &exact_plan::Plan,
    map: &contract::SourceMap,
    app: &Path,
    census: &mut crate::census::Census,
) -> Vec<exact_diag::Diagnostic> {
    census.motion = Motion::default();
    let mut warnings: Vec<exact_diag::Diagnostic> = Vec::new();
    let (exit, exits) = map
        .style_declaration_count(StyleId::ExitAnimation)
        .expect("exit style name");
    let (layout, layouts) = map
        .style_declaration_count(StyleId::LayoutTransition)
        .expect("layout style name");
    if exits + layouts == 0 {
        return warnings;
    }
    let warn = |message| {
        let mut note = exact_diag::Diagnostic::new(crate::diagnostic::MOTION_IGNORED, message);
        note.doc = "web/ELEMENTS-AND-STYLES.md".into();
        note
    };
    // Elements that share a style share its declaration, which warns once.
    let mut report = |note: exact_diag::Diagnostic| {
        if note.range.is_none() || !warnings.iter().any(|w| w.range == note.range) {
            warnings.push(note);
        }
    };
    // Check choices on a separate plan so probing them selects no page helpers.
    let mut plan = Plan::new(raw);
    plan.facts.route_options.embedded = census.embed.is_some();
    let plan = &plan;
    let frames = exact_plan_kernel_helpers::bridge::keyframes(plan);

    for (site, node) in plan.nodes.iter().enumerate() {
        for (style_id, name) in [
            (StyleId::ExitAnimation, exit),
            (StyleId::LayoutTransition, layout),
        ] {
            let Some(id) = crate::mode::style_binding(plan, &node, style_id) else {
                continue;
            };
            let b = plan.binding(id);
            let mut scope = crate::expr::Scope::at_arm(plan, node.arm);
            scope.string_choices = true;
            scope.optional_style = true;
            scope.validate_only = true;
            let mut choices = BTreeMap::new();
            let mut closing = Closing::new(plan, site, id);
            let mut moves = BTreeMap::new();
            let result = crate::expr::finite(plan, b.expr, &scope, &mut |value| {
                if matches!(value, exact_plan::Value::Option(None)) {
                    return Ok(String::new());
                }
                let (mut style, _) = crate::mode::read(plan, &b, value, 0)
                    .map_err(|_| format!("Invalid {name} value {:?}", value.text()))?;
                if let Some(why) = frames.resolve(&mut style.rare.exit_animation).first() {
                    return Err(format!("{name} names missing keyframes. {why}"));
                }
                if name == exit && !style.rare.exit_animation.0.is_empty() {
                    let exit = &style.rare.exit_animation;
                    choices.insert(value.text().to_owned(), crate::keyframes::effect(exit));
                    if let Some(closing) = &mut closing {
                        closing.add(plan, value.text(), exit);
                    }
                }
                if style_id == StyleId::LayoutTransition {
                    let timing = layout_timing(&style.rare.layout_transition)?;
                    moves.insert(value.text().to_owned(), timing);
                }
                Ok(String::new())
            });
            if let Err(why) = result {
                census.refuse(format!("binding:{}", id.0), why);
                continue;
            }
            if moves.values().any(Option::is_some) {
                if closing.is_some() {
                    let mut note = warn(format!(
                        "The web moves a dialog or a popover immediately. Put {layout} on a box inside it."
                    ));
                    note.range = crate::provenance::binding(map, site, &b, app).map(|(_, r)| r);
                    report(note);
                } else {
                    let layouts = &mut census.motion.layouts;
                    let moves = moves
                        .into_iter()
                        .map(|(text, timing)| (text, timing.map(|timing| layouts.timing(timing))))
                        .collect();
                    layouts.sites.insert(site, Choices(id, moves));
                }
            }
            if choices.is_empty() {
                continue;
            }
            let closes = closing.is_some();
            if let Some(closing) = closing {
                let rules = census.control_paint.entry(site).or_default();
                rules.push_str(&closing.rules(site));
                census.motion.closing.insert(site, closing);
            }
            if node.arm.is_some() {
                match crate::keyframes::check_exit(plan, site) {
                    Ok(scrolls) => {
                        census.motion.exit_embed = census.embed.is_some();
                        census.motion.exit_fields |= scrolls;
                        census.motion.exits.insert(site, Choices(id, choices));
                    }
                    // The exit still plays when the dialog or popover closes in place.
                    Err(_) if closes => {}
                    Err(why) => {
                        let mut note = warn(format!(
                            "The web removes this element immediately. {exit} {why}"
                        ));
                        note.range = crate::provenance::binding(map, site, &b, app).map(|(_, r)| r);
                        report(note);
                    }
                }
            }
        }
    }
    warnings
}

/// The timing of a layout transition as `layout-motion.js` reads it: milliseconds, the delay, the
/// easing, and whether it is a spring.
fn layout_timing(transitions: &exact_motion::Transitions) -> Result<Option<String>, String> {
    let Some(row) = transitions.matching(exact_motion::Property::Layout) else {
        return Ok(None);
    };
    let (seconds, easing) = crate::height_drag::css_timing(row)
        .map_err(|why| format!("-exact-layout-transition spring {why}"))?;
    let spring = matches!(row.timing, exact_motion::TimingFunction::Spring(_));
    let [duration, delay] = [seconds, row.delay].map(|s| (s * 1e6).round() / 1e3);
    Ok((duration + delay > 0.)
        .then(|| format!("[{duration},{delay},'{easing}'{}]", pick(spring, ",1"))))
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "exact_plan::BindingsId")]
struct Binding(u32);

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Choices<T>(
    #[serde(with = "Binding")] exact_plan::BindingsId,
    BTreeMap<String, T>,
);

/// The elements whose layout changes play, and the timings they share.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
struct Layouts {
    /// The timing that each authored value selects. `None` moves the box at once.
    sites: BTreeMap<usize, Choices<Option<usize>>>,
    timings: Vec<String>,
}

impl Layouts {
    fn timing(&mut self, timing: String) -> usize {
        let at = self.timings.iter().position(|t| *t == timing);
        at.unwrap_or_else(|| {
            self.timings.push(timing);
            self.timings.len() - 1
        })
    }
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Motion {
    pan: bool,
    /// The dialogs and popovers whose exit plays as they close.
    closing: BTreeMap<usize, Closing>,
    layouts: Layouts,
    exits: BTreeMap<usize, Choices<String>>,
    exit_fields: bool,
    exit_embed: bool,
    wasm: bool,
    /// The published module that loads the program engine.
    module: String,
    engine: String,
    /// An element that a finger can drag, other than a row being reordered.
    pub(crate) surface: bool,
    reorder: bool,
    tap_position: bool,
    pinch: bool,
    /// More than one element has a gesture, so one can be inside another.
    nested: bool,
    photo_geometry: bool,
    photo_release: bool,
    /// A `photo-transform` without a handle, which scales around the centre of its element.
    centered: bool,
    percent_knee: bool,
    cancel_press: bool,
    /// The names of the drag timelines.
    pub(crate) drags: BTreeSet<String>,
    pub(crate) knee_range: bool,
    swipe_haptic: bool,
    retune: bool,
}

impl Motion {
    /// The number of the exit in `style`, for `data-exact-exit`.
    pub(crate) fn closing_exit(&self, site: usize, exit: &Animations) -> Option<usize> {
        let css = exit.css();
        self.closing
            .get(&site)?
            .exits
            .iter()
            .position(|e| e.css == css)
    }

    /// The same number as an expression over the live state, or an empty text without an exit.
    pub(crate) fn closing_row(
        &self,
        plan: &Plan,
        scope: &crate::expr::Scope,
        site: usize,
    ) -> Result<Option<String>, String> {
        let Some(closing) = self.closing.get(&site) else {
            return Ok(None);
        };
        let exit = |text: &str| closing.texts.get(text).copied();
        number(plan, scope, closing.binding, exit).map(Some)
    }

    /// The number of the layout timing in `style`, for `data-exact-move`. It is empty while the
    /// box moves at once, so that the script still knows the place it leaves.
    pub(crate) fn layout_mark(
        &self,
        site: usize,
        transitions: &exact_motion::Transitions,
    ) -> Option<String> {
        self.layouts.sites.get(&site)?;
        let timing = layout_timing(transitions).ok().flatten();
        let at = timing.and_then(|timing| self.layouts.timings.iter().position(|t| *t == timing));
        Some(at.map_or_else(String::new, |at| at.to_string()))
    }

    /// Removes the marks from a page that no script changes. Only the finished page tells which it is.
    pub(crate) fn drop_layout_marks(&self, html: &mut String) {
        if self.layouts.sites.is_empty() {
            return;
        }
        let mark = format!(" {LAYOUT_MARK}");
        let mut parts = html.split(&mark);
        let mut kept = parts.next().unwrap_or_default().to_owned();
        kept.extend(parts.map(|part| part.split_once('"').expect("a closed attribute").1));
        *html = kept;
    }

    /// The same number as an expression over the live state.
    pub(crate) fn layout_row(
        &self,
        plan: &Plan,
        scope: &crate::expr::Scope,
        site: usize,
    ) -> Result<Option<String>, String> {
        let Some(Choices(id, texts)) = self.layouts.sites.get(&site) else {
            return Ok(None);
        };
        number(plan, scope, *id, |text| texts.get(text).copied().flatten()).map(Some)
    }

    /// Whether `expr` is an exit that plays in place or a layout timing, and state can change it.
    pub(crate) fn live_choice(&self, plan: &Plan, expr: exact_plan::Code) -> bool {
        let exits = self.closing.values().map(|c| c.binding);
        let mut ids = exits.chain(self.layouts.sites.values().map(|row| row.0));
        ids.any(|id| plan.binding(id).expr == expr) && crate::active::reads_state(plan, expr)
    }

    /// Whether an action or the browser can close a dialog that has an exit.
    pub(crate) fn closes_dialogs(&self) -> bool {
        self.closing.values().any(|c| c.dialog)
    }

    /// Adds the script to a document that shows such a dialog or popover or can come to show one.
    /// Returns the names of the keyframes that those exits play.
    pub(crate) fn publish_closing(
        &self,
        page: &mut Page,
        plan: &Plan,
        census: &crate::census::Census,
    ) -> BTreeSet<String> {
        let live = !page.activation.is_empty();
        let shared = plan.facts.tx_split || census.shared_region_url;
        let here = |site: &usize| {
            let node = plan.node(exact_plan::NodesId(*site as u32));
            let emitted = || shared || crate::regions::emitted_node(plan, &node);
            page.control_sites.contains(site) || live && plan.baked_site(&node) && emitted()
        };
        let closing = self.closing.iter().filter(|(site, _)| here(site));
        let names: BTreeSet<_> = closing.flat_map(|(_, c)| c.names.clone()).collect();
        // An embedded module installs the script itself.
        if !names.is_empty() && census.embed.is_none() {
            let root = crate::embed_build::script_root(census.fragment.as_deref());
            // The session adopts the page's boxes by their places, so it may not find a script there.
            let leave = pick(live && !page.adopts, "document.currentScript?.remove();");
            page.run_fixed(&(self.closing_script(&root).unwrap_or_default() + leave));
        }
        names
    }

    /// Adds the script to a document whose state can move a marked box.
    pub(crate) fn publish_layouts(
        &self,
        page: &mut Page,
        plan: &Plan,
        census: &crate::census::Census,
    ) {
        let shared = plan.facts.tx_split || census.shared_region_url;
        let here = |site: &usize| {
            let node = plan.node(exact_plan::NodesId(*site as u32));
            shared || crate::regions::emitted_node(plan, &node)
        };
        // An embedded module installs the script itself.
        if page.activation.is_empty()
            || census.embed.is_some()
            || !self.layouts.sites.keys().any(here)
        {
            return;
        }
        let root = crate::embed_build::script_root(census.fragment.as_deref());
        // The session adopts the page's boxes by their places, so it may not find a script there.
        let leave = pick(!page.adopts, "document.currentScript?.remove();");
        page.run_fixed(&(self.layout_script(plan, &root, false).unwrap_or_default() + leave));
    }

    /// The script that plays the layout transitions under `root`.
    pub(crate) fn layout_script(&self, plan: &Plan, root: &str, embed: bool) -> Option<String> {
        if self.layouts.sites.is_empty() {
            return None;
        }
        let commands = crate::commands::selected(plan);
        let mut script = include_str!("layout-motion.js").to_owned();
        for (choice, selected) in [
            ("windows", crate::list_window::enabled(plan)),
            ("still", commands.still || commands.motion_end),
            ("ends", commands.motion_end),
            ("embed", embed),
            ("page", root == crate::embed_build::script_root(None)),
        ] {
            script = crate::routes::select_template(&script, choice, selected);
        }
        let timings = format!("[{}]", self.layouts.timings.join(","));
        let script = script
            .replace("/*root*/null", root)
            .replace("/*timings*/[]", &timings);
        Some(crate::events::compact_script(&script))
    }

    /// The script that plays the exits of the dialogs and popovers under `root`.
    pub(crate) fn closing_script(&self, root: &str) -> Option<String> {
        if self.closing.is_empty() {
            return None;
        }
        let mut script = include_str!("closing-exit.js").to_owned();
        for (choice, selected) in [
            ("dialog", self.closes_dialogs()),
            ("named", self.closing.values().any(|c| c.named)),
            ("popover", self.closing.values().any(|c| c.popover)),
        ] {
            script = crate::routes::select_template(&script, choice, selected);
        }
        let script = script.replace("/*root*/null", root);
        Some(crate::events::compact_script(&script))
    }

    pub(crate) fn exit_row(
        &self,
        plan: &Plan,
        scope: &crate::expr::Scope,
        site: usize,
        functions: &mut crate::shapes::ViewFunctions,
    ) -> Result<String, String> {
        let Some(Choices(id, choices)) = self.exits.get(&site) else {
            return Ok(String::new());
        };
        let mut scope = scope.clone();
        scope.string_choices = true;
        scope.optional_style = true;
        let (effect, _) =
            crate::expr::finite(plan, plan.binding(*id).expr, &scope, &mut |value| {
                Ok(choices
                    .get(value.text())
                    .map_or_else(|| "null".into(), |effect| functions.literal(effect)))
            })?;
        plan.facts.live_rows.borrow_mut().exits = true;
        Ok(format!(",exit:{effect}"))
    }

    /// Whether an element can leave a copy among the children of its parent.
    pub(crate) fn leaves_copies(&self) -> bool {
        !self.exits.is_empty()
    }

    pub(crate) fn wire_exits(
        &self,
        plan: &Plan,
        lazy_lists: bool,
        dom: &mut String,
    ) -> Result<(), String> {
        use crate::events::Template;
        // A transactional session can load a sibling's template after opening.
        let sibling = plan.facts.tx_split && self.leaves_copies();
        if !sibling && !plan.facts.live_rows.borrow().exits {
            return Ok(());
        }
        let modes = crate::mode::retained(plan)
            || matches!(plan.facts.ink_boundaries.get(), Some(Ok(ink)) if ink.iter().any(|i| i.reads));
        let tint = exact_motion::Property::TintColor.css_name();
        let tints =
            plan.keyframes
                .iter()
                .any(|rule| plan.str(rule.css).contains(tint))
                && (self.exits.values().any(|Choices(_, choices)| {
                    choices.values().any(|effect| effect.contains(tint))
                }) || crate::keyframes::stylesheet(plan, BTreeSet::new()).contains(tint));
        let mut script = include_str!("exit.js").to_owned();
        for (key, selected) in [
            ("tints", tints),
            ("lazy", lazy_lists),
            ("ends", crate::commands::selected(plan).motion_end),
            ("fields", self.exit_fields),
            ("windows", crate::list_window::enabled(plan)),
            ("groups", crate::viewport_list::enabled(plan)),
            ("embed", self.exit_embed),
            ("modes", modes),
            ("slide", plan.facts.route_options.slide),
        ] {
            script = crate::routes::select_template(&script, key, selected);
        }
        dom.patch("function patch(", "function patchContent(")?;
        dom.insert_str(0, &crate::events::compact_script(&script));
        Ok(())
    }

    fn admit(plan: &Plan, census: &mut crate::census::Census) -> Self {
        use crate::{diagnostic, plan::bindings, regions};
        use exact_core_plan::presentation::{
            cancels_presses, has_gesture, percent_knees, swipe_haptic,
        };
        use exact_core_plan::BindingKey;
        use EventKind as E;

        let mut motion = std::mem::take(&mut census.motion);
        for node in plan.nodes.iter().filter(|n| regions::emitted_node(plan, n)) {
            let gesture = has_gesture(plan, &node);
            motion.nested |= gesture && motion.surface;
            motion.surface |= gesture;
            motion.wasm |= gesture
                || bindings(plan, &node)
                    .any(|b| b.is_prop(PropId::ReorderFor) || b.is_prop(PropId::ReorderGroup));
            for id in node.handlers.iter() {
                let handler = plan.handler(id);
                let event = handler.event;
                let mut refuse = |what: &str, fix: &str| {
                    let site = format!("handler:{}", id.0);
                    let refusal = diagnostic::refusal(diagnostic::STATIC, what, fix);
                    census.record_refusal(site.clone(), refusal.actual(site));
                };
                let mut need = |clause: &str| {
                    let name = event.name();
                    let what =
                        format!("The web needs a gesture on this element to deliver `{name}`.");
                    let fix = format!("Add gesture=\"{clause}\" here or remove the handler");
                    refuse(&what, &fix);
                };
                match event {
                    E::Dblclick if !gesture => need("tap(taps=2)"),
                    E::Longpress if !gesture => need("long-press"),
                    E::Swipeleft if !gesture => need("swipe(left)"),
                    E::Swiperight if !gesture => need("swipe(right)"),
                    E::Detentrelease if !gesture => need("detents(translate, 0, 200)"),
                    E::Dblclick if !motion.tap_position => {
                        motion.tap_position = plan.takes_tap_position(&handler);
                    }
                    E::Pan | E::Panrelease => motion.pan = true,
                    E::Pinch | E::Pinchrelease => motion.pinch = true,
                    E::Reorderdrop => motion.reorder = true,
                    E::Transformrelease => motion.photo_release = true,
                    E::Transformgeometry => {
                        motion.photo_geometry = true;
                        if !bindings(plan, &node).any(|b| b.is_prop(PropId::TransformDragFor)) {
                            refuse(
                                "Only a transform drag handle sends `transformgeometry` on the web.",
                                "Set `transformDragFor` to the moving ancestor’s id and omit `gesture` on the handle",
                            );
                        } else if gesture {
                            refuse(
                                "A `gesture` on a `transformDragFor` handle blocks `transformrelease` on the web.",
                                "Remove `gesture` from the handle",
                            );
                        }
                    }
                    _ => {}
                }
            }
        }
        motion.drags = contract::drags::dragged(plan);
        motion.knee_range = !motion.drags.is_empty() && contract::drags::uses_knee_range(plan);
        for r in contract::drags::refusals(plan) {
            let site = format!("node:{}", r.node.0);
            let refusal = diagnostic::refusal(diagnostic::STATIC, r.message, r.hint);
            census.record_refusal(site.clone(), refusal.actual(site));
        }
        motion.surface |= motion.photo_geometry || motion.photo_release;
        motion.retune = motion.surface && exact_core_plan::presentation::changes_swipes(plan);
        motion.percent_knee = motion.surface && percent_knees(plan);
        motion.centered = motion.surface && exact_core_plan::presentation::scales_photos(plan);
        motion.cancel_press = motion.surface && plan.strings.iter().any(cancels_presses);
        motion.swipe_haptic = motion.surface && plan.strings.iter().any(swipe_haptic);
        motion.wasm |= motion.reorder || motion.surface;
        motion
    }

    pub(crate) fn init(
        app: &Path,
        plan: &mut Plan,
        census: &mut crate::census::Census,
        assets: &mut BTreeMap<String, Vec<u8>>,
        inputs: &mut BTreeMap<String, Vec<u8>>,
    ) -> Result<(), String> {
        let mut motion = Self::admit(plan, census);
        if motion.wasm && census.refusals.is_empty() {
            use sha2::Digest;
            let wasm = locate_motion_wasm(app, &motion)?;
            inputs.insert("\0motion.wasm".into(), sha2::Sha256::digest(&wasm).to_vec());
            let sections = motion.reorder && exact_core_plan::lists::uses_section_reorder(plan);
            let tiles = motion.reorder && contract::has_mounted_reorder(plan);
            let runtime = include_str!("motion-runtime.js")
                .strip_suffix("import {bindReorder} from './motion-reorder.js';\n")
                .unwrap();
            let order = include_str!("motion-reorder.js")
                .strip_suffix("\nexport {bindReorder};\n")
                .unwrap();
            let runtime = [runtime, order].concat();
            let mut module = crate::control_emission::disabled_guard(
                &runtime,
                !plan.disabled_fieldsets().is_empty(),
            );
            for (choice, selected) in [
                // Inside choices of `tap`, `photo` and `order`.
                ("embedded", census.embed.is_some()),
                // Inside choices of `drag` and `rules`.
                ("kneeRange", motion.knee_range),
                // Inside a choice of `surface`.
                ("drag", !motion.drags.is_empty()),
                // Inside choices of `rules`.
                ("knee", motion.cancel_press),
                ("haptic", motion.swipe_haptic),
                // Inside choices of `surface` and `percent`.
                (
                    "rules",
                    motion.cancel_press || motion.swipe_haptic || motion.knee_range,
                ),
                ("liveKnee", motion.retune && motion.percent_knee),
                ("retune", motion.retune),
                ("surface", motion.surface),
                ("center", motion.centered),
                ("photo", motion.photo_geometry),
                ("sections", sections),
                (
                    "widgets",
                    motion.reorder && crate::list_window::widgets(plan),
                ),
                ("tap", motion.tap_position),
                ("pinch", motion.pinch),
                ("nested", motion.pinch || motion.nested),
                // Inside a choice of `tiles`.
                ("exits", motion.leaves_copies()),
                ("tiles", tiles),
                ("order", motion.reorder),
                ("release", motion.photo_release),
                ("percent", motion.percent_knee),
            ] {
                module = crate::routes::select_template(&module, choice, selected).into();
            }
            let module = crate::control::Inert::for_plan(plan).guard(&module);
            let digest = |bytes: &[u8]| crate::modules::digest([("", bytes)]);
            let engine = format!("motion.{}.wasm", digest(&wasm));
            let mut module = module.replace("URL('motion.wasm'", &format!("URL('{engine}'"));
            if sections {
                let limit = exact_motion::gesture::REORDER_DROP_MAX_PAYLOAD_BYTES;
                module = module.replace("REORDER_DROP_MAX_PAYLOAD_BYTES", &limit.to_string());
            }
            if census.embed.is_some() {
                module = crate::embed_build::of_host_window(&module)?;
            }
            let module = module.into_bytes();
            motion.engine = engine;
            assets.insert(motion.engine.clone(), wasm);
            motion.module = format!("exact-motion.{}.mjs", digest(&module));
            assets.insert(motion.module.clone(), module);
        }
        census.motion = motion;
        Ok(())
    }

    /// The feature of the program engine that this app needs beyond the default module.
    fn module_part(&self) -> Option<&'static str> {
        match (self.pinch, self.tap_position, self.retune) {
            (true, _, true) => Some("pinch,retune"),
            (true, _, false) => Some("pinch"),
            (_, true, true) => Some("tap-position,retune"),
            (_, true, false) => Some("tap-position"),
            (_, _, true) => Some("retune"),
            _ => None,
        }
    }

    pub(crate) fn enabled(&self) -> bool {
        self.wasm || self.pan
    }

    /// Whether the page runs the gesture program, so that its policy must admit Wasm.
    pub(crate) fn links_wasm(&self) -> bool {
        self.wasm
    }
}

/// The number that each value of a style selects, as an expression over the live state. It is an
/// empty text where `number` has none.
fn number(
    plan: &Plan,
    scope: &crate::expr::Scope,
    id: exact_plan::BindingsId,
    number: impl Fn(&str) -> Option<usize>,
) -> Result<String, String> {
    let mut scope = scope.clone();
    scope.string_choices = true;
    scope.optional_style = true;
    let (text, _) = crate::expr::finite(plan, plan.binding(id).expr, &scope, &mut |value| {
        let at = number(value.text()).map_or_else(String::new, |at| at.to_string());
        Ok(format!("'{at}'"))
    })?;
    Ok(text)
}

/// The exits of one dialog or popover, which play in place when it closes.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Closing {
    #[serde(with = "Binding")]
    binding: exact_plan::BindingsId,
    dialog: bool,
    popover: bool,
    named: bool,
    /// The number of the exit that each authored value selects.
    texts: BTreeMap<String, usize>,
    exits: Vec<ClosingExit>,
    names: BTreeSet<String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct ClosingExit {
    /// The exit as authored.
    css: String,
    /// The same exit, holding its last frame until the element is gone.
    held: String,
    seconds: f64,
}

/// Where `closing-exit.js` holds a popover that the browser has hidden.
const HELD: &str = "display:var(--exact-exit-display)!important;position:fixed!important;position-area:none!important;inset:auto!important;left:var(--exact-exit-left)!important;top:var(--exact-exit-top)!important;width:var(--exact-exit-width)!important;height:var(--exact-exit-height)!important;margin:0!important;box-sizing:border-box!important;";

impl Closing {
    fn new(plan: &Plan, site: usize, binding: exact_plan::BindingsId) -> Option<Self> {
        let dialog = crate::projection::styles::dialog(plan, site);
        let popover = crate::projection::props::has_prop(plan, site, PropId::Popover);
        (dialog || popover).then(|| Self {
            binding,
            dialog,
            popover,
            named: crate::projection::props::has_prop(plan, site, PropId::PositionAnchor),
            texts: BTreeMap::new(),
            exits: Vec::new(),
            names: BTreeSet::new(),
        })
    }

    fn add(&mut self, plan: &Plan, text: &str, exit: &Animations) {
        let css = exit.css();
        let at = self.exits.iter().position(|e| e.css == css);
        let at = at.unwrap_or_else(|| {
            let ends = exit.0.iter().map(|a| a.delay + a.duration * a.iterations);
            let seconds = ends.fold(0., f64::max);
            let mut held = exit.clone();
            for a in &mut held.0 {
                a.fill = match a.fill {
                    FillMode::None => FillMode::Forwards,
                    FillMode::Backwards => FillMode::Both,
                    fill => fill,
                };
            }
            self.exits.push(ClosingExit {
                css,
                held: crate::keyframes::shorthand(plan, &held),
                seconds,
            });
            self.exits.len() - 1
        });
        self.texts.insert(text.to_owned(), at);
        self.names.extend(exit.0.iter().map(|a| a.name.clone()));
    }

    fn rules(&self, site: usize) -> String {
        use std::fmt::Write;
        let owner = format!("[data-exact-control-{site}]");
        let mut css = String::from("@media (prefers-reduced-motion:no-preference){");
        if self.dialog {
            write!(
                css,
                "{owner}[data-exact-closing]{{animation:none!important}}"
            )
            .unwrap();
        }
        for (at, exit) in self.exits.iter().enumerate() {
            let ClosingExit { held, seconds, .. } = exit;
            let owner = format!(r#"{owner}[data-exact-exit="{at}"]"#);
            if self.dialog {
                write!(css, "{owner}[data-exact-closing=play]{{animation:{held}!important}}{owner}[data-exact-closing=play]::backdrop{{animation:exact-dim {seconds}s both!important}}").unwrap();
            }
            if self.popover {
                let open = pick(self.dialog, "[open],");
                write!(css, "{owner}[data-exact-closing=play]:not({open}:popover-open){{{HELD}animation:{held}!important;transition:overlay {seconds}s allow-discrete!important}}").unwrap();
            }
        }
        css.push('}');
        css.push_str(pick(self.dialog, "@keyframes exact-dim{to{opacity:0}}"));
        css
    }
}

pub(crate) const WASM_FIX: &str = "Pin a release that includes the web-motion part, or set EXACT_WEB_MOTION_WASM to a compatible prebuilt exact_web_motion.wasm. In a checkout, install the wasm32-unknown-unknown Rust target and rebuild.";

fn read_module(path: &Path, motion: &Motion) -> Result<Vec<u8>, String> {
    let bytes = std::fs::read(path)
        .map_err(|error| format!("Cannot read motion.wasm from {}: {error}", path.display()))?;
    use wasmparser::{types::EntityType, Validator};
    let types = Validator::new()
        .validate_all(&bytes)
        .map_err(|error| format!("Invalid motion.wasm at {}: {error}", path.display()))?;
    let exports = BTreeMap::from_iter(types.as_ref().core_exports().into_iter().flatten());
    for (export, used, part) in [
        ("m_gp_pinch", motion.pinch, "pinches"),
        ("m_gp_retune", motion.retune, "swipe changes"),
        (
            "m_gp_tap_positions",
            motion.pinch || motion.tap_position,
            "tap positions",
        ),
    ] {
        if !used && exports.contains_key(export) {
            let (path, module) = (path.display(), motion.module_part().unwrap_or("default"));
            return Err(format!(
                "{path} includes {part}. Use the {module} motion module for this app."
            ));
        }
    }
    for (name, needed) in [
        ("memory", true),
        ("m_in", true),
        ("m_out", true),
        ("m_lower", true),
        ("m_set_still", true),
        ("m_scratch", true),
        ("m_gp_translate_target", true),
        ("m_gp_register_dsl", true),
        ("m_gp_pointer", true),
        ("m_gp_center", motion.centered),
        ("m_gp_retune", motion.retune),
        ("m_gp_tap_positions", motion.tap_position),
        ("m_gp_pinch", motion.pinch),
        ("m_order_reset", motion.reorder),
        ("m_order_list", motion.reorder),
        ("m_order_row", motion.reorder),
        ("m_order_sample", motion.reorder),
        ("m_order_scroll", motion.reorder),
        ("m_gp_register_photo_drag", motion.photo_geometry),
        ("m_gp_cancel_pointer", motion.photo_geometry),
    ] {
        let found = match exports.get(name) {
            Some(EntityType::Memory(_)) => name == "memory",
            Some(EntityType::Func(_)) => name != "memory",
            _ => false,
        };
        if needed && !found {
            return Err(format!(
                "{} is missing the motion runtime export {name}",
                path.display()
            ));
        }
    }
    Ok(bytes)
}

// Cargo can treat an older checkout as fresh in a shared target. The exports
// alone do not identify the recognizer code linked into a module.
fn motion_build(root: &Path, target: &Path) -> std::io::Result<(PathBuf, Command)> {
    let mut files = BTreeMap::new();
    let mut paths =
        Vec::from(["Cargo.lock", "Cargo.toml", "rust-toolchain.toml"].map(PathBuf::from));
    for package in ["web/motion", "motion", "color", "num"] {
        paths.extend(["src", "Cargo.toml"].map(|p| Path::new(package).join(p)));
    }
    while let Some(path) = paths.pop() {
        let input = root.join(&path);
        let ty = input.symlink_metadata()?.file_type();
        if ty.is_dir() {
            for entry in std::fs::read_dir(input)? {
                paths.push(path.join(entry?.file_name()));
            }
        } else if ty.is_file() {
            files.insert(path.to_string_lossy().into_owned(), std::fs::read(input)?);
        } else {
            return Err(std::io::Error::other("unexpected motion source type"));
        }
    }
    let digest = crate::witness::canonical_artifact_digest(&files);
    let target = target.join("web-motion").join(digest);
    let mut cargo = Command::new("cargo");
    cargo
        .current_dir(root)
        .args(["rustc", "--locked", "--offline", "--release"])
        .args(["--target", "wasm32-unknown-unknown"])
        .args(["-p", "exact-web-motion", "--lib", "--crate-type", "cdylib"])
        // Cargo can store dependency fingerprints separately from final artifacts.
        .env("CARGO_TARGET_DIR", &target)
        .env("CARGO_BUILD_BUILD_DIR", &target);
    Ok((target, cargo))
}

fn locate_motion_wasm(_app: &Path, motion: &Motion) -> Result<Vec<u8>, String> {
    if let Some(path) = std::env::var_os("EXACT_WEB_MOTION_WASM") {
        return read_module(Path::new(&path), motion);
    }
    #[cfg(feature = "packed-toolchain")]
    if let Some(root) = std::env::var_os("EXACT_TOOLCHAIN_ROOT") {
        use exact_toolchain::{component_entry, install_core_parts, manifest, Component, Use};
        let root = Path::new(&root);
        let core = manifest(root).map_err(|error| error.to_string())?;
        let parts = install_core_parts(root, &core, Use::WebMotion, _app)
            .map_err(|error| error.to_string())?;
        let module = match motion.module_part() {
            Some(features) => format!(
                "motion-{}.wasm",
                features.replace("tap-position", "tap").replace(',', "-")
            ),
            None => component_entry(Component::WebMotion, "any").to_owned(),
        };
        let file = parts["web-motion"].directory.join(module);
        return read_module(&file, motion);
    }
    let root = &contract::root::checkout();
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("target"));
    let mut target = std::path::absolute(target)
        .map_err(|error| format!("Cannot locate the motion.wasm target directory: {error}"))?;
    let wasm = "wasm32-unknown-unknown/release/exact_web_motion.wasm";
    if !root.join("web/motion/Cargo.toml").is_file() {
        return read_module(&target.join(wasm), motion);
    }
    if let Some(part) = motion.module_part() {
        target.push(part);
    }
    let (target, mut cargo) =
        motion_build(root, &target).map_err(|e| format!("Cannot read motion sources: {e}"))?;
    if let Some(part) = motion.module_part() {
        cargo.args(["--features", part]);
    }
    let module = target.join(wasm);
    if let Ok(bytes) = read_module(&module, motion) {
        return Ok(bytes);
    }
    let build = cargo
        .output()
        .map_err(|error| format!("Cannot build the required motion.wasm: {error}"))?;
    if !build.status.success() {
        return Err(format!(
            "Cannot build the required motion.wasm: {}",
            String::from_utf8_lossy(&build.stderr).trim()
        ));
    }
    read_module(&module, motion)
}

/// Runtime helper guarding dynamic motion CSS values against declaration/URL/escape injection
/// (`LLP 1191` D2.4, `LLP 1241` D4).
pub(crate) const DYNAMIC_STYLE_HELPER_JS: &str = "function $mcss(p,v,u){if(v==null||v==='')return '';if(typeof v==='number'&&(!Number.isFinite(v)||v<0&&p==='height'))throw Error('Invalid '+p);const s=u&&typeof v==='number'?v+u:String(v);if(s.length>256||/[\\\\;{}<>]|[\\x00-\\x1f\\x7f]|url\\s*\\(|image-set\\s*\\(|@import|expression\\s*\\(|javascript:|data:|\\/\\*/i.test(s))return '';return p+':'+s+';';}";

/// The gesture module and the engine it fetches as it starts.
pub(crate) fn addresses(plan: &Plan) -> Option<(String, String)> {
    let motion = &plan.facts.motion;
    let root = crate::embed_build::root(plan);
    let address = |file| format!("{root}{file}");
    motion
        .wasm
        .then(|| (address(&motion.module), address(&motion.engine)))
}

/// Load the program engine only for documents that run a gesture program.
pub(crate) fn runtime(plan: &Plan) -> String {
    if !plan.facts.motion.wasm {
        return String::new();
    }
    if plan.facts.motion.photo_geometry {
        plan.facts
            .part_rules
            .borrow_mut()
            .insert(":where([data-transformdragfor]){touch-action:none}".into());
    }
    if !plan.facts.motion.drags.is_empty() {
        plan.facts
            .part_rules
            .borrow_mut()
            .insert(drags::RESET.into());
    }
    let own = pick(
        plan.facts.motion.reorder && plan.facts.route_options.embedded,
        ",{own:__own}",
    );
    // Keep the session script off the import stack, as for the module host.
    format!("let $motion,$motionClosed=false;function retireMotion(){{$motionClosed=true;$motion?.close();$motion=null;r.removeEventListener('exact-retire',retireMotion);removeEventListener('pagehide',motionHide);}}function motionHide(e){{if(!e.persisted)retireMotion();}}\
    r.addEventListener('exact-retire',retireMotion);addEventListener('pagehide',motionHide);\
    Promise.resolve().then(()=>import('{}{}')).then(m=>m.mountMotion(r{own})).then(h=>{{if($motionClosed||hidden||!r.isConnected)h.close();else $motion=h;}}).catch(e=>{{if(!$motionClosed)console.error('Exact motion startup failed',e);}});", crate::embed_build::root(plan), plan.facts.motion.module)
}

pub(crate) fn dynamic_style(
    plan: &Plan,
    id: exact_plan::BindingsId,
    b: &exact_plan::BindingsRow,
    scope: &crate::expr::Scope,
    shaped: bool,
    census: &mut crate::census::Census,
    site: &str,
) -> Result<Option<String>, String> {
    let (prop, unit) = match StyleId::from_bit(b.id.into()) {
        Some(StyleId::Translate) => ("translate", ""),
        Some(StyleId::TranslatePercent | StyleId::TranslateZ) => {
            return Ok(Some("''".into()));
        }
        Some(StyleId::Rotate) => ("rotate", "deg"),
        Some(StyleId::Scale) => ("scale", ""),
        Some(StyleId::Opacity) => ("opacity", ""),
        Some(StyleId::Height) => ("height", "px"),
        _ => return Ok(None),
    };
    plan.facts.live_rows.borrow_mut().motion = true;
    let value = census.expression(plan, b.expr, scope, site);
    let expr = if unit.is_empty() {
        format!("$mcss('{prop}',{value})")
    } else {
        format!("$mcss('{prop}',{value},'{unit}')")
    };
    let expr = if shaped {
        expr
    } else {
        crate::bindings::value(plan, b.expr, scope, id, expr, census)?
    };
    Ok(Some(expr))
}

#[cfg(test)]
#[path = "motion_unit_tests.rs"]
mod tests;
