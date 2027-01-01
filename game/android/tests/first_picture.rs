//! The first picture `Pump::drive` reports when the display answers its
//! pictures out of order (LLP 1183.014 N6). A recording device holds back
//! every reply to the first picture until a picture after the second has been
//! submitted, and says the second was shown: the display shows picture 2
//! while picture 1 is pending, and only a later turn says picture 1 was
//! queued. The report waits for picture 1, and is `Queued`. The seeded host
//! reports what it has latched without waiting, as a host that knows nothing
//! of pending pictures would, and is refused.
#![cfg(any(target_os = "android", target_os = "linux"))]

#[allow(dead_code)]
#[path = "../../host/tests/interim/picture.rs"]
mod picture;

use exact_android_shell::{
    monotonic_ns, Insets, LaunchClock, Lifecycle, RawViewFacts, ShellCrossing,
};
use exact_game_android::{
    AndroidFrameHost, AndroidSurfaceOps, AtomicSaveWriter, Lease, Pictured, Pictures,
    PlatformClocks, Pump,
};
use exact_game_host::{
    Counts, Event, Failed, FrameAnswer, FrameClock, Input, Level, Made, Next, Occupancy,
    RecordAnswer, Refusal, RegisterBundle, ViewFacts, WallTime, World,
};
use exact_game_hosted::DeviceEvent;
use exact_game_mount::{
    channel, Closure, FrameExecutor, FrameHost, Launch, Mount, NoticeWake, Output, TargetKind, Wait,
};
use exact_gpu_device::{
    Capabilities, Device, Format, Frame, Presentation, Recorder, Reply, ReplyBody, SubmissionId,
    SurfaceId,
};
use std::cell::RefCell;
use std::num::NonZeroU32;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const PERIOD: u64 = 16_666_667;
const SURFACE: SurfaceId = SurfaceId(1);

/// What the device did with the first two pictures' replies.
#[derive(Default)]
struct Log {
    /// Picture submissions, in order.
    pictures: Vec<SubmissionId>,
    /// The first picture's replies, held back.
    held: Vec<Reply>,
    /// The second picture was said to be shown while the first was held.
    shown_while_held: bool,
    /// The first picture's replies were given to the mount.
    released: bool,
    /// `released`, for the Activity thread, which ends the run only after it.
    answered: Arc<AtomicBool>,
}

impl Log {
    fn first(&self) -> Option<SubmissionId> {
        self.pictures.first().copied()
    }

    fn second(&self) -> Option<SubmissionId> {
        self.pictures.get(1).copied()
    }

    /// Picture 1 is answered once a picture after picture 2 was submitted,
    /// which is a later turn than picture 2's answer.
    fn release(&self) -> bool {
        !self.released && self.shown_while_held && self.pictures.len() > 2
    }
}

/// A recording device whose display answers the second picture before the
/// first.
struct Held {
    recorder: Recorder,
    log: Rc<RefCell<Log>>,
}

impl Device for Held {
    fn capabilities(&self) -> Capabilities {
        self.recorder.capabilities()
    }
    fn generation(&self) -> u32 {
        self.recorder.generation()
    }
    fn compiles_source(&self) -> bool {
        self.recorder.compiles_source()
    }
    fn submit(&mut self, id: SubmissionId, frame: &Frame) {
        self.recorder.submit(id, frame);
        if frame.picture().is_some() {
            self.log.borrow_mut().pictures.push(id);
        }
    }
    fn poll(&mut self) -> Vec<Reply> {
        let mut log = self.log.borrow_mut();
        let (first, second) = (log.first(), log.second());
        let mut replies = if log.release() {
            log.released = true;
            log.answered.store(true, Ordering::SeqCst);
            std::mem::take(&mut log.held)
        } else {
            vec![]
        };
        for mut reply in self.recorder.poll() {
            if Some(reply.submission) == first && !log.released {
                log.held.push(reply);
                continue;
            }
            if Some(reply.submission) == second && matches!(reply.body, ReplyBody::Presentation(_))
            {
                reply.body =
                    ReplyBody::Presentation(Presentation::Presented { at: monotonic_ns() });
                log.shown_while_held = !log.released;
            }
            replies.push(reply);
        }
        replies
    }
}

