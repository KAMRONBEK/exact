//! Kept secrets for `exact:secrets` over a Security double (LLP 1172.009.000 D3, D4): a write
//! that names what its call saw changes nothing after another writer, and before first unlock a
//! kept name is unavailable even when the locked Keychain reports it absent.
use exact_apple_keychain::{
    Item, KeptStore, SecOps, DUPLICATE_ITEM, INTERACTION_NOT_ALLOWED, ITEM_NOT_FOUND,
    MISSING_ENTITLEMENT,
};
use std::collections::BTreeMap;
use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const KEY: &str = "JBSWY3DPEHPK3PXP";

/// A Keychain in memory. While `locked`, before first unlock, an item that exists cannot be read
/// and nothing can be written, but an item that does not exist reads absent, as a real Keychain
/// may answer.
#[derive(Clone, Default)]
struct Double {
    items: Arc<Mutex<BTreeMap<(String, String), Vec<u8>>>>,
    locked: Arc<AtomicBool>,
}

impl Double {
    fn key(item: Item) -> (String, String) {
        (item.service.to_owned(), item.account.to_owned())
    }

    fn writable(&self) -> Result<(), i32> {
        match self.locked.load(Ordering::SeqCst) {
            true => Err(INTERACTION_NOT_ALLOWED),
            false => Ok(()),
        }
    }
}

impl SecOps for Double {
    fn copy(&self, item: Item) -> Result<Vec<u8>, i32> {
        let items = self.items.lock().unwrap();
        let found = items.get(&Self::key(item)).ok_or(ITEM_NOT_FOUND)?;
        self.writable()?;
        Ok(found.clone())
    }

    fn add(&self, item: Item, data: &[u8]) -> Result<(), i32> {
        self.writable()?;
        let mut items = self.items.lock().unwrap();
        if items.contains_key(&Self::key(item)) {
            return Err(DUPLICATE_ITEM);
        }
        items.insert(Self::key(item), data.to_vec());
        Ok(())
    }

    fn update(&self, item: Item, data: &[u8]) -> Result<(), i32> {
        self.writable()?;
        let mut items = self.items.lock().unwrap();
        let found = items.get_mut(&Self::key(item)).ok_or(ITEM_NOT_FOUND)?;
        *found = data.to_vec();
        Ok(())
    }

    fn move_service(&self, item: Item, _: Item, service: &str) -> Result<(), i32> {
        self.writable()?;
        let mut items = self.items.lock().unwrap();
        let destination = Self::key(Item { service, ..item });
        if items.contains_key(&destination) {
            return Err(DUPLICATE_ITEM);
        }
        let bytes = items.remove(&Self::key(item)).ok_or(ITEM_NOT_FOUND)?;
        items.insert(destination, bytes);
        Ok(())
    }

    fn delete(&self, item: Item) -> Result<(), i32> {
        self.writable()?;
        let mut items = self.items.lock().unwrap();
        items
            .remove(&Self::key(item))
            .map(|_| ())
            .ok_or(ITEM_NOT_FOUND)
    }
}

fn store(ops: &Double, dir: &Path) -> KeptStore<Double> {
    KeptStore::in_directory(ops.clone(), "com.exact.vault", dir).unwrap()
}

#[test]
fn a_write_after_another_writer_changes_nothing() {
    let (ops, dir) = (Double::default(), tempfile::tempdir().unwrap());
    let (store, other) = (store(&ops, dir.path()), store(&ops, dir.path()));
    let name = "totp.entries";
    assert_eq!(store.write(name, Some(None), Some(KEY)), Ok(true));
    assert_eq!(other.write(name, None, Some("newer")), Ok(true));
    assert_eq!(store.write(name, Some(Some(KEY)), Some("stale")), Ok(false));
    assert_eq!(store.write(name, Some(Some(KEY)), None), Ok(false));
    assert_eq!(
        other.headers().unwrap().read(name),
        Ok(Some("newer".into()))
    );
    assert_eq!(store.read(name), Ok(Some("newer".into())));
    assert_eq!(store.write(name, Some(Some("newer")), None), Ok(true));
    assert_eq!(store.read(name), Ok(None));
    assert_eq!(store.write(name, Some(Some(KEY)), Some(KEY)), Ok(false));
}

