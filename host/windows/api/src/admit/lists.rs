//! What the packaged runner accepts. Another digest of these lists is another protocol.
use exact_plan::EventKind;
use exact_schema::{NodeType, PropId};

pub(super) const PROPS: &[PropId] = {
    use PropId::*;
    &[
        Text,
        Type,
        Id,
        TestId,
        RetainFocus,
        SemanticTag,
        Lang,
        Disabled,
        Inert,
        DisabledStyled,
        FontShorthand,
        Href,
        HeadTitle,
        Value,
        AccessibilityLabel,
        AccessibilityRole,
        AccessibilityHeadingLevel,
        AccessibilityElementsHidden,
        AccessibilityOrientation,
        AccessibilityChecked,
        Checked,
        Min,
        Max,
        Step,
        AccessibilitySelected,
        AccessibilityActions,
        AccessibilityActiveDescendant,
        AccessibilityExpanded,
        AccessibilityPressed,
        AccessibilityBusy,
        AccessibilityDisabled,
        AccessibilityControls,
        AccessibilityDescribedBy,
        Interestfor,
        NavigationKey,
        NavigationBack,
        NavigationBar,
        NavigationScroll,
        NavigationSource,
        Virtualized,
        KeepMounted,
        ListRows,
        ListItemKey,
        EstimatedItemHeight,
        EstimatedItemWidth,
        ScrollStart,
        ScrollFollowEnd,
        ReachMargin,
        Command,
        Commandfor,
        Closedby,
        // The compiler groups an alert this way. Its boxes are drawn as they are.
        AlertPart,
        // A menu can name the box to stand beside.
        AnchorName,
        Destructive,
        TextReservation,
        // The compiler writes a grouped list's look as styles.
        ListStyle,
        GroupedAction,
        GroupedRowSeparator,
        // Windows adds none of these items or keys, but an icon's menu reads `status-quit`.
        MenuRemove,
        MenuKeys,
        // These describe a phone's surroundings and have no effect in a window.
        ViewportFit,
        KeyboardDismissMode,
        // The web gives this scroller the page. A window scrolls the box.
        ScrollDocument,
        DropAccept,
    ]
};

/// What only a text field reads.
pub(super) const FIELD: &[PropId] = {
    use PropId::*;
    &[
        Placeholder,
        InputMode,
        EnterKeyHint,
        HidesNavigationBar,
        Autocapitalize,
        Autocomplete,
        Autocorrect,
        Spellcheck,
        WritingSuggestions,
        Editable,
        Maxlength,
        Rows,
        Autofocus,
        AccessibilityInvalid,
    ]
};

pub(super) const NODES: &[NodeType] = {
    use NodeType::*;
    &[
        View, Text, List, ScrollView, Pressable, Control, TextInput, Head, Image, Svg, WebView,
    ]
};

/// What only an image or a drawing reads.
pub(super) const IMAGE: &[PropId] = &[PropId::ImageSource, PropId::Loading];
pub(super) const VECTOR: &[PropId] = &[PropId::ViewBox, PropId::PreserveAspectRatio];

#[cfg(feature = "video")]
/// The desktop player has no built-in playback controls.
pub(super) const VIDEO: &[PropId] = {
    use PropId::*;
    &[
        Src,
        Paused,
        Muted,
        Volume,
        PlaybackRate,
        Playsinline,
        Poster,
        VideoStart,
        VideoCuts,
        Autoplay,
        Loop,
        StartTime,
        EndTime,
        CurrentTime,
        Controls,
    ]
};

/// What only an `iframe` reads. [`crate::Art`] checks their values.
pub(super) const FRAME: &[PropId] = &[PropId::Src, PropId::Sandbox, PropId::FrameNavigation];

/// The control types that the host draws and operates.
pub(super) const CONTROLS: &[&str] = &[
    "button", "submit", "progress", "checkbox", "radio", "switch", "range", "select", "file",
];

/// The single-line fields. Each edits plain text and differs in its keyboard.
pub(super) const FIELDS: &[&str] = &[
    "text", "search", "email", "tel", "url", "number", "password",
    // A button over the system's dialog, which the plan counts as a field.
    "color",
];

#[cfg(feature = "video")]
pub(super) const MEDIA_EVENTS: &[EventKind] = &[
    EventKind::Play,
    EventKind::Playing,
    EventKind::Pause,
    EventKind::Seeked,
    EventKind::Ratechange,
    EventKind::Timeupdate,
    EventKind::Durationchange,
    EventKind::Ended,
];
#[cfg(feature = "video")]
pub(super) const SEEK: (&str, u64) = ("fastSeek", 2);

