//! A toast carries only an opaque ticket and the position of the pressed button.
use super::{Post, KEPT};
use crate::modules::Opener;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex},
    time::Duration,
};

#[derive(serde::Serialize, serde::Deserialize)]
struct Ticket {
    tag: String,
    keys: Vec<String>,
    scheduled: bool,
    post: Post,
}

#[derive(Default)]
struct State {
    file: Option<PathBuf>,
    received: bool,
    pending: Vec<Post>,
    /// The windows of the app, in the order in which they opened.
    windows: std::collections::BTreeMap<u64, Opener>,
    next: u64,
}

/// One per app session. The app holds the exclusive lock on its folder.
#[derive(Default)]
pub struct Activation(Arc<Inbox>, Option<u64>);

// A clone shares the inbox. Only the page that connects owns the registration.
impl Clone for Activation {
    fn clone(&self) -> Self {
        Self(self.0.clone(), None)
    }
}

impl Drop for Activation {
    fn drop(&mut self) {
        if let Some(id) = self.1 {
            self.0.state.lock().unwrap().windows.remove(&id);
        }
    }
}

#[derive(Default)]
struct Inbox {
    state: Mutex<State>,
    ready: Condvar,
}

#[cfg(any(windows, test))]
pub struct Listener(
    pub(super) std::sync::mpsc::Sender<()>,
    pub(super) Option<std::thread::JoinHandle<()>>,
);

#[cfg(any(windows, test))]
impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.0.send(());
        if let Some(worker) = self.1.take() {
            let _ = worker.join();
        }
    }
}

impl Activation {
    pub fn start(&self, data: &Path) {
        self.0.state.lock().unwrap().file = Some(data.join("modules/notifications/clicks.json"));
    }

    /// Wait only on a COM launch, before the window starts.
    pub fn wait(&self, limit: Duration) -> bool {
        let Inbox { state, ready } = &*self.0;
        let state = state.lock().unwrap();
        let (state, _) = ready
            .wait_timeout_while(state, limit, |s| !s.received)
            .unwrap();
        !state.pending.is_empty()
    }

    /// A stale click needs no window. Drain the listener before deciding, since
    /// a second click can arrive while Windows revokes the class.
    pub fn launch<L>(
        &self,
        mut listen: impl FnMut() -> Result<L, String>,
    ) -> Result<Option<L>, String> {
        let listener = listen()?;
        if self.wait(Duration::from_secs(15)) {
            return Ok(Some(listener));
        }
        drop(listener);
        let state = self.0.state.lock().unwrap();
        if !state.received {
            return Err("Windows did not send a reminder click.".into());
        }
        let open = !state.pending.is_empty();
        drop(state);
        open.then(listen).transpose()
    }

    pub fn connected_windows(&self) -> usize {
        self.0.state.lock().unwrap().windows.len()
    }

    pub fn connect(&mut self, window: Opener) -> usize {
        let mut state = self.0.state.lock().unwrap();
        let queued = state.pending.len();
        for click in state.pending.drain(..) {
            click.deliver(&window);
        }
        state.next += 1;
        let id = state.next;
        if let Some(old) = self.1.replace(id) {
            state.windows.remove(&old);
        }
        state.windows.insert(id, window);
        queued
    }

    pub(super) fn change(
        &self,
        tag: &str,
        post: Option<Post>,
        show: impl FnOnce(&str) -> Result<(), String>,
    ) -> Result<(), String> {
        self.replace(tag, post, None, |keys| {
            show(keys.first().map_or("", String::as_str))
        })
    }

