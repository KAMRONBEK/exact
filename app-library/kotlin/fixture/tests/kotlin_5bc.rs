//! Protocol and runtime tests for Kotlin 5b (WebSockets, streaming HTTP, uploads, transfers)
//! and 5c (device packages, Platform.mainThread cancellation, streams + backpressure +
//! sendBlocking deadlock guard + zero-copy Bytes, and refresh) (LLP 1279 steps 5b, 5c).
#![cfg(exact_kotlin_jvm)]

use exact_library_abi as abi;
use exact_library_carrier::{
    Carrier, HttpBodySpec, HttpResponseSpec, HttpStreamEvent, Library, PackageEvent, PackageReply,
    Replies, Request, ServiceOp, ServiceReply, Services, StreamEvent, StreamKind, StreamSample,
    Table, Token, TransferEventWire, TransferReply, WsEventWire,
};
use exact_library_kotlin_fixture::{
    ensure_jvm, exact_library_careless_kotlin, kotlin_careless_take_read_at_close,
};
use exact_plan::Value;
use std::{
    sync::{
        mpsc::{channel, Receiver, Sender},
        Arc,
    },
    time::Duration,
};

const LONG: Duration = Duration::from_secs(10);

struct Harness {
    ops: Sender<ServiceOp>,
}

impl Services for Harness {
    fn send(&mut self, _: Token, _: Request) {}
    fn stop(&mut self, _: Token) {}
    fn close_opening(&mut self, _: u64) {}
    fn clock(&mut self) -> Option<exact_library_carrier::ClockSample> {
        None
    }
    fn service(&mut self, op: ServiceOp) {
        let _ = self.ops.send(op);
    }
}

fn start_harness() -> (Carrier, Replies, Receiver<ServiceOp>, Receiver<Vec<String>>) {
    ensure_jvm();
    let library =
        unsafe { Library::new(exact_library_careless_kotlin(&abi::Platform::NONE)) }.unwrap();
    let (op_tx, op_rx) = channel();
    let (rep_tx, rep_rx) = channel();
    let (ref_tx, ref_rx) = channel();
    let carrier = Carrier::start_with_hooks(
        library,
        move |replies| {
            rep_tx.send(replies).unwrap();
            Harness { ops: op_tx }
        },
        None,
        Some(Arc::new(move |names| {
            let _ = ref_tx.send(names);
        })),
    );
    let replies = rep_rx.recv().unwrap();
    (carrier, replies, op_rx, ref_rx)
}

