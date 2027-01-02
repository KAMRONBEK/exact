//! `exact check`: multi-file Contract compiler diagnostics with `exact fix`-compatible
//! structured edits and P15 editor grammar generation (`LLP 1209.009` D3, `LLP 1223.003` D2).

use contract::PortCompiled::{Collection, Ordinary};
use exact_apple_tool::admit as ios;
use exact_core_plan::{AdmissionHost, AdmissionSite};
use exact_diag::{ids, Applicability, Diagnostic, FileEdit, Fix, Id, Range, Replacement};
use exact_op::{Next, Outcome, Request};
use serde_json::{json, Value};
use std::io::IsTerminal;
use std::path::Path;

use super::check_admit::{self as admit, rel_display};
#[path = "check_line.rs"]
mod line;
#[path = "check_overlays.rs"]
pub(super) mod overlays;
mod report;
pub(super) mod shapes;
use report::check_report;

#[path = "check_stdin.rs"]
mod stdin;
#[path = "check_widgets.rs"]
mod widgets;
pub(super) use stdin::MAX_CHECK_STDIN_BYTES;
use stdin::{check_stdin, read_bounded_stdin};
use widgets::{android_activities, android_widgets, widgets, widgets_elsewhere};

const CANVAS_ROTATION: &str =
    "Rotate a view, image, button or text without styled parts around the z axis. What is inside a view turns with it, except a text field, a control such as a select or a checkbox, or a scroller: take those out of the box. Supply a finite number of degrees as in rotate=(distance * 5), choose between literal angles or omit rotate.";
const ANDROID_DETENT: &str =
    "Remove `navigationDetent` from this element, or declare the heights on its modal route as `detents=\"medium large\"`. The route's page can then choose among them with `navigationDetent`. Elsewhere Android applies it only to `dialog` sheets.";

fn profile(request: &Request) -> Option<&str> {
    request
        .args
        .get("profile")
        .and_then(|_| request.string("profile"))
}

pub(super) fn show_bundle_requirements(out: &mut Outcome) {
    use std::fmt::Write;
    let Some(rows) = out.result["bundle_requirements"].as_object() else {
        return;
    };
    let mut groups = json!({});
    let mut show_groups = rows.len() > 1;
    for (id, row) in rows {
        let list = &row["entitlements"]["com.apple.security.application-groups"];
        show_groups |= list.is_array();
        groups[id] = if list.is_array() {
            list.clone()
        } else {
            json!([])
        };
    }
    for (id, row) in rows {
        if !out.text.is_empty() && !out.text.ends_with('\n') {
            out.text.push('\n');
        }
        if show_groups {
            let names = groups[id]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>();
            let list = if names.is_empty() {
                "none".into()
            } else {
                names.join(", ")
            };
            writeln!(out.text, "App Groups for {id}  {list}").unwrap();
        }
        let grants = row["grants"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", ");
        write!(
            out.text,
            "Grants for {id}  {}",
            if grants.is_empty() { "none" } else { &grants }
        )
        .unwrap();
        for (title, field) in [
            ("Entitlements", "entitlements"),
            ("Info.plist", "info_plist"),
        ] {
            let keys = row[field].as_object().unwrap();
            write!(out.text, "\n{title} for {id}").unwrap();
            if keys.is_empty() {
                out.text.push_str("  none");
            }
            for (key, value) in keys {
                write!(out.text, "\n  {key}  {value}").unwrap();
            }
        }
    }
    if show_groups {
        out.result["app_groups"] = groups;
    }
}

pub(super) fn direct_profile(request: &Request) -> bool {
    profile(request).is_none_or(|value| value.eq_ignore_ascii_case("direct"))
}

pub(super) fn uses_swift_provider(plan: &exact_plan::Plan) -> bool {
    use exact_apple_tool::build::native_views::local;
    local::has_calls(plan) || local::has_views(plan)
}