#[test]
fn before_first_unlock_a_kept_name_is_unavailable_even_when_absent() {
    let (ops, dir) = (Double::default(), tempfile::tempdir().unwrap());
    let store = store(&ops, dir.path());
    assert_eq!(store.write("totp.entries", None, Some(KEY)), Ok(true));
    ops.locked.store(true, Ordering::SeqCst);
    for name in ["totp.entries", "never.kept"] {
        let read = store.read(name);
        assert!(
            matches!(read, Err(ref m) if m.starts_with("secret EUNAVAILABLE_LOCKED: ")),
            "{name}: {read:?}"
        );
    }
    let write = store.write("totp.entries", None, Some("later"));
    assert!(write.is_err(), "{write:?}");
    ops.locked.store(false, Ordering::SeqCst);
    assert_eq!(store.read("totp.entries"), Ok(Some(KEY.into())));
    assert_eq!(store.read("never.kept"), Ok(None));
}

/// The refusal of a read, whose text starts with the code of its cause.
fn refused(store: &KeptStore<impl SecOps>, code: &str) {
    let read = store.read("totp.entries");
    assert!(
        matches!(read, Err(ref m) if m.starts_with(code)),
        "{read:?}"
    );
}

#[test]
fn before_first_unlock_a_store_that_never_wrote_answers_nothing_absent() {
    let (ops, dir) = (Double::default(), tempfile::tempdir().unwrap());
    let store = store(&ops, dir.path());
    ops.locked.store(true, Ordering::SeqCst);
    refused(&store, "secret EUNAVAILABLE_LOCKED: ");
    let removed = store.write("totp.entries", None, None);
    assert!(removed.is_err(), "{removed:?}");
    ops.locked.store(false, Ordering::SeqCst);
    assert_eq!(store.read("totp.entries"), Ok(None));
    let items = ops.items.lock().unwrap().len();
    assert_eq!(store.read("other.name"), Ok(None));
    assert_eq!(ops.items.lock().unwrap().len(), items, "one mark serves");
}

/// A locked Keychain that reports a kept item absent and is unlocked right after that answer.
struct Unlocking(Double, AtomicBool);

impl SecOps for Unlocking {
    fn copy(&self, item: Item) -> Result<Vec<u8>, i32> {
        if self.1.swap(false, Ordering::SeqCst) {
            return Err(ITEM_NOT_FOUND);
        }
        self.0.copy(item)
    }
    fn add(&self, item: Item, data: &[u8]) -> Result<(), i32> {
        self.0.add(item, data)
    }
    fn update(&self, item: Item, data: &[u8]) -> Result<(), i32> {
        self.0.update(item, data)
    }
    fn delete(&self, item: Item) -> Result<(), i32> {
        self.0.delete(item)
    }
}

#[test]
fn an_unlock_during_a_read_finds_the_kept_value() {
    let (ops, dir) = (Double::default(), tempfile::tempdir().unwrap());
    store(&ops, dir.path())
        .write("totp.entries", None, Some(KEY))
        .unwrap();
    let ops = Unlocking(ops, AtomicBool::new(true));
    let store = KeptStore::in_directory(ops, "com.exact.vault", dir.path()).unwrap();
    assert_eq!(store.read("totp.entries"), Ok(Some(KEY.into())));
}

/// A Keychain without the store's mark, which refuses to add it with `status`.
struct Unmarked(Double, i32);

impl SecOps for Unmarked {
    fn copy(&self, item: Item) -> Result<Vec<u8>, i32> {
        self.0.copy(item)
    }
    fn add(&self, item: Item, data: &[u8]) -> Result<(), i32> {
        match item.account {
            "lease.mark" => Err(self.1),
            _ => self.0.add(item, data),
        }
    }
    fn update(&self, item: Item, data: &[u8]) -> Result<(), i32> {
        self.0.update(item, data)
    }
    fn delete(&self, item: Item) -> Result<(), i32> {
        self.0.delete(item)
    }
}

#[test]
fn a_store_that_cannot_be_marked_answers_nothing_absent() {
    for (status, code) in [
        (DUPLICATE_ITEM, "secret EUNAVAILABLE_LOCKED: "),
        (MISSING_ENTITLEMENT, "secret EUNAVAILABLE: "),
        (-50, "secret EIO: "),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let ops = Unmarked(Double::default(), status);
        let store = KeptStore::in_directory(ops, "com.exact.vault", dir.path()).unwrap();
        refused(&store, code);
        assert_eq!(store.write("totp.entries", None, Some(KEY)), Ok(true));
        assert_eq!(store.read("totp.entries"), Ok(Some(KEY.into())));
    }
}

/// A Keychain that refuses each change to a kept item with `status`, and notes whether the lease
/// was locked when the change was asked.
struct Refusing {
    items: Double,
    status: i32,
    lease: PathBuf,
    leased: Arc<Mutex<Vec<bool>>>,
}

