//! The pictures in the window of an account (LLP 1162.003 D3).
use super::*;
use crate::reads::pictures::{Ask, Wanted};
use exact_auth_door::DoorWork;
#[cfg(feature = "picture-cache")]
use exact_auth_oauth::AccountState;
use exact_core_engine::{HttpOwner, Picture};

pub(super) type Open = Box<dyn FnOnce() -> Result<reads::Reads, String> + Send>;

/// Whether the window of `app` fetches pictures.
pub(super) fn fetches(app: &api::App, plan: &exact_plan::Plan) -> bool {
    // A page can use the size of a picture that no `image` shows.
    app.images.remote()
        || plan
            .fetches
            .iter()
            .any(|fetch| plan.answers_picture(&fetch))
}

/// The answer goes through the door, which drops it for a login that has ended and refreshes
/// the token once after a 401.
pub(super) struct Asked {
    work: DoorWork,
    limit: Option<u32>,
    send: Option<Sender<Answer>>,
    input: Sender<Action>,
}

impl Asked {
    fn deliver(&mut self, reply: Reply) {
        self.tell(Answer::Picture(self.work.capability().clone(), reply));
    }

    fn tell(&mut self, answer: Answer) {
        let send = self.send.take();
        // A picture that has left the page need not wake the window.
        if send.is_some_and(|send| !self.closed() && send.send(answer).is_ok()) {
            let _ = self.input.send(Action::Wake);
        }
    }
}

impl Wanted for Asked {
    fn picture(&self) -> Option<&Picture> {
        self.work.picture()
    }
    fn give(mut self: Box<Self>, reply: Reply) {
        self.deliver(reply);
    }
    fn missed(mut self: Box<Self>) {
        self.tell(Answer::Unkept(self.work.clone()));
    }
    fn limit(&self) -> Option<u32> {
        self.limit
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        if self.send.is_some() {
            self.deliver(reads::refused("no worker fetched the picture"));
        }
    }
}

impl<B: LeasedBackend + 'static> Session<'_, B> {
    /// Show the picture that `work` asks for. False means the door has more to hand out.
    pub(super) fn show(&mut self, work: DoorWork) -> bool {
        // A kept picture needs no token, so it also shows while the token cannot be renewed.
        #[cfg(feature = "picture-cache")]
        if let Some(pictures) = self.pictures.as_ref().and_then(|reads| reads.pictures()) {
            let asked = || -> Box<dyn Wanted> { Box::new(self.asked(&work)) };
            if !work.forced() && pictures.recall(&self.source(&work), work.url(), asked) {
                return true;
            }
        }
        self.fetch(work)
    }

    pub(super) fn asked(&self, work: &DoorWork) -> Asked {
        let engine = self.door.engine_ref().map(|engine| engine.engine());
        Asked {
            work: work.clone(),
            limit: engine.and_then(|engine| engine.request_limit(work.engine_capability()?)),
            send: Some(self.send.clone()),
            input: self.input.clone(),
        }
    }

    /// The declared source that `work` asks.
    fn source(&self, work: &DoorWork) -> String {
        let engine = self.door.engine_ref().map(|engine| engine.engine());
        let owner = engine.and_then(|engine| engine.http_owner(work.engine_capability()?));
        match owner {
            Some(HttpOwner::Resource(name)) => name.to_owned(),
            _ => String::new(),
        }
    }

    /// Ask the server for the picture. False means the door has more to hand out.
    pub(super) fn fetch(&mut self, work: DoorWork) -> bool {
        let source = self.source(&work);
        let asked = Box::new(self.asked(&work));
        let Some(reads) = &self.pictures else {
            asked.give(reads::refused("this window shows no pictures"));
            return true;
        };
        // A parameter can have made another address than the declared one.
        if work.method() != "GET" || !work.body().is_empty() || !api::read_url(work.url()) {
            asked.give(reads::refused(
                "a picture needs a GET to its declared address",
            ));
            return true;
        }
        if let Some(why) = super::requests::may_sign(&work, &self.issuer) {
            asked.give(reads::refused(why));
            return true;
        }
        let ask = |headers| Ask {
            url: work.url(),
            headers,
            source: &source,
            forced: work.forced(),
        };
        let mut asked = Some(asked);
        let sent = self.door.dispatch(&work, |out| {
            let pictures = reads.pictures().expect("reads have pictures");
            pictures.ask(ask(out.headers.to_vec()), asked.take().unwrap());
        });
        if let Some(mut unsent) = asked {
            // The door keeps the request, or has answered it.
            unsent.send = None;
        }
        !matches!(sent, Err(verdict) if verdict != exact_engine_api::Verdict::Delayed)
    }

    /// Keep pictures for the account that is signed in, and none once nobody is.
    pub(super) fn follow_account(&self) -> Result<(), String> {
        #[cfg(feature = "picture-cache")]
        if let Some(cache) = self
            .pictures
            .as_ref()
            .and_then(|r| r.pictures()?.cache.as_ref())
        {
            let account = self.door.snapshot();
            match account.state {
                AccountState::SignedIn => cache.observe(&account.subject)?,
                AccountState::SignedOut => cache.observe("")?,
                // The keyring can open again for the same account.
                AccountState::Locked | AccountState::Unavailable => {}
            }
        }
        Ok(())
    }
}
