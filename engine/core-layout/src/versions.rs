//! `-exact-view-that-fits` chooses by natural width or by height at the offered width (LLP 1186.009).
//!
//! The width of the box comes from its first version, so no choice can change it. A version is
//! measured again when something in it changes or the box offers it a different size.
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
    /// Remember the height offered before stacking the versions for measurement.
    Wrapping(LayoutUnit),
}

#[derive(Clone, Copy)]
struct Version {
    stand: Stand,
    /// The natural width with the margins, in which a percentage is zero.
    width: LayoutUnit,
    /// Whether nothing in it has changed since `width` was read.
    read: bool,
    /// The size offered by a vertical box and the height of this version at that size.
    wrapped: Option<([LayoutUnit; 2], LayoutUnit)>,
}

#[derive(Clone, Default)]
pub(super) struct Versions {
    /// Each box that chooses, and the natural width of its first version once that is known.
    boxes: BTreeMap<SlotId, Option<LayoutUnit>>,
    of: BTreeMap<SlotId, Version>,
    /// For a box that chooses by height, the last layout of the box that decides its room.
    rooms: BTreeMap<SlotId, (SpaceId, Epoch)>,
}

#[derive(Default)]
struct Group {
    waits: bool,
    blocked: BTreeSet<usize>,
    members: Vec<(SlotId, Vec<(SlotId, NodeKey)>)>,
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
        self.rooms.remove(&id);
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
            // Keep the chosen version's margins inside the panel.
            if out.display == Display::Block && self.fits_height(id) {
                out.display = Display::FlowRoot;
            }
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
    fn choosing(&self) -> Vec<(usize, SlotId, NodeKey)> {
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
        boxes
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
            .flat_map(|(_, _, key)| self.versions_of(key))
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
            // Raising a limit can leave the current version and its box the same size.
            if self
                .key_to_slot
                .find(&key)
                .is_some_and(|&id| self.fits_height(id))
            {
                changed.extend(
                    tree.children(key)
                        .iter()
                        .filter_map(|key| self.key_to_slot.find(key).copied()),
                );
            }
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
        let around: Vec<_> = self
            .around(id)
            .filter(|(_, v)| v.read || v.wrapped.is_some())
            .collect();
        for (id, mut version) in around {
            version.read = false;
            version.wrapped = None;
            self.versions_mut().of.insert(id, version);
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
        for (_, owner, key) in self.choosing() {
            let vertical = self.fits_height(owner);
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
                    wrapped: None,
                });
                if !version.read && laid_out && (i == 0 || !vertical && i < last) {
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
    /// laid out again. `chosen` holds each box that has chosen in this flush, with its choice once
    /// that binds: a later one only goes on to a further version, so that a box whose width follows
    /// its own height cannot alternate. In the last of the `choices` of a flush, a box that has not
    /// come to rest shows its last version.
    pub(super) fn choose_versions(
        &mut self,
        chosen: &mut BTreeMap<SlotId, usize>,
        choices: &mut usize,
    ) -> Result<bool, CoreFault> {
        let (mut changed, mut anew) = (false, false);
        let settle = *choices == 1;
        let boxes = self.choosing();
        let shows = |id| {
            self.nodes
                .find(&slot_key(id))
                .is_some_and(|m| m.participates)
        };
        // Both measurements stack versions. A sibling may get less room than it will
        // after the choice, so no choice in this layout binds the next one.
        let mut measuring = self.versions().is_some_and(|state| {
            state.of.iter().any(|(&id, version)| {
                matches!(version.stand, Stand::Measured | Stand::Wrapping(_)) && shows(id)
            })
        });
        // Nor beside a box whose first version has left: it gets the width of the next one.
        measuring |= boxes.iter().any(|&(_, owner, key)| {
            let first = self
                .versions_of(key)
                .first()
                .and_then(|v| self.width_of(v.0));
            self.versions().and_then(|s| s.boxes.get(&owner)) != Some(&first) && shows(owner)
        });
        let mut outdated = BTreeSet::new();
        // Whether a box has to choose after the version around it has left its natural width.
        let mut waiting = false;
        // Finish each group before an enclosing version reads its height.
        for level in boxes.chunk_by(|a, b| a.0 == b.0).rev() {
            let mut groups = BTreeMap::<_, Group>::new();
            for &(_, owner, key) in level.iter().rev() {
                let Some(meta) = self.nodes.find(&slot_key(owner)).filter(|m| m.participates)
                else {
                    continue;
                };
                let group = if meta.style.fits_group() {
                    self.parent_of(owner)
                        .and_then(|control| self.parent_of(control))
                } else {
                    None
                };
                let versions = self.versions_of(key);
                let last = versions.len().saturating_sub(1);
                let [width, height] = self.content_room(key).unwrap_or_default();
                // What a box by height offers can be the height of the version on display, and then
                // does not tell that there is more room. So it chooses as on a new page when the
                // layout around it is new.
                let by_height = self.fits_height(owner);
                let room = by_height.then(|| self.room_of(key)).flatten();
                let known = self.versions().and_then(|s| s.boxes.get(&owner)?.as_ref());
                let begins = !chosen.contains_key(&owner) && known.is_some();
                chosen.entry(owner).or_default();
                let moved = room.is_some_and(|room| {
                    self.versions_mut().rooms.insert(owner, room) != Some(room)
                });
                if begins && moved {
                    for (i, &(id, _)) in versions.iter().enumerate() {
                        self.forget_width(id);
                        let version = self.versions().and_then(|s| s.of.get(&id)).copied();
                        if let Some(mut version) = version {
                            version.stand = if i == 0 { Stand::Shown } else { Stand::Hidden };
                            self.stand(id, version)?;
                        }
                    }
                    self.versions_mut().boxes.insert(owner, None);
                    self.restyle_slot(owner)?;
                    self.measure_around(owner, &mut outdated);
                    (changed, anew) = (true, true);
                    continue;
                }
                let mut waits = false;
                // The width of the box needs the first version, also where that is the last one.
                for &(id, key) in &versions[..last.max(1).min(versions.len())] {
                    let state = self.versions();
                    let Some(mut version) = state.and_then(|state| state.of.get(&id)).copied()
                    else {
                        continue;
                    };
                    // A box inside has another width since this layout.
                    if outdated.contains(&id) {
                        waits = true;
                        continue;
                    }
                    // Once for each measurement, so a width that follows the box's own ends here.
                    if version.stand == Stand::Measured && !version.read {
                        version.width = self.outer_size(id, key, LayoutUnit::ZERO)?.width;
                        version.read = true;
                        self.versions_mut().of.insert(id, version);
                    }
                }
                if !waits || settle {
                    let natural = versions.first().and_then(|v| self.width_of(v.0));
                    if self.versions().and_then(|s| s.boxes.get(&owner)) != Some(&natural) {
                        self.versions_mut().boxes.insert(owner, natural);
                        self.restyle_slot(owner)?;
                        self.measure_around(owner, &mut outdated);
                        changed = true;
                        waits = true;
                    }
                }
                // The versions of a box around this one can be at their natural width.
                let inside = self.in_measured(owner);
                waiting |= inside;
                waits |= inside;
                let candidates = &versions[..last];
                if let Some(parent) = group {
                    let group = groups.entry(parent).or_default();
                    // A partial choice can lay out a peer's hidden version for one pass.
                    group.waits |= waits;
                    if group.waits && !settle {
                        continue;
                    }
                    for (i, &(id, _)) in candidates.iter().enumerate() {
                        if self.width_of(id).is_none_or(|w| w > width) {
                            group.blocked.insert(i);
                        }
                    }
                    group.members.push((owner, versions));
                    continue;
                }
                if waits && !settle {
                    continue;
                }
                let first = if self.fits_height(owner) {
                    match self.first_by_height(candidates, width, height)? {
                        Some(first) => first,
                        None if settle => last,
                        None => {
                            changed = true;
                            outdated.extend(self.around(owner).map(|(id, _)| id));
                            continue;
                        }
                    }
                } else {
                    candidates
                        .iter()
                        .position(|&(id, _)| self.width_of(id).is_some_and(|w| w <= width))
                        .unwrap_or(last)
                };
                let held = chosen.get(&owner).copied().unwrap_or_default();
                let at = if settle && (waits || first > held) {
                    last
                } else {
                    first.max(held).min(last)
                };
                if !measuring {
                    chosen.insert(owner, at);
                }
                changed |= self.show_version(owner, &versions, at, waiting, &mut outdated)?;
            }
            for group in groups.into_values() {
                if group.waits && !settle {
                    continue;
                }
                let held = group
                    .members
                    .iter()
                    .filter_map(|(id, _)| chosen.get(id))
                    .copied()
                    .max()
                    .unwrap_or_default();
                let mut at = held;
                while group.blocked.contains(&at) {
                    at += 1;
                }
                if settle && (at > held || group.waits) {
                    at = usize::MAX;
                }
                for (owner, versions) in group.members {
                    let index = at.min(versions.len().saturating_sub(1));
                    if !measuring {
                        chosen.insert(owner, index);
                    }
                    changed |=
                        self.show_version(owner, &versions, index, waiting, &mut outdated)?;
                }
            }
        }
        // The layout that a box starts anew from is none of its own.
        *choices -= usize::from(changed && !anew);
        Ok(changed)
    }

    fn show_version(
        &mut self,
        owner: SlotId,
        versions: &[(SlotId, NodeKey)],
        at: usize,
        waiting: bool,
        outdated: &mut BTreeSet<SlotId>,
    ) -> Result<bool, CoreFault> {
        let mut changed = false;
        let mut switched = false;
        for (i, &(id, _)) in versions.iter().enumerate() {
            let state = self.versions().and_then(|s| s.of.get(&id)).copied();
            let Some(mut version) = state else { continue };
            // Its style can be the same in both stands, and then `stand` finds no change.
            changed |= waiting && version.stand == Stand::Measured;
            version.stand = if i == at { Stand::Shown } else { Stand::Hidden };
            switched |= self.stand(id, version)?;
        }
        if switched {
            changed = true;
            // A different child can change the height of every version around the box.
            outdated.extend(self.around(owner).map(|(id, _)| id));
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

    fn fits_height(&self, owner: SlotId) -> bool {
        self.nodes
            .find(&slot_key(owner))
            .is_some_and(|m| m.style.fits_height())
    }

    /// The layout of the box that decides the room in which `of` chooses: of the next one around it
    /// with a height of its own, or of the next one in a block, which limits no height but a
    /// percentage. `None` if that is `of` itself.
    fn room_of(&self, of: NodeKey) -> Option<(SpaceId, Epoch)> {
        let tree = self.job.tree();
        let decides = |&key: &NodeKey| {
            let style = tree.style(key);
            let heights = [style.size[1], style.min_size[1], style.max_size[1]];
            let parent = tree.parent(key).map(|parent| tree.style(parent).display);
            key != of && matches!(style.size[1], LengthValue::Px(_))
                || !parent.is_some_and(|display| display.is_flex_or_grid())
                    && !heights.iter().any(|h| h.reads_basis(tree.calc_table()))
        };
        let outer = core::iter::successors(Some(of), |&key| tree.parent(key)).find(decides)?;
        let layout = self.job.accepted_fragment(outer).filter(|_| outer != of)?;
        Some(self.job.arena().get(layout).key)
    }

    /// At their ordinary block width the versions wrap as they will on screen. Bring back
    /// hidden versions whose height is unknown together. `None` asks for that layout.
    fn first_by_height(
        &mut self,
        candidates: &[(SlotId, NodeKey)],
        width: LayoutUnit,
        height: LayoutUnit,
    ) -> Result<Option<usize>, CoreFault> {
        // While versions are stacked to be measured, the box can be taller than what it offers them.
        let waiting = candidates.iter().find_map(|(id, _)| {
            let version = self.versions()?.of.get(id)?;
            match version.stand {
                Stand::Wrapping(offered) => Some(offered),
                _ => None,
            }
        });
        let offered = waiting.unwrap_or(height);
        let mut first = candidates.len();
        let mut measuring = false;
        for (i, &(id, key)) in candidates.iter().enumerate() {
            let Some(mut version) = self.versions().and_then(|s| s.of.get(&id)).copied() else {
                continue;
            };
            let tall = match version.wrapped {
                Some((at, tall)) if at == [width, offered] && version.stand == Stand::Hidden => {
                    tall
                }
                _ if matches!(version.stand, Stand::Shown | Stand::Wrapping(_)) => {
                    let tall = self.outer_size(id, key, width)?.height;
                    let measurement = Some(([width, offered], tall));
                    if version.wrapped != measurement {
                        version.wrapped = measurement;
                        self.versions_mut().of.insert(id, version);
                    }
                    tall
                }
                _ => {
                    version.stand = Stand::Wrapping(offered);
                    self.stand(id, version)?;
                    measuring = true;
                    continue;
                }
            };
            if tall <= height {
                first = first.min(i);
            }
        }
        Ok((!measuring).then_some(first))
    }

    /// Percentage margins resolve against the offered width, or zero for intrinsic widths.
    fn outer_size(
        &self,
        id: SlotId,
        key: NodeKey,
        basis: LayoutUnit,
    ) -> Result<LayoutSize, CoreFault> {
        let tree = self.job.tree();
        let margins = resolve_lengths(tree.style(key).margin, [Some(basis); 4], tree.calc_table())
            .map_err(|_| CoreFault::OutOfBounds)?;
        let [top, right, bottom, left] = margins.map(Option::unwrap_or_default);
        let size = self
            .nodes
            .find(&slot_key(id))
            .map_or(LayoutSize::default(), |m| m.size);
        Ok(LayoutSize {
            width: size.width + left + right,
            height: size.height + top + bottom,
        })
    }
}
