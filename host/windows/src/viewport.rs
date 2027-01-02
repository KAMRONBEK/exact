use super::*;

/// A press of the middle button, aimed at the frame on which it went down.
#[cfg(all(feature = "app-windows", any(windows, test)))]
#[derive(Default)]
pub(crate) struct Middle(std::cell::Cell<Option<Message>>);

#[cfg(all(feature = "app-windows", any(windows, test)))]
impl Middle {
    pub fn down(&self, targets: &Targets, at: (i32, i32)) {
        if targets.apart {
            self.0.set(Some(targets.capture(Input::Middle(at, at))));
        }
    }

    /// The click that ends at this point. None if its press was not here or was cancelled.
    pub fn up(&self, at: (i32, i32)) -> Option<Message> {
        let mut click = self.0.take()?;
        if let Input::Middle(_, up) = &mut click.input {
            *up = at;
        }
        Some(click)
    }

    pub fn cancel(&self) {
        self.0.take();
    }
}

impl Viewport {
    pub(super) fn accept_for<C: Sources>(&self, message: &Message) -> Option<Input> {
        let input = self.accept(message)?;
        // The player samples a batch against one frame. A queued key outside
        // that batch must not act on a new track or a new focus.
        #[cfg(all(feature = "paired-arrows", feature = "shell"))]
        if C::ROOT_HORIZONTAL
            && matches!(input, Input::Stroke(..))
            && message.version != self.targets.version.load(Ordering::Acquire)
        {
            return None;
        }
        Some(input)
    }

    pub(super) fn accept(&self, message: &Message) -> Option<Input> {
        if !Arc::ptr_eq(&message.window.version, &self.targets.version) {
            return None;
        }
        #[cfg(all(windows, feature = "player"))]
        if let Some(ticket) = &message.navigation {
            ticket.upgrade()?;
        }
        #[cfg(any(feature = "slider", feature = "button-access", not(feature = "shell")))]
        let current = self.targets.version.load(Ordering::Acquire);
        // A press stays good while every control is where the person saw it.
        #[cfg(feature = "shell")]
        let stale = message.version < self.placed_since;
        #[cfg(feature = "motion")]
        let stale = stale || (self.motion.as_ref()).is_some_and(|m| message.frame < m.known_since);
        #[cfg(not(feature = "shell"))]
        let stale = message.version != current;
        #[cfg(feature = "button-access")]
        if message.button.is_some() && message.version != current {
            return None;
        }
        Some(match message.input {
            #[cfg(feature = "slider")]
            Input::Drag(_) if message.version != current => Input::Cancel,
            Input::Wheel(..) if message.version >= self.wheel_since => message.input,
            #[cfg(feature = "shell")]
            Input::Pan(..) if message.version < self.wheel_since => Input::Tick,
            #[cfg(feature = "pull-refresh")]
            Input::Pull(.., puller)
                if puller != Puller::Lifted && message.version < self.wheel_since =>
            {
                Input::Tick
            }
            // A key goes to the focus, wherever that is now.
            #[cfg(feature = "shell")]
            Input::Stroke(..) if message.version != 0 => message.input,
            #[cfg(feature = "tray")]
            Input::Typed(..) if message.version != 0 => message.input,
            #[cfg(feature = "tray")]
            Input::Typed(..) => Input::Cancel,
            // A drag moves the page under itself, and its element still hears the end.
            #[cfg(feature = "pointers")]
            Input::MouseUp(x, y, held) if message.version == 0 || stale => Input::Lift(x, y, held),
            #[cfg(feature = "pointers")]
            Input::MouseDown(..) | Input::FieldDown(..) if message.version == 0 || stale => {
                Input::Cancel
            }
            // An element can hold the pointer, and neither message ends that.
            #[cfg(feature = "pointers")]
            Input::Wheel(..) | Input::Context(..) if message.version == 0 || stale => Input::Tick,
            #[cfg(feature = "app-windows")]
            Input::Middle(..) if message.version == 0 || stale => Input::Tick,
            Input::Down(..)
            | Input::Up(..)
            | Input::MouseUp(..)
            | Input::Context(..)
            | Input::Wheel(..)
            | Input::Stroke(..)
                if message.version == 0 || stale =>
            {
                Input::Cancel
            }
            input => input,
        })
    }

