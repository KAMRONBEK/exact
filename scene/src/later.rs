//! Rows far below the port of a page that opens. They follow in revisions of their own, so
//! that the first frame of the page does not wait for them (LLP 1172.002 E8).
use crate::snapshot::IdMap;
use crate::*;
use alloc::collections::VecDeque;

#[cfg(test)]
#[path = "later_tests.rs"]
mod tests;

/// The nodes that one later revision brings, up to the end of its last row. A page with fewer
/// far nodes comes whole.
const STEP: usize = 160;
/// How far below the top of its content a page is built at once, in heights of the window.
const REACH: f32 = 1.5;
/// The tables of plain content and of an ordinary scroller. A node with a row in any other
/// table is not held back, because something besides its parent can refer to it.
const PLAIN: &str =
    "Text Label Authored Font Slop Site Paint PaintOrder TextColour ClipRect Heading \
    TextStyle ImageSource ImageStyle Effect Href BoxShadow BorderPattern LinearGradient \
    GlyphLines PressFeedback PressCue ColourRoles ButtonFace ParagraphLinks ScrollExtent \
    ScrollEdge ScrollPolicy Refresh TextLanguage ScrollClip HoverFeedback FocusFeedback ScrollZoom TextSizeLimit \
    TextLineInk TextStroke ImageStandIn InsetClip";

/// The nodes that the consumer does not have yet. Every revision leaves them out until one of
/// [`Producer::later`] brings them. A node changes its place only among its siblings, so none
/// moves between a waiting row and the rest of the scene.
#[derive(Debug, Default)]
pub(crate) struct Later {
    nodes: Ids,
    /// The first node of each waiting row and its parent, nearest to the port first.
    rows: VecDeque<(u32, u32)>,
    /// The pages that the last walked revision opened.
    opened: Vec<u32>,
    /// A take found nothing else to publish since a page opened or a part went out.
    idle: bool,
    /// The next part brings everything that waits.
    hurry: bool,
}

struct Unplain<'a>(&'a Revision, Ids);
impl Visit for Unplain<'_> {
    fn side<R: Side>(&mut self) {
        if R::BY_NODE && spelled(PLAIN, R::TABLE.name()).is_none() {
            self.1.extend(R::rows(self.0).iter().map(|row| row.key() as u32));
        }
    }
}

struct Without<'a>(&'a mut Revision, &'a Ids);
impl Visit for Without<'_> {
    fn side<R: Side>(&mut self) {
        if R::BY_NODE {
            R::rows_mut(self.0).retain(|row| !self.1.contains(&(row.key() as u32)));
        }
    }
}

struct Only<'a>(&'a Sides, &'a Ids, Sides);
impl Visit for Only<'_> {
    fn side<R: Side>(&mut self) {
        let from = R::of(self.0);
        if R::BY_NODE && !from.is_empty() {
            let to = R::of_mut(&mut self.2);
            for key in self.1.iter().map(|&node| u64::from(node)) {
                if let Some(row) = from.get(&key) {
                    to.insert(key, row.clone());
                }
            }
        }
    }
}

/// The content of a page that a revision opens, on the way down to the rows that wait.
struct Page<'a> {
    revision: &'a Revision,
    at: IdMap<u32, usize>,
    unplain: Ids,
    /// What starts below this waits.
    line: f32,
}

