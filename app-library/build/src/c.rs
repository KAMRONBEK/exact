//! C11 compilation and checking for `app.c` across Apple, Android, Linux, Windows MSVC, and
//! freestanding `wasm32` targets, using generated `exact_types.h` and optional `app.json`
//! `"code.c"` configuration (LLP 1279 D1, D4, D6).

use crate::{
    apple_target, apple_triple, code_config, codegen::ContractPlans, codegen_c, depends, direct,
    direct_c, env_value, ir, is_system_path, lock_work, run, write_changed, write_depfile, Built,
    CrateType, Language, Package,
};
use std::{
    collections::BTreeSet,
    ffi::OsString,
    fs,
    path::{Component, Path, PathBuf},
    process::Command,
};

pub(crate) fn find_unix_cc(target: &str, env: &[(&str, &str)]) -> String {
    let lower = target.replace('-', "_");
    if let Some(cc) = env_value(env, &format!("CC_{lower}")) {
        return cc.to_owned();
    }
    if target.contains("-linux-") && !target.contains("android") {
        for candidate in ["cc", "clang"] {
            if Command::new(candidate)
                .arg("--version")
                .output()
                .is_ok_and(|o| o.status.success())
            {
                return candidate.to_owned();
            }
        }
        return "cc".to_owned();
    }
    "clang".to_owned()
}

pub(crate) fn msvc_path(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{unc}"))
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        path.to_path_buf()
    }
}

pub(crate) fn find_msvc_tool(target: &str, tool: &str) -> Result<cc::Tool, String> {
    cc::windows_registry::find_tool(target, tool).ok_or_else(|| {
        format!(
            "Could not find MSVC `{tool}` for `{target}`. Install Visual Studio C++ Build Tools (the same toolchain Cargo uses on Windows)."
        )
    })
}

pub(crate) fn c_compiler(
    target: &str,
    env: &[(&str, &str)],
    scratch: &Path,
) -> Result<(Command, Option<Command>), String> {
    if target.starts_with("wasm32") {
        let mut cc = Command::new(find_wasm_clang(scratch)?);
        cc.args(["--target=wasm32", "-nostdlib", "-std=c11"]);
        return Ok((cc, None));
    }
    if target.contains("-apple-") {
        let apple = apple_target(target)?;
        let min = env_value(env, apple.min_env).unwrap_or(apple.default_min);
        let triple = apple_triple(target, apple.clang_system, min, apple.simulator);
        let mut cc = Command::new("xcrun");
        cc.args(["--sdk", apple.sdk, "clang", "-target", &triple, "-std=c11"]);
        let mut ar = Command::new("xcrun");
        ar.arg("ar");
        return Ok((cc, Some(ar)));
    }
    if target.ends_with("windows-gnu") {
        let tools = crate::kotlin_native::find_kotlin_native_tools(env)?;
        let mut cc = crate::kotlin_native_desktop::desktop_kn_cc(target, &tools, env)?;
        let ar = Command::new(Path::new(cc.get_program()).with_file_name("ar.exe"));
        cc.args(["-std=c11", "-ffunction-sections", "-fdata-sections"]);
        return Ok((cc, Some(ar)));
    }
    let lower = target.replace('-', "_");
    let mut cc = Command::new(find_unix_cc(target, env));
    cc.args([
        "-std=c11",
        "-fPIC",
        "-ffunction-sections",
        "-fdata-sections",
    ]);
    let ar = Command::new(env_value(env, &format!("AR_{lower}")).unwrap_or("ar"));
    Ok((cc, Some(ar)))
}

/// Renders `exact_types.h` for `app.c` from `plans` without invoking `clang`, used by build and
/// cache-key calculation on Web and hostless tests.
pub fn c_types_source(app: &Path, plans: &ContractPlans) -> Result<String, String> {
    let c_path = crate::entry_path(app, Language::C);
    let text = fs::read_to_string(&c_path).map_err(|e| format!("{}: {e}", c_path.display()))?;
    let decl = direct_c::parse_c_export_header(&text)?.for_entry(&c_path);
    let direct_surface = direct::inspect_lang(app, Language::C)?;
    let app_ir = ir::build(plans, &decl, &direct_surface)?;
    codegen_c::render_c(&app_ir)
}

