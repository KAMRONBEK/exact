//! Image-only session and consumer exports, selected by the app's generated registry.
pub use exact_apple_inputs::captured;
pub use exact_apple_inputs::{entries as inputs, transport};
use exact_apple_session::captured_session::{read, Session};
#[cfg(exact_native)]
use exact_apple_session::let_or_return;
use exact_apple_session::{return_if, CoreEngine, Measure, ParkedInput, StyledMeasure};
#[cfg(exact_native)]
use exact_apple_session::{ExactReorderRow, ExactReorderRowEmit, LIST_STRIP, SECTION_REORDER};
pub use exact_core_scene::Target;
use exact_engine_api::*;
use exact_scene as scene;
use scene::{Array, Header, Revision};
use std::{ffi::c_void, ptr, slice};
mod scene_bridge;
pub use scene_bridge::CoreImageScene as ImageScene;
pub mod snapshot {
    include!(concat!(env!("OUT_DIR"), "/snapshot.rs"));
}
pub mod revision {
    include!(concat!(env!("OUT_DIR"), "/revision.rs"));
}
mod observation {
    include!(concat!(env!("OUT_DIR"), "/observation.rs"));
}
#[cfg(exact_inset_clip)]
mod inset_clip {
    include!(concat!(env!("OUT_DIR"), "/inset_clip.rs"));
}
#[cfg(any(test, exact_scroll_clip))]
mod scroll_clip {
    include!(concat!(env!("OUT_DIR"), "/scroll_clip.rs"));
}
#[cfg(any(test, exact_hover_look))]
mod hover_look {
    include!(concat!(env!("OUT_DIR"), "/hover_look.rs"));
}
#[cfg(exact_focus_look)]
mod focus_look {
    include!(concat!(env!("OUT_DIR"), "/focus_look.rs"));
}
#[cfg(any(test, exact_scroll_zoom))]
mod scroll_zoom {
    include!(concat!(env!("OUT_DIR"), "/scroll_zoom.rs"));
}
#[cfg(exact_image_fade)]
mod image_fade {
    include!(concat!(env!("OUT_DIR"), "/image_fade.rs"));
}
#[cfg(exact_box_edges)]
mod box_edges {
    include!(concat!(env!("OUT_DIR"), "/box_edges.rs"));
}
#[cfg(exact_text_language)]
mod language {
    include!(concat!(env!("OUT_DIR"), "/language.rs"));
}
#[cfg(all(exact_native, exact_slider_limits))]
mod sliders {
    include!(concat!(env!("OUT_DIR"), "/sliders.rs"));
}
#[cfg(all(exact_native, exact_keyboard_context))]
mod keyboard_context {
    include!(concat!(env!("OUT_DIR"), "/keyboard_context.rs"));
}
#[cfg(all(exact_native, exact_glass_unions))]
mod glass_unions {
    include!(concat!(env!("OUT_DIR"), "/glass_unions.rs"));
}
#[cfg(exact_mac_combobox)]
mod combobox {
    include!(concat!(env!("OUT_DIR"), "/combobox.rs"));
}
#[cfg(all(exact_native, exact_list_rotors))]
mod list_rotors {
    include!(concat!(env!("OUT_DIR"), "/list_rotors.rs"));
}
#[cfg(all(exact_native, exact_route_motion))]
mod route_motion {
    include!(concat!(env!("OUT_DIR"), "/route_motion.rs"));
}
#[cfg(exact_motion_transaction)]
mod motion_transaction {
    include!(concat!(env!("OUT_DIR"), "/motion_transaction.rs"));
}
#[cfg(all(exact_native, exact_suggestions))]
mod suggestions {
    include!(concat!(env!("OUT_DIR"), "/suggestions.rs"));
}
#[cfg(exact_text_line_ink)]
mod line_ink {
    include!(concat!(env!("OUT_DIR"), "/line_ink.rs"));
}
#[cfg(exact_text_size_limit)]
mod text_sizes {
    include!(concat!(env!("OUT_DIR"), "/text_sizes.rs"));
}
use captured::run_captured;
use std::collections::{BTreeSet, VecDeque};

