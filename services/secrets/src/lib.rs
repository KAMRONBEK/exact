//! Engine-free secrets policy, disclosure net, native store options, and secure hardware key
//! traits shared by `app.ts` (`exact:secrets`) and compiled app code (LLP 1172.009.000,
//! LLP 1279.000 D4, LLP 1279 step 5).
//!
//! Zero dependency on `ibex-*` or `exact-js-*` so apps without TypeScript link no JS engine.

pub mod disclosure;
#[cfg(any(feature = "memory-keys", test))]
pub mod memory_keys;
pub mod native;

use disclosure::Disclosure;
use exact_service_authority::{CapSecSession, DenialReason, DenialRecord};
use exact_service_http::CarrierError;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// The largest value an `app.ts` `exact:secrets` call can write, in UTF-8 bytes
/// (LLP 1172.009.000 D1). Native compiled app code has no Exact-imposed size cap.
pub const MAX_SECRET_BYTES: usize = 64 * 1024;

/// A host store for `exact:secrets` (UTF-8 values, compare-and-swap writes, presence policies).
/// A failure is the store's typed cause, never a value. A store that loses its
/// session during an operation returns a cause starting with `secret EREVOKED`.
pub trait SecretStore: Send + Sync {
    fn read(&self, name: &str) -> Result<Option<String>, String>;

    /// Write `value`, or remove the item for `None`. With `seen`, change the item only while
    /// it still holds what the call last read or wrote: `Ok(false)` leaves it as another
    /// writer left it.
    fn write(
        &self,
        name: &str,
        seen: Option<Option<&str>>,
        value: Option<&str>,
    ) -> Result<bool, String>;

    /// Keep `name` behind the presence policy that `words`, the rest of its `secret.keep`
    /// line, ask for. `true` means the store applies it: each operation then needs an unlock
    /// from a person's action, and fails with a cause starting `secret EPRESENCE` without one.
    /// A store that answers `false` leaves the name refused with `PresenceRequired`.
    fn protect(&self, name: &str, words: &str) -> bool {
        let _ = (name, words);
        false
    }

    /// `app.ts` asked to keep `value`, which the carrier may still refuse. Only a test store
    /// listens, to leave the value out of its report.
    fn offered(&self, name: &str, value: &str) {
        let _ = (name, value);
    }
}

/// Per-call state tracked for `exact:secrets` (open gate, CAS `seen` map, disclosure net).
#[derive(Default)]
pub struct SecretCall {
    open: AtomicBool,
    /// Each name this call read or wrote and what the item held then.
    seen: Mutex<BTreeMap<String, Option<String>>>,
    /// The strings this call read or wrote, which its outcome must not hold.
    disclosed: Disclosure,
}

impl SecretCall {
    pub fn begin(&self) {
        self.seen.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.disclosed.clear();
    }

    pub fn set_open(&self, open: bool) {
        self.open.store(open, Ordering::Release);
    }

    pub fn is_open(&self) -> bool {
        self.open.load(Ordering::Acquire)
    }

    /// Returns a refusal detail if `bytes`/`console` or `failure_text` discloses a recorded secret.
    pub fn refuse_answer(&self, bytes: &[u8], console: &[String]) -> Option<String> {
        self.disclosed.refuse_answer(bytes, console)
    }

    /// Returns a refusal detail if a failure string discloses a recorded secret.
    pub fn refuse_failure(&self, detail: &str) -> Option<String> {
        self.disclosed.refuse_failure(detail)
    }
}

/// A declared name, and whether its grant asks for a presence policy that the store does not
/// apply.
struct Declared {
    unapplied: bool,
}

/// A failure the `exact:secrets` carrier reports to its caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretFailure {
    Carrier(CarrierError),
    /// A rejection with `code`: `SecretUnavailable`, `TooLarge`, `PresenceRequired` or `ECHANGED`.
    Coded(&'static str, String),
}

/// Engine-free `exact:secrets` carrier enforcing `secret.keep` grants, write arming, CAS `seen`
/// semantics, 64 KiB cap (for `app.ts`), and disclosure tracking.
pub struct ExactSecretCarrier {
    session: CapSecSession,
    store: Arc<dyn SecretStore>,
    names: BTreeMap<String, Declared>,
    call: Arc<SecretCall>,
    armed: Arc<AtomicBool>,
}

impl ExactSecretCarrier {
    /// A carrier for the names in `lines`, each `secret.keep <name>` with an optional policy.
    pub fn new(
        session: CapSecSession,
        store: Arc<dyn SecretStore>,
        lines: &[String],
        call: Arc<SecretCall>,
        armed: Arc<AtomicBool>,
    ) -> Self {
        let mut names = BTreeMap::new();
        for line in lines {
            let mut words = line.split_whitespace();
            if words.next() != Some("secret.keep") {
                continue;
            }
            if let Some(name) = words.next() {
                let words = words.collect::<Vec<_>>().join(" ");
                let unapplied = !words.is_empty() && !store.protect(name, &words);
                names.insert(name.to_owned(), Declared { unapplied });
            }
        }
        Self {
            session,
            store,
            names,
            call,
            armed,
        }
    }

