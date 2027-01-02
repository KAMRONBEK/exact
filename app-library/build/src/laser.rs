//! Laser S compiler discovery, exact commit pinning, checking, and cross-compilation for `app.lsr`
//! across macOS, iOS, Android, hostless tests, and freestanding `wasm32` (LLP 1279 D2, D5, D6).

use crate::{
    apple_target, apple_triple, code_config, codegen::ContractPlans, codegen_laser, direct,
    direct_laser, env_value, run, write_changed, write_depfile, xcrun_sdk_path, Built, CrateType,
    Host, Language, Package,
};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

/// Exact Laser S commit accepted by this Exact release (LLP 1279 D6).
pub const REQUIRED_LASER_COMMIT: &str = "ccbb448c489dc56515e6827768728bbbac3c51e1";
pub const REQUIRED_LASER_SHORT: &str = "ccbb448";

/// Finds the installed Laser S compiler (`r/laser.py`) and verifies it is at
/// [`REQUIRED_LASER_COMMIT`]. Never downloads a compiler automatically.
pub fn find_laser(env: &[(&str, &str)]) -> Result<PathBuf, String> {
    let env_override = env_value(env, "EXACT_LASER_S")
        .map(str::to_owned)
        .or_else(|| std::env::var("EXACT_LASER_S").ok());
    let mut candidates = Vec::new();
    if let Some(p) = env_override.filter(|s| !s.is_empty()) {
        candidates.push(PathBuf::from(p));
    } else {
        if let Ok(home) = std::env::var("HOME") {
            let h = PathBuf::from(home);
            candidates.push(h.join(".laser-s"));
            candidates.push(h.join(".local/share/laser-s"));
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            let h = PathBuf::from(profile);
            candidates.push(h.join(".laser-s"));
        }
    }

    let mut found_wrong: Option<(String, PathBuf)> = None;
    for raw in candidates {
        let (repo_dir, laser_py) = if raw.file_name().and_then(|s| s.to_str()) == Some("laser.py") {
            let repo = raw
                .parent()
                .and_then(Path::parent)
                .map(Path::to_path_buf)
                .unwrap_or_else(|| raw.clone());
            (repo, raw)
        } else {
            (raw.clone(), raw.join("r/laser.py"))
        };
        if !laser_py.is_file() {
            continue;
        }
        let ver = read_laser_commit(&repo_dir);
        if ver
            .as_deref()
            .is_some_and(|v| v == REQUIRED_LASER_COMMIT || v.starts_with(REQUIRED_LASER_SHORT))
        {
            return Ok(laser_py);
        }
        if found_wrong.is_none() {
            found_wrong = Some((ver.unwrap_or_else(|| "unknown".into()), repo_dir));
        }
    }

    if let Some((found, path)) = found_wrong {
        let short: String = found.chars().take(7).collect();
        return Err(format!(
            "Exact requires Laser S commit {REQUIRED_LASER_SHORT} to compile app.lsr, found `{short}` at {}; check out commit {REQUIRED_LASER_SHORT} or set EXACT_LASER_S.",
            path.display()
        ));
    }
    Err(format!(
        "Compiling app.lsr requires Laser S at commit {REQUIRED_LASER_SHORT} and python3; clone Laser S at commit {REQUIRED_LASER_SHORT} and set EXACT_LASER_S to the repository path."
    ))
}

fn read_laser_commit(repo_dir: &Path) -> Option<String> {
    let ver_file = repo_dir.join(".laser-version");
    if let Ok(s) = fs::read_to_string(&ver_file) {
        let trimmed = s.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_owned());
        }
    }
    let out = Command::new("git")
        .arg("-C")
        .arg(repo_dir)
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()?;
    if out.status.success() {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        if !s.is_empty() {
            return Some(s);
        }
    }
    None
}

fn render_laser_all(
    app: &Path,
    plans: &ContractPlans,
) -> Result<(codegen_laser::GeneratedLaser, BTreeSet<String>), String> {
    let lsr_path = crate::entry_path(app, Language::Laser);
    let text = fs::read_to_string(&lsr_path).map_err(|e| format!("{}: {e}", lsr_path.display()))?;
    let decl = direct_laser::parse_laser_export_header(&text)?.for_entry(&lsr_path);
    let hooks = direct_laser::scan_laser_hooks(&text);
    let direct_surface = direct::inspect_lang(app, Language::Laser)?;
    let used_pkgs =
        crate::codegen_packages::used_packages(app, crate::Language::Laser, Some(plans));
    let pkgs_c = crate::codegen_packages::render_laser_packages_c(&used_pkgs)?;
    let gen = codegen_laser::generate_laser_files(plans, &decl, &direct_surface, hooks, &pkgs_c)?;
    Ok((gen, used_pkgs))
}

