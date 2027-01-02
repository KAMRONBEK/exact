//! Native `<dialog>` / `role="alertdialog"` presentation and closed-state tracking for
//! `android/hybrid` (`P1`, `P9`, `P12`).
//!
//! Commanded dialogs carry `FLAG_DIALOG_ROOT`. The page neither paints those subtrees
//! nor exposes them to input or accessibility. Android gives custom dialogs their own
//! canvas and field host. Native alerts and action sheets use `AlertDialog`.
//!
//! Both declarative invokers and imperative commands use the session's open stack.
//! An alert action closes its alert. A button inside a custom sheet or popover keeps
//! its ordinary press and invoker behavior. The opening command determines whether
//! a centered panel blocks input to windows underneath it.

use exact_engine_api::{ContentOwnerId, DialogAction, DialogCommand, OwnerSample, Verdict};
use exact_scene::{
    Dialog, DialogPart, Invocation, Kind, NativeEvent, Revision, Snapshot, Table, Text,
};
use std::collections::BTreeSet;

/// 4-byte magic (`"EXDG"`, little-endian) identifying the trailing dialog table in a delta frame.
pub const DIALOG_TAIL_MAGIC: u32 = 0x4558_4447;

/// In place of a box: the popover is about to close, so it stays where it is.
#[cfg(exact_popover_anchor)]
pub const HOLD: u32 = u32::MAX;

/// In place of a box: the menu opens at a point, and its coordinates follow.
#[cfg(exact_popover_anchor)]
pub const POINT: u32 = u32::MAX - 1;

/// Pending declarative `commandfor` / `command` transition queued by `try_press_dialog` when the
/// activating press produced a new engine revision that must advance `Session.snapshot` before
/// opening/toggling the target dialog (so handlers that unmount, make inert, or imperatively close
/// the target take precedence over the stale pre-turn snapshot).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PendingInvokerTransition {
    pub(crate) target: u32,
    pub(crate) command: u32,
    pub(crate) opener: (u32, u32),
    /// Where a finger asked for the menu, as the bits of two page coordinates.
    #[cfg(all(exact_context_events, exact_popover_anchor))]
    pub(crate) point: Option<[u32; 2]>,
}

impl PendingInvokerTransition {
    fn opens(&self, dialogs: &DialogHostState) -> bool {
        matches!(self.command, 1 | 4) || (self.command == 6 && !dialogs.is_open(self.target))
    }
}

/// Per-session dialog presentation state owned by [`crate::Session`] (`P12`).
#[derive(Default)]
pub struct DialogHostState {
    pub(crate) dialog_commands_enabled: bool,
    /// Ordered open dialog stack (bottom -> top): `(node, generation)`.
    pub(crate) open: Vec<(u32, u32)>,
    /// Opened by a popover command. A show-modal can target the very same node.
    #[cfg(any(exact_popovers, not(exact_core_product)))]
    pub(crate) popovers: BTreeSet<u32>,
    #[cfg(any(exact_popovers, all(exact_android_canvas, not(exact_core_product))))]
    pub(crate) changed_panels: BTreeSet<u32>,
    /// Source and generation, and whether an action named the source explicitly.
    #[cfg(exact_popover_anchor)]
    pub(crate) openers: std::collections::BTreeMap<u32, ((u32, u32), bool)>,
    #[cfg(all(exact_context_events, exact_popover_anchor))]
    pub(crate) points: std::collections::BTreeMap<u32, [u32; 2]>,
    /// Live commanded dialog root IDs currently marked `FLAG_DIALOG_ROOT` on the wire (`P1`).
    pub(crate) hidden_roots: BTreeSet<u32>,
    /// Cache only nonempty `EXDG` tables so removing the last dialog sends one clear.
    pub(crate) last_tail: Option<DialogTail>,
    /// Whether local dialog state changed and requires emitting a lightweight tail-only delta.
    pub(crate) pending_tail_sync: bool,
    /// Declarative invoker commands waiting for the press turn's revision to advance `snapshot`.
    pub(crate) deferred_invokers: Vec<PendingInvokerTransition>,
    /// Dialogs whose imperative `close()` arrived on the same press turn as a deferred invoker,
    /// suppressing a stale declarative `show-modal` for that target in the same turn.
    pub(crate) closed_in_pending_turn: BTreeSet<u32>,
    /// Monotonic request counter for `NativeEvent::RequestClose` (`cancel` event negotiation).
    pub(crate) next_request: u64,
    /// Last monotonic host timestamp passed into any session method (`now_ms`), reused when
    /// imperative `close()` triggers `NativeEvent::Close` during delta acknowledgement.
    pub(crate) last_now_ms: u64,
    /// Dirty flag set when a revision touched any dialog, dialog part, or text/node inside a
    /// mounted alert subtree, so unrelated edits skip rebuilding `DialogTail` (`P1`).
    pub(crate) projection_dirty: bool,
    /// The top dialog, and the field in it whose last text the app refused.
    pub(crate) refused_text: Option<(u32, u32)>,
    /// Modal route groups shown in a sheet, lowest first, and every page of theirs.
    pub(crate) routes: Vec<crate::route_sheets::RouteSheet>,
    pub(crate) route_pages: BTreeSet<u32>,
    /// The group that the last revision moved from its sheet to the main window.
    #[cfg(any(exact_route_sheets, not(exact_core_product)))]
    pub(crate) outgrown: Option<u32>,
    /// Dialogs that one batch closed and opened again. The next tail asks for new windows.
    pub(crate) reopened: Vec<u32>,
}

/// Decoded dialog action row carried inside an `EXDG` tail (for hostless tests and wire checks).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DialogTailAction {
    pub node: u32,
    pub generation: u32,
    pub style: u8,
    pub enabled: bool,
    pub title: String,
    pub test_id: String,
}

/// Decoded dialog row carried inside an `EXDG` tail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DialogTailRow {
    pub node: u32,
    pub generation: u32,
    pub kind: u8,
    pub commanded: bool,
    /// The window on screen belongs to an opening that has ended.
    pub reopened: bool,
    pub closedby: u8,
    pub open: bool,
    #[cfg(any(exact_popovers, not(exact_core_product)))]
    pub popover: bool,
    /// For a popover with a `position-anchor` or a `position-area`: the box that it names, the
    /// button that opened it and its area.
    /// A box or button that is gone is zero, or [`HOLD`] for a box that leaves with its popover.
    /// For a menu that a finger asked for: `POINT` and two coordinates.
    #[cfg(exact_popover_anchor)]
    pub place: Option<[u32; 3]>,
    /// What covers the page behind a modal dialog: an ARGB colour, and the bits of the radius of
    /// a blur in layout units.
    #[cfg(exact_dialog_backdrop)]
    pub backdrop: Option<[u32; 2]>,
    pub grabber: u8,
    /// None follows the window's colour scheme.
    pub panel_dark: Option<bool>,
    /// A declared top radius overrides the platform corners even when it resolves to zero.
    pub radius_written: bool,
    /// The first page of a modal route's group, or zero for a dialog.
    #[cfg(any(exact_route_sheets, not(exact_core_product)))]
    pub root: u32,
    /// The height that the first page asks for and the number of the request. Zeros for a dialog,
    /// whose row leaves them out.
    #[cfg(any(exact_route_sheets, not(exact_core_product)))]
    pub asked: [u32; 2],
    /// The stops that a route sheet offers now, a bit for each of `detents`. Zero is all of them.
    #[cfg(any(exact_sheet_stops, not(exact_core_product)))]
    pub offered: u32,
    /// Whether a stop as tall as the window reaches the top of the screen.
    #[cfg(any(exact_full_size_sheets, not(exact_core_product)))]
    pub full_size: bool,
    pub title: String,
    pub detents: String,
    pub message: String,
    pub actions: Vec<DialogTailAction>,
}

