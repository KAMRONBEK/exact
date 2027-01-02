//! Step 5b wasm32 fixture exercising streaming HTTP replies (>16 MiB), slow-reader chunking,
//! streaming request bodies, OPFS file upload/download, method-override write safety, picked
//! uploads, background download refusal, and browser WebSockets through `exact_app`.

use exact_app::__private::{library, Answer, Answering, App, RawTable as Table, Value};
use exact_app::{abi, files, http, socket, Error};
use std::{rc::Rc, sync::OnceLock};

#[derive(Default)]
struct NetApp;

fn str_arg(args: &[Value], i: usize) -> Result<String, Error> {
    match args.get(i) {
        Some(Value::Text(s)) => Ok(s.clone()),
        _ => Err(Error::code("E_ARGUMENTS", "expected string argument")),
    }
}

impl App for NetApp {
    fn call(self: Rc<Self>, source: &str, args: Vec<Value>, _tables: Vec<Table>) -> Answering {
        let source = source.to_owned();
        Box::pin(async move {
            match source.as_str() {
                "bigStream" => {
                    let url = str_arg(&args, 0)?;
                    let mut reply = http::get(&url).open().await?;
                    let mut total = 0usize;
                    let mut chunks = 0usize;
                    while let Some(part) = reply.chunk().await? {
                        total += part.len();
                        chunks += 1;
                    }
                    if chunks < 2 {
                        return Err(Error::code(
                            "E_TEST",
                            format!("expected multi-chunk stream, got {chunks}"),
                        ));
                    }
                    Ok(Answer::Value(Value::Number(total as f64)))
                }
                "bigSend" => {
                    let url = str_arg(&args, 0)?;
                    let reply = http::get(&url).send().await?;
                    Ok(Answer::Value(Value::Number(reply.body.len() as f64)))
                }
                "streamUpload" => {
                    let url = str_arg(&args, 0)?;
                    let (tx, body) = http::body_channel();
                    let req = http::post(&url).body_stream(body);
                    let fut = req.open();
                    exact_app::spawn(async move {
                        let _ = tx.send(b"hello ".to_vec()).await;
                        let _ = tx.send(b"web-stream".to_vec()).await;
                        tx.close();
                    });
                    let mut reply = fut.await?;
                    Ok(Answer::Value(Value::Text(reply.text().await?)))
                }
                "fileRoundtrip" => {
                    let up_url = str_arg(&args, 0)?;
                    let range_url = str_arg(&args, 1)?;
                    let down_url = str_arg(&args, 2)?;
                    let data: Vec<u8> = (0..100_000).map(|i| (i % 251) as u8).collect();
                    files::private::write("payload.bin", &data).await?;
                    let r1 = http::put(&up_url).body_file("payload.bin").send().await?;
                    let r2 = http::put(&range_url)
                        .body_file_range("payload.bin", 1000, 4000)
                        .send()
                        .await?;
                    let saved = http::get(&down_url).save_to_file("saved.bin").await?;
                    let read_back = files::private::read("saved.bin").await?.unwrap_or_default();
                    if read_back != data {
                        return Err(Error::code("E_TEST", "downloaded file bytes mismatch"));
                    }
                    Ok(Answer::Value(Value::Text(format!(
                        "{}|{}|{}",
                        String::from_utf8_lossy(&r1.body),
                        String::from_utf8_lossy(&r2.body),
                        saved.bytes_written
                    ))))
                }
                "overrideGet" => {
                    let url = str_arg(&args, 0)?;
                    let ov = str_arg(&args, 1)?;
                    let reply = http::get(&url)
                        .header("X-HTTP-Method-Override", &ov)
                        .send()
                        .await?;
                    Ok(Answer::Value(Value::Text(format!(
                        "{}:{}",
                        reply.status,
                        String::from_utf8_lossy(&reply.body)
                    ))))
                }
                "overrideThenCrash" => {
                    let url = str_arg(&args, 0)?;
                    let _reply = http::get(&url)
                        .header("X-HTTP-Method-Override", "POST")
                        .send()
                        .await?;
                    panic!("crash after method-override write");
                }
                "uploadThenCrash" => {
                    let url = str_arg(&args, 0)?;
                    let path = str_arg(&args, 1)?;
                    http::background_upload(url, path).start().await?;
                    panic!("crash after upload");
                }
                "tryBgTransfer" => {
                    let url = str_arg(&args, 0)?;
                    let info = http::background_download(&url, "bg.bin").start().await?;
                    Ok(Answer::Value(Value::Text(info.id)))
                }
                "wsRoundtrip" => {
                    let url = str_arg(&args, 0)?;
                    let mut ws = socket::connect(&url)
                        .protocol("chat.v2")
                        .protocol("chat.v1")
                        .await?;
                    let proto = ws.protocol().to_owned();
                    ws.send_text("hello ws").await?;
                    let m1 = match ws.recv().await? {
                        Some(socket::Message::Text(t)) => t,
                        other => {
                            return Err(Error::code(
                                "E_TEST",
                                format!("expected text, got {other:?}"),
                            ))
                        }
                    };
                    ws.send_binary(vec![1, 2, 3, 4]).await?;
                    let m2 = match ws.recv().await? {
                        Some(socket::Message::Binary(b)) => b,
                        other => {
                            return Err(Error::code(
                                "E_TEST",
                                format!("expected binary, got {other:?}"),
                            ))
                        }
                    };
                    ws.close(4001, "bye-web").await?;
                    let close = ws
                        .close_info()
                        .map(|c| format!("{}:{}", c.code, c.reason))
                        .unwrap_or_default();
                    Ok(Answer::Value(Value::Text(format!(
                        "{proto}|{m1}|{:?}|{close}",
                        m2
                    ))))
                }
                "wsWithHeader" => {
                    let url = str_arg(&args, 0)?;
                    let _ws = socket::connect(&url)
                        .header("Authorization", "Bearer x")
                        .await?;
                    Ok(Answer::Value(Value::Text("unexpected".into())))
                }
                "wsPing" => {
                    let url = str_arg(&args, 0)?;
                    let mut ws = socket::connect(&url).await?;
                    ws.ping(b"hi".to_vec()).await?;
                    ws.flush().await?;
                    Ok(Answer::Value(Value::Text("unexpected".into())))
                }
                "wsFiftySlow" => {
                    let url = str_arg(&args, 0)?;
                    let ws = socket::connect(&url).await?;
                    let mut got = Vec::new();
                    while let Some(msg) = ws.recv().await? {
                        if let socket::Message::Text(t) = msg {
                            got.push(t);
                        }
                        exact_app::sleep(std::time::Duration::from_millis(20)).await;
                    }
                    let code = ws.close_info().map(|c| c.code).unwrap_or(0);
                    let ok_order = got.len() == 50
                        && got.iter().enumerate().all(|(i, s)| s == &format!("m-{i}"));
                    Ok(Answer::Value(Value::Text(format!(
                        "{}:{}:{code}",
                        got.len(),
                        ok_order
                    ))))
                }
                "saveFile404" => {
                    let url = str_arg(&args, 0)?;
                    files::private::write("keep.bin", b"original").await?;
                    let rep = http::get(&url).save_to_file("keep.bin").await?;
                    let after = files::private::read("keep.bin").await?.unwrap_or_default();
                    Ok(Answer::Value(Value::Text(format!(
                        "{}:{}:{}",
                        rep.status,
                        rep.bytes_written,
                        String::from_utf8_lossy(&after)
                    ))))
                }
                "progressCheck" => {
                    let url = str_arg(&args, 0)?;
                    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::<(bool, u64)>::new()));
                    let seen_c = seen.clone();
                    let rep = http::get(&url)
                        .on_progress(move |p| seen_c.borrow_mut().push((p.upload, p.bytes_done)))
                        .save_to_file("prog.bin")
                        .await?;
                    let events = seen.borrow();
                    let max_dl = events
                        .iter()
                        .filter(|(u, _)| !*u)
                        .map(|(_, n)| *n)
                        .max()
                        .unwrap_or(0);
                    Ok(Answer::Value(Value::Text(format!(
                        "{}:{}:{}",
                        rep.bytes_written,
                        events.len(),
                        max_dl
                    ))))
                }
                "errorKinds" => {
                    let denied_url = str_arg(&args, 0)?;
                    let slow_url = str_arg(&args, 1)?;
                    let k_denied = match http::get(&denied_url).send().await {
                        Err(e) => format!("{:?}", e.kind()),
                        Ok(_) => "ok".into(),
                    };
                    let k_timeout = match http::get(&slow_url)
                        .timeout(std::time::Duration::from_millis(50))
                        .send()
                        .await
                    {
                        Err(e) => format!("{:?}", e.kind()),
                        Ok(_) => "ok".into(),
                    };
                    Ok(Answer::Value(Value::Text(format!(
                        "{k_denied}|{k_timeout}"
                    ))))
                }
                "badRange" => {
                    let url = str_arg(&args, 0)?;
                    files::private::write("tiny.bin", b"abc").await?;
                    let res = http::put(&url)
                        .body_file_range("tiny.bin", 10, 5)
                        .send()
                        .await;
                    let label = match res {
                        Err(e) => format!("err:{:?}", e.kind()),
                        Ok(r) => format!("ok:{}", r.status),
                    };
                    Ok(Answer::Value(Value::Text(label)))
                }
                _ => Err(Error::code("E_ARGUMENTS", source)),
            }
        })
    }
}

fn net_library() -> *const abi::Library {
    static LIBRARY: OnceLock<abi::Library> = OnceLock::new();
    LIBRARY.get_or_init(|| {
        let mut exports = Vec::new();
        Value::List(Vec::new()).encode(&mut exports);
        library::<NetApp>(exports.leak(), &[])
    })
}

exact_app::export_wasm!(NetApp, net_library);
