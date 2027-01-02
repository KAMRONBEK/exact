//! Native desktop Swift 6.4.4 compilation for `app.swift` on Linux and Windows using the
//! official swift.org toolchain, staging required Swift runtime libraries beside the app library
//! (LLP 1279 D6).

use crate::swift::Kit;
use crate::{
    c::{find_msvc_tool, find_unix_cc, msvc_path},
    cached, collect_ext, depends, env_value, fingerprint, is_system_path, run, swift,
    swift_cross::{
        collect_public_include_dirs, collect_swiftpm_modulemaps, extract_autolink_flags,
        find_file_recursive, repack_android_archive, CrossSwiftDeps,
    },
    swift_pkg, swift_sdk, write_changed, write_depfile, Built, CrateType, Package,
};
use std::{
    collections::{BTreeSet, VecDeque},
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn swift_arch_for_target(target: &str) -> Result<&'static str, String> {
    if target.starts_with("aarch64-") {
        Ok("aarch64")
    } else if target.starts_with("x86_64-") {
        Ok("x86_64")
    } else {
        Err(format!(
            "app.swift does not support desktop target `{target}`."
        ))
    }
}

fn apply_msvc_env(cmd: &mut Command, target: &str) {
    if !target.contains("windows-msvc") {
        return;
    }
    if let Ok(cl) = find_msvc_tool(target, "cl.exe") {
        for (k, v) in cl.get_envs() {
            cmd.env(k, v);
        }
    }
}

fn prepend_windows_runtime_path(
    cmd: &mut Command,
    toolchain: &swift_sdk::SwiftOrgToolchain,
    env: &[(&str, &str)],
) {
    let rt_bins = swift_sdk::find_windows_swift_runtime_bins(toolchain, env);
    if rt_bins.is_empty() {
        return;
    }
    let mut merged = OsString::new();
    for d in &rt_bins {
        merged.push(d);
        merged.push(";");
    }
    if let Some(cur) = std::env::var_os("PATH") {
        merged.push(cur);
    }
    cmd.env("PATH", merged);
}

fn swiftc_desktop_base(
    toolchain: &swift_sdk::SwiftOrgToolchain,
    target: &str,
    win_sdk: Option<&Path>,
    module_cache: &Path,
    c_include: &Path,
    release: bool,
) -> Command {
    let mut cmd = Command::new(&toolchain.swiftc);
    apply_msvc_env(&mut cmd, target);
    if win_sdk.is_some() {
        prepend_windows_runtime_path(&mut cmd, toolchain, &[]);
    }
    cmd.args([
        "-swift-version",
        "6",
        "-enable-upcoming-feature",
        "NonisolatedNonsendingByDefault",
    ]);
    if let Some(sdk) = win_sdk {
        cmd.arg("-sdk").arg(sdk);
    }
    cmd.arg("-module-cache-path")
        .arg(module_cache)
        .args(["-parse-as-library", "-I"])
        .arg(c_include);
    if release {
        cmd.args(["-O", "-whole-module-optimization", "-gline-tables-only"]);
    } else {
        cmd.args(["-Onone", "-gline-tables-only"]);
    }
    cmd
}

