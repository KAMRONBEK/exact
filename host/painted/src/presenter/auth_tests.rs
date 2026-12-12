//! Android auth session requests on the presenter channel (LLP 1069.006 D5a).
use super::*;
use exact_runner::{auth, Answer, DataError, Event, Store, Value};

#[derive(Default)]
struct Signer {
    extra: Vec<exact_runner::Request>,
}

impl DataSource for Signer {
    fn query(&mut self, name: &str, _: &[Value]) -> Result<Value, DataError> {
        Err(DataError::UnknownSource(name.into()))
    }
    fn answer(&mut self, _: &mut Store, name: &str, _: &[Value]) -> Result<Answer, DataError> {
        if name == "logoutTwo" {
            let mut first = exact_runner::Request::post_json(
                "exact-auth:",
                r#"{"url":"https://as.test/logout/1","callback":"app.test:/cb","state":"s1","logout":true}"#,
            );
            first.fetch = Some(1);
            let mut second = exact_runner::Request::post_json(
                "exact-auth:",
                r#"{"url":"https://as.test/logout/2","callback":"app.test:/cb","state":"s2","logout":true}"#,
            );
            second.fetch = Some(2);
            self.extra.push(second);
            return Ok(Answer::Later(first));
        }
        Ok(Answer::Later(exact_runner::Request::post_json(
            "exact-auth:",
            r#"{"url":"https://as.test/a","callback":"app.test:/cb","state":"s1"}"#,
        )))
    }
    fn more_for(&mut self, _: exact_runner::Target) -> Vec<exact_runner::Request> {
        std::mem::take(&mut self.extra)
    }
    fn grants(&self) -> &str {
        "auth.session https://as.test\nauth.callback app.test:/cb\nauth.callback app.test://host/cb\nauth.callback https://app.test/cb"
    }
}

fn auth_presenter() -> (Presenter<Signer>, Vec<u8>) {
    let plan = crate::test_plan(
        r#"component App
  mutation signed as shape string
  action go
    send signed = signIn()
  view
    button press=go testId="go"
      text "Sign in"
"#,
    );
    let (mut p, error) = Presenter::boot_with_fixture_fonts(
        &plan,
        Signer::default(),
        (400., 800.),
        1.,
        PathBuf::new(),
        PainterChoice::Cpu,
    )
    .unwrap();
    assert!(error.is_none());
    p.serve_requests();
    (p, plan)
}

fn start_auth(p: &mut Presenter<Signer>) -> (u64, u32) {
    let runner = p.host.runner_mut();
    let key = runner.kernel().find_by_test_id("go")[0];
    let node = runner.kernel().node_by_key(key).unwrap().id;
    runner.dispatch(node, Event::Press).unwrap();
    let out = runner.take_requests().pop().unwrap();
    let auth::Arm::Present(session) = auth::arm(runner, &out, false, auth::Browser::Android, None)
    else {
        panic!("a browser session")
    };
    p.open_auth(out.ticket, session);
    (out.ticket, p.requests.last)
}

#[test]
fn auth_reload_retires_old_reader_ids_before_reusing_a_runner_ticket() {
    for taken in [false, true] {
        let (mut p, plan) = auth_presenter();
        let (old_ticket, old_id) = start_auth(&mut p);
        if taken {
            p.take_requests();
        }
        assert!(
            p.reload(&plan, Signer::default()).unwrap()
                == crate::presenter::ReloadResult::Applied(None)
        );
        let (ticket, id) = start_auth(&mut p);
        assert_eq!(
            ticket, old_ticket,
            "the replacement runner reuses the ticket"
        );
        assert_ne!(id, old_id, "reader ids survive reload");
        assert!(
            !p.answer_request(old_id, Some("cancelled")),
            "the old timeout is dropped"
        );
        assert!(p.host.runner_mut().auth_mut().live(ticket).is_some());
        assert!(p.host.runner_mut().take_request_refusal(true).is_none());
        let requests: Vec<_> = decode(p.take_requests())
            .into_iter()
            .filter(|r| matches!(r.0, 17 | 19))
            .collect();
        assert_eq!(requests.len(), 2);
        assert_eq!(
            (requests[0].0, requests[0].2.clone()),
            (19, vec![old_id as i32])
        );
        assert_eq!((requests[1].0, requests[1].1), (17, id));
        assert_eq!(
            strings(&requests[1].2[..requests[1].2.len() - 1], 0),
            ["https://as.test/a", "app.test:/cb", "s1"]
        );
        assert_eq!(requests[1].2.last(), Some(&0), "a sign-in is not logout");
        assert!(p.answer_request(id, Some("cancelled")));
        let (_, exact_runner::Outcome::Response(response)) =
            p.host.runner_mut().take_request_refusal(true).unwrap()
        else {
            panic!("a cancellation response")
        };
        assert_eq!(response.status, 499);
    }
}

