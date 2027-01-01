//! Resolve one static SwiftPM graph and one set of resources per Apple app.
use super::local::Build;
use crate::strings;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

mod binary;
mod stage;
pub(super) use stage::{captures_source_location, stage_frameworks};

pub(super) fn run(program: &str, args: &[String]) -> crate::Result<String> {
    crate::run_in(Path::new("."), program, args)
}

#[derive(Clone, Debug, Default)]
pub(super) struct Graph {
    extension: bool,
    packages: BTreeMap<String, PathBuf>,
    frameworks: BTreeMap<String, PathBuf>,
    bundles: BTreeMap<String, PathBuf>,
    pub(super) shaders: BTreeSet<PathBuf>,
}

pub(super) fn entries(dir: &Path) -> Result<Vec<PathBuf>, String> {
    directory_entries(dir, false)
}

fn directory_entries(dir: &Path, packages: bool) -> Result<Vec<PathBuf>, String> {
    reject_if!(dir.is_symlink() => "{} may not be a symlink", dir.display());
    return_if!(!dir.try_exists().map_err(|e| e.to_string())? => Ok(Vec::new()));
    let mut result = Vec::new();
    for entry in fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.file_name().unwrap().to_string_lossy().starts_with('.') {
            continue;
        }
        if path.is_symlink() {
            reject_if!(!packages => "{} may not be a symlink", path.display());
            exact_module_schema::local::linked::swift_package(&path, None)?;
        }
        result.push(path);
    }
    result.sort();
    Ok(result)
}

fn unique(map: &mut BTreeMap<String, PathBuf>, path: &Path, kind: &str) -> Result<(), String> {
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("Swift SDK inputs must use UTF-8 names")?;
    let key = name.to_ascii_lowercase();
    if let Some(other) = map.get(&key) {
        return Err(format!(
            "duplicate {kind} {name}: {} and {}",
            other.display(),
            path.display()
        ));
    }
    map.insert(key, path.to_owned());
    Ok(())
}

impl Graph {
    // A distinct SwiftPM root keeps app-only modules out of the extension's import path.
    pub(super) fn widget(&self, name: &str) -> Result<Self, String> {
        let key = name.to_ascii_lowercase();
        let path = self.packages.get(&key)
            .filter(|path| path.file_name() == Some(OsStr::new(name)))
            .ok_or_else(|| format!(
                "host.ios.widgetBundle.product names `{name}`. Use the exact name of a library under apple/SDK/ or ios/SDK/ in a provider the app uses."
            ))?;
        Ok(Self {
            extension: true,
            packages: BTreeMap::from([(key, path.clone())]),
            ..Self::default()
        })
    }

    pub(super) fn has_packages(&self) -> bool {
        !self.packages.is_empty()
    }

    pub(super) fn select(&mut self, provider: &Path) -> Result<(), String> {
        self.select_packages(provider)?;
        let shared = provider.with_file_name("apple");
        if provider.ends_with("ios") || provider.ends_with("macos") {
            self.select_packages(&shared)?;
        }
        for dir in [provider, &shared] {
            for entry in fs::read_dir(dir).into_iter().flatten() {
                let path = entry.map_err(|e| e.to_string())?.path();
                let name = path.file_name().unwrap().to_string_lossy();
                if name.ends_with(".metal") && !name.starts_with('.') {
                    reject_if!(path.is_symlink() => "{} may not be a symlink", path.display());
                    self.shaders.insert(path);
                }
            }
        }
        self.resources(&provider.join("Resources"))
    }

