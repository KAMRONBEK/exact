//! Android AAR merging and class deduplication for `app.kt` Maven dependencies (LLP 1279 D6).
//!
//! Merges AAR `AndroidManifest.xml`, `res/`, `assets/`, `META-INF/services/`, `jni/<abi>/*.so`,
//! and R8 keep rules; deduplicates classes across Exact's Android modules, `kotlin-stdlib`, and
//! app Kotlin dependencies (higher Maven version wins); and writes `assets/ExactKotlinAars.json`
//! for APK and Play verification.

use crate::hybrid_verify::{
    assets::is_host_asset, component_tree, manifest::library_background_tree,
};
use crate::native_views::resources::{drop_repeats, join_styleables, Receipt as ResourceReceipt};
use crate::{verify, Result};
use exact_library_build::cmp_maven_version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(crate) const RECEIPT_ASSET: &str = "assets/ExactKotlinAars.json";
mod manifest;
pub(crate) use manifest::author_attribute;
mod verify_receipt;
#[cfg(test)]
use manifest::merge_manifests;
use manifest::{looks_like_class_name, merge_manifests_with_author, MergedManifest};
pub(crate) use verify_receipt::{
    parse_and_verify_resources, parse_receipt, subtract_services, verify_cleartext_and_network,
    verify_components_and_services,
};

/// Check the author's XML even when the plan links no compiled library.
/// Packaging repeats the merge against the actual module and AAR manifests.
pub(crate) fn check_inputs(app: &Path, pack: bool) -> Result<()> {
    let path = app.join("AndroidManifest.xml");
    let dependencies = exact_library_build::android_dependency_inputs(app)?;
    if pack {
        let input = if path.is_file() {
            "AndroidManifest.xml"
        } else if !dependencies.is_empty() {
            "code.kotlin dependencies in app.json"
        } else {
            return Ok(());
        };
        return Err(format!(
            "Android host packs cannot merge {input}. Build on macOS or Linux without --host-pack."
        ));
    }
    if path.is_file() {
        let config = crate::hybrid_verify::app_config(app)?;
        let package = crate::hybrid_verify::hybrid_package(&config)?;
        let draws = crate::world_table::parse_worlds_value(&config)?.is_some()
            || !crate::world_table::surfaces::declared(&config)?.is_empty();
        let api = crate::minimum_sdk(&config, draws)?;
        let placeholders = exact_library_build::kotlin_manifest_placeholders(app)?;
        merge_manifests_with_author(
            &crate::hybrid_verify::hybrid_manifest(api, crate::TARGET_SDK),
            &[],
            Some(&path),
            &placeholders,
            &package,
            api,
        )?;
    }
    Ok(())
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
enum ServiceOrder {
    #[serde(rename = "module-first")]
    ModuleFirst,
}

/// Records what the root manifest and Android dependencies added to the package.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct KotlinAarsReceipt {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) resources: Option<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) assets: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) natives: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) services: BTreeMap<String, Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    service_order: Option<ServiceOrder>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) components: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) module_components: Option<[u8; 32]>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) custom_network_security_config: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) author_cleartext: bool,
}

impl KotlinAarsReceipt {
    pub(crate) fn is_empty(&self) -> bool {
        self.resources.is_none()
            && self.assets.is_empty()
            && self.natives.is_empty()
            && self.services.is_empty()
            && self.components.is_none()
            && !self.custom_network_security_config
            && !self.author_cleartext
    }
}

#[derive(Deserialize, Serialize)]
struct DepsManifest {
    #[serde(default)]
    jars: Vec<PathBuf>,
    artifacts: Vec<DepArtifact>,
}

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct DepArtifact {
    pub(super) coordinate: String,
    group: String,
    artifact: String,
    version: String,
    #[allow(dead_code)]
    packaging: String,
    jars: Vec<String>,
    pub(super) manifest: Option<String>,
    pub(super) res_dir: Option<String>,
    assets_dir: Option<String>,
    services_dir: Option<String>,
    proguard_files: Vec<String>,
    #[serde(default)]
    jni_libs: BTreeMap<String, Vec<String>>,
}

#[derive(Deserialize)]
struct ExactLibrariesJson {
    #[serde(default)]
    artifacts: Vec<ExactLibArtifact>,
}

#[derive(Deserialize)]
struct ExactLibArtifact {
    module: Option<String>,
    version: Option<String>,
    #[serde(default)]
    jars: BTreeMap<String, String>,
}

pub struct MergeArgs<'a> {
    pub app_dir: Option<&'a Path>,
    pub kotlin_work: &'a Path,
    pub nv_src: &'a Path,
    pub stage: &'a Path,
    pub base_manifest: &'a Path,
    pub package: &'a str,
    pub api_level: u32,
    pub abis: &'a str,
    pub lib_secrets: bool,
    pub lib_bg: bool,
    pub kotlin_stdlib: &'a Path,
}

