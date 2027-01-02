//! Gradle-free Maven/Gradle package resolver, AAR/JAR unpacker, lock file (`kotlin.lock.json`),
//! and `code.kotlin` configuration loader for `app.kt` (LLP 1279 D6).

mod cinterop;
mod gradle_module;
mod pom;
mod unpack;
mod version;

pub(crate) use cinterop::KotlinCinterop;

#[cfg(test)]
mod tests;

use gradle_module::{parse_gradle_module, select_variant, GradleTarget};
use pom::parse_and_resolve_pom;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use unpack::ingest_artifact_named;
pub(crate) use unpack::{ingest_artifact, sha256_hex};
pub use version::cmp_maven_version;
use version::{
    parse_maven_metadata_versions, validate_coord_segment, validate_group, validate_relative_path,
    VersionReq,
};

const DEFAULT_REPOS: &[&str] = &[
    "https://repo1.maven.org/maven2",
    "https://dl.google.com/dl/android/maven2",
];

pub(crate) const LOCK_FILE: &str = "kotlin.lock.json";
const GRADLE_METADATA_MARKER: &str = "published-with-gradle-metadata";

/// One manifest placeholder value under `code.kotlin.manifestPlaceholders`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ManifestPlaceholder {
    Literal(String),
    Env(String),
}

/// Parsed `code.kotlin` settings from `<app>/app.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct KotlinConfig {
    pub(crate) sources: Vec<PathBuf>,
    pub(crate) dependencies: Vec<String>,
    pub(crate) repositories: Vec<String>,
    pub(crate) local_jars: Vec<PathBuf>,
    pub(crate) plugins: Vec<String>,
    pub(crate) coroutines: Option<bool>,
    pub(crate) flags: Vec<String>,
    pub(crate) cinterop: Vec<KotlinCinterop>,
    pub(crate) frameworks: Vec<String>,
    pub(crate) manifest_placeholders: BTreeMap<String, ManifestPlaceholder>,
    pub(crate) watch: Vec<PathBuf>,
}

/// One unpacked JAR or AAR artifact with all of its Android/JVM contributions preserved.
#[derive(Clone, Debug, serde::Serialize)]
pub(crate) struct StagedArtifact {
    pub(crate) coordinate: String,
    pub(crate) group: String,
    pub(crate) artifact: String,
    pub(crate) version: String,
    pub(crate) packaging: String,
    pub(crate) jars: Vec<PathBuf>,
    pub(crate) manifest: Option<PathBuf>,
    pub(crate) res_dir: Option<PathBuf>,
    pub(crate) assets_dir: Option<PathBuf>,
    pub(crate) services_dir: Option<PathBuf>,
    pub(crate) proguard_files: Vec<PathBuf>,
    pub(crate) jni_libs: BTreeMap<String, Vec<PathBuf>>,
}

/// Resolved JVM/Android artifacts staged for `kotlinc`, `D8`/`R8`, AAR merging, and hostless
/// `URLClassLoader`.
#[derive(Clone, Debug, Default)]
pub(crate) struct ResolvedKotlinDeps {
    pub(crate) classpath_jars: Vec<PathBuf>,
    pub(crate) jni_libs: BTreeMap<String, Vec<PathBuf>>,
    pub(crate) artifacts: Vec<StagedArtifact>,
    pub(crate) watch_files: Vec<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Coord {
    pub(super) group: String,
    pub(super) artifact: String,
    pub(super) version: String,
    pub(super) classifier: Option<String>,
    pub(super) packaging: Option<String>,
}

impl Coord {
    fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        let (coords, packaging) = match trimmed.split_once('@') {
            Some((c, ext)) if !ext.is_empty() => {
                validate_coord_segment(ext, "packaging")?;
                (c, Some(ext.to_owned()))
            }
            Some(_) => {
                return Err(format!(
                    "app.json: invalid Maven coordinate `{raw}`; expected `group:artifact:version`."
                ))
            }
            None => (trimmed, None),
        };
        let parts: Vec<&str> = coords.split(':').collect();
        if parts.len() != 3 && parts.len() != 4 {
            return Err(format!(
                "app.json: invalid Maven coordinate `{raw}`; expected `group:artifact:version`."
            ));
        }
        if parts.iter().any(|p| p.trim().is_empty()) {
            return Err(format!(
                "app.json: invalid Maven coordinate `{raw}`; empty coordinate segment."
            ));
        }
        let group = parts[0].trim();
        let artifact = parts[1].trim();
        let version = parts[2].trim();
        validate_group(group)?;
        validate_coord_segment(artifact, "artifactId")?;
        // Allow version ranges `[1.0,2.0)` and dynamic `+` in dependency declarations.
        let _ = VersionReq::parse(version)?;
        let classifier = match parts.get(3) {
            Some(c) => {
                let c = c.trim();
                validate_coord_segment(c, "classifier")?;
                Some(c.to_owned())
            }
            None => None,
        };
        Ok(Self {
            group: group.to_owned(),
            artifact: artifact.to_owned(),
            version: version.to_owned(),
            classifier,
            packaging,
        })
    }

    pub(super) fn validate_exact(&self) -> Result<(), String> {
        validate_group(&self.group)?;
        validate_coord_segment(&self.artifact, "artifactId")?;
        validate_coord_segment(&self.version, "version")?;
        if let Some(c) = &self.classifier {
            validate_coord_segment(c, "classifier")?;
        }
        if let Some(p) = &self.packaging {
            validate_coord_segment(p, "packaging")?;
        }
        Ok(())
    }

    fn ga(&self) -> String {
        match &self.classifier {
            Some(c) => format!("{}:{}:{c}", self.group, self.artifact),
            None => format!("{}:{}", self.group, self.artifact),
        }
    }

    pub(super) fn canonical(&self) -> String {
        match &self.classifier {
            Some(c) => format!("{}:{}:{}:{c}", self.group, self.artifact, self.version),
            None => format!("{}:{}:{}", self.group, self.artifact, self.version),
        }
    }

    pub(super) fn rel_dir(&self) -> String {
        format!(
            "{}/{}/{}",
            self.group.replace('.', "/"),
            self.artifact,
            self.version
        )
    }

    pub(super) fn file_name(&self, ext: &str) -> String {
        match &self.classifier {
            Some(c) => format!("{}-{}-{c}.{ext}", self.artifact, self.version),
            None => format!("{}-{}.{ext}", self.artifact, self.version),
        }
    }
}

