//! Apple build admission for a compiled collection envelope.

#[path = "origin_records.rs"]
mod origin_records;

use super::{Failure, Result};
use crate::selection::OriginArchive;
use contract::{CompileError, CompiledCollection, PortCompiled, SourceMap};
use exact_diag::{Applicability, Diagnostic, Fix, Range};
use exact_plan::{
    collection::{ORIGIN, SERVED},
    Plan,
};
use std::path::Path;

pub(super) enum Target<'a> {
    Standalone(&'a Path, bool),
    Resident,
    Preview(&'a str),
    Core,
}

pub(super) struct Origin {
    pub(super) envelope: Vec<u8>,
    range: Option<Range>,
    /// The collection entries the product's archive compiles.
    pub(super) archive: OriginArchive,
    /// The sign-in record of an account product (`account_origin.rs`).
    pub(super) account: Option<String>,
    pub(super) account_images: bool,
    pub(super) account_sources: bool,
    pub(super) account_actor: Vec<String>,
    pub(super) actor_http: bool,
    pub(super) account_secrets: bool,
    pub(super) account_gestures: bool,
    pub(super) account_modal_panels: bool,
    pub(super) account_clipboard: bool,
    pub(super) account_files: bool,
    /// The app can open a second window, so its scenes share one origin (LLP 1172.009.001).
    pub(super) account_windows: bool,
    pub(super) account_streams: String,
}

impl Origin {
    /// The sign-in record of an account product, and whether it shows several windows.
    pub(super) fn signs_in(&self) -> Option<(&str, bool)> {
        Some((self.account.as_deref()?, self.account_windows))
    }
}

/// Only the standard storage interface can use the account worker's file codec.
fn check_files(plan: &Plan, dir: &Path) -> std::result::Result<(), String> {
    let manifest = contract::Manifest::read(dir)?;
    reject_if!(!manifest.json["grants"]
        .as_array()
        .is_some_and(|rows| rows.iter().any(|g| g == "storage.files")) =>
        "Account files require storage.files in app.json grants.".into());
    reject_if!(plan
        .modules
        .iter()
        .any(|row| plan.str(row.package) != "local/storage")
        || !plan.views.is_empty()
        || exact_core_plan::app_sources(plan).is_empty()
        || !dir.join("app.ts").is_file() =>
        "The iOS account host supports local/storage from app.ts only.".into());
    let schema = std::fs::read_to_string(dir.join("modules/storage/module.contract"))
        .map_err(|e| e.to_string())?;
    let standard = exact_module_schema::local::install::files("storage")?
        .into_iter()
        .find(|(path, _)| path == "module.contract")
        .expect("storage has a contract")
        .1;
    reject_if!(!schema.split_whitespace().eq(standard.split_whitespace()) =>
        "Account files require the standard local/storage interface.");
    Ok(())
}

pub(super) fn compile(
    source: &Path,
    target: Target<'_>,
    compiler_error: impl Fn(Vec<CompileError>) -> Failure,
) -> Result<(Plan, SourceMap)> {
    compile_for_build(None, source, target, false, compiler_error).map(|(compiled, _)| compiled)
}

pub(super) fn compile_for_build(
    session: Option<&mut contract::CompileSession>,
    source: &Path,
    target: Target<'_>,
    qualify: bool,
    compiler_error: impl Fn(Vec<CompileError>) -> Failure,
) -> Result<((Plan, SourceMap), Option<Origin>)> {
    // A one-shot build needs the same call and handler locations as the editor.
    let mut fresh = contract::CompileSession::new();
    let compiler = session.unwrap_or(&mut fresh);
    let compiled = match target {
        Target::Preview(name) => compiler.compile_dev_preview(source, "ios", name),
        _ => compiler.compile_path_ported_for_target(source, "ios"),
    }
    .map_err(&compiler_error)?;
    admit_compiled(compiled, source, target, qualify, compiler_error)
}

pub(super) fn admit_compiled(
    compiled: PortCompiled,
    source: &Path,
    target: Target<'_>,
    qualify: bool,
    compiler_error: impl Fn(Vec<CompileError>) -> Failure,
) -> Result<((Plan, SourceMap), Option<Origin>)> {
    let (plan, map) = match &compiled {
        PortCompiled::Ordinary(plan, map) => (plan, map),
        PortCompiled::Collection(app) => (app.plan.plan(), &app.map),
    };
    if let Some((manifest, _)) = map.admitted_manifest() {
        let standalone = !matches!(target, Target::Resident | Target::Preview(_));
        manifest
            .admit_data_actor(standalone, true)
            .and_then(|_| manifest.admit_frame_health_host(standalone))
            .map_err(|why| Failure::finding(why, &["exact", "check", "ios"]))?;
    }
    contract::check_plan_target(plan, "ios", Some(map), source).map_err(compiler_error)?;
    match compiled {
        PortCompiled::Ordinary(mut plan, map) => {
            reject_if!(qualify => "origin qualification requires a collection envelope".into());
            admit_ordinary(&mut plan, &map)
                .map_err(|why| Failure::finding(why, &["exact", "check", "ios"]))?;
            Ok(((plan, map), None))
        }
        PortCompiled::Collection(compiled) => select_collection(source, target, compiled)
            .map(|(mapped, origin)| (mapped, Some(origin))),
    }
}

/// Apply the resident build's checks before publishing an ordinary live revision.
pub fn admit_ios_revision(source: &Path, plan: Plan, map: SourceMap) -> Result<(Plan, SourceMap)> {
    admit_compiled(
        PortCompiled::Ordinary(plan, map),
        source,
        Target::Resident,
        false,
        |errors| Failure::compilation_refusals(errors, &["exact", "check", "ios"]),
    )
    .map(|(compiled, _)| compiled)
}

/// Refuse account calls and select native scroll views for an ordinary iOS plan.
pub fn admit_ordinary(plan: &mut Plan, map: &SourceMap) -> std::result::Result<(), String> {
    match plan.account_call() {
        Some(source) => Err(format!(
            "On iOS, `{source}()` requires an origin collection with `partition account keep-sealed`. Display its rows in a virtualized list and build the standalone app, or remove the account calls."
        )),
        None => {
            crate::admit::select_scroll_views(plan, map);
            Ok(())
        }
    }
}

pub(super) fn admit_mapped(
    (plan, map): &(Plan, SourceMap),
    origin: Option<&Origin>,
    intents: bool,
    fallback: impl FnOnce(String) -> Failure,
) -> Result<()> {
    use exact_core_link::IosArchive::*;
    let mut gaps = exact_core_link::ProductGaps::default();
    let archive = match origin {
        None => Standalone,
        Some(o) if o.account.is_some() => Account,
        Some(_) => Origin,
    };
    let images = exact_core_link::plan_uses_images(plan)
        || archive != Account && crate::selection::native(plan, "Image");
    exact_core_link::admit_ios_product(plan, images, archive, intents, &mut gaps)
        .map(drop)
        .map_err(|reason| {
            crate::admit::paint_failure(plan, map, &gaps).unwrap_or_else(|| fallback(reason))
        })
}

/// Apply the ordinary standalone iOS build's collection selection to the editor's compiled source.
pub fn admit_ios_collection(
    source: &Path,
    compiled: CompiledCollection,
) -> Result<(Plan, SourceMap)> {
    let app = compiled.directory.clone();
    let (mapped, origin) = select_collection(source, Target::Standalone(&app, false), compiled)?;
    admit_mapped(&mapped, Some(&origin), false, |why| {
        refusal(source, origin.range.clone(), why)
    })?;
    Ok(mapped)
}

pub(super) fn select_collection(
    source: &Path,
    target: Target<'_>,
    compiled: CompiledCollection,
) -> Result<((Plan, SourceMap), Origin)> {
    let at_collection = |why| refusal(source, collection_declaration_range(&compiled.map), why);
    reject_if!(compiled.map.admitted_manifest().is_some_and(|(m, _)| m.frame_health_core()) =>
        at_collection("The iOS collection host cannot collect frame_health. \
            Set frame_health.mode to \"off\" in app.json.".into()));
    super::world::check_collection_models(compiled.plan.plan(), "ios").map_err(at_collection)?;
    super::app_code::detect_all_for(&compiled.directory, super::app_code::Host::Ios)
        .map_err(at_collection)?;
    let account = super::account_origin::select_for(&compiled.directory, &compiled.plan, true)
        .map_err(at_collection)?;
    let (plan, mut origin) =
        Origin::select(source, target, compiled, collection_declaration_range)?;
    origin.account_windows =
        plan.0.has_kept_mutations() || super::publication::supports_multiple_scenes(&plan.0);
    let incoming = crate::admit::links_incoming_calls(&plan.0);
    if incoming && origin.account_windows {
        let (why, remedy) = crate::admit::COLLECTION_CALL_WINDOW;
        return Err(refusal(source, origin.range, format!("{why} {remedy}")));
    }
    if let Some(account) = account {
        if let Some(row) = super::native_views::local::calls(&plan.0).find(|row| row.live) {
            return Err(refusal(source, origin.range, format!(
                "An iOS account collection cannot read the stream `{}` from `{}`. Use a device collection or remove the stream.",
                plan.0.str(row.declared), plan.0.str(row.package)
            )));
        }
        origin.account = Some(account.record);
        if !incoming && super::native_views::local::has_calls(&plan.0) {
            check_files(&plan.0, plan.1.compiled_app_root())
                .map_err(|why| refusal(source, origin.range.clone(), why))?;
            origin.account_files = true;
        }
        origin.account_gestures = super::swift_hooks::needs_gesture_bridge(&plan.0);
        origin.account_modal_panels = crate::selection::modal_panels(&plan.0);
        origin.account_clipboard = exact_core_plan::clipboard_writer_required(&plan.0);
        origin.account_images = crate::selection::native(&plan.0, "Image");
        if let Some((manifest, _)) = plan.1.admitted_manifest() {
            origin.account_actor = manifest.data_actor();
            if !origin.account_actor.is_empty() && origin.account_files {
                return Err(refusal(source, origin.range, "An iOS account dataActor cannot use local/storage. Remove dataActor or keep records in the account collection.".into()));
            }
        }
        let compiled_sources =
            super::app_code::sources(plan.1.compiled_app_root(), exact_library_build::Host::Ios)
                .unwrap_or_default();
        let has_ts_source = exact_core_plan::app_source_names(&plan.0)
            .any(|name| !compiled_sources.iter().any(|s| s == name));
        origin.account_sources =
            has_ts_source && plan.1.compiled_app_root().join("app.ts").is_file();
    } else {
        let manifest = plan.1.admitted_manifest();
        reject_if!(manifest.is_some_and(|(m, _)| m.json.pointer("/host/ios/pictureCache").is_some()) =>
            refusal(source, origin.range, super::images::PictureCache::LOCAL_IOS.into()));
        let auth = manifest
            .map(|(manifest, _)| manifest.auth_on("ios"))
            .transpose()
            .map_err(|why| refusal(source, origin.range.clone(), why))?
            .flatten();
        reject_if!(auth.is_some() || plan.0.account_call().is_some() => origin.account_required(source));
        let compiled_sources =
            super::app_code::sources(plan.1.compiled_app_root(), exact_library_build::Host::Ios)
                .unwrap_or_default();
        if let Some(feature) = unsupported_local(&plan.0, &origin.archive, &compiled_sources) {
            return Err(refusal(source, origin.range, format!(
                "A local iOS collection does not support {feature}. Remove the unsupported feature or build without the collection."
            )));
        }
    }
    if !origin.account_sources {
        super::app_bytecode::admit_origin(&plan.0, &plan.1)?;
    }
    Ok((plan, origin))
}

fn unsupported_local(
    plan: &Plan,
    archive: &OriginArchive,
    compiled_sources: &[String],
) -> Option<&'static str> {
    if unsupported_dialogs(plan, false) {
        return Some("alerts, dialogs or Back guards");
    }
    if exact_core_plan::any_command(plan, |name, _| matches!(name, "focus" | "blur")) {
        return Some("`focus` or `blur` commands");
    }
    if plan.bindings.iter().any(|binding| {
        use exact_core_plan::BindingKey;
        binding.is_prop(exact_schema::PropId::Autofocus)
            && exact_core_plan::literal_value(plan, &binding)
                != Some(exact_plan::Value::Bool(false))
    }) {
        return Some("`autofocus`");
    }
    if exact_core_plan::needs_switch(plan) {
        return Some("a checkbox with `switch` or `role=\"switch\"`");
    }
    if crate::selection::shortcuts(plan) {
        return Some("`aria-keyshortcuts`");
    }
    if archive.geometry {
        return Some("`resize`, `intersect` or `truncationchange`");
    }
    if exact_core_plan::uses_scroll_metrics(plan) {
        return Some("`scrollMetrics`");
    }
    if archive.frame_counts {
        return Some("`exactFrames()`");
    }
    if archive.page {
        return Some("`exactPage()`");
    }
    if super::images::uses_images(plan) || crate::selection::native(plan, "Svg") {
        return Some("images or vector drawings");
    }
    let compiled_owns_all = !compiled_sources.is_empty()
        && exact_core_plan::app_source_names(plan)
            .all(|name| compiled_sources.iter().any(|own| own == name));
    if !plan.fetches.is_empty()
        || (!compiled_owns_all
            && plan
                .mutations
                .iter()
                .any(|m| plan.str(m.name) != "@local/effects"))
    {
        return Some("HTTP requests");
    }
    super::account_origin::unsupported(plan, true)
        .into_iter()
        .next()
}

