//! GTK projects the worker's menu stack into the window overlay. Native
//! scroll offsets are known only after GTK allocates each anchor.
#[cfg(feature = "popover-commands")]
use super::popover_commands::{self as commanded, Asked};
use super::*;
#[cfg(feature = "context-menus")]
use crate::host::shortcut::Ask;
use exact_core_engine::terminal_menus::{Binding, Occurrence};
#[cfg(feature = "context-menus")]
use exact_engine_api::{MenuRequest, PointerType};

/// Whether this window shows a popover as a panel. Admission refuses one elsewhere.
pub(super) const PANELS: bool = cfg!(feature = "context-menus");

/// A popover that is neither a menu nor a hint. Its controls keep their own keys.
#[derive(Clone, Copy)]
struct Panel {
    /// Only a command closes it, or the loss of its anchor.
    manual: bool,
    /// It stands beside the box that `position-anchor` names, and nowhere else.
    anchored: bool,
}

impl Panel {
    fn read(companion: &exact_core_engine::TerminalCompanion, root: u32) -> Option<Self> {
        if !PANELS {
            return None;
        }
        let panel = companion.panel(root)?;
        Some(Self {
            manual: panel.manual,
            anchored: companion.anchored(root),
        })
    }
}

#[derive(Clone, PartialEq)]
pub(super) struct Command {
    binding: Binding,
    serial: u64,
    panel: bool,
}

impl Command {
    pub fn opens(&self) -> bool {
        !self.binding.hide
    }

    /// Whether it opens a menu, which a screen reader announces before the press.
    pub fn opens_menu(&self) -> bool {
        self.opens() && !self.panel
    }

    pub fn read(surface: &backend::Surface<'_>, node: u32) -> Option<Box<Self>> {
        let scene = surface.view.snapshot;
        let open = surface.view.menus.map_or(&[][..], |m| &m.stack);
        let binding = surface
            .view
            .companion
            .menu_binding(scene, node, open, |n| surface.nav.covered(scene, n))?;
        // An outside click can dismiss one menu and open its sibling.
        // Only an item inside a menu depends on that stack's lifetime.
        let panel = |root| Panel::read(surface.view.companion, root).is_some();
        let serial = if binding.parent.is_some_and(|root| !panel(root)) {
            surface.view.menus?.serial
        } else {
            0
        };
        // A new caption keeps the button's widget and the presses that are on their way.
        let binding = binding.unnamed();
        let panel = panel(binding.root.node);
        Some(Box::new(Self {
            binding,
            serial,
            panel,
        }))
    }
}

#[derive(Default)]
pub(super) struct Stack {
    active: u64,
    serial: u64,
    bindings: Vec<Binding>,
    /// The boxes that the menus of `bindings` name.
    anchors: Vec<Option<Target>>,
    /// The buttons whose `popovertarget` is each of `bindings`, and whether each can open it.
    buttons: Vec<Vec<(Target, bool)>>,
    /// Which of `bindings` are panels.
    #[cfg(feature = "context-menus")]
    panels: Vec<Option<Panel>>,
    /// How each of `bindings` was asked for.
    #[cfg(feature = "popover-commands")]
    asked: Vec<Asked>,
    hint: Option<Binding>,
}

/// Whether `list` has the popover of `one`, which an action moved to another source.
fn moved(list: &[Binding], one: &Binding) -> bool {
    #[cfg(feature = "popover-commands")]
    return commanded::moved(list, one);
    #[cfg(not(feature = "popover-commands"))]
    {
        let _ = (list, one);
        false
    }
}

impl Stack {
    fn panel(&self, i: usize) -> Option<Panel> {
        #[cfg(feature = "context-menus")]
        let panel = self.panels.get(i).copied()?;
        #[cfg(not(feature = "context-menus"))]
        let panel = (i, None).1;
        panel
    }

    /// Whether this popover stands in the middle of the window.
    fn centred(&self, i: usize) -> bool {
        #[cfg(feature = "popover-commands")]
        return self.asked[i].centred;
        #[cfg(not(feature = "popover-commands"))]
        {
            let _ = i;
            false
        }
    }

    /// The controls on which a press leaves this popover to what the press does.
    fn keeps(&self, i: usize) -> impl Iterator<Item = Target> + '_ {
        #[cfg(feature = "popover-commands")]
        let by = self.asked[i].by;
        #[cfg(not(feature = "popover-commands"))]
        let by = None;
        self.buttons[i].iter().map(|b| b.0).chain(by)
    }

    fn target(&self, of: Occurrence) -> Target {
        Target {
            visit: self.active,
            node: of.node,
            generation: of.generation,
        }
    }

    #[cfg(test)]
    pub fn shown(&self) -> (u64, u64) {
        (self.active, self.serial)
    }

    /// Whether this control is the root of the open hint.
    pub fn is_hint(&self, target: Target) -> bool {
        let root = self.hint.as_ref().map(|h| h.root);
        root.is_some_and(|r| (r.node, r.generation) == (target.node, target.generation))
    }

    pub fn read(surface: &backend::Surface<'_>, active: u64) -> Self {
        let Some(menus) = surface.view.menus else {
            return Self::default();
        };
        let anchor = |b: &Binding| {
            let node = surface.view.companion.anchor(b.root.node)?;
            Some(Target {
                visit: active,
                node,
                generation: surface.view.snapshot.item(node)?.node.generation,
            })
        };
        let (companion, scene) = (surface.view.companion, surface.view.snapshot);
        let buttons = |b: &Binding| {
            let covered = |n| surface.nav.covered(scene, n);
            let names = |n| companion.names_popover(scene, n, b, &menus.stack, covered);
            let named = companion.nodes.iter().filter(|(&node, _)| names(node));
            let named = named.filter_map(|(&node, meta)| {
                let generation = scene.item(node)?.node.generation;
                let target = Target {
                    visit: active,
                    node,
                    generation,
                };
                Some((target, !meta.popover.as_ref()?.hide))
            });
            named.collect()
        };
        Self {
            active,
            serial: menus.serial,
            buttons: menus.stack.iter().map(buttons).collect(),
            anchors: menus.stack.iter().map(anchor).collect(),
            #[cfg(feature = "context-menus")]
            panels: {
                let panel = |b: &Binding| Panel::read(surface.view.companion, b.root.node);
                menus.stack.iter().map(panel).collect()
            },
            #[cfg(feature = "popover-commands")]
            asked: {
                let asked = |b| Asked::read(surface, active, b);
                menus.stack.iter().map(asked).collect()
            },
            bindings: menus.stack.clone(),
            hint: menus.hint.as_deref().cloned(),
        }
    }
}

