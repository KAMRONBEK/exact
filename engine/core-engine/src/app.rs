//! Instance-owned multi-window `ExactApp` handle, lock-free collect-unlock-wake
//! auth-fence broadcast, and fenced `NavSnapshot` restoration (`LLP 1212.000` D1, D4).
//!
//! Zero process-wide mutable state (`P12`, `LLP 1172.017` E11): each host/app owns its
//! own `Arc<ExactApp>` instance; two `ExactApp` handles in the same process share nothing.

use exact_core_plan::{IntoPlan, PlanInput, PlanRef};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

/// Wire schema version for serialized per-window navigation snapshots (`LLP 1212.000` D4).
pub const NAV_SNAPSHOT_SCHEMA: u32 = 1;

/// Cancellation-safe host wake handle held per registered window session.
/// Dropping or unregistering a window flips `closed = true` so any in-flight
/// wake cloned during collect-unlock-wake becomes a safe no-op (zero UAF).
pub struct WindowWaker {
    closed: AtomicBool,
    wake: Box<dyn Fn() + Send + Sync>,
}

impl WindowWaker {
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self {
            closed: AtomicBool::new(false),
            wake: Box::new(wake),
        })
    }

    pub fn close(&self) {
        self.closed.store(true, Ordering::Release);
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    pub fn wake(&self) {
        if !self.closed.load(Ordering::Acquire) {
            (self.wake)();
        }
    }
}

#[derive(Clone, Debug)]
struct AuthFence {
    epoch: u64,
    url: String,
}

struct WindowRegistration {
    target_id: Option<String>,
    waker: Arc<WindowWaker>,
}

type WindowRegistry = Mutex<std::collections::BTreeMap<u64, WindowRegistration>>;
#[cfg(all(exact_kept_mutations, not(exact_core_no_std)))]
type SharedWindows = Arc<WindowRegistry>;
#[cfg(not(all(exact_kept_mutations, not(exact_core_no_std))))]
type SharedWindows = WindowRegistry;

/// Instance-owned application handle shared across windows of one Exact app (`LLP 1172.017` E11,
/// `LLP 1212.000` D1). `Send + Sync`, zero globals, never nests `fence` and `windows` locks.
pub struct ExactApp {
    input: PlanInput,
    auth_epoch: AtomicU64,
    /// Every `reset` in any window, also in an app without a guard.
    pub(crate) resets: AtomicU64,
    /// Shared app-level color-scheme preference (`0 = system`, `1 = light`, `2 = dark`) owned once
    /// across all windows of this `ExactApp` (`LLP 1258.001` D3, `P12`).
    app_scheme: AtomicU8,
    fence: Mutex<AuthFence>,
    windows: SharedWindows,
    #[cfg(any(not(exact_core_product), exact_shared_settings))]
    pub(crate) saves: crate::shared_settings::Saves,
    #[cfg(all(exact_kept_mutations, not(exact_core_no_std)))]
    pub(crate) kept_mutations: crate::kept_mutations::Shared,
}

impl ExactApp {
    /// Create a fresh app handle owning `plan` at `auth_epoch == 0`.
    pub fn new(plan: impl IntoPlan) -> Arc<Self> {
        Arc::new(Self {
            input: plan.into_input(),
            auth_epoch: AtomicU64::new(0),
            resets: AtomicU64::new(0),
            app_scheme: AtomicU8::new(0),
            fence: Mutex::new(AuthFence {
                epoch: 0,
                url: "/".into(),
            }),
            windows: Default::default(),
            #[cfg(any(not(exact_core_product), exact_shared_settings))]
            saves: Default::default(),
            #[cfg(all(exact_kept_mutations, not(exact_core_no_std)))]
            kept_mutations: Default::default(),
        })
    }

    /// Read the shared app-level scheme preference (`0 = system`, `1 = light`, `2 = dark`).
    pub fn app_scheme(&self) -> u8 {
        self.app_scheme.load(Ordering::Acquire)
    }

    /// Update the shared app-level scheme preference (`0 = system`, `1 = light`, `2 = dark`)
    /// and wake all sibling windows using collect-unlock-wake (`LLP 1258.001` D3, `P12`).
    pub fn set_app_scheme(&self, origin_session: u64, scheme: u8) {
        self.app_scheme.store(scheme, Ordering::Release);
        self.wake_siblings(origin_session);
    }

