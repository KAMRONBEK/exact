use super::*;
use crate::Host;
use rustix::event::{poll, PollFd, PollFlags};
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    time::Duration,
};

const LIMIT: Duration = Duration::from_secs(4);

fn to(sender: futures_channel::mpsc::UnboundedSender<Notice>) -> impl Fn(Notice) + Send {
    move |notice| {
        let _ = sender.unbounded_send(notice);
    }
}

fn receive(server: &TcpListener, path: &str) -> TcpStream {
    let mut events = [PollFd::new(server, PollFlags::IN)];
    assert_eq!(
        poll(
            &mut events,
            Some(&rustix::time::Timespec {
                tv_sec: LIMIT.as_secs() as i64,
                tv_nsec: 0
            })
        )
        .unwrap(),
        1
    );
    let (stream, _) = server.accept().unwrap();
    stream.set_read_timeout(Some(LIMIT)).unwrap();
    let mut lines = BufReader::new(&stream).lines();
    let line = lines.next().unwrap().unwrap();
    assert_eq!(line, format!("POST /{path} HTTP/1.1"));
    while !lines.next().unwrap().unwrap().is_empty() {}
    stream
}

fn plan(server: &TcpListener) -> Plan {
    contract::compile(&format!(
        r#"source change(id: number) -> number:
  url "http://{}/{{id}}"
  method "POST"

component App:
  state id = 0
  mutation saved as shape number
  action save:
    let next = id + 1
    id = next
    send saved = change(next)
  view:
    column:
      button "Save" press=save testId="save"
      text `${{match saved {{ case some(n) => n, case none => 0 }}}}` testId="status"
"#,
        server.local_addr().unwrap()
    ))
    .unwrap()
}

fn open_sends(
    path: &std::path::Path,
    plan: &Plan,
    notices: impl Fn(Notice) + Send + 'static,
) -> Result<Sends, String> {
    Service::open(path, plan, crate::reads::Reads::open()?)?.window(
        1,
        notices,
        Arc::default(),
        || {},
    )
}

fn save(host: &mut Host<(), Sends>) {
    host.frame().unwrap();
    host.press(host.find("save").unwrap()).unwrap();
}

/// The servers have no certificate. The first byte of a TLS handshake shows that a request came.
#[test]
fn a_read_and_a_write_go_to_the_server_that_an_argument_names() {
    let [read, write] = [(); 2].map(|()| TcpListener::bind(("127.0.0.1", 0)).unwrap());
    let plan = contract::compile(&format!(
        r#"source load(server: string) -> number:
  url "{{server}}/items"
source change(server: string, id: number) -> number:
  url "{{server}}/items/{{id}}"
  method "POST"
component App:
  resource item = load("https://{}") else empty()
  mutation saved as shape number
  action save:
    send saved = change("https://{}", 1)
  view:
    column:
      button "Save" press=save testId="save"
      text `${{item}}`
"#,
        read.local_addr().unwrap(),
        write.local_addr().unwrap()
    ))
    .unwrap();
    let root = tempfile::tempdir().unwrap();
    let sends = open_sends(root.path(), &plan, |_| {}).unwrap();
    let mut host: Host<(), Sends> = Host::boot(plan, "/", (), sends, (400, 480)).unwrap();
    let greeted = |server: &TcpListener| {
        let mut events = [PollFd::new(server, PollFlags::IN)];
        let limit = rustix::time::Timespec {
            tv_sec: LIMIT.as_secs() as i64,
            tv_nsec: 0,
        };
        assert_eq!(poll(&mut events, Some(&limit)).unwrap(), 1, "no request");
        let (mut stream, _) = server.accept().unwrap();
        stream.set_read_timeout(Some(LIMIT)).unwrap();
        let mut first = [0];
        std::io::Read::read_exact(&mut stream, &mut first).unwrap();
        assert_eq!(first, [0x16]);
    };
    host.settle().unwrap();
    greeted(&read);
    save(&mut host);
    greeted(&write);
}

