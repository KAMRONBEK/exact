//! The mount and the shader bake use the same producers as the page.
use super::*;
use exact_game_hosted::{exact_game_host::Refusal, HostedWorld};
use exact_game_web::{Adding, Origin};
use exact_gpu_device::Capabilities;

pub fn producers(renderer: &mut Renderer) {
    Preview::producers(renderer);
    reserve(&mut Adding::new(renderer)).expect("the preview fits its fixed reservation");
}

fn session(
    caps: Capabilities,
    eager: bool,
    shaders: Option<&[u8]>,
) -> Result<exact_game_session::Session, Refusal> {
    let mut session = exact_game_session::Session::new(0, 0);
    if shaders.is_some() {
        session.record_shader_selections().map_err(Refusal)?;
    }
    session
        .make_with(
            || {
                Ok(Origin::of::<Preview>(
                    Preview::identity(),
                    data::encode(&Args {}),
                    1,
                    Preview::producers,
                ))
            },
            |generation, lifetime| {
                let mut renderer = Renderer::for_post(caps, generation, lifetime);
                if eager {
                    renderer.materialize_pipelines();
                }
                renderer
            },
        )
        .map_err(|why| Refusal(why.to_string()))?;
    Ok(session)
}

/// Android reserves the places in the mount's preparation callback.
pub fn hosted_world(args: &str, shaders: Option<&[u8]>) -> Result<HostedWorld, Refusal> {
    hosted_world_with_assets(args, shaders, None, Capabilities::default())
}

pub fn hosted_world_with_assets(
    _: &str,
    shaders: Option<&[u8]>,
    _: Option<&[u8]>,
    caps: Capabilities,
) -> Result<HostedWorld, Refusal> {
    make_world(session(caps, false, shaders)?, shaders)
}

pub fn hosted(
    caps: Capabilities,
    eager: bool,
    shaders: Option<&[u8]>,
) -> Result<(HostedWorld, Uploads), Refusal> {
    let mut session = session(caps, eager, shaders)?;
    let uploads = session
        .reserve(reserve)
        .map_err(|why| Refusal(why.to_string()))?;
    Ok((make_world(session, shaders)?, uploads))
}

fn make_world(
    session: exact_game_session::Session,
    shaders: Option<&[u8]>,
) -> Result<HostedWorld, Refusal> {
    let world = HostedWorld::new(session, shaders.map(<[u8]>::to_vec))?;
    Ok(match POSTS {
        Some(parse) => world.with_posts(parse),
        None => world,
    })
}

#[cfg(not(target_os = "android"))]
use exact_game_hosted::exact_game_host::{Made, WallTime};

#[cfg(not(target_os = "android"))]
pub fn apple_world(
    _: &str,
    kept: Option<&[u8]>,
    at: WallTime,
    sides: exact_apple_world::Sides,
) -> Result<Made<exact_apple_world::AppleDeviceEvent>, Refusal> {
    let (mut world, uploads) = hosted(sides.capabilities, false, sides.shaders)?;
    sides.install_models(&mut world, uploads)?;
    exact_apple_world::RenderedWorld::from_hosted(world, sides, kept, at)
}
