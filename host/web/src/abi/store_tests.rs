//! The page's store reaches a dev boot (`boot_plan`) as it reaches a built
//! site's (`boot`): a reload in the dev loop keeps its `persist` states.
use super::Bridge;
use exact_plan::Value;
use exact_runner::{DataError, DataSource};

struct NoData;
impl DataSource for NoData {
    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        Err(DataError::UnknownSource(source.into()))
    }
}

const UNITS: &str = r#"component App
  state units = "C" persist
  view
    text units
"#;

fn units(bridge: &Bridge<NoData>) -> Value {
    bridge
        .host
        .as_ref()
        .unwrap()
        .runner()
        .slot("units")
        .cloned()
        .unwrap()
}

#[test]
fn a_first_dev_boot_reads_the_pages_store() {
    crate::link::link_for_tests();
    let plan = contract::compile(UNITS).unwrap().encode();
    let mut bridge = Bridge::<NoData>::new();
    let stored = bridge.input_write(br#"[["exact.state.units", "\"F\""]]"#);
    assert!(bridge.store(stored));
    let len = bridge.input_write(&plan);
    bridge.boot_plan(len, NoData, 400., 400., "/");
    assert_eq!(units(&bridge), Value::from("F"));
    // A restart beside the running host carries its store over a snapshot.
    let stored = bridge.input_write(br#"[["exact.state.units", "\"K\""]]"#);
    assert!(bridge.store(stored));
    let len = bridge.input_write(&plan);
    bridge.boot_plan(len, NoData, 400., 400., "/");
    assert_eq!(units(&bridge), Value::from("F"));

    // A peer tab's write updates the slot, a kept secret's text before it
    // holding a NUL, and a peer removal restores the captured initial value
    // without writing it back to the store.
    let updated =
        bridge.input_write(br#"[null, [["token", "a\u0000b"], ["exact.state.units", "\"K\""]]]"#);
    let out_len = bridge.store_changed(updated, false) as usize;
    let batch = std::str::from_utf8(bridge.output_bytes(out_len)).unwrap();
    assert!(batch.contains("\"K\""), "{batch}");
    assert!(!batch.contains("\"op\":\"store\""), "{batch}");
    assert_eq!(units(&bridge), Value::from("K"));

    let cleared = bridge.input_write(br#"["exact.state.units", []]"#);
    let out_len = bridge.store_changed(cleared, false) as usize;
    let batch = std::str::from_utf8(bridge.output_bytes(out_len)).unwrap();
    assert!(batch.contains("\"C\""), "{batch}");
    assert!(!batch.contains("\"op\":\"store\""), "{batch}");
    assert_eq!(units(&bridge), Value::from("C"));
    assert_eq!(
        bridge.host.as_ref().unwrap().runner().persisted("units"),
        None
    );

    // Bytes that are not a change, a bare snapshot among them, change nothing
    // and say so.
    for malformed in [
        &b"exact.state.units\0\"K\""[..],
        br#"[["exact.state.units", "\"K\""]]"#,
    ] {
        let len = bridge.input_write(malformed);
        let out_len = bridge.store_changed(len, false) as usize;
        let batch = std::str::from_utf8(bridge.output_bytes(out_len)).unwrap();
        assert!(
            batch.contains("store changed: expected [name or null, [[name, value], …]]"),
            "{batch}"
        );
        assert_eq!(units(&bridge), Value::from("C"));
    }
    let malformed = bridge.input_write(b"exact.state.units\0\"K\"");
    assert!(!bridge.store(malformed));
}
