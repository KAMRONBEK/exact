// Tests shared across the Rust, C, and Swift fixtures (LLP 1279, step 1).
// Included by both `app-library/carrier/tests/library.rs` and
// `app-library/swift/fixture/tests/swift.rs`, each of which supplies `libraries()`.

/// Only stops a test that hangs.
const LONG: Duration = Duration::from_secs(10);

/// Runs a test on every fixture library at once.
fn each(test: impl Fn(&str, Library) + Sync) {
    std::thread::scope(|scope| {
        for (language, library) in libraries() {
            let test = &test;
            scope.spawn(move || test(language, library));
        }
    });
}

/// A server that answers when the test says so.
enum Heard {
    Sent(Token, Request),
    Stopped(Token),
}

struct Server(Sender<Heard>);

impl Services for Server {
    fn send(&mut self, token: Token, request: Request) {
        let _ = self.0.send(Heard::Sent(token, request));
    }
    fn stop(&mut self, token: Token) {
        let _ = self.0.send(Heard::Stopped(token));
    }
    fn close_opening(&mut self, _: u64) {}
    fn clock(&mut self) -> Option<exact_library_carrier::ClockSample> {
        None
    }
    fn service(&mut self, op: exact_library_carrier::ServiceOp) {
        match op {
            exact_library_carrier::ServiceOp::HttpOpen { token, req } => {
                let body = match req.body {
                    exact_library_carrier::HttpBodySpec::Bytes(table) => Some(table),
                    _ => None,
                };
                let _ = self.0.send(Heard::Sent(
                    token,
                    Request {
                        method: req.method,
                        url: req.url,
                        headers: req.headers,
                        body,
                        timeout: req.timeout,
                    },
                ));
            }
            exact_library_carrier::ServiceOp::HttpCancel { .. } => {}
            _ => {}
        }
    }
}

struct Session {
    carrier: Carrier,
    replies: Replies,
    heard: Receiver<Heard>,
}

impl Session {
    fn new(library: Library) -> Self {
        let (tell, heard) = channel();
        let (give, given) = channel();
        let carrier = Carrier::start(library, |replies| {
            give.send(replies).unwrap();
            Server(tell)
        });
        Self {
            carrier,
            replies: given.recv().unwrap(),
            heard,
        }
    }

    fn ask(&self, source: &str, args: Vec<Value>) -> Receiver<Answer> {
        self.ask_with(source, args, Vec::new()).1
    }

    fn ask_with(
        &self,
        source: &str,
        args: Vec<Value>,
        tables: Vec<Table>,
    ) -> (u64, Receiver<Answer>) {
        let (answer, answered) = channel();
        let args = Value::list(args).to_bytes();
        let id = self.carrier.ask(source, args, tables, move |value| {
            let _ = answer.send(value);
        });
        (id, answered)
    }

    fn get(&self, source: &str, args: Vec<Value>) -> Result<Value, Failure> {
        value(&self.ask(source, args))
    }

    /// Holds the library's thread until the result is dropped, so that what follows is one batch.
    fn block(&self) -> Sender<()> {
        let (inside, entered) = channel();
        let (open, gate) = channel::<()>();
        let none = Value::list(vec![]).to_bytes();
        self.carrier.ask("count", none, vec![], move |_| {
            inside.send(()).unwrap();
            let _ = gate.recv();
        });
        entered.recv_timeout(LONG).unwrap();
        open
    }

    fn sent(&self) -> (Token, Request) {
        match self.heard.recv_timeout(LONG).unwrap() {
            Heard::Sent(token, request) => (token, request),
            Heard::Stopped(token) => panic!("{token:?} was stopped"),
        }
    }

    fn stopped(&self) -> Token {
        match self.heard.recv_timeout(LONG).unwrap() {
            Heard::Sent(_, request) => panic!("{request:?} was sent"),
            Heard::Stopped(token) => token,
        }
    }
}

fn value(answered: &Receiver<Answer>) -> Result<Value, Failure> {
    let answer = answered.recv_timeout(LONG).expect("an answer");
    answer.map(|val| match val {
        exact_library_carrier::AnswerValue::Bytes(bytes) => Value::from_bytes(&bytes).unwrap(),
        exact_library_carrier::AnswerValue::Table(_) => panic!("expected Value answer, got Table"),
    })
}