/// Renders combined generated Laser S sources for caching digests.
pub fn laser_types_source(app: &Path, plans: &ContractPlans) -> Result<String, String> {
    let (g, used_pkgs) = render_laser_all(app, plans)?;
    let pkgs_lsr = crate::codegen_packages::render_packages_laser(&used_pkgs)?;
    Ok(format!(
        "{}\n// --- PACKAGES ---\n{}\n// --- ENTRY ---\n{}\n// --- BRIDGE ---\n{}",
        g.types_lsr, pkgs_lsr, g.entry_lsr, g.bridge_c
    ))
}

fn find_python() -> Result<PathBuf, String> {
    for cand in ["python3", "python"] {
        if let Ok(out) = Command::new(cand).arg("--version").output() {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                let err = String::from_utf8_lossy(&out.stderr);
                if text.trim().starts_with("Python 3.") || err.trim().starts_with("Python 3.") {
                    return Ok(PathBuf::from(cand));
                }
            }
        }
    }
    Err(format!(
        "Compiling app.lsr requires Laser S at commit {REQUIRED_LASER_SHORT} and Python 3; install Python 3 and set EXACT_LASER_S."
    ))
}

fn find_c_compiler(target: &str, env: &[(&str, &str)]) -> Result<PathBuf, String> {
    let lower = target.replace('-', "_");
    for key in [
        format!("CC_{lower}"),
        format!("CC_{}", lower.to_uppercase()),
    ] {
        if let Some(cc) = env_value(env, &key).filter(|s| !s.is_empty()) {
            return Ok(PathBuf::from(cc));
        }
        if let Ok(cc) = std::env::var(&key) {
            if !cc.is_empty() {
                return Ok(PathBuf::from(cc));
            }
        }
    }
    if target.starts_with("wasm32") {
        for cand in [
            "/opt/homebrew/opt/llvm/bin/clang",
            "/usr/local/opt/llvm/bin/clang",
            "clang",
        ] {
            let p = PathBuf::from(cand);
            if cand.starts_with('/') && !p.is_file() {
                continue;
            }
            let ok = Command::new(&p)
                .args([
                    "--target=wasm32-unknown-unknown",
                    "-x",
                    "c",
                    "-c",
                    "-o",
                    "/dev/null",
                    "-",
                ])
                .stdin(std::process::Stdio::null())
                .output()
                .is_ok_and(|o| o.status.success());
            if ok {
                return Ok(p);
            }
        }
        return Err(
            "Compiling app.lsr for the web requires clang with the wasm32 target (for example `brew install llvm`)."
                .into(),
        );
    }
    if target.contains("-linux-") && !target.contains("android") {
        for cand in ["clang", "cc", "gcc"] {
            if Command::new(cand)
                .arg("--version")
                .output()
                .is_ok_and(|o| o.status.success())
            {
                return Ok(PathBuf::from(cand));
            }
        }
    }
    Ok(PathBuf::from("clang"))
}

