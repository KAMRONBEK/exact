const STYLE_CORNER_CLIP_HARNESS: &str = concat!(
    include_str!("StyleCornerClip.swift"),
    include_str!("../../../clip/InsetClip.swift"),
    include_str!("../../../swift/SnapAreas.swift"),
    include_str!("../../../scroll/SnapChanges.swift"),
    include_str!("../../../swift/SnapRests.swift"),
    include_str!("../../../list-placement/AppliedPlacement.swift"),
    include_str!("../../../list-placement/ListPlacement.swift"),
);

// Compile the same conditional calls that apply and mount use in the app.
fn guarded_call<'a>(source: &'a str, call: &str) -> &'a str {
    let at = source.find(call).unwrap();
    let start = source[..at].rfind("#if ").unwrap();
    let end = at + source[at..].find("#endif").unwrap() + "#endif".len();
    &source[start..end]
}

pub(super) fn source() -> String {
    let chrome = include_str!("../../../swift/Chrome.swift");
    let fit = &chrome
        [chrome.find("var chromeCoversWindow:").unwrap()..chrome.find("func chromeRect(").unwrap()];
    let apply = include_str!("../../../swift/ApplierApply.swift");
    let mount = include_str!("../../../swift/ApplierMount.swift");
    // The applier has appearance here. The snap probe in the same binary uses
    // a plain scroll view, so its list placement must keep the default flags.
    STYLE_CORNER_CLIP_HARNESS
        .replace("// Window fit", fit)
        .replace(
            "// Apply title frames",
            guarded_call(apply, "addTitleFrames("),
        )
        .replace("// Mount title frame", guarded_call(mount, "titleBacking("))
        .replace("#if APPEARANCE && ", "#if ")
}