fn table_answer(answered: &Receiver<Answer>) -> Result<Table, Failure> {
    let answer = answered.recv_timeout(LONG).expect("an answer");
    answer.map(|val| match val {
        exact_library_carrier::AnswerValue::Table(table) => table,
        exact_library_carrier::AnswerValue::Bytes(_) => panic!("expected Table answer, got Value"),
    })
}

fn waits(answered: &Receiver<Answer>) -> bool {
    matches!(
        answered.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Empty)
    )
}

fn ok(status: u16, body: &str) -> Result<Reply, exact_library_carrier::ReplyFailure> {
    ok_with(status, &[], body)
}

fn ok_with(status: u16, headers: &[(&str, &str)], body: &str) -> Result<Reply, exact_library_carrier::ReplyFailure> {
    Ok(Reply {
        status,
        headers: headers
            .iter()
            .map(|(name, value)| ((*name).into(), (*value).into()))
            .collect(),
        body: Table::new(body.as_bytes()),
    })
}

fn note(status: u16, body: &str) -> Value {
    Value::record(vec![Value::Number(f64::from(status)), Value::str(body)])
}

fn put_reply(status: u16, body: &str, etag: &str, headers: &[(&str, &str)]) -> Value {
    let headers = headers
        .iter()
        .map(|(name, value)| Value::list(vec![Value::str(name), Value::str(value)]))
        .collect();
    Value::record(vec![
        Value::Number(f64::from(status)),
        Value::str(body),
        Value::str(etag),
        Value::list(headers),
    ])
}

fn count(count: u32, after_failure: bool) -> Value {
    Value::record(vec![
        Value::Number(f64::from(count)),
        Value::Bool(after_failure),
    ])
}

/// Orders with the index of the one whose value is the highest, and the sum over the active ones.
fn orders(rows: u32) -> (Table, Best) {
    let layout = SlabLayout::from_fields(
        None,
        vec![
            ("price".into(), ColumnKind::F64, false),
            ("quantity".into(), ColumnKind::F64, false),
            ("active".into(), ColumnKind::Bool, false),
            ("name".into(), ColumnKind::String, false),
        ],
    )
    .unwrap();
    let mut best = Best::default();
    let mut most = 0.0;
    let mut random = 1u32;
    let row = |row| {
        random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let price = f64::from(random >> 16);
        let quantity = f64::from(random >> 8 & 0xff);
        let active = random >> 31 == 1;
        if active {
            best.total += price * quantity;
            if best.active == 0 || price * quantity > most {
                (most, best.row) = (price * quantity, row);
            }
            best.active += 1;
        }
        Value::record(vec![
            Value::Number(price),
            Value::Number(quantity),
            Value::Bool(active),
            Value::str(&format!("order {row}")),
        ])
    };
    let rows: Vec<_> = (0..rows).map(row).collect();
    let bytes = encode_rows(&rows, &layout, StringOffsetUnit::Utf8Bytes).unwrap();
    (Table::new(&bytes), best)
}

#[test]
fn a_library_offers_what_the_plan_takes_or_is_refused() {
    each(|_, library| {
        let export = |name: &str, digest: &str| Export {
            function: name == "best",
            name: name.into(),
            digest: digest.into(),
        };
        let taken: Vec<_> = SOURCES
            .iter()
            .chain(&["best"])
            .map(|name| export(name, TYPES))
            .collect();
        library.offers(&taken).unwrap();
        library.offers(&[]).unwrap();
        assert!(library.offers(&[export("count", "notes-2")]).is_err());
        assert!(library.offers(&[export("absent", TYPES)]).is_err());
        assert!(library.function("best", "notes-2").is_none());
        assert!(library.function("count", TYPES).is_none());
    });
}

#[test]
fn a_direct_function_reads_a_table_where_it_lies() {
    let (table, expected) = orders(4_096);
    each(|language, library| {
        let best = library.function("best", TYPES).unwrap();
        let best: BestFunction = unsafe { std::mem::transmute(best) };
        let bytes = table.bytes();
        let view = abi::View {
            handle: 1,
            bytes: abi::Bytes {
                data: bytes.as_ptr(),
                length: bytes.len(),
            },
        };
        let mut found = Best::default();
        assert_eq!(unsafe { best(&view, &mut found) }, 0);
        assert_eq!(found, expected, "{language}");
    });
}