/// Loads `code.kotlin` (plus matching host override) from `<app>/app.json`.
pub(crate) fn load_kotlin_config(app: &Path, target: &str) -> Result<KotlinConfig, String> {
    let app_canon = app.canonicalize().unwrap_or_else(|_| app.to_path_buf());
    let mut cfg = KotlinConfig::default();
    let author_manifest = app_canon.join("AndroidManifest.xml");
    if author_manifest.is_file() {
        cfg.watch.push(author_manifest);
    }
    let manifest_path = crate::code_config::manifest_path(&app_canon);
    if !manifest_path.is_file() {
        return Ok(cfg);
    }
    let text = fs::read_to_string(&manifest_path)
        .map_err(|e| format!("{}: {e}", manifest_path.display()))?;
    let json: Value = serde_json::from_str(&text)
        .map_err(|e| format!("{} could not be parsed: {e}", manifest_path.display()))?;
    let Some(section) = json.pointer("/code/kotlin") else {
        return Ok(cfg);
    };
    let obj = section
        .as_object()
        .ok_or_else(|| "app.json: `code.kotlin` must be an object.".to_owned())?;

    cfg.watch.push(manifest_path);
    merge_kotlin_layer(&app_canon, "kotlin", obj, &mut cfg)?;

    let host_key = if target.starts_with("wasm32") {
        Some("web")
    } else if target.contains("android") {
        Some("android")
    } else if target.contains("-apple-darwin") {
        Some("macos")
    } else if target.contains("-apple-ios") {
        Some("ios")
    } else if target.contains("-apple-watchos") {
        Some("watchos")
    } else if target.contains("linux") {
        Some("linux")
    } else if target.contains("windows") {
        Some("windows")
    } else {
        None
    };
    if let Some(hk) = host_key {
        if let Some(sub) = obj.get(hk) {
            let sub_obj = sub
                .as_object()
                .ok_or_else(|| format!("app.json: `code.kotlin.{hk}` must be an object."))?;
            merge_kotlin_layer(&app_canon, &format!("kotlin.{hk}"), sub_obj, &mut cfg)?;
        }
    }
    let dedup: BTreeSet<PathBuf> = cfg.watch.into_iter().collect();
    cfg.watch = dedup.into_iter().collect();
    Ok(cfg)
}

/// Resolves Android `code.kotlin[.android].manifestPlaceholders` from `<app>/app.json`, expanding
/// `{"env": "VAR"}` entries from the process environment.
pub fn kotlin_manifest_placeholders(app: &Path) -> Result<BTreeMap<String, String>, String> {
    let cfg = load_kotlin_config(app, "aarch64-linux-android")?;
    let mut resolved = BTreeMap::new();
    for (k, v) in cfg.manifest_placeholders {
        let val = match v {
            ManifestPlaceholder::Literal(s) => s,
            ManifestPlaceholder::Env(var) => std::env::var(&var).map_err(|_| {
                format!(
                    "app.json: `code.kotlin.manifestPlaceholders.{k}` reads environment variable `{var}`, which is not set."
                )
            })?,
        };
        resolved.insert(k, val);
    }
    Ok(resolved)
}

fn merge_kotlin_layer(
    app: &Path,
    ctx: &str,
    obj: &serde_json::Map<String, Value>,
    out: &mut KotlinConfig,
) -> Result<(), String> {
    if let Some(sources) = obj.get("sources") {
        let arr = sources.as_array().ok_or_else(|| {
            format!("app.json: `code.{ctx}.sources` must be a list of file paths.")
        })?;
        for item in arr {
            let rel = item.as_str().ok_or_else(|| {
                format!("app.json: `code.{ctx}.sources` entries must be strings.")
            })?;
            let path = resolve_file(app, rel, &format!("code.{ctx}.sources"))?;
            if !out.sources.contains(&path) {
                out.sources.push(path.clone());
            }
            out.watch.push(path);
        }
    }
    if let Some(deps) = obj.get("dependencies") {
        let arr = deps.as_array().ok_or_else(|| {
            format!("app.json: `code.{ctx}.dependencies` must be a list of Maven coordinates.")
        })?;
        for item in arr {
            let spec = item.as_str().ok_or_else(|| {
                format!("app.json: `code.{ctx}.dependencies` entries must be strings.")
            })?;
            let _ = Coord::parse(spec)?;
            if !out.dependencies.iter().any(|d| d == spec) {
                out.dependencies.push(spec.to_owned());
            }
        }
    }
    if let Some(repos) = obj.get("repositories") {
        let arr = repos.as_array().ok_or_else(|| {
            format!("app.json: `code.{ctx}.repositories` must be a list of URLs or directories.")
        })?;
        for item in arr {
            let raw = item.as_str().ok_or_else(|| {
                format!("app.json: `code.{ctx}.repositories` entries must be strings.")
            })?;
            let repo = normalize_repo(app, raw, &format!("code.{ctx}.repositories"))?;
            if !out.repositories.contains(&repo) {
                out.repositories.push(repo);
            }
        }
    }
    if let Some(libs) = obj.get("libraries") {
        let arr = libs
            .as_array()
            .ok_or_else(|| format!("app.json: `code.{ctx}.libraries` must be a list."))?;
        for item in arr {
            let rel = item.as_str().ok_or_else(|| {
                format!("app.json: `code.{ctx}.libraries` entries must be paths to .klib files for Kotlin/Native or .jar or .aar files for the JVM or Android.")
            })?;
            let path = resolve_file(app, rel, &format!("code.{ctx}.libraries"))?;
            if !out.local_jars.contains(&path) {
                out.local_jars.push(path.clone());
            }
            out.watch.push(path);
        }
    }
    if let Some(plugins) = obj.get("plugins") {
        let arr = plugins
            .as_array()
            .ok_or_else(|| format!("app.json: `code.{ctx}.plugins` must be a list of strings."))?;
        for item in arr {
            let p = item.as_str().ok_or_else(|| {
                format!("app.json: `code.{ctx}.plugins` entries must be strings.")
            })?;
            if p.trim().is_empty() {
                return Err(format!(
                    "app.json: `code.{ctx}.plugins` cannot contain empty entries."
                ));
            }
            if !out.plugins.iter().any(|x| x == p) {
                out.plugins.push(p.to_owned());
            }
        }
    }
    if let Some(coro) = obj.get("coroutines") {
        let b = coro
            .as_bool()
            .ok_or_else(|| format!("app.json: `code.{ctx}.coroutines` must be a boolean."))?;
        out.coroutines = Some(b);
    }
    if let Some(flags) = obj.get("flags") {
        let arr = flags
            .as_array()
            .ok_or_else(|| format!("app.json: `code.{ctx}.flags` must be a list of strings."))?;
        for item in arr {
            let f = item
                .as_str()
                .ok_or_else(|| format!("app.json: `code.{ctx}.flags` entries must be strings."))?;
            if f.is_empty() || f.contains('\0') {
                return Err(format!(
                    "app.json: `code.{ctx}.flags` cannot contain empty or NUL flags."
                ));
            }
            out.flags.push(f.to_owned());
        }
    }
    if let Some(ci) = obj.get("cinterop") {
        cinterop::parse_cinterop_entries(app, ctx, ci, &mut out.cinterop, &mut out.watch)?;
    }
    if let Some(fws) = obj.get("frameworks") {
        cinterop::parse_frameworks(ctx, fws, &mut out.frameworks)?;
    }
    if let Some(phs) = obj.get("manifestPlaceholders") {
        let map = phs.as_object().ok_or_else(|| {
            format!("app.json: `code.{ctx}.manifestPlaceholders` must be an object.")
        })?;
        for (k, v) in map {
            if k == "applicationId" {
                return Err(format!(
                    "app.json: `code.{ctx}.manifestPlaceholders` cannot override `applicationId`; set `app.id` or `host.android.package` instead."
                ));
            }
            if k.is_empty()
                || !k
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
            {
                return Err(format!(
                    "app.json: invalid manifest placeholder name `{k}` under `code.{ctx}.manifestPlaceholders`."
                ));
            }
            let parsed = if let Some(s) = v.as_str() {
                ManifestPlaceholder::Literal(s.to_owned())
            } else if let Some(inner) = v.as_object() {
                if inner.len() == 1 {
                    if let Some(env_name) = inner.get("env").and_then(Value::as_str) {
                        if env_name.trim().is_empty() {
                            return Err(format!(
                                "app.json: `code.{ctx}.manifestPlaceholders.{k}.env` cannot be empty."
                            ));
                        }
                        ManifestPlaceholder::Env(env_name.to_owned())
                    } else {
                        return Err(format!(
                            "app.json: `code.{ctx}.manifestPlaceholders.{k}` must be a string or `{{\"env\": \"VAR\"}}`."
                        ));
                    }
                } else {
                    return Err(format!(
                        "app.json: `code.{ctx}.manifestPlaceholders.{k}` must be a string or `{{\"env\": \"VAR\"}}`."
                    ));
                }
            } else {
                return Err(format!(
                    "app.json: `code.{ctx}.manifestPlaceholders.{k}` must be a string or `{{\"env\": \"VAR\"}}`."
                ));
            };
            out.manifest_placeholders.insert(k.clone(), parsed);
        }
    }
    Ok(())
}

