//! Namespace identity follows the selected backend, including widget groups.
use exact_data::secrets::{Backend, Namespace};
use ibex2::host::Secrets;

pub(super) struct SecretBackend(pub Secrets, pub Option<std::path::PathBuf>);
impl Backend for SecretBackend {
    fn read(&self, name: &str) -> Result<Option<String>, String> {
        self.0.get(name).map_err(|error| error.to_string())
    }
    fn write(&self, name: &str, value: Option<&str>) -> Result<(), String> {
        if crate::watch_sync::read_only(name) {
            return Err("watch replica is phone-owned".into());
        }
        crate::launch_preloads::with_secret_write(name, || self.persist(name, value))
    }
}
impl SecretBackend {
    pub(super) fn persist(&self, name: &str, value: Option<&str>) -> Result<(), String> {
        match value {
            Some(value) => self.0.set(name, value),
            None => self.0.forget(name),
        }
        .map_err(|error| error.to_string())?;
        if let Some(directory) = &self.1 {
            exact_data::secrets::sync_directory_chain(directory)?;
        }
        Ok(())
    }
}

/// The shared App Group container and its app identifier when the signed host
/// supplies one for either the installed bundle identity or the baked `app_id`.
pub(super) fn group_identity(app_id: &str) -> Option<(std::path::PathBuf, String)> {
    #[cfg(target_vendor = "apple")]
    let bundle = || crate::defaults::bundle_app_group().map(|g| (g.root, g.app_id));
    #[cfg(not(target_vendor = "apple"))]
    let bundle = || None;
    group_identity_with(
        app_id,
        &crate::install_id(app_id),
        std::env::var("EXACT_APP_GROUP_APP").ok(),
        std::env::var_os("EXACT_APP_GROUP_ROOT").map(std::path::PathBuf::from),
        bundle,
    )
}

fn group_identity_with(
    app_id: &str,
    install_id: &str,
    env_app: Option<String>,
    env_root: Option<std::path::PathBuf>,
    bundle: impl FnOnce() -> Option<(std::path::PathBuf, String)>,
) -> Option<(std::path::PathBuf, String)> {
    if app_id.is_empty() {
        return None;
    }
    // Explicit environment overrides (used by tests) take precedence over the
    // main bundle's App Group so isolated fixtures never touch real containers.
    if let Some(group_app) = env_app {
        if group_app != app_id && group_app != install_id {
            return None;
        }
        let root = env_root.filter(|p| p.is_absolute())?;
        return Some((root, group_app));
    }
    let (root, group_app) = bundle()?;
    if !root.is_absolute() || (group_app != app_id && group_app != install_id) {
        return None;
    }
    Some((root, group_app))
}

/// Whether this process publishes widget store change pings for `group_app`.
pub(super) fn widget_writer_enabled(group_app: &str) -> bool {
    #[cfg(target_vendor = "apple")]
    let bundle = || crate::defaults::bundle_app_group().map(|g| (g.app_id, g.writer));
    #[cfg(not(target_vendor = "apple"))]
    let bundle = || None;
    widget_writer_enabled_with(
        group_app,
        std::env::var("EXACT_WIDGET_WRITER").ok(),
        std::env::var_os("EXACT_APP_GROUP_APP").is_some(),
        bundle,
    )
}

fn widget_writer_enabled_with(
    group_app: &str,
    env_writer: Option<String>,
    has_env_group: bool,
    bundle: impl FnOnce() -> Option<(String, bool)>,
) -> bool {
    if let Some(writer) = env_writer {
        return writer == group_app;
    }
    if has_env_group {
        return false;
    }
    bundle().is_some_and(|(app_id, writer)| writer && app_id == group_app)
}

pub(super) fn secret_namespace(app: &str) -> Namespace {
    let agent = std::env::var_os("EXACT_AGENT").is_some();
    let store = std::env::var("EXACT_STORE").unwrap_or_default();
    if (agent && store != "real") || store == "memory" {
        return crate::picker::agent_secret_root(app)
            .map(|root| Namespace::disk(root.join("secret-leases")))
            .unwrap_or_else(Namespace::memory);
    }
    if let Some((root, service)) = group_identity(app) {
        return Namespace::named(root.join("secret-leases"), &service);
    }
    let service = ibex2::secrets::app_identity();
    if let Some((root, service)) = group_identity(&service) {
        return Namespace::named(root.join("secret-leases"), &service);
    }
    // The ordinary Keychain backend uses the bundle's identity, which can
    // differ from an embedded session's app id.
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .filter(|path| path.is_absolute());
    let root = home
        .map(|home| home.join("Library/Application Support/exact/secret-leases"))
        .unwrap_or_else(|| std::path::PathBuf::from("/dev/null/exact-secret-leases"));
    Namespace::named(root, &service)
}