    fn deny(&self, principal: &str, summary: String) -> SecretFailure {
        let denial = DenialRecord {
            turn_id: self.session.turn_id(),
            principal: principal.to_string(),
            cap: "secret.keep".into(),
            operation_summary: summary,
            reason: DenialReason::OutsideGrant,
            untrusted: true,
            suggested_minimal_grant: None,
        };
        self.session.emit_denial(&denial);
        SecretFailure::Carrier(CarrierError::Denied(denial))
    }

    fn admit(&self, principal: &str, name: &str) -> Result<(), SecretFailure> {
        let Some(declared) = self.names.get(name) else {
            return Err(self.deny(principal, format!("`{name}` has no secret.keep grant")));
        };
        if !self.call.is_open() {
            return Err(self.deny(
                principal,
                "kept secrets are read in a resource, send or local call, not while the \
                 module loads"
                    .into(),
            ));
        }
        if declared.unapplied {
            return Err(SecretFailure::Coded(
                "PresenceRequired",
                format!(
                    "`{name}` needs a person's action and a prompt, which this host cannot show"
                ),
            ));
        }
        Ok(())
    }

    pub fn read(&self, principal: &str, name: &str) -> Result<Option<String>, SecretFailure> {
        self.admit(principal, name)?;
        let value = self
            .store
            .read(name)
            .map_err(|e| self.store_failure(principal, e))?;
        if let Some(value) = &value {
            self.call.disclosed.record(name, value);
        }
        let mut seen = self.call.seen.lock().unwrap_or_else(|e| e.into_inner());
        seen.insert(name.to_owned(), value.clone());
        Ok(value)
    }

    /// Write `value`, or remove the item for `None`. A denied call says so whatever its value
    /// is, and records nothing for the check of this call.
    pub fn write(
        &self,
        principal: &str,
        name: &str,
        value: Option<&str>,
    ) -> Result<(), SecretFailure> {
        if let Some(value) = value {
            self.store.offered(name, value);
        }
        self.admit(principal, name)?;
        if !self.armed.load(Ordering::Acquire) {
            return Err(self.deny(
                principal,
                "kept secrets change only in the send of an action".into(),
            ));
        }
        if let Some(value) = value {
            if value.len() > MAX_SECRET_BYTES {
                return Err(SecretFailure::Coded(
                    "TooLarge",
                    format!(
                        "`{name}` takes at most {MAX_SECRET_BYTES} UTF-8 bytes, not {}",
                        value.len()
                    ),
                ));
            }
            self.call.disclosed.record(name, value);
        }
        let mut seen = self.call.seen.lock().unwrap_or_else(|e| e.into_inner());
        let read = seen.get(name).map(Option::as_deref);
        if !self
            .store
            .write(name, read, value)
            .map_err(|e| self.store_failure(principal, e))?
        {
            return Err(SecretFailure::Coded(
                "ECHANGED",
                format!("another writer changed `{name}` after this call read or wrote it"),
            ));
        }
        seen.insert(name.to_owned(), value.map(str::to_owned));
        Ok(())
    }

    fn store_failure(&self, principal: &str, cause: String) -> SecretFailure {
        if cause.starts_with("secret EREVOKED") {
            return self.deny(principal, cause);
        }
        if cause.starts_with("secret EPRESENCE") {
            return SecretFailure::Coded("PresenceRequired", cause);
        }
        SecretFailure::Coded("SecretUnavailable", cause)
    }
}

#[cfg(feature = "leased-backend")]
pub mod leased {
    //! Adapter connecting `exact-secrets::LeasedBackend` (Linux Secret Service / 0600 file store)
    //! to `exact-service-secrets` so `app.ts` and compiled app code share one backend (P11).
    use crate::native::{NativeSecretStore, SecretError, SecretOptions, UnlockPolicy};
    use crate::SecretStore;
    use exact_secrets::{CredentialLease, LeasedBackend, SecretError as StoreError};

    pub struct LeasedSecretStore<S> {
        backend: S,
    }

    impl<S> LeasedSecretStore<S> {
        pub fn new(backend: S) -> Self {
            Self { backend }
        }
    }

    fn map_err(err: StoreError) -> SecretError {
        match err {
            StoreError::UnavailableBeforeFirstUnlock(m) => {
                SecretError::new("E_LOCKED", format!("secret EUNAVAILABLE_LOCKED: {m}"))
            }
            StoreError::InvalidName(m) => SecretError::new("E_INVALID", m),
            StoreError::Unavailable(m) => {
                SecretError::new("E_UNAVAILABLE", format!("secret EUNAVAILABLE: {m}"))
            }
            StoreError::Busy => {
                SecretError::new("E_UNAVAILABLE", "secret EBUSY: credential store busy")
            }
            other => SecretError::new("E_UNAVAILABLE", other.to_string()),
        }
    }