pub(super) fn unsupported_dialogs(plan: &Plan, ios_account: bool) -> bool {
    exact_core_plan::back_guards_required(plan)
        || !ios_account
            && (crate::selection::alerts(plan) || exact_core_plan::dialog_commands_required(plan))
}

impl Origin {
    pub(super) fn check_view(&self, styled: bool, scrolling: bool) -> Result<()> {
        reject_if!(!scrolling => "An origin collection requires scroll reports.");
        // AccountOriginStartup passes measureText. OriginStartup needs measureStyledText.
        reject_if!(self.account.is_none() && !styled =>
            "The local collection host requires a styled text measurer.");
        Ok(())
    }

    /// The prefix of the view entries the product's session view, fields included, calls.
    pub(super) fn view_prefix(&self) -> &'static str {
        match self.account {
            Some(_) => "exact_account_view_",
            None => "exact_origin_view_",
        }
    }

    pub(super) fn select(
        source: &Path,
        target: Target<'_>,
        compiled: CompiledCollection,
        locate: impl FnOnce(&SourceMap) -> Option<Range>,
    ) -> Result<((Plan, SourceMap), Self)> {
        let declaration = compiled.plan.declaration();
        let name = &declaration.name;
        let range = locate(&compiled.map);
        let unavailable = exact_module_schema::local::standalone_ios_refusals(compiled.plan.plan())
            .map(|(message, fix)| diagnostic(source, range.clone(), message).expected(fix))
            .collect::<Vec<_>>();
        if !unavailable.is_empty() {
            return Err(Failure::Findings(unavailable));
        }
        let message = match (declaration.authority, target) {
            (SERVED, _) => {
                format!("Apple builds do not yet carry the served collection `{name}`.")
            }
            (ORIGIN, Target::Resident | Target::Preview(_)) => {
                let build = " Run `exact build ios --sdk simulator` and install its bundle with `xcrun simctl install booted <bundle>`.";
                format!("Apple's resident host does not yet carry the collection `{name}`.{build}")
            }
            (ORIGIN, Target::Core) => {
                format!("The Apple incremental-core product does not yet carry the collection `{name}`.")
            }
            (ORIGIN, Target::Standalone(app_dir, compile_only)) => {
                let plan = compiled.plan.plan();
                if !crate::selection::app_drawers_requested(plan, app_dir, compile_only) {
                    let archive = OriginArchive::for_envelope(&compiled.envelope)
                        .map_err(|reason| refusal(source, range.clone(), reason.to_string()))?;
                    return Ok((
                        (plan.clone(), compiled.map),
                        Self {
                            envelope: compiled.envelope,
                            range,
                            archive,
                            account: None,
                            account_images: false,
                            account_sources: false,
                            account_actor: Vec::new(),
                            actor_http: false,
                            account_secrets: false,
                            account_files: false,
                            account_windows: false,
                            account_streams: String::new(),
                            account_gestures: false,
                            account_modal_panels: false,
                            account_clipboard: false,
                        },
                    ));
                }
                format!("Apple Canvas products do not yet carry the collection `{name}`.")
            }
            (other, _) => {
                return Err(format!("unexpected authority {other} for collection `{name}`").into())
            }
        };
        Err(refusal(source, range, message))
    }

    pub(super) fn account_required(self, source: &Path) -> Failure {
        let repair = "Keep the same id, fields and order. Add `partition account keep-sealed` after `order`. \
            Declare an `exactAccount()` resource in the root component and configure `oauth2-pkce` in the `auth` block of `app.json`.";
        let message = format!(
            "Sign-in on iOS requires an account partition for origin collections. {repair}"
        );
        Failure::Findings(vec![
            diagnostic(source, self.range, message).expected(repair)
        ])
    }
}

