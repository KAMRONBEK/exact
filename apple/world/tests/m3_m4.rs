//! Apple Metal M3/M4 resting + suspension lifecycle checks (`LLP 1221.000` D4.2).
//! The flags are those of `loop/tables/units/apple-world.toml`.
#![cfg(all(target_os = "macos", exact_world_snapshot))]

use exact_apple_world::{AppleWindow, RenderedWorld, Sides, WorldSession};
use exact_game_host::{Frame, FrameClock, HostTime, Made, ViewFacts, WallTime};
use exact_game_render_core::{Renderer, ShaderKeys};
use exact_gpu_bake::{bake_game, shader_key, GameShaderLedger, GameTarget, ShaderRequest};
use exact_gpu_device::{Capabilities, Command, VertexLayout};
use exact_gpu_manifest::{MetalMathMode, MetalTarget};
use exact_gpu_metal::WINDOW_FORMAT;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

const PERIOD: u64 = 16_666_667;
const WIDTH: u32 = 272;
const HEIGHT: u32 = 272;

fn facts() -> ViewFacts {
    ViewFacts {
        points: [WIDTH as f32, HEIGHT as f32],
        scale: 1.0,
        safe: [0.0; 4],
    }
}

fn wait_until(timeout: Duration, mut pred: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if pred() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    pred()
}

fn bake_drift_metal() -> Vec<u8> {
    let Made::Ready { mut world, .. } = exact_game_drift::hosted_from_args("{}", None)
        .unwrap()
        .into_made(None, WallTime(0))
        .unwrap()
    else {
        panic!("set-aside");
    };
    world.shaders(WINDOW_FORMAT, 0, &mut |_| Ok(())).unwrap();
    world.view(facts()).unwrap();
    let mut modules: Vec<(String, Vec<Vec<VertexLayout>>)> = Vec::new();
    let mut handles = BTreeMap::new();
    for idx in 0..4 {
        let mut frame = Frame {
            commands: Vec::new(),
            bytes: Vec::new(),
        };
        world
            .frame(
                FrameClock {
                    began: HostTime(idx * PERIOD),
                    target: HostTime((idx + 1) * PERIOD),
                    period: PERIOD,
                },
                &mut frame,
            )
            .unwrap();
        for cmd in &frame.commands {
            match cmd {
                Command::CreateShaderModule(h, code, _) => {
                    let s = String::from_utf8(
                        frame.bytes[code.offset as usize..][..code.length as usize].to_vec(),
                    )
                    .unwrap();
                    let i = modules
                        .iter()
                        .position(|(t, _)| *t == s)
                        .unwrap_or_else(|| {
                            modules.push((s, Vec::new()));
                            modules.len() - 1
                        });
                    handles.insert(h.index, i);
                }
                Command::CreateRenderPipeline(_, desc) => {
                    let ls = &mut modules[handles[&desc.shader.index]].1;
                    if !ls.contains(&desc.vertices) {
                        ls.push(desc.vertices.clone());
                    }
                }
                _ => {}
            }
        }
    }
    let mut reqs = Vec::new();
    for (text, ls) in &modules {
        for layout in ls {
            reqs.push(ShaderRequest {
                source_sha256: exact_gpu_manifest::sha256(text.as_bytes()),
                wgsl: text,
                vertices: layout,
            });
        }
    }
    let ledger: GameShaderLedger<'_> = [("drift", reqs)].into();
    let manifest = bake_game(
        &ledger,
        "drift",
        &GameTarget::Metal(MetalTarget::MacOs, MetalMathMode::DefaultFast),
    )
    .unwrap();
    let mut r = Renderer::new(Capabilities::default(), 1, 0);
    r.record_selections().unwrap();
    exact_game_drift::interactive::producers(&mut r);
    let keys: ShaderKeys = r
        .shader_table(|t| shader_key(t).expect("key"))
        .expect("table");
    [keys.encode(), manifest].concat()
}

/// Hides, suspends, resumes and shows a rendered world. A layer in no window
/// gets no drawable back after its first three, so the world draws into its own
/// target, as in an app started with `--exact-background`.
fn hide_suspend_and_return(resume: bool) -> Result<(), String> {
    let patience = Duration::from_secs(5);
    let bundle = bake_drift_metal();
    let sides = Sides::new(Arc::new(|| {}));
    let sides_inner = sides.clone();
    let session = WorldSession::start_rendered(
        "drift-m3-m4",
        AppleWindow::Standalone,
        facts(),
        sides,
        None,
        move |_args, kept, at| {
            let hosted = exact_game_drift::hosted_from_args("{}", Some(&bundle))?;
            RenderedWorld::from_hosted(hosted, sides_inner, kept, at)
        },
    )
    .expect("start_rendered");
    session.enable_snapshot(true);
    let draws_on =
        |from: u64, within: Duration| wait_until(within, || session.pictures() > from + 3);
    if !draws_on(0, patience) {
        return Err(format!("start: {} pictures", session.pictures()));
    }

    // M3: a hidden world comes to rest. A visible one draws every few milliseconds.
    assert!(session.set_visible(false));
    let mut hidden = session.pictures();
    let rested = wait_until(patience, || {
        std::thread::sleep(Duration::from_millis(250));
        let before = std::mem::replace(&mut hidden, session.pictures());
        before == hidden
    });
    if !rested {
        return Err(format!("hidden: still drawing at {hidden} pictures"));
    }

    // M4: a suspension saves, and the world draws again once it is resumed and shown.
    assert!(session.set_suspended(true));
    if !wait_until(patience, || session.saved().is_some()) {
        return Err("suspended: no save".into());
    }
    assert_eq!(
        session.pictures(),
        hidden,
        "a suspended world must not draw"
    );
    if resume {
        assert!(session.set_suspended(false));
    }
    assert!(session.set_visible(true));
    let within = if resume {
        patience
    } else {
        Duration::from_secs(1)
    };
    if !draws_on(hidden, within) {
        return Err(format!(
            "returned: {} pictures after {hidden}, ended {}, refusal {:?}",
            session.pictures(),
            session.ended(),
            session.refusal()
        ));
    }
    assert_eq!(session.refusal(), None);
    session.close();
    Ok(())
}

#[test]
fn m3_m4_rendered_world_rests_when_hidden_and_recovers_after_suspend() {
    hide_suspend_and_return(true).unwrap();
}

#[test]
fn seeded_world_that_is_never_resumed_is_refused() {
    let refused = hide_suspend_and_return(false).unwrap_err();
    assert!(refused.starts_with("returned: "), "{refused}");
}
