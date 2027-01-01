use super::*;
use crate::{Table, TableBuilder};
use std::panic::catch_unwind;

#[derive(Debug, Clone, PartialEq)]
struct Order {
    price: f64,
    active: bool,
    name: String,
}

#[derive(Clone, Copy)]
struct OrderRow<'a> {
    bytes: &'a [u8],
    pool: &'a [u8],
}

impl<'a> OrderRow<'a> {
    fn price(&self) -> f64 {
        read_f64(self.bytes, 0)
    }
    fn active(&self) -> bool {
        read_bool(self.bytes, 8)
    }
    fn name(&self) -> &'a str {
        // SAFETY: `OrderRow` is only created by `Order::row` from an Exact-encoded table.
        unsafe { read_str(self.bytes, self.pool, 12) }
    }
}

unsafe impl Row for Order {
    const NAME: &'static str = "Order";
    const SCHEMA_ID: u64 = exact_slab::GOLDEN_ORDER_SCHEMA_ID;
    const ROW_STRIDE: usize = 24;
    const HAS_NULL_MASK: bool = false;
    type Ref<'a> = OrderRow<'a>;
    unsafe fn row<'a>(row_bytes: &'a [u8], pool: &'a [u8]) -> Self::Ref<'a> {
        OrderRow {
            bytes: row_bytes,
            pool,
        }
    }
    fn to_owned(row: Self::Ref<'_>) -> Self {
        Self {
            price: row.price(),
            active: row.active(),
            name: row.name().to_owned(),
        }
    }
    fn str_bytes(&self) -> usize {
        self.name.len()
    }
    fn write_row<S: RowSink>(&self, sink: &mut S) -> Result<(), &'static str> {
        sink.write_f64(0, self.price)?;
        sink.write_bool(8, self.active);
        sink.write_str(12, &self.name)?;
        Ok(())
    }
}

fn view_of(bytes: &[u8]) -> abi::View {
    abi::View {
        handle: 0,
        bytes: abi::Bytes {
            data: bytes.as_ptr(),
            length: bytes.len(),
        },
    }
}

#[test]
fn direct_open_reads_golden_table_and_refuses_damaged_inputs() {
    let good = exact_slab::GOLDEN_ORDER_BYTES;
    let good_view = view_of(&good);
    let rows = unsafe { Rows::<Order>::open_direct(&good_view) }.unwrap();
    assert_eq!(rows.len(), 2);
    let r0 = rows.get(0).unwrap();
    assert_eq!((r0.price(), r0.active(), r0.name()), (12.5, true, "hi"));
    let r1 = rows.get(1).unwrap();
    assert_eq!((r1.price(), r1.active(), r1.name()), (4.0, false, "ok"));
    assert!(rows.get(2).is_none());

    // Non-ASCII UTF-8 round-trip via exact_slab encoder.
    let layout = exact_slab::RowLayout::new(&[
        ("price", exact_slab::ColKind::F64, false),
        ("active", exact_slab::ColKind::Bool, false),
        ("name", exact_slab::ColKind::Str, false),
    ])
    .unwrap();
    let (words, len) = exact_slab::encode_words(&layout, 1, |_, c| match c {
        0 => Some(exact_slab::Cell::F64(12.5)),
        1 => Some(exact_slab::Cell::Bool(true)),
        2 => Some(exact_slab::Cell::Str("café")),
        _ => None,
    })
    .unwrap();
    let utf8_bytes: Vec<u8> = (0..len).map(|i| exact_slab::word_byte(&words, i)).collect();
    assert_eq!(
        unsafe { Rows::<Order>::open(&utf8_bytes) }
            .unwrap()
            .get(0)
            .unwrap()
            .name(),
        "café"
    );

    // Wrong schema, cutoffs, and null pointer are rejected by `open_direct` with `ERR_TABLE`.
    let mut wrong_schema = good.to_vec();
    wrong_schema[8] ^= 1;
    assert_eq!(
        unsafe { Rows::<Order>::open_direct(&view_of(&wrong_schema)) }.err(),
        Some(ERR_TABLE)
    );
    for cut in [0, 32, good.len() - 1] {
        assert_eq!(
            unsafe { Rows::<Order>::open_direct(&view_of(&good[..cut])) }.err(),
            Some(ERR_TABLE)
        );
    }
    let null_view = abi::View {
        handle: 0,
        bytes: abi::Bytes {
            data: core::ptr::null(),
            length: good.len(),
        },
    };
    assert_eq!(
        unsafe { Rows::<Order>::open_direct(&null_view) }.err(),
        Some(ERR_TABLE)
    );

    // Out-of-bounds string range panics instead of reading past the pool.
    let mut oob = good.to_vec();
    let rows_off = exact_slab::get32(&oob, 40) as usize;
    oob[rows_off + 16..rows_off + 20].copy_from_slice(&99u32.to_le_bytes());
    let opened = unsafe { Rows::<Order>::open(&oob) }.unwrap();
    assert!(catch_unwind(|| opened.get(0).unwrap().name()).is_err());
}

