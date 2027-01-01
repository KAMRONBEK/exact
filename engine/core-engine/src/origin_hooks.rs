//! Origin collection hooks, account mode, host-driven clock/reply/typing entries, and
//! read-only session inspection on [`CoreEngine`] (non-`no_std` builds only).
#![cfg(not(exact_core_no_std))]

use super::*;
use exact_core::scene_delta::ReaderProjection;
use exact_core_plan::{ActionHook, MAX_CLOCK};
use exact_plan::Value;
use std::cell::RefCell;
use std::rc::Rc;

/// The `lang` of an element, or of the nearest element around it that has one.
fn lang(reader: &ReaderProjection, element: SlotId) -> Option<String> {
    let parent = |id: &SlotId| reader.get(*id)?.layout?.parent;
    std::iter::successors(Some(element), parent)
        .find_map(|id| carried::owned_text(&reader.get(id)?.properties, PropId::Lang))
}

impl CoreEngine {
    /// Open a dynamic [`CoreEngine`] with account sources (`exactAccount`, `exactSignIn`,
    /// `exactSignOut`) and sealed header handles admitted and enabled.
    #[cfg(not(exact_core_product))]
    pub fn new_with_accounts(
        plan: impl IntoPlan,
        id: u64,
        host: HostInputs,
    ) -> Result<Self, String> {
        Self::new_origin(plan, id, host, true)
    }

    /// Open a dynamic [`CoreEngine`] for an origin-collection or development host,
    /// admitting image nodes (including synthesized tab chrome) and optional account sources.
    #[cfg(not(exact_core_product))]
    pub fn new_origin(
        plan: impl IntoPlan,
        id: u64,
        host: HostInputs,
        accounts: bool,
    ) -> Result<Self, String> {
        let plan = plan.into_plan();
        let links = exact_core_link::development(&plan, host.column, accounts);
        // The Apple builders check the grant before linking the clipboard adapter.
        #[cfg(target_os = "ios")]
        let links = links
            .with_clipboard_writer(accounts && exact_core_plan::clipboard_writer_required(&plan));
        #[cfg(exact_host_appkit)]
        let links = links
            .with_clipboard_writer(!accounts && exact_core_plan::clipboard_writer_required(&plan));
        Self::selected(plan, id, host, links)
    }

    /// Whether `plan` declares any app source rows needing a call carrier.
    pub fn has_app_sources(plan: &Plan) -> bool {
        exact_core_plan::has_app_sources(plan)
    }
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// The session identifier this engine was constructed with.
    pub fn session(&self) -> u64 {
        self.view.scene.session()
    }

    /// Whether the engine has an open session.
    pub fn is_open(&self) -> bool {
        self.session.is_some()
    }

    /// The height of the window's viewport, as the host last reported it.
    pub fn viewport_height(&self) -> f32 {
        self.window.layout_env().viewport[1]
    }

    /// The decoded plan this engine runs.
    pub fn plan(&self) -> &Plan {
        &self.plan
    }

    /// Share the window's admitted plan with its off-main app worker.
    pub fn shared_plan(&self) -> exact_core_plan::PlanRef {
        self.plan.clone()
    }

    /// Names of app sources declared on this plan that need a host call carrier.
    pub fn own_app_sources(&self) -> Vec<String> {
        exact_core_plan::app_sources(&self.plan)
    }

    /// Current committed elapsed session clock in milliseconds.
    pub fn now_ms(&self) -> f64 {
        self.session.as_ref().map_or(0., Session::now)
    }

    /// Set the initial elapsed session clock reading applied when `open()` boots.
    pub fn set_boot_clock(&mut self, start_ms: f64) {
        self.timing.boot_clock = start_ms;
    }

    /// Lend a live elapsed-time sampler without enabling captured-clock arrival settlement
    /// (origin hosts manage timer cutoffs explicitly via `clock_to` or `Event::Clock`).
    pub fn lend_uncaptured_clock(&mut self, clock: Box<dyn FnMut() -> f64>) -> Verdict {
        self.timing.arm.uncaptured_live = true;
        self.lend_clock(clock)
    }

    /// Current wall-clock host facts (`epoch_at_zero`, `utc_offset`), if configured.
    pub fn wall_time(&self) -> (f64, f64) {
        self.host
            .facts
            .as_deref()
            .or_else(|| self.session.as_ref().and_then(Session::host_facts))
            .map_or((0., 0.), |f| (f.epoch_at_zero, f.utc_offset))
    }

    /// Install or clear a marked-action hook on the open session (used by `exact-engine-origin`).
    pub fn set_action_hook(&mut self, hook: Option<Rc<RefCell<dyn ActionHook>>>) {
        if let Some(session) = self.session.as_mut() {
            session.set_action_hook(hook);
            self.view.forget_frames();
        }
    }

    /// Let actions ask the host where a field draws a range of its text.
    #[cfg(any(exact_range_frames, not(exact_core_product)))]
    pub fn read_ranges(&mut self, reader: exact_core_plan::RangeReader) {
        self.view.measured.get_or_insert_default().ranges = Some(reader);
        self.view.forget_frames();
    }

