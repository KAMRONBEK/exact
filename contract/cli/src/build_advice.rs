//! Compilation and advice share a loaded program while retaining separate diagnostics.

use crate::lowered::{Outputs, WholePlan};
use crate::PreflightDiagnostic;
use crate::{
    app_root, read_source, sources, surface, warning_rank, CompileError, SurfaceFindings, Warned,
};
use contract_lower::LoweredPlan;
use contract_syntax::File;
use exact_plan::collection::Declaration;
use std::path::Path;

type Found<T> = Result<T, Vec<CompileError>>;

/// A compilation and the CLI's independent surface and clock advice.
pub struct Advised {
    /// The plan or refusals, with lowering's warnings in rank order.
    pub compiled: Warned,
    /// Surface findings, including whether their declaration is stale.
    pub surfaces: Found<SurfaceFindings>,
    /// Non-blocking resource clock warnings, absent when loading was refused.
    pub clocks: Vec<CompileError>,
    /// The collection of an app that a target with the collection port publishes.
    pub declaration: Option<Declaration>,
}

/// Compile and collect CLI advice from one source load. Syntax refusals still
/// allow partial checking, but suppress advice about the incomplete program.
///
/// Under `Profile::Terminal` the plan is lowered for the terminal and says
/// `surface terminal` (LLP 1101.003 D9), and what the terminal profile
/// refuses (LLP 1101 D2) is a warning: this is `contract build --surface
/// terminal`, which measures a GUI source on the terminal host (LLP 1121
/// stage 11 C). A terminal entry compiles through
/// [`crate::compile_path_terminal`], which refuses it.
pub fn compile_path_advised(
    path: &Path,
    mapped: bool,
    profile: contract_lower::Profile,
) -> Advised {
    let mut cx = crate::cx::CompileCx::empty();
    compile_in(&mut cx, path, mapped, profile, Purpose::Advice)
        .expect("advice has no admission diagnostics")
}

/// Run offline package preflight on the same source graph the build compiles.
pub fn compile_path_for_build(
    path: &Path,
    profile: contract_lower::Profile,
    target: Option<&str>,
) -> Result<Advised, Vec<PreflightDiagnostic>> {
    let mut cx = crate::cx::CompileCx::empty();
    compile_in(&mut cx, path, true, profile, Purpose::Build(target, None))
}

pub(crate) enum Purpose<'a> {
    Advice,
    #[cfg(feature = "ts-imports")]
    Types,
    Build(Option<&'a str>, Option<WholePlan<'a>>),
}

