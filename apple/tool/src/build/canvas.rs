use super::*;
use crate::tool_command;
use exact_engine_carrier::{Generated, Inputs};
use std::process::Command;

#[cfg_attr(test, derive(Default))]
pub(super) struct CanvasProduct {
    pub archive: PathBuf,
    pub rust_flags: String,
    pub rust_features: String,
    pub drawers: Vec<String>,
    pub fixture: bool,
    pub configuration: Configuration,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Configuration {
    pub(super) images: bool,
    pub(super) clock: bool,
    pub(super) localized: bool,
    pub(super) wall_clock: bool,
    pub(super) page: bool,
    pub(super) frame_counts: bool,
    pub(super) activities: bool,
    pub(super) widget_values: bool,
    /// Draws the page with Exact's own renderer.
    pub(super) uniform: bool,
    pub(super) system_spacing: bool,
    pub(super) markdown: bool,
    pub(super) delivery_check: bool,
    pub(super) update_refusals: bool,
    pub(super) update_script: bool,
    pub(super) app_code: bool,
    pub(super) app_direct: bool,
    pub(super) app_http: bool,
    pub(super) app_upload: bool,
    pub(super) app_download: bool,
    pub(super) app_secrets: bool,
    pub(super) button_subtitles: bool,
    pub(super) button_hints: bool,
    pub(super) pointer_titles: bool,
    pub(super) access_options: bool,
    pub(super) list_rotors: bool,
    pub(super) combobox: bool,
    pub(super) glass_unions: bool,
    pub(super) window_rotors: bool,
    pub(super) route_motion: bool,
    pub(super) accessibility_actions: bool,
    pub(super) access_focus: bool,
    pub(super) focus_pairs: bool,
    pub(super) control_events: bool,
    pub(super) access_disabled: bool,
    pub(super) choice_keys: bool,
    pub(super) press_detail: bool,
    pub(super) layout_pan: bool,
    pub(super) pinch: bool,
    pub(super) apple_backdrop: bool,
    pub(super) backdrop_colour: bool,
    pub(super) platform_paint: bool,
    pub(super) modal_panels: bool,
    pub(super) popover_side: bool,
    pub(super) popover_anchor: bool,
    pub(super) popover_rect: bool,
    pub(super) box_transforms: bool,
    pub(super) list_transitions: bool,
    pub(super) background_layers: bool,
    pub(super) text_language: bool,
    pub(super) box_edges: bool,
    pub(super) scroll_clip: bool,
    pub(super) hover_look: bool,
    pub(super) hover_pointer: bool,
    pub(super) pointer_events: bool,
    pub(super) pointer_samples: bool,
    pub(super) touch_facts: bool,
    pub(super) context_events: bool,
    pub(super) focus_look: bool,
    pub(super) scroll_zoom: bool,
    pub(super) image_fade: bool,
    pub(super) inset_clip: bool,
    pub(super) text_size_limit: bool,
    pub(super) text_line_ink: bool,
    pub(super) keyboard_context: bool,
    pub(super) field_events: bool,
    pub(super) secure_field: bool,
    pub(super) field_change: bool,
    pub(super) field_submit: bool,
    pub(super) field_keys: bool,
    pub(super) key_canvas: bool,
    pub(super) canvas_keyboard: bool,
    pub(super) hover: bool,
    pub(super) accessibility_hidden: bool,
    pub(super) status_announcements: bool,
    pub(super) authored_inert: bool,
    pub(super) prompt_fields: bool,
    /// The app's data crate answers its resources too.
    pub(super) live_queries: bool,
}

impl Configuration {
    pub(super) fn emit_clock(&self, header: &mut String, swift: &mut String) {
        if self.clock {
            *header += "bool exact_canvas_deadline(void *, double, double *, double *, ExactArmedDeadline **);\n";
            *header +=
                "bool exact_canvas_wake(void *, const ExactArmedDeadline *, double, bool *);\n";
            *header += "bool exact_canvas_present_frames(void *, double);\n";
            *swift += "let exact_session_deadline = exact_canvas_deadline\nlet exact_session_wake = exact_canvas_wake\n\
                       let exact_session_present_frames = exact_canvas_present_frames\n";
        }
    }

    pub(super) fn swift_input_flags(&self) -> impl Iterator<Item = String> {
        swift_defines([
            (self.field_events, "CANVAS_FIELD_EVENTS"),
            (self.clock, "CAPTURED_CLOCK"),
        ])
    }

