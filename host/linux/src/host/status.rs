//! Buttons that the system shows outside the window, each with its menu (LLP 1271.005 D7).
use super::artwork::{Art, Subject};
use super::{bar::Command, *};
use exact_scene::{state, Authored, Role};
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
pub(super) struct Placed {
    status: Vec<Status>,
    pub(super) bar: Vec<Command>,
}

/// Whether a plan places a button outside the page.
pub fn uses(plan: &Plan) -> bool {
    use exact_core_plan::{vocab::PropId, BindingKey};
    let mut bindings = plan.bindings.iter();
    bindings.any(|b| b.is_prop(PropId::MenuPlacement))
}

/// What a placed button shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Face {
    Drawn(Rc<Picture>),
    /// The app's picture for this source.
    Given(String),
}

impl<
        C: Calls,
        H: Http,
        const DATA: bool,
        const EDITS: bool,
        const ROUTES: bool,
        const SELECT: u32,
    > Host<C, H, DATA, EDITS, ROUTES, SELECT>
where
    CoreEngine<DATA, EDITS, ROUTES, SELECT>: DataPath,
{
    pub fn statuses(&self) -> &[Status] {
        self.placed.as_ref().map_or(&[], |placed| &placed.status)
    }

    /// Read the placed buttons of the applied revision. The page shows neither
    /// a status item nor its menu. It keeps the buttons of the menu bar.
    pub(super) fn place_buttons(&mut self) {
        if self.placed.is_none() {
            return;
        }
        let scene = &self.snapshot;
        let mut hidden = Vec::new();
        let mut placed = Placed::default();
        for command in self.commands(|_| None::<()>) {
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
        self.navigation.hidden.extend(hidden);
        self.placed = Some(placed);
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

    fn rows(&self, node: u32, into: &mut Vec<Option<Row>>) {
        for &child in self.snapshot.item(node).map_or(&[][..], |i| &i.children) {
            let tag = self.companion.nodes.get(&child);
            let tag = tag.and_then(|m| m.semantic_tag.as_deref());
            if tag == Some("hr") || self.snapshot.role(child) == Some(Role::Separator) {
                into.push(None);
            } else if self.kind(child) == Some(exact_scene::Kind::Button) {
                into.extend(self.row(child).map(Some));
            } else {
                self.rows(child, into);
            }
        }
    }

    fn row(&self, node: u32) -> Option<Row> {
        let states = self.snapshot.row::<Authored>(node);
        let states = states.map_or(0, |(authored, _)| authored.state);
        if states & (state::HIDDEN | state::DISPLAYNONE) != 0 {
            return None;
        }
        Some(Row {
            node,
            generation: self.snapshot.item(node)?.node.generation,
            name: self.snapshot.name(node).unwrap_or_default(),
            enabled: self.enabled(node) && !self.snapshot.authored_inert(node),
            checked: states & (state::CHECKED | state::PRESSED | state::SELECTED) != 0,
        })
    }

    /// Press a placed button or a row of its menu, unless it changed after the
    /// system showed it.
    pub fn press_placed(&mut self, node: u32, generation: u32) -> Result<(), String> {
        let enabled = self.statuses().iter().filter(|s| s.button.enabled);
        let icons = enabled.flat_map(|s| s.menu.iter().flatten().chain([&s.button]));
        let bar = self.bar();
        let mut rows = icons.chain(bar.iter().map(|command| &command.row));
        let live = rows.any(|r| (r.node, r.generation, r.enabled) == (node, generation, true));
        drop(rows);
        match live {
            true => self.run(node, Event::Press { node }),
            false => Ok(()),
        }
    }

    /// The first picture of a placed button, for a square of `side` pixels. A
    /// symbol takes `ink`, the colour of the text around the icon.
    pub fn status_face(&self, status: &Status, side: u32, ink: u32, dark: bool) -> Option<Face> {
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
        let children = &self.snapshot.item(status.button.node)?.children;
        children.iter().find_map(|id| {
            if let Some(rows) = artwork.vectors.get(id) {
                let palette = crate::paint::Palette {
                    dark,
                    ..Default::default()
                };
                let parts = &crate::paint::artwork::parts(rows, palette, ink);
                let site = rows[0].site;
                return draw(Subject::Vector { site, parts });
            }
            let source = self.companion.nodes.get(id)?.image_source.as_deref()?;
            match source.strip_prefix("symbol:") {
                Some(name) => draw(Subject::Symbol(name)),
                None => self.picture(source).map(|_| Face::Given(source.into())),
            }
        })
    }

    pub fn picture(&self, source: &str) -> Option<&Picture> {
        self.given.get(source)
    }
}
