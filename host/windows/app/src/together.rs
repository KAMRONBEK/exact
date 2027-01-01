//! What the windows of one app share, and what each later one takes from the first
//! (LLP 1271.005 D17).
use crate::{saved, Kept, Standard};
#[cfg(feature = "picture-cache")]
use exact_windows::Reads;
use exact_windows::{Local, Service};
use std::sync::{Arc, Mutex};

/// Opened for the first window that needs it. One record of an unfinished write, one file of rows
/// and one folder of pictures then have one writer.
#[derive(Clone, Default)]
pub(crate) struct Carriers(Arc<Mutex<State>>);

type Rows = Arc<Mutex<Local>>;

#[derive(Default)]
struct State {
    windows: u64,
    service: Option<Service>,
    #[cfg(feature = "picture-cache")]
    reads: Option<Reads>,
    rows: Option<Rows>,
}

fn opened<T>(slot: &mut Option<T>, open: impl FnOnce() -> Result<T, String>) -> Result<&T, String> {
    if slot.is_none() {
        *slot = Some(open()?);
    }
    Ok(slot.as_ref().unwrap())
}

impl Carriers {
    /// The sender of writes, and a number for the window that asks.
    pub fn service(
        &self,
        open: impl FnOnce() -> Result<Service, String>,
    ) -> Result<(Service, u64), String> {
        let mut state = self.0.lock().unwrap();
        state.windows += 1;
        let window = state.windows;
        Ok((opened(&mut state.service, open)?.clone(), window))
    }

    #[cfg(feature = "picture-cache")]
    pub fn reads(&self, open: impl FnOnce() -> Result<Reads, String>) -> Result<Reads, String> {
        Ok(opened(&mut self.0.lock().unwrap().reads, open)?.window())
    }

    pub fn rows(&self, open: impl FnOnce() -> Result<Local, String>) -> Result<Rows, String> {
        let open = || Ok(Arc::new(Mutex::new(open()?)));
        Ok(opened(&mut self.0.lock().unwrap().rows, open)?.clone())
    }
}

/// The parts of the first window's page that a later one takes over.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub(crate) struct Together {
    kept: Option<Kept>,
    carriers: Carriers,
    place: Option<exact_windows::place::Read>,
    /// The app holds its folder until its last window has closed.
    _instance: Option<saved::Folder>,
}

#[cfg_attr(not(any(windows, test)), allow(dead_code))]
impl Together {
    pub fn of(first: &mut Standard) -> Self {
        Self {
            kept: first.kept.clone(),
            carriers: first.carriers.clone(),
            place: first.place.clone(),
            _instance: first._instance.take(),
        }
    }

    pub fn join(&self, page: &mut Standard) {
        page.kept = self.kept.clone();
        page.carriers = self.carriers.clone();
        page.place = self.place.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{check, saved::Folder};
    use exact_windows::Sources;
    use exact_windows_api::{admit, describe, encode, Art};

    #[test]
    fn a_later_window_reads_what_the_first_one_changed_and_keeps_the_app_open() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../apps/notes");
        let compiled = contract::CompileSession::new()
            .compile_path_ported_for_target(&root.join("app.contract"), "windows");
        let Ok(contract::PortCompiled::Ordinary(plan, _)) = compiled else {
            panic!("notes does not compile")
        };
        let app = describe(&root, false).unwrap();
        let runner = admit(&plan, &app).unwrap();
        let bytes = encode(&app, &plan, &Art::default()).unwrap();
        let data = tempfile::tempdir().unwrap();
        let claim = |name| Folder::open(data.path().join(name)).unwrap();
        let (_, _, mut first) = check(&bytes, runner).unwrap();
        first.keep(claim("state").unwrap(), |_| {}).unwrap();
        first._instance = claim("instance");

        let together = Together::of(&mut first);
        let (_, _, mut second) = check(&bytes, runner).unwrap();
        together.join(&mut second);
        let http = |page: &Standard| page.http(&plan, Arc::new(|| {})).unwrap().unwrap();
        let (mut left, mut right) = (http(&first), http(&second));
        let row = format!("{}/2", app.local.unwrap().url);
        let old = format!("{:?}", right.fetch("GET", &row, b""));
        left.fetch("PATCH", &row, br#"{"id":"2","title":"Changed here"}"#);
        let new = format!("{:?}", right.fetch("GET", &row, b""));
        assert_ne!(old, new);
        assert_eq!(new, format!("{:?}", left.fetch("GET", &row, b"")));

        drop((first, left));
        assert!(claim("instance").is_none() && claim("state").is_none());
    }
}
