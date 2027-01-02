//! Shared admission and native shared-library build for Linux and Windows compiled app code
//! (LLP 1279 D2, D5, D6).
use crate::{
    c::{find_msvc_tool, find_unix_cc},
    check_all_sources_for, detect_all_for, grants, lock_work, plain_http, run, sends, sources,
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
pub fn uses_any(app: &Path, plan_sources: &[String]) -> bool {
    let Ok(own) = sources(app) else {
        return false;
    };
    if plan_sources
        .iter()
        .any(|name| own.iter().any(|source| source == name))
    {
        return true;
    }
    !plan_sources.is_empty() && uses_direct(app)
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
    crate::check_service_grants(app, manifest, Some(host))?;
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
    let by_lang = check_all_sources_for(
        app,
        &app_plan_sources,
        match host {
            Host::Linux => "x86_64-unknown-linux-gnu",
            Host::Windows => "x86_64-pc-windows-msvc",
            _ => "aarch64-apple-darwin",
        },
    )?;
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
    let direct = langs.iter().any(|(l, _)| l.supports_direct()) && uses_direct(app);
    let used = !owned.is_empty() || (!app_plan_sources.is_empty() && direct);
    let sends_http = sends(manifest) || crate::opens_sockets(manifest);
    let sends_plain_http = plain_http(manifest)? != exact_grants::PlainHttp::NONE;
    let services = crate::services_need(app, manifest);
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
    let lock = lock_work(work)?;
    let found = detect_all_for(app, host)?;
    if found.is_empty() {
        return Err(format!("compiled app code is missing in {}", app.display()));
    }
    let langs: Vec<Language> = found.iter().map(|(l, _)| *l).collect();
    let label: Vec<_> = langs.iter().map(|l| l.file_name()).collect();
    let file_label = label.join(", ");
    let expected = sources(app)?;
    let symbols: Vec<&str> = langs.iter().map(|l| l.entry_symbol()).collect();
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

    if target.contains("windows-msvc") && langs.contains(&Language::Blood) {
        let mut files = Vec::new();
        let mut other_archives = Vec::new();
        let mut link_flags = Vec::new();
        for &lang in &langs {
            if lang == Language::Blood {
                continue;
            }
            let built = pkg.build_lang_with_lock(lang, release, &lock)?;
            files.extend(built.files);
            link_flags.extend(built.link_flags);
            other_archives.push(built.library);
        }
        let blood_files =
            pkg.build_blood_windows_dll(release, &entry, &other_archives, &link_flags, out_lib)?;
        files.extend(blood_files);
        return Ok(files);
    }

    let built_all = pkg.build_all_with_lock(release, &lock)?;
    let mut files = Vec::new();
    let mut archives = Vec::with_capacity(built_all.len());
    let mut link_flags = Vec::new();
    for (lang, built) in built_all {
        files.extend(built.files);
        link_flags.extend(built.link_flags);
        archives.push((lang, built.library));
    }

    if target.contains("windows-msvc") && langs.contains(&Language::Kotlin) {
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