fn resolve_c_libraries(
    cfg: &code_config::CodeConfig,
    target: &str,
) -> Result<(Vec<PathBuf>, Vec<String>), String> {
    let is_wasm = target.starts_with("wasm32");
    let is_apple = target.contains("-apple-");
    let is_msvc = target.contains("windows-msvc");
    let mut archives = Vec::new();
    let mut link_flags = Vec::new();
    for dep in &cfg.libraries {
        match dep {
            code_config::LibraryDep::Archive(path) => archives.push(path.clone()),
            code_config::LibraryDep::Framework(fw) => {
                if !is_apple {
                    return Err(format!(
                        "app.json: framework `{fw}.framework` in `code.c.libraries` is only supported on macOS and iOS."
                    ));
                }
                link_flags.push("-framework".into());
                link_flags.push(fw.clone());
            }
            code_config::LibraryDep::System(sys) => {
                if is_wasm {
                    return Err(format!(
                        "app.json: system library `{sys}` in `code.c.libraries` is not supported on the web."
                    ));
                }
                if is_msvc {
                    link_flags.push(if sys.ends_with(".lib") {
                        sys.clone()
                    } else {
                        format!("{sys}.lib")
                    });
                } else {
                    link_flags.push(format!("-l{sys}"));
                }
            }
            code_config::LibraryDep::Named { name, .. } => {
                return Err(format!(
                    "app.json: named dependency `{name}` in `code.c.libraries` is not used by C; list `.c` files in `sources`, header folders in `includes`, and `.a` or library names in `libraries`."
                ));
            }
        }
    }
    Ok((archives, link_flags))
}

pub(crate) fn msvc_include_roots(tool: &cc::Tool) -> Vec<PathBuf> {
    tool.get_envs()
        .find(|(k, _)| k.eq_ignore_ascii_case("INCLUDE"))
        .map(|(_, v)| std::env::split_paths(v).collect())
        .unwrap_or_default()
}

fn is_msvc_system_header(path: &Path, roots: &[PathBuf]) -> bool {
    if is_system_path(path) {
        return true;
    }
    let lower = path.to_string_lossy().to_ascii_lowercase();
    roots.iter().any(|root| {
        let root_lower = root.to_string_lossy().to_ascii_lowercase();
        !root_lower.is_empty() && lower.starts_with(&root_lower)
    })
}

pub(crate) fn parse_show_includes(output: &str, roots: &[PathBuf], base: &Path) -> Vec<PathBuf> {
    let mut watched = BTreeSet::new();
    for line in output.lines() {
        let Some(rest) = line.trim_start().strip_prefix("Note: including file:") else {
            continue;
        };
        let raw = PathBuf::from(rest.trim());
        let resolved = normalize_lexical(&if raw.is_absolute() {
            raw
        } else {
            base.join(raw)
        });
        if is_msvc_system_header(&resolved, roots) {
            continue;
        }
        watched.insert(resolved);
    }
    watched.into_iter().collect()
}

