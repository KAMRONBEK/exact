//! What a session drives of the reserved places, for both kinds of producer.

use super::late::{LoadRefused, ModelLoad};
use super::{Animated, ModelAssets};
use crate::animate::Layer;
use crate::AnimationState;
use exact_game_asset::Model;
use exact_game_render_core::{Clips, Loading, PlaceRefused, Places, Renderer};

impl From<LoadRefused> for PlaceRefused {
    fn from(why: LoadRefused) -> Self {
        match why {
            LoadRefused::Unreserved => Self::Unreserved,
            LoadRefused::Models(n) => Self::Models(n),
            LoadRefused::Room { what, needs, holds } => Self::Room { what, needs, holds },
            LoadRefused::Moving => Self::Moving,
            LoadRefused::Record(why) => Self::Record {
                code: why.code(),
                fix: why.fix(),
            },
            LoadRefused::Replaced => Self::Replaced,
        }
    }
}

impl Loading for ModelLoad {
    fn step(&mut self, renderer: &mut Renderer) -> Result<Option<Clips>, PlaceRefused> {
        Ok(ModelLoad::<()>::step(self, renderer)?.then(Clips::new))
    }
}

/// A load into an animated producer, which can read the model's animations.
struct MovingLoad<L: Layer> {
    load: ModelLoad<Animated>,
    state: AnimationState<L>,
    place: Model,
}

impl<L: Layer> Loading for MovingLoad<L> {
    fn step(&mut self, renderer: &mut Renderer) -> Result<Option<Clips>, PlaceRefused> {
        let shown = self.load.step(renderer)?;
        Ok(shown.then(|| self.state.clips(self.place).unwrap_or_default()))
    }
}

macro_rules! places {
    ($producer:ty, $load:expr; $($generic:tt)*) => {
        impl $($generic)* Places for $producer {
            fn load(
                &self,
                renderer: &mut Renderer,
                place: &str,
                catalogue: &[u8],
                records: Vec<(u64, Vec<u8>)>,
                bound: u32,
            ) -> Result<Box<dyn Loading>, PlaceRefused> {
                let place = Model::named(place);
                let load = self.load(renderer, place, catalogue, records, bound)?;
                Ok(Box::new($load(self, load, place)))
            }
            fn unload(&self, renderer: &mut Renderer, place: &str) -> Result<(), PlaceRefused> {
                Ok(self.unload(renderer, Model::named(place))?)
            }
        }
    };
}
places!(ModelAssets, |_: &Self, load, _| load;);
places!(AnimationState<L>, |own: &Self, load, place| MovingLoad {
    load,
    state: own.clone(),
    place,
}; <L: Layer>);
