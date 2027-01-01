//! The records of a batch (LLP 1279.000 D3).
use crate::{
    net_ops::{
        decode_net_work, encode_http_stream_event, encode_transfer_event, encode_ws_event,
        HttpStreamEvent, NetWork, TransferEventWire, WsEventWire,
    },
    service_ops::{
        decode_service_work, encode_clock_record, encode_package_event, encode_service_reply,
        ClockSample, FileChangeEvent, LifeEvent, PackageEvent, ServiceReply, ServiceWork,
        StreamKind,
    },
    Reply, ReplyFailure, Request, Table, Timeout,
};
use exact_library_abi::{self as abi, event, stream_kind, work};
use exact_plan::Value;

/// Value tags in the plan's value encoding.
const NUMBER: u8 = 0;
const BOOL: u8 = 1;
const TEXT: u8 = 2;
const LIST: u8 = 6;

/// How many queued inbox messages the carrier drains into one event batch before yielding to
/// `turn` so a steady stream of events does not starve the library. Native batches have no
/// record-count or byte-size limit.
const DRAIN_CHUNK: u32 = 4096;

/// A batch of events, encoded in place as they arrive.
#[derive(Default)]
pub(crate) struct Events {
    count: u32,
    records: Vec<u8>,
    views: Vec<(u64, Table)>,
}

impl Events {
    fn begin(&mut self, kind: u8, fields: u32) {
        if self.records.is_empty() {
            self.records.extend_from_slice(&[LIST, 0, 0, 0, 0]);
        }
        self.count += 1;
        self.records[1..5].copy_from_slice(&self.count.to_le_bytes());
        self.list(fields + 1);
        self.whole(u64::from(kind));
    }

    fn list(&mut self, length: u32) {
        self.records.push(LIST);
        self.records.extend_from_slice(&length.to_le_bytes());
    }

    fn bool(&mut self, value: bool) {
        self.records.extend_from_slice(&[BOOL, u8::from(value)]);
    }

    fn text(&mut self, value: &str) {
        let length = u32::try_from(value.len()).expect("a value of at most 4 GB");
        self.records.push(TEXT);
        self.records.extend_from_slice(&length.to_le_bytes());
        self.records.extend_from_slice(value.as_bytes());
    }

    fn whole(&mut self, n: u64) {
        self.records.push(NUMBER);
        self.records.extend_from_slice(&(n as f64).to_le_bytes());
    }

