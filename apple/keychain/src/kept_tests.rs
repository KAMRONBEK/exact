//! A write behind another holder of the lease, with a wait short enough for a test.
use super::*;

/// A write that has no lease may not reach the Keychain.
struct Unreached;

impl SecOps for Unreached {
    fn copy(&self, _: Item) -> Result<Vec<u8>, i32> {
        panic!("read without the lease")
    }
    fn add(&self, _: Item, _: &[u8]) -> Result<(), i32> {
        panic!("added without the lease")
    }
    fn update(&self, _: Item, _: &[u8]) -> Result<(), i32> {
        panic!("changed without the lease")
    }
    fn delete(&self, _: Item) -> Result<(), i32> {
        panic!("removed without the lease")
    }
}

#[test]
fn a_write_behind_another_holder_of_the_lease_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let open = || KeptStore::in_directory(Unreached, "com.exact.vault", dir.path()).unwrap();
    let mut store = open();
    store.wait = Duration::from_millis(5);
    let held = open().headers().unwrap();
    for (seen, value) in [(None, Some("new")), (Some(None), Some("new")), (None, None)] {
        let refused = store.write("totp.entries", seen, value);
        assert!(
            matches!(refused, Err(ref why) if why.starts_with("secret EBUSY: ")),
            "{refused:?}"
        );
    }
    drop(held);
    assert!(store.hold().is_ok(), "the lease is free again");
}
