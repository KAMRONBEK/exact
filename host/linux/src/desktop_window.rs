/// Whether a program linked for an app plays motion, whatever kind of program it is.
#[allow(dead_code)]
const LINKED_MOTION: bool = cfg!(any(feature = "uniform", feature = "package-motion"));

#[derive(Default)]
struct Options {
    #[cfg(feature = "notifications")]
    reminders: Option<reminders::Clicks>,
    /// The numbers of `setAppBadge`, for the status item.
    #[cfg(all(feature = "notifications", feature = "tray"))]
    badges: Option<futures_channel::mpsc::UnboundedReceiver<u32>>,
    #[cfg(feature = "wayland-desktop")]
    first: Option<direct::First>,
    #[cfg(feature = "wayland-desktop")]
    direct_id: Option<String>,
    #[cfg(feature = "wayland-desktop")]
    text_input: bool,
    #[cfg(feature = "transfers")]
    drag: drag::Store,
    entry: LaunchUrl,
    system_titlebar: bool,
    #[cfg(feature = "custom-sidebar")]
    custom_sidebar: bool,
    skip_theme_row: bool,
    #[cfg(feature = "commands")]
    slider: bool,
    #[cfg(feature = "signed-updates")]
    witness: Option<updates::Witness>,
    #[cfg(feature = "signed-live")]
    live: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    #[cfg(all(
        feature = "signed-network",
        feature = "signed-live",
        feature = "vulkan-canvas"
    ))]
    live_queries: Option<crate::live::Probe>,
    #[cfg(all(feature = "canvas-trial", exact_canvas_draw))]
    canvas_exit: Option<Rc<Cell<canvas::Exit>>>,
    #[cfg(all(feature = "canvas-trial", exact_canvas_draw))]
    follow_canvas_scale: bool,
    #[cfg(feature = "activities")]
    activities: Option<activity::Display>,
    #[cfg(feature = "providers")]
    views: views::Registry,
    #[cfg(feature = "providers")]
    editors: Option<editor::Inbox>,
    /// The first size of the window, if a program that embeds it chose one.
    #[cfg(feature = "providers")]
    size: Option<(i32, i32)>,
    #[cfg(feature = "commands")]
    member: Option<windows::Member>,
    #[cfg(feature = "origin")]
    collection: Option<opening::Collection>,
    #[cfg(feature = "reader")]
    pages: Rc<reader::App>,
    #[cfg(feature = "surfaces")]
    surfaces: surface::App,
    dev: bool,
    theme: Rc<appearance::Theme>,
    /// The app's hover and focus delays for `interestfor`, in milliseconds.
    hint_delays: [Option<u16>; 2],
    gesture: Option<gesture::Attach>,
    motion: Option<motion::Install>,
    /// Whether an action awaits the end of a motion.
    motion_ends: bool,
    reorder: bool,
    /// Whether a close request asks the app first. A close that the app or the host decided
    /// clears it.
    before_unload: Rc<Cell<bool>>,
    drain_on_close: bool,
    #[cfg(feature = "event-streams")]
    streams: String,
    settings: Option<settings::Store>,
    #[cfg(feature = "showcase")]
    sample_failure: Option<futures_channel::oneshot::Receiver<()>>,
    #[cfg(feature = "sends")]
    notices: Option<futures_channel::mpsc::UnboundedReceiver<crate::sends::Notice>>,
    #[cfg(feature = "world-trial")]
    game: Option<(world::Transport, Sender<world::Prompt>)>,
    #[cfg(feature = "commands")]
    commands: Option<commands::Policy>,
    #[cfg(feature = "tray")]
    tray: Option<tray::Spec>,
}

impl Options {
    /// What every window that gives an `aside` a pane takes from the plan. The window of a
    /// collection, an account, a drawing, a game or signed updates draws the `aside` in the page.
    fn of(_plan: &exact_plan::Plan) -> Self {
        Self {
            #[cfg(feature = "custom-sidebar")]
            custom_sidebar: exact_core_link::plan_uses_custom_sidebar(_plan),
            ..Default::default()
        }
    }