#[test]
fn seeded_submission_rechecks_the_lease_after_a_held_send() {
    let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let plan = plan(&server);
    let root = tempfile::tempdir().unwrap();
    let (tx, mut notices) = futures_channel::mpsc::unbounded();
    let sends = open_sends(root.path(), &plan, to(tx.clone())).unwrap();
    assert!(open_sends(root.path(), &plan, to(tx)).is_err());
    let mut host: Host<(), Sends> = Host::boot(plan, "/", (), sends, (400, 480)).unwrap();
    save(&mut host);
    let mut first = receive(&server, "1");
    save(&mut host);
    save(&mut host);
    let (tx, rx) = mpsc::channel();
    host.wake_with(Box::new(move || {
        let _ = tx.send(());
    }));
    first
        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\n1")
        .unwrap();
    rx.recv_timeout(LIMIT).unwrap();
    host.settle().unwrap();
    host.frame().unwrap();
    assert_eq!(host.text("status").as_deref(), Some("0"));
    let mut third = receive(&server, "3");
    save(&mut host);
    third
        .write_all(b"HTTP/1.1 504 Gateway Timeout\r\nContent-Length: 0\r\n\r\n")
        .unwrap();
    let deadline = std::time::Instant::now() + LIMIT;
    let notice = loop {
        host.settle().unwrap();
        if let Ok(notice) = notices.try_recv() {
            break notice;
        }
        rx.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
            .unwrap();
    };
    assert!(notice.detail.contains("change"));
    notice.acknowledge.send(()).unwrap();
    host.settle().unwrap();
    save(&mut host);
    let mut fifth = receive(&server, "5");
    fifth
        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\n5")
        .unwrap();
    let deadline = std::time::Instant::now() + LIMIT;
    loop {
        host.settle().unwrap();
        host.frame().unwrap();
        if host.text("status").as_deref() == Some("5") {
            break;
        }
        rx.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
            .unwrap();
    }
}

/// LLP 1162.003 D3: pictures have a queue of their own.
#[test]
fn a_page_of_pictures_fits_beside_the_waiting_submissions() {
    let source = crate::reads::pictures::tests::GRID
        .replace("ORIGIN", &crate::reads::pictures::tests::serve())
        .replace("range(10)", "range(40)");
    let plan = contract::compile(&source).unwrap();
    let root = tempfile::tempdir().unwrap();
    let sends = open_sends(root.path(), &plan, |_| {}).unwrap();
    let mut host: Host<(), Sends> = Host::boot(plan, "/", (), sends, (400, 480)).unwrap();
    let (tx, rx) = mpsc::channel();
    host.wake_with(Box::new(move || {
        let _ = tx.send(());
    }));
    host.settle().unwrap();
    host.frame().unwrap();
    while host.text("there").as_deref() != Some("40 of page 0") {
        let there = host.text("there");
        rx.recv_timeout(LIMIT)
            .unwrap_or_else(|_| panic!("{there:?}"));
        host.settle().unwrap();
        host.frame().unwrap();
    }
}

#[cfg(feature = "commands")]
#[test]
fn seeded_guarded_windows_reset_retires_a_waiting_submission() {
    let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let source = include_str!("../tests/desktop/guarded.contract")
            .replace("component App:", &format!(
                "source change() -> number:\n  url \"http://{}/1\"\n  method \"POST\"\n\ncomponent App:\n  mutation saved as shape number\n  action save:\n    send saved = change()", server.local_addr().unwrap()
            ))
            .replace("      if signedIn:", "      if signedIn:\n        button \"Save\" press=save testId=\"save\"");
    let plan = contract::compile(&source).unwrap();
    let root = tempfile::tempdir().unwrap();
    let service = Service::open(root.path(), &plan, crate::reads::Reads::open().unwrap()).unwrap();
    let admitted = Host::<(), Sends>::admit(plan, exact_linux_api::desktop_links()).unwrap();
    let app = crate::host::ExactApp::new(admitted.selection().0);
    let window = |id| {
        let (tx, _) = futures_channel::mpsc::unbounded();
        let sends = service.window(id, to(tx), Arc::default(), || {}).unwrap();
        let host: Host<(), Sends> = Host::boot_window_measured(
            (&app, &admitted),
            (id, "/note"),
            ((), sends),
            (540, 480),
            || {},
            Box::new(crate::font::Measurer),
        )
        .unwrap();
        host
    };
    let mut first = window(1);
    let mut issuer = window(2);
    save(&mut first);
    let pending = receive(&server, "1");
    save(&mut issuer);
    assert_eq!(issuer.provider().queue.len(), 1);
    issuer.frame().unwrap();
    issuer.press(issuer.find("leave").unwrap()).unwrap();
    drop(pending);
    assert_eq!(app.auth_epoch(), 1);
    assert!(issuer.provider().queue.is_empty());
    assert_eq!(service.writer.lock().unwrap().sequence, 1);
}