impl Package<'_> {
    fn prepare_c_types(&self, out_dir: &Path, symbol: &str) -> Result<PathBuf, String> {
        let plans = self.plans.ok_or_else(|| {
            "app.c requires compiled Contract plans for exact_types.h.".to_owned()
        })?;
        let types_dir = out_dir.join("include");
        fs::create_dir_all(&types_dir).map_err(|e| format!("{}: {e}", types_dir.display()))?;
        let header = c_types_source(self.app, plans)?;
        let header = if symbol == crate::Language::C.entry_symbol() {
            header
        } else {
            format!("#define exact_library_c {symbol}\n{header}")
        };
        write_changed(&types_dir.join("exact_types.h"), &header)?;
        let used_pkgs =
            crate::codegen_packages::used_packages(self.app, crate::Language::C, Some(plans));
        let pkg_header = crate::codegen_packages::render_packages_c(&used_pkgs)?;
        write_changed(&types_dir.join("exact_packages.h"), &pkg_header)?;
        Ok(types_dir)
    }

    pub(crate) fn check_c(&self, source: &Path) -> Result<(), String> {
        let out_dir = self.work.join("c").join(self.target).join("check");
        fs::create_dir_all(&out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;
        let types_dir = self.prepare_c_types(&out_dir, crate::Language::C.entry_symbol())?;
        let cfg = code_config::load(self.app, "c", self.target)?;
        let _ = resolve_c_libraries(&cfg, self.target)?;
        let abi_include = self.root.join("app-library/abi/include");
        let c_include = self.root.join("app-library/c");
        let source = source
            .canonicalize()
            .map_err(|e| format!("{}: {e}", source.display()))?;

        let mut units = vec![source];
        for extra in &cfg.sources {
            if !units.contains(extra) {
                units.push(extra.clone());
            }
        }
        if self.target.contains("windows-msvc") {
            let cl_tool = find_msvc_tool(self.target, "cl.exe")?;
            let types_msvc = msvc_path(&types_dir);
            let abi_msvc = msvc_path(&abi_include);
            let c_msvc = msvc_path(&c_include);
            for unit in &units {
                let mut cl = cl_tool.to_command();
                cl.args(["/nologo", "/std:c11", "/Zs", "/we4133"])
                    .arg("/I")
                    .arg(&types_msvc)
                    .arg("/I")
                    .arg(&abi_msvc)
                    .arg("/I")
                    .arg(&c_msvc);
                for inc in &cfg.includes {
                    cl.arg("/I").arg(msvc_path(inc));
                }
                for flag in &cfg.flags {
                    cl.arg(flag);
                }
                cl.arg(msvc_path(unit));
                run(cl, "check app.c")?;
            }
            return Ok(());
        }
        for unit in &units {
            let (mut cc, _) = c_compiler(self.target, self.env, &out_dir)?;
            cc.arg("-fsyntax-only")
                .arg("-Werror=incompatible-pointer-types")
                .arg("-I")
                .arg(&types_dir)
                .arg("-I")
                .arg(&abi_include)
                .arg("-I")
                .arg(&c_include);
            for inc in &cfg.includes {
                cc.arg("-I").arg(inc);
            }
            for flag in &cfg.flags {
                cc.arg(flag);
            }
            cc.arg(unit);
            run(cc, "check app.c")?;
        }
        Ok(())
    }

    pub(crate) fn build_c(
        &self,
        release: bool,
        source: &Path,
        symbol: &str,
    ) -> Result<Built, String> {
        let mode = if release { "release" } else { "debug" };
        let out_dir = self.work.join("c").join(self.target).join(mode);
        let obj_dir = out_dir.join("obj");
        fs::create_dir_all(&obj_dir).map_err(|e| format!("{}: {e}", obj_dir.display()))?;
        let types_dir = self.prepare_c_types(&out_dir, symbol)?;
        let cfg = code_config::load(self.app, "c", self.target)?;
        let (archives, link_flags) = resolve_c_libraries(&cfg, self.target)?;

        let library = out_dir.join(self.crate_type.artifact(self.target));
        let abi_include = self.root.join("app-library/abi/include");
        let c_include = self.root.join("app-library/c");
        let source = source
            .canonicalize()
            .map_err(|e| format!("{}: {e}", source.display()))?;
        let app_abs = self
            .app
            .canonicalize()
            .unwrap_or_else(|_| self.app.to_path_buf());
        let work_abs = self
            .work
            .canonicalize()
            .unwrap_or_else(|_| self.work.to_path_buf());

        let mut units = vec![source.clone()];
        for extra in &cfg.sources {
            if !units.contains(extra) {
                units.push(extra.clone());
            }
        }

        if self.target.contains("windows-msvc") {
            let cl_tool = find_msvc_tool(self.target, "cl.exe")?;
            let include_roots = msvc_include_roots(&cl_tool);
            let types_msvc = msvc_path(&types_dir);
            let abi_msvc = msvc_path(&abi_include);
            let c_msvc = msvc_path(&c_include);
            let app_msvc = msvc_path(&app_abs);
            let work_msvc = msvc_path(&work_abs);
            let lib_msvc = msvc_path(&library);
            let mut objects = Vec::with_capacity(units.len());
            let mut watched: BTreeSet<PathBuf> = BTreeSet::new();
            for (idx, unit) in units.iter().enumerate() {
                let obj = msvc_path(&obj_dir.join(format!("u{idx}.obj")));
                let unit_msvc = msvc_path(unit);
                let mut fo = OsString::from("/Fo");
                fo.push(&obj);
                let mut cl = cl_tool.to_command();
                cl.args(["/nologo", "/std:c11", "/c", "/MT", "/Gy"])
                    .arg(if release { "/O2" } else { "/Od" })
                    .arg("/I")
                    .arg(&types_msvc)
                    .arg("/I")
                    .arg(&abi_msvc)
                    .arg("/I")
                    .arg(&c_msvc);
                for inc in &cfg.includes {
                    cl.arg("/I").arg(msvc_path(inc));
                }
                for flag in &cfg.flags {
                    cl.arg(flag);
                }
                cl.arg("/showIncludes").arg(&fo).arg(&unit_msvc);
                let out = cl.output().map_err(|e| format!("compile app.c: {e}"))?;
                let stdout = String::from_utf8_lossy(&out.stdout);
                if !out.status.success() {
                    let stderr = String::from_utf8_lossy(&out.stderr);
                    let raw = if !stderr.trim().is_empty() {
                        stderr.into_owned()
                    } else {
                        stdout.into_owned()
                    };
                    let detail: String = raw
                        .lines()
                        .filter(|l| !l.trim_start().starts_with("Note: including file:"))
                        .collect::<Vec<_>>()
                        .join("\n");
                    return Err(format!("compile app.c:\n{detail}"));
                }
                for path in parse_show_includes(&stdout, &include_roots, &app_msvc) {
                    if !path.starts_with(&work_msvc) {
                        watched.insert(path);
                    }
                }
                watched.insert(unit_msvc);
                objects.push(obj);
            }
            for w in &cfg.watch {
                watched.insert(msvc_path(w));
            }
            if let Some(plans) = self.plans {
                for cf in &plans.contract_files {
                    watched.insert(msvc_path(cf));
                }
            }
            let _ = fs::remove_file(&library);
            if self.crate_type == CrateType::Cdylib {
                let link_tool = find_msvc_tool(self.target, "link.exe")?;
                let implib_msvc = msvc_path(&out_dir.join("app_c.imp.lib"));
                let pdb_msvc = msvc_path(&out_dir.join("app_c.pdb"));
                let mut out_arg = OsString::from("/OUT:");
                out_arg.push(&lib_msvc);
                let mut implib_arg = OsString::from("/IMPLIB:");
                implib_arg.push(&implib_msvc);
                let mut pdb_arg = OsString::from("/PDB:");
                pdb_arg.push(&pdb_msvc);
                let mut link = link_tool.to_command();
                link.args(["/nologo", "/DLL", "/EXPORT:exact_library_c"])
                    .args(release.then_some("/OPT:REF"))
                    .args(release.then_some("/OPT:ICF"))
                    .arg(&out_arg)
                    .arg(&implib_arg)
                    .arg(&pdb_arg);
                for obj in &objects {
                    link.arg(obj);
                }
                for arc in &archives {
                    link.arg(msvc_path(arc));
                }
                link.args(&link_flags).arg("kernel32.lib");
                run(link, "link app.c")?;
            } else {
                let lib_tool = find_msvc_tool(self.target, "lib.exe")?;
                let mut lib_out = OsString::from("/OUT:");
                lib_out.push(&lib_msvc);
                let mut ar = lib_tool.to_command();
                ar.arg("/nologo").arg(&lib_out);
                for obj in &objects {
                    ar.arg(obj);
                }
                for arc in &archives {
                    ar.arg(msvc_path(arc));
                }
                run(ar, "archive app.c")?;
            }
            let files: Vec<PathBuf> = watched.into_iter().collect();
            write_depfile(&library, files.iter().map(PathBuf::as_path))?;
            return Ok(Built {
                library,
                files,
                link_flags,
                resource_bundles: Vec::new(),
                frameworks: Vec::new(),
            });
        }

        let mut objects = Vec::with_capacity(units.len());
        let mut watched: BTreeSet<PathBuf> = BTreeSet::new();
        for (idx, unit) in units.iter().enumerate() {
            let obj = obj_dir.join(format!("u{idx}.o"));
            let dep = obj_dir.join(format!("u{idx}.d"));
            let (mut cc, _) = c_compiler(self.target, self.env, &out_dir)?;
            cc.arg("-I")
                .arg(msvc_path(&types_dir))
                .arg("-I")
                .arg(msvc_path(&abi_include))
                .arg("-I")
                .arg(msvc_path(&c_include));
            for inc in &cfg.includes {
                cc.arg("-I").arg(msvc_path(inc));
            }
            for flag in &cfg.flags {
                cc.arg(flag);
            }
            if self.target.starts_with("wasm32") {
                cc.arg(if release { "-O2" } else { "-O0" });
            } else {
                cc.args(if release {
                    &["-O2", "-g1"][..]
                } else {
                    &["-O0", "-g1"][..]
                });
            }
            cc.args(["-MD", "-MF"])
                .arg(&dep)
                .arg("-c")
                .arg(msvc_path(unit))
                .arg("-o")
                .arg(&obj);
            run(cc, "compile app.c")?;
            let record = fs::read_to_string(&dep).map_err(|e| format!("{}: {e}", dep.display()))?;
            for path in collect_c_deps(&record, &app_abs) {
                if !path.starts_with(&work_abs) {
                    watched.insert(path);
                }
            }
            objects.push(obj);
        }
        for w in &cfg.watch {
            watched.insert(w.clone());
        }
        if let Some(plans) = self.plans {
            for cf in &plans.contract_files {
                watched.insert(cf.clone());
            }
        }

        let _ = fs::remove_file(&library);
        if self.target.starts_with("wasm32") {
            let (mut link, _) = c_compiler(self.target, self.env, &out_dir)?;
            link.arg(if release { "-O2" } else { "-O0" })
                .args(["-Wl,--no-entry", "-Wl,--gc-sections"])
                .args(crate::WASM_STACK.map(|arg| format!("-Wl,{arg}")))
                .args(release.then_some("-Wl,--strip-all"));
            for obj in &objects {
                link.arg(obj);
            }
            for arc in &archives {
                link.arg(arc);
            }
            link.arg("-o").arg(&library);
            run(link, "link app.c")?;
        } else if self.crate_type == CrateType::Cdylib {
            let (mut link, _) = c_compiler(self.target, self.env, &out_dir)?;
            if self.target.contains("-apple-") {
                link.args(["-dynamiclib", "-O1"]);
                for obj in &objects {
                    link.arg(obj);
                }
                for arc in &archives {
                    link.arg(arc);
                }
                link.args(&link_flags).args([
                    "-Wl,-adhoc_codesign",
                    "-Wl,-dead_strip",
                    "-Wl,-exported_symbol,_exact_library_c",
                    "-o",
                ]);
            } else {
                link.arg("-shared");
                for obj in &objects {
                    link.arg(obj);
                }
                for arc in &archives {
                    link.arg(arc);
                }
                link.args(&link_flags).arg("-o");
            }
            link.arg(&library);
            run(link, "link app.c")?;
        } else if self.target.contains("-apple-") && !archives.is_empty() {
            let mut libtool = Command::new("xcrun");
            libtool.args(["libtool", "-static", "-o"]).arg(&library);
            for obj in &objects {
                libtool.arg(obj);
            }
            for arc in &archives {
                libtool.arg(arc);
            }
            run(libtool, "archive app.c")?;
        } else {
            let (_, ar_opt) = c_compiler(self.target, self.env, &out_dir)?;
            let mut ar = ar_opt.expect("native target provides ar");
            let mut extra_objs = Vec::new();
            for (idx, arc) in archives.iter().enumerate() {
                if arc.extension().and_then(|s| s.to_str()) == Some("o") {
                    extra_objs.push(arc.clone());
                } else {
                    let extract_dir = out_dir.join(format!("arc_{idx}"));
                    let _ = fs::remove_dir_all(&extract_dir);
                    fs::create_dir_all(&extract_dir)
                        .map_err(|e| format!("{}: {e}", extract_dir.display()))?;
                    let (_, ex_ar_opt) = c_compiler(self.target, self.env, &out_dir)?;
                    let mut ex = ex_ar_opt.expect("native target provides ar");
                    ex.current_dir(&extract_dir).arg("x").arg(arc);
                    run(ex, "extract C library archive")?;
                    if let Ok(entries) = fs::read_dir(&extract_dir) {
                        let mut members: Vec<PathBuf> = entries
                            .flatten()
                            .map(|e| e.path())
                            .filter(|p| p.is_file())
                            .collect();
                        members.sort();
                        extra_objs.extend(members);
                    }
                }
            }
            ar.arg("rcs").arg(&library);
            for obj in &objects {
                ar.arg(obj);
            }
            for obj in &extra_objs {
                ar.arg(obj);
            }
            run(ar, "archive app.c")?;
        }

        let files: Vec<PathBuf> = watched.into_iter().collect();
        write_depfile(&library, files.iter().map(PathBuf::as_path))?;
        Ok(Built {
            library,
            files,
            link_flags,
            resource_bundles: Vec::new(),
            frameworks: Vec::new(),
        })
    }
}