fn resolve_file(app: &Path, rel: &str, field: &str) -> Result<PathBuf, String> {
    let joined = app.join(rel);
    let canon = joined.canonicalize().map_err(|_| {
        format!("app.json: `{field}` names `{rel}`, which does not exist beside app.contract.")
    })?;
    if !canon.is_file() {
        return Err(format!(
            "app.json: `{field}` names `{rel}`, which is not a file."
        ));
    }
    Ok(canon)
}

fn normalize_repo(app: &Path, raw: &str, field: &str) -> Result<String, String> {
    let s = raw.trim().trim_end_matches('/');
    if s.starts_with("https://") || s.starts_with("http://") || s.starts_with("file://") {
        return Ok(s.to_owned());
    }
    let dir = app.join(s);
    let canon = dir.canonicalize().map_err(|_| {
        format!(
            "app.json: `{field}` names `{raw}`, which is neither a URL nor an existing directory."
        )
    })?;
    if !canon.is_dir() {
        return Err(format!(
            "app.json: `{field}` names `{raw}`, which is not a directory."
        ));
    }
    Ok(format!("file://{}", canon.display()))
}

/// Resolves bundled or local Kotlin compiler plugin flags (`-Xplugin=...`, plus optional runtime
/// jars such as `parcelize-runtime.jar`).
pub(crate) fn resolve_kotlin_plugins(
    app: &Path,
    kotlin_home: &Path,
    plugins: &[String],
) -> Result<(Vec<String>, Vec<PathBuf>), String> {
    let lib = kotlin_home.join("lib");
    let mut flags = Vec::new();
    let mut runtime_jars = Vec::new();
    for spec in plugins {
        if spec.starts_with("plugin:") {
            flags.push("-P".to_owned());
            flags.push(spec.clone());
            continue;
        }
        let bundled = match spec.as_str() {
            "serialization" | "kotlinx-serialization" => {
                Some(("kotlinx-serialization-compiler-plugin.jar", None))
            }
            "parcelize" => Some(("parcelize-compiler.jar", Some("parcelize-runtime.jar"))),
            "allopen" => Some(("allopen-compiler-plugin.jar", None)),
            "noarg" => Some(("noarg-compiler-plugin.jar", None)),
            "sam-with-receiver" => Some(("sam-with-receiver-compiler-plugin.jar", None)),
            "atomicfu" => Some(("atomicfu-compiler-plugin.jar", None)),
            "power-assert" => Some(("power-assert-compiler-plugin.jar", None)),
            _ => None,
        };
        if let Some((compiler_jar, rt_jar)) = bundled {
            let jar_path = lib.join(compiler_jar);
            if !jar_path.is_file() {
                return Err(format!(
                    "Kotlin compiler plugin `{spec}` needs {} inside EXACT_KOTLIN_HOME.",
                    jar_path.display()
                ));
            }
            flags.push(format!("-Xplugin={}", jar_path.display()));
            if let Some(rt) = rt_jar {
                let rt_path = lib.join(rt);
                if rt_path.is_file() {
                    runtime_jars.push(rt_path);
                }
            }
        } else {
            let path = resolve_file(app, spec, "code.kotlin.plugins")?;
            flags.push(format!("-Xplugin={}", path.display()));
        }
    }
    Ok((flags, runtime_jars))
}

