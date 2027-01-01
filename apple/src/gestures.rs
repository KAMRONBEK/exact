//! Opt-in session-scoped Apple gesture bridge (`LLP 1215.002` D2, P9, P12).
//!
//! Compiled only when `exact-apple-session` enables feature `gestures`; default
//! builds (including `Hello`) never link `exact-motion` and add 0 bytes.

use crate::{let_or_return, return_if};
use core::ffi::c_void;
use exact_motion::gesture::program::SwipeHaptic;
use exact_motion::gesture::reorder::{GripActivation, ReorderAxis, ReorderViewport};
use exact_motion::gesture::{
    observe_style, EdgeDistances, GestureCommit, GestureCommitKind, GestureDsl, GestureEventKind,
    GestureId, GestureProgramEvent, GestureRuntime, HapticCue, HapticKind, PlatformFeel,
    PointerPhase, PointerSample, PressClaim, ProgramId, ReorderHandleDesc, ReorderListDesc,
    ReorderPhase, ReorderSlot, ReorderStepAction, ScrollAxes,
};
use exact_motion::{Engine, Property, Value};

// Trackpads play only explicitly requested swipe cues.
const SWIPE_DEFAULT: SwipeHaptic = if cfg!(target_os = "macos") {
    SwipeHaptic::None
} else {
    SwipeHaptic::Outward
};

// Wire order shared by style observation, registration and display samples.
const CHANNELS: [Property; 5] = [
    Property::Translate,
    Property::Scale,
    Property::Rotate,
    Property::Opacity,
    Property::Height,
];

/// Scroll arbitration bitmask returned to UIKit's `UIGestureRecognizerDelegate`.
pub const SCROLL_ALLOW_SIMULTANEOUS: u32 = 1 << 0;
/// Bit indicating the recognizer should require the ancestor `UIScrollView`'s pan to fail.
pub const SCROLL_REQUIRE_FAILURE: u32 = 1 << 1;
/// Bit indicating the recognizer should block ancestor scroll interception.
pub const SCROLL_BLOCK_INTERCEPT: u32 = 1 << 2;

/// State code returned to `ExactGestureBridge` (`UIGestureRecognizer.state`).
pub const BRIDGE_STATE_POSSIBLE: u32 = 0;
/// Recognizer entered `Began`.
pub const BRIDGE_STATE_BEGAN: u32 = 1;
/// Recognizer emitted `Changed`.
pub const BRIDGE_STATE_CHANGED: u32 = 2;
/// Recognizer terminated cleanly (`Ended`).
pub const BRIDGE_STATE_ENDED: u32 = 3;
/// Recognizer terminated via `Cancelled`.
pub const BRIDGE_STATE_CANCELLED: u32 = 4;

/// Set beside a state code when the drag takes the press under it.
pub const BRIDGE_TAKES_PRESS: u32 = 1 << 3;

/// Session-owned Apple gesture runtime and motion engine (zero global mutable state, `P12`).
pub struct AppleGestureSession {
    engine: Engine,
    runtime: GestureRuntime,
    last_events: Vec<GestureProgramEvent>,
    press: PressClaim,
    pending_haptics: Vec<HapticCue>,
    pending_commits: Vec<GestureCommit>,
}

impl Default for AppleGestureSession {
    fn default() -> Self {
        Self::new()
    }
}

impl AppleGestureSession {
    /// Creates an empty session-scoped gesture bridge configured with iOS feel defaults.
    pub fn new() -> Self {
        let mut runtime = GestureRuntime::new();
        runtime.set_platform_feel(PlatformFeel::ios());
        Self {
            engine: Engine::new(),
            runtime,
            last_events: Vec::new(),
            press: PressClaim::default(),
            pending_haptics: Vec::new(),
            pending_commits: Vec::new(),
        }
    }

    /// Seeds or updates a node's observed property value in this session's `Engine`.
    pub fn observe(&mut self, node: u64, property: Property, value: Value, time_s: f64) -> bool {
        observe_style(&mut self.engine, node, property, value, time_s)
    }

    /// Registers a validated Contract `gesture="..."` DSL declaration on `node`,
    /// seeding unobserved transform/opacity slots and a default critically-damped
    /// iOS spring so UIKit views animate immediately out of the box.
    pub fn register_dsl(&mut self, node: u64, dsl: &str) -> Result<Vec<ProgramId>, String> {
        self.register_with_clauses(node, dsl).map(|(ids, _)| ids)
    }

    fn register_with_clauses(
        &mut self,
        node: u64,
        dsl: &str,
    ) -> Result<(Vec<ProgramId>, GestureDsl), String> {
        self.runtime
            .register_host_with_default(&mut self.engine, node, dsl, SWIPE_DEFAULT)
            .map_err(|e| e.to_string())
    }

    /// Advances the session's `Engine` to `now_s` and samples `[tx, ty, scale, rotate_deg, opacity, height]`
    /// (`height` is `NaN` unless `node` runs a `Property::Height` program), returning `true` while active.
    pub fn sample_transform(&mut self, node: u64, now_s: f64) -> ([f64; 6], bool) {
        let t = now_s.max(self.engine.now());
        let _ = self.engine.advance(t);
        let _ = self.engine.frame();
        let [tr, sc, rot, op, h] = CHANNELS.map(|prop| {
            if prop == Property::Height && !self.runtime.has_height_program(node) {
                return Value::scalar(f64::NAN);
            }
            self.engine
                .value(node, prop)
                .or_else(|| prop.identity())
                .unwrap_or(Value::scalar(f64::NAN))
        });
        let active = self.engine.settle_time().is_some()
            || Property::ALL.iter().any(|p| self.engine.is_held(node, *p));
        ([tr.x, tr.y, sc.x, rot.x, op.x, h.x], active)
    }