#[test]
fn auth_reader_recreation_keeps_only_acknowledged_waits() {
    for (taken, opened) in [(false, false), (true, false), (true, true)] {
        let (mut p, _) = auth_presenter();
        let (ticket, id) = start_auth(&mut p);
        if taken {
            p.take_requests();
        }
        if opened {
            assert!(p.answer_request(id, Some("opened")));
        }
        p.reader_replaced(Box::new(crate::raster::Raster::new()));
        if opened {
            assert!(p.host.runner_mut().auth_mut().live(ticket).is_some());
            assert!(p.host.runner_mut().take_request_refusal(true).is_none());
            assert!(p.answer_request(id, Some("cancelled")));
        } else {
            assert!(p.host.runner_mut().auth_mut().live(ticket).is_none());
            assert!(!p.answer_request(id, Some("opened")));
            let requests = decode(p.take_requests());
            assert!(!requests.iter().any(|r| r.0 == 17), "the launch is retired");
            assert!(requests.iter().any(|r| r.0 == 19 && r.2 == [id as i32]));
        }
        let (_, exact_runner::Outcome::Response(response)) =
            p.host.runner_mut().take_request_refusal(true).unwrap()
        else {
            panic!("a cancellation response")
        };
        assert_eq!(response.status, 499);
        start_auth(&mut p);
    }
}

#[test]
fn auth_browser_launch_failure_is_answered_through_the_reader() {
    for (answer, status) in [("unavailable", 501), ("failed", 502)] {
        let (mut p, _) = auth_presenter();
        let (ticket, id) = start_auth(&mut p);
        p.take_requests();
        assert!(p.answer_request(id, Some(answer)));
        let (settled, exact_runner::Outcome::Response(response)) =
            p.host.runner_mut().take_request_refusal(true).unwrap()
        else {
            panic!("a launch failure response")
        };
        assert_eq!(settled, ticket);
        assert_eq!(response.status, status);
        assert!(!p.answer_request(id, Some(answer)));
    }
}

#[test]
fn auth_ephemeral_refuses_without_queuing_a_browser_launch() {
    for ephemeral in [true, false] {
        let (mut p, _) = auth_presenter();
        let runner = p.host.runner_mut();
        let key = runner.kernel().find_by_test_id("go")[0];
        let node = runner.kernel().node_by_key(key).unwrap().id;
        runner.dispatch(node, Event::Press).unwrap();
        let mut out = runner.take_requests().pop().unwrap();
        let reach = out.request.reach;
        out.request = exact_data::auth::open_auth_session(
            "https://as.test/a",
            "app.test:/cb",
            "s1",
            ephemeral,
        );
        out.request.reach = reach;
        let auth::Arm::Present(session) =
            auth::arm(runner, &out, false, auth::Browser::Android, None)
        else {
            panic!("a session")
        };
        p.open_auth(out.ticket, session);
        let requests = decode(p.take_requests());
        if ephemeral {
            assert!(
                !requests.iter().any(|r| r.0 == 17),
                "ephemeral must never launch a shared browser"
            );
            assert!(p.requests.waiting.is_empty());
            let (ticket, exact_runner::Outcome::Response(response)) =
                p.host.runner_mut().take_request_refusal(true).unwrap()
            else {
                panic!("an unavailable response")
            };
            assert_eq!((ticket, response.status), (out.ticket, 501));
            assert!(String::from_utf8_lossy(&response.body).contains("ephemeral"));
        } else {
            assert_eq!(requests.iter().filter(|r| r.0 == 17).count(), 1);
            assert!(p.host.runner_mut().take_request_refusal(true).is_none());
        }
    }
}