    pub(super) fn resident_swift_defines(&self, kind: ResidentKind) -> Vec<String> {
        let mut args: Vec<String> = prebuilt::Recipe::new(kind).swift_defines().collect();
        args.extend(swift_defines([
            (true, "FIELD_POLICY"),
            (true, "FIELD_INPUT"),
            (self.accessibility_hidden, "ACCESSIBILITY_HIDDEN"),
            (self.status_announcements, "STATUS_ANNOUNCEMENTS"),
            (self.authored_inert, "AUTHORED_INERT"),
            (self.prompt_fields, "PROMPT_FIELDS"),
            (self.field_keys, "FIELD_KEYS"),
            (self.hover, "HOVER"),
            (self.images, "IMAGES"),
            (self.images, "IMAGE_CONTROL_HIT"),
        ]));
        args
    }

    fn for_plan(plan: &exact_plan::Plan, resident: bool) -> Self {
        use exact_plan::EventKind::{Blur, Change, Focus, Hover};
        let field_handles = |event| crate::selection::field_handles(plan, event);
        let field_change = field_handles(Change);
        let field_submit = crate::selection::field_submit(plan);
        let field_keys = crate::selection::window_keys(plan);
        let hover_look = resident || exact_core_plan::hover_looks(plan);
        let hover = hover_look || crate::selection::listens(plan, Hover);
        let image_load = super::images::plan_uses_image_load(plan);
        let press_detail = resident || plan.needs_press_detail();
        let box_transforms = resident || exact_core_link::plan_uses_box_lists(plan);
        let access_focus = crate::selection::accessibility_focus(plan);
        let control_events = resident || crate::selection::control_events(plan);
        let pointer_events = resident || exact_core_plan::pointer_events(plan);
        let context_events = resident || crate::selection::context_events(plan);
        let field_events = press_detail
            || pointer_events
            || context_events
            || access_focus
            || control_events
            || field_change
            || field_submit
            || field_keys
            || crate::selection::separator_keys(plan)
            || hover
            || image_load
            || crate::selection::field_selection(plan)
            || crate::selection::inline_cancel(plan)
            || crate::selection::marked_input(plan)
            || crate::selection::composition(plan)
            || field_handles(Blur)
            || field_handles(Focus);
        Self {
            images: crate::selection::native(plan, "Image"),
            choice_keys: resident || crate::selection::choice_keys(plan),
            press_detail,
            pinch: resident || exact_core_plan::pinches(plan),
            layout_pan: resident || exact_core_plan::presentation::conditional_pan(plan),
            apple_backdrop: scene_headers::holds_backdrops(plan, resident),
            backdrop_colour: resident || exact_core_plan::backdrops::names_colour(plan, "ios"),
            platform_paint: resident || exact_core_plan::uses_platform_paint(plan, "ios"),
            modal_panels: resident || crate::selection::modal_panels(plan),
            popover_side: resident || crate::selection::popover_side(plan),
            popover_anchor: resident || crate::selection::popover_anchor(plan),
            popover_rect: resident || crate::selection::popover_rect(plan),
            box_transforms,
            list_transitions: resident
                || (box_transforms && exact_core_plan::presentation::uses_list_transition(plan)),
            background_layers: resident || crate::selection::background_layers(plan),
            text_language: resident || exact_core_plan::text_language(plan),
            box_edges: resident || crate::selection::box_edges(plan),
            scroll_clip: resident || exact_core_plan::scroll_clip_margin(plan),
            hover_look,
            hover_pointer: resident || hover_look::pointer(plan),
            pointer_events,
            pointer_samples: resident || plan.names_samples(),
            touch_facts: resident || plan.reads_touch_facts(),
            context_events,
            focus_look: resident || crate::selection::focus_look(plan),
            scroll_zoom: resident || exact_core_plan::max_zoom(plan),
            image_fade: resident || exact_core_plan::image_fade(plan),
            inset_clip: resident || exact_core_plan::inset::inset_clip(plan),
            text_size_limit: resident || exact_core_plan::text_size_limit(plan),
            text_line_ink: resident || exact_core_plan::decoration_ink(plan),
            keyboard_context: resident || crate::selection::keyboard_context(plan),
            field_events,
            secure_field: crate::selection::secure_field_text(plan),
            field_change,
            field_submit,
            field_keys,
            key_canvas: crate::selection::key_canvas(plan),
            canvas_keyboard: crate::selection::canvas_keyboard(plan),
            hover,
            accessibility_hidden: crate::selection::accessibility_hidden(plan),
            status_announcements: crate::selection::status_announcements(plan),
            authored_inert: prebuilt::authored_inert(plan),
            prompt_fields: crate::selection::prompt_fields(plan),
            clock: crate::selection::clock(plan),
            localized: exact_origin_state::time::reads_region(plan),
            wall_clock: crate::selection::reads_wall_clock(plan),
            page: resident || exact_core_plan::host_facts::reads_window_visibility(plan),
            frame_counts: exact_core_plan::host_facts::reads_frames(plan),
            widget_values: false,
            uniform: false,
            activities: !resident && exact_core_plan::uses_activities(plan),
            system_spacing: exact_core_plan::needs_system_spacing(plan),
            markdown: crate::selection::markdown_labels(plan),
            delivery_check: false,
            update_refusals: exact_core_plan::host_facts::reads_delivery_refusal(plan),
            update_script: false,
            app_code: false,
            app_direct: false,
            app_http: false,
            app_upload: false,
            app_download: false,
            app_secrets: false,
            live_queries: false,
            button_subtitles: resident || exact_core_plan::button_subtitles(plan),
            button_hints: crate::selection::control_hints(plan),
            pointer_titles: crate::selection::pointer_titles(plan),
            access_options: exact_core_plan::access_options(plan),
            list_rotors: exact_core_plan::list_rotors(plan),
            combobox: crate::selection::combobox(plan),
            glass_unions: exact_core_plan::glass_unions(plan),
            window_rotors: exact_core_plan::window_rotors(plan),
            route_motion: exact_core_plan::page_motion::has_page_motion(plan),
            accessibility_actions: exact_core_plan::accessibility_actions(plan),
            access_focus,
            focus_pairs: plan.reads_focus_pairs(),
            control_events,
            access_disabled: crate::selection::access_disabled(plan),
        }
    }

