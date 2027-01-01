//! Runs the action of `motion("id", then=action)` once the host reports that the element has
//! finished the motion of that update (LLP 1172.012 E13).
use super::*;
use exact_scene::{Node, Revision, Side, Snapshot};

/// Where the update of a motion is.
#[cfg(feature = "motion-results")]
#[derive(Clone, Copy, PartialEq)]
enum Update {
    /// It has no revision, so it starts nothing.
    Still,
    /// The host has its revision and has yet to show it.
    InFlight,
    Shown,
}

pub(super) struct Motion {
    ticket: u32,
    node: u32,
    generation: u32,
    #[cfg(exact_native)]
    height: f32,
    /// Until the host has asked with `take_awaited_motions`.
    #[cfg(feature = "motion-results")]
    awaited: Option<Update>,
    /// The id of a card that this update removed, and the parent that shows its exit.
    exit: Option<(String, Option<u32>)>,
    /// The last later revision that changed the element.
    changed: u64,
}

/// Whether a revision writes or removes a row of `node`.
struct Rewrites<'a> {
    revision: &'a Revision,
    node: u32,
    found: bool,
}

impl exact_scene::Visit for Rewrites<'_> {
    fn side<R: Side>(&mut self) {
        let mut rows = R::rows(self.revision).iter();
        self.found |= R::BY_NODE && rows.any(|row| row.key() == u64::from(self.node));
        let mut removals = self.revision.removals.iter();
        self.found |= R::BY_NODE
            && removals.any(|r| r.table == R::TABLE as u32 && r.key == u64::from(self.node));
    }
}

fn changes(scene: &Snapshot, revision: &Revision, motion: &Motion) -> bool {
    let node = motion.node;
    let mut rows = Rewrites {
        revision,
        node,
        found: revision
            .nodes
            .iter()
            .any(|row| row.node == node && animates_box(scene, motion, row)),
    };
    exact_scene::each_side(&mut rows);
    rows.found
}

/// Whether a new box of the element starts a track of its own. Without a layout or height
/// transition, content that pushes the element away leaves its motions alone.
#[cfg(exact_native)]
fn animates_box(scene: &Snapshot, motion: &Motion, row: &Node) -> bool {
    const HEIGHT: u32 = 8;
    const LAYOUT: u32 = 16;
    let timed = scene
        .row::<exact_scene::Transform>(motion.node)
        .map_or(0, |(transform, _)| transform.transitions);
    timed & LAYOUT != 0 || timed & HEIGHT != 0 && row.height != motion.height
}

