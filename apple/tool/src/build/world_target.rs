//! Shared Apple Metal world archive builder for non-iOS Apple targets (`aarch64-apple-darwin`,
//! `LLP 1252` Slice 3, `P11`).

use super::{native_views::local::Packages, world::ArchiveOptions};
use crate::{root, Result};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

/// Build and return the `exact_apple_world` staticlib archive for `target` (`aarch64-apple-darwin`
/// on macOS) with optional macOS release DWARF line tables (`LLP 1258.002` D3) and dev-only
/// `--cfg exact_world_snapshot` readback (`LLP 1258.000` D3), reusing `world_audit` and world
/// manifest resolution identically to iOS (`P11`).
pub fn build_target_world_archive_with_options(
    app_dir: &Path,
    given: &super::surface::Given,
    target: &str,
    out: &Path,
    debug_info: bool,
    snapshot_capture: bool,
) -> Result<Option<(PathBuf, BTreeMap<String, String>)>> {
    let options = ArchiveOptions {
        debug_info,
        snapshot_capture,
        ..Default::default()
    };
    build(app_dir, given, target, out, options)
}

pub fn build_macos_world_archive(
    app_dir: &Path,
    given: &super::surface::Given,
    target: &str,
    out: &Path,
    release: bool,
    packages: &Packages,
    app_code: bool,
) -> Result<Option<(PathBuf, BTreeMap<String, String>)>> {
    let options = macos_options(release, packages.selected(), app_code);
    build(app_dir, given, target, out, options)
}

pub(super) fn macos_options(release: bool, packages: bool, app_code: bool) -> ArchiveOptions {
    ArchiveOptions {
        debug_info: release,
        snapshot_capture: !release,
        share_unwinder: packages || app_code,
        ..Default::default()
    }
}

fn build(
    app_dir: &Path,
    given: &super::surface::Given,
    target: &str,
    out: &Path,
    options: ArchiveOptions,
) -> Result<Option<(PathBuf, BTreeMap<String, String>)>> {
    let worlds = world_rows(app_dir, given)?;
    return_if!(worlds.is_empty() => Ok(None));
    let archive = super::world::build_archive_with_options(
        &root(),
        app_dir,
        (&worlds, given),
        target,
        out,
        options,
    )?;
    Ok(Some((archive, worlds)))
}

pub(super) fn world_rows(
    app_dir: &Path,
    given: &super::surface::Given,
) -> Result<BTreeMap<String, String>> {
    let manifest_path = app_dir.join("app.json");
    return_if!(!manifest_path.is_file() => Ok(BTreeMap::new()));
    let text = fs::read_to_string(&manifest_path)?;
    let val: serde_json::Value = serde_json::from_str(&text)?;
    let mut worlds = super::publication::worlds(&val)?;
    worlds.extend(given.shaders.rows());
    Ok(worlds)
}

#[test]
fn macos_world_shares_only_with_native_code() {
    for release in [false, true] {
        assert!(!macos_options(release, false, false).share_unwinder);
        assert!(macos_options(release, true, false).share_unwinder);
        assert!(macos_options(release, false, true).share_unwinder);
    }
}
