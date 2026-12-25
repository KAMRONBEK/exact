//! A qualified origin product links a session archive of its own.

use super::*;
use crate::selection::{OriginArchive, OriginCollection};

pub(super) const RESOURCE: &str = "origin.plan";
const ARCHIVE: &str = "exact_apple_origin";
pub(super) const START: &str = "_exact_apple_origin_start";

impl OriginArchive {
    pub(crate) fn with_updates(mut self, updates: bool) -> Self {
        self.code.paged |= updates;
        self.code.rereads |= updates;
        self
    }
}

/// Both the registry reader and the nested account reader use this archive's code storage.
pub(super) fn select_code(cargo: &mut std::process::Command, archive: OriginArchive) {
    cargo.env("EXACT_ORIGIN_CODE", archive.code.to_string());
}

/// Link the Notebook origin product for SDK qualification and size recording.
#[doc(hidden)]
pub fn build(options: Options) -> Result<Product> {
    reject_if!(options.reference || options.development =>
        "origin qualification requires a release host");
    link_notebook(options, BuildAction::LinkOrigin)
}

#[derive(Clone, Copy)]
pub(super) struct Probe<'a> {
    pub name: &'a str,
    pub source: &'a Path,
}

/// Build simulator-only instrumentation with the release flags and a separate bundle identity.
#[doc(hidden)]
pub fn build_probe(name: &str, source: &Path) -> Result<Product> {
    reject_if!(name.is_empty()
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-') =>
        "choose a nonempty probe name with lowercase letters, digits or hyphens".into());
    link_notebook(
        Options::release(true),
        BuildAction::LinkOriginProbe(Probe { name, source }),
    )
}

fn link_notebook(options: Options, action: BuildAction<'_>) -> Result<Product> {
    let source = root().join("apps/notes/fixtures/local/app.contract");
    options.link_standalone("notebook", &source, action)
}

/// Preferences belong to the app. A collection of a signed-in account would show one account's
/// values to the next, so it gets none.
fn keeps_settings(plan: &CoreArchivePlan) -> bool {
    plan.root_settings && plan.piece != "account-origin"
}

pub(super) fn target_flags(plan: &CoreArchivePlan) -> Vec<&'static str> {
    let mut flags = Vec::new();
    catalogue_flags(&mut flags, &plan.catalogue, plan.images);
    let markdown = plan.appkit_host && flags.contains(&"exact_native");
    flags.extend(cfgs([
        (plan.literal_colours, "exact_no_scene_colours"),
        (plan.appkit_host, "exact_host_appkit"),
        (
            !(plan.system_spacing || plan.development),
            super::NO_SYSTEM_SPACING,
        ),
        (
            plan.appkit_host && plan.mac_paragraph_menus,
            "exact_mac_paragraph_menus",
        ),
        (
            plan.appkit_host && plan.mac_type_select,
            "exact_mac_type_select",
        ),
        (plan.list_selection, "exact_list_selection"),
        (plan.localized, "exact_localized"),
        (keeps_settings(plan), "exact_root_settings"),
        (markdown, "exact_apple_markdown"),
        (plan.interest, "exact_interest"),
        (plan.popover_side, "exact_popover_side"),
        (plan.background_layers, "exact_background_layers"),
        (plan.interest, "exact_invokers"),
        (plan.geometry_observers, "exact_geometry_observers"),
        (plan.button_hints, "exact_advisory"),
        (plan.press_detail, "exact_press_detail"),
    ]));
    flags
}

