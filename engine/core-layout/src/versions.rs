//! `-exact-view-that-fits`: a box shows the first of its children, its versions, whose natural
//! width fits the box, or else the last one (LLP 1186.009).
//!
//! The width of the box comes from its first version, so no choice can change it. A version is
//! measured again only when something in it has changed.
use super::*;

/// How a version stands in the solvers' tree.
#[derive(Clone, Copy, PartialEq)]
enum Stand {
    /// By its own style.
    Shown,
    /// Without a box.
    Hidden,
    /// At its natural width.
    Measured,
}

#[derive(Clone, Copy)]
struct Version {
    stand: Stand,
    /// The natural width with the margins, in which a percentage is zero.
    width: LayoutUnit,
    /// Whether nothing in it has changed since `width` was read.
    read: bool,
}

#[derive(Clone, Default)]
pub(super) struct Versions {
    /// Each box that chooses, and the natural width of its first version once that is known.
    boxes: BTreeMap<SlotId, Option<LayoutUnit>>,
    of: BTreeMap<SlotId, Version>,
}

/// Where the contents of each box that chooses are, their right end, and the widths of its versions.
pub(super) type Places = BTreeMap<SlotId, ([i32; 3], Vec<LayoutUnit>)>;

impl Versions {
    pub(super) fn affects(&self, id: SlotId) -> bool {
        self.boxes.contains_key(&id) || self.of.contains_key(&id)
    }

    pub(super) fn forget(&mut self, id: SlotId) {
        self.boxes.remove(&id);
        self.of.remove(&id);
    }
}

impl CoreLayoutDriver {
    fn versions(&self) -> Option<&Versions> {
        self.observations.as_deref().map(|state| &state.versions)
    }

    fn versions_mut(&mut self) -> &mut Versions {
        &mut Rc::make_mut(self.observations.get_or_insert_with(Default::default)).versions
    }

    /// Whether the solvers' style of a box differs from the authored one because it chooses or is
    /// chosen among. `None` for a version that has no box.
    pub(super) fn stands_apart(&mut self, id: SlotId, style: &ComputedStyle) -> Option<bool> {
        let state = self.versions();
        let known = state.is_some_and(|state| state.boxes.contains_key(&id));
        let stand = state.and_then(|state| state.of.get(&id)).map(|v| v.stand);
        if known != style.view_that_fits() {
            let boxes = &mut self.versions_mut().boxes;
            if known {
                boxes.remove(&id);
            } else {
                boxes.insert(id, None);
            }
        }
        match stand {
            Some(Stand::Hidden) => None,
            stand => Some(style.view_that_fits() || stand == Some(Stand::Measured)),
        }
    }

    pub(super) fn stand_as_version(&self, id: SlotId, out: &mut BoxStyle) {
        let Some(state) = self.versions() else {
            return;
        };
        if let Some(Some(width)) = state.boxes.get(&id) {
            out.contain_width(*width);
            if out.min_size[0] == LengthValue::Auto {
                out.min_size[0] = LengthValue::Px(0.);
            }
        }
        if matches!(state.of.get(&id), Some(v) if v.stand == Stand::Measured) {
            let size = out.size[0];
            let content = [SizeKeyword::MinContent, SizeKeyword::MaxContent];
            let from_content = |size| matches!(size, LengthValue::Auto | LengthValue::Keyword(_));
            // An image with a ratio and no size of its own fills the width that it is given, so it
            // adds none. With a height it has a width.
            let leaf = self
                .key_of(id)
                .and_then(|key| self.job.tree().measured_leaf(key));
            let fills = from_content(out.size[1])
                && leaf
                    .and_then(|leaf| leaf.measure([None; 2]).ok())
                    .is_some_and(|natural| natural.has_only_a_ratio(out));
            if from_content(size) || size.reads_basis(self.job.tree().calc_table()) {
                if fills {
                    out.size[0] = LengthValue::Px(0.);
                } else if !content.map(LengthValue::Keyword).contains(&size) {
                    out.size[0] = LengthValue::Keyword(SizeKeyword::MaxContent);
                }
            }
            // Nothing here may follow the box, whose own width comes from this one. A percentage
            // counts as in an intrinsic contribution (CSS Sizing 3 §5.2.1), and `fit-content`
            // without a width to fit is `max-content`.
            let table = self.job.tree().calc_table();
            for limit in [&mut out.min_size[0], &mut out.max_size[0]] {
                if *limit == LengthValue::Keyword(SizeKeyword::FitContent) {
                    *limit = LengthValue::Keyword(SizeKeyword::MaxContent);
                }
            }
            if out.max_size[0].reads_basis(table) {
                out.max_size[0] = LengthValue::Auto;
            }
            for value in out.padding.iter_mut().chain([&mut out.min_size[0]]) {
                if value.reads_basis(table) {
                    let zero = resolve_lengths([*value], [Some(LayoutUnit::ZERO)], table);
                    let px = zero.ok().and_then(|[px]| px).unwrap_or_default();
                    *value = LengthValue::Px(px.to_f64() as f32);
                }
            }
        }
    }

