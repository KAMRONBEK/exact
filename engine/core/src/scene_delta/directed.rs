use crate::{
    shared::{Handle, Pool},
    slot::SLOT_LIMIT,
    CoreFault,
};
const WORDS: usize = 64;
const PAGE_SLOTS: u32 = (WORDS * 64) as u32;
const SET_PAGES: usize = (SLOT_LIMIT / PAGE_SLOTS) as usize;
const _: () = assert!(SLOT_LIMIT % PAGE_SLOTS == 0);

#[derive(Clone)]
struct Page {
    words: [u64; WORDS],
    count: u16,
}

impl Default for Page {
    fn default() -> Self {
        Self {
            words: [0; WORDS],
            count: 0,
        }
    }
}

/// The nodes that a set names.
#[derive(Clone, Copy)]
pub(super) enum Members {
    /// A node with a parent.
    Directed,
    /// A node that [`Properties::navigates`](super::Properties::navigates) accepts.
    Pane,
    /// A node with an `id`, which a command can name.
    Named,
    /// A node with a `testId`.
    Tested,
}

#[derive(Clone, Default)]
struct Dir {
    pages: [Option<Handle<Page>>; SET_PAGES],
    /// In the root, which is the directory of the directed slots, those of the other sets.
    others: [Option<Handle<Dir>>; 3],
}

fn place(slot: u32) -> (usize, usize) {
    ((slot / PAGE_SLOTS) as usize, (slot % PAGE_SLOTS) as usize)
}

/// Persistent paged bitmaps of slots, one for each kind of [`Members`], backed by fallible
/// [`Pool`]s. A set has a directory from its first member on. Cloning retains only the root
/// handle (zero heap allocations).
#[derive(Clone)]
pub(super) struct NodeSets {
    /// How often a test identifier, or the number of a node that has one, changed.
    pub(super) names: u64,
    pages: Pool<Page>,
    /// The directories share the root's pool.
    root: Handle<Dir>,
}

impl NodeSets {
    pub(super) fn new() -> Result<Self, CoreFault> {
        Ok(Self {
            names: 0,
            pages: Pool::default(),
            root: Pool::default().put(Dir::default())?,
        })
    }

    pub(super) fn give_back(&self) {
        self.pages.give_back();
        self.root.pool().give_back();
    }

    #[cfg(debug_assertions)]
    pub(super) fn reclaims(&self) -> u64 {
        self.pages.reclaims() + self.root.pool().reclaims()
    }

    fn read<R>(&self, set: Members, read: impl FnOnce(&Dir) -> R) -> Option<R> {
        self.root.read(|root| match set {
            Members::Directed => Some(read(root)),
            Members::Pane => Some(root.others[0].as_ref()?.read(read)),
            Members::Named => Some(root.others[1].as_ref()?.read(read)),
            Members::Tested => Some(root.others[2].as_ref()?.read(read)),
        })
    }

    /// The caller checked that membership changes.
    pub(super) fn set(&mut self, set: Members, slot: u32, present: bool) -> Result<(), CoreFault> {
        if slot >= SLOT_LIMIT {
            return Err(CoreFault::OutOfBounds);
        }
        let other = match set {
            Members::Directed => return Self::change(&self.pages, &mut self.root, slot, present),
            Members::Pane => 0,
            Members::Named => 1,
            Members::Tested => 2,
        };
        // Take the directory out of a private root: another handle would make it look shared.
        let sole = self.root.sole();
        let held = if sole {
            self.root.write(|d| d.others[other].take())
        } else {
            self.root.read(|d| d.others[other].clone())
        };
        let mut dir = match held {
            Some(dir) => dir,
            None => self.root.pool().put(Dir::default())?,
        };
        let changed = Self::change(&self.pages, &mut dir, slot, present);
        if sole {
            self.root.write(|d| d.others[other] = Some(dir));
            return changed;
        }
        changed?;
        let mut root = self.root.read(Clone::clone);
        root.others[other] = Some(dir);
        self.root = self.root.pool().put(root)?;
        Ok(())
    }

    /// Change one slot of a directory, in place if it is private. A refusal leaves it as it was.
    fn change(
        pages: &Pool<Page>,
        dir: &mut Handle<Dir>,
        slot: u32,
        present: bool,
    ) -> Result<(), CoreFault> {
        let (p, bit) = place(slot);
        let w = bit / 64;
        let mask = 1u64 << (bit % 64);
        // Borrow through the directory. Retaining its handle would make even a
        // private page look shared for the duration of the edit.
        let next_page = {
            let held = dir.get();
            let page = held.pages[p].as_ref();
            debug_assert_ne!(
                page.is_some_and(|h| h.read(|pg| pg.words[w] & mask != 0)),
                present
            );
            let update = |pg: &mut Page| {
                if present {
                    pg.words[w] |= mask;
                    pg.count += 1;
                } else {
                    pg.words[w] &= !mask;
                    pg.count -= 1;
                }
            };
            match page {
                Some(h) if !present && h.read(|pg| pg.count == 1) => None,
                Some(h) if dir.sole() && h.sole() => {
                    h.write(update);
                    return Ok(());
                }
                _ => {
                    let mut next = page.map(|h| h.read(Clone::clone)).unwrap_or_default();
                    update(&mut next);
                    Some(pages.put(next)?)
                }
            }
        };
        if dir.sole() {
            dir.write(|d| d.pages[p] = next_page);
        } else {
            let mut copy = dir.read(Clone::clone);
            copy.pages[p] = next_page;
            *dir = dir.pool().put(copy)?;
        }
        Ok(())
    }

