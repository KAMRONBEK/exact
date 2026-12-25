use super::*;

pub fn catalogue_archive(simulator: bool, directory: &str, piece: &str) -> Result<PathBuf> {
    Ok(catalogue::read(simulator)?
        .join(directory)
        .join(catalogue::target(simulator))
        .join("release")
        .join(format!("libexact_apple_{piece}.a")))
}

pub(super) fn cargo_home(
    workspace: &Path,
    env: &BTreeMap<std::ffi::OsString, std::ffi::OsString>,
) -> Option<PathBuf> {
    let home = |key: &str| env.get(std::ffi::OsStr::new(key)).map(PathBuf::from);
    home("CARGO_HOME")
        .or_else(|| home("HOME").map(|p| p.join(".cargo")))
        .map(|path| workspace.join(path))
}

/// Preserve readable locations without embedding checkout or generated-directory names.
pub(super) fn source_paths(args: &mut Vec<String>, out: &Path, sdk: &str) {
    for (from, to) in [
        (root().display().to_string(), "exact3"),
        (out.display().to_string(), "exact3/generated/apple"),
        (sdk.to_string(), "sdk"),
    ] {
        for flag in ["-file-prefix-map", "-debug-prefix-map"] {
            args.extend([flag.into(), format!("{from}={to}")]);
        }
    }
    args.extend(strings(&["-file-compilation-dir", "exact3"]));
}

pub(super) fn link_paths(args: &mut Vec<String>) {
    args.extend(strings(&["-Xlinker", "-oso_prefix", "-Xlinker"]));
    args.push(format!("{}/", root().display()));
}

/// Runtime availability alone cannot hide UIKit declarations from an older SDK.
pub(super) fn sdk_version(sdk: &str) -> Result<(u32, u32)> {
    #[derive(serde::Deserialize)]
    struct Settings<'a> {
        #[serde(rename = "Version")]
        version: &'a str,
    }

    let path = Path::new(sdk).join("SDKSettings.json");
    let invalid =
        |e: &dyn std::fmt::Display| Failure::Environment(format!("{}: {e}", path.display()));
    let bytes = fs::read(&path).map_err(|e| invalid(&e))?;
    let settings: Settings = serde_json::from_slice(&bytes).map_err(|e| invalid(&e))?;
    let mut parts = settings.version.split('.');
    let number = |part: &str| part.parse::<u32>().map_err(|e| invalid(&e));
    let major = number(parts.next().unwrap_or_default())?;
    let minor = number(parts.next().unwrap_or("0"))?;
    Ok((major, minor))
}

/// Swift files that name declarations of iOS 27, with the first SDK that has them.
const SDK_SOURCES: [(&str, (u32, u32)); 4] = [
    ("panes/ReservedRegions", (27, 1)),
    ("panes/TabSidebar", (27, 0)),
    ("swift/ControllerBar", (27, 1)),
    ("tool/tests/navigation/WalkBars", (27, 1)),
];

/// The hatches whose UIKit controllers and settings no SDK before iOS 27.1 declares.
pub(super) fn admit_hatches(
    owner: &swift_hooks::window_hooks::OwnerPolicy,
    sdk: &str,
) -> Result<()> {
    let hatches: Vec<_> = [
        (owner.arrangement, "`arranged-panes`"),
        (owner.route_bar, "`navigation-bar`"),
    ]
    .into_iter()
    .filter_map(|(used, name)| used.then_some(name))
    .collect();
    if hatches.is_empty() {
        return Ok(());
    }
    let (major, minor) = sdk_version(sdk)?;
    reject_if!((major, minor) < (27, 1) => Failure::Environment(format!(
        "Hatches that need the iOS 27.1 SDK or later: {}. The selected Xcode has the iOS {major}.{minor} SDK. Select Xcode 27.1 or later.",
        hatches.join(", ")
    )));
    Ok(())
}

pub fn fold_sdk_source(sdk: &str) -> Result<PathBuf> {
    let source = if sdk_version(sdk)? >= (27, 1) {
        "FoldHinge.swift"
    } else {
        "FoldContinuous.swift"
    };
    Ok(root().join("apple/fold").join(source))
}

/// The list fixture's answers for its in-process check: each page and the search, from the
/// app's own data, answered at once.
pub(super) fn list_fixtures(app_dir: &Path) -> Result<String> {
    let row = |prefix: &str, file: &str| -> Result<serde_json::Value> {
        let body = fs::read_to_string(app_dir.join("data").join(file))?;
        Ok(serde_json::json!({"prefix": prefix, "method": "GET", "body": body}))
    };
    let mut rows = (1..=4)
        .map(|n| {
            row(
                &format!("https://list.example/rows/{n}"),
                &format!("page-{n}.json"),
            )
        })
        .collect::<Result<Vec<_>>>()?;
    rows.push(row("https://list.example/search/", "search.json")?);
    Ok(serde_json::Value::Array(rows).to_string())
}

#[doc(hidden)]
pub fn build_scroll_only_automation_seed(app: &str, source: &Path) -> Result<Product> {
    Options::release(true).link_standalone(app, source, BuildAction::LinkScrollOnlyAutomationSeed)
}

pub(super) trait SwiftFiles {
    fn swift(&mut self, enabled: bool, source: &str);
    /// Add a file of [`SDK_SOURCES`] when the SDK has what it names. Another file holds the
    /// answer for an older SDK.
    fn sdk_swift(&mut self, enabled: bool, source: &str, sdk: &str) -> Result<()>;
    fn group(&mut self, directory: &str, files: &[&str]);
}

impl SwiftFiles for Vec<PathBuf> {
    fn swift(&mut self, enabled: bool, source: &str) {
        debug_assert!(!SDK_SOURCES.iter().any(|(name, _)| *name == source));
        if enabled {
            self.push(root().join(format!("apple/{source}.swift")));
        }
    }

    fn sdk_swift(&mut self, enabled: bool, source: &str, sdk: &str) -> Result<()> {
        let since = SDK_SOURCES.iter().find(|(name, _)| *name == source);
        let (_, since) = since.ok_or("a source that needs an SDK is in SDK_SOURCES")?;
        if enabled && sdk_version(sdk)? >= *since {
            self.push(root().join(format!("apple/{source}.swift")));
        }
        Ok(())
    }

    fn group(&mut self, directory: &str, files: &[&str]) {
        let base = root().join("apple").join(directory);
        self.extend(files.iter().map(|name| base.join(format!("{name}.swift"))));
    }
}

#[cfg(test)]
#[path = "paths_tests.rs"]
mod tests;
