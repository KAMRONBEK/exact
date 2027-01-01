//! A key waits for the app's decision off the GTK call stack.
use super::*;
use futures_channel::oneshot;
use glib::Propagation::{Proceed, Stop};
use std::collections::{HashSet, VecDeque};

#[derive(Clone)]
pub(super) struct Stroke {
    pub code: u32,
    pub name: String,
    pub held: crate::Held,
    pub repeat: bool,
    pub locks: u8,
}

enum Heard {
    Press(gdk::Event, Owner, Stroke),
    Release(gdk::Event, Stroke),
}

/// The visit, the node with the focus and a count of the moves of the focus.
type Owner = (u64, Option<(u32, u32)>, u64);

/// A key that is down, with the element that heard its press.
pub(super) struct Down {
    pub focus: Option<(u32, u32)>,
    pub dialog: Option<(u32, u32)>,
    pub stroke: Stroke,
}

/// The keys that the app heard and that are still down, in the order of their presses.
#[derive(Default)]
pub(super) struct Downs {
    keys: VecDeque<Down>,
}

impl Downs {
    /// A new page must not inherit releases from the previous visit.
    pub fn clear(&mut self) {
        self.keys.clear();
    }

    /// Only an admitted repeat can take the key from another element.
    pub fn press(
        &mut self,
        focus: Option<(u32, u32)>,
        dialog: Option<(u32, u32)>,
        stroke: &Stroke,
    ) -> Option<Action> {
        if let Some(key) = self.keys.iter().find(|key| key.stroke.code == stroke.code) {
            if key.focus != focus || key.dialog != dialog {
                return self.release(stroke.clone());
            }
        } else {
            self.keys.push_back(Down {
                focus,
                dialog,
                stroke: stroke.clone(),
            });
        }
        None
    }

    pub fn release(&mut self, mut stroke: Stroke) -> Option<Action> {
        let at = self
            .keys
            .iter()
            .position(|key| key.stroke.code == stroke.code)?;
        let key = self.keys.remove(at)?;
        if stroke.name.is_empty() {
            stroke.name = key.stroke.name;
        }
        // The other key of a pair can still be down.
        let still = self.keys.iter().any(|key| key.stroke.name == stroke.name);
        stroke.turn(still);
        Some(Action::Release(Down { stroke, ..key }))
    }

    pub fn leave(&mut self, locks: u8) -> Option<Action> {
        let mut key = self.keys.pop_front()?;
        key.stroke.held = crate::Held::default();
        key.stroke.locks = locks;
        Some(Action::Release(key))
    }
}

impl Stroke {
    /// A key that types nothing by itself has no name.
    fn read(key: &gdk::KeyEvent) -> Self {
        use gdk::Key as K;
        let mut value = key.keyval();
        // With Shift down, the Alt key gives Meta.
        if matches!(value, K::Meta_L | K::Meta_R) {
            let plain = gdk::ModifierType::empty();
            let layout = key.layout() as i32;
            let read = (key.display()).and_then(|d| d.translate_key(key.keycode(), plain, layout));
            value = read.map_or(value, |(value, ..)| value);
        }
        Self {
            code: key.keycode(),
            name: name(value).unwrap_or_default(),
            held: native::aim::held(key.modifier_state()),
            repeat: false,
            locks: native::aim::locks(key.seat()),
        }
    }

    /// GDK gives the modifiers from before the event. Count the key itself when it is one.
    fn turn(&mut self, down: bool) {
        match self.name.as_str() {
            "Shift" => self.held.shift = down,
            "Control" => self.held.control = down,
            "Alt" => self.held.alt = down,
            "Meta" => self.held.meta = down,
            _ => {}
        }
    }
}

pub(super) struct Watch {
    keys: gtk4::EventControllerLegacy,
    signals: Option<[glib::SignalHandlerId; 3]>,
    task: glib::JoinHandle<()>,
    visit: Rc<Cell<u64>>,
    groups: Rc<groups::Groups>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.task.abort();
        self.groups.heard.set(false);
        if let (Some(window), Some(signals)) = (self.keys.widget(), self.signals.take()) {
            window.remove_controller(&self.keys);
            for signal in signals {
                window.disconnect(signal);
            }
        }
    }
}

