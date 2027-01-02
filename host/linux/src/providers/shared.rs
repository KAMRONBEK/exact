//! One reminder service for all the windows of an app (LLP 1231.000 D29, LLP 1271.008 D14).
//!
//! Each window calls it through a worker of its own, so a window replaces and withdraws what
//! another one posted, and a reminder outlives the window that set it.
use super::*;
use std::sync::{mpsc::RecvTimeoutError, Weak};

type Open = Box<dyn FnOnce() -> Box<dyn Service> + Send>;

enum Shown {
    Closed(Option<Open>),
    Open(Box<dyn Service>),
}

impl Shown {
    fn service(&mut self) -> &mut dyn Service {
        if let Self::Closed(open) = self {
            *self = Self::Open(open.take().expect("a service opens once")());
        }
        let Self::Open(service) = self else {
            unreachable!("opened above")
        };
        &mut **service
    }
}

/// What the windows share. The service ends with the last of them.
struct Owner {
    shown: Mutex<Shown>,
    /// Tells the clock that a call may have changed what is due next. `None` until a window
    /// starts the clock.
    changed: Mutex<Option<mpsc::Sender<()>>>,
    /// Each window that started or joined the clock.
    #[cfg(feature = "reminder-clicks")]
    windows: reminders::Windows,
}

impl Owner {
    /// A panic in the service retires it in every window.
    fn run<T>(&self, run: impl FnOnce(&mut dyn Service) -> T) -> Result<T, String> {
        let mut shown = self.shown.lock().map_err(|_| "provider retired")?;
        Ok(run(shown.service()))
    }

    /// Show what is due while any window is open, whichever of them set it.
    fn start_clock(self: &Arc<Self>, from: &Context) {
        #[cfg(feature = "reminder-clicks")]
        if let Some(window) = &from.opener {
            // A worker ticks again after each call.
            reminders::join(&self.windows, &window.window);
        }
        let mut started = self.changed.lock().unwrap();
        if let Some(changed) = &*started {
            let _ = changed.send(());
            return;
        }
        let (changed, changes) = mpsc::channel();
        *started = Some(changed);
        let context = Context::standing(
            from.folders.clone(),
            from.clicks,
            #[cfg(feature = "reminder-clicks")]
            None,
        );
        let owner = Arc::downgrade(self);
        let clock = thread::Builder::new().name("reminders".into());
        if let Err(e) = clock.spawn(move || tick(&owner, context, &changes)) {
            eprintln!("Reminders with a time cannot show. {e}");
        }
    }
}

#[cfg_attr(not(feature = "reminder-clicks"), allow(unused_mut))]
fn tick(owner: &Weak<Owner>, mut context: Context, changes: &mpsc::Receiver<()>) {
    loop {
        let Some(owner) = owner.upgrade() else {
            return;
        };
        // For a reminder whose own window has closed, or that an earlier run set.
        #[cfg(feature = "reminder-clicks")]
        {
            let mut windows = owner.windows.lock().unwrap();
            windows.retain(|window| window.strong_count() != 0);
            context.opener = windows.first().map(|window| Opener {
                window: window.clone(),
                windows: Some(owner.windows.clone()),
            });
        }
        let Ok(wait) = owner.run(|service| service.tick(&context)) else {
            return;
        };
        drop(owner);
        let changed = match wait {
            Some(wait) => changes.recv_timeout(wait),
            None => changes.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        if changed == Err(RecvTimeoutError::Disconnected) {
            return;
        }
    }
}

struct OfWindow(Arc<Owner>);

impl Service for OfWindow {
    fn invoke(&mut self, ctx: &Context, operation: &str, args: &Fields) -> Result<Json, String> {
        let reply = self.0.run(|service| service.invoke(ctx, operation, args))?;
        if let Some(changed) = &*self.0.changed.lock().unwrap() {
            let _ = changed.send(());
        }
        reply
    }

    fn tick(&mut self, ctx: &Context) -> Option<std::time::Duration> {
        self.0.start_clock(ctx);
        None
    }
}

/// Makes the package of each window.
pub struct SharedPackage {
    schema: ModuleSchema,
    owner: Arc<Owner>,
}

impl Package {
    pub fn shared(self) -> SharedPackage {
        SharedPackage {
            schema: self.schema,
            owner: Arc::new(Owner {
                shown: Mutex::new(Shown::Closed(Some(self.open))),
                changed: Mutex::default(),
                #[cfg(feature = "reminder-clicks")]
                windows: Default::default(),
            }),
        }
    }

    /// As [`Self::shared`], for a host that links the packages of each window again. The first
    /// window supplies the service of `all`.
    #[cfg(feature = "app-windows")]
    pub fn for_window(self, all: &std::sync::OnceLock<SharedPackage>) -> Self {
        if self.schema.package_id != NOTIFICATIONS {
            return self;
        }
        all.get_or_init(|| self.shared()).package()
    }
}

impl SharedPackage {
    pub fn package(&self) -> Package {
        let owner = self.owner.clone();
        Package {
            schema: self.schema.clone(),
            open: Box::new(move || Box::new(OfWindow(owner))),
            library: None,
        }
    }
}

#[cfg(all(feature = "app-windows", feature = "reminder-clicks"))]
impl Services {
    /// A click on a reminder whose window has closed goes to the oldest open window that uses `all`.
    pub fn together(&self, all: &std::sync::OnceLock<SharedPackage>) {
        if let (Some(reminders), Some(all)) = (&self.gate.reminders, all.get()) {
            let _ = reminders.windows.set(all.owner.windows.clone());
        }
    }
}

#[cfg(test)]
#[path = "shared_tests.rs"]
mod tests;
