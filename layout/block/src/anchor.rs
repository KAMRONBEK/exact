//! Named anchor queries in unfragmented block flow (CSS Anchor Positioning 1 §§2.3, 3.2, 5.1).
use super::PositionedBox;
use alloc::{collections::BTreeMap, vec};
use exact_layout::*;

/// Physical, containing-block logical or querying-box logical dimension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnchorAxis {
    Width,
    Height,
    Inline,
    Block,
    SelfInline,
    SelfBlock,
}

/// Physical sides in the order of `BoxStyle::inset`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InsetEdge {
    Top,
    Right,
    Bottom,
    Left,
}

impl InsetEdge {
    fn axis(self) -> usize {
        usize::from(matches!(self, Self::Top | Self::Bottom))
    }

    fn high(self) -> bool {
        matches!(self, Self::Right | Self::Bottom)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnchorSide {
    Edge(InsetEdge),
    Center,
    /// From logical start to end in the containing block.
    Percentage(AuthoredPercentage),
}

struct Geometry {
    origin: [LayoutSum; 2],
    size: LayoutSize,
}

struct Block {
    order: usize,
    /// The parent for a box in flow, or the absolute containing block.
    container: Option<NodeKey>,
    absolute: bool,
    unmapped_effect: bool,
    geometry: Option<Geometry>,
}

/// The scope of one layout. Resolve independent queries together, then lay out
/// the changed absolute boxes. Rebuild the scope after a change to an anchor.
///
/// Supply all boxes with the queried name. Chromium 156 takes the last
/// eligible box in tree order even when the draft prefers an ancestor
/// (LLP 1186.000 S8.2). A missing anchor leaves the declaration to its
/// fallback or the invalid-at-computed-value rule.
pub struct AnchorSizes<'a> {
    tree: &'a dyn LayoutTree,
    blocks: BTreeMap<NodeKey, Block>,
}

impl<'a> AnchorSizes<'a> {
    pub fn from_layout<T: LayoutTree>(job: &'a LayoutJob<T>) -> Result<Self, &'static str> {
        let root = job.accepted_root().ok_or("anchor layout root")?;
        let tree = job.tree();
        let mut blocks = BTreeMap::new();
        // Hoisted absolute children can be placed in a different order from
        // the source. Only the source tree determines which name wins.
        let root_node = job.arena().borrow(root).node;
        if !tree.contains(root_node) || tree.parent(root_node).is_some() {
            return Err("anchor layout root");
        }
        let mut pending = vec![(root_node, None)];
        while let Some((node, absolute_container)) = pending.pop() {
            let style = tree.style(node);
            if style.display == Display::None {
                continue;
            }
            if !matches!(style.display, Display::Block | Display::FlowRoot)
                || !matches!(
                    style.position,
                    Position::Static | Position::Relative | Position::Absolute
                )
                || style.establishes_columns()
                || style.size_containment().is_some()
            {
                return Err("anchor block flow");
            }
            let absolute = style.position == Position::Absolute;
            let container = if absolute {
                absolute_container
            } else {
                tree.parent(node)
            };
            blocks.insert(
                node,
                Block {
                    order: blocks.len(),
                    container,
                    absolute,
                    unmapped_effect: style.contains_fixed,
                    geometry: None,
                },
            );
            let next = if style.contains_positioned(Position::Absolute) {
                Some(node)
            } else {
                absolute_container
            };
            pending.extend(tree.children(node).iter().rev().map(|&child| (child, next)));
        }

        // Follow relative shifts and hoisted boxes. Keep page origins in
        // LayoutSum and convert only the final inset to LayoutUnit.
        let mut fragments = vec![(root, [LayoutSum::ZERO; 2])];
        while let Some((id, origin)) = fragments.pop() {
            let fragment = job.arena().borrow(id);
            let block = blocks
                .get_mut(&fragment.node)
                .ok_or("anchor block fragment")?;
            if fragment.key.1 != tree.epoch(fragment.node) {
                return Err("stale anchor fragment");
            }
            if fragment.index != 0 || fragment.break_token.is_some() || block.geometry.is_some() {
                return Err("fragmented anchor box");
            }
            block.geometry = Some(Geometry {
                origin,
                size: fragment.size,
            });
            fragments.extend(fragment.children.iter().map(|c| {
                let x = origin[0].add_unit(c.offset.x);
                let y = origin[1].add_unit(c.offset.y);
                (job.published_child(c.fragment), [x, y])
            }));
        }
        if blocks.values().any(|block| block.geometry.is_none()) {
            return Err("missing anchor fragment");
        }
        Ok(Self { tree, blocks })
    }

    /// Supply only boxes whose complete effect is known to be an identity
    /// transform. They still contain fixed descendants. Every other fixed
    /// containing block on the path requires a coordinate mapping.
    pub fn with_identity_transforms(
        mut self,
        nodes: impl IntoIterator<Item = NodeKey>,
    ) -> Result<Self, &'static str> {
        for node in nodes {
            let block = self.blocks.get_mut(&node).ok_or("anchor transform")?;
            if !self.tree.style(node).contains_fixed {
                return Err("anchor transform");
            }
            block.unmapped_effect = false;
        }
        Ok(self)
    }

