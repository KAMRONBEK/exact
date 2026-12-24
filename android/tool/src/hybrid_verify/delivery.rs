//! What signed updates add to a hybrid APK, and that no other APK has any of it (LLP 1030.006).

use super::{check_platform_needed, verify, HashMap, HashSet, HybridTools, Path, Result};
use crate::delivery::{apk_id, feature_host, read};
pub(crate) use crate::delivery::{ASSET as BOOTSTRAP, EMBEDDED};
use exact_delivery::{Blob, DeliveryBootstrap, ANDROID_HOST};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub(crate) const LIB: &str = "lib/arm64-v8a/libexact_delivery.so";
pub(crate) const APPLICATION: &str = "exact.android.ExactDeliveryApplication";
pub(crate) const NATIVE: &str = "exact.android.DeliveryNative";
pub(crate) const METHODS: [&str; 11] = [
    "activate", "blob", "boot", "crashed", "files", "healthy", "open", "refuse", "shown", "stage",
    "status",
];

pub(crate) struct Apk<'a> {
    pub expected: bool,
    pub allow_cleartext: bool,
    pub entries: &'a HashMap<&'a str, &'a [u8]>,
    /// The SHA-256 of each entry's content.
    pub contents: &'a HashMap<&'a str, [u8; 32]>,
    pub app_dir: Option<&'a Path>,
    pub dex: &'a HashSet<String>,
    pub tree: &'a str,
}

pub(crate) fn content(entry: &verify::Entry<'_>) -> Result<[u8; 32]> {
    let mut hash = Sha256::new();
    entry.extract(&mut hash)?;
    Ok(hash.finalize().into())
}

pub(crate) fn check(apk: &Apk<'_>, tools: &dyn HybridTools) -> Result<()> {
    let application = verify::attribute(apk.tree, "      E: application ", "name(0x01010003)");
    let runs = application
        .into_iter()
        .flatten()
        .any(|name| verify::quoted(name) == Some(APPLICATION));
    if !apk.expected {
        let class = [NATIVE, APPLICATION]
            .into_iter()
            .find(|c| apk.dex.contains(*c));
        reject_if!(runs || class.is_some() =>
            "APK without delivery.json has {} (violates P9)", class.unwrap_or(APPLICATION));
        return Ok(());
    }
    reject_if!(!runs => "AndroidManifest.xml must name {APPLICATION} for signed updates");
    for class in [NATIVE, APPLICATION] {
        reject_if!(!apk.dex.contains(class) => "signed updates need DEX class {class}");
    }
    let entry = |name: &str| {
        let entry = apk.entries.get(name).copied();
        entry.ok_or_else(|| format!("signed updates need {name}; rebuild the APK"))
    };
    let library = entry(LIB)?;
    check_platform_needed(LIB, &tools.needed(LIB, library)?)?;
    let exports = tools.exported(LIB, library)?;
    let mut exports: Vec<_> = verify::export_names(&exports).collect();
    exports.sort_unstable();
    let methods = METHODS.map(|name| format!("Java_exact_android_DeliveryNative_{name}"));
    reject_if!(exports != methods => "{LIB} exports {exports:?}, expected {methods:?}");

    let (bootstrap, _) = DeliveryBootstrap::parse_for_launch(entry(BOOTSTRAP)?)
        .map_err(|error| format!("{BOOTSTRAP}: {error}"))?;
    reject_if!(!apk.allow_cleartext && !bootstrap.origin.starts_with("https:") =>
        "release hybrid APK takes updates from {}; use https", bootstrap.origin);
    let embedded: BTreeMap<String, Blob> =
        serde_json::from_slice(entry(EMBEDDED)?).map_err(|error| format!("{EMBEDDED}: {error}"))?;
    let mut packaged = BTreeMap::new();
    for name in feature_host().files.iter().map(|file| file.asset) {
        if let Some(bytes) = apk.entries.get(&*format!("assets/{name}")) {
            let blob = Blob {
                sha256: Sha256::digest(bytes).into(),
                bytes: bytes.len() as u64,
            };
            packaged.insert(name.to_owned(), blob);
        }
    }
    reject_if!(embedded != packaged =>
        "{EMBEDDED} does not name the packaged plan files; rebuild the APK");
    let linked = &bootstrap.linked_capabilities;
    reject_if!(!linked.contains(ANDROID_HOST) || !feature_host().plan_files(&embedded).is_subset(linked) =>
        "{BOOTSTRAP} does not list the host features of the packaged plan; rebuild the APK");
    let id = apk_id(
        &bootstrap,
        apk.contents.iter().map(|(name, digest)| (*name, *digest)),
    );
    reject_if!(bootstrap.embedded_bundle_id != Some(id) =>
        "{BOOTSTRAP} does not identify the packaged APK; rebuild it");
    if let Some(app) = apk.app_dir {
        let mut source = read(&app.join("delivery.json"))?;
        reject_if!(!source.linked_capabilities.is_subset(linked) =>
            "{BOOTSTRAP} lacks a capability that the app's delivery.json declares; rebuild the APK");
        source.linked_capabilities.clone_from(linked);
        source
            .embedded_bundle_id
            .clone_from(&bootstrap.embedded_bundle_id);
        reject_if!(source != bootstrap =>
            "{BOOTSTRAP} is not the app's delivery.json; rebuild the APK");
    }
    Ok(())
}