#[test]
fn auth_callback_answer_completes_its_own_ticket_including_reverse_order_logouts() {
    let plan = crate::test_plan(
        r#"component App
  state open = false
  resource logouts = logoutTwo() when open as shape string else empty()
  action go
    open = true
  view
    column
      button press=go testId="go"
        text "Log out"
      text logouts
"#,
    );
    let (mut p, error) = Presenter::boot_with_fixture_fonts(
        &plan,
        Signer::default(),
        (400., 800.),
        1.,
        PathBuf::new(),
        PainterChoice::Cpu,
    )
    .unwrap();
    assert!(error.is_none());
    p.serve_requests();
    let runner = p.host.runner_mut();
    let key = runner.kernel().find_by_test_id("go")[0];
    let node = runner.kernel().node_by_key(key).unwrap().id;
    runner.dispatch(node, Event::Press).unwrap();
    let requests = runner.take_requests();
    assert_eq!(requests.len(), 2);
    let mut started = Vec::new();
    for out in requests {
        let auth::Arm::Present(session) = auth::arm(
            p.host.runner_mut(),
            &out,
            false,
            auth::Browser::Android,
            None,
        ) else {
            panic!("a logout session")
        };
        p.open_auth(out.ticket, session);
        started.push((out.ticket, p.requests.last));
    }
    p.take_requests();
    let (first_ticket, first_id) = started[0];
    let (second_ticket, second_id) = started[1];

    // Newer Auth Tab returns first without state; it settles only its own ticket.
    assert!(p.answer_request(second_id, Some("callback:app.test:/cb")));
    let (settled, exact_runner::Outcome::Response(response)) =
        p.host.runner_mut().take_request_refusal(true).unwrap()
    else {
        panic!("a callback response")
    };
    assert_eq!((settled, response.status), (second_ticket, 200));
    assert_eq!(String::from_utf8_lossy(&response.body), "app.test:/cb");
    assert!(
        p.host.runner_mut().auth_mut().live(first_ticket).is_some(),
        "the older logout stays live for its own tab result"
    );

    // Older Auth Tab returns second without state and settles its own ticket too.
    assert!(p.answer_request(first_id, Some("callback:app.test:/cb")));
    let (settled, exact_runner::Outcome::Response(response)) =
        p.host.runner_mut().take_request_refusal(true).unwrap()
    else {
        panic!("a callback response")
    };
    assert_eq!((settled, response.status), (first_ticket, 200));
    assert_eq!(String::from_utf8_lossy(&response.body), "app.test:/cb");
    assert!(!p.answer_request(first_id, Some("callback:app.test:/cb")));
}

#[test]
fn auth_callback_answer_validates_and_rejects_mismatched_or_malformed_uris() {
    for (url, expected_status, expected_body) in [
        (
            "app.test:/cb?code=secret&state=s1",
            200,
            "app.test:/cb?code=secret&state=s1",
        ),
        (
            "app.test:/cb?code=secret&state=wrong",
            502,
            "not the request's",
        ),
        (
            "app.test:/cb?code=secret&state=s1&state=s1",
            502,
            "more than once",
        ),
        (
            "app.test://a b@host/cb?state=s1",
            502,
            "not an absolute URL",
        ),
    ] {
        let (mut p, _) = auth_presenter();
        let (ticket, id) = start_auth(&mut p);
        p.take_requests();
        assert!(p.answer_request(id, Some(&format!("callback:{url}"))));
        let (settled, exact_runner::Outcome::Response(response)) =
            p.host.runner_mut().take_request_refusal(true).unwrap()
        else {
            panic!("an auth response")
        };
        assert_eq!(
            (settled, response.status),
            (ticket, expected_status),
            "{url}"
        );
        let body = String::from_utf8_lossy(&response.body);
        assert!(body.contains(expected_body), "{url}: {body}");
        assert!(p.host.runner_mut().auth_mut().live(ticket).is_none());
    }
}