pub(super) fn secret_directory(app: &str) -> Option<std::path::PathBuf> {
    let agent = std::env::var_os("EXACT_AGENT").is_some();
    let store = std::env::var("EXACT_STORE").unwrap_or_default();
    ((agent && store != "real") || store == "memory")
        .then(|| crate::picker::agent_secret_root(app))
        .flatten()
        .map(|root| root.join("secrets"))
}

/// Read only plain secrets named by launch definitions, once each (LLP 1162.000 D2).
pub(crate) fn launch_secrets(
    grants: &str,
    app: &str,
    definitions: &[exact_runner::request::Preload],
) -> std::collections::BTreeMap<String, String> {
    let Ok(bindings) = super::endow_for(grants, app) else {
        return Default::default();
    };
    read_launch_secrets(&bindings, grants, definitions)
}

pub(crate) fn read_launch_secrets(
    bindings: &ibex2::host::Bindings,
    grants: &str,
    definitions: &[exact_runner::request::Preload],
) -> std::collections::BTreeMap<String, String> {
    let guarded: std::collections::BTreeSet<_> = crate::presence_secrets::lines(grants)
        .into_iter()
        .filter_map(|(name, policy)| policy.map(|_| name))
        .collect();
    let names: std::collections::BTreeSet<_> = definitions
        .iter()
        .flat_map(|d| d.secrets.iter().copied())
        .collect();
    let backend = SecretBackend(bindings.secrets.clone(), None);
    names
        .into_iter()
        .filter(|name| !guarded.contains(*name))
        .filter_map(|name| {
            backend
                .read(name)
                .ok()
                .flatten()
                .map(|value| (name.into(), value))
        })
        .collect()
}

struct LaunchBackend(SecretBackend);
impl Backend for LaunchBackend {
    fn read(&self, name: &str) -> Result<Option<String>, String> {
        self.0.read(name)
    }
    fn write(&self, name: &str, value: Option<&str>) -> Result<(), String> {
        self.0.persist(name, value)
    }
}
pub(crate) fn launch_backend(grants: &str, app: &str) -> Result<impl Backend, String> {
    let bindings = super::endow_for(grants, app)?;
    Ok(launch_backend_in(bindings.secrets, secret_directory(app)))
}

pub(crate) fn launch_backend_in(
    secrets: Secrets,
    directory: Option<std::path::PathBuf>,
) -> impl Backend {
    LaunchBackend(SecretBackend(secrets, directory))
}

/// Whether the process runs in agent mode, and whether locked secrets belong in
/// the platform Keychain (production, or an agent drive with `EXACT_STORE=real`).
pub(super) fn presence_mode() -> (bool, bool) {
    let agent = std::env::var_os("EXACT_AGENT").is_some();
    let platform = !agent || std::env::var("EXACT_STORE").as_deref() == Ok("real");
    (agent, platform)
}

/// Reconcile or tear down the presence vault when a boot or reload commits.
/// `PRESENCE` links the vault only when the composition names it.
pub fn reconcile_presence<const PRESENCE: bool>(
    bindings: Option<&ibex2::host::Bindings>,
    grants: &str,
    app_id: &str,
) -> Option<(exact_runner::presence::Backend, Option<String>)> {
    let (agent, platform) = presence_mode();
    if !PRESENCE {
        if let Some(b) = bindings {
            clear_retired_locked_store(b, app_id, platform);
        }
        return None;
    }
    if !platform {
        crate::presence_secrets::agent_backend(bindings, grants, agent).map(|b| (b, None))
    } else {
        crate::presence_secrets::keychain_backend(bindings, grants, app_id)
            .map(|(b, service)| (b, Some(service)))
    }
}

#[cfg(test)]
type DeleteLockedItem = fn(&str, &str) -> bool;

#[cfg(test)]
thread_local! {
    pub(crate) static DELETE_LOCKED_ITEM: std::cell::RefCell<Option<DeleteLockedItem>> =
        const { std::cell::RefCell::new(None) };
}

fn delete_locked_item(service: &str, account: &str) -> bool {
    #[cfg(test)]
    if let Some(f) = DELETE_LOCKED_ITEM.with(|hook| *hook.borrow()) {
        return f(service, account);
    }
    #[cfg(target_vendor = "apple")]
    {
        crate::defaults::delete_data_protection_item(service, account)
    }
    #[cfg(not(target_vendor = "apple"))]
    {
        let _ = (service, account);
        false
    }
}

