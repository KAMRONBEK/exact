//! Format-6 Contract sessions at the engine boundary.
#![cfg_attr(exact_core_no_std, no_std)]
#![forbid(unsafe_code)]
extern crate alloc;
use alloc::{
    borrow::ToOwned,
    boxed::Box,
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};

#[cfg(not(exact_core_no_std))]
pub mod app;
#[cfg(not(exact_core_no_std))]
pub use app::{ExactApp, NavSnapshot, WindowWaker, NAV_SNAPSHOT_SCHEMA};
#[cfg(all(exact_native, exact_dialog_backdrop))]
mod backdrops;
#[cfg(any(exact_native, exact_engine_development))]
mod bar;
mod border;
#[cfg(any(exact_native, exact_box_paint))]
mod box_paint;
#[cfg(any(test, exact_platform_paint))]
mod gradient;
#[cfg(exact_platform_paint)]
pub use gradient::mix_gradient;
#[cfg(all(exact_native, exact_android_slider))]
mod slider_parts;
pub use border::inset_rgba;
mod carried;
#[cfg(not(exact_core_no_std))]
mod clock_arm;
mod covered;
mod data;
#[cfg(all(exact_native, any(exact_page_keyframes, not(target_os = "android"))))]
mod page_motion;
#[cfg(exact_visible_visits)]
mod presented;
#[cfg(any(
    not(exact_core_product),
    exact_mac_key_groups,
    exact_control_focus,
    exact_focus_groups,
    target_os = "linux"
))]
pub mod recovery;
pub mod sounds;
#[cfg(test)]
mod table_decode_tests;
#[cfg(not(exact_core_no_std))]
pub use data::stream;
pub use data::Capability;
#[cfg(feature = "clipboard-order")]
pub use data::ClipboardWrite;
pub use exact_core_plan::Picture;

