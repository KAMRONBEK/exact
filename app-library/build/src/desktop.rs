//! Shared admission and native shared-library build for Linux and Windows compiled app code
//! (LLP 1279 D2, D5, D6).
use crate::{
    c::{find_msvc_tool, find_unix_cc},
    check_all_sources, detect_all_for, grants, lock_work, plain_http, run, sends, sources,
    uses_direct, write_changed, write_entry, ContractPlans, CrateType, Host, Language, Package,
};
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

/// Exported C symbol that returns the `AppLibraries` table in a desktop app-code library.
pub const EXPORT: &str = "exact_app_libraries";

/// File name of the compiled app-code shared library beside the host executable.
pub const fn library_file(host: Host) -> &'static str {
    match host {
        Host::Windows => "exact_app_code.dll",
        _ => "libexact_app_code.so",
    }
}

/// Summary of an admitted compiled app-code file on a desktop host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopAppCode {
    pub language: Language,
    /// All sources exported by `app.rs` or `app.c`.
    pub exported: Vec<String>,
    /// Sources declared by this host's plan that `app.rs` or `app.c` owns.
    pub owned: Vec<String>,
    /// Sources declared by this host's plan that remain for `app.ts`.
    pub script_sources: Vec<String>,
    /// Whether `app.ts` imports direct functions (`exact:app` / `exact:table`) from `app.rs`.
    pub uses_direct: bool,
    /// Whether the compiled library is actually used by this host's plan.
    pub used: bool,
    /// Whether `app.json` grants `net.fetch`.
    pub sends_http: bool,
    /// Whether `app.json` grants plain `http://` `net.fetch`.
    pub sends_plain_http: bool,
    /// Step 5 host services used by compiled app code (P9: pay for what you use).
    pub services: crate::ServicesNeed,
}

impl DesktopAppCode {
    pub fn file_name(&self) -> &'static str {
        self.language.file_name()
    }

    /// Canonical Step 5d service names needed by this desktop app (empty when unused).
    pub fn service_names(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.services.timers {
            out.push("timers".to_owned());
        }
        if self.services.life {
            out.push("life".to_owned());
        }
        if self.services.secrets {
            out.push("secrets".to_owned());
        }
        if self.services.files {
            out.push("files".to_owned());
        }
        if self.services.background {
            out.push("background".to_owned());
        }
        out
    }
}

/// Whether `app`'s compiled code answers any source or direct function for `plan_sources`.
pub fn uses_any(app: &Path, host: Host, plan_sources: &[String]) -> bool {
    let Ok(own) = sources(app, host) else {
        return false;
    };
    if plan_sources
        .iter()
        .any(|name| own.iter().any(|source| source == name))
    {
        return true;
    }
    !plan_sources.is_empty() && uses_direct(app, host)
}

/// Checks compiled app code beside `app.contract` for Linux or Windows. Returns `Ok(None)` when
/// no compiled app-code file exists.
pub fn check_desktop(
    app: &Path,
    host: Host,
    manifest: &serde_json::Value,
    plan_sources: &[String],
) -> Result<Option<DesktopAppCode>, String> {
    let langs = detect_all_for(app, host)?;
    let Some(&(language, _)) = langs.first() else {
        return Ok(None);
    };
    let file = language.file_name();

    grants(manifest)?;
    crate::check_service_grants(app, manifest, host)?;
    let store_sources: Vec<String> = if host == Host::Linux {
        manifest
            .pointer("/host/linux/store/sources")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect()
    } else {
        Vec::new()
    };
    let app_plan_sources: Vec<String> = plan_sources
        .iter()
        .filter(|name| !store_sources.iter().any(|s| s == *name))
        .cloned()
        .collect();
    let by_lang = check_all_sources(app, host, &app_plan_sources)?;
    let exported: Vec<String> = by_lang
        .iter()
        .flat_map(|(_, srcs)| srcs.iter().cloned())
        .collect();
    if let Some((owner_lang, overlap)) = by_lang.iter().find_map(|(l, srcs)| {
        srcs.iter()
            .find(|name| store_sources.iter().any(|s| s == *name))
            .map(|name| (*l, name))
    }) {
        return Err(format!(
            "{} and host.linux.store both answer `{overlap}`. Remove it from {}.",
            owner_lang.file_name(),
            owner_lang.file_name()
        ));
    }
    let owned: Vec<String> = app_plan_sources
        .iter()
        .filter(|name| exported.iter().any(|e| e == *name))
        .cloned()
        .collect();
    let script_sources: Vec<String> = app_plan_sources
        .iter()
        .filter(|name| !owned.iter().any(|o| o == *name))
        .cloned()
        .collect();
    let has_ts = app.join("app.ts").is_file();
    let has_rust_module = manifest
        .pointer("/rust/module/package")
        .and_then(|v| v.as_str())
        .is_some()
        && !crate::drawing_only_module(app);
    if let Some(missing) = script_sources
        .first()
        .filter(|_| !has_ts && !has_rust_module)
    {
        return Err(format!("Export `{missing}` from {file} or add app.ts."));
    }
    let direct = langs.iter().any(|(l, _)| l.supports_direct()) && uses_direct(app, host);
    let used = !owned.is_empty()
        || (!app_plan_sources.is_empty() && direct)
        || !crate::direct::image_decoders(app, host)?.is_empty();
    let sends_http = sends(manifest) || crate::opens_sockets(manifest);
    let sends_plain_http = plain_http(manifest)? != exact_grants::PlainHttp::NONE;
    let services = crate::services_need(app, manifest, host);
    Ok(Some(DesktopAppCode {
        language,
        exported,
        owned,
        script_sources,
        uses_direct: direct,
        used,
        sends_http,
        sends_plain_http,
        services,
    }))
}