    /// Unregisters a gesture program, cancelling any active hold cleanly.
    pub fn remove(&mut self, id: ProgramId) {
        let evs = self.runtime.unregister(id, &mut self.engine);
        self.record_events(evs);
    }

    /// Queries native `UIGestureRecognizerDelegate` scroll arbitration bitmask for `(gesture_id, scroller_axes)`.
    pub fn scroll_arbitration(&self, gesture_id: GestureId, scroller_axes: ScrollAxes) -> u32 {
        let arena = self.runtime.arena();
        let_or_return!(Some(d) = arena.scroll_arbitration(gesture_id, scroller_axes) => 0);
        u32::from(d.allow_simultaneous) * SCROLL_ALLOW_SIMULTANEOUS
            | u32::from(d.require_scroll_failure) * SCROLL_REQUIRE_FAILURE
            | u32::from(d.block_scroll_intercept) * SCROLL_BLOCK_INTERCEPT
    }

    /// Steps one UIKit touch sample through `GestureRuntime` and returns the highest lifecycle state code.
    pub fn step_pointer(
        &mut self,
        sample: PointerSample,
        hit_chain: &[u64],
    ) -> Result<u32, String> {
        let evs = self
            .runtime
            .step_host(sample, hit_chain, &mut self.engine)
            .map_err(|e| e.to_string())?;
        Ok(self.record_events(evs))
    }

    /// Advances active recognizer deadlines to `now_s`.
    pub fn advance(&mut self, now_s: f64) -> Result<u32, String> {
        let evs = self
            .runtime
            .advance(now_s, &mut self.engine)
            .map_err(|e| e.to_string())?;
        Ok(self.record_events(evs))
    }

    /// Earliest active deadline in seconds (`None` when idle).
    pub fn next_deadline(&self) -> Option<f64> {
        self.runtime.next_deadline()
    }

    /// Detaches all gesture programs on `node`.
    pub fn detach_node(&mut self, node: u64) {
        self.unregister(node, false);
    }

    fn unregister(&mut self, node: u64, replacing: bool) {
        let evs = self
            .runtime
            .unregister_host(&mut self.engine, node, replacing);
        // UIKit may already have cancelled the owning touch before removing its bridge.
        self.pending_commits.retain(|commit| {
            commit.node != node
                || matches!(&commit.kind, GestureCommitKind::Pinch(p) if p.parts().1)
        });
        self.pending_haptics.retain(|cue| cue.node != node);
        self.record_events(evs);
    }

    /// Observes an authored style update (`LLP 1215.003` D4). Returns `true` when a display-link
    /// animation to it should wake. A held property goes there when the gesture lets go.
    pub fn observe_authored(
        &mut self,
        node: u64,
        property: Property,
        value: Value,
        now_s: f64,
    ) -> bool {
        return_if!(property == Property::Height && !self.runtime.has_height_program(node) => false);
        return_if!(!self.runtime.needs_style_update(&self.engine, node, property, value) => false);
        self.observe(node, property, value, now_s) && !self.engine.is_held(node, property)
    }

    /// Takes all queued haptic cues in order.
    pub fn take_haptics(&mut self) -> Vec<HapticCue> {
        core::mem::take(&mut self.pending_haptics)
    }

    /// Drains queued committed gesture actions once (`LLP 1215.003` D3).
    pub fn take_commits(&mut self) -> Vec<GestureCommit> {
        core::mem::take(&mut self.pending_commits)
    }

    /// Borrows the last stepped [`GestureProgramEvent`] batch.
    pub fn last_events(&self) -> &[GestureProgramEvent] {
        &self.last_events
    }

    fn record_events(&mut self, evs: Vec<GestureProgramEvent>) -> u32 {
        let mut state = BRIDGE_STATE_POSSIBLE;
        for ev in &evs {
            match ev {
                GestureProgramEvent::Lifecycle { kind, .. } => {
                    state = match kind {
                        GestureEventKind::Began => BRIDGE_STATE_BEGAN,
                        GestureEventKind::Changed => BRIDGE_STATE_CHANGED,
                        GestureEventKind::Ended => BRIDGE_STATE_ENDED,
                        GestureEventKind::Cancelled => BRIDGE_STATE_CANCELLED,
                    };
                }
                GestureProgramEvent::Haptic(cue) => {
                    self.pending_haptics.push(*cue);
                }
                GestureProgramEvent::Commit(commit) => {
                    self.pending_commits.push(commit.clone());
                }
                GestureProgramEvent::Present { .. } => {}
            }
        }
        self.last_events = evs;
        state
    }
}

/// Allocates a new session-owned [`AppleGestureSession`].
#[no_mangle]
pub extern "C" fn exact_gesture_session_create() -> *mut c_void {
    Box::into_raw(Box::new(AppleGestureSession::new())).cast()
}

/// Frees a handle returned by [`exact_gesture_session_create`].
///
/// # Safety
/// `raw` must be null or an unfreed handle returned by [`exact_gesture_session_create`].
#[no_mangle]
pub unsafe extern "C" fn exact_gesture_session_free(raw: *mut c_void) {
    if !raw.is_null() {
        drop(Box::from_raw(raw.cast::<AppleGestureSession>()));
    }
}

// Each borrowed entry returns its idle value (false, zero or unit) if a
// required pointer is missing. The deadline query has its own sentinel.
macro_rules! gesture_session {
    (mut $raw:ident $(, $required:ident)*) => {{
        gesture_session!(@check $raw $(, $required)*);
        &mut *$raw.cast::<AppleGestureSession>()
    }};
    ($raw:ident $(, $required:ident)*) => {{
        gesture_session!(@check $raw $(, $required)*);
        &*$raw.cast::<AppleGestureSession>()
    }};
    (@check $($ptr:ident),+) => {
        if $($ptr.is_null())||+ {
            return Default::default();
        }
    };
}

