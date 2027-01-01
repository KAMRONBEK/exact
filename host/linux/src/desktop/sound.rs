//! Plays the voices that the engine schedules (LLP 1096 D12). A thread mixes them in periods of
//! 10 ms and GStreamer gives each period to the loudspeaker at its time. The session, the pipeline
//! and GTK's frames read the system's monotonic clock.
use super::motion;
use crate::sounds::Turn;
use exact_plan::Plan;
use exact_sounds::{
    mixer::{mixer, starts, Dropped, Mixer, Remote},
    wav::{self, Clip},
};
use gstreamer::{self as gst, glib, prelude::*, ClockTime};
use gstreamer_app::{AppSrc, AppStreamType};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicU32, Ordering},
        mpsc::{channel, Receiver, RecvTimeoutError, Sender},
        Arc,
    },
    time::{Duration, Instant},
};

const RATE: u32 = 48_000;
/// The frames of a period of 10 ms.
const PERIOD: usize = 480;
const PERIOD_TIME: ClockTime = ClockTime::from_mseconds(10);
/// How much sound the loudspeaker holds, in microseconds. Its own default is 200 ms, which a
/// person hears as a delay after a press.
const BUFFER_US: i64 = 40_000;
/// The output stays open this long after the last voice.
const IDLE: Duration = Duration::from_secs(5);
/// How long an output may take to start.
const START: Duration = Duration::from_secs(5);
/// A thread that is further behind than this, as after a sleep, goes on from the present.
const BEHIND: ClockTime = ClockTime::from_mseconds(100);

/// Where the sounds of an app are heard, and where its files are.
#[derive(Clone)]
pub(super) struct Speaker {
    pub folder: PathBuf,
    pub open: Arc<dyn Fn() -> Result<gst::Element, glib::BoolError> + Send + Sync>,
}

impl Default for Speaker {
    fn default() -> Self {
        let program = std::env::current_exe().unwrap_or_default();
        Self {
            folder: program.parent().map(Into::into).unwrap_or_default(),
            open: Arc::new(|| gst::ElementFactory::make("autoaudiosink").build()),
        }
    }
}

/// The records of a turn, and how many outputs were lost before it.
type Asked = (u32, Vec<u8>);

/// The player of one session, whose thread starts with the first sound.
pub(super) struct Player {
    speaker: Speaker,
    origin: Instant,
    records: Option<Sender<Asked>>,
}

impl Player {
    /// `origin` is when the session's clock read zero.
    pub fn new(speaker: Speaker, origin: Instant) -> Self {
        Self {
            speaker,
            origin,
            records: None,
        }
    }

    /// Does what a turn asked for that knew of `known` lost outputs. The thread counts them in
    /// `lost`.
    pub fn play(&mut self, turn: Turn, known: u32, plan: &Plan, lost: &Arc<AtomicU32>) {
        for why in turn.dropped {
            eprintln!("exact: a sound was dropped: {why}");
        }
        if turn.records.is_empty() {
            return;
        }
        let records = self.records.get_or_insert_with(|| {
            let (send, records) = channel();
            let (speaker, origin, lost) = (self.speaker.clone(), self.origin, lost.clone());
            let files = exact_sounds::files(plan);
            let run = move || run(&speaker, &files, origin, &records, &lost);
            let thread = std::thread::Builder::new().name("exact-sound".into());
            thread.spawn(run).expect("a thread for sounds");
            send
        });
        let _ = records.send((known, turn.records));
    }
}

/// Plays until the session drops its end of `records`.
fn run(
    speaker: &Speaker,
    files: &[String],
    origin: Instant,
    records: &Receiver<Asked>,
    lost: &AtomicU32,
) {
    let clips = files.iter().map(|name| {
        let bytes = std::fs::read(speaker.folder.join(name)).ok();
        bytes
            .and_then(|bytes| wav::read(&bytes))
            .unwrap_or_else(|| {
                eprintln!("exact: cannot read the sound {name}");
                Clip::default()
            })
    });
    let (mut remote, mut mixer) = mixer(clips.collect());
    while let Ok((known, first)) = records.recv() {
        // Without an output no voice is left to change or to end. The session has ended the voices
        // of a turn that came before it knew of a lost output, so nothing could stop them.
        if known != lost.load(Ordering::Relaxed) || !starts(&first) {
            continue;
        }
        send(&mut remote, &first);
        let played = Output::open(speaker)
            .and_then(|mut output| output.play(&mut remote, &mut mixer, origin, records));
        if let Err(why) = played {
            eprintln!("exact: no sound: {why}");
            lost.fetch_add(1, Ordering::Release);
            mixer.clear();
        }
    }
}

fn send(remote: &mut Remote, records: &[u8]) {
    if !remote.send(records) {
        eprintln!("exact: a sound was dropped: too many at once");
    }
}

struct Output {
    pipe: gst::Pipeline,
    source: AppSrc,
    clock: gst::Clock,
    /// The clock's time at which the pipeline's own time is zero.
    base: ClockTime,
    /// From the time of a period until it is heard. None before the loudspeaker runs.
    latency: Option<ClockTime>,
    /// Whether the loudspeaker has yet to say its latency, for the first time or again.
    ask: bool,
}

impl Drop for Output {
    fn drop(&mut self) {
        let _ = self.pipe.set_state(gst::State::Null);
    }
}

