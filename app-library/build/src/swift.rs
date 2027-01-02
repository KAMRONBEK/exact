//! Swift 6 compilation and checking for `app.swift` on Apple targets, caching `ExactApp` and
//! generated `ExactTypes` modules so edits recompile only `app.swift` and `ExactEntry.swift`
//! (LLP 1279 D1, D4, D6).

use crate::{
    apple_target, apple_triple, cached, codegen::ContractPlans, codegen_packages,
    codegen_packages_swift, codegen_swift, collect_ext, depends, direct, direct_swift, env_value,
    fingerprint, ir, is_system_path, run, swift_pkg, write_changed, write_depfile, xcrun_sdk_path,
    Built, Language, Package,
};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

/// Swift and the Objective-C runtime know the class by its module and type name.
/// Dynamic libraries share an entry symbol, so the package identifies the module.
pub(super) fn module_name(app: &Path) -> String {
    let Some(package) = crate::provider_package(&app.join("app.swift")) else {
        return "ExactAppUser".to_owned();
    };
    let name = package
        .trim_start_matches('@')
        .replace('_', "_u")
        .replace('-', "_h")
        .replace('/', "_s");
    format!("ExactModule_{name}")
}

/// Swift records the actual module name in runtime type metadata. All
/// compilations for one library must resolve the same three imports.
#[derive(Clone, Copy, Default)]
pub(super) struct Kit<'a>(Option<&'a str>);

impl<'a> Kit<'a> {
    pub(super) fn new(symbol: &'a str) -> Self {
        Self((symbol != Language::Swift.entry_symbol()).then_some(symbol))
    }

    pub(super) fn name(self, base: &str) -> String {
        match self.0 {
            Some(symbol) => format!("{base}_{symbol}"),
            None => base.to_owned(),
        }
    }

    pub(super) fn entry(self, source: &str, kind: crate::CrateType) -> String {
        // Each dynamic library is opened by its own handle at the SDK symbol.
        match (kind, self.0) {
            (crate::CrateType::StaticLib, Some(symbol)) => {
                source.replace(Language::Swift.entry_symbol(), symbol)
            }
            _ => source.to_owned(),
        }
    }

    pub(super) fn apply(self, cmd: &mut Command) {
        if self.0.is_some() {
            for base in ["ExactApp", "ExactTypes", "ExactPackages"] {
                cmd.arg("-module-alias")
                    .arg(format!("{base}={}", self.name(base)));
            }
        }
    }
}

fn swiftc_base(
    sdk_path: &Path,
    swift_target: &str,
    module_cache: &Path,
    c_include: &Path,
    release: bool,
) -> Command {
    let mut cmd = Command::new("xcrun");
    cmd.args([
        "swiftc",
        "-swift-version",
        "6",
        "-enable-upcoming-feature",
        "NonisolatedNonsendingByDefault",
        "-sdk",
    ])
    .arg(sdk_path)
    .args(["-target", swift_target, "-module-cache-path"])
    .arg(module_cache)
    .args(["-parse-as-library", "-I"])
    .arg(c_include)
    .args(if release {
        &["-O", "-whole-module-optimization", "-gline-tables-only"][..]
    } else {
        &["-Onone", "-gline-tables-only"][..]
    });
    cmd
}

/// Discovers `app.swift`, all sibling `.swift` files directly in `app` (excluding
/// `Package.swift`), and explicit `code.swift.sources`.
pub(crate) fn collect_swift_sources(
    app: &Path,
    main_source: &Path,
    cfg: &swift_pkg::SwiftConfig,
) -> Result<Vec<PathBuf>, String> {
    let clean = |p: PathBuf| crate::c::msvc_path(&p.canonicalize().unwrap_or(p));
    let main_canon = clean(main_source.to_path_buf());
    let mut out = vec![main_canon.clone()];
    let mut siblings = Vec::new();
    if let Ok(entries) = fs::read_dir(app) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("swift") {
                if p.file_name().and_then(|n| n.to_str()) == Some("Package.swift") {
                    continue;
                }
                let canon = clean(p);
                if canon != main_canon {
                    siblings.push(canon);
                }
            }
        }
    }
    siblings.sort();
    for s in siblings {
        if !out.contains(&s) {
            out.push(s);
        }
    }
    for s in &cfg.sources {
        let canon = clean(s.clone());
        if !out.contains(&canon) {
            out.push(canon);
        }
    }
    Ok(out)
}