/// Builds declared SwiftPM packages (`Package.swift` or `code.swift.packages`) natively on Linux
/// or Windows using `swift build`.
#[allow(clippy::too_many_arguments)]
fn prepare_desktop_swift_deps(
    app: &Path,
    work: &Path,
    target: &str,
    toolchain: &swift_sdk::SwiftOrgToolchain,
    win_sdk: Option<&Path>,
    cfg: &swift_pkg::SwiftConfig,
    release: bool,
) -> Result<CrossSwiftDeps, String> {
    let host_label = if target.contains("windows") {
        "Windows"
    } else {
        "Linux"
    };
    if !cfg.frameworks.is_empty() {
        return Err(format!(
            "app.json: Apple frameworks ({}) in `code.swift.frameworks` are not available on {host_label}; move Apple-only frameworks under `code.swift.ios` or `code.swift.macos`.",
            cfg.frameworks.join(", ")
        ));
    }

    let mut out = CrossSwiftDeps {
        swiftc_flags: cfg.flags.clone(),
        archives: cfg.archives.clone(),
        link_flags: if target.contains("windows-msvc") {
            cfg.system_libs.iter().map(|l| format!("{l}.lib")).collect()
        } else {
            cfg.system_libs.iter().map(|l| format!("-l{l}")).collect()
        },
        watch_files: cfg.watch.clone(),
    };
    if cfg.packages.is_empty() {
        return Ok(out);
    }

    let has_remote = cfg
        .packages
        .iter()
        .any(|p| matches!(p, swift_pkg::SwiftPackageDep::Remote { .. }));
    let app_lock = app.join("Package.resolved");
    if has_remote && release && !app_lock.is_file() {
        return Err(
            "Release builds with remote Swift packages require Package.resolved beside app.swift; run `exact check` or `exact dev` first to generate it."
                .into(),
        );
    }

    let mode = if release { "release" } else { "debug" };
    let root = work
        .join("swift-pkgs")
        .join(target)
        .join(mode)
        .join("ExactSwiftDeps");
    let sources_dir = root.join("Sources/ExactSwiftDeps");
    fs::create_dir_all(&sources_dir).map_err(|e| format!("{}: {e}", sources_dir.display()))?;

    let mut pkg_decls = Vec::new();
    let mut prod_decls = Vec::new();
    let mut local_inputs_set: BTreeSet<PathBuf> = BTreeSet::new();
    let mut visited_pkgs: BTreeSet<PathBuf> = BTreeSet::new();
    let mut local_pkg_dirs: Vec<PathBuf> = Vec::new();

    for dep in &cfg.packages {
        match dep {
            swift_pkg::SwiftPackageDep::Local { path, products } => {
                let (identity, inferred, dump) =
                    swift_pkg::local_package_identity_and_products_with(path, &toolchain.swift)?;
                let use_products = if products.is_empty() {
                    inferred
                } else {
                    products.clone()
                };
                if use_products.is_empty() {
                    return Err(format!(
                        "Local Swift package {} exports no library product.",
                        path.display()
                    ));
                }
                let clean_path = msvc_path(path);
                let path_str = clean_path
                    .to_str()
                    .ok_or("Swift package path must be valid UTF-8")?;
                pkg_decls.push(format!(".package(path: {path_str:?})"));
                for prod in use_products {
                    prod_decls.push(format!(".product(name: {prod:?}, package: {identity:?})"));
                }
                swift_pkg::collect_local_package_inputs_with(
                    path,
                    &dump,
                    &toolchain.swift,
                    &mut visited_pkgs,
                    &mut local_pkg_dirs,
                    &mut local_inputs_set,
                )?;
            }
            swift_pkg::SwiftPackageDep::Remote {
                url,
                requirement,
                products,
            } => {
                let identity = swift_pkg::remote_package_identity(url);
                pkg_decls.push(format!(
                    ".package(url: {url:?}, {})",
                    requirement.to_swift_decl()
                ));
                for prod in products {
                    prod_decls.push(format!(".product(name: {prod:?}, package: {identity:?})"));
                }
            }
        }
    }
    let local_inputs: Vec<PathBuf> = local_inputs_set.into_iter().collect();
    out.watch_files.extend(local_inputs.iter().cloned());

    let manifest = format!(
        "// swift-tools-version: 6.0\n\
         import PackageDescription\n\
         let package = Package(\n\
         \x20 name: \"ExactSwiftDeps\",\n\
         \x20 products: [.library(name: \"ExactSwiftDeps\", type: .static, targets: [\"ExactSwiftDeps\"])],\n\
         \x20 dependencies: [{}],\n\
         \x20 targets: [.target(name: \"ExactSwiftDeps\", dependencies: [{}])]\n\
         )\n",
        pkg_decls.join(", "),
        prod_decls.join(", ")
    );
    write_changed(&root.join("Package.swift"), &manifest)?;
    write_changed(
        &sources_dir.join("Anchor.swift"),
        "enum ExactSwiftDepsAnchor {}\n",
    )?;

    let root_lock = root.join("Package.resolved");
    if app_lock.is_file() {
        let lock_bytes =
            fs::read_to_string(&app_lock).map_err(|e| format!("{}: {e}", app_lock.display()))?;
        write_changed(&root_lock, &lock_bytes)?;
        out.watch_files.push(app_lock.clone());
    }
    let lock_text = fs::read_to_string(&root_lock).unwrap_or_default();
    let scratch = root.join(".build");
    let products_path_file = root.join("products-dir.txt");
    let archive_name = if target.contains("windows-msvc") {
        "ExactSwiftDeps.lib"
    } else {
        "libExactSwiftDeps.a"
    };
    let stamp = fingerprint(
        &["swift-desktop-pkgs-v1", target, mode, &manifest, &lock_text],
        &[&toolchain.swift],
        &local_inputs,
    )?;

    let cached_ok = fs::read_to_string(&products_path_file)
        .ok()
        .map(|s| PathBuf::from(s.trim()).join(archive_name).is_file())
        .unwrap_or(false);

    cached(&root.join("stamp"), &stamp, cached_ok, || {
        let mut cmd = Command::new(&toolchain.swift);
        apply_msvc_env(&mut cmd, target);
        if let Some(sdk) = win_sdk {
            cmd.env("SDKROOT", sdk);
            let rt_bins = swift_sdk::find_windows_swift_runtime_bins(toolchain, &[]);
            if !rt_bins.is_empty() {
                let mut merged = OsString::new();
                for d in &rt_bins {
                    merged.push(d);
                    merged.push(";");
                }
                if let Some(cur) = std::env::var_os("PATH") {
                    merged.push(cur);
                }
                cmd.env("PATH", merged);
            }
        }
        cmd.args(["build", "--package-path"])
            .arg(msvc_path(&root))
            .arg("--scratch-path")
            .arg(msvc_path(&scratch))
            .args(["-c", mode, "--product", "ExactSwiftDeps"]);
        if has_remote && release {
            cmd.arg("--disable-automatic-resolution");
        }
        run(cmd, &format!("build Swift packages for {host_label}"))?;

        let archive = find_file_recursive(&scratch, archive_name).ok_or_else(|| {
            format!(
                "Swift package build for {host_label} did not produce {archive_name} under {}",
                scratch.display()
            )
        })?;
        let products_dir = archive.parent().unwrap_or(&scratch);
        write_changed(&products_path_file, &products_dir.display().to_string())?;
        if has_remote && !release && root_lock.is_file() {
            if let Ok(resolved_text) = fs::read_to_string(&root_lock) {
                write_changed(&app_lock, &resolved_text)?;
            }
        }
        Ok(())
    })?;

    let products_dir = PathBuf::from(
        fs::read_to_string(&products_path_file)
            .map_err(|e| format!("{}: {e}", products_path_file.display()))?
            .trim(),
    );
    out.archives.push(products_dir.join(archive_name));
    out.swiftc_flags.push("-I".to_owned());
    out.swiftc_flags.push(products_dir.display().to_string());
    let modules_dir = products_dir.join("Modules");
    if modules_dir.is_dir() {
        out.swiftc_flags.push("-I".to_owned());
        out.swiftc_flags.push(modules_dir.display().to_string());
    }
    for dir in &local_pkg_dirs {
        collect_public_include_dirs(dir, &mut out.swiftc_flags);
    }
    collect_swiftpm_modulemaps(&scratch, &mut out.swiftc_flags);
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn ensure_exact_app_desktop(
    kit: Kit<'_>,
    sdk_out: &Path,
    target: &str,
    toolchain: &swift_sdk::SwiftOrgToolchain,
    win_sdk: Option<&Path>,
    module_cache: &Path,
    c_include: &Path,
    abi_header: &Path,
    sdk_sources: &[PathBuf],
    release: bool,
) -> Result<PathBuf, String> {
    let is_win = target.contains("windows-msvc");
    let name = kit.name("ExactApp");
    let module_path = sdk_out.join(format!("{name}.swiftmodule"));
    let archive_path = sdk_out.join(if is_win {
        "ExactApp.obj"
    } else {
        "libExactApp.a"
    });
    let mut inputs = vec![
        abi_header.to_path_buf(),
        c_include.join("module.modulemap"),
        c_include.join("shim.h"),
    ];
    inputs.extend_from_slice(sdk_sources);
    let mode = if release { "release" } else { "debug" };
    let stamp = fingerprint(
        &[&name, "swift-desktop-sdk-v2", target, mode],
        &[&toolchain.swiftc],
        &inputs,
    )?;
    cached(
        &sdk_out.join("stamp"),
        &stamp,
        module_path.is_file() && archive_path.is_file(),
        || {
            let mut cmd =
                swiftc_desktop_base(toolchain, target, win_sdk, module_cache, c_include, release);
            kit.apply(&mut cmd);
            cmd.arg("-warnings-as-errors");
            if is_win {
                // On Windows, `swiftc -emit-library -static` double-quotes `/OUT:` on paths with
                // spaces; emitting one WMO `.obj` with `-static` avoids `lib.exe` quoting and
                // marks module symbols static (no `dllimport` `__imp_` thunks).
                cmd.args(["-emit-object", "-whole-module-optimization", "-static"]);
            } else {
                cmd.args(["-emit-library", "-static"]);
            }
            cmd.args(["-emit-module", "-module-name", &name, "-emit-module-path"])
                .arg(&module_path)
                .arg("-o")
                .arg(&archive_path)
                .args(sdk_sources);
            run(cmd, "compile ExactApp for desktop")
        },
    )?;
    Ok(archive_path)
}

#[allow(clippy::too_many_arguments)]
fn ensure_generated_module_desktop(
    kit: Kit<'_>,
    mod_out: &Path,
    mod_name: &str,
    src_text: &str,
    sdk_out: &Path,
    target: &str,
    toolchain: &swift_sdk::SwiftOrgToolchain,
    win_sdk: Option<&Path>,
    module_cache: &Path,
    c_include: &Path,
    release: bool,
) -> Result<PathBuf, String> {
    let is_win = target.contains("windows-msvc");
    fs::create_dir_all(mod_out).map_err(|e| format!("{}: {e}", mod_out.display()))?;
    let src_path = mod_out.join(format!("{mod_name}.swift"));
    let name = kit.name(mod_name);
    let module_path = mod_out.join(format!("{name}.swiftmodule"));
    let archive_path = mod_out.join(if is_win {
        format!("{mod_name}.obj")
    } else {
        format!("lib{mod_name}.a")
    });
    write_changed(&src_path, src_text)?;

    let sdk_stamp = fs::read_to_string(sdk_out.join("stamp")).unwrap_or_default();
    let mode = if release { "release" } else { "debug" };
    let stamp = fingerprint(
        &[
            &name,
            "swift-desktop-mod-v2",
            mod_name,
            target,
            mode,
            &sdk_stamp,
            src_text,
        ],
        &[],
        &[],
    )?;
    cached(
        &mod_out.join("stamp"),
        &stamp,
        module_path.is_file() && archive_path.is_file(),
        || {
            let mut cmd =
                swiftc_desktop_base(toolchain, target, win_sdk, module_cache, c_include, release);
            kit.apply(&mut cmd);
            if is_win {
                cmd.args(["-emit-object", "-whole-module-optimization", "-static"]);
            } else {
                cmd.args(["-emit-library", "-static"]);
            }
            cmd.args(["-emit-module", "-module-name", &name, "-I"])
                .arg(sdk_out)
                .arg("-emit-module-path")
                .arg(&module_path)
                .arg("-o")
                .arg(&archive_path)
                .arg(&src_path);
            run(cmd, &format!("compile {mod_name} for desktop"))
        },
    )?;
    Ok(archive_path)
}

/// Copies only the Swift runtime shared libraries referenced by `out_lib` (transitively via
/// `DT_NEEDED` on Linux, or via `dumpbin /dependents` on Windows) from the Swift 6.4.4 toolchain
/// right beside `out_lib` so standalone desktop apps run without a system Swift installation.
pub(crate) fn stage_swift_desktop_runtime(
    target: &str,
    out_lib: &Path,
    env: &[(&str, &str)],
) -> Result<Vec<PathBuf>, String> {
    let windows = target.contains("windows");
    let toolchain = swift_sdk::find_swift_org_toolchain(env, false)?;
    let dirs = if windows {
        swift_sdk::find_windows_swift_runtime_bins(&toolchain, env)
    } else if target.contains("linux") {
        vec![toolchain.root.join("usr/lib/swift/linux")]
    } else {
        return Ok(Vec::new());
    };
    let dependencies = |path: &Path| -> Result<Vec<String>, String> {
        let mut cmd = if windows {
            let mut cmd = find_msvc_tool(target, "dumpbin.exe")?.to_command();
            cmd.args(["/NOLOGO", "/DEPENDENTS"]).arg(msvc_path(path));
            cmd
        } else {
            let mut cmd = Command::new("readelf");
            cmd.env("LC_ALL", "C").arg("-d").arg(path);
            cmd
        };
        let tool = cmd.get_program().to_string_lossy().into_owned();
        let failure = |why: &str| {
            format!(
                "Cannot inspect Swift dependencies of {} with {tool}: {why}",
                path.display()
            )
        };
        let out = cmd.output().map_err(|e| failure(&e.to_string()))?;
        if !out.status.success() {
            return Err(failure(&out.status.to_string()));
        }
        Ok(String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|line| {
                if windows {
                    let name = line.trim();
                    name.to_ascii_lowercase().ends_with(".dll").then_some(name)
                } else {
                    let (_, dep) = line.split_once("(NEEDED)")?;
                    Some(dep.split_once('[')?.1.split_once(']')?.0)
                }
            })
            .filter(|name| !name.contains(['/', '\\', ':']))
            .map(str::to_owned)
            .collect())
    };
    let core = if windows {
        "swiftCore.dll"
    } else {
        "libswiftCore.so"
    };
    let mut queue = VecDeque::from(dependencies(out_lib)?);
    let mut seen = BTreeSet::new();
    let mut staged = Vec::new();
    while let Some(name) = queue.pop_front() {
        let key = if windows {
            name.to_ascii_lowercase()
        } else {
            name.clone()
        };
        if !seen.insert(key.clone()) {
            continue;
        }
        let Some(src) = dirs.iter().map(|d| d.join(&name)).find(|p| p.is_file()) else {
            continue;
        };
        let dst = out_lib.with_file_name(&name);
        if !same_contents(&src, &dst).unwrap_or(false) {
            fs::copy(&src, &dst)
                .map_err(|e| format!("copy {} -> {}: {e}", src.display(), dst.display()))?;
        }
        staged.push(dst);
        // Foundation can load the locale implementation by name, outside the import table.
        match key.as_str() {
            "foundationinternationalization.dll" | "foundation.dll" => queue.extend([
                "FoundationInternationalization.dll".to_owned(),
                "_FoundationICU.dll".to_owned(),
            ]),
            "libFoundationInternationalization.so" | "libFoundation.so" => queue.extend([
                "libFoundationInternationalization.so".to_owned(),
                "lib_FoundationICU.so".to_owned(),
            ]),
            _ => {}
        }
        queue.extend(dependencies(&src)?);
    }
    if !staged.iter().any(|path| {
        path.file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case(std::ffi::OsStr::new(core)))
    }) {
        return Err(format!(
            "Cannot stage {core} for {}. Check the Swift runtime in {}.",
            out_lib.display(),
            toolchain.root.display()
        ));
    }
    Ok(staged)
}

