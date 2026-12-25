//! Pay-for-use composable gesture, `motion.wasm`, and drag-to-reorder admission (`LLP 1241` D4, `LLP 1215.001`–`1215.004`).
use crate::plan::Plan;
use crate::{control_emission::pick, projection::Page};
use exact_kernel_style::{PropId, StyleId};
use exact_motion::animation::{Animations, FillMode};
use exact_plan::EventKind;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    process::Command,
};

pub(crate) fn check(
    raw: &exact_plan::Plan,
    map: &contract::SourceMap,
    app: &Path,
    census: &mut crate::census::Census,
) -> Vec<exact_diag::Diagnostic> {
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
    // Check choices on a separate plan so probing them selects no page helpers.
    let plan = &Plan::new(raw);
    let frames = exact_plan_kernel_helpers::bridge::keyframes(plan);

    for (site, node) in plan.nodes.iter().enumerate() {
        for (style, name) in [
            (StyleId::ExitAnimation, exit),
            (StyleId::LayoutTransition, layout),
        ] {
            let Some(id) = crate::mode::style_binding(plan, &node, style) else {
                continue;
            };
            let b = plan.binding(id);
            let mut scope = crate::expr::Scope::at_arm(plan, node.arm);
            scope.string_choices = true;
            scope.optional_style = true;
            scope.validate_only = true;
            let mut choices = BTreeMap::new();
            let mut closing = Closing::new(plan, site, id);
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
                        closing.add(value.text(), exit);
                    }
                }
                Ok(String::new())
            });
            if let Err(why) = result {
                census.refuse(format!("binding:{}", id.0), why);
                continue;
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
                    Ok((fields, scroll)) => {
                        census.motion.exit_scroll |= scroll;
                        census.motion.exit_embed = census.embed.is_some();
                        census.motion.exit_fields |= fields;
                        census.motion.exits.insert(site, (id, choices));
                    }
                    // The exit still plays when the dialog or popover closes in place.
                    Err(_) if closes => {}
                    Err(why) => {
                        let mut note = warn(format!(
                            "The web removes this element immediately. {exit} {why}"
                        ));
                        note.range = crate::provenance::binding(map, site, &b, app).map(|(_, r)| r);
                        if note.range.is_none() || !warnings.iter().any(|w| w.range == note.range) {
                            warnings.push(note);
                        }
                    }
                }
            }
        }
    }
    if layouts > 0 {
        let noun = if layouts == 1 {
            "declaration"
        } else {
            "declarations"
        };
        warnings.push(warn(format!(
            "Web layout changes are immediate. The source has {layouts} {layout} {noun}."
        )));
    }
    warnings
}

