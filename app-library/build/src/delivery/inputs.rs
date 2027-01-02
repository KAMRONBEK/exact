use super::*;
use code_config::LibraryDep;

/// The files of each local package and of the local packages that it uses.
pub(super) fn packages(
    mut pending: Vec<PathBuf>,
    lang: Language,
    files: &mut BTreeSet<PathBuf>,
) -> Result<(), String> {
    let mut seen = BTreeSet::new();
    while let Some(dir) = pending.pop() {
        let dir = dir
            .canonicalize()
            .map_err(|e| format!("{}: {e}", dir.display()))?;
        if !seen.insert(dir.clone()) {
            continue;
        }
        tree(&dir, files)?;
        if lang == Language::Swift {
            let manifest =
                fs::read_to_string(dir.join("Package.swift")).map_err(|e| e.to_string())?;
            // A target has a path too, without a manifest in it.
            pending.extend(
                manifest
                    .split("path:")
                    .skip(1)
                    .filter_map(|s| s.trim_start().strip_prefix('"')?.split('"').next())
                    .map(|path| dir.join(path))
                    .filter(|path| path.join("Package.swift").is_file()),
            );
        } else {
            crates(&dir, &mut pending, files)?;
        }
    }
    Ok(())
}

/// The files of the package in `top`. In a repository only those that Git tracks count, so that
/// each clone of a commit gives the same digest. The screens of an app in or around the package
/// update without its code, so a folder with an app counts for nothing, and a package in an
/// app's own folder counts by its manifest, build script and sources.
fn tree(top: &Path, files: &mut BTreeSet<PathBuf>) -> Result<(), String> {
    let holds_app = |dir: &Path| dir.join("app.contract").is_file();
    let mut folders = vec![top.to_owned()];
    if holds_app(top) {
        folders = Vec::new();
        for name in ["Cargo.toml", "build.rs", "src", "Package.swift", "Sources"] {
            let path = top.join(name);
            if path.is_dir() {
                folders.push(path);
            } else if path.is_file() {
                files.insert(path);
            }
        }
    }
    let mut seen = BTreeSet::new();
    let mut apps = BTreeMap::new();
    while let Some(dir) = folders.pop() {
        if !seen.insert(dir.clone()) {
            continue;
        }
        for path in entries(&dir)? {
            // Git names a submodule, and a link to a folder, as one entry.
            let Ok(target) = path.canonicalize() else {
                continue;
            };
            let up = target != path && path.starts_with(&target);
            // Cargo ignores the lock file of a dependency.
            if up || path.ends_with("Cargo.lock") {
                continue;
            }
            let mut within = target.ancestors().skip(1).take_while(|d| *d != top);
            if target.starts_with(top)
                && within.any(|d| *apps.entry(d.to_owned()).or_insert_with(|| holds_app(d)))
            {
                continue;
            }
            if target.is_dir() {
                folders.push(target);
            } else {
                files.insert(target);
            }
        }
    }
    Ok(())
}

fn entries(dir: &Path) -> Result<Vec<PathBuf>, String> {
    if !dir.ancestors().any(|p| p.join(".git").exists()) {
        let list = fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let paths = list.map(|entry| entry.map(|e| e.path()).map_err(|e| e.to_string()));
        return Ok(paths
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .filter(|path| !generated(path))
            .collect());
    }
    let mut git = std::process::Command::new("git");
    git.current_dir(dir).args(["ls-files", "-z", "--", "."]);
    // A Git hook sets these for another folder.
    for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_PREFIX"] {
        git.env_remove(name);
    }
    let out = git.output().map_err(|e| format!("git ls-files: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    let names = std::str::from_utf8(&out.stdout).map_err(|e| e.to_string())?;
    let paths: Vec<_> = names.split_terminator('\0').map(|n| dir.join(n)).collect();
    // A clone without these would publish an update that no installed app accepts.
    for path in &paths {
        if fs::symlink_metadata(path).is_err() {
            return Err(format!(
                "{} is in Git and not on disk. Restore it, or remove it with git rm.",
                path.display()
            ));
        }
        if path != dir && fs::read_dir(path).is_ok_and(|mut list| list.next().is_none()) {
            return Err(format!(
                "{} is empty. Run git submodule update --init --recursive.",
                path.display()
            ));
        }
    }
    Ok(paths)
}

fn generated(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| matches!(n, "target" | ".git" | ".build" | ".exact" | ".DS_Store"))
}

