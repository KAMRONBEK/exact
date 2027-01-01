//! One window's share panel (LLP 1069.003). Everything here runs without the panel, which
//! `win32/share.rs` opens.
use crate::{
    file_name::invalid_name,
    shown_file::{snapshot, LIMIT},
};
use display::host::Share;
use exact_plan::Value;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

const FILES: usize = 20;
/// A receiver reads a file after the panel has closed, and does not say when it has finished.
const KEPT: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    /// The files are being copied, or the window has not opened the panel yet.
    Waiting,
    Opened,
    /// The panel has read the data, or taken the focus of the window.
    Over,
    /// The person chose a receiver.
    Chosen,
}

struct Open<F> {
    token: u64,
    phase: Phase,
    share: Share,
    files: Option<Vec<F>>,
}

/// The share that a window has open. The panel shows one at a time.
pub(crate) struct Desk<F> {
    state: Mutex<(u64, Option<Open<F>>)>,
}

impl<F> Default for Desk<F> {
    fn default() -> Self {
        Self {
            state: Mutex::new((0, None)),
        }
    }
}

impl<F> Desk<F> {
    fn state(&self) -> MutexGuard<'_, (u64, Option<Open<F>>)> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Admit a share, and return its token and the files to copy.
    pub(crate) fn begin(&self, mut share: Share) -> Option<(u64, Vec<String>)> {
        let mut state = self.state();
        let refused = match state.1 {
            Some(_) => Err("the share panel is already open".to_owned()),
            None => check(&share),
        };
        if let Err(reason) = refused {
            drop(state);
            settle(share, Err(reason));
            return None;
        }
        state.0 += 1;
        let token = state.0;
        let files = std::mem::take(&mut share.files);
        state.1 = Some(Open {
            token,
            phase: Phase::Waiting,
            share,
            files: None,
        });
        Some((token, files))
    }

    /// The copies of this share are complete. One failed copy refuses the whole share.
    pub(crate) fn ready(&self, token: u64, files: Result<Vec<F>, String>) {
        match files {
            Ok(files) => {
                if let Some(open) = self.state().1.as_mut().filter(|o| o.token == token) {
                    open.files = Some(files);
                }
            }
            Err(reason) => self.end(token, Err(reason)),
        }
    }

    /// Open the panel for the share that is ready. `active` says whether the window has the
    /// person's attention. `show` can call back into this desk.
    pub(crate) fn present(
        &self,
        active: bool,
        show: impl FnOnce(u64) -> Result<(), String>,
    ) -> bool {
        let token = match &mut self.state().1 {
            Some(open) if open.phase == Phase::Waiting && open.files.is_some() => {
                open.phase = Phase::Opened;
                open.token
            }
            _ => return false,
        };
        let shown = match active {
            true => show(token),
            false => Err("the window is not in front".into()),
        };
        let opened = shown.is_ok();
        if let Err(reason) = shown {
            self.end(token, Err(reason));
        }
        opened
    }

    /// Read what the open panel is to offer.
    pub(crate) fn offered<T>(&self, read: impl FnOnce(u64, &Share, &[F]) -> T) -> Option<T> {
        let state = self.state();
        let open = state.1.as_ref().filter(|o| o.phase != Phase::Waiting)?;
        Some(read(open.token, &open.share, open.files.as_deref()?))
    }

    /// Windows does not say for which share. Before the panel has read this one, the report is late
    /// and belongs to an earlier share.
    pub(crate) fn chosen(&self) {
        if let Some(open) = self.state().1.as_mut() {
            if open.phase == Phase::Over {
                open.phase = Phase::Chosen;
            }
        }
    }

    /// The window lost or took the focus. Returns whether the panel can have closed.
    pub(crate) fn focused(&self, active: bool) -> bool {
        match &mut self.state().1 {
            Some(open) if active => matches!(open.phase, Phase::Over | Phase::Chosen),
            Some(open) => {
                if open.phase == Phase::Opened {
                    open.phase = Phase::Over;
                }
                false
            }
            None => false,
        }
    }

    /// The panel has read what it offers.
    pub(crate) fn asked(&self) {
        self.focused(false);
    }

