//! The login starts an app with an account behind its status item (LLP 1231.000 D15, D29).
use super::*;

/// Start the app in its window as the login does, after a sign-in that an earlier run kept.
fn start(signed_in: bool) {
    let source = fixture::NOTES
        .replacen(
            "  view:",
            "  action show:\n    focus()\n  action leave:\n    close()\n  view:",
            1,
        )
        .replacen(
            "      if signedIn:",
            "      button \"Leave\" press=leave\n      if signedIn:\n        button \"Notes\" -exact-menu=\"status\" title=\"Signed in\" press=show",
            1,
        );
    let fixture = fixture::notebook(&source).unwrap();
    let DoorConfig { auth, envelope, .. } = &fixture.config;
    let (auth, envelope) = (auth.clone(), envelope.clone());
    let config = || DoorConfig {
        second_client: None,
        grants: fixture.config.grants.clone(),
        auth: auth.clone(),
        envelope: envelope.clone(),
        read: fixture.config.read,
        base: fixture.config.base.clone(),
        url: "/".into(),
        silent: fixture.config.silent,
    };
    let store = Arc::new(SharedStore::new(OAuthMemoryStore::new()));
    let authorize: Authorize = Arc::new(|step, _| north(step));
    if signed_in {
        let (channels, mut pages) = origin::tests::channels(Default::default(), true);
        let input = channels.input.clone();
        let (config, store, authorize) = (config(), store.clone(), authorize.clone());
        let worker = std::thread::spawn(move || {
            let font = text::Font {
                row: 20.,
                edges: 0.,
                slider: 0.,
                round: true,
                theme: Some(pango::FontDescription::from_string("Sans 12")),
            };
            let (size, answers) = ((540, 480), Answers::default());
            run::<false, _>(
                config, &store, authorize, font, channels, size, false, answers,
            )
        });
        let shown = page(&mut pages);
        input.send(Action::Presented(shown.receipt.id)).unwrap();
        let sign_in = target(&shown, "Sign in").unwrap();
        input.send(Action::Press(sign_in)).unwrap();
        wait_for(&input, &mut pages, |f| target(f, "New note").is_some());
        input.send(Action::End).unwrap();
        worker.join().unwrap().unwrap();
    }
    use exact_plan::collection::{Admission, CollectionPlan};
    let plan = CollectionPlan::decode_with_account(&envelope, Admission::Open, config().read)
        .unwrap()
        .into_plan();
    tray::tests::login::start_an_account(signed_in, |entry| {
        let options = Options {
            entry: entry.first(&plan, false).unwrap().unwrap(),
            collection: Some(opening::Collection::Account(Default::default())),
            ..Options::collection("dev.exact.account", true, &plan, false)
        };
        let config = config();
        window("Notes".into(), options, move |font, mut channels| {
            let opened = open_at_size(&channels.events, &mut channels.seen, || Ok(store))?;
            let Some((store, size)) = opened else {
                return Ok(());
            };
            let answers = Answers::default();
            run::<false, _>(
                config, &store, authorize, font, channels, size, false, answers,
            )
        })
        .unwrap();
    });
}

#[test]
#[ignore = "requires a GTK display and a session bus"]
fn seeded_the_login_opens_an_account_from_the_status_item() {
    start(true);
}

#[test]
#[ignore = "requires a GTK display and a session bus"]
fn seeded_the_login_shows_the_sign_in_of_an_account_without_an_item() {
    start(false);
}