    pub(super) fn publish(&mut self, changed: bool, moved: bool, same_port: bool) {
        if changed || self.shown != self.pixels {
            let version = self.targets.version.fetch_add(1, Ordering::Release) + 1;
            #[cfg(feature = "shell")]
            if moved || self.shown != self.pixels {
                self.placed_since = version;
            }
            #[cfg(not(feature = "shell"))]
            let _ = moved;
            if !same_port || self.shown != self.pixels {
                self.wheel_since = version;
            }
        }
        self.shown = self.pixels;
    }
}

impl Targets {
    pub fn capture(&self, input: Input) -> Message {
        Message {
            #[cfg(all(windows, feature = "surfaces"))]
            composition: None,
            #[cfg(all(windows, feature = "text-drag"))]
            lift: None,
            #[cfg(feature = "button-access")]
            button: None,
            #[cfg(feature = "semantics")]
            element: None,
            input,
            #[cfg(all(windows, feature = "slider"))]
            drag: None,
            #[cfg(all(windows, feature = "shell"))]
            moved: None,
            #[cfg(all(windows, feature = "post-attention"))]
            minimized_at: if matches!(input, Input::Size(0, 0)) {
                self.attention
                    .as_ref()
                    .map_or(0, |s| s.lock().unwrap().epoch())
            } else {
                0
            },
            #[cfg(all(windows, feature = "player"))]
            navigation: None,
            #[cfg(feature = "fields")]
            field: None,
            #[cfg(feature = "web")]
            heard: None,
            #[cfg(all(windows, feature = "copy-text"))]
            press: None,
            #[cfg(all(windows, feature = "text-export"))]
            save: None,
            #[cfg(all(windows, feature = "shortcut-menu"))]
            choice: None,
            #[cfg(all(windows, feature = "tray"))]
            status: None,
            #[cfg(all(windows, feature = "tray"))]
            popover: None,
            #[cfg(all(windows, feature = "authored-tests"))]
            request: None,
            #[cfg(feature = "pointers")]
            speed: [0.; 2],
            #[cfg(feature = "forms")]
            code: 0,
            window: self.clone(),
            version: self.version.load(Ordering::Acquire),
            #[cfg(feature = "motion")]
            frame: self.frame.load(Ordering::Acquire),
        }
    }
}

#[cfg(feature = "pointers")]
impl Message {
    /// Give a release the speed of the pointer, in layout pixels a second.
    pub fn with_speed(self, speed: [f32; 2]) -> Self {
        Self { speed, ..self }
    }
}

/// The physical key of a key message: its scan code with the bit of an extended key. Num Lock and
/// Shift change the virtual key of a keypad key while it is down. A program that sends keys can
/// leave out the scan code, and then the virtual key stands for it.
#[cfg(feature = "forms")]
pub fn key_code(key: usize, l: isize) -> u16 {
    match (l >> 16 & 0xff) as u16 {
        0 => key as u16 | 0x200,
        scan => scan | (l >> 24 & 1) as u16 * 0x100,
    }
}

