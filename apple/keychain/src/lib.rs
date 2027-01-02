//! The Apple Keychain layer (LLP 1172.009.000 D3 to D5): the Security operations on a
//! generic-password item, the owner-only lease files kept beside a store's items, and the store of
//! the secrets an `app.ts` keeps. The sign-in unit builds its credential store on the same layer.
//! Nothing here names sign-in code, so an app that keeps a secret links this crate alone (P9).

#[cfg(all(target_vendor = "apple", feature = "native-services"))]
pub mod enclave;
mod guard;
mod kept;
mod lease;
#[cfg(all(target_vendor = "apple", feature = "native-services"))]
pub mod native_secrets;
#[cfg(feature = "live-queries")]
mod queries;
#[cfg(target_vendor = "apple")]
mod security;
mod unlocks;

#[cfg(all(target_vendor = "apple", feature = "native-services"))]
pub use enclave::SecureEnclaveKeyStore;
pub use guard::{Accessible, Guard, Protection, Unlock};
pub use kept::{kept_service, HeaderReader, KeptStore};
#[cfg(unix)]
pub use lease::keep_readable_with;
pub use lease::{
    create_private, identity, keep_readable, open_directory, open_lease_directory, open_lease_file,
};
#[cfg(all(target_vendor = "apple", feature = "native-services"))]
pub use native_secrets::{AppleNativeSecretStore, LaAuthHost};
#[cfg(feature = "live-queries")]
pub use queries::KeptQueries;
#[cfg(target_vendor = "apple")]
pub use security::Security;
pub use unlocks::Unlocks;

/// `errSecItemNotFound`: the only status that means absent.
pub const ITEM_NOT_FOUND: i32 = -25300;
/// `errSecDuplicateItem`: another handle added the item first.
pub const DUPLICATE_ITEM: i32 = -25299;
/// `errSecInteractionNotAllowed`: the Keychain cannot be read before the device's first unlock.
pub const INTERACTION_NOT_ALLOWED: i32 = -25308;
/// `errSecMissingEntitlement`: the process may not use the Keychain it asked for.
pub const MISSING_ENTITLEMENT: i32 = -34018;
/// `errSecAuthFailed`: the context does not satisfy the item's access control.
pub const AUTH_FAILED: i32 = -25293;
/// `errSecUserCanceled`: the authentication of the context was cancelled.
pub const USER_CANCELED: i32 = -128;
/// `errSecUnimplemented`: these operations have no protected form.
pub const UNIMPLEMENTED: i32 = -4;

/// One generic-password item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Item<'a> {
    /// `kSecAttrService`: the app and service, with `/credentials` for OAuth records.
    pub service: &'a str,
    /// `kSecAttrAccount`: the record's name.
    pub account: &'a str,
}

/// The store uses `Security` in an app and a double in tests. Failures carry the raw `OSStatus`.
pub trait SecOps: Send + Sync {
    /// `SecItemCopyMatching` for the item's data.
    fn copy(&self, item: Item) -> Result<Vec<u8>, i32>;
    /// `SecItemAdd`, readable after first unlock and kept on this device only.
    fn add(&self, item: Item, data: &[u8]) -> Result<(), i32>;
    /// `SecItemUpdate` of the item's data.
    fn update(&self, item: Item, data: &[u8]) -> Result<(), i32>;
    /// Refresh a plain kept item without relaxing its accessibility.
    fn update_kept(&self, item: Item, data: &[u8]) -> Result<(), i32> {
        self.update(item, data)
    }
    /// Read an Exact 2 item in the unlock marker's access group without prompting.
    fn copy_exact2(&self, item: Item, _mark: Item) -> Result<Vec<u8>, i32> {
        self.copy(item)
    }
    /// Change only the service in that group, preserving the item's access controls.
    fn move_service(&self, _item: Item, _mark: Item, _service: &str) -> Result<(), i32> {
        Err(UNIMPLEMENTED)
    }
    /// Remove an Exact 2 item in the unlock marker's access group.
    fn delete_exact2(&self, item: Item, _mark: Item) -> Result<(), i32> {
        self.delete(item)
    }
    /// `SecItemDelete`.
    fn delete(&self, item: Item) -> Result<(), i32>;

