//! Every generated event has a web disposition. Only reached attachment mechanisms ship.
use crate::control::Inert;
use crate::control_emission::{
    choose, disabled_guard, optional, pick, select, select_template, RowHooks,
};
use exact_plan::{BindingsRow, EventKind, HandlersRow, NodesId, NodesRow, Plan};
#[path = "events/selection.rs"]
pub(crate) mod selection;
pub(crate) use selection::{selects_formats, selects_source, selects_tables};
pub(crate) use wanted::*;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Carried {
    /// Fixed arguments need no specialization for controls, windows or data flow.
    Fixed(&'static [&'static str]),
    Focus,
    None,
    Text,
    Composition,
    Control,
    Selection,
    Checked,
    Files,
    /// The values of a `select multiple`, read before the state sets the selection again.
    Choices,
    Number,
    Key,
    Scroll,
    Location,
    ImageError,
    /// A drop, and whether its target takes only files, only text or both.
    Drag(DropTokens),
    /// The `ClipboardEvent` of a paste, with its HTML only where the app reads it.
    Paste(bool),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Attachment {
    Listener,
    /// A listener of what an image, a frame, a video or a sound reports. It can report before the page's script runs.
    Media,
    Capture,
    DownCapture,
    EveryDownCapture,
    Hover,
    Pointer,
    /// A pointer event of every pointer, for an action that reads `isPrimary`.
    EveryPointer,
    Frame,
    Resize,
    Truncation,
    Edge,
    Intersection,
    Navigation,
    Form,
    HeightDrag,
    LayoutPan,
    Gesture,
    Reorder,
    Window,
    /// `copy`, `cut` and `paste` of the focused element, which the document hears.
    Clipboard,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Lowered {
    pub dom: &'static str,
    pub inline: bool,
    pub carried: Carried,
    pub attachment: Attachment,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Disposition {
    Lowered(Lowered),
    /// Native drag boundaries have no browser event. Drop these bindings before selecting script.
    Inert,
    Refused(&'static str),
}

/// As in a browser, a copy or a cut has no data until the action writes the clipboard.
const COPY_ARGS: &[&str] = &["['',[]]"];
const COPY_HTML_ARGS: &[&str] = &["['',[],null]"];
const IMAGE_LOAD_ARGS: &[&str] = &["[e.target.naturalWidth,e.target.naturalHeight]"];
const POINTER_ARGS: &[&str] = &["pointerPayload(e)"];
const TEXT_POINTER_ARGS: &[&str] = &["pointerPayload(e,true)"];
const INTERSECTION_ARGS: &[&str] = &["[e.isIntersecting,e.intersectionRatio]"];
macro_rules! picked {
    () => {
        "e.picked.map(f=>[f.path,f.name,f.type,f.size,f.width??null,f.height??null,f.duration??null])"
    };
}
macro_rules! dragged {
    ($items:literal) => {
        concat!(
            "[e.offsetX,e.offsetY,",
            picked!(),
            ",e.shiftKey,e.ctrlKey,e.altKey,e.metaKey,e.clientX,e.clientY,e.types,",
            $items,
            ",e.dropEffect]"
        )
    };
}
const DRAG_ARGS: &[&str] = &[dragged!("[]")];
const DROP_TEXT_ARGS: &[&str] = &[dragged!("e.items")];
const TRANSFORM_RELEASE_ARGS: &[&str] = &[
    "e.detail[0]",
    "e.detail[1]",
    "e.detail[2]",
    "e.detail[3]",
    "e.detail[4]",
    "e.detail[5]",
];
const TRANSFORM_GEOMETRY_ARGS: &[&str] =
    &["e.detail[0]", "e.detail[1]", "e.detail[2]", "e.detail[3]"];
const PINCH_ARGS: &[&str] = &["e.detail[0]", "e.detail[1]", "e.detail[2]"];
const PAN_RELEASE_ARGS: &[&str] = &["e.detail[0]", "e.detail[1]", "e.detail.slice(2,5)"];
const MEDIA_TIME_ARGS: &[&str] = &["Number.isFinite(e.target?.currentTime)?e.target.currentTime:0"];
const MEDIA_DURATION_ARGS: &[&str] = &["Number.isFinite(e.target?.duration)?e.target.duration:0"];
const MEDIA_RATE_ARGS: &[&str] = &["(e._media??e.target).playbackRate"];
const MEDIA_ERROR_ARGS: &[&str] = &["e.message??e.mediaError??mediaErrorCode(e.target)"];
// Dispatch on the handler so the browser inverts the entire transform chain,
// even when a descendant received the click.
macro_rules! press_point {
    ($target:literal) => {
        concat!(
            "((t,m)=>(t.dispatchEvent(m),[m.offsetX,m.offsetY]))(",
            $target,
            ",new MouseEvent('exactoffset',{clientX:e.clientX,clientY:e.clientY}))"
        )
    };
}
#[path = "events/wanted.rs"]
mod wanted;

const MOUSE_ARGS: &[&str] =
    &["[!!e.shiftKey,!!e.ctrlKey,!!e.altKey,!!e.metaKey,e.clientX??0,e.clientY??0,e.detail??0]"];
pub(crate) const WITHIN: &str = "FocusEvent.within";
/// What saves a canvas picture on the web, where an app writes no file by path.
pub(crate) const CANVAS_FILE: &str =
    "Call `toBlob` on the canvas in the app's own browser module, and save the blob it gives";
const FOCUS_IDS: &str = "[e.target.id??'',e.relatedTarget?.id||null]";

#[rustfmt::skip]
#[deny(unreachable_patterns)]
pub(crate) const fn disposition(kind: EventKind) -> Disposition {
    use EventKind as E;
    match kind {
        E::Press => Disposition::Lowered(Lowered { dom: "click", inline: true, carried: Carried::Fixed(MOUSE_ARGS), attachment: Attachment::Listener }),
        E::Change => Disposition::Lowered(Lowered { dom: "change", inline: false, carried: Carried::Control, attachment: Attachment::Listener }),
        E::Hover => Disposition::Lowered(Lowered { dom: "pointerenter", inline: false, carried: Carried::Fixed(&["e.type==='pointerenter'", "hoverBox(e)"]), attachment: Attachment::Hover }),
        E::Focus => Disposition::Lowered(Lowered { dom: "focus", inline: false, carried: Carried::Focus, attachment: Attachment::Listener }),
        E::Blur => Disposition::Lowered(Lowered { dom: "blur", inline: false, carried: Carried::Focus, attachment: Attachment::Listener }),
        E::Key => Disposition::Lowered(Lowered { dom: "keydown", inline: false, carried: Carried::Key, attachment: Attachment::Listener }),
        E::Submit => Disposition::Lowered(Lowered { dom: "submit", inline: false, carried: Carried::None, attachment: Attachment::Form }),
        E::Load => Disposition::Lowered(Lowered { dom: "load", inline: false, carried: Carried::None, attachment: Attachment::Media }),
        E::Message => Disposition::Lowered(Lowered { dom: "message", inline: false, carried: Carried::Fixed(&["e.data==null?'':String(e.data)"]), attachment: Attachment::Listener }),
        E::Contextmenu => Disposition::Lowered(Lowered { dom: "contextmenu", inline: false, carried: Carried::Fixed(POINTER_ARGS), attachment: Attachment::Listener }),
        E::Dblclick => Disposition::Lowered(Lowered { dom: "dblclick", inline: false, carried: Carried::Fixed(&["e.detail"]), attachment: Attachment::Gesture }),
        E::Swiperight => Disposition::Lowered(Lowered { dom: "swiperight", inline: false, carried: Carried::None, attachment: Attachment::Gesture }),
        E::Scroll => Disposition::Lowered(Lowered { dom: "scroll", inline: false, carried: Carried::Scroll, attachment: Attachment::Frame }),
        E::Navigate => Disposition::Lowered(Lowered { dom: "navigate", inline: false, carried: Carried::Location, attachment: Attachment::Navigation }),
        E::Heightrelease => Disposition::Lowered(Lowered { dom: "heightrelease", inline: false, carried: Carried::Fixed(&["e.height", "e.velocity"]), attachment: Attachment::HeightDrag }),
        E::Transformgeometry => Disposition::Lowered(Lowered { dom: "transformgeometry", inline: false, carried: Carried::Fixed(TRANSFORM_GEOMETRY_ARGS), attachment: Attachment::Gesture }),
        E::Transformrelease => Disposition::Lowered(Lowered { dom: "transformrelease", inline: false, carried: Carried::Fixed(TRANSFORM_RELEASE_ARGS), attachment: Attachment::Gesture }),
        E::Reorderdrop => Disposition::Lowered(Lowered { dom: "reorderdrop", inline: false, carried: Carried::Fixed(&["e.item", "e.before", "[e.from,e.to,'move']"]), attachment: Attachment::Reorder }),
        E::Reachstart => Disposition::Lowered(Lowered { dom: "reachstart", inline: false, carried: Carried::None, attachment: Attachment::Edge }),
        E::Delete => Disposition::Refused("delete needs its own web delivery mechanism"),
        E::Reachend => Disposition::Lowered(Lowered { dom: "reachend", inline: false, carried: Carried::None, attachment: Attachment::Edge }),
        E::Loadedmetadata => Disposition::Lowered(Lowered { dom: "loadedmetadata", inline: false, carried: Carried::None, attachment: Attachment::Media }),
        E::Durationchange => Disposition::Lowered(Lowered { dom: "durationchange", inline: false, carried: Carried::Fixed(MEDIA_DURATION_ARGS), attachment: Attachment::Media }),
        E::Timeupdate => Disposition::Lowered(Lowered { dom: "timeupdate", inline: false, carried: Carried::Fixed(MEDIA_TIME_ARGS), attachment: Attachment::Media }),
        E::Play => Disposition::Lowered(Lowered { dom: "play", inline: false, carried: Carried::None, attachment: Attachment::Media }),
        E::Playing => Disposition::Lowered(Lowered { dom: "playing", inline: false, carried: Carried::Fixed(MEDIA_TIME_ARGS), attachment: Attachment::Media }),
        E::Pause => Disposition::Lowered(Lowered { dom: "pause", inline: false, carried: Carried::None, attachment: Attachment::Media }),
        E::Ended => Disposition::Lowered(Lowered { dom: "ended", inline: false, carried: Carried::None, attachment: Attachment::Media }),
        E::Waiting => Disposition::Lowered(Lowered { dom: "waiting", inline: false, carried: Carried::None, attachment: Attachment::Media }),
        E::Seeking => Disposition::Lowered(Lowered { dom: "seeking", inline: false, carried: Carried::None, attachment: Attachment::Media }),
        E::Seeked => Disposition::Lowered(Lowered { dom: "seeked", inline: false, carried: Carried::None, attachment: Attachment::Media }),
        E::Ratechange => Disposition::Lowered(Lowered { dom: "ratechange", inline: false, carried: Carried::Fixed(MEDIA_RATE_ARGS), attachment: Attachment::Media }),
        E::Volumechange => Disposition::Lowered(Lowered { dom: "volumechange", inline: false, carried: Carried::None, attachment: Attachment::Media }),
        E::Error => Disposition::Lowered(Lowered { dom: "error", inline: false, carried: Carried::Fixed(MEDIA_ERROR_ARGS), attachment: Attachment::Media }),
        E::Canplay => Disposition::Lowered(Lowered { dom: "canplay", inline: false, carried: Carried::None, attachment: Attachment::Media }),
        E::Pinch => Disposition::Lowered(Lowered { dom: "pinch", inline: false, carried: Carried::Fixed(PINCH_ARGS), attachment: Attachment::Gesture }),
        E::Pinchrelease => Disposition::Lowered(Lowered { dom: "pinchrelease", inline: false, carried: Carried::Fixed(PINCH_ARGS), attachment: Attachment::Gesture }),
        E::Pancancel => Disposition::Lowered(Lowered { dom: "pancancel", inline: false, carried: Carried::None, attachment: Attachment::LayoutPan }),
        E::Pan => Disposition::Lowered(Lowered { dom: "pan", inline: false, carried: Carried::Fixed(&["e.detail[0]", "e.detail[1]"]), attachment: Attachment::LayoutPan }),
        E::Select => Disposition::Lowered(Lowered { dom: "select", inline: false, carried: Carried::Selection, attachment: Attachment::Listener }),
        E::Refresh => Disposition::Lowered(Lowered { dom: "refresh", inline: false, carried: Carried::None, attachment: Attachment::Listener }),
        E::Input => Disposition::Lowered(Lowered { dom: "input", inline: true, carried: Carried::Text, attachment: Attachment::Listener }),
        E::Cancel => Disposition::Lowered(Lowered { dom: "cancel", inline: false, carried: Carried::None, attachment: Attachment::Listener }),
        E::Panrelease => Disposition::Lowered(Lowered { dom: "panrelease", inline: false, carried: Carried::Fixed(PAN_RELEASE_ARGS), attachment: Attachment::LayoutPan }),
        E::Pointerdowncapture => Disposition::Lowered(Lowered { dom: "pointerdown", inline: false, carried: Carried::Fixed(POINTER_ARGS), attachment: Attachment::DownCapture }),
        E::Pointerdown => Disposition::Lowered(Lowered { dom: "pointerdown", inline: false, carried: Carried::Fixed(POINTER_ARGS), attachment: Attachment::Pointer }),
        E::Pointerup => Disposition::Lowered(Lowered { dom: "pointerup", inline: false, carried: Carried::Fixed(POINTER_ARGS), attachment: Attachment::Pointer }),
        E::Pointercancel => Disposition::Lowered(Lowered { dom: "pointercancel", inline: false, carried: Carried::Fixed(POINTER_ARGS), attachment: Attachment::Pointer }),
        E::Pointermove => Disposition::Lowered(Lowered { dom: "pointermove", inline: false, carried: Carried::Fixed(POINTER_ARGS), attachment: Attachment::Pointer }),
        E::Copy => Disposition::Lowered(Lowered { dom: "copy", inline: false, carried: Carried::Fixed(COPY_ARGS), attachment: Attachment::Clipboard }),
        E::Cut => Disposition::Lowered(Lowered { dom: "cut", inline: false, carried: Carried::Fixed(COPY_ARGS), attachment: Attachment::Clipboard }),
        E::Paste => Disposition::Lowered(Lowered { dom: "paste", inline: false, carried: Carried::Paste(false), attachment: Attachment::Listener }),
        E::Selectionchange => Disposition::Lowered(Lowered { dom: "selectionchange", inline: false, carried: Carried::Selection, attachment: Attachment::Listener }),
        E::Beforeunload => Disposition::Lowered(Lowered { dom: "beforeunload", inline: false, carried: Carried::None, attachment: Attachment::Window }),
        E::Wheel => Disposition::Lowered(Lowered { dom: "wheel", inline: false, carried: Carried::Fixed(&["wheelPayload(e)"]), attachment: Attachment::Listener }),
        E::Drop => Disposition::Lowered(Lowered { dom: "drop", inline: false, carried: Carried::Drag(DropTokens::FILES), attachment: Attachment::Listener }),
        E::Resize => Disposition::Lowered(Lowered { dom: "resize", inline: false, carried: Carried::Fixed(&["e.width", "e.height"]), attachment: Attachment::Resize }),
        E::Seekbackward => Disposition::Refused("seekbackward needs its own web delivery mechanism"),
        E::Seekforward => Disposition::Refused("seekforward needs its own web delivery mechanism"),
        E::Seekto => Disposition::Refused("seekto needs its own web delivery mechanism"),
        E::Previoustrack => Disposition::Refused("previoustrack needs its own web delivery mechanism"),
        E::Nexttrack => Disposition::Refused("nexttrack needs its own web delivery mechanism"),
        E::Stop => Disposition::Refused("stop needs its own web delivery mechanism"),
        E::Truncationchange => Disposition::Lowered(Lowered { dom: "truncationchange", inline: false, carried: Carried::Fixed(&["e.truncated"]), attachment: Attachment::Truncation }),
        E::Fullscreenchange => Disposition::Lowered(Lowered { dom: "fullscreenchange", inline: false, carried: Carried::Fixed(&["e.target.getRootNode().fullscreenElement===e.target"]), attachment: Attachment::Listener }),
        E::Keyup => Disposition::Lowered(Lowered { dom: "keyup", inline: false, carried: Carried::Key, attachment: Attachment::Listener }),
        E::Keycapture => Disposition::Lowered(Lowered { dom: "keydown", inline: false, carried: Carried::Key, attachment: Attachment::Capture }),
        E::Intersect => Disposition::Lowered(Lowered { dom: "intersect", inline: false, carried: Carried::Fixed(INTERSECTION_ARGS), attachment: Attachment::Intersection }),
        E::Focusin => Disposition::Lowered(Lowered { dom: "focusin", inline: false, carried: Carried::Focus, attachment: Attachment::Listener }),
        E::Focusout => Disposition::Lowered(Lowered { dom: "focusout", inline: false, carried: Carried::Focus, attachment: Attachment::Listener }),
        E::Close => Disposition::Lowered(Lowered { dom: "close", inline: false, carried: Carried::None, attachment: Attachment::Listener }),
        E::Toggle => Disposition::Lowered(Lowered { dom: "toggle", inline: false, carried: Carried::Fixed(&["[e.oldState,e.newState]"]), attachment: Attachment::Listener }),
        E::Keyboardgeometrychange => Disposition::Refused("keyboardgeometrychange requires a host keyboard geometry source"),
        E::Scrollend => Disposition::Lowered(Lowered { dom: "scrollend", inline: false, carried: Carried::None, attachment: Attachment::Listener }),
        E::Scrollsnapchange => Disposition::Lowered(Lowered { dom: "scrollsnapchange", inline: false, carried: Carried::Fixed(&["e.snapped"]), attachment: Attachment::Listener }),
        E::Beforeinput => Disposition::Lowered(Lowered { dom: "beforeinput", inline: false, carried: Carried::Selection, attachment: Attachment::Listener }),
        E::Midimessage => Disposition::Refused("midimessage needs its own web delivery mechanism"),
        E::Dragstart | E::Dragend => Disposition::Refused("dragstart and dragend need a web transfer source"),
        E::Dragenter => Disposition::Lowered(Lowered { dom: "dragenter", inline: false, carried: Carried::Fixed(DRAG_ARGS), attachment: Attachment::Listener }),
        E::Dragover => Disposition::Refused("the web does not send dragover. Use dragenter and dragleave to show where a file can be dropped"),
        E::Dragleave => Disposition::Lowered(Lowered { dom: "dragleave", inline: false, carried: Carried::Fixed(DRAG_ARGS), attachment: Attachment::Listener }),
        E::Currententrychange => Disposition::Refused("currententrychange needs its own web delivery mechanism"),
        E::Navigatesuccess => Disposition::Refused("navigatesuccess needs its own web delivery mechanism"),
        E::Navigateerror => Disposition::Refused("navigateerror needs its own web delivery mechanism"),
        E::Atompress => Disposition::Lowered(Lowered { dom: "atompress", inline: false, carried: Carried::Fixed(&["e.detail"]), attachment: Attachment::Listener }),
        E::Newwindow => Disposition::Refused("newwindow needs its own web delivery mechanism"),
        E::Download => Disposition::Refused("download needs its own web delivery mechanism"),
        E::Capture => Disposition::Refused("the web sends no capture event. Call `toBlob` on the canvas in the app's own browser module, and save the blob it gives"),
        E::Userpromptopened => Disposition::Refused("userpromptopened needs its own web delivery mechanism"),
        E::Enterpictureinpicture => Disposition::Lowered(Lowered { dom: "enterpictureinpicture", inline: false, carried: Carried::None, attachment: Attachment::Listener }),
        E::Leavepictureinpicture => Disposition::Lowered(Lowered { dom: "leavepictureinpicture", inline: false, carried: Carried::None, attachment: Attachment::Listener }),
        E::Pictureinpictureerror => Disposition::Lowered(Lowered { dom: "pictureinpictureerror", inline: false, carried: Carried::Fixed(&["e.detail"]), attachment: Attachment::Listener }),
        E::Historyswipe => Disposition::Refused("historyswipe needs its own web delivery mechanism"),
        E::Swipeleft => Disposition::Lowered(Lowered { dom: "swipeleft", inline: false, carried: Carried::None, attachment: Attachment::Gesture }),
        E::Compositionstart => Disposition::Lowered(Lowered { dom: "compositionstart", inline: false, carried: Carried::Composition, attachment: Attachment::Listener }),
        E::Compositionend => Disposition::Lowered(Lowered { dom: "compositionend", inline: false, carried: Carried::Composition, attachment: Attachment::Listener }),
        E::ExactDetentChange => Disposition::Refused("Remove -exact-detent-change and use responsive layout or display the requested stop."),
        E::Accessibilityfocuschange => Disposition::Refused("The web does not expose screen reader focus to a page. Remove `accessibilityfocuschange` and keep the controls on screen."),
        E::Scrolldragstart | E::Scrolldragend => Disposition::Inert,
        E::Detentrelease => Disposition::Lowered(Lowered { dom: "detentrelease", inline: false, carried: Carried::Fixed(&["e.target", "e.velocity"]), attachment: Attachment::Gesture }),
        E::Longpress => Disposition::Lowered(Lowered { dom: "longpress", inline: false, carried: Carried::None, attachment: Attachment::Gesture }),
    }
}
pub(crate) fn omit_inert(plan: &mut Plan) {
    fn inert(plan: &Plan, h: &HandlersRow) -> bool {
        if h.event != EventKind::Scroll {
            return matches!(disposition(h.event), Disposition::Inert);
        }
        // Platform selection can leave only Return. Evaluating a bound argument
        // can still fail, and an action prop runs the caller's action.
        let body = plan.action(h.action).body;
        h.args.len == 0
            && body.len == 1
            && plan.code_at(body) == [exact_plan::Opcode::Return as u8]
            && plan.component_action_prop(h.action).is_none()
    }
    if !plan.handlers.iter().any(|h| inert(plan, h)) {
        return;
    }
    // Map both ends of each node's handler range into the compacted table.
    let mut offsets = Vec::with_capacity(plan.handlers.len() + 1);
    let mut kept = 0;
    let mut handlers = std::mem::take(&mut plan.handlers);
    handlers.retain(|h| {
        offsets.push(kept);
        let keep = !inert(plan, h);
        kept += u32::from(keep);
        keep
    });
    plan.handlers = handlers;
    offsets.push(kept);
    for node in plan.nodes.to_mut() {
        let range = &mut node.handlers;
        let start = offsets[range.start as usize];
        range.len = offsets[(range.start + range.len) as usize] - start;
        range.start = start;
    }
}

pub(crate) fn admit(kind: EventKind) -> Result<Lowered, String> {
    admit_for(kind, false)
}
pub(crate) fn admit_for(kind: EventKind, window: bool) -> Result<Lowered, String> {
    if kind == EventKind::Reachstart && !window {
        return Err("reachstart needs an admitted windowed list with keyed rows".into());
    }
    match disposition(kind) {
        Disposition::Lowered(row) => Ok(row),
        Disposition::Inert => Err(format!("{kind:?} has no browser listener")),
        Disposition::Refused(reason) => Err(reason.into()),
    }
}
pub(crate) fn on_control(mut row: Lowered, kind: &str) -> Lowered {
    if matches!(row.carried, Carried::Text | Carried::Control) {
        row.carried = match kind {
            "checkbox" => Carried::Checked,
            "file" => Carried::Files,
            "select multiple" => Carried::Choices,
            "range" => Carried::Number,
            _ => Carried::Text,
        };
    }
    row
}
pub(crate) fn on_text(plan: &Plan, mut row: Lowered) -> Lowered {
    if row.carried == Carried::Fixed(POINTER_ARGS) && plan.names_character() {
        row.carried = Carried::Fixed(TEXT_POINTER_ARGS);
    }
    row
}
/// Whether a file over the element can be over an element with `drop`.
fn meets_drop(plan: &Plan, id: NodesId) -> bool {
    let mut index = exact_core_plan::ComponentCache::default();
    let mounts = exact_core_plan::Mounts::new(plan, &mut index);
    let around = mounts.ancestors(&plan.node(id));
    plan.nodes.iter().enumerate().any(|(site, node)| {
        let target = NodesId(site as u32);
        node.handlers
            .iter()
            .any(|h| plan.handler(h).event == EventKind::Drop)
            && (target == id || around.contains(&target) || mounts.ancestors(&node).contains(&id))
    })
}

fn is_field(node: &NodesRow) -> bool {
    node.node_type == exact_kernel_style::NodeType::TextInput as u8
}

/// Whether the focus can be on the element, or inside it outside a field, which keeps the
/// clipboard for itself.
fn takes_focus(plan: &Plan, id: NodesId) -> bool {
    use exact_kernel_style::NodeType::{Control, Pressable};
    let stops = |node: &NodesRow| {
        !is_field(node)
            && ([Control as u8, Pressable as u8].contains(&node.node_type)
                || exact_core_plan::binds_focus_or_link(plan, node))
    };
    if is_field(&plan.node(id)) {
        return false;
    }
    let mut index = exact_core_plan::ComponentCache::default();
    let mounts = exact_core_plan::Mounts::new(plan, &mut index);
    stops(&plan.node(id))
        || (plan.nodes.iter()).any(|node| stops(&node) && mounts.ancestors(&node).contains(&id))
}

/// Whether the document hears `paste` for an element that is no field.
pub(crate) fn pastes_outside(plan: &Plan) -> bool {
    (plan.handlers.iter()).any(|h| h.event == EventKind::Paste)
        && (plan.nodes.iter())
            .any(|node| !is_field(&node) && handles(plan, &node, EventKind::Paste))
}

/// An event that only some elements can hear, or whose record depends on the plan.
pub(crate) fn on_node(
    plan: &Plan,
    id: NodesId,
    kind: EventKind,
    mut row: Lowered,
) -> Result<Lowered, String> {
    let node = plan.node(id);
    if kind == EventKind::Hover
        && node
            .handlers
            .iter()
            .any(|id| plan.hover_pointer(plan.handler(id)))
    {
        row.carried = if node.node_type == exact_kernel_style::NodeType::Text as u8
            && plan.names_character()
        {
            Carried::Fixed(&["e.type==='pointerenter'", "pointerPayload(e,true)"])
        } else {
            Carried::Fixed(&["e.type==='pointerenter'", "pointerPayload(e)"])
        };
    }
    if matches!(kind, EventKind::Copy | EventKind::Cut | EventKind::Paste)
        && exact_core_plan::paste_items_required(plan)
    {
        return Err("The web cannot read session-private `ClipboardEvent.items`. Read the public text with `e.text`.".into());
    }
    let html = || exact_core_plan::paste_html_required(plan);
    if kind == EventKind::Paste {
        row.carried = Carried::Paste(html());
        if !exact_core_plan::hears_paste(plan, &node) {
            if !takes_focus(plan, id) {
                return Err("paste needs a `textarea`, a one-line text `input` or an element that takes the focus. Add `tabindex=0` to a grid or a canvas. Password, search and `multiple` inputs keep the browser's paste".into());
            }
            row.attachment = Attachment::Clipboard;
        }
    }
    if matches!(
        row.attachment,
        Attachment::Pointer | Attachment::DownCapture
    ) && (node.handlers.iter())
        .map(|id| plan.handler(id))
        .any(|h| h.event == kind && plan.reads_primary(h))
    {
        row.attachment = if kind == EventKind::Pointerdowncapture {
            Attachment::EveryDownCapture
        } else {
            Attachment::EveryPointer
        };
    }
    if kind == EventKind::Copy {
        if !is_field(&node) && !takes_focus(plan, id) {
            return Err(
                "copy needs a text field or an element that takes the focus. Add `tabindex=0`"
                    .into(),
            );
        }
    }
    if kind == EventKind::Cut && !takes_focus(plan, id) {
        return Err("cut needs an element that takes the focus. Add `tabindex=0` to a grid or a canvas. A field keeps the browser's cut: read its `input`, or its `beforeinput` to cancel the cut".into());
    }
    if matches!(kind, EventKind::Copy | EventKind::Cut) && html() {
        row.carried = Carried::Fixed(COPY_HTML_ARGS);
    }
    if kind == EventKind::Error && exact_core_plan::takes_folder(plan, &node) {
        row.attachment = Attachment::Listener;
        row.carried = Carried::Fixed(&["e.message"]);
    } else if kind == EventKind::Error
        && (exact_core_plan::file_input(plan, &node) || handles(plan, &node, EventKind::Drop))
    {
        return Err("the web copies no files for a file input or drop, so it reports no `error` for either. Remove `error` here and report a failed read where the app's web module reads the files".into());
    }
    if kind == EventKind::Load && node.node_type == exact_kernel_style::NodeType::Image as u8 {
        row.carried = Carried::Fixed(IMAGE_LOAD_ARGS);
    }
    if kind == EventKind::Drop {
        row.carried = Carried::Drag(DropTokens::on(plan, &node));
        if let Some(why) = drops::refused(plan, &node) {
            return Err(why);
        }
    }
    if drags(&[kind]) && !meets_drop(plan, id) {
        return Err(format!(
            "{} needs a `drop` action on this element, around it or inside it",
            row.dom
        ));
    }
    Ok(row)
}
pub(crate) fn extended(kind: EventKind) -> bool {
    matches!(
        disposition(kind),
        Disposition::Lowered(Lowered { inline: false, .. })
    )
}
pub(crate) fn replace_once(
    source: &str,
    anchor: &str,
    replacement: &str,
) -> Result<String, String> {
    let hook = unique_hook(source, anchor)?;
    Ok([&source[..hook.start], replacement, &source[hook.end..]].concat())
}

pub(crate) fn unique_hook(source: &str, anchor: &str) -> Result<std::ops::Range<usize>, String> {
    let mut matches = source.match_indices(anchor);
    let (Some((at, _)), None) = (matches.next(), matches.next()) else {
        return Err(format!(
            "event attachment needs exactly one {anchor:?} hook; restore the DOM attachment seam"
        ));
    };
    Ok(at..at + anchor.len())
}

/// For scripts whose full-line comments are for the publisher alone.
pub(crate) fn compact_script(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    out.extend(
        source
            .lines()
            .map(str::trim)
            .filter(|line| !line.starts_with("//")),
    );
    out
}

pub(crate) trait Template {
    fn push_if(&mut self, enabled: bool, fragment: &str);
    fn push_script(&mut self, script: &str);
    fn patch(&mut self, anchor: &str, replacement: &str) -> Result<(), String>;
    fn patch_all(&mut self, rows: &[(&str, &str)]) -> Result<(), String>;
    fn before(&mut self, anchor: &str, code: &str) -> Result<(), String>;
    fn after(&mut self, anchor: &str, code: &str) -> Result<(), String>;
}

impl Template for String {
    fn push_script(&mut self, script: &str) {
        self.extend(script.lines().map(str::trim));
    }

    fn push_if(&mut self, enabled: bool, fragment: &str) {
        self.push_str(pick(enabled, fragment));
    }

    fn before(&mut self, anchor: &str, code: &str) -> Result<(), String> {
        self.insert_str(unique_hook(self, anchor)?.start, code);
        Ok(())
    }

    fn after(&mut self, anchor: &str, code: &str) -> Result<(), String> {
        self.insert_str(unique_hook(self, anchor)?.end, code);
        Ok(())
    }

    fn patch(&mut self, anchor: &str, replacement: &str) -> Result<(), String> {
        self.replace_range(unique_hook(self, anchor)?, replacement);
        Ok(())
    }

    fn patch_all(&mut self, rows: &[(&str, &str)]) -> Result<(), String> {
        for &(anchor, replacement) in rows {
            self.patch(anchor, replacement)?;
        }
        Ok(())
    }
}

/// Return the declarations for the turn and those needed during DOM dispatch.
pub(crate) fn parameters(
    plan: &Plan,
    h: &HandlersRow,
    row: Lowered,
    window: bool,
    within: Option<&str>,
) -> Result<(String, String), String> {
    let authored = h.args.len as usize;
    let count = (plan.action(h.action).params.len as usize)
        .checked_sub(authored)
        .ok_or("event arguments exceed action parameters")?;
    // The browser clears currentTarget after dispatch. A patch can defer the turn.
    if let Some(test) = within.filter(|_| row.carried == Carried::Focus && count == 1) {
        let value = "e.relatedTarget!=null&&e.currentTarget.contains(e.relatedTarget)";
        let capture = if test == "true" {
            format!("const p{authored}=[e.target.id??'',e.relatedTarget?.id||null,{value}];")
        } else {
            format!("const p{authored}={FOCUS_IDS};if({test})p{authored}[2]={value};")
        };
        return Ok((String::new(), capture));
    }
    let last = plan.action(h.action).params.iter().last();
    if count == 1 && last.is_some_and(|p| plan.is_text_range(plan.param(p).ty)) {
        let value = crate::text_ranges::PAYLOAD;
        return Ok((format!("const p{authored}={value};"), String::new()));
    }
    let offsets = count > 0 && plan.reads_mouse_offsets(h);
    let record = match h.event {
        EventKind::Press => "MouseEvent",
        kind if keyboard(kind) => "KeyboardEvent",
        _ => "",
    };
    let extra = optional_fields(plan, record);
    let prefix = arguments(row, count, window, offsets)?
        .iter()
        .enumerate()
        .map(
            |(i, v)| match v.strip_suffix(']').filter(|_| !extra.is_empty()) {
                // Without a reader of the local point, its two places are empty.
                Some(fields) => {
                    let point = pick(record == "MouseEvent" && !offsets, ",0,0");
                    format!("const p{}={fields}{point}{extra}];", authored + i)
                }
                None => format!("const p{}={v};", authored + i),
            },
        )
        .collect::<String>();
    let prefix = if prefix.contains("t._eventComposing") && plan.reads_selection_affinity(h) {
        prefix.replace("t._eventComposing)]", "t._eventComposing),'automatic']")
    } else {
        prefix
    };
    let prefix = if exact_core_plan::relative_paths(plan) {
        prefix.replace("f.duration??null", "f.duration??null,f.relativePath??''")
    } else {
        prefix
    };
    Ok((prefix, String::new()))
}

/// The runner appends carried values after authored arguments. Scroll always
/// carries two offsets, followed by its record only when the action declares it.
pub(crate) fn arguments(
    row: Lowered,
    count: usize,
    window: bool,
    offsets: bool,
) -> Result<Vec<&'static str>, String> {
    const INPUT_DETAIL: &str = "e.selection??((v,t)=>[e.target.value??t.value,!!(e.target.checked??t.checked),t.selectionStart??0,t.selectionEnd??0,t.selectionDirection??'none',v.inputType??'',v.data??null,!!v.cancelable,!!(v.isComposing||t.composing||t._eventComposing)])(e.raw??e,e.field??e.target)";
    let values: &[&str] = match row.carried {
        // A turn that loads another route can retry after currentTarget clears.
        Carried::Fixed(_) if offsets => &[concat!(
            "[!!e.shiftKey,!!e.ctrlKey,!!e.altKey,!!e.metaKey,e.clientX??0,e.clientY??0,e.detail??0,...(e.detail?e._point??=",
            press_point!("e.currentTarget??e.target"),
            ":[0,0])]"
        )],
        Carried::Fixed(values) => values,
        Carried::Focus => &[FOCUS_IDS],
        Carried::Composition => &[crate::control_emission::PAYLOAD, "[e.data]"],
        Carried::Selection => &[INPUT_DETAIL],
        Carried::None => &[],
        Carried::Location => &["e.location"],
        Carried::Text => &[crate::control_emission::PAYLOAD, INPUT_DETAIL],
        Carried::Files => &[picked!()],
        Carried::Choices => &["e.values", INPUT_DETAIL],
        Carried::Checked => &[crate::control_emission::CHECKED, INPUT_DETAIL],
        Carried::Number => &[crate::control_emission::NUMBER, INPUT_DETAIL],
        Carried::Control => &[crate::control_emission::CONTROL, INPUT_DETAIL],
        Carried::Key => &[
            "e.key",
            "[e.key,e.shiftKey,e.ctrlKey,e.altKey,e.metaKey,e.code,e.repeat,!!(e.isComposing||e.keyCode===229)]",
        ],
        Carried::ImageError => &["'error'"],
        Carried::Drag(tokens) if tokens.text => DROP_TEXT_ARGS,
        Carried::Drag(_) => DRAG_ARGS,
        Carried::Paste(false) => &[concat!("[e.text,", picked!(), "]")],
        Carried::Paste(true) => &[concat!("[e.text,", picked!(), ",e.html]")],
        Carried::Scroll if window && count == 3 => &[
            "e.target.scrollLeft",
            "e.target.scrollTop",
            "[e.target.scrollLeft,e.target.scrollTop,e.target.scrollWidth,e.target.scrollHeight,e.target.clientWidth,e.target.clientHeight,e.firstVisibleKey,e.firstVisibleOffset]",
        ],
        Carried::Scroll => &[
            "e.target.scrollLeft",
            "e.target.scrollTop",
            "[e.target.scrollLeft,e.target.scrollTop,e.target.scrollWidth,e.target.scrollHeight,e.target.clientWidth,e.target.clientHeight,null,0]",
        ],
    };
    if count > values.len() {
        return Err(
            "event parameters need the carried value or record supported by their kind".into(),
        );
    }
    Ok(values[..count].to_vec())
}

pub(crate) fn event_field(kind: EventKind) -> String {
    let row = admit_for(kind, true).expect("admission checked the event row");
    format!(",event:{}", event_descriptor(row))
}

/// The element can change how the event is heard.
pub(crate) fn node_event(plan: &Plan, id: NodesId, kind: EventKind) -> String {
    let row = admit_for(kind, true).expect("admission checked the event row");
    event_descriptor(on_node(plan, id, kind, row).unwrap_or(row))
}

fn event_descriptor(row: Lowered) -> String {
    // An ordinary listener needs only its DOM name. A capture of the same event
    // keeps its own entry in the element's handler table.
    let event = match row.attachment {
        Attachment::Listener => serde_json::json!([row.dom]),
        mode => serde_json::json!([row.dom, format!("{mode:?}")]),
    };
    event.to_string()
}
#[path = "drops.rs"]
pub(crate) mod drops;
#[path = "reach.rs"]
pub(crate) mod reach;
use drops::DropTokens;
/// Keeps an event from the elements around its handler. They hear a press and its end too, unless
/// the action calls `stopPropagation()`.
pub(crate) fn stop(kind: EventKind) -> &'static str {
    let passes = matches!(
        kind,
        EventKind::Pointerdowncapture
            | EventKind::Pointerdown
            | EventKind::Pointerup
            | EventKind::Pointercancel
    );
    pick(!passes, "e.stopPropagation();")
}
pub(crate) fn handles(plan: &Plan, node: &NodesRow, kind: EventKind) -> bool {
    node.handlers
        .iter()
        .any(|id| plan.handler(id).event == kind)
}
pub(crate) fn form(plan: &Plan, node: &NodesRow) -> bool {
    node.node_type == exact_kernel_style::NodeType::TextInput as u8
        && handles(plan, node, EventKind::Submit)
}
pub(crate) fn refresh_style(plan: &Plan, css: &mut String) {
    css.push_if(plan.handlers.iter().any(|h| h.event == EventKind::Refresh), "[data-exact-pull]{overscroll-behavior-y:contain}[data-exact-pull=ready],[data-exact-refreshing=true]{box-shadow:inset 0 3px currentColor}");
}
pub(crate) fn direct_form_runtime() -> String {
    runtime_for(
        &[EventKind::Submit],
        false,
        false,
        false,
        false,
        &RowHooks::plain(),
    )
}
/// Where the page stands, and what that asks of the ids in its events.
#[derive(Default)]
pub(crate) struct Mount {
    pub(crate) hosted: bool,
    pub(crate) embedded: bool,
    pub(crate) styled_markdown: bool,
    pub(crate) pointer_fields: String,
}

pub(crate) fn runtime_for_plan(
    plan: &Plan,
    multi: bool,
    input: bool,
    early: String,
    press_keys: bool,
    fieldset: bool,
    popover_toggles: bool,
    inert: Inert,
    mount: Mount,
) -> String {
    runtime_for(
        &kinds(plan),
        multi,
        input,
        false,
        false,
        &RowHooks {
            retired_events: hover(plan),
            root_capture: root_capture(plan),
            modal_keys: modal_keys(plan),
            bound_dialog: contract::binds_dialog(plan),
            press_keys,
            layout_pan: layout_pan(plan),
            inert,
            popover_toggles,
            swipe_toggles: exact_core_plan::swipes::has_swipe_toggles(plan),
            pan_start: pan_start(plan),
            pan_switch: pan_switch(plan),
            fieldset,
            source_selection: selects_source(plan),
            hosted: mount.hosted,
            embedded: mount.embedded,
            styled_markdown: mount.styled_markdown,
            formats: selects_formats(plan),
            choices: chooses_several(plan),
            field_press: presses_field(plan),
            tables: selects_tables(plan),
            ranges: crate::text_ranges::commits(plan),
            menu_pointer: plan.handlers.iter().any(|h| menu_record(plan, &h)),
            character: plan.names_character(),
            primary: plan.names_primary(),
            pointer_fields: mount.pointer_fields,
            every_pointer: plan.handlers.iter().any(|h| plan.reads_primary(h)),
            paste_outside: pastes_outside(plan),
            drag_record: drag_record(plan),
            drop_tokens: DropTokens::of(plan),
            hover_pointer: plan.handlers.iter().any(|h| plan.hover_pointer(h)),
            hover_record: hover_record(plan),
            paste_html: exact_core_plan::paste_html_required(plan),
            early_media: early,
            page_events: crate::page_scroll::events(plan, false, false),
            settle_cancelled_input: plan.router.is_none(),
            ..RowHooks::plain()
        },
    )
}
const DIALOG_CLOSE: &str = "n.addEventListener('close',e=>{if(e.target===n&&!n.open)run(e)});";
const INPUT_START: &str = "if(row.event[0]==='input'){n.onbeforeinput=()=>{n._eventEnding=false};n.addEventListener('compositionstart',()=>{n._eventEnding=false;n._eventComposing=true";
const INPUT_COMMIT: &str = "});n.addEventListener('compositionend',e=>{n._eventComposing=false;";
const INPUT_END: &str = "});n.addEventListener('input',e=>{if(e.isComposing||n._eventComposing)return;if(n._eventEnding){n._eventEnding=false;return}run(e)});return;}";
fn runtime_for(
    kinds: &[EventKind],
    multi: bool,
    input: bool,
    owned: bool,
    routed: bool,
    hooks: &RowHooks,
) -> String {
    let controls = hooks.control_dispatch;
    let retire = hooks.retired_events;
    let attachments: Vec<_> = kinds
        .iter()
        .copied()
        .filter(|k| {
            multi
                || extended(*k)
                || ((input || hooks.file_input) && *k == EventKind::Input)
                || (hooks.native_views && *k == EventKind::Press)
        })
        .filter_map(|k| admit_for(k, true).ok().map(|row| row.attachment))
        .collect();
    let has = |kind| attachments.contains(&kind);
    let hover = has(Attachment::Hover);
    let pointers = has(Attachment::Pointer);
    let window = has(Attachment::Window);
    let blur = retire && focus_loss(kinds);
    let focusout = retire && kinds.contains(&EventKind::Focusout);
    let mut removal = String::new();
    removal.push_if(kinds.contains(&EventKind::Wheel), include_str!("wheel.js"));
    let resize = kinds.contains(&EventKind::Resize);
    if resize {
        removal.push_str(&compact_script(include_str!("resize.js")));
    }
    let truncation = kinds.contains(&EventKind::Truncationchange);
    if truncation {
        removal.push_str(&compact_script(include_str!("truncation.js")));
    }
    let intersect = kinds.contains(&EventKind::Intersect);
    if intersect {
        let intersect = include_str!("intersect.js");
        let intersect = select_template(intersect, "windows", hooks.window_rows);
        removal.push_str(&compact_script(&intersect));
    }
    if pointers
        || has(Attachment::DownCapture)
        || (hover && hooks.hover_pointer)
        || (hooks.menu_pointer && kinds.contains(&EventKind::Contextmenu))
    {
        let owner = pick(pointers, "pointerOwner??");
        let payload = include_str!("pointer-payload.js").replace("/*pointer.owner*/", owner);
        let payload = payload.replace("/*optional*/", &hooks.pointer_fields);
        let payload = select_template(&payload, "hover", hover && hooks.hover_pointer);
        let payload = select_template(&payload, "character", hooks.character);
        let payload = select_template(&payload, "primary", hooks.primary);
        removal.push_str(&payload);
        removal.push_if(hooks.character, include_str!("character-range.js"));
    }
    if pointers {
        let script = select_template(include_str!("pointer.js"), "every", hooks.every_pointer);
        removal.push_str(&compact_script(&script));
    }
    let ownership = retire && (routed || owned);
    if ownership {
        removal.push_str(if routed {
            "function retireOwner(){const visit=published?.stack.at(-1)?.[0];return()=>routeTop()[0]===visit;}"
        } else {
            "const retireOwner=()=>()=>!hidden;"
        });
    }
    removal.push_if(blur, "let retiredBlur;function releaseBlur(){const blur=retiredBlur;retiredBlur=undefined;if(blur)queueMicrotask(blur);}");
    if retire {
        let focus = optional(blur, || {
            let (owner, guard) = if ownership {
                (",owns=retireOwner()", "owns()&&")
            } else {
                ("", "")
            };
            if focusout {
                // Retirement walks parents first. Replay only listeners that could not
                // receive the native event on this branch, after the turn commits.
                let save = choose(
                    hooks.focus_path,
                    "out.push(e=>{e.currentTarget=p;p._retireOut(e)})",
                    "out.push(p._retireOut.bind(p))",
                );
                let kind = pick(hooks.focus_path, "type:'focusout',");
                format!(
                    r#"if(node===document.activeElement){{
                    const out=[];
                    for(let p=node;p?._retired;p=p.parentElement)
                        if(p._retireOut){save};
                    const blur=node._retireBlur{owner};
                    if(blur||out.length)retiredBlur=()=>{{
                        {guard}blur?.call(node,{{target:node,stopPropagation(){{}}}});
                        const e={{{kind}target:node,relatedTarget:null,stopPropagation(){{this.cancelBubble=true}}}};
                        for(const run of out)if({guard}!e.cancelBubble)run(e);
                    }};
                }}"#
                )
            } else {
                format!("if(node._retireBlur&&document.activeElement===node){{const blur=node._retireBlur{owner};retiredBlur=()=>{guard}blur.call(node,{{target:node,stopPropagation(){{}}}});}}")
            }
        });
        let release = if pointers { "retirePointer(node);" } else { "" };
        let pointer = match (hover, ownership) {
            (true, true) => "retireHover(node,retireOwner);",
            (true, false) => "retireHover(node);",
            _ => "",
        };
        let unobserve = pick(resize, "retireResize(node);");
        let uncut = pick(truncation, "retireCut(node);");
        let unseen = pick(intersect, "retireIntersection(node);");
        let unlisten = if window { "node._offWindow?.();" } else { "" };
        let clear_end = pick(
            kinds.contains(&EventKind::Compositionend),
            "node._composition=null;",
        );
        let picture = pick(
            ownership && picture_lifecycle(kinds),
            "if(node.localName==='video')node._pictureOwner=retireOwner();",
        );
        // Walk siblings directly so even a leaf needs no live collection.
        // A virtual range keeps its children in slot order.
        removal.push_str(&format!(
            "function retireEvents(node){{node._retired=true;{clear_end}{picture}{focus}\
             {release}{pointer}{unobserve}{uncut}{unseen}{unlisten}\
             if(!node.nodeType)return node._slots.forEach(retireEvents);\
             for(let c=node.firstElementChild;c;c=c.nextElementSibling)retireEvents(c);}}"
        ));
    }
    if attachments.is_empty() {
        return removal;
    }
    removal.push_if(
        hooks.focus_path,
        r#"function stopFocus(e){
        for(let p=e.currentTarget.parentElement;p&&p!==r;p=p.parentElement)
            if(p['_within'+e.type])return;
        e.stopPropagation();
    }"#,
    );
    let mut out = String::from("function attachEvent(n,row){");
    out.push_if(
        hooks.focus_path,
        "if('within'in row)n['_within'+row.event[0]]=row.within;",
    );
    out.push_if(
        hooks.text_input,
        "if(n._control&&row.event[0]==='input')return;",
    );
    const HOVER: &str = "if(row.event[1]==='Hover'){attachHover(n,row);return;}";
    if hover {
        removal.push_str(include_str!("hover.js"));
        removal.push_if(hooks.hover_record, include_str!("hover-box.js"));
        out.push_if(!hooks.native_views, HOVER);
    }
    // A window scroll callback belongs to the list state the continuation replaces.
    // Its own key leaves the continuation to install its callback.
    let handoff = owned && hooks.window_scroll;
    if multi {
        out.push_str("const t=row.event,");
        out.push_if(
            handoff,
            "own=t[1]==='Frame'&&windowLists.get(n)?.scrollRecord,",
        );
        out.push_str("id=");
        out.push_if(handoff, "own?'window':");
        out.push_str(
            "t[1]?t.join(':'):t[0],seen=Object.hasOwn(n._events??={},id);n._events[id]=row.press;",
        );
    } else {
        out.push_str("n._eventRun=row.press;");
    }
    let live = if retire { "!n._retired&&" } else { "" };
    if has(Attachment::Form) {
        let form_live = if retire { "&&!n._retired" } else { "" };
        let submit = if routed && hooks.ordered {
            "const run=n._submitRun;if(run){e.preventDefault();run.call(n,e)}"
        } else {
            "e.preventDefault();n._submitRun(e)"
        };
        let owner = if owned { "regionState.submit=" } else { "" };
        out=format!("r.addEventListener('submit',{owner}e=>{{const n=e.target.matches('[data-submit]')?e.target:e.target.querySelector('[data-submit]');if(n&&r.isConnected&&r.contains(n){form_live}){{{submit}}}}});")+&out;
        out.push_str("if(row.event[1]==='Form'){n._submitRun=row.press;n.setAttribute('data-submit','');return;}");
    }
    if has(Attachment::Navigation) {
        let mark = choose(
            hooks.retain_events,
            "if(n.dataset.routeNavigate!=='')n.dataset.routeNavigate='';",
            "n.setAttribute('data-route-navigate','');",
        );
        out.push_str("if(row.event[1]==='Navigation'){n._navigateRun=row.press;");
        out.push_str(mark);
        out.push_str("return;}");
    }
    if has(Attachment::Edge) {
        let edge = reach::runtime(
            hooks.window_reach,
            hooks.contained_reach,
            retire,
            hooks.window_measured_reach,
            kinds.contains(&EventKind::Reachstart),
            hooks.window_margin.0,
            hooks.window_margin.1,
            hooks.exits,
        );
        let edge = if hooks.window_across {
            reach::across(&edge)
        } else {
            edge
        };
        let edge = if hooks.window_leftward {
            reach::leftward(&edge)
        } else {
            edge
        };
        out = edge + &out;
        out.push_str("if(row.event[1]==='Edge'){");
        out.push_if(multi, "n._eventRun=row.press;");
        out.push_str("listEdge(n,row);return;}");
    }
    let attach = match (multi, handoff) {
        (true, true) => "if(seen&&!own)return;",
        (true, false) => "if(seen)return;",
        (false, true) => "if(row.event[1]!=='Frame'||!windowLists.get(n)?.scrollRecord){if(n._eventAttached)return;n._eventAttached=true;}",
        (false, false) => "if(n._eventAttached)return;n._eventAttached=true;",
    };
    let call = choose(multi, "n._events[id]", "n._eventRun");
    let mut guard = String::new();
    // A video's event bubbles to the player even when only the video fills the screen.
    guard.push_if(
        kinds.contains(&EventKind::Fullscreenchange),
        "(e.type!=='fullscreenchange'||e.target===n)&&",
    );
    // Keep the modal boundary for this event even if a handler closes the dialog.
    if hooks.modal_keys {
        // WebKit can release a key on the button that closed the dialog.
        let selector = choose(
            kinds.contains(&EventKind::Keyup),
            "e.type==='keyup'?'dialog:is(:modal,:not([open],:popover-open))':'dialog:modal'",
            "'dialog:modal'",
        );
        guard.push_str(&format!(
            "(e.type!=='keydown'&&e.type!=='keyup'||(e._keyModal??=e.target?.closest?.({selector}))?.contains(n)!==false)&&"
        ));
    }
    // Autofill sends a keydown and a keyup that are plain events and name no key.
    guard.push_if(
        kinds.iter().any(|kind| keyboard(*kind)),
        "!(/^key/.test(e.type)&&e.key==null)&&",
    );
    // A consumed key can unmount its sheet before bubbling to the next route.
    guard.push_if(
        routed && kinds.contains(&EventKind::Key),
        "!(e.type==='keydown'&&e.defaultPrevented&&e.target?.isConnected===false)&&",
    );
    let dispatch = match (controls, hooks.text_input) {
        (Some(true), true) => format!("controlRun(n,e,{call})"),
        (Some(true), false) => format!("controlRun(n,e,e=>{call}(e))"),
        _ => format!("{call}(e)"),
    };
    out.push_if(
        kinds.contains(&EventKind::Blur) && (retire || hooks.route_blur && !multi),
        "if(row.event[0]==='blur')n._retireBlur=row.press;",
    );
    out.push_if(
        focusout,
        "if(row.event[0]==='focusout')n._retireOut=row.press;",
    );
    out.push_if(
        kinds.contains(&EventKind::Error),
        "if(row.event[0]==='error')n._mediaError=row.press;",
    );
    use EventKind::{Blur, Change, Focus, Hover, Key, Load, Message, Press, Submit};
    const MODULE_EVENTS: &[EventKind] = &[
        Press, Change, Hover, Focus, Blur, Key, Submit, Load, Message,
    ];
    out.push_if(hooks.native_views && kinds.iter().any(|kind| MODULE_EVENTS.contains(kind)), "const mv=row.press.moduleEvent?'exact:event:'+row.press.moduleEvent:{click:'press',change:'change',pointerenter:'hover',focus:'focus',blur:'blur',keydown:'key',submit:'submit',load:'load',message:'message'}[row.event[0]];if(mv)(n._modEvents??={})[mv]=row.press;");
    // Native views also need the handler in their module event table.
    out.push_if(hover && hooks.native_views, HOVER);
    if hooks.text_input && controls == Some(true) {
        out.push_str(&format!("{attach}const run=e=>{guard}{dispatch};"));
    } else {
        out.push_str(&format!(
            "{attach}const run=e=>{{if(r.isConnected&&r.contains(n)&&{live}{call}){guard}{dispatch}}};"
        ));
    }
    if retire && picture_lifecycle(kinds) {
        // A pending operation can settle after removal. Keep its failure on the
        // original player and accept only trusted browser events for entry and exit.
        let owns = pick(ownership, "&&n._pictureOwner?.()");
        out.push_str(&format!(
            r#"
            if(row.event[0]==='pictureinpictureerror')n._pictureError=e=>{{
                if(r.isConnected{owns}){call}(e);
            }};
            if(row.event[0]==='enterpictureinpicture'||row.event[0]==='leavepictureinpicture'){{
                n.addEventListener(row.event[0],e=>{{
                    if(!n._retired)run(e);
                    else if(e.isTrusted&&r.isConnected{owns}){call}(e);
                }});
                return;
            }}"#
        ));
    }
    if controls.is_some() && !hooks.text_input {
        out.push_str("if(n._control&&(row.event[0]==='input'||row.event[0]==='change'))return;");
    } else if controls.is_none() && (input || multi) && kinds.contains(&EventKind::Input) {
        let selection_edit = hooks.settle_cancelled_input && multi;
        out.push_str(INPUT_START);
        if selection_edit && hooks.unbound_multi_input {
            out.push_str(&crate::control_emission::owned(";n._eventBefore=n.value"));
        }
        out.push_str(INPUT_COMMIT);
        if selection_edit {
            out.push_str(&crate::control_emission::owned(if hooks.unbound_multi_input {
                "n._eventEnding=true;const prior=n._eventBefore;delete n._eventBefore;if(e.data!==''||n.value!==(n.model??prior))run(e)"
            } else {
                "n._eventEnding=true;if(e.data!==''||n.value!==n.model)run(e)"
            }));
        } else if hooks.settle_cancelled_input {
            out.push_str(&crate::control_emission::owned(
                "n._eventEnding=true;if(e.data!=='')run(e);else if(n.model!=null&&n.value!==n.model)n.value=n.model",
            ));
        } else {
            out.push_str("run(e);n._eventEnding=true");
        }
        out.push_str(INPUT_END);
    }
    out.push_if(hooks.route_blur && kinds.contains(&EventKind::Blur), "if(row.event[0]==='blur'){n.addEventListener('blur',e=>e.isTrusted?routeFieldEvent(e,run):run(e),row.event[1]==='Capture');return;}");
    let starts = kinds.contains(&EventKind::Compositionstart);
    if kinds.contains(&EventKind::Compositionend) {
        // Managed fields can deliver inside finish, before releasing a held write.
        // An app that hears the start always hears the end.
        let lost = choose(
            starts,
            crate::control_emission::LOST_END,
            "n._composition=null",
        );
        // `run` drops the events of a field that the app has disabled since the start.
        let deliver = if starts {
            format!(
                "(n._starts?e=>{{if(r.isConnected&&r.contains(n)&&!n._retired){call}?.(e)}}:run)"
            )
        } else {
            "run".to_owned()
        };
        out.push_str(&crate::control_emission::owned(&format!(
            "if(row.event[0]==='compositionend'){{\
             const end=e=>{{if(!n._composition)return;\
             n._composition=null;{deliver}({{target:{{value:n.value}},data:e.data,stopPropagation:()=>e.stopPropagation()}});}};\
             {early}n.addEventListener('compositionstart',()=>{{n._composition={{end}}}});\
             n.addEventListener('focusout',()=>{{if(!document.hidden){lost};}});\
             n.addEventListener('compositionend',end);return;}}",
            early = pick(starts, "if(n._began)n._composition={end};"),
        )));
    }
    if starts {
        out.push_str(&crate::control_emission::owned(&compact_script(
            include_str!("composition-start.js"),
        )));
    }
    if hooks.choices {
        removal.push_str(&compact_script(include_str!("choices.js")));
        out.push_str(
            "if(row.event[0]==='change'&&n.type==='select-multiple'){attachChoices(n,run);return;}",
        );
    }
    let selects = kinds.contains(&EventKind::Selectionchange) || kinds.contains(&EventKind::Select);
    if selects {
        if hooks.source_selection {
            let source = include_str!("source-selection.js");
            removal.push_str(&select_template(source, "hosted", hooks.hosted));
        }
        let selection = select_template(
            include_str!("selection.js"),
            "source",
            hooks.source_selection,
        );
        let selection = select_template(&selection, "range", hooks.ranges);
        let selection = select_template(&selection, "hosted", hooks.hosted);
        removal.push_str(&select_template(&selection, "formats", hooks.formats));
        out.push_str("if(row.event[0]==='selectionchange'||row.event[0]==='select'){attachSelection(n,row.event[0],run);return;}");
    }
    if selects || hooks.character {
        removal.push_str(&select_template(
            include_str!("reader-selection.js"),
            "tables",
            hooks.tables,
        ));
    }
    out.push_if(
        resize,
        "if(row.event[1]==='Resize'){observeElement(n,run);return;}",
    );
    out.push_if(
        truncation,
        "if(row.event[1]==='Truncation'){observeCut(n,run);return;}",
    );
    if kinds.contains(&EventKind::Close) {
        out.push_str("if(row.event[0]==='close'){");
        if hooks.bound_dialog {
            out.push_str(&compact_script(include_str!("dialog-close.js")));
        } else {
            out.push_str(DIALOG_CLOSE);
        }
        out.push_str("return;}");
    }
    if let Some((script, taken)) = &hooks.page_events {
        removal.push_str(script);
        out.push_str(&format!("if((row.event[0]==='scroll'||row.event[0]==='scrollend')&&({taken}))attachPage(n,row.event[0],run);"));
    }
    // A row that left the page hears that it closed, so its script takes the action itself.
    out.push_if(
        hooks.swipe_toggles,
        &format!("if(row.event[0]==='toggle'&&n.hasAttribute('data-exact-swipe')){{n._swiped=()=>{call};return;}}"),
    );
    if kinds.contains(&EventKind::Scrollend) {
        // Deliver the last coalesced scroll offset before the end event.
        out.push_str("if(row.event[0]==='scrollend'){n.addEventListener('scrollend',e=>{requestAnimationFrame(()=>run(e))");
        out.push_if(hooks.after_scroll, ";viewportAfterScroll()");
        out.push_str("});return;}");
    }
    if kinds.contains(&EventKind::Scrollsnapchange) {
        let script = select_template(include_str!("snap-change.js"), "embedded", hooks.embedded);
        removal.push_str(&compact_script(&select_template(
            &script,
            "marks",
            hooks.window_snaps,
        )));
        out.push_str("if(row.event[0]==='scrollsnapchange'){attachSnap(n,run);return;}");
    }
    if kinds.contains(&EventKind::Refresh) {
        removal.push_str(include_str!("refresh.js"));
        out.push_str("if(row.event[0]==='refresh'){attachRefresh(n,run);return;}");
    }
    if kinds.contains(&EventKind::Atompress) {
        removal.push_str(&compact_script(&select_template(
            include_str!("atom-press.js"),
            "field",
            hooks.field_press,
        )));
        out.push_str("if(row.event[0]==='atompress'){attachAtomPress(n,run);return;}");
    }
    if has(Attachment::Frame) {
        out.push_str("if(row.event[1]==='Frame'){");
        out.push_if(hooks.window_scroll, "const state=windowLists.get(n);if(state?.scrollRecord){state.reportScroll=run;return;}");
        out.push_str("let pending=false;n.addEventListener('scroll',()=>{if(pending)return;pending=true;requestAnimationFrame(()=>{pending=false;run({target:n,stopPropagation(){}})})");
        out.push_if(hooks.after_scroll, ";viewportAfterScroll()");
        out.push_str("},{passive:true});return;}");
    }
    if has(Attachment::DownCapture) {
        out.push_str("if(row.event[1]?.endsWith('DownCapture')){n.addEventListener('pointerdown',e=>{if(!n._retired&&(e.isPrimary||row.event[1]==='EveryDownCapture'))run(e)},true);return;}");
    }
    if pointers {
        out.push_str(choose(
            hooks.every_pointer,
            "if(/Pointer$/.test(row.event[1])){attachPointer(n,row.event[0],run,row.event[1]!=='Pointer');return;}",
            "if(row.event[1]==='Pointer'){attachPointer(n,row.event[0],run);return;}",
        ));
    }
    if window {
        // A detached document can miss the row retirement walk.
        out.push_str("if(row.event[1]==='Window'){const type=row.event[0],h=e=>n.isConnected?run(e):n._offWindow();n._offWindow=()=>removeEventListener(type,h);addEventListener(type,h);return;}");
    }
    // Capture runs before the listener of the Markdown editor, which still needs the event.
    out.push_if(
        kinds.contains(&EventKind::Beforeinput),
        "if(row.event[0]==='beforeinput'){n.addEventListener('beforeinput',raw=>run({target:n,raw,preventDefault:()=>raw.preventDefault(),stopPropagation(){}}),true);return;}",
    );
    let pastes = kinds.contains(&EventKind::Paste);
    let outside = pastes && hooks.paste_outside;
    let copies = kinds.contains(&EventKind::Copy);
    let cuts = kinds.contains(&EventKind::Cut);
    if outside || copies || cuts {
        let parts = [
            ("text", copies || cuts),
            ("copy", copies),
            ("cut", cuts),
            ("paste", outside),
        ];
        removal.push_str(&compact_script(&select(
            include_str!("clipboard.js"),
            &parts,
        )));
        let read = choose(
            outside,
            "row.event[0]==='paste'?readPaste(n,run):run",
            "run",
        );
        out.push_str(&format!(
            "if(row.event[1]==='Clipboard'){{(n._clipboard??={{}})[row.event[0]]={read};return;}}"
        ));
    }
    if pastes {
        let script = select_template(include_str!("paste.js"), "clipboard", outside);
        removal.push_str(&compact_script(&select_template(
            &script,
            "html",
            hooks.paste_html,
        )));
        out.push_str("if(row.event[0]==='paste'){attachPaste(n,run);return;}");
    }
    let drag = drags(kinds);
    removal.push_str(&hooks.drop_tokens.scripts(
        hooks.drag_record,
        drag,
        hooks.cancel_drag_entry,
        hooks.inert,
    ));
    if drag {
        out.push_str("if(row.event[0]==='dragenter'||row.event[0]==='dragleave'){(n._drag??={})[row.event[0]]=run;return;}");
    }
    if kinds.contains(&EventKind::Drop) {
        // During dragover the browser exposes the types but protects the files.
        out.push_str("if(row.event[0]==='drop'){");
        out.push_if(drag, "(n._drag??={}).drop=true;");
        let listen = if hooks.drop_tokens.listed {
            "const takes=e=>OPEN(e._drop??=n)===n&&e.dataTransfer&&dropFits(e,n);n.addEventListener('dragover',e=>{if(takes(e))e.preventDefault()});n.addEventListener('drop',e=>{if(takes(e)){e.preventDefault();run(e)}});return;}"
        } else {
            "n.addEventListener('dragover',e=>{if(OPENe.dataTransfer?.types.includes('Files'))e.preventDefault()});n.addEventListener('drop',e=>{if(OPENe.dataTransfer?.files.length){e.preventDefault();run(e)}});return;}"
        };
        // A drag over an open dialog also passes the inert targets around the dialog.
        let open = match hooks.inert {
            Inert::Ancestors => String::new(),
            inert => format!("!{}&&", inert.blocks("n")),
        };
        out.push_str(&listen.replace("OPEN", &open));
    }
    out.push_if(
        intersect,
        "if(row.event[1]==='Intersection'){observeIntersection(n,run);return;}",
    );
    removal.push_if(
        hooks.layout_pan || kinds.contains(&EventKind::Heightrelease),
        include_str!("drag-velocity.js"),
    );
    if hooks.layout_pan {
        if hooks.pan_start {
            removal.push_str(&compact_script(include_str!("pan-start.js")));
        }
        let pan = disabled_guard(include_str!("layout-pan.js"), hooks.fieldset);
        let parts = [("start", hooks.pan_start), ("switch", hooks.pan_switch)];
        removal.push_str(&hooks.inert.guard(&select(&pan, &parts)));
        out.push_str("if(row.event[1]==='LayoutPan'){const type=row.event[0];if(type==='panrelease'&&n.dataset.exactGesture!==undefined)n.$panrelease=(...detail)=>run({detail,stopPropagation(){}});else attachLayoutPan(n,type,run);return;}");
    } else if kinds.contains(&EventKind::Panrelease) {
        out.push_str("if(row.event[1]==='LayoutPan'){n.$panrelease=(...detail)=>run({detail,stopPropagation(){}});return;}");
    }
    if kinds.contains(&EventKind::Heightrelease) {
        let drag = disabled_guard(include_str!("height-drag.js"), hooks.fieldset);
        removal.push_str(&hooks.inert.guard(&drag));
        out.push_str("if(row.event[1]==='HeightDrag'){if(n.dataset.exactGesture!==undefined){n.$heightrelease=(h,v)=>run({stopPropagation(){},height:h,velocity:v});return;}attachHeightDrag(n,run);return;}");
    }
    let gestures = has(Attachment::Gesture) || has(Attachment::Reorder);
    out.push_if(gestures, "if(row.event[1]==='Gesture'){const k=row.event[0];const h=(...a)=>run({stopPropagation(){},detail:a,target:a[0],velocity:a[1],height:a[0]});if(k==='swiperight')n.$swipe=h;else if(k==='swipeleft')n.$swipeleft=h;else if(k==='detentrelease')n.$detentrelease=h;else if(k==='transformrelease')n.$trelease=h;else if(k==='transformgeometry')n.$tgeometry=h;else if(k==='dblclick')n.$dblclick=h;else if(k==='longpress')n.$longpress=h;else if(k==='heightrelease')n.$heightrelease=h;");
    let pinches = kinds.contains(&EventKind::Pinch) || kinds.contains(&EventKind::Pinchrelease);
    out.push_if(
        pinches,
        "else if(k==='pinch'||k==='pinchrelease')n['$'+k]=h;",
    );
    out.push_if(gestures, "return;}if(row.event[1]==='Reorder'){n.$reorderdrop=(item,before,ev)=>run({stopPropagation(){},item,before,from:ev?.from??'',to:ev?.to??''});return;}");
    if hooks.root_capture && has(Attachment::Capture) {
        // Rows can attach before insertion. Check the current children at dispatch
        // so a removed row never leaves a listener on the document.
        // route-keys.js already delivers body keys to the active navigation host.
        let route = pick(hooks.client_shell, "if(e.target!==r||!n._navigateRun)");
        removal.push_str(&format!(
            "if(r===document.body)document.addEventListener('keydown',e=>{{\
             if((e.target===r||e.target===document.documentElement)&&r.isConnected&&!r.querySelector('dialog:modal'))\
             for(const n of [...r.children]){route}n._keyCapture?.(e)}},true);"
        ));
        out.push_str(ROOT_CAPTURE);
    }
    // The attachments finish first.
    out.push_str(&hooks.early_media);
    // The two rate setters can queue two events for one speed. Replay starts
    // at the HTML default, since the element may already reflect a later choice.
    out.push_if(
        kinds.contains(&EventKind::Ratechange),
        "if(row.event[0]==='ratechange'){const initial=n._initialRate??n.playbackRate;let rate;\
         n.addEventListener('ratechange',e=>{const next=(e._media??n).playbackRate;\
         rate??=e._media?1:initial;if(rate!==next){rate=next;run(e)}});return;}",
    );
    // A declarative opener can run before the page script. After adoption, tell only
    // the app. A queued toggle belongs to that opening until the next beforetoggle.
    out.push_if(
        hooks.popover_toggles,
        "if(row.event[0]==='toggle'&&n.popover&&n.matches(':popover-open')){let initial=true;\
         n.addEventListener('beforetoggle',()=>initial=false,{once:true});\
         n.addEventListener('toggle',e=>{if(!initial)run(e)});\
         queueMicrotask(()=>{if(initial&&n.matches(':popover-open'))\
         run({target:n,oldState:'closed',newState:'open',stopPropagation(){}})});return;}",
    );
    out.push_str("n.addEventListener(row.event[0],");
    // A short key handler stops propagation implicitly. A stopped key still
    // gets its default action unless the handler canceled it.
    if (hooks.press_keys || hooks.styled_markdown)
        && (kinds.contains(&Key) || kinds.contains(&EventKind::Keycapture))
    {
        out.push_str("e=>{run(e);");
        out.push_if(
            hooks.styled_markdown,
            "if(e.cancelBubble&&e.type==='keydown')e.target._styled?.backspace(e);",
        );
        out.push_if(hooks.press_keys, "if(e.cancelBubble&&e.type==='keydown')(n.closest('[data-exact-tabs],[data-exact-inst]')??n.getRootNode())._exactPress?.(e)");
        out.push('}');
    } else {
        out.push_str(choose(hooks.text_input, "run", "e=>{run(e)}"));
    }
    out.push_str(",row.event[1]==='Capture');}");
    removal + &out
}
pub(crate) fn picture_lifecycle(kinds: &[EventKind]) -> bool {
    kinds.contains(&EventKind::Enterpictureinpicture)
        || kinds.contains(&EventKind::Leavepictureinpicture)
        || kinds.contains(&EventKind::Pictureinpictureerror)
}