/// The name of a modifier key that is pressed alone, and the modifiers as the page reads them.
///
/// Windows sends AltGr as Control and then the right Alt, and its Control comes up first. Its
/// characters come without either, so while the right Alt is down (`right_alt`) the page reads no
/// modifier key with them. `graph` answers whether the keyboard's layout has an AltGr. Without one,
/// the key is an Alt beside a held Control.
#[cfg(feature = "forms")]
pub fn modifier_key(
    key: usize,
    l: isize,
    held: Held,
    right_alt: bool,
    graph: impl FnOnce() -> bool,
) -> Option<(&'static str, Held)> {
    let name = match key {
        0x10 => "Shift",
        0x11 => "Control",
        0x12 => "Alt",
        0x5b | 0x5c => "Meta",
        _ => return None,
    };
    let right = key == 0x12 && l >> 24 & 1 != 0;
    let control = held.control || key == 0x11;
    if !((right || right_alt) && control && graph()) {
        return Some((name, held));
    }
    let held = Held {
        control: false,
        alt: false,
        ..held
    };
    Some((if right { "AltGraph" } else { name }, held))
}

/// The keys that the window wakes the app for.
#[cfg(all(windows, feature = "forms"))]
#[derive(Clone, Copy, Default)]
pub(crate) struct Keys {
    /// The app has an action for a key, so it hears a modifier alone.
    modifiers: bool,
    /// The app has a `keyup` action.
    pub releases: bool,
}

#[cfg(all(windows, feature = "forms"))]
impl Keys {
    pub fn of(plan: &Plan) -> Self {
        use exact_plan::EventKind::{Key, Keycapture, Keyup};
        let has = |events: &[_]| plan.handlers.iter().any(|h| events.contains(&h.event));
        Self {
            modifiers: has(&[Key, Keycapture, Keyup]),
            releases: has(&[Keyup]),
        }
    }
}

#[cfg(all(windows, feature = "forms"))]
impl Targets {
    /// [`modifier_key`] in an app that listens for keys. No other app is woken for one.
    pub(crate) fn modifier(
        &self,
        key: usize,
        l: isize,
        held: Held,
    ) -> Option<(&'static str, Held)> {
        let heard = self.keys.modifiers;
        let (right_alt, graph) = (crate::win32::keys::right_alt, crate::win32::keys::has_graph);
        heard.then(|| modifier_key(key, l, held, right_alt(), graph))?
    }
}

#[cfg(feature = "forms")]
impl Message {
    /// Say which physical key was pressed, so that its release finds the element that heard it.
    pub fn with_key(self, code: u16) -> Self {
        Self { code, ..self }
    }
}

#[cfg(feature = "web")]
impl Targets {
    /// What the window learned of the document of an `iframe`.
    pub fn heard(&self, heard: crate::frames::Heard) -> Message {
        let mut message = self.capture(Input::Tick);
        message.heard = Some(heard);
        message
    }

    /// A page of the web did something. The first report that waits needs this message. The
    /// engine's thread reads them all with each message, so a full queue loses none. `press` is
    /// the focus interval in which the person pressed the link of the report.
    pub fn told(
        &self,
        document: u64,
        press: Option<u64>,
        told: display::host::pages::Told,
    ) -> Option<Message> {
        self.asked(document, press, told, None)
    }

    /// The same for a step that waits under a number. `Ask::Answer` says whether it may go on.
    pub fn asked(
        &self,
        document: u64,
        press: Option<u64>,
        told: display::host::pages::Told,
        step: Option<u64>,
    ) -> Option<Message> {
        let first = self.reports.add(crate::frames::Report {
            document,
            press,
            told,
            step,
        });
        first.then(|| self.capture(Input::Tick))
    }

    /// The press of the report whose action runs now. The message that brought the report can be
    /// any other one, so its own press says nothing of the link.
    pub fn told_press(&self) -> Option<u64> {
        self.reports.press()
    }
}

/// Whether the plan uses drag and drop only to take what another application drags.
#[cfg(feature = "drops")]
pub(super) fn only_drops(plan: &Plan) -> bool {
    use exact_core_plan::{
        native_tables::transfer_property, outside_drop_filter, vocab::PropId, BindingKey,
    };
    let mut props = (plan.bindings.iter()).filter(|b| b.kind == exact_plan::BindingKind::Prop);
    props.all(|b| match PropId::from_wire(b.id) {
        Some(PropId::DropAccept) => b.direct_text(plan).is_some_and(outside_drop_filter),
        Some(key) => !transfer_property(key),
        None => true,
    }) && !plan.handlers.iter().any(|h| {
        use exact_plan::EventKind::{Dragend, Dragstart};
        matches!(h.event, Dragstart | Dragend)
    })
}