impl Package<'_> {
    fn prepare_laser_sources(
        &self,
        stage_dir: &Path,
        cfg: &code_config::CodeConfig,
        symbol: &str,
    ) -> Result<(PathBuf, PathBuf, Vec<PathBuf>), String> {
        let plans = self.plans.ok_or_else(|| {
            "app.lsr requires compiled Contract plans for exact_types.lsr.".to_owned()
        })?;
        fs::create_dir_all(stage_dir).map_err(|e| format!("{}: {e}", stage_dir.display()))?;
        let (gen, used_pkgs) = render_laser_all(self.app, plans)?;

        let sdk_lsr = self.root.join("app-library/laser/exact_app.lsr");
        let sdk_text =
            fs::read_to_string(&sdk_lsr).map_err(|e| format!("{}: {e}", sdk_lsr.display()))?;
        write_changed(&stage_dir.join("exact_app.lsr"), &sdk_text)?;
        write_changed(&stage_dir.join("exact_types.lsr"), &gen.types_lsr)?;
        if !used_pkgs.is_empty() {
            let pkgs_h = crate::codegen_packages::render_packages_c(&used_pkgs)?;
            write_changed(&stage_dir.join("exact_packages.h"), &pkgs_h)?;
        }
        let pkgs_lsr = crate::codegen_packages::render_packages_laser(&used_pkgs)?;
        write_changed(&stage_dir.join("exact_packages.lsr"), &pkgs_lsr)?;
        let entry_lsr = stage_dir.join("exact_entry.lsr");
        write_changed(&entry_lsr, &gen.entry_lsr)?;
        let bridge_c = stage_dir.join("exact_laser_bridge.c");
        write_changed(
            &bridge_c,
            &gen.bridge_c
                .replace(crate::Language::Laser.entry_symbol(), symbol),
        )?;

        // Stage app.lsr + sibling `.lsr` files so `use <sibling>` resolves beside exact_entry.lsr.
        let mut lsr_watched = Vec::new();
        let app_lsr = self.app.join("app.lsr");
        let app_text =
            fs::read_to_string(&app_lsr).map_err(|e| format!("{}: {e}", app_lsr.display()))?;
        write_changed(&stage_dir.join("app.lsr"), &app_text)?;
        lsr_watched.push(app_lsr.canonicalize().unwrap_or(app_lsr));

        if let Ok(entries) = fs::read_dir(self.app) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("lsr") {
                    if let Some(name) = p.file_name() {
                        if name != "app.lsr" {
                            let body = fs::read_to_string(&p)
                                .map_err(|e| format!("{}: {e}", p.display()))?;
                            write_changed(&stage_dir.join(name), &body)?;
                            lsr_watched.push(p.canonicalize().unwrap_or(p));
                        }
                    }
                }
            }
        }
        for src in &cfg.sources {
            if src.extension().and_then(|s| s.to_str()) == Some("lsr") {
                if let Some(name) = src.file_name() {
                    let body =
                        fs::read_to_string(src).map_err(|e| format!("{}: {e}", src.display()))?;
                    write_changed(&stage_dir.join(name), &body)?;
                    lsr_watched.push(src.canonicalize().unwrap_or_else(|_| src.clone()));
                }
            }
        }
        Ok((entry_lsr, bridge_c, lsr_watched))
    }

    fn run_laser_codegen(
        &self,
        laser_py: &Path,
        entry_lsr: &Path,
        out_c: &Path,
        cache_dir: &Path,
    ) -> Result<(), String> {
        fs::create_dir_all(cache_dir).map_err(|e| format!("{}: {e}", cache_dir.display()))?;
        let python = find_python()?;
        let mut cmd = Command::new(python);
        cmd.arg("-B")
            .arg(laser_py)
            .args(["build"])
            .arg(entry_lsr)
            .args(["--whole", "-o"])
            .arg(out_c)
            .env("LASER_TURNS", "1")
            .env("LASER_CACHE", cache_dir);
        run(cmd, "compile app.lsr")
    }

    pub(crate) fn check_laser(&self, _source: &Path) -> Result<(), String> {
        if self.target.contains("windows") {
            return Language::Laser.check_host(Host::Windows);
        }
        let laser_py = find_laser(self.env)?;
        let out_dir = self.work.join("laser").join(self.target).join("check");
        let stage_dir = out_dir.join("src");
        let cfg = code_config::load(self.app, "laser", self.target)?;
        let (entry_lsr, _bridge_c, _) =
            self.prepare_laser_sources(&stage_dir, &cfg, crate::Language::Laser.entry_symbol())?;
        let out_c = stage_dir.join("laser_out.c");
        self.run_laser_codegen(
            &laser_py,
            &entry_lsr,
            &out_c,
            &self.work.join("laser/cache"),
        )
    }

    pub(crate) fn build_laser(
        &self,
        _source: &Path,
        release: bool,
        symbol: &str,
    ) -> Result<Built, String> {
        if self.target.contains("windows") {
            Language::Laser.check_host(Host::Windows)?;
        }
        let laser_py = find_laser(self.env)?;
        let is_wasm = self.target.starts_with("wasm32");
        let is_apple = self.target.contains("-apple-");
        let profile = if release { "release" } else { "debug" };
        let out_dir = self.work.join("laser").join(self.target).join(profile);
        let stage_dir = out_dir.join("src");
        let obj_dir = out_dir.join("obj");
        fs::create_dir_all(&obj_dir).map_err(|e| format!("{}: {e}", obj_dir.display()))?;

        let cfg = code_config::load(self.app, "laser", self.target)?;
        let (entry_lsr, bridge_c, lsr_watched) =
            self.prepare_laser_sources(&stage_dir, &cfg, symbol)?;
        let laser_c = stage_dir.join("laser_out.c");
        self.run_laser_codegen(
            &laser_py,
            &entry_lsr,
            &laser_c,
            &self.work.join("laser/cache"),
        )?;

        // Collect archives and link flags from `code.laser.libraries`.
        let mut archives = Vec::new();
        let mut link_flags = Vec::new();
        for dep in &cfg.libraries {
            match dep {
                code_config::LibraryDep::Archive(p) => archives.push(p.clone()),
                code_config::LibraryDep::Framework(fw) => {
                    if !is_apple {
                        return Err(format!(
                            "app.json: framework `{fw}.framework` in `code.laser.libraries` is only supported on Apple targets."
                        ));
                    }
                    link_flags.push("-framework".into());
                    link_flags.push(fw.clone());
                }
                code_config::LibraryDep::System(sys) => {
                    if is_wasm {
                        return Err(format!(
                            "app.json: system library `{sys}` in `code.laser.libraries` is not supported on the web."
                        ));
                    }
                    link_flags.push(format!("-l{sys}"));
                }
                code_config::LibraryDep::Named { name, .. } => {
                    return Err(format!(
                        "app.json: named module `{name}` in `code.laser.libraries` is not supported; put sibling `.lsr` files beside `app.lsr` or under `code.laser.sources`."
                    ));
                }
            }
        }

        let abi_inc = self.root.join("app-library/abi/include");
        let c_sdk_inc = self.root.join("app-library/c");
        let laser_sdk_inc = self.root.join("app-library/laser");
        let laser_wasm_inc = self.root.join("app-library/laser/wasm_inc");
        let laser_repo_r = laser_py
            .parent()
            .ok_or("invalid laser.py path")?
            .to_path_buf();

        // Compile bridge + any sibling C sources declared in `code.laser.sources`.
        let mut c_sources = vec![bridge_c];
        for s in &cfg.sources {
            if s.extension().and_then(|e| e.to_str()) == Some("c") {
                c_sources.push(s.clone());
            }
        }
        let library = out_dir.join(self.crate_type.artifact(self.target));

        let cc = find_c_compiler(self.target, self.env)?;

        let mut base_flags: Vec<String> = vec![
            "-std=gnu11".into(),
            "-fno-strict-aliasing".into(),
            "-ffp-contract=off".into(),
            "-Wno-ignored-attributes".into(),
            "-Wno-unused-function".into(),
            "-Wno-unused-parameter".into(),
            "-Wno-parentheses".into(),
            if is_wasm {
                if release {
                    "-Oz".into()
                } else {
                    "-O1".into()
                }
            } else if release {
                "-O3".into()
            } else {
                "-O1".into()
            },
        ];

        if is_wasm {
            base_flags.extend([
                "--target=wasm32-unknown-unknown".into(),
                "-nostdlib".into(),
                "-fno-builtin".into(),
                "-I".into(),
                laser_wasm_inc.to_string_lossy().into_owned(),
            ]);
        } else if is_apple {
            let apple = apple_target(self.target)?;
            let min = env_value(self.env, apple.min_env).unwrap_or(apple.default_min);
            let triple = apple_triple(self.target, apple.clang_system, min, apple.simulator);
            let sdk = xcrun_sdk_path(apple.sdk)?;
            base_flags.extend([
                "-target".into(),
                triple,
                "-isysroot".into(),
                sdk.to_string_lossy().into_owned(),
                "-fPIC".into(),
            ]);
        } else {
            base_flags.push("-fPIC".into());
        }
        if !is_wasm {
            base_flags.push("-g1".into());
        }
        if self.crate_type == CrateType::StaticLib && !is_wasm {
            base_flags.push("-fvisibility=hidden".into());
        }
        base_flags.extend([
            "-I".into(),
            stage_dir.to_string_lossy().into_owned(),
            "-I".into(),
            abi_inc.to_string_lossy().into_owned(),
            "-I".into(),
            c_sdk_inc.to_string_lossy().into_owned(),
            "-I".into(),
            laser_sdk_inc.to_string_lossy().into_owned(),
            "-I".into(),
            laser_repo_r.to_string_lossy().into_owned(),
        ]);
        for inc in &cfg.includes {
            base_flags.push("-I".into());
            base_flags.push(inc.to_string_lossy().into_owned());
        }
        for fl in &cfg.flags {
            base_flags.push(fl.clone());
        }

        let mut objects = Vec::with_capacity(c_sources.len());
        for (idx, c_file) in c_sources.iter().enumerate() {
            let obj = obj_dir.join(format!("lsr_{idx}.o"));
            let mut cmd = Command::new(&cc);
            cmd.args(&base_flags)
                .arg("-c")
                .arg(c_file)
                .arg("-o")
                .arg(&obj);
            run(cmd, "compile app.lsr C bridge")?;
            objects.push(obj);
        }

        let _ = fs::remove_file(&library);
        match self.crate_type {
            CrateType::Cdylib if is_wasm => {
                let mut cmd = Command::new(&cc);
                cmd.args([
                    "--target=wasm32-unknown-unknown",
                    "-nostdlib",
                    "-Wl,--no-entry",
                    "-Wl,--export-dynamic",
                    "-Wl,--gc-sections",
                ])
                .args(crate::WASM_STACK.map(|arg| format!("-Wl,{arg}")));
                if release {
                    cmd.arg("-Wl,--strip-all");
                }
                for obj in &objects {
                    cmd.arg(obj);
                }
                for arc in &archives {
                    cmd.arg(arc);
                }
                cmd.arg("-o").arg(&library);
                run(cmd, "link app.lsr wasm")?;
            }
            CrateType::Cdylib => {
                let mut cmd = Command::new(&cc);
                if is_apple {
                    let apple = apple_target(self.target)?;
                    let min = env_value(self.env, apple.min_env).unwrap_or(apple.default_min);
                    let triple =
                        apple_triple(self.target, apple.clang_system, min, apple.simulator);
                    let sdk = xcrun_sdk_path(apple.sdk)?;
                    cmd.args(["-target", &triple, "-isysroot"])
                        .arg(&sdk)
                        .arg("-dynamiclib");
                } else {
                    cmd.arg("-shared");
                }
                for obj in &objects {
                    cmd.arg(obj);
                }
                for arc in &archives {
                    cmd.arg(arc);
                }
                cmd.args(&link_flags).arg("-lm").arg("-o").arg(&library);
                run(cmd, "link app.lsr shared library")?;
            }
            CrateType::StaticLib => {
                if is_apple {
                    let mut libtool = Command::new("xcrun");
                    libtool.args(["libtool", "-static", "-o"]).arg(&library);
                    for obj in &objects {
                        libtool.arg(obj);
                    }
                    for arc in &archives {
                        libtool.arg(arc);
                    }
                    run(libtool, "archive app.lsr")?;
                } else {
                    let lower = self.target.replace('-', "_");
                    let ar_bin = env_value(self.env, &format!("AR_{lower}")).unwrap_or("ar");
                    let mut all_members = objects.clone();
                    if !archives.is_empty() {
                        let ext_dir = out_dir.join("merge_objs");
                        let _ = fs::remove_dir_all(&ext_dir);
                        fs::create_dir_all(&ext_dir)
                            .map_err(|e| format!("{}: {e}", ext_dir.display()))?;
                        for (i, arc) in archives.iter().enumerate() {
                            if arc.extension().and_then(|s| s.to_str()) == Some("o") {
                                all_members.push(arc.clone());
                            } else {
                                let sub = ext_dir.join(format!("a{i}"));
                                fs::create_dir_all(&sub)
                                    .map_err(|e| format!("{}: {e}", sub.display()))?;
                                let mut ex = Command::new(ar_bin);
                                ex.current_dir(&sub).arg("x").arg(arc);
                                run(ex, "extract Laser S archive")?;
                                if let Ok(entries) = fs::read_dir(&sub) {
                                    let mut ms: Vec<PathBuf> = entries
                                        .flatten()
                                        .map(|e| e.path())
                                        .filter(|p| p.is_file())
                                        .collect();
                                    ms.sort();
                                    all_members.extend(ms);
                                }
                            }
                        }
                    }
                    let mut ar = Command::new(ar_bin);
                    ar.arg("rcs").arg(&library);
                    for m in &all_members {
                        ar.arg(m);
                    }
                    run(ar, "archive app.lsr")?;
                }
            }
        }

        let mut watched = BTreeSet::new();
        for p in lsr_watched {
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