/// What a build says of `host.ios.minimumOS`. An app linked from a checkout can go lower than
/// one on a prebuilt host.
fn minimum_os(request: &Request, manifest: &contract::Manifest) -> Option<Diagnostic> {
    use exact_apple_stamp::{host_manifest::SdkMetadata, plist, SdkTarget};
    let host = SdkMetadata::default_for(SdkTarget::Device).minimum_os_version;
    let mut message = plist::minimum_os(manifest, Some(&host)).err()?.message;
    let mut id = ids::CHECK_FINDING;
    let linked = direct_profile(request) || request.flags.get("release") == Some(&true);
    if linked && plist::minimum_os(manifest, Some(plist::LINKED_MINIMUM)).is_ok() {
        if request.flag("strict") {
            return None;
        }
        id = ids::CHECK_WARNING;
        message += " Only an app that is linked whole from an Exact checkout runs on an older iOS. A build on a prebuilt host, such as one with `--profile app-drop`, is refused.";
    }
    Some(Diagnostic::new(id, message).actual("host.ios.minimumOS"))
}

mod standalone;
use standalone::check_standalone;

fn diag_id_for(error: &contract::CompileError) -> Id {
    match (error.is_warning(), error.id.as_str()) {
        (false, "compile-budget") => ids::COMPILE_BUDGET,
        (true, "lower-field-invisible") => ids::LOWER_FIELD_INVISIBLE,
        (true, "lower-termination-bound") => ids::LOWER_TERMINATION_BOUND,
        (true, _) => ids::CHECK_WARNING,
        (false, "analyze-read-after-assign") => ids::ANALYZE_READ_AFTER_ASSIGN,
        (false, "lower-control-unnamed") => ids::LOWER_CONTROL_UNNAMED,
        (false, "lower-control-image-unnamed") => ids::LOWER_CONTROL_IMAGE_UNNAMED,
        (false, "lower-press-not-control") => ids::LOWER_PRESS_NOT_CONTROL,
        _ => ids::CHECK_FINDING,
    }
}

fn to_diag_fix(cwd: &Path, fix: &contract::DiagnosticFix) -> Fix {
    let applicability = match fix.applicability {
        contract::FixApplicability::MachineApplicable => Applicability::MachineApplicable,
        contract::FixApplicability::PossiblyWrong => Applicability::PossiblyWrong,
        contract::FixApplicability::None => Applicability::None,
    };
    let files = fix
        .files
        .iter()
        .map(|f| FileEdit {
            file: rel_display(cwd, &f.file),
            revision: f.revision.clone(),
            replacements: f
                .replacements
                .iter()
                .map(|r| Replacement {
                    start: r.start,
                    end: r.end,
                    text: r.text.clone(),
                })
                .collect(),
        })
        .collect();
    Fix::edit(fix.title.clone(), applicability, files)
}

pub fn run(request: &Request) -> Outcome {
    if request.integer("jobs").is_some()
        && (request.host != Some("web")
            || request.flag("grammar-textmate")
            || request.flag("grammar-treesitter"))
    {
        return Outcome::refused(vec![Diagnostic::new(
            ids::CLI_ARGUMENT_MALFORMED,
            "Use --jobs with exact check web <entry>, or omit --jobs.",
        )]);
    }
    let mut overlays = None;
    if request.flag("overlays-stdin") {
        if request.host.as_deref() != Some("web")
            || ["stdin", "grammar-textmate", "grammar-treesitter"]
                .iter()
                .any(|name| request.flag(name))
            || request.string("stdin-as").is_some()
        {
            return Outcome::refused(vec![Diagnostic::new(ids::CLI_ARGUMENT_MALFORMED,
                "Use exact check web <entry> --overlays-stdin with a JSON buffer set as its only input mode.")]);
        }
        overlays = match overlays::read(&request.cwd, std::io::stdin()) {
            Ok(session) => Some(session),
            Err(message) => {
                return Outcome::refused(vec![Diagnostic::new(
                    ids::CLI_ARGUMENT_MALFORMED,
                    message,
                )])
            }
        };
    }
    if request.string("stdin-as").is_some() && !request.flag("stdin") {
        let message = "Add --stdin to check the text on stdin as the --stdin-as file, or omit --stdin-as to check a saved file.";
        return Outcome::refused(vec![Diagnostic::new(ids::CLI_ARGUMENT_MALFORMED, message)]);
    }
    if request.flag("grammar-textmate") {
        let grammar = contract_lower::editor_grammar::generate_textmate_grammar();
        let text = serde_json::to_string_pretty(&grammar).unwrap_or_default();
        return Outcome::new(
            json!({ "file": null, "ok": true, "errors": 0, "holes": [], "grammar": grammar }),
            text,
        );
    }
    if request.flag("grammar-treesitter") {
        let grammar = contract_lower::editor_grammar::generate_treesitter_grammar();
        return Outcome::new(
            json!({ "file": null, "ok": true, "errors": 0, "holes": [], "grammar": Value::String(grammar.clone()),
                "highlights": contract_lower::editor_grammar::generate_treesitter_highlights() }),
            grammar,
        );
    }

    let folder = request.target.as_ref().map(|t| request.cwd.join(t));
    let entry = folder.filter(|path| path.is_dir()).map(|path| {
        let entry = path.join("app.contract");
        rel_display(&request.cwd, &entry.to_string_lossy())
    });
    let target = request
        .string("stdin-as")
        .or(entry.as_deref())
        .or(request.target.as_deref())
        .unwrap_or("app.contract");
    if request.host.is_none() {
        let configured = configured(request, target, request.flag("stdin"), None);
        let mut out = configured.unwrap_or_else(|| {
            check_source(request, target, request.flag("stdin"), overlays.as_mut()).0
        });
        if !request.flag("stdin") {
            explain_shapes(request, target, &mut out);
        }
        if out.result["ok"] == true && !request.flag("stdin") {
            out.next.extend(unchecked(&request.cwd.join(target)));
        }
        return out;
    }
    let mut out = check_source(request, target, request.flag("stdin"), overlays.as_mut()).0;
    if !request.flag("stdin") && overlays.is_none() {
        explain_shapes(request, target, &mut out);
    }
    out
}

