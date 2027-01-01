//! An app that opens several windows over its collection (LLP 1172.009.001 §2.8). One thread has
//! the store. The worker of each window has its own engine and sends its edits to that thread.
use super::startup::{Attempt, Notify, Startup};
use super::*;
use crate::desktop::windows::{self, grouped, Group};
use exact_core_engine::ExactApp;
use exact_origin_home::{
    threads::{self, Remote, Said, Seat},
    Home,
};
use exact_origin_start::{AsyncClose, Door, Ended, Launched, StartRefused, Writer};
use exact_partition_writer::{NotPosted, Posted, Refused};
use exact_plan::collection::CollectionPlan;
use std::path::PathBuf;
use std::sync::{mpsc::TryRecvError, Arc, Mutex};
use std::thread::JoinHandle;

/// The store's thread stopped before its windows did.
const UNCLOSED: &str = "The collection stopped. Reopen the app to recover it.";

type Message = Said<CollectionCapability>;

/// Open the windows of `app`, whose inner plan is `plan`. `connect` completes the setup of each and
/// connects it to what answers the app's sources.
pub(in crate::desktop) fn run<const MOTION: bool>(
    directory: PathBuf,
    app: api::App,
    plan: &exact_plan::Plan,
    catalogue: vector::Catalogue,
    entry: LaunchUrl,
    dev: bool,
    #[cfg(any(feature = "script", feature = "providers", feature = "app-code"))]
    connect: impl Fn(&mut Options, &mut api::Images) -> Option<script::Connect>,
) -> Result<(), String> {
    let path = directory.join("Origin");
    let windows = ExactApp::new(plan.clone());
    let group = Group::over(windows.clone());
    let shared = Arc::new(Shared {
        app: Arc::new(app.clone()),
        windows,
        path,
        store: Mutex::default(),
    });
    let ran = grouped::<MOTION, _>(&app, plan, entry, dev, Some(group), |options, _, _, _| {
        options.collection = Some(opening::Collection::Device);
        options.drain_on_close = true;
        #[cfg(feature = "custom-sidebar")]
        {
            options.custom_sidebar = false;
        }
        let (shared, catalogue) = (shared.clone(), catalogue.clone());
        let mut images = app.images.clone();
        #[cfg(any(feature = "script", feature = "providers", feature = "app-code"))]
        let calls = connect(options, &mut images);
        move |font, channels| {
            shared.window::<MOTION>(
                catalogue,
                images,
                font,
                channels,
                dev,
                #[cfg(any(feature = "script", feature = "providers", feature = "app-code"))]
                calls,
            )
        }
    });
    ran.and(shared.end())
}

/// What the windows of one launch share.
struct Shared {
    app: Arc<api::App>,
    windows: Arc<ExactApp>,
    path: PathBuf,
    store: Mutex<Option<Store>>,
}

/// The thread that has the store.
struct Store {
    said: Sender<Message>,
    /// None until the store is open.
    launched: Option<Launched>,
    thread: JoinHandle<Option<Ended>>,
}

