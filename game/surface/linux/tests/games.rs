//! Games on a Vulkan device, as a window drives them. ChronoBounce draws its text as an overlay. The
//! starter that `game new` copies rests until something moves its marker.
#![cfg(target_os = "linux")]
use exact_game_bake::{bake_spec, BakeSpec, RenderShaderDecl, RendererKind, TargetKind};
use exact_game_host::{Refusal, ViewFacts};
use exact_game_hosted::HostedWorld;
use exact_game_web::WebGame;
use exact_gpu_surface::{Input, Key, Modifiers, Phase, Pointer, PointerKind, Wheel};
use exact_linux_surface::ffi::Row;
use exact_linux_surface::{games::Game, Again, Canvas};
use std::sync::Arc;

const PERIOD: u64 = 16_666_667;
const SIZE: [u32; 2] = [320, 200];

const VIEW: ViewFacts = ViewFacts {
    points: [320.0, 200.0],
    scale: 1.0,
    safe: [0.0; 4],
};

fn overlay_shaders(_: exact_gpu_device::Capabilities) -> Vec<RenderShaderDecl> {
    use chronobounce::{blur_selection, glyph_selection, painter_layout, painter_selection};
    use exact_gpu_painter::{BLUR_WGSL, GLYPH_WGSL, PAINTER_WGSL};
    let layout = || vec![vec![painter_layout()]];
    [
        (painter_selection(), PAINTER_WGSL, layout()),
        (glyph_selection(), GLYPH_WGSL, layout()),
        (blur_selection(), BLUR_WGSL, vec![vec![]]),
    ]
    .map(|(selection, wgsl, layouts)| RenderShaderDecl {
        name: selection.name,
        words: selection.words,
        wgsl: wgsl.into(),
        layouts,
    })
    .into()
}

fn canvas(game: Game, spec: BakeSpec) -> Canvas {
    let shaders = bake_spec(&spec, TargetKind::Vulkan).unwrap().bundle;
    // SAFETY: They were just baked.
    let rows = Vec::leak(vec![unsafe {
        Row::game("arena", game, Vec::leak(shaders))
    }]);
    Canvas::open(rows, "arena", Arc::new(|| ())).unwrap()
}

fn starter() -> Canvas {
    starter_with(exact_game_starter_2d::hosted_world)
}

fn starter_with(hosted: fn(&str, Option<&[u8]>) -> Result<HostedWorld, Refusal>) -> Canvas {
    starter_as(Game {
        hosted,
        hosted_with_assets: None,
        assets: None,
        #[cfg(feature = "models")]
        places: None,
    })
}

fn starter_as(game: Game) -> Canvas {
    use exact_game_starter_2d::{hosted_world_for, TheGame};
    canvas(
        game,
        BakeSpec {
            name: "starter",
            renderer: RendererKind::Standard,
            producers: <TheGame as WebGame>::producers,
            make_world: |caps, eager| hosted_world_for(None, caps, eager),
            view: VIEW,
            frames: 4,
            period_ns: PERIOD,
            probes: &[],
            compute_shaders: None,
            render_shaders: None,
        },
    )
}

/// The starter with a wheel that sends its marker.
fn wheeled(_: &str, bundle: Option<&[u8]>) -> Result<HostedWorld, Refusal> {
    bound(bundle, &[("right", "WheelDown")])
}

/// The starter with more controls, whose record is the stop that its marker goes to.
fn bound(bundle: Option<&[u8]>, controls: &[(&str, &str)]) -> Result<HostedWorld, Refusal> {
    use exact_game_core::{data, Player};
    use exact_game_session::{Origin, Renderer, Session};
    use exact_game_starter_2d::{bindings, Args, Marker, TheGame, IDENTITY, SEED};
    let mut session = Session::new(0, 0);
    session.record_shader_selections().map_err(Refusal)?;
    let args = data::encode(&Args::default());
    let producers = <TheGame as WebGame>::producers;
    let start = Origin::of::<TheGame>(IDENTITY, args, SEED, producers);
    let renderer = |generation, lifetime| Renderer::new(Default::default(), generation, lifetime);
    session.make_with(|| Ok(start), renderer).unwrap();
    let mut keys = bindings();
    for (action, control) in controls {
        keys.bind_action(Player(0), action, control).unwrap();
    }
    session.devices(keys).unwrap();
    let world = HostedWorld::new(session, bundle.map(<[u8]>::to_vec))?;
    Ok(world.with_record(|sim| {
        let mut markers = sim.world().query::<&Marker>();
        let target = markers.iter().next().map(|(_, marker)| marker.target);
        target.map(|target| target.to_string())
    }))
}