/// Renders `(ExactTypes.swift, ExactEntry.swift, Option<ExactPackages.swift>)` for `app.swift`
/// from `plans` via the shared language-neutral [`ir::AppIr`].
pub(crate) fn render_swift_generated_for(
    app: &Path,
    plans: &ContractPlans,
    target: &str,
) -> Result<(String, String, Option<String>), String> {
    let (decl, combined) = swift_exports(app, target)?;
    let shapes = direct::contract_shapes(app)?;
    let (direct_surface, labels) = direct_swift::inspect_swift_direct(&combined, &decl, &shapes)?;
    let decl = decl.for_entry(&crate::entry_path(app, Language::Swift));
    let app_ir = ir::build(plans, &decl, &direct_surface)?;
    let types_src = codegen_swift::render_swift_types(&app_ir);
    let entry_src = codegen_swift::render_swift_entry(&app_ir, &labels);
    let used = codegen_packages::used_packages(app, crate::Language::Swift, Some(plans));
    let packages_src = if used.is_empty() {
        None
    } else {
        Some(codegen_packages_swift::render_packages_swift(&used)?)
    };
    Ok((types_src, entry_src, packages_src))
}

/// Combined generated Swift source for the web cache key.
pub fn swift_types_source(app: &Path, plans: &ContractPlans) -> Result<String, String> {
    swift_types_for(app, plans, "wasm32-unknown-unknown")
}

pub(crate) fn swift_types_for(
    app: &Path,
    plans: &ContractPlans,
    target: &str,
) -> Result<String, String> {
    let (types, entry, packages) = render_swift_generated_for(app, plans, target)?;
    let mut out = format!("{types}\n// --- ENTRY ---\n{entry}");
    if let Some(pkg) = packages {
        out.push_str("\n// --- PACKAGES ---\n");
        out.push_str(&pkg);
    }
    Ok(out)
}