/// Compiles all compiled app code files in `app` into a shared library at `out_lib` exporting only
/// `exact_app_libraries`, and returns the source files they were compiled from.
pub fn build_shared(
    app: &Path,
    root: &Path,
    work: &Path,
    host: Host,
    target: &str,
    manifest: &serde_json::Value,
    plans: Option<&ContractPlans>,
    release: bool,
    out_lib: &Path,
) -> Result<Vec<PathBuf>, String> {
    let _lock = lock_work(work)?;
    let mut found = detect_all_for(app, host)?;
    if let Some(plans) = plans.filter(|p| !p.provider_entries.is_empty()) {
        for (_, entry) in &mut found {
            if let Some(path) =
                crate::provider_package(entry).and_then(|id| plans.provider_entries.get(&id))
            {
                entry.clone_from(path);
            }
        }
    }
    if found.is_empty() {
        return Err(format!("compiled app code is missing in {}", app.display()));
    }
    let langs: Vec<Language> = found.iter().map(|(l, _)| *l).collect();
    let label: Vec<_> = langs.iter().map(|l| l.file_name()).collect();
    let file_label = label.join(", ");
    let expected = found
        .iter()
        .map(|(lang, path)| {
            let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
            crate::source_names(app, path, *lang, &text)
        })
        .collect::<Result<Vec<_>, String>>()?
        .concat();
    let symbols = crate::entry_symbols(&langs);
    let entry = write_entry(work, manifest, &symbols, &expected)?;
    if let Some(parent) = out_lib.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }

    let env: &[(&str, &str)] = if target.contains("windows-msvc") {
        &[(
            "CARGO_ENCODED_RUSTFLAGS",
            "-C\x1ftarget-feature=+crt-static",
        )]
    } else {
        &[]
    };
    let pkg = Package {
        app,
        root,
        work,
        target,
        crate_type: CrateType::StaticLib,
        env,
        plans,
    };

    let mut files = Vec::new();
    let mut archives = Vec::with_capacity(found.len());
    let mut link_flags = Vec::new();
    let mut rust_crates = Vec::new();
    let mut dependencies = std::collections::BTreeSet::new();
    let mut blood = None;
    let windows = target.contains("windows-msvc");
    // Kotlin/Native supplies the MinGW linker and C runtime on Windows.
    let mingw = windows && langs.contains(&Language::Kotlin);
    let runtime_target = if mingw {
        "x86_64-pc-windows-gnu"
    } else {
        target
    };
    let many_rust = langs.iter().filter(|&&lang| lang == Language::Rust).count() > 1;
    for ((lang, source), symbol) in found.iter().zip(&symbols) {
        if windows && *lang == Language::Blood {
            if blood.is_some() {
                return Err("Blood 0.0.28 for Windows emits a DLL only. It cannot link two app.blood entries into a single DLL. Combine their sources in one library.".into());
            }
            blood = Some(source);
            continue;
        }
        let grouped = many_rust && *lang == Language::Rust;
        let provider = Package {
            target: match lang {
                Language::Rust | Language::C => runtime_target,
                _ => target,
            },
            ..pkg
        };
        let built = provider.for_source(source, |library| {
            if grouped && windows {
                let prep = library.prepare_rust(release, symbol)?;
                let mut cargo = library.cargo_command(&prep, "rustc", release);
                cargo.args(["--lib", "--crate-type=rlib"]).env(
                    "CARGO_ENCODED_RUSTFLAGS",
                    format!("-Ctarget-feature=+crt-static\x1f-Cmetadata={symbol}"),
                );
                // Cargo can put each dependency in its own build directory.
                cargo.arg("--message-format=json-render-diagnostics");
                let output = crate::run_output(cargo, "compile app.rs")?;
                for line in output.split(|&b| b == b'\n') {
                    let Ok(message) = serde_json::from_slice::<serde_json::Value>(line) else {
                        continue;
                    };
                    for file in message["filenames"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|v| v.as_str())
                    {
                        if let Some(dir) =
                            Path::new(file).parent().filter(|_| file.ends_with(".rlib"))
                        {
                            dependencies.insert(dir.to_owned());
                        }
                    }
                }
                library.finish_rust(prep, release, "libexact_app_code.rlib")
            } else {
                library.build_entry(*lang, source, release, symbol)
            }
        })?;
        if release && pkg.signed_updates() {
            crate::delivery::check(&provider, source, *lang, &built.files)?;
        }
        files.extend(built.files);
        link_flags.extend(built.link_flags);
        if grouped && windows {
            rust_crates.push(built.library);
        } else if windows && !mingw && matches!(lang, Language::Rust | Language::Swift) {
            // Rust already has one archive, including COFF import members. Each
            // Swift library has its own module name. Rewriting those symbols
            // would invalidate swiftc's /INCLUDE and /EXPORT directives.
            archives.push((*lang, built.library));
        } else if found.len() > 1 {
            archives.push((
                *lang,
                isolate_archive(work, runtime_target, &built.library, symbol)?,
            ));
        } else {
            archives.push((*lang, built.library));
        }
    }
    if !rust_crates.is_empty() {
        archives.push((
            Language::Rust,
            rust_archive(
                root,
                work,
                runtime_target,
                &rust_crates,
                dependencies,
                release,
            )?,
        ));
    }
    if let Some(source) = blood {
        let others: Vec<_> = archives.into_iter().map(|(_, lib)| lib).collect();
        files.extend(pkg.for_source(source, |library| {
            let files =
                library.build_blood_windows_dll(release, &entry, &others, &link_flags, out_lib)?;
            if release && pkg.signed_updates() {
                crate::delivery::check(library, source, Language::Blood, &files)?;
            }
            Ok::<_, String>(files)
        })?);
        return Ok(files);
    }

    if mingw {
        if langs.contains(&Language::Rust) {
            // Resolve WaitOnAddress and its wakes through the Windows synchronization API set.
            link_flags.extend(["-lsynchronization".into(), "-lntdll".into()]);
        }
        let tools = crate::kotlin_native::find_kotlin_native_tools(env)?;
        let objects: Vec<_> = archives.into_iter().map(|(_, lib)| lib).collect();
        crate::kotlin_native_desktop::link_desktop_kn_cdylib(
            target,
            &tools,
            env,
            work,
            release,
            &entry,
            &objects,
            &[],
            &link_flags,
            EXPORT,
            out_lib,
        )?;
    } else if target.contains("windows-msvc") {
        link_windows_msvc(
            work,
            target,
            release,
            &entry,
            &archives,
            &link_flags,
            out_lib,
            &file_label,
        )?;
    } else {
        link_unix(
            work,
            target,
            release,
            &entry,
            &archives,
            &link_flags,
            out_lib,
            &file_label,
        )?;
    }
    if langs.contains(&Language::Swift) && (target.contains("linux") || target.contains("windows"))
    {
        crate::swift_desktop::stage_swift_desktop_runtime(target, out_lib, &[])?;
    }
    Ok(files)
}

