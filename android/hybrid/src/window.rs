//! Platform-agnostic Android multi-window `ExactApp`, `NavSnapshot`, `WindowIntent`,
//! lock-free `WindowWaker` `auth-fence`, and foldable hinge integration (`LLP 1212.003` D3).
//!
//! Hostless unit tests below run directly via `cargo test -p exact-android` on macOS/Linux
//! without requiring the Android NDK or `EXACT_CORE_LINKS`.

use crate::{AndroidMeasure, Session};
// Without a collection, the core engine opens through this trait.
#[allow(unused_imports)]
use exact_engine_api::Engine;
use exact_engine_api::{SafeAreaInsets, SegmentRect, Viewport, ViewportFold, WindowIntent};
use std::sync::Arc;

#[cfg(any(test, exact_root_settings))]
pub(crate) mod settings;

#[derive(Clone)]
pub struct AndroidApp {
    #[cfg(any(exact_kept_mutations, not(exact_core_product)))]
    kept_bound: Arc<std::sync::atomic::AtomicBool>,
    #[cfg(any(test, exact_android_delivery))]
    pub(crate) release_sequence: u64,
    /// Why the device last refused an update, and the refused sequence.
    #[cfg(any(test, all(exact_android_delivery, exact_update_refusals)))]
    pub(crate) refused: Arc<std::sync::Mutex<(String, u64)>>,
    #[cfg(any(test, exact_root_settings))]
    pub(crate) settings: Option<Arc<dyn exact_core_plan::RootSettings>>,
    /// The rows of `event_streams`, which the APK carries.
    #[cfg(exact_event_streams)]
    pub event_streams: std::sync::OnceLock<String>,
    #[cfg(any(exact_collection, not(any(target_os = "android", exact_core_product))))]
    pub(crate) collection: std::sync::OnceLock<Arc<crate::collection::Kept>>,
    pub app: Arc<exact_core_engine::ExactApp>,
}

impl AndroidApp {
    #[cfg(any(exact_kept_mutations, not(exact_core_product)))]
    pub fn set_kept_folder(&self, folder: impl AsRef<std::path::Path>) {
        if self.app.plan().has_kept_mutations() {
            self.app.set_kept_folder(folder);
            self.kept_bound
                .store(true, std::sync::atomic::Ordering::Release);
        }
    }

    #[cfg(any(exact_kept_mutations, not(exact_core_product)))]
    pub fn release_kept(&self) {
        self.app.release_kept();
    }

    pub fn from_bytes(plan_bytes: &[u8]) -> Result<Self, String> {
        let plan = crate::core_engine::decode(plan_bytes)?;
        Ok(Self {
            #[cfg(any(exact_kept_mutations, not(exact_core_product)))]
            kept_bound: Default::default(),
            app: exact_core_engine::ExactApp::new(plan),
            #[cfg(any(test, exact_android_delivery))]
            release_sequence: 0,
            #[cfg(any(test, all(exact_android_delivery, exact_update_refusals)))]
            refused: Default::default(),
            #[cfg(any(test, exact_root_settings))]
            settings: None,
            #[cfg(exact_event_streams)]
            event_streams: Default::default(),
            #[cfg(any(exact_collection, not(any(target_os = "android", exact_core_product))))]
            collection: Default::default(),
        })
    }

    #[cfg(any(test, all(exact_android_delivery, exact_update_refusals)))]
    pub(crate) fn refused(&self) -> std::sync::MutexGuard<'_, (String, u64)> {
        let refused = self.refused.lock();
        refused.unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn auth_epoch(&self) -> u64 {
        self.app.auth_epoch()
    }

    pub fn find_window_by_target(&self, target: &str) -> Option<u64> {
        self.app.find_window_by_target(target)
    }
}

/// The part of the window that its bars leave.
#[cfg(any(test, exact_native, target_os = "android", exact_android_open_url))]
pub(crate) fn inside(window: Viewport, bars: SafeAreaInsets) -> Viewport {
    Viewport {
        width: window.width - (bars.left + bars.right),
        height: window.height - (bars.top + bars.bottom),
        ..window
    }
}

/// A refused URL as a refusal names it: its RFC 3986 scheme, lowercased (a
/// letter, then letters, digits, `+`, `-` or `.`), after the leading C0
/// controls and spaces a URL parser strips, of at most 64 characters, or
/// "a URL with no scheme". Never its path or query, which can carry a token;
/// the engine's refusal detail repeats the URL, so a refusal reports its
/// reason and fix instead. The web host's `openURL` names it alike.
pub(crate) fn url_named(url: &str) -> String {
    match url_scheme(url) {
        None => "a URL with no scheme".to_owned(),
        Some(scheme) if scheme.len() > 64 => {
            "a URL whose scheme is longer than 64 characters".to_owned()
        }
        Some(scheme) => format!("{}:", scheme.to_ascii_lowercase()),
    }
}

