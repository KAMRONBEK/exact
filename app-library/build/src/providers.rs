//! Resolve a package before choosing a compiler. Host-specific providers share
//! the declaration in the package root with the other native hosts.
use super::*;

pub(super) fn module_folder(dir: &Path) -> Option<&Path> {
    if dir.join("module.contract").is_file() {
        Some(dir)
    } else if matches!(dir.file_name()?.to_str()?, "linux" | "windows")
        && dir.parent()?.join("module.contract").is_file()
    {
        dir.parent()
    } else {
        None
    }
}

pub(super) fn provider_package(file: &Path) -> Option<String> {
    let folder = module_folder(file.parent()?)?;
    let slug = folder.file_name()?.to_str()?;
    let scope = if folder.parent()?.ends_with("packages") {
        "@exact"
    } else {
        "local"
    };
    Some(format!("{scope}/{slug}"))
}

fn sdk_root() -> PathBuf {
    std::env::var_os("EXACT_TOOLCHAIN_ROOT")
        .map(PathBuf::from)
        .or_else(|| {
            let exe = std::env::current_exe().ok()?;
            let bin = exe.parent()?;
            let root = bin.parent()?;
            (bin.ends_with("bin") && root.join("modules/packages").is_dir())
                .then(|| root.to_owned())
        })
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .ancestors()
                .nth(2)
                .unwrap()
                .to_owned()
        })
}

impl Host {
    pub fn for_target(target: Option<&str>) -> Self {
        Self::ALL
            .iter()
            .copied()
            .find(|host| Some(host.id()) == target)
            .unwrap_or(Self::Hostless)
    }

    pub fn from_triple(target: &str) -> Self {
        if target.contains("windows") {
            Self::Windows
        } else if target.contains("android") {
            Self::Android
        } else if target.contains("linux") {
            Self::Linux
        } else if target.contains("darwin") {
            Self::Macos
        } else if target.contains("watchos") {
            Self::Watchos
        } else if target.contains("ios") {
            Self::Ios
        } else if target.starts_with("wasm") {
            Self::Web
        } else {
            Self::Hostless
        }
    }
}

pub fn provider_roots_for(app: &Path, host: Host) -> Vec<(String, PathBuf)> {
    let Some(manifest) = fs::read(app.join("app.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
    else {
        return Vec::new();
    };
    provider_roots_in(app, host, &manifest)
}

fn provider_roots_in(
    app: &Path,
    host: Host,
    manifest: &serde_json::Value,
) -> Vec<(String, PathBuf)> {
    manifest["packages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let name = p.as_str()?;
            Some((name.to_owned(), provider_root(app, host, name)?))
        })
        .collect()
}

/// Whether `reason` only says that the package `name` has no implementation for `target`, and a
/// compiled entry is one. Another reason, such as a host without child processes, stands.
pub fn supplies_missing(app: &Path, target: &str, name: &str, reason: &str) -> bool {
    reason.starts_with(&format!("{name} needs a {target} implementation under "))
        && provider_root(app, Host::for_target(Some(target)), name).is_some()
}

pub fn provider_root(app: &Path, host: Host, name: &str) -> Option<PathBuf> {
    let (scope, slug) = name.split_once('/')?;
    if slug.is_empty()
        || !slug
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return None;
    }
    let root = match scope {
        "local" => app.join("modules").join(slug),
        "@exact" => sdk_root().join("modules/packages").join(slug),
        _ => return None,
    };
    if !root.join("module.contract").is_file() {
        return None;
    }
    let has_code = |p: &Path| {
        Language::ALL
            .iter()
            .any(|lang| p.join(lang.file_name()).is_file())
    };
    if has_code(&root) {
        Some(root)
    } else if matches!(host, Host::Linux | Host::Windows) && has_code(&root.join(host.id())) {
        Some(root.join(host.id()))
    } else {
        None
    }
}

/// An adapter and a compiled entry would both own the same operations.
pub fn provider_conflict(root: &Path, host: Host) -> Option<String> {
    let entry = Language::ALL
        .into_iter()
        .map(|l| l.file_name())
        .find(|f| root.join(f).is_file())?;
    let mut folders = vec![host.id()];
    if matches!(host, Host::Ios | Host::Macos) {
        folders.push("apple");
    }
    for folder in folders {
        for file in fs::read_dir(root.join(folder))
            .into_iter()
            .flatten()
            .flatten()
        {
            let path = file.path();
            let name = path.file_name()?.to_str()?;
            let adapter = match host {
                Host::Web => matches!(name, "index.js" | "index.mjs" | "index.ts"),
                Host::Ios | Host::Macos | Host::Watchos => name.ends_with(".swift"),
                Host::Android => name.ends_with(".kt"),
                Host::Windows | Host::Linux => {
                    name == "lib.rs" || Language::ALL.iter().any(|l| name == l.file_name())
                }
                _ => false,
            };
            if adapter && path.is_file() {
                return Some(format!(
                    "{} contains both {entry} and {folder}/{name}. Keep one provider for {}.",
                    root.display(),
                    host.id()
                ));
            }
        }
    }
    None
}

