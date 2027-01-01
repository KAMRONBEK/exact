//! Per-app Secret Service storage with a durable provider choice (LLP 1231.000 D23).
use super::{
    check_name, CredentialLease, Flight, LeasedBackend, LoggedFileBackend, OAuthFileStore,
    SecretError, TypedBackend,
};
use crate::file::{KeyringGuard, KeyringLocks};
use gio::{glib, prelude::*, Cancellable};
use libsecret::{
    prelude::*, Collection, CollectionCreateFlags, CollectionFlags, Item, ItemCreateFlags, Schema,
    SchemaAttributeType, SchemaFlags, SearchFlags, Service, ServiceFlags, Value,
};
use std::time::Instant;
use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet, HashMap},
    path::Path,
    sync::{Arc, Mutex},
};

type Result<T> = std::result::Result<T, SecretError>;
const SERVICE: &str = "org.freedesktop.secrets";
const NO_PLAIN_FALLBACK: &str =
    "org.freedesktop.secrets unavailable; Exact refuses to store secrets in plain files";

fn unavailable() -> SecretError {
    SecretError::Unavailable("Desktop credential service unavailable".into())
}

fn available_with_cancellable(
    cancellable: Option<&Cancellable>,
) -> std::result::Result<bool, LinuxAppSecretError> {
    let bus = gio::bus_get_sync(gio::BusType::Session, cancellable)
        .map_err(|e| map_app_glib_err(e, cancellable, NO_PLAIN_FALLBACK))?;
    for method in ["ListActivatableNames", "ListNames"] {
        let reply = bus
            .call_sync(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                method,
                None,
                None,
                gio::DBusCallFlags::NO_AUTO_START,
                2000,
                cancellable,
            )
            .map_err(|e| map_app_glib_err(e, cancellable, NO_PLAIN_FALLBACK))?;
        let (names,) = reply
            .get::<(Vec<String>,)>()
            .ok_or_else(|| LinuxAppSecretError::Unavailable(NO_PLAIN_FALLBACK.into()))?;
        if names.iter().any(|s| s == SERVICE) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn available() -> Result<bool> {
    available_with_cancellable(Cancellable::NONE).map_err(|_| unavailable())
}

/// The root holds the per-application lease, choice and any journaled fallback.
pub struct LinuxStore(Provider);

enum Provider {
    Service { id: String, locks: KeyringLocks },
    Files(OAuthFileStore),
}

impl LinuxStore {
    /// Require Secret Service without ever selecting a file backend.
    pub fn open_service(root: &Path, id: &str) -> Result<Self> {
        Self::choose(root, id, None)
    }

    pub fn open(root: &Path, id: &str, journal: Arc<Mutex<Vec<String>>>) -> Result<Self> {
        Self::choose(root, id, Some(journal))
    }

    fn choose(root: &Path, id: &str, fallback: Option<Arc<Mutex<Vec<String>>>>) -> Result<Self> {
        if id.contains('\0') || !gio::Application::id_is_valid(id) {
            return Err(SecretError::InvalidName(
                "Invalid desktop application ID".into(),
            ));
        }
        let directory = root.join(id);
        let choice = OAuthFileStore::coordination(directory.join("provider"))?;
        let marker = choice.lease()?;
        let service = match marker.read_credential("backend")?.as_deref() {
            Some("service") => true,
            Some("file") => false,
            Some(_) => {
                return Err(SecretError::InvalidData(
                    "Unknown credential provider".into(),
                ))
            }
            None => {
                let present = available()?;
                if !present && fallback.is_none() {
                    return Err(unavailable());
                }
                marker
                    .write_credential("backend", Some(if present { "service" } else { "file" }))?;
                present
            }
        };
        Ok(Self(if service {
            Provider::Service {
                id: id.to_owned(),
                locks: KeyringLocks::new(&directory)?,
            }
        } else {
            Provider::Files(
                LoggedFileBackend::new(directory.join("files"), fallback.ok_or_else(unavailable)?)
                    .oauth_store()?,
            )
        }))
    }

    /// Wake the account door on a lock or service restart, even when the view
    /// is idle. Only the door's next read decides what can be displayed.
    pub fn watch(
        &self,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<Vec<gio::SignalSubscription>> {
        if matches!(self.0, Provider::Files(_)) {
            return Ok(Vec::new());
        }
        let bus = gio::bus_get_sync(gio::BusType::Session, Cancellable::NONE)
            .map_err(|_| unavailable())?;
        let wake = Arc::new(wake);
        let lock = wake.clone();
        let collection = bus.subscribe_to_signal(
            Some(SERVICE),
            Some("org.freedesktop.DBus.Properties"),
            Some("PropertiesChanged"),
            None,
            Some("org.freedesktop.Secret.Collection"),
            gio::DBusSignalFlags::NONE,
            move |signal| {
                type Changes = (String, HashMap<String, glib::Variant>, Vec<String>);
                if let Some((_, properties, invalid)) = signal.parameters.get::<Changes>() {
                    if properties.contains_key("Locked")
                        || invalid.iter().any(|key| key == "Locked")
                    {
                        lock();
                    }
                }
            },
        );
        let service = bus.subscribe_to_signal(
            Some("org.freedesktop.DBus"),
            Some("org.freedesktop.DBus"),
            Some("NameOwnerChanged"),
            Some("/org/freedesktop/DBus"),
            Some(SERVICE),
            gio::DBusSignalFlags::NONE,
            move |_| wake(),
        );
        Ok(vec![collection, service])
    }

    fn acquire<'a, L: CredentialLease + 'a>(
        &'a self,
        deadline: Instant,
        file: impl FnOnce(&'a OAuthFileStore) -> Result<L>,
    ) -> Result<Lease<'a, L>> {
        match &self.0 {
            Provider::Service { id, locks } => {
                let guard = locks.hold(deadline)?;
                Ok(Lease::Service(Keyring::open(id)?, guard))
            }
            Provider::Files(files) => file(files).map(Lease::Files),
        }
    }
}

impl TypedBackend for LinuxStore {
    fn read_typed(&self, name: &str) -> Result<Option<String>> {
        match &self.0 {
            Provider::Service { id, locks } => {
                let _guard = locks.hold(Instant::now() + crate::LEASE_WAIT)?;
                Keyring::open(id)?.read("typed", name)
            }
            Provider::Files(files) => files.read_typed(name),
        }
    }

    fn write_typed(&self, name: &str, value: Option<&str>) -> Result<()> {
        match &self.0 {
            Provider::Service { id, locks } => {
                let _guard = locks.hold(Instant::now() + crate::LEASE_WAIT)?;
                Keyring::open(id)?
                    .write("typed", name, value, &mut || true)
                    .map(|_| ())
            }
            Provider::Files(files) => files.write_typed(name, value),
        }
    }
}

impl LeasedBackend for LinuxStore {
    fn lease(&self) -> Result<impl CredentialLease + '_> {
        self.acquire(Instant::now() + crate::LEASE_WAIT, LeasedBackend::lease)
    }

    fn try_lease(&self) -> Result<impl CredentialLease + '_> {
        self.acquire(Instant::now(), LeasedBackend::try_lease)
    }

    fn try_flight(&self, name: &str) -> Result<Flight> {
        match &self.0 {
            Provider::Service { locks, .. } => locks.try_flight(name),
            Provider::Files(files) => files.try_flight(name),
        }
    }
}

enum Lease<'a, L> {
    Service(Keyring<'a>, KeyringGuard<'a>),
    Files(L),
}

