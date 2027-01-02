//! Parses and validates an optional `Cargo.toml` beside `app.rs` and syncs its `Cargo.lock`
//! (LLP 1279.000 D2). Authors own dependency and feature selection.

use std::fs;
use std::path::{Path, PathBuf};

/// Validated author dependency tables ready to merge into the generated `package/Cargo.toml`.
#[derive(Clone, Debug, Default)]
pub(crate) struct AuthorManifest {
    /// Whether `app/Cargo.toml` exists.
    pub present: bool,
    pub features: toml::Table,
    /// Validated `[dependencies]` entries with canonicalized `path` values.
    pub dependencies: toml::Table,
    /// Validated `[target.<cfg>.dependencies]` tables with canonicalized `path` values.
    pub target: toml::Table,
    /// Extra files (`app/Cargo.toml`, `app/Cargo.lock`, and path dep `Cargo.toml`s) to watch.
    pub files: Vec<PathBuf>,
}

/// Reads and validates `<app>/Cargo.toml` if present.
pub(crate) fn load(app: &Path) -> Result<AuthorManifest, String> {
    let manifest_path = app.join("Cargo.toml");
    if !manifest_path.is_file() {
        return Ok(AuthorManifest::default());
    }
    let text = fs::read_to_string(&manifest_path)
        .map_err(|e| format!("{}: {e}", manifest_path.display()))?;
    let parsed: toml::Table = toml::from_str(&text)
        .map_err(|e| format!("Cargo.toml beside app.rs could not be parsed: {e}"))?;

    let mut out = AuthorManifest {
        present: true,
        features: toml::Table::new(),
        dependencies: toml::Table::new(),
        target: toml::Table::new(),
        files: vec![manifest_path.clone()],
    };
    let lock_path = app.join("Cargo.lock");
    if lock_path.is_file() {
        out.files.push(lock_path);
    }

    for (key, value) in parsed {
        match key.as_str() {
            "features" => {
                out.features = value
                    .as_table()
                    .ok_or("Cargo.toml needs a [features] table.")?
                    .clone();
            }
            "dependencies" => {
                let table = value.as_table().ok_or_else(|| {
                    "Cargo.toml beside app.rs must declare `[dependencies]` as a table.".to_owned()
                })?;
                out.dependencies = validate_deps(app, table, "[dependencies]", &mut out.files)?;
            }
            "target" => {
                let targets = value.as_table().ok_or_else(|| {
                    "Cargo.toml beside app.rs must declare `[target.<cfg>.dependencies]` as tables."
                        .to_owned()
                })?;
                for (cfg, cfg_val) in targets {
                    let cfg_table = cfg_val.as_table().ok_or_else(|| {
                        format!(
                            "Cargo.toml beside app.rs may contain only [features], [dependencies] and [target.<cfg>.dependencies], not `[target.{cfg}]`."
                        )
                    })?;
                    let mut out_cfg = toml::Table::new();
                    for (sub_key, sub_val) in cfg_table {
                        if sub_key != "dependencies" {
                            return Err(format!(
                                "Cargo.toml beside app.rs may contain only [features], [dependencies] and [target.<cfg>.dependencies], not `[target.{cfg}.{sub_key}]`."
                            ));
                        }
                        let sub_table = sub_val.as_table().ok_or_else(|| {
                            format!(
                                "Cargo.toml beside app.rs must declare `[target.{cfg}.dependencies]` as a table."
                            )
                        })?;
                        let deps = validate_deps(
                            app,
                            sub_table,
                            &format!("[target.{cfg}.dependencies]"),
                            &mut out.files,
                        )?;
                        out_cfg.insert("dependencies".into(), toml::Value::Table(deps));
                    }
                    if !out_cfg.is_empty() {
                        out.target.insert(cfg.clone(), toml::Value::Table(out_cfg));
                    }
                }
            }
            other => {
                return Err(format!(
                    "Cargo.toml beside app.rs may contain only [features], [dependencies] and [target.<cfg>.dependencies], not `[{other}]`."
                ));
            }
        }
    }

    Ok(out)
}