impl Package<'_> {
    pub(crate) fn check_swift(&self, source: &Path, release: bool) -> Result<(), String> {
        if self.target.contains("android") {
            return self.check_swift_android(source, release);
        }
        if self.target.starts_with("wasm32") {
            return self.check_swift_wasm(source, release);
        }
        if self.target.contains("linux") || self.target.contains("windows") {
            return self.check_swift_desktop(source, release);
        }
        let plans = self.plans.ok_or_else(|| {
            "app.swift requires compiled Contract plans for ExactTypes.".to_owned()
        })?;
        let (sdk, swift_target) = apple_swift_target(self.target, self.env)?;
        let sdk_path = xcrun_sdk_path(sdk)?;
        let module_cache = self.work.join("swift-module-cache");
        let sdk_out = self
            .work
            .join("swift-sdk")
            .join(&swift_target)
            .join("debug");
        let out_dir = self.work.join("swift").join(self.target).join("check");
        let types_out = out_dir.join("types");
        for dir in [&module_cache, &sdk_out, &out_dir, &types_out] {
            fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }

        let cfg = swift_pkg::load_swift_config(self.app, self.target)?;
        let deps = swift_pkg::prepare_swift_deps(
            self.app,
            self.work,
            sdk,
            &sdk_path,
            &swift_target,
            &cfg,
            release,
        )?;

        let swift_root = self.root.join("app-library/swift");
        let c_include = swift_root.join("Sources/CExactLibrary");
        let sdk_sources = collect_ext(&swift_root.join("Sources/ExactApp"), "swift")?;
        let abi_header = self.root.join("app-library/abi/include/exact_library.h");
        let _ = ensure_exact_app_sdk(
            Kit::default(),
            &sdk_out,
            &sdk_path,
            &swift_target,
            &module_cache,
            &c_include,
            &abi_header,
            &sdk_sources,
            false,
        )?;

        let (types_src, entry_src, packages_src) =
            render_swift_generated_for(self.app, plans, self.target)?;
        let _ = ensure_exact_types_module(
            Kit::default(),
            &types_out,
            &sdk_out,
            &sdk_path,
            &swift_target,
            &module_cache,
            &c_include,
            &types_src,
            false,
        )?;
        let packages_out = out_dir.join("packages");
        let has_packages = if let Some(pkg_src) = &packages_src {
            fs::create_dir_all(&packages_out)
                .map_err(|e| format!("{}: {e}", packages_out.display()))?;
            let _ = ensure_exact_packages_module(
                Kit::default(),
                &packages_out,
                &sdk_out,
                &sdk_path,
                &swift_target,
                &module_cache,
                &c_include,
                pkg_src,
                false,
            )?;
            true
        } else {
            false
        };

        let all_sources = collect_swift_sources(self.app, source, &cfg)?;
        let entry_swift = out_dir.join("ExactEntry.swift");
        write_changed(&entry_swift, &entry_src)?;

        let mut cmd = swiftc_base(&sdk_path, &swift_target, &module_cache, &c_include, false);
        cmd.args([
            "-typecheck",
            "-module-name",
            &crate::swift::module_name(self.app),
            "-I",
        ])
        .arg(&sdk_out)
        .arg("-I")
        .arg(&types_out);
        if has_packages {
            cmd.arg("-I").arg(&packages_out);
        }
        cmd.args(&deps.swiftc_flags)
            .args(&all_sources)
            .arg(&entry_swift);
        run(cmd, "check app.swift")
    }

    pub(crate) fn build_swift(
        &self,
        release: bool,
        source: &Path,
        symbol: &str,
    ) -> Result<Built, String> {
        if self.target.contains("android") {
            return self.build_swift_android(release, source, symbol);
        }
        if self.target.starts_with("wasm32") {
            return self.build_swift_wasm(release, source);
        }
        if self.target.contains("linux") || self.target.contains("windows") {
            return self.build_swift_desktop(release, source, symbol);
        }
        let plans = self.plans.ok_or_else(|| {
            "app.swift requires compiled Contract plans for ExactTypes.".to_owned()
        })?;
        let (sdk, swift_target) = apple_swift_target(self.target, self.env)?;
        let sdk_path = xcrun_sdk_path(sdk)?;
        let mode = if release { "release" } else { "debug" };
        let module_cache = self.work.join("swift-module-cache");
        let sdk_out = self.work.join("swift-sdk").join(&swift_target).join(mode);
        let out_dir = self.work.join("swift").join(self.target).join(mode);
        let types_out = out_dir.join("types");
        for dir in [&module_cache, &sdk_out, &out_dir, &types_out] {
            fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }

        let cfg = swift_pkg::load_swift_config(self.app, self.target)?;
        let deps = swift_pkg::prepare_swift_deps(
            self.app,
            self.work,
            sdk,
            &sdk_path,
            &swift_target,
            &cfg,
            release,
        )?;

        let swift_root = self.root.join("app-library/swift");
        let c_include = swift_root.join("Sources/CExactLibrary");
        let sdk_sources = collect_ext(&swift_root.join("Sources/ExactApp"), "swift")?;
        let abi_header = self.root.join("app-library/abi/include/exact_library.h");
        let kit = Kit::new(symbol);
        let sdk_lib = ensure_exact_app_sdk(
            kit,
            &sdk_out,
            &sdk_path,
            &swift_target,
            &module_cache,
            &c_include,
            &abi_header,
            &sdk_sources,
            release,
        )?;

        let (types_src, entry_src, packages_src) =
            render_swift_generated_for(self.app, plans, self.target)?;
        let types_lib = ensure_exact_types_module(
            kit,
            &types_out,
            &sdk_out,
            &sdk_path,
            &swift_target,
            &module_cache,
            &c_include,
            &types_src,
            release,
        )?;
        let packages_out = out_dir.join("packages");
        let packages_lib = if let Some(pkg_src) = &packages_src {
            fs::create_dir_all(&packages_out)
                .map_err(|e| format!("{}: {e}", packages_out.display()))?;
            Some(ensure_exact_packages_module(
                kit,
                &packages_out,
                &sdk_out,
                &sdk_path,
                &swift_target,
                &module_cache,
                &c_include,
                pkg_src,
                release,
            )?)
        } else {
            None
        };

        let all_sources = collect_swift_sources(self.app, source, &cfg)?;
        let entry_swift = out_dir.join("ExactEntry.swift");
        write_changed(&entry_swift, &kit.entry(&entry_src, self.crate_type))?;

        let app_obj = out_dir.join("app_swift.o");
        let mut cmd = swiftc_base(&sdk_path, &swift_target, &module_cache, &c_include, release);
        kit.apply(&mut cmd);
        let module_name = crate::swift::module_name(self.app);
        cmd.args([
            "-emit-object",
            "-whole-module-optimization",
            "-module-name",
            &module_name,
            "-I",
        ])
        .arg(&sdk_out)
        .arg("-I")
        .arg(&types_out);
        if packages_lib.is_some() {
            cmd.arg("-I").arg(&packages_out);
        }
        cmd.args(&deps.swiftc_flags)
            .args(["-emit-dependencies", "-o"])
            .arg(&app_obj)
            .args(&all_sources)
            .arg(&entry_swift);
        run(cmd, "compile app.swift")?;

        let library = out_dir.join(self.crate_type.artifact(self.target));
        if self.crate_type == crate::CrateType::Cdylib {
            let apple = apple_target(self.target)?;
            let req = crate::capabilities::minimum_os("swift", crate::Host::Macos)
                .expect("swift minimum OS requirement in capabilities.toml");
            let min = env_value(self.env, apple.min_env).unwrap_or(req.version);
            let triple = apple_triple(self.target, apple.clang_system, min, apple.simulator);
            let mut link = Command::new("xcrun");
            link.args([
                "--sdk",
                apple.sdk,
                "clang",
                "-target",
                &triple,
                "-dynamiclib",
                "-O1",
            ])
            .arg(&app_obj)
            .arg(&types_lib)
            .args(packages_lib.iter())
            .arg(&sdk_lib)
            .args(&deps.archives)
            .arg("-L")
            .arg(sdk_path.join("usr/lib/swift"));
            if self.target.ends_with("-darwin") {
                link.args(["-L", "/usr/lib/swift", "-Wl,-rpath,/usr/lib/swift"]);
            }
            let mut has_dynamic_fw = false;
            for fw in &deps.frameworks {
                if !swift_pkg::framework_is_static(fw) {
                    has_dynamic_fw = true;
                    let fw_dir = out_dir.join("Frameworks");
                    fs::create_dir_all(&fw_dir)
                        .map_err(|e| format!("{}: {e}", fw_dir.display()))?;
                    let dest = fw_dir.join(fw.file_name().ok_or("framework missing filename")?);
                    copy_dir_preserving_symlinks(fw, &dest)?;
                    let mut sign = Command::new("/usr/bin/codesign");
                    sign.args(["--force", "--sign", "-"]).arg(&dest);
                    run(sign, "codesign Swift package framework")?;
                }
            }
            for bundle in &deps.resource_bundles {
                let dest = out_dir.join(
                    bundle
                        .file_name()
                        .ok_or("resource bundle missing filename")?,
                );
                copy_dir_preserving_symlinks(bundle, &dest)?;
            }
            if has_dynamic_fw {
                link.arg("-Wl,-rpath,@loader_path/Frameworks");
            }
            link.args(&deps.link_flags)
                .args([
                    "-Wl,-adhoc_codesign",
                    "-Wl,-dead_strip",
                    "-Wl,-exported_symbol,_exact_library_swift",
                    "-o",
                ])
                .arg(&library);
            run(link, "link app.swift")?;
        } else {
            let mut libtool = Command::new("xcrun");
            libtool
                .args(["libtool", "-static", "-o"])
                .arg(&library)
                .arg(&app_obj)
                .arg(&types_lib)
                .args(packages_lib.iter())
                .arg(&sdk_lib)
                .args(&deps.archives);
            run(libtool, "archive app.swift")?;
        }

        let work_canon = self
            .work
            .canonicalize()
            .unwrap_or_else(|_| self.work.into());
        let sdk_canon = sdk_path.canonicalize().unwrap_or_else(|_| sdk_path.clone());
        let mut watched: BTreeSet<PathBuf> = all_sources.into_iter().collect();
        for w in deps.watch_files {
            watched.insert(w.canonicalize().unwrap_or(w));
        }
        for cf in &plans.contract_files {
            watched.insert(cf.canonicalize().unwrap_or_else(|_| cf.clone()));
        }
        if let Ok(raw_dep) = fs::read_to_string(out_dir.join(format!("{module_name}.d"))) {
            for dep in depends(&raw_dep) {
                let canon = dep.canonicalize().unwrap_or(dep);
                if !canon.starts_with(&sdk_canon)
                    && !canon.starts_with(&work_canon)
                    && !is_system_path(&canon)
                {
                    watched.insert(canon);
                }
            }
        }
        let files: Vec<_> = watched.into_iter().collect();
        write_depfile(&library, files.iter().map(PathBuf::as_path))?;
        Ok(Built {
            library,
            files,
            link_flags: deps.link_flags,
            resource_bundles: deps.resource_bundles,
            frameworks: deps.frameworks,
        })
    }
}

