//! Launch writes reach each host on its owner thread (LLP 1162.000 D4).
use super::*;

type Wake = Arc<dyn Fn() + Send + Sync>;

/// One session's mark that a launch write changed its store.
#[derive(Default)]
pub struct StoreWatch {
    changed: AtomicBool,
    wake: Mutex<Option<Wake>>,
}
impl StoreWatch {
    pub(crate) fn pending(&self) -> bool {
        self.changed.load(Ordering::Acquire)
    }
    pub(crate) fn take_changed(&self) -> bool {
        self.changed.swap(false, Ordering::AcqRel)
    }
    pub(crate) fn listen(&self, wake: Wake) {
        *self.wake.lock().unwrap() = Some(wake.clone());
        if self.changed.load(Ordering::Acquire) {
            wake();
        }
    }
    fn changed(&self) {
        self.changed.store(true, Ordering::Release);
        let wake = self.wake.lock().unwrap().clone();
        if let Some(wake) = wake {
            wake();
        }
    }
}
impl LaunchPreloads {
    pub(crate) fn watch_store(&self, pending: impl FnOnce() -> bool) -> Arc<StoreWatch> {
        // Register before reading the snapshot, in the writers' order: a write is
        // either already persisted or marks this host, including during its read (D4).
        let _versions = self.0.invalidated.lock().unwrap();
        let watch = Arc::new(StoreWatch {
            changed: AtomicBool::new(pending()),
            wake: Mutex::new(None),
        });
        let mut hosts = self.0.hosts.lock().unwrap();
        hosts.retain(|host| host.strong_count() != 0);
        hosts.push(Arc::downgrade(&watch));
        watch
    }
    pub(super) fn store_written(&self) {
        let hosts: Vec<_> = self
            .0
            .hosts
            .lock()
            .unwrap()
            .iter()
            .filter_map(|host| host.upgrade())
            .collect();
        for host in hosts {
            host.changed();
        }
    }
}

/// How long an early store read remains usable for the first boot, matching
/// `ExactLaunch.backgroundGap`: a foreground launch boots tens of milliseconds
/// after `delegateInit`, while a background launch that suspends without
/// booting must not hand an old snapshot to a later boot.
pub(super) const MAX_STORE_AGE_NS: u64 = 5 * 1_000_000_000;

/// Nanoseconds on a monotonic clock that continues advancing while asleep
/// (`CLOCK_MONOTONIC_RAW` on Apple). `None` when the clock could not be read.
#[cfg(target_vendor = "apple")]
#[allow(unsafe_code)]
fn continuous_ns() -> Option<u64> {
    const CLOCK_MONOTONIC_RAW: u32 = 4;
    extern "C" {
        fn clock_gettime_nsec_np(clock_id: u32) -> u64;
    }
    // SAFETY: reads only the kernel's monotonic clock, with no pointer arguments.
    let ns = unsafe { clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW) };
    (ns != 0).then_some(ns)
}

#[cfg(not(target_vendor = "apple"))]
fn continuous_ns() -> Option<u64> {
    static ZERO: OnceLock<std::time::Instant> = OnceLock::new();
    let ns = ZERO
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_nanos();
    u64::try_from(ns).ok().map(|n| n.saturating_add(1))
}

/// The store as read for the first boot, the watch registered before the read,
/// the continuous clock timestamp taken before the read, and the app group's
/// store and widget counter as they were before it.
pub(super) struct StoreRead {
    grants: String,
    app: String,
    install: String,
    read_at: u64,
    group: Option<crate::store::GroupGeneration>,
    watch: Arc<StoreWatch>,
    endowed: crate::store::Endowed,
}

/// The store read while UIKit finishes launching, which the first boot takes.
#[derive(Default)]
pub(super) enum EarlyStore {
    #[default]
    Unread,
    Reading,
    Read(Box<StoreRead>),
    /// A boot asked, protected data became unavailable, or the read failed or
    /// was incomplete: boots read for themselves.
    Spent,
}

/// The I/O link's [`crate::store::endowed`].
pub type Endow = fn(&str, &str, bool) -> crate::store::Endowed;

/// The early read's end: its result, or none if it failed, was incomplete,
/// was discarded while running, or panicked, set under one lock and announced
/// to a boot waiting for it.
struct Settled<'a>(&'a Launch, Option<Box<StoreRead>>);
impl Drop for Settled<'_> {
    fn drop(&mut self) {
        let dropped = {
            let mut early = self.0.early_store.lock().unwrap();
            let result = self.1.take();
            let dropped = if matches!(*early, EarlyStore::Reading) {
                *early = result.map_or(EarlyStore::Spent, EarlyStore::Read);
                None
            } else {
                result
            };
            self.0.early_store_read.notify_all();
            dropped
        };
        drop(dropped);
    }
}