#[repr(C)]
struct ImageSession {
    // The shared exports borrow the base by its selected type.
    base: Session<CoreEngine>,
    images: ImageScene,
    shown: Option<ShownIdentity>,
    pending: VecDeque<Pending>,
    // Protect the live field until the host takes the revision containing its edit.
    unpublished_edits: BTreeSet<(Node, u32)>,
}

const _: () = assert!(core::mem::offset_of!(ImageSession, base) == 0);

enum Pending {
    Engine(ParkedInput),
    /// The image scene judges the target of this press or edit when its turn comes.
    Shown(ShownIdentity, Target, ParkedInput),
}

impl Pending {
    #[cfg(any(exact_native, all(test, not(feature = "shown-archive"))))]
    fn input(&mut self) -> &mut ParkedInput {
        let (Self::Engine(input) | Self::Shown(_, _, input)) = self;
        input
    }

    fn event(&self) -> &Event {
        let (Self::Engine(input) | Self::Shown(_, _, input)) = self;
        input.event()
    }

    /// The field, with its generation, that a shown input edits.
    fn edited(&self) -> Option<(Node, u32)> {
        let (event, generation) = match self {
            Self::Shown(_, target, input) => (input.event(), target.generation),
            Self::Engine(input) => match input.event() {
                Event::Shown {
                    generation, input, ..
                } => (&**input, *generation),
                _ => return None,
            },
        };
        Some((event.text_edit_node()?, generation))
    }
}

#[path = "../../src/image_sizes.rs"]
mod image_sizes;

impl ImageSession {
    fn build<const OPEN: bool>(
        id: u64,
        engine: impl FnOnce() -> Result<CoreEngine, String>,
    ) -> Result<Self, String> {
        Self::build_with_open(id, engine, OPEN)
    }

    fn build_with_open(
        id: u64,
        engine: impl FnOnce() -> Result<CoreEngine, String>,
        open: bool,
    ) -> Result<Self, String> {
        // The screen reads the reason from a session whose engine did not start.
        let base = engine()
            .and_then(|engine| Session::prepare(engine, open))
            .unwrap_or_else(Session::failed);
        Ok(Self {
            base,
            images: ImageScene::new(id)?,
            shown: None,
            pending: VecDeque::new(),
            unpublished_edits: BTreeSet::new(),
        })
    }

    fn into_raw(self) -> *mut c_void {
        Box::into_raw(Box::new(self)).cast()
    }

    fn post_shown<const SKIP_TARGET: bool>(
        &mut self,
        shown: ShownIdentity,
        target: Target,
        event: Event,
        #[cfg(exact_native)] field: bool,
        queued: &mut bool,
    ) -> bool {
        *queued = false;
        return_if!(self.shown != Some(shown) => true);
        return_if!(!SKIP_TARGET && !self.accepts_shown_target(target) => true);
        #[cfg(exact_native)]
        if field && self.shown_field_secure(target) {
            return self.post_judged(shown, target, event, true, queued);
        }
        *queued = self.post_pending(event, |input| Pending::Shown(shown, target, input));
        *queued
    }

    /// Post an input that the engine itself judges, at the engine's own revision of `target`.
    #[cfg(exact_native)]
    fn post_judged(
        &mut self,
        shown: ShownIdentity,
        target: Target,
        event: Event,
        secure: bool,
        queued: &mut bool,
    ) -> bool {
        if self
            .images
            .input_revision(target.revision, &event)
            .is_some()
        {
            retire_waiting_edit(&mut self.pending, &event, Pending::event);
        }
        let input = self.images.shown_input(target, event, secure);
        let_or_return!(Some((revision, input)) = input => true);
        let result = self.enqueue_pending(
            |engine| engine.post_shown(shown, revision, target.generation, input),
            Pending::Engine,
        );
        // Only a delivered input can clear a prior failure. The engine judges the generation
        // when the input reaches the front of the queue.
        *queued = result.is_ok();
        *queued || self.base.record(result)
    }

    #[cfg(exact_native)]
    fn shown_field_secure(&self, target: Target) -> bool {
        let shown = self.images.producer.snapshot();
        shown
            .item(target.node)
            .is_some_and(|item| item.node.generation == target.generation)
            && shown
                .row::<scene::FieldHints>(target.node)
                .is_some_and(|(field, _)| field.secure != 0)
    }