/// The source declared by the live owner of a one-shot HTTP capability.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HttpOwner<'a> {
    Resource(&'a str),
    Mutation(&'a str),
}

#[cfg(exact_engine_development)]
mod canonical;
#[cfg(exact_engine_development)]
pub use canonical::{CanonicalCore, CanonicalCoreOptions};
#[cfg(all(feature = "ssr", exact_dynamic_host))]
pub mod style_snapshot;
#[cfg(all(feature = "ssr", exact_dynamic_host))]
pub use style_snapshot::{
    project_static_snapshot, project_static_snapshot_at, project_static_snapshot_indexed,
    DevStyleSnapshot, IndexTables, PlanIndex, SsrCollection, SsrCollectionRow, SsrEvalOutcome,
    SsrInstanceStep, SsrNode, SsrViewId,
};
#[cfg(exact_engine_development)]
mod development;
#[cfg(all(exact_native, not(exact_core_no_std)))]
mod dialogs;
#[cfg(any(exact_engine_development, exact_phone_saves))]
mod presentation_edit;
#[cfg(not(exact_core_no_std))]
pub use clock_arm::{ParkedInput, PostedInputs};
#[cfg(exact_live_streams)]
pub use data::events::{StreamCommand, StreamInput, StreamTurn};
#[cfg(exact_engine_development)]
pub use development::{
    Compiled, Declaration, Detail, Exclusion, Hit, MenuMiss, Place, SelectionMount, SourceSites,
};
#[cfg(not(exact_core_no_std))]
pub use exact_core_plan::{
    app_sources, back_guards_required, deferred_evaluation_order, derive_evaluation_order,
    dialog_commands_required, has_app_sources, never_wakes, resource_evaluation_order, ActionHook,
};
pub use exact_engine_api::DEFAULT_VIEWPORT;
#[cfg(all(exact_canvas_draw, feature = "canvas-draw", not(exact_core_no_std)))]
mod draw_records;
#[cfg(all(exact_canvas_draw, feature = "canvas-draw", not(exact_core_no_std)))]
mod draw_resources;
#[cfg(all(exact_canvas_draw, feature = "canvas-draw", not(exact_core_no_std)))]
mod drawing;
#[cfg(all(exact_canvas_draw, feature = "canvas-draw", not(exact_core_no_std)))]
pub use drawing::{
    requires_draws, CanvasBinding, CoreDrawing, DrawingCapability, DrawingPresentation,
};
#[cfg(feature = "ibex-carrier")]
pub mod ibex_carrier;
#[cfg(not(exact_core_no_std))]
mod image_sizes;
#[cfg(not(exact_core_no_std))]
pub use image_sizes::{CaptionAxis, ImageNodeRow, VectorNodeRow};
#[cfg(any(not(exact_core_product), exact_canvas_capture))]
mod canvas_capture;
#[cfg(all(not(exact_core_no_std), feature = "typed-drag"))]
pub mod drag;
#[cfg(any(exact_native, all(feature = "form-controls", not(exact_core_no_std))))]
pub mod forms;
#[cfg(any(not(exact_core_product), exact_canvas_capture))]
pub use canvas_capture::CanvasCapture;
#[cfg(not(exact_core_no_std))]
mod host_commands;
#[cfg(all(
    exact_native,
    any(exact_android_frames, exact_document_commands),
    not(exact_core_no_std)
))]
pub use host_commands::FrameCommand;
#[cfg(all(
    not(exact_core_no_std),
    any(not(exact_core_product), exact_reveal_results)
))]
pub use host_commands::TicketTarget;
#[cfg(not(exact_core_no_std))]
pub use host_commands::{
    scroll_delta, EditorCommand, HostCommand, RangeMode, ReplacementSelection, RevealPosition,
    ShareRequest, TextRange, TextReplacement, NO_DOCUMENT_SCROLLER,
};
#[cfg(any(exact_geometry_observers, feature = "text-cuts"))]
mod content_box;
#[cfg(exact_live_reads)]
mod feeds;
#[cfg(feature = "choice-rows")]
mod group_rows;
mod input;
#[cfg(feature = "choice-rows")]
pub use group_rows::{GroupRows, Reach, RowPlace, Stop};
#[cfg(feature = "intersections")]
mod intersections;
mod journal;
#[cfg(exact_later_rows)]
mod later;
#[cfg(not(exact_core_no_std))]
mod lifecycle;
#[cfg(feature = "pull-refresh")]
mod pull_refresh;
#[cfg(any(exact_geometry_observers, feature = "intersections"))]
mod root_margin;
#[cfg(feature = "pull-refresh")]
pub use pull_refresh::PullState;
#[cfg(any(all(exact_native, exact_snap_changes), feature = "scroll-rests"))]
mod scroll_rests;
#[cfg(not(exact_core_no_std))]
pub use lifecycle::{CoreLifecycle, Lifecycle, LifecycleDialogs, LifecyclePublisher};
#[cfg(any(all(exact_native, exact_popover_anchor), not(exact_core_no_std)))]
mod anchors;
#[cfg(any(
    all(exact_native, exact_field_decorations),
    feature = "field-decorations"
))]
#[path = "native/decorations.rs"]
mod decorations;
#[cfg(exact_native)]
mod native;
#[cfg(any(exact_orientationlock, feature = "development"))]
pub mod orientation;
#[cfg(not(exact_core_no_std))]
mod origin_hooks;
#[cfg(all(
    not(exact_core_no_std),
    any(exact_point_reads, not(exact_core_product))
))]
mod point_reads;
#[cfg(all(
    not(exact_core_no_std),
    any(exact_point_reads, not(exact_core_product))
))]
pub use state::ShownLayer;
mod publication;
mod publish;
#[cfg(all(
    not(exact_core_no_std),
    any(not(exact_core_product), exact_text_ranges)
))]
mod range_commits;
#[cfg(all(
    not(exact_core_no_std),
    any(not(exact_core_product), exact_text_ranges)
))]
pub use range_commits::RangeCommit;
#[cfg(all(not(exact_core_no_std), any(not(exact_core_product), exact_activities)))]
mod activity_sends;
#[cfg(all(not(exact_core_no_std), any(not(exact_core_product), exact_activities)))]
pub use activity_sends::ActivitySend;
#[cfg(exact_motion_results)]
mod motion_results;
#[cfg(not(exact_native))]
mod publisher;
mod refusal;
#[cfg(any(exact_native, not(exact_core_no_std)))]
mod reorder;
#[cfg(any(not(exact_core_product), exact_reveal_results))]
mod reveal_results;
#[cfg(not(exact_core_no_std))]
mod root_state;
#[cfg(all(
    not(exact_core_no_std),
    any(not(exact_core_product), exact_shared_settings)
))]
mod shared_settings;
#[cfg(any(not(exact_core_product), exact_swipe_toggles))]
mod swipe_toggles;
#[cfg(any(exact_native, not(exact_core_no_std)))]
mod transfer;
#[cfg(all(feature = "development", not(exact_core_no_std)))]
pub use carried::Offered;
#[cfg(not(exact_core_no_std))]
pub use reorder::{ListAnchor, ListDestination, ReorderPart};
#[cfg(any(
    not(exact_core_product),
    exact_orientationlock,
    exact_wakelock,
    exact_window_requests,
    exact_point_reads,
    feature = "development"
))]
mod screen;
#[cfg(all(test, exact_engine_development))]
mod screen_tests;
#[cfg_attr(exact_core_no_std, path = "stacking_absent.rs")]
mod stacking;
mod state;
#[cfg(exact_native)]
mod tab_bar;
mod taken;
mod viewport;
#[cfg(any(exact_wakelock, exact_window_requests, feature = "development"))]
mod wake;
#[cfg(any(exact_window_requests, feature = "development"))]
mod window_requests;
pub use refusal::ActionRefusal;
use state::*;
pub use viewport::KeyboardPolicy;
use viewport::{after, layout_refusal, release_room, sample};
#[cfg(all(feature = "painted-motion", not(exact_core_no_std)))]
mod painted_motion;
mod routing;
pub use routing::{checked as session_routes, link as link_routes};
#[cfg(not(exact_core_no_std))]
mod sites;
#[cfg(not(exact_core_no_std))]
mod submit;
#[cfg(all(exact_native, not(exact_core_no_std)))]
pub use submit::{ends_held_state, ExternalHrefOutcome, GONE};
#[cfg(not(exact_core_no_std))]
mod terminal_companion;
#[cfg(not(exact_core_no_std))]
pub use carried::{spin_to, SpinFacts, WidgetFacts};
#[cfg(not(exact_core_no_std))]
pub mod terminal_height;
#[cfg(not(exact_core_no_std))]
pub mod terminal_menus;
#[cfg(not(exact_core_no_std))]
mod terminal_motion;
#[cfg(not(exact_core_no_std))]
mod terminal_reload;
#[cfg(feature = "text-cuts")]
pub use content_box::Cuts;
#[cfg(feature = "box-sizes")]
pub use content_box::Sizes;
#[cfg(not(exact_core_no_std))]
pub use exact_core_plan::CarryReport;
#[cfg(feature = "intersections")]
pub use intersections::{Intersection, Observer};
#[cfg(not(exact_core_no_std))]
#[cfg(not(any(target_os = "android", target_os = "ios", exact_no_scene_colours)))]
pub use publication::HeldLooks;
#[cfg(all(feature = "gtk-video", not(exact_core_no_std)))]
pub use terminal_companion::VideoFacts;
#[cfg(not(exact_core_no_std))]
pub use terminal_companion::{
    fit_field, ActiveDescendant, DesktopCommand, FieldDecoration, FieldPreferences, ParagraphFacts,
    SnapFacts, TerminalCompanion, TerminalNodeMeta, TerminalSurfaceSample,
};
#[cfg(all(feature = "desktop-audio", not(exact_core_no_std)))]
pub use terminal_companion::{AudioEvent, AudioTrack, VideoPart};
#[cfg(feature = "pointer-events")]
pub use terminal_companion::{PointerHandlers, PointerSample};
#[cfg(all(feature = "painted-motion", not(exact_core_no_std)))]
pub use terminal_motion::{compose_pose, pose_origin, resting_pose};
#[cfg(not(exact_core_no_std))]
pub use terminal_motion::{MotionStyle, TimelineStyle};

use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use exact_core::layout_seam::{Constraints, LayoutRefusalKey, LayoutRetirement, SessionInputs};
use exact_core::scene_delta::{StringProperty, TextNode};
use exact_core::style_ir::BodyFont;
use exact_core::{CoreVerdict, RefusalCause, SlotId};
use exact_core_plan::vocab::{NodeType, PropId};
use exact_core_plan::{Admitted, IntoPlan, Links, Session};
use exact_engine_api::*;
use exact_location::Reason;
use exact_plan::{EventKind, Plan, SlotsId, Value};
#[cfg(exact_native)]
use exact_scene::Producer;
use exact_scene::{Entry, Kind, Presentation, Target};

const QUEUE_BOUND: usize = 16;

/// The revision builder. A native product holds platform composition text in the tables it
/// publishes, so it compares whole projections; every other builds each revision from the
/// rows its turn changed.
#[cfg(exact_native)]
type Scene = Producer;
#[cfg(not(exact_native))]
type Scene = publisher::Publisher;

