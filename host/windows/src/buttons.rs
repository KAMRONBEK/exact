//! Visible commands for a window's assistive technology client.
use super::*;
use display::{frame::Grid, paint::Control, Rect};
#[cfg(feature = "global-shortcuts")]
use exact_core_plan::{
    node_bindings,
    vocab::{PropId, StyleId},
    BindingKey, Mounts,
};
#[cfg(feature = "global-shortcuts")]
use exact_plan::{NodesId, NodesRow};
use exact_scene::{flag, state, Authored, Role};
use std::sync::{Mutex, Weak};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Id {
    session: u64,
    pub(super) node: u32,
    pub(super) generation: u32,
    pub(super) appeared: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    pub id: Id,
    pub name: String,
    /// Space-separated shortcuts from the presented button's aria-keyshortcuts.
    pub shortcuts: String,
    pub bounds: Rect,
    pub enabled: bool,
    pub focused: bool,
}

#[cfg(feature = "slider")]
pub struct Slider {
    pub id: Id,
    pub name: String,
    pub bounds: Rect,
    pub enabled: bool,
    pub focused: bool,
    pub range: display::host::SliderValue,
}

/// One painted order across both patterns. Keep range values off the button path.
#[derive(Clone, Default, PartialEq)]
pub(super) struct Items {
    pub(super) controls: Arc<[Button]>,
    #[cfg(feature = "slider")]
    ranges: Arc<[(Id, display::host::SliderValue)]>,
}

impl Items {
    fn same_pattern(&self, _id: Id, _role: Role) -> bool {
        #[cfg(feature = "slider")]
        {
            self.range(_id).is_some() == (_role == Role::Slider)
        }
        #[cfg(not(feature = "slider"))]
        {
            true
        }
    }

    #[cfg(feature = "slider")]
    pub(super) fn range(&self, id: Id) -> Option<display::host::SliderValue> {
        self.ranges
            .iter()
            .find(|(key, _)| *key == id)
            .map(|(_, value)| *value)
    }
}

#[derive(Default)]
struct Shown {
    version: u64,
    focus: Option<u32>,
    #[cfg(any(windows, test))]
    window: usize,
    #[cfg(any(windows, test))]
    reader: u64,
    items: Items,
    #[cfg(feature = "slider")]
    buttons: std::sync::OnceLock<Arc<[Button]>>,
    #[cfg(feature = "slider")]
    pressed: bool,
    #[cfg(feature = "slider")]
    pending: Weak<()>,
}

#[derive(Default)]
struct Readers {
    shown: Mutex<Weak<Mutex<Shown>>>,
    #[cfg(all(windows, feature = "player"))]
    media: win32::playback::Admission,
}

#[derive(Clone, Default)]
pub(super) struct Slot(Arc<std::sync::OnceLock<Readers>>);

#[cfg(all(windows, feature = "player"))]
impl Slot {
    pub(super) fn media(&self) -> Option<&win32::playback::Admission> {
        self.0.get().map(|r| &r.media)
    }
}

/// Whether this window lets another process or a global shortcut reach its commands.
pub(super) const fn exposed<C: Sources>() -> bool {
    #[cfg(feature = "fields")]
    if C::INPUTS > 1 {
        return false;
    }
    C::COMMAND_BUTTONS
}

/// Require a candidate button in the plan before the window reserves the shortcut.
#[cfg(feature = "global-shortcuts")]
pub(super) fn check_shortcut<C: Sources>(
    plan: &exact_plan::Plan,
    manifest: Option<&str>,
) -> Result<(), String> {
    let Some(key) = C::GLOBAL_SHORTCUT else {
        return Ok(());
    };
    if !matches!(key, "PrintScreen" | "Control+Shift+PrintScreen") {
        return Err("Set GLOBAL_SHORTCUT to PrintScreen or Control+Shift+PrintScreen".into());
    }
    let manifest = serde_json::from_str(manifest.unwrap_or("{}"));
    let manifest = manifest.map_err(|e| format!("app.json: {e}"))?;
    require_grant(&manifest, "device.global-shortcuts")?;
    if !exposed::<C>() {
        return Err("GLOBAL_SHORTCUT requires COMMAND_BUTTONS and at most one input".into());
    }
    let mut cache = Default::default();
    let mounts: Mounts = Mounts::new(plan, &mut cache);
    let allowed = |node: NodesRow| {
        let flags = NodeType::from_wire(node.node_type)
            .and_then(|ty| exact_scene::kind_of_schema(ty, None))
            .map_or(0, |kind| kind.flags());
        let hidden = prop(plan, &node, PropId::AccessibilityElementsHidden)
            .and_then(|b| exact_core_plan::literal_value(plan, &b));
        eligible::<C>(flags, hidden == Some(exact_plan::Value::Bool(true)))
    };
    if !plan.nodes.iter().enumerate().any(|(i, node)| {
        can_answer(plan, &node, key) && mounts.can_mount_through(NodesId(i as u32), allowed)
    }) {
        return Err(format!(
            "Name {key} in aria-keyshortcuts on a visible button with a press action"
        ));
    }
    Ok(())
}

