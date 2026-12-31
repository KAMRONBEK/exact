//! Plays one file as segments (LLP 1042). GStreamer reports a segment as done when the file has
//! been read to its end, which is before the last picture shows. A seek without a flush then puts
//! the next segment right behind it, so a repeat, a jump and a new part need no pause.
//!
//! A web address plays to the end of its stream instead, and the player then moves. The demuxer of
//! an HLS playlist takes only seeks that flush.
use super::stream::{self, Guide};
use exact_core_engine::VideoFacts;
use exact_linux_api::videos::ROUNDING;
use exact_plan::EventKind;
use gstreamer::{self as gst, prelude::*, Seqnum};
use gstreamer_app::{AppSink, AppSinkCallbacks};
use gstreamer_video::{prelude::*, VideoFrame, VideoInfo};
use gtk4::glib;
use std::{
    collections::VecDeque,
    sync::{
        mpsc::{channel, RecvTimeoutError, Sender},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

/// How long before the end of a part the next one is queued. A decoder starts at the key frame
/// before the new part, and has this long to reach it.
const LEAD: f64 = 0.25;
/// The latest that a move goes before the end of a part. A decoder can leave out a frame of which
/// less is left.
const LAST: f64 = 0.01;
/// How long a move that has been read to its end waits for its first picture.
const PICTURE: Duration = Duration::from_secs(1);
/// A part that has been read ends when its time stands still for this long. The time stops at the
/// last picture, and some decoders, such as `openh264dec`, keep the last one of a part back.
const STILL: Duration = Duration::from_millis(500);
/// How often a stream is opened again when its demuxer fails before anything has played. The one
/// of GStreamer 1.24 reports an error if the only segment of a stream has come whole before
/// another thread has made the pad for it, which takes some milliseconds.
const RETRIES: u32 = 3;
/// The part of a video whose app sets none.
const WHOLE: [f64; 2] = [0., f64::INFINITY];
/// The time between two `timeupdate` events.
const TICK: Duration = Duration::from_millis(250);

pub(in crate::desktop) struct Picture {
    pub size: (i32, i32),
    pub stride: usize,
    /// Four bytes a pixel, the last of which says nothing.
    pub rgbx: glib::Bytes,
    /// The video has neither played nor moved yet.
    pub opens: bool,
}

pub(in crate::desktop) enum Said {
    Picture(Picture),
    Event(EventKind, Option<f64>),
}

enum Turn {
    Facts(VideoFacts),
    Seek(f64),
    Bus(gst::Message),
    /// The first picture of a segment is due.
    Arrived(Seqnum),
    End,
}

pub(in crate::desktop) struct Player(Sender<Turn>);

impl Player {
    /// Plays the file or the stream at `uri`. `out` hears from several threads.
    pub fn open(
        uri: String,
        guide: Guide,
        facts: VideoFacts,
        out: impl Fn(Said) + Send + Sync + 'static,
    ) -> Self {
        let (tx, rx) = channel();
        let turns = tx.clone();
        let out: Arc<dyn Fn(Said) + Send + Sync> = Arc::new(out);
        let run = move || {
            let open = |facts| {
                let run = Run::open(&uri, guide.clone(), facts, turns.clone(), out.clone());
                if let Err(why) = &run {
                    eprintln!("exact: video {uri}: {why}");
                    out(Said::Event(EventKind::Error, None));
                }
                run.ok()
            };
            let Some(mut run) = open(facts) else { return };
            let mut retries = RETRIES;
            loop {
                let turn = match run.step() {
                    Some(wait) => rx.recv_timeout(wait),
                    None => rx.recv().map_err(RecvTimeoutError::from),
                };
                match turn {
                    Ok(Turn::End) | Err(RecvTimeoutError::Disconnected) => return,
                    Ok(Turn::Bus(message)) if retries > 0 && run.lost(&message) => {
                        retries -= 1;
                        // A `playbin3` that has failed can abort the process when it starts again.
                        let Some(mut next) = open(run.facts.clone()) else {
                            return;
                        };
                        if let Some(second) = run.early {
                            next.hear(Turn::Seek(second));
                        }
                        run = next;
                    }
                    Ok(turn) => run.hear(turn),
                    Err(RecvTimeoutError::Timeout) => {}
                }
            }
        };
        let thread = std::thread::Builder::new().name("exact-video".into());
        thread.spawn(run).expect("a thread for a video");
        Self(tx)
    }

    pub fn follow(&self, facts: VideoFacts) {
        let _ = self.0.send(Turn::Facts(facts));
    }

    pub fn seek(&self, second: f64) {
        let _ = self.0.send(Turn::Seek(second));
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.0.send(Turn::End);
    }
}

/// A part of the file in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Span {
    start: f64,
    end: f64,
}

impl Span {
    /// The part that the app asks for, or the whole file for one that starts at its end.
    fn of([start, end]: [f64; 2], length: f64) -> Self {
        match start < length {
            true => Self {
                start,
                end: end.min(length),
            },
            false => Self {
                start: 0.,
                end: length,
            },
        }
    }
}

/// Keep the rounded seek inside the cut even when it lasts less than a millisecond.
fn segment_bounds(start: f64, end: f64) -> (f64, f64) {
    let inset = ROUNDING.min((end - start) / 4.);
    (start + inset, end - inset)
}

fn cuts(list: &str, length: f64) -> Option<Vec<Span>> {
    exact_linux_api::videos::cuts(list, length, |start, end| Some(Span { start, end }))
}

/// Which pictures the window gets. The threads of the pipeline read it for each one.
#[derive(Default)]
struct Gate {
    /// The segment that the sink has reached.
    at: Option<Seqnum>,
    /// The first picture of that segment has come.
    begun: bool,
    /// The first segment of the stream plays as it is, without a seek that would load it again.
    first: bool,
    /// The video has played, or the app has moved it.
    moved: bool,
    /// The segments that may show: the one that plays, and those behind it.
    open: Vec<Seqnum>,
}

struct Run {
    pipe: gst::Element,
    guide: Guide,
    /// The video comes from a web address.
    remote: bool,
    /// The stream has too little data to play on.
    starved: bool,
    gate: Arc<Mutex<Gate>>,
    out: Arc<dyn Fn(Said) + Send + Sync>,
    facts: VideoFacts,
    /// The length of the file, once it is open.
    length: Option<f64>,
    /// A move that came before that.
    early: Option<f64>,
    span: Span,
    /// The parts of a video with a list of them. It has no other part then.
    cuts: Vec<Span>,
    /// The part that the app set for the end of this one.
    next: Option<Span>,
    seek: Option<Seqnum>,
    /// Where the last move goes.
    goal: f64,
    /// The first picture after the last move has come.
    arrived: bool,
    /// The last segment that has been read to its end.
    done: Option<Seqnum>,
    /// The segments that are queued behind this one. Only a list of cuts has more than one.
    queued: VecDeque<(Seqnum, Span)>,
    plays: bool,
    /// The app has heard that the pictures move, and nothing has stopped them since.
    moves: bool,
    /// The player stands at the end of its part. Play then starts the part again.
    rests: bool,
    told: Instant,
    /// The last position near the end, and when the player reached it.
    still: (f64, Instant),
}

impl Drop for Run {
    fn drop(&mut self) {
        let _ = self.pipe.set_state(gst::State::Null);
        if let Some(bus) = self.pipe.bus() {
            bus.unset_sync_handler();
        }
    }
}

impl Run {
    fn open(
        uri: &str,
        guide: Guide,
        facts: VideoFacts,
        turns: Sender<Turn>,
        out: Arc<dyn Fn(Said) + Send + Sync>,
    ) -> Result<Self, glib::BoolError> {
        let failed = |_| glib::bool_error!("GStreamer cannot start");
        gst::init().map_err(failed)?;
        let remote = !uri.starts_with("file:");
        let gate = Arc::new(Mutex::new(Gate {
            first: remote && facts.time.is_none() && facts.part == WHOLE && facts.rate == 1.,
            ..Gate::default()
        }));
        let caps = gst::Caps::builder("video/x-raw")
            .field("format", "RGBx")
            .field("pixel-aspect-ratio", gst::Fraction::new(1, 1));
        let sink = AppSink::builder().caps(&caps.build()).build();
        let pad = sink.static_pad("sink").unwrap();
        let entered = gate.clone();
        pad.add_probe(gst::PadProbeType::EVENT_DOWNSTREAM, move |_, info| {
            if let Some(event) = info
                .event()
                .filter(|e| e.type_() == gst::EventType::Segment)
            {
                let mut gate = entered.lock().unwrap();
                (gate.at, gate.begun) = (Some(event.seqnum()), false);
                if gate.first && gate.open.is_empty() {
                    gate.open = vec![event.seqnum()];
                }
            }
            gst::PadProbeReturn::Ok
        });
        let show = {
            let (gate, out, turns) = (gate.clone(), out.clone(), turns.clone());
            // A pause prerolls the picture after the one that shows. Only a move shows that one.
            move |sample: gst::Sample, rests: bool| {
                let mut gate = gate.lock().unwrap();
                if rests && (gate.begun || gate.at.as_ref() != gate.open.first()) {
                    return;
                }
                let (at, begun) = (gate.at, std::mem::replace(&mut gate.begun, true));
                if let Some(at) = at.filter(|_| !begun) {
                    let _ = turns.send(Turn::Arrived(at));
                }
                if at.is_some_and(|at| gate.open.contains(&at)) {
                    if let Some(picture) = picture(sample, !gate.moved) {
                        out(Said::Picture(picture));
                    }
                }
            }
        };
        let moved = show.clone();
        sink.set_callbacks(
            AppSinkCallbacks::builder()
                .new_preroll(move |sink| {
                    moved(sink.pull_preroll().map_err(|_| gst::FlowError::Eos)?, true);
                    Ok(gst::FlowSuccess::Ok)
                })
                .new_sample(move |sink| {
                    show(sink.pull_sample().map_err(|_| gst::FlowError::Eos)?, false);
                    Ok(gst::FlowSuccess::Ok)
                })
                .build(),
        );
        let pipe = pipeline(uri, &sink, facts.volume)?;
        guide.pace(facts.rate);
        guide.watch(&pipe);
        let bus = pipe.bus().unwrap();
        bus.set_sync_handler(move |_, message| {
            use gst::MessageType as M;
            if matches!(
                message.type_(),
                M::Error | M::Eos | M::SegmentDone | M::AsyncDone | M::Buffering
            ) {
                let _ = turns.send(Turn::Bus(message.clone()));
            }
            gst::BusSyncReply::Drop
        });
        let run = Self {
            pipe,
            guide,
            remote,
            starved: false,
            gate,
            out,
            facts,
            length: None,
            early: None,
            span: Span { start: 0., end: 0. },
            cuts: Vec::new(),
            next: None,
            seek: None,
            goal: 0.,
            arrived: false,
            done: None,
            queued: VecDeque::new(),
            plays: false,
            moves: false,
            rests: false,
            told: Instant::now(),
            still: (0., Instant::now()),
        };
        // A file that cannot open says why on the bus.
        let _ = run.pipe.set_state(gst::State::Paused);
        Ok(run)
    }

    fn say(&self, event: EventKind, time: Option<f64>) {
        (self.out)(Said::Event(event, time));
    }

    fn hear(&mut self, turn: Turn) {
        match turn {
            Turn::Facts(facts) => self.follow(facts),
            Turn::Seek(second) if self.length.is_none() => {
                self.early = Some(second);
                self.skip();
            }
            Turn::Seek(second) => self.go(second),
            Turn::Arrived(at) if Some(at) == self.seek => {
                self.arrived = true;
                self.tell(self.position());
                self.runs();
            }
            Turn::Arrived(at) => {
                if self.queued.front().is_some_and(|(queued, _)| *queued == at) {
                    self.reach();
                }
            }
            Turn::Bus(message) if self.owns(&message) => self.heard(&message),
            Turn::Bus(_) => {}
            Turn::End => {}
        }
    }

    /// The player has come to the segment that is queued behind this one.
    fn reach(&mut self) {
        let Some((seek, span)) = self.queued.pop_front() else {
            return;
        };
        self.seek = Some(seek);
        match self.wanted() {
            Some(next) => {
                self.enter(next);
                match next == span {
                    true => self.guard(),
                    false => self.jump(next.start),
                }
            }
            None => self.rest(),
        }
    }

    /// Whether the time has stood still, as it does where no picture follows.
    fn stands(&mut self) -> bool {
        let at = self.position();
        if at != self.still.0 {
            self.still = (at, Instant::now());
        }
        // The demuxer can already have finished later cuts while this one still plays.
        let elapsed = self.still.1.elapsed();
        elapsed > STILL
            && (self.cuts.is_empty()
                || elapsed.as_secs_f64() * self.facts.rate >= self.span.end - at)
    }

    /// Keeps the first segment back, because the app wants another part while the video opens.
    fn skip(&self) {
        *self.gate.lock().unwrap() = Gate::default();
    }

    /// Whether the demuxer has failed before anything has played.
    fn lost(&self, message: &gst::Message) -> bool {
        self.length.is_none()
            && message.type_() == gst::MessageType::Error
            && self.owns(message)
            && stream::is_demuxer(message.src())
    }

    /// Whether the message is from this pipeline, and not from one that it replaces.
    fn owns(&self, message: &gst::Message) -> bool {
        let source = message.src();
        source.is_some_and(|s| s == &self.pipe || s.has_as_ancestor(&self.pipe))
    }

    fn heard(&mut self, message: &gst::Message) {
        use gst::MessageView as M;
        match message.view() {
            M::AsyncDone(_) if self.length.is_none() => {
                let length = self.pipe.query_duration::<gst::ClockTime>();
                let length = length.map_or(f64::INFINITY, seconds);
                self.length = Some(length);
                self.span = Span::of(self.facts.part, length);
                if let Some(list) = &self.facts.cuts {
                    let Some(cuts) = cuts(list, length) else {
                        self.fail(&format!("the file has no cuts `{list}`"));
                        return;
                    };
                    self.cuts = cuts;
                    self.span = self.cuts[0];
                }
                if length.is_finite() {
                    self.say(EventKind::Durationchange, Some(length));
                }
                let time = self.early.take().or(self.facts.time);
                if let Some(second) = time {
                    self.find(second);
                }
                let first = {
                    let mut gate = self.gate.lock().unwrap();
                    gate.moved = time.is_some();
                    gate.open.first().copied()
                };
                match first {
                    Some(first) => (self.seek, self.arrived) = (Some(first), true),
                    None => self.jump(self.within(time.unwrap_or(self.span.start))),
                }
                self.rests = (self.facts.paused || !self.cuts.is_empty())
                    && time.is_some_and(|time| time >= self.span.end);
                if !self.facts.paused && !self.rests {
                    self.play();
                }
            }
            M::SegmentDone(_) => self.done = Some(message.seqnum()),
            M::Buffering(buffering) => {
                let starved = buffering.percent() < 100;
                if starved != std::mem::replace(&mut self.starved, starved) && self.plays {
                    self.moves = false;
                    self.run();
                    self.runs();
                }
            }
            M::Eos(_) if self.plays && !self.remote => self.rest(),
            M::Eos(_) if self.plays && Some(message.seqnum()) == self.seek => match self.wanted() {
                Some(next) => {
                    self.enter(next);
                    self.jump(next.start);
                }
                None => self.rest(),
            },
            M::Error(error) => {
                self.fail(&error.error().to_string());
            }
            _ => {}
        }
    }

    fn fail(&mut self, why: &str) {
        eprintln!("exact: video {}: {why}", self.facts.source);
        let _ = self.pipe.set_state(gst::State::Null);
        // Without a length, nothing that the app asks later starts the player.
        (self.plays, self.length) = (false, None);
        self.say(EventKind::Error, None);
    }

    /// Queues what follows, or stops, when the end is near. Answers how long nothing is due.
    fn step(&mut self) -> Option<Duration> {
        if !self.plays || !self.arrived && self.done != self.seek {
            return None;
        }
        if !self.arrived {
            // The sink has no time of its own before its first picture. A move behind the last
            // one of the file brings none.
            let wait = PICTURE.saturating_sub(self.told.elapsed());
            if !wait.is_zero() {
                return Some(wait);
            }
            self.arrived = true;
        }
        let mut wait = TICK.saturating_sub(self.told.elapsed());
        if wait.is_zero() {
            self.tell(self.position());
            wait = TICK;
        }
        // A cut can be shorter than the lead, so the next one is queued once the last has been read.
        if let Some(next) = self.follows() {
            self.queue(next);
        }
        if self.queued.is_empty() && self.done == self.seek {
            let next = self.wanted();
            let left = match self.stands() {
                true => 0.,
                false => (self.span.end - 2. * ROUNDING - self.still.0) / self.facts.rate,
            };
            let left = left - if next.is_some() { LEAD } else { 0. };
            if left > 0. {
                let left = Duration::from_secs_f64(left.min(wait.as_secs_f64()));
                return Some(left.max(Duration::from_millis(1)));
            }
            match next {
                Some(next) => self.queue(next),
                None => {
                    self.rest();
                    return None;
                }
            }
        }
        // A cut behind the last picture of the file brings none that could tell of it.
        if !self.cuts.is_empty() && !self.queued.is_empty() && self.stands() {
            self.reach();
        }
        Some(wait)
    }

    /// The cut to queue, once the last one has been read.
    fn follows(&self) -> Option<Span> {
        let last = self.queued.back().copied();
        let (seek, span) = last.map_or((self.seek, self.span), |(seek, span)| (Some(seek), span));
        self.after(span).filter(|_| self.done == seek)
    }

    fn after(&self, span: Span) -> Option<Span> {
        self.cuts.iter().find(|cut| cut.start >= span.end).copied()
    }

    /// Puts a segment behind the last one. Nothing is flushed, so its first picture and its sound
    /// follow without a gap.
    fn queue(&mut self, next: Span) {
        let seek = self.segment(gst::SeekFlags::SEGMENT, next.start, next.end);
        self.queued.push_back((seek.seqnum(), next));
        self.guard();
        self.send(seek);
    }

    /// What plays after this part.
    fn wanted(&self) -> Option<Span> {
        if !self.cuts.is_empty() {
            return self.after(self.span);
        }
        self.next.or(self.facts.repeats.then_some(self.span))
    }

    fn follow(&mut self, facts: VideoFacts) {
        let old = std::mem::replace(&mut self.facts, facts);
        if old.volume != self.facts.volume {
            self.pipe.set_property("volume", self.facts.volume);
        }
        if old.rate != self.facts.rate {
            self.guide.pace(self.facts.rate);
        }
        let Some(length) = self.length else {
            if self.facts.part != WHOLE || self.facts.time.is_some() || self.facts.rate != 1. {
                self.skip();
            }
            return;
        };
        let before = self.seek;
        let asked = Span::of(self.facts.part, length);
        let time = self.facts.time.filter(|_| old.time != self.facts.time);
        let mut starts = self.facts.repeats && !old.repeats && self.rests && !self.facts.paused;
        if self.cuts.is_empty() && asked != self.next.unwrap_or(self.span) {
            self.next = (asked != self.span).then_some(asked);
            self.gate.lock().unwrap().moved = true;
            if !self.plays {
                if let Some(next) = self.next.take() {
                    self.span = next;
                    if time.is_none() {
                        self.jump(next.start);
                    }
                    starts = !self.facts.paused;
                }
            }
        }
        if let Some(time) = time {
            self.go(time);
            // A video that starts with a move plays from there, also at the end of its part.
            self.rests &= !starts;
        } else if old.rate != self.facts.rate && self.seek == before && !self.rests {
            let at = if self.arrived {
                self.position()
            } else {
                self.goal
            };
            // The pictures go on at the new speed.
            let moves = self.moves;
            self.jump(self.within(at));
            self.moves = moves;
        }
        if self.facts.paused && self.plays {
            let _ = self.pipe.set_state(gst::State::Paused);
            self.plays = false;
            self.tell(self.position());
            self.say(EventKind::Pause, None);
        } else if !self.facts.paused && !self.plays && (starts || old.paused) {
            self.play();
        }
        self.guard();
    }

    fn play(&mut self) {
        if self.rests {
            self.span = *self.cuts.first().unwrap_or(&self.span);
            self.jump(self.span.start);
        }
        self.gate.lock().unwrap().moved = true;
        (self.plays, self.moves) = (true, false);
        self.told = Instant::now();
        self.still.1 = self.told;
        self.run();
        self.say(EventKind::Play, None);
        self.runs();
    }

    /// Starts the clock, or stops it while a stream waits for data.
    fn run(&self) {
        let _ = self.pipe.set_state(match self.starved {
            true => gst::State::Paused,
            false => gst::State::Playing,
        });
    }

    /// Tells the app that the pictures move.
    fn runs(&mut self) {
        if self.plays && self.arrived && !self.starved && !self.moves {
            self.moves = true;
            self.say(EventKind::Playing, Some(self.position()));
        }
    }

    /// Moves to a time that the app names. One in the next part starts that part.
    fn go(&mut self, second: f64) {
        self.gate.lock().unwrap().moved = true;
        if let Some(next) = self
            .next
            .take_if(|next| (next.start..next.end).contains(&second))
        {
            self.span = next;
        }
        self.find(second);
        self.jump(self.within(second));
        self.rests = !self.plays && second >= self.span.end;
    }

    /// Enters the cut with this second of the file, the next one for a second between two, or the
    /// last.
    fn find(&mut self, second: f64) {
        let cut = self.cuts.iter().find(|cut| second < cut.end);
        if let Some(cut) = cut.or(self.cuts.last()) {
            self.span = *cut;
        }
    }

    fn within(&self, second: f64) -> f64 {
        second.min(self.span.end - LAST).max(self.span.start)
    }

    fn enter(&mut self, next: Span) {
        if next != self.span {
            self.tell(self.span.end);
            self.say(EventKind::Ended, None);
            (self.span, self.next) = (next, None);
            self.still = (next.start, Instant::now());
        }
    }

    fn rest(&mut self) {
        let _ = self.pipe.set_state(gst::State::Paused);
        let played = std::mem::replace(&mut self.plays, false);
        self.rests = true;
        self.tell(self.position());
        // The app can pause just before the player hears that the part has ended.
        if played {
            self.say(EventKind::Pause, None);
        }
        self.say(EventKind::Ended, None);
    }

    fn jump(&mut self, second: f64) {
        let kind = match self.remote {
            true => gst::SeekFlags::empty(),
            false => gst::SeekFlags::SEGMENT,
        };
        let seek = self.segment(gst::SeekFlags::FLUSH | kind, second, self.span.end);
        (self.seek, self.goal) = (Some(seek.seqnum()), second);
        (self.arrived, self.rests) = (false, false);
        self.queued.clear();
        self.moves = false;
        self.told = Instant::now();
        self.still.1 = self.told;
        self.guard();
        self.send(seek);
    }

    fn segment(&self, flags: gst::SeekFlags, start: f64, end: f64) -> gst::Event {
        let (start, end) = segment_bounds(start, end);
        let time = |second: f64| gst::ClockTime::from_nseconds((second * 1e9) as u64);
        // An open end would keep the one of the segment before.
        let stop = end.is_finite().then(|| time(end));
        gst::event::Seek::new(
            self.facts.rate,
            flags | gst::SeekFlags::ACCURATE,
            gst::SeekType::Set,
            time(start),
            gst::SeekType::Set,
            stop,
        )
    }

    fn send(&mut self, seek: gst::Event) {
        if !self.pipe.send_event(seek) {
            eprintln!(
                "exact: video {}: the file cannot be searched",
                self.facts.source
            );
            self.say(EventKind::Error, None);
        }
    }

    /// Keeps the pictures of a queued segment back if the app has set another part since.
    fn guard(&self) {
        let wanted = |span| !self.cuts.is_empty() || self.wanted() == Some(span);
        let queued = self.queued.iter().filter(|(_, span)| wanted(*span));
        let all = self.seek.into_iter().chain(queued.map(|(seek, _)| *seek));
        self.gate.lock().unwrap().open = all.collect();
    }

    fn position(&self) -> f64 {
        let end = self.span.end;
        if self.rests && end.is_finite() {
            return end;
        }
        let at = self.pipe.query_position::<gst::ClockTime>();
        at.map_or(self.span.start, seconds)
            .clamp(self.span.start, end)
    }

    fn tell(&mut self, time: f64) {
        self.told = Instant::now();
        self.say(EventKind::Timeupdate, Some(time));
    }
}

/// The player of `uri`, which hands its pictures to `sink`.
pub(super) fn pipeline(
    uri: &str,
    sink: &AppSink,
    volume: f64,
) -> Result<gst::Element, glib::BoolError> {
    // A camera can record on its side and say so in the file.
    let turned = gst::ElementFactory::make("videoflip").build()?;
    turned.set_property_from_str("video-direction", "auto");
    // At another speed it keeps the pitch of the sound, as a browser does.
    let tempo = gst::ElementFactory::make("scaletempo").build()?;
    // Only the third version follows the renditions of a stream.
    let playbin = match uri.starts_with("file:") {
        true => "playbin",
        false => "playbin3",
    };
    let pipe = gst::ElementFactory::make(playbin)
        .property("uri", uri)
        .property("video-filter", &turned)
        .property("audio-filter", &tempo)
        .property("video-sink", sink)
        .property("volume", volume)
        .build()?;
    pipe.set_property_from_str("flags", "video+audio+soft-volume");
    Ok(pipe)
}

fn seconds(time: gst::ClockTime) -> f64 {
    time.nseconds() as f64 / 1e9
}

/// The bytes of a picture, which has one plane.
struct Plane(VideoFrame<gstreamer_video::video_frame::Readable>);

impl AsRef<[u8]> for Plane {
    fn as_ref(&self) -> &[u8] {
        self.0.plane_data(0).unwrap_or_default()
    }
}

pub(super) fn picture(sample: gst::Sample, opens: bool) -> Option<Picture> {
    let info = VideoInfo::from_caps(sample.caps()?).ok()?;
    let frame = VideoFrame::from_buffer_readable(sample.buffer_owned()?, &info).ok()?;
    let (width, height) = (frame.width(), frame.height());
    let stride = usize::try_from(*frame.plane_stride().first()?).ok()?;
    // The length of a plane follows from its rows. A shorter buffer would be read past its end.
    let bytes = frame.plane_offset().first()? + stride * height as usize;
    let whole = stride >= width as usize * 4 && frame.buffer().size() >= bytes;
    whole.then(|| Picture {
        size: (width as i32, height as i32),
        stride,
        rgbx: glib::Bytes::from_owned(Plane(frame)),
        opens,
    })
}

#[test]
fn seeded_cuts_need_a_finite_end_even_before_the_duration_is_known() {
    assert!(cuts("0:inf", f64::INFINITY).is_none());
}

#[test]
fn seeded_a_short_segment_stays_inside_its_cut() {
    for start in [3.999, 3.9999] {
        let (from, to) = segment_bounds(start, 4.);
        assert!(start <= from && from < to && to <= 4., "{from}..{to}");
    }
}

#[test]
fn seeded_a_decoder_stall_does_not_end_a_cut_early() {
    use super::tests::{part, NUMBERS};

    let facts = VideoFacts {
        cuts: Some("0:1.5,1.5:2.5".into()),
        paused: true,
        ..part(0., f64::INFINITY)
    };
    let (tx, rx) = channel();
    let uri = glib::filename_to_uri(NUMBERS, None).unwrap();
    let mut run = Run::open(&uri, Guide::default(), facts, tx, Arc::new(|_| {})).unwrap();
    while !run.arrived {
        run.hear(rx.recv_timeout(Duration::from_secs(10)).unwrap());
    }
    // Keep the pipeline at preroll while the player waits for its next picture.
    run.plays = true;
    let next = Seqnum::next();
    run.queued.push_back((next, run.cuts[1]));
    run.done = Some(next);
    run.still = (run.position(), Instant::now() - STILL);
    run.step();
    assert_eq!(run.span, run.cuts[0]);

    // The first cut ends where the second starts. Its wait belongs to it alone.
    run.still = (run.span.end, Instant::now() - PICTURE);
    run.reach();
    assert!(!run.stands());
}
