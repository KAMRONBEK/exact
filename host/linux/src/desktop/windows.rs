//! Route committed window intents on the GTK thread, independently of paint receipts.
use super::*;
use exact_engine_api::WindowIntent;
use exact_plan::Plan;
use futures_util::stream::FuturesUnordered;
use std::collections::BTreeMap;
use std::io::Read;
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc, Mutex, MutexGuard,
};

enum Event {
    Update(u64, u64, String, Vec<WindowIntent>),
    Reset(u64, u64),
    Retire(u64),
    /// Ask the app of each window whether it can close.
    #[cfg(feature = "tray")]
    Quit,
    Stop,
}

// The engine owns the epoch. Order guarded worker commits and their effect
// handoffs against reset. GTK only samples the epoch and never takes this lock.
pub(super) struct Group {
    app: Arc<crate::host::ExactApp>,
    lane: Option<Mutex<()>>,
}

impl Group {
    /// Windows act together on a sign-out and on a saved setting. The engine
    /// orders the saves, so only a sign-out needs the lane.
    fn of(plan: &Plan) -> Option<Arc<Self>> {
        (!plan.route_guards.is_empty() || plan.root_settings_required()).then(|| Self::new(plan))
    }

    fn new(plan: &Plan) -> Arc<Self> {
        Arc::new(Self {
            app: crate::host::ExactApp::new(plan.clone()),
            lane: (!plan.route_guards.is_empty()).then(Mutex::default),
        })
    }

    /// The windows over a collection, which are registered in `app`.
    #[cfg(feature = "collection-windows")]
    pub fn over(app: Arc<crate::host::ExactApp>) -> Arc<Self> {
        Arc::new(Self { app, lane: None })
    }

    fn ticket(self: &Arc<Self>, id: u64, epoch: u64, updates: UnboundedSender<Event>) -> Ticket {
        Ticket(Some(Arc::new(WindowEpoch {
            id,
            epoch: AtomicU64::new(epoch),
            mounted: AtomicU64::new(epoch),
            group: self.clone(),
            updates,
        })))
    }
}

struct WindowEpoch {
    id: u64,
    epoch: AtomicU64,
    mounted: AtomicU64,
    group: Arc<Group>,
    updates: UnboundedSender<Event>,
}

#[derive(Clone, Default)]
pub(super) struct Ticket(Option<Arc<WindowEpoch>>);

pub(super) struct Turn<'a>(Option<(&'a WindowEpoch, MutexGuard<'a, ()>)>);

impl Ticket {
    pub fn for_port(port: Option<&Port>) -> Self {
        port.map(|p| p.ticket.clone()).unwrap_or_default()
    }

    pub fn epoch(&self) -> u64 {
        self.0
            .as_ref()
            .map_or(0, |w| w.epoch.load(Ordering::Acquire))
    }

    pub fn accepts(&self, epoch: u64) -> bool {
        epoch == self.epoch()
            && self
                .0
                .as_ref()
                .is_none_or(|w| w.group.app.auth_epoch() == epoch)
    }

    pub fn retired(&self) -> bool {
        !self.accepts(self.epoch())
    }

    pub fn mounted(&self, epoch: u64) -> bool {
        self.0
            .as_ref()
            .is_some_and(|w| w.mounted.swap(epoch, Ordering::AcqRel) != epoch)
    }

    pub fn enter(&self) -> Result<Option<Turn<'_>>, String> {
        let Some(w) = &self.0 else {
            return Ok(Some(Turn(None)));
        };
        let Some(lane) = &w.group.lane else {
            return Ok(Some(Turn(None)));
        };
        let lane = lane.lock().map_err(|_| "Restart the guarded application")?;
        Ok((!self.retired()).then(|| Turn(Some((w, lane)))))
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        if let Some((w, _)) = &self.0 {
            let epoch = w.group.app.auth_epoch();
            // Only the worker holding this turn could have committed a reset.
            if w.epoch.load(Ordering::Acquire) != epoch {
                w.epoch.store(epoch, Ordering::Release);
                let _ = w.updates.unbounded_send(Event::Reset(w.id, epoch));
            }
        }
    }
}

/// An address, and the sign-out that the request for it came after.
type Address = (u64, String);

