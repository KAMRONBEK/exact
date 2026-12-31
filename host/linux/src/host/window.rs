//! What a window tells its app: its focus, whether it can be seen, and how it is shown.
use super::*;

/// What a window tells its app beside its size.
#[cfg(any(feature = "desktop", feature = "frames"))]
#[derive(Clone, Copy, Default)]
pub(crate) struct WindowFacts {
    /// The window fills its display.
    pub full: bool,
    /// The desktop asks for dark windows, whatever scheme the app chose for itself.
    pub dark: bool,
    pub reduced: bool,
    /// The bits of `exact_plan::pointers`; none when the desktop names no device.
    pub pointers: u32,
    /// How the display is turned, as `exact_plan::orientation::SCREEN` bits; none in an app that
    /// does not read it.
    pub screen: u32,
    /// How far the window has scrolled its page to the right and down.
    pub page: [f32; 2],
}

#[cfg(any(feature = "desktop", feature = "frames"))]
impl WindowFacts {
    /// The preferences to give an engine that has `now`; none when it knows these facts already.
    pub fn news(self, now: u32) -> Option<u32> {
        // The bits of `exact_plan`'s viewport preferences. `fullscreen` is display mode 2.
        const MASK: u32 =
            1 | 1 << 4 | 7 << 11 | exact_plan::pointers::ALL | exact_plan::orientation::SCREEN;
        let facts = u32::from(self.reduced)
            | u32::from(self.dark) << 4
            | u32::from(self.full) << 12
            | self.pointers
            | self.screen;
        (now & MASK != facts).then_some(now & !MASK | facts)
    }

    /// Whether the collection's engine learned something, and must settle.
    #[cfg(feature = "origin")]
    pub fn tell(self, engine: &mut exact_engine_origin::Collecting) -> bool {
        engine.engine_mut().scroll_page(self.page);
        let now = engine.engine().viewport_sample().preferences;
        // `measured` runs the replies that wait, so only a caller that settles may call it.
        let news = self.news(now);
        news.is_some_and(|next| {
            engine.measured(|engine| engine.resize_preferences(next));
            true
        })
    }
}

/// Tell an engine how its display is turned, as `exact_plan::orientation::SCREEN` bits. Returns
/// whether that is new.
#[cfg(any(feature = "contrast", feature = "signed-live"))]
pub fn turn<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>(
    engine: &mut CoreEngine<DATA, EDITS, ROUTES, SELECT>,
    screen: u32,
) -> bool {
    prefer(engine, exact_plan::orientation::SCREEN, screen)
}

/// Tell an engine whether the person asks for less motion. Returns whether that is new.
#[cfg(feature = "motion")]
pub fn reduced_motion<
    const DATA: bool,
    const EDITS: bool,
    const ROUTES: bool,
    const SELECT: u32,
>(
    engine: &mut CoreEngine<DATA, EDITS, ROUTES, SELECT>,
    reduced: bool,
) -> bool {
    prefer(engine, 1, reduced.into())
}

/// Set these bits of the viewport preferences to `value`. Returns whether that is new.
#[cfg(any(
    feature = "contrast",
    feature = "signed-live",
    feature = "full-screen",
    feature = "motion"
))]
fn prefer<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>(
    engine: &mut CoreEngine<DATA, EDITS, ROUTES, SELECT>,
    bits: u32,
    value: u32,
) -> bool {
    let now = engine.viewport_sample().preferences;
    let next = now & !bits | value;
    if next != now {
        engine.resize_preferences(next);
    }
    next != now
}

impl<
        C: Calls,
        H: Http,
        const DATA: bool,
        const EDITS: bool,
        const ROUTES: bool,
        const SELECT: u32,
    > Host<C, H, DATA, EDITS, ROUTES, SELECT>
{
    /// Tell the app whether its window has the keyboard and can be seen.
    #[cfg(feature = "place")]
    pub fn follow_window(&mut self, focused: bool, hidden: bool) -> Result<(), String> {
        #[cfg(feature = "app-code-life")]
        self.calls.window_active(focused && !hidden);
        let changed = self.engine.set_window_visibility(focused, hidden);
        self.follow_page(changed)
    }

    /// As [`Self::follow_window`], for a window that the app keeps while it is hidden.
    #[cfg(feature = "kept-window")]
    pub fn follow_kept(&mut self, focused: bool, kept: bool, restores: u16) -> Result<(), String> {
        #[cfg(feature = "app-code-life")]
        self.calls.window_active(focused && !kept);
        let changed = self.engine.keep_window(focused, false, kept, restores);
        self.follow_page(changed)
    }

    /// Bring the window back, at the page of the reminder that the person clicked.
    #[cfg(feature = "reminder-clicks")]
    pub(super) fn open_reminder(&mut self, path: Option<String>) {
        self.asked_window = Some(true);
        let Some(mut path) = path else { return };
        if crate::navigation::check_path(self.engine.plan(), &path).is_err() {
            eprintln!("The reminder page is unavailable. Opening the start page.");
            path = self.start.to_string();
        }
        match self.engine.open(&path) {
            Ok(_) => {
                let part = path.split_once('#').map(|(_, part)| part.to_owned());
                self.aimed.extend(
                    part.map(|id| Aim::Element(Aimed::Reveal(reveal::Align::FRAGMENT), id)),
                );
            }
            Err(refusal) => eprintln!("Could not open the reminder. {}", refusal.fix),
        }
    }

    /// Tell the app whether its window fills the display.
    #[cfg(feature = "full-screen")]
    pub fn follow_screen(&mut self, full: bool) -> Result<(), String> {
        // The display mode of `exact_plan`'s viewport preferences: 0 is a window, 2 the full screen.
        if prefer(&mut self.engine, 7 << 11, u32::from(full) << 12) {
            self.settle()?;
        }
        Ok(())
    }

    /// Tell the app whether the person asks for less motion.
    #[cfg(feature = "motion")]
    pub fn follow_motion(&mut self, reduced: bool) -> Result<(), String> {
        if reduced_motion(&mut self.engine, reduced) {
            self.settle()?;
        }
        Ok(())
    }

    #[cfg(feature = "motion-ends")]
    pub fn swap_target_poses(&mut self, poses: &mut motion::TargetPoses) -> bool {
        self.engine.swap_target_poses(poses)
    }

    /// Exchange `frame` with the presented one, so that a press goes to what a person saw then.
    #[cfg(feature = "motion-ends")]
    pub fn swap_presented(&mut self, frame: &mut crate::paint::Painted) {
        if let Some(presented) = &mut self.presented {
            std::mem::swap(presented, frame);
        }
    }

    /// Tell the app how its display is turned.
    #[cfg(feature = "contrast")]
    pub fn follow_turn(&mut self, screen: u32) -> Result<(), String> {
        if turn(&mut self.engine, screen) {
            self.settle()?;
        }
        Ok(())
    }

    /// Answer `exactViewport()` and the media queries of the app's styles.
    #[cfg(feature = "desktop")]
    pub(crate) fn follow_window(&mut self, facts: WindowFacts) -> Result<(), String> {
        self.engine.scroll_page(facts.page);
        let now = self.engine.viewport_sample().preferences;
        let Some(next) = facts.news(now) else {
            return Ok(());
        };
        self.engine.resize_preferences(next);
        self.settle()
    }

    #[cfg(any(feature = "place", feature = "kept-window"))]
    fn follow_page(&mut self, changed: Result<bool, impl std::fmt::Debug>) -> Result<(), String> {
        if changed.map_err(|e| format!("window state: {e:?}"))? {
            self.settle()?;
        }
        Ok(())
    }
}
