//! What an app's `delivery.json` adds to its APK (LLP 1172.014; LLP 1193 D1; P9).
//!
//! Without the file the APK takes exactly the inputs it always took, under Hello's ledger row.
//! With it the build validates the bootstrap against the wall clock, compiles
//! `ExactDelivery.java` beside the Activity, links the native library with
//! `--features delivery`, stores the file, and measures the APK against the delivery row.

use crate::build::io;
use crate::{Product, Result};
use exact_delivery::{
    encode_hex, Blob, DeliveryBootstrap, FeatureHost, ANDROID_COLLECTION, ANDROID_HOST,
    FEATURE_HOSTS,
};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Where the validated bootstrap is stored in the APK.
pub(crate) const ASSET: &str = "assets/delivery.json";
pub(crate) const JAVA: &str = "android/session/java/dev/exact/core/ExactDelivery.java";
/// The Cargo feature of `exact-android-hello` that links the delivery entry points.
pub(crate) const FEATURE: &str = "delivery";

/// What an opted-in Hello adds to its APK.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Delivery {
    /// The Java source compiled with the Activity.
    pub java: PathBuf,
    /// The canonical validated `delivery.json`, stored at [`ASSET`].
    pub bootstrap: Vec<u8>,
}

/// Reads what `product` takes from `app_dir`'s `delivery.json`. Only Hello carries a native
/// library, so only Hello reads it; an unreadable, malformed, forged or expired file is
/// refused with its fix.
pub(crate) fn inputs(
    workspace: &Path,
    product: Product,
    app_dir: &Path,
) -> Result<Option<Delivery>> {
    let path = contract::delivery_file(app_dir);
    if matches!(product, Product::Reference) || !path.is_file() {
        return Ok(None);
    }
    let bootstrap = read(&path)?;
    let bootstrap = serde_json::to_vec(&bootstrap)
        .map_err(|error| format!("serialize {}: {error}", path.display()))?;
    Ok(Some(Delivery {
        java: workspace.join(JAVA),
        bootstrap,
    }))
}

pub(crate) fn read(path: &Path) -> Result<DeliveryBootstrap> {
    let raw = fs::read(path).map_err(|error| {
        format!(
            "read {}: {error}; supply a readable delivery.json",
            path.display()
        )
    })?;
    let bootstrap = contract::delivery_bootstrap(path.parent().unwrap_or(Path::new(".")), &raw)
        .map_err(|error| {
            format!(
                "invalid {}: {error}; fix the signed root or delivery.json fields",
                path.display()
            )
        })?;
    Ok(bootstrap)
}

/// The version of what a plan and its bytecode call in the installed library.
const RUNTIME_ABI: u32 = 1;

/// The host whose `files` are the ones in a hybrid APK that one plan determines. An update
/// replaces them together.
pub(crate) fn feature_host() -> &'static FeatureHost {
    let host = FEATURE_HOSTS.iter().find(|host| host.name == ANDROID_HOST);
    host.expect("Android has a row")
}

/// Digests of the embedded files that an update can replace.
pub(crate) const EMBEDDED: &str = "assets/delivery-assets.json";

/// Identifies an APK by its bootstrap, code, libraries and assets, each file by its path in the
/// APK and the SHA-256 of its content, which compression does not change. A device that finds
/// another identity drops the updates it took for the APK before.
pub(crate) fn apk_id<'a>(
    bootstrap: &DeliveryBootstrap,
    files: impl Iterator<Item = (&'a str, [u8; 32])>,
) -> String {
    let bootstrap = DeliveryBootstrap {
        embedded_bundle_id: None,
        ..bootstrap.clone()
    };
    let files: BTreeMap<_, _> = files
        .filter(|(name, _)| {
            let content = ["assets/", "lib/", "classes"].map(|start| name.starts_with(start));
            content.contains(&true) && ![ASSET, EMBEDDED].contains(name)
        })
        .collect();
    let mut id = Sha256::new();
    id.update(serde_json::to_vec(&bootstrap).expect("a bootstrap is JSON"));
    for (name, digest) in files {
        id.update(format!("{name}\0"));
        id.update(digest);
    }
    encode_hex(id.finalize().into())
}

