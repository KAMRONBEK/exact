//! The displayed page as assistive technology reads it (LLP 1271.006).
//!
//! The engine thread builds a tree only while a client holds a [`Watch`]. The
//! window's half is `win32/tree.rs`.
use super::*;
#[cfg(feature = "toggles")]
use display::host::choosing::{colour, Choice};
use display::{
    bars::Axis,
    frame::Grid,
    paint::{read_apart, Control},
    Rect,
};
use exact_scene::{flag, state, Authored, Kind as SceneKind, Role, Snapshot, Text};
use std::{
    collections::HashSet,
    sync::{Mutex, Weak},
};

/// The same element in every frame until the page removes it.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id {
    pub session: u64,
    pub node: u32,
    pub generation: u32,
    pub(super) opening: u64,
}

impl Id {
    pub(crate) fn of<C: Sources>(host: &Host<C>, node: u32) -> Option<Self> {
        let scene = host.snapshot();
        Some(Self {
            session: scene.header.session,
            node,
            generation: scene.item(node)?.node.generation,
            opening: 0,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Text,
    Heading(u8),
    Button,
    Link,
    Tab,
    Radio,
    /// A checkbox or a switch.
    Toggle,
    Slider,
    /// A spinbutton that the app draws itself.
    Spin,
    /// A select.
    Choice,
    Image,
    Field {
        secure: bool,
    },
    Progress,
    /// A list, or a list box of options.
    List,
    Row,
    /// An option of the app's own list box.
    Option,
    Tree,
    TreeItem,
    /// A row of a grid that has a press. Its cells are elements of their own.
    GridRow,
    /// A cell of a grid that has a press.
    Cell,
    MenuItem,
    MenuCheckbox,
    MenuRadio,
    Dialog,
    Scroller,
    /// An `iframe`. Its content is that of another window.
    Page,
    Group,
}

impl Kind {
    pub fn presses(self) -> bool {
        use Kind::*;
        matches!(
            self,
            Button
                | Link
                | Tab
                | Radio
                | Toggle
                | Option
                | TreeItem
                | GridRow
                | Cell
                | MenuItem
                | MenuCheckbox
                | MenuRadio
        )
    }

    /// Whether UI Automation reads it as on or off.
    pub fn toggles(self) -> bool {
        matches!(self, Kind::Toggle | Kind::MenuCheckbox)
    }

    /// The states that select it, for a kind that UI Automation reads as selected or not.
    fn selected_by(self) -> Option<u32> {
        match self {
            Kind::Tab | Kind::Option | Kind::TreeItem | Kind::GridRow | Kind::Cell => {
                Some(state::SELECTED)
            }
            Kind::Radio | Kind::MenuRadio => Some(state::SELECTED | state::CHECKED),
            _ => None,
        }
    }
}

/// Where an item of a tree is. Each number starts at 1.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Place {
    pub level: u32,
    /// Among the items of its branch.
    pub position: u32,
    pub size: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    pub id: Id,
    pub kind: Kind,
    pub name: String,
    /// A field's text, a select's option or the words for a spinbutton's number. A password has none.
    pub value: Option<String>,
    /// A file button’s selection or a colour, and the text that `aria-describedby` names.
    pub description: String,
    /// The keys that press it, as `aria-keyshortcuts` spells them.
    pub keys: Option<String>,
    /// Only an item of a tree has one.
    pub place: Option<Place>,
    /// Value, minimum, maximum and two steps. Progress has no steps. A spinbutton can have infinite
    /// limits.
    pub range: Option<[f64; 5]>,
    /// Horizontal and vertical scroll percentages and visible shares.
    pub scroll: Option<[Scroll; 2]>,
    /// The visible part in client pixels. It is empty when scrolled away.
    pub bounds: Rect,
    /// The bits of `exact_scene::state` that the page set.
    pub state: u32,
    pub enabled: bool,
    pub multiline: bool,
    /// A field with `role="combobox"`.
    pub combo: bool,
    /// A field that shows its text but takes none.
    pub read_only: bool,
    pub focusable: bool,
    /// It has the focus, or the element with the focus names it with `aria-activedescendant`.
    pub focused: bool,
    pub parent: Option<u32>,
    /// Indexes into the tree, in reading order.
    pub children: Vec<u32>,
}

impl Element {
    /// Whether UI Automation reads it as selected. None when it says nothing about that, as for a
    /// part of a grid that is not selected: the page does not say that it can be.
    pub fn selected(&self) -> Option<bool> {
        let on = self.state & self.kind.selected_by()? != 0;
        (on || !matches!(self.kind, Kind::GridRow | Kind::Cell)).then_some(on)
    }
}

/// One frame's elements in reading order. A parent comes before its children.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tree {
    pub items: Vec<Element>,
    /// Covered dialogs remain open even while absent from the accessible tree.
    pub(super) dialogs: Vec<Id>,
    index: HashMap<u32, u32>,
    /// Only elements with more than one painted rectangle need a finer hit test.
    fragments: HashMap<u32, Vec<Rect>>,
    /// The buttons that `aria-actions` names, by the node of the element that names them.
    actions: HashMap<u32, Vec<Id>>,
    /// The element that keeps the focus while it names another as the active one.
    keeper: Option<Id>,
    /// What `aria-controls` names on such elements, such as a list of options.
    controls: HashMap<u32, Vec<Id>>,
    /// The hints of fields that have another name.
    hints: HashMap<u32, String>,
}

impl Tree {
    pub fn at(&self, id: Id) -> Option<&Element> {
        self.items.get(self.place(id)? as usize)
    }

