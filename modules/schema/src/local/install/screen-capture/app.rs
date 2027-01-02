use exact_app::{blocking, files, Error};
use exact_types::{Snapshot, Still};
use std::sync::{Arc, Mutex};

mod capture;

#[derive(Default)]
struct Screens(Arc<Mutex<capture::Provider>>);

exact_app::export!(Screens: captureScreens, releaseScreens);

impl Screens {
    async fn capture_screens(&self) -> Result<Snapshot, Error> {
        let folder = files::dirs().await?.module_dir("local/screen-capture")?;
        let screens = self.0.clone();
        blocking(move || screens.lock().unwrap().capture(&folder))
            .await?
            .map_err(|reason| Error::code("E_CAPTURE", reason))
    }

    async fn release_screens(&self) -> Result<bool, Error> {
        let screens = self.0.clone();
        blocking(move || screens.lock().unwrap().release()).await
    }
}
