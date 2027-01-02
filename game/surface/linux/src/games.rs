//! Plays a game of `worlds` in `app.json` on a canvas (LLP 1231.000 D11), through the entry
//! points that an Android app calls too (LLP 1225.001 D1).
#[cfg(feature = "sound")]
use crate::Again;
use crate::{game_text::Text, store::SaveStore, DeviceEvent};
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
use std::path::Path;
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
    /// For a package with `models` there.
    #[cfg(feature = "models")]
    pub places: Option<crate::models::Places>,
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

fn wall() -> WallTime {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    WallTime(since.map_or(0, |time| time.as_nanos() as u64))
}

/// A game on its canvas.
pub(crate) struct Playing {
    name: &'static str,
    world: HostedWorld,
    pub shown: bool,
    store: Option<SaveStore>,
    /// Whether the store lacks something that the game heard or did.
    unsaved: bool,
    last: WallTime,
    #[cfg(feature = "sound")]
    sound: Option<exact_game_host::MobileAudioController>,
    #[cfg(feature = "models")]
    pub models: crate::models::Models,
}

impl Playing {
    pub fn open(
        name: &'static str,
        game: &Game,
        shaders: &[u8],
        capabilities: Capabilities,
        #[cfg(feature = "sound")] wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, Refusal> {
        // A game without a renderer has no shaders.
        let shaders = (!shaders.is_empty()).then_some(shaders);
        let mut world = match game.hosted_with_assets {
            Some(hosted) => hosted("{}", shaders, game.assets, capabilities)?,
            None => (game.hosted)("{}", shaders)?,
        };
        world.set_os_text_bridge(Arc::new(Text::default()));
        world.continues_overlays();
        #[cfg(not(feature = "sound"))]
        if world.audio_output().is_some() {
            eprintln!("exact: surface {name}: This build plays no sound. Mix it with exact-game-audio-player.");
        }
        #[cfg(feature = "models")]
        let models = crate::models::Models::open(&mut world, game.places)?;
        Ok(Self {
            name,
            shown: true,
            store: None,
            unsaved: false,
            last: wall(),
            #[cfg(feature = "sound")]
            sound: (world.audio_output()).map(|mix| crate::sound::controller(mix, wake)),
            #[cfg(feature = "models")]
            models,
            world,
        })
    }

    /// The time of day, which a changed clock does not turn back while the game runs.
    pub fn now(&mut self) -> WallTime {
        self.last = WallTime(self.last.0.max(wall().0));
        self.last
    }

    /// Continues the save in `folder`. Without a folder to write, and beside another canvas that
    /// holds this game's save, the game plays and keeps nothing. A save that the game refuses is set
    /// aside, and the game starts anew.
    pub fn keep(&mut self, folder: &Path) -> Result<(), Refusal> {
        let opened = SaveStore::open(folder, self.name);
        let opened = opened.and_then(|store| Ok((store.load()?, store)));
        let (kept, store) = match opened {
            Ok(opened) => opened,
            Err(why) => {
                self.tell(&why);
                return Ok(());
            }
        };
        if let Some(kept) = kept {
            let now = self.now();
            if let Err(why) = self.world.load_on_mount(&kept, now) {
                self.tell(&why);
                if let Err(why) = store.set_aside(&kept) {
                    self.tell(&why);
                }
                let healthy = self.world.session().healthy();
                healthy.map_err(|why| Refusal(why.to_string()))?;
            }
        }
        self.store = Some(store);
        Ok(())
    }

    /// Writes the save if the game went on since the last one. The save before stays when this one
    /// cannot be written.
    pub fn save(&mut self) {
        let now = self.now();
        let Some(store) = self.store.as_ref().filter(|_| self.unsaved) else {
            return;
        };
        match self.world.save(now).and_then(|bytes| store.keep(&bytes)) {
            Ok(()) => self.unsaved = false,
            Err(why) => self.tell(&why),
        }
    }

    fn tell(&self, why: &Refusal) {
        eprintln!("exact: surface {}: {}", self.name, why.0);
    }

    /// Passes an input on. A game can refuse one, such as a message that it does not know, and
    /// plays on without it, as on the other hosts.
    pub fn take(&mut self, input: Input<'_, GameEvent>) {
        self.unsaved = true;
        if let Err(why) = self.world.admit(input) {
            self.tell(&why);
        }
    }

    pub fn input(&mut self, at: HostTime, input: surface::Input<'_>) {
        let event = match input {
            surface::Input::Pointer(pointer) => {
                let button = match pointer.button {
                    0 => PointerButton::Left,
                    1 => PointerButton::Middle,
                    2 => PointerButton::Right,
                    3 => PointerButton::Back,
                    4 => PointerButton::Forward,
                    _ => return,
                };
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
            surface::Input::Focus(focused) => {
                self.take(Input::Focus { at, focused });
                // The desktop can end a program that is behind another.
                if !focused {
                    self.save();
                }
                return;
            }
            _ => return,
        };
        self.take(Input::Device { at, event });
    }

    /// When the canvas that began a frame at `began` draws again. A game that rests still looks for an
    /// output.
    #[cfg(feature = "sound")]
    pub fn again(&self, again: Again, began: u64) -> Again {
        let wait = self
            .sound
            .as_ref()
            .and_then(|sound| sound.next_retry_delay());
        match (again, wait.map(|wait| began + wait.as_nanos() as u64)) {
            (Again::Rest, Some(retry)) => Again::At(retry),
            (Again::At(at), Some(retry)) => Again::At(at.min(retry)),
            (again, _) => again,
        }
    }

    /// Adds the next batch of an overlay that one submission could not hold.
    pub fn continues(&mut self, frame: &mut Frame) -> Result<bool, Refusal> {
        self.world.continue_overlay(frame)
    }
}

impl Drop for Playing {
    fn drop(&mut self) {
        // A game that failed keeps the save before.
        if self.world.session().healthy().is_ok() {
            self.save();
        }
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
        #[cfg(feature = "sound")]
        if let Some(sound) = &mut self.sound {
            sound.poll();
        }
        self.unsaved = true;
        self.world.frame(clock, out)
    }
    fn record(&mut self, out: &mut String) -> Result<RecordAnswer, Refusal> {
        self.world.record(out)
    }
    fn state(&mut self, event: Event, at: WallTime) -> Result<(), Refusal> {
        #[cfg(feature = "sound")]
        if let Some(sound) = &mut self.sound {
            sound.set_foreground(matches!(event, Event::Show));
        }
        self.unsaved = true;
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