pub(super) struct Port {
    pub files: Arc<forms::files::Budget>,
    ticket: Ticket,
    reported: u64,
    id: u64,
    url: String,
    /// The app has a `beforeunload` handler.
    asks: bool,
    /// The app closes this window, which then takes no address.
    leaves: bool,
    asked: Arc<Mutex<Option<Address>>>,
    pub workspace: Option<api::workspace::Workspace>,
    #[cfg(feature = "facts")]
    installed: Option<exact_core_plan::host_facts::DeliveryFacts>,
    updates: UnboundedSender<Event>,
}

pub(super) fn start<'a>(
    port: Option<&'a Port>,
    focused: Option<bool>,
    entry: &'a str,
    input: &Sender<Action>,
) -> (
    u64,
    &'a str,
    impl FnOnce(&mut exact_core_engine::CoreEngine),
) {
    let (id, url) = port.map_or((1, entry), |p| (p.id, p.url.as_str()));
    #[cfg(feature = "facts")]
    let installed = port.and_then(|p| p.installed.clone());
    let wake = port
        .and_then(|p| p.ticket.0.as_ref())
        .map(|w| (w.group.app.clone(), input.clone()));
    (id, url, move |engine| {
        if let Some((app, input)) = wake {
            engine.attach_app(app, false, move || {
                let _ = input.send(Action::Wake);
            });
        }
        engine.set_rooted(id != 1);
        if let Some(focused) = focused {
            engine.set_window_focus(focused);
        }
        #[cfg(feature = "facts")]
        if let Some(facts) = installed {
            engine.set_delivery(facts);
        }
    })
}

impl Port {
    /// Window `id` of `app` at `url`, which `updates` hears of.
    fn new(
        app: &api::App,
        (id, url): (u64, String),
        ticket: Ticket,
        updates: UnboundedSender<Event>,
    ) -> Self {
        Self {
            files: Arc::default(),
            reported: ticket.epoch(),
            ticket,
            id,
            url,
            asks: false,
            leaves: false,
            asked: Arc::default(),
            workspace: app.workspace.clone(),
            #[cfg(feature = "facts")]
            installed: api::delivery::installed(app).map(|v| v.facts()),
            updates,
        }
    }

    /// Whether this is the window that the launch opened.
    #[cfg(feature = "tray")]
    pub fn first(&self) -> bool {
        self.id == 1
    }

    /// Closes every window that its app does not keep.
    #[cfg(feature = "tray")]
    pub fn quit(&self) -> impl Fn() {
        let (updates, asks) = (self.updates.clone(), self.asks);
        move || {
            let _ = updates.unbounded_send(if asks { Event::Quit } else { Event::Stop });
        }
    }

    /// The page closes its window, which leaves each later request to a new one.
    pub fn leave(&mut self) {
        self.leaves = true;
    }

    /// Whether the page goes to the address that another window asked of it.
    pub fn take(&self, epoch: u64, url: &str) -> bool {
        if !self.leaves {
            let mut asked = self.asked.lock().unwrap();
            // A later request can have replaced it.
            asked.take_if(|(at, to)| *at == epoch && to == url);
        }
        !self.leaves
    }

    pub fn report(&mut self, url: String, mut intents: Vec<WindowIntent>) {
        let epoch = self.ticket.epoch();
        let reset = self.reported != epoch;
        if reset {
            self.reported = epoch;
            intents.clear();
        }
        let closes = |intent: &WindowIntent| matches!(intent, WindowIntent::Close { .. });
        self.leaves |= intents.iter().any(closes);
        if reset || self.url != url || !intents.is_empty() {
            self.url.clone_from(&url);
            let _ = self
                .updates
                .unbounded_send(Event::Update(self.id, epoch, url, intents));
        }
    }
}

pub(super) struct Member {
    pub window: Window,
    pub input: Sender<Action>,
    pub events: mpsc::Receiver<Action>,
    pub port: Port,
    pub kept: Rc<Cell<bool>>,
    /// Set once the window closes, so that no request reuses it.
    pub closing: Arc<AtomicBool>,
}

