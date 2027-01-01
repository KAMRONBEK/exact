//! `contract build` compiles a source, prints a summary and writes the plan.
//! Baking needs the app's data crate and happens in the app's own build
//! (see `apps/caltrain`).
//! `contract types <file.contract> [-o <app.d.ts>] [--check]` — generate TypeScript's
//! data-source signatures from the same plan tables the executor reads.
//! `contract rust <file.contract> [-o <shapes.rs>] [--sources [--source-dir <dir>]]` — Rust shapes
//! with `Value` conversions and optional typed source dispatch.
//! `contract verify` searches the app on the runner and checks it against
//! the Lean semantics when available (`verify.rs`).
//! `contract gallery <app> -o <dir>` — the design tool's variant gallery of the
//! app's library components, written into `<dir>` (`contract::gallery`).

use contract::build_command::{self as build, surface_warnings, warning};
use std::{path::Path, process::ExitCode};

// These macros cover stdout in this binary's modules. Internal pipes keep
// Rust's ignored SIGPIPE so their callers can handle write errors.
macro_rules! print {
    ($($arg:tt)*) => {
        contract::build_command::print_stdout(format_args!($($arg)*))
    };
}

macro_rules! println {
    () => { print!("\n") };
    ($($arg:tt)*) => { print!("{}\n", format_args!($($arg)*)) };
}

mod diff;
mod forma;
mod forma_contract;
mod forma_explain;
mod forma_export;
mod forma_gen;
mod forma_history;
mod forma_import;
mod forma_import_css;
mod forma_ops;
mod forma_packages;
mod forma_param_lines;
mod forma_rows;
mod forma_serve;
mod migrate;
mod verify;
mod vocab;