pub(super) struct Mount {
    receipt: u64,
    listen: Option<bool>,
    visit: u64,
}

impl Mount {
    pub fn read(frame: &Frame) -> Self {
        Self {
            receipt: frame.receipt.id,
            listen: frame.watch_keys,
            visit: frame.visits[1],
        }
    }

    pub fn apply(
        self,
        state: &WindowState,
        watch: &mut Option<Watch>,
        escape: &Rc<screen::Escape>,
    ) {
        if state.receipt.get().id != self.receipt {
            return;
        }
        if self.listen == Some(false) {
            *watch = None;
        } else if self.listen == Some(true) && watch.is_none() {
            *watch = Some(attach(state, escape.clone(), self.visit));
        }
        if let Some(watch) = watch {
            watch.visit.set(self.visit);
        }
    }
}

fn attach(state: &WindowState, escape: Rc<screen::Escape>, initial: u64) -> Watch {
    let window = &state.window;
    let editors = state.editors.clone();
    let input = state.input.clone();
    let groups = state.groups.groups.clone();
    groups.heard.set(true);
    let visit = Rc::new(Cell::new(initial));
    let current = visit.clone();
    let owner = window.downgrade();
    let focus = Rc::new(Cell::new(0_u64));
    let serial = focus.clone();
    let changed = move |_: &Window| serial.set(serial.get() + 1);
    let moved = window.connect_focus_widget_notify(changed.clone());
    let menu = state.layers.menu_seen();
    let target = move || {
        let window = owner
            .upgrade()
            .filter(|w| w.is_active() && w.is_mapped() && w.is_sensitive())?;
        let visit = current.get();
        if menu() {
            return None;
        }
        // A page or dialog without focus still takes keys. GTK gives the first focus of a window to
        // the scroller around the page. Leave title bar controls to GTK.
        let node = native::focused_node(&window);
        let other = gtk4::prelude::GtkWindowExt::focus(&window)
            .is_some_and(|w| node.is_none() && !w.is::<gtk4::ScrolledWindow>());
        (!other).then(|| (visit, node, focus.get()))
    };
    let keys = gtk4::EventControllerLegacy::new();
    keys.set_propagation_phase(gtk4::PropagationPhase::Capture);
    let (send, mut events) = unbounded();
    let down = Rc::new(RefCell::new(HashSet::new()));
    let held = down.clone();
    let passing = Rc::new(Cell::new(false));
    let replay = passing.clone();
    let focused = target.clone();
    // The event task can be waiting for a press whose frame will never paint.
    let left = input.clone();
    let leave = move |window: &Window| {
        changed(window);
        held.borrow_mut().clear();
        let locks = native::aim::locks(WidgetExt::display(window).default_seat());
        let _ = left.send(Action::KeysLeft(locks));
    };
    let unmapped = window.connect_unmap(leave.clone());
    let active = window.connect_is_active_notify(move |window| {
        if !window.is_active() {
            leave(window);
        }
    });
    let weak = window.downgrade();
    let hint = state.layers.hint_seen();
    #[cfg(feature = "transfers")]
    let transfers = state.transfers.clone();
    keys.connect_event(move |_, event| {
        let Some(key) = event
            .downcast_ref::<gdk::KeyEvent>()
            .filter(|_| !passing.get())
        else {
            return Proceed;
        };
        let code = key.keycode();
        let heard = if event.event_type() == gdk::EventType::KeyPress {
            let Some(owner) = focused() else {
                return Proceed;
            };
            let Some(window) = weak.upgrade() else {
                return Proceed;
            };
            #[cfg(feature = "transfers")]
            if key.keyval() == gdk::Key::Escape && transfers.dragging() {
                return Proceed;
            }
            let field = gtk4::prelude::GtkWindowExt::focus(&window);
            if key.keyval() == gdk::Key::Escape && (hint() || escape.owns(&window))
                || editors.composing(&window)
                || field.as_ref().is_some_and(secure)
            {
                return Proceed;
            }
            let mut stroke = Stroke::read(key);
            if stroke.name.is_empty() {
                return Proceed;
            }
            stroke.turn(true);
            stroke.repeat = !down.borrow_mut().insert(code);
            Heard::Press(event.clone(), owner, stroke)
        } else if down.borrow_mut().remove(&code) {
            Heard::Release(event.clone(), Stroke::read(key))
        } else {
            return Proceed;
        };
        let _ = send.unbounded_send(heard);
        Stop
    });
    // Intercept before the window's other controllers so they see a permitted key once.
    window.add_controller(keys.clone());
    let inside = groups.clone();
    let weak = window.downgrade();
    // A release must not overtake its press. Run GTK's default before offering the
    // next press to the worker so a field's edit reaches the app first.
    let task = glib::spawn_future_local(async move {
        // Tab and activation can move focus. Only a press GTK saw needs its release.
        let mut replayed = HashSet::new();
        while let Some(heard) = events.next().await {
            let (code, event) = match heard {
                Heard::Release(event, stroke) => {
                    let code = stroke.code;
                    let _ = input.send(Action::KeyUp(stroke));
                    if !replayed.remove(&code) {
                        continue;
                    }
                    (code, event)
                }
                Heard::Press(event, owner, stroke) => {
                    let code = stroke.code;
                    if !stroke.repeat {
                        replayed.remove(&code);
                    }
                    // An action around a toolbar or a grid hears its keys after the focus has moved.
                    let repeat = stroke.repeat;
                    let moves = |presses| {
                        let key = event.downcast_ref::<gdk::KeyEvent>()?;
                        let window = weak.upgrade()?;
                        let same = target().is_some_and(|(visit, ..)| visit == owner.0);
                        Some(
                            same && inside.press(
                                &window,
                                key.keyval(),
                                event.modifier_state(),
                                groups::By { presses, repeat },
                            ),
                        )
                    };
                    let moved = moves(false) == Some(true);
                    let Some((visit, node, _)) = target().filter(|at| moved || *at == owner) else {
                        continue;
                    };
                    let (answer, prevented) = oneshot::channel();
                    if input
                        .send(Action::Key(visit, node, stroke, answer))
                        .is_err()
                    {
                        break;
                    }
                    // The worker drops a press that no element can hear any more.
                    let Ok(prevented) = prevented.await else {
                        continue;
                    };
                    // A radio move presses a button, and an arrow can press a branch of a tree.
                    // Give the app a chance to cancel it.
                    if moved || prevented || target() != Some(owner) || moves(true) == Some(true) {
                        continue;
                    }
                    (code, event)
                }
            };
            if let Some(surface) = event.surface() {
                if event.event_type() == gdk::EventType::KeyPress {
                    replayed.insert(code);
                }
                replay.set(true);
                // GdkSurface::event takes a G_TYPE_POINTER borrowed for the signal.
                let pointer = event.as_ptr().cast::<std::ffi::c_void>();
                surface.emit_by_name::<bool>("event", &[&pointer]);
                replay.set(false);
            }
        }
    });
    Watch {
        keys,
        signals: Some([moved, active, unmapped]),
        task,
        visit,
        groups,
    }
}

