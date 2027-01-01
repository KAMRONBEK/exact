//! The resident session (LLP 1172.025 A2, A7): at most one engine per app and worktree, the journal
//! of the external events it was given, and the work it released that is not yet answered.
//! Clients attach over a socket, act and detach; nothing is rebuilt between them.
//!
//! Everything mutable a session creates lives under its directory, except its socket, and
//! nothing is process-wide: two sessions run in one process.
#![forbid(unsafe_code)]

/// Reclaim excess heap capacity from truncated vectors at or below a quarter full.
macro_rules! shrink {
    ($($v:expr),+ $(,)?) => {
        $({
            let v = &mut $v;
            if v.capacity() > 32 && v.len() * 4 <= v.capacity() {
                v.shrink_to(v.len().max(16));
            }
        })+
    };
}

/// A closure that takes one kind of answer out of a reply and hands back any other.
macro_rules! pick {
    ($kind:path, $v:ident => $e:expr) => {{
        // Keep a mismatched protocol answer intact for its diagnostic.
        #[allow(clippy::result_large_err)]
        let pick = |a| match a {
            $kind($v) => Ok($e),
            other => Err(other),
        };
        pick
    }};
}

mod abandoned;
#[doc(hidden)]
pub mod authored;
mod provenance;
pub use provenance::{DevelopmentLocations, Provenance};
mod board;
#[cfg(test)]
mod calls_tests;
#[cfg(test)]
mod captured_calls_tests;
mod carried;
pub mod cli;
pub mod client;
#[cfg(test)]
mod close_tests;
mod condition;
mod connection;
mod directories;
pub mod edit;
mod executable;
mod handles;
mod hosts;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod libraries;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod libraries_net;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod libraries_services;
mod observed;
mod origin;
#[cfg(test)]
mod origin_tests;
mod paint_requests;
pub mod request_json;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod scripts;
mod serve;
mod startup;
mod state;
pub mod test_driver;
mod test_faults;
mod test_value;
mod waiting;

pub use carried::{
    built as built_carrier, AppCarriers, CarrierChannel, CarrierStarts, Carrying, Issued,
    ModuleWorker, Starts,
};
use connection::{refused, Closing, CLOSED};
use directories::{canonical_destination, ignore_session_root, under_session_root};
pub use directories::{default_dir, folder_gone, id, socket};
pub use hosts::Hosts;
use serve::serve;
pub use start_deferred as start_web;
use startup::{app_calls, start_chosen};
pub use startup::{
    compiles, start_app, start_app_for, start_app_verifying, start_app_with_data, start_deferred,
};
use test_driver::CompileMode;
use waiting::{admission_answer, missed, next_live_reading, Waiting};
/// The verifier reads the app from disk and cannot move the session's checkpoint.
/// A replacement or close sets the flag to stop it at the next step (LLP 1172.025 A8).
pub type Verifier =
    Arc<dyn Fn(&Path, api::VerifyRequest, Arc<AtomicBool>) -> api::OpenVerdict + Send + Sync>;

/// A carrier bound to one app; `Hosts::carrier` uses the shared host launch type.
pub type Launch = Box<dyn Fn(&Path) -> Result<Box<dyn exact_session_host::Host>, String> + Send>;

pub use exact_session_api as api;

#[cfg(unix)]
use api::{send, Request};
use api::{Code, Op, Refused, Reply};
use exact_core_engine::{CoreEngine, StreamTurn};
use exact_engine_api::{Arrival, Call, Engine, Event, TestClock, Verdict, ViewportSample};
use exact_scene::{Side, Tables, TextColour};
use exact_style::StyleRead;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, RecvTimeoutError as Woke};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};
#[cfg(unix)]
use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader},
    os::unix::{
        fs::MetadataExt,
        net::{UnixListener, UnixStream},
    },
    sync::atomic::Ordering,
};

/// A copy of the app directory `from` at `to`, without any session's state under `.exact`,
/// for a host whose edits must change its own copy and not the session's files.
pub fn copy_app(from: &Path, to: &Path) -> io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let path = entry?.path();
        let to = to.join(path.file_name().unwrap_or_default());
        match path.is_dir() {
            true if path.ends_with(".exact") => {}
            true => copy_app(&path, &to)?,
            false => drop(std::fs::copy(&path, &to)?),
        }
    }
    Ok(())
}