/// Decoded `EXDG` dialog tail payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DialogTail {
    pub dialogs: Vec<DialogTailRow>,
    pub open_stack: Vec<u32>,
}

impl DialogHostState {
    /// Switching between zero and no radius can leave every scene row unchanged.
    pub(crate) fn sync_radius(&mut self, engine: &crate::core_engine::CoreEngine) {
        if let Some(tail) = &self.last_tail {
            self.pending_tail_sync |= tail.dialogs.iter().any(|row| {
                row.open
                    && matches!(row.kind, 1 | 3)
                    && row.radius_written != engine.dialog_radius_written(row.node)
            });
        }
    }

    /// Remember whether the app took the text that a person left in a field.
    pub(crate) fn note_text(&mut self, snapshot: &Snapshot, node: u32, accepted: bool) {
        if !accepted {
            // A field behind the dialog can also refuse its text.
            let mut around = core::iter::successors(Some(node), |&node| snapshot.parent(node));
            if let Some(&(dialog, _)) = self.open.last() {
                if around.any(|node| node == dialog) {
                    self.refused_text = Some((dialog, node));
                }
            }
        } else if self.refused_text.is_some_and(|(_, field)| field == node) {
            self.refused_text = None;
        }
    }

    pub fn is_open(&self, node: u32) -> bool {
        self.open.iter().any(|&(id, _)| id == node)
    }

    fn is_popover(&self, _node: u32) -> bool {
        #[cfg(any(exact_popovers, not(exact_core_product)))]
        return self.popovers.contains(&_node);
        #[cfg(not(any(exact_popovers, not(exact_core_product))))]
        false
    }

    /// Whether a scene command can close `node` as it is open now. As in HTML, `close` and
    /// `request-close` leave a popover open, and the popover commands leave a modal dialog open.
    /// A native alert has one presentation, which each of them closes.
    fn closes(&self, snapshot: &Snapshot, command: u32, node: u32) -> bool {
        match command {
            2 | 3 => !self.is_popover(node),
            5 | 6 => {
                let row = snapshot.row::<Dialog>(node);
                self.is_popover(node) || row.is_some_and(|(dialog, _)| dialog.kind != 3)
            }
            _ => false,
        }
    }

    /// True when any deferred declarative invoker is queued to open a dialog (`show-modal`,
    /// `show-popover`, or `toggle-popover` on a currently closed target).
    pub(crate) fn has_pending_open(&self) -> bool {
        self.deferred_invokers.iter().any(|item| item.opens(self))
    }

    /// Whether the page leaves `node` to a dialog or a route's sheet.
    pub(crate) fn has_own_window(&self, node: u32) -> bool {
        self.hidden_roots.contains(&node) || self.in_route_sheet(node)
    }

    pub fn open_ids(&self) -> Vec<u32> {
        self.open.iter().map(|&(id, _)| id).collect()
    }