impl Held {
    /// Whether a poll returns a reply now.
    fn ready(&self) -> bool {
        self.recorder.has_replies() || self.log.borrow().release()
    }
}

/// An executor whose display offers an update whenever it is asked for one.
#[derive(Default)]
struct Paced {
    asking: bool,
}

impl FrameExecutor<Held> for Paced {
    type Binding = ();
    fn wait(
        &mut self,
        wake: &NoticeWake,
        deadline: Option<u64>,
        _: u64,
    ) -> Result<Wait<()>, String> {
        loop {
            if wake.interrupted() {
                return Ok(Wait::Wake);
            }
            let now = monotonic_ns();
            if deadline.is_some_and(|at| at <= now) {
                return Ok(Wait::Deadline);
            }
            if self.asking {
                return Ok(Wait::Update {
                    target: now + PERIOD,
                    period: PERIOD,
                    kind: TargetKind::Display,
                    binding: (),
                });
            }
            std::thread::park_timeout(Duration::from_millis(2));
        }
    }
    fn updates(&mut self, enabled: bool) -> Result<(), String> {
        self.asking = enabled;
        Ok(())
    }
    fn poll_by(&self, d: &Held) -> Option<u64> {
        d.ready().then_some(0)
    }
    fn expires(&self, _: &Held, _: SubmissionId, began: u64) -> u64 {
        began + 10_000_000_000
    }
    fn visible(&mut self, _: &mut Held, _: bool) -> Result<(), String> {
        Ok(())
    }
    fn rate(&mut self, _: &mut Held, _: SurfaceId, _: NonZeroU32) -> Result<(), String> {
        Ok(())
    }
    fn register(&mut self, _: &mut Held, _: &[u8]) -> Result<(), String> {
        Ok(())
    }
    fn end_generation(&mut self, device: &mut Held) -> Vec<Reply> {
        device.poll()
    }
    fn close_retained_generation(&mut self) -> Vec<Reply> {
        vec![]
    }
    fn recover(&mut self, _: Option<Held>, _: u32) -> Result<Held, String> {
        Err("this device is not recovered".into())
    }
}

struct Surface;

impl AndroidSurfaceOps<Held> for Surface {
    type Window = Lease<()>;
    fn attach(&mut self, d: &mut Held, _: &Lease<()>, _: [u32; 2]) -> Result<SurfaceId, Refusal> {
        d.recorder.attach(SURFACE);
        Ok(SURFACE)
    }
    fn resize(&mut self, _: &mut Held, _: [u32; 2]) -> Result<(), Refusal> {
        Ok(())
    }
    fn fits(&mut self, _: &mut Held, _: [u32; 2]) -> bool {
        true
    }
    fn detach(&mut self, _: &mut Held) -> Result<Closure, Refusal> {
        Ok(Closure::Released)
    }
    fn close_lost(&mut self, _: &mut Held) {}
}

/// A world that draws one picture every frame.
struct Drawing {
    picture: picture::Picture,
    facts: Option<ViewFacts>,
}

