//! Only a refused device start can be retried. Ready transfers ownership to the running session.
use super::*;
use exact_engine_origin::SelectedCollection;
use exact_origin_start::{Launched, Retry, StartRefused, Starting, Why};
use exact_partition_writer::Refused;
use exact_plan::collection::CollectionPlan;
use exact_store_api::Refusal;
use std::path::PathBuf;

pub struct Prompt {
    pub id: u64,
    pub message: String,
}

impl Prompt {
    pub async fn retry(&self, window: &Window, closing: impl std::future::Future + Unpin) -> bool {
        let dialog = gtk4::AlertDialog::builder()
            .message("Collection unavailable")
            .detail(&self.message)
            .buttons(["Close", "Retry"])
            .cancel_button(0)
            .default_button(0)
            .build();
        let cancel = gtk4::gio::Cancellable::new();
        let (reply, choice) = futures_channel::oneshot::channel();
        dialog.choose(Some(window), Some(&cancel), move |result| {
            let _ = reply.send(matches!(result, Ok(1)));
        });
        match select(closing, choice).await {
            Either::Right((retry, _)) => retry.unwrap_or(false),
            Either::Left((_, choice)) => {
                // GTK must finish dismissing the dialog before we destroy its parent.
                cancel.cancel();
                let _ = choice.await;
                false
            }
        }
    }
}

/// How one try to open the store ended.
pub enum Attempt<T> {
    Closed,
    Refused(StartRefused),
    Ready(T),
}

/// Start the writer of the collection that `app_id` keeps in `path`.
pub fn begin<E: Collection>(
    app_id: &str,
    plan: CollectionPlan,
    path: PathBuf,
    wake: impl Fn() + Send + Sync + 'static,
    open: impl FnOnce(Launched, SelectedCollection) -> Result<E, String> + 'static,
) -> Result<Starting<E>, StartRefused> {
    let partition = collection_partition(app_id, &plan.declaration().name);
    let collection = CollectionLinks::for_admitted_plan(&plan);
    let writer = if collection.has_projected_order() {
        ProjectedOrigin::LINKS
    } else {
        None
    };
    exact_origin_start::start_admitted(
        plan,
        ProductLinks { collection, writer },
        path,
        move || NativeDirectory::new(partition, Default::default()),
        exact_engine_origin::descriptor,
        LIMIT,
        wake,
        open,
    )
}

/// The collection of `app`. It replays the admitted bytes even if an update replaced the package
/// on disk.
pub fn packaged(app: &api::App) -> Result<CollectionPlan, String> {
    Ok(api::origin::collection(app)?.ok_or("Missing device collection")?)
}

/// What the window of `app` links for its plan.
pub fn links(app: &api::App) -> fn(&exact_plan::Plan) -> exact_core_plan::Links {
    #[cfg(feature = "providers")]
    if let Some(api::Payload::Providers(_)) = app.payload {
        return api::providers::links;
    }
    let _ = app;
    api::window_links
}

// The worker and its poster share this callback. Its last drop follows release of the
// directory, even if the start timed out and detached the worker.
pub struct Notify(pub Sender<Action>);

impl Notify {
    pub fn wake(&self) {
        let _ = self.0.send(Action::Wake);
    }
}

impl Drop for Notify {
    fn drop(&mut self) {
        let _ = self.0.send(Action::WriterReleased);
    }
}

pub(super) struct Startup<'a> {
    pub channels: &'a worker::Channels,
    pub size: (u32, u32),
    pub seen: appearance::Seen,
    /// Where a sibling sent the window.
    #[cfg(feature = "collection-windows")]
    pub asked: Option<String>,
    grace: Option<Duration>,
    prompt: u64,
    /// The directory of the last start is free.
    released: bool,
}

impl<'a> Startup<'a> {
    pub fn new(channels: &'a worker::Channels, size: (u32, u32)) -> Self {
        Self {
            channels,
            size,
            seen: channels.seen,
            #[cfg(feature = "collection-windows")]
            asked: None,
            grace: Some(Duration::from_millis(150)),
            prompt: 0,
            released: false,
        }
    }