/// Editor declarations cover all platform arms. Compare them with the same
/// output as `contract types`, since a single host can omit some signatures.
pub(super) fn declaration_notice(root: &Path, strict: bool, out: &mut Outcome) {
    if !root.join("app.ts").is_file() {
        return;
    }
    let Ok(root) = root.canonicalize() else {
        return;
    };
    let Ok(source) = admit::read_entry(&root) else {
        return;
    };
    let entry = Path::new("app.ts");
    match exact_js_ts_build::contract_types::Imports::read(entry, &source).for_runtime() {
        Ok(imports) if imports.is_empty() => return,
        Err(why) => {
            // A host without the TypeScript tools may have skipped the compiler.
            if out
                .findings
                .iter()
                .any(|d| d.severity == exact_diag::Severity::Error)
            {
                return;
            }
            out.findings.push(Diagnostic::new(ids::CHECK_FINDING, why));
            if out.result.get("ok").is_some() {
                out.result["ok"] = json!(false);
                out.result["errors"] = json!(1);
                out.text.clear();
            }
            return;
        }
        // The build does not read the editor's copy, and `--strict` fails on a warning.
        Ok(_) if strict => return,
        _ => {}
    }
    let path = root.join("app.contract.d.ts");
    let state = match path.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => "missing",
        Ok(file) if file.is_file() => {
            let Ok((_, current)) =
                contract::build_command::compile_for_types(&root.join("app.contract"), |_, _| {})
            else {
                return;
            };
            if file.len() == current.len() as u64
                && std::fs::read(path).is_ok_and(|b| b == current.as_bytes())
            {
                return;
            }
            "out of date"
        }
        _ => return,
    };
    out.findings.push(Diagnostic::new(ids::CHECK_WARNING, format!(
        "app.contract.d.ts is {state}. Run `contract types app.contract -o app.contract.d.ts` in the app folder to update the types your editor uses."
    )));
}

fn explain_shapes(request: &Request, target: &str, out: &mut Outcome) {
    let entry = request.cwd.join(target);
    if entry.ends_with("app.contract") {
        let app = entry.parent().unwrap_or(&request.cwd);
        declaration_notice(app, request.flag("strict"), out);
    }
    if shapes::explain(&request.cwd, &entry, request.host, &mut out.findings) {
        let error = |d: &&Diagnostic| d.severity == exact_diag::Severity::Error;
        out.result["errors"] = json!(out.findings.iter().filter(error).count());
        out.text.clear();
    }
}

/// The hosts that a check of the app at `path` without a host left out, and the command for one.
fn unchecked(path: &Path) -> Option<Next> {
    if path.file_name()? != "app.contract" {
        return None;
    }
    let checked = hosts(&contract::Manifest::read(path.parent()?).ok()?);
    let left = HOSTS.into_iter().filter(|host| !checked.contains(host));
    let left: Vec<_> = left.collect();
    let next = left.iter().find(|host| **host == "web").or(left.first())?;
    Some(Next {
        argv: ["exact", "check", next].map(String::from).into(),
        why: format!(
            "Not checked: {}. Check each one that the app is for. {CHECK_TOO}",
            left.join(", ")
        ),
        applicability: Applicability::None,
    })
}