/// Adds the crates that the crate in `dir` names by path, itself or through its workspace.
fn crates(
    dir: &Path,
    pending: &mut Vec<PathBuf>,
    files: &mut BTreeSet<PathBuf>,
) -> Result<(), String> {
    let read = |path: &Path| -> Result<toml::Table, String> {
        let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        text.parse().map_err(|e| format!("{}: {e}", path.display()))
    };
    let table = read(&dir.join("Cargo.toml"))?;
    let targets = table.get("target").and_then(|v| v.as_table());
    let tables = targets.into_iter().flat_map(|t| t.values());
    let mut shared = None;
    // Cargo does not build the dev-dependencies of a dependency.
    for deps in tables
        .filter_map(|v| v.as_table())
        .chain([&table])
        .flat_map(|t| [t.get("dependencies"), t.get("build-dependencies")])
        .filter_map(|v| v?.as_table())
    {
        for (name, dep) in deps {
            if let Some(path) = dep.get("path").and_then(|v| v.as_str()) {
                pending.push(dir.join(path));
            } else if dep.get("workspace").is_some() {
                if shared.is_none() {
                    shared = Some(workspace(dir, &table, &read)?);
                }
                let Some((root, table)) = shared.as_ref().unwrap() else {
                    continue;
                };
                files.insert(root.join("Cargo.toml"));
                let path = table
                    .get("workspace")
                    .and_then(|w| w.get("dependencies")?.get(name)?.get("path")?.as_str());
                pending.extend(path.map(|path| root.join(path)));
            }
        }
    }
    Ok(())
}

fn workspace(
    dir: &Path,
    table: &toml::Table,
    read: &dyn Fn(&Path) -> Result<toml::Table, String>,
) -> Result<Option<(PathBuf, toml::Table)>, String> {
    let named = table
        .get("package")
        .and_then(|p| p.get("workspace")?.as_str())
        .map(|path| dir.join(path).canonicalize())
        .transpose()
        .map_err(|e| e.to_string())?;
    for root in named.as_deref().unwrap_or(dir).ancestors() {
        let file = root.join("Cargo.toml");
        if file.is_file() {
            let table = read(&file)?;
            if table.contains_key("workspace") {
                return Ok(Some((root.to_owned(), table)));
            }
        }
    }
    Ok(None)
}

