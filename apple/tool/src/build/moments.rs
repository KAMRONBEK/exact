//! The moments at which the UIKit host calls every linked feature (`P9`).
//!
//! The host calls one function for a moment. Its body is written here: a call for each function in
//! the list that a file of this app declares, in the order of the list. When an app links none of
//! them, the empty function in the host stands.

use std::{collections::BTreeSet, fs, io, path::Path, path::PathBuf};

const HOST: &str = "(_ host: SessionView)";
const VIEW: &str = "(_ host: SessionView, _ id: UInt32, _ view: UIView)";

/// A function of the host, its parameters, and the calls that make up its body.
const MOMENTS: [(&str, &str, &[&str]); 7] = [
    (
        "closeLinkedHosts",
        HOST,
        &[
            "closeSharedElements(host)",
            "closeDeliveryHost(host)",
            "closeRowRasterHost(host)",
            "closeWorkerHost(host)",
            "closeHapticCommands(host)",
            "closeContextClick(host)",
            "closePointerTips(host)",
            "closeClipboardWriter(host)",
            "closeSounds(host)",
            "closeEventStreams(host)",
            "closeScreenRequests(host)",
            "closeFoldHost(host)",
            "disposeDisplayCorner(host)",
            "disposeVideoViews(host)",
            "disposeNativeViews(host)",
            "closeReaders(host)",
            "closeMaterialHost(host)",
            "closeGlassUnions(host)",
            "closeBoxShadowHost(host)",
            "closeTransformHost(host)",
            "closeScrollEdgeHost(host)",
            "closeRefreshHost(host)",
            "closeMotionHost(host)",
            "closeArrangements(host)",
            "closeTabBarHost(host)",
            "closeCustomFontsHook(host)",
            "closeIbexCarrierHost(host)",
            "closeImageLoadHost(host)",
        ],
    ),
    (
        "drainLinkedCommands",
        HOST,
        &[
            "drainHapticCommands(host)",
            "drainDeliveryChecks(host)",
            "drainClipboardWrites(host)",
            "drainSounds(host)",
            "drainEventStreams(host)",
        ],
    ),
    (
        "syncLinkedFaces",
        "(_ host: SessionView, _ id: UInt32)",
        &[
            "videoFace(host, id)",
            "nativeViewFace(host, id)",
            "materialFace(host, id)",
            "scrollEdgeFaceHook(host, id)",
            "refreshFaceHook(host, id)",
        ],
    ),
    (
        "retireLinkedView",
        "(_ host: SessionView, _ id: UInt32, _ view: UIView, departing: Bool, held: Bool)",
        &[
            "detachPointer(view)",
            "discardRevealTravel(view)",
            "retireScrollZoom(view, keepingDisplay: departing || held)",
            "retireModelCanvas(view)",
            "retireVideo(host, view, keepingDisplay: departing)",
            "retireNativeView(host, view, keepingDisplay: departing)",
            "retireReader(host, view, keepingDisplay: departing || held)",
            "retireMaterial(host, id, view, keepingDisplay: departing || held)",
            "retireBoxShadowHook(host, id)",
            "retireTransformHook(host, id, keepingDisplay: departing || held)",
            "retireTabBarAccessoryHook(host, id)",
        ],
    ),
    (
        "resetLinkedView",
        VIEW,
        &[
            "detachPointer(view)",
            "resetRecycledVideo(host, view)",
            "resetRecycledNativeView(host, view)",
            "resetRecycledReader(host, view)",
            "resetRecycledMaterial(host, id, view)",
            "resetRecycledBoxShadow(host, id)",
            "resetRecycledTransform(host, id, view)",
            "resetRecycledScrollEdge(host, id, view)",
            "resetScrollZoom(view)",
            "resetRecycledRefreshHook(host, id, view)",
        ],
    ),
    (
        "refreshLinkedStyles",
        HOST,
        &[
            "refreshRadioGroups(host)",
            "refreshHeaderGrounds(host)",
            "refreshMaterialAppearanceHook(host)",
            "refreshBoxShadowAppearanceHook(host)",
            "refreshMotionAppearanceHook(host)",
        ],
    ),
    (
        "settleLinkedHosts",
        "(_ host: SessionView, _ revision: Revision, _ shown: Snapshot, _ changed: @autoclosure () -> Set<UInt32>, _ placed: @autoclosure () -> Set<UInt32>, _ animated: Bool)",
        &[
            "flushPendingBeginRefreshingHook(host)",
            "applyTransformDeltaHook(host, revision)",
            "syncMotionApplyHook(host, changed())",
            "reapplyMotionTransformsHook(host, revision)",
            "applyScrollZoom(host, revision, shown, changed().union(placed()))",
            "stageListPlacementsHook(host)",
            "finishRowRasterApply(host, shown)",
            "applySystemBars(host, revision)",
            "refreshPointerTips(host)",
            "settleGlassUnions(host, revision, shown, changed().union(placed()), animated)",
            "refreshWidgetBackOwners(host, changed().union(placed()))",
            "settleBarSpaces(host, revision)",
            "refreshDateSuggestions(host, shown, changed())",
            "refreshSliderLists(host, shown, changed(), !revision.removals.isEmpty)",
        ],
    ),
];

/// The functions with parameters that a file gives the others. An empty function of the host is
/// generic, so it is none of them.
fn declared(source: &str) -> impl Iterator<Item = &str> {
    source.lines().filter_map(|line| {
        let (before, after) = line.split_once("func ")?;
        let (name, parameters) = after.split_once('(')?;
        let given = !before.contains("private") && !parameters.starts_with(')');
        given.then_some(name)
    })
}

/// The Swift functions of the moments for an app that links these sources.
pub(super) fn moments<'a>(sources: impl IntoIterator<Item = &'a str>) -> String {
    let linked: BTreeSet<&str> = sources.into_iter().flat_map(declared).collect();
    let mut out = String::from("import UIKit\n");
    for (moment, parameters, calls) in MOMENTS {
        let is_linked = |call: &&&str| linked.contains(call.split('(').next().unwrap());
        let body: Vec<_> = calls.iter().filter(is_linked).copied().collect();
        if !body.is_empty() {
            let body = body.join("\n  ");
            out += &format!("@MainActor func {moment}{parameters} {{\n  {body}\n}}\n");
        }
    }
    out
}

/// Embedded hosts keep the generated declarations in memory until all presenters are selected.
pub(super) fn for_sources(sources: &[PathBuf], generated: &str) -> io::Result<String> {
    let swift = |path: &&PathBuf| path.extension().is_some_and(|kind| kind == "swift");
    let read = sources.iter().filter(swift).map(fs::read_to_string);
    let texts = read.collect::<io::Result<Vec<_>>>()?;
    Ok(moments(texts.iter().map(String::as_str).chain([generated])))
}

/// Add the moments of an app to its Swift files.
pub fn link(out: &Path, sources: &mut Vec<PathBuf>) -> io::Result<()> {
    let file = out.join("Moments.swift");
    fs::write(&file, for_sources(sources, "")?)?;
    sources.push(file);
    Ok(())
}

#[cfg(test)]
#[path = "moments_tests.rs"]
mod tests;
