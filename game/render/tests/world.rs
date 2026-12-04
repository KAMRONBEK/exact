#![cfg(not(target_arch = "wasm32"))]
#[path = "fixture/device.rs"]
mod test_device;
#[path = "fixture/mod.rs"]
mod test_game;
use crate::test_game::Fixture;
use exact_game::{Actions, Camera, Data, Game, Input, Material, Mesh, Transform, Vec3, World};
use exact_game_render::WorldSurface;
use exact_gpu::{
    fixture::{self, Pixels},
    Frame, Gpu, InputEvent, Surface, Value,
};

#[path = "fixture/model.rs"]
mod skin_fixture;
#[path = "visibility/mod.rs"]
mod visibility_tests;

fn gpu() -> Option<Gpu> {
    crate::test_device::device_or_skip(exact_gpu::fixture::device())
}
fn frame(now_ms: f64) -> Frame {
    Frame {
        width: 640.,
        height: 360.,
        scale: 1.,
        now_ms,
        seekable: true,
        period_ms: 0.0,
        children_generation: 0,
        shader_generation: 0,
        headroom: 1.0,
    }
}
fn render<G: Game>(gpu: &Gpu, surface: &mut WorldSurface<G>, now: f64, name: &str) -> Pixels {
    let (pixels, _) = fixture::render(gpu, surface, &frame(now)).unwrap();
    assert!(surface.error().is_none(), "{:?}", surface.error());
    pixels.save(name);
    pixels
}
fn key(surface: &mut dyn Surface, code: &str, down: bool, at_ms: f64) {
    surface.input(&InputEvent::Key {
        code: code.into(),
        key: String::new(),
        down,
        repeat: false,
        at_ms,
    });
}
#[derive(Default, Data, Debug)]
struct Rect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}
#[derive(Default, Data)]
struct LayoutEntity {
    screen: Rect,
}
#[derive(Default, Data)]
struct Layout {
    entity: LayoutEntity,
}
fn bounds(surface: &mut dyn Surface, entity: &str) -> Rect {
    let reply = surface
        .agent(&format!(
            r#"{{"op":"layout","entity":"{entity}","width":640,"height":360}}"#
        ))
        .unwrap();
    exact_game::json::from_str::<Layout>(&reply)
        .unwrap()
        .entity
        .screen
}
fn patch<'a>(image: &'a Pixels, rect: &Rect) -> impl Iterator<Item = (u32, u32, [u8; 4])> + 'a {
    let x0 = (rect.x.floor() as i32).clamp(0, image.width as i32) as u32;
    let y0 = (rect.y.floor() as i32).clamp(0, image.height as i32) as u32;
    let x1 = ((rect.x + rect.w).ceil() as i32).clamp(0, image.width as i32) as u32;
    let y1 = ((rect.y + rect.h).ceil() as i32).clamp(0, image.height as i32) as u32;
    (y0..y1).flat_map(move |y| (x0..x1).map(move |x| (x, y, image.at(x, y))))
}
fn orange(p: [u8; 4]) -> bool {
    p[0] as i32 - p[1] as i32 > 15 && p[1] as i32 - p[2] as i32 > 15
}
fn orange_y(image: &Pixels, rect: &Rect) -> f64 {
    let mut total = 0.;
    let mut count = 0;
    for (_, y, p) in patch(image, rect).filter(|(_, _, p)| orange(*p)) {
        total += y as f64;
        count += 1;
        let _ = p;
    }
    assert!(count > 30, "no capsule pixels in {rect:?}");
    total / count as f64
}
fn luminance(image: &Pixels, rect: &Rect) -> f64 {
    let mut total = 0.;
    let mut count = 0;
    for (_, _, p) in patch(image, rect) {
        total += 0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64;
        count += 1;
    }
    assert!(count > 0);
    total / count as f64
}
#[test]
fn fixture_surface_agent_pixels_and_beacon() {
    let Some(gpu) = gpu() else {
        return;
    };
    let mut surface = WorldSurface::<Fixture>::default();
    surface
        .bind(
            &[Value::Number(7.), Value::Bool(false), Value::Bool(false)],
            None,
        )
        .unwrap();
    assert!(surface.wants_input());
    assert!(surface.published().unwrap().contains(r#""beacons":0"#));
    assert!(surface.published().is_none());
    assert!(surface.messages().is_empty());
    let first = render(&gpu, &mut surface, 0., "world-fixture-0");
    let rect = bounds(&mut surface, "player");
    let y = orange_y(&first, &rect);
    assert!((rect.y as f64..(rect.y + rect.h) as f64).contains(&y));
    let plane = first.at((rect.x - 8.).max(0.) as u32, (rect.y + rect.h * 0.6) as u32);
    assert!(!orange(plane), "plane probe accidentally hits the capsule");
    assert!(first.count(|p| p[0] > 20 || p[1] > 20 || p[2] > 20) > 200_000);
    render(&gpu, &mut surface, 350., "world-fixture-350");
    key(&mut surface, "KeyW", true, 350.);
    // 1.35 s of W under Move's acceleration and braking stops about 1.3 m short of the
    // beacon at z = -6.5: in range, and not hiding it behind the capsule.
    render(&gpu, &mut surface, 1700., "world-fixture-walk");
    key(&mut surface, "KeyW", false, 1700.);
    let before = render(&gpu, &mut surface, 2150., "world-beacon-before");
    let rect = bounds(&mut surface, "beacon-1");
    key(&mut surface, "KeyE", true, 2150.);
    key(&mut surface, "KeyE", false, 2180.);
    let after = render(&gpu, &mut surface, 2850., "world-beacon-after");
    let before_luma = luminance(&before, &rect);
    let after_luma = luminance(&after, &bounds(&mut surface, "beacon-1"));
    eprintln!("beacon patch luminance {before_luma:.2} -> {after_luma:.2}");
    assert!(after_luma > before_luma + 8.);
    surface
        .bind(
            &[Value::Number(7.), Value::Bool(true), Value::Bool(false)],
            None,
        )
        .unwrap();
    let (_, wants) = fixture::render(&gpu, &mut surface, &frame(2810.)).unwrap();
    assert!(
        !wants,
        "a paused unchanged world should stop requesting frames"
    );
    let state = surface.agent(r#"{"op":"state"}"#).unwrap();
    assert!(state.contains(r#""wallClock":true"#));
    assert!(state.contains(r#""frameMs":{"p50":null"#));
    assert!(surface.published().unwrap().contains(r#""beacons":1"#));
}
// Fixture follows the capsule exactly. Freeze ONLY its camera in this fixture so
// screen-space movement proves the input → simulation → slot upload path.
struct FixedCameraFixture;
impl Game for FixedCameraFixture {
    const ID: &'static str = "fixed-camera-fixture";
    type Args = <Fixture as Game>::Args;
    fn setup(w: &mut World, a: &Self::Args) {
        Fixture::setup(w, a)
    }

    fn actions() -> Actions {
        Fixture::actions()
    }
    fn tick(w: &mut World, i: &Input, args: &Self::Args) {
        Fixture::tick(w, i, args);
        let e = w.named("camera").unwrap();
        *w.get_mut::<Transform>(e).unwrap() =
            Transform::at(0., 5.9, 8.).looking_at(Vec3::new(0., 0.9, 0.), Vec3::Y);
    }
}
#[test]
fn holding_w_moves_capsule_pixels_up_screen() {
    let Some(gpu) = gpu() else {
        return;
    };
    let mut s = WorldSurface::<FixedCameraFixture>::default();
    s.bind(
        &[Value::Number(7.), Value::Bool(false), Value::Bool(false)],
        None,
    )
    .unwrap();
    let before = render(&gpu, &mut s, 0., "world-player-before");
    let by = orange_y(&before, &bounds(&mut s, "player"));
    key(&mut s, "KeyW", true, 0.);
    let after = render(&gpu, &mut s, 1000., "world-player-after");
    let ay = orange_y(&after, &bounds(&mut s, "player"));
    eprintln!("capsule pixel centroid y {by:.2} -> {ay:.2}");
    assert!(ay + 25. < by);
}
struct Stop;
impl Game for Stop {
    type Args = ();
    const ID: &'static str = "stop-pixel-proof";
    fn setup(w: &mut World, _: &Self::Args) {
        w.spawn((
            Transform::default(),
            Mesh::cube(1.0),
            Material::rgb(0.8, 0.2, 0.1),
        ));
        w.spawn((Transform::at(0., 0., 8.), Camera::default()));
    }
    fn tick(w: &mut World, _: &Input, _: &Self::Args) {
        if w.tick() == 0 {
            for (_, (_, t)) in w.query::<(&Mesh, &mut Transform)>().iter() {
                t.position.x += 2.;
            }
        }
    }
}
#[test]
fn stopped_pixels_identical_across_alphas_and_agent_seeks_feed_history() {
    let Some(gpu) = gpu() else {
        return;
    };
    let mut s = WorldSurface::<Stop>::default();
    s.bind(&[], None).unwrap();
    let initial = render(&gpu, &mut s, 0., "world-stop-initial");
    render(&gpu, &mut s, 17., "world-stop-moving");
    render(&gpu, &mut s, 34., "world-stop-still-one");
    let settled = render(&gpu, &mut s, 51., "world-stop-still-two");
    assert_ne!(initial.data, settled.data);
    for now in [52., 57., 63., 65.] {
        assert_eq!(
            settled.data,
            render(&gpu, &mut s, now, "world-stop-alpha").data
        );
    }
    let mut via_agent = WorldSurface::<FixedCameraFixture>::default();
    via_agent
        .bind(
            &[Value::Number(7.), Value::Bool(false), Value::Bool(false)],
            None,
        )
        .unwrap();
    let mut via_frame = WorldSurface::<FixedCameraFixture>::default();
    via_frame
        .bind(
            &[Value::Number(7.), Value::Bool(false), Value::Bool(false)],
            None,
        )
        .unwrap();
    render(&gpu, &mut via_agent, 0., "world-agent-start");
    render(&gpu, &mut via_frame, 0., "world-frame-start");
    key(&mut via_agent, "KeyW", true, 0.);
    key(&mut via_frame, "KeyW", true, 0.);
    via_agent.agent(r#"{"op":"clock","now":1005}"#).unwrap();
    assert_eq!(
        render(&gpu, &mut via_agent, 1005., "world-agent-seek").data,
        render(&gpu, &mut via_frame, 1005., "world-frame-seek").data
    );
}
#[test]
fn bind_refusal_pause_messages_and_perf_do_not_need_a_device() {
    let mut surface = WorldSurface::<Fixture>::default();
    assert!(surface
        .bind(&[Value::Bool(false)], None)
        .unwrap_err()
        .0
        .contains("seed"));
    assert!(surface.sim().is_none());
    surface.bind(&[], None).unwrap();
    assert_eq!(
        surface.sim().unwrap().save().unwrap(),
        exact_game::Sim::<Fixture>::new(Default::default())
            .unwrap()
            .save()
            .unwrap()
    );
    surface
        .bind(
            &[Value::Number(7.), Value::Bool(false), Value::Bool(false)],
            None,
        )
        .unwrap();
    let hash = surface.sim().unwrap().world().hash();
    let state = surface.agent(r#"{"op":"state"}"#).unwrap();
    assert!(state.contains("perf"));
    assert!(state.contains(r#""armed":false"#));
    assert!(state.contains(r#""frameMs":{"p50":null"#));
    assert_eq!(hash, surface.sim().unwrap().world().hash());
    assert!(!surface
        .agent(r#"{"op":"state","entity":"player"}"#)
        .unwrap()
        .contains("perf"));
    assert!(!surface
        .agent(r#"{"op":"tree","summary":true}"#)
        .unwrap()
        .contains("perf"));
    let gen = surface.sim().unwrap().generation();
    surface
        .bind(
            &[Value::Number(8.), Value::Bool(true), Value::Bool(false)],
            None,
        )
        .unwrap();
    assert_ne!(gen, surface.sim().unwrap().generation());
    surface.agent(r#"{"op":"clock","now":0}"#);
    surface.agent(r#"{"op":"clock","now":1000}"#);
    assert_eq!(surface.sim().unwrap().world().tick(), 0);
}

struct SpringLight;
impl Game for SpringLight {
    const ID: &'static str = "spring-illuminates-geometry";
    type Args = ();
    fn setup(w: &mut World, _: &()) {
        use exact_game::{DirectionalLight, Environment, Lit, PointLight, Spring};
        w.spawn((Transform::at(0., 0., 5.), Camera::default()));
        w.spawn((
            Transform::default(),
            Mesh::cube(2.),
            Material::rgb(0.7, 0.7, 0.7),
        ));
        // The light has no mesh or emissive material: only reflected geometry can change.
        w.spawn_named(
            "lamp",
            (
                Transform::at(0., 1., 3.),
                PointLight {
                    intensity: 80. / exact_game_render::PHOTOMETRIC_SCALE,
                    range: 10.,
                    ..Default::default()
                },
                Lit(Spring::new(0.)),
            ),
        );
        w.spawn((
            Transform::default(),
            DirectionalLight {
                illuminance: 0.,
                ..Default::default()
            },
        ));
        w.insert_resource(Environment {
            ambient: 0.,
            bloom: None,
            fog: None,
            background: Some([0.; 3].into()),
            ..Default::default()
        });
    }
    fn tick(w: &mut World, _: &Input, _: &()) {
        if w.tick() == 0 {
            w.require_mut::<exact_game::Lit>("lamp")
                .to(w.tick_end(), 1.);
        }
    }
}
#[test]
fn saved_spring_light_changes_reflected_geometry_on_gpu() {
    let Some(gpu) = gpu() else { return };
    let mut s = WorldSurface::<SpringLight>::default();
    s.bind(&[], None).unwrap();
    let dark = render(&gpu, &mut s, 0., "spring-light-dark");
    let midway = render(&gpu, &mut s, 100., "spring-light-midway");
    let bright = render(&gpu, &mut s, 2000., "spring-light-rest");
    let rect = Rect {
        x: 280.,
        y: 140.,
        w: 80.,
        h: 80.,
    };
    let values = [
        luminance(&dark, &rect),
        luminance(&midway, &rect),
        luminance(&bright, &rect),
    ];
    eprintln!("spring light, non-emissive cube luminance: {values:?}");
    assert!(values[1] > values[0] + 5.);
    assert!(values[2] > values[1] + 5.);
    let bytes = s.sim().unwrap().save().unwrap();
    s.restore(&bytes, exact_gpu::Restore::Open).unwrap();
    assert_eq!(
        bright.data,
        render(&gpu, &mut s, 0., "spring-light-restored").data
    );
}

#[derive(Default, exact_game::Args)]
struct ViewmodelArgs {
    marked: bool,
}
struct Viewmodel;
impl Game for Viewmodel {
    const ID: &'static str = "viewmodel-layer";
    type Args = ViewmodelArgs;
    fn setup(w: &mut World, args: &ViewmodelArgs) {
        w.insert_resource(exact_game::Environment {
            bloom: None,
            fog: None,
            background: Some([0.; 3].into()),
            ..Default::default()
        });
        let camera = w.spawn((Transform::at(0., 1.6, 0.), Camera::default()));
        // A wall 0.3 m ahead; the weapon reaches 0.45 m past it.
        w.spawn((
            Transform {
                position: Vec3::new(0., 1.6, -0.35),
                scale: Vec3::new(4., 4., 0.1),
                ..Default::default()
            },
            Mesh::cube(1.),
            Material::rgb(0.5, 0.5, 0.5),
        ));
        let weapon = w.spawn((
            Transform::at(0.1, -0.1, -0.5),
            Mesh::cube(0.2),
            Material::rgb(1., 0., 0.),
            exact_game::Parent(camera),
        ));
        if args.marked {
            w.insert(weapon, exact_game::ViewModel);
        }
    }
    fn tick(_: &mut World, _: &Input, _: &ViewmodelArgs) {}
}
#[test]
fn a_viewmodel_draws_in_front_of_the_wall_it_reaches_into() {
    let Some(gpu) = gpu() else { return };
    let red = |marked: bool| {
        let mut s = WorldSurface::<Viewmodel>::default();
        s.bind(&[Value::Bool(marked)], None).unwrap();
        let name = if marked {
            "viewmodel-marked"
        } else {
            "viewmodel-plain"
        };
        let image = render(&gpu, &mut s, 0., name);
        image.count(|p| u16::from(p[0]) > 2 * u16::from(p[1]).max(20))
    };
    let (plain, marked) = (red(false), red(true));
    eprintln!("red weapon pixels without and with ViewModel: {plain} {marked}");
    assert_eq!(plain, 0, "the wall hides an ordinary child");
    assert!(marked > 1000, "{marked}");
}

#[derive(Default, exact_game::Args)]
struct OcclusionArgs {
    on: bool,
    weapon: bool,
    quality: u32,
}
struct Occlusion;
impl Game for Occlusion {
    const ID: &'static str = "ambient-occlusion";
    type Args = OcclusionArgs;
    fn setup(w: &mut World, args: &OcclusionArgs) {
        w.insert_resource(exact_game::Environment {
            bloom: None,
            fog: None,
            ..Default::default()
        });
        if args.on {
            w.insert_resource(exact_game::AmbientOcclusion {
                quality: [
                    exact_game::AoQuality::Medium,
                    exact_game::AoQuality::Low,
                    exact_game::AoQuality::High,
                ][args.quality as usize],
                ..Default::default()
            });
        }
        w.spawn((
            Transform::at(0., 2.5, 3.).looking_at(Vec3::new(0., 0.3, 0.), Vec3::Y),
            Camera::default(),
        ));
        w.spawn((
            Transform::default(),
            Mesh::plane(20., 20.),
            Material::rgb(0.7, 0.7, 0.7),
        ));
        w.spawn((
            Transform::at(0., 0.5, 0.),
            Mesh::cube(1.),
            Material::rgb(0.7, 0.7, 0.7),
        ));
        if args.weapon {
            // Lower right, over open floor, in the viewmodel layer.
            let camera = w.query::<&Camera>().iter().next().unwrap().0;
            w.spawn((
                Transform::at(0.25, -0.18, -0.6),
                Mesh::cube(0.12),
                Material::rgb(0.9, 0.1, 0.1),
                exact_game::Parent(camera),
                exact_game::ViewModel,
            ));
        }
    }
    fn tick(_: &mut World, _: &Input, _: &OcclusionArgs) {}
}
#[test]
fn ambient_occlusion_darkens_contacts_and_is_off_by_default() {
    let Some(gpu) = gpu() else { return };
    let image = |on: bool| {
        let mut s = WorldSurface::<Occlusion>::default();
        s.bind(&[Value::Bool(on)], None).unwrap();
        render(
            &gpu,
            &mut s,
            0.,
            if on { "occlusion-on" } else { "occlusion-off" },
        )
    };
    let (off, on) = (image(false), image(true));
    let lum = |p: [u8; 4]| u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2]);
    // Find the floor's darkening right under the cube's front edge, and none far away.
    let (mut darkest, mut far) = (0i64, 0i64);
    for x in 200..440 {
        for y in 200..300 {
            darkest = darkest.max(i64::from(lum(off.at(x, y))) - i64::from(lum(on.at(x, y))));
        }
        far = far.max((i64::from(lum(off.at(x, 350))) - i64::from(lum(on.at(x, 350)))).abs());
    }
    eprintln!("occlusion: largest contact darkening {darkest}, far floor change {far}");
    assert!(darkest > 30, "{darkest}");
    assert!(far <= 3, "{far}");
}

#[test]
fn ambient_occlusion_skips_the_viewmodel_layer_and_leaves_no_halo() {
    let Some(gpu) = gpu() else { return };
    let image = |on: bool| {
        let mut s = WorldSurface::<Occlusion>::default();
        s.bind(&[Value::Bool(on), Value::Bool(true)], None).unwrap();
        let name = if on {
            "occlusion-weapon-on"
        } else {
            "occlusion-weapon-off"
        };
        render(&gpu, &mut s, 0., name)
    };
    let (off, on) = (image(false), image(true));
    let lum = |p: [u8; 4]| i64::from(p[0]) + i64::from(p[1]) + i64::from(p[2]);
    let weapon = |p: [u8; 4]| u16::from(p[0]) > 2 * u16::from(p[1]).max(20);
    let (mut weapon_change, mut halo) = (0, 0);
    let mut weapon_pixels = 0;
    // The lower right quarter holds the weapon over open floor.
    for y in 200..360 {
        for x in 400..640 {
            let change = (lum(off.at(x, y)) - lum(on.at(x, y))).abs();
            if weapon(off.at(x, y)) {
                weapon_pixels += 1;
                weapon_change = weapon_change.max(change);
            } else {
                halo = halo.max(change);
            }
        }
    }
    eprintln!(
        "viewmodel: {weapon_pixels} weapon pixels, change {weapon_change}; floor change {halo}"
    );
    assert!(weapon_pixels > 500, "{weapon_pixels}");
    assert_eq!(weapon_change, 0);
    assert!(halo <= 6, "a dark ring around the weapon: {halo}");
}

#[test]
fn every_ambient_occlusion_quality_darkens_the_same_contacts() {
    let Some(gpu) = gpu() else { return };
    let image = |on: bool, quality: u32| {
        let mut s = WorldSurface::<Occlusion>::default();
        let args = [
            Value::Bool(on),
            Value::Bool(false),
            Value::Number(f64::from(quality)),
        ];
        s.bind(&args, None).unwrap();
        render(&gpu, &mut s, 0., &format!("occlusion-quality-{quality}"))
    };
    let off = image(false, 0);
    let lum = |p: [u8; 4]| i64::from(p[0]) + i64::from(p[1]) + i64::from(p[2]);
    let darkening = |on: &Pixels| -> i64 {
        (200..440)
            .flat_map(|x| (200..300).map(move |y| (x, y)))
            .map(|(x, y)| (lum(off.at(x, y)) - lum(on.at(x, y))).max(0))
            .sum()
    };
    let dark = [1, 0, 2].map(|q| darkening(&image(true, q)));
    eprintln!("contact darkening low, medium, high: {dark:?}");
    assert!(dark.iter().all(|&d| d > 10_000), "{dark:?}");
    let (lo, hi) = (*dark.iter().min().unwrap(), *dark.iter().max().unwrap());
    assert!(lo * 2 > hi, "qualities agree within 2x: {dark:?}");
}

#[test]
fn viewmodel_projection_keeps_clustered_lights_and_depth_prepass_consistent() {
    let Some(gpu) = gpu() else { return };
    #[derive(Default, exact_game::Args)]
    struct VmArgs {
        world_fov: f32,
        lit: bool,
    }
    struct VmScene;
    impl Game for VmScene {
        const ID: &'static str = "vm-lights-prepass";
        const DEPTH_PREPASS: bool = true;
        type Args = VmArgs;
        fn samples(_: &VmArgs) -> exact_game::SceneSamples {
            exact_game::SceneSamples::One
        }
        fn setup(w: &mut World, a: &VmArgs) {
            w.insert_resource(exact_game::Environment {
                zenith: [0.0, 0.0, 0.0],
                horizon: [0.0, 0.0, 0.0],
                ground: [0.0, 0.0, 0.0],
                ambient: 0.0,
                ..Default::default()
            });
            w.spawn_named(
                "camera",
                (
                    Transform::default(),
                    Camera {
                        fov_y_degrees: a.world_fov,
                        viewmodel_fov_y_degrees: Some(70.0),
                        near: 0.05,
                        far: 50.0,
                        ..Camera::default()
                    },
                ),
            );
            // Off-axis viewmodel cube: outside a 30 deg world frustum, well inside 70 deg viewmodel frustum.
            w.spawn_named(
                "held",
                (
                    Transform::at(0.42, 0.0, -1.0),
                    Mesh::cube(0.22),
                    Material::rgb(0.9, 0.9, 0.9),
                    exact_game::ViewModel,
                ),
            );
            if a.lit {
                w.spawn_named(
                    "torch",
                    (
                        Transform::at(0.42, 0.0, -0.82),
                        exact_game::PointLight {
                            color: [1.0, 0.9, 0.6],
                            intensity: 20.0,
                            range: 0.45,
                            ..Default::default()
                        },
                    ),
                );
            }
        }
        fn tick(_: &mut World, _: &Input, _: &VmArgs) {}
    }

    let shoot = |world_fov: f32, lit: bool, name: &str| {
        let mut s = WorldSurface::<VmScene>::default();
        s.bind(
            &[Value::Number(f64::from(world_fov)), Value::Bool(lit)],
            None,
        )
        .unwrap();
        render(&gpu, &mut s, 0., name)
    };

    // Clustered point light reaches off-axis ViewModel under both narrow (30 deg, outside world frustum)
    // and wide (110 deg, different tile index) world FOVs, AND depth prepass does not clip it.
    for (fov, label) in [(30.0, "vm-light-30"), (110.0, "vm-light-110")] {
        let dark = shoot(fov, false, &format!("{label}-off"));
        let lit = shoot(fov, true, &format!("{label}-on"));
        let lit_pixels = (0..lit.height)
            .flat_map(|y| (0..lit.width).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let p = lit.at(x, y);
                let d = dark.at(x, y);
                u16::from(p[0]) > u16::from(d[0]) + 40
            })
            .count();
        assert!(
            lit_pixels > 500,
            "clustered PointLight must illuminate off-axis ViewModel at world_fov={fov}: got {lit_pixels} lit px"
        );
    }
}