/// An engine's resolved scene, walked without presenting it, so that reading it moves no
/// revision and no checkpoint. The session reads a style on its own engine from it, as a
/// host reads one from the scene it presents (LLP 1172.025 A2a).
pub trait Resolved {
    /// Ordinary and collection-backed sessions read the same committed engine state.
    fn read_engine(&self) -> &CoreEngine;
    fn state(&self, paths: &[String]) -> Result<Vec<String>, String> {
        self.read_engine().state(paths)
    }
    fn state_schema(&self) -> Result<String, String> {
        self.read_engine().state_schema()
    }
    fn test_value(&self, path: &str) -> Result<api::TestValue, String> {
        test_value::read(self.read_engine(), path)
    }
    fn test_matches(&self, path: &str, comparison: &api::TestComparison) -> Result<(), String> {
        test_value::compare(self.read_engine(), path, comparison)
    }
    fn test_failure(&self, work: &state::Seen) -> Result<Option<api::TestFailure>, String> {
        Ok(test_value::failure(self.read_engine(), work))
    }
    fn screen(&self) -> Result<Vec<String>, String> {
        self.read_engine().screen()
    }
    fn test_focus(&self) -> Result<Option<u32>, String> {
        Ok(self.read_engine().authored_focus())
    }
    /// Read a mounted drag source without initiating a gesture.
    fn drag_offer(&self, node: u32) -> Result<Vec<exact_core_engine::Offered>, String> {
        self.read_engine().offered(node)
    }
    /// The controls with this accessible name that a person could press now.
    fn named(&self, name: &str) -> Result<Vec<u32>, String> {
        self.read_engine().named_controls(name)
    }
    /// The name, the button and whether it is disabled, of each action offered on this node.
    fn element_actions(&self, node: u32) -> Result<Vec<(String, u32, bool)>, String> {
        let actions = self.read_engine().element_actions(node)?;
        Ok((actions.into_iter().map(|a| (a.name, a.button, a.disabled))).collect())
    }
    /// The scene as a whole snapshot would carry it; none before the app has a root.
    fn resolved(&self) -> Result<Option<Tables>, String> {
        self.read_engine().walk()
    }
    /// How far each scrolled container's content has travelled across and down, by node.
    /// The scene holds no offset, and a hostless session has no platform to ask.
    fn scroll_offsets(&self) -> Vec<(u32, [f64; 2])> {
        self.read_engine().scroll_offsets()
    }
    fn style_trace(
        &mut self,
        node: u32,
        property: &str,
    ) -> Result<exact_style_api::StyleTrace, String>;
}

/// An engine's app calls (LLP 1172.005 E20), which the session asks its carrier.
pub trait Carries: Engine {
    /// Change one host fact for an authored test.
    fn test_preference(&mut self, name: &str, value: &str) -> Verdict;
    /// Set the virtual MIDI ports, deliver a batch or look for a queued message.
    /// Only a look can answer `false`.
    fn test_midi(&mut self, _: &api::TestMidi) -> Result<bool, String> {
        Err("No authored MIDI host".into())
    }
    /// Read the app's data source again, after it woke. Whether any resource asked.
    fn reread(&mut self) -> bool;
    /// Refresh specific named app sources, or all app sources when `sources` is empty.
    fn refresh_sources(&mut self, _sources: &[&str]) -> bool {
        self.reread()
    }
    /// Opens a compiled-code stream (`latest-value` or `every-value` / lossless).
    fn open_compiled_stream(&mut self, _cap: &Self::Capability, _lossless: bool) -> Verdict {
        Verdict::AppRefused
    }
    /// Publishes one plan-encoded compiled stream sample.
    fn publish_compiled_stream_value(
        &mut self,
        _cap: &Self::Capability,
        _sequence: u64,
        _bytes: &[u8],
    ) -> Verdict {
        Verdict::AppRefused
    }
    /// Publishes one IBSL v1 table sample without copying.
    fn publish_compiled_stream_table(
        &mut self,
        _cap: &Self::Capability,
        _sequence: u64,
        _table: &exact_engine_api::SharedBytes,
    ) -> Verdict {
        Verdict::AppRefused
    }
    /// Publishes one raw `Bytes` sample without copying.
    fn publish_compiled_stream_bytes(
        &mut self,
        _cap: &Self::Capability,
        _sequence: u64,
        _bytes: &exact_engine_api::SharedBytes,
    ) -> Verdict {
        Verdict::AppRefused
    }
    /// Finishes an open compiled stream cleanly.
    fn finish_compiled_stream(&mut self, _cap: &Self::Capability) -> Verdict {
        Verdict::AppRefused
    }
    /// Read `persist` state from `store` at the first open, as a relaunched app does.
    fn keep_settings(&mut self, _store: std::sync::Arc<dyn exact_core_plan::RootSettings>) {}
    /// Ask again who is signed in. Whether any resource asked.
    fn reread_account(&mut self) -> bool {
        false
    }
    /// Give an authored test's window the `restore` states of `record`. One that the engine
    /// refuses leaves the declared values.
    fn restore_window(&mut self, _record: &str) {}
    /// Give root states these values in one turn.
    fn settle_window(&mut self, _writes: Vec<(exact_plan::SlotsId, exact_plan::Value)>) {}
    /// Name who is signed in to an authored test's window, or nobody with `""`.
    fn name_window_account(&mut self, _account: &str) {}
    /// Drain the calls released since the last drain.
    fn take_calls(&mut self) -> Vec<Call<Self::Capability>>;
    /// Dispatch a development carrier's typing and report the accepting field's policy.
    fn dispatch_type(&mut self, test_id: &str, text: String) -> Result<Option<bool>, Verdict>;
    fn test_stream(&mut self, cap: &Self::Capability, event: &StreamTurn) -> Verdict;
    fn stream_changes(&mut self, _replay_one: bool) -> Verdict {
        Verdict::AppRefused
    }
    fn test_clock(&mut self, step: TestClock) -> Result<Option<TestClock>, String>;
    /// Commit an authored size, fold and safe area in one layout transaction.
    fn test_viewport(&mut self, sample: ViewportSample) -> Verdict;
    /// Execute an ordinary journaled event and restore its original recording.
    fn replay_event(
        &mut self,
        event: Event,
        arrival: Option<Arrival>,
        admitted_observation: bool,
    ) -> Verdict;
    /// Replay a captured wake already admitted by the journal's original engine.
    fn replay_clock_step(&mut self, firing: &exact_engine_api::ClockFiring) -> Verdict;
    /// Retire presentation effects from the journal before admitting live input.
    fn finish_journal_replay(&mut self) -> bool;
    /// Current scene document generation for non-dialog journal replay continuity.
    fn scene_generation(&self) -> Option<u32> {
        None
    }
    /// Restore a session's scene document generation on a fresh replay engine before opening.
    fn restore_scene_generation(&mut self, _generation: u32) {}
    /// Save an admitted reply before its body moves to the runner.
    fn deliver_recorded(
        &mut self,
        capability: &Self::Capability,
        reply: exact_engine_api::Reply,
        admitted: impl FnOnce(&exact_engine_api::Reply),
    ) -> Result<Verdict, Verdict>;
    /// Deliver what the partition's writer answered since the last wake; nothing for an
    /// engine with no origin collection.
    fn collected(&mut self) {}
    /// Whether the partition's writer still has to answer posted work.
    fn collection_waits(&self) -> bool {
        false
    }
    /// A verification fork has no session loop to pump its private writer.
    fn settle_collection(&mut self) -> Result<(), String> {
        Ok(())
    }
    /// Why this engine can be neither rebuilt nor have its app's sources edited, if it
    /// cannot: every such operation is answered with it before anything moves.
    fn fixed(&self) -> Option<&'static str> {
        None
    }
    /// Construct a fresh replay engine from `app` with explicit session overlays, preserving the
    /// engine's session id, when supported.
    fn from_session(
        &self,
        _session: &mut contract::CompileSession,
        _app: &Path,
    ) -> Option<Result<Self, String>>
    where
        Self: Sized,
    {
        None
    }
    /// Replay a `SetToken` design edit inside an explicit [`contract::CompileSession`].
    fn replay_design_token(
        &mut self,
        _session: &mut contract::CompileSession,
        _name: &str,
        _value: &str,
    ) -> Option<Result<Vec<String>, Verdict>> {
        None
    }
    /// End the engine's outside work before the session answers its close: what it left
    /// of the edits the app took; nothing, at once, for an engine with no origin
    /// collection.
    fn end(&mut self) -> api::Ended {
        api::Ended::default()
    }
}