    /// The boxes that choose, a box before those inside it.
    fn choosing(&self) -> Vec<(SlotId, NodeKey)> {
        let Some(state) = self.versions() else {
            return Vec::new();
        };
        let boxes = state.boxes.keys();
        let mut boxes: Vec<_> = boxes
            .filter_map(|&id| {
                let depth = self.up(id).count();
                Some((depth, id, self.key_of(id)?))
            })
            .collect();
        boxes.sort_unstable_by_key(|b| b.0);
        boxes.into_iter().map(|(_, id, key)| (id, key)).collect()
    }

    /// How many boxes that choose are inside one another at most.
    pub(super) fn choosing_depth(&self) -> usize {
        let Some(state) = self.versions() else {
            return 0;
        };
        let chooses = |id: &SlotId| state.boxes.contains_key(id);
        let around = |&id: &SlotId| self.up(id).filter(chooses).count();
        state.boxes.keys().map(around).max().unwrap_or_default()
    }

    /// The box around `id`. A box in the viewport has none: the widths of those around it do not
    /// hold it.
    fn parent_of(&self, id: SlotId) -> Option<SlotId> {
        let meta = self.nodes.find(&slot_key(id))?;
        meta.parent.filter(|_| !meta.kind.is_top_layer())
    }

    /// The children of a box that it chooses among: those that neither the author nor the host has
    /// hidden and that are not laid out in the viewport.
    fn versions_of(&self, key: NodeKey) -> Vec<(SlotId, NodeKey)> {
        let children = self.job.tree().children(key).iter();
        children
            .filter_map(|&key| {
                let id = *self.key_to_slot.find(&key)?;
                let meta = self.nodes.find(&slot_key(id))?;
                let hidden = meta.style.display == exact_core::style_ir::Display::None
                    || self.covered.contains(&id);
                (!hidden && !meta.kind.is_top_layer()).then_some((id, key))
            })
            .collect()
    }

    fn stand(&mut self, id: SlotId, version: Version) -> Result<bool, CoreFault> {
        let old = self.versions_mut().of.insert(id, version);
        if old.map_or(Stand::Shown, |v| v.stand) == version.stand {
            return Ok(false);
        }
        self.restyle_slot(id)
    }

    /// Lets a child that is no longer a version stand by its own style.
    fn release_versions(&mut self) -> Result<(), CoreFault> {
        let Some(state) = self.versions().filter(|state| !state.of.is_empty()) else {
            return Ok(());
        };
        let boxes = self.choosing().into_iter();
        let current: BTreeSet<_> = boxes
            .flat_map(|(_, key)| self.versions_of(key))
            .map(|(id, _)| id)
            .collect();
        let gone = state.of.keys().copied().filter(|id| !current.contains(id));
        for id in gone.collect::<Vec<_>>() {
            self.versions_mut().of.remove(&id);
            self.restyle_slot(id)?;
        }
        Ok(())
    }

