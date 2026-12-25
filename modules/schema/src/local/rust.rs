//! A provider written in Rust beside the platform folders (LLP 1172.008.003 D3).
use super::*;
use toml::{Table, Value as Toml};

const FOLDER: &str = "rust";
/// The file that a host selects when the package has none in the host's own folder.
pub const ENTRY: &str = "rust/lib.rs";

/// Whether `schema` selected the Rust provider for `target`.
pub fn selected(schema: &ModuleSchema, target: Target) -> bool {
    schema
        .slices
        .iter()
        .filter_map(|slice| slice.adapter_sources(target))
        .flatten()
        .any(|path| path == ENTRY)
}

/// Every file that decides what the provider under `root` compiles to: its folder, each crate
/// that it reaches by `path`, Cargo's configuration and the toolchain file. `Cargo.lock` pins the
/// other crates. The list also has the links among them and each folder where any new file would
/// join them.
pub fn inputs(root: &Path) -> Result<BTreeSet<PathBuf>, String> {
    let mut files = BTreeSet::new();
    if !root.join(ENTRY).try_exists().map_err(|e| e.to_string())? {
        return Ok(files);
    }
    let dir = absolute(&child(root, FOLDER)?)?;
    tree(&dir, &mut files, 0, &foreign)?;
    let mut crates = Vec::new();
    if let Some(mut manifest) = provider_manifest(&dir)? {
        files.insert(child(&dir, "Cargo.lock").map_err(|_| {
            format!(
                "{0}/Cargo.toml needs a lock. Run cargo generate-lockfile --manifest-path {0}/Cargo.toml",
                dir.display()
            )
        })?);
        // With Cargo's first resolver, a crate that only the provider's own tests use can turn on
        // features of the others.
        crates = local_crates(&dir, &mut manifest, &mut files, false)?;
    }
    let mut seen = BTreeSet::new();
    while let Some((next, runs)) = crates.pop() {
        let dir = absolute(&next)?;
        if !seen.insert((dir.clone(), runs)) {
            continue;
        }
        let mut manifest = read(&dir.join("Cargo.toml"))?;
        let lib = manifest.get("lib").map(Toml::to_string);
        // Cargo takes `proc-macro` as a key or as a crate type, also with an underscore.
        let runs = runs || lib.is_some_and(|lib| lib.replace('_', "-").contains("proc-macro"));
        let skip: Skip = if runs || scripted(&dir, &manifest) {
            &generated
        } else {
            &uncompiled
        };
        tree(&dir, &mut files, 0, skip)?;
        // Cargo reads these of the provider alone.
        for (kind, table) in dependencies(&mut manifest) {
            if ["patch", "dev-dependencies"].contains(&kind.as_str()) {
                table.clear();
            }
        }
        crates.extend(local_crates(&dir, &mut manifest, &mut files, runs)?);
    }
    // Cargo runs in the provider's folder, where these files of each folder above it apply too.
    let home = home(&dir, &files)?;
    let mut settings = BTreeSet::new();
    for folder in dir.ancestors() {
        for name in [".cargo/config.toml", ".cargo/config"] {
            configuration(&folder.join(name), &mut settings)?;
        }
        let toolchain = ["rust-toolchain.toml", "rust-toolchain"].map(|name| folder.join(name));
        files.extend(toolchain.into_iter().filter(|file| file.is_file()));
        if folder == home {
            break;
        }
    }
    files.extend(settings);
    Ok(files)
}

/// Add Cargo's configuration `file` and each file that it includes. Cargo reports a missing one.
fn configuration(file: &Path, files: &mut BTreeSet<PathBuf>) -> Result<(), String> {
    let (Some(folder), Some(name), true) = (file.parent(), file.file_name(), file.is_file()) else {
        return Ok(());
    };
    let folder = absolute(folder)?;
    let settings = read(&folder.join(name))?;
    if !files.insert(folder.join(name)) {
        return Ok(());
    }
    let includes = settings.get("include").and_then(Toml::as_array);
    for include in includes.into_iter().flatten() {
        if let Some(path) = include.get("path").unwrap_or(include).as_str() {
            configuration(&folder.join(path), files)?;
        }
    }
    Ok(())
}