impl World<DeviceEvent> for Drawing {
    fn shaders(&mut self, f: Format, g: u32, _: &mut RegisterBundle<'_>) -> Result<(), Refusal> {
        self.picture.install(f, g)
    }
    fn view(&mut self, facts: ViewFacts) -> Result<[u32; 2], Refusal> {
        self.facts = Some(facts);
        facts.pixels()
    }
    fn admit(&mut self, _: Input<'_, DeviceEvent>) -> Result<(), Refusal> {
        Ok(())
    }
    fn frame(&mut self, c: FrameClock, out: &mut Frame) -> Result<FrameAnswer, Failed> {
        let facts = self
            .facts
            .ok_or_else(|| Refusal("attach the view before drawing".into()))?;
        let mut answer = FrameAnswer {
            arrival_upload: false,
            next: Next::Frame,
            inputs: Counts::default(),
            occupancy: Occupancy::default(),
            picture: None,
            max_hz: NonZeroU32::new(60).unwrap(),
        };
        if let Some(texture) = self.picture.prepare(facts, out)? {
            self.picture.draw(texture, facts, c.target, 0, out);
            answer.picture = Some(texture);
        }
        Ok(answer)
    }
    fn record(&mut self, _: &mut String) -> Result<RecordAnswer, Refusal> {
        Ok(RecordAnswer {
            sequence: None,
            refused: vec![],
        })
    }
    fn state(&mut self, _: Event, _: WallTime) -> Result<(), Refusal> {
        Ok(())
    }
    fn pressure(&mut self, _: Level, _: Level) {}
    fn replies(&mut self, _: &[Reply]) {}
    fn save(&mut self, _: WallTime) -> Result<Vec<u8>, Refusal> {
        Ok(vec![])
    }
}

type Host = AndroidFrameHost<Held, Paced, Surface, PlatformClocks>;

/// The Android frame host, which reports the first picture once every
/// picture before it has settled.
struct Waiting(Host);

/// A seeded host that reports the first picture it has latched at once.
struct Eager(Host);

macro_rules! delegate {
    ($host:ident) => {
        impl FrameHost<Held> for $host {
            type Executor = Paced;
            type Window = Lease<()>;
            fn executor(&mut self) -> &mut Paced {
                self.0.executor()
            }
            fn format(&self) -> Format {
                self.0.format()
            }
            fn monotonic(&self) -> exact_game_host::HostTime {
                self.0.monotonic()
            }
            fn wall(&self) -> WallTime {
                self.0.wall()
            }
            fn attach(
                &mut self,
                d: &mut Held,
                w: &Lease<()>,
                p: [u32; 2],
            ) -> Result<SurfaceId, Refusal> {
                self.0.attach(d, w, p)
            }
            fn resize(&mut self, d: &mut Held, p: [u32; 2]) -> Result<(), Refusal> {
                self.0.resize(d, p)
            }
            fn fits(&mut self, d: &mut Held, p: [u32; 2]) -> bool {
                self.0.fits(d, p)
            }
            fn detach(&mut self, d: &mut Held) -> Result<Closure, Refusal> {
                self.0.detach(d)
            }
            fn close_lost(&mut self, d: &mut Held) {
                self.0.close_lost(d)
            }
            fn envelope(&mut self, b: &[u8], aside: Option<&Refusal>) -> Result<(), Refusal> {
                self.0.envelope(b, aside)
            }
            fn output(&mut self, v: Output) {
                self.0.output(v)
            }
        }
    };
}

delegate!(Waiting);
delegate!(Eager);

impl Pictures for Waiting {
    fn first_picture(&self, unsettled: Option<SubmissionId>) -> Option<Pictured> {
        self.0.first_picture(unsettled)
    }
}

impl Pictures for Eager {
    fn first_picture(&self, _: Option<SubmissionId>) -> Option<Pictured> {
        self.0.first_picture(None)
    }
}

/// What `pictured` was called with, and whether picture 1 had been answered
/// by then.
type Reported = Vec<(Pictured, bool)>;

