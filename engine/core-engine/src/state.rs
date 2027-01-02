//! Cohesive owned state groups for [`CoreEngine`].
//! Methods borrow only their group's fields. Product selection removes unused
//! state at compile time without adding indirection.

use super::*;
use exact_core::{
    layout_seam::{LayoutEnv, MeasurePoints},
    scene_delta::{PendingChange, ReaderProjection},
    scene_names::NodeNumbers,
};
use exact_core_plan::{paint::Reader, CARRIED};
use exact_route::ViewportGeometry;
#[cfg(exact_native)]
use exact_scene::NativeDecision;

/// Boxed layout environment and fold state owned by `WindowState` (`LLP 1245.000` S1).
/// Allocated lazily on non-default regions/fold/keyboard so `apps/hello` pays `+0 B`.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct BoxedEnv {
    pub(super) chain: Option<exact_core_plan::NativeSnapshot>,
    pub(super) keyboard_reported: bool,
    pub(super) announced_keyboard: f32,
    pub(super) preferences: u32,
    pub(super) env: LayoutEnv,
    pub(super) font: f32,
}

/// A stale receipt leaves the in-flight batch for its own presenter.
#[cfg(not(exact_core_no_std))]
pub(super) fn take_commands<T>(
    flight: &mut Option<(exact_scene::Acknowledgement, Vec<T>)>,
    shown: exact_scene::Acknowledgement,
) -> Vec<T> {
    flight
        .take_if(|(ack, _)| *ack == shown)
        .map(|(_, commands)| commands)
        .unwrap_or_default()
}

#[cfg(not(exact_core_no_std))]
pub(super) use host_commands::PendingHostCommand;

/// Viewport constraints, split geometry, window identity, and outbound window/surface queues.
#[derive(Default)]
pub(super) struct WindowState {
    // A release can be refused on the worker after the host queued it.
    #[cfg(all(exact_native, any(test, exact_drag_results)))]
    pub(super) drops: transfer::Deliveries,
    pub(super) viewport: Constraints,
    #[cfg(feature = "display-list-seek")]
    pub(super) display_list_seek: bool,
    pub(super) env: Option<Box<BoxedEnv>>,
    pub(super) rooted: bool,
    pub(super) back_to_first_tab: bool,
    pub(super) webpage_origin: Option<String>,
    pub(super) intents: Vec<WindowIntent>,
    pub(super) surface_messages: Vec<data::SurfaceCommand>,
    #[cfg(not(exact_core_no_std))]
    pub(super) app: Option<alloc::sync::Arc<app::ExactApp>>,
    #[cfg(not(exact_core_no_std))]
    pub(super) seen_auth_epoch: u64,
    #[cfg(not(exact_core_no_std))]
    pub(super) seen_resets: u64,
    #[cfg(exact_android_open_url)]
    pub(super) android_launches: Vec<String>,
    #[cfg(all(
        not(exact_core_no_std),
        any(exact_data_actor, exact_app_library, not(exact_core_product))
    ))]
    pub(super) navigation_epoch: u64,
    #[cfg(not(exact_core_no_std))]
    pub(super) is_primary: bool,
    /// Single-window app-level color-scheme preference (`0=system, 1=light, 2=dark`) when not
    /// attached to a shared `ExactApp` (`LLP 1258.001` D3).
    #[cfg(not(exact_core_no_std))]
    pub(super) local_app_scheme: u8,
    #[cfg(all(exact_native, exact_host_appkit))]
    pub(super) prevented_key: Option<u64>,
    /// The foreground interval of the press being dispatched, consumed by its first save.
    #[cfg(exact_mac_text_export)]
    pub(super) export_activation: u32,
    /// Only a host that links `showPicker` keeps a press across turns.
    #[cfg(all(
        not(exact_core_no_std),
        any(
            exact_show_picker,
            all(not(exact_core_product), any(test, target_os = "ios"))
        )
    ))]
    pub(super) picker: Option<Box<host_commands::PickerActivation>>,
    /// Host commands in action order, before field names resolve.
    #[cfg(not(exact_core_no_std))]
    pub(super) pending_host_commands: Vec<PendingHostCommand>,
    /// Ordered resolved host commands waiting to be delivered on revision acknowledgement or command-only drain.
    #[cfg(not(exact_core_no_std))]
    pub(super) resolved_host_commands: Vec<HostCommand>,
    /// The last id that a reveal did not find on the screen.
    #[cfg(any(test, all(target_vendor = "apple", exact_core_dynamic)))]
    pub(super) missed_reveal: Option<String>,
    #[cfg(not(exact_core_no_std))]
    pub(super) in_flight_host_commands: Option<(exact_scene::Acknowledgement, Vec<HostCommand>)>,
    /// The motions that the host has yet to answer for.
    #[cfg(exact_motion_results)]
    pub(super) motions: Vec<super::motion_results::Motion>,
    /// The id, node and parent of each mounted card that has an exit.
    #[cfg(exact_motion_results)]
    pub(super) motion_exits: Vec<(String, u32, Option<u32>)>,
    /// Only the command that issued a ticket may answer it.
    #[cfg(all(
        not(exact_core_no_std),
        any(not(exact_core_product), exact_text_ranges, exact_share_results)
    ))]
    pub(super) command_calls: Vec<(&'static str, Capability)>,
    /// The sends of Live Activities that a carrier would have taken.
    #[cfg(exact_activities)]
    pub(super) activity_sends: Vec<ActivitySend>,
    pub(super) points: Option<[f32; 2]>,
    pub(super) insets: [i32; 4],
    /// The host's body font, which the session's roots are styled at.
    pub(super) body: BodyFont,
    #[cfg(exact_material_type)]
    pub(super) next_font: Option<BodyFont>,
}

