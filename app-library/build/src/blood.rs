//! Blood 0.0.28 compiler discovery, exact version pinning, checking, and cross-compilation for
//! `app.blood` across macOS, iOS, hostless tests, and freestanding `wasm32` (Android is refused
//! because Blood 0.0.28 has no Android target) (LLP 1279 D2, D5, D6).

use crate::{
    code_config, codegen::ContractPlans, codegen_blood, direct, direct_blood, env_value, run,
    write_changed, write_depfile, xcrun_sdk_path, Built, CrateType, Language, Package,
};
use std::{
    collections::BTreeSet,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

/// Exact Blood compiler version accepted by this Exact release (LLP 1279 D6).
pub const REQUIRED_BLOOD_VERSION: &str = "0.0.28";

/// Finds the installed Blood compiler and verifies it is exactly [`REQUIRED_BLOOD_VERSION`].
/// Never downloads a compiler automatically.
pub fn find_blood(env: &[(&str, &str)]) -> Result<PathBuf, String> {
    let env_override = env_value(env, "EXACT_BLOOD")
        .map(str::to_owned)
        .or_else(|| std::env::var("EXACT_BLOOD").ok());
    let mut candidates = Vec::new();
    if let Some(p) = env_override.filter(|s| !s.is_empty()) {
        candidates.push(PathBuf::from(p));
    } else {
        candidates.push(PathBuf::from("blood"));
        if let Ok(home) = std::env::var("HOME") {
            candidates.push(PathBuf::from(home).join(".blood/bin/blood"));
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            candidates.push(PathBuf::from(profile).join(".blood/bin/blood.exe"));
        }
    }

    let mut found_wrong: Option<(String, PathBuf)> = None;
    for cand in candidates {
        if cand.components().count() > 1 && !cand.is_file() {
            continue;
        }
        let out = {
            let mut attempt = Command::new(&cand).arg("--version").output();
            if let Err(ref e) = attempt {
                if e.kind() == std::io::ErrorKind::ExecutableFileBusy {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                    attempt = Command::new(&cand).arg("--version").output();
                }
            }
            let Ok(out) = attempt else {
                continue;
            };
            out
        };
        if !out.status.success() {
            continue;
        }
        let line = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        let ver = line
            .strip_prefix("blood ")
            .and_then(|rest| rest.split_whitespace().next())
            .unwrap_or(&line)
            .to_owned();
        if ver == REQUIRED_BLOOD_VERSION {
            return Ok(cand);
        }
        if found_wrong.is_none() {
            found_wrong = Some((ver, cand));
        }
    }

    if let Some((found, path)) = found_wrong {
        return Err(format!(
            "Exact requires Blood {REQUIRED_BLOOD_VERSION} to compile app.blood, found Blood {found} at {}; install Blood {REQUIRED_BLOOD_VERSION} or set EXACT_BLOOD.",
            path.display()
        ));
    }
    Err(format!(
        "Compiling app.blood requires Blood {REQUIRED_BLOOD_VERSION}; install Blood {REQUIRED_BLOOD_VERSION} and place `blood` on PATH or set EXACT_BLOOD."
    ))
}

fn find_wasm_ld(env: &[(&str, &str)]) -> Result<PathBuf, String> {
    if let Some(p) = env_value(env, "BLOOD_WASM_LD")
        .map(str::to_owned)
        .or_else(|| std::env::var("BLOOD_WASM_LD").ok())
        .filter(|s| !s.is_empty())
    {
        return Ok(PathBuf::from(p));
    }
    for cand in [
        "/opt/homebrew/bin/wasm-ld",
        "/usr/local/bin/wasm-ld",
        "/opt/homebrew/opt/lld/bin/wasm-ld",
        "wasm-ld",
    ] {
        let p = PathBuf::from(cand);
        if cand.starts_with('/') && !p.is_file() {
            continue;
        }
        if Command::new(&p)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
        {
            return Ok(p);
        }
    }
    Err(
        "Compiling app.blood for the web requires `wasm-ld`; install `lld` (for example `brew install lld`) or set BLOOD_WASM_LD."
            .into(),
    )
}

fn find_windows_blood_clang(target: &str, env: &[(&str, &str)]) -> Result<PathBuf, String> {
    let mut candidates = Vec::new();
    for key in ["BLOOD_CC"] {
        if let Some(p) = env_value(env, key)
            .map(str::to_owned)
            .or_else(|| std::env::var(key).ok())
            .filter(|s| !s.is_empty())
        {
            candidates.push(PathBuf::from(p));
        }
    }
    let lower = target.replace('-', "_");
    for key in [
        format!("CC_{lower}"),
        format!("CC_{}", lower.to_uppercase()),
    ] {
        if let Some(cc) = env_value(env, &key)
            .map(str::to_owned)
            .or_else(|| std::env::var(&key).ok())
            .filter(|s| !s.is_empty())
        {
            let p = PathBuf::from(&cc);
            if let Some(dir) = p.parent() {
                candidates.push(dir.join("clang.exe"));
            }
            if p.file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case("clang.exe"))
            {
                candidates.push(p);
            }
        }
    }
    candidates.push(PathBuf::from(r"C:\Program Files\LLVM\bin\clang.exe"));
    candidates.push(PathBuf::from("clang.exe"));

    for cand in candidates {
        if cand.components().count() > 1 && !cand.is_file() {
            continue;
        }
        if Command::new(&cand)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
        {
            return Ok(cand);
        }
    }
    Err(
        "Compiling app.blood on Windows requires LLVM clang.exe; install LLVM or set BLOOD_CC to clang.exe."
            .into(),
    )
}

