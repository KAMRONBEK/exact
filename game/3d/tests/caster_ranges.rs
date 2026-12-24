//! A second producer shares the sun passes that Solids fits for the ground.
#![cfg(not(target_arch = "wasm32"))]

use crate::{device, stage};
use exact_game_3d::{
    Material, MaterialId, Shadows, Shape, ShapeId, Solid, Solids, Sun, SHADOW_PASSES,
};
use exact_game_core::math::{Pose, Quat, Vec3};
use exact_game_core::*;
use exact_game_post::Post;
use exact_game_render_core::*;
use exact_gpu_device::{Command, Format, Handle, PresentTarget, TextureUsage};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Data)]
struct Roofs;
components! { looks: [Roofs] }

struct Yard;

impl Game for Yard {
    type Args = ();
    fn registration() -> Registration {
        Registration::new()
            .list(list())
            .list(exact_game_render_core::list())
            .list(exact_game_3d::list())
    }
    fn setup(_: &mut World, _: &()) {}
    fn tick(_: &mut World, _: &Input, _: &()) {}
    fn present(_: &Read, p: &mut Present, _: &Settings) {
        p.global(|out| {
            out.instance("sun")
                .look(Sun::new(Vec3::new(1., -1., 0.), 1000.).shadows(true));
            out.instance("ground")
                .look(Place(Pose::IDENTITY))
                .look(Solid::new(ShapeId(0), MaterialId(0)));
            out.instance("roofs").look(Roofs);
        });
    }
    fn view(w: &Read, v: &mut ViewTick) {
        let tick = w.tick().0;
        let pose = Pose {
            translation: Vec3::new(0., 10., if tick < 2 { 0. } else { 8. }),
            rotation: Quat::from_axis_angle(Vec3::X, -std::f32::consts::FRAC_PI_2),
            ..Pose::IDENTITY
        };
        v.camera(Camera::new(
            pose,
            Lens::orthographic(if tick < 3 { 16. } else { 32. }),
        ));
    }
}

// All roofs lie outside the first eye's x range [-8, 8]. The first shadows
// x = -6..-1, the second crosses the map edge, and the third misses both maps.
const Z: [[f32; 2]; 3] = [[-1., 1.], [10., 19.], [90., 91.]];
const MAP: u32 = 128;

#[derive(Clone, Copy)]
enum Mode {
    All,
    Cull,
    SeededEyeCull,
    SeededCentreOnly,
}

type Matrices = Rc<RefCell<Vec<[f32; 16]>>>;

struct Casters {
    mode: Mode,
    mesh: Option<Batch>,
    matrices: Matrices,
}