/// Adds the files that `assets` in `app.json` lists for Android to `stage`, the `assets` of an APK,
/// and deletes those that only other hosts list.
pub fn stage_assets(app: &Path, stage: &Path) -> Result<()> {
    let manifest = contract::Manifest::read(app)?;
    for name in manifest.assets(app, "android")? {
        let to = stage.join(format!("app_{name}"));
        io(fs::create_dir_all(to.parent().unwrap()), "stage assets")?;
        io(fs::copy(app.join(&name), to), "stage assets")?;
    }
    manifest.omit_assets(app, "android", stage, &Default::default())?;
    let map = stage.join("app.plan.map.json");
    if io(map.try_exists(), "check the plan map")? {
        let bytes = io(fs::read(map), "read the plan map")?;
        let doc: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        if let Some(images) = doc.get("svgImages") {
            let plan = io(fs::read(stage.join("app.plan")), "read the Android plan")?;
            if doc["digest"] != contract::plan_digest(&plan) {
                return Err("The SVG image list is for another plan. Rebuild the app.".into());
            }
            let paths: Vec<String> =
                serde_json::from_value(images.clone()).map_err(|e| e.to_string())?;
            let plan = exact_plan::Plan::decode(&plan)
                .map_err(|e| format!("decode Android plan for SVG images: {e}"))?;
            stage_drawings(app, stage, &plan, &paths)?;
        }
    }
    Ok(())
}

pub(crate) fn stage_drawings(
    app: &Path,
    stage: &Path,
    plan: &exact_plan::Plan,
    paths: &[String],
) -> Result<()> {
    let load_sizes = !paths.is_empty() && exact_core_plan::load_sizes(plan);
    for path in paths {
        let png = contract::android_svg(app, path, load_sizes)
            .and_then(|drawing| drawing.png(false))
            .map_err(|e| format!("Cannot draw {path} ({e}). Use a static SVG or PNG."))?;
        let name = path
            .strip_prefix("assets/")
            .ok_or("expected an asset path")?;
        let output = stage.join("ExactImages").join(format!("{name}.png"));
        io(
            fs::create_dir_all(output.parent().unwrap()),
            "stage SVG images",
        )?;
        io(fs::write(output, png), "write SVG image")?;
    }
    Ok(())
}