impl Refusing {
    fn change(&self) -> Result<(), i32> {
        // A lock on a directory opened afresh excludes every other one, whichever process has it.
        let lock = File::open(&self.lease).unwrap().try_lock();
        let held = matches!(lock, Err(TryLockError::WouldBlock));
        self.leased.lock().unwrap().push(held);
        Err(self.status)
    }
}

impl SecOps for Refusing {
    fn copy(&self, item: Item) -> Result<Vec<u8>, i32> {
        self.items.copy(item)
    }
    fn add(&self, item: Item, data: &[u8]) -> Result<(), i32> {
        self.items.add(item, data)
    }
    fn move_service(&self, _: Item, _: Item, _: &str) -> Result<(), i32> {
        self.change()
    }
    fn update(&self, _: Item, _: &[u8]) -> Result<(), i32> {
        self.change()
    }
    fn delete(&self, _: Item) -> Result<(), i32> {
        self.change()
    }
}

#[test]
fn a_refused_change_is_leased_keeps_the_item_and_names_nothing() {
    for (status, code) in [
        (INTERACTION_NOT_ALLOWED, "secret EUNAVAILABLE_LOCKED: "),
        (MISSING_ENTITLEMENT, "secret EUNAVAILABLE: "),
        (-50, "secret EIO: "),
    ] {
        let (items, dir) = (Double::default(), tempfile::tempdir().unwrap());
        let name = "totp.entries";
        assert_eq!(
            store(&items, dir.path()).write(name, None, Some(KEY)),
            Ok(true)
        );
        let lease = dir.path().join(LEASE);
        let leased = Arc::default();
        let refusing = Refusing {
            items: items.clone(),
            status,
            lease: lease.clone(),
            leased: Arc::clone(&leased),
        };
        let refusing = KeptStore::in_directory(refusing, "com.exact.vault", dir.path()).unwrap();
        for value in [Some("GEZDGNBVGY3TQOJQ"), None] {
            let why = refusing.write(name, Some(Some(KEY)), value).unwrap_err();
            assert!(why.starts_with(code), "{why}");
            for secret in [name, KEY, "GEZDGNBVGY3TQOJQ"] {
                assert!(!why.contains(secret), "{why}");
            }
        }
        items.add(exact2("legacy"), KEY.as_bytes()).unwrap();
        assert!(refusing.read("legacy").unwrap_err().starts_with(code));
        assert_eq!(*leased.lock().unwrap(), [true, true, true]);
        assert!(File::open(&lease).unwrap().try_lock().is_ok(), "released");
        assert_eq!(store(&items, dir.path()).read(name), Ok(Some(KEY.into())));
    }
}

/// A Keychain whose next read moves the lease directory away and puts another in its place.
struct Replacing(Double, PathBuf, AtomicBool);

impl SecOps for Replacing {
    fn copy(&self, item: Item) -> Result<Vec<u8>, i32> {
        if self.2.swap(false, Ordering::SeqCst) {
            std::fs::rename(&self.1, self.1.with_extension("moved")).unwrap();
            std::fs::create_dir(&self.1).unwrap();
        }
        self.0.copy(item)
    }
    fn add(&self, item: Item, data: &[u8]) -> Result<(), i32> {
        self.0.add(item, data)
    }
    fn update(&self, item: Item, data: &[u8]) -> Result<(), i32> {
        self.0.update(item, data)
    }
    fn delete(&self, item: Item) -> Result<(), i32> {
        self.0.delete(item)
    }
}

const LEASE: &str = ".com.exact.vault.exact.secrets.kept.lease";

#[cfg(unix)]
#[test]
fn a_write_whose_lease_directory_was_replaced_changes_nothing() {
    for value in [Some("later"), None] {
        let (items, dir) = (Double::default(), tempfile::tempdir().unwrap());
        let name = "totp.entries";
        store(&items, dir.path())
            .write(name, None, Some(KEY))
            .unwrap();
        let ops = Replacing(items.clone(), dir.path().join(LEASE), AtomicBool::new(true));
        let replaced = KeptStore::in_directory(ops, "com.exact.vault", dir.path()).unwrap();
        let refused = replaced.write(name, Some(Some(KEY)), value);
        assert!(
            matches!(refused, Err(ref why) if why.starts_with("secret EIO: ") && why.contains("replaced")),
            "{value:?}: {refused:?}"
        );
        assert_eq!(replaced.read(name), Ok(Some(KEY.into())));
        // The next write leases the directory that is there now.
        assert_eq!(replaced.write(name, Some(Some(KEY)), value), Ok(true));
    }
}

