use super::{implemented, satisfies};

#[test]
fn npm_ranges_read_as_npm_reads_them() {
    let cases = [
        ("1.0.0 - 2.0.0", "2.0.0", true),
        ("1.0.0 - 2.0.0", "2.0.1", false),
        ("1.0 - 2.0", "2.0.9", true),
        ("1.0 - 2.0", "2.1.0", false),
        ("1 - 2", "2.9.9", true),
        ("1 - 2", "3.0.0", false),
        ("1 - 2", "0.9.9", false),
        ("v1.0.0 - v2.0.0", "1.5.0", true),
        (">= 1.0.0 < 2.0.0", "1.9.0", true),
        (">= 1.0.0 < 2.0.0", "2.0.0", false),
        ("^v1.0.0", "1.4.0", true),
        ("^v1.0.0", "2.0.0", false),
        (">=v1.2", "1.2.0", true),
        ("~ 1.2", "1.2.7", true),
        ("~ 1.2", "1.3.0", false),
        ("=v1.0.0", "1.0.0", true),
        ("1.x", "1.9.0", true),
        ("1", "1.2.3", true),
        ("1.0.1", "1.0.0", false),
        ("~0.9.0 || 2", "1.0.0", false),
        ("~0.9.0 || 2", "2.1.0", true),
    ];
    for (range, version, expected) in cases {
        assert_eq!(
            satisfies(version, range).ok(),
            Some(expected),
            "{range} {version}"
        );
    }
}

#[test]
fn an_implements_value_splits_after_its_scope() {
    assert_eq!(implemented("@fixture/x@^1.0"), ("@fixture/x", "^1.0"));
    assert_eq!(implemented("@fixture/x"), ("@fixture/x", ""));
    assert_eq!(implemented("instrument@"), ("instrument", ""));
    assert_eq!(implemented("instrument"), ("instrument", ""));
}