    pub(super) fn replace(
        &self,
        tag: &str,
        post: Option<Post>,
        schedule: Option<(&[i64], Option<String>)>,
        show: impl FnOnce(&[String]) -> Result<(), String>,
    ) -> Result<(), String> {
        let state = self.0.state.lock().unwrap();
        let file = state.file()?;
        let mut tickets = read(file)?;
        let scheduled = schedule.is_some();
        let old = tickets
            .iter()
            .position(|t| t.tag == tag && t.scheduled == scheduled);
        if post.is_none() && old.is_none() {
            return show(&[]);
        }
        let previous = prepare(file, &tickets)?;
        let old = old.map(|i| tickets.remove(i));
        let mut keys = Vec::new();
        if let Some(post) = post {
            if let Some((times, visible)) = schedule {
                for at in times {
                    keys.push(format!("{at}.{}", key()?));
                }
                // Replenishing a daily schedule must leave today's visible toast clickable.
                if let (Some(ticket), Some(xml)) = (old, visible) {
                    keys.extend(
                        ticket
                            .keys
                            .into_iter()
                            .filter(|k| xml.contains(&format!(r#"launch="{k}""#))),
                    );
                }
            } else {
                keys.push(key()?);
            }
            let mut kept = 0;
            tickets.retain(|t| {
                if t.scheduled != scheduled {
                    return true;
                }
                kept += 1;
                kept < KEPT
            });
            tickets.insert(
                0,
                Ticket {
                    tag: tag.into(),
                    keys: keys.clone(),
                    scheduled,
                    post,
                },
            );
        }
        // A visible toast must already have a ticket. Hold off clicks until Show succeeds.
        prepare(file, &tickets)?
            .persist(file)
            .map_err(|e| e.to_string())?;
        if let Err(error) = show(&keys) {
            previous
                .persist(file)
                .map_err(|e| format!("{error}. Cannot restore the old reminder. {e}"))?;
            return Err(error);
        }
        Ok(())
    }

    /// Consume before dispatch. A replay, a replaced post or an unknown button does nothing.
    pub fn press(&self, argument: &str, reply: &str) -> Result<bool, String> {
        let mut state = self.0.state.lock().unwrap();
        // A retired ticket also ends the COM launch. The waiter checks pending under this lock.
        state.received = true;
        self.0.ready.notify_one();
        let (key, button) = match argument.split_once(':') {
            Some((_, "")) => return Ok(false),
            Some(pair) => pair,
            None => (argument, ""),
        };
        let file = state.file()?;
        let mut tickets = read(file)?;
        let Some(ticket) = tickets.iter_mut().find(|t| t.keys.iter().any(|k| k == key)) else {
            return Ok(false);
        };
        let Some(click) = ticket.post.clone().pressed(button, reply) else {
            return Ok(false);
        };
        ticket.keys.retain(|k| k != key);
        tickets.retain(|t| !t.keys.is_empty());
        prepare(file, &tickets)?
            .persist(file)
            .map_err(|e| e.to_string())?;
        state.windows.retain(|_, window| window.live());
        if let Some(window) = state.windows.values().next() {
            click.deliver(window);
        } else {
            state.pending.push(click);
        }
        Ok(true)
    }
}

impl State {
    fn file(&self) -> Result<&Path, String> {
        self.file
            .as_deref()
            .ok_or_else(|| "Missing reminder folder".into())
    }
}

fn key() -> Result<String, String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    Ok(format!("{:032x}", u128::from_be_bytes(bytes)))
}

fn read(path: &Path) -> Result<Vec<Ticket>, String> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.to_string()),
    }
}

fn prepare(path: &Path, tickets: &[Ticket]) -> Result<tempfile::NamedTempFile, String> {
    let folder = path.parent().unwrap();
    fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let mut next = tempfile::NamedTempFile::new_in(folder).map_err(|e| e.to_string())?;
    serde_json::to_writer(&mut next, tickets).map_err(|e| e.to_string())?;
    Ok(next)
}

#[test]
fn failed_changes_leave_the_original_post_and_two_receivers_have_one_winner() {
    let dir = tempfile::tempdir().unwrap();
    let active = Activation::default();
    active.start(dir.path());
    let post = || Post {
        path: Some("/notes/42".into()),
        event: None,
        actions: Vec::new(),
    };
    let mut ticket = String::new();
    active
        .change("review", Some(post()), |key| {
            let file = dir.path().join("modules/notifications/clicks.json");
            assert!(
                read(&file)?.iter().any(|t| t.keys.iter().any(|k| k == key)),
                "toast has no ticket on disk"
            );
            ticket = key.into();
            Ok(())
        })
        .unwrap();
    for change in [Some(post()), None] {
        assert!(active
            .change("review", change, |_| Err("Unavailable".into()))
            .is_err());
    }
    assert!(!active.press(&format!("{ticket}:"), "").unwrap());
    let press = || active.press(&ticket, "").unwrap();
    std::thread::scope(|scope| {
        let other = scope.spawn(press);
        assert_ne!(press(), other.join().unwrap());
    });
    assert!(!press());
}

#[test]
fn a_retired_ticket_finishes_the_launch_without_opening_a_window() {
    let dir = tempfile::tempdir().unwrap();
    let active = Activation::default();
    active.start(dir.path());
    assert!(!active.press("retired", "").unwrap());
    let (send, done) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(active.launch(|| Ok(())));
    });
    assert_eq!(done.recv_timeout(Duration::from_secs(3)), Ok(Ok(None)));
}

#[test]
fn a_second_press_during_revocation_still_opens_the_window() {
    let dir = tempfile::tempdir().unwrap();
    let active = Activation::default();
    active.start(dir.path());
    let post = Post {
        path: Some("/notes/42".into()),
        event: None,
        actions: vec![],
    };
    let mut key = String::new();
    active
        .change("review", Some(post), |k| {
            key = k.into();
            Ok(())
        })
        .unwrap();
    assert!(!active.press("stale", "").unwrap());
    let mut ticket = Some(key.clone());
    let listener = active
        .launch(|| {
            let (send, stop) = std::sync::mpsc::channel();
            let session = active.clone();
            let press = ticket.take();
            let worker = std::thread::spawn(move || {
                stop.recv().unwrap();
                if let Some(key) = press {
                    assert!(session.press(&key, "").unwrap());
                }
            });
            Ok(Listener(send, Some(worker)))
        })
        .unwrap();
    assert!(listener.is_some());
    assert!(!active.press(&key, "").unwrap());
}
