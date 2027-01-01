//! A camera moves over retained, already uploaded records, through the ordinary frame planner.
use super::*;
use crate::{
    Batch, BoundId, Changes, GeometryId, Pass, Pipeline, PipelineId, Producer, Records, Renderer,
    Reported, Role, ViewMath,
};
use exact_game_core::*;
use exact_gpu_device::{Command, Handle, PresentTarget};

#[derive(Clone, PartialEq)]
struct MovingBox;
components! { saved: [], looks: [MovingBox] }
struct CameraMove;
impl Game for CameraMove {
    type Args = ();
    fn registration() -> Registration {
        Registration::new().list(list())
    }
    fn setup(w: &mut World, _: &()) {
        for _ in 0..16 {
            w.spawn(Transform(Pose::IDENTITY));
        }
    }
    fn present(w: &Read, p: &mut Present, _: &Settings) {
        p.each::<Transform>(w, |_, _, out| {
            out.look(MovingBox);
        });
    }
    fn tick(_: &mut World, _: &Input, _: &()) {}
    fn view(w: &Read, v: &mut ViewTick) {
        v.camera(Camera::new(
            Pose {
                translation: Vec3::X * (w.tick().0 as f32 * 0.05),
                ..Pose::IDENTITY
            },
            Lens::orthographic(8.),
        ));
    }
}