/// Build the `exact-apple-origin` staticlib archive for a specific target triple (`aarch64-apple-darwin`
/// on macOS) with the plan's selected scene catalogue (`vectors`, `images`, `native_hints`,
/// `typography`, `scene_admission`) and return its path (`LLP 1252` Slice 2).
pub fn build_target_origin_archive_with_options(
    out: &Path,
    envelope: &[u8],
    timer: bool,
    plan: &CoreArchivePlan,
) -> Result<(PathBuf, String, String)> {
    let selected = OriginArchive::for_envelope(envelope)?;
    let mut flags = target_flags(plan);
    let private = std::env::var_os("EXACT_HOURLY_PRIVATE_TARGET").map(PathBuf::from);
    let mut directory =
        archive_directory(out, private.as_deref(), false, (selected.collection, timer));
    if !flags.is_empty() || plan.debug_info {
        let suffix: String = super::selected([
            (plan.images, "-img"),
            (plan.literal_colours, "-lit"),
            (plan.appkit_host, "-mac"),
            (
                flags.contains(&"exact_mac_paragraph_menus"),
                "-paragraph-menus",
            ),
            (flags.contains(&"exact_mac_type_select"), "-type-select"),
            (flags.contains(&"exact_list_selection"), "-list-selection"),
            (plan.localized, "-localized"),
            (keeps_settings(plan), "-settings"),
            (plan.system_spacing || plan.development, "-spacing"),
            (plan.interest, "-interest"),
            (plan.popover_side, "-popover-side"),
            (plan.background_layers, "-background-layers"),
            (plan.geometry_observers, "-geometry"),
            (plan.button_hints, "-advisory"),
            (plan.press_detail, "-press-detail"),
            (plan.debug_info, "-dbg"),
        ])
        .collect();
        directory
            .as_mut_os_string()
            .push(format!("-{}{suffix}", plan.catalogue));
    }
    let dir_str = directory
        .to_str()
        .ok_or("the origin output path is not UTF-8")?;
    let account = plan.piece == "account-origin";
    let (package, library) = if account {
        ("exact-apple-account-origin", "exact_apple_account_origin")
    } else {
        ("exact-apple-origin", ARCHIVE)
    };
    let mut args = rust_archive_in(&plan.target, dir_str, package);
    if !account {
        args.extend(strings(selected.collection.features()));
        if timer {
            args.extend(strings(&["--features", "timer"]));
        }
    }
    if plan.debug_info {
        args.push("--config".into());
        args.push("profile.release.debug=\"line-tables-only\"".into());
    }
    flags.extend_from_slice(release_size_flags(&plan.target, plan.development));
    push_rustflags(&mut args, &flags);
    push_own_std(&mut args, &plan.target, plan.development);
    args.push("--message-format=json-render-diagnostics".into());
    let mut cargo = catalogue::device_cargo(&root(), Path::new(dir_str), &mut args)?;
    select_code(&mut cargo, selected);
    if let Some(deploy) = &plan.deployment_target {
        cargo.env("MACOSX_DEPLOYMENT_TARGET", deploy);
    }
    let archive_path = core_product::run_archive(cargo, &args, library)?;
    return_if!(account => Ok((archive_path, String::new(), String::new())));
    let ((reg_h, reg_swift), _) = crate::selection::swift_origin_registry(envelope)?;
    let reg_swift = reg_swift
        .replace("import UIKit\n", "import AppKit\n")
        .replace(
            "extension SessionView { func presentEntries() throws {} }\n",
            "",
        );
    Ok((archive_path, reg_h, reg_swift))
}

/// The archive an origin product links: an account product's own unit in place of the
/// origin archive, so one origin archive carries the session's entries.
pub(super) fn product_archive(
    out: &Path,
    target: &str,
    catalogue: &str,
    piece: &str,
    (probe, origin, hooks): (bool, &origin::Origin, &swift_hooks::SwiftHooks),
    updates: bool,
    development: bool,
) -> Result<PathBuf> {
    let selected = origin.archive.with_updates(updates);
    match origin.account {
        Some(_) => delivery::build_archive(
            target,
            "account-origin",
            Some(delivery::AccountArchive {
                catalogue,
                archive: selected,
                origin,
                button_hints: hooks.button_hints,
                press_detail: hooks.press_detail,
                context_events: hooks.context_events,
                popover_side: hooks.popover_side,
                background_layers: hooks.background_layers,
                live_options: hooks.live_options,
            }),
            development,
        ),
        None => archive(
            out,
            (target, development),
            catalogue,
            piece,
            (probe, selected, hooks),
        ),
    }
}