pub(crate) fn compile_in(
    cx: &mut crate::cx::CompileCx<'_>,
    path: &Path,
    mapped: bool,
    profile: contract_lower::Profile,
    purpose: Purpose<'_>,
) -> Result<Advised, Vec<PreflightDiagnostic>> {
    let mut refused = sources::Refused::default();
    let loaded = match app_root(path) {
        Ok(root) => {
            let loaded = match &purpose {
                Purpose::Build(target, _) => match sources::read_entry_source(cx, &root, path) {
                    Ok(source) => sources::load_admitted(
                        cx,
                        path,
                        &source,
                        &root,
                        &root,
                        &root.join("app.ts"),
                        &mut refused,
                        *target,
                        None,
                    )?,
                    Err(error) => Err(vec![error]),
                },
                _ => crate::read_source_in(cx, path)
                    .map_err(|error| vec![error])
                    .and_then(|text| {
                        sources::load_partial_in(cx, path, &text, &root, &mut refused)
                    }),
            };
            loaded.map(|(file, sources)| (root, file, sources))
        }
        Err(errors) => Err(errors),
    };
    let (root, file, mut sources) = match loaded {
        Ok(loaded) => loaded,
        Err(errors) => {
            let errors = refused.join::<()>(Err(errors)).unwrap_err();
            return Ok(Advised {
                surfaces: Err(errors.clone()),
                clocks: Vec::new(),
                compiled: (Err(errors), Vec::new()),
                declaration: None,
            });
        }
    };
    let collection = !file.collections().is_empty();
    let (surfaces, clocks) = if collection {
        (
            Ok(SurfaceFindings {
                findings: Vec::new(),
                newer: None,
            }),
            Vec::new(),
        )
    } else if refused.errors.is_empty() {
        (
            surface_advice(&root, &file, &sources),
            clock_advice(&file, &sources),
        )
    } else {
        (Err(refused.errors.clone()), Vec::new())
    };
    let mut warnings = Vec::new();
    if profile == contract_lower::Profile::Terminal && !collection {
        let unadmitted = crate::terminal::check(&file).err().unwrap_or_default();
        warnings.extend(unadmitted.into_iter().map(|e| CompileError {
            pass: "warning",
            ..sources.resolve(e)
        }));
    }
    let (target, whole, types) = match purpose {
        Purpose::Advice => (None, None, false),
        #[cfg(feature = "ts-imports")]
        Purpose::Types => (None, None, true),
        Purpose::Build(target, whole) => (target, whole, false),
    };
    // Like the language check, declarations need every arm and have no host to draw it.
    sources.allow_web_options = types || target == Some("web");
    let mut declaration = None;
    let compiled = crate::lowered::compile_loaded_lowered(
        cx,
        path,
        &root,
        file,
        sources,
        (
            mapped.into(),
            false,
            profile,
            // The Android host opens a collection beside the plan that every other step reads.
            target == Some("android"),
            contract_lower::ComponentTier::Frames,
            target,
        ),
        Outputs {
            warned: (!types).then_some(&mut warnings),
            whole,
            holes: None,
        },
        &mut refused,
    )
    .and_then(|(lowered, map)| match lowered {
        LoweredPlan::Ordinary(plan) => Ok((plan, map)),
        LoweredPlan::Collection(opened, _) => {
            let source = map.as_ref().expect("a publication captures its source map");
            if let Err(message) = crate::check_android_collection(&opened) {
                let place = source.collection_source();
                return Err(vec![CompileError {
                    pass: "lower",
                    id: "lower-collection-port".into(),
                    message,
                    span: place.map(|(_, _, span)| span).unwrap_or_default(),
                    file: place.map(|(path, ..)| path.into()),
                    related: Default::default(),
                }]);
            }
            declaration = Some(opened.declaration().clone());
            Ok((opened.into_plan(), map))
        }
    });
    if !refused.errors.is_empty() {
        warnings.clear();
    }
    warnings.sort_by_key(warning_rank);
    Ok(Advised {
        compiled: (refused.join(compiled), warnings),
        surfaces,
        clocks,
        declaration,
    })
}

/// [`crate::compile_path_for_rust`], giving `advise` the surface and clock advice from the
/// same load before the compile, which can still refuse.
pub fn compile_path_for_rust_advised(
    path: &Path,
    advise: impl FnOnce(Option<SurfaceFindings>, Vec<CompileError>),
) -> Found<(exact_plan::Plan, std::collections::BTreeSet<String>)> {
    crate::rust::compile_with(path, |root, file, sources| {
        if file.collections().is_empty() {
            advise(
                surface_advice(root, file, sources).ok(),
                clock_advice(file, sources),
            );
        }
    })
}

/// Surface findings for a complete program; unreadable sources or declarations refuse.
pub fn surface_findings(path: &Path) -> Found<SurfaceFindings> {
    let src = read_source(path).map_err(|e| vec![e])?;
    let root = app_root(path)?;
    let (file, sources) = sources::load(path, &src, &root)?;
    contract_lower::check_collection_port(&file).map_err(|e| sources.resolve(e.into()))?;
    surface_advice(&root, &file, &sources)
}