/// One SDK and one set of Maven dependencies serve all the entries in the APK.
/// Keep paths to the original jars so the normal AAR merge can deduplicate them.
pub(super) fn combine(work: &Path, output: &Path, folders: &[PathBuf]) -> Result<()> {
    let mut classes = BTreeMap::new();
    let mut dependencies = BTreeMap::<_, DepArtifact>::new();
    let mut jars = Vec::new();
    for (i, dir) in folders.iter().enumerate() {
        let dir = work.join(dir);
        let manifest = dir.join("kotlin-deps.json");
        let mut tracked = BTreeSet::new();
        if manifest.is_file() {
            let bytes = fs::read(&manifest).map_err(|e| format!("{}: {e}", manifest.display()))?;
            let deps: DepsManifest = serde_json::from_slice(&bytes)
                .map_err(|e| format!("{}: {e}", manifest.display()))?;
            for art in deps.artifacts {
                tracked.extend(art.jars.iter().map(PathBuf::from));
                let key = (art.group.clone(), art.artifact.clone());
                if dependencies
                    .get(&key)
                    .is_none_or(|old| cmp_maven_version(&art.version, &old.version).is_gt())
                {
                    dependencies.insert(key, art);
                }
            }
        }
        for item in fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))? {
            let jar = item.map_err(|e| e.to_string())?.path();
            if jar.extension().is_some_and(|ext| ext == "jar")
                && !tracked.contains(&jar)
                && (i == 0 || !jar.ends_with("exact-app.jar"))
            {
                if jar.ends_with("app.jar") {
                    check_author_classes(&jar, &mut classes)?;
                }
                jars.push(jar);
            }
        }
    }
    jars.sort();
    let manifest = DepsManifest {
        artifacts: dependencies.into_values().collect(),
        jars,
    };
    let out = work.join(output);
    fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let bytes = serde_json::to_vec(&manifest).map_err(|e| e.to_string())?;
    fs::write(out.join("kotlin-deps.json"), bytes).map_err(|e| format!("{}: {e}", out.display()))
}

