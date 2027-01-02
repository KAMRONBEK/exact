//! Zig 0.15.2 compiler discovery, exact version pinning, checking, and cross-compilation for
//! `app.zig` across macOS, iOS, Android, hostless tests, and freestanding `wasm32`
//! (LLP 1279 D2, D5, D6).

use crate::{
    code_config, codegen::ContractPlans, codegen_zig, direct, direct_zig, env_value, run,
    write_changed, write_depfile, Built, CrateType, Language, Package,
};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

/// Exact Zig compiler version accepted by this Exact release (LLP 1279 D6).
pub const REQUIRED_ZIG_VERSION: &str = "0.15.2";

/// Finds the installed Zig compiler and verifies it is exactly [`REQUIRED_ZIG_VERSION`]. Never
/// downloads a compiler automatically.
pub fn find_zig(env: &[(&str, &str)]) -> Result<PathBuf, String> {
    let env_override = env_value(env, "EXACT_ZIG")
        .map(str::to_owned)
        .or_else(|| std::env::var("EXACT_ZIG").ok());
    let mut candidates = Vec::new();
    if let Some(p) = env_override.filter(|s| !s.is_empty()) {
        candidates.push(PathBuf::from(p));
    } else {
        candidates.push(PathBuf::from("zig"));
        candidates.push(PathBuf::from("/opt/homebrew/bin/zig"));
        candidates.push(PathBuf::from("/usr/local/bin/zig"));
    }

    let mut found_wrong: Option<(String, PathBuf)> = None;
    for cand in candidates {
        if cand.components().count() > 1 && !cand.is_file() {
            continue;
        }
        let Ok(out) = Command::new(&cand).arg("version").output() else {
            continue;
        };
        if !out.status.success() {
            continue;
        }
        let ver = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        if ver == REQUIRED_ZIG_VERSION {
            return Ok(cand);
        }
        if found_wrong.is_none() {
            found_wrong = Some((ver, cand));
        }
    }

    if let Some((found, path)) = found_wrong {
        return Err(format!(
            "Exact requires Zig {REQUIRED_ZIG_VERSION} to compile app.zig, found Zig {found} at {}; install Zig {REQUIRED_ZIG_VERSION} from https://ziglang.org/download/ or set EXACT_ZIG.",
            path.display()
        ));
    }
    Err(format!(
        "Compiling app.zig requires Zig {REQUIRED_ZIG_VERSION}; install Zig {REQUIRED_ZIG_VERSION} from https://ziglang.org/download/ or `brew install zig` (or set EXACT_ZIG)."
    ))
}

fn zig_target(target: &str, env: &[(&str, &str)]) -> Result<String, String> {
    match target {
        "aarch64-apple-darwin" | "x86_64-apple-darwin" => {
            let arch = if target.starts_with("aarch64") {
                "aarch64"
            } else {
                "x86_64"
            };
            let min = env_value(env, "MACOSX_DEPLOYMENT_TARGET").unwrap_or("14.0");
            Ok(format!("{arch}-macos.{min}"))
        }
        "aarch64-apple-ios" => {
            let min = env_value(env, "IPHONEOS_DEPLOYMENT_TARGET").unwrap_or("16.0");
            Ok(format!("aarch64-ios.{min}"))
        }
        "aarch64-apple-ios-sim" | "x86_64-apple-ios" => {
            let arch = if target.starts_with("aarch64") {
                "aarch64"
            } else {
                "x86_64"
            };
            let min = env_value(env, "IPHONEOS_DEPLOYMENT_TARGET").unwrap_or("16.0");
            Ok(format!("{arch}-ios.{min}-simulator"))
        }
        "aarch64-apple-watchos" => {
            let min = env_value(env, "WATCHOS_DEPLOYMENT_TARGET").unwrap_or("26.0");
            Ok(format!("aarch64-watchos.{min}"))
        }
        "aarch64-apple-watchos-sim" | "x86_64-apple-watchos" => {
            let arch = if target.starts_with("aarch64") {
                "aarch64"
            } else {
                "x86_64"
            };
            let min = env_value(env, "WATCHOS_DEPLOYMENT_TARGET").unwrap_or("26.0");
            Ok(format!("{arch}-watchos.{min}-simulator"))
        }
        "aarch64-linux-android" => Ok("aarch64-linux-android".into()),
        "armv7-linux-androideabi" => Ok("arm-linux-androideabi".into()),
        "x86_64-unknown-linux-gnu" => Ok("x86_64-linux-gnu".into()),
        "aarch64-unknown-linux-gnu" => Ok("aarch64-linux-gnu".into()),
        "x86_64-pc-windows-msvc" => Ok("x86_64-windows-msvc".into()),
        "aarch64-pc-windows-msvc" => Ok("aarch64-windows-msvc".into()),
        t if t.starts_with("wasm32") => Ok("wasm32-freestanding".into()),
        other => Err(format!(
            "Zig app code does not support target `{other}` yet."
        )),
    }
}

