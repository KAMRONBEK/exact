use super::{Geometry, BLOCK, NONE};
use crate::producer::{Batch, GeometryId, Pass, Pipeline, PipelineId, Registered, Role};
use crate::records::Store;
use exact_gpu_device::VertexFormat;
use std::panic::{catch_unwind, AssertUnwindSafe};

const LAYOUT: [VertexFormat; 1] = [VertexFormat::Float32];

fn registered(vertices: u32, indices: Vec<u32>) -> Registered {
    let vertices = vec![0; vertices as usize * 4];
    Registered {
        pipelines: vec![Pipeline::new(Role::Color, "plain", &LAYOUT)],
        geometry: vec![Geometry::new("ranges", &LAYOUT, vertices, Some(indices))],
        ..Registered::default()
    }
}

/// Plans one draw of the geometry, as a producer's pass does.
fn plan(registered: &Registered, (first, count): (u32, u32), base: i32) {
    let batch = Batch::new(PipelineId(0), GeometryId(0, 0, 0));
    Pass {
        view_id: exact_game_core::ViewId(0),
        view_pixels: [8, 8],
        filter: None,
        collected: None,
        store: &Store::new(4),
        scope: None,
        registered,
        pass: &crate::ScheduledPass::color(),
        validate_reads: true,
        unchecked: false,
        draws: &mut 0,
    }
    .draw(batch.range(first, count).base_vertex(base));
}

/// The indices read so far to plan draws.
fn read(geometry: &Geometry) -> u64 {
    geometry.extremes.get().map_or(0, |e| e.read.get())
}

/// The reach of a range by reading all of it.
fn whole(geometry: &Geometry, (first, count): (u32, u32)) -> (u32, u32) {
    let indices = geometry.indices.as_ref().unwrap();
    let extremes = geometry.extremes.get().unwrap();
    extremes.scan(indices, first, first + count)
}

/// Moves each end of a range over 128 chunks. A draw with no base vertex reads no
/// index; the others read the list once between them, and two blocks each.
fn sweep_law(plan: fn(&Registered, (u32, u32), i32)) -> Result<(), String> {
    const CHUNK: u32 = 256;
    const LEN: u32 = 128 * CHUNK;
    for highest in [100, 70_000] {
        let indices = (0..LEN).map(|i| highest - i % 100).collect();
        let registered = registered(highest + 2, indices);
        let geometry = &registered.geometry[0];
        for (base, bound) in [(0, 0), (1, u64::from(LEN + 2 * 128 * 2 * BLOCK))] {
            for chunk in 0..128 {
                let start = chunk * CHUNK + 1;
                plan(&registered, (start, LEN - start), base);
                plan(&registered, (0, start), base);
            }
            let read = read(geometry);
            if read > bound {
                return Err(format!("base {base}: {read} indices read, over {bound}"));
            }
        }
        let kept = geometry.extremes.get().unwrap().blocks.len();
        assert_eq!(kept, (LEN / BLOCK) as usize);
    }
    Ok(())
}

#[test]
fn moving_ranges_read_the_indices_once() {
    sweep_law(plan).unwrap();
}

#[test]
fn aligned_sweeps_reuse_every_block_except_those_written() {
    const CHUNK: u32 = 12_288;
    const LEN: u32 = 128 * CHUNK;
    for index in [100, 70_000] {
        let mut registered = registered(index + 3, vec![index; LEN as usize]);
        let sweep = |registered: &Registered, base| {
            for chunk in 0..128 {
                let start = chunk * CHUNK;
                plan(registered, (start, LEN - start), base);
                plan(registered, (0, LEN - start), base);
            }
        };
        sweep(&registered, 0);
        assert!(registered.geometry[0].extremes.get().is_none());
        sweep(&registered, 1);
        sweep(&registered, 1);
        let geometry = &mut registered.geometry[0];
        assert_eq!(read(geometry), u64::from(LEN));

        // Change the minimum and maximum on opposite sides of a chunk boundary.
        geometry.write_indices(CHUNK - 1, &[index - 1, index + 1]);
        assert_eq!(geometry.reach(0, CHUNK), (index - 1, index));
        assert_eq!(geometry.reach(CHUNK, CHUNK), (index, index + 1));
        sweep(&registered, 1);
        let geometry = &registered.geometry[0];
        assert_eq!(read(geometry), u64::from(LEN + 2 * BLOCK));
        let blocks = &geometry.extremes.get().unwrap().blocks;
        assert_eq!(blocks.capacity(), (LEN / BLOCK) as usize);
    }
}

