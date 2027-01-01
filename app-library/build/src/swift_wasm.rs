//! WebAssembly (`wasm32-unknown-wasip1`) Swift 6.4.4 compilation and checking for `app.swift`
//! using the official swift.org toolchain and WebAssembly SDK (LLP 1279 D6).

use crate::{
    cached, collect_ext, depends, direct_swift, fingerprint, run, swift, swift_cross, swift_pkg,
    swift_sdk, write_changed, write_depfile, Built, Package,
};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const WASM_TRIPLE: &str = "wasm32-unknown-wasip1";
const WASM_SDK_ID: &str = "swift-6.4.4-RELEASE_wasm";

const WASM_ABI_EXPORTS: &[&str] = &[
    "exact_library",
    "exact_reserve",
    "exact_alloc",
    "exact_free",
    "exact_drop_view",
    "exact_open",
    "exact_turn",
    "exact_release",
    "exact_close",
];

fn swiftc_wasm_base(
    toolchain: &swift_sdk::SwiftOrgToolchain,
    sdk: &swift_sdk::SwiftWasmSdk,
    module_cache: &Path,
    c_include: &Path,
    release: bool,
) -> Command {
    let mut cmd = Command::new(&toolchain.swiftc);
    cmd.args([
        "-swift-version",
        "6",
        "-enable-upcoming-feature",
        "NonisolatedNonsendingByDefault",
        "-target",
        WASM_TRIPLE,
        "-sdk",
    ])
    .arg(&sdk.wasi_sdk)
    .arg("-resource-dir")
    .arg(&sdk.swift_static_resources)
    .arg("-module-cache-path")
    .arg(module_cache)
    .args(["-parse-as-library", "-I"])
    .arg(c_include);
    if release {
        cmd.args(["-O", "-whole-module-optimization"]);
    } else {
        cmd.args(["-Onone", "-gline-tables-only"]);
    }
    cmd
}

#[allow(clippy::too_many_arguments)]
fn ensure_exact_app_wasm(
    sdk_out: &Path,
    toolchain: &swift_sdk::SwiftOrgToolchain,
    sdk: &swift_sdk::SwiftWasmSdk,
    module_cache: &Path,
    c_include: &Path,
    abi_header: &Path,
    sdk_sources: &[PathBuf],
    release: bool,
) -> Result<PathBuf, String> {
    let module_path = sdk_out.join("ExactApp.swiftmodule");
    let archive_path = sdk_out.join("libExactApp.a");
    let mut inputs = vec![
        abi_header.to_path_buf(),
        c_include.join("module.modulemap"),
        c_include.join("shim.h"),
    ];
    inputs.extend_from_slice(sdk_sources);
    let mode = if release { "release" } else { "debug" };
    let res_str = sdk.swift_static_resources.to_string_lossy();
    let stamp = fingerprint(
        &["swift-wasm-sdk-v1", WASM_TRIPLE, &res_str, mode],
        &[&toolchain.swiftc],
        &inputs,
    )?;
    cached(
        &sdk_out.join("stamp"),
        &stamp,
        module_path.is_file() && archive_path.is_file(),
        || {
            let mut cmd = swiftc_wasm_base(toolchain, sdk, module_cache, c_include, release);
            cmd.args([
                "-warnings-as-errors",
                "-emit-library",
                "-static",
                "-emit-module",
                "-module-name",
                "ExactApp",
                "-emit-module-path",
            ])
            .arg(&module_path)
            .arg("-o")
            .arg(&archive_path)
            .args(sdk_sources);
            run(cmd, "compile ExactApp for WebAssembly")
        },
    )?;
    Ok(archive_path)
}

#[allow(clippy::too_many_arguments)]
fn ensure_generated_module_wasm(
    mod_out: &Path,
    mod_name: &str,
    src_text: &str,
    sdk_out: &Path,
    toolchain: &swift_sdk::SwiftOrgToolchain,
    sdk: &swift_sdk::SwiftWasmSdk,
    module_cache: &Path,
    c_include: &Path,
    release: bool,
) -> Result<PathBuf, String> {
    fs::create_dir_all(mod_out).map_err(|e| format!("{}: {e}", mod_out.display()))?;
    let src_path = mod_out.join(format!("{mod_name}.swift"));
    let module_path = mod_out.join(format!("{mod_name}.swiftmodule"));
    let archive_path = mod_out.join(format!("lib{mod_name}.a"));
    write_changed(&src_path, src_text)?;

    let sdk_stamp = fs::read_to_string(sdk_out.join("stamp")).unwrap_or_default();
    let mode = if release { "release" } else { "debug" };
    let stamp = fingerprint(
        &[
            "swift-wasm-mod-v1",
            mod_name,
            WASM_TRIPLE,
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
            let mut cmd = swiftc_wasm_base(toolchain, sdk, module_cache, c_include, release);
            cmd.args([
                "-emit-library",
                "-static",
                "-emit-module",
                "-module-name",
                mod_name,
                "-I",
            ])
            .arg(sdk_out)
            .arg("-emit-module-path")
            .arg(&module_path)
            .arg("-o")
            .arg(&archive_path)
            .arg(&src_path);
            run(cmd, &format!("compile {mod_name} for WebAssembly"))
        },
    )?;
    Ok(archive_path)
}

