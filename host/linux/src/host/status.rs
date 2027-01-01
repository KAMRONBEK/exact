//! Buttons that the system shows outside the window, each with its menu (LLP 1271.005 D7).
#[cfg(feature = "artwork")]
use super::artwork::{Art, Subject};
use super::{bar::Command, *};
use exact_core_engine::{DesktopCommand, TerminalCompanion};
use exact_scene::{flag, state, Authored, Role, Snapshot};
#[cfg(feature = "artwork")]
use std::rc::Rc;

/// A button written with `-exact-menu="status"`.
#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub button: Row,
    /// The button's `title` or, without one, its name.
    pub tip: String,
    /// A press runs an action. Without one it opens the menu.
    pub acts: bool,
    /// `None` is a line between two rows.
    pub menu: Vec<Option<Row>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub node: u32,
    pub generation: u32,
    pub name: String,
    pub enabled: bool,
    pub checked: bool,
}

/// The placed buttons of the applied revision.
#[derive(Default)]
pub(crate) struct Placed {
    status: Vec<Status>,
    pub(super) bar: Vec<Command>,
    /// The icon or row that the person used last, which its action can remove.
    pressed: Option<[u32; 2]>,
}

/// Whether a plan places a button outside the page.
pub fn uses(plan: &Plan) -> bool {
    use exact_core_plan::{native_tables::plan_uses_menu_placement, vocab::PropId, BindingKey};
    if cfg!(feature = "desktop") {
        // GTK draws the menu bar from the commands of the displayed frame.
        return plan_uses_menu_placement(plan, "status");
    }
    let mut bindings = plan.bindings.iter();
    bindings.any(|b| b.is_prop(PropId::MenuPlacement))
}

/// The displayed page that placed buttons are read from.
pub(crate) struct Page<'a> {
    pub snapshot: &'a Snapshot,
    pub companion: &'a TerminalCompanion,
}

/// What a placed button shows.
#[cfg(feature = "artwork")]
#[derive(Clone, Debug, PartialEq)]
pub enum Face {
    Drawn(Rc<Picture>),
    /// The app's picture for this source.
    Given(String),
}

impl Status {
    fn rows(&self) -> impl Iterator<Item = &Row> {
        self.menu.iter().flatten().chain([&self.button])
    }
}

impl Placed {
    #[cfg(all(feature = "tray", feature = "origin"))]
    pub(crate) fn status(&self) -> &[Status] {
        &self.status
    }

    /// Whether the person used an icon or a row of its menu, and not the app's window.
    pub(crate) fn pressed(&self, opener: [u32; 2]) -> bool {
        self.pressed == Some(opener)
    }

    /// Note a press on an icon or a row. Returns whether one still takes it.
    pub(crate) fn press(&mut self, node: u32, generation: u32) -> bool {
        let takes = self.icons().any(|row| row.takes(node, generation));
        if takes {
            self.pressed = Some([node, generation]);
        }
        takes
    }

    /// Follow the applied revision.
    pub(crate) fn follow(&mut self, next: Placed) {
        let pressed = self.pressed;
        *self = Placed { pressed, ..next };
    }

    /// The buttons and rows that a panel can press.
    fn icons(&self) -> impl Iterator<Item = &Row> {
        let enabled = self.status.iter().filter(|s| s.button.enabled);
        enabled.flat_map(Status::rows)
    }
}

impl Row {
    /// Whether a press meant for this node still reaches it.
    pub(crate) fn takes(&self, node: u32, generation: u32) -> bool {
        (self.node, self.generation, self.enabled) == (node, generation, true)
    }
}