impl<L: CredentialLease> CredentialLease for Lease<'_, L> {
    fn read_credential(&self, name: &str) -> Result<Option<String>> {
        match self {
            Self::Service(k, _) => k.read("oauth", name),
            Self::Files(guard) => guard.read_credential(name),
        }
    }

    fn write_credential(&self, name: &str, value: Option<&str>) -> Result<()> {
        self.write_credential_if(name, value, &mut || true)
            .map(|_| ())
    }

    fn write_credential_if(
        &self,
        name: &str,
        value: Option<&str>,
        permit: &mut dyn FnMut() -> bool,
    ) -> Result<bool> {
        match self {
            Self::Service(k, _) => k.write("oauth", name, value, permit),
            Self::Files(guard) => guard.write_credential_if(name, value, permit),
        }
    }

    fn confirm_durability(&self) -> Result<()> {
        match self {
            Self::Service(k, _) if k.uncertain.get() => Err(unavailable()),
            Self::Service(_, guard) => guard.confirm_durability(),
            Self::Files(guard) => guard.confirm_durability(),
        }
    }
}

struct Keyring<'a> {
    id: &'a str,
    collection: Collection,
    _service: Service,
    schema: Schema,
    uncertain: Cell<bool>,
}

fn locked() -> SecretError {
    SecretError::UnavailableBeforeFirstUnlock("Desktop keyring locked".into())
}

