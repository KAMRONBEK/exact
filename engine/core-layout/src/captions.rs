//! A native button measures its captions itself: which button owns a caption, what its label
//! says, and the box a caption gets when it leaves its button.
use super::*;

impl CoreLayoutDriver {
    /// Find the native button or pop-up whose size depends on this caption.
    pub(super) fn owning_button_slot(&self, mut slot: SlotId) -> Option<SlotId> {
        loop {
            let meta = self.nodes.find(&slot_key(slot))?;
            if !meta.is_caption {
                return meta.owns_caption().then_some(slot);
            }
            slot = meta.parent?;
        }
    }

    /// Record a native button owner whose caption text or style changed (`LLP 1258.003` D1).
    pub(super) fn mark_button_dirty(&mut self, slot: SlotId) {
        if !self.native_button_sizing {
            return;
        }
        let Some(button) = self.owning_button_slot(slot) else {
            return;
        };
        if self.dirty_buttons.insert(button) && self.txn_active {
            self.undo.push(DriverUndo::DirtyButton(button, false));
        }
    }

    pub(super) fn collect_button_caption(
        &self,
        owner: &NodeMeta,
        label: &mut String,
        first_caption_font: &mut Option<exact_core::layout_seam::FontSize>,
        symbol: &mut Option<SlotId>,
        custom_caption: &mut bool,
    ) {
        let Some(children) = &owner.captions else {
            return;
        };
        for &child in children.iter() {
            let Some(meta) = self.nodes.find(&slot_key(child)) else {
                continue;
            };
            if meta.style.display == exact_core::style_ir::Display::None {
                continue;
            }
            #[cfg(exact_button_metrics)]
            if leaf::button::has_custom_caption_style(&meta.style) {
                *custom_caption = true;
            }
            if matches!(meta.kind, LayoutKind::Text | LayoutKind::AbsentText) {
                let text = meta.text.trim();
                let listed = self.looks_for_titles() && self.reservations.contains_key(&child);
                if first_caption_font.is_none() && (listed || !text.is_empty()) {
                    *first_caption_font = Some(font_size(meta.kind, &meta.style));
                }
                if !text.is_empty() {
                    if !label.is_empty() {
                        label.push(' ');
                    }
                    label.push_str(text);
                }
            }
            if meta.kind == LayoutKind::Image && symbol.is_none() {
                if !label.is_empty() {
                    *custom_caption = true;
                }
                *symbol = Some(child);
            }
            self.collect_button_caption(meta, label, first_caption_font, symbol, custom_caption);
        }
    }

    pub(super) fn captions_mut(&mut self, holder: SlotId) -> Result<&mut Vec<SlotId>, CoreFault> {
        self.save_meta(holder);
        let parent = self
            .nodes
            .find_mut(&slot_key(holder))
            .ok_or(CoreFault::StaleSlot)?;
        Ok(Rc::make_mut(
            parent.captions.get_or_insert_with(Default::default),
        ))
    }

    /// A caption that leaves its button becomes a box of the solvers: a root in a
    /// viewport of its own, or a child of `parent`. Its own captions follow it unless
    /// it is itself a native button.
    pub(super) fn uncaption(
        &mut self,
        slot: SlotId,
        parent: Option<NodeKey>,
    ) -> Result<(), CoreFault> {
        let Some(meta) = self
            .nodes
            .get(&slot_key(slot))
            .filter(|meta| meta.is_caption)
        else {
            return Ok(());
        };
        let (kind, style, text) = (meta.kind, meta.style.clone(), meta.text.clone());
        let space = meta.root_space().unwrap_or_default();
        let markdown = meta.markdown;
        self.save_meta(slot);
        let (key, viewport, shared) =
            self.new_box(slot, kind, &style, &text, markdown, parent, space)?;
        self.key_to_slot.insert(key, slot);
        if self.txn_active {
            self.undo.push(DriverUndo::Keyed(key));
        }
        let is_leaf = self.uses_measured_leaf(kind, &style);
        let meta = self.nodes.find_mut(&slot_key(slot)).unwrap();
        (meta.key, meta.is_caption, meta.style) = (Some(key), false, shared);
        if is_leaf {
            self.releafed.push(slot);
        }
        if parent.is_none() {
            meta.parent = None;
        }
        if viewport.is_some() {
            meta.root_mut().viewport = viewport;
            if !self.roots.contains(&slot) {
                self.roots.push(slot);
                if self.txn_active {
                    self.undo.push(DriverUndo::RootAdded(slot));
                }
            }
        }
        let owner = meta.parent;
        if !captions_children(kind) && !matches!(kind, LayoutKind::Text | LayoutKind::AbsentText) {
            if let Some(children) = meta.captions.take() {
                for &caption in children.iter() {
                    self.uncaption(caption, Some(key))?;
                }
            }
        }
        self.table_on_mount(slot, owner, kind);
        Ok(())
    }

    pub(super) fn set_button_entry(&mut self, key: NodeKey, entry: Option<(bool, Solver)>) {
        let Some(map) = &self.buttons else { return };
        if entry.is_none() && map.borrow().is_empty() {
            return;
        }
        let old = {
            let mut m = map.borrow_mut();
            match entry {
                Some(v) => m.insert(key, v),
                None => m.remove(&key),
            }
        };
        if old != entry && self.txn_active {
            self.undo.push(DriverUndo::ButtonChanged { key, old });
        }
    }

    /// A button box's rule, read from the box its solver places it in: its parent, or
    /// a root's viewport, a block.
    pub(super) fn update_button_registration(
        &mut self,
        key: NodeKey,
        kind: LayoutKind,
        box_style: &BoxStyle,
    ) {
        if self.buttons.is_none() {
            return;
        }
        if kind == LayoutKind::ButtonBox {
            let tree = self.job.tree();
            let parent_disp = tree.parent(key).map(|pk| tree.style(pk).display);
            let fits = exact_layout_block::button_fits(box_style, parent_disp);
            let inner = match box_style.display {
                Display::Flex => Solver::Flex,
                Display::Grid => Solver::Grid,
                _ => Solver::Block,
            };
            self.set_button_entry(key, Some((fits, inner)));
        } else {
            self.set_button_entry(key, None);
        }
    }
}