/// Mounts the drawing world on the held device through `host` and runs
/// `Pump::drive` until the Activity ends, which it does once the first
/// picture is reported and picture 1 answered, or after three seconds.
fn drive<H: FrameHost<Held, Window = Lease<()>> + Pictures>(
    label: &str,
    host: impl FnOnce(Host) -> H,
    log: Rc<RefCell<Log>>,
) -> Result<Reported, String> {
    let dir = std::env::temp_dir().join(format!(
        "exact-game-android-first-picture-{label}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let saves = AtomicSaveWriter::open(&dir, "game").map_err(|Refusal(why)| why)?;
    let inner = AndroidFrameHost::new(
        Paced::default(),
        Surface,
        PlatformClocks,
        LaunchClock::start(|| (1_000_000, 0)),
        saves,
        1,
    );
    let (main, mut frame) = ShellCrossing::<()>::new().split();
    let now = monotonic_ns();
    let raw = RawViewFacts {
        width_px: 64,
        height_px: 64,
        density: 1.0,
        status: Insets([0; 4]),
        navigation: Insets([0; 4]),
        caption: Insets([0; 4]),
        cutout: Insets([0; 4]),
    };
    main.open_window((), raw, now, now)
        .expect("the crossing takes the window");
    let mut pump = Pump::new(34);
    let mut batch = frame.drain();
    let (lease, facts, at) = pump
        .opening(&mut batch)
        .map_err(|Refusal(why)| why)?
        .expect("the window is handed over");
    let (mut handle, notices) = channel::<DeviceEvent, Lease<()>>();
    pump.register_wake(&frame, notices.wake());
    let device = Held {
        recorder: Recorder::new(1, Capabilities::default()),
        log: log.clone(),
    };
    let make = |_: &str, _: Option<&[u8]>, _: WallTime| {
        Ok(Made::Ready {
            world: Box::new(Drawing {
                picture: picture::Picture::new(false),
                facts: None,
            }) as Box<dyn World<DeviceEvent>>,
            occupancy: Occupancy::default(),
        })
    };
    let launch = Launch {
        make,
        args: "{}",
        at,
        kept: None,
        window: lease,
        facts,
    };
    let mut mount = Mount::open(host(inner), device, notices, launch)
        .map_err(|Refusal(why)| why)?
        .expect("a live mount");
    let pictured = Arc::new(AtomicBool::new(false));
    let seen = pictured.clone();
    let answered = log.borrow().answered.clone();
    let activity = std::thread::spawn(move || {
        let began = Instant::now();
        while !(seen.load(Ordering::SeqCst) && answered.load(Ordering::SeqCst))
            && began.elapsed() < Duration::from_secs(3)
        {
            std::thread::sleep(Duration::from_millis(5));
        }
        let at = monotonic_ns();
        assert!(main.lifecycle(Lifecycle::Destroy, 1_000_000 + at, at));
    });
    let mut reported = vec![];
    let result = pump.drive(&mut mount, &mut frame, &mut handle, |kind| {
        reported.push((kind, log.borrow().released));
        pictured.store(true, Ordering::SeqCst);
    });
    activity.join().unwrap();
    drop(mount);
    let _ = std::fs::remove_dir_all(dir);
    result.map_err(|Refusal(why)| why)?;
    Ok(reported)
}

/// The report, or what is wrong with it: one report, `Queued`, made only
/// after picture 1 was answered, in a run whose display showed picture 2
/// while picture 1 was pending. A report made while picture 1 was pending is
/// refused for that, whether or not picture 1 was answered before the run
/// ended.
fn check<H: FrameHost<Held, Window = Lease<()>> + Pictures>(
    label: &str,
    host: impl FnOnce(Host) -> H,
) -> Result<(), String> {
    let log = Rc::new(RefCell::new(Log::default()));
    let reported = drive(label, host, log.clone())?;
    let log = log.borrow();
    if !log.shown_while_held {
        return Err("the display did not show picture 2 while picture 1 was held".into());
    }
    if let [(kind, false)] = reported[..] {
        return Err(format!(
            "the first picture was reported {kind:?} while picture 1 was pending"
        ));
    }
    if !log.released {
        return Err("the display did not answer picture 1 before the run ended".into());
    }
    match reported[..] {
        [(Pictured::Queued, true)] => Ok(()),
        _ => Err(format!("the first picture was reported as {reported:?}")),
    }
}

#[test]
fn the_first_picture_waits_for_an_earlier_pending_picture_and_is_queued() {
    check("waiting", Waiting).unwrap();
}

#[test]
fn seeded_a_host_that_reports_its_latch_at_once_reports_presented_while_picture_one_is_pending() {
    let why = check("eager", Eager).unwrap_err();
    println!("refused: {why}");
    assert!(
        why.contains("reported Presented while picture 1 was pending"),
        "refused for another reason: {why}"
    );
}