/// What a build script reads when it names `path`: the file, or the folder and all it holds. Only
/// the build has files `inside` its own folders, so leave out nothing there.
pub fn named(path: &Path, inside: impl Fn(&Path) -> bool) -> Result<BTreeSet<PathBuf>, String> {
    let mut files = BTreeSet::new();
    if path.is_dir() {
        let skip = |path: &Path, name: &str, depth| generated(path, name, depth) && !inside(path);
        tree(path, &mut files, 0, &skip)?;
    } else {
        files.insert(path.to_owned());
    }
    Ok(files)
}

/// Whether the release would leave out what appears at `path` later. A Mac ignores case.
pub fn left_out(path: &Path) -> bool {
    let mut missing = path.ancestors().take_while(|path| !path.exists());
    missing.any(|path| {
        let name = path.file_name().unwrap_or_default();
        let mut same = KEPT.iter().filter(|kept| name.eq_ignore_ascii_case(kept));
        same.any(|kept| generated(path, kept, 0))
    })
}

/// The nearest folder that holds the app and the crates in the `inputs` of its provider in `dir`.
/// What is above it belongs to the computer.
pub fn home(dir: &Path, inputs: &BTreeSet<PathBuf>) -> Result<PathBuf, String> {
    absolute(dir)?
        .ancestors()
        .skip(3)
        .find(|folder| {
            let mut manifests = inputs.iter().filter(|file| file.ends_with("Cargo.toml"));
            manifests.all(|file| file.starts_with(folder))
        })
        .map(Path::to_owned)
        .ok_or_else(|| format!("{} and its crates share no folder", dir.display()))
}

/// The manifest that builds the provider in `dir` from another folder, as the static library
/// `name` whose root is `entry.rs`. The package and its dependencies keep the names in the lock.
/// Each local crate gets its real path, so Cargo reports its files without a link above them.
pub fn staged_manifest(dir: &Path, name: &str) -> Result<String, String> {
    let mut manifest = provider_manifest(dir)?.unwrap_or_else(|| {
        toml::toml! {
            [package]
            name = "provider"
            version = "0.0.0"
            edition = "2021"
        }
    });
    for targets in ["bin", "bench", "example", "test"] {
        manifest.remove(targets);
    }
    for (_, table) in dependencies(&mut manifest) {
        for (_, entry) in table.iter_mut() {
            if let Some(path) = entry.get_mut("path") {
                let named = dir.join(path.as_str().ok_or("a dependency's path is a string")?);
                // Cargo reports an absent crate that it needs.
                let place = named.canonicalize().unwrap_or(named);
                *path = Toml::String(utf8(&place)?.into());
            }
        }
    }
    manifest.insert(
        "lib".into(),
        Toml::Table(toml::toml! {
            name = name
            path = "entry.rs"
            crate-type = ["staticlib"]
        }),
    );
    let workspace = manifest
        .entry("workspace")
        .or_insert_with(|| Toml::Table(Table::new()));
    if let Some(table) = workspace.as_table_mut() {
        for packages in ["members", "default-members", "exclude"] {
            table.remove(packages);
        }
    }
    toml::to_string(&manifest).map_err(|e| e.to_string())
}

fn read(file: &Path) -> Result<Table, String> {
    fs::read_to_string(file)
        .map_err(|e| e.to_string())
        .and_then(|text| toml::from_str(&text).map_err(|e| e.to_string()))
        .map_err(|e| format!("{}: {e}", file.display()))
}

/// The provider's own manifest. The build moves it, so it cannot depend on where it was.
fn provider_manifest(dir: &Path) -> Result<Option<Table>, String> {
    if !dir.join("Cargo.toml").exists() {
        return Ok(None);
    }
    let manifest = read(&child(dir, "Cargo.toml")?)?;
    let package = manifest.get("package").and_then(Toml::as_table);
    let refusal = if package.is_none() {
        "needs a [package]"
    } else if package.is_some_and(|p| p.contains_key("workspace"))
        || (!manifest.contains_key("workspace") && inherits(&Toml::Table(manifest.clone())))
    {
        "cannot inherit from a workspace. Write the value here"
    } else if scripted(dir, &manifest) {
        "cannot run a build script. Move it to a crate that this one depends on"
    } else {
        return Ok(Some(manifest));
    };
    Err(format!("{}/Cargo.toml {refusal}", dir.display()))
}

