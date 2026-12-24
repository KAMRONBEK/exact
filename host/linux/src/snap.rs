//! Scroll snap positions, from the areas inside one scroller (CSS Scroll Snap 1).

#[derive(Clone, Default)]
pub struct Stops {
    mandatory: bool,
    padding: [f64; 2],
    areas: Vec<(f64, f64, u8)>,
}

impl Stops {
    pub fn is_empty(&self) -> bool {
        self.areas.is_empty()
    }

    /// The length of the port inside its `scroll-padding`.
    fn room(&self, page: f64) -> f64 {
        (page - self.padding[0] - self.padding[1]).max(0.)
    }

    /// Where one area rests in the port when the port is nearest to `value`.
    fn rest(
        &self,
        &(start, size, align): &(f64, f64, u8),
        value: f64,
        page: f64,
        upper: f64,
    ) -> Option<f64> {
        let start = start - self.padding[0];
        let excess = size - self.room(page);
        let at = if excess > 0. {
            value.clamp(start, start + excess)
        } else {
            match align {
                1 => start,
                2 => start + excess,
                3 => start + excess / 2.,
                _ => return None,
            }
        };
        Some(at.clamp(0., (upper - page).max(0.)))
    }

    // Same range projection and tie break as the native SnapAreas reader.
    pub fn destination(&self, value: f64, page: f64, upper: f64) -> f64 {
        let mut best = value;
        let mut distance = f64::INFINITY;
        for area in &self.areas {
            let Some(candidate) = self.rest(area, value, page, upper) else {
                continue;
            };
            let d = (candidate - value).abs();
            if d < distance || (d == distance && candidate < best) {
                best = candidate;
                distance = d;
            }
        }
        if self.mandatory || distance <= self.room(page) / 3. {
            best
        } else {
            value
        }
    }

    /// Where a step from `from` to `wanted` rests. A step that would fall back goes on to the
    /// next stop, or to the first place that no stop holds. There can be neither.
    #[cfg(feature = "pointing")]
    pub fn step(&self, from: f32, wanted: f32, page: f64, upper: f64) -> Option<f32> {
        let forward = wanted > from;
        let ahead = |at: f64| Some(at as f32).filter(|at| (*at > from) == forward && *at != from);
        let rest = self.destination(wanted.into(), page, upper);
        if let Some(rest) = ahead(rest) {
            return Some(rest);
        }
        let way = if forward { 1. } else { -1. };
        let free = rest + way * ((self.room(page) / 3.).floor() + 1.);
        let free = self.destination(free.clamp(0., (upper - page).max(0.)), page, upper);
        let next = |area| self.rest(area, -way * f64::INFINITY, page, upper);
        let places = self.areas.iter().filter_map(next).chain([free]);
        places
            .filter_map(ahead)
            .min_by(|a, b| (a - from).abs().total_cmp(&(b - from).abs()))
    }
}

pub fn stops(
    scene: &exact_scene::Snapshot,
    companion: &exact_core_engine::TerminalCompanion,
    node: u32,
) -> [Stops; 2] {
    let mut axes = [Stops::default(), Stops::default()];
    let Some(port) = companion.nodes.get(&node).and_then(|m| m.snap) else {
        return axes;
    };
    let (x, y, mandatory) = port.axes;
    if !x && !y {
        return axes;
    }
    let [top, right, bottom, left] = port.padding.map(|n| n as f64 / 64.);
    axes[0].padding = [left, right];
    axes[1].padding = [top, bottom];
    let mut queue = vec![(node, 0., 0.)];
    while let Some((id, dx, dy)) = queue.pop() {
        let Some(owner) = scene.item(id) else {
            continue;
        };
        for &child in &owner.children {
            let Some(item) = scene.item(child) else {
                continue;
            };
            let n = item.node;
            let (left, top) = (dx + n.x, dy + n.y);
            if let Some(snap) = companion.nodes.get(&child).and_then(|m| m.snap) {
                let [mt, mr, mb, ml] = snap.margin.map(|n| n as f32 / 64.);
                for (index, (on, start, len)) in [
                    (x, left - ml, (n.width + ml + mr).max(0.)),
                    (y, top - mt, (n.height + mt + mb).max(0.)),
                ]
                .into_iter()
                .enumerate()
                {
                    if on && snap.align[index] != 0 {
                        axes[index].mandatory = mandatory;
                        axes[index]
                            .areas
                            .push((start.into(), len.into(), snap.align[index]));
                    }
                }
            }
            if n.flags & exact_scene::flag::SCROLLS == 0 {
                queue.push((child, left, top));
            }
        }
    }
    axes
}