/// What the host calls that the view of an app with a collection answers through entries of its
/// own.
pub(super) struct HostCalls {
    /// Native interactions. The simulator's walk through the routes posts them in every app.
    pub(super) native: bool,
    /// What the host measured.
    pub(super) measures: bool,
    /// Why each node was drawn, for the log of a development build.
    pub(super) explains: bool,
    records: bool,
}

impl HostCalls {
    pub(super) fn of(inputs: bool, native_hints: bool, explains: bool, records: bool) -> Self {
        Self {
            native: inputs || native_hints,
            measures: native_hints,
            explains,
            records,
        }
    }

    /// Bind each entry of `prefix` to the name that the host calls.
    pub(super) fn bind(&self, prefix: &str, header: &mut String, registry: &mut String) {
        if self.records {
            origin_records::bind(prefix, header, registry);
        }
        if self.native {
            header.push_str(&format!("bool {prefix}native(void *, const ExactSceneTarget *, uint32_t, uint64_t, const uint8_t *, size_t);\nbool {prefix}native_decision(void *, ExactSceneNativeDecision *);\n"));
            registry.push_str(&format!("let exact_session_native = {prefix}native\nlet exact_session_native_decision = {prefix}native_decision\n"));
        }
        if self.measures {
            super::measured::bind(header, registry, |_, _| Some(prefix));
        }
        if self.explains {
            registry.push_str(UNEXPLAINED);
        }
    }
}

