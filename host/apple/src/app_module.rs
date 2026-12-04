//! The session's app module on Apple (LLP 1067.000): the Swift half is the
//! app's module artifact, which `ExactKit` loads and owns per session; this
//! half turns a source's long native call into a call to it and takes its
//! answer. It is installed in the source's native slot as the host's
//! handler, so it outlives activations (Q6) and reaches a worker-built
//! instance through the shared slot.
#![allow(unsafe_code)] // One boxed reply crosses the C seam and comes back once.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::ffi::c_void;
use std::sync::{Arc, Mutex};

/// Only a binding observer sends a null answer slot. A native caller always supplies its own slot.
pub fn binding_observer(call: CallFn, ctx: *mut c_void) -> exact_runner::Announce {
    let ctx = ctx as usize;
    std::sync::Arc::new(move |body: &str| {
        call(
            ctx as *mut c_void,
            body.as_ptr(),
            body.len(),
            std::ptr::null_mut(),
        );
    })
}

/// `later(ctx, body, len, reply, generation)`: a long native call's JSON body
/// and its runner generation, on the executor's thread. The host copies the
/// body, dispatches the call to the main thread (Q5) and returns; `reply` is
/// answered exactly once, from any thread, with `exact_app_reply` ([`reply`]).
/// A null body and reply reset the outgoing receiver's registrations on the
/// same queue.
pub type LaterFn = extern "C" fn(*mut c_void, *const u8, usize, *mut c_void, u64);

/// The host's asynchronous door for this session's app module.
/// Keeps the generation for the whole session, across callback installations.
pub(crate) struct Later {
    callback: Option<(LaterFn, usize)>,
    generation: Option<Arc<Mutex<u64>>>,
}

impl Later {
    pub(crate) const fn new() -> Self {
        Self {
            callback: None,
            generation: None,
        }
    }

    pub(crate) fn set(&mut self, call: Option<LaterFn>, ctx: *mut c_void) {
        if let Some((previous, previous_ctx)) = self.callback {
            if call.is_none_or(|call| !std::ptr::fn_addr_eq(previous, call))
                || previous_ctx != ctx as usize
            {
                self.replaced(true);
            }
        }
        self.callback = call.map(|call| {
            self.generation.get_or_insert_with(Default::default);
            (call, ctx as usize)
        });
    }

    pub(crate) fn installed(&self) -> bool {
        self.callback.is_some()
    }

    pub(crate) fn handler(&self) -> Option<exact_runner::NativeHandler> {
        let (call, ctx) = self.callback?;
        let generation = self
            .generation
            .as_ref()
            .expect("installed module generation")
            .clone();
        let expected = *generation.lock().unwrap_or_else(|e| e.into_inner());
        Some(Arc::new(
            move |body: Vec<u8>, reply: exact_runner::Reply| {
                // A late read must not reopen a registration behind the reset signal.
                let current = generation.lock().unwrap_or_else(|e| e.into_inner());
                if *current != expected && is_numbered_read(&body) {
                    drop(current);
                    reply.send(exact_runner::Outcome::Response(exact_runner::Response {
                        status: 200,
                        headers: Vec::new(),
                        body: br#"{"error":"AbortError","message":"registration closed"}"#.to_vec(),
                    }));
                    return;
                }
                let reply = Box::into_raw(Box::new(reply)) as *mut c_void;
                call(
                    ctx as *mut c_void,
                    body.as_ptr(),
                    body.len(),
                    reply,
                    expected,
                );
            },
        ))
    }

    pub(crate) fn replaced(&self, notify: bool) {
        let Some(generation) = &self.generation else {
            return;
        };
        let mut current = generation.lock().unwrap_or_else(|e| e.into_inner());
        *current = current.wrapping_add(1);
        if let Some((call, ctx)) = self.callback.filter(|_| notify) {
            call(
                ctx as *mut c_void,
                std::ptr::null(),
                0,
                std::ptr::null_mut(),
                *current,
            );
        }
    }
}