#[cfg(feature = "global-shortcuts")]
fn prop(plan: &Plan, node: &NodesRow, id: PropId) -> Option<exact_plan::BindingsRow> {
    node_bindings(plan, node).filter(|b| b.is_prop(id)).last()
}

// An open binding can still name the command after the window opens.
#[cfg(feature = "global-shortcuts")]
fn can_answer(plan: &Plan, node: &NodesRow, key: &str) -> bool {
    use exact_core_plan::{closed_words, handles, literal_value};
    let get = |id| prop(plan, node, id);
    // Only what the button says of itself is final. A modal route ends the inertness of
    // its container, and a wide split view shows the placeholder that it hides.
    let is = |b: Option<exact_plan::BindingsRow>, value: exact_plan::Value| {
        b.and_then(|b| literal_value(plan, &b)) == Some(value)
    };
    let display = node_bindings(plan, node).filter(|b| b.is_style(StyleId::Display));
    if is(get(PropId::Inert), exact_plan::Value::Bool(true)) || is(display.last(), "none".into()) {
        return false;
    }
    let Some(shortcuts) = get(PropId::AccessibilityKeyShortcuts) else {
        return false;
    };
    let mut named = false;
    if closed_words(plan, &shortcuts, |s| named |= names(s, key)) && !named {
        return false;
    }
    let Some(ty) = NodeType::from_wire(node.node_type) else {
        return false;
    };
    let control = get(PropId::Type).and_then(|b| b.direct_text(plan));
    let control = exact_schema::ControlKind::from_parts(ty, control, None, false);
    // The engine publishes an image as a box when the scene has no image kind.
    let Some(kind) = exact_scene::kind_of_schema(ty, control)
        .or_else(|| (ty == NodeType::Image).then_some(exact_scene::Kind::Box))
    else {
        return false;
    };
    let mut flags = kind.flags();
    match get(PropId::Focusable) {
        Some(b) if literal_value(plan, &b) == Some(exact_plan::Value::Bool(false)) => {
            flags &= !flag::FOCUSABLE
        }
        Some(_) => flags |= flag::FOCUSABLE,
        None if get(PropId::TabIndex).is_some() => flags |= flag::FOCUSABLE,
        None => {}
    }
    let press = handles(plan, node, exact_plan::EventKind::Press);
    let button = |role| command(role, press, flags);
    let Some(role) = get(PropId::AccessibilityRole) else {
        return button(kind.role());
    };
    let mut found = false;
    let closed = closed_words(plan, &role, |s| {
        found |= Role::authored(s).is_ok_and(|r| button(r.unwrap_or(kind.role())));
    });
    found || (!closed && button(Role::Button))
}

#[cfg(feature = "global-shortcuts")]
pub(super) fn names(shortcuts: &str, key: &str) -> bool {
    shortcuts.split_ascii_whitespace().any(|k| k == key)
}

#[derive(Clone)]
pub struct Watch {
    pub(super) targets: Targets,
    shown: Arc<Mutex<Shown>>,
}

impl Targets {
    /// Request the commands at the next presentation. Send Expose for an idle window.
    pub fn watch_buttons(&self) -> Watch {
        let mut slot = self
            .buttons
            .0
            .get_or_init(Default::default)
            .shown
            .lock()
            .unwrap();
        let shown = slot.upgrade().unwrap_or_default();
        *slot = Arc::downgrade(&shown);
        Watch {
            targets: self.clone(),
            shown,
        }
    }
}

#[cfg(any(windows, test))]
pub(super) struct Reader {
    pub(super) watch: Watch,
    pub(super) previous: std::cell::RefCell<Items>,
    id: u64,
}

#[cfg(any(windows, test))]
impl Reader {
    pub(super) fn disconnect(&self) {
        let mut shown = self.watch.shown.lock().unwrap();
        if shown.reader == self.id {
            shown.window = 0;
        }
    }
}

#[cfg(any(windows, test))]
impl Drop for Reader {
    fn drop(&mut self) {
        self.disconnect();
    }
}

impl Watch {
    #[cfg(any(windows, test))]
    pub(super) fn listen(self, window: usize) -> Reader {
        let mut shown = self.shown.lock().unwrap();
        shown.window = window;
        // A replacement provider can listen on the same window before the old one drops.
        shown.reader = shown.reader.wrapping_add(1);
        let id = shown.reader;
        // The title bar or a shortcut may already be watching these controls.
        let previous = shown.items.clone();
        drop(shown);
        Reader {
            id,
            watch: self,
            previous: previous.into(),
        }
    }