    fn accepts_shown_target(&mut self, target: Target) -> bool {
        let held = scene::Target::new(target.revision, target.node, target.generation);
        self.images.producer.snapshot().resolve(&held).is_ok()
            && self.live(target.node, target.generation)
    }

    fn live(&mut self, node: u32, generation: u32) -> bool {
        self.base
            .engine()
            .is_ok_and(|e| e.engine.node_generation(node) == Some(generation))
    }

    fn post_pending(&mut self, event: Event, pending: impl FnOnce(ParkedInput) -> Pending) -> bool {
        retire_waiting_edit(&mut self.pending, &event, Pending::event);
        let result = self.enqueue_pending(|engine| engine.post(event), pending);
        self.base.record(result)
    }

    fn enqueue_pending(
        &mut self,
        post: impl FnOnce(&mut CoreEngine) -> Verdict,
        pending: impl FnOnce(ParkedInput) -> Pending,
    ) -> Result<(), String> {
        let engine = &mut self.base.engine()?.engine;
        let room = engine.has_room_beside(self.pending.len());
        let verdict = if room {
            post(engine)
        } else {
            Verdict::QueueFull
        };
        if verdict != Verdict::Queued {
            return Err(post_error(verdict));
        }
        // Earlier inputs in the engine's queue run before this one.
        for _ in 1..engine.posted_len() {
            self.pending
                .extend(engine.park_input().map(Pending::Engine));
        }
        self.pending.extend(engine.park_input().map(pending));
        Ok(())
    }

    /// Report the dialogs on screen, also to the inputs that wait here.
    #[cfg(exact_native)]
    fn present_dialogs(&mut self, open: &[Node], panels: &[(u32, u32)]) {
        let loaded = self.base.engine();
        let engine = &mut loaded
            .expect("report dialogs to a live image session")
            .engine;
        engine.report_modal_panels(panels);
        engine.present_dialogs(open, self.pending.iter_mut().map(Pending::input));
    }

    fn run_next(&mut self, delivered: &mut bool) -> Result<(Verdict, bool), String> {
        let pending = self.pending.pop_front();
        let edited = pending.as_ref().and_then(Pending::edited);
        let images = &self.images;
        *delivered = false;
        let result = run_captured(&mut self.base, |loaded| {
            let (result, input) =
                captured::run_posted(&mut loaded.engine, |engine| match pending {
                    None => engine.run(),
                    Some(Pending::Engine(input)) => engine.run_parked(input),
                    Some(Pending::Shown(shown, target, input)) => {
                        images.run_shown(engine, shown, target, input)
                    }
                });
            *delivered = input == Verdict::Accepted;
            result
        });
        if *delivered {
            self.unpublished_edits.extend(edited);
        }
        result
    }

    fn run(&mut self, ran: &mut bool, delivered: &mut bool) -> Result<Verdict, String> {
        let (verdict, recorded) = self.run_next(delivered)?;
        *ran |= recorded;
        match verdict {
            Verdict::Accepted
            | Verdict::Idle
            | Verdict::Dropped
            | Verdict::WrongSession
            | Verdict::StaleGeneration => Ok(verdict),
            v if recorded => Err(self.base.engine()?.engine.turn_error(v)),
            v => Err(format!("turn {v:?}; inspect the image input and queue")),
        }
    }

    fn drain(&mut self, ran: &mut bool) -> Result<(), String> {
        while !self.pending.is_empty() || self.base.engine()?.engine.posted_len() != 0 {
            self.run(ran, &mut false)?;
        }
        Ok(())
    }

    fn record(&mut self, result: Result<(), String>) -> bool {
        self.base.record(result)
    }

    fn report_layout(&mut self, report: impl FnOnce(&mut CoreEngine) -> Verdict) -> i32 {
        // A sample can retire the target before the scheduled run of its press.
        let mut ran = false;
        if !self.pending.is_empty() {
            if let Err(error) = self.drain(&mut ran) {
                self.base.record(Err(error));
                return -1;
            }
        }
        match self.base.report_layout(report) {
            0 if ran => 1,
            result => result,
        }
    }