fn validate_deps(
    app: &Path,
    table: &toml::Table,
    section: &str,
    files: &mut Vec<PathBuf>,
) -> Result<toml::Table, String> {
    let mut out = toml::Table::new();
    for (name, spec) in table {
        if matches!(
            name.as_str(),
            "exact-app"
                | "exact_app"
                | "exact-types"
                | "exact_types"
                | "exact-packages"
                | "exact_packages"
        ) {
            return Err(format!(
                "Cargo.toml beside app.rs cannot override `{name}` in {section}; Exact supplies it."
            ));
        }
        let rewritten = match spec {
            toml::Value::Table(dep) => {
                let mut dep = dep.clone();
                if let Some(pkg) = dep.get("package").and_then(toml::Value::as_str) {
                    if matches!(pkg, "exact-app" | "exact-types" | "exact-packages") {
                        return Err(format!(
                            "Cargo.toml beside app.rs cannot override `{pkg}` in {section}; Exact supplies it."
                        ));
                    }
                }
                if let Some(path_val) = dep.get("path") {
                    let raw = path_val.as_str().ok_or_else(|| {
                        format!(
                            "Cargo.toml beside app.rs: dependency `{name}` in {section} must set `path` to a string."
                        )
                    })?;
                    let joined = app.join(raw);
                    let canon = joined.canonicalize().map_err(|e| {
                        format!(
                            "Cargo.toml beside app.rs: path dependency `{name}` ({raw}) could not be found: {e}"
                        )
                    })?;
                    let dep_manifest = canon.join("Cargo.toml");
                    if dep_manifest.is_file() && !files.contains(&dep_manifest) {
                        files.push(dep_manifest);
                    }
                    dep.insert(
                        "path".into(),
                        toml::Value::try_from(&canon).map_err(|e| e.to_string())?,
                    );
                }
                toml::Value::Table(dep)
            }
            other => other.clone(),
        };
        out.insert(name.clone(), rewritten);
    }
    Ok(out)
}

impl AuthorManifest {
    /// Renders the merged `[dependencies]` (including Exact's `exact-app` and `exact-types`) and
    /// any `[target.<cfg>.dependencies]` sections as valid TOML.
    pub(crate) fn render_dependencies(&self, sdk_path: &Path) -> Result<String, String> {
        let mut deps = toml::Table::new();
        let mut exact_app = toml::Table::new();
        exact_app.insert(
            "path".into(),
            toml::Value::try_from(sdk_path).map_err(|e| e.to_string())?,
        );
        deps.insert("exact-app".into(), toml::Value::Table(exact_app));
        let mut exact_types = toml::Table::new();
        exact_types.insert("path".into(), toml::Value::String("types".into()));
        deps.insert("exact-types".into(), toml::Value::Table(exact_types));
        let mut exact_packages = toml::Table::new();
        exact_packages.insert("path".into(), toml::Value::String("packages".into()));
        deps.insert("exact-packages".into(), toml::Value::Table(exact_packages));
        for (name, spec) in &self.dependencies {
            deps.insert(name.clone(), spec.clone());
        }
        let mut root = toml::Table::new();
        root.insert("dependencies".into(), toml::Value::Table(deps));
        if !self.features.is_empty() {
            root.insert("features".into(), toml::Value::Table(self.features.clone()));
        }
        if !self.target.is_empty() {
            root.insert("target".into(), toml::Value::Table(self.target.clone()));
        }
        toml::to_string(&root).map_err(|e| e.to_string())
    }

    /// Prepares `package/Cargo.lock` from `<app>/Cargo.lock` before running Cargo.
    /// In release builds with `app/Cargo.toml`, requires `<app>/Cargo.lock` to exist.
    pub(crate) fn sync_lock_before(
        &self,
        app: &Path,
        package: &Path,
        release: bool,
    ) -> Result<(), String> {
        if !self.present {
            return Ok(());
        }
        let author_lock = app.join("Cargo.lock");
        let pkg_lock = package.join("Cargo.lock");
        if author_lock.is_file() {
            let text = fs::read_to_string(&author_lock)
                .map_err(|e| format!("{}: {e}", author_lock.display()))?;
            crate::write_changed(&pkg_lock, &text)?;
            Ok(())
        } else if release {
            let _ = fs::remove_file(&pkg_lock);
            Err("A release build with Cargo.toml beside app.rs requires Cargo.lock; run `exact check` or `exact dev` to create it.".into())
        } else {
            Ok(())
        }
    }

    /// Writes Cargo's updated `package/Cargo.lock` back to `<app>/Cargo.lock` in dev/check builds.
    pub(crate) fn sync_lock_after(
        &self,
        app: &Path,
        package: &Path,
        release: bool,
    ) -> Result<(), String> {
        if !self.present || release {
            return Ok(());
        }
        let pkg_lock = package.join("Cargo.lock");
        if pkg_lock.is_file() {
            let text = fs::read_to_string(&pkg_lock)
                .map_err(|e| format!("{}: {e}", pkg_lock.display()))?;
            crate::write_changed(&app.join("Cargo.lock"), &text)?;
        }
        Ok(())
    }
}

#[test]
fn capture_features_select_only_requested_bindings() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("Cargo.toml"),
        include_str!("../../../modules/schema/src/local/install/window-capture/Cargo.toml.in"),
    )
    .unwrap();
    let manifest = load(dir.path())
        .unwrap()
        .render_dependencies(dir.path())
        .unwrap();
    let parsed: toml::Table = toml::from_str(&manifest).unwrap();
    assert_eq!(parsed["features"]["default"].as_array().unwrap().len(), 0);
    assert!(parsed["features"]["audio"]
        .as_array()
        .unwrap()
        .contains(&toml::Value::from("dep:windows-core")));
}
