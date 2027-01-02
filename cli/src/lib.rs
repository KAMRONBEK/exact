//! `exact`, the one command, generated from its operation table
//! (LLP 1172.025 A4, LLP 1172.010 E17).
//!
//! `tables/operations.toml` declares every verb. build.rs generates
//! [`table`] from it: the rows the parser reads and the handler each row
//! names. Help, schemas and the reference page are rendered from those rows.
//! Every command returns one [`exact_op::Envelope`].

pub mod build_why;
pub mod help;
pub mod parse;
pub mod render;
pub mod schema;
pub mod spec;
pub mod web_surfaces;

mod module_error;
mod ops;

pub use module_error::module_error;

/// The rows of `tables/operations.toml`, generated at build.
pub mod table {
    use crate::spec::{
        ArgKind, ArgSpec, Budget, Cancellation, FlagSpec, OpSpec, Progress, SideEffect, TargetSpec,
    };
    include!(concat!(env!("OUT_DIR"), "/table.rs"));
}

use std::ffi::OsString;
use std::io::Write;
use std::path::Path;
use std::time::Instant;

use exact_diag::{ids, Applicability, Diagnostic, Fix};
use exact_op::{Envelope, Outcome, Receipt};
use exact_toolchain::Use;
use serde_json::Value;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn install_parts(root: &Path, usage: Use, app: &Path) -> exact_toolchain::Result<()> {
    let core = exact_toolchain::manifest(root).map_err(|error| {
        let path = root.join("manifest.json");
        let fix = "For a source build, unset EXACT_TOOLCHAIN_ROOT.";
        let message = format!("Cannot use {} ({}). {fix}", path.display(), error.reason);
        exact_toolchain::Refusal::new("toolchain.invalid-root", message)
    })?;
    #[cfg(unix)]
    if usage == Use::Browser {
        let unset = "set CHROME to an installed Chrome or Chromium executable";
        let missing = |why: &str| exact_toolchain::Refusal::new("toolchain.browser-missing", why);
        let chrome = std::env::var_os("CHROME").ok_or_else(|| missing(unset))?;
        use std::os::unix::fs::PermissionsExt;
        let chrome = Path::new(&chrome);
        let executable = |path: &Path| {
            path.metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        };
        let found = if chrome.components().count() > 1 {
            executable(chrome)
        } else {
            std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
                .any(|dir| executable(&dir.join(chrome)))
        };
        if !found {
            let none = "CHROME names no executable; set it to an installed Chrome or Chromium";
            return Err(missing(none));
        }
    }
    exact_toolchain::install_core_parts(root, &core, usage, app)?;
    Ok(())
}

#[cfg(any(unix, windows))]
pub const APP_BUILDER: exact_session::cli::AppBuilder = exact_session::cli::AppBuilder {
    typescript: |input| {
        use exact_js_ts_build::{calls, PublicEnv};
        let env = PublicEnv::for_app(input.settings, input.api_bases.keys().cloned());
        // A session built here has no host, whether a person or a test drives it. An app on a
        // host gets its bytecode from that host's build.
        let kept = input.secrets.map(|names| calls::Reservations {
            auth: names.auth,
            headers: names.headers,
        });
        let direct = if input.direct {
            let inspected = exact_library_build::direct::inspect(
                input.app,
                exact_library_build::Host::Hostless,
            )?;
            Some(exact_js_ts_build::direct::DirectSurface {
                tables: inspected.tables,
                functions: inspected.functions,
            })
        } else {
            None
        };
        calls::compile_hostless_with_direct(
            input.app,
            input.declarations,
            input.sources,
            &env,
            kept.as_ref(),
            input.actor,
            direct.as_ref(),
        )
    },
    web: exact_static_web::test_sources_build,
};

pub fn grammar() -> parse::Grammar {
    parse::Grammar {
        ops: table::OPERATIONS,
        hosts: table::HOSTS,
        global_flags: table::GLOBAL_FLAGS,
    }
}

/// The row for a verb.
pub fn operation(verb: &str) -> Option<&'static spec::OpSpec> {
    table::OPERATIONS.iter().find(|o| o.verb == verb)
}

fn receipt(argv: Vec<String>, input: Value, started: Instant) -> Receipt {
    Receipt {
        tool: "exact".to_string(),
        version: VERSION.to_string(),
        argv,
        input,
        elapsed_ms: started.elapsed().as_millis() as u64,
    }
}