fn start_auth_callback(p: &mut Presenter<Signer>, callback: &str, state: &str) -> (u64, u32) {
    let runner = p.host.runner_mut();
    let key = runner.kernel().find_by_test_id("go")[0];
    let node = runner.kernel().node_by_key(key).unwrap().id;
    runner.dispatch(node, Event::Press).unwrap();
    let mut out = runner.take_requests().pop().unwrap();
    let reach = out.request.reach;
    out.request = exact_data::auth::open_auth_session("https://as.test/a", callback, state, false);
    out.request.reach = reach;
    let auth::Arm::Present(session) = auth::arm(runner, &out, false, auth::Browser::Android, None)
    else {
        panic!("a browser session")
    };
    p.open_auth(out.ticket, session);
    p.take_requests();
    (out.ticket, p.requests.last)
}

#[test]
fn auth_receive_callback_settles_valid_and_malformed_userinfo_ahead_of_trailing_cancel() {
    for (callback, url, expected_status, expected_body) in [
        (
            "app.test://host/cb",
            "app.test://host/cb?code=secret&state=s1",
            200,
            "app.test://host/cb?code=secret&state=s1",
        ),
        (
            "app.test://host/cb",
            "app.test://a b@host/cb?state=s1",
            502,
            "not an absolute URL",
        ),
        (
            "https://app.test/cb",
            "https://a b@app.test/cb?state=s1",
            502,
            "not an absolute URL",
        ),
        (
            "app.test://host/cb",
            "app.test://user@host/cb?state=s1",
            502,
            "userinfo",
        ),
    ] {
        let (mut p, _) = auth_presenter();
        let (ticket, id) = start_auth_callback(&mut p, callback, "s1");
        assert!(
            auth::receive_callback(p.host.runner_mut(), url),
            "{url} must be consumed as a callback, not navigated"
        );
        // Trailing deferred RESULT_CANCELED arrives behind Exact.open on the owner thread.
        p.answer_request(id, Some("cancelled"));
        let (settled, exact_runner::Outcome::Response(response)) =
            p.host.runner_mut().take_request_refusal(true).unwrap()
        else {
            panic!("an auth response")
        };
        assert_eq!(
            (settled, response.status),
            (ticket, expected_status),
            "{url}"
        );
        let body = String::from_utf8_lossy(&response.body);
        assert!(body.contains(expected_body), "{url}: {body}");
        assert!(p.host.runner_mut().take_request_refusal(true).is_none());
        assert!(p.host.runner_mut().auth_mut().live(ticket).is_none());
    }

    // Wrong-state malformed callback is consumed without settling; trailing cancel settles 499.
    let (mut p, _) = auth_presenter();
    let (ticket, id) = start_auth_callback(&mut p, "app.test://host/cb", "s1");
    assert!(auth::receive_callback(
        p.host.runner_mut(),
        "app.test://a b@host/cb?state=wrong"
    ));
    assert!(p.host.runner_mut().auth_mut().live(ticket).is_some());
    assert!(p.answer_request(id, Some("cancelled")));
    let (settled, exact_runner::Outcome::Response(response)) =
        p.host.runner_mut().take_request_refusal(true).unwrap()
    else {
        panic!("a cancellation response")
    };
    assert_eq!((settled, response.status), (ticket, 499));

    // Unclaimed ordinary link is not consumed; trailing cancel settles 499.
    let (mut p, _) = auth_presenter();
    let (ticket, id) = start_auth_callback(&mut p, "app.test://host/cb", "s1");
    assert!(!auth::receive_callback(
        p.host.runner_mut(),
        "app.test:/inbox"
    ));
    assert!(p.answer_request(id, Some("cancelled")));
    let (settled, exact_runner::Outcome::Response(response)) =
        p.host.runner_mut().take_request_refusal(true).unwrap()
    else {
        panic!("a cancellation response")
    };
    assert_eq!((settled, response.status), (ticket, 499));
}