#[cfg(unix)]
#[test]
fn a_lease_that_cannot_be_opened_is_unavailable_only_before_first_unlock() {
    use std::os::unix::fs::PermissionsExt;
    for part in ["", "lease"] {
        let (ops, dir) = (Double::default(), tempfile::tempdir().unwrap());
        let store = store(&ops, dir.path());
        let name = "totp.entries";
        assert_eq!(store.write(name, None, Some(KEY)), Ok(true));
        let path = dir.path().join(LEASE).join(part);
        let allow = |mode| {
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        allow(0);
        for (locked, code) in [
            (true, "secret EUNAVAILABLE_LOCKED: "),
            (false, "secret EIO: "),
        ] {
            ops.locked.store(locked, Ordering::SeqCst);
            let refused = store.write(name, None, Some("later"));
            assert!(
                matches!(refused, Err(ref why) if why.starts_with(code) && !why.contains(name)),
                "{part:?} locked {locked}: {refused:?}"
            );
        }
        allow(0o700);
        assert_eq!(store.read(name), Ok(Some(KEY.into())));
    }
}

#[test]
fn a_name_outside_the_grant_grammar_is_refused_before_the_keychain() {
    let (ops, dir) = (Double::default(), tempfile::tempdir().unwrap());
    let store = store(&ops, dir.path());
    for name in ["", "Totp", "a/b", &"x".repeat(65)] {
        assert!(store.read(name).is_err(), "{name}");
        assert!(store.write(name, None, Some(KEY)).is_err(), "{name}");
    }
    assert!(ops.items.lock().unwrap().is_empty());
}

#[test]
fn an_app_is_named_by_its_bundle_identifier() {
    let dir = tempfile::tempdir().unwrap();
    for app in ["", ".hidden", "a/b"] {
        assert!(
            KeptStore::in_directory(Double::default(), app, dir.path()).is_err(),
            "{app}"
        );
    }
}

#[test]
fn a_rust_data_source_reads_and_keeps_only_the_secrets_it_names() {
    use exact_apple_keychain::KeptQueries;
    use exact_engine_carrier::{Given, Need, SourceHost};
    let (ops, dir) = (Double::default(), tempfile::tempdir().unwrap());
    let mut host = KeptQueries::new("secret.keep token", Ok(store(&ops, dir.path())));
    let read = |name: &str| Need::Read(vec![name.into()]);
    let keep =
        |name: &str, value: Option<&str>| Need::Keep(vec![(name.into(), value.map(String::from))]);
    assert_eq!(host.give(read("token")), Given::Secrets(BTreeMap::new()));
    assert_eq!(host.give(keep("token", Some(KEY))), Given::Kept);
    let kept = BTreeMap::from([("token".to_owned(), KEY.to_owned())]);
    assert_eq!(host.give(read("token")), Given::Secrets(kept));
    let refused = Given::Refused("secret other is not granted".into());
    assert_eq!(host.give(read("other")), refused);
    assert_eq!(host.give(keep("other", Some(KEY))), refused);
    ops.locked.store(true, Ordering::SeqCst);
    assert!(matches!(host.give(read("token")), Given::Refused(why) if why.contains("LOCKED")));
    ops.locked.store(false, Ordering::SeqCst);
    assert_eq!(host.give(keep("token", None)), Given::Kept);
    assert_eq!(host.give(read("token")), Given::Secrets(BTreeMap::new()));
    // A source without file grants hears that, and not what is wrong with the secrets.
    let mut absent = KeptQueries::<Double>::new("secret.keep token", Err("no store".into()));
    let storage = absent.give(Need::Storage("{}".into()));
    assert!(matches!(storage, Given::Refused(why) if why.contains("has no storage")));
}

#[test]
fn widget_read_before_the_first_write_never_adds_a_lease_mark() {
    let (ops, dir) = (Double::default(), tempfile::tempdir().unwrap());
    let store = store(&ops, dir.path());
    let missing = store.read_only("token");
    assert!(ops.items.lock().unwrap().is_empty());
    assert!(missing.unwrap_err().starts_with("secret EUNAVAILABLE: "));
    assert_eq!(store.read("token"), Ok(None));
    assert_eq!(store.read_only("token"), Ok(None));
    store.write("token", None, Some(KEY)).unwrap();
    assert_eq!(store.read_only("token"), Ok(Some(KEY.into())));
}

fn exact2(account: &str) -> Item<'_> {
    Item {
        service: "com.exact.vault",
        account,
    }
}

