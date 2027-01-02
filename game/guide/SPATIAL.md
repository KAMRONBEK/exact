<!-- Published on exact.expo.dev. Keep contributor notes, LLPs, and checklists in README.md or issues/. -->

# Spatial physics and pictures

Use these with a game from [Write a game](../GUIDE.md).

- [Build a compound and drive its load](#build-a-compound-and-drive-its-load): several colliders in one body, and a joint.
- [Seal a mesh or hull](#seal-a-mesh-or-hull): check collision geometry and store it in the world.
- [Light a native view](#light-a-native-view): calibrated light rigs and the effects that follow them.
- [Cull static scenery per view](#cull-static-scenery-per-view): draw only what each camera can see.
- [Lower the world resolution and keep the HUD sharp](#lower-the-world-resolution-and-keep-the-hud-sharp): scale the 3D picture alone.
- [Draw a ripple at a world position](#draw-a-ripple-at-a-world-position): a post effect that reads depth.
- [Share one mesh between near and distant views](#share-one-mesh-between-near-and-distant-views): two index ranges in one buffer.
- [Pack static meshes for delivery](#pack-static-meshes-for-delivery): smaller model bakes.
- [Catch a character walking in place](#catch-a-character-walking-in-place): test progress along a route.
- [Layer a gesture over a run](#layer-a-gesture-over-a-run): two clips on one skeleton.
- [Turn a head from game state](#turn-a-head-from-game-state): set joint rotations over a clip.
- [Make a 3D scene look great](#make-a-3d-scene-look-great): lighting presets, shapes and effects.
- [See which surfaces a post effect reaches](#see-which-surfaces-a-post-effect-reaches): paint the affected pixels.
- [Compare several shots from one replay](#compare-several-shots-from-one-replay): grouped captures.
- [Find the closest pass in an animation](#find-the-closest-pass-in-an-animation): clearance between moving parts.
- [Check a boot between ticks](#check-a-boot-between-ticks): sample a joint during a tick.
- [Draw a cable between two animated characters](#draw-a-cable-between-two-animated-characters): follow two joints each frame.
- [Trace both hands through a swing](#trace-both-hands-through-a-swing): sample a few joints at many times.
- [Check the delivered pixels](#check-the-delivered-pixels): assert on a native screenshot.
- [Time GPU passes in a held run](#time-gpu-passes-in-a-held-run): read per-pass durations from a report.
- [Ship a Mac game](#ship-a-mac-game): build a standalone Metal app and zip file.

## Build a compound and drive its load

A body owns one entity per collider. For a deck and a rail, make two `BodyShape` values, offset the rail in the root's frame, and pass both to one `spawn_body`. With `exact_game_physics_3d` imported as `physics`, the placements look like this.

```rust
use exact_game_core::{math::{Pose, Vec3}, Entity, World};
use exact_game_physics_3d::{self as physics, BodyDef, BodyShape, JointDef, Motion, Shape, StepError};

fn rig(w: &mut World, pose: Pose, weight: Entity, length: f32) -> Result<Entity, StepError> {
    let deck = BodyShape::new(Shape::Box { half: Vec3::new(0.82, 0.10, 0.65) });
    let mut rail = BodyShape::new(Shape::Box { half: Vec3::new(0.06, 0.20, 0.65) });
    rail.pose.translation = Vec3::new(0.76, 0.30, 0.);
    let ferry = physics::spawn_body(w, BodyDef::new(Motion::Kinematic, pose), &[deck, rail])?;
    let mut joint = JointDef::distance(ferry, weight, length);
    joint.anchors[0] = rail.pose.translation;
    physics::spawn_joint(w, joint)?;
    Ok(ferry)
}

fn drop_parcel(w: &mut World, pose: Pose) -> Result<Entity, StepError> {
    let mut def = BodyDef::new(Motion::Dynamic, pose);
    def.linear_velocity = -Vec3::Y * 120.;
    def.swept = true;
    physics::spawn_body(w, def, &[BodyShape::new(Shape::Sphere { radius: 0.1 })])
}
```

Use `physics::body_parts(w, ferry)` to find the entities to dress. Each part's `Transform` is local to the root. Collect the entities before inserting a component on them.

Each joint anchor is local to its own root. The second anchor defaults to the weight's origin. Initial velocity is in world units per second. A swept strike can precede a lasting contact by a tick. Save the strike if a rule needs both.

A contact frequency must be positive and at most a quarter of the substep rate. When a step refuses `contact_hertz`, `StepError::FrequencyRange(range)` gives the inclusive limit for that world as `range.max_hz()` in Hz. At 30 Hz with one substep the limit is about 7.5 Hz.

## Seal a mesh or hull

A triangular plate facing up has its vertices in this order. The first seal checks the individual mesh. The second puts it in the world's indexed shape table.

```rust
use exact_game_core::{math::{Pose, Vec3}, Entity, World};
use exact_game_physics_3d::{self as physics, BodyDef, BodyShape, Motion, ShapeSource,
                            Shapes3D, StepError, TriMesh3D};

fn build_plate(w: &mut World) -> Result<Entity, StepError> {
    let plate = TriMesh3D::seal(vec![Vec3::ZERO, Vec3::Z, Vec3::X], vec![[0, 1, 2]])?;
    w.insert_resource(Shapes3D::seal(vec![], vec![plate])?);
    let surface = BodyShape::new(ShapeSource::terrain(0));
    physics::spawn_body(w, BodyDef::new(Motion::Static, Pose::IDENTITY), &[surface])
}
```

For a solid, `ConvexHull3D::seal(vertices, faces)?` takes one vector of outward-wound vertex indices per face. Supply the hulls in the first vector of `Shapes3D::seal(hulls, meshes)?`. Hulls and meshes each start at index zero. A body can contain both primitive parts and parts made with `BodyShape::new(ShapeSource::convex(0))`.

## Light a native view

Start from `bun game/dev/game.mjs new <dir> --starter 3d` for a complete sunlit 3D courtyard starter, or wire `Solids` and `Post` directly. Register `exact_game_3d::list()` and the optional lists for any features you turn on (`effects_list()`, `lamp_list()`, `glow_list()`, `particles_list()`), plus the post lists (`exact_game_post::list()`, `grade_list()`, `tone_map_list()`, `ao_list()`, `contact_shadows_list()`, `bloom_list()`). In the producers function, register shapes and materials, enable shadows and effects, add the solids and lit post producers, and request lighting for the host's view.

```rust
use exact_game_3d::{Lighting, Material, ShadowQuality, Shadows, Shape, Solid, Solids};
use exact_game_core::{math::Vec3, GlobalOut, ViewId, ViewTick};
use exact_game_post::{AmbientOcclusion, Bloom, ContactShadows, LookPreset, Post};
use exact_game_render_core::Renderer;

fn light_deck(renderer: &mut Renderer) -> Solid {
    let mut solids = Solids::new();
    solids.shadows(
        Shadows::new()
            .size(1024)
            .distance(40.0)
            .quality(ShadowQuality::High),
    );
    solids.effects_without_patterns();
    solids.dither_discard(false);
    let deck = solids.shape(Shape::cuboid(Vec3::new(0.82, 0.10, 0.65)));
    let teal = solids.material(
        Material::new([0.05, 0.40, 0.36])
            .roughness(0.32)
            .clearcoat(0.35),
    );
    renderer.add(solids);
    renderer.add(
        Post::builtins()
            .effect::<AmbientOcclusion>()
            .effect::<ContactShadows>()
            .effect::<Bloom>()
            .lit(),
    );
    renderer.light(ViewId(0));
    Solid::new(deck, teal)
}

fn present_mood(out: &mut GlobalOut<'_>) {
    Lighting::golden_hour().present_with_atmosphere(out);
}

fn view_mood(view: &mut ViewTick<'_>) {
    let lighting = Lighting::golden_hour();
    let d = lighting.sun.direction;
    LookPreset::golden_hour(lighting.exposure)
        .contact_shadows(ContactShadows::sun([d.x, d.y, d.z]))
        .apply(view);
}
```

Use the same ids in each entity's `Solid::new(deck, teal)` look. A fixed palette can name its slots and check the ids returned at producer setup.

`Lighting` ships five physically calibrated rigs — `day()`, `golden_hour()`, `overcast()`, `twilight()`, and `night()` — each pairing a `Sun` (shadows on by default; call `.shadows(false)` if your producer has no cascades), opposing sky `Fill`, `Environment` sky/fog, matching `Atmosphere` (wind, horizon dusk glow, Fresnel rim), and recommended `exposure` EV. Use `lighting.present_with_atmosphere(out)` with either `solids.effects()` or `solids.effects_without_patterns()`. If the page uses no surface effects, call `lighting.present(out)` and omit `effects_list()`.

`LookPreset` applies effects in linear-HDR order: `AmbientOcclusion` (horizon-based GTAO over scene depth before exposure) -> optional `ContactShadows` (screen-space sun grounding at sub-texel scale) -> `Grade` (linear EV exposure with a non-negative black floor) -> `Bloom` (selective glow only above the exposed threshold) -> `ToneMap::filmic()` -> `Vignette`. Use `apply_builtins(view)` with `post!(lit; builtins)` to omit `AmbientOcclusion`, `ContactShadows`, and `Bloom` completely from a web delivery.

## Cull static scenery per view

For a moving camera or irregular terrain, try `Solids::cull()` before `renderer.add(solids)` to skip chunks outside the view. Run `./game inspect --shot wide:60 --report` before and after the change. A draw can submit fewer instances, so `direct indices` can fall even when `draws` stays the same.

For a fixed camera and a regular row, you can select the visible instances yourself. This viaduct has 129 piers over a kilometre. The portrait view below needs nine. Keep the total for the HUD in `present.global` and choose which piers to draw in `Game::view`. The session calls it when a view attaches or changes size, even while paused. Key each pier by its permanent position in the row so it keeps its identity as neighbours enter and leave.

The camera looks down −Z with a 90° vertical field of view. At depth `d` the picture extends `d × width / height` metres to either side. Use the far face of the pier and add its half-width so a corner can enter before the centre. Dividing by the spacing gives the number of piers on either side of the centre pier without scanning the row.

The native test in `main` builds frames without a GPU. It checks that a pier crosses each edge of the picture at all three sizes. Then it checks a second camera aimed at pier 12. Both cameras need nine piers in portrait, but they need different piers.

```rust
use exact_game_3d::{Fill, Material, MaterialId, Shape, ShapeId, Solid, Solids, Sun};
use exact_game_core::math::{Pose, Vec3};
use exact_game_core::*;
use exact_game_native::{Session, Start};
use exact_game_post::Post;
use exact_game_render_core::Place;

const PIERS: i32 = 129;
const SPACING: f32 = 8.0;
const DEPTH: f32 = 71.5;
const HALF_WIDTH: f32 = 1.0;
const HALF_DEPTH: f32 = 0.5;

#[derive(Clone, Copy, Default, Data)]
struct Args {
    paused: bool,
}

struct Viaduct<const CENTRE: i32, const ALL: bool>;
impl<const CENTRE: i32, const ALL: bool> Game for Viaduct<CENTRE, ALL> {
    type Args = Args;
    fn registration() -> Registration {
        Registration::new()
            .pause("paused")
            .list(publish::list())
            .list(exact_game_render_core::list())
            .list(exact_game_3d::list())
    }
    fn setup(_: &mut World, _: &Args) {}
    fn tick(_: &mut World, _: &Input, _: &Args) {}

    fn present(_: &Read, present: &mut Present, _: &Settings) {
        present.global(|out| {
            out.look(Publish::new(Publication::named("piers"), &PIERS));
            out.instance("sun")
                .look(Sun::new(Vec3::new(-0.4, -1.0, -0.3), 12.0));
            out.instance("fill")
                .look(Fill::new(Vec3::new(0.6, -0.4, 0.5), 2.0));
        });
    }

    fn view(_: &Read, view: &mut ViewTick) {
        let lens = Lens::perspective(std::f32::consts::FRAC_PI_2, 0.1);
        let eye = Pose {
            translation: Vec3::X * (CENTRE as f32 * SPACING),
            ..Pose::IDENTITY
        };
        view.camera(Camera::new(eye, lens));
        let [width, height] = view.size_pixels();
        let aspect = width as f32 / height as f32;
        let span = (DEPTH + HALF_DEPTH) * aspect + HALF_WIDTH;
        let radius = (span / SPACING) as i32;
        let end = PIERS / 2;
        let piers = if ALL {
            -end..=end
        } else {
            (CENTRE - radius).max(-end)..=(CENTRE + radius).min(end)
        };
        for i in piers {
            let pose = Pose {
                translation: Vec3::new(i as f32 * SPACING, 0.0, -DEPTH),
                ..Pose::IDENTITY
            };
            view.instance(&i)
                .look(Place(pose))
                .look(Solid::new(ShapeId(0), MaterialId(0)));
        }
    }
}

fn check(session: &mut Session, id: ViewId, count: usize) {
    let report = session.report(id, 1.0).unwrap();
    assert_eq!(report.tick, Tick(0));
    assert!(report.rejected.is_empty());
    assert_eq!(report.seen.len(), count);
    assert!(report.seen.iter().all(|seen| seen.overlay));
    for edge in [0.0, report.pixels[0] as f32] {
        assert!(report.seen.iter().any(|seen| {
            let [left, _, right, _] = seen.placed.rect;
            left < edge && edge < right
        }));
    }
    session.frame(id, 1.0).unwrap();
}

fn session<const CENTRE: i32, const ALL: bool>() -> Session {
    let start = Start::<Viaduct<CENTRE, ALL>>::new(Identity::default(), Args { paused: true });
    start
        .producers(|renderer| {
            let mut solids = Solids::new();
            let pier = Shape::cuboid(Vec3::new(HALF_WIDTH, 5.0, HALF_DEPTH));
            assert_eq!(solids.shape(pier), ShapeId(0));
            let stone = Material::new([0.6, 0.4, 0.2]);
            assert_eq!(solids.material(stone), MaterialId(0));
            renderer.add(solids);
            renderer.add(Post::builtins().lit());
            renderer.light(ViewId(0));
            renderer.light(ViewId(1));
        })
        .session(None)
        .unwrap()
}

fn check_second_camera(size: [f32; 2]) {
    let id = ViewId(0);
    let mut all = session::<12, true>();
    let mut selected = session::<12, false>();
    all.attach(id, size, 1.0).unwrap();
    selected.attach(id, size, 1.0).unwrap();
    assert_eq!(all.hash().unwrap(), selected.hash().unwrap());
    let reference = all.report(id, 1.0).unwrap();
    let actual = selected.report(id, 1.0).unwrap();
    assert!(reference.rejected.is_empty() && actual.rejected.is_empty());
    assert_eq!(reference.seen.len(), PIERS as usize);
    let owners: std::collections::BTreeSet<_> = actual.seen.iter().map(|p| &p.owner).collect();
    assert_eq!(owners.len(), 9);
    let [width, height] = reference.pixels.map(|n| n as f32);
    let mut overlaps = 0;
    for pier in reference.seen {
        let [left, top, right, bottom] = pier.placed.rect;
        if right > 0.0 && left < width && bottom > 0.0 && top < height {
            overlaps += 1;
            assert!(owners.contains(&pier.owner), "missing {:?} at {:?}", pier.owner, pier.placed.rect);
        }
    }
    assert_eq!(overlaps, owners.len(), "piers in the reference picture");
}

fn main() {
    let (main, side) = (ViewId(0), ViewId(1));
    let mut session = session::<0, false>();
    assert!(session.sim().unwrap().is_paused());
    let save = session.save().unwrap();
    let hash = session.hash().unwrap();
    let desktop = [1280.0, 720.0];
    let portrait = [390.0, 900.0];
    session.attach(main, desktop, 1.0).unwrap();
    let mut hud = session.publications();
    let mut values = Vec::new();
    session
        .take_publications(&mut hud, &mut |event| {
            let total = data::decode::<i32>(event.bytes().unwrap()).unwrap();
            values.push((event.name(), total));
        })
        .unwrap();
    assert_eq!(values, [("piers", PIERS)]);

    session.attach(side, portrait, 1.0).unwrap();
    check(&mut session, main, 33);
    check(&mut session, side, 9);
    session.resize(main, portrait, 1.0).unwrap();
    check(&mut session, main, 9);
    session.resize(main, [3200.0, 720.0], 1.0).unwrap();
    check(&mut session, main, 81);
    check(&mut session, side, 9);
    session.detach(main).unwrap();
    session.attach(main, desktop, 1.0).unwrap();
    check(&mut session, main, 33);
    assert_eq!(session.save().unwrap(), save);
    assert_eq!(session.hash().unwrap(), hash);
    session
        .take_publications(&mut hud, &mut |_| panic!("HUD changed"))
        .unwrap();
    check_second_camera(portrait);
}
```

Run `cargo test --manifest-path game/Cargo.toml -p exact-game-guide --doc` to exercise both views at tick zero. In the panorama the leftmost and rightmost visible piers have centres 320 metres from the axis, outside the picture at their depth. Their inner corners still show.

To check a native game, save these lines as `resize.script` in its directory.

```text
0 size 390x900 1
0 draw 1
0 size 3200x720 1
```

Run `cargo run -- --held --ticks 0 --input resize.script --screenshot resized.png`. The explicit draw renders the portrait view offscreen. The final draw captures the panorama at the same tick. Compare it with a fresh draw from `cargo run -- --held --ticks 0 --size 3200x720 --screenshot wide.png`.

If you select chunks yourself, include geometry needed during interpolation and any offscreen shadow casters or reflections. Each view owns a separate set of these records. Keep shared scenery in `present` when all views need it.

### Find scenery missing from a second camera

If a game drops a pier before submitting it, the renderer has nothing to report for that pier. In a test, compare two reports at the same tick, phase, lens and camera pose. Turn off the game's early selection for the reference. For each pier whose projected bounds overlap the picture, check that its owner appears in the selected view. The bounds identify candidates even if another object covers them.

Check that nine piers overlap this portrait shot. If the camera points past the bridge, the test could otherwise pass without checking a single owner.

Try selecting `-radius..=radius` for both cameras. The count still passes, but the second camera loses piers 8 through 16. Choose the [review camera](../fixtures/storm/README.md) before selecting scenery. The gameplay camera can still control aiming.

## Lower the world resolution and keep the HUD sharp

On a 1280 × 720 page at device pixel ratio 2, the default canvas has 2560 × 1440 pixels.
Leave the page's `renderScale` at 1. At 80% per dimension, the world uses
2048 × 1152 pixels. The HUD still draws at 2560 × 1440. Keep camera framing, pointer
and touch coordinates, and safe-area placement in their usual units. Never multiply
input coordinates by the scene percentage.

### Lit worlds

Choose the percentage when installing the effect chain. For instance, the lit
chain in the Dusk example can keep bloom and draw at 80% on each axis.

```rust
use exact_game_post::{post, Bloom};
use exact_game_render_core::Renderer;

fn install_effects(renderer: &mut Renderer) {
    renderer.add(post!(lit; builtins, Bloom).scaled(80));
}
```

Keep the game's existing effect declarations and its `Sprites::screen_hud()`
producer. Scene depth, lighting and bloom use the smaller world. A single
bilinear pass expands the finished colour before the HUD draws. Shadow maps
keep their declared sizes. Omit `.scaled(80)` for the full-size build.

### Custom colour producers

Use `ScaledScene` for a custom producer that writes display colours in
`Role::Color`. It occupies the same post slot as a lit effect chain. Choose
the percentage for each view with `scene_scale`.

```rust
use exact_game_2d::{HudAnchor, HudText, Sprites};
use exact_game_core::{Registration, ViewTick, math::Vec2};
use exact_game_post::{ScaledScene, scene_scale, scene_scale_list};
use exact_game_render_core::{Renderer, SampleCount};
use exact_game_web::Capabilities;

fn registration() -> Registration {
    Registration::new()
        .list(scene_scale_list())
        .list(exact_game_2d::hud_list())
}

fn renderer(capabilities: Capabilities, generation: u32, lifetime: u64) -> Renderer {
    Renderer::for_post(capabilities, generation, lifetime)
}

fn producers(renderer: &mut Renderer) {
    renderer.msaa(SampleCount::Four);
    renderer.add(ScaledScene::default());
    renderer.add(Sprites::screen_hud());
}

fn overlay(view: &mut ViewTick, percent: u8) {
    scene_scale(view, percent);
    let origin = HudAnchor::TopLeft.place(
        view.size_points(), view.safe_area(), Vec2::new(80., 20.), Vec2::splat(8.),
    );
    view.instance("score").look(HudText::new("12", origin, 16., [255; 4]));
}
```

Add your world looks and producer to these registrations. Call `overlay` from
`Game::view` after choosing the camera. The percentage applies to each dimension,
rounded down to at least one pixel. For a 3840 × 2160 view, 40 gives a 1536 × 864
world. Use 100 or omit `scene_scale` to draw straight to the view. Only a smaller
world needs a colour texture and a bilinear fullscreen draw. At 4× MSAA the
world resolves before filtering. The HUD needs neither depth nor a resolve.

Choose the percentage before the first draw to save texture memory. Switching
to 100 releases the scaled target. After a full-size draw the renderer can keep
the view's full-size depth and multisample attachments for reuse until resize
or detach, even if you lower the percentage again.

On the web, implement both `WebGame::renderer` and `WebGame::producers` as above.
Use the [3D starter's page configuration](../starter/3d/page.mjs) as a reference.
The 2D starter's `check.singleView` requires a fixed renderer without the pipeline
variants needed here. Give custom looks a public label such as
`r.named_look::<Layer>("landscape")` to keep Rust type names in the sidecar.

Name the passes in `Producer::register`. A world producer uses `r.passes(&["color"])`.
A producer without a pass list can also draw during the HUD pass. If one producer
owns both, use `r.passes(&["color", "post.hud"])` and choose batches by `pass.name()`
in `Producer::draw`. Keep depth-tested foreground and sprites in `"color"`. Draw
screen controls in `"post.hud"`, where the origin is the top left in logical points.
`pass.view_pixels()` gives the presentation size in both passes. In WGSL,
`exact_globals.viewport` gives the current pass size.

The [working example](../post/tests/lit_scene/scaled.rs) draws a world, a safe-area
marker and text with the same schedule on native and WebGPU. Run
`cargo test --manifest-path game/Cargo.toml -p exact-game-post --test suite scale::`
to check its pixels, resizes and target lifetimes.

## Draw a ripple at a world position

This post effect draws a ring that expands across visible surfaces for one
second after an impact. With `GLOBALS` set, `post_world_ray(point, depth.x)`
returns the pixel's ray in world space: its `origin`, unit `direction` and
`distance` to the first surface. It works with perspective and orthographic
lenses and with `Lens::with_shift`.

```rust
use exact_game_core::{components, Data};
use exact_game_post::{Effect, ParameterKind, Parameters, Post, SnippetField};

#[derive(Clone, Copy, Debug, PartialEq, Data)]
struct Ripple {
    seconds: f32,
    impact: [f32; 4],
}
components! { looks: [Ripple], }

impl Effect for Ripple {
    const NAME: &'static str = "ripple";
    const DEPTH: bool = true;
    const GLOBALS: bool = true;
    const FIELDS: &'static [SnippetField] = &[
        SnippetField { name: "seconds", blend: ParameterKind::Blend },
        SnippetField { name: "impact", blend: ParameterKind::Step },
    ];
    fn parameters(&self, out: &mut Parameters) {
        out.f32(self.seconds);
        out.vec4(self.impact);
    }
    const WGSL: &'static str = r#"
fn effect(colour: vec4f, depth: vec4f, size: vec2f, point: vec2f, p: array<vec4f, 8>) -> vec4f {
    let age = p[0].x - p[1].w;
    if (depth.x == 0.0 || age < 0.0 || age >= 1.0) { return colour; }
    let ray = post_world_ray(point, depth.x);
    let hit = ray.origin + ray.direction * ray.distance;
    let offset = abs(distance(hit, p[1].xyz) - age * 2.0);
    let ring = 1.0 - smoothstep(0.02, 0.08, offset);
    return vec4f(colour.rgb + vec3f(ring * (1.0 - age)), colour.a);
}
"#;
}

let _ = Post::new().effect::<Ripple>();
```

Add the module's `list()` to the game's registration and `.effect::<Ripple>()`
to its post producer. Import `exact_game_post::ViewPost` and call
`view.post(Ripple { seconds, impact: [x, y, z, start] })` in `Game::view`.
Pass the impact's world position and its start time in simulation seconds.
Use `start = -1.0` for an empty slot.

The ray starts on the near plane, so `distance` is measured from there. An
orthographic lens has its near plane 1000 metres behind the camera. In the sky
`depth.x` is 0 and `distance` is `1e9`. An effect that needs only the
direction can leave `DEPTH` unset, and a `.lit()` view then keeps no depth
texture for it.

Call `post_world_ray` directly from `effect` or a step's fragment function. A
shader that nests calls more than four deep can crash some mobile drivers. The
`post_` names belong to the engine.

For fog or a light volume, integrate from 0 to `distance` along the ray and stop
there, so that a wall hides what stands behind it.

When a new impact replaces an old one, `Step` keeps the old position and start
time together until phase one. Blending that slot would draw a ring between
the two hits. Keep the clock on `Blend` so each ring expands between ticks.
For overlapping rings, use up to seven stepped fields alongside the clock
in the eight available slots. Reuse an expired slot first.

This effect draws three rings. For each further one, up to seven, add a struct
field, its `SnippetField`, an `out.vec4` call and a `ring` call that reads the
next slot:

```rust
use exact_game_core::{components, Data};
use exact_game_post::{Effect, ParameterKind, Parameters, Post, SnippetField};

#[derive(Clone, Copy, Debug, PartialEq, Data)]
struct Ripples {
    seconds: f32,
    first: [f32; 4],
    second: [f32; 4],
    third: [f32; 4],
}
components! { looks: [Ripples], }

impl Effect for Ripples {
    const NAME: &'static str = "ripples";
    const DEPTH: bool = true;
    const GLOBALS: bool = true;
    const FIELDS: &'static [SnippetField] = &[
        SnippetField { name: "seconds", blend: ParameterKind::Blend },
        SnippetField { name: "first", blend: ParameterKind::Step },
        SnippetField { name: "second", blend: ParameterKind::Step },
        SnippetField { name: "third", blend: ParameterKind::Step },
    ];
    fn parameters(&self, out: &mut Parameters) {
        out.f32(self.seconds);
        out.vec4(self.first);
        out.vec4(self.second);
        out.vec4(self.third);
    }
    const WGSL: &'static str = r#"
fn ring(hit: vec3f, seconds: f32, impact: vec4f) -> f32 {
    let age = seconds - impact.w;
    if (age < 0.0 || age >= 1.0) { return 0.0; }
    let offset = abs(distance(hit, impact.xyz) - age * 2.0);
    return (1.0 - smoothstep(0.02, 0.08, offset)) * (1.0 - age);
}
fn effect(colour: vec4f, depth: vec4f, size: vec2f, point: vec2f, p: array<vec4f, 8>) -> vec4f {
    if (depth.x == 0.0) { return colour; }
    let ray = post_world_ray(point, depth.x);
    let hit = ray.origin + ray.direction * ray.distance;
    let seconds = p[0].x;
    let rings = ring(hit, seconds, p[1])
        + ring(hit, seconds, p[2])
        + ring(hit, seconds, p[3]);
    return vec4f(colour.rgb + vec3f(rings), colour.a);
}
"#;
}

let _ = Post::new().effect::<Ripples>();
```

Read each slot once in `effect`, with a constant index, and pass the `vec4f` to
your helpers. Copying `p`, or reading it at an index computed at run time, can
make the GPU keep the whole array in slow memory. This applies in `effect` and
in its helpers. A test effect drew 12 rings around each of seven impacts at
1920×1080 on an Apple M5 Pro. Its pass took 8.5 ms with a helper that copied
`p` for each number, and 1.7 ms with each slot read once.

## Share one mesh between near and distant views

Two triangles form a wall. A third adds trim that's too small to see from far away. The trim comes between the wall triangles in draw order, so append the two wall triangles to the index list in their original order and winding. All seven vertices stay in one buffer. If the faces you want are already consecutive, use their range directly.

In `Producer::register`, pass the seven packed positions and a pipeline with the same `Float32x3` layout to `wall_batches`. Keep both batches on the producer. In `Producer::draw`, choose one for the current view.

```rust
use exact_game_render_core::{Batch, Pass, PipelineId, Registrar, VertexFormat};

fn wall_batches(r: &mut Registrar<'_>, pipeline: PipelineId, positions: Vec<u8>) -> [Batch; 2] {
    let mut indices = vec![0, 1, 2, 4, 5, 6, 0, 2, 3];
    let split = indices.len() as u32;
    let distant = [0, 1, 2, 0, 2, 3];
    indices.extend(distant);
    let mesh = r.geometry(&[VertexFormat::Float32x3], positions, Some(indices));
    let wall = Batch::new(pipeline, mesh);
    [
        wall.clone().range(0, split),
        wall.range(split, distant.len() as u32),
    ]
}

fn draw_wall(pass: &mut Pass<'_>, [near, far]: &[Batch; 2], distant: bool) {
    let batch = if distant { far } else { near };
    pass.draw(batch.clone());
}
```

`Batch::range(first, count)` counts index elements. Here the near draw uses `(0, 9)` and the distant draw uses `(9, 6)`. Omitting the range draws both lists. Switching ranges reuses the uploaded buffers and preserves every vertex attribute, including normals and texture coordinates in layouts that supply them.

The renderer packs the whole list into 16-bit indices when its largest index is at most 65,535. In this example the distant list adds 12 bytes. The same ranges work with 32-bit indices.

## Bake a model export

The bake takes glTF triangle lists, strips and fans, with or without `indices`. The smallest primitive names only `POSITION`. Without `NORMAL`, each face gets a flat normal and each corner a vertex of its own, as [glTF 2.0 requires](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html#meshes-overview). Export `NORMAL` for smooth shading or to keep shared vertices.

A refusal names the path to the field at fault:

```text
meshes[0].primitives[0].attributes.POSITION: missing; expected an index
```

To test an export before a game names it, pass its bytes to `gltf::bake`, or to `gltf::bake_at` with the game's tick rate if it has animations. The [example on `gltf::bake`](../glb/src/gltf.rs) bakes a triangle that has only positions, then reads this refusal. Run it from the repository root:

```sh
cargo test --locked --manifest-path game/Cargo.toml -p exact-game-glb --doc
```

## Keep a model's 2K textures

A model's picture is kept at 1,024 pixels a side at most, and the bake refuses a larger one. For a hero character or a digital-art piece whose map has finer detail, ask for 2,048 pixels in an `.import` file:

- `models/fox.glb.import` with the line `picture-side 2048` covers every picture that the model names, also those inside the file.
- `models/skin.png.import` with the same line covers that one PNG, whichever model names it.

A picture that fits 256, 512 or 1,024 pixels keeps that size, so a small mask in the same model costs what it did before. The bake refuses a 4,096 pixel map: export it at 2,048, or [convert the file](#convert-a-creators-glb-while-the-game-runs), which can halve it.

**Count the memory first.** With its mips, a 2,048 pixel picture takes four times the memory of a 1,024 pixel one. A map used both for colour and for data counts twice.

| Encoding (`pictures` in the manifest) | 1,024 px | 2,048 px |
|---|---|---|
| `rgba8`, the default | 5.3 MiB | 21.3 MiB |
| `astc4x4` or `bc7` | 1.3 MiB | 5.3 MiB |
| `astc8x8` | 0.3 MiB | 1.3 MiB |

The device holds that much, and the renderer keeps the same bytes in main memory to restore a lost device. Three `rgba8` maps at 2,048 pixels therefore take 64 MiB twice.

**Give a small device a limit.** `ModelAssets::with_limit` takes the most bytes that the geometry and pictures of the models may use on the device. `ModelAssets::new` and `with_capabilities` use 512 MiB, which is the most. If the catalogue needs more than the limit, every 2,048 pixel picture is drawn at 1,024 pixels instead, from the same records. `shrunk_pictures` says how many, so the game can tell the player. The engine can't ask a device how much memory it has, so choose the limit for the devices you support.

```rust
use exact_game_3d::ModelAssets;
use exact_game_asset::{Refused, Shelf};
use exact_gpu_device::Capabilities;

/// The game's models in at most `bytes` of device memory, and what to tell the player.
fn models_within(
    catalogue: &[u8],
    device: Capabilities,
    bytes: u64,
) -> Result<(ModelAssets, Option<String>), Refused> {
    let assets = ModelAssets::with_limit(Shelf::default(), catalogue, device, bytes)?;
    let note = match assets.shrunk_pictures() {
        0 => None,
        n => Some(format!("{n} textures are shown at 1,024 pixels on this device.")),
    };
    Ok((assets, note))
}

let empty = exact_game_glb::catalogue(None, &[]).unwrap();
let (_, note) = models_within(&empty, Capabilities::default(), 128 << 20).unwrap();
assert_eq!(note, None);
```

If the pictures don't fit at 1,024 pixels either, the catalogue is refused with `Refused::Bound`. A game without a 2,048 pixel picture keeps its records, shader and pipelines.

## Convert a creator's GLB while the game runs

A creator uploads `fox.glb` and wants to see it lit in the game at once. `exact-game-glb` converts the file's bytes to the records that the bake would write, without a GPU or a file system, so an upload server and the app can run the same code. The file can have a skin and animations. A game that does not depend on the crate links none of it.

```rust
use exact_game_3d::{ModelAssets, Solids};
use exact_game_asset::{Shelf, animation::AnimatedModel};
use exact_game_glb::{Budget, Fault, LargePictures, catalogue, convert};
use exact_game_post::Post;
use exact_game_render_core::Renderer;
use exact_gpu_device::Frame;

/// A renderer whose looks can name the upload by `Model::named(name)`. `submit`
/// sends a frame's commands to the GPU, as the host does with the frames it draws.
fn preview(upload: &[u8], name: &str, mut submit: impl FnMut(Frame)) -> Result<Renderer, Fault> {
    let budget = Budget {
        triangles: 100_000,
        picture_bytes: 24 << 20,
        large_pictures: LargePictures::Shrink,
        ..Budget::default()
    };
    let model = convert(upload, name, 60, &budget)?;

    // The catalogue reserves the model's place, so it comes before the renderer.
    let catalogue = catalogue(None, std::slice::from_ref(&model)).unwrap();
    let assets = ModelAssets::new(Shelf::default(), &catalogue).unwrap();
    let record = AnimatedModel::read(&model.model).unwrap();
    // A model with no skin or animation has no rows, and the least capacity is one.
    let rows = (record.node_count() + record.joint_count()).max(1);
    let (solids, animation) = Solids::new().animated_models(assets, 1, rows).unwrap();
    let mut renderer = Renderer::new(Default::default(), 1, 1);
    renderer.add(solids);
    renderer.add(Post::builtins().lit());

    // The model asks for its record first, then for its pictures.
    let records = model.records();
    let mut arrival = animation.assets().group("start", 1 << 20).unwrap();
    loop {
        let wanted: Vec<u64> = arrival.wanted().collect();
        if wanted.is_empty() {
            break;
        }
        for id in wanted {
            let (_, record) = records.iter().find(|r| r.0 == id).unwrap();
            arrival.record(id, record.clone()).unwrap();
        }
    }
    // Each step writes at most the bytes given to `group`. Submit what it wrote
    // before the next step, and after the last one too.
    loop {
        let arrived = arrival.step(&mut renderer).unwrap();
        submit(renderer.upload());
        if arrived {
            break;
        }
    }
    Ok(renderer)
}

let refused = preview(b"not a model", "uploads/fox.glb", |_| ()).err().unwrap();
assert_eq!(refused.id, "A-model");
```

The file is untrusted. `convert` counts what it would take before it allocates it, and compares the counts with the `Budget`. A refusal names the place in the file and the field of the budget:

```text
nodes[0].mesh[0]: brings `triangles` to 1, and the budget allows 0
```

| Field | Default | What it counts |
|---|---|---|
| `document_bytes` | 16 MiB | The parsed JSON |
| `geometry_bytes` | 32 MiB | Vertices and triangles after expansion, each mesh once, with materials and nodes |
| `instance_bytes` | 32 MiB | What further nodes with the same mesh add |
| `animation_bytes` | 16 MiB | Keys, tracks, names and markers |
| `picture_bytes` | 64 MiB | Decoded pictures with their mips |
| `decode_bytes` | 256 MiB | Memory held for a moment to decode one picture |
| `nodes` | 4,096 | Nodes in the file |
| `triangles` | 500,000 | Triangles drawn, counting each instance |
| `picture_side` | 1,024 px | The side a picture may be kept at, 2,048 px at most |

The renderer keeps each model picture as a square of 256, 512, 1,024 or 2,048 pixels, the smallest that holds the picture. When that square is larger than `picture_side`, the picture is refused by name. With `LargePictures::Shrink` it is made smaller instead, and then the largest pictures are halved until all of them fit `picture_bytes`. A `picture_side` between two of the sizes counts as the smaller one: with 600, a 550 pixel picture is kept at 512. `Converted::pictures` gives each original size, so you can tell the creator.

To keep the detail of a 2K or 4K map, set `picture_side: 2048`. A 2,048 pixel picture then keeps its size and a 4,096 pixel one is halved with `Shrink`. Each takes 21.3 MiB of `picture_bytes`, so the default 64 MiB holds three. [The same limits on a device](#keep-a-models-2k-textures) apply to converted models.

The file must hold everything it uses: `convert` refuses a buffer in another file, and a material whose picture is in one. The other rules are the bake's. For example, each animation needs a name.

### Read KTX2 pictures

Some exporters write a GLB's pictures as KTX2, with the glTF extension [`KHR_texture_basisu`](https://github.com/KhronosGroup/glTF/blob/main/extensions/2.0/Khronos/KHR_texture_basisu/README.md). `convert` refuses such a file:

```text
images[0]: the picture is KTX2, which `convert` does not read
```

Call `convert_with_ktx2` instead, with the same arguments. It reads both forms the extension allows, ETC1S and UASTC, and everything `convert` reads. The reader adds about 28 KB of WebAssembly to a game, 10 KB after Brotli. A game that calls only `convert` does not link it. The bake always reads KTX2, so a game's own models can have these pictures too.

`convert_with_ktx2` keeps RGBA8 mips. If a texture names a PNG or JPEG beside its KTX2, that picture is used, because it has lost less.

To keep compressed mips on the GPU, use the capabilities granted to the renderer. Pass the same capabilities to `ModelAssets::with_capabilities` and to the reservation in the running renderer example below.

```rust
use exact_game_3d::{LateModels, ModelAssets};
use exact_game_glb::{Budget, Converted, Fault};
use exact_gpu_device::Capabilities;

fn prepare(assets: ModelAssets, room: LateModels, caps: Capabilities,
           upload: &[u8], budget: &Budget) -> Result<(ModelAssets, Converted), Fault> {
    let assets = assets.reserve_for(room, caps).unwrap();
    let encoding = ModelAssets::upload_encoding(caps);
    let model = exact_game_glb::convert_encoded(upload, "uploads/art.glb", 60, budget, encoding)?;
    Ok((assets, model))
}
```

This selects ASTC 4×4 first, then BC7, then RGBA8. Every picture in the upload uses that format, including PNG and JPEG. A texture array has one format, so any baked layers of the same side and colour space must match. With no compression grant the same code draws RGBA8.

A 1,024 px picture with mips takes 1,398,128 bytes in either block format and 5,592,404 in RGBA8. `picture_bytes` and the renderer's layer limit count the chosen format. `decode_bytes` still covers the temporary RGBA pixels. Encoding is lossy and takes CPU time. An upload worker can cache the records for each format and send the one the device needs.

The [example on `convert_with_ktx2`](../glb/src/convert.rs) converts a GLB with an ETC1S picture. Run it from the repository root:

```sh
cargo test --locked --manifest-path game/Cargo.toml -p exact-game-glb --doc
```

### Convert on a server

To convert on a server, store what `Converted::records` gives, each record under its digest, and send the records with the catalogue. The app then needs `exact-game-asset` and `exact-game-3d` only. To show uploads beside the game's own models, pass the game's catalogue as the first argument of `catalogue`. `Converted::clips` holds the length, markers and root motion of each animation. Add them to the simulation's clip library, and play one with the `Animate` look.

Conversion takes time in proportion to the file, mostly for pictures. Run it away from the thread that draws. On the web, [the page can do that for you](WEB.md#take-a-glb-that-a-person-chooses).

### Load an upload into a running renderer

A renderer reserves the device memory of its models when it is made. To show uploads without making a new one, reserve places for them with `LateModels`. Each place has a name, which looks use like any model's, and holds one model at a time.

```rust
use exact_game_3d::{Animated, AnimationState, LateModels, LoadRefused, ModelAssets, ModelLoad};
use exact_game_3d::Solids;
use exact_game_asset::{Model, Shelf};
use exact_game_glb::{catalogue, Converted};
use exact_game_post::Post;
use exact_game_render_core::Renderer;

/// Looks draw what is in the place with `ModelLook::of(STAGE)`.
const STAGE: Model = Model::named("stage");

fn renderer() -> (Renderer, AnimationState) {
    let room = LateModels {
        places: vec![STAGE],
        vertices: 60_000,
        triangles: 100_000,
        parts: 16,
        colour_layers: [2, 2, 2, 0],
        data_layers: [3, 3, 3, 0],
        ..LateModels::default()
    };
    // The game's own catalogue goes here if it has models too.
    let own = catalogue(None, &[]).unwrap();
    let assets = ModelAssets::new(Shelf::default(), &own).unwrap();
    let assets = assets.reserve(room).unwrap();
    // One animated instance, of a model with at most 256 nodes and joints.
    let (solids, animation) = Solids::new().animated_models(assets, 1, 256).unwrap();
    let mut renderer = Renderer::new(Default::default(), 1, 1);
    renderer.add(solids);
    renderer.add(Post::builtins().lit());
    (renderer, animation)
}

/// Starts to replace what is in the place. A refusal leaves it there.
fn show(
    renderer: &mut Renderer,
    animation: &AnimationState,
    upload: Converted,
) -> Result<ModelLoad<Animated>, LoadRefused> {
    let names = catalogue(None, std::slice::from_ref(&upload)).unwrap();
    // At most 1 MiB is written in each step.
    animation.load(renderer, STAGE, &names, upload.records(), 1 << 20)
}

/// Call this before each frame. The load is over once it is `None`.
fn before_frame(renderer: &mut Renderer, load: &mut Option<ModelLoad<Animated>>) {
    if let Some(running) = load {
        if running.step(renderer) != Ok(false) {
            *load = None;
        }
    }
}
# let json = r#"{"asset":{"version":"2.0"},"buffers":[{"byteLength":36}],
#   "bufferViews":[{"buffer":0,"byteLength":36}],
#   "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"}],
#   "meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}],
#   "nodes":[{"mesh":0}],"scenes":[{"nodes":[0]}]}"#;
# let json = format!("{json:<width$}", width = json.len().next_multiple_of(4));
# let corners = [0f32, 0., 0., 1., 0., 0., 0., 1., 0.];
# let words = [0x46546C67, 2, 28 + json.len() as u32 + 36, json.len() as u32, 0x4E4F534A];
# let mut bytes: Vec<u8> = words.into_iter().flat_map(u32::to_le_bytes).collect();
# bytes.extend(json.bytes());
# bytes.extend([36, 0x004E4942u32].into_iter().flat_map(u32::to_le_bytes));
# bytes.extend(corners.into_iter().flat_map(f32::to_le_bytes));
# let budget = exact_game_glb::Budget::default();
# let upload = exact_game_glb::convert(&bytes, "uploads/fox.glb", 60, &budget).unwrap();

let (mut renderer, animation) = renderer();
let mut load = Some(show(&mut renderer, &animation, upload).unwrap());
before_frame(&mut renderer, &mut load);
assert!(load.is_none() && animation.assets().ready(STAGE));

animation.unload(&mut renderer, STAGE).unwrap();
assert!(!animation.assets().ready(STAGE));
```

**Choose an animation after loading.** Keep the `AnimationState` returned by `animated_models`. When the load finishes, call `animation.clips(STAGE)` once to populate the preview menu. Each length is in ticks at the rate passed to `convert`. For a file converted at 60 Hz, divide by 60 to display seconds. A ready model with no clips gives an empty list. An empty place or a load still in progress gives `None`.

```rust
use exact_game_3d::{Animate, AnimationState};
use exact_game_asset::Model;
use exact_game_clips::{Clip, FrameClips, Library, Mode, Playback, Playing};

fn preview_clip(animation: &AnimationState, place: Model, choice: &str)
    -> Option<(Library, Playing)>
{
    let clips = animation.clips(place)?;
    for (name, ticks) in &clips {
        println!("{name} ({:.2} s)", *ticks as f64 / 60.0);
    }
    let (_, ticks) = clips.iter().find(|(name, _)| name == choice)?;
    let clip = Clip::build(choice, *ticks).finish().ok()?;
    let library = Library::new(vec![clip], vec![]).ok()?;
    let playing = Playing::new(library.id(choice)?, Mode::Loop);
    Some((library, playing))
}

fn look(library: &Library, playing: &Playing) -> Animate {
    Animate(FrameClips::read(library, Playback::Playing(playing)))
}
```

For Fox, call `preview_clip(&animation, STAGE, "Walk")`. Keep the returned pair, advance `playing.step(&library, &mut crossed)` once per game tick with a reusable `Vec<u32>` for `crossed`, and emit `look(&library, &playing)` beside the same owner's `ModelLook`. Choose again after replacing the model. The preview uses the curves in the model record. For markers or root motion, keep the simulation clips from `Converted::clips` before calling `bundle()`.

- **What is checked first.** `load` compares the model with its place and checks every record before it writes anything. A refusal says what is short, for example ``the model needs 70000 vertices, and its place has 60000``, and the old model stays.
- **What is on the screen meanwhile.** The old model goes when `load` returns `Ok`. Until the new one is on the device, looks draw their stand-in, or nothing. A model attached to one of its joints waits with it. A model with no picture that fits one step is there in the next frame. To keep the old model until the new one is ready, reserve two places, load into the free one, and change the look once `step` returns `true`.
- **What it costs.** A place takes 36 bytes a vertex, 20 more in an animated producer, and 24 bytes a triangle. An RGBA8 layer takes 0.35, 1.4, 5.6 or 22 MB at 256, 512, 1,024 or 2,048 pixels. ASTC 4×4 and BC7 take about a quarter as much. All places share the layers. The renderer keeps the same amount again in ordinary memory. Loading and unloading never change it. Each look also has a draw record for every reserved part.
- **What a model needs.** `colour_layers` holds base colour and emission, and `data_layers` holds normals, roughness and occlusion. Each lists the layers for 256, 512, 1,024 and 2,048 pixels. If the models and layers pass the limit given to `ModelAssets::with_limit`, 2,048 pixel pictures are drawn at 1,024 pixels, also those of later uploads. `reserve` reserves RGBA8 layers. Use `reserve_for` for compressed layers. For models with morph targets, use `morphed_models` and set `morph_weights` and `morph_words`.
- **Without animations.** `ModelAssets::load` and `ModelAssets::unload` do the same for a producer that takes its models with `Solids::models`.

The loop that calls `step` needs the `Renderer`, so this is for a host that owns one. A host that keeps a `Session` calls `Session::reserve`, `load_model`, `step_model` and `unload_model` instead. `step_model` answers `None` while the load goes on, and the names and lengths of the model's animations once it is done. The web host does this for a game, and an app [loads a model with one call](WEB.md#load-a-model-into-a-running-world) and can [list its animations](WEB.md#offer-the-animations-of-a-model).

If you mount a native Rust `HostedWorld`, give it the `Uploads` returned by `session.reserve` before mounting it. Use the mount’s `notices.wake()` so a request can wake a resting world. Hand the returned handle to your upload worker. For example, call `let models = world.models(uploads, notices.wake())?;` once, then `let shown = models.load_model("stage", fox.bundle()?)?;` on the worker. To clear the preview, call `models.unload_model("stage")`.

The worker can call `shown.recv()` for the result. Never wait on the frame or UI thread. One request can wait for the next frame. Once the frame thread takes it, another can replace it. The receiver reports a refusal or a boolean when the world encodes the picture, before the mount presents it. Closing the world disconnects outstanding receivers. The model survives hiding and device loss while the world lives. To list the animations, use `models.change_model("stage", Some(fox.bundle()?))?` and wait on the returned receiver. A load gives `Some(clips)` with one `(name, seconds)` pair per animation. A still model gives `Some(vec![])`. Pass `None` to clear the place and receive `None`.

**A Rust app that mounts an Android world.** If you call `Registered::make`, reserve the places in its preparation callback. The [preview game](../fixtures/model-preview/src/lib.rs) uses the same `places` function on the web and on Android.

```text
let mut worker = None;
let make = game.make(bundle, None, |world| {
    worker = Some(world.reserve_models(places, notices.wake()));
});
let made = make("{}", kept, now)?;
let models = worker.expect("a made world ran its preparation")?;
```

Give the worker `models` once the mount is ready. The preview game reserves a rigid model. For a skinned model like Fox, use `animated_models` as above and return the animation state from the reservation. To load the converted file, call `let shown = models.read_model("stage", file, 96 << 20)?;` on the worker. This allows a file of up to 96 MiB. Dropping the world stops the stream before the next read. Set a timeout on the source so a read already in progress can finish.

The [Android adapter check](../android/tests/models.rs) uses the [animated preview’s](../fixtures/model-preview/animated/src/lib.rs) constructors. It loads a triangle with three animations into `stage`, replaces it with a still triangle and clears the place. Run it from the repository root. The second command also exercises the Android worker channel.

```sh
cargo test --manifest-path game/Cargo.toml -p exact-game-android --test models
cargo test --manifest-path game/Cargo.toml -p exact-game-android --features models --test models
```

To use the [preview](../fixtures/model-preview/src/hosted.rs) in your own Android host, register `exact_game_model_preview::hosted_world` and set `hosted_with_assets` to `Some(exact_game_model_preview::hosted_world_with_assets)`. Call `make_with_assets` with the device’s capabilities. Pass `exact_game_model_preview::places` to `reserve_models` once, during preparation. The shader bake uses the same producers and reservation.

**Two Android canvases with one game package.** To run two independent instances, give each a name in `app.json`. Keep `world` for the first. Use each name on only one visible canvas at a time. Saves and HUD records use that name. Both games use the same baked shaders.

```json
{"app":{"id":"org.exact.twogames","name":"Two games"},"worlds":{"world":"exact-game-drift","other":"exact-game-drift"}}
```

In `app.contract`, each canvas takes touches inside its own bounds. The last game touched gets the keys. Toggle removes or remounts the second game. Home suspends both and keeps their mounts. Both games receive the system bar and cutout insets of the whole window. For a canvas inside the safe area, place the HUD in the page to avoid applying those insets twice.

```contract
component App:
  state both = true
  action toggle:
    both = !both
  view:
    column:
      button "Toggle" press=toggle
      canvas surface=world() width="100%" height=220
      if both:
        canvas surface=other() width="100%" height=220
```

**Load a model from a Contract button on iOS, macOS or Android.** In the two-canvas example, change both packages in `app.json` to `exact-game-animated-preview`. The [preview](../fixtures/model-preview/animated/src/lib.rs) reserves a place called `stage` for an animated or still model. Serve the bytes from `Converted::bundle()` at a direct HTTPS URL and replace the example address below.

```contract
component App:
  mutation shown as shape bool
  action preview(url: string):
    send shown = loadModel("other", "stage", url)
  action clear:
    send shown = unloadModel("other", "stage")
  view:
    column:
      canvas surface=world() width="100%" height=160
      canvas surface=other() width="100%" height=160
      button "Preview" press=preview("https://example.org/chair.model")
      button "Clear" press=clear
      if pending(shown):
        text "Loading…"
      text match failure(shown) { case some(why) => why.message, case none => (shown ?? false) ? "Loaded" : "Empty" }
```

On iOS and macOS, build the preview without an origin collection. The collection host cannot answer model calls. To add these calls to an existing iOS or Mac app, ship a new binary before sending a plan update.

Each canvas has its own places. You can reveal a mounted canvas and load a model in the same action. A request fails if the canvas is missing or still hidden after the action. On iOS, macOS and Linux the action can also create the canvas. The download waits for the game to finish starting. Use a separate mutation for the first canvas if both can load at once. A later request for the same place cancels the earlier download. Each file has 30 seconds and 96 MiB. The server must return HTTP 200 without redirecting.

The mutation returns `true` for a load and `false` for a clear after the display takes a frame with the change. A skipped frame leaves the reply pending. On devices without presentation times the host keeps drawing until the first changed frame leaves the GPU’s three in-flight slots. Home keeps the model. Removing the canvas ends its requests, even if another canvas takes the same name.

**List and play animations.** Declare the mutation as `shape LoadedModel` to get the same flag as `shown` and the names and durations in seconds as `clips`, in file order. Each load replaces the list. A still model and a clear both give an empty list. A refused load leaves the previous picture and list in place. On iOS, macOS and Android, the animated preview accepts `play` followed by the duration in seconds and the full name, separated by spaces. Tap the second button in the list to play the second clip.

```contract
component App:
  mutation model as shape LoadedModel
  action play(clip: ModelClip):
    postMessage(`play ${clip.duration} ${clip.name}`, "other")
  action preview(url: string):
    send model = loadModel("other", "stage", url)
  action clear:
    send model = unloadModel("other", "stage")
  view:
    column:
      canvas surface=world() width="100%" height=160
      canvas surface=other() width="100%" height=160
      button "Preview" press=preview("https://example.org/fox.model")
      button "Clear" press=clear
      if pending(model):
        text "Loading…"
      text match failure(model) { case some(why) => why.message, case none => (model?.shown ?? false) ? "Loaded" : "Empty" }
      for clip in (model?.clips ?? []) key=clip.name:
        button `${clip.name}, ${clip.duration.toFixed(2)} s` press=play(clip)
```

**Load a model in a Linux window.** Of the games that [the toolchain provides](../trials/linux/README.md) for Linux, only `exact-game-animated-preview` has a place for a model. Its canvas is named `world` and fills the window, and the controls go inside it. [This page](../trials/linux/preview/app.contract) has a field for the address, both calls and the list of animations.

```contract
component App:
  mutation model as shape LoadedModel
  action preview(url: string):
    send model = loadModel("world", "stage", url)
  action clear:
    send model = unloadModel("world", "stage")
  view:
    canvas surface=world() width="100%" height="100%":
      row position="absolute" bottom=12 left=12 gap=8:
        button "Preview" press=preview("https://example.org/fox.model")
        button "Clear" press=clear
        text (model?.shown ?? false) ? "Loaded" : "Empty"
```

The calls take a converted bundle and follow the rules above: one request for each place, two places of a canvas at once, 30 seconds, 96 MiB and a direct HTTPS address. The answer shows together with the frame that it is about. A later request for a place ends the download of the earlier one. A model that the game is already loading can still appear before its replacement. Use a mutation for each request when the page must know that, since a mutation keeps only the answer of its last send. Closing the window ends the downloads. `exact check linux` refuses both calls for a game without places. Windows shows no games.

[Your own game](../GUIDE.md#in-an-app-on-linux) takes models on a canvas of any name and size. Export `places` from its crate, as for Android, and install the presenters with the `surface-models` feature:

```sh
cargo install --locked --profile linux --path host/linux --features local,sends,commands,script-http,surface-models,wayland-desktop --bins
```

Name the game in `app.json`. This one is the [preview](../fixtures/model-preview/src/lib.rs), which reserves `stage`:

```json
{"app":{"id":"org.example.viewer","name":"Viewer"},"host":{"linux":{}},"worlds":{"viewer":"exact-game-model-preview"}}
```

```contract
component App:
  mutation shown as shape bool
  action preview(url: string):
    send shown = loadModel("viewer", "stage", url)
  action clear:
    send shown = unloadModel("viewer", "stage")
  view:
    column padding=16 gap=8:
      canvas surface=viewer() width=320 height=240 aria-label="Model"
      button "Preview" press=preview("https://example.org/chair.model")
      button "Clear" press=clear
      text match failure(shown) { case some(why) => why.message, case none => (shown ?? false) ? "Loaded" : "Empty" }
```

A request fails if its canvas leaves, and its download ends. It also fails if the window has not shown the canvas yet, as under `display="none"`. Once the canvas has been shown, a request made while it is hidden waits until it is shown again.

For your own game, set `models = true` in `[package.metadata.exact.world]` in the game’s `Cargo.toml`. For an animated model like Fox, use `Solids::new().animated_models(assets, 1, 256)` as above. Add the solids to the renderer and return the animation state from the reservation. Fox needs room for 24 joints and a 1,024 px colour texture. To make it walk, emit `Animate` beside its `ModelLook` using the Walk clip.

- On iOS and macOS, enable the `models` feature of `exact-apple-world`. In `apple_world`, pass the reservation to `sides.install_models(&mut world, uploads)?` before calling `RenderedWorld::from_hosted`, as in the [preview constructor](../fixtures/model-preview/src/hosted.rs). The app supplies the download controller. A 60 Hz game can enable `glb` to accept a self-contained GLB at a direct HTTPS URL too.
- On Android and Linux, export `places`. Send the converted bundle.

**A Java worker with an embedded Android world.** For a custom host with one game, enable the `models` feature on `exact-game-android`. In the game's `impl Library`, set `const PLACES: Option<exact_game_android::Places> = Some(places);`. Compile [WorldModels.java](../../android/shell/models/dev/exact/shell/WorldModels.java) with the shell. Keep its class name and native methods when shrinking the app.

After `onReady`, run this on a worker with the mounted `ExactWorldSurface` and the bytes from `Converted::bundle()`. Use one worker per place to keep requests in order.

```java
import dev.exact.shell.ExactWorldSurface;
import dev.exact.shell.WorldModels;

class Preview {
    static boolean show(ExactWorldSurface surface, byte[] bundle) {
        return WorldModels.send(surface, "stage", bundle);
    }
}
```

Use `WorldModels.sendWithClips(surface, "stage", bundle)` for the animations. It returns a JSON string of pairs such as `[["Walk",1.25],["Run",0.5]]`, or `"[]"` for a still model. Clearing the place returns Java `null`. The download controller's `sendWithClips` passes the same string and an error to its callback. Check the error first.

For either call, pass `null` to clear the place. The boolean call waits for the display receipt for the change and returns `true` for a load or `false` for a clear. It throws `IllegalStateException` if the world closes or refuses the operation. Bound the download before reading it into memory. The bridge copies at most 96 MiB from Java. A hidden world may wait until it becomes visible again.

For downloads, compile [ModelDownloads.java](../../android/shell/models/dev/exact/shell/ModelDownloads.java) alongside the bridge and give the app the Android `INTERNET` permission. Create one controller after `onReady`. A button can replace a preview with a converted bundle at a direct HTTPS URL.

```java
import dev.exact.shell.ModelDownloads;
import java.net.URL;

class PreviewButtons {
    final ModelDownloads requests;

    PreviewButtons(dev.exact.shell.ExactWorldSurface surface) {
        requests = new ModelDownloads(surface);
    }

    void show(URL url, ModelDownloads.Reply reply) {
        requests.send("stage", url, reply);
    }

    void clear(ModelDownloads.Reply reply) {
        requests.send("stage", null, reply);
    }
}
```

Each callback receives `(shown, error)` once. Check the error first and post UI changes to the main thread. A second press cancels the previous download for that place. A change already submitted to the world can draw before its replacement. Two places can have pending requests. The worker handles them in order, allowing 30 seconds and 96 MiB per download. Serve the bundle with HTTP 200 and no redirect. Keep the controller across Home and return. When removing the preview, call `requests.close()` and then `surface.onDestroy()`. Closing the controller answers pending requests immediately. A worker already waiting for a frame stays blocked until the surface presents it or is destroyed.

With a JDK installed, check the Java calls and the preview's frame replies from the repository root.

```sh
cargo test --manifest-path game/Cargo.toml -p exact-android-shell -p exact-game-android --features models --test models
```

**A Rust app that mounts an Apple world.** Enable the `models` feature of `exact-apple-world`. In the world constructor, call `sides.install_models(&mut world, uploads)?;` before `RenderedWorld::from_hosted(world, sides, kept, at)`. This uses the Apple mount’s own wake. Once the mounted `WorldSession` is ready, give its `models()` handle to a worker. A world without places returns `None`, as does a session before it is ready or after it ends. A hidden preview waits for visibility. If the display goes silent during an upload, the mount requests another frame while a reply is pending.

For example, to preview a converted Fox file on the worker, open it with `let file = std::fs::File::open("fox.model")?;` and call `let shown = models.read_model("stage", file, 96 << 20)?;`. This example allows 96 MiB for the file. The reader stops one byte past the limit and leaves the place alone if the file is too large. The renderer checks the model against its own reservation. A damaged bundle returns `E0533` through `shown.recv()`, and one that needs more room returns `E0532`.

**An Apple host with a C canvas handle.** Include `exact_world_models.h` with the same `models` feature. On the canvas thread, call `exact_world_model_begin(canvas, (const uint8_t *)"stage", 5, 96 << 20)`. A null result means the world or its places are unavailable. Give the request to one worker. For each chunk of `fox.model`, call `exact_world_model_append(request, bytes, count)`. Stop reading if it returns false.

Call `exact_world_model_finish(request, true, context, answer)` on the worker to submit the file or report the size error. It waits for the result and calls `answer` once. To get the animations too, call `exact_world_model_finish_with_clips(request, true, context, clip, answer)`. Before `answer`, the worker calls `clip(context, name, length, seconds)` for each animation in file order. Copy the UTF-8 name before the callback returns. To unload, begin a fresh request and finish with `false`. To discard a download before submission, stop reading and call `exact_world_model_cancel(request)` instead of finishing. Both operations consume the request.

**A Swift host with a canvas handle.** Compile [WorldModels.swift](../../apple/world/swift/WorldModels.swift) with the models header in your bridging header. On the main actor, keep one instance for the lifetime of each canvas. With `models`, serve the file returned by `Converted::bundle()`.

For a 60 Hz game, enable the `glb` feature of `exact-apple-world` to accept both bundles and self-contained GLBs. The C worker recognizes the `glTF` header and converts the file with `Budget::default()`, including embedded PNG, JPEG and KTX2 pictures. The default picture limit is 1,024 pixels per side. For another tick rate or budget, convert the file yourself and send the bundle. Animated uploads such as Fox need a place set up with `Solids::animated_models`.

Once the canvas is ready, use `sendWithClips` to read the animations of the model in the frame. A still model and a clear both give an empty array. The `shown` flag distinguishes them. Use `send` if you only need the flag.

```swift
let models = WorldModels()
let url = URL(string: "https://example.org/fox.glb")!
models.sendWithClips(canvas, place: "stage", url: url) { shown, clips, error in
  if let error { print(error) }
  if shown {
    for clip in clips { print(clip.name, clip.duration) }
  }
}
```

Call `models.close()` before releasing the canvas. Closing or replacing a request cancels its download and answers with an error. A load already drawing can finish before its replacement. You can have requests for two places at once. Each download has 30 seconds and 96 MiB. Serve the file directly with HTTP status 200. The host declines redirects.

The [preview game](../fixtures/model-preview/src/hosted.rs) exports `exact_game_model_preview::apple_world` for an Apple world table. It reserves the same `stage` as the web preview. The example draws static models. For a skinned model such as Fox, use an animated producer and reserve space for its joints.

On macOS, bake the preview’s shaders and check that the worker can fill the place. The [Metal check](../../apple/world/tests/metal_hosted.rs) waits for the first picture, loads a triangle with an embedded red PNG and checks the pixels in the picture that answers the load.

```sh
cargo run --manifest-path game/Cargo.toml -p exact-game-model-preview --example bake_shaders -- --contract macos preview.metal
cargo test --manifest-path game/Cargo.toml -p exact-apple-world --test metal_hosted preview_draws
```

Run the [Apple mount example](../../apple/world/tests/models.rs) to try the C worker and see two places share one texture layer.

```sh
cargo test --manifest-path game/Cargo.toml -p exact-apple-world --test models
```

Run the [native preview check](../3d/tests/late_models/places.rs) on a machine with a GPU.

```sh
cargo test --manifest-path game/Cargo.toml -p exact-game-3d --test suite native_world_steps_uploads_and_restores_before_drawing
```

## Pack static meshes for delivery

If a game embeds many rigid models, try packing each bake separately. Lantern Isle's crate has 1,008 vertices but only 15 distinct values on each position axis. The [runnable example](../asset-bake/tests/models/packing.rs) reduces its 42,600-byte bake to 10,132 bytes before compression. Run it from the repository root to compare every restored byte with the glTF bake.

```sh
cargo test --locked --manifest-path game/Cargo.toml -p exact-game-asset-bake --test all gltf::packing -- --nocapture
```

1. **In your game's `build.rs`**, pass the rigid record from `gltf::bake` to `pack`. Keep `exact-game-asset-bake` in build dependencies. Read each four-byte vertex field as a separate column of little-endian words. Using bits as keys keeps `-0.0` distinct from `0.0`. Vertices that share a position keep their own colours, normals and UVs.
2. **Keep the face order.** For each triangle `(a, b, c)`, store `(a − previous_a, b − a, c − a)` with wrapping `u32` subtraction. Start with `previous_a = 0` for each model. One repeating triangle pattern takes one dictionary entry even when its first vertex changes.
3. **Pack each column independently.** Assign slots in first-use order. A slot takes one byte for up to 256 entries and two bytes for up to 65,535. Skip the dictionary when it would save no bytes or overflow the count. Store wrapping differences between consecutive values and between consecutive slots. Group the low bytes together, then the next byte of each difference. This groups repeated bytes for Brotli.
4. **Index the archive by model.** Store the byte range, original length and whether you packed it. Both forms start with the same header. Give a separate collision hull its own range so a physics load can skip the render mesh.
5. **Load only the requested range.** For packed data, give `restore` that slice and a destination of the original length. It reconstructs the record and calls `ModelRecord::read`. Keep the destination alive while the model borrows it. For an original record, call `ModelRecord::read` directly.

The asset catalogue still names the original records. Keep the original when packing costs more. Compare compressed delivery including reader code, peak memory and time to first draw on the target. Reuse a destination buffer once the previous model's borrows end.

To measure your own rigid `.glb` files, use the same asset root as the game. Picture handles depend on paths relative to that root. Give an absolute path because Cargo runs the test in the crate directory.

```sh
EXACT_MODEL_CORPUS=/path/to/assets cargo test --locked --manifest-path game/Cargo.toml \
  -p exact-game-asset-bake --test all gltf::external_models_bake -- --ignored --exact --nocapture
```

`CORPUS_PACKING` counts each distinct baked model once and reports raw and packed bytes before compression. The test checks every restored record against its bake after timing the import. Pictures and the archive index are outside both totals.

## Catch a character walking in place

A walker can take a step to avoid a neighbour and step back on the next tick. Both steps advance the walk cycle, but the walker ends up where they started. Test how far the character gets along the route while the legs are moving.

On a straight stretch of the route, record the starting position and the direction of the lane. Each tick, pair the position after collision handling with the distance used to advance the walk cycle. In [the run example](#layer-a-gesture-over-a-run) this distance is `metres_per_tick`. Sum the increments because the clip position wraps at the end of a stride.

```rust
use exact_game_core::math::Vec3;

fn stalled(start: Vec3, lane: Vec3, steps: impl IntoIterator<Item = (Vec3, f32)>) -> bool {
    assert!(lane.length_squared() > 0.0, "choose a direction along the route");
    let mut end = start;
    let mut walked = 0.0;
    for (at, metres) in steps {
        end = at;
        walked += metres;
    }
    let progress = (end - start).dot(lane.normalize_or_zero());
    walked >= 0.5 && progress < walked * 0.25
}

let start = Vec3::ZERO;
let lane = Vec3::X * 5.0;
let blocked = (1..=60).map(|i| (Vec3::Z * ((i % 2) as f32 * 0.02), 0.02));
assert!(stalled(start, lane, blocked));
assert!(stalled(start, lane, [(Vec3::Z, 1.0)]));
assert!(stalled(start, lane, [(-Vec3::X, 1.0)]));
assert!(!stalled(start, lane, [(Vec3::Z * 0.1, 0.1)]));
let clear = (1..=60).map(|i| (Vec3::X * (i as f32 * 0.02), 0.02));
assert!(!stalled(start, lane, clear));
assert!(!stalled(start, lane, [(start, 0.0); 60]));

let turn = start + lane;
let detour = |forward: f32| {
    let side = 0.5 - forward;
    let at = turn + Vec3::Z * side;
    [(at, side), (at - Vec3::X * forward, forward)]
};
assert!(stalled(turn, -lane, detour(0.1)));
assert!(!stalled(turn, -lane, detour(0.125)));
```

Check one second at a time (60 ticks here). This example flags a stall when the walker covers at least half a metre but advances less than a quarter of that distance along the lane. Choose the limits for your route. On failure, log the character, tick and both distances.

Reset the check at each planned turn so a return trip cannot cancel the outward walk. Both detours on the way back cover half a metre. The first advances only 10 cm along the lane. The second advances 12.5 cm and passes.

## Layer a gesture over a run

To reach over one shoulder without breaking stride, export only root and leg curves in `run` and only upper-body curves in `reach`. Keep the distance into the current stride and the number of ticks since the reach began in the game’s own state. In this example a stride covers two metres, so the distance wraps at two. In `present`, emit the returned `Animate` beside `ModelLook`.

`seek` sets the position in units of `ONE` per clip tick. `set_rate` tells the renderer how far to advance the run between game ticks. The reach keeps the default rate of one clip tick per game tick.

```rust
use exact_game_3d::Animate;
use exact_game_clips::{Clip, Fading, FrameClips, Library, Mode, Playback, Playing, ONE};
use exact_game_core::Curve;

fn gesture(lib: &Library, metres: f32, metres_per_tick: f32, age: u32) -> Animate {
    let mut run = Playing::new(lib.id("run").unwrap(), Mode::Loop);
    let units_per_metre = lib.clip(run.clip()).length() as f32 * ONE as f32 / 2.0;
    run.seek((metres * units_per_metre) as u32);
    run.set_rate((metres_per_tick * units_per_metre) as i32);

    let mut reach = Playing::new(lib.id("reach").unwrap(), Mode::Once);
    reach.seek(age.min(lib.clip(reach.clip()).length()) * ONE as u32);
    let mix = Fading { from: run, elapsed: 32_768, ticks: 65_536, ease: Curve::Linear };
    Animate(FrameClips::read(lib, Playback::Fading(&reach, &mix)))
}

let run = Clip::build("run", 32).finish().unwrap();
let reach = Clip::build("reach", 12).finish().unwrap();
let lib = Library::new(vec![run, reach], vec![]).unwrap();
let Animate(clips) = gesture(&lib, 0.5, 0.125, 3);
let tick = ONE as u64;
for part in [0, tick - 1] {
    let mut pair = clips.at(part as f32 / tick as f32);
    let legs = pair.next().unwrap();
    let arms = pair.next().unwrap();
    assert_eq!(legs.position, 8 * tick + 2 * part);
    assert_eq!(arms.position, 3 * tick + part);
    for weight in [legs.weight, arms.weight] {
        assert!((weight - 0.5).abs() <= 1.0 / 65_536.0);
    }
}
```

The example uses a fade so the clips can run at different speeds. Each tick starts halfway through a long fade. The weights move by at most 1/65,536 between ticks and reset to 0.5 at the next tick. Keep the curves separate so this small change cannot move a joint.

`Animate` samples each node’s translation, rotation and scale separately. If only one clip with positive weight supplies a curve, it has full influence. If none does, that channel keeps its rest value. For a transition where both clips should affect the same joint, let the fade advance normally. For example, to fade from a run to a stop, key the legs at rest in `idle`. If you omit those curves, the legs keep running until the run weight reaches zero.

### Trace the clips on a joint and its parents

A wrist can keep swinging during a reach because the run still keys the wrist or one of its parents. In a test, [find the model and baked node](#check-a-boot-between-ticks), then call `trace_clips(sim.looks(), owner, rig, node)` after `renderer.advance`.

For a keyed instance, use the owner from `looks.instances::<ModelLook>()`. If you set the looks directly on an entity with `out.look`, pass `&Owner::Entity(entity)` as the second argument. Add `-- --show-output` to your `cargo test` command to see the trace when the test passes.

```rust
use exact_game_3d::Animate;
use exact_game_asset::{animation::AnimatedModel, model::NONE};
use exact_game_clips::ONE;
use exact_game_core::{Looks, Owner};

fn trace_clips(looks: &Looks, owner: &Owner, rig: AnimatedModel<'_>, mut node: u32) {
    let (Animate(clips), _) = looks.row::<Animate>(owner).expect("owner needs Animate");
    let mut active = Vec::new();
    for frame in clips.at(0.0_f32) {
        let clip = (0..rig.clip_count())
            .map(|i| rig.clip(i).unwrap())
            .find(|c| c.id == frame.id)
            .expect("clip missing from this model");
        assert_eq!(clip.length, frame.length, "clip length changed");
        if frame.weight > 0.0 {
            active.push((clip, frame.position as f64 / f64::from(ONE)));
        }
    }

    while node != NONE {
        let part = rig.node(node).unwrap();
        eprintln!("{node} {}", part.name);
        for (clip, tick) in &active {
            for (i, channel) in ["translation", "rotation", "scale"].into_iter().enumerate() {
                if !clip.curve(node, i as u32).unwrap().is_empty() {
                    eprintln!("  {channel} {} at tick {tick}", clip.name);
                }
            }
        }
        node = part.parent;
    }
}
```

At frame phase one the renderer reads the current `Animate` at offset zero. The trace lists each local channel keyed by a clip with positive weight. A key at rest counts. A channel with no entry keeps its rest value.

For example, if the wrist lists `rotation run at tick 8.25` and the shoulder lists `rotation reach at tick 3`, check whether the run should still turn the wrist. If the wrist should follow the shoulder alone, remove its rotation keys from the run.

## Turn a head from game state

To point a character’s head and eyes at something while an idle clip plays, emit `JointTurns` beside `ModelLook` and `Animate`. Each `JointTurn` names a node of the model file. Keep the angles in the game’s own state: they can come from input, from dialogue or from a tracked face.

```rust
use exact_game_3d::{JointTurn, JointTurns};
use exact_game_core::math::{Quat, Vec3};

fn face(yaw: f32, pitch: f32, gaze: Quat, tracked: f32) -> JointTurns {
    let turn = Quat::from_axis_angle(Vec3::Y, yaw) * Quat::from_axis_angle(Vec3::X, pitch);
    JointTurns::from([
        JointTurn::add("Neck", turn).weight(0.3 * tracked),
        JointTurn::add("Head", turn).weight(0.7 * tracked),
        JointTurn::replace("LeftEye", gaze).weight(tracked),
        JointTurn::replace("RightEye", gaze).weight(tracked),
    ])
}

let looks = face(0.4, -0.1, Quat::IDENTITY, 1.0);
assert_eq!(looks.0.len(), 4);
```

`add` turns the joint further from where the clip leaves it, about the joint’s own axes. `replace` sets its rotation relative to its parent, whatever the clip does. `weight` runs from 0, the clip alone, to 1, the whole turn. Lower it to 0 over a few ticks when tracking is lost. Turns apply in order, so one joint can take several. A joint’s children follow it, and so does a model attached with `AtJoint`.

Build the producer with `turned_models`, or with `turned_socket_models` when it also draws `AtJoint`, and add `joint_list()` to the game’s registration:

```rust
use exact_game_3d::{AnimationState, ModelAssets, Solids, Turned};
use exact_game_render_core::Renderer;

fn add_characters(renderer: &mut Renderer, assets: ModelAssets) -> AnimationState<Turned> {
    // Up to 8 characters of at most 160 nodes and joints together.
    let (solids, animation) = Solids::new().turned_models(assets, 8, 160).unwrap();
    renderer.add(solids);
    animation
}
```

Frames between two ticks mix the two poses, so a tracker slower than the display still moves the head smoothly. A joint named at only one of the two ticks eases to or from the clip. Adding or removing the whole look is a cut. To ease in from the clip, start with `JointTurns::default()`.

Without `Animate` the turns apply to the rest pose. The model must have a skin or a clip. The look report names what it cannot apply, and the other joints still turn:

- `A-joint-name`: the model has no node of that name.
- `A-joint-value`: a weight is outside 0 to 1, or a rotation is not finite or has no length. A look can report this and `A-joint-name` together.
- `A-joint-motion`: the model file has neither a skin nor a clip.

## Drive a face with morph targets

To move a face from a tracker, from dialogue or from a slider, emit `MorphWeights` beside `ModelLook`. Each entry names a morph target of the model file and gives its weight. Pair the tracker’s values, such as the 52 ARKit shapes, with the names in your model file:

```rust
use exact_game_3d::MorphWeights;

fn expression(tracked: &[(&'static str, f32)]) -> MorphWeights {
    tracked.iter().copied().collect()
}

let look = expression(&[("jawOpen", 0.6), ("eyeBlinkLeft", 1.0), ("eyeBlinkRight", 1.0)]);
assert_eq!(look.0.len(), 3);
```

A weight of 0 leaves the target out and 1 applies it whole. A value outside that range goes further than the target. A name sets the target on every mesh of the model that has it, so teeth and lashes follow the face.

A named weight replaces what the clip gives that target. A target you do not name follows the `Animate` clip if the clip has a weights channel for it. Otherwise it keeps the file’s default weight.

Build the producer with `morphed_models`, or with `morphed_socket_models` when it also draws `AtJoint`, and add `morph_list()` to the game’s registration. Name `Turned` as the type to draw [`JointTurns`](#turn-a-head-from-game-state) as well, or `()` to leave them out:

```rust
use exact_game_3d::{AnimationState, ModelAssets, Morphed, Solids, Turned};
use exact_game_render_core::Renderer;

fn add_faces(renderer: &mut Renderer, assets: ModelAssets) -> AnimationState<Morphed<Turned>> {
    // Up to 8 characters of at most 160 nodes and joints together.
    let (solids, animation) = Solids::new().morphed_models::<Turned>(assets, 8, 160).unwrap();
    renderer.add(solids);
    animation
}
```

The row count is for nodes and joints alone, as it is for `animated_models`. The builder adds the rows for the weights. To count them for a model with targets, read `MorphModel::read(&record)?.motion`. This producer also draws models without targets. The other producers refuse a model that has them, with `E0823`.

Frames between two ticks mix their weights. Adding or removing the whole look is a cut. To ease in from the clip, start with `MorphWeights::default()`. The deltas are added before skinning, so colour, depth, sun shadows and look reports all show the moved face.

Export the targets with `POSITION` and, for correct shading, `NORMAL`. If the mesh has no normals, each target gets flat ones and its `NORMAL` is ignored. `TANGENT` is always ignored. The bake takes names from the mesh’s `extras.targetNames`. Without that list a target’s name is its number, starting at `"0"`. Dense and sparse accessors both work. The record keeps only the vertices each target moves, at 20 bytes for each vertex and target, so 52 targets that each move about 12% of a 15,000-vertex head take 1.9 MB.

The bake refuses what it cannot keep:

- `A-model-morph-limit`: the model has more than 1,024 targets, counted once for each node that draws them, or its record passes 128 MiB.
- `A-model-morph`: a target changes something else, such as `COLOR_0`, or its names, weights or accessors do not match its mesh.

`morphed_models` returns `A-morph-capacity` when the vertices and targets of one catalogue need more than 64 MiB on the device. The look report names what it cannot apply, and the other targets still move:

- `A-morph-name`: the model has no target of that name.
- `A-morph-value`: a weight is not finite. A look can report this and `A-morph-name` together.
- `A-morph-targets`: the model file has no morph targets.

## Make a 3D scene look great

Every lit-3D feature is opt-in so a game pays only for what it enables:

- **Soft directional shadows & screen-space grounding:** `Shadows::new().quality(ShadowQuality::High)` upgrades sun cascades from 4-tap PCF to 12-tap IGN-rotated Vogel-disk PCF with UV-space receiver-plane depth bias (acne-free slopes) and 10% cascade cross-fading + outer fadeout; pair with opt-in `ContactShadows::sun(dir)` (`contact_shadows_list()`) and horizon-based GTAO `AmbientOcclusion` (`ao_list()`) to ground curbs, foliage, and architectural corners.

- **Procedural PBR surface patterns & animated water (`solids.effects()`, `effects_list()`):** `Material::pattern(SurfacePattern::{Stone, Brick, Planks, Shingles, Stucco, Cobble, Grass, Water}, scale_m, strength)` applies world-space triplanar albedo, roughness variation, and analytic bump normals (or animated dual-scroll ripple normals and caustics for `Water`) with zero external texture files.
- **Surface effects without patterns.** The `light_deck` example uses `solids.effects_without_patterns()` for clearcoat. This call selects the same shader and bake key as `solids.effects()` with no patterned materials. Registration panics if any of that producer's materials has a pattern other than `SurfacePattern::None`.

  To let the linker omit the pattern library, use `effects_without_patterns()` in place of `effects()` on every `Solids` producer that needs surface effects. Call it before `solids.translucency()` or `solids.dither_discard(...)`. Either enables pattern support if called first.
- **Optional half precision.** In a producer's WGSL, declare this alias at module scope. Use it for arithmetic whose values fit in half precision.

  ```wgsl
  alias shading = f32;

  fn tint(c: vec3<shading>) -> vec3<shading> { return c * shading(0.5); }
  ```

  Convert at the edges with `vec3<shading>(color)` and `vec3f(result)`. Keep bindings, overrides, and stage inputs and outputs at 32 bits. Keep bright light intensities in `f32` too. The largest finite half is 65,504.

  The renderer selects half precision on Metal devices that grant it, Vulkan devices with `shaderFloat16`, and WebGPU devices with `shader-f16`. The desktop wgpu fallback, the iOS simulator and devices without the feature use `f32`. Leave `enable f16;` to the renderer. The simulation never selects a precision.
- **Early depth tests for fragments that discard.** A GPU usually runs a fragment before its depth test when the fragment can `discard`, so a cutout behind a wall costs as much as one in view. A producer can force the test first:

  ```wgsl
  @fragment @early_depth_test(force)
  fn leaf(in: Leaf) -> @location(0) vec4f {
      if (textureSample(leaves, leaves_sampler, in.uv).a < 0.5) { discard; }
      return shade(in);
  }
  ```

  This changes the picture. A discarded pixel still writes depth, so whatever is drawn later behind the hole is hidden. Use it only where the pipeline does not write depth, or where nothing visible is drawn behind the holes afterwards. A forced fragment cannot write depth of its own.

  Metal, Vulkan, OpenGL ES 3.1 and Direct3D shaders keep the attribute. WebGPU has none, so a web page removes it, as does a desktop wgpu device without the feature. There, a pixel discarded in front of a later draw shows that draw. A fragment that does not discard, such as the foliage field's, is already tested first and gains nothing. Measure your own shader before you keep it.
- **Custom surface shaders (`solids.surface::<S>(&[material], textures)`):** implement `SurfaceShader` for `S` and define `fn surface(p: SurfaceInput, s: Surface) -> Surface` in its `WGSL` constant to change the linear albedo, world normal and roughness of the listed opaque `Shape` materials before lighting. Register the materials with `solids.material(...)` first, then call `surface` at most once per `Solids` producer, before `renderer.add(solids)`. Pass up to two linear RGBA8 `SurfaceTexture` values, which the shader reads as `surface_tex0` and `surface_tex1` in order. Sample them with `textureSampleGrad` and `surface_sampler`. Take the `vec2f` gradients from the same components of `p.dx` and `p.dy` as the texture coordinates, with the same scale (for example, `p.world.xz`, `p.dx.xz` and `p.dy.xz`). Return a unit normal, or `s` to leave a pixel unchanged.
- **Beveled, architectural & organic `Shape` builders:** `Shape::beveled_cuboid` (edges catch sun specular highlights), `Shape::arch`, `Shape::gable_roof`, `Shape::wedge`, `Shape::extrude_polygon`, `Shape::lathe`, `Shape::heightfield`, `Shape::grass_tuft` (baked root-to-tip AO ready for `.sway(...)` + `.translucency(...)`), `Shape::boulder` (deterministic displaced icosphere rock), `Shape::canopy` (multi-lobe organic foliage crown with upward-biased normals and interior-to-crown AO), and `Shape::ribbon` (miter-bevel-capped swept path ribbon for streams, roads, and banners).
- **Sky clouds, atmosphere & foliage translucency:** `Atmosphere::clouds = [coverage, softness, drift_speed, scale]` draws sunlit drifting clouds on the sky dome and reflects them in water and glossy surfaces (enabled automatically on `Lighting` presets). Combine with `Material::grid`, `Material::clearcoat`, `Material::sway`, `Material::rim`, `Material::surface_fx(SurfaceEffect::{Gold, Rainbow, Shocked})`, `solids.translucency()` + `Material::translucency(0.0..=1.0)` for backlit foliage/grass, and `solids.dither_discard(false)` to retain hardware early-Z / HSR on opaque surfaces.
- **Image-based lighting (`solids.ibl(map)`):** load an HDRI sky & GGX specular reflection map with `EnvironmentMap::from_bytes(bytes)?`.
- **Local lights, emissive tracks & 3D particles:** enable `solids.lamps()` for clustered `Lamp` and `Spot` lights (`lamp_list()`), `solids.glows()` for GPU-evaluated emissive `Glow` tracks (`glow_list()`), and add a `Particles3D` producer (`particles_list()`) for deterministic GPU `Emitter3D` bursts and streams.

```rust
use exact_game_3d::{
    Emitter3D, Glow, Lamp, Lighting, Material, ParticleBlend, ParticleShape, Particles3D, Shape,
    Solid, Solids, SpawnShape, Spot, SurfaceEffect, SurfacePattern,
};
use exact_game_core::math::{Pose, Vec3};
use exact_game_core::{Curve, GlobalOut, Phase, Tick, Track};
use exact_game_render_core::{Place, Renderer};

fn ground(x: f32, z: f32) -> f32 {
    0.02 * (x * x + z * z).min(40.0)
}

fn register_rich_scene(renderer: &mut Renderer) -> (Solid, Solid) {
    let mut solids = Solids::new();
    solids.effects();
    solids.translucency();
    solids.dither_discard(false);
    solids.lamps();
    solids.glows();
    let terrain = solids.shape(Shape::heightfield(16, 16, 40.0, 40.0, ground));
    let _wall = solids.shape(Shape::beveled_cuboid(Vec3::new(2.0, 1.0, 0.3), 0.06));
    let _arch = solids.shape(Shape::arch(2.0, 2.8, 0.35, 0.5, 16));
    let _roof = solids.shape(Shape::gable_roof(1.2, 1.1, 1.4, 0.2));
    let _pedestal = solids.shape(Shape::lathe(&[[0.4, 0.0], [0.25, 0.6], [0.38, 0.85]], 16));
    let grass = Shape::grass_tuft(8, 0.32, 0.48);
    let root = grass.vertices.iter().map(|v| v.position.y).reduce(f32::min);
    assert_eq!(root, Some(0.0));
    let tuft = solids.shape(grass);
    let _boulder = solids.shape(Shape::boulder(1.15, 2, 17));
    let _canopy = solids.shape(Shape::canopy(1.8, 2.2, 5, 42));
    let _stream = solids.shape(Shape::ribbon(
        &[
            Vec3::new(-6.0, 0.05, -2.0),
            Vec3::new(-1.0, 0.05, 0.5),
            Vec3::new(4.5, 0.05, -1.2),
        ],
        0.55,
        0.08,
    ));
    let stone = solids.material(
        Material::new([0.66, 0.60, 0.51])
            .roughness(0.84)
            .pattern(SurfacePattern::Stone, 1.25, 0.75),
    );
    let _water = solids.material(
        Material::new([0.07, 0.32, 0.42])
            .roughness(0.08)
            .clearcoat(0.92)
            .pattern(SurfacePattern::Water, 1.0, 0.90),
    );
    let foliage = solids.material(
        Material::new([0.22, 0.44, 0.14])
            .roughness(0.74)
            .sway(0.10)
            .translucency(0.65),
    );
    let _gilded = solids.material(
        Material::new([0.90, 0.72, 0.28])
            .metallic(0.85)
            .roughness(0.25)
            .surface_fx(SurfaceEffect::Gold),
    );
    renderer.add(solids);
    renderer.add(Particles3D::new());

    let _lamp = Lamp::new([1.0, 0.68, 0.30], 24_000.0, 10.0);
    let _spot = Spot::new([1.0, 0.92, 0.78], 40_000.0, 14.0, 0.25, 0.45);
    let _glow = Glow::new(Track {
        value: [0.0; 3],
        target: [60_000.0, 32_000.0, 10_000.0],
        start: Tick(0),
        phase: Phase::ZERO,
        ticks: 30,
        curve: Curve::EaseOut,
    });
    let _embers = Emitter3D::stream(32, 7)
        .life(0.8, 1.8)
        .spawn(SpawnShape::Sphere(0.35))
        .velocity(Vec3::new(0.0, 1.4, 0.0), 0.35)
        .colour([1.0, 0.75, 0.25, 0.9], [1.0, 0.25, 0.05, 0.0])
        .size(0.10, 0.02)
        .shape(ParticleShape::Sparkle)
        .blend(ParticleBlend::Additive);
    (Solid::new(terrain, stone), Solid::new(tuft, foliage))
}

fn clumps() -> [(&'static str, Place); 2] {
    [("low", 0.0), ("high", 5.0)].map(|(key, x)| {
        let translation = Vec3::new(x, ground(x, 0.0), 0.0);
        (key, Place(Pose { translation, ..Pose::IDENTITY }))
    })
}

fn present_grass(out: &mut GlobalOut<'_>, terrain: &Solid, tuft: &Solid) {
    Lighting::day().shadows(false).present_with_atmosphere(out);
    out.instance("slope").look(terrain.clone());
    for (key, place) in clumps() {
        out.instance(key).look(place).look(tuft.clone());
    }
}

let mut renderer = Renderer::for_post(Default::default(), 1, 1);
let (terrain, tuft) = register_rich_scene(&mut renderer);
assert_eq!(clumps().map(|(_, place)| place.0.translation.y), [0.0, 0.5]);
```

To keep grass rooted on a slope, place each clump at ground level. The two clumps above sit on grid vertices at heights 0 and 0.5 m. Between vertices, use the height of the terrain triangle because the mesh can sit above or below the curve returned by `ground`. Both have roots at local Y = 0, where wind has no effect. Keep clumps small on steep ground because each has a flat base.

Register `exact_game_3d::list()`, `exact_game_3d::effects_list()` and `exact_game_render_core::list()` for the solids and lighting, atmosphere and placement. Call `present_grass(out, &terrain, &tuft)` in the global presentation scope.

Wind uses the instance origin’s X and Z for phase. Bend grows with positive local height as `y * sqrt(y)`. Baking the whole hillside into one mesh gives every blade the same phase and makes uphill roots bend. A shorter `Shape::grass_tuft` bends less. Shrinking a tuft with `Place` leaves the wind offset unchanged, so reduce `Material::sway` if needed.

To iterate visually without opening a window, run `cargo run -- --held --ticks 60 --screenshot frame.png` and inspect the rendered PNG directly.

## See which surfaces a post effect reaches

A wet paving effect can paint a bright stripe across a wall that passes
through the same height as the ground. To see which pixels the effect
selects, temporarily use its blend weight to tint the scene magenta.
Capture the same tick and camera angle with each mask.

For example, take a custom `Effect` that reads depth and computes each
pixel's world position from `post_world_ray`, as in the
[ripple](#draw-a-ripple-at-a-world-position). Name that position `world`.
This example uses Y up and paving within 5 cm of zero. The cross product
of changes in position across neighbouring pixels estimates the surface
normal. Compute it before branching on depth so all neighbours take part.
The position is finite even for sky pixels, so exclude them from the mask.

```wgsl
let face = cross(dpdx(world), dpdy(world));
let flatness = abs(face.y) / max(length(face), 1e-8);
let band = select(0.0, 1.0, depth.x > 0.0 && abs(world.y) < 0.05);
let wet = band * smoothstep(0.6, 0.9, flatness);
let tint = vec3f(colour.a, 0.0, colour.a);
return vec4f(mix(colour.rgb * 0.25, tint, wet), colour.a);
```

Try `band` in place of `wet` in the last line. The wall lights up along
with the paving. Switch back to `wet` and the stripe disappears. Use that
same weight when you restore the reflection. The estimate can be unreliable
at silhouettes and cannot distinguish materials on equally flat surfaces.

## Compare several shots from one replay

With `--grouped`, the inspector advances one simulation and reuses the GPU resources. This example draws ticks 30 and 90 once each. The report compares `early` with `late`, then `again` with `early`. Both names for tick 90 get their own files.

```sh
./game inspect --grouped --report --size 1280x720 \
  --shot late:90 --shot early:30 --shot again:90
```

To replay the same input at every shot, append the script path to each name and tick, as in `--shot late:90:turn.script --shot early:30:turn.script`. Each shot shows the events through its tick, and events on that tick run before capture. A key can stay down across a shot. The last event must be at or before the latest shot. Without `--grouped` each shot is a separate run, and it refuses a script that continues past its tick. With `--ticks 10,20,30 --input turn.script`, the first shot still runs without input.

Each script path gets its own host. Shots without a script share another. Each `--playtest` save always opens separately. If the host keeps a persistent save, omit `--grouped`.

For a pixel comparison, use the same set of capture ticks on both runs. Earlier draws can affect later pixels even when the world hashes match. Reusing GPU resources can also change command digests. Omit `--grouped` to isolate each shot from earlier draws. Each shot then needs a script that ends by its tick.

## Find the closest pass in an animation

A boot can clear both ends of a moving rail and still catch its toe in the middle.
In a replay test, advance the renderer one tick at a time. Call
[`sample_boot`](#check-a-boot-between-ticks) once for the toe and once for each
end of the rail. If a second character carries the rail, sample its ends on
that character. Compare the three world positions at the same tick and phase.

Project the toe onto the rail’s centre line. Clamp the fraction so that a toe
beyond either end is measured against that end. Keep the smallest gap and
where it occurred so you can replay that pose. Here the rail rises as the toe
dips, bringing them closest halfway through tick 7.

```rust
use exact_game_core::{math::Vec3, Tick};
fn rail_gap(toe: Vec3, a: Vec3, b: Vec3) -> f32 {
    let edge = b - a;
    let offset = toe - a;
    let length2 = edge.length_squared();
    assert!(length2 > 0.0, "the rail needs two distinct ends");
    let along = (offset.dot(edge) / length2).clamp(0.0, 1.0);
    (offset - edge * along).length()
}
for x in [-2.0, 2.0] {
    assert_eq!(rail_gap(Vec3::X * x, -Vec3::X, Vec3::X), 1.0);
}
// sample_boot returns each point’s positions at phases 0, 0.5 and 1.
let toe = [Vec3::Y, Vec3::new(0.5, 0.625, 0.0), Vec3::Y];
let centre = [Vec3::ZERO, Vec3::Y * 0.5, Vec3::ZERO];
let a = centre.map(|v| v - Vec3::X);
let b = centre.map(|v| v + Vec3::X);
let motion = [
    (Tick(6), [Vec3::Y; 3], [-Vec3::X; 3], [Vec3::X; 3]),
    (Tick(7), toe, a, b),
];
let mut closest = (f32::INFINITY, Tick(0), 0.0);
for (tick, toe, a, b) in motion {
    for (i, phase) in [0.0_f32, 0.5, 1.0].into_iter().enumerate() {
        let gap = rail_gap(toe[i], a[i], b[i]);
        if gap < closest.0 {
            closest = (gap, tick, phase);
        }
    }
}
let (gap, tick, phase) = closest;
assert!(gap > 0.1, "toe to rail {gap} m at {tick:?}, phase {phase}");
assert_eq!(closest, (0.125, Tick(7), 0.5));
```

Choose the threshold in world units to cover the rail radius and the clearance
the toe needs. Repeat for the heel and sole. A closer pass can occur between
samples. For a fast swing, sample more phases with `AnimationState::node`
because joining the two tick positions with a straight line can miss the arc.

## Check a boot between ticks

After `renderer.advance`, sample a point on the sole at the start, middle and end of a tick. This test follows one world instance with a `Place` that moves continuously and keeps a positive scale. Pass the loaded catalogue and records, the character’s `Model`, a node name such as `"Boot.R"` and the sole’s offset in that node’s local coordinates.

```rust
use exact_game_3d::{AnimationState, ModelLook};
use exact_game_asset::{animation::AnimatedModel, Catalogue, Model};
use exact_game_core::{math::{Lerp, Vec3}, Sim};
use exact_game_render_core::Place;

fn unique<T>(mut matches: impl Iterator<Item = T>) -> Option<T> {
    let first = matches.next()?;
    matches.next().is_none().then_some(first)
}

fn sample_boot(
    sim: &Sim, animation: &AnimationState, catalogue: &Catalogue<'_>,
    records: &[(u64, &[u8])], model: Model, name: &str, offset: Vec3,
) -> [Vec3; 3] {
    let looks = sim.looks();
    let (owner, _) = unique(looks.instances::<ModelLook>().filter(|(_, l)| l.model == model))
        .expect("expected one instance of the character model");
    let digest = catalogue.find(model.0).unwrap().digest;
    let (_, bytes) = records.iter().find(|(d, _)| *d == digest).unwrap();
    let rig = AnimatedModel::read(bytes).unwrap();
    let node = unique((0..rig.node_count()).filter(|&i| rig.node(i).unwrap().name == name))
        .expect("expected one node with that name on the character");

    let (now, before) = looks.row::<Place>(owner).unwrap();
    let start = before.unwrap_or(now).0.admitted();
    [0.0, 0.5, 1.0].map(|phase| {
        let boot = animation.node(None, owner, (sim.tick(), phase), node).unwrap();
        start.lerp(now.0.admitted(), phase).transform(boot.point(offset))
    })
}

assert_eq!(unique([3].into_iter()), Some(3));
assert_eq!(unique([3, 5].into_iter()), None);
```

`AnimationState::node` takes the baked node index. A skin’s joint index, the source glTF index or a different model’s node of the same name can all point elsewhere. If several characters share a model, use a game-specific look to select the character before calling `unique`. For a view instance, pair `view.looks()` with `Some(view.id())`.

Check the sole’s height above ground midway through a swing. Seeking each tick with `Playing::set_rate(0)` holds the previous animation pose until phase one even as the owner moves. Keep gameplay contact checks in the simulation.

## Draw a cable between two animated characters

`AtJoint` follows one host. For a cable held by two characters, sample both
grips in `Producer::frame`. A hand can swing in an arc between ticks. Moving
the cable end along a straight line between tick positions misses that arc.

Give each character’s world instance a `CableEnd` look with its end number
(0 or 1), model and grip offset in the hand node’s local coordinates.
Pass the `AnimationState` from `Solids::animated_models` to your cable producer.
In `Producer::register`, call `r.look::<CableEnd>()` and reserve two `vec4f` values with
`r.frame_buffer(5, 32, exact_gpu_device::Stages::Vertex)`.

In `Producer::sync`, process `changes.of::<CableEnd>()` for the world
(`out.view().is_none()`). [Look up the node](#check-a-boot-between-ticks)
on the character’s model when it first appears or changes. Store a `Grip` for
each end and subscribe to its pose with `out.set(owner, 0, Draw::new(end).told_pose())`.
When the look disappears, clear the grip for that owner and call `out.remove(owner, 0)`.

When a change of scale mirrors a character, `Solids` uses the new scale
for the whole tick. It does the same when the character flips back.
Keep interpolating position and rotation so the cable stays in the hand.

```rust
use exact_game_3d::AnimationState;
use exact_game_core::{math::{Lerp, Pose, Vec3}, Owner};
use exact_game_render_core::{FrameAt, FrameData};

struct Grip {
    owner: Owner,
    node: u32,
    offset: Vec3,
}

fn character_pose(before: Pose, now: Pose, phase: f32) -> Pose {
    let mirrored = |s: Vec3| (s.x < 0.) ^ (s.y < 0.) ^ (s.z < 0.);
    let mut pose = before.lerp(now, phase);
    if mirrored(before.scale) != mirrored(now.scale) {
        pose.scale = now.scale;
    }
    pose
}

fn cable_ends(points: [Option<Vec3>; 2]) -> [f32; 8] {
    match points {
        [Some(a), Some(b)] => [a.x, a.y, a.z, 1., b.x, b.y, b.z, 1.],
        _ => [0.; 8],
    }
}

fn write_cable(
    animation: &AnimationState, at: &FrameAt, data: &mut FrameData<'_>,
    grips: &[Option<Grip>; 2],
) {
    let point = |grip: &Option<Grip>| {
        let grip = grip.as_ref()?;
        let (before, now) = data.pair(None, &grip.owner, 0)?;
        let joint = animation.node(None, &grip.owner, (at.tick, at.phase), grip.node)?;
        Some(character_pose(before, now, at.phase).transform(joint.point(grip.offset)))
    };
    let ends = cable_ends(grips.each_ref().map(point));
    data.write(5, 0, ends.map(f32::to_le_bytes).as_flattened());
}

let mut now = Pose::IDENTITY;
now.translation = Vec3::X * 6.;
now.scale.x = -1.;
let grip = character_pose(Pose::IDENTITY, now, 0.5).transform(Vec3::X);
assert_eq!(grip, Vec3::X * 2.);
now.scale.x = 3.;
assert_eq!(character_pose(Pose::IDENTITY, now, 0.5).scale.x, 2.);

assert_eq!(cable_ends([Some(grip), Some(Vec3::Y)]), [2., 0., 0., 1., 0., 1., 0., 1.]);
assert_eq!(cable_ends([Some(grip), None]), [0.; 8]);
assert_eq!(cable_ends([None, Some(grip)]), [0.; 8]);
```

Register a strip of triangles with a linear colour pipeline for the lit scene.
In `Producer::draw`, use `pass.draw(batch.clone().keys(0..1))` so only end 0
draws the strip. The renderer plans the draw before calling `frame`, so call
`write_cable` even when a grip is missing. In the vertex shader, read group 1,
binding 5. Collapse the strip to a point if the first value’s `w` is zero.
Otherwise, interpolate between the two world positions along the strip.
For a sag of `s` metres at the middle, subtract `4 * s * t * (1 - t)` from
world Y as `t` goes from 0 to 1. Both ends stay on the grips.

## Trace both hands through a swing

A trail behind a two-handed tool needs both wrists at several moments,
including moments in earlier ticks. `AnimationState::node` reads the tick
on screen. For other times, sample the clips yourself. This leaves the
drawn pose alone.

Both arms share the hips and chest, so list each node on the way to the wrists
once. A record numbers each parent before its children, so sorting the list puts
parents first. Build it once for each model. Then sample only those nodes at each
time.

```rust
use exact_game_asset::{Refused, animation::AnimatedModel, model::NONE, skeleton::Matrix};
use exact_game_clips::FrameClips;
use exact_game_clips_indexed::{InPlay, sample_nodes};
use exact_game_core::math::Pose;

/// A node and the place of its parent in the same list.
type Step = (u32, Option<usize>);

fn path_to(parent: impl Fn(u32) -> u32, wanted: &[u32]) -> Vec<Step> {
    let mut nodes = Vec::new();
    for &node in wanted {
        let mut at = node;
        while at != NONE {
            nodes.push(at);
            at = parent(at);
        }
    }
    nodes.sort_unstable();
    nodes.dedup();
    let place = |node| nodes.binary_search(&node).ok();
    nodes.iter().map(|&n| (n, place(parent(n)))).collect()
}

/// Writes one matrix per step for the first phase, then for the next phase.
fn trace(
    rig: AnimatedModel<'_>,
    path: &[Step],
    clips: &FrameClips,
    phases: &[f32],
    out: &mut [Matrix],
) -> Result<(), Refused> {
    if path.len().checked_mul(phases.len()) != Some(out.len()) {
        return Err(Refused::Length);
    }
    if !phases.iter().all(|phase| (0.0..=1.0).contains(phase)) {
        return Err(Refused::Field);
    }
    let unused = InPlay {
        clip: rig.clip(0).ok_or(Refused::Absent)?,
        position: 0,
        weight: 0.0,
    };
    let mut playing = [unused; 3];
    for (slot, clip) in playing.iter_mut().zip(clips.at(0.0_f32)) {
        let art = (0..rig.clip_count())
            .filter_map(|i| rig.clip(i))
            .find(|art| art.id == clip.id)
            .ok_or(Refused::Absent)?;
        *slot = InPlay::paired(art, clip.id, clip.length, 0, 0.0)?;
    }
    for (k, &phase) in phases.iter().enumerate() {
        let out = &mut out[k * path.len()..][..path.len()];
        for (slot, clip) in playing.iter_mut().zip(clips.at(phase)) {
            (slot.position, slot.weight) = (clip.position, clip.weight);
        }
        for (i, &(node, parent)) in path.iter().enumerate() {
            let mut local = [Pose::IDENTITY];
            sample_nodes(rig, &playing, node, &mut local)?;
            let local = Matrix::of(local[0]);
            let matrix = parent.map_or(local, |p| out[p].times(local));
            if !matrix.0.iter().flatten().all(|v| v.is_finite()) {
                return Err(Refused::Field);
            }
            out[i] = matrix;
        }
    }
    Ok(())
}

// Hips 0 and chest 1 carry one arm at 2 and 3 and the other at 5 and 6.
let parents = [NONE, 0, 1, 2, 3, 1, 5, 6];
let path = path_to(|node| parents[node as usize], &[3, 6]);
assert_eq!(path, [(0, None), (1, Some(0)), (2, Some(1)), (3, Some(2)), (5, Some(1)), (6, Some(4))]);
```

Keep a copy of the model’s record before you pass its bytes to
`ModelArrival::record`, which takes them. Open the copy once with
`OwnedAnimatedModel::read`. Its `view()` returns the rig without checking the
record again. The copy costs the size of the record in memory.

[Find the wrists by name](#check-a-boot-between-ticks) and pass
`|node| rig.parent(node).unwrap()` to `path_to`. For each wrist, save its place
in the list with `let wrist_place = path.iter().position(|step| step.0 == wrist).unwrap();`.

For each tick of the trail, keep the `FrameClips` that `present` gave to
`Animate` and the character’s placement. For an instance, that is
`place.0.admitted()` from its `Place`. For an entity, `FrameData::pair` gives the
placements before and after the tick on screen. When a tick leaves a value
unchanged, keep the last one again. If the renderer skips ticks, start a new
trail at the gap. To capture every tick in a replay, advance one tick at a time.

To sample every quarter tick, give `out` room for exactly `4 * path.len()`
matrices and call `trace(rig, &path, &previous, &[0.0, 0.25, 0.5, 0.75], &mut out)?`.
Here `previous` holds the previous tick’s clips, which the renderer plays
between ticks. At phase 1 the renderer shows the current clips at phase 0.
After a cut to another clip, advancing the previous clips to phase 1 would
give the wrong pose. A new character holds its first pose until the next tick.

For sample `k`, read `out[k * path.len() + wrist_place]`. Reuse `out` between
frames and `trace` allocates nothing. Discard the batch on error. Even finite
scales can overflow when you combine parent and child transforms.

Each matrix is in the model’s space. Transform a grip offset with
`Matrix::point`, then with the character’s placement. For a trail that stays
behind in the world, blend the placements you kept for that tick and the next
with `character_pose` from
[Draw a cable](#draw-a-cable-between-two-animated-characters). For a trail that
moves with the character, use the current placement for every time.

These curves are art, so changing them leaves the simulation hash unchanged. If a
swing decides a hit, key the tip as a `Vec3` channel of a clip in the game’s
`Library`. The tick can then read it at any phase with the `sample` method of
`Playing`, `Fading` or `Blending`. In a test, compare that channel with `trace` so
the two stay in step.

## Check the delivered pixels

A scenario can check an entity's projected size with `Look::entity(entity, 0).inside_view().at_least(width, height)`. Attach the game's producers to its renderer as in [Testing a game](../GUIDE.md#13-testing-a-game). To check actual pixels as well, pass a normal held command to the native runner.

```rust
use exact_game_core::Game;
use exact_game_native::{held, Command, Options};

fn check_parcel<G: Game>(options: &Options<G>, input: &str, parcel: [u32; 2]) -> Result<(), String> {
    let flags = ["--held", "--ticks", "231", "--input", input, "--screenshot", "delivery.png"];
    let command = Command::parse(flags.map(String::from))?;
    let (mut world, drawn) = held::run(options, &command)?;
    let [width, height] = drawn.report.pixels;
    let rgba = drawn.picture.as_deref().expect("screenshot requested");
    assert_eq!(rgba.len(), (width * height * 4) as usize);
    let [x, y] = parcel;
    assert!(x < width && y < height);
    let i = (4 * (y * width + x)) as usize;
    let [r, g, b] = [rgba[i], rgba[i + 1], rgba[i + 2]];
    assert!(r > 170 && r > g.saturating_add(30) && g > b.saturating_add(25), "gold parcel");
    held::write(&command, &mut world, &drawn)?;
    Ok(())
}
```

Choose a pixel inside the expected parcel at the held viewport size. Check the colour of the parcel and its carrier in a region around their destination, and the carrier's absence at its starting location. Use `world.sim()` to inspect the same simulation.

`held::run` returns the pixels in memory. Borrow them with `as_deref()` so `held::write` can still use `drawn` to write `delivery.png` in the current folder. Omit `held::write` if you only want to check the pixels. It also writes the files for `--report`, `--frames` and `--save`. The command line calls it after every held run.

On Linux, “no adapter” can mean the Vulkan loader or driver is missing from the process's search path. An existing software Vulkan installation also works headlessly. Put its loader directory on `LD_LIBRARY_PATH` and point `VK_ICD_FILENAMES` at its ICD JSON for the run.

## Time GPU passes in a held run

To time the GPU passes in a native held run, add `--gpu-timings` to `--report` without `--window`. From the repository root, this draws Baths twice at tick 1 and captures tick 2.

```sh
printf '1 draw 0.25\n1 draw 0.75\n' > draws.txt
cargo run --manifest-path game/Cargo.toml -p exact-game-greybox --example baths -- \
  --held --ticks 2 --input draws.txt --report shot.json --gpu-timings --screenshot shot.png
```

Each `frames[]` entry pairs its tick, phase and digest with `gpu_timings`. Identify the work by `generation` and `submission`. Each pass has a number (`pass`), a `name` and a duration in `nanos`. Names can repeat. Full-screen effects use the fragment entry point and include the scratch target for multi-resolution steps.

On Apple GPUs, wgpu times each render pass from the start of vertex processing to the end of fragment processing. These intervals can overlap. Compare the same pass across runs, since adding durations can double-count shared time.

On wgpu, each frame records the timing pool just before submission. `busy_slots` counts slots still held for sampling or readback. `slot_capacity` starts at eight and falls if a failed resolve or map retires a slot. `completed_submission` is the highest timed submission in this generation that a poll has confirmed complete, or `null` before the first confirmation. This lower bound can lag the GPU. On Metal, a completed draw can still hold a slot while its counters resolve. Executors without pool diagnostics omit these fields.

A null duration has a `status`.

- `unsupported` means the device ran without timestamp queries.
- `missing` means the reply had not arrived by capture.
- `unavailable` carries a `reason`. With `slots_exhausted`, the draw continued without a free slot. With `unusable_result`, the reply supplied no usable duration, for example after a counter error or a failed readback.

A full pool explains a skipped sample. It cannot tell you what caused a slow host frame.

By default the host polls normally between captures, without extra screenshots or waits. At capture it allows up to 100 ms for outstanding work after the pixels arrive. Timing adds GPU work and report storage proportional to the passes drawn. Pass durations exclude simulation, display pacing and screenshot readback.

For consecutive pass profiles on wgpu, add `--wait-for-gpu-slot`. This example draws 1,215 scripted frames and takes one final screenshot.

```sh
awk 'BEGIN { for (t = 120; t <= 2548; t += 2) print t, "draw 1" }' > flight.script
cargo run --release --manifest-path game/Cargo.toml -p exact-game-greybox --example baths -- \
  --held --ticks 2550 --size 1920x1080 --input flight.script --report report.json \
  --gpu-timings --wait-for-gpu-slot --screenshot end.png --hash
```

Before a draw with a full pool, the host polls for a free slot for up to one second. If the deadline expires or all slots have retired, the draw proceeds and any gaps keep their usual status and reason. The pool snapshot reflects the slots available at submission, after the wait.

**Do not measure frame cadence with this option.** Every `gpu_timings` record carries `cadence_valid: false`. Sum `slot_wait_nanos` for the host time spent waiting for slots, including polling. This excludes other profiling costs. To measure total overhead, time the built executable with the same script and output options, once with both timing flags and once with neither.

### Time a producer in a shared pass

Add `--gpu-producer NAME` once per registered name. To time terrain in Approaching Storm’s four-sample scene, reuse `draws.txt` from the two-draw example.

```sh
cargo run --release --manifest-path game/Cargo.toml -p exact-game-storm --example msaa -- \
  --held --ticks 2 --input draws.txt --report storm.json --screenshot storm.png \
  --gpu-timings --wait-for-gpu-slot --gpu-producer procedural-terrain
```

`--wait-for-gpu-slot` can stall the host, so this run cannot measure frame cadence. If a range reports `"reason":"slots_exhausted"`, the draw ran without a free timestamp slot. This can happen even with waiting enabled.

Find `post.scene` in each frame’s `gpu_timings.passes`. Its `producer_ranges` lists the selected runs in draw order. Identify a run by generation, submission, original pass number and `range`. This zero-based index counts where producers first bind their draw state, so a selection can skip numbers. Each run carries the registration index (`producer_id`) and name (`producer`). A producer can recur after another producer’s draws. A name selects every registration with that name. Unknown names are refused and a producer that drew nothing has no range.

Check `samples` on the range. It gives the actual sample count for that pass. For example, `post.scene` uses four in this fixture while the depth prepass uses one. Read `method` before comparing `nanos`.

- `split_pass` times a separate diagnostic pass for this run. The original pass keeps its number and name, with a null duration and `reason` of `split_pass`. Its original interval no longer exists. Each cut stores and reloads every colour and depth sample. Only the last run resolves multisampled colour into the single-sample target.
- `whole_pass` reuses the pass duration when only that producer drew.
- `unsupported` leaves the pass intact and the range duration null. The `reason` identifies absent timestamp support (`timestamp_queries`), a tiled pass (`tiled_pass`), an integer grid (`integer_grid`) or multisampled attachments that cannot survive a split (`transient_msaa`). Timed ranges use the same missing and unavailable statuses as passes.

These are pass-boundary measurements. Splitting adds timestamp queries, attachment stores and loads, and can change overlap and scheduling. The first run includes the initial clear, if any. The final run includes the resolve, if any. At four samples each extra store and load moves four values per pixel per attachment. Keep the same selection across comparisons. Adding the durations cannot recover the original pass time. Storing and reloading intermediate colour can also change rounding. The frame digest and workload describe the instrumented commands. Omit `--gpu-producer` for pixel comparisons, original batching and whole-scene timing.

## Ship a Mac game

From a standalone game on macOS, run `./game ship --mac`. It tests and proves the game, verifies the Metal shaders and renders the signed app at tick 2. The last lines give the preview and zip paths. Each success creates a new directory so a failed edit leaves the previous game playable. The app is signed for local testing without notarization.

Keep the starter’s `TheGame`, `SEED`, default arguments and `exact_game_native::run` entry. Use the same producers on the page and in the player. The command packages compiled game data and the registered shaders. Keep local Cargo packages in the game’s directory and name them by relative paths. Draw part of the game by tick 2, because a preview of one colour is refused. Games that load external files or change producers after startup need their own packaging. Check later scenes by playing the extracted app or using its held inputs.