#[test]
fn kotlin_5b_websocket_http_stream_upload_file_and_transfer() {
    let (carrier, replies, ops, _) = start_harness();

    // 1. WebSocket connect, split send/recv with credit pacing, close handshake.
    let (tx, rx) = channel();
    carrier.ask(
        "5bc ws roundtrip",
        Value::list(vec![]).to_bytes(),
        vec![],
        move |ans| {
            let _ = tx.send(ans);
        },
    );
    let ServiceOp::WsConnect {
        opening,
        socket,
        req,
        ..
    } = ops.recv_timeout(LONG).unwrap()
    else {
        panic!("expected WsConnect");
    };
    assert_eq!(req.url, "wss://chat.test/live");
    assert_eq!(req.protocols, vec!["chat.v1".to_owned()]);
    assert!(req
        .headers
        .iter()
        .any(|(k, v)| k == "X-Client" && v == "kotlin"));
    replies.push_ws(
        opening,
        socket,
        WsEventWire::Opened {
            protocol: "chat.v1".into(),
            headers: vec![("X-Server".into(), "ok".into())],
        },
    );
    let mut seqs = Vec::new();
    let mut read_granted = 0u32;
    for _ in 0..3 {
        match ops.recv_timeout(LONG).unwrap() {
            ServiceOp::WsSend {
                seq, kind, payload, ..
            } => {
                if kind == abi::ws_kind::TEXT {
                    assert_eq!(payload.as_ref().unwrap().bytes(), b"hi-ws");
                } else {
                    assert_eq!(kind, abi::ws_kind::BINARY);
                    assert_eq!(payload.as_ref().unwrap().bytes(), &[1, 2, 3]);
                }
                seqs.push(seq);
                replies.push_ws(
                    opening,
                    socket,
                    WsEventWire::Sent {
                        seq,
                        ok: true,
                        reason: String::new(),
                    },
                );
            }
            ServiceOp::WsRead { credits, .. } => {
                assert_eq!(credits, None);
                read_granted += 1;
            }
            _ => panic!("unexpected ws op"),
        }
    }
    assert_eq!(seqs.len(), 2);
    assert_eq!(read_granted, 1);
    replies.push_ws(
        opening,
        socket,
        WsEventWire::Message {
            kind: 0,
            payload: Some(Table::new(b"\x01\x02\0\0\0m1\x01\x02\0\0\0m2")),
        },
    );
    let ServiceOp::WsClose { code, reason, .. } = ops.recv_timeout(LONG).unwrap() else {
        panic!("expected WsClose");
    };
    assert_eq!((code, reason.as_str()), (4001, "bye"));
    replies.push_ws(
        opening,
        socket,
        WsEventWire::Closed {
            code: 4001,
            reason: "bye".into(),
            clean: true,
        },
    );
    let ws_ans = rx.recv_timeout(LONG).unwrap().unwrap();
    assert_eq!(
        Value::from_bytes(ws_ans.bytes()).unwrap().as_str(),
        Some("chat.v1:ok:m1,m2:4001:bye")
    );

    // 2. Streaming HTTP upload + progress + streaming reply chunks.
    let (tx, rx) = channel();
    carrier.ask(
        "5bc http stream upload",
        Value::list(vec![]).to_bytes(),
        vec![],
        move |ans| {
            let _ = tx.send(ans);
        },
    );
    let ServiceOp::HttpOpen { token, req } = ops.recv_timeout(LONG).unwrap() else {
        panic!("expected HttpOpen");
    };
    assert!(matches!(req.body, HttpBodySpec::Stream { length: None }));
    assert!(req.report_progress);
    replies.push_http(token, HttpStreamEvent::BodyWant { max_bytes: 1024 });
    let mut uploaded = Vec::new();
    loop {
        let ServiceOp::HttpBodyChunk { bytes, eof, .. } = ops.recv_timeout(LONG).unwrap() else {
            panic!("expected HttpBodyChunk");
        };
        if let Some(c) = bytes {
            uploaded.extend_from_slice(c.bytes());
        }
        if eof {
            break;
        }
    }
    assert_eq!(uploaded, b"part1-part2");
    replies.push_http(
        token,
        HttpStreamEvent::Progress {
            upload: true,
            bytes_done: 11,
            bytes_total: Some(11),
        },
    );
    replies.push_http(
        token,
        HttpStreamEvent::Head {
            status: 200,
            headers: vec![("X-Mode".into(), "stream".into())],
        },
    );
    replies.push_http(
        token,
        HttpStreamEvent::Chunk {
            bytes: Some(Table::new(b"AA")),
            done: false,
        },
    );
    let ServiceOp::HttpRead { .. } = ops.recv_timeout(LONG).unwrap() else {
        panic!("expected HttpRead demand");
    };
    replies.push_http(
        token,
        HttpStreamEvent::Chunk {
            bytes: Some(Table::new(b"BB")),
            done: true,
        },
    );
    let up_ans = rx.recv_timeout(LONG).unwrap().unwrap();
    assert_eq!(
        Value::from_bytes(up_ans.bytes()).unwrap().as_str(),
        Some("200:stream:AABB:1")
    );

    // 3. saveToFile response.
    let (tx, rx) = channel();
    carrier.ask(
        "5bc http save file",
        Value::list(vec![]).to_bytes(),
        vec![],
        move |ans| {
            let _ = tx.send(ans);
        },
    );
    let ServiceOp::HttpOpen { token, req } = ops.recv_timeout(LONG).unwrap() else {
        panic!("expected HttpOpen for saveToFile");
    };
    assert!(matches!(req.response, HttpResponseSpec::File { ref path } if path == "out.bin"));
    replies.push_http(
        token,
        HttpStreamEvent::Head {
            status: 200,
            headers: vec![],
        },
    );
    replies.push_http(
        token,
        HttpStreamEvent::FileDone {
            bytes_written: 4096,
        },
    );
    let file_ans = rx.recv_timeout(LONG).unwrap().unwrap();
    assert_eq!(
        Value::from_bytes(file_ans.bytes()).unwrap().as_str(),
        Some("200:4096")
    );

    // 4. Background transfer + TransferEvents.
    let (tx, rx) = channel();
    carrier.ask(
        "5bc transfer",
        Value::list(vec![]).to_bytes(),
        vec![],
        move |ans| {
            let _ = tx.send(ans);
        },
    );
    let ServiceOp::Transfer { token, req } = ops.recv_timeout(LONG).unwrap() else {
        panic!("expected Transfer op");
    };
    assert_eq!(req.action, abi::transfer_action::START_DOWNLOAD);
    assert_eq!(req.transfer_id, "t-1");
    assert_eq!(
        Value::from_bytes(&req.extra).unwrap(),
        Value::list(vec![
            Value::str("GET"),
            Value::str("https://api.test/f"),
            Value::list(vec![]),
            Value::str("f.bin"),
            Value::Option(None),
        ])
    );
    let info_val = Value::list(vec![
        Value::str("t-1"),
        Value::str("download"),
        Value::str("https://api.test/f"),
        Value::str("f.bin"),
        Value::str("running"),
        Value::Number(0.0),
        Value::Option(None),
        Value::Option(None),
        Value::Option(None),
        Value::list(vec![]),
        Value::Option(None),
    ])
    .to_bytes();
    replies.give_service(
        token,
        ServiceReply::Transfer(Ok(TransferReply { value: info_val })),
    );
    replies.push_transfer_event(
        Some(token.opening()),
        TransferEventWire {
            transfer_id: "t-1".into(),
            kind: abi::transfer_event::COMPLETED,
            bytes_done: 128,
            bytes_total: Some(128),
            status: Some(201),
            error: None,
            response_headers: vec![],
            response_body_b64: None,
        },
    );
    let tx_ans = rx.recv_timeout(LONG).unwrap().unwrap();
    assert_eq!(
        Value::from_bytes(tx_ans.bytes()).unwrap().as_str(),
        Some("t-1:201")
    );

    carrier.close();
}