    /// Only actions that read geometry need the current root-relative frames.
    pub(super) fn sync_geometry_frames(&mut self) {
        self.sync_input_frames(None);
    }

    pub(super) fn sync_input_frames(&mut self, origin: Option<SlotId>) {
        if !exact_core_plan::LayoutReads::LINKED {
            return;
        }
        self.refresh_input_frames(origin);
        #[cfg(any(exact_point_reads, not(exact_core_product)))]
        self.sync_points();
    }

    fn refresh_input_frames(&mut self, origin: Option<SlotId>) {
        use exact_core::scene_delta::StringProperty;
        let Some(session) = &self.session else { return };
        let reads = session.layout_reads();
        if !reads.any {
            return;
        }
        let scope = origin
            .map(|slot| host_commands::row_scope(session.core(), slot))
            .unwrap_or_default();
        // Two rows can give different elements the same name. A mounted slot
        // and its generation identify the row until the next publication.
        let row = origin.filter(|_| !scope.is_empty());
        let epoch = session.core().scene_base().head;
        let reusable = if row.is_some() {
            self.published_rows().is_some()
        } else {
            self.view.last.is_some()
        };
        if reusable
            && self.view.frame_epoch.is_some_and(|(at, source, shared)| {
                at == epoch && (source == row || shared && row.is_some())
            })
        {
            return;
        }
        let targets = row.map(|_| self.targets_in_scope(&scope));
        let targets = targets.as_ref();
        // Only equally uncovered matches compete on row scope. An unscoped action
        // still reads the last mounted match, even if another one is uncovered.
        let shared = targets.is_some_and(|map| map.values().all(|target| target.unique));
        #[cfg(exact_engine_development)]
        let authored = self.authored_test();
        let session = self.session.as_mut().expect("open session");
        let view = &mut self.view;
        // A hostless session can run actions without ever taking a revision.
        #[cfg(exact_engine_development)]
        let walked;
        let tables = match &view.last {
            Some(last) => &last.tables,
            #[cfg(exact_engine_development)]
            None if self.inspect.dev.is_some() => {
                let Ok(current) = Self::walked(session, view, self.inspect.dev.as_deref()) else {
                    return;
                };
                walked = current;
                &walked
            }
            None => return,
        };
        let reader = session.reader();
        let mut geometry = exact_core_plan::Geometry::default();
        #[cfg(not(exact_core_product))]
        let page = view.measured.as_ref().map_or([0.; 2], |m| m.page);
        #[cfg(exact_core_product)]
        let page = [0_f32; 2];
        #[cfg(not(any(exact_native, exact_core_product)))]
        let poses = {
            #[cfg(exact_engine_development)]
            let authored = self.inspect.dev.as_ref().is_some_and(|dev| dev.authored);
            #[cfg(not(exact_engine_development))]
            let authored = false;
            point_reads::DRAWS_POSES || authored
        };
        const LAYERS: bool = cfg!(any(exact_point_reads, not(exact_core_product)));
        // A name and its ancestors are the only rows that can affect its frame. Mark
        // their published positions so duplicate names still resolve in scene order.
        let needed = view.last.as_ref().map(|last| {
            let mut needed = vec![false; tables.items.len()];
            reader.for_each_named(|row| {
                reader.ancestor(row.id, |slot| match last.rows.index(slot) {
                    Some(i) => core::mem::replace(&mut needed[i], true),
                    None => true,
                });
            });
            needed
        });
        // action_frames visits each item once. Without a publication index,
        // a hostless action reads every row of its fresh walk.
        let mut rows = needed.into_iter().flatten();
        let read = |node: &exact_scene::Node| {
            if rows.next() == Some(false) {
                return None;
            }
            let mut mounted = reader.with_resolved(node.node, |row| exact_scene::Mounted {
                key: row.id,
                parent: row.layout.and_then(|l| l.parent),
                name: row
                    .properties
                    .owned(StringProperty::Id)
                    .ok()
                    .flatten()
                    .filter(|id| {
                        targets.is_none_or(|map| map.get(id).is_some_and(|t| t.slot == row.id))
                    }),
                travel: [0.; 2],
                #[cfg(any(exact_point_reads, not(exact_core_product)))]
                stand: view.stand(node, row),
                #[cfg(not(any(exact_point_reads, not(exact_core_product))))]
                stand: exact_scene::Stand::Parent,
                #[cfg(not(any(exact_native, exact_core_product)))]
                pose: poses
                    .then(|| terminal_motion::pose(session, view, node, row))
                    .flatten(),
            })?;
            let slot = mounted.key;
            let name = &mounted.name;
            if let Some(name) = name.as_ref().filter(|_| reads.langs) {
                geometry.langs.push((name.clone(), lang(&reader, slot)));
            }
            let scrolls = node.flags & exact_scene::flag::SCROLLS != 0;
            // A test's drag also scrolls a box by its `overflow`.
            #[cfg(exact_engine_development)]
            let scrolls = scrolls || view.numbers.moved(slot);
            let travel = if scrolls {
                Self::travel(session, &view.numbers, slot)
            } else {
                [0.; 2]
            };
            #[cfg(any(exact_scroll_metrics, not(exact_core_product)))]
            if let Some(id) = name.as_ref().filter(|_| reads.scrollers) {
                // A later element with the same id replaces an earlier one, as in `frames`.
                geometry.scrollers.remove(id);
                let measured = view.measured.as_ref();
                let insets = measured.and_then(|m| m.insets.get(&slot));
                let insets = insets.filter(|(generation, _)| *generation == node.generation);
                let insets = insets.map(|(_, edges)| *edges);
                #[cfg(exact_engine_development)]
                let insets = if authored
                    && insets.is_none()
                    && session.observed_window_position(slot).is_none()
                {
                    Some([0., 0., Self::authored_bottom_inset(session, slot), 0.])
                } else {
                    insets
                };
                if let Some(numbers) =
                    Self::scroll_metrics(session, slot, travel, insets.unwrap_or_default())
                {
                    geometry.scrollers.insert(id.clone(), numbers);
                }
            }
            #[cfg(any(exact_range_frames, not(exact_core_product)))]
            if let Some(id) = name.as_ref() {
                // The box that `frames` keeps for an id is also the one a range is read from.
                if node.kind == exact_scene::Kind::Field as u32 {
                    geometry
                        .fields
                        .insert(id.clone(), [node.node, node.generation]);
                } else {
                    geometry.fields.remove(id);
                }
            }
            mounted.travel = travel;
            Some(mounted)
        };
        (geometry.frames, geometry.transformed) =
            tables.action_frames::<LAYERS, _>(page.map(f64::from), read);
        #[cfg(any(exact_range_frames, not(exact_core_product)))]
        {
            geometry.ranges = view.measured.as_ref().and_then(|m| m.ranges.clone());
        }
        session.set_action_geometry(geometry);
        view.frame_epoch = reusable.then_some((epoch, row, shared));
    }

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub(super) fn mouse_record(
        view: &PublicationState<SELECT>,
        session: &Session<DATA, SELECT>,
        node: u32,
        current: u32,
        release: exact_engine_api::MouseRelease,
    ) -> Value {
        let [x, y] = release.client.map(f64::from);
        let target_offset = Self::release_offset(view, session, node, release);
        // The painted border belongs to the target. An ancestor has its own padding box.
        let offset = if current == node {
            target_offset
        } else {
            Self::release_offset(
                view,
                session,
                current,
                exact_engine_api::MouseRelease {
                    border: None,
                    ..release
                },
            )
        };
        let record =
            exact_core_plan::mouse_record(release.modifiers, x, y, release.detail.into(), offset);
        Self::press_facts(
            view,
            session,
            node,
            release.modifiers,
            Some(target_offset),
            record,
        )
    }