impl Carries for CoreEngine {
    fn test_stream(&mut self, cap: &Self::Capability, event: &StreamTurn) -> Verdict {
        CoreEngine::stream_turn(self, cap, event)
    }

    fn stream_changes(&mut self, replay_one: bool) -> Verdict {
        CoreEngine::stream_changes(self, replay_one)
    }

    fn test_clock(&mut self, step: TestClock) -> Result<Option<TestClock>, String> {
        CoreEngine::test_clock(self, step)
    }

    fn test_preference(&mut self, name: &str, value: &str) -> Verdict {
        CoreEngine::test_preference(self, name, value)
    }
    fn test_midi(&mut self, action: &api::TestMidi) -> Result<bool, String> {
        match action {
            api::TestMidi::Prefer {
                state,
                inputs,
                outputs,
            } => self.prefer_midi(state.as_deref(), inputs.as_deref(), outputs.as_deref())?,
            api::TestMidi::Receive { input, packets } => self.deliver_midi(input, packets)?,
            api::TestMidi::Sent { output, data, at } => return self.sent_midi(output, data, *at),
        }
        Ok(true)
    }

    fn collected(&mut self) {
        self.sync_auth_fence();
    }

    fn collection_waits(&self) -> bool {
        self.kept_storage_waits()
    }

    fn reread(&mut self) -> bool {
        self.refresh_app_sources()
    }

    fn refresh_sources(&mut self, sources: &[&str]) -> bool {
        if sources.is_empty() {
            self.refresh_app_sources()
        } else {
            self.refresh_terminal_sources(sources).unwrap_or(false)
        }
    }

    fn open_compiled_stream(&mut self, cap: &Self::Capability, lossless: bool) -> Verdict {
        CoreEngine::open_stream_read(self, cap, lossless)
    }

    fn publish_compiled_stream_value(
        &mut self,
        cap: &Self::Capability,
        sequence: u64,
        bytes: &[u8],
    ) -> Verdict {
        CoreEngine::publish_stream_value_bytes(self, cap, sequence, bytes)
    }

    fn publish_compiled_stream_table(
        &mut self,
        cap: &Self::Capability,
        sequence: u64,
        table: &exact_engine_api::SharedBytes,
    ) -> Verdict {
        CoreEngine::publish_stream_table(self, cap, sequence, table)
    }

    fn publish_compiled_stream_bytes(
        &mut self,
        cap: &Self::Capability,
        sequence: u64,
        bytes: &exact_engine_api::SharedBytes,
    ) -> Verdict {
        CoreEngine::publish_stream_bytes(self, cap, sequence, bytes)
    }

