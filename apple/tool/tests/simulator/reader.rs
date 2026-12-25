use super::*;
use exact_apple_session as apple;
use exact_scene::*;
use std::{collections::BTreeSet, ffi::c_void};

pub struct Reader(pub *mut c_void);
impl Reader {
    pub fn new() -> Self {
        Self(unsafe { apple::exact_snapshot_create() })
    }
}
impl Drop for Reader {
    fn drop(&mut self) {
        unsafe { apple::exact_snapshot_free(self.0) }
    }
}

// Read the actual Apple boundary, including absent rows and removed identities.
pub fn compare(raw: *mut c_void, expected: &Snapshot, domain: &BTreeSet<u32>) -> Vec<String> {
    let mut failures = vec![];
    macro_rules! same {
        ($a:expr,$b:expr,$what:expr) => {
            if $a != $b {
                failures.push($what.to_string());
            }
        };
    }
    unsafe {
        same!(
            *apple::exact_snapshot_header(raw),
            expected.header,
            "header"
        );
        let mut count = 0;
        let pointer = apple::exact_snapshot_order(raw, &mut count);
        same!(
            std::slice::from_raw_parts(pointer, count).to_vec(),
            expected.reading_order(),
            "reading order"
        );
        let pointer = apple::exact_snapshot_all(raw, &mut count);
        same!(
            std::slice::from_raw_parts(pointer, count).to_vec(),
            expected.all_reading_order(),
            "all nodes"
        );
        let pointer = apple::exact_snapshot_entries(raw, &mut count);
        same!(
            std::slice::from_raw_parts(pointer, count).to_vec(),
            expected
                .entries()
                .into_iter()
                .map(|(e, _)| *e)
                .collect::<Vec<_>>(),
            "entries"
        );
        for &id in domain {
            same!(
                apple::exact_snapshot_node(raw, id).as_ref().copied(),
                expected.item(id).map(|i| i.node),
                format!("node {id}")
            );
            same!(
                apple::exact_snapshot_parent(raw, id),
                expected.parent(id).map_or(-1, i64::from),
                format!("parent {id}")
            );
            same!(
                apple::exact_snapshot_font(raw, id).as_ref().copied(),
                expected.row::<Font>(id).map(|(r, _)| *r),
                format!("font {id}")
            );
            same!(
                apple::exact_snapshot_role(raw, id),
                expected.role(id).unwrap_or(Role::None) as u32,
                format!("role {id}")
            );
            same!(
                apple::exact_snapshot_inert(raw, id),
                expected.inert(id),
                format!("inert {id}")
            );
            same!(
                apple::exact_snapshot_navigation_covered(raw, id),
                expected.navigation_covered(id),
                format!("navigation covered {id}")
            );
            let text = apple::exact_snapshot_text(raw, id, &mut count);
            same!(
                std::slice::from_raw_parts(text, count),
                expected
                    .row::<Text>(id)
                    .map_or("", |(_, s)| s.as_str())
                    .as_bytes(),
                format!("text {id}")
            );
            let name = apple::exact_snapshot_name(raw, id, &mut count);
            same!(
                std::slice::from_raw_parts(name, count),
                expected.name(id).unwrap_or_default().as_bytes(),
                format!("name {id}")
            );
            let children = apple::exact_snapshot_children(raw, id, &mut count);
            same!(
                std::slice::from_raw_parts(children, count),
                expected.item(id).map_or(&[][..], |i| i.children.as_slice()),
                format!("children {id}")
            );
        }
    }
    struct Rows<'a> {
        raw: *mut c_void,
        expected: &'a Snapshot,
        domain: &'a BTreeSet<u32>,
        failures: &'a mut Vec<String>,
    }
    impl Visit for Rows<'_> {
        fn side<R: Side>(&mut self) {
            if !R::BY_NODE {
                return;
            }
            for &id in self.domain {
                let actual = unsafe {
                    apple::exact_snapshot_row(self.raw, R::TABLE as u32, u64::from(id))
                        .cast::<R>()
                        .as_ref()
                        .copied()
                };
                if actual != self.expected.row::<R>(id).map(|(r, _)| *r) {
                    self.failures.push(format!("{:?} {id}", R::TABLE));
                }
            }
        }
    }
    each_side(&mut Rows {
        raw,
        expected,
        domain,
        failures: &mut failures,
    });
    failures
}

#[test]
fn accepting_a_wrong_base_is_refused_by_the_same_apple_reader_comparison() {
    fn attempt(seed: bool) -> Vec<String> {
        let mut producer = Producer::new(1, 1).unwrap();
        let mut t = super::list();
        let first = producer.next(t.clone()).unwrap().unwrap();
        let mut expected = Snapshot::default();
        expected.apply(&first).unwrap();
        let reader = Reader::new();
        unsafe {
            assert!(apple::exact_snapshot_apply(
                reader.0,
                (&first as *const Revision).cast()
            ))
        };
        producer
            .acknowledge(&Acknowledgement::new(1, 1, 1))
            .unwrap();
        t.sides.texts.get_mut(&2).unwrap().1 = "Changed".into();
        let mut next = producer.next(t).unwrap().unwrap();
        next.header.base += 1;
        let accepted = unsafe {
            if seed {
                apple::exact_snapshot_seed_base(reader.0, (&next as *const Revision).cast())
            } else {
                apple::exact_snapshot_apply(reader.0, (&next as *const Revision).cast())
            }
        };
        let wanted = expected.apply(&next).is_ok();
        let mut failures = compare(reader.0, &expected, &BTreeSet::from([1, 2, 3, 4, 100]));
        if accepted != wanted {
            failures.push("acceptance".into())
        };
        failures
    }
    assert!(attempt(false).is_empty());
    assert!(!attempt(true).is_empty(), "wrong-base reader seed escaped");
}