struct Entry {
    /// A status item can bring the window back, so a close request hides it.
    kept: Rc<Cell<bool>>,
    ticket: Ticket,
    closing: Arc<AtomicBool>,
    /// Shared with the window's `Options::before_unload`.
    asks: Rc<Cell<bool>>,
    window: Window,
    input: Sender<Action>,
    url: String,
    /// An address that another window asked of this one and that its page has not taken. It can be
    /// the one that it shows, because a window that closes first leaves it to a new one.
    asked: Arc<Mutex<Option<Address>>>,
}

impl Entry {
    fn new(name: &str, port: Port) -> (Self, Member) {
        let window = new_window(name);
        let (input, events) = mpsc::channel();
        let closing = Arc::new(AtomicBool::new(false));
        let kept = Rc::new(Cell::new(false));
        let entry = Self {
            kept: kept.clone(),
            ticket: port.ticket.clone(),
            closing: closing.clone(),
            asks: Rc::new(Cell::new(port.asks)),
            window: window.clone(),
            input: input.clone(),
            url: port.url.clone(),
            asked: port.asked.clone(),
        };
        (
            entry,
            Member {
                window,
                input,
                events,
                port,
                kept,
                closing,
            },
        )
    }

    fn close(&self) {
        self.kept.set(false);
        self.asks.set(false);
        self.window.close();
    }

    /// Request a close as the title bar does, but never hide the window instead.
    #[cfg(feature = "tray")]
    fn quit(&self) {
        let kept = self.kept.replace(false);
        self.window.close();
        self.kept.set(kept);
    }
}

/// Carry out what the window `source` asked. A window that `leaves` also asked to close, so it does
/// not answer its own request. Its frame closes it, because the person can still keep it.
fn request(
    intent: WindowIntent,
    source: u64,
    live: &BTreeMap<u64, Entry>,
    launch: &mut Vec<Address>,
    owns: impl Fn(&str, &str) -> bool,
    leaves: bool,
) {
    if matches!(intent, WindowIntent::Close { force: false, .. }) {
        return;
    }
    let WindowIntent::Open {
        url,
        target_id,
        reuse,
        issued_epoch,
        ..
    } = intent
    else {
        live[&source].close();
        return;
    };
    if let (true, Some(target)) = (reuse, target_id) {
        if let Some((_, entry)) = live.iter().find(|(id, e)| {
            !(leaves && **id == source)
                && !e.closing.load(Ordering::Acquire)
                && e.ticket.accepts(issued_epoch)
                && owns(&e.url, &target)
        }) {
            *entry.asked.lock().unwrap() = Some((issued_epoch, url.clone()));
            let _ = entry.input.send(Action::Open(issued_epoch, url));
            entry.window.present();
            return;
        }
        // Two requests in a single turn may share a destination before GTK maps it.
        if let Some((_, next)) = launch
            .iter_mut()
            .find(|(epoch, u)| *epoch == issued_epoch && owns(u, &target))
        {
            *next = url;
            return;
        }
    }
    launch.push((issued_epoch, url));
}

/// Forget a window that has closed. Returns the address that its page did not take.
fn retire(id: u64, live: &mut BTreeMap<u64, Entry>) -> Option<Address> {
    live.remove(&id)?.asked.lock().unwrap().take()
}

pub(super) fn run<const MOTION: bool, C: crate::Calls + 'static>(
    app: api::App,
    plan: Plan,
    entry: LaunchUrl,
    dev: bool,
    open: impl Fn(&Plan) -> Result<C, String> + Send + Sync + 'static,
) -> Result<(), String> {
    run_as::<MOTION, C>(app, plan, entry, dev, Default::default(), open)
}

/// The signed release that the windows show, if any.
#[cfg(feature = "signed-updates")]
pub(super) type Release = Option<updates::Release>;
#[cfg(not(feature = "signed-updates"))]
pub(super) type Release = ();