fn arena() -> Canvas {
    use chronobounce::{hosted_world, hosted_world_with_assets};
    arena_with(Game {
        hosted: hosted_world,
        hosted_with_assets: Some(hosted_world_with_assets),
        assets: None,
        #[cfg(feature = "models")]
        places: None,
    })
}

/// The arena with an overlay made to be finished in several submissions.
fn whole(_: &str, bundle: Option<&[u8]>) -> Result<HostedWorld, Refusal> {
    let world = chronobounce::hosted_world("{}", bundle)?;
    Ok(world.with_frame_overlay(chronobounce::ChronoOverlay::for_readback()))
}

fn arena_with(game: Game) -> Canvas {
    use chronobounce::{hosted_with_bundle_for, Args};
    canvas(
        game,
        BakeSpec {
            name: "chronobounce",
            renderer: RendererKind::Standard,
            producers: chronobounce::producers,
            make_world: |caps, eager| hosted_with_bundle_for(Args::default(), None, caps, eager),
            view: VIEW,
            frames: 4,
            period_ns: PERIOD,
            probes: &[],
            compute_shaders: None,
            render_shaders: Some(overlay_shaders),
        },
    )
}

/// A canvas and the time on its window's clock.
struct Window {
    canvas: Canvas,
    at: u64,
    picture: Vec<u8>,
}
impl Window {
    fn new(mut canvas: Canvas) -> Self {
        // A window says so of each canvas before it asks for a frame.
        canvas.show(true).unwrap();
        Self {
            canvas,
            at: 0,
            picture: Vec::new(),
        }
    }
    fn frame(&mut self) -> Again {
        self.at += PERIOD;
        // A window knows no period before its first picture.
        let period = if self.canvas.copies == 0 { 0 } else { PERIOD };
        let (picture, again) = self.canvas.frame(SIZE, 1.0, self.at, period).unwrap();
        if let Some(picture) = picture {
            self.picture = picture.to_vec();
        }
        again
    }
    /// Draws until the game rests and answers how many pictures that took.
    fn rest(&mut self) -> u64 {
        let before = self.canvas.copies;
        for _ in 0..240 {
            if self.frame() == Again::Rest {
                return self.canvas.copies - before;
            }
        }
        panic!("the game does not rest");
    }
    fn record(&mut self) -> String {
        self.canvas.take_record().unwrap()
    }
    /// Where the marker of the starter is: the mean column of its orange pixels.
    fn marker(&self) -> f32 {
        let pixels = self.picture.as_chunks::<4>().0.iter().enumerate();
        let orange = pixels.filter(|(_, p)| p[0] > 230 && (80..140).contains(&p[1]) && p[2] < 100);
        let columns: Vec<_> = orange.map(|(i, _)| i % SIZE[0] as usize).collect();
        assert!(columns.len() > 20, "{} orange pixels", columns.len());
        columns.iter().sum::<usize>() as f32 / columns.len() as f32
    }
}