#[allow(clippy::too_many_arguments)]
fn link_unix(
    work: &Path,
    target: &str,
    release: bool,
    entry: &Path,
    archives: &[(Language, PathBuf)],
    link_flags: &[String],
    out_lib: &Path,
    file: &str,
) -> Result<(), String> {
    let map = work.join("exports.map");
    write_changed(
        &map,
        &format!("{{\n  global: {EXPORT};\n  local: *;\n}};\n"),
    )?;
    let mut link = if cfg!(target_os = "macos")
        && target.contains("linux")
        && archives.iter().any(|(lang, _)| *lang == Language::Kotlin)
    {
        let tools = crate::kotlin_native::find_kotlin_native_tools(&[])?;
        crate::kotlin_native_desktop::desktop_kn_cc(target, &tools, &[])?
    } else {
        Command::new(find_unix_cc(target, &[]))
    };
    link.args(["-shared", "-fPIC", if release { "-O2" } else { "-O0" }]);
    if target.contains("apple-darwin") {
        link.args([
            "-Wl,-dead_strip",
            &format!("-Wl,-exported_symbol,_{EXPORT}"),
        ])
        .arg(entry);
        for (_, archive) in archives {
            link.arg(archive);
        }
        link.args(link_flags).arg("-o").arg(out_lib);
    } else {
        link.args([
            "-Wl,--gc-sections",
            &format!("-Wl,--version-script={}", map.display()),
            "-Wl,--exclude-libs,ALL",
        ])
        .args(release.then_some("-Wl,--strip-all"))
        .arg(entry);
        for (_, archive) in archives {
            link.arg(archive);
        }
        link.args(link_flags)
            .args(["-lm", "-ldl", "-lpthread", "-o"])
            .arg(out_lib);
    }
    run(link, &format!("link {file}"))
}