    #[cfg(windows)]
    pub(super) fn items(&self) -> Items {
        self.shown.lock().unwrap().items.clone()
    }

    /// Whether a displayed control is at this window pixel. A window with DirectWrite maps a
    /// click to the same pixels at any scale.
    #[cfg(all(windows, feature = "titlebar", not(feature = "warp")))]
    pub(super) fn covers(&self, x: i32, y: i32) -> bool {
        let shown = self.shown.lock().unwrap();
        shown.items.controls.iter().any(|b| b.bounds.contains(x, y))
    }

    pub fn current(&self) -> Arc<[Button]> {
        let shown = self.shown.lock().unwrap();
        let items = &shown.items;
        #[cfg(feature = "slider")]
        if !items.ranges.is_empty() {
            return shown
                .buttons
                .get_or_init(|| {
                    items
                        .controls
                        .iter()
                        .filter(|b| items.range(b.id).is_none())
                        .cloned()
                        .collect()
                })
                .clone();
        }
        items.controls.clone()
    }

    /// Visible sliders in paint order, including disabled controls.
    #[cfg(feature = "slider")]
    pub fn sliders(&self) -> Vec<Slider> {
        let items = self.shown.lock().unwrap().items.clone();
        items
            .controls
            .iter()
            .filter_map(|b| {
                let range = items.range(b.id)?;
                Some(Slider {
                    id: b.id,
                    name: b.name.clone(),
                    bounds: b.bounds,
                    enabled: b.enabled,
                    focused: b.focused,
                    range,
                })
            })
            .collect()
    }

    /// Reserve a single queued adjustment until delivery or cancellation.
    #[cfg(feature = "slider")]
    pub fn set_value(&self, id: Id, value: f64) -> Option<Message> {
        self.request(id, Action::Adjust(value, Arc::new(()))).ok()
    }

    pub fn invoke(&self, id: Id) -> Option<Message> {
        self.request(id, Action::Invoke).ok()
    }

    pub fn focus(&self, id: Id) -> Option<Message> {
        self.request(id, Action::Focus).ok()
    }

    /// Run the one presented button that names `key`.
    #[cfg(feature = "global-shortcuts")]
    pub fn shortcut(&self, key: &str) -> Option<Message> {
        let only = |items: &Items| {
            let named = items.controls.iter().filter(|b| names(&b.shortcuts, key));
            #[cfg(feature = "slider")]
            let named = named.filter(|b| items.range(b.id).is_none());
            let mut named = named.map(|b| b.id);
            named.next().filter(|_| named.next().is_none())
        };
        self.submit(only, Action::Invoke).ok()
    }

    pub(super) fn request(&self, id: Id, action: Action) -> Result<Message, Denied> {
        self.submit(|_| Some(id), action)
    }

    /// Choose the button in the same presentation the message carries.
    fn submit(
        &self,
        choose: impl FnOnce(&Items) -> Option<Id>,
        action: Action,
    ) -> Result<Message, Denied> {
        let shown = self.shown.lock().unwrap();
        let mut message = self.targets.capture(Input::Tick);
        if message.version != shown.version {
            return Err(Denied::Retired);
        }
        let id = choose(&shown.items).ok_or(Denied::Retired)?;
        let mut items = shown.items.controls.iter();
        let item = items.find(|b| b.id == id).ok_or(Denied::Retired)?;
        if !item.enabled {
            return Err(Denied::Disabled);
        }
        #[cfg(feature = "slider")]
        match &action {
            Action::Invoke if shown.items.range(id).is_some() => return Err(Denied::Retired),
            Action::Adjust(value, token) => {
                let range = shown.items.range(id).ok_or(Denied::Retired)?;
                if !range.accepts(*value) {
                    return Err(Denied::Invalid);
                }
                if shown.pressed || shown.pending.upgrade().is_some() {
                    return Err(Denied::Busy);
                }
                let mut shown = shown;
                shown.pending = Arc::downgrade(token);
            }
            _ => {}
        }
        message.button = Some(Request { id, action });
        Ok(message)
    }
}

pub(super) enum Denied {
    Retired,
    Disabled,
    #[cfg(feature = "slider")]
    Invalid,
    #[cfg(feature = "slider")]
    Busy,
}

pub(super) enum Action {
    Invoke,
    Focus,
    #[cfg(feature = "slider")]
    Adjust(f64, Arc<()>),
}

pub(super) struct Request {
    id: Id,
    action: Action,
}

impl Request {
    #[cfg(any(feature = "picker-result", all(windows, feature = "copy-text")))]
    pub(super) fn invokes(&self) -> bool {
        matches!(self.action, Action::Invoke)
    }

