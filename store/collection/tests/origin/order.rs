use super::{probe::*, *};
use crate::counted::{Counted, Counts};
use exact_collection::ProjectedOrigin;
use exact_collection_api::origin::EditLink;
use exact_store_api::{Batch, Durability, Operation};
use std::time::Instant;

const FIELDS: &[Field] = &[
    Field {
        number: 3,
        scalar: Scalar::Text,
        nullable: false,
        apart: None,
    },
    Field {
        number: 9,
        scalar: Scalar::Number,
        nullable: false,
        apart: None,
    },
];

const fn ordered(order: &[Projection]) -> Collection<'_> {
    Collection {
        fields: FIELDS,
        order,
        ..COLLECTION
    }
}

fn note(index: usize, stamp: usize) -> Row {
    Row {
        fields: vec![
            Value::Text(format!("{index:05}")),
            Value::Number(stamp as f64),
        ],
        ..row("", "")
    }
}

fn filled(port: &mut impl OriginPort, size: usize) -> OriginHead {
    let mut head = port.open(APP, NAME).unwrap();
    for start in (0..size).step_by(8) {
        let writes = (start..(start + 8).min(size))
            .map(|number| {
                let key = (number * 397) % size;
                Write::Add(note(key, key / 4))
            })
            .collect();
        head = committed(port.edit(input(head.seq + 1, head, writes)));
    }
    head
}

fn committed(reply: EditDelivery) -> OriginHead {
    match reply {
        EditDelivery::Answer(EditReply::Committed { head, .. }) => head,
        _ => panic!("ordered edit did not commit: {reply:?}"),
    }
}

fn numbered(size: usize, descending: bool) -> Vec<Row> {
    let mut indices: Vec<_> = (0..size).collect();
    if descending {
        indices.sort_by_key(|i| (std::cmp::Reverse(i / 4), *i));
    }
    indices.into_iter().map(|i| note(i, i / 4)).collect()
}

fn visible(window: &OriginWindow) -> Vec<Row> {
    window.rows.iter().map(|row| row.row.clone()).collect()
}