    pub(super) fn for_host(plan: &exact_plan::Plan, host: Host) -> Self {
        let mut config = Self::for_plan(plan, matches!(host, Host::Resident(_)));
        config.activities &= matches!(
            host,
            Host::Standalone {
                declares_activities: true,
                ..
            }
        );
        config
    }

    pub(super) fn rust_flags(mut self, host: Host, development: bool) -> String {
        if let Host::Standalone {
            app_code,
            app_direct,
            app_http,
            app_upload,
            app_download,
            app_secrets,
            ..
        } = host
        {
            (self.app_code, self.app_direct) = (app_code, app_direct);
            (self.app_http, self.app_upload) = (app_http, app_upload);
            (self.app_download, self.app_secrets) = (app_download, app_secrets);
        }
        if matches!(host, Host::Resident(_)) {
            self.markdown = true;
            self.button_hints = true;
            self.pointer_titles = true;
            self.access_options = true;
            self.list_rotors = true;
            self.combobox = true;
            self.glass_unions = true;
            self.window_rotors = true;
            self.route_motion = true;
            self.accessibility_actions = true;
            self.access_focus = true;
            self.focus_pairs = true;
            self.access_disabled = true;
            self.system_spacing = true;
        }
        let mut recipe = prebuilt::Recipe::new(host.kind());
        recipe.uniform = self.uniform;
        recipe.rust_flags(development, Some(self))
    }
}

#[derive(Clone, Copy)]
pub(super) enum Host {
    Standalone {
        declares_activities: bool,
        ibex_carrier: bool,
        app_code: bool,
        app_direct: bool,
        app_http: bool,
        app_upload: bool,
        app_download: bool,
        app_secrets: bool,
    },
    Resident(ResidentKind),
}

impl Host {
    fn kind(self) -> ResidentKind {
        match self {
            Self::Standalone { .. } => ResidentKind::Canvas,
            Self::Resident(kind) => kind,
        }
    }
}

pub(super) fn prepare(
    app: &Path,
    out: &Path,
    options: Options,
    selected: crate::selection::CanvasSelection,
    (widget_values, uniform): (bool, bool),
    host: Host,
    plan: &exact_plan::Plan,
    queries: Option<&queries::Selection>,
) -> Result<CanvasProduct> {
    let Options {
        simulator,
        development,
        ..
    } = options;
    let mut configuration = Configuration::for_host(plan, host);
    (configuration.widget_values, configuration.uniform) = (widget_values, uniform);
    configuration.live_queries = queries.is_some();
    if let Host::Standalone { ibex_carrier, .. } = host {
        configuration.delivery_check = contract::delivery_file(app).is_file();
        configuration.update_script = ibex_carrier && configuration.delivery_check;
    }
    let shim = Shim::write(app, out, host, selected.has_undrawn, queries)?;
    let target = catalogue::target(simulator);
    let flags = configuration.rust_flags(host, development);
    // The hourly guard owns one compiler directory per row. Outside the tier,
    // keep the worktree's Cargo cache for repeated local Canvas builds.
    let target_dir = std::env::var_os("EXACT_HOURLY_PRIVATE_TARGET")
        .map(|target| PathBuf::from(target).join("rust-canvas-product"))
        .or_else(|| {
            std::env::var_os("EXACT_HOURLY_PRODUCTS")
                .map(|products| PathBuf::from(products).with_file_name("rust-canvas-product"))
        })
        .unwrap_or_else(|| product_directory("rust-canvas-product"));
    let target_dir = std::path::absolute(target_dir)?;
    fs::create_dir_all(&target_dir)?;
    let build_lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(target_dir.join("archive.lock"))?;
    // Cargo releases its target lock before the caller can copy the named archive.
    build_lock
        .lock()
        .map_err(|error| format!("lock the Canvas archive: {error}"))?;
    let mut args = cargo_args(
        &["build", "--message-format=json-render-diagnostics"],
        target,
        &target_dir,
        &shim.manifest,
        &flags,
    )?;
    if uniform {
        args.extend(strings(&["--features", origin_product::UNIFORM]));
    }
    push_own_std(&mut args, target, development);
    push_quick(&mut args, development && simulator);
    let cargo = shim.cargo(&target_dir, &mut args)?;
    let output = catalogue::run_recipe_command(&shim.data, cargo, "cargo", &args)?;
    let archive = out.join("libexact_canvas_product.a");
    fs::copy(product_archive(&output, &shim.manifest)?, &archive)
        .map_err(|e| format!("stage the Canvas product archive: {e}"))?;
    Ok(CanvasProduct {
        archive,
        rust_flags: flags,
        rust_features: shim.features.join(" "),
        drawers: selected.drawers,
        configuration,
        fixture: contract::Manifest::read(app)?.id == "org.exact.resident-canvas",
    })
}

/// A generated package that links an app's data crate into an Apple product.
pub(super) struct Shim {
    pub(super) manifest: PathBuf,
    pub(super) features: &'static [&'static str],
    pub(super) data: PathBuf,
    pub(super) inputs: Inputs,
}

