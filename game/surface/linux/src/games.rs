//! Plays a game of `worlds` in `app.json` on a canvas (LLP 1231.000 D11), through the entry
//! points that an Android app calls too (LLP 1225.001 D1).
use crate::{game_text::Text, DeviceEvent};
use exact_game_core::PointerPhase;
use exact_game_host::{
    negotiate_capabilities, Event, Failed, Format, Frame, FrameAnswer, FrameClock, HostTime, Input,
    Level, RecordAnswer, Refusal, RegisterBundle, Reply, ViewFacts, WallTime, World,
};
use exact_game_hosted::{HostedWorld, VIEW};
use exact_game_input::PointerButton;
use exact_game_session::{At, DeviceEvent as GameEvent};
use exact_gpu_device::{Capabilities, Command, ReadbackId};
use exact_gpu_surface::{self as surface, Phase, PointerKind};
use exact_gpu_vulkan::VulkanAdapter;
use std::sync::Arc;

type Hosted = fn(&str, Option<&[u8]>) -> Result<HostedWorld, Refusal>;
type HostedWithAssets =
    fn(&str, Option<&[u8]>, Option<&[u8]>, Capabilities) -> Result<HostedWorld, Refusal>;

/// What a game's package exports, and the assets that the build baked for it.
#[derive(Clone, Copy)]
pub struct Game {
    pub hosted: Hosted,
    /// Takes the place of `hosted` for a package with `assets` or `capabilities` in its
    /// `[package.metadata.exact.world]`.
    pub hosted_with_assets: Option<HostedWithAssets>,
    pub assets: Option<&'static [u8]>,
}

/// The logical pixels of one line of a wheel.
const LINE: f64 = 16.0;

/// The nanoseconds of a frame at 60 Hz.
const SIXTIETH: u64 = 16_666_667;

const REQUIRED: Capabilities = Capabilities::BASE_INSTANCE;
const OPTIONAL: [Capabilities; 5] = [
    Capabilities::SHADER_F16,
    Capabilities::INDIRECT_FIRST_INSTANCE,
    Capabilities::TEXTURE_COMPRESSION_ASTC,
    Capabilities::TEXTURE_COMPRESSION_ETC2,
    Capabilities::TEXTURE_COMPRESSION_BC,
];

/// The adapter for a game, and what its device grants.
pub(crate) fn adapter() -> Result<(VulkanAdapter, Capabilities), String> {
    let supported = VulkanAdapter::select(REQUIRED, None)?.supported_capabilities();
    let offered = OPTIONAL.into_iter().filter(|c| supported.contains(*c));
    let optional = offered.fold(REQUIRED, |all, one| all | one);
    negotiate_capabilities(REQUIRED, optional, |caps| VulkanAdapter::select(caps, None))
}

/// The read that marks the end of a batch of an overlay.
pub(crate) fn marker(frame: &Frame) -> Option<ReadbackId> {
    frame.commands.iter().rev().find_map(|c| match c {
        Command::ReadTexture { into, .. } => Some(*into),
        _ => None,
    })
}

pub(crate) fn now() -> WallTime {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    WallTime(since.map_or(0, |time| time.as_nanos() as u64))
}

/// A game on its canvas.
pub(crate) struct Playing {
    name: &'static str,
    world: HostedWorld,
    pub shown: bool,
}

impl Playing {
    pub fn open(
        name: &'static str,
        game: &Game,
        shaders: &[u8],
        capabilities: Capabilities,
    ) -> Result<Self, Refusal> {
        // A game without a renderer has no shaders.
        let shaders = (!shaders.is_empty()).then_some(shaders);
        let mut world = match game.hosted_with_assets {
            Some(hosted) => hosted("{}", shaders, game.assets, capabilities)?,
            None => (game.hosted)("{}", shaders)?,
        };
        world.set_os_text_bridge(Arc::new(Text::default()));
        world.continues_overlays();
        let shown = true;
        Ok(Self { name, world, shown })
    }