/// Runs a command line (the arguments after `exact`), reading relative paths
/// from `cwd`.
pub fn run(args: &[String], cwd: &Path) -> Envelope {
    let started = Instant::now();
    match parse::parse(&grammar(), args, cwd) {
        Ok((op, request)) => {
            let mut outcome = match undeclared_variant(op, &request) {
                Some(refusal) => Outcome::refused(vec![refusal]),
                None => (op.handler)(&request),
            };
            if matches!(op.verb, "build" | "dev") && request.host != Some("web") {
                let findings = outcome.findings.iter_mut();
                findings
                    .filter(|d| d.budget.is_none())
                    .for_each(contract::budget::from_host);
            }
            let strict = request.flag("strict");
            let host = request.host;
            let input = op.receipt_input(&request);
            let receipt = receipt(request.argv, input, started);
            let env = Envelope::new(Some(op.verb), outcome, receipt, strict);
            ops::feedback::record_cli_exit(cwd, op.verb, host, &env);
            env
        }
        Err(findings) => {
            let verb = parse::verb(&grammar(), args).map(|o| o.verb);
            let argv = parse::argv_with_exact(args);
            let strict = args.iter().any(|a| a == "--strict");
            Envelope::new(
                verb,
                Outcome::refused(findings),
                receipt(argv, Value::Null, started),
                strict,
            )
        }
    }
}

/// The app named by the command, if it has a manifest.
pub fn variant_manifest(request: &exact_op::Request) -> Option<std::path::PathBuf> {
    // Only these verbs have a path as their target.
    let place = match request.verb {
        "check" => request.string("stdin-as").or(request.target.as_deref()),
        "test" | "verify" => request.target.as_deref(),
        _ => None,
    };
    let start = request.cwd.join(place.unwrap_or("."));
    start
        .ancestors()
        .map(|dir| dir.join("app.json"))
        .find(|p| p.is_file())
}

/// Refuse before starting a build or attaching to a session.
fn undeclared_variant(op: &spec::OpSpec, request: &exact_op::Request) -> Option<Diagnostic> {
    let takes = op.args.iter().any(|arg| arg.name == "variant");
    let given = takes.then(|| request.string("variant")).flatten();
    let chosen = contract::variant();
    let name = given.or(chosen.as_deref())?;
    if request.args.get("bundle-id").is_some_and(Option::is_some) {
        let why = format!(
            "Omit --bundle-id with --variant. Set variants.{name}.idSuffix in app.json instead."
        );
        return Some(Diagnostic::new(ids::CLI_ARGUMENT_MALFORMED, why));
    }
    let check = op.verb == "check";
    let grammar = ["grammar-textmate", "grammar-treesitter"];
    if check && grammar.iter().any(|flag| request.flag(flag))
        || op.hosts.is_empty() && !op.side_effects.contains(&spec::SideEffect::Spawns)
    {
        return None;
    }
    let json = match variant_manifest(request) {
        Some(path) => serde_json::from_slice::<Value>(&std::fs::read(path).ok()?).ok()?,
        None if given.is_none() && !matches!(op.verb, "build" | "dev") => return None,
        None => Value::Null,
    };
    let message = exact_module_schema::local::variant::selected(&json["variants"], name).err()?;
    Some(
        Diagnostic::new(ids::CLI_ARGUMENT_MALFORMED, message)
            .lost("The command did not start.")
            .expected("a name declared in `variants` of app.json")
            .fix(Fix::command(
                "Read how to declare a variant",
                Applicability::None,
                ["exact", "help", "build"],
            )),
    )
}

/// A source location fit to print: a path inside the workspace as it is, and
/// any other only from its crate's directory on, so that no build machine's
/// directories appear in output.
pub fn public_location(file: &str) -> String {
    let path = Path::new(file);
    if !path.has_root() {
        return file.replace(std::path::MAIN_SEPARATOR, "/");
    }
    let parts: Vec<std::borrow::Cow<'_, str>> = path
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect();
    match parts.iter().rposition(|p| p == "src") {
        Some(at) if at >= 1 => parts[at - 1..].join("/"),
        _ => parts.last().map(|s| s.to_string()).unwrap_or_default(),
    }
}

/// The record of a panic in exact; `location` is `file:line:column`.
pub fn internal(payload: &str, location: Option<&str>) -> Diagnostic {
    let mut d = Diagnostic::new(ids::CLI_INTERNAL, format!("exact panicked: {payload}"))
        .lost("The command did not finish.")
        .fix(Fix::command(
            "Report this defect with the command and this output",
            Applicability::None,
            ["exact", "version", "--json"],
        ));
    if let Some(at) = location {
        d = d.actual(format!("a panic at {at}"));
    }
    d
}

/// The record of the panic a panic hook is given.
pub fn panic_record(info: &std::panic::PanicHookInfo) -> Diagnostic {
    let payload = info
        .payload()
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| info.payload().downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a panic without a message".to_string());
    let at = info
        .location()
        .map(|l| format!("{}:{}:{}", public_location(l.file()), l.line(), l.column()));
    internal(&payload, at.as_deref())
}