impl WindowState {
    // An element reveal can cancel a measured end without changing the scene.
    #[cfg(all(exact_native, exact_host_appkit, not(exact_core_no_std)))]
    pub(super) fn reveals_element(&self) -> bool {
        self.pending_host_commands.iter().any(|command| {
            matches!(
                command,
                HostCommand::Reveal(host_commands::RevealTarget::Element(_), _)
            )
        })
    }

    pub(super) fn new(viewport: Constraints, body: BodyFont, points: Option<[f32; 2]>) -> Self {
        Self {
            viewport,
            body,
            points,
            #[cfg(not(exact_core_no_std))]
            is_primary: true,
            ..Self::default()
        }
    }

    #[cfg(not(exact_core_no_std))]
    pub(super) fn sibling(&self) -> Self {
        Self {
            // A sibling has its own native view hierarchy from the first frame.
            env: self.env.as_deref().map(|env| {
                Box::new(BoxedEnv {
                    chain: None,
                    keyboard_reported: false,
                    ..*env
                })
            }),
            rooted: self.rooted,
            back_to_first_tab: self.back_to_first_tab,
            webpage_origin: self.webpage_origin.clone(),
            app: self.app.clone(),
            seen_auth_epoch: self.seen_auth_epoch,
            seen_resets: self.seen_resets,
            is_primary: self.is_primary,
            local_app_scheme: self.local_app_scheme,
            insets: self.insets,
            ..Self::new(self.viewport, self.body, self.points)
        }
    }

    pub(super) fn layout_env(&self) -> LayoutEnv {
        if let Some(boxed) = self.env.as_deref() {
            boxed.env
        } else {
            let vp = self.points.unwrap_or([
                self.viewport.width as f32 / 64.0,
                self.viewport.height as f32 / 64.0,
            ]);
            LayoutEnv {
                safe_area: self.insets.map(|v| v as f32 / 64.0),
                viewport: vp,
                ..LayoutEnv::default()
            }
        }
    }

    pub(super) fn preferences(&self) -> u32 {
        self.env.as_deref().map_or(0, |b| b.preferences)
    }

    pub(super) fn font_points(&self) -> f32 {
        self.env
            .as_deref()
            .map_or_else(|| self.body.points(), |b| b.font)
    }

    pub(super) fn fold(&self) -> &ViewportFold {
        const FLAT: ViewportFold = ViewportFold::continuous();
        self.env.as_deref().map_or(&FLAT, |b| &b.env.fold)
    }

    pub(super) fn split_geometry(&self) -> ViewportGeometry {
        self.split_geometry_at(self.viewport)
    }

    pub(super) fn split_geometry_at(&self, viewport: Constraints) -> ViewportGeometry {
        routing::viewport_geometry_from_fold(viewport, self.fold(), self.preferences())
    }
}

/// Allocated on demand for kept answers or window restoration.
#[derive(Default)]
pub(super) struct KeptStore {
    #[cfg(all(exact_restoration_state, not(exact_core_no_std)))]
    pub(super) window_defaults: Vec<(exact_plan::SlotsId, exact_plan::Value)>,
    #[cfg(all(exact_restoration_state, not(exact_core_no_std)))]
    pub(super) local_header_seal: bool,
    /// The account that [`crate::CoreEngine::set_window_account`] named.
    #[cfg(all(exact_restoration_state, not(exact_core_no_std)))]
    pub(super) window_account: Option<String>,
    /// The values of a returning window without its epoch, until their account signs in.
    #[cfg(all(exact_restoration_state, not(exact_core_no_std)))]
    pub(super) waiting_window: Option<String>,
    pub(super) image: exact_core_plan::kept::KeptImage,
    pub(super) dirty: bool,
    pub(super) sizes: exact_core_plan::kept::Sizes,
    /// Outbound non-forced launch refresh tickets carrying `If-None-Match` / `If-Modified-Since`
    /// derived from `image`, mapped to `(res_idx, expected_request_key)`.
    pub(super) conditional: BTreeMap<Ticket, (usize, [u8; 32])>,
}

/// Host measurement, layout driver hooks, style column, and host-supplied facts.
pub(super) struct HostConfig {
    #[cfg(exact_native_measure)]
    pub(super) native_measure: Option<alloc::rc::Rc<exact_core::layout_seam::NativeMeasure>>,
    pub(super) facts: Option<Box<exact_core_plan::host_facts::HostFacts>>,
    #[cfg(not(all(target_os = "ios", exact_button_subtitles)))]
    measure: MeasurePoints,
    #[cfg(all(target_os = "ios", exact_button_subtitles))]
    pub(super) measure: Box<SubtitleMeasure>,
    #[cfg(exact_host_appkit)]
    pub(super) text_scale: alloc::rc::Rc<core::cell::Cell<f32>>,
    /// The display's pixels to a point.
    #[cfg(all(
        target_vendor = "apple",
        not(any(exact_host_appkit, exact_no_system_spacing))
    ))]
    pub(super) display_scale: f32,
    #[cfg(exact_tier2_text)]
    pub(super) tier2_driver: Option<viewport::Tier2Driver>,
    #[cfg(exact_tier2_text)]
    pub(super) tier2_handle: Option<Box<dyn core::any::Any>>,
    /// The kernel text-style table column the host selected.
    pub(super) column: usize,
    #[cfg(not(exact_core_no_std))]
    pub(super) image_intrinsics: BTreeMap<u32, (u32, (f32, f32))>,
    #[cfg(not(exact_core_no_std))]
    pub(super) platform_dark: bool,
    #[cfg(exact_button_metrics)]
    pub(super) buttons: Option<alloc::rc::Rc<exact_core::layout_seam::ButtonMetrics>>,
    #[cfg(exact_switch_control)]
    pub(super) switch_size: Option<[i32; 2]>,
    pub(super) native_button_sizing: bool,
    pub(super) grouped_card_floor: Option<i32>,
    pub(super) border_grid: Option<exact_core::style_ir::BorderGrid>,
}

