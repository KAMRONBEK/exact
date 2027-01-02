//! Check the exact bytes selected by the static web linker, without a native bundle.
use crate::{check, snapshot, snapshot::CheckerWork, BuildError, BuildMode, BuildRequest};
use std::path::{Component, Path};
use std::{collections::BTreeMap, fs};

/// Writes `app.contract.d.ts` into `stage`, emitting `exact-app.d.ts` and `exact-table.d.ts` as
/// sibling ambient scripts referenced via `/// <reference>` when `direct` is present (so `tsc`
/// never treats `declare module` inside module `app.contract.d.ts` as an augmentation).
pub(crate) fn write_contract_dts(
    stage: &Path,
    contract_dts: &str,
    direct: Option<&crate::direct::DirectSurface>,
) -> Result<String, BuildError> {
    let mut contract_text = contract_dts.to_owned();
    if let Some(surface) = direct {
        if !surface.tables.is_empty() {
            fs::write(
                stage.join("exact-table.d.ts"),
                crate::direct::render_table_dts(&surface.tables),
            )?;
            contract_text.insert_str(0, "/// <reference path=\"./exact-table.d.ts\" />\n");
        }
        if !surface.functions.is_empty() {
            fs::write(
                stage.join("exact-app.d.ts"),
                crate::direct::render_app_dts(&surface.functions),
            )?;
            contract_text.insert_str(0, "/// <reference path=\"./exact-app.d.ts\" />\n");
        }
    }
    fs::write(stage.join("app.contract.d.ts"), &contract_text)?;
    Ok(contract_text)
}

/// Use the Contract compiler's source harness for a previously resolved app graph, also declaring
/// `exact:app` and `exact:table` when `direct` is present.
pub fn check_collected_with_direct(
    app: &Path,
    checker: &Path,
    modules: &BTreeMap<String, Vec<u8>>,
    contract_dts: &str,
    expected_sources: &[String],
    direct: Option<&crate::direct::DirectSurface>,
) -> Result<(), BuildError> {
    let dir = tempfile::tempdir()?;
    let stage = dir.path().canonicalize()?;
    let mut work = CheckerWork::default();
    work.package_target.set(crate::PackageTarget::Web);
    for (name, bytes) in modules {
        let path = Path::new(name);
        if path.extension().is_none_or(|ext| ext != "ts")
            || !path.components().all(|c| matches!(c, Component::Normal(_)))
            || matches!(name.as_str(), "app.contract.d.ts" | "__exact_check.ts")
        {
            return Err(BuildError::new(
                "contract-ts-input",
                format!("Invalid TypeScript input {name}"),
            ));
        }
        let dest = stage.join(path);
        fs::create_dir_all(dest.parent().unwrap())?;
        fs::write(dest, bytes)?;
        work.account(bytes.len());
    }
    // The page links no package here, but a file can import the types of one.
    for id in snapshot::package_imports(modules)? {
        crate::local::stage(app, &stage, &id, false, None)?;
    }
    let contract_text = write_contract_dts(&stage, contract_dts, direct)?;
    let source = fs::read_to_string(stage.join("app.ts"))?;
    let req = BuildRequest {
        app_dir: Path::new(""),
        entry_file: "app.ts",
        contract_dts: &contract_text,
        expected_sources,
        dep_root: None,
        grants: Default::default(),
        mode: BuildMode::Release,
    };
    check::run(
        checker,
        &stage,
        &req,
        &source,
        &|cmd| cmd.output(),
        None,
        &work,
    )?;
    Ok(())
}
