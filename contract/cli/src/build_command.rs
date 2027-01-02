//! The build CLI's human and structured diagnostics. @ref LLP 1035.005 D2.

use crate::build_advice::{compile_in, Purpose};
use crate::{cost_path, publication::write_output, request_costs};
use contract_syntax::progress;
use exact_plan::collection::CollectionPlan;
use std::{path::Path, process::ExitCode};

macro_rules! println {
    ($($arg:tt)*) => { print_stdout(format_args!("{}\n", format_args!($($arg)*))) };
}

mod ts;

/// How to call `contract build`.
pub const USAGE: &str = "usage: contract build <file.contract> [--stdin | --stdin-as <used.contract>] [-o <file.plan>] [--json] [--errors-only] [--progress] [--costs <file>] [--max-sites <n>] [--max-memory <size>] [--map | --map-detail (requires -o)] [--entry <kind> (requires -o; no map, --costs or --stdin)] [--surface terminal (no --entry)] [--dev [--skip-typecheck]] [--dep-root <dir>] [--target <ios|macos|tvos|android|web|linux|windows>]";
/// How to call `contract preflight`.
pub const PREFLIGHT_USAGE: &str = "contract preflight <app-directory> [--target <ios|macos|tvos|android|web|linux|windows>] [--json]";

/// Runs `contract preflight` with the arguments after its name.
pub fn preflight(args: &[String]) -> ExitCode {
    let Some((app, flags)) = args.split_first() else {
        eprintln!("usage: {PREFLIGHT_USAGE}");
        return ExitCode::from(2);
    };
    if matches!(app.as_str(), "--help" | "-h") && flags.is_empty() {
        println!("usage: {PREFLIGHT_USAGE}");
        return ExitCode::SUCCESS;
    }
    let (mut json, mut target) = (false, None);
    let mut flags = flags.iter().map(String::as_str);
    while let Some(flag) = flags.next() {
        match flag {
            "--json" if !json => json = true,
            "--target" if target.is_none() => {
                target = flags
                    .next()
                    .filter(|target| crate::MODULE_TARGETS.contains(target));
                if target.is_none() {
                    eprintln!("usage: {PREFLIGHT_USAGE}");
                    return ExitCode::from(2);
                }
            }
            _ => {
                eprintln!("usage: {PREFLIGHT_USAGE}");
                return ExitCode::from(2);
            }
        }
    }
    match crate::preflight(Path::new(app), target) {
        Ok(()) => {
            println!(
                "{}",
                if json {
                    "[]"
                } else {
                    "Package preflight passed."
                }
            );
            ExitCode::SUCCESS
        }
        Err(errors) => report_preflight(&errors, json),
    }
}

fn report_preflight(errors: &[crate::PreflightDiagnostic], json: bool) -> ExitCode {
    if json {
        let rows: Vec<_> = errors
            .iter()
            .map(crate::PreflightDiagnostic::to_json)
            .collect();
        println!("{}", serde_json::Value::Array(rows));
    } else {
        for error in errors {
            let location = error.source_span().map(|span| format!(":{span}"));
            eprintln!(
                "{}{} [{}] {}",
                error.file.display(),
                location.as_deref().unwrap_or(&error.pointer),
                error.code,
                error.remedy
            );
        }
    }
    ExitCode::from(1)
}

/// Prints to standard output. A reader that closed it ends the program without an error.
pub fn print_stdout(args: std::fmt::Arguments<'_>) {
    use std::io::Write as _;

    let result = {
        let mut out = std::io::stdout().lock();
        out.write_fmt(args).and_then(|()| out.flush())
    };
    if let Err(error) = result {
        if error.kind() == std::io::ErrorKind::BrokenPipe {
            std::process::exit(0);
        }
        eprintln!("contract: stdout: {error}");
        std::process::exit(1);
    }
}