/// Writes what a hybrid APK holds for signed updates (LLP 1030.006): `delivery.json`, checked
/// against the wall clock, with the identity of the APK and the host features it links; and
/// `delivery-assets.json` with the digest of each embedded file an update can replace.
///
/// `stage` holds the APK's `assets`, `lib` and `dex`. `facts` has the build's `name=value`
/// answers, one per line, and `modules` the sources it generated for the app's modules.
pub fn stage_delivery(app: &Path, stage: &Path, facts: &Path, modules: &Path) -> Result<()> {
    let source = contract::delivery_file(app);
    let assets = &stage.join("assets");
    let facts = io(fs::read_to_string(facts), "read the build's facts")?;
    let mut facts: BTreeMap<&str, &str> = facts.lines().filter_map(|l| l.split_once('=')).collect();
    let has_app_code = facts
        .remove("app-code")
        .is_some_and(|value| !matches!(value, "" | "0"));
    let mut fact = |name: &str| {
        facts
            .remove(name)
            .map(|value| !matches!(value, "" | "0"))
            .ok_or_else(|| format!("stage-delivery needs {name}=<value>"))
    };
    let cleartext = fact("cleartext")?;
    let unsupported = [
        (fact("open-url")?, "openURL"),
        (fact("live-updates")?, "live activities"),
        (fact("drawn")?, "a world or surfaces"),
        (
            assets.join("launch.exls").exists(),
            "requests that start at launch",
        ),
    ];
    if let Some((_, what)) = unsupported.iter().find(|(used, _)| *used) {
        return Err(format!(
            "Android cannot update an app with {what} yet. Remove {} to build it without signed updates.",
            source.display()
        ));
    }
    let mut bootstrap = read(&source)?;
    if bootstrap.target != "android-arm64" {
        return Err(format!(
            "{} is for {:?}. Sign one with target \"android-arm64\" for this APK.",
            source.display(),
            bootstrap.target
        ));
    }
    let built = (exact_plan::FORMAT_VERSION, RUNTIME_ABI);
    if (bootstrap.plan_format, bootstrap.runtime_abi) != built {
        return Err(format!(
            "{} is for plan format {} and runtime ABI {}. Sign one for plan format {} and runtime ABI {}, which this build has.",
            source.display(),
            bootstrap.plan_format,
            bootstrap.runtime_abi,
            built.0,
            built.1
        ));
    }
    if !bootstrap.origin.starts_with("https:") && !cleartext {
        return Err(format!(
            "{} has the local origin {}, which Android refuses in a release. Use https, or pass --allow-cleartext for local testing.",
            source.display(),
            bootstrap.origin
        ));
    }
    let linked = &mut bootstrap.linked_capabilities;
    if linked.iter().any(|name| name.starts_with("host.")) {
        return Err(format!(
            "{} cannot declare host capabilities. The build records the ones it links.",
            source.display()
        ));
    }
    let mut embedded = BTreeMap::new();
    for name in feature_host().files.iter().map(|file| file.asset) {
        let path = assets.join(name);
        if path.is_file() {
            let bytes = io(fs::read(path), "read an embedded file")?;
            let blob = Blob {
                sha256: Sha256::digest(&bytes).into(),
                bytes: bytes.len() as u64,
            };
            embedded.insert(name.to_owned(), blob);
        }
    }
    if !embedded.contains_key("app.plan") {
        return Err("the APK has no app.plan".into());
    }
    linked.insert(ANDROID_HOST.into());
    if embedded.contains_key(ANDROID_COLLECTION.asset) {
        linked.insert(ANDROID_COLLECTION.feature.into());
    }
    if has_app_code {
        let plan_bytes = io(fs::read(assets.join("app.plan")), "read app.plan")?;
        let plan = exact_plan::Plan::decode(&plan_bytes)
            .map_err(|e| format!("decode app.plan for delivery digest: {e:?}"))?;
        let config = crate::hybrid_verify::app_config(app)?;
        let digest = exact_library_build::delivery_digest(
            app,
            exact_library_build::Host::Android,
            &plan,
            &config,
        )?
        .ok_or("Android delivery marked app-code=1 without compiled app code")?;
        linked.insert(format!("{}{digest}", exact_delivery::ANDROID_APP_CODE));
    }
    linked.extend(feature_host().plan_files(&embedded));
    // The engine reads the plans of a compiler with its own schema and no others.
    let schema = (exact_plan::FORMAT_DIGEST, exact_schema::SCHEMA_DIGEST);
    linked.insert(format!(
        "{ANDROID_HOST}.schema:{:016x}{:016x}",
        schema.0, schema.1
    ));
    linked.extend(features(app, stage, &facts, modules)?);
    let mut packaged = BTreeMap::new();
    for (folder, prefix) in [("assets", "assets/"), ("lib", "lib/"), ("dex", "")] {
        for (name, path) in files(&stage.join(folder))? {
            // The first pass precedes drawing the images and discarding the map.
            if folder == "assets" && name == "app.plan.map.json" {
                continue;
            }
            let bytes = io(fs::read(path), "read a packaged file")?;
            packaged.insert(format!("{prefix}{name}"), Sha256::digest(bytes).into());
        }
    }
    let packaged = packaged.iter().map(|(name, digest)| (&**name, *digest));
    bootstrap.embedded_bundle_id = Some(apk_id(&bootstrap, packaged));
    let json = |error| format!("serialize the delivery files: {error}");
    let bootstrap = serde_json::to_vec(&bootstrap).map_err(json)?;
    // The device refuses a file over the size limit, and each bundled file adds a line to it.
    DeliveryBootstrap::parse_for_launch(&bootstrap).map_err(|error| {
        format!("{error}. The build adds a line for each image, font and video. Bundle fewer of them, or remove {} to build without signed updates.", source.display())
    })?;
    let embedded = serde_json::to_vec(&embedded).map_err(json)?;
    for (name, bytes) in [
        ("delivery.json", bootstrap),
        ("delivery-assets.json", embedded),
    ] {
        io(fs::write(assets.join(name), bytes), "store delivery files")?;
    }
    Ok(())
}

