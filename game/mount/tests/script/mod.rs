//! Pacing and observation doubles. Commands still pass the device validator.
use super::*;
use exact_gpu_device::{Device, Presentation};
use std::{cell::RefCell, num::NonZeroU32, rc::Rc};

type DuringUpdate = Box<dyn FnOnce(&NoticeWake)>;

#[derive(Default)]
pub struct Trace {
    pub bindings_released: usize,
    pub releases_at_completion: Vec<usize>,
    pub after_binding: Option<Box<dyn FnOnce()>>,
    pub during_detach: Vec<Reply>,
    pub during_window_close: Vec<Reply>,
    pub settled_at_close: Vec<Reading>,
    pub during_recover: Vec<Reply>,
    pub refuse_recovery: Option<Box<dyn FnOnce()>>,
    pub refuse_rotated_attach: bool,
    /// Readings the host held when it refused an attachment.
    pub at_refused_attach: Option<Vec<Reading>>,
    /// The surface the next attachment names, in place of `SURFACE`.
    pub attach_as: Option<SurfaceId>,
    pub earlier_present: bool,
    pub hold_commits: bool,
    pub expiry_requests: Vec<SubmissionId>,
    pub timeouts: Vec<WindowId>,
    pub on_world_drop: Option<Box<dyn FnOnce()>>,
    pub asking: bool,
    pub wrong_generation: bool,
    pub poll_ns: Option<u64>,
    pub earlier_expiry: Option<(SubmissionId, u64)>,
    pub deadlines: Vec<Option<u64>>,
    pub overwrite_aside: bool,
    pub invent_admission: bool,
    pub saves: Vec<WallTime>,
    pub now: u64,
    pub wall: u64,
    pub update: Option<FrameClock>,
    pub forecast: bool,
    pub releases_at_rate: Vec<usize>,
    pub waits: usize,
    pub wake: Option<NoticeWake>,
    pub rate: Vec<u32>,
    pub sizes: Vec<[u32; 2]>,
    pub frames: Vec<(SubmissionId, u32, Frame)>,
    pub events: Vec<Event>,
    pub states: Vec<(Event, WallTime)>,
    pub replies: Vec<Reply>,
    pub delivered: Vec<Reply>,
    pub readings: Vec<Reading>,
    pub slot: Option<String>,
    pub saved: Option<Vec<u8>>,
    pub aside: Option<Vec<u8>>,
    pub errors: Vec<Refusal>,
    pub log: Vec<&'static str>,
    pub mismatch: bool,
    pub lose_at_end: bool,
    pub registers: Vec<u32>,
    pub clocks: Vec<FrameClock>,
    pub tape: Vec<interim::Tick>,
    pub play: interim::Play,
    pub commands_only: bool,
    pub repeat_writes: usize,
    pub on_frame: Option<Box<dyn FnOnce()>>,
    pub on_update: Option<DuringUpdate>,
}
pub type TraceRef = Rc<RefCell<Trace>>;
struct NativeSurface(TraceRef);
impl Drop for NativeSurface {
    fn drop(&mut self) {
        self.0.borrow_mut().log.push("native closed");
    }
}
pub struct Observed {
    surface: Option<NativeSurface>,
    recorder: Recorder,
    trace: TraceRef,
}
impl Observed {
    pub fn new(g: u32, trace: TraceRef) -> Self {
        Self {
            surface: None,
            recorder: Recorder::new(g, Capabilities(0)),
            trace,
        }
    }
}
impl Drop for Observed {
    fn drop(&mut self) {
        self.trace.borrow_mut().log.push("device dropped");
    }
}
impl Device for Observed {
    fn capabilities(&self) -> Capabilities {
        self.recorder.capabilities()
    }
    fn generation(&self) -> u32 {
        self.recorder.generation()
    }
    fn compiles_source(&self) -> bool {
        self.recorder.compiles_source()
    }
    fn submit(&mut self, id: SubmissionId, f: &Frame) {
        self.recorder.submit(id, f);
        let mut t = self.trace.borrow_mut();
        t.frames.push((id, self.generation(), f.clone()));
        t.log.push("submit");
    }
    fn poll(&mut self) -> Vec<Reply> {
        let mut replies = self.recorder.poll();
        // This drawable has an observation source. It supplies its own result,
        // possibly well after the recorder acknowledged the commands.
        replies.retain(|r| r.body != ReplyBody::Presentation(Presentation::NotReported));
        let mut trace = self.trace.borrow_mut();
        if trace.poll_ns.is_some_and(|p| p <= trace.now) {
            trace.poll_ns = None;
        }
        if trace.hold_commits {
            replies.retain(|r| r.body != ReplyBody::Committed);
        }
        replies.append(&mut trace.replies);
        replies
    }
}
#[derive(Default)]
pub struct Window(pub Option<Box<dyn FnOnce() + Send>>);
impl std::fmt::Debug for Window {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("window")
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        if let Some(observe) = self.0.take() {
            observe();
        }
    }
}
pub struct Script {
    pub trace: TraceRef,
    pub format: Format,
    pub retained: Option<Observed>,
}
pub struct Binding(TraceRef);
impl Drop for Binding {
    fn drop(&mut self) {
        self.0.borrow_mut().bindings_released += 1;
    }
}
impl FrameExecutor<Observed> for Script {
    type Binding = Binding;
    fn wait(
        &mut self,
        w: &NoticeWake,
        deadline: Option<u64>,
        _: u64,
    ) -> Result<Wait<Binding>, String> {
        let mut t = self.trace.borrow_mut();
        t.wake = Some(w.clone());
        t.deadlines.push(deadline);
        t.waits += usize::from(t.asking);
        if let Some(f) = t.on_update.take() {
            drop(t);
            f(w);
            t = self.trace.borrow_mut();
        }
        if w.interrupted() {
            return Ok(Wait::Wake);
        }
        if deadline.is_some_and(|d| t.now >= d) {
            return Ok(Wait::Deadline);
        }
        if !t.asking {
            drop(t);
            if !w.interrupted() {
                std::thread::park_timeout(Duration::from_secs(60));
            }
            return Ok(Wait::Wake);
        }
        Ok(match t.update.take() {
            Some(clock) => {
                t.now = clock.began.0;
                let kind = if t.forecast {
                    TargetKind::Forecast
                } else {
                    TargetKind::Display
                };
                let binding = Binding(self.trace.clone());
                if let Some(f) = t.after_binding.take() {
                    drop(t);
                    f();
                }
                Wait::Update {
                    target: clock.target.0,
                    period: clock.period,
                    kind,
                    binding,
                }
            }
            None => Wait::Rest,
        })
    }
    fn updates(&mut self, enabled: bool) -> Result<(), String> {
        self.trace.borrow_mut().asking = enabled;
        Ok(())
    }
    fn poll_by(&self, _: &Observed) -> Option<u64> {
        self.trace.borrow().poll_ns
    }
    fn expires(&self, _: &Observed, id: SubmissionId, began: u64) -> u64 {
        let mut t = self.trace.borrow_mut();
        t.expiry_requests.push(id);
        t.earlier_expiry
            .filter(|(target, _)| *target == id)
            .map_or(began.saturating_add(2_000_000_000), |(_, at)| at)
    }
    fn register(&mut self, d: &mut Observed, b: &[u8]) -> Result<(), String> {
        assert_eq!(b, b"bundle");
        self.trace.borrow_mut().registers.push(d.generation());
        Ok(())
    }
    fn visible(&mut self, _: &mut Observed, _: bool) -> Result<(), String> {
        Ok(())
    }
    fn rate(&mut self, _: &mut Observed, surface: SurfaceId, hz: NonZeroU32) -> Result<(), String> {
        let mut t = self.trace.borrow_mut();
        assert_eq!(surface, t.attach_as.unwrap_or(SURFACE));
        let released = t.bindings_released;
        t.releases_at_rate.push(released);
        t.rate.push(hz.get());
        Ok(())
    }
    fn end_generation(&mut self, device: &mut Observed) -> Vec<Reply> {
        let terminal = std::mem::take(&mut self.trace.borrow_mut().during_window_close);
        self.trace.borrow_mut().replies.extend(terminal);
        device.poll()
    }
    fn close_retained_generation(&mut self) -> Vec<Reply> {
        self.retained
            .take()
            .map_or_else(Vec::new, |mut device| device.poll())
    }
    fn recover(&mut self, old: Option<Observed>, g: u32) -> Result<Observed, String> {
        let mut trace = self.trace.borrow_mut();
        trace.log.push(if old.is_some() {
            "recover live window"
        } else {
            "open after end"
        });
        if let Some(end_window) = trace.refuse_recovery.take() {
            drop(trace);
            self.retained = old;
            end_window();
            return Err("ERROR_OUT_OF_HOST_MEMORY; retry generation closure".into());
        }
        let generation = if trace.wrong_generation { 1 } else { g };
        let closing = std::mem::take(&mut trace.during_recover);
        trace.replies.extend(closing);
        Ok(Observed::new(generation, self.trace.clone()))
    }
}
impl FrameHost<Observed> for Script {
    type Executor = Self;
    fn executor(&mut self) -> &mut Self {
        self
    }
    type Window = Window;
    fn format(&self) -> Format {
        self.format
    }
    fn monotonic(&self) -> HostTime {
        HostTime(self.trace.borrow().now)
    }
    fn wall(&self) -> WallTime {
        WallTime(self.trace.borrow().wall)
    }
    fn attach(&mut self, d: &mut Observed, _: &Window, p: [u32; 2]) -> Result<SurfaceId, Refusal> {
        let mut t = self.trace.borrow_mut();
        if t.refuse_rotated_attach {
            t.at_refused_attach = Some(t.readings.clone());
            return Err(Refusal("unsupported surface transform ROTATE_90".into()));
        }
        let surface = t.attach_as.unwrap_or(SURFACE);
        d.recorder.attach(surface);
        d.recorder.attach(SurfaceId(SURFACE.0 + 1));
        d.surface = Some(NativeSurface(self.trace.clone()));
        t.sizes.push(p);
        Ok(surface)
    }
    fn resize(&mut self, _: &mut Observed, p: [u32; 2]) -> Result<(), Refusal> {
        self.trace.borrow_mut().sizes.push(p);
        Ok(())
    }
    fn fits(&mut self, _: &mut Observed, _: [u32; 2]) -> bool {
        !self.trace.borrow().mismatch
    }
    fn detach(&mut self, d: &mut Observed) -> Result<Closure, Refusal> {
        let mut t = self.trace.borrow_mut();
        t.log.push("detach");
        t.settled_at_close = t.readings.clone();
        let ready = std::mem::take(&mut t.during_detach);
        t.replies.extend(ready);
        Ok(if t.lose_at_end {
            Closure::DeviceLost
        } else {
            drop(t);
            d.surface.take();
            Closure::Released
        })
    }
    fn close_lost(&mut self, device: &mut Observed) {
        let mut t = self.trace.borrow_mut();
        t.settled_at_close = t.readings.clone();
        drop(t);
        device.surface.take();
    }
    fn envelope(&mut self, b: &[u8], aside: Option<&Refusal>) -> Result<(), Refusal> {
        let mut t = self.trace.borrow_mut();
        if aside.is_some() || t.overwrite_aside {
            t.aside = Some(b.to_vec());
            if aside.is_none() {
                t.saved = Some(b.to_vec());
            }
        } else {
            t.saved = Some(b.to_vec())
        };
        Ok(())
    }
    fn output(&mut self, v: Output) {
        let mut t = self.trace.borrow_mut();
        match v {
            Output::Reading(r) => t.readings.push(r),
            Output::WindowTimeout(id) => {
                t.log.push("completion");
                let releases = t.bindings_released;
                t.releases_at_completion.push(releases);
                t.timeouts.push(id);
            }
            Output::RecordReady => t.log.push("record ready"),
            Output::Refused(why) => t.errors.push(why),
            Output::FreshPresses => t.log.push("fresh presses"),
        }
    }
}

