//! Cargo workspaces and local crate inputs used by host builds.
use super::*;
use toml::{Table, Value as Toml};

pub mod build;

/// The folders of the local crates that the package with `manifest` in `dir` builds. `files`
/// gets the manifest of each workspace that one inherits from.
pub fn crates(
    dir: &Path,
    manifest: &str,
    files: &mut BTreeSet<PathBuf>,
) -> Result<BTreeSet<PathBuf>, String> {
    let mut manifest: Table = toml::from_str(manifest).map_err(|e| e.to_string())?;
    let mut found = BTreeSet::new();
    let mut next = local_crates(dir, &mut manifest, files, false)?;
    while let Some((dir, _)) = next.pop() {
        let dir = absolute(&dir)?;
        if found.insert(dir.clone()) {
            let mut manifest = read(&dir.join("Cargo.toml"))?;
            next.extend(taken_crates(&dir, &mut manifest, files, false)?);
        }
    }
    Ok(found)
}

/// The files and folders that can repair a build of the crates in `next`: the folder of each and of
/// each local crate that it takes, and the manifests of their workspaces. The walk goes on past a
/// crate that is missing or whose manifest cannot be read.
pub fn repairs(mut next: Vec<PathBuf>) -> BTreeSet<PathBuf> {
    let mut found = BTreeSet::new();
    while let Some(dir) = next.pop() {
        let Ok(dir) = absolute(&dir) else {
            found.insert(dir);
            continue;
        };
        if !found.insert(dir.clone()) {
            continue;
        }
        let taken = read(&dir.join("Cargo.toml"))
            .and_then(|mut manifest| taken_crates(&dir, &mut manifest, &mut found, false));
        match taken {
            Ok(crates) => next.extend(crates.into_iter().map(|(dir, _)| dir)),
            // The manifest that cannot be read can be that of the workspace.
            Err(_) => {
                let above = dir.ancestors().skip(1).map(|dir| dir.join("Cargo.toml"));
                found.extend(above.filter(|manifest| manifest.is_file()));
            }
        }
    }
    found
}

/// The folder whose `Cargo.lock` pins what the package in `dir` uses.
pub fn lock_folder(dir: &Path) -> Result<PathBuf, String> {
    let dir = absolute(dir)?;
    let manifest = read(&dir.join("Cargo.toml"))?;
    Ok(workspace(&dir, &manifest)?.map_or(dir, |(root, _)| root))
}

/// The folder that the crate in `dir` gives for its dependency `name`, itself or through its
/// workspace. It is the path that Cargo knows the crate by: without `..`, and with the links that
/// the manifest names. The folder can be missing.
pub fn dependency(dir: &Path, name: &str) -> Result<Option<PathBuf>, String> {
    let dir = absolute(dir)?;
    let manifest = read(&dir.join("Cargo.toml"))?;
    let entry = |table: &Table| table.get("dependencies")?.get(name).cloned();
    let (mut base, mut found) = (dir.clone(), entry(&manifest));
    if found.as_ref().is_some_and(inherits) {
        let (root, shared) = workspace(&dir, &manifest)?.unwrap_or_default();
        (base, found) = (root, entry(&shared));
    }
    let path = found.as_ref().and_then(|entry| entry.get("path")?.as_str());
    Ok(path.map(|path| {
        let mut folder = PathBuf::new();
        for step in base.join(path).components() {
            match step {
                std::path::Component::ParentDir => drop(folder.pop()),
                step => folder.push(step),
            }
        }
        folder
    }))
}

/// The configuration and toolchain files that apply when Cargo runs in `dir`, up to those of the
/// folder `top` above it. Of two configuration files, Cargo prefers the first.
pub fn settings(dir: &Path, top: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    let mut toolchains = Vec::new();
    for folder in dir.ancestors() {
        for name in [".cargo/config.toml", ".cargo/config"] {
            configuration(&folder.join(name), &mut files)?;
        }
        toolchains.extend(TOOLCHAINS.map(|name| folder.join(name)));
        if folder == top {
            break;
        }
    }
    files.extend(toolchains.into_iter().filter(|file| file.is_file()));
    Ok(files)
}

/// The names of the file that chooses a toolchain for its folder.
pub const TOOLCHAINS: [&str; 2] = ["rust-toolchain.toml", "rust-toolchain"];

/// Add Cargo's configuration `file` and each file that it includes, in the order in which Cargo
/// prefers them. Cargo reports a missing one.
pub fn configuration(file: &Path, files: &mut Vec<PathBuf>) -> Result<(), String> {
    let (Some(folder), Some(name), true) = (file.parent(), file.file_name(), file.is_file()) else {
        return Ok(());
    };
    let folder = absolute(folder)?;
    let file = folder.join(name);
    if files.contains(&file) {
        return Ok(());
    }
    let settings = read(&file)?;
    files.push(file);
    let includes = settings.get("include").and_then(Toml::as_array);
    for include in includes.into_iter().flatten().rev() {
        if let Some(path) = include.get("path").unwrap_or(include).as_str() {
            configuration(&folder.join(path), files)?;
        }
    }
    Ok(())
}

fn read(file: &Path) -> Result<Table, String> {
    fs::read_to_string(file)
        .map_err(|e| e.to_string())
        .and_then(|text| toml::from_str(&text).map_err(|e| e.to_string()))
        .map_err(|e| format!("{}: {e}", file.display()))
}