/// What this APK links and an update cannot bring (LLP 1172.014 E7): each host feature, with
/// the value the build compiled in if it has one, the manifest, the sources generated for
/// the app's modules, account and links, and each bundled image, font and video.
fn features(
    app: &Path,
    stage: &Path,
    facts: &BTreeMap<&str, &str>,
    modules: &Path,
) -> Result<BTreeSet<String>> {
    let mut linked = BTreeSet::new();
    for (name, value) in facts {
        let name = name.replace('_', "-");
        match *value {
            "" | "0" => false,
            "1" => linked.insert(format!("{ANDROID_HOST}.{name}")),
            value => linked.insert(format!("{ANDROID_HOST}.{name}:{value}")),
        };
    }
    let short = |bytes: &[u8]| {
        let digest = encode_hex(Sha256::digest(bytes).into());
        digest[..16].to_owned()
    };
    let digest = |path: &PathBuf| -> Result<String> {
        io(fs::read(path), "read a packaged file").map(|bytes| short(&bytes))
    };
    let assets = stage.join("assets");
    let mut sources = files(modules)?;
    let merged = stage.join("kotlin-aars/AndroidManifest.xml");
    if merged.is_file() {
        sources.insert("AndroidManifest.xml".into(), merged);
    }
    // Without one the host's own manifest is packaged, which grants less.
    let mut manifest = match sources.remove("AndroidManifest.xml") {
        Some(manifest) => digest(&manifest)?,
        None => "none".into(),
    };
    // The first pass runs before dependency resolution can write the lock file.
    // Pin the archives on the final pass, including apps that link no app code.
    if stage.join("kotlin-aars").is_dir() {
        let mut archives = Sha256::new();
        let inputs = exact_library_build::android_dependency_inputs(app)?;
        if !inputs.is_empty() {
            let root = io(app.canonicalize(), "locate app directory")?;
            for input in inputs {
                let relative = exact_library_build::delivery::display_rel(&root, &input);
                if relative == "kotlin.lock.json" && !input.is_file() {
                    return Err("Missing kotlin.lock.json. Run `exact dev android` to resolve Android dependencies.".into());
                }
                archives.update(relative.as_bytes());
                archives.update([0]);
                let bytes = io(fs::read(&input), &format!("read {}", input.display()))?;
                archives.update(Sha256::digest(bytes));
            }
            manifest.push('#');
            manifest.push_str(&encode_hex(archives.finalize().into()));
        }
    }
    linked.insert(format!("{ANDROID_HOST}.manifest:{manifest}"));
    sources.retain(|name, _| [".kt", ".json"].iter().any(|kind| name.ends_with(kind)));
    let code: Result<String> = sources
        .iter()
        .map(|(name, path)| Ok(format!("{name} {}\n", digest(path)?)))
        .collect();
    if !sources.is_empty() {
        linked.insert(format!(
            "{ANDROID_HOST}.modules:{}",
            short(code?.as_bytes())
        ));
    }
    let mut bundled = files(&assets.join("app_assets"))?;
    // Font stacks name the bundled fonts, so they stay with them.
    let stacks = assets.join("font-stacks.json");
    if stacks.is_file() {
        bundled.insert("font-stacks.json".into(), stacks);
    }
    for (name, path) in files(&assets.join("ExactImages"))? {
        linked.insert(format!(
            "{ANDROID_HOST}.file:ExactImages/{name}#{}",
            digest(&path)?
        ));
    }
    for (name, path) in bundled {
        linked.insert(format!(
            "{ANDROID_HOST}.file:assets/{name}#{}",
            digest(&path)?
        ));
    }
    Ok(linked)
}

/// Every file under `root`, by its path from there.
pub(crate) fn files(root: &Path) -> Result<BTreeMap<String, PathBuf>> {
    let mut found = BTreeMap::new();
    let mut folders = vec![root.to_owned()];
    while let Some(folder) = folders.pop().filter(|folder| folder.is_dir()) {
        for entry in io(fs::read_dir(folder), "list files")? {
            let path = io(entry, "list files")?.path();
            if path.is_dir() {
                folders.push(path);
            } else if let Ok(name) = path.strip_prefix(root) {
                let name = name.to_string_lossy().replace('\\', "/");
                found.insert(name, path);
            }
        }
    }
    Ok(found)
}

#[cfg(test)]
#[allow(dead_code)]
#[path = "../../../delivery/tests/common/mod.rs"]
mod signed;

#[cfg(test)]
mod tests {
    use super::signed;
    use super::*;