pub(super) fn secure(widget: &Widget) -> bool {
    let purpose = widget
        .downcast_ref::<gtk4::Text>()
        .map(|f| f.input_purpose())
        .or_else(|| {
            widget
                .downcast_ref::<gtk4::TextView>()
                .map(|f| f.input_purpose())
        });
    purpose == Some(gtk4::InputPurpose::Password)
}

fn name(key: gdk::Key) -> Option<String> {
    use gdk::Key as K;
    let name = match key {
        K::Shift_L | K::Shift_R => "Shift",
        K::Control_L | K::Control_R => "Control",
        K::Alt_L | K::Alt_R => "Alt",
        K::Hyper_L | K::Hyper_R => "Hyper",
        K::Meta_L | K::Meta_R | K::Super_L | K::Super_R => "Meta",
        K::ISO_Level3_Shift => "AltGraph",
        K::Caps_Lock => "CapsLock",
        K::Num_Lock => "NumLock",
        K::Scroll_Lock => "ScrollLock",
        K::Escape => "Escape",
        K::Insert | K::KP_Insert => "Insert",
        K::Menu => "ContextMenu",
        _ if (K::F1..=K::F35).contains(&key) => return key.name().map(|s| s.to_string()),
        _ => return editing_name(key),
    };
    Some(name.into())
}

