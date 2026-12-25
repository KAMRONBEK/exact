//! One stateless call in the extension. It has no access to a window or account.
use exact_js_api::{CallSignature, EngineConfig};
use exact_js_ibex::IbexRuntime;
use exact_js_value::Shape;
use exact_plan::Value;
use std::ffi::{c_char, CStr};
use std::{slice, str};

const REFUSED: u8 = 0;
const DONE: u8 = 1;
const SEND: u8 = 2;
/// The most bytes of the line that the sheet shows.
const LINE: usize = 1024;

/// The characters of a header name (RFC 9110, section 5.6.2).
fn token(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte)
}

/// Writes the URL and each header name and value on its own line, then an empty line and the body.
fn request(value: &Value) -> Option<String> {
    let Value::Record(fields) = value else {
        return None;
    };
    let [url, headers, body] = &fields[..] else {
        return None;
    };
    let line = |value: &Value| {
        let text = value.as_str()?;
        let plain = !text.is_empty() && !text.contains(char::is_control);
        plain.then(|| text.to_owned())
    };
    let mut lines = vec![line(url)?];
    if let Value::Option(Some(headers)) = headers {
        let Value::List(headers) = &**headers else {
            return None;
        };
        for header in headers.iter() {
            let Value::Record(pair) = header else {
                return None;
            };
            let [name, value] = &pair[..] else {
                return None;
            };
            lines.push(line(name).filter(|name| name.bytes().all(token))?);
            lines.push(line(value)?);
        }
    }
    Some(format!("{}\n\n{}", lines.join("\n"), body.as_str()?))
}

fn handle(
    bytes: &[u8],
    name: &str,
    field: &str,
    text: &str,
    timeout: u64,
    answer: Option<(u16, &str)>,
) -> Option<(u8, String)> {
    let text_field = |name: &str| (name.into(), Shape::String);
    let header = Shape::Record(vec![text_field("name"), text_field("value")].into());
    let headers = Shape::Option(Shape::List(header.into()).into());
    let sent = vec![
        text_field("url"),
        ("headers".into(), headers),
        text_field("body"),
    ];
    let answered = vec![("status".into(), Shape::Number), text_field("body")];
    let signature = CallSignature {
        args: vec![
            Shape::Record(vec![text_field(field)].into()),
            Shape::Option(Shape::Record(answered.into()).into()),
        ],
        result: Some(Shape::Record(
            vec![
                text_field("outcome"),
                ("message".into(), Shape::Option(Shape::String.into())),
                (
                    "request".into(),
                    Shape::Option(Shape::Record(sent.into()).into()),
                ),
            ]
            .into(),
        )),
    };
    let config = EngineConfig {
        memory_limit_bytes: 8 << 20,
        runaway_timeout_ms: timeout,
        grant_limit: Some(Default::default()),
        ..Default::default()
    };
    let mut runtime = IbexRuntime::from_bytecode(
        "share.ibc",
        bytes.to_vec(),
        [(name.to_owned(), signature)].into(),
        config,
    )
    .ok()?;
    let answer = answer.map(|(status, body)| {
        Value::record(vec![Value::Number(status.into()), body.into()]).into()
    });
    let args = [Value::record(vec![text.into()]), Value::Option(answer)];
    let Value::Record(reply) = runtime.call(name, &args).ok()? else {
        return None;
    };
    let (outcome, line) = match &reply[..] {
        [outcome, Value::Option(Some(line)), _] => (outcome.as_str()?, line.as_str()?),
        [outcome, _, Value::Option(Some(sent))] if outcome.as_str()? == "send" => {
            return Some((SEND, request(sent)?));
        }
        _ => return None,
    };
    let outcome = match outcome {
        "done" => DONE,
        "refused" => REFUSED,
        _ => return None,
    };
    if line.len() > LINE
        || line.trim().is_empty()
        || line.contains(char::is_control)
        || line.contains(['\u{2028}', '\u{2029}'])
    {
        return None;
    }
    Some((outcome, line.into()))
}