/// Resolves Maven/Gradle coordinates (with `kotlin.lock.json`) and local `.jar`/`.aar` libraries.
pub(crate) fn resolve_dependencies(
    app: &Path,
    work: &Path,
    jar_tool: &Path,
    cfg: &KotlinConfig,
    target: &str,
    release: bool,
) -> Result<ResolvedKotlinDeps, String> {
    let mut out = ResolvedKotlinDeps::default();
    let extract_root = work.join("kotlin-maven-extracted");
    fs::create_dir_all(&extract_root).map_err(|e| format!("{}: {e}", extract_root.display()))?;

    // 1. Local .jar / .aar files listed under `code.kotlin.libraries`.
    for local in &cfg.local_jars {
        let bytes = fs::read(local).map_err(|e| format!("{}: {e}", local.display()))?;
        let digest = sha256_hex(&bytes);
        let ext = local
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("jar")
            .to_ascii_lowercase();
        let stem = local
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("local");
        ingest_artifact_named(
            local,
            &format!("local:{stem}:0"),
            "local",
            stem,
            "0",
            &ext,
            &digest,
            &extract_root,
            jar_tool,
            &mut out,
        )?;
        out.watch_files.push(local.clone());
    }

    if cfg.dependencies.is_empty() {
        return Ok(out);
    }

    let gradle_target = if target.contains("android") {
        GradleTarget::Android
    } else {
        GradleTarget::Jvm
    };
    let target_key = gradle_target.key();

    let repos: Vec<String> = if cfg.repositories.is_empty() {
        DEFAULT_REPOS.iter().map(|s| (*s).to_owned()).collect()
    } else {
        cfg.repositories.clone()
    };
    let lock_path = app.join(LOCK_FILE);
    let cache_root = work.join("kotlin-maven-cache");
    fs::create_dir_all(&cache_root).map_err(|e| format!("{}: {e}", cache_root.display()))?;

    let locked = if lock_path.is_file() {
        Some(parse_lockfile(&lock_path)?)
    } else {
        None
    };
    let locked_for_target = locked.as_ref().and_then(|l| {
        if l.dependencies == cfg.dependencies && l.repositories == repos {
            l.targets.get(target_key)
        } else {
            None
        }
    });

    let artifacts: Vec<(Coord, PathBuf, String, String)> = if let Some(entries) = locked_for_target
    {
        out.watch_files
            .push(lock_path.canonicalize().unwrap_or(lock_path.clone()));
        let mut fetched = Vec::with_capacity(entries.len());
        for entry in entries {
            let coord = Coord::parse(&entry.coordinate)?;
            coord.validate_exact()?;
            let local_path =
                cached_artifact_path_for_url(&cache_root, &coord, &entry.url, &entry.packaging)?;
            if !local_path.is_file() {
                fetch_url_to_file(&entry.url, &local_path)?;
            }
            let bytes =
                fs::read(&local_path).map_err(|e| format!("{}: {e}", local_path.display()))?;
            let got = sha256_hex(&bytes);
            if got != entry.sha256 {
                return Err(format!(
                    "kotlin.lock.json: SHA-256 mismatch for {} (expected {}, got {}).",
                    entry.coordinate, entry.sha256, got
                ));
            }
            fetched.push((
                coord,
                local_path,
                entry.packaging.clone(),
                entry.sha256.clone(),
            ));
        }
        fetched
    } else if release {
        if lock_path.is_file() {
            return Err(format!(
                "kotlin.lock.json does not match code.kotlin.dependencies ({target_key}) in app.json. Run `exact dev android` to update {LOCK_FILE} before a release build."
            ));
        }
        return Err(format!(
            "Release builds with code.kotlin.dependencies require {LOCK_FILE} in the app directory. Run `exact dev android` to generate it."
        ));
    } else {
        let resolved = resolve_maven_graph(&cfg.dependencies, &repos, &cache_root, gradle_target)?;
        let mut all_targets: BTreeMap<String, Vec<LockedArtifact>> = locked
            .filter(|l| l.dependencies == cfg.dependencies && l.repositories == repos)
            .map(|l| l.targets)
            .unwrap_or_default();
        all_targets.insert(
            target_key.to_owned(),
            resolved
                .iter()
                .map(|r| LockedArtifact {
                    coordinate: r.coordinate.clone(),
                    packaging: r.packaging.clone(),
                    repository: r.repository.clone(),
                    url: r.url.clone(),
                    sha256: r.sha256.clone(),
                })
                .collect(),
        );
        write_lockfile(&lock_path, &cfg.dependencies, &repos, &all_targets)?;
        out.watch_files
            .push(lock_path.canonicalize().unwrap_or(lock_path.clone()));
        resolved
            .into_iter()
            .map(|r| {
                let coord = Coord::parse(&r.coordinate)?;
                Ok((coord, r.local_path, r.packaging, r.sha256))
            })
            .collect::<Result<Vec<_>, String>>()?
    };

    for (coord, path, packaging, digest) in artifacts {
        ingest_artifact_named(
            &path,
            &coord.canonical(),
            &coord.group,
            &coord.artifact,
            &coord.version,
            &packaging,
            &digest,
            &extract_root,
            jar_tool,
            &mut out,
        )?;
    }

    Ok(out)
}

#[derive(Clone, Debug)]
struct LockedArtifact {
    coordinate: String,
    packaging: String,
    repository: String,
    url: String,
    sha256: String,
}

struct LockFile {
    dependencies: Vec<String>,
    repositories: Vec<String>,
    targets: BTreeMap<String, Vec<LockedArtifact>>,
}

fn parse_artifact_list(arr: &[Value], path: &Path) -> Result<Vec<LockedArtifact>, String> {
    let mut artifacts = Vec::with_capacity(arr.len());
    for item in arr {
        let get = |k: &str| -> Result<String, String> {
            item.get(k)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| format!("{}: artifact missing `{k}`.", path.display()))
        };
        artifacts.push(LockedArtifact {
            coordinate: get("coordinate")?,
            packaging: get("packaging")?,
            repository: item
                .get("repository")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            url: get("url")?,
            sha256: get("sha256")?,
        });
    }
    Ok(artifacts)
}

