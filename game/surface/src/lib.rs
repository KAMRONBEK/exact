//! Hosts an app's `Surface` as a [`World`] on any host that mounts one (LLP 1009).
#![forbid(unsafe_code)]

use exact_game_host::{
    pressure_max_hz, Counts, Event, Failed, Format, Frame, FrameAnswer, FrameClock, HostTime,
    Input, Level, Made, Next, Occupancy, Origin, RecordAnswer, Refusal, RegisterBundle, Reply,
    ViewFacts, WallTime, World, MAX_RECORD_BYTES,
};
use exact_gpu_device::{NoticeWake, Presentation, ReplyBody};
use exact_gpu_surface::{self as surface, Args, Bundle, Glyphs, Link, Runner, Surface};
use std::{num::NonZeroU32, time::Duration};

const MAX_HZ: NonZeroU32 = NonZeroU32::new(120).unwrap();

/// What a host's device event means to a surface. None is an event it does not hear.
pub trait HostEvent {
    fn input(&self) -> Option<surface::Input<'_>>;
}

/// On Android, contacts and keys arrive through the surface link.
#[cfg(feature = "device")]
impl HostEvent for exact_game_session::DeviceEvent {
    fn input(&self) -> Option<surface::Input<'_>> {
        None
    }
}

/// Mounts `S`, which `app.json` calls `name`, with the shaders that the build baked for it.
/// `wake` is the one that the mount's channel signals. The host asks for a draw with it after
/// it put new arguments in `link`. `glyphs` makes what `Cx::glyphs` answers.
pub fn make<S, E>(
    name: &'static str,
    bundle: Option<&'static [u8]>,
    wake: NoticeWake,
    link: Link,
    glyphs: impl Fn() -> Box<dyn Glyphs> + Send + 'static,
) -> Result<Made<E>, Refusal>
where
    S: Surface + 'static,
    E: HostEvent,
{
    let signal = wake.clone();
    let runner = Runner::new(move || signal.request_draw(), link.clone(), glyphs);
    Ok(Made::Ready {
        world: Box::new(Hosted::<S> {
            runner: runner.map_err(refusal)?,
            name,
            link,
            failed: None,
            unfit: Vec::new(),
            bundle,
            wake,
            generation: 0,
            admitted: 0,
            hidden: false,
            interrupted: false,
            pressure: (Level::Nominal, Level::Nominal),
            origin: Origin::App,
            published: Origin::App,
            record: String::new(),
            sequence: 0,
            refused: None,
            lost: false,
            #[cfg(feature = "capture")]
            reading: Default::default(),
            #[cfg(feature = "capture")]
            next_read: 0,
        }),
        occupancy: Occupancy::default(),
    })
}

fn refusal(why: surface::Refusal) -> Refusal {
    Refusal(why.0)
}

struct Hosted<S> {
    runner: Runner<S>,
    name: &'static str,
    link: Link,
    /// Why the surface refused its arguments, which ends it at the next frame.
    failed: Option<Refusal>,
    /// Arguments that the surface does not declare, which a Contract edited since the build can
    /// pass. The surface keeps the ones it had.
    unfit: Vec<Refusal>,
    bundle: Option<&'static [u8]>,
    wake: NoticeWake,
    generation: u32,
    /// Inputs taken since the last frame. The surface hears each at once, so none waits.
    admitted: usize,
    hidden: bool,
    interrupted: bool,
    pressure: (Level, Level),
    /// The least privileged cause of a post so far, which later records carry.
    origin: Origin,
    published: Origin,
    record: String,
    sequence: u64,
    /// Commands that the device refused. The same ones would be refused after a recovery, unless
    /// the device was lost.
    refused: Option<Refusal>,
    lost: bool,
    #[cfg(feature = "capture")]
    reading: std::collections::BTreeMap<u64, Vec<surface::Capture>>,
    #[cfg(feature = "capture")]
    next_read: u64,
}

impl<S: Surface> Hosted<S> {
    /// Hands over what waits beside the queue. Before each input too, since the turn that posted
    /// a message set its arguments first.
    fn take_passed(&mut self) {
        self.take_args();
        for step in self.link.take_steps() {
            self.runner.input(step);
        }
        self.take_typed(self.runner.away());
    }
    fn take_typed(&mut self, away: bool) {
        for typed in self.link.take_typed(away) {
            self.runner.input(typed.input());
        }
    }
    fn take_args(&mut self) {
        let args = self.link.take_args();
        let Some(args) = args.filter(|args| !(args.is_empty() && S::ARGS.is_empty())) else {
            return;
        };
        match Args::read(self.name, S::ARGS, &args) {
            Ok(args) => {
                if let Err(why) = self.runner.args(&args) {
                    self.failed.get_or_insert(refusal(why));
                }
            }
            Err(why) => self.unfit.push(refusal(why)),
        }
    }
}