    /// Adds the fields that this app reads to the record of a press with a pointer. `at` is
    /// its place in the padding box.
    pub(super) fn press_facts(
        view: &PublicationState<SELECT>,
        session: &Session<DATA, SELECT>,
        node: u32,
        flags: u8,
        at: Option<[f64; 2]>,
        record: Value,
    ) -> Value {
        if !exact_core_plan::EVENT_FACTS {
            return record;
        }
        let inner = || {
            let [left, top] = Self::padding_edge(view, session, node);
            let point = at.map(|[x, y]| [x + left, y + top]);
            Self::event_target::<false>(view, session, node, point)
        };
        exact_core_plan::with_facts(record, session.press_facts(inner, Some(flags)))
    }

    pub(super) fn event_target<const CANVAS_POINTER: bool>(
        view: &PublicationState<SELECT>,
        session: &Session<DATA, SELECT>,
        node: u32,
        border: Option<[f64; 2]>,
    ) -> Option<SlotId> {
        let scene = view.scene.snapshot();
        let reader = session.reader();
        let slot = |node| view.numbers.resolve(&reader, node);
        let travel =
            |port| slot(port).map_or([0.; 2], |slot| Self::travel(session, &view.numbers, slot));
        let hears = |child| {
            let style = slot(child).and_then(|slot| reader.extended(slot));
            style.and_then(|style| style.interactive) != Some(false)
        };
        let inner = border.map_or(node, |point| {
            scene.hit_box::<CANVAS_POINTER>(
                node,
                point,
                travel,
                hears,
                #[cfg(not(any(exact_native, exact_core_product)))]
                |child| {
                    if !point_reads::DRAWS_POSES || !view.moves {
                        return None;
                    }
                    let row = reader.get(slot(child.node)?)?;
                    terminal_motion::pose(session, view, child, &row)
                },
            )
        });
        slot(inner).or_else(|| slot(node))
    }

    /// The padding edge of an element in its border box. Read the style when the presenter
    /// owns the painted snapshot or a native widget draws the border.
    pub(super) fn padding_edge(
        view: &PublicationState<SELECT>,
        session: &Session<DATA, SELECT>,
        node: u32,
    ) -> [f64; 2] {
        if cfg!(any(feature = "placed-boxes", feature = "windows-cursor")) {
            let id = view.numbers.resolve(&session.reader(), node);
            return Self::styled_edge(session, id);
        }
        view.scene.snapshot().padding_edge(node)
    }