#[cfg(all(target_os = "ios", exact_button_subtitles))]
#[derive(Clone)]
pub(super) struct SubtitleMeasure {
    text: MeasurePoints,
    pub(super) scales: bool,
}

impl HostConfig {
    pub(super) fn new(measure: MeasurePoints, column: usize) -> Self {
        Self {
            facts: None,
            #[cfg(exact_native_measure)]
            native_measure: None,
            #[cfg(not(all(target_os = "ios", exact_button_subtitles)))]
            measure,
            #[cfg(all(target_os = "ios", exact_button_subtitles))]
            measure: Box::new(SubtitleMeasure {
                text: measure,
                scales: false,
            }),
            #[cfg(exact_host_appkit)]
            text_scale: alloc::rc::Rc::new(core::cell::Cell::new(1.)),
            #[cfg(all(
                target_vendor = "apple",
                not(any(exact_host_appkit, exact_no_system_spacing))
            ))]
            display_scale: 1.,
            #[cfg(exact_tier2_text)]
            tier2_driver: None,
            #[cfg(exact_tier2_text)]
            tier2_handle: None,
            column,
            #[cfg(not(exact_core_no_std))]
            image_intrinsics: Default::default(),
            #[cfg(not(exact_core_no_std))]
            platform_dark: false,
            #[cfg(exact_button_metrics)]
            buttons: None,
            #[cfg(exact_switch_control)]
            switch_size: None,
            native_button_sizing: false,
            grouped_card_floor: None,
            border_grid: None,
        }
    }

    pub(super) fn text_measure(&self) -> MeasurePoints {
        #[cfg(all(target_os = "ios", exact_button_subtitles))]
        return self.measure.text.clone();
        #[cfg(not(all(target_os = "ios", exact_button_subtitles)))]
        self.measure.clone()
    }

    #[cfg(not(exact_core_no_std))]
    pub(super) fn sibling(&self) -> Self {
        let host = Self::new(self.text_measure(), self.column);
        #[cfg(exact_host_appkit)]
        host.text_scale.set(self.text_scale.get());
        Self {
            facts: self.facts.clone(),
            #[cfg(exact_native_measure)]
            native_measure: self.native_measure.as_ref().map(|m| {
                alloc::rc::Rc::new(exact_core::layout_seam::NativeMeasure {
                    fit: m.fit,
                    destination: Default::default(),
                })
            }),
            #[cfg(all(target_os = "ios", exact_button_subtitles))]
            measure: self.measure.clone(),
            #[cfg(all(
                target_vendor = "apple",
                not(any(exact_host_appkit, exact_no_system_spacing))
            ))]
            display_scale: self.display_scale,
            platform_dark: self.platform_dark,
            #[cfg(exact_button_metrics)]
            buttons: self.buttons.clone(),
            #[cfg(exact_switch_control)]
            switch_size: self.switch_size,
            native_button_sizing: self.native_button_sizing,
            grouped_card_floor: self.grouped_card_floor,
            border_grid: self.border_grid,
            #[cfg(exact_tier2_text)]
            tier2_driver: self.tier2_driver.clone(),
            ..host
        }
    }

    pub(super) fn session_inputs(
        &mut self,
        scene_session: u64,
        window: &WindowState,
    ) -> SessionInputs {
        let mut inputs =
            SessionInputs::with_column(scene_session, self.column).expect("kernel font column");
        #[cfg(all(exact_markdown_labels, not(exact_inline_atoms)))]
        {
            inputs.markdown_runs = Some(crate::carried::markdown::runs);
        }
        #[cfg(not(exact_host_appkit))]
        {
            inputs.measure = Some(self.text_measure());
        }
        #[cfg(exact_host_appkit)]
        {
            // Keep cached CoreText advances display independent. Only the
            // layout receipt belongs to this particular window's pixel grid.
            let measure = self.measure.clone();
            let scale = self.text_scale.clone();
            inputs.measure = Some(alloc::rc::Rc::new(move |request| {
                let mut metrics = measure(request);
                let factor = scale.get();
                #[cfg(exact_core_no_std)]
                let ceil = libm::ceilf;
                #[cfg(not(exact_core_no_std))]
                let ceil = f32::ceil;
                metrics[0] = ceil(metrics[0] * factor) / factor;
                metrics
            }));
        }
        #[cfg(all(target_os = "ios", exact_button_subtitles))]
        {
            inputs.scales_small_subtitles = self.measure.scales;
        }
        #[cfg(exact_native_measure)]
        {
            inputs.native_measure = self.native_measure.clone();
        }
        inputs.body = window.body;
        inputs.viewport_points = window.points;
        inputs.insets = window.insets;
        inputs.layout_env = window.env.as_deref().map(|b| b.env);
        inputs.viewport_preferences = window.preferences();
        #[cfg(exact_button_metrics)]
        {
            inputs.buttons = self.buttons.clone();
        }
        #[cfg(exact_switch_control)]
        {
            inputs.switch_size = self.switch_size;
        }
        inputs.native_button_sizing = self.native_button_sizing;
        inputs.border_grid = self.border_grid;
        #[cfg(all(target_vendor = "apple", not(exact_no_system_spacing)))]
        {
            #[cfg(exact_host_appkit)]
            let pixels = self.text_scale.clone();
            #[cfg(not(exact_host_appkit))]
            let pixels = alloc::rc::Rc::new(core::cell::Cell::new(self.display_scale));
            inputs.pixels = Some(pixels);
        }
        #[cfg(exact_tier2_text)]
        if let Some(hook) = &self.tier2_driver {
            #[cfg(all(exact_markdown_runs, not(exact_inline_atoms)))]
            {
                inputs.markdown_runs = Some(crate::carried::markdown::runs);
            }
            hook.borrow_mut().apply(&mut inputs);
        }
        inputs
    }
}