/// Finds an installed `clang` that can emit freestanding `wasm32` WebAssembly without downloading.
pub(crate) fn find_wasm_clang(scratch: &Path) -> Result<PathBuf, String> {
    let _lock = lock_work(scratch)?;
    let mut candidates = Vec::new();
    if let Ok(out) = Command::new("xcrun").args(["--find", "clang"]).output() {
        let p = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        if out.status.success() && !p.is_empty() {
            candidates.push(PathBuf::from(p));
        }
    }
    candidates.extend([
        PathBuf::from("/opt/homebrew/opt/llvm/bin/clang"),
        PathBuf::from("/usr/local/opt/llvm/bin/clang"),
        PathBuf::from("clang"),
    ]);
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        if let Ok(entries) = fs::read_dir(home.join("Library/Android/sdk/ndk")) {
            let mut versions: Vec<_> = entries.flatten().map(|e| e.path()).collect();
            versions.sort();
            let host = match std::env::consts::OS {
                "macos" => "darwin-x86_64",
                "windows" => "windows-x86_64",
                _ => "linux-x86_64",
            };
            for ver in versions.into_iter().rev() {
                candidates.push(ver.join(format!("toolchains/llvm/prebuilt/{host}/bin/clang")));
            }
        }
    }

    let probe_src = scratch.join(".exact-wasm-probe.c");
    let probe_out = scratch.join(".exact-wasm-probe.wasm");
    let _ = fs::write(&probe_src, "int exact_probe(void) { return 1; }\n");

    let found = candidates.into_iter().find(|clang| {
        if clang.components().count() > 1 && !clang.is_file() {
            return false;
        }
        let ok = Command::new(clang)
            .args([
                "--target=wasm32",
                "-nostdlib",
                "-O2",
                "-Wl,--no-entry",
                "-o",
            ])
            .arg(&probe_out)
            .arg(&probe_src)
            .output()
            .is_ok_and(|out| out.status.success() && probe_out.is_file());
        let _ = fs::remove_file(&probe_out);
        ok
    });
    let _ = fs::remove_file(&probe_src);
    found.ok_or_else(|| {
        "Compiling app.c for the web requires a clang that targets wasm32; install LLVM or Xcode Command Line Tools, or move the sources to app.ts."
            .to_owned()
    })
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push(comp);
                }
            }
            _ => out.push(comp),
        }
    }
    out
}