/// Whether the crate in `dir` has a build script.
fn scripted(dir: &Path, manifest: &Table) -> bool {
    match manifest.get("package").and_then(|p| p.get("build")) {
        Some(script) => script.as_bool() != Some(false),
        None => dir.join("build.rs").exists(),
    }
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
        let (root, shared) = workspace(dir, manifest)?;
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

/// The folder and `[workspace]` table that the crate in `dir` inherits from.
fn workspace(dir: &Path, manifest: &Table) -> Result<(PathBuf, Table), String> {
    let shared = |manifest: &Table| manifest.get("workspace").and_then(Toml::as_table).cloned();
    if let Some(table) = shared(manifest) {
        return Ok((dir.to_owned(), table));
    }
    let named = manifest
        .get("package")
        .and_then(|p| p.get("workspace"))
        .and_then(Toml::as_str)
        .map(|path| dir.join(path));
    let above = dir.ancestors().skip(1).map(Path::to_owned);
    for root in named.into_iter().chain(above) {
        let manifest = root.join("Cargo.toml");
        if manifest.exists() {
            if let Some(table) = shared(&read(&manifest)?) {
                return Ok((absolute(&root)?, table));
            }
        }
    }
    Err(format!(
        "{}/Cargo.toml inherits from a workspace that is not above it",
        dir.display()
    ))
}

fn inherits(value: &Toml) -> bool {
    match value {
        Toml::Table(table) => {
            table.get("workspace").and_then(Toml::as_bool) == Some(true)
                || table.values().any(inherits)
        }
        _ => false,
    }
}

/// Whether a walk leaves out `path`, which is `depth` folders below its start.
type Skip<'a> = &'a dyn Fn(&Path, &str, u8) -> bool;

/// What no crate compiles in its folder: hidden files, another package, and the lock, which
/// counts for the provider alone.
fn foreign(path: &Path, name: &str, depth: u8) -> bool {
    (name.starts_with('.') && name != ".cargo")
        || generated(path, name, depth)
        || (name == "Cargo.lock" && path.with_file_name("Cargo.toml").exists())
        || path.join("Cargo.toml").exists()
}

/// What a local crate does not compile: also the targets that only its own tests build.
fn uncompiled(path: &Path, name: &str, depth: u8) -> bool {
    foreign(path, name, depth) || matches!((depth, name), (0, "tests" | "benches" | "examples"))
}

/// What Git, Finder, Exact and Cargo keep in a folder.
const KEPT: [&str; 5] = [".git", ".DS_Store", ".exact", ".exact3", "target"];

/// Whether `path` is in `KEPT`. Only a folder with a manifest has Cargo's.
fn generated(path: &Path, name: &str, _: u8) -> bool {
    KEPT.contains(&name) && (name != "target" || path.with_file_name("Cargo.toml").exists())
}

/// Add the files and links under `dir` but those that `skip` leaves out, and each folder where it
/// would take a new file whatever its name is.
fn tree(dir: &Path, files: &mut BTreeSet<PathBuf>, depth: u8, skip: Skip) -> Result<(), String> {
    if depth >= 64 {
        return Err(format!("{} is too deep", dir.display()));
    }
    // A walk that leaves out files by their names leaves out hidden ones.
    if dir.is_symlink() || !skip(&dir.join(".new"), ".new", depth) {
        files.insert(dir.to_owned());
    }
    for entry in dir
        .read_dir()
        .map_err(|e| format!("{}: {e}", dir.display()))?
    {
        let path = entry.map_err(|e| e.to_string())?.path();
        let name = utf8(&path)?.rsplit(['/', '\\']).next().unwrap_or_default();
        if skip(&path, name, depth) {
            continue;
        }
        if path.is_dir() {
            tree(&path, files, depth + 1, skip)?;
        } else {
            files.insert(path);
        }
    }
    Ok(())
}

fn absolute(path: &Path) -> Result<PathBuf, String> {
    path.canonicalize()
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn utf8(path: &Path) -> Result<&str, String> {
    path.to_str()
        .ok_or_else(|| format!("{} is not UTF-8", path.display()))
}