    pub fn connect(
        &mut self,
        app: &api::App,
        envelope: CollectionPlan,
        path: PathBuf,
        font: text::Font,
        dev: bool,
    ) -> Result<Option<Started<Local>>, String> {
        let font = Rc::new(font);
        let links = links(app);
        self.retried(app, envelope, dev, |startup, envelope| {
            let notify = Notify(startup.channels.input.clone());
            let (font, size) = (font.clone(), startup.size);
            let wake = move || notify.wake();
            let start = begin(
                &app.id,
                envelope,
                path.clone(),
                wake,
                move |launch, selection| {
                    let links = links(selection.plan().plan());
                    let engine = open_collecting(
                        selection,
                        1,
                        &font,
                        size,
                        links,
                        launch,
                        #[cfg(test)]
                        |_| {},
                    )?;
                    Ok(Local(
                        engine,
                        #[cfg(feature = "collection-windows")]
                        None,
                    ))
                },
            );
            let mut start = match start {
                Ok(start) => start,
                Err(why) => return Ok(Attempt::Refused(why)),
            };
            loop {
                if matches!(startup.receive(Some(start.deadline()))?, Some(Action::End)) {
                    return Ok(Attempt::Closed);
                }
                start = match start.pump() {
                    Progress::Waiting(next) => next,
                    Progress::Ready(session) => return Ok(Attempt::Ready(session)),
                    Progress::Refused(why) => return Ok(Attempt::Refused(why)),
                };
            }
        })
    }

    /// Run `attempt` until the store opens, or until the user gives up or closes the window.
    pub fn retried<T>(
        &mut self,
        app: &api::App,
        mut envelope: CollectionPlan,
        dev: bool,
        attempt: impl Fn(&mut Self, CollectionPlan) -> Result<Attempt<T>, String>,
    ) -> Result<Option<T>, String> {
        loop {
            let why = match attempt(self, envelope)? {
                Attempt::Ready(opened) => return Ok(Some(opened)),
                Attempt::Refused(why) => why,
                Attempt::Closed => return Ok(None),
            };
            if !self.recover(why, dev)? {
                return Ok(None);
            }
            envelope = packaged(app)?;
        }
    }

    pub fn open(&self, engine: &mut Collecting, wall: &WallPoll) -> Result<bool, String> {
        let localized = engine.engine().plan().locale.is_some();
        let launch = language::launch(wall, localized, self.seen.system.hours);
        engine.resize(viewport(self.size));
        self.seen.facts().tell(engine);
        launching_with(launch, || engine.open(self.channels.entry.url()))
            .map_err(|e| format!("could not open the collection: {e:?}"))?;
        clock(engine, wall.origin)
    }

    pub fn receive(&mut self, deadline: Option<Instant>) -> Result<Option<Action>, String> {
        let events = &self.channels.events;
        let action = match deadline {
            Some(at) if Instant::now() >= at => return Ok(None),
            Some(at) => match events.recv_timeout(at.saturating_duration_since(Instant::now())) {
                Ok(action) => action,
                Err(RecvTimeoutError::Timeout) => return Ok(None),
                Err(RecvTimeoutError::Disconnected) => Action::End,
            },
            None => events.recv().unwrap_or(Action::End),
        };
        self.hear(&action)?;
        Ok(Some(action))
    }

    fn hear(&mut self, action: &Action) -> Result<(), String> {
        self.seen.hear(action);
        #[cfg(feature = "collection-windows")]
        if let Action::Open(_, url) = action {
            self.asked = Some(url.clone());
        }
        self.released |= matches!(action, Action::WriterReleased);
        if let Action::Size(w, h) = *action {
            self.size = worker::dimensions(w, h)?;
        }
        Ok(())
    }

    fn recover(&mut self, why: StartRefused, dev: bool) -> Result<bool, String> {
        if dev || why.retry() == Retry::Never {
            return Err(why.message());
        }
        let mut grace = match why.why {
            Why::Store(Refused::Store(Refusal::Busy)) => self.grace.take(),
            _ => None,
        };
        loop {
            let deadline = grace.take().map(|delay| Instant::now() + delay);
            if deadline.is_none() {
                self.prompt += 1;
                let prompt = Prompt {
                    id: self.prompt,
                    message: why.message(),
                };
                let frame = Frame {
                    refusal: Some(Box::new(prompt)),
                    ..Default::default()
                };
                if self.channels.frames.unbounded_send(Ok(frame)).is_err() {
                    return Ok(false);
                }
            }
            loop {
                match self.receive(deadline)? {
                    Some(Action::End) => return Ok(false),
                    Some(Action::Retry(id)) if deadline.is_none() && id == self.prompt => break,
                    None => break,
                    _ => {}
                }
            }
            if !self.released {
                // A stalled writer returns to the prompt. Never start a second one.
                let until = Instant::now() + LIMIT;
                while let Some(action) = self.receive(Some(until))? {
                    match action {
                        Action::End => return Ok(false),
                        Action::WriterReleased => break,
                        _ => {}
                    }
                }
            }
            if std::mem::take(&mut self.released) {
                break;
            }
        }
        // A close queued behind Retry wins before the next open.
        while let Ok(action) = self.channels.events.try_recv() {
            if matches!(action, Action::End) {
                return Ok(false);
            }
            self.hear(&action)?;
        }
        Ok(true)
    }
}

#[cfg(test)]
#[path = "startup_tests.rs"]
mod tests;