fn parse_lockfile(path: &Path) -> Result<LockFile, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let val: Value = serde_json::from_str(&text)
        .map_err(|e| format!("{}: invalid JSON: {e}", path.display()))?;
    let version = val.get("version").and_then(Value::as_u64).unwrap_or(0);
    if version != 1 {
        return Err(format!(
            "{}: unsupported kotlin.lock.json version {version}.",
            path.display()
        ));
    }
    let str_vec = |key: &str| -> Result<Vec<String>, String> {
        let arr = val
            .get(key)
            .and_then(Value::as_array)
            .ok_or_else(|| format!("{}: missing `{key}` array.", path.display()))?;
        arr.iter()
            .map(|v| {
                v.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| format!("{}: `{key}` entries must be strings.", path.display()))
            })
            .collect()
    };
    let dependencies = str_vec("dependencies")?;
    let repositories = str_vec("repositories")?;

    let mut targets = BTreeMap::new();
    if let Some(tmap) = val.get("targets").and_then(Value::as_object) {
        for (tk, tv) in tmap {
            let arr = tv
                .as_array()
                .ok_or_else(|| format!("{}: `targets.{tk}` must be an array.", path.display()))?;
            targets.insert(tk.clone(), parse_artifact_list(arr, path)?);
        }
    } else if let Some(art_arr) = val.get("artifacts").and_then(Value::as_array) {
        // Legacy v1 lockfile without explicit `targets` map applies to both targets.
        let list = parse_artifact_list(art_arr, path)?;
        targets.insert("android".into(), list.clone());
        targets.insert("jvm".into(), list);
    } else {
        return Err(format!(
            "{}: missing `targets` or `artifacts` array.",
            path.display()
        ));
    }
    Ok(LockFile {
        dependencies,
        repositories,
        targets,
    })
}

fn write_lockfile(
    path: &Path,
    dependencies: &[String],
    repositories: &[String],
    targets: &BTreeMap<String, Vec<LockedArtifact>>,
) -> Result<(), String> {
    let mut targets_obj = serde_json::Map::new();
    for (tk, list) in targets {
        let arr: Vec<Value> = list
            .iter()
            .map(|r| {
                json!({
                    "coordinate": r.coordinate,
                    "packaging": r.packaging,
                    "repository": r.repository,
                    "url": r.url,
                    "sha256": r.sha256,
                })
            })
            .collect();
        targets_obj.insert(tk.clone(), Value::Array(arr));
    }
    let doc = json!({
        "version": 1,
        "repositories": repositories,
        "dependencies": dependencies,
        "targets": targets_obj,
    });
    let text = serde_json::to_string_pretty(&doc)
        .map_err(|e| format!("serialize {LOCK_FILE}: {e}"))?
        + "\n";
    crate::write_changed(path, &text)
}

#[derive(Clone, Debug)]
struct ResolvedArtifact {
    coordinate: String,
    packaging: String,
    repository: String,
    url: String,
    sha256: String,
    local_path: PathBuf,
}

fn is_provided_kotlin_stdlib(group: &str, artifact: &str) -> bool {
    group == "org.jetbrains.kotlin"
        && matches!(
            artifact,
            "kotlin-stdlib" | "kotlin-stdlib-common" | "kotlin-stdlib-jdk7" | "kotlin-stdlib-jdk8"
        )
}

#[derive(Clone, Debug)]
struct EdgeSpec {
    coord: Coord,
    is_platform: bool,
    exclusions: Vec<(String, String)>,
}

#[derive(Clone, Debug)]
struct ArtifactFileSpec {
    rel_url: String,
    packaging: String,
    expected_sha256: Option<String>,
}

#[derive(Clone, Debug)]
struct NodeMeta {
    coord: Coord,
    repo: String,
    files: Vec<ArtifactFileSpec>,
    edges: Vec<EdgeSpec>,
    constraints: Vec<(String, String, String)>,
}

