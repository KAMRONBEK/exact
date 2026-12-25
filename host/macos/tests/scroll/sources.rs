/// What Scroll.swift links in an app, with doubles for the rest of the host.
pub fn sources() -> Vec<&'static str> {
    let color = include_str!("../../swift/Borders.swift");
    vec![
        color.split_once("func macPaintMatches").unwrap().0,
        "typealias ListPlacementRow = ExactSceneScrollPlacement",
        include_str!("../../swift/PageZoom.swift"),
        include_str!("../../swift/MacDeferredWrites.swift"),
        include_str!("../../../../apple/list-placement/SwipeRow.swift"),
        include_str!("../../swift/Swipe.swift"),
        include_str!("../../swift/GeometryClip.swift"),
        include_str!("../../swift/InspectorReader.swift"),
        include_str!("../../swift/IdentifiedView.swift"),
        include_str!("../../swift/ScrollReports.swift"),
        include_str!("../../swift/ListPlacement.swift"),
        include_str!("../../swift/WheelDelta.swift"),
        include_str!("../../swift/LineWheel.swift"),
        include_str!("../../../../apple/list-placement/AppliedPlacement.swift"),
        include_str!("../../swift/StripReader.swift"),
        include_str!("../../swift/DeferredDisplays.swift"),
        include_str!("../../../../apple/list-placement/SectionPinning.swift"),
        include_str!("../../swift/SectionHeaders.swift"),
        include_str!("../../swift/Reveal.swift"),
        include_str!("../../swift/MacRefresh.swift"),
        include_str!("../../swift/Hover.swift"),
        include_str!("../ScrollDoubles.swift"),
    ]
}