#[test]
fn a_write_waits_for_its_reply_and_delays_no_other_call() {
    each(|language, library| {
        let session = Session::new(library);
        let added = session.ask("addNote", vec![Value::str("Milk")]);
        let (token, request) = session.sent();
        assert_eq!(request.method, "POST");
        assert_eq!(
            request.headers,
            vec![("Content-Type".into(), "text/plain".into())],
            "{language}"
        );
        assert_eq!(request.body.unwrap().bytes(), b"Milk");

        assert_eq!(
            session.get("count", vec![]),
            Ok(count(1, false)),
            "{language}"
        );
        let read = session.ask("readNotes", vec![]);
        let (second, read_req) = session.sent();
        assert_eq!(read_req.method, "GET");
        assert!(read_req.headers.is_empty(), "{language}");
        session.replies.give(second, ok(200, "[]"));
        assert_eq!(value(&read), Ok(note(200, "[]")));
        assert!(waits(&added));

        session.replies.give(token, ok(201, "Milk"));
        assert_eq!(value(&added), Ok(note(201, "Milk")));
        // The same reply again finds nobody.
        session.replies.give(token, ok(201, "Milk"));
        assert_eq!(session.get("count", vec![]), Ok(count(2, false)));

        let refused = session.ask("readNotes", vec![]);
        session
            .replies
            .give(session.sent().0, Err("no route".into()));
        let failed = Failure::App {
            code: "E_NETWORK".into(),
            message: "no route".into(),
        };
        assert_eq!(value(&refused), Err(failed));
        let empty = session.get("addNote", vec![Value::str("")]);
        assert!(matches!(empty, Err(Failure::App { code, .. }) if code == "E_EMPTY"));
        session.carrier.close();
    });
}

#[test]
fn a_request_carries_headers_and_method_and_reads_reply_headers() {
    each(|language, library| {
        let session = Session::new(library);
        let put = session.ask(
            "putNote",
            vec![Value::str("Milk"), Value::str("Bearer tok")],
        );
        let (token, request) = session.sent();
        assert_eq!(request.method, "PUT", "{language}");
        assert_eq!(request.url, "https://notes.test/notes", "{language}");
        assert_eq!(
            request.headers,
            vec![
                ("Authorization".into(), "Bearer tok".into()),
                ("X-Tag".into(), "a".into()),
                ("X-Tag".into(), "b".into()),
            ],
            "{language}"
        );
        assert_eq!(request.body.unwrap().bytes(), b"Milk", "{language}");

        let reply_headers = [
            ("Content-Type", "text/plain"),
            ("ETag", "\"v1\""),
            ("etag", "\"v2\""),
            ("Set-Cookie", "a=1"),
            ("Set-Cookie", "b=2"),
        ];
        session
            .replies
            .give(token, ok_with(200, &reply_headers, "saved"));
        assert_eq!(
            value(&put),
            Ok(put_reply(200, "saved", "\"v1\"", &reply_headers)),
            "{language}"
        );

        let absent = session.ask("putNote", vec![Value::str("Plain"), Value::str("Bearer 2")]);
        let (token, _) = session.sent();
        session.replies.give(token, ok(204, ""));
        assert_eq!(
            value(&absent),
            Ok(put_reply(204, "", "", &[])),
            "{language}"
        );

        // PUT is a write: crashing while it waits reports an unknown outcome.
        let writing = session.ask("putNote", vec![Value::str("Eggs"), Value::str("Bearer 3")]);
        let _ = session.sent();
        assert!(matches!(
            session.get("crash", vec![]),
            Err(Failure::Unavailable(_))
        ));
        assert!(
            matches!(value(&writing), Err(Failure::Unknown(_))),
            "{language}"
        );
        session.carrier.close();
    });
}

