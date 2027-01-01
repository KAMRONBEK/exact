//! Builds and caches host-native loadable shared libraries (`dylib`/`so`/`dll`) for `exact test`
//! using the same shared work folder as `exact check` (LLP 1279.000 D6).

use crate::{
    alien, blood, c, cargo_toml, check_work_dir, code_config, codegen, cpp, direct, fingerprint,
    host_target, kotlin, laser, lock_work, swift, zig, ContractPlans, CrateType, Host, Language,
    Package,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Result of preparing one compiled app library for hostless `exact test`.
#[derive(Clone, Debug)]
pub struct BuiltHostLibrary {
    pub language: Language,
    pub library: PathBuf,
    pub files: Vec<PathBuf>,
    pub rebuilt: bool,
}

/// Builds (or reuses from the shared `exact check` work directory) one dynamically loadable
/// library for every compiled language present in `app` on the current machine. An unchanged
/// second run skips Cargo, clang, and swiftc completely.
pub fn build_host_libraries(
    app: &Path,
    root: &Path,
    plans: Option<&ContractPlans>,
) -> Result<Vec<BuiltHostLibrary>, String> {
    // Swift resolves relative header paths and MinGW parses drive letters using Win32 syntax.
    #[cfg(windows)]
    let (app, root) = (c::msvc_path(app), c::msvc_path(root));
    #[cfg(windows)]
    let (app, root) = (app.as_path(), root.as_path());
    let langs = crate::detect_all_for(app, Host::Hostless)?;
    if langs.is_empty() {
        return Err(format!("no compiled app code file in {}", app.display()));
    }
    let work = check_work_dir(app);
    let lock = lock_work(&work)?;
    let target = host_target();
    let app_canon = app.canonicalize().unwrap_or_else(|_| app.to_path_buf());
    let ext = Path::new(CrateType::Cdylib.artifact(&target))
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("so");

    let mut results = Vec::with_capacity(langs.len());
    for (lang, source) in langs {
        let source_canon = source.canonicalize().unwrap_or(source);
        let cache_dir = work.join("host-test").join(lang.id());
        let stamp_path = cache_dir.join("stamp.txt");
        let deps_path = cache_dir.join("deps.txt");
        let prefix = format!("libexact_app_{}-", lang.id());

        let types_src = match lang {
            Language::Rust => {
                let plans = plans.ok_or_else(|| {
                    "app.rs requires compiled Contract plans for exact_types.".to_owned()
                })?;
                let rs_text = fs::read_to_string(&source_canon)
                    .map_err(|e| format!("{}: {e}", source_canon.display()))?;
                let decl = direct::parse_export_header(&rs_text)?;
                let direct_surface = direct::inspect_for_build(&app_canon, &rs_text)?;
                Some(codegen::render_types_crate(plans, &decl, &direct_surface)?)
            }
            Language::C => {
                let plans = plans.ok_or_else(|| {
                    "app.c requires compiled Contract plans for exact_types.h.".to_owned()
                })?;
                Some(c::c_types_source(&app_canon, plans)?)
            }
            Language::Cpp => {
                let plans = plans.ok_or_else(|| {
                    "app.cpp requires compiled Contract plans for exact_types.hpp.".to_owned()
                })?;
                Some(cpp::cpp_types_source(&app_canon, plans)?)
            }
            Language::Zig => {
                let plans = plans.ok_or_else(|| {
                    "app.zig requires compiled Contract plans for exact_types.zig.".to_owned()
                })?;
                Some(zig::zig_types_source(&app_canon, plans)?)
            }
            Language::Laser => {
                let plans = plans.ok_or_else(|| {
                    "app.lsr requires compiled Contract plans for exact_types.lsr.".to_owned()
                })?;
                Some(laser::laser_types_source(&app_canon, plans)?)
            }
            Language::Blood => {
                let plans = plans.ok_or_else(|| {
                    "app.blood requires compiled Contract plans for exact_types.blood.".to_owned()
                })?;
                Some(blood::blood_types_source(&app_canon, plans)?)
            }
            Language::Swift => {
                let plans = plans.ok_or_else(|| {
                    "app.swift requires compiled Contract plans for ExactTypes.".to_owned()
                })?;
                Some(swift::swift_types_source(&app_canon, plans)?)
            }
            Language::Kotlin => {
                let plans = plans.ok_or_else(|| {
                    "app.kt requires compiled Contract plans for exact.types.".to_owned()
                })?;
                Some(kotlin::kotlin_types_source(&app_canon, plans)?)
            }
            Language::Alien => {
                let plans = plans.ok_or_else(|| {
                    "app.aln requires compiled Contract plans for exact_types.aln.".to_owned()
                })?;
                Some(alien::alien_types_source(&app_canon, plans)?)
            }
        };

        if let Ok(saved_deps) = read_deps(&deps_path) {
            if saved_deps.iter().all(|p| p.is_file()) {
                if let Ok(stamp) = compute_stamp(
                    &app_canon,
                    root,
                    lang,
                    &target,
                    &source_canon,
                    types_src.as_deref(),
                    &saved_deps,
                ) {
                    let hex = stamp.trim();
                    let cached_lib = cache_dir.join(format!("{prefix}{hex}.{ext}"));
                    if cached_lib.is_file()
                        && fs::read_to_string(&stamp_path).ok().as_deref() == Some(stamp.as_str())
                    {
                        results.push(BuiltHostLibrary {
                            language: lang,
                            library: cached_lib,
                            files: saved_deps,
                            rebuilt: false,
                        });
                        continue;
                    }
                }
            }
        }

        let built = Package {
            app,
            root,
            work: &work,
            target: &target,
            crate_type: CrateType::Cdylib,
            env: &[],
            plans,
        }
        .build_lang_with_lock(lang, false, &lock)?;

        fs::create_dir_all(&cache_dir).map_err(|e| format!("{}: {e}", cache_dir.display()))?;
        let mut deps: Vec<PathBuf> = built
            .files
            .into_iter()
            .filter(|p| p.is_file())
            .map(|p| p.canonicalize().unwrap_or(p))
            .collect();
        deps.sort();
        deps.dedup();
        let deps_text: String = deps
            .iter()
            .map(|p| format!("{}\n", p.to_string_lossy()))
            .collect();
        fs::write(&deps_path, deps_text.as_bytes())
            .map_err(|e| format!("{}: {e}", deps_path.display()))?;

        let stamp = compute_stamp(
            &app_canon,
            root,
            lang,
            &target,
            &source_canon,
            types_src.as_deref(),
            &deps,
        )?;
        let hex = stamp.trim();
        let cached_lib = cache_dir.join(format!("{prefix}{hex}.{ext}"));
        let tmp_lib = cache_dir.join(format!("{prefix}{hex}.tmp.{ext}"));
        fs::copy(&built.library, &tmp_lib).map_err(|e| {
            format!(
                "copy {} -> {}: {e}",
                built.library.display(),
                tmp_lib.display()
            )
        })?;
        fs::rename(&tmp_lib, &cached_lib)
            .map_err(|e| format!("rename {}: {e}", cached_lib.display()))?;
        if lang == Language::Swift && !cfg!(target_os = "macos") {
            crate::swift_desktop::stage_swift_desktop_runtime(&target, &cached_lib, &[])?;
        }

        if let Ok(entries) = fs::read_dir(&cache_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p != cached_lib
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with(&prefix) && n.ends_with(ext))
                {
                    let _ = fs::remove_file(p);
                }
            }
        }
        fs::write(&stamp_path, stamp.as_bytes())
            .map_err(|e| format!("{}: {e}", stamp_path.display()))?;

        results.push(BuiltHostLibrary {
            language: lang,
            library: cached_lib,
            files: deps,
            rebuilt: true,
        });
    }
    Ok(results)
}