fn blood_target(target: &str) -> Result<Option<&'static str>, String> {
    match target {
        "aarch64-apple-darwin"
        | "x86_64-apple-darwin"
        | "x86_64-unknown-linux-gnu"
        | "aarch64-unknown-linux-gnu"
        | "x86_64-pc-windows-msvc"
        | "aarch64-pc-windows-msvc" => Ok(None),
        "aarch64-apple-ios" => Ok(Some("ios-arm64")),
        "aarch64-apple-ios-sim" | "x86_64-apple-ios" => Ok(Some("ios-sim-arm64")),
        "aarch64-apple-watchos" => Ok(Some("watchos-arm64")),
        "aarch64-apple-watchos-sim" | "x86_64-apple-watchos" => Ok(Some("watchos-sim-arm64")),
        t if t.starts_with("wasm32") => Ok(Some("wasm32-unknown-unknown")),
        t if t.contains("android") => Err(
            "Blood 0.0.28 does not support Android targets; remove app.blood or use app.rs, app.c, app.cpp, app.zig, app.lsr, or app.kt on Android."
                .into(),
        ),
        other => Err(format!("Blood 0.0.28 app code does not support target `{other}` yet.")),
    }
}

fn render_blood_all(
    app: &Path,
    plans: &ContractPlans,
) -> Result<(codegen_blood::GeneratedBlood, BTreeSet<String>), String> {
    let bld_path = crate::entry_path(app, Language::Blood);
    let text = fs::read_to_string(&bld_path).map_err(|e| format!("{}: {e}", bld_path.display()))?;
    let decl = direct_blood::parse_blood_export_header(&text)?.for_entry(&bld_path);
    let hooks = direct_blood::scan_blood_hooks(&text);
    let direct_surface = direct::inspect_lang(app, Language::Blood)?;
    let used_pkgs =
        crate::codegen_packages::used_packages(app, crate::Language::Blood, Some(plans));
    let pkgs_c = crate::codegen_packages::render_blood_packages_c(&used_pkgs)?;
    let gen = codegen_blood::generate_blood_files(plans, &decl, &direct_surface, &hooks, &pkgs_c)?;
    Ok((gen, used_pkgs))
}

