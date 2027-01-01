//! Small reusable HTTP/1.1 + RFC 6455 WebSocket server for the Rust chat acceptance app
//! (LLP 1279 step 5). Supports seeded 100,000-message archives, idempotent message posts,
//! client-id reconciliation, multi-part and whole picture uploads/downloads, live typing and
//! presence frames, and controllable hold, drop, and repeat faults.

use exact_service_sockets::rfc6455::accept_key;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{SystemTime, UNIX_EPOCH};

const SEG_MAGIC: &[u8; 4] = b"EXCH";
const SEG_VERSION: u32 = 1;

#[derive(Clone, Debug)]
pub struct ServerMessage {
    pub seq: u64,
    pub sent_at: u64,
    pub author: String,
    pub body: String,
    pub client_id: String,
    pub picture_url: String,
}

#[derive(Default)]
pub struct Faults {
    /// Hold the next `hold_posts` POST /messages requests until `release_held()` is called.
    pub hold_posts: usize,
    /// Drop the TCP connection BEFORE reading/committing the next `drop_before_commit` POSTs.
    pub drop_before_commit: usize,
    /// Commit the message on the server, then drop the TCP connection BEFORE replying.
    pub drop_after_commit: usize,
    /// Drop the next `drop_ws` accepted WebSocket connections right after sending one frame.
    pub drop_ws: usize,
    /// Repeat every broadcast WebSocket message `repeat_ws_messages` extra times.
    pub repeat_ws_messages: usize,
}

struct Inner {
    messages: Vec<ServerMessage>,
    by_client: HashMap<String, usize>,
    post_counts: HashMap<String, usize>,
    pictures: HashMap<String, Vec<u8>>,
    upload_parts: HashMap<String, HashMap<usize, Vec<u8>>>,

    ws_clients: Vec<TcpStream>,
    faults: Faults,

    release_gen: u64,
    next_seq: u64,
}

pub struct ChatTestServer {
    addr: String,
    stop: Arc<AtomicBool>,
    inner: Arc<(Mutex<Inner>, Condvar)>,
    accept_thread: Option<JoinHandle<()>>,
}

impl ChatTestServer {
    pub fn start(bind: &str, seed_count: usize) -> std::io::Result<Self> {
        let listener = TcpListener::bind(bind)?;
        let addr = listener.local_addr()?.to_string();

        let mut messages = Vec::with_capacity(seed_count);
        for i in 1..=seed_count {
            let author = if i % 2 == 0 { "alice" } else { "bob" };
            let body = if i == 42_000 {
                "Needle in the middle of 100k messages: cobalt-harbor-42000".to_owned()
            } else if i == seed_count {
                format!("Newest seeded message #{i} ready on first frame")
            } else {
                format!("Seeded chat message #{i} from {author} in room general")
            };
            messages.push(ServerMessage {
                seq: i as u64,
                sent_at: 1_700_000_000_000 + (i as u64) * 1000,
                author: author.to_owned(),
                body,
                client_id: String::new(),
                picture_url: String::new(),
            });
        }
        let mut pictures = HashMap::new();
        pictures.insert(
            "welcome.png".into(),
            include_bytes!("../../../../apps/duo-lab/assets/alpine-water.png").to_vec(),
        );

        let inner = Arc::new((
            Mutex::new(Inner {
                messages,
                by_client: HashMap::new(),
                post_counts: HashMap::new(),
                pictures,
                upload_parts: HashMap::new(),

                ws_clients: Vec::new(),
                faults: Faults::default(),

                release_gen: 0,
                next_seq: seed_count as u64 + 1,
            }),
            Condvar::new(),
        ));
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = stop.clone();
        let inner_bg = inner.clone();

        let accept_thread = thread::Builder::new()
            .name("chat-test-server".into())
            .spawn(move || {
                while !stop_bg.load(Ordering::Acquire) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            if stop_bg.load(Ordering::Acquire) {
                                break;
                            }
                            let _ = stream.set_nonblocking(false);
                            let _ = stream.set_nodelay(true);
                            let state = inner_bg.clone();
                            let stop_c = stop_bg.clone();
                            let _ = thread::spawn(move || handle_conn(stream, state, stop_c));
                        }
                        Err(_) => break,
                    }
                }
            })?;

        Ok(Self {
            addr,
            stop,
            inner,
            accept_thread: Some(accept_thread),
        })
    }

    pub fn http_url(&self) -> String {
        format!("http://{}", self.addr)
    }

    pub fn with_faults(&self, f: impl FnOnce(&mut Faults)) {
        let mut g = self.inner.0.lock().unwrap();
        f(&mut g.faults);
    }

    pub fn release_held(&self) {
        let (lock, cv) = &*self.inner;
        let mut g = lock.lock().unwrap();
        g.release_gen += 1;
        cv.notify_all();
    }

    pub fn drop_all_ws(&self) {
        let mut g = self.inner.0.lock().unwrap();
        for client in g.ws_clients.drain(..) {
            let _ = client.shutdown(Shutdown::Both);
        }
    }
}

