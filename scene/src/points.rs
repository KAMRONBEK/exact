//! The boxes under a point, from the front, for `elementFromPoint`.
use crate::{fixed::Fixed, Node, Paint, PaintOrder, Placement, Side, Sides, Slop, Snapshot};
use std::rc::Rc;

/// What the engine knows of a node beside its scene rows.
pub struct Reading {
    pub id: Option<Rc<str>>,
    /// How far the content has scrolled.
    pub travel: [f64; 2],
    /// `false` with `pointer-events="none"`, also from around the node.
    pub hears: bool,
    pub clips: bool,
    pub layer: Option<Layer>,
    /// Where the host shows the top left corner of a layer, if it says so.
    pub shown: Option<[f64; 2]>,
    /// The transform of the box, for a host that has no row of it.
    #[cfg(not(any(exact_native, exact_core_product)))]
    pub pose: Option<[f64; 6]>,
}

/// A box over the page, which the boxes around it neither clip nor place in their order.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Layer {
    /// The place of its opening among those of the others.
    pub opened: usize,
    /// Every point outside it belongs to its backdrop.
    pub modal: bool,
}

/// A box to read, with what the boxes around it give it.
struct Visit {
    node: u32,
    /// The box that it is written in.
    parent: Option<u32>,
    /// The box whose clip it is under.
    port: Option<usize>,
    around: Placement,
    /// `around` before any scroll or transform. The layout places a layer from here.
    flat: [f64; 2],
    /// How far the window's own scroll has moved it.
    page: [f64; 2],
    inert: bool,
}

struct Area {
    node: u32,
    parent: Option<u32>,
    port: Option<usize>,
    id: Option<Rc<str>>,
    placement: Placement,
    /// The left, top, right and bottom that take a press, or none.
    hears: Option<[f64; 4]>,
    /// The part that shows the children.
    clip: Option<[f64; 4]>,
    /// Every point that no later box takes is on it.
    backdrop: bool,
}

/// The boxes on screen, in paint order.
pub struct Points(Vec<Area>);

fn holds([left, top, right, bottom]: [f64; 4], [x, y]: [f64; 2]) -> bool {
    (left..right).contains(&x) && (top..bottom).contains(&y)
}

fn moved([x, y]: [f64; 2], node: &Node) -> [f64; 2] {
    [x + f64::from(node.x), y + f64::from(node.y)]
}

impl Snapshot {
    /// `sides` has the rows of the layout, which a portable snapshot leaves out. `page` is how
    /// far the window has scrolled the roots. `read` answers for one node, or none for one that
    /// shows nothing.
    pub fn points(
        &self,
        sides: &Sides,
        page: [f64; 2],
        mut read: impl FnMut(&Node) -> Option<Reading>,
    ) -> Points {
        let mut boxes = Vec::new();
        let mut layers = Vec::new();
        let fixed = self.fixed_in(sides);
        for &node in &self.roots {
            let around = Placement::at(-page[0], -page[1]);
            let flat = [0.; 2];
            let root = Visit { node, parent: None, port: None, around, flat, page, inert: false };
            self.point_boxes(root, None, (sides, &fixed), &mut read, &mut boxes, &mut layers);
        }
        while !layers.is_empty() {
            layers.sort_by_key(|(layer, _): &(Layer, Visit)| *layer);
            let (layer, root) = layers.remove(0);
            if layer.modal {
                boxes.iter_mut().for_each(|under: &mut Area| under.hears = None);
            }
            self.point_boxes(
                root,
                Some(layer),
                (sides, &fixed),
                &mut read,
                &mut boxes,
                &mut layers,
            );
        }
        Points(boxes)
    }

    /// Whether a later entry or a native bar is in place of this part of the scene.
    fn covers_points(&self, id: u32) -> bool {
        #[cfg(exact_native)]
        if self.has_covered() && self.bar_replaces(id) {
            return true;
        }
        self.covered.contains(&id)
    }

    fn point_boxes(
        &self,
        root: Visit,
        mut layer: Option<Layer>,
        (sides, fixed): (&Sides, &[Fixed]),
        read: &mut impl FnMut(&Node) -> Option<Reading>,
        boxes: &mut Vec<Area>,
        layers: &mut Vec<(Layer, Visit)>,
    ) {
        let mut stack = vec![root];
        while let Some(visit) = stack.pop() {
            let id = visit.node;
            let Some(item) = self.item(id).filter(|_| !self.covers_points(id)) else { continue };
            let node = &item.node;
            let Some(reading) = read(node) else { continue };
            let layer = layer.take();
            if let Some(found) = reading.layer.filter(|_| layer.is_none()) {
                let around = Placement::at(visit.flat[0], visit.flat[1]);
                layers.push((found, Visit { port: None, around, page: [0.; 2], ..visit }));
                continue;
            }
            let modal = layer.is_some_and(|layer| layer.modal);
            let own = node.flags & crate::flag::AUTHOREDINERT != 0;
            let inert = own || visit.inert && !modal;
            #[allow(unused_mut)]
            let Some(mut placement) = (match reading.shown {
                Some(at) => sides.shown(node, at).or(Some(Placement::at(at[0], at[1]))),
                None => sides.placement(Some(visit.around), node, [0.; 2]),
            }) else {
                continue;
            };
            #[cfg(not(any(exact_native, exact_core_product)))]
            if let Some(pose) = reading.pose.filter(|_| reading.shown.is_none()) {
                placement.pose(pose);
            }
            let [width, height] = [node.width, node.height].map(f64::from);
            let slop = Slop::of(sides).get(&id.into()).map_or(Slop::default(), |(slop, _)| *slop);
            let [left, top, right, bottom] =
                [slop.left, slop.top, slop.right, slop.bottom].map(f64::from);
            let hears =
                (reading.hears && !inert).then_some([-left, -top, width + right, height + bottom]);
            let clip = reading.clips.then(|| {
                let edges = Paint::of(sides).get(&id.into()).map_or([0.; 4], |(paint, _)| {
                    [paint.left, paint.top, paint.right, paint.bottom].map(f64::from)
                });
                [edges[0], edges[1], width - edges[2], height - edges[3]]
            });
            let at = boxes.len();
            let Visit { parent, port, page, .. } = visit;
            let backdrop = modal;
            boxes.push(Area {
                node: id,
                parent,
                port,
                id: reading.id,
                placement,
                hears,
                clip,
                backdrop,
            });
            let mut inside = placement;
            inside.shift(-reading.travel[0], -reading.travel[1]);
            let flat = moved(visit.flat, node);
            let mut push = |node| {
                let (parent, port) = (Some(id), Some(at));
                let child = Visit { node, parent, port, around: inside, flat, page, inert };
                let place = |f: &&Fixed| f.node == node && f.holder() == Some(id);
                stack.extend(match fixed.iter().find(place) {
                    Some(f) if f.pinned => {
                        let mut around = placement;
                        around.shift(page[0], page[1]);
                        let child = Visit { port: None, around, page: [0.; 2], ..child };
                        self.held(f, child, read)
                    }
                    Some(f) => self.held(f, child, read),
                    None => Some(child),
                });
            };
            let mut children = crate::fixed::drawn(fixed, id, &item.children);
            let order = PaintOrder::of(sides);
            let rank = |child: &u32| order.get(&u64::from(*child)).map_or(0, |(row, _)| row.rank);
            if !children.is_sorted_by_key(rank) {
                children.to_mut().sort_by_key(rank);
            }
            children.iter().rev().copied().for_each(&mut push);
        }
    }