const CHECK_TOO: &str =
    "To include one in `exact check`, name it in app.json, as in `\"host\": {\"web\": {}}`.";
const HOSTS: [&str; 7] = ["ios", "macos", "android", "web", "linux", "windows", "tvos"];

/// The hosts that a check without a host includes.
fn hosts(manifest: &contract::Manifest) -> Vec<&'static str> {
    let named = |host: &&str| manifest.json["host"][*host].is_object();
    let mut hosts: Vec<_> = HOSTS.into_iter().filter(named).collect();
    if hosts.is_empty()
        && (!manifest.data_actor().is_empty()
            || manifest.frame_health_core()
            || manifest.json.get("controls").is_some()
            || manifest.json["share_target"]["claim"] == "acknowledged"
            || manifest.json["share_target"].get("handle").is_some())
    {
        hosts.push("ios");
    }
    hosts
}

/// Check `target` for no host and for each host that `app.json` names, or for `only` if it is
/// one of those hosts. Each target can select different imports and providers. Read the editor
/// buffer once and give every target its own compilation of the same text.
pub(super) fn configured(
    request: &Request,
    target: &str,
    stdin: bool,
    only: Option<&str>,
) -> Option<Outcome> {
    let path = request.cwd.join(target);
    if path.file_name()? != "app.contract" {
        return None;
    }
    let mut hosts = hosts(&contract::Manifest::read(path.parent()?).ok()?);
    hosts.retain(|&host| only.is_none_or(|only| only == host));
    if hosts.is_empty() {
        return None;
    }
    let buffer = match stdin.then(check_stdin).transpose() {
        Ok(text) => text,
        Err(out) => return Some(out),
    };
    let run = |host| {
        let mut check = request.clone();
        check.verb = "check";
        check.host = host;
        let mut overlay = buffer.as_ref().map(|text| {
            let mut session = contract::CompileSession::new();
            session.set_contract_overlay(&path, text.as_str());
            session
        });
        check_source(&check, target, false, overlay.as_mut()).0
    };
    Some(match only {
        Some(_) => run(Some(hosts[0])),
        None => for_hosts(&hosts, run),
    })
}

