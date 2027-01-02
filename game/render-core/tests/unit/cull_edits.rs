//! Every visible entry remains inside an emitted span after an order edit.
use super::*;
use crate::mirror::Mirror;
use crate::order::{Chunks, List};
use exact_game_core::Entity;

#[derive(Clone, Copy)]
enum Refit {
    All,
    Stale,
    WrongHalf,
    BeforeJoin,
}

impl crate::order::Observer for Boxes {
    fn touch(&mut self, id: u32, entries: &[Entry]) {
        self.touch(id, entries.first().map(|e| e.1));
    }
}

struct Scene {
    list: List,
    chunks: Chunks,
    boxes: Boxes,
    order: Mirror,
    rows: Vec<(Entry, bool)>,
}

impl Scene {
    fn new() -> Self {
        let chunks = Chunks::default();
        Self {
            list: List::default(),
            chunks,
            boxes: Boxes::default(),
            order: Mirror::new(&[0; 4]),
            rows: Vec::new(),
        }
    }

    fn add(&mut self, rank: u64, visible: bool) {
        let i = self.rows.len() as u32;
        let owner = Owner::Entity(Entity {
            index: i,
            generation: 0,
        });
        let entry = Entry((rank, owner, 0), i);
        self.list.insert(
            entry.clone(),
            &mut self.chunks,
            &mut self.boxes,
            &mut self.order,
            false,
        );
        self.rows.push((entry, visible));
    }

    fn remove(&mut self, i: usize) {
        let e = self.rows[i].0.clone();
        self.list
            .remove(e, &mut self.chunks, &mut self.boxes, &mut self.order, false);
    }

    fn fits(&mut self, mode: Refit) -> bool {
        let boxes = &mut self.boxes;
        for id in boxes.drain() {
            let Some(first) = boxes.clean(id) else {
                continue;
            };
            let (_, entries) = self.list.bucket(&self.rows[first as usize].0);
            let fitting = match mode {
                Refit::Stale => continue,
                Refit::WrongHalf if id != 0 => self.list.bucket(&self.rows[0].0).1,
                Refit::BeforeJoin => &entries[..entries.len() - 1],
                _ => entries,
            };
            boxes.refit(id, fitting, |i| {
                let x = if self.rows[i as usize].1 { 0.0 } else { 128.0 };
                Some(Box3 {
                    lo: Vec3::new(x, 0., 0.),
                    hi: Vec3::new(x, 0., 1.),
                })
            });
        }
        let planes = Planes::new(&[
            1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
        ]);
        let mut spans = self.list.spans(&(0..u64::MAX), false);
        boxes.filter(&mut spans, &planes);
        self.list
            .iter()
            .filter(|&i| self.rows[i as usize].1)
            .all(|i| {
                let at = self.list.position(&self.rows[i as usize].0);
                spans.iter().any(|&(start, end)| (start..end).contains(&at))
            })
    }
}

#[test]
fn inserts_refit_the_first_entry_and_each_shifted_band() {
    for at in [0, 63] {
        for mixed in [false, true] {
            for (mode, passes) in [(Refit::All, true), (Refit::Stale, false)] {
                let mut scene = Scene::new();
                for i in 0..128 {
                    let band = if mixed && i >= at { 1u64 << 31 } else { 0 };
                    scene.add(band + 2 * i + 1, false);
                }
                assert!(scene.fits(Refit::All));
                scene.add(2 * at, true);
                assert_eq!(scene.fits(mode), passes);
            }
        }
    }
}

#[test]
fn splitting_a_full_chunk_refits_the_moved_half() {
    for (mode, passes) in [(Refit::All, true), (Refit::WrongHalf, false)] {
        let mut scene = Scene::new();
        for i in 0..512 {
            scene.add(2 * i, i == 511);
        }
        assert!(scene.fits(Refit::All));
        scene.add(1, false);
        assert_eq!(scene.list.spans(&(0..u64::MAX), false).len(), 2);
        assert_eq!(scene.fits(mode), passes);
    }
}

#[test]
fn joining_sparse_chunks_refits_the_appended_neighbour() {
    for (mode, passes) in [(Refit::All, true), (Refit::BeforeJoin, false)] {
        let mut scene = Scene::new();
        for i in 0..513 {
            scene.add(i, i == 512);
        }
        for i in 0..256 {
            scene.remove(i);
        }
        assert!(scene.fits(Refit::All));
        assert_eq!(scene.list.spans(&(0..u64::MAX), false).len(), 2);
        scene.remove(256);
        assert_eq!(scene.list.spans(&(0..u64::MAX), false).len(), 1);
        assert_eq!(scene.fits(mode), passes);
    }
}