/// A fixed product carries the paragraph mode only with its vertical presenter.
pub const fn vertical_text_bit(mode: u8) -> u32 {
    if cfg!(exact_vertical_text) {
        (mode as u32) << 2
    } else {
        0
    }
}

/// Whether a product's plan, by its links, can create, remove or move nodes after boot or
/// change its route: the engine's `EDITS` selection.
pub const fn edits(links: &Links) -> bool {
    links.regions.is_some() || links.routes.is_some()
}

/// Whether a product's plan, by its links, declares a router: the engine's `ROUTES`
/// selection. A plan with a region and no router can move nodes but never changes its route.
pub const fn routes(links: &Links) -> bool {
    links.routes.is_some()
}

/// The core's scene, layout and demand work counters.
pub type Counters = (
    exact_core::scene_delta::CoreCounters,
    exact_core::layout_seam::LayoutCounters,
    exact_core::demand::DemandCounters,
);

#[cfg(all(exact_native, not(exact_core_no_std)))]
#[derive(PartialEq)]
enum NativeDelivery {
    Ordinary,
    /// Ends a use of a control that took input when this was posted.
    Finish,
    /// A later opening of the bound dialog reached the screen first.
    RetiredClose,
}

struct QueuedInput {
    arrival_ms: Option<f64>,
    event: Event,
    #[cfg(any(exact_native, exact_engine_development))]
    secure: bool,
    #[cfg(not(exact_core_no_std))]
    captured: bool,
    #[cfg(all(exact_native, not(exact_core_no_std)))]
    delivery: NativeDelivery,
    #[cfg(not(exact_core_no_std))]
    wake: Option<(ArmedDeadline, f64)>,
    #[cfg(not(exact_core_no_std))]
    arrival: Option<Arrival>,
    #[cfg(not(exact_core_no_std))]
    order: clock_arm::PostedOrder,
}

/// `DATA` is the product's source selection, fixed at compile time: a product without
/// sources instantiates no source, fetch or reply code through any entry. `EDITS` is
/// whether the plan can create, remove or move a node after boot or change its route (it
/// has a region or a router, [`edits`]): a product without links no structural revision
/// builder and no index of keyed rows, and publishes rows updated in place alone from the
/// delta. `ROUTES` is whether the plan declares a router ([`routes`]): a product without
/// links no route code, whatever regions it has.
pub struct CoreEngine<
    const DATA: bool = true,
    const EDITS: bool = true,
    const ROUTES: bool = true,
    const SELECT: u32 = { u32::MAX },
> {
    /// The compiler publication. After a design edit, string IDs held by the
    /// running session must be resolved in that session's own plan.
    plan: exact_core_plan::PlanRef,
    /// The plan as construction admitted it, with the links of the product. Open boots it.
    admitted: Admitted<DATA, SELECT>,
    session: Option<Session<DATA, SELECT>>,
    #[cfg(exact_list_text)]
    held_rows: Option<exact_core_plan::HeldRows>,
    /// This window's handle on the store its app shares.
    #[cfg(all(
        not(exact_core_no_std),
        any(not(exact_core_product), exact_shared_settings)
    ))]
    shared_settings: Option<alloc::sync::Arc<shared_settings::Shared>>,
    #[cfg(all(not(exact_core_no_std), feature = "typed-drag"))]
    drag_owner: Option<drag::Owner>,
    /// The release queue of a session a launch booted and the routes table refused.
    closed: Option<LayoutRetirement>,
    /// True once `retire_step` has begun closing this engine.
    retired: bool,
    url: String,
    queue: VecDeque<QueuedInput>,
    #[cfg(exact_back_fence_active)]
    back_fences: (u64, Vec<(u64, Option<u64>)>),
    #[cfg(not(exact_core_no_std))]
    receiver: submit::Receiver,
    reply_epoch: Option<reply_authority::ReplyEpoch>,
    window: WindowState,
    host: HostConfig,
    log: TurnLog,
    timing: ClockState,
    view: PublicationState<SELECT>,
    kept: Option<Box<KeptStore>>,
    #[cfg(all(exact_kept_mutations, not(exact_core_no_std)))]
    kept_mutations: Box<kept_mutations::Local>,
    /// Present in the engine of a document that a server renders for a request.
    #[cfg(feature = "ssr")]
    pub document: Option<Box<data::DocumentReads>>,
    /// The mounted wake holders and the result committed with them (LLP 1172.008.001).
    #[cfg(any(exact_wakelock, feature = "development"))]
    wake: wake::Holders,
    #[cfg(any(exact_window_requests, feature = "development"))]
    window_requests: Option<Box<window_requests::Window>>,
    #[cfg(any(exact_orientationlock, feature = "development"))]
    orientation: orientation::Holders,
    #[cfg(not(exact_core_no_std))]
    calls: CallMetrics,
    #[cfg(not(exact_core_no_std))]
    inspect: InspectionState,
    #[cfg(test)]
    tests: TestState,
}

#[cfg(exact_world_models)]
pub use data::ModelSend;
pub use data::SurfaceMessage;

/// Opt-in virtualized list row-pair matcher callback (`LLP 1251.000`, P9).
/// Installed only by Apple list constructors so `CoreEngine` never statically references
/// `exact_scene::row_pairs::collect_from_revision` or looks up rows in non-list builds.
#[cfg(not(target_os = "android"))]
#[derive(Clone, Copy)]
pub struct RowPairConfig {
    pub collect: fn(
        &exact_scene::Tables,
        Option<&exact_core::scene_names::PublishedRows>,
        &exact_core::scene_names::NodeNumbers,
        &[u32],
        &exact_scene::Revision,
    ) -> Vec<exact_scene::Replace>,
}

/// Default Apple list row-pair collector (`LLP 1251.000`).
/// Kept out of `CoreEngine` publication paths and referenced only through `RowPairConfig`
/// from Apple list entry points so `-dead_strip` eliminates both the matcher and row
/// lookups from `apps/hello` and `apps/notes` (`P9`).
#[cfg(not(target_os = "android"))]
pub fn collect_core_row_pairs(
    held: &exact_scene::Tables,
    held_rows: Option<&exact_core::scene_names::PublishedRows>,
    held_numbers: &exact_core::scene_names::NodeNumbers,
    list_parents: &[u32],
    rev: &exact_scene::Revision,
) -> Vec<exact_scene::Replace> {
    let Some(rows) = held_rows else {
        return exact_scene::row_pairs::collect_from_revision(held, rev, list_parents, None);
    };
    exact_scene::row_pairs::collect_indexed(held, rev, list_parents, &|number| {
        rows.index(held_numbers.id(number)?)
    })
}

