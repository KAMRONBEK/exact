//! What a person did to an element, as a host tells it to the engine.
use super::*;

/// A single pointer edge addressed to the mount where the test started the drag.
#[cfg(not(any(exact_core_no_std, exact_core_product)))]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Touch {
    pub node: Node,
    pub mount: u32,
    pub phase: TouchPhase,
    pub offset: [f64; 2],
    pub client: [f64; 2],
}

/// A declared event from the mount that sends it, which may be gone when it arrives.
#[cfg(not(any(exact_core_no_std, exact_core_product)))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ViewEvent {
    pub node: Node,
    pub generation: u32,
    pub event: String,
    /// The payload as JSON text.
    pub payload: Option<String>,
}

#[cfg(not(any(exact_core_no_std, exact_core_product)))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TouchPhase {
    Down,
    Move,
    Up,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum FieldAction {
    /// The node and generation of the element that had the focus, if it is known.
    Focus(Option<(Node, u32)>),
    Change(String),
    /// The node and generation of the element that takes the focus, if there is one.
    Blur(Option<(Node, u32)>),
    Submit,
    /// The formats at the caret or across the selection of a Markdown field.
    #[cfg(feature = "contact-input")]
    Formats(Box<MarkdownSelection>),
    Control(ControlEdit),
    /// The pointer over a shown element.
    #[cfg(feature = "contact-input")]
    Contact(Box<Contact>),
    /// What a person has selected in a paragraph.
    #[cfg(feature = "contact-input")]
    Select(Box<TextSelection>),
    Choose(Box<FieldChoice>),
    /// The session's Picked metadata, an empty string when the copy failed, or None when the
    /// person cancelled. Only the presenting window can resolve the handles.
    Files(Option<String>),
    Dialog(Box<DialogInput>),
    /// A pointer crossing on a shown control, including a non-pressable group.
    /// The viewport box under the pointer, or None on leave. The mouse follows for an action that
    /// takes a `PointerEvent`.
    Hover(Option<[f32; 4]>, Option<Box<Crossing>>),
    /// A secondary click or a menu key on a shown element of any kind.
    #[cfg(feature = "context-input")]
    ContextMenu(Box<MenuRequest>),
    /// An element entered or left its viewport. `ratio` is the part of it that shows.
    #[cfg(feature = "intersect-input")]
    Intersect {
        inside: bool,
        ratio: f64,
    },
    /// An element has another size, which the engine reads from its layout.
    #[cfg(feature = "intersect-input")]
    Resize,
    /// A text is cut or whole again, which the engine reads from its layout.
    #[cfg(feature = "intersect-input")]
    Truncation,
    /// A person pulled a scroller from its top, or asked for the same with a key.
    #[cfg(feature = "pull-input")]
    Refresh,
    /// A popover opened or closed.
    #[cfg(feature = "popover-input")]
    Popover {
        open: bool,
    },
}

/// The part of a paragraph that is selected. An empty one has no text and no lines.
#[cfg(feature = "contact-input")]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TextSelection {
    pub text: String,
    /// UTF-16 units of the paragraph's text before it.
    pub start: u32,
    /// Its box in each line, in layout pixels from the corner of the viewport.
    pub lines: Vec<[f32; 4]>,
}

/// What a Markdown field says of its selection. Its editor keeps the offsets.
#[cfg(feature = "contact-input")]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkdownSelection {
    pub formats: String,
    pub mixed: bool,
    pub link: String,
    pub unavailable: String,
}

/// A completed pointer press in layout pixels. Keyboard and assistive activation use Press.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MouseRelease {
    pub client: [f32; 2],
    /// Present when the host places the control itself, relative to its border box.
    pub border: Option<[f32; 2]>,
    /// Bits 0 through 3 are Shift, Control, Alt and Meta, bits 4 and 5 the [`PointerType`], and
    /// bits 6 and 7 Caps Lock and Num Lock.
    pub modifiers: u8,
    pub detail: u32,
}

impl Contact {
    /// Whether `next` is a move that can stand for this one too.
    pub fn joins(&self, next: &Self) -> bool {
        matches!(self.edge, ContactEdge::Move | ContactEdge::Over)
            && (self.edge, self.pointer, self.at.modifiers)
                == (next.edge, next.pointer, next.at.modifiers)
            // The move that starts a drag still names what it is over.
            && self.aim.is_none() == next.aim.is_none()
    }
}