impl Drop for ChatTestServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.release_held();
        self.drop_all_ws();
        let _ = TcpStream::connect(&self.addr);
        if let Some(h) = self.accept_thread.take() {
            let _ = h.join();
        }
    }
}

fn broadcast(state: &Mutex<Inner>, message: &str) {
    let event = format!(r#"{{"type":"message",{}"#, &message[1..]);
    let mut room = state.lock().unwrap();
    let repeats = room.faults.repeat_ws_messages;
    room.ws_clients.retain_mut(|client| {
        (0..=repeats).all(|_| ws_write_frame(client, 1, event.as_bytes()).is_ok())
    });
}

fn handle_conn(stream: TcpStream, state: Arc<(Mutex<Inner>, Condvar)>, stop: Arc<AtomicBool>) {
    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    });
    let mut writer = stream;

    loop {
        if stop.load(Ordering::Acquire) {
            break;
        }
        let mut req_line = String::new();
        match reader.read_line(&mut req_line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let parts: Vec<&str> = req_line.trim().split_whitespace().collect();
        if parts.len() < 2 {
            break;
        }
        let method = parts[0].to_owned();
        let target = parts[1].to_owned();
        let mut headers = Vec::new();
        loop {
            let mut line = String::new();
            match reader.read_line(&mut line) {
                Ok(0) | Err(_) => return,
                Ok(_) => {}
            }
            let trimmed = line.trim_end_matches(['\r', '\n']);
            if trimmed.is_empty() {
                break;
            }
            if let Some((k, v)) = trimmed.split_once(':') {
                headers.push((k.trim().to_owned(), v.trim().to_owned()));
            }
        }

        let upgrade = header_val(&headers, "upgrade")
            .unwrap_or("")
            .eq_ignore_ascii_case("websocket");
        if upgrade && target.starts_with("/live") {
            handle_ws_upgrade(reader, writer, &target, headers, state, stop);
            return;
        }

        let is_chunked = header_val(&headers, "transfer-encoding")
            .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"));
        let content_len: usize = header_val(&headers, "content-length")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);

        if method == "POST" && target == "/messages" {
            let mut drop_before = false;
            {
                let mut g = state.0.lock().unwrap();
                if g.faults.drop_before_commit > 0 {
                    g.faults.drop_before_commit -= 1;
                    drop_before = true;
                }
            }
            if drop_before {
                let _ = writer.shutdown(Shutdown::Both);
                return;
            }
        }

        let body = if is_chunked {
            match read_chunked_body(&mut reader) {
                Ok(b) => b,
                Err(_) => return,
            }
        } else if content_len > 0 {
            let mut buf = vec![0u8; content_len];
            if reader.read_exact(&mut buf).is_err() {
                return;
            }
            buf
        } else {
            Vec::new()
        };

        if method == "OPTIONS" {
            let _ = write_http(&mut writer, 204, "text/plain", b"");
            continue;
        }

        if method == "POST" && target == "/auth/login" {
            let user = extract_json_str(&body, "username").unwrap_or_default();
            if user.is_empty()
                || !user.bytes().all(|b| b.is_ascii_alphanumeric())
                || extract_json_str(&body, "password").as_deref() != Some("demo-password")
            {
                let _ = write_http(
                    &mut writer,
                    401,
                    "text/plain",
                    b"Use an alphanumeric name and demo-password",
                );
                continue;
            }
            let resp = format!(
                "{{\"token\":\"tok-{user}-1\",\"user\":{}}}",
                json_quote(&user)
            );
            if write_http(&mut writer, 200, "application/json", resp.as_bytes()).is_err() {
                return;
            }
            continue;
        }

        if method == "GET" && target.starts_with("/messages/archive") {
            let after = parse_query_u64(&target, "after").unwrap_or(0);
            let limit = parse_query_u64(&target, "limit").unwrap_or(u64::MAX) as usize;
            let raw = {
                let g = state.0.lock().unwrap();
                encode_archive(&g.messages, after, limit)
            };
            if write_http(&mut writer, 200, "application/octet-stream", &raw).is_err() {
                return;
            }
            continue;
        }

        if method == "GET" && target.starts_with("/messages/by-client/") {
            let cid = target.trim_start_matches("/messages/by-client/");
            let found = {
                let g = state.0.lock().unwrap();
                g.by_client.get(cid).map(|&idx| g.messages[idx].clone())
            };
            match found {
                Some(msg) => {
                    let resp = encode_msg_json(&msg);
                    if write_http(&mut writer, 200, "application/json", resp.as_bytes()).is_err() {
                        return;
                    }
                }
                None => {
                    if write_http(
                        &mut writer,
                        404,
                        "application/json",
                        b"{\"error\":\"missing\"}",
                    )
                    .is_err()
                    {
                        return;
                    }
                }
            }
            continue;
        }

        if method == "POST" && target == "/messages" {
            let (should_hold, gen_before) = {
                let mut g = state.0.lock().unwrap();
                if g.faults.hold_posts > 0 {
                    g.faults.hold_posts -= 1;
                    println!("HOLD");
                    state.1.notify_all();
                    (true, g.release_gen)
                } else {
                    (false, g.release_gen)
                }
            };
            if should_hold {
                let mut g = state.0.lock().unwrap();
                while g.release_gen == gen_before && !stop.load(Ordering::Acquire) {
                    g = state.1.wait(g).unwrap();
                }
            }

            let cid = header_val(&headers, "idempotency-key")
                .map(str::to_owned)
                .or_else(|| extract_json_str(&body, "clientId"))
                .unwrap_or_default();
            let text = extract_json_str(&body, "body").unwrap_or_default();
            let author = header_val(&headers, "authorization")
                .and_then(|v| v.strip_prefix("Bearer tok-"))
                .and_then(|v| v.split('-').next())
                .unwrap_or("alice")
                .to_owned();

            let (msg, drop_after) = {
                let mut g = state.0.lock().unwrap();
                if !cid.is_empty() {
                    let count = g.post_counts.entry(cid.clone()).or_insert(0);
                    *count += 1;
                    println!("POST count={count}");
                }
                let msg = if !cid.is_empty() && g.by_client.contains_key(&cid) {
                    let idx = g.by_client[&cid];
                    g.messages[idx].clone()
                } else {
                    let seq = g.next_seq;
                    g.next_seq += 1;
                    let m = ServerMessage {
                        seq,
                        sent_at: now_epoch_ms(),
                        author,
                        body: text,
                        client_id: cid.clone(),
                        picture_url: String::new(),
                    };
                    let idx = g.messages.len();
                    g.messages.push(m.clone());
                    if !cid.is_empty() {
                        g.by_client.insert(cid, idx);
                    }
                    m
                };
                let drop_after = if g.faults.drop_after_commit > 0 {
                    g.faults.drop_after_commit -= 1;
                    true
                } else {
                    false
                };
                (msg, drop_after)
            };
            if drop_after {
                let _ = writer.shutdown(Shutdown::Both);
                return;
            }
            let resp = encode_msg_json(&msg);
            broadcast(&state.0, &resp);
            if write_http(&mut writer, 201, "application/json", resp.as_bytes()).is_err() {
                return;
            }
            continue;
        }

        if (method == "PUT" || method == "POST") && target.starts_with("/pictures/") {
            let path = target.split('?').next().unwrap_or(&target);
            let segs: Vec<&str> = path.trim_start_matches('/').split('/').collect();
            if segs.len() == 4 && segs[2] == "parts" {
                let upload_id = segs[1].to_owned();
                let part_idx: usize = segs[3].parse().unwrap_or(0);
                let total_parts: usize = parse_query_u64(&target, "total").unwrap_or(1) as usize;
                let name = parse_query_str(&target, "name")
                    .or_else(|| header_val(&headers, "x-file-name").map(str::to_owned))
                    .unwrap_or_else(|| format!("{upload_id}.bin"));
                let (done, seq) = {
                    let mut g = state.0.lock().unwrap();
                    let map = g.upload_parts.entry(upload_id.clone()).or_default();
                    map.insert(part_idx, body);
                    if map.len() >= total_parts {
                        let mut combined = Vec::new();
                        for idx in 0..total_parts {
                            if let Some(chunk) = map.get(&idx) {
                                combined.extend_from_slice(chunk);
                            }
                        }
                        g.upload_parts.remove(&upload_id);
                        g.pictures.insert(name.clone(), combined);
                        let seq = g.next_seq;
                        g.next_seq += 1;
                        let url = format!("/pictures/{name}");
                        g.messages.push(ServerMessage {
                            seq,
                            sent_at: now_epoch_ms(),
                            author: "alice".into(),
                            body: format!("Sent picture: {name}"),
                            client_id: upload_id,
                            picture_url: url,
                        });
                        (true, seq)
                    } else {
                        (false, 0)
                    }
                };
                if done {
                    let posted = {
                        let guard = state.0.lock().unwrap();
                        encode_msg_json(&guard.messages[(seq - 1) as usize])
                    };
                    broadcast(&state.0, &posted);
                }
                let resp = if done {
                    format!("{{\"url\":\"/pictures/{name}\",\"seq\":{seq}}}")
                } else {
                    "{\"url\":\"\",\"seq\":0}".into()
                };
                if write_http(&mut writer, 200, "application/json", resp.as_bytes()).is_err() {
                    return;
                }
                continue;
            }
            // Direct whole upload for benchmark (`PUT /pictures/bench`).
            let name = segs.get(1).copied().unwrap_or("upload.bin").to_owned();
            let bytes_len = body.len();
            state.0.lock().unwrap().pictures.insert(name.clone(), body);
            let resp = format!("{{\"name\":{},\"bytes\":{bytes_len}}}", json_quote(&name));
            if write_http(&mut writer, 200, "application/json", resp.as_bytes()).is_err() {
                return;
            }
            continue;
        }

        if method == "GET" && target.starts_with("/pictures/") {
            let name = target
                .trim_start_matches("/pictures/")
                .split('?')
                .next()
                .unwrap_or("");
            let data = state.0.lock().unwrap().pictures.get(name).cloned();
            match data {
                Some(bytes) => {
                    if write_http(&mut writer, 200, "application/octet-stream", &bytes).is_err() {
                        return;
                    }
                }
                None => {
                    if write_http(&mut writer, 404, "text/plain", b"not found").is_err() {
                        return;
                    }
                }
            }
            continue;
        }

        if write_http(&mut writer, 404, "text/plain", b"not found").is_err() {
            return;
        }
    }
}