    fn finish_compiled_stream(&mut self, cap: &Self::Capability) -> Verdict {
        CoreEngine::finish_actor_read(self, cap)
    }

    fn test_viewport(&mut self, sample: ViewportSample) -> Verdict {
        self.resize_with_sample(sample)
    }

    fn dispatch_type(&mut self, test_id: &str, text: String) -> Result<Option<bool>, Verdict> {
        self.type_from_host(test_id, text)
    }

    fn replay_event(
        &mut self,
        event: Event,
        arrival: Option<Arrival>,
        admitted_observation: bool,
    ) -> Verdict {
        CoreEngine::replay_journal_event(self, event, arrival, admitted_observation)
    }

    fn replay_clock_step(&mut self, firing: &exact_engine_api::ClockFiring) -> Verdict {
        CoreEngine::replay_clock_step(self, firing)
    }

    fn finish_journal_replay(&mut self) -> bool {
        CoreEngine::finish_journal_replay(self)
    }

    fn from_session(
        &self,
        session: &mut contract::CompileSession,
        app: &Path,
    ) -> Option<Result<Self, String>> {
        let entry = crate::test_driver::entry(app);
        let id = self.session();
        Some(
            exact_core_engine::Compiled::with_session(session, &entry)
                .and_then(|compiled| exact_core_engine::CoreEngine::compiled(&compiled, id)),
        )
    }

    fn replay_design_token(
        &mut self,
        session: &mut contract::CompileSession,
        name: &str,
        value: &str,
    ) -> Option<Result<Vec<String>, Verdict>> {
        Some(CoreEngine::replay_design_token(self, session, name, value))
    }

    fn scene_generation(&self) -> Option<u32> {
        Some(CoreEngine::scene_generation(self))
    }

    fn restore_scene_generation(&mut self, generation: u32) {
        CoreEngine::restore_scene_generation(self, generation)
    }

    fn keep_settings(&mut self, store: std::sync::Arc<dyn exact_core_plan::RootSettings>) {
        self.set_root_settings(store)
    }

    fn reread_account(&mut self) -> bool {
        self.refresh_account()
    }

    fn restore_window(&mut self, record: &str) {
        let _ = self.restore_window_record(record);
    }

    fn settle_window(&mut self, writes: Vec<(exact_plan::SlotsId, exact_plan::Value)>) {
        self.settle_root_state(writes);
    }

    fn name_window_account(&mut self, account: &str) {
        self.set_window_account(account);
    }

    fn take_calls(&mut self) -> Vec<Call<Self::Capability>> {
        CoreEngine::take_test_calls(self)
    }

    fn deliver_recorded(
        &mut self,
        capability: &Self::Capability,
        reply: exact_engine_api::Reply,
        admitted: impl FnOnce(&exact_engine_api::Reply),
    ) -> Result<Verdict, Verdict> {
        CoreEngine::deliver_recorded(self, capability, reply, admitted)
    }
}

impl Resolved for CoreEngine {
    fn style_trace(
        &mut self,
        node: u32,
        property: &str,
    ) -> Result<exact_style_api::StyleTrace, String> {
        StyleRead::style_trace(self, node, property)
    }
    fn read_engine(&self) -> &CoreEngine {
        self
    }
}

/// The value `property` resolves to on `node` in a scene's tables: `#rrggbbaa` for
/// `text_color`, in the light scheme; `<n>px` for `row_gap`, the space the scene leaves
/// between the node's first two children; none where the node sets or has none.
pub fn resolved(scene: &Tables, node: u32, property: &str) -> Result<Option<String>, String> {
    let item = |n: u32| scene.items.iter().find(|i| i.node.node == n);
    match property {
        "text_color" => {
            let row = TextColour::of(&scene.sides).get(&u64::from(node));
            Ok(row.map(|(c, _)| format!("#{:08x}", c.light)))
        }
        "row_gap" => {
            let children = item(node).map_or(&[][..], |i| &i.children[..]);
            let mut frames = children.iter().filter_map(|&c| item(c)).map(|i| i.node);
            Ok(match (frames.next(), frames.next()) {
                (Some(a), Some(b)) => Some(format!("{}px", b.y - (a.y + a.height))),
                _ => None,
            })
        }
        _ => Err(format!(
            "no property `{property}` is read; read `text_color` or `row_gap`"
        )),
    }
}

fn fnv1a(start: u64, bytes: &[u8]) -> u64 {
    bytes
        .iter()
        .fold(start, |h, b| (h ^ *b as u64).wrapping_mul(0x0100_0000_01b3))
}

/// FNV-1a, continued from `from` (zero starts it).
pub(crate) fn digest(from: u64, bytes: &[u8]) -> u64 {
    const BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    fnv1a(if from == 0 { BASIS } else { from }, bytes)
}

/// FNV-1a over formatted text without allocating an intermediate `String`.
pub(crate) fn digest_fmt(from: u64, args: std::fmt::Arguments<'_>) -> u64 {
    struct Hasher(u64);
    impl std::fmt::Write for Hasher {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            self.0 = fnv1a(self.0, s.as_bytes());
            Ok(())
        }
    }
    let mut hasher = Hasher(digest(from, b""));
    std::fmt::Write::write_fmt(&mut hasher, args).expect("writing to the digest cannot fail");
    hasher.0
}

