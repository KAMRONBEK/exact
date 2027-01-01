//! The windows of one app (LLP 1271.005 D17). Each has threads, an engine and a page of its own.
//! They share the app's sign-out and its saved settings, and the app ends with the last one.
use crate::{Host, Sources};
use display::host::{
    siblings::{owns, WindowIntent},
    ExactApp,
};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::{Arc, Condvar, Mutex},
    thread,
};

/// How another thread reaches a window. No call waits for the window.
pub trait Reach: Send + Sync {
    /// Give its engine a turn.
    fn turn(&self);
    /// Bring it to the front.
    fn present(&self);
    /// Ask it to close, as its close button does.
    fn close(&self);
}

struct Entry {
    /// The lowest number that no other open window had.
    place: usize,
    /// The sign-out that the request for this window came after.
    epoch: u64,
    url: String,
    /// An address that this window was asked to show and has not taken yet. It can be the one that
    /// it shows already, because a window that closes first leaves it to a new one.
    asked: Option<(u64, String)>,
    /// The app closes its windows, and this one cannot hear it yet.
    closes: bool,
    started: bool,
    reach: Option<Arc<dyn Reach>>,
}

#[derive(Default)]
struct State {
    last: u64,
    live: BTreeMap<u64, Entry>,
    /// The windows that have no thread yet.
    next: VecDeque<u64>,
}

struct Shared {
    app: Arc<ExactApp>,
    state: Mutex<State>,
    changed: Condvar,
}

/// The open windows of one app.
#[derive(Clone)]
pub struct AppWindows(Arc<Shared>);

/// Whether an action or a link of the app can open another window.
pub fn uses(plan: &exact_plan::Plan) -> bool {
    exact_core_link::plan_opens_windows(plan, &["https://", "http://"])
}

/// Open the app at `url` and return when its last window has closed, with the result of the first
/// one. `window` runs one window on a thread of its own, and drops the seat when its page has
/// ended. `failed` hears why a later window ended early, while the others go on.
pub fn run(
    app: &Arc<ExactApp>,
    url: &str,
    window: impl Fn(Seat) -> Result<(), String> + Sync,
    failed: impl Fn(String) + Sync,
) -> Result<(), String> {
    let windows = AppWindows(Arc::new(Shared {
        app: app.clone(),
        state: Mutex::default(),
        changed: Condvar::new(),
    }));
    windows.add(
        &mut windows.0.state.lock().unwrap(),
        app.auth_epoch(),
        url.into(),
    );
    let first = Mutex::new(Ok(()));
    thread::scope(|scope| {
        while let Some(seat) = windows.start() {
            let (window, failed, first) = (&window, &failed, &first);
            scope.spawn(move || {
                let is_first = seat.first();
                match window(seat) {
                    result if is_first => *first.lock().unwrap() = result,
                    Err(why) => failed(why),
                    Ok(()) => {}
                }
            });
        }
    });
    first.into_inner().unwrap()
}

impl AppWindows {
    fn current(&self, epoch: u64) -> bool {
        epoch == self.0.app.auth_epoch()
    }

    fn add(&self, state: &mut State, epoch: u64, url: String) {
        let taken: BTreeSet<_> = state.live.values().map(|entry| entry.place).collect();
        state.last += 1;
        let entry = Entry {
            place: (0..).find(|place| !taken.contains(place)).unwrap(),
            epoch,
            url,
            asked: None,
            closes: false,
            started: false,
            reach: None,
        };
        state.live.insert(state.last, entry);
        state.next.push_back(state.last);
        self.0.changed.notify_all();
    }

    /// Wait for the next window to open. None once no window is left.
    fn start(&self) -> Option<Seat> {
        let mut state = self.0.state.lock().unwrap();
        loop {
            while let Some(id) = state.next.pop_front() {
                let entry = state.live.get_mut(&id).expect("a window to open");
                // A sign-out since the request withdraws it.
                if !self.current(entry.epoch) {
                    state.live.remove(&id);
                    continue;
                }
                entry.started = true;
                return Some(Seat {
                    windows: self.clone(),
                    id,
                    place: entry.place,
                    url: entry.url.clone(),
                });
            }
            if state.live.is_empty() {
                return None;
            }
            state = self.0.changed.wait(state).unwrap();
        }
    }