fn usage() -> String {
    let build = build::USAGE.trim_start_matches("usage: ");
    let preflight = build::PREFLIGHT_USAGE;
    let verify = verify::USAGE
        .lines()
        .next()
        .unwrap()
        .trim_start_matches("usage: ");
    format!("usage:
  {build}
  {preflight}
  contract check <file.contract> [--json [--action-signatures]] [--fix] [--progress] [--costs <file>] [--max-sites <n>] [--max-memory <size>] [--stdin] [--stdin-as <path>]
  contract migrate <file.contract>
  contract symbols <file.contract> [--stdin] [--editor] [--name <exact-name>]
  contract sources <file.contract>
  contract fmt [--canonical] [--check | --stdout] <file.contract>
  contract fmt --uses <file.contract>
  contract types <file.contract> [-o <app.d.ts>] [--check]
  contract rust <file.contract> [-o <shapes.rs>] [--sources [--source-dir <dir>]]
  contract test <file.test.contract>
  contract lean <file.contract> [--components] [--name <ident>] [-o <file.lean>]
  {verify}
  contract vocab [--json] [--all] [<name> …]
  contract previews <file.contract>
  contract why <file.contract> <name>
  contract gallery <app> -o <dir>  (<app>: a directory or app.contract; <dir>: a build cache, never the app's tree)
  contract forma check <app> | eval <app> [--mode <axis>=<value>] [--json] | ir <app> [-o <forma.json>] | fmt <app> [--check]  (<app>: a directory, app.contract or file.forma; a flag before or after it)")
}

fn main() -> ExitCode {
    contract::budget::clear_inherited();
    contract::stack::with_compiler_stack(run)
}

fn run() -> ExitCode {
    if let Err(e) = contract::root::find_for_executable() {
        eprintln!("contract: {e}");
        return ExitCode::from(2);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--help" | "-h") if args.len() == 1 => {
            println!("{}", usage());
            ExitCode::SUCCESS
        }
        Some("build") => build::run(&args[1..]),
        Some("check") => check_cmd(&args[1..]),
        Some("preflight") => build::preflight(&args[1..]),
        Some("migrate") => migrate::run(&args[1..]),
        Some("symbols") => symbols(&args[1..]),
        Some("sources") => sources(&args[1..]),
        Some("fmt") => fmt(&args[1..]),
        Some("test") => tests(&args[1..]),
        Some("lean") => lean(&args[1..]),
        Some("verify") => verify::run(&args[1..]),
        Some("vocab") => vocab::run(&args[1..]),
        Some("previews") => previews_cmd(&args[1..]),
        Some("why") => why_cmd(&args[1..]),
        Some("gallery") => gallery(&args[1..]),
        Some("forma") => forma::run(&args[1..]),
        Some(command @ ("types" | "rust")) => types(command, &args[1..]),
        _ => {
            eprintln!("{}", usage());
            ExitCode::from(2)
        }
    }
}

/// `contract previews <file.contract> [--verify] [--json] [--filter <name>] [--stdin] [--stdin-as <path>]`:
/// multi-file `preview` discovery and optional hostless layout + a11y verification (`LLP 1223.003` D3).
fn previews_cmd(args: &[String]) -> ExitCode {
    const USAGE: &str = "usage: contract previews <file.contract> [--verify] [--json] [--filter <name>] [--stdin] [--stdin-as <path>]";
    if args.iter().any(|a| matches!(a.as_str(), "--help" | "-h")) {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let mut verify = false;
    let mut json_flag = false;
    let mut stdin = false;
    let mut stdin_as: Option<String> = None;
    let mut filter: Option<String> = None;
    let mut positionals: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--verify" => verify = true,
            "--json" => json_flag = true,
            "--stdin" => stdin = true,
            "--stdin-as" => {
                i += 1;
                let Some(p) = args.get(i) else {
                    eprintln!("{USAGE}");
                    return ExitCode::from(2);
                };
                stdin_as = Some(p.clone());
                stdin = true;
            }
            "--filter" => {
                i += 1;
                let Some(f) = args.get(i) else {
                    eprintln!("{USAGE}");
                    return ExitCode::from(2);
                };
                filter = Some(f.clone());
            }
            other if other.starts_with('-') => {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
            other => positionals.push(other.to_string()),
        }
        i += 1;
    }
    let path_str = match (positionals.as_slice(), stdin_as.as_deref()) {
        ([p], _) => p.as_str(),
        ([], Some(p)) => p,
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    let path = std::path::Path::new(path_str);
    let stdin_buf = if stdin {
        let mut s = String::new();
        if let Err(e) = std::io::Read::read_to_string(&mut std::io::stdin(), &mut s) {
            eprintln!("contract previews: stdin: {e}");
            return ExitCode::from(1);
        }
        Some(s)
    } else {
        None
    };
    let result = if verify {
        contract::verify_previews_path_json(path, filter.as_deref(), stdin_buf.as_deref())
    } else {
        contract::previews_path_json(path, filter.as_deref(), stdin_buf.as_deref())
    };
    match result {
        Ok(val) => {
            if json_flag || !verify {
                println!("{}", serde_json::to_string_pretty(&val).unwrap());
            } else {
                for p in val["previews"].as_array().into_iter().flatten() {
                    let name = p["name"].as_str().unwrap_or("");
                    let status = p["status"].as_str().unwrap_or("error");
                    let nodes = p["node_count"].as_u64().unwrap_or(0);
                    println!("{status}: {name} ({nodes} nodes)");
                    for d in p["diagnostics"].as_array().into_iter().flatten() {
                        eprintln!(
                            "  [{}] {}",
                            d["id"].as_str().unwrap_or(""),
                            d["message"].as_str().unwrap_or("")
                        );
                    }
                }
            }
            if verify && val["ok"].as_bool() != Some(true) {
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(errs) => {
            for e in errs {
                eprintln!("{e}");
            }
            ExitCode::from(1)
        }
    }
}

/// `contract why <file.contract> <name> [--json] [--stdin] [--stdin-as <path>]`:
/// multi-file structured dependency provenance (`LLP 1223.003` D3).
fn why_cmd(args: &[String]) -> ExitCode {
    const USAGE: &str =
        "usage: contract why <file.contract> <name> [--json] [--stdin] [--stdin-as <path>]";
    if args.iter().any(|a| matches!(a.as_str(), "--help" | "-h")) {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let mut stdin = false;
    let mut stdin_as: Option<String> = None;
    let mut positionals: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => {}
            "--stdin" => stdin = true,
            "--stdin-as" => {
                i += 1;
                let Some(p) = args.get(i) else {
                    eprintln!("{USAGE}");
                    return ExitCode::from(2);
                };
                stdin_as = Some(p.clone());
                stdin = true;
            }
            other if other.starts_with('-') => {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
            other => positionals.push(other.to_string()),
        }
        i += 1;
    }
    let (path_str, query) = match (positionals.as_slice(), stdin_as.as_deref()) {
        ([p, q], _) => (p.as_str(), q.as_str()),
        ([q], Some(p)) => (p, q.as_str()),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    let stdin_buf = if stdin {
        let mut s = String::new();
        if let Err(e) = std::io::Read::read_to_string(&mut std::io::stdin(), &mut s) {
            eprintln!("contract why: stdin: {e}");
            return ExitCode::from(1);
        }
        Some(s)
    } else {
        None
    };
    let val = contract::why_path_json(std::path::Path::new(path_str), query, stdin_buf.as_deref());
    println!("{}", serde_json::to_string_pretty(&val).unwrap());
    ExitCode::SUCCESS
}

/// `contract gallery <app> -o <dir>`: a line per cell refused, and a summary.
fn gallery(args: &[String]) -> ExitCode {
    const USAGE: &str = "usage: contract gallery <app> -o <dir>";
    let (input, out) = match args {
        [flag] if matches!(flag.as_str(), "--help" | "-h") => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        [input, o, out] if o == "-o" => (input, out),
        [o, out, input] if o == "-o" => (input, out),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    let input = std::path::Path::new(input);
    let app = if input.is_dir() {
        input.join("app.contract")
    } else {
        input.to_path_buf()
    };
    match contract::gallery::generate(&app, std::path::Path::new(out)) {
        Ok(g) => {
            for c in g.cells.iter().filter(|c| c.refused.is_some()) {
                let what = c
                    .varied
                    .as_ref()
                    .map(|(p, v)| format!("{p}={v}"))
                    .unwrap_or_else(|| "first values".into());
                println!(
                    "gallery: {} · {what}: can't place: {}",
                    c.component,
                    c.refused.as_deref().unwrap_or("")
                );
            }
            let components = g
                .cells
                .iter()
                .map(|c| &c.identity)
                .collect::<std::collections::BTreeSet<_>>()
                .len();
            let refused = g.cells.iter().filter(|c| c.refused.is_some()).count();
            println!(
                "gallery: {components} components, {} cells ({refused} refused) -> {}",
                g.cells.len(),
                g.source.display()
            );
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("gallery: {why}");
            ExitCode::FAILURE
        }
    }
}

fn symbols(args: &[String]) -> ExitCode {
    const USAGE: &str =
        "usage: contract symbols <file.contract> [--stdin] [--editor] [--name <exact-name>]
  --stdin: the file's text is stdin's, read as if saved at <file.contract>
  --editor: also each definition's `type`, `shapes`, and each view element (`elements`)";
    // `--stdin` and `--editor`, anywhere once but as `--name`'s value (a
    // literal ID may be spelled so): the rest is matched without them.
    let (mut stdin, mut editor, mut rest) = (0, 0, Vec::new());
    for (i, arg) in args.iter().enumerate() {
        let flag = i == 0 || args[i - 1] != "--name";
        if flag && arg == "--stdin" {
            stdin += 1;
        } else if flag && arg == "--editor" {
            editor += 1;
        } else {
            rest.push(arg.clone());
        }
    }
    let args = rest;
    let (input, name) = match args.as_slice() {
        [flag] if matches!(flag.as_str(), "--help" | "-h") => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        [input] if !input.starts_with('-') => (input, None),
        [input, flag, name] if !input.starts_with('-') && flag == "--name" => {
            (input, Some(name.as_str()))
        }
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    if stdin > 1 || editor > 1 {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }
    let path = std::path::Path::new(input);
    let mut session = contract::CompileSession::new();
    if stdin == 1 {
        let mut text = String::new();
        if let Err(cause) = std::io::Read::read_to_string(&mut std::io::stdin(), &mut text) {
            eprintln!("contract symbols: stdin: {cause}");
            return ExitCode::from(1);
        }
        session.set_contract_overlay(path, text);
    }
    let symbols = match editor {
        0 => session.symbols_json(path, name),
        _ => session.editor_symbols_json(path, name),
    };
    match symbols {
        Ok(json) => {
            println!("{json}");
            ExitCode::SUCCESS
        }
        // What it found still prints, as `sources` prints a graph whose
        // loading stopped (LLP 1091 D10); `errors` and the exit say why.
        Err(partial) => {
            println!("{}", partial.json);
            for error in &partial.errors {
                eprintln!("{error}");
            }
            ExitCode::from(1)
        }
    }
}

/// `contract sources`: every file compiling the root reads, as JSON, even
/// when loading stops (LLP 1091 D10) — what a capture, a watch and a deploy
/// take with the app. Exits 1 when the loader refused.
fn sources(args: &[String]) -> ExitCode {
    const USAGE: &str = "usage: contract sources <file.contract>";
    let input = match args {
        [flag] if matches!(flag.as_str(), "--help" | "-h") => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        [input] if !input.starts_with('-') => input,
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    let graph = contract::source_graph(std::path::Path::new(input));
    let sources: Vec<_> = graph
        .sources
        .iter()
        .map(|source| {
            let path = source.path.display().to_string();
            match &source.origin {
                contract::Origin::App => serde_json::json!({"path": path, "origin": "app"}),
                contract::Origin::Pinned(_) => {
                    serde_json::json!({"path": path, "origin": "pinned"})
                }
                contract::Origin::Builtin => {
                    serde_json::json!({"path": path, "origin": "builtin"})
                }
                contract::Origin::Package {
                    name,
                    version,
                    root,
                    manifest,
                } => serde_json::json!({
                    "path": path,
                    "origin": "package",
                    "package": name,
                    "version": version,
                    "root": root.display().to_string(),
                    "manifest": manifest.display().to_string(),
                }),
            }
        })
        .collect();
    let errors: Vec<serde_json::Value> = graph
        .errors
        .iter()
        .map(|e| serde_json::from_str(&e.to_json()).unwrap_or_default())
        .collect();
    let packages: Vec<_> = graph
        .packages
        .iter()
        .map(|p| {
            serde_json::json!({
                "name": p.name,
                "version": p.version,
                "root": p.root.display().to_string(),
                "manifest": p.manifest.display().to_string(),
            })
        })
        .collect();
    let consulted: Vec<_> = graph
        .consulted
        .iter()
        .map(|m| m.display().to_string())
        .collect();
    println!(
        "{}",
        serde_json::json!({"sources": sources, "packages": packages, "consulted": consulted, "errors": errors})
    );
    if graph.errors.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

fn write_source_files(
    plan: &exact_plan::Plan,
    dir: &Path,
    rust: Option<(&Path, &[u8])>,
) -> Result<(), String> {
    let schema = plan.app_source_signatures().map_err(|e| format!("{e:?}"))?;
    let names = exact_core_plan::app_sources(&schema);
    let schema = schema.encode();
    let names = serde_json::to_vec(&names).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let index = dir.join("sources.json");
    let records = [(index.as_path(), names.as_slice())]
        .into_iter()
        .chain(rust)
        .map(|(path, bytes)| (path, Some(bytes)));
    contract::publish_plan(&dir.join("sources.plan"), &schema, records).map_err(|e| e.to_string())
}

/// Shapes are all a declaration file needs: a game's surface arguments never stop it, and
/// are named as warnings.
fn advice(surfaces: Option<contract::SurfaceFindings>, clocks: Vec<contract::CompileError>) {
    if let Some(surfaces) = surfaces {
        surface_warnings(&surfaces);
    }
    for finding in clocks {
        eprintln!("{}", warning(finding));
    }
}

fn declarations(
    path: &Path,
    command: &str,
    sources: bool,
) -> Result<(exact_plan::Plan, String), String> {
    if command == "rust" {
        let (plan, records) = contract::compile_path_for_rust_advised(path, advice)
            .map_err(|mut all| all.swap_remove(0).to_string())?;
        let mut options = contract::RustOptions::default();
        if sources {
            options.value_crate = contract::ValueCrate::Plan;
            options.emit_sources = true;
        }
        contract::rust_with_options(&plan, &records, &options).map(|text| (plan, text))
    } else {
        let advised = contract::compile_path_advised(path, true, contract_lower::Profile::Web);
        advice(advised.surfaces.ok(), advised.clocks);
        let (plan, map) = advised
            .compiled
            .0
            .map_err(|mut all| all.swap_remove(0).to_string())?;
        map.expect("requested source map")
            .publication_declarations(&plan, true, false)
            .map(|decl| (plan, decl.expect("requested TypeScript declarations").text))
    }
    .map_err(|e| format!("{}: {e}", path.display()))
}

/// `contract types` (TypeScript) or `contract rust` (Rust structs): the
/// data seam's shapes, derived from the plan.
fn types(command: &str, args: &[String]) -> ExitCode {
    let (out, flag) = if command == "rust" {
        ("shapes.rs", "--sources")
    } else {
        ("app.d.ts", "--check")
    };
    let more = if command == "rust" {
        " [--source-dir <dir>]"
    } else {
        ""
    };
    let usage = format!("usage: contract {command} <file.contract> [-o <{out}>] [{flag}{more}]");
    let mut args: Vec<_> = args.iter().map(String::as_str).collect();
    let option = args
        .iter()
        .position(|&arg| arg == flag)
        .map(|i| args.remove(i));
    let dir = if option == Some("--sources") {
        args.windows(2)
            .position(|pair| {
                pair[0] == "--source-dir" && !pair[1].is_empty() && !pair[1].starts_with('-')
            })
            .map(|i| {
                args.remove(i);
                Path::new(args.remove(i))
            })
    } else {
        None
    };
    let (input, output) = match args.as_slice() {
        ["--help" | "-h"] => {
            println!("{usage}");
            return ExitCode::SUCCESS;
        }
        [input] if !input.starts_with('-') => (*input, None),
        [input, "-o", output] if !input.starts_with('-') && !output.starts_with('-') => {
            (*input, Some(*output))
        }
        _ => {
            eprintln!("{usage}");
            return ExitCode::from(2);
        }
    };
    let path = Path::new(input);
    let (plan, text) = match declarations(path, command, option == Some("--sources")) {
        Ok(declarations) => declarations,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::from(1);
        }
    };
    if option == Some("--check") {
        let default = format!("{input}.d.ts");
        let output = output.unwrap_or(&default);
        if std::fs::read(output).ok().as_deref() != Some(text.as_bytes()) {
            eprintln!(
                "types: {output} is missing or stale; run contract types {input} -o {output}"
            );
            return ExitCode::from(1);
        }
        eprintln!("types: {output} is current");
        return ExitCode::SUCCESS;
    }
    if let Some(dir) = dir {
        let rust = output.map(|path| (Path::new(path), text.as_bytes()));
        if let Err(error) = write_source_files(&plan, dir, rust) {
            eprintln!("{error}");
            return ExitCode::from(1);
        }
    } else if let Some(output) = output {
        if let Err(error) = std::fs::write(output, &text) {
            eprintln!("{output}: {error}");
            return ExitCode::from(1);
        }
    }
    if let Some(output) = output {
        eprintln!("{command}: wrote {output}");
    } else {
        print!("{text}");
    }
    ExitCode::SUCCESS
}

/// `contract test <file.test.contract>`: the tests as JSON for the agent
/// driver (`bun scripts/agent.mjs <host> --test <file>` runs them).
fn tests(args: &[String]) -> ExitCode {
    const USAGE: &str = "usage: contract test <file.test.contract>";
    if matches!(args, [flag] if flag == "--help" || flag == "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let input = match args {
        [input] if !input.is_empty() && !input.starts_with('-') => input,
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    let src = match std::fs::read_to_string(input) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{input}: {e}");
            return ExitCode::from(1);
        }
    };
    match contract::tests(&src).and_then(|t| contract::properties(&src).map(|p| (t, p))) {
        Ok((t, p)) => {
            if !p.is_empty() {
                let test = std::path::Path::new(input);
                let paired = test.with_file_name(
                    test.file_name()
                        .unwrap()
                        .to_string_lossy()
                        .replace(".test.contract", ".contract"),
                );
                let app = test.with_file_name("app.contract");
                let app = if app.is_file() { app } else { paired };
                if let Err(errors) = contract::check_properties_path(&app, &p) {
                    for e in errors {
                        if e.file.is_some() {
                            eprintln!("{e}");
                        } else {
                            eprintln!("{input}:{e}");
                        }
                    }
                    return ExitCode::from(1);
                }
            }
            println!("{}", contract::authored_json(&t, &p));
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{input}:{e}");
            ExitCode::from(1)
        }
    }
}

/// Explicit formatting, with read-only preview and check modes; `--uses` writes the `use`
/// lines each file of the program lacks (LLP 1091 D1).
fn fmt(args: &[String]) -> ExitCode {
    const USAGE: &str = "usage: contract fmt [--canonical] [--check | --stdout] <file.contract>\n       contract fmt --uses <file.contract>";
    if matches!(args, [flag] if flag == "--help" || flag == "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    match args {
        [flag, input] | [input, flag] if flag == "--uses" && !input.starts_with('-') => {
            return fix_uses(input)
        }
        _ => {}
    }
    let mut input: Option<&String> = None;
    let mut mode = "";
    let mut canonical = false;
    for arg in args {
        match arg.as_str() {
            "--canonical" => canonical = true,
            "--check" | "--stdout" if mode.is_empty() => mode = arg.as_str(),
            s if !s.starts_with('-') && input.is_none() => input = Some(arg),
            _ => {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
        }
    }
    let Some(input) = input else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let result = std::fs::read_to_string(input)
        .map_err(|e| format!("{input}:{e}"))
        .and_then(|before| {
            let after = contract::format_source_at(Path::new(input), &before, canonical, |file| {
                contract_lower::check_collection_port(file).map_err(contract::CompileError::from)
            })
            .map_err(|e| {
                if e.file.is_some() {
                    e.to_string()
                } else {
                    format!("{input}:{e}")
                }
            })?;
            Ok((before, after))
        });
    match result {
        Ok((before, after)) => match mode {
            "--stdout" => {
                print!("{after}");
                ExitCode::SUCCESS
            }
            "--check" if before != after => {
                print!("{}", diff::unified(input, &before, &after));
                ExitCode::from(1)
            }
            "--check" => ExitCode::SUCCESS,
            _ if before == after => ExitCode::SUCCESS,
            _ => match std::fs::write(input, after) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("{input}: {error}");
                    ExitCode::from(1)
                }
            },
        },
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(1)
        }
    }
}

/// `contract fmt --uses <root.contract>`: each file written and its lines,
/// then whatever no line answers, refused as the build refuses it.
fn fix_uses(input: &str) -> ExitCode {
    match contract::fix_uses(std::path::Path::new(input)) {
        Ok((written, refused)) => {
            for (path, lines) in &written {
                println!("{}:", path.display());
                for line in lines {
                    println!("  {line}");
                }
            }
            // A file no `use` reaches is no part of this program, so its
            // names were not checked: say which.
            let unreached = contract::unreached(std::path::Path::new(input));
            let names: Vec<String> = unreached
                .iter()
                .filter_map(|p| Some(p.file_name()?.to_string_lossy().into_owned()))
                .collect();
            if written.is_empty() && refused.is_empty() && names.is_empty() {
                println!("{input}: every file names what it uses");
            } else if refused.is_empty() && !names.is_empty() {
                let are = if names.len() == 1 { "is" } else { "are" };
                println!("{input}: every file it reaches names what it uses; {} beside it {are} not reached from it (another entry, or a file it uses nothing from)", names.join(", "));
            }
            for e in &refused {
                eprintln!("{e}");
            }
            if refused.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Err(all) => {
            for e in &all {
                eprintln!("{e}");
            }
            ExitCode::from(1)
        }
    }
}

/// `contract lean <file.contract>`: the program as a `Contract.Program`
/// term of the Lean semantics (`semantics/`), after the whole compiler
/// accepts it.
fn lean(args: &[String]) -> ExitCode {
    const USAGE: &str =
        "usage: contract lean <file.contract> [--components] [--name <ident>] [-o <file.lean>]";
    let mut input = None;
    let mut name = "program".to_string();
    let mut output = None;
    let mut components = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--help" | "-h" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "--components" => components = true,
            "--name" => match it.next() {
                Some(n) => name = n.clone(),
                None => {
                    eprintln!("{USAGE}");
                    return ExitCode::from(2);
                }
            },
            "-o" => match it.next() {
                Some(o) => output = Some(o.clone()),
                None => {
                    eprintln!("{USAGE}");
                    return ExitCode::from(2);
                }
            },
            other if !other.starts_with('-') && input.is_none() => input = Some(other.to_string()),
            _ => {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
        }
    }
    let Some(input) = input else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let path = std::path::Path::new(&input);
    let emitted = if components {
        contract::lean::lean_components_path(path, &name)
    } else {
        contract::lean::lean_path(path, &name)
    };
    match emitted {
        Ok(text) => {
            let text = format!("import Contract\n\n{text}");
            match output {
                Some(o) => {
                    if let Err(e) = std::fs::write(&o, text) {
                        eprintln!("{o}: {e}");
                        return ExitCode::from(1);
                    }
                }
                None => print!("{text}"),
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(1)
        }
    }
}

/// `contract check <file.contract> [--json [--action-signatures]] [--fix] [--progress] [--costs <file>] [--max-sites <n>] [--max-memory <size>] [--stdin] [--stdin-as <path>]` (`LLP 1223.003` D2).
fn check_cmd(args: &[String]) -> ExitCode {
    const USAGE: &str =
        "usage: contract check <file.contract> [--json [--action-signatures]] [--fix] [--progress] [--costs <file>] [--max-sites <n>] [--max-memory <size>] [--stdin] [--stdin-as <path>]";
    let mut input: Option<String> = None;
    let mut json_mode = false;
    let mut fix_mode = false;
    let mut signatures = false;
    let mut costs = None;
    let mut limits = contract::budget::Limits::default();
    let mut stdin_mode = false;
    let mut stdin_as: Option<String> = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--help" | "-h" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "--json" => json_mode = true,
            "--fix" => fix_mode = true,
            "--action-signatures" => signatures = true,
            "--progress" => contract_syntax::progress::ask(),
            "--max-sites" | "--max-memory" => {
                if let Err(why) = limits.set(&a[2..], it.next().map_or("", String::as_str)) {
                    eprintln!("contract check: {a} needs {why}");
                    return ExitCode::from(2);
                }
            }
            "--costs" if costs.is_none() => {
                let Some(path) = it.next().filter(|s| !s.is_empty() && !s.starts_with('-')) else {
                    eprintln!("{USAGE}");
                    return ExitCode::from(2);
                };
                costs = Some(path);
            }
            "--stdin" => stdin_mode = true,
            "--stdin-as" => match it.next() {
                Some(p) => stdin_as = Some(p.clone()),
                None => {
                    eprintln!("{USAGE}");
                    return ExitCode::from(2);
                }
            },
            s if !s.starts_with('-') && input.is_none() => input = Some(s.to_string()),
            _ => {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
        }
    }

    let mut session = contract::CompileSession::new();
    if signatures && (!json_mode || fix_mode) {
        eprintln!("contract check: use `--action-signatures` with `--json` and without `--fix`");
        return ExitCode::from(2);
    }
    if let Some(path) = costs {
        contract::request_costs(path);
    }
    limits.request();
    let mut suggestion = None;
    let mut check = |path: &std::path::Path, source: Option<&str>| {
        if signatures {
            let (report, fix) = contract::edits::check_action_signatures(path, source);
            suggestion = fix;
            report
        } else if let Some(buf) = source {
            session.set_contract_overlay(path, buf);
            session.check_path_source(path, buf)
        } else {
            contract::check_path(path)
        }
    };
    let report = if stdin_mode {
        if fix_mode {
            eprintln!("contract check: `--fix` cannot be combined with `--stdin`");
            return ExitCode::from(2);
        }
        use std::io::Read as _;
        let mut buf = String::new();
        if let Err(e) = std::io::stdin().read_to_string(&mut buf) {
            eprintln!("contract check: stdin: {e}");
            return ExitCode::from(2);
        }
        let target = stdin_as
            .or(input)
            .unwrap_or_else(|| "app.contract".to_string());
        check(std::path::Path::new(&target), Some(&buf))
    } else {
        let Some(target) = input else {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        };
        let path = std::path::Path::new(&target);
        if fix_mode {
            match contract::check_and_fix_path(path) {
                Ok((rep, _)) => rep,
                Err(e) => {
                    eprintln!("contract check --fix: {e}");
                    return ExitCode::from(1);
                }
            }
        } else {
            check(path, None)
        }
    };

    if json_mode {
        let mut json = report.to_json_value();
        if signatures {
            json["suggestions"] = serde_json::Value::Array(
                suggestion.iter().map(|fix| fix.to_json_value()).collect(),
            );
        }
        println!("{json}");
    } else if report.ok && report.diagnostics.is_empty() {
        println!("{}: ok", report.file);
    } else {
        for places in report.diagnostics.chunk_by(|a, b| a.error.same(&b.error)) {
            let places: Vec<_> = places.iter().map(|d| &d.error).collect();
            eprintln!("{}", session.said(&places));
        }
    }
    if report.ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
