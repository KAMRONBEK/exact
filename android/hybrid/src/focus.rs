//! Decode the keyboard group from the Android canvas.
pub(super) fn focus_order(bytes: &[u8], focused: i32, key: i32, options: i32) -> Vec<i32> {
    use exact_core_engine::recovery::{key_order, recovery_order, FocusCell, GroupKeys, Step};
    let Ok(focused) = usize::try_from(focused) else {
        return Vec::new();
    };
    let mut cells = Vec::new();
    let mut previous = None;
    for record in bytes.chunks_exact(16) {
        let word = |at: usize| u32::from_be_bytes(record[at..at + 4].try_into().unwrap());
        let id = word(4);
        if previous != Some(id) {
            cells.push(FocusCell {
                row: word(0),
                count: 0,
                left: f32::from_bits(word(8)) as f64,
                right: f32::from_bits(word(12)) as f64,
            });
            previous = Some(id);
        }
        cells.last_mut().unwrap().count += 1;
    }
    // Android KeyEvent codes. Zero asks for recovery after a revision.
    let order = if key == 0 {
        recovery_order(&cells, focused)
    } else {
        let step = match key {
            19 => Step::Up,
            20 => Step::Down,
            21 => Step::Left,
            22 => Step::Right,
            122 => Step::Home,
            123 => Step::End,
            _ => return Vec::new(),
        };
        let keys = match options & 3 {
            1 => GroupKeys::Column,
            2 => GroupKeys::Grid,
            _ => GroupKeys::Row,
        };
        key_order(
            &cells,
            focused,
            keys,
            step,
            options & 4 != 0,
            options & 8 != 0,
        )
        .unwrap_or_default()
    };
    order.into_iter().map(|i| i as i32).collect()
}

/// A listbox or a tree, as the canvas sends it when a key goes down.
#[cfg(any(test, exact_choice_keys))]
pub(crate) mod choice {
    use exact_scene::choices::{self, Choice, Items, Keys, Outline};
    use exact_scene::{state, Role};

    pub(crate) const IGNORE: i32 = -2;
    const PRESS: i32 = -1;

    const TREE: i32 = 1;
    const HORIZONTAL: i32 = 2;
    const RTL: i32 = 4;
    const TYPING: i32 = 8;

    const STOP: u8 = 1;
    const EXPANDED: u8 = 2;
    const COLLAPSED: u8 = 4;
    const TREEITEM: u8 = 8;
    const GROUP: u8 = 16;

    struct Element<'a> {
        parent: Option<u32>,
        children: Vec<u32>,
        bits: u8,
        label: &'a str,
    }

    /// Every element of the group in order, with the group first. An id is an index.
    struct Group<'a>(Vec<Element<'a>>);

    impl<'a> Group<'a> {
        /// Each record has the index of its parent, its bits, and the length and bytes of its
        /// label.
        fn read(mut bytes: &'a [u8]) -> Option<Self> {
            let mut all: Vec<Element> = Vec::new();
            while let Some((head, rest)) = bytes.split_first_chunk::<9>() {
                let word = |at: usize| u32::from_be_bytes(head[at..at + 4].try_into().unwrap());
                let (label, rest) = rest.split_at_checked(word(5) as usize)?;
                let parent = Some(word(0)).filter(|_| !all.is_empty());
                let id = all.len() as u32;
                if let Some(parent) = parent {
                    all.get_mut(parent as usize)?.children.push(id);
                }
                all.push(Element {
                    parent,
                    children: Vec::new(),
                    bits: head[4],
                    label: core::str::from_utf8(label).ok()?,
                });
                bytes = rest;
            }
            Some(Self(all))
        }
    }

    impl Outline for Group<'_> {
        fn parent(&self, id: u32) -> Option<u32> {
            self.0[id as usize].parent
        }

        fn children(&self, id: u32) -> &[u32] {
            &self.0[id as usize].children
        }

        fn role(&self, id: u32) -> Option<Role> {
            match self.0[id as usize].bits & (TREEITEM | GROUP) {
                TREEITEM => Some(Role::Treeitem),
                GROUP => Some(Role::Group),
                _ => None,
            }
        }

        fn state(&self, id: u32) -> u32 {
            let bits = self.0[id as usize].bits;
            (if bits & EXPANDED != 0 {
                state::EXPANDED
            } else {
                0
            }) | (if bits & COLLAPSED != 0 {
                state::COLLAPSED
            } else {
                0
            })
        }
    }

    impl Items for Group<'_> {
        fn state(&self, id: u32) -> u32 {
            Outline::state(self, id)
        }

        fn branch(&self, id: u32) -> Option<u32> {
            choices::branch(self, 0, id)
        }

        fn named(&self, id: u32, typed: &str) -> bool {
            choices::starts(self.0[id as usize].label, typed)
        }
    }

    pub(crate) fn choose(group: &[u8], focused: i32, key: &[u8], options: i32) -> i32 {
        let (Some(group), Ok(key)) = (Group::read(group), core::str::from_utf8(key)) else {
            return IGNORE;
        };
        let stops: Vec<u32> = (0u32..)
            .zip(&group.0)
            .filter(|(_, element)| element.bits & STOP != 0)
            .map(|(id, _)| id)
            .collect();
        let keys = Keys {
            tree: options & TREE != 0,
            horizontal: options & HORIZONTAL != 0,
            rtl: options & RTL != 0,
        };
        match choices::choose(
            &group,
            keys,
            &stops,
            focused as u32,
            key,
            options & TYPING != 0,
        ) {
            Choice::Focus(id) => id as i32,
            Choice::Press => PRESS,
            Choice::Ignore => IGNORE,
        }
    }
}

