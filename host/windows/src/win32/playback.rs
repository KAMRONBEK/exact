//! Each MTA worker owns one player. Release the mailbox lock before calling
//! a decoder or delivering a Contract event.
#[path = "../audio.rs"]
mod audio;
#[cfg(feature = "video-feed")]
#[path = "cuts.rs"]
mod cuts;
#[cfg(feature = "video-feed")]
#[path = "network.rs"]
mod network;
#[cfg(feature = "video-feed")]
#[path = "../opening.rs"]
mod opening;
#[path = "parts.rs"]
mod parts;
#[path = "../players.rs"]
mod players;
#[path = "video.rs"]
mod video;

use crate::{AudioEvent, AudioTrack, Display, MediaFiles, Sources};
pub(super) use audio::{button, media_key, Target};
pub(crate) use audio::{Admission, Status};
use audio::{Sample, State};
#[cfg(feature = "video-feed")]
pub(super) use network::Rates;
use players::Video;
pub(super) use players::{Playback, Players};
use std::{
    sync::{mpsc, Arc, Mutex},
    thread,
    time::Duration,
};
use windows::{
    core::{Error, IInspectable, Result, HSTRING},
    Foundation::{TimeSpan, TypedEventHandler},
    Media::{
        Core::MediaSource,
        Playback::{MediaPlaybackSession, MediaPlayer},
    },
    Storage::Streams::IRandomAccessStream,
    Win32::{System::WinRT::*, UI::Shell::SHCreateMemStream},
};