pub(super) fn editing_name(key: gdk::Key) -> Option<String> {
    use gdk::Key as K;
    let name = match key {
        K::Return | K::ISO_Enter | K::KP_Enter => "Enter",
        K::BackSpace => "Backspace",
        K::Delete | K::KP_Delete => "Delete",
        K::Tab | K::ISO_Left_Tab | K::KP_Tab => "Tab",
        K::Up | K::KP_Up => "ArrowUp",
        K::Down | K::KP_Down => "ArrowDown",
        K::Left | K::KP_Left => "ArrowLeft",
        K::Right | K::KP_Right => "ArrowRight",
        K::Home | K::KP_Home => "Home",
        K::End | K::KP_End => "End",
        K::Page_Up | K::KP_Page_Up => "PageUp",
        K::Page_Down | K::KP_Page_Down => "PageDown",
        _ => {
            return key
                .to_unicode()
                .filter(|c| !c.is_control())
                .map(|c| c.to_string())
        }
    };
    Some(name.into())
}

#[cfg(all(test, feature = "context-menus"))]
#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_tab_stop_and_its_editor_share_keys() {
    use layers::tests::{in_window, Hand};
    let source = include_str!("../../tests/desktop/keys.contract");
    let name = "keydown::a_tab_stop_and_its_editor_share_keys";
    in_window(name, contract::compile(source).unwrap(), async {
        let hand = Hand::opened("Before").await;
        hand.click("1", "Before").await;
        hand.focused("Before").await;
        hand.key("Tab").await;
        hand.focused("Mailbox").await;
        hand.key("j").await;
        hand.shows("Keys j").await;
        hand.key("Page_Down").await;
        hand.shows("Keys jP").await;
        hand.focused("Mailbox").await;
        hand.click("1", "seed").await;
        hand.focused("seed").await;
        hand.click("1", "Mailbox").await;
        hand.focused("Mailbox").await;
        hand.key("Tab").await;
        hand.focused("seed").await;
        hand.key("End").await;
        hand.key("ctrl+a").await;
        hand.key("j").await;
        hand.shows("Keys jPj").await;
        hand.key("x").await;
        hand.shows("Draft x").await;
        hand.shows("Keys jPj").await;
        hand.0.close();
    });
}