#[test]
fn table_builders_from_vec_iter_edit_in_place_and_direct_zero_copy() {
    let items = vec![
        Order {
            price: 12.5,
            active: true,
            name: "hi".into(),
        },
        Order {
            price: 4.0,
            active: false,
            name: "ok".into(),
        },
    ];

    // 1. From Vec matches golden bytes.
    let from_vec = Table::from(items.clone());
    assert_eq!(from_vec.as_bytes(), &exact_slab::GOLDEN_ORDER_BYTES);
    assert_eq!(from_vec.to_vec(), items);

    // 2. FromIterator matches golden bytes.
    let from_iter: Table<Order> = items.clone().into_iter().collect();
    assert_eq!(from_iter.as_bytes(), &exact_slab::GOLDEN_ORDER_BYTES);

    // 3. TableBuilder pushing rows matches golden bytes and refuses NaN atomically.
    let mut builder = TableBuilder::<Order>::with_capacity(2);
    builder.push(&items[0]).unwrap();
    assert!(builder
        .push(Order {
            price: f64::NAN,
            active: true,
            name: "bad".into(),
        })
        .is_err());
    assert_eq!(builder.len(), 1);
    builder.push(&items[1]).unwrap();
    let built = builder.finish();
    assert_eq!(built.as_bytes(), &exact_slab::GOLDEN_ORDER_BYTES);

    // 4. Clone counts a reference (same pointer); edit() copies only when shared.
    let cloned = built.clone();
    assert_eq!(built.data_ptr(), cloned.data_ptr());
    let mut ed_shared = built.edit();
    ed_shared
        .update(0, |o| {
            o.price = 99.0;
            o.active = false;
        })
        .unwrap();
    let edited_shared = ed_shared.finish();
    assert_ne!(edited_shared.data_ptr(), cloned.data_ptr());
    assert_eq!(cloned.get(0).unwrap().price(), 12.5);
    assert_eq!(edited_shared.get(0).unwrap().price(), 99.0);

    // 5. Unique edit() mutates in place with ZERO copy (same backing buffer pointer!).
    let orig_ptr = edited_shared.data_ptr();
    let mut ed_unique = edited_shared.edit();
    ed_unique
        .set(
            1,
            Order {
                price: 7.5,
                active: true,
                name: "ok".into(),
            },
        )
        .unwrap();
    // Atomic rollback on NaN inside unique edit leaves row 1 intact.
    assert!(ed_unique
        .set(
            1,
            Order {
                price: f64::INFINITY,
                active: false,
                name: "nope".into(),
            },
        )
        .is_err());
    let edited_unique = ed_unique.finish();
    assert_eq!(edited_unique.data_ptr(), orig_ptr);
    assert_eq!(edited_unique.get(1).unwrap().price(), 7.5);
    assert!(edited_unique.get(1).unwrap().active());

    // 6. Pushing rows on edit() works and preserves existing rows across threads.
    let mut ed_push = edited_unique.edit();
    ed_push
        .push(Order {
            price: 1.25,
            active: true,
            name: "café".into(),
        })
        .unwrap();
    let pushed = ed_push.finish();
    let handle = std::thread::spawn(move || {
        assert_eq!(pushed.len(), 3);
        assert_eq!(pushed.get(2).unwrap().name(), "café");
        pushed
    });
    let back = handle.join().unwrap();
    assert_eq!(back.len(), 3);

    // 7. Direct view handoff + round-trip back into `Table::from_direct` costs zero copies.
    let ptr_before = back.data_ptr();
    // A batch can answer two reads of the same cached table.
    let other = back.clone().into_direct_view();
    let view = back.into_direct_view();
    assert_eq!(other.bytes.data, ptr_before);
    unsafe { crate::table::drop_view(other.handle) };
    assert_ne!(view.handle, 0);
    assert_eq!(view.bytes.data, ptr_before);
    let round_trip = unsafe { Table::<Order>::from_direct(&view) }.unwrap();
    assert_eq!(round_trip.data_ptr(), ptr_before);
    assert_eq!(round_trip.get(2).unwrap().name(), "café");
    // Drop host view once; `round_trip` stays valid and frees the buffer when it drops.
    unsafe { crate::table::drop_view(view.handle) };
    assert_eq!(round_trip.get(2).unwrap().name(), "café");
    drop(round_trip);
}

#[test]
fn direct_call_thread_has_no_session_and_rejects_bad_str_arg() {
    assert!(catch_unwind(|| crate::reopen()).is_err());
    let bad = [0xFFu8, 0xFE];
    let bytes = abi::Bytes {
        data: bad.as_ptr(),
        length: bad.len(),
    };
    assert_eq!(unsafe { read_str_arg(&bytes) }, Err(ERR_UTF8));
}
