//! Publish the visible controls only while an assistive client needs the tree.
use super::*;
use accesskit::{
    Action as Request, ActionData, ActionRequest, Live, Node, NodeId, Role, TextPosition,
    TextSelection, TreeId, TreeInfo, TreeUpdate,
};
use accesskit_unix::Adapter;
use exact_scene::state;

#[derive(Default)]
struct ScrollUpdates {
    next: Option<Instant>,
    pending: bool,
}

impl ScrollUpdates {
    fn deadline(&self) -> Option<Instant> {
        self.next.filter(|_| self.pending)
    }

    fn publish(&mut self, passive: bool, now: Instant) -> bool {
        self.pending = passive && self.next.is_some_and(|at| now < at);
        if self.pending {
            return false;
        }
        self.next = passive.then(|| now + Duration::from_millis(32));
        true
    }
}

fn pressable(role: exact_scene::Role, name: &str) -> Node {
    use exact_scene::Role as Authored;
    let role = match role {
        Authored::Link => Role::Link,
        Authored::Tab => Role::Tab,
        Authored::Radio => Role::RadioButton,
        Authored::Checkbox => Role::CheckBox,
        Authored::Switch => Role::Switch,
        Authored::Option => Role::ListBoxOption,
        Authored::Menuitem => Role::MenuItem,
        Authored::Menuitemcheckbox => Role::MenuItemCheckBox,
        Authored::Menuitemradio => Role::MenuItemRadio,
        Authored::Treeitem => Role::TreeItem,
        Authored::Row => Role::Row,
        Authored::Gridcell => Role::GridCell,
        _ => Role::Button,
    };
    named(role, name)
}

/// Whether the name of a control says all the labels inside it. A row has cells, which are read one by one.
fn speaks(c: &Control) -> bool {
    let button = matches!(c.kind, Kind::Button | Kind::Pressable);
    let item = c.kind == Kind::Box && (c.presses_itself() || structure(c.role).is_some());
    button || item && c.role.control() && c.role.from_content()
}

/// The roles that say how a box's contents belong together.
fn structure(role: exact_scene::Role) -> Option<Role> {
    match role {
        exact_scene::Role::Figure => Some(Role::Figure),
        role => native::structures(role).map(|(_, role)| role),
    }
}

/// Describe a control, or leave it out when it adds nothing to its contents.
fn describe(model: &Model, c: &Control) -> Option<Node> {
    let name = if c.name.is_empty() { &c.title } else { &c.name };
    let mut node = match c.kind {
        Kind::Field => {
            let role = match c.role {
                exact_scene::Role::Searchbox => Role::SearchInput,
                _ => Role::TextInput,
            };
            let mut field = named(role, name);
            field.set_value(model.field_value(c));
            if let Some(hint) = &c.meta.placeholder {
                field.set_placeholder(hint.as_str());
            }
            field
        }
        Kind::Button | Kind::Pressable => pressable(c.role, name),
        _ if c.presses_itself() => pressable(c.role, name),
        Kind::Text if c.photo.is_none() && structure(c.role).is_none() => named(Role::Label, name),
        _ => {
            let picture = c.photo.as_ref().map(|_| Role::Image);
            let mut group = Node::new(picture.or_else(|| structure(c.role))?);
            if !name.is_empty() {
                group.set_label(name.as_str());
            }
            group
        }
    };
    if c.role == exact_scene::Role::Toolbar {
        node.set_orientation(match c.state & exact_scene::state::VERTICAL != 0 {
            true => accesskit::Orientation::Vertical,
            false => accesskit::Orientation::Horizontal,
        });
    }
    let has = |bit| c.state & bit != 0;
    if !c.enabled || has(state::ARIADISABLED) {
        node.set_disabled();
    }
    let selects = [Role::Tab, Role::TreeItem, Role::ListBoxOption];
    if selects.contains(&node.role()) || has(state::SELECTED) {
        node.set_selected(has(state::SELECTED));
    }
    let toggles = [
        Role::RadioButton,
        Role::CheckBox,
        Role::Switch,
        Role::MenuItemCheckBox,
        Role::MenuItemRadio,
    ];
    if toggles.contains(&node.role()) || c.meta.toggle || has(state::PRESSED) {
        node.set_toggled(has(state::CHECKED | state::PRESSED).into());
    }
    if has(state::EXPANDED | state::COLLAPSED) {
        node.set_expanded(has(state::EXPANDED));
    }
    if has(state::BUSY) {
        node.set_busy();
    }
    if has(state::INVALID) {
        node.set_invalid(accesskit::Invalid::True);
    }
    if let Some(facts) = c.meta.widget.as_deref() {
        // AccessKit counts from 0 and AT-SPI from 1.
        if let Some(index) = usize::try_from(facts.position)
            .ok()
            .and_then(|n| n.checked_sub(1))
        {
            node.set_position_in_set(index);
        }
        if facts.multiselectable == Some(true) {
            node.set_multiselectable();
        }
        if facts.read_only == Some(true) {
            node.set_read_only();
        }
        if let Some(name) = &facts.role_description {
            node.set_role_description(name.as_str());
        }
    }
    Some(node)
}

