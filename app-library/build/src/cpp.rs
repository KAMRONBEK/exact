//! C++20 compilation and checking for `app.cpp` across Apple, Android/host, and freestanding
//! `wasm32` targets, using generated `exact_types.hpp`, the header-only C++20 SDK, and optional
//! `app.json` `"code.cpp"` configuration (LLP 1279 D1, D4, D6).

use crate::{
    apple_target, apple_triple,
    c::{
        collect_c_deps, find_msvc_tool, find_wasm_clang, msvc_include_roots, msvc_path,
        parse_show_includes,
    },
    code_config,
    codegen::ContractPlans,
    codegen_cpp, direct, direct_cpp, env_value, run, write_changed, write_depfile, Built,
    CrateType, Language, Package,
};
use std::{
    collections::BTreeSet,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn wasm_cxx(scratch: &Path) -> Result<PathBuf, String> {
    let clang = find_wasm_clang(scratch).map_err(|_| {
        "Compiling app.cpp for the web requires a clang++ that targets wasm32; install LLVM or Xcode Command Line Tools, or move the sources to app.ts."
            .to_owned()
    })?;
    let cxx = clang.with_file_name(
        clang
            .file_name()
            .and_then(|s| s.to_str())
            .map(|s| s.replacen("clang", "clang++", 1))
            .unwrap_or_else(|| "clang++".to_owned()),
    );
    if cxx.components().count() > 1 && !cxx.is_file() {
        return Err(format!(
            "Compiling app.cpp for the web requires clang++ beside {}; install LLVM or Xcode Command Line Tools.",
            clang.display()
        ));
    }
    Ok(cxx)
}

fn find_unix_cxx(target: &str, env: &[(&str, &str)]) -> String {
    let lower = target.replace('-', "_");
    if let Some(val) = env_value(env, &format!("CXX_{lower}")) {
        return val.to_owned();
    }
    if let Some(cc) = env_value(env, &format!("CC_{lower}")) {
        if let Some(prefix) = cc.strip_suffix("clang") {
            return format!("{prefix}clang++");
        }
        if let Some(prefix) = cc.strip_suffix("gcc") {
            return format!("{prefix}g++");
        }
        return cc.to_owned();
    }
    if target.contains("-linux-") && !target.contains("android") {
        for candidate in ["clang++", "c++", "g++"] {
            if Command::new(candidate)
                .arg("--version")
                .output()
                .is_ok_and(|o| o.status.success())
            {
                return candidate.to_owned();
            }
        }
        return "c++".to_owned();
    }
    "clang++".to_owned()
}

fn cxx_compiler(
    target: &str,
    env: &[(&str, &str)],
    scratch: &Path,
) -> Result<(Command, Option<Command>), String> {
    if target.starts_with("wasm32") {
        let mut cxx = Command::new(wasm_cxx(scratch)?);
        cxx.args([
            "--target=wasm32",
            "-nostdlib",
            "-std=c++20",
            "-fno-exceptions",
            "-fno-rtti",
        ]);
        return Ok((cxx, None));
    }
    if target.contains("-apple-") {
        let apple = apple_target(target)?;
        let min = env_value(env, apple.min_env).unwrap_or(apple.default_min);
        let triple = apple_triple(target, apple.clang_system, min, apple.simulator);
        let mut cxx = Command::new("xcrun");
        cxx.args([
            "--sdk",
            apple.sdk,
            "clang++",
            "-target",
            &triple,
            "-std=c++20",
        ]);
        let mut ar = Command::new("xcrun");
        ar.arg("ar");
        return Ok((cxx, Some(ar)));
    }
    let lower = target.replace('-', "_");
    let mut cxx = Command::new(find_unix_cxx(target, env));
    cxx.args([
        "-std=c++20",
        "-fPIC",
        "-ffunction-sections",
        "-fdata-sections",
    ]);
    let ar = Command::new(env_value(env, &format!("AR_{lower}")).unwrap_or("ar"));
    Ok((cxx, Some(ar)))
}

/// Renders `exact_types.hpp` for `app.cpp` from `plans` without invoking `clang++`, used by build
/// and cache-key calculation on Web and hostless tests.
pub fn cpp_types_source(app: &Path, plans: &ContractPlans) -> Result<String, String> {
    cpp_types_for(app, plans, "wasm32-unknown-unknown")
}

pub(crate) fn cpp_types_for(
    app: &Path,
    plans: &ContractPlans,
    target: &str,
) -> Result<String, String> {
    let decl =
        direct_cpp::cpp_exports(app, target)?.for_entry(&crate::entry_path(app, Language::Cpp));
    let direct_surface = direct::inspect_lang(app, Language::Cpp)?;
    codegen_cpp::generate_cpp_types(plans, &decl, &direct_surface)
}

fn resolve_cpp_libraries(
    cfg: &code_config::CodeConfig,
    target: &str,
) -> Result<(Vec<PathBuf>, Vec<String>), String> {
    let is_wasm = target.starts_with("wasm32");
    let is_apple = target.contains("-apple-");
    let is_android = target.contains("android");
    let is_msvc = target.contains("windows-msvc");
    let mut archives = Vec::new();
    let mut link_flags = Vec::new();
    for dep in &cfg.libraries {
        match dep {
            code_config::LibraryDep::Archive(path) => archives.push(path.clone()),
            code_config::LibraryDep::Framework(fw) => {
                if !is_apple {
                    return Err(format!(
                        "app.json: framework `{fw}.framework` in `code.cpp.libraries` is only supported on Apple targets."
                    ));
                }
                link_flags.push("-framework".into());
                link_flags.push(fw.clone());
            }
            code_config::LibraryDep::System(sys) => {
                if is_wasm {
                    return Err(format!(
                        "app.json: system library `{sys}` in `code.cpp.libraries` is not supported on the web."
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
                    "app.json: named dependency `{name}` in `code.cpp.libraries` is not used by C++; list `.cpp` files in `sources`, header folders in `includes`, and `.a` or library names in `libraries`."
                ));
            }
        }
    }
    if is_apple {
        if !link_flags.iter().any(|f| f == "-lc++") {
            link_flags.push("-lc++".into());
        }
    } else if is_android {
        if !link_flags.iter().any(|f| f == "-lc++_static") {
            link_flags.push("-lc++_static".into());
            link_flags.push("-lc++abi".into());
        }
    } else if !is_wasm && !is_msvc && !link_flags.iter().any(|f| f == "-lstdc++" || f == "-lc++") {
        link_flags.push("-lstdc++".into());
    }
    Ok((archives, link_flags))
}

impl Package<'_> {
    fn prepare_cpp_types(&self, out_dir: &Path, symbol: &str) -> Result<PathBuf, String> {
        let plans = self.plans.ok_or_else(|| {
            "app.cpp requires compiled Contract plans for exact_types.hpp.".to_owned()
        })?;
        let types_dir = out_dir.join("include");
        fs::create_dir_all(&types_dir).map_err(|e| format!("{}: {e}", types_dir.display()))?;
        let header = cpp_types_for(self.app, plans, self.target)?;
        let header = if symbol == crate::Language::Cpp.entry_symbol() {
            header
        } else {
            format!("#define exact_library_cpp {symbol}\n{header}")
        };
        write_changed(&types_dir.join("exact_types.hpp"), &header)?;
        let used =
            crate::codegen_packages::used_packages(self.app, crate::Language::Cpp, Some(plans));
        let pkg_c = crate::codegen_packages::render_packages_c(&used)?;
        let pkg_cpp = crate::codegen_packages::render_packages_cpp(&used)?;
        write_changed(&types_dir.join("exact_packages.h"), &pkg_c)?;
        write_changed(&types_dir.join("exact_packages.hpp"), &pkg_cpp)?;
        Ok(types_dir)
    }

    pub(crate) fn check_cpp(&self, source: &Path) -> Result<(), String> {
        let out_dir = self.work.join("cpp").join(self.target).join("check");
        fs::create_dir_all(&out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;
        let types_dir = self.prepare_cpp_types(&out_dir, crate::Language::Cpp.entry_symbol())?;
        let cfg = code_config::load(self.app, "cpp", self.target)?;
        let _ = resolve_cpp_libraries(&cfg, self.target)?;
        let abi_inc = self.root.join("app-library/abi/include");
        let c_inc = self.root.join("app-library/c");
        let cpp_inc = self.root.join("app-library/cpp");
        let wasm_inc = cpp_inc.join("wasm_inc");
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
            let abi_msvc = msvc_path(&abi_inc);
            let c_msvc = msvc_path(&c_inc);
            let cpp_msvc = msvc_path(&cpp_inc);
            for unit in &units {
                let mut cl = cl_tool.to_command();
                cl.args(["/nologo", "/std:c++20", "/EHsc", "/Zs"])
                    .arg("/I")
                    .arg(&types_msvc)
                    .arg("/I")
                    .arg(&abi_msvc)
                    .arg("/I")
                    .arg(&c_msvc)
                    .arg("/I")
                    .arg(&cpp_msvc);
                for inc in &cfg.includes {
                    cl.arg("/I").arg(msvc_path(inc));
                }
                for flag in &cfg.flags {
                    cl.arg(flag);
                }
                cl.arg(msvc_path(unit));
                run(cl, "check app.cpp")?;
            }
            return Ok(());
        }
        for unit in &units {
            let (mut cxx, _) = cxx_compiler(self.target, self.env, &out_dir)?;
            cxx.arg("-fsyntax-only")
                .arg("-I")
                .arg(&types_dir)
                .arg("-I")
                .arg(&abi_inc)
                .arg("-I")
                .arg(&c_inc)
                .arg("-I")
                .arg(&cpp_inc);
            if self.target.starts_with("wasm32") {
                cxx.arg("-isystem").arg(&wasm_inc);
            }
            for inc in &cfg.includes {
                cxx.arg("-I").arg(inc);
            }
            for flag in &cfg.flags {
                cxx.arg(flag);
            }
            cxx.arg(unit);
            run(cxx, "check app.cpp")?;
        }
        Ok(())
    }

    pub(crate) fn build_cpp(
        &self,
        source: &Path,
        release: bool,
        symbol: &str,
    ) -> Result<Built, String> {
        let profile = if release { "release" } else { "debug" };
        let out_dir = self.work.join("cpp").join(self.target).join(profile);
        let obj_dir = out_dir.join("obj");
        fs::create_dir_all(&obj_dir).map_err(|e| format!("{}: {e}", obj_dir.display()))?;

        let types_dir = self.prepare_cpp_types(&out_dir, symbol)?;
        let cfg = code_config::load(self.app, "cpp", self.target)?;
        let (archives, link_flags) = resolve_cpp_libraries(&cfg, self.target)?;
        let library = out_dir.join(self.crate_type.artifact(self.target));

        let abi_inc = self.root.join("app-library/abi/include");
        let c_inc = self.root.join("app-library/c");
        let cpp_inc = self.root.join("app-library/cpp");
        let wasm_inc = cpp_inc.join("wasm_inc");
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
            let abi_msvc = msvc_path(&abi_inc);
            let c_msvc = msvc_path(&c_inc);
            let cpp_msvc = msvc_path(&cpp_inc);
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
                cl.args(["/nologo", "/std:c++20", "/EHsc", "/c", "/MT", "/Gy"])
                    .arg(if release { "/O2" } else { "/Od" })
                    .arg("/I")
                    .arg(&types_msvc)
                    .arg("/I")
                    .arg(&abi_msvc)
                    .arg("/I")
                    .arg(&c_msvc)
                    .arg("/I")
                    .arg(&cpp_msvc);
                for inc in &cfg.includes {
                    cl.arg("/I").arg(msvc_path(inc));
                }
                for flag in &cfg.flags {
                    cl.arg(flag);
                }
                cl.arg("/showIncludes").arg(&fo).arg(&unit_msvc);
                let out = cl.output().map_err(|e| format!("compile app.cpp: {e}"))?;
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
                    return Err(format!("compile app.cpp:\n{detail}"));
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
                let implib_msvc = msvc_path(&out_dir.join("app_cpp.imp.lib"));
                let pdb_msvc = msvc_path(&out_dir.join("app_cpp.pdb"));
                let mut out_arg = OsString::from("/OUT:");
                out_arg.push(&lib_msvc);
                let mut implib_arg = OsString::from("/IMPLIB:");
                implib_arg.push(&implib_msvc);
                let mut pdb_arg = OsString::from("/PDB:");
                pdb_arg.push(&pdb_msvc);
                let mut link = link_tool.to_command();
                link.args(["/nologo", "/DLL", "/EXPORT:exact_library_cpp"])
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
                run(link, "link app.cpp")?;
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
                run(ar, "archive app.cpp")?;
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
            let (mut cxx, _) = cxx_compiler(self.target, self.env, &out_dir)?;
            cxx.arg("-I")
                .arg(&types_dir)
                .arg("-I")
                .arg(&abi_inc)
                .arg("-I")
                .arg(&c_inc)
                .arg("-I")
                .arg(&cpp_inc);
            if self.target.starts_with("wasm32") {
                cxx.arg("-isystem").arg(&wasm_inc);
                cxx.arg(if release { "-O2" } else { "-O0" });
            } else {
                if self.crate_type == CrateType::StaticLib {
                    cxx.arg("-fvisibility=hidden");
                }
                cxx.args(if release {
                    &["-O2", "-g1"][..]
                } else {
                    &["-O0", "-g1"][..]
                });
            }
            for inc in &cfg.includes {
                cxx.arg("-I").arg(inc);
            }
            for flag in &cfg.flags {
                cxx.arg(flag);
            }
            cxx.args(["-MD", "-MF"])
                .arg(&dep)
                .arg("-c")
                .arg(unit)
                .arg("-o")
                .arg(&obj);
            run(cxx, "compile app.cpp")?;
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
            let (mut link, _) = cxx_compiler(self.target, self.env, &out_dir)?;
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
            run(link, "link app.cpp")?;
        } else if self.crate_type == CrateType::Cdylib {
            let (mut link, _) = cxx_compiler(self.target, self.env, &out_dir)?;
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
                    "-Wl,-exported_symbol,_exact_library_cpp",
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
            run(link, "link app.cpp")?;
        } else if self.target.contains("-apple-") && !archives.is_empty() {
            let mut libtool = Command::new("xcrun");
            libtool.args(["libtool", "-static", "-o"]).arg(&library);
            for obj in &objects {
                libtool.arg(obj);
            }
            for arc in &archives {
                libtool.arg(arc);
            }
            run(libtool, "archive app.cpp")?;
        } else {
            let (_, ar_opt) = cxx_compiler(self.target, self.env, &out_dir)?;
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
                    let (_, ex_ar_opt) = cxx_compiler(self.target, self.env, &out_dir)?;
                    let mut ex = ex_ar_opt.expect("native target provides ar");
                    ex.current_dir(&extract_dir).arg("x").arg(arc);
                    run(ex, "extract C++ library archive")?;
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
            run(ar, "archive app.cpp")?;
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

/// Asks `clang++ -MM -MG` for `app.cpp` and every user header it reaches, so dev watchers observe
/// them even after a failed first build.
pub fn cpp_headers(app: &Path, root: &Path, target: &str, env: &[(&str, &str)]) -> Vec<PathBuf> {
    let entry = app.join("app.cpp");
    if !entry.is_file() {
        return Vec::new();
    }
    let app_abs = app.canonicalize().unwrap_or_else(|_| app.to_path_buf());
    let entry_abs = app_abs.join("app.cpp");
    let cfg = code_config::load(app, "cpp", target).unwrap_or_default();
    let scratch = std::env::temp_dir().join("exact-wasm-probe");
    let Ok((mut cxx, _)) = cxx_compiler(target, env, &scratch) else {
        let mut out = vec![entry_abs];
        out.extend(cfg.watch);
        return out;
    };
    cxx.arg("-I")
        .arg(root.join("app-library/abi/include"))
        .arg("-I")
        .arg(root.join("app-library/c"))
        .arg("-I")
        .arg(root.join("app-library/cpp"));
    for inc in &cfg.includes {
        cxx.arg("-I").arg(inc);
    }
    let Ok(out) = cxx.args(["-MM", "-MG"]).arg(&entry_abs).output() else {
        let mut w = vec![entry_abs];
        w.extend(cfg.watch);
        return w;
    };
    let mut watched: BTreeSet<PathBuf> =
        collect_c_deps(&String::from_utf8_lossy(&out.stdout), &app_abs)
            .into_iter()
            .filter(|p| p.file_name().and_then(|n| n.to_str()) != Some("exact_types.hpp"))
            .collect();
    watched.insert(entry_abs);
    watched.extend(cfg.watch);
    watched.into_iter().collect()
}