impl Output {
    fn open(speaker: &Speaker) -> Result<Self, String> {
        gst::init().map_err(|e| e.to_string())?;
        let caps = gst::Caps::builder("audio/x-raw")
            .field("format", "F32LE")
            .field("layout", "interleaved")
            .field("rate", RATE as i32)
            .field("channels", 2)
            .build();
        let source = AppSrc::builder()
            .caps(&caps)
            .format(gst::Format::Time)
            .stream_type(AppStreamType::Stream)
            .is_live(true)
            .min_latency(PERIOD_TIME.nseconds() as i64)
            .build();
        let make = |name| gst::ElementFactory::make(name).build();
        let (pipe, clock) = (gst::Pipeline::new(), gst::SystemClock::obtain());
        // The loudspeaker of `autoaudiosink` is known only once it opens.
        pipe.connect_deep_element_added(|_, _, element| {
            for (name, time) in [("buffer-time", BUFFER_US), ("latency-time", 10_000)] {
                let spec = element.find_property(name);
                if spec.is_some_and(|spec| spec.value_type() == i64::static_type()) {
                    element.set_property(name, time);
                }
            }
        });
        let link = || -> Result<(), glib::BoolError> {
            let (convert, resample) = (make("audioconvert")?, make("audioresample")?);
            let elements = [source.upcast_ref(), &convert, &resample, &(speaker.open)()?];
            pipe.add_many(elements)?;
            gst::Element::link_many(elements)
        };
        link().map_err(|e| format!("{e}. Install gstreamer1.0-plugins-base and -good."))?;
        pipe.use_clock(Some(&clock));
        // Zero of the pipeline is now, and stays there.
        let base = clock.time();
        pipe.set_start_time(ClockTime::NONE);
        pipe.set_base_time(base);
        let output = Self {
            pipe,
            source,
            clock,
            base,
            latency: None,
            ask: true,
        };
        match output.pipe.set_state(gst::State::Playing) {
            Ok(_) => Ok(output),
            Err(e) => Err(output.error().unwrap_or_else(|| e.to_string())),
        }
    }

    fn time(&self) -> ClockTime {
        self.clock.time().saturating_sub(self.base)
    }

    fn error(&self) -> Option<String> {
        let message = self.pipe.bus()?.pop_filtered(&[gst::MessageType::Error])?;
        match message.view() {
            gst::MessageView::Error(e) => Some(e.error().to_string()),
            _ => None,
        }
    }

    /// Follows the loudspeaker: whether it runs, and how long it takes.
    fn follow(&mut self) -> Result<(), String> {
        // `pop_filtered` throws away every other message that it passes, so both kinds are asked
        // for at once.
        let kinds = [gst::MessageType::Error, gst::MessageType::Latency];
        let bus = self.pipe.bus().ok_or("the output has no bus")?;
        let mut changed = false;
        while let Some(message) = bus.pop_filtered(&kinds) {
            if let gst::MessageView::Error(e) = message.view() {
                return Err(e.error().to_string());
            }
            changed = true;
        }
        if changed {
            let _ = self.pipe.recalculate_latency();
            self.ask = true;
        }
        if self.ask && self.pipe.current_state() == gst::State::Playing {
            let mut query = gst::query::Latency::new();
            if self.pipe.query(&mut query) {
                self.latency = Some(query.result().1);
                self.ask = false;
            }
        }
        Ok(())
    }

    /// Plays until the last voice is over for a while.
    fn play(
        &mut self,
        remote: &mut Remote,
        mixer: &mut Mixer,
        origin: Instant,
        records: &Receiver<Asked>,
    ) -> Result<(), String> {
        let zero = motion::zero(origin) as f64 / 1e3;
        let (opened, mut used) = (Instant::now(), Instant::now());
        let mut at = self.time();
        loop {
            loop {
                // A period that is due still takes what waits.
                match records.recv_timeout(at.saturating_sub(self.time()).into()) {
                    Ok((_, more)) => send(remote, &more),
                    Err(RecvTimeoutError::Timeout) => break,
                    Err(RecvTimeoutError::Disconnected) => return Ok(()),
                }
            }
            self.follow()?;
            let now = self.time();
            if now > at + BEHIND {
                at = now;
            }
            let mut out = [0f32; PERIOD * 2];
            // The hits wait for the loudspeaker, so that none is spent on silence.
            if let Some(latency) = self.latency {
                let session = |time: ClockTime| (self.base + time).nseconds() as f64 / 1e6 - zero;
                mixer.render(&mut out, RATE, session(at + latency), session(now));
                let Dropped { late, empty, full } = remote.take_dropped();
                for (count, why) in [
                    (late, "it was too late"),
                    (empty, "its file has no sound that can be read"),
                    (full, "too many at once"),
                ] {
                    for _ in 0..count {
                        eprintln!("exact: a sound was dropped: {why}");
                    }
                }
            } else if opened.elapsed() > START {
                return Err("the output did not start".into());
            }
            let mut buffer = gst::Buffer::from_slice(bytemuck::cast_slice::<_, u8>(&out).to_vec());
            let times = buffer.make_mut();
            times.set_pts(at);
            times.set_duration(PERIOD_TIME);
            let pushed = self.source.push_buffer(buffer);
            pushed.map_err(|e| self.error().unwrap_or_else(|| e.to_string()))?;
            at += PERIOD_TIME;
            if remote.busy() {
                used = Instant::now();
            } else if used.elapsed() > IDLE {
                return Ok(());
            }
        }
    }
}

#[cfg(test)]
#[path = "sound_tests.rs"]
pub(super) mod tests;