pub(super) fn for_hosts(
    hosts: &[&'static str],
    mut run: impl FnMut(Option<&'static str>) -> Outcome,
) -> Outcome {
    let mut out = run(None);
    let common = out.findings.len();
    let mut found: Vec<(Diagnostic, Vec<&str>)> = Vec::new();
    for &host in hosts {
        for d in run(Some(host)).findings {
            // The web publisher reports an undescribed element in words of its own.
            let said = |o: &Diagnostic| {
                undescribed(o) && o.range == d.range && o.message.contains(&d.message)
            };
            if out.findings.iter().any(|o| *o == d || said(o)) {
                continue;
            }
            match found.iter_mut().find(|(other, _)| *other == d) {
                Some((_, named)) if named.contains(&host) => {}
                Some((_, named)) => named.push(host),
                None => found.push((d, vec![host])),
            }
        }
    }
    if !found.is_empty() {
        let own = found.into_iter().map(|(mut d, named)| {
            d.message = format!("[{}] {}", named.join(", "), d.message);
            d
        });
        let own: Vec<_> = own.collect();
        out.findings.extend(own);
        if common == 0 {
            out.text.clear();
        }
        let errors = out
            .findings
            .iter()
            .filter(|d| d.severity == exact_diag::Severity::Error)
            .count();
        out.result["errors"] = json!(errors);
        out.result["ok"] = json!(errors == 0);
    }
    out
}

/// Apple development packs and Android host packs can bypass source admission.
/// Check the provider after option validation and before resolving the pack.
pub(super) fn browser_refusal(
    request: &Request,
    manifest: Option<&contract::Manifest>,
) -> Option<Outcome> {
    if !manifest?.lists_package(exact_module_schema::local::browser::PACKAGE_ID) {
        return None;
    }
    let target = "app.contract";
    let path = request.cwd.join(target);
    let mut report = contract::check_path(&path);
    let (checked, _) = check_report(request, target, path, &mut Default::default(), &mut report);
    // Target compilation also checks for unused packages. Only a target refusal
    // takes precedence over a missing host or signing prerequisite.
    let apple_plan = request.host != Some("android") && request.flag("plan");
    if !apple_plan
        && !report.ok
        && !report
            .diagnostics
            .iter()
            .any(|d| d.error.id == "contract-module-target-unsupported")
    {
        return None;
    }
    (exact_op::Verdict::of(&checked.findings, request.flag("strict")) != exact_op::Verdict::Pass)
        .then(|| Outcome::refused(checked.findings))
}

pub(super) fn icon_warning(
    manifest: &contract::Manifest,
    app_dir: &Path,
    system: &str,
) -> Option<Diagnostic> {
    manifest.json["icons"].get(0)?;
    // Each host accepts either purpose. Its check reports an unreadable PNG.
    let (kind, found) = match system {
        "Windows" => {
            let icon = manifest.square_png_icon(app_dir);
            ("square PNG", icon.map(|icon| icon.is_some()))
        }
        _ => {
            let icon = manifest.png_icon(app_dir, "any");
            ("PNG", icon.map(|icon| icon.is_some()))
        }
    };
    if found != Ok(false) {
        return None;
    }
    let message = format!("{system} will show its default app icon. Add a {kind} with purpose `any` or `maskable` to `icons` in app.json.");
    Some(Diagnostic::new(ids::CHECK_WARNING, message).actual("icons"))
}

/// Android and iOS release builds already run the full target check.
/// Other packagers need a Contract check only for a candidate grant.
pub(super) fn build_grant_warning(request: &Request) -> Option<Diagnostic> {
    if matches!(request.host, Some("android" | "windows"))
        || (request.host == Some("ios") && request.flag("release"))
        || request.string("store-input").is_some()
        || request.string("expect").is_some()
    {
        return None;
    }
    let source = admit::read_entry(&request.cwd).ok()?;
    let export = exact_js_ts_build::check_app_grants(&source).ok()??;
    if export.fetch.is_empty() {
        return None;
    }
    let report = contract::check_path(&request.cwd.join("app.contract"));
    let warning = report
        .diagnostics
        .iter()
        .find(|d| d.error.id == "grant-stateless-fetch")?;
    let range = Range::in_text("app.ts", &source, export.range.start, export.range.end);
    Some(compiler_diagnostic(ids::CHECK_WARNING, &warning.error).range(range))
}

/// The warnings of a development build for iOS, which skips the target check. They need the iOS
/// source selection to see its arrangements.
pub(super) fn build_source_warnings(request: &Request) -> Vec<Diagnostic> {
    let checks = request.host != Some("ios")
        || request.flag("release")
        || request.string("store-input").is_some()
        || request.string("expect").is_some();
    if checks {
        return Vec::new();
    }
    let mut check = request.clone();
    check.flags.insert("strict", false);
    let (mut out, _) = check_source(&check, "app.contract", false, None);
    (out.findings).retain(|d| d.actual.as_deref() == Some("[analyze-arranged-panes]"));
    out.findings
}

/// Whether the compiler refuses an image or a dialog here that nothing describes.
fn undescribed(d: &Diagnostic) -> bool {
    let id = d.actual.as_deref().unwrap_or_default();
    contract_lower::undescribed(id.trim_matches(['[', ']'])).is_some()
}

fn compiler_diagnostic(id: Id, err: &contract::CompileError) -> Diagnostic {
    if let Some(d) = err.budget_diagnostic() {
        return d;
    }
    if id == ids::CHECK_FINDING || id == ids::CHECK_WARNING {
        Diagnostic::new(id, format!("[{}] {}", err.id, err.message)).actual(format!("[{}]", err.id))
    } else {
        Diagnostic::new(id, err.message.clone())
    }
}

/// Share the source index across findings for one file.
pub(super) fn located<'a>(
    file: &str,
    text: &'a str,
) -> impl FnMut(&contract::CompileError) -> Diagnostic + 'a {
    let mut locate = contract::edits::diagnostic_ranges(file.into(), text);
    move |err| {
        let mut diag = compiler_diagnostic(ids::CHECK_FINDING, err);
        diag.range = locate(err.span);
        diag
    }
}