pub enum Started {
    /// This call started the session; it runs until a client closes it.
    New(Handle),
    /// A session already answers at that directory.
    Attached,
}

pub struct Handle {
    threads: Vec<JoinHandle<()>>,
    inbox: mpsc::Sender<Msg>,
}

impl Handle {
    /// Block until the session has closed.
    pub fn join(self) {
        for thread in self.threads {
            thread.join().expect("a session thread panicked");
        }
    }

    /// Answer yes or no about the host journal's retained entries. Never return their contents.
    #[doc(hidden)]
    pub fn check_host_journal(&self, host: &str, index: usize, sample: &str) -> Result<(), String> {
        let (tell, answer) = mpsc::channel();
        self.inbox
            .send(Msg::CheckHostJournal(
                host.into(),
                index,
                sample.into(),
                tell,
            ))
            .map_err(|_| "the session ended before checking its host journal")?;
        answer
            .recv()
            .map_err(|_| "the session did not check its host journal")?
            .map_err(str::to_owned)
    }
}

/// Start or attach to a session with its own restore authority.
pub fn start<E, F>(dir: &Path, make: F) -> Result<Started, String>
where
    E: Carries + Resolved + Provenance + 'static,
    F: Fn() -> Result<E, String> + Send + 'static,
{
    start_with(dir, make, Hosts::default())
}

/// Start a private engine session for the interim host.
#[doc(hidden)]
pub use start as embed;

/// Start a session holding the hosts `hosts` launches. Under `<app>/.exact`, it acts for
/// `<app>` and keeps the design file its edits write so it can restore earlier checkpoints.
pub fn start_with<E, F>(dir: &Path, make: F, hosts: Hosts) -> Result<Started, String>
where
    E: Carries + Resolved + Provenance + 'static,
    F: Fn() -> Result<E, String> + Send + 'static,
{
    let app = dir
        .parent()
        .filter(|p| p.ends_with(".exact"))
        .and_then(Path::parent);
    start_for(app, dir, make, hosts)
}

/// Start with an explicit app, independently of where the session keeps its state.
pub fn start_for<E, F>(
    app: Option<&Path>,
    dir: &Path,
    make: F,
    hosts: Hosts,
) -> Result<Started, String>
where
    E: Carries + Resolved + Provenance + 'static,
    F: Fn() -> Result<E, String> + Send + 'static,
{
    begin(app, dir, hosts, move |begun, ready| {
        let live = begun
            .prepare_dir()
            .and_then(|()| make())
            .map(|engine| begun.live(engine, Box::new(make), None));
        begun.started(ready, live);
    })
}

/// What a session's thread starts with, before it has an engine.
struct Begun {
    app: Option<PathBuf>,
    verifier: Option<Verifier>,
    test_faults: Option<test_faults::Faults>,
    test_window: Option<Arc<test_driver::Settings>>,
    compile_mode: CompileMode,
    dir: PathBuf,
    hosts: Hosts,
    inbox: mpsc::Receiver<Msg>,
    tell: mpsc::Sender<Msg>,
    #[cfg(unix)]
    ending: Option<Ending>,
}

impl Begun {
    fn prepare_dir(&self) -> Result<(), String> {
        (|| {
            std::fs::create_dir_all(&self.dir)?;
            if let Some(app) = self
                .app
                .as_deref()
                .filter(|app| under_session_root(app, &self.dir))
            {
                ignore_session_root(&app.join(".exact"))?;
            }
            Ok::<_, io::Error>(())
        })()
        .map_err(|error| format!("{}: {error}", self.dir.display()))
    }

    fn live<E: Carries + Resolved + Provenance + 'static>(
        &self,
        engine: E,
        make: Box<dyn Fn() -> Result<E, String>>,
        carried: Option<carried::Hostless>,
    ) -> Live {
        let name = self.dir.file_name().unwrap_or_default().to_string_lossy();
        let mut state =
            state::State::with_lazy_sources(engine, make, self.app.as_deref(), name.into_owned());
        state.mode = self.compile_mode;
        if let CompileMode::Development | CompileMode::DevelopmentFor(_) = self.compile_mode {
            state.read_sources();
        }
        if let Some(faults) = &self.test_faults {
            state.enable_test_work(&faults.lock());
        }
        state.test_window.clone_from(&self.test_window);
        state.board_config = Some((self.dir.join("board"), self.hosts.clone()));
        Box::new(Local {
            state,
            carried,
            key: 0,
        })
    }

    fn started(self, ready: Ready, local: Result<Live, String>) {
        let _ = ready.send(local.as_ref().map(|_| ()).map_err(Clone::clone));
        if let Ok(live) = local {
            serve(self, Some(live), None);
        }
    }
}

// Only engine work crosses this boundary. The first such request selects
// ordinary or collection storage without replacing the resident or its hosts.
type Live = Box<dyn SessionEngine>;
type Deferred = dyn Fn(&Begun) -> Result<Live, String>;