impl Page<'_> {
    /// Read the placed buttons, and the nodes that the page does not show. It shows
    /// neither a status item nor its menu. It keeps the buttons of the menu bar.
    pub(crate) fn place(&self, commands: Vec<DesktopCommand<()>>) -> (Placed, Vec<u32>) {
        let scene = self.snapshot;
        let mut hidden = Vec::new();
        let mut placed = Placed::default();
        for command in commands {
            let node = command.node;
            // A drawing without a size gives the button none, and is still an icon.
            let mut path = std::iter::successors(Some(node), |n| scene.parent(*n));
            if path.any(|n| scene.display_none(n)) {
                continue;
            }
            let Some(button) = self.row(node) else {
                continue;
            };
            let facts = self.companion.nodes.get(&node);
            if command.placement.trim() != "status" {
                let chords = facts.and_then(|m| m.aria_keyshortcuts.as_deref());
                let chords = chords.unwrap_or("").split_ascii_whitespace();
                let keys = chords.filter_map(bar::label).collect();
                let place = bar::menu(&command.placement);
                placed.bar.extend(place.map(|(menu, section)| Command {
                    row: button,
                    menu,
                    section,
                    keys,
                }));
                continue;
            }
            let mut menu = Vec::new();
            hidden.push(node);
            if let Some(root) = self.status_menu(node) {
                hidden.push(root);
                self.rows(root, &mut menu);
            }
            placed.status.push(Status {
                tip: match command.help.is_empty() {
                    true => button.name.clone(),
                    false => command.help,
                },
                button,
                acts: facts.is_some_and(|m| m.has_press),
                menu,
            });
        }
        (placed, hidden)
    }

    /// The `role="menu"` popover that the button names. A dialog in the page does
    /// not reach it.
    fn status_menu(&self, button: u32) -> Option<u32> {
        let nodes = &self.companion.nodes;
        let target = nodes.get(&button)?.popover.as_ref()?.target.as_deref()?;
        let (&root, _) = nodes
            .iter()
            .find(|(_, m)| m.id.as_deref() == Some(target))?;
        (self.snapshot.role(root) == Some(Role::Menu)).then_some(root)
    }

    pub(super) fn rows(&self, node: u32, into: &mut Vec<Option<Row>>) {
        for &child in self.snapshot.item(node).map_or(&[][..], |i| &i.children) {
            if self.hides(child) || self.companion.menu_root(child) {
                continue;
            }
            let kind = self
                .snapshot
                .item(child)
                .and_then(|i| Kind::of(i.node.kind));
            let tag = self.companion.nodes.get(&child);
            let tag = tag.and_then(|m| m.semantic_tag.as_deref());
            if tag == Some("hr") || self.snapshot.role(child) == Some(Role::Separator) {
                into.push(None);
            } else if matches!(kind, Some(Kind::Button | Kind::Pressable)) {
                into.extend(self.row(child).map(Some));
            } else {
                self.rows(child, into);
            }
        }
    }

    fn states(&self, node: u32) -> u32 {
        let row = self.snapshot.row::<Authored>(node);
        row.map_or(0, |(authored, _)| authored.state)
    }

    fn hides(&self, node: u32) -> bool {
        self.states(node) & (state::HIDDEN | state::DISPLAYNONE) != 0
    }

    fn row(&self, node: u32) -> Option<Row> {
        if self.hides(node) {
            return None;
        }
        let states = self.states(node);
        let item = self.snapshot.item(node)?.node;
        let inert = self.companion.authored_inert(self.snapshot, node);
        Some(Row {
            node,
            generation: item.generation,
            name: self.snapshot.name(node).unwrap_or_default(),
            enabled: item.flags & flag::DISABLED == 0 && !inert,
            checked: states & (state::CHECKED | state::PRESSED | state::SELECTED) != 0,
        })
    }
}

impl<
        C: Calls,
        H: Http,
        const DATA: bool,
        const EDITS: bool,
        const ROUTES: bool,
        const SELECT: u32,
    > Host<C, H, DATA, EDITS, ROUTES, SELECT>
{
    pub fn statuses(&self) -> &[Status] {
        self.placed.as_ref().map_or(&[], |placed| &placed.status)
    }

    /// Read the placed buttons of the applied revision.
    pub(super) fn place_buttons(&mut self) {
        if self.placed.is_none() {
            return;
        }
        let page = Page {
            snapshot: &self.snapshot,
            companion: &self.companion,
        };
        let (placed, hidden) = page.place(self.commands(|_| None::<()>));
        self.navigation.hidden.extend(hidden);
        self.placed.get_or_insert_default().follow(placed);
    }

    /// Press a placed button or a row of its menu, unless it changed after the
    /// system showed it.
    pub fn press_placed(&mut self, node: u32, generation: u32) -> Result<(), String> {
        let icon = |placed: &mut Placed| placed.press(node, generation);
        let bar = |command: &Command| command.row.takes(node, generation);
        match self.placed.as_mut().is_some_and(icon) || self.bar().iter().any(bar) {
            true => self.run(node, Event::Press { node }),
            false => Ok(()),
        }
    }

    #[cfg(feature = "artwork")]
    /// The first picture of a placed button, for a square of `side` pixels. A
    /// symbol takes `ink`, the colour of the text around the icon.
    pub fn status_face(&self, status: &Status, side: u32, ink: u32, dark: bool) -> Option<Face> {
        self.button_face(&status.button, side, ink, dark, false)
    }

    #[cfg(feature = "artwork")]
    pub fn row_symbol(&self, row: &Row, side: u32) -> Option<Face> {
        self.button_face(row, side, 0xffffffff, false, true)
    }

    #[cfg(feature = "artwork")]
    fn button_face(
        &self,
        row: &Row,
        side: u32,
        ink: u32,
        dark: bool,
        symbols_only: bool,
    ) -> Option<Face> {
        let artwork = self.artwork.as_deref()?;
        let draw = |subject: Subject<'_>| {
            let art = Art {
                subject,
                ink,
                dark,
                size: (side, side),
            };
            artwork.artist.borrow_mut().draw(&art).map(Face::Drawn)
        };
        let mut pending = self.snapshot.item(row.node)?.children.to_vec();
        pending.reverse();
        let mut descendants = std::iter::from_fn(|| {
            let id = pending.pop()?;
            if let Some(item) = self.snapshot.item(id) {
                pending.extend(item.children.iter().rev().copied());
            }
            Some(id)
        });
        descendants.find_map(|id| {
            if let Some(rows) = artwork.drawings.vectors.get(&id) {
                if symbols_only {
                    return None;
                }
                let palette = crate::paint::Palette {
                    dark,
                    ..Default::default()
                };
                let parts = &crate::paint::artwork::parts(rows, palette, ink);
                let site = rows[0].0.site;
                return draw(Subject::Vector { site, parts });
            }
            let source = self.companion.nodes.get(&id)?.image_source.as_deref()?;
            match source.strip_prefix("symbol:") {
                Some(name) => draw(Subject::Symbol(name)),
                None if symbols_only => None,
                None => {
                    let picture = self.picture(source)?;
                    (!picture.pixels.is_empty()).then(|| Face::Given(source.into()))
                }
            }
        })
    }

    pub fn picture(&self, source: &str) -> Option<&Picture> {
        self.given.get(source)
    }
}
