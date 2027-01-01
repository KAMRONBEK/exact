//! What `elementFromPoint` and `elementsFromPoint` read: the boxes of the last layout with
//! what the session knows of each.
use super::*;
use exact_core::scene_delta::{StringProperty, TextNode};
use exact_scene::{
    points::{Layer, Points, Reading},
    Stand,
};
use std::rc::Rc;

/// Whether the host draws the transform that a style gives a box. Where the scene has rows for
/// transforms, they answer instead.
#[cfg(not(any(exact_native, exact_core_product)))]
pub(super) const DRAWS_POSES: bool = cfg!(feature = "placed-boxes");

/// Whether an element is a dialog, and whether it is a popover.
pub(super) fn top_layer(row: &TextNode) -> [bool; 2] {
    let tag = row.properties.string(StringProperty::SemanticTag);
    let popover = carried::owned_text(&row.properties, PropId::Popover);
    [tag.is_some_and(|tag| tag == "dialog"), popover.is_some()]
}

impl<const SELECT: u32> PublicationState<SELECT> {
    /// The place of a layer among those that the host shows, and its corner in the window.
    fn shown_layer(&self, node: &exact_scene::Node) -> Option<(usize, [f64; 2])> {
        let layers = &self.measured.as_ref()?.layers;
        let same = |l: &ShownLayer| (l.node, l.generation) == (node.node, node.generation);
        let place = layers.iter().position(same)?;
        Some((place, layers[place].at.map(f64::from)))
    }

    /// What places an element in the window.
    pub(super) fn stand(&self, node: &exact_scene::Node, row: &TextNode) -> Stand {
        match self.shown_layer(node) {
            Some((_, at)) => Stand::Host(at),
            None if top_layer(row).contains(&true) => Stand::Layout,
            None => Stand::Parent,
        }
    }
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// Tell an app that reads places how far the window has scrolled its page.
    #[cfg(not(exact_core_product))]
    pub fn scroll_page(&mut self, page: [f32; 2]) {
        let known = self.view.measured.as_ref().map_or([0.; 2], |m| m.page);
        if known != page && self.reads_places() {
            self.view.measured.get_or_insert_default().page = page;
            self.view.forget_frames();
        }
    }

    /// Tell an app that reads places where the host shows what is over the page, from the back.
    pub fn show_layers(&mut self, layers: Vec<ShownLayer>) {
        let known = self.view.measured.as_ref().map(|m| &m.layers[..]);
        if known.unwrap_or_default() != layers && self.reads_places() {
            self.view.measured.get_or_insert_default().layers = layers;
            self.view.forget_frames();
        }
    }

    /// Which boxes are open can change without a revision, so each action reads them again.
    pub(super) fn sync_points(&mut self) {
        let reads = |session: &Session<DATA, SELECT>| session.layout_reads().points;
        if !self.session.as_ref().is_some_and(reads) {
            return;
        }
        let points = self.points();
        if let Some((session, points)) = self.session.as_mut().zip(points) {
            session.set_action_points(points);
        }
    }

    pub(super) fn points(&self) -> Option<Points> {
        let session = self.session.as_ref()?;
        if let Some(last) = &self.view.last {
            let scene = self.view.scene.snapshot();
            return Some(self.points_in(session, &scene, &last.tables.sides));
        }
        // A test can run actions without ever taking a revision.
        #[cfg(exact_engine_development)]
        if self.inspect.dev.is_some() {
            let tables = Self::walked(session, &self.view, self.inspect.dev.as_deref()).ok()?;
            let orders = self.selected_tab_orders();
            let sides = tables.sides.clone();
            let scene = exact_scene::Snapshot::for_reading(tables, orders).ok()?;
            return Some(self.points_in(session, &scene, &sides));
        }
        None
    }

    fn points_in(
        &self,
        session: &Session<DATA, SELECT>,
        scene: &exact_scene::Snapshot,
        sides: &exact_scene::Sides,
    ) -> Points {
        let core = session.core();
        let reader = session.reader();
        let open = session.open_modals().unwrap_or_default();
        let shown = crate::screen::Shown::new(open);
        #[cfg(not(exact_core_product))]
        let page = self.view.measured.as_ref().map(|m| m.page);
        #[cfg(exact_core_product)]
        let page: Option<[f32; 2]> = None;
        let page = page.unwrap_or_default().map(f64::from);
        #[cfg(not(any(exact_native, exact_core_product)))]
        let poses = DRAWS_POSES || self.authored_test();
        scene.points(sides, page, |node| {
            let slot = self.view.numbers.resolve(&reader, node.node)?;
            let row = reader.get(slot)?;
            let id = row.properties.owned(StringProperty::Id).ok().flatten();
            let shown_at = self.view.shown_layer(node);
            let place = shown_at.map(|(place, _)| place);
            let layer = self.layer(node.node, &row, id.as_deref(), open, place)?;
            if layer.is_none() && self.hidden(&row, &shown) {
                return None;
            }
            let style = core.computed_style(slot);
            let clips = style.is_some_and(|s| s.overflow.iter().any(|v| matches!(v, 1..=3)));
            let scrolls = core.is_scroller(slot);
            #[cfg(exact_engine_development)]
            let scrolls = scrolls || self.view.numbers.moved(slot);
            Some(Reading {
                // The build names some of its own elements.
                id: id
                    .filter(|id| !id.is_empty() && !id.starts_with("_exact_"))
                    .map(Rc::from),
                travel: if scrolls {
                    Self::travel(session, &self.view.numbers, slot)
                } else {
                    [0.; 2]
                },
                hears: reader.extended(slot).and_then(|style| style.interactive) != Some(false),
                clips: clips || scrolls,
                layer,
                shown: shown_at.map(|(_, at)| at),
                #[cfg(not(any(exact_native, exact_core_product)))]
                pose: if poses {
                    terminal_motion::pose(session, &self.view, node, &row)
                } else {
                    None
                },
            })
        })
    }

    /// Where a dialog, a popover or the sheet of a route is among those that are open; the outer
    /// none for a closed one.
    fn layer(
        &self,
        _node: u32,
        row: &TextNode,
        id: Option<&str>,
        open: &[String],
        shown: Option<usize>,
    ) -> Option<Option<Layer>> {
        let [dialog, popover] = top_layer(row);
        if !dialog && !popover {
            // The sheet of a route is under every dialog.
            return Some(shown.map(|opened| Layer {
                opened,
                modal: true,
            }));
        }
        let opened = id.and_then(|id| open.iter().position(|name| name == id));
        // A dialog with a popover has a backdrop only when opened as a modal.
        let modal = dialog && (!popover || opened.is_some());
        // A test opens a popover without a host.
        #[cfg(exact_engine_development)]
        let opened = opened.or_else(|| Some(open.len() + self.opened_in_test(row)?));
        // The host opens a popover or a menu for its button itself, and tells the engine.
        let opened = opened.or_else(|| Some(open.len() + shown?));
        #[cfg(exact_native)]
        let opened = opened.or_else(|| {
            let shown = &self.view.dialogs.presented;
            Some(open.len() + shown.iter().position(|&node| node == _node)?)
        });
        let sheets = self.view.measured.as_ref().map_or(0, |m| m.layers.len());
        Some(Some(Layer {
            opened: sheets + opened?,
            modal,
        }))
    }
}
