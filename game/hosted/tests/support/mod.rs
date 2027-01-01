use exact_game_drift as drift;
use exact_game_hosted::HostedWorld;
use exact_game_session::{core::data, Origin, Session};
use exact_game_web_fixture as window;

pub fn drift_with_large_atlas() -> HostedWorld {
    let mut session = Session::new(0, 0);
    session
        .make(|| {
            Ok(Origin::of::<window::Drift>(
                window::IDENTITY,
                data::encode(&window::Args::default()),
                drift::SEED,
                |renderer| {
                    let atlas = exact_game_2d::Atlas::new([1024; 2], [4; 2], vec![255; 4 << 20]);
                    renderer.add(exact_game_2d::Sprites::new(atlas));
                    renderer.add(drift::meshes());
                },
            ))
        })
        .unwrap();
    HostedWorld::new(session, None).unwrap()
}