    /// A popover leaves lower surfaces reachable down to the first modal window.
    #[cfg(any(
        exact_hrefs,
        all(exact_android_canvas, any(exact_canvas_pans, not(exact_core_product)))
    ))]
    pub(crate) fn blocks_background_node(&self, snapshot: &Snapshot, node: u32) -> bool {
        let mut root = node;
        for _ in 0..crate::MAX_SCENE_DEPTH {
            if root == 0 || self.hidden_roots.contains(&root) {
                break;
            }
            root = snapshot.parent(root).unwrap_or(0);
        }
        for &(id, _) in self.open.iter().rev() {
            if id == root {
                return false;
            }
            #[cfg(any(exact_popovers, not(exact_core_product)))]
            if self.popovers.contains(&id) {
                continue;
            }
            return true;
        }
        root != 0
    }

    pub fn clear_cache(&mut self) {
        self.hidden_roots.clear();
        self.route_pages.clear();
        self.last_tail = None;
        self.projection_dirty = true;
    }

    /// True when `id` is a commanded native `<dialog>` root (`commanded != 0`), matching
    /// `DialogHost.row(_:)` in `apple/swift/Dialogs.swift`. Uncommanded `role="alertdialog"`
    /// boxes stay inline in the page layout.
    pub fn is_commanded_dialog(snapshot: &Snapshot, id: u32) -> bool {
        snapshot
            .row::<Dialog>(id)
            .is_some_and(|(dlg, _)| dlg.commanded != 0)
    }

    /// Incrementally update `hidden_roots` from `rev` (or rebuild on `whole`) and return the
    /// nodes whose `FLAG_DIALOG_ROOT` bit flipped so only those nodes re-encode `MASK_GEOM` (`P1`).
    pub(crate) fn update_hidden_roots(
        &mut self,
        snapshot: &Snapshot,
        rev: Option<&Revision>,
        whole: bool,
    ) -> Vec<u32> {
        if whole || rev.is_none() {
            self.hidden_roots.clear();
            for id in snapshot.all_reading_order() {
                if Self::is_commanded_dialog(snapshot, id) {
                    self.hidden_roots.insert(id);
                }
            }
            self.projection_dirty = true;
            return Vec::new();
        }
        let rev = rev.unwrap();
        let mut flipped = Vec::new();
        if !rev.dialogs.is_empty() || !rev.dialogparts.is_empty() {
            self.projection_dirty = true;
        }
        for row in &rev.dialogs {
            let now = Self::is_commanded_dialog(snapshot, row.node);
            let had = self.hidden_roots.contains(&row.node);
            if now && !had {
                self.hidden_roots.insert(row.node);
                flipped.push(row.node);
            } else if !now && had {
                self.hidden_roots.remove(&row.node);
                flipped.push(row.node);
            }
        }
        for rem in &rev.removals {
            if rem.table == Table::Dialog as u32
                || rem.table == Table::DialogPart as u32
                || rem.table == Table::Node as u32
            {
                let id = rem.key as u32;
                if rem.table == Table::Dialog as u32 || rem.table == Table::DialogPart as u32 {
                    self.projection_dirty = true;
                }
                if self.hidden_roots.contains(&id) && !Self::is_commanded_dialog(snapshot, id) {
                    self.hidden_roots.remove(&id);
                    self.projection_dirty = true;
                    if rem.table != Table::Node as u32 {
                        flipped.push(id);
                    }
                }
            }
        }
        if !self.projection_dirty && !self.hidden_roots.is_empty() {
            // Check whether any mutated node/text/label lives inside a mounted commanded dialog
            // (e.g., an alert message text or action disabled/label toggle).
            let inside_dialog = |mut id: u32| -> bool {
                for _ in 0..crate::MAX_SCENE_DEPTH {
                    if self.hidden_roots.contains(&id) {
                        return true;
                    }
                    let Some(parent) = snapshot.parent(id) else {
                        break;
                    };
                    id = parent;
                }
                false
            };
            if rev.nodes.iter().any(|n| inside_dialog(n.node))
                || rev.texts.iter().any(|t| inside_dialog(t.node))
                || rev.labels.iter().any(|l| inside_dialog(l.node))
            {
                self.projection_dirty = true;
            }
        }
        flipped
    }

    /// Reconcile `open` stack against the current `snapshot`, removing dialogs that disappeared,
    /// changed generation, lost their commanded `Dialog` row, or became inert.
    /// Returns retired `(node, generation)` pairs from topmost down and whether `open` changed.
    pub fn reconcile(&mut self, snapshot: &Snapshot) -> (Vec<(u32, u32)>, bool) {
        let mut retired = Vec::new();
        self.open.retain(|&(id, gen)| {
            let live = snapshot.item(id).is_some_and(|i| i.node.generation == gen)
                && Self::is_commanded_dialog(snapshot, id)
                && !snapshot.inert(id);
            if !live {
                retired.push((id, gen));
            }
            live
        });
        retired.reverse();
        let changed = !retired.is_empty();
        self.projection_dirty |= changed;
        (retired, changed)
    }

    fn open_dialog(&mut self, snapshot: &Snapshot, target: u32, _popover: bool) -> bool {
        if !snapshot.dialog_can_open(target, !_popover) {
            return false;
        }
        let Some(item) = snapshot.item(target) else {
            return false;
        };
        if let Some(pos) = self.open.iter().position(|&(id, _)| id == target) {
            if self.open[pos].1 == item.node.generation {
                return false;
            }
            self.open.remove(pos);
        }
        #[cfg(any(exact_popovers, not(exact_core_product)))]
        if _popover && matches!(snapshot.row::<Dialog>(target), Some((d, _)) if d.kind == 3) {
            self.popovers.insert(target);
        } else {
            self.popovers.remove(&target);
        }
        #[cfg(exact_popover_anchor)]
        self.openers.remove(&target);
        #[cfg(all(exact_context_events, exact_popover_anchor))]
        self.points.remove(&target);
        self.open.push((target, item.node.generation));
        self.refused_text.take_if(|(dialog, _)| *dialog == target);
        self.projection_dirty = true;
        true
    }

    #[cfg(exact_popover_anchor)]
    fn area(&self, engine: &crate::core_engine::CoreEngine, popover: u32) -> Option<u32> {
        // An action without a source sends an empty placement so the window
        // moves back to the center even if it was previously anchored.
        let action = self.openers.get(&popover).is_none_or(|&(_, named)| named);
        engine.popover_area(popover, action)
    }

    #[cfg(exact_popover_anchor)]
    fn place(
        &self,
        engine: &crate::core_engine::CoreEngine,
        snapshot: &Snapshot,
        popover: u32,
    ) -> Option<[u32; 3]> {
        #[cfg(all(exact_context_events, exact_popover_anchor))]
        if let Some(&[x, y]) = self.points.get(&popover) {
            return Some([POINT, x, y]);
        }
        let area = self.area(engine, popover)?;
        let anchor = snapshot.row::<DialogPart>(popover);
        let named = self.openers.get(&popover).is_some_and(|&(_, named)| named);
        let anchor = anchor.filter(|(part, _)| part.part == 5 && !named);
        let opener =
            self.openers
                .get(&popover)
                .map(|(source, _)| source)
                .filter(|&&(node, generation)| {
                    let item = snapshot.item(node);
                    item.is_some_and(|i| i.node.generation == generation)
                });
        // The press that removed the box can also close the popover, one frame later.
        let mut waiting = self.deferred_invokers.iter();
        let closes = waiting.any(|i| {
            if !i.opens(self) {
                return i.target == popover && self.closes(snapshot, i.command, popover);
            }
            let opener = (i.command != 1).then_some(i.opener.0);
            let hidden = self.hidden_by(engine, snapshot, i.target, opener);
            !self.is_open(i.target) && hidden.iter().any(|&(id, _)| id == popover)
        });
        Some([
            anchor.map_or(if closes { HOLD } else { 0 }, |(part, _)| part.owner),
            opener.map_or(0, |&(node, _)| node),
            area,
        ])
    }

    /// The popovers that opening `target` hides in HTML, topmost first. An `auto` popover and a
    /// modal dialog hide the `auto` and `hint` ones, and a `hint` hides the hints. A popover that
    /// holds `target`, or the `opener` of a popover, stays with all below it.
    #[cfg(any(exact_popovers, all(exact_android_canvas, not(exact_core_product))))]
    fn hidden_by(
        &self,
        engine: &crate::core_engine::CoreEngine,
        snapshot: &Snapshot,
        target: u32,
        opener: Option<u32>,
    ) -> Vec<(u32, u32)> {
        let mode = |id: u32| match id != target && self.popovers.contains(&id) {
            true => engine.popover_mode(id),
            false => 0,
        };
        let reach = opener.map_or(2, |_| engine.popover_mode(target));
        let holds = |id: u32, node: u32| {
            let mut around = std::iter::successors(Some(node), |&n| snapshot.parent(n));
            around.any(|node| node == id)
        };
        let kept = self.open.iter().rposition(|&(id, _)| {
            mode(id) != 0 && (holds(id, target) || opener.is_some_and(|opener| holds(id, opener)))
        });
        let above = &self.open[kept.map_or(0, |at| at + 1)..];
        (above.iter().rev().copied())
            .filter(|&(id, _)| (1..=reach).contains(&mode(id)))
            .collect()
    }

    fn closedby(&self, row: &Dialog, _engine: &crate::core_engine::CoreEngine) -> u32 {
        #[cfg(any(exact_popovers, all(exact_android_canvas, not(exact_core_product))))]
        if row.kind == 3 && (!self.is_open(row.node) || self.popovers.contains(&row.node)) {
            return _engine.popover_closedby(row);
        }
        row.closedby
    }

    /// Close `target` (and any dialogs stacked above it, matching UIKit's modal chain semantics).
    /// Returns closed `(node, generation)` pairs from topmost down.
    pub fn close_dialog(&mut self, target: u32) -> Option<Vec<(u32, u32)>> {
        let pos = self.open.iter().position(|&(id, _)| id == target)?;
        let mut closed: Vec<(u32, u32)> = self.open.drain(pos..).collect();
        closed.reverse();
        self.projection_dirty = true;
        Some(closed)
    }
}

/// Classify how pressing `node` interacts with native dialogs and declarative invokers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogPressAction {
    /// Ordinary button (including ordinary interactive buttons inside a custom `<dialog>` sheet).
    Ordinary,
    /// Native alert/action-sheet action button (`DialogPart::part == 4` on `kind == 0 || kind == 2`).
    AlertAction { owner: u32 },
    /// Declarative invoker (`commandfor` / `command`) targeting a commanded dialog.
    Invoker { target: u32, command: u32 },
}