/// Merges `app.kt` AAR manifests, resources, assets, services, JNI, R8 rules, and an optional
/// author `<app_dir>/AndroidManifest.xml` into `stage`, resolves version conflicts against Exact's
/// own Android modules, and deduplicates JAR classes.
pub fn merge_kotlin_aars(args: &MergeArgs<'_>) -> Result<()> {
    let deps_path = args.kotlin_work.join("kotlin-deps.json");
    let has_deps = deps_path.is_file();
    let author_manifest = args
        .app_dir
        .map(|d| d.join("AndroidManifest.xml"))
        .filter(|p| p.is_file());
    if !has_deps && author_manifest.is_none() {
        return Ok(());
    }
    let deps_text = if has_deps {
        Some(fs::read_to_string(&deps_path).map_err(|e| format!("{}: {e}", deps_path.display()))?)
    } else {
        None
    };
    let deps: DepsManifest = match &deps_text {
        Some(text) => {
            serde_json::from_str(text).map_err(|e| format!("{}: {e}", deps_path.display()))?
        }
        None => DepsManifest {
            jars: Vec::new(),
            artifacts: Vec::new(),
        },
    };
    let placeholders = match args.app_dir {
        Some(app) => exact_library_build::kotlin_manifest_placeholders(app)?,
        None => BTreeMap::new(),
    };

    let out_dir = args.stage.join("kotlin-aars");
    fs::create_dir_all(&out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;

    // 1. Resolve Maven `group:artifact` version overlaps against Exact's own Android modules
    //    (`$nv_stage/src/ExactLibraries.json`): higher Maven version wins; no class appears twice.
    let mut exact_modules: BTreeMap<String, (String, Vec<PathBuf>)> = BTreeMap::new();
    let exact_libs_path = args.nv_src.join("ExactLibraries.json");
    if exact_libs_path.is_file() {
        if let Ok(raw) = fs::read_to_string(&exact_libs_path) {
            if let Ok(parsed) = serde_json::from_str::<ExactLibrariesJson>(&raw) {
                for art in parsed.artifacts {
                    let (Some(module), Some(ver)) = (art.module, art.version) else {
                        continue;
                    };
                    let jars: Vec<PathBuf> = art
                        .jars
                        .values()
                        .map(|digest| args.nv_src.join(format!("{digest}.jar")))
                        .filter(|p| p.is_file())
                        .collect();
                    if !jars.is_empty() {
                        exact_modules.insert(module, (ver, jars));
                    }
                }
            }
        }
    }

    let mut dropped_nv_jars: BTreeSet<PathBuf> = BTreeSet::new();
    let mut active_artifacts: Vec<DepArtifact> = Vec::new();
    for art in deps.artifacts {
        let ga = format!("{}:{}", art.group, art.artifact);
        if let Some((exact_ver, exact_jars)) = exact_modules.get(&ga) {
            if cmp_maven_version(&art.version, exact_ver) == std::cmp::Ordering::Greater {
                for j in exact_jars {
                    dropped_nv_jars.insert(j.clone());
                }
                active_artifacts.push(art);
            }
            // Otherwise Exact's module has >= version: keep Exact's JAR and drop the older Kotlin one.
        } else {
            active_artifacts.push(art);
        }
    }

    // 2. Merge AAR manifests and optional author `<app_dir>/AndroidManifest.xml` onto `base_manifest`.
    let base_xml = fs::read_to_string(args.base_manifest)
        .map_err(|e| format!("{}: {e}", args.base_manifest.display()))?;
    let merged_manifest = merge_manifests_with_author(
        &base_xml,
        &active_artifacts,
        author_manifest.as_deref(),
        &placeholders,
        args.package,
        args.api_level,
    )?;

    let mut keep_rules = String::new();
    for cls in &merged_manifest.keep_classes {
        keep_rules.push_str(&format!("-keep class {cls} {{ *; }}\n"));
    }

    // 3. Merge AAR `assets/`.
    let mut receipt = KotlinAarsReceipt {
        custom_network_security_config: merged_manifest.custom_network_security_config,
        author_cleartext: merged_manifest.author_cleartext,
        ..KotlinAarsReceipt::default()
    };
    merge_assets(&active_artifacts, args.stage, &mut receipt)?;

    // 4. Merge AAR `META-INF/services/`.
    merge_services(
        &active_artifacts,
        args.nv_src,
        &out_dir,
        &mut receipt,
        &mut keep_rules,
    )?;

    // 5. Stage winning AAR `jni/<abi>/*.so` and record SHA-256 digests for `arm64-v8a`.
    merge_jni(&active_artifacts, args.stage, args.abis, &mut receipt)?;

    // 6. Merge & compile AAR `res/` (if any) and compute `resources` + `components` digests via aapt2.
    let mut extra_jars: Vec<PathBuf> = Vec::new();
    let has_res = active_artifacts.iter().any(|a| a.res_dir.is_some());
    let has_manifest_edits = merged_manifest.changed;
    if has_manifest_edits {
        fs::write(out_dir.join("AndroidManifest.xml"), &merged_manifest.xml)
            .map_err(|e| format!("write merged manifest: {e}"))?;
    }
    if has_res || has_manifest_edits {
        compile_resources_and_preview(
            &active_artifacts,
            &merged_manifest,
            &out_dir,
            args,
            &mut extra_jars,
            &mut receipt,
        )?;
    }

    // 7. Write merged ProGuard rules (manifest components + ServiceLoader + AAR proguard + layouts).
    let mut proguard_list: Vec<PathBuf> = Vec::new();
    if !keep_rules.is_empty() {
        let comp_pro = out_dir.join("manifest-components.pro");
        fs::write(&comp_pro, &keep_rules).map_err(|e| format!("{}: {e}", comp_pro.display()))?;
        proguard_list.push(comp_pro);
    }
    let layouts_pro = out_dir.join("layouts.pro");
    if layouts_pro.is_file() && fs::metadata(&layouts_pro).map_or(0, |m| m.len()) > 0 {
        proguard_list.push(layouts_pro);
    }
    // 8. Deduplicate classes across `kotlin-stdlib`, kept `$nv_stage/src/*.jar`, core app JARs,
    //    and active Kotlin dependency JARs when Maven deps are present so R8/D8 never sees a class
    //    defined twice. When only `<app_dir>/AndroidManifest.xml` was merged without Maven deps,
    //    leave `r8-jars.list` absent so `build.sh` feeds core app JARs directly.
    if let Some(text) = &deps_text {
        let mut seen_classes: BTreeSet<String> = BTreeSet::new();
        collect_jar_classes(args.kotlin_stdlib, &mut seen_classes)?;

        // Kept Exact module JARs (those NOT superseded by a newer Kotlin dependency) take ownership of
        // their classes.
        if args.nv_src.is_dir() {
            let mut nv_jars: Vec<PathBuf> = fs::read_dir(args.nv_src)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("jar"))
                .collect();
            nv_jars.sort();
            for jar in nv_jars {
                if !dropped_nv_jars.contains(&jar) {
                    collect_jar_classes(&jar, &mut seen_classes)?;
                }
            }
        }

        // Core Exact Kotlin app JARs come first, followed by active dependency JARs and generated R.jar.
        let mut candidate_jars = deps.jars;
        for core in ["exact-app.jar", "exact-types.jar", "app.jar"] {
            let p = args.kotlin_work.join(core);
            if p.is_file() {
                candidate_jars.push(p);
            }
        }
        // Also include bridge jars (e.g. `exact-coroutines`) that are staged as `dep-*.jar` outside
        // `kotlin-deps.json` artifacts.
        let mut active_dep_jar_set: BTreeSet<PathBuf> = BTreeSet::new();
        for art in &active_artifacts {
            for j in &art.jars {
                let p = PathBuf::from(j);
                if p.is_file() {
                    active_dep_jar_set.insert(p.clone());
                    candidate_jars.push(p);
                }
            }
        }
        // Pick up any staged `dep-*.jar` that wasn't tracked under an excluded older artifact (such as
        // `exact-coroutines.jar` or compiler plugin runtime jars).
        let mut all_tracked_jars: BTreeSet<PathBuf> = BTreeSet::new();
        let deps_all: DepsManifest = serde_json::from_str(text).unwrap();
        for art in &deps_all.artifacts {
            for j in &art.jars {
                all_tracked_jars.insert(PathBuf::from(j));
            }
        }
        if let Ok(entries) = fs::read_dir(args.kotlin_work) {
            let mut extras: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.is_file()
                        && p.extension().and_then(|s| s.to_str()) == Some("jar")
                        && !matches!(
                            p.file_name().and_then(|s| s.to_str()),
                            Some("exact-app.jar" | "exact-types.jar" | "app.jar")
                        )
                        && !all_tracked_jars.contains(p)
                        && !active_dep_jar_set.contains(p)
                })
                .collect();
            extras.sort();
            candidate_jars.extend(extras);
        }
        candidate_jars.extend(extra_jars);

        if !active_artifacts.is_empty() || !candidate_jars.is_empty() {
            let inputs: Vec<_> = active_artifacts
                .iter()
                .map(|art| {
                    serde_json::json!({
                        "coordinate": art.coordinate,
                        "jars": art.jars,
                        "rules": art.proguard_files,
                    })
                })
                .collect();
            let input = out_dir.join("consumer.json");
            fs::write(
                &input,
                serde_json::to_vec(
                    &serde_json::json!({"artifacts": inputs, "paths": candidate_jars}),
                )
                .map_err(|e| e.to_string())?,
            )
            .map_err(|e| format!("{}: {e}", input.display()))?;
            let script = concat!(
                include_str!("../native_views/libraries/metadata.py"),
                include_str!("../../../hybrid/consumer_rules.py"),
                include_str!("consumer.py"),
            );
            let mut read = Command::new("python3");
            read.args(["-I", "-c", script, "--kotlin"]).arg(&input);
            crate::rules_java(&mut read);
            run_cmd(&mut read, "Read Kotlin consumer rules")?;
            proguard_list.push(out_dir.join("consumer.pro"));
        }

        let dedup_dir = out_dir.join("dedup-jars");
        let mut r8_jars: Vec<PathBuf> = Vec::new();
        for (idx, jar) in candidate_jars.into_iter().enumerate() {
            if let Some(final_jar) = deduplicate_jar(&jar, idx, &dedup_dir, &mut seen_classes)? {
                r8_jars.push(final_jar);
            }
        }
        write_lines(&out_dir.join("r8-jars.list"), &r8_jars)?;
        let dropped_list: Vec<PathBuf> = dropped_nv_jars.into_iter().collect();
        write_lines(&out_dir.join("drop-nv-jars.list"), &dropped_list)?;
    }

    write_lines(&out_dir.join("proguard.list"), &proguard_list)?;

    // 9. Emit `assets/ExactKotlinAars.json` ONLY when Kotlin AARs actually contributed APK entries
    //    or manifest components (zero bytes when unused, P9).
    if !receipt.is_empty() {
        // The publisher has the merged manifest. The DEX marker covers the modules alone.
        let digest = args.nv_src.join("component-digest");
        if digest.is_file() {
            receipt.module_components = Some(
                fs::read(&digest)
                    .map_err(|e| format!("{}: {e}", digest.display()))?
                    .try_into()
                    .map_err(|_| "Invalid Android component digest")?,
            );
        }
        let bytes = serde_json::to_vec(&receipt).map_err(|e| e.to_string())?;
        let dest = args.stage.join(RECEIPT_ASSET);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        fs::write(&dest, &bytes).map_err(|e| format!("{}: {e}", dest.display()))?;
    }
    Ok(())
}

