//! The engines that an origin shows: one, or one for each window of an app with several
//! (LLP 1172.009.001). Each engine shown is a mount. Mounts are counted for the whole app, so
//! the mount that a view was made for names its window too.
use exact_auth_door::{
    AccountDoor, AccountEngine, Directories, DoorCapability, DoorConfig, Many, One, Phase, Product,
    SharedStore, Windows,
};
use exact_core_engine::ExactApp;
use exact_engine_api::{Engine, Ticket};
use exact_secrets::LeasedBackend;
use exact_store_api::StoreDirectory;
use std::collections::BTreeMap;
use std::sync::Arc;

/// The engine that one window shows.
#[derive(Default)]
pub struct Mount {
    /// The door's generation and phase of the engine that is there, shown or not yet.
    of: Option<(u64, Phase)>,
    /// The engine shown now, counted from 1; 0 while none is.
    pub(crate) id: u64,
}

impl Mount {
    /// Follow the window's engine `of` the door: whether the host mounts the window again. A
    /// partition's engine is shown once its first read `landed`, so the first revision a view
    /// presents of it holds its rows, whatever a refresh or a request waits on. Until then
    /// none is shown, and a view of the engine before it is refused.
    pub(crate) fn follow(
        &mut self,
        of: Option<(u64, Phase)>,
        landed: bool,
        mounts: &mut u64,
    ) -> bool {
        if of == self.of {
            return false;
        }
        if matches!(of, Some((_, Phase::Inside))) && !landed {
            // The engine before may come back, when the partition refuses: a mount of its own.
            self.of = None;
            return std::mem::take(&mut self.id) != 0;
        }
        self.of = of;
        self.id = 0;
        if of.is_some() {
            *mounts += 1;
            self.id = *mounts;
        }
        true
    }
}

#[cfg(feature = "app-sources")]
/// A single window stores its worker inline. Several windows start workers on first use.
pub trait Workers<T: 'static>: Default {
    fn worker(&mut self, id: u64, start: impl FnOnce() -> T) -> &mut T;
    fn active(&self) -> impl Iterator<Item = &T>;
    fn retain_workers(&mut self, keep: impl FnMut(u64, &mut T) -> bool);
}

#[cfg(feature = "app-sources")]
impl<T: 'static> Workers<T> for Option<T> {
    fn worker(&mut self, _: u64, start: impl FnOnce() -> T) -> &mut T {
        self.get_or_insert_with(start)
    }
    fn active(&self) -> impl Iterator<Item = &T> {
        self.iter()
    }
    fn retain_workers(&mut self, mut keep: impl FnMut(u64, &mut T) -> bool) {
        self.take_if(|worker| !keep(0, worker));
    }
}

#[cfg(feature = "app-sources")]
impl<T: 'static> Workers<T> for BTreeMap<u64, T> {
    fn worker(&mut self, id: u64, start: impl FnOnce() -> T) -> &mut T {
        self.entry(id).or_insert_with(start)
    }
    fn active(&self) -> impl Iterator<Item = &T> {
        self.values()
    }
    fn retain_workers(&mut self, mut keep: impl FnMut(u64, &mut T) -> bool) {
        self.retain(|&id, worker| keep(id, worker));
    }
}