/// Apply the system motion preference to this gesture session.
///
/// # Safety
/// `raw` must be a live handle.
#[no_mangle]
pub unsafe extern "C" fn exact_gesture_set_still(raw: *mut c_void, still: bool) {
    gesture_session!(mut raw).engine.set_still(still);
}

/// The primary gesture arbitrates scrolling. A photo measures contacts that land on its tap and hold targets.
#[repr(C)]
#[derive(Default)]
pub struct GestureRegistration {
    primary: u32,
    photo: bool,
    pinch: bool,
    press_only: bool,
    handoff: bool,
    minimum: f64,
}

/// The first non-pinch clause arbitrates scrolling. A pinch alone or a failed registration has no primary id.
///
/// # Safety
/// `raw` must be a live handle and `dsl_ptr` valid for `dsl_len` bytes.
#[no_mangle]
pub unsafe extern "C" fn exact_gesture_register_dsl(
    raw: *mut c_void,
    node: u64,
    dsl_ptr: *const u8,
    dsl_len: usize,
) -> GestureRegistration {
    let session = gesture_session!(mut raw);
    let_or_return!(Ok(dsl) = crate::read(dsl_ptr, dsl_len) => Default::default());
    let_or_return!(Ok((ids, parsed)) = session.register_with_clauses(node, dsl) => Default::default());
    let bounds = session.runtime.handoff_detent_bounds(node);
    let is_pinch = |clause: &exact_motion::gesture::GestureClause| {
        matches!(
            clause,
            exact_motion::gesture::GestureClause::Recognizer {
                spec: exact_motion::gesture::GestureSpec::Pinch { .. },
                ..
            }
        )
    };
    let primary = parsed.clauses.iter().position(|clause| !is_pinch(clause));
    GestureRegistration {
        primary: primary
            .and_then(|index| ids.get(index))
            .and_then(|id| session.runtime.primary_gesture_id(*id))
            .map_or(0, |id| id.0),
        photo: parsed.has_photo_transform(),
        pinch: parsed.clauses.iter().any(is_pinch),
        press_only: parsed.press_only(),
        handoff: bounds.is_some(),
        minimum: bounds.map_or(0.0, |(minimum, _)| minimum),
    }
}

/// Keep the current contact if the swipe still accepts its direction.
///
/// # Safety
/// `raw` must be a live handle. Both texts must be readable for their respective lengths.
#[no_mangle]
pub unsafe extern "C" fn exact_gesture_retune(
    raw: *mut c_void,
    node: u64,
    from: *const u8,
    from_len: usize,
    to: *const u8,
    to_len: usize,
) -> bool {
    let session = gesture_session!(mut raw);
    let_or_return!(Ok(from) = crate::read(from, from_len) => false);
    let_or_return!(Ok(to) = crate::read(to, to_len) => false);
    session
        .runtime
        .retune_with_default(node, from, to, SWIPE_DEFAULT)
}

/// Queries the `ScrollDecision` bitmask for `(gesture_id, scroller_axes)` (`0=None,1=H,2=V,3=Both`).
///
/// # Safety
/// `raw` must be a live handle.
#[no_mangle]
pub unsafe extern "C" fn exact_gesture_scroll_arbitration(
    raw: *mut c_void,
    gesture_id: u32,
    scroller_axes: u32,
) -> u32 {
    let session = gesture_session!(raw);
    let axes = match scroller_axes {
        1 => ScrollAxes::Horizontal,
        2 => ScrollAxes::Vertical,
        3 => ScrollAxes::Both,
        _ => ScrollAxes::None,
    };
    session.scroll_arbitration(GestureId(gesture_id), axes)
}

/// Whether every press on `node` has failed, so that a scroll view need not wait for it.
///
/// # Safety
/// `raw` must be a live handle.
#[no_mangle]
pub unsafe extern "C" fn exact_gesture_node_failed(raw: *mut c_void, node: u64) -> bool {
    let session = gesture_session!(raw);
    session.runtime.arena().node_failed(node)
}

// UIKit may pass null for an empty hit chain or DSL. A non-null pointer
// must be readable for len elements for the duration of the call.
unsafe fn borrowed_slice<'a, T>(ptr: *const T, len: usize) -> Option<&'a [T]> {
    if len == 0 {
        Some(&[])
    } else if ptr.is_null() {
        None
    } else {
        Some(core::slice::from_raw_parts(ptr, len))
    }
}

unsafe fn pointer_input<'a>(
    phase: u32,
    hit: *const u64,
    len: usize,
) -> Option<(PointerPhase, &'a [u64])> {
    let phase = match phase {
        0 => PointerPhase::Down,
        1 => PointerPhase::Move,
        2 => PointerPhase::Up,
        3 => PointerPhase::Cancel,
        4 => PointerPhase::LostCapture,
        _ => return None,
    };
    Some((phase, borrowed_slice(hit, len)?))
}