#[cfg(feature = "text-drag")]
pub(super) fn admit_drag<C: Sources>(plan: &Plan, writer: bool) -> Result<(), String> {
    use exact_core_plan::{native_tables::transfer_property, vocab::PropId};
    use exact_plan::{BindingKind, EventKind::*};

    if !C::DRAG_TEXT || !writer {
        return Err(
            "Windows drag and drop needs DRAG_TEXT, copyText and a clipboard.write grant".into(),
        );
    }
    for prop in plan.bindings.iter().filter(|b| b.kind == BindingKind::Prop) {
        if let Some(key) = PropId::from_wire(prop.id).filter(|&p| transfer_property(p)) {
            if !matches!(key, PropId::Draggable | PropId::TransferText) {
                return Err(
                    "Windows accepts only draggable links with DataTransfer(text=...)".into(),
                );
            }
        }
    }
    if plan.handlers.iter().any(|h| {
        matches!(
            h.event,
            Dragstart | Dragend | Dragenter | Dragover | Dragleave | Drop
        )
    }) {
        return Err("Windows does not support drag and drop handlers".into());
    }
    for node in plan.nodes.iter() {
        let count = |p: PropId| {
            node.bindings
                .iter()
                .map(|id| plan.binding(id))
                .filter(|b| b.kind == BindingKind::Prop && b.id == p as u16)
                .count()
        };
        match (count(PropId::Draggable), count(PropId::TransferText)) {
            (0, 0) => (),
            (1, 1) if node.node_type == NodeType::Pressable as u8 && count(PropId::Href) == 1 => (),
            _ => {
                return Err("Put draggable and DataTransfer(text=...) together on one link".into())
            }
        }
    }
    Ok(())
}

#[cfg(all(test, feature = "app-windows"))]
mod middle_tests {
    use super::*;

    fn page(target: &str) -> Display {
        let page = format!(
            r#"routes nav:
  home "/" Home
component App:
  view:
    column:
      outlet
component Home:
  view:
    column:
      link "Home" href=path("home"){target}
"#
        );
        let program = Program::admit(contract::compile(&page).unwrap(), "/").unwrap();
        let targets = Targets::for_program::<()>(&program);
        Display::start(&program, (), (100, 100), 96, targets, || {}).unwrap()
    }

    #[test]
    fn a_middle_click_belongs_to_the_frame_of_its_press() {
        let mut page = page(" target=\"_blank\"");
        page.dispatch(Input::Expose, |frame, _| Ok(frame)).unwrap();
        let (targets, middle) = (page.targets(), Middle::default());
        let mut click = |moved: bool| {
            middle.down(&targets, (5, 5));
            page.view.publish(true, moved, true);
            page.view.accept(&middle.up((6, 5)).unwrap())
        };
        assert!(matches!(click(false), Some(Input::Middle((5, 5), (6, 5)))));
        // The link that went under the pointer after the press is not the one that the person meant.
        assert!(matches!(click(true), Some(Input::Tick)));
    }

    #[test]
    fn a_cancelled_middle_press_is_no_click() {
        let (targets, middle) = (page(" window=\"new\"").targets(), Middle::default());
        middle.down(&targets, (5, 5));
        middle.cancel();
        assert!(middle.up((5, 5)).is_none());
    }

    #[test]
    fn an_app_with_one_window_takes_no_middle_press() {
        let (targets, middle) = (page("").targets(), Middle::default());
        middle.down(&targets, (5, 5));
        assert!(middle.up((5, 5)).is_none());
    }
}