fn write_lines(path: &Path, items: &[PathBuf]) -> Result<()> {
    let mut out = String::new();
    for p in items {
        out.push_str(&p.display().to_string());
        out.push('\n');
    }
    fs::write(path, out).map_err(|e| format!("{}: {e}", path.display()))
}

// --- Manifest merging ---
fn walk_files(root: &Path, cur: &Path, out: &mut Vec<(String, PathBuf)>) -> Result<()> {
    let mut entries: Vec<_> = fs::read_dir(cur)
        .map_err(|e| format!("{}: {e}", cur.display()))?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let p = entry.path();
        if p.is_dir() {
            walk_files(root, &p, out)?;
        } else if p.is_file() {
            let rel = p
                .strip_prefix(root)
                .map_err(|e| e.to_string())?
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, p));
        }
    }
    Ok(())
}

fn merge_assets(
    artifacts: &[DepArtifact],
    stage: &Path,
    receipt: &mut KotlinAarsReceipt,
) -> Result<()> {
    let mut seen: BTreeMap<String, (String, String, String)> = BTreeMap::new();
    for art in artifacts {
        let Some(dir_str) = &art.assets_dir else {
            continue;
        };
        let dir = Path::new(dir_str);
        if !dir.is_dir() {
            continue;
        }
        let mut files = Vec::new();
        walk_files(dir, dir, &mut files)?;
        for (rel, src) in files {
            let entry = format!("assets/{rel}");
            if is_host_asset(&entry) {
                bail!(
                    "{}: AAR asset `{entry}` collides with an Exact host asset.",
                    art.coordinate
                );
            }
            let bytes = fs::read(&src).map_err(|e| format!("{}: {e}", src.display()))?;
            let digest = format!("{:x}", Sha256::digest(&bytes));
            let key = entry.to_ascii_lowercase();
            if let Some((prev_entry, prev_digest, prev_coord)) = seen.get(&key) {
                if prev_digest != &digest || prev_entry != &entry {
                    bail!(
                        "Android AAR asset conflict on `{entry}`: {} differs from {prev_coord}.",
                        art.coordinate
                    );
                }
                continue;
            }
            let dest = stage.join(&entry);
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
            }
            fs::write(&dest, &bytes).map_err(|e| format!("{}: {e}", dest.display()))?;
            receipt.assets.insert(entry.clone(), digest.clone());
            seen.insert(key, (entry, digest, art.coordinate.clone()));
        }
    }
    Ok(())
}

fn service_lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .map(|line| line.split_once('#').map_or(line, |(name, _)| name).trim())
        .filter(|line| !line.is_empty())
}