/// Steps one pointer sample; returns `BRIDGE_STATE_*` (`0..=4`), with [`BRIDGE_TAKES_PRESS`]
/// when the drag takes the press.
///
/// # Safety
/// `raw` must be a live handle; if `hit_len > 0`, `hit_ptr` must be valid for `hit_len` `u64`s.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn exact_gesture_step_pointer(
    raw: *mut c_void,
    pointer_id: u32,
    phase: u32,
    x: f64,
    y: f64,
    time_s: f64,
    edge_leading: f64,
    edge_trailing: f64,
    hit_ptr: *const u64,
    hit_len: usize,
) -> u32 {
    let session = gesture_session!(mut raw);
    let input = pointer_input(phase, hit_ptr, hit_len);
    let_or_return!(Some((phase, hit)) = input => BRIDGE_STATE_POSSIBLE);
    let sample = PointerSample {
        edge: EdgeDistances {
            leading: edge_leading,
            trailing: edge_trailing,
        },
        ..PointerSample::new(pointer_id, phase, x, y, time_s)
    };
    let state = session.step_pointer(sample, hit);
    let events = state.as_ref().map_or(&[][..], |_| &session.last_events);
    let taken = session.press.step(&sample, events, &session.runtime);
    let state = state.unwrap_or(BRIDGE_STATE_POSSIBLE);
    state | u32::from(taken) * BRIDGE_TAKES_PRESS
}

/// Advances deadlines to `now_s`; returns `BRIDGE_STATE_*`.
///
/// # Safety
/// `raw` must be a live handle.
#[no_mangle]
pub unsafe extern "C" fn exact_gesture_advance(raw: *mut c_void, now_s: f64) -> u32 {
    let session = gesture_session!(mut raw);
    session.advance(now_s).unwrap_or(BRIDGE_STATE_POSSIBLE)
}

/// Returns the next deadline in seconds, or `-1.0` when idle.
///
/// # Safety
/// `raw` must be a live handle.
#[no_mangle]
pub unsafe extern "C" fn exact_gesture_next_deadline(raw: *mut c_void) -> f64 {
    raw.cast::<AppleGestureSession>()
        .as_ref()
        .and_then(AppleGestureSession::next_deadline)
        .unwrap_or(-1.0)
}

/// The signed percentage of the swipe threshold at the presented translation.
///
/// # Safety
/// `raw` must be a live handle.
#[no_mangle]
pub unsafe extern "C" fn exact_gesture_swipe_percent(raw: *mut c_void, node: u64, x: f64) -> f64 {
    let session = gesture_session!(raw);
    session
        .runtime
        .swipe_percent(&session.engine, node, x)
        .unwrap_or_default()
}

/// Gives the layout width of `node` before a contact begins on it.
///
/// # Safety
/// `raw` must be a live handle.
#[no_mangle]
pub unsafe extern "C" fn exact_gesture_measure(raw: *mut c_void, node: u64, width: f64) {
    gesture_session!(mut raw).runtime.measure(node, width);
}

/// Detaches all gestures on `node`.
///
/// # Safety
/// `raw` must be a live handle.
#[no_mangle]
pub unsafe extern "C" fn exact_gesture_detach_node(raw: *mut c_void, node: u64) {
    gesture_session!(mut raw).detach_node(node);
}

/// Replace a live view's recognizers without discarding its pose.
///
/// # Safety
/// `raw` must be a live handle.
#[no_mangle]
pub unsafe extern "C" fn exact_gesture_unregister_node(raw: *mut c_void, node: u64) {
    gesture_session!(mut raw).unregister(node, true);
}

/// Advances the session's motion engine to `now_s` and writes `[tx, ty, scale, rotate_deg, opacity, height]`
/// into `out6`; returns `true` while a hold or spring is still active (`CADisplayLink` needed).
///
/// # Safety
/// `raw` must be a live handle and `out6` valid for 6 `f64`s.
#[no_mangle]
pub unsafe extern "C" fn exact_gesture_sample_transform(
    raw: *mut c_void,
    node: u64,
    now_s: f64,
    out6: *mut f64,
) -> bool {
    let session = gesture_session!(mut raw, out6);
    let (vals, active) = session.sample_transform(node, now_s);
    core::slice::from_raw_parts_mut(out6, 6).copy_from_slice(&vals);
    active
}

/// Writes up to `cap` kinds (`0=Selection,1=Light,2=Medium,3=Commit`) and leaves the rest queued.
///
/// # Safety
/// `raw` must be a live handle and `out_kinds` valid for `cap` `u32`s when `cap > 0`.
#[no_mangle]
pub unsafe extern "C" fn exact_gesture_take_haptics(
    raw: *mut c_void,
    out_kinds: *mut u32,
    cap: usize,
) -> usize {
    let session = gesture_session!(mut raw, out_kinds);
    return_if!(cap == 0 => 0);
    let haptics = &mut session.pending_haptics;
    let n = haptics.len().min(cap);
    for (i, cue) in haptics.drain(..n).enumerate() {
        out_kinds.add(i).write(match cue.kind {
            HapticKind::Selection => 0,
            HapticKind::ImpactLight => 1,
            HapticKind::ImpactMedium => 2,
            HapticKind::Commit => 3,
        });
    }
    if haptics.is_empty() && haptics.capacity() > 16 {
        haptics.shrink_to(0);
    }
    n
}

/// Callback signature invoked once per drained gesture commit with its UTF-8 wire payload (`LLP 1215.004` D6).
pub type ExactGestureCommitEmit = extern "C" fn(
    ctx: *mut c_void,
    node: u64,
    wire_kind: u32,
    payload_ptr: *const u8,
    payload_len: usize,
);

pub type ExactReorderShiftEmit = extern "C" fn(*mut c_void, u64, f64, f64);
pub type ExactReorderOffsetEmit = extern "C" fn(ctx: *mut c_void, row_node: u64, dy: f64);

/// Callback signature for VoiceOver cross-list move targets (`list_node`, `list_id_utf8`).
pub type ExactReorderTargetEmit =
    extern "C" fn(ctx: *mut c_void, list_node: u64, id_ptr: *const u8, id_len: usize);