enum Played {
    Registered(Box<dyn World<E>>),
    Recording(Box<interim::Interim>),
}
struct Watch {
    inner: Played,
    trace: TraceRef,
    thread: std::thread::ThreadId,
}
impl Watch {
    fn world(&mut self) -> &mut dyn World<E> {
        match &mut self.inner {
            Played::Registered(w) => &mut **w,
            Played::Recording(w) => &mut **w,
        }
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        assert_eq!(self.thread, std::thread::current().id());
        if let Some(check) = self.trace.borrow_mut().on_world_drop.take() {
            check();
        }
        self.trace.borrow_mut().log.push("world dropped");
    }
}
impl World<E> for Watch {
    fn shaders(&mut self, f: Format, g: u32, r: &mut RegisterBundle<'_>) -> Result<(), Refusal> {
        r(b"bundle").map_err(Refusal)?;
        self.world().shaders(f, g, r)
    }
    fn view(&mut self, f: ViewFacts) -> Result<[u32; 2], Refusal> {
        self.world().view(f)
    }
    fn admit(&mut self, i: Input<'_, E>) -> Result<(), Refusal> {
        self.world().admit(i)
    }
    fn frame(&mut self, c: FrameClock, out: &mut Frame) -> Result<FrameAnswer, Failed> {
        self.trace.borrow_mut().clocks.push(c);
        let f = self.trace.borrow_mut().on_frame.take();
        if let Some(f) = f {
            f();
        }
        let mut answer = self.world().frame(c, out)?;
        let mut t = self.trace.borrow_mut();
        if t.repeat_writes > 0 && !t.frames.is_empty() {
            t.repeat_writes -= 1;
            *out = t.frames[0].2.clone();
            out.commands
                .retain(|c| matches!(c, Command::WriteTexture(..)));
            answer.picture = None;
            answer.next = Next::Frame;
        }
        if t.invent_admission {
            answer.inputs.admitted += 1;
        }
        if t.commands_only {
            answer.picture = None;
        }
        if let Some(texture) = answer.picture.filter(|_| t.earlier_present) {
            out.commands.push(Command::Present {
                target: exact_gpu_device::PresentTarget::Surface {
                    surface: SurfaceId(SURFACE.0 + 1),
                    texture,
                },
            });
        }
        if let Played::Recording(inner) = &mut self.inner {
            t.tape.append(inner.tape.as_mut().unwrap());
            t.play = inner.play.clone();
        }
        Ok(answer)
    }
    fn record(&mut self, out: &mut String) -> Result<RecordAnswer, Refusal> {
        self.world().record(out)
    }
    fn state(&mut self, e: Event, w: WallTime) -> Result<(), Refusal> {
        let mut t = self.trace.borrow_mut();
        t.events.push(e);
        t.states.push((e, w));
        if e == Event::Recover {
            t.log.push("recover event");
        }
        drop(t);
        self.world().state(e, w)
    }
    fn pressure(&mut self, m: Level, t: Level) {
        self.trace.borrow_mut().log.push("pressure");
        self.world().pressure(m, t)
    }
    fn replies(&mut self, r: &[Reply]) {
        let mut t = self.trace.borrow_mut();
        if r.iter()
            .any(|reply| matches!(reply.body, ReplyBody::Readback { .. }))
        {
            t.log.push("readback delivered");
        }
        t.delivered.extend_from_slice(r);
        drop(t);
        self.world().replies(r)
    }
    fn save(&mut self, w: WallTime) -> Result<Vec<u8>, Refusal> {
        self.trace.borrow_mut().saves.push(w);
        self.trace.borrow_mut().log.push("save");
        self.world().save(w)
    }
}
pub type Driver = Mount<E, Observed, Script>;
pub fn open(
    args: &str,
    kept: Option<&[u8]>,
    format: Format,
) -> Result<(Driver, Sender<E, Window>, TraceRef), Refusal> {
    open_fixture(args, kept, format, false)
}