/// A missing compiler must not suppress later source checks or change their verdict.
pub(super) fn check_source(
    request: &Request,
    target: &str,
    stdin: bool,
    overlays: Option<&mut contract::CompileSession>,
) -> (Outcome, Option<Diagnostic>) {
    if request.host == Some("linux") && request.flags.get("release") == Some(&true) {
        if let Some(error) = super::linux::platform_refusal() {
            return (Outcome::refused(vec![error]), None);
        }
    }
    let path = request.cwd.join(target);
    let read_stdin = stdin && overlays.is_none();
    let mut empty = contract::CompileSession::new();
    let session = overlays.unwrap_or(&mut empty);
    let source = if read_stdin {
        match check_stdin() {
            Ok(s) => Some(s),
            Err(out) => return (out, None),
        }
    } else {
        session
            .contract_overlay(&path)
            .map(str::to_owned)
            .or_else(|| std::fs::read_to_string(&path).ok())
    };
    let check = |session: &mut contract::CompileSession| {
        // An embedded caller cannot set the compiler's process-wide option for one request.
        let local =
            request.flags.get("progress") == Some(&true) && !contract_syntax::progress::asked();
        let compiling = local.then(|| contract_syntax::progress::phase_for(true, "compile", || []));
        let mut report = match &source {
            Some(text) => session.check_path_source_for_target(&path, text, request.host),
            None => contract::check_path(&path),
        };
        if let Some(phase) = compiling {
            phase.end(|| [("errors", report.error_count())]);
        }
        check_report(request, target, path.clone(), session, &mut report)
    };
    session.took_whole = false;
    let mut checked = check(session);
    // A host that takes the whole program can refuse a line that it never runs. The fault is then
    // what kept it from leaving out the arms of other platforms.
    if session.took_whole && checked.0.result["ok"] == false {
        session.refuse_whole = true;
        checked = check(session);
        session.refuse_whole = false;
    }
    checked
}

fn check_web(
    request: &Request,
    path: &Path,
    session: &mut contract::CompileSession,
    mut jobs: exact_static_web::CheckJobs,
) -> Vec<Diagnostic> {
    jobs.limit = request
        .args
        .get("jobs")
        .and_then(|_| request.integer("jobs"))
        .and_then(|n| usize::try_from(n).ok())
        .and_then(std::num::NonZeroUsize::new);
    jobs.progress = request.flags.get("progress") == Some(&true);
    let line = line::terminal(request, std::io::stderr().is_terminal());
    jobs.listen = line.as_ref().map(line::Line::listen);
    let mut findings = exact_static_web::check_session_with_jobs(path, session, &jobs);
    drop(line);
    if request.flag("strict") {
        findings.retain(|d| {
            d.id != ids::CHECK_WARNING.name || d.actual.as_deref() != Some(exact_plan::FRAMES)
        });
    }
    findings
}

// An app can include hostless tests. Only check the selected test file
// or a case that explicitly asks for this host.
fn test_steps(
    text: &str,
    root: &Path,
    target: &str,
    host: Option<&str>,
) -> (bool, Vec<(contract_syntax::Span, String)>) {
    let host_step = host.is_some()
        && (text.contains("burst")
            || text.contains("fail")
            || text.contains("capture")
            || (text.contains("call") && text.contains("tool"))
            || (text.contains("socket") && text.contains("convex"))
            || (text.contains("drag") && text.contains("release")));
    if !host_step && !text.contains("stored") {
        return (false, vec![]);
    }
    let Some(file) = contract_syntax::parse_source_partial(text, 0)
        .map_or_else(|partial| partial.file.map(|file| *file), Some)
    else {
        return (false, vec![]);
    };
    let tests_only = file.components.is_empty() || target.ends_with(".test.contract");
    let selected = file.tests.iter().filter(|t| match host {
        None => true,
        Some(_) if t.hosts.is_empty() => tests_only,
        Some(host) => t.hosts.iter().any(|h| h == host),
    });
    if selected.clone().next().is_none() {
        return (false, vec![]);
    }
    let steps = file.launch.iter().chain(selected.flat_map(|t| &t.steps));
    let steps = steps.flat_map(|step| match host {
        None => step.flat(),
        Some(host) => step.flat_on(host),
    });
    if host.is_none() && !steps.clone().any(|s| s.secret_step().is_some()) {
        return (false, vec![]);
    }
    let errors = match host {
        None => contract::check_test_secrets(root, steps),
        Some(host) => steps
            .filter_map(|step| Some((step.span(), step.host_refusal(host)?)))
            .collect(),
    };
    (tests_only, errors)
}

#[cfg(test)]
#[path = "check_tests.rs"]
mod tests;
