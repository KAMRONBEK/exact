use super::*;

use exact_core_plan::lists::program::{RowKey, Snapshot, Visit};

pub(in crate::desktop) struct Port {
    pub extent: (i32, i32),
    pub hide_bars: bool,
    /// The content starts at its right edge and continues to the left.
    pub leftward: bool,
    pub joins_press: bool,
    /// Whether the worker hears of each quarter of its view that it moves, for the pictures in it.
    pub pictured: bool,
    pub quiet: Option<(f64, f64)>,
    /// Whether the window reports how far it has scrolled across, not down.
    pub across: bool,
    pub end: End,
    pub rows: Option<Box<scroll::MountedRows>>,
    pub program: Option<Snapshot>,
    pub snap: [scroll::Stops; 2],
}

/// What a scroller does at the ends of its axis.
#[derive(Clone, Copy, Default)]
pub(in crate::desktop) struct End {
    /// It opens there: a list once its rows are there, and a sideways `scroll` each time its
    /// content becomes wider than its box.
    pub opens: bool,
    /// A reader at the end of a list stays there.
    pub follows: bool,
    /// Vertical gestures stay with it (`overscroll-behavior-y`).
    pub contains: bool,
    /// A person can pull it from its top to refresh it.
    #[cfg(feature = "gtk-refresh")]
    pub pull: exact_core_engine::PullState,
    /// The length of the box, which GTK has yet to measure when a window opens.
    pub page: i32,
}

#[derive(Default)]
pub(in crate::desktop) struct Interactions {
    pub(in crate::desktop) routed: bool,
    pub(in crate::desktop) reorder: bool,
    pub(in crate::desktop) first: Option<Action>,
}

#[derive(Default)]
pub(super) struct Visits {
    pub(super) rows: Visit,
    pub(super) serial: u64,
    pub(super) page: u64,
    pub(super) active: u64,
}

impl Visits {
    // Resolve after the frame queue drains. A press from a superseded
    // list must not follow a target into the next data set.
    pub(super) fn validate(
        &self,
        engine: &exact_core_engine::CoreEngine,
        mut action: Action,
    ) -> Action {
        let current = |data: &Snapshot| self.rows.current(data, |name| engine.slot_by_name(name));
        match &mut action {
            Action::Jump(request) => {
                request.key = current(&request.data)
                    .and_then(|items| request.data.row_key(items.get(request.index)?));
            }
            Action::RowPress(t, data) if current(data).is_some() => return Action::Press(*t),
            _ => {}
        }
        action
    }

