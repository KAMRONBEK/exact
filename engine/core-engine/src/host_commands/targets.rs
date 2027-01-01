//! The mounted elements that a command can name.
use super::*;

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    // Keep the first mounted match that nothing covers: a screen or tab under the open one
    // stays mounted. A match is unique if no other one is as much in the open.
    #[cfg_attr(not(exact_native), allow(dead_code))]
    pub(crate) fn command_targets(&self) -> BTreeMap<String, CommandTarget> {
        self.targets_in_scope(&[])
    }

    pub(crate) fn targets_in_scope(&self, scope: &[String]) -> BTreeMap<String, CommandTarget> {
        self.targets(None, scope, exact_scene::Snapshot::inert)
    }

    pub(super) fn command_target(&self, id: &str, scope: &[String]) -> Option<CommandTarget> {
        self.targets(Some(id), scope, exact_scene::Snapshot::inert)
            .remove(id)
    }

    pub(super) fn named(&self, name: &ElementName) -> Option<CommandTarget> {
        self.command_target(&name.id, &name.scope)
    }

    pub(super) fn targets(
        &self,
        only: Option<&str>,
        scope: &[String],
        is_inert: impl Fn(&exact_scene::Snapshot, u32) -> bool,
    ) -> BTreeMap<String, CommandTarget> {
        let mut targets = BTreeMap::<_, CommandTarget>::new();
        let Some(session) = &self.session else {
            return targets;
        };
        let reader = session.reader();
        let rows = self.published_rows();
        let order = |slot| {
            let depth = if scope.is_empty() {
                0
            } else {
                let path = exact_core_plan::native_tables::invocation_scope(session.core(), slot);
                path.into_iter()
                    .zip(scope)
                    .take_while(|(a, b)| *a == b.as_str())
                    .count()
            };
            (core::cmp::Reverse(depth), rows.and_then(|r| r.index(slot)))
        };
        let mut add = |row: &exact_core::scene_delta::TextNode| {
            let id = row.properties.string(StringProperty::Id);
            let Some(id) = id.filter(|id| only.is_none_or(|only| *id == only)) else {
                return;
            };
            let Ok(id) = id.try_string() else {
                return;
            };
            let slot = row.id;
            let node = self.view.numbers.held(slot).unwrap_or(row.number);
            let candidate = |covered| CommandTarget {
                node,
                slot,
                unique: true,
                covered,
            };
            targets
                .entry(id)
                .and_modify(|best| {
                    let scene = self.view.scene.snapshot();
                    let inert = is_inert(&scene, node);
                    let best_inert = *best
                        .covered
                        .get_or_insert_with(|| is_inert(&scene, best.node));
                    if inert == best_inert {
                        if order(slot) < order(best.slot) {
                            *best = candidate(Some(inert));
                        }
                        best.unique = false;
                    } else if !inert {
                        *best = candidate(Some(inert));
                    }
                })
                .or_insert_with(|| candidate(None));
        };
        if let Some(rows) = rows {
            reader.for_each_named(|row| {
                if rows.index(row.id).is_some() {
                    add(row);
                }
            });
        } else {
            for row in self.mounted_slots(&reader).filter_map(|id| reader.get(id)) {
                add(&row);
            }
        }
        targets
    }

    /// The places of the published rows, while they still describe the mounted tree. A take
    /// that finds nothing to send clears the dirty flag, so this compares epochs.
    pub(crate) fn published_rows(&self) -> Option<&exact_core::scene_names::PublishedRows> {
        let base = self.session.as_ref()?.core().scene_base();
        let current = base.head == base.frozen.unwrap_or(base.acknowledged);
        let last = self.view.last.as_ref();
        last.filter(|_| current && !self.view.status.recovering())
            .map(|last| &last.rows)
    }

    /// The mounted scrollers of the scene that are `scroll document`, in the order of the page.
    #[cfg(any(exact_page_scroll, not(exact_core_product)))]
    pub fn document_scrollers(&self) -> Vec<u32> {
        let Some(session) = &self.session else {
            return Vec::new();
        };
        let (reader, scene) = (session.reader(), self.view.scene.snapshot());
        self.mounted_slots(&reader)
            .filter_map(|slot| {
                let node = self
                    .view
                    .numbers
                    .held(slot)
                    .or_else(|| reader.number(slot))?;
                let scrolls = scene.item(node)?.node.flags & exact_scene::flag::SCROLLS != 0;
                (scrolls && session.scrolls_document(slot)).then_some(node)
            })
            .collect()
    }

    /// The id of a mounted element, for a host that keeps it beside its own copy of the element.
    #[cfg(any(not(exact_core_product), exact_audio_level))]
    pub fn element_id(&self, node: u32, generation: u32) -> Option<exact_core::scene_delta::Text> {
        let (session, slot) = self.shown_node(node, generation)?;
        session
            .reader()
            .get(slot)?
            .properties
            .string(StringProperty::Id)
    }

    /// Gives every mounted element with this id, in the order of the page.
    #[cfg(any(not(exact_core_product), exact_audio_level))]
    pub fn named_elements(&self, id: &str, mut each: impl FnMut(u32)) {
        let Some(session) = &self.session else {
            return;
        };
        let reader = session.reader();
        for slot in self.mounted_slots(&reader) {
            let own = reader
                .get(slot)
                .and_then(|row| row.properties.string(StringProperty::Id));
            if own.is_some_and(|own| own == id) {
                let node = self.view.numbers.held(slot);
                node.or_else(|| reader.number(slot)).map(&mut each);
            }
        }
    }

    /// The one element in the open with this id, as the origin of a call that presents beside it.
    /// Without exactly one, an origin that no element has.
    #[cfg(all(feature = "app-modules", exact_host_appkit))]
    pub fn named_origin(&self, id: &str) -> exact_engine_api::ContentOwnerId {
        let found = self.command_target(id, &[]).and_then(|target| {
            let node = target.unique.then_some(target.node)?;
            Some((node, self.node_generation(node)?))
        });
        let (node, generation) = found.unwrap_or((u32::MAX, 0));
        exact_engine_api::ContentOwnerId { node, generation }
    }

    /// Pair only unambiguous mounts. A node number belongs to just one session.
    #[cfg(any(exact_ios_development, test))]
    pub fn live_scroll_pairs(&self, next: &Self) -> Vec<(u32, u32)> {
        let mut old = self.live_scrolls();
        next.live_scrolls()
            .into_iter()
            .filter_map(|(key, new)| Some((old.remove(&key)??, new?)))
            .collect()
    }

    #[cfg(any(exact_ios_development, test))]
    fn live_scrolls(&self) -> BTreeMap<ScrollPlace, Option<u32>> {
        let mut scrolls = BTreeMap::new();
        let Some(session) = &self.session else {
            return scrolls;
        };
        let core = session.core();
        let reader = session.reader();
        let place = |slot, kind| {
            let keys = row_scope(core, slot);
            let mut path = Vec::new();
            let mut at = slot;
            // An unnamed scroller keeps its place relative to the nearest id or keyed row.
            let id = loop {
                let row = reader.get(at)?;
                let id = row.properties.owned(StringProperty::Id).ok()?;
                if let Some(id) = id.filter(|id| !id.is_empty()) {
                    break Some(id);
                }
                let Some(parent) = row.layout.and_then(|layout| layout.parent) else {
                    path.push(self.view.sites.roots.iter().position(|&root| root == at)?);
                    break None;
                };
                if !keys.is_empty() && row_scope(core, parent) != keys {
                    break None;
                }
                let siblings = reader.child_order(parent);
                path.push((0..siblings.len()).position(|i| siblings.get(i) == Some(at))?);
                at = parent;
            };
            Some(ScrollPlace {
                kind,
                id,
                keys,
                path,
            })
        };
        for slot in self.mounted_slots(&reader) {
            let Some((Kind::Scroll, site)) = self.view.sites.site(core, slot) else {
                continue;
            };
            let Some(node) = self.view.numbers.held(slot).or_else(|| reader.number(slot)) else {
                continue;
            };
            let Some(place) = place(slot, site.node_type) else {
                continue;
            };
            scrolls
                .entry(place)
                .and_modify(|node| *node = None)
                .or_insert(Some(node));
        }
        scrolls
    }
}

#[cfg(any(exact_ios_development, test))]
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct ScrollPlace {
    kind: u8,
    id: Option<String>,
    keys: Vec<String>,
    path: Vec<usize>,
}
