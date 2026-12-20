use super::*;

#[test]
fn seeded_resource_inventory_refuses_replaced_files_and_unrelated_providers() {
    use verify::Entry;
    let record = |table: &'static [u8], value: Option<&'static [u8]>| {
        let mut receipt = Receipt::default();
        for (name, data) in [
            ("resources.arsc", Some(table)),
            ("res/layout/card.xml", value),
        ] {
            if let Some(data) = data {
                receipt
                    .record(&Entry {
                        name,
                        data,
                        uncompressed_len: data.len(),
                        method: 0,
                    })
                    .unwrap();
            }
        }
        receipt
    };
    let modules = b"local/card";
    let mut reference = record(b"table", Some(b"view"));
    reference.modules = digest(modules);
    let receipt = serde_json::to_vec(&reference).unwrap();
    let verify = |r: Receipt| r.verify(Some(&receipt), Some(modules));
    verify(record(b"table", Some(b"view"))).unwrap();
    assert!(verify(record(b"other", Some(b"view"))).is_err());
    assert!(verify(record(b"table", Some(b"edit"))).is_err());
    assert!(verify(record(b"table", None)).is_err());
    assert!(record(b"table", Some(b"view"))
        .verify(Some(&receipt), Some(b"other"))
        .is_err());
    assert!(record(b"table", Some(b"view")).verify(None, None).is_err());
}