pub fn classify_press(snapshot: &Snapshot, node: u32) -> DialogPressAction {
    // Native alert actions (`kind == 0 || kind == 2`) dismiss their owning alert on activation.
    if let Some((p, _)) = snapshot.row::<DialogPart>(node) {
        if p.part == 4 {
            if let Some((owner_row, _)) = snapshot.row::<Dialog>(p.owner) {
                if owner_row.commanded != 0 && (owner_row.kind == 0 || owner_row.kind == 2) {
                    return DialogPressAction::AlertAction { owner: p.owner };
                }
            }
        }
    }
    // Declarative invokers (`commandfor` / `command`) work both outside and inside custom sheets
    // (including opening a nested dialog or closing the enclosing sheet via `command="close"`).
    if let Some((inv, _)) = snapshot.row::<Invocation>(node) {
        if DialogHostState::is_commanded_dialog(snapshot, inv.target) {
            return DialogPressAction::Invoker {
                target: inv.target,
                command: inv.command,
            };
        }
    }
    DialogPressAction::Ordinary
}

fn collect_dialog_message_and_actions(
    snapshot: &Snapshot,
    dialog_id: u32,
    test_ids: &std::collections::HashMap<u32, String>,
) -> (String, Vec<DialogTailAction>) {
    let mut messages = Vec::new();
    let mut actions = Vec::new();
    let mut stack = vec![dialog_id];
    let mut visited = BTreeSet::new();
    while let Some(id) = stack.pop() {
        if !visited.insert(id) {
            continue;
        }
        if id != dialog_id && snapshot.row::<Dialog>(id).is_some() {
            continue;
        }
        if let Some((part, _)) = snapshot.row::<DialogPart>(id) {
            if part.owner == dialog_id {
                if part.part == 2 {
                    if let Some(item) = snapshot.item(id) {
                        if item.node.kind == Kind::Text as u32 {
                            if let Some((_, text)) = snapshot.row::<Text>(id) {
                                if !text.is_empty() {
                                    messages.push(text.as_str());
                                }
                            }
                        }
                    }
                } else if part.part == 4 {
                    if let Some(item) = snapshot.item(id) {
                        let enabled = item.node.flags & exact_scene::flag::DISABLED == 0
                            && !snapshot.inert(id);
                        let title = snapshot.name(id).unwrap_or_default();
                        let test_id = test_ids.get(&id).cloned().unwrap_or_default();
                        actions.push(DialogTailAction {
                            node: id,
                            generation: item.node.generation,
                            style: part.style.min(2) as u8,
                            enabled,
                            title,
                            test_id,
                        });
                    }
                    continue;
                }
            }
        }
        if let Some(item) = snapshot.item(id) {
            for &c in item.children.iter().rev() {
                stack.push(c);
            }
        }
    }
    (messages.join("\n"), actions)
}

/// The host's own dimming, for a `::backdrop` with a blur alone (`DEFAULT_SHEET_DIM` in Kotlin).
#[cfg(exact_dialog_backdrop)]
const HOST_DIM: u32 = 0x7300_0000;

/// The `::backdrop` of `dialog`, in the colour scheme of that dialog. An alert has the system's.
#[cfg(exact_dialog_backdrop)]
fn backdrop(
    engine: &crate::core_engine::CoreEngine,
    snapshot: &Snapshot,
    dialog: u32,
    dark: bool,
) -> Option<[u32; 2]> {
    let (row, _) = snapshot.row::<Dialog>(dialog)?;
    let backdrop = matches!(row.kind, 1 | 3).then(|| engine.dialog_backdrop(dialog))??;
    let dark = crate::material::effective_dark(snapshot, dialog, dark, false);
    let color = backdrop.color.map(|pair| pair[usize::from(dark)]);
    let color = color.map_or(HOST_DIM, crate::delta::rgba_to_argb);
    Some([color, backdrop.blur.to_bits()])
}

fn build_dialog_tail(
    engine: &crate::core_engine::CoreEngine,
    snapshot: &Snapshot,
    state: &DialogHostState,
    test_ids: &std::collections::HashMap<u32, String>,
    _dark: bool,
) -> DialogTail {
    let mut rows: Vec<DialogTailRow> = Vec::with_capacity(state.hidden_roots.len());
    for &id in &state.hidden_roots {
        let Some((dlg, text)) = snapshot.row::<Dialog>(id) else {
            continue;
        };
        if dlg.commanded == 0 {
            continue;
        }
        let Some(item) = snapshot.item(id) else {
            continue;
        };
        let (title, detents) = if dlg.kind == 1 && dlg.has_detents != 0 {
            (String::new(), text.clone())
        } else {
            (text.clone(), String::new())
        };
        let (message, actions) = if dlg.kind == 0 || dlg.kind == 2 {
            collect_dialog_message_and_actions(snapshot, id, test_ids)
        } else {
            (String::new(), Vec::new())
        };
        rows.push(DialogTailRow {
            node: id,
            generation: item.node.generation,
            kind: dlg.kind.min(u32::from(u8::MAX)) as u8,
            commanded: true,
            reopened: state.reopened.contains(&id),
            closedby: state.closedby(dlg, engine).min(u32::from(u8::MAX)) as u8,
            open: state.is_open(id),
            #[cfg(any(exact_popovers, not(exact_core_product)))]
            popover: state.popovers.contains(&id),
            #[cfg(exact_popover_anchor)]
            place: state
                .popovers
                .contains(&id)
                .then(|| state.place(engine, snapshot, id))
                .flatten(),
            #[cfg(exact_dialog_backdrop)]
            backdrop: backdrop(engine, snapshot, id, _dark),
            grabber: dlg.grabber.min(2) as u8,
            radius_written: matches!(dlg.kind, 1 | 3) && engine.dialog_radius_written(id),
            panel_dark: crate::material::scoped_dark(snapshot, id),
            #[cfg(any(exact_route_sheets, not(exact_core_product)))]
            root: 0,
            #[cfg(any(exact_route_sheets, not(exact_core_product)))]
            asked: [0; 2],
            #[cfg(any(exact_sheet_stops, not(exact_core_product)))]
            offered: 0,
            #[cfg(any(exact_full_size_sheets, not(exact_core_product)))]
            full_size: false,
            title,
            detents,
            message,
            actions,
        });
    }
    // The session keeps stack order. Rows follow the node order of hidden_roots.
    let mut open_stack = state.open_ids();
    open_stack.retain(|id| rows.binary_search_by_key(id, |row| row.node).is_ok());
    state.add_route_rows(engine, snapshot, &mut rows, &mut open_stack);
    DialogTail {
        dialogs: rows,
        open_stack,
    }
}

