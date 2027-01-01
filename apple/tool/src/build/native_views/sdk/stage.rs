//! Copy a Swift library and the app's packages that it uses for a simulator build. The copies are
//! then all that the build can read of the app, and the executable can be kept until one changes.
use super::{entries, Graph};
use crate::strings;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Settings that name no file. The digest of the manifest has their values.
const SETTINGS: [&str; 8] = [
    "define",
    "defaultIsolation",
    "enableExperimentalFeature",
    "enableUpcomingFeature",
    "interoperabilityMode",
    "linkedFramework",
    "linkedLibrary",
    "swiftLanguageMode",
];

const C_FAMILY: [&str; 10] = ["c", "cc", "cpp", "cxx", "h", "hh", "hpp", "hxx", "m", "mm"];

pub(in crate::build::native_views) fn captures_source_location(text: &str) -> bool {
    text.contains("#file") || text.contains("#sourceLocation")
}

fn empty(value: &Value) -> bool {
    value.is_null() || value.as_array().is_some_and(Vec::is_empty)
}

/// Whether a path of a manifest stays in the folder that it starts from.
fn below(path: &str) -> bool {
    let mut parts = Path::new(path).components();
    parts.all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
}

/// A digest of an evaluated manifest, or why its package cannot move. SwiftPM reports the root
/// directory in `packageKind`. All other fields, such as deployment requirements, participate.
fn library_manifest(mut manifest: Value, name: Option<&str>) -> Result<String, String> {
    let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
    let products = list(&manifest["products"]);
    if let Some(name) = name {
        reject_if!(products.len() != 1 || products[0]["name"] != name =>
            "{name} is not its only product");
    }
    for product in products {
        let kind = &product["type"]["library"][0];
        reject_if!(!empty(&product["settings"]) || (kind != "automatic" && kind != "static") =>
            "product {} is not a plain static library", product["name"]);
    }
    for target in list(&manifest["targets"]) {
        let name = &target["name"];
        reject_if!(!matches!(target["type"].as_str(), Some("regular" | "test" | "macro")) =>
            "target {name} has the type {}", target["type"]);
        for (key, what) in [
            ("resources", "resources"),
            ("exclude", "exclusions"),
            ("pluginUsages", "a build plugin"),
            ("path", "a path of its own"),
            ("sources", "a list of its sources"),
        ] {
            reject_if!(!empty(&target[key]) => "target {name} has {what}");
        }
        let headers = target["publicHeadersPath"].as_str();
        reject_if!(!headers.is_none_or(below) => "target {name} has headers outside its folder");
        for setting in list(&target["settings"]) {
            let kinds = setting["kind"].as_object();
            let kinds =
                kinds.ok_or_else(|| format!("target {name} has a setting without a kind"))?;
            for (kind, value) in kinds {
                let inside =
                    || kind == "headerSearchPath" && value["_0"].as_str().is_some_and(below);
                reject_if!(!SETTINGS.contains(&kind.as_str()) && !inside() =>
                    "target {name} has the setting {kind}");
            }
        }
    }
    if let Some(fields) = manifest.as_object_mut() {
        fields.remove("packageKind");
    }
    Ok(sha256(&manifest))
}

fn sha256(value: &impl serde::Serialize) -> String {
    let bytes = serde_json::to_vec(value).expect("JSON values and paths of a manifest");
    exact_apple_stamp::host_manifest::sha256_hex(&bytes)
}

/// The folders below `root` of the packages at paths, which the manifest then names without
/// `root`. The builder checks out the other packages for each link, so their revisions in the
/// lock name every source.
fn local_packages(manifest: &mut Value, root: &Path, lock: &Path) -> Result<Vec<PathBuf>, String> {
    let mut folders = Vec::new();
    for dependency in manifest["dependencies"]
        .as_array_mut()
        .into_iter()
        .flatten()
    {
        if dependency.get("sourceControl").is_some() {
            let lock = fs::read(lock).ok();
            let lock = lock.and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
            let pins = lock.as_ref().and_then(|lock| lock["pins"].as_array());
            let pinned = |pins: &Vec<Value>| {
                let mut pins = pins.iter();
                pins.all(|pin| pin["state"]["revision"].is_string())
            };
            reject_if!(!pins.is_some_and(pinned) =>
                "modules/Package.resolved does not pin every package");
        } else {
            let path = dependency.pointer_mut("/fileSystem/0/path");
            let path = path.ok_or("a dependency is neither from Git nor at a path")?;
            let named = Path::new(path.as_str().unwrap_or_default());
            let folder = named.canonicalize().ok();
            let folder = folder.and_then(|dir| Some(dir.strip_prefix(root).ok()?.to_owned()));
            let folder = folder
                .ok_or_else(|| format!("the package {} is not in the app", named.display()))?;
            reject_if!(!named.ends_with(&folder) =>
                "a symbolic link leads to the package {}", named.display());
            *path = folder
                .to_str()
                .ok_or("a package path must be UTF-8")?
                .into();
            folders.push(folder);
        }
    }
    Ok(folders)
}

