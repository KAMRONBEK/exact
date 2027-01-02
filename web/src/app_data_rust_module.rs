//! Compile the app's Rust sources for the worker of a page that calls them (LLP 1185.002 D4).
use exact_js_ts_build::{BuildError, RustModule};
use exact_module_schema::local::rust::lock_folder;
pub(crate) const MEMORY: u64 = 256 << 20;
use exact_plan::{Plan, TypeKind, TypesId};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

fn refusal(why: impl Into<String>) -> BuildError {
    BuildError::new("web.rust-module", why)
}

/// The tag of a value of `ty`, with its element type or its named fields where it has them.
fn descriptor(plan: &Plan, ty: TypesId, depth: usize) -> Result<Value, BuildError> {
    if depth > 32 {
        return Err(refusal("A Rust source's type nests deeper than 32"));
    }
    let row = plan.type_(ty);
    let of = |tag: u8| {
        let elem = row.elem.ok_or_else(|| refusal("A type names no element"))?;
        Ok(json!([tag, descriptor(plan, elem, depth + 1)?]))
    };
    match row.kind {
        TypeKind::Number => Ok(json!(0)),
        TypeKind::Bool => Ok(json!(1)),
        TypeKind::String => Ok(json!(2)),
        TypeKind::Unit => Ok(json!(3)),
        TypeKind::Option => of(5),
        TypeKind::List => of(6),
        TypeKind::Record => {
            let fields = row.fields.iter().map(|id| {
                let field = plan.field(id);
                Ok(json!([
                    plan.str(field.name),
                    descriptor(plan, field.ty, depth + 1)?
                ]))
            });
            Ok(json!([7, fields.collect::<Result<Vec<_>, BuildError>>()?]))
        }
    }
}

fn types(plan: &Plan, names: &[String]) -> Result<Value, BuildError> {
    let mut types = serde_json::Map::new();
    for name in names {
        let row = plan
            .sources
            .iter()
            .find(|row| plan.str(row.name) == name)
            .ok_or_else(|| refusal(format!("Contract declares no source {name}")))?;
        let params = row
            .params
            .iter()
            .map(|id| descriptor(plan, plan.source_params[id.0 as usize].ty, 0))
            .collect::<Result<Vec<_>, _>>()?;
        types.insert(name.clone(), json!([params, descriptor(plan, row.ty, 0)?]));
    }
    Ok(types.into())
}

/// Build the crate `package` with the app's Cargo. `observe` hears of every file it compiled.
pub(crate) fn build(
    app: &Path,
    package: &str,
    plan: &Plan,
    names: &[String],
    mut observe: impl FnMut(&Path),
) -> Result<RustModule, BuildError> {
    let types = types(plan, names)?;
    let directory = [app.join("logic"), app.join("rust")]
        .into_iter()
        .chain(app.ancestors().map(Path::to_owned))
        .find(|dir| dir.join("Cargo.toml").is_file())
        .ok_or_else(|| {
            refusal(format!(
                "app.ts does not export {}, and no Cargo manifest declares {package}. Export it from app.ts or add the crate in logic/",
                names.join(", ")
            ))
        })?;
    observe(&directory.join("Cargo.toml"));
    // The workspace can be above the app, where `exact dev` sees only the files named here.
    if let Ok(workspace) = lock_folder(&directory) {
        observe(&workspace.join("Cargo.toml"));
        observe(&workspace.join("Cargo.lock"));
    }
    let failed = |why: &str| refusal(format!("Cannot build {package} for the web: {why}"));
    let output = Command::new("cargo")
        .current_dir(&directory)
        .args(["rustc", "--release", "--target", "wasm32-unknown-unknown"])
        .args(["--package", package, "--crate-type", "cdylib"])
        .args(["--message-format", "json-render-diagnostics"])
        .args(["--", &format!("-Clink-arg=--max-memory={MEMORY}")])
        .envs([
            ("CARGO_PROFILE_RELEASE_OPT_LEVEL", "s"),
            ("CARGO_PROFILE_RELEASE_LTO", "fat"),
            ("CARGO_PROFILE_RELEASE_CODEGEN_UNITS", "1"),
            ("CARGO_PROFILE_RELEASE_PANIC", "abort"),
            ("CARGO_PROFILE_RELEASE_STRIP", "symbols"),
        ])
        .output()
        .map_err(|error| failed(&format!("cargo did not start ({error})")))?;
    if !output.status.success() {
        return Err(failed(String::from_utf8_lossy(&output.stderr).trim()));
    }
    let wasm = String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|message| message["reason"] == "compiler-artifact")
        .flat_map(|message| message["filenames"].as_array().cloned().unwrap_or_default())
        .filter_map(|file| Some(PathBuf::from(file.as_str()?)))
        .rfind(|file| file.extension().is_some_and(|kind| kind == "wasm"))
        .ok_or_else(|| failed("the crate makes no WebAssembly module"))?;
    // Cargo lists the local files of the module as `module: file file`, with spaces escaped.
    let inputs = std::fs::read_to_string(wasm.with_extension("d"))?;
    for line in inputs.lines() {
        let (_, files) = line.split_once(": ").unwrap_or_default();
        for file in files.replace("\\ ", "\0").split_whitespace() {
            observe(Path::new(&file.replace('\0', " ")));
        }
    }
    let wasm = std::fs::read(&wasm)?;
    crate::modules::check_wasm(&wasm).map_err(|why| failed(&why))?;
    Ok(RustModule {
        types,
        digest: crate::chunk_api::inline_digest(&wasm),
        wasm,
    })
}
