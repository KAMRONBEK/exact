//! Bundle one entry and validate the complete output inventory before reading it.
use super::*;

/// Both tools supply `import` for ESM and respect the manifest's condition order.
/// A stateless web call runs in a worker but uses the same packages as a page.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum PackageTarget {
    #[default]
    Native,
    NativeBrowser,
    Web,
}

impl PackageTarget {
    pub(super) fn condition(self) -> Option<&'static str> {
        match self {
            Self::Native => None,
            Self::NativeBrowser | Self::Web => Some("browser"),
        }
    }

    pub(super) fn configure(self, command: &mut Command) {
        if let Some(condition) = self.condition() {
            // Explicit conditions also keep esbuild from adding its own `module` condition.
            command.arg(format!("--conditions={condition}"));
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::NativeBrowser => "native (browser fallback)",
            Self::Web => "web (browser)",
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Target {
    Native {
        allow_direct: bool,
    },
    /// Keep the package imports visible until we know which bindings this source uses.
    Source,
    Packages,
}

pub(super) fn run_bundler(
    tools: &Tools,
    snapshot: &snapshot::Snapshot,
    req: &BuildRequest<'_>,
    entry: &str,
    public_env: &PublicEnv,
    output: &ToolOutput<'_>,
    target: Target,
) -> Result<(Metafile, Output), BuildError> {
    let stage = snapshot.path();
    let bun = tools.bundles_with_bun();
    let mut bindings = bindings::Bindings::default();
    if snapshot.work.reader {
        bindings.alias.push(("exact:fetch", "__exact_fetch.mjs"));
        bindings.inject.push("__exact_decoder.mjs");
    }
    if stage.join(ACTOR_GLOBALS).is_file() {
        bindings.inject.push(ACTOR_GLOBALS);
    }
    let defines = define_args(req.mode, public_env);
    // Ibex binds virtual imports under the entry grants.
    let capabilities = [
        HTTP_CAPABILITY,
        secrets::IMPORT,
        direct::APP_CAPABILITY,
        direct::TABLE_CAPABILITY,
    ];
    let external = capabilities
        .into_iter()
        .filter(|_| matches!(target, Target::Native { .. }));
    let mut command;
    if bun {
        // Bun omits maps from its metafile. A second pass must supply its own files.
        for name in [BUNDLE_FILENAME, MAP, "meta.json"] {
            match fs::remove_file(stage.join(name)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
        }
        command = bun::build(&tools.bundler, stage, defines)?;
        command
            .args(external.map(|id| format!("--external={id}")))
            .arg("--outdir=.")
            .arg(format!("--entry-naming={BUNDLE_FILENAME}"));
    } else {
        command = Command::new(&tools.bundler);
        command
            .args([
                "--bundle",
                // Ibex supports public fields. Lowering them creates a helper with
                // a dynamic key that admission must refuse.
                "--supported:class-field=true",
                if target == Target::Packages {
                    "--platform=browser"
                } else {
                    "--platform=neutral"
                },
                if target == Target::Packages {
                    "--main-fields=browser,module,main"
                } else {
                    "--main-fields=module,main"
                },
                "--sources-content=false",
                "--tsconfig-raw={}",
                "--format=esm",
            ])
            .args(external.map(|id| format!("--external:{id}")))
            .args(bindings.esbuild_args())
            .args(defines)
            .arg(format!("--target={TARGET_ECMASCRIPT_EDITION}"))
            .arg(format!("--outfile={BUNDLE_FILENAME}"));
    }
    if target == Target::Source {
        command.arg("--packages=external");
    }
    let packages = snapshot.work.package_target.get();
    packages.configure(&mut command);
    let mut linked = if bun && target != Target::Source {
        bindings.link(stage, packages.condition().is_none())?
    } else {
        Default::default()
    };
    let out = output(
        command
            .arg(format!("./{entry}"))
            .args([
                "--minify-syntax",
                "--sourcemap=external",
                "--metafile=meta.json",
            ])
            .env_remove("NODE_PATH")
            .current_dir(stage),
    );
    linked.restore()?;
    let out = out.map_err(|error| cannot_start(&tools.bundler, error))?;
    if !out.status.success() {
        let mut why = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        // The stage leaves the declarations out, so only a module that runs asks for them.
        let unresolved =
            |line: &str| line.contains("Could not resolve") && line.contains("app.contract\"");
        if why.lines().any(unresolved) {
            why = format!(
                "`app.contract` {}\n{why}",
                crate::contract_types::ONLY_TYPES
            );
        }
        return Err(bundle_error(why));
    }
    let mut meta = checked_metafile(stage, bun)?;
    linked.check(meta.inputs.keys())?;
    // Bun prefixes output paths with ./ and omits external maps from the metafile.
    if bun {
        for name in [BUNDLE_FILENAME, MAP] {
            if let Some(value) = meta.outputs.remove(&format!("./{name}")) {
                if meta.outputs.insert(name.into(), value).is_some() {
                    return Err(bundle_error("duplicate bundler output"));
                }
            }
        }
        if stage.join(MAP).is_file() {
            linked.finish_map(&stage.join(MAP), "")?;
            meta.outputs.entry(MAP.into()).or_default();
        }
    }
    let output_names: Vec<_> = meta.outputs.keys().map(String::as_str).collect();
    if output_names != [BUNDLE_FILENAME, MAP] {
        return Err(bundle_error(format!(
            "expected only {BUNDLE_FILENAME} and its source map, got {output_names:?}"
        )));
    }
    let mut out: Output = serde_json::from_value(meta.outputs.remove(BUNDLE_FILENAME).unwrap())
        .map_err(|e| bundle_error(format!("invalid bundle metadata: {e}")))?;
    if bun {
        // Bun also lists the modules that tree shaking removed.
        out.inputs.retain(|_, input| input.bytes_in_output > 0);
        // Bun lists external imports on inputs, even when tree shaking removes them.
        // Check the references the emitted module actually retains.
        let source = out.read_source(stage, exact_js_ibex_compile::max_bundle_source_bytes())?;
        let arena = oxc_allocator::Allocator::default();
        let parsed = oxc_parser::Parser::new(&arena, &source, oxc_span::SourceType::mjs()).parse();
        if let Some(error) = parsed.diagnostics.first() {
            return Err(bundle_error(format!(
                "invalid JavaScript from Bun: {error}"
            )));
        }
        if !parsed.module_record.dynamic_imports.is_empty() {
            return Err(bundle_error(
                "forbidden dynamic import in the native bundle",
            ));
        }
        out.imports = parsed
            .module_record
            .requested_modules
            .keys()
            .map(|name| Import {
                path: name.as_str().into(),
            })
            .collect();
    }
    if target == Target::Source {
        return Ok((meta, out));
    }
    if out.imports.iter().any(|import| {
        let Target::Native { allow_direct } = target else {
            return true;
        };
        !matches!(import.path.as_str(), HTTP_CAPABILITY | secrets::IMPORT)
            && !(allow_direct
                && matches!(
                    import.path.as_str(),
                    direct::APP_CAPABILITY | direct::TABLE_CAPABILITY
                ))
    }) {
        let paths: Vec<_> = out
            .imports
            .iter()
            .map(|import| import.path.as_str())
            .collect();
        return Err(bundle_error(format!(
            "forbidden external/dynamic imports: {paths:?}"
        )));
    }
    Ok((meta, out))
}