/// Two-phase fixed-point dependency resolver:
/// 1. Converges winning versions (and active Gradle/BOM constraints) from `roots` alone, so any
///    transitive dependency of a losing version is pruned before download.
/// 2. Downloads only reachable winning artifacts and verifies SHA-256 digests.
fn resolve_maven_graph(
    roots: &[String],
    repos: &[String],
    cache_root: &Path,
    target: GradleTarget,
) -> Result<Vec<ResolvedArtifact>, String> {
    let mut root_coords = Vec::with_capacity(roots.len());
    for spec in roots {
        root_coords.push(Coord::parse(spec)?);
    }

    let mut meta_cache: BTreeMap<(String, bool), NodeMeta> = BTreeMap::new();
    let mut range_cache: BTreeMap<(String, String, String), String> = BTreeMap::new();
    let mut selected_ver: BTreeMap<String, String> = BTreeMap::new();
    let mut active_constraints: BTreeMap<String, String> = BTreeMap::new();

    let mut final_nodes: BTreeMap<String, NodeMeta> = BTreeMap::new();

    for _round in 0..32 {
        let mut changed = false;
        let mut round_nodes: BTreeMap<String, NodeMeta> = BTreeMap::new();
        // Per-GA intersection of exclusions across all paths reaching that GA in this round.
        let mut seen_excl: BTreeMap<(String, bool), BTreeSet<(String, String)>> = BTreeMap::new();
        let mut round_constraints: BTreeMap<String, String> = BTreeMap::new();
        let mut queue: VecDeque<(Coord, bool, BTreeSet<(String, String)>)> = VecDeque::new();

        for rc in &root_coords {
            let resolved_v = resolve_version_req(
                &rc.group,
                &rc.artifact,
                &rc.version,
                repos,
                cache_root,
                &mut range_cache,
            )?;
            let mut c = rc.clone();
            c.version = resolved_v;
            let key = c.ga();
            if bump_version(&mut selected_ver, &key, &c.version) {
                changed = true;
            }
            queue.push_back((c, false, BTreeSet::new()));
        }

        while let Some((mut coord, is_platform, exclusions)) = queue.pop_front() {
            if !is_platform && is_provided_kotlin_stdlib(&coord.group, &coord.artifact) {
                continue;
            }
            if !is_platform && is_excluded(&coord.group, &coord.artifact, &exclusions) {
                continue;
            }

            let key = coord.ga();
            if !is_platform {
                if let Some(win_v) = selected_ver.get(&key) {
                    if cmp_maven_version(win_v, &coord.version) == std::cmp::Ordering::Greater {
                        coord.version = win_v.clone();
                    }
                }
                if let Some(con_v) = active_constraints.get(&key) {
                    if cmp_maven_version(con_v, &coord.version) == std::cmp::Ordering::Greater {
                        coord.version = con_v.clone();
                    }
                }
                if bump_version(&mut selected_ver, &key, &coord.version) {
                    changed = true;
                }
            }

            let visit_key = (coord.canonical(), is_platform);
            if let Some(prev_excl) = seen_excl.get_mut(&visit_key) {
                let intersected: BTreeSet<(String, String)> =
                    prev_excl.intersection(&exclusions).cloned().collect();
                if intersected.len() == prev_excl.len() {
                    continue;
                }
                *prev_excl = intersected.clone();
                // Re-expand children with the strictly smaller exclusion set.
                if let Some(meta) = meta_cache.get(&visit_key).cloned() {
                    enqueue_children(
                        &meta,
                        &intersected,
                        repos,
                        cache_root,
                        &mut range_cache,
                        &mut selected_ver,
                        &mut round_constraints,
                        &mut changed,
                        &mut queue,
                    )?;
                }
                continue;
            }
            seen_excl.insert(visit_key.clone(), exclusions.clone());

            let meta = if let Some(cached) = meta_cache.get(&visit_key) {
                cached.clone()
            } else {
                let fetched = fetch_node_meta(&coord, is_platform, repos, cache_root, target)?;
                meta_cache.insert(visit_key.clone(), fetched.clone());
                fetched
            };

            if !is_platform {
                round_nodes.insert(key, meta.clone());
            }
            enqueue_children(
                &meta,
                &exclusions,
                repos,
                cache_root,
                &mut range_cache,
                &mut selected_ver,
                &mut round_constraints,
                &mut changed,
                &mut queue,
            )?;
        }

        // Apply active constraints from reachable nodes of this pass to reachable dependencies.
        for (ga, con_v) in &round_constraints {
            if round_nodes.contains_key(ga) {
                if bump_version(&mut active_constraints, ga, con_v) {
                    changed = true;
                }
                if let Some(cur) = selected_ver.get(ga) {
                    if cmp_maven_version(con_v, cur) == std::cmp::Ordering::Greater {
                        selected_ver.insert(ga.clone(), con_v.clone());
                        changed = true;
                    }
                }
            }
        }

        final_nodes = round_nodes;
        if !changed {
            break;
        }
    }

    // Phase 2: download only the winning files of reachable nodes from the converged pass.
    let mut result = Vec::new();
    let mut seen_urls = BTreeSet::new();
    for (_ga, node) in final_nodes {
        for file in node.files {
            let url = format!("{}/{}/{}", node.repo, node.coord.rel_dir(), file.rel_url);
            if !seen_urls.insert(url.clone()) {
                continue;
            }
            let local_path =
                cached_artifact_path_for_url(cache_root, &node.coord, &url, &file.packaging)?;
            if !local_path.is_file() {
                fetch_url_to_file(&url, &local_path)?;
            }
            let bytes =
                fs::read(&local_path).map_err(|e| format!("{}: {e}", local_path.display()))?;
            let sha256 = sha256_hex(&bytes);
            if let Some(expected) = &file.expected_sha256 {
                if &sha256 != expected {
                    return Err(format!(
                        "Gradle module metadata SHA-256 mismatch for {} ({url}): expected {expected}, got {sha256}.",
                        node.coord.canonical()
                    ));
                }
            }
            result.push(ResolvedArtifact {
                coordinate: node.coord.canonical(),
                packaging: file.packaging,
                repository: node.repo.clone(),
                url,
                sha256,
                local_path,
            });
        }
    }
    Ok(result)
}

#[allow(clippy::too_many_arguments)]
fn enqueue_children(
    meta: &NodeMeta,
    exclusions: &BTreeSet<(String, String)>,
    repos: &[String],
    cache_root: &Path,
    range_cache: &mut BTreeMap<(String, String, String), String>,
    selected_ver: &mut BTreeMap<String, String>,
    round_constraints: &mut BTreeMap<String, String>,
    changed: &mut bool,
    queue: &mut VecDeque<(Coord, bool, BTreeSet<(String, String)>)>,
) -> Result<(), String> {
    for (cg, ca, cv) in &meta.constraints {
        if let Ok(resolved_v) = resolve_version_req(cg, ca, cv, repos, cache_root, range_cache) {
            let key = format!("{cg}:{ca}");
            bump_version(round_constraints, &key, &resolved_v);
        }
    }
    for edge in &meta.edges {
        if !edge.is_platform && is_provided_kotlin_stdlib(&edge.coord.group, &edge.coord.artifact) {
            continue;
        }
        if !edge.is_platform && is_excluded(&edge.coord.group, &edge.coord.artifact, exclusions) {
            continue;
        }
        let ver_spec = if !edge.coord.version.is_empty() {
            edge.coord.version.clone()
        } else if let Some(con) = round_constraints.get(&edge.coord.ga()) {
            con.clone()
        } else if let Some(sel) = selected_ver.get(&edge.coord.ga()) {
            sel.clone()
        } else {
            continue;
        };
        let resolved_v = resolve_version_req(
            &edge.coord.group,
            &edge.coord.artifact,
            &ver_spec,
            repos,
            cache_root,
            range_cache,
        )?;
        let mut child = edge.coord.clone();
        child.version = resolved_v;
        if !edge.is_platform && bump_version(selected_ver, &child.ga(), &child.version) {
            *changed = true;
        }
        let mut next_excl = exclusions.clone();
        next_excl.extend(edge.exclusions.iter().cloned());
        queue.push_back((child, edge.is_platform, next_excl));
    }
    Ok(())
}

fn bump_version(map: &mut BTreeMap<String, String>, key: &str, candidate: &str) -> bool {
    match map.get(key) {
        Some(prev) => {
            if cmp_maven_version(candidate, prev) == std::cmp::Ordering::Greater {
                map.insert(key.to_owned(), candidate.to_owned());
                true
            } else {
                false
            }
        }
        None => {
            map.insert(key.to_owned(), candidate.to_owned());
            false
        }
    }
}

