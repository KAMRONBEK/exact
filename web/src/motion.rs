//! Pay-for-use composable gesture, `motion.wasm`, and drag-to-reorder admission (`LLP 1241` D4, `LLP 1215.001`–`1215.004`).
//! Only pages with a two-factor scale exit need the exit presenter.
use crate::plan::Plan;
use exact_kernel_style::{PropId, StyleId};
use exact_plan::EventKind;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::Command,
};

pub(crate) fn check(
    raw: &exact_plan::Plan,
    map: &contract::SourceMap,
    census: &mut crate::census::Census,
) -> Option<exact_diag::Diagnostic> {
    let (exit, exits) = map.style_declaration_count(StyleId::ExitAnimation)?;
    let (layout, layouts) = map.style_declaration_count(StyleId::LayoutTransition)?;
    if exits + layouts == 0 {
        return None;
    }
    // Check choices on a separate plan so probing them selects no page helpers.
    let plan = &Plan::new(raw);
    let frames = exact_plan_kernel_helpers::bridge::keyframes(plan);
    let mut ignored_exit = false;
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
            let result = crate::expr::finite(plan, b.expr, &scope, &mut |value| {
                if matches!(value, exact_plan::Value::Option(None)) {
                    return Ok(String::new());
                }
                let (mut style, _) = crate::mode::read(plan, &b, value, 0)
                    .map_err(|_| format!("Invalid {name} value {:?}", value.text()))?;
                if let Some(why) = frames.resolve(&mut style.rare.exit_animation).first() {
                    return Err(format!("{name} names missing keyframes. {why}"));
                }
                if name == exit {
                    let list = &style.rare.exit_animation;
                    if list.0.iter().any(|a| a.keyframes.has_scale_pair()) {
                        if census.embed.is_some() {
                            return Err("A two-factor `scale` exit needs a standalone page. Omit `--embed` or use `animation` on a mounted box.".into());
                        }
                        if crate::plan::literal_string(plan, b.expr).is_none() {
                            return Err("For a two-factor `scale` exit, use one literal `-exact-exit-animation` on the box.".into());
                        }
                        census.motion.exit_fields |=
                            crate::keyframes::check_exit(plan, site, list)?;
                        census.motion.exits.insert(site, list.css());
                        census
                            .motion
                            .exit_names
                            .extend(list.0.iter().map(|a| a.name.clone()));
                    } else {
                        ignored_exit = true;
                    }
                }
                Ok(String::new())
            });
            if let Err(why) = result {
                census.refuse(format!("binding:{}", id.0), why);
            }
        }
    }
    if !ignored_exit && layouts == 0 && !census.motion.exits.is_empty() {
        return None;
    }
    let effect = if census.motion.exits.is_empty() {
        "These declarations do not play on the web yet. Nodes disappear at once and layout changes are immediate."
    } else {
        "Only two-factor scale exits play on the web. Other removals and layout changes are immediate."
    };
    let mut note = exact_diag::Diagnostic::new(
        crate::diagnostic::MOTION_IGNORED,
        format!(
            "The app’s source has {exits} {exit} and {layouts} {layout} declarations. {effect}"
        ),
    );
    note.doc = "web/ELEMENTS-AND-STYLES.md".into();
    Some(note)
}

#[derive(Clone, Default)]
pub(crate) struct Motion {
    pan: bool,
    pub(crate) exits: BTreeMap<usize, String>,
    exit_fields: bool,
    pub(crate) exit_names: std::collections::BTreeSet<String>,
    wasm: bool,
    /// The published module that loads the program engine.
    module: String,
    reorder: bool,
    tap_position: bool,
    photo_geometry: bool,
    photo_release: bool,
}

impl Motion {
    pub(crate) fn exit_script(&self, modes: bool) -> String {
        let script =
            crate::routes::select_template(include_str!("exit.js"), "fields", self.exit_fields);
        crate::events::compact_script(&crate::routes::select_template(&script, "modes", modes))
    }

    fn admit(plan: &Plan, census: &mut crate::census::Census) -> Self {
        use crate::{diagnostic, plan::bindings, regions};
        use exact_core_plan::{presentation::has_gesture, BindingKey};
        use EventKind as E;

        let mut motion = Self::default();
        for node in plan.nodes.iter().filter(|n| regions::emitted_node(plan, n)) {
            let gesture = has_gesture(plan, &node);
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
        motion.wasm |= motion.reorder || motion.photo_geometry || motion.photo_release;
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
        plan.facts.motion = motion.clone();
        census.motion = motion;
        Ok(())
    }

    pub(crate) fn enabled(&self) -> bool {
        self.wasm || self.pan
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
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("web crate has a workspace");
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