impl Playback {
    pub(super) fn start<'scope>(
        scope: &'scope thread::Scope<'scope, '_>,
        handle: usize,
        files: MediaFiles,
        timed: bool,
        seekable: bool,
        #[cfg(feature = "video-feed")] rates: network::Rates,
        wake: impl Fn() + Send + Sync + 'static,
        publish: impl Fn(Option<bool>) + Send + 'scope,
    ) -> Self {
        let (signal, incoming) = mpsc::sync_channel(1);
        let signal = Arc::new(signal);
        // The open callback must not keep the worker alive after the window closes.
        let opened = Arc::downgrade(&signal);
        let state = Arc::new(Mutex::new(State::default()));
        state.lock().unwrap().timed = timed;
        state.lock().unwrap().seekable = seekable;
        let shared = state.clone();
        let wake = Arc::new(wake);
        scope.spawn(move || {
            let runtime = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
            let mut current = None;
            #[cfg(feature = "video-feed")]
            let mut pending: Option<opening::Opening<Result<network::Opened>>> = None;
            #[cfg(feature = "video-feed")]
            let mut editing: Option<opening::Opening<Result<cuts::Opened>>> = None;
            loop {
                // SeekCompleted carries no token. A lost acknowledgment
                // retires this decoder before another seek can start.
                let started = shared.lock().unwrap().seeking();
                if let Some(at) = started {
                    let left = Duration::from_secs(5).saturating_sub(at.elapsed());
                    match incoming.recv_timeout(left) {
                        Ok(()) => (),
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            let mut state = shared.lock().unwrap();
                            let load = state.load;
                            if state.seeking() == started && state.complete(load, AudioEvent::Error)
                            {
                                drop(state);
                                current = None;
                                wake();
                            }
                            continue;
                        }
                    }
                } else if incoming.recv().is_err() {
                    break;
                }
                let (load, track, video, part) = {
                    let state = shared.lock().unwrap();
                    (state.load, state.track.clone(), state.video, state.part)
                };
                if current.as_ref().is_some_and(|p: &Player| p.load != load) {
                    current = None;
                }
                #[cfg(feature = "video-feed")]
                opening::Opening::retire(
                    &mut pending,
                    track.as_ref().is_some_and(|t| t.paused && part.is_none()),
                );
                #[cfg(feature = "video-feed")]
                opening::Opening::retire(&mut editing, false);
                let Some(track) = track else {
                    publish(None);
                    continue;
                };
                if current.is_none() && shared.lock().unwrap().over(load) {
                    continue;
                }
                let mailbox = shared.clone();
                let notify = wake.clone();
                let finish = Arc::new(move |event| {
                    if mailbox.lock().unwrap().complete(load, event) {
                        notify();
                    }
                });
                let latest =
                    |state: &State| state.load == load && state.track.as_ref() == Some(&track);
                let result = match &mut current {
                    Some(active) => (|| {
                        if let Some(part) = part.filter(|_| active.parts.is_none()) {
                            active.player.Pause()?;
                            let parts = parts::Parts::attach(&active.player, part, opened.clone())?;
                            shared.lock().unwrap().attached(load, parts.start());
                            active.parts = Some(parts);
                        }
                        active.update(&shared, wake.as_ref())
                    })(),
                    None if track.paused && part.is_none() => Ok(()),
                    None => runtime.clone().and_then(|_| {
                        let local = || {
                            files.source(&track.source, video, || {
                                shared.lock().unwrap().reader(load)
                            })
                        };
                        #[cfg(not(feature = "video-feed"))]
                        let source = local()?;
                        #[cfg(feature = "video-feed")]
                        let mut stream = None;
                        #[cfg(feature = "video-feed")]
                        let mut preview = None;
                        #[cfg(feature = "video-feed")]
                        let list = {
                            let state = shared.lock().unwrap();
                            if state.load != load {
                                return Ok(());
                            }
                            state.cuts.as_ref().map(|p| p.list.clone())
                        };
                        #[cfg(feature = "video-feed")]
                        let mut part = part;
                        #[cfg(feature = "video-feed")]
                        let source = match list {
                            Some(list) => {
                                let Some(movie) = opening::Opening::poll(
                                    &mut editing,
                                    || shared.lock().unwrap().reader(load),
                                    &opened,
                                    || cuts::open(files.clone(), track.source.clone(), list),
                                )
                                .transpose()?
                                else {
                                    return Ok(());
                                };
                                let mut state = shared.lock().unwrap();
                                if state.load != load {
                                    drop(state);
                                    let _ = movie.source.Close();
                                    return Ok(());
                                }
                                part = Some(state.install_cuts(movie.clock));
                                preview = Some(movie.preview);
                                movie.source
                            }
                            None if video && files.remote(&track.source) => {
                                let start = {
                                    let state = shared.lock().unwrap();
                                    network::Start {
                                        room: state.bounds(),
                                        best: state.best,
                                        speed: state.speed(),
                                        rates: rates.clone(),
                                    }
                                };
                                let Some(opened) = opening::Opening::poll(
                                    &mut pending,
                                    || shared.lock().unwrap().reader(load),
                                    &opened,
                                    || network::open(track.source.clone(), start),
                                )
                                .transpose()?
                                else {
                                    return Ok(());
                                };
                                if !latest(&shared.lock().unwrap()) {
                                    let _ = opened.source.Close();
                                    return Ok(());
                                }
                                stream = opened.stream;
                                opened.source
                            }
                            _ => local()?,
                        };
                        #[cfg(feature = "video-feed")]
                        let timed = timed && preview.is_none();
                        let mut reader = None;
                        let mut parts = None;
                        let (mailbox, signal) = (shared.clone(), opened.clone());
                        let stop = Arc::new(move |event| {
                            if mailbox.lock().unwrap().stop(load, event) {
                                if let Some(tx) = signal.upgrade() {
                                    let _ = tx.try_send(());
                                }
                            }
                        });
                        let mut active = Player::open(load, source, stop, |player| {
                            if timed {
                                listen(player, load, &shared, &wake, seekable && part.is_none())?;
                            }
                            if let Some(part) = part {
                                parts = Some(parts::Parts::attach(player, part, opened.clone())?);
                            }
                            if video {
                                reader = Some(video::attach(
                                    player,
                                    load,
                                    shared.clone(),
                                    opened.clone(),
                                    handle,
                                    wake.clone(),
                                )?);
                            }
                            if video || shared.lock().unwrap().pending_rate(load).is_some() {
                                let signal = opened.clone();
                                let opening = shared.clone();
                                let reject = finish.clone();
                                let ready = TypedEventHandler::<MediaPlayer, IInspectable>::new(
                                    move |sender, _| {
                                        if video
                                            && sender
                                                .as_ref()
                                                .is_none_or(|p| video::dimensions(p).is_err())
                                        {
                                            reject(AudioEvent::Error);
                                        } else if opening.lock().unwrap().validated(load) {
                                            if let Some(tx) = signal.upgrade() {
                                                let _ = tx.try_send(());
                                            }
                                        }
                                        Ok(())
                                    },
                                );
                                player.MediaOpened(&ready)?;
                            }
                            Ok(())
                        })?;
                        #[cfg(feature = "video-feed")]
                        {
                            active.stream = stream;
                            active.preview = preview;
                        }
                        active.reader = reader;
                        active.parts = parts;
                        active.update(&shared, wake.as_ref())?;
                        current = Some(active);
                        Ok(())
                    }),
                };
                if result.is_err() {
                    current = None;
                    finish(AudioEvent::Error);
                }
                let mut state = shared.lock().unwrap();
                if latest(&state) {
                    let status = state.session(current.is_some());
                    drop(state);
                    publish(status);
                }
            }
            #[cfg(feature = "video-feed")]
            drop(pending);
            #[cfg(feature = "video-feed")]
            drop(editing);
            drop(current);
            if runtime.is_ok() {
                unsafe { RoUninitialize() };
            }
        });
        Self { state, signal }
    }

    #[cfg(test)]
    pub(super) fn pictures(&self) -> display::Pictures {
        let state = self.state.clone();
        Box::new(move |key| state.lock().unwrap().take_frame(key))
    }

    #[cfg(test)]
    pub(super) fn seeker(&self) -> impl Fn(&AudioTrack, f64) + 'static + use<> {
        let state = self.state.clone();
        move |track, seconds| state.lock().unwrap().seek(track, seconds)
    }
}