#[test]
fn a_rekey_inside_the_same_band_dirties_its_chunk() {
    let mut scene = Scene::new();
    scene.add(1, true);
    assert!(scene.fits(Refit::All));
    let before = scene.rows[0].0.clone();
    let sort = before.0 .0 + 1;
    scene.list.rekey(
        before,
        sort,
        &mut scene.chunks,
        &mut scene.boxes,
        &mut scene.order,
        false,
    );
    assert_eq!(scene.boxes.drain(), [0]);
}

#[test]
fn mixed_chunks_emit_forward_with_linear_span_copies() {
    let bounds = Some(Box3 {
        lo: Vec3::new(-0.5, -0.5, 0.25),
        hi: Vec3::new(0.5, 0.5, 0.75),
    });
    let planes = Planes::new(&[
        1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
    ]);
    for size in [32_768, 262_144] {
        let chunks = size / CHUNK;
        let mut boxes = Boxes::default();
        let mut spans = Vec::new();
        for id in 0..chunks {
            boxes.chunks.push(ChunkBox {
                first: Band {
                    key: 2 * u64::from(id),
                    end: CHUNK / 2,
                    bounds,
                },
                rest: vec![Band {
                    key: 2 * u64::from(id) + 1,
                    end: CHUNK,
                    bounds,
                }],
                ..Default::default()
            });
            spans.push((id * CHUNK, (id + 1) * CHUNK));
        }
        let before = spans.clone();
        boxes.filter(&mut spans, &planes);
        assert_eq!(spans, before);
        let [bands, copies, instances] = boxes.filter_work.get();
        eprintln!("mixed chunks={chunks} bands={bands} copies={copies} instances={instances}");
        assert_eq!(bands, u64::from(chunks) * 2);
        let linear = |copies, instances| copies <= bands * 2 && instances == 0;
        assert!(linear(copies, instances));
        boxes.shift_spans = true;
        boxes.filter_work.set([0; 3]);
        boxes.filter(&mut spans, &planes);
        assert_eq!(spans, before);
        let [_, copies, instances] = boxes.filter_work.get();
        assert!(!linear(copies, instances));
        eprintln!("refused front insertion: {copies} span copies");
    }
}

#[test]
fn packed_relocation_counts_shifted_chunk_directory_entries() {
    for chunks in [8, 64] {
        let mut scene = Scene::new();
        for i in 0..chunks * CHUNK {
            scene.add(u64::from(i), true);
        }
        scene.list.directory_moves = 0;
        for (entry, _) in &scene.rows {
            let sort = entry.0 .0 + (1 << 32);
            scene.list.rekey(
                entry.clone(),
                sort,
                &mut scene.chunks,
                &mut scene.boxes,
                &mut scene.order,
                false,
            );
        }
        eprintln!(
            "packed relocation: {chunks} chunks, {} directory moves",
            scene.list.directory_moves
        );
        assert!(scene.list.directory_moves <= u64::from(chunks).pow(2));
    }
}

#[test]
fn narrow_batches_seek_the_first_overlapping_band() {
    let planes = Planes::new(&[
        1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
    ]);
    for n in [64u32, CHUNK] {
        let mut boxes = Boxes::default();
        let band = |i| {
            let point = Vec3::new(if i % 2 == 0 { 0. } else { 4. }, 0., 0.5);
            Band {
                end: i + 1,
                bounds: Some(Box3 {
                    lo: point,
                    hi: point,
                }),
                ..Default::default()
            }
        };
        boxes.chunks.push(ChunkBox {
            first: band(0),
            rest: (1..n).map(band).collect(),
            ..Default::default()
        });
        for seek in [Seek::ByEnd, Seek::Prefix, Seek::Last] {
            boxes.seek = seek;
            boxes.filter_work.set([0; 3]);
            let mut first_wrong = None;
            for i in 0..n {
                let batch = [(i, i + 1)];
                let expected = if i % 2 == 0 { &batch[..] } else { &[] };
                let mut spans = batch.to_vec();
                boxes.filter(&mut spans, &planes);
                if spans != expected {
                    first_wrong.get_or_insert(i);
                }
            }
            assert_eq!(first_wrong, (seek == Seek::Last).then_some(2));
            let [examined, _, _] = boxes.filter_work.get();
            let limit = u64::from(n * (n.ilog2() + 3));
            assert_eq!(
                examined <= limit,
                seek != Seek::Prefix,
                "{n} narrow batches examined {examined} bands, limit {limit}"
            );
            eprintln!("batches={n} seek={seek:?} first_wrong={first_wrong:?} examined={examined} limit={limit}");
        }
    }
}