/// A deferred turn-log write target: a root state slot or a resource slot.
#[cfg(not(exact_core_no_std))]
#[derive(Clone, Copy)]
pub(super) enum HeldTarget {
    Slot(SlotsId),
    Resource(usize),
}

/// What an app that runs with the display's frames or defers large resource writes keeps.
/// No other app allocates it.
#[cfg(not(exact_core_no_std))]
#[derive(Default)]
pub(super) struct Frames {
    /// The display's frame interval, or zero while no display paces the frame timers.
    pub(super) interval_ms: f64,
    /// Values written by kept turns, formatted into `Write` text only when `turns()` is read.
    pub(super) held: Vec<(u64, Vec<(HeldTarget, Value)>)>,
}

/// Recorded turn history and refusal diagnostics.
#[derive(Default)]
pub(super) struct TurnLog {
    /// A design edit replaces scene sites but leaves the recorded state in place.
    #[cfg(any(exact_native, exact_engine_development))]
    pub(super) passwords: Option<Box<input::fields::Passwords>>,
    /// The turns kept, oldest first, with consecutive indices.
    pub(super) turns: Vec<Turn>,
    #[cfg(not(exact_core_no_std))]
    pub(super) frames: Option<Box<Frames>>,
    /// Diagnostics by recorded turn index, in commit order.
    pub(super) refused: Vec<(u64, refusal::Reason)>,
    /// The lines of `next_limit` that a device host has logged.
    #[cfg(any(test, exact_names_issuers, exact_android_diagnostics))]
    pub(super) limits: alloc::collections::BTreeSet<String>,
    /// The answers that `keep` could not store, one line for each source and header.
    #[cfg(any(test, exact_names_issuers, exact_android_diagnostics))]
    pub(super) unkept: alloc::collections::BTreeSet<String>,
    /// Whether a `scrollBy(x, y)` that `next_limit` has not reported found no scroller.
    #[cfg(any(test, exact_names_issuers, exact_android_diagnostics))]
    pub(super) no_page: bool,
    /// The solver's refusal of the last resize, if one refused it.
    pub(super) resize_refused: Option<LayoutRefusalKey>,
    /// Why the last measurement was refused, in a development build.
    #[cfg(exact_names_issuers)]
    pub(super) measure_error: Option<String>,
}

impl TurnLog {
    #[cfg(not(exact_core_no_std))]
    pub(super) fn frame_ms(&self) -> f64 {
        self.frames.as_ref().map_or(0., |frames| frames.interval_ms)
    }

    /// The turns dropped, which come before the first one kept.
    pub(super) fn forgotten(&self) -> u64 {
        self.turns.first().map_or(0, |turn| turn.index)
    }

    pub(super) fn next_index(&self) -> u64 {
        self.forgotten() + self.turns.len() as u64
    }

    pub(super) fn since(&self, _plan: &Plan, from: u64) -> Vec<Turn> {
        let from = from.saturating_sub(self.forgotten());
        let kept = self
            .turns
            .get(usize::try_from(from).unwrap_or(usize::MAX)..)
            .unwrap_or_default()
            .to_vec();
        #[cfg(not(exact_core_no_std))]
        // A fixed text plan has neither slots nor resources to write.
        if !cfg!(exact_text_root) && self.frames.is_some() {
            return self.with_held(_plan, kept);
        }
        kept
    }

    #[cfg(not(exact_core_no_std))]
    fn with_held(&self, plan: &Plan, mut turns: Vec<Turn>) -> Vec<Turn> {
        let Some(frames) = &self.frames else {
            return turns;
        };
        let written = |index| frames.held.iter().find(|(turn, _)| *turn == index);
        for turn in &mut turns {
            let held = written(turn.index).into_iter().flat_map(|(_, held)| held);
            let held = held.map(|(target, value)| match *target {
                HeldTarget::Slot(slot) => journal::write(plan, slot, value),
                HeldTarget::Resource(index) => journal::resource_write(plan, index, value),
            });
            turn.writes.extend(held);
        }
        turns
    }