    fn lookup(
        &self,
        target: NodeKey,
        candidates: &[NodeKey],
    ) -> Result<Option<(NodeKey, &Geometry)>, &'static str> {
        let query = self.blocks.get(&target).ok_or("anchor target")?;
        let container = query
            .container
            .filter(|_| query.absolute)
            .ok_or("anchor containing block")?;
        // At the shared containing block, an in-flow subtree is already
        // laid out. An absolute subtree must precede the query.
        let available = |node: &NodeKey| {
            let candidate = self.blocks.get(node)?;
            let mut block = candidate;
            let mut crosses_space = false;
            loop {
                crosses_space |= block.unmapped_effect;
                let parent = block.container?;
                if parent == container {
                    return (!block.absolute || block.order < query.order)
                        .then_some((candidate, crosses_space));
                }
                block = self.blocks.get(&parent)?;
            }
        };
        let Some((anchor, crosses_space)) = candidates
            .iter()
            .filter_map(available)
            .max_by_key(|(block, _)| block.order)
        else {
            return Ok(None);
        };
        // A fixed containing block can transform the anchor's border box.
        // Only the winner needs a mapping into the query's containing block.
        if crosses_space {
            return Err("anchor coordinate space");
        }
        let geometry = anchor.geometry.as_ref().ok_or("missing anchor fragment")?;
        Ok(Some((container, geometry)))
    }

    /// Resolve `anchor-size()` from all boxes with the queried name.
    pub fn resolve(
        &self,
        target: NodeKey,
        candidates: &[NodeKey],
        axis: AnchorAxis,
    ) -> Result<Option<LayoutUnit>, &'static str> {
        let Some((container, anchor)) = self.lookup(target, candidates)? else {
            return Ok(None);
        };
        let vertical = |node| self.tree.style(node).writing.mode.is_vertical();
        let height = match axis {
            AnchorAxis::Width => false,
            AnchorAxis::Height => true,
            AnchorAxis::Inline => vertical(container),
            AnchorAxis::Block => !vertical(container),
            AnchorAxis::SelfInline => vertical(target),
            AnchorAxis::SelfBlock => !vertical(target),
        };
        Ok(Some(if height {
            anchor.size.height
        } else {
            anchor.size.width
        }))
    }

    /// Resolve `anchor()` from the containing padding edge to a point on
    /// the named border box. A missing anchor or a perpendicular side
    /// selects the declaration's fallback. The inset is already inside
    /// any host clearance, so the target must not credit it again.
    pub fn resolve_inset(
        &self,
        target: NodeKey,
        candidates: &[NodeKey],
        inset: InsetEdge,
        side: AnchorSide,
    ) -> Result<Option<LayoutUnit>, &'static str> {
        let Some((container, anchor)) = self.lookup(target, candidates)? else {
            return Ok(None);
        };
        let cb = self.blocks[&container]
            .geometry
            .as_ref()
            .ok_or("missing anchor fragment")?;
        let axis = inset.axis();
        let style = self.tree.style(container);
        let length = [anchor.size.width, anchor.size.height][axis];
        let point_offset = |percentage| {
            let reversed = style.writing.reversed_physical_axes()[axis];
            anchor_offset(length, percentage, reversed).ok_or("anchor percentage")
        };
        let delta = match side {
            AnchorSide::Edge(edge) if edge.axis() != axis => return Ok(None),
            AnchorSide::Edge(edge) if edge.high() => LayoutSum::ZERO.add_unit(length),
            AnchorSide::Edge(_) => LayoutSum::ZERO,
            AnchorSide::Center => point_offset(None)?,
            AnchorSide::Percentage(percent) => point_offset(Some(percent))?,
        };
        let cl = style.absolute_clearance;
        if self.tree.style(target).positioned_flags & (1 << inset as usize) != 0
            && [cl.top, cl.right, cl.bottom, cl.left][inset as usize] > LayoutUnit::ZERO
        {
            return Err("anchor clearance");
        }
        let rect = PositionedBox::padding_box(style.padding_edge_inset(), cl, cb.size);
        let low = cb.origin[axis].add_unit([rect.x, rect.y][axis]);
        let point = i128::from(anchor.origin[axis].raw()) + i128::from(delta.raw());
        let distance = if inset.high() {
            let high = low.add_unit([rect.width, rect.height][axis]);
            i128::from(high.raw()) - point
        } else {
            point - i128::from(low.raw())
        };
        let raw = i32::try_from(distance).map_err(|_| "anchor distance")?;
        Ok(Some(LayoutUnit::from_raw(raw)))
    }
}