    fn failure_title(&self) -> &'static str {
        #[cfg(feature = "world-trial")]
        if self.game.is_some() {
            return "Game unavailable";
        }
        let collection = self.drain_on_close;
        #[cfg(feature = "sends")]
        let collection = collection && self.notices.is_none();
        if collection {
            "Collection unavailable"
        } else {
            "Unable to display this application"
        }
    }

    #[allow(dead_code)]
    fn linked_motion(mut self, plan: &exact_plan::Plan) -> Self {
        self.motion::<LINKED_MOTION>(plan);
        self
    }

    fn motion<const MOTION: bool>(&mut self, plan: &exact_plan::Plan) {
        if MOTION {
            self.gesture = Some(gesture::attach);
            self.play(plan);
            self.reorder = plan.bindings.iter().any(|b| {
                b.kind == exact_plan::BindingKind::Prop
                    && b.id == exact_core_plan::vocab::PropId::ReorderFor as u16
            });
        }
    }

    fn play(&mut self, plan: &exact_plan::Plan) {
        self.motion = Some(motion::install);
        self.motion_ends = exact_core_plan::uses_motion_results(plan);
    }

    fn single(app: &api::App, plan: &exact_plan::Plan, entry: LaunchUrl, dev: bool) -> Self {
        use exact_schema::NodeType::{self, Image, ScrollView, Svg, SvgGroup, View};
        let visual = |n: exact_plan::NodesRow| match NodeType::from_wire(n.node_type) {
            Some(View | ScrollView | Svg | SvgGroup) => true,
            Some(Image) => n.bindings.iter().all(|id| {
                let b = plan.binding(id);
                b.kind != exact_plan::BindingKind::Prop
                    || b.id != exact_schema::PropId::ImageSource as u16
                    || exact_core_plan::direct(plan.code(b.expr), exact_plan::Opcode::Str)
                        .is_some_and(|id| !plan.str(exact_plan::StrId(id)).starts_with("symbol:"))
            }),
            ty => ty.is_some_and(NodeType::is_svg_shape),
        };
        #[cfg(feature = "commands")]
        let provider = app.provider(plan);
        Self {
            entry,
            dev,
            hint_delays: app.hint_delays,
            #[cfg(feature = "transfers")]
            drag: drag::Store::new(app),
            settings: settings::open(plan, || data_dir(app)),
            #[cfg(feature = "event-streams")]
            streams: app.streams.clone(),
            #[cfg(feature = "reader")]
            pages: reader::App::shared(app),
            #[cfg(feature = "surfaces")]
            surfaces: surface::App::new(app),
            system_titlebar: entry::system_titlebar(plan),
            skip_theme_row: plan.nodes.iter().all(visual),
            #[cfg(feature = "commands")]
            slider: exact_core_plan::needs_slider(plan),
            drain_on_close: cfg!(feature = "local") && app.binding.is_some(),
            before_unload: Rc::new(Cell::new(api::before_unload(plan))),
            #[cfg(feature = "commands")]
            commands: (provider.base() == api::Provider::Commands || provider.data_commands())
                .then(|| commands::Policy::read(plan)),
            ..Self::of(plan)
        }
    }
}

fn window(
    name: String,
    #[cfg_attr(not(feature = "tray"), allow(unused_mut))] mut options: Options,
    launch: impl FnOnce(text::Font, worker::Channels) -> Result<(), String> + Send + 'static,
) -> Result<(), String> {
    #[cfg(feature = "wayland-desktop")]
    if options.direct_id.is_some() && options.gesture.is_none() && direct::requested(options.dev) {
        if let Some(display) = wayland_client::Connection::connect_to_env()
            .ok()
            .and_then(direct::prepare)
        {
            return direct::run(display, &name, options, launch);
        }
    }
    gtk4::init().map_err(|e| e.to_string())?;
    #[cfg(feature = "tray")]
    if let Some(spec) = &mut options.tray {
        spec.launches = options.entry.launches();
        spec.hidden = options.entry.at_login();
    }
    glib::MainContext::default().block_on(session(name, options, launch))
}

impl Options {
    /// The font of the app's window, once there is one.
    fn font(&self) -> impl FnOnce(&Window) -> text::Font + use<> {
        let plain = self.skip_theme_row;
        #[cfg(feature = "commands")]
        let slider = self.slider;
        move |window| {
            let context = window.pango_context();
            let [row, edges] = text::theme_row(plain);
            text::Font {
                row,
                edges,
                #[cfg(feature = "commands")]
                slider: slider.then(forms::slider_height).unwrap_or_default(),
                #[cfg(not(feature = "commands"))]
                slider: 0.,
                round: context.is_round_glyph_positions(),
                theme: Some(context.font_description().unwrap_or_default()),
            }
        }
    }
}

/// Runs compiled-code `exact_app::platform::main_thread` closures on the GTK main loop,
/// lending a live `*mut GtkWindow` pointer for the duration of the closure only.
#[cfg(feature = "app-code")]
fn gtk_platform_main(window: &Window) -> crate::app_code::DesktopPlatformMainHook {
    use gtk4::glib::translate::ToGlibPtr;
    let weak = glib::SendWeakRef::from(window.downgrade());
    std::sync::Arc::new(move |closure, done| {
        let pending = crate::app_code::PendingMainClosure::new(closure, done);
        let weak = weak.clone();
        glib::MainContext::default().invoke(move || {
            let Some(win) = weak.upgrade() else {
                pending.cancel("GTK window closed");
                return;
            };
            let mut handles = exact_library_session::abi::PlatformHandles::empty(
                exact_library_session::abi::platform_kind::LINUX,
            );
            let ptr: *mut gtk4::ffi::GtkWindow = win.to_glib_none().0;
            handles.linux_gtk_window = ptr.cast();
            pending.run(&handles);
            drop(win);
        });
    })
}

impl WindowState {
    fn set_background(&self, pixels: Vec<u8>, size: (u32, u32)) -> Result<(), String> {
        #[cfg(feature = "world-trial")]
        if let Some(output) = &self.game_output {
            return output.paint(&self.ground, pixels, size);
        }
        let node = Ground::background(pixels, size);
        self.ground.imp().node.replace(Some(node));
        Ok(())
    }
}