/// Append the optional `EXDG` dialog table tail when the dialog state changed or on a whole frame
/// carrying dialogs. Emits zero bytes on unchanged incremental edits (`P1`) and on plans with no
/// dialogs (`P9`).
pub(crate) fn encode_dialog_tail(
    engine: &crate::core_engine::CoreEngine,
    buf: &mut Vec<u8>,
    whole: bool,
    snapshot: &Snapshot,
    test_ids: &std::collections::HashMap<u32, String>,
    state: &mut DialogHostState,
    dark: bool,
) {
    let force_emit = std::mem::take(&mut state.pending_tail_sync) || whole;
    if state.hidden_roots.is_empty()
        && state.open.is_empty()
        && !state.has_route_sheets()
        && state.last_tail.is_none()
    {
        state.projection_dirty = false;
        return;
    }
    // The root's direction turns the area of an open popover and changes no dialog row.
    #[cfg(exact_popover_anchor)]
    if let Some(tail) = &state.last_tail {
        let turned = |row: &DialogTailRow| {
            let turned = |area| Some(area) != state.area(engine, row.node);
            (row.place).is_some_and(|[from, _, area]| from != POINT && turned(area))
        };
        state.projection_dirty |= tail.dialogs.iter().any(turned);
    }
    // So does a change of the colour scheme with the colour of a backdrop.
    #[cfg(exact_dialog_backdrop)]
    if let Some(tail) = &state.last_tail {
        let recoloured = |row: &DialogTailRow| {
            row.backdrop.is_some() && row.backdrop != backdrop(engine, snapshot, row.node, dark)
        };
        state.projection_dirty |= tail.dialogs.iter().any(recoloured);
    }
    if !force_emit && !state.projection_dirty && state.last_tail.is_some() {
        return;
    }
    let tail = build_dialog_tail(engine, snapshot, state, test_ids, dark);
    state.projection_dirty = false;
    state.reopened.clear();
    if !force_emit && state.last_tail.as_ref() == Some(&tail) {
        return;
    }
    let is_empty_tail = tail.dialogs.is_empty() && tail.open_stack.is_empty();
    buf.extend_from_slice(&DIALOG_TAIL_MAGIC.to_le_bytes());
    buf.extend_from_slice(&(tail.dialogs.len() as u32).to_le_bytes());
    for row in &tail.dialogs {
        buf.extend_from_slice(&row.node.to_le_bytes());
        buf.extend_from_slice(&row.generation.to_le_bytes());
        buf.push(row.kind);
        // One is a dialog that commands open. Two also asks for a new window.
        buf.push(u8::from(row.commanded) + u8::from(row.reopened));
        buf.push(row.closedby);
        // EXDG presentation is closed (0), modal (1), popover (2) or popover with a place (3).
        let presentation = u8::from(row.open);
        #[cfg(any(exact_popovers, not(exact_core_product)))]
        let presentation = if row.popover { 2 } else { presentation };
        #[cfg(exact_popover_anchor)]
        let presentation = presentation + u8::from(row.place.is_some());
        buf.push(presentation);
        // The low two bits hold the grabber, the next two the panel's colour scheme. Bit 4 is a
        // sheet that reaches the top of the screen. Bit 5 marks authored corners.
        let scheme = row.panel_dark.map_or(0, |dark| 1 + u8::from(dark));
        let panel = row.grabber | (scheme << 2) | (u8::from(row.radius_written) << 5);
        #[cfg(any(exact_full_size_sheets, not(exact_core_product)))]
        let panel = panel | (u8::from(row.full_size) << 4);
        buf.push(panel);
        #[cfg(any(exact_route_sheets, not(exact_core_product)))]
        {
            buf.extend_from_slice(&row.root.to_le_bytes());
            for word in row.asked.iter().filter(|_| row.root != 0) {
                buf.extend_from_slice(&word.to_le_bytes());
            }
            #[cfg(any(exact_sheet_stops, not(exact_core_product)))]
            if row.root != 0 {
                buf.extend_from_slice(&row.offered.to_le_bytes());
            }
        }
        #[cfg(exact_popover_anchor)]
        for word in row.place.iter().flatten() {
            buf.extend_from_slice(&word.to_le_bytes());
        }
        #[cfg(exact_dialog_backdrop)]
        {
            buf.push(u8::from(row.backdrop.is_some()));
            for word in row.backdrop.iter().flatten() {
                buf.extend_from_slice(&word.to_le_bytes());
            }
        }
        push_str(buf, &row.title);
        push_str(buf, &row.detents);
        push_str(buf, &row.message);
        buf.extend_from_slice(&(row.actions.len() as u32).to_le_bytes());
        for act in &row.actions {
            buf.extend_from_slice(&act.node.to_le_bytes());
            buf.extend_from_slice(&act.generation.to_le_bytes());
            buf.push(act.style);
            buf.push(u8::from(act.enabled));
            push_str(buf, &act.title);
            push_str(buf, &act.test_id);
        }
    }
    buf.extend_from_slice(&(tail.open_stack.len() as u32).to_le_bytes());
    for &id in &tail.open_stack {
        buf.extend_from_slice(&id.to_le_bytes());
    }
    state.last_tail = if is_empty_tail { None } else { Some(tail) };
}

fn push_str(buf: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    buf.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    buf.extend_from_slice(bytes);
}

const PRESENTATIONS: u8 = 2 + cfg!(exact_popover_anchor) as u8;

/// Decode an `EXDG` tail block starting at `slice[0..]` (for hostless tests and wire checks).
pub fn decode_dialog_tail(slice: &[u8]) -> Option<DialogTail> {
    let (tail, consumed) = decode_dialog_tail_prefix(slice)?;
    (consumed == slice.len()).then_some(tail)
}

/// Decode a framed `EXDG` dialog tail from the start of `slice`, returning the parsed tail and
/// the exact byte count consumed so callers can parse trailing blocks after `EXDG`.
pub fn decode_dialog_tail_prefix(slice: &[u8]) -> Option<(DialogTail, usize)> {
    let mut reader = crate::wire::tagged(slice, DIALOG_TAIL_MAGIC)?;
    let dialogs = crate::wire::rows(&mut reader, 29, 256, |row| {
        let node = row.u32().ok()?;
        let generation = row.u32().ok()?;
        let kind = row.u8().ok()?;
        let commanded = row.u8().ok().filter(|&value| value <= 2)?;
        let closedby = row.u8().ok()?;
        let presentation = row.u8().ok().filter(|&value| value <= PRESENTATIONS)?;
        let panel = row.u8().ok()?;
        let grabber = panel & 3;
        let scheme = panel >> 2 & 3;
        if grabber == 3 || scheme == 3 || panel >> 6 != 0 {
            return None;
        }
        #[cfg(any(exact_route_sheets, not(exact_core_product)))]
        let root = row.u32().ok()?;
        Some(DialogTailRow {
            node,
            generation,
            kind,
            commanded: commanded != 0,
            reopened: commanded == 2,
            closedby,
            open: presentation != 0,
            #[cfg(any(exact_popovers, not(exact_core_product)))]
            popover: presentation >= 2,
            grabber,
            radius_written: panel & 32 != 0,
            panel_dark: (scheme != 0).then_some(scheme == 2),
            #[cfg(any(exact_route_sheets, not(exact_core_product)))]
            root,
            #[cfg(any(exact_route_sheets, not(exact_core_product)))]
            asked: match root {
                0 => [0; 2],
                _ => [row.u32().ok()?, row.u32().ok()?],
            },
            #[cfg(any(exact_sheet_stops, not(exact_core_product)))]
            offered: match root {
                0 => 0,
                _ => row.u32().ok()?,
            },
            #[cfg(any(exact_full_size_sheets, not(exact_core_product)))]
            full_size: panel & 16 != 0,
            #[cfg(exact_popover_anchor)]
            place: match presentation {
                3 => Some([row.u32().ok()?, row.u32().ok()?, row.u32().ok()?]),
                _ => None,
            },
            #[cfg(exact_dialog_backdrop)]
            backdrop: match row.u8().ok()? {
                0 => None,
                _ => Some([row.u32().ok()?, row.u32().ok()?]),
            },
            title: crate::wire::string(row)?,
            detents: crate::wire::string(row)?,
            message: crate::wire::string(row)?,
            actions: crate::wire::rows(row, 18, 64, |action| {
                Some(DialogTailAction {
                    node: action.u32().ok()?,
                    generation: action.u32().ok()?,
                    style: action.u8().ok()?,
                    enabled: action.u8().ok()? != 0,
                    title: crate::wire::string(action)?,
                    test_id: crate::wire::string(action)?,
                })
            })?,
        })
    })?;
    let open_stack = crate::wire::rows(&mut reader, 4, 64, |row| row.u32().ok())?;
    Some((
        DialogTail {
            dialogs,
            open_stack,
        },
        reader.position(),
    ))
}