    /// Wake one window that is registered and not closed.
    pub fn wake_window(&self, session_id: u64) {
        let waker = {
            let windows = self.windows.lock().expect("ExactApp windows lock poisoned");
            windows.get(&session_id).map(|reg| reg.waker.clone())
        };
        // As in `wake_siblings`, no callback runs under the lock.
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    // Collect, unlock, then wake: no callback runs under the `windows` lock.
    pub(crate) fn wake_siblings(&self, origin_session: u64) {
        Self::wake_registered(&self.windows, origin_session);
    }

    #[cfg(all(exact_kept_mutations, not(exact_core_no_std)))]
    pub(crate) fn storage_wake(&self) -> Arc<dyn Fn() + Send + Sync> {
        let windows = self.windows.clone();
        Arc::new(move || Self::wake_registered(&windows, u64::MAX))
    }

    fn wake_registered(windows: &WindowRegistry, origin_session: u64) {
        let siblings: Vec<Arc<WindowWaker>> = {
            let windows = windows.lock().expect("ExactApp windows lock poisoned");
            windows
                .iter()
                .filter(|(&sid, reg)| sid != origin_session && !reg.waker.is_closed())
                .map(|(_, reg)| reg.waker.clone())
                .collect()
        };
        for waker in siblings {
            waker.wake();
        }
    }

    /// The read-only shared plan owned by this app handle (`LLP 1172.017` E4).
    pub fn plan(&self) -> &PlanRef {
        self.input.plan()
    }

    /// The plan a window submits for admission under its own links.
    pub fn plan_input(&self) -> PlanInput {
        self.input.clone()
    }

    /// Fast-path acquire load of the monotonic auth-fence generation.
    pub fn auth_epoch(&self) -> u64 {
        self.auth_epoch.load(Ordering::Acquire)
    }

    /// Consistent `(epoch, fence_url)` snapshot read under the single `fence` lock.
    pub fn fence_snapshot(&self) -> (u64, String) {
        let guard = self.fence.lock().expect("ExactApp fence lock poisoned");
        (guard.epoch, guard.url.clone())
    }

    /// Register a window session with its initial canonical `target_id` and wake callback.
    pub fn register_window(
        &self,
        session_id: u64,
        target_id: Option<String>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Arc<WindowWaker> {
        let waker = WindowWaker::new(wake);
        let registration = WindowRegistration {
            target_id,
            waker: waker.clone(),
        };
        let mut windows = self.windows.lock().expect("ExactApp windows lock poisoned");
        if let Some(old) = windows.insert(session_id, registration) {
            old.waker.close();
        }
        waker
    }

    /// Update a live window's canonical `targetContentIdentifier` (e.g. after navigation).
    pub fn update_window_target(&self, session_id: u64, target_id: Option<String>) {
        let mut windows = self.windows.lock().expect("ExactApp windows lock poisoned");
        if let Some(reg) = windows.get_mut(&session_id) {
            reg.target_id = target_id;
        }
    }

    /// Unregister a window session and mark its waker closed before teardown.
    pub fn unregister_window(&self, session_id: u64) {
        let mut windows = self.windows.lock().expect("ExactApp windows lock poisoned");
        if let Some(old) = windows.remove(&session_id) {
            old.waker.close();
        }
    }

    /// Find an active window session currently bound to canonical `target_id`.
    pub fn find_window_by_target(&self, target_id: &str) -> Option<u64> {
        let windows = self.windows.lock().expect("ExactApp windows lock poisoned");
        windows.iter().find_map(|(&sid, reg)| {
            (!reg.waker.is_closed() && reg.target_id.as_deref() == Some(target_id)).then_some(sid)
        })
    }

    /// Choose from live windows in presentation order. Before the first scene
    /// the host reserves the launch URL, even if the worker has yet to register.
    /// A valid destination without a recipient needs a new rooted window.
    pub fn inbound_window<'a>(
        &self,
        url: &str,
        candidates: impl IntoIterator<Item = (u64, Option<&'a str>)>,
    ) -> Result<Option<u64>, String> {
        use exact_location::WindowPolicy;
        let routes = exact_core_route::Routes::new(self.plan())?;
        let (policy, target) = routes.window_target(url)?;
        if policy == WindowPolicy::New {
            return Ok(None);
        }
        // Resolve the reservations outside the registry lock. Take one
        // snapshot of live targets even if another worker is navigating.
        let current = policy == WindowPolicy::Current;
        let ordered: Vec<_> = candidates
            .into_iter()
            .map(|(id, opening)| {
                let reserved = opening.map(|start| {
                    current
                        || routes
                            .entity_key(start, None, None)
                            .is_ok_and(|key| key == target)
                });
                (id, reserved)
            })
            .collect();
        let windows = self.windows.lock().expect("ExactApp windows lock poisoned");
        Ok(ordered.into_iter().find_map(|(id, reserved)| {
            let registered = windows.get(&id);
            if registered.is_some_and(|reg| reg.waker.is_closed()) {
                return None;
            }
            let matches = reserved.unwrap_or_else(|| {
                registered.is_some_and(|reg| current || reg.target_id == target)
            });
            matches.then_some(id)
        }))
    }

    /// Number of currently registered windows.
    pub fn window_count(&self) -> usize {
        self.windows
            .lock()
            .expect("ExactApp windows lock poisoned")
            .len()
    }

    /// Atomically advance `auth_epoch`, store `fence_url`, and wake all sibling windows
    /// using strict collect-unlock-wake (zero lock nesting, zero callback under lock).
    pub fn broadcast_fence(&self, origin_session: u64, url: String) -> u64 {
        let next_epoch = {
            let mut fence = self.fence.lock().expect("ExactApp fence lock poisoned");
            fence.epoch = fence.epoch.saturating_add(1);
            fence.url = url;
            // Store Release INSIDE fence.lock() so concurrent writers never reorder epochs.
            self.auth_epoch.store(fence.epoch, Ordering::Release);
            fence.epoch
        };
        self.wake_siblings(origin_session);
        next_epoch
    }
}

/// Fenced per-window navigation state restoration snapshot (`LLP 1212.000` D4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NavSnapshot {
    pub schema_version: u32,
    pub plan_route_digest: u64,
    pub auth_epoch: u64,
    pub router: exact_route::Router,
}

impl NavSnapshot {
    /// Stable FNV-1a digest of the plan's route table, presentations, splits, windows, and guards.
    pub fn route_table_digest(plan: &exact_plan::Plan) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut mix = |bytes: &[u8]| {
            for &b in bytes {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        };
        mix(&(plan.routes.len() as u32).to_le_bytes());
        for r in &plan.routes {
            mix(plan.str(r.name).as_bytes());
            mix(&[0xff]);
            mix(plan.str(r.pattern).as_bytes());
            mix(&[0xff, r.tab as u8, r.notfound as u8, r.presentation as u8]);
            mix(&r.parent.map_or(u32::MAX, |p| p.0).to_le_bytes());
        }
        mix(&(plan.route_splits.len() as u32).to_le_bytes());
        for s in &plan.route_splits {
            mix(&s.route.0.to_le_bytes());
            mix(&s.width.to_le_bytes());
            mix(&s.min_width.to_le_bytes());
            mix(&s.min_pane.to_le_bytes());
            mix(&s.max_pane.to_le_bytes());
        }
        mix(&(plan.route_windows.len() as u32).to_le_bytes());
        for w in &plan.route_windows {
            mix(&w.route.0.to_le_bytes());
            mix(&w.policy.to_le_bytes());
        }
        mix(&(plan.route_guards.len() as u32).to_le_bytes());
        for g in &plan.route_guards {
            mix(&g.route.0.to_le_bytes());
            mix(&g.redirect_to.0.to_le_bytes());
            mix(plan.str(g.resources).as_bytes());
            mix(plan.str(g.pending_component).as_bytes());
            mix(&g.hold_slot.map_or(u32::MAX, |s| s.0).to_le_bytes());
        }
        h
    }