/// Each open panel, after its opener.
pub(super) fn panels(surface: &backend::Surface<'_>) -> Vec<(u32, u32)> {
    if !PANELS {
        return Vec::new();
    }
    let open = surface.view.menus.map_or(&[][..], |m| &m.stack);
    let panels = open.iter().filter(|b| {
        let panel = Panel::read(surface.view.companion, b.root.node);
        // A popover without an opener keeps its place in the page.
        panel.is_some() && (cfg!(not(feature = "popover-commands")) || b.opener != b.root)
    });
    panels.map(|b| (b.opener.node, b.root.node)).collect()
}

/// Whether an element handles a pointer event.
pub(super) fn hears_pointer(meta: &exact_core_engine::TerminalNodeMeta) -> bool {
    #[cfg(feature = "commands")]
    return meta.pointer.any();
    #[cfg(not(feature = "commands"))]
    {
        let _ = meta;
        false
    }
}

/// Whether an element hears a press before the elements in it.
pub(super) fn captures(meta: &exact_core_engine::TerminalNodeMeta) -> bool {
    #[cfg(feature = "commands")]
    return meta.pointer.captures;
    #[cfg(not(feature = "commands"))]
    {
        let _ = meta;
        false
    }
}

/// Whether the `hover` action of an element takes a `PointerEvent`.
pub(super) fn crosses(meta: &exact_core_engine::TerminalNodeMeta) -> bool {
    #[cfg(feature = "commands")]
    return meta.pointer.crosses;
    #[cfg(not(feature = "commands"))]
    {
        let _ = meta;
        false
    }
}

/// Whether an element answers a secondary click.
pub(super) fn asks_context(meta: &exact_core_engine::TerminalNodeMeta) -> bool {
    #[cfg(feature = "context-menus")]
    return meta.pointer.menu || meta.context_popover.is_some();
    #[cfg(not(feature = "context-menus"))]
    {
        let _ = meta;
        false
    }
}

#[cfg(feature = "context-menus")]
const CONTEXT: &str = "context";

/// Hear what asks for the context menu of an element, or of the one around a fixed box.
#[cfg(feature = "context-menus")]
pub(super) fn watch_menus(widget: &Widget, target: Target, c: &Control, tx: &Sender<Action>) {
    let asks = asks_context(&c.meta);
    if asks {
        watch_context(widget, target, Some(widget), c.kind == Kind::Field, tx);
    }
    if let Some(owner) = c.around.as_ref().and_then(|around| around.context) {
        native::name_around(widget, owner);
        if !asks {
            watch_context(widget, owner, None, false, tx);
        }
    }
}