#[test]
fn a_library_that_ends_during_a_write_never_loses_or_repeats_it() {
    each(|language, library| {
        let session = Session::new(library);
        let added = session.ask("addNote", vec![Value::str("Milk")]);
        let (write, _) = session.sent();
        let read = session.ask("readNotes", vec![]);
        let (reading, _) = session.sent();
        let crashed = session.ask("crash", vec![]);
        assert!(
            matches!(value(&crashed), Err(Failure::Unavailable(_))),
            "{language}"
        );
        assert!(matches!(value(&added), Err(Failure::Unknown(_))));
        assert!(matches!(value(&read), Err(Failure::Unavailable(_))));
        assert_eq!([session.stopped(), session.stopped()], [write, reading]);

        // The new library knows that the state is gone, and hears nothing of the old one.
        assert_eq!(session.get("count", vec![]), Ok(count(1, true)));
        let read = session.ask("readNotes", vec![]);
        let (reading, _) = session.sent();
        session.replies.give(write, ok(201, "Milk"));
        assert_eq!(session.get("count", vec![]), Ok(count(2, true)));
        assert!(
            waits(&read),
            "a reply to the old library's request 1 is not one to this request 1"
        );
        session.replies.give(reading, ok(200, "[]"));
        assert_eq!(value(&read), Ok(note(200, "[]")));

        // The reply came, and the library ended before it could say so.
        let added = session.ask("addThenCrash", vec![Value::str("Eggs")]);
        session.replies.give(session.sent().0, ok(201, "Eggs"));
        assert!(matches!(value(&added), Err(Failure::Unknown(_))));
        assert_eq!(session.get("count", vec![]), Ok(count(1, true)));
        assert!(session.heard.try_recv().is_err(), "nothing was sent again");
        session.carrier.close();
    });
}

/// How often a server hears one write if the app asks again after each failure that `again` allows.
fn writes(library: Library, again: fn(&Failure) -> bool) -> u32 {
    let session = Session::new(library);
    let mut writes = 0;
    loop {
        let added = session.ask("addThenCrash", vec![Value::str("Eggs")]);
        session.replies.give(session.sent().0, ok(201, "Eggs"));
        writes += 1;
        let failure = value(&added).unwrap_err();
        // A library that fails twice before it answers stays closed.
        assert_eq!(session.get("count", vec![]), Ok(count(1, true)));
        if !again(&failure) || writes == 2 {
            return writes;
        }
    }
}

#[test]
fn seeded_a_retry_after_an_unknown_outcome_writes_twice() {
    each(|_, library| {
        assert_eq!(
            writes(library.clone(), |why| matches!(
                why,
                Failure::Unavailable(_)
            )),
            1
        );
        assert_eq!(writes(library, |_| true), 2);
    });
}

#[test]
fn a_library_that_fails_twice_before_it_answers_stays_closed() {
    each(|_, library| {
        let session = Session::new(library);
        for _ in 0..3 {
            assert!(matches!(
                session.get("crash", vec![]),
                Err(Failure::Unavailable(_))
            ));
        }
        assert!(matches!(
            session.get("count", vec![]),
            Err(Failure::Unavailable(_))
        ));
        session.carrier.close();
    });
}

#[test]
fn it_closes_while_its_thread_reads_a_kept_table_and_wakes_exact() {
    let (table, _) = orders(512);
    each(|language, library| {
        for _ in 0..200 {
            // Only Exact holds this copy.
            let table = Table::new(table.bytes());
            let session = Session::new(library.clone());
            let arguments = vec![Value::Number(0.0)];
            let (_, sum) = session.ask_with("sum", arguments, vec![table]);
            while session.get("reading", vec![]) != Ok(Value::Bool(true)) {
                assert!(waits(&sum), "{language}");
            }
            session.carrier.close();
            assert!(matches!(value(&sum), Err(Failure::Unavailable(_))));
        }
    });
}

#[test]
fn a_thread_answers_from_a_kept_table() {
    let (table, best) = orders(4_096);
    each(|_, library| {
        let session = Session::new(library);
        let (_, sum) = session.ask_with("sum", vec![Value::Number(20.0)], vec![table.clone()]);
        assert_eq!(value(&sum), Ok(Value::Number(best.total)));
        session.carrier.close();
    });
}