impl Package<'_> {
    pub(crate) fn check_swift_wasm(&self, source: &Path, release: bool) -> Result<(), String> {
        let plans = self.plans.ok_or_else(|| {
            "app.swift requires compiled Contract plans for ExactTypes.".to_owned()
        })?;
        let toolchain = swift_sdk::find_swift_org_toolchain(self.env, true)?;
        let sdk = swift_sdk::find_swift_wasm_sdk(self.env)?;

        let module_cache = self.work.join("swift-module-cache");
        let sdk_out = self.work.join("swift-sdk").join(WASM_TRIPLE).join("debug");
        let out_dir = self.work.join("swift").join(self.target).join("check");
        for dir in [&module_cache, &sdk_out, &out_dir] {
            fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }

        let cfg = swift_pkg::load_swift_config(self.app, self.target)?;
        let deps = swift_cross::prepare_swift_sdk_deps(
            self.app,
            self.work,
            &toolchain,
            &sdk.sdks_path,
            WASM_SDK_ID,
            Some(WASM_TRIPLE),
            &cfg,
            release,
            true,
            "the web",
        )?;

        let swift_root = self.root.join("app-library/swift");
        let c_include = swift_root.join("Sources/CExactLibrary");
        let sdk_sources = collect_ext(&swift_root.join("Sources/ExactApp"), "swift")?;
        let abi_header = self.root.join("app-library/abi/include/exact_library.h");
        let _ = ensure_exact_app_wasm(
            &sdk_out,
            &toolchain,
            &sdk,
            &module_cache,
            &c_include,
            &abi_header,
            &sdk_sources,
            false,
        )?;

        let (types_src, entry_src, packages_src) =
            swift::render_swift_generated_for(self.app, plans, self.target)?;
        let types_out = out_dir.join("types");
        let _ = ensure_generated_module_wasm(
            &types_out,
            "ExactTypes",
            &types_src,
            &sdk_out,
            &toolchain,
            &sdk,
            &module_cache,
            &c_include,
            false,
        )?;
        let packages_out = out_dir.join("packages");
        let has_packages = if let Some(pkg_src) = &packages_src {
            let _ = ensure_generated_module_wasm(
                &packages_out,
                "ExactPackages",
                pkg_src,
                &sdk_out,
                &toolchain,
                &sdk,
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

        let mut cmd = swiftc_wasm_base(&toolchain, &sdk, &module_cache, &c_include, false);
        cmd.args(["-typecheck", "-module-name", "ExactAppUser", "-I"])
            .arg(&sdk_out)
            .arg("-I")
            .arg(&types_out);
        if has_packages {
            cmd.arg("-I").arg(&packages_out);
        }
        cmd.args(&deps.swiftc_flags)
            .args(&all_sources)
            .arg(&entry_swift);
        run(cmd, "check app.swift for WebAssembly")
    }

    pub(crate) fn build_swift_wasm(&self, release: bool, source: &Path) -> Result<Built, String> {
        let plans = self.plans.ok_or_else(|| {
            "app.swift requires compiled Contract plans for ExactTypes.".to_owned()
        })?;
        let toolchain = swift_sdk::find_swift_org_toolchain(self.env, true)?;
        let sdk = swift_sdk::find_swift_wasm_sdk(self.env)?;

        let mode = if release { "release" } else { "debug" };
        let module_cache = self.work.join("swift-module-cache");
        let sdk_out = self.work.join("swift-sdk").join(WASM_TRIPLE).join(mode);
        let out_dir = self.work.join("swift").join(self.target).join(mode);
        for dir in [&module_cache, &sdk_out, &out_dir] {
            fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }

        let cfg = swift_pkg::load_swift_config(self.app, self.target)?;
        let deps = swift_cross::prepare_swift_sdk_deps(
            self.app,
            self.work,
            &toolchain,
            &sdk.sdks_path,
            WASM_SDK_ID,
            Some(WASM_TRIPLE),
            &cfg,
            release,
            true,
            "the web",
        )?;

        let swift_root = self.root.join("app-library/swift");
        let c_include = swift_root.join("Sources/CExactLibrary");
        let sdk_sources = collect_ext(&swift_root.join("Sources/ExactApp"), "swift")?;
        let abi_header = self.root.join("app-library/abi/include/exact_library.h");
        let sdk_lib = ensure_exact_app_wasm(
            &sdk_out,
            &toolchain,
            &sdk,
            &module_cache,
            &c_include,
            &abi_header,
            &sdk_sources,
            release,
        )?;

        let (types_src, entry_src, packages_src) =
            swift::render_swift_generated_for(self.app, plans, self.target)?;
        let types_out = out_dir.join("types");
        let types_lib = ensure_generated_module_wasm(
            &types_out,
            "ExactTypes",
            &types_src,
            &sdk_out,
            &toolchain,
            &sdk,
            &module_cache,
            &c_include,
            release,
        )?;
        let packages_out = out_dir.join("packages");
        let packages_lib = if let Some(pkg_src) = &packages_src {
            Some(ensure_generated_module_wasm(
                &packages_out,
                "ExactPackages",
                pkg_src,
                &sdk_out,
                &toolchain,
                &sdk,
                &module_cache,
                &c_include,
                release,
            )?)
        } else {
            None
        };

        let all_sources = swift::collect_swift_sources(self.app, source, &cfg)?;
        let entry_swift = out_dir.join("ExactEntry.swift");
        write_changed(&entry_swift, &entry_src)?;

        // Collect direct function names to export from the Wasm reactor module.
        let app_text =
            fs::read_to_string(source).map_err(|e| format!("{}: {e}", source.display()))?;
        let decl = direct_swift::parse_swift_export_header(&app_text)?;

        let library = out_dir.join(self.crate_type.artifact(self.target));
        let mut cmd = swiftc_wasm_base(&toolchain, &sdk, &module_cache, &c_include, release);
        cmd.args([
            "-static-stdlib",
            "-whole-module-optimization",
            "-module-name",
            "ExactAppUser",
            "-tools-directory",
        ])
        .arg(&sdk.tools_dir)
        .args(["-Xclang-linker", "-resource-dir", "-Xclang-linker"])
        .arg(&sdk.clang_resource_dir)
        .args([
            "-Xclang-linker",
            "-mexec-model=reactor",
            "-Xlinker",
            "--gc-sections",
            "-Xlinker",
            "--strip-all",
        ])
        .args(crate::WASM_STACK.iter().flat_map(|arg| ["-Xlinker", arg]))
        // `swiftc` asks for data at 4,096, which is inside the stack.
        .args(["-Xlinker", "--global-base=1048576"]);
        for sym in WASM_ABI_EXPORTS {
            cmd.args(["-Xlinker", &format!("--export={sym}")]);
        }
        for fn_name in &decl.direct {
            cmd.args(["-Xlinker", &format!("--export=exact_function_{fn_name}")]);
        }
        cmd.arg("-I").arg(&sdk_out).arg("-I").arg(&types_out);
        if packages_lib.is_some() {
            cmd.arg("-I").arg(&packages_out);
        }
        cmd.args(&deps.swiftc_flags)
            .args(["-emit-dependencies", "-o"])
            .arg(&library)
            .args(&all_sources)
            .arg(&entry_swift)
            .arg(&types_lib)
            .arg(&sdk_lib);
        if let Some(pl) = &packages_lib {
            cmd.arg(pl);
        }
        cmd.args(&deps.archives);
        for flag in &deps.link_flags {
            cmd.args(["-Xlinker", flag]);
        }
        run(cmd, "compile app.swift for WebAssembly")?;

        let size = fs::metadata(&library)
            .map_err(|e| format!("{}: {e}", library.display()))?
            .len();
        eprintln!("note: Swift WebAssembly module ({mode}) is {size} bytes before compression.");

        let work_canon = self
            .work
            .canonicalize()
            .unwrap_or_else(|_| self.work.into());
        let sdk_canon = sdk
            .sdk_root
            .canonicalize()
            .unwrap_or_else(|_| sdk.sdk_root.clone());
        let mut watched: BTreeSet<PathBuf> = all_sources.into_iter().collect();
        for w in deps.watch_files {
            watched.insert(w.canonicalize().unwrap_or(w));
        }
        for cf in &plans.contract_files {
            watched.insert(cf.canonicalize().unwrap_or_else(|_| cf.clone()));
        }
        if let Ok(raw_dep) = fs::read_to_string(out_dir.join("ExactAppUser.d")) {
            for dep in depends(&raw_dep) {
                let canon = dep.canonicalize().unwrap_or(dep);
                if !canon.starts_with(&sdk_canon) && !canon.starts_with(&work_canon) {
                    watched.insert(canon);
                }
            }
        }
        let files: Vec<_> = watched.into_iter().collect();
        write_depfile(&library, files.iter().map(PathBuf::as_path))?;
        Ok(Built {
            library,
            files,
            link_flags: Vec::new(),
            resource_bundles: Vec::new(),
            frameworks: Vec::new(),
        })
    }
}