    pub fn place(&self, id: Id) -> Option<u32> {
        let at = *self.index.get(&id.node)?;
        (self.items[at as usize].id == id).then_some(at)
    }

    pub fn roots(&self) -> impl DoubleEndedIterator<Item = u32> + '_ {
        let all = 0..self.items.len() as u32;
        all.filter(|&i| self.items[i as usize].parent.is_none())
    }

    /// Whether an element offers buttons.
    pub fn has_actions(&self) -> bool {
        !self.actions.is_empty()
    }

    /// The buttons whose presses this element offers now.
    pub fn actions(&self, id: Id) -> impl Iterator<Item = &Element> {
        let named = self.at(id).and_then(|e| self.actions.get(&e.id.node));
        named.into_iter().flatten().filter_map(|&id| self.at(id))
    }

    /// Whether this element has the focus and names another as the active one.
    pub fn defers(&self, id: Id) -> bool {
        self.keeper == Some(id)
    }

    /// Whether the element with the focus names another as the active one.
    pub fn has_keeper(&self) -> bool {
        self.keeper.is_some()
    }

    /// The hint of a field, if its name has other words.
    pub fn hint(&self, id: Id) -> Option<&str> {
        self.at(id)?;
        self.hints.get(&id.node).map(String::as_str)
    }

    /// The elements that this one controls.
    pub fn controls(&self, id: Id) -> impl Iterator<Item = &Element> {
        let named = self.at(id).and_then(|e| self.controls.get(&e.id.node));
        named.into_iter().flatten().filter_map(|&id| self.at(id))
    }

    /// Whether an element, its hint, or what it controls is not as it was in `before`.
    pub fn changed(&self, before: &Tree, id: Id) -> bool {
        let controls = |tree: &Tree| tree.controls(id).map(|e| e.id).collect::<Vec<_>>();
        before.at(id) != self.at(id)
            || before.hint(id) != self.hint(id)
            || controls(before) != controls(self)
    }

