use super::*;
use crate::http_tests::{closed_port, Server};
use std::{
    io::ErrorKind,
    io::{Read, Write},
    net::TcpListener,
};

fn kind(reply: Reply) -> FailureKind {
    let Reply::Failed { kind, .. } = reply else {
        panic!("expected failure: {reply:?}")
    };
    kind
}

#[test]
fn only_a_failure_before_request_bytes_is_unsent() {
    check_failures(failure);
}

fn check_failures(report: fn(ureq::Error) -> Reply) {
    let server = Server::open();
    for (url, expected) in [
        (format!("http://{}/", closed_port()), FailureKind::Unsent),
        (server.url("/drop"), FailureKind::Network),
        (server.url("/cut"), FailureKind::Network),
        (server.url("/too-large"), FailureKind::Refused),
    ] {
        let error = agent()
            .post(&url)
            .send(b"write")
            .and_then(response)
            .unwrap_err();
        assert_eq!(kind(report(error)), expected, "{url}");
    }
    let error = crate::http_agent::test_agent(crate::http_tests::MissingName)
        .post("http://nothing.invalid/")
        .send_empty()
        .unwrap_err();
    assert_eq!(kind(report(error)), FailureKind::Unsent);
    let reply = agent()
        .post(server.url("/redirect"))
        .send(b"write")
        .and_then(response)
        .unwrap();
    assert!(matches!(reply, Reply::Response { status: 302, .. }));

    let plain = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let url = format!("https://{}/", plain.local_addr().unwrap());
    let worker = std::thread::spawn(move || {
        let (mut stream, _) = plain.accept().unwrap();
        stream
            .set_read_timeout(Some(crate::http_tests::WAIT))
            .unwrap();
        let mut hello = [0; 4096];
        assert!(stream.read(&mut hello).unwrap() > 0);
        assert_eq!(hello[0], 22, "only the TLS handshake reaches this port");
        stream
            .write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n")
            .unwrap();
    });
    let error = agent().post(url).send(b"write").unwrap_err();
    worker.join().unwrap();
    assert_eq!(kind(report(error)), FailureKind::Unsent);
}

#[test]
fn errors_without_the_connection_step_are_unknown() {
    for error in [
        ureq::Error::ConnectionFailed,
        ureq::Error::HostNotFound,
        ureq::Error::Tls("record error"),
        ureq::Error::RedirectFailed,
        ureq::Error::TooManyRedirects,
        ureq::Error::Io(ErrorKind::ConnectionRefused.into()),
        ureq::Error::Io(ErrorKind::ConnectionReset.into()),
        ureq::Error::Io(ErrorKind::BrokenPipe.into()),
        ureq::Error::Io(ErrorKind::UnexpectedEof.into()),
    ] {
        assert_eq!(kind(failure(error)), FailureKind::Network);
    }
    for error in [
        ureq::Error::Timeout(ureq::Timeout::Connect),
        ureq::Error::Io(ErrorKind::TimedOut.into()),
    ] {
        assert_eq!(kind(failure(error)), FailureKind::Timeout);
    }
}

#[test]
fn the_shared_agent_sends_each_method_once_on_a_kept_connection() {
    for method in ["POST", "PUT", "DELETE", "PATCH"] {
        for body in [b"".as_slice(), b"write".as_slice()] {
            let server = Server::open();
            let agent = agent();
            agent
                .get(server.url("/warm"))
                .call()
                .and_then(response)
                .unwrap();
            let url = server.url("/drop");
            let result = match method {
                "POST" => submit(agent.post(&url), body, None),
                "PATCH" => submit(agent.patch(&url), body, None),
                _ => {
                    let request = ureq::http::Request::builder()
                        .method(method)
                        .uri(&url)
                        .body(body)
                        .unwrap();
                    agent.run(request)
                }
            };
            assert!(result.is_err());
            crate::http_tests::assert_once(&server, method, body);
            server.assert_reused();
        }
    }
}

#[test]
fn the_proof_check_catches_both_wrong_failure_mappings() {
    use crate::http_tests::caught_fault;
    caught_fault("every network failure is unsent", || {
        check_failures(|error| {
            let mut reply = failure(error);
            if let Reply::Failed {
                kind: kind @ FailureKind::Network,
                ..
            } = &mut reply
            {
                *kind = FailureKind::Unsent;
            }
            reply
        })
    });
    caught_fault("no network failure is unsent", || {
        check_failures(|error| {
            let mut reply = failure(error);
            if let Reply::Failed {
                kind: kind @ FailureKind::Unsent,
                ..
            } = &mut reply
            {
                *kind = FailureKind::Network;
            }
            reply
        })
    });
}