#[allow(clippy::too_many_arguments)]
fn link_windows_msvc(
    work: &Path,
    target: &str,
    release: bool,
    entry: &Path,
    archives: &[(Language, PathBuf)],
    link_flags: &[String],
    out_lib: &Path,
    file: &str,
) -> Result<(), String> {
    let cl_tool = find_msvc_tool(target, "cl.exe")?;
    let link_tool = find_msvc_tool(target, "link.exe")?;

    let entry_obj = crate::c::msvc_path(&work.join("entry.obj"));
    let entry_msvc = crate::c::msvc_path(entry);
    let out_msvc = crate::c::msvc_path(out_lib);
    let implib_msvc = crate::c::msvc_path(&work.join("exact_app_code.imp.lib"));
    let pdb_msvc = crate::c::msvc_path(&work.join("exact_app_code.pdb"));
    let mut fo = OsString::from("/Fo");
    fo.push(&entry_obj);
    let mut cl = cl_tool.to_command();
    cl.args(["/nologo", "/c", "/MT", "/Gy"])
        .arg(if release { "/O2" } else { "/Od" })
        .arg(&fo)
        .arg(&entry_msvc);
    run(cl, &format!("compile {file} entry"))?;

    let mut out_arg = OsString::from("/OUT:");
    out_arg.push(&out_msvc);
    let mut implib_arg = OsString::from("/IMPLIB:");
    implib_arg.push(&implib_msvc);
    let mut pdb_arg = OsString::from("/PDB:");
    pdb_arg.push(&pdb_msvc);

    let mut link = link_tool.to_command();
    link.args(["/nologo", "/DLL", &format!("/EXPORT:{EXPORT}")])
        .args(release.then_some("/OPT:REF"))
        .args(release.then_some("/OPT:ICF"))
        .arg(&out_arg)
        .arg(&implib_arg)
        .arg(&pdb_arg)
        .arg(&entry_obj);
    for (_, archive) in archives {
        link.arg(crate::c::msvc_path(archive));
    }
    link.args(link_flags).args([
        "kernel32.lib",
        "advapi32.lib",
        "bcrypt.lib",
        "dbghelp.lib",
        "ntdll.lib",
        "synchronization.lib",
        "userenv.lib",
        "ws2_32.lib",
    ]);
    run(link, &format!("link {file}"))
}