    /// The deepest element at a point of the window.
    pub fn hit(&self, x: i32, y: i32) -> Option<&Element> {
        self.items.iter().rev().find(|e| {
            e.bounds.contains(x, y)
                && self
                    .fragments
                    .get(&e.id.node)
                    .is_none_or(|parts| parts.iter().any(|r| r.contains(x, y)))
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scroll {
    pub position: Option<f64>,
    pub view: f64,
}

impl Scroll {
    fn read((at, limit, size): (f32, f32, f32)) -> Self {
        let limit = f64::from(limit);
        let size = f64::from(size);
        Self {
            position: (limit > 0.).then(|| 100. * f64::from(at) / limit),
            view: if limit > 0. {
                100. * size / (size + limit)
            } else {
                100.
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Movement {
    Percent(f64),
    Line(f32),
    Page(f32),
}

/// What a client asks of one element.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Press,
    /// Close what this element expanded.
    Collapse,
    /// Open or close the list of a field with `role="combobox"`.
    Unfold(bool),
    CloseDialog,
    Focus,
    Show,
    Write(String),
    Slide(f64),
    Spin(f64),
    Scroll([Option<Movement>; 2]),
    #[cfg(feature = "toggles")]
    Choose(Choice),
    #[cfg(feature = "toggles")]
    Colour(String),
}

pub(super) struct Request {
    id: Id,
    pub action: Action,
}

#[derive(Default)]
struct Shown {
    tree: Arc<Tree>,
    /// Whether an element of the app has `aria-actions`, and whether one has
    /// `aria-activedescendant`, once a tree is built.
    names: Option<Names>,
    #[cfg(windows)]
    window: usize,
}

#[derive(Clone, Copy)]
struct Names {
    actions: bool,
    active: bool,
}

#[derive(Default)]
pub(super) struct Slot {
    watcher: Mutex<Weak<Mutex<Shown>>>,
    #[cfg(feature = "drops")]
    pub(super) drops: Option<Box<drops::Slot>>,
}

/// The tree exists while a client holds this.
#[derive(Clone)]
pub struct Watch(Arc<Mutex<Shown>>);

impl Targets {
    /// Send [`Input::Expose`] afterwards to fill the tree of an idle window.
    pub fn watch(&self) -> Watch {
        let mut slot = self.tree.watcher.lock().unwrap();
        let shown = slot.upgrade().unwrap_or_default();
        *slot = Arc::downgrade(&shown);
        Watch(shown)
    }

    /// The engine drops a request whose element the page has removed since.
    pub fn act(&self, id: Id, action: Action) -> Message {
        let mut message = self.capture(Input::Tick);
        message.element = Some(Request { id, action });
        message
    }
}

impl Watch {
    pub fn tree(&self) -> Arc<Tree> {
        self.0.lock().unwrap().tree.clone()
    }

    #[cfg(windows)]
    pub(super) fn notify(&self, window: usize) {
        self.0.lock().unwrap().window = window;
    }
}

impl Viewport {
    /// Keep the places of all elements only while a client reads the page, or a menu or a drag
    /// needs one.
    pub(super) fn follow_readers<C: Sources>(&self, host: &mut Host<C>) {
        // A menu can stand beside a box that nobody presses.
        #[cfg(feature = "tray")]
        let beside = host.menu_anchor().is_some();
        #[cfg(not(feature = "tray"))]
        let beside = false;
        #[cfg(feature = "drops")]
        let beside = beside
            || self
                .targets
                .tree
                .drops
                .as_ref()
                .is_some_and(|slot| slot.aims());
        host.keep_places(
            beside
                || cfg!(feature = "authored-tests")
                || self.targets.tree.watcher.lock().unwrap().strong_count() > 0,
        );
    }

    /// Describe the frame that has just been shown, while `host` still holds it.
    pub(super) fn publish_tree<C: Sources>(&self, host: &Host<C>, places: &[Control]) {
        let Some(slot) = self.targets.tree.watcher.lock().unwrap().upgrade() else {
            return;
        };
        // Hiding the last element publishes an empty tree to existing clients.
        let grid = Grid::new(host.size(), self.shown);
        let written = |node| {
            #[cfg(feature = "forms")]
            return self.forms.text(node).map(str::to_owned);
            #[cfg(not(feature = "forms"))]
            None::<String>.filter(|_: &String| node == 0)
        };
        let names = || Names {
            actions: host.has_access_actions(),
            active: host.has_active_descendants(),
        };
        let names = *slot.lock().unwrap().names.get_or_insert_with(names);
        let tree = build(host, &written, grid, places, names);
        let mut shown = slot.lock().unwrap();
        if *shown.tree == tree {
            return;
        }
        shown.tree = Arc::new(tree);
        #[cfg(windows)]
        if shown.window != 0 {
            let window = shown.window;
            drop(shown);
            win32::tree::changed(window);
        }
    }

    pub(super) fn act<C: Sources>(
        &mut self,
        host: &mut Host<C>,
        request: Request,
    ) -> Result<(), String> {
        let node = request.id.node;
        let live = host.snapshot().header.session == request.id.session
            && host.live_generation(node) == Some(request.id.generation);
        if !live {
            return Ok(());
        }
        match request.action {
            Action::Show => host.show_node(node),
            _ if !host.usable(node) => (),
            // A press on the button of a menu would also run its action.
            #[cfg(feature = "tray")]
            Action::Collapse if host.unfolds(node).is_some() => host.fold(node),
            Action::Press | Action::Collapse => host.press(node)?,
            Action::Unfold(open) => host.unfold(node, open)?,
            Action::CloseDialog => host.request_dialog_close(node, request.id.opening)?,
            Action::Scroll(moves) => {
                // Resolve relative moves here so successive calls before a paint add up.
                for axis in [Axis::Across, Axis::Down] {
                    let asked = moves[axis as usize].zip(host.extent(node, axis));
                    let Some((motion, (_, limit, size))) = asked else {
                        continue;
                    };
                    let line = display::font::LINE as f32;
                    match motion {
                        Movement::Percent(p) => {
                            host.seek(node, axis, (p * f64::from(limit) / 100.) as f32)
                        }
                        Movement::Line(by) => host.travel(node, axis, by * line),
                        Movement::Page(by) => host.travel(node, axis, by * (size - line).max(line)),
                    }
                }
            }
            Action::Spin(value) => host.spin(node, value)?,
            Action::Focus => {
                host.set_focus(Some(node));
                host.show_node(node);
            }
            #[cfg(feature = "toggles")]
            Action::Choose(choice) => host.choose(node, &choice)?,
            #[cfg(feature = "toggles")]
            Action::Colour(value) => host.pick_colour(node, value)?,
            #[cfg(feature = "toggles")]
            Action::Write(title) if host.choices(node).is_some() => {
                let all = host.choices(node).unwrap().options;
                if let Some(choice) = all.iter().find(|c| c.lines().0 == title) {
                    host.choose(node, choice)?;
                }
            }
            #[cfg(feature = "forms")]
            Action::Write(text) => self.forms.write(host, node, text)?,
            #[cfg(not(feature = "forms"))]
            Action::Write(_) => (),
            #[cfg(not(feature = "slider"))]
            Action::Slide(_) => (),
            #[cfg(feature = "slider")]
            Action::Slide(value) => {
                host.set_slider_value(node, value)?;
            }
        }
        host.settle()
    }
}

/// The text shown inside a node. Runs of one paragraph join, and paragraphs do not.
pub(super) fn visible_text<C: Sources>(host: &Host<C>, node: u32) -> String {
    let mut all = String::new();
    let scene = host.snapshot();
    let hides = |id| host.hides(id) || scene.named_apart(node, id);
    words(scene, &hides, node, &mut all);
    // A paragraph with no shown text leaves its separator behind.
    all.truncate(all.trim_end().len());
    all
}

pub(super) fn words(scene: &Snapshot, hides: &dyn Fn(u32) -> bool, node: u32, out: &mut String) {
    let kind = |id: u32| scene.item(id).and_then(|i| SceneKind::of(i.node.kind));
    let text = |id: Option<u32>| id.and_then(kind) == Some(SceneKind::Text);
    if text(Some(node)) && !text(scene.parent(node)) && !out.is_empty() && !out.ends_with(' ') {
        out.push(' ');
    }
    if let Some((_, own)) = scene.row::<Text>(node) {
        out.push_str(own);
    }
    for &child in scene.item(node).map_or(&[][..], |i| &i.children) {
        let authored = scene.row::<Authored>(child);
        if authored.is_none_or(|(r, _)| r.state & (state::HIDDEN | state::DISPLAYNONE) == 0)
            && !hides(child)
        {
            words(scene, hides, child, out);
        }
    }
}

fn build<C: Sources>(
    host: &Host<C>,
    written: &impl Fn(u32) -> Option<String>,
    grid: Grid,
    painted: &[Control],
    names: Names,
) -> Tree {
    let mut tree = Tree::default();
    for (name, opening) in host.dialog_openings() {
        if let Some(mut id) = host.dialog_node(name).and_then(|node| Id::of(host, node)) {
            id.opening = opening;
            tree.dialogs.push(id);
        }
    }
    let mut places = HashMap::with_capacity(painted.len());
    for c in painted {
        let rect = grid.rect(c.rect.intersect(c.clip));
        places
            .entry(c.node)
            .and_modify(|bounds: &mut Rect| {
                tree.fragments
                    .entry(c.node)
                    .or_insert_with(|| vec![*bounds])
                    .push(rect);
                if !rect.is_empty() {
                    *bounds = if bounds.is_empty() {
                        rect
                    } else {
                        bounds.span(rect)
                    };
                }
            })
            .or_insert(rect);
    }
    let scene = host.snapshot();
    let companion = host.companion();
    let index = std::cell::OnceCell::new();
    let explain = |node: u32, ids: &str, all: &mut String| {
        let named = index.get_or_init(|| {
            let ids = companion.nodes.values();
            let ids = ids.filter_map(|m| m.described_by.as_deref());
            let wanted: HashSet<_> = ids.flat_map(str::split_ascii_whitespace).collect();
            companion.nearest(scene, |id| wanted.contains(id))
        });
        for id in ids.split_ascii_whitespace() {
            if let Some(text) = named.find(scene, node, id) {
                words(scene, &|id| host.hides(id), text, all);
            }
        }
    };
    // The items of each branch of a tree, by the node that holds them.
    let mut branches: HashMap<u32, Vec<u32>> = HashMap::new();
    // A dialog's place in the page is where its author wrote it. What the
    // dialog covers was not painted into `places`.
    let mut stack: Vec<_> = scene
        .roots()
        .iter()
        .rev()
        .map(|&n| (n, None, None, false))
        .collect();
    while let Some((node, parent, mut part, mut off)) = stack.pop() {
        let Some(item) = scene.item(node) else {
            continue;
        };
        let authored = scene.row::<Authored>(node).map(|(row, _)| *row);
        let states = authored.map_or(0, |row| row.state);
        #[cfg(feature = "tray")]
        let states = match host.unfolds(node) {
            Some(true) => states & !state::COLLAPSED | state::EXPANDED,
            Some(false) => states & !state::EXPANDED | state::COLLAPSED,
            None => states,
        };
        if states & (state::HIDDEN | state::DISPLAYNONE) != 0 || host.hides(node) {
            continue;
        }
        // `aria-disabled` holds for the controls in the element too.
        off |= states & state::ARIADISABLED != 0;
        let mut inside = parent;
        // A heading or control speaks for its contents, but a tree item does not speak for the
        // items in it. A control inside another takes its own input, and a part with its own
        // tabindex takes the focus, so a reader needs an element for each.
        let reach = flag::PRESSABLE | flag::EDITABLE | flag::FOCUSABLE;
        part = part.filter(|&speaker| !read_apart(speaker, scene.role(node)));
        let place = places.get(&node).filter(|_| {
            part.is_none()
                || item.node.flags & reach != 0
                || host.text_action(node)
                || companion.node(node).is_some_and(|m| m.tab_index.is_some())
        });
        if let Some((kind, name)) = place.and_then(|_| describe(host, node)) {
            let bounds = *place.unwrap();
            let mut id = Id::of(host, node).unwrap();
            if kind == Kind::Dialog {
                if let Some(top) = tree.dialogs.last().filter(|top| top.node == node) {
                    id = *top;
                }
            }
            let facts = companion.node(node);
            let spin = facts.and_then(|m| m.widget.as_ref()?.spin.as_ref());
            let value = match kind {
                Kind::Spin => spin.map(|s| s.words()),
                Kind::Field { secure: false } => Some(written(node).unwrap_or_default()),
                #[cfg(feature = "toggles")]
                Kind::Choice => host
                    .choices(node)
                    .and_then(|c| Some(c.options.get(c.selected?)?.lines().0.to_owned())),
                _ => None,
            };
            let range = match (kind, authored) {
                #[cfg(feature = "slider")]
                (Kind::Slider, _) => host
                    .slider_value(node)
                    .map(|s| [s.value, s.min, s.max, s.small_change, s.large_change]),
                // ARIA has no word for the step of a spinbutton, so this is HTML's for a number.
                (Kind::Spin, _) => spin.and_then(|s| {
                    let (min, max) = (
                        s.min.unwrap_or(-f64::INFINITY),
                        s.max.unwrap_or(f64::INFINITY),
                    );
                    Some([s.now?, min, max, 1., 1.])
                }),
                // The frame carries the filled fraction in millionths.
                (Kind::Progress, Some(row)) if states & state::VALUED != 0 => {
                    Some([f64::from(row.value) / 10_000., 0., 100., 0., 0.])
                }
                _ => None,
            };
            let at = tree.items.len() as u32;
            tree.index.insert(node, at);
            if let Some(parent) = parent {
                tree.items[parent as usize].children.push(at);
            }
            let (level, branch) = match kind {
                Kind::TreeItem => branch(scene, node),
                _ => (0, None),
            };
            if let Some(branch) = branch {
                branches.entry(branch).or_default().push(at);
            }
            let flags = item.node.flags;
            let usable = host.usable(node);
            let mut description = String::new();
            if cfg!(feature = "controls") && SceneKind::of(item.node.kind) == Some(SceneKind::File)
            {
                description.push_str(host.field_text(node));
            }
            #[cfg(feature = "toggles")]
            if SceneKind::of(item.node.kind) == Some(SceneKind::Color) {
                let shown = colour(host.field_text(node)) >> 8;
                description = format!("#{shown:06x}");
            }
            if let Some(ids) = facts.and_then(|m| m.described_by.as_deref()) {
                explain(node, ids, &mut description);
            }
            if let (Kind::Field { .. }, Some(hint)) =
                (kind, facts.and_then(|m| m.placeholder.as_ref()))
            {
                if !hint.is_empty() && *hint != name {
                    tree.hints.insert(node, hint.clone());
                }
            }
            tree.items.push(Element {
                id,
                kind,
                name,
                value,
                place: (level > 0).then_some(Place {
                    level,
                    position: 1,
                    size: 1,
                }),
                range,
                scroll: (flags & flag::SCROLLS != 0).then(|| {
                    // An empty pane has no clip row, but still owns both axes.
                    [Axis::Across, Axis::Down]
                        .map(|axis| Scroll::read(host.extent(node, axis).unwrap_or_default()))
                }),
                bounds,
                state: states,
                enabled: usable && !off,
                description,
                keys: facts.and_then(|m| m.aria_keyshortcuts.clone()),
                multiline: flags & flag::FIELDMULTILINE != 0,
                combo: matches!(kind, Kind::Field { .. })
                    && scene.role(node) == Some(Role::Combobox),
                read_only: facts
                    .and_then(|m| m.preferences.as_ref())
                    .is_some_and(|p| p.read_only),
                focusable: (flags & reach != 0 || host.text_action(node)) && usable,
                focused: host.focus() == Some(node),
                parent,
                children: Vec::new(),
            });
            inside = Some(at);
            // A paragraph keeps its full name. Only its interactive runs have places.
            let whole = kind.presses() && kind != Kind::GridRow
                || matches!(
                    kind,
                    Kind::Text
                        | Kind::Heading(_)
                        | Kind::Image
                        | Kind::Field { .. }
                        | Kind::Progress
                        | Kind::Slider
                        | Kind::Choice
                );
            if whole && SceneKind::of(item.node.kind) != Some(SceneKind::Text) {
                part = Some(scene.role(node));
            }
        }
        stack.extend(
            item.children
                .iter()
                .rev()
                .map(|&child| (child, inside, part, off)),
        );
    }
    for items in branches.values() {
        for (i, &at) in items.iter().enumerate() {
            if let Some(place) = &mut tree.items[at as usize].place {
                (place.position, place.size) = (i as u32 + 1, items.len() as u32);
            }
        }
    }
    let named = match names.actions {
        true => host.access_actions(tree.items.iter().map(|e| e.id.node)),
        false => Vec::new(),
    };
    for (node, buttons) in named {
        let shown = buttons
            .iter()
            .filter_map(|button| Some(&tree.items[*tree.index.get(button)? as usize]));
        let offered: Vec<_> = shown
            .filter(|e| e.enabled && !e.name.trim().is_empty())
            .map(|e| e.id)
            .collect();
        if !offered.is_empty() {
            tree.actions.insert(node, offered);
        }
    }
    if names.active {
        for named in host.active_descendants(tree.items.iter().map(|e| e.id.node)) {
            let place = |node: u32| tree.index.get(&node).map(|&at| at as usize);
            let owner = place(named.owner).unwrap();
            let lists = named.controls.into_iter().filter_map(place);
            let lists: Vec<_> = lists.map(|at| tree.items[at].id).collect();
            let active = named.active.and_then(place);
            if !lists.is_empty() {
                tree.controls.insert(named.owner, lists);
            }
            if let Some(active) = active.filter(|_| tree.items[owner].focused) {
                tree.keeper = Some(tree.items[owner].id);
                tree.items[owner].focused = false;
                tree.items[active].focused = true;
            }
        }
    }
    tree
}

/// The level of an item in its tree, and the node that holds the items beside it. As in a browser, a
/// `group` starts a level. Items directly inside another item are a level of their own too.
fn branch(scene: &Snapshot, item: u32) -> (u32, Option<u32>) {
    let (mut level, mut grouped, mut holder) = (1, false, None);
    let mut above = scene.parent(item);
    while let Some(node) = above {
        let role = scene.role(node);
        match role {
            Some(Role::Group) => (level, grouped) = (level + 1, true),
            Some(Role::Treeitem) => (level, grouped) = (level + u32::from(!grouped), false),
            _ => {}
        }
        if let Some(Role::Group | Role::Treeitem | Role::Tree) = role {
            holder.get_or_insert(node);
        }
        if role == Some(Role::Tree) {
            break;
        }
        above = scene.parent(node);
    }
    (level, holder)
}

/// What an element is, and its name. None passes its children to its parent.
fn describe<C: Sources>(host: &Host<C>, node: u32) -> Option<(Kind, String)> {
    let scene = host.snapshot();
    let item = scene.item(node)?.node;
    let meta = host.companion().nodes.get(&node);
    let tag = meta.and_then(|m| m.semantic_tag.as_deref());
    let label = || {
        let name = scene.name_without(node, |id| host.hides(id));
        name.unwrap_or_default()
    };
    let content = || {
        let name = label();
        if !name.is_empty() {
            return name;
        }
        visible_text(host, node)
    };
    if SceneKind::of(item.kind) == Some(SceneKind::Field) {
        let secure = meta.is_some_and(|m| m.secure);
        let hint = || meta.and_then(|m| m.placeholder.clone()).unwrap_or_default();
        let name = Some(label()).filter(|n| !n.is_empty()).unwrap_or_else(hint);
        return Some((Kind::Field { secure }, name));
    }
    if SceneKind::of(item.kind) == Some(SceneKind::Select) {
        return Some((Kind::Choice, label()));
    }
    if SceneKind::of(item.kind) == Some(SceneKind::Color) {
        let name = Some(label()).filter(|n| !n.is_empty());
        return Some((Kind::Button, name.unwrap_or_else(|| "Choose color".into())));
    }
    #[cfg(feature = "web")]
    if SceneKind::of(item.kind) == Some(SceneKind::WebView) {
        return Some((Kind::Page, label()));
    }
    let nested_text = || {
        let parent = scene.parent(node).and_then(|id| scene.item(id));
        SceneKind::of(item.kind) == Some(SceneKind::Text)
            && parent.is_some_and(|p| SceneKind::of(p.node.kind) == Some(SceneKind::Text))
    };
    let presses = meta.is_some_and(|m| m.has_press);
    let kind = match scene.role(node)? {
        _ if meta.is_some_and(|m| m.href.is_some() || m.has_press && nested_text()) => Kind::Link,
        Role::Heading => {
            let level = scene
                .row::<exact_scene::Heading>(node)
                .map(|(h, _)| h.level);
            let tagged = tag.and_then(|t| t.strip_prefix('h')?.parse().ok());
            Kind::Heading(level.filter(|&l| l > 0).or(tagged).unwrap_or(2).min(9) as u8)
        }
        Role::Tab => Kind::Tab,
        Role::Link => Kind::Link,
        Role::Checkbox | Role::Switch => Kind::Toggle,
        Role::Radio => Kind::Radio,
        Role::Slider => Kind::Slider,
        Role::Spinbutton => Kind::Spin,
        Role::Button => Kind::Button,
        Role::Menuitem => Kind::MenuItem,
        Role::Menuitemcheckbox => Kind::MenuCheckbox,
        Role::Menuitemradio => Kind::MenuRadio,
        Role::Tree => Kind::Tree,
        Role::Treeitem => Kind::TreeItem,
        Role::Image | Role::GraphicsDocument | Role::GraphicsSymbol => Kind::Image,
        Role::Progressbar | Role::Meter => Kind::Progress,
        Role::List | Role::Listbox => Kind::List,
        Role::Option => Kind::Option,
        Role::Listitem => Kind::Row,
        Role::Dialog | Role::Alertdialog => Kind::Dialog,
        _ if tag == Some("dialog") => Kind::Dialog,
        Role::Row if presses => Kind::GridRow,
        Role::Gridcell | Role::Cell | Role::Columnheader | Role::Rowheader if presses => Kind::Cell,
        _ if presses => Kind::Button,
        _ if SceneKind::of(item.kind) == Some(SceneKind::Text) => Kind::Text,
        _ if item.flags & flag::SCROLLS != 0 => Kind::Scroller,
        _ => Kind::Group,
    };
    let live = scene.row::<Authored>(node);
    let live = live.is_some_and(|(r, _)| r.state & (state::LIVEPOLITE | state::LIVEASSERTIVE) != 0);
    let name = match kind {
        Kind::Text | Kind::Heading(_) | Kind::Row => content(),
        kind if kind.presses() => content(),
        Kind::Group if live => content(),
        _ => label(),
    };
    let speaks = match kind {
        // Layout boxes and decoration say nothing.
        Kind::Text | Kind::Image => !name.trim().is_empty(),
        Kind::Group => live || !name.trim().is_empty(),
        _ => true,
    };
    // A reader follows the focus, so what can take it is there without a name too.
    let stops = meta.is_some_and(|m| m.tab_index.is_some());
    (speaks || stops).then_some((kind, name))
}