fn resolve_version_req(
    group: &str,
    artifact: &str,
    raw_version: &str,
    repos: &[String],
    cache_root: &Path,
    range_cache: &mut BTreeMap<(String, String, String), String>,
) -> Result<String, String> {
    validate_group(group)?;
    validate_coord_segment(artifact, "artifactId")?;
    let req = VersionReq::parse(raw_version)?;
    if let VersionReq::Exact(exact) = req {
        return Ok(exact);
    }
    let cache_key = (
        group.to_owned(),
        artifact.to_owned(),
        raw_version.to_owned(),
    );
    if let Some(hit) = range_cache.get(&cache_key) {
        return Ok(hit.clone());
    }

    let ga_rel = format!("{}/{}", group.replace('.', "/"), artifact);
    let mut available: Vec<String> = Vec::new();
    let mut any_metadata = false;
    for (idx, repo) in repos.iter().enumerate() {
        let url = format!("{repo}/{ga_rel}/maven-metadata.xml");
        let cache_file = cache_root
            .join(&ga_rel)
            .join(format!("maven-metadata-{idx}.xml"));
        let xml = if cache_file.is_file() {
            fs::read_to_string(&cache_file).ok()
        } else if let Ok(bytes) = fetch_url_bytes(&url) {
            if let Some(p) = cache_file.parent() {
                let _ = fs::create_dir_all(p);
            }
            let _ = fs::write(&cache_file, &bytes);
            Some(String::from_utf8_lossy(&bytes).into_owned())
        } else {
            None
        };
        if let Some(text) = xml {
            any_metadata = true;
            for v in parse_maven_metadata_versions(&text) {
                if !available.contains(&v) {
                    available.push(v);
                }
            }
        }
    }
    if !any_metadata {
        return Err(format!(
            "Could not resolve Maven version range `{group}:{artifact}:{raw_version}`: no maven-metadata.xml found in configured repositories."
        ));
    }
    let chosen = req.select_highest(&available).ok_or_else(|| {
        format!(
            "No published version of `{group}:{artifact}` matches range `{raw_version}` (available: {}).",
            available.join(", ")
        )
    })?;
    let owned = chosen.to_owned();
    range_cache.insert(cache_key, owned.clone());
    Ok(owned)
}

fn fetch_node_meta(
    coord: &Coord,
    is_platform: bool,
    repos: &[String],
    cache_root: &Path,
    target: GradleTarget,
) -> Result<NodeMeta, String> {
    coord.validate_exact()?;

    // 1. Try POM first (standard for Maven & Gradle repos), recording exact repo provenance.
    let pom_rel = format!("{}/{}", coord.rel_dir(), coord.file_name("pom"));
    let module_rel = format!("{}/{}", coord.rel_dir(), coord.file_name("module"));

    let pom_fetch = fetch_cached_text_with_repo(&pom_rel, repos, cache_root);
    let (repo, pom_text_opt) = match pom_fetch {
        Ok((r, txt)) => (r, Some(txt)),
        Err(pom_err) => {
            // Support synthetic `.module`-only repositories with no `.pom` file.
            match fetch_cached_text_with_repo(&module_rel, repos, cache_root) {
                Ok((r, mod_txt)) => {
                    return node_from_gradle_module(coord, &r, &mod_txt, is_platform, target);
                }
                Err(_) => {
                    return Err(format!(
                        "Could not resolve Maven dependency `{}` from configured repositories ({pom_err}).",
                        coord.canonical()
                    ));
                }
            }
        }
    };

    let pom_text = pom_text_opt.unwrap();
    // Fetch `.module` from the same repository when the POM advertises Gradle Module Metadata
    // (or locally for `file://` repos if a `.module` file exists beside the `.pom`).
    let should_try_module = pom_text.contains(GRADLE_METADATA_MARKER)
        || (repo.starts_with("file://")
            && Path::new(&format!("{}/{module_rel}", &repo["file://".len()..])).is_file());
    if should_try_module {
        if let Ok(mod_txt) = fetch_cached_text_from_single_repo(&module_rel, &repo, cache_root) {
            if let Ok(node) = node_from_gradle_module(coord, &repo, &mod_txt, is_platform, target) {
                return Ok(node);
            }
        }
    }

    let pom = parse_and_resolve_pom(coord, &pom_text, repos, cache_root)?;
    let mut constraints = Vec::new();
    for ((mg, ma), mv) in &pom.managed_versions {
        constraints.push((mg.clone(), ma.clone(), mv.clone()));
    }
    let mut edges = Vec::new();
    if !is_platform {
        for dep in &pom.dependencies {
            if dep.optional {
                continue;
            }
            if !matches!(dep.scope.as_str(), "" | "compile" | "runtime") {
                continue;
            }
            validate_group(&dep.group)?;
            validate_coord_segment(&dep.artifact, "dependency artifactId")?;
            if let Some(c) = &dep.classifier {
                validate_coord_segment(c, "dependency classifier")?;
            }
            if let Some(t) = &dep.dep_type {
                validate_coord_segment(t, "dependency type")?;
            }
            let version = if !dep.version.is_empty() {
                dep.version.clone()
            } else if let Some(v) = pom
                .managed_versions
                .get(&(dep.group.clone(), dep.artifact.clone()))
            {
                v.clone()
            } else {
                String::new()
            };
            edges.push(EdgeSpec {
                coord: Coord {
                    group: dep.group.clone(),
                    artifact: dep.artifact.clone(),
                    version,
                    classifier: dep.classifier.clone(),
                    packaging: dep.dep_type.clone(),
                },
                is_platform: false,
                exclusions: dep.exclusions.clone(),
            });
        }
    }

    let pkg = coord
        .packaging
        .clone()
        .unwrap_or_else(|| pom.packaging.clone());
    let files = if is_platform || pkg == "pom" {
        Vec::new()
    } else {
        let ext = if pkg == "aar" { "aar" } else { "jar" };
        vec![ArtifactFileSpec {
            rel_url: coord.file_name(ext),
            packaging: ext.to_owned(),
            expected_sha256: None,
        }]
    };

    Ok(NodeMeta {
        coord: coord.clone(),
        repo,
        files,
        edges,
        constraints,
    })
}