fn named(role: Role, name: &str) -> Node {
    let mut node = Node::new(role);
    if role == Role::Label {
        node.set_value(name);
    } else {
        node.set_label(name);
        node.add_action(Request::Focus);
        if !matches!(role, Role::TextInput | Role::SearchInput) {
            node.add_action(Request::Click);
        }
    }
    node
}

const ROOT: NodeId = NodeId(1);
const PANE: NodeId = NodeId(2);

// When focus returns to the window, a reader can treat text inserted in
// its immediate child as typing and silently move focus to that field.
fn group_fields(root: &mut Node, nodes: &mut Vec<(NodeId, Node)>, has_fields: bool) {
    if has_fields {
        let mut pane = Node::new(Role::Pane);
        pane.set_bounds(root.bounds().expect("window bounds"));
        pane.set_children(root.children());
        root.set_children([PANE]);
        nodes.insert(0, (PANE, pane));
    }
}

#[derive(Clone)]
struct Notify(Sender<Option<ActionRequest>>, Waker);
impl accesskit::ActivationHandler for Notify {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        let _ = self.0.send(None);
        self.1.wake_by_ref();
        None
    }
}
impl accesskit::ActionHandler for Notify {
    fn do_action(&mut self, r: ActionRequest) {
        let _ = self.0.send(Some(r));
        self.1.wake_by_ref();
    }
}
impl accesskit::DeactivationHandler for Notify {
    fn deactivate_accessibility(&mut self) {}
}

// A field keeps its accessible identity across edits. A selection refers
// to the particular text and editor that were exposed to the reader.
pub(super) struct Field {
    run: NodeId,
    // The byte start of each run, followed by the end of the value.
    starts: Vec<usize>,
    session: Option<u64>,
    value: String,
}

// The reader narrows both word offsets and positions within a run to a byte.
pub(super) const RUN: usize = u8::MAX as usize;

fn unplaced(value: &str) -> Vec<(usize, Node)> {
    std::iter::once(0)
        .chain(value.char_indices().step_by(RUN).skip(1).map(|(i, _)| i))
        .map(|i| (i, Node::new(Role::TextRun)))
        .collect()
}

impl Field {
    fn selected_bytes(&self, selection: TextSelection) -> Option<(usize, usize)> {
        let offset = |position: TextPosition| {
            let index = usize::try_from(position.node.0.checked_sub(self.run.0)?).ok()?;
            let end = *self.starts.get(index.checked_add(1)?)?;
            let mut chars = self.value[self.starts[index]..end].chars();
            if position.character_index > 0 {
                chars.nth(position.character_index - 1)?;
            }
            Some(end - chars.as_str().len())
        };
        Some((offset(selection.anchor)?, offset(selection.focus)?))
    }