impl<'a> Keyring<'a> {
    fn open(id: &'a str) -> Result<Self> {
        // A fresh session per lease observes a lock or a service restart.
        let service = Service::open_sync(
            Service::static_type(),
            None,
            ServiceFlags::OPEN_SESSION,
            Cancellable::NONE,
        )
        .map_err(|_| unavailable())?;
        let collection = Collection::for_alias_sync(
            Some(&service),
            "default",
            CollectionFlags::NONE,
            Cancellable::NONE,
        )
        .map_err(|_| unavailable())?
        .ok_or_else(unavailable)?;
        if collection.is_locked() {
            return Err(locked());
        }
        let schema = Schema::new(
            "org.exact3.Credential",
            SchemaFlags::NONE,
            HashMap::from(
                ["application", "namespace", "record"].map(|k| (k, SchemaAttributeType::String)),
            ),
        );
        Ok(Self {
            id,
            collection,
            _service: service,
            schema,
            uncertain: Cell::new(false),
        })
    }

    fn attributes<'b>(&'b self, space: &'b str, name: &'b str) -> HashMap<&'b str, &'b str> {
        HashMap::from([
            ("application", self.id),
            ("namespace", space),
            ("record", name),
        ])
    }

    fn item(&self, space: &str, name: &str) -> Result<Option<Item>> {
        check_name(name)?;
        let mut items = self
            .collection
            .search_sync(
                Some(&self.schema),
                self.attributes(space, name),
                SearchFlags::ALL,
                Cancellable::NONE,
            )
            .map_err(|_| unavailable())?;
        if items.len() > 1 {
            return Err(SecretError::InvalidData(
                "Ambiguous desktop credential".into(),
            ));
        }
        let item = items.pop();
        if self.collection.is_locked() || item.as_ref().is_some_and(|item| item.is_locked()) {
            return Err(locked());
        }
        Ok(item)
    }

    fn read(&self, space: &str, name: &str) -> Result<Option<String>> {
        let Some(item) = self.item(space, name)? else {
            return Ok(None);
        };
        item.load_secret_sync(Cancellable::NONE)
            .map_err(|_| unavailable())?;
        String::from_utf8(item.secret().ok_or_else(unavailable)?.get())
            .map(Some)
            .map_err(|_| SecretError::InvalidData("Invalid desktop credential".into()))
    }

    fn write(
        &self,
        space: &str,
        name: &str,
        value: Option<&str>,
        permit: &mut dyn FnMut() -> bool,
    ) -> Result<bool> {
        let item = self.item(space, name)?;
        if value.is_some_and(|s| s.contains('\0')) {
            return Err(SecretError::InvalidData("Invalid desktop value".into()));
        }
        let value = value.map(|v| Value::new(v, "text/plain"));
        if !permit() {
            return Ok(false);
        }
        let write: std::result::Result<(), glib::Error> = match (item, value) {
            (Some(item), Some(value)) => item.set_secret_sync(&value, Cancellable::NONE),
            (Some(item), None) => item.delete_sync(Cancellable::NONE),
            (None, None) => Ok(()),
            (None, Some(value)) => Item::create_sync(
                &self.collection,
                Some(&self.schema),
                self.attributes(space, name),
                self.id,
                &value,
                ItemCreateFlags::NONE,
                Cancellable::NONE,
            )
            .map(|_| ()),
        };
        write.map_err(|_| {
            self.uncertain.set(true);
            SecretError::DurabilityUnknown("Desktop credential change unconfirmed".into())
        })?;
        Ok(true)
    }
}