impl Shim {
    /// The one crate that registers what `data/` exports: its drawer and, with `queries`, its
    /// data source. Each runs on its own worker of the session.
    fn write(
        app: &Path,
        out: &Path,
        host: Host,
        has_undrawn: bool,
        queries: Option<&queries::Selection>,
    ) -> Result<Self> {
        let (data, package, source) = queries::drawing_module(app, queries)?;
        let shim = out.join("canvas-link");
        fs::create_dir_all(&shim)?;
        let session_features: &[_] = match host {
            Host::Standalone {
                ibex_carrier: true, ..
            } => &["canvas-draw", "ibex-carrier"],
            _ => &["canvas-draw"],
        };
        let features: &[_] = if host.kind().calls() {
            &["canvas-draw", "app-calls"]
        } else {
            &["canvas-draw"]
        };
        // Only the resident listener inspects Contract sources. A standalone app needs
        // the input and clock exports without the listener's compiler dependency.
        let support = match host {
            Host::Resident(_) => ("exact-apple-development", "apple/development", features),
            Host::Standalone { .. } => ("exact-apple-inputs", "apple/inputs", &[][..]),
        };
        let mut crates = vec![
            ("exact-apple-session", "apple", session_features),
            support,
            ("exact-engine-api", "engine/api", &[]),
        ];
        crates.extend(queries::hosts(queries));
        let generated = Generated {
            head: "[package]\nname = \"exact-canvas-product\"\nversion = \"0.0.0\"\nedition = \"2021\"\n\
                   [lib]\npath = \"link.rs\"\ncrate-type = [\"staticlib\"]\n",
            crates: &crates,
        };
        let inputs = Inputs::checkout(&data, &package, &root(), &generated)?;
        fs::write(shim.join("Cargo.toml"), inputs.manifest())?;
        fs::write(
            shim.join("link.rs"),
            format!(
                r#"
extern crate {};
use std::ffi::c_void;
use exact_apple_session::StyledMeasure;
use exact_engine_api::Viewport;
#[no_mangle]
pub unsafe extern "C" fn exact_host_canvas_session(
    bytes: *const u8, len: usize, id: u64, width: f32, height: f32, font: f32,
    measure: StyledMeasure, links: *mut c_void, scale: f64, wake: usize,
    signal: extern "C" fn(usize), release: extern "C" fn(usize),
) -> *mut c_void {{
    exact_apple_session::canvas::create(
        || {}, (bytes, len), id, Viewport {{ width, height, font }},
        measure, links, scale, (wake, signal, release), {has_undrawn},
    )
}}
{}"#,
                support.0.replace('-', "_"),
                exact_engine_carrier::construct(&source),
                queries.map(queries::open).unwrap_or_default()
            ),
        )?;
        Ok(Self {
            manifest: shim.join("Cargo.toml").canonicalize()?,
            features,
            data,
            inputs,
        })
    }

