//! The interface through which any host fills a world's reserved model places
//! while the world runs (LLP 1183.007 L6). A producer implements it, and a
//! session drives it without knowing which producer that is.

use crate::Renderer;

/// A producer's reserved places, by the names the game gave them.
pub trait Places: 'static {
    /// Starts to load one model into `place`. `catalogue` names the model and its
    /// pictures, and `records` holds their bytes by digest. A refusal leaves the
    /// place as it was. A step writes at most `bound` bytes.
    fn load(
        &self,
        renderer: &mut Renderer,
        place: &str,
        catalogue: &[u8],
        records: Vec<(u64, Vec<u8>)>,
        bound: u32,
    ) -> Result<Box<dyn Loading>, PlaceRefused>;
    /// Empties `place`. A load under way there ends with [`PlaceRefused::Replaced`].
    fn unload(&self, renderer: &mut Renderer, place: &str) -> Result<(), PlaceRefused>;
}

/// The name of each of a model's animations and its length in ticks, in the
/// file's order. A still model has none.
pub type Clips = Vec<(String, u32)>;

/// A model on its way into a place.
pub trait Loading {
    /// Writes one step before a frame. Gives the model's animations once the device
    /// has the whole model.
    fn step(&mut self, renderer: &mut Renderer) -> Result<Option<Clips>, PlaceRefused>;
}

/// Why a place did not take a model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceRefused {
    /// The game reserved no place of this name.
    Unreserved,
    /// The catalogue names this many models and not one.
    Models(usize),
    /// The model needs more of `what` than its place has, or than other places left.
    Room {
        what: &'static str,
        needs: u32,
        holds: u32,
    },
    /// The model has joints, animations or morph targets, and the place draws still models.
    Moving,
    /// The catalogue or a record is refused, by its reader's code and remedy.
    Record {
        code: &'static str,
        fix: &'static str,
    },
    /// Another load or an unload took the place meanwhile.
    Replaced,
}