#[test]
fn two_sessions_share_no_state() {
    each(|_, library| {
        let sessions = [Session::new(library.clone()), Session::new(library)];
        let one = sessions[0].ask("addNote", vec![Value::str("one")]);
        let two = sessions[1].ask("addNote", vec![Value::str("two")]);
        let tokens = [sessions[0].sent().0, sessions[1].sent().0];
        for round in 1..=50 {
            for session in &sessions {
                assert_eq!(session.get("count", vec![]), Ok(count(round, false)));
            }
        }
        assert!(sessions[0].get("crash", vec![]).is_err());
        sessions[1].replies.give(tokens[1], ok(201, "two"));
        assert_eq!(value(&two), Ok(note(201, "two")));
        assert!(matches!(value(&one), Err(Failure::Unknown(_))));
        assert_eq!(sessions[0].get("count", vec![]), Ok(count(1, true)));
        assert_eq!(sessions[1].get("count", vec![]), Ok(count(51, false)));
    });
}

#[test]
fn an_app_closes_its_own_library() {
    each(|_, library| {
        let session = Session::new(library);
        assert_eq!(session.get("count", vec![]), Ok(count(1, false)));
        let added = session.ask("addNote", vec![Value::str("Milk")]);
        let (token, _) = session.sent();
        assert_eq!(session.get("signOut", vec![]), Ok(Value::Unit));
        assert!(matches!(value(&added), Err(Failure::Unknown(_))));
        assert_eq!(session.get("count", vec![]), Ok(count(1, false)));
        assert_eq!(session.stopped(), token);

        // A write of the batch that closes the library is not sent.
        let open = session.block();
        let added = session.ask("addNote", vec![Value::str("Eggs")]);
        let out = session.ask("signOut", vec![]);
        drop(open);
        assert_eq!(value(&out), Ok(Value::Unit));
        assert!(matches!(value(&added), Err(Failure::Unavailable(_))));
        session.carrier.close();
        assert!(session.heard.try_recv().is_err());
    });
}

#[test]
fn a_dropped_call_gets_no_answer_and_stops_its_request() {
    each(|_, library| {
        let session = Session::new(library);
        let (id, read) = session.ask_with("readNotes", vec![], vec![]);
        let (token, _) = session.sent();
        session.carrier.drop_call(id);
        assert_eq!(session.stopped(), token);
        session.replies.give(token, ok(200, "[]"));
        assert_eq!(session.get("count", vec![]), Ok(count(1, false)));
        assert!(read.recv().is_err(), "its answer was dropped, not called");

        // The reply and the drop come in one batch, and the library answers before it sees the drop.
        let (id, read) = session.ask_with("readNotes", vec![], vec![]);
        let (token, _) = session.sent();
        let open = session.block();
        session.replies.give(token, ok(200, "[]"));
        session.carrier.drop_call(id);
        drop(open);
        assert!(read.recv().is_err());
        assert_eq!(session.get("count", vec![]), Ok(count(3, false)));
        session.carrier.close();
    });
}

#[test]
fn a_call_runs_two_hundred_concurrent_requests_with_timeout_and_returns_all_replies() {
    each(|language, library| {
        let session = Session::new(library);
        let fan = session.ask("fanOut", vec![Value::Number(200.0)]);
        let mut tokens = Vec::with_capacity(200);
        for _ in 0..200 {
            let (token, request) = session.sent();
            assert_eq!(request.method, "GET", "{language}");
            assert_eq!(
                request.timeout,
                exact_library_carrier::Timeout::LimitMs(2500),
                "{language}"
            );
            tokens.push(token);
        }
        for token in tokens {
            session.replies.give(token, ok(200, "ok"));
        }
        assert_eq!(value(&fan), Ok(Value::Number(200.0)), "{language}");
        session.carrier.close();
    });
}

