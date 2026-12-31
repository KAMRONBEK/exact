//! Linux Secret Service (`org.freedesktop.secrets`) store for compiled app code (LLP 1279 step 5d).
//!
//! Delegates to `exact-secrets`'s shared `libsecret` + `gio` client (`LinuxAppSecrets`) so
//! `app.ts`, accounts, and compiled `app.rs`/`app.c` all share ONE Secret Service client with
//! zero hand-rolled `dlopen` bindings. Unlocks a locked default collection or item interactively
//! on the worker pool thread (cancellable via `gio::Cancellable`), and refuses any non-`None`
//! per-item `UnlockPolicy` with `E_UNSUPPORTED`.

use exact_secrets::{LinuxAppSecretError, LinuxAppSecrets};
use exact_service_secrets::native::{NativeSecretStore, SecretError, SecretOptions, UnlockPolicy};

/// Checks whether `org.freedesktop.secrets` is reachable on the D-Bus session bus.
pub fn probe_secret_service() -> Result<(), String> {
    exact_secrets::probe_linux_secret_service()
}

fn check_unlock_policy(options: &SecretOptions) -> Result<(), SecretError> {
    if options.unlock != UnlockPolicy::None {
        return Err(SecretError::new(
            "E_UNSUPPORTED",
            "Linux Secret Service (org.freedesktop.secrets) does not support per-item biometric \
             or user-presence unlock policies",
        ));
    }
    Ok(())
}

fn map_error(err: LinuxAppSecretError) -> SecretError {
    match err {
        LinuxAppSecretError::Unavailable(msg) => SecretError::new("E_UNAVAILABLE", msg),
        LinuxAppSecretError::Locked(msg) => SecretError::new("E_LOCKED", msg),
        LinuxAppSecretError::Cancelled(msg) => SecretError::new("E_CANCELLED", msg),
        LinuxAppSecretError::Invalid(msg) => SecretError::new("E_INVALID", msg),
    }
}

/// Per-session Linux Secret Service (`org.freedesktop.secrets`) store scoped by `(app_id, dev)` (P12).
pub struct LinuxSecretServiceStore {
    inner: LinuxAppSecrets,
}

impl LinuxSecretServiceStore {
    pub fn new(app_id: String, dev: bool) -> Self {
        Self {
            inner: LinuxAppSecrets::new(app_id, dev),
        }
    }
}

impl NativeSecretStore for LinuxSecretServiceStore {
    fn read(&self, name: &str, options: &SecretOptions) -> Result<Option<Vec<u8>>, SecretError> {
        check_unlock_policy(options)?;
        self.inner.read(name, options.scope).map_err(map_error)
    }

    fn write(&self, name: &str, value: &[u8], options: &SecretOptions) -> Result<(), SecretError> {
        check_unlock_policy(options)?;
        self.inner
            .write(name, value, options.scope)
            .map_err(map_error)
    }

    fn delete(&self, name: &str, options: &SecretOptions) -> Result<(), SecretError> {
        check_unlock_policy(options)?;
        self.inner.delete(name, options.scope).map_err(map_error)
    }

    fn cancel_request(&self, opening: u64, request: u64) {
        self.inner.cancel_request(opening, request);
    }

    fn cancel_opening(&self, opening: u64) {
        self.inner.cancel_opening(opening);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn b10_linux_secrets_refuses_non_none_unlock_policies() {
        let store = LinuxSecretServiceStore::new("com.example.unlock".into(), true);
        for policy in [
            UnlockPolicy::UserPresence,
            UnlockPolicy::BiometryAny,
            UnlockPolicy::BiometryCurrentSet,
            UnlockPolicy::DevicePasscode,
        ] {
            let opts = SecretOptions {
                unlock: policy,
                ..SecretOptions::default()
            };
            let w = store.write("tok", b"secret", &opts).unwrap_err();
            assert_eq!(w.code, "E_UNSUPPORTED", "write must refuse {policy:?}");
            let r = store.read("tok", &opts).unwrap_err();
            assert_eq!(r.code, "E_UNSUPPORTED", "read must refuse {policy:?}");
            let d = store.delete("tok", &opts).unwrap_err();
            assert_eq!(d.code, "E_UNSUPPORTED", "delete must refuse {policy:?}");
        }
    }
}