fn listen(
    player: &MediaPlayer,
    load: u64,
    shared: &Arc<Mutex<State>>,
    wake: &Arc<impl Fn() + Send + Sync + 'static>,
    seekable: bool,
) -> Result<()> {
    let session = player.PlaybackSession()?;
    if seekable {
        let mailbox = shared.clone();
        let notify = wake.clone();
        session.SeekCompleted(
            &TypedEventHandler::<MediaPlaybackSession, IInspectable>::new(move |sender, _| {
                if let Some(t) = sender.as_ref().and_then(|s| s.Position().ok()) {
                    let mut state = mailbox.lock().unwrap();
                    if state.landed(load, t.Duration) && (!state.minimized || state.ready()) {
                        drop(state);
                        notify();
                    }
                }
                Ok(())
            }),
        )?;
    }
    for duration in [true, false] {
        let mailbox = shared.clone();
        let notify = wake.clone();
        let handler =
            TypedEventHandler::<MediaPlaybackSession, IInspectable>::new(move |sender, _| {
                if let Some(session) = sender.as_ref() {
                    let epoch = mailbox.lock().unwrap().epoch();
                    if !duration && epoch.is_none() {
                        return Ok(());
                    }
                    let sample = if duration {
                        session
                            .NaturalDuration()
                            .map(|t| Sample::Duration(t.Duration))
                    } else {
                        session.Position().map(|t| Sample::Position(t.Duration))
                    };
                    let mut state = mailbox.lock().unwrap();
                    if (duration || epoch == state.epoch())
                        && sample.is_ok_and(|s| state.sample(load, s))
                    {
                        drop(state);
                        notify();
                    }
                }
                Ok(())
            });
        if duration {
            session.NaturalDurationChanged(&handler)?;
        } else {
            session.PositionChanged(&handler)?;
        }
    }
    Ok(())
}

impl MediaFiles {
    fn source(
        &self,
        id: &str,
        video: bool,
        reader: impl FnOnce() -> std::sync::Weak<()>,
    ) -> Result<MediaSource> {
        let (mime, bytes) = match self {
            #[cfg(feature = "video-feed")]
            Self::Online(files, _) => {
                return Self::Snapshots(files.clone()).source(id, video, reader)
            }
            Self::Snapshots(files) => {
                let file = files.get(id).ok_or_else(Error::empty)?;
                (
                    file.mime,
                    unsafe { SHCreateMemStream(Some(&file.bytes)) }.ok_or_else(Error::empty)?,
                )
            }
            Self::Selected(files) => {
                let file = files.get(id).ok_or_else(Error::empty)?;
                (file.mime, file.stream(reader()))
            }
        };
        if video != (mime == "video/mp4") {
            return Err(Error::empty());
        }
        let stream: IRandomAccessStream =
            unsafe { CreateRandomAccessStreamOverStream(&bytes, BSOS_DEFAULT)? };
        MediaSource::CreateFromStream(&stream, &HSTRING::from(mime))
    }
}

struct Player {
    load: u64,
    player: MediaPlayer,
    source: MediaSource,
    paused: bool,
    volume: Option<f64>,
    released: bool,
    reader: Option<video::Reader>,
    parts: Option<parts::Parts>,
    #[cfg(feature = "video-feed")]
    stream: Option<network::Stream>,
    #[cfg(feature = "video-feed")]
    preview: Option<Box<cuts::Preview>>,
}