    pub(super) fn styled_edge(session: &Session<DATA, SELECT>, id: Option<SlotId>) -> [f64; 2] {
        let row = id.and_then(|id| session.core().reader_extended(id));
        let [top, _, _, left] = row.map_or([0; 4], |row| row.border.widths);
        [left, top].map(|width| f32::from_bits(width).into())
    }

    /// The place of a pointer in the padding box of an element.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub(super) fn release_offset(
        view: &PublicationState<SELECT>,
        session: &Session<DATA, SELECT>,
        node: u32,
        release: exact_engine_api::MouseRelease,
    ) -> [f64; 2] {
        if let Some([u, v]) = release.border {
            let [left, top] = Self::padding_edge(view, session, node);
            [f64::from(u) - left, f64::from(v) - top]
        } else {
            let reader = session.reader();
            view.scene
                .snapshot()
                .press_offset(node, release.client.map(f64::from), |port| {
                    view.numbers
                        .resolve(&reader, port)
                        .map_or([0.; 2], |slot| Self::travel(session, &view.numbers, slot))
                })
                .unwrap_or_default()
        }
    }

    /// The answer of `scrollMetrics`, in the order of its record. A browser counts the
    /// content and the part of the box that shows it, so the edges under a bar of the
    /// host count as neither, and a scroller that reads from the right counts below zero.
    #[cfg(any(exact_scroll_metrics, not(exact_core_product)))]
    fn scroll_metrics(
        session: &Session<DATA, SELECT>,
        id: exact_core::SlotId,
        travel: [f64; 2],
        insets: [f32; 4],
    ) -> Option<[f64; 6]> {
        const HIDDEN: u16 = 1;
        let core = session.core();
        let style = core.computed_style(id)?;
        let window = session.observed_window_position(id);
        if !core.is_scroller(id) && !style.overflow.contains(&HIDDEN) {
            return None;
        }
        let port = core.scroll_port(id)?;
        let [top, right, bottom, left] = insets.map(f64::from);
        let covered = [left + right, top + bottom];
        let size = [port.width, port.height].map(f64::from);
        let mut maximum = [port.horizontal_maximum, port.maximum];
        let along = usize::from(!session.lists_across(id));
        if let Some((_, rows)) = window {
            maximum[along] = rows;
        }
        let mut offset = travel;
        // Such a scroller starts at its right end, and a browser counts down from there.
        let left = core.is_scroller(id)
            && style.scrolls_left()
            && style.report_across((port.horizontal_maximum, port.maximum));
        if left {
            offset[0] = port.horizontal_maximum - offset[0];
        }
        let mut content = [0.; 2];
        let mut client = [0.; 2];
        for axis in 0..2 {
            client[axis] = (size[axis] - covered[axis]).max(0.);
            content[axis] = if maximum[axis] > 0. || covered[axis] == 0. {
                size[axis] + maximum[axis]
            } else if let Some(rows) = session.window_extent(id).filter(|_| axis == along) {
                rows
            } else {
                let padding = port.padding[[1, 2][axis]];
                Self::children_end(session, id, &port, axis == 0) + f64::from(padding)
            };
            content[axis] = content[axis].max(client[axis]);
            let end = content[axis] - client[axis];
            // A device stops at a whole pixel, just before or after a fractional end.
            if offset[axis] > 0. && offset[axis] > end - 1. {
                offset[axis] = end;
            }
        }
        if left && offset[0] != 0. {
            offset[0] = -offset[0];
        }
        let ([x, y], [w, h], [cw, ch]) = (offset, content, client);
        Some([x, y, w, h, cw, ch])
    }

    /// Enable account mode on the open session and return its 32-hex-digit header seal.
    pub fn enable_accounts(&mut self) -> Option<String> {
        self.session.as_mut()?.enable_accounts()
    }

    /// Return the active 32-hex-digit header seal when account mode is enabled.
    pub fn account_seal(&self) -> Option<&str> {
        self.session.as_ref()?.account_seal()
    }

    /// Invoke a named action on the open session directly (used by route/test harnesses).
    pub fn act_by_name(&mut self, name: &str, params: &[Value]) -> Result<(), String> {
        let Some(session) = self.session.as_mut() else {
            return Err("session ended".into());
        };
        let Some(id) = self
            .plan
            .actions
            .iter()
            .position(|a| self.plan.str(a.name) == name)
            .map(|i| exact_plan::ActionsId(i as u32))
        else {
            return Err(format!("unknown action {name}"));
        };
        let prev_router = self.plan.router.and_then(|s| session.slot(s).cloned());
        session.action(id, params).map_err(|e| format!("{e:?}"))?;
        let routed = ROUTES
            && self
                .plan
                .router
                .is_some_and(|s| session.slot(s) != prev_router.as_ref());
        let windows = self.project_window(routed, false);
        self.apply_changes(windows);
        Ok(())
    }

    /// Read a root slot's committed value by its declared Contract name.
    pub fn slot_by_name(&self, name: &str) -> Option<&Value> {
        self.session.as_ref()?.slot_by_name(name)
    }

    /// Read a root derive's committed value by its declared Contract name.
    pub fn derive_by_name(&self, name: &str) -> Option<&Value> {
        self.session.as_ref()?.derive_by_name(name)
    }

    /// Read a scalar resource's settled value by its declared Contract name.
    pub fn resource_by_name(&self, name: &str) -> Option<&Value> {
        self.session.as_ref()?.resource_by_name(name)
    }

    /// The type and the value of the `derive`, `state` or `resource` of the root component that
    /// `names` starts with. The rest of `names`, separated by NUL, are the resources that it reads:
    /// none while one of them has no answer (LLP 1126.000 D8).
    pub fn answered_value(&self, names: &str) -> Option<(exact_plan::TypesId, &Value)> {
        let mut names = names.split('\0');
        let name = names.next()?;
        if !names.all(|name| self.resource_is_current(name)) {
            return None;
        }
        let plan = &*self.plan;
        let derives = plan.derives.iter().filter(|row| row.owner.is_none());
        let slots = plan.slots.iter().filter(|row| row.owner.is_none());
        let types = derives.map(|row| (row.name, row.ty));
        let types = types.chain(slots.map(|row| (row.name, row.ty)));
        let mut types = types.chain(plan.resources.iter().map(|row| (row.name, row.ty)));
        let (_, ty) = types.find(|(row, _)| plan.str(*row) == name)?;
        let value = self.derive_by_name(name);
        let value = value.or_else(|| self.slot_by_name(name));
        Some((ty, value.or_else(|| self.resource_by_name(name))?))
    }

    /// Whether the resource `name` shows an answer for its present arguments.
    pub fn resource_is_current(&self, name: &str) -> bool {
        let shown = (self.session.as_ref()).and_then(|session| session.resource_snapshot(name));
        shown.is_some_and(|(_, _, current, _, _)| current)
    }

    /// Return `(resource_name, failure_message)` for every failed resource.
    pub fn failed_resources(&self) -> Vec<(String, String)> {
        self.session
            .as_ref()
            .map_or_else(Vec::new, Session::failed_resources)
    }

    /// The committed failure of a named send, including a reply that failed to decode.
    pub fn failed_send(&self, name: &str) -> Option<String> {
        let (_, Value::Option(Some(failure))) = self.session.as_ref()?.mutation_snapshot(name)?
        else {
            return None;
        };
        let message = match failure.as_ref() {
            Value::Record(fields) => fields.get(1).and_then(Value::as_str),
            _ => None,
        };
        Some(message.unwrap_or("failed").to_owned())
    }

    /// Append a line to the open session's journal buffer.
    pub fn push_log(&mut self, line: String) {
        if let Some(session) = self.session.as_mut() {
            session.push_log(line);
        }
    }

    /// Apply explicit root-slot writes as a `Cause::Deliver(ticket)` turn (used by
    /// `exact-engine-origin` to publish port answers and owed window projections).
    /// On refusal, `fallback_facts` supplies any port-fact slot writes that must stand
    /// through rollback so immediate reads and the next settled turn observe them.
    pub fn apply_origin_writes(
        &mut self,
        ticket: Ticket,
        writes: Vec<(exact_plan::SlotsId, Value)>,
        journal_lines: Vec<String>,
        fallback_facts: impl FnOnce() -> Vec<(exact_plan::SlotsId, Value)>,
    ) -> Verdict {
        #[cfg(any(exact_native, exact_engine_development))]
        self.start_password_turn();
        let Some(session) = self.session.as_mut() else {
            return Verdict::Ended;
        };
        let index = self.log.next_index();
        match session.write_slots(writes, journal_lines) {
            Ok(changed) => {
                #[cfg(any(exact_native, exact_engine_development))]
                self.sample_passwords();
                let windows = self.project_changes(&changed, false);
                let session = self.session.as_ref().expect("committed session");
                let recorded: Vec<Write> = changed
                    .into_iter()
                    .map(|id| {
                        journal::write(
                            &self.plan,
                            id,
                            session.slot(id).expect("committed origin slot"),
                        )
                    })
                    .collect();
                self.record(Cause::Deliver(ticket), Verdict::Accepted, recorded);
                self.apply_changes(windows);
                Verdict::Accepted
            }
            Err(error) => {
                let facts = fallback_facts();
                if !facts.is_empty() {
                    session.set_slots_direct(&facts);
                }
                let (reason, verdict) = refusal::Reason::delivery(None, error);
                self.log.refused.push((index, reason));
                self.record(Cause::Deliver(ticket), verdict, Vec::new());
                verdict
            }
        }
    }

    /// Settle every timer/poll due by `cutoff_ms` independently of the live clock's current
    /// reading, continuing past refused firings while preserving the first refusal.
    pub fn clock_to(&mut self, cutoff_ms: f64) -> Verdict {
        if self.session.is_none() {
            return Verdict::Ended;
        }
        if !cutoff_ms.is_finite() || cutoff_ms < 0. || cutoff_ms > MAX_CLOCK {
            self.record(
                Cause::Event(Event::Clock {
                    by_ms: Some(cutoff_ms),
                }),
                Verdict::AppRefused,
                Vec::new(),
            );
            return Verdict::AppRefused;
        }
        let mut first_refusal: Option<Verdict> = None;
        for _ in 0..4096 {
            let Some((at, _)) = self.session.as_ref().and_then(Session::due) else {
                break;
            };
            if at > cutoff_ms {
                break;
            }
            let (verdict, halted) = self.drive_due_with_live(cutoff_ms, None, Some(cutoff_ms));
            if verdict != Verdict::Accepted {
                first_refusal.get_or_insert(verdict);
            }
            if !halted {
                break;
            }
            let next_at = self.session.as_ref().and_then(Session::due).map(|(t, _)| t);
            if next_at == Some(at) && verdict != Verdict::Accepted {
                break;
            }
        }
        if let Some(session) = self.session.as_mut() {
            clock_arm::advance_to(session, cutoff_ms);
        }
        first_refusal.unwrap_or(Verdict::Accepted)
    }

    /// Whether a reply under `capability` is currently live and admitted.
    pub fn admits_reply(&self, capability: &Capability) -> Result<(), Verdict> {
        self.check_reply_admitted(capability)
    }

    /// Deliver a reply after checking admission, notifying `admitted` before landing it.
    pub fn deliver_recorded(
        &mut self,
        capability: &Capability,
        reply: Reply,
        admitted: impl FnOnce(&Reply),
    ) -> Result<Verdict, Verdict> {
        self.admits_reply(capability)?;
        admitted(&reply);
        Ok(self.deliver(capability, reply))
    }

    /// Dispatch a development carrier's text input to the active field matching `test_id`,
    /// draining queued inputs first and returning whether the field is secure (`Some(secure)`),
    /// or `Ok(None)` when no eligible text field has `test_id`.
    pub fn type_from_host(&mut self, test_id: &str, text: String) -> Result<Option<bool>, Verdict> {
        self.drain();
        let session = self.session.as_ref().ok_or(Verdict::Ended)?;
        let eligible = |slot: exact_core::SlotId| {
            let (kind, site) = self.view.sites.site(session.core(), slot)?;
            #[cfg(any(not(exact_core_product), exact_date_input, exact_color_input))]
            let accepts = matches!(
                kind,
                exact_scene::Kind::Field
                    | exact_scene::Kind::Date
                    | exact_scene::Kind::Time
                    | exact_scene::Kind::DateTimeLocal
                    | exact_scene::Kind::Color
            );
            #[cfg(not(any(not(exact_core_product), exact_date_input, exact_color_input)))]
            let accepts = kind == exact_scene::Kind::Field;
            if !accepts {
                return None;
            }
            let node = session.reader().number(slot)?;
            (!self.covers(slot, node)).then_some((slot, site, node))
        };
        let mut chosen = session.target(test_id).and_then(eligible);
        if chosen.is_none() {
            session.for_each_test_identifier(|slot, name| {
                if chosen.is_none() && name == test_id {
                    chosen = eligible(slot);
                }
            });
        }
        let Some((slot, site, node)) = chosen else {
            return Ok(None);
        };
        let secure = self.is_secure_slot(session, slot, site);
        let queued = self.post(Event::Text { node, text });
        let verdict = if queued == Verdict::Queued {
            self.run()
        } else {
            queued
        };
        if verdict == Verdict::Accepted {
            Ok(Some(secure))
        } else {
            Err(verdict)
        }
    }

    pub(super) fn mounted_slots<'a>(
        &self,
        reader: &'a exact_core::scene_delta::ReaderProjection,
    ) -> impl Iterator<Item = exact_core::SlotId> + 'a {
        let mut stack: Vec<_> = self.view.sites.roots.iter().rev().copied().collect();
        std::iter::from_fn(move || {
            let slot = stack.pop()?;
            reader.append_children(slot, &mut stack).reverse();
            Some(slot)
        })
    }

    fn mounted_nodes(&self, kinds: &[u8]) -> Vec<u32> {
        let Some(session) = self.session.as_ref() else {
            return Vec::new();
        };
        let reader = session.reader();
        self.mounted_slots(&reader)
            .filter_map(|slot| {
                let (_, site) = self.view.sites.site(session.core(), slot)?;
                if kinds.contains(&site.node_type) {
                    reader.number(slot)
                } else {
                    None
                }
            })
            .collect()
    }

    /// Return mounted lists and scroll views in display order.
    pub fn scrollable(&self) -> Vec<u32> {
        use exact_core_plan::vocab::NodeType;
        self.mounted_nodes(&[NodeType::List as u8, NodeType::ScrollView as u8])
    }

    /// Return mounted images in display order.
    pub fn image_nodes(&self) -> Vec<u32> {
        self.mounted_nodes(&[exact_core_plan::vocab::NodeType::Image as u8])
    }

    /// Replay a journaled event (preserving admitted observation generation mapping when active).
    #[doc(hidden)]
    pub fn replay_journal_event(
        &mut self,
        event: Event,
        arrival: Option<Arrival>,
        admitted_observation: bool,
    ) -> Verdict {
        #[cfg(exact_native)]
        let (event, original_generation) = {
            let mut event = event;
            let generation = match &mut event {
                Event::Observed { record, .. } if admitted_observation => Some(core::mem::replace(
                    &mut record.generation,
                    self.view.scene.snapshot().header.generation,
                )),
                _ => None,
            };
            (event, generation)
        };
        #[cfg(not(exact_native))]
        let _ = admitted_observation;
        let from = self.next_turn_index();
        let verdict = self.replay_event(event, arrival);
        #[cfg(exact_native)]
        if let Some(generation) = original_generation {
            for turn in self.turns_from_mut(from) {
                if let Cause::Event(Event::Observed { record, .. }) = &mut turn.cause {
                    record.generation = generation;
                }
            }
        }
        #[cfg(not(exact_native))]
        let _ = from;
        verdict
    }

    /// The scene document generation currently bound to this engine's publisher.
    #[doc(hidden)]
    pub fn scene_generation(&self) -> u32 {
        self.view.generation
    }

    /// Preserve a session's scene document generation across journal replay before any
    /// revision is published on the fresh engine.
    #[doc(hidden)]
    pub fn restore_scene_generation(&mut self, generation: u32) {
        if generation == 0 {
            return;
        }
        self.view.generation = generation;
        self.view.forget_frames();
        #[cfg(not(exact_native))]
        self.view.scene.set_generation(generation);
        #[cfg(exact_native)]
        if let Ok(scene) = Scene::new(self.view.scene.session(), generation) {
            self.view.scene = scene;
        }
    }

    /// Finalize journal replay, discarding any uncommitted dialog presentation state.
    #[doc(hidden)]
    pub fn finish_journal_replay(&mut self) -> bool {
        #[cfg(exact_native)]
        if self.view.dialogs.selected {
            let presentation = self.receiver.epoch.construction(self.view.scene.session());
            if let Ok(fresh) = presentation.stamp.scene_generation() {
                self.restore_scene_generation(fresh);
            }
            self.view.dialogs.clear_open();
            self.view.status.restart_presentation();
            self.view.last = None;
            return true;
        }
        false
    }

    /// Install the delivered plan's development site table; release products omit this call.
    pub fn development_sites(&mut self, bytes: &[u8]) -> Result<(), String> {
        let encoded = self.plan().encode();
        let table = sites::DevelopmentSites::read(bytes, &encoded)?;
        #[cfg(all(exact_native, any(exact_host_appkit, target_os = "ios")))]
        table.mark_segments(&mut self.view.sites.presentation);
        self.inspect.sites = Some(table);
        #[cfg(exact_engine_development)]
        self.install_dev_table(bytes, &encoded)?;
        Ok(())
    }

    /// Visit each live node's `(slot, host_id, test_id)` when the session is another than in `since`
    /// or one of these changed after it, returning the new `since`.
    pub fn test_identifiers(
        &self,
        since: Option<(u64, u64)>,
        mut f: impl FnMut(u32, u32, &str),
    ) -> Option<(u64, u64)> {
        let session = self.session.as_ref()?;
        let reader = session.reader();
        let state = (self.view.scene.session(), reader.names());
        if since == Some(state) {
            return None;
        }
        reader.for_each_tested(|id, number, name| f(id.slot, number, name));
        Some(state)
    }

    /// The test identifier of one published host node, including a keyed row.
    pub fn test_identifier(&self, node: u32) -> Option<&str> {
        let slot = self.view.numbers.id(node)?;
        self.session.as_ref()?.display_site(slot).1
    }

    /// The instant of a published `time` node, in Unix milliseconds, and its format.
    pub fn live_time(&self, node: u32) -> Option<(f64, &'static str)> {
        let slot = self.view.numbers.id(node)?;
        self.session.as_ref()?.live_time(slot)
    }

    /// The endpoints in Unix milliseconds and direction of a published interval progress control.
    pub fn live_progress(&self, node: u32) -> Option<(f64, f64, bool)> {
        let slot = self.view.numbers.id(node)?;
        self.session.as_ref()?.live_progress(slot)
    }

    /// Pair a revision with the mounted nodes whose test identifiers the host needs
    /// to replace. An identifier can change without changing any scene table.
    /// Pass the host's previous names for dynamic bindings. Literal names
    /// need only the metadata sent when a node mounts. An edited node with a
    /// `sharedElement` name is always among them.
    pub fn take_revision_with_test_ids<'a>(
        &mut self,
        previous: Option<impl Fn(u32) -> Option<&'a str>>,
    ) -> Result<Option<(Revision, Vec<u32>)>, String> {
        let mut ids = Vec::new();
        let next = self.take_revision_observing_edits(|engine| {
            let names = cfg!(any(exact_shared_elements, not(target_os = "android")));
            if (previous.is_none() && !names) || !engine.view.scene.based() {
                return;
            }
            let session = engine.session.as_ref().expect("a booted session");
            for slot in session.core().pending_edit_ids() {
                let Some(node) = engine.view.numbers.held(slot) else {
                    continue;
                };
                let renamed = previous
                    .as_ref()
                    .is_some_and(|previous| previous(node) != session.display_site(slot).1);
                if renamed || (names && engine.shared_element(node).is_some()) {
                    ids.push(node);
                }
            }
        })?;
        if let Some(revision) = next {
            return Ok(Some((revision, ids)));
        }
        if ids.is_empty() {
            return Ok(None);
        }
        Ok(Some((self.metadata_revision()?, ids)))
    }

    /// Give a host metadata change the same acknowledgement as a visible edit.
    pub(super) fn metadata_revision(&mut self) -> Result<Revision, String> {
        #[cfg(exact_native)]
        let revision = self.view.scene.effect_revision()?;
        #[cfg(not(exact_native))]
        let revision = {
            let last = self.view.last.as_ref().expect("an acknowledged projection");
            self.view.scene.empty_delta(&last.tables.roots)?
        };
        self.freeze_revision(Some(&revision))?;
        Ok(revision)
    }

    /// Whether a text edit for this displayed field target is waiting in the input queue.
    pub fn field_edit_queued(&self, target: Target) -> bool {
        let live_matches = || {
            self.session.as_ref().is_none_or(|session| {
                self.view
                    .numbers
                    .resolve(&session.reader(), target.node)
                    .is_none_or(|id| id.generation == target.generation)
            })
        };
        self.queue.iter().any(|item| match &item.event {
            Event::Shown {
                generation, input, ..
            } => input.text_edit_node() == Some(target.node) && *generation == target.generation,
            Event::Text { node, .. } => *node == target.node && live_matches(),
            Event::Observed { record, .. } => {
                record.node == target.node
                    && record.node_generation == target.generation
                    && matches!(
                        exact_scene::Observed::of(record.kind),
                        Some(exact_scene::Observed::Value | exact_scene::Observed::Composition)
                    )
            }
            _ => false,
        })
    }

    /// Post a field value or composition observation with capture-time privacy policy.
    #[cfg(exact_native)]
    pub fn post_observation(&mut self, input: ShownInput) -> Verdict {
        let (event, secure) = input.into_parts();
        let is_field = matches!(
            &event,
            Event::Observed { record, .. }
                if matches!(
                    exact_scene::Observed::of(record.kind),
                    Some(exact_scene::Observed::Composition | exact_scene::Observed::Value)
                )
        );
        if !is_field {
            return Verdict::AppRefused;
        }
        self.push_input(event, secure, false, None, clock_arm::PostedOrder::Arrival)
    }

    /// Kept turn records starting at `from` or the oldest record still kept. A clock turn's
    /// writes are only in `turns`.
    pub fn call_turn_heads(&self, from: u64) -> impl Iterator<Item = &Turn> + '_ {
        self.call_turns(from)
    }

    /// The heads of the kept turn records, as `call_turn_heads` gives them.
    pub fn call_turns(&self, from: u64) -> impl Iterator<Item = &Turn> + '_ {
        let offset =
            usize::try_from(from.saturating_sub(self.log.forgotten())).unwrap_or(usize::MAX);
        self.log.turns.get(offset..).unwrap_or_default().iter()
    }

    /// The head of the newest kept turn record, if any.
    pub fn latest_turn(&self) -> Option<&Turn> {
        self.log.turns.last()
    }

    /// Why an app-call reply to `ticket` was refused when its payload failed type checks.
    pub fn call_refusal(&self, ticket: Ticket) -> Option<&str> {
        self.calls
            .replies
            .as_ref()?
            .refusals
            .get(&ticket)
            .map(String::as_str)
    }

    /// Take the app-call ticket lookup counter (and arm the history-scan seed if requested).
    pub fn take_ticket_visits(&self, seed_scan: bool) -> usize {
        self.calls.keep_finished.set(seed_scan);
        self.calls.ticket_visits.take()
    }

    /// Record the host window's dark appearance preference for Canvas 2D draws.
    pub fn set_platform_dark(&mut self, dark: bool) -> bool {
        let changed = self.host.platform_dark != dark;
        self.host.platform_dark = dark;
        changed
    }

    /// Current host window dark appearance preference.
    pub fn platform_dark(&self) -> bool {
        self.host.platform_dark
    }

    /// Record an external delivery verdict (such as a Canvas 2D draw reply) in the turn log.
    pub fn record_external_delivery(&mut self, ticket: Ticket, verdict: Verdict) -> Verdict {
        self.record(Cause::Deliver(ticket), verdict, Vec::new());
        verdict
    }

    /// Drain all currently queued events (used by wrapper engines that drain before sync).
    /// Drops any dispatch-fenced input fail-closed (`P13`) because raw `Vec<Event>` cannot carry
    /// fence metadata across the transfer.
    pub fn take_posted_events(&mut self) -> Vec<Event> {
        #[cfg(exact_back_fence_active)]
        if !self.back_fences.1.is_empty() {
            let base = self.back_fences.0;
            let fenced = core::mem::take(&mut self.back_fences.1);
            return self
                .queue
                .drain(..)
                .enumerate()
                .filter(|&(i, _)| {
                    !fenced
                        .iter()
                        .any(|&(k, _)| k == base.wrapping_add(i as u64))
                })
                .map(|(_, item)| item.event)
                .collect();
        }
        self.queue.drain(..).map(|item| item.event).collect()
    }
}

#[cfg(test)]
#[path = "origin_hooks_tests.rs"]
mod tests;