/// Ask for the context menu of `target` on a right click or a held finger over `widget`, and on the
/// Menu key and Shift+F10 in it. It hears them before GTK's labels, which would open a menu of their
/// own. `shown` is the widget of the target, or `None` for a fixed box that it does not hold.
#[cfg(feature = "context-menus")]
pub(super) fn watch_context(
    widget: &Widget,
    target: Target,
    shown: Option<&Widget>,
    field: bool,
    tx: &Sender<Action>,
) {
    let named = |w: &Widget, name: &str| {
        let all = w.observe_controllers();
        let mut all = all.iter::<glib::Object>().flatten();
        all.any(|c| {
            let c = c.downcast_ref::<gtk4::EventController>();
            c.and_then(|c| c.name()).as_deref() == Some(name)
        })
    };
    // The closest element that asks answers. A field inside it keeps its edit menu.
    let owns = move |owner: &Widget, from: Option<Widget>| {
        let edits = |w: &Widget| !field && (w.is::<gtk4::Text>() || w.is::<gtk4::TextView>());
        let mut path = std::iter::successors(from, |w| w.parent());
        let found = path.find(|w| w == owner || edits(w) || named(w, CONTEXT));
        found.as_ref() == Some(owner)
    };
    let watch = |controller: &gtk4::EventController| {
        controller.set_name(Some(CONTEXT));
        controller.set_propagation_phase(gtk4::PropagationPhase::Capture);
        widget.add_controller(controller.clone());
    };
    let shown = shown.map(|w| w.downgrade());
    let of = |widget: &Widget, target| native::named(widget.root()?.upcast_ref(), target);
    let shown = Rc::new(move |widget: &Widget| match &shown {
        Some(shown) => shown.upgrade(),
        None => of(widget, target),
    });
    let tx = tx.clone();
    let holds = shown.clone();
    let send = Rc::new(move |widget: &Widget, anchor, request, text| {
        let shown = holds(widget);
        let corner = |w: &Widget| native::aim::bounds(w).map(|b| [b.x(), b.y()]);
        let own = shown.iter().filter_map(|w| Some((target.node, corner(w)?)));
        let out = |w: &Widget| {
            let owner = native::around(w).and_then(|owner| of(w, owner));
            owner.or_else(|| w.parent())
        };
        let around = std::iter::successors(shown.as_ref().and_then(out), out);
        let around = around.filter_map(|w| Some((native::node(&w)?.0, corner(&w)?)));
        let ask = Ask {
            anchor,
            request,
            corners: own.chain(around).collect(),
        };
        let _ = tx.send(Action::Context(target, Box::new(ask), text));
    });
    let sends = send.clone();
    let press = Rc::new(
        move |gesture: &gtk4::Gesture, event: &gdk::Event, x, y, pointer| {
            let widget = gesture.widget()?;
            let window = widget.root().and_downcast::<Window>()?;
            let point = graphene::Point::new(x as f32, y as f32);
            let at = widget.compute_point(&window, &point)?;
            let client = widget.compute_point(&native::aim::viewport(&window)?, &point)?;
            let picked = widget.pick(x, y, gtk4::PickFlags::DEFAULT);
            if !owns(&widget, picked.clone()) {
                return None;
            }
            let touch = pointer == PointerType::Touch;
            let hit = picked?;
            // As on Android, a gesture around the menu keeps the finger too.
            let mut path = std::iter::successors(Some(hit.clone()), |w| w.parent());
            if touch && path.any(|w| named(&w, gesture::HOLDS)) {
                return None;
            }
            gesture::claim(gesture, &hit);
            let label = hit.downcast::<Label>().ok();
            let text = label.filter(|l| l.is_selectable()).map(|label| {
                let (answer, free) = futures_channel::oneshot::channel();
                let place = widget.compute_point(&label, &point).unwrap_or(point);
                let label = label.downgrade();
                glib::spawn_future_local(async move {
                    let free = free.await.unwrap_or(false);
                    if let Some(label) = label.upgrade().filter(|l| free && l.is_mapped()) {
                        open_text_menu(&label, place);
                    }
                });
                answer
            });
            let mask = event.modifier_state();
            let mut release = native::aim::held(mask).release([client.x(), client.y()], None, 1);
            release.modifiers |= native::aim::locks(event.seat());
            let request = MenuRequest {
                at: release,
                pointer,
                // GDK gives the buttons that were down before this press.
                buttons: if touch {
                    0
                } else {
                    native::aim::buttons(mask) | 2
                },
                focus: None,
            };
            let anchor = [at.x().round() as i32, at.y().round() as i32, 0, 0];
            sends(&widget, anchor, request, text);
            Some(())
        },
    );
    let click = gtk4::GestureClick::new();
    click.set_button(gdk::BUTTON_SECONDARY);
    let clicked = press.clone();
    click.connect_pressed(move |click, _, x, y| {
        if let Some(event) = click.current_event() {
            let pointer = native::aim::pointer(&event);
            clicked(click.upcast_ref(), &event, x, y, pointer);
        }
    });
    watch(click.upcast_ref());
    let hold = gtk4::GestureLongPress::new();
    hold.set_touch_only(true);
    hold.connect_pressed(move |hold, x, y| {
        if let Some(event) = hold.last_event(hold.current_sequence().as_ref()) {
            press(hold.upcast_ref(), &event, x, y, PointerType::Touch);
        }
    });
    watch(hold.upcast_ref());
    let keys = gtk4::EventControllerKey::new();
    keys.connect_key_pressed(move |keys, key, _, mods| {
        let held = mods & gtk4::accelerator_get_default_mod_mask();
        let asks = key == gdk::Key::Menu && held.is_empty()
            || key == gdk::Key::F10 && held == gdk::ModifierType::SHIFT_MASK;
        let asked = asks.then(|| {
            let owner = keys.widget()?;
            let window = owner.root().and_downcast::<Window>()?;
            let focus = gtk4::prelude::GtkWindowExt::focus(&window)?;
            if !owns(&owner, Some(focus.clone())) {
                return None;
            }
            // A field is inside the widget of its element.
            let mut around = std::iter::successors(Some(focus.clone()), |w| w.parent());
            let (node, named) = around.find_map(|w| Some((native::node(&w)?.0, w)))?;
            // The frame of a dialog has its name and more around the element.
            let shown = match node == target.node {
                true => shown(&owner)?,
                false => named,
            };
            // A control that is scrolled away keeps its menu.
            let visible = native::aim::viewport(&window).and_then(|page| visible(&shown, &page));
            let middle = visible.or_else(|| native::aim::bounds(&shown))?.center();
            // A browser reports no modifier for Shift+F10 either.
            let mut at = crate::Held::NONE.release([middle.x(), middle.y()], None, 1);
            at.modifiers = native::aim::locks(WidgetExt::display(&owner).default_seat());
            let request = MenuRequest {
                at,
                pointer: PointerType::Mouse,
                buttons: 0,
                focus: Some(node),
            };
            send(&owner, bounds(&focus, &window)?, request, None);
            Some(())
        });
        match asked.flatten() {
            Some(()) => glib::Propagation::Stop,
            None => glib::Propagation::Proceed,
        }
    });
    watch(keys.upcast_ref());
}

/// Open the menu that GTK gives a selectable label, at a place in the label. GTK's own
/// action opens it where the selection is.
#[cfg(feature = "context-menus")]
fn open_text_menu(label: &Label, place: graphene::Point) {
    let _ = label.activate_action("menu.popup", None);
    let mut parts = std::iter::successors(label.first_child(), |w| w.next_sibling());
    if let Some(menu) = parts.find_map(|w| w.downcast::<gtk4::PopoverMenu>().ok()) {
        let (x, y) = (place.x() as i32, place.y() as i32);
        menu.set_pointing_to(Some(&gdk::Rectangle::new(x, y, 1, 1)));
    }
}

pub(in crate::desktop) fn bounds(widget: &Widget, within: &impl IsA<Widget>) -> Option<[i32; 4]> {
    let b = widget.compute_bounds(within)?;
    Some([b.x(), b.y(), b.width(), b.height()].map(|v| v.round() as i32))
}