    /// A version with an edited box in it, at any depth, has to be measured again.
    fn forget_edited(&mut self) {
        let Some(state) = self.versions().filter(|state| !state.of.is_empty()) else {
            return;
        };
        let tree = self.job.tree();
        let mut changed = BTreeSet::new();
        for key in self.job.txn_edited() {
            let around = core::iter::successors(Some(key), |&key| tree.parent(key));
            let ids = around.filter_map(|key| self.key_to_slot.find(&key).copied());
            for id in ids.filter(|id| state.of.contains_key(id)) {
                // Those around it are known then too.
                if !changed.insert(id) {
                    break;
                }
            }
        }
        changed.into_iter().for_each(|id| self.forget_width(id));
    }

    /// Lets `id`, if that is a version, and the versions around it be measured again. A new style of
    /// a hidden one needs this: it has no box before and after, so layout has nothing to do for it.
    pub(super) fn forget_width(&mut self, id: SlotId) {
        if self.versions().is_none_or(|state| state.of.is_empty()) {
            return;
        }
        let around: Vec<_> = self.around(id).filter(|(_, v)| v.read).collect();
        for (id, version) in around {
            let read = false;
            self.versions_mut()
                .of
                .insert(id, Version { read, ..version });
        }
    }

    /// Lets every version be measured again, for new letters.
    pub(super) fn forget_widths(&mut self) {
        let held = self.versions().into_iter();
        let ids: Vec<_> = held.flat_map(|s| s.of.keys().copied()).collect();
        ids.into_iter().for_each(|id| self.forget_width(id));
    }

    /// Before a layout: let each version whose width is not known stand at its natural width.
    /// `edited` when there can be edits since the last one.
    pub(super) fn measure_versions(&mut self, edited: bool) -> Result<(), CoreFault> {
        if edited {
            self.release_versions()?;
            self.forget_edited();
        }
        for (_, key) in self.choosing() {
            let tree = self.job.tree();
            let mut around = core::iter::successors(Some(key), |&key| tree.parent(key));
            let laid_out = around.all(|key| tree.style(key).display != Display::None);
            let versions = self.versions_of(key);
            let last = versions.len().saturating_sub(1);
            for (i, (id, _)) in versions.into_iter().enumerate() {
                let held = self.versions().and_then(|state| state.of.get(&id)).copied();
                let mut version = held.unwrap_or(Version {
                    stand: if i == 0 { Stand::Shown } else { Stand::Hidden },
                    width: LayoutUnit::ZERO,
                    read: false,
                });
                if !version.read && laid_out && (i == 0 || i < last) {
                    version.stand = Stand::Measured;
                }
                if held.is_none_or(|v| (v.stand, v.read) != (version.stand, version.read)) {
                    self.stand(id, version)?;
                }
            }
        }
        Ok(())
    }

