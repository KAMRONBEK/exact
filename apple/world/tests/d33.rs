//! Wave 1 D3.3 unwind/overflow tick-budget falsification gate (`LLP 1221.000` D3.3).
#![cfg(target_os = "macos")]

use exact_game_host::{Frame, FrameClock, HostTime, Made, ViewFacts, WallTime, World};
use exact_gpu_metal::WINDOW_FORMAT;
use std::time::Instant;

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

fn measure_tick_p95_us(
    mut world: Box<dyn World<exact_game_hosted::DeviceEvent>>,
    frames: usize,
) -> (f64, f64) {
    world
        .shaders(WINDOW_FORMAT, 1, &mut |_| Ok(()))
        .expect("shaders");
    world.view(facts()).expect("view");
    let mut frame = Frame {
        commands: Vec::new(),
        bytes: Vec::new(),
    };
    // Warm up 16 frames before measuring steady-state tick + frame encoding cost.
    for i in 0..16u64 {
        frame.commands.clear();
        frame.bytes.clear();
        world
            .frame(
                FrameClock {
                    began: HostTime(i * PERIOD),
                    target: HostTime((i + 1) * PERIOD),
                    period: PERIOD,
                },
                &mut frame,
            )
            .expect("warmup frame");
    }
    let mut samples_us = Vec::with_capacity(frames);
    for i in 16..(16 + frames as u64) {
        frame.commands.clear();
        frame.bytes.clear();
        let t0 = Instant::now();
        world
            .frame(
                FrameClock {
                    began: HostTime(i * PERIOD),
                    target: HostTime((i + 1) * PERIOD),
                    period: PERIOD,
                },
                &mut frame,
            )
            .expect("measured frame");
        samples_us.push(t0.elapsed().as_nanos() as f64 / 1_000.0);
    }
    samples_us.sort_by(|a, b| a.total_cmp(b));
    let p50 = samples_us[samples_us.len() / 2];
    let p95 = samples_us[(samples_us.len() * 95) / 100];
    (p50, p95)
}

#[test]
fn d33_release_tick_p95_stays_within_d9_planar_and_spatial_bars() {
    let Made::Ready { world: drift, .. } = exact_game_drift::hosted_from_args("{}", None)
        .expect("drift")
        .into_made(None, WallTime(0))
        .expect("made")
    else {
        panic!("unexpected set-aside");
    };
    let Made::Ready { world: greybox, .. } = exact_game_greybox::hosted_from_args("{}", None)
        .expect("greybox")
        .into_made(None, WallTime(0))
        .expect("made")
    else {
        panic!("unexpected set-aside");
    };
    let Made::Ready {
        world: plant_life, ..
    } = exact_game_plant_life::contract_hud::hosted_with_bundle(
        exact_game_plant_life::Args::default(),
        None,
    )
    .expect("plant-life")
    .into_made(None, WallTime(0))
    .expect("made")
    else {
        panic!("unexpected set-aside");
    };
    let (drift_p50, drift_p95) = measure_tick_p95_us(drift, 300);
    let (grey_p50, grey_p95) = measure_tick_p95_us(greybox, 300);
    let (pl_p50, pl_p95) = measure_tick_p95_us(plant_life, 300);
    eprintln!(
        "d33_tick_readings: drift p50={drift_p50:.1}us p95={drift_p95:.1}us (bar <=4000us); greybox p50={grey_p50:.1}us p95={grey_p95:.1}us (bar <=12000us); plant-life p50={pl_p50:.1}us p95={pl_p95:.1}us (bar <=12000us)"
    );
    let mult = if cfg!(debug_assertions) { 4.0 } else { 1.0 };
    assert!(
        drift_p95 <= 4_000.0 * mult,
        "drift tick p95 {drift_p95:.1}us exceeded D9 planar bar"
    );
    assert!(
        grey_p95 <= 12_000.0 * mult,
        "greybox tick p95 {grey_p95:.1}us exceeded D9 spatial bar"
    );
    assert!(
        pl_p95 <= 12_000.0 * mult,
        "plant-life tick p95 {pl_p95:.1}us exceeded D9 spatial bar"
    );
}