    /// Cargo for `args` where the app's configuration applies, with the lock written.
    pub(super) fn cargo(&self, target_dir: &Path, args: &mut Vec<String>) -> Result<Command> {
        let shim = self
            .manifest
            .parent()
            .ok_or("generated manifest needs a folder")?;
        self.inputs.lock(shim, target_dir)?;
        for arg in args.iter_mut().filter(|arg| **arg == catalogue::OWN_STD[1]) {
            arg.push_str("panic-unwind");
        }
        args.extend(self.inputs.options());
        let flags = self.join_flags(shim, args)?;
        let mut rustc = tool_command("rustc");
        self.inputs.place(&mut rustc)?;
        let sysroot = || catalogue::sysroot(&self.data, rustc);
        let mut cargo = catalogue::device_cargo_in(sysroot, &root(), target_dir, args)?;
        self.inputs.place(&mut cargo)?;
        if !flags.is_empty() {
            let flags: Vec<_> = flags.iter().map(String::as_str).collect();
            args.extend(self.inputs.rustflags(&mut cargo, &flags)?);
        }
        Ok(cargo)
    }

    /// Take the compiler's flags out of `args`, if the app's configuration has flags too. Cargo
    /// reads `build.rustflags` only where no table for the target has flags, and it cannot join a
    /// list with a string.
    fn join_flags(&self, shim: &Path, args: &mut Vec<String>) -> Result<Vec<String>> {
        return_if!(!self.inputs.sets_rustflags()? => Ok(vec![]));
        #[derive(serde::Deserialize)]
        struct Build {
            rustflags: Vec<String>,
        }
        let recipe = release_config();
        let mut settings: toml::Table = fs::read_to_string(&recipe)?
            .parse()
            .map_err(|error| format!("{recipe}: {error}"))?;
        // The caller names the compiler's wrapper itself.
        let build = settings
            .remove("build")
            .ok_or("the device recipe has no flags")?;
        let build: Build = build
            .try_into()
            .map_err(|error| format!("{recipe}: {error}"))?;
        let mut flags = build.rustflags;
        let profiles = shim.join("release.toml");
        fs::write(
            &profiles,
            toml::to_string(&settings).map_err(|e| e.to_string())?,
        )?;
        let mut kept = Vec::new();
        for arg in args.drain(..) {
            if let Some(list) = arg.strip_prefix("build.") {
                let build: Build = toml::from_str(list).map_err(|e| format!("{arg}: {e}"))?;
                flags.extend(build.rustflags);
                kept.pop();
            } else if arg == recipe {
                kept.push(
                    profiles
                        .to_str()
                        .ok_or("generated path is not UTF-8")?
                        .into(),
                );
            } else {
                kept.push(arg);
            }
        }
        *args = kept;
        Ok(flags)
    }
}

/// Cargo also runs in the app's folder, so name the file by its whole path.
pub(super) fn release_config() -> String {
    root().join(catalogue::RELEASE_CONFIG).display().to_string()
}

