use crate::{
    cannot_start, tools, BuildError, BuildRequest, Location, ToolDigest, ToolOutput, CHECKER_ENV,
};
use oxc_allocator::Allocator;
use oxc_ast::ast::{
    ArrowFunctionBody, Declaration, Expression, FunctionBody, ObjectPropertyKind, Statement,
    VariableDeclaration,
};
use oxc_parser::Parser;
use oxc_span::SourceType;
use std::env::consts::{EXE_EXTENSION, EXE_SUFFIX};
use std::fmt::Write as _;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

/// What `tsc` found in each file of a stage that is kept, by the file's contents.
pub(super) const CHECK_RECORD: &str = "__exact_check.tsbuildinfo";

const HARNESS: &str = r#"import type { TypeScriptSources } from "./app.contract";
declare module "./app.contract" { interface __ActorReads {} }
type Source<K extends keyof TypeScriptSources, F = TypeScriptSources[K]> =
  K extends keyof import("./app.contract").__ActorReads
    ? F extends (...args: infer A) => infer R ? (...args: A) => R | AsyncIterator<Awaited<R>> : never
    : F;
type ResultValue<R> = R extends AsyncIterator<infer V> ? V : Awaited<R>;
type Exact<A, E> = A extends null ? E
  : E extends readonly (infer EE)[] ? (A extends readonly (infer AE)[] ? Exact<AE, EE>[] : E)
  : E extends object ? A extends object
    ? { [K in keyof E]: K extends keyof A ? Exact<A[K], E[K]> : E[K] } & { [K in Exclude<keyof A, keyof E>]: never }
    : E : E;
type Shape<F, E extends (...args: any[]) => any> = F extends (...args: any[]) => infer R
  ? ResultValue<R> extends infer A ? A extends Exact<A, Awaited<ReturnType<E>>> ? true : Exact<A, Awaited<ReturnType<E>>> : never : never;
"#;

/// Check the staged sources and identify the checker for the build's record.
pub(crate) fn types(
    checker: &Path,
    stage: &Path,
    req: &BuildRequest<'_>,
    source: &str,
    output: &ToolOutput<'_>,
    roots: Option<&crate::snapshot::PackageRoots>,
    work: &crate::snapshot::CheckerWork,
    cache: Option<&exact_native_cache::Cache>,
) -> Result<ToolDigest, BuildError> {
    run(checker, stage, req, source, output, roots, work)?;
    let name = if is_bun(checker) { "bun" } else { "tsc" };
    tools::digest(name, checker, cache, output)
}