pub fn open_fixture(
    args: &str,
    kept: Option<&[u8]>,
    format: Format,
    recording: bool,
) -> Result<(Driver, Sender<E, Window>, TraceRef), Refusal> {
    fixture(args, kept, format, recording, 7)
}
pub fn open_at_generation(g: u32) -> Result<(Driver, Sender<E, Window>, TraceRef), Refusal> {
    fixture("{}", None, Format::Rgba8Unorm, false, g)
}
fn fixture(
    args: &str,
    kept: Option<&[u8]>,
    format: Format,
    recording: bool,
    g: u32,
) -> Result<(Driver, Sender<E, Window>, TraceRef), Refusal> {
    let trace = TraceRef::default();
    let (handle, notices) = channel();
    let script = Script {
        format,
        trace: trace.clone(),
        retained: None,
    };
    let device = Observed::new(g, trace.clone());
    let make = |a: &str, k: Option<&[u8]>, w: WallTime| {
        let watch = |inner| {
            Box::new(Watch {
                inner,
                trace: trace.clone(),
                thread: std::thread::current().id(),
            }) as Box<dyn World<E>>
        };
        if recording {
            let mut game = interim::Interim::new(a)?;
            game.tape = Some(Vec::new());
            return Ok(Made::Ready {
                world: watch(Played::Recording(Box::new(game))),
                occupancy: Occupancy::default(),
            });
        }
        Ok(match (interim::ROW.make)(a, k, w)? {
            Made::Ready { world, occupancy } => Made::Ready {
                world: watch(Played::Registered(world)),
                occupancy,
            },
            Made::SetAside {
                fresh,
                occupancy,
                why,
            } => Made::SetAside {
                fresh: watch(Played::Registered(fresh)),
                occupancy,
                why,
            },
        })
    };
    let mount = Mount::open(
        script,
        device,
        notices,
        Launch {
            at: WallTime(0),
            make,
            args,
            kept,
            window: Window::default(),
            facts: facts(),
        },
    )?;
    Ok((mount.expect("live mount"), handle, trace))
}
