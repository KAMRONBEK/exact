//! `loadModel` and `unloadModel` of the app's own games (LLP 1183.007 L6).
use super::{thread, Action, Backend, Event, Key, Pass};
use crate::world_models::{ModelRequests, Places, Shown};
use std::sync::mpsc::Sender;

/// What a game answered to a request, or none when a download has arrived.
pub(super) type Answer = Option<(u64, Result<Shown, String>)>;

/// The requests of a window's page, as its worker keeps them.
pub(super) struct Models {
    requests: ModelRequests,
    app: Sender<Action>,
}

fn tell(app: &Sender<Action>, answer: Answer) {
    let _ = app.send(Action::Drawn(Box::new(Event::Model(answer))));
}

impl Models {
    pub fn new(app: &Sender<Action>) -> Self {
        let woken = app.clone();
        let wake = move || tell(&woken, None);
        Self {
            requests: ModelRequests::waking(wake),
            app: app.clone(),
        }
    }

    /// The models that the window has yet to pass to its games on `canvases`.
    pub fn turn(
        &mut self,
        host: &mut impl Backend,
        canvases: &[(Key, Vec<u8>)],
    ) -> Result<Vec<Pass>, String> {
        let mut given = Given {
            app: &self.app,
            canvases,
            passes: Vec::new(),
        };
        host.models(&mut |engine| {
            while self.requests.ask(engine, &mut given)? {}
            Ok(self.requests.take_answered())
        })?;
        Ok(given.passes)
    }

    pub fn answer(&mut self, host: &mut impl Backend, answer: Answer) -> Result<(), String> {
        let Some((id, answer)) = answer else {
            return Ok(());
        };
        let mut answer = Some(answer);
        host.models(&mut |engine| {
            if let Some(answer) = answer.take() {
                self.requests.answer(engine, id, answer);
            }
            Ok(self.requests.take_answered())
        })
    }
}

struct Given<'a> {
    app: &'a Sender<Action>,
    canvases: &'a [(Key, Vec<u8>)],
    passes: Vec<Pass>,
}

impl Places for Given<'_> {
    /// A canvas under `display: none` has no game.
    fn shows(&self, canvas: Key) -> bool {
        self.canvases.iter().any(|(shown, _)| *shown == canvas)
    }

    fn change(
        &mut self,
        id: u64,
        canvas: Key,
        place: &str,
        bundle: Option<Vec<u8>>,
    ) -> Result<(), String> {
        let app = self.app.clone();
        let reply = thread::Reply::new(move |answer| {
            tell(&app, Some((id, answer)));
        });
        let model = thread::Model {
            place: place.into(),
            bundle,
            reply,
        };
        self.passes.push(Pass::Model(canvas, model));
        Ok(())
    }

    /// [`Models::answer`] hears them.
    fn answer(&mut self) -> Result<Option<(u64, Result<Shown, String>)>, String> {
        Ok(None)
    }
}
