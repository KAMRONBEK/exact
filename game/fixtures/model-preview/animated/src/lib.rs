//! A world with one reserved place for an uploaded model that can move. The app
//! names the animation that plays, which it learns from `loadModel`'s answer
//! (LLP 1183.007 L6).
#![forbid(unsafe_code)]

use exact_game_3d::{Animate, LateModels, ModelAssets, ModelLook, Solids, Sun};
use exact_game_asset::{catalogue, Model, Shelf};
use exact_game_clips::{Clip, FrameClips, Library, Mode, Playback, Playing};
use exact_game_core::math::{Pose, Vec3};
use exact_game_core::*;
use exact_game_post::{Grade, Post, ViewPost};
use exact_game_web::{Refusal, Renderer, Uploads, WebGame};

/// The name that the app loads by and that the look draws by.
pub const STAGE: Model = Model::named("stage");

/// The app sends the animation to play from its start, as `loadModel` answered it.
pub const PLAY: Publication<Play> = Publication::named("play");

/// The app's text commands: `rest` ends the animation.
pub const COMMANDS: Publication<String> = Publication::named("commands");

#[derive(Clone, Default, Data)]
pub struct Play {
    #[data(owned)]
    pub name: String,
    /// In seconds.
    pub duration: f64,
}

/// The animation that plays, in ticks. A length of zero shows the model at rest.
#[derive(Clone, Default, Data)]
pub struct Chosen {
    #[data(owned)]
    name: String,
    length: u32,
    at: u32,
}
components! { resources: [Chosen] }

impl Chosen {
    fn animate(&self) -> Option<Animate> {
        let clip = Clip::build(&self.name, self.length).finish().ok()?;
        let library = Library::new(vec![clip], vec![]).ok()?;
        let mut playing = Playing::new(library.id(&self.name)?, Mode::Loop);
        playing.seek(self.at << 16);
        Some(Animate(FrameClips::read(
            &library,
            Playback::Playing(&playing),
        )))
    }
}

/// The game takes no arguments.
#[derive(Clone, Copy, Default, Data)]
pub struct Args {}

pub struct Preview;

impl Game for Preview {
    type Args = Args;
    fn registration() -> Registration {
        Registration::new()
            .list(list())
            .list(exact_game_3d::list())
            .list(exact_game_3d::animation_list())
            .list(exact_game_post::list())
            .list(exact_game_post::grade_list())
    }
    fn setup(w: &mut World, _: &Args) {
        w.insert_resource(Chosen::default());
    }
    fn tick(w: &mut World, input: &Input, _: &Args) {
        let hz = f64::from(w.hz());
        let mut chosen = w.resource_mut::<Chosen>();
        if chosen.length > 0 {
            chosen.at = (chosen.at + 1) % chosen.length;
        }
        for message in input.messages() {
            let text = message.value::<String>();
            match message.topic.as_str() {
                "play" => {
                    if let Ok(play) = message.value::<Play>() {
                        *chosen = Chosen {
                            name: play.name,
                            length: (play.duration * hz + 0.5) as u32,
                            at: 0,
                        };
                    }
                }
                "commands" if text.is_ok_and(|text| text == "rest") => *chosen = Chosen::default(),
                _ => (),
            }
        }
    }
    fn present(w: &Read, present: &mut Present, _: &Settings) {
        present.global(|out| {
            let sun = Sun::new(Vec3::new(-0.3, -0.3, -1.0), 1000.0);
            out.instance("sun").look(sun);
            let animate = out.resource::<Chosen>(w).animate();
            let upload = out.instance("upload").look(ModelLook::of(STAGE));
            if let Some(animate) = animate {
                upload.look(animate);
            }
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

#[cfg(not(target_arch = "wasm32"))]
#[path = "../../src/hosted.rs"]
mod hosted;
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
pub use hosted::apple_world;
#[cfg(not(target_arch = "wasm32"))]
pub use hosted::{hosted, hosted_world, hosted_world_with_assets, producers};

// The native canvas receives text. Only the first two spaces separate fields.
#[cfg(not(target_arch = "wasm32"))]
const POSTS: Option<exact_game_hosted::Post> = Some(|_, text| {
    if text == "rest" {
        return Ok(Inbound {
            topic: "commands".into(),
            payload: data::encode(&text.to_owned()),
        });
    }
    let invalid = || {
        exact_game_hosted::exact_game_host::Refusal(
            "Send rest or play followed by the duration in seconds and the clip name.".into(),
        )
    };
    let (seconds, name) = text
        .strip_prefix("play ")
        .and_then(|s| s.split_once(' '))
        .ok_or_else(invalid)?;
    let duration = seconds.parse::<f64>().map_err(|_| invalid())?;
    if name.is_empty() || !duration.is_finite() || duration <= 0.0 {
        return Err(invalid());
    }
    Ok(Inbound {
        topic: "play".into(),
        payload: data::encode(&Play {
            name: name.into(),
            duration,
        }),
    })
});

/// Adds the producer that draws the place, and gives the host its places.
pub fn places<V: exact_game_session::ViewStorage>(
    session: &mut exact_game_session::Session<V>,
) -> Result<Uploads, Refusal> {
    session.reserve(reserve)
}

fn reserve(
    renderer: &mut exact_game_web::Adding<'_>,
) -> Result<exact_game_3d::AnimationState, exact_game_asset::Refused> {
    // The game has no models of its own.
    let own = catalogue::write(0, [0; 2], &[], &[]);
    let assets = ModelAssets::new(Shelf::default(), &own)?.reserve(LateModels {
        places: vec![STAGE],
        vertices: 4_096,
        triangles: 8_192,
        parts: 8,
        colour_layers: [1, 1, 1, 0],
        data_layers: [1, 1, 1, 0],
        ..LateModels::default()
    })?;
    // One animated look, of a model with at most 64 nodes and joints.
    let (solids, animation) = Solids::new()
        .animated_models(assets, 1, 64)
        .expect("the reservation fits the producer");
    renderer.add(solids);
    Ok(animation)
}

#[cfg(target_arch = "wasm32")]
exact_game_web::export!(Preview);
#[cfg(target_arch = "wasm32")]
exact_game_web::export_models!(places);
#[cfg(target_arch = "wasm32")]
exact_game_web::export_bridge!();
#[cfg(target_arch = "wasm32")]
exact_game_web::export_messages!();
