//! The game on a canvas of an app, which names this package under `worlds` in its `app.json`.
use crate::{bindings, Args, Marker, TheGame, IDENTITY, SEED};
use exact_game_core::{data, Inbound, Input, Sim};
use exact_game_hosted::{
    exact_game_host::{Origin, Refusal},
    HostedWorld,
};
use exact_game_session::{Origin as Start, Renderer, Session};
use exact_game_web::WebGame;
use exact_gpu_device::Capabilities;

/// What the host calls for each canvas. `bundle` holds the shaders that the build baked.
pub fn hosted_world(_: &str, bundle: Option<&[u8]>) -> Result<HostedWorld, Refusal> {
    hosted_world_for(bundle, Capabilities::default(), false)
}

/// `eager_pipelines` makes every pipeline at once, for the shader bake.
pub fn hosted_world_for(
    bundle: Option<&[u8]>,
    capabilities: Capabilities,
    eager_pipelines: bool,
) -> Result<HostedWorld, Refusal> {
    let refused = |why: exact_game_session::Refusal| Refusal(why.to_string());
    let mut session = Session::new(0, 0);
    if bundle.is_some() {
        session.record_shader_selections().map_err(Refusal)?;
    }
    let args = data::encode(&Args::default());
    let producers = <TheGame as WebGame>::producers;
    let start = Start::of::<TheGame>(IDENTITY, args, SEED, producers);
    let renderer = move |generation, lifetime| {
        let mut renderer = Renderer::new(capabilities, generation, lifetime);
        if eager_pipelines {
            renderer.materialize_pipelines();
        }
        renderer
    };
    session.make_with(|| Ok(start), renderer).map_err(refused)?;
    session.devices(bindings()).map_err(refused)?;
    let mut told = None;
    let world = HostedWorld::new(session, bundle.map(<[u8]>::to_vec))?;
    Ok(world.with_posts(command).with_record(move |sim| {
        let at = place(sim);
        (told.replace(at) != Some(at)).then(|| format!("{{\"at\":{at}}}"))
    }))
}

/// The topic of the words that an app around the game sends it with `postMessage`.
const COMMANDS: &str = "commands";

/// The steps to the right that this tick's words ask for.
pub(crate) fn told(input: &Input) -> i32 {
    let words = input.messages().iter().filter(|m| m.topic == COMMANDS);
    let words = words.filter_map(|m| m.value::<String>().ok());
    words
        .map(|word| i32::from(word == "right") - i32::from(word == "left"))
        .sum()
}

/// Takes the words of the app's `postMessage`.
fn command(_: Origin, text: &str) -> Result<Inbound, Refusal> {
    match text {
        "left" | "right" => Ok(Inbound {
            topic: COMMANDS.into(),
            payload: data::encode(&text.to_owned()),
        }),
        _ => Err(Refusal(format!("no command {text:?}; send left or right"))),
    }
}

/// Where the marker is, which the app reads with `exactSurface`.
fn place(sim: &Sim) -> i32 {
    let mut markers = sim.world().query::<&Marker>();
    let marker = markers.iter().next();
    marker.map_or(0, |(_, marker)| marker.at)
}