impl Shared {
    /// Show one window until it closes, on the thread of its engine.
    fn window<const MOTION: bool>(
        &self,
        catalogue: vector::Catalogue,
        images: api::Images,
        font: text::Font,
        mut channels: worker::Channels,
        dev: bool,
        #[cfg(any(feature = "script", feature = "providers", feature = "app-code"))] calls: Option<
            script::Connect,
        >,
    ) -> Result<(), String> {
        let (seen, mut asked) = (&mut channels.seen, None);
        let size = first_size(&channels.events, |action| match action {
            Action::Open(_, url) => asked = Some(url.clone()),
            action => seen.hear(action),
        })?;
        let Some(size) = size else {
            return Ok(());
        };
        let plan = || startup::packaged(&self.app);
        let envelope = plan()?;
        channels.follow_turns(envelope.plan());
        let mut startup = Startup::new(&channels, size);
        startup.asked = asked;
        let Some(launched) = self.open(&mut startup, envelope, dev)? else {
            return Ok(());
        };
        let envelope = plan()?;
        let links = startup::links(&self.app)(envelope.plan());
        let selection = CollectionLinks::for_admitted_plan(&envelope).select(envelope)?;
        let (id, url, attach) = windows::start(channels.port.as_ref(), None, "/", &channels.input);
        let mut engine = open_collecting(
            selection,
            id,
            &font,
            startup.size,
            links,
            launched,
            #[cfg(test)]
            |_| {},
        )?;
        attach(engine.engine_mut());
        let session = self.seat(id, engine)?;
        let entry = LaunchUrl::at(startup.asked.as_deref().unwrap_or(url));
        let (size, seen) = (startup.size, startup.seen);
        (channels.entry, channels.seen) = (entry, seen);
        #[cfg(any(feature = "script", feature = "providers", feature = "app-code"))]
        let calls = calls
            .map(|open| open(session.engine.0.engine().plan(), channels.input.clone()))
            .transpose()?;
        super::serve::<MOTION, _>(
            session,
            size,
            catalogue,
            images,
            font.row,
            channels,
            #[cfg(any(feature = "script", feature = "providers", feature = "app-code"))]
            calls,
        )
    }

    /// The store that the first window opened, or none if the user closed that window instead.
    fn open(
        &self,
        startup: &mut Startup,
        envelope: CollectionPlan,
        dev: bool,
    ) -> Result<Option<Launched>, String> {
        let store = self.store.lock().unwrap();
        let launched = store.as_ref().and_then(|store| store.launched.clone());
        drop(store);
        if launched.is_some() {
            return Ok(launched);
        }
        let opened = startup.retried(&self.app, envelope, dev, |startup, envelope| {
            let starts = self.start(envelope, startup.channels.input.clone());
            loop {
                if matches!(startup.receive(None)?, Some(Action::End)) {
                    return Ok(Attempt::Closed);
                }
                match starts.try_recv() {
                    Ok(Ok(launched)) => return Ok(Attempt::Ready(launched)),
                    Ok(Err(why)) => return Ok(Attempt::Refused(why)),
                    Err(TryRecvError::Empty) => {}
                    Err(TryRecvError::Disconnected) => return Err(UNCLOSED.into()),
                }
            }
        })?;
        if let (Some(launched), Some(store)) = (&opened, &mut *self.store.lock().unwrap()) {
            store.launched = Some(launched.clone());
        }
        Ok(opened)
    }

    /// Start the store's thread, which tells `input` of each answer.
    fn start(
        &self,
        plan: CollectionPlan,
        input: Sender<Action>,
    ) -> Receiver<Result<Launched, StartRefused>> {
        let (said, heard) = mpsc::channel();
        let (tell, starts) = mpsc::channel();
        let home = Opener {
            app_id: self.app.id.clone(),
            windows: self.windows.clone(),
            path: self.path.clone(),
            input,
            tell,
        };
        let wake = said.clone();
        let thread = thread::spawn(move || home.serve(plan, wake, &heard));
        *self.store.lock().unwrap() = Some(Store {
            said,
            launched: None,
            thread,
        });
        starts
    }

    /// Give `engine`, which is window `id`, its place at the store.
    fn seat(&self, id: u64, engine: Collecting) -> Result<Started<Local, Way>, String> {
        let store = self.store.lock().unwrap();
        let said = &store.as_ref().ok_or(UNCLOSED)?.said;
        let (seat, tally, answers) = threads::join(id, self.windows.clone(), said);
        let engine = Local(engine, Some(tally));
        Ok(Started::over(engine, Way::Seat(seat), answers))
    }