pub(super) fn detect_for_target(
    app: &Path,
    target: &str,
) -> Result<Vec<(Language, PathBuf)>, String> {
    detect(app, Host::from_triple(target))
}

pub(super) fn detect(app: &Path, host: Host) -> Result<Vec<(Language, PathBuf)>, String> {
    detect_in(app, host, None)
}

pub(super) fn detect_in(
    app: &Path,
    host: Host,
    manifest: Option<&serde_json::Value>,
) -> Result<Vec<(Language, PathBuf)>, String> {
    let mut found = Vec::new();
    let providers = match manifest {
        Some(m) => provider_roots_in(app, host, m),
        None => provider_roots_for(app, host),
    };
    for (_, root) in &providers {
        if let Some(reason) = provider_conflict(root, host) {
            return Err(reason);
        }
    }
    for folder in std::iter::once(app).chain(providers.iter().map(|(_, dir)| dir.as_path())) {
        for lang in Language::ALL {
            let path = folder.join(lang.file_name());
            if path.is_file() {
                found.push((lang, path));
            }
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_selected_host_builds_the_native_provider() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("app.json"), r#"{"packages":["local/stock"]}"#).unwrap();
        let stock = root.join("modules/stock");
        std::fs::create_dir_all(stock.join("linux")).unwrap();
        std::fs::write(
            stock.join("module.contract"),
            "module:\n  async tally() -> number\n",
        )
        .unwrap();
        let entry = stock.join("linux/app.rs");
        std::fs::write(&entry, "exact_app::export!(Count: tally);").unwrap();
        assert_eq!(
            detect_all_for(root, Host::Linux).unwrap(),
            [(Language::Rust, entry)]
        );
        assert!(detect_all_for(root, Host::Macos).unwrap().is_empty());
        assert!(detect_all_for(root, Host::Web).unwrap().is_empty());
    }

    fn stock(app: &Path, host: &str, code: &str) {
        fs::write(app.join("app.json"), r#"{"packages":["local/stock"]}"#).unwrap();
        let root = app.join("modules/stock");
        fs::create_dir_all(root.join(host)).unwrap();
        fs::write(
            root.join("module.contract"),
            "module:\n  async tally() -> number\n",
        )
        .unwrap();
        fs::write(root.join(host).join("app.rs"), code).unwrap();
    }

    #[test]
    fn one_provider_per_host_owns_the_operation() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        for target in ["linux", "windows"] {
            stock(app, target, "exact_app::export!(Count: tally);");
        }
        for host in [Host::Linux, Host::Windows] {
            let code = desktop::check_desktop(
                app,
                host,
                &serde_json::Value::Null,
                &["local/stock.tally".into()],
            )
            .unwrap();
            assert!(code.is_some());
        }
    }

    #[test]
    fn a_desktop_entry_contributes_no_exports_or_services_to_mobile() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        fs::write(app.join("app.c"), "EXACT_EXPORT(App, value);").unwrap();
        stock(
            app,
            "windows",
            "exact_app::export!(Count: tally);\nfn read() { exact_app::files::dirs(); }",
        );
        assert_eq!(sources(app, Host::Ios).unwrap(), ["value"]);
        assert!(!services_need(app, &serde_json::Value::Null, Host::Android).files);
    }

    #[test]
    fn a_platform_adapter_cannot_be_shadowed() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        stock(app, "", "exact_app::export!(Count: tally);");
        let root = app.join("modules/stock");
        for (host, file) in [
            (Host::Web, "index.ts"),
            (Host::Macos, "Provider.swift"),
            (Host::Android, "Provider.kt"),
        ] {
            let folder = root.join(host.id());
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join(file), "").unwrap();
            let reason = detect_all_for(app, host).unwrap_err();
            assert!(
                reason.contains(file) && reason.contains("app.rs"),
                "{reason}"
            );
        }
    }

    #[test]
    fn build_folders_include_the_scope() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        stock(app, "", "");
        let other = app.join("sdk/modules/packages/stock");
        fs::create_dir_all(&other).unwrap();
        fs::write(other.join("module.contract"), "").unwrap();
        assert_ne!(
            library_work(app, &app.join("modules/stock/app.rs")),
            library_work(app, &other.join("app.rs"))
        );
    }

    #[test]
    fn direct_exports_are_local_to_the_package() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        stock(
            app,
            "",
            "exact_app::export!(direct: score);\nfn score() -> f64 { 1.0 }",
        );
        let deck = app.join("modules/deck");
        fs::create_dir_all(&deck).unwrap();
        for file in ["app.rs", "module.contract"] {
            fs::copy(app.join("modules/stock").join(file), deck.join(file)).unwrap();
        }
        fs::write(
            app.join("app.json"),
            r#"{"packages":["local/stock","local/deck"]}"#,
        )
        .unwrap();
        fs::write(
            app.join("app.contract"),
            "component App:\n  view:\n    text \"ok\"\n",
        )
        .unwrap();
        let surface = direct::inspect(app, Host::Web).unwrap();
        assert_eq!(surface.owners, [0, 1]);
        assert_eq!(surface.functions[0].name, "$local$stock$score");
        assert_eq!(surface.functions[1].name, "$local$deck$score");
    }
}