    pub(super) fn change(&mut self, new_page: bool, modal: bool) {
        if new_page {
            if self.page != 0 {
                self.rows = Visit::default();
            }
            self.serial += 1;
            self.page = self.serial;
        }
        self.active = if modal {
            self.serial += 1;
            self.serial
        } else {
            self.page
        };
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(in crate::desktop) struct Target {
    pub visit: u64,
    pub node: u32,
    pub generation: u32,
}

#[derive(Clone, Copy, Default)]
pub(in crate::desktop) struct Receipt {
    pub id: u64,
    pub revision: u64,
    pub deliveries: u64,
    #[cfg(feature = "world-trial")]
    pub canvas: Option<world::Key>,
}

pub(in crate::desktop) struct Jump {
    pub owner: Target,
    pub positions: [Option<exact_engine_api::ScrollPosition>; 2],
    pub data: Snapshot,
    pub index: usize,
    pub key: Option<RowKey>,
    pub completion: std::sync::Arc<std::sync::OnceLock<Option<Target>>>,
}

/// Hears whether another item than the focused one gets the focus.
pub(in crate::desktop) type Found = Option<futures_channel::oneshot::Sender<bool>>;

/// Send the arrow keys of [`Action::Spin`], each with its release.
pub(super) fn spin(host: &mut impl Backend, target: Target, to: f64) -> Result<(), String> {
    let focus = Some((target.node, target.generation));
    exact_core_engine::spin_to(to, |key| {
        if let Some(key) = key {
            let stroke = keydown::Stroke {
                code: 0,
                name: key.into(),
                held: crate::Held::NONE,
                repeat: false,
                locks: 0,
            };
            let (answer, _) = futures_channel::oneshot::channel();
            host.input(Action::Key(target.visit, focus, stroke.clone(), answer))?;
            host.input(Action::Release(keydown::Down {
                focus,
                dialog: None,
                stroke,
            }))?;
        }
        let surface = host.surface();
        let live = surface.engine.node_generation(target.node) == Some(target.generation)
            && !surface.inert(target.node);
        Ok(surface.engine.spin_value(target.node).filter(|_| live))
    })
}

impl Action {
    pub(super) fn activates(&self) -> bool {
        #[cfg(feature = "commands")]
        if matches!(self, Action::Check(..)) {
            return true;
        }
        #[cfg(feature = "context-menus")]
        if matches!(self, Action::Context(..)) {
            return true;
        }
        matches!(
            self,
            Action::Press(_)
                | Action::Click(..)
                | Action::Menu(..)
                | Action::Back(_)
                | Action::Jump(_)
        )
    }
}

#[cfg(all(feature = "origin", feature = "providers"))]
impl Action {
    /// Whether the person pressed something, Enter in a field or a reminder, whose action can use the
    /// clipboard.
    pub(in crate::desktop) fn presses(&self) -> bool {
        #[cfg(feature = "commands")]
        if matches!(
            self,
            Action::Link(..) | Action::Choose(..) | Action::Check(..)
        ) {
            return true;
        }
        #[cfg(feature = "tray")]
        if matches!(self, Action::Status(..)) {
            return true;
        }
        #[cfg(feature = "notifications")]
        if matches!(self, Action::Reminder(reminders::Tap::Run(_))) {
            return true;
        }
        matches!(
            self,
            Action::Press(_) | Action::Click(..) | Action::Menu(..) | Action::Submit(..)
        )
    }
}

pub(in crate::desktop) enum Action {
    Jump(Box<Jump>),
    #[cfg(feature = "signed-live")]
    Live(Update),
    #[cfg(feature = "activities")]
    Activity(activity::Event),
    #[cfg(feature = "providers")]
    Child(Target, views::Message),
    #[cfg(feature = "transfers")]
    Transfer(Box<drag::Event>),
    #[cfg(feature = "world-trial")]
    Canvas(world::Event),
    #[cfg(feature = "reader")]
    Approve(Box<reader::Grant>, futures_channel::oneshot::Sender<bool>),
    #[cfg(feature = "reader")]
    Measured(Box<reader::Measurement>),
    #[cfg(feature = "reader")]
    Message(Box<reader::Message>),
    #[cfg(feature = "surfaces")]
    Drawn(Box<surface::Event>),
    #[cfg(feature = "videos")]
    Played(Box<video::Event>),
    #[cfg(any(feature = "commands", feature = "app-code-life"))]
    Active(bool),
    #[cfg(feature = "commands")]
    Open(u64, String),
    #[cfg(feature = "notifications")]
    Reminder(reminders::Tap),
    Presented(u64),
    Appearance(appearance::System),
    /// Whether the window fills its display.
    Screen(bool),
    /// The display was turned, or the window moved to another one.
    #[cfg_attr(not(feature = "orientation"), allow(dead_code))]
    Turned(u32),
    Image(String, u64, raster::Loaded),
    Wake,
    #[cfg(feature = "origin")]
    Retry(u64),
    #[cfg(feature = "origin")]
    WriterReleased,
    Size(i32, i32),
    /// GTK sidebar allocation. Zero width returns the aside to the page.
    #[cfg(feature = "custom-sidebar")]
    Sidebar(crate::paint::SidebarHost),
    /// How far the window has scrolled its page to the right and down.
    Page([f32; 2]),
    /// Where the window shows what is over its page, from the back.
    Layers(Vec<exact_core_engine::ShownLayer>),
    #[cfg(all(feature = "canvas-trial", exact_canvas_draw))]
    CanvasSize(canvas::WindowSample),
    Back(u64),
    Key(
        u64,
        Option<(u32, u32)>,
        keydown::Stroke,
        futures_channel::oneshot::Sender<keydown::Answer>,
    ),
    KeyUp(keydown::Stroke),
    /// The window lost focus with these locks on.
    KeysLeft(u8),
    /// The worker has matched a release to the element that heard the press.
    Release(keydown::Down),
    Scroll(Target, exact_engine_api::ScrollPosition),
    /// A scroller moved to where the engine needs no report. How far it is across and down, if that
    /// can be told.
    Scrolled(Target, Option<[f32; 2]>),
    Window(Target, [exact_engine_api::ScrollPosition; 2]),
    Press(Target),
    /// A key in this listbox or tree, from the focused item. See
    /// [`exact_core_engine::CoreEngine::reach_item`].
    Reach(
        Target,
        u32,
        Vec<exact_core_engine::Stop>,
        exact_core_engine::Reach,
        Found,
    ),
    /// Tab, or Shift+Tab, enters this listbox or tree, whose mounted rows have no item for it.
    Enter(Target, bool),
    /// Assistive technology asks for this value of the app's own spinbutton.
    Spin(Target, f64),
    Click(Target, exact_engine_api::MouseRelease),
    /// Open the page of a link in a new window.
    #[cfg(feature = "commands")]
    Apart(Target),
    RowPress(Target, Snapshot),
    #[cfg(all(feature = "commands", feature = "origin"))]
    Link(Target, origin::links::Request),
    Menu(
        Target,
        Box<layers::Command>,
        Option<exact_engine_api::MouseRelease>,
    ),
    Dismiss(u64, u64, usize),
    /// Ask for the context menu of a control. The answer says whether the text there can open the
    /// menu that GTK gives it.
    #[cfg(feature = "context-menus")]
    Context(
        Target,
        Box<crate::host::shortcut::Ask>,
        Option<futures_channel::oneshot::Sender<bool>>,
    ),
    /// Show the hint of a button, or none.
    Hint(Option<Target>),
    /// The focused row and a key or typed prefix for the whole list.
    Choice(Target, String, bool, Found),
    #[cfg(feature = "commands")]
    Files(Box<forms::files::Request>),
    #[cfg(feature = "commands")]
    Pick(Target, Arc<Picker>, String),
    #[cfg(feature = "commands")]
    Choose(Target, u64, Box<exact_core_engine::forms::Choice>),
    #[cfg(feature = "commands")]
    Check(Target, Option<exact_engine_api::MouseRelease>),
    #[cfg(feature = "commands")]
    Control(Target, exact_core_engine::forms::ControlEdit),
    #[cfg(feature = "commands")]
    Contact(Target, Box<exact_engine_api::Contact>),
    #[cfg(feature = "commands")]
    Select(Target, Box<exact_engine_api::TextSelection>),
    #[cfg(feature = "commands")]
    Command(Target, Option<commands::Chord>),
    /// What became of the `setSelectionRange` with this ticket.
    #[cfg(feature = "commands")]
    Selected(u32, String),
    /// The formats at the selection of a Markdown field.
    #[cfg(feature = "commands")]
    Formats(Target, Box<exact_engine_api::MarkdownSelection>),
    /// Press a status item or a row of its menu: the era of its item, its node and generation.
    #[cfg(feature = "tray")]
    Status(u64, u32, u32),
    /// The window hid behind its status item, or came back for this many times.
    #[cfg(feature = "tray")]
    Kept(bool, u16),
    Submit(Target, u64),
    /// The box under the pointer, or none once it has left, and the mouse for an action that takes
    /// its record.
    Hover(
        Target,
        Option<[f32; 4]>,
        Option<Box<exact_engine_api::Crossing>>,
    ),
    Intersect(Target, exact_core_engine::Intersection),
    /// An element with a `resize` action has another size.
    Resize(Target),
    /// A text with a `truncationchange` action is cut or whole again.
    Truncation(Target),
    Moved(Ended),
    Height(Target, Box<height::Event>),
    /// With the replies that the app had when the contact began.
    Gesture(Target, u64, exact_motion::gesture::GestureCommitKind),
    /// A key by name, and the lock keys that are on.
    #[cfg(all(feature = "canvas-trial", exact_canvas_draw))]
    FieldKey(Target, String, u8),
    #[cfg(feature = "origin")]
    Change(Target, String),
    /// A field gains or loses the focus. The last value is the node and generation of the
    /// element that had the focus before or gets it now.
    Editor(Target, u64, bool, Option<(u32, u32)>),
    Edit(Target, u64, String),
    RefreshField(Target),
    /// A person pulled this scroller from its top, or pressed F5.
    #[cfg(feature = "gtk-refresh")]
    Refresh(Target),
    #[cfg(feature = "app-code")]
    StreamFrame,
    RequestClose,
    End,
}

// A drawing reload opens another session in the same process. Retire this
// window's pipe watch with it so no reader waits on behalf of a closed window.
pub(in crate::desktop) fn watch_parent(
    fd: std::os::fd::RawFd,
    quit: futures_channel::mpsc::UnboundedSender<Result<(), String>>,
) -> glib::Source {
    use glib::IOCondition;
    glib::source::unix_fd_source_new(
        fd,
        IOCondition::IN | IOCondition::HUP | IOCondition::ERR,
        None,
        glib::Priority::DEFAULT,
        move |_, _| {
            let _ = quit.unbounded_send(Ok(()));
            glib::ControlFlow::Break
        },
    )
}

#[cfg(feature = "commands")]
use {exact_core_engine::forms::Picker, std::sync::Arc};

// A draft survives unrelated paints. Removing or replacing a field retires
// its identity even if a later frame restores exactly the same value.
#[cfg(feature = "commands")]
#[derive(Default)]
pub(super) struct Pickers {
    current: HashMap<Target, Arc<Picker>>,
    /// The file inputs without a control that a `showPicker` has named.
    unshown: Vec<(Target, Arc<Picker>)>,
}

#[cfg(feature = "commands")]
impl Pickers {
    pub(super) fn stage(&mut self, mut controls: Vec<Control>, active: u64) -> Vec<Control> {
        let previous = std::mem::take(&mut self.current);
        for c in &mut controls {
            let Some(picker) = &mut c.picker else {
                continue;
            };
            if c.target.visit != active || !c.enabled || c.hidden || picker.read_only {
                c.enabled = false;
                continue;
            }
            if let Some(old) = previous.get(&c.target).filter(|old| *old == picker) {
                *picker = old.clone();
            }
            self.current.insert(c.target, picker.clone());
        }
        controls
    }

    /// Follow the file inputs that have no control, after [`Self::stage`]. An `Aimed::Picker`
    /// leaves `aim` for one of them, or because its picker cannot open.
    pub(super) fn follow_unshown(
        &mut self,
        surface: &Surface<'_>,
        active: u64,
        aim: &mut Vec<(u32, crate::host::Aimed)>,
        controls: &[Control],
    ) -> Vec<forms::files::Unshown> {
        let shows = |node| controls.iter().any(|c| c.target.node == node && !c.hidden);
        let asks = |(node, aimed): &mut (u32, crate::host::Aimed)| {
            matches!(aimed, crate::host::Aimed::Picker) && !shows(*node)
        };
        let asked: Vec<_> = aim.extract_if(.., asks).map(|(node, _)| node).collect();
        let scene = surface.view.snapshot;
        for &node in &asked {
            let (Some(item), Some(field)) = (scene.item(node), surface.engine.picker(node)) else {
                continue;
            };
            let target = Target {
                visit: active,
                node,
                generation: item.node.generation,
            };
            if !self
                .unshown
                .iter()
                .any(|(t, f)| *t == target && **f == field)
            {
                self.unshown.push((target, Arc::new(field)));
            }
        }
        self.unshown.retain(|(target, field)| {
            target.visit == active
                && !shows(target.node)
                && takes_files(surface, *target)
                && !field.read_only
                && surface.engine.picker(target.node).as_ref() == Some(field)
        });
        let unshown = self.unshown.iter();
        unshown
            .filter_map(|(target, field)| {
                self.current.insert(*target, field.clone());
                Some(forms::files::Unshown {
                    target: *target,
                    field: field.clone(),
                    options: surface.engine.file_input(target.node)?,
                    name: scene.name(target.node).unwrap_or_default(),
                    opens: asked.contains(&target.node),
                })
            })
            .collect()
    }

    /// Whether the input at `target` can take files though the page does not show it.
    pub(super) fn unshown(&self, surface: &Surface<'_>, target: Target) -> bool {
        self.unshown.iter().any(|(t, _)| *t == target) && takes_files(surface, target)
    }

    pub(super) fn current(&self, target: Target, picker: &Arc<Picker>) -> bool {
        self.current
            .get(&target)
            .is_some_and(|current| Arc::ptr_eq(current, picker))
    }

    pub(super) fn take(
        &mut self,
        target: Target,
        picker: &Arc<Picker>,
        text: &str,
        engine: &exact_core_engine::CoreEngine,
    ) -> bool {
        if !self.current(target, picker) {
            return false;
        }
        self.current.remove(&target);
        picker.value != text
            && picker.accepts(text)
            && engine.picker(target.node).as_ref() == Some(picker)
    }
}

#[cfg(feature = "commands")]
fn takes_files(surface: &Surface<'_>, target: Target) -> bool {
    surface.view.snapshot.item(target.node).is_some_and(|item| {
        item.node.generation == target.generation
            && Kind::of(item.node.kind) == Some(Kind::File)
            && item.node.flags & exact_scene::flag::DISABLED == 0
            && !surface.inert(target.node)
            && !(surface.view.companion).behind_dialog(surface.view.snapshot, target.node)
    })
}

/// Whether the element that shows as `kind` is a button, or a box or a text with a press of its own.
pub(super) fn takes_press(surface: &Surface<'_>, t: Target, kind: Option<Kind>) -> bool {
    match kind {
        Some(Kind::Button | Kind::Pressable) => true,
        Some(Kind::Box | Kind::Text) => {
            let meta = surface.view.companion.node(t.node);
            meta.is_some_and(|m| m.has_press)
        }
        _ => false,
    }
}

pub(super) fn intercept_press(
    surface: &Surface<'_>,
    t: Target,
    _host: &impl Backend,
    open_web: &dyn Fn(String),
) -> bool {
    let Some(meta) = surface.view.companion.nodes.get(&t.node) else {
        return false;
    };
    if meta.popover.is_some() {
        return true;
    }
    let Some(url) = meta.href.as_deref() else {
        return false;
    };
    #[cfg(all(feature = "commands", feature = "origin"))]
    if surface.collection_modal.is_some() {
        return true;
    }
    if meta.has_press || !api::web_link(url) {
        return false;
    }
    #[cfg(feature = "showcase")]
    if _host.provider().regions().is_some() {
        return true;
    }
    open_web(url.to_owned());
    true
}

/// The elements that a fixed box is written in and that hear of the pointer over it. GTK tells only
/// those whose widgets hold the box.
pub(in crate::desktop) struct Around {
    #[cfg(feature = "commands")]
    pub pointer: Option<(Target, exact_core_engine::PointerHandlers)>,
    /// One of them has a `pointerdowncapture` action.
    #[cfg(feature = "commands")]
    pub captures: bool,
    #[cfg(feature = "context-menus")]
    pub context: Option<Target>,
    /// From the innermost outward, each with whether its `hover` action takes a `PointerEvent`.
    pub hovers: Vec<(Target, bool)>,
    /// Those that look different under the pointer or while pressed, or change another element then.
    pub looks: Vec<Target>,
}

impl Around {
    pub(super) fn hears(&self) -> bool {
        #[cfg(feature = "commands")]
        if self.pointer.is_some() || self.captures {
            return true;
        }
        #[cfg(feature = "context-menus")]
        if self.context.is_some() {
            return true;
        }
        !self.hovers.is_empty() || !self.looks.is_empty()
    }
}