impl<S: Surface, E: HostEvent> World<E> for Hosted<S> {
    fn shaders(
        &mut self,
        format: Format,
        generation: u32,
        register: &mut RegisterBundle<'_>,
    ) -> Result<(), Refusal> {
        let bundle = self
            .bundle
            .map(|bytes| Bundle::decode(bytes, S::PIPELINES.len()))
            .transpose()
            .map_err(refusal)?;
        if let Some(bundle) = &bundle {
            register(bundle.manifest).map_err(Refusal)?;
        }
        #[cfg(feature = "capture")]
        self.reading.clear();
        self.generation = generation;
        self.runner.device(generation, format, bundle.as_ref());
        Ok(())
    }
    fn view(&mut self, facts: ViewFacts) -> Result<[u32; 2], Refusal> {
        let pixels = facts.pixels()?;
        self.runner.resize(pixels, facts.scale);
        Ok(pixels)
    }
    fn admit(&mut self, input: Input<'_, E>) -> Result<(), Refusal> {
        self.take_passed();
        match input {
            Input::Device { event, .. } => {
                if let Some(input) = event.input() {
                    self.runner.input(input);
                }
            }
            Input::Post { text, .. } => {
                let (origin, text) = Origin::read(text);
                self.origin = self.origin.min(origin);
                self.runner.input(surface::Input::Message(text));
            }
            Input::Focus { focused, .. } => {
                if !focused {
                    // A press that still waits belongs to the focus that ends here.
                    self.take_typed(false);
                }
                self.runner.input(surface::Input::Focus(focused));
            }
        }
        self.admitted += 1;
        Ok(())
    }
    fn frame(&mut self, clock: FrameClock, out: &mut Frame) -> Result<FrameAnswer, Failed> {
        // Take requests before the arguments. A request arriving during a draw must
        // never get that draw's older arguments.
        #[cfg(feature = "capture")]
        let captures = self.link.take_captures();
        self.take_passed();
        if let Some(why) = self.failed.take() {
            return Err(why.into());
        }
        let shown = Duration::from_nanos(clock.target.0);
        let answer = self.runner.frame(shown, out).map_err(refusal)?;
        #[cfg(feature = "capture")]
        if let Some(texture) = self.runner.texture().filter(|_| !captures.is_empty()) {
            self.next_read += 1;
            let into = self.next_read;
            self.reading.insert(into, captures);
            out.commands
                .push(exact_gpu_device::Command::ReadTexture { texture, into });
        }
        let (memory, thermal) = self.pressure;
        Ok(FrameAnswer {
            arrival_upload: false,
            next: match answer.next {
                surface::Next::Rest => Next::Rest,
                surface::Next::At(at) => {
                    Next::Sleep(HostTime(at.as_nanos().try_into().unwrap_or(u64::MAX)))
                }
                surface::Next::Frame => Next::Frame,
            },
            inputs: Counts {
                admitted: std::mem::take(&mut self.admitted),
                clamped: 0,
            },
            occupancy: Occupancy::default(),
            picture: answer.picture,
            max_hz: pressure_max_hz(memory, thermal, MAX_HZ),
        })
    }
    fn record(&mut self, out: &mut String) -> Result<RecordAnswer, Refusal> {
        let new = self.runner.record();
        let refused = std::mem::take(&mut self.unfit);
        let marks = self.origin != self.published && !self.record.is_empty();
        if new.is_none() && !marks {
            return Ok(RecordAnswer {
                sequence: None,
                refused,
            });
        }
        if let Some(record) = new {
            self.record = record;
        }
        // Set before the refusal, so that a record which is too long is refused once.
        self.published = self.origin;
        let record = self.origin.mark(&self.record);
        if record.len() > MAX_RECORD_BYTES {
            return Err(Refusal(format!(
                "The surface published more than {MAX_RECORD_BYTES} bytes with its mark."
            )));
        }
        out.push_str(&record);
        self.sequence += 1;
        Ok(RecordAnswer {
            sequence: Some(self.sequence),
            refused,
        })
    }
    fn state(&mut self, event: Event, _at: WallTime) -> Result<(), Refusal> {
        match event {
            Event::Hide => self.hidden = true,
            Event::Show => self.hidden = false,
            Event::Interrupt => self.interrupted = true,
            Event::Restore => self.interrupted = false,
            Event::Recover => {
                let refused = self.refused.take();
                return match std::mem::take(&mut self.lost) {
                    true => Ok(()),
                    false => refused.map_or(Ok(()), Err),
                };
            }
            _ => return Ok(()),
        }
        let paused = self.hidden || self.interrupted;
        #[cfg(feature = "capture")]
        {
            self.link.pause_captures(paused);
            if paused {
                self.reading.clear();
            }
        }
        if paused {
            // What was typed before the surface hides must not come after its return.
            self.take_typed(self.runner.away());
        }
        self.runner.hide(paused);
        Ok(())
    }
    fn pressure(&mut self, memory: Level, thermal: Level) {
        self.pressure = (memory, thermal);
    }
    fn replies(&mut self, replies: &[Reply]) {
        for reply in replies.iter().filter(|r| r.generation == self.generation) {
            #[cfg(feature = "capture")]
            if let ReplyBody::Readback {
                id,
                width,
                height,
                bytes,
                ..
            } = &reply.body
            {
                if let Some(captures) = self.reading.remove(id) {
                    for receive in captures {
                        receive(*width, *height, bytes);
                    }
                }
            } else if matches!(reply.body, ReplyBody::Fault { .. } | ReplyBody::Refused(_)) {
                self.reading.clear();
            }
            if let ReplyBody::Refused(why) = &reply.body {
                let why = format!("command {}: {}", why.command_index, why.reason);
                self.refused = Some(Refusal(why));
            } else if matches!(reply.body, ReplyBody::DeviceLost { .. }) {
                self.lost = true;
            } else if matches!(reply.body, ReplyBody::Fault { .. })
                || reply.body.presentation_outcome() == Some(Presentation::PresentSkipped)
            {
                self.runner.skipped();
                self.wake.request_draw();
            }
        }
    }
    fn save(&mut self, _at: WallTime) -> Result<Vec<u8>, Refusal> {
        Ok(Vec::new())
    }
}

#[cfg(all(feature = "metal", any(target_os = "macos", target_os = "ios")))]
mod shared;
#[cfg(all(feature = "metal", any(target_os = "macos", target_os = "ios")))]
pub use shared::{SharedFrame, SharedWorld};