impl ContactEdge {
    /// Whether the press is over.
    pub fn ends(self) -> bool {
        matches!(self, Self::Up | Self::Cancel)
    }

    /// Whether a disabled or an inert element can name it. A press also ends on an element that
    /// the app disabled or covered since.
    pub fn reaches_all(self) -> bool {
        self.ends() || matches!(self, Self::Early | Self::EarlyUp | Self::EarlyCancel)
    }
}

impl MouseRelease {
    pub fn press(self, node: Node) -> Event {
        Event::MousePress {
            node,
            release: self,
        }
    }

    pub fn valid(self) -> bool {
        self.detail > 0
            && self.modifiers >> 4 & 3 <= PointerType::Pen as u8
            && self.client.into_iter().all(f32::is_finite)
            && self
                .border
                .is_none_or(|p| p.into_iter().all(f32::is_finite))
    }
}

/// The pointer over an element, as a host tells it to an app.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Contact {
    pub edge: ContactEdge,
    pub at: MouseRelease,
    pub pointer: PointerType,
    /// From 0 to 1.
    pub pressure: f32,
    /// How far it is from its last event.
    pub moved: [f32; 2],
    /// The point of the border box over the event's target. Without one, the target is the
    /// element that holds the pointer.
    pub aim: Option<[f32; 2]>,
}

/// How a person asks for a context menu.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MenuRequest {
    /// The point that was asked at. A key asks at the middle of the focused element.
    pub at: MouseRelease,
    pub pointer: PointerType,
    /// The buttons that are down, as DOM's `buttons` has them.
    pub buttons: u8,
    /// The focused element, for a key.
    pub focus: Option<Node>,
}

/// Where an authored test asks for a context menu.
#[cfg(not(any(exact_core_no_std, exact_core_product)))]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum MenuAt {
    /// A secondary click in the middle of the element.
    Middle,
    /// A secondary click at a point of its border box.
    Point([f64; 2]),
    /// The menu key, after the focus moves to the element.
    Keyboard,
}

/// How far an authored test scrolls to an element.
#[cfg(not(any(exact_core_no_std, exact_core_product)))]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum RevealTo {
    /// Just into view.
    Nearest,
    Middle,
    /// To the element in it that a key goes to: to the middle if nothing of that shows, otherwise
    /// just into view.
    Key,
}

/// The mouse as it comes over an element or leaves it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Crossing {
    pub at: MouseRelease,
    /// The buttons that are down, as DOM's `buttons` has them.
    pub buttons: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContactEdge {
    Down,
    /// It moved during the press.
    Move,
    /// It moved with no button down.
    Over,
    Up,
    /// The system or the app ended the press.
    Cancel,
    /// A press anywhere in the window, before the element that holds it hears its `Down`. The
    /// contact names any element near it, which can be disabled.
    Early,
    /// The end of a press that began with `Early`. The engine tells the innermost element that hears
    /// the pointer, if the host tells it no `Up`, as it does with a disabled one.
    EarlyUp,
    /// As `EarlyUp`, when the system ended the press.
    EarlyCancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PointerType {
    Mouse,
    Touch,
    Pen,
}

/// A displayed command button, or a dismissal request addressed to the
/// dialog itself when there is no button. The worker retains the visit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DialogInput {
    pub release: Option<MouseRelease>,
    pub command: Option<String>,
    pub name: String,
    pub dialog: Node,
    pub generation: u32,
    pub top: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum ControlEdit {
    Toggle,
    Adjust {
        value: f64,
        commit: bool,
    },
    /// The end of a drag. Its adjustments already sent `input`, so only `change` follows.
    Commit(f64),
}

/// The displayed option. Equal titles or values need not identify the same child.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldChoice {
    pub node: Node,
    pub generation: u32,
    pub title: String,
    pub value: String,
    pub enabled: bool,
}

impl FieldChoice {
    /// The title and the line under it. The compiler joins the two with a tab and a line break.
    pub fn lines(&self) -> (&str, Option<&str>) {
        match self.title.split_once("\t\n") {
            Some((title, line)) => (title, Some(line)),
            None => (&self.title, None),
        }
    }
}