/// Renders `(exact_types.zig, exact_entry.zig)` for `app.zig`, returning a combined digestable
/// source string for build caching.
pub fn zig_types_source(app: &Path, plans: &ContractPlans) -> Result<String, String> {
    let (types_zig, entry_zig) = render_zig_pair(app, plans)?;
    Ok(format!("{types_zig}\n// --- ENTRY ---\n{entry_zig}"))
}

fn render_zig_pair(app: &Path, plans: &ContractPlans) -> Result<(String, String), String> {
    let zig_path = crate::entry_path(app, Language::Zig);
    let text = fs::read_to_string(&zig_path).map_err(|e| format!("{}: {e}", zig_path.display()))?;
    let decl = direct_zig::parse_zig_export_header(&text)?.for_entry(&zig_path);
    let direct_surface = direct::inspect_lang(app, Language::Zig)?;
    codegen_zig::generate_zig_files(plans, &decl, &direct_surface)
}

struct ResolvedZigDeps {
    named_modules: Vec<(String, PathBuf)>,
    archives: Vec<PathBuf>,
    zig_link_flags: Vec<String>,
    host_link_flags: Vec<String>,
}

fn resolve_zig_libraries(
    cfg: &code_config::CodeConfig,
    target: &str,
) -> Result<ResolvedZigDeps, String> {
    let is_wasm = target.starts_with("wasm32");
    let is_apple = target.contains("-apple-");
    let is_msvc = target.contains("windows-msvc");
    let mut named_modules = Vec::new();
    let mut archives = Vec::new();
    let mut zig_link_flags = Vec::new();
    let mut host_link_flags = Vec::new();
    for dep in &cfg.libraries {
        match dep {
            code_config::LibraryDep::Named { name, path } => {
                named_modules.push((name.clone(), path.clone()));
            }
            code_config::LibraryDep::Archive(path) => archives.push(path.clone()),
            code_config::LibraryDep::Framework(fw) => {
                if !is_apple {
                    return Err(format!(
                        "app.json: framework `{fw}.framework` in `code.zig.libraries` is only supported on Apple targets."
                    ));
                }
                zig_link_flags.push("-framework".into());
                zig_link_flags.push(fw.clone());
                host_link_flags.push("-framework".into());
                host_link_flags.push(fw.clone());
            }
            code_config::LibraryDep::System(sys) => {
                if is_wasm {
                    return Err(format!(
                        "app.json: system library `{sys}` in `code.zig.libraries` is not supported on the web."
                    ));
                }
                zig_link_flags.push(format!("-l{sys}"));
                if is_msvc {
                    host_link_flags.push(if sys.ends_with(".lib") {
                        sys.clone()
                    } else {
                        format!("{sys}.lib")
                    });
                } else {
                    host_link_flags.push(format!("-l{sys}"));
                }
            }
        }
    }
    Ok(ResolvedZigDeps {
        named_modules,
        archives,
        zig_link_flags,
        host_link_flags,
    })
}

struct ZigGenPaths {
    gen_dir: PathBuf,
    types_path: PathBuf,
    entry_path: PathBuf,
    packages_zig_path: PathBuf,
    packages_c_path: Option<PathBuf>,
}