/// Drop the blanks and comments at the start of a line.
fn code(line: &str) -> &str {
    let line = line.trim_start();
    match line
        .strip_prefix("/*")
        .and_then(|rest| rest.split_once("*/"))
    {
        Some((_, rest)) => code(rest),
        None => line,
    }
}

/// What a file of the C family looks up by name, also in some of its comments. `None` is a name
/// that a macro gives.
fn lookups(text: &str) -> Vec<Option<String>> {
    let text = text.replace("\\\r\n", "").replace("\\\n", "");
    let named = |rest: &str| {
        let rest = code(rest);
        let close = match rest.chars().next()? {
            '"' => '"',
            '<' => '>',
            _ => return None,
        };
        rest[1..].split(close).next().map(str::to_owned)
    };
    let mut names = Vec::new();
    // A comment of several lines can end before a directive.
    let starts =
        |line| std::iter::successors(Some(line), |line: &&str| Some(line.split_once("*/")?.1));
    for line in text.lines().flat_map(starts).map(code) {
        let directive = line.strip_prefix('#').or_else(|| line.strip_prefix("%:"));
        let Some(directive) = directive.map(code) else {
            continue;
        };
        let end = directive.find(|c: char| !c.is_ascii_alphanumeric() && c != '_');
        let (name, rest) = directive.split_at(end.unwrap_or(directive.len()));
        match name {
            "include" | "include_next" | "import" | "embed" => names.push(named(rest)),
            "if" | "elif" => {
                for test in ["__has_include", "__has_include_next", "__has_embed"] {
                    let tests = rest.split(test).skip(1).map(code);
                    names.extend(tests.filter_map(|rest| Some(named(rest.strip_prefix('(')?))));
                }
            }
            _ => {}
        }
    }
    names
}

/// Why a copied source can depend on something that is not in the snapshot.
fn outside(copy: &Path, snapshot: &Path) -> Option<String> {
    let text = String::from_utf8_lossy(&fs::read(copy).ok()?).into_owned();
    if copy.extension()? == "swift" {
        return captures_source_location(&text).then(|| "uses its own location".into());
    }
    let locations = [
        "__FILE__",
        "__BASE_FILE__",
        "__builtin_FILE",
        "source_location",
    ];
    if locations.iter().any(|name| text.contains(name)) {
        return Some("uses its own location".into());
    }
    if text.contains(".incbin") {
        return Some("reads a file from assembly".into());
    }
    // The compiler finds another name in the snapshot, in a pinned package or in the SDK.
    let missing = lookups(&text).into_iter().find(|name| {
        name.as_ref().is_none_or(|name| {
            let found = || copy.parent()?.join(name).canonicalize().ok();
            !below(name) && !found().is_some_and(|file| file.starts_with(snapshot))
        })
    })?;
    Some(match missing {
        Some(name) => format!("includes {name} from outside the package"),
        None => "includes a file that a macro names".into(),
    })
}