/// The part of `widget` in `root` that every port around it shows.
fn visible(widget: &Widget, root: &Widget) -> Option<graphene::Rect> {
    let around = std::iter::successors(widget.parent(), |w| w.parent()).take_while(|w| w != root);
    let ports = around.filter(|w| w.overflow() == gtk4::Overflow::Hidden);
    let mut shown = widget.compute_bounds(root)?;
    for port in ports.chain([root.clone()]) {
        shown = shown.intersection(&port.compute_bounds(root)?)?;
    }
    (widget.is_mapped() && shown.area() > 0.).then_some(shown)
}

/// Where `widget` lies in `root`, while some of it shows in every port around it.
fn showing(widget: &Widget, root: &Widget) -> Option<[i32; 4]> {
    visible(widget, root).and_then(|_| bounds(widget, root))
}

/// Give the focus back without scrolling, because the control can be out of view on purpose.
pub(super) fn refocus_in_place(widget: &Widget) {
    if !PANELS {
        return refocus(widget);
    }
    let around = std::iter::successors(widget.parent(), |w| w.parent());
    let ports = around.filter_map(|w| w.downcast::<gtk4::Viewport>().ok());
    let ports: Vec<_> = ports.filter(|p| p.is_scroll_to_focus()).collect();
    ports.iter().for_each(|p| p.set_scroll_to_focus(false));
    refocus(widget);
    ports.iter().for_each(|p| p.set_scroll_to_focus(true));
}

/// Give the focus back, with the caret where it was in a field.
pub(super) fn refocus(widget: &Widget) {
    match widget.downcast_ref::<gtk4::Text>() {
        Some(field) => field.grab_focus_without_selecting(),
        None => widget.grab_focus(),
    };
}

struct Layer {
    /// A layer that `display` hides has no widget. It stays in the stack.
    root: Option<Widget>,
    /// A context menu belongs to a place in the window, not to a button.
    opener: Option<Widget>,
    /// The box that stands in for the opener's place.
    anchor: Option<Widget>,
    items: Vec<(Widget, bool)>,
    /// What the panel stood beside when it was placed.
    at: Cell<Option<[i32; 4]>>,
    /// The controls that open or close it.
    keeps: Vec<Widget>,
    /// What had the focus before an action opened the popover.
    #[cfg(feature = "popover-commands")]
    before: Option<glib::WeakRef<Widget>>,
}

impl Layer {
    fn holds(&self, widget: &Widget) -> bool {
        let root = self.root.as_ref();
        root.is_some_and(|root| widget == root || widget.is_ancestor(root))
    }

    /// Whether a press on `hit` is on a control that opens or closes this popover.
    fn answers(&self, hit: &Widget) -> bool {
        let mut keeps = self.keeps.iter();
        keeps.any(|w| hit == w || hit.is_ancestor(w))
    }

    /// The items that no `visibility` hides now.
    fn shown(&self) -> impl Iterator<Item = &(Widget, bool)> {
        self.items.iter().filter(|(w, _)| !native::concealed(w))
    }
}

/// Where a press began. Its release can close what the whole press was outside of.
struct LightPress {
    holder: forms::Holder,
    at: (f64, f64),
    /// The automatic popover that it began in, or on whose button.
    on: Option<Occurrence>,
    /// The popovers that were open.
    open: Vec<Occurrence>,
}

#[derive(Default)]
struct Shown {
    stack: Stack,
    layers: Vec<Layer>,
    press: Option<LightPress>,
    outside: bool,
    /// What had the focus before a context menu.
    back: Option<glib::WeakRef<Widget>>,
    /// The layer that has the focus, while a frame changes the widgets.
    held: Option<usize>,
}

impl Shown {
    fn panel(&self, i: usize) -> Option<Panel> {
        self.stack.panel(i)
    }

    /// The layer in front that Escape closes. A `manual` panel stays.
    fn front(&self) -> Option<usize> {
        (0..self.layers.len())
            .rfind(|&i| self.layers[i].root.is_some() && !self.panel(i).is_some_and(|p| p.manual))
    }

    /// The menu in front that takes the keys. It takes none while a box around it hides it, or
    /// while the focus is in a panel that did not open it.
    fn seen(&self) -> Option<&Layer> {
        let front = self.front().filter(|&i| self.panel(i).is_none())?;
        let root = self.layers[front].root.as_ref()?;
        let elsewhere = || {
            let focus = root.root().and_then(|window| window.focus());
            let held = focus.and_then(|w| self.layers.iter().rposition(|l| l.holds(&w)));
            held.is_some_and(|at| self.panel(at).is_some() && !self.leads(at, front))
        };
        (root.is_child_visible() && !(PANELS && elsewhere())).then(|| &self.layers[front])
    }

    /// Whether this layer is `to`, or one of those that `to` opened from.
    fn leads(&self, i: usize, to: usize) -> bool {
        std::iter::successors(Some(to), |&at| self.parent(at)).any(|at| at == i)
    }

    /// The layer that holds the opener of this one.
    fn parent(&self, i: usize) -> Option<usize> {
        let parent = self.stack.bindings[i].parent?;
        self.stack.bindings[..i]
            .iter()
            .position(|b| b.root.node == parent)
    }

    /// The first menu of those that lead to this one.
    fn first_menu(&self, i: usize) -> usize {
        if !PANELS {
            return 0;
        }
        let menus = std::iter::successors(Some(i), |&i| {
            self.parent(i).filter(|&i| self.panel(i).is_none())
        });
        menus.last().unwrap_or(i)
    }