fn cargo_args(
    command: &[&str],
    target: &str,
    target_dir: &Path,
    manifest: &Path,
    flags: &str,
) -> Result<Vec<String>> {
    let mut args = strings(command);
    args.extend(strings(&[
        "--release",
        "--lib",
        "--target",
        target,
        "--target-dir",
        target_dir
            .to_str()
            .ok_or("canvas build output path is not UTF-8")?,
        "--manifest-path",
        manifest
            .to_str()
            .ok_or("canvas manifest path is not UTF-8")?,
        "--config",
        &release_config(),
        "--config",
        &format!("build.rustflags={flags}"),
    ]));
    Ok(args)
}

#[cfg(all(test, target_os = "macos"))]
impl Options {
    pub(crate) fn canvas_archive_build(
        self,
        app: &Path,
        out: &Path,
        target_dir: &Path,
        plan: &exact_plan::Plan,
        target: &str,
    ) -> Result<std::process::Command> {
        let kind = ResidentKind::for_plan(&plan.encode(), true)?;
        let shim = Shim::write(app, out, Host::Resident(kind), false, None)?;
        let flags =
            Configuration::for_plan(plan, true).rust_flags(Host::Resident(kind), self.development);
        let mut args = cargo_args(&["build"], target, target_dir, &shim.manifest, &flags)?;
        let mut command = shim.cargo(target_dir, &mut args)?;
        command.args(args);
        Ok(command)
    }
}

#[doc(hidden)]
pub fn typecheck_caltrain_canvas_inputs(compiler: &Path) -> Result<()> {
    typecheck_caltrain(&root().join("apps/caltrain"), compiler)
}

fn typecheck_caltrain(app: &Path, compiler: &Path) -> Result<()> {
    let compiled = contract::compile_path_ported_for_target(&app.join("app.contract"), "ios")
        .map_err(|errors| {
            let errors: Vec<_> = errors.iter().map(ToString::to_string).collect();
            Failure::Internal(format!("Caltrain fixture: {}", errors.join("\n")))
        })?;
    let contract::PortCompiled::Ordinary(plan, map) = compiled else {
        return Err(Failure::Internal(
            "Caltrain fixture: expected one ordinary plan".into(),
        ));
    };
    let (canvas, _) = resident::admit(&plan, &map, app, app, Some(compiler), false)?;
    let kind = ResidentKind::for_plan(&plan.encode(), !canvas.drawers.is_empty())?;
    let configuration = Configuration::for_plan(&plan, true);
    reject_if!(!kind.draws() || !configuration.clock =>
        "Caltrain type-check requires its Canvas field and deadline selection".into());
    let compiler = &std::path::absolute(compiler)?;
    let shim = Shim::write(
        app,
        compiler,
        Host::Resident(kind),
        canvas.has_undrawn,
        None,
    )?;
    let clockless = Configuration {
        clock: false,
        ..configuration
    };
    let mut failures = Vec::new();
    for (name, case) in [("clockless", clockless), ("seek clock", configuration)] {
        let mut args = cargo_args(
            &["check"],
            catalogue::target(true),
            compiler,
            &shim.manifest,
            &case.rust_flags(Host::Resident(kind), true),
        )?;
        let cargo = shim.cargo(compiler, &mut args)?;
        match catalogue::run_recipe_command(&shim.data, cargo, "cargo", &args) {
            Ok(_) => eprintln!("Caltrain {name} type-check passed"),
            Err(error) => failures.push(format!("Caltrain {name}: {error}")),
        }
    }
    reject_if!(!failures.is_empty() => failures.join("\n").into());
    Ok(())
}

fn product_archive(output: &str, manifest: &Path) -> Result<PathBuf> {
    let mut archives = core_product::artifacts(output, "staticlib")
        .filter(|row| {
            row["manifest_path"].as_str().map(Path::new) == Some(manifest)
                && row["target"]["crate_types"]
                    .as_array()
                    .is_some_and(|types| types.iter().any(|kind| kind == "staticlib"))
        })
        .filter_map(core_product::static_archive);
    let archive = archives.next().ok_or(
        "Cargo did not report the Canvas product archive; rebuild the app's Canvas data crate",
    )?;
    reject_if!(archives.next().is_some() =>
        "Cargo reported more than one Canvas product archive; check the generated link crate".into());
    Ok(archive)
}

/// The recorder owns the command discriminants imported by Swift.
pub(super) fn header() -> String {
    let mut c = String::new();
    for op in crate::recorded_canvas::replay::REPLAY {
        c += &format!("#define ExactCanvas{} {}u\n", op.name(), *op as u32);
    }
    c
}

#[cfg(test)]
#[path = "canvas_tests.rs"]
pub(super) mod tests;