/// Resolve references inside each library before another copy of the runtime
/// or generated bindings can satisfy them.
fn isolate_archive(
    work: &Path,
    target: &str,
    archive: &Path,
    symbol: &str,
) -> Result<PathBuf, String> {
    let object = work.join(format!("{symbol}.o"));
    if target.contains("windows-msvc") {
        return isolate_coff(work, archive, symbol);
    }
    if target.contains("apple-darwin") {
        let mut link = Command::new("cc");
        link.args([
            "-nostdlib",
            "-r",
            &format!("-Wl,-u,_{symbol},-exported_symbol,_{symbol}"),
        ])
        .arg(archive)
        .arg("-o")
        .arg(&object);
        run(link, "isolate Mach-O library")?;
        return Ok(object);
    }
    let (mut link, mut copy) = if target.contains("windows") {
        let tools = crate::kotlin_native::find_kotlin_native_tools(&[])?;
        let gcc = crate::kotlin_native_desktop::find_kn_mingw_gcc(&tools)?;
        (
            Command::new(gcc.with_file_name("ld.exe")),
            Command::new(gcc.with_file_name("objcopy.exe")),
        )
    } else {
        let mut link = Command::new(find_unix_cc(target, &[]));
        // Dissolve COMDAT groups before localizing. Otherwise the final
        // link may discard one provider's private inline definitions.
        link.args([
            "-nostdlib",
            "-no-pie",
            "-Wl,--gc-sections,--force-group-allocation",
        ]);
        let copy = Command::new(std::env::var_os("OBJCOPY").unwrap_or_else(|| "objcopy".into()));
        (link, copy)
    };
    link.args(["-r", "-u", symbol])
        .arg(archive)
        .arg("-o")
        .arg(&object);
    run(link, "isolate app library")?;
    copy.arg(format!("--keep-global-symbol={symbol}"))
        .arg(&object);
    run(copy, "localize app library")?;
    Ok(object)
}

fn isolate_coff(work: &Path, archive: &Path, symbol: &str) -> Result<PathBuf, String> {
    // MSVC cannot prelink a relocatable object. Rename definitions and their
    // references together, leaving imports from the runtime unchanged.
    let tool = |name: &str| {
        crate::find_swift_org_toolchain(&[], false)
            .ok()
            .map(|tc| tc.swiftc.with_file_name(name))
            .filter(|path| path.is_file())
            .unwrap_or_else(|| PathBuf::from(name))
    };
    let mut nm = Command::new(tool("llvm-nm.exe"));
    nm.args(["--defined-only", "--extern-only", "--just-symbol-name"])
        .arg(crate::c::msvc_path(archive));
    let bytes = crate::run_output(nm, "list COFF symbols with llvm-nm")?;
    let names = std::str::from_utf8(&bytes).map_err(|e| e.to_string())?;
    let mut map = String::new();
    for name in names.lines().collect::<std::collections::BTreeSet<_>>() {
        if !name.is_empty() && !name.ends_with(':') && name != symbol {
            map.push_str(&format!("{name} {symbol}_{name}\n"));
        }
    }
    if map.is_empty() {
        return Ok(archive.to_owned());
    }
    let file = crate::c::msvc_path(&work.join(format!("{symbol}.map")));
    write_changed(&file, &map)?;
    let out = crate::c::msvc_path(&work.join(format!("{symbol}.lib")));
    let mut copy = Command::new(tool("llvm-objcopy.exe"));
    copy.arg("--redefine-syms")
        .arg(file)
        .arg(crate::c::msvc_path(archive))
        .arg(&out);
    run(copy, "isolate COFF symbols with llvm-objcopy")?;
    Ok(out)
}

/// MSVC has no relocatable link. Let rustc include the runtime once, keeping
/// the independently locked dependency graph of each provider.
fn rust_archive(
    sdk: &Path,
    work: &Path,
    target: &str,
    crates: &[PathBuf],
    dependencies: std::collections::BTreeSet<PathBuf>,
    release: bool,
) -> Result<PathBuf, String> {
    let root = work.join("providers.rs");
    let out = work.join("providers.lib");
    // Use the toolchain Cargo selected for the provider crates.
    let mut rustc = Command::new("rustc");
    rustc.current_dir(sdk);
    rustc.args([
        "--target",
        target,
        "--crate-type=staticlib",
        "-Ctarget-feature=+crt-static",
    ]);
    if release {
        // Cargo leaves LLVM bitcode in the release rlibs for the final link.
        rustc.args(["-Copt-level=3", "-Clto"]);
    }
    let mut source = String::new();
    for (i, library) in crates.iter().enumerate() {
        source.push_str(&format!("extern crate provider{i};\n"));
        let mut name = OsString::from(format!("provider{i}="));
        name.push(library);
        rustc.arg("--extern").arg(name);
    }
    for folder in dependencies {
        let mut deps = OsString::from("dependency=");
        deps.push(folder);
        rustc.arg("-L").arg(deps);
    }
    write_changed(&root, &source)?;
    rustc.arg(root).arg("-o").arg(&out);
    run(rustc, "link app.rs providers")?;
    Ok(out)
}

#[cfg(all(test, unix))]
mod tests;