    pub(super) fn forget(&mut self, before: u64) -> u64 {
        let kept = self.turns.len().saturating_sub(1) as u64;
        let drop = before.saturating_sub(self.forgotten()).min(kept);
        self.turns.drain(..drop as usize);
        let forgotten = self.forgotten();
        self.refused.retain(|(at, _)| *at >= forgotten);
        #[cfg(not(exact_core_no_std))]
        if let Some(frames) = &mut self.frames {
            frames.held.retain(|(at, _)| *at >= forgotten);
        }
        release_room(&mut self.turns);
        release_room(&mut self.refused);
        forgotten
    }

    pub(super) fn reason(&self, turn: u64) -> Option<&refusal::Reason> {
        let index = self
            .refused
            .binary_search_by_key(&turn, |(at, _)| *at)
            .ok()?;
        Some(&self.refused[index].1)
    }

    pub(super) fn refusal<const SELECT: u32>(&self, turn: u64) -> Option<&'static str> {
        self.reason(turn).map(refusal::Reason::key::<SELECT>)
    }

    pub(super) fn action_refusal(&self, turn: u64) -> Option<&ActionRefusal> {
        match self.reason(turn)? {
            refusal::Reason::Action(action) => Some(action),
            refusal::Reason::Named(_) | refusal::Reason::Message(_) => None,
        }
    }

    pub(super) fn resize_refusal(&self) -> Option<Refusal> {
        self.resize_refused.map(layout_refusal)
    }
}

#[cfg(any(exact_wall_clock, feature = "development"))]
pub(super) type WallClock =
    fn(&mut exact_core_plan::host_facts::HostFacts) -> Result<(f64, f64), &'static str>;

/// Live clock source, boot timestamp, and armed timer deadline state.
#[derive(Default)]
pub(super) struct ClockState {
    #[cfg(exact_engine_development)]
    pub(super) seek: Option<(f64, usize)>,
    pub(super) clock: Option<Box<dyn FnMut() -> f64>>,
    pub(super) boot_clock: f64,
    #[cfg(any(exact_wall_clock, feature = "development"))]
    pub(super) wall_clock: Option<WallClock>,
    #[cfg(not(exact_core_no_std))]
    pub(super) arm: clock_arm::ClockArm,
}

impl ClockState {
    pub(super) fn cutoff(&self, first: Deadline, by_ms: Option<f64>) -> Option<f64> {
        let end = match (self.authored_seek(), by_ms) {
            (Some((until, _)), _) => until,
            (None, Some(delta)) => first.now_ms + delta,
            (None, None) => first.at_ms.max(first.now_ms),
        };
        (first.now_ms..=exact_core_plan::MAX_CLOCK)
            .contains(&end)
            .then_some(end)
    }

    pub(super) fn authored_seek(&self) -> Option<(f64, usize)> {
        #[cfg(exact_engine_development)]
        return self.seek;
        #[cfg(not(exact_engine_development))]
        None
    }
}

/// Where a host shows an open dialog, popover or menu.
#[cfg(any(exact_point_reads, not(exact_core_product)))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShownLayer {
    pub node: u32,
    pub generation: u32,
    /// Its top left corner in the window.
    pub at: [f32; 2],
}

/// What a host reports for actions to measure, made by its first report.
#[cfg(any(
    exact_visible_visits,
    exact_scroll_metrics,
    exact_point_reads,
    not(exact_core_product),
    all(exact_range_frames, not(exact_core_no_std))
))]
#[derive(Default)]
pub(super) struct Measured {
    #[cfg(exact_visible_visits)]
    pub(super) presented: Option<presented::Presented>,
    /// How far the host's own bars reach over each scroller: top, right, bottom, left.
    #[cfg(any(exact_scroll_metrics, not(exact_core_product)))]
    pub(super) insets: BTreeMap<SlotId, (u32, [f32; 4])>,
    #[cfg(all(
        not(exact_core_no_std),
        any(exact_range_frames, not(exact_core_product))
    ))]
    pub(super) ranges: Option<exact_core_plan::RangeReader>,
    /// How far the window has scrolled the page, on a host that scrolls it outside the scene.
    #[cfg(not(exact_core_product))]
    pub(super) page: [f32; 2],
    /// The dialogs, popovers and menus that the host shows, from the back.
    #[cfg(any(exact_point_reads, not(exact_core_product)))]
    pub(super) layers: Vec<ShownLayer>,
    #[cfg(feature = "painted-motion")]
    pub(super) target_poses: Option<Box<BTreeMap<(u32, u32), [f64; 6]>>>,
    /// The last element that heard a press, and what was under it, for an app that reads the target.
    #[cfg(feature = "contact-input")]
    pub(super) pressed: Option<(u32, Option<SlotId>)>,
    /// The press that the capture listeners heard before its holder.
    #[cfg(feature = "contact-input")]
    pub(super) heard: Option<crate::input::contact::HeardPress>,
}

#[cfg(exact_native)]
#[derive(Default)]
pub(super) struct KeyReceiver {
    // A wake or scroll report may drain several keys before UIKit runs their callbacks.
    #[cfg(all(exact_key_routes, not(any(exact_host_appkit, exact_android_canvas))))]
    pub(super) decisions: Vec<NativeDecision>,
}