/// The windows an origin shows its door in: [`One`] or [`Many`].
pub trait Shows: Windows + Sized + 'static {
    type Mounts: Default;
    #[cfg(feature = "app-sources")]
    type Workers<T: 'static>: Workers<T>;
    /// What names an engine's request. The engines of two windows number theirs alike.
    type Asked: PartialEq;

    /// Open the door from its kept login.
    fn launch<B: LeasedBackend + 'static, D: StoreDirectory + 'static>(
        config: DoorConfig,
        product: Product,
        store: &'static SharedStore<B>,
        directories: Directories<D>,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<AccountDoor<'static, B, D, Self>, String>;

    /// The door opened: open the windows that wait for it.
    fn opened<B: LeasedBackend + 'static, D: StoreDirectory + 'static>(
        _: &mut AccountDoor<'static, B, D, Self>,
        _: &Self::Mounts,
    ) {
    }

    #[cfg(feature = "account-actor")]
    fn navigation_epoch<B: LeasedBackend + 'static, D: StoreDirectory + 'static>(
        door: &AccountDoor<'static, B, D, Self>,
        id: u64,
    ) -> u64;
    #[cfg(any(feature = "account-actor", feature = "account-modules"))]
    fn window(asked: &Self::Asked) -> u64;

    /// The window that shows `mount`, as [`Self::window`] names it; 0 for none.
    #[cfg(feature = "account-modules")]
    fn showing(mounts: &Self::Mounts, mount: u64) -> u64;

    fn asked(capability: &DoorCapability) -> Self::Asked;

    /// The requests that the engines cancelled since the last call.
    fn cancelled<B: LeasedBackend + 'static, D: StoreDirectory + 'static>(
        door: &mut AccountDoor<'static, B, D, Self>,
        mounts: &Self::Mounts,
    ) -> Vec<Self::Asked>;

    /// Count a new mount for each window that shows another engine than before, or none:
    /// whether the host mounts again.
    fn follow<B: LeasedBackend + 'static, D: StoreDirectory + 'static>(
        door: &mut AccountDoor<'static, B, D, Self>,
        mounts: &mut Self::Mounts,
        count: &mut u64,
    ) -> bool;

    /// The engine shown as `mount`; none once another took its place.
    fn shown<'a, B: LeasedBackend + 'static, D: StoreDirectory + 'static>(
        door: &'a mut AccountDoor<'static, B, D, Self>,
        mounts: &Self::Mounts,
        mount: u64,
    ) -> Option<&'a mut AccountEngine>;
}

impl Shows for One {
    type Mounts = Mount;
    type Asked = Ticket;
    #[cfg(feature = "app-sources")]
    type Workers<T: 'static> = Option<T>;
    #[cfg(any(feature = "account-actor", feature = "account-modules"))]
    fn window(_: &Ticket) -> u64 {
        0
    }
    #[cfg(feature = "account-actor")]
    fn navigation_epoch<B: LeasedBackend + 'static, D: StoreDirectory + 'static>(
        door: &AccountDoor<'static, B, D>,
        _: u64,
    ) -> u64 {
        door.engine_ref().map_or(0, AccountEngine::navigation_epoch)
    }

    fn launch<B: LeasedBackend + 'static, D: StoreDirectory + 'static>(
        config: DoorConfig,
        product: Product,
        store: &'static SharedStore<B>,
        directories: Directories<D>,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<AccountDoor<'static, B, D>, String> {
        AccountDoor::launch_in(config, product, store, directories, wake)
    }

    #[cfg(feature = "account-modules")]
    fn showing(_: &Mount, _: u64) -> u64 {
        0
    }

    fn asked(capability: &DoorCapability) -> Ticket {
        AccountEngine::info(capability.engine()).ticket
    }

    fn cancelled<B: LeasedBackend + 'static, D: StoreDirectory + 'static>(
        door: &mut AccountDoor<'static, B, D>,
        _: &Mount,
    ) -> Vec<Ticket> {
        let engine = door.engine();
        engine.map(Engine::take_cancelled).unwrap_or_default()
    }

    fn follow<B: LeasedBackend + 'static, D: StoreDirectory + 'static>(
        door: &mut AccountDoor<'static, B, D>,
        mount: &mut Mount,
        count: &mut u64,
    ) -> bool {
        let shown = door.engine_ref().is_some();
        let of = shown.then(|| (door.generation(), door.phase()));
        mount.follow(of, door.read_landed(), count)
    }

    fn shown<'a, B: LeasedBackend + 'static, D: StoreDirectory + 'static>(
        door: &'a mut AccountDoor<'static, B, D>,
        mounted: &Mount,
        mount: u64,
    ) -> Option<&'a mut AccountEngine> {
        door.engine().filter(|_| mount != 0 && mount == mounted.id)
    }
}

/// The open windows of an app: where each opens, and what it shows.
#[derive(Default)]
pub struct Mounts {
    windows: BTreeMap<u64, (String, Mount)>,
    #[cfg(test)]
    pub(crate) seed: crate::host::tests::Seed,
}

impl Mounts {
    pub(crate) fn open(&mut self, id: u64, url: &str) {
        self.windows.insert(id, (url.into(), Mount::default()));
    }

    pub(crate) fn close(&mut self, id: u64) {
        self.windows.remove(&id);
    }