fn node_from_gradle_module(
    coord: &Coord,
    repo: &str,
    mod_txt: &str,
    is_platform: bool,
    target: GradleTarget,
) -> Result<NodeMeta, String> {
    let module = parse_gradle_module(mod_txt, &coord.canonical())?;
    let variant = select_variant(&module, target, is_platform).ok_or_else(|| {
        format!(
            "Gradle module `{}` has no compatible {} runtime variant.",
            coord.canonical(),
            target.key()
        )
    })?;

    let mut edges = Vec::new();
    let mut constraints = Vec::new();
    for c in &variant.constraints {
        constraints.push((c.group.clone(), c.module.clone(), c.version.clone()));
    }
    for d in &variant.dependencies {
        edges.push(EdgeSpec {
            coord: Coord {
                group: d.group.clone(),
                artifact: d.module.clone(),
                version: d.version.clone().unwrap_or_default(),
                classifier: None,
                packaging: None,
            },
            is_platform: d.is_platform,
            exclusions: d.excludes.clone(),
        });
    }

    // If this variant redirects via `available-at`, enqueue the target coordinate and emit no
    // direct files from the umbrella module itself.
    let files = if let Some(avail) = &variant.available_at {
        edges.push(EdgeSpec {
            coord: Coord {
                group: avail.group.clone(),
                artifact: avail.module.clone(),
                version: avail.version.clone(),
                classifier: None,
                packaging: None,
            },
            is_platform,
            exclusions: Vec::new(),
        });
        Vec::new()
    } else if is_platform {
        Vec::new()
    } else {
        let mut out_files = Vec::new();
        for f in &variant.files {
            let lower = f.name.to_ascii_lowercase();
            let ext = if lower.ends_with(".aar") {
                "aar"
            } else if lower.ends_with(".jar") {
                "jar"
            } else {
                continue;
            };
            out_files.push(ArtifactFileSpec {
                rel_url: f.url.clone(),
                packaging: ext.to_owned(),
                expected_sha256: f.sha256.clone(),
            });
        }
        out_files
    };

    Ok(NodeMeta {
        coord: coord.clone(),
        repo: repo.to_owned(),
        files,
        edges,
        constraints,
    })
}

fn is_excluded(group: &str, artifact: &str, exclusions: &BTreeSet<(String, String)>) -> bool {
    exclusions
        .iter()
        .any(|(eg, ea)| (eg == "*" || eg == group) && (ea == "*" || ea == artifact))
}

fn cached_artifact_path_for_url(
    cache_root: &Path,
    coord: &Coord,
    url: &str,
    ext: &str,
) -> Result<PathBuf, String> {
    coord.validate_exact()?;
    let fname = url
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| coord.file_name(ext));
    validate_relative_path(&fname, "artifact filename")?;
    Ok(cache_root.join(coord.rel_dir()).join(fname))
}

pub(super) fn fetch_cached_text_with_repo(
    rel_path: &str,
    repos: &[String],
    cache_root: &Path,
) -> Result<(String, String), String> {
    validate_relative_path(rel_path, "repository path")?;
    let local_path = cache_root.join(rel_path);
    let repo_sidecar = PathBuf::from(format!("{}.repo", local_path.display()));

    if local_path.is_file() {
        let text = fs::read_to_string(&local_path)
            .map_err(|e| format!("{}: {e}", local_path.display()))?;
        if let Ok(saved_repo) = fs::read_to_string(&repo_sidecar) {
            let saved = saved_repo.trim();
            if repos.iter().any(|r| r == saved) {
                return Ok((saved.to_owned(), text));
            }
        }
        // Cache file exists without matching sidecar: probe repos to attribute accurately instead
        // of blindly crediting `repos[0]`.
        for repo in repos {
            let url = format!("{repo}/{rel_path}");
            if url_exists(&url) {
                let _ = fs::write(&repo_sidecar, repo.as_bytes());
                return Ok((repo.clone(), text));
            }
        }
        return Err(format!(
            "cached `{rel_path}` does not exist in any configured repository."
        ));
    }

    let mut last_err = String::new();
    for repo in repos {
        let url = format!("{repo}/{rel_path}");
        match fetch_url_bytes(&url) {
            Ok(bytes) => {
                if let Some(parent) = local_path.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                write_atomic(&local_path, &bytes)?;
                let _ = write_atomic(&repo_sidecar, repo.as_bytes());
                return Ok((repo.clone(), String::from_utf8_lossy(&bytes).into_owned()));
            }
            Err(e) => last_err = e,
        }
    }
    Err(last_err)
}

fn fetch_cached_text_from_single_repo(
    rel_path: &str,
    repo: &str,
    cache_root: &Path,
) -> Result<String, String> {
    validate_relative_path(rel_path, "repository path")?;
    let local_path = cache_root.join(rel_path);
    let repo_sidecar = PathBuf::from(format!("{}.repo", local_path.display()));
    if local_path.is_file() {
        if let Ok(saved) = fs::read_to_string(&repo_sidecar) {
            if saved.trim() == repo {
                return fs::read_to_string(&local_path)
                    .map_err(|e| format!("{}: {e}", local_path.display()));
            }
        }
    }
    let url = format!("{repo}/{rel_path}");
    let bytes = fetch_url_bytes(&url)?;
    if let Some(parent) = local_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    write_atomic(&local_path, &bytes)?;
    let _ = write_atomic(&repo_sidecar, repo.as_bytes());
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn url_exists(url: &str) -> bool {
    if let Some(rest) = url.strip_prefix("file://") {
        return Path::new(rest).is_file();
    }
    Command::new("curl")
        .args(["--head", "--fail", "--silent", "--location", url])
        .output()
        .is_ok_and(|o| o.status.success())
}

fn fetch_url_bytes(url: &str) -> Result<Vec<u8>, String> {
    if let Some(rest) = url.strip_prefix("file://") {
        let path = Path::new(rest);
        return fs::read(path).map_err(|e| format!("{}: {e}", path.display()));
    }
    let out = Command::new("curl")
        .args(["--fail", "--silent", "--show-error", "--location", url])
        .output()
        .map_err(|e| format!("fetch {url}: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "fetch {url}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(out.stdout)
}

fn write_atomic(dest: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let tmp = PathBuf::from(format!("{}.tmp.{}", dest.display(), std::process::id()));
    fs::write(&tmp, bytes).map_err(|e| format!("{}: {e}", tmp.display()))?;
    fs::rename(&tmp, dest).map_err(|e| format!("{}: {e}", dest.display()))
}

fn fetch_url_to_file(url: &str, dest: &Path) -> Result<(), String> {
    let bytes = fetch_url_bytes(url)?;
    write_atomic(dest, &bytes)
}