    fn expose(
        &self,
        node: &mut Node,
        editor: Option<&Editor>,
        runs: Vec<(usize, Node)>,
        out: &mut Vec<(NodeId, Node)>,
    ) {
        let len = self.value.chars().count();
        let mut word_starts = interaction::word_starts(&self.value, len);
        let mut first = 0;
        for (index, (start, mut text)) in runs.into_iter().enumerate() {
            let id = NodeId(self.run.0 + index as u64);
            let part = &self.value[start..self.starts[index + 1]];
            text.set_value(part);
            let lengths = part.chars().map(|c| c.len_utf8() as u8);
            text.set_character_lengths(lengths.collect::<Vec<_>>());
            let end = first + text.character_lengths().len();
            let mut words = Vec::new();
            while word_starts.last().is_some_and(|&i| i < end) {
                words.push((word_starts.pop().unwrap() - first) as u8);
            }
            text.set_word_starts(words);
            if first > 0 {
                text.set_previous_on_line(NodeId(id.0 - 1));
            }
            if end < len {
                text.set_next_on_line(NodeId(id.0 + 1));
            }
            first = end;
            node.push_child(id);
            out.push((id, text));
        }
        if !node.is_disabled() {
            node.add_action(Request::SetTextSelection);
            node.add_action(Request::SetValue);
        }
        if let Some(editor) = editor {
            let position = |i| {
                let ends = &self.starts[1..self.starts.len() - 1];
                let index = ends.partition_point(|&end| end <= i);
                TextPosition {
                    node: NodeId(self.run.0 + index as u64),
                    character_index: self.value[self.starts[index]..i].chars().count(),
                }
            };
            node.set_text_selection(TextSelection {
                anchor: position(editor.anchor),
                focus: position(editor.cursor),
            });
        }
    }
}

pub(super) struct Bridge {
    adapter: Adapter,
    updates: ScrollUpdates,
    requests: mpsc::Receiver<Option<ActionRequest>>,
    shown: Shown,
}
impl Bridge {
    pub fn new(waker: Waker, active: bool) -> Self {
        let (send, requests) = mpsc::channel();
        let n = Notify(send, waker);
        let mut adapter = Adapter::new(n.clone(), n.clone(), n);
        adapter.update_window_focus_state(active);
        Self {
            adapter,
            updates: ScrollUpdates::default(),
            requests,
            shown: Shown::default(),
        }
    }
    pub fn window_focus(&mut self, active: bool) {
        self.adapter.update_window_focus_state(active);
    }
    pub fn changed(&mut self, owner: Target, focus: Option<Hit>, next: Option<Hit>) {
        let retained = focus.and_then(|hit| self.shown.seen.get(&hit).copied());
        self.shown
            .seen
            .retain(|h, _| !matches!(h,Hit::Row(t,_) if *t==owner));
        if let (Some(id), Some(to)) = (retained, next) {
            self.shown.seen.insert(to, id);
        }
    }
    pub fn publish(&mut self, model: &Model, passive: bool) {
        let throttle = passive && !self.shown.seen.is_empty();
        if !self.updates.publish(throttle, Instant::now()) {
            return;
        }
        // Only an active adapter repopulates the current identities.
        let previous = std::mem::take(&mut self.shown.seen);
        let fields = std::mem::take(&mut self.shown.fields);
        self.adapter
            .update_if_active(|| self.shown.tree(model, &previous, fields));
    }
}

/// The identities in the tree that an assistive client last read.
pub(super) struct Shown {
    seen: HashMap<Hit, NodeId>,
    fields: HashMap<Target, Field>,
    last_id: u64,
}

impl Default for Shown {
    fn default() -> Self {
        Self {
            seen: HashMap::new(),
            fields: HashMap::new(),
            last_id: PANE.0,
        }
    }
}