#[test]
fn seeded_range_read_whole_is_refused() {
    let error = sweep_law(|registered, range, base| {
        plan(registered, range, base);
        if base != 0 {
            whole(&registered.geometry[0], range);
        }
    });
    assert!(error.unwrap_err().starts_with("base 1"));
}

#[test]
fn seeded_reach_without_a_base_vertex_is_refused() {
    let error = sweep_law(|registered, (first, count), _| {
        registered.geometry[0].reach(first, count);
    });
    assert!(error.unwrap_err().starts_with("base 0"));
}

/// Compares ranges with a whole read of each, before and after `write` changes
/// part of a list, at lengths around whole blocks and in both index widths.
fn write_law(write: fn(&mut Geometry, u32, &[u32])) -> Result<(), String> {
    let mut state = 0x9e37_79b9_u32;
    let mut random = move |below: u32| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state % below
    };
    const VERTICES: u32 = 70_000;
    for len in [1, 3, 127, 128, 129, 255, 383, 640, 895, 2_000] {
        // The third round's writes widen a compact list.
        for (initial, written) in [(60_000, 60_000), (VERTICES, VERTICES), (60_000, VERTICES)] {
            let indices = (0..len).map(|_| 1 + random(initial - 1)).collect();
            let vertices = vec![0; VERTICES as usize * 4];
            let mut geometry = Geometry::new("writes", &LAYOUT, vertices, Some(indices));
            for round in 0..24 {
                for _ in 0..24 {
                    let first = random(len);
                    let range = (first, 1 + random(len - first));
                    let reach = geometry.reach(range.0, range.1);
                    let expected = whole(&geometry, range);
                    if reach != expected || reach == NONE {
                        return Err(format!(
                            "{len} indices, write {round}, {range:?}: {reach:?}, not {expected:?}"
                        ));
                    }
                }
                let first = random(len);
                let count = 1 + random((len - first).min(400));
                let mut values: Vec<_> = (0..count).map(|_| random(written)).collect();
                if written > initial {
                    values[0] = written - 1;
                }
                write(&mut geometry, first, &values);
            }
        }
    }
    Ok(())
}

#[test]
fn a_written_range_moves_the_reach_of_the_ranges_over_it() {
    write_law(|geometry, first, values| {
        geometry.write_indices(first, values);
    })
    .unwrap();
}

#[test]
fn seeded_write_that_keeps_the_old_extremes_is_refused() {
    let error = write_law(|geometry, first, values| {
        let extremes = geometry.extremes.take().unwrap();
        geometry.write_indices(first, values);
        assert!(geometry.extremes.set(extremes).is_ok());
    });
    assert!(error.unwrap_err().contains("not"));
}

/// The vertices a range draws decide, not those of the ranges beside it.
#[test]
fn a_range_is_refused_exactly_when_it_leaves_the_geometry() {
    const LEN: u32 = 4 * BLOCK;
    for offset in [0, 65_536] {
        // Vertices 10 to 20 past the offset, between a vertex 0 and the last.
        let mut indices: Vec<_> = (0..LEN).map(|i| offset + 10 + i % 11).collect();
        indices[0] = 0;
        indices[LEN as usize - 1] = offset + 29;
        let registered = registered(offset + 30, indices);
        let (inner, low) = ((1, LEN - 2), -(offset as i32) - 10);
        for (range, base, accepted) in [
            ((0, LEN), 0, true),
            ((LEN, 0), 0, true),
            ((LEN, 1), 0, false),
            ((1, LEN), 0, false),
            ((u32::MAX, 2), 0, false),
            ((0, LEN), 1, false),
            ((0, LEN), -1, false),
            (inner, 9, true),
            (inner, 10, false),
            (inner, low, true),
            (inner, low - 1, false),
            ((1, LEN), 1, false),
            ((u32::MAX, 2), 1, false),
            (inner, i32::MAX, false),
            (inner, i32::MIN, false),
        ] {
            let planned = catch_unwind(AssertUnwindSafe(|| plan(&registered, range, base)));
            assert_eq!(planned.is_ok(), accepted, "{range:?} from {base}, {offset}");
        }
    }
}
