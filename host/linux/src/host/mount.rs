use super::*;

#[cfg(all(target_os = "linux", feature = "signed-live"))]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Request {
    Check,
    Activate,
}

#[cfg(all(target_os = "linux", feature = "signed-live"))]
impl Host {
    pub(crate) fn ready_for_update(&self) -> bool {
        self.asked.is_empty()
            && !self.posted
            && self.editor.is_none()
            && self.typing.is_none()
            && self.contact.is_none()
            && self.unshown.is_none()
            && !self.awaiting_display
            && self.menus.stack.is_empty()
            && self.engine.open_modals().is_empty()
            && self.engine.drain_terminal_live_tickets().is_empty()
    }
}

/// A fixed accent is already a pair of sRGB literals. A dial publishes its
/// current pair on the root and each auto scope, so it needs no default here.
#[cfg(not(feature = "contrast"))]
fn design_accent(plan: &Plan) -> Option<[u32; 2]> {
    let row = plan
        .theme
        .iter()
        .find(|r| plan.str(r.role).eq_ignore_ascii_case("AccentColor"))?;
    let value = plan.str(row.value);
    Some([
        exact_core_plan::scheme_colour(value, false)?,
        exact_core_plan::scheme_colour(value, true)?,
    ])
}

pub(super) fn inputs(size: (u32, u32), platform: Box<dyn StyledPlatform>) -> HostInputs {
    HostInputs {
        viewport: viewport(size),
        platform,
        column: StyleColumn::Neutral,
    }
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
    /// Inspect a plan once for all windows opened from the result.
    pub fn admit(plan: impl IntoPlan, mut links: Links) -> Result<Admitted<DATA, SELECT>, String> {
        exact_core_engine::link_routes::<ROUTES>(&mut links);
        links.style_column.get_or_insert(StyleColumn::Neutral);
        Admitted::new(plan, links.in_outlet::<DATA>())
    }

    pub(crate) fn start_measured(
        plan: impl IntoPlan,
        (session, url, configure): (
            u64,
            &str,
            impl FnOnce(&mut CoreEngine<DATA, EDITS, ROUTES, SELECT>),
        ),
        calls: C,
        http: H,
        size: (u32, u32),
        links: Links,
        platform: Box<dyn StyledPlatform>,
    ) -> Result<Self, String> {
        let inputs = inputs(size, platform);
        let mut engine = CoreEngine::with_admission(|| Self::admit(plan, links), session, inputs)?;
        #[cfg(all(target_os = "linux", feature = "desktop"))]
        if engine.plan().locale.is_some() {
            crate::desktop::language::tell(&mut engine);
        }
        configure(&mut engine);
        Self::opened(engine, url, (calls, http), size)
    }

    /// Open the first page of an engine the caller has configured.
    pub(super) fn opened(
        mut engine: CoreEngine<DATA, EDITS, ROUTES, SELECT>,
        url: &str,
        backends: (C, H),
        size: (u32, u32),
    ) -> Result<Self, String> {
        engine.set_drawn_bars(true);
        #[cfg(feature = "list-seek")]
        engine.deliver_list_seeks();
        #[cfg(feature = "sized-buttons")]
        engine.set_native_button_sizing(true);
        engine.open(url).map_err(|refusal| format!("{refusal:?}"))?;
        #[cfg(feature = "app-code")]
        if let Some(bytes) =
            Self::saved_place(&engine, &backends.0).and_then(crate::app_code::read_dev_nav)
        {
            let _ = engine.restore_nav_snapshot(&bytes);
        }
        Ok(Self {
            #[cfg(all(target_os = "linux", feature = "desktop"))]
            media: media_for(engine.plan()),
            #[cfg(feature = "reminder-clicks")]
            start: url.into(),
            ..Self::mounted(engine, backends, size)
        })
    }

    /// Where a development window keeps its place. The other windows open at their URL.
    #[cfg(feature = "app-code")]
    pub(super) fn saved_place<'a>(
        engine: &CoreEngine<DATA, EDITS, ROUTES, SELECT>,
        calls: &'a C,
    ) -> Option<&'a std::path::Path> {
        calls.dev_nav_dir().filter(|_| engine.session() == 1)
    }

    pub(crate) fn mounted(
        engine: CoreEngine<DATA, EDITS, ROUTES, SELECT>,
        (calls, http): (C, H),
        size: (u32, u32),
    ) -> Self {
        let mailbox = Arc::default();
        #[cfg(feature = "reminders")]
        let calls = {
            let mut calls = calls;
            calls.begin(
                #[cfg(feature = "reminder-clicks")]
                crate::providers::reminders::Opener::to(&mailbox),
            );
            calls
        };
        let clicks = engine.plan().reads_mouse_record();
        // A link asks whether Control was held.
        #[cfg(feature = "app-windows")]
        let clicks = clicks || super::siblings::opens(engine.plan());
        let clicks = clicks.then(Box::default);
        #[cfg(feature = "field-ranges")]
        let ranges =
            exact_core_plan::native_tables::popover_range(engine.plan()).then(Box::default);
        Self {
            #[cfg(feature = "status-item")]
            placed: status::uses(engine.plan()).then(Default::default),
            #[cfg(feature = "text-cuts")]
            cuts: exact_core_engine::Cuts::of(engine.plan()),
            #[cfg(feature = "box-sizes")]
            sizes: exact_core_engine::Sizes::of(engine.plan()),
            #[cfg(feature = "key-releases")]
            releases: releases::Releases::of(engine.plan()),
            #[cfg(feature = "scroll-rests")]
            rests: rests::Rests::of(engine.plan()),
            #[cfg(feature = "pull-refresh")]
            pulls: pull::Pulls::of(engine.plan()),
            #[cfg(feature = "contrast")]
            desktop: stage::WindowColours {
                design: exact_core_link::app_accent(engine.plan()),
                ..Default::default()
            },
            #[cfg(not(feature = "contrast"))]
            design: design_accent(engine.plan()).map(Box::new),
            engine,
            #[cfg(all(target_os = "linux", feature = "signed-live"))]
            delivery: None,
            windowed: false,
            #[cfg(feature = "clear-ground")]
            clear: false,
            #[cfg(feature = "toggles")]
            opened: None,
            #[cfg(feature = "place")]
            place: None,
            #[cfg(all(target_os = "linux", feature = "desktop", feature = "wall-clock"))]
            wall: None,
            #[cfg(all(target_os = "linux", feature = "activities"))]
            activities: None,
            calls,
            http,
            #[cfg(feature = "loopback")]
            loopback: None,
            #[cfg(feature = "event-streams")]
            streams: None,
            #[cfg(feature = "copy-output")]
            copy: None,
            #[cfg(feature = "web-links")]
            browse: None,
            #[cfg(feature = "web-links")]
            scheme: None,
            #[cfg(feature = "text-export")]
            export: None,
            #[cfg(feature = "desktop-audio")]
            seek: None,
            mailbox,
            #[cfg(feature = "paired-arrows")]
            defer_replies: false,
            asked: HashMap::new(),
            calls_asked: 0,
            size,
            snapshot: Snapshot::default(),
            navigation: Default::default(),
            dark: false,
            companion: TerminalCompanion::default(),
            sheet: None,
            menus: Default::default(),
            #[cfg(feature = "status-item")]
            light_press: None,
            #[cfg(feature = "popover-actions")]
            told: Default::default(),
            #[cfg(feature = "field-ranges")]
            ranges,
            #[cfg(feature = "shortcut-menu")]
            shortcut: None,
            #[cfg(all(target_os = "linux", feature = "desktop"))]
            media: None,
            #[cfg(feature = "artwork")]
            artwork: None,
            unshown: None,
            awaiting_display: false,
            #[cfg(feature = "surfaces")]
            messages: Vec::new(),
            #[cfg(feature = "surface-snapshots")]
            captures: Vec::new(),
            presented: None,
            focus: None,
            #[cfg(feature = "focus-groups")]
            last_stops: None,
            #[cfg(feature = "focus-groups")]
            typed_label: None,
            scroll: HashMap::new(),
            #[cfg(feature = "pointing")]
            across: HashMap::new(),
            #[cfg(feature = "pointing")]
            pointing: Default::default(),
            #[cfg(feature = "pointer-events")]
            mouse: Default::default(),
            #[cfg(feature = "follow-end")]
            follow: Default::default(),
            typed: HashMap::new(),
            prevented: false,
            posted: false,
            aimed: Vec::new(),
            #[cfg(feature = "providers")]
            view_commands: Vec::new(),
            native_aim: None,
            #[cfg(feature = "range-text")]
            replacement: None,
            #[cfg(any(feature = "pages", feature = "reader"))]
            asks: Vec::new(),
            #[cfg(feature = "videos")]
            seeks: Vec::new(),
            #[cfg(feature = "sound-turns")]
            sounds: Default::default(),
            #[cfg(all(feature = "desktop", feature = "web-links"))]
            links: Vec::new(),
            #[cfg(feature = "pages")]
            entry: Default::default(),
            editor: None,
            blur: None,
            closed: false,
            #[cfg(feature = "commands")]
            unselected: false,
            #[cfg(feature = "kept-window")]
            asked_window: None,
            #[cfg(feature = "reminder-clicks")]
            start: "/".into(),
            #[cfg(feature = "full-screen")]
            asked_screen: None,
            stale: true,
            deliveries: 0,
            search: |direction, from, stops| nearest(direction, from, stops.iter().copied()),
            pictures: None,
            #[cfg(feature = "web-reads")]
            stills: false,
            sampling: Default::default(),
            given: HashMap::new(),
            keyboard: None,
            typing: None,
            leave: None,
            keys: Keys::Keyboard,
            modifiers: 0,
            ring: true,
            slop: TOUCH_SLOP,
            pressed: None,
            click_canceled: false,
            clicks,
            #[cfg(feature = "slider")]
            slider: None,
            #[cfg(feature = "places")]
            places: false,
            #[cfg(feature = "dialogs")]
            dialogs: Default::default(),
            contact: None,
            #[cfg(feature = "custom-sidebar")]
            sidebar: None,
        }
    }
}