fn same_contents(src: &Path, dst: &Path) -> std::io::Result<bool> {
    use std::io::Read;
    let mut right = fs::File::open(dst)?;
    let mut left = fs::File::open(src)?;
    if left.metadata()?.len() != right.metadata()?.len() {
        return Ok(false);
    }
    let mut a = [0; 16 * 1024];
    let mut b = [0; 16 * 1024];
    loop {
        let n = left.read(&mut a)?;
        if n == 0 {
            return Ok(true);
        }
        right.read_exact(&mut b[..n])?;
        if a[..n] != b[..n] {
            return Ok(false);
        }
    }
}

impl Package<'_> {
    pub(crate) fn check_swift_desktop(&self, source: &Path, release: bool) -> Result<(), String> {
        let plans = self.plans.ok_or_else(|| {
            "app.swift requires compiled Contract plans for ExactTypes.".to_owned()
        })?;
        let toolchain = swift_sdk::find_swift_org_toolchain(self.env, false)?;
        let win_sdk = if self.target.contains("windows") {
            Some(swift_sdk::find_windows_swift_sdk(&toolchain, self.env)?)
        } else {
            None
        };

        let module_cache = self.work.join("swift-module-cache");
        let sdk_out = self.work.join("swift-sdk").join(self.target).join("debug");
        let out_dir = self.work.join("swift").join(self.target).join("check");
        for dir in [&module_cache, &sdk_out, &out_dir] {
            fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }

        let cfg = swift_pkg::load_swift_config(self.app, self.target)?;
        let deps = prepare_desktop_swift_deps(
            self.app,
            self.work,
            self.target,
            &toolchain,
            win_sdk.as_deref(),
            &cfg,
            release,
        )?;

        let swift_root = msvc_path(&self.root.join("app-library/swift"));
        let c_include = swift_root.join("Sources/CExactLibrary");
        let sdk_sources = collect_ext(&swift_root.join("Sources/ExactApp"), "swift")?;
        let abi_header = self.root.join("app-library/abi/include/exact_library.h");
        let _ = ensure_exact_app_desktop(
            Kit::default(),
            &sdk_out,
            self.target,
            &toolchain,
            win_sdk.as_deref(),
            &module_cache,
            &c_include,
            &abi_header,
            &sdk_sources,
            false,
        )?;

        let (types_src, entry_src, packages_src) =
            swift::render_swift_generated_for(self.app, plans, self.target)?;
        let types_out = out_dir.join("types");
        let _ = ensure_generated_module_desktop(
            Kit::default(),
            &types_out,
            "ExactTypes",
            &types_src,
            &sdk_out,
            self.target,
            &toolchain,
            win_sdk.as_deref(),
            &module_cache,
            &c_include,
            false,
        )?;
        let packages_out = out_dir.join("packages");
        let has_packages = if let Some(pkg_src) = &packages_src {
            let _ = ensure_generated_module_desktop(
                Kit::default(),
                &packages_out,
                "ExactPackages",
                pkg_src,
                &sdk_out,
                self.target,
                &toolchain,
                win_sdk.as_deref(),
                &module_cache,
                &c_include,
                false,
            )?;
            true
        } else {
            false
        };

        let all_sources = swift::collect_swift_sources(self.app, source, &cfg)?;
        let entry_swift = out_dir.join("ExactEntry.swift");
        write_changed(&entry_swift, &entry_src)?;

        let mut cmd = swiftc_desktop_base(
            &toolchain,
            self.target,
            win_sdk.as_deref(),
            &module_cache,
            &c_include,
            false,
        );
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

    pub(crate) fn build_swift_desktop(
        &self,
        release: bool,
        source: &Path,
        symbol: &str,
    ) -> Result<Built, String> {
        let plans = self.plans.ok_or_else(|| {
            "app.swift requires compiled Contract plans for ExactTypes.".to_owned()
        })?;
        let toolchain = swift_sdk::find_swift_org_toolchain(self.env, false)?;
        let arch = swift_arch_for_target(self.target)?;
        let is_win = self.target.contains("windows");
        let win_sdk = if is_win {
            Some(swift_sdk::find_windows_swift_sdk(&toolchain, self.env)?)
        } else {
            None
        };

        let mode = if release { "release" } else { "debug" };
        let module_cache = self.work.join("swift-module-cache");
        let sdk_out = self.work.join("swift-sdk").join(self.target).join(mode);
        let out_dir = self.work.join("swift").join(self.target).join(mode);
        for dir in [&module_cache, &sdk_out, &out_dir] {
            fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }

        let cfg = swift_pkg::load_swift_config(self.app, self.target)?;
        let deps = prepare_desktop_swift_deps(
            self.app,
            self.work,
            self.target,
            &toolchain,
            win_sdk.as_deref(),
            &cfg,
            release,
        )?;

        let swift_root = msvc_path(&self.root.join("app-library/swift"));
        let c_include = swift_root.join("Sources/CExactLibrary");
        let sdk_sources = collect_ext(&swift_root.join("Sources/ExactApp"), "swift")?;
        let abi_header = self.root.join("app-library/abi/include/exact_library.h");
        let kit = Kit::new(symbol);
        let sdk_lib = ensure_exact_app_desktop(
            kit,
            &sdk_out,
            self.target,
            &toolchain,
            win_sdk.as_deref(),
            &module_cache,
            &c_include,
            &abi_header,
            &sdk_sources,
            release,
        )?;

        let (types_src, entry_src, packages_src) =
            swift::render_swift_generated_for(self.app, plans, self.target)?;
        let types_out = out_dir.join("types");
        let types_lib = ensure_generated_module_desktop(
            kit,
            &types_out,
            "ExactTypes",
            &types_src,
            &sdk_out,
            self.target,
            &toolchain,
            win_sdk.as_deref(),
            &module_cache,
            &c_include,
            release,
        )?;
        let packages_out = out_dir.join("packages");
        let packages_lib = if let Some(pkg_src) = &packages_src {
            Some(ensure_generated_module_desktop(
                kit,
                &packages_out,
                "ExactPackages",
                pkg_src,
                &sdk_out,
                self.target,
                &toolchain,
                win_sdk.as_deref(),
                &module_cache,
                &c_include,
                release,
            )?)
        } else {
            None
        };

        let all_sources = swift::collect_swift_sources(self.app, source, &cfg)?;
        let imports_foundation = is_win
            && all_sources.iter().any(|s| {
                fs::read_to_string(s).is_ok_and(|t| {
                    t.lines().any(|l| {
                        let l = l.trim();
                        l == "import Foundation"
                            || l.starts_with("import Foundation ")
                            || l == "import FoundationInternationalization"
                    })
                })
            });
        let entry_swift = out_dir.join("ExactEntry.swift");
        write_changed(&entry_swift, &kit.entry(&entry_src, self.crate_type))?;
        let foundation_anchor = out_dir.join("ExactFoundationICU.swift");
        if imports_foundation {
            // `FoundationEssentials` discovers `FoundationInternationalization` (`_LocaleICU`,
            // `_CalendarICU`) via runtime type metadata lookup; referencing one
            // `FoundationInternationalization` symbol forces MSVC `link.exe` to emit a PE import
            // for `FoundationInternationalization.dll` (and transitively `_FoundationICU.dll`).
            write_changed(
                &foundation_anchor,
                "import Foundation\n\
                 @_cdecl(\"_exact_keep_foundation_icu\")\n\
                 public func _exactKeepFoundationICU() -> Int32 {\n\
                   _ = Date.FormatStyle.dateTime\n\
                   return 0\n\
                 }\n",
            )?;
        }

        let app_obj = out_dir.join(if is_win {
            "app_swift.obj"
        } else {
            "app_swift.o"
        });
        let mut cmd = swiftc_desktop_base(
            &toolchain,
            self.target,
            win_sdk.as_deref(),
            &module_cache,
            &c_include,
            release,
        );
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
        if imports_foundation {
            cmd.arg(&foundation_anchor);
        }
        run(cmd, "compile app.swift")?;

        let library = out_dir.join(self.crate_type.artifact(self.target));
        let mut link_flags: Vec<String> = Vec::new();

        if is_win {
            let sdk_root = win_sdk.as_ref().expect("windows sdk");
            let win_lib_dir = sdk_root.join("usr/lib/swift/windows").join(arch);
            let swiftrt = win_lib_dir.join("swiftrt.obj");
            if swiftrt.is_file() {
                link_flags.push(msvc_path(&swiftrt).to_string_lossy().into_owned());
            }
            link_flags.push(format!(
                "/LIBPATH:{}",
                msvc_path(&win_lib_dir).to_string_lossy()
            ));
            for core in [
                "swiftCore.lib",
                "swift_Concurrency.lib",
                "swiftWinSDK.lib",
                "swiftCRT.lib",
                "swiftSwiftOnoneSupport.lib",
            ] {
                if (release && core == "swiftSwiftOnoneSupport.lib")
                    || !win_lib_dir.join(core).is_file()
                {
                    continue;
                }
                link_flags.push(core.to_owned());
            }
            if imports_foundation {
                link_flags.push("/INCLUDE:_exact_keep_foundation_icu".to_owned());
                for flib in [
                    "Foundation.lib",
                    "FoundationEssentials.lib",
                    "FoundationInternationalization.lib",
                ] {
                    if win_lib_dir.join(flib).is_file() {
                        link_flags.push(flib.to_owned());
                    }
                }
                eprintln!(
                    "note: app.swift links Foundation (with ICU) on Windows ({arch}), staging Foundation + ICU DLLs beside the app."
                );
            }
            link_flags.extend(deps.link_flags);

            if self.crate_type == CrateType::Cdylib {
                let link_tool = find_msvc_tool(self.target, "link.exe")?;
                let out_msvc = msvc_path(&library);
                let implib_msvc = msvc_path(&out_dir.join("exact_app_swift.imp.lib"));
                let pdb_msvc = msvc_path(&out_dir.join("exact_app_swift.pdb"));
                let mut out_arg = OsString::from("/OUT:");
                out_arg.push(&out_msvc);
                let mut implib_arg = OsString::from("/IMPLIB:");
                implib_arg.push(&implib_msvc);
                let mut pdb_arg = OsString::from("/PDB:");
                pdb_arg.push(&pdb_msvc);

                let mut link = link_tool.to_command();
                link.args(["/nologo", "/DLL", "/EXPORT:exact_library_swift"])
                    .args(release.then_some("/OPT:REF"))
                    .args(release.then_some("/OPT:ICF"))
                    .arg(&out_arg)
                    .arg(&implib_arg)
                    .arg(&pdb_arg)
                    .arg(msvc_path(&app_obj))
                    .arg(msvc_path(&types_lib))
                    .args(packages_lib.iter().map(|p| msvc_path(p)))
                    .arg(msvc_path(&sdk_lib))
                    .args(deps.archives.iter().map(|p| msvc_path(p)))
                    .args(&link_flags)
                    .args(["kernel32.lib", "ws2_32.lib", "advapi32.lib", "bcrypt.lib"]);
                run(link, "link app.swift for Windows")?;
                stage_swift_desktop_runtime(self.target, &library, self.env)?;
            } else {
                let lib_tool = find_msvc_tool(self.target, "lib.exe")?;
                let out_msvc = msvc_path(&library);
                let mut out_arg = OsString::from("/OUT:");
                out_arg.push(&out_msvc);
                let mut lib_cmd = lib_tool.to_command();
                lib_cmd
                    .arg("/nologo")
                    .arg(&out_arg)
                    .arg(msvc_path(&app_obj))
                    .arg(msvc_path(&types_lib))
                    .args(packages_lib.iter().map(|p| msvc_path(p)))
                    .arg(msvc_path(&sdk_lib))
                    .args(deps.archives.iter().map(|p| msvc_path(p)));
                run(lib_cmd, "archive app.swift for Windows")?;
            }
        } else {
            let swift_lib = toolchain.root.join("usr/lib/swift/linux");
            let swiftrt = swift_lib.join(arch).join("swiftrt.o");
            if !swiftrt.is_file() {
                return Err(format!(
                    "Swift Linux toolchain is missing {}; reinstall Swift {} from https://www.swift.org/download/.",
                    swiftrt.display(),
                    swift_sdk::REQUIRED_SWIFT_VERSION
                ));
            }
            let lower = self.target.replace('-', "_");
            let ar_bin = env_value(self.env, &format!("AR_{lower}")).unwrap_or("ar");

            let mut archives = vec![types_lib, sdk_lib];
            if let Some(pl) = packages_lib {
                archives.push(pl);
            }
            archives.extend(deps.archives.iter().cloned());

            let static_arc = if self.crate_type == CrateType::Cdylib {
                out_dir.join("libexact_app_swift_static.a")
            } else {
                library.clone()
            };
            let repacked_objs =
                repack_android_archive(ar_bin, &out_dir, &[app_obj], &archives, &static_arc)?;
            let autolink_flags =
                extract_autolink_flags(&toolchain, &repacked_objs, &out_dir.join("app.autolink"))?;

            link_flags.push(swiftrt.display().to_string());
            link_flags.push("-L".to_owned());
            link_flags.push(swift_lib.display().to_string());
            link_flags.push("-Wl,-rpath,$ORIGIN".to_owned());
            link_flags.push("-Wl,--start-group".to_owned());
            let mut seen = BTreeSet::new();
            let mut force_needed = Vec::new();
            for flag in &autolink_flags {
                if matches!(flag.as_str(), "-lm" | "-ldl" | "-lpthread") {
                    continue;
                }
                if matches!(
                    flag.as_str(),
                    "-lFoundation" | "-lFoundationInternationalization" | "-l_FoundationICU"
                ) {
                    if !force_needed.contains(flag) {
                        force_needed.push(flag.clone());
                    }
                    continue;
                }
                if seen.insert(flag.clone()) {
                    link_flags.push(flag.clone());
                }
            }
            for core in [
                "-lswiftCore",
                "-lswift_Concurrency",
                "-lswiftGlibc",
                "-ldispatch",
                "-lBlocksRuntime",
            ] {
                let lib_file = swift_lib.join(format!("lib{}.so", core.trim_start_matches("-l")));
                if lib_file.is_file() && seen.insert(core.to_owned()) {
                    link_flags.push(core.to_owned());
                }
            }
            link_flags.push("-Wl,--end-group".to_owned());
            if !force_needed.is_empty() {
                // FoundationEssentials discovers FoundationInternationalization + ICU hooks at
                // runtime; prevent GNU ld's default --as-needed from dropping them when `import
                // Foundation` was requested.
                link_flags.push("-Wl,--no-as-needed".to_owned());
                for f in &force_needed {
                    link_flags.push(f.clone());
                }
                if force_needed.iter().any(|f| f == "-lFoundation") {
                    for extra in ["-lFoundationInternationalization", "-l_FoundationICU"] {
                        if !force_needed.iter().any(|f| f == extra)
                            && swift_lib
                                .join(format!("lib{}.so", extra.trim_start_matches("-l")))
                                .is_file()
                        {
                            link_flags.push(extra.to_owned());
                        }
                    }
                }
                link_flags.push("-Wl,--as-needed".to_owned());
            }
            link_flags.extend(deps.link_flags);

            let uses_foundation = autolink_flags.iter().any(|f| {
                matches!(
                    f.as_str(),
                    "-lFoundation"
                        | "-lFoundationEssentials"
                        | "-l_FoundationICU"
                        | "-lFoundationInternationalization"
                )
            });
            if uses_foundation {
                let has_icu = autolink_flags.iter().any(|f| {
                    f == "-l_FoundationICU"
                        || f == "-lFoundation"
                        || f == "-lFoundationInternationalization"
                });
                if has_icu {
                    eprintln!(
                        "note: app.swift links Foundation (with ICU) on Linux ({arch}), staging Foundation + ICU shared libraries beside the app."
                    );
                } else {
                    eprintln!(
                        "note: app.swift links FoundationEssentials on Linux ({arch}) without ICU."
                    );
                }
            }

            if self.crate_type == CrateType::Cdylib {
                let map = out_dir.join("swift_exports.map");
                write_changed(&map, "{\n  global: exact_library_swift;\n  local: *;\n};\n")?;
                let cc = find_unix_cc(self.target, self.env);
                let mut link = Command::new(&cc);
                link.args([
                    "-shared",
                    "-fPIC",
                    if release { "-O2" } else { "-O0" },
                    "-Wl,--gc-sections",
                    &format!("-Wl,--version-script={}", map.display()),
                    "-Wl,--as-needed",
                ])
                .args(release.then_some("-Wl,--strip-all"))
                .arg("-Wl,--whole-archive")
                .arg(&static_arc)
                .arg("-Wl,--no-whole-archive")
                .args(&link_flags)
                .args(["-lm", "-ldl", "-lpthread", "-o"])
                .arg(&library);
                run(link, "link app.swift for Linux")?;
                stage_swift_desktop_runtime(self.target, &library, self.env)?;
            }
        }

        let work_canon = self
            .work
            .canonicalize()
            .unwrap_or_else(|_| self.work.into());
        let tc_canon = toolchain
            .root
            .canonicalize()
            .unwrap_or_else(|_| toolchain.root.clone());
        let sdk_root = win_sdk.map(|path| path.canonicalize().unwrap_or(path));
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
                if !canon.starts_with(&tc_canon)
                    && !sdk_root.as_ref().is_some_and(|sdk| canon.starts_with(sdk))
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
            link_flags,
            resource_bundles: Vec::new(),
            frameworks: Vec::new(),
        })
    }
}

#[cfg(all(test, any(target_os = "linux", windows)))]
#[test]
fn swift_runtime_requires_a_readable_import_table() {
    if swift_sdk::find_swift_org_toolchain(&[], false).is_err() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join(if cfg!(windows) {
        "app.dll"
    } else {
        "libapp.so"
    });
    fs::write(&file, b"truncated").unwrap();
    let error = stage_swift_desktop_runtime(&crate::host_target(), &file, &[]).unwrap_err();
    assert!(
        error.contains(file.file_name().unwrap().to_str().unwrap()),
        "{error}"
    );
}