    /// Passes an input on. A game can refuse one, such as a message that it does not know, and
    /// plays on without it, as on the other hosts.
    pub fn take(&mut self, input: Input<'_, GameEvent>) {
        if let Err(why) = self.world.admit(input) {
            eprintln!("exact: surface {}: {}", self.name, why.0);
        }
    }

    pub fn input(&mut self, at: HostTime, input: surface::Input<'_>) {
        let event = match input {
            surface::Input::Pointer(pointer) => {
                // A side button is none of the three below.
                if pointer.button > 2 {
                    return;
                }
                let phase = match pointer.phase {
                    Phase::Down => PointerPhase::Down,
                    Phase::Move => PointerPhase::Move,
                    Phase::Up => PointerPhase::Up,
                    Phase::Cancel => PointerPhase::Cancel,
                    // A game hears only a pointer that is down.
                    Phase::Hover | Phase::Leave => return,
                };
                let down = phase == PointerPhase::Down;
                let moves = phase == PointerPhase::Move;
                let button = match pointer.button {
                    0 => PointerButton::Left,
                    1 => PointerButton::Middle,
                    _ => PointerButton::Right,
                };
                if pointer.kind == PointerKind::Mouse && !moves {
                    let event = GameEvent::Button(button, down);
                    self.take(Input::Device { at, event });
                }
                GameEvent::Pointer(At {
                    view: VIEW,
                    at: pointer.at.map(f64::from),
                    origin: [0.0; 2],
                    ratio: 1.0,
                    phase,
                })
            }
            surface::Input::Key(key) => GameEvent::Key(key.code.into(), key.down),
            surface::Input::Wheel(wheel) => {
                GameEvent::Wheel(wheel.delta.map(|points| f64::from(points) / LINE))
            }
            surface::Input::Focus(focused) => return self.take(Input::Focus { at, focused }),
            _ => return,
        };
        self.take(Input::Device { at, event });
    }

    /// Adds the next batch of an overlay that one submission could not hold.
    pub fn continues(&mut self, frame: &mut Frame) -> Result<bool, Refusal> {
        self.world.continue_overlay(frame)
    }
}

impl World<DeviceEvent> for Playing {
    fn shaders(
        &mut self,
        format: Format,
        generation: u32,
        register: &mut RegisterBundle<'_>,
    ) -> Result<(), Refusal> {
        self.world.shaders(format, generation, register)
    }
    fn view(&mut self, facts: ViewFacts) -> Result<[u32; 2], Refusal> {
        self.world.view(facts)
    }
    /// Takes messages. A device's event arrives at [`Self::input`].
    fn admit(&mut self, input: Input<'_, DeviceEvent>) -> Result<(), Refusal> {
        if let Input::Post { at, text } = input {
            self.take(Input::Post { at, text });
        }
        Ok(())
    }
    fn frame(&mut self, mut clock: FrameClock, out: &mut Frame) -> Result<FrameAnswer, Failed> {
        // The window knows the display's period after its first picture.
        if clock.period == 0 {
            clock.period = SIXTIETH;
            clock.target = HostTime(clock.began.0.saturating_add(SIXTIETH));
        }
        self.world.frame(clock, out)
    }
    fn record(&mut self, out: &mut String) -> Result<RecordAnswer, Refusal> {
        self.world.record(out)
    }
    fn state(&mut self, event: Event, at: WallTime) -> Result<(), Refusal> {
        self.world.state(event, at)
    }
    fn pressure(&mut self, memory: Level, thermal: Level) {
        self.world.pressure(memory, thermal);
    }
    fn replies(&mut self, replies: &[Reply]) {
        self.world.replies(replies);
    }
    fn save(&mut self, at: WallTime) -> Result<Vec<u8>, Refusal> {
        self.world.save(at)
    }
}