impl<'a> Page<'a> {
    fn plain(&self, id: u32) -> Option<&'a Node> {
        let node = &self.revision.nodes[*self.at.get(&id)?];
        (!self.unplain.contains(&id)).then_some(node)
    }

    fn children(&self, node: &Node) -> &'a [u32] {
        &self.revision.children[node.children_offset as usize..][..node.children_count as usize]
    }

    fn content(&self, id: u32) -> Option<&'a Node> {
        const FLAGS: u32 =
            flag::PRESSABLE | flag::FOCUSABLE | flag::DISABLED | flag::LAYOUTRTL | flag::IMAGELAZY;
        const KINDS: &str = "Box Text Pressable Button Image";
        let kind = |node: &Node| Kind::of(node.kind).and_then(|kind| spelled(KINDS, kind.name()));
        self.plain(id).filter(|node| node.flags & !FLAGS == 0 && kind(node).is_some())
    }

    /// Find what waits in the plain scrollers of a page.
    fn open(&self, id: u32, found: &mut Vec<u32>, rows: &mut VecDeque<(u32, u32)>) {
        let node = self.at.get(&id).map(|&at| &self.revision.nodes[at]);
        for &child in node.map_or(&[][..], |node| self.children(node)) {
            if let Some(node) = self.plain(child).filter(|node| node.flags & flag::SCROLLS != 0) {
                self.walk(node, 0., found, rows);
            } else if self.content(child).is_some() {
                self.open(child, found, rows);
            }
        }
    }

    /// Whether all of this subtree can wait. Its nodes are then added to `found`.
    fn waits(&self, id: u32, found: &mut Vec<u32>) -> bool {
        self.content(id).is_some_and(|node| {
            found.push(id);
            self.children(node).iter().all(|&child| self.waits(child, found))
        })
    }

    /// Find what waits below `parent`. Something far that cannot wait comes with all it holds.
    fn walk(&self, parent: &Node, top: f32, found: &mut Vec<u32>, rows: &mut VecDeque<(u32, u32)>) {
        for &child in self.children(parent) {
            let Some(node) = self.content(child) else {
                continue;
            };
            let (known, start) = (found.len(), top + node.y);
            if start < self.line {
                self.walk(node, start, found, rows);
            } else if self.waits(child, found) {
                rows.push_back((parent.node, child));
            } else {
                found.truncate(known);
            }
        }
    }
}

impl Later {
    /// Note newly opened pages, including those in a presented stack.
    pub(crate) fn opens(&mut self, walked: &Snapshot, r: &Revision) {
        let new = |node: &Node| {
            walked.item(node.node).is_none_or(|item| item.node.generation != node.generation)
        };
        let pages = r.entries.iter().map(|entry| entry.node);
        self.opened =
            pages.filter(|&page| r.nodes.iter().any(|n| n.node == page && new(n))).collect();
    }

    /// Take out of `r` what waits already and, where `more` rows can wait, the far rows of the
    /// pages it opens.
    fn hold(&mut self, r: &mut Revision, window: f32, more: bool) {
        let opened = core::mem::take(&mut self.opened);
        if r.header.whole != 0 {
            *self = Self::default();
            return;
        }
        let more = more && !opened.is_empty() && r.nodes.len() > STEP;
        if self.nodes.is_empty() && !more {
            return;
        }
        self.forget(r);
        let at = r.nodes.iter().enumerate().map(|(at, node)| (node.node, at)).collect();
        let mut page = Page { revision: r, at, unplain: Ids::new(), line: window * REACH };
        if !self.nodes.is_empty() {
            self.follow(&page);
        }
        if more {
            let mut unplain = Unplain(r, Ids::new());
            each_side(&mut unplain);
            page.unplain = unplain.1;
            let (mut found, mut rows) = (Vec::new(), VecDeque::new());
            opened.into_iter().for_each(|id| page.open(id, &mut found, &mut rows));
            if found.len() >= STEP {
                (self.idle, self.hurry) = (false, false);
                self.nodes.extend(found);
                rows.append(&mut self.rows);
                self.rows = rows;
            }
        }
        if !self.nodes.is_empty() {
            self.leave_out(r);
        }
    }

    /// The consumer does not remove what it never had, and what is gone does not wait.
    fn forget(&mut self, r: &mut Revision) {
        let mut gone = Ids::new();
        r.removals.retain(|x| {
            let node = x.key as u32;
            let unknown = x.table != Table::Entry as u32 && self.nodes.contains(&node);
            if unknown && x.table == Table::Node as u32 {
                gone.insert(node);
            }
            !unknown
        });
        self.nodes.retain(|node| !gone.contains(node));
        self.rows.retain(|(_, row)| self.nodes.contains(row));
    }