#[cfg(not(target_os = "android"))]
impl RowPairConfig {
    pub const DEFAULT: Self = Self {
        collect: collect_core_row_pairs,
    };
}

#[cfg(not(target_os = "android"))]
impl core::fmt::Debug for RowPairConfig {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("RowPairConfig(..)")
    }
}

/// What a host supplies at construction: its viewport, the styled text measurement the
/// platform engine also receives, and the kernel text-style column its platform shows.
pub struct HostInputs {
    pub viewport: Viewport,
    pub platform: Box<dyn exact_scene::text::StyledPlatform>,
    pub column: exact_core_plan::StyleColumn,
}

impl CoreEngine {
    /// A delivered plan gets its evaluator and launch roots from the dynamic reader.
    #[cfg(exact_dynamic_host)]
    pub fn new(plan: impl IntoPlan, id: u64, host: HostInputs) -> Result<Self, String> {
        Self::new_with_mask(plan, id, host, !0)
    }

    /// Like [`CoreEngine::new`], masking dynamic link property flags (e.g. stripping
    /// `exact_core_plan::IMAGES` when a host builds without image encoding).
    #[cfg(exact_dynamic_host)]
    pub fn new_with_mask(
        plan: impl IntoPlan,
        id: u64,
        host: HostInputs,
        allow_mask: u32,
    ) -> Result<Self, String> {
        use exact_core_plan::{tabs, TABS};
        let input = plan.into_input();
        let links = exact_core_link::dynamic(host.column);
        // Whether it declares a tab is its routes' to say, once.
        let property_mask = (links.property_mask & allow_mask) & !TABS | tabs(input.plan());
        let links = Links {
            property_mask,
            ..links
        };
        Self::selected(input, id, host, links)
    }

    /// A built plan uses the evaluator and launch roots generated for it.
    pub fn selected(
        plan: impl IntoPlan,
        id: u64,
        host: HostInputs,
        links: Links,
    ) -> Result<Self, String> {
        Self::product(plan, id, host, links)
    }
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// Dispatch an input that has left the queue, after the work due before it. `accepts` then
    /// says whether a companion's published target still takes it.
    fn run_input(
        &mut self,
        #[cfg_attr(exact_core_no_std, allow(unused_mut))] mut queued: QueuedInput,
        #[cfg(exact_back_fence_active)] back_fence: Option<Option<u64>>,
        #[cfg(not(exact_core_no_std))] accepts: Option<&dyn Fn(&Self) -> bool>,
    ) -> Verdict {
        #[cfg(all(exact_native, exact_host_appkit))]
        if let Event::Native {
            kind: exact_scene::NativeEvent::Key,
            ..
        } = &queued.event
        {
            self.window.prevented_key = None;
        }
        #[cfg(exact_dispatch_receipt)]
        {
            self.receiver.dispatched = Verdict::Idle;
        }
        #[cfg(not(exact_core_no_std))]
        if let Some((arm, end)) = queued.wake {
            return self.fire_deadline(arm, end);
        }
        if self.session.is_none() && matches!(queued.event, Event::Clock { .. }) {
            return Verdict::Ended;
        }
        #[cfg(not(exact_core_no_std))]
        let due_verdict = if queued.arrival.is_some() {
            self.settle_timed_arrival(&mut queued.arrival, queued.order)
        } else {
            Verdict::Accepted
        };
        #[cfg(exact_core_no_std)]
        let due_verdict = Verdict::Accepted;
        if DATA || const { SELECT & exact_core_plan::TIMERS != 0 } {
            if let Some(arrival) = queued.arrival_ms {
                self.live_due(arrival);
            }
            if let Event::Clock { by_ms } = queued.event {
                if let Some(verdict) = self.clock_due(by_ms) {
                    #[cfg(not(exact_core_no_std))]
                    self.finish_timed_arrival(false);
                    return verdict;
                }
            }
        }
        // A companion judges the frames of its own scene.
        #[cfg(all(exact_native, not(exact_core_no_std)))]
        let lives = accepts.is_some() || self.outlives_refusal(&mut queued.event);
        // The due work above can cover, disable or remove the input's target.
        #[cfg(not(exact_core_no_std))]
        let admitted = match queued.event {
            #[cfg(exact_native)]
            _ if !lives || queued.delivery == NativeDelivery::RetiredClose => Err(Verdict::Dropped),
            #[cfg(exact_native)]
            Event::Shown { input, .. }
                if queued.delivery == NativeDelivery::Finish && self.finishes_use(&input) =>
            {
                Ok(*input)
            }
            event => self.admit_shown_input(event, queued.captured),
        };
        #[cfg(not(exact_core_no_std))]
        let mut event = match admitted {
            Ok(event) => event,
            Err(verdict) => return self.refuse_input(verdict, due_verdict),
        };
        #[cfg(not(exact_core_no_std))]
        if accepts.is_some_and(|accepts| !accepts(self)) {
            return self.refuse_input(Verdict::Dropped, due_verdict);
        }
        #[cfg(exact_core_no_std)]
        let mut event = queued.event;
        let input = if let Event::Shown {
            revision,
            generation,
            input,
        } = &mut event
        {
            let node = match **input {
                Event::Press { node }
                | Event::MousePress { node, .. }
                | Event::Text { node, .. }
                | Event::Field { node, .. } => node,
                _ => return self.refuse_input(Verdict::Dropped, due_verdict),
            };
            let target = exact_scene::Target::new(*revision, node, *generation);
            if !self.accepts_shown(target, input) {
                return self.refuse_input(Verdict::Dropped, due_verdict);
            }
            input.as_mut()
        } else {
            &mut event
        };
        #[cfg(any(exact_native, exact_engine_development))]
        let secure = queued.secure || self.secure(input);
        // A masked key cannot reproduce the action when the test reopens this turn.
        #[cfg(exact_engine_development)]
        if secure && matches!(input, Event::Key { .. }) {
            return self.refuse_input(Verdict::AppRefused, due_verdict);
        }
        #[cfg(exact_engine_development)]
        let mut dev_aimed = self.dev_aim_input(input);
        #[cfg(exact_back_fence_active)]
        if let Some(want) = back_fence {
            #[cfg(exact_native)]
            let blocked = self.has_pending_dialog_show();
            #[cfg(not(exact_native))]
            let blocked = false;
            if blocked || (ROUTES && want.is_some_and(|w| self.back_top_visit() != Some(w))) {
                self.receiver.dispatched = Verdict::Dropped;
                return self.refuse_input(Verdict::Dropped, due_verdict);
            }
        }
        #[cfg(all(feature = "app-modules", not(exact_core_no_std)))]
        let origin = {
            // AppKit itself says whether a person is behind a call. It needs only the element.
            let person = cfg!(exact_host_appkit)
                || queued.captured && queued.order == clock_arm::PostedOrder::Arrival;
            (person && !self.plan.modules.is_empty())
                .then(|| self.person_behind(input))
                .flatten()
        };
        #[cfg(all(exact_native, feature = "app-modules", exact_names_issuers))]
        let issuer = self.issuing_action(input);
        let mut writes = Vec::new();
        #[cfg(any(exact_native, exact_engine_development))]
        self.start_password_turn();
        let verdict = self.dispatch_event(
            input,
            &mut writes,
            #[cfg(exact_engine_development)]
            dev_aimed.as_mut().map(|(detail, _)| detail),
        );
        #[cfg(exact_dispatch_receipt)]
        {
            self.receiver.dispatched = verdict;
        }
        #[cfg(not(exact_core_no_std))]
        self.finish_timed_arrival(verdict == Verdict::Accepted);
        #[cfg(any(exact_native, exact_engine_development))]
        if secure {
            let edit = input::mask(&mut event);
            if const { input::fields::typed(SELECT) } {
                let passwords = self.log.passwords.get_or_insert_default();
                passwords.edit = Some(edit);
                #[cfg(exact_engine_development)]
                if let (input::SecureEdit::Text, Some((_, old))) = (edit, &dev_aimed) {
                    passwords.records.extend(
                        old.iter()
                            .filter(|(name, value)| {
                                value.starts_with('[') && writes.iter().any(|w| w.slot == *name)
                            })
                            .cloned(),
                    );
                }
            } else {
                for write in &mut writes {
                    write.value = format!("\"{}\"", input::MASKED);
                }
            }
        }
        #[cfg(not(exact_core_no_std))]
        let arrival = queued.arrival;
        #[cfg(exact_core_no_std)]
        let arrival = None;
        let verdict = self.record_with_arrival(Cause::Event(event), verdict, writes, arrival);
        #[cfg(all(feature = "app-modules", not(exact_core_no_std)))]
        if let Some(origin) = origin.filter(|_| verdict == Verdict::Accepted) {
            let turn = self.log.turns.last().expect("recorded input");
            self.calls
                .activated
                .extend(turn.released.iter().map(|&ticket| (ticket, origin)));
        }
        #[cfg(all(exact_native, feature = "app-modules", exact_names_issuers))]
        if let Some(name) = issuer.filter(|_| verdict == Verdict::Accepted) {
            let released = &self.log.turns.last().expect("recorded input").released;
            let named = released.iter().map(|&ticket| (ticket, name));
            self.calls.issuers.extend(named);
        }
        #[cfg(exact_engine_development)]
        if let Some((input, old)) = dev_aimed {
            self.describe_last_turn(input, old, secure);
        }
        if due_verdict != Verdict::Accepted {
            due_verdict
        } else {
            verdict
        }
    }