    pub(super) fn deliver<C: Sources>(self, host: &mut Host<C>) -> Result<(), String> {
        let node = self.id.node;
        if !host.stale()
            && host.snapshot().header.session == self.id.session
            && host.live_generation(node) == Some(self.id.generation)
        {
            match self.action {
                Action::Invoke => host.press(node)?,
                #[cfg(feature = "slider")]
                Action::Focus if host.snapshot().role(node) == Some(Role::Slider) => {
                    host.focus_slider(node)
                }
                Action::Focus => host.set_focus(Some(node)),
                #[cfg(feature = "slider")]
                Action::Adjust(value, _) => {
                    host.set_slider_value(node, value)?;
                }
            }
        }
        Ok(())
    }
}

fn command(role: Role, press: bool, flags: u32) -> bool {
    role == Role::Button
        && press
        && flags & (flag::PRESSABLE | flag::EDITABLE | flag::FOCUSABLE) != 0
}

fn eligible<C: Sources>(flags: u32, hidden: bool) -> bool {
    !hidden && (C::SCROLL_BUTTONS || flags & flag::SCROLLS == 0)
}

fn visible<C: Sources>(scene: &exact_scene::Snapshot, node: u32) -> bool {
    std::iter::successors(Some(node), |&id| scene.parent(id)).all(|id| {
        let hidden = scene
            .row::<Authored>(id)
            .is_some_and(|(r, _)| r.state & state::HIDDEN != 0);
        scene
            .item(id)
            .is_some_and(|row| eligible::<C>(row.node.flags, hidden))
    })
}

impl Viewport {
    pub(super) fn publish_buttons<C: Sources>(&self, host: &Host<C>, controls: &[Control]) {
        if !exposed::<C>() || self.shown.0 == 0 || self.shown.1 == 0 {
            return;
        }
        let Some(slot) = self
            .targets
            .buttons
            .0
            .get()
            .and_then(|slot| slot.shown.lock().unwrap().upgrade())
        else {
            return;
        };
        let version = self.targets.version.load(Ordering::Acquire);
        let shown = slot.lock().unwrap();
        #[cfg(feature = "slider")]
        let shown = {
            let mut shown = shown;
            shown.pressed = C::RANGE_CONTROLS && host.view().slider.is_some();
            shown
        };
        if shown.version == version && shown.focus == host.focus() {
            return;
        }
        let previous = shown.items.clone();
        drop(shown);
        let scene = host.snapshot();
        let grid = Grid::new(host.size(), self.shown);
        let mounted: HashMap<_, _> = previous
            .controls
            .iter()
            .map(|b| (b.id.node, b.id))
            .collect();
        #[cfg(feature = "slider")]
        let mut ranges = Vec::new();
        let controls: Arc<[Button]> = controls
            .iter()
            .filter_map(|control| {
                let node = control.node;
                let bounds = grid.rect(control.rect.intersect(control.clip));
                if bounds.is_empty() {
                    return None;
                }
                let role = scene.role(node)?;
                let meta = host.companion().nodes.get(&node);
                let item = scene.item(node)?.node;
                match role {
                    _ if command(role, meta.is_some_and(|m| m.has_press), item.flags) => {}
                    #[cfg(feature = "slider")]
                    Role::Slider if C::RANGE_CONTROLS => {}
                    _ => return None,
                }
                if !visible::<C>(scene, node) {
                    return None;
                }
                let session = scene.header.session;
                let generation = item.generation;
                let id = mounted
                    .get(&node)
                    .copied()
                    .filter(|b| b.session == session && b.generation == generation)
                    .filter(|id| previous.same_pattern(*id, role))
                    .unwrap_or(Id {
                        session,
                        node,
                        generation,
                        appeared: version,
                    });
                let name = scene.name(node).filter(|name| !name.is_empty())?;
                #[cfg(feature = "slider")]
                if role == Role::Slider {
                    ranges.push((id, host.slider_value(node)?));
                }
                Some(Button {
                    id,
                    name,
                    shortcuts: meta
                        .and_then(|m| m.aria_keyshortcuts.clone())
                        .unwrap_or_default(),
                    bounds,
                    enabled: item.flags & flag::DISABLED == 0,
                    focused: host.focus() == Some(node),
                })
            })
            .collect();
        let mut shown = slot.lock().unwrap();
        shown.version = version;
        shown.focus = host.focus();
        let items = Items {
            controls,
            #[cfg(feature = "slider")]
            ranges: ranges.into(),
        };
        if shown.items != items {
            shown.items = items;
            #[cfg(feature = "slider")]
            shown.buttons.take();
            #[cfg(windows)]
            if shown.window != 0 {
                let window = shown.window;
                drop(shown);
                win32::access::changed(window);
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/window/reader.rs"]
mod tests;