fn is_numbered_read(body: &[u8]) -> bool {
    use serde_json::Value;
    serde_json::from_slice::<Value>(body).is_ok_and(|request| {
        ["extension", "source"]
            .into_iter()
            .all(|key| request[key].as_str().is_some_and(|name| !name.is_empty()))
            && request["registration"]
                .as_u64()
                .is_some_and(|id| (1..(1 << 53)).contains(&id))
            && request.get("args").is_none_or(Value::is_object)
            && [
                "release",
                "send",
                "view",
                "surface",
                "dispose",
                "cancel",
                "woke",
                "foreground",
                "permissions",
            ]
            .into_iter()
            .all(|key| request.get(key).is_none())
    })
}

/// `call(ctx, body, len, slot)`: a `native.call`'s JSON body, on the
/// source's thread. The host answers it before returning (on the main
/// thread, D4), with `exact_app_answer(slot, …)` ([`answer`]).
pub type CallFn = extern "C" fn(*mut c_void, *const u8, usize, *mut c_void);

/// Where a synchronous call's answer lands: on the caller's stack.
#[derive(Default)]
struct Slot {
    answer: Option<(u32, Vec<u8>)>,
    loading: std::time::Duration,
}

/// The synchronous call for a session's app module behind `call` and `ctx`.
pub fn caller(call: CallFn, ctx: *mut c_void) -> exact_runner::NativeCall {
    let ctx = ctx as usize;
    std::sync::Arc::new(move |body: &[u8]| {
        let mut slot = Slot::default();
        call(
            ctx as *mut c_void,
            body.as_ptr(),
            body.len(),
            &mut slot as *mut Slot as *mut c_void,
        );
        exact_runner::Native::record_library_load(slot.loading);
        match slot.answer {
            Some((200, reply)) => Ok(reply),
            Some((_, message)) => Err(String::from_utf8_lossy(&message).into_owned()),
            None => Err("the app module did not answer the call".into()),
        }
    })
}

/// Answer a synchronous call, before `call` returns: status 200 carries the
/// JSON reply, any other a refusal. `slot` came from a [`CallFn`] call still
/// running; `bytes` is null or valid for `len` bytes. A second answer
/// replaces the first. Status 102 reports library-load seconds before the final answer
/// (LLP 1067.000.001 D7); it does not replace that answer.
pub fn answer(slot: *mut c_void, status: u32, bytes: *const u8, len: usize) {
    if slot.is_null() {
        return;
    }
    let body = if bytes.is_null() || len == 0 {
        Vec::new()
    } else {
        // SAFETY: the caller passes `len` valid bytes for this call.
        unsafe { std::slice::from_raw_parts(bytes, len) }.to_vec()
    };
    // SAFETY: the slot lives on the stack of the `caller` call that is running.
    let slot = unsafe { &mut *(slot as *mut Slot) };
    if status == 102 {
        // An interim load report, in seconds, before the final answer. The C table is unchanged.
        if let Some(seconds) = std::str::from_utf8(&body)
            .ok()
            .and_then(|s| s.parse::<f64>().ok())
        {
            if let Ok(time) = std::time::Duration::try_from_secs_f64(seconds) {
                slot.loading = slot.loading.saturating_add(time);
            }
        }
    } else {
        slot.answer = Some((status, body));
    }
}

/// The status of a refusal that carries an error record (`{"error": name,
/// "message"?}`). It is no HTTP status, so a module that passes a
/// response's status on never sends it by accident.
pub const REFUSED: u32 = 600;

/// Answer one long native call: `status` 200 carries the JSON reply,
/// [`REFUSED`] an error record, which fails the call with an error of its
/// name as a call the runner refuses does (`Outcome::module_refusal`), and
/// any other status a message that fails it. Consumes `reply`, which came
/// from a [`LaterFn`] call and has not been answered; `bytes` is null or
/// valid for `len` bytes. The Swift side calls it once per `later`
/// (`exact_app_reply`, [`app_module_exports!`]).
pub fn reply(reply: *mut c_void, status: u32, bytes: *const u8, len: usize) {
    if reply.is_null() {
        return;
    }
    // SAFETY: the caller hands back the box `handler` made, once.
    let reply = unsafe { Box::from_raw(reply as *mut exact_runner::Reply) };
    let body = if bytes.is_null() || len == 0 {
        Vec::new()
    } else {
        // SAFETY: the caller passes `len` valid bytes for this call.
        unsafe { std::slice::from_raw_parts(bytes, len) }.to_vec()
    };
    let (status, headers) = match status {
        REFUSED => (
            500,
            vec![("content-type".into(), "application/json".into())],
        ),
        _ => (u16::try_from(status).unwrap_or(500), Vec::new()),
    };
    reply.send(exact_runner::Outcome::Response(exact_runner::Response {
        status,
        headers,
        body,
    }));
}

