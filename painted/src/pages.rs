//! Where the pages of a navigation are among what is beside them in UIKit.
use crate::{Drawing, Read, APART};
use exact_scene::{Entry, Host, PaintOrder, Snapshot, Tier};
use std::{collections::HashMap, iter::successors};

impl Read {
    /// Puts the pages that are apart where UIKit's host has their views. Of two with one rank the later is
    /// in front, whatever the boxes around them are. A page that UIKit presents is over all, so it gets no
    /// place.
    pub fn place_pages(&mut self, s: &Snapshot) {
        let mut pages = Vec::new();
        let entry = |it: &Drawing| match it.unread {
            Some(APART) => entries(s).find(|page| page.node == it.node),
            _ => None,
        };
        while let Some(at) = self.display.iter().position(|it| entry(it).is_some()) {
            pages.push((at, self.display.remove(at)));
        }
        pages.retain(|(_, it)| entry(it).is_some_and(|page| page.modal_group == 0));
        for (placed, (own, it)) in pages.into_iter().enumerate() {
            let Some(page) = entry(&it) else { continue };
            let places = beside(s, page);
            let is_over = |other: &Drawing| match entry(other) {
                Some(other) if other.outlet == page.outlet => Some(false),
                _ => around(s, other.node).find_map(|node| places.get(&node).copied()),
            };
            let beside = |it: &Drawing| is_over(it).is_some();
            let first = self.display.iter().position(beside);
            let at = first.map_or(own + placed, |first| {
                // What is in one view is together in the list.
                let last = self.display.iter().rposition(beside).unwrap_or(first);
                let beside = &mut self.display[first..=last];
                beside.sort_by_cached_key(|it| is_over(it) == Some(true));
                first + beside.partition_point(|it| is_over(it) != Some(true))
            });
            self.display.insert(at, it);
        }
    }
}

/// Whether each node in the view that holds the pages is over them. A view says it for what is in it.
fn beside(s: &Snapshot, page: &Entry) -> HashMap<u32, bool> {
    let (rank_of, last) = match tabs(s, page.outlet) {
        // A stack of pages covers its outlet and has the outlet's rank.
        None => (page.outlet, page.node),
        // The view with the tabs is over the box around the pages, or over the list if that has no view.
        Some(bar) => {
            let both = around(s, page.node).find(|node| around(s, bar).any(|it| it == *node));
            let outer = |node| {
                let boxes = around(s, node).take_while(|node| Some(*node) != both);
                boxes.skip(1).filter(|node| has_view(s, *node)).last()
            };
            let last = outer(page.node).or_else(|| outer(bar)).unwrap_or(bar);
            (last, last)
        }
    };
    let holder = around(s, last).skip(1).find(|node| has_view(s, *node));
    let mut beside = Beside {
        s,
        rank: rank(s, rank_of),
        last,
        is_before: true,
        is_over: HashMap::new(),
    };
    beside.visit(holder.map_or(s.roots(), |node| children(s, node)));
    beside.is_over
}

/// The list of tabs that UIKit shows as its own.
#[cfg(exact_native)]
fn tabs(s: &Snapshot, outlet: u32) -> Option<u32> {
    let mut bars = s.rows::<exact_scene::TabBar>().values().map(|(row, _)| row);
    bars.find(|bar| bar.outlet == outlet).map(|bar| bar.node)
}

#[cfg(not(exact_native))]
fn tabs(_: &Snapshot, _: u32) -> Option<u32> {
    None
}

struct Beside<'a> {
    s: &'a Snapshot,
    rank: i64,
    /// The last node, in the written order, that is under the pages if it has their rank.
    last: u32,
    is_before: bool,
    is_over: HashMap<u32, bool>,
}

impl Beside<'_> {
    fn visit(&mut self, nodes: &[u32]) {
        for &node in nodes {
            if !entries(self.s).any(|page| page.node == node) {
                let rank = rank(self.s, node);
                let is_over = rank > self.rank || rank == self.rank && !self.is_before;
                self.is_over.insert(node, is_over);
                if !has_view(self.s, node) {
                    self.visit(children(self.s, node));
                }
            }
            self.is_before &= node != self.last;
        }
    }
}

fn entries(s: &Snapshot) -> impl Iterator<Item = &Entry> {
    s.rows::<Entry>().values().map(|(row, _)| row)
}

fn children(s: &Snapshot, node: u32) -> &[u32] {
    s.item(node).map_or(&[], |item| &item.children)
}

fn around(s: &Snapshot, node: u32) -> impl Iterator<Item = u32> + '_ {
    successors(Some(node), |&node| s.parent(node))
}

fn has_view(s: &Snapshot, node: u32) -> bool {
    s.tier(node, Host::Uikit) == Some(Tier::View)
}

/// That of the nearest box with one, up to the next that has a view.
fn rank(s: &Snapshot, node: u32) -> i64 {
    let mut boxes = successors(Some(node), |&node| {
        s.parent(node).filter(|parent| !has_view(s, *parent))
    });
    let own = |node| s.row::<PaintOrder>(node).map(|(row, _)| row.rank);
    boxes
        .find_map(|node| own(node).filter(|rank| *rank != 0))
        .unwrap_or(0)
}