trait SessionEngine {
    fn turns(&self) -> u64;
    fn checkpoint(&self) -> String;
    fn fixed(&self) -> Option<&'static str>;
    fn handle(&mut self, op: Op) -> Result<api::Answer, Refused>;
    fn admit_wait(&mut self, until: &api::Until) -> Result<(), Refused>;
    fn release_data(&mut self, until: &api::Until, faults: &test_faults::Faults);
    fn holds(&mut self, until: &api::Until) -> Result<String, String>;
    fn wake(&mut self, msg: Msg);
    fn settle(&mut self, faults: Option<&test_faults::Faults>) -> bool;
    /// When `settle` can answer differently without a message.
    fn next_quiet(&self) -> Option<Instant>;
    fn close_board(&mut self);
    fn end(&mut self) -> api::Ended;
}

struct Local<E: Engine> {
    state: state::State<E>,
    carried: Option<carried::Hostless>,
    key: u64,
}

impl<E: Carries + Resolved + Provenance> SessionEngine for Local<E> {
    fn turns(&self) -> u64 {
        self.state.turns()
    }
    fn checkpoint(&self) -> String {
        self.state.checkpoint()
    }
    fn fixed(&self) -> Option<&'static str> {
        self.state.engine.fixed()
    }
    fn handle(&mut self, op: Op) -> Result<api::Answer, Refused> {
        self.state.handle(op)
    }
    fn admit_wait(&mut self, until: &api::Until) -> Result<(), Refused> {
        match until {
            api::Until::TestData => {
                if let Some(command) = self.state.engine.read_engine().unpresented_command() {
                    return Err(Refused::new(
                        Code::Engine,
                        format!("{command} needs a native presenter"),
                    ));
                }
                Ok(())
            }
            api::Until::TestState { path, .. } => self
                .state
                .observe_test_value(path)
                .map(drop)
                .map_err(|e| Refused::new(Code::Malformed, e)),
            api::Until::State { read, .. } => self
                .state
                .check_state_schema(read)
                .map_err(|e| Refused::new(Code::Busy, e)),
            _ => Ok(()),
        }
    }
    fn release_data(&mut self, until: &api::Until, faults: &test_faults::Faults) {
        self.state.release_data(until, faults);
    }
    fn holds(&mut self, until: &api::Until) -> Result<String, String> {
        self.state.holds(until)
    }
    fn wake(&mut self, msg: Msg) {
        if matches!(msg, Msg::Collected) {
            self.state.collected();
        } else if let Some(carried) = self.carried.as_mut() {
            carried.begin_pump(true);
            let awaits = |&(epoch, ticket): &_| self.state.awaits(epoch, ticket);
            for ((epoch, ticket), reply) in carried.receive(Duration::ZERO, awaits) {
                self.state.called(epoch, ticket, reply);
            }
            if carried.take_woken() {
                self.state.reread();
            }
            carried.arm(false);
        }
    }
    fn settle(&mut self, faults: Option<&test_faults::Faults>) -> bool {
        if let Some(faults) = faults {
            if let Some(text) = self.state.engine.read_engine().copied_text() {
                faults.lock().copied = Some(text.to_owned());
            }
        }
        // A fixture reply can change state before the presenter stop reaches the driver.
        if faults.is_none()
            || self
                .state
                .engine
                .read_engine()
                .unpresented_command()
                .is_none()
        {
            carried::ask(&mut self.state, &mut self.carried, &mut self.key, faults);
        }
        if let Some(faults) = faults {
            if let Some(command) = self.state.engine.read_engine().unpresented_command() {
                faults
                    .lock()
                    .unpresented_command
                    .get_or_insert_with(|| command.to_owned());
                return true;
            }
        }
        !self.state.waiting_for_calls()
            && !self
                .carried
                .as_ref()
                .is_some_and(carried::Carried::library_busy)
    }
    fn next_quiet(&self) -> Option<Instant> {
        self.carried.as_ref().and_then(carried::Carried::next_quiet)
    }
    fn close_board(&mut self) {
        drop(self.state.board.take());
        if let Some((dir, _)) = &self.state.board_config {
            let _ = std::fs::remove_dir(dir);
        }
    }
    fn end(&mut self) -> api::Ended {
        drop(self.carried.take());
        self.state.engine.end()
    }
}

type Ready = mpsc::Sender<Result<(), String>>;

/// Claim the socket under `dir` and run `body` on the session's thread; it says when the
/// session can answer. Attaches instead when a session already answers there.
fn begin(
    app: Option<&Path>,
    dir: &Path,
    hosts: Hosts,
    body: impl FnOnce(Begun, Ready) + Send + 'static,
) -> Result<Started, String> {
    begin_prepared(app, dir, hosts, |_| Ok(body))
}

/// [`begin`], with `prepare` checking the app before anything is created or claimed.
fn begin_prepared<F>(
    app: Option<&Path>,
    dir: &Path,
    hosts: Hosts,
    prepare: impl FnOnce(Option<&Path>) -> Result<F, String>,
) -> Result<Started, String>
where
    F: FnOnce(Begun, Ready) + Send + 'static,
{
    begin_session(app, dir, hosts, false, prepare)
}

