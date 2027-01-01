#![cfg(debug_assertions)]
use super::*;
use crate::*;
#[derive(Clone, Debug, PartialEq)]
struct Shade(u32);
components! { looks: [Shade], }
fn sample() -> Looks {
    let mut looks = Looks::default();
    for n in 0..2 {
        looks.begin(Vec::new());
        looks.apply(
            &mut Vec::new(),
            &mut (0..2)
                .map(|i| {
                    (
                        (
                            Owner::Entity(Entity {
                                index: i,
                                generation: 0,
                            }),
                            Shade::ID,
                        ),
                        boxed(Shade(n)),
                        Default::default(),
                    )
                })
                .collect::<Vec<_>>(),
            &mut Delta::default(),
        );
    }
    looks
}
#[test]
fn proof_compares_every_renderer_observable() {
    let reference = sample();
    for seed in 0..10 {
        let mut changed = reference.clone();
        let key = changed.rows.keys().next().unwrap().clone();
        match seed {
            0 => changed.rows.get_mut(&key).unwrap().value = boxed(Shade(9)),
            1 => changed.rows.get_mut(&key).unwrap().before = Some(boxed(Shade(9))),
            2 => changed.serial += 1,
            3 => changed.emptied += 1,
            4 => changed.log.swap(0, 1),
            5 => changed.breaks.push(Entity {
                index: 0,
                generation: 0,
            }),
            6 => changed.rows.get_mut(&key).unwrap().changed += 1,
            7 => {
                let row = changed.rows.remove(&key).unwrap();
                changed.rows.insert(
                    (
                        Owner::Entity(Entity {
                            index: 3,
                            generation: 0,
                        }),
                        key.1,
                    ),
                    row,
                );
            }
            8 => changed.log[0].change = Change::Removed,
            _ => changed.log[0].serial += 1,
        }
        assert!(
            changed.first_unlike(&reference).is_some(),
            "observable seed {seed}"
        );
    }
    assert!(reference.first_unlike(&reference.clone()).is_none());
}

fn storage_same(a: &Looks, b: &Looks) -> bool {
    a.rows.len() == b.rows.len()
        && a.rows.iter().all(|(key, row)| {
            b.rows.locate(key) == a.rows.locate(key)
                && b.rows
                    .get(key)
                    .is_some_and(|other| match (&row.before, &other.before) {
                        (Some(a), Some(b)) => a.same(&**b),
                        (None, None) => true,
                        _ => false,
                    })
        })
}
#[test]
fn proof_clone_keeps_slots_holes_and_hidden_before() {
    let mut a = sample();
    let key = a.rows.keys().next().unwrap().clone();
    let extra = (
        Owner::Entity(Entity {
            index: 7,
            generation: 0,
        }),
        Shade::ID,
    );
    a.rows
        .insert(extra.clone(), a.rows.get(&key).unwrap().clone());
    a.rows.remove(&key);
    a.rows.remove(&extra);
    a.begin(Vec::new());
    let mut b = a.clone();
    const PENDING: &[&str] = &[];
    assert_eq!(
        storage_same(&a, &b),
        !PENDING.contains(&"layout"),
        "proof clone repacks slots or drops hidden before"
    );
    if PENDING.contains(&"layout") {
        return;
    }
    for n in [8, 9] {
        let key = (
            Owner::Entity(Entity {
                index: n,
                generation: 0,
            }),
            Shade::ID,
        );
        for looks in [&mut a, &mut b] {
            looks.apply(
                &mut Vec::new(),
                &mut [(key.clone(), boxed(Shade(n)), Default::default())],
                &mut Delta::default(),
            );
        }
        assert!(storage_same(&a, &b), "proof clone changes free-slot reuse");
    }
}

#[test]
fn seeded_repacked_clone_is_refused() {
    let mut source = sample();
    let first = source.rows.keys().next().unwrap().clone();
    source.rows.remove(&first);
    source.begin(Vec::new());
    let mut clone = source.clone();
    let mut repacked = Indexed::new();
    for (key, row) in clone.rows.iter() {
        repacked.insert(key.clone(), row.clone());
    }
    clone.rows = repacked;
    assert!(!storage_same(&source, &clone));
}

impl Looks {
    pub(crate) fn storage_matches(&self, other: &Self) -> bool {
        storage_same(self, other)
    }
    pub(crate) fn repack_proof(&mut self) {
        let mut rows = Indexed::new();
        for (key, row) in self.rows.iter() {
            rows.insert(key.clone(), row.clone());
        }
        self.rows = rows;
    }
}

trait ImmediateRows {
    fn insert(&mut self, key: RowKey, value: Row);
    fn remove(&mut self, key: &RowKey) -> Option<Row>;
    fn get_mut(&mut self, key: &RowKey) -> Option<&mut Row>;
}
impl ImmediateRows for Indexed<RowKey, Row> {
    fn get_mut(&mut self, key: &RowKey) -> Option<&mut Row> {
        self.locate(key).map(|slot| self.at_mut(slot))
    }
    fn insert(&mut self, key: RowKey, value: Row) {
        if let Some(slot) = self.locate(&key) {
            *self.at_mut(slot) = value;
            return;
        }
        self.prepare();
        let slot = self.prepare_insert(key);
        self.publish_insert(slot, value);
        self.publish();
    }
    fn remove(&mut self, key: &RowKey) -> Option<Row> {
        self.prepare();
        let slot = self.prepare_remove(key)?;
        let value = self.publish_remove(slot);
        self.publish();
        Some(value)
    }
}