/// Only the core session keeps why a node was drawn.
const UNEXPLAINED: &str = r#"func exact_session_drive(
  _: UnsafeMutableRawPointer, _: UnsafePointer<UInt8>?, _: Int, _ size: UnsafeMutablePointer<Int>
) -> UnsafePointer<UInt8>? {
  size.pointee = 0
  return nil
}
"#;

/// The range of the collection declaration in the source bytes used for this build.
pub fn collection_declaration_range(map: &SourceMap) -> Option<Range> {
    let (file, text, span) = map.collection_source()?;
    let (start, end) = contract::edits::span_byte_range(text, span)?;
    // Apple admission prints the same UTF-8 byte column as the Contract compiler.
    Some(Range {
        file: file.to_string_lossy().into_owned(),
        start,
        end,
        line: span.line as usize,
        column: span.col as usize,
    })
}

fn diagnostic(source: &Path, range: Option<Range>, message: String) -> Diagnostic {
    let message = if range.is_some() {
        message
    } else {
        format!("{}: {message}", source.display())
    };
    let mut diagnostic =
        Diagnostic::new(crate::failure::CHECK_FAILED, message).lost("No Apple app was built.");
    diagnostic.range = range;
    diagnostic
}

fn refusal(source: &Path, range: Option<Range>, message: String) -> Failure {
    let fix = Fix::command(
        "Use an Apple toolchain that carries this collection on the selected product",
        Applicability::None,
        std::env::args(),
    );
    Failure::Findings(vec![diagnostic(source, range, message).fix(fix)])
}

#[test]
fn an_ios_collection_refuses_model_calls_before_linking() {
    let app = tempfile::tempdir().unwrap();
    let source = app.path().join("app.contract");
    let fixture = crate::root().join("contract/tests/fixtures/account");
    std::fs::copy(fixture.join("app.json"), app.path().join("app.json")).unwrap();
    let text = std::fs::read_to_string(fixture.join("app.contract"))
        .unwrap()
        .replace(
            "  view:",
            r#"  mutation shown as shape bool
  action clear:
    send shown = unloadModel("game", "stage")
  view:"#,
        )
        .replace(
            "    column:",
            r#"    column:
      canvas surface=game()
      button "Clear" press=clear"#,
        );
    std::fs::write(&source, text).unwrap();
    let compiled = contract::compile_path_collection_mapped(&source).unwrap();
    let why = admit_ios_collection(&source, compiled)
        .err()
        .expect("collection has no model bridge")
        .to_string();
    assert!(
        why.contains("unloadModel") && why.contains("without an origin collection"),
        "{why}"
    );
}