fn copy_dir_preserving_symlinks(src: &Path, dst: &Path) -> Result<(), String> {
    if dst.exists() || dst.is_symlink() {
        if dst.is_dir() && !dst.is_symlink() {
            fs::remove_dir_all(dst).map_err(|e| format!("{}: {e}", dst.display()))?;
        } else {
            fs::remove_file(dst).map_err(|e| format!("{}: {e}", dst.display()))?;
        }
    }
    let mut ditto = Command::new("/usr/bin/ditto");
    ditto.arg(src).arg(dst);
    run(ditto, "copy Swift package bundle")
}

fn swiftc_for_sdk(sdk_path: &Path) -> Option<PathBuf> {
    sdk_path
        .ancestors()
        .flat_map(|dir| {
            [
                dir.join("Toolchains/XcodeDefault.xctoolchain/usr/bin/swiftc"),
                dir.join("usr/bin/swiftc"),
            ]
        })
        .chain(std::iter::once(PathBuf::from("/usr/bin/swiftc")))
        .find(|p| p.is_file())
}

#[allow(clippy::too_many_arguments)]
fn ensure_exact_app_sdk(
    kit: Kit<'_>,
    sdk_out: &Path,
    sdk_path: &Path,
    swift_target: &str,
    module_cache: &Path,
    c_include: &Path,
    abi_header: &Path,
    sdk_sources: &[PathBuf],
    release: bool,
) -> Result<PathBuf, String> {
    let name = kit.name("ExactApp");
    let module_path = sdk_out.join(format!("{name}.swiftmodule"));
    let archive_path = sdk_out.join("libExactApp.a");
    let mut inputs = vec![
        abi_header.to_path_buf(),
        c_include.join("module.modulemap"),
        c_include.join("shim.h"),
    ];
    inputs.extend_from_slice(sdk_sources);

    let meta_owned: Vec<PathBuf> = [
        Some(sdk_path.join("SDKSettings.plist")),
        swiftc_for_sdk(sdk_path),
    ]
    .into_iter()
    .flatten()
    .filter(|p| p.is_file())
    .collect();
    let meta_refs: Vec<&Path> = meta_owned.iter().map(PathBuf::as_path).collect();
    let sdk_str = sdk_path.to_string_lossy();
    let mode = if release { "release" } else { "debug" };
    let stamp = fingerprint(&[&name, swift_target, &sdk_str, mode], &meta_refs, &inputs)?;
    cached(
        &sdk_out.join("stamp"),
        &stamp,
        module_path.is_file() && archive_path.is_file(),
        || {
            let mut cmd = swiftc_base(sdk_path, swift_target, module_cache, c_include, release);
            kit.apply(&mut cmd);
            cmd.args([
                "-warnings-as-errors",
                "-emit-library",
                "-static",
                "-emit-module",
                "-module-name",
                &name,
                "-emit-module-path",
            ])
            .arg(&module_path)
            .arg("-o")
            .arg(&archive_path)
            .args(sdk_sources);
            run(cmd, "compile ExactApp")
        },
    )?;
    Ok(archive_path)
}