type Transition = (u32, u32, NativeEvent, &'static str);

impl crate::Session {
    // Capture the kind before the stack forgets whether a panel was modal.
    fn transitions(&self, closed: &[(u32, u32)], opened: Option<u32>) -> Vec<Transition> {
        let mut events = Vec::new();
        for &(id, generation) in closed {
            if !self.dialogs.is_popover(id) {
                events.push((id, generation, NativeEvent::Close, ""));
            }
            if self.hears_toggle(id) {
                events.push((id, generation, NativeEvent::Toggle, "open,closed"));
            }
        }
        if let Some(&(id, generation)) = self.dialogs.open.last() {
            if opened == Some(id) && self.hears_toggle(id) {
                events.push((id, generation, NativeEvent::Toggle, "closed,open"));
            }
        }
        events
    }

    fn hears_toggle(&self, _id: u32) -> bool {
        #[cfg(any(exact_popovers, all(exact_android_canvas, not(exact_core_product))))]
        return self
            .snapshot
            .row::<Dialog>(_id)
            .is_some_and(|(row, _)| row.kind != 1)
            && self.engine.hears_popover_toggle(_id);
        #[cfg(not(any(exact_popovers, all(exact_android_canvas, not(exact_core_product)))))]
        false
    }

    #[cfg(all(exact_android_canvas, any(exact_canvas_pans, not(exact_core_product))))]
    pub(crate) fn invoker_changes_stack(&mut self, now_ms: u64) -> bool {
        let projected = matches!(
            self.flight,
            crate::FlightState::InFlight {
                theme_only: false,
                ..
            }
        );
        let mut shows = Vec::new();
        let mut index = 0;
        while let Some(p) = self.dialogs.deferred_invokers.get(index).copied() {
            let d = &self.dialogs;
            let id = p.target;
            match (p.command, d.is_open(id)) {
                (2 | 5 | 6, true) if d.closes(&self.snapshot, p.command, id) => return true,
                (3, true) if d.closes(&self.snapshot, 3, id) => {
                    if projected && !self.engine.begin_pan_request(true) {
                        return true;
                    }
                    self.engine.set_pan_shows(&shows);
                    let closed = self.request_close(id, None, false, projected, now_ms);
                    // A waiting or accepted request can consume the sample without
                    // dispatching a pan. Its show candidates belong to this request.
                    self.engine.set_pan_shows(&[]);
                    if !projected && self.engine.take_waiting_request() {
                        return true;
                    }
                    // Earlier commands were inert before this request. Replaying a redundant
                    // show after an allowed close would reopen the sheet.
                    self.dialogs.deferred_invokers.drain(..=index);
                    index = 0;
                    shows.clear();
                    if closed {
                        return true;
                    }
                    continue;
                }
                (1 | 4 | 6, _) if !d.closed_in_pending_turn.contains(&id) => {
                    let mounted = self.snapshot.item(id).map(|i| (id, i.node.generation));
                    if mounted.is_some_and(|m| !d.open.contains(&m)) {
                        if !projected {
                            shows.push((id, p.command == 1));
                        } else if self.engine.dialog_can_open(id, true, p.command == 1) {
                            return true;
                        }
                    }
                }
                _ => {}
            }
            index += 1;
        }
        self.engine.set_pan_shows(&shows);
        false
    }

    /// The backdrop has already consumed the system bars and keyboard.
    pub fn resize_sheet(&mut self, node: u32, generation: u32, width: f32, height: f32) -> bool {
        if let Some(resized) = self.resize_route_sheet(node, generation, (width, height)) {
            return resized;
        }
        let owner = ContentOwnerId { node, generation };
        let sample = OwnerSample {
            width,
            height,
            ..Default::default()
        };
        self.dialogs.open.contains(&(node, generation))
            && self.engine.update_owner(owner, Some(sample)) == Verdict::Accepted
    }

    /// Take where the windows of the open sheets and popovers stand, from the back: a node, its
    /// generation and its corner in the page for each.
    #[cfg(any(exact_point_reads, not(exact_core_product)))]
    pub fn show_layers(&mut self, rows: &[u8]) {
        let layers = rows.chunks_exact(16).map(|row| {
            let word = |i: usize| u32::from_le_bytes([row[i], row[i + 1], row[i + 2], row[i + 3]]);
            exact_core_engine::ShownLayer {
                node: word(0),
                generation: word(4),
                at: [word(8), word(12)].map(f32::from_bits),
            }
        });
        crate::core_engine::core(&mut self.engine).show_layers(layers.collect());
    }

    pub(crate) fn sync_presented_dialogs_to_engine(&mut self, closed: &[(u32, u32)]) {
        #[cfg(all(exact_android_canvas, any(exact_canvas_pans, not(exact_core_product))))]
        self.engine.interrupt_dialog_pan();
        for &(node, generation) in closed {
            #[cfg(any(exact_popovers, not(exact_core_product)))]
            if !self.dialogs.is_open(node) {
                self.dialogs.popovers.remove(&node);
            }
            // A command batch can close and reopen the same mounted sheet.
            let sheet = self
                .snapshot
                .row::<Dialog>(node)
                .is_none_or(|(d, _)| d.kind == 1);
            if sheet && !self.dialogs.open.contains(&(node, generation)) {
                self.engine
                    .update_owner(ContentOwnerId { node, generation }, None);
            }
        }
        #[cfg(any(exact_popovers, all(exact_android_canvas, not(exact_core_product))))]
        {
            let panels = self
                .dialogs
                .open
                .iter()
                .copied()
                .filter(|&(id, _)| {
                    !self.dialogs.popovers.contains(&id)
                        && self
                            .snapshot
                            .row::<Dialog>(id)
                            .is_some_and(|(row, _)| row.kind == 3)
                })
                .collect();
            if self.snapshot.set_modal_panels(panels) {
                self.engine.inherit_modal_panels(&self.snapshot);
                if self.snapshot.has_authored_inert() {
                    self.dialogs
                        .changed_panels
                        .extend(self.dialogs.open.iter().chain(closed).map(|&(id, _)| id));
                }
            }
        }
        if self.dialogs.dialog_commands_enabled {
            let ids = self.dialogs.open_ids();
            exact_engine_api::DialogCommands::set_presented_dialogs(
                crate::core_engine::core(&mut self.engine),
                &ids,
            );
            #[cfg(exact_popover_anchor)]
            self.report_popover_openers();
        }
    }

    #[cfg(exact_popover_anchor)]
    fn report_popover_openers(&mut self) {
        self.engine
            .report_popover_openers(|id| self.dialogs.openers.get(&id).copied());
    }

    pub(crate) fn apply_dialog_commands(&mut self, commands: &[DialogCommand]) -> bool {
        let mut changed = false;
        let mut closed_targets: Vec<(u32, u32)> = Vec::new();
        let mut heard = Vec::new();
        for cmd in commands {
            let command = exact_scene::dialog_command(cmd.action);
            if self.dialogs.is_open(cmd.target)
                && matches!(command, 2 | 5 | 6)
                && !self.dialogs.closes(&self.snapshot, command, cmd.target)
            {
                continue;
            }
            let source = cmd.popover.and_then(|popover| popover.source);
            let opener = source.map_or(0, |(node, _)| node);
            let open = self.dialogs.is_open(cmd.target);
            let showing = match cmd.action {
                DialogAction::ShowModal | DialogAction::Show => true,
                DialogAction::Toggle => !open,
                DialogAction::Close | DialogAction::Hide => false,
            };
            if !showing {
                self.dialogs.closed_in_pending_turn.insert(cmd.target);
                if let Some(closed) = self.dialogs.close_dialog(cmd.target) {
                    changed = true;
                    heard.extend(self.transitions(&closed, None));
                    closed_targets.extend(closed);
                }
                continue;
            }
            let popover = cmd.action != DialogAction::ShowModal;
            let opened = self
                .dialogs
                .open_dialog(&self.snapshot, cmd.target, popover);
            #[cfg(exact_popover_anchor)]
            if popover && self.dialogs.is_popover(cmd.target) && (opened || open) {
                if let Some(source) = source {
                    self.dialogs.openers.insert(cmd.target, (source, true));
                } else {
                    self.dialogs.openers.remove(&cmd.target);
                }
                #[cfg(exact_context_events)]
                self.dialogs.points.remove(&cmd.target);
                self.dialogs.projection_dirty = true;
                self.dialogs.pending_tail_sync = true;
                if !opened {
                    self.report_popover_openers();
                }
            }
            if opened {
                self.dialogs.closed_in_pending_turn.remove(&cmd.target);
                changed = true;
                let hidden = self.hide_popovers_for(cmd.target, opener);
                heard.extend(self.transitions(&hidden, Some(cmd.target)));
                closed_targets.extend(hidden);
            }
        }
        if changed {
            let again = closed_targets
                .iter()
                .filter(|c| self.dialogs.open.contains(c));
            let again: Vec<_> = again.map(|&(id, _)| id).collect();
            self.dialogs.reopened.extend(again);
            self.sync_presented_dialogs_to_engine(&closed_targets);
            self.dialogs.pending_tail_sync = true;
            self.deliver_transitions(heard, self.dialogs.last_now_ms);
        }
        changed
    }

    pub(crate) fn flush_deferred_invokers(&mut self, now_ms: u64) {
        let deferred = std::mem::take(&mut self.dialogs.deferred_invokers);
        let closed_by_handler = std::mem::take(&mut self.dialogs.closed_in_pending_turn);
        for item in deferred {
            #[cfg(all(exact_context_events, exact_popover_anchor))]
            if item.point.is_some() && !crate::context::names(&self.snapshot, item) {
                continue;
            }
            if item.opens(&self.dialogs) {
                let opened = !closed_by_handler.contains(&item.target)
                    && self
                        .dialogs
                        .open_dialog(&self.snapshot, item.target, item.command != 1);
                // A menu that is open already moves to the point.
                #[cfg(all(exact_context_events, exact_popover_anchor))]
                if let Some(point) = item.point.filter(|_| self.dialogs.is_open(item.target)) {
                    self.dialogs.points.insert(item.target, point);
                    self.dialogs
                        .openers
                        .insert(item.target, (item.opener, false));
                    if !opened {
                        self.report_popover_openers();
                    }
                    self.dialogs.projection_dirty = true;
                    self.dialogs.pending_tail_sync = true;
                }
                if opened {
                    #[cfg(exact_popover_anchor)]
                    self.dialogs
                        .openers
                        .insert(item.target, (item.opener, false));
                    let hidden = self.hide_popovers_for(item.target, item.opener.0);
                    self.after_transition(&hidden, Some(item.target), now_ms);
                }
            } else if self
                .dialogs
                .closes(&self.snapshot, item.command, item.target)
            {
                if item.command == 3 {
                    self.request_close_dialog(item.target, None, false, now_ms);
                } else {
                    self.close_dialog_and_notify(item.target, now_ms);
                }
            }
        }
    }

    fn deliver_transitions(&mut self, events: Vec<Transition>, now_ms: u64) {
        let revision = self.snapshot.header.revision;
        for (id, generation, kind, value) in events {
            if self
                .snapshot
                .item(id)
                .is_some_and(|i| i.node.generation == generation)
                && !self.snapshot.inert(id)
            {
                self.post_native_dialog_event(
                    exact_scene::Target::new(revision, id, generation),
                    kind,
                    0,
                    value,
                    false,
                    now_ms,
                );
            }
        }
    }

    pub(crate) fn post_native_dialog_event(
        &mut self,
        target: exact_scene::Target,
        kind: exact_scene::NativeEvent,
        request: u64,
        value: &str,
        fence_pending_dialog: bool,
        now_ms: u64,
    ) -> bool {
        let ev = exact_engine_api::Event::Native {
            target,
            kind,
            request,
            value: value.to_owned(),
        };
        let identity = self.shown_identity;
        if exact_engine_api::ShownInputs::post_shown(
            crate::core_engine::core(&mut self.engine),
            identity,
            target.revision,
            target.generation,
            exact_engine_api::ShownInput::from(ev),
        ) != exact_engine_api::Verdict::Queued
        {
            return false;
        }
        if fence_pending_dialog {
            self.engine.fence_last_queued_for_dialog();
        }
        self.drain_engine();
        let verdict = self.engine.last_dispatch_verdict();
        #[cfg(exact_local_calls)]
        if kind == NativeEvent::Activate {
            self.activate_input(verdict);
        }
        self.pump_loader(now_ms);
        verdict == Verdict::Accepted
    }

    fn post_dialog_press(&mut self, shown: exact_scene::Target, mouse: &str, now_ms: u64) -> bool {
        self.post_native_dialog_event(shown, NativeEvent::Activate, 0, mouse, false, now_ms)
    }

    pub(crate) fn try_press_dialog(
        &mut self,
        shown: exact_scene::Target,
        mouse: &str,
        now_ms: u64,
    ) -> Option<bool> {
        match classify_press(&self.snapshot, shown.node) {
            DialogPressAction::Ordinary => None,
            DialogPressAction::AlertAction { .. } => {
                Some(self.activate_alert(shown, mouse, now_ms))
            }
            DialogPressAction::Invoker { target, command } => {
                if !self.post_dialog_press(shown, mouse, now_ms) {
                    return Some(false);
                }
                // Defer declarative transitions until `take_delta` / `acknowledge_delta` advances
                // `self.snapshot` to the post-turn state (or runs on the tail-only branch if the
                // press produced no scene revision) so press handlers that unmount, make inert,
                // or imperatively close the target dialog take precedence over a stale snapshot.
                self.dialogs
                    .deferred_invokers
                    .push(PendingInvokerTransition {
                        target,
                        command,
                        opener: (shown.node, shown.generation),
                        #[cfg(all(exact_context_events, exact_popover_anchor))]
                        point: None,
                    });
                Some(true)
            }
        }
    }

    /// Close an open dialog (and any dialogs stacked above it) and deliver `NativeEvent::Close`.
    pub fn close_dialog_and_notify(&mut self, dialog_node: u32, now_ms: u64) -> bool {
        let Some(closed) = self.dialogs.close_dialog(dialog_node) else {
            return false;
        };
        self.after_transition(&closed, None, now_ms);
        true
    }

    fn after_transition(&mut self, closed: &[(u32, u32)], opened: Option<u32>, now_ms: u64) {
        let heard = self.transitions(closed, opened);
        self.sync_presented_dialogs_to_engine(closed);
        self.dialogs.pending_tail_sync = true;
        self.deliver_transitions(heard, now_ms);
    }

    /// Take away what [`DialogHostState::hidden_by`] says, once `target` is open.
    #[cfg(any(exact_popovers, all(exact_android_canvas, not(exact_core_product))))]
    fn hide_popovers_for(&mut self, target: u32, opener: u32) -> Vec<(u32, u32)> {
        let dialogs = &mut self.dialogs;
        let opener = dialogs.popovers.contains(&target).then_some(opener);
        let hidden = dialogs.hidden_by(&self.engine, &self.snapshot, target, opener);
        dialogs.open.retain(|open| !hidden.contains(open));
        hidden
    }

    #[cfg(not(any(exact_popovers, all(exact_android_canvas, not(exact_core_product)))))]
    fn hide_popovers_for(&mut self, _target: u32, _opener: u32) -> Vec<(u32, u32)> {
        Vec::new()
    }

    /// Request closing an open dialog via backdrop tap / system Back (`closedby` + `cancel` event),
    /// matching `DialogHost.requestClose` in `apple/swift/Dialogs.swift`.
    pub fn request_close_dialog(
        &mut self,
        dialog_node: u32,
        expected_gen: Option<u32>,
        fence_pending_dialog: bool,
        now_ms: u64,
    ) -> bool {
        self.request_close(
            dialog_node,
            expected_gen,
            fence_pending_dialog,
            true,
            now_ms,
        )
    }

    fn request_close(
        &mut self,
        id: u32,
        expected_gen: Option<u32>,
        fence_pending_dialog: bool,
        projected: bool,
        now_ms: u64,
    ) -> bool {
        let Some(&(_, gen)) = self.dialogs.open.iter().find(|&&(node, _)| node == id) else {
            return false;
        };
        if expected_gen.is_some_and(|want| want != gen) {
            return false;
        }
        let Some((row, _)) = self.snapshot.row::<Dialog>(id) else {
            return false;
        };
        if projected && self.dialogs.closedby(row, &self.engine) == 0 {
            self.dialogs.pending_tail_sync = true;
            return false;
        }
        self.dialogs.next_request += 1;
        let req_id = self.dialogs.next_request;
        #[cfg(all(exact_android_canvas, any(exact_canvas_pans, not(exact_core_product))))]
        if !projected {
            let popover = self.dialogs.is_popover(id);
            self.engine.check_live_request(req_id, popover);
        }
        let rev = self.snapshot.header.revision;
        let _ = self.post_native_dialog_event(
            exact_scene::Target::new(rev, id, gen),
            NativeEvent::RequestClose,
            req_id,
            "",
            fence_pending_dialog,
            now_ms,
        );
        let decision = self.engine.native_decision();
        if decision.request == req_id
            && decision.node == id
            && decision.generation == gen
            && decision.allowed != 0
        {
            self.close_dialog_and_notify(id, now_ms)
        } else {
            self.dialogs.pending_tail_sync = true;
            false
        }
    }

    /// Activate a native alert button (`DialogPart::part == 4`) from Android's `AlertDialog`.
    /// Validates both scene target identity and that the owning alert is currently topmost open
    /// so duplicate/stale taps queued after a tail-only close cannot re-fire handlers (`P12`/`P13`).
    pub fn activate_dialog_action(
        &mut self,
        revision: u64,
        action_node: u32,
        generation: u32,
        now_ms: u64,
    ) -> bool {
        let shown = exact_scene::Target::new(revision, action_node, generation);
        self.activate_alert(shown, "", now_ms)
    }

    fn activate_alert(&mut self, shown: exact_scene::Target, mouse: &str, now_ms: u64) -> bool {
        self.dialogs.last_now_ms = self.dialogs.last_now_ms.max(now_ms);
        let Some((part, _)) = self.snapshot.row::<DialogPart>(shown.node) else {
            return false;
        };
        if part.part != 4 {
            return false;
        }
        let owner = part.owner;
        if self.dialogs.open.last().map(|&(id, _)| id) != Some(owner) {
            return false;
        }
        // The action would read other text than the person sees. Cancel does not read it.
        let refused = self.dialogs.refused_text.take();
        let unread = part.style != 1 && refused.is_some_and(|(dialog, _)| dialog == owner);
        if unread || !self.snapshot.accepts_target(&shown) {
            self.dialogs.pending_tail_sync = true;
            return false;
        }
        let ok = self.post_dialog_press(shown, mouse, now_ms);
        if ok {
            self.close_dialog_and_notify(owner, now_ms);
        } else {
            self.dialogs.pending_tail_sync = true;
        }
        ok
    }

    /// A press on a popover invoker runs its own command on release. Closing on
    /// the outside touch as well would turn a toggle into a second opening.
    #[cfg(any(exact_popovers, not(exact_core_product)))]
    pub fn dismiss_from_window(
        &mut self,
        dialog_node: u32,
        generation: u32,
        outside_target: u32,
        now_ms: u64,
    ) -> bool {
        let invocation = self.snapshot.row::<Invocation>(outside_target);
        !invocation.is_some_and(|(inv, _)| inv.target == dialog_node)
            && self.dismiss_dialog(dialog_node, generation, true, now_ms)
    }

    /// Dismiss an open dialog from Android's native `Dialog` / `AlertDialog` callback, fenced
    /// by the presented dialog's `generation` (`P13`). Back in a route's sheet passes
    /// `light_dismiss: false`.
    pub fn dismiss_dialog(
        &mut self,
        dialog_node: u32,
        generation: u32,
        light_dismiss: bool,
        now_ms: u64,
    ) -> bool {
        self.dialogs.last_now_ms = self.dialogs.last_now_ms.max(now_ms);
        if let Some(left) = self.leave_route_sheet(dialog_node, generation, light_dismiss, now_ms) {
            return left;
        }
        if light_dismiss {
            // Light-dismiss (system Back / backdrop tap) only targets the topmost open dialog when
            // no newer dialog is pending presentation, so a stale gesture on a lower sheet never
            // cascades underneath a newer or pending stacked dialog.
            let not_top = self
                .dialogs
                .open
                .last()
                .is_none_or(|&(id, _)| id != dialog_node);
            if not_top || self.dialogs.has_pending_open() || self.engine.has_pending_dialog_show() {
                return false;
            }
            self.request_close_dialog(dialog_node, Some(generation), true, now_ms)
        } else {
            self.dialogs.open.contains(&(dialog_node, generation))
                && self.close_dialog_and_notify(dialog_node, now_ms)
        }
    }
}