fn with_commit_payload(kind: &GestureCommitKind, emit: impl FnOnce(&[u8])) -> bool {
    use exact_motion::gesture::REORDER_DROP_MAX_PAYLOAD_BYTES;
    use std::io::Write;

    let limit = match kind {
        GestureCommitKind::ReorderDrop(_) => REORDER_DROP_MAX_PAYLOAD_BYTES,
        _ => 256,
    };
    let mut bytes = [0; REORDER_DROP_MAX_PAYLOAD_BYTES];
    let mut out = &mut bytes[..limit];
    if write!(out, "{}", kind.payload()).is_err() {
        return false;
    }
    let used = limit - out.len();
    emit(&bytes[..used]);
    true
}

/// Drains all queued gesture commits via UTF-8 callback (`LLP 1215.003` D3, `LLP 1215.004` D6).
///
/// # Safety
/// `raw` must be a live handle; `ctx` is passed through untouched to `emit`.
#[no_mangle]
pub unsafe extern "C" fn exact_gesture_take_commits(
    raw: *mut c_void,
    ctx: *mut c_void,
    emit: Option<ExactGestureCommitEmit>,
) -> usize {
    let session = gesture_session!(mut raw);
    let commits = session.take_commits();
    let_or_return!(Some(emit) = emit => commits.len());
    let mut emitted = 0usize;
    for c in commits {
        let wire = c.wire_id();
        if with_commit_payload(&c.kind, |bytes| {
            emit(ctx, c.node, wire, bytes.as_ptr(), bytes.len())
        }) {
            emitted += 1;
        }
    }
    emitted
}

/// Query each mounted tile for its root-space box in the first four entries.
/// Query each reorderable list to fill `[vp_x, vp_y, vp_w, vp_h, travel, maximum, extent, cross_origin, leading_clip]`.
/// A grid below the top of its scrolling page has a negative top_clip.
pub type ExactReorderListQuery =
    extern "C" fn(ctx: *mut c_void, list_node: u32, out9: *mut f64) -> bool;

fn reorder_viewport(
    query: ExactReorderListQuery,
    ctx: *mut c_void,
    node: u32,
) -> Option<ReorderViewport> {
    let mut g = [0.; 9];
    if !query(ctx, node, g.as_mut_ptr())
        || !g.iter().all(|v| v.is_finite())
        || g[2] <= 0.
        || g[3] <= 0.
        || g[5] < 0.
        || g[6] < 0.
    {
        return None;
    }
    Some(ReorderViewport {
        document_x: g[7],
        top_clip: g[8],
        origin: [g[0], g[1]],
        size: [g[2], g[3]],
        offset: g[4],
        maximum: g[5],
        extent: g[6],
    })
}

/// Callback invoked once per mounted reorder handle `(handle_node, disabled)`.
pub type ExactReorderHandleEmit = extern "C" fn(ctx: *mut c_void, handle_node: u32, disabled: bool);

fn reorder_axis<const STRIPS: bool>(flags: u32, rows: &[ReorderSlot]) -> (ReorderAxis, f64) {
    if !STRIPS {
        return (ReorderAxis::Vertical, 0.);
    }
    let axis = match flags & 24 {
        8 => ReorderAxis::Horizontal,
        24 => ReorderAxis::HorizontalRtl,
        _ => return (ReorderAxis::Vertical, 0.),
    };
    // Pinned rows can be disjoint. Only neighbours measure the used column gap.
    let gap = rows
        .windows(2)
        .find(|w| w[1].logical_index == w[0].logical_index + 1)
        .map_or(0., |w| (w[1].y - w[0].y - w[0].height).max(0.));
    (axis, gap)
}