pub(super) const EVENTS: &[EventKind] = {
    use EventKind::*;
    &[
        Press,
        Key,
        Keycapture,
        Keyup,
        Focusin,
        Focusout,
        Resize,
        Navigate,
        Reachstart,
        Reachend,
        Scroll,
        Scrollend,
        Scrollsnapchange,
        Hover,
        Pointerdown,
        Pointerdowncapture,
        Pointermove,
        Pointerup,
        Pointercancel,
        Contextmenu,
        Pan,
        Panrelease,
        Pancancel,
        Input,
        Compositionstart,
        Change,
        Submit,
        Load,
        Error,
        Close,
        Cancel,
        Message,
        Currententrychange,
        Navigatesuccess,
        Navigateerror,
        Truncationchange,
        Drop,
        Dragenter,
        Dragover,
        Dragleave,
    ]
};

pub(super) const POINTER: &[EventKind] = &[
    EventKind::Pointerdown,
    EventKind::Pointerdowncapture,
    EventKind::Pointermove,
    EventKind::Pointerup,
    EventKind::Pointercancel,
    EventKind::Contextmenu,
];

/// The `scrollIntoView` that names a row by its key.
pub(super) const KEYED: (&str, u64) = ("scrollIntoView", 7);

/// `share` is not here, because the ready-made programs lack it and their protocol says so.
pub(super) const COMMANDS: &[(&str, u64)] = &[
    ("motion", 1),
    ("focus", 0),
    ("focus", 1),
    ("haptic", 1),
    ("setSelectionRange", 3),
    ("setSelectionRange", 4),
    ("format", 2),
    ("format", 3),
    ("setRangeText", 2),
    ("setRangeText", 4),
    ("setRangeText", 5),
    ("preventDefault", 0),
    ("stopPropagation", 0),
    ("scrollIntoView", 4),
    KEYED,
    ("scrollBy", 2),
    ("scrollBy", 3),
    ("showModal", 1),
    ("close", 0),
    ("close", 1),
    ("showPopover", 2),
    ("togglePopover", 2),
    ("showPopover", 3),
    ("showPopover", 4),
    ("togglePopover", 3),
    ("hidePopover", 1),
    ("hideWindow", 0),
    ("requestFullscreen", 0),
    ("exitFullscreen", 0),
    ("blur", 0),
    ("blur", 1),
    ("copyText", 1),
    ("openURL", 1),
    ("saveFile", 4),
    ("showFile", 2),
    ("showPicker", 1),
    ("openWindow", 1),
    ("openWindow", 2),
    ("setScheme", 1),
    // The engine runs it, so no host sees the command.
    ("setMode", 2),
    ("setLocale", 1),
    (exact_plan::FORGET, 1),
    // The third argument says that it goes to an `iframe`.
    ("postMessage", 3),
    ("reload", 2),
    ("navigate", 2),
    ("traverseHistory", 2),
    ("stopLoading", 1),
];

/// The commands that app.json must allow.
pub(super) const GRANTS: &[(&str, &str)] = &[
    ("copyText", "clipboard.write"),
    ("saveFile", "fs.write doc:/"),
];

/// Each rule that no list above holds. A program built before the rule then has
/// another digest.
pub(super) const STANDARD: &[&str] = &[
    "kept mutations in local data",
    "translated",
    "menu bar",
    "shortcuts",
    "overlay",
    "text-fit",
    "hints",
    "textarea",
    "writeText with the built-in clipboard writer",
    "shapes that follow state",
    "pointer targets",
    "groups and second lines in a select",
    "key targets",
    "focus targets",
    "the focus of a field",
    "a paste into a field",
    "event streams",
    "packed fonts",
    "the marks of a slider",
    "pictures downloaded by TypeScript",
    "dialog backdrops with blur",
    "fitted frames",
    "links to the browser",
    "several windows of an app",
    "links with a window of their own",
    "search tabs",
    "a client header to loopback",
    "a page that asks with POST",
    "pictures that a source answers",
    "what a transformed box holds",
    "inputmode on a surface",
    "scrollMetrics",
    "setMode",
    "hover records",
    "transitions",
    "keyframes",
    "headers on a page GET",
    "the turn of the display",
    "a folder in a file input",
    "menus of buttons in the page",
    "popover panels and submenus",
    "appearance none on a radiogroup",
    "appearance none on a list",
    "a color input and a select in showPicker, and showPicker from a key",
    "drags with pan",
    "toggle on a popover",
    "web pages that ask the app before each step",
    "web pages whose step waits for the app",
    "the size of a hint",
    "toggle on a dialog with popover",
    "a rectangle in the source of a popover",
    "files, text and links from another application",
    "a switch in a grouped row",
];