#[test]
#[ignore = "requires SPIRV-Tools 2025.1 and a Vulkan device"]
fn a_game_draws_hears_its_page_and_answers() {
    let mut window = Window::new(starter());
    window.rest();
    assert_eq!(window.record(), r#"{"at":0}"#);
    let centre = window.marker();

    window.canvas.post(window.at, "right").unwrap();
    assert!(window.rest() > 0);
    assert_eq!(window.record(), r#"{"at":4}"#);
    assert!(window.marker() > centre);

    // A game at rest draws nothing, and one word that it does not know does not end it.
    assert_eq!(window.rest(), 0);
    window.canvas.post(window.at, "up").unwrap();
    window.canvas.post(window.at, "left").unwrap();
    window.rest();
    assert_eq!(window.record(), r#"{"at":0}"#);
    assert_eq!(window.marker(), centre);
}

#[test]
#[ignore = "requires SPIRV-Tools 2025.1 and a Vulkan device"]
fn a_held_key_goes_on_until_the_focus_leaves() {
    let mut window = Window::new(starter());
    window.rest();
    let key = |window: &mut Window, down| {
        let key = Input::Key(Key::new("ArrowRight", down));
        window.canvas.input(window.at, key).unwrap();
    };
    key(&mut window, true);
    for _ in 0..10 {
        // The window repeats the press of a key that stays down.
        key(&mut window, true);
        assert_ne!(window.frame(), Again::Rest);
    }
    window.canvas.input(window.at, Input::Focus(false)).unwrap();
    window.rest();
    let at = window.record();
    window.canvas.input(window.at, Input::Focus(true)).unwrap();
    key(&mut window, false);
    window.rest();
    assert!(window.canvas.take_record().is_none_or(|now| now == at));
    key(&mut window, true);
    key(&mut window, false);
    window.rest();
    assert_ne!(window.record(), at);
}

/// The wheel goes to the canvas below the pointer, which need not have the focus.
#[test]
#[ignore = "requires SPIRV-Tools 2025.1 and a Vulkan device"]
fn a_wheel_reaches_a_game_that_binds_it() {
    let mut window = Window::new(starter_with(wheeled));
    let turn = |window: &mut Window, points| {
        let wheel = Input::Wheel(Wheel {
            at: [20.0; 2],
            delta: [0.0, points],
            precise: false,
            phase: None,
            modifiers: Modifiers::default(),
            momentum: false,
        });
        window.canvas.input(window.at, wheel).unwrap();
        window.rest();
        window.record()
    };
    window.rest();
    assert_eq!(window.record(), "0");
    assert_eq!(turn(&mut window, 16.0), "4");
    window.canvas.input(window.at, Input::Focus(false)).unwrap();
    assert_eq!(turn(&mut window, 16.0), "8");
}

/// The starter with its marker on the buttons of a mouse.
fn clicked(_: &str, bundle: Option<&[u8]>) -> Result<HostedWorld, Refusal> {
    let buttons = [
        ("left", "MouseLeft"),
        ("right", "MouseRight"),
        ("left", "MouseBack"),
        ("right", "MouseForward"),
    ];
    bound(bundle, &buttons)
}

#[test]
#[ignore = "requires SPIRV-Tools 2025.1 and a Vulkan device"]
fn a_mouse_wakes_a_game_only_with_a_button_that_games_have() {
    let mut window = Window::new(starter_with(clicked));
    window.rest();
    assert_eq!(window.record(), "0");
    let send = |window: &mut Window, phase, button| {
        let mut pointer = Pointer::new(phase, [20.0; 2]);
        pointer.kind = PointerKind::Mouse;
        pointer.button = button;
        let input = Input::Pointer(pointer);
        window.canvas.input(window.at, input).unwrap();
        window.frame()
    };
    assert_eq!(send(&mut window, Phase::Hover, 0), Again::Rest);
    assert_eq!(send(&mut window, Phase::Down, 5), Again::Rest);
    assert_eq!(send(&mut window, Phase::Up, 5), Again::Rest);
    // The forward button and the right one go right, and the back button goes left.
    for (button, at) in [(2, "4"), (4, "8"), (3, "4")] {
        assert_ne!(send(&mut window, Phase::Down, button), Again::Rest);
        send(&mut window, Phase::Up, button);
        window.rest();
        assert_eq!(window.record(), at);
    }
}

/// A window whose games keep their saves in `folder`.
fn kept(folder: &std::path::Path) -> Window {
    let mut canvas = starter();
    canvas.folder(folder).unwrap();
    Window::new(canvas)
}

#[test]
#[ignore = "requires SPIRV-Tools 2025.1 and a Vulkan device"]
fn a_game_goes_on_from_its_save() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("games");
    let go = |window: &mut Window| {
        window.rest();
        window.canvas.post(window.at, "right").unwrap();
        window.rest();
        window.record()
    };
    let mut first = kept(&folder);
    assert_eq!(go(&mut first), r#"{"at":4}"#);
    // A second canvas of the game plays from its start and leaves the save alone.
    let mut second = kept(&folder);
    assert_eq!(go(&mut second), r#"{"at":4}"#);
    assert_eq!(go(&mut second), r#"{"at":8}"#);
    drop(second);
    drop(first);

    // A message that no step has taken yet is in the save too.
    let mut window = kept(&folder);
    window.rest();
    assert_eq!(window.record(), r#"{"at":4}"#);
    window.canvas.post(window.at, "right").unwrap();
    drop(window);

    let save = folder.join("arena.save");
    let mut window = kept(&folder);
    window.rest();
    assert_eq!(window.record(), r#"{"at":8}"#);
    // A window behind another, and a hidden canvas, have saved what came before.
    for leave in [Input::Focus(false), Input::Focus(true)] {
        let before = std::fs::read(&save).unwrap();
        go(&mut window);
        if matches!(leave, Input::Focus(true)) {
            window.canvas.show(false).unwrap();
        } else {
            window.canvas.input(window.at, leave).unwrap();
        }
        assert_ne!(std::fs::read(&save).unwrap(), before);
    }
    drop(window);

    // A save that the game cannot read stays beside the new one.
    std::fs::write(&save, b"damaged").unwrap();
    let mut window = kept(&folder);
    window.rest();
    assert_eq!(window.record(), r#"{"at":0}"#);
    drop(window);
    assert_eq!(
        std::fs::read(folder.join("arena.aside")).unwrap(),
        b"damaged"
    );
    assert_ne!(std::fs::read(&save).unwrap(), b"damaged");
}

/// The starter, which opens only with the assets that the build baked for it.
fn with_art(
    _: &str,
    bundle: Option<&[u8]>,
    assets: Option<&[u8]>,
    _: exact_gpu_device::Capabilities,
) -> Result<HostedWorld, Refusal> {
    assert_eq!(assets, Some(&b"art"[..]));
    exact_game_starter_2d::hosted_world("{}", bundle)
}

#[test]
#[ignore = "requires SPIRV-Tools 2025.1 and a Vulkan device"]
fn a_game_gets_its_baked_assets() {
    let game = Game {
        hosted: |_, _| panic!("the game has assets"),
        hosted_with_assets: Some(with_art),
        assets: Some(b"art"),
        #[cfg(feature = "models")]
        places: None,
    };
    let mut window = Window::new(starter_as(game));
    assert!(window.rest() > 0);
}

#[test]
#[ignore = "requires SPIRV-Tools 2025.1 and a Vulkan device"]
fn a_hidden_game_stands_still() {
    let mut window = Window::new(starter());
    window.rest();
    let key = Input::Key(Key::new("ArrowRight", true));
    window.canvas.input(window.at, key).unwrap();
    window.frame();
    window.frame();
    window.canvas.show(false).unwrap();
    let pictures = window.canvas.copies;
    for _ in 0..10 {
        window.frame();
    }
    assert_eq!(window.canvas.copies, pictures);
    window.canvas.show(true).unwrap();
    window.rest();
    let shown = window.record();
    let at: i32 = shown[6..shown.len() - 1].parse().unwrap();
    assert!((4..=16).contains(&at), "the hidden game went on to {at}");
}

#[test]
#[ignore = "requires SPIRV-Tools 2025.1 and a Vulkan device"]
fn an_overlay_with_text_is_whole_in_the_picture() {
    let mut window = Window::new(arena());
    for _ in 0..8 {
        window.frame();
    }
    let record = window.record();
    assert!(record.contains(r#""shotsLeft":5"#), "{record}");
    let first = window.picture.clone();
    let bright = first
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[0] > 200 && p[1] > 200);
    assert!(bright.count() > 50);

    window.canvas.post(window.at, "aim_right").unwrap();
    window.canvas.post(window.at, "fire").unwrap();
    for _ in 0..4 {
        window.frame();
    }
    let record = window.record();
    assert!(record.contains(r#""shotsLeft":4"#), "{record}");
    assert_ne!(window.picture, first);
    let press = Pointer::new(Phase::Down, [20.0, 20.0]);
    window
        .canvas
        .input(window.at, Input::Pointer(press))
        .unwrap();
    window.frame();
}

#[test]
#[ignore = "requires SPIRV-Tools 2025.1 and a Vulkan device"]
fn an_overlay_of_several_submissions_is_whole_in_the_picture() {
    for size in [[530, 784], [1280, 720]] {
        let expected = Game {
            hosted: whole,
            hosted_with_assets: None,
            assets: None,
            #[cfg(feature = "models")]
            places: None,
        };
        let [drawn, expected] = [arena(), arena_with(expected)].map(|mut canvas| {
            canvas.show(true).unwrap();
            let mut pictures = Vec::new();
            for frame in 1..=4 {
                let (picture, _) = canvas.frame(size, 1.0, frame * PERIOD, PERIOD).unwrap();
                pictures.extend(picture.map(<[u8]>::to_vec));
            }
            pictures
        });
        assert_eq!(drawn.len(), expected.len());
        for (frame, (drawn, expected)) in drawn.iter().zip(&expected).enumerate() {
            let differs = drawn.iter().zip(expected).filter(|(a, b)| a != b).count();
            assert_eq!(differs, 0, "bytes of frame {frame} at {size:?}");
        }
    }
}