#[test]
fn the_server_check_catches_a_redirect_and_a_repeat() {
    use crate::http_tests::{assert_once, caught_fault};
    let server = Server::open();
    let agent = agent();
    let result = agent
        .post(server.url("/redirect"))
        .config()
        .max_redirects(1)
        .build()
        .send_empty();
    caught_fault("redirect ignored", || {
        assert!(matches!(result, Ok(ref reply) if reply.status() == 302))
    });
    for _ in 0..2 {
        let _ = agent.post(server.url("/drop")).send(b"write");
    }
    caught_fault("repeat allowed", || assert_once(&server, "POST", b"write"));
}

#[derive(Default)]
struct Memory(Arc<Mutex<Option<Vec<u8>>>>);
impl crate::record::Record for Memory {
    fn read(&self) -> Result<Option<Vec<u8>>, String> {
        Ok(self.0.lock().unwrap().clone())
    }
    fn write(&mut self, value: Vec<u8>) -> Result<(), String> {
        *self.0.lock().unwrap() = Some(value);
        Ok(())
    }
}

#[test]
fn a_contract_mutation_reports_offline_only_before_sending() {
    use crate::http_tests::WAIT;
    use crate::Host;
    let server = Server::open();
    for (url, expected) in [
        (format!("http://{}/", closed_port()), "offline"),
        (server.url("/redirect"), "error"),
        (server.url("/drop"), "unknown"),
    ] {
        let plan = contract::compile(&format!(
            r#"source write() -> number:
  url "{url}"
  method "POST"

component App:
  mutation saved as shape number
  action save:
    send saved = write()
  view:
    column:
      text (match failure(saved) {{ case some(f) => f.code, case none => "" }}) testId="result"
      text (match failure(saved) {{ case some(f) => f.message, case none => "" }}) testId="message"
      button "Save" press=save testId="save"
"#
        ))
        .unwrap();
        let record = Memory::default();
        let saved = record.0.clone();
        let service = crate::sends::Service::over(Box::new(record), &plan).unwrap();
        let carrier = service
            .window(1, |_| (), Default::default(), || ())
            .unwrap();
        let mut host = Host::boot(plan, "/", (), carrier, (256, 144)).unwrap();
        let (wake, woken) = mpsc::channel();
        host.wake_with(Box::new(move || {
            let _ = wake.send(());
        }));
        host.frame().unwrap();
        host.press(host.find("save").unwrap()).unwrap();
        let deadline = std::time::Instant::now() + WAIT;
        loop {
            host.settle().unwrap();
            host.frame().unwrap();
            if let Some(actual) = host.text("result").filter(|value| !value.is_empty()) {
                assert_eq!(actual, expected, "{url}");
                break;
            }
            woken
                .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                .unwrap_or_else(|_| panic!("{url}: {:?}", host.text("result")));
        }
        let record: serde_json::Value =
            serde_json::from_slice(saved.lock().unwrap().as_ref().unwrap()).unwrap();
        assert_eq!(record["pending"], expected != "offline");
        if url.ends_with("/redirect") {
            assert!(host.text("message").unwrap().contains("HTTP 302"));
        }
    }
}

#[test]
fn a_real_response_timeout_stays_timeout() {
    let server = Server::open();
    let error = agent()
        .post(server.url("/silent"))
        .config()
        .timeout_global(Some(std::time::Duration::from_millis(100)))
        .build()
        .send(b"write")
        .unwrap_err();
    assert_eq!(kind(failure(error)), FailureKind::Timeout);
}

#[cfg(target_os = "linux")]
#[test]
fn a_reset_after_a_complete_write_is_unknown() {
    let check = |report: fn(ureq::Error) -> Reply| {
        let server = Server::open();
        let error = agent()
            .post(server.url("/reset"))
            .send(b"write")
            .unwrap_err();
        assert_eq!(kind(report(error)), FailureKind::Network);
    };
    check(failure);
    crate::http_tests::caught_fault("reset reported unsent", || {
        check(|_| Reply::Failed {
            kind: FailureKind::Unsent,
            message: "seeded reset".into(),
        })
    });
}

#[test]
fn a_warmup_on_another_connection_is_caught() {
    let server = Server::open();
    agent()
        .get(server.url("/warm"))
        .call()
        .and_then(response)
        .unwrap();
    assert!(agent().post(server.url("/drop")).send_empty().is_err());
    crate::http_tests::caught_fault("warm-up on another connection", || server.assert_reused());
}