fn begin_session<F>(
    app: Option<&Path>,
    dir: &Path,
    hosts: Hosts,
    private: bool,
    prepare: impl FnOnce(Option<&Path>) -> Result<F, String>,
) -> Result<Started, String>
where
    F: FnOnce(Begun, Ready) + Send + 'static,
{
    let at = |e| format!("{}: {e}", dir.display());
    let dir = canonical_destination(dir).map_err(at)?;
    match dir.metadata() {
        Ok(metadata) if !metadata.is_dir() => {
            return Err(at(io::Error::other("pass a directory for the session")))
        }
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(at(e)),
        _ => {}
    }
    #[cfg(not(unix))]
    if !private {
        return Err("A resident session needs macOS or Linux.".into());
    }
    #[cfg(unix)]
    let path = (!private).then(|| directories::socket_at(&dir));
    #[cfg(unix)]
    if path
        .as_ref()
        .is_some_and(|path| UnixStream::connect(path).is_ok())
    {
        return Ok(Started::Attached);
    }
    let app = app
        .map(|path| {
            path.canonicalize().map_err(|e| {
                format!(
                    "Open app directory {}: {e}; pass an existing app directory",
                    path.display()
                )
            })
        })
        .transpose()?;
    let body = prepare(app.as_deref())?;
    #[cfg(unix)]
    let (ending, listener) = if let Some(path) = path {
        let Some(listener) = claim(&path).map_err(|e| format!("{}: {e}", path.display()))? else {
            return Ok(Started::Attached);
        };
        let paint = hosts
            .carries_in_place_style("web")
            .then(|| Arc::new(paint_requests::Ingress::new(app.as_deref())));
        let closed = Arc::new(AtomicBool::new(false));
        let ending = Ending(closed.clone(), path);
        let listen = move |calls| connection::accept(listener, calls, closed, paint);
        (Some(ending), Some(listen))
    } else {
        (None, None)
    };
    let (calls, inbox) = mpsc::channel::<Msg>();
    let (ready, built) = mpsc::channel();
    let begun = Begun {
        app,
        verifier: None,
        test_faults: None,
        test_window: None,
        compile_mode: CompileMode::Development,
        dir,
        hosts,
        inbox,
        tell: calls.clone(),
        #[cfg(unix)]
        ending,
    };
    let actor = std::thread::spawn(move || body(begun, ready));
    built
        .recv()
        .map_err(|_| "the engine panicked".to_string())??;
    let mut threads = Vec::new();
    threads.push(actor);
    #[cfg(unix)]
    if let Some(listen) = listener {
        let inbox = calls.clone();
        threads.push(std::thread::spawn(move || listen(inbox)));
    }
    let handle = Handle {
        threads,
        inbox: calls,
    };
    Ok(Started::New(handle))
}

/// Bind under a name of this call's own, then link the socket's name to it. A link fails
/// when the name exists, so of two starts one serves and the other attaches. A name no
/// session answers is removed, if it is still the file that did not answer, and tried again.
#[cfg(unix)]
fn claim(path: &Path) -> io::Result<Option<UnixListener>> {
    let nanos = (SystemTime::UNIX_EPOCH.elapsed()).map_or(0, |d| d.subsec_nanos());
    let own = path.with_extension(format!("{}.{nanos}", std::process::id()));
    let listener = UnixListener::bind(&own)?;
    let inode = || std::fs::symlink_metadata(path).map(|m| m.ino()).ok();
    let claimed = loop {
        match std::fs::hard_link(&own, path) {
            Ok(()) => break Ok(Some(listener)),
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => break Err(e),
            Err(_) if UnixStream::connect(path).is_ok() => break Ok(None),
            Err(_) => {
                let dead = inode();
                if UnixStream::connect(path).is_err() && dead.is_some() && inode() == dead {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
    };
    let _ = std::fs::remove_file(&own);
    claimed
}

/// The actor's end, however it ends: the socket goes, so the next start begins a session
/// instead of attaching to a dead one, and the accept loop is woken to see it closed.
#[cfg(unix)]
struct Ending(Arc<AtomicBool>, PathBuf);

#[cfg(unix)]
impl Drop for Ending {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
        let _ = UnixStream::connect(&self.1);
        let _ = std::fs::remove_file(&self.1);
    }
}

enum Msg {
    #[cfg(test)]
    CheckFolders(Instant),
    Opened(String, Box<hosts::Running>, api::OpenVerdict, Instant),
    /// A verify's handle, and its receipt as the handle's verdict.
    Verified(String, api::OpenVerdict, Instant),
    Call(u64, Result<Op, Refused>, mpsc::Sender<Reply>),
    Edit(
        u64,
        String,
        paint_requests::Edit,
        mpsc::Sender<Reply>,
        Arc<paint_requests::Permit>,
    ),
    Close(Closing),
    #[cfg(unix)]
    Attach(usize, UnixStream),
    /// A client has gone, and the owner of what it attached.
    #[cfg(unix)]
    Detach(usize, Option<u32>),
    /// What the carrier of this generation said.
    Carried,
    /// The partition's writer queued an answer.
    Collected,
    /// A hosted carrier's mailbox is ready. The tag identifies this attachment.
    Hosted(Arc<str>, Arc<()>),
    CheckHostJournal(
        String,
        usize,
        String,
        mpsc::Sender<Result<(), &'static str>>,
    ),
}

fn is_web(name: &str) -> bool {
    name.split('#').next() == Some("web")
}

fn is_ios(name: &str) -> bool {
    name.split('#').next() == Some("ios")
}

/// The platform by this name, if `use … by platform` can name it.
pub fn platform(name: &str) -> Option<&'static str> {
    let mut known = contract::MODULE_TARGETS.iter().copied();
    known.find(|&known| known == name)
}

/// The target whose files a page on `host` is built from.
fn target_of(host: &str) -> Option<&'static str> {
    platform(host.split('#').next()?)
}