/// Read rows through the snapshot's visitor and query the host once per list for live
/// geometry. Returns whether the session still owns a touch.
///
/// # Safety
/// `raw` must be a live `AppleGestureSession` handle, `snapshot_raw` must match the snapshot
/// implementation behind `visit`, and callbacks must remain valid for the duration of this call.
#[no_mangle]
pub unsafe extern "C" fn exact_gesture_reorder_sync_snapshot(
    raw: *mut c_void,
    snapshot_raw: *const c_void,
    visit: Option<crate::ExactReorderVisit>,
    now_s: f64,
    ctx: *mut c_void,
    query_list: Option<ExactReorderListQuery>,
    emit_handle: Option<ExactReorderHandleEmit>,
) -> bool {
    if raw.is_null() || snapshot_raw.is_null() {
        return false;
    }
    let (Some(visit), Some(query_list)) = (visit, query_list) else {
        return false;
    };
    let session = &mut *raw.cast::<AppleGestureSession>();
    #[derive(Default)]
    struct Collected {
        lists: Vec<(crate::ExactReorderRow, String)>,
        handles: Vec<ReorderHandleDesc>,
        slots: std::collections::BTreeMap<u32, Vec<ReorderSlot>>,
    }
    unsafe extern "C" fn collect(
        ctx: *mut c_void,
        row: *const crate::ExactReorderRow,
        text: *const u8,
        text_len: usize,
    ) {
        let (Some(out), Some(row)) = (ctx.cast::<Collected>().as_mut(), row.as_ref()) else {
            return;
        };
        let Ok(text) = crate::read(text, text_len) else {
            return;
        };
        match row.role {
            0 if row.row_y.is_finite() => out.lists.push((*row, text.to_owned())),
            1 if row.row_y.is_finite() && row.row_height.is_finite() && row.row_height > 0. => {
                out.slots
                    .entry(row.parent_list)
                    .or_default()
                    .push(ReorderSlot {
                        row_node: u64::from(row.row_node),
                        logical_index: row.index as usize,
                        key: text.to_owned(),
                        y: f64::from(row.row_y),
                        height: f64::from(row.row_height),
                        selected: row.flags & 2 != 0,
                    });
            }
            2 => out.handles.push(ReorderHandleDesc {
                handle_node: u64::from(row.node),
                row_node: u64::from(row.row_node),
                list_node: u64::from(row.parent_list),
                disabled: row.flags & 1 != 0,
            }),
            _ => {}
        }
    }
    let mut collected = Collected::default();
    visit(snapshot_raw, (&raw mut collected).cast(), Some(collect));
    let Collected {
        lists,
        handles,
        mut slots,
    } = collected;
    if lists.is_empty() && handles.is_empty() && !session.runtime.reorder().has_lists() {
        return false;
    }
    // A visitor can present a row before its list. Only mounted rows occupy slots.
    let lists = lists
        .into_iter()
        .filter_map(|(row, mut list_id)| {
            let port = reorder_viewport(query_list, ctx, row.node).unwrap_or_default();
            let split = row.id_len as usize;
            let group = (split < list_id.len() && list_id.is_char_boundary(split))
                .then(|| list_id.split_off(split));
            let mut rows = slots.remove(&row.node).unwrap_or_default();
            rows.sort_unstable_by_key(|s| s.logical_index);
            #[cfg(any(not(exact_core_product), exact_tile_reorder))]
            let tiles = {
                let mut tiles = Vec::new();
                if row.flags & 4 != 0 {
                    if rows.len() != row.index as usize {
                        return None;
                    }
                    for slot in &mut rows {
                        let rect = reorder_viewport(query_list, ctx, slot.row_node as u32)?;
                        slot.y = rect.origin[1] - port.origin[1] + port.top_clip + port.offset;
                        slot.height = rect.size[1];
                        tiles.push([rect.origin[0] - port.document_x, rect.size[0]]);
                    }
                }
                tiles
            };
            let (axis, gap) = reorder_axis::<{ exact_core_plan::lists::ACROSS }>(row.flags, &rows);
            Some(ReorderListDesc {
                axis,
                gap,
                #[cfg(any(not(exact_core_product), exact_tile_reorder))]
                tiles,
                list_node: u64::from(row.node),
                list_id,
                group,
                document_x: port.document_x,
                top_clip: port.top_clip,
                first_y: f64::from(row.row_y),
                viewport_origin: port.origin,
                viewport_size: port.size,
                scroll_y: port.offset,
                max_scroll_y: port.maximum,
                content_extent: port.extent,
                total_count: row.index as usize,
                slots: rows,
                several: row.flags & 2 != 0,
            })
        })
        .collect();
    if let Some(emit) = emit_handle {
        for handle in &handles {
            emit(ctx, handle.handle_node as u32, handle.disabled);
        }
    }
    let evs = session
        .runtime
        .reorder_mut()
        .sync_lists(lists, handles, &mut session.engine, now_s);
    session.record_events(evs);
    reorder_owns_touch(session.runtime.reorder().phase())
}

fn reorder_owns_touch(phase: ReorderPhase) -> bool {
    matches!(phase, ReorderPhase::Armed | ReorderPhase::Dragging)
}

/// Steps one root/window-space pointer sample through `ReorderSession`.
/// Returns zero on a rejected down. Otherwise bit 0 = `claimed`, bit 1 = `is_active`, bit 2 = `is_dragging`.
///
/// # Safety
/// The handle and hit slice must be valid. The synchronous row query must not reenter.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn exact_gesture_reorder_step_pointer(
    raw: *mut c_void,
    pointer_id: u32,
    phase: u32,
    root_x: f64,
    root_y: f64,
    time_s: f64,
    hit_ptr: *const u64,
    hit_len: usize,
    ctx: *mut c_void,
    row: Option<ExactReorderListQuery>,
) -> u32 {
    let session = gesture_session!(mut raw);
    let (phase, activation, copy) = match phase {
        5 => (2, GripActivation::Drag, true), // Option at release
        6 => (1, GripActivation::Scroll, false),
        7 => (1, GripActivation::Held, false),
        other => (other, GripActivation::Drag, false),
    };
    let_or_return!(Some((phase, hit)) = pointer_input(phase, hit_ptr, hit_len) => 0);
    let (claimed, evs) = session.runtime.reorder_mut().step_contact(
        PointerSample::new(pointer_id, phase, root_x, root_y, time_s),
        hit,
        PlatformFeel::ios().slop,
        &mut session.engine,
        activation,
        copy,
    );
    session.record_events(evs);
    if let (PointerPhase::Down, Some(read)) = (phase, row) {
        session
            .runtime
            .reorder_mut()
            .measure_armed_row(|id| reorder_viewport(read, ctx, id as u32));
    }
    let rphase = session.runtime.reorder().phase();
    if phase == PointerPhase::Down && rphase != ReorderPhase::Armed {
        return 0;
    }
    u32::from(claimed)
        | (u32::from(session.runtime.reorder().is_active()) << 1)
        | (u32::from(rphase == ReorderPhase::Dragging) << 2)
}

/// Refresh geometry without revisiting the snapshot or installing handles.
/// Input carries the grip node. A display tick uses u64::MAX outside the u32 node space.
///
/// # Safety
/// The session must be live. The synchronous query must not reenter it.
#[no_mangle]
pub unsafe extern "C" fn exact_gesture_reorder_refresh(
    raw: *mut c_void,
    now_s: f64,
    input_handle: u64,
    ctx: *mut c_void,
    query: Option<ExactReorderListQuery>,
) -> bool {
    let session = gesture_session!(mut raw);
    let_or_return!(Some(query) = query => false);
    let reorder = session.runtime.reorder_mut();
    let Some(events) = reorder.refresh_viewports(
        |id| reorder_viewport(query, ctx, id as u32),
        (input_handle != u64::MAX).then_some(input_handle),
        now_s,
        &mut session.engine,
    ) else {
        if reorder_owns_touch(reorder.phase()) {
            let events = reorder.cancel(now_s, &mut session.engine);
            session.record_events(events);
        }
        return false;
    };
    session.record_events(events);
    true
}