#[derive(Clone, Default)]
pub(crate) struct Motion {
    pan: bool,
    /// The dialogs and popovers whose exit plays as they close.
    closing: BTreeMap<usize, Closing>,
    exits: BTreeMap<usize, (exact_plan::BindingsId, BTreeMap<String, String>)>,
    exit_fields: bool,
    exit_scroll: bool,
    exit_embed: bool,
    wasm: bool,
    /// The published module that loads the program engine.
    module: String,
    /// An element that a finger can drag, other than a row being reordered.
    surface: bool,
    reorder: bool,
    tap_position: bool,
    photo_geometry: bool,
    photo_release: bool,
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
        let mut scope = scope.clone();
        scope.string_choices = true;
        scope.optional_style = true;
        let expr = plan.binding(closing.binding).expr;
        let (exit, _) = crate::expr::finite(plan, expr, &scope, &mut |value| {
            let exit = closing.texts.get(value.text());
            Ok(format!(
                "'{}'",
                exit.map_or_else(String::new, usize::to_string)
            ))
        })?;
        Ok(Some(exit))
    }

    /// Whether the exit in `expr` plays in place and state can change it.
    pub(crate) fn closing_choice(&self, plan: &Plan, expr: exact_plan::Code) -> bool {
        let mut exits = self.closing.values();
        exits.any(|c| plan.binding(c.binding).expr == expr)
            && crate::active::reads_state(plan, expr)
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

    /// The script that plays the exits of the dialogs and popovers under `root`.
    pub(crate) fn closing_script(&self, root: &str) -> Option<String> {
        if self.closing.is_empty() {
            return None;
        }
        let mut script = include_str!("closing-exit.js").to_owned();
        for (choice, selected) in [
            ("dialog", self.closes_dialogs()),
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
        let Some((id, choices)) = self.exits.get(&site) else {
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

    pub(crate) fn wire_exits(&self, plan: &Plan, dom: &mut String) -> Result<(), String> {
        use crate::events::Template;
        // A transactional session can load a sibling's template after opening.
        let sibling = plan.facts.tx_split && !self.exits.is_empty();
        if !sibling && !plan.facts.live_rows.borrow().exits {
            return Ok(());
        }
        let modes = crate::mode::retained(plan)
            || matches!(plan.facts.ink_boundaries.get(), Some(Ok(ink)) if ink.iter().any(|i| i.reads));
        let mut script = include_str!("exit.js").to_owned();
        for (key, selected) in [
            ("fields", self.exit_fields),
            ("windows", crate::list_window::enabled(plan)),
            ("groups", crate::viewport_list::enabled(plan)),
            ("scroll", self.exit_scroll),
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
        use exact_core_plan::{presentation::has_gesture, BindingKey};
        use EventKind as E;

        let mut motion = Self::default();
        for node in plan.nodes.iter().filter(|n| regions::emitted_node(plan, n)) {
            let gesture = has_gesture(plan, &node);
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
        motion.surface |= motion.photo_geometry || motion.photo_release;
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
            let mut module = crate::control_emission::disabled_guard(
                include_str!("motion-runtime.js"),
                !plan.disabled_fieldsets().is_empty(),
            );
            for (choice, selected) in [
                ("surface", motion.surface),
                ("photo", motion.photo_geometry),
                ("sections", sections),
                ("tap", motion.tap_position),
                ("tiles", tiles),
                ("order", motion.reorder),
                ("release", motion.photo_release),
            ] {
                module = crate::routes::select_template(&module, choice, selected).into();
            }
            let digest = |bytes: &[u8]| crate::modules::digest([("", bytes)]);
            let engine = format!("motion.{}.wasm", digest(&wasm));
            let mut module = module.replace("URL('motion.wasm'", &format!("URL('{engine}'"));
            if sections {
                let limit = exact_motion::gesture::REORDER_DROP_MAX_PAYLOAD_BYTES;
                module = module.replace("REORDER_DROP_MAX_PAYLOAD_BYTES", &limit.to_string());
            }
            let module = module.into_bytes();
            assets.insert(engine, wasm);
            motion.module = format!("exact-motion.{}.mjs", digest(&module));
            assets.insert(motion.module.clone(), module);
        }
        census.motion = motion;
        Ok(())
    }

    pub(crate) fn enabled(&self) -> bool {
        self.wasm || self.pan
    }
}

/// The exits of one dialog or popover, which play in place when it closes.
#[derive(Clone)]
struct Closing {
    binding: exact_plan::BindingsId,
    dialog: bool,
    popover: bool,
    /// The number of the exit that each authored value selects.
    texts: BTreeMap<String, usize>,
    exits: Vec<ClosingExit>,
    names: BTreeSet<String>,
}

#[derive(Clone)]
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
            texts: BTreeMap::new(),
            exits: Vec::new(),
            names: BTreeSet::new(),
        })
    }

    fn add(&mut self, text: &str, exit: &Animations) {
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
                held: held.css(),
                seconds,
            });
            self.exits.len() - 1
        });
        self.texts.insert(text.to_owned(), at);
        self.names.extend(exit.0.iter().map(|a| a.name.clone()));
    }

    fn rules(&self, site: usize) -> String {
        use std::fmt::Write;
        let owner = format!(r#"[data-exact-control="{site}"]"#);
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
    if !motion.tap_position && exports.contains_key("m_gp_tap_positions") {
        return Err(format!(
            "{} includes tap positions. Use the default motion module for this app.",
            path.display()
        ));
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
        ("m_gp_tap_positions", motion.tap_position),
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
        let module = if motion.tap_position {
            "motion-tap.wasm"
        } else {
            component_entry(Component::WebMotion, "any")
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
    if motion.tap_position {
        target.push("tap-position");
    }
    let (target, mut cargo) =
        motion_build(root, &target).map_err(|e| format!("Cannot read motion sources: {e}"))?;
    if motion.tap_position {
        cargo.args(["--features", "tap-position"]);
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
pub(crate) const DYNAMIC_STYLE_HELPER_JS: &str = "function $mcss(p,v,u){if(v==null||v==='')return '';const s=u&&typeof v==='number'?v+u:String(v);if(s.length>256||/[\\\\;{}<>]|[\\x00-\\x1f\\x7f]|url\\s*\\(|image-set\\s*\\(|@import|expression\\s*\\(|javascript:|data:|\\/\\*/i.test(s))return '';return p+':'+s+';';}";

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
    format!("let $motion,$motionClosed=false;function retireMotion(){{$motionClosed=true;$motion?.close();$motion=null;r.removeEventListener('exact-retire',retireMotion);removeEventListener('pagehide',motionHide);}}function motionHide(e){{if(!e.persisted)retireMotion();}}\
    r.addEventListener('exact-retire',retireMotion);addEventListener('pagehide',motionHide);\
    (()=>import('/{}'))().then(m=>m.mountMotion(r)).then(h=>{{if($motionClosed||hidden||!r.isConnected)h.close();else $motion=h;}}).catch(e=>{{if(!$motionClosed)console.error('Exact motion startup failed',e);}});", plan.facts.motion.module)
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
mod tests {
    use super::*;

    #[test]
    fn a_recognizer_edit_gets_a_new_wasm_target() -> std::io::Result<()> {
        use std::{ffi::OsStr, fs};

        let dir = tempfile::tempdir()?;
        let root = dir.path();
        for package in ["web/motion", "motion", "color", "num"] {
            fs::create_dir_all(root.join(package).join("src"))?;
            fs::write(root.join(package).join("Cargo.toml"), "")?;
        }
        for file in ["Cargo.toml", "Cargo.lock", "rust-toolchain.toml"] {
            fs::write(root.join(file), "")?;
        }
        fs::create_dir(root.join("motion/src/gesture"))?;
        let file = root.join("motion/src/gesture/runtime.rs");
        fs::write(&file, "old")?;
        let (first, _) = motion_build(root, root)?;
        fs::write(&file, "new")?;
        let (second, cargo) = motion_build(root, root)?;
        assert_ne!(second, first);
        let env: BTreeMap<_, _> = cargo.get_envs().collect();
        for key in ["CARGO_TARGET_DIR", "CARGO_BUILD_BUILD_DIR"] {
            assert_eq!(env[OsStr::new(key)], Some(second.as_os_str()), "{key}");
        }
        fs::write(file, "old")?;
        assert_eq!(motion_build(root, root)?.0, first);
        fs::write(root.join("rust-toolchain.toml"), "new pin")?;
        assert_ne!(motion_build(root, root)?.0, first);
        Ok(())
    }

    fn publish(name: &str, motion: bool) -> String {
        let temp = tempfile::tempdir().unwrap();
        let output = temp.path().join(name);
        let result = crate::build_unmeasured(&crate::Build {
            app: Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../apps")
                .join(name),
            out: output.clone(),
            development: false,
            fragment: None,
        });
        let verdict = result.verdict;
        assert_eq!(verdict, exact_op::Verdict::Pass, "{:?}", result.findings);
        let html = std::fs::read_to_string(output.join("index.html")).unwrap();
        let engine = crate::tests::addressed(&output, "motion.*.wasm");
        let module = crate::tests::addressed(&output, "exact-motion.*.mjs");
        assert_eq!(engine.is_some(), motion);
        assert_eq!(module.is_some(), motion);
        if let (Some(engine), Some(module)) = (engine, module) {
            let name = |path: &Path| path.file_name().unwrap().to_str().unwrap().to_owned();
            assert!(
                html.contains(&format!("import('/{}')", name(&module))),
                "{html}"
            );
            let source = std::fs::read_to_string(&module).unwrap();
            assert!(source.contains(&format!("URL('{}'", name(&engine))));
        }
        html
    }

    #[test]
    fn hello_emits_zero_motion_assets_or_script() {
        assert!(!publish("hello", false).contains("exact-motion."));
    }

    #[test]
    fn apple_gestures_builds_on_static_web_with_motion_runtime() {
        let html = publish("apple-gestures", true);
        for gesture in [
            "swipe(both, knee=64, commit=110, resistance=0.2)",
            "detents(translate, -220, -110, 0, resistance=0.2, scroll=handoff)",
        ] {
            assert!(html.contains(gesture), "{html}");
        }
        assert!(
            html.contains("data-reorderfor") || html.contains("single-list"),
            "{html}"
        );
    }
}