/// Tear down stale locked items and KV records after an app removes its last
/// presence policy and stops linking `Capability::Presence` (LLP 1133.010 D4).
fn clear_retired_locked_store(bindings: &ibex2::host::Bindings, app_id: &str, platform: bool) {
    const RECORDS: &str = "exact.presence";
    const LOCKED: &str = "exact.presence.agent";
    const INDEX: &str = "exact.presence.items";

    if !platform {
        for scope in [LOCKED, INDEX, RECORDS] {
            if let Ok(keys) = bindings.kv.keys(scope) {
                for key in keys {
                    let _ = bindings.kv.delete(scope, &key);
                }
            }
        }
        return;
    }

    let mut blocked = std::collections::BTreeSet::new();
    if !app_id.is_empty() {
        let id = crate::install_id(app_id);
        if let Ok(accounts) = bindings.kv.keys(INDEX) {
            let service = format!("{id}.presence");
            for account in accounts {
                if delete_locked_item(&service, &account)
                    && bindings.kv.delete(INDEX, &account).is_ok()
                {
                    continue;
                }
                if let Some((name, _)) = account.split_once('#') {
                    blocked.insert(name.to_owned());
                }
            }
        }
    }
    if let Ok(names) = bindings.kv.keys(RECORDS) {
        for name in names {
            if !blocked.contains(&name) {
                let _ = bindings.kv.delete(RECORDS, &name);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{group_identity_with, widget_writer_enabled_with};
    use std::path::PathBuf;

    #[test]
    fn group_identity_prefers_env_override_and_rejects_non_absolute_paths() {
        let env_root = PathBuf::from("/tmp/test-group");
        let bundle_root = PathBuf::from("/Library/Group/bundle");
        assert_eq!(
            group_identity_with(
                "com.example.app",
                "com.example.installed",
                Some("com.example.app".into()),
                Some(env_root.clone()),
                || Some((bundle_root.clone(), "com.example.app".into())),
            ),
            Some((env_root, "com.example.app".into()))
        );
        // An explicit env app with a relative or empty root must not fall back to the bundle.
        assert_eq!(
            group_identity_with(
                "com.example.app",
                "com.example.installed",
                Some("com.example.app".into()),
                Some(PathBuf::from("relative/group")),
                || Some((bundle_root.clone(), "com.example.app".into())),
            ),
            None
        );
        assert_eq!(
            group_identity_with(
                "com.example.app",
                "com.example.installed",
                Some(String::new()),
                Some(PathBuf::from("/tmp/test-group")),
                || Some((bundle_root.clone(), "com.example.app".into())),
            ),
            None
        );
    }

    #[test]
    fn group_identity_falls_back_to_bundle_group_for_app_or_install_id() {
        let bundle_root = PathBuf::from("/Library/Group/bundle");
        assert_eq!(
            group_identity_with(
                "com.example.app",
                "com.example.installed",
                None,
                None,
                || Some((bundle_root.clone(), "com.example.installed".into())),
            ),
            Some((bundle_root.clone(), "com.example.installed".into()))
        );
        assert_eq!(
            group_identity_with(
                "com.example.app",
                "com.example.installed",
                None,
                None,
                || Some((bundle_root, "com.other.app".into())),
            ),
            None
        );
    }

    #[test]
    fn widget_writer_uses_env_override_else_bundle_without_leaking_across_env_group() {
        // Explicit env writer overrides everything.
        assert!(widget_writer_enabled_with(
            "com.example.app",
            Some("com.example.app".into()),
            true,
            || Some(("com.example.app".into(), false)),
        ));
        assert!(!widget_writer_enabled_with(
            "com.example.app",
            Some(String::new()),
            true,
            || Some(("com.example.app".into(), true)),
        ));
        // Env-overridden App Group without EXACT_WIDGET_WRITER stays non-writer.
        assert!(!widget_writer_enabled_with(
            "com.example.app",
            None,
            true,
            || Some(("com.example.app".into(), true)),
        ));
        // Production bundle without env overrides follows ExactWidgetKinds presence.
        assert!(widget_writer_enabled_with(
            "com.example.app",
            None,
            false,
            || Some(("com.example.app".into(), true)),
        ));
        assert!(!widget_writer_enabled_with(
            "com.example.app",
            None,
            false,
            || Some(("com.example.app".into(), false)),
        ));
    }
}