/// Rejects an active post-drop hold immediately (e.g., when native drop input was refused).
///
/// # Safety
/// `raw` must be a live handle.
#[no_mangle]
pub unsafe extern "C" fn exact_gesture_reorder_reject_hold(raw: *mut c_void, now_s: f64) {
    let session = gesture_session!(mut raw);
    let reorder = session.runtime.reorder_mut();
    let events = reorder.reject_hold(now_s, &mut session.engine);
    session.record_events(events);
}

/// Cancels any active reorder interaction cleanly.
///
/// # Safety
/// `raw` must be a live handle.
#[no_mangle]
pub unsafe extern "C" fn exact_gesture_reorder_cancel(raw: *mut c_void, now_s: f64) {
    let session = gesture_session!(mut raw);
    let reorder = session.runtime.reorder_mut();
    let events = reorder.cancel(now_s, &mut session.engine);
    session.record_events(events);
}

/// Queries the active edge auto-scroll velocity hint (`false` when no edge scroll is needed).
///
/// # Safety
/// `raw` must be a live handle; output pointers valid when non-null.
#[no_mangle]
pub unsafe extern "C" fn exact_gesture_reorder_autoscroll(
    raw: *mut c_void,
    out_list_node: *mut u64,
    out_axis: *mut u32,
    out_vel: *mut f64,
) -> bool {
    let session = gesture_session!(raw, out_list_node, out_axis, out_vel);
    let_or_return!(Some(hint) = session.runtime.reorder().autoscroll_hint() => false);
    *out_list_node = hint.list_node;
    *out_axis = u32::from(hint.axis);
    *out_vel = hint.velocity_dp_s;
    true
}

/// Samples the elevated lifted overlay visual state (`out_nodes[4] = [origin_row, origin_list, hidden_row_or_0, target_list]`,
/// `out_vals[9] = [ox, oy, ow, oh, dx, dy, scale, elevation, opacity]`).
///
/// # Safety
/// `raw` must be a live handle; `out_nodes` valid for 4 `u64`s and `out_vals` valid for 9 `f64`s.
#[no_mangle]
pub unsafe extern "C" fn exact_gesture_reorder_lifted(
    raw: *mut c_void,
    now_s: f64,
    out_nodes: *mut u64,
    out_vals: *mut f64,
) -> bool {
    let session = gesture_session!(mut raw, out_nodes, out_vals);
    let t = now_s.max(session.engine.now());
    let reorder = session.runtime.reorder_mut();
    let evs = reorder.advance(t, &mut session.engine);
    session.record_events(evs);
    let_or_return!(Some(vis) = session.runtime.reorder().lifted_visual(&session.engine) => false);
    let nodes = core::slice::from_raw_parts_mut(out_nodes, 4);
    nodes[0] = vis.origin_row_node;
    nodes[1] = vis.origin_list_node;
    nodes[2] = vis.hidden_row_node.unwrap_or(0);
    nodes[3] = vis.target_list_node;
    let vals = core::slice::from_raw_parts_mut(out_vals, 9);
    vals[..4].copy_from_slice(&vis.origin_rect);
    vals[4] = vis.dx;
    vals[5] = vis.dy;
    vals[6] = vis.scale;
    vals[7] = vis.elevation;
    vals[8] = vis.opacity;
    true
}

/// Emits additive displacement `dx, dy` for every active reorder sibling row via `emit`;
/// returns `true` while any reorder animation or drag remains active.
///
/// # Safety
/// `raw` must be a live handle; `ctx` is passed through untouched to `emit`.
#[no_mangle]
pub unsafe extern "C" fn exact_gesture_reorder_sibling_offsets(
    raw: *mut c_void,
    now_s: f64,
    ctx: *mut c_void,
    emit: Option<ExactReorderShiftEmit>,
) -> bool {
    let session = gesture_session!(mut raw);
    let t = now_s.max(session.engine.now());
    let _ = session.engine.advance(t);
    let _ = session.engine.frame();
    let rows = session.runtime.reorder().active_sibling_nodes();
    if let Some(emit) = emit {
        for row in &rows {
            let [dx, dy] = session
                .runtime
                .reorder()
                .sibling_shift(*row, &session.engine);
            emit(ctx, *row, dx, dy);
        }
    }
    session.runtime.reorder().is_active() || session.engine.settle_time().is_some()
}

/// Emits each selected row that moves with the held one: its number in the high half, which it
/// keeps for the whole lift, and its mounted row or zero in the low half, with its distance
/// from the top of the held row.
///
/// # Safety
/// `raw` must be a live handle; `ctx` is passed through untouched to `emit`.
#[no_mangle]
pub unsafe extern "C" fn exact_gesture_reorder_companions(
    raw: *mut c_void,
    ctx: *mut c_void,
    emit: Option<ExactReorderOffsetEmit>,
) {
    let session = gesture_session!(raw);
    let_or_return!(Some(emit) = emit => ());
    for (id, row, y) in session.runtime.reorder().companions(&session.engine) {
        emit(ctx, id << 32 | row.unwrap_or(0), y);
    }
}

