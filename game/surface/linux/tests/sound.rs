//! A game that mixes sound plays it on the default output. ALSA reads its settings from the
//! environment, so this is the only test of its process.
#![cfg(target_os = "linux")]
use exact_game_host::{AudioPull, Refusal, ViewFacts, PAUSE_OS_AUDIO};
use exact_game_hosted::HostedWorld;
use exact_game_web::WebGame;
use exact_linux_surface::{ffi::Row, games::Game, Again, Canvas};
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

const PERIOD: u64 = 16_666_667;

/// A tone at half of full scale.
#[derive(Default)]
struct Tone {
    rate: AtomicU32,
    paused: AtomicU32,
}
impl AudioPull for Tone {
    fn configure(&self, rate: u32) -> Result<(), Refusal> {
        self.rate.store(rate, SeqCst);
        Ok(())
    }
    fn active_sample_rate(&self) -> u32 {
        self.rate.load(SeqCst)
    }
    fn set_pause_bit(&self, bit: u32, paused: bool) {
        match paused {
            true => self.paused.fetch_or(bit, SeqCst),
            false => self.paused.fetch_and(!bit, SeqCst),
        };
    }
    fn pause_bits(&self) -> u32 {
        self.paused.load(SeqCst)
    }
    fn render_interleaved_realtime(&self, out: &mut [f32], _: u32) -> u32 {
        out.fill(if self.pause_bits() == 0 { 0.5 } else { 0.0 });
        0
    }
    fn render_planar_realtime(&self, _: &mut [f32], _: &mut [f32], _: u32) -> u32 {
        unreachable!("the Linux output is interleaved")
    }
}

static TONE: LazyLock<Arc<Tone>> = LazyLock::new(Arc::default);

fn sounding(_: &str, bundle: Option<&[u8]>) -> Result<HostedWorld, Refusal> {
    let world = exact_game_starter_2d::hosted_world("{}", bundle)?;
    Ok(world.with_audio_output(TONE.clone()))
}

fn until(what: &str, mut ready: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !ready() {
        assert!(Instant::now() < end, "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
#[ignore = "requires SPIRV-Tools 2025.1 and a Vulkan device"]
fn a_game_is_heard_while_it_is_shown() {
    use exact_game_bake::{bake_spec, BakeSpec, RendererKind, TargetKind};
    use exact_game_starter_2d::{hosted_world_for, TheGame};
    let folder = tempfile::tempdir().unwrap();
    let heard = folder.path().join("heard");
    // The file gets one second of sound, because an output without a clock would fill the disk.
    let settings = format!(
        "pcm.silent {{ type null }}\npcm.!default {{ type file slave.pcm silent format raw file \"|head -c 192000 > {}; cat > /dev/null\" }}\n",
        heard.display()
    );
    let file = folder.path().join("asound.conf");
    // At first this computer has no output.
    let none = "pcm.!default { type hw card 99 }\nctl.!default { type hw card 99 }\n";
    std::fs::write(&file, none).unwrap();
    std::env::set_var("ALSA_CONFIG_PATH", &file);

    let spec = BakeSpec {
        name: "starter",
        renderer: RendererKind::Standard,
        producers: <TheGame as WebGame>::producers,
        make_world: |caps, eager| hosted_world_for(None, caps, eager),
        view: ViewFacts {
            points: [320.0, 200.0],
            scale: 1.0,
            safe: [0.0; 4],
        },
        frames: 4,
        period_ns: PERIOD,
        probes: &[],
        compute_shaders: None,
        render_shaders: None,
    };
    let shaders = bake_spec(&spec, TargetKind::Vulkan).unwrap().bundle;
    let game = Game {
        hosted: sounding,
        hosted_with_assets: None,
        assets: None,
        #[cfg(feature = "models")]
        places: None,
    };
    // SAFETY: They were just baked.
    let rows = Vec::leak(vec![unsafe {
        Row::game("arena", game, Vec::leak(shaders))
    }]);
    let mut canvas = Canvas::open(rows, "arena", Arc::new(|| ())).unwrap();
    canvas.show(true).unwrap();
    // As a window does, this draws only when the canvas asks.
    let start = Instant::now();
    let mut due = Some(0);
    let mut frame = |canvas: &mut Canvas| {
        let began = start.elapsed().as_nanos() as u64;
        if due.is_some_and(|due| due <= began) {
            let (_, again) = canvas.frame([320, 200], 1.0, began, PERIOD).unwrap();
            due = match again {
                Again::Rest => None,
                Again::Frame => Some(began + PERIOD),
                Again::At(at) => Some(at),
            };
        }
        due
    };
    until("the game does not rest", || {
        let now = start.elapsed().as_nanos() as u64;
        frame(&mut canvas).is_none_or(|due| due > now + 2 * PERIOD)
    });
    assert_eq!(TONE.active_sample_rate(), 0, "an output opened");
    std::fs::write(&file, settings).unwrap();
    until("the game opens no output that comes later", || {
        frame(&mut canvas);
        TONE.active_sample_rate() != 0
    });
    until("nothing is heard", || {
        std::fs::read(&heard).is_ok_and(|bytes| bytes.iter().filter(|b| **b != 0).count() > 1000)
    });
    canvas.show(false).unwrap();
    // An output that can pause stops here. This one cannot, and gets silence.
    assert_ne!(
        TONE.pause_bits() & PAUSE_OS_AUDIO,
        0,
        "a hidden game is heard"
    );
    drop(canvas);
}