    /// `SecItemCopyMatching` of a protected item, with the guard's context.
    fn copy_guarded(&self, item: Item, guard: &Guard) -> Result<Vec<u8>, i32> {
        let _ = (item, guard);
        Err(UNIMPLEMENTED)
    }

    /// `SecItemAdd` of a protected item: the guard's access control, readable as its
    /// protection says and kept on this device only.
    fn add_guarded(&self, item: Item, guard: &Guard, data: &[u8]) -> Result<(), i32> {
        let _ = (item, guard, data);
        Err(UNIMPLEMENTED)
    }

    /// `SecItemUpdate` of a protected item's data, with the guard's context.
    fn update_guarded(&self, item: Item, guard: &Guard, data: &[u8]) -> Result<(), i32> {
        let _ = (item, guard, data);
        Err(UNIMPLEMENTED)
    }

    /// `SecItemDelete` of a protected item, with the guard's context.
    fn delete_guarded(&self, item: Item, guard: &Guard) -> Result<(), i32> {
        let _ = (item, guard);
        Err(UNIMPLEMENTED)
    }
}

/// Fails with the status that keeps the Keychain closed, `INTERACTION_NOT_ALLOWED` before
/// first unlock. Then the mark cannot be read, and cannot be added when it is missing. The
/// first call that needs it adds it, and it stays for the later ones.
pub fn unlocked(ops: &impl SecOps, mark: Item) -> Result<(), i32> {
    let read = match ops.copy(mark) {
        Err(ITEM_NOT_FOUND) => match ops.add(mark, b"1") {
            Err(DUPLICATE_ITEM) => ops.copy(mark).map(drop),
            added => added,
        },
        read => read.map(drop),
    };
    // An item that is there and reads absent is behind a lock.
    read.map_err(|status| match status {
        ITEM_NOT_FOUND => INTERACTION_NOT_ALLOWED,
        status => status,
    })
}

/// Writes `value` to `item`, or deletes it for `None`. `check` runs before each change: the
/// update, the add when the item is absent, and the update again when another handle added it
/// first, so a store stops once its lease no longer holds. A failed call is refused with its
/// `OSStatus` and the step, `"forget"` or `"write"`; a failed write keeps the prior value.
pub fn write_item<E>(
    ops: &impl SecOps,
    item: Item,
    value: Option<&str>,
    check: impl Fn() -> Result<(), E>,
    refuse: impl Fn(i32, &str) -> E,
) -> Result<(), E> {
    write_using(ops, item, value, check, refuse, |bytes| {
        ops.update(item, bytes)
    })
}

fn write_using<E>(
    ops: &impl SecOps,
    item: Item,
    value: Option<&str>,
    check: impl Fn() -> Result<(), E>,
    refuse: impl Fn(i32, &str) -> E,
    update: impl Fn(&[u8]) -> Result<(), i32>,
) -> Result<(), E> {
    check()?;
    let Some(value) = value else {
        return match ops.delete(item) {
            Ok(()) | Err(ITEM_NOT_FOUND) => Ok(()),
            Err(status) => Err(refuse(status, "forget")),
        };
    };
    let data = value.as_bytes();
    let added = match update(data) {
        Err(ITEM_NOT_FOUND) => {
            check()?;
            ops.add(item, data)
        }
        updated => updated,
    };
    match added {
        // Another handle added the item between the two calls: replace its value only while the
        // check still passes.
        Err(DUPLICATE_ITEM) => {
            check()?;
            update(data)
        }
        added => added,
    }
    .map_err(|status| refuse(status, "write"))
}
