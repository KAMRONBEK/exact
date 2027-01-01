//! Each AppKit view owns one membership in the local collection's home (LLP 1172.009.001).
use super::*;
use exact_apple_session::{PlatformStyledMeasure, StyledMeasure};
use exact_core_engine::ExactApp;
use exact_engine_api::Engine;
use exact_engine_origin::{RowPairConfig, SelectedCollection};
use exact_origin_home::{Home, Reader};
use exact_origin_start::Started;
use std::cell::UnsafeCell;
use std::ops::{Deref, DerefMut};
use std::rc::Rc;
use std::sync::Arc;

pub(super) type Boot = Home<OriginEngine>;
pub(super) type Peers = Rc<Factory>;
type Signal = dyn Fn() + Send + Sync;

impl Reader for OriginEngine {
    fn read_again(&mut self) {
        self.0.read_again();
    }
}

/// Reopen the admitted bytes, even if a later installation replaces the file.
pub(super) struct Factory {
    app: Arc<ExactApp>,
    envelope: Vec<u8>,
    links: CollectionLinks,
    rows: Option<RowPairConfig>,
    wake: Arc<Signal>,
}

impl Factory {
    fn engine(
        self: &Rc<Self>,
        id: u64,
        selection: SelectedCollection,
        launched: Launched,
        platform: Box<dyn StyledPlatform>,
        viewport: Viewport,
    ) -> Result<OriginEngine, String> {
        let mut engine = open_styled(
            selection,
            id,
            platform,
            viewport,
            launched,
            self.rows,
            self.clone(),
        )?;
        let wake = self.wake.clone();
        engine
            .0
            .engine_mut()
            .attach_app(self.app.clone(), id == 1, move || wake());
        Ok(engine)
    }
}

pub(super) fn opener(
    id: u64,
    platform: Box<dyn StyledPlatform>,
    viewport: Viewport,
    wake: Box<Signal>,
    envelope: Vec<u8>,
    links: CollectionLinks,
    rows: Option<RowPairConfig>,
) -> (
    Box<Signal>,
    impl FnOnce(Launched, SelectedCollection) -> Result<Boot, String>,
) {
    let wake: Arc<Signal> = wake.into();
    let writer = wake.clone();
    let open = move |launched: Launched, selection: SelectedCollection| {
        let app = ExactApp::new(selection.plan().plan().clone());
        #[cfg(exact_kept_mutations)]
        exact_apple_session::kept_folder::install(&app);
        let mut home = Home::new(app.clone(), selection.plan(), launched.epoch)?;
        let peers = Rc::new(Factory {
            app,
            envelope,
            links,
            rows,
            wake,
        });
        home.attach(
            id,
            peers.engine(id, selection, launched, platform, viewport)?,
        );
        Ok(home)
    };
    (Box::new(move || writer()), open)
}

pub(super) struct Certified {
    pub(super) engine: Window,
    pub(super) io: exact_apple_session::window::WindowIo,
}

impl From<Started<Boot>> for Certified {
    fn from(started: Started<Boot>) -> Self {
        let id = started.engine.windows().next().expect("the opening window");
        Self {
            engine: Window {
                id,
                shared: Rc::new(UnsafeCell::new(started)),
            },
            io: Default::default(),
        }
    }
}

impl Certified {
    pub(super) fn pump(&mut self) -> usize {
        let started = self.engine.owner();
        let count = started.pump();
        // A single pump can settle turns in several views, including idle ones.
        started.engine.each(|window| {
            #[cfg(exact_root_settings)]
            window.0.take_shared_settings();
            window.0.forget_turns(window.0.next_turn_index());
        });
        count
    }

    pub(super) fn post_released(&mut self) {
        self.engine.owner().post_released();
    }

    #[cfg(target_os = "macos")]
    pub(super) fn waiting_for_read(&mut self) -> bool {
        let id = self.engine.id;
        !self.engine.owner().engine.read_landed(id)
    }

    pub(super) fn app(&self) -> &ExactApp {
        &self.engine.1.app
    }

    pub(super) fn epoch(&self) -> u64 {
        self.app().auth_epoch()
    }

    /// # Safety
    /// A new id names one view for the lifetime of this app. The caller must
    /// serialize all access to the views that now share the same writer.
    pub(super) unsafe fn join(
        &mut self,
        id: u64,
        viewport: Viewport,
        measure: StyledMeasure,
    ) -> Result<Self, String> {
        let peers = self.engine.1.clone();
        let plan = peers
            .links
            .decode(&peers.envelope, Admission::Open)
            .map_err(|e| e.to_string())?;
        let home = &mut self.engine.owner().engine;
        let launched = Launched {
            app_id: plan.plan().app_id.clone(),
            epoch: home.epoch(),
        };
        let engine = peers.engine(
            id,
            peers.links.select(plan)?,
            launched,
            Box::new(PlatformStyledMeasure(measure)),
            viewport,
        )?;
        home.attach(id, engine);
        Ok(Self {
            engine: Window {
                id,
                shared: self.engine.shared.clone(),
            },
            io: Default::default(),
        })
    }
}

/// All views of a home are exclusive across the AppKit boundary, including during
/// measurement. Writer callbacks only enqueue work. No view escapes to the writer.
pub(super) struct Window {
    id: u64,
    shared: Rc<UnsafeCell<Started<Boot>>>,
}

impl Window {
    fn owner(&mut self) -> &mut Started<Boot> {
        unsafe { &mut *self.shared.get() }
    }
}

impl Deref for Window {
    type Target = OriginEngine;
    fn deref(&self) -> &Self::Target {
        let started = unsafe { &*self.shared.get() };
        started
            .engine
            .window(self.id)
            .expect("live collection view")
    }
}

impl DerefMut for Window {
    fn deref_mut(&mut self) -> &mut Self::Target {
        let id = self.id;
        self.owner()
            .engine
            .engine(id)
            .expect("live collection view")
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let id = self.id;
        let started = self.owner();
        started.engine.close(id);
        started.post_released();
        if started.engine.windows().next().is_none() {
            let ended = started.end(Duration::from_secs(3));
            if ended.unsaved != 0 || ended.store_close.is_some() {
                eprintln!("Local collection closed with {ended:?}");
            }
        }
    }
}