type AppResult<T> = std::result::Result<T, LinuxAppSecretError>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinuxAppSecretError {
    Unavailable(String),
    Locked(String),
    Cancelled(String),
    Invalid(String),
}

fn map_app_glib_err(err: glib::Error, c: Option<&Cancellable>, ctx: &str) -> LinuxAppSecretError {
    if err.matches(gio::IOErrorEnum::Cancelled) || c.is_some_and(Cancellable::is_cancelled) {
        return LinuxAppSecretError::Cancelled(format!("{ctx}: cancelled"));
    }
    let msg = err.message();
    if msg.contains("IsLocked") || msg.contains("locked") {
        LinuxAppSecretError::Locked(format!("{ctx}: {msg}"))
    } else {
        LinuxAppSecretError::Unavailable(format!("{ctx}: {msg}"))
    }
}

pub fn probe_linux_secret_service() -> std::result::Result<(), String> {
    match available_with_cancellable(Cancellable::NONE) {
        Ok(true) => Ok(()),
        Ok(false) => Err(format!("Secret Service ({NO_PLAIN_FALLBACK})")),
        Err(
            LinuxAppSecretError::Unavailable(m)
            | LinuxAppSecretError::Locked(m)
            | LinuxAppSecretError::Cancelled(m)
            | LinuxAppSecretError::Invalid(m),
        ) => Err(m),
    }
}

fn binary_secret_value(bytes: &[u8]) -> AppResult<Value> {
    let len = libc::ssize_t::try_from(bytes.len())
        .map_err(|_| LinuxAppSecretError::Invalid("secret length exceeds platform limit".into()))?;
    let ptr = if bytes.is_empty() {
        c"".as_ptr()
    } else {
        bytes.as_ptr().cast()
    };
    let raw =
        unsafe { libsecret::ffi::secret_value_new(ptr, len, c"application/octet-stream".as_ptr()) };
    if raw.is_null() {
        return Err(LinuxAppSecretError::Unavailable(
            "org.freedesktop.secrets failed to allocate SecretValue".into(),
        ));
    }
    Ok(unsafe { glib::translate::from_glib_full(raw) })
}

fn unlock_dbus_path(service: &Service, path: &str, c: &Cancellable) -> AppResult<()> {
    let (_, unlocked) = service
        .unlock_dbus_paths_sync(&[path], Some(c))
        .map_err(|e| map_app_glib_err(e, Some(c), "org.freedesktop.secrets unlock"))?;
    if c.is_cancelled() {
        return Err(LinuxAppSecretError::Cancelled(
            "org.freedesktop.secrets unlock cancelled".into(),
        ));
    }
    if !unlocked.iter().any(|p| p.as_str() == path) {
        // `Locked` would make the caller ask again.
        return Err(LinuxAppSecretError::Cancelled(
            "org.freedesktop.secrets keyring unlock was dismissed".into(),
        ));
    }
    Ok(())
}

struct AppSecretSession {
    service: Service,
    /// None until a person, or the first write, makes a default collection.
    collection: Option<Collection>,
    schema: Schema,
}
unsafe impl Send for AppSecretSession {}

impl AppSecretSession {
    fn open(c: &Cancellable) -> AppResult<Self> {
        if !available_with_cancellable(Some(c))? {
            return Err(LinuxAppSecretError::Unavailable(NO_PLAIN_FALLBACK.into()));
        }
        let service = Service::open_sync(
            Service::static_type(),
            None,
            ServiceFlags::OPEN_SESSION,
            Some(c),
        )
        .map_err(|e| map_app_glib_err(e, Some(c), SERVICE))?;
        let collection = Self::default_collection(&service, c)?;
        let schema = Schema::new(
            "org.exact3.AppSecret",
            SchemaFlags::NONE,
            HashMap::from(["application", "dev", "name"].map(|k| (k, SchemaAttributeType::String))),
        );
        Ok(Self {
            service,
            collection,
            schema,
        })
    }