    #[test]
    fn android_delivery_keeps_compiled_app_code_digest_on_ui_ts_edits_and_refuses_code_edits() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        fs::write(
            app.join("app.json"),
            r#"{"app":{"id":"dev.exact.and.upd","name":"Upd"}}"#,
        )
        .unwrap();
        let mut boot_fixture = signed::Fixture::new();
        boot_fixture.root.expires_at = u64::from(u32::MAX);
        let root_text = String::from_utf8(boot_fixture.bootstrap().root_bytes).unwrap();
        fs::write(
            app.join("delivery.json"),
            serde_json::json!({
                "domain": boot_fixture.root.domain,
                "channel": boot_fixture.root.channel,
                "origin": "https://updates.example.com",
                "root_version": 1,
                "root_text": root_text,
                "target": "android-arm64",
                "runtime_abi": RUNTIME_ABI,
                "plan_format": exact_plan::FORMAT_VERSION,
                "schema_version": 1
            })
            .to_string(),
        )
        .unwrap();

        let stage_case = |label: &str, rs_body: &str, ts_body: &str| {
            fs::write(
                app.join("app.contract"),
                format!(
                    "component App:\n  resource r = fromRs() as shape string\n  resource t = fromTs() as shape string\n  view:\n    column:\n      text \"{label}\"\n      text r\n      text t\n"
                ),
            )
            .unwrap();
            fs::write(app.join("app.rs"), rs_body).unwrap();
            fs::write(app.join("app.ts"), ts_body).unwrap();
            let plan = contract::compile_path(&app.join("app.contract")).unwrap();
            let st = tempfile::tempdir().unwrap();
            let assets = st.path().join("assets");
            let modules = st.path().join("modules");
            fs::create_dir_all(&assets).unwrap();
            fs::create_dir_all(&modules).unwrap();
            fs::write(assets.join("app.plan"), plan.encode()).unwrap();
            let facts = st.path().join("facts.txt");
            fs::write(
                &facts,
                "cleartext=0\nopen-url=0\nlive-updates=0\ndrawn=0\napp-code=1\n",
            )
            .unwrap();
            stage_delivery(app, st.path(), &facts, &modules).unwrap();
            let raw = fs::read(assets.join("delivery.json")).unwrap();
            serde_json::from_slice::<DeliveryBootstrap>(&raw)
                .unwrap()
                .linked_capabilities
        };

        let check = |installed: &BTreeSet<String>, listed: BTreeSet<String>| -> String {
            let mut fixture = signed::Fixture::new();
            fixture.envelope.linked_capabilities = installed.clone();
            let mut update = fixture.manifest(&[("app.plan", b"plan")]);
            update.linked_capabilities = listed;
            let s = fixture.signed(1, &update);
            fixture
                .open()
                .stage_update(s.input(), signed::SCHEMA)
                .map_or_else(|e| e.to_string(), |_| "staged".into())
        };

        let rs_v1 = r#"use exact_app::Error;
#[derive(Default)]
struct App;
exact_app::export!(App: fromRs);
impl App {
    async fn from_rs(&self) -> Result<String, Error> { Ok("v1".into()) }
}
"#;
        let digest_of = |caps: &BTreeSet<String>| -> String {
            caps.iter()
                .find(|c| c.starts_with(exact_delivery::ANDROID_APP_CODE))
                .expect("compiled app-code capability")
                .clone()
        };

        let installed = stage_case(
            "Hello v1",
            rs_v1,
            "export function fromTs() { return 'ts1'; }\n",
        );
        let installed_digest = digest_of(&installed);

        // UI + app.ts edit keeps the same compiled app-code digest -> accepted even though
        // the plan digest changes.
        let v2 = stage_case(
            "Hello v2",
            rs_v1,
            "export function fromTs() { return 'ts2'; }\n",
        );
        assert_eq!(installed_digest, digest_of(&v2));
        assert_eq!(check(&installed, v2), "staged");

        // app.rs edit changes the digest -> refused by exact-delivery (LLP 1172.014 E7).
        let rs_v2 = rs_v1.replace("\"v1\"", "\"v2\"");
        let v3 = stage_case(
            "Hello v2",
            &rs_v2,
            "export function fromTs() { return 'ts2'; }\n",
        );
        assert_ne!(installed_digest, digest_of(&v3));
        let err = check(&installed, v3);
        assert!(
            err.contains("compiled app code, which only a new binary can change"),
            "{err}"
        );
    }
}