    /// Close the store after the last window.
    fn end(&self) -> Result<(), String> {
        let Some(store) = self.store.lock().unwrap().take() else {
            return Ok(());
        };
        let _ = store.said.send(Said::End);
        match store.thread.join() {
            Ok(None) => Ok(()),
            Ok(Some(e)) => closed(e.unsaved, e.unconfirmed, e.store_close.is_some()),
            Err(_) => Err(UNCLOSED.into()),
        }
    }
}

/// What the store's thread opens it with.
struct Opener {
    app_id: String,
    windows: Arc<ExactApp>,
    path: PathBuf,
    /// The window that waits for the store.
    input: Sender<Action>,
    tell: Sender<Result<Launched, StartRefused>>,
}

impl Opener {
    fn report(&self, result: Result<Launched, StartRefused>) {
        let _ = self.tell.send(result);
        let _ = self.input.send(Action::Wake);
    }

    /// Open the store and serve every window until the last one left.
    fn serve(
        self,
        plan: CollectionPlan,
        said: Sender<Message>,
        heard: &Receiver<Message>,
    ) -> Option<Ended> {
        let (name, windows) = (plan.declaration().name.clone(), self.windows.clone());
        // Its drop tells the window that the directory is free for another start.
        let notify = Notify(self.input.clone());
        let wake = move || {
            let _ = (&notify, said.send(Said::Wake));
        };
        let path = self.path.clone();
        let start = startup::begin(&self.app_id, plan, path, wake, move |launched, selected| {
            let mut home = Home::new(windows, selected.plan(), launched.epoch)?;
            home.attach(0, Remote::opener(launched.app_id, name));
            Ok(home)
        });
        let mut start = match start {
            Ok(start) => start,
            Err(why) => {
                self.report(Err(why));
                return None;
            }
        };
        let mut started = loop {
            let left = start.deadline().saturating_duration_since(Instant::now());
            // No window has an engine yet, so only the writer and the end are heard.
            if let Ok(Said::End) = heard.recv_timeout(left) {
                return None;
            }
            start = match start.pump() {
                Progress::Waiting(next) => next,
                Progress::Ready(started) => break started,
                Progress::Refused(why) => {
                    self.report(Err(why));
                    return None;
                }
            };
        };
        started.engine.close(0);
        self.report(Ok(Launched {
            app_id: self.app_id.clone(),
            epoch: started.engine.epoch(),
        }));
        Some(threads::serve(started, heard, LIMIT))
    }
}

/// The way to the store: this worker has the writer, or the thread of several windows has it.
pub(super) enum Way {
    Writer(Writer<CollectionCapability>),
    Seat(Seat<CollectionCapability>),
}

impl Door<CollectionCapability> for Way {
    fn post(
        &self,
        work: Posted<CollectionCapability>,
    ) -> Result<(), Box<NotPosted<CollectionCapability>>> {
        match self {
            Self::Writer(writer) => writer.post(work),
            Self::Seat(seat) => seat.post(work),
        }
    }
    fn pumped(&self) {
        match self {
            Self::Writer(writer) => writer.pumped(),
            Self::Seat(seat) => seat.pumped(),
        }
    }
    fn close(&self) -> Result<usize, Refused> {
        match self {
            Self::Writer(writer) => writer.close(),
            Self::Seat(seat) => seat.close(),
        }
    }
}

impl AsyncClose for Way {
    fn detach_on_drop(&mut self) {
        match self {
            Self::Writer(writer) => writer.detach_on_drop(),
            Self::Seat(seat) => seat.detach_on_drop(),
        }
    }
    fn worker_ended(&self) -> bool {
        match self {
            Self::Writer(writer) => writer.worker_ended(),
            Self::Seat(seat) => seat.worker_ended(),
        }
    }
    fn begin_close(&mut self, closed: impl FnOnce(Result<usize, Refused>) + Send + 'static) {
        match self {
            Self::Writer(writer) => writer.begin_close(closed),
            Self::Seat(seat) => seat.begin_close(closed),
        }
    }
}

#[cfg(test)]
#[path = "several_tests.rs"]
mod tests;
