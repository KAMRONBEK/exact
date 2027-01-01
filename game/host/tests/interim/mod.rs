//! A silent interim world with a transfer-only quad. A host can mount ROW on its frame thread.
mod picture;
use exact_game_host::*;
use exact_gpu_device::{Lifecycle, ReplyBody, Scalar, Size};
use std::fmt::Write;
use std::rc::Rc;

pub const PERIOD: u64 = 10_000_000;
pub const ROW: Registered<DeviceEvent> = Registered {
    surface: "interim",
    make,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    Began,
    Moved,
    Ended,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceEvent {
    Contact {
        id: u8,
        phase: Phase,
        place: [i16; 2],
    },
    Key {
        code: u16,
        down: bool,
    },
    Join(u8),
    Leave(u8),
    PadButton {
        pad: u8,
        button: u8,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Play {
    pub value: Option<i32>,
    pub contact: Option<u8>,
    pub origin: Origin,
    pub held: bool,
    pub focused: bool,
    pub pad: Option<u8>,
    pub ticks: u64,
}
impl Play {
    pub fn release(&mut self) {
        self.held = false;
        self.contact = None;
    }
    pub fn apply(&mut self, msg: &Message<DeviceEvent>) {
        match msg {
            Message::Post(text) => {
                let (cause, words) = Origin::read(text);
                self.origin = self.origin.min(cause);
                let mut words = words.split_whitespace();
                if let (Some("set"), Some(n), None) = (words.next(), words.next(), words.next()) {
                    if let Ok(v) = n.parse() {
                        self.value = Some(v);
                    }
                }
            }
            Message::Focus(focused) => {
                self.focused = *focused;
                if !focused {
                    self.release();
                }
            }
            Message::Device {
                event: DeviceEvent::Join(pad),
                released: false,
            } => self.pad = Some(*pad),
            Message::Device {
                event: DeviceEvent::Leave(_),
                released: false,
            } => self.pad = None,
            Message::Device {
                event: e,
                released: false,
            } if self.focused => match e {
                DeviceEvent::Key { code: 32, down } => self.held = *down,
                DeviceEvent::PadButton { pad, button } if self.pad == Some(*pad) => {
                    self.value = Some(i32::from(*button))
                }
                DeviceEvent::Contact { id, phase, place }
                    if *phase == Phase::Began || self.contact == Some(*id) =>
                {
                    self.contact = (*phase != Phase::Ended).then_some(*id);
                    self.value = Some(i32::from(place[0]) + i32::from(place[1]));
                }
                _ => {}
            },
            _ => {}
        }
    }
    pub fn tick(&mut self) {
        if self.held {
            self.value = Some(self.value.unwrap_or(0).wrapping_add(1));
        }
        self.ticks = self.ticks.wrapping_add(1);
    }
    fn record(&self, label: Option<&str>, out: &mut BoundedText) -> std::fmt::Result {
        out.write_char('{')?;
        if let Some(v) = self.value {
            write!(out, r#""value":{v},"contact":"#)?;
            if let Some(id) = self.contact {
                write!(out, "{id}")?;
            } else {
                out.write_str("null")?;
            }
            write!(out, r#","origin":"{:?}""#, self.origin)?;
        }
        if let Some(label) = label {
            if self.value.is_some() {
                out.write_char(',')?;
            }
            out.write_str(r#""label":""#)?;
            for c in label.chars() {
                match c {
                    '"' | '\\' => write!(out, "\\{c}")?,
                    '\0'..='\x1f' => write!(out, "\\u{:04x}", u32::from(c))?,
                    _ => out.write_char(c)?,
                }
            }
            out.write_char('"')?;
        }
        out.write_char('}')
    }
}

#[derive(Default)]
pub struct Tick {
    pub away: Option<u64>,
    released: bool,
    pub inputs: Vec<Message<DeviceEvent>>,
}

impl Tick {
    pub fn replay(&self, play: &mut Play) {
        if self.released || self.away.is_some() {
            play.release();
        }
        for msg in &self.inputs {
            play.apply(msg);
        }
        play.tick();
    }
}

pub struct Interim {
    pub play: Play,
    pub tape: Option<Vec<Tick>>,
    pub tick_while_hidden: bool,
    pub rest_before_release: bool,
    queue: InputQueue<DeviceEvent>,
    connection: Option<(HostTime, Option<u8>)>,
    lifecycle: Lifecycle,
    picture: picture::Picture,
    facts: Option<ViewFacts>,
    last: Option<u64>,
    owed: u64,
    stopped: Option<WallTime>,
    resumed: Option<u64>,
    release_pending: bool,
    max_hz: u32,
    redraw: bool,
    pub label: Option<String>,
    valid_label: Option<Rc<str>>,
    published: Record<Fields>,
}

const MAX_LABEL_BYTES: usize = 4096;

type Fields = (Option<(i32, Option<u8>, Origin)>, Option<Rc<str>>);

fn make(arguments: &str, kept: Option<&[u8]>, now: WallTime) -> Result<Made<DeviceEvent>, Refusal> {
    construct(arguments, kept, now, None)
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum RestoreFault {
    Held,
    DropInputs,
    DropLabel,
    EmptyCapacity,
}

pub(super) fn construct(
    arguments: &str,
    kept: Option<&[u8]>,
    now: WallTime,
    fault: Option<RestoreFault>,
) -> Result<Made<DeviceEvent>, Refusal> {
    let mut world = Box::new(Interim::new(arguments)?);
    if let Some(bytes) = kept {
        if !world.load(bytes, now) {
            return Ok(Made::SetAside {
                occupancy: world.queue.occupancy(),
                fresh: world,
                why: Refusal("keep the unreadable interim envelope aside; start fresh".into()),
            });
        }
        match fault {
            Some(RestoreFault::Held) => world.play.held = true,
            Some(RestoreFault::DropInputs) => world.queue = InputQueue::default(),
            Some(RestoreFault::DropLabel) => world.valid_label = None,
            _ => {}
        }
    }
    let occupancy = if fault == Some(RestoreFault::EmptyCapacity) {
        Occupancy::default()
    } else {
        world.queue.occupancy()
    };
    Ok(Made::Ready { occupancy, world })
}
impl Interim {
    pub fn new(arguments: &str) -> Result<Self, Refusal> {
        let trim = |c| matches!(c, ' ' | '\t' | '\n' | '\r');
        let object = arguments
            .trim_matches(trim)
            .strip_prefix('{')
            .and_then(|s| s.strip_suffix('}'))
            .map(|s| s.trim_matches(trim));
        let uploads = object
            .and_then(|s| s.split_once(':'))
            .is_some_and(|(key, n)| {
                key.trim_matches(trim) == r#""uploads""# && n.trim_matches(trim) == "2"
            });
        let value = match object {
            _ if uploads => None,
            Some("") => None,
            Some(field) => field
                .split_once(':')
                .filter(|(key, _)| key.trim_matches(trim) == r#""start""#)
                .and_then(|(_, v)| {
                    let v = v.trim_matches(trim);
                    v.parse::<i32>()
                        .ok()
                        .filter(|n| n.to_string() == v || v == "-0")
                })
                .map(Some)
                .ok_or_else(|| Refusal("supply start as one JSON integer".into()))?,
            None => {
                return Err(Refusal(
                    "supply a JSON object with optional integer start".into(),
                ))
            }
        };
        Ok(Self {
            play: Play {
                value,
                focused: true,
                ..Play::default()
            },
            tape: None,
            tick_while_hidden: false,
            rest_before_release: false,
            queue: InputQueue::default(),
            connection: None,
            lifecycle: Lifecycle::new(0),
            picture: picture::Picture::new(uploads),
            facts: None,
            last: None,
            owed: 0,
            stopped: None,
            resumed: None,
            release_pending: false,
            max_hz: 120,
            redraw: true,
            label: None,
            valid_label: None,
            published: Record::default(),
        })
    }
    fn release(&mut self) {
        self.release_pending |= self.play.held || self.play.contact.is_some();
        self.play.release();
        self.queue
            .release_devices(|e| !matches!(e, DeviceEvent::Join(_) | DeviceEvent::Leave(_)));
    }
    fn quiet(&self) -> bool {
        self.resumed.is_none()
            && (!self.release_pending || self.rest_before_release)
            && self.play.value == Some(0)
            && !self.play.held
            && self.queue.is_empty()
    }
    pub(super) fn load(&mut self, bytes: &[u8], now: WallTime) -> bool {
        // Q1 stored physical holds. A live mount always obtains fresh device state.
        let Some((version, rest)) = bytes.split_first_chunk::<2>() else {
            return false;
        };
        let Some((b, tail)) = rest.split_first_chunk::<20>() else {
            return false;
        };
        let (queue, resumed, label) = match version {
            b"Q1" if tail.is_empty() => (InputQueue::default(), None, None),
            b"Q2" | b"Q3" => {
                let Some((mark, tail)) = tail.split_first_chunk::<8>() else {
                    return false;
                };
                let Some((owed, tail)) = tail.split_first_chunk::<8>() else {
                    return false;
                };
                let (label, snapshot) = if version == b"Q3" {
                    let Some((len, rest)) = tail.split_first_chunk::<2>() else {
                        return false;
                    };
                    match u16::from_le_bytes(*len) {
                        u16::MAX => (None, rest),
                        n if usize::from(n) <= MAX_LABEL_BYTES => {
                            let Some((bytes, snapshot)) = rest.split_at_checked(usize::from(n))
                            else {
                                return false;
                            };
                            let Ok(label) = std::str::from_utf8(bytes) else {
                                return false;
                            };
                            (Some(Rc::from(label)), snapshot)
                        }
                        _ => return false,
                    }
                } else if tail.first().is_some_and(|n| usize::from(*n) <= MAX_INPUTS) {
                    (None, tail)
                } else {
                    return false;
                };
                let Ok(queue) = InputQueue::restore(snapshot) else {
                    return false;
                };
                (
                    queue,
                    Some(
                        u64::from_le_bytes(*owed)
                            .saturating_add(now.0.saturating_sub(u64::from_le_bytes(*mark))),
                    ),
                    label,
                )
            }
            _ => return false,
        };
        if b[12..16].iter().any(|&v| v > 1) || b[17] > 1 || b[19] > 3 {
            return false;
        }
        self.valid_label = label;
        self.queue = queue;
        self.resumed = resumed;
        let p = &mut self.play;
        p.focused = b[14] != 0;
        p.pad = (b[17] != 0).then_some(b[18]);
        p.ticks = u64::from_le_bytes(b[..8].try_into().unwrap());
        p.value = (b[12] != 0).then(|| i32::from_le_bytes(b[8..12].try_into().unwrap()));
        p.origin = [Origin::Device, Origin::Wake, Origin::Tool, Origin::App][b[19] as usize];
        true
    }
}
impl World<DeviceEvent> for Interim {
    fn shaders(&mut self, f: Format, g: u32, _: &mut RegisterBundle<'_>) -> Result<(), Refusal> {
        let first = self.picture.generation().is_none();
        if !first && (self.lifecycle.state().lost || self.lifecycle.generation() != g) {
            return Err(Refusal(
                "recover the device before installing its new generation".into(),
            ));
        }
        self.picture.install(f, g)?;
        if first {
            self.lifecycle = Lifecycle::new(g);
        }
        Ok(())
    }
    fn view(&mut self, f: ViewFacts) -> Result<[u32; 2], Refusal> {
        if self.picture.generation().is_none() {
            return Err(Refusal(
                "install the device before attaching the view".into(),
            ));
        }
        let [width, height] = f.pixels()?;
        let transition = if self.facts.is_none() {
            Event::Attach
        } else {
            Event::Resize
        };
        self.lifecycle
            .apply(transition(Size { width, height }, Scalar::new(f.scale)))
            .map_err(Refusal)?;
        self.facts = Some(f);
        self.redraw = true;
        Ok([width, height])
    }
    fn admit(&mut self, input: Input<'_, DeviceEvent>) -> Result<(), Refusal> {
        let mut connection = self.connection;
        let input = if let Input::Device { at, event } = input {
            let state = self.lifecycle.state();
            let (since, pad) = connection.unwrap_or((HostTime(0), self.play.pad));
            match &event {
                DeviceEvent::Join(id) if pad.is_none() && since <= at => {
                    connection = Some((at, Some(*id)))
                }
                DeviceEvent::Leave(id) if pad == Some(*id) && since <= at => {
                    connection = Some((at, None))
                }
                DeviceEvent::Join(_) | DeviceEvent::Leave(_) => {
                    return Err(Refusal(
                        "join or leave the matching pad in connection order".into(),
                    ))
                }
                _ if state.hidden || state.interrupted => {
                    return self.queue.admit_released(at, event)
                }
                DeviceEvent::PadButton { pad: id, .. } if pad != Some(*id) || since > at => {
                    return Err(Refusal("join this pad before its button".into()))
                }
                _ => {}
            }
            Input::Device { at, event }
        } else {
            input
        };
        self.queue.admit(input)?;
        self.connection = connection;
        Ok(())
    }
    fn frame(&mut self, c: FrameClock, out: &mut Frame) -> Result<FrameAnswer, Failed> {
        let mut answer = FrameAnswer {
            arrival_upload: false,
            next: Next::Rest,
            inputs: Counts::default(),
            occupancy: self.queue.occupancy(),
            picture: None,
            max_hz: self.max_hz.try_into().unwrap(),
        };
        if self.tick_while_hidden && self.lifecycle.state().hidden {
            self.play.tick();
        }
        if !self.lifecycle.may_submit() || (self.quiet() && !self.redraw) {
            return Ok(answer);
        }
        if self.picture.generation() != Some(self.lifecycle.generation()) {
            return Err(
                Refusal("install shaders on the recovered device before drawing".into()).into(),
            );
        }
        let facts = self
            .facts
            .ok_or_else(|| Refusal("attach the view before drawing".into()))?;
        let Some(texture) = self.picture.prepare(facts, out)? else {
            answer.next = Next::Frame;
            return Ok(answer);
        };
        let last = self.last.unwrap_or(c.target.0);
        self.last = Some(last.max(c.target.0));
        self.owed += c.target.0.saturating_sub(last).min(4 * PERIOD);
        let k = (self.owed / PERIOD) as u8;
        self.owed %= PERIOD;
        answer.inputs = self.queue.run(
            c.began,
            (1_000_000_000u32 / PERIOD as u32).try_into().unwrap(),
            k,
            |_, batch| {
                if batch
                    .iter()
                    .any(|(_, m)| matches!(m, Message::Post(s) if s.as_ref()=="refuse-tick"))
                {
                    return Err(Refusal("tick refused; retire this mount".into()));
                }
                let away = self.resumed.take();
                for (_, msg) in batch {
                    self.play.apply(msg);
                }
                self.play.tick();
                let released = std::mem::take(&mut self.release_pending);
                if let Some(tape) = &mut self.tape {
                    tape.push(Tick {
                        away,
                        released,
                        inputs: batch.iter().map(|(_, m)| m.clone()).collect(),
                    });
                }
                Ok(())
            },
        )?;
        answer.occupancy = self.queue.occupancy();
        if k > 0 {
            self.connection = None;
        }
        self.picture
            .draw(texture, facts, c.target, self.play.value.unwrap_or(0), out);
        answer.picture = Some(texture);
        self.redraw = false;
        let wait = PERIOD - self.owed;
        answer.next = if self.quiet() {
            self.last = None;
            self.owed = 0;
            Next::Rest
        } else if c.period != 0 && wait > c.period {
            Next::Sleep(HostTime(c.target.0.saturating_add(wait)))
        } else {
            Next::Frame
        };
        Ok(answer)
    }
    fn record(&mut self, out: &mut String) -> Result<RecordAnswer, Refusal> {
        let mut refused = Vec::new();
        if let Some(label) = self.label.take() {
            if label.len() <= MAX_LABEL_BYTES {
                self.valid_label = Some(label.into());
            } else {
                refused.push(Refusal(
                    "label exceeds 4096 UTF-8 bytes; shorten the label".into(),
                ));
            }
        }
        let fields = (
            self.play
                .value
                .map(|v| (v, self.play.contact, self.play.origin)),
            self.valid_label.clone(),
        );
        let sequence = self.published.write(fields, "value", out, |out| {
            self.play.record(self.valid_label.as_deref(), out)
        })?;
        Ok(RecordAnswer { sequence, refused })
    }
    fn state(&mut self, event: Event, at: WallTime) -> Result<(), Refusal> {
        if matches!(event, Event::Attach(..) | Event::Resize(..)) {
            return Err(Refusal("supply view facts to attach or resize".into()));
        }
        self.lifecycle.apply(event).map_err(Refusal)?;
        if matches!(event, Event::Hide | Event::Interrupt | Event::Detach) {
            self.stopped.get_or_insert(at);
            self.release();
        }
        let s = self.lifecycle.state();
        if matches!(event, Event::Show | Event::Restore) && !s.hidden && !s.interrupted {
            if let Some(start) = self.stopped.take() {
                self.resumed = Some(
                    self.resumed
                        .unwrap_or(0)
                        .saturating_add(at.0.saturating_sub(start.0)),
                );
            }
        }
        if !self.lifecycle.may_submit() {
            self.last = None;
            self.owed = 0;
        }
        if event == Event::Restore {
            self.published.whole();
        }
        self.redraw = true;
        Ok(())
    }
    fn pressure(&mut self, m: Level, t: Level) {
        self.max_hz = if m.max(t) >= Level::Serious { 30 } else { 120 };
    }
    fn replies(&mut self, r: &[Reply]) {
        self.redraw |= r.iter().any(|r| {
            matches!(
                r.body,
                ReplyBody::PresentSkipped { .. } | ReplyBody::Fault { .. }
            )
        });
    }
    fn save(&mut self, at: WallTime) -> Result<Vec<u8>, Refusal> {
        let snapshot = self.queue.snapshot()?;
        self.redraw |= self.play.held || self.play.contact.is_some();
        self.release();
        let p = &self.play;
        let mut out = b"Q3".to_vec();
        out.extend(p.ticks.to_le_bytes());
        out.extend(p.value.unwrap_or(0).to_le_bytes());
        let pad = self.connection.map_or(p.pad, |(_, pad)| pad);
        out.extend([
            p.value.is_some() as u8,
            0,
            p.focused as u8,
            0,
            0,
            pad.is_some() as u8,
            pad.unwrap_or(0),
            p.origin as u8,
        ]);
        out.extend(self.stopped.unwrap_or(at).0.to_le_bytes());
        out.extend(self.resumed.unwrap_or(0).to_le_bytes());
        let label = self.valid_label.as_deref();
        out.extend(label.map_or(u16::MAX, |s| s.len() as u16).to_le_bytes());
        if let Some(s) = label {
            out.extend(s.as_bytes());
        }
        out.extend(snapshot);
        Ok(out)
    }
}