impl Graph {
    /// Only a library whose dependencies are pinned or in the app can move with the provider.
    /// Answer a digest of the manifests. Otherwise leave the original graph intact and answer
    /// why the build needs inputs outside the snapshot.
    pub(in crate::build::native_views) fn stage_library(
        &mut self,
        app: &Path,
        snapshot: &Path,
        lock: &Path,
        mut stage: impl FnMut(&Path) -> crate::Result<PathBuf>,
    ) -> Result<String, String> {
        reject_if!(self.packages.len() > 1 => "the app has more than one Swift package in SDK/");
        let package = self
            .packages
            .values_mut()
            .next()
            .ok_or("no Swift package")?;
        reject_if!(package.is_symlink() =>
            "the linked Swift library {} requires a full Simulator build", package.display());
        let library = package.strip_prefix(app).map_err(|e| e.to_string())?;
        let library = library.to_owned();
        let name = library.file_name().and_then(|name| name.to_str());
        let scratch = tempfile::tempdir().map_err(|e| e.to_string())?;
        let inspect = |root: &Path, folder: &Path| {
            let output = crate::run_in(
                &root.join(folder),
                "xcrun",
                &strings(&[
                    "swift",
                    "package",
                    "--scratch-path",
                    &scratch.path().display().to_string(),
                    "dump-package",
                ]),
            )?;
            let mut manifest = serde_json::from_str(&output).map_err(|e| e.to_string())?;
            let root = root.canonicalize().map_err(|e| e.to_string())?;
            let folders = local_packages(&mut manifest, &root, lock)?;
            let name = name.filter(|_| folder == library);
            let macros = manifest["targets"]
                .as_array()
                .is_some_and(|targets| targets.iter().any(|target| target["type"] == "macro"));
            Ok::<_, String>((library_manifest(manifest, name)?, folders, macros))
        };
        let mut has_macros = false;
        let mut digests = BTreeMap::new();
        let mut sources = Vec::new();
        let mut packages = vec![library.clone()];
        while let Some(folder) = packages.pop() {
            if digests.contains_key(&folder) {
                continue;
            }
            let root = app.join(&folder);
            let manifest = folder.join("Package.swift");
            let (digest, folders, macros) =
                inspect(app, &folder).map_err(|why| format!("{}: {why}", manifest.display()))?;
            has_macros |= macros;
            packages.extend(folders);
            stage(&app.join(&manifest)).map_err(|e| e.to_string())?;
            let mut pending = vec![root.clone()];
            while let Some(dir) = pending.pop() {
                for path in entries(&dir)? {
                    if path.is_dir() {
                        pending.push(path);
                        continue;
                    }
                    let named = path.strip_prefix(app).map_err(|e| e.to_string())?;
                    let kind = path.extension().and_then(|end| end.to_str());
                    let source = kind.is_some_and(|end| end == "swift" || C_FAMILY.contains(&end));
                    reject_if!(dir != root && !source =>
                        "{} is neither Swift nor C, C++ or Objective-C", named.display());
                    if named != manifest {
                        let copy = stage(&path).map_err(|e| e.to_string())?;
                        if dir != root {
                            sources.push((named.to_owned(), copy));
                        }
                    }
                }
            }
            digests.insert(folder, digest);
        }

        let copies = snapshot.canonicalize().map_err(|e| e.to_string())?;
        for (named, copy) in &sources {
            if let Some(why) = outside(copy, &copies) {
                return Err(format!("{} {why}", named.display()));
            }
        }
        // A manifest can compute its inputs from its location. Check that SwiftPM evaluates the
        // same packages before and after staging.
        for (folder, digest) in &digests {
            let moved = inspect(snapshot, folder).ok();
            reject_if!(moved.map(|(moved, _, _)| moved).as_ref() != Some(digest) =>
                "{}/Package.swift depends on its location", folder.display());
        }
        // A pinned dependency can supply a macro even when no local manifest declares one.
        let host = if lock.is_file() || has_macros {
            Some(
                super::run(
                    "xcrun",
                    &strings(&["--sdk", "macosx", "swiftc", "-print-target-info"]),
                )
                .map_err(|e| e.to_string())?,
            )
        } else {
            None
        };
        *package = snapshot.join(library);
        Ok(sha256(&(digests, host)))
    }
}

#[cfg(test)]
mod tests;

/// The provider and final link search the same simulator frameworks. Their
/// headers, module interfaces and resources can change independently of the binary.
pub(in crate::build::native_views) fn stage_frameworks(
    provider: &Path,
    stage: &mut impl FnMut(&Path) -> crate::Result<()>,
) -> crate::Result<()> {
    let mut graph = Graph::default();
    graph.frameworks(provider, "iphonesimulator")?;
    for framework in graph.frameworks.values() {
        let binary = framework.join(framework.file_stem().unwrap());
        reject_if!(!binary.is_file() => "missing framework binary {}", binary.display());
        let mut dirs = vec![framework.clone()];
        while let Some(dir) = dirs.pop() {
            for path in entries(&dir)? {
                if path.is_dir() {
                    dirs.push(path);
                } else {
                    stage(&path)?;
                }
            }
        }
    }
    Ok(())
}
