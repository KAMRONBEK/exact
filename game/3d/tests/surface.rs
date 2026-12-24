use crate::{device, scene};
use exact_game_3d::{
    Lighting, Material, MaterialId, Shadows, Shape, ShapeId, Solid, Solids, SurfaceShader,
    SurfaceTexture,
};
use exact_game_core::math::{Pose, Vec3};
use exact_game_core::*;
use exact_game_post::{post, Grade, ToneMap, ViewPost};
use exact_game_render_core::Renderer;
use exact_gpu_device::Command;

struct Rock;
impl Game for Rock {
    type Args = ();
    fn registration() -> Registration {
        Registration::new()
            .list(exact_game_3d::list())
            .list(exact_game_3d::effects_list())
            .list(exact_game_post::list())
    }
    fn setup(w: &mut World, _: &()) {
        w.spawn(Transform(Pose::IDENTITY));
    }
    fn tick(_: &mut World, _: &Input, _: &()) {}
    fn present(w: &Read, p: &mut Present, _: &Settings) {
        p.global(|out| Lighting::day().present_with_atmosphere(out));
        p.each::<Transform>(w, |_, _, out| {
            out.look(Solid::new(ShapeId(0), MaterialId(0)).base([0.7, 0.6, 0.5, 1.0]));
        });
    }
    fn view(_: &Read, v: &mut ViewTick) {
        v.camera(Camera::new(
            Pose {
                translation: Vec3::Z * 4.0,
                ..Pose::IDENTITY
            },
            Lens::orthographic(3.0),
        ));
        v.post(Grade {
            exposure: Lighting::day().exposure,
            ..Grade::default()
        });
        v.post(exact_game_post::Outline::default());
        v.post(ToneMap::default());
    }
}

fn render(configure: impl FnOnce(&mut Solids)) -> (Vec<u8>, String) {
    let mut sim = Sim::new::<Rock>((), 1, Identity::default()).unwrap();
    let mut view = View::new(
        ViewId(0),
        Size {
            width: scene::SIZE[0] as f32,
            height: scene::SIZE[1] as f32,
        },
        1.0,
    )
    .lit();
    let mut solids = Solids::new();
    solids.shape(Shape::boulder(1.0, 3, 42));
    solids.material(Material::new([0.5; 3]).roughness(0.8));
    solids.material(Material::new([0.2; 3]));
    solids.effects();
    solids.shadows(Shadows::new().size(128).distance(10.0).cascades(1));
    configure(&mut solids);
    let mut renderer = Renderer::new(Default::default(), 1, 1);
    renderer.add(solids);
    renderer.add(post!(lit; builtins));
    let shader = renderer.shaders().remove(0).text;
    renderer.advance(&mut sim, &mut [&mut view], 2, &Settings::default());
    let frame = scene::draw(&sim, &view, &mut renderer, 1.0, true);
    let mut colour = false;
    let mut draws = [0; 2];
    for command in &frame.commands {
        match command {
            Command::BeginRenderPass(pass) => colour = !pass.colors.is_empty(),
            Command::DrawIndexed(..) => draws[colour as usize] += 1,
            _ => {}
        }
    }
    assert_eq!(draws, [2, 1]);
    let pixels = device::draw(&mut device::device().expect("GPU adapter"), &[frame]).remove(0);
    (pixels, shader)
}

struct IdentitySurface;
impl SurfaceShader for IdentitySurface {
    const WGSL: &'static str = "fn surface(p: SurfaceInput, s: Surface) -> Surface { return s; }";
}

struct Grain;
impl SurfaceShader for Grain {
    const WGSL: &'static str = r#"
fn surface(p: SurfaceInput, s: Surface) -> Surface {
    let uv = p.world.xy * 128.0;
    let dx = p.dx.xy * 128.0;
    let dy = p.dy.xy * 128.0;
    let a = textureSampleGrad(surface_tex0, surface_sampler, uv, dx, dy);
    let b = textureSampleGrad(surface_tex1, surface_sampler, uv, dx, dy);
    return Surface(s.albedo * a.rgb, mix(s.normal, vec3f(0.0, 1.0, 0.0), b.g), b.a);
}"#;
}

fn grain(a: [u8; 4], b: [u8; 4]) -> Vec<SurfaceTexture> {
    [a, b]
        .map(|rgba| SurfaceTexture {
            size: [2, 2],
            levels: vec![vec![0; 16], rgba.to_vec()],
        })
        .into()
}

#[test]
fn opaque_surface() {
    // Digest of the daylight, dither and single-cascade shader before surface support.
    let (plain, shader) = render(|_| {});
    assert_eq!(data::fnv1a(shader.as_bytes()), 15_282_870_908_998_391_941);
    let (identity, _) = render(|s| s.surface::<IdentitySurface>(&[MaterialId(0)], vec![]));
    assert!(plain == identity, "identity changed daylight shading");
    let white = [255; 4];
    let flat = [0, 0, 0, 204];
    let draw = |id, a, b| render(|s| s.surface::<Grain>(&[MaterialId(id)], grain(a, b))).0;
    assert!(
        plain == draw(1, [0; 4], [0; 4]),
        "unselected material changed"
    );
    assert!(
        plain == draw(0, white, flat),
        "minification missed the white mip"
    );
    assert!(plain != draw(0, [0; 4], flat), "albedo ignored");
    assert!(plain != draw(0, white, [0, 255, 0, 204]), "normal ignored");
    assert!(plain != draw(0, white, [0, 0, 0, 0]), "roughness ignored");
}

#[test]
fn surface_without_effects_preserves_mixed_materials_and_shadows() {
    for shadows in [false, true] {
        let picture = |hook: bool| {
            let mut solids = scene::solids();
            if shadows {
                solids.shadows(Shadows::new().size(128).cascades(1));
            }
            if hook {
                solids.surface::<IdentitySurface>(&[scene::GRASS, scene::PAINT], vec![]);
            }
            let frames = if shadows {
                scene::frames_of::<true>(solids)
            } else {
                scene::frames_with(solids)
            };
            device::draw(&mut device::device().expect("GPU adapter"), &frames)
        };
        assert!(picture(false) == picture(true), "shadows = {shadows}");
    }
}

#[test]
fn surface_selection_tracks_source_and_bindings() {
    fn selection<S: SurfaceShader + 'static>(textures: Vec<SurfaceTexture>) -> Vec<u32> {
        let mut renderer = Renderer::new(Default::default(), 1, 1);
        renderer.record_selections().unwrap();
        let mut solids = scene::solids();
        solids.surface::<S>(&[scene::GRASS], textures);
        renderer.add(solids);
        renderer.selections().remove(0).unwrap().words
    }
    let pair = selection::<IdentitySurface>(grain([0; 4], [0; 4]));
    assert_ne!(pair, selection::<IdentitySurface>(vec![]));
    assert_ne!(pair, selection::<Grain>(grain([0; 4], [0; 4])));
    assert_eq!(
        pair,
        selection::<IdentitySurface>(grain([255; 4], [255; 4]))
    );
}

#[test]
#[should_panic(expected = "opaque materials")]
fn seeded_cutout_surface_is_refused() {
    scene::solids().surface::<IdentitySurface>(&[scene::CUT], vec![]);
}
