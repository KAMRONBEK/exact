//! Verify `World::publish_record` performs zero heap allocations when values
//! are unchanged, and allocates only for changed fields beside large unchanged ones.
use exact_game::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::borrow::Cow;
use std::cell::Cell;
use std::collections::BTreeMap;

struct CountingAlloc;

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static ALLOCS: Cell<usize> = const { Cell::new(0) };
    static BYTES: Cell<usize> = const { Cell::new(0) };
}

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNTING.with(Cell::get) {
            ALLOCS.with(|c| c.set(c.get() + 1));
            BYTES.with(|c| c.set(c.get() + layout.size()));
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if COUNTING.with(Cell::get) {
            ALLOCS.with(|c| c.set(c.get() + 1));
            BYTES.with(|c| c.set(c.get() + layout.size()));
        }
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if COUNTING.with(Cell::get) {
            ALLOCS.with(|c| c.set(c.get() + 1));
            BYTES.with(|c| c.set(c.get() + new_size));
        }
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

fn measure_allocs<R>(f: impl FnOnce() -> R) -> (usize, usize, R) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            COUNTING.with(|c| c.set(false));
        }
    }
    ALLOCS.with(|c| c.set(0));
    BYTES.with(|c| c.set(0));
    COUNTING.with(|c| c.set(true));
    let _reset = Reset;
    let out = f();
    COUNTING.with(|c| c.set(false));
    let allocs = ALLOCS.with(Cell::get);
    let bytes = BYTES.with(Cell::get);
    (allocs, bytes, out)
}

#[derive(Default, Data, Clone)]
struct Fruit {
    id: u32,
    label: String,
    weight: f64,
    value: u32,
    mutated: bool,
}

type StaticCow = Cow<'static, str>;

#[derive(Default, Data)]
struct RichHud {
    status: String,
    cow: StaticCow,
    flag: bool,
    unit: (),
    signed: i64,
    unsigned: u64,
    neg_zero: f64,
    nan_val: f64,
    inf_val: f64,
    opt_none: Option<u32>,
    opt_some: Option<Fruit>,
    nested_opt: Option<Option<u32>>,
    tuple: (u32, String, bool),
    array: [f32; 4],
    pos: Vec3,
    rot: Quat,
    u8s: Vec<u8>,
    u16s: Vec<u16>,
    u32s: Vec<u32>,
    f32s: Vec<f32>,
    backpack: Vec<Fruit>,
    by_name: BTreeMap<String, Fruit>,
}

fn make_fruits(n: u32) -> Vec<Fruit> {
    (0..n)
        .map(|id| Fruit {
            id,
            label: format!("Golden carrot {id}"),
            weight: 1.25 + id as f64 / 7.0,
            value: 30 + id % 17,
            mutated: id % 5 == 0,
        })
        .collect()
}

#[test]
fn unchanged_rich_record_allocates_nothing() {
    let world = World::new(60, 0);
    let mut by_name = BTreeMap::new();
    for fruit in make_fruits(200) {
        by_name.insert(format!("k{:03}", fruit.id), fruit);
    }
    let mut hud = RichHud {
        status: "day 1".into(),
        cow: Cow::Borrowed("static"),
        flag: true,
        unit: (),
        signed: -9_007_199_254_740_991,
        unsigned: 9_007_199_254_740_991,
        neg_zero: -0.0,
        nan_val: f64::from_bits(0x7ff8_0000_0000_0001),
        inf_val: f64::NEG_INFINITY,
        opt_none: None,
        opt_some: Some(Fruit {
            id: 7,
            label: "melon".into(),
            weight: 3.5,
            value: 99,
            mutated: true,
        }),
        nested_opt: Some(None),
        tuple: (42, "pair".into(), false),
        array: [0.0, -0.0, 1.5, f32::INFINITY],
        pos: Vec3::new(1.0, 2.0, 3.0),
        rot: Quat::IDENTITY,
        u8s: (0..128u8).collect(),
        u16s: (0..64u16).collect(),
        u32s: (0..64u32).collect(),
        f32s: vec![-0.0, 1.25, f32::from_bits(0xffa1_2345), f32::INFINITY],
        backpack: make_fruits(200),
        by_name,
    };

    world.publish_record(&hud);
    let epoch = world.mutation_epoch();
    let journal = world.journal_next();

    let (allocs, bytes, ()) = measure_allocs(|| world.publish_record(&hud));
    assert_eq!((allocs, bytes), (0, 0));
    assert_eq!(world.mutation_epoch(), epoch);
    assert_eq!(world.journal_next(), journal);

    // Different NaN payloads still match with zero allocations.
    hud.nan_val = f64::from_bits(0xfff8_0000_0000_0042);
    hud.f32s[2] = f32::from_bits(0x7fc0_1234);
    let (allocs, bytes, ()) = measure_allocs(|| world.publish_record(&hud));
    assert_eq!((allocs, bytes), (0, 0));
    assert_eq!(world.mutation_epoch(), epoch);
    assert_eq!(world.journal_next(), journal);
}