#[test]
fn kotlin_5c_packages_platform_cancel_streams_and_refresh() {
    let (carrier, replies, ops, refreshes) = start_harness();

    // 1. Packages.call + Packages.subscribe + unsubscribe on close.
    let (tx, rx) = channel();
    carrier.ask(
        "5bc packages",
        Value::list(vec![]).to_bytes(),
        vec![],
        move |ans| {
            let _ = tx.send(ans);
        },
    );
    let ServiceOp::PackageCall { token, req } = ops.recv_timeout(LONG).unwrap() else {
        panic!("expected PackageCall");
    };
    assert_eq!(req.package, "@exact/device");
    assert_eq!(req.operation, "getInfo");
    replies.give_service(
        token,
        ServiceReply::Package(Ok(PackageReply {
            value: Value::str("android-15").to_bytes(),
            views: vec![Table::new(b"v0")],
        })),
    );
    let ServiceOp::PackageSubscribe {
        opening,
        sub_id,
        req,
        ..
    } = ops.recv_timeout(LONG).unwrap()
    else {
        panic!("expected PackageSubscribe");
    };
    assert_eq!(req.event, "network");
    replies.push_package_event(
        opening,
        PackageEvent {
            sub_id,
            kind: abi::pkg_event::ITEM,
            payload: Value::str("wifi").to_bytes(),
            views: vec![],
            error: None,
        },
    );
    let pkg_ans = rx.recv_timeout(LONG).unwrap().unwrap();
    assert_eq!(
        Value::from_bytes(pkg_ans.bytes()).unwrap().as_str(),
        Some("android-15:1:wifi")
    );
    let ServiceOp::PackageUnsubscribe { sub_id: unsub, .. } = ops.recv_timeout(LONG).unwrap()
    else {
        panic!("expected PackageUnsubscribe");
    };
    assert_eq!(unsub, sub_id);

    // 2. Platform.mainThread cancellation prevents the closure from running.
    let _ = unsafe { kotlin_careless_take_read_at_close() };
    let (tx, _rx) = channel();
    let call_id = carrier.ask(
        "5bc platform cancel",
        Value::list(vec![]).to_bytes(),
        vec![],
        move |ans| {
            let _ = tx.send(ans);
        },
    );
    let ServiceOp::PlatformMain { token, closure } = ops.recv_timeout(LONG).unwrap() else {
        panic!("expected PlatformMain");
    };
    carrier.drop_call(call_id);
    // Fence on the turn thread so `drop_call` is processed before host runs closure.
    let (ping_tx, ping_rx) = channel();
    carrier.ask(
        "5bc ping",
        Value::list(vec![]).to_bytes(),
        vec![],
        move |ans| {
            let _ = ping_tx.send(ans);
        },
    );
    assert_eq!(
        Value::from_bytes(ping_rx.recv_timeout(LONG).unwrap().unwrap().bytes())
            .unwrap()
            .as_str(),
        Some("pong")
    );
    let handles = abi::PlatformHandles::empty(abi::platform_kind::ANDROID);
    closure.run_with(&handles);
    replies.give_service(token, ServiceReply::PlatformMain(Ok(())));
    assert_eq!(
        unsafe { kotlin_careless_take_read_at_close() },
        -1,
        "cancelled Platform.mainThread closure must NOT run"
    );

    // 3. EveryStream backpressure + sendBlocking deadlock guard + background sendBlocking.
    let (ev_tx, ev_rx) = channel();
    let (ans_tx, _ans_rx) = channel();
    let stream_call = carrier.ask_streaming(
        "5bc stream every",
        Value::list(vec![]).to_bytes(),
        vec![],
        move |ans| {
            let _ = ans_tx.send(ans);
        },
        move |ev| {
            let _ = ev_tx.send(ev);
        },
    );
    assert!(matches!(
        ev_rx.recv_timeout(LONG).unwrap(),
        StreamEvent::Opened {
            kind: StreamKind::Every { capacity: 2 },
        }
    ));
    let mut vals = Vec::new();
    for _ in 0..2 {
        let StreamEvent::Sample(StreamSample::Bytes(bytes)) = ev_rx.recv_timeout(LONG).unwrap()
        else {
            panic!("expected Bytes value sample");
        };
        vals.push(Value::from_bytes(&bytes).unwrap());
    }
    assert_eq!(vals, vec![Value::Number(1.0), Value::Number(2.0)]);
    carrier.grant_stream_demand(stream_call, 1);
    let StreamEvent::Sample(StreamSample::Bytes(bytes)) = ev_rx.recv_timeout(LONG).unwrap() else {
        panic!("expected 3rd Value sample after demand");
    };
    assert_eq!(Value::from_bytes(&bytes).unwrap(), Value::Number(3.0));
    assert!(matches!(
        ev_rx.recv_timeout(LONG).unwrap(),
        StreamEvent::Ended
    ));

    // 4. Latest-value Stream<Bytes> zero-copy view.
    let (ev_tx, ev_rx) = channel();
    let (ans_tx, _ans_rx) = channel();
    carrier.ask_streaming(
        "5bc stream bytes",
        Value::list(vec![]).to_bytes(),
        vec![],
        move |ans| {
            let _ = ans_tx.send(ans);
        },
        move |ev| {
            let _ = ev_tx.send(ev);
        },
    );
    assert!(matches!(
        ev_rx.recv_timeout(LONG).unwrap(),
        StreamEvent::Opened {
            kind: StreamKind::Latest,
        }
    ));
    let StreamEvent::Sample(StreamSample::RawBytes(table)) = ev_rx.recv_timeout(LONG).unwrap()
    else {
        panic!("expected RawBytes sample for Stream<Bytes>");
    };
    assert_eq!(table.bytes(), b"zero-copy-bytes");
    assert!(matches!(
        ev_rx.recv_timeout(LONG).unwrap(),
        StreamEvent::Ended
    ));

    // 5. Refresher from background OS thread emits EXACT_REFRESH.
    let (tx, rx) = channel();
    carrier.ask(
        "5bc refresh",
        Value::list(vec![]).to_bytes(),
        vec![],
        move |ans| {
            let _ = tx.send(ans);
        },
    );
    let ref_ans = rx.recv_timeout(LONG).unwrap().unwrap();
    assert_eq!(
        Value::from_bytes(ref_ans.bytes()).unwrap().as_str(),
        Some("refreshed")
    );
    let mut heard: Vec<String> = Vec::new();
    while !heard.iter().any(|s| s == "notes")
        || !heard.iter().any(|s| s == "a")
        || !heard.iter().any(|s| s == "b")
    {
        heard.extend(
            refreshes
                .recv_timeout(LONG)
                .expect("expected refresh batch"),
        );
    }
    assert!(heard.iter().any(|s| s == "notes"));
    assert!(heard.iter().any(|s| s == "a"));
    assert!(heard.iter().any(|s| s == "b"));

    carrier.close();
}