    /// After a layout: read the widths that it measured and choose. Whether the boxes have to be
    /// laid out again. `chosen` holds the choices of this flush. A later one only goes on to a
    /// further version, so that a box whose width follows its own height cannot alternate. With
    /// `settle` this is the last choice of the flush: a box that has not come to rest shows its last
    /// version.
    pub(super) fn choose_versions(
        &mut self,
        chosen: &mut BTreeMap<SlotId, usize>,
        settle: bool,
    ) -> Result<bool, CoreFault> {
        let mut changed = false;
        // Versions that stand at their natural widths are below one another, and their heights can
        // take room from a box. A choice made here does not bind the next one. One in a hidden
        // version can wait at its natural width and takes no room.
        let measuring = self.versions().is_some_and(|state| {
            state.of.iter().any(|(&id, version)| {
                version.stand == Stand::Measured
                    && matches!(self.nodes.find(&slot_key(id)), Some(meta) if meta.participates)
            })
        });
        let mut outdated = BTreeSet::new();
        // Whether a box has to choose after the version around it has left its natural width.
        let mut waiting = false;
        for (owner, key) in self.choosing().into_iter().rev() {
            if !matches!(self.nodes.find(&slot_key(owner)), Some(meta) if meta.participates) {
                continue;
            }
            let versions = self.versions_of(key);
            let last = versions.len().saturating_sub(1);
            let room = self.content_width(key);
            let mut waits = false;
            // The width of the box needs the first version, also where that is the last one.
            for &(id, key) in &versions[..last.max(1).min(versions.len())] {
                let state = self.versions();
                let Some(mut version) = state.and_then(|state| state.of.get(&id)).copied() else {
                    continue;
                };
                // A box inside has another width since this layout.
                if outdated.contains(&id) {
                    waits = true;
                    continue;
                }
                // Once for each measurement, so a width that follows the box's own ends here.
                if version.stand == Stand::Measured && !version.read {
                    version.width = self.natural_width(id, key)?;
                    version.read = true;
                    self.versions_mut().of.insert(id, version);
                }
            }
            if waits && !settle {
                continue;
            }
            let natural = versions.first().and_then(|v| self.width_of(v.0));
            if self.versions().and_then(|s| s.boxes.get(&owner)) != Some(&natural) {
                self.versions_mut().boxes.insert(owner, natural);
                self.restyle_slot(owner)?;
                self.measure_around(owner, &mut outdated);
                changed = true;
                waits = true;
            }
            // The versions of a box around this one can be at their natural width.
            let inside = self.in_measured(owner);
            waiting |= inside;
            waits |= inside;
            if waits && !settle {
                continue;
            }
            let fits = |&(id, _): &(SlotId, NodeKey)| self.width_of(id).is_some_and(|w| w <= room);
            let first = versions[..last].iter().position(fits).unwrap_or(last);
            let held = chosen.get(&owner).copied().unwrap_or_default();
            let at = if settle && (waits || first > held) {
                last
            } else {
                first.max(held).min(last)
            };
            if !measuring {
                chosen.insert(owner, at);
            }
            for (i, &(id, _)) in versions.iter().enumerate() {
                let state = self.versions().and_then(|s| s.of.get(&id)).copied();
                let Some(mut version) = state else { continue };
                // Its style can be the same in both stands, and then `stand` finds no change.
                changed |= waiting && version.stand == Stand::Measured;
                version.stand = if i == at { Stand::Shown } else { Stand::Hidden };
                changed |= self.stand(id, version)?;
            }
        }
        Ok(changed)
    }