#[test]
fn changing_one_field_does_not_allocate_for_large_unchanged_siblings() {
    #[derive(Default, Data)]
    struct Hud {
        status: String,
        backpack: Vec<Fruit>,
    }

    let small_world = World::new(60, 0);
    let mut small = Hud {
        status: "day 1".into(),
        backpack: make_fruits(1),
    };
    small_world.publish_record(&small);
    small.status = "day 2".into();
    let (small_allocs, small_bytes, ()) = measure_allocs(|| small_world.publish_record(&small));
    assert!(small_allocs > 0);

    let large_world = World::new(60, 0);
    let mut large = Hud {
        status: "day 1".into(),
        backpack: make_fruits(2_000),
    };
    large_world.publish_record(&large);
    large.status = "day 2".into();
    let (large_allocs, large_bytes, ()) = measure_allocs(|| large_world.publish_record(&large));

    assert_eq!(
        (large_allocs, large_bytes),
        (small_allocs, small_bytes),
        "unchanged 2,000-item sibling must perform zero allocations"
    );
}

#[test]
fn deep_nesting_within_inline_depth_and_wide_unsorted_128_field_struct_allocate_nothing() {
    #[derive(Default)]
    struct DeepRecord {
        depth: usize,
    }
    impl Data for DeepRecord {
        fn write(&self, w: &mut dyn Writer) {
            w.begin_struct();
            w.field("deep");
            for _ in 0..self.depth {
                w.begin_struct();
                w.field("n");
            }
            42u32.write(w);
            for _ in 0..self.depth {
                w.end_struct();
            }
            w.end_struct();
        }
        fn read(&mut self, _: &mut dyn Reader) -> Result<(), DataError> {
            Ok(())
        }
    }

    #[derive(Default)]
    struct Unsorted128 {
        keys: Vec<String>,
    }
    impl Data for Unsorted128 {
        fn write(&self, w: &mut dyn Writer) {
            w.begin_struct();
            w.field("wide");
            w.begin_struct();
            for (i, k) in self.keys.iter().enumerate() {
                w.field(k);
                (i as u32).write(w);
            }
            w.end_struct();
            w.end_struct();
        }
        fn read(&mut self, _: &mut dyn Reader) -> Result<(), DataError> {
            Ok(())
        }
    }

    let world = World::new(60, 0);
    let deep = DeepRecord { depth: 32 };
    world.publish_record(&deep);
    let (allocs, bytes, ()) = measure_allocs(|| world.publish_record(&deep));
    assert_eq!((allocs, bytes), (0, 0));

    let wide = Unsorted128 {
        keys: (0..128).rev().map(|i| format!("k{i:03}")).collect(),
    };
    world.publish_record(&wide);
    let (allocs, bytes, ()) = measure_allocs(|| world.publish_record(&wide));
    assert_eq!((allocs, bytes), (0, 0));
}

#[test]
fn top_level_btree_map_and_empty_record_allocate_nothing_when_unchanged() {
    #[derive(Default, Data)]
    struct Empty {}

    let world = World::new(60, 0);
    let mut map = BTreeMap::new();
    for i in 0..200u32 {
        map.insert(format!("field_{i:03}"), i);
    }
    world.publish_record(&map);
    let (allocs, bytes, ()) = measure_allocs(|| world.publish_record(&map));
    assert_eq!((allocs, bytes), (0, 0));

    let (allocs, bytes, ()) = measure_allocs(|| world.publish_record(&Empty {}));
    assert_eq!((allocs, bytes), (0, 0));

    // Inaccurate `begin_seq(len)` hints still match in place with zero allocations.
    #[derive(Default)]
    struct HintedSeq {
        hint: usize,
        items: Vec<u32>,
    }
    impl Data for HintedSeq {
        fn write(&self, w: &mut dyn Writer) {
            w.begin_struct();
            w.field("seq");
            w.begin_seq(self.hint);
            for &v in &self.items {
                w.item();
                v.write(w);
            }
            w.end_seq();
            w.end_struct();
        }
        fn read(&mut self, _: &mut dyn Reader) -> Result<(), DataError> {
            Ok(())
        }
    }
    let items = vec![1, 2, 3, 4];
    world.publish_record(&HintedSeq {
        hint: 4,
        items: items.clone(),
    });
    for hint in [0, 2, 4, 100] {
        let seq = HintedSeq {
            hint,
            items: items.clone(),
        };
        let (allocs, bytes, ()) = measure_allocs(|| world.publish_record(&seq));
        assert_eq!((allocs, bytes), (0, 0), "hint {hint}");
    }
}