pub(super) fn archive(
    out: &Path,
    target: (&str, bool),
    catalogue: &str,
    piece: &str,
    selection: (bool, OriginArchive, &swift_hooks::SwiftHooks),
) -> Result<PathBuf> {
    let (cargo, args) = command(out, target, (catalogue, piece), selection)?;
    core_product::run_archive(cargo, &args, ARCHIVE)
}

pub(super) fn command(
    out: &Path,
    (target, development): (&str, bool),
    (catalogue, piece): (&str, &str),
    (probe, selected, hooks): (bool, OriginArchive, &swift_hooks::SwiftHooks),
) -> Result<(std::process::Command, Vec<String>)> {
    let mut flags = Vec::new();
    let images = selected.list_selection && hooks.images;
    catalogue_flags(&mut flags, catalogue, images);
    let supported = if selected.list_selection {
        flags.contains(&"exact_native")
    } else if hooks.press_detail || hooks.context_events {
        catalogue == "rust-native"
    } else if selected.system_spacing {
        // A system gap counts on the line height of a text style, which only typography measures.
        catalogue == "rust-typography"
    } else {
        catalogue == "rust"
    };
    reject_if!(!supported || !matches!(piece, "shown" | "inputs") =>
        "origin qualification needs the shown or inputs Rust archive, but this plan selects {catalogue}/{piece}");
    let private = std::env::var_os("EXACT_HOURLY_PRIVATE_TARGET").map(PathBuf::from);
    let mut directory = archive_directory(
        out,
        private.as_deref(),
        probe,
        (selected.collection, hooks.clock),
    );
    if hooks.press_detail {
        directory.as_mut_os_string().push("-press-detail");
    }
    if hooks.background_layers {
        directory.as_mut_os_string().push("-background-layers");
    }
    if hooks.context_events {
        directory.as_mut_os_string().push("-context");
    }
    if images {
        directory.as_mut_os_string().push("-img");
    }
    if selected.list_selection {
        directory
            .as_mut_os_string()
            .push(format!("-{catalogue}-list-selection"));
    }
    if selected.localized {
        directory.as_mut_os_string().push("-localized");
    }
    if selected.system_spacing {
        directory.as_mut_os_string().push("-spacing");
    }
    let directory = directory
        .to_str()
        .ok_or("the origin output path is not UTF-8")?;
    let mut args = rust_archive_in(target, directory, "exact-apple-origin");
    if probe {
        args.extend(strings(&["--features", "startup-probe"]));
    }
    args.extend(strings(selected.collection.features()));
    if hooks.clock {
        args.extend(strings(&["--features", "timer"]));
    }
    flags.extend(cfgs([
        (hooks.press_detail, "exact_press_detail"),
        (hooks.background_layers, "exact_background_layers"),
        (hooks.context_events, "exact_context_events"),
        (selected.localized, "exact_localized"),
        (!selected.system_spacing, super::NO_SYSTEM_SPACING),
        (selected.list_selection, "exact_list_selection"),
    ]));
    push_rustflags(&mut args, &flags);
    push_own_std(&mut args, target, development);
    args.push("--message-format=json-render-diagnostics".into());
    let mut cargo = catalogue::device_cargo(&root(), Path::new(directory), &mut args)?;
    select_code(&mut cargo, selected);
    Ok((cargo, args))
}

pub(super) fn archive_directory(
    out: &Path,
    private: Option<&Path>,
    probe: bool,
    (collection, timer): (OriginCollection, bool),
) -> PathBuf {
    let name = match collection {
        OriginCollection::Flat => "rust-origin",
        OriginCollection::Projected => "rust-origin-projected",
        OriginCollection::Notebook => "rust-origin-notebook",
    };
    let name = if timer {
        format!("{name}-timer")
    } else {
        name.to_owned()
    };
    match private {
        Some(private) if probe => private.join(format!("{name}-probes")),
        Some(private) => private.join(name),
        None if probe => product_directory("simulator-notebook-origin-probes").join(name),
        None => out.join(name),
    }
}