/// Scene publication, node numbering, projection cache, route entries, and native chrome state.
pub(super) struct PublicationState<const SELECT: u32> {
    pub(super) scene: Scene,
    pub(super) generation: u32,
    /// Whether the plan transforms or animates a box. The display reads its nodes only then.
    #[cfg(not(exact_core_no_std))]
    pub(super) moves: bool,
    /// Whether an action can await an exit.
    #[cfg(all(exact_motion_results, not(exact_native)))]
    pub(super) awaits_exits: bool,
    /// Whether the plan gives any node an opacity.
    #[cfg(not(exact_core_no_std))]
    pub(super) fades: bool,
    pub(super) sites: publication::Sites<SELECT>,
    pub(super) numbers: NodeNumbers,
    pub(super) last: Option<publication::Projection>,
    /// Reader epoch, input slot, and whether all keyed rows resolve the same names.
    #[cfg(not(exact_core_no_std))]
    pub(super) frame_epoch: Option<(u64, Option<SlotId>, bool)>,
    #[cfg(any(
        exact_visible_visits,
        exact_scroll_metrics,
        exact_point_reads,
        not(exact_core_product),
        all(exact_range_frames, not(exact_core_no_std))
    ))]
    pub(super) measured: Option<Box<Measured>>,
    pub(super) entries: routing::Entries,
    pub(super) covered: covered::Covered,
    #[cfg(exact_native)]
    pub(super) covered_headers: alloc::collections::BTreeSet<SlotId>,
    pub(super) status: exact_core::HostPublication,
    /// The entries of the scene the producer holds as acknowledged and of the one in
    /// flight, for the development counters.
    #[cfg(exact_native)]
    pub(super) held: (u64, u64),
    #[cfg(exact_native)]
    pub(super) native_decision: NativeDecision,
    #[cfg(exact_native)]
    pub(super) key_receiver: Option<KeyReceiver>,
    /// Whether the host's scroll reports come from a gesture or its deceleration.
    #[cfg(exact_native)]
    pub(super) scroll_live: bool,
    /// Whether the host applies windowed lists' placement requests, and its
    /// points per physical pixel.
    #[cfg(exact_native)]
    pub(super) places_lists: Option<f64>,
    #[cfg(all(exact_native, not(exact_core_no_std)))]
    pub(super) dialogs: dialogs::DialogState,
    /// Opt-in row-pair matcher callback installed only by Apple list sessions (`LLP 1251.000`, P9).
    #[cfg(not(target_os = "android"))]
    pub(super) row_pairs: Option<RowPairConfig>,
}

impl<const SELECT: u32> PublicationState<SELECT> {
    /// A full walk assigns fresh node numbers on a copy. Only a successful publication
    /// installs the numbers, and readers must resolve against the copy they walked.
    pub(super) fn project<const EDITS: bool>(
        &self,
        core: &Reader<'_>,
    ) -> Result<(publication::Projection, NodeNumbers), String> {
        let mut numbers = self.numbers.clone();
        let projection = self
            .sites
            .project::<EDITS>(core, &self.entries, &mut numbers)?;
        Ok((projection, numbers))
    }