    impl<S: LeasedBackend + Send + Sync> SecretStore for LeasedSecretStore<S> {
        fn read(&self, name: &str) -> Result<Option<String>, String> {
            let lease = self.backend.lease().map_err(|e| e.to_string())?;
            lease.read_credential(name).map_err(|e| e.to_string())
        }

        fn write(
            &self,
            name: &str,
            seen: Option<Option<&str>>,
            value: Option<&str>,
        ) -> Result<bool, String> {
            let lease = self.backend.lease().map_err(|e| e.to_string())?;
            if let Some(expected) = seen {
                let current = lease.read_credential(name).map_err(|e| e.to_string())?;
                if current.as_deref() != expected {
                    return Ok(false);
                }
            }
            lease
                .write_credential(name, value)
                .map_err(|e| e.to_string())?;
            lease.confirm_durability().map_err(|e| e.to_string())?;
            Ok(true)
        }
    }

    impl<S: LeasedBackend + Send + Sync> NativeSecretStore for LeasedSecretStore<S> {
        fn read(
            &self,
            name: &str,
            options: &SecretOptions,
        ) -> Result<Option<Vec<u8>>, SecretError> {
            if options.unlock != UnlockPolicy::None {
                return Err(SecretError::new(
                    "E_UNSUPPORTED",
                    "Linux Secret Service does not apply per-item biometric unlock policies",
                ));
            }
            if options.access_group.is_some() {
                return Err(SecretError::new(
                    "E_UNSUPPORTED",
                    "Linux Secret Service does not support Keychain access groups",
                ));
            }
            let lease = self.backend.lease().map_err(map_err)?;
            Ok(lease
                .read_credential(name)
                .map_err(map_err)?
                .map(String::into_bytes))
        }

        fn write(
            &self,
            name: &str,
            value: &[u8],
            options: &SecretOptions,
        ) -> Result<(), SecretError> {
            if options.unlock != UnlockPolicy::None {
                return Err(SecretError::new(
                    "E_UNSUPPORTED",
                    "Linux Secret Service does not apply per-item biometric unlock policies",
                ));
            }
            if options.access_group.is_some() {
                return Err(SecretError::new(
                    "E_UNSUPPORTED",
                    "Linux Secret Service does not support Keychain access groups",
                ));
            }
            let text = std::str::from_utf8(value).map_err(|_| {
                SecretError::new(
                    "E_INVALID",
                    "Linux Secret Service stores UTF-8 secrets (encode binary data as base64)",
                )
            })?;
            let lease = self.backend.lease().map_err(map_err)?;
            lease.write_credential(name, Some(text)).map_err(map_err)?;
            lease.confirm_durability().map_err(map_err)
        }

        fn delete(&self, name: &str, options: &SecretOptions) -> Result<(), SecretError> {
            if options.access_group.is_some() {
                return Err(SecretError::new(
                    "E_UNSUPPORTED",
                    "Linux Secret Service does not support Keychain access groups",
                ));
            }
            let lease = self.backend.lease().map_err(map_err)?;
            lease.write_credential(name, None).map_err(map_err)?;
            lease.confirm_durability().map_err(map_err)
        }
    }
}

#[cfg(test)]
mod seeded_tests {
    use super::native::{
        GrantedSecrets, NativeSecretStore, SecretError, SecretOptions, UnsupportedHardwareKeys,
    };
    use std::collections::BTreeSet;
    use std::sync::Arc;

    struct DummyStore;
    impl NativeSecretStore for DummyStore {
        fn read(&self, _: &str, _: &SecretOptions) -> Result<Option<Vec<u8>>, SecretError> {
            Ok(Some(b"secret".to_vec()))
        }
        fn write(&self, _: &str, _: &[u8], _: &SecretOptions) -> Result<(), SecretError> {
            Ok(())
        }
        fn delete(&self, _: &str, _: &SecretOptions) -> Result<(), SecretError> {
            Ok(())
        }
    }

    #[test]
    fn seeded_ungranted_and_reserved_secret_names_are_refused() {
        let reserved: BTreeSet<String> = ["auth.token".into()].into();
        let granted = GrantedSecrets::new(
            "secret.keep allowed",
            reserved,
            Arc::new(DummyStore),
            Arc::new(UnsupportedHardwareKeys::new("unsupported")),
        )
        .unwrap();
        assert!(granted.read("allowed", &SecretOptions::default()).is_ok());
        assert_eq!(
            granted
                .read("ungranted", &SecretOptions::default())
                .unwrap_err()
                .code,
            "E_DENIED"
        );
        assert_eq!(
            granted
                .read("auth.token", &SecretOptions::default())
                .unwrap_err()
                .code,
            "E_DENIED"
        );
    }
}