#[test]
fn exact2_kept_names_move_once_and_stay_removed() {
    use exact_apple_keychain::KeptQueries;
    use exact_engine_carrier::{Given, Need, SourceHost};
    let (ops, dir) = (Double::default(), tempfile::tempdir().unwrap());
    let name = "chat.session";
    ops.add(exact2(name), KEY.as_bytes()).unwrap();
    ops.add(exact2("other"), b"untouched").unwrap();
    let launch = || store(&ops, dir.path());
    let mut host = KeptQueries::new("secret.keep chat.session", Ok(launch()));
    assert!(matches!(
        host.give(Need::Read(vec!["other".into()])),
        Given::Refused(_)
    ));
    assert_eq!(launch().read(name), Ok(Some(KEY.into())));
    assert_eq!(ops.copy(exact2(name)), Err(ITEM_NOT_FOUND));
    assert_eq!(launch().read(name), Ok(Some(KEY.into())));
    assert_eq!(launch().write(name, Some(Some(KEY)), None), Ok(true));
    assert_eq!(launch().read(name), Ok(None));
    assert_eq!(ops.copy(exact2("other")).unwrap(), b"untouched");
}

#[test]
fn exact2_does_not_replace_a_newer_value_or_survive_an_early_removal() {
    let (ops, dir) = (Double::default(), tempfile::tempdir().unwrap());
    let name = "chat.session";
    let old = exact2(name);
    let launch = || store(&ops, dir.path());
    ops.add(old, KEY.as_bytes()).unwrap();
    assert_eq!(launch().write(name, None, None), Ok(true));
    assert_eq!(ops.copy(old), Err(ITEM_NOT_FOUND));
    launch().write(name, None, Some("new")).unwrap();
    ops.add(old, KEY.as_bytes()).unwrap();
    assert_eq!(launch().read(name), Ok(Some("new".into())));
    assert_eq!(launch().write(name, Some(Some("new")), None), Ok(true));
    assert_eq!(launch().read(name), Ok(None));
    ops.add(old, KEY.as_bytes()).unwrap();
    assert_eq!(launch().write(name, Some(None), Some("stale")), Ok(false));
    assert_eq!(launch().read(name), Ok(Some(KEY.into())));
}

#[test]
fn missing_in_both_services_needs_no_write_lease() {
    let (ops, dir) = (Double::default(), tempfile::tempdir().unwrap());
    let unavailable = dir.path().join("file");
    File::create(&unavailable).unwrap();
    assert_eq!(store(&ops, &unavailable).read("chat.session"), Ok(None));
}

#[test]
fn a_first_write_replaces_the_exact2_item_in_place() {
    let (ops, dir) = (Double::default(), tempfile::tempdir().unwrap());
    let old = exact2("chat.session");
    ops.add(old, KEY.as_bytes()).unwrap();
    let kept = store(&ops, dir.path());
    assert_eq!(kept.write(old.account, None, Some("new")), Ok(true));
    assert_eq!(ops.copy(old), Err(ITEM_NOT_FOUND));
    assert_eq!(kept.read(old.account), Ok(Some("new".into())));
}

#[cfg(unix)]
#[test]
fn replacing_the_lease_stops_an_exact2_move() {
    let (items, dir) = (Double::default(), tempfile::tempdir().unwrap());
    let old = exact2("chat.session");
    items.add(old, KEY.as_bytes()).unwrap();
    let ops = Replacing(items.clone(), dir.path().join(LEASE), AtomicBool::new(true));
    let kept = KeptStore::in_directory(ops, old.service, dir.path()).unwrap();
    let why = kept.write(old.account, Some(Some(KEY)), None).unwrap_err();
    assert!(why.contains("replaced"), "{why}");
    assert_eq!(items.copy(old).unwrap(), KEY.as_bytes());
}

#[test]
fn a_binary_item_in_the_old_service_is_not_a_kept_string() {
    let (ops, dir) = (Double::default(), tempfile::tempdir().unwrap());
    let old = exact2("binary");
    ops.add(old, &[255]).unwrap();
    let kept = store(&ops, dir.path());
    assert_eq!(kept.read(old.account), Ok(None));
    assert_eq!(kept.write(old.account, Some(None), Some("new")), Ok(true));
    assert_eq!(kept.write(old.account, None, None), Ok(true));
    assert_eq!(kept.read(old.account), Ok(None));
    assert_eq!(ops.copy(old), Ok(vec![255]));
}
