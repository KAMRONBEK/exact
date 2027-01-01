//! The renderer on the engine's thread, which has a revision before the host does (LLP 1172.023.008).
use super::*;
use exact_scene::{Header, Table};

/// How many plans of a part another thread makes before the host asks for it again. The host does not while
/// the part's view is in no window, and the tiles that a plan needs no longer are only given back with it.
const UNSEEN: u32 = 4;

/// How the host last asked for a part.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Asks {
    pub size: Size,
    pub scale: f32,
    pub scheme: Scheme,
    pub ground: Option<[u8; 3]>,
}

impl View {
    /// Applies a revision and has the GPU draw what it changes in the parts that are up, on any thread.
    /// The host shows that when it has the revision itself. Whether it was applied. It is left to the host
    /// if it is a whole scene, or needs a font or a colour that only the host's thread can give.
    pub fn ahead(&mut self, revision: &Revision) -> bool {
        #[cfg(exact_platform_paint)]
        if self.system.named.is_some()
            || !revision.platform_inks.is_empty()
            || !revision.platform_backgrounds.is_empty()
            || !revision.platform_lines.is_empty()
            || !revision.platform_stops.is_empty()
        {
            return false;
        }
        let (header, held) = (&revision.header, &self.scene.header);
        let follows = header.whole == 0
            && (header.session, header.generation, header.base)
                == (held.session, held.generation, held.revision);
        if !follows || !self.system.is_known() || !self.letters(revision, false) {
            return false;
        }
        let nodes = revision.removals.iter();
        let nodes = nodes.filter(|it| it.table == Table::Node as u32);
        self.gone = nodes.map(|it| it.key as u32).collect();
        let apart = self.apart.clone();
        if self.take(revision).is_err() {
            return false;
        }
        // The host makes, moves and ends the parts.
        if self.apart == apart && header.tables & Header::table_bit(Table::Entry as u32) == 0 {
            self.plan();
        }
        true
    }

    /// Whether a part shows what it did but for where its layers are, and what it shows now has a tile
    /// wherever that shows something.
    pub(super) fn goes_on(&self, top: u32, asks: Asks) -> bool {
        let scrolled = |node: u32| offset(&self.scrollers, node, asks.scale);
        self.surfaces.get(&top).is_some_and(|it| {
            it.asks == Some(asks)
                && it.lowered == Some((asks.scheme, asks.scale))
                && !(it.changed || it.moves || it.turning.is_some())
                && it.tiles.covers(&it.plan, asks.size, asks.ground, scrolled)
        })
    }

    /// Plans the parts as the host last asked for them, on any thread, and has the GPU draw it. The next
    /// refresh shows it.
    pub fn plan(&mut self) {
        // Only the host's thread can ask for a colour.
        if !self.system.is_known() {
            return;
        }
        let asked = self.surfaces.iter();
        let asked = asked.filter_map(|(top, it)| Some((*top, it.asks?)));
        for (top, asks) in asked.collect::<Vec<_>>() {
            let scrolled = |node: u32| offset(&self.scrollers, node, asks.scale);
            let surface = &self.surfaces[&top];
            let rests = self.goes_on(top, asks) && surface.rests(asks, scrolled);
            if rests || surface.unseen == UNSEEN || self.make(top, asks).is_none() {
                continue;
            }
            let surface = self.surfaces.get_mut(&top).expect("a part that is up");
            surface.unseen += 1;
            let scrolled = |node: u32| offset(&self.scrollers, node, asks.scale);
            let (layers, tiles) = (&mut surface.layers, &mut surface.tiles);
            let plan = layers.plan(&mut self.gpu, tiles, asks.ground, scrolled);
            surface.asked.extend(&plan.wanted);
            surface.placed |= surface.plan != plan.layers || !plan.free.is_empty();
            surface.plan = plan.layers;
            self.workers.ask(plan.wanted);
        }
        self.gpu.flush();
    }

    /// Says that the host has this revision. Whether the view has it too.
    pub fn host_has(&mut self, header: &Header) -> bool {
        self.gone.clear();
        // Its views can have another order now.
        self.surfaces.values_mut().for_each(|it| it.placed = true);
        let held = &self.scene.header;
        (held.session, held.generation, held.revision)
            == (header.session, header.generation, header.revision)
    }

    #[cfg(test)]
    pub fn is_drawn(&self, top: u32) -> bool {
        let surface = &self.surfaces[&top];
        !surface.changed && surface.lowered.is_some()
    }

    /// How often it has given the GPU work, and where the tiles are that the last plan of a part shows.
    #[cfg(test)]
    pub fn work(&self, top: u32) -> (u64, Vec<[i32; 4]>) {
        let layers = self.surfaces[&top].plan.iter();
        let edges = layers.flat_map(|layer| layer.tiles.iter().map(|tile| tile.edges));
        (self.gpu.submitted(), edges.collect())
    }

    #[cfg(test)]
    pub fn scrolled(&self, node: u32) -> Option<[f32; 2]> {
        self.scrollers.get(&node).map(|it| it.by)
    }
}
