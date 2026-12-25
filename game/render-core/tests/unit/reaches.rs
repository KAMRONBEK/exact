/// The keys a scope lists are its records, world records of entities included,
/// each once and in key order: the world's against what it draws, a view's
/// apart from it.
#[cfg(debug_assertions)]
fn keys_listed(seed: bool) -> Result<(), String> {
    use super::{Key, Store};
    use crate::poses::Instances;
    use crate::renderer::RenderFault;
    use exact_game_core::{Entity, Owner, ViewId};
    let entity = |index, generation| Owner::Entity(Entity { index, generation });
    let instance = Owner::Instance {
        scope: (0, u32::MAX),
        key: [7u8][..].into(),
    };
    let view = Some(ViewId(1));
    let world: Vec<Key> = vec![
        (None, entity(3, 0), 0),
        (None, entity(1, 0), 1),
        (None, instance.clone(), 0),
        (None, entity(1, 1), 0),
        (None, entity(1, 0), 0),
    ];
    let (mut store, mut poses) = (Store::new(8), Instances::default());
    if seed {
        store.faults |= 1 << RenderFault::KeysFromMap as u32;
    }
    for (n, key) in world.iter().chain([&(view, entity(2, 0), 0)]).enumerate() {
        store.set(key.clone(), &super::Draw::new(n as u64), &mut poses, false);
    }
    let mut sorted = world.clone();
    sorted.sort();
    let listed = store.keys(None);
    if listed != sorted {
        return Err(format!(
            "the world's keys listed {listed:?}, not {sorted:?}"
        ));
    }
    let mut drawn: Vec<&Owner> = store.drawn(None).map(|(owner, _)| owner).collect();
    drawn.sort();
    if !drawn.iter().copied().eq(listed.iter().map(|key| &key.1)) {
        return Err(format!(
            "the world draws {drawn:?}, its keys list {listed:?}"
        ));
    }
    if store.keys(view) != [(view, entity(2, 0), 0)] {
        return Err(format!("a view's keys listed {:?}", store.keys(view)));
    }
    Ok(())
}

#[cfg(debug_assertions)]
#[test]
fn a_scope_lists_its_records_world_entities_included() {
    keys_listed(false).unwrap();
}

#[cfg(debug_assertions)]
#[test]
fn seeded_keys_listed_from_the_map_alone_are_refused() {
    let error = keys_listed(true).unwrap_err();
    assert!(error.contains("the world's keys listed"), "{error}");
}
/// Three records ordered by their poses, keyed 0, 10 and 20; the first's pose
/// moves it to 25. The spans of keys 10 to 20 and the revision, before and
/// after.
#[cfg(debug_assertions)]
#[allow(clippy::type_complexity)]
fn rekeyed(seed: bool) -> [(Vec<(u32, u32)>, u64); 2] {
    use super::{Draw, Store};
    use crate::poses::Instances;
    use crate::renderer::RenderFault;
    use exact_game_core::math::{Pose, Vec3};
    use exact_game_core::{Entity, Owner};
    let (mut store, mut poses) = (Store::new(8), Instances::default());
    store.has_pose_order = true;
    let rule: Option<super::PoseOrder> = Some(|_, pose| pose.translation.x as u64);
    if seed {
        store.faults |= 1 << RenderFault::RekeyUnrevised as u32;
    }
    for n in 0..3 {
        let owner = Owner::Entity(Entity {
            index: n,
            generation: 0,
        });
        let draw = Draw::new(10 * n as u64).ordered_by_pose(true);
        store.set((None, owner, 0), &draw, &mut poses, false);
    }
    let read = |store: &Store| (store.spans(None, &(10..21)), store.revision);
    store.reorder_with::<false>(None, |_| Pose::IDENTITY, rule, false);
    let before = read(&store);
    let moved = Pose {
        translation: Vec3::new(25.0, 0.0, 0.0),
        ..Pose::IDENTITY
    };
    store.moved(None, 0, &moved, None);
    store.reorder_with::<false>(None, |_| moved, rule, false);
    [before, read(&store)]
}

/// A record its pose moves in its list advances the revision, watched or not:
/// a kept order holds by the revision, and the spans it drew move with it.
#[cfg(debug_assertions)]
#[test]
fn a_record_moved_in_its_list_advances_the_revision() {
    let [before, after] = rekeyed(false);
    assert!(
        before.0 != after.0 && after.1 > before.1,
        "{before:?} {after:?}"
    );
}

#[cfg(debug_assertions)]
#[test]
fn seeded_move_that_leaves_the_revision_is_refused() {
    let [before, after] = rekeyed(true);
    assert!(
        before.0 != after.0 && after.1 == before.1,
        "{before:?} {after:?}"
    );
}

/// A release store carries no fault word: its size is what the fields a release
/// build declares take, laid out largest alignment first with padding only at the
/// end, so a field added to every release store is seen here at any width.
#[cfg(not(debug_assertions))]
#[test]
fn a_release_store_carries_no_fault_word() {
    use super::*;
    use std::mem::{align_of, size_of};
    let fields = size_of::<Vec<Option<Row>>>()
        + size_of::<Option<Box<dyn SeamRecords>>>()
        + size_of::<KeyMap<ScopeKey, List>>()
        + size_of::<Chunks>()
        + 2 * size_of::<Mirror>()
        + size_of::<Payloads>()
        + size_of::<Option<Box<crate::clip::ClipTable>>>()
        + size_of::<Option<&crate::clip::ClipHooks>>()
        + 3 * size_of::<bool>()
        + size_of::<Vec<OwnerChange>>()
        + size_of::<&OrderHooks>()
        + 2 * size_of::<u64>()
        + size_of::<Vec<(u32, Pose)>>()
        + size_of::<KeyMap<ScopeKey, Vec<u32>>>()
        + size_of::<OrderedMap<Key, u32>>()
        + size_of::<KeySet<u32>>()
        + size_of::<u32>()
        + size_of::<Vec<u32>>();
    let size = fields.next_multiple_of(align_of::<Store>());
    assert_eq!(size_of::<Store>(), size);
}

/// The release store's size where a pointer is eight bytes: with its revision,
/// which a blended phase's kept order reads, and its clip table and hooks.
#[cfg(all(not(debug_assertions), target_pointer_width = "64"))]
#[test]
fn a_release_store_takes_1_168_bytes_where_a_pointer_is_eight() {
    assert_eq!(std::mem::size_of::<super::Store>(), 1_168);
}