fn merge_services(
    artifacts: &[DepArtifact],
    nv_src: &Path,
    out_dir: &Path,
    receipt: &mut KotlinAarsReceipt,
    keep_rules: &mut String,
) -> Result<()> {
    let mut merged: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for art in artifacts {
        let Some(dir_str) = &art.services_dir else {
            continue;
        };
        let dir = Path::new(dir_str);
        if !dir.is_dir() {
            continue;
        }
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let Some(service) = p.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if !looks_like_class_name(service) {
                continue;
            }
            let text = fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
            for line in service_lines(&text) {
                if looks_like_class_name(line) {
                    merged
                        .entry(service.to_owned())
                        .or_default()
                        .insert(line.to_owned());
                }
            }
        }
    }
    if merged.is_empty() {
        return Ok(());
    }
    let svc_dir = out_dir.join("META-INF/services");
    fs::create_dir_all(&svc_dir).map_err(|e| format!("{}: {e}", svc_dir.display()))?;
    for (service, mut additions) in merged {
        keep_rules.push_str(&format!("-keep class {service} {{ *; }}\n"));
        for imp in &additions {
            keep_rules.push_str(&format!("-keep class {imp} {{ *; }}\n"));
        }
        let dest = svc_dir.join(&service);
        let nv_existing = nv_src.join("META-INF/services").join(&service);
        // The module marker hashes providers in registration order. Record only the additions
        // so verification can recover that order even when both libraries register a provider.
        let mut written = Vec::new();
        if nv_existing.is_file() {
            let prev = fs::read_to_string(&nv_existing)
                .map_err(|e| format!("{}: {e}", nv_existing.display()))?;
            let mut seen = BTreeSet::new();
            for name in service_lines(&prev) {
                if seen.insert(name) {
                    additions.remove(name);
                    written.push(name.to_owned());
                }
            }
        }
        written.extend(additions.iter().cloned());
        fs::write(&dest, format!("{}\n", written.join("\n")))
            .map_err(|e| format!("{}: {e}", dest.display()))?;
        if !additions.is_empty() {
            receipt.service_order = Some(ServiceOrder::ModuleFirst);
            receipt
                .services
                .insert(service, additions.into_iter().collect());
        }
    }
    Ok(())
}

fn merge_jni(
    artifacts: &[DepArtifact],
    stage: &Path,
    abis: &str,
    receipt: &mut KotlinAarsReceipt,
) -> Result<()> {
    let wanted_abis: Vec<&str> = abis
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let mut seen: BTreeMap<(String, String), (String, String)> = BTreeMap::new();
    for art in artifacts {
        let names = |abi: &str| -> BTreeSet<&str> {
            let libs = art.jni_libs.get(abi).into_iter().flatten();
            libs.filter_map(|lib| Path::new(lib).file_name()?.to_str())
                .collect()
        };
        let all: BTreeSet<_> = wanted_abis.iter().flat_map(|abi| names(abi)).collect();
        for abi in &wanted_abis {
            if let Some(library) = all.difference(&names(abi)).next() {
                bail!(
                    "{} has no {library} for {abi}, so loading it would fail on such a device. Leave {abi} out of `host.android.abis`, or choose a version with this library.",
                    art.coordinate
                );
            }
        }
        for abi in &wanted_abis {
            let Some(libs) = art.jni_libs.get(*abi) else {
                continue;
            };
            let abi_dir = stage.join("lib").join(abi);
            fs::create_dir_all(&abi_dir).map_err(|e| format!("{}: {e}", abi_dir.display()))?;
            for lib_str in libs {
                let src = Path::new(lib_str);
                let Some(fname) = src.file_name().and_then(|s| s.to_str()) else {
                    continue;
                };
                let bytes = fs::read(src).map_err(|e| format!("{}: {e}", src.display()))?;
                if *abi == "arm64-v8a" {
                    verify::elf(&bytes)
                        .map_err(|e| format!("{} ({fname}): {e}", art.coordinate))?;
                }
                let digest = format!("{:x}", Sha256::digest(&bytes));
                let key = ((*abi).to_owned(), fname.to_owned());
                if let Some((prev_digest, prev_coord)) = seen.get(&key) {
                    if prev_digest != &digest {
                        bail!(
                            "Android AAR native library conflict on `lib/{abi}/{fname}`: {} differs from {prev_coord}.",
                            art.coordinate
                        );
                    }
                    continue;
                }
                let dest = abi_dir.join(fname);
                fs::write(&dest, &bytes).map_err(|e| format!("{}: {e}", dest.display()))?;
                if *abi == "arm64-v8a" {
                    receipt.natives.insert(fname.to_owned(), digest.clone());
                }
                seen.insert(key, (digest, art.coordinate.clone()));
            }
        }
    }
    Ok(())
}

// --- AAPT2 resource compilation & manifest component preview ---