/// Check the staged sources. This calls `output` once, after it has written its files.
pub(crate) fn run(
    checker: &Path,
    stage: &Path,
    req: &BuildRequest<'_>,
    source: &str,
    output: &ToolOutput<'_>,
    roots: Option<&crate::snapshot::PackageRoots>,
    work: &crate::snapshot::CheckerWork,
) -> Result<(), BuildError> {
    let stem = req.entry_file.strip_suffix(".ts").unwrap_or(req.entry_file);
    let mut harness = format!(
        "import * as app from {};\n",
        serde_json::json!(format!("./{stem}"))
    );
    if !req.expected_sources.is_empty() {
        harness.push_str(HARNESS);
    }
    let first = harness.lines().count() + 1;
    for (i, name) in req.expected_sources.iter().enumerate() {
        let key = serde_json::json!(name);
        writeln!(harness, "const check{i}: Source<{key}> = app[{key}]; const shape{i}: true = null as unknown as Shape<typeof app[{key}], TypeScriptSources[{key}]>;").unwrap();
    }
    let config = config(
        work,
        &[req.entry_file, "app.contract.d.ts", "__exact_check.ts"],
    );
    let small = work.small(req.contract_dts.len(), harness.len());
    fs::write(stage.join("__exact_check.ts"), harness)?;
    fs::write(stage.join("__exact_tsconfig.json"), config.to_string())?;
    let bun = is_bun(checker);
    let mut command = Command::new(checker);
    if bun {
        // Report every error, not groups of similar ones.
        command.args(["check", "--no-script", "--all"]);
    }
    command
        .args([
            "--noEmit",
            "--pretty",
            "false",
            "--listFiles",
            "-p",
            "__exact_tsconfig.json",
        ])
        .current_dir(stage);
    // Bun checks as fast without the record.
    if work.kept && !bun {
        command.args(["--incremental", "--tsBuildInfoFile", CHECK_RECORD]);
    }
    // Small checks mostly parse the same standard library. Keep the native
    // compiler from scheduling a machine's worth of workers and repeatedly
    // collecting that live graph before the one-shot process exits.
    if small {
        if std::env::var_os("GOMAXPROCS").is_none()
            && std::thread::available_parallelism().is_ok_and(|n| n.get() > 4)
        {
            command.env("GOMAXPROCS", "4");
        }
        if std::env::var_os("GOGC").is_none() && std::env::var_os("GOMEMLIMIT").is_none() {
            // Allow the roughly 40 MiB library parse to finish before collecting.
            // Keep a soft limit for small inputs that instantiate large types.
            command.env("GOGC", "1000").env("GOMEMLIMIT", "128MiB");
        }
    }
    let out = output(&mut command).map_err(|error| cannot_start(checker, error))?;
    let raw = String::from_utf8_lossy(&out.stdout);
    // Bun lists the standard library inside its executable under this scheme.
    let listed = raw
        .lines()
        .filter(|line| !(bun && line.starts_with("bundled:///libs/")));
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        // A checker that ran lists its inputs. An older Bun looks for a script named `check`.
        if bun && raw.is_empty() {
            return Err(checker_refusal(
                "toolchain.execute",
                &format!(
                    "{} did not check TypeScript: {}. `bun check` needs Bun 1.4.5 or later",
                    checker.display(),
                    stderr.trim()
                ),
            ));
        }
        return Err(diagnostic(
            stage,
            req,
            source,
            first,
            listed.chain(
                stderr
                    .lines()
                    .filter(|line| !(bun && line.starts_with("Found "))),
            ),
            roots,
            work,
        ));
    }
    let checker_dir = library_dir(checker).and_then(|p| p.canonicalize().ok());
    for line in listed {
        if line.is_empty() {
            continue;
        }
        if checker_input(line, stage, checker_dir.as_deref()).is_none() {
            return Err(BuildError::new(
                "contract-ts-typecheck",
                format!("checker input {line:?} is outside the staged sources"),
            ));
        }
    }
    Ok(())
}

/// The options of every check, for the staged `files`.
pub(super) fn config(work: &crate::snapshot::CheckerWork, files: &[&str]) -> serde_json::Value {
    let mut config = serde_json::json!({
        "compilerOptions": {
            "target": "ES2020", "module": "ESNext", "moduleResolution": "bundler", "strict": true,
            "allowImportingTsExtensions": true,
            "noEmit": true, "skipLibCheck": true, "lib": [
                "ES2020", "ES2021.String", "ES2022.Array", "ES2022.Error",
                "ES2022.Object", "ES2022.String", "ES2023.Array", "DOM"
            ]
        },
        "files": files
    });
    if let Some(condition) = work.package_target.get().condition() {
        config["compilerOptions"]["customConditions"] = serde_json::json!([condition]);
    }
    config
}

pub(super) fn is_bun(checker: &Path) -> bool {
    checker
        .file_stem()
        .is_some_and(|name| name.eq_ignore_ascii_case("bun"))
}

/// The folder of the standard library that the checker reads. Bun has it inside its executable.
pub(super) fn library_dir(checker: &Path) -> Option<&Path> {
    checker.parent().filter(|_| !is_bun(checker))
}

/// The checker at a path, or the first of that name on `PATH`.
pub(super) fn find(spec: &Path) -> Result<PathBuf, BuildError> {
    let found = if spec.components().count() > 1 {
        Some(spec.to_path_buf()).filter(|path| path.is_file())
    } else {
        let mut name = spec.as_os_str().to_owned();
        if spec
            .extension()
            .is_none_or(|ext| !ext.eq_ignore_ascii_case(EXE_EXTENSION))
        {
            name.push(EXE_SUFFIX);
        }
        std::env::var_os("PATH").and_then(|path| {
            std::env::split_paths(&path)
                .map(|dir| dir.join(&name))
                .find(|path| path.is_file())
        })
    };
    let path = found.ok_or_else(|| {
        checker_refusal(
            "contract-ts-tools-missing",
            &format!("no TypeScript checker at `{}`", spec.display()),
        )
    })?;
    // A version manager may link `bun` to a program that reads the name it was started by.
    // The standard library of `tsc` is beside the file that its link names.
    Ok(if is_bun(&path) {
        std::path::absolute(path)?
    } else {
        path.canonicalize()?
    })
}

pub(super) fn checker_refusal(code: &'static str, reason: &str) -> BuildError {
    BuildError::new(
        code,
        format!("{reason}; correct `{CHECKER_ENV}`, or unset it to use the pinned `tsc`"),
    )
}

