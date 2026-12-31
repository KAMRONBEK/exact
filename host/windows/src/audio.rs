//! Only the latest track and the first completion of its current load matter.
#[cfg(feature = "video-feed")]
#[path = "cuts.rs"]
pub mod cuts;

use display::{frame::Grid, paint::VideoBox, AudioEvent, AudioTrack};
use std::{
    collections::VecDeque,
    sync::{Arc, Weak},
    time::Instant,
};

#[cfg(windows)]
pub fn button(
    value: windows::Media::SystemMediaTransportControlsButton,
    tracks: bool,
) -> Option<&'static str> {
    use windows::Media::SystemMediaTransportControlsButton as Button;
    match value {
        Button::Play => Some("MediaPlay"),
        Button::Pause => Some("MediaPause"),
        Button::Next if tracks => Some("MediaTrackNext"),
        Button::Previous if tracks => Some("MediaTrackPrevious"),
        _ => None,
    }
}

/// The engine checks the input queue and claims the next media update together.
/// A provider must finish its nonblocking send under the same lock.
#[derive(Default)]
pub struct Admission {
    changing: std::sync::Mutex<bool>,
}

impl Admission {
    pub fn submit(
        &self,
        captured: u64,
        version: &std::sync::atomic::AtomicU64,
        send: impl FnOnce() -> bool,
    ) -> bool {
        let changing = self.changing.lock().unwrap();
        !*changing && captured == version.load(std::sync::atomic::Ordering::Acquire) && send()
    }

    /// Keep commands out until every player has checked the same display turn.
    pub fn turn(&self) -> Turn<'_> {
        let mut changing = self.changing.lock().unwrap();
        *changing = false;
        Turn(changing)
    }
}

pub struct Turn<'a>(std::sync::MutexGuard<'a, bool>);

impl Turn<'_> {
    /// A due update keeps commands out through the tick that presents it.
    pub fn next(&mut self, state: &mut State, idle: impl FnOnce() -> bool) -> Option<AudioEvent> {
        *self.0 |= state.due();
        state.take_event(idle())
    }
}

/// Share the latest worker result. A missing player retires the panel.
#[derive(Default)]
pub struct Status {
    paused: Option<bool>,
    posted: bool,
    tracks: bool,
    minimized: bool,
    navigation: Option<Arc<()>>,
}

impl Status {
    pub fn new(enabled: bool, count: usize) -> Self {
        Self {
            tracks: enabled && count > 1,
            ..Self::default()
        }
    }

    pub fn minimize(&mut self, minimized: bool) -> bool {
        if !self.tracks || self.minimized == minimized {
            return false;
        }
        self.minimized = minimized;
        self.paused.is_some() && self.changed()
    }

    pub fn navigation(&self) -> Weak<()> {
        self.navigation
            .as_ref()
            .map(Arc::downgrade)
            .unwrap_or_default()
    }

    pub fn publish(&mut self, paused: Option<bool>) -> bool {
        if self.paused == paused {
            return false;
        }
        self.paused = paused;
        self.changed()
    }

    fn changed(&mut self) -> bool {
        // Retire outstanding skips even if a new session starts before
        // the window consumes the coalesced update.
        if self.minimized && self.paused.is_some() {
            self.navigation.get_or_insert_with(Default::default);
        } else {
            self.navigation = None;
        }
        !std::mem::replace(&mut self.posted, true)
    }

    pub fn take(&mut self) -> Option<Option<bool>> {
        std::mem::take(&mut self.posted).then_some(self.paused)
    }

    pub fn failed(&mut self) {
        self.navigation = None;
        // A decoder update posted during the native call gets a fresh route.
        if self.posted {
            self.changed();
        }
    }
}

#[cfg(windows)]
pub fn media_key(param: isize) -> Option<&'static str> {
    use windows_sys::Win32::{
        System::SystemServices::*, UI::WindowsAndMessaging::FAPPCOMMAND_MASK,
    };
    let command = (param as u32 >> 16) & !FAPPCOMMAND_MASK;
    Some(match command {
        APPCOMMAND_MEDIA_PLAY => "MediaPlay",
        APPCOMMAND_MEDIA_PAUSE => "MediaPause",
        APPCOMMAND_MEDIA_PLAY_PAUSE => "MediaPlayPause",
        APPCOMMAND_MEDIA_NEXTTRACK => "MediaTrackNext",
        APPCOMMAND_MEDIA_PREVIOUSTRACK => "MediaTrackPrevious",
        _ => return None,
    })
}

#[derive(Default, PartialEq)]
struct Clock {
    position: i64,
    duration: i64,
}

