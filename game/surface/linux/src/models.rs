//! The models that a page loads into the places of its game (LLP 1183.007 L6).
use exact_game_host::Refusal;
use exact_game_hosted::{HostedWorld, ModelReply};
use exact_game_session::{Session, Uploads};
use exact_gpu_device::NoticeWake;
use std::collections::VecDeque;
use std::fmt::Write;
use std::sync::mpsc::TryRecvError;

/// Reserves the places of a game, which its package exports as `places`.
pub type Places = fn(&mut Session) -> Result<Uploads, exact_game_session::Refusal>;

struct Change {
    request: u64,
    place: String,
    bundle: Option<Vec<u8>>,
}

/// The changes of a game's places, one at a time and in order.
pub(crate) struct Models {
    /// Unset for a game without places.
    places: Option<exact_game_hosted::Models>,
    /// Where the next change goes.
    place: String,
    waiting: VecDeque<Change>,
    asked: Option<(u64, ModelReply)>,
    answers: VecDeque<String>,
}

impl Models {
    pub fn open(world: &mut HostedWorld, places: Option<Places>) -> Result<Self, Refusal> {
        // A change comes with a call that draws, and [`Self::busy`] asks for more frames.
        let reserve = |places| world.reserve_models(places, NoticeWake::default());
        Ok(Self {
            places: places.map(reserve).transpose()?,
            place: String::new(),
            waiting: VecDeque::new(),
            asked: None,
            answers: VecDeque::new(),
        })
    }

    pub fn name(&mut self, place: &str) {
        self.place = place.into();
    }

    /// Fills the named place, or empties it without a bundle.
    pub fn change(&mut self, request: u64, bundle: Option<&[u8]>) {
        self.waiting.push_back(Change {
            request,
            place: std::mem::take(&mut self.place),
            bundle: bundle.map(<[u8]>::to_vec),
        });
    }

    /// Gives the game the next change once it has answered the one before.
    pub fn before_frame(&mut self) {
        while self.asked.is_none() {
            let Some(change) = self.waiting.pop_front() else {
                return;
            };
            let asked = match &self.places {
                Some(places) => places.change_model(&change.place, change.bundle),
                None => Err(Refusal(
                    "The game has no places for models. Export `places` from its package and set models = true in [package.metadata.exact.world].".into(),
                )),
            };
            match asked {
                Ok(reply) => self.asked = Some((change.request, reply)),
                Err(why) => self.answers.push_back(failed(change.request, &why.0)),
            }
        }
    }

    pub fn after_frame(&mut self) {
        let Some((request, reply)) = &self.asked else {
            return;
        };
        let answer = match reply.try_recv() {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => failed(*request, "The game ended."),
            Ok(Err(why)) => failed(*request, &why),
            Ok(Ok(None)) => format!("{request} emptied"),
            Ok(Ok(Some(clips))) => {
                let mut text = format!("{request} loaded");
                for (name, seconds) in clips {
                    let _ = write!(text, " {seconds} {} {name}", name.len());
                }
                text
            }
        };
        self.answers.push_back(answer);
        self.asked = None;
    }

    /// Whether the game has more to do for the page.
    pub fn busy(&self) -> bool {
        self.asked.is_some() || !self.waiting.is_empty()
    }

    pub fn take(&mut self) -> Option<String> {
        self.answers.pop_front()
    }
}

fn failed(request: u64, why: &str) -> String {
    format!("{request} failed {why}")
}
