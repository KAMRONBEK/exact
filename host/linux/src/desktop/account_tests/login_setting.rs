//! An app with an account opens at login (LLP 1231.000 D23, D29).
use super::*;
use crate::providers::login::tests::Home;

/// The app as `exact build linux` packs it, with the setting above its sign-in.
fn packed(home: &Home) -> (fixture::Notebook, Answers) {
    let setting =
        include_str!("../../../../../modules/packages/login-item/tests/notes/app.contract");
    let part = |from: &str, to: &str| {
        let rest = &setting[setting.find(from).unwrap()..];
        &rest[..rest.find(to).unwrap()]
    };
    let calls = part("  resource login", "  action add:").replace("saved", "setting");
    let shown = part("      if current(login):", "      button \"Add a note\"");
    let source = fixture::NOTES
        .replacen(
            "  action typeDraft(v: string):",
            &format!("{calls}  action typeDraft(v: string):"),
            1,
        )
        .replacen(
            "    column gap=8:\n",
            &format!("    column gap=8:\n{shown}"),
            1,
        );
    let source = format!("{}{source}", part("use loginItem", "type Note"));
    let mut manifest: serde_json::Value =
        serde_json::from_str(include_str!("../../../../../apps/notes/release/app.json")).unwrap();
    manifest["packages"] = serde_json::json!([exact_module_schema::local::login_item::PACKAGE_ID]);
    let mut fixture = fixture::notebook_with(&source, &manifest.to_string(), &[]).unwrap();

    let root = fixture.data.path();
    let auth = fixture.config.auth.clone();
    let (app, plan) = api::account::prepare(
        root,
        fixture.config.envelope.clone(),
        auth,
        false,
        None,
        Some([7; 32]),
        "",
    )
    .unwrap();
    assert_eq!(app.provider(&plan), api::Provider::Providers);
    let bytes = api::encode(&app, &plan).unwrap();
    let (app, plan) = api::account::decode_with_plan::<false>(&bytes).unwrap();
    let services = home.services(root, &plan, home.file().exists());
    fixture.config.envelope = api::account::get(&app).unwrap().envelope.clone();
    let answers = Answers {
        services: Some(services),
        ..Default::default()
    };
    (fixture, answers)
}

#[test]
fn the_setting_of_an_account_app_outlives_its_login() {
    let home = Home::new();
    let (fixture, answers) = packed(&home);
    let store = Arc::new(SharedStore::new(OAuthMemoryStore::new()));
    let authorize: Authorize = Arc::new(|step, _| granted(step, "north"));
    let (input, mut pages, ended) =
        answering::<false>(&fixture, &store, authorize, false, |_| {}, answers);
    let mut shown = page(&mut pages);
    input.send(Action::Presented(shown.receipt.id)).unwrap();
    let mut press = |button: &str, status: &str, next: &str| {
        let shows = |f: &Frame, name: &str| target(f, name).is_some();
        if !shows(&shown, button) || !shows(&shown, "Open at login") {
            shown = wait_for(&input, &mut pages, |f| {
                shows(f, button) && shows(f, "Open at login")
            });
            input.send(Action::Presented(shown.receipt.id)).unwrap();
        }
        input
            .send(Action::Press(target(&shown, button).unwrap()))
            .unwrap();
        shown = wait_for(&input, &mut pages, |f| shows(f, status) && shows(f, next));
        input.send(Action::Presented(shown.receipt.id)).unwrap();
    };
    press("Sign in", "status notRegistered", "Profile north");
    press("Open at login", "status enabled", "Profile north");
    assert!(home.file().exists());
    press("Sign out", "status enabled", "Sign in");
    press("Open at login", "status notRegistered", "Sign in");
    assert!(!home.file().exists());
    input.send(Action::End).unwrap();
    ended().unwrap();
}

#[test]
fn the_login_entry_is_no_answer_of_the_browser() {
    let answer = |args: &[&str]| {
        let args = args.iter().map(Into::into).collect();
        product::arguments(args).map(|(entry, answer)| (entry.at_login(), answer))
    };
    assert_eq!(answer(&["--exact-login"]), Ok((true, None)));
    let url = "com.exact.notebookauth:/oauth?code=1";
    assert_eq!(answer(&[url]), Ok((false, Some(url.into()))));
    assert!(answer(&["--exact-login", url]).is_err());
}