fn compile_resources_and_preview(
    artifacts: &[DepArtifact],
    merged_manifest: &MergedManifest,
    out_dir: &Path,
    args: &MergeArgs<'_>,
    extra_jars: &mut Vec<PathBuf>,
    receipt: &mut KotlinAarsReceipt,
) -> Result<()> {
    let aapt2 =
        std::env::var_os("EXACT_AAPT2").ok_or("expected EXACT_AAPT2 from the Android builder")?;
    let android_jar = std::env::var_os("EXACT_ANDROID_JAR").ok_or("expected EXACT_ANDROID_JAR")?;

    let tmp = out_dir.join(".res-work");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;

    let res_dirs: Vec<(&str, PathBuf)> = artifacts
        .iter()
        .filter_map(|a| {
            let d = PathBuf::from(a.res_dir.as_ref()?);
            d.is_dir().then_some((a.coordinate.as_str(), d))
        })
        .collect();

    let res_zip = out_dir.join("resources.zip");
    if !res_dirs.is_empty() {
        let merged_res = tmp.join("res");
        fs::create_dir_all(&merged_res).map_err(|e| format!("{}: {e}", merged_res.display()))?;
        let mut non_values_origins: BTreeMap<PathBuf, (String, String)> = BTreeMap::new();
        for (idx, (coord, src_res)) in res_dirs.iter().enumerate() {
            for kind_entry in
                fs::read_dir(src_res).map_err(|e| format!("{}: {e}", src_res.display()))?
            {
                let kind_entry = kind_entry.map_err(|e| e.to_string())?;
                if !kind_entry.path().is_dir() {
                    continue;
                }
                let kind = kind_entry.file_name();
                let kind_str = kind.to_string_lossy();
                let folder = merged_res.join(&kind);
                fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
                for file_entry in fs::read_dir(kind_entry.path()).map_err(|e| e.to_string())? {
                    let file_entry = file_entry.map_err(|e| e.to_string())?;
                    let src_file = file_entry.path();
                    if !src_file.is_file() {
                        continue;
                    }
                    let fname = file_entry.file_name();
                    let target = if kind_str.starts_with("values") {
                        folder.join(format!("aar_{idx}_{}", fname.to_string_lossy()))
                    } else {
                        folder.join(&fname)
                    };
                    let bytes =
                        fs::read(&src_file).map_err(|e| format!("{}: {e}", src_file.display()))?;
                    if !kind_str.starts_with("values") {
                        let digest = format!("{:x}", Sha256::digest(&bytes));
                        if let Some((prev_digest, prev_coord)) = non_values_origins.get(&target) {
                            if prev_digest != &digest {
                                bail!(
                                    "Android AAR resource conflict on `{}/{}`: {coord} differs from {prev_coord}.",
                                    kind_str,
                                    fname.to_string_lossy()
                                );
                            }
                            continue;
                        }
                        non_values_origins.insert(target.clone(), (digest, (*coord).to_owned()));
                    }
                    fs::write(&target, &bytes).map_err(|e| format!("{}: {e}", target.display()))?;
                }
            }
        }
        // Include app icon resources if no Exact module compiled them yet, so `resources.arsc`
        // matches `package-apk.sh`.
        if !args.nv_src.join("resources.zip").is_file() {
            if let Some(icon_dir) = std::env::var_os("EXACT_ANDROID_ICON") {
                let icon_path = PathBuf::from(icon_dir);
                if icon_path.is_dir() {
                    copy_res_tree(&icon_path, &merged_res, 9999)?;
                }
            }
        }
        if merged_res.join("values").is_dir() {
            join_styleables(&merged_res.join("values"))?;
        }
        for kind_entry in fs::read_dir(&merged_res).into_iter().flatten().flatten() {
            if kind_entry
                .file_name()
                .to_string_lossy()
                .starts_with("values")
            {
                drop_repeats(&kind_entry.path())?;
            }
        }
        run_cmd(
            Command::new(&aapt2)
                .args(["compile", "--dir"])
                .arg(&merged_res)
                .arg("-o")
                .arg(&res_zip),
            "aapt2 compile Kotlin AAR resources",
        )?;
    }

    // Prepare preview manifest matching the exact permission/service edits `package-apk.sh` makes.
    let mut preview_xml = merged_manifest
        .xml
        .replace("\"EXACT_PACKAGE\"", &format!("\"{}\"", args.package))
        .replace("\"EXACT_APP_NAME\"", "\"ExactPreview\"")
        .replace(
            "android:minSdkVersion=\"29\"",
            &format!("android:minSdkVersion=\"{}\"", args.api_level),
        );
    if args.lib_secrets && !preview_xml.contains("android.permission.USE_BIOMETRIC") {
        preview_xml = preview_xml.replacen(
            "<application",
            "<uses-permission android:name=\"android.permission.USE_BIOMETRIC\" />\n    <application",
            1,
        );
    }
    if args.lib_bg {
        if !preview_xml.contains("android.permission.RECEIVE_BOOT_COMPLETED") {
            preview_xml = preview_xml.replacen(
                "<application",
                "<uses-permission android:name=\"android.permission.RECEIVE_BOOT_COMPLETED\" />\n    <application",
                1,
            );
        }
        if !preview_xml.contains("exact.android.LibraryBackgroundService") {
            preview_xml = preview_xml.replacen(
                "</application>",
                "    <service android:name=\"exact.android.LibraryBackgroundService\" android:permission=\"android.permission.BIND_JOB_SERVICE\" android:exported=\"false\" />\n    </application>",
                1,
            );
        }
    }
    let preview_manifest = tmp.join("AndroidManifest.xml");
    fs::write(&preview_manifest, &preview_xml)
        .map_err(|e| format!("write preview manifest: {e}"))?;

    let preview_apk = tmp.join("preview.apk");
    let java_dir = tmp.join("java");
    let mut link = Command::new(&aapt2);
    link.args(["link", "-I"])
        .arg(&android_jar)
        .arg("--manifest")
        .arg(&preview_manifest)
        .arg("-o")
        .arg(&preview_apk);

    let nv_res_zip = args.nv_src.join("resources.zip");
    if res_zip.is_file() {
        link.arg("--auto-add-overlay")
            .arg("--java")
            .arg(&java_dir)
            .arg("--emit-ids")
            .arg(out_dir.join("resource-ids.txt"))
            .args(["--proguard-minimal-keep-rules", "--proguard"])
            .arg(out_dir.join("layouts.pro"));
        if !merged_manifest.extra_packages.is_empty() {
            link.arg("--extra-packages")
                .arg(merged_manifest.extra_packages.join(":"));
        }
        if nv_res_zip.is_file() {
            // The modules' R classes already contain these IDs.
            link.arg("--stable-ids")
                .arg(args.nv_src.join("resource-ids.txt"))
                .arg(&nv_res_zip);
        }
        link.arg(&res_zip);
        for ext in [
            ".plan", ".ibc", ".bin", ".shaders", ".assets", ".name", ".exls", ".json", ".mp4",
            ".m4v", ".MP4", ".M4V", ".mp3", ".m4a", ".aac", ".wav", ".flac", ".ogg", ".ttf",
            ".otf", ".TTF", ".OTF", ".tflite",
        ] {
            link.args(["-0", ext]);
        }
    } else if nv_res_zip.is_file() {
        link.arg(&nv_res_zip);
    }
    let sounds_zip = args.nv_src.join("sounds.zip");
    if sounds_zip.is_file() {
        link.arg(&sounds_zip);
    }
    let widgets_zip = args.stage.join("widgets.zip");
    if widgets_zip.is_file() {
        link.arg(&widgets_zip);
    }
    run_cmd(&mut link, "aapt2 link Kotlin AAR resources")?;

    // Compute exact manifest `component_tree` SHA-256 (matching `hybrid_verify.rs`).
    let dump = Command::new(&aapt2)
        .args(["dump", "xmltree", "--file", "AndroidManifest.xml"])
        .arg(&preview_apk)
        .output()
        .map_err(|e| format!("aapt2 dump xmltree: {e}"))?;
    if !dump.status.success() {
        bail!(
            "aapt2 dump xmltree failed: {}",
            String::from_utf8_lossy(&dump.stderr)
        );
    }
    let mut tree = String::from_utf8(dump.stdout).map_err(|e| e.to_string())?;
    if args.lib_bg {
        tree = library_background_tree(&tree)?;
    }
    if let Some(comp_hash) = component_tree(&tree).0 {
        receipt.components = Some(hex(&comp_hash));
    }

    if res_zip.is_file() {
        let preview_bytes = fs::read(&preview_apk).map_err(|e| format!("read preview.apk: {e}"))?;
        let files = ResourceReceipt::preview_files(&preview_bytes)?;
        receipt.resources = Some(files);

        // Compile generated `R.java` files into `kotlin-resources.jar`.
        let mut r_files = Vec::new();
        if java_dir.is_dir() {
            collect_java_files(&java_dir, &mut r_files)?;
        }
        if !r_files.is_empty() {
            let classes_dir = tmp.join("r-classes");
            fs::create_dir_all(&classes_dir)
                .map_err(|e| format!("{}: {e}", classes_dir.display()))?;
            let javac = java_bin("javac");
            let mut jc = Command::new(&javac);
            jc.args(["--release", "8", "-d"])
                .arg(&classes_dir)
                .args(&r_files);
            run_cmd(&mut jc, "compile Kotlin AAR R.java")?;
            let r_jar = out_dir.join("kotlin-resources.jar");
            let jar_bin = java_bin("jar");
            run_cmd(
                Command::new(&jar_bin)
                    .arg("cf")
                    .arg(&r_jar)
                    .arg("-C")
                    .arg(&classes_dir)
                    .arg("."),
                "pack kotlin-resources.jar",
            )?;
            extra_jars.push(r_jar);
        }
    }

    let _ = fs::remove_dir_all(&tmp);
    Ok(())
}