fn read_deps(path: &Path) -> Result<Vec<PathBuf>, String> {
    let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
    Ok(text
        .lines()
        .filter(|l| !l.is_empty())
        .map(PathBuf::from)
        .collect())
}

fn compute_stamp(
    app: &Path,
    root: &Path,
    lang: Language,
    target: &str,
    source: &Path,
    types_src: Option<&str>,
    deps: &[PathBuf],
) -> Result<String, String> {
    let mut extra = vec!["host-test-v2", lang.id(), target];
    if let Some(types) = types_src {
        extra.push(types);
    }
    let mut content = vec![source.to_path_buf()];
    if lang == Language::Rust {
        let author = cargo_toml::load(app)?;
        content.extend(author.files);
    } else if lang == Language::C {
        let cfg = code_config::load(app, "c", target)?;
        content.extend(cfg.watch);
    } else if lang == Language::Cpp {
        let cfg = code_config::load(app, "cpp", target)?;
        content.extend(cfg.watch);
    } else if lang == Language::Zig {
        let cfg = code_config::load(app, "zig", target)?;
        content.extend(cfg.watch);
    } else if lang == Language::Laser {
        let cfg = code_config::load(app, "laser", target)?;
        content.extend(cfg.watch);
    } else if lang == Language::Blood {
        let cfg = code_config::load(app, "blood", target)?;
        content.extend(cfg.watch);
    } else if lang == Language::Alien {
        let cfg = code_config::load(app, "alien", target)?;
        content.extend(cfg.watch);
        if let Ok(entries) = fs::read_dir(app) {
            let mut siblings: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.is_file()
                        && p.extension().and_then(|s| s.to_str()) == Some("aln")
                        && p.file_name().and_then(|s| s.to_str()) != Some("app.aln")
                })
                .collect();
            siblings.sort();
            content.extend(siblings);
        }
    } else if lang == Language::Kotlin {
        let cfg = crate::kotlin_maven::load_kotlin_config(app, target)?;
        content.extend(crate::kotlin::collect_kotlin_sources(app, source, &cfg)?);
        content.extend(cfg.watch);
        let lock = app.join(crate::kotlin_maven::LOCK_FILE);
        if lock.is_file() {
            content.push(lock);
        }
    } else if lang == Language::Swift {
        let cfg = crate::swift_pkg::load_swift_config(app, target)?;
        content.extend(crate::swift::collect_swift_sources(app, source, &cfg)?);
        content.extend(cfg.watch);
    }
    let mut meta: Vec<PathBuf> = deps.to_vec();
    let abi_h = root.join("app-library/abi/include/exact_library.h");
    if abi_h.is_file() {
        meta.push(abi_h);
    }
    if matches!(
        lang,
        Language::C | Language::Cpp | Language::Laser | Language::Blood
    ) {
        for hdr in [
            "app-library/c/exact_app.h",
            "app-library/c/exact_net.h",
            "app-library/c/exact_services.h",
            "app-library/c/exact_services_internal.h",
            "app-library/c/exact_slab.h",
            "app-library/c/exact_json.h",
            "app-library/c/exact_schema_json.h",
        ] {
            let p = root.join(hdr);
            if p.is_file() {
                meta.push(p);
            }
        }
    }
    if lang == Language::Blood {
        for hdr in [
            "app-library/blood/exact_app.blood",
            "app-library/blood/exact_net.blood",
            "app-library/blood/exact_blood_bridge.h",
            "app-library/blood/exact_blood_services.h",
            "app-library/blood/exact_blood_net.h",
        ] {
            let p = root.join(hdr);
            if p.is_file() {
                meta.push(p);
            }
        }
    }
    if lang == Language::Alien {
        for hdr in [
            "app-library/alien/exact_alien_bridge.h",
            "app-library/alien/exact_abi.aln",
            "app-library/alien/exact_plat_native.aln",
            "app-library/alien/exact_plat_wasm.aln",
            "app-library/alien/exact_pv.aln",
            "app-library/alien/exact_slab.aln",
            "app-library/alien/exact_json.aln",
            "app-library/alien/exact_app.aln",
            "app-library/alien/exact_rt.aln",
            "app-library/alien/exact_net.aln",
            "app-library/alien/exact_svc.aln",
            "app-library/alien/exact_step.aln",
            "app-library/alien/exact_turn.aln",
        ] {
            let p = root.join(hdr);
            if p.is_file() {
                meta.push(p);
            }
        }
    }
    if lang == Language::Laser {
        for hdr in [
            "app-library/laser/exact_app.lsr",
            "app-library/laser/exact_laser_bridge.h",
            "app-library/laser/exact_laser_services.h",
            "app-library/laser/exact_laser_net.h",
        ] {
            let p = root.join(hdr);
            if p.is_file() {
                meta.push(p);
            }
        }
    }
    if lang == Language::Cpp {
        if let Ok(cpp_files) = crate::collect_ext(&root.join("app-library/cpp"), "hpp") {
            meta.extend(cpp_files);
        }
    }
    if lang == Language::Zig {
        if let Ok(zig_files) = crate::collect_ext(&root.join("app-library/zig"), "zig") {
            meta.extend(zig_files);
        }
        let bridge = root.join("app-library/zig/exact_zig_bridge.c");
        if bridge.is_file() {
            meta.push(bridge);
        }
    }
    if lang == Language::Swift {
        if cfg!(any(target_os = "linux", target_os = "windows")) {
            meta.push(root.join("app-library/build/src/swift_desktop.rs"));
        }
        if let Ok(sdk_files) =
            crate::collect_ext(&root.join("app-library/swift/Sources/ExactApp"), "swift")
        {
            meta.extend(sdk_files);
        }
    }
    if lang == Language::Kotlin {
        for sub in [
            "app-library/kotlin/src/common",
            "app-library/kotlin/src/jvm",
            "app-library/kotlin/src/native",
        ] {
            if let Ok(sdk_files) = crate::collect_ext(&root.join(sub), "kt") {
                meta.extend(sdk_files);
            }
        }
        for shim_rel in [
            "app-library/kotlin/shim/exact_kotlin_app.c",
            "app-library/kotlin/shim/exact_kotlin_native.c",
        ] {
            let shim = root.join(shim_rel);
            if shim.is_file() {
                meta.push(shim);
            }
        }
    }
    let meta_refs: Vec<&Path> = meta.iter().map(PathBuf::as_path).collect();
    fingerprint(&extra, &meta_refs, &content)
}
