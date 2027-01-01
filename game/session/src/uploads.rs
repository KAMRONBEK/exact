//! Models an app hands to a running world (LLP 1183.007 L6). A host keeps
//! [`Uploads`] beside its session, so a world that reserves no place has no
//! trace of them.

#[cfg(not(target_arch = "wasm32"))]
use crate::panicked;
#[cfg(any(test, all(target_arch = "wasm32", not(debug_assertions))))]
use crate::refusal::make_data;
use crate::refusal::refusals;
use crate::{Refusal, Session};
use exact_game_asset::model_picture::Encoding;
use exact_game_asset::{AssetBundle, Refused};
use exact_game_render_core::{Adding, Clips, Loading, PlaceRefused, Places};
use exact_gpu_device::Frame;
use std::collections::VecDeque;
#[cfg(not(target_arch = "wasm32"))]
use std::panic::{catch_unwind, AssertUnwindSafe};

// The web build reads this table for a page whose game exports its places.
refusals! { pub(crate),
    place_unreserved() = "E0530": "the game reserves no place of this name; fix: add the name to `LateModels::places`, or use one that is there";
    place_models(count: usize) = "E0531": "the upload holds {count} models; fix: load one at a time";
    place_room(what: &'static str, needs: u32, holds: u32) = "E0532": "the model needs {needs} {what}, and its place has {holds}; fix: load a smaller model, or reserve more in `LateModels`";
    place_record(code: &'static str, why: &'static str) = "E0533": "the upload is refused ({code}); fix: {why}";
    place_replaced() = "E0534": "another load or an unload took this place before the model was on the device";
    place_moving() = "E0536": "the model has joints, animations or morph targets, and its place draws still models; fix: load a still model, or reserve the place with `Solids::animated_models`";
    places_refused(code: &'static str, why: &'static str) = "E0535": "the game's reserved places are refused ({code}); fix: {why}";
}

impl From<PlaceRefused> for Refusal {
    fn from(why: PlaceRefused) -> Self {
        match why {
            PlaceRefused::Unreserved => place_unreserved(),
            PlaceRefused::Models(count) => place_models(count),
            PlaceRefused::Room { what, needs, holds } => place_room(what, needs, holds),
            PlaceRefused::Moving => place_moving(),
            PlaceRefused::Record { code, fix } => place_record(code, fix),
            PlaceRefused::Replaced => place_replaced(),
        }
    }
}

fn unread(why: Refused) -> Refusal {
    place_record(why.code(), why.fix())
}

/// A world's reserved places and the models on their way there.
pub struct Uploads {
    places: Box<dyn Places>,
    /// In the order they were asked for. Only the first is written, so one
    /// frame's bound holds for all of them.
    loads: VecDeque<Box<dyn Loading>>,
}

impl Uploads {
    /// The places of a producer that the session already has, such as one that
    /// [`Session::shelve_with`] added.
    pub fn new(places: impl Places) -> Self {
        Self {
            places: Box::new(places),
            loads: VecDeque::new(),
        }
    }

    /// Whether a load has not ended.
    pub fn loading(&self) -> bool {
        !self.loads.is_empty()
    }
}

impl<V: crate::ViewStorage> Session<V> {
    /// Adds producers that reserve places, after `make` and before the first
    /// frame, and returns the places `add` gives.
    pub fn reserve<P: Places>(
        &mut self,
        add: impl FnOnce(&mut Adding<'_>) -> Result<P, Refused>,
    ) -> Result<Uploads, Refusal> {
        call!(self, |s| {
            s.ready()?;
            let renderer = s.renderer.as_mut().expect("checked ready");
            let places = add(&mut Adding::new(renderer));
            let places = places.map_err(|why| places_refused(why.code(), why.fix()))?;
            crate::arrive::stated(renderer, &s.views, s.seed)?;
            s.arriving |= renderer.uploading_images();
            Ok(Uploads::new(places))
        })
    }

    /// Starts to load `upload` into `place`, in place of the model there. The
    /// bytes are an [`AssetBundle`], as `exact_game_glb::Converted::bundle`
    /// writes it. All of it is checked first: a refusal leaves the place as it
    /// was. [`step_model`](Self::step_model) tells how the load ends.
    pub fn load_model(
        &mut self,
        uploads: &mut Uploads,
        place: &str,
        upload: &[u8],
    ) -> Result<(), Refusal> {
        call!(self, |s| {
            s.ready()?;
            let AssetBundle { families, records } = AssetBundle::decode(upload).map_err(unread)?;
            // A reserved layer takes no compressed picture.
            let mut families = families.into_iter();
            let family = families.find(|f| f.encoding == Encoding::Rgba8);
            let family = family.ok_or_else(|| unread(Refused::UnsupportedEncoding))?;
            let renderer = s.renderer.as_mut().expect("checked ready");
            let bound = renderer.layer_bound_now().max(256);
            let load = uploads
                .places
                .load(renderer, place, &family.catalogue, records, bound)?;
            uploads.loads.push_back(load);
            s.nudged = true;
            Ok(())
        })
    }

    /// Empties `place`. A load under way there ends with a refusal.
    pub fn unload_model(&mut self, uploads: &mut Uploads, place: &str) -> Result<(), Refusal> {
        call!(self, |s| {
            s.ready()?;
            let renderer = s.renderer.as_mut().expect("checked ready");
            uploads.places.unload(renderer, place)?;
            s.nudged = true;
            Ok(())
        })
    }

    /// After a [`rebuild`](Self::rebuild), the next frame to submit before one is
    /// shown: the renderer kept every model, and these write them to the new
    /// device, each within the bound. None once it has them all.
    pub fn restore_models(&mut self) -> Result<Option<Frame>, Refusal> {
        call!(self, |s| {
            s.ready()?;
            let renderer = s.renderer.as_mut().expect("checked ready");
            // An arrival writes them too, and shows no frame before.
            let owed = !s.arriving && renderer.writing();
            Ok(owed.then(|| renderer.upload()))
        })
    }

    /// Writes a step of the oldest load, before each frame while
    /// [`Uploads::loading`]. Gives the model's animations once it is on the device,
    /// and a refusal if it was replaced: either ends that load. A load goes on
    /// after its device was lost.
    pub fn step_model(&mut self, uploads: &mut Uploads) -> Result<Option<Clips>, Refusal> {
        call!(self, |s| {
            s.ready()?;
            let Some(load) = uploads.loads.front_mut().filter(|_| !s.arriving) else {
                return Ok(None);
            };
            let done = load.step(s.renderer.as_mut().expect("checked ready"));
            if !matches!(done, Ok(None)) {
                uploads.loads.pop_front();
            }
            s.nudged = true;
            Ok(done?)
        })
    }
}