/// The other hosts refuse layout transitions, and `note_moving_edits` sees a new height.
#[cfg(not(exact_native))]
fn animates_box(_: &Snapshot, _: &Motion, _: &Node) -> bool {
    false
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// A removed card has no id in the new projection. Keep the id and the parent of each exit
    /// owner until the commands of the revision that removes it have resolved.
    #[cfg(not(exact_native))]
    pub(super) fn remember_exits(&mut self) {
        use exact_core_plan::{presentation, vocab::StyleId};
        let Some(session) = self.session.as_ref().filter(|_| self.view.awaits_exits) else {
            return;
        };
        let scene = self.view.scene.snapshot();
        let exits = self
            .command_targets()
            .into_iter()
            .filter_map(|(id, target)| {
                let exit = session.mounted_style(target.slot, StyleId::ExitAnimation)?;
                let exit = presentation::transition_text(&exit)?;
                (target.unique && exit != "none")
                    .then(|| (id, target.node, scene.parent(target.node)))
            });
        self.window.motion_exits = exits.collect();
    }

    #[cfg(exact_native)]
    pub(super) fn remember_exits(&mut self) {
        let Some(session) = &self.session else {
            return;
        };
        let reader = session.reader();
        let scene = self.view.scene.snapshot();
        let exits = scene
            .rows::<exact_scene::KeyframeAnim>()
            .iter()
            .filter_map(|(_, (row, _))| {
                (row.flags & exact_scene::motion::anim_flag::HAS_EXIT != 0).then_some(())?;
                let generation = scene.item(row.node)?.node.generation;
                let slot = session.shown_target(&self.view.numbers, row.node, generation)?;
                let id = reader
                    .get(slot)?
                    .properties
                    .owned(StringProperty::Id)
                    .ok()??;
                Some((id, row.node, scene.parent(row.node)))
            });
        self.window.motion_exits = exits.collect();
    }

    /// The only element with this id that the revision removed and that had an exit.
    pub(super) fn departed(&self, id: &str) -> Option<u32> {
        let scene = self.view.scene.snapshot();
        let exits = self.window.motion_exits.iter();
        let mut gone = exits.filter(|(own, node, _)| own == id && scene.item(*node).is_none());
        let (_, node, _) = gone.next()?;
        gone.next().is_none().then_some(*node)
    }

    /// Remember the tickets that this revision, or a turn without one, hands to the host.
    pub(super) fn await_motions(&mut self, tickets: Vec<(u32, u32, String)>) {
        let scene = self.view.scene.snapshot();
        let motions = tickets.into_iter().map(|(ticket, node, id)| {
            let item = scene.item(node);
            let exit = || {
                let exits = self.window.motion_exits.iter();
                let parent = exits.filter(|exit| exit.1 == node).find_map(|exit| exit.2);
                (id, parent.filter(|&parent| scene.item(parent).is_some()))
            };
            Motion {
                ticket,
                node,
                #[cfg(feature = "motion-results")]
                awaited: Some(Update::Still),
                generation: item.map_or(0, |item| item.node.generation),
                #[cfg(exact_native)]
                height: item.map_or(0., |item| item.node.height),
                exit: (node != 0 && item.is_none()).then(exit),
                changed: 0,
            }
        });
        self.window.motions.extend(motions);
    }

    /// The ticket and the element of each motion that an action awaits since the last call. The
    /// host has shown the revision that starts it, and a later one can already be in flight.
    /// Element 0 plays nothing.
    #[cfg(feature = "motion-results")]
    pub fn take_awaited_motions(&mut self) -> Vec<(u32, u32)> {
        // No revision resolves an action that changes nothing.
        let mut pending = self.window.pending_host_commands.iter();
        if !self.view.status.in_flight()
            && pending.any(|c| matches!(c, crate::HostCommand::AwaitMotion(..)))
        {
            self.resolve_host_commands();
        }
        let motions = self.window.motions.iter_mut();
        let asked = motions.filter_map(|m| {
            let update = m.awaited.take_if(|update| *update != Update::InFlight)?;
            Some((m.ticket, if update == Update::Shown { m.node } else { 0 }))
        });
        asked.collect()
    }

    /// The host takes a revision, and with it the motions that the turn awaits.
    #[cfg(feature = "motion-results")]
    pub(super) fn start_motions(&mut self) {
        self.move_motions(Update::Still, Update::InFlight);
    }

    /// The host shows the revision in flight.
    #[cfg(feature = "motion-results")]
    pub(super) fn show_motions(&mut self) {
        self.move_motions(Update::InFlight, Update::Shown);
    }

    #[cfg(feature = "motion-results")]
    fn move_motions(&mut self, from: Update, to: Update) {
        let motions = self.window.motions.iter_mut();
        for update in motions.filter_map(|m| m.awaited.as_mut()) {
            if *update == from {
                *update = to;
            }
        }
    }

    /// The rows of this scene leave out the styles that move a box, so note the awaited elements
    /// that have an edit.
    #[cfg(not(exact_native))]
    pub(super) fn note_moving_edits(&mut self, revision: u64) {
        let Some(session) = self
            .session
            .as_ref()
            .filter(|_| !self.window.motions.is_empty())
        else {
            return;
        };
        for slot in session.style_reader().pending_edit_ids() {
            let node = self.view.numbers.held(slot);
            let motions = self.window.motions.iter_mut();
            for motion in motions.filter(|m| Some(m.node) == node && m.exit.is_none()) {
                // This revision is the one that starts the motion.
                #[cfg(feature = "motion-results")]
                if motion.awaited == Some(Update::Still) {
                    continue;
                }
                motion.changed = revision;
            }
        }
    }

    /// Note which awaited elements a new revision changes or removes.
    pub(super) fn note_motions(&mut self, revision: &Revision) {
        // An undo can mount the same card under a new node while its old layer exits, and the
        // parent can leave with that layer.
        if self.window.motions.iter().any(|m| m.exit.is_some()) {
            let mounted = self.command_targets();
            let scene = self.view.scene.snapshot();
            self.window.motions.retain(|m| {
                if m.exit.as_ref().is_some_and(|(id, parent)| {
                    mounted.contains_key(id) || parent.is_some_and(|p| scene.item(p).is_none())
                }) {
                    if let Some(session) = &mut self.session {
                        session.forget_motion(m.ticket);
                    }
                    return false;
                }
                true
            });
        }
        let scene = self.view.scene.snapshot();
        for motion in self
            .window
            .motions
            .iter_mut()
            .filter(|m| m.node != 0 && m.exit.is_none())
        {
            let live = scene.item(motion.node).map(|item| item.node);
            let gone = live.map(|node| node.generation) != Some(motion.generation);
            if gone || changes(&scene, revision, motion) {
                motion.changed = revision.header.revision;
            }
            #[cfg(exact_native)]
            {
                motion.height = live.map_or(0., |node| node.height);
            }
            if gone {
                motion.node = 0;
            }
        }
    }

    /// Forget the tickets of a revision that the host refused. It never saw them.
    pub(super) fn drop_motions(&mut self, shown: Acknowledgement) {
        #[cfg(feature = "motion-results")]
        for motion in self
            .window
            .motions
            .extract_if(.., |m| m.awaited == Some(Update::InFlight))
        {
            if let Some(session) = &mut self.session {
                session.forget_motion(motion.ticket);
            }
        }
        let flight = self.window.in_flight_host_commands.as_ref();
        for command in flight.filter(|f| f.0 == shown).map_or(&[][..], |f| &f.1) {
            if let HostCommand::AwaitMotion(ticket, _) = *command {
                self.window.motions.retain(|m| m.ticket != ticket);
                if let Some(session) = &mut self.session {
                    session.forget_motion(ticket);
                }
            }
        }
    }

    /// The host's `finished`, or `cancelled` for a motion that stopped early. If no later revision
    /// changed the element, the system discarded the playback and the action still runs. `seen` is
    /// the revision that the host showed. If a later one changed the element, the answer comes from
    /// before that change and nothing runs. A motion refuses any other outcome and still waits for
    /// its own. `None` leaves the answer to the reveals.
    pub(super) fn finish_motion(
        &mut self,
        seen: u64,
        ticket: u64,
        outcome: &str,
        writes: &mut Vec<Write>,
    ) -> Option<Verdict> {
        let ours = matches!(outcome, "finished" | "cancelled");
        #[cfg(all(exact_engine_development, exact_motion_results))]
        if ours && self.end_test_motion(ticket) {
            return Some(self.run_result(ticket, outcome, writes));
        }
        let motions = &mut self.window.motions;
        let Some(at) = motions.iter().position(|m| u64::from(m.ticket) == ticket) else {
            return ours.then_some(Verdict::Dropped);
        };
        if !ours {
            return Some(Verdict::AppRefused);
        }
        let motion = motions.remove(at);
        let discarded = motion.changed == 0 && motion.exit.is_none();
        if (outcome == "finished" || discarded) && motion.changed <= seen {
            return Some(self.run_result(ticket, outcome, writes));
        }
        if let Some(session) = &mut self.session {
            session.forget_motion(motion.ticket);
        }
        Some(Verdict::Dropped)
    }
}

#[cfg(all(test, exact_native))]
#[path = "motion_results_tests.rs"]
mod tests;
