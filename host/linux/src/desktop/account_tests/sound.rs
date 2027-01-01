//! The sounds of an account end with its screen (LLP 1096 D12).
use super::*;
use crate::desktop::sound::tests::{stand_in, until};

#[test]
fn seeded_a_sound_ends_with_the_account_and_the_next_screen_plays_its_own() {
    let source = fixture::NOTES
        .replacen("  view:", "  action hum:\n    playSound(\"assets/hum.wav\", loop=true)\n  action hush:\n    stopSounds()\n  view:", 1)
        .replacen("column gap=8:", "column gap=8:\n      button \"Hum\" press=hum\n      button \"Hush\" press=hush", 1);
    // One second of one level. Each byte is a character.
    let format = "\x10\0\0\0\x01\0\x01\0\0\x20\0\0\0\x40\0\0\x02\0\x10\0";
    let samples = "  ".repeat(0x2000);
    let hum = format!("RIFF\0\0\0\0WAVEfmt {format}data\0\x40\0\0{samples}");
    let fixture = fixture::notebook_with(
        &format!("sound \"assets/hum.wav\"\n{source}"),
        include_str!("../../../../../apps/notes/release/app.json"),
        &[("assets/hum.wav", &hum)],
    )
    .unwrap();
    let store = Arc::new(SharedStore::new(OAuthMemoryStore::new()));
    let (speaker, heard) = stand_in(fixture.data.path(), || false);
    let authorize: Authorize = Arc::new(|step, _| north(step));
    let (input, mut pages, ended) = window_of(&fixture, &store, authorize, false, |channels| {
        channels.speaker = speaker;
    });
    let mut show = |name: &str| {
        let frame = wait_for(&input, &mut pages, |f| target(f, name).is_some());
        input.send(Action::Presented(frame.receipt.id)).unwrap();
        frame
    };
    let press = |frame: &Frame, name: &str| {
        input
            .send(Action::Press(target(frame, name).unwrap()))
            .unwrap();
    };
    press(&show("Sign in"), "Sign in");
    // The reply of the profile paints the page once more.
    let inside = show("Profile north");
    press(&inside, "Hum");
    until(&heard, |heard| heard.level() > 0.);
    press(&inside, "Sign out");
    let outside = show("Sign in");
    // An open loudspeaker keeps `heard`, as this test and the speaker do.
    until(&heard, |_| Arc::strong_count(&heard) == 2);
    press(&outside, "Hum");
    press(&outside, "Hush");
    until(&heard, |heard| heard.level() == 0.);
    input.send(Action::End).unwrap();
    ended().unwrap();
}