pub(crate) fn focus_loss(kinds: &[EventKind]) -> bool {
    kinds.contains(&EventKind::Blur) || kinds.contains(&EventKind::Focusout)
}

pub(crate) fn guard_patch(dom: &str) -> Result<String, String> {
    // Enter once per patch, including a list's own patch outside the root turn.
    // Descending into an ordinary child stays inside the same guard.
    replace_once(
        &dom.replace("patch(node,row.children)", "patchRows(node,row.children)"),
        "function patch(",
        concat!(
            "let patching=0;function patch(...args){patching++;",
            "try{patchRows(...args)}finally{patching--}}function patchRows(",
        ),
    )
}

pub(crate) fn retirement_turn(
    mut runtime: String,
    hover: bool,
    blur: bool,
    dialog: bool,
) -> Result<String, String> {
    let reset = format!(
        "{}{}",
        if blur { "retiredBlur=undefined;" } else { "" },
        if hover { "retiredHover=undefined;" } else { "" }
    );
    let blur = if blur { "releaseBlur();" } else { "" };
    // The staged focus actions must be queued before a removed node's blur.
    let (before, after) = if dialog { ("", blur) } else { (blur, "") };
    let release = format!("{before}{}", if hover { "releaseHover();" } else { "" });
    runtime.patch_all(&[
        ("/*events.begin*/", reset.as_str()),
        ("/*events.commit*/", release.as_str()),
        ("/*events.after-dialog*/", after),
        ("/*events.refuse*/", reset.as_str()),
    ])?;
    Ok(runtime)
}