/// The tables of `manifest` that can name a local crate, each with its kind. Cargo also takes an
/// underscore in a kind.
fn dependencies(manifest: &mut Table) -> Vec<(String, &mut Table)> {
    let mut found = Vec::new();
    for (key, table) in tables(manifest) {
        let kind = key.replace('_', "-");
        match kind.as_str() {
            "dependencies" | "build-dependencies" | "dev-dependencies" => found.push((kind, table)),
            "target" => found.extend(tables(table).flat_map(|(_, table)| dependencies(table))),
            "patch" => found.extend(tables(table).map(|(_, table)| (kind.clone(), table))),
            "workspace" => {
                let shared = tables(table).filter(|(key, _)| *key == "dependencies");
                found.extend(shared.map(|(_, table)| (kind.clone(), table)));
            }
            _ => {}
        }
    }
    found
}

fn tables(table: &mut Table) -> impl Iterator<Item = (&String, &mut Table)> {
    let entries = table.iter_mut();
    entries.filter_map(|(key, value)| Some((key, value.as_table_mut()?)))
}

/// The folders of the crates that the crate in `dir` names, each with whether its code can run in
/// the build: for a build script, for a crate that `runs` there or in place of a downloaded one.
fn local_crates(
    dir: &Path,
    manifest: &mut Table,
    files: &mut BTreeSet<PathBuf>,
    runs: bool,
) -> Result<Vec<(PathBuf, bool)>, String> {
    let (root, shared) = if inherits(&Toml::Table(manifest.clone())) {
        let (root, shared) = workspace(dir, manifest)?.ok_or_else(|| {
            format!(
                "{}/Cargo.toml inherits from a workspace that is not above it",
                dir.display()
            )
        })?;
        files.insert(root.join("Cargo.toml"));
        (root, shared)
    } else {
        (dir.to_owned(), Table::new())
    };
    let mut found = Vec::new();
    for (kind, table) in dependencies(manifest) {
        let runs = match kind.as_str() {
            // A crate that a workspace shares counts where another one takes it.
            "workspace" => continue,
            "dependencies" | "dev-dependencies" => runs,
            _ => true,
        };
        for (name, entry) in table.iter() {
            let optional = entry.get("optional").and_then(Toml::as_bool) == Some(true);
            let (base, entry) = match entry.get("workspace") {
                Some(_) => match shared.get("dependencies").and_then(|d| d.get(name)) {
                    Some(entry) => (root.as_path(), entry),
                    None => continue,
                },
                None => (dir, entry),
            };
            if let Some(path) = entry.get("path").and_then(Toml::as_str) {
                let dir = base.join(path);
                // An optional crate can be absent while no feature takes it.
                if !optional || dir.join("Cargo.toml").exists() {
                    found.push((dir, runs));
                }
            }
        }
    }
    Ok(found)
}

/// The local crates of a crate that another one takes. Cargo does not read its patches then, nor
/// what its own tests use.
fn taken_crates(
    dir: &Path,
    manifest: &mut Table,
    files: &mut BTreeSet<PathBuf>,
    runs: bool,
) -> Result<Vec<(PathBuf, bool)>, String> {
    for (kind, table) in dependencies(manifest) {
        if ["patch", "dev-dependencies"].contains(&kind.as_str()) {
            table.clear();
        }
    }
    local_crates(dir, manifest, files, runs)
}

/// The folder and `[workspace]` table of the workspace that the crate in `dir` belongs to.
fn workspace(dir: &Path, manifest: &Table) -> Result<Option<(PathBuf, Table)>, String> {
    let shared = |manifest: &Table| manifest.get("workspace").and_then(Toml::as_table).cloned();
    if let Some(table) = shared(manifest) {
        return Ok(Some((dir.to_owned(), table)));
    }
    let named = manifest
        .get("package")
        .and_then(|p| p.get("workspace"))
        .and_then(Toml::as_str)
        .map(|path| (dir.join(path), true));
    let above = dir.ancestors().skip(1).map(|path| (path.to_owned(), false));
    for (root, named) in named.into_iter().chain(above) {
        let manifest = root.join("Cargo.toml");
        if manifest.exists() {
            if let Some(table) = shared(&read(&manifest)?) {
                let lists = |key| {
                    let paths = table.get(key).and_then(Toml::as_array);
                    let mut paths = paths.into_iter().flatten().filter_map(Toml::as_str);
                    paths.any(|path| dir.starts_with(root.join(path)))
                };
                if named || !lists("exclude") || lists("members") {
                    return Ok(Some((absolute(&root)?, table)));
                }
            }
        }
    }
    Ok(None)
}

/// Whether a manifest, or a part of one, takes a value from its workspace.
pub fn inherits(value: &Toml) -> bool {
    match value {
        Toml::Table(table) => {
            table.get("workspace").and_then(Toml::as_bool) == Some(true)
                || table.values().any(inherits)
        }
        _ => false,
    }
}

fn absolute(path: &Path) -> Result<PathBuf, String> {
    // Cargo and the linker on Windows take the plain form of a path.
    dunce::canonicalize(path).map_err(|e| format!("{}: {e}", path.display()))
}