#[allow(clippy::too_many_arguments)]
fn ensure_exact_types_module(
    kit: Kit<'_>,
    types_out: &Path,
    sdk_out: &Path,
    sdk_path: &Path,
    swift_target: &str,
    module_cache: &Path,
    c_include: &Path,
    types_src: &str,
    release: bool,
) -> Result<PathBuf, String> {
    let types_swift = types_out.join("ExactTypes.swift");
    let name = kit.name("ExactTypes");
    let module_path = types_out.join(format!("{name}.swiftmodule"));
    let archive_path = types_out.join("libExactTypes.a");
    write_changed(&types_swift, types_src)?;

    let sdk_stamp = fs::read_to_string(sdk_out.join("stamp")).unwrap_or_default();
    let mode = if release { "release" } else { "debug" };
    let stamp = fingerprint(
        &[&name, swift_target, mode, &sdk_stamp, types_src],
        &[],
        &[],
    )?;
    cached(
        &types_out.join("stamp"),
        &stamp,
        module_path.is_file() && archive_path.is_file(),
        || {
            let mut cmd = swiftc_base(sdk_path, swift_target, module_cache, c_include, release);
            kit.apply(&mut cmd);
            cmd.args([
                "-emit-library",
                "-static",
                "-emit-module",
                "-module-name",
                &name,
                "-I",
            ])
            .arg(sdk_out)
            .arg("-emit-module-path")
            .arg(&module_path)
            .arg("-o")
            .arg(&archive_path)
            .arg(&types_swift);
            run(cmd, "compile ExactTypes")
        },
    )?;
    Ok(archive_path)
}