fn checker_input(line: &str, stage: &Path, checker_dir: Option<&Path>) -> Option<PathBuf> {
    let path = Path::new(line);
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return None;
    }
    let resolved = stage.join(path).canonicalize().ok()?;
    let permitted = resolved.starts_with(stage)
        || checker_dir.is_some_and(|dir| {
            resolved.parent() == Some(dir)
                && resolved
                    .file_name()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s.starts_with("lib.") && s.ends_with(".d.ts"))
        });
    (permitted && resolved.is_file()).then_some(resolved)
}

/// The file that was staged as `file`.
pub(crate) fn source_file(
    file: &Path,
    app: &Path,
    dep_root: Option<&Path>,
    roots: Option<&crate::snapshot::PackageRoots>,
    mounts: &crate::snapshot::SourceMounts,
) -> PathBuf {
    match (
        roots.and_then(|r| r.root(file)),
        dep_root,
        file.strip_prefix("node_modules"),
    ) {
        (Some(root), _, Ok(rel)) => root.join(rel),
        (_, Some(root), Ok(rel)) => crate::snapshot::dependency_directory(root).join(rel),
        _ => mounts
            .resolve(file)
            .map_or_else(|| app.join(file), |(path, _)| path),
    }
}

fn diagnostic<'a>(
    stage: &Path,
    req: &BuildRequest<'_>,
    source: &str,
    first: usize,
    rows: impl Iterator<Item = &'a str>,
    roots: Option<&crate::snapshot::PackageRoots>,
    work: &crate::snapshot::CheckerWork,
) -> BuildError {
    let mut location = None;
    let mut messages = Vec::new();
    let mut misfit = false;
    for row in rows {
        if Path::new(row).is_absolute() && Path::new(row).is_file() {
            continue;
        }
        let Some((site, message)) = row.split_once("): error TS") else {
            messages.push(row.to_owned());
            continue;
        };
        let Some((file, (line, col))) = site.rsplit_once('(').and_then(|(file, pos)| {
            let (line, col) = pos.split_once(',')?;
            Some((file, (line.parse::<u32>().ok()?, col.parse::<u32>().ok()?)))
        }) else {
            messages.push(row.to_owned());
            continue;
        };
        let Some(resolved) = checker_input(file, stage, None) else {
            messages.push(row.to_owned());
            continue;
        };
        let file = resolved.strip_prefix(stage).expect("staged checker input");
        // The package is no file of the app, and only the `convex` below it varies.
        let package = file.with_extension("");
        let package = package.strip_prefix("node_modules").ok();
        if let Some(id) =
            (package.and_then(Path::to_str)).filter(|id| crate::local::written(id).is_some())
        {
            messages.push(format!("{id}({line},{col}) TS{message}"));
            misfit = true;
            continue;
        }
        let position = if file == Path::new("__exact_check.ts") {
            let name = (line as usize)
                .checked_sub(first)
                .and_then(|i| req.expected_sources.get(i));
            if let Some(name) = name.filter(|_| {
                message.contains("AsyncIterator<")
                    || message.contains("AsyncIterableIterator<")
                    || message.contains("AsyncGenerator<")
            }) {
                messages.push(format!(
                    "Check `{name}`. An async iterator needs a source in dataActor or an app.ts that reads a module's stream, and every caller must be a resource. Yield its declared shape or return one result."
                ));
            }
            let (line, col) = export_position(source, name.map(String::as_str));
            Location {
                file: req.app_dir.join(req.entry_file),
                line,
                col,
            }
        } else {
            let col = fs::read_to_string(&resolved)
                .ok()
                .and_then(|text| {
                    text.lines()
                        .nth(line.saturating_sub(1) as usize)
                        .map(|row| byte_column(row, col))
                })
                .unwrap_or(col);
            let file = source_file(file, req.app_dir, req.dep_root, roots, &work.mounts);
            Location { file, line, col }
        };
        messages.push(format!(
            "{}({},{}) TS{message}",
            position.file.display(),
            position.line,
            position.col
        ));
        location.get_or_insert(position);
    }
    if misfit {
        messages.push(
            "The app's version of `convex` does not fit `@exact/convex`. Run `bun add convex` in the app's folder.".into(),
        );
    }
    let mut error = BuildError::new(
        "contract-ts-typecheck",
        format!(
            "{} TypeScript type check failed:\n{}",
            work.package_target.get().label(),
            messages.join("\n").replace(
                stage.to_string_lossy().as_ref(),
                &req.app_dir.to_string_lossy()
            )
        ),
    );
    error.location = location;
    error
}

