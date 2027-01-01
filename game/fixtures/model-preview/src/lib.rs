//! A world with one reserved place, for a model that a person uploads
//! (LLP 1183.007 L6).
#![forbid(unsafe_code)]

use exact_game_3d::{LateModels, ModelAssets, ModelLook, Solids, Sun};
use exact_game_asset::{catalogue, Model, Shelf};
use exact_game_core::math::{Pose, Vec3};
use exact_game_core::*;
use exact_game_post::{Grade, Post, ViewPost};
use exact_game_web::{Refusal, Renderer, Uploads, WebGame};

/// The name that the app loads by and that the look draws by.
pub const STAGE: Model = Model::named("stage");

/// The game takes no arguments.
#[derive(Clone, Copy, Default, Data)]
pub struct Args {}

pub struct Preview;

impl Game for Preview {
    type Args = Args;
    fn registration() -> Registration {
        Registration::new()
            .list(exact_game_3d::list())
            .list(exact_game_post::list())
            .list(exact_game_post::grade_list())
    }
    fn setup(_: &mut World, _: &Args) {}
    fn tick(_: &mut World, _: &Input, _: &Args) {}
    fn present(_: &Read, present: &mut Present, _: &Settings) {
        present.global(|out| {
            let sun = Sun::new(Vec3::new(-0.3, -0.3, -1.0), 1000.0);
            out.instance("sun").look(sun);
            out.instance("upload").look(ModelLook::of(STAGE));
        });
    }
    fn view(_: &Read, view: &mut ViewTick) {
        let pose = Pose {
            translation: Vec3::new(0.0, 0.0, 5.0),
            ..Pose::IDENTITY
        };
        view.camera(Camera::new(pose, Lens::orthographic(3.0)));
        view.post(Grade {
            exposure: -8.0,
            ..Grade::default()
        });
    }
}

impl WebGame for Preview {
    fn producers(renderer: &mut Renderer) {
        renderer.add(Post::builtins().lit());
        renderer.light(ViewId(0));
    }
    fn identity() -> Identity {
        Identity::default()
    }
}

/// The room every upload has. A larger one is refused.
fn room() -> LateModels {
    LateModels {
        places: vec![STAGE],
        vertices: 4_096,
        triangles: 8_192,
        parts: 8,
        colour_layers: [1, 1, 1, 0],
        data_layers: [1, 1, 1, 0],
        ..LateModels::default()
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod hosted;
#[cfg(not(target_arch = "wasm32"))]
const POSTS: Option<exact_game_hosted::Post> = None;
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
pub use hosted::apple_world;
#[cfg(not(target_arch = "wasm32"))]
pub use hosted::{hosted, hosted_world, hosted_world_with_assets, producers};

/// Adds the producer that draws the place, and gives the host its places.
pub fn places<V: exact_game_session::ViewStorage>(
    session: &mut exact_game_session::Session<V>,
) -> Result<Uploads, Refusal> {
    session.reserve(reserve)
}

fn reserve(
    renderer: &mut exact_game_web::Adding<'_>,
) -> Result<ModelAssets, exact_game_asset::Refused> {
    // The game has no models of its own.
    let own = catalogue::write(0, [0; 2], &[], &[]);
    let assets = ModelAssets::new(Shelf::default(), &own)?.reserve(room())?;
    let mut solids = Solids::new();
    solids.models(assets.clone());
    renderer.add(solids);
    Ok(assets)
}

#[cfg(target_arch = "wasm32")]
exact_game_web::export!(Preview);
#[cfg(target_arch = "wasm32")]
exact_game_web::export_models!(places);