fn handle_ws_upgrade(
    mut reader: BufReader<TcpStream>,
    mut writer: TcpStream,
    target: &str,
    headers: Vec<(String, String)>,
    state: Arc<(Mutex<Inner>, Condvar)>,
    stop: Arc<AtomicBool>,
) {
    let Some(key) = header_val(&headers, "sec-websocket-key") else {
        let _ = write_http(&mut writer, 400, "text/plain", b"missing ws key");
        return;
    };
    let accept = accept_key(key);
    let proto_hdr = header_val(&headers, "sec-websocket-protocol")
        .map(|p| {
            format!(
                "Sec-WebSocket-Protocol: {}\r\n",
                p.split(',').next().unwrap().trim()
            )
        })
        .unwrap_or_default();
    let resp = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n{proto_hdr}\r\n"
    );
    if writer.write_all(resp.as_bytes()).is_err() {
        return;
    }

    let burst_count = parse_query_u64(target, "burst").unwrap_or(0) as usize;
    if burst_count > 0 {
        for i in 1..=burst_count {
            let msg = format!(
                "{{\"type\":\"message\",\"seq\":{i},\"sentAt\":{},\"author\":\"bench\",\"body\":\"ws-bench-message-{i}\"}}",
                1_700_000_000_000u64 + i as u64
            );
            if ws_write_frame(&mut writer, 0x1, msg.as_bytes()).is_err() {
                return;
            }
        }
        let mut close_payload = Vec::with_capacity(6);
        close_payload.extend_from_slice(&1000u16.to_be_bytes());
        close_payload.extend_from_slice(b"done");
        let _ = ws_write_frame(&mut writer, 0x8, &close_payload);
        return;
    }

    let should_drop = {
        let mut g = state.0.lock().unwrap();
        println!(
            "WS custom_headers={}",
            header_val(&headers, "x-chat-client").is_some()
                && header_val(&headers, "authorization").is_some()
        );
        if let Ok(cloned) = writer.try_clone() {
            g.ws_clients.push(cloned);
        }
        if g.faults.drop_ws > 0 {
            g.faults.drop_ws -= 1;
            true
        } else {
            false
        }
    };

    let _ = ws_write_frame(
        &mut writer,
        0x1,
        br#"{"type":"presence","online":2,"summary":"2 online"}"#,
    );
    if should_drop {
        let _ = writer.shutdown(Shutdown::Both);
        return;
    }

    while !stop.load(Ordering::Acquire) {
        let Ok((opcode, payload)) = ws_read_frame(&mut reader) else {
            break;
        };
        match opcode {
            0x8 => {
                let code = if payload.len() >= 2 {
                    u16::from_be_bytes([payload[0], payload[1]])
                } else {
                    1000
                };
                let _ = ws_write_frame(&mut writer, 0x8, &code.to_be_bytes());
                break;
            }
            0x9 => {
                let _ = ws_write_frame(&mut writer, 0xA, &payload);
            }
            0x1 => {
                if let Ok(text) = std::str::from_utf8(&payload) {
                    if text.contains("\"type\":\"typing\"") {
                        let active = text.contains("true");
                        let reply =
                            format!("{{\"type\":\"typing\",\"user\":\"bob\",\"active\":{active}}}");
                        let _ = ws_write_frame(&mut writer, 0x1, reply.as_bytes());
                    }
                }
            }
            _ => {}
        }
    }
}

