//! The host end of the mount: a registry row, a silent device and one HUD slot.
mod interim;
mod stamps;
use exact_game_host::*;
use exact_gpu_device::{
    Capabilities, Command, Device, PresentTarget, Presentation, Recorder, ReplyBody, SubmissionId,
    SurfaceId,
};
use interim::{DeviceEvent as E, ROW};
const P: u64 = interim::PERIOD;
const SURFACE: SurfaceId = SurfaceId(47);
fn facts() -> ViewFacts {
    ViewFacts {
        points: [64., 40.],
        scale: 2.,
        safe: [1., 2., 3., 4.],
    }
}
fn clock(began: u64, target: u64, period: u64) -> FrameClock {
    FrameClock {
        began: HostTime(began),
        target: HostTime(target),
        period,
    }
}
/// The drawable callback carries the identity from its submission's commit reply.
#[derive(Clone, Copy)]
struct Drawable {
    submission: SubmissionId,
    generation: u32,
    surface: SurfaceId,
}
#[derive(PartialEq)]
enum Fault {
    DiscardOnNotice,
    SkipUpload,
    SuppressSnapshot,
    SwallowFailure,
    LoseQuarantine,
    KeepUnread,
    ForgetSkipped,
    KeepLostPictures,
}
enum Notice {
    Size(ViewFacts),
    Interrupt(bool, WallTime),
}
struct Host {
    pending: Vec<Notice>,
    interrupted: bool,
    fault: Option<Fault>,
    stored: Option<Vec<u8>>,
    world: Option<Box<dyn World<E>>>,
    occupancy: Occupancy,
    refused: Vec<Refusal>,
    failed: Option<Failed>,
    device: Recorder,
    serial: u64,
    stamps: stamps::Stamps,
    measurements: Vec<(HostTime, HostTime)>,
    drawable: Option<Drawable>,
    aside: Option<Vec<u8>>,
    slot: Option<(u64, String)>,
}
impl Host {
    fn mount(args: &str, kept: Option<&[u8]>, format: Format) -> Result<Self, Refusal> {
        Self::mount_at(args, kept, format, WallTime(0))
    }
    fn mount_at(
        args: &str,
        kept: Option<&[u8]>,
        format: Format,
        wall: WallTime,
    ) -> Result<Self, Refusal> {
        Self::mount_with(ROW.make, args, kept, format, wall)
    }
    fn mount_with(
        make: impl FnOnce(&str, Option<&[u8]>, WallTime) -> Result<Made<E>, Refusal>,
        args: &str,
        kept: Option<&[u8]>,
        format: Format,
        wall: WallTime,
    ) -> Result<Self, Refusal> {
        let (mut world, occupancy, aside) = match make(args, kept, wall)? {
            Made::Ready { world, occupancy } => (world, occupancy, None),
            Made::SetAside {
                fresh,
                why,
                occupancy,
            } => {
                assert!(!why.0.is_empty());
                (fresh, occupancy, Some(kept.unwrap().to_vec()))
            }
        };
        world.shaders(format, 7, &mut |_| {
            panic!("the transfer quad has no shaders")
        })?;
        assert_eq!(world.view(facts())?, [128, 80]);
        let mut device = Recorder::new(7, Capabilities(0));
        device.attach(SURFACE);
        Ok(Self {
            pending: Vec::new(),
            interrupted: false,
            world: Some(world),
            occupancy,
            refused: Vec::new(),
            failed: None,
            fault: None,
            stored: None,
            device,
            serial: 0,
            stamps: Default::default(),
            measurements: Vec::new(),
            drawable: None,
            aside,
            slot: None,
        })
    }
    fn new() -> Self {
        Self::mount("{}", None, Format::Bgra8Unorm).unwrap()
    }
    fn world(&mut self) -> &mut dyn World<E> {
        self.world.as_deref_mut().expect("live mount")
    }
    fn can_post(&self, text: &str) -> bool {
        self.world.is_some()
            && self.occupancy.entries < MAX_INPUTS
            && text.len() <= MAX_POST_BYTES - self.occupancy.post_bytes
    }
    fn encode(&mut self, clock: FrameClock) -> Result<(FrameAnswer, Frame), Failed> {
        let mut frame = Frame {
            commands: vec![],
            bytes: vec![],
        };
        match self.world().frame(clock, &mut frame) {
            Ok(answer) => {
                self.stamps.admitted(answer.inputs.admitted);
                self.occupancy = answer.occupancy;
                Ok((answer, frame))
            }
            Err(failed) => {
                if self.fault == Some(Fault::SwallowFailure) {
                    return Ok((
                        FrameAnswer {
                            arrival_upload: false,
                            next: Next::Rest,
                            inputs: failed.inputs,
                            occupancy: self.occupancy,
                            picture: None,
                            max_hz: 120.try_into().unwrap(),
                        },
                        Frame {
                            commands: vec![],
                            bytes: vec![],
                        },
                    ));
                }
                self.failed = Some(failed.clone());
                self.world = None;
                self.slot = None;
                self.drawable = None;
                self.stamps.retire();
                Err(failed)
            }
        }
    }
    fn frame(&mut self, clock: FrameClock) -> Result<(FrameAnswer, Frame), Failed> {
        Ok(self.update(clock, |_| {})?.expect("foreground update"))
    }
    fn update(
        &mut self,
        clock: FrameClock,
        after_take: impl FnOnce(&mut Vec<Notice>),
    ) -> Result<Option<(FrameAnswer, Frame)>, Failed> {
        if let Some(failed) = &self.failed {
            return Err(failed.clone());
        }
        for notice in std::mem::take(&mut self.pending) {
            match notice {
                Notice::Size(facts) => {
                    self.world().view(facts)?;
                }
                Notice::Interrupt(on, at) => {
                    self.world()
                        .state(if on { Event::Interrupt } else { Event::Restore }, at)?;
                    self.interrupted = on;
                }
            }
        }
        if self.interrupted {
            return Ok(None);
        }
        let (answer, mut frame) = self.encode(clock)?;
        after_take(&mut self.pending);
        if (self.fault == Some(Fault::DiscardOnNotice) && !self.pending.is_empty())
            || (self.fault == Some(Fault::SkipUpload) && answer.picture.is_none())
        {
            return Ok(Some((answer, frame)));
        }
        if let Some(texture) = answer.picture {
            frame.commands.push(Command::Present {
                target: PresentTarget::Surface {
                    surface: SURFACE,
                    texture,
                },
            });
        }
        if !frame.commands.is_empty() {
            self.serial += 1;
            self.device.submit(SubmissionId(self.serial), &frame);
            let replies = self.device.poll();
            // A device with no display to observe says so after the commit of a
            // submission that presents.
            let [Reply {
                submission,
                generation,
                body: ReplyBody::Committed,
            }, unobserved @ ..] = replies.as_slice()
            else {
                panic!("rebuild resources before use: {replies:?}");
            };
            assert!(
                unobserved.iter().all(|r| r.submission == *submission
                    && matches!(r.body, ReplyBody::Presentation(Presentation::NotReported))),
                "{replies:?}"
            );
            assert_eq!(*submission, SubmissionId(self.serial));
            if answer.picture.is_some() {
                self.stamps.picture(*submission, *generation);
                self.drawable = Some(Drawable {
                    submission: *submission,
                    generation: *generation,
                    surface: SURFACE,
                });
            }
            self.replies(&replies);
        }
        Ok(Some((answer, frame)))
    }
    fn presented(&mut self, drawable: Drawable, time: HostTime) {
        if drawable.generation == self.device.generation() && drawable.surface == SURFACE {
            self.stamps.reply(
                drawable.submission,
                Some(time),
                true,
                &mut self.measurements,
            );
        }
    }
    fn replies(&mut self, replies: &[Reply]) {
        let Some(world) = &mut self.world else { return };
        for reply in replies {
            if reply.generation != self.device.generation() {
                continue;
            }
            match reply.body {
                ReplyBody::PresentSkipped { surface: SURFACE } => {
                    if !self.stamps.reply(
                        reply.submission,
                        None,
                        self.fault != Some(Fault::ForgetSkipped),
                        &mut self.measurements,
                    ) {
                        continue;
                    }
                }
                ReplyBody::PresentSkipped { .. } => continue,
                ReplyBody::DeviceLost { generation } if generation == reply.generation => {
                    if self.fault != Some(Fault::KeepLostPictures) {
                        self.stamps.lost(generation, &mut self.measurements);
                    }
                    self.drawable = None;
                }
                _ => {}
            }
            world.replies(std::slice::from_ref(reply));
        }
    }
    fn admit(&mut self, input: Input<'_, E>) -> Result<(), Refusal> {
        let (at, bytes) = match &input {
            Input::Device { at, .. } | Input::Focus { at, .. } => (*at, 0),
            Input::Post { at, text } => (*at, text.len()),
        };
        let world = self
            .world
            .as_mut()
            .ok_or_else(|| Refusal("mount a world before posting input".into()))?;
        world.admit(input)?;
        self.occupancy.entries += 1;
        self.occupancy.post_bytes += bytes;
        self.stamps.accepted.push_back(at);
        Ok(())
    }
    fn publish(&mut self) -> bool {
        if self.world.is_none() {
            return false;
        }
        let mut text = String::new();
        let answer = self.world().record(&mut text).unwrap();
        let suppress = self.fault == Some(Fault::SuppressSnapshot) && !answer.refused.is_empty();
        self.refused.extend(answer.refused);
        if suppress {
            return false;
        }
        if let Some(seq) = answer.sequence {
            if self.fault != Some(Fault::KeepUnread) || self.slot.is_none() {
                self.slot = Some((seq, text));
            }
            true
        } else {
            false
        }
    }
    fn checkpoint(&mut self, at: WallTime) -> Vec<u8> {
        let bytes = self.world().save(at).unwrap();
        let slot = if self.fault == Some(Fault::LoseQuarantine) {
            &mut self.aside
        } else {
            &mut self.stored
        };
        *slot = Some(bytes.clone());
        bytes
    }
    fn post(&mut self, stamp: u64, text: &str) -> Result<(), Refusal> {
        if !self.can_post(text) {
            return Err(Refusal("wait for input capacity on a live mount".into()));
        }
        self.admit(Input::Post {
            at: HostTime(stamp),
            text,
        })
    }
    fn event(&mut self, stamp: u64, event: E) {
        self.admit(Input::Device {
            at: HostTime(stamp),
            event,
        })
        .unwrap();
    }
}
fn mount_picture(supply: impl Fn(Format) -> Format) {
    assert_eq!(ROW.surface, "interim");
    for format in [Format::Rgba8Unorm, Format::Bgra8Unorm] {
        let mut h = Host::mount("{}", None, supply(format)).unwrap();
        let (_, f) = h.frame(clock(0, 0, P)).unwrap();
        assert!(
            f.commands
                .iter()
                .any(|c| matches!(c,Command::CreateTexture(_,d) if d.format==format)),
            "mounted format"
        );
        let clears = |c: &Command| match c {
            Command::BeginRenderPass(p) => {
                matches!(p.colors[0].load, exact_gpu_device::ColorLoad::Clear(_))
            }
            _ => false,
        };
        assert!(f.commands.iter().any(clears));
        assert!(f
            .commands
            .iter()
            .any(|c| matches!(c, Command::WriteTexture(..))));
        let different = if format == Format::Rgba8Unorm {
            Format::Bgra8Unorm
        } else {
            Format::Rgba8Unorm
        };
        assert!(h.world().shaders(different, 7, &mut |_| Ok(())).is_err());
    }
    assert!(Host::mount("{}", None, Format::Bgra8UnormSrgb).is_err());
}

