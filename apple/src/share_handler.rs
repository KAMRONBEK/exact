//! One stateless call in the extension. It has no access to a window or account.
use exact_js_api::{CallSignature, EngineConfig};
use exact_js_ibex::IbexRuntime;
use exact_js_value::Shape;
use exact_plan::Value;
use std::ffi::{c_char, CStr};
use std::{slice, str};

fn handle(
    bytes: &[u8],
    name: &str,
    field: &str,
    text: &str,
    timeout: u64,
) -> Option<(bool, String)> {
    let signature = CallSignature {
        args: vec![Shape::Record(vec![(field.into(), Shape::String)].into())],
        result: Some(Shape::Record(
            vec![
                ("outcome".into(), Shape::String),
                ("message".into(), Shape::Option(Shape::String.into())),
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
    let args = [Value::record(vec![text.into()])];
    let Value::Record(reply) = runtime.call(name, &args).ok()? else {
        return None;
    };
    let [outcome, Value::Option(Some(line))] = &reply[..] else {
        return None;
    };
    let done = match outcome.as_str()? {
        "done" => true,
        "refused" => false,
        _ => return None,
    };
    let line = line.as_str()?;
    if line.trim().is_empty()
        || line.contains(char::is_control)
        || line.contains(['\u{2028}', '\u{2029}'])
    {
        return None;
    }
    Some((done, line.into()))
}

/// Return the line length, or zero to open the action route.
///
/// # Safety
/// The two input spans are readable, the names are C strings, and the output
/// span and flag are writable and disjoint from the inputs.
#[no_mangle]
pub unsafe extern "C" fn exact_share_handle(
    ibc: *const u8,
    len: usize,
    name: *const c_char,
    field: *const c_char,
    text: *const u8,
    count: usize,
    timeout_ms: u64,
    message: *mut u8,
    capacity: usize,
    done: *mut bool,
) -> usize {
    let run = || {
        handle(
            slice::from_raw_parts(ibc, len),
            CStr::from_ptr(name).to_str().ok()?,
            CStr::from_ptr(field).to_str().ok()?,
            str::from_utf8(slice::from_raw_parts(text, count)).ok()?,
            timeout_ms,
        )
    };
    let Some((ok, line)) = run() else { return 0 };
    if line.len() > capacity {
        return 0;
    }
    *done = ok;
    message.copy_from_nonoverlapping(line.as_ptr(), line.len());
    line.len()
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let module = exact_js_ibex_compile::compile_module("share.mjs", source).unwrap();
        let code = &module.bytes;
        let call = |text: &str| {
            let mut done = false;
            let mut line = [0; 1025];
            let n = unsafe {
                exact_share_handle(
                    code.as_ptr(),
                    code.len(),
                    c"check".as_ptr(),
                    c"score".as_ptr(),
                    text.as_ptr(),
                    text.len(),
                    100,
                    line.as_mut_ptr(),
                    1024,
                    &mut done,
                )
            };
            (n > 0).then(|| (done, String::from_utf8(line[..n].to_vec()).unwrap()))
        };
        assert_eq!(call("refused"), Some((false, "refused".into())));
        let full = "é".repeat(512);
        assert_eq!(call(&full), Some((true, full.clone())));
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
}