    pub(super) fn new(
        scene: Scene,
        generation: u32,
        sites: publication::Sites<SELECT>,
        _plan: &exact_plan::Plan,
        _used: &exact_core_plan::Counts,
    ) -> Self {
        Self {
            scene,
            generation,
            #[cfg(not(exact_core_no_std))]
            moves: crate::terminal_motion::declared(_plan, _used),
            #[cfg(all(exact_motion_results, not(exact_native)))]
            awaits_exits: _used.contains_key("style.exit_animation")
                && exact_core_plan::uses_motion_results(_plan),
            #[cfg(not(exact_core_no_std))]
            fades: _used.contains_key("style.opacity"),
            sites,
            numbers: Default::default(),
            last: None,
            #[cfg(not(exact_core_no_std))]
            frame_epoch: None,
            #[cfg(all(
                not(exact_visible_visits),
                any(
                    exact_scroll_metrics,
                    exact_point_reads,
                    not(exact_core_product),
                    all(exact_range_frames, not(exact_core_no_std))
                )
            ))]
            measured: None,
            #[cfg(exact_visible_visits)]
            measured: exact_core_plan::host_facts::reads_visible_visits(_plan).then(|| {
                Box::new(Measured {
                    presented: Some(Default::default()),
                    ..Default::default()
                })
            }),
            entries: Default::default(),
            covered: Default::default(),
            #[cfg(exact_native)]
            covered_headers: Default::default(),
            status: Default::default(),
            #[cfg(exact_native)]
            held: (0, 0),
            #[cfg(exact_native)]
            native_decision: NativeDecision::default(),
            #[cfg(exact_native)]
            key_receiver: None,
            #[cfg(exact_native)]
            scroll_live: false,
            #[cfg(exact_native)]
            places_lists: None,
            #[cfg(all(exact_native, not(exact_core_no_std)))]
            dialogs: dialogs::DialogState::default(),
            #[cfg(not(target_os = "android"))]
            row_pairs: None,
        }
    }

    pub(super) fn forget_frames(&mut self) {
        #[cfg(not(exact_core_no_std))]
        {
            self.frame_epoch = None;
        }
    }

    /// Whether the pending delta alone can build the revision.
    pub(super) fn delta_allowed(&self, allowed: bool, #[cfg(test)] seed: Seed) -> bool {
        #[cfg(test)]
        let allowed = allowed && seed != Seed::FullProjection;
        // A one-node projection already visits only the affected leaf.
        !cfg!(exact_text_root) && allowed && !self.status.recovering()
    }

    // Every routed product keeps the published node-to-visit index. The
    // live navigation key may already describe the next projection.
    pub(super) fn owner_modal_route(
        &self,
        scene: &exact_scene::Snapshot,
        node: u32,
        #[cfg(all(test, not(exact_native)))] reads: &core::cell::Cell<u64>,
    ) -> Option<u32> {
        let entries = scene.rows::<Entry>();
        let matches = |entry: &Entry| {
            #[cfg(all(test, not(exact_native)))]
            reads.set(reads.get() + 1);
            entry.node == node
                && entry.modal_group != 0
                && entry.presentation != Presentation::FullScreen as u32
        };
        let Some(published) = &self.last else {
            // A design replacement can discard the index before the next publication.
            return entries
                .values()
                .find(|(entry, _)| matches(entry))
                .map(|(entry, _)| entry.route);
        };
        let (visit, _) = published.keyed.nodes.get(&node)?;
        let (entry, _) = entries.get(visit)?;
        // Several nodes can declare the same key. Only one hosts the visit.
        matches(entry).then_some(entry.route)
    }

    #[cfg(not(exact_core_no_std))]
    pub(super) fn is_active_modal_slot(&self, reader: &ReaderProjection, slot: SlotId) -> bool {
        self.active_modal(slot, || {
            reader
                .with_row(slot, |r| r.properties.navigation_key())
                .flatten()
        })
    }

    // A sheet stops input both before its first publication and until its dismissal is shown.
    pub(super) fn active_modal(&self, slot: SlotId, live: impl FnOnce() -> Option<u64>) -> bool {
        let modal = |e: &Entry| e.modal_group != 0 || e.presentation == Presentation::Sheet as u32;
        if let (Some(node), Some(last)) = (self.numbers.held(slot), &self.last) {
            let entry = last
                .keyed
                .nodes
                .get(&node)
                .and_then(|(visit, _)| last.tables.sides.entries.get(visit));
            if entry.is_some_and(|(e, _)| e.node == node && modal(e)) {
                return true;
            }
        }
        live()
            .and_then(|visit| self.entries.rows.get(&visit))
            .is_some_and(|(e, _)| modal(e))
    }

    pub(super) fn slot_disabled(&self, reader: &ReaderProjection, slot: SlotId) -> bool {
        if SELECT & CARRIED == 0 {
            return false;
        }
        let disabled = PropId::Disabled as u16;
        reader
            .with_row(slot, |r| r.properties.flag(disabled) == Some(true))
            .unwrap_or(false)
    }

    /// Classify the pending core delta for both native and non-native revision builders.
    pub(super) fn pending_projection<const EDITS: bool>(
        &self,
        core: &Reader<'_>,
        numbers: &NodeNumbers,
        based: bool,
    ) -> PendingProjection {
        #[cfg(exact_native)]
        let moves = self.sites.moves;
        #[cfg(not(exact_native))]
        let moves = None;
        let mut change = based
            .then(|| match EDITS {
                true => core.pending_change_moving(moves),
                false => core.pending_updates().map(|updated| PendingChange {
                    updated,
                    ..Default::default()
                }),
            })
            .flatten();
        #[cfg(exact_native)]
        let moves = match (&mut change, &self.last) {
            (Some(change), Some(last)) if publication::Sites::<SELECT>::MOVES => {
                self.sites.moves(core, last, change)
            }
            _ => Default::default(),
        };
        if SELECT & exact_core_plan::MOUNTED_STYLE != 0 {
            let changed = change.as_mut().map(|change| &mut change.updated);
            self.sites
                .add_concentric(core, numbers, self.last.as_ref().zip(changed));
            #[cfg(exact_accent_roles)]
            if let Some((last, change)) = self.last.as_ref().zip(change.as_mut()) {
                self.sites
                    .add_accented(core, numbers, last, &mut change.updated);
            }
            #[cfg(all(exact_native, exact_translate_math))]
            if let Some((last, change)) = self.last.as_ref().zip(change.as_mut()) {
                self.sites
                    .add_offsets(core, numbers, last, &mut change.updated);
            }
        }
        #[cfg(all(exact_native, exact_bottom_bar))]
        if self.sites.bottom_bar {
            if let Some((last, change)) = self.last.as_ref().zip(change.as_mut()) {
                publication::bottom_bar::refresh(&core.reader(), numbers, last, change);
            }
        }
        #[cfg(all(exact_native, exact_window_rotors))]
        if const { SELECT & exact_core_plan::WINDOWS != 0 } {
            if let Some((last, change)) = self.last.as_ref().zip(change.as_mut()) {
                publication::rotors::refresh(core, numbers, last, &mut change.updated);
            }
        }
        if self.sites.projects_visibility() {
            if let Some((last, change)) = self.last.as_ref().zip(change.as_mut()) {
                publication::visibility::inherit(core, last, &mut change.updated);
            }
        }
        let keyed = |row: &exact_core::scene_delta::TextNode| {
            let held = numbers.held(row.id);
            let last = self.last.as_ref();
            publication::navigates(row)
                || held.is_some_and(|n| last.is_some_and(|l| l.keyed.holds(n)))
        };
        let structural = EDITS
            && change.as_ref().is_some_and(|c| {
                !(c.created.is_empty() && c.removed.is_empty() && c.parents.is_empty())
                    || self.status.routed()
                    || (self.sites.back_guards
                        && !self.entries.rows.is_empty()
                        && c.updated.iter().any(|r| {
                            r.properties
                                .string(exact_core::scene_delta::StringProperty::Id)
                                .is_some()
                                || r.properties
                                    .string(exact_core::scene_delta::StringProperty::NavigationBack)
                                    .is_some()
                        }))
                    || c.updated.iter().any(keyed)
            });
        let (mut stand, mut stacking) = (false, None);
        if let (Some(c), Some(last), true) = (&change, &self.last, structural) {
            let checked = self
                .sites
                .check_stacking_updates(core, None, last, &c.updated);
            stand = checked.is_some();
            if stand {
                stacking = self.sites.structure_keeps_stacking(core, last, c, numbers);
            }
        }
        PendingProjection {
            change,
            structural,
            stand,
            stacking,
            #[cfg(exact_native)]
            moves,
        }
    }
}