#[derive(Default)]
struct BatchOfBoxes {
    batch: Option<(PipelineId, GeometryId, BoundId)>,
    recompute: std::rc::Rc<std::cell::Cell<bool>>,
}
impl Producer for BatchOfBoxes {
    fn register(&mut self, r: &mut Registrar<'_>) {
        r.name("boxes");
        r.spatial_cull(16.);
        r.look::<MovingBox>();
        r.poses();
        let layout = [VertexFormat::Float32x2];
        let p = r.pipeline(Pipeline::new(Role::Color, "vertex", &layout).fragment("fragment"));
        self.batch = Some((
            p,
            r.geometry(&layout, vec![0; 24], None),
            r.bound(-Vec3::ONE, Vec3::ONE),
        ));
    }
    fn sync(&mut self, changes: &Changes<'_>, out: &mut Records<'_>) {
        let (_, _, id) = self.batch.unwrap();
        for (owner, _) in changes.of::<MovingBox>() {
            let sort = out.spatial_key(id, changes.pose(owner), 0);
            out.set(owner, 0, Draw::new(sort));
            out.bound_part(owner, 0, Some(id));
        }
        if self.recompute.get() {
            for (_, pose) in changes.changed_poses() {
                std::hint::black_box(out.spatial_key(id, *pose, 0));
            }
        }
    }
    fn draw(&self, _: Role, pass: &mut Pass<'_>) {
        let (p, g, _) = self.batch.unwrap();
        pass.draw(Batch::new(p, g));
    }
    fn report(&self, _: &ViewMath, _: &mut Reported<'_>) {}
}

pub(super) fn check(size: u32) {
    let mut sim = Sim::new::<CameraMove>((), 1, Identity::default()).unwrap();
    let mut view = View::new(
        ViewId(0),
        Size {
            width: 64.,
            height: 64.,
        },
        1.,
    );
    let mut r = Renderer::new(Default::default(), 1, 1);
    let boxes = BatchOfBoxes::default();
    let recompute = boxes.recompute.clone();
    r.add(boxes);
    r.advance(&mut sim, &mut [&mut view], 0, &Settings::default());
    r.poses.cover(size + 1);
    let store = &mut r.slots[0].store;
    // Only the first sixteen owners move. Fill the remaining retained order once.
    let sort = store.rows[0].as_ref().unwrap().record.sort;
    store.track_poses = false;
    for i in 16..size {
        store.set(key(i), &Draw::new(sort), &mut r.poses.instances, false);
        store.spatial_mut().unwrap().ids[i as usize] = 0;
    }
    store.track_poses = true;
    store.sync_spatial(&r.poses);
    let chunks = store.spans(None, &(0..u64::MAX)).len() as u64;
    let target = || PresentTarget::SharedTexture(Handle::new(0, 1));
    r.frame(&sim, &view, 1., target());
    work(&r.slots[0].store);
    // Warm both pose generations before measuring a camera-only frame.
    r.advance(&mut sim, &mut [&mut view], 1, &Settings::default());
    r.frame(&sim, &view, 1., target());
    for (scan, refit) in [(false, false), (true, false), (false, true)] {
        let store = &mut r.slots[0].store;
        if refit {
            for i in (0..size).step_by(CHUNK as usize) {
                store.invalidate_bound(i);
            }
        }
        store.spatial_mut().unwrap().boxes.scan_instances = scan;
        store.spatial().unwrap().boxes.filter_work.set([0; 3]);
        work(store);
        r.poses.admissions.set(0);
        r.advance(&mut sim, &mut [&mut view], 1, &Settings::default());
        let frame = r.frame(&sim, &view, 1., target());
        let store = &r.slots[0].store;
        let [bands, copies, visits] = store.spatial().unwrap().boxes.filter_work.get();
        let [tests, fits, fitted_rows] = work(store);
        let uploaded: u64 = frame
            .commands
            .iter()
            .filter_map(|c| match c {
                Command::WriteBuffer { bytes, .. } => Some(bytes.length as u64),
                _ => None,
            })
            .sum();
        let holds = tests == chunks
            && bands == chunks
            && copies <= 2 * chunks
            && visits == 0
            && fits == 0
            && fitted_rows == 0
            && r.poses.admissions.get() == 0
            && uploaded == crate::gpu::GLOBALS_BYTES;
        assert_eq!(holds, !scan && !refit, "N={size} chunks={chunks} bands={bands} copies={copies} scans={visits} fits={fits} fitted={fitted_rows} uploads={uploaded}");
        assert_eq!(visits, u64::from(scan) * u64::from(size));
        eprintln!("camera frame N={size} chunks={chunks} tests={tests} bands={bands} copies={copies} visits={visits} fits={fits} fitted={fitted_rows} uploads={uploaded}");
    }
    for k in [1, 16] {
        for (x, seed) in [(1., false), (2., true), (64., false), (0., false)] {
            recompute.set(seed);
            let store = &r.slots[0].store;
            store.spatial().unwrap().grid.radii.set(0);
            work(store);
            let before = r.counters.records_written;
            sim.edit(|w| {
                for (_, mut t) in w.query::<&mut Transform>().iter().take(k) {
                    t.0.translation.x = x;
                }
            });
            r.advance(&mut sim, &mut [&mut view], 0, &Settings::default());
            let store = &r.slots[0].store;
            let [_, fits, rows] = work(store);
            let radii = store.spatial().unwrap().grid.radii.get();
            let rekeys = r.counters.records_written - before;
            eprintln!(
                "move N={size} k={k} x={x} radii={radii} rekeys={rekeys} refits={fits} rows={rows}"
            );
            if x == 1. || x == 2. {
                assert_eq!((radii, rekeys, fits, rows) == (0, 0, 0, 0), !seed);
                assert_eq!(radii, if seed { k as u64 } else { 0 });
            } else {
                assert_eq!(rekeys, k as u64);
                assert!(fits <= 3 * k as u64 && rows <= fits * u64::from(CHUNK));
            }
            r.advance(&mut sim, &mut [&mut view], 1, &Settings::default());
        }
    }
}

#[test]
fn rekey_at_a_chunk_edge_marks_it_for_refit_and_moves_only_when_crossing() {
    let mut r = Renderer::new(Default::default(), 1, 1);
    r.add(BatchOfBoxes::default());
    let store = &mut r.slots[0].store;
    let poses = &mut r.poses.instances;
    for i in 0..CHUNK + 2 {
        store.set(key(i), &Draw::new(2 * u64::from(i)), poses, false);
    }
    let boxes = &mut store.spatial_mut().unwrap().boxes;
    for id in boxes.drain() {
        boxes.clean(id);
    }
    let last = CHUNK - 1;
    let edge = 2 * u64::from(CHUNK);
    let marked = store.set(key(last), &Draw::new(edge - 1), poses, false);
    assert_eq!(marked, crate::records::RECORD_BYTES as u64);
    let boxes = &mut store.spatial_mut().unwrap().boxes;
    assert_eq!(boxes.drain(), [0]);
    boxes.clean(0);

    store.set(key(last), &Draw::new(edge + 1), poses, false);
    assert!(store
        .drawn(None)
        .map(|(_, row)| row.pose)
        .eq((0..last).chain([CHUNK, last, CHUNK + 1])));
}