impl Shown {
    pub(super) fn tree(
        &mut self,
        model: &Model,
        previous: &HashMap<Hit, NodeId>,
        mut fields: HashMap<Target, Field>,
    ) -> TreeUpdate {
        let mut root = model.accessible_window();
        let w = model.viewport.0;
        let mut nodes = Vec::new();
        let mut focus = ROOT;
        let mut allocate = |count: usize| {
            let first = NodeId(self.last_id + 1);
            self.last_id += count as u64;
            first
        };
        // The node that contains each placed control, by its position in `nodes`.
        let mut owners: Vec<Option<usize>> = Vec::with_capacity(model.placed.len());
        let mut add = |hit: Hit, mut node: Node, r: Rect, owner: Option<usize>| {
            let id = previous.get(&hit).copied().unwrap_or_else(|| allocate(1));
            let origin = (f64::from(r.x), f64::from(r.y));
            let size = (f64::from(r.w), f64::from(r.h));
            node.set_bounds(accesskit::Rect::from_origin_size(origin, size));
            if Some(hit) == model.focused {
                focus = id;
            }
            let role = node.role();
            let field = matches!(role, Role::TextInput | Role::SearchInput);
            if let (Hit::Control(target), true) = (hit, field) {
                let editor = model.editor.as_ref().filter(|e| e.target == target);
                let value = node.value().unwrap_or_default();
                let session = editor.map(|e| e.session);
                let placed = model.fields.borrow();
                let painted = placed
                    .get(&target)
                    .filter(|_| editor.is_none_or(|e| e.mark.is_none()));
                let runs = painted
                    .and_then(|f| f.locate(value))
                    .unwrap_or_else(|| unplaced(value));
                let mut starts = Vec::with_capacity(runs.len() + 1);
                starts.extend(runs.iter().map(|r| r.0));
                starts.push(value.len());
                let field = fields
                    .remove(&target)
                    .filter(|f| f.session == session && f.value == value && f.starts == starts)
                    .unwrap_or_else(|| Field {
                        run: allocate(runs.len()),
                        starts,
                        value: value.to_owned(),
                        session,
                    });
                field.expose(&mut node, editor, runs, &mut nodes);
                self.fields.insert(target, field);
            }
            match owner {
                Some(at) => nodes[at].1.push_child(id),
                None => root.push_child(id),
            }
            self.seen.insert(hit, id);
            nodes.push((id, node));
            nodes.len() - 1
        };
        let back = model.back_button();
        for (tool, r) in model.desk.buttons.place(w as i32, back.is_some()) {
            // Each is named for what it does.
            let name = format!("{tool:?}");
            let (hit, node) = match (tool, back) {
                (display::Tool::Back, Some(hit)) => (hit, named(Role::Button, &name)),
                _ => {
                    let mut node = Node::new(Role::Button);
                    node.set_label(name);
                    node.add_action(Request::Click);
                    (Hit::Tool(tool), node)
                }
            };
            add(hit, node, r, None);
        }
        // A new node with live text is read aloud once.
        for (i, (_, urgent, message)) in model.frame.live.iter().enumerate() {
            let mut node = named(Role::Label, message);
            node.set_live(if *urgent {
                Live::Assertive
            } else {
                Live::Polite
            });
            let hit = Hit::Said(model.frame.receipt.id, i);
            add(hit, node, Rect::new(0, 0, 0, 0), None);
        }
        // The size of the sets in each element, or none where they differ. AT-SPI gives an
        // element's size to everything inside it, so the window never has one.
        let mut sizes: HashMap<usize, Option<usize>> = HashMap::new();
        // The role of the control around each one that is read by its own name, without the labels inside it.
        let mut speakers = vec![None; model.placed.len()];
        for (at, p) in model.placed.iter().enumerate() {
            let c = &model.frame.controls[p.index];
            let owner = p.under.and_then(|i| owners[i]);
            owners.push(owner);
            if let Some(under) = p.under {
                let above = &model.frame.controls[model.placed[under].index];
                let speaker = Some(above.role)
                    .filter(|_| speaks(above))
                    .or(speakers[under]);
                speakers[at] = speaker.filter(|_| !crate::paint::read_apart(speaker, Some(c.role)));
            }
            if p.clip.is_empty() || c.hidden || (speakers[at].is_some() && !c.interactive()) {
                continue;
            }
            if let Some(data) = c.port.as_ref().and_then(|p| p.program.as_ref()) {
                let node = describe(model, c).unwrap_or_else(|| Node::new(Role::List));
                let list = add(Hit::Control(c.target), node, p.clip, owner);
                sizes.insert(list, Some(data.rows.len()));
                let h = data.height;
                let top = model.top(c.target);
                for i in data.visible(top, p.rect.h) {
                    let mut node = named(Role::Button, data.rows.at(i).name());
                    node.set_position_in_set(i);
                    let r = Rect::new(p.rect.x, p.rect.y + i as i32 * h - top, p.rect.w, h);
                    let hit = Hit::Row(c.target, i);
                    add(hit, node, r.intersect(p.clip), Some(list));
                }
                continue;
            }
            if let Some(node) = describe(model, c) {
                owners[at] = Some(add(Hit::Control(c.target), node, p.clip, owner));
                let written = c.meta.widget.as_ref().and_then(|facts| facts.size);
                if let Some((owner, size)) = owner.zip(written) {
                    // An item with an unknown total leaves the whole set without one.
                    let size = usize::try_from(size).ok();
                    let set = sizes.entry(owner).or_insert(size);
                    if *set != size {
                        *set = None;
                    }
                }
            }
        }
        for (at, size) in sizes {
            if let Some(size) = size {
                nodes[at].1.set_size_of_set(size);
            }
        }
        group_fields(&mut root, &mut nodes, !self.fields.is_empty());
        nodes.insert(0, (ROOT, root));
        TreeUpdate {
            nodes,
            tree: Some(TreeInfo::new(ROOT)),
            tree_id: TreeId::ROOT,
            focus,
        }
    }
}
impl Model {
    pub(super) fn accessible_window(&self) -> Node {
        let mut root = Node::new(Role::Window);
        root.set_label(self.title());
        let (w, h) = self.viewport;
        let top = -f64::from(self.header);
        root.set_bounds(accesskit::Rect::new(0., top, w.into(), h.into()));
        root
    }