#[test]
fn spawned_session_work_outlives_caller_cancellation_and_stops_on_close() {
    each(|language, library| {
        let session = Session::new(library);
        let (call_id, fg_answer) = session.ask_with("spawnWork", vec![], vec![]);
        let mut fg_token = None;
        let mut bg_token = None;
        for _ in 0..2 {
            let (token, request) = session.sent();
            if request.url.ends_with("/bg") {
                assert_eq!(
                    request.timeout,
                    exact_library_carrier::Timeout::None,
                    "{language}"
                );
                bg_token = Some(token);
            } else if request.url.ends_with("/fg") {
                assert_eq!(
                    request.timeout,
                    exact_library_carrier::Timeout::Idle,
                    "{language}"
                );
                fg_token = Some(token);
            } else {
                panic!("{language} unexpected request url: {}", request.url);
            }
        }
        let fg_token = fg_token.expect("foreground token");
        let bg_token = bg_token.expect("background token");

        // Dropping the calling source stops /fg, NOT the session-owned /bg request.
        session.carrier.drop_call(call_id);
        assert_eq!(session.stopped(), fg_token, "{language}");
        assert!(fg_answer.recv().is_err(), "{language}");
        assert!(
            session
                .heard
                .recv_timeout(Duration::from_millis(50))
                .is_err(),
            "{language}: spawned session request was stopped when caller dropped"
        );

        // Closing the opening stops the spawned session request.
        assert_eq!(
            session.get("signOut", vec![]),
            Ok(Value::Unit),
            "{language}"
        );
        assert_eq!(session.stopped(), bg_token, "{language}");
        session.carrier.close();
    });
}

#[test]
fn a_library_hands_over_a_table_and_passes_one_through() {
    let over_16_mib = 17usize << 20;
    let payload: Vec<u8> = (0..over_16_mib).map(|i| (i % 251) as u8).collect();
    let shared_input = Table::new(&payload);
    each(|language, library| {
        let session = Session::new(library);

        // 1. Hand over a small table and a > 16 MiB table without a copy.
        for size in [4_096usize, over_16_mib] {
            let received =
                table_answer(&session.ask("makeTable", vec![Value::Number(size as f64)]))
                    .unwrap_or_else(|e| panic!("{language} makeTable({size}) failed: {e:?}"));
            assert_eq!(received.bytes().len(), size, "{language}");
            assert_eq!(received.bytes()[0], 0, "{language}");
            assert_eq!(
                received.bytes()[size - 1],
                ((size - 1) % 251) as u8,
                "{language}"
            );
            assert_eq!(
                received.bytes()[size / 2],
                ((size / 2) % 251) as u8,
                "{language}"
            );
        }

        // 2. Pass an incoming > 16 MiB table back in the same turn with zero copy.
        let input_ptr = shared_input.bytes().as_ptr() as usize;
        let (_, echoed_now) = session.ask_with(
            "echoTable",
            vec![Value::Number(0.0)],
            vec![shared_input.clone()],
        );
        let echoed_now = table_answer(&echoed_now)
            .unwrap_or_else(|e| panic!("{language} echoTable(0) failed: {e:?}"));
        assert_eq!(echoed_now.bytes().len(), over_16_mib, "{language}");
        assert_eq!(
            echoed_now.bytes().as_ptr() as usize,
            input_ptr,
            "{language} echoTable(0) copied instead of passing through"
        );

        // 3. Keep an incoming > 16 MiB table across an HTTP turn and return it with zero copy.
        let (_, echoed_later) = session.ask_with(
            "echoTable",
            vec![Value::Number(1.0)],
            vec![shared_input.clone()],
        );
        let (token, _) = session.sent();
        session.replies.give(token, ok(200, "ok"));
        let echoed_later = table_answer(&echoed_later)
            .unwrap_or_else(|e| panic!("{language} echoTable(1) failed: {e:?}"));
        assert_eq!(echoed_later.bytes().len(), over_16_mib, "{language}");
        assert_eq!(
            echoed_later.bytes().as_ptr() as usize,
            input_ptr,
            "{language} echoTable(1) copied instead of passing through"
        );

        // 4. A handed-over table stays valid after `close()` and can be dropped from another thread.
        let kept_past_close =
            table_answer(&session.ask("makeTable", vec![Value::Number(65_536.0)])).unwrap();
        session.carrier.close();
        let checked = std::thread::spawn(move || {
            let b = kept_past_close.bytes();
            let ok = b.len() == 65_536 && b[0] == 0 && b[65_535] == (65_535 % 251) as u8;
            drop(kept_past_close);
            ok
        })
        .join()
        .unwrap();
        assert!(checked, "{language}");
    });
}
