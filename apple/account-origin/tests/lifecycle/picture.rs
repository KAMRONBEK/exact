use super::*;

#[test]
fn a_picture_follows_one_refresh_and_leaves_at_sign_out() {
    use exact_apple_account_origin::Answer;
    let world = World::local();
    let source = format!(
        r#"source thumb() -> Image:
  url "{}/api/me"
  header "Authorization" "Bearer {{secret:auth.access_token}}"
"#,
        world.provider().issuer()
    );
    let world = world.with(
        true,
        &[
            ("source whoAmI", &source),
            (
                "  resource wall",
                "  resource photo = thumb() when account.state == \"signed-in\"\n",
            ),
            ("        button \"Sign out\"", "        text photo.src\n"),
        ],
    );
    let mut host = signed_out_cold(&world);
    host.carrier.hold.store(true, SeqCst);
    host.sign_in("acct-a");
    let login = host.origin.snapshot().unwrap().generation;
    let (first, answer) = host.carrier.held.lock().unwrap().pop().unwrap();
    let bearer = |request: &Request| {
        request
            .headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("Authorization"))
            .unwrap()
            .1
            .clone()
    };
    assert!(first.picture.is_some());
    world.provider().expire_access();
    answer(Answer::Response {
        status: 401,
        headers: vec![],
        body: vec![],
    });
    host.settle();
    let (second, answer) = host.carrier.held.lock().unwrap().pop().unwrap();
    assert_eq!(world.provider().refreshes(), 1);
    assert_eq!(login, host.origin.snapshot().unwrap().generation);
    assert_ne!(bearer(&first), bearer(&second));
    let live = Arc::new(());
    let held = live.clone();
    second.picture.unwrap().on_release(move || drop(held));
    answer(Answer::Response {
        status: 200,
        headers: vec![],
        body: br#"{"src":"picture:test","width":3,"height":2}"#.to_vec(),
    });
    host.settle();
    let Some(exact_plan::Value::Record(fields)) = host.engine().resource("photo") else {
        panic!("the retry must answer the picture");
    };
    assert_eq!(fields[0].as_str(), Some("picture:test"));
    assert_eq!(Arc::strong_count(&live), 2);
    host.press("sign-out");
    host.settle();
    assert_eq!(Arc::strong_count(&live), 1);
}

#[test]
fn a_picture_login_changes_between_pumps_but_survives_a_lock() {
    let world = World::local();
    let mut host = signed_out_cold(&world);
    host.sign_in("acct-a");
    let before = host.origin.snapshot().unwrap().clone();
    world.sign_out_elsewhere();
    let mut other = world.launch(Startup::Active);
    other.sign_in("acct-a");
    drop(other);
    host.settle();
    let after = host.origin.snapshot().unwrap().clone();
    assert_eq!(before.account_key, after.account_key);
    assert_ne!(before.generation, after.generation);

    world.keychain.locked.store(true, SeqCst);
    host.settle();
    assert!(host.origin.snapshot().unwrap().account_key.is_empty());
    world.keychain.locked.store(false, SeqCst);
    host.origin.protected_data_available();
    host.settle();
    assert_eq!(host.origin.snapshot().unwrap().generation, after.generation);
    assert_eq!(
        host.origin.snapshot().unwrap().account_key,
        after.account_key
    );
}