/// Where `source` exports `name`.
pub fn export_offset(source: &str, name: &str) -> Option<usize> {
    let arena = Allocator::default();
    let parsed = Parser::new(&arena, source, SourceType::ts()).parse();
    parsed
        .module_record
        .local_export_entries
        .iter()
        .chain(&parsed.module_record.indirect_export_entries)
        .filter_map(|entry| entry.export_name.span())
        .find(|span| span.source_text(source) == name)
        .map(|span| span.start as usize)
}

/// The names in the object that the exported function `name` returns. `None` if its text does not
/// tell them all, as when it spreads another object or returns in two places.
pub fn returned_names(source: &str, name: &str) -> Option<Vec<String>> {
    fn returned<'a, 'b>(body: &'b FunctionBody<'a>) -> Option<&'b Expression<'a>> {
        let (Statement::ReturnStatement(last), before) = body.statements.split_last()? else {
            return None;
        };
        let plain = |s: &Statement<'_>| {
            matches!(
                s,
                Statement::VariableDeclaration(_)
                    | Statement::FunctionDeclaration(_)
                    | Statement::ExpressionStatement(_)
            )
        };
        before.iter().all(plain).then_some(last.argument.as_ref()?)
    }
    fn assigned<'a, 'b>(
        rows: &'b VariableDeclaration<'a>,
        name: &str,
    ) -> Option<&'b Expression<'a>> {
        let named = |row: &&oxc_ast::ast::VariableDeclarator<'_>| {
            (row.id.get_identifier_name()).is_some_and(|id| id.as_str() == name)
        };
        match rows.declarations.iter().find(named)?.init.as_ref()? {
            Expression::ArrowFunctionExpression(f) => match &f.body {
                ArrowFunctionBody::FunctionBody(body) => returned(body),
                value => value.as_expression(),
            },
            Expression::FunctionExpression(f) => returned(f.body.as_ref()?),
            _ => None,
        }
    }
    let arena = Allocator::default();
    let parsed = Parser::new(&arena, source, SourceType::mjs()).parse();
    let value = parsed.program.body.iter().find_map(|statement| {
        let Statement::ExportDeclaration(export) = statement else {
            return None;
        };
        match &export.declaration {
            Declaration::FunctionDeclaration(f) if f.id.as_ref()?.name == name => {
                returned(f.body.as_ref()?)
            }
            Declaration::VariableDeclaration(rows) => assigned(rows, name),
            _ => None,
        }
    })?;
    let Expression::ObjectExpression(object) = value.get_inner_expression() else {
        return None;
    };
    let key = |property: &ObjectPropertyKind<'_>| match property {
        ObjectPropertyKind::ObjectProperty(p) => Some(p.key.static_name()?.as_str()?.to_owned()),
        ObjectPropertyKind::SpreadProperty(_) => None,
    };
    object.properties.iter().map(key).collect()
}

/// Whether `source` has an `export *`, whose names only the other module tells.
pub(super) fn exports_all(source: &str) -> bool {
    let arena = Allocator::default();
    let parsed = Parser::new(&arena, source, SourceType::ts()).parse();
    !parsed.module_record.star_export_entries.is_empty()
}

pub(super) fn export_position(source: &str, name: Option<&str>) -> (u32, u32) {
    let offset = name
        .and_then(|name| export_offset(source, name))
        .unwrap_or(0);
    position(source, offset)
}

/// The line and the column in bytes of an offset.
pub(super) fn position(source: &str, offset: usize) -> (u32, u32) {
    let before = &source[..offset];
    (
        before.lines().count() as u32 + u32::from(before.is_empty() || before.ends_with('\n')),
        before.rsplit('\n').next().unwrap().len() as u32 + 1,
    )
}

/// Change the UTF-16 column of a source map to bytes, as every other location has it.
pub(crate) fn column_in_bytes(at: &mut Location) {
    let text = fs::read_to_string(&at.file).unwrap_or_default();
    if let Some(row) = text.lines().nth(at.line.saturating_sub(1) as usize) {
        at.col = byte_column(row, at.col);
    }
}

fn byte_column(row: &str, utf16_column: u32) -> u32 {
    let mut units = 1;
    for (offset, ch) in row.char_indices() {
        if units >= utf16_column {
            return offset as u32 + 1;
        }
        units += ch.len_utf16() as u32;
    }
    row.len() as u32 + 1
}