/// Queries available atomic screen-reader actions for `handle_node`.
/// Returns bitmask (`bit 0 = can_move_up`, `bit 1 = can_move_down`) and invokes `emit_target`
/// for each eligible cross-list destination.
///
/// # Safety
/// `raw` must be a live handle; `ctx` is passed through untouched to `emit_target`.
#[no_mangle]
pub unsafe extern "C" fn exact_gesture_reorder_available_actions(
    raw: *mut c_void,
    handle_node: u64,
    ctx: *mut c_void,
    emit_target: Option<ExactReorderTargetEmit>,
) -> u32 {
    let session = gesture_session!(raw);
    let avail = session.runtime.reorder().available_actions(handle_node);
    if let Some(emit_target) = emit_target {
        for (list_node, list_id) in avail.target_lists {
            let bytes = list_id.as_bytes();
            emit_target(ctx, list_node, bytes.as_ptr(), bytes.len());
        }
    }
    u32::from(avail.can_move_up) | (u32::from(avail.can_move_down) << 1)
}

/// Executes an atomic screen-reader reorder action (`0=MoveUp, 1=MoveDown, 2=MoveToList`).
///
/// # Safety
/// `raw` must be a live handle.
#[no_mangle]
pub unsafe extern "C" fn exact_gesture_reorder_step_action(
    raw: *mut c_void,
    handle_node: u64,
    kind: u32,
    target_list_node: u64,
    now_s: f64,
) -> bool {
    let session = gesture_session!(mut raw);
    let action = match kind {
        0 => ReorderStepAction::MoveUp,
        1 => ReorderStepAction::MoveDown,
        2 => ReorderStepAction::MoveToList(target_list_node),
        _ => return false,
    };
    let Some(ev) =
        session
            .runtime
            .reorder_mut()
            .step_action(handle_node, action, now_s, &mut session.engine)
    else {
        return false;
    };
    session.record_events(vec![ev]);
    true
}

/// A gesture owns the transform during a drag and on the way to its next target.
/// A property without its own timing keeps the platform spring.
///
/// # Safety
/// `raw` must be a live session and `row` a readable scene transform.
#[cfg(exact_native)]
#[no_mangle]
pub unsafe extern "C" fn exact_gesture_set_transitions(
    raw: *mut c_void,
    node: u64,
    row: *const exact_scene::Transform,
) -> bool {
    use exact_motion::{native, TimingFunction, Transition, TransitionProperty, Transitions};
    let session = gesture_session!(mut raw, row);
    let row = &*row;
    let spring = Transition::new(
        TransitionProperty::All,
        0.,
        TimingFunction::Spring(PlatformFeel::ios().spring),
    );
    let mut list = Transitions(vec![spring]);
    // A bound `none` keeps the bits of the active list and disables every curve.
    let none = row.scale_timing.curve == u32::MAX;
    for (bit, prop, t) in [
        (4, Property::Translate, row.translate_timing),
        (1, Property::Scale, row.scale_timing),
        (128, Property::Rotate, row.rotate_timing),
    ] {
        let property = TransitionProperty::Property(prop);
        if none {
            list.0.push(Transition {
                property,
                ..Transition::INITIAL
            });
            if let Some(value) = session
                .engine
                .target(node, prop)
                .filter(|_| session.engine.is_active(node, prop))
            {
                // A held value stays with the finger.
                if session.engine.snap(node, prop, value).is_err() {
                    return false;
                }
            }
        } else if row.transitions & bit != 0 {
            let parameters = if t.curve == 5 {
                [t.stiffness, t.damping, t.mass, 0.]
            } else {
                [t.x1, t.y1, t.x2, t.y2]
            };
            let Some(clock) = native::transition(
                property,
                t.curve as i32,
                t.duration.into(),
                t.delay.into(),
                parameters.map(f64::from),
            ) else {
                return false;
            };
            list.0.push(clock);
        }
    }
    session.engine.set_transitions(node, list).is_ok()
}

/// Feeds an authored style change into the gesture engine (`0=Translate,1=Scale,2=Rotate,3=Opacity,4=Height`).
///
/// # Safety
/// `raw` must be a live handle.
#[no_mangle]
pub unsafe extern "C" fn exact_gesture_observe_style(
    raw: *mut c_void,
    node: u64,
    prop_code: u32,
    x: f64,
    y: f64,
    now_s: f64,
) -> bool {
    if raw.is_null() || !x.is_finite() || !y.is_finite() {
        return false;
    }
    let Some(&prop) = CHANNELS.get(prop_code as usize) else {
        return false;
    };
    let session = &mut *raw.cast::<AppleGestureSession>();
    session.observe_authored(node, prop, Value::new(x, y), now_s)
}

/// Whether this channel still has a curve or a finger holding it after the last sample.
///
/// # Safety
/// `raw` must be a live gesture session.
#[cfg(exact_motion_results)]
#[no_mangle]
pub unsafe extern "C" fn exact_gesture_style_active(
    raw: *mut c_void,
    node: u64,
    channel: u32,
) -> bool {
    let session = &*raw.cast::<AppleGestureSession>();
    session.engine.is_active(node, CHANNELS[channel as usize])
}

/// Finish just the authored channel that changed during this update.
///
/// # Safety
/// `raw` must be a live gesture session.
#[cfg(exact_motion_transaction)]
#[no_mangle]
pub unsafe extern "C" fn exact_gesture_finish_style(raw: *mut c_void, node: u64, channel: u32) {
    let engine = &mut (*raw.cast::<AppleGestureSession>()).engine;
    let property = CHANNELS[channel as usize];
    if let Some(value) = engine.target(node, property) {
        engine
            .snap(node, property, value)
            .expect("a validated gesture target");
    }
}

#[cfg(test)]
#[path = "gestures_tests.rs"]
mod tests;