impl Producer for Casters {
    fn register(&mut self, r: &mut Registrar<'_>) {
        r.name("roofs");
        r.look::<Roofs>();
        r.passes(&SHADOW_PASSES);
        r.shader("@vertex fn roof(@location(0) p: vec3f) -> @builtin(position) vec4f { return exact_clip(p); }");
        let layout = &[VertexFormat::Float32x3];
        let pipeline = r.pipeline(Pipeline::new(Role::DepthOnly, "roof", layout));
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        for [a, b] in Z {
            let first = vertices.len() as u32 / 12;
            for p in [
                [-20., 14., a],
                [-15., 14., a],
                [-15., 14., b],
                [-20., 14., b],
            ] {
                vertices.extend(p.into_iter().flat_map(f32::to_le_bytes));
            }
            indices.extend([0, 1, 2, 0, 2, 3].map(|i| first + i));
        }
        self.mesh = Some(Batch::new(
            pipeline,
            r.geometry(layout, vertices, Some(indices)),
        ));
    }
    fn sync(&mut self, changes: &Changes<'_>, out: &mut Records<'_>) {
        for (owner, _) in changes.of::<Roofs>() {
            out.set(owner, 0, Draw::new(0));
        }
    }
    fn draw(&self, _: Role, pass: &mut Pass<'_>) {
        let mesh = self.mesh.as_ref().unwrap();
        match self.mode {
            Mode::All => return pass.draw(mesh.clone()),
            Mode::SeededEyeCull => return,
            Mode::Cull | Mode::SeededCentreOnly => {}
        }
        let Some(&m) = pass.depth_matrix() else {
            return pass.draw(mesh.clone());
        };
        self.matrices.borrow_mut().push(m);
        // For this sun, clip x depends only on world z and w is one.
        assert_eq!(
            [m[0], m[4], m[3], m[7], m[11], m[15]],
            [0., 0., 0., 0., 0., 1.]
        );
        for (i, range) in Z.iter().enumerate() {
            let [a, b] = range.map(|z| m[8] * z + m[12]);
            let keep = if matches!(self.mode, Mode::SeededCentreOnly) {
                ((a + b) * 0.5).abs() <= 1.
            } else {
                a.min(b) <= 1.0001 && a.max(b) >= -1.0001
            };
            if keep {
                pass.draw(mesh.clone().range(6 * i as u32, 6));
            }
        }
    }
    fn report(&self, _: &ViewMath, _: &mut Reported<'_>) {}
}

fn setup(mode: Mode) -> (Sim, Renderer, Matrices) {
    let sim = Sim::new::<Yard>((), 1, Identity::default()).unwrap();
    let mut renderer = Renderer::new(Default::default(), 1, 1);
    let mut solids = Solids::new();
    solids.shape(Shape::plane(20., 20.));
    solids.material(Material::new([1.; 3]).roughness(1.));
    solids.shadows(Shadows::new().cascades(2).size(MAP).distance(20.));
    renderer.add(solids);
    let matrices = Rc::default();
    renderer.add(Casters {
        mode,
        mesh: None,
        matrices: Rc::clone(&matrices),
    });
    renderer.add(Post::builtins().lit());
    (sim, renderer, matrices)
}

fn view(id: u32, width: f32) -> View {
    View::new(ViewId(id), Size { width, height: 64. }, 1.).lit()
}

#[test]
fn each_fit_matches_the_uploaded_cameras() {
    let (mut sim, mut renderer, matrices) = setup(Mode::Cull);
    let (mut a, mut b) = (view(0, 64.), view(1, 128.));
    let mut previous = Vec::new();
    for _ in 0..3 {
        renderer.advance(&mut sim, &mut [&mut a, &mut b], 1, &Settings::default());
        let mut first = Vec::new();
        for view in [&a, &b, &a] {
            let frame = renderer.frame(
                &sim,
                view,
                1.,
                PresentTarget::SharedTexture(Handle::new(0, 1)),
            );
            let current = matrices.take();
            assert_eq!(current.len(), 2);
            assert_ne!(current[0], current[1]);
            // The receiver reads both light matrices in cascade order.
            let bytes: Vec<_> = current
                .iter()
                .flatten()
                .copied()
                .flat_map(f32::to_le_bytes)
                .collect();
            assert!(frame.commands.iter().any(|command| {
                let Command::WriteBuffer { bytes: span, .. } = command else {
                    return false;
                };
                // The view matrix and viewport/time occupy the first 80 bytes.
                let start = span.offset as usize + 80;
                span.length as usize >= 80 + bytes.len()
                    && frame.bytes[start..start + bytes.len()] == bytes
            }));
            if first.is_empty() {
                assert_ne!(previous, current);
                first = current;
            } else {
                assert_eq!(first == current, view.id() == a.id());
            }
        }
        previous = first;
    }
}

fn capture(mode: Mode) -> Option<(u32, Vec<Vec<u8>>)> {
    let mut gpu = device::device()?;
    let (mut sim, mut renderer, matrices) = setup(mode);
    let mut view = view(0, 64.);
    renderer.advance(&mut sim, &mut [&mut view], 1, &Settings::default());
    let target = Handle::new(0, 1);
    let mut frame = renderer.frame(&sim, &view, 1., PresentTarget::SharedTexture(target));
    for m in matrices.take() {
        let [a, b] = Z[1].map(|z| m[8] * z + m[12]);
        assert!(a.abs() < 1. && b.abs() > 1.);
    }
    stage::read_scene(&mut frame, target, &mut None);
    let mut maps = Vec::new();
    for command in &mut frame.commands {
        if let Command::CreateTexture(h, desc) = command {
            if desc.format == Format::Depth32Float && desc.size.width == MAP {
                desc.usage = desc.usage | TextureUsage::COPY_SRC;
                maps.push(*h);
            }
        }
    }
    assert_eq!(maps.len(), 2);
    for (i, texture) in maps.into_iter().enumerate() {
        frame.commands.push(Command::ReadTexture {
            texture,
            into: 3 + i as u64,
        });
    }
    let indices = frame
        .commands
        .iter()
        .map(|cmd| match cmd {
            Command::DrawIndexed(span, _, instances) => {
                (span.end - span.start) * (instances.end - instances.start)
            }
            _ => 0,
        })
        .sum();
    Some((indices, device::draw(&mut gpu, &[frame])))
}

#[test]
fn fewer_indices_preserve_depth_and_the_off_camera_shadow() {
    let Some((all, reference)) = capture(Mode::All) else {
        return eprintln!("not run: no adapter");
    };
    let (kept, culled) = capture(Mode::Cull).unwrap();
    let (base, empty) = capture(Mode::SeededEyeCull).unwrap();
    let (_, centre) = capture(Mode::SeededCentreOnly).unwrap();
    assert_eq!((all - base, kept - base), (36, 24));
    assert_eq!(reference.len(), 4);
    for (i, (a, b)) in reference.iter().zip(&culled).enumerate() {
        assert!(a == b, "readback {i} changed");
    }
    // Red at the visible ground point (-4, 0, 0) in the linear scene.
    let red = |scene: &[u8]| {
        let i = (32 * 64 + 16) * 8;
        device::half(u16::from_le_bytes([scene[i], scene[i + 1]]))
    };
    assert!(red(&culled[1]) < 0.5 * red(&empty[1]));
    for i in 2..4 {
        assert!(culled[i] != centre[i], "lost edge caster in map {}", i - 2);
    }
}