/// Keep press/input output byte-identical when a plan reaches no new mechanism.
pub(crate) fn wire(
    plan: &Plan,
    multi: bool,
    runtime: &str,
    anchor: &str,
    early: String,
    press_keys: bool,
    fieldset: bool,
    popover_toggles: bool,
    inert: Inert,
    mount: Mount,
) -> Result<String, String> {
    let helper = runtime_for_plan(
        plan,
        multi,
        true,
        early,
        press_keys,
        fieldset,
        popover_toggles,
        inert,
        mount,
    );
    if helper.is_empty() {
        return Ok(runtime.into());
    }
    Ok(helper + &replace_once(runtime, anchor, &attachment(multi, anchor, false, false))?)
}

fn attachment(multi: bool, click: &str, retain_events: bool, native_views: bool) -> String {
    let clear = match (native_views, retain_events) {
        (true, _) => "if(!row.nativeView&&node.onclick)",
        (_, true) => "if(node.onclick)",
        _ => "",
    };
    let events = optional(multi, || {
        format!("if(row.events){{for(const event of row.events)attachEvent(node,event);{clear}node.onclick=null;node._press=null;}}else ")
    });
    format!("{events}if(row.event)attachEvent(node,row);else{{{click}}}")
}

pub(crate) fn row_wire(
    kinds: &[EventKind],
    cold: bool,
    multi: bool,
    _input: bool,
    rows: &RowHooks,
    inert: &str,
    routed: bool,
) -> Result<(String, String), String> {
    let helper = runtime_for(kinds, multi, false, cold, routed, rows);
    let mut click = rows.click.to_owned();
    click.push_if(rows.native_views, "if(!row.nativeView)");
    click.push_if(
        rows.retain_events || rows.native_views,
        "if(node.onclick!==(row.press?node._door:null))",
    );
    click.push_str("node.onclick=row.press?node._door:null;");
    if rows.native_views || rows.file_input || kinds.iter().any(|kind| multi || extended(*kind)) {
        click = attachment(multi, &click, rows.retain_events, rows.native_views);
    }
    Ok((helper, rows.runtime("", &click, inert)?))
}
