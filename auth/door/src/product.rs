//! The account product's entry (LLP 1172.026.006 §8). A product whose admitted plan declares
//! `partition account keep-sealed` launches through [`AccountDoor::launch`]: the door decodes
//! the account envelope, refuses any other, selects the collection's links from the admitted
//! plan, and opens every engine, inside a partition or outside any, as the product's build
//! selected it. No other product links this crate (P9).
use crate::{
    AccountDoor, AccountEngine, Directories, DoorConfig, Opener, SharedStore, WindowOpener,
};
use exact_engine_api::{Platform, Viewport};
use exact_engine_origin::{Collecting, Origin, SelectedCollection};
use exact_origin_start::Launched;
use exact_origin_state::Draws;
use exact_secrets::LeasedBackend;
use exact_store_api::StoreDirectory;
use std::{rc::Rc, sync::Arc};

/// What an account product's build selects for its engine.
#[derive(Clone)]
pub struct Product {
    /// The session number every engine opens on.
    pub session: u64,
    pub viewport: Viewport,
    /// The host's text measure, made for each engine.
    pub platform: Rc<dyn Fn() -> Box<dyn Platform>>,
    /// A fresh row key for each add.
    pub draw: Rc<dyn Fn() -> [u8; 16]>,
    /// Opt-in virtualized list row-pair matcher callback (`LLP 1251.000`).
    #[cfg(not(target_os = "android"))]
    pub row_pairs: Option<exact_engine_origin::RowPairConfig>,
    /// The display's pixels to a point.
    #[cfg(all(target_os = "ios", not(exact_no_system_spacing)))]
    pub display_scale: f32,
    #[cfg(all(
        target_vendor = "apple",
        any(
            exact_wall_clock,
            exact_page,
            exact_account_display,
            exact_native_measure,
            exact_tier2_text
        )
    ))]
    pub prepare: fn(&mut AccountEngine),
    /// What `exactDelivery()` reads.
    #[cfg(all(target_vendor = "apple", exact_bundle_version))]
    pub delivery: exact_engine_origin::DeliveryFacts,
}

impl Product {
    /// The product's engine: the account sources over the selected collection.
    pub fn opener(self) -> Opener {
        let session = self.session;
        Rc::new(move |selection, launched| self.engine(session, selection, launched))
    }

    /// The same engine for each window of an app, on the window's session.
    pub fn window_opener(self) -> WindowOpener {
        Rc::new(move |session, selection, launched| self.engine(session, selection, launched))
    }

    fn engine(
        &self,
        session: u64,
        selection: SelectedCollection,
        launched: Launched,
    ) -> Result<AccountEngine, String> {
        let draw = self.draw.clone();
        let origin = Origin {
            app_id: launched.app_id,
            epoch: launched.epoch,
            draws: Draws::Live(Box::new(move || draw())),
        };
        let viewport = self.viewport;
        let platform = (self.platform)();
        #[allow(unused_mut)]
        let mut collecting =
            Collecting::opened_with_accounts(selection, session, platform, viewport, origin)?;
        #[cfg(not(target_os = "android"))]
        collecting.set_row_pairs(self.row_pairs);
        #[cfg(all(target_os = "ios", not(exact_no_system_spacing)))]
        collecting.set_display_scale(self.display_scale);
        #[cfg(all(target_vendor = "apple", exact_bundle_version))]
        collecting.set_delivery(self.delivery.clone());
        #[cfg(all(
            target_vendor = "apple",
            any(
                exact_wall_clock,
                exact_page,
                exact_account_display,
                exact_native_measure,
                exact_tier2_text
            )
        ))]
        (self.prepare)(&mut collecting);
        Ok(collecting)
    }
}

impl<'a, B: LeasedBackend + 'static> AccountDoor<'a, B> {
    /// Launch the account product: [`AccountDoor::open`] with the engine `product` selects.
    pub fn launch(
        config: DoorConfig,
        product: Product,
        backend: &'a SharedStore<B>,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, String> {
        Self::open(config, backend, product.opener(), wake)
    }
}

impl<'a, B: LeasedBackend + 'static, D: StoreDirectory + 'static> AccountDoor<'a, B, D> {
    /// [`AccountDoor::launch`], each account's partition in the directory `directories` makes.
    pub fn launch_in(
        config: DoorConfig,
        product: Product,
        backend: &'a SharedStore<B>,
        directories: Directories<D>,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, String> {
        Self::open_in(config, backend, directories, product.opener(), wake)
    }
}