impl Package<'_> {
    fn prepare_zig_gen(&self, out_dir: &Path, symbol: &str) -> Result<ZigGenPaths, String> {
        let plans = self.plans.ok_or_else(|| {
            "app.zig requires compiled Contract plans for exact_types.zig.".to_owned()
        })?;
        let gen_dir = out_dir.join("gen");
        fs::create_dir_all(&gen_dir).map_err(|e| format!("{}: {e}", gen_dir.display()))?;
        let (types_zig, entry_zig) = render_zig_pair(self.app, plans)?;
        let types_path = gen_dir.join("exact_types.zig");
        let entry_path = gen_dir.join("exact_entry.zig");
        write_changed(&types_path, &types_zig)?;
        write_changed(
            &entry_path,
            &entry_zig.replace(crate::Language::Zig.entry_symbol(), symbol),
        )?;

        let used =
            crate::codegen_packages::used_packages(self.app, crate::Language::Zig, Some(plans));
        let pkg_zig = crate::codegen_packages::render_packages_zig(&used)?;
        let packages_zig_path = gen_dir.join("exact_packages.zig");
        write_changed(&packages_zig_path, &pkg_zig)?;
        let packages_c_path = if used.is_empty() {
            None
        } else {
            let pkg_h = crate::codegen_packages::render_packages_c(&used)?;
            let pkg_c = crate::codegen_packages::render_zig_packages_c(&used)?;
            write_changed(&gen_dir.join("exact_packages.h"), &pkg_h)?;
            let p = gen_dir.join("exact_zig_pkgs.c");
            write_changed(&p, &pkg_c)?;
            Some(p)
        };
        Ok(ZigGenPaths {
            gen_dir,
            types_path,
            entry_path,
            packages_zig_path,
            packages_c_path,
        })
    }

    fn compile_zig_c_bridge(
        &self,
        zig: &Path,
        out_dir: &Path,
        gen: &ZigGenPaths,
        release: bool,
        cache_dir: &Path,
    ) -> Result<Vec<PathBuf>, String> {
        let obj_dir = out_dir.join("bridge_obj");
        fs::create_dir_all(&obj_dir).map_err(|e| format!("{}: {e}", obj_dir.display()))?;
        let abi_inc = self.root.join("app-library/abi/include");
        let c_inc = self.root.join("app-library/c");
        let bridge_c = self.root.join("app-library/zig/exact_zig_bridge.c");
        let mut sources = vec![("exact_zig_bridge", bridge_c)];
        if let Some(ref pk_c) = gen.packages_c_path {
            sources.push(("exact_zig_pkgs", pk_c.clone()));
        }

        let is_wasm = self.target.starts_with("wasm32");
        let is_msvc = self.target.contains("windows-msvc");
        let mut objs = Vec::with_capacity(sources.len());

        for (stem, src) in sources {
            let obj = obj_dir.join(if is_msvc {
                format!("{stem}.obj")
            } else {
                format!("{stem}.o")
            });
            if is_wasm {
                let mut cc = Command::new(zig);
                cc.args([
                    "cc",
                    "-target",
                    "wasm32-freestanding",
                    "-std=c11",
                    "-c",
                    if release { "-Oz" } else { "-O0" },
                ])
                .env("ZIG_LOCAL_CACHE_DIR", cache_dir.join("local"))
                .env("ZIG_GLOBAL_CACHE_DIR", cache_dir.join("global"))
                .arg("-I")
                .arg(&gen.gen_dir)
                .arg("-I")
                .arg(&abi_inc)
                .arg("-I")
                .arg(&c_inc)
                .arg("-o")
                .arg(&obj)
                .arg(&src);
                run(cc, "compile Zig wasm C bridge")?;
            } else if is_msvc {
                let cl_tool = crate::c::find_msvc_tool(self.target, "cl.exe")?;
                let mut fo = std::ffi::OsString::from("/Fo");
                fo.push(crate::c::msvc_path(&obj));
                let mut cl = cl_tool.to_command();
                cl.args(["/nologo", "/std:c11", "/c", "/MT", "/Gy"])
                    .arg(if release { "/O2" } else { "/Od" })
                    .arg("/I")
                    .arg(crate::c::msvc_path(&gen.gen_dir))
                    .arg("/I")
                    .arg(crate::c::msvc_path(&abi_inc))
                    .arg("/I")
                    .arg(crate::c::msvc_path(&c_inc))
                    .arg(&fo)
                    .arg(crate::c::msvc_path(&src));
                run(cl, "compile Zig MSVC C bridge")?;
            } else {
                let (mut cc, _) = crate::c::c_compiler(self.target, self.env, out_dir)?;
                cc.arg(if release { "-O2" } else { "-O0" })
                    .arg("-c")
                    .arg("-I")
                    .arg(&gen.gen_dir)
                    .arg("-I")
                    .arg(&abi_inc)
                    .arg("-I")
                    .arg(&c_inc)
                    .arg("-o")
                    .arg(&obj)
                    .arg(&src);
                run(cc, "compile Zig C bridge")?;
            }
            objs.push(obj);
        }
        Ok(objs)
    }

    #[allow(clippy::too_many_arguments)]
    fn configure_zig_cmd(
        &self,
        zig: &Path,
        subcmd: &str,
        ztarget: &str,
        opt_flag: &str,
        pic: bool,
        strip: bool,
        link_libc: bool,
        gen: &ZigGenPaths,
        source: &Path,
        cfg: &code_config::CodeConfig,
        deps: &ResolvedZigDeps,
        cache_dir: &Path,
    ) -> Command {
        let sdk_root = crate::c::msvc_path(&self.root.join("app-library/zig/exact_app.zig"));
        let mut cmd = Command::new(zig);
        cmd.arg(subcmd)
            .arg("--cache-dir")
            .arg(crate::c::msvc_path(&cache_dir.join("local")))
            .arg("--global-cache-dir")
            .arg(crate::c::msvc_path(&cache_dir.join("global")));

        let push_mod_flags = |c: &mut Command, with_user: bool| {
            c.args(["-target", ztarget, opt_flag]);
            if pic {
                c.arg("-fPIC");
            }
            if strip {
                c.arg("-fstrip");
            }
            if with_user {
                for inc in &cfg.includes {
                    c.arg("-I").arg(crate::c::msvc_path(inc));
                }
                for flag in &cfg.flags {
                    c.arg(flag);
                }
            }
        };

        // In Zig 0.15.2 CLI, per-module options (`-target`, `-O`, `-fPIC`, `-fstrip`, `-lc`,
        // `-I`, `-l`, `-framework`) reset after each `-M` argument, so repeat them before every
        // module declaration.
        // 1. `root` = exact_entry.zig (main module)
        push_mod_flags(&mut cmd, true);
        if link_libc {
            cmd.arg("-lc");
            cmd.args(&deps.zig_link_flags);
        }
        for src in &cfg.sources {
            if src.extension().and_then(|s| s.to_str()) != Some("zig") {
                cmd.arg(crate::c::msvc_path(src));
            }
        }
        cmd.args(["--dep", "exact_app", "--dep", "exact_types", "--dep", "app"])
            .arg(format!(
                "-Mroot={}",
                crate::c::msvc_path(&gen.entry_path).display()
            ));

        // 2. `exact_app` = app-library/zig/exact_app.zig
        push_mod_flags(&mut cmd, false);
        cmd.arg(format!("-Mexact_app={}", sdk_root.display()));

        // 3. `exact_types` = exact_types.zig
        push_mod_flags(&mut cmd, false);
        cmd.args(["--dep", "exact_app"]).arg(format!(
            "-Mexact_types={}",
            crate::c::msvc_path(&gen.types_path).display()
        ));

        // 4. `exact_packages` = exact_packages.zig
        push_mod_flags(&mut cmd, false);
        cmd.args(["--dep", "exact_app"]).arg(format!(
            "-Mexact_packages={}",
            crate::c::msvc_path(&gen.packages_zig_path).display()
        ));

        // 5. `app` = app.zig
        push_mod_flags(&mut cmd, true);
        cmd.args([
            "--dep",
            "exact_app",
            "--dep",
            "exact_types",
            "--dep",
            "exact_packages",
        ]);
        for (name, _) in &deps.named_modules {
            cmd.args(["--dep", name]);
        }
        cmd.arg(format!("-Mapp={}", crate::c::msvc_path(source).display()));

        // 6. Named Zig modules from `code.zig.libraries`
        for (name, path) in &deps.named_modules {
            push_mod_flags(&mut cmd, true);
            cmd.arg(format!("-M{name}={}", crate::c::msvc_path(path).display()));
        }
        cmd
    }

    pub(crate) fn check_zig(&self, source: &Path) -> Result<(), String> {
        let zig = find_zig(self.env)?;
        let ztarget = zig_target(self.target, self.env)?;
        let out_dir = self.work.join("zig").join(self.target).join("check");
        let cache_dir = self.work.join("zig/cache");
        fs::create_dir_all(&out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;
        fs::create_dir_all(&cache_dir).map_err(|e| format!("{}: {e}", cache_dir.display()))?;
        let gen = self.prepare_zig_gen(&out_dir, crate::Language::Zig.entry_symbol())?;
        let cfg = code_config::load(self.app, "zig", self.target)?;
        let deps = resolve_zig_libraries(&cfg, self.target)?;
        let source = source
            .canonicalize()
            .map_err(|e| format!("{}: {e}", source.display()))?;
        let mut cmd = self.configure_zig_cmd(
            &zig,
            "build-lib",
            &ztarget,
            "-ODebug",
            false,
            false,
            false,
            &gen,
            &source,
            &cfg,
            &deps,
            &cache_dir,
        );
        cmd.arg("-fno-emit-bin");
        run(cmd, "check app.zig")
    }

    /// Names the NDK's C library in the form `zig libc` prints, because Zig ships none for Android.
    fn android_libc(&self, ztarget: &str, out_dir: &Path) -> Result<PathBuf, String> {
        let (cc, _) = crate::c::c_compiler(self.target, self.env, out_dir)?;
        let cc = PathBuf::from(cc.get_program());
        let usr = cc
            .parent()
            .and_then(Path::parent)
            .map(|ndk| ndk.join("sysroot/usr"))
            .filter(|usr| usr.join("include").join(ztarget).is_dir())
            .ok_or_else(|| {
                format!(
                    "app.zig needs the Android NDK's C library, which is not beside {}",
                    cc.display()
                )
            })?;
        let path = out_dir.join("libc.txt");
        let text = format!(
            "include_dir={}\nsys_include_dir={}\ncrt_dir={}\n\
             msvc_lib_dir=\nkernel32_lib_dir=\ngcc_dir=\n",
            usr.join("include").display(),
            usr.join("include").join(ztarget).display(),
            usr.join("lib").join(ztarget).display(),
        );
        fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(path)
    }

    pub(crate) fn build_zig(
        &self,
        source: &Path,
        release: bool,
        symbol: &str,
    ) -> Result<Built, String> {
        let zig = find_zig(self.env)?;
        let ztarget = zig_target(self.target, self.env)?;
        let is_wasm = self.target.starts_with("wasm32");
        let profile = if release { "release" } else { "debug" };
        let out_dir = self.work.join("zig").join(self.target).join(profile);
        let cache_dir = self.work.join("zig/cache");
        fs::create_dir_all(&out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;
        fs::create_dir_all(&cache_dir).map_err(|e| format!("{}: {e}", cache_dir.display()))?;

        let gen = self.prepare_zig_gen(&out_dir, symbol)?;
        let bridge_objs = self.compile_zig_c_bridge(&zig, &out_dir, &gen, release, &cache_dir)?;
        let cfg = code_config::load(self.app, "zig", self.target)?;
        let deps = resolve_zig_libraries(&cfg, self.target)?;
        let source = source
            .canonicalize()
            .map_err(|e| format!("{}: {e}", source.display()))?;

        let library = out_dir.join(self.crate_type.artifact(self.target));
        let needs_repack = self.crate_type == CrateType::StaticLib;
        let raw_out = if needs_repack {
            out_dir.join(if self.target.contains("windows-msvc") {
                "exact_app_zig_only.lib"
            } else {
                "libexact_app_zig_only.a"
            })
        } else {
            library.clone()
        };

        let subcmd = if is_wasm { "build-exe" } else { "build-lib" };
        let opt_flag = match (is_wasm, release) {
            (true, true) => "-OReleaseSmall",
            (false, true) => "-OReleaseFast",
            (_, false) => "-ODebug",
        };
        let pic = !is_wasm && (self.target.contains("android") || self.target.contains("linux"));
        // Link libc on Linux static libraries as well as cdylibs so Zig's `std.Thread.spawn` uses
        // the host process's pthread runtime instead of raw `clone()` + Zig CRT0 TLS.
        let link_libc =
            !is_wasm && (self.crate_type == CrateType::Cdylib || self.target.contains("-linux-"));
        let mut cmd = self.configure_zig_cmd(
            &zig,
            subcmd,
            &ztarget,
            opt_flag,
            pic,
            is_wasm && release,
            link_libc,
            &gen,
            &source,
            &cfg,
            &deps,
            &cache_dir,
        );
        if self.target.contains("-linux-android") {
            cmd.arg("--libc")
                .arg(self.android_libc(&ztarget, &out_dir)?);
        }
        if is_wasm {
            cmd.args(["-fno-entry", "-rdynamic"]);
            for obj in &bridge_objs {
                cmd.arg(obj);
            }
            for arc in &deps.archives {
                cmd.arg(arc);
            }
        } else if self.crate_type == CrateType::Cdylib {
            cmd.arg("-dynamic");
            for obj in &bridge_objs {
                cmd.arg(obj);
            }
            for arc in &deps.archives {
                cmd.arg(arc);
            }
        }
        cmd.arg(format!(
            "-femit-bin={}",
            crate::c::msvc_path(&raw_out).display()
        ));
        run(cmd, "compile app.zig")?;

        if needs_repack {
            let _ = fs::remove_file(&library);
            if self.target.contains("windows-msvc") {
                let lib_tool = crate::c::find_msvc_tool(self.target, "lib.exe")?;
                let mut lib_out = std::ffi::OsString::from("/OUT:");
                lib_out.push(crate::c::msvc_path(&library));
                let mut ar = lib_tool.to_command();
                ar.arg("/nologo")
                    .arg(&lib_out)
                    .arg(crate::c::msvc_path(&raw_out));
                for obj in &bridge_objs {
                    ar.arg(crate::c::msvc_path(obj));
                }
                for arc in &deps.archives {
                    ar.arg(crate::c::msvc_path(arc));
                }
                run(ar, "archive app.zig")?;
            } else {
                // Zig 0.15.2 emits `.a` archives whose members have mode `0000` and are not always
                // 8-byte aligned for 64-bit Mach-O, so extract objects, restore `0644` permissions,
                // and repack with Apple `libtool -static` (or `ar rcs` elsewhere).
                let extract = out_dir.join("merge_objs");
                let _ = fs::remove_dir_all(&extract);
                fs::create_dir_all(&extract).map_err(|e| format!("{}: {e}", extract.display()))?;
                let mut to_extract = vec![raw_out.clone()];
                to_extract.extend(bridge_objs.iter().cloned());
                if !self.target.contains("-apple-") {
                    to_extract.extend(deps.archives.iter().cloned());
                }
                let lower = self.target.replace('-', "_");
                let ar_bin = env_value(self.env, &format!("AR_{lower}")).unwrap_or("ar");
                let mut members = Vec::new();
                for (i, arc) in to_extract.iter().enumerate() {
                    if arc.extension().and_then(|s| s.to_str()) == Some("o") {
                        members.push(arc.clone());
                    } else {
                        let sub = extract.join(format!("a{i}"));
                        fs::create_dir_all(&sub).map_err(|e| format!("{}: {e}", sub.display()))?;
                        let mut ex = Command::new(ar_bin);
                        ex.current_dir(&sub).arg("x").arg(arc);
                        run(ex, "extract Zig archive")?;
                        if let Ok(entries) = fs::read_dir(&sub) {
                            let mut ms: Vec<PathBuf> = entries
                                .flatten()
                                .map(|e| e.path())
                                .filter(|p| {
                                    p.is_file()
                                        && p.file_name().and_then(|s| s.to_str())
                                            != Some("__.SYMDEF")
                                        && p.file_name().and_then(|s| s.to_str())
                                            != Some("__.SYMDEF SORTED")
                                })
                                .collect();
                            ms.sort();
                            #[cfg(unix)]
                            for m in &ms {
                                use std::os::unix::fs::PermissionsExt;
                                let _ = fs::set_permissions(m, fs::Permissions::from_mode(0o644));
                            }
                            members.extend(ms);
                        }
                    }
                }
                if members.is_empty() {
                    return Err(format!(
                        "Zig archive {} contained no object files.",
                        raw_out.display()
                    ));
                }
                if self.target.contains("-apple-") {
                    let mut libtool = Command::new("xcrun");
                    libtool
                        .args(["libtool", "-static", "-o"])
                        .arg(&library)
                        .args(&members);
                    for arc in &deps.archives {
                        libtool.arg(arc);
                    }
                    run(libtool, "archive app.zig")?;
                } else {
                    let mut ar = Command::new(ar_bin);
                    ar.arg("rcs").arg(&library).args(&members);
                    run(ar, "archive app.zig")?;
                }
            }
        }

        let mut watched = BTreeSet::new();
        watched.insert(source);
        for w in &cfg.watch {
            watched.insert(w.clone());
        }
        for (_, mod_path) in &deps.named_modules {
            watched.insert(mod_path.clone());
        }
        // Watch sibling `.zig` files in `app` so `@import("helper.zig")` triggers rebuilds.
        if let Ok(entries) = fs::read_dir(self.app) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("zig") {
                    watched.insert(p.canonicalize().unwrap_or(p));
                }
            }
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
            link_flags: deps.host_link_flags,
            resource_bundles: Vec::new(),
            frameworks: Vec::new(),
        })
    }
}