    pub fn access_deadline(&self) -> Option<Instant> {
        self.bridge.as_ref()?.updates.deadline()
    }
    pub fn accessibility(&mut self) {
        if self
            .access_deadline()
            .is_some_and(|at| Instant::now() >= at)
        {
            self.publish_access(true);
        }
        while let Some(request) = self
            .bridge
            .as_ref()
            .and_then(|b| b.requests.try_recv().ok())
        {
            // Activation needs the tree for the current frame. Reconcile pending
            // row changes before resolving an action by its original identity.
            if request.is_none() || self.dirty || self.access_deadline().is_some() {
                self.publish_access(false);
            }
            let Some(r) = request else { continue };
            if r.target_tree != TreeId::ROOT {
                continue;
            }
            let Some(bridge) = &self.bridge else { return };
            let target = bridge
                .shown
                .seen
                .iter()
                .find(|(_, id)| **id == r.target_node);
            let Some((&hit, _)) = target else { continue };
            if let Hit::Control(t) = hit {
                let controls = &self.frame.controls;
                let enabled = |c: &Control| c.target == t && c.enabled && !c.hidden;
                if !controls.iter().any(|c| enabled(c) && c.interactive()) {
                    continue;
                }
            }
            match (r.action, hit, r.data) {
                (
                    Request::SetTextSelection,
                    Hit::Control(t),
                    Some(ActionData::SetTextSelection(s)),
                ) => {
                    let range = bridge
                        .shown
                        .fields
                        .get(&t)
                        .and_then(|f| f.selected_bytes(s));
                    let Some((anchor, cursor)) = range else {
                        continue;
                    };
                    self.keyboard_focus = true;
                    self.focus(Some(hit));
                    if let Some(e) = self.editor.as_mut().filter(|e| e.target == t) {
                        self.dirty |= e.cancel_mark();
                        self.dirty |= e.select(anchor, cursor);
                    }
                }
                (Request::SetValue, Hit::Control(t), Some(ActionData::Value(value))) => {
                    self.focus(Some(hit));
                    if let Some(e) = self.editor.as_mut().filter(|e| e.target == t) {
                        self.dirty |= e.cancel_mark();
                        e.select(0, e.value.len());
                        self.commit_text((0, 0), Some(&value));
                    }
                }
                (Request::Click, Hit::Tool(_), _) => self.activate(hit),
                (Request::Focus, _, _) => {
                    self.keyboard_focus = true;
                    self.focus(Some(hit));
                }
                (Request::Click, _, _) => {
                    self.focus(Some(hit));
                    if self.editor.is_none() {
                        self.activate(hit);
                    }
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
#[path = "access_tests.rs"]
mod tests;