    fn request(&self, state: &mut State, epoch: u64, url: String, target: Option<String>) {
        // Every app launches at `/`: it has a page there or a `notfound` route.
        let routes = (exact_core_plan::ROUTES.launch)(self.0.app.plan(), "/");
        if let (Some(target), Ok((routes, _))) = (target, routes) {
            let found = state.live.values_mut().find(|entry| {
                let goes = entry.asked.as_ref().map_or(&entry.url, |(_, url)| url);
                owns(&routes, goes, &target)
            });
            if let Some(entry) = found {
                match entry.started {
                    true => entry.asked = Some((epoch, url)),
                    false => (entry.epoch, entry.url) = (epoch, url),
                }
                if let Some(reach) = &entry.reach {
                    reach.turn();
                    reach.present();
                }
                return;
            }
        }
        self.add(state, epoch, url);
    }

    /// Close every window of the app. A page can still decline for its own.
    pub fn close(&self) {
        let mut state = self.0.state.lock().unwrap();
        for id in std::mem::take(&mut state.next) {
            state.live.remove(&id);
        }
        for entry in state.live.values_mut() {
            match &entry.reach {
                Some(reach) => reach.close(),
                None => entry.closes = true,
            }
        }
        self.0.changed.notify_all();
    }
}

/// The place of one window among those of its app. Dropping it takes the window off the list.
pub struct Seat {
    windows: AppWindows,
    id: u64,
    place: usize,
    url: String,
}

impl Seat {
    /// Whether the launch of the app opened this window.
    pub fn first(&self) -> bool {
        self.id == 1
    }

    /// 0 for the first open window, and the lowest free number for each later one.
    pub fn place(&self) -> usize {
        self.place
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn windows(&self) -> &AppWindows {
        &self.windows
    }

    /// Say how to reach the window, before its engine starts.
    pub fn join(&self, reach: Arc<dyn Reach>) {
        let mut state = self.windows.0.state.lock().unwrap();
        let entry = state.live.get_mut(&self.id).expect("an open window");
        if entry.closes {
            reach.close();
        }
        entry.reach = Some(reach);
    }

    /// Before a turn: go to the address that another window asked for.
    pub fn follow<C: Sources>(&self, host: &mut Host<C>) {
        let asked = {
            let mut state = self.windows.0.state.lock().unwrap();
            let entry = state.live.get_mut(&self.id).expect("an open window");
            let shows = &entry.url;
            entry.asked.take().filter(|(_, url)| url != shows)
        };
        if let Some((_, url)) = asked.filter(|(epoch, _)| self.windows.current(*epoch)) {
            if let Err(why) = host.show_address(&url) {
                eprintln!("This window cannot show {url}. {why}");
            }
        }
    }

    /// After a turn: open what the page asked for. False when a sign-out in another window closes
    /// this one.
    pub fn report<C: Sources>(&self, host: &mut Host<C>) -> bool {
        let (intents, url) = (host.take_window_intents(), host.url());
        let windows = &self.windows;
        let mut state = windows.0.state.lock().unwrap();
        let entry = state.live.get_mut(&self.id).expect("an open window");
        if entry.url != url {
            entry.url = url;
        }
        let mut stays = true;
        for intent in intents {
            match intent {
                WindowIntent::Close { .. } => stays = false,
                WindowIntent::Open {
                    url,
                    target_id,
                    reuse,
                    issued_epoch,
                    ..
                } if windows.current(issued_epoch) => {
                    let target = target_id.filter(|_| reuse);
                    windows.request(&mut state, issued_epoch, url, target);
                }
                WindowIntent::Open { .. } => {}
            }
        }
        stays
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        let windows = &self.windows;
        let mut state = windows.0.state.lock().unwrap();
        // An address that the closing window did not take still opens.
        if let Some((epoch, url)) = state.live.remove(&self.id).and_then(|entry| entry.asked) {
            windows.add(&mut state, epoch, url);
        }
        windows.0.changed.notify_all();
    }
}