fn encode_archive(messages: &[ServerMessage], after: u64, limit: usize) -> Vec<u8> {
    let mut raw = Vec::with_capacity(20 + limit.min(messages.len()) * 80);
    raw.extend_from_slice(SEG_MAGIC);
    raw.extend_from_slice(&SEG_VERSION.to_le_bytes());
    raw.extend_from_slice(&0u32.to_le_bytes());
    raw.extend_from_slice(&0u64.to_le_bytes());
    let mut count = 0u32;
    for msg in messages.iter().filter(|m| m.seq > after).take(limit) {
        if count == 0 {
            raw[12..20].copy_from_slice(&msg.seq.to_le_bytes());
        }
        let ab = msg.author.as_bytes();
        let bb = msg.body.as_bytes();
        let cb = msg.client_id.as_bytes();
        let ub = msg.picture_url.as_bytes();
        raw.extend_from_slice(&msg.seq.to_le_bytes());
        raw.extend_from_slice(&msg.sent_at.to_le_bytes());
        raw.push(if ub.is_empty() { 0 } else { 1 });
        raw.extend_from_slice(&(ab.len() as u16).to_le_bytes());
        raw.extend_from_slice(&(bb.len() as u32).to_le_bytes());
        raw.extend_from_slice(&(cb.len() as u16).to_le_bytes());
        raw.extend_from_slice(&(ub.len() as u16).to_le_bytes());
        raw.extend_from_slice(&0u16.to_le_bytes());
        raw.extend_from_slice(ab);
        raw.extend_from_slice(bb);
        raw.extend_from_slice(cb);
        raw.extend_from_slice(ub);
        count += 1;
    }
    raw[8..12].copy_from_slice(&count.to_le_bytes());
    raw
}