    /// Visit slots in order until the callback returns false.
    pub(super) fn visit(&self, set: Members, mut visit: impl FnMut(u32) -> bool) {
        self.read(set, |d| {
            for (start, page) in (0u32..).step_by(PAGE_SLOTS as usize).zip(&d.pages) {
                let Some(page) = page else {
                    continue;
                };
                let more = page.read(|pg| {
                    for (base, &word) in (start..).step_by(64).zip(&pg.words) {
                        let mut rest = word;
                        while rest != 0 {
                            if !visit(base + rest.trailing_zeros()) {
                                return false;
                            }
                            rest &= rest - 1;
                        }
                    }
                    true
                });
                if !more {
                    break;
                }
            }
        });
    }

    /// The number of directed slots before `slot`.
    pub(super) fn rank(&self, slot: u32) -> u32 {
        let (p, bit) = place(slot);
        let rank = self.read(Members::Directed, |d| {
            let mut total = 0u32;
            for page in d.pages.iter().take(p).flatten() {
                total += page.read(|pg| u32::from(pg.count));
            }
            if let Some(Some(page)) = d.pages.get(p) {
                total += page.read(|pg| {
                    let w = bit / 64;
                    let mut n = 0u32;
                    for &word in &pg.words[..w] {
                        n += word.count_ones();
                    }
                    let b = bit % 64;
                    if b != 0 {
                        n += (pg.words[w] & ((1u64 << b) - 1)).count_ones();
                    }
                    n
                });
            }
            total
        });
        rank.unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_first_change_to_a_shared_page_copies_it() {
        use Members::{Directed, Named, Pane};
        let mut set = NodeSets::new().unwrap();
        for slot in [0, 63, 64, 4095, 4096, SLOT_LIMIT - 1] {
            set.set(Directed, slot, true).unwrap();
        }
        assert_eq!(set.pages.allocated_slots(), 3);
        let held = set.clone();
        set.set(Directed, 63, false).unwrap();
        set.set(Directed, 128, true).unwrap();
        set.set(Directed, 4095, false).unwrap();
        assert_eq!(set.pages.allocated_slots(), 4);
        assert_eq!(set.rank(4096), 3);
        assert_eq!(held.rank(4096), 4);
        let mut prefix = alloc::vec::Vec::new();
        held.visit(Directed, |slot| {
            prefix.push(slot);
            slot < 63
        });
        assert_eq!(prefix, [0, 63]);
        assert_eq!(set.rank(SLOT_LIMIT), 5);
        assert_eq!(
            slots(&held, Directed),
            [0, 63, 64, 4095, 4096, SLOT_LIMIT - 1]
        );
        // A change to one set leaves the others as they are.
        set.set(Pane, 0, true).unwrap();
        set.set(Named, SLOT_LIMIT - 1, true).unwrap();
        assert_eq!(set.rank(SLOT_LIMIT), 5);
        assert_eq!(slots(&set, Directed), [0, 64, 128, 4096, SLOT_LIMIT - 1]);
        assert_eq!(slots(&set, Pane), [0]);
        assert_eq!(slots(&set, Named), [SLOT_LIMIT - 1]);
    }

    fn slots(set: &NodeSets, of: Members) -> alloc::vec::Vec<u32> {
        let mut slots = alloc::vec::Vec::new();
        set.visit(of, |slot| {
            slots.push(slot);
            true
        });
        slots
    }

    #[test]
    fn a_set_without_members_holds_no_directory() {
        use Members::{Directed, Named, Pane};
        let mut set = NodeSets::new().unwrap();
        set.set(Directed, 1, true).unwrap();
        assert_eq!(set.root.pool().allocated_slots(), 1);
        set.set(Pane, 2, true).unwrap();
        assert_eq!(set.root.pool().allocated_slots(), 2);
        // A held clone keeps its members while the set changes.
        let held = set.clone();
        set.set(Pane, 3, true).unwrap();
        set.set(Named, 4, true).unwrap();
        assert_eq!(slots(&held, Pane), [2]);
        assert!(slots(&held, Named).is_empty());
        assert_eq!(slots(&set, Pane), [2, 3]);
        assert_eq!(slots(&set, Named), [4]);
        assert_eq!(slots(&set, Directed), [1]);
    }

    #[test]
    fn a_refused_page_leaves_the_set_as_it_was() {
        let mut set = NodeSets::new().unwrap();
        set.set(Members::Directed, 0, true).unwrap();
        set.pages.refuse_page();
        let mut firsts = (0..SLOT_LIMIT).step_by(PAGE_SLOTS as usize);
        let held: alloc::vec::Vec<u32> = firsts
            .by_ref()
            .take_while(|&slot| set.set(Members::Named, slot, true).is_ok())
            .collect();
        assert_eq!(held.len(), 15);
        assert_eq!(slots(&set, Members::Named), held);
    }
}