/// Return the length of the line or the request, or zero to open the action route.
/// A status of zero is the first call.
///
/// # Safety
/// The input spans are readable, the names are C strings, and the output
/// span and outcome are writable and disjoint from the inputs.
#[no_mangle]
pub unsafe extern "C" fn exact_share_handle(
    ibc: *const u8,
    len: usize,
    name: *const c_char,
    field: *const c_char,
    text: *const u8,
    count: usize,
    timeout_ms: u64,
    status: u16,
    body: *const u8,
    size: usize,
    reply: *mut u8,
    capacity: usize,
    outcome: *mut u8,
) -> usize {
    let run = || {
        let answer = match status {
            0 => None,
            _ if size == 0 => Some((status, "")),
            _ => Some((
                status,
                str::from_utf8(slice::from_raw_parts(body, size)).ok()?,
            )),
        };
        handle(
            slice::from_raw_parts(ibc, len),
            CStr::from_ptr(name).to_str().ok()?,
            CStr::from_ptr(field).to_str().ok()?,
            str::from_utf8(slice::from_raw_parts(text, count)).ok()?,
            timeout_ms,
            answer,
        )
    };
    let Some((kind, text)) = run() else { return 0 };
    if text.len() > capacity {
        return 0;
    }
    *outcome = kind;
    reply.copy_from_nonoverlapping(text.as_ptr(), text.len());
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(source: &str, text: &str, answer: Option<(u16, &str)>) -> Option<(u8, String)> {
        let module = exact_js_ibex_compile::compile_module("share.mjs", source).unwrap();
        let (status, body) = answer.unwrap_or_default();
        let mut outcome = u8::MAX;
        let mut reply = vec![0; 64 << 10];
        let n = unsafe {
            exact_share_handle(
                module.bytes.as_ptr(),
                module.bytes.len(),
                c"check".as_ptr(),
                c"score".as_ptr(),
                text.as_ptr(),
                text.len(),
                100,
                status,
                body.as_ptr(),
                body.len(),
                reply.as_mut_ptr(),
                reply.len(),
                &mut outcome,
            )
        };
        (n > 0).then(|| (outcome, String::from_utf8(reply[..n].to_vec()).unwrap()))
    }

    #[test]
    fn only_a_completed_share_with_a_line_consumes_the_text() {
        let source = r#"export function check({score}) {
            if (score === "open" || score === "unknown") return {outcome: score, message: score};
            if (score === "hang") while (true) {}
            if (score === "throw") throw new Error("bad input");
            if (score === "missing") return {outcome: "done"};
            if (score === "blank") return {outcome: "refused", message: " "};
            return {outcome: score === "refused" ? score : "done", message: score};
        }"#;
        let call = |text: &str| call(source, text, None);
        assert_eq!(call("refused"), Some((REFUSED, "refused".into())));
        let full = "é".repeat(512);
        assert_eq!(call(&full), Some((DONE, full.clone())));
        for input in [
            "open",
            "throw",
            "missing",
            "blank",
            "unknown",
            &format!("{full}x"),
            "ok\n",
            "\rok",
            "x\u{2028}y",
            "x\u{2029}y",
            &format!("{full} "),
        ] {
            assert_eq!(call(input), None, "{input:?}");
        }
        assert_eq!(call("hang"), None);
    }

    #[test]
    fn a_request_leaves_once_and_its_answer_gives_the_line() {
        let source = r#"export function check({score}, answer) {
            if (answer) return {outcome: "done", message: `${answer.status} ${answer.body}`};
            const value = {crlf: "a\r\nx: y", blank: ""}[score] ?? "Bearer {secret:session}";
            const headers = score === "plain" ? undefined : [{name: score === "colon" ? "x: y" : "authorization", value}];
            const body = score === "long" ? "x".repeat(64 << 10) : `a\n\n${score}`;
            return {outcome: "send", request: {url: "https://a.example/s", headers, body}};
        }"#;
        let sent = |text: &str| Some((SEND, text.to_owned()));
        // The secret keeps its name here. The body may hold an empty line.
        assert_eq!(
            call(source, "39", None),
            sent("https://a.example/s\nauthorization\nBearer {secret:session}\n\na\n\n39")
        );
        assert_eq!(
            call(source, "plain", None),
            sent("https://a.example/s\n\na\n\nplain")
        );
        for input in ["crlf", "blank", "colon", "long"] {
            assert_eq!(call(source, input, None), None, "{input}");
        }
        let line = |text: &str| Some((DONE, text.to_owned()));
        assert_eq!(
            call(source, "39", Some((200, "2 of 4"))),
            line("200 2 of 4")
        );
        assert_eq!(call(source, "39", Some((204, ""))), line("204 "));
    }
}