    /// End a share whose panel never appeared.
    pub(crate) fn unopened(&self) {
        let token = match &self.state().1 {
            Some(open) if open.phase == Phase::Opened => open.token,
            _ => return,
        };
        self.end(token, Err("the share panel did not open".into()));
    }

    /// End a share whose panel left the window in front and reported nothing. A receiver can keep
    /// the data without saying what became of it.
    pub(crate) fn unreported(&self) {
        let (token, outcome) = match &self.state().1 {
            Some(open) if open.phase == Phase::Over => (open.token, "cancelled"),
            Some(open) if open.phase == Phase::Chosen => (open.token, "handoff"),
            _ => return,
        };
        self.end(token, Ok(outcome));
    }

    /// Answer once. A later report about the same share changes nothing.
    pub(crate) fn end(&self, token: u64, outcome: Result<&str, String>) {
        let open = self.state().1.take_if(|open| open.token == token);
        if let Some(open) = open {
            settle(open.share, outcome);
        }
    }
}

/// The answer wakes the page, so the desk is unlocked here.
fn settle(share: Share, outcome: Result<&str, String>) {
    if let Err(reason) = &outcome {
        eprintln!("share: {reason}");
    }
    if let Some(answer) = share.answer {
        answer.give(outcome.map(Value::str));
    }
}

fn check(share: &Share) -> Result<(), String> {
    if let Some(url) = &share.url {
        let (scheme, rest) = url.split_once(':').unwrap_or_default();
        let named = scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
        if !named || rest.is_empty() || scheme.eq_ignore_ascii_case("file") {
            return Err("`url` needs a full address, such as https://example.com".into());
        }
    }
    if share.files.iter().any(|file| file.starts_with('#')) {
        return Err("Windows cannot share a picture of an element yet".into());
    }
    if share.files.len() > FILES {
        return Err(format!("share at most {FILES} files"));
    }
    let empty = share.text.is_none() && share.html.is_none() && share.url.is_none();
    if empty && share.files.is_empty() {
        return Err("give it `text`, `html`, `url` or `files`".into());
    }
    Ok(())
}

/// The text and the web link that the panel gets. Windows takes a link of another scheme only from
/// the app that opens it, so such an address, like `mailto:`, goes with the text.
pub(crate) fn words(share: &Share) -> (Option<String>, Option<&str>) {
    let text = share.text.as_deref();
    let Some(url) = share.url.as_deref() else {
        return (text.map(str::to_owned), None);
    };
    let scheme = url.split(':').next().unwrap_or_default();
    if ["http", "https"]
        .iter()
        .any(|web| scheme.eq_ignore_ascii_case(web))
    {
        return (text.map(str::to_owned), Some(url));
    }
    let text = text.map_or_else(|| url.to_owned(), |text| format!("{text} {url}"));
    (Some(text), None)
}

/// Copy the files of one share into a folder of its own under `root`, and open each copy.
/// It removes the shares there that are older than a day.
pub(crate) fn stage<F>(
    root: &Path,
    grants: (&Path, &str),
    files: &[String],
    mut open: impl FnMut(&Path) -> Result<F, String>,
) -> Result<Vec<F>, String> {
    if files.is_empty() {
        return Ok(Vec::new());
    }
    std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
    prune(root, SystemTime::now());
    // An error on the way drops the folder with every copy in it.
    let folder = tempfile::tempdir_in(root).map_err(|e| e.to_string())?;
    let mut left = LIMIT;
    let mut opened = Vec::new();
    for (index, path) in files.iter().enumerate() {
        let name = path.rsplit('/').next().unwrap_or_default();
        if invalid_name(name) {
            return Err(format!("{name:?} is not a file name on Windows"));
        }
        // Two folders of the app can hold files of one name.
        let own = folder.path().join(index.to_string());
        std::fs::create_dir(&own).map_err(|e| e.to_string())?;
        let copy = own.join(name);
        left -= snapshot(grants, path, &copy, left).map_err(|e| format!("{path}: {e}"))?;
        opened.push(open(&copy)?);
    }
    let _ = folder.keep();
    Ok(opened)
}

fn prune(root: &Path, now: SystemTime) {
    for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let made = entry.metadata().and_then(|m| m.modified());
        let age = made.ok().and_then(|made| now.duration_since(made).ok());
        if age.is_some_and(|age| age > KEPT) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(test)]
mod tests;