    /// Ends the turn of an input that is not dispatched. A failure of the work that was due
    /// before it is the turn's verdict.
    fn refuse_input(&mut self, refused: Verdict, due: Verdict) -> Verdict {
        #[cfg(not(exact_core_no_std))]
        self.finish_timed_arrival(false);
        if due == Verdict::Accepted {
            refused
        } else {
            due
        }
    }

    // A native reveal owns both the list window seek and the post-apply scroll.
    const HOST_REVEALS: bool = cfg!(all(
        any(exact_host_appkit, exact_list_reveals, target_os = "ios"),
        not(exact_core_no_std)
    )) && SELECT & exact_core_plan::HOST_COMMANDS != 0;

    /// Take the release queue of the open layout session when the product closes,
    /// after that of a launch the routes table refused.
    pub fn take_layout_retirement(&mut self) -> Option<LayoutRetirement> {
        let open = self
            .session
            .as_mut()
            .and_then(Session::take_layout_retirement);
        after(self.closed.take(), open)
    }

    /// A product built with its generated links; `DATA` is whether they select sources.
    pub fn product(
        plan: impl IntoPlan,
        id: u64,
        host: HostInputs,
        links: Links,
    ) -> Result<Self, String> {
        Self::product_with(plan, id, host, links, Admitted::new)
    }

    /// The app may reuse admission for this immutable input and these resolved links.
    pub fn product_with<P: IntoPlan>(
        shared: P,
        id: u64,
        host: HostInputs,
        mut links: Links,
        admit: impl FnOnce(P, Links) -> Result<Admitted<DATA, SELECT>, String>,
    ) -> Result<Self, String> {
        // Explicit product metrics can differ from the host's typography.
        links.style_column.get_or_insert(host.column);
        routing::link::<ROUTES>(&mut links);
        Self::with_admission(|| admit(shared, links), id, host)
    }

    /// Open an engine for a plan and links that were admitted before.
    pub fn with_admission(
        admit: impl FnOnce() -> Result<Admitted<DATA, SELECT>, String>,
        id: u64,
        host: HostInputs,
    ) -> Result<Self, String> {
        let column = exact_core_plan::vocab::column_index(host.column);
        let sample = sample(host.viewport)
            .map_err(LayoutRefusalKey::key)?
            .ok_or("use a representable viewport and body font")?;
        Self::build_shell(
            admit()?,
            id,
            |used| {
                let points = (DATA && used.contains_key("resource.exactViewport"))
                    .then_some([host.viewport.width, host.viewport.height]);
                WindowState::new(sample.0, sample.1, points)
            },
            HostConfig::new(viewport::measure_points::<SELECT>(host.platform), column),
        )
    }