/// The record emitted when code signing is requested on a host without Apple codesign.
pub fn build_signing_unavailable(host: &str) -> Diagnostic {
    ops::release::signing_unavailable(host)
}

/// The record of output exact could not print: `stream` is stdout or
/// stderr, `error` what writing to it returned.
pub fn output_failed(stream: &str, error: &str) -> Diagnostic {
    Diagnostic::new(
        ids::CLI_OUTPUT_FAILED,
        format!("exact could not print its result on {stream}"),
    )
    .lost("The result was not printed whole; the command itself ran.")
    .expected(format!("{stream} to accept the result"))
    .actual(error.to_string())
    .fix(Fix::command(
        "Free the space, or send the output elsewhere, then run the command again",
        Applicability::None,
        ["exact", "help"],
    ))
}

/// [`run`], refusing each argument that is not UTF-8 by name. Both the
/// range and the receipt refer to the same redacted command line.
pub fn run_os(args: &[OsString], cwd: &Path) -> Envelope {
    let started = Instant::now();
    let words = os_words(args);
    if args.iter().all(|a| a.to_str().is_some()) {
        return run(&words, cwd);
    }
    let line = parse::CommandLine::new(&words);
    let refusals: Vec<Diagnostic> = args
        .iter()
        .enumerate()
        .filter(|(_, a)| a.to_str().is_none())
        .map(|(i, _)| {
            parse::refusal(
                ids::CLI_ARGUMENT_ENCODING,
                format!("argument {} is not UTF-8", i + 1),
                line.token(i + 1),
            )
            .expected("UTF-8 text")
            .actual(format!(
                "`{}`, each byte that is not UTF-8 shown as U+FFFD",
                line.argv[i + 1]
            ))
            .fix(Fix::command(
                "Give it in UTF-8, such as through a symbolic link with a UTF-8 name",
                Applicability::None,
                ["exact", "help"],
            ))
        })
        .collect();
    Envelope::new(
        None,
        Outcome::refused(refusals),
        receipt(line.argv, Value::Null, started),
        words.iter().any(|a| a == "--strict"),
    )
}

fn os_words(args: &[OsString]) -> Vec<String> {
    args.iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect()
}

/// Prints an envelope (as JSON under `--json`; for a terminal on `out` when
/// it passes and `err` when not) and returns the process's exit code. A
/// reader that has gone away (`exact help | head`) is not a failure of the
/// command; any other failure to print is an environment error, whose record
/// goes to `err`.
pub fn emit(envelope: &Envelope, json: bool, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let text = if json {
        let mut s = serde_json::to_string_pretty(envelope).expect("an envelope is JSON");
        s.push('\n');
        s
    } else {
        render::envelope(envelope)
    };
    let (stream, name): (&mut dyn Write, &str) = if json || envelope.exit_code == 0 {
        (out, "stdout")
    } else {
        (&mut *err, "stderr")
    };
    match stream
        .write_all(text.as_bytes())
        .and_then(|()| stream.flush())
    {
        Ok(()) => envelope.exit_code,
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => envelope.exit_code,
        Err(e) => {
            let failed = Envelope::new(
                envelope.verb.as_deref().and_then(operation).map(|o| o.verb),
                Outcome::refused(vec![output_failed(name, &e.to_string())]),
                envelope.receipt.clone(),
                false,
            );
            let _ = err
                .write_all(render::envelope(&failed).as_bytes())
                .and_then(|()| err.flush());
            failed.exit_code
        }
    }
}

fn emit_std(envelope: &Envelope, json: bool) -> i32 {
    emit(
        envelope,
        json,
        &mut std::io::stdout().lock(),
        &mut std::io::stderr().lock(),
    )
}

/// The process: runs the command, prints its envelope and returns the exit
/// code ([`emit`]). A panic prints the internal-error envelope and exits
/// with its code, under either panic strategy.
pub fn main(args: Vec<OsString>) -> i32 {
    let json = args.iter().any(|a| a == "--json");
    let argv = parse::argv_with_exact(&os_words(&args));
    let started = Instant::now();
    std::panic::set_hook(Box::new(move |info| {
        let outcome = Outcome::refused(vec![panic_record(info)]);
        let envelope = Envelope::new(
            None,
            outcome,
            receipt(argv.clone(), Value::Null, started),
            false,
        );
        // The code of what was printed: an environment error when even the
        // panic's envelope could not be.
        std::process::exit(emit_std(&envelope, json));
    }));
    let cwd = std::env::current_dir().unwrap_or_else(|_| Path::new(".").to_path_buf());
    let envelope = run_os(&args, &cwd);
    // A successful language server has already written its last framed response.
    if !json && envelope.verb.as_deref() == Some("lsp") && envelope.exit_code == 0 {
        return 0;
    }
    emit_std(&envelope, json)
}