fn carry(
    app: &Path,
    starts: Result<Starts, String>,
    tell: mpsc::Sender<Msg>,
    faults: Option<&test_faults::Faults>,
    mode: CompileMode,
) -> carried::Hostless {
    let carrier = carried::for_process(app, starts, faults, mode);
    carried::arm_session(&carrier, tell);
    carrier
}

/// Ask a session to close, by its directory: what its end left unsaved of the edits the app
/// took for its origin collection, nothing for a clean close.
pub fn close(dir: &Path) -> Result<api::Ended, Refused> {
    let client =
        client::Client::connect(dir).map_err(|e| Refused::new(Code::Closed, e.to_string()));
    close_client(&client?)
}

fn close_client(client: &client::Client) -> Result<api::Ended, Refused> {
    client.call(Op::Close).map(|answer| match answer {
        api::Answer::Unsaved { ended, .. } => ended,
        _ => api::Ended::default(),
    })
}

/// What a run on a session gives once [`close`] ended it: the run's own failure first, then
/// the close's refusal, then one failure if the end left an edit unsaved, which gives the
/// count and says each way as `exact close` says it. Beside a value, what the end said that
/// loses nothing the person did (a served reply not known stored, a store that refused its
/// close), each sentence as `exact close` says it, for the run's output: it fails nothing.
pub fn after_close<T>(
    run: Result<T, String>,
    closed: Result<api::Ended, String>,
) -> Result<(T, Vec<String>), String> {
    let value = run?;
    let left = closed?;
    let (warnings, ways): (Vec<_>, Vec<_>) = cli::not_saved(&left)
        .into_iter()
        .partition(|d| d.severity == exact_diag::Severity::Warning);
    if left.unsaved == 0 {
        let msgs = warnings
            .into_iter()
            .map(|d| match d.lost {
                Some(lost) => format!("{}: {lost}", d.message),
                None => d.message,
            })
            .collect();
        return Ok((value, msgs));
    }
    let ways: Vec<_> = ways.into_iter().map(|d| d.message).collect();
    let edits = if left.unsaved == 1 { "edit" } else { "edits" };
    Err(format!(
        "the session closed with {} {edits} unsaved: {}",
        left.unsaved,
        ways.join("; ")
    ))
}

/// The engine for an app directory, as the session kept under `dir` builds it, once and at
/// each reopen. Every capability it mints carries an identity drawn when the session starts
/// and kept across its reopens, so no other session, of this app or another, accepts its
/// completions (LLP 1172.025 A7).
pub fn core_engine_for(app: &Path, dir: &Path) -> impl Fn() -> Result<CoreEngine, String> + Send {
    core_engine_for_session(app, session_identity(dir), None)
}

/// Mint a non-zero session identity for a host capture directory, kept across candidate
/// rebuilds of that host so old capabilities remain distinguishable as stale generations.
pub fn session_identity(dir: &Path) -> u64 {
    let dir = digest(0, dir.as_os_str().as_encoded_bytes());
    let now = format_args!("{:?}", (std::process::id(), SystemTime::now()));
    (digest_fmt(dir, now) >> 1) | 1
}

/// An engine maker whose compile and checkpoint replay run on a private capture.
pub fn core_engine_for_capture(
    app: &Path,
    dir: &Path,
    host: &'static str,
) -> impl Fn() -> Result<CoreEngine, String> + Send {
    core_engine_for_session(app, session_identity(dir), Some(host))
}

/// [`core_engine_for_capture`] reusing an existing capture's session identity across candidate
/// launches.
pub fn core_engine_for_capture_session(
    app: &Path,
    session: u64,
    host: &'static str,
) -> impl Fn() -> Result<CoreEngine, String> + Send {
    core_engine_for_session(app, session, Some(host))
}

fn core_engine_for_session(
    app: &Path,
    session: u64,
    host: Option<&'static str>,
) -> impl Fn() -> Result<CoreEngine, String> + Send {
    let app = app.to_owned();
    let mode = CompileMode::development(host.and_then(target_of));
    move || {
        let compiled = mode.compiled_with_refusal(&app, |error| match host {
            Some(h) => edit::compile_refusal(error, &app, Some(h))
                .message()
                .to_owned(),
            None => error.to_string(),
        })?;
        CoreEngine::compiled(&compiled, session)
    }
}

/// The engine for an app directory, with an app-derived session identity and its own
/// reply generation.
pub fn core_engine(app: &Path) -> Result<CoreEngine, String> {
    CoreEngine::from_app(&app.join("app.contract"), identity(app))
}

/// [`core_engine`] for an app whose plan has an app source: the engine that issues its calls.
pub use core_engine as calling;

fn identity(app: &Path) -> u64 {
    (digest(0, app.as_os_str().as_encoded_bytes()) >> 1) | 1
}