    /// What this layer stands beside, in the window. Only a panel has to see its place.
    fn place(&self, i: usize, root: &gtk4::Overlay) -> Option<[i32; 4]> {
        if self.stack.centred(i) {
            return Some([0, 0, root.width(), root.height()]);
        }
        let Layer { opener, anchor, .. } = &self.layers[i];
        if let Some([x, y, w, h]) = self.stack.bindings[i].anchor {
            let [left, top, ..] = bounds(root.upcast_ref(), &root.root()?)?;
            return Some([x - left, y - top, w, h]);
        }
        let shows = |widget: &Widget| showing(widget, root.upcast_ref());
        let named = anchor.as_ref().and_then(shows);
        let opener = || opener.as_ref();
        match self.panel(i) {
            Some(panel) => named.or_else(|| shows(opener()?).filter(|_| !panel.anchored)),
            None => named.or_else(|| bounds(opener()?, root)),
        }
    }

    /// The layer that holds `hit`, or that it opens or closes.
    fn on(&self, hit: Option<&Widget>) -> Option<usize> {
        let on = |l: &Layer| hit.is_some_and(|h| l.holds(h) || l.answers(h));
        self.layers.iter().rposition(on)
    }

    /// The automatic popover that a press on `hit` is in. A manual panel counts as the popover
    /// that it opened from.
    fn automatic(&self, hit: Option<&Widget>) -> Option<Occurrence> {
        let mut around = std::iter::successors(self.on(hit), |&i| self.parent(i));
        let automatic = around.find(|&i| !self.panel(i).is_some_and(|p| p.manual));
        automatic.map(|i| self.stack.bindings[i].root)
    }

    fn begin_light_press(&mut self, hit: Option<&Widget>, holder: forms::Holder, at: (f64, f64)) {
        self.press = Some(LightPress {
            holder,
            at,
            on: self.automatic(hit),
            open: self.stack.bindings.iter().map(|b| b.root).collect(),
        });
    }

    /// The layer that the end of a press on `hit` closes, by the rule of [light dismissal]: the
    /// press began and ended outside it. What a secondary press or a finger opened while it was down
    /// stays, because both can ask for a context menu that way.
    ///
    /// [light dismissal]: https://html.spec.whatwg.org/multipage/popover.html#popover-light-dismiss
    fn end_light_press(
        &self,
        press: &LightPress,
        hit: Option<&Widget>,
        primary: bool,
    ) -> Option<usize> {
        let depth = self.left(hit)?;
        let open = &self.stack.bindings[depth];
        let asked = open.anchor.is_some() || !primary;
        let stays = asked && !press.open.contains(&open.root);
        (!stays && self.automatic(hit) == press.on).then_some(depth)
    }

    /// The layer that a press on `hit` is outside of, with those that it leads to.
    fn left(&self, hit: Option<&Widget>) -> Option<usize> {
        let on = self.on(hit);
        if !PANELS {
            return on
                .is_none()
                .then_some(0)
                .filter(|_| !self.layers.is_empty());
        }
        let leads = |i| on.is_some_and(|on| self.leads(i, on));
        (0..self.layers.len()).find(|&i| match self.panel(i) {
            Some(panel) => !panel.manual && !leads(i),
            // A submenu stays while the person is in the menus around it.
            None => !leads(i) && !leads(self.first_menu(i)),
        })
    }

    /// What had the focus before an action opened this popover. The outer `None` is a popover
    /// that a button opened.
    fn before(&self, i: usize, widgets: &HashMap<Target, Native>) -> Option<Option<Widget>> {
        #[cfg(feature = "popover-commands")]
        if self.stack.asked[i].command {
            let before = self.layers[i].before.as_ref();
            let takes = |w: &Widget| {
                let mut shown = widgets.values().map(|n| &n.widget);
                shown.any(|own| w == own || w.is_ancestor(own))
                    && w.is_sensitive()
                    && !native::concealed(w)
            };
            return Some(before.and_then(|w| w.upgrade()).filter(takes));
        }
        let _ = (i, widgets);
        None
    }

    /// Where the focus goes from a panel that closes with it: to its opener, or to that of the
    /// panel around it if both close.
    fn returns(&self, next: &Stack, widgets: &HashMap<Target, Native>) -> Option<Widget> {
        let left = std::iter::successors(self.held, |&i| self.parent(i));
        let mut left = left.take_while(|&i| {
            let shown = &self.stack.bindings[i];
            !moved(&next.bindings, shown) && !next.bindings.iter().any(|b| b.same_menu(shown))
        });
        left.find_map(|i| {
            if let Some(before) = self.before(i, widgets) {
                return before;
            }
            let opener = self.stack.target(self.stack.bindings[i].opener);
            let widget = &widgets.get(&opener)?.widget;
            let takes = widget.is_sensitive() && !native::concealed(widget);
            takes.then(|| widget.clone())
        })
    }

    fn dismiss(&self, tx: &Sender<Action>, depth: usize) {
        let _ = tx.send(Action::Dismiss(self.stack.active, self.stack.serial, depth));
    }

    fn key(&self, tx: &Sender<Action>, key: gdk::Key) -> bool {
        let Some(depth) = self.front() else {
            return false;
        };
        // Escape also closes a menu that a box around it hides, and it is the only key of a panel.
        let Some(top) = self.seen() else {
            let closes = key == gdk::Key::Escape;
            if closes {
                self.dismiss(tx, depth);
            }
            return closes;
        };
        let items: Vec<_> = top.shown().collect();
        let at = items.iter().position(|(w, _)| w.has_focus());
        let len = items.len();
        use gdk::Key as K;
        match key {
            K::Left | K::Escape => self.dismiss(tx, depth),
            K::Right => {
                if let Some((widget, true)) = at.map(|i| items[i]) {
                    native::press(widget);
                }
            }
            K::Tab | K::ISO_Left_Tab => self.dismiss(tx, self.first_menu(depth)),
            K::Down | K::Up | K::Home | K::End if len > 0 => {
                let next = match key {
                    K::Down => at.map_or(0, |i| (i + 1) % len),
                    K::Up => (at.unwrap_or(0) + len - 1) % len,
                    K::Home => 0,
                    _ => len - 1,
                };
                items[next].0.grab_focus();
            }
            _ => return false,
        }
        true
    }
}