    /// Move `child` of the box that holds it to the box that it is written in, unless one of the
    /// boxes between them shows nothing.
    fn held(
        &self,
        fixed: &Fixed,
        mut child: Visit,
        read: &mut impl FnMut(&Node) -> Option<Reading>,
    ) -> Option<Visit> {
        for &id in fixed.path.iter().rev().skip(1) {
            let node = &self.item(id).filter(|_| !self.covers_points(id))?.node;
            read(node)?;
            child.around.shift(node.x.into(), node.y.into());
            child.flat = moved(child.flat, node);
            child.inert |= node.flags & crate::flag::AUTHOREDINERT != 0;
        }
        child.parent = fixed.path.first().copied();
        Some(child)
    }
}

impl Points {
    /// The first box under a point of the border box of `node`, wherever the host shows the layer
    /// of that box. The inner `None` is a point outside the page, and the outer one a `node` that is
    /// not among the boxes.
    pub fn over(&self, node: u32, [x, y]: [f64; 2]) -> Option<Option<u32>> {
        Some(self.hit(self.placed(node, [x, y])?))
    }

    /// The first box under a point of the window.
    pub fn hit(&self, point: [f64; 2]) -> Option<u32> {
        let first = self.under(point).last().copied();
        first.map(|at| self.0[at].node)
    }

    /// Where a point of the border box of `node` is in the window.
    pub fn placed(&self, node: u32, [x, y]: [f64; 2]) -> Option<[f64; 2]> {
        let mut corner = self.0.iter().find(|area| area.node == node)?.placement;
        corner.shift(x, y);
        Some(corner.origin)
    }

    /// A point of the border box of `from`, in that of `to`.
    pub fn across(&self, from: u32, [x, y]: [f64; 2], to: u32) -> Option<[f64; 2]> {
        let placement = |node| {
            let area = self.0.iter().find(|area| area.node == node)?;
            Some(area.placement)
        };
        let mut corner = placement(from)?;
        corner.shift(x, y);
        Some(placement(to)?.within(corner.origin))
    }

    /// The `id` at or around the first box under the point.
    pub fn front(&self, point: [f64; 2]) -> Option<&str> {
        let first = *self.under(point).last()?;
        self.owner(first).map(|(_, id)| id)
    }

    /// The `id` of each box under the point, from the front. A box without one stands for the
    /// nearest box around it that has one, unless the point is also in that box.
    pub fn all(&self, point: [f64; 2]) -> Vec<&str> {
        let under = self.under(point);
        let mut owners = Vec::new();
        for &hit in under.iter().rev() {
            let Some((owner, id)) = self.owner(hit) else { continue };
            let own = owner == hit || under.binary_search(&owner).is_err();
            if own && !owners.iter().any(|&(at, _)| at == owner) {
                owners.push((owner, id));
            }
        }
        owners.into_iter().map(|(_, id)| id).collect()
    }

    fn owner(&self, hit: usize) -> Option<(usize, &str)> {
        let around = |&at: &usize| {
            let parent = self.0[at].parent?;
            self.0.iter().position(|area| area.node == parent)
        };
        std::iter::successors(Some(hit), around)
            .find_map(|at| Some((at, self.0[at].id.as_deref()?)))
    }

    /// The places of the boxes that take a press at the point.
    fn under(&self, point: [f64; 2]) -> Vec<usize> {
        if !point.iter().all(|n| n.is_finite()) {
            return Vec::new();
        }
        // Whether the clips at and around each box leave the point to its children.
        let mut open = Vec::with_capacity(self.0.len());
        let mut under = Vec::new();
        for (at, node) in self.0.iter().enumerate() {
            let local = node.placement.within(point);
            let shown = node.port.is_none_or(|port| open[port]);
            open.push(shown && node.clip.is_none_or(|clip| holds(clip, local)));
            if node.hears.is_some_and(|area| node.backdrop || shown && holds(area, local)) {
                under.push(at);
            }
        }
        under
    }
}