/// As [`run`], for the windows of `release`.
pub(super) fn run_as<const MOTION: bool, C: crate::Calls + 'static>(
    app: api::App,
    plan: Plan,
    entry: LaunchUrl,
    dev: bool,
    release: Release,
    open: impl Fn(&Plan) -> Result<C, String> + Send + Sync + 'static,
) -> Result<(), String> {
    let open = Arc::new(open);
    #[cfg(feature = "signed-updates")]
    let (witness, catalogue) = match release {
        Some(release) => (Cell::new(release.witness), release.catalogue),
        None => (Cell::new(None), vector::decode(&app)?),
    };
    #[cfg(not(feature = "signed-updates"))]
    let ((), catalogue) = (release, vector::decode(&app)?);
    sessions::<MOTION, _, _, _>(
        &app,
        catalogue,
        plan,
        entry,
        dev,
        move |options, _, _, _| {
            options.drain_on_close = C::durable();
            #[cfg(feature = "signed-updates")]
            {
                options.witness = witness.take();
            }
            let open = open.clone();
            move |plan: &Plan, _: &mut api::Images| open(plan).map(|calls| (calls, ()))
        },
    )
}

/// `prepare` sets up a window before it is built. What it returns runs on the thread of the
/// window's engine, and can add to the pictures of that window. `catalogue` holds the vector
/// drawings of `app`.
pub(super) fn sessions<const MOTION: bool, C: crate::Calls + 'static, H: Http + 'static, F>(
    app: &api::App,
    catalogue: vector::Catalogue,
    plan: Plan,
    entry: LaunchUrl,
    dev: bool,
    prepare: impl Fn(&mut Options, u64, Sender<Action>, Arc<AtomicBool>) -> F,
) -> Result<(), String>
where
    F: FnOnce(&Plan, &mut api::Images) -> Result<(C, H), String> + Send + 'static,
{
    let settings = settings::open(&plan, || data_dir(app));
    let group = api::opens_windows(&plan).then(|| Group::of(&plan));
    grouped::<MOTION, _>(
        app,
        &plan,
        entry,
        dev,
        group.flatten(),
        |options, id, input, closing| {
            options.settings = settings.clone();
            let open = prepare(options, id, input, closing);
            let mut images = app.images.clone();
            worker::work::<MOTION, _, _>(
                plan.clone(),
                options.reorder,
                catalogue.clone(),
                move |plan| {
                    let (calls, http) = open(plan, &mut images)?;
                    Ok((images, calls, http))
                },
            )
        },
    )
}