#[test]
fn seeded_submission_windows_share_one_marker_and_transfer_the_warning() {
    let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let plan = plan(&server);
    let root = tempfile::tempdir().unwrap();
    let service = Service::open(root.path(), &plan, crate::reads::Reads::open().unwrap()).unwrap();
    let window = |id| {
        let (tx, notices) = futures_channel::mpsc::unbounded();
        let (wake, ready) = mpsc::channel();
        let sends = service
            .window(id, to(tx), Arc::default(), move || {
                let _ = wake.send(());
            })
            .unwrap();
        let host: Host<(), Sends> = Host::boot(plan.clone(), "/", (), sends, (400, 480)).unwrap();
        (host, notices, ready)
    };
    let (mut a, mut notices_a, _) = window(1);
    save(&mut a);
    let mut first = receive(&server, "1");
    let (mut b, mut notices_b, ready) = window(2);
    let (mut closing, _, _) = window(3);
    save(&mut closing);
    closing.provider().closing.store(true, Ordering::Release);
    save(&mut b);
    save(&mut b);
    assert!(notices_b.try_recv().is_err());
    assert_eq!(service.writer.lock().unwrap().sequence, 1);
    first
        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\n1")
        .unwrap();
    ready.recv_timeout(LIMIT).unwrap();
    closing.settle().unwrap();
    assert_eq!(service.writer.lock().unwrap().sequence, 1);
    b.settle().unwrap();
    let mut second = receive(&server, "2");
    save(&mut a);
    second
        .write_all(b"HTTP/1.1 504 Timeout\r\nContent-Length: 0\r\n\r\n")
        .unwrap();
    ready.recv_timeout(LIMIT).unwrap();
    b.settle().unwrap();
    let old = notices_b.try_recv().unwrap();
    assert!(old.detail.contains("attempt 2"));
    drop(b);

    // A is suspended across both the uncertainty and acknowledgement.
    let (mut c, mut notices_c, _) = window(4);
    c.settle().unwrap();
    let current = notices_c.try_recv().unwrap();
    assert_eq!(current.detail, old.detail);
    assert!(old.acknowledge.send(()).is_err());
    current.acknowledge.send(()).unwrap();
    c.settle().unwrap();
    a.settle().unwrap();
    assert!(notices_a.try_recv().is_err());
    assert!(matches!(service.writer.lock().unwrap().state, State::Idle));
    assert_eq!(service.writer.lock().unwrap().sequence, 2);
    save(&mut a);
    let third = receive(&server, "3");
    drop(third);
    drop(a);
    drop(c);
    drop(closing);
    drop(service);
    let (tx, mut notices) = futures_channel::mpsc::unbounded();
    let sends = open_sends(root.path(), &plan, to(tx)).unwrap();
    let mut restored: Host<(), Sends> = Host::boot(plan, "/", (), sends, (400, 480)).unwrap();
    restored.settle().unwrap();
    assert!(notices.try_recv().unwrap().detail.contains("attempt 3"));
    save(&mut restored);
    assert_eq!(
        restored.provider().service.writer.lock().unwrap().sequence,
        3
    );
}