fn copy_res_tree(src: &Path, dst: &Path, idx: usize) -> Result<()> {
    for kind_entry in fs::read_dir(src).into_iter().flatten().flatten() {
        let kp = kind_entry.path();
        if !kp.is_dir() {
            continue;
        }
        let kind = kind_entry.file_name();
        let kind_str = kind.to_string_lossy();
        let folder = dst.join(&kind);
        fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        for f in fs::read_dir(&kp).into_iter().flatten().flatten() {
            let fp = f.path();
            if !fp.is_file() {
                continue;
            }
            let target = if kind_str.starts_with("values") {
                folder.join(format!("aar_{idx}_{}", f.file_name().to_string_lossy()))
            } else {
                folder.join(f.file_name())
            };
            if !target.exists() {
                fs::copy(&fp, &target).map_err(|e| format!("{}: {e}", target.display()))?;
            }
        }
    }
    Ok(())
}

fn collect_java_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let p = entry.map_err(|e| e.to_string())?.path();
        if p.is_dir() {
            collect_java_files(&p, out)?;
        } else if p.extension().and_then(|s| s.to_str()) == Some("java") {
            out.push(p);
        }
    }
    out.sort();
    Ok(())
}

pub(crate) fn java_bin(name: &str) -> PathBuf {
    for env_key in ["EXACT_JAVA_HOME", "JAVA_HOME"] {
        if let Some(home) = std::env::var_os(env_key) {
            let candidate = PathBuf::from(home).join("bin").join(name);
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    PathBuf::from(name)
}

fn run_cmd(cmd: &mut Command, label: &str) -> Result<()> {
    let out = cmd.output().map_err(|e| format!("{label}: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let stdout = String::from_utf8_lossy(&out.stdout);
        bail!("{label} failed:\n{stdout}\n{stderr}");
    }
    Ok(())
}

fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        use std::fmt::Write as _;
        let _ = write!(s, "{b:02x}");
    }
    s
}

// --- Class deduplication ---

fn is_dedup_class_entry(name: &str) -> bool {
    name.ends_with(".class")
        && !name.starts_with("META-INF/versions/")
        && name != "module-info.class"
}

// App classes have no version winner. Check them before the Maven merge can
// discard either copy. Identical copies can still share one class on ART.
fn check_author_classes(
    jar: &Path,
    seen: &mut BTreeMap<String, (PathBuf, [u8; 32])>,
) -> Result<()> {
    let bytes = fs::read(jar).map_err(|e| format!("{}: {e}", jar.display()))?;
    for (name, entry) in verify::library_entries(&bytes)? {
        if !is_dedup_class_entry(name) {
            continue;
        }
        let mut class = Vec::new();
        entry.extract(&mut class)?;
        let digest = Sha256::digest(class).into();
        if let Some((first, hash)) = seen.get(name) {
            if hash != &digest {
                return Err(format!("{} and {} define different versions of {name}. Give the classes distinct packages.", first.display(), jar.display()));
            }
        } else {
            seen.insert(name.to_owned(), (jar.to_owned(), digest));
        }
    }
    Ok(())
}

fn collect_jar_classes(jar: &Path, seen: &mut BTreeSet<String>) -> Result<()> {
    if !jar.is_file() {
        return Ok(());
    }
    let bytes = fs::read(jar).map_err(|e| format!("{}: {e}", jar.display()))?;
    let entries = verify::library_entries(&bytes)?;
    for name in entries.keys() {
        if is_dedup_class_entry(name) {
            seen.insert((*name).to_owned());
        }
    }
    Ok(())
}

/// Returns `Ok(Some(jar))` if the JAR has non-duplicate entries to feed to R8/D8, stripping any
/// `.class` entries already provided by an earlier winning JAR into `dedup_dir`.
fn deduplicate_jar(
    jar: &Path,
    idx: usize,
    dedup_dir: &Path,
    seen: &mut BTreeSet<String>,
) -> Result<Option<PathBuf>> {
    let bytes = fs::read(jar).map_err(|e| format!("{}: {e}", jar.display()))?;
    let entries = verify::library_entries(&bytes)?;
    // R8 discovers embedded rules even when given an explicit configuration.
    let embedded = |name: &str| {
        name.starts_with("META-INF/proguard/")
            || name.starts_with("META-INF/com.android.tools/")
            || name.starts_with("META-INF/services/")
    };
    let rewrite = entries
        .keys()
        .any(|name| embedded(name) || (is_dedup_class_entry(name) && seen.contains(*name)));
    if !rewrite {
        for name in entries.keys() {
            if is_dedup_class_entry(name) {
                seen.insert((*name).to_owned());
            }
        }
        return Ok(Some(jar.to_path_buf()));
    }
    fs::create_dir_all(dedup_dir).map_err(|e| format!("{}: {e}", dedup_dir.display()))?;
    let filtered_path = dedup_dir.join(format!("dedup-{idx:03}.jar"));
    let mut kept_entries: Vec<(&str, Vec<u8>)> = Vec::new();
    for (name, entry) in &entries {
        if name.ends_with('/') || embedded(name) {
            continue;
        }
        if is_dedup_class_entry(name) {
            if !seen.insert((*name).to_owned()) {
                continue;
            }
        } else if name.starts_with("META-INF/versions/") || *name == "module-info.class" {
            continue;
        }
        let mut data = Vec::new();
        entry.extract(&mut data)?;
        kept_entries.push((name, data));
    }
    if kept_entries.is_empty() {
        return Ok(None);
    }
    let zip_bytes = build_stored_zip(&kept_entries);
    fs::write(&filtered_path, zip_bytes)
        .map_err(|e| format!("{}: {e}", filtered_path.display()))?;
    Ok(Some(filtered_path))
}

fn build_stored_zip(entries: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let offset = out.len() as u32;
        let name_bytes = name.as_bytes();
        let mut crc = flate2::Crc::new();
        crc.update(data);
        let crc32 = crc.sum();
        let len = data.len() as u32;

        // Local file header
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // stored
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc32.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        // Central directory header
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc32.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }
    let cd_offset = out.len() as u32;
    let cd_len = central.len() as u32;
    out.extend_from_slice(&central);

    // End of central directory
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_len.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

// --- Verification helpers called by `hybrid_verify` ---

#[cfg(test)]
mod tests;