fn edited_order(
    damage: Operation,
    check: impl FnOnce(&mut Engine<'_, Probe<Memory>>, OriginHead, Vec<(Vec<u8>, Vec<u8>)>),
) {
    let collection = ordered(&[Projection {
        field: 9,
        descending: true,
    }]);
    let catalog = Descriptor {
        sources: &[],
        collections: std::slice::from_ref(&collection),
    };
    let dirs = Directories::default();
    let mut port =
        Engine::new_origin_selected(&catalog, store(&dirs), APP, NAME, ProjectedOrigin::LINKS)
            .unwrap();
    let zero = OriginPort::open(&mut port, APP, NAME).unwrap();
    let head = committed(port.edit(input(1, zero, vec![Write::Put(note(0, 10))])));
    let mut raw = port.into_store();
    raw.commit(&Batch::new([damage]).unwrap(), Durability::Strict)
        .unwrap();
    let before = snapshot(&raw);
    let mut port = Engine::new_origin_selected(
        &catalog,
        Probe::new(raw, Seed::None),
        APP,
        NAME,
        ProjectedOrigin::LINKS,
    )
    .unwrap();
    assert_eq!(OriginPort::open(&mut port, APP, NAME), Ok(head));
    check(&mut port, head, before);
}

fn note_locator(rank: usize) -> Vec<u8> {
    let collection = ordered(&[Projection {
        field: 9,
        descending: true,
    }]);
    let at = collection.position(&note(0, rank)).unwrap();
    exact_collection::storage::order_key(&collection, &at, 0).unwrap()
}

#[test]
fn an_occupied_superseded_locator_is_outside_the_edit() {
    let locator = note_locator(30);
    for (last, expected) in [
        (
            Write::Set {
                key: key("00000"),
                fields: vec![(9, Value::Number(20.0))],
            },
            Some(note(0, 20)),
        ),
        (Write::Remove(key("00000")), None),
    ] {
        edited_order(Operation::Put(locator.clone(), vec![1]), |port, head, _| {
            let next = committed(port.edit(input(2, head, vec![Write::Put(note(0, 30)), last])));
            assert_eq!(next.seq, head.seq + 1);
            assert_eq!(port.store().get(&note_locator(10)), Ok(None));
            assert_eq!(
                port.store().get(&note_locator(20)),
                Ok(expected.as_ref().map(|_| Vec::new()))
            );
            assert_eq!(port.store().get(&locator), Ok(Some(vec![1])));
            // Read only the committed row, before the stray locator in descending order.
            let from = Cut::Before(
                ordered(&[Projection {
                    field: 9,
                    descending: true,
                }])
                .position(&note(0, 20))
                .unwrap(),
            );
            assert_eq!(
                visible(&port.read(&from, false, 1).unwrap()),
                expected.into_iter().collect::<Vec<_>>()
            );
        });
    }
}

#[test]
fn a_duplicate_add_checks_the_stored_locator_and_blocks_later_writes() {
    edited_order(Operation::Delete(note_locator(10)), |port, head, before| {
        let duplicate = input(2, head, vec![Write::Add(note(0, 30))]);
        assert_eq!(
            port.edit(duplicate.clone()),
            refused(duplicate.op, OriginRefusal::Damaged)
        );
        let next = input(3, head, vec![Write::Put(note(1, 20))]);
        assert_eq!(
            port.edit(next.clone()),
            refused(next.op, OriginRefusal::Damaged)
        );
        assert_eq!(snapshot(port.store()), before);
        assert!(!port
            .store()
            .calls
            .borrow()
            .iter()
            .any(|call| matches!(call, Call::Commit(..))));
    });
}

fn moved(
    port: &mut impl OriginPort,
    head: OriginHead,
) -> Result<(OriginHead, OriginWindow), String> {
    let old = port.read(&Cut::Low, false, 1_000).unwrap();
    let expected = numbered(1_000, true);
    assert_eq!(old.head, head);
    assert_eq!(visible(&old), expected, "initial order or key ties differ");
    let writes = vec![Write::Set {
        key: key("00000"),
        fields: vec![(9, Value::Number(1_000.0))],
    }];
    let next = committed(port.edit(input(head.seq + 1, head, writes)));
    let window = port.read(&Cut::Low, false, 1_000).map_err(|why| {
        format!("moving the order field did not replace its old position: {why:?}")
    })?;
    assert_eq!(window.head, next);
    assert_eq!(old.head, head);
    assert_eq!(visible(&old), expected, "the held window changed");
    let mut reordered = expected;
    reordered.retain(|row| row.fields[0] != Value::Text("00000".into()));
    reordered.insert(0, note(0, 1_000));
    if visible(&window) != reordered {
        return Err("moving the order field did not replace its old position".into());
    }
    let old_position = old.rows[996].at.position.clone();
    let after_old = port.read(&Cut::Before(old_position), false, 20).unwrap();
    assert_eq!(visible(&after_old), reordered[997..]);
    let reverse = port.read(&Cut::High, true, 20).unwrap();
    assert_eq!(visible(&reverse), reordered[980..]);
    Ok((next, window))
}

#[test]
fn an_occupied_destination_refuses_a_projected_set_and_put_before_commit() {
    for damage in [Vec::new(), vec![1]] {
        let destination = note(0, 20);
        let locator = note_locator(20);
        for writes in [
            vec![Write::Put(destination.clone())],
            vec![Write::Set {
                key: key("00000"),
                fields: vec![(9, Value::Number(20.0))],
            }],
            vec![
                Write::Put(note(0, 30)),
                Write::Set {
                    key: key("00000"),
                    fields: vec![(9, Value::Number(20.0))],
                },
            ],
        ] {
            edited_order(
                Operation::Put(locator.clone(), damage.clone()),
                |port, head, before| {
                    let edit = input(2, head, writes);
                    let refusal = refused(edit.op, OriginRefusal::Damaged);
                    assert_eq!(port.edit(edit), refusal);
                    assert_eq!(snapshot(port.store()), before);
                    assert!(!port
                        .store()
                        .calls
                        .borrow()
                        .iter()
                        .any(|call| matches!(call, Call::Commit(..))));
                },
            );
        }
    }
}

#[test]
fn a_projected_store_requires_selected_links_before_open() {
    let dirs = Directories::default();
    let collections = [ordered(&[Projection {
        field: 9,
        descending: true,
    }])];
    let catalog = Descriptor {
        sources: &[],
        collections: &collections,
    };
    assert!(
        matches!(
            Engine::new_origin(&catalog, store(&dirs), APP, NAME),
            Err(OriginRefusal::ProductLinks { name }) if &*name == NAME
        ),
        "flat store links admitted a projected origin"
    );
}

#[test]
fn an_ordered_window_moves_in_one_commit_and_reopens() {
    let dirs = Directories::default();
    let collections = [ordered(&[Projection {
        field: 9,
        descending: true,
    }])];
    let catalog = Descriptor {
        sources: &[],
        collections: &collections,
    };
    let mut port =
        Engine::new_origin_selected(&catalog, store(&dirs), APP, NAME, ProjectedOrigin::LINKS)
            .expect("open a numeric descending origin");
    let head = filled(&mut port, 1_000);
    let (next, window) = moved(&mut port, head).unwrap();
    drop(port);
    let incompatible = [ordered(&[Projection {
        field: 9,
        descending: false,
    }])];
    let wrong = Descriptor {
        collections: &incompatible,
        ..catalog
    };
    let mut changed =
        Engine::new_origin_selected(&wrong, store(&dirs), APP, NAME, ProjectedOrigin::LINKS)
            .unwrap();
    assert_eq!(
        OriginPort::open(&mut changed, APP, NAME),
        Err(OriginRefusal::Descriptor)
    );
    drop(changed);
    let mut reopened =
        Engine::new_origin_selected(&catalog, store(&dirs), APP, NAME, ProjectedOrigin::LINKS)
            .unwrap();
    assert_eq!(OriginPort::open(&mut reopened, APP, NAME), Ok(next));
    assert_eq!(reopened.read(&Cut::Low, false, 1_000), Ok(window));

    let mut interim =
        OriginInterim::admit_selected(&catalog, APP, NAME, Some(EditLink::PROJECTED)).unwrap();
    let head = filled(&mut interim, 1_000);
    assert_eq!(moved(&mut interim, head).unwrap().0, next);
}

#[test]
fn seeded_order_move_that_keeps_the_old_locator_is_refused() {
    let collections = [ordered(&[Projection {
        field: 9,
        descending: true,
    }])];
    let catalog = Descriptor {
        sources: &[],
        collections: &collections,
    };
    for (name, seed) in [
        ("skip the index move", Seed::SkipOrderMove),
        ("keep the old locator", Seed::KeepOldLocator),
    ] {
        let dirs = Directories::default();
        let wrapped = Probe::new(store(&dirs), seed);
        let mut port =
            Engine::new_origin_selected(&catalog, wrapped, APP, NAME, ProjectedOrigin::LINKS)
                .unwrap();
        let head = filled(&mut port, 1_000);
        let error = moved(&mut port, head).unwrap_err();
        assert_eq!(
            error,
            "moving the order field did not replace its old position: Damaged"
        );
        println!("{name}: {error}");
    }
}

fn check_window_work(counts: Counts, limit: usize) -> Result<(), String> {
    let calls = (counts.gets, counts.ranges, counts.gathers, counts.commits);
    if calls != (1, 1, 1, 0)
        || counts.seeks != 2 + limit
        || counts.order_reads != limit
        || counts.returned != 1 + 2 * limit
    {
        return Err(format!("ordered window exceeded its read law: {counts:?}"));
    }
    Ok(())
}

#[test]
fn ordered_first_window_cost_is_independent_of_size_and_direction() {
    for size in [100, 1_000, 10_000] {
        for descending in [false, true] {
            let dirs = Directories::default();
            let projection = [Projection {
                field: 9,
                descending,
            }];
            let collections = [ordered(&projection)];
            let catalog = Descriptor {
                sources: &[],
                collections: &collections,
            };
            let mut port = Engine::new_origin_selected(
                &catalog,
                Counted::new(store(&dirs)),
                APP,
                NAME,
                ProjectedOrigin::LINKS,
            )
            .expect("open the ordered collection");
            let head = filled(&mut port, size);
            port.store().take();
            let start = Instant::now();
            let window = port.read(&Cut::Low, false, 20).unwrap();
            let elapsed = start.elapsed();
            let reads = port.store().take();
            assert_eq!(window.head, head);
            assert_eq!(visible(&window), numbered(size, descending)[..20]);
            check_window_work(reads, 20).unwrap();
            println!("{size} rows, descending={descending}, {elapsed:?}: {reads:?}");
            let start = Instant::now();
            let next = committed(port.edit(input(
                head.seq + 1,
                head,
                vec![Write::Set {
                    key: key("00000"),
                    fields: vec![(9, Value::Number(size as f64))],
                }],
            )));
            let elapsed = start.elapsed();
            let edit = port.store().take();
            assert_eq!(next.seq, head.seq + 1);
            assert_eq!(
                (edit.seeks, edit.returned, edit.gathers, edit.commits),
                (4, 3, 2, 1),
                "the extra seek verifies the new locator is absent"
            );
            assert_eq!(
                (edit.submitted, edit.order_submitted, edit.strict_commits),
                (4, 2, 1)
            );
            println!("{size} rows, descending={descending}, move {elapsed:?}: {edit:?}");
        }
    }
}

#[test]
fn seeded_first_window_that_scans_every_locator_is_refused() {
    let dirs = Directories::default();
    let collections = [ordered(&[Projection {
        field: 9,
        descending: true,
    }])];
    let catalog = Descriptor {
        sources: &[],
        collections: &collections,
    };
    let wrapped = Probe::new(Counted::new(store(&dirs)), Seed::ScanWholeOrder);
    let mut port =
        Engine::new_origin_selected(&catalog, wrapped, APP, NAME, ProjectedOrigin::LINKS).unwrap();
    filled(&mut port, 100);
    port.store().inner().take();
    let window = port.read(&Cut::Low, false, 20).unwrap();
    assert_eq!(visible(&window), numbered(100, true)[..20]);
    let counts = port.store().inner().take();
    assert_eq!(counts.order_reads, 100, "the seed must scan extra locators");
    let error = check_window_work(counts, 20).unwrap_err();
    assert!(error.starts_with("ordered window exceeded its read law"));
    println!("{error}");
}

#[test]
fn a_refused_or_aborted_order_move_keeps_all_records() {
    let dirs = Directories::default();
    let collections = [ordered(&[Projection {
        field: 9,
        descending: true,
    }])];
    let catalog = Descriptor {
        sources: &[],
        collections: &collections,
    };
    let mut port = Engine::new_origin_selected(
        &catalog,
        Probe::new(store(&dirs), Seed::None),
        APP,
        NAME,
        ProjectedOrigin::LINKS,
    )
    .unwrap();
    let head = filled(&mut port, 100);
    let before = snapshot(port.store());
    let raise = Write::Put(note(0, 100));
    let refused = input(
        head.seq + 1,
        head,
        vec![raise.clone(), Write::Add(note(1, 200))],
    );
    assert_eq!(
        port.edit(refused.clone()),
        super::fixture::refused(refused.op, OriginRefusal::KeyPresent { index: 1 })
    );
    assert_eq!(snapshot(port.store()), before);
    port.store().stop_at(3, Stop::Before);
    let abort = input(head.seq + 2, head, vec![raise]);
    assert_eq!(
        port.edit(abort.clone()),
        EditDelivery::Reconcile { op: abort.op }
    );
    drop(port);
    let mut reopened =
        Engine::new_origin_selected(&catalog, store(&dirs), APP, NAME, ProjectedOrigin::LINKS)
            .unwrap();
    assert_eq!(OriginPort::open(&mut reopened, APP, NAME), Ok(head));
    assert_eq!(snapshot(reopened.store()), before);
    assert_eq!(
        visible(&reopened.read(&Cut::Low, false, 100).unwrap()),
        numbered(100, true)
    );
}

#[test]
fn descending_text_uses_exact_bytes_and_keeps_primary_ties_ascending() {
    let dirs = Directories::default();
    let collections = [Collection {
        order: &[Projection {
            field: 9,
            descending: true,
        }],
        ..COLLECTION
    }];
    let catalog = Descriptor {
        sources: &[],
        collections: &collections,
    };
    let mut store =
        Engine::new_origin_selected(&catalog, store(&dirs), APP, NAME, ProjectedOrigin::LINKS)
            .unwrap();
    let mut interim =
        OriginInterim::admit_selected(&catalog, APP, NAME, Some(EditLink::PROJECTED)).unwrap();
    for port in [&mut store as &mut dyn OriginPort, &mut interim] {
        let head = port.open(APP, NAME).unwrap();
        let lower = row("z", "a");
        let first = row("b", "a\0");
        let second = row("c", "a\0");
        let writes = [&lower, &second, &first]
            .map(|row| Write::Add(row.clone()))
            .into();
        let head = committed(port.edit(input(1, head, writes)));
        assert_eq!(
            visible(&port.read(&Cut::Low, false, 3).unwrap()),
            [first, second.clone(), lower.clone()]
        );
        let raises = vec![Write::Put(row("z", "a\0z")), Write::Remove(key("b"))];
        let head = committed(port.edit(input(2, head, raises)));
        let window = port.read(&Cut::Low, false, 3).unwrap();
        assert_eq!(window.head, head);
        assert_eq!(visible(&window), [row("z", "a\0z"), second]);
    }
}

/// The two browser writers in web/tests/local-store.test.mjs have disjoint keys.
/// Any interleaving must give this same ordered run.
#[test]
fn browser_writer_schedule() {
    let dirs = Directories::default();
    let collections = [ordered(&[Projection {
        field: 9,
        descending: true,
    }])];
    let catalog = Descriptor {
        sources: &[],
        collections: &collections,
    };
    let mut port =
        Engine::new_origin_selected(&catalog, store(&dirs), APP, NAME, ProjectedOrigin::LINKS)
            .unwrap();
    let mut head = OriginPort::open(&mut port, APP, NAME).unwrap();
    let mut seed = 1218u32;
    let mut draw = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        seed as usize
    };
    let mut model = std::collections::BTreeMap::new();
    for _ in 0..500 {
        let tab = draw() >> 31;
        let id = 2 * (draw() % 48) + tab;
        let stamp = draw() % 19;
        let point = if stamp == 0 {
            model.remove(&id);
            Write::Remove(key(&format!("{id:05}")))
        } else {
            model.insert(id, stamp);
            Write::Put(note(id, stamp))
        };
        head = committed(port.edit(input(head.seq + 1, head, vec![point])));
    }
    let mut rows: Vec<_> = model.into_iter().collect();
    rows.sort_by_key(|&(id, stamp)| (std::cmp::Reverse(stamp), id));
    let expected: Vec<_> = rows
        .into_iter()
        .map(|(id, stamp)| note(id, stamp))
        .collect();
    assert_eq!(
        visible(&port.read(&Cut::Low, false, 128).unwrap()),
        expected
    );
}