    /// `id` and the boxes around it, from the inside. One in the viewport is the last: the widths of
    /// those around it do not hold it.
    fn up(&self, id: SlotId) -> impl Iterator<Item = SlotId> + '_ {
        core::iter::successors(Some(id), |&id| self.parent_of(id))
    }

    /// Leaves out of `changed` the insets of the boxes that choose and of those inside, where one
    /// around them has changed too: it moves them, and with an inset from the old place a version
    /// can seem too wide. In the `first` round, takes back what they measured in an earlier turn.
    /// Whether there were any.
    pub(super) fn hold_insets<T, U>(
        &mut self,
        changed: &mut Vec<(SlotId, T, U)>,
        first: bool,
    ) -> Result<bool, CoreFault> {
        if self.versions().is_none_or(|state| state.boxes.is_empty()) {
            return Ok(false);
        }
        let all: BTreeSet<_> = changed.iter().map(|c| c.0).collect();
        let moves = |this: &Self, id| {
            let chooses = |id| this.versions().is_some_and(|s| s.boxes.contains_key(&id));
            this.up(id).any(chooses) && this.up(id).skip(1).any(|id| all.contains(&id))
        };
        changed.retain(|c| !moves(self, c.0));
        let waits = changed.len() < all.len();
        Ok((first && self.take_back(moves)?) || waits)
    }

    /// Lets the insets of the boxes that `are` such be measured again, as on a new page. Whether
    /// any had been measured.
    fn take_back(&mut self, are: impl Fn(&Self, SlotId) -> bool) -> Result<bool, CoreFault> {
        let readers = self.observations.iter().flat_map(|state| &state.readers);
        let measured = readers.filter(|(_, r)| **r != r.unmeasured());
        let ids: Vec<_> = measured.map(|r| *r.0).filter(|&id| are(self, id)).collect();
        for &id in &ids {
            let state = Rc::make_mut(self.observations.as_mut().unwrap());
            let reader = state.readers.get_mut(&id).unwrap();
            *reader = reader.unmeasured();
            self.restyle_slot(id)?;
            self.forget_width(id);
        }
        Ok(!ids.is_empty())
    }

    /// A hidden version has no place to measure insets at. Where the contents of a box that chooses
    /// have moved since the last of the `places`, takes back the insets in its hidden versions and
    /// lets those be measured again. Whether there were any.
    ///
    /// The width of a box can follow its first version, so that measuring moves the box. When all
    /// are as in an earlier round of this flush, measuring would only go round once more.
    pub(super) fn measure_hidden_again(
        &mut self,
        places: &mut Vec<Places>,
    ) -> Result<bool, CoreFault> {
        let state = self.observations.as_deref();
        let Some(state) = state.filter(|state| !state.readers.is_empty()) else {
            return Ok(false);
        };
        let find = |id| self.nodes.find(&slot_key(id));
        let mut now = Places::new();
        for &owner in state.versions.boxes.keys() {
            let meta = find(owner).filter(|meta| meta.participates);
            let key = meta.and_then(|meta| meta.key);
            let fragment = key.and_then(|key| Some((key, self.job.accepted_fragment(key)?)));
            let Some((key, fragment)) = fragment else {
                continue;
            };
            let mut place = self.job.arena().with(fragment, |f| {
                let end = f.size.width - f.padding.right;
                [f.padding.left, f.padding.top, end].map(|v| v.raw())
            });
            for (id, meta) in self.up(owner).filter_map(|id| Some((id, find(id)?))) {
                let at = self.placed_box_offset(id, meta);
                place = [place[0] + at.x.raw(), place[1] + at.y.raw(), place[2]];
            }
            let versions = self.versions_of(key).into_iter();
            let widths = versions.filter_map(|(id, _)| self.width_of(id)).collect();
            now.insert(owner, (place, widths));
        }
        let round = places.contains(&now);
        let last = |id| Some(places.last()?.get(id)?.0);
        let moved = now.iter().filter(|(id, now)| last(id) != Some(now.0));
        let moved: BTreeSet<_> = moved.map(|(&id, _)| id).collect();
        places.push(now);
        if round {
            return Ok(false);
        }
        self.take_back(|this, id| {
            this.around(id).any(|(_, v)| v.stand == Stand::Hidden)
                && this.up(id).any(|id| moved.contains(&id))
        })
    }

    /// The versions around `owner`, from the inside.
    fn around(&self, owner: SlotId) -> impl Iterator<Item = (SlotId, Version)> + '_ {
        self.up(owner)
            .filter_map(|id| Some((id, *self.versions()?.of.get(&id)?)))
    }

    /// The versions around a box whose own width has changed have to be measured again.
    fn measure_around(&mut self, owner: SlotId, outdated: &mut BTreeSet<SlotId>) {
        outdated.extend(self.around(owner).map(|(id, _)| id));
        self.forget_width(owner);
    }

    fn width_of(&self, id: SlotId) -> Option<LayoutUnit> {
        Some(self.versions()?.of.get(&id)?.width)
    }

    fn in_measured(&self, owner: SlotId) -> bool {
        self.around(owner)
            .any(|(_, version)| version.stand == Stand::Measured)
    }

    fn content_width(&self, key: NodeKey) -> LayoutUnit {
        let border = self.job.tree().style(key).border;
        let fragment = self.job.accepted_fragment(key);
        fragment.map_or(LayoutUnit::ZERO, |id| {
            self.job.arena().with(id, |f| {
                f.size.width - f.padding.left - f.padding.right - border.left - border.right
            })
        })
    }

    fn natural_width(&self, id: SlotId, key: NodeKey) -> Result<LayoutUnit, CoreFault> {
        let tree = self.job.tree();
        let zero = [Some(LayoutUnit::ZERO); 4];
        let margins = resolve_lengths(tree.style(key).margin, zero, tree.calc_table())
            .map_err(|_| CoreFault::OutOfBounds)?;
        let size = self
            .nodes
            .find(&slot_key(id))
            .map_or(LayoutUnit::ZERO, |m| m.size.width);
        Ok(size + margins[1].unwrap_or_default() + margins[3].unwrap_or_default())
    }
}