/// Renders combined generated Blood sources for caching digests.
pub fn blood_types_source(app: &Path, plans: &ContractPlans) -> Result<String, String> {
    let (g, used_pkgs) = render_blood_all(app, plans)?;
    let pkgs_bld = crate::codegen_packages::render_packages_blood(&used_pkgs)?;
    Ok(format!(
        "{}\n// --- PACKAGES ---\n{}\n// --- ENTRY ---\n{}\n// --- BRIDGE ---\n{}",
        g.types_blood, pkgs_bld, g.entry_blood, g.bridge_c
    ))
}

fn quote_blood_str(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

fn collect_blood_extern_symbols(src: &str, out: &mut Vec<String>) {
    let mut in_extern = false;
    for raw in src.lines() {
        let line = raw.trim();
        if line.starts_with("//") {
            continue;
        }
        if line.contains("extern service ") {
            in_extern = true;
        }
        if in_extern {
            if let Some((_, rhs)) = line.split_once('=') {
                let rhs = rhs.trim();
                if let Some(rest) = rhs.strip_prefix('"') {
                    if let Some(end) = rest.find('"') {
                        let sym = &rest[..end];
                        if !sym.is_empty() && !out.iter().any(|s| s == sym) {
                            out.push(sym.to_owned());
                        }
                    }
                }
            }
            if line == "}" {
                in_extern = false;
            }
        }
    }
}

impl Package<'_> {
    fn prepare_blood_package(
        &self,
        pkg_dir: &Path,
        cfg: &code_config::CodeConfig,
        is_wasm: bool,
        symbol: &str,
        windows_dll_extra: Option<(&Path, &[PathBuf], &[String])>,
    ) -> Result<(Vec<PathBuf>, Vec<String>), String> {
        let plans = self.plans.ok_or_else(|| {
            "app.blood requires compiled Contract plans for exact_types.blood.".to_owned()
        })?;
        let src_dir = pkg_dir.join("src");
        let inc_dir = pkg_dir.join("include");
        fs::create_dir_all(&src_dir).map_err(|e| format!("{}: {e}", src_dir.display()))?;
        fs::create_dir_all(&inc_dir).map_err(|e| format!("{}: {e}", inc_dir.display()))?;

        let (gen, used_pkgs) = render_blood_all(self.app, plans)?;
        let sdk_blood_raw = fs::read_to_string(self.root.join("app-library/blood/exact_app.blood"))
            .map_err(|e| format!("read exact_app.blood: {e}"))?;
        let pkg_host_methods =
            crate::codegen_packages::render_blood_package_host_methods(&used_pkgs)?;
        let sdk_blood =
            sdk_blood_raw.replace("    // EXACT_PACKAGE_HOST_METHODS", &pkg_host_methods);
        write_changed(&src_dir.join("exact.blood"), &sdk_blood)?;
        let net_blood = fs::read_to_string(self.root.join("app-library/blood/exact_net.blood"))
            .map_err(|e| format!("read exact_net.blood: {e}"))?;
        write_changed(&src_dir.join("exact_net.blood"), &net_blood)?;
        write_changed(&src_dir.join("exact_types.blood"), &gen.types_blood)?;
        if !used_pkgs.is_empty() {
            let pkgs_h = crate::codegen_packages::render_packages_c(&used_pkgs)?;
            write_changed(&inc_dir.join("exact_packages.h"), &pkgs_h)?;
            let pkgs_bld = crate::codegen_packages::render_packages_blood(&used_pkgs)?;
            write_changed(&src_dir.join("exact_packages.blood"), &pkgs_bld)?;
        } else {
            let _ = fs::remove_file(src_dir.join("exact_packages.blood"));
            let _ = fs::remove_file(inc_dir.join("exact_packages.h"));
        }
        write_changed(
            &src_dir.join("exact_entry.blood"),
            &gen.entry_blood
                .replace(crate::Language::Blood.entry_symbol(), symbol),
        )?;
        write_changed(&src_dir.join("exact_blood_bridge.c"), &gen.bridge_c)?;

        // Copy required C headers inside the Blood package (`include_dirs` must stay in-package).
        for (rel, dst_name) in [
            ("app-library/abi/include/exact_library.h", "exact_library.h"),
            ("app-library/c/exact_app.h", "exact_app.h"),
            ("app-library/c/exact_net.h", "exact_net.h"),
            ("app-library/c/exact_services.h", "exact_services.h"),
            (
                "app-library/c/exact_services_internal.h",
                "exact_services_internal.h",
            ),
            ("app-library/c/exact_slab.h", "exact_slab.h"),
            ("app-library/c/exact_json.h", "exact_json.h"),
            ("app-library/c/exact_schema_json.h", "exact_schema_json.h"),
            (
                "app-library/blood/exact_blood_bridge.h",
                "exact_blood_bridge.h",
            ),
            (
                "app-library/blood/exact_blood_services.h",
                "exact_blood_services.h",
            ),
            ("app-library/blood/exact_blood_net.h", "exact_blood_net.h"),
        ] {
            let text =
                fs::read_to_string(self.root.join(rel)).map_err(|e| format!("read {rel}: {e}"))?;
            write_changed(&inc_dir.join(dst_name), &text)?;
        }

        // Stage app.blood + sibling `.blood` files + any C sources/headers from `code.blood`.
        let mut watched = Vec::new();
        let app_blood = self.app.join("app.blood");
        let app_text =
            fs::read_to_string(&app_blood).map_err(|e| format!("{}: {e}", app_blood.display()))?;
        write_changed(&src_dir.join("app.blood"), &app_text)?;
        watched.push(app_blood.canonicalize().unwrap_or(app_blood));

        if let Ok(entries) = fs::read_dir(self.app) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("blood") {
                    if let Some(name) = p.file_name() {
                        if name != "app.blood" && name != "package.blood" {
                            let body = fs::read_to_string(&p)
                                .map_err(|e| format!("{}: {e}", p.display()))?;
                            write_changed(&src_dir.join(name), &body)?;
                            watched.push(p.canonicalize().unwrap_or(p));
                        }
                    }
                }
            }
        }

        let mut c_sources = vec!["src/exact_blood_bridge.c".to_owned()];
        for (idx, src) in cfg.sources.iter().enumerate() {
            let ext = src.extension().and_then(|s| s.to_str()).unwrap_or("");
            let body = fs::read_to_string(src).map_err(|e| format!("{}: {e}", src.display()))?;
            if ext == "blood" {
                let name = src
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("extra.blood");
                write_changed(&src_dir.join(name), &body)?;
            } else if ext == "c" {
                let rel = format!("src/user_{idx}.c");
                write_changed(&pkg_dir.join(&rel), &body)?;
                c_sources.push(rel);
            }
            watched.push(src.canonicalize().unwrap_or_else(|_| src.clone()));
        }

        // Copy headers from user `code.blood.includes` into `include/` so Blood accepts them.
        for dir in &cfg.includes {
            if let Ok(entries) = fs::read_dir(dir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("h") {
                        if let Some(name) = p.file_name() {
                            if let Ok(text) = fs::read_to_string(&p) {
                                write_changed(&inc_dir.join(name), &text)?;
                            }
                        }
                    }
                }
            }
        }

        let is_apple = self.target.contains("-apple-");
        let is_msvc = self.target.contains("windows-msvc");
        let mut link_flags = Vec::new();
        let mut libs = Vec::new();
        let mut frameworks = Vec::new();
        for dep in &cfg.libraries {
            match dep {
                code_config::LibraryDep::Framework(fw) => {
                    if !is_apple {
                        return Err(format!(
                            "app.json: framework `{fw}.framework` in `code.blood.libraries` is only supported on Apple targets."
                        ));
                    }
                    frameworks.push(fw.clone());
                    link_flags.push("-framework".into());
                    link_flags.push(fw.clone());
                }
                code_config::LibraryDep::System(sys) => {
                    if is_wasm {
                        return Err(format!(
                            "app.json: system library `{sys}` in `code.blood.libraries` is not supported on the web."
                        ));
                    }
                    libs.push(sys.clone());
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
                code_config::LibraryDep::Archive(p) => {
                    return Err(format!(
                        "app.json: archive `{}` in `code.blood.libraries` is not yet supported for Blood; pass C sources under `code.blood.sources`.",
                        p.display()
                    ));
                }
                code_config::LibraryDep::Named { name, .. } => {
                    return Err(format!(
                        "app.json: named module `{name}` in `code.blood.libraries` is not supported for Blood; put sibling `.blood` files beside `app.blood`."
                    ));
                }
            }
        }

        let mut c_flags: Vec<String> = vec![
            "-std=c11".into(),
            "-Wno-unused-function".into(),
            "-Wno-unused-parameter".into(),
        ];
        if self.crate_type == CrateType::StaticLib && !is_wasm && !is_msvc {
            c_flags.push("-fvisibility=hidden".into());
        }
        if is_msvc && self.crate_type == CrateType::Cdylib && windows_dll_extra.is_none() {
            c_flags.push("-DEXACT_WIN_DLLEXPORT_".into());
        }
        for fl in &cfg.flags {
            c_flags.push(fl.clone());
        }

        let mut symbols = vec![
            "exact_bld_*".to_owned(),
            "exact_blood_entry_*".to_owned(),
            symbol.to_owned(),
        ];
        collect_blood_extern_symbols(&app_text, &mut symbols);
        if let Ok(entries) = fs::read_dir(self.app) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("blood") {
                    if let Ok(body) = fs::read_to_string(&p) {
                        collect_blood_extern_symbols(&body, &mut symbols);
                    }
                }
            }
        }
        for src in &cfg.sources {
            if src.extension().and_then(|s| s.to_str()) == Some("blood") {
                if let Ok(body) = fs::read_to_string(src) {
                    collect_blood_extern_symbols(&body, &mut symbols);
                }
            }
        }
        let mut ld_flags: Vec<String> = Vec::new();
        if is_wasm {
            ld_flags.push("--allow-undefined".into());
        }
        let mut lib_dirs: Vec<String> = Vec::new();
        if let Some((entry_c, extra_archives, extra_link_flags)) = windows_dll_extra {
            let entry_body = fs::read_to_string(entry_c)
                .map_err(|e| format!("read {}: {e}", entry_c.display()))?;
            write_changed(&pkg_dir.join("src/exact_desktop_entry.c"), &entry_body)?;
            c_sources.push("src/exact_desktop_entry.c".into());
            symbols.push("exact_app_libraries".into());
            if !extra_archives.is_empty() {
                let lib_dir = pkg_dir.join("lib");
                fs::create_dir_all(&lib_dir).map_err(|e| format!("{}: {e}", lib_dir.display()))?;
                lib_dirs.push("lib".into());
                for (i, arc) in extra_archives.iter().enumerate() {
                    let stem = format!("exact_extra_{i}");
                    let dst = lib_dir.join(format!("{stem}.lib"));
                    fs::copy(arc, &dst)
                        .map_err(|e| format!("copy {} -> {}: {e}", arc.display(), dst.display()))?;
                    libs.push(stem);
                }
                for syslib in [
                    "advapi32",
                    "bcrypt",
                    "dbghelp",
                    "ntdll",
                    "synchronization",
                    "userenv",
                    "ws2_32",
                ] {
                    if !libs.iter().any(|l| l == syslib) {
                        libs.push(syslib.into());
                    }
                }
            }
            for fl in extra_link_flags {
                let name = fl.strip_suffix(".lib").unwrap_or(fl);
                if !libs.iter().any(|l| l == name) {
                    libs.push(name.to_owned());
                }
            }
        }

        let fmt_list = |xs: &[String]| -> String {
            xs.iter()
                .map(|s| quote_blood_str(s))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut manifest = String::new();
        let _ = writeln!(
            manifest,
            "Package {{\n\
             \x20 name: \"exact_app_blood\"\n\
             \x20 ffi: Ffi {{\n\
             \x20   symbols: [{}]\n\
             \x20   common: Link {{",
            fmt_list(&symbols)
        );
        let _ = writeln!(manifest, "      c_sources: [{}]", fmt_list(&c_sources));
        let _ = writeln!(manifest, "      include_dirs: [\"include\"]");
        let _ = writeln!(manifest, "      c_flags: [{}]", fmt_list(&c_flags));
        if !lib_dirs.is_empty() {
            let _ = writeln!(manifest, "      lib_dirs: [{}]", fmt_list(&lib_dirs));
        }
        if !libs.is_empty() {
            let _ = writeln!(manifest, "      libs: [{}]", fmt_list(&libs));
        }
        if !frameworks.is_empty() {
            let _ = writeln!(manifest, "      frameworks: [{}]", fmt_list(&frameworks));
        }
        if !ld_flags.is_empty() {
            let _ = writeln!(manifest, "      ld_flags: [{}]", fmt_list(&ld_flags));
        }
        manifest.push_str("    }\n  }\n}\n");
        write_changed(&pkg_dir.join("package.blood"), &manifest)?;

        Ok((watched, link_flags))
    }

    pub(crate) fn check_blood(&self, _source: &Path) -> Result<(), String> {
        let blood = find_blood(self.env)?;
        let _ = blood_target(self.target)?;
        if self.target.contains("windows-msvc") {
            let _ = find_windows_blood_clang(self.target, self.env)?;
        }
        let pkg_dir = self.work.join("blood").join(self.target).join("check/pkg");
        let cfg = code_config::load(self.app, "blood", self.target)?;
        let _ = self.prepare_blood_package(
            &pkg_dir,
            &cfg,
            self.target.starts_with("wasm32"),
            crate::Language::Blood.entry_symbol(),
            None,
        )?;
        let mut cmd = Command::new(&blood);
        cmd.current_dir(crate::c::msvc_path(&pkg_dir)).arg("check");
        run(cmd, "check app.blood")
    }

    /// Builds `app.blood` (together with `entry` and any sibling language archives) directly into
    /// a Windows desktop DLL via `blood build --emit cdylib`, because Blood 0.0.28 does not
    /// support `--emit staticlib` on `x86_64-pc-windows-msvc`.
    pub(crate) fn build_blood_windows_dll(
        &self,
        release: bool,
        entry: &Path,
        extra_archives: &[PathBuf],
        extra_link_flags: &[String],
        out_dll: &Path,
    ) -> Result<Vec<PathBuf>, String> {
        let blood = find_blood(self.env)?;
        let clang = find_windows_blood_clang(self.target, self.env)?;
        let profile = if release { "release" } else { "debug" };
        let out_dir = self.work.join("blood").join(self.target).join(profile);
        let pkg_dir = out_dir.join("pkg");
        fs::create_dir_all(&out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;

        let cfg = code_config::load(self.app, "blood", self.target)?;
        let (watched_list, _) = self.prepare_blood_package(
            &pkg_dir,
            &cfg,
            false,
            crate::Language::Blood.entry_symbol(),
            Some((entry, extra_archives, extra_link_flags)),
        )?;

        let mut cmd = Command::new(&blood);
        cmd.current_dir(crate::c::msvc_path(&pkg_dir))
            .args([
                "build",
                "exact_app_blood",
                "--emit",
                "cdylib",
                "--rt-prefix",
                "exact_blood",
            ])
            .arg(if release { "--release" } else { "--dev" })
            .arg("-o")
            .arg(crate::c::msvc_path(out_dll))
            .env("BLOOD_OFFLINE", "1")
            .env("BLOOD_CC", &clang);
        run(cmd, "compile app.blood")?;

        let mut watched = BTreeSet::new();
        for p in watched_list {
            watched.insert(p);
        }
        for w in &cfg.watch {
            watched.insert(w.clone());
        }
        if let Some(plans) = self.plans {
            for cf in &plans.contract_files {
                watched.insert(cf.clone());
            }
        }
        let files: Vec<PathBuf> = watched.into_iter().collect();
        write_depfile(out_dll, files.iter().map(PathBuf::as_path))?;
        Ok(files)
    }

    pub(crate) fn build_blood(
        &self,
        _source: &Path,
        release: bool,
        symbol: &str,
    ) -> Result<Built, String> {
        let blood = find_blood(self.env)?;
        let btarget = blood_target(self.target)?;
        let is_wasm = self.target.starts_with("wasm32");
        let is_msvc = self.target.contains("windows-msvc");
        let profile = if release { "release" } else { "debug" };
        let out_dir = self.work.join("blood").join(self.target).join(profile);
        let pkg_dir = out_dir.join("pkg");
        fs::create_dir_all(&out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;

        let cfg = code_config::load(self.app, "blood", self.target)?;
        let (watched_list, link_flags) =
            self.prepare_blood_package(&pkg_dir, &cfg, is_wasm, symbol, None)?;

        let library = out_dir.join(self.crate_type.artifact(self.target));
        let emit_kind = match self.crate_type {
            CrateType::StaticLib => "staticlib",
            CrateType::Cdylib => "cdylib",
        };

        let mut cmd = Command::new(&blood);
        cmd.current_dir(crate::c::msvc_path(&pkg_dir))
            .args(["build", "exact_app_blood", "--emit", emit_kind])
            .arg(if release { "--release" } else { "--dev" })
            .arg("-o")
            .arg(crate::c::msvc_path(&library))
            .env("BLOOD_OFFLINE", "1");
        if is_msvc {
            let clang = find_windows_blood_clang(self.target, self.env)?;
            cmd.env("BLOOD_CC", &clang);
        }

        if is_wasm {
            let wasm_ld = find_wasm_ld(self.env)?;
            cmd.args(["--target", "wasm32-unknown-unknown"])
                .env("BLOOD_WASM_LD", &wasm_ld)
                .env("BLOOD_CPU", "-mno-simd128");
            if release {
                cmd.args(["--opt", "z"]);
            }
        } else {
            cmd.args(["--rt-prefix", "exact_blood"]);
            if let Some(t) = btarget {
                cmd.args(["--target", t]);
                if t == "ios-sim-arm64" {
                    let sdk = xcrun_sdk_path("iphonesimulator")?;
                    cmd.env("BLOOD_IOS_SIMULATOR_SDK", &sdk);
                } else if t == "ios-arm64" {
                    let sdk = xcrun_sdk_path("iphoneos")?;
                    cmd.env("BLOOD_IOS_SDK", &sdk);
                } else if t == "watchos-sim-arm64" {
                    let sdk = xcrun_sdk_path("watchsimulator")?;
                    cmd.env("BLOOD_WATCHOS_SIMULATOR_SDK", &sdk);
                } else if t == "watchos-arm64" {
                    let sdk = xcrun_sdk_path("watchos")?;
                    cmd.env("BLOOD_WATCHOS_SDK", &sdk);
                }
            }
        }
        // Prefer Apple Clang on macOS native builds (avoids Homebrew LLVM 23.1.0 vectorization bug).
        if !is_wasm && cfg!(target_os = "macos") && std::env::var_os("BLOOD_CC").is_none() {
            let apple_cc = Path::new("/usr/bin/clang");
            if apple_cc.is_file() {
                cmd.env("BLOOD_CC", apple_cc);
            }
        }
        run(cmd, "compile app.blood")?;

        let mut watched = BTreeSet::new();
        for p in watched_list {
            watched.insert(p);
        }
        for w in &cfg.watch {
            watched.insert(w.clone());
        }
        if let Some(plans) = self.plans {
            for cf in &plans.contract_files {
                watched.insert(cf.clone());
            }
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
