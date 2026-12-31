//! A shake through the device rules: it admits its action once at the next tick,
//! wakes a session at rest, and adds nothing while the world is paused or a tape
//! supplies its inputs. Its record replays with no device. A host that recognizes
//! no shake refuses bindings that name one.
use exact_game_core::data::refusal::Fragment;
use exact_game_core::{components, data, Data, Game, Identity, Input, InputEvent, InputKind};
use exact_game_core::{Player, Read, Registration, Sim, Tick, World};
use exact_game_replay::{Error, History, Replay, Supply};
use exact_game_session::{Bindings, DeviceEvent, Origin, Session, Tape};

#[derive(Clone, Copy, Default, Data)]
struct Rolls(u32);
components! { resources: [Rolls] }

#[derive(Clone, Copy, Default, Data)]
struct Args {
    paused: bool,
}

struct Roll;
impl Game for Roll {
    type Args = Args;
    fn registration() -> Registration {
        Registration::new().list(list()).pause("paused")
    }
    fn setup(w: &mut World, _: &Args) {
        w.insert_resource(Rolls(0));
    }
    fn tick(w: &mut World, input: &Input, _: &Args) {
        if input.player(Player(0)).pressed("roll") {
            w.resource_mut::<Rolls>().0 += 1;
        }
    }
    fn present(_: &Read, _: &mut exact_game_core::Present, _: &exact_game_core::Settings) {}
}

enum Joined {
    Records(Box<History>),
    Supplies(Box<Supply>),
}
impl Tape for Joined {
    fn input(&mut self, sim: &mut Sim, event: InputEvent) -> Result<(), Fragment> {
        match self {
            Self::Records(tape) => tape.input(sim, event).map_err(Error::into_fragment),
            Self::Supplies(tape) => tape.input(sim, event).map_err(Error::into_fragment),
        }
    }
    fn before(&mut self, sim: &mut Sim) -> Result<(), Fragment> {
        match self {
            Self::Records(tape) => tape.before(sim).map_err(Error::into_fragment),
            Self::Supplies(tape) => tape.before(sim).map_err(Error::into_fragment),
        }
    }
    fn after(&mut self, sim: &mut Sim) -> Result<(), Fragment> {
        match self {
            Self::Records(tape) => tape.after(sim).map_err(Error::into_fragment),
            Self::Supplies(tape) => tape.after(sim).map_err(Error::into_fragment),
        }
    }
    fn detach(&mut self, sim: Option<&Sim>) {
        if let Self::Records(tape) = self {
            tape.detach(sim);
        }
    }
    fn attach(&mut self, sim: &Sim) -> Result<(), Fragment> {
        match self {
            Self::Records(tape) => tape.attach(sim).map_err(Error::into_fragment),
            Self::Supplies(_) => Ok(()),
        }
    }
    fn supplies(&self) -> bool {
        matches!(self, Self::Supplies(_))
    }
}

fn bindings(controls: &[&str]) -> Bindings {
    let mut bindings = Bindings::new();
    for control in controls {
        bindings.bind_action(Player(0), "roll", control).unwrap();
    }
    bindings
}

fn session(controls: &[&str]) -> Session {
    let mut session = Session::new(1, 0);
    let args = data::encode(&Args::default());
    session
        .make(|| Ok(Origin::of::<Roll>(Identity::default(), args, 7, |_| {})))
        .unwrap();
    session.devices(bindings(controls)).unwrap();
    session
}

fn rolls(session: &Session) -> u32 {
    let sim = session.sim().unwrap();
    sim.world().resource::<Rolls>().0
}

#[test]
fn each_shake_rolls_once_and_wakes_a_session_at_rest() {
    let mut session = session(&["Space", "Shake"]);
    session.advance(1).unwrap();
    assert!(session.rest(false));
    assert!(session.wants_shake());
    for shake in 1..=2 {
        session.device(DeviceEvent::Shake).unwrap();
        assert!(!session.rest(false));
        session.advance(3).unwrap();
        assert_eq!(rolls(&session), shake);
        assert!(session.rest(false));
    }
}