pub(super) fn manifest(folder: &Path) -> Result<serde_json::Value, String> {
    let path = code_config::manifest_path(folder);
    match fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(serde_json::Value::Null),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

fn explicit(folder: &Path, manifest: &serde_json::Value) -> Result<BTreeSet<PathBuf>, String> {
    let mut inputs = BTreeSet::new();
    let file = code_config::manifest_path(folder);
    let error = |why: String| format!("{}: code.inputs: {why}", file.display());
    if let Some(list) = manifest.pointer("/code/inputs") {
        let root = providers::module_folder(folder).unwrap_or(folder);
        let names: Vec<String> = serde_json::from_value(list.clone())
            .map_err(|_| error("expected a list of relative paths".into()))?;
        for name in names {
            if name.is_empty() || Path::new(&name).is_absolute() {
                return Err(error(format!("expected a relative path, found {name:?}")));
            }
            let path = root.join(&name);
            inputs.insert(
                path.canonicalize()
                    .map_err(|e| error(format!("{name}: {e}")))?,
            );
        }
    }
    Ok(inputs)
}

pub(super) fn validate(folder: &Path) -> Result<(), String> {
    explicit(folder, &manifest(folder)?).map(drop)
}

fn declared(
    folder: &Path,
    lang: Language,
    target: &str,
    files: &mut BTreeSet<PathBuf>,
) -> Result<BTreeSet<PathBuf>, String> {
    let mut inputs = BTreeSet::new();
    let mut local = Vec::new();
    match lang {
        Language::Rust => {
            source::rust(folder, files);
            for path in cargo_toml::load(folder)?.files {
                if path.ends_with("Cargo.toml") && path.parent() != Some(folder) {
                    local.push(path.parent().unwrap().to_owned());
                }
            }
        }
        Language::Swift => {
            let cfg = swift_pkg::load_swift_config(folder, target)?;
            inputs.extend(cfg.sources);
            inputs.extend(cfg.archives);
            inputs.extend(cfg.watch);
            for dep in cfg.packages {
                if let swift_pkg::SwiftPackageDep::Local { path, .. } = dep {
                    local.push(path);
                }
            }
        }
        Language::Kotlin => {
            let cfg = kotlin_maven::load_kotlin_config(folder, target)?;
            inputs.extend(cfg.sources);
            inputs.extend(cfg.local_jars);
            inputs.extend(cfg.watch);
            for binding in cfg.cinterop {
                inputs.extend(binding.def_file);
                inputs.extend(binding.sources);
            }
        }
        _ => {
            let cfg = code_config::load(folder, lang.id(), target)?;
            if matches!(lang, Language::C | Language::Cpp | Language::Zig) {
                source::native(folder, lang, &cfg, files);
            }
            inputs.extend(cfg.sources);
            let repo = source::repository(folder);
            inputs.extend(cfg.includes.into_iter().filter(|dir| dir.starts_with(repo)));
            for dep in cfg.libraries {
                if let LibraryDep::Archive(path) | LibraryDep::Named { path, .. } = dep {
                    inputs.insert(path);
                }
            }
        }
    }
    packages(local, lang, files)?;
    inputs.remove(&code_config::manifest_path(folder));
    Ok(inputs)
}

fn source(path: &Path, lang: Language) -> bool {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    let ext = path
        .extension()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    let native = crate::code_text::extensions(Language::Cpp).contains(&ext)
        || matches!(
            ext,
            "hh" | "hxx" | "h++" | "cxx" | "inl" | "inc" | "modulemap"
        );
    crate::code_text::extensions(lang).contains(&ext)
        || match lang {
            Language::Rust => matches!(name, "Cargo.toml" | "Cargo.lock"),
            Language::Swift => native || name == "Package.resolved" || matches!(ext, "m" | "mm"),
            Language::Kotlin => matches!(name, "kotlin.lock.json" | "AndroidManifest.xml"),
            Language::C | Language::Cpp | Language::Zig => native,
            _ => false,
        }
}

// Search only for code beside the entry. A declared directory can include data.
fn collect(
    path: &Path,
    lang: Language,
    recursive: bool,
    data: bool,
    files: &mut BTreeSet<PathBuf>,
) -> Result<(), String> {
    for item in fs::read_dir(path).map_err(|e| format!("{}: {e}", path.display()))? {
        let entry = item.map_err(|e| e.to_string())?;
        let file = entry.path();
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        if kind.is_dir() {
            if recursive && !generated(&file) {
                collect(&file, lang, true, data, files)?;
            }
        } else if data && !generated(&file) || source(&file, lang) {
            if kind.is_file() {
                files.insert(file);
            } else if kind.is_symlink() && file.is_file() {
                files.insert(
                    file.canonicalize()
                        .map_err(|e| format!("{}: {e}", file.display()))?,
                );
            }
        }
    }
    Ok(())
}

fn selected(
    folder: &Path,
    lang: Language,
    target: &str,
    manifest: &serde_json::Value,
) -> Result<BTreeSet<PathBuf>, String> {
    let folder = folder.canonicalize().map_err(|e| e.to_string())?;
    let mut files = BTreeSet::new();
    collect(&folder, lang, false, false, &mut files)?;
    for (paths, data) in [
        (declared(&folder, lang, target, &mut files)?, false),
        (explicit(&folder, manifest)?, true),
    ] {
        for path in paths {
            let path = path
                .canonicalize()
                .map_err(|e| format!("{}: {e}", path.display()))?;
            if path.is_dir() {
                collect(&path, lang, true, data, &mut files)?;
            } else {
                files.insert(path);
            }
        }
    }
    Ok(files)
}

pub(super) fn files(
    folder: &Path,
    lang: Language,
    host: Host,
    manifest: &serde_json::Value,
) -> Result<BTreeMap<String, PathBuf>, String> {
    let root = providers::module_folder(folder)
        .unwrap_or(folder)
        .canonicalize()
        .map_err(|e| e.to_string())?;
    Ok(selected(folder, lang, config_target(host), manifest)?
        .into_iter()
        .map(|p| (display_rel(&root, &p), p))
        .collect())
}

pub(crate) fn check(
    pkg: &crate::Package<'_>,
    source: &Path,
    lang: Language,
    files: &[PathBuf],
) -> Result<(), String> {
    let folder = source.parent().unwrap();
    let root = providers::module_folder(folder)
        .unwrap_or(folder)
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let selected = selected(folder, lang, pkg.target, &manifest(folder)?)?;
    let mut supplied = vec![pkg.work.to_owned()];
    for dir in [
        "modules/registry",
        "modules/packages",
        "app-library/sdk",
        "app-library/slab",
        "app-library/abi",
        "app-library/c",
        "app-library/cpp",
        "app-library/swift",
        "app-library/kotlin",
        "app-library/zig",
        "app-library/blood",
        "app-library/laser",
    ] {
        supplied.push(pkg.root.join(dir));
    }
    if lang == Language::Rust {
        // The generated screenshot provider uses exact-fs and exact-grants.
        supplied.extend([pkg.root.join("fs"), pkg.root.join("grants")]);
        if let Some(home) = std::env::var_os("CARGO_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::home_dir().map(|p| p.join(".cargo")))
        {
            supplied.extend([home.join("registry/src"), home.join("git/checkouts")]);
        }
    }
    let supplied: Vec<_> = supplied
        .iter()
        .filter_map(|p| p.canonicalize().ok())
        .collect();
    let config = code_config::manifest_path(folder);
    // Other drivers append the manifest and Contract files for live reload.
    // Cargo only lists them when the author embeds their bytes.
    let mut watched = BTreeSet::new();
    if lang != Language::Rust {
        watched.extend(config.canonicalize().ok());
        if let Some(plans) = pkg.plans {
            watched.extend(
                plans
                    .contract_files
                    .iter()
                    .filter_map(|p| p.canonicalize().ok()),
            );
        }
    }
    let repo = source::repository(&root);
    for file in files {
        let Ok(path) = file.canonicalize() else {
            continue;
        };
        if selected.contains(&path)
            || watched.contains(&path)
            || (matches!(lang, Language::C | Language::Cpp) && !path.starts_with(repo))
            || crate::is_system_path(&path)
            || supplied.iter().any(|p| path.starts_with(p))
        {
            continue;
        }
        let name = display_rel(&root, &path);
        let line = serde_json::json!({"code":{"inputs":[name]}});
        // A local package counts by the files that Git tracks.
        let package =
            |dir: &Path| dir.join("Cargo.toml").exists() || dir.join("Package.swift").exists();
        let git = if matches!(lang, Language::Rust | Language::Swift)
            && repo.join(".git").exists()
            && path
                .ancestors()
                .skip(1)
                .take_while(|d| *d != root)
                .any(package)
        {
            "Add the file to Git, or add"
        } else {
            "Add"
        };
        return Err(format!(
            "{} reads undeclared input {name}. {git} {line} to {}.",
            source.display(),
            config.display()
        ));
    }
    Ok(())
}