    pub fn encode(&self) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        let put_str = |buf: &mut Vec<u8>, s: &str| {
            buf.extend_from_slice(&(s.len() as u32).to_le_bytes());
            buf.extend_from_slice(s.as_bytes());
        };
        out.extend_from_slice(b"EXNV");
        out.extend_from_slice(&self.schema_version.to_le_bytes());
        out.extend_from_slice(&self.plan_route_digest.to_le_bytes());
        out.extend_from_slice(&self.auth_epoch.to_le_bytes());
        put_str(&mut out, &self.router.tab);
        out.extend_from_slice(&self.router.next.to_le_bytes());
        out.extend_from_slice(&(self.router.tabs.len() as u32).to_le_bytes());
        for tab in &self.router.tabs {
            put_str(&mut out, &tab.name);
            out.extend_from_slice(&(tab.stack.len() as u32).to_le_bytes());
            for entry in &tab.stack {
                out.extend_from_slice(&entry.id.to_le_bytes());
                put_str(&mut out, &entry.name);
                put_str(&mut out, &entry.url);
                put_str(&mut out, &entry.tab);
                put_str(&mut out, &entry.fragment);
                out.extend_from_slice(&(entry.params.len() as u32).to_le_bytes());
                for (k, v) in entry.params.iter() {
                    put_str(&mut out, k);
                    put_str(&mut out, v);
                }
            }
        }
        Ok(out)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < 4 || &bytes[..4] != b"EXNV" {
            return Err("invalid nav snapshot magic".into());
        }
        let mut pos = 4usize;
        let take = |pos: &mut usize, n: usize| -> Result<&[u8], String> {
            let end = pos
                .checked_add(n)
                .ok_or_else(|| "nav snapshot overflow".to_string())?;
            if end > bytes.len() {
                return Err("truncated nav snapshot".into());
            }
            let slice = &bytes[*pos..end];
            *pos = end;
            Ok(slice)
        };
        let take_u32 = |pos: &mut usize| -> Result<u32, String> {
            let b = take(pos, 4)?;
            Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        };
        let take_u64 = |pos: &mut usize| -> Result<u64, String> {
            let b = take(pos, 8)?;
            Ok(u64::from_le_bytes([
                b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
            ]))
        };
        let take_str = |pos: &mut usize| -> Result<String, String> {
            let len = take_u32(pos)? as usize;
            let b = take(pos, len)?;
            std::str::from_utf8(b)
                .map(str::to_owned)
                .map_err(|_| "invalid utf-8 in nav snapshot".to_string())
        };
        let schema_version = take_u32(&mut pos)?;
        let plan_route_digest = take_u64(&mut pos)?;
        let auth_epoch = take_u64(&mut pos)?;
        let tab = take_str(&mut pos)?;
        let next = take_u64(&mut pos)?;
        let tab_count = take_u32(&mut pos)? as usize;
        let mut tabs = Vec::with_capacity(tab_count.min(64));
        for _ in 0..tab_count {
            let name = take_str(&mut pos)?;
            let stack_len = take_u32(&mut pos)? as usize;
            let mut stack = Vec::with_capacity(stack_len.min(64));
            for _ in 0..stack_len {
                let id = take_u64(&mut pos)?;
                let ename = take_str(&mut pos)?;
                let url = take_str(&mut pos)?;
                let etab = take_str(&mut pos)?;
                let fragment = take_str(&mut pos)?;
                let param_len = take_u32(&mut pos)? as usize;
                let mut params = exact_route::Params::new();
                for _ in 0..param_len {
                    let k = take_str(&mut pos)?;
                    let v = take_str(&mut pos)?;
                    params.insert(k, v);
                }
                stack.push(exact_route::Entry {
                    id,
                    name: ename,
                    url,
                    tab: etab,
                    params,
                    fragment,
                });
            }
            tabs.push(exact_route::Tab { name, stack });
        }
        if pos != bytes.len() {
            return Err("trailing bytes in nav snapshot".into());
        }
        Ok(Self {
            schema_version,
            plan_route_digest,
            auth_epoch,
            router: exact_route::Router { tab, tabs, next },
        })
    }
}