/// The pending core delta, classified for the revision builders.
pub(super) struct PendingProjection {
    pub(super) change: Option<PendingChange>,
    pub(super) structural: bool,
    /// Whether the stacking inputs of every node that a structural change keeps stand.
    #[cfg_attr(not(exact_native), allow(dead_code))]
    pub(super) stand: bool,
    /// The stacking inputs of the created nodes, where the change also keeps the paint order.
    pub(super) stacking: Option<Vec<(SlotId, stacking::Inputs)>>,
    /// The transforms of the nodes that only moved.
    #[cfg(exact_native)]
    pub(super) moves: exact_scene::Sides,
}

/// Allocated on the first retained list or refused reply.
#[cfg(not(exact_core_no_std))]
#[derive(Default)]
pub(super) struct CallReplies {
    pub(super) decoder: exact_plan::value::ReplyDecoder,
    pub(super) refusals: BTreeMap<Ticket, String>,
}

/// Session call provenance, refusal log and settlement counters.
#[cfg(not(exact_core_no_std))]
#[derive(Default)]
pub(super) struct CallMetrics {
    pub(super) replies: Option<Box<CallReplies>>,
    #[cfg(feature = "app-modules")]
    pub(super) activated: BTreeMap<Ticket, exact_engine_api::ContentOwnerId>,
    /// The action whose input released each call.
    #[cfg(exact_names_issuers)]
    pub(super) issuers: BTreeMap<Ticket, exact_plan::StrId>,
    #[cfg(feature = "app-modules")]
    pub(super) streams: data::subscriptions::Streams,
    #[cfg(exact_live_streams)]
    pub(super) live: data::events::Live,
    pub(super) keep_finished: core::cell::Cell<bool>,
    pub(super) settled: core::cell::Cell<usize>,
    pub(super) ticket_visits: core::cell::Cell<usize>,
}

#[cfg(not(exact_core_no_std))]
impl CallMetrics {
    pub(super) fn clear_decoder(&mut self) {
        if let Some(replies) = &mut self.replies {
            replies.decoder.clear();
        }
    }

    pub(super) fn reset(&mut self) {
        #[cfg(feature = "app-modules")]
        {
            self.activated.clear();
            self.streams = Default::default();
        }
        #[cfg(exact_live_streams)]
        self.live.reset();
        #[cfg(exact_names_issuers)]
        self.issuers.clear();
        self.replies = None;
        self.settled.set(0);
    }
}

/// Development and origin-provenance inspection state.
#[cfg(not(exact_core_no_std))]
#[derive(Default)]
pub(super) struct InspectionState {
    pub(super) sites: Option<sites::DevelopmentSites>,
    #[cfg(exact_engine_development)]
    pub(super) dev: Option<Box<development::DevState>>,
}

/// Test-only seeds and differential/coverage instrumentation.
#[cfg(test)]
#[derive(Default)]
pub(super) struct TestState {
    pub(super) policy_scans: core::cell::Cell<u32>,
    pub(super) seed: Seed,
    pub(super) check: Option<(usize, Vec<String>)>,
    /// Entries inspected for a controller allocation.
    #[cfg(not(exact_native))]
    pub(super) entries_read: core::cell::Cell<u64>,
    /// As `check`, of each scroll's coverage.
    pub(super) coverage: core::cell::RefCell<Option<(usize, Vec<String>)>>,
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32> KeptAnswers
    for CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    fn open_kept(&mut self, url: &str, kept: &[u8]) -> Result<String, Refusal> {
        self.open_kept_scoped(url, kept, None)
    }

    fn take_kept(&mut self) -> Option<Vec<u8>> {
        if !DATA {
            return None;
        }
        let store = self.kept.as_mut()?;
        if !store.dirty {
            return None;
        }
        store.dirty = false;
        if store.image.entries.is_empty() {
            return Some(Vec::new());
        }
        Some(store.image.encode())
    }
}

/// Publication and Back dispatch search one visit or the shared controls of its outlet.
/// A nested key starts a separate scope, even if it names the same control.
pub(super) fn back_control<T>(
    reader: &ReaderProjection,
    root: SlotId,
    name: &exact_core::scene_delta::Text,
    resolve: impl Fn(SlotId, bool) -> Option<T>,
) -> Option<T> {
    let mut stack = alloc::vec![root];
    while let Some(slot) = stack.pop() {
        let Some(row) = reader.get(slot) else {
            continue;
        };
        let props = &row.properties;
        if (slot != root && props.string(StringProperty::NavigationKey).is_some())
            || props.flag(PropId::Inert as u16) == Some(true)
        {
            continue;
        }
        if props.string(StringProperty::Id).as_ref() == Some(name) {
            if let Some(control) = resolve(slot, props.flag(PropId::Disabled as u16) == Some(true))
            {
                return Some(control);
            }
        }
        reader.append_children(slot, &mut stack).reverse();
    }
    None
}