#[test]
fn a_shake_adds_nothing_to_an_action_the_host_or_a_key_holds() {
    for hold in [
        DeviceEvent::Action("roll".into(), true),
        DeviceEvent::Key("Space".into(), true),
    ] {
        let mut session = session(&["Space", "Shake"]);
        session.device(hold).unwrap();
        session.advance(1).unwrap();
        session.device(DeviceEvent::Shake).unwrap();
        session.advance(2).unwrap();
        assert_eq!(rolls(&session), 1);
    }
}

#[test]
fn an_unbound_shake_leaves_the_session_at_rest() {
    let mut session = session(&["Space"]);
    session.advance(1).unwrap();
    assert!(session.rest(false));
    session.device(DeviceEvent::Shake).unwrap();
    assert!(session.rest(false));
    assert!(!session.wants_shake());
}

#[test]
fn a_shake_while_paused_does_not_roll_on_resume() {
    let mut session = session(&["Shake"]);
    for paused in [true, false] {
        session
            .input(InputEvent {
                at: session.next_tick().unwrap(),
                player: Player(0),
                kind: InputKind::Arguments(data::encode(&Args { paused })),
            })
            .unwrap();
        session.advance(1).unwrap();
        if paused {
            session.device(DeviceEvent::Shake).unwrap();
        }
    }
    session.advance(2).unwrap();
    assert_eq!(rolls(&session), 0);
}

#[test]
fn a_recorded_shake_replays_with_no_device_at_the_same_tick() {
    let mut live = session(&["Space", "Shake"]);
    let start = live.save().unwrap();
    live.tape(|sim| {
        let history = History::start(sim, None).map_err(Error::into_fragment)?;
        Ok(Box::new(Joined::Records(Box::new(history))))
    })
    .unwrap();
    live.advance(4).unwrap();
    live.device(DeviceEvent::Shake).unwrap();
    live.advance(4).unwrap();
    let tape: Box<dyn std::any::Any> = live.untape().unwrap();
    let Ok(Joined::Records(mut history)) = tape.downcast::<Joined>().map(|tape| *tape) else {
        panic!("another tape")
    };
    let capsule = history.capsule().unwrap();

    let mut replay = Replay::open::<Roll>(&capsule, Identity::default()).unwrap();
    replay.step_to(Tick(4)).unwrap();
    assert_eq!(replay.sim().world().resource::<Rolls>().0, 0);
    replay.step_to(Tick(5)).unwrap();
    assert_eq!(replay.sim().world().resource::<Rolls>().0, 1);

    // A phone shaken while the tape supplies the inputs changes nothing.
    let mut played = session(&["Space", "Shake"]);
    played.load(&start).unwrap();
    played
        .tape(|sim| {
            let supply = Supply::new(capsule.clone(), sim).map_err(Error::into_fragment)?;
            Ok(Box::new(Joined::Supplies(Box::new(supply))))
        })
        .unwrap();
    while played.next_tick() < Some(capsule.end_tick()) {
        played.device(DeviceEvent::Shake).unwrap();
        played.advance(1).unwrap();
    }
    assert_eq!(rolls(&played), 1);
    assert_eq!(played.hash().unwrap(), live.hash().unwrap());
}

#[test]
fn a_host_that_recognizes_no_shake_refuses_it_by_name() {
    let mut stated = session(&["Space", "Shake"]);
    let refused = stated.host_shake(false).unwrap_err();
    assert_eq!(refused.code(), "E0528");
    assert!(refused.sentence.contains("Shake"));

    let mut rebound = session(&["Space"]);
    rebound.host_shake(false).unwrap();
    let refused = rebound.rebind(bindings(&["Shake"])).unwrap_err();
    assert_eq!(refused.code(), "E0528");
    assert_eq!(rebound.device_bindings(), Some(&bindings(&["Space"])));
    rebound
        .device(DeviceEvent::Key("Space".into(), true))
        .unwrap();
    rebound.advance(1).unwrap();
    assert_eq!(rolls(&rebound), 1);
}