impl Player {
    fn update(&mut self, shared: &Mutex<State>, wake: &dyn Fn()) -> Result<()> {
        if shared.lock().unwrap().over(self.load) {
            self.end(shared, wake);
            return Ok(());
        }
        #[cfg(feature = "video-feed")]
        if let Some(stream) = &mut self.stream {
            let room = shared.lock().unwrap().bounds();
            stream.fit(room);
        }
        let desired = || shared.lock().unwrap().playback(self.load);
        let Some(settings @ (paused, volume, validated)) = desired() else {
            return Ok(());
        };
        if self.volume != volume {
            self.player.SetVolume(volume.unwrap_or(1.))?;
            self.volume = volume;
        }
        // Waiting for MediaOpened also keeps the first Play at the requested speed.
        let pending = shared.lock().unwrap().pending_rate(self.load);
        if let Some(speed) = pending {
            if !validated {
                return Ok(());
            }
            let accepted = if let Some(parts) = &self.parts {
                parts.rate(speed)
            } else {
                let session = self.player.PlaybackSession()?;
                let matches = || session.PlaybackRate().ok() == Some(speed);
                matches() || session.SetPlaybackRate(speed).is_ok() && matches()
            };
            if shared
                .lock()
                .unwrap()
                .rate_result(self.load, speed, accepted)
            {
                wake();
            }
        }
        // Recheck after native calls. A changed level or load has its own wake.
        if validated && !self.released && desired() == Some(settings) {
            self.player.SetIsMuted(false)?;
            self.released = true;
        }
        if let Some(parts) = &mut self.parts {
            if validated && desired() == Some(settings) {
                parts.update(&self.player, self.load, shared, paused, wake)?;
                if let Some(reader) = &mut self.reader {
                    if parts.holding_last_frame() {
                        reader.hold(self.load, shared, wake)?;
                    } else {
                        reader.show(&self.player, self.load, shared, wake)?;
                    }
                }
            }
            return Ok(());
        }
        if self.paused != paused {
            let notify = if paused {
                self.player.Pause()?;
                let mut state = shared.lock().unwrap();
                state.running(self.load, false) && !state.minimized
            } else if desired() == Some(settings) {
                let Some(notify) = State::start(shared, self.load, || self.player.Play())? else {
                    return Ok(());
                };
                notify
            } else {
                return Ok(());
            };
            self.paused = paused;
            if notify {
                wake();
            }
        }
        let target = shared.lock().unwrap().begin_seek(self.load);
        if let Some(ticks) = target {
            let session = self.player.PlaybackSession()?;
            if !session.CanSeek()? {
                return Err(Error::empty());
            }
            session.SetPosition(TimeSpan { Duration: ticks })?;
        } else if let Some(reader) = &mut self.reader {
            reader.show(&self.player, self.load, shared, wake)?;
        }
        Ok(())
    }

    /// The surface goes with the reader, once the window has the last frame.
    fn end(&mut self, shared: &Mutex<State>, wake: &dyn Fn()) {
        let mut reader = self.reader.take();
        let last = reader.as_mut().and_then(|r| r.last(&self.player, shared));
        if shared.lock().unwrap().end(self.load, last) {
            wake();
        }
    }

    fn open(
        load: u64,
        source: MediaSource,
        finish: Arc<dyn Fn(AudioEvent) + Send + Sync>,
        configure: impl FnOnce(&MediaPlayer) -> Result<()>,
    ) -> Result<Self> {
        let active = Self {
            load,
            player: MediaPlayer::new()?,
            source,
            paused: true,
            volume: None,
            released: false,
            reader: None,
            parts: None,
            #[cfg(feature = "video-feed")]
            stream: None,
            #[cfg(feature = "video-feed")]
            preview: None,
        };
        let player = &active.player;
        player.SetAutoPlay(false)?;
        player.CommandManager()?.SetIsEnabled(false)?;
        configure(player)?;
        let ended = finish.clone();
        player.MediaEnded(&TypedEventHandler::new(move |_, _| {
            ended(AudioEvent::Ended);
            Ok(())
        }))?;
        player.MediaFailed(&TypedEventHandler::new(move |_, _| {
            finish(AudioEvent::Error);
            Ok(())
        }))?;
        player.SetSource(&active.source)?;
        Ok(active)
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.player.Close();
        let _ = self.source.Close();
    }
}

#[cfg(test)]
#[path = "../../tests/player/parts.rs"]
mod part_tests;
#[cfg(test)]
#[path = "../../tests/player/still.rs"]
mod still;