pub(crate) fn collect_c_deps(record: &str, base: &Path) -> Vec<PathBuf> {
    let mut watched = BTreeSet::new();
    for dep in depends(record) {
        let resolved = normalize_lexical(&if dep.is_absolute() {
            dep
        } else {
            base.join(dep)
        });
        if is_system_path(&resolved) {
            continue;
        }
        if fs::symlink_metadata(&resolved).is_ok_and(|m| m.file_type().is_symlink()) {
            if let Ok(target_path) = fs::canonicalize(&resolved) {
                watched.insert(target_path);
            }
        }
        watched.insert(resolved);
    }
    watched.into_iter().collect()
}

/// Asks clang (`-MM -MG` with the target's own flags) for `app.c` and every user header it
/// reaches, including missing headers and symlink paths, so dev watchers observe them even after a
/// failed first build.
pub fn c_headers(app: &Path, root: &Path, target: &str, env: &[(&str, &str)]) -> Vec<PathBuf> {
    let entry = app.join("app.c");
    if !entry.is_file() {
        return Vec::new();
    }
    let app_abs = app.canonicalize().unwrap_or_else(|_| app.to_path_buf());
    let entry_abs = app_abs.join("app.c");
    let cfg = code_config::load(app, "c", target).unwrap_or_default();
    if target.contains("windows-msvc") {
        let entry_msvc = msvc_path(&entry_abs);
        let app_msvc = msvc_path(&app_abs);
        let Ok(cl_tool) = find_msvc_tool(target, "cl.exe") else {
            let mut out = vec![entry_msvc];
            out.extend(cfg.watch.into_iter().map(|p| msvc_path(&p)));
            return out;
        };
        let roots = msvc_include_roots(&cl_tool);
        let mut cmd = cl_tool.to_command();
        cmd.args(["/nologo", "/std:c11", "/Zs", "/showIncludes"])
            .arg("/I")
            .arg(msvc_path(&root.join("app-library/abi/include")))
            .arg("/I")
            .arg(msvc_path(&root.join("app-library/c")));
        for inc in &cfg.includes {
            cmd.arg("/I").arg(msvc_path(inc));
        }
        let Ok(out) = cmd.arg(&entry_msvc).output() else {
            let mut res = vec![entry_msvc];
            res.extend(cfg.watch.into_iter().map(|p| msvc_path(&p)));
            return res;
        };
        let mut watched: BTreeSet<PathBuf> =
            parse_show_includes(&String::from_utf8_lossy(&out.stdout), &roots, &app_msvc)
                .into_iter()
                .chain(parse_show_includes(
                    &String::from_utf8_lossy(&out.stderr),
                    &roots,
                    &app_msvc,
                ))
                .filter(|p| p.file_name().and_then(|n| n.to_str()) != Some("exact_types.h"))
                .collect();
        watched.insert(entry_msvc);
        watched.extend(cfg.watch.into_iter().map(|p| msvc_path(&p)));
        return watched.into_iter().collect();
    }
    let scratch = std::env::temp_dir().join("exact-wasm-probe");
    let Ok((mut cc, _)) = c_compiler(target, env, &scratch) else {
        let mut out = vec![entry_abs];
        out.extend(cfg.watch);
        return out;
    };
    cc.arg("-I")
        .arg(root.join("app-library/abi/include"))
        .arg("-I")
        .arg(root.join("app-library/c"));
    for inc in &cfg.includes {
        cc.arg("-I").arg(inc);
    }
    let Ok(out) = cc.args(["-MM", "-MG"]).arg(&entry_abs).output() else {
        let mut w = vec![entry_abs];
        w.extend(cfg.watch);
        return w;
    };
    let mut watched: BTreeSet<PathBuf> =
        collect_c_deps(&String::from_utf8_lossy(&out.stdout), &app_abs)
            .into_iter()
            .filter(|p| p.file_name().and_then(|n| n.to_str()) != Some("exact_types.h"))
            .collect();
    watched.insert(entry_abs);
    watched.extend(cfg.watch);
    watched.into_iter().collect()
}