/// A topic's UTF-8 from the C seam: `bytes` is null or valid for `len` bytes.
pub fn text(bytes: *const u8, len: usize) -> String {
    if bytes.is_null() {
        return String::new();
    }
    // SAFETY: the caller passes `len` valid bytes for this call.
    String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(bytes, len) }).into_owned()
}

/// Export the app module's reply from the application's static archive.
#[macro_export]
macro_rules! app_module_exports {
    () => {
        /// Answer one long native call, once (`include/exact.h`).
        #[no_mangle]
        pub extern "C" fn exact_app_reply(
            reply: *mut ::std::ffi::c_void,
            status: u32,
            bytes: *const u8,
            len: usize,
        ) {
            $crate::app_module::reply(reply, status, bytes, len)
        }

        /// Answer a synchronous call, before it returns (`include/exact.h`).
        #[no_mangle]
        pub extern "C" fn exact_app_answer(
            slot: *mut ::std::ffi::c_void,
            status: u32,
            bytes: *const u8,
            len: usize,
        ) {
            $crate::app_module::answer(slot, status, bytes, len)
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    extern "C" fn answer(
        ctx: *mut c_void,
        body: *const u8,
        len: usize,
        reply: *mut c_void,
        _: u64,
    ) {
        assert_eq!(ctx as usize, 7);
        let body = unsafe { std::slice::from_raw_parts(body, len) }.to_vec();
        let reply = reply as usize;
        std::thread::spawn(move || {
            let text = format!("{{\"echo\":{}}}", String::from_utf8(body).unwrap());
            super::reply(reply as *mut c_void, 200, text.as_ptr(), text.len());
        });
    }

    extern "C" fn now(ctx: *mut c_void, body: *const u8, len: usize, slot: *mut c_void) {
        assert_eq!(ctx as usize, 9);
        let body = unsafe { std::slice::from_raw_parts(body, len) };
        if body == b"refuse" {
            let text = b"refused";
            return super::answer(slot, 500, text.as_ptr(), text.len());
        }
        let text = format!("{{\"now\":{}}}", String::from_utf8_lossy(body));
        super::answer(slot, 200, text.as_ptr(), text.len());
    }

    extern "C" fn silent(_: *mut c_void, _: *const u8, _: usize, _: *mut c_void) {}

    /// Answers the body with the status its context names.
    extern "C" fn refuse(
        status: *mut c_void,
        body: *const u8,
        len: usize,
        reply: *mut c_void,
        _: u64,
    ) {
        super::reply(reply, status as usize as u32, body, len);
    }

    fn handler(later: LaterFn, ctx: usize) -> exact_runner::NativeHandler {
        let mut module = Later::new();
        module.set(Some(later), ctx as *mut c_void);
        module.handler().unwrap()
    }

    #[test]
    fn detaching_or_changing_the_receiver_resets_the_outgoing_adapter() {
        thread_local! {
            static CALLS: std::cell::RefCell<Vec<(usize, Option<serde_json::Value>)>> = Default::default();
        }
        extern "C" fn receive(
            ctx: *mut c_void,
            body: *const u8,
            len: usize,
            reply: *mut c_void,
            _: u64,
        ) {
            let request = if reply.is_null() {
                assert!(body.is_null());
                assert_eq!(len, 0);
                None
            } else {
                let bytes = unsafe { std::slice::from_raw_parts(body, len) };
                let request = serde_json::from_slice(bytes).unwrap();
                super::reply(reply, 200, b"{}".as_ptr(), 2);
                Some(request)
            };
            CALLS.with(|calls| calls.borrow_mut().push((ctx as usize, request)));
        }

        let mut first_receiver = 0u8;
        let mut second_receiver = 0u8;
        let first = std::ptr::from_mut(&mut first_receiver).cast();
        let second = std::ptr::from_mut(&mut second_receiver).cast();
        let mut module = Later::new();
        module.set(Some(receive), first);
        let old = module.handler().unwrap();
        module.set(None, std::ptr::null_mut());
        module.replaced(true);
        module.set(Some(receive), first);
        module.set(Some(receive), first);
        let attached = module.handler().unwrap();
        module.set(Some(receive), second);

        let (tx, rx) = mpsc::channel();
        for handler in [&old, &attached] {
            let tx = tx.clone();
            handler(
                br#"{"extension":"fixture","source":"read","registration":7}"#.to_vec(),
                exact_runner::Reply::new(move |answer| tx.send(answer).unwrap()),
            );
            let exact_runner::Outcome::Response(response) = rx.try_recv().unwrap() else {
                panic!("the obsolete read must answer JSON");
            };
            let body: serde_json::Value = serde_json::from_slice(&response.body).unwrap();
            assert_eq!(body["error"], "AbortError");
        }
        assert_eq!(
            CALLS.with(std::cell::RefCell::take),
            [(first as usize, None), (first as usize, None)]
        );
        assert!(!is_numbered_read(
            br#"{"extension":"fixture","source":"read","registration":7,"args":[]}"#
        ));
    }

    #[test]
    fn later_forwards_exact_json_bytes_and_passes_runner_generation_separately() {
        thread_local! {
            static DELIVERED: std::cell::RefCell<Vec<(Vec<u8>, u64)>> = Default::default();
        }
        extern "C" fn record(
            _: *mut c_void,
            body: *const u8,
            len: usize,
            reply: *mut c_void,
            generation: u64,
        ) {
            if reply.is_null() {
                assert!(body.is_null());
                assert_eq!(len, 0);
                return;
            }
            let bytes = unsafe { std::slice::from_raw_parts(body, len) }.to_vec();
            DELIVERED.with(|log| log.borrow_mut().push((bytes.clone(), generation)));
            super::reply(reply, 200, bytes.as_ptr(), bytes.len());
        }

        // Deterministic PRNG producing raw JSON payloads across precision edges,
        // large integers, signed zero, exponents, deep nesting, non-ASCII,
        // duplicate keys, and insignificant whitespace.
        struct Rng(u64);
        impl Rng {
            fn next(&mut self) -> u64 {
                self.0 = self
                    .0
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                self.0
            }
            fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
                &items[(self.next() as usize) % items.len()]
            }
            fn ws(&mut self) -> &'static str {
                self.pick(&["", " ", "  ", "\t", "\n ", "\r\n\t"])
            }
            fn value(&mut self, depth: usize) -> String {
                const ATOMS: &[&str] = &[
                    "0.10000000000000005",
                    "0.10000000000000003",
                    "0.30000000000000004",
                    "0.1000000000000000055511151231257827021181583404541015625",
                    "1.7976931348623157e308",
                    "2.2250738585072014e-308",
                    "5e-324",
                    "9007199254740991",
                    "9007199254740992",
                    "9007199254740993",
                    "18446744073709551615",
                    "-9223372036854775808",
                    "999999999999999999999999999999",
                    "-0",
                    "-0.0",
                    "-0e0",
                    "1e0",
                    "1E+05",
                    "0.00e-00",
                    "1.000000",
                    "\"caf\\u00e9\"",
                    "\"café\"",
                    "\"cafe\u{0301}\"",
                    "\"🧪日本語\\n\\t\\\"\\\\\\/\"",
                    "true",
                    "false",
                    "null",
                ];
                if depth == 0 {
                    return (*self.pick(ATOMS)).to_owned();
                }
                match self.next() % 5 {
                    0 | 1 => (*self.pick(ATOMS)).to_owned(),
                    2 => {
                        let count = (self.next() as usize % 3) + 1;
                        let mut parts = Vec::with_capacity(count);
                        for _ in 0..count {
                            parts.push(format!(
                                "{}{}{}",
                                self.ws(),
                                self.value(depth - 1),
                                self.ws()
                            ));
                        }
                        format!("[{}]", parts.join(","))
                    }
                    3 => {
                        // Duplicate keys and non-ASCII keys alongside nested values.
                        let keys = [
                            "\"dup\"",
                            "\"key\"",
                            "\"café\"",
                            "\"e\u{0301}\"",
                            "\"z\"",
                            "\"a\"",
                        ];
                        let k1 = *self.pick(&keys);
                        let k2 = if self.next().is_multiple_of(2) {
                            k1
                        } else {
                            *self.pick(&keys)
                        };
                        format!(
                            "{{{ws1}{k1}{ws2}:{ws3}{v1}{ws4},{ws5}{k2}{ws6}:{ws7}{v2}{ws8}}}",
                            ws1 = self.ws(),
                            ws2 = self.ws(),
                            ws3 = self.ws(),
                            v1 = self.value(depth - 1),
                            ws4 = self.ws(),
                            ws5 = self.ws(),
                            ws6 = self.ws(),
                            ws7 = self.ws(),
                            v2 = self.value(depth - 1),
                            ws8 = self.ws(),
                        )
                    }
                    _ => format!("{{\"nested\":{}}}", self.value(depth - 1)),
                }
            }
        }

        let mut deep = String::from("0.10000000000000005");
        for i in 0..64u32 {
            deep = if i.is_multiple_of(2) {
                format!("{{\"d\":{deep}}}")
            } else {
                format!("[{deep}]")
            };
        }

        let mut rng = Rng(0x5EED_1583_u64);
        let mut cases: Vec<(Vec<u8>, bool)> = vec![
            (
                br#"{"extension":"notifications","send":"setAppBadge","args":{"contents":0.10000000000000005},"origin":"app","request":1}"#.to_vec(),
                false,
            ),
            (
                format!(
                    r#"{{"extension":"fixture","send":"deep","request":1,"args":{{"deep":{deep},"dup":1,"dup":-0.0}}}}"#
                )
                .into_bytes(),
                false,
            ),
            (
                br#"{ "operation":"save", "request":1, "cancel":1, "n": 0.10000000000000005 }"#
                    .to_vec(),
                false,
            ),
            (
                br#"{"extension":"fixture","source":"read","registration":7,"args":{"n":0.10000000000000005}}"#
                    .to_vec(),
                true,
            ),
        ];
        for i in 0..160u64 {
            let args = format!(
                "{{{}\"v\":{},\"v\":{}}}",
                rng.ws(),
                rng.value(3),
                rng.value(2),
            );
            let req = (i % 7) + 1;
            let body = match i % 6 {
                0 => format!(
                    "{}{{\"extension\":\"notifications\",\"send\":\"setAppBadge\",\"request\":{req},\"args\":{args}}}{}",
                    rng.ws(),
                    rng.ws(),
                ),
                1 => format!(
                    "{}{{\"extension\":\"fixture\",\"cancel\":{req},\"extra\":{args}}}{}",
                    rng.ws(),
                    rng.ws(),
                ),
                2 => format!(
                    "{}{{\"extension\":\"fixture\",\"source\":\"watch\",\"args\":{args}}}{}",
                    rng.ws(),
                    rng.ws(),
                ),
                3 => format!(
                    "{}{{\"extension\":\"fixture\",\"release\":\"watch\",\"args\":{args}}}{}",
                    rng.ws(),
                    rng.ws(),
                ),
                4 => format!(
                    "{}{{\"operation\":\"save\",\"request\":{req},\"args\":{args}}}{}",
                    rng.ws(),
                    rng.ws(),
                ),
                _ => format!(
                    "{}{{\"extension\":\"fixture\",\"source\":\"read\",\"registration\":{req},\"args\":{args}}}{}",
                    rng.ws(),
                    rng.ws(),
                ),
            };
            cases.push((body.into_bytes(), i % 6 == 5));
        }

        let mut module = Later::new();
        module.set(Some(record), std::ptr::null_mut());
        let outgoing = module.handler().unwrap();
        let dispatch = |handler: &exact_runner::NativeHandler, body: &[u8]| {
            DELIVERED.with(|log| log.borrow_mut().clear());
            let (tx, rx) = mpsc::channel();
            handler(
                body.to_vec(),
                exact_runner::Reply::new(move |answer| tx.send(answer).unwrap()),
            );
            let exact_runner::Outcome::Response(response) = rx.try_recv().unwrap() else {
                panic!("the callback must echo the request");
            };
            let recorded = DELIVERED.with(std::cell::RefCell::take);
            (response.body, recorded)
        };

        // On the live generation, every payload passes through byte-for-byte intact.
        for (body, _) in &cases {
            let (echoed, recorded) = dispatch(&outgoing, body);
            assert_eq!(echoed, *body);
            assert_eq!(recorded, [(body.clone(), 0)]);
        }

        module.replaced(true);
        let current = module.handler().unwrap();

        // After replacement, the current generation delivers every payload untouched with generation 1,
        // and the outgoing handler still delivers non-numbered-read payloads untouched with generation 0.
        for (body, numbered_read) in &cases {
            let (echoed, recorded) = dispatch(&current, body);
            assert_eq!(echoed, *body);
            assert_eq!(recorded, [(body.clone(), 1)]);

            if !numbered_read {
                let (echoed, recorded) = dispatch(&outgoing, body);
                assert_eq!(echoed, *body);
                assert_eq!(recorded, [(body.clone(), 0)]);
            }
        }
    }

    #[test]
    fn a_refusals_error_record_rejects_as_the_runners_refusal_does_and_a_message_stays_one() {
        let refused = |status: u32, refusal: &str| {
            let (tx, rx) = mpsc::channel();
            handler(refuse, status as usize)(
                refusal.into(),
                exact_runner::Reply::new(move |o| tx.send(o).unwrap()),
            );
            rx.recv().unwrap()
        };
        assert_eq!(
            refused(600, r#"{"error":"NotSupportedError"}"#),
            exact_runner::Outcome::module_refusal("NotSupportedError", None)
        );
        assert_eq!(
            refused(600, r#"{"error":"NotSupportedError","message":"no image"}"#),
            exact_runner::Outcome::module_refusal("NotSupportedError", Some("no image"))
        );
        // A module's own message that reads as a record is still its message.
        let message = r#"{"error":"Offline","message":"retry"}"#;
        assert_eq!(
            refused(500, message),
            exact_runner::Outcome::Response(exact_runner::Response {
                status: 500,
                headers: Vec::new(),
                body: message.into(),
            })
        );
    }

    #[test]
    fn a_call_answers_on_the_callers_thread_or_refuses() {
        let call = caller(now, 9 as *mut c_void);
        assert_eq!(call(b"1").unwrap(), br#"{"now":1}"#);
        assert_eq!(call(b"refuse").unwrap_err(), "refused");
        let silent = caller(silent, 9 as *mut c_void);
        assert!(silent(b"1").unwrap_err().contains("did not answer"));
    }

    extern "C" fn loaded(_: *mut c_void, _: *const u8, _: usize, slot: *mut c_void) {
        for report in [b"1.3".as_slice(), b"NaN", b"-1", b"invalid"] {
            super::answer(slot, 102, report.as_ptr(), report.len());
        }
        super::answer(slot, 200, b"{}".as_ptr(), 2);
    }

    #[test]
    fn a_load_report_preserves_the_answer_and_reaches_only_the_callers_clock() {
        let before = exact_runner::Native::library_load_time();
        assert_eq!(caller(loaded, std::ptr::null_mut())(b"{}").unwrap(), b"{}");
        assert_eq!(
            exact_runner::Native::library_load_time() - before,
            std::time::Duration::from_millis(1300)
        );
        std::thread::spawn(|| {
            assert_eq!(
                exact_runner::Native::library_load_time(),
                std::time::Duration::ZERO
            )
        })
        .join()
        .unwrap();
    }

    #[test]
    fn a_long_call_reaches_the_app_module_and_its_answer_comes_back_once() {
        let handler = handler(answer, 7);
        let (tx, rx) = mpsc::channel();
        handler(
            br#"{"op":"status"}"#.to_vec(),
            exact_runner::Reply::new(move |o| tx.send(o).unwrap()),
        );
        match rx.recv().unwrap() {
            exact_runner::Outcome::Response(r) => {
                assert_eq!(r.status, 200);
                assert_eq!(r.body, br#"{"echo":{"op":"status"}}"#);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn c_header_abi_version_tracks_five_argument_later_callback() {
        let header = include_str!("../include/exact.h");
        let version: u32 = header
            .lines()
            .find_map(|line| line.trim().strip_prefix("#define EXACT_ABI_VERSION"))
            .and_then(|rest| rest.trim().parse().ok())
            .expect("exact.h declares EXACT_ABI_VERSION");
        assert!(
            header.contains(
                "typedef void (*ExactAppLaterFn)(void *ctx, const uint8_t *body, size_t len, void *reply, uint64_t generation);"
            ),
            "exact.h must declare the 5-argument ExactAppLaterFn"
        );
        assert!(
            version >= 25,
            "EXACT_ABI_VERSION must be at least 25 for the 5-argument ExactAppLaterFn, got {version}"
        );
    }
}