/// A game's surface-argument findings on stderr, as warnings: the
/// declaration is the last GPU build's, which a bake rewrites and checks.
pub fn surface_warnings(surfaces: &crate::SurfaceFindings) {
    for finding in &surfaces.findings {
        eprintln!("{}", warning(finding.clone()));
    }
    if let (false, Some(newer)) = (surfaces.findings.is_empty(), &surfaces.newer) {
        let stale = crate::CompileError {
            pass: "warning",
            id: "surface-declaration-stale".into(),
            message: ".shells/surfaces.json is older than this file: it names the arguments of the game's last GPU build; a web or native build rewrites it".into(),
            span: contract_syntax::Span::at(1, 1, 1, 0),
            file: Some(newer.as_path().into()),
            related: Box::new([]),
        };
        eprintln!("{stale}");
    }
}

/// `finding` as a warning, which prints as a lowering warning does
/// (`file:line:col warning [id] message`).
pub fn warning(finding: crate::CompileError) -> crate::CompileError {
    crate::CompileError {
        pass: "warning",
        ..finding
    }
}

enum Map {
    Source,
    Detail,
}

struct Options<'a> {
    input: &'a str,
    output: Option<&'a str>,
    json: bool,
    errors_only: bool,
    progress: bool,
    limits: crate::budget::Limits,
    costs: Option<&'a str>,
    map: Option<Map>,
    /// The file's text is stdin's, read as if saved at `input` (an editor's
    /// unsaved buffer): its `use` lines and diagnostics name that path.
    stdin: bool,
    /// `--stdin-as`: stdin's text is instead read as if saved at this file,
    /// one the input uses (the unsaved buffer of a file built with its app).
    stdin_as: Option<&'a str>,
    /// Select a widget, activity or watch plan declared in `app.json`.
    entry: Option<&'a str>,
    /// `--surface terminal`: the terminal's lowering of a GUI source, for
    /// measuring it on the terminal host (LLP 1121 stage 11 C), which runs
    /// only a terminal plan (LLP 1101.003 D9).
    profile: contract_lower::Profile,
    /// `--dev`: development build mode; required to allow `--skip-typecheck`.
    dev: bool,
    skip_typecheck: bool,
    dep_root: Option<&'a str>,
    /// `--target`: check reached first-party modules against this target's support matrix.
    target: Option<&'a str>,
}

fn options(args: &[String]) -> Option<Options<'_>> {
    let (mut input, mut output, mut json, mut map, mut entry) = (None, None, false, None, None);
    let (mut errors_only, mut stdin, mut profile, mut target) = (false, false, None, None);
    let (mut stdin_as, mut dev, mut skip_typecheck, mut dep_root) = (None, false, false, None);
    let mut limits = crate::budget::Limits::default();
    let mut progress = false;
    let mut costs = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--json" if !json => json = true,
            "--errors-only" if !errors_only => errors_only = true,
            "--map" if map.is_none() => map = Some(Map::Source),
            "--map-detail" if map.is_none() => map = Some(Map::Detail),
            "--max-sites" | "--max-memory" => limits.set(&arg[2..], args.next()?).ok()?,
            "--progress" if !progress => progress = true,
            "--costs" if costs.is_none() => {
                costs =
                    Some(args.next()?.as_str()).filter(|s| !s.is_empty() && !s.starts_with('-'));
                costs?;
            }
            "--stdin" if !stdin => stdin = true,
            "--dev" if !dev => dev = true,
            "--skip-typecheck" if !skip_typecheck => skip_typecheck = true,
            "--dep-root" if dep_root.is_none() => {
                dep_root = Some(args.next()?.as_str());
                if dep_root?.starts_with('-') {
                    return None;
                }
            }
            "--stdin-as" if !stdin => {
                stdin = true;
                stdin_as = Some(args.next()?.as_str());
                if stdin_as?.starts_with('-') {
                    return None;
                }
            }
            "-o" if output.is_none() => {
                output = Some(args.next()?.as_str());
                if output?.starts_with('-') {
                    return None;
                }
            }
            "--entry" if entry.is_none() => {
                entry = Some(args.next()?.as_str());
                if entry?.starts_with('-') {
                    return None;
                }
            }
            "--surface" if profile.is_none() => {
                profile = Some(match args.next()?.as_str() {
                    "gui" => contract_lower::Profile::Web,
                    "terminal" => contract_lower::Profile::Terminal,
                    _ => return None,
                });
            }
            "--target" if target.is_none() => {
                target = Some(args.next()?.as_str()).filter(|t| crate::MODULE_TARGETS.contains(t));
                target?;
            }
            name if !name.starts_with('-') && input.is_none() => input = Some(name),
            _ => return None,
        }
    }
    // The build exports a source map only for the app plan; release builds always type-check.
    if (map.is_some() || entry.is_some()) && output.is_none()
        || (map.is_some() || costs.is_some() || stdin || profile.is_some()) && entry.is_some()
        || (skip_typecheck && !dev)
    {
        return None;
    }
    Some(Options {
        input: input?,
        output,
        json,
        errors_only,
        progress,
        limits,
        costs,
        map,
        stdin,
        stdin_as,
        entry,
        profile: profile.unwrap_or_default(),
        dev,
        skip_typecheck,
        dep_root,
        target,
    })
}