    fn select_packages(&mut self, provider: &Path) -> Result<(), String> {
        for package in directory_entries(&provider.join("SDK"), true)? {
            let manifest = package.join("Package.swift");
            let name = package.file_name().unwrap().to_string_lossy();
            reject_if!(!manifest.is_file()
                || manifest.is_symlink()
                || !name
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == '_') =>
                format!("{} needs SDK/<LibraryName>/Package.swift", provider.display()));
            unique(&mut self.packages, &package, "Swift package")?;
        }
        Ok(())
    }

    /// Compile the library that `makeDefaultLibrary()` opens.
    pub(super) fn shade(&self, bundle: &Path, sdk: &str, triple: &str) -> Result<(), String> {
        return_if!(self.shaders.is_empty() => Ok(()));
        let (_, system) = triple.split_once('-').ok_or("invalid Apple triple")?;
        let target = format!("air64-{system}");
        let library = bundle.join("default.metallib").display().to_string();
        let mut args = strings(&["--sdk", sdk, "metal", "-target", &target, "-o", &library]);
        args.extend(self.shaders.iter().map(|path| path.display().to_string()));
        run("xcrun", &args)?;
        Ok(())
    }

    fn resources(&mut self, dir: &Path) -> Result<(), String> {
        for path in entries(dir)? {
            if path.is_dir() && path.extension().is_some_and(|e| e == "bundle") {
                unique(&mut self.bundles, &path, "resource bundle")?;
            }
        }
        Ok(())
    }

    pub(super) fn frameworks(&mut self, provider: &Path, sdk: &str) -> Result<(), String> {
        let directory = provider.join("Frameworks");
        reject_if!(directory.is_symlink() => "{} may not be a symlink", directory.display());
        for path in entries(&directory.join(sdk))? {
            if path.extension().is_some_and(|ext| ext == "framework") {
                unique(&mut self.frameworks, &path, "framework")?;
            }
        }
        Ok(())
    }

    pub(super) fn link(
        &mut self,
        bundle: &Path,
        triple: &str,
        args: &mut Vec<String>,
    ) -> Result<(), String> {
        for archive in super::frameworks::embed(&self.frameworks, bundle, triple, args)? {
            self.resources(&archive)?;
        }
        let mut roots = BTreeSet::new();
        for path in self.frameworks.values() {
            roots.insert(path.parent().unwrap());
        }
        for root in roots {
            args.extend(["-F".into(), root.display().to_string()]);
        }
        if !self.frameworks.is_empty() {
            args.extend(strings(&["-Xlinker", "-ObjC"]));
        }
        for path in self.frameworks.values() {
            args.extend([
                "-framework".into(),
                path.file_stem().unwrap().to_string_lossy().into_owned(),
            ]);
        }
        self.copy_bundles(bundle)
    }

    /// The names of the providers' resource bundles.
    pub(super) fn bundle_names(&self) -> impl Iterator<Item = &OsStr> {
        self.bundles.values().filter_map(|path| path.file_name())
    }

    pub(super) fn copy_bundles(&self, bundle: &Path) -> Result<(), String> {
        if self.extension && !self.bundles.is_empty() {
            let existing = entries(bundle)?;
            for name in self.bundle_names() {
                reject_if!(existing.iter().any(|path| path.file_name().is_some_and(|file| file.eq_ignore_ascii_case(name))) =>
                    "A widget resource already has the name {}. Rename it.", name.to_string_lossy());
            }
        }
        for source in self.bundles.values() {
            let target = bundle.join(source.file_name().unwrap());
            reject_if!(target.is_symlink() => "resource bundle destination is a symlink");
            if target.is_dir() {
                fs::remove_dir_all(&target).map_err(|e| e.to_string())?;
            }
            super::super::resident::copy_dir(source, &target, false)?;
        }
        Ok(())
    }

    pub(super) fn build(
        &mut self,
        ctx: &Build<'_>,
        lock: &Path,
        links: &mut Vec<String>,
    ) -> Result<(Vec<String>, Vec<String>), String> {
        return_if!(self.packages.is_empty() => Ok(Default::default()));
        let root = ctx.out.join("AppSDK");
        let sources = root.join("Sources/ExactAppSDK");
        fs::create_dir_all(&sources).map_err(|e| e.to_string())?;
        let mut dependencies = Vec::new();
        let mut products = Vec::new();
        for dir in self.packages.values() {
            let name = dir.file_name().unwrap().to_str().unwrap();
            let abs = dir.canonicalize().map_err(|e| e.to_string())?;
            let path = abs.to_str().ok_or("Swift package path must be UTF-8")?;
            dependencies.push(format!(".package(path: {path:?})"));
            products.push(format!(".product(name: {name:?}, package: {name:?})"));
        }
        let (arch, os) = ctx
            .triple
            .split_once("-apple-")
            .ok_or("invalid Apple triple")?;
        let (platform, version, destination) = if let Some(mac) = os.strip_prefix("macos") {
            ("macOS", mac, "macos")
        } else {
            let ios = os.strip_prefix("ios").ok_or("unsupported Apple target")?;
            match ios.strip_suffix("-simulator") {
                Some(version) => ("iOS", version, "ios-simulator"),
                None => ("iOS", ios, "ios"),
            }
        };
        let manifest = format!(
            r#"// swift-tools-version: 6.0
import PackageDescription
let package = Package(
  name: "ExactAppSDK", platforms: [.{platform}({version:?})],
  products: [.library(name: "ExactAppSDK", type: .static, targets: ["ExactAppSDK"])],
  dependencies: [{}],
  targets: [.target(name: "ExactAppSDK", dependencies: [{}])]
)
"#,
            dependencies.join(", "),
            products.join(", ")
        );
        for (path, bytes) in [
            (root.join("Package.swift"), manifest.as_str()),
            (sources.join("Anchor.swift"), "enum ExactAppSDK {}\n"),
        ] {
            if fs::read_to_string(&path).as_deref().ok() != Some(bytes) {
                fs::write(path, bytes).map_err(|e| e.to_string())?;
            }
        }
        let copied = root.join("Package.resolved");
        reject_if!(lock.is_symlink() => "{} may not be a symlink", lock.display());
        if lock.is_file() {
            fs::copy(lock, &copied).map_err(|e| e.to_string())?;
        } else if copied.is_file() {
            fs::remove_file(copied).map_err(|e| e.to_string())?;
        }
        let mut args = strings(&[
            "swift",
            "build",
            "--package-path",
            &root.display().to_string(),
            "--configuration",
            "release",
            "--disable-automatic-resolution",
            "--product",
            "ExactAppSDK",
            // A version here overrides every dependency's deployment target.
            // Only the anchor package needs the app minimum.
            "--triple",
            &format!("{arch}-apple-{destination}"),
            "--sdk",
            ctx.sdk,
        ]);
        if self.extension {
            args.extend(strings(&[
                "-Xswiftc",
                "-application-extension",
                "-Xcc",
                "-fapplication-extension",
            ]));
        }
        let swift_build = run("xcrun", &strings(&["swift", "build", "--help"]))
            .map_err(|e| format!("{e:?}"))?
            .contains("swiftbuild");
        if swift_build {
            args.extend(strings(&["--build-system", "swiftbuild"]));
        }
        run("xcrun", &args).map_err(|e| {
            format!("Swift SDK graph for {} failed. Check modules/Package.resolved and the library products. {e}", ctx.triple)
        })?;
        args.push("--show-bin-path".into());
        let bin = PathBuf::from(run("xcrun", &args).map_err(|e| format!("{e:?}"))?);
        let archive = bin.join("libExactAppSDK.a");
        reject_if!(!archive.is_file() => "missing SwiftPM archive {}", archive.display());
        links.push(archive.display().to_string());
        // The static archive does not carry SwiftPM’s linker settings for C++ targets.
        links.extend(strings(&["-l", "c++"]));

        let mut search = vec!["-I".into(), bin.display().to_string()];
        if bin.join("Modules").is_dir() {
            search.extend(["-I".into(), bin.join("Modules").display().to_string()]);
        }
        // Older SwiftPM engines still build Swift products but emit no import graph.
        if !swift_build {
            self.resources(&bin)?;
            return Ok((search, vec![]));
        }
        let pif = root.join(".build/manifest.pif");
        let manifest = fs::read(&pif).map_err(|e| {
            format!(
                "Swift Build must provide {}. Select an Xcode with Swift Build support. {e}",
                pif.display()
            )
        })?;
        let plugins = imports(
            self,
            &root.join(".build"),
            arch,
            &manifest,
            ctx.sdk_name,
            &bin,
            &mut search,
            links,
        )
        .map_err(|e| {
            format!(
                "read SwiftPM imports for {} from {}: {e}",
                ctx.triple,
                pif.display()
            )
        })?;
        Ok((search, plugins))
    }
}

