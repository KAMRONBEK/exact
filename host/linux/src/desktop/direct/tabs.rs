//! The order of Tab, and where it goes on after the focused control has gone (LLP 1231.000 D3).

use super::places::{Place, Span};
use super::*;

/// The controls of a frame in the order of the element tree. A frame has them in the order of
/// painting.
pub(super) struct Order<'a> {
    controls: Vec<(&'a Control, Span)>,
}

impl<'a> Order<'a> {
    pub(super) fn read(frame: &'a Frame) -> Self {
        let named = frame.controls.iter().map(|c| (c.target.node, c));
        let named: HashMap<_, _> = named.collect();
        let controls = frame
            .order
            .iter()
            .filter_map(|&(id, span)| Some((*named.get(&id)?, span)));
        Self {
            controls: controls.collect(),
        }
    }

    fn nodes(&self) -> Vec<(groups::Node, Span)> {
        let nodes = self.controls.iter();
        nodes.map(|&(c, span)| (node(c.target), span)).collect()
    }

    /// The same place once the page shows `controls`.
    pub(super) fn follow(&self, place: Place, controls: &[Control]) -> Place {
        let stays = |at| controls.iter().any(|c| node(c.target) == at);
        place.follow(&self.nodes(), stays)
    }
}

impl Model {
    /// Move the focus to the next control of the page, or to the one before it. The Back button
    /// comes after the last.
    pub(super) fn step_in_page(&mut self, reverse: bool) {
        let [passed, elsewhere] = self.passed();
        let order = Order::read(&self.frame);
        let placed = self
            .placed
            .iter()
            .map(|p| self.frame.controls[p.index].target);
        let placed: std::collections::HashSet<_> = placed.collect();
        let stops = order.controls.iter().enumerate().filter(|(_, (c, _))| {
            let stops = !c.passive && c.interactive() && !passed.contains(&c.target);
            c.enabled && stops || elsewhere.contains(&c.target)
        });
        let stops = stops.filter(|(_, (c, _))| placed.contains(&c.target));
        let mut stops: Vec<_> = stops
            .map(|(i, (c, _))| (i, Hit::Control(c.target)))
            .collect();
        stops.extend(self.back_button().map(|back| (order.controls.len(), back)));
        let start = self.start.filter(|_| self.focused.is_none());
        let [before, after] = match stops.iter().position(|(_, hit)| Some(*hit) == self.focused) {
            Some(at) => [at, at + 1],
            None => start.map_or([stops.len(), 0], |place| {
                let cut = place.cut(&order.nodes());
                cut.map(|cut| stops.partition_point(|&(i, _)| i < cut))
            }),
        };
        let next = match reverse {
            true => stops[..before].last().or(stops.last()),
            false => stops[after..].first().or(stops.first()),
        };
        let Some(&(_, next)) = next else { return };
        if let Hit::Control(group) = next {
            if elsewhere.contains(&group) {
                let _ = self.input.send(Action::Enter(group, reverse));
                return;
            }
        }
        self.focus(Some(next));
        if let Hit::Control(target) = next {
            self.reveal(target);
        }
    }
}