    /// What a later revision adds to a waiting row waits with it.
    fn follow(&mut self, page: &Page) {
        let r = page.revision;
        let mut changed: Vec<u32> = r.nodes.iter().map(|node| node.node).collect();
        changed.retain(|id| self.nodes.contains(id));
        while let Some(id) = changed.pop() {
            let node = page.at.get(&id).map(|&at| &r.nodes[at]);
            for &child in node.map_or(&[][..], |node| page.children(node)) {
                if self.nodes.insert(child) {
                    changed.push(child);
                }
            }
        }
    }

    fn leave_out(&self, r: &mut Revision) {
        let all = core::mem::take(&mut r.children);
        let (roots, _) = all.split_at(r.header.roots as usize);
        let mut children = roots.to_vec();
        r.nodes.retain_mut(|node| {
            let own = &all[node.children_offset as usize..][..node.children_count as usize];
            node.children_offset = children.len() as u32;
            let stays = !self.nodes.contains(&node.node);
            if stays {
                children.extend(own.iter().filter(|child| !self.nodes.contains(child)));
            }
            node.children_count = children.len() as u32 - node.children_offset;
            stays
        });
        r.children = children;
        #[cfg(exact_native)]
        r.positions.retain(|position| !self.nodes.contains(&position.node));
        each_side(&mut Without(r, &self.nodes));
    }

    /// The next rows and their parents. They no longer wait.
    fn next(&mut self, shown: &Snapshot) -> (Ids, Ids) {
        let (mut parents, mut nodes) = (Ids::new(), Ids::new());
        while nodes.len() < STEP || self.hurry {
            let Some((parent, row)) = self.rows.pop_front() else {
                break;
            };
            parents.insert(parent);
            let mut open = vec![row];
            while let Some(id) = open.pop() {
                self.nodes.remove(&id);
                nodes.insert(id);
                open.extend(shown.item(id).iter().flat_map(|item| &item.children));
            }
        }
        (parents, nodes)
    }
}

impl Producer {
    /// Whether the consumer does not have every node yet.
    pub fn waits(&self) -> bool {
        !self.later.nodes.is_empty()
    }

    /// Bring everything that waits with the next part.
    pub fn hurry(&mut self) {
        self.later.hurry = true;
    }

    /// Whether the last revision opens a page.
    pub fn opens_page(&self) -> bool {
        !self.later.opened.is_empty()
    }

    /// Leave the rows that wait out of the revision that was just taken. The far rows of the
    /// pages it opens wait too, where `more` can. `window` is the height of the window.
    pub fn hold(&mut self, r: &mut Revision, window: f32, more: bool) {
        self.later.hold(r, window, more);
    }

    /// The next waiting rows, for a take that found nothing else to publish. The first such
    /// take after a page or a part brings none, because the host makes it before its frame is
    /// out.
    pub fn later(&mut self) -> Refused<Option<Revision>> {
        if !self.waits() || !self.based() || !core::mem::replace(&mut self.later.idle, true) {
            return Ok(None);
        }
        let empty = self.effect_revision()?;
        self.later.idle = false;
        let (parents, nodes) = self.later.next(&self.walked);
        let shown = |id: &u32| {
            let Item { node, children } = self.walked.item(*id)?;
            let has = |child: &&u32| !self.later.nodes.contains(child);
            Some(Item { node: *node, children: children.iter().filter(has).copied().collect() })
        };
        let items: Vec<Item> = parents.iter().chain(&nodes).filter_map(shown).collect();
        let mut rows = Only(&self.walked.sides, &nodes, Sides::default());
        each_side(&mut rows);
        encode_iter(empty.header, self.walked.roots(), items.iter(), &rows.2, Vec::new()).map(Some)
    }
}