    fn default_collection(service: &Service, c: &Cancellable) -> AppResult<Option<Collection>> {
        Collection::for_alias_sync(Some(service), "default", CollectionFlags::NONE, Some(c))
            .map_err(|e| map_app_glib_err(e, Some(c), "org.freedesktop.secrets default collection"))
    }

    /// The default collection, unlocked. The system asks the person for its password where it
    /// needs one.
    fn writable(&mut self, c: &Cancellable) -> AppResult<&Collection> {
        if self.collection.is_none() {
            self.collection = Self::default_collection(&self.service, c)?;
        }
        if self.collection.is_none() {
            // `secret_service_store` makes it in the same way, under this name.
            let made = Collection::create_sync(
                Some(&self.service),
                "Default keyring",
                Some("default"),
                CollectionCreateFlags::NONE,
                Some(c),
            )
            .map_err(|e| map_app_glib_err(e, Some(c), "org.freedesktop.secrets new collection"))?;
            self.collection = Some(made);
        }
        self.unlock_default(false, c)?;
        Ok(self.collection.as_ref().unwrap())
    }

    fn unlock_default(&mut self, force: bool, c: &Cancellable) -> AppResult<()> {
        if force {
            self.collection = Self::default_collection(&self.service, c)?;
        }
        let Some(collection) = &self.collection else {
            return Ok(());
        };
        if !force && !collection.is_locked() {
            return Ok(());
        }
        unlock_dbus_path(&self.service, collection.object_path().as_str(), c)?;
        self.collection = Self::default_collection(&self.service, c)?;
        if self.collection.as_ref().is_some_and(|c| c.is_locked()) {
            return Err(LinuxAppSecretError::Locked(
                "org.freedesktop.secrets default collection remains locked".into(),
            ));
        }
        Ok(())
    }

    fn attrs<'a>(app_id: &'a str, dev: bool, name: &'a str) -> HashMap<&'a str, &'a str> {
        HashMap::from([
            ("application", app_id),
            ("dev", if dev { "1" } else { "0" }),
            ("name", name),
        ])
    }

    fn find_item(
        &mut self,
        app_id: &str,
        dev: bool,
        name: &str,
        c: &Cancellable,
    ) -> AppResult<Option<Item>> {
        if self.collection.is_none() {
            self.collection = Self::default_collection(&self.service, c)?;
        }
        self.unlock_default(false, c)?;
        let Some(collection) = &self.collection else {
            return Ok(None);
        };
        let mut items = collection
            .search_sync(
                Some(&self.schema),
                Self::attrs(app_id, dev, name),
                SearchFlags::ALL,
                Some(c),
            )
            .map_err(|e| map_app_glib_err(e, Some(c), "org.freedesktop.secrets search"))?;
        if items.len() > 1 {
            return Err(LinuxAppSecretError::Invalid(
                "org.freedesktop.secrets returned duplicate secret items".into(),
            ));
        }
        let Some(item) = items.pop() else {
            return Ok(None);
        };
        if item.is_locked() {
            unlock_dbus_path(&self.service, item.object_path().as_str(), c)?;
        }
        Ok(Some(item))
    }
}

/// Shared Linux Secret Service (`org.freedesktop.secrets`) client for compiled app code (P12).
pub struct LinuxAppSecrets {
    app_id: String,
    dev: bool,
    session: Mutex<Option<AppSecretSession>>,
    cancels: Mutex<(BTreeMap<(u64, u64), Cancellable>, BTreeSet<(u64, u64)>)>,
}

impl LinuxAppSecrets {
    pub fn new(app_id: String, dev: bool) -> Self {
        Self {
            app_id,
            dev,
            session: Mutex::new(None),
            cancels: Mutex::default(),
        }
    }