pub(crate) fn url_scheme(url: &str) -> Option<&str> {
    let url = url.trim_start_matches(|c: char| c <= ' ');
    let end = url.find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')))?;
    let named = url.starts_with(|c: char| c.is_ascii_alphabetic()) && url[end..].starts_with(':');
    named.then_some(&url[..end])
}

#[cfg(test)]
#[path = "window_url_tests.rs"]
mod url_tests;

#[cfg(all(test, not(exact_core_product)))]
#[path = "window/kept_tests.rs"]
mod kept_tests;

#[cfg(all(feature = "tier2-text", exact_tier2_text))]
fn tier2_hook(
    app: &AndroidApp,
    bridge: impl exact_text_android::AndroidShaperBridge + 'static,
) -> impl FnOnce(&mut crate::core_engine::CoreEngine) -> Result<(), String> {
    let plan = app.app.plan().clone();
    move |engine| {
        crate::tier2_text::install_with_bridge(engine, Some(&plan), bridge);
        Ok(())
    }
}

// All four constructors share the window arguments. Kept answers and
// bytecode precede the viewport, while the optional text bridge comes last.
macro_rules! window_constructor {
    ($(#[$attr:meta])* $name:ident($($input:ident: $ty:ty),*)
        $(with $bridge:ident: $bound:path)?) => {
        $(#[$attr])*
        #[allow(clippy::too_many_arguments)]
        pub fn $name<M: AndroidMeasure $(, B: $bound + 'static)?>(
            app: &AndroidApp,
            session_id: u64,
            is_primary: bool,
            rooted: bool,
            initial_url: &str,
            saved_nav: Option<&[u8]>,
            $($input: $ty,)*
            viewport: Viewport,
            insets: SafeAreaInsets,
            measure: M,
            wake: impl Fn() + Send + Sync + 'static,
            $($bridge: B,)?
        ) -> Result<Self, String> {
            Self::new_in_app_with_hook(
                app,
                session_id,
                is_primary,
                rooted,
                initial_url,
                saved_nav,
                crate::BootInputs {
                    $($input,)*
                    ..Default::default()
                },
                viewport,
                insets,
                measure,
                wake,
                window_constructor!(@hook $(app, $bridge)?),
            )
        }
    };
    (@hook) => { |_| Ok(()) };
    (@hook $app:ident, $bridge:ident) => { tier2_hook($app, $bridge) };
}

#[cfg(any(test, exact_screen_turn, exact_android_large_text))]
pub(super) const SCREEN_SAMPLE: u32 =
    exact_plan::orientation::SCREEN | exact_core_plan::viewport_data::ANDROID_LARGE_TEXT;

#[cfg(any(test, exact_screen_turn, exact_android_large_text))]
pub(super) fn screen_bits(turn: u32) -> u32 {
    // The low three bits report rotation and natural orientation. Bit 3 is font scale.
    let large = if cfg!(any(test, exact_android_large_text)) && turn & 8 != 0 {
        exact_core_plan::viewport_data::ANDROID_LARGE_TEXT
    } else {
        0
    };
    if cfg!(any(test, exact_screen_turn)) {
        exact_plan::orientation::screen(turn, turn & 4 != 0) | large
    } else {
        large
    }
}

impl Session {
    /// Report a changed motion preference. The engine keeps the old one when it refuses the turn,
    /// so the next report tries again. Returns whether the owner must drain.
    #[cfg(any(test, exact_reduced_motion))]
    pub(crate) fn set_reduced_motion(&mut self, reduced: bool, now_ms: u64) -> bool {
        let preferences = self.engine.viewport_sample().preferences;
        if (preferences & 1 != 0) == reduced {
            return false;
        }
        self.update_preferences(preferences ^ 1, "reduced motion", now_ms);
        true
    }

    /// Report the pointers at hand: bit 0 a finger, bit 1 a mouse. Returns whether the owner must
    /// drain.
    #[cfg(any(test, exact_pointers))]
    pub(crate) fn set_pointers(&mut self, kinds: u32, now_ms: u64) -> bool {
        use exact_plan::pointers::{ALL, FINGER};
        let preferences = self.engine.viewport_sample().preferences;
        let next = preferences & !ALL | (kinds & 3) * FINGER;
        next != preferences && self.update_preferences(next, "pointers", now_ms)
    }

    /// Report the display's corner radius in dp, or that the display has none.
    #[cfg(any(test, exact_display_corner))]
    pub(crate) fn set_display_corner(&mut self, radius: Option<f32>, now_ms: u64) {
        match self.engine.set_display_corner(radius) {
            exact_engine_api::Verdict::Idle => {}
            exact_engine_api::Verdict::Accepted => self.pump_loader(now_ms),
            verdict => self.error = format!("display corner refused: {verdict:?} {radius:?}"),
        }
    }

    /// Commit the screen preferences with the window size that goes with them.
    #[cfg(any(test, exact_screen_turn, exact_android_large_text))]
    pub(crate) fn set_screen_turn(&mut self, turn: u32) {
        self.screen_turn = screen_bits(turn);
    }

    // A reused task can receive its URL while the activity is still stopped.
    #[cfg(any(test, exact_reduced_motion))]
    pub(crate) fn open_with_motion(&mut self, url: &str, reduced: bool, now_ms: u64) -> bool {
        self.set_reduced_motion(reduced, now_ms);
        (self.engine.viewport_sample().preferences & 1 != 0) == reduced
            && self.open_url_at(url, now_ms)
    }

    // The safe-area resize can repeat an inset refusal before the host reads the
    // launch error, which may also report a damaged navigation snapshot.
    pub(crate) fn record_resize_error(&mut self, error: String) {
        if self.error.is_empty() {
            self.error = error;
        }
    }

    /// Apply one window sample and return the padding used by the native view.
    /// The IME and system bars overlap at the bottom rather than stacking.
    #[cfg(any(test, target_os = "android", exact_android_open_url))]
    pub(crate) fn resize_window(
        &mut self,
        window: Viewport,
        bars: SafeAreaInsets,
        keyboard: f32,
        safe: bool,
        now_ms: u64,
    ) -> Option<f32> {
        use exact_core_engine::KeyboardPolicy;
        let policy = self.engine().keyboard_policy();
        let bottom = match policy {
            Some(KeyboardPolicy::ResizeVisual | KeyboardPolicy::Overlay) => bars.bottom,
            _ => bars.bottom.max(keyboard),
        };
        let mut viewport = window;
        let mut edges = bars;
        if safe {
            viewport = inside(window, SafeAreaInsets { bottom, ..bars });
            edges = SafeAreaInsets::default();
        } else if policy.is_none() {
            edges.bottom = bottom;
        } else if policy == Some(KeyboardPolicy::ResizeContent) && keyboard > 0. {
            viewport.height -= keyboard;
            edges.bottom = (bars.bottom - keyboard).max(0.);
        }
        if viewport.width <= 0. || viewport.height <= 0. {
            return None;
        }
        let mut sample = self.engine().viewport_sample();
        sample.width = viewport.width;
        sample.height = viewport.height;
        sample.font = viewport.font;
        sample.safe_area = edges;
        sample.keyboard_height = keyboard;
        #[cfg(any(test, exact_screen_turn, exact_android_large_text))]
        {
            sample.preferences &= !SCREEN_SAMPLE;
            sample.preferences |= self.screen_turn;
        }
        // Without a policy, the page or its bottom safe area already ends at the keyboard.
        let gap = if safe || policy.is_none() {
            bottom
        } else {
            window.height - viewport.height
        };
        let verdict = self.engine_mut().resize_placed(sample, gap);
        let refused = crate::resize_error(&self.engine, "resize", verdict);
        self.pump_loader(now_ms);
        if let Some(error) = refused {
            self.record_resize_error(error);
            return None;
        }
        Some(bottom)
    }

    window_constructor! {
        /// Boot a multi-window session attached to a shared `AndroidApp` (LLP 1212.003 D3).
        /// A refusal names whether the plan or the initial URL failed.
        new_in_app()
    }

    window_constructor! {
        /// Boot with optional persisted `EXKP` answers (LLP 1240.002 D4).
        /// Secondary and rooted windows ignore kept answers (P12).
        new_in_app_with_kept(kept: Option<&[u8]>)
    }

    window_constructor! {
        /// Boot with optional kept answers and precompiled `app.ibc` bytecode.
        new_in_app_with_kept_and_ibc(kept: Option<&[u8]>, ibc: Option<Vec<u8>>)
    }

    window_constructor! {
        /// Install the Tier-2 text bridge before opening the window (LLP 1236.000 D4).
        #[cfg(all(feature = "tier2-text", exact_tier2_text))]
        new_in_app_tier2_with_bridge() with bridge: exact_text_android::AndroidShaperBridge
    }

    #[allow(clippy::too_many_arguments)]
    #[doc(hidden)]
    pub fn new_in_app_with_hook<M: AndroidMeasure>(
        app: &AndroidApp,
        session_id: u64,
        is_primary: bool,
        rooted: bool,
        initial_url: &str,
        saved_nav: Option<&[u8]>,
        mut inputs: crate::BootInputs<'_>,
        viewport: Viewport,
        insets: SafeAreaInsets,
        measure: M,
        wake: impl Fn() + Send + Sync + 'static,
        before_open: impl FnOnce(&mut crate::core_engine::CoreEngine) -> Result<(), String>,
    ) -> Result<Self, String> {
        #[cfg(any(exact_kept_mutations, not(exact_core_product)))]
        if app.app.plan().has_kept_mutations()
            && !app.kept_bound.load(std::sync::atomic::Ordering::Acquire)
        {
            return Err(
                "Kept mutations require the host to call bindKeptMutations before opening a window"
                    .into(),
            );
        }
        #[cfg(all(feature = "ibex-carrier", any(test, exact_android_delivery)))]
        if let (1.., Some(ibc)) = (app.release_sequence, inputs.ibc.as_deref()) {
            exact_core_engine::ibex_carrier::IbexAppCarrier::verify_update_load::<
                { cfg!(exact_app_http) },
                { cfg!(exact_app_secrets) },
            >(ibc)
            .map_err(|error| format!("Cannot load the update's app.ts: {error}"))?;
        }
        #[cfg(all(feature = "data-actor", exact_local_calls))]
        let wake = {
            let callback = std::sync::Arc::new(wake);
            if let Some(names) = option_env!("EXACT_ANDROID_ACTOR") {
                inputs.data_actor = Some((
                    names.split(',').map(String::from).collect(),
                    callback.clone(),
                ));
            }
            move || callback()
        };
        let mut engine = crate::core_engine::boot_in_app(
            app,
            session_id,
            is_primary,
            rooted,
            Box::new(crate::CachedMeasure::new(measure)),
            viewport,
            wake,
        )
        .map_err(|r| format!("the session refused the plan: {r}"))?;
        before_open(&mut engine)?;
        if !is_primary || rooted {
            inputs.kept = None;
        }
        #[cfg(exact_event_streams)]
        let inputs = crate::BootInputs {
            event_streams: app
                .event_streams
                .get()
                .map_or(inputs.event_streams, String::as_str),
            ..inputs
        };
        let url = if initial_url.is_empty() {
            "/"
        } else {
            initial_url
        };
        Self::open_window(engine, viewport, insets, inputs, url, saved_nav)
    }

    #[cfg(any(exact_page, not(exact_core_product)))]
    pub fn set_window_visibility(
        &mut self,
        focused: bool,
        hidden: bool,
        loader_now_ms: u64,
    ) -> bool {
        let changed = self.engine.set_window_visibility(focused, hidden);
        self.settle_window(changed, "window visibility", loader_now_ms)
    }

    /// The counter of this window, when the app reads `exactFrames()`.
    #[cfg(any(exact_frame_counts, not(exact_core_product)))]
    pub fn frame_counts(&mut self) -> Option<exact_core_plan::host_facts::FrameCounts> {
        self.engine.frame_counts()
    }

    /// Give `exactFrames()` its current counts as the window leaves the screen or returns.
    #[cfg(any(exact_frame_counts, not(exact_core_product)))]
    pub fn refresh_frame_counts(&mut self, loader_now_ms: u64) -> bool {
        let changed = self.engine.refresh_frame_counts();
        self.settle_window(changed, "frame counts", loader_now_ms)
    }

    /// Run the tasks that the change makes due, drain the owner for changed subscriptions and
    /// report any refusal. The host's timer stops before the page is hidden and starts after it
    /// is shown, so a task left to that timer would miss a change or see two as none.
    #[cfg(any(exact_page, exact_frame_counts, not(exact_core_product)))]
    fn settle_window(
        &mut self,
        changed: Result<bool, exact_core_plan::ActionError>,
        what: &str,
        loader_now_ms: u64,
    ) -> bool {
        match changed {
            Ok(true) => {
                self.pump_loader(loader_now_ms);
                #[cfg(any(exact_clock, not(exact_core_product)))]
                self.run_due(loader_now_ms);
            }
            Ok(false) => return false,
            Err(error) => self.error = format!("{what} refused: {error:?}"),
        }
        true
    }

    /// Gives this window the last refusal of `app`. Returns whether the window must be drained.
    #[cfg(any(test, all(exact_android_delivery, exact_update_refusals)))]
    pub(crate) fn show_refusal(&mut self, app: &AndroidApp, loader_now_ms: u64) -> bool {
        let refused = app.refused().clone();
        let shown = self.engine.try_update_host_facts(|facts| {
            facts.delivery.refused = refused;
            Ok(())
        });
        match shown {
            Ok(true) => self.pump_loader(loader_now_ms),
            Ok(false) => return false,
            Err(error) => self.error = format!("refused update not shown: {error}"),
        }
        true
    }

    /// Navigate this window to `url` on its single-writer owner thread and pump loader state.
    pub fn open_url(&mut self, url: &str) -> bool {
        self.open_url_at(url, 0)
    }

    /// Navigate this window to `url` at monotonic timestamp `now_ms`, releasing new requests
    /// and aborting cancelled flights immediately (`LLP 1240.001` D4).
    pub fn open_url_at(&mut self, url: &str, now_ms: u64) -> bool {
        match self.engine.open(url) {
            Ok(_) => {
                self.pump_loader(now_ms);
                true
            }
            Err(e) => {
                self.error = format!("open {} failed: {:?} ({})", url_named(url), e.reason, e.fix);
                false
            }
        }
    }

    /// Export a fenced `NavSnapshot` for `Activity.onSaveInstanceState`.
    pub fn export_nav_snapshot(&self) -> Option<Vec<u8>> {
        self.engine.export_nav_snapshot()
    }

    /// Restore a fenced `NavSnapshot` validating schema, route digest, `auth_epoch`, and guards.
    pub fn restore_nav_snapshot(&mut self, bytes: &[u8]) -> bool {
        match self.engine.restore_nav_snapshot(bytes) {
            Ok(()) => true,
            Err(e) => {
                self.error = e;
                false
            }
        }
    }

    /// Apply any sibling `auth-fence` broadcast before draining input or presenting frames.
    pub fn sync_auth_fence(&mut self) -> bool {
        self.sync_auth_fence_at(0)
    }

    /// Apply any sibling `auth-fence` broadcast at `now_ms` and pump loader cancellations/work.
    pub fn sync_auth_fence_at(&mut self, now_ms: u64) -> bool {
        let changed = self.engine.sync_auth_fence();
        #[cfg(exact_app_library)]
        self.sync_app_libraries_account(changed);
        if changed {
            self.pump_loader(now_ms);
        }
        changed
    }

    /// Take what the app's other windows did: a sign-out or a saved setting (`LLP 1172.009` E7),
    /// and the answers of the collection's store.
    /// When this is true, the host drains the session.
    pub fn wake_window(&mut self, now_ms: u64) -> bool {
        let fenced = self.sync_auth_fence_at(now_ms);
        let adopted = self.engine.take_adopted_settings();
        if adopted {
            self.pump_loader(now_ms);
        }
        #[cfg(any(exact_collection, not(any(target_os = "android", exact_core_product))))]
        let answered = self.engine.take_answers();
        #[cfg(not(any(exact_collection, not(any(target_os = "android", exact_core_product)))))]
        let answered = false;
        #[cfg(all(feature = "data-actor", exact_local_calls))]
        let answered = self.data_actor.as_mut().is_some_and(|actor| {
            let drained = actor.drain(&mut self.engine, &mut self.local_calls);
            #[cfg(not(exact_no_actor_modules))]
            let drained = drained || actor.revokes() || self.local_calls.has_pending();
            drained
        }) || answered;
        if answered {
            self.pump_loader(now_ms);
        }
        #[cfg(any(exact_kept_mutations, not(exact_core_product)))]
        if self.engine.plan().has_kept_mutations() {
            self.run_due(now_ms);
            self.pump_loader(now_ms);
            return true;
        }
        fenced || adopted || answered
    }

    /// Drain pending outbound multi-window intents (`Open` / `Close`).
    pub fn take_window_intents(&mut self) -> Vec<WindowIntent> {
        self.engine.take_window_intents()
    }

    /// Update foldable dual-screen posture and physical vertical hinge rectangle in dp.
    pub fn set_fold_geometry(&mut self, dual_screen: bool, hinge_x: u32, hinge_w: u32) {
        self.engine.set_fold_geometry(dual_screen, hinge_x, hinge_w);
    }

    /// Apply horizontal (tabletop `1×2`) or vertical (book/separating `2×1`) foldable geometry
    /// atomically through [`exact_engine_api::ViewportSample`] (`LLP 1245.000` S1).
    pub fn set_viewport_fold(
        &mut self,
        dual_screen: bool,
        horizontal: bool,
        hinge_x: u32,
        hinge_w: u32,
        hinge_y: u32,
        hinge_h: u32,
    ) {
        let mut sample = self.engine.viewport_sample();
        let (w, h) = (sample.width, sample.height);
        sample.fold = if !dual_screen {
            ViewportFold::continuous()
        } else {
            let (axis, lead, span) = if horizontal {
                (h, hinge_y as f32, hinge_h as f32)
            } else {
                (w, hinge_x as f32, hinge_w as f32)
            };
            let separating = lead > 0.0 && lead + span < axis;
            let (first, second_start) = if separating {
                (lead, lead + span)
            } else {
                ((axis * 0.5).max(0.0), (axis * 0.5).max(0.0))
            };
            let second = (axis - second_start).max(0.0);
            let (cols, rows, s0, s1) = if horizontal {
                (
                    1,
                    2,
                    SegmentRect::new(0.0, 0.0, w, first),
                    SegmentRect::new(0.0, second_start, w, second),
                )
            } else {
                (
                    2,
                    1,
                    SegmentRect::new(0.0, 0.0, first, h),
                    SegmentRect::new(second_start, 0.0, second, h),
                )
            };
            let (hx, hw, hy, hh) = if !separating {
                (0.0, 0.0, 0.0, 0.0)
            } else if horizontal {
                (0.0, 0.0, lead, span)
            } else {
                (lead, span, 0.0, 0.0)
            };
            ViewportFold {
                posture: 1,
                cols,
                rows,
                separating,
                hinge_x: hx,
                hinge_w: hw,
                hinge_y: hy,
                hinge_h: hh,
                segment_count: 2,
                segments: [s0, s1, SegmentRect::default(), SegmentRect::default()],
            }
        };
        let _ = self.engine.resize_with_sample(sample);
    }

    /// Active outlet-local split column rectangles for `entries_delta` publication.
    #[cfg(any(exact_back_fence, not(target_os = "android")))]
    pub(crate) fn column_rects(&self) -> Vec<exact_route::ColumnRect> {
        self.engine.column_rects()
    }
}

#[cfg(any(test, exact_quiet_push))]
fn same_push_location(path: &str, shown: &str) -> bool {
    use exact_route::loc::url::{unique_search_params, web_path_key};
    let location = |url: &str| {
        let path = url.split(['?', '#']).next()?;
        Some((
            web_path_key(path, false)?.into_owned(),
            unique_search_params(url)?,
        ))
    };
    path.len() <= 2048 && location(path).is_some_and(|target| Some(target) == location(shown))
}

#[cfg(any(test, exact_quiet_push))]
pub(crate) fn push_page(
    snapshot: &exact_scene::Snapshot,
    plan: &exact_plan::Plan,
    path: &str,
) -> Option<u32> {
    let entries = snapshot.entries();
    let top = entries
        .into_iter()
        .filter(|(row, _)| row.visit & exact_route::PLACEHOLDER_VISIT_BIT == 0)
        .max_by_key(|(row, _)| {
            (
                row.presented_stack != 0,
                row.modal_group,
                row.stack_order(),
                row.visit,
            )
        });
    let (row, url) = top?;
    (row.node != 0
        && row
            .route
            .checked_sub(1)
            .and_then(|i| plan.routes.get(i as usize))
            .is_some_and(|route| !route.notfound)
        && same_push_location(path, url))
    .then_some(row.node)
}

#[cfg(test)]
mod boot_tests;
#[cfg(all(test, exact_native))]
mod opening_tests;

#[cfg(test)]
mod tests {
    use crate::entries_delta::{
        columns_disjoint_for_occlusion, decode_entries_tail, encode_entries_tail,
        extract_entries_with as extract_entries, predictive_back_enabled, EntryDeltaRow,
    };
    use exact_core_engine::{CoreEngine, ExactApp, HostInputs};
    use exact_core_plan::StyleColumn;
    use exact_engine_api::{
        Acknowledgement, Answered, Engine, Event, Question, Verdict, Viewport, WindowIntent,
    };
    use exact_plan::Plan;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    fn host(width: f32) -> HostInputs {
        HostInputs {
            viewport: Viewport {
                width,
                height: 800.0,
                font: 16.0,
            },
            platform: Box::new(crate::CachedMeasure::new(crate::FixedMeasure)),
            column: StyleColumn::Web,
        }
    }

    fn take_and_apply(engine: &mut CoreEngine, snap: &mut exact_scene::Snapshot) {
        let rev = engine.take_revision().unwrap().expect("expected revision");
        snap.apply(&rev).expect("apply ok");
        let h = rev.header;
        let ack = Acknowledgement::new(h.session, h.revision, h.generation);
        assert_eq!(engine.acknowledge(ack), Verdict::Accepted);
    }

    pub(super) const ANDROID_MULTI_WINDOW_APP: &str =
        include_str!("../tests/fixtures/multi-window/app.contract");

    const ANDROID_SPLIT_APP: &str = r#"
routes nav
  inbox "/" split Inbox width=280 minWidth=600 empty=NoMessage
    thread "/inbox/:id: uint" Thread
  notfound NotFound

component App
  view
    main width="100%" height="100%"
      outlet

component Inbox
  view
    column
      input value="" placeholder="Filter" aria-label="Filter" testId="filter-field"
      text "Inbox"

component Thread
  props
    id: number
  view
    text `Thread ${id}`

component NoMessage
  view
    text "Pick a message"

component NotFound
  props
    url: string
  view
    text url
"#;

    const ANDROID_TABBED_APP: &str = r#"
routes nav
  tab inbox "/"
    thread "/inbox/:id: uint"
  tab settings "/settings"
  notfound

component App
  view
    main navigationKey=`${top(nav).id}` width="100%" height="100%"
      for t in nav.tabs key=t.name
        for e in t.stack key=e.id
          column navigationKey=`${e.id}`
            if e.name == "inbox"
              text "Inbox"
            if e.name == "thread"
              text "Thread"
            if e.name == "settings"
              text "Settings"
"#;

    #[test]
    fn stale_nav_snapshot_rejected_and_sibling_activity_receives_auth_fence_waker_1212_003() {
        let plan = contract::compile(ANDROID_MULTI_WINDOW_APP).expect("compiles");
        let app = ExactApp::new(Plan::decode(&plan.encode()).expect("decodes"));

        let mut primary = CoreEngine::new(app.plan(), 1, host(412.0)).expect("primary");
        primary.attach_app(app.clone(), true, || {});
        primary.open("/secret").expect("open primary /secret");
        let mut snap1 = exact_scene::Snapshot::default();
        take_and_apply(&mut primary, &mut snap1);

        // Export `onSaveInstanceState` NavSnapshot while signed in at epoch 0.
        let saved_nav = primary.export_nav_snapshot().expect("export nav snapshot");
        assert_eq!(app.auth_epoch(), 0);

        // Open secondary Activity rooted at `/secret` with a WindowWaker.
        let sibling_wakes = Arc::new(AtomicUsize::new(0));
        let wakes_cb = sibling_wakes.clone();
        let mut secondary = CoreEngine::new(app.plan(), 2, host(412.0)).expect("secondary");
        secondary.attach_app(app.clone(), false, move || {
            wakes_cb.fetch_add(1, Ordering::SeqCst);
        });
        secondary
            .open_rooted("/secret")
            .expect("open rooted secondary");
        let mut snap2 = exact_scene::Snapshot::default();
        take_and_apply(&mut secondary, &mut snap2);
        assert_eq!(
            app.find_window_by_target("exact:entity:secret:/secret"),
            Some(1)
        );

        // Sign out on primary: advances auth_epoch and wakes sibling Activity lock-free.
        primary.open("/").expect("go home");
        let _ = primary.take_revision();
        let sign_out_btn = match primary
            .sync(Question::Find {
                test_id: "sign-out".into(),
            })
            .expect("find")
        {
            Answered::Node(Some(id)) => id,
            other => panic!("missing sign-out button: {other:?}"),
        };
        assert_eq!(
            primary.post(Event::Press { node: sign_out_btn }),
            Verdict::Queued
        );
        assert_eq!(primary.run(), Verdict::Accepted);
        assert_eq!(app.auth_epoch(), 1);
        assert_eq!(sibling_wakes.load(Ordering::SeqCst), 1);

        // Sibling Activity handles wake on its owner executor: resets to `/login` and emits Close.
        assert!(secondary.sync_auth_fence());
        assert_eq!(secondary.url(), "/login");
        let intents = secondary.take_window_intents();
        assert!(matches!(
            intents.as_slice(),
            [WindowIntent::Close { force: true, .. }]
        ));

        // The saved snapshot predates sign-out and belongs to the previous epoch.
        let mut recreated = CoreEngine::new(app.plan(), 3, host(412.0)).expect("recreated");
        recreated.attach_app(app.clone(), true, || {});
        recreated.open("/login").expect("open recreated");
        assert!(recreated.restore_nav_snapshot(&saved_nav).is_err());
        assert_eq!(recreated.url(), "/login");
    }

    #[test]
    fn quiet_push_query_matches_route_parameters() {
        for url in ["/?q=a+b&flag", "/?flag=&q=a%20b&", "/?&flag&&q=a+b"] {
            assert!(super::same_push_location(url, "/?flag=&q=a%20b"), "{url}");
        }
        assert!(!super::same_push_location("/?q=a%2Bb", "/?q=a+b"));
        for url in ["/?a=%ff", "/?a=%", "/?a=1&%61=1", "/%2e/", "/../"] {
            assert!(!super::same_push_location(url, url), "{url}");
        }
    }

    #[test]
    fn quiet_push_matches_only_the_presented_conversation() {
        let plan = contract::compile(ANDROID_SPLIT_APP).unwrap();
        let app = ExactApp::new(Plan::decode(&plan.encode()).unwrap());
        let mut engine = CoreEngine::new(app.plan(), 10, host(412.0)).unwrap();
        engine.attach_app(app.clone(), true, || {});
        let mut snap = exact_scene::Snapshot::default();
        engine.open("/inbox/12").unwrap();
        take_and_apply(&mut engine, &mut snap);
        let matches = |url| super::push_page(&snap, engine.plan(), url).is_some();
        assert!(matches("/inbox/%31%32#latest"), "{:?}", snap.entries());
        for other in ["/", "/inbox/13", "/inbox/12?x=1", "/inbox/12/"] {
            assert!(!matches(other), "{other}");
        }
        let shown = "/inbox/12?q=a%20b&x=1";
        assert!(super::same_push_location(
            "/inbox/12?x=1&q=a%20b#top",
            shown
        ));
        assert!(!super::same_push_location("/inbox/12?q=a%20b&x=2", shown));
        assert!(!super::same_push_location(
            "/inbox/12?q=a%20b&x=2&x=1",
            shown
        ));
        engine.open("/missing").unwrap();
        take_and_apply(&mut engine, &mut snap);
        assert!(super::push_page(&snap, engine.plan(), "/missing").is_none());
    }

    #[test]
    fn android_entries_delta_foldable_occlusion_and_selected_tab_predictive_back_1212_003() {
        fn open_entries(
            engine: &mut CoreEngine,
            snap: &mut exact_scene::Snapshot,
            url: &str,
        ) -> Vec<EntryDeltaRow> {
            engine.open(url).expect("open route");
            take_and_apply(engine, snap);
            extract_entries(
                snap,
                &engine.column_rects(),
                engine.selected_tab_orders(),
                engine.back_top_visit(),
            )
        }

        // Unrouted empty entries serialize to 0 bytes (P9).
        let mut empty_buf = Vec::new();
        encode_entries_tail(&mut empty_buf, &[]);
        assert!(empty_buf.is_empty());

        let plan = contract::compile(ANDROID_SPLIT_APP).expect("compiles");
        let app = ExactApp::new(Plan::decode(&plan.encode()).expect("decodes"));

        // Boot split app on foldable 832dp with hinge [400, 432) at root `/`.
        let mut engine = CoreEngine::new(app.plan(), 10, host(832.0)).expect("engine");
        engine.attach_app(app.clone(), true, || {});
        engine.set_fold_geometry(true, 400, 32);
        let mut snap = exact_scene::Snapshot::default();
        let entries = open_entries(&mut engine, &mut snap, "/");
        assert!(
            super::push_page(&snap, engine.plan(), "/").is_some(),
            "{:?}",
            snap.entries()
        );
        let rects = engine.column_rects();
        assert_eq!(rects.len(), 2);
        assert_eq!((rects[0].x_px, rects[0].width_px), (0, 400));
        assert_eq!((rects[1].x_px, rects[1].width_px), (432, 400));

        // Roundtrip binary delta tail encoding.
        let mut tail = Vec::new();
        encode_entries_tail(&mut tail, &entries);
        let decoded = decode_entries_tail(&tail).expect("decodes tail");
        assert_eq!(decoded, entries);

        // At the split root, the placeholder must leave Back to the launcher.
        let col0 = entries
            .iter()
            .find(|e| e.selected && !e.is_placeholder())
            .expect("col 0 inbox");
        let col1_ph = entries
            .iter()
            .find(|e| e.selected && e.is_placeholder())
            .expect("col 1 placeholder");
        assert_eq!((col0.col_x, col0.col_w), (0.0, 400.0));
        assert_eq!((col1_ph.col_x, col1_ph.col_w), (432.0, 400.0));
        assert!(
            columns_disjoint_for_occlusion(Some(col0), Some(col1_ph)),
            "column 0 EditText must not be treated as occluded by column 1"
        );
        assert!(!predictive_back_enabled(&entries));

        let deep_entries = open_entries(&mut engine, &mut snap, "/inbox/42");
        assert!(predictive_back_enabled(&deep_entries));

        // An inactive tab must leave Back to the launcher at the selected tab's root.
        let tab_plan = contract::compile(ANDROID_TABBED_APP).expect("tabbed compiles");
        let tab_app = ExactApp::new(Plan::decode(&tab_plan.encode()).expect("tabbed decodes"));
        let mut tab_engine = CoreEngine::new(tab_app.plan(), 11, host(412.0)).expect("tab engine");
        let mut tab_snap = exact_scene::Snapshot::default();
        let tab_entries = open_entries(&mut tab_engine, &mut tab_snap, "/");
        assert!(!predictive_back_enabled(&tab_entries));
        let tab_deep = open_entries(&mut tab_engine, &mut tab_snap, "/inbox/7");
        assert!(predictive_back_enabled(&tab_deep));

        // Seeded check: a placeholder entry (even if marked is_back_top) never enables Predictive Back.
        let mut root = *col0;
        let mut placeholder = *col1_ph;
        let mut inactive = *deep_entries.iter().find(|e| e.is_back_top).unwrap();
        inactive.selected = false;
        inactive.is_back_top = false;
        root.is_back_top = true;
        placeholder.is_back_top = false;
        assert!(predictive_back_enabled(&[root, placeholder, inactive]));
        root.is_back_top = false;
        placeholder.is_back_top = true;
        assert!(!predictive_back_enabled(&[root, placeholder, inactive]));
    }
}