pub enum Sample {
    Position(i64),
    Duration(i64),
}

pub const SECOND: i64 = 10_000_000;

#[derive(Default)]
struct Seeks {
    targets: VecDeque<i64>,
    started: Option<Instant>,
    landed: bool,
    epoch: u64,
}

/// The engine publishes the placement together with the load that owns it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Target {
    #[default]
    Hidden,
    Painter,
    Visual(VideoBox, Grid),
}

impl Target {
    pub fn for_video(shown: Option<VideoBox>, grid: Grid) -> Self {
        match shown {
            Some(area) if !area.clip.rect.is_empty() => {
                if cfg!(feature = "warp") || area.covered {
                    Self::Painter
                } else {
                    Self::Visual(area, grid)
                }
            }
            _ => Self::Hidden,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameRequest {
    pub load: u64,
    pub epoch: u64,
    pub target: Target,
    pub paused: Option<(u32, u32)>,
}

#[derive(Default)]
pub struct State {
    pub track: Option<AudioTrack>,
    pub load: u64,
    event: Option<AudioEvent>,
    transitions: VecDeque<AudioEvent>,
    running: bool,
    first_frame: Option<i64>,
    pub seekable: bool,
    pub awaiting_frame: bool,
    pub timed: bool,
    latest: Clock,
    sent: Clock,
    seeks: Seeks,
    pub video: bool,
    pub part: Option<display::VideoPart>,
    #[cfg(feature = "video-feed")]
    pub cuts: Option<Box<cuts::Preview>>,
    pub joined: bool,
    pub resting: bool,
    pub boundaries: usize,
    validated: bool,
    volume: Option<f64>,
    rate: Option<f64>,
    settled: bool,
    pub minimized: bool,
    /// The size of the video's box in pixels.
    pub room: (u32, u32),
    #[cfg(feature = "video-feed")]
    pub fit: u32,
    #[cfg(feature = "video-feed")]
    pub best: bool,
    picture: Option<display::Picture>,
    pub target: Target,
    pub clear_picture: bool,
    /// A new frame needs a copy. A new placement alone can reuse the same buffer.
    pub frames: u64,
    /// The box that the paused frame was last copied for.
    still: Option<(u32, u32)>,
    readers: Option<Arc<()>>,
    /// How the clip stopped, until the worker has handed over its last frame.
    stopped: Option<AudioEvent>,
    finished: bool,
    live: bool,
}

impl State {
    pub fn update_playback(&mut self, next: Option<&AudioTrack>, volume: Option<f64>) -> bool {
        let changed = self.volume != volume;
        self.volume = volume;
        self.update(next) || changed
    }

    pub fn playback(&self, load: u64) -> Option<(bool, Option<f64>, bool)> {
        let track = self.track.as_ref()?;
        (load == self.load && !self.finished).then_some((track.paused, self.volume, self.validated))
    }

    /// The box that limits the renditions of a stream.
    #[cfg(feature = "video-feed")]
    pub fn bounds(&self) -> exact_linux_api::videos::rendition::Room {
        exact_linux_api::videos::rendition::Room {
            size: self.room,
            fit: self.fit,
        }
    }

    /// How much faster than at its own speed the clip needs its data, at least 1.
    #[cfg(feature = "video-feed")]
    pub fn speed(&self) -> f64 {
        self.rate.unwrap_or(1.).max(1.)
    }

    pub fn request_rate(&mut self, next: Option<f64>) -> bool {
        if self.rate == next {
            return false;
        }
        self.rate = next;
        self.settled = false;
        if !self.finished {
            self.event = None;
        }
        true
    }

    pub fn pending_rate(&self, load: u64) -> Option<f64> {
        if self.settled || self.playback(load).is_none() {
            return None;
        }
        self.rate
    }

    pub fn rate_result(&mut self, load: u64, rate: f64, accepted: bool) -> bool {
        if self.pending_rate(load) != Some(rate) {
            return false;
        }
        self.settled = true;
        self.event = Some(if accepted {
            AudioEvent::RateChanged(rate)
        } else {
            AudioEvent::RateRefused
        });
        !self.minimized
    }

    pub fn validated(&mut self, load: u64) -> bool {
        (self.video || self.rate.is_some())
            && self.playback(load).is_some()
            && !std::mem::replace(&mut self.validated, true)
    }

    pub fn update(&mut self, next: Option<&AudioTrack>) -> bool {
        if self.track.as_ref() == next {
            return false;
        }
        let same = self.track.as_ref().zip(next).is_some_and(|(a, b)| {
            a.node == b.node && a.generation == b.generation && a.source == b.source
        });
        if next.is_none() || (same && self.finished) {
            self.live = false;
        }
        if !same || self.finished {
            self.readers = None;
            self.load += 1;
            self.validated = false;
            self.settled = false;
            self.finished = false;
            self.event = None;
            self.transitions.clear();
            self.first_frame = None;
            self.running = false;
            self.awaiting_frame = false;
            self.latest = Clock::default();
            self.sent = Clock::default();
            self.seeks = Seeks::default();
            self.picture = None;
            self.frames = 0;
            self.part = None;
            self.joined = false;
            self.resting = false;
            self.boundaries = 0;
            // The window keeps the last picture until the new decoder has one.
            self.clear_picture = false;
            self.stopped = None;
            self.still = None;
        }
        self.track = next.cloned();
        true
    }

    pub fn reader(&mut self, load: u64) -> Weak<()> {
        if self.load != load || self.finished || self.track.is_none() {
            return Weak::new();
        }
        Arc::downgrade(self.readers.get_or_insert_with(Default::default))
    }

    pub fn place(&mut self, target: Target) -> bool {
        if self.target == target {
            return false;
        }
        self.target = target;
        self.still = None;
        // The decoder has no other frame for a finished clip.
        if !self.finished && !self.resting {
            self.picture = None;
        }
        true
    }

    /// Capture the load, seek and placement together. Compare them again
    /// after the decoder returns, even if a seek has already landed.
    pub fn frame_request(&self, load: u64) -> Option<FrameRequest> {
        if self.frames == 0 || self.target == Target::Hidden || !self.seeks.targets.is_empty() {
            return None;
        }
        let paused = self.shows(load, true) && self.room.0 != 0 && self.room.1 != 0;
        (paused || self.wants_frame(load)).then_some(FrameRequest {
            load,
            epoch: self.seeks.epoch,
            target: self.target,
            paused: paused.then_some(self.room),
        })
    }

    /// Whether the copy is still wanted. The window asks again for a refused still.
    pub fn accepts(&mut self, request: FrameRequest) -> bool {
        let wanted = self.frame_request(request.load) == Some(request);
        if !wanted {
            self.still = None;
        }
        wanted
    }

    /// The video has reached its surface, so the window drops the painter's picture.
    pub fn surfaced(&mut self, load: u64) -> bool {
        self.clear_picture |= self.load == load;
        self.clear_picture
    }

    /// While the video plays, a frame is wanted once the window has taken the last one.
    pub fn wants_frame(&self, load: u64) -> bool {
        self.shows(load, false) && self.picture.is_none()
    }

    fn shows(&self, load: u64, paused: bool) -> bool {
        self.video
            && self.load == load
            && !self.finished
            && !self.minimized
            && self
                .track
                .as_ref()
                .is_some_and(|t| (t.paused || self.resting) == paused)
            && self.seeks.started.is_none()
    }

    /// Report the accepted transport state. A clock replacement for a loop
    /// or a jump between parts leaves the transport running.
    pub fn running(&mut self, load: u64, running: bool) -> bool {
        if !self.timed
            || !self.video
            || self.load != load
            || self.finished
            || self.running == running
        {
            return false;
        }
        self.running = running;
        self.awaiting_frame = running;
        // A cut's source time and its end must survive a pause while minimized.
        let coalesce = self.minimized;
        #[cfg(feature = "video-feed")]
        let coalesce = coalesce && self.cuts.is_none();
        if coalesce {
            self.transitions
                .retain(|event| matches!(event, AudioEvent::Seeked));
        }
        self.transitions.push_back(if running {
            AudioEvent::Play
        } else {
            AudioEvent::Pause
        });
        true
    }

    /// A decoder can deliver its first frame inside Play or Resume.
    /// Publish the frame only if the call succeeds. None skips a stale
    /// or unvalidated load. Otherwise the result says whether to wake.
    pub fn start<E>(
        shared: &std::sync::Mutex<Self>,
        load: u64,
        resume: impl FnOnce() -> Result<(), E>,
    ) -> Result<Option<bool>, E> {
        let armed = {
            let mut state = shared.lock().unwrap();
            if state.load != load || state.finished || state.video && !state.validated {
                return Ok(None);
            }
            let armed = state.timed && state.video && !state.running;
            if armed {
                state.awaiting_frame = true;
            }
            armed
        };
        let result = resume();
        let mut state = shared.lock().unwrap();
        if state.load != load || state.finished {
            return result.map(|_| None);
        }
        if armed {
            state.awaiting_frame = false;
            let frame = state.first_frame.take();
            result?;
            state.running(load, true);
            if let Some(ticks) = frame {
                state.playing(load, ticks);
            }
            return Ok(Some(!state.minimized));
        }
        result.map(|_| Some(false))
    }

    pub fn seeked(&mut self) {
        if self.timed && self.video && self.seekable {
            if self.minimized {
                self.transitions
                    .retain(|event| !matches!(event, AudioEvent::Seeked));
            }
            self.transitions.push_back(AudioEvent::Seeked);
        }
    }

    pub fn playing(&mut self, load: u64, ticks: i64) -> bool {
        if self.load != load || !std::mem::take(&mut self.awaiting_frame) {
            return false;
        }
        if !self.running {
            self.first_frame = Some(ticks);
            return false;
        }
        #[cfg(feature = "video-feed")]
        let ticks = self.timeline().map_or(ticks, |clock| clock.source(ticks));
        self.transitions
            .push_back(AudioEvent::Playing(ticks.max(0) as f64 / SECOND as f64));
        !self.minimized
    }

    /// The decoder has another frame. Returns whether the worker needs a paused copy.
    pub fn arrived(&mut self, load: u64) -> bool {
        if self.load != load {
            return false;
        }
        self.frames += 1;
        self.still = None;
        self.wants_still(load)
    }

    /// Whether the paused frame still has to be copied at the size of its box.
    pub fn wants_still(&self, load: u64) -> bool {
        self.shows(load, true)
            && self.frames != 0
            && self.room.0 != 0
            && self.room.1 != 0
            && self.still != Some(self.room)
    }

    /// The box to copy the paused frame for. A frame that comes during the copy asks again.
    pub fn begin_still(&mut self, load: u64) -> Option<(u32, u32)> {
        if !self.wants_still(load) {
            return None;
        }
        self.still = Some(self.room);
        self.still
    }

    pub fn still(&mut self, load: u64, epoch: Option<u64>, picture: display::Picture) -> bool {
        if !self.shows(load, true) || self.epoch() != epoch {
            self.still = None;
            return false;
        }
        self.picture = Some(picture);
        true
    }

    pub fn frame(&mut self, load: u64, picture: display::Picture) -> bool {
        if !self.wants_frame(load) {
            return false;
        }
        self.picture = Some(picture);
        true
    }

    pub fn take_frame(&mut self, key: &str) -> Option<display::Picture> {
        let track = self.track.as_ref()?;
        #[cfg(feature = "video-feed")]
        if key.starts_with("\0video/") && display::paint::video_key(track) == key {
            return self.picture.take();
        }
        if track.source != key {
            return None;
        }
        self.picture.take()
    }

    /// A pause between tracks keeps the window session without a decoder.
    pub fn session(&mut self, active: bool) -> Option<bool> {
        let track = self.track.as_ref()?;
        self.live = active || (self.live && track.paused && !self.finished);
        self.live.then_some(track.paused || self.resting)
    }

    pub fn seek(&mut self, track: &AudioTrack, seconds: f64) {
        if self.track.as_ref() != Some(track)
            || self.finished
            || !seconds.is_finite()
            || (self.latest.duration == 0 && self.part.is_none())
        {
            return;
        }
        if self.seeks.targets.len() == 16 {
            self.complete(self.load, AudioEvent::Error);
            return;
        }
        let ticks = (seconds * SECOND as f64) as i64;
        if self.part.is_some() {
            self.seeks.targets.push_back(ticks);
        } else {
            self.seeks
                .targets
                .push_back(ticks.clamp(0, self.latest.duration));
        }
    }

    /// The initial currentTime places the first frame. A queued fastSeek
    /// is an explicit request even when it names that same frame.
    pub fn part_seek(&mut self, first: bool, changed: Option<i64>) -> (Option<i64>, bool) {
        let queued = self.seeks.targets.pop_front();
        (
            queued.or(changed),
            queued.is_some() || !first && changed.is_some(),
        )
    }

    pub fn attached(&mut self, load: u64, start: i64) {
        if self.load == load {
            self.settled = false;
            self.seeks.started = None;
            self.seeks.epoch += 1;
            self.latest.position = start / SECOND;
        }
    }

    pub fn part_jump(&mut self, ticks: i64, stop: bool, seek: bool) {
        if seek {
            self.seeked();
        }
        self.seeks.epoch += 1;
        self.frames = 0;
        self.picture = None;
        self.still = None;
        self.resting = stop;
        #[cfg(feature = "video-feed")]
        if self.cuts.is_some() {
            return;
        }
        self.latest.position = ticks / SECOND;
        self.seeks.landed = !stop;
    }

    pub fn ready(&self) -> bool {
        self.seeks.started.is_none() && !self.seeks.targets.is_empty()
    }

    pub fn seeking(&self) -> Option<Instant> {
        self.seeks.started
    }

    pub fn begin_seek(&mut self, load: u64) -> Option<i64> {
        if self.load != load || self.finished || !self.ready() {
            return None;
        }
        self.seeks.started = Some(Instant::now());
        self.seeks.epoch += 1;
        self.picture = None;
        self.still = None;
        self.latest.position = self.sent.position;
        self.seeks.targets.pop_front()
    }

    /// Position reads and frame copies can straddle a seek. Never hold the
    /// mailbox across either native call.
    pub fn epoch(&self) -> Option<u64> {
        self.seeks.started.is_none().then_some(self.seeks.epoch)
    }

    pub fn landed(&mut self, load: u64, ticks: i64) -> bool {
        if self.load != load || self.finished || self.seeks.started.take().is_none() {
            return false;
        }
        self.latest.position = ticks.max(0) / SECOND;
        self.seeks.landed = true;
        self.seeked();
        true
    }

    /// Coalesce WinRT ticks before waking the window. Position increases
    /// monotonically between seeks.
    pub fn sample(&mut self, load: u64, sample: Sample) -> bool {
        if self.load != load || self.finished || self.track.is_none() {
            return false;
        }
        let idle = self.latest == self.sent;
        match sample {
            Sample::Position(t) if self.epoch().is_some() => {
                self.latest.position = self.latest.position.max(t / SECOND)
            }
            Sample::Duration(t) if t > 0 => self.latest.duration = t,
            _ => (),
        }
        idle && !self.minimized && self.latest != self.sent
    }

    fn due(&self) -> bool {
        if self.finished || self.minimized {
            return self.finished && self.event.is_some();
        }
        !self.transitions.is_empty()
            || self.event.is_some()
            || self.boundaries != 0
            || self.sent.duration != self.latest.duration
            || !self.resting
                && self.seeks.started.is_none()
                && self.seeks.targets.is_empty()
                && (self.seeks.landed || self.sent.position != self.latest.position)
    }

    pub fn take_event(&mut self, idle: bool) -> Option<AudioEvent> {
        if self.finished {
            if !idle && !self.transitions.is_empty() {
                return None;
            }
            return self.transitions.pop_front().or_else(|| self.event.take());
        }
        if !idle || !self.due() {
            return None;
        }
        if let Some(event) = self.transitions.pop_front() {
            return Some(event);
        }
        if self.event.is_some() {
            return self.event.take();
        }
        if self.sent.duration != self.latest.duration {
            self.sent.duration = self.latest.duration;
            return Some(AudioEvent::DurationChange(
                self.sent.duration as f64 / SECOND as f64,
            ));
        }
        if self.boundaries != 0 {
            self.boundaries -= 1;
            return Some(AudioEvent::Ended);
        }
        // A paused seek can finish on the same second without another position sample.
        self.seeks.landed = false;
        self.sent.position = self.latest.position;
        Some(AudioEvent::TimeUpdate(self.sent.position as f64))
    }

    /// The clip has ended or failed. Returns whether the worker has to finish it.
    pub fn stop(&mut self, load: u64, event: AudioEvent) -> bool {
        if self.load != load || self.finished || self.stopped.is_some() {
            return false;
        }
        // Bounds can arrive after MediaOpened. The timeline owns the end
        // from then on, even if the file ends at the same time.
        if self.part.is_some() && matches!(event, AudioEvent::Ended) {
            return false;
        }
        self.stopped = Some(event);
        true
    }

    pub fn over(&self, load: u64) -> bool {
        self.load == load && (self.finished || self.stopped.is_some())
    }

    /// Give the window the last frame together with the end. The app can pause, move or
    /// cover a finished video, and only the painter follows it then.
    pub fn end(&mut self, load: u64, last: Option<display::Picture>) -> bool {
        if self.load != load {
            return false;
        }
        let shown = last.is_some();
        if shown {
            self.picture = last;
            self.clear_picture = false;
        }
        let event = self.stopped.take();
        event.is_some_and(|event| self.complete(load, event)) || shown
    }

    pub fn complete(&mut self, load: u64, event: AudioEvent) -> bool {
        if self.load != load || self.finished || self.track.is_none() {
            return false;
        }
        self.readers = None;
        if matches!(event, AudioEvent::Ended) {
            self.running(load, false);
        } else if matches!(event, AudioEvent::Error) {
            self.transitions.clear();
            self.first_frame = None;
        }
        self.awaiting_frame = false;
        self.finished = true;
        self.seeks = Seeks::default();
        self.event = Some(event);
        true
    }
}
