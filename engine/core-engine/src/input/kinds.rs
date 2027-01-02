use exact_plan::EventKind;

/// The local reader hides its private base URL (LLP 1253.002 D2). Links and
/// forms count from one. Request zero says that the document's process ended.
#[cfg(any(exact_reader_links, exact_reader_lost))]
pub(super) fn reader_navigation(
    request: u64,
    value: &str,
) -> Option<(EventKind, exact_plan::Value)> {
    use super::frames;
    #[cfg(exact_reader_lost)]
    if request == 0 {
        let texts = ["about:blank", "", "", value, "the document's process ended"];
        let record = frames::navigation(0, "", [false; 3], texts);
        return Some((EventKind::Navigateerror, record));
    }
    // A waiting page sends the kind, committed URL and destination on separate lines.
    // Only the low word is the page's navigation number.
    let (number, kind, url, destination) = if request >> 63 != 0 {
        let (kind, rest) = value.split_once('\n')?;
        let (url, destination) = rest.split_once('\n')?;
        (request & 0xffff_ffff, kind, url, destination)
    } else {
        let (kind, destination) = frames::followed(value);
        (request, kind, "about:blank", destination)
    };
    let texts = [url, destination, "", "", ""];
    let record = frames::navigation(number, kind, [false; 3], texts);
    Some((EventKind::Navigate, record))
}

/// Intrinsic measurements update layout without invoking a handler.
pub(crate) fn native_kind(kind: exact_scene::NativeEvent) -> Option<EventKind> {
    use exact_scene::NativeEvent;
    Some(match kind {
        NativeEvent::Beforeunload => EventKind::Beforeunload,
        NativeEvent::Activate => EventKind::Press,
        NativeEvent::Close => EventKind::Close,
        NativeEvent::Toggle => EventKind::Toggle,
        NativeEvent::RequestClose | NativeEvent::FileCancel => EventKind::Cancel,
        NativeEvent::Navigate => EventKind::Navigate,
        NativeEvent::Key => EventKind::Key,
        NativeEvent::HoverEnter | NativeEvent::HoverLeave => EventKind::Hover,
        NativeEvent::PointerDown => EventKind::Pointerdown,
        NativeEvent::PointerMove => EventKind::Pointermove,
        NativeEvent::PointerUp => EventKind::Pointerup,
        NativeEvent::PointerCancel => EventKind::Pointercancel,
        NativeEvent::Wheel => EventKind::Wheel,
        NativeEvent::HistorySwipe => EventKind::Historyswipe,
        NativeEvent::SwipeRight => EventKind::Swiperight,
        NativeEvent::SwipeLeft => EventKind::Swipeleft,
        NativeEvent::DetentRelease => EventKind::Detentrelease,
        NativeEvent::HeightRelease => EventKind::Heightrelease,
        NativeEvent::TransformRelease => EventKind::Transformrelease,
        NativeEvent::TransformGeometry => EventKind::Transformgeometry,
        NativeEvent::DoubleTap => EventKind::Dblclick,
        NativeEvent::LongPress => EventKind::Longpress,
        NativeEvent::Pan => EventKind::Pan,
        NativeEvent::PanCancel => EventKind::Pancancel,
        NativeEvent::PanRelease => EventKind::Panrelease,
        #[cfg(any(not(exact_core_product), exact_pinch))]
        NativeEvent::Pinch => EventKind::Pinch,
        #[cfg(any(not(exact_core_product), exact_pinch))]
        NativeEvent::PinchRelease => EventKind::Pinchrelease,
        #[cfg(not(any(not(exact_core_product), exact_pinch)))]
        NativeEvent::Pinch | NativeEvent::PinchRelease => return None,
        NativeEvent::ReorderDrop => EventKind::Reorderdrop,
        NativeEvent::Focus => EventKind::Focus,
        NativeEvent::Blur => EventKind::Blur,
        NativeEvent::Contextmenu => EventKind::Contextmenu,
        NativeEvent::DragStart => EventKind::Dragstart,
        NativeEvent::DragEnd => EventKind::Dragend,
        NativeEvent::LocalDrop | NativeEvent::LocalDropPreviewed => EventKind::Drop,
        NativeEvent::LocalEnter => EventKind::Dragenter,
        NativeEvent::LocalOver => EventKind::Dragover,
        NativeEvent::LocalLeave => EventKind::Dragleave,
        NativeEvent::SelectionChange => EventKind::Selectionchange,
        NativeEvent::ControlInput | NativeEvent::RangeReplacement | NativeEvent::MarkedInput => {
            EventKind::Input
        }
        NativeEvent::ControlChange | NativeEvent::UrlResult => EventKind::Change,
        NativeEvent::Load => EventKind::Load,
        NativeEvent::ImageError | NativeEvent::FileError => EventKind::Error,
        NativeEvent::Message => EventKind::Message,
        NativeEvent::Capture => EventKind::Capture,
        NativeEvent::IntrinsicSize
        | NativeEvent::RevealEnd
        | NativeEvent::RangeCommit
        | NativeEvent::ShareEnd => return None,
        NativeEvent::Submit => EventKind::Submit,
        NativeEvent::Paste => EventKind::Paste,
        NativeEvent::Refresh => EventKind::Refresh,
        NativeEvent::CompositionStart => EventKind::Compositionstart,
        NativeEvent::CompositionEnd => EventKind::Compositionend,
        NativeEvent::AtomPress => EventKind::Atompress,
        NativeEvent::Playing => EventKind::Playing,
        NativeEvent::Waiting => EventKind::Waiting,
        NativeEvent::Play => EventKind::Play,
        NativeEvent::Pause => EventKind::Pause,
        NativeEvent::Ended => EventKind::Ended,
        NativeEvent::MediaError => EventKind::Error,
        NativeEvent::Seeked => EventKind::Seeked,
        NativeEvent::TimeUpdate => EventKind::Timeupdate,
        NativeEvent::DurationChange => EventKind::Durationchange,
        NativeEvent::RateChange => EventKind::Ratechange,
        NativeEvent::PictureEnter => EventKind::Enterpictureinpicture,
        NativeEvent::PictureLeave => EventKind::Leavepictureinpicture,
        NativeEvent::PictureError => EventKind::Pictureinpictureerror,
        NativeEvent::ScrollDragStart => EventKind::Scrolldragstart,
        NativeEvent::ScrollDragEnd => EventKind::Scrolldragend,
        NativeEvent::DocumentScroll => EventKind::Scroll,
        NativeEvent::ScrollSnapChange => EventKind::Scrollsnapchange,
        NativeEvent::ZoomEnd => EventKind::Zoomend,
        NativeEvent::DetentChange => EventKind::ExactDetentChange,
        NativeEvent::AccessibilityFocus => EventKind::Accessibilityfocuschange,
        #[cfg(exact_geometry_observers)]
        NativeEvent::Resize => EventKind::Resize,
        #[cfg(exact_geometry_observers)]
        NativeEvent::Intersect => EventKind::Intersect,
        #[cfg(exact_geometry_observers)]
        NativeEvent::Truncation => EventKind::Truncationchange,
    })
}
