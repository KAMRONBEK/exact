//! What the uniform renderer adds to a hybrid APK, and that no other APK has it
//! (LLP 1172.023.007 D16).

use super::{check_host_library, HashMap, HashSet, HybridTools, Result};
use contract::Manifest;

pub(crate) const LIB: &str = "lib/arm64-v8a/libexact_uniform.so";
pub(crate) const CLASS: &str = "UniformNative";
pub(crate) const METHODS: [&str; 35] = [
    "apply", "close", "colours", "compiled", "controls", "course", "drawings", "drop", "edges",
    "end", "face", "field", "fields", "font", "forget", "gone", "keep", "lacks", "letGo", "letter",
    "looks", "missing", "open", "picture", "place", "prepare", "refresh", "rest", "scroll",
    "shown", "still", "tile", "wanted", "whole", "window",
];

pub(crate) const DECODER: (&str, &[&str]) = ("DecoderNative", &["decode", "open", "sampled"]);

/// Whether app.json names the renderer.
pub(crate) fn draws(manifest: &Manifest) -> bool {
    manifest.json["renderer"] == "uniform"
}

/// `manifest` is None where the APK is checked without the app's folder.
pub(crate) fn check(
    manifest: Option<&Manifest>,
    entries: &HashMap<&str, &[u8]>,
    engine: &HashSet<&str>,
    tools: &dyn HybridTools,
) -> Result<()> {
    let library = entries.get(LIB);
    reject_if!(engine.contains("exact_uniform_font") != library.is_some() =>
        "The engine must lend the uniform renderer its fonts exactly when present. Rebuild the APK.");
    if let Some(manifest) = manifest {
        reject_if!(library.is_some() != draws(manifest) =>
            "{LIB} disagrees with the renderer in app.json. Rebuild the APK.");
    }
    match library {
        Some(library) => {
            let classes: [(&str, &[&str]); 2] = [DECODER, (CLASS, &METHODS)];
            check_host_library(LIB, &classes, library, tools)
        }
        None => Ok(()),
    }
}