    /// Writes the place of a view.
    fn view(&mut self, handle: u64, table: Table) {
        self.whole(self.views.len() as u64);
        self.views.push((handle, table));
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn is_chunk_ready(&self) -> bool {
        self.count >= DRAIN_CHUNK
    }

    pub fn opened(&mut self, after_failure: bool) {
        self.begin(event::OPENED, 1);
        self.bool(after_failure);
    }

    /// `args` is one encoded list.
    pub fn call(&mut self, id: u64, source: &str, args: &[u8], tables: Vec<(u64, Table)>) {
        self.begin(event::CALL, 4);
        self.whole(id);
        self.text(source);
        self.records.extend_from_slice(args);
        self.list(tables.len() as u32);
        for (handle, table) in tables {
            self.view(handle, table);
        }
    }

    pub fn dropped(&mut self, id: u64) {
        self.begin(event::DROPPED, 1);
        self.whole(id);
    }

    pub fn reply(&mut self, request: u64, reply: Result<Reply, ReplyFailure>, handle: u64) {
        match reply {
            Ok(Reply {
                status,
                headers,
                body,
            }) => {
                self.begin(event::REPLY, 4);
                self.whole(request);
                self.whole(u64::from(status));
                self.list(headers.len() as u32);
                for (name, value) in &headers {
                    self.list(2);
                    self.text(name);
                    self.text(value);
                }
                self.view(handle, body);
            }
            Err(ReplyFailure { kind, reason }) => {
                self.begin(event::REPLY_FAILED, 3);
                self.whole(request);
                self.text(&reason);
                self.whole(u64::from(kind));
            }
        }
    }

    pub fn kept(&mut self, handle: u64, kept: bool) {
        self.begin(event::KEPT, 2);
        self.whole(handle);
        self.bool(kept);
    }

    pub fn timer_fired(&mut self, timer_id: u64) {
        self.begin(event::TIMER_FIRED, 1);
        self.whole(timer_id);
    }

    pub fn life(&mut self, life: LifeEvent) {
        self.begin(event::LIFE, 2);
        self.whole(u64::from(life.kind));
        self.whole(life.task_id);
    }

    pub fn file_changed(&mut self, change: FileChangeEvent) {
        self.begin(event::FILE_CHANGED, 3);
        self.whole(change.watch_id);
        self.whole(u64::from(change.kind));
        self.text(&change.path);
    }

    pub fn package_event(&mut self, ev: PackageEvent, last_handle: &mut u64) {
        let mut add_view = |table: Table| {
            *last_handle += 1;
            let place = self.views.len() as u64;
            self.views.push((*last_handle, table));
            place
        };
        let encoded = encode_package_event(ev, &mut add_view);
        self.push_encoded_record(&encoded);
    }

    pub fn stream_demand(&mut self, call: u64, credits: u32) {
        self.begin(event::STREAM_DEMAND, 2);
        self.whole(call);
        self.whole(u64::from(credits));
    }

    pub fn service_reply(&mut self, request: u64, reply: ServiceReply, last_handle: &mut u64) {
        let mut add_view = |table: Table| {
            *last_handle += 1;
            let place = self.views.len() as u64;
            self.views.push((*last_handle, table));
            place
        };
        let encoded = encode_service_reply(request, reply, &mut add_view);
        self.push_encoded_record(&encoded);
    }

    pub fn http_stream(&mut self, request: u64, ev: HttpStreamEvent, last_handle: &mut u64) {
        if let HttpStreamEvent::Chunk { bytes, done } = ev {
            self.begin(event::HTTP_CHUNK, 3);
            self.whole(request);
            self.optional_view(bytes, last_handle);
            self.bool(done);
        } else {
            self.push_encoded_record(&encode_http_stream_event(request, ev));
        }
    }

    fn optional_view(&mut self, bytes: Option<Table>, last_handle: &mut u64) {
        if let Some(table) = bytes {
            self.records.push(5);
            *last_handle += 1;
            self.view(*last_handle, table);
        } else {
            self.records.push(4);
        }
    }

    pub fn transfer_event(&mut self, ev: TransferEventWire) {
        let encoded = encode_transfer_event(ev);
        self.push_encoded_record(&encoded);
    }

    pub fn ws_event(&mut self, socket: u64, ev: WsEventWire, last_handle: &mut u64) {
        let mut message = |kind: u8, payload| {
            self.begin(event::WS_MESSAGE, 3);
            self.whole(socket);
            self.whole(kind.into());
            self.optional_view(payload, last_handle);
        };
        match ev {
            WsEventWire::Message { kind, payload } => message(kind, payload),
            WsEventWire::Messages(frames) => {
                for (kind, payload) in frames {
                    message(kind, payload);
                }
            }
            other => self.push_encoded_record(&encode_ws_event(socket, other)),
        }
    }

    pub fn prepend_clock(&mut self, sample: ClockSample) {
        let encoded = encode_clock_record(sample);
        if self.records.is_empty() {
            self.records.extend_from_slice(&[LIST, 0, 0, 0, 0]);
        }
        let mut combined = Vec::with_capacity(self.records.len() + encoded.len());
        combined.push(LIST);
        self.count += 1;
        combined.extend_from_slice(&self.count.to_le_bytes());
        combined.extend_from_slice(&encoded);
        combined.extend_from_slice(&self.records[5..]);
        self.records = combined;
    }

    fn push_encoded_record(&mut self, encoded: &[u8]) {
        if self.records.is_empty() {
            self.records.extend_from_slice(&[LIST, 0, 0, 0, 0]);
        }
        self.count += 1;
        self.records[1..5].copy_from_slice(&self.count.to_le_bytes());
        self.records.extend_from_slice(encoded);
    }

    pub fn viewed(&self, handle: u64) -> Option<&Table> {
        // A later view has a higher handle.
        let at = self.views.binary_search_by_key(&handle, |view| view.0);
        at.ok().map(|at| &self.views[at].1)
    }

    /// Run `turn` with the batch, which is valid until it returns.
    pub fn with<T>(&self, turn: impl FnOnce(&abi::Batch) -> T) -> T {
        const EMPTY_LIST: [u8; 5] = [LIST, 0, 0, 0, 0];
        let records = match self.records.is_empty() {
            true => &EMPTY_LIST[..],
            false => &self.records[..],
        };
        let views: Vec<_> = (self.views.iter())
            .map(|(handle, table)| abi::View {
                handle: *handle,
                bytes: bytes(table.bytes()),
            })
            .collect();
        turn(&abi::Batch {
            records: bytes(records),
            views: views.as_ptr(),
            view_count: views.len(),
        })
    }
}

fn bytes(bytes: &[u8]) -> abi::Bytes {
    abi::Bytes {
        data: bytes.as_ptr(),
        length: bytes.len(),
    }
}

pub(crate) enum Work {
    /// The value is encoded in the plan's value encoding.
    Answer(u64, Vec<u8>),
    /// A table answer from `work.views[place]` (borrowed without a copy when handle != 0).
    AnswerView(u64, Table),
    /// A table answer reusing a handle Exact already holds in this turn or `kept`.
    AnswerHandle(u64, u64),
    Fail(u64, String, String),
    Send(u64, u64, Request),
    Keep(u64),
    Release(u64),
    Again,
    Reopen,
    StreamOpen {
        call: u64,
        kind: StreamKind,
    },
    StreamEmit(u64, Vec<u8>),
    StreamEmitView(u64, Table, bool),
    StreamEmitHandle(u64, u64, bool),
    StreamEnd(u64),
    Refresh(Vec<String>),
    Service(ServiceWork),
    Net(NetWork),
}

/// Takes ownership of a turn's work batch before `release`: copies records and handle-0 views,
/// and borrows nonzero-handle views without copying until `drop_view(handle)` runs.
///
/// Every nonzero-handle view in a valid `batch.views` array is wrapped in a `Table` even if a
/// later field in the batch is invalid, so refusing a batch still calls `drop_view` once for each
/// of them and never leaks. Two views can share a handle: a library that counts references gives
/// each view one.
///
/// # Safety
/// Each non-null address in `batch` holds as many bytes as it says, and any nonzero view handle
/// remains valid immutable memory until `drop_view(handle)` is called.
pub(crate) unsafe fn copied(
    batch: &abi::Batch,
    drop_view: Option<unsafe extern "C" fn(u64)>,
) -> Result<(Vec<u8>, Vec<Table>), &'static str> {
    let check_bytes = |from: &abi::Bytes| -> Result<(*const u8, usize), &'static str> {
        if from.length > isize::MAX as usize {
            return Err("bytes length exceeds addressable memory");
        }
        match (from.length, from.data.is_null()) {
            (0, _) => Ok((std::ptr::null(), 0)),
            (_, true) => Err("bytes without an address"),
            (length, false) => Ok((from.data, length)),
        }
    };

    let mut error: Option<&'static str> = None;
    let max_views = (isize::MAX as usize) / size_of::<abi::View>();
    let mut views = Vec::new();
    if batch.view_count > max_views {
        error = Some("views count exceeds addressable memory");
    } else if batch.view_count > 0 && (batch.views.is_null() || !batch.views.is_aligned()) {
        error = Some("views without an address");
    } else if batch.view_count > 0 {
        views.reserve(batch.view_count);
        for at in 0..batch.view_count {
            // SAFETY: caller's `views` array is aligned and in bounds.
            let view = unsafe { &*batch.views.add(at) };
            if view.handle != 0 {
                let Some(drop_fn) = drop_view else {
                    error.get_or_insert("a view in work with a handle without drop_view");
                    continue;
                };
                match check_bytes(&view.bytes) {
                    Ok((data, length)) => {
                        // SAFETY: caller guarantees borrowed view memory until `drop_fn(handle)`.
                        views.push(unsafe { Table::borrowed(data, length, view.handle, drop_fn) });
                    }
                    Err(why) => {
                        error.get_or_insert(why);
                        // Still register the handle so `drop_fn(handle)` runs when `views` drops.
                        views.push(unsafe {
                            Table::borrowed(std::ptr::null(), 0, view.handle, drop_fn)
                        });
                    }
                }
            } else if error.is_none() {
                match check_bytes(&view.bytes) {
                    Ok((_, 0)) => views.push(Table::new(&[])),
                    Ok((data, length)) => {
                        // SAFETY: non-null and length checked above.
                        let slice = unsafe { std::slice::from_raw_parts(data, length) };
                        views.push(Table::new(slice));
                    }
                    Err(why) => {
                        error = Some(why);
                    }
                }
            }
        }
    }

    if let Some(why) = error {
        // Dropping `views` here calls `drop_view` once for every view with a handle.
        return Err(why);
    }

    let (rec_data, rec_len) = check_bytes(&batch.records)?;
    let records = if rec_len == 0 {
        Vec::new()
    } else {
        // SAFETY: non-null and length checked above.
        unsafe { std::slice::from_raw_parts(rec_data, rec_len) }.to_vec()
    };
    Ok((records, views))
}