fn encode_msg_json(m: &ServerMessage) -> String {
    format!(
        "{{\"seq\":{},\"sentAt\":{},\"author\":{},\"body\":{},\"clientId\":{},\"pictureUrl\":{}}}",
        m.seq,
        m.sent_at,
        json_quote(&m.author),
        json_quote(&m.body),
        json_quote(&m.client_id),
        json_quote(&m.picture_url),
    )
}

fn write_http(w: &mut TcpStream, status: u16, ct: &str, body: &[u8]) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        400 => "Bad Request",
        404 => "Not Found",
        _ => "Error",
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Headers: authorization, content-type, idempotency-key, x-file-name\r\nAccess-Control-Allow-Methods: GET, POST, PUT, OPTIONS\r\nConnection: keep-alive\r\n\r\n",
        body.len()
    );
    w.write_all(head.as_bytes())?;
    w.write_all(body)?;
    w.flush()
}

fn read_chunked_body(reader: &mut BufReader<TcpStream>) -> std::io::Result<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let size =
            usize::from_str_radix(line.trim().split(';').next().unwrap_or("0"), 16).unwrap_or(0);
        if size == 0 {
            let mut crlf = [0u8; 2];
            let _ = reader.read_exact(&mut crlf);
            break;
        }
        let start = out.len();
        out.resize(start + size, 0);
        reader.read_exact(&mut out[start..])?;
        let mut crlf = [0u8; 2];
        reader.read_exact(&mut crlf)?;
    }
    Ok(out)
}