fn surface_advice(root: &Path, file: &File, sources: &sources::Sources) -> Found<SurfaceFindings> {
    let findings = match surface::arguments(root).map_err(|e| vec![e])? {
        Some(declared) => contract_analyze::check_surface_arguments(file, &declared)
            .err()
            .unwrap_or_default()
            .into_iter()
            .map(|e| sources.resolve(e.into()))
            .collect(),
        None => Vec::new(),
    };
    Ok(SurfaceFindings {
        findings,
        newer: surface::newer_rust(root),
    })
}

/// Non-blocking advice for resource arguments fed by a live frame clock.
/// Includes imported derives and functions, with the authored resource location.
pub fn resource_clock_warnings(path: &Path) -> Found<Vec<CompileError>> {
    let src = read_source(path).map_err(|e| vec![e])?;
    let root = app_root(path)?;
    let (file, sources) = sources::load(path, &src, &root)?;
    contract_lower::check_collection_port(&file).map_err(|e| sources.resolve(e.into()))?;
    Ok(clock_advice(&file, &sources))
}

fn clock_advice(file: &File, sources: &sources::Sources) -> Vec<CompileError> {
    contract_analyze::resource_clock_warnings(file)
        .into_iter()
        .map(|e| sources.resolve(e.into()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_loading_keeps_the_independent_passes_results() {
        let dir = std::env::temp_dir().join(format!("contract-advice-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("app.contract");
        let diagnostics =
            |errors: &[CompileError]| errors.iter().map(CompileError::to_json).collect::<Vec<_>>();
        for source in [
            "component App\n  view\n    text \"ok\"\n",
            "type Answer = {\n  n: number,\n}\ncomponent App:\n  derive clock = performanceNow()\n  resource answer = query(clock) as shape Answer\n  view:\n    text \"clock\"\n",
            "component App\n  state n = missing\n  view\n    text \"bad type\"\n",
            "component App\n  state n =\n  state m = missing\n  view\n    text \"partial\"\n",
            "use Missing from \"./absent.contract\"\ncomponent App\n  view\n    text \"missing file\"\n",
        ] {
            std::fs::write(&path, source).unwrap();
            sources::LOADS.with(|loads| loads.set(0));
            let advised = compile_path_advised(&path, true, contract_lower::Profile::Web);
            assert_eq!(sources::LOADS.with(|loads| loads.get()), 1);
            sources::LOADS.with(|loads| loads.set(0));
            let mut rust_clocks = Vec::new();
            let mut rust_surfaces = None;
            let rust = compile_path_for_rust_advised(&path, |surfaces, clocks| {
                rust_surfaces = surfaces;
                rust_clocks = clocks;
            });
            assert_eq!(sources::LOADS.with(|loads| loads.get()), 1);
            assert_eq!(rust.is_ok(), advised.compiled.0.is_ok());
            assert_eq!(diagnostics(&rust_clocks), diagnostics(&advised.clocks));
            assert_eq!(rust_surfaces.is_some(), advised.surfaces.is_ok());
            let (compiled, warnings) = crate::compile_path_all_warned(&path, true);
            assert_eq!(diagnostics(&warnings), diagnostics(&advised.compiled.1));
            match (compiled, advised.compiled.0) {
                (Ok((plan, map)), Ok((shared, shared_map))) => {
                    let bytes = plan.encode();
                    assert_eq!(bytes, shared.encode());
                    assert_eq!(map.unwrap().json(&bytes), shared_map.unwrap().json(&bytes));
                }
                (Err(a), Err(b)) => assert_eq!(diagnostics(&a), diagnostics(&b)),
                _ => panic!("shared loading changed admission"),
            }
            match (surface_findings(&path), advised.surfaces) {
                (Ok(a), Ok(b)) => {
                    assert_eq!(a.newer, b.newer);
                    assert_eq!(diagnostics(&a.findings), diagnostics(&b.findings));
                }
                (Err(a), Err(b)) => assert_eq!(diagnostics(&a), diagnostics(&b)),
                _ => panic!("shared loading changed surface advice"),
            }
            assert_eq!(diagnostics(&resource_clock_warnings(&path).unwrap_or_default()), diagnostics(&advised.clocks));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