pub(super) fn link(args: &mut Vec<String>, bundle: &Path, origin: &origin::Origin) -> Result<()> {
    let start = match origin.account {
        Some(_) => super::account_origin::START,
        None => START,
    };
    args.extend(strings(&["-Xlinker", "-u", "-Xlinker", start]));
    fs::write(bundle.join(RESOURCE), &origin.envelope).map_err(Into::into)
}

pub fn identifiers(header: &mut String, swift: &mut String) {
    *header += "ExactIdentifierCursor *exact_origin_view_identifiers(void *, ExactIdentifierCursor *, void *, ExactIdentifierReceive);\n";
    *swift += "let exact_session_identifiers = exact_origin_view_identifiers\n";
}

/// Session aliases shared by the AppKit and UIKit Origin hosts.
pub fn origin_session_links(header: &mut String, swift: &mut String, clock: bool) {
    *header += "#include \"Origin.h\"\n";
    if clock {
        *header += "bool exact_origin_view_live_clock(void *, double (*)(void));\n";
        *header += "bool exact_origin_view_deadline(void *, double, double *, double *);\n";
        *header += "bool exact_origin_view_wake(void *, double);\n";
    }
    let mut alias = |name: &str| {
        use std::fmt::Write;
        let _ = writeln!(swift, "let exact_session_{name} = exact_origin_view_{name}");
    };
    for name in [
        "resize",
        "run",
        "take",
        "free",
        "error",
        "acknowledge",
        "refuse",
        "scrolled",
        "press",
        "text",
    ] {
        alias(name);
    }
    if clock {
        for name in ["live_clock", "deadline", "wake"] {
            alias(name);
        }
    }
}

pub(super) fn startup(
    header: &mut String,
    swift: &mut String,
    sources: &mut Vec<PathBuf>,
    simulator: bool,
    clock: bool,
    probe: Option<Probe<'_>>,
    account: Option<&str>,
) {
    if let Some(record) = account {
        return super::account_origin::startup(header, swift, sources, record);
    }
    origin_session_links(header, swift, clock);
    *swift += r#"@inline(__always) func appSceneDelegate(_: SceneDelegate.Type) -> AnyClass { OriginStartup.self }
@inline(__always) func defersAppSession(_: SessionView.Type) -> Bool { true }
func createAppSession(_ b: UnsafePointer<UInt8>?, _ n: Int, _ id: UInt64, _ w: Float, _ h: Float, _ font: Float, _ openAtCreation: Bool = true) -> UnsafeMutableRawPointer? { preconditionFailure("mount a certified origin session") }
let exact_session_scroll_quiet = exact_origin_view_scroll_quiet
let exact_session_scroll_interactive = exact_origin_view_scroll_interactive
let exact_session_take_renewed = exact_origin_view_take_renewed
"#;
    if simulator {
        *header += "#include \"Clock.h\"\n";
        sources.push(root().join("apple/tool/tests/origin/Observe.swift"));
    } else {
        *swift += "@inline(__always) func originStartupWitness(_ startup: OriginStartup, _ event: String) {}\n";
    }
    if let Some(probe) = probe {
        *header += include_str!("../../tests/origin/Probe.h");
        sources.push(probe.source.to_owned());
    } else {
        sources.push(root().join("apple/swift/OriginStartup.swift"));
        if simulator {
            *swift += "@inline(__always) func originProbeControl(_ startup: OriginStartup, _ control: OriginProbeControl) {}\n";
            *swift += "@inline(__always) func originProbeDraft(_ app: SessionView, _ draft: UITextField) {}\n";
            *swift +=
                "@inline(__always) func originProbeTouch(_ app: SessionView, _ name: String) {}\n";
            *swift += "@inline(__always) func originProbeBackground(_ app: SessionView) {}\n";
        }
        *swift += "@inline(__always) func originProbeReading(_ startup: OriginStartup) -> [String: Any] { [:] }\n@inline(__always) func originProbeTeardown(_ startup: OriginStartup, _ write: @escaping () -> Void) {}\n";
    }
}