/// Close what a press of any button, or of the first finger, began and ended outside of.
fn follow_press(window: &Widget, event: &gdk::Event, shown: &RefCell<Shown>, tx: &Sender<Action>) {
    use gdk::EventType::*;
    let Some((holder, at)) = forms::holder(event).zip(event.position()) else {
        return;
    };
    let mut shown = shown.borrow_mut();
    let held = |press: &mut LightPress| press.holder == holder;
    match event.event_type() {
        ButtonPress | TouchBegin => {
            let touch = event.downcast_ref::<gdk::TouchEvent>();
            if touch.is_none_or(|touch| touch.is_emulating_pointer()) {
                let hit = gesture::hit(window, event);
                shown.begin_light_press(hit.as_ref(), holder, at);
            }
            return;
        }
        // A finger that scrolls presses nothing.
        TouchUpdate => {
            shown.press.take_if(|press| {
                let [x, y, to_x, to_y] = [press.at.0, press.at.1, at.0, at.1].map(|v| v as i32);
                held(press) && window.drag_check_threshold(x, y, to_x, to_y)
            });
            return;
        }
        TouchCancel => {
            shown.press.take_if(held);
            return;
        }
        ButtonRelease | TouchEnd => {}
        _ => return,
    }
    let Some(press) = shown.press.take_if(held) else {
        return;
    };
    let primary = holder == forms::Holder::Button(gdk::BUTTON_PRIMARY);
    let hit = gesture::hit(window, event);
    let Some(depth) = shown.end_light_press(&press, hit.as_ref(), primary) else {
        return;
    };
    shown.outside = true;
    shown.dismiss(tx, depth);
    let asked = shown.stack.bindings[depth].anchor.is_some();
    // The press can have given the focus to what it landed on.
    let focus = window.root().and_then(|w| w.focus());
    let kept = focus.is_none_or(|w| shown.layers.iter().any(|l| l.holds(&w)));
    let back = shown.back.as_ref().filter(|_| asked && kept);
    let back = back.and_then(|w| w.upgrade());
    drop(shown);
    // What the click lands on can then take the focus.
    if let Some(widget) = back {
        refocus(&widget);
    }
}

pub(super) struct Display {
    pub root: gtk4::Overlay,
    hints: Rc<std::cell::OnceCell<Rc<hint::Hints>>>,
    hint_delays: [Option<u16>; 2],
    tx: Sender<Action>,
    shown: Rc<RefCell<Shown>>,
    /// Follows the anchors while a panel is open.
    follows: RefCell<Option<(gdk::FrameClock, glib::SignalHandlerId)>>,
    /// Until when a new panel waits for a scroll to bring its place into view.
    #[cfg(feature = "popover-commands")]
    waits: Rc<Cell<Option<std::time::Instant>>>,
}