/// Open the windows of `app`. `begin` completes the setup of one and returns what the thread of
/// its engine runs.
pub(super) fn grouped<const MOTION: bool, W>(
    app: &api::App,
    plan: &Plan,
    entry: LaunchUrl,
    dev: bool,
    group: Option<Arc<Group>>,
    begin: impl Fn(&mut Options, u64, Sender<Action>, Arc<AtomicBool>) -> W,
) -> Result<(), String>
where
    W: FnOnce(text::Font, worker::Channels) -> Result<(), String> + Send + 'static,
{
    glib::set_prgname(Some(&app.id));
    glib::set_application_name(&app.name);
    gtk4::init().map_err(|e| e.to_string())?;
    #[cfg(feature = "tray")]
    let mut tray = tray::Spec::read(&app.id, plan);
    #[cfg(feature = "tray")]
    if let Some(spec) = &mut tray {
        spec.launches = entry.launches();
        spec.hidden = entry.at_login();
    }
    let routes = if api::opens_windows(plan) {
        Some((exact_core_plan::ROUTES.launch)(plan, entry.url())?.0)
    } else {
        None
    };
    let files = Arc::new(forms::files::Budget::default());
    #[cfg(feature = "reader")]
    let pages = reader::App::shared(app);
    let current = |epoch| group.as_ref().is_none_or(|g| g.app.auth_epoch() == epoch);
    let owns = |url: &str, target: &str| {
        (routes.as_ref()).is_some_and(|routes| crate::host::siblings::owns(routes, url, target))
    };
    let theme = Rc::<appearance::Theme>::default();
    #[cfg(feature = "surfaces")]
    let closing = surface::Closing::default();
    let (updates, mut events) = unbounded();
    if dev {
        let tx = updates.clone();
        thread::spawn(move || {
            let _ = std::io::stdin().read(&mut [0]);
            let _ = tx.unbounded_send(Event::Stop);
        });
    }
    glib::MainContext::default().block_on(async {
        let mut tasks = FuturesUnordered::new();
        let mut live = BTreeMap::new();
        let mut next = 0;
        let mut launch = vec![(0, entry.url().to_owned())];
        let mut stopping = false;
        let mut status = Ok(());
        loop {
            for (epoch, url) in launch.drain(..) {
                if !current(epoch) {
                    continue;
                }
                next += 1;
                let id = next;
                let ticket = group.as_ref();
                let ticket = ticket.map(|g| g.ticket(id, epoch, updates.clone()));
                let ticket = ticket.unwrap_or_default();
                let (entry, member) = Entry::new(
                    &app.name,
                    Port {
                        files: files.clone(),
                        asks: api::before_unload(plan),
                        ..Port::new(app, (id, url), ticket, updates.clone())
                    },
                );
                let mut options = Options {
                    #[cfg(feature = "transfers")]
                    drag: drag::Store::new(app),
                    #[cfg(feature = "event-streams")]
                    streams: app.streams.clone(),
                    #[cfg(feature = "reader")]
                    pages: pages.clone(),
                    #[cfg(feature = "surfaces")]
                    surfaces: surface::App::beside(app, closing.clone()),
                    member: Some(member),
                    commands: Some(commands::Policy::read(plan)),
                    slider: exact_core_plan::needs_slider(plan),
                    dev: dev && id == 1,
                    theme: theme.clone(),
                    before_unload: entry.asks.clone(),
                    hint_delays: app.hint_delays,
                    ..Options::of(plan)
                };
                #[cfg(feature = "tray")]
                if id == 1 {
                    options.tray = tray.take();
                }
                options.motion::<MOTION>(plan);
                let start = begin(&mut options, id, entry.input.clone(), entry.closing.clone());
                live.insert(id, entry);
                let work = session(app.name.clone(), options, start);
                tasks.push(async move { (id, work.await) });
            }
            if live.is_empty() {
                return status;
            }
            let event = if tasks.is_empty() {
                events.next().await
            } else {
                match select(tasks.next(), events.next()).await {
                    Either::Left((Some((id, result)), _)) => {
                        if let Err(error) = result {
                            eprintln!("{error}");
                            status = Err(error);
                        }
                        // The joined worker may have committed an intent during close.
                        // Retire in stream order so that intent still has an owner.
                        live[&id].closing.store(true, Ordering::Release);
                        let _ = updates.unbounded_send(Event::Retire(id));
                        continue;
                    }
                    Either::Right((event, _)) => event,
                    _ => unreachable!(),
                }
            };
            match event {
                Some(Event::Retire(id)) => {
                    let asked = retire(id, &mut live);
                    launch.extend(asked.filter(|_| !stopping));
                }
                Some(Event::Reset(issuer, epoch)) if current(epoch) => {
                    for (&id, entry) in &live {
                        if id == issuer {
                            if entry
                                .ticket
                                .0
                                .as_ref()
                                .is_some_and(|w| w.mounted.load(Ordering::Acquire) != epoch)
                            {
                                entry.window.set_visible(false);
                            }
                        } else if entry.ticket.retired() {
                            entry.window.set_visible(false);
                            entry.close();
                        }
                    }
                }
                Some(Event::Update(id, epoch, url, intents)) if !stopping && current(epoch) => {
                    let Some(source) = live.get_mut(&id) else {
                        continue;
                    };
                    if !source.ticket.accepts(epoch) {
                        continue;
                    }
                    source.url = url;
                    let leaves = (intents.iter()).any(|i| matches!(i, WindowIntent::Close { .. }));
                    for intent in intents {
                        let (WindowIntent::Open { issued_epoch, .. }
                        | WindowIntent::Close { issued_epoch, .. }) = &intent;
                        if *issued_epoch == epoch && current(epoch) {
                            request(intent, id, &live, &mut launch, owns, leaves);
                        }
                    }
                }
                #[cfg(feature = "tray")]
                Some(Event::Quit) => {
                    for entry in live.values() {
                        entry.asked.lock().unwrap().take();
                        entry.quit();
                    }
                }
                Some(Event::Stop) => {
                    stopping = true;
                    for entry in live.values() {
                        entry.close();
                    }
                }
                _ => {}
            }
        }
    })
}

#[cfg(test)]
#[path = "windows_tests.rs"]
mod tests;