fn ws_write_frame(w: &mut TcpStream, opcode: u8, payload: &[u8]) -> std::io::Result<()> {
    let mut head = Vec::with_capacity(10);
    head.push(0x80 | (opcode & 0x0f));
    let len = payload.len();
    if len < 126 {
        head.push(len as u8);
    } else if len <= 65535 {
        head.push(126);
        head.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        head.push(127);
        head.extend_from_slice(&(len as u64).to_be_bytes());
    }
    w.write_all(&head)?;
    w.write_all(payload)?;
    w.flush()
}

fn ws_read_frame(r: &mut BufReader<TcpStream>) -> std::io::Result<(u8, Vec<u8>)> {
    let mut h = [0u8; 2];
    r.read_exact(&mut h)?;
    let opcode = h[0] & 0x0f;
    let masked = (h[1] & 0x80) != 0;
    let mut len = (h[1] & 0x7f) as u64;
    if len == 126 {
        let mut b = [0u8; 2];
        r.read_exact(&mut b)?;
        len = u16::from_be_bytes(b) as u64;
    } else if len == 127 {
        let mut b = [0u8; 8];
        r.read_exact(&mut b)?;
        len = u64::from_be_bytes(b);
    }
    let mut mask = [0u8; 4];
    if masked {
        r.read_exact(&mut mask)?;
    }
    let mut payload = vec![0u8; len as usize];
    r.read_exact(&mut payload)?;
    if masked {
        for (i, b) in payload.iter_mut().enumerate() {
            *b ^= mask[i & 3];
        }
    }
    Ok((opcode, payload))
}

fn header_val<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

fn parse_query_str(target: &str, key: &str) -> Option<String> {
    let query = target.split_once('?')?.1;
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == key {
                return Some(v.to_owned());
            }
        }
    }
    None
}

fn parse_query_u64(target: &str, key: &str) -> Option<u64> {
    parse_query_str(target, key)?.parse().ok()
}

fn extract_json_str(body: &[u8], key: &str) -> Option<String> {
    let data: serde_json::Value = serde_json::from_slice(body).ok()?;
    Some(data.get(key)?.as_str()?.to_owned())
}

fn json_quote(value: &str) -> String {
    serde_json::Value::String(value.into()).to_string()
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