    pub(crate) fn ids(&self) -> Vec<u64> {
        self.windows.keys().copied().collect()
    }

    fn showing(&self, mount: u64) -> Option<u64> {
        let mut windows = self.windows.iter();
        let (&id, _) = windows.find(|(_, (_, shown))| mount != 0 && shown.id == mount)?;
        Some(id)
    }

    pub(crate) fn mount(&self, id: u64) -> u64 {
        self.windows.get(&id).map_or(0, |(_, mount)| mount.id)
    }
}

impl Shows for Many {
    type Mounts = Mounts;
    type Asked = (u64, Ticket);
    #[cfg(feature = "app-sources")]
    type Workers<T: 'static> = BTreeMap<u64, T>;
    #[cfg(any(feature = "account-actor", feature = "account-modules"))]
    fn window(asked: &Self::Asked) -> u64 {
        asked.0
    }
    #[cfg(feature = "account-actor")]
    fn navigation_epoch<B: LeasedBackend + 'static, D: StoreDirectory + 'static>(
        door: &AccountDoor<'static, B, D, Self>,
        id: u64,
    ) -> u64 {
        door.window(id).map_or(0, AccountEngine::navigation_epoch)
    }

    fn launch<B: LeasedBackend + 'static, D: StoreDirectory + 'static>(
        config: DoorConfig,
        product: Product,
        store: &'static SharedStore<B>,
        directories: Directories<D>,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<AccountDoor<'static, B, D, Self>, String> {
        let app = ExactApp::new(AccountEngine::running_plan(&config.envelope)?);
        #[cfg(exact_kept_mutations)]
        exact_apple_session::kept_folder::install(&app);
        let windows = Many::new(app, product.window_opener());
        AccountDoor::open_windows(config, store, directories, windows, wake)
    }

    fn opened<B: LeasedBackend + 'static, D: StoreDirectory + 'static>(
        door: &mut AccountDoor<'static, B, D, Self>,
        mounts: &Mounts,
    ) {
        for (&id, (url, _)) in &mounts.windows {
            door.open_window(id, url);
        }
    }

    #[cfg(feature = "account-modules")]
    fn showing(mounts: &Mounts, mount: u64) -> u64 {
        mounts.showing(mount).unwrap_or_default()
    }

    fn asked(capability: &DoorCapability) -> (u64, Ticket) {
        (capability.window(), One::asked(capability))
    }

    fn cancelled<B: LeasedBackend + 'static, D: StoreDirectory + 'static>(
        door: &mut AccountDoor<'static, B, D, Self>,
        mounts: &Mounts,
    ) -> Vec<(u64, Ticket)> {
        let mut cancelled = Vec::new();
        for &id in mounts.windows.keys() {
            if let Some(engine) = door.window_mut(id) {
                cancelled.extend(engine.take_cancelled().into_iter().map(|t| (id, t)));
            }
        }
        #[cfg(test)]
        if mounts.seed == crate::host::tests::Seed::ByTicket {
            let every = mounts.windows.keys();
            let every = every.flat_map(|&id| cancelled.iter().map(move |(_, t)| (id, *t)));
            return every.collect();
        }
        cancelled
    }

    fn follow<B: LeasedBackend + 'static, D: StoreDirectory + 'static>(
        door: &mut AccountDoor<'static, B, D, Self>,
        mounts: &mut Mounts,
        count: &mut u64,
    ) -> bool {
        let (of, mut changed) = ((door.generation(), door.phase()), false);
        for (&id, (_, mount)) in &mut mounts.windows {
            let open = !door.leaving() && door.window(id).is_some();
            let of = open.then_some(of);
            #[cfg(test)]
            if mounts.seed == crate::host::tests::Seed::LeavesOneOut && of.is_none() && id != 3 {
                continue;
            }
            changed |= mount.follow(of, door.window_read_landed(id), count);
        }
        changed
    }

    fn shown<'a, B: LeasedBackend + 'static, D: StoreDirectory + 'static>(
        door: &'a mut AccountDoor<'static, B, D, Self>,
        mounts: &Mounts,
        mount: u64,
    ) -> Option<&'a mut AccountEngine> {
        door.window_mut(mounts.showing(mount)?)
    }
}