    fn run_shown(&mut self, ran: &mut bool, delivered: &mut bool) -> bool {
        match self.run(ran, delivered) {
            Ok(Verdict::WrongSession | Verdict::StaleGeneration | Verdict::Dropped) => true,
            result => self.base.record(result.map(|_| ())),
        }
    }

    fn take(&mut self, accessible: bool) -> *mut c_void {
        let result = self
            .base
            .engine()
            .and_then(|e| self.images.take_with_access(&mut e.engine, accessible));
        self.finish_take(result)
    }

    #[cfg(feature = "reports")]
    fn take_paired(&mut self, accessible: bool) -> *mut c_void {
        let result = self.base.engine().and_then(|e| {
            self.images
                .take_paired_with_access(&mut e.engine, accessible)
        });
        self.finish_take(result)
    }

    fn finish_take(&mut self, result: Result<Option<scene::Revision>, String>) -> *mut c_void {
        match result {
            Ok(r) => {
                if r.is_some() || !self.images.producer.taken {
                    self.unpublished_edits.clear();
                }
                r.map_or(ptr::null_mut(), |r| Box::into_raw(Box::new(r)).cast())
            }
            Err(error) => {
                self.base.record(Err(error));
                ptr::null_mut()
            }
        }
    }
}

fn post_error(verdict: Verdict) -> String {
    format!("post {verdict:?}; retry input when the queue has room")
}

/// Construct the development resident and its image publication as one owner.
pub fn resident_image_session(
    id: u64,
    engine: impl FnOnce() -> Result<CoreEngine, String>,
) -> Result<*mut c_void, String> {
    let mut session = ImageSession::build::<false>(id, engine)?;
    session.base.keep_turns();
    Ok(session.into_raw())
}

unsafe fn capture(s: &mut ImageSession) -> *mut ShownIdentity {
    let raw = captured::capture_shown(&mut s.base);
    if !raw.is_null() {
        s.shown = Some(*raw);
    }
    raw
}

/// # Safety
/// Records and arena are readable; the session is exclusive. Called on a posted host turn.
unsafe fn sizes(
    s: &mut ImageSession,
    records: *const scene::NaturalImageSize,
    n: usize,
    arena: *const u8,
    len: usize,
) -> bool {
    return_if!(n == 0 => true);
    // A batch of cleared sources has an empty arena, which may be null.
    let sizes = match image_sizes::decode_image_sizes(records, n, arena, len) {
        Ok(sizes) => sizes,
        Err(message) => return s.base.record(Err(message.into())),
    };
    let v = s.base.engine().ok().map_or(Verdict::Ended, |e| {
        s.images.sizes::<0>(&mut e.engine, &sizes)
    });
    s.base.record(match v {
        Verdict::Accepted | Verdict::Idle | Verdict::Dropped => Ok(()),
        v => Err(format!(
            "image size {v:?}; report positive finite dimensions for the shown source, or zero for a cleared one"
        )),
    })
}
/// # Safety
/// A live exclusive image session and readable shown target on its owning thread.
/// Copy the borrowed UTF-8 during each callback without re-entering the session.
#[no_mangle]
pub unsafe extern "C" fn exact_images_ahead(
    raw: *mut c_void,
    list: u32,
    picture: *const Target,
    forward: bool,
    context: *mut c_void,
    emit: extern "C" fn(*mut c_void, *const u8, usize),
) {
    let s = &mut *raw.cast::<ImageSession>();
    let target = *picture;
    let shown = s.images.producer.snapshot();
    let Some(port) = shown.item(list) else { return };
    if shown.header.revision != target.revision
        || shown.inert(target.node)
        || !shown
            .item(target.node)
            .is_some_and(|p| p.node.generation == target.generation)
        || port.node.flags & scene::flag::SCROLLS == 0
    {
        return;
    }
    let Ok(owner) = s.base.engine() else { return };
    if !owner
        .engine
        .image_scroll_visible(list, port.node.generation)
        || owner.engine.node_generation(target.node) != Some(target.generation)
    {
        return;
    }
    if let Some(urls) = owner.engine.next_image_sources(list, target.node, forward) {
        for url in urls {
            emit(context, url.as_ptr(), url.len());
        }
    }
}

