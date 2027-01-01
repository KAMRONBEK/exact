//! Native dialog and popover commands on [`CoreEngine`].
//! Compiled only under `#[cfg(all(exact_native, not(exact_core_no_std)))]`.
use super::*;

/// Hosts with modal panel reporting distinguish the two ways a panel can open.
/// Native alerts keep their own dismissal policy even with a popover attribute.
fn is_panel(scene: &exact_scene::Snapshot, node: Node) -> bool {
    cfg!(any(
        exact_popovers,
        all(exact_android_canvas, exact_dialogs, not(exact_core_product))
    )) && matches!(scene.row::<exact_scene::Dialog>(node), Some((d, _)) if d.kind == 3)
}

#[cfg(exact_invokers)]
pub(super) struct Opener {
    source: (u32, u32),
    // An idle button may acquire a target on press. Back already has one.
    modal: Option<(u32, u32)>,
    after: usize,
}

/// Where a dialog with `bind` is between two items. The host reports a close after the
/// opening it ends, so the event can arrive when the state already holds the next item.
#[derive(Clone, Copy, PartialEq)]
enum Turnover {
    /// The engine closed the dialog. Its `close` event still belongs to the item.
    Closing,
    /// The engine opened the dialog again. The host still presents the last opening.
    Leaving,
    /// The host has not presented the dialog since the engine opened it.
    Opening,
}

struct Presentation {
    node: Node,
    #[cfg(all(exact_android_canvas, exact_popover_anchor))]
    opener: Option<((Node, u32), bool)>,
}

#[derive(Default)]
pub(super) struct Presented(Vec<Presentation>);

impl Presented {
    pub(super) fn iter(&self) -> impl DoubleEndedIterator<Item = &Node> {
        self.0.iter().map(|p| &p.node)
    }

    pub(super) fn contains(&self, node: &Node) -> bool {
        self.iter().any(|id| id == node)
    }
}

#[derive(Default)]
pub(super) struct DialogState {
    pub(super) selected: bool,
    /// Whether the plan has a dialog with `bind`.
    binds: bool,
    pending: Vec<DialogCommand>,
    #[cfg(exact_invokers)]
    pub(super) openers: Vec<Opener>,
    pub(super) in_flight: Option<(Acknowledgement, Vec<DialogCommand>)>,
    pub(super) presented: Presented,
    turnovers: Vec<(Node, Turnover)>,
    #[cfg(test)]
    pub(super) bind_checks: core::cell::Cell<usize>,
    #[cfg(all(exact_canvas_pans, exact_dialogs))]
    pub(super) pan_interrupted: bool,
    #[cfg(all(exact_canvas_pans, exact_dialogs))]
    pub(super) invoker_shows: Vec<(Node, bool)>,
    #[cfg(all(exact_canvas_pans, exact_dialogs))]
    pub(super) live_request: Option<(u64, bool)>,
}

impl DialogState {
    #[cfg(exact_invokers)]
    pub(super) fn queue_back(&mut self, source: (u32, u32), target: (u32, u32)) {
        self.openers.push(Opener {
            source,
            modal: Some(target),
            after: self.pending.len(),
        });
    }

    pub(super) fn clear_open(&mut self) {
        self.pending.clear();
        #[cfg(exact_invokers)]
        self.openers.clear();
        self.in_flight = None;
        self.presented.0.clear();
        self.turnovers.clear();
        #[cfg(all(exact_canvas_pans, exact_dialogs))]
        {
            self.pan_interrupted = false;
            self.invoker_shows.clear();
            self.live_request = None;
        }
    }
}