#[cfg(all(test, feature = "context-menus"))]
mod tests {
    use super::*;
    use layers::tests::{in_app, in_window, Hand};
    const PAGE: &str = r#"component App:
  state keys = ""
  action key(k: string):
    if k == "Enter":
      preventDefault()
    keys = keys + k
  action saved:
    keys = keys + "!"
  action open:
    showModal("card")
  action card(k: string):
    keys = keys + "dialog" + k
  view:
    column keydown=key:
      button "Open" press=open width=120 height=32
      button "More" popovertarget="menu" width=120 height=32
      button "Save" press=saved -exact-menu="file" aria-keyshortcuts="Control+S" width=120 height=32
      column id="menu" popover="auto" role="menu" position="absolute":
        button "Inside" press=saved role="menuitem" popovertarget="menu" popovertargetaction="hide"
      text `Log ${keys}`
      dialog id="card" keydown=card aria-label="Card" width=200:
        text `Card ${keys}`
"#;

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn a_dialog_without_focus_gets_the_same_empty_target_on_release() {
        let name = "keydown::tests::a_dialog_without_focus_gets_the_same_empty_target_on_release";
        let source = r#"component App:
  state log = "Keys"
  action open:
    showModal("ask")
  action hear(at: string, k: string, e: KeyboardEvent):
    log = `${log} ${at}[${e.target}]`
  view:
    column:
      button "Open" press=open width=120 height=32
      dialog id="ask" aria-label="Ask" keydown=hear("down") keyup=hear("up") width=260:
        text log
"#;
        in_window(name, contract::compile(source).unwrap(), async {
            let hand = Hand::opened("Open").await;
            hand.click("1", "Open").await;
            hand.shows("Keys").await;
            gtk4::prelude::GtkWindowExt::set_focus(&hand.0, None::<&Widget>);
            hand.key("j").await;
            hand.shows("Keys down[] up[]").await;
            hand.0.close();
        });
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn a_dialog_and_a_menu_take_keys_from_the_page() {
        let name = "keydown::tests::a_dialog_and_a_menu_take_keys_from_the_page";
        in_window(name, contract::compile(PAGE).unwrap(), async {
            let hand = Hand::opened("Open").await;
            gtk4::prelude::GtkWindowExt::set_focus(&hand.0, None::<&Widget>);
            hand.key("j").await;
            hand.shows("Log j").await;
            hand.click("1", "Open").await;
            hand.shows("Card j").await;
            hand.key("k").await;
            hand.shows("Card jdialogk").await;
            hand.key("Escape").await;
            hand.shows("Log jdialogkdialogEscape").await;
            hand.focused("Open").await;
            hand.key("ctrl+s").await;
            hand.shows("Log jdialogkdialogEscapeControls!").await;
            hand.click("1", "More").await;
            hand.focused("Inside").await;
            hand.key("Return").await;
            hand.shows("Log jdialogkdialogEscapeControls!!").await;
            hand.focused("More").await;
            hand.0.close();
        });
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn a_release_stays_on_the_page_that_heard_the_press() {
        let name = "keydown::tests::a_release_stays_on_the_page_that_heard_the_press";
        let source = r#"routes nav:
  home "/":
    next "/next"
component App:
  state log = "Keys"
  action press(k: string):
    if k == "a":
      nav = push(nav, "/next")
  action release(k: string):
    log = log + k
  view:
    main navigationBack="back" keydown=press keyup=release width="100%" height="100%":
      for entry in stack(nav) key=entry.id:
        column navigationKey=`${entry.id}` navigationBar="none" position="absolute" inset=0:
          text entry.name
          text log
"#;
        in_window(name, contract::compile(source).unwrap(), async {
            let hand = Hand::opened("home").await;
            gtk4::prelude::GtkWindowExt::set_focus(&hand.0, None::<&Widget>);
            hand.run(&["keydown", "a"]).await;
            hand.shows("next").await;
            hand.run(&["keyup", "a"]).await;
            hand.key("b").await;
            hand.shows("Keysb").await;
            hand.0.close();
        });
    }

    const HOLDS: &str = r#"component App:
  state log = "Log"
  state repeats = ""
  state caps = false
  state draft = ""
  action write(value: string):
    draft = value
  action hear(at: string, k: string, e: KeyboardEvent):
    if k == "CapsLock":
      caps = e.getModifierState("CapsLock")
    else:
      if e.repeat:
        repeats = at
      else:
        log = `${log} ${at}:${k}${e.shiftKey ? "+shift" : ""}${e.altKey ? "+alt" : ""}${e.getModifierState("CapsLock") ? "+caps" : ""}`
  action first(k: string, e: KeyboardEvent):
    if !e.repeat && k != "CapsLock":
      log = `${log} in:${k}`
    if k == "x":
      preventDefault()
  action clear:
    log = "Log"
  view:
    column keycapture=first keydown=hear("page") keyup=hear("PAGE"):
      input aria-label="Draft" value=draft input=write keydown=hear("field") keyup=hear("FIELD") width=200 height=32
      button "Other" keydown=hear("other") keyup=hear("OTHER") width=120 height=32
      button "Clear" press=clear width=120 height=32
      text log
      text `Draft ${draft}`
      text `Repeats ${repeats}`
      text (caps ? "Locked" : "Unlocked")
"#;

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn the_element_that_heard_a_press_hears_its_release_once() {
        use layers::tests::xdotool;
        let name = "keydown::tests::the_element_that_heard_a_press_hears_its_release_once";
        in_window(name, contract::compile(HOLDS).unwrap(), async {
            let hand = Hand::opened("Other").await;
            let other = layers::tests::labelled(hand.0.upcast_ref(), "Other").unwrap();
            let other = other.parent().unwrap();
            fn field(widget: &Widget) -> Option<Widget> {
                let mut inside = std::iter::successors(widget.first_child(), |w| w.next_sibling());
                match widget.is::<gtk4::Text>() {
                    true => Some(widget.clone()),
                    false => inside.find_map(|w| field(&w)),
                }
            }
            let field = field(hand.0.upcast_ref()).unwrap();
            // Each step starts with an empty log and the focus in the field.
            let start = async || {
                hand.click("1", "Clear").await;
                hand.shows("Log").await;
                assert!(field.grab_focus());
            };

            start().await;
            hand.key("a").await;
            hand.shows("Log in:a field:a page:a FIELD:a PAGE:a").await;
            hand.shows("Draft a").await;
            hand.key("x").await;
            hand.shows("Log in:a field:a page:a FIELD:a PAGE:a in:x field:x page:x FIELD:x PAGE:x")
                .await;
            hand.shows("Draft a").await;

            // The focus moves while the key is down. A key sent to the window does not repeat.
            start().await;
            hand.run(&["keydown", "b"]).await;
            hand.shows("Log in:b field:b page:b").await;
            assert!(other.grab_focus());
            hand.run(&["keyup", "b"]).await;
            hand.shows("Log in:b field:b page:b FIELD:b PAGE:b").await;

            // The X server repeats this key until it comes up.
            start().await;
            xdotool(&["keydown", "c"]).await;
            hand.shows("Repeats page").await;
            hand.shows("Log in:c field:c page:c").await;
            // The field hears the release when a repeat goes to another element.
            assert!(other.grab_focus());
            hand.shows("Log in:c field:c page:c FIELD:c PAGE:c").await;
            xdotool(&["keyup", "c"]).await;
            hand.shows("Log in:c field:c page:c FIELD:c PAGE:c OTHER:c PAGE:c")
                .await;

            // A modifier counts itself while it is down, and Alt keeps its name with Shift.
            start().await;
            xdotool(&["keydown", "shift", "keydown", "alt"]).await;
            xdotool(&["keyup", "alt", "keyup", "shift"]).await;
            hand.shows(concat!(
                "Log in:Shift field:Shift+shift page:Shift+shift",
                " in:Alt field:Alt+shift+alt page:Alt+shift+alt",
                " FIELD:Alt+shift PAGE:Alt+shift FIELD:Shift PAGE:Shift"
            ))
            .await;

            start().await;
            xdotool(&[
                "keydown", "Shift_L", "keydown", "Shift_R", "keyup", "Shift_L", "keyup", "Shift_R",
            ])
            .await;
            hand.shows(concat!(
                "Log in:Shift field:Shift+shift page:Shift+shift",
                " in:Shift field:Shift+shift page:Shift+shift",
                " FIELD:Shift+shift PAGE:Shift+shift FIELD:Shift PAGE:Shift"
            ))
            .await;

            // The window loses focus after Caps Lock changes while Alt is down.
            start().await;
            let elsewhere = Window::builder().title("Elsewhere").build();
            elsewhere.present();
            xdotool(&["search", "--sync", "--onlyvisible", "--name", "Elsewhere"]).await;
            hand.run(&["windowfocus", "--sync", "%1"]).await;
            hand.eventually(|window| window.is_active()).await;
            assert!(field.grab_focus());
            xdotool(&["keydown", "alt"]).await;
            let held = "Log in:Alt field:Alt+alt page:Alt+alt";
            hand.shows(held).await;
            xdotool(&["key", "Caps_Lock"]).await;
            hand.shows("Locked").await;
            let away = [
                "search",
                "--name",
                "Elsewhere",
                "windowfocus",
                "--sync",
                "%1",
            ];
            xdotool(&away).await;
            hand.shows(&format!("{held} FIELD:Alt+caps PAGE:Alt+caps"))
                .await;
            xdotool(&["key", "Caps_Lock"]).await;
            hand.run(&["windowfocus", "--sync", "%1"]).await;
            hand.eventually(|window| window.is_active()).await;
            xdotool(&["keyup", "alt"]).await;
            hand.key("d").await;
            hand.shows(&format!(
                "{held} FIELD:Alt+caps PAGE:Alt+caps in:d field:d page:d FIELD:d PAGE:d"
            ))
            .await;
            elsewhere.destroy();
            hand.0.close();
        });
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn a_dialog_follows_a_modifier_that_is_held() {
        use layers::tests::xdotool;
        let source = r#"component Picker:
  state copying = false
  action open(e: MouseEvent):
    copying = e.altKey
    showModal("picker")
  action hold(key: string, e: KeyboardEvent):
    copying = e.altKey
  view:
    column gap=8:
      button "Send to deck" press=open
      dialog id="picker" aria-label="Choose a deck":
        column keydown=hold keyup=hold:
          button (copying ? "Copy to deck" : "Move to deck")
"#;
        let name = "keydown::tests::a_dialog_follows_a_modifier_that_is_held";
        in_window(name, contract::compile(source).unwrap(), async {
            let hand = Hand::opened("Send to deck").await;
            hand.click("1", "Send to deck").await;
            hand.shows("Move to deck").await;
            xdotool(&["keydown", "alt"]).await;
            hand.shows("Copy to deck").await;
            xdotool(&["keyup", "alt"]).await;
            hand.shows("Move to deck").await;
            hand.0.close();
        });
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn a_dialog_that_a_menu_item_opens_takes_the_focus() {
        let source = r#"component App:
  action ask:
    showModal("card")
  view:
    column position="relative":
      button "More" popovertarget="menu" width=120 height=32
      column id="menu" popover="auto" role="menu" position="absolute":
        button "Rename" press=ask role="menuitem" popovertarget="menu" popovertargetaction="hide"
      dialog id="card" aria-label="Card" width=200:
        input value="Draft" aria-label="Name" height=30
"#;
        let name = "keydown::tests::a_dialog_that_a_menu_item_opens_takes_the_focus";
        in_window(name, contract::compile(source).unwrap(), async {
            let hand = Hand::opened("More").await;
            hand.click("1", "More").await;
            hand.focused("Rename").await;
            hand.key("Return").await;
            hand.focused("Draft").await;
            hand.0.close();
        });
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn a_menu_in_a_hidden_box_leaves_the_keys_to_the_page() {
        let source = r#"component App:
  state keys = ""
  action key(k: string):
    keys = keys + k
  view:
    column keydown=key:
      button "More" popovertarget="menu" width=120 height=32
      column visibility="hidden" position="relative":
        column id="menu" popover="auto" role="menu" position="absolute":
          button "Inside" role="menuitem" width=100 height=32
      text `Log ${keys}`
"#;
        /// Whether the window has the menu, also when it does not show.
        fn has_menu(widget: &Widget) -> bool {
            let mut inside = std::iter::successors(widget.first_child(), |w| w.next_sibling());
            widget.accessible_role() == gtk4::AccessibleRole::Menu || inside.any(|w| has_menu(&w))
        }
        let name = "keydown::tests::a_menu_in_a_hidden_box_leaves_the_keys_to_the_page";
        in_app(
            name,
            contract::compile(source).unwrap(),
            async {
                let hand = Hand::opened("More").await;
                hand.click("1", "More").await;
                let turned = async |open: bool| {
                    for _ in 0..250 {
                        if has_menu(hand.0.upcast_ref()) == open {
                            return;
                        }
                        glib::timeout_future(std::time::Duration::from_millis(20)).await;
                    }
                    panic!("the menu is not {}", if open { "open" } else { "closed" });
                };
                turned(true).await;
                hand.focused("More").await;
                hand.key("j").await;
                hand.shows("Log j").await;
                hand.key("Down").await;
                hand.shows("Log jArrowDown").await;
                turned(true).await;
                hand.key("Escape").await;
                hand.shows("Log jArrowDownEscape").await;
                turned(false).await;
                hand.0.close();
            },
            |app, plan| start::show::<true, ()>(app, plan, LaunchUrl::default(), false, |_| Ok(())),
        );
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn enter_releases_in_the_dialog_it_opens() {
        let name = "keydown::tests::enter_releases_in_the_dialog_it_opens";
        let page = PAGE.replace(r#"k == "Enter""#, r#"k == "j""#).replace(
            "        text `Card",
            "        button \"Done\" width=100 height=32\n        text `Card",
        );
        in_window(name, contract::compile(&page).unwrap(), async {
            let hand = Hand::opened("Open").await;
            let open = layers::tests::labelled(hand.0.upcast_ref(), "Open").unwrap();
            assert!(open.parent().unwrap().grab_focus());
            let releases = Rc::new(Cell::new(0));
            let seen = releases.clone();
            let capture = gtk4::EventControllerLegacy::new();
            capture.set_propagation_phase(gtk4::PropagationPhase::Capture);
            capture.connect_event(move |_, event| {
                if event.event_type() == gdk::EventType::KeyRelease
                    && event
                        .downcast_ref::<gdk::KeyEvent>()
                        .is_some_and(|key| key.keyval() == gdk::Key::Return)
                {
                    seen.set(seen.get() + 1);
                }
                Proceed
            });
            hand.0.child().unwrap().add_controller(capture);
            hand.run(&["keydown", "Return"]).await;
            hand.shows("Card Enter").await;
            hand.focused("Done").await;
            hand.run(&["keyup", "Return"]).await;
            hand.key("k").await;
            hand.shows("Card Enterdialogk").await;
            assert_eq!(releases.get(), 1);
            hand.0.close();
        });
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn tab_visits_a_view_beside_a_reorder_handle() {
        let source = r#"component App:
  state rows = ["a", "b"]
  action move(key: string, before: string?):
    rows = [key]
  view:
    column:
      button "Before" width=120 height=32
      column tabindex=0:
        text "Mailbox"
      button "After" width=120 height=32
      list id="rows" virtualized=true reorderdrop=move height=100 estimated-item-height=44:
        for n in rows key=n:
          row height=44:
            box reorderFor="rows" width=44 height=44 touch-action="none" aria-label="Move"
            text n
"#;
        let name = "keydown::tests::tab_visits_a_view_beside_a_reorder_handle";
        in_app(
            name,
            contract::compile(source).unwrap(),
            async {
                let hand = Hand::opened("Before").await;
                hand.click("1", "Before").await;
                hand.focused("Before").await;
                hand.key("Tab").await;
                hand.focused("Mailbox").await;
                hand.key("Tab").await;
                hand.focused("After").await;
                hand.key("shift+Tab").await;
                hand.focused("Mailbox").await;
                hand.0.close();
            },
            |app, plan| start::show::<true, ()>(app, plan, LaunchUrl::default(), false, |_| Ok(())),
        );
    }
}

#[cfg(test)]
#[test]
fn names_follow_the_logical_key() {
    use gdk::Key as K;
    let cases = [
        (K::ISO_Enter, "Enter"),
        (K::KP_Tab, "Tab"),
        (K::Shift_L, "Shift"),
        (K::Control_R, "Control"),
        (K::Alt_L, "Alt"),
        (K::Super_R, "Meta"),
        (K::Meta_L, "Meta"),
        (K::Hyper_R, "Hyper"),
        (K::ISO_Level3_Shift, "AltGraph"),
        (K::Caps_Lock, "CapsLock"),
        (K::Num_Lock, "NumLock"),
        (K::Scroll_Lock, "ScrollLock"),
    ];
    let names = cases.map(|(key, _)| name(key).unwrap_or_default());
    assert_eq!(names, cases.map(|(_, expected)| expected));
}