// Swift Build writes one Project Interchange Format graph for all destinations.
// Follow only the dependencies of the anchor. A build tool's dependencies
// (including macro implementations) belong to the build Mac.
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum PifObject {
    Project {
        contents: binary::Project,
    },
    Target {
        contents: Target,
    },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Target {
    guid: String,
    frameworks_build_phase: Option<binary::Phase>,
    #[serde(default)]
    build_phases: Vec<binary::Phase>,
    product_type_identifier: Option<String>,
    dependencies: Vec<Dependency>,
    build_configurations: Vec<Configuration>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Dependency {
    guid: String,
    platform_filters: Vec<Filter>,
}

#[derive(Deserialize)]
struct Filter {
    platform: String,
    environment: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Configuration {
    name: String,
    #[serde(default)]
    build_settings: BTreeMap<String, serde_json::Value>,
    imparted_build_properties: Properties,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Properties {
    build_settings: BTreeMap<String, serde_json::Value>,
}

impl Configuration {
    // A host tool can implement macros or do unrelated build work. Only Swift Build's
    // macro setting identifies a plugin. Its dependencies stay on the build Mac.
    fn macro_plugin(&self, bin: &Path, plugins: &mut Vec<String>) -> Result<(), String> {
        let Some(names) = self
            .build_settings
            .get("SWIFT_IMPLEMENTS_MACROS_FOR_MODULE_NAMES")
        else {
            return Ok(());
        };
        let modules = Vec::<&str>::deserialize(names).map_err(|e| e.to_string())?;
        let name = self
            .build_settings
            .get("TARGET_NAME")
            .and_then(|v| v.as_str())
            .ok_or("missing SwiftPM macro target name")?;
        reject_if!(Path::new(name).file_name() != Some(OsStr::new(name)) || name.contains('#') =>
            "invalid SwiftPM macro target {name:?}");
        let path = bin.with_file_name("Release").join(name);
        reject_if!(path.is_symlink() || !path.is_file() =>
            "missing SwiftPM host macro {}. Rebuild the package with Swift Build.",path.display());
        for module in modules {
            reject_if!(module.is_empty() || !module.chars().all(|c| c.is_alphanumeric() || c == '_') =>
                "invalid SwiftPM macro module {module:?}");
            append_once(
                plugins,
                &[
                    "-load-plugin-executable",
                    &format!("{}#{module}", path.display()),
                ],
            );
        }
        Ok(())
    }
}

fn imports(
    graph: &mut Graph,
    build: &Path,
    arch: &str,
    manifest: &[u8],
    sdk: &str,
    bin: &Path,
    search: &mut Vec<String>,
    links: &mut Vec<String>,
) -> Result<Vec<String>, String> {
    let mut plugins = vec![];
    let (platform, environment, destination) = match sdk {
        "macosx" => ("macos", None, "macos"),
        "iphoneos" => ("ios", None, "ios"),
        "iphonesimulator" => ("ios", Some("simulator"), "ios-simulator"),
        sdk => return Err(format!("unsupported SwiftPM destination {sdk}")),
    };
    let suffix = bin
        .file_name()
        .and_then(|s| s.to_str())
        .and_then(|s| s.strip_prefix("Release"))
        .ok_or("expected SwiftPM Release products")?;
    let generated = bin
        .parent()
        .and_then(Path::parent)
        .ok_or("missing SwiftPM output directory")?
        .join(format!("Intermediates.noindex/GeneratedModuleMaps{suffix}"));
    let mut targets = BTreeMap::new();
    let mut paths = BTreeMap::new();
    let mut binaries = BTreeSet::new();
    let selected = |filters: &[Filter]| {
        filters.is_empty()
            || filters.iter().any(|filter| {
                filter.platform == platform && filter.environment.as_deref() == environment
            })
    };
    for object in serde_json::from_slice::<Vec<PifObject>>(manifest).map_err(|e| e.to_string())? {
        match object {
            PifObject::Target { contents } => {
                targets.insert(contents.guid.clone(), contents);
            }
            PifObject::Project { contents } => contents.group_tree.index(&mut paths),
            PifObject::Other => {}
        }
    }
    let mut pending = vec!["PACKAGE-TARGET:ExactAppSDK"];
    let mut seen = BTreeSet::new();
    while let Some(id) = pending.pop() {
        if !seen.insert(id) {
            continue;
        }
        let target = targets
            .get(id)
            .ok_or_else(|| format!("missing SwiftPM target {id}"))?;
        if target.product_type_identifier.as_deref()
            == Some("com.apple.product-type.tool.host-build")
        {
            if let Some(config) = target
                .build_configurations
                .iter()
                .find(|c| c.name == "Release")
            {
                config.macro_plugin(bin, &mut plugins)?;
            }
            continue;
        }
        for dep in target.dependencies.iter().rev() {
            if selected(&dep.platform_filters) {
                pending.push(&dep.guid);
            }
        }
        let release = target
            .build_configurations
            .iter()
            .find(|c| c.name == "Release")
            .ok_or_else(|| format!("missing SwiftPM Release settings for {id}"))?;
        binaries.extend(target.binaries(&paths, selected));
        if target.product_type_identifier.as_deref() == Some("com.apple.product-type.bundle") {
            let name = release
                .build_settings
                .get("TARGET_NAME")
                .and_then(|v| v.as_str())
                .ok_or_else(|| format!("missing bundle name for {id}"))?;
            let path = bin.join(format!("{name}.bundle"));
            reject_if!(name.contains('/') || path.is_symlink() || !path.is_dir() => "expected SwiftPM bundle {}",path.display());
            unique(&mut graph.bundles, &path, "resource bundle")?;
        }
        for (key, value) in &release.imparted_build_properties.build_settings {
            let mut name = key.as_str();
            if let Some((base, filter)) = key.split_once("[__platform_filter=") {
                let mut destinations = filter.trim_end_matches(']').split(';');
                if !destinations.any(|f| f == destination) {
                    continue;
                }
                name = base;
            }
            if matches!(
                name,
                "HEADER_SEARCH_PATHS" | "OTHER_SWIFT_FLAGS" | "OTHER_LDFLAGS"
            ) {
                let flags =
                    Vec::<&str>::deserialize(value).map_err(|e| format!("{id} {key}: {e}"))?;
                apply_setting(name, flags, &generated, platform == "macos", search, links)?;
            }
        }
    }
    for path in binaries {
        reject_if!(graph.extension => "Widget products cannot embed {}. Use a product without binary targets.",path.display());

        graph.binary(path, build, arch, platform, environment)?;
    }
    Ok(plugins)
}

fn append_once(args: &mut Vec<String>, group: &[&str]) {
    if !args.windows(group.len()).any(|w| w == group) {
        args.extend(strings(group));
    }
}

fn apply_setting(
    name: &str,
    flags: Vec<&str>,
    generated: &Path,
    mac: bool,
    search: &mut Vec<String>,
    links: &mut Vec<String>,
) -> Result<(), String> {
    let library = |flag: &str| {
        flag.strip_prefix("-l").is_some_and(|name| {
            !name.is_empty()
                && !name.starts_with('-')
                && !flag.starts_with("-load-")
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_+.-".contains(&b))
        })
    };
    let mut flags = flags.into_iter();
    while let Some(flag) = flags.next() {
        match name {
            "HEADER_SEARCH_PATHS" if Path::new(flag).is_absolute() => {
                append_once(search, &["-Xcc", &format!("-I{flag}")]);
            }
            "OTHER_SWIFT_FLAGS" if flag == "-Xcc" => {
                if let Some(map) = flags
                    .next()
                    .and_then(|s| s.strip_prefix("-fmodule-map-file="))
                {
                    let map =
                        map.replace("$(GENERATED_MODULEMAP_DIR)", &generated.to_string_lossy());
                    reject_if!(!Path::new(&map).is_file() => "missing SwiftPM module map {map}");
                    append_once(search, &["-Xcc", &format!("-fmodule-map-file={map}")]);
                }
            }
            // pkg-config searches the build Mac. Its local directories
            // cannot supply headers or libraries for an iOS destination.
            "OTHER_SWIFT_FLAGS" if mac && flag.starts_with("-I/") => {
                append_once(search, &["-Xcc", flag]);
            }
            "OTHER_LDFLAGS" if mac && flag.starts_with("-L/") => append_once(links, &[flag]),
            "OTHER_LDFLAGS" if matches!(flag, "-framework" | "-weak_framework") => {
                let framework = flags.next().ok_or("missing SwiftPM framework name")?;
                if flag == "-weak_framework" {
                    append_once(links, &["-Xlinker", flag, "-Xlinker", framework]);
                } else {
                    append_once(links, &[flag, framework]);
                }
            }
            "OTHER_LDFLAGS" if library(flag) => {
                // A joined library name can also spell a Swift driver option.
                append_once(links, &["-l", &flag[2..]]);
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn seeded_swift_imports_exclude_build_tools_and_other_destinations() {
    let pif = br#"[
      {"type":"target","contents":{
        "guid":"PACKAGE-TARGET:ExactAppSDK",
        "dependencies":[{"guid":"tool","platformFilters":[]},
          {"guid":"macro","platformFilters":[{"platform":"ios"}]}],
        "buildConfigurations":[{"name":"Release","impartedBuildProperties":{"buildSettings":{
          "HEADER_SEARCH_PATHS":["$(inherited)", "/package/C API", "/package/C API"],
          "OTHER_SWIFT_FLAGS":["-I/host/include","-I/host/include","-Xcc","-DPRIVATE","-load-plugin-executable","tool"],
          "OTHER_LDFLAGS":["-L/host/lib", "-L/host/lib", "-lsqlite3", "-l-", "-l",
                           "-Xlinker", "-all_load", "-load-plugin-executable"],
          "OTHER_LDFLAGS[__platform_filter=ios;ios-simulator]":[
            "-lfoo-bar", "-lfoo-bar", "-framework", "UIKit", "-framework", "UIKit"
          ],
          "OTHER_LDFLAGS[__platform_filter=macos]":["-weak_framework","AppKit"]
        }}}]
      }},
      {"type":"target","contents":{
        "buildPhases":[{"type":"com.apple.buildphase.shellScript"}],
        "guid":"tool","productTypeIdentifier":"com.apple.product-type.tool.host-build",
        "dependencies":[{"guid":"host-only","platformFilters":[]}],"buildConfigurations":[]
      }},
      {"type":"target","contents":{
        "guid":"macro","productTypeIdentifier":"com.apple.product-type.tool.host-build",
        "dependencies":[{"guid":"host-only","platformFilters":[]}],
        "buildConfigurations":[{"name":"Release","impartedBuildProperties":{"buildSettings":{}},
          "buildSettings":{"TARGET_NAME":"WordMacro","SWIFT_IMPLEMENTS_MACROS_FOR_MODULE_NAMES":["WordMacro"]}}]
      }}
    ]"#;
    let out = tempfile::tempdir().unwrap();
    let host = out.path().join("Products/Release");
    fs::create_dir_all(&host).unwrap();
    let plugin = host.join("WordMacro");
    fs::write(&plugin, []).unwrap();
    let bin = out.path().join("Products/Release-iphoneos");
    let mut graph = Graph::default();
    let (mut search, mut links) = (vec![], vec![]);
    let plugins = imports(
        &mut graph,
        out.path(),
        "arm64",
        pif,
        "iphoneos",
        &bin,
        &mut search,
        &mut links,
    )
    .unwrap();
    assert_eq!(
        plugins,
        [
            "-load-plugin-executable",
            &format!("{}#WordMacro", plugin.display())
        ]
    );
    assert_eq!(search, ["-Xcc", "-I/package/C API"]);
    assert_eq!(
        links,
        ["-l", "sqlite3", "-l", "foo-bar", "-framework", "UIKit"]
    );

    let (mut search, mut links) = (vec![], vec![]);
    let plugins = imports(
        &mut graph,
        Path::new("out"),
        "arm64",
        pif,
        "macosx",
        Path::new("out/Products/Release"),
        &mut search,
        &mut links,
    )
    .unwrap();
    assert!(plugins.is_empty());
    assert_eq!(
        search,
        ["-Xcc", "-I/package/C API", "-Xcc", "-I/host/include"]
    );
    assert_eq!(
        links,
        [
            "-L/host/lib",
            "-l",
            "sqlite3",
            "-Xlinker",
            "-weak_framework",
            "-Xlinker",
            "AppKit"
        ]
    );
}

#[test]
fn widget_resources_cannot_replace_a_file_even_with_different_case() {
    let temp = tempfile::tempdir().unwrap();
    let extension = temp.path().join("ExactWidgets.appex");
    fs::create_dir(&extension).unwrap();
    fs::create_dir(temp.path().join("ShelfKit_ShelfKit.bundle")).unwrap();
    let mut graph = Graph {
        extension: true,
        ..Default::default()
    };
    graph.resources(temp.path()).unwrap();
    for name in ["ShelfKit_ShelfKit.bundle", "shelfkit_shelfkit.bundle"] {
        let original = extension.join(name);
        fs::create_dir(&original).unwrap();
        fs::write(original.join("data"), "keep").unwrap();
        let error = graph.copy_bundles(&extension).unwrap_err();
        assert!(
            error.contains("ShelfKit_ShelfKit.bundle") && error.contains("Rename"),
            "{error}"
        );
        assert_eq!(fs::read_to_string(original.join("data")).unwrap(), "keep");
        fs::remove_dir_all(original).unwrap();
    }
}

#[test]
#[ignore = "compiles an extension-unsafe Swift product for the iOS Simulator"]
fn widget_product_cannot_call_app_only_apis() -> crate::Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let package = root.join("SDK/ShelfKit");
    let sources = package.join("Sources/ShelfKit");
    fs::create_dir_all(&sources)?;
    fs::copy(
        crate::root().join(
            "apple/tool/tests/fixtures/widget-bundle/modules/shelf/ios/SDK/ShelfKit/Package.swift",
        ),
        package.join("Package.swift"),
    )?;
    fs::write(sources.join("empty.txt"), "")?;
    fs::write(
        sources.join("Unsafe.swift"),
        "import UIKit\n@MainActor public func app() -> UIApplication { UIApplication.shared }",
    )?;
    let sdk = run(
        "xcrun",
        &strings(&["--sdk", "iphonesimulator", "--show-sdk-path"]),
    )?;
    let ctx = Build {
        out: root,
        cache: root,
        resources: root,
        sdk: &sdk,
        sdk_name: "iphonesimulator",
        triple: "arm64-apple-ios17.0-simulator",
        has_exact_modules: false,
    };
    let mut app = Graph::default();
    app.select(root)?;
    let mut widget = app.widget("ShelfKit")?;
    let error = widget
        .build(&ctx, &root.join("Package.resolved"), &mut Vec::new())
        .unwrap_err();
    assert!(
        error.contains("shared") && error.contains("unavailable"),
        "{error}"
    );
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "builds a Swift package for three Apple destinations"]
fn selected_binary_and_resources_follow_the_product() -> crate::Result<()> {
    use std::os::unix::fs::symlink;
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    let package = root.join("SDK/Maps");
    let sources = package.join("Sources/Maps");
    fs::create_dir_all(&sources)?;
    fs::write(sources.join("marker"), "map")?;
    let swift = "import Tiles\npublic func value() -> Int32 { tiles() }";
    fs::write(sources.join("Maps.swift"), swift)?;
    fs::write(
        package.join("Package.swift"),
        r#"// swift-tools-version: 6.0
import PackageDescription
let package = Package(name:"Maps", products:[.library(name:"Maps", targets:["Maps"])],
targets:[.binaryTarget(name:"Tiles",path:"Tiles.xcframework"),
.target(name:"Maps", dependencies:["Tiles"],resources:[.copy("marker")])])
"#,
    )?;
    fs::write(root.join("tiles.c"), "int tiles(void) { return 7; }")?;
    fs::write(
        root.join("main.swift"),
        "import Maps\nimport Tiles\nprecondition(value() + tiles() == 14)",
    )?;
    let destinations = [
        ("macosx", "arm64-apple-macos14.0"),
        ("iphonesimulator", "arm64-apple-ios17.0-simulator"),
        ("iphoneos", "arm64-apple-ios17.0"),
    ];
    let mut create = strings(&["-create-xcframework"]);
    for (sdk, triple) in destinations {
        let path = root.join(sdk).join("Tiles.framework");
        let mut base = path.clone();
        if sdk == "macosx" {
            base = path.join("Versions/A");
            fs::create_dir_all(base.join("Resources"))?;
            symlink("A", path.join("Versions/Current"))?;
            for member in ["Tiles", "Resources", "Modules", "Headers"] {
                symlink(format!("Versions/Current/{member}"), path.join(member))?;
            }
        }
        fs::create_dir_all(base.join("Headers"))?;
        fs::create_dir_all(base.join("Modules"))?;
        fs::write(base.join("Headers/Tiles.h"), "int tiles(void);")?;
        fs::write(
            base.join("Modules/module.modulemap"),
            r#"framework module Tiles { header "Tiles.h" export * }"#,
        )?;
        let info = if sdk == "macosx" {
            base.join("Resources")
        } else {
            base.clone()
        };
        fs::write(
            info.join("Info.plist"),
            r#"<plist version="1.0"><dict><key>CFBundleExecutable</key><string>Tiles</string><key>CFBundleIdentifier</key><string>dev.tiles</string><key>CFBundlePackageType</key><string>FMWK</string><key>CFBundleVersion</key><string>1</string></dict></plist>"#,
        )?;
        crate::run_in(
            &root,
            "xcrun",
            &strings(&[
                "--sdk",
                sdk,
                "clang",
                "-target",
                triple,
                "-dynamiclib",
                "-install_name",
                "@rpath/Tiles.framework/Tiles",
                "tiles.c",
                "-o",
                base.join("Tiles").to_str().unwrap(),
            ]),
        )?;
        create.extend(["-framework".into(), path.display().to_string()]);
    }
    create.extend([
        "-output".into(),
        package.join("Tiles.xcframework").display().to_string(),
    ]);
    run("xcodebuild", &create)?;
    for (sdk_name, triple) in destinations {
        let sdk = run("xcrun", &strings(&["--sdk", sdk_name, "--show-sdk-path"]))?;
        let mac = sdk_name == "macosx";
        let app = root.join(format!("{sdk_name}.app"));
        let resources = if mac {
            app.join("Contents/Resources")
        } else {
            app.clone()
        };
        let exe = app.join(if mac { "Contents/MacOS/demo" } else { "demo" });
        fs::create_dir_all(exe.parent().unwrap())?;
        let ctx = Build {
            out: &root,
            cache: &root,
            resources: &resources,
            sdk: &sdk,
            sdk_name,
            triple,
            has_exact_modules: false,
        };
        let mut graph = Graph::default();
        graph.select(&root)?;
        let mut args = strings(&[
            "--sdk",
            sdk_name,
            "swiftc",
            "-target",
            triple,
            "main.swift",
            "-o",
            exe.to_str().unwrap(),
        ]);
        let (search, _) = graph.build(&ctx, &root.join("Package.resolved"), &mut args)?;
        args.extend(search);
        graph.link(&resources, triple, &mut args)?;
        assert!(resources.join("Maps_Maps.bundle").is_dir());
        assert_eq!(args.iter().filter(|a| *a == "Tiles").count(), 1);
        crate::run_in(&root, "xcrun", &args)?;
        let base = if mac {
            app.join("Contents")
        } else {
            app.clone()
        };
        super::sign_frameworks(&base, "-", false)?;
        let image = base.join("Frameworks/Tiles.framework");
        run(
            "codesign",
            &strings(&["--verify", "--strict", image.to_str().unwrap()]),
        )?;
        if mac {
            run(exe.to_str().unwrap(), &[])?;
            let manifest = package.join("Package.swift");
            let original = fs::read_to_string(&manifest)?;
            fs::write(
                &manifest,
                original.replace(
                    "dependencies:[\"Tiles\"],resources:[.copy(\"marker\")]",
                    "exclude:[\"marker\"]",
                ),
            )?;
            fs::write(
                sources.join("Maps.swift"),
                "public func value() -> Int32 { 0 }",
            )?;
            let mut warm = Graph::default();
            warm.select(&root)?;
            warm.build(&ctx, &root.join("Package.resolved"), &mut vec![])?;
            assert!(warm.frameworks.is_empty() && warm.bundles.is_empty());
            fs::write(manifest, original)?;
            fs::write(sources.join("Maps.swift"), swift)?;
        }
    }
    Ok(())
}

#[test]
fn shared_and_destination_products_must_be_distinct() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    for dir in ["apple", "ios"] {
        let package = root.join(dir).join("SDK/Lexicon");
        fs::create_dir_all(&package).unwrap();
        fs::write(package.join("Package.swift"), "").unwrap();
    }
    let mut graph = Graph::default();
    graph.select(&root.join("macos")).unwrap();
    assert!(graph.has_packages());
    let error = Graph::default().select(&root.join("ios")).unwrap_err();
    for dir in ["apple", "ios"] {
        assert!(error.contains(&format!("{dir}/SDK/Lexicon")), "{error}");
    }
}

#[cfg(unix)]
#[test]
#[ignore = "compiles a linked library and its resources for the iOS Simulator"]
fn linked_swift_library_rebuilds_with_its_resources() -> crate::Result<()> {
    if let Some(app) = std::env::var_os("EXACT_TEST_EDITOR") {
        let app = Path::new(&app);
        exact_module_schema::local::load(app, "local/kana", exact_module_schema::Target::Ios)?;
        let root = app.canonicalize()?.ancestors().nth(2).unwrap().to_owned();
        let mut graph = Graph::default();
        graph.select(&app.join("modules/kana/ios"))?;
        let sdk = run(
            "xcrun",
            &strings(&["--sdk", "iphonesimulator", "--show-sdk-path"]),
        )?;
        let ctx = Build {
            out: &root,
            cache: &root,
            resources: &root,
            sdk: &sdk,
            sdk_name: "iphonesimulator",
            triple: "arm64-apple-ios17.0-simulator",
            has_exact_modules: false,
        };
        let mut links = vec![];
        graph.build(&ctx, &root.join("Package.resolved"), &mut links)?;
        let symbols = run("xcrun", &strings(&["nm", &links[0]]))?;
        let version =
            fs::read_to_string(root.join("Packages/TypingCore/Sources/TypingCore/rules.txt"))?;
        assert!(symbols.contains(&format!("{version}Rule")));
        let bundle = graph.bundles.values().next().unwrap();
        assert_eq!(fs::read_to_string(bundle.join("rules.txt"))?, version);
        return Ok(());
    }
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    fs::write(root.join("package.json"), r#"{"workspaces":["apps/*"]}"#)?;
    let editor = root.join("apps/editor");
    let provider = editor.join("modules/kana/apple");
    fs::create_dir_all(provider.join("SDK"))?;
    let package = root.join("Packages/TypingCore");
    let sources = package.join("Sources/TypingCore");
    fs::create_dir_all(&sources)?;
    std::os::unix::fs::symlink(
        "../../../../../../Packages/TypingCore",
        provider.join("SDK/TypingCore"),
    )?;
    fs::write(
        package.join("Package.swift"),
        r#"// swift-tools-version: 5.9
import PackageDescription
let package = Package(
  name: "TypingCore",
  products: [.library(name: "TypingCore", targets: ["TypingCore"])],
  targets: [.target(name: "TypingCore", resources: [.copy("rules.txt")])]
)
"#,
    )?;
    fs::write(editor.join("app.json"), r#"{"packages":["local/kana"]}"#)?;
    fs::write(provider.join("Kana.swift"), "import TypingCore")?;
    fs::write(
        provider.with_file_name("module.contract"),
        "module:\n  read level() -> number\n",
    )?;
    // Run each build in its own process so other tests keep their working directory.
    for (cwd, app, version) in [(&root, "apps/editor", "first"), (&editor, ".", "second")] {
        fs::write(
            sources.join("Kana.swift"),
            format!("public func {version}Rule() {{}}"),
        )?;
        fs::write(sources.join("rules.txt"), version)?;
        assert!(std::process::Command::new(std::env::current_exe()?)
            .current_dir(cwd)
            .env("EXACT_TEST_EDITOR", app)
            .args([
                "linked_swift_library_rebuilds_with_its_resources",
                "--ignored"
            ])
            .status()?
            .success());
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn linked_products_keep_their_provider_paths() -> crate::Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    fs::write(root.join("package.json"), r#"{"workspaces":["apps/*"]}"#)?;
    let app = root.join("apps/editor");
    let module = app.join("modules/kana");
    let package = root.join("Packages/TypingCore");
    fs::create_dir_all(&package)?;
    fs::write(package.join("Package.swift"), "")?;
    for dir in ["apple", "ios"] {
        let sdk = module.join(dir).join("SDK");
        fs::create_dir_all(&sdk)?;
        std::os::unix::fs::symlink(&package, sdk.join("TypingCore"))?;
    }
    let duplicate = Graph::default().select(&module.join("ios")).unwrap_err();
    let mut graph = Graph::default();
    graph.select(&module.join("macos"))?;
    let refusal = graph
        .stage_library(
            &app,
            &root.join("snapshot"),
            &app.join("modules/Package.resolved"),
            |_| unreachable!(),
        )
        .unwrap_err();
    for dir in ["apple", "ios"] {
        assert!(
            duplicate.contains(&format!("{dir}/SDK/TypingCore")),
            "{duplicate}"
        );
    }
    assert!(refusal.contains("linked Swift library"), "{refusal}");
    Ok(())
}