    pub fn cancel_request(&self, opening: u64, request: u64) {
        if (opening, request) == (0, 0) {
            return;
        }
        let hit = {
            let mut reg = self.cancels.lock().unwrap_or_else(|e| e.into_inner());
            let c = reg.0.get(&(opening, request)).cloned();
            if c.is_none() {
                reg.1.insert((opening, request));
            }
            c
        };
        if let Some(c) = hit {
            c.cancel();
        }
    }

    pub fn cancel_opening(&self, opening: u64) {
        let doomed: Vec<_> = {
            let mut reg = self.cancels.lock().unwrap_or_else(|e| e.into_inner());
            reg.1.retain(|(op, _)| *op != opening);
            reg.0
                .iter()
                .filter(|((op, _), _)| *op == opening)
                .map(|(_, c)| c.clone())
                .collect()
        };
        for c in doomed {
            c.cancel();
        }
    }

    fn with_session<T>(
        &self,
        scope: (u64, u64),
        mut f: impl FnMut(&mut AppSecretSession, &Cancellable) -> AppResult<T>,
    ) -> AppResult<T> {
        let c = Cancellable::new();
        if scope != (0, 0) {
            let mut reg = self.cancels.lock().unwrap_or_else(|e| e.into_inner());
            if reg.1.remove(&scope) {
                return Err(LinuxAppSecretError::Cancelled(
                    "secret operation cancelled".into(),
                ));
            }
            reg.0.insert(scope, c.clone());
        }
        let out = (|| {
            let mut slot = self.session.lock().unwrap_or_else(|e| e.into_inner());
            if slot.is_none() {
                *slot = Some(AppSecretSession::open(&c)?);
            }
            match f(slot.as_mut().unwrap(), &c) {
                Ok(v) => Ok(v),
                Err(LinuxAppSecretError::Locked(_)) => {
                    let s = slot.as_mut().unwrap();
                    s.unlock_default(true, &c)?;
                    f(s, &c)
                }
                Err(LinuxAppSecretError::Unavailable(_)) => {
                    *slot = None;
                    *slot = Some(AppSecretSession::open(&c)?);
                    f(slot.as_mut().unwrap(), &c)
                }
                Err(e) => Err(e),
            }
        })();
        if scope != (0, 0) {
            let mut reg = self.cancels.lock().unwrap_or_else(|e| e.into_inner());
            reg.0.remove(&scope);
            reg.1.remove(&scope);
        }
        out
    }

    pub fn read(&self, name: &str, scope: (u64, u64)) -> AppResult<Option<Vec<u8>>> {
        self.with_session(scope, |s, c| {
            let Some(item) = s.find_item(&self.app_id, self.dev, name, c)? else {
                return Ok(None);
            };
            item.load_secret_sync(Some(c))
                .map_err(|e| map_app_glib_err(e, Some(c), "org.freedesktop.secrets load"))?;
            Ok(Some(item.secret().map(|v| v.get()).unwrap_or_default()))
        })
    }

    pub fn write(&self, name: &str, value: &[u8], scope: (u64, u64)) -> AppResult<()> {
        let label = if self.dev {
            format!("{}(dev):{name}", self.app_id)
        } else {
            format!("{}:{name}", self.app_id)
        };
        self.with_session(scope, |s, c| {
            let sv = binary_secret_value(value)?;
            let schema = s.schema.clone();
            Item::create_sync(
                s.writable(c)?,
                Some(&schema),
                AppSecretSession::attrs(&self.app_id, self.dev, name),
                &label,
                &sv,
                ItemCreateFlags::REPLACE,
                Some(c),
            )
            .map(|_| ())
            .map_err(|e| map_app_glib_err(e, Some(c), "org.freedesktop.secrets write"))
        })
    }

    pub fn delete(&self, name: &str, scope: (u64, u64)) -> AppResult<()> {
        self.with_session(scope, |s, c| {
            let Some(item) = s.find_item(&self.app_id, self.dev, name, c)? else {
                return Ok(());
            };
            item.delete_sync(Some(c))
                .map_err(|e| map_app_glib_err(e, Some(c), "org.freedesktop.secrets delete"))
        })
    }
}