#[cfg(exact_choice_keys)]
pub(crate) mod published {
    use exact_scene::{choices, flag, state, Revision, Role, Snapshot, Table};

    /// How a listbox or a tree takes its keys, in two bits that only fields and elements with keys
    /// use otherwise. Bit 17 alone is a horizontal listbox, and bit 8 alone arrows that run from
    /// right to left. Both leave the keys to the app.
    pub(crate) fn choice_flags(
        scene: &Snapshot,
        id: u32,
        flags: u32,
        state: u32,
        value: u32,
    ) -> u32 {
        const HORIZONTAL: u32 = crate::FLAG_FIELD_BARE;
        const RTL: u32 = flag::FIELDEDITABLE;
        let role = scene.role(id);
        if !matches!(role, Some(Role::Listbox | Role::Tree)) || flags & flag::FIELDKEY != 0 {
            return 0;
        }
        let direction = if choices::controlled(scene, id) {
            HORIZONTAL | RTL
        } else if role == Some(Role::Listbox) && state & state::HORIZONTALGROUP == 0 {
            0
        } else if value & 1 != 0 {
            RTL
        } else if role == Some(Role::Listbox) {
            HORIZONTAL
        } else {
            0
        };
        // A scroller has no field state. Bit 9 marks a list with a row index.
        direction
            | if value & 2 != 0 {
                flag::FIELDREADONLY
            } else {
                0
            }
    }

    pub(crate) fn references_changed(rev: &Revision) -> bool {
        // An element takes its reference away with it, without a removal of the reference.
        const GONE: [u32; 2] = [Table::ComboReference as u32, Table::Node as u32];
        !rev.combo_references.is_empty() || rev.removals.iter().any(|r| GONE.contains(&r.table))
    }
}

#[test]
fn the_android_focus_records_preserve_rows_columns_and_slots() {
    let record = |row: u32, cell: u32, x: f32| {
        [row, cell, x.to_bits(), (x + 200.).to_bits()]
            .into_iter()
            .flat_map(u32::to_be_bytes)
    };
    let grid: Vec<_> = record(12, 3, 0.)
        .chain(record(12, 4, 200.))
        .chain(record(13, 5, 0.))
        .chain(record(13, 6, 200.))
        .collect();
    assert_eq!(focus_order(&grid, 1, 20, 2), [3]);
    assert_eq!(focus_order(&grid, 1, 123, 6), [3, 2]);
    assert_eq!(focus_order(&grid, 1, 22, 10), [0]);
    assert!(focus_order(&grid, 1, 22, 2).is_empty());
    let focus_order = |cells: &[u8], index| focus_order(cells, index, 0, 0);
    assert!(focus_order(&grid, -1).is_empty());
    assert_eq!(focus_order(&grid, 1), [0, 3, 2]);
    let bar: Vec<_> = (3..7).flat_map(|id| record(0, id, 0.)).collect();
    assert_eq!(focus_order(&bar, 2), [3, 1, 0]);
    assert_eq!(focus_order(&bar[..48], 2), [1, 0]);
    assert_eq!(focus_order(&bar, 1), [2, 3, 0]);
    let pairs: Vec<_> = [1, 1, 2, 2]
        .into_iter()
        .flat_map(|id| record(id, id, 0.))
        .collect();
    assert_eq!(focus_order(&pairs, 1), [0, 3, 2]);
}

#[test]
fn the_android_choice_records_hold_the_tree_and_its_labels() {
    let records = |elements: &[(u32, u8, &str)]| -> Vec<u8> {
        (elements.iter())
            .flat_map(|&(parent, bits, label)| {
                let mut record = parent.to_be_bytes().to_vec();
                record.push(bits);
                record.extend((label.len() as u32).to_be_bytes());
                record.extend(label.as_bytes());
                record
            })
            .collect()
    };
    // A tree with an open branch, its group and a closed branch.
    let tree = records(&[
        (0, 0, ""),
        (0, 1 | 2 | 8, "Folder"),
        (0, 16, ""),
        (2, 1 | 8, "Été"),
        (0, 1 | 4 | 8, "Readme"),
    ]);
    let key = |focused, key: &str, options| choice::choose(&tree, focused, key.as_bytes(), options);
    assert_eq!(key(1, "ArrowDown", 1), 3);
    assert_eq!(key(1, "ArrowRight", 1), 3);
    assert_eq!(key(1, "ArrowLeft", 1), -1);
    assert_eq!(key(3, "ArrowLeft", 1), 1);
    assert_eq!(key(3, "ArrowRight", 1 | 4), 1);
    assert_eq!(key(4, "ArrowRight", 1), -1);
    assert_eq!(key(1, "é", 1 | 8), 3);
    assert_eq!(key(1, "ArrowRight", 2), 3);
    assert_eq!(key(1, "ArrowDown", 2), -2);
    // An element that takes no focus, one that is not there, and a record that ends early.
    assert_eq!(key(2, "ArrowDown", 1), -2);
    assert_eq!(key(-1, "ArrowDown", 1), -2);
    assert_eq!(
        choice::choose(&tree[..tree.len() - 1], 1, b"ArrowDown", 1),
        -2
    );
}