    pub(crate) fn build_shell(
        admitted: Admitted<DATA, SELECT>,
        id: u64,
        make_window: impl FnOnce(&alloc::collections::BTreeMap<String, usize>) -> WindowState,
        host: HostConfig,
    ) -> Result<Self, String> {
        let (shared, links) = admitted.selection();
        let plan = &*shared;
        let used = admitted.used();
        // The location table refuses a routes table it cannot open, as the current engine's
        // constructor does; a product without a router links neither.
        if ROUTES && links.routes.is_some() && plan.router.is_some() {
            exact_core_route::canonical_url(plan, None).map_err(|e| e.to_string())?;
        }
        // Each construction has its own document generation, so no receipt, observation or
        // wrapped input another construction issued is admitted here.
        let mut epoch = reply_authority::ReplyEpoch::default();
        let generation = epoch.construction(id).stamp.scene_generation()?;
        let scene = Scene::new(id, generation)?;
        // Only a plan that can create, remove or move a node, or change its route, leaves
        // several deltas of nodes behind the shown snapshot: only its product links the fold.
        #[cfg(not(exact_native))]
        let scene = match EDITS || ROUTES {
            true => scene.fold_behind(),
            false => scene,
        };
        let tabs = links.property_mask & exact_core_plan::TABS != 0;
        if ROUTES && !tabs && exact_core_plan::tabs(plan) != 0 {
            return Err("routes.tab: regenerate the product links with its tabs".into());
        }
        let window = make_window(used);
        let reply_epoch = (DATA && exact_core_plan::uses_data(plan, used)).then_some(epoch.clone());
        let sites = publication::Sites::new(shared.clone(), used, links)?;
        let view = PublicationState::new(scene, generation, sites, plan, used);
        let log = TurnLog {
            #[cfg(any(exact_native, exact_engine_development))]
            passwords: match input::fields::typed(SELECT) && used.contains_key("prop.type") {
                true => input::fields::declared::<SELECT>(plan),
                false => None,
            },
            ..TurnLog::default()
        };
        Ok(Self {
            plan: shared.clone(),
            admitted,
            session: None,
            #[cfg(exact_list_text)]
            held_rows: None,
            #[cfg(all(
                not(exact_core_no_std),
                any(not(exact_core_product), exact_shared_settings)
            ))]
            shared_settings: None,
            #[cfg(all(not(exact_core_no_std), feature = "typed-drag"))]
            drag_owner: None,
            closed: None,
            retired: false,
            url: String::new(),
            queue: VecDeque::new(),
            #[cfg(exact_back_fence_active)]
            back_fences: (0, Vec::new()),
            #[cfg(not(exact_core_no_std))]
            receiver: submit::Receiver::new(epoch),
            reply_epoch,
            window,
            host,
            log,
            timing: ClockState::default(),
            #[cfg(feature = "ssr")]
            document: None,
            view,
            kept: None,
            #[cfg(all(exact_kept_mutations, not(exact_core_no_std)))]
            kept_mutations: Default::default(),
            #[cfg(any(exact_wakelock, feature = "development"))]
            wake: wake::Holders::of(plan),
            #[cfg(any(exact_window_requests, feature = "development"))]
            window_requests: window_requests::Window::of(plan),
            #[cfg(any(exact_orientationlock, feature = "development"))]
            orientation: orientation::Holders::of(plan),
            #[cfg(not(exact_core_no_std))]
            calls: CallMetrics::default(),
            #[cfg(not(exact_core_no_std))]
            inspect: InspectionState::default(),
            #[cfg(test)]
            tests: TestState::default(),
        })
    }

    /// Boot under `styles`, admitted with them as a product built with them is.
    #[cfg(test)]
    fn restyle(&mut self, styles: &'static exact_core_plan::StyleUnit) {
        let links = Links {
            styles: Some(styles),
            ..*self.admitted.links()
        };
        self.admitted = Admitted::new(self.plan.clone(), links).expect("the plan is admitted");
    }

    fn enqueue(&mut self, event: Event, _secure: bool, _captured: bool) -> Verdict {
        #[cfg(not(exact_core_no_std))]
        {
            self.push_input(
                event,
                _secure,
                _captured,
                None,
                clock_arm::PostedOrder::Arrival,
            )
        }
        #[cfg(exact_core_no_std)]
        {
            exact_engine_api::retire_waiting_edit(&mut self.queue, &event, |held| &held.event);
            if self.queue.len() == QUEUE_BOUND {
                return Verdict::QueueFull;
            }
            #[cfg(any(exact_native, exact_engine_development))]
            let secure = _secure || self.secure(&event);
            let arrival_ms = if DATA
                && self
                    .admitted
                    .links()
                    .data
                    .is_some_and(|links| links.has_schedule())
                && !matches!(event, Event::Clock { .. })
            {
                self.timing.clock.as_mut().map(|sample| sample())
            } else {
                None
            };
            self.queue.push_back(QueuedInput {
                arrival_ms,
                event,
                #[cfg(any(exact_native, exact_engine_development))]
                secure,
            });
            Verdict::Queued
        }
    }

    /// A widget can publish its natural size, and with it the first baseline of its text from its
    /// top, only for its accepted mount. A size without a baseline clears the last one.
    /// Hosts must also check their instance token before forwarding a callback.
    #[cfg(exact_native)]
    pub fn set_native_intrinsic(
        &mut self,
        target: exact_scene::Target,
        size: (f32, f32),
        baseline: Option<f32>,
    ) -> Verdict {
        if self.view.status.in_flight() {
            return Verdict::Dropped;
        }
        self.apply_native_size(target, Some(size), baseline)
    }

    /// Set the display grid before opening this session. Sibling scenes inherit it.
    pub fn set_border_grid(&mut self, grid: exact_core::style_ir::BorderGrid) {
        self.host.border_grid = Some(grid);
    }

    /// Supply the selected native view factories before opening the session.
    #[cfg(exact_native_measure)]
    pub fn set_native_view_measure(&mut self, measure: exact_core::layout_seam::NativeFit) {
        self.host.native_measure =
            Some(alloc::rc::Rc::new(exact_core::layout_seam::NativeMeasure {
                fit: measure,
                destination: Default::default(),
            }));
    }

    #[cfg(exact_native_measure)]
    pub fn bind_native_destination(
        &mut self,
        destination: Box<dyn exact_core::layout_seam::NativeDestination>,
    ) {
        let measure = self
            .host
            .native_measure
            .as_ref()
            .expect("native measurement link");
        measure.destination.replace(Some(destination));
    }

    /// Install a host preference store before the first open. A store is
    /// scoped to this engine, never shared implicitly between applications.
    #[cfg(not(exact_core_no_std))]
    pub fn set_root_settings(
        &mut self,
        store: alloc::sync::Arc<dyn exact_core_plan::RootSettings>,
    ) {
        self.admitted.set_root_settings(store);
    }

    /// The host chooses the subtitle style before opening its first window.
    #[cfg(all(target_os = "ios", exact_button_subtitles))]
    pub fn set_small_subtitle_scaling(&mut self, scales: bool) {
        self.host.measure.scales = scales;
    }

    /// Install the platform's fitted switch frame before the first open.
    #[cfg(exact_switch_control)]
    pub fn set_switch_size(&mut self, width: f32, height: f32) -> Result<(), &'static str> {
        use exact_core::layout_seam::point_units;
        let dimension = |points| {
            point_units(points)
                .ok()
                .filter(|&units| units > 0)
                .ok_or("supply a positive, finite switch frame in points")
        };
        self.host.switch_size = Some([dimension(width)?, dimension(height)?]);
        Ok(())
    }

    /// Opt-in native button caption sizing policy (`LLP 1258.003` D1).
    pub fn set_native_button_sizing(&mut self, enabled: bool) {
        self.host.native_button_sizing = enabled;
        if let Some(session) = self.session.as_mut() {
            session.set_native_button_sizing(enabled);
        }
    }

    /// Configure whether initial `open()` boots via `Router::launch_rooted` (secondary
    /// windows without parent or sibling tab history, `LLP 1212.003` D1).
    pub fn set_rooted(&mut self, rooted: bool) {
        self.window.rooted = rooted;
    }

    /// Boot a secondary window rooted solely at `url` via `Router::launch_rooted`
    /// (`LLP 1212.003` D1).
    pub fn open_rooted(&mut self, url: &str) -> Result<String, Refusal> {
        self.window.rooted = true;
        self.open(url)
    }

    /// Enable dynamic `Entry.backGuarded` computation on route entries (LLP 1212 D3).
    pub fn select_back_guards(&mut self) -> Result<(), String> {
        self.view.sites.back_guards = true;
        Ok(())
    }

    /// Preserve portable symbol roles and `app.forma` `icon|...` tokens in `ImageSource.kind = 2`
    /// for path-drawing hosts instead of collapsing to Apple SF Symbol names (`LLP 1224.000` D2).
    pub fn set_portable_symbols(&mut self, enabled: bool) {
        #[cfg(exact_canvas_images)]
        {
            self.view.sites.portable_symbols = enabled;
        }
        #[cfg(not(exact_canvas_images))]
        {
            let _ = enabled;
        }
    }

    /// Open a session scoped to a signed-in account partition (`LLP 1172.009` step 3),
    /// hydrating from `kept` only if it decodes as an `EXKP` v2 or v4 image owned by `account_key`
    /// and recording subsequent live answers under `account_key`.
    /// Passing an empty `account_key` fails closed to an unscoped `open`.
    pub fn open_kept_for_account(
        &mut self,
        url: &str,
        account_key: &str,
        kept: &[u8],
    ) -> Result<String, Refusal> {
        self.open_kept_scoped(url, kept, Some(account_key))
    }

    fn open_kept_scoped(
        &mut self,
        url: &str,
        bytes: &[u8],
        account: Option<&str>,
    ) -> Result<String, Refusal> {
        use exact_core_plan::kept::{has_kept_declared, KeptImage};
        if self.session.is_some() {
            return Err(Refusal {
                reason: Reason::Table,
                detail: "session is already open".into(),
                fix: "call open",
            });
        }
        if !DATA
            || account == Some("")
            || (account.is_none() && bytes.is_empty())
            || !has_kept_declared(&self.plan)
        {
            let canonical = self.open_with_seed(url, None)?;
            // A window may restore a selection even if no resource declares `keep`.
            #[cfg(all(exact_restoration_state, not(exact_core_no_std)))]
            if let Some(key) =
                account.filter(|key| !key.is_empty() && self.plan.has_restoration_state())
            {
                self.kept.get_or_insert_with(Default::default).image =
                    KeptImage::for_account(key.to_owned());
            }
            return Ok(canonical);
        }
        // A refused first frame retries without stored answers. An account still
        // needs its own empty image for subsequent writes.
        let mut image = KeptImage::decode_for_account(&self.plan, bytes, account);
        let seeded = image
            .as_ref()
            .and_then(|seed| self.open_with_seed(url, Some(seed)).ok());
        let canonical = match seeded {
            Some(url) => url,
            None => {
                let url = self.open_with_seed(url, None)?;
                image = account.map(|key| KeptImage::for_account(key.to_owned()));
                url
            }
        };
        // Retain unchanged resources without marking the image dirty at open.
        if let Some(image) = image {
            self.kept.get_or_insert_with(Default::default).image = image;
        }
        Ok(canonical)
    }

    /// The index the next recorded turn takes.
    fn recorded(&self) -> u64 {
        self.log.next_index()
    }

    fn record(&mut self, cause: Cause, verdict: Verdict, writes: Vec<Write>) -> Verdict {
        self.record_with_arrival(cause, verdict, writes, None)
    }

    /// Sample Unix milliseconds, UTC offset and place at open and on host refresh.
    #[cfg(any(exact_wall_clock, feature = "development"))]
    pub fn set_wall_clock(&mut self, sample: WallClock) {
        if self.plan.locale.is_some()
            || self.admitted.used().contains_key("prop.datetime")
            || self.admitted.used().contains_key("prop.start")
            || (DATA && self.admitted.used().contains_key("resource.exactTime"))
        {
            self.timing.wall_clock = Some(sample);
        }
    }

    fn open_with_seed(
        &mut self,
        url: &str,
        kept_seed: Option<&exact_core_plan::kept::KeptImage>,
    ) -> Result<String, Refusal> {
        #[cfg(any(not(exact_core_product), exact_restart_session))]
        if self.retired {
            return Err(Refusal {
                reason: Reason::Table,
                detail: "session retired".into(),
                fix: "open the route in a fresh session",
            });
        }
        // Boot refuses a router the product does not link (`ROUTES` false), so such a
        // product opens no route and links no route code.
        let routed = ROUTES && self.plan.router.is_some();
        let canonical = match (routed, url) {
            (true, _) => exact_core_route::entry_url(&self.plan, url)?,
            (false, "/") => url.into(),
            // Without routes, every web address opens the app's one page.
            (false, _) if exact_location::is_web_url(url) => "/".into(),
            _ => {
                return Err(Refusal {
                    reason: Reason::UnknownRoute,
                    detail: url.into(),
                    fix: "open / for a plan without routes",
                });
            }
        };
        if self.session.is_some() {
            if routed {
                #[cfg(any(exact_native, exact_engine_development))]
                self.start_password_turn();
                let mut writes = Vec::new();
                let root = self.view.sites.roots.first().copied();
                let handler = root.and_then(|id| {
                    let s = self.session.as_ref()?;
                    let reader = s.reader();
                    reader.ancestor(id, |i| {
                        s.handler(i, exact_plan::EventKind::Navigate).is_some()
                    })
                });
                let verdict = if let Some(id) = handler {
                    self.deliver_action(
                        id,
                        exact_plan::EventKind::Navigate,
                        Some(exact_plan::Value::str(canonical.as_str())),
                        &mut writes,
                    )
                } else {
                    self.go(&canonical, &mut writes)
                };
                let turn = self.recorded();
                let verdict = self.record(Cause::Open(canonical), verdict, writes);
                if verdict != Verdict::Accepted {
                    let refused = self.refusal(turn).and_then(LayoutRefusalKey::named);
                    return Err(refused.map_or_else(
                        || Refusal {
                            reason: Reason::Table,
                            detail: format!("{verdict:?}"),
                            fix: verdict.fix(),
                        },
                        layout_refusal,
                    ));
                }
            }
            return Ok(self.url.clone());
        }
        let inputs = self
            .host
            .session_inputs(self.view.scene.session(), &self.window);
        #[cfg(exact_inline_atoms)]
        let inputs = {
            let mut inputs = inputs;
            inputs.markdown_runs = Some(self.view.sites.atoms.runs());
            inputs
        };
        let launch_rooted =
            (ROUTES && self.window.rooted).then_some(exact_core_plan::LAUNCH_ROOTED);
        let split_geom = if ROUTES {
            self.window.split_geometry()
        } else {
            Default::default()
        };
        #[cfg(not(exact_core_no_std))]
        let boot_now = self
            .timing
            .arm
            .before_open
            .as_mut()
            .map_or(self.timing.boot_clock, |clock| {
                clock_arm::clamp_clock(clock(), self.timing.boot_clock)
            });
        #[cfg(exact_core_no_std)]
        let boot_now = self.timing.boot_clock;
        #[cfg(any(exact_wall_clock, feature = "development"))]
        self.sample_wall_clock(boot_now).map_err(|detail| Refusal {
            reason: Reason::Missing,
            detail: detail.into(),
            fix: "check the device date and time zone and reopen",
        })?;
        let opened = self.admitted.boot_with_kept(
            inputs,
            self.window.viewport,
            &canonical,
            boot_now,
            launch_rooted,
            split_geom,
            {
                // The session that closed took its sequence with it.
                #[cfg(exact_engine_development)]
                if let Some(facts) = &mut self.host.facts {
                    facts.transport = None;
                }
                self.host.facts.as_deref().cloned()
            },
            kept_seed,
        );
        let mut session = opened.map_err(|detail| {
            let cause = Cause::Open(canonical.clone());
            self.record(cause, Verdict::CommitRefused, Vec::new());
            match LayoutRefusalKey::named(&detail) {
                Some(key) => layout_refusal(key),
                None => Refusal {
                    reason: Reason::Table,
                    detail,
                    fix: "repair the plan or launch URL, or regenerate its evaluator links",
                },
            }
        })?;
        // A launch the table spells is installed; one it refuses is refused before the
        // session is, so a host is never told a URL the table did not give.
        let Some((canonical, entries)) =
            routing::projection::<DATA, ROUTES, SELECT>(&self.plan, &session, split_geom)
        else {
            // The refused session's layout is the closing host's to release in steps.
            self.closed = after(self.closed.take(), session.take_layout_retirement());
            self.record(
                Cause::Open(canonical.clone()),
                Verdict::CommitRefused,
                Vec::new(),
            );
            return Err(Refusal {
                reason: Reason::Table,
                detail: format!("{canonical} launches at a location the table refuses"),
                fix: "open a URL the routes table spells",
            });
        };
        let writes = journal::initial_writes(&self.plan, &session);
        // A product without a router holds no entry, so it has none to replace.
        self.view.entries = entries;
        if ROUTES {
            session.pane_requests_projected();
            self.view.covered.clear();
            #[cfg(exact_native)]
            self.view.covered_headers.clear();
        }
        #[cfg(any(exact_wakelock, feature = "development"))]
        self.wake.open();
        #[cfg(any(exact_window_requests, feature = "development"))]
        self.open_window_requests();
        #[cfg(any(exact_orientationlock, feature = "development"))]
        self.orientation.open();
        #[cfg(exact_live_reads)]
        session.show_feeds(self.window_page().hidden, self.window_page().has_focus);
        self.session = Some(session);
        #[cfg(all(exact_restoration_state, not(exact_core_no_std)))]
        self.remember_window_defaults();
        #[cfg(all(not(exact_core_no_std), feature = "typed-drag"))]
        {
            self.drag_owner = Some(drag::Owner::default());
        }
        #[cfg(not(exact_core_no_std))]
        {
            self.host.image_intrinsics.clear();
            self.calls.reset();
            #[cfg(exact_engine_development)]
            if let Some(dev) = &mut self.inspect.dev {
                dev.opened();
            }
        }
        #[cfg(all(exact_native, not(exact_core_no_std)))]
        self.sync_dialog_open();
        #[cfg(not(exact_core_no_std))]
        self.install_before_open_clock();
        self.url = canonical.clone();
        self.sync_window_target();
        self.view.status.changed(false);
        let verdict = self.record(Cause::Open(canonical.clone()), Verdict::Accepted, writes);
        if verdict != Verdict::Accepted {
            return Err(Refusal {
                reason: Reason::Table,
                detail: format!("opening viewport refused: {verdict:?}"),
                fix: "check resize, scroll and focus handlers",
            });
        }
        Ok(canonical)
    }
}

mod engine_api;

#[cfg(test)]
mod seed_tests;
#[cfg(test)]
pub(crate) use seed_tests::Seed;
#[cfg(test)]
mod failure_tests;
#[cfg(test)]
mod initial_tests;
// The generated sequences seed the structural builder, which the native carrier lacks.
#[cfg(all(test, not(exact_native)))]
mod fuzz_tests;
#[cfg(test)]
mod kept_answers_tests;
#[cfg(test)]
mod kept_tests;
#[cfg(all(test, exact_live_reads))]
mod live_read_tests;
#[cfg(test)]
mod measured_tests;
#[cfg(test)]
mod routing_tests;
#[cfg(all(test, exact_native))]
mod scene_wide_tests;
#[cfg(all(test, exact_native))]
mod selection_tests;
#[cfg(all(test, exact_timeouts))]
mod timeout_tests;
#[cfg(all(test, debug_assertions))]
mod work_tests;

#[cfg(all(exact_kept_mutations, not(exact_core_no_std)))]
mod kept_mutations;
#[cfg(all(exact_engine_development, exact_kept_mutations))]
pub use kept_mutations::KeptEvent;
#[cfg(all(test, exact_kept_mutations, not(exact_core_no_std)))]
mod kept_mutations_tests;