#[test]
fn mount_registers_the_surface_and_presents_its_first_picture() {
    mount_picture(|format| format);
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "mounted format")]
fn seeded_mount_forces_rgba() {
    mount_picture(|_| Format::Rgba8Unorm);
}

fn text(h: &mut Host) -> String {
    h.publish();
    h.slot.as_ref().unwrap().1.clone()
}
fn value(v: i32) -> String {
    format!(r#"{{"value":{v},"contact":null,"origin":"App"}}"#)
}
fn quad(f: &Frame) -> (u32, u32, u32, u32) {
    f.commands
        .iter()
        .find_map(|c| match c {
            Command::CopyTexture { x, y, region, .. } => {
                Some((*x, *y, region.width, region.height))
            }
            _ => None,
        })
        .unwrap()
}

// Each negative case changes one delivery through the same host drive.
macro_rules! row {
    ($name:ident, $seed:ident, $why:literal, |$bad:ident| $body:block) => {
        #[test]
        fn $name() {
            let $bad = false;
            $body
        }
        #[cfg(debug_assertions)]
        #[test]
        #[should_panic(expected=$why)]
        fn $seed() {
            let $bad = true;
            $body
        }
    };
}

row!(
    arguments_are_typed_at_mount,
    seeded_arguments_dropped,
    "initial argument",
    |bad| {
        let mut h = Host::mount(
            if bad { "{}" } else { r#"{ "start" : -21 }"# },
            None,
            Format::Rgba8Unorm,
        )
        .unwrap();
        assert_eq!(text(&mut h), value(-21), "initial argument");
        for a in [
            "[]",
            r#"{"start":"5"}"#,
            r#"{"start":05}"#,
            r#"{"other":1}"#,
        ] {
            assert!(Host::mount(a, None, Format::Rgba8Unorm).is_err());
        }
    }
);

row!(
    steady_frames_use_the_presentation_target,
    seeded_wake_used_as_target,
    "quad at target",
    |bad| {
        let mut h = Host::new();
        for i in 1..=8 {
            let target = i * P;
            let began = target - P / 2;
            let (a, f) = h
                .frame(clock(began, if bad { began } else { target }, P))
                .unwrap();
            assert_eq!(a.next, Next::Frame);
            assert_eq!(
                quad(&f),
                (8 + (target / 1_000_000 % 109) as u32, 2, 8, 8),
                "quad at target"
            );
        }
    }
);

row!(
    late_frame_caps_new_time_and_retains_the_fraction,
    seeded_stall_played_in_instalments,
    "four ticks after stall",
    |bad| {
        let mut h = Host::new();
        h.frame(clock(0, 0, P)).unwrap();
        h.event(
            0,
            E::Key {
                code: 32,
                down: true,
            },
        );
        h.frame(clock(P / 2, P / 2, P)).unwrap();
        if bad {
            h.frame(clock(4 * P, 4 * P, P)).unwrap();
        }
        h.frame(clock(100 * P, 100 * P, P)).unwrap();
        assert_eq!(text(&mut h), value(4), "four ticks after stall");
        h.frame(clock(100 * P, 100 * P, P)).unwrap();
        assert_eq!(text(&mut h), value(4));
        h.frame(clock(101 * P, 100 * P + P / 2, P)).unwrap();
        assert_eq!(text(&mut h), value(5));
    }
);

row!(
    display_period_changes_without_changing_the_tick_rate,
    seeded_fixed_display_period,
    "absolute deadline",
    |bad| {
        let mut h = Host::new();
        h.frame(clock(0, 0, P)).unwrap();
        h.event(
            0,
            E::Key {
                code: 32,
                down: true,
            },
        );
        let mut t = 0;
        for hz in [60, 120, 30] {
            let period = 1_000_000_000 / hz;
            for _ in 0..12 {
                t += period;
                let (a, _) = h
                    .frame(clock(t - 100, t, if bad { P } else { period }))
                    .unwrap();
                let wait = P - t % P;
                let expected = if wait > period {
                    Next::Sleep(HostTime(t + wait))
                } else {
                    Next::Frame
                };
                assert_eq!(a.next, expected, "absolute deadline");
                assert_eq!(text(&mut h), value((t / P) as i32));
            }
        }
    }
);

row!(
    contacts_coalesced_samples_and_keys_keep_stamp_order,
    seeded_samples_reversed,
    "last sample",
    |bad| {
        use interim::Phase::*;
        let mut h = Host::new();
        h.frame(clock(0, 0, P)).unwrap();
        let touch = |phase, place| E::Contact {
            id: 7,
            phase,
            place,
        };
        h.event(0, touch(Began, [1, 1]));
        h.event(P, touch(Moved, [2, 3]));
        h.event(if bad { P - 1 } else { P }, touch(Moved, [5, 8]));
        h.event(
            P,
            E::Key {
                code: 32,
                down: true,
            },
        );
        let (a, _) = h.frame(clock(P, P, P)).unwrap();
        assert_eq!(a.inputs.admitted, 4);
        assert_eq!(
            text(&mut h),
            r#"{"value":14,"contact":7,"origin":"App"}"#,
            "last sample"
        );
        h.event(2 * P, touch(Ended, [3, 4]));
        h.event(
            2 * P,
            E::Key {
                code: 32,
                down: false,
            },
        );
        h.frame(clock(2 * P, 2 * P, P)).unwrap();
        assert_eq!(text(&mut h), value(7));
    }
);

row!(
    controller_buttons_require_their_joined_pad,
    seeded_pad_join_missing,
    "joined pad",
    |bad| {
        let mut h = Host::new();
        h.frame(clock(0, 0, P)).unwrap();
        let button = |n| Input::Device {
            at: HostTime(P),
            event: E::PadButton { pad: 4, button: n },
        };
        assert!(h.admit(button(9)).is_err());
        h.frame(clock(P, P, P)).unwrap();
        assert_eq!(text(&mut h), "{}");
        h.event(P, E::Join(if bad { 5 } else { 4 }));
        h.admit(button(12)).expect("joined pad");
        h.frame(clock(2 * P, 2 * P, P)).unwrap();
        assert_eq!(text(&mut h), value(12), "joined pad");
    }
);

row!(
    hud_focus_releases_preceding_holds_and_filters_later_devices,
    seeded_focus_lost_in_transit,
    "focus release",
    |bad| {
        let mut h = Host::new();
        h.frame(clock(0, 0, P)).unwrap();
        h.event(
            P,
            E::Key {
                code: 32,
                down: true,
            },
        );
        h.admit(Input::Focus {
            at: HostTime(P),
            focused: bad,
        })
        .unwrap();
        h.post(P, "set 2").unwrap();
        h.event(
            P,
            E::Key {
                code: 32,
                down: true,
            },
        );
        let (a, _) = h.frame(clock(P, P, P)).unwrap();
        assert_eq!(a.inputs.admitted, 4);
        assert_eq!(text(&mut h), value(2), "focus release");
        h.admit(Input::Focus {
            at: HostTime(2 * P),
            focused: true,
        })
        .unwrap();
        h.event(
            2 * P,
            E::Key {
                code: 32,
                down: true,
            },
        );
        h.frame(clock(2 * P, 2 * P, P)).unwrap();
        assert_eq!(text(&mut h), value(3));
    }
);

row!(
    record_replaces_the_unread_slot_and_is_whole_on_restore_and_load,
    seeded_stale_record_slot,
    "unread slot replaced",
    |bad| {
        let mut h = Host::new();
        assert!(h.publish());
        assert_eq!(h.slot, Some((1, "{}".into())));
        h.frame(clock(0, 0, P)).unwrap();
        if bad {
            h.fault = Some(Fault::KeepUnread);
        }
        h.post(P, "set 8").unwrap();
        h.frame(clock(P, P, P)).unwrap();
        assert!(h.publish());
        assert_eq!(h.slot, Some((2, value(8))), "unread slot replaced");
        assert!(!h.publish());
        h.world().state(Event::Interrupt, WallTime(P)).unwrap();
        let kept = h.world().save(WallTime(0)).unwrap();
        h.world().state(Event::Restore, WallTime(8 * P)).unwrap();
        assert!(h.publish());
        assert_eq!(h.slot, Some((3, value(8))));
        let mut loaded = Host::mount("{}", Some(&kept), Format::Rgba8Unorm).unwrap();
        assert!(loaded.publish());
        assert_eq!(loaded.slot, Some((1, value(8))));
    }
);

row!(
    commands_keep_their_origin_and_both_queue_bounds,
    seeded_origin_stripped,
    "least privileged origin",
    |bad| {
        let mut h = Host::new();
        h.frame(clock(0, 0, P)).unwrap();
        let marked = "\u{1}origin:wake\u{1}set 73";
        h.post(0, if bad { "set 73" } else { marked }).unwrap();
        h.post(0, "\u{1}origin:tool\u{1}set 5").unwrap();
        h.post(0, "set 9").unwrap();
        h.frame(clock(P, P, P)).unwrap();
        assert_eq!(
            text(&mut h),
            r#"{"value":9,"contact":null,"origin":"Wake"}"#,
            "least privileged origin"
        );
        h.post(P, "\u{1}origin:app\u{1}set 8").unwrap();
        h.frame(clock(2 * P, 2 * P, P)).unwrap();
        assert_eq!(
            text(&mut h),
            r#"{"value":8,"contact":null,"origin":"Device"}"#
        );
        let full = "ø".repeat((MAX_POST_BYTES - marked.len()) / 2);
        h.post(0, &full).unwrap();
        h.post(0, marked).unwrap();
        let left = MAX_POST_BYTES - full.len() - marked.len();
        h.post(0, &"x".repeat(left)).unwrap();
        assert!(h.post(0, "x").is_err());
        let (a, _) = h.frame(clock(3 * P, 3 * P, P)).unwrap();
        assert_eq!(a.inputs.admitted, 3);
        for _ in 0..MAX_INPUTS - 1 {
            h.admit(Input::Focus {
                at: HostTime(0),
                focused: true,
            })
            .unwrap();
        }
        h.post(0, "set 19").unwrap();
        assert!(h.post(0, "set 20").is_err());
        assert_eq!(
            h.frame(clock(4 * P, 4 * P, P)).unwrap().0.inputs.admitted,
            MAX_INPUTS
        );
        assert!(h.post(0, &"x".repeat(MAX_POST_BYTES + 1)).is_err());
    }
);

row!(
    view_changes_size_scale_and_all_safe_insets,
    seeded_scale_dropped,
    "target pixels",
    |bad| {
        let mut h = Host::new();
        h.frame(clock(0, 0, P)).unwrap();
        let mut f = ViewFacts {
            points: [10.25, 12.],
            scale: if bad { 1. } else { 2. },
            safe: [2., 3., 7., 4.],
        };
        assert_eq!(h.world().view(f).unwrap(), [21, 24], "target pixels");
        let (_, picture) = h.frame(clock(0, 0, P)).unwrap();
        assert_eq!(quad(&picture), (8, 4, 6, 6));
        f.safe = [0., 9., 0., 0.];
        h.world().view(f).unwrap();
        assert_eq!(quad(&h.frame(clock(0, 0, P)).unwrap().1), (0, 0, 3, 3));
        for invalid in [
            ViewFacts { scale: 0., ..f },
            ViewFacts {
                points: [f32::MAX, 1.],
                ..f
            },
            ViewFacts {
                safe: [f32::NAN; 4],
                ..f
            },
        ] {
            assert!(h.world().view(invalid).is_err());
        }
        assert_eq!(quad(&h.frame(clock(0, 0, P)).unwrap().1), (0, 0, 3, 3));
    }
);

row!(
    hidden_world_releases_holds_and_plays_no_time_away,
    seeded_hidden_clock_running,
    "hidden world drew or ticked",
    |bad| {
        for away in [8 * P, u64::MAX / 2] {
            let mut h = Host::new();
            h.frame(clock(0, 0, P)).unwrap();
            h.event(
                P,
                E::Key {
                    code: 32,
                    down: true,
                },
            );
            h.frame(clock(P, P, P)).unwrap();
            assert_eq!(text(&mut h), value(1));
            h.event(
                P,
                E::Key {
                    code: 32,
                    down: true,
                },
            );
            if !bad {
                h.world().state(Event::Hide, WallTime(P)).unwrap();
            }
            let (a, _) = h.frame(clock(away, away, P)).unwrap();
            assert!(
                a.picture.is_none() && a.next == Next::Rest && a.inputs.admitted == 0,
                "hidden world drew or ticked"
            );
            h.world().state(Event::Show, WallTime(away)).unwrap();
            assert_eq!(h.frame(clock(away, away, P)).unwrap().0.inputs.admitted, 0);
            assert_eq!(
                h.frame(clock(away + P, away + P, P))
                    .unwrap()
                    .0
                    .inputs
                    .admitted,
                1
            );
            assert_eq!(text(&mut h), value(1));
            h.world().state(Event::Hide, WallTime(away + P)).unwrap();
            let before = h.world().save(WallTime(away + P)).unwrap();
            h.frame(clock(away + 2 * P, away + 2 * P, P)).unwrap();
            assert_eq!(
                before[2..10],
                h.world().save(WallTime(away + 2 * P)).unwrap()[2..10],
                "saved tick while hidden"
            );
        }
    }
);

row!(
    interrupt_saves_and_restore_resumes_only_after_show,
    seeded_restore_also_shows,
    "restore cleared hide",
    |bad| {
        let mut h = Host::new();
        h.frame(clock(0, 0, P)).unwrap();
        h.post(0, "set 17").unwrap();
        h.frame(clock(P, P, P)).unwrap();
        h.world().state(Event::Hide, WallTime(P)).unwrap();
        h.world().state(Event::Interrupt, WallTime(2 * P)).unwrap();
        let saved = h.world().save(WallTime(0)).unwrap();
        h.world().state(Event::Restore, WallTime(3 * P)).unwrap();
        if bad {
            h.world().state(Event::Show, WallTime(3 * P)).unwrap();
        }
        assert!(
            h.frame(clock(10 * P, 10 * P, P))
                .unwrap()
                .0
                .picture
                .is_none(),
            "restore cleared hide"
        );
        assert_eq!(saved, h.world().save(WallTime(0)).unwrap());
        h.world().state(Event::Show, WallTime(11 * P)).unwrap();
        h.frame(clock(11 * P, 11 * P, P)).unwrap();
        assert_eq!(
            saved[2..10],
            h.world().save(WallTime(11 * P)).unwrap()[2..10]
        );
    }
);

row!(
    pressure_changes_the_requested_rate_and_keeps_the_world,
    seeded_pressure_not_delivered,
    "pressure rate",
    |bad| {
        let mut h = Host::new();
        let saved = h.world().save(WallTime(0)).unwrap();
        for (memory, thermal, hz) in [
            (Level::Critical, Level::Nominal, 30),
            (Level::Fair, Level::Serious, 30),
            (Level::Nominal, Level::Nominal, 120),
        ] {
            if !bad {
                h.world().pressure(memory, thermal);
            }
            assert_eq!(
                h.frame(clock(0, 0, P)).unwrap().0.max_hz.get(),
                hz,
                "pressure rate"
            );
            assert_eq!(h.world().save(WallTime(0)).unwrap(), saved);
        }
    }
);

row!(
    skipped_present_wakes_a_resting_picture,
    seeded_skip_swallowed,
    "skipped picture still owed",
    |bad| {
        let mut h = Host::mount(r#"{"start":0}"#, None, Format::Rgba8Unorm).unwrap();
        let (a, _) = h.frame(clock(0, 0, P)).unwrap();
        assert_eq!(a.next, Next::Rest);
        assert!(a.picture.is_some());
        assert!(h.frame(clock(P, P, P)).unwrap().0.picture.is_none());
        if !bad {
            h.replies(&[Reply {
                submission: SubmissionId(1),
                generation: 7,
                body: ReplyBody::PresentSkipped { surface: SURFACE },
            }]);
        }
        assert!(
            h.frame(clock(2 * P, 2 * P, P)).unwrap().0.picture.is_some(),
            "skipped picture still owed"
        );
        assert!(h.frame(clock(3 * P, 3 * P, P)).unwrap().0.picture.is_none());
        h.post(4 * P, "set 16").unwrap();
        h.frame(clock(4 * P, 4 * P, P)).unwrap();
        h.frame(clock(5 * P, 5 * P, P)).unwrap();
        assert_eq!(text(&mut h), value(16));
    }
);

fn recovery(recover: bool, fault: Option<Fault>) {
    let mut h = Host::new();
    h.fault = fault;
    h.frame(clock(0, 0, P)).unwrap();
    h.post(P, "set 5").unwrap();
    h.frame(clock(P, P, P)).unwrap();
    let lost = h.drawable.unwrap();
    let snapshot = text(&mut h);
    h.replies(&[Reply {
        submission: SubmissionId(0),
        generation: 7,
        body: ReplyBody::DeviceLost { generation: 7 },
    }]);
    h.world().state(Event::Lose, WallTime(P)).unwrap();
    assert!(h.frame(clock(P, P, P)).unwrap().0.picture.is_none());
    assert!(!h.publish());
    h.device = Recorder::new(8, Capabilities(0));
    h.device.attach(SURFACE);
    if recover {
        h.world().state(Event::Recover, WallTime(2 * P)).unwrap();
    }
    h.world()
        .shaders(Format::Bgra8Unorm, 8, &mut |_| Ok(()))
        .expect("new generation");
    let (a, frame) = h.frame(clock(2 * P, 2 * P, P)).unwrap();
    assert_eq!(a.picture.map(|t| t.generation), Some(8), "new generation");
    assert_eq!(text(&mut h), snapshot);
    let mut control = Host::mount(r#"{"start":5}"#, None, Format::Bgra8Unorm).unwrap();
    let (expected, reference) = control.frame(clock(2 * P, 2 * P, P)).unwrap();
    assert_eq!(
        laws::pixels(&frame, a.picture.unwrap()),
        laws::pixels(&reference, expected.picture.unwrap())
    );
    let shown = HostTime(2 * P + 1);
    h.presented(lost, HostTime(P));
    h.presented(h.drawable.unwrap(), shown);
    h.presented(h.drawable.unwrap(), shown);
    assert_eq!(
        h.measurements,
        [(HostTime(P), shown)],
        "recovered presentation"
    );
}
row!(
    lost_device_recovers_resources_at_the_new_generation,
    seeded_recovery_skipped,
    "new generation",
    |bad| {
        recovery(!bad, None);
    }
);
#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "recovered presentation")]
fn seeded_loss_strands_outstanding_stamps() {
    recovery(true, Some(Fault::KeepLostPictures));
}

row!(
    end_detaches_in_every_combination_of_idle_reasons,
    seeded_detach_skipped,
    "detached picture",
    |bad| {
        for mask in 0..16 {
            let mut h = Host::new();
            h.frame(clock(0, 0, P)).unwrap();
            for (i, event) in [Event::Rest, Event::Hide, Event::Interrupt, Event::Lose]
                .into_iter()
                .enumerate()
            {
                if mask & (1 << i) != 0 {
                    h.world().state(event, WallTime(P)).unwrap();
                }
            }
            h.world().save(WallTime(0)).unwrap();
            if !bad {
                h.world().state(Event::Detach, WallTime(P)).unwrap();
            }
            assert!(
                h.frame(clock(P, P, P)).unwrap().0.picture.is_none(),
                "detached picture"
            );
            assert!(h.world().state(Event::Detach, WallTime(P)).is_err());
        }
    }
);

#[derive(Debug, PartialEq)]
enum Start {
    Ready,
    Cancelled,
    Failed(Refusal),
}
fn complete(args: &str, cancelled: bool) -> Start {
    match (cancelled, Host::mount(args, None, Format::Rgba8Unorm)) {
        (true, _) => Start::Cancelled,
        (false, Err(e)) => Start::Failed(e),
        (false, Ok(_)) => Start::Ready,
    }
}
row!(
    failure_has_a_fix_and_a_cancelled_start_has_no_failure,
    seeded_cancel_delivered_as_failure,
    "cancelled start",
    |bad| {
        assert_eq!(complete("{}", false), Start::Ready);
        assert!(
            matches!(complete("[]",false),Start::Failed(r) if r.0.contains("supply a JSON object"))
        );
        for args in ["[]", "{}"] {
            assert_eq!(complete(args, !bad), Start::Cancelled, "cancelled start");
        }
    }
);

mod laws;

mod review;
