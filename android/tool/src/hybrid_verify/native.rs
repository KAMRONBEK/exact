//! Native libraries of Android archives in a package. The receipt names each one and its content.

use super::{delivery, elf, game, native_views, HYBRID_LIB, SURFACE_LIB};
use crate::Result;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;

pub(super) const DIR: &str = "lib/arm64-v8a/";

/// The [NDK libraries](https://developer.android.com/ndk/guides/stable_apis) of API 29, the lowest
/// API that an app can select.
const PLATFORM: [&str; 23] = [
    "libEGL.so",
    "libGLESv1_CM.so",
    "libGLESv2.so",
    "libGLESv3.so",
    "libOpenMAXAL.so",
    "libOpenSLES.so",
    "libaaudio.so",
    "libamidi.so",
    "libandroid.so",
    "libbinder_ndk.so",
    "libc.so",
    "libcamera2ndk.so",
    "libdl.so",
    "libjnigraphics.so",
    "liblog.so",
    "libm.so",
    "libmediandk.so",
    "libnativewindow.so",
    "libneuralnetworks.so",
    "libstdc++.so",
    "libsync.so",
    "libvulkan.so",
    "libz.so",
];

pub(super) fn check(
    found: &BTreeMap<&str, &[u8]>,
    receipt: Option<&[u8]>,
    needed: impl Fn(&str, &[u8]) -> Result<String>,
) -> Result<()> {
    let mut approved = receipt
        .map(native_views::receipt)
        .transpose()?
        .map(|receipt| receipt.3)
        .unwrap_or_default();
    for (name, data) in found {
        let digest = approved.remove(*name);
        reject_if!(digest != Some(format!("{:x}", Sha256::digest(data))) =>
            "{DIR}{name} is not a native library that the app approved. Rebuild the app.");
        elf(data).map_err(|e| format!("{DIR}{name}: {e}"))?;
        let entry = format!("{DIR}{name}");
        let section = needed(&entry, data)?;
        let other =
            game::needed(&section).find(|n| !PLATFORM.contains(n) && !found.contains_key(n));
        if let Some(other) = other {
            bail!("{entry} needs {other}, which Android does not provide. Select a library that contains it and approve it in app.json android.contributions.");
        }
    }
    if let Some(name) = approved.keys().next() {
        bail!("{DIR}{name} is missing. Rebuild the app with its approved native libraries.");
    }
    Ok(())
}

/// Check the same in the staged directory that a Play build takes.
pub(super) fn check_stage(
    stage: &Path,
    receipt: Option<&[u8]>,
    needed: impl Fn(&str, &[u8]) -> Result<String>,
) -> Result<()> {
    let error = |e: std::io::Error| format!("Cannot read {DIR}: {e}");
    let mut files = BTreeMap::new();
    for entry in std::fs::read_dir(stage.join(DIR)).map_err(error)? {
        let entry = entry.map_err(error)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if ![HYBRID_LIB, SURFACE_LIB, delivery::LIB].contains(&format!("{DIR}{name}").as_str()) {
            files.insert(name, std::fs::read(entry.path()).map_err(error)?);
        }
    }
    let found = files
        .iter()
        .map(|(name, data)| (name.as_str(), data.as_slice()))
        .collect();
    check(&found, receipt, needed)
}

#[cfg(test)]
mod tests;