fn turn_over(turnovers: &mut Vec<(Node, Turnover)>, node: Node, next: Turnover) {
    match turnovers.iter_mut().find(|(id, _)| *id == node) {
        Some((_, now)) => *now = next,
        None => turnovers.push((node, next)),
    }
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// Select native dialog presentation when the plan uses it,
    /// and enable `navigationBack` guard dispatch whenever the plan declares back guards.
    pub fn select_dialog_commands(&mut self) -> Result<bool, String> {
        let required = self.view.sites.modal_back
            || exact_core_plan::direct_dialog_commands_required(&self.plan);
        self.view.dialogs.selected = required;
        self.view.dialogs.binds = required && exact_core_plan::binds_dialog(&self.plan);
        // An attached window has already selected its guards in attach_app.
        if self.window.app.is_none() {
            self.select_declared_back_guards();
        }
        if let Some(session) = self.session.as_mut().filter(|_| required) {
            session.select_dialog_commands(self.admitted.links());
        }
        Ok(required)
    }

    pub(super) fn select_declared_back_guards(&mut self) {
        self.view.sites.back_guards =
            self.view.sites.back_guards || exact_core_plan::back_guards_required(&self.plan);
    }

    pub(super) fn sync_dialog_open(&mut self) {
        self.view.dialogs.clear_open();
        if let Some(session) = self.session.as_mut().filter(|_| self.view.dialogs.selected) {
            session.select_dialog_commands(self.admitted.links());
        }
    }

    // An interest target can already be mounted when the press mounts its command target.
    #[cfg(exact_invokers)]
    pub(super) fn idle_invoker(&self, id: exact_core::SlotId) -> Option<Opener> {
        if !self.view.sites.invokers {
            return None;
        }
        let node = self.view.numbers.held(id)?;
        self.view.last.as_ref()?.dialogs.invoker(node)?;
        let scene = self.view.scene.snapshot();
        if scene
            .row::<exact_scene::Invocation>(node)
            .is_some_and(|(inv, _)| !cfg!(exact_interest) || inv.command != 0)
        {
            return None;
        }
        Some(Opener {
            source: (node, scene.item(node)?.node.generation),
            modal: None,
            after: 0,
        })
    }

    pub(super) fn collect_dialog_commands(&mut self) {
        let Some(session) = self.session.as_mut().filter(|_| self.view.dialogs.selected) else {
            return;
        };
        let commands = session.drain_command_overloads(|name, argc| {
            matches!(
                name,
                "showModal" | "showPopover" | "togglePopover" | "hidePopover"
            ) || (name == "close" && argc != 0)
        });
        if commands.is_empty() {
            return;
        }
        // Pin both mounts before a later input can reuse an authored name.
        let session = self.session.as_ref().expect("mounted dialog target");
        let (reader, style) = (session.reader(), session.style_reader());
        let by_id = self.command_targets();
        let resolve = |arg: &exact_plan::Value| {
            let target = by_id.get(arg.as_str()?)?;
            let slot = target.slot;
            let row = || reader.get(slot).map(|row| row.mount_generation);
            Some((target.node, style.list_generation(slot).or_else(row)?))
        };
        use DialogAction::{Close, Hide, Show, ShowModal, Toggle};
        let parsed = commands.into_iter().filter_map(|(name, args)| {
            #[cfg(any(not(exact_core_product), exact_popover_rect))]
            let (args, source_rect) = match args.as_slice() {
                [start, end, _, _] if name == "showPopover" => (
                    &args[2..],
                    Some(PopoverTarget::selection(
                        start.as_number()?,
                        end.as_number()?,
                    )),
                ),
                [exact_plan::Value::Record(rect), _, _]
                    if matches!(name.as_str(), "showPopover" | "togglePopover") =>
                {
                    let mut bits = [0; 4];
                    for (i, side) in bits.iter_mut().enumerate() {
                        *side = rect.get(i)?.as_number()?.to_bits();
                    }
                    // Reserve the range tag even for a computed, invalid DOMRect.
                    if bits[2] == f64::NEG_INFINITY.to_bits() {
                        bits = [0; 4];
                    }
                    (&args[1..], Some(bits))
                }
                args => (args, None),
            };
            let (target, generation) = resolve(args.first()?)?;
            let action = match name.as_str() {
                "showModal" => ShowModal,
                "showPopover" => Show,
                "togglePopover" => Toggle,
                "hidePopover" => Hide,
                _ => Close,
            };
            let source = match (action, args.get(1)) {
                (Show | Toggle, Some(arg)) if arg.as_str().is_some() => Some(resolve(arg)?),
                _ => None,
            };
            let popover = matches!(action, Show | Hide | Toggle).then_some(PopoverTarget {
                generation,
                source,
                #[cfg(any(not(exact_core_product), exact_popover_rect))]
                source_rect,
            });
            Some(DialogCommand {
                target,
                action,
                popover,
            })
        });
        self.view.dialogs.pending.extend(parsed);
    }

    pub(super) fn resolve_dialog_commands(&mut self) {
        use DialogAction::{Close, Hide, Show};
        self.collect_dialog_commands();
        #[cfg(exact_invokers)]
        if !self.view.dialogs.openers.is_empty() {
            use DialogAction::{ShowModal, Toggle};
            let scene = self.view.scene.snapshot();
            let dialogs = &mut self.view.dialogs;
            let mut inserted = 0;
            for opener in dialogs.openers.drain(..) {
                let Opener {
                    source,
                    modal,
                    after,
                } = opener;
                let Some((inv, _)) = scene.row::<exact_scene::Invocation>(source.0) else {
                    continue;
                };
                let is = |action| inv.command == exact_scene::dialog_command(action);
                if !(is(ShowModal) || is(Show) || is(Toggle))
                    || scene.item(source.0).map(|s| s.node.generation) != Some(source.1)
                {
                    continue;
                }
                let Some(target) = scene.item(inv.target) else {
                    continue;
                };
                if modal.is_some_and(|mount| {
                    !is(ShowModal)
                        || mount != (inv.target, target.node.generation)
                        || !scene.accepts_back_target(&Target::new(
                            scene.header.revision,
                            source.0,
                            source.1,
                        ))
                        || scene.inert(inv.target)
                }) {
                    continue;
                }
                // A Back command belongs between the actions that preceded and followed it.
                // An idle press still yields to any explicit command for the same target.
                let at = if modal.is_some() {
                    (after + inserted).min(dialogs.pending.len())
                } else {
                    dialogs.pending.len()
                };
                if dialogs.pending[..at]
                    .iter()
                    .rev()
                    .find(|c| c.target == inv.target)
                    .is_some_and(|c| modal.is_none() || !matches!(c.action, Close | Hide))
                {
                    continue;
                }
                inserted += usize::from(modal.is_some());
                dialogs.pending.insert(
                    at,
                    DialogCommand {
                        target: inv.target,
                        action: if is(ShowModal) { ShowModal } else { Show },
                        popover: (!is(ShowModal)).then_some(PopoverTarget {
                            generation: target.node.generation,
                            source: Some(source),
                            #[cfg(any(not(exact_core_product), exact_popover_rect))]
                            source_rect: None,
                        }),
                    },
                );
            }
        }
        if !self.has_pending_dialog_commands() {
            return;
        }
        let session = self.session.as_ref().expect("mounted dialog target");
        let live = |(node, g)| session.shown_target(&self.view.numbers, node, g).is_some();
        let scene = self.view.scene.snapshot();
        // Its host knows whether the search of a header is open (LLP 1263.002 D1).
        let is_search = |id| {
            scene
                .item(id)
                .is_some_and(|item| item.node.kind == Kind::Field as u32)
                && scene.row::<exact_scene::ChromeItem>(id).is_some()
        };
        let is_sheet = |id| {
            cfg!(exact_host_appkit)
                && matches!(scene.row::<exact_scene::Dialog>(id), Some((r, _)) if matches!(r.kind, 1 | 3))
        };
        let mut bound = Vec::new();
        // An opening that a later one replaces in the same batch is never sent. Its `close`
        // event could not be told from that of the last opening.
        let mut shows = Vec::new();
        if self.view.dialogs.binds {
            let dialogs = &self.view.dialogs;
            let targets = dialogs.pending.iter().map(|c| c.target);
            let targets = targets.chain(dialogs.turnovers.iter().map(|&(node, _)| node));
            bound.extend(targets.filter(|&node| self.is_bound(node)));
            let modal = |c: &&DialogCommand| c.action == DialogAction::ShowModal;
            let openings = dialogs.pending.iter().filter(modal).map(|c| c.target);
            shows.extend(openings.filter(|node| bound.contains(node)));
        }
        let dialogs = &mut self.view.dialogs;
        let turnovers = &mut dialogs.turnovers;
        turnovers.retain(|(node, _)| bound.contains(node));
        // Only the host can tell whether a named anchor is visible and attached.
        // Keep a distinct fallback until a window show or a confirmed presentation.
        let mut open: Vec<_> = dialogs
            .presented
            .0
            .iter()
            .map(|panel| {
                #[cfg(all(exact_android_canvas, exact_popover_anchor))]
                let opener = panel.opener;
                #[cfg(not(all(exact_android_canvas, exact_popover_anchor)))]
                let opener = None;
                (panel.node, opener, None)
            })
            .collect();
        // A close also withdraws an opening that the host still holds back.
        let waiting = turnovers.iter().filter(|(_, t)| *t == Turnover::Opening);
        open.extend(waiting.map(|&(id, _)| (id, None, Some(true))));
        dialogs.pending.retain(|command| {
            let id = command.target;
            let dead = |p: PopoverTarget| !live((id, p.generation)) || !p.source.is_none_or(live);
            if command.popover.is_some_and(dead) {
                return false;
            }
            if command.action == DialogAction::ShowModal {
                if let Some(at) = shows.iter().position(|&node| node == id) {
                    shows.swap_remove(at);
                    if shows.contains(&id) {
                        return false;
                    }
                }
            }
            let source = command.popover.and_then(|p| p.source).map(|id| (id, true));
            let pos = open.iter().position(|&(node, ..)| node == id);
            // A preceding command can reopen the same node in the other mode.
            if let Some(i) = pos.filter(|_| is_panel(scene, id)) {
                let modal = open[i].2.unwrap_or_else(|| scene.modal_dialog(id));
                if modal && command.popover.is_some() || !modal && command.action == Close {
                    return false;
                }
            }
            let closing = turnovers.contains(&(id, Turnover::Closing));
            match (command.action, pos) {
                (DialogAction::ShowModal, _)
                    if (pos.is_none() || closing) && bound.contains(&id) =>
                {
                    let leaving = dialogs.presented.contains(&id);
                    let next = [Turnover::Opening, Turnover::Leaving][usize::from(leaving)];
                    turn_over(turnovers, id, next);
                }
                (Close, Some(_)) if bound.contains(&id) => {
                    turn_over(turnovers, id, Turnover::Closing);
                }
                _ => {}
            }
            match (command.action, pos) {
                (Close, None) if closing || is_search(id) => {}
                (Close | Hide, None) => return false,
                (DialogAction::Toggle, Some(i)) => _ = open.remove(i),
                #[cfg(any(not(exact_core_product), exact_popover_rect))]
                (Show, Some(i)) if command.popover.is_some_and(|p| p.source_rect.is_some()) => {
                    open[i].1 = source
                }
                (Show, Some(i))
                    if open[i].1 == source
                        || (open[i].1.is_none()
                            && !cfg!(all(exact_android_canvas, exact_popover_anchor))) =>
                {
                    return false
                }
                (Show, Some(i)) => open[i].1 = source,
                (_, None) => {
                    open.push((id, source, Some(command.action == DialogAction::ShowModal)))
                }
                // AppKit dismisses every presentation above a closing sheet.
                (Close, Some(i)) if is_sheet(id) => open.truncate(i),
                (Close | Hide, Some(i)) => _ = open.remove(i),
                _ => {}
            }
            true
        });
    }

    /// Keep input eligibility in step with the presenter's choice of sheet or popover.
    pub fn report_modal_panels(&mut self, _panels: &[(Node, u32)]) {
        #[cfg(exact_popovers)]
        if self.view.scene.report_modal_panels(_panels) {
            self.view.forget_frames();
            self.view.covered.clear();
        }
    }

    /// Resolve and take any queued native dialog commands for a companion publisher.
    pub fn take_companion_dialog_commands(&mut self) -> Vec<DialogCommand> {
        self.resolve_dialog_commands();
        core::mem::take(&mut self.view.dialogs.pending)
    }

    pub(super) fn pending_dialog_command_count(&self) -> usize {
        self.view.dialogs.pending.len()
    }

    pub(super) fn has_pending_dialog_commands(&self) -> bool {
        let dialogs = &self.view.dialogs;
        #[cfg(exact_invokers)]
        if !dialogs.openers.is_empty() {
            return true;
        }
        dialogs.selected && !dialogs.pending.is_empty()
    }

    pub(super) fn bind_dialog_revision(&mut self, revision: Option<&Revision>) {
        if let Some(h) = revision
            .filter(|_| self.view.dialogs.selected)
            .map(|r| r.header)
        {
            let ack = Acknowledgement::new(h.session, h.revision, h.generation);
            let commands = core::mem::take(&mut self.view.dialogs.pending);
            self.view.dialogs.in_flight = Some((ack, commands));
        }
    }

    /// Does the host need to acknowledge this revision to receive a dialog command?
    pub fn has_in_flight_dialog_commands(&self) -> bool {
        matches!(&self.view.dialogs.in_flight, Some((_, commands)) if !commands.is_empty())
    }

    /// Does this revision carry commands even if a companion projects no table changes?
    pub fn has_in_flight_commands(&self) -> bool {
        self.window.in_flight_host_commands.is_some() || self.has_in_flight_dialog_commands()
    }

    /// A close followed by a reopen can leave both the final stack and mount unchanged.
    #[cfg(all(exact_canvas_pans, exact_dialogs))]
    pub fn interrupt_dialog_pan(&mut self) {
        self.view.dialogs.pan_interrupted = self.receiver.pan.is_some();
    }

    /// A pending invoker uses the policy that will be projected after due work.
    /// `popover` says that the dialog was opened as one.
    #[cfg(all(exact_canvas_pans, exact_dialogs))]
    pub fn check_live_request(&mut self, request: u64, popover: bool) {
        self.view.dialogs.live_request = Some((request, popover));
    }

    /// Whether the dialog of a live request can still be asked to close.
    #[cfg(all(exact_canvas_pans, exact_dialogs))]
    pub(super) fn takes_live_request(&self, node: u32, _popover: bool) -> bool {
        self.with_input_scene(|scene| {
            let Some((row, _)) = scene.row::<exact_scene::Dialog>(node) else {
                return false;
            };
            let closedby = row.closedby;
            #[cfg(any(exact_popovers, all(exact_android_canvas, not(exact_core_product))))]
            let closedby = if _popover {
                self.popover_closedby(row)
            } else {
                closedby
            };
            row.commanded != 0 && closedby != 0
        })
        .unwrap_or(false)
    }

    /// If an earlier transition wins after due work, leave the request in the host
    /// queue. It must run in order when that transition is presented.
    #[cfg(all(exact_canvas_pans, exact_dialogs))]
    pub fn take_waiting_request(&mut self) -> bool {
        self.view.dialogs.live_request.take().is_some()
    }

    /// The Android host supplies unprojected shows before a request or pan sample.
    #[cfg(all(exact_canvas_pans, exact_dialogs))]
    pub fn set_pan_shows(&mut self, shows: &[(Node, bool)]) {
        shows.clone_into(&mut self.view.dialogs.invoker_shows);
    }

    /// The host applies a projected show to the frozen snapshot, even when
    /// a later input has already changed the live target.
    #[cfg(all(exact_canvas_pans, exact_dialogs))]
    pub fn dialog_can_open(&self, target: Node, projected: bool, modal: bool) -> bool {
        let eligible = |scene: &exact_scene::Snapshot| scene.dialog_can_open(target, modal);
        if projected {
            eligible(self.view.scene.snapshot())
        } else {
            self.with_input_scene(eligible).unwrap_or(false)
        }
    }

    #[cfg(all(exact_canvas_pans, exact_dialogs))]
    pub(super) fn dialog_interrupts_pan(&self, target: Target) -> bool {
        self.view.dialogs.pan_interrupted
            && self
                .finishing_pan(target, exact_scene::NativeEvent::PanRelease)
                .is_some()
            || self.dialog_transition_pending(false)
    }

    /// A redundant show before a deferred close must not replay after the close.
    /// Remove redundant shows from the checked batches before cancel or close
    /// handlers can append a new show.
    #[cfg(all(exact_canvas_pans, exact_dialogs))]
    pub fn begin_pan_request(&mut self, projected_only: bool) -> bool {
        if self.dialog_transition_pending(projected_only) {
            return false;
        }
        let d = &mut self.view.dialogs;
        let keep = |c: &DialogCommand| {
            !matches!(c.action, DialogAction::ShowModal | DialogAction::Show)
                || !d.presented.contains(&c.target)
        };
        if let Some((_, commands)) = &mut d.in_flight {
            commands.retain(keep);
        }
        if !projected_only {
            d.pending.retain(keep);
        }
        true
    }

    /// The first effective transition interrupts even if later commands restore the stack.
    /// A projected request follows only the commands in the same frozen revision.
    #[cfg(all(exact_canvas_pans, exact_dialogs))]
    fn dialog_transition_pending(&self, projected_only: bool) -> bool {
        let d = &self.view.dialogs;
        let changes = |c: DialogCommand, projected| {
            let open = d.presented.contains(&c.target);
            match c.action {
                DialogAction::ShowModal | DialogAction::Show => {
                    !open
                        && self.dialog_can_open(
                            c.target,
                            projected,
                            c.action == DialogAction::ShowModal,
                        )
                }
                DialogAction::Toggle => open || self.dialog_can_open(c.target, projected, false),
                DialogAction::Close => open && !self.is_open_popover(c.target),
                DialogAction::Hide => open,
            }
        };
        if d.in_flight
            .iter()
            .flat_map(|(_, batch)| batch)
            .any(|&c| changes(c, true))
        {
            return true;
        }
        if projected_only {
            return false;
        }
        #[cfg(exact_invokers)]
        if d.openers
            .iter()
            .filter_map(|o| o.modal)
            .any(|(id, _)| !d.presented.contains(&id) && self.dialog_can_open(id, false, true))
        {
            return true;
        }
        d.pending.iter().copied().any(|c| changes(c, false))
            || d.invoker_shows
                .iter()
                .any(|&(id, modal)| self.dialog_can_open(id, false, modal))
    }

    pub(super) fn is_open_popover(&self, node: Node) -> bool {
        let scene = self.view.scene.snapshot();
        is_panel(scene, node) && !scene.modal_dialog(node)
    }

    /// Whether an item opens the dialog (LLP 1259.003).
    fn is_bound(&self, node: Node) -> bool {
        #[cfg(test)]
        self.view.dialogs.bind_checks.update(|count| count + 1);
        let close = self
            .mounted_node(node)
            .and_then(|(session, id)| session.handler_row(id, EventKind::Close));
        close.is_some_and(|row| exact_core_plan::closes_bound_dialog(&self.plan, &row))
    }

    /// Whether a `close` event ends an opening whose item the state no longer holds.
    pub(super) fn retires_close(&mut self, node: Node) -> bool {
        if !self.view.dialogs.binds {
            return false;
        }
        self.collect_dialog_commands();
        let dialogs = &mut self.view.dialogs;
        let last = dialogs.pending.iter().rfind(|c| c.target == node);
        if last.is_some_and(|c| c.action == DialogAction::ShowModal) {
            return self.is_bound(node);
        }
        let turnovers = &mut dialogs.turnovers;
        let Some(at) = turnovers.iter().position(|&(id, _)| id == node) else {
            return false;
        };
        let turnover = turnovers[at].1;
        if turnover != Turnover::Opening {
            turnovers.swap_remove(at);
        }
        turnover != Turnover::Closing
    }

    /// A queued Back invocation also fences dismissal before its revision is taken.
    pub fn has_pending_dialog_show(&self) -> bool {
        let (d, s) = (&self.view.dialogs, DialogAction::ShowModal);
        #[cfg(exact_invokers)]
        if d.openers.iter().any(|o| o.modal.is_some()) {
            return true;
        }
        let fl = d.in_flight.as_ref().map_or(&[][..], |(_, c)| c);
        d.pending.iter().chain(fl).any(|c| c.action == s)
    }

    /// Match a repeated show against the placement the host actually accepted.
    /// A button or context menu can also move a panel without a command.
    #[cfg(all(exact_android_canvas, exact_popover_anchor))]
    pub fn report_popover_openers(&mut self, opener: impl Fn(Node) -> Option<((Node, u32), bool)>) {
        for panel in &mut self.view.dialogs.presented.0 {
            panel.opener = opener(panel.node);
        }
    }

    /// As `set_presented_dialogs`, for a companion that holds the `parked` inputs.
    pub fn present_dialogs<'a>(
        &mut self,
        open: &[Node],
        parked: impl Iterator<Item = &'a mut ParkedInput>,
    ) {
        let dialogs = &mut self.view.dialogs;
        let shown = |node: &Node| dialogs.presented.contains(node);
        let mut opened = Vec::new();
        dialogs.turnovers.retain_mut(|(node, turnover)| {
            if open.contains(node) {
                if shown(node) && *turnover != Turnover::Opening {
                    return true;
                }
                opened.push(*node);
                return false;
            }
            if *turnover == Turnover::Leaving {
                *turnover = Turnover::Opening;
            }
            true
        });
        dialogs.presented.0 = open
            .iter()
            .map(|&node| Presentation {
                node,
                #[cfg(all(exact_android_canvas, exact_popover_anchor))]
                opener: None,
            })
            .collect();
        self.retire_closes(&opened, parked);
        #[cfg(exact_visible_visits)]
        if DATA && ROUTES {
            self.publish_route_allocations();
        }
    }

    /// The new opening can reuse both the node and its generation. Any close that already waits
    /// belongs to an earlier opening. Keep its turn.
    fn retire_closes<'a>(
        &mut self,
        opened: &[Node],
        parked: impl Iterator<Item = &'a mut ParkedInput>,
    ) {
        if opened.is_empty() {
            return;
        }
        let queue = self.queue.iter_mut();
        for queued in queue.chain(parked.map(|input| &mut input.item)) {
            let input = match &queued.event {
                Event::Shown { input, .. } => input.as_ref(),
                event => event,
            };
            if matches!(input, Event::Native { target, kind, .. }
                if opened.contains(&target.node) && *kind == exact_scene::NativeEvent::Close)
            {
                queued.delivery = NativeDelivery::RetiredClose;
            }
        }
    }

    /// True when `Event::Back` on the live stack top will intercept through an active back guard.
    pub fn back_top_is_guarded(&self) -> bool {
        self.view.sites.back_guards && self.find_active_back_guard().is_some()
    }
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32> DialogCommands
    for CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    fn acknowledge_dialogs(
        &mut self,
        shown: Acknowledgement,
    ) -> Result<Vec<DialogCommand>, Verdict> {
        match self.acknowledge(shown) {
            Verdict::Accepted => Ok(state::take_commands(
                &mut self.view.dialogs.in_flight,
                shown,
            )),
            verdict => Err(verdict),
        }
    }

    fn set_presented_dialogs(&mut self, open: &[Node]) {
        self.present_dialogs(open, core::iter::empty());
    }
}

#[cfg(all(test, exact_host_appkit))]
mod tests;