fn parent(path: &Path) -> &Path {
    path.parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

fn build_entry(options: &Options, kind: &str, output: &str) -> ExitCode {
    let (input, json) = (options.input, options.json);
    let dir = parent(Path::new(input));
    let session = crate::CompileSession::new();
    let (manifest, entries) =
        match crate::snapshot::compile_entries_for_build(dir, kind, options.target) {
            Ok((manifest, Ok(entries))) => (manifest, entries),
            Ok((_, Err(errors))) => return report_all(&session, &errors, &[], json, 1),
            Err(errors) => return report_preflight(&errors, json),
        };
    let Some(entry) = entries.get(kind) else {
        let message = format!(
            "app.json declares no entry `{kind}`. Choose a declared entry from {:?} or add it to app.json.",
            entries.keys().collect::<Vec<_>>()
        );
        return report(
            &error("contract-build-entry", message, Some(input)),
            json,
            1,
        );
    };
    let module = dir.join("app.ts");
    // Only a widget has a refresh function. An activity renders supplied state.
    if matches!(entry.declaration, crate::snapshot::Declaration::Widget(_)) && module.exists() {
        return report(
            &error(
                "contract-typescript-unsupported",
                format!("The {kind} entry does not support TypeScript data modules. Build the main app without `--entry` to use `app.ts`."),
                module.to_str(),
            ),
            json,
            1,
        );
    }
    let warnings = if options.errors_only {
        Vec::new()
    } else {
        crate::snapshot::entry_build_warnings(dir, &manifest, kind, entry)
    };
    let phase = progress::phase("encode", || [("nodes", entry.plan.nodes.len())]);
    let bytes = entry.plan.encode();
    let output_path = Path::new(output);
    let admission_path = crate::package_admission_path(output_path);
    if let Err(error) = crate::publish_plan(
        output_path,
        &bytes,
        [(
            admission_path.as_path(),
            entry.admission.as_deref().map(str::as_bytes),
        )],
    ) {
        return report(&error, json, 1);
    }
    phase.end(|| [("plan_bytes", bytes.len())]);
    if json {
        return report_all(&session, &[], &warnings, true, 0);
    }
    println!(
        "{input}: entry {kind}, {} nodes, {} bytes",
        entry.plan.nodes.len(),
        bytes.len()
    );
    print_warnings(&session, &warnings);
    ExitCode::SUCCESS
}

fn error(id: &str, message: String, file: Option<&str>) -> crate::CompileError {
    crate::CompileError {
        pass: "cli",
        id: id.into(),
        message,
        span: contract_syntax::Span::default(),
        file: file.map(|file| Path::new(file).into()),
        related: Box::new([]),
    }
}

fn report(error: &crate::CompileError, json: bool, code: u8) -> ExitCode {
    let session = crate::CompileSession::new();
    report_all(&session, std::slice::from_ref(error), &[], json, code)
}

/// Every diagnostic, the refusals and then the warnings (LLP 1116 D6): one
/// JSON array, or each on its own lines.
fn report_all(
    session: &crate::CompileSession,
    errors: &[crate::CompileError],
    warnings: &[crate::CompileError],
    json: bool,
    code: u8,
) -> ExitCode {
    if json {
        let all: Vec<String> = errors.iter().chain(warnings).map(|e| e.to_json()).collect();
        println!("[{}]", all.join(","));
    } else {
        print_errors(session, errors);
        print_warnings(session, warnings);
    }
    ExitCode::from(code)
}

fn print_errors(session: &crate::CompileSession, errors: &[crate::CompileError]) {
    for error in errors {
        eprintln!("{error}{}", session.excerpt(error));
    }
}

/// The warnings as text, in their rank's order (`crate::warning_rank`),
/// one with several places once, with the SF Symbols only the web draws blank in one line
/// (`crate::web_only_line`), and the literal colours that stay one in
/// dark mode in one line past one (`warning_rank::one_scheme_line`).
fn print_warnings(session: &crate::CompileSession, warnings: &[crate::CompileError]) {
    use contract_lower::warning_rank::{one_scheme_close, one_scheme_line, one_scheme_site};
    let (web, rest): (Vec<_>, Vec<_>) = warnings.iter().partition(|w| crate::web_only(w));
    let sites: Vec<String> = rest
        .iter()
        .filter(|w| one_scheme_site(&w.id, &w.message))
        .map(|w| w.to_string())
        .collect();
    let close = rest.iter().find(|w| one_scheme_close(&w.id, &w.message));
    let one = match close {
        Some(close) if sites.len() > 1 => Some(one_scheme_line(&close.to_string(), &sites)),
        _ => None,
    };
    let mut said = false;
    for places in rest.chunk_by(|a, b| a.same(b)) {
        let warning = places[0];
        if let Some(line) = one.as_ref().filter(|_| {
            one_scheme_site(&warning.id, &warning.message)
                || one_scheme_close(&warning.id, &warning.message)
        }) {
            if !said {
                eprintln!("{line}{}", session.excerpt(warning));
                said = true;
            }
            continue;
        }
        eprintln!("{}", session.said(places));
    }
    if let Some(first) = web.first() {
        eprintln!("{}", crate::web_only_line(&first.to_string(), web.len()));
    }
}

fn declaration_text(plan: &exact_plan::Plan, map: &crate::SourceMap) -> Result<String, String> {
    map.publication_declarations(plan, true, false)
        .map(|d| d.expect("requested TypeScript declarations").text)
}

/// Compile all the platform arms whose signatures `contract types` exports.
pub fn compile_for_types(
    path: &Path,
    advise: impl FnOnce(Option<crate::SurfaceFindings>, Vec<crate::CompileError>),
) -> Result<(exact_plan::Plan, String), String> {
    let mut cx = crate::cx::CompileCx::empty();
    let advised = compile_in(
        &mut cx,
        path,
        true,
        contract_lower::Profile::Web,
        Purpose::Types,
    )
    .expect("declarations have no package preflight");
    advise(advised.surfaces.ok(), advised.clocks);
    let (plan, map) = advised
        .compiled
        .0
        .map_err(|mut all| all.swap_remove(0).to_string())?;
    declaration_text(&plan, &map.expect("requested source map"))
        .map(|text| (plan, text))
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// Runs `contract build` with the arguments after its name.
pub fn run(args: &[String]) -> ExitCode {
    if matches!(args, [flag] if flag == "--help" || flag == "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let Some(options) = options(args) else {
        return report(
            &error("contract-build-usage", USAGE.into(), None),
            args.iter().any(|arg| arg == "--json"),
            2,
        );
    };
    if let Some(path) = options.costs {
        if let Some(out) = options.output {
            let plan = Path::new(out);
            let paths = [
                plan.to_owned(),
                format!("{out}.map.json").into(),
                crate::package_admission_path(plan),
                plan.with_extension("collection"),
            ];
            if paths.iter().any(|p| cost_path(p) == cost_path(path)) {
                return report(
                    &error(
                        "contract-output-write",
                        "Choose a --costs file separate from the plan and its sidecars.".into(),
                        Some(path),
                    ),
                    options.json,
                    1,
                );
            }
        }
        request_costs(path);
    }
    options.limits.request();
    if options.progress {
        progress::ask();
    }
    if let (Some(kind), Some(output)) = (options.entry, options.output) {
        return build_entry(&options, kind, output);
    }
    let mut session = crate::CompileSession::new();
    if !options.stdin {
        return build(&mut session, &options);
    }
    let mut text = String::new();
    if let Err(cause) = std::io::Read::read_to_string(&mut std::io::stdin(), &mut text) {
        let message = format!("stdin: {cause}");
        return report(
            &error("contract-build-stdin", message, Some(options.input)),
            options.json,
            1,
        );
    }
    let held = options.stdin_as.unwrap_or(options.input);
    session.set_contract_overlay(held, text);
    build(&mut session, &options)
}

fn build(session: &mut crate::CompileSession, options: &Options) -> ExitCode {
    let &Options {
        input,
        output,
        json,
        errors_only,
        stdin,
        profile,
        target,
        ..
    } = options;
    if let Err(errors) = crate::lowered::costs::begin() {
        return report_all(session, &errors, &[], json, 1);
    }
    let declaration = format!("{input}.d.ts");
    let refresh_local = !stdin && Path::new(&declaration).is_file();
    let mut local = None;
    let mut capture = |plan: &exact_plan::Plan, map: &crate::SourceMap| {
        local = Some(declaration_text(plan, map));
    };
    let purpose = Purpose::Build(target, refresh_local.then_some(&mut capture));
    // A game's surface arguments are checked apart: against a declaration older than the
    // game's Rust they are warnings, never hiding the compile's own refusals.
    let advised =
        match session.with_cx(|cx| compile_in(cx, Path::new(input), true, profile, purpose)) {
            Ok(advised) => advised,
            Err(errors) => return report_preflight(&errors, json),
        };
    let crate::Advised {
        compiled: (compiled, mut warnings),
        surfaces,
        clocks,
        declaration: kept,
    } = advised;
    let refused = match &surfaces {
        Ok(s) if s.newer.is_none() => s.findings.clone(),
        Ok(_) => Vec::new(),
        // An unreadable declaration; the compile reports unreadable sources.
        Err(all) => all
            .iter()
            .filter(|e| e.id == "analyze-surface-declaration")
            .cloned()
            .collect(),
    };
    let mut words = 0;
    if let Err(errors) = &compiled {
        // Undeclared `data-*` words lead `compiled` (`Refused::join`) and stay
        // outside `MAX_DIAGNOSTICS`, so text and JSON prepend them to what the
        // build reports once those words are declared.
        words = errors
            .iter()
            .take_while(|e| e.id == "bake-undeclared-data")
            .count();
        debug_assert!(errors[words..]
            .iter()
            .all(|e| e.id != "bake-undeclared-data"));
        if !json {
            print_errors(session, &errors[..words]);
        }
    }
    if !json && !errors_only {
        for finding in &clocks {
            eprintln!("{}", warning(finding.clone()));
        }
    }
    // Warnings never fail the build; they follow its refusals (LLP 1116 D6).
    if let Ok(s) = &surfaces {
        if s.newer.is_some() && !json && !errors_only {
            surface_warnings(s);
        }
    }
    // Under `--json` the advice above joins the array's warnings: stdout is
    // one JSON value and stderr stays empty.
    if json {
        let stale = surfaces.as_ref().ok().filter(|s| s.newer.is_some());
        warnings.extend(
            clocks
                .into_iter()
                .chain(stale.map(|s| s.findings.clone()).unwrap_or_default())
                .map(|e| crate::CompileError {
                    pass: "warning",
                    ..e
                }),
        );
    }
    if errors_only {
        warnings.clear();
    }
    let (mut plan, map) = match compiled {
        Ok(_) if !refused.is_empty() => {
            let errors = crate::cap_diagnostics(refused);
            return report_all(session, &errors, &warnings, json, 1);
        }
        Ok(compiled) => compiled,
        Err(mut errors) => {
            let leading: Vec<_> = errors.drain(..words).collect();
            errors.extend(refused);
            errors = crate::cap_diagnostics(errors);
            if json {
                let mut all = leading;
                all.extend(errors);
                return report_all(session, &all, &warnings, true, 1);
            }
            return report_all(session, &errors, &warnings, false, 1);
        }
    };
    if let Some(errors) = target.and_then(|target| {
        crate::check_plan_target(&plan, target, map.as_ref(), Path::new(input)).err()
    }) {
        return report_all(session, &errors, &warnings, json, 1);
    }
    // When app.ts exists beside the contract, type-check, bundle, and admit it
    // before touching declarations, the plan, or any bundle output (LLP 1207 D3).
    let dir = parent(Path::new(input));
    let module = dir.join("app.ts");
    let source_map = map.as_ref().expect("build captures its source map");
    let has_module = module.exists() && !source_map.omits_script(&plan);
    if let Some(host @ ("ios" | "macos" | "android")) = target {
        source_map.select_native_scroll_views(&mut plan, host, |_, _| ());
    }
    let collection = match kept
        .map(|declaration| CollectionPlan::encode(&plan, &[declaration]))
        .transpose()
    {
        Ok(envelope) => envelope,
        Err(why) => {
            let refusal = error("lower-collection-port", why.to_string(), Some(input));
            return report_all(session, &[refusal], &warnings, json, 1);
        }
    };
    let app_code_sources = if target == Some("android")
        && exact_library_build::file(dir, exact_library_build::Host::Android).is_some()
    {
        match exact_library_build::sources(dir, exact_library_build::Host::Android) {
            Ok(names) => names,
            Err(message) => {
                return report(&error("contract-app-code", message, Some(input)), json, 1)
            }
        }
    } else {
        Vec::new()
    };
    // The module and replay use the selected plan. The editor sees every platform arm.
    let local = match local.transpose() {
        Ok(text) => text,
        Err(message) => return report(&error("contract-types", message, Some(input)), json, 1),
    };
    let needed = has_module || refresh_local && local.is_none();
    let declarations = if needed || output.is_some() {
        match source_map.publication_declarations_excluding(&plan, needed, false, &app_code_sources)
        {
            Ok(mut types) => {
                if target == Some("android") {
                    if let Some(types) = &mut types {
                        source_map.declare_stream_reads(&plan, &mut types.text, true);
                    }
                }
                types
            }
            Err(message) => return report(&error("contract-types", message, Some(input)), json, 1),
        }
    } else {
        None
    };
    let built_ts = if has_module {
        let declarations = declarations.as_ref().expect("the module has declarations");
        let source_plan = declarations.widget_sources.as_ref().unwrap_or(&plan);
        let all_in_app_code = !app_code_sources.is_empty()
            && !exact_core_plan::app_source_names(source_plan)
                .any(|name| !app_code_sources.iter().any(|own| own == name));
        if all_in_app_code {
            None
        } else {
            let _phase = progress::phase("typescript", || []);
            match ts::build(
                options,
                source_plan,
                source_map,
                &module,
                &declarations.text,
                exact_core_plan::secret_header_names(&plan),
                &app_code_sources,
            ) {
                Ok(built) => Some(built),
                Err(refusal) => return report_all(session, &[refusal], &warnings, json, 1),
            }
        }
    } else {
        None
    };
    let refresh = local
        .as_ref()
        .or_else(|| declarations.as_ref().map(|d| &d.text))
        .filter(|types| {
            refresh_local && std::fs::read(&declaration).ok().as_deref() != Some(types.as_bytes())
        });
    let phase = progress::phase("encode", || [("nodes", plan.nodes.len())]);
    let bytes = plan.encode();
    let mut map_json = match options.map {
        Some(Map::Detail) => Some(source_map.detailed_plan_map(&plan, &bytes)),
        _ => crate::module_plan_map(&plan, &bytes, source_map, options.map.is_some()),
    };
    if target == Some("android") && output.is_some() {
        let paths: Vec<_> = source_map
            .bundled_svg_images()
            .filter(|p| p.starts_with("assets"))
            .collect();
        if !paths.is_empty() {
            let mut doc = map_json
                .as_deref()
                .map(|s| {
                    serde_json::from_str::<serde_json::Value>(s).expect("compiler map is JSON")
                })
                .unwrap_or_else(|| serde_json::json!({"digest": crate::plan_digest(&bytes)}));
            doc["svgImages"] = serde_json::json!(paths);
            map_json = Some(doc.to_string());
        }
    }
    let map_path = output.map(|output| format!("{output}.map.json"));
    let admission_path = output.map(|output| crate::package_admission_path(Path::new(output)));
    let admission_json = output.map(|_| {
        let declarations = declarations
            .as_ref()
            .filter(|declarations| declarations.replay);
        crate::saved_package_admission(
            &bytes,
            source_map,
            declarations.map(|types| types.text.clone()),
            source_map.surface_calls(&plan),
        )
    });
    if let Some(output) = output.map(Path::new) {
        let ts = built_ts
            .as_ref()
            .map(|built| built.outputs(parent(output)))
            .unwrap_or_default();
        let sidecars = map_path
            .as_deref()
            .map(Path::new)
            .zip(map_json.as_deref().map(str::as_bytes))
            .into_iter()
            .chain(
                admission_path
                    .as_deref()
                    .zip(admission_json.as_deref().map(str::as_bytes)),
            )
            .chain(refresh.map(|types| (Path::new(&declaration), types.as_bytes())))
            .map(|(path, bytes)| (path, Some(bytes)))
            .chain(ts.iter().map(|(path, bytes)| (path.as_path(), *bytes)));
        let envelope = (target == Some("android")).then(|| output.with_extension("collection"));
        let envelope = envelope
            .as_deref()
            .map(|path| (path, collection.as_deref()));
        let retire_map = map_path
            .as_deref()
            .filter(|_| target == Some("android") && map_json.is_none())
            .map(Path::new);
        if let Err(error) =
            crate::publication::publish(output, Some(&bytes), sidecars, envelope, retire_map)
        {
            return report(&error, json, 1);
        }
    } else {
        if let Some(types) = refresh {
            if let Err(error) = write_output(Path::new(&declaration), types.as_bytes()) {
                return report(&error, json, 1);
            }
        }
    }
    phase.end(|| [("plan_bytes", bytes.len())]);
    if refresh.is_some() && !json {
        eprintln!("{declaration}: regenerated, since a source's signature changed (the types app.ts imports)");
    }
    if json {
        // A complete JSON value even on success, the warnings its only
        // entries; no prose on either stream.
        return report_all(session, &[], &warnings, true, 0);
    } else {
        println!(
            "{input}: {} slots, {} derives, {} resources, {} actions, {} nodes, {} regions, {} bytes",
            plan.slots.len(),
            plan.derives.len(),
            plan.resources.len(),
            plan.actions.len(),
            plan.nodes.len(),
            plan.regions.len(),
            bytes.len()
        );
        if let Some(map) = &map {
            let code = map.component_code_costs(&plan);
            let top: Vec<_> = code
                .iter()
                .take(5)
                .map(|(name, instances, bytes)| {
                    format!(
                        "{name}: {bytes} B ({instances} instance{})",
                        if *instances == 1 { "" } else { "s" }
                    )
                })
                .collect();
            println!(
                "  own plan code by component (shared bodies counted per use): {}",
                top.join(", ")
            );
            let costs = map.component_costs();
            if !costs.is_empty() {
                let top: Vec<String> = costs
                    .iter()
                    .take(5)
                    .map(|(name, uses, nodes)| format!("{name} {nodes} ({uses}×)"))
                    .collect();
                println!(
                    "  nodes by component, inlined uses included: {}",
                    top.join(", ")
                );
            }
        }
        print_warnings(session, &warnings);
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod options_tests {
    use super::options;

    /// `exact dev` compiles a preview on a second thread, and lists the app's folder meanwhile.
    #[test]
    fn two_threads_replace_one_output_without_a_visible_temporary_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("costs.jsonl");
        let write = || {
            for _ in 0..300 {
                super::write_output(&path, b"{}").unwrap();
            }
        };
        let list = || {
            for _ in 0..300 {
                for entry in std::fs::read_dir(dir.path()).unwrap() {
                    let name = entry.unwrap().file_name().into_string().unwrap();
                    assert!(name == "costs.jsonl" || name.starts_with('.'), "{name}");
                }
            }
        };
        std::thread::scope(|scope| {
            scope.spawn(write);
            scope.spawn(write);
            scope.spawn(list);
        });
    }

    #[test]
    fn an_entry_takes_an_output_and_no_map() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(options(&args(&["a.contract", "--entry", "card", "-o", "card.plan"])).is_some());
        assert!(options(&args(&["a.contract", "--entry", "card"])).is_none());
        assert!(options(&args(&[
            "a.contract",
            "--entry",
            "card",
            "--map",
            "-o",
            "card.plan"
        ]))
        .is_none());
        assert!(options(&args(&["a.contract", "--skip-typecheck"])).is_none());
        assert!(options(&args(&["a.contract", "--dev", "--skip-typecheck"])).is_some());
    }
}