/// Reads the records of a turn's work.
pub(crate) fn work(records: &[u8], views: &[Table]) -> Result<Vec<Work>, String> {
    if records.is_empty() {
        return Ok(Vec::new());
    }
    let batch = Value::from_bytes(records).map_err(|error| format!("{error:?}"))?;
    let Value::List(records) = batch else {
        return Err("the work is not a list".into());
    };
    let read = |record| one(record, views).ok_or_else(|| format!("a record is wrong: {record:?}"));
    records.iter().map(read).collect()
}

fn whole(value: &Value) -> Option<u64> {
    match value {
        Value::Number(n) if *n >= 0.0 && *n < 9e15 && n.fract() == 0.0 => Some(*n as u64),
        _ => None,
    }
}

fn headers_of(value: &Value) -> Option<Vec<(String, String)>> {
    let Value::List(pairs) = value else {
        return None;
    };
    let pair = |entry: &Value| match entry {
        Value::List(fields) => match &fields[..] {
            [name, value] => Some((name.as_str()?.to_owned(), value.as_str()?.to_owned())),
            _ => None,
        },
        _ => None,
    };
    pairs.iter().map(pair).collect()
}

fn one(record: &Value, views: &[Table]) -> Option<Work> {
    let Value::List(record) = record else {
        return None;
    };
    let [kind, fields @ ..] = &record[..] else {
        return None;
    };
    let text = |value: &Value| value.as_str().map(str::to_owned);
    Some(match (u8::try_from(whole(kind)?).ok()?, fields) {
        (work::ANSWER, [call, value]) => Work::Answer(whole(call)?, value.to_bytes()),
        (work::ANSWER_VIEW, [call, place]) => {
            let table = views.get(usize::try_from(whole(place)?).ok()?)?.clone();
            Work::AnswerView(whole(call)?, table)
        }
        (work::ANSWER_HANDLE, [call, handle]) => Work::AnswerHandle(whole(call)?, whole(handle)?),
        (work::FAIL, [call, code, message]) => {
            Work::Fail(whole(call)?, text(code)?, text(message)?)
        }
        (work::SEND, [call, request, method, url, headers, body, timeout]) => {
            let headers = headers_of(headers)?;
            let body = match body {
                Value::Option(None) => None,
                Value::Option(Some(at)) => {
                    Some(views.get(usize::try_from(whole(at)?).ok()?)?.clone())
                }
                _ => return None,
            };
            let timeout = match timeout {
                Value::Option(None) => Timeout::Idle,
                Value::Option(Some(ms)) => match whole(ms)? {
                    0 => Timeout::None,
                    ms => Timeout::LimitMs(ms),
                },
                _ => return None,
            };
            let (method, url) = (text(method)?, text(url)?);
            Work::Send(
                whole(call)?,
                whole(request)?,
                Request {
                    method,
                    url,
                    headers,
                    body,
                    timeout,
                },
            )
        }
        (work::KEEP, [handle]) => Work::Keep(whole(handle)?),
        (work::RELEASE, [handle]) => Work::Release(whole(handle)?),
        (work::AGAIN, []) => Work::Again,
        (work::REOPEN, []) => Work::Reopen,
        (work::STREAM_OPEN, [call, kind, capacity]) => {
            let kind_u8 = u8::try_from(whole(kind)?).ok()?;
            let cap = u32::try_from(whole(capacity)?).ok()?;
            let kind = match kind_u8 {
                stream_kind::LATEST => StreamKind::Latest,
                stream_kind::EVERY => {
                    if cap == 0 {
                        return None;
                    }
                    StreamKind::Every { capacity: cap }
                }
                _ => return None,
            };
            Work::StreamOpen {
                call: whole(call)?,
                kind,
            }
        }
        (work::STREAM_EMIT, [call, value]) => Work::StreamEmit(whole(call)?, value.to_bytes()),
        (work::STREAM_EMIT_VIEW, [call, place, Value::Bool(is_bytes)]) => {
            let table = views.get(usize::try_from(whole(place)?).ok()?)?.clone();
            Work::StreamEmitView(whole(call)?, table, *is_bytes)
        }
        (work::STREAM_EMIT_HANDLE, [call, handle, Value::Bool(is_bytes)]) => {
            Work::StreamEmitHandle(whole(call)?, whole(handle)?, *is_bytes)
        }
        (work::STREAM_END, [call]) => Work::StreamEnd(whole(call)?),
        (work::REFRESH, [Value::List(names)]) => {
            let mut list = Vec::with_capacity(names.len());
            for item in names {
                list.push(text(item)?);
            }
            Work::Refresh(list)
        }
        (kind, fields) => {
            if let Some(svc) = decode_service_work(kind, fields, views) {
                Work::Service(svc)
            } else {
                Work::Net(decode_net_work(kind, fields, views)?)
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "C" fn release(handle: u64) {
        // SAFETY: the test gives the address of a cell that it keeps alive.
        let references = unsafe { &*(handle as usize as *const std::sync::atomic::AtomicUsize) };
        references.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }

    #[test]
    fn each_view_of_a_shared_table_is_released_once() {
        let references = std::sync::atomic::AtomicUsize::new(2);
        let bytes = abi::Bytes {
            data: [1u8; 4].as_ptr(),
            length: 4,
        };
        let view = || abi::View {
            handle: std::ptr::from_ref(&references) as usize as u64,
            bytes,
        };
        let views = [view(), view()];
        let batch = abi::Batch {
            records: abi::Bytes {
                data: std::ptr::null(),
                length: 0,
            },
            views: views.as_ptr(),
            view_count: 2,
        };
        // SAFETY: the bytes and the cell outlive the tables.
        let (_, mut tables) = unsafe { copied(&batch, Some(release)) }.unwrap();
        tables.pop();
        assert_eq!(references.load(std::sync::atomic::Ordering::SeqCst), 1);
        tables.pop();
        assert_eq!(references.load(std::sync::atomic::Ordering::SeqCst), 0);
    }
}