impl LaunchPreloads {
    /// Read the store for the first boot on a thread of its own, at the owner
    /// thread's priority since the boot may wait for it; whether a read
    /// started. Only in a launch that `exact_preloads_begin` began at `main`,
    /// after which the iOS adapter's composition configures the app group and
    /// installs the presence hook before UIKit runs, and not under a driver
    /// (`EXCLUSIONS`). A boot waits for the claimed read, so `new` must not
    /// wait for the owner thread: it only constructs the data source, as for
    /// the launch thread.
    pub(super) fn read_store_early<D: DataSource>(
        &self,
        endow: Endow,
        new: impl FnOnce() -> D + Send + 'static,
    ) -> bool {
        if self.0.phase.load(Ordering::Acquire) & BEGUN == 0 || driven() || !self.claim_store() {
            return false;
        }
        let launch = self.clone();
        let spawned = std::thread::Builder::new()
            .name("exact-store".into())
            .spawn(move || {
                user_interactive();
                launch.read_claimed(
                    endow,
                    || {
                        let data = new();
                        (data.grants().to_owned(), data.app_id().to_owned())
                    },
                    continuous_ns(),
                );
            });
        if spawned.is_err() {
            drop(Settled(&self.0, None));
        }
        spawned.is_ok()
    }
    /// [`Self::read_store_early`]'s read, on the calling thread.
    #[cfg(test)]
    pub(super) fn read_store(&self, grants: &str, app: &str, endow: Endow) {
        if self.claim_store() {
            self.read_claimed(
                endow,
                || (grants.to_owned(), app.to_owned()),
                continuous_ns(),
            );
        }
    }
    /// [`Self::read_store`] with an explicit continuous-clock timestamp.
    #[cfg(test)]
    pub(super) fn read_store_at(
        &self,
        grants: &str,
        app: &str,
        endow: Endow,
        read_at: Option<u64>,
    ) {
        if self.claim_store() {
            self.read_claimed(endow, || (grants.to_owned(), app.to_owned()), read_at);
        }
    }
    /// Discard any unread, in-flight or ready early read so the first boot
    /// reads for itself. An in-flight reader drops its result on its own thread
    /// when it finishes, and any waiting boot wakes immediately.
    pub(super) fn discard_store(&self) {
        let dropped = {
            let mut early = self.0.early_store.lock().unwrap();
            let prev = std::mem::replace(&mut *early, EarlyStore::Spent);
            self.0.early_store_read.notify_all();
            prev
        };
        drop(dropped);
    }
    /// Claim the one early read, so a boot that asks from now on waits for it;
    /// nothing once a read started or a boot asked.
    fn claim_store(&self) -> bool {
        let mut early = self.0.early_store.lock().unwrap();
        let unread = matches!(*early, EarlyStore::Unread);
        if unread {
            *early = EarlyStore::Reading;
        }
        unread
    }
    /// Read the claimed store after registering a watch on launch writes and
    /// noting the app group's widget counter. Only a read whose every listing
    /// and read succeeded is kept for the first boot; any other is dropped
    /// here, off the owner thread.
    fn read_claimed(
        &self,
        endow: Endow,
        source: impl FnOnce() -> (String, String),
        read_at: Option<u64>,
    ) {
        let mut settled = Settled(&self.0, None);
        let Some(read_at) = read_at else {
            return;
        };
        let (grants, app) = source();
        let install = crate::install_id(&app);
        let watch = self.watch_store(|| false);
        let Ok(group) = crate::store::group_generation(&app) else {
            return;
        };
        if crate::watch_sync::startup(&grants, &app).is_err() {
            return;
        }
        let endowed = endow(&grants, &app, true);
        if endowed.complete {
            settled.1 = Some(Box::new(StoreRead {
                grants,
                app,
                install,
                read_at,
                group,
                watch,
                endowed,
            }));
        }
    }
    /// The early read for a boot of `grants` and `app`, waiting for one in
    /// progress, and spent whatever the answer. None for a later boot, other
    /// grants, app or signed install id, an expired launch window, a discarded
    /// read, a launch write during or after the read, or a write another
    /// process announced on the widget counter since before the read: the boot
    /// reads.
    pub(crate) fn take_store(
        &self,
        grants: &str,
        app: &str,
    ) -> Option<(Arc<StoreWatch>, crate::store::Endowed)> {
        self.take_store_at(grants, app, continuous_ns)
    }
    pub(super) fn take_store_at(
        &self,
        grants: &str,
        app: &str,
        now: impl FnOnce() -> Option<u64>,
    ) -> Option<(Arc<StoreWatch>, crate::store::Endowed)> {
        let early = {
            let mut early = self.0.early_store.lock().unwrap();
            while matches!(*early, EarlyStore::Reading) {
                early = self.0.early_store_read.wait(early).unwrap();
            }
            std::mem::replace(&mut *early, EarlyStore::Spent)
        };
        match early {
            EarlyStore::Read(read)
                if read.grants == grants
                    && read.app == app
                    && read.install == crate::install_id(app)
                    && now()
                        .and_then(|now| now.checked_sub(read.read_at))
                        .is_some_and(|age| age <= MAX_STORE_AGE_NS)
                    && !read.watch.pending()
                    && crate::store::group_generation(app)
                        .is_ok_and(|group| group == read.group) =>
            {
                Some((read.watch, read.endowed))
            }
            _ => None,
        }
    }
}
