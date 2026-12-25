use super::*;
use crate::Host;
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    time::{Duration, Instant},
};

const WAIT: Duration = Duration::from_secs(10);

/// The path a request asks for, and its connection.
fn receive(server: &TcpListener) -> (String, TcpStream) {
    let (stream, _) = server.accept().unwrap();
    stream.set_read_timeout(Some(WAIT)).unwrap();
    let mut lines = BufReader::new(&stream).lines();
    let line = lines.next().unwrap().unwrap();
    while !lines.next().unwrap().unwrap().is_empty() {}
    (line.split(' ').nth(1).unwrap().to_owned(), stream)
}

/// The carrier here gives up sooner than either server answer, and only a declared
/// `timeout` makes it wait (LLP 1162.002 D6).
#[test]
fn a_transfer_waits_for_its_sources_timeout() {
    let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let at = server.local_addr().unwrap();
    let plan = contract::compile(&format!(
        r#"type Word = {{ word: string }}

source plain() -> Word:
  url "http://{at}/plain"

source patient() -> Word:
  url "http://{at}/patient"
  timeout 60000

component App:
  resource first = plain() as shape Word else empty()
  resource second = patient() as shape Word else empty()
  view:
    column:
      text (failed(first) ? "failed" : first.word) testId="plain"
      text (failed(second) ? "failed" : second.word) testId="patient"
"#
    ))
    .unwrap();
    let hasty: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_millis(300)))
        .build()
        .into();
    let reads = Reads::workers(&hasty, 2, 2, response).unwrap();
    let mut host: Host<(), Reads> = Host::boot(plan, "/", (), reads, (256, 144)).unwrap();
    let (wake, woken) = mpsc::channel();
    host.wake_with(Box::new(move || {
        let _ = wake.send(());
    }));
    let mut held = [receive(&server), receive(&server)];
    let deadline = Instant::now() + WAIT;
    let until = |host: &mut Host<(), Reads>, name: &str, shown: &str| loop {
        host.settle().unwrap();
        host.frame().unwrap();
        if host.text(name).as_deref() == Some(shown) {
            break;
        }
        let left = deadline.saturating_duration_since(Instant::now());
        (woken.recv_timeout(left)).unwrap_or_else(|_| panic!("{name}: {:?}", host.text(name)));
    };
    until(&mut host, "plain", "failed");
    let (_, patient) = held
        .iter_mut()
        .find(|(path, _)| path == "/patient")
        .unwrap();
    patient
        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 14\r\n\r\n{\"word\":\"yes\"}")
        .unwrap();
    until(&mut host, "patient", "yes");
}
