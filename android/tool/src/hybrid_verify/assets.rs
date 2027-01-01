//! Assets of Android archives in a package. The receipt names each one and its content.

use super::*;

/// Whether the host has a file at this path under `assets/`. A build on macOS takes a name in
/// other letter case for the same file.
pub(crate) fn is_host_asset(entry: &str) -> bool {
    let entry = entry.to_ascii_lowercase();
    let own = [
        HYBRID_PLAN,
        HYBRID_ADMISSION,
        HYBRID_VECTORS,
        HYBRID_IBC,
        HYBRID_LAUNCH_EXLS,
        HYBRID_FONT_STACKS,
        STREAMS_ASSET,
        collection::ASSET,
        WORLD_NAME_ASSET,
        ORIGIN_ASSET,
        INVENTORY,
        MODULES,
        KEEP,
        crate::app_code_aars::RECEIPT_ASSET,
        NOTICES,
        delivery::BOOTSTRAP,
        delivery::EMBEDDED,
    ];
    own.iter().any(|name| name.eq_ignore_ascii_case(&entry))
        || [BUNDLED_ASSET_PREFIX, "assets/exactimages/"]
            .iter()
            .any(|prefix| entry == prefix.trim_end_matches('/') || entry.starts_with(prefix))
        || entry.starts_with(widgets::PLANS)
        || entry.ends_with(".shaders")
        || entry.ends_with(".assets")
}

pub(super) fn is_drawing(name: &str) -> bool {
    name.strip_prefix("assets/ExactImages/")
        .and_then(|s| s.strip_suffix(".png"))
        .is_some_and(|s| valid_asset_path(s, &[".svg"]))
}

/// Refuse the videos in the app's folder that no APK can hold, before a build packages them.
pub fn check_videos(app: &Path, plan: &exact_plan::Plan) -> Result<()> {
    if !exact_core_link::plan_uses_video(plan) {
        return Ok(());
    }
    let manifest = contract::Manifest::read(app)?;
    // An APK can hold a listed file of any size.
    let listed = &manifest.assets(app, "android")? | &manifest.omitted_assets(app, "android")?;
    let size = |bytes: u64| (bytes * 10).div_ceil(MIB) as f64 / 10.0;
    let ([clip, clips], mut total) = (VIDEO_MIB, 0);
    let repair = "Use smaller files, or play a video from a web address.";
    for (name, path) in crate::delivery::files(&app.join("assets"))? {
        let name = format!("assets/{name}");
        let packaged = is_bundled_asset(&format!("assets/app_{name}"), &BUNDLED_VIDEO_EXTS);
        if packaged && !listed.contains(&name) {
            // A build packages no link.
            let len = path.symlink_metadata().map_or(0, |file| file.len());
            reject_if!(len > clip * MIB =>
                "{name} takes {} MiB, and an APK holds videos of up to {clip} MiB each. {repair}", size(len));
            total += len;
            reject_if!(total > clips * MIB =>
                "The videos up to {name} take {} MiB, and an APK holds up to {clips} MiB of videos. {repair}", size(total));
        }
    }
    Ok(())
}

// Video and font payloads have independent per-entry and total budgets in MiB. A sound has none:
// `sound` clips are at most 10 s, and an `audio` streams its file from the APK.
pub(crate) fn check_media(item: &verify::Entry, [video, audio, font]: &mut [u64; 3]) -> Result<()> {
    let name = item.name;
    if is_bundled_asset(name, &BUNDLED_IMAGE_EXTS) || is_drawing(name) {
        reject_if!(item.data.is_empty() || item.uncompressed_len == 0 =>
            "bundled image asset {name} is empty");
        return Ok(());
    }
    let len = item.data.len() as u64;
    let (any, [clip, clips]) = (u64::MAX / MIB, VIDEO_MIB);
    let (kind, unit, extensions, per_file, combined, total): (_, _, &[&str], _, _, _) =
        if is_bundled_asset(name, &BUNDLED_VIDEO_EXTS) {
            ("video", "clip", &BUNDLED_VIDEO_EXTS, clip, clips, video)
        } else if is_bundled_asset(name, &BUNDLED_AUDIO_EXTS) {
            ("audio", "clip", &BUNDLED_AUDIO_EXTS, any, any, audio)
        } else if is_bundled_asset(name, &BUNDLED_FONT_EXTS) {
            // One face for Chinese, Japanese or Korean takes 9 to 24 MiB.
            ("font", "file", &BUNDLED_FONT_EXTS, 32, 128, font)
        } else {
            bail!("unexpected hybrid APK entry {name}; remove v1 META-INF or unallowlisted assets");
        };
    reject_if!(item.method != 0 =>
        "bundled {kind} asset {name} must be stored uncompressed (aapt2 -0 {})", extensions.join(" -0 "));
    reject_if!(item.data.is_empty() || item.uncompressed_len == 0 =>
        "bundled {kind} asset {name} is empty");
    let single = per_file * MIB;
    reject_if!(len > single =>
        "bundled {kind} asset {name} ({len} bytes) exceeds per-{unit} limit ({single} bytes)");
    *total = total.saturating_add(len);
    let limit = combined * MIB;
    reject_if!(*total > limit =>
        "bundled {kind} assets total ({total} bytes) exceeds limit ({limit} bytes)");
    Ok(())
}

/// `found` has each asset that the host does not have itself. Only an asset with a name in the
/// receipt is read.
pub(super) fn check_with_extra<T>(
    found: BTreeMap<&str, T>,
    receipt: Option<&[u8]>,
    extra: Option<&BTreeMap<String, String>>,
    read: impl Fn(T, &mut Sha256) -> Result<()>,
) -> Result<()> {
    let mut selected = super::library_files(receipt, true, extra)?;
    for (name, asset) in found {
        let mut hash = Sha256::new();
        let digest = selected.remove(name);
        if digest.is_some() {
            read(asset, &mut hash)?;
        }
        reject_if!(digest != Some(format!("{:x}", hash.finalize())) =>
            "unexpected hybrid APK entry {name}; it is no asset of a selected Android library. Rebuild the app.");
    }
    if let Some(name) = selected.keys().next() {
        bail!("{name} is missing. Rebuild the app with its Android libraries.");
    }
    Ok(())
}

/// Check the same in the staged directory that a Play build takes.
pub(super) fn check_stage(
    stage: &Path,
    receipt: Option<&[u8]>,
    extra: Option<&BTreeMap<String, String>>,
) -> Result<()> {
    let mut files = BTreeMap::new();
    for (name, path) in crate::delivery::files(&stage.join("assets"))? {
        let name = format!("assets/{name}");
        if !is_host_asset(&name) {
            files.insert(name, path);
        }
    }
    let found = files.iter().map(|(name, path)| (&**name, path)).collect();
    check_with_extra(found, receipt, extra, |path, hash| {
        hash.update(fs::read(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?);
        Ok(())
    })
}

#[cfg(test)]
mod tests;
