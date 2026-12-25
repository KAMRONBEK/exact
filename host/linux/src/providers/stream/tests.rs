use super::*;
use exact_module_schema::Target;
use std::{
    sync::mpsc::{channel, Receiver},
    thread,
    time::Duration,
};

const LIMIT: Duration = Duration::from_secs(5);

/// A sender that belongs to no page.
fn sender(policy: StreamContract) -> (Sender<f64>, Arc<Line>, Arc<Mailbox>) {
    let line = Arc::new(Line::new(policy, None));
    let mailbox = Arc::<Mailbox>::default();
    let output = Output {
        line: line.clone(),
        mailbox: mailbox.clone(),
        session: Arc::new(Mutex::new(Session {
            door: exact_module_door::ModuleDoor::new(
                1,
                1,
                Target::Windows,
                vec![],
                Default::default(),
                false,
            )
            .unwrap(),
            leases: Default::default(),
            pending: Default::default(),
        })),
        key: 1,
    };
    (Sender::new(Arc::new(output)), line, mailbox)
}

fn taken(line: &Line) -> (u64, Vec<f64>) {
    let (first, values) = line.take();
    let number = |value| match value {
        Ok(Value::Number(n)) => n,
        value => panic!("{value:?}"),
    };
    (first, values.into_iter().map(number).collect())
}

#[test]
fn seeded_a_lossless_stream_waits_for_the_page_and_the_others_drop_the_oldest() {
    let latest = StreamContract::LatestValue { window_ms: 16 };
    let tolerant = StreamContract::LossTolerant { capacity: 2 };
    for (policy, kept) in [(latest, vec![4.]), (tolerant, vec![3., 4.])] {
        let (sender, line, mailbox) = sender(policy);
        for value in [1., 2., 3., 4.] {
            sender.send(value).unwrap();
        }
        assert_eq!(mailbox.take(true).len(), 1, "one wake for what waits");
        assert_eq!(taken(&line), (1, kept));
    }

    let (sender, line, mailbox) = sender(StreamContract::Lossless { capacity: 2 });
    let (woken, ready) = channel();
    mailbox.wake_with(Box::new(move || woken.send(()).unwrap()));
    let (sent, progress) = channel();
    let worker = thread::spawn(move || {
        for value in [1., 2., 3.] {
            sender.send(value).unwrap();
            sent.send(value).unwrap();
        }
    });
    let next = |progress: &Receiver<f64>| progress.recv_timeout(LIMIT).unwrap();
    assert_eq!((next(&progress), next(&progress)), (1., 2.));
    assert!(progress.recv_timeout(Duration::from_millis(50)).is_err());
    ready.recv_timeout(LIMIT).unwrap();
    assert_eq!(taken(&line), (1, vec![1., 2.]));
    assert_eq!(next(&progress), 3.);
    ready.recv_timeout(LIMIT).unwrap();
    assert_eq!(taken(&line), (3, vec![3.]));
    worker.join().unwrap();
}

#[test]
fn seeded_closing_a_stream_frees_a_waiting_sender_and_runs_its_hooks() {
    let (sender, line, _) = sender(StreamContract::Lossless { capacity: 1 });
    let (told, closed) = channel();
    let hook = told.clone();
    sender.on_close(|| panic!("a hook of the provider"));
    sender.on_close(move || hook.send("then").unwrap());
    sender.send(1.).unwrap();
    let waiting = sender.clone();
    let worker = thread::spawn(move || waiting.send(2.));
    assert!(!sender.closed());
    line.close();
    assert_eq!(closed.recv_timeout(LIMIT), Ok("then"));
    assert!(worker.join().unwrap().is_err());
    assert!(sender.closed() && sender.send(3.).is_err());
    sender.on_close(move || told.send("now").unwrap());
    assert_eq!(closed.recv_timeout(LIMIT), Ok("now"));
}