#[allow(clippy::too_many_arguments)]
fn ensure_exact_packages_module(
    kit: Kit<'_>,
    packages_out: &Path,
    sdk_out: &Path,
    sdk_path: &Path,
    swift_target: &str,
    module_cache: &Path,
    c_include: &Path,
    packages_src: &str,
    release: bool,
) -> Result<PathBuf, String> {
    let pkg_swift = packages_out.join("ExactPackages.swift");
    let name = kit.name("ExactPackages");
    let module_path = packages_out.join(format!("{name}.swiftmodule"));
    let archive_path = packages_out.join("libExactPackages.a");
    write_changed(&pkg_swift, packages_src)?;

    let sdk_stamp = fs::read_to_string(sdk_out.join("stamp")).unwrap_or_default();
    let mode = if release { "release" } else { "debug" };
    let stamp = fingerprint(
        &[&name, swift_target, mode, &sdk_stamp, packages_src],
        &[],
        &[],
    )?;
    cached(
        &packages_out.join("stamp"),
        &stamp,
        module_path.is_file() && archive_path.is_file(),
        || {
            let mut cmd = swiftc_base(sdk_path, swift_target, module_cache, c_include, release);
            kit.apply(&mut cmd);
            cmd.args([
                "-emit-library",
                "-static",
                "-emit-module",
                "-module-name",
                &name,
                "-I",
            ])
            .arg(sdk_out)
            .arg("-emit-module-path")
            .arg(&module_path)
            .arg("-o")
            .arg(&archive_path)
            .arg(&pkg_swift);
            run(cmd, "compile ExactPackages")
        },
    )?;
    Ok(archive_path)
}

fn apple_swift_target(
    target: &str,
    env: &[(&str, &str)],
) -> Result<(&'static str, String), String> {
    let apple = apple_target(target).map_err(|_| format!("app.swift does not target {target}"))?;
    let host = match apple.sdk {
        "macosx" => crate::Host::Macos,
        "watchsimulator" | "watchos" => crate::Host::Watchos,
        _ => crate::Host::Ios,
    };
    let req = crate::capabilities::minimum_os("swift", host)
        .expect("swift minimum OS requirement in capabilities.toml");
    let min = env_value(env, apple.min_env).unwrap_or(req.version);
    if min
        .split('.')
        .next()
        .and_then(|p| p.parse::<u32>().ok())
        .is_none_or(|m| m < req.major)
    {
        return Err(req.refusal.into());
    }
    Ok((
        apple.sdk,
        apple_triple(target, apple.swift_system, min, apple.simulator),
    ))
}

pub(crate) fn swift_exports(
    app: &Path,
    target: &str,
) -> Result<(direct::ExportDecl, String), String> {
    let swift_path = app.join(Language::Swift.file_name());
    let text =
        fs::read_to_string(&swift_path).map_err(|e| format!("{}: {e}", swift_path.display()))?;
    let mut decl = direct_swift::parse_swift_export_header(&text)?;
    let cfg = swift_pkg::load_swift_config(app, target)?;
    let sources = collect_swift_sources(app, &swift_path, &cfg)?;
    let mut combined = text;
    for extra in sources.iter().skip(1) {
        if let Ok(s) = fs::read_to_string(extra) {
            combined.push('\n');
            combined.push_str(&s);
        }
    }
    decl.stream_sources = direct_swift::detect_swift_stream_sources(
        &combined,
        decl.app_type.as_deref(),
        &decl.sources,
    );
    Ok((decl, combined))
}