/// # Safety
/// Image consumer and count are live; bytes last until its next apply.
#[no_mangle]
pub unsafe extern "C" fn exact_images_snapshot_source(
    raw: *const c_void,
    node: u32,
    count: *mut usize,
) -> *const u8 {
    let value = (*raw.cast::<snapshot::Held>())
        .scene
        .row::<scene::ImageSource>(node)
        .map_or("", |(_, s)| s.as_str());
    *count = value.len();
    value.as_ptr()
}

#[cfg(any(feature = "reports", test))]
const SKIP_EARLIER_INPUT: u8 = 1;
#[cfg(any(feature = "reports", test))]
const KERNEL_SLOT_ONLY: u8 = 2;
#[cfg(any(feature = "reports", test))]
const REFUSE_DROPPED_SCROLL: u8 = 3;
#[cfg(any(feature = "reports", test))]
const ALLOW_OLD_SCROLL: u8 = 4;

#[cfg(any(feature = "reports", test))]
unsafe fn scroll_input<const SEED: u8>(
    s: &mut ImageSession,
    session: u64,
    target: *const Target,
    offset: f64,
    maximum: f64,
    completed: bool,
) -> bool {
    let t = *target;
    let header = s.images.producer.snapshot().header;
    if session != header.session || !offset.is_finite() || !maximum.is_finite() || maximum < 0. {
        return s.base.record(Err(
            "invalid image scroll; report a finite offset and valid range from the current session"
                .into(),
        ));
    }
    if SEED != SKIP_EARLIER_INPUT {
        if let Err(error) = s.drain(&mut false) {
            return s.base.record(Err(error));
        }
    }
    let result = s.base.engine().and_then(|e| {
        let resolved = if SEED == KERNEL_SLOT_ONLY {
            e.engine.node_generation(t.node) == Some(t.generation)
        } else if SEED == ALLOW_OLD_SCROLL {
            s.images.scroll_target::<true>(&e.engine, t)?
        } else {
            s.images.scroll_target::<false>(&e.engine, t)?
        };
        let (record, value) = exact_engine_api::scroll_observation(
            session,
            header.generation,
            t,
            offset,
            maximum,
            completed,
        );
        Ok(e.engine.image_scroll(record, value, resolved))
    });
    match result {
        Ok(Verdict::Accepted | Verdict::Idle) => s.base.run(),
        Ok(Verdict::Dropped) if SEED != REFUSE_DROPPED_SCROLL => true,
        Ok(v) => s
            .base
            .record(Err(format!("scroll {v:?}; inspect the engine record"))),
        Err(error) => s.base.record(Err(error)),
    }
}

#[cfg(test)]
#[path = "../export.rs"]
mod export;

#[cfg(not(exact_apple_canvas))]
mod entries;
#[cfg(not(exact_apple_canvas))]
pub use entries::selected::*;
#[cfg(all(test, not(feature = "shown-archive")))]
#[path = "../tests/scroll/check.rs"]
mod scroll_tests;

#[cfg(all(test, exact_native, not(feature = "reports")))]
mod input_order_tests;

impl ImageSession {
    fn field_edit_queued(&mut self, target: Target) -> bool {
        use exact_core_scene::{Observed, Phase};
        let edited = (target.node, target.generation);
        self.pending.iter().any(|pending| match pending {
            pending if pending.edited().is_some() => pending.edited() == Some(edited),
            Pending::Engine(input) => match input.event() {
                Event::Text { node, .. } if *node == target.node => {
                    self.base.engine().is_ok_and(|loaded| {
                        loaded
                            .engine
                            .node_generation(*node)
                            .is_none_or(|generation| generation == target.generation)
                    })
                }
                Event::Observed { record, .. } => {
                    record.session == self.images.producer.snapshot().header.session
                        && record.node == target.node
                        && record.node_generation == target.generation
                        && matches!(
                            (Observed::of(record.kind), Phase::of(record.phase)),
                            (
                                Some(Observed::Value),
                                Some(Phase::Began | Phase::Changed | Phase::Completed)
                            ) | (Some(Observed::Composition), Some(Phase::Completed))
                        )
                }
                _ => false,
            },
            _ => false,
        }) || self.unpublished_edits.contains(&edited)
            || self.base.field_edit_queued(target)
    }
}

#[cfg(all(test, not(exact_apple_canvas)))]
mod report_identity_tests;