impl Display {
    pub fn new(
        root: &gtk4::Overlay,
        window: &Window,
        tx: Sender<Action>,
        hint_delays: [Option<u16>; 2],
        editors: Rc<native::Editors>,
    ) -> Self {
        let shown = Rc::new(RefCell::new(Shown::default()));
        let state = shown.clone();
        root.connect_get_child_position(move |root, child| {
            let shown = state.borrow();
            let i = shown
                .layers
                .iter()
                .position(|layer| layer.root.as_ref() == Some(child))?;
            let w = child.width_request();
            let h = child.height_request();
            let rect = shown.place(i, root);
            if PANELS {
                shown.layers[i].at.set(rect);
            }
            // A panel without a place is about to close.
            let Some(rect) = rect else {
                shown.panel(i)?;
                return Some(gdk::Rectangle::new(-w, -h, w, h));
            };
            let size = (root.width() as u32, root.height() as u32);
            if shown.stack.centred(i) {
                let [x, y] = [(rect[2] - w) / 2, (rect[3] - h) / 2].map(|v| v.max(0));
                return Some(gdk::Rectangle::new(x, y, w, h));
            }
            let (x, y) = shown.stack.bindings[i].place(rect, [w, h], size);
            Some(gdk::Rectangle::new(x, y, w, h))
        });
        let state = shown.clone();
        let send = tx.clone();
        let hints = Rc::<std::cell::OnceCell<Rc<hint::Hints>>>::default();
        let front = Rc::downgrade(&hints);
        let keys = gtk4::EventControllerKey::new();
        keys.set_propagation_phase(gtk4::PropagationPhase::Capture);
        keys.connect_key_pressed(move |keys, key, _, mods| {
            // The list of a `select` in a panel has a surface of its own, and an input method
            // ends its own text first.
            let window = || keys.widget().and_downcast::<Window>();
            let taken = PANELS
                && window().is_some_and(|window| {
                    let focus =
                        gtk4::prelude::GtkWindowExt::focus(&window).and_then(|w| w.native());
                    focus.is_some_and(|n| n != *window.upcast_ref::<gtk4::Native>())
                        || editors.composing(&window)
                });
            if taken {
                return glib::Propagation::Proceed;
            }
            // A hint lies in front of the menus.
            let hint = front.upgrade().and_then(|h| h.get().cloned());
            if hint.is_some_and(|h| h.key(key))
                || !mods.intersects(gdk::ModifierType::ALT_MASK | gdk::ModifierType::CONTROL_MASK)
                    && state.borrow().key(&send, key)
            {
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
        window.add_controller(keys);
        let state = shown.clone();
        let send = tx.clone();
        // A gesture would end without a word once the text or the button under it claims the press.
        let presses = gtk4::EventControllerLegacy::new();
        presses.set_propagation_phase(gtk4::PropagationPhase::Capture);
        presses.connect_event(move |presses, event| {
            if let Some(window) = presses.widget() {
                follow_press(&window, event, &state, &send);
            }
            glib::Propagation::Proceed
        });
        window.add_controller(presses);
        Self {
            root: root.clone(),
            hints,
            hint_delays,
            tx,
            shown,
            follows: RefCell::default(),
            #[cfg(feature = "popover-commands")]
            waits: Rc::default(),
        }
    }

    /// Note which layer has the focus, before a frame changes the widgets. A menu that closes
    /// while the focus is elsewhere, as on the button that closed it, leaves the focus there.
    pub fn hold(&self, focus: Option<&Widget>) {
        let mut shown = self.shown.borrow_mut();
        shown.held = focus.and_then(|w| shown.layers.iter().rposition(|l| l.holds(w)));
        shown.outside |= focus.is_some() && shown.held.is_none() && !shown.layers.is_empty();
    }

    /// An action scrolls or moves the focus. A panel that it also opened closes only if its place
    /// is still out of view after that.
    #[cfg(feature = "popover-commands")]
    pub fn await_scroll(&self) {
        if self.shown.borrow().layers.is_empty() {
            return;
        }
        let until = std::time::Instant::now() + commanded::SCROLL;
        self.waits.set(Some(until));
        let root = self.root.downgrade();
        glib::timeout_add_local_once(commanded::SCROLL, move || {
            if let Some(root) = root.upgrade() {
                root.queue_allocate();
            }
        });
    }

    /// While a panel is open, keep the layers beside what they stand at in every frame that moves
    /// it. Close a panel whose place has left the view.
    fn follow_anchors(&self) {
        if !PANELS {
            return;
        }
        let shown = self.shown.borrow();
        let panels = (0..shown.layers.len()).any(|i| shown.panel(i).is_some());
        let mut follows = self.follows.borrow_mut();
        if !panels {
            if let Some((clock, signal)) = follows.take() {
                clock.disconnect(signal);
            }
            return;
        }
        let Some(clock) = self.root.frame_clock().filter(|_| follows.is_none()) else {
            return;
        };
        let (root, shown) = (self.root.downgrade(), Rc::downgrade(&self.shown));
        let tx = self.tx.clone();
        #[cfg(feature = "popover-commands")]
        let waits = self.waits.clone();
        // GTK has placed the widgets by now. It lays out again before it paints if one asks.
        let signal = clock.connect_layout(move |_| {
            let Some((root, shown)) = root.upgrade().zip(shown.upgrade()) else {
                return;
            };
            let shown = shown.borrow();
            #[cfg(feature = "popover-commands")]
            let waiting = waits.get().is_some_and(|t| std::time::Instant::now() < t);
            #[cfg(not(feature = "popover-commands"))]
            let waiting = false;
            let mut moved = false;
            for (i, layer) in shown.layers.iter().enumerate() {
                if !layer.root.as_ref().is_some_and(|root| root.is_mapped()) {
                    continue;
                }
                let at = shown.place(i, &root);
                moved |= at != layer.at.get();
                // The worker takes one of these, and the frame that follows sends the next.
                let waits = waiting && layer.at.get().is_none();
                if at.is_none() && shown.panel(i).is_some() && !waits {
                    shown.dismiss(&tx, i);
                }
            }
            if moved {
                root.queue_allocate();
            }
        });
        follows.replace((clock, signal));
    }

    /// Tell the worker where the window shows the dialog and the menus, after each frame that
    /// moves, opens or closes one.
    pub fn follow(&self, card: &Rc<native::DialogSlot>, tx: &Sender<Action>) {
        let Some(clock) = self.root.frame_clock() else {
            return;
        };
        let (root, card) = (self.root.downgrade(), Rc::downgrade(card));
        let (menus, tx) = (Rc::downgrade(&self.shown), tx.clone());
        let last = RefCell::new(Vec::new());
        clock.connect_after_paint(move |_| {
            let Some(((root, card), menus)) =
                root.upgrade().zip(card.upgrade()).zip(menus.upgrade())
            else {
                return;
            };
            let layer = |node, generation, widget: &Widget| {
                let corner = widget.compute_bounds(&root)?;
                let at = [corner.x(), corner.y()];
                Some(exact_core_engine::ShownLayer {
                    node,
                    generation,
                    at,
                })
            };
            let menus = menus.borrow();
            let dialog = card.shown.get();
            let dialog =
                dialog.and_then(|t| layer(t.node, t.generation, card.popup().upcast_ref()));
            let menus = menus.layers.iter().zip(&menus.stack.bindings);
            let menus =
                menus.filter_map(|(l, b)| layer(b.root.node, b.root.generation, l.root.as_ref()?));
            let layers: Vec<_> = dialog.into_iter().chain(menus).collect();
            if *last.borrow() != layers {
                let _ = tx.send(Action::Layers(layers.clone()));
                last.replace(layers);
            }
        });
    }

    /// Whether a menu takes the keys now.
    pub fn menu_seen(&self) -> impl Fn() -> bool + Clone {
        let shown = self.shown.clone();
        move || shown.borrow().seen().is_some()
    }

    /// Whether a person sees a hint now.
    pub fn hint_seen(&self) -> impl Fn() -> bool + Clone {
        let hints = Rc::downgrade(&self.hints);
        move || (hints.upgrade()).is_some_and(|h| h.get().is_some_and(|h| h.seen()))
    }

    /// The first button with a hint sets up what a window needs to show one.
    pub fn watch_hint(&self, button: &Widget, target: Target) {
        self.hints
            .get_or_init(|| hint::Hints::attach(&self.root, self.tx.clone(), self.hint_delays))
            .watch(button, target);
    }

    pub fn mount(&self, stack: &Stack, widget: &Widget, target: Target) {
        match self.hints.get().filter(|_| stack.is_hint(target)) {
            Some(hints) => hints.hold(widget),
            None => self.root.add_overlay(widget),
        }
    }

    /// Returns what gets the focus. A panel that opens gives it to its `autofocus` field alone.
    pub fn update(
        &self,
        stack: Stack,
        widgets: &HashMap<Target, Native>,
        autofocus: bool,
    ) -> Option<Widget> {
        if let Some(hints) = self.hints.get() {
            let opener = stack.hint.as_ref().and_then(|hint| {
                let opener = stack.target(hint.opener);
                Some((opener, &widgets.get(&opener)?.widget))
            });
            hints.present(stack.hint.as_ref(), opener);
        }
        let mut previous = self.shown.borrow_mut();
        if previous.layers.is_empty() && stack.bindings.is_empty() {
            return None;
        }
        let mut layers = Vec::new();
        let lookup = |o| widgets.get(&stack.target(o)).map(|n| n.widget.clone());
        #[cfg(feature = "popover-commands")]
        let focused = self.root.root().and_then(|w| w.focus());
        for (i, (b, anchor)) in stack.bindings.iter().zip(&stack.anchors).enumerate() {
            let opener = lookup(b.opener).filter(|_| b.anchor.is_none());
            let root = lookup(b.root);
            let mut items = Vec::new();
            // Native button metrics reserve a minimum regardless of label length.
            // Measure unellipsized labels before the engine chooses a side.
            let given = root.as_ref().map_or(0, |root| root.width_request());
            let mut width = given;
            let mut buttons = Vec::new();
            // The rows of a menu that scrolls are inside its scroller.
            let menu = widgets.get(&stack.target(b.root));
            let menu = menu.filter(|_| stack.panel(i).is_none());
            let mut child = menu.and_then(|n| n.container().first_child());
            while let Some(w) = child {
                child = w.next_sibling();
                let item = w.accessible_role() == gtk4::AccessibleRole::MenuItem;
                let Some(button) = native::button(&w) else {
                    if native::pressed(&w) && w.is_sensitive() {
                        items.push((w.clone(), item));
                    }
                    continue;
                };
                if let Some(label) = button.child().as_ref().and_then(inline::label) {
                    let layout = label.layout().copy();
                    layout.set_width(-1);
                    width = width.max(layout.pixel_size().0 + 24);
                }
                buttons.push(w.clone());
                if w.is_sensitive() {
                    items.push((button.clone().upcast(), item));
                }
            }
            let extra = (width.min(self.root.width()) - given).max(0);
            if let Some(root) = root.as_ref().filter(|_| extra > 0) {
                root.set_width_request(given + extra);
                for button in buttons {
                    button.set_width_request(button.width_request() + extra);
                }
            }
            for (button, _) in stack.buttons[i].iter().filter(|b| b.1) {
                if let Some(button) = widgets.get(button) {
                    let expanded = gtk4::accessible::State::Expanded(Some(true));
                    button.widget.update_state(&[expanded]);
                }
            }
            let anchor = anchor.as_ref().and_then(|t| widgets.get(t));
            layers.push(Layer {
                root,
                opener,
                anchor: anchor.map(|n| n.widget.clone()),
                items,
                at: Cell::default(),
                keeps: {
                    let keeps = stack.keeps(i);
                    let keeps = keeps.filter_map(|t| widgets.get(&t));
                    keeps.map(|n| n.widget.clone()).collect()
                },
                #[cfg(feature = "popover-commands")]
                before: {
                    let open = previous.stack.bindings.iter();
                    let was = open
                        .zip(&previous.layers)
                        .find(|(was, _)| was.root == b.root);
                    match was {
                        Some((_, layer)) => layer.before.clone(),
                        None => focused.as_ref().map(|w| w.downgrade()),
                    }
                },
            });
        }
        if exact_core_engine::terminal_menus::turn(&mut previous.stack.bindings, &stack.bindings) {
            self.root.queue_allocate();
        }
        let menus = |stack: &Stack| (0..stack.bindings.len()).any(|i| stack.panel(i).is_none());
        let had_menu = menus(&previous.stack);
        let back = previous
            .back
            .take()
            .filter(|_| !PANELS || had_menu)
            .or_else(|| {
                let focus = self.root.root()?.focus()?;
                Some(focus.downgrade())
            });
        let (old, new) = (&previous.stack.bindings, &stack.bindings);
        let opened = new.iter().rposition(|b| !old.contains(b) && !moved(old, b));
        let stays = |b: &Binding| new.contains(b) || moved(new, b);
        let focus = match opened {
            Some(i) if stack.panel(i).is_none() => layers[i].shown().next().map(|(w, _)| w.clone()),
            _ => {
                let closed = old.iter().position(|b| !stays(b));
                let focus = closed.and_then(|i| match (previous.panel(i), old[i].anchor) {
                    (Some(_), _) => previous.returns(&stack, widgets),
                    _ if previous.outside => None,
                    _ if previous.held.is_some_and(|i| stays(&old[i])) => None,
                    (None, Some(_)) => back.as_ref()?.upgrade(),
                    (None, None) => previous.before(i, widgets).unwrap_or_else(|| {
                        let trigger = previous.stack.target(old[i].opener);
                        widgets.get(&trigger).map(|n| n.widget.clone())
                    }),
                });
                focus.filter(|_| opened.is_none() || !autofocus)
            }
        };
        *previous = Shown {
            back: back.filter(|_| menus(&stack)),
            stack,
            layers,
            press: previous.press.take(),
            outside: false,
            held: None,
        };
        drop(previous);
        self.follow_anchors();
        focus
    }
}

#[cfg(all(test, feature = "context-menus"))]
#[path = "layers_tests.rs"]
pub(super) mod tests;

#[cfg(all(test, feature = "commands"))]
#[path = "panels_tests.rs"]
pub(super) mod panels_tests;
