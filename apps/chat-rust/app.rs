//! A room has a numbered archive and a live tail. Only a contiguous prefix is a sync cursor.
#[cfg(not(target_arch = "wasm32"))]
use exact_app::{background, blocking, secrets};
use exact_app::{
    files::{self, private},
    http, life, now_ms, random_bytes, refresh, sleep, socket, spawn, Error, Stream, Table,
    TableBuilder,
};
use exact_packages::notifications::{self, ScheduleLocalOptions};
use exact_types::{ChatMessage, LiveStatus, PageInfo, SessionState};
use futures_util::{
    future::{select, Either},
    lock::Mutex,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

#[cfg(not(target_arch = "wasm32"))]
const KEY: &str = "chat.token";
const UPLOAD_PART_BYTES: u64 = 256 * 1024;

exact_app::export!(
    ChatApp:
    sessionState, liveStatus, loadMessages, pageInfo, signIn, signOut,
    sendMessage, flushOutbox, syncHistory, sendTyping, pickAndSendPicture,
    sendPrivatePicture, receivePicture, enableAlerts, enableBackgroundRefresh, backgroundRefresh
);

fn err(code: &str, msg: impl Into<String>) -> Error {
    Error::code(code, msg)
}

fn encode(value: &impl Serialize) -> Result<Vec<u8>, Error> {
    serde_json::to_vec(value).map_err(|e| err("E_JSON", e.to_string()))
}

fn decode<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, Error> {
    serde_json::from_slice(bytes).map_err(|e| err("E_JSON", e.to_string()))
}

#[derive(Serialize, Deserialize, Clone)]
struct Login {
    #[serde(default)]
    server: String,
    user: String,
    token: String,
}

#[derive(Serialize, Deserialize, Clone)]
struct Pending {
    id: String,
    body: String,
    created: u64,
    uncertain: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Message {
    seq: u64,
    sent_at: u64,
    author: String,
    body: String,
    #[serde(default)]
    client_id: String,
    #[serde(default)]
    picture_url: String,
}

// EXCH v1 stores five variable-width columns after the fixed fields of each row.
// The index borrows these strings by offset. Only the visible rows become screen values.
struct Record {
    seq: u64,
    sent: u64,
    fields: [std::ops::Range<usize>; 5],
}

#[derive(Default)]
struct Segment {
    raw: Vec<u8>,
    rows: Vec<Record>,
    dirty: bool,
}

fn corrupt() -> Error {
    err("E_STORE", "The message archive is incomplete or invalid.")
}

impl Segment {
    fn open(raw: Vec<u8>) -> Result<Self, Error> {
        if raw.len() < 20 || &raw[..8] != b"EXCH\x01\0\0\0" {
            return Err(corrupt());
        }
        let count = u32::from_le_bytes(raw[8..12].try_into().unwrap()) as usize;
        if count > (raw.len() - 20) / 29 {
            return Err(corrupt());
        }
        let mut rows = Vec::with_capacity(count);
        let mut pos = 20;
        for _ in 0..count {
            let h = raw.get(pos..pos + 29).ok_or_else(corrupt)?;
            let short = |i| u16::from_le_bytes([h[i], h[i + 1]]) as usize;
            let lengths = [
                short(17),
                u32::from_le_bytes(h[19..23].try_into().unwrap()) as usize,
                short(23),
                short(25),
                short(27),
            ];
            pos += 29;
            let mut fields = std::array::from_fn(|_| 0..0);
            for (range, len) in fields.iter_mut().zip(lengths) {
                let end = pos.checked_add(len).ok_or_else(corrupt)?;
                *range = pos..end;
                std::str::from_utf8(raw.get(range.clone()).ok_or_else(corrupt)?)
                    .map_err(|_| corrupt())?;
                pos = end;
            }
            rows.push(Record {
                seq: u64::from_le_bytes(h[..8].try_into().unwrap()),
                sent: u64::from_le_bytes(h[8..16].try_into().unwrap()),
                fields,
            });
        }
        if pos != raw.len() {
            return Err(corrupt());
        }
        rows.sort_unstable_by_key(|r| r.seq);
        Ok(Self {
            raw,
            rows,
            dirty: false,
        })
    }

    fn field(&self, r: &Record, column: usize) -> &str {
        std::str::from_utf8(&self.raw[r.fields[column].clone()]).unwrap()
    }

    fn insert(&mut self, seq: u64, sent: u64, columns: [&str; 5]) -> Result<(), Error> {
        let [author, body, client, url, file] = columns;
        let short = |s: &str| {
            u16::try_from(s.len())
                .map(u16::to_le_bytes)
                .map_err(|_| corrupt())
        };
        let sizes = [short(author)?, short(client)?, short(url)?, short(file)?];
        let len = u32::try_from(body.len()).map_err(|_| corrupt())?;
        if self.raw.is_empty() {
            self.raw.extend_from_slice(b"EXCH\x01\0\0\0");
            self.raw.resize(20, 0);
        }
        self.raw.extend_from_slice(&seq.to_le_bytes());
        self.raw.extend_from_slice(&sent.to_le_bytes());
        self.raw.push(u8::from(!url.is_empty()));
        self.raw.extend_from_slice(&sizes[0]);
        self.raw.extend_from_slice(&len.to_le_bytes());
        for size in &sizes[1..] {
            self.raw.extend_from_slice(size);
        }
        let fields = columns.map(|s| {
            let start = self.raw.len();
            self.raw.extend_from_slice(s.as_bytes());
            start..self.raw.len()
        });
        let at = self.rows.partition_point(|r| r.seq < seq);
        self.rows.insert(at, Record { seq, sent, fields });
        self.raw[8..12].copy_from_slice(&(self.rows.len() as u32).to_le_bytes());
        self.raw[12..20].copy_from_slice(&self.rows[0].seq.to_le_bytes());
        self.dirty = true;
        Ok(())
    }
}

const ROWS_PER_FILE: u64 = 5000;

#[derive(Default)]
struct History {
    segments: BTreeMap<u64, Segment>,
    seen: HashSet<u64>,
    clients: HashSet<String>,
    through: u64,
}

impl History {
    // A background worker can extend the archive while this window is suspended.
    // Complete segments below the contiguous cursor never change.
    async fn restore(&mut self, dir: &str) -> Result<(), Error> {
        for name in private::list(dir).await? {
            let Some(id) = name
                .strip_suffix(".exch")
                .and_then(|n| n.parse::<u64>().ok())
            else {
                continue;
            };
            if id < self.through / ROWS_PER_FILE {
                continue;
            }
            let bytes = private::read(&format!("{dir}/{name}"))
                .await?
                .ok_or_else(corrupt)?;
            let segment = Segment::open(bytes)?;
            if self.segments.contains_key(&id) {
                self.merge(segment)?;
                continue;
            }
            for row in &segment.rows {
                if row.seq == 0
                    || row.seq > (1 << 53) - 1
                    || (row.seq - 1) / ROWS_PER_FILE != id
                    || self.seen.contains(&row.seq)
                {
                    return Err(corrupt());
                }
                self.remember(row.seq, segment.field(row, 2));
            }
            self.segments.insert(id, segment);
        }
        Ok(())
    }

    fn remember(&mut self, seq: u64, client: &str) {
        self.seen.insert(seq);
        if !client.is_empty() {
            self.clients.insert(client.to_owned());
        }
        while self.seen.contains(&(self.through + 1)) {
            self.through += 1;
        }
    }

    fn add(&mut self, seq: u64, sent: u64, columns: [&str; 5]) -> Result<bool, Error> {
        if seq == 0 || seq > (1 << 53) - 1 {
            return Err(corrupt());
        }
        if self.seen.contains(&seq) || self.clients.contains(columns[2]) {
            return Ok(false);
        }
        self.segments
            .entry((seq - 1) / ROWS_PER_FILE)
            .or_default()
            .insert(seq, sent, columns)?;
        self.remember(seq, columns[2]);
        Ok(true)
    }

    fn append(&mut self, msg: &Message) -> Result<bool, Error> {
        self.add(
            msg.seq,
            msg.sent_at,
            [&msg.author, &msg.body, &msg.client_id, &msg.picture_url, ""],
        )
    }

    fn merge(&mut self, archive: Segment) -> Result<(), Error> {
        for row in &archive.rows {
            self.add(
                row.seq,
                row.sent,
                std::array::from_fn(|i| archive.field(row, i)),
            )?;
        }
        Ok(())
    }
}

type Window = (Table<ChatMessage>, PageInfo);

struct Room {
    login: Login,
    dir: String,
    history: History,
    outbox: Vec<Pending>,
    last_query: Option<(String, usize, Window)>,
}

impl Room {
    async fn open(login: Login) -> Result<Self, Error> {
        // A new login must never resend another account's messages.
        let key = encode(&(&login.server, &login.user))?;
        let dir = format!("rooms/{}", hex(&key));
        let mut history = History::default();
        history.restore(&dir).await?;
        let mut outbox: Vec<Pending> = private::read(&format!("{dir}/outbox"))
            .await?
            .map(|bytes| decode(&bytes))
            .transpose()?
            .unwrap_or_default();
        outbox.retain(|item| !history.clients.contains(&item.id));
        Ok(Self {
            login,
            dir,
            history,
            outbox,
            last_query: None,
        })
    }

    async fn save_queue(&mut self) -> Result<(), Error> {
        self.last_query = None;
        private::write(&format!("{}/outbox", self.dir), encode(&self.outbox)?).await
    }

    async fn save(&mut self) -> Result<(), Error> {
        self.last_query = None;
        // Persist the receipt before retiring the intent. Reopening between these
        // writes removes the queued copy by its client id.
        for (id, segment) in &mut self.history.segments {
            if segment.dirty {
                private::write(&format!("{}/{id}.exch", self.dir), &segment.raw).await?;
                segment.dirty = false;
            }
        }
        let old = self.outbox.len();
        self.outbox
            .retain(|p| !self.history.clients.contains(&p.id));
        if self.outbox.len() != old {
            self.save_queue().await?;
        }
        Ok(())
    }

    fn window(&mut self, query: &str, limit: usize) -> Result<Window, Error> {
        let needle = query.trim().to_ascii_lowercase();
        if let Some((q, n, answer)) = &self.last_query {
            if *q == needle && *n == limit {
                return Ok(answer.clone());
            }
        }
        let matches = |s: &str| {
            needle.is_empty()
                || s.as_bytes()
                    .windows(needle.len())
                    .any(|w| w.eq_ignore_ascii_case(needle.as_bytes()))
        };
        let mut rows = TableBuilder::new();
        for item in self
            .outbox
            .iter()
            .rev()
            .filter(|p| matches(&p.body) || matches(&self.login.user))
        {
            rows.push(ChatMessage {
                id: format!("p-{}", item.id),
                author: self.login.user.clone(),
                body: item.body.clone(),
                sent_at: item.created as f64,
                status: if item.uncertain {
                    "reconciling"
                } else {
                    "pending"
                }
                .into(),
                ..Default::default()
            })?;
        }
        let mut page = PageInfo {
            pending_count: self.outbox.len() as f64,
            ..Default::default()
        };
        let mut found = 0;
        'files: for segment in self.history.segments.values().rev() {
            for rec in segment.rows.iter().rev() {
                if !matches(segment.field(rec, 1)) && !matches(segment.field(rec, 0)) {
                    continue;
                }
                found += 1;
                if found > limit {
                    if needle.is_empty() {
                        break 'files;
                    }
                    continue;
                }
                if found == 1 {
                    page.newest_seq = rec.seq as f64
                } else if needle.is_empty() {
                    page.gap_count += page.oldest_seq - rec.seq as f64 - 1.0
                }
                page.oldest_seq = rec.seq as f64;
                rows.push(ChatMessage {
                    id: format!("m-{}", rec.seq),
                    seq: rec.seq as f64,
                    author: segment.field(rec, 0).into(),
                    body: segment.field(rec, 1).into(),
                    sent_at: rec.sent as f64,
                    status: "confirmed".into(),
                    picture_url: segment.field(rec, 3).into(),
                    picture_file: segment.field(rec, 4).into(),
                })?;
            }
        }
        page.total = if needle.is_empty() {
            self.history.seen.len()
        } else {
            found
        } as f64;
        page.has_older = page.total > limit as f64;
        page.shown = rows.len() as f64;
        let answer = (rows.finish(), page);
        self.last_query = Some((needle, limit, answer.clone()));
        Ok(answer)
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn signed_out() -> Error {
    err("E_AUTH", "Sign in first.")
}

#[cfg(not(target_arch = "wasm32"))]
fn available_store<T>(result: Result<T, Error>) -> Result<Option<T>, Error> {
    match result {
        Err(e) if e.code == "E_MISSING_ENTITLEMENT" => Ok(None),
        other => other.map(Some),
    }
}

#[derive(Default)]
struct Live {
    value: LiveStatus,
    stream: Option<Stream<LiveStatus>>,
    sender: Option<socket::SocketSender>,
    detail: String,
}

#[derive(Default, Clone)]
struct ChatApp {
    room: Rc<Mutex<Option<Room>>>,
    loaded: Rc<Mutex<bool>>,
    sending: Rc<Mutex<()>>,
    live: Rc<RefCell<Live>>,
}

impl ChatApp {
    fn update(&self, change: impl FnOnce(&mut LiveStatus)) {
        let mut live = self.live.borrow_mut();
        change(&mut live.value);
        if let Some(out) = &live.stream {
            let _ = out.try_send(live.value.clone());
        }
    }

    fn detail(&self, text: String) -> Result<String, Error> {
        self.live.borrow_mut().detail = text.clone();
        Ok(text)
    }

    fn start(&self) {
        let app = self.clone();
        spawn(async move {
            let mut events = life();
            let mut foreground = life::state() == life::State::Foreground;
            loop {
                if foreground {
                    let connection = Box::pin(app.connect_loop());
                    let background = Box::pin(async {
                        while let Some(event) = events.next().await {
                            if event == life::Event::Background {
                                break;
                            }
                        }
                    });
                    match select(background, connection).await {
                        Either::Right(_) => return,
                        Either::Left((_, running)) => {
                            let sender = app.live.borrow_mut().sender.take();
                            app.disconnected("background");
                            if let Some(s) = sender {
                                let _ = s.close(1000, "background").await;
                            }
                            drop(running);
                        }
                    }
                    foreground = false;
                }
                match events.next().await {
                    Some(life::Event::Foreground) => {
                        foreground = true;
                        let mut guard = app.room.lock().await;
                        let Some(room) = guard.as_mut() else { return };
                        match room.history.restore(&room.dir).await {
                            Ok(()) => {
                                room.last_query = None;
                                drop(guard);
                                refresh_chat_views();
                            }
                            Err(e) => {
                                app.live.borrow_mut().detail = e.to_string();
                                refresh("sessionState");
                            }
                        }
                    }
                    Some(_) => (),
                    None => return,
                }
            }
        });
    }

    async fn load(&self, interactive: bool) -> Result<(), Error> {
        let mut loaded = self.loaded.lock().await;
        if *loaded {
            return Ok(());
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(secret) = available_store(secrets::read(KEY).await)?.flatten() {
            let room = Room::open(decode(&secret)?).await?;
            *self.room.lock().await = Some(room);
            if interactive {
                self.start()
            }
        }
        *loaded = true;
        Ok(())
    }

    async fn session_state(&self) -> Result<SessionState, Error> {
        self.load(true).await?;
        let room = self.room.lock().await;
        let mut session = SessionState {
            last_detail: self.live.borrow().detail.clone(),
            ..Default::default()
        };
        if let Some(room) = room.as_ref() {
            session.signed_in = true;
            session.user = room.login.user.clone();
        }
        #[cfg(target_arch = "wasm32")]
        {
            session.secret_note = "A web page has no hardware-backed system secret store; keep secrets on a native host or on your server.".into();
            session.background_note =
                "A web page cannot wake an app in the background after the tab closes.".into();
            session.ws_header_note = "Browser WebSocket does not accept custom handshake headers; pass credentials via subprotocols, cookies, or the query string on the web.".into();
        }
        Ok(session)
    }

    async fn live_status(&self, out: Stream<LiveStatus>) -> Result<(), Error> {
        self.live.borrow_mut().stream = Some(out);
        self.update(|_| {});
        Ok(())
    }

    async fn window(&self, query: String, size: f64) -> Result<Window, Error> {
        self.load(true).await?;
        match self.room.lock().await.as_mut() {
            Some(room) => room.window(&query, size.max(1.0) as usize),
            None => Ok(Default::default()),
        }
    }

    async fn load_messages(
        &self,
        query: String,
        window_size: f64,
    ) -> Result<Table<ChatMessage>, Error> {
        Ok(self.window(query, window_size).await?.0)
    }

    async fn page_info(&self, query: String, window_size: f64) -> Result<PageInfo, Error> {
        Ok(self.window(query, window_size).await?.1)
    }

    async fn login(&self) -> Result<Login, Error> {
        Ok(self
            .room
            .lock()
            .await
            .as_ref()
            .ok_or_else(signed_out)?
            .login
            .clone())
    }

    async fn sign_in(
        &self,
        server: String,
        username: String,
        password: String,
    ) -> Result<String, Error> {
        self.load(true).await?;
        let base = server.trim().trim_end_matches('/');
        if base.is_empty() || username.trim().is_empty() {
            return Err(err("E_INPUT", "Server URL and username are required."));
        }
        let reply = http::post(format!("{base}/auth/login"))
            .header("Content-Type", "application/json")
            .body(encode(
                &json!({"username":username.trim(),"password":password}),
            )?)
            .send()
            .await?;
        if reply.status != 200 {
            return Err(err("E_AUTH", format!("Sign-in refused ({})", reply.status)));
        }
        let mut login: Login = decode(&reply.body)?;
        if login.token.is_empty() || login.user.is_empty() {
            return Err(signed_out());
        }
        login.server = base.to_owned();
        let room = Room::open(login).await?;
        let mut note = String::new();
        {
            let mut current = self.room.lock().await;
            if current.is_some() {
                return Err(err("E_AUTH", "Sign out before switching accounts."));
            }
            #[cfg(not(target_arch = "wasm32"))]
            if available_store(secrets::write(KEY, encode(&room.login)?).await)?.is_none() {
                note.push_str("Keychain unavailable. Sign in again when you reopen this app.");
            }
            *current = Some(room);
        }
        self.start();
        self.detail(note)
    }

    async fn sign_out(&self) -> Result<String, Error> {
        #[cfg(not(target_arch = "wasm32"))]
        available_store(secrets::delete(KEY).await)?;
        *self.room.lock().await = None;
        if let Some(stream) = self.live.borrow_mut().stream.take() {
            stream.close();
        }
        let socket = self.live.borrow_mut().sender.take();
        if let Some(socket) = socket {
            let _ = socket.close(1000, "sign-out").await;
        }
        exact_app::reopen();
        Ok("Signed out".into())
    }

    async fn send_message(&self, body: String) -> Result<String, Error> {
        let body = body.trim();
        if body.is_empty() {
            return Err(err("E_EMPTY", "Message cannot be empty."));
        }
        {
            let mut guard = self.room.lock().await;
            let room = guard.as_mut().ok_or_else(signed_out)?;
            room.outbox.push(Pending {
                id: hex(&random_bytes(16)),
                body: body.into(),
                created: now_ms(),
                uncertain: false,
            });
            if let Err(e) = room.save_queue().await {
                room.outbox.pop();
                return Err(e);
            }
        }
        refresh_chat_views();
        self.flush_outbox().await
    }

    async fn flush_outbox(&self) -> Result<String, Error> {
        let _writer = self.sending.lock().await;
        loop {
            let (login, p) = {
                let mut guard = self.room.lock().await;
                let room = guard.as_mut().ok_or_else(signed_out)?;
                let Some(p) = room.outbox.first().cloned() else {
                    break;
                };
                if !p.uncertain {
                    // After this write any restart must look for a receipt first.
                    room.outbox[0].uncertain = true;
                    room.save_queue().await?;
                }
                (room.login.clone(), p)
            };
            if p.uncertain {
                let receipt = http::get(format!("{}/messages/by-client/{}", login.server, p.id))
                    .bearer(&login.token)
                    .send()
                    .await?;
                match receipt.status {
                    200 => {
                        self.confirm(&p, decode(&receipt.body)?).await?;
                        continue;
                    }
                    404 => (),
                    _ => return self.detail("Waiting to check delivery. Retry the queue.".into()),
                }
            }
            let reply = http::post(format!("{}/messages", login.server))
                .bearer(&login.token)
                .header("Content-Type", "application/json")
                .header("Idempotency-Key", &p.id)
                .body(encode(&json!({"clientId":p.id,"body":p.body}))?)
                .send()
                .await;
            match reply {
                Ok(r) if matches!(r.status, 200 | 201) => {
                    self.confirm(&p, decode(&r.body)?).await?
                }
                _ => return self.detail("Saved to the queue. Retry when connected.".into()),
            }
        }
        self.detail(String::new())
    }

    async fn confirm(&self, p: &Pending, mut msg: Message) -> Result<(), Error> {
        if msg.client_id.is_empty() {
            msg.client_id = p.id.clone()
        }
        if msg.client_id != p.id || msg.body != p.body {
            return Err(err(
                "E_RECEIPT",
                "The server returned a receipt for a different message.",
            ));
        }
        let mut guard = self.room.lock().await;
        let room = guard.as_mut().ok_or_else(signed_out)?;
        let added = room.history.append(&msg)?;
        if !room.history.clients.contains(&p.id) {
            return Err(corrupt());
        }
        room.save().await?;
        drop(guard);
        if added {
            refresh_chat_views();
        }
        Ok(())
    }

    async fn sync_history(&self) -> Result<String, Error> {
        let login = self.login().await?;
        let after = self
            .room
            .lock()
            .await
            .as_ref()
            .ok_or_else(signed_out)?
            .history
            .through;
        let resp = http::get(format!("{}/messages/archive?after={after}", login.server))
            .bearer(&login.token)
            .no_timeout()
            .open()
            .await?;
        if resp.status != 200 {
            return Err(err("E_SYNC", format!("Sync failed ({})", resp.status)));
        }
        let binary = resp
            .header("content-type")
            .is_some_and(|ct| ct.contains("application/octet-stream"));
        let bytes = resp.bytes().await?;
        let mut guard = self.room.lock().await;
        let room = guard.as_mut().ok_or_else(signed_out)?;
        let before = room.history.seen.len();
        if binary {
            room.history.merge(Segment::open(bytes)?)?;
        } else {
            for m in decode::<Vec<Message>>(&bytes)? {
                room.history.append(&m)?;
            }
        }
        room.save().await?;
        let count = room.history.seen.len() - before;
        drop(guard);
        if count > 0 {
            refresh_chat_views()
        }
        Ok(format!("Received {count} messages"))
    }

    async fn send_typing(&self, active: bool) -> Result<String, Error> {
        let sender = self.live.borrow().sender.clone();
        if let Some(sender) = sender {
            sender
                .send_text(format!("{{\"type\":\"typing\",\"active\":{active}}}"))
                .await?;
        }
        Ok(String::new())
    }

    fn disconnected(&self, state: &str) {
        self.live.borrow_mut().sender = None;
        self.update(|live| {
            live.socket_state = state.into();
            live.typing.clear();
            live.presence = "offline".into();
        });
    }

    async fn connect_loop(&self) {
        let mut delay = 250;
        while let Ok(login) = self.login().await {
            self.update(|live| live.socket_state = "connecting".into());
            let base = login.server.replacen("http", "ws", 1);
            let connect = socket::connect(format!("{base}/live")).protocol("chat.v1");
            #[cfg(not(target_arch = "wasm32"))]
            let connect = connect
                .bearer(&login.token)
                .header("X-Chat-Client", "exact-chat-rust/1");
            if let Ok(sock) = connect.await {
                #[cfg(target_arch = "wasm32")]
                if sock
                    .send_text(json!({"type":"auth","token":login.token}).to_string())
                    .await
                    .is_err()
                {
                    return;
                }
                let (sender, receiver) = sock.split();
                self.live.borrow_mut().sender = Some(sender);
                self.update(|live| live.socket_state = "connected".into());
                let app = self.clone();
                spawn(async move {
                    if let Err(e) = app.sync_history().await {
                        app.live.borrow_mut().detail = e.to_string();
                        refresh("sessionState");
                    }
                    if let Err(e) = app.flush_outbox().await {
                        app.live.borrow_mut().detail = e.to_string();
                        refresh("sessionState");
                    }
                });
                let since = now_ms();
                while let Ok(Some(frame)) = receiver.recv().await {
                    if let socket::Message::Text(text) = frame {
                        if let Err(e) = self.on_frame(&text).await {
                            self.live.borrow_mut().detail = e.to_string();
                            refresh("sessionState");
                        }
                    }
                }
                if now_ms().saturating_sub(since) >= 30_000 {
                    delay = 250
                }
            }
            self.disconnected(&format!("retry in {delay} ms"));
            sleep(Duration::from_millis(delay)).await;
            delay = (delay * 2).min(30_000);
        }
    }

    async fn on_frame(&self, text: &str) -> Result<(), Error> {
        #[derive(Deserialize)]
        #[serde(tag = "type", rename_all = "lowercase")]
        enum Event {
            Typing { user: String, active: bool },
            Presence { summary: String },
            Message(Message),
        }
        match decode(text.as_bytes())? {
            Event::Typing { user, active } => self.update(|l| {
                l.typing = if active {
                    format!("{user} is typing…")
                } else {
                    String::new()
                }
            }),
            Event::Presence { summary } => self.update(|l| l.presence = summary),
            Event::Message(m) => {
                let notify = {
                    let mut guard = self.room.lock().await;
                    let room = guard.as_mut().ok_or_else(signed_out)?;
                    let added = room.history.append(&m)?;
                    room.save().await?;
                    if !added {
                        return Ok(());
                    }
                    m.author != room.login.user
                };
                refresh_chat_views();
                if notify {
                    let id = format!("chat-msg-{}", m.seq);
                    let result = notifications::schedule_local(ScheduleLocalOptions {
                        id: id.clone(),
                        title: m.author,
                        body: Some(m.body.chars().take(80).collect()),
                        ..Default::default()
                    })
                    .await;
                    self.update(|l| {
                        l.last_notification = match result {
                            Ok(()) => format!("notified:{id}"),
                            Err(e) => format!("Notification unavailable ({})", e.code),
                        }
                    });
                }
            }
        }
        Ok(())
    }

    fn progress(&self, label: &str, done: u64, total: u64) {
        self.update(|l| {
            l.transfer_state = label.into();
            l.transfer_done = done as f64;
            l.transfer_total = total as f64;
        });
    }

    async fn pick_and_send_picture(&self) -> Result<String, Error> {
        #[cfg(target_arch = "wasm32")]
        {
            self.detail("A web page has no native filesystem folders or OS file watchers; use exact_app::files::private (OPFS) or exact_app::files::asset.".into())
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let picked = files::pick(&files::PickOptions {
                directory: false,
                multiple: false,
                writable: false,
                types: vec![
                    "public.image".into(),
                    "image/png".into(),
                    "image/jpeg".into(),
                    "image/webp".into(),
                ],
            })
            .await?;
            let Some(item) = picked.first() else {
                return self.detail("No picture chosen".into());
            };
            let handle = files::open_picked(&item.token, false).await?;
            let name = sanitize_name(&item.name);
            if let Some(path) = handle.path.clone() {
                let source = path.clone();
                let size = blocking(move || std::fs::metadata(source))
                    .await?
                    .map_err(|e| err("E_FILES", e.to_string()))?
                    .len();
                self.upload(&name, &path, size).await
            } else {
                let dst = files::dirs().await?.caches.join(hex(&random_bytes(16)));
                let size = stage_fd(handle.fd, dst.clone()).await?;
                let result = self.upload(&name, &dst, size).await;
                let _ = blocking(move || std::fs::remove_file(dst)).await;
                result
            }
        }
    }

    async fn receive_picture(&self, file_name: String) -> Result<String, Error> {
        let login = self.login().await?;
        let name = sanitize_name(&file_name);
        let dest = format!("pictures/{name}");
        self.progress("Receiving", 0, 0);
        let app = self.clone();
        let saved = http::get(format!("{}/pictures/{name}", login.server))
            .bearer(&login.token)
            .on_progress(move |p| {
                app.progress("Receiving", p.bytes_done, p.bytes_total.unwrap_or(0))
            })
            .save_to_file(&dest)
            .await?;
        self.progress("", 0, 0);
        if saved.status != 200 {
            return Err(err(
                "E_DOWNLOAD",
                format!("Picture unavailable ({})", saved.status),
            ));
        }
        private::write(&format!("{dest}.size"), encode(&saved.bytes_written)?).await?;
        self.detail(format!("Saved {name} ({} B)", saved.bytes_written))
    }

    async fn send_private_picture(&self, file_name: String) -> Result<String, Error> {
        let name = sanitize_name(&file_name);
        let path = format!("pictures/{name}");
        let size = private::read(&format!("{path}.size"))
            .await?
            .ok_or_else(|| err("E_FILES", "Receive a picture first."))?;
        self.upload(&name, std::path::Path::new(&path), decode(&size)?)
            .await
    }

    async fn upload(&self, name: &str, path: &std::path::Path, size: u64) -> Result<String, Error> {
        let login = self.login().await?;
        let id = hex(&random_bytes(16));
        let parts = size.div_ceil(UPLOAD_PART_BYTES);
        if parts == 0 {
            return Err(err("E_FILES", "This picture is empty."));
        }
        self.progress("Sending", 0, size);
        for part in 0..parts {
            let offset = part * UPLOAD_PART_BYTES;
            let len = (size - offset).min(UPLOAD_PART_BYTES);
            let app = self.clone();
            let reply = http::put(format!(
                "{}/pictures/{id}/parts/{part}?total={parts}&name={name}",
                login.server
            ))
            .bearer(&login.token)
            .header("Idempotency-Key", format!("{id}-{part}"))
            .body_file_range(path, offset, len)
            .on_progress(move |p| app.progress("Sending", offset + p.bytes_done.min(len), size))
            .send()
            .await?;
            if !matches!(reply.status, 200 | 201) {
                return Err(err(
                    "E_UPLOAD",
                    format!("Picture part {part} failed ({})", reply.status),
                ));
            }
            self.progress("Sending", offset + len, size);
            if part + 1 == parts {
                #[derive(Deserialize)]
                struct Receipt {
                    url: String,
                    seq: u64,
                }
                let receipt: Receipt = decode(&reply.body)?;
                let mut guard = self.room.lock().await;
                let room = guard.as_mut().ok_or_else(signed_out)?;
                room.history.add(
                    receipt.seq,
                    now_ms(),
                    [
                        &login.user,
                        &format!("Sent picture: {name}"),
                        &id,
                        &receipt.url,
                        "",
                    ],
                )?;
                room.save().await?;
            }
        }
        self.progress("", 0, 0);
        let unit = if parts == 1 { "part" } else { "parts" };
        self.detail(format!("Uploaded {name} ({size} B in {parts} {unit})"))
    }

    async fn enable_alerts(&self) -> Result<String, Error> {
        let text = match notifications::request_notification_permission().await {
            Ok(status) => format!("Notifications {}", status.state),
            Err(e) => format!("Notification unavailable ({})", e.code),
        };
        self.update(|live| live.last_notification = text.clone());
        Ok(text)
    }

    async fn enable_background_refresh(&self) -> Result<String, Error> {
        #[cfg(target_arch = "wasm32")]
        {
            self.detail(
                "A web page cannot wake an app in the background after the tab closes.".into(),
            )
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let task = background::TaskSpec::refresh("backgroundRefresh")
                .earliest(Duration::from_secs(15 * 60))
                .requires_network(true);
            background::register("chat-refresh", &task).await?;
            background::request(
                "chat-refresh",
                &background::RequestSpec::default().requires_network(true),
            )
            .await?;
            self.detail("Background refresh scheduled".into())
        }
    }

    async fn background_refresh(&self) -> Result<String, Error> {
        self.load(false).await?;
        if self.room.lock().await.is_none() {
            return Ok("Signed out".into());
        }
        self.sync_history().await
    }
}

fn refresh_chat_views() {
    exact_app::refresh_many(&["loadMessages", "pageInfo"]);
}

#[cfg(not(target_arch = "wasm32"))]
async fn stage_fd(fd: Option<i32>, dst: std::path::PathBuf) -> Result<u64, Error> {
    blocking(move || -> Result<u64, String> {
        #[cfg(unix)]
        if let Some(raw_fd) = fd {
            use std::os::fd::FromRawFd;
            let mut src = unsafe { std::fs::File::from_raw_fd(raw_fd) };
            let mut out = std::fs::File::create(&dst).map_err(|e| e.to_string())?;
            return std::io::copy(&mut src, &mut out).map_err(|e| e.to_string());
        }
        let _ = (fd, dst);
        Err("picked handle has neither path nor file descriptor".into())
    })
    .await
    .map_err(|e| err("E_FILES", e.message))?
    .map_err(|e| err("E_FILES", e))
}

fn sanitize_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() || cleaned.starts_with('.') {
        "picture.bin".into()
    } else {
        cleaned
    }
}