#[cfg(exact_restoration_state)]
type WindowWrites = Vec<(exact_plan::SlotsId, exact_plan::Value)>;

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32> Drop
    for crate::CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    fn drop(&mut self) {
        #[cfg(all(exact_kept_mutations, not(exact_core_no_std)))]
        self.close_kept();
        if let Some(app) = self.window.app.take() {
            app.unregister_window(self.view.scene.session());
        }
    }
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    crate::CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// Set or clear host-reported container bounds (in points) for a presented modal group
    /// (`modal_group != 0`), laying out that modal route subtree inside its sheet container
    /// without resizing the underlying document viewport (`P1`). Passing `(0.0, 0.0)` clears
    /// the override and restores authored pane sizing.
    pub fn set_modal_container_bounds(
        &mut self,
        modal_group: u32,
        width: f32,
        height: f32,
    ) -> exact_engine_api::Verdict {
        use exact_engine_api::Verdict;
        if !ROUTES || modal_group == 0 {
            return Verdict::Idle;
        }
        let bounds = if width == 0.0 && height == 0.0 {
            None
        } else if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return Verdict::AppRefused;
        } else {
            let Some(c) = exact_core::layout_seam::Constraints::from_points(width, height) else {
                return Verdict::AppRefused;
            };
            if c.width <= 0 || c.height <= 0 {
                return Verdict::AppRefused;
            }
            Some((width, height))
        };
        // Order modal resizes behind earlier posted input (e.g. a queued dismiss) just like
        // `resize_with_sample` (`LLP 1172.005` synchronous-order invariant).
        self.drain();
        self.layout_report(|s| s.set_modal_container_bounds(modal_group, bounds))
    }

    fn layout_report(
        &mut self,
        report: impl FnOnce(
            &mut exact_core_plan::Session<DATA, SELECT>,
        ) -> Result<bool, exact_core::CoreVerdict>,
    ) -> exact_engine_api::Verdict {
        use exact_engine_api::Verdict;
        let Some(session) = &mut self.session else {
            return Verdict::Idle;
        };
        let epoch = session.reader().epoch();
        match report(session) {
            Ok(false) => Verdict::Idle,
            Ok(true) => {
                if epoch != session.reader().epoch() {
                    self.view.status.changed(false);
                    Verdict::Accepted
                } else {
                    Verdict::Idle
                }
            }
            Err(error) => {
                self.explain_measure(exact_core_plan::ActionError::Core(error));
                Verdict::CommitRefused
            }
        }
    }

    /// Set dual-screen foldable posture (`horizontal-viewport-segments: 2`), reprojecting
    /// adaptive `split` columns without mutating `Router` or minting `VisitId`s (`LLP 1212.000` D2).
    /// Thin delegate to [`Self::set_fold_geometry`] with `(0, 0)` hinge normalized to `None`.
    pub fn set_dual_screen(&mut self, dual_screen: bool) {
        self.set_fold_geometry(dual_screen, 0, 0);
    }

    /// Set dual-screen foldable posture and optional vertical hinge bounds in logical px/pt
    /// (`LLP 1212.003` D1, `LLP 1245.000` S1). Thin delegate over [`Self::resize_with_sample`]
    /// resending the last viewport sample with only `fold` updated. Degenerate bounds
    /// (`hinge_w == 0`, `hinge_x == 0`, or out-of-range) leave `separating = false` and
    /// derive symmetric fallback segments so no host ever produces a zero-width column.
    pub fn set_fold_geometry(&mut self, dual_screen: bool, hinge_x: u32, hinge_w: u32) {
        let mut next = self.viewport_sample();
        let mut fold = exact_engine_api::ViewportFold::continuous();
        if dual_screen {
            let x = hinge_x as f32;
            let width = hinge_w as f32;
            let (left, right) = if hinge_w > 0 && hinge_x > 0 && x + width < next.width {
                fold.separating = true;
                fold.hinge_x = x;
                fold.hinge_w = width;
                (x, x + width)
            } else {
                // Without a usable hinge, split stays open with authored column widths.
                let half = (next.width * 0.5).max(0.0);
                (half, half)
            };
            fold.posture = 1;
            fold.cols = 2;
            fold.segment_count = 2;
            fold.segments[0] = exact_engine_api::SegmentRect::new(0.0, 0.0, left, next.height);
            fold.segments[1] =
                exact_engine_api::SegmentRect::new(right, 0.0, next.width - right, next.height);
        }
        next.fold = fold;
        let _ = self.resize_with_sample(next);
    }

    /// A drag names the one-based route, even when the top visit changes. A width of 0 hides the
    /// pane and the largest one shows it.
    pub fn set_split_width(&mut self, route: u32, width: u32) -> exact_engine_api::Verdict {
        use exact_engine_api::Verdict;
        self.drain();
        if exact_route::PANES && matches!(width, 0 | u32::MAX) {
            return self.hide_pane(route, width == 0).unwrap_or(Verdict::Idle);
        }
        let Some((index, width)) = self.drag_width(route, width) else {
            // The turns drained above, or an earlier one, can retire the divider that was dragged.
            let mut splits = self.plan.route_splits.iter();
            return if splits.any(|split| split.route.0 + 1 == route && split.max_pane > 0) {
                Verdict::StaleGeneration
            } else {
                Verdict::AppRefused
            };
        };
        self.layout_report(|s| s.set_split_width(index, width))
    }

    /// Take the choice that the person made with the system's own control.
    fn hide_pane(&mut self, route: u32, hidden: bool) -> Option<exact_engine_api::Verdict> {
        use exact_engine_api::Verdict;
        if !ROUTES {
            return None;
        }
        let mut splits = self.plan.route_splits.iter();
        let row = splits.position(|split| split.route.0 + 1 == route)?;
        let now = self.sample_turn_clock();
        let changed = self.session.as_mut()?.hide_pane(row, hidden, now)?;
        let mut writes = Vec::new();
        let verdict = match changed {
            Ok(slot) => {
                self.append_writes(&[slot], &mut writes);
                let changes = self.project_window(true, false);
                self.apply_changes(changes);
                Verdict::Accepted
            }
            Err(_) => Verdict::CommitRefused,
        };
        self.record(crate::Cause::Open(self.url.clone()), verdict, writes);
        Some(verdict)
    }

    fn drag_width(&self, route: u32, width: u32) -> Option<(usize, u32)> {
        let geom = self.window.split_geometry();
        if geom.dual_screen {
            return None;
        }
        let (routes, _) = self.session.as_ref()?.route()?;
        let (index, spec) =
            routes.splits().iter().enumerate().find(|(_, s)| {
                s.route + 1 == route as usize && s.max_pane > 0 && s.is_open(geom)
            })?;
        let (layout, visits) = self.split_projection()?;
        // The app holds a width that its pane asks for. Another visit to the route can have none.
        let panes = self.session.as_ref()?.split_panes(routes);
        let visit = visits.iter().find(|p| {
            !p.inert
                && p.route == route
                && p.modal_group.is_none()
                && panes.asked(p.visit_id).is_none()
        })?;
        let room = *layout.pane_room.get(visit.column as usize)?;
        (room > 0).then(|| (index, spec.fitted(width, room)))
    }

    /// Compute the settled outlet-local split column rectangles for the current committed
    /// router and viewport/fold geometry (`LLP 1212.003` D1, D3).
    pub fn column_rects(&self) -> Vec<exact_route::ColumnRect> {
        if let Some((layout, _)) = self.split_projection() {
            return layout.columns;
        }
        vec![exact_route::ColumnRect {
            column: 0,
            x_px: 0,
            width_px: self.window.split_geometry().width_px,
            visible: true,
        }]
    }

    fn split_projection(
        &self,
    ) -> Option<(
        exact_route::ActiveSplitLayout,
        Vec<exact_route::ProjectedVisit>,
    )> {
        if !ROUTES || self.plan.route_splits.is_empty() {
            return None;
        }
        let session = self.session.as_ref()?;
        let (routes, value) = session.route()?;
        let router = routes.router(value)?;
        let geom = session.hide_panes(self.window.split_geometry());
        let projected = exact_route::project_stacks_with_presentation_requests(
            &routes.table,
            &router,
            routes.presentations(),
            session.split_panes(routes),
            geom,
            |visit| session.presentation_request(visit),
        );
        let (outlet_x, outlet_w, rtl, has_placeholder) =
            crate::routing::outlet_geometry(session, geom.width_px);
        let active = exact_route::active_split_layout(
            &router,
            &projected,
            session.split_panes(routes),
            geom,
            outlet_x,
            outlet_w,
            rtl,
            has_placeholder,
        );
        Some((active, projected))
    }

    /// Configure the optional origin prefix used when deriving `targetContentIdentifier`
    /// (`ExactWebpageOrigin`, `LLP 1212.000` D3).
    pub fn set_webpage_origin(&mut self, origin: Option<String>) {
        self.window.webpage_origin = origin;
        self.sync_window_target();
    }

    /// Bind the launch name before the root can read its page or start tasks.
    #[cfg(any(exact_host_appkit, not(exact_core_product)))]
    pub fn set_window_name(&mut self, name: String) {
        debug_assert!(self.session.is_none());
        self.host
            .facts
            .get_or_insert_with(Default::default)
            .window_name = Some(name);
    }

    /// Attach this session window to an instance-owned [`ExactApp`] handle (`LLP 1212.000` D1).
    pub fn attach_app(
        &mut self,
        app: Arc<ExactApp>,
        is_primary: bool,
        wake: impl Fn() + Send + Sync + 'static,
    ) {
        if let Some(prev) = self.window.app.take() {
            prev.unregister_window(self.view.scene.session());
        }
        #[cfg(exact_native)]
        self.select_declared_back_guards();
        self.window.seen_auth_epoch = app.auth_epoch();
        self.window.seen_resets = app.resets.load(Ordering::Acquire);
        self.window.is_primary = is_primary;
        let target = self.target_content_identifier();
        app.register_window(self.view.scene.session(), target, wake);
        #[cfg(any(not(exact_core_product), exact_shared_settings))]
        self.share_root_settings(app.clone());
        self.window.app = Some(app);
    }

    /// Drain commit-scoped outbound [`exact_engine_api::WindowIntent`]s (`LLP 1212.000` D3).
    pub fn take_window_intents(&mut self) -> Vec<exact_engine_api::WindowIntent> {
        self.sync_auth_fence();
        core::mem::take(&mut self.window.intents)
    }

    /// Pop the next commit-scoped outbound [`exact_engine_api::WindowIntent`] in FIFO order.
    pub fn pop_window_intent(&mut self) -> Option<exact_engine_api::WindowIntent> {
        self.sync_auth_fence();
        let intents = &mut self.window.intents;
        (!intents.is_empty()).then(|| intents.remove(0))
    }

    /// A manually configured origin publishes all routes until the first declaration.
    pub fn allows_handoff(&self) -> bool {
        if self.plan.route_handoffs.is_empty() {
            return true;
        }
        let Some((routes, value)) = self.session.as_ref().and_then(|s| s.route()) else {
            return false;
        };
        let Some(name) = routes.top_name(value) else {
            return false;
        };
        self.plan.route_handoffs.iter().any(|row| {
            row.enabled && self.plan.str(self.plan.routes[row.route.0 as usize].name) == name
        })
    }

    /// Compute canonical `targetContentIdentifier` for the currently committed URL
    /// (`LLP 1212.000` D3).
    pub fn target_content_identifier(&self) -> Option<String> {
        self.window_target_id(None)
    }

    /// Match a live destination under the same reuse override as the opening request.
    pub fn window_target_id(&self, reuse: Option<bool>) -> Option<String> {
        if !ROUTES || self.url.is_empty() {
            return None;
        }
        let (routes, _) = self.session.as_ref()?.route()?;
        routes
            .entity_key(&self.url, reuse, self.window.webpage_origin.as_deref())
            .ok()
            .flatten()
    }

    pub(crate) fn sync_window_target(&self) {
        if let Some(app) = &self.window.app {
            app.update_window_target(self.view.scene.session(), self.target_content_identifier());
        }
    }

    /// Keep the acknowledged batch here until JNI takes it. A dialog handler
    /// can sign out after acknowledgement even in a window without an app.
    #[cfg(exact_android_open_url)]
    pub fn android_launches(&mut self) -> &mut Vec<String> {
        &mut self.window.android_launches
    }

    pub(super) fn discard_window_launches(&mut self) {
        use exact_core_plan::{host_facts::NATIVE_SHARE, ANDROID_URL_BRIDGE, HOST_COMMANDS};
        fn keep<I, T, F>(command: &crate::HostCommand<I, T, F>) -> bool {
            use crate::HostCommand::{OpenUrl, Share};
            #[cfg(exact_show_file)]
            if matches!(command, crate::HostCommand::ShowFile(_)) {
                return false;
            }
            #[cfg(any(not(exact_core_product), exact_share_results))]
            if matches!(command, crate::HostCommand::ShareTicket(_)) {
                return false;
            }
            !matches!(command, OpenUrl(_)) && !(NATIVE_SHARE && matches!(command, Share(_)))
        }
        if const { SELECT & HOST_COMMANDS == 0 || !(ANDROID_URL_BRIDGE || NATIVE_SHARE) } {
            return;
        }
        #[cfg(any(not(exact_core_product), exact_share_results))]
        if DATA && NATIVE_SHARE {
            // A reset can precede the command drain. Retiring the head of a queue
            // can release another share from the same login.
            loop {
                self.collect_share_sends(None);
                let shares: Vec<_> = self
                    .window
                    .command_calls
                    .extract_if(.., |(source, _)| *source == exact_plan::SHARE_SEND)
                    .collect();
                if shares.is_empty() {
                    break;
                }
                for (_, capability) in shares {
                    self.land_reply(&capability, None, None, true);
                }
            }
        }
        let window = &mut self.window;
        window.pending_host_commands.retain(keep);
        window.resolved_host_commands.retain(keep);
        if let Some((_, commands)) = &mut window.in_flight_host_commands {
            commands.retain(keep);
        }
        #[cfg(exact_android_open_url)]
        window.android_launches.clear();
    }

    pub(crate) fn broadcast_auth_fence_if_attached(&mut self) {
        if let Some(app) = &self.window.app {
            let next = app.broadcast_fence(self.view.scene.session(), self.url.clone());
            self.window.seen_auth_epoch = next;
        }
        #[cfg(exact_restoration_state)]
        self.reset_window_values();
    }

    /// The product links sibling retirement only for guarded apps with mutations.
    pub const FENCED_SENDS: bool = cfg!(exact_fenced_sends);

    /// Synchronize this window with `ExactApp.auth_epoch` before dequeuing any pre-fence
    /// input or landing any async reply (`LLP 1212.000` D4, P14). Returns `true` if a
    /// sibling auth-fence was applied.
    pub fn sync_auth_fence(&mut self) -> bool {
        let (remaining, handlers) = self.apply_sibling_fence().unzip();
        #[cfg(any(not(exact_core_product), exact_shared_settings))]
        self.adopt_saved_settings();
        // Its requests read the settings of the next person.
        self.hear_reset(remaining);
        #[cfg(exact_fenced_sends)]
        if let Some(rows) = handlers.as_ref() {
            if let Some(result) = self.session.as_mut().and_then(|s| s.settle_fenced_sends()) {
                self.record_root_state(result);
            }
            for &row in rows {
                if let Some(result) = self.session.as_mut().and_then(|s| s.step_fenced_send(row)) {
                    self.record_root_state(result);
                }
            }
        }
        #[cfg(all(exact_kept_mutations, not(exact_core_no_std)))]
        self.poll_kept();
        handlers.is_some()
    }

    /// Whether shared settings or kept operations changed outside an input.
    /// A host asks on each wake after [`Self::sync_auth_fence`] and draws when true.
    pub fn take_adopted_settings(&mut self) -> bool {
        #[cfg(all(exact_kept_mutations, not(exact_core_no_std)))]
        let kept = core::mem::take(&mut self.kept_mutations.adopted);
        #[cfg(not(all(exact_kept_mutations, not(exact_core_no_std))))]
        let kept = false;
        #[cfg(any(not(exact_core_product), exact_shared_settings))]
        if let Some(shared) = &self.shared_settings {
            return shared
                .adopted
                .swap(false, core::sync::atomic::Ordering::Relaxed)
                || kept;
        }
        kept
    }

    /// Another window called `reset`. This window's answers are from before it.
    fn hear_reset(&mut self, remaining: Option<Vec<usize>>) {
        let app = self.window.app.as_ref();
        let resets = app.map_or(0, |app| app.resets.load(Ordering::Acquire));
        if resets != self.window.seen_resets {
            self.window.seen_resets = resets;
            self.drop_kept();
            if let Some(session) = &mut self.session {
                let settled = session.end_kept(remaining);
                self.record_root_state(settled);
            }
            #[cfg(any(not(exact_core_product), exact_shared_settings))]
            if let Some(shared) = &self.shared_settings {
                shared.adopted.store(true, Ordering::Relaxed);
            }
        }
    }

    fn apply_sibling_fence(&mut self) -> Option<(Vec<usize>, Vec<usize>)> {
        let app = self.window.app.as_ref()?;
        if app.auth_epoch() == self.window.seen_auth_epoch {
            return None;
        }
        let (epoch, fence_url) = app.fence_snapshot();
        if epoch == self.window.seen_auth_epoch {
            return None;
        }
        #[cfg(exact_fenced_sends)]
        let handlers = self
            .session
            .as_mut()
            .map_or_else(Vec::new, |s| s.fence_sends());
        #[cfg(not(exact_fenced_sends))]
        let handlers = Vec::new();
        self.window.seen_auth_epoch = epoch;
        #[cfg(not(exact_core_no_std))]
        self.calls.clear_decoder();
        #[cfg(exact_live_streams)]
        self.calls.live.reset();
        #[cfg(exact_fenced_sends)]
        #[cfg(any(not(exact_core_product), exact_text_ranges, exact_share_results))]
        self.window.command_calls.clear();
        #[cfg(all(exact_fenced_sends, any(not(exact_core_product), exact_text_ranges)))]
        {
            fn keep<I, T, F>(cmd: &crate::HostCommand<I, T, F>) -> bool {
                !matches!(cmd, crate::HostCommand::CommitRange(_))
            }
            let window = &mut self.window;
            window.pending_host_commands.retain(keep);
            window.resolved_host_commands.retain(keep);
            if let Some((_, commands)) = &mut window.in_flight_host_commands {
                commands.retain(keep);
            }
        }
        #[cfg(all(exact_fenced_sends, exact_activities))]
        self.window.activity_sends.clear();
        #[cfg(all(exact_fenced_sends, any(exact_world_models, exact_world_motion)))]
        self.window
            .surface_messages
            .retain(|command| matches!(command, crate::data::SurfaceCommand::Post(_)));
        #[cfg(exact_restoration_state)]
        self.reset_window_values();
        self.discard_window_launches();
        if let Some(session) = &mut self.session {
            session.discard_launches();
        }
        // Drop all pre-fence queued inputs and rotate async reply authority (`P14`).
        // `self.view.generation` stays bound to `self.view.scene`'s immutable consumer generation;
        // `apply_local_fence_reset` mints disjoint VisitIds and fresh mounted node ids.
        self.queue.clear();
        #[cfg(all(exact_native, exact_access_focus))]
        {
            self.receiver.access_focus = Default::default();
        }
        #[cfg(all(exact_native, exact_canvas_pans))]
        {
            self.receiver.pan = None;
        }
        #[cfg(exact_back_fence_active)]
        self.back_fences.1.clear();
        #[cfg(exact_dispatch_receipt)]
        {
            self.receiver.dispatched = exact_engine_api::Verdict::Idle;
        }
        if let Some(reply_epoch) = self.reply_epoch.as_mut() {
            reply_epoch.rotate();
        }
        // Reject any stale pre-fence queued WindowIntents.
        self.window.intents.retain(|intent| match intent {
            exact_engine_api::WindowIntent::Open { issued_epoch, .. }
            | exact_engine_api::WindowIntent::Close { issued_epoch, .. } => *issued_epoch >= epoch,
        });
        let remaining = self
            .session
            .as_ref()
            .map_or_else(Vec::new, |s| s.resources_to_restart(true));
        if ROUTES && self.session.is_some() {
            let _ = self.apply_local_fence_reset(&fence_url);
        }
        if !self.window.is_primary && !self.plan.route_guards.is_empty() {
            self.window
                .intents
                .push(exact_engine_api::WindowIntent::Close {
                    force: true,
                    issued_epoch: epoch,
                });
        }
        Some((remaining, handlers))
    }

    /// Last `ExactApp.auth_epoch` observed by this window (`0` when single-window or before any fence).
    pub fn seen_auth_epoch(&self) -> u64 {
        self.window.seen_auth_epoch
    }

    /// A reset is local unless the app broadcasts an authentication fence.
    #[cfg(all(
        not(exact_core_no_std),
        any(exact_data_actor, exact_app_library, not(exact_core_product))
    ))]
    pub fn navigation_epoch(&self) -> u64 {
        #[cfg(any(exact_data_actor, not(exact_core_product)))]
        let local = self.window.navigation_epoch;
        #[cfg(not(any(exact_data_actor, not(exact_core_product))))]
        let local = 0;
        local + self.window.app.as_ref().map_or(0, |app| app.auth_epoch())
    }

    fn snapshot_epoch(&self) -> u64 {
        let app = self.window.app.as_deref();
        app.map_or(self.window.seen_auth_epoch, ExactApp::auth_epoch)
    }

    // Epochs count fences within one app instance. Until its first fence, a new app
    // can reopen a window saved at any epoch without advancing its own counter.
    fn accepts_snapshot_epoch(&self, saved: u64) -> bool {
        let current = self.snapshot_epoch();
        current == 0 || current == saved
    }

    /// A local collection seals HTTP headers without opening an account partition.
    #[cfg(not(exact_core_product))]
    pub fn use_local_header_seal(&mut self) {
        #[cfg(exact_restoration_state)]
        if self.plan.has_restoration_state() {
            self.kept
                .get_or_insert_with(Default::default)
                .local_header_seal = true;
        }
    }

    /// What a window record must match besides its epoch. `None` while no account is known.
    #[cfg(exact_restoration_state)]
    fn window_scope(&self) -> Result<Option<String>, String> {
        let session = self.session.as_ref().ok_or("window is closed")?;
        let mut scope = format!(
            "{} {} ",
            NavSnapshot::route_table_digest(&self.plan),
            exact_plan_observe::state_schema(&self.plan)?
        );
        let account = self.kept.as_ref().and_then(|s| {
            let named = s.window_account.as_deref();
            named.or(s.image.account_key.as_deref())
        });
        if let Some(key) = account {
            exact_plan_observe::quote_json(key, &mut scope);
        } else if (session.account_seal().is_some()
            && !self
                .kept
                .as_ref()
                .is_some_and(|store| store.local_header_seal))
            || (self.plan.sources.iter())
                .any(|r| exact_plan::is_account_source(self.plan.str(r.name)))
        {
            return Ok(None);
        } else {
            scope.push('-');
        }
        scope.push('\n');
        Ok(Some(scope))
    }

    /// The `restore` values of this window and what they belong to. An app with an account has some
    /// while somebody is signed in, or while those it launched with still wait for their account.
    #[cfg(exact_restoration_state)]
    pub fn window_record(&self) -> Option<String> {
        match self.window_scope().ok()? {
            Some(scope) => Some(scope + &self.window_values()?),
            None => self.kept.as_ref()?.waiting_window.clone(),
        }
    }

    /// Stage the record until the page and all its guards have passed validation.
    #[cfg(exact_restoration_state)]
    fn read_window_record<'a>(
        &self,
        record: &'a str,
    ) -> Result<(WindowWrites, Option<&'a str>), String> {
        if !self.plan.has_restoration_state() {
            return Err("window state does not apply to this launch".into());
        }
        if let Some(scope) = self.window_scope()? {
            let writes = self.read_window_values(&scope, record);
            return Ok((writes.ok_or("invalid window state or stale schema")?, None));
        }
        Ok((Vec::new(), Some(record)))
    }

    #[cfg(exact_restoration_state)]
    fn wait_for_window_account(&mut self, record: &str) {
        self.kept
            .get_or_insert_with(Default::default)
            .waiting_window = Some(record.to_owned());
    }

    /// Restore the values of a [`Self::window_record`] of any length and leave the page alone.
    #[cfg(all(exact_restoration_state, not(exact_core_product)))]
    pub fn restore_window_record(&mut self, record: &str) -> Result<(), String> {
        self.apply_window_record(record)
    }

    #[cfg(exact_restoration_state)]
    fn apply_window_record(&mut self, record: &str) -> Result<(), String> {
        let (writes, waiting) = self.read_window_record(record)?;
        self.apply_window_values(writes)?;
        if let Some(record) = waiting {
            self.wait_for_window_account(record);
        }
        Ok(())
    }

    /// Name who is signed in, or nobody with `""`, on a host that learns it after the window
    /// opened. A change of account ends the `restore` values of the one before. A returning
    /// window's record is applied when its account signs in, and dropped when another does.
    #[cfg(exact_restoration_state)]
    pub fn set_window_account(&mut self, account: &str) {
        if !self.plan.has_restoration_state() {
            return;
        }
        let store = self.kept.get_or_insert_with(Default::default);
        if store.window_account.as_deref().unwrap_or_default() == account {
            return;
        }
        store.window_account = (!account.is_empty()).then(|| account.to_owned());
        let mut writes = store.window_defaults.clone();
        let mut choices = Vec::new();
        if !account.is_empty() {
            let waiting = store.waiting_window.take();
            let scope = self.window_scope().ok().flatten();
            let restored = waiting
                .zip(scope)
                .and_then(|(record, scope)| self.read_window_values(&scope, &record));
            // A state that the record leaves out must not keep the value from before the sign-in.
            for (id, value) in restored.into_iter().flatten() {
                writes.retain(|(slot, _)| *slot != id);
                writes.push((id, value));
                choices.push(id);
            }
        }
        if let Err(_refused) = self.settle_window_values(writes, &choices) {
            // The values before are still in place, so this account must not save them.
            self.kept.as_mut().expect("window defaults").window_account = None;
        }
    }

    #[cfg(exact_restoration_state)]
    fn window_values(&self) -> Option<String> {
        let session = self.session.as_ref()?;
        let mut text = String::new();
        for row in &self.plan.restoration_state {
            let slot = self.plan.slot(row.slot);
            // An empty line leaves this slot at the next launch's default.
            #[cfg(any(not(exact_core_product), exact_forget))]
            if !session.window_choice(row.slot) {
                text.push('\n');
                continue;
            }
            text.push_str(self.plan.str(slot.name));
            text.push('=');
            exact_plan_observe::encode(session.slot(row.slot)?, &mut text);
            text.push('\n');
        }
        Some(text)
    }

    /// The values of a record with the routes and account of `scope`. If its root states differ,
    /// each value returns to the state that still has its name and accepts it.
    #[cfg(exact_restoration_state)]
    fn read_window_values(&self, scope: &str, record: &str) -> Option<WindowWrites> {
        let (saved, text) = record.split_once('\n')?;
        let (routes, rest) = saved.split_once(' ')?;
        let (schema, account) = rest.split_once(' ')?;
        let (expected_routes, rest) = scope.strip_suffix('\n')?.split_once(' ')?;
        let (expected_schema, expected_account) = rest.split_once(' ')?;
        if routes != expected_routes
            || account != expected_account
            || schema.len() != expected_schema.len()
            || !schema.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return None;
        }
        let states = self.plan.restoration_state.iter();
        let slots: Vec<_> = states.map(|row| row.slot).collect();
        let same_states = schema == expected_schema;
        exact_plan_observe::restore_window_values(&self.plan, &slots, text, same_states)
    }

    #[cfg(exact_restoration_state)]
    pub(super) fn remember_window_defaults(&mut self) {
        if !self.plan.has_restoration_state() {
            return;
        }
        let session = self.session.as_ref().expect("open window");
        let store = self.kept.get_or_insert_with(Default::default);
        store.window_defaults = self
            .plan
            .restoration_state
            .iter()
            .map(|row| {
                (
                    row.slot,
                    session.slot(row.slot).expect("root state").clone(),
                )
            })
            .collect();
    }

    #[cfg(exact_restoration_state)]
    pub(super) fn reset_window_values(&mut self) {
        if let Some(store) = self.kept.as_mut().filter(|s| !s.window_defaults.is_empty()) {
            store.waiting_window = None;
            if self.window.app.is_none() {
                self.window.seen_auth_epoch += 1;
            }
            let defaults = store.window_defaults.clone();
            // A refused turn leaves the values and their choices.
            let _ = self.settle_window_values(defaults, &[]);
        }
    }

    /// Zero means the returning visit has no pending restoration lookup.
    pub fn restoration_ticket(&self) -> u64 {
        let Some(session) = self.session.as_ref() else {
            return 0;
        };
        exact_core_plan::native_tables::restoration_resources(&self.plan)
            .find_map(|index| match session.restoration_lookup(index)? {
                (_, exact_core_plan::VisitLookup::Pending(cap)) => Some(cap.ticket()),
                _ => None,
            })
            .unwrap_or(0)
    }

    /// Export a fenced per-window [`NavSnapshot`] for OS window state restoration (`LLP 1212.000` D4).
    pub fn export_nav_snapshot(&self) -> Option<Vec<u8>> {
        #[cfg(exact_restoration_state)]
        if self.plan.has_restoration_state() {
            if self.window.seen_auth_epoch != self.snapshot_epoch() {
                return None;
            }
            // Without an account only the page can return.
            let Some(record) = self.window_record() else {
                return self.route_snapshot();
            };
            let text = format!("EXWS1 {} {record}", self.window.seen_auth_epoch);
            if text.len() > exact_plan::WINDOW_STATE_LIMIT {
                #[cfg(all(exact_host_appkit, not(exact_core_no_std)))]
                eprintln!("Exact omitted the window state because it exceeds 16 KiB.");
                return self.route_snapshot();
            }
            let mut bytes = text.into_bytes();
            bytes.push(0);
            if self.plan.router.is_some() {
                bytes.extend(self.route_snapshot()?);
            }
            return Some(bytes);
        }
        self.route_snapshot()
    }

    fn route_snapshot(&self) -> Option<Vec<u8>> {
        let (routes, value) = ROUTES.then(|| self.session.as_ref()?.route())??;
        let router = routes.router(value)?;
        let snap = NavSnapshot {
            schema_version: NAV_SNAPSHOT_SCHEMA,
            plan_route_digest: NavSnapshot::route_table_digest(&self.plan),
            auth_epoch: self.snapshot_epoch(),
            router,
        };
        snap.encode().ok()
    }

    #[cfg(exact_restoration_state)]
    fn apply_window_values(&mut self, writes: WindowWrites) -> Result<(), String> {
        let choices: Vec<_> = writes.iter().map(|(id, _)| *id).collect();
        self.settle_window_values(writes, &choices)
    }

    /// Settle `writes`, and let the window's next record name the values in `_choices` only.
    #[cfg(exact_restoration_state)]
    fn settle_window_values(
        &mut self,
        writes: WindowWrites,
        _choices: &[exact_plan::SlotsId],
    ) -> Result<(), String> {
        match self.settle_root_state(writes) {
            exact_engine_api::Verdict::Accepted | exact_engine_api::Verdict::Idle => {
                #[cfg(any(not(exact_core_product), exact_forget))]
                self.session
                    .as_mut()
                    .unwrap()
                    .replace_window_choices(_choices);
                Ok(())
            }
            verdict => Err(format!("window restore refused: {verdict:?}")),
        }
    }

    /// A snapshot without a competing launch destination.
    pub fn restore_nav_snapshot(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.restore_window_at_launch(bytes, None)
    }

    /// The host distinguishes an incoming link (even to the first page) from its start URL.
    /// Validate the window record and all retained tabs before settling any write.
    pub fn restore_window_at_launch(
        &mut self,
        bytes: &[u8],
        destination: Option<&str>,
    ) -> Result<(), String> {
        if destination.is_some() {
            return Err("explicit launch destination takes precedence".into());
        }
        self.sync_auth_fence();
        #[cfg(exact_restoration_state)]
        let (bytes, window) = if let Some(bytes) = bytes.strip_prefix(b"EXWS1 ") {
            let mut parts = bytes.splitn(2, |b| *b == 0);
            let text = std::str::from_utf8(parts.next().unwrap()).map_err(|e| e.to_string())?;
            let nav = parts.next().ok_or("missing window record boundary")?;
            if self.plan.router.is_some() == nav.is_empty() {
                return Err("missing or unexpected navigation".into());
            }
            if text.len() > exact_plan::WINDOW_STATE_LIMIT {
                return Err("window state exceeds 16 KiB".into());
            }
            let (epoch, record) = text.split_once(' ').ok_or("missing window epoch")?;
            let epoch: u64 = epoch.parse().map_err(|_| "invalid window epoch")?;
            if self.plan.router.is_none() {
                if !self.accepts_snapshot_epoch(epoch) {
                    return Err("stale window epoch".into());
                }
                return self.apply_window_record(record);
            }
            (nav, Some((epoch, record)))
        } else {
            (bytes, None)
        };
        if !ROUTES {
            return Err("plan has no routes".into());
        }
        let snap = NavSnapshot::decode(bytes)?;
        if snap.schema_version != NAV_SNAPSHOT_SCHEMA {
            return Err(format!(
                "unsupported nav snapshot schema {}",
                snap.schema_version
            ));
        }
        if snap.plan_route_digest != NavSnapshot::route_table_digest(&self.plan) {
            return Err("nav snapshot route table digest mismatch".into());
        }
        if !self.accepts_snapshot_epoch(snap.auth_epoch) {
            return Err("nav snapshot auth_epoch mismatch".into());
        }
        #[cfg(exact_restoration_state)]
        let (mut writes, waiting) = match window {
            Some((epoch, record)) if epoch == snap.auth_epoch => self.read_window_record(record)?,
            Some(_) => return Err("window and navigation epochs differ".into()),
            None => (Vec::new(), None),
        };
        let session = self.session.as_mut().ok_or("session is not open")?;
        let (routes, _) = session.route().ok_or("missing session route table")?;
        exact_route::validate_restored(&routes.table, &snap.router).map_err(|e| e.to_string())?;
        let hold = match session.check_guards_all_tabs(&snap.router) {
            exact_core_plan::TabGuardVerdict::Allow => false,
            exact_core_plan::TabGuardVerdict::Hold => true,
            exact_core_plan::TabGuardVerdict::Redirect => {
                return Err("nav snapshot rejected by route_guards".into());
            }
        };
        // With no changed values the router still has to settle a held guard.
        #[cfg(exact_restoration_state)]
        if writes
            .iter()
            .any(|(slot, value)| session.slot(*slot) != Some(value))
        {
            let (routes, _) = session.route().ok_or("missing router")?;
            writes.push((self.plan.router.unwrap(), routes.value(&snap.router)));
            return self.apply_window_values(writes);
        }
        let verdict = self.apply_restored_router(snap.router, hold);
        if verdict != exact_engine_api::Verdict::Accepted {
            return Err(format!("failed to apply restored router: {verdict:?}"));
        }
        #[cfg(exact_restoration_state)]
        if let Some(record) = waiting {
            self.wait_for_window_account(record);
        }
        #[cfg(all(exact_restoration_state, any(not(exact_core_product), exact_forget)))]
        if self.plan.has_restoration_state() {
            // The restored values already match, but a chosen default must survive export.
            let choices: Vec<_> = writes.iter().map(|(id, _)| *id).collect();
            self.session
                .as_mut()
                .unwrap()
                .replace_window_choices(&choices);
        }
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn sibling_login_finishes_a_refused_queue_before_an_overdue_timer() {
    use exact_engine_api::{Calls, Deadlines, Engine, Event, Verdict};
    let plan = contract::compile(
        r#"component App:
  state ticks = 0
  mutation saved as shape number queue
    on failed(e):
      ticks = range(ticks + 0.5).length
  task timer mount:
    after(10, tick)
  action tick:
    ticks = ticks + 1
  action save:
    send saved = saveOne()
  view:
    button "Save" press=save testId="save"
"#,
    )
    .unwrap();
    let mut host = crate::kept_tests::booted(&plan);
    let app = ExactApp::new(plan);
    let node = host.node("save");
    let engine = &mut host.engine;
    engine.attach_app(app.clone(), true, || {});
    for _ in 0..2 {
        engine.post(Event::Press { node });
        assert_eq!(engine.run(), Verdict::Accepted);
    }
    assert_eq!(engine.take_calls().len(), 1);
    engine.session.as_mut().unwrap().advance(20.).unwrap();
    engine.live_clock(Box::new(|| 20.));
    app.broadcast_fence(99, "/".into());
    assert!(engine.sync_auth_fence());
    assert_eq!(
        engine.slot_by_name("ticks"),
        Some(&exact_plan::Value::Number(0.))
    );
    engine.post(Event::Press { node });
    assert_eq!(engine.run(), Verdict::Accepted);
    assert_eq!(engine.take_calls().len(), 1);
    engine.post(Event::Clock { by_ms: None });
    engine.run();
    assert_eq!(
        engine.slot_by_name("ticks"),
        Some(&exact_plan::Value::Number(1.))
    );
}

#[cfg(test)]
#[test]
fn sibling_login_runs_the_armed_completion_then_failures_in_acceptance_order() {
    use exact_engine_api::{Calls, Engine, Event, Verdict};
    let plan = contract::compile(
        r#"component App:
  state log = ""
  mutation a as shape number queue then done
    on failed(e):
      log = log + "a"
  mutation b as shape number queue
    on failed(e):
      log = log + "b"
  action done:
    log = log + "+"
  action save:
    send a = saveOne()
    send b = saveOne()
    send a = saveOne()
    send b = saveOne()
  view:
    button "Save" press=save testId="save"
"#,
    )
    .unwrap();
    let mut host = crate::kept_tests::booted(&plan);
    let app = ExactApp::new(plan);
    let node = host.node("save");
    let engine = &mut host.engine;
    engine.attach_app(app.clone(), true, || {});
    engine.post(Event::Press { node });
    assert_eq!(engine.run(), Verdict::Accepted);
    let session = engine.session.as_mut().unwrap();
    let calls = session.take_calls();
    assert_eq!(calls.len(), 2);
    session
        .settle_answer(calls[0].capability, Some(exact_plan::Value::Number(1.)))
        .unwrap();
    app.broadcast_fence(99, "/".into());
    assert!(engine.sync_auth_fence());
    assert_eq!(
        engine.slot_by_name("log"),
        Some(&exact_plan::Value::str("+bab"))
    );
    assert!(engine.take_calls().is_empty());
}
