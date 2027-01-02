//! The disclosure check for `exact:secrets` (LLP 1172.009.000 §3): a net for mistakes, not a
//! proof. Moved out of `js/ibex` into `services/secrets` with zero JS-engine dependency.

use exact_plan::Value;
use std::sync::Mutex;

/// The shortest string the check finds, in characters.
pub const MIN_FOUND_CHARS: usize = 8;

/// Escapes control characters and line/paragraph separators into single-line form.
pub fn one_line(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}') {
            out.extend(ch.escape_default());
        } else {
            out.push(ch);
        }
    }
    out
}

/// The values of one name that the check looks for: the newest and seven before it, because an
/// actor can renew a token for as long as the app runs. The grants limit the names.
const KEPT_VALUES: usize = 8;

/// A value and its strings that the check finds.
struct Known {
    name: String,
    value: String,
    found: Vec<Found>,
}

struct Found {
    /// The string and its JSON-escaped form, each as [`one_line`] writes it.
    forms: [String; 2],
    path: String,
}

fn found(text: &str) -> bool {
    text.chars().count() >= MIN_FOUND_CHARS
}

/// The strings of the kept `value` that the check finds, each with its place in the value.
fn strings(value: &str) -> Vec<(String, String)> {
    let mut texts = Vec::new();
    match parse_json(value.as_bytes()) {
        Some(parsed @ (JsonNode::Array(_) | JsonNode::Object(_) | JsonNode::String(_))) => {
            leaves(&parsed, &mut String::new(), &mut texts)
        }
        _ => texts.push((value.to_owned(), String::new())),
    }
    texts.retain(|(text, _)| found(text));
    texts
}

/// Each string of the kept `value` that the check finds, as it is and JSON-escaped.
pub fn forms(value: &str) -> Vec<String> {
    let both = |(text, _): (String, String)| [json_escape_inner(&text), text];
    strings(value).into_iter().flat_map(both).collect()
}

/// The values that the running call or the actor read or wrote, oldest first.
#[derive(Default)]
pub struct Disclosure(Mutex<Vec<Known>>);

impl Disclosure {
    pub fn clear(&self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    /// Record `value`, which the call read from or wrote to `name`, unless it holds no string
    /// that the check finds. Such a value would push out one that does.
    pub fn record(&self, name: &str, value: &str) {
        let mut records = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let same = |known: &Known| known.name == name && known.value == value;
        if let Some(at) = records.iter().position(same) {
            records[at..].rotate_left(1);
            return;
        }
        let found: Vec<_> = strings(value)
            .into_iter()
            .map(|(text, path)| {
                let escaped = json_escape_inner(&text);
                Found {
                    forms: [one_line(&text), one_line(&escaped)],
                    path,
                }
            })
            .collect();
        if found.is_empty() {
            return;
        }
        let same_name = |known: &&Known| known.name == name;
        if records.iter().filter(same_name).count() == KEPT_VALUES {
            let oldest = records.iter().position(|known| known.name == name);
            records.remove(oldest.unwrap());
        }
        records.push(Known {
            name: name.to_owned(),
            value: value.to_owned(),
            found,
        });
    }

    /// Returns a refusal detail if `bytes` or `console` discloses a recorded secret.
    pub fn refuse_answer(&self, bytes: &[u8], console: &[String]) -> Option<String> {
        let records = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if records.is_empty() {
            return None;
        }
        let Ok(value) = Value::from_bytes(bytes) else {
            return Some(
                "the answer cannot be searched for kept secrets, so it was not delivered".into(),
            );
        };
        let mut strings = Vec::new();
        strings_in(&value, &mut strings);
        search(&records, strings, "the answer").or_else(|| {
            let lines = console.iter().map(String::as_str);
            search(&records, lines, "a console line")
        })
    }

    /// Returns a refusal detail if a failure string discloses a recorded secret.
    pub fn refuse_failure(&self, detail: &str) -> Option<String> {
        let records = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if records.is_empty() {
            return None;
        }
        search(&records, [detail], "a failure detail")
    }
}

fn json_escape_inner(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write as _;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}

enum JsonNode {
    Null,
    Bool,
    Number,
    String(String),
    Array(Vec<JsonNode>),
    Object(Vec<(String, JsonNode)>),
}

struct Scanner<'a> {
    text: &'a str,
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Scanner<'a> {
    fn skip_ws(&mut self) {
        while let Some(&b) = self.bytes.get(self.at) {
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                self.at += 1;
            } else {
                break;
            }
        }
    }

    fn parse_value(&mut self, depth: usize) -> Option<JsonNode> {
        if depth > 128 {
            return None;
        }
        self.skip_ws();
        let &b = self.bytes.get(self.at)?;
        match b {
            b'"' => self.parse_string().map(JsonNode::String),
            b'[' => {
                self.at += 1;
                let mut items = Vec::new();
                self.skip_ws();
                if self.bytes.get(self.at) == Some(&b']') {
                    self.at += 1;
                    return Some(JsonNode::Array(items));
                }
                loop {
                    items.push(self.parse_value(depth + 1)?);
                    self.skip_ws();
                    match self.bytes.get(self.at) {
                        Some(&b',') => self.at += 1,
                        Some(&b']') => {
                            self.at += 1;
                            return Some(JsonNode::Array(items));
                        }
                        _ => return None,
                    }
                }
            }
            b'{' => {
                self.at += 1;
                let mut members = Vec::new();
                self.skip_ws();
                if self.bytes.get(self.at) == Some(&b'}') {
                    self.at += 1;
                    return Some(JsonNode::Object(members));
                }
                loop {
                    self.skip_ws();
                    let key = self.parse_string()?;
                    self.skip_ws();
                    if self.bytes.get(self.at) != Some(&b':') {
                        return None;
                    }
                    self.at += 1;
                    let value = self.parse_value(depth + 1)?;
                    members.push((key, value));
                    self.skip_ws();
                    match self.bytes.get(self.at) {
                        Some(&b',') => self.at += 1,
                        Some(&b'}') => {
                            self.at += 1;
                            return Some(JsonNode::Object(members));
                        }
                        _ => return None,
                    }
                }
            }
            b't' if self.bytes.get(self.at..self.at + 4) == Some(b"true") => {
                self.at += 4;
                Some(JsonNode::Bool)
            }
            b'f' if self.bytes.get(self.at..self.at + 5) == Some(b"false") => {
                self.at += 5;
                Some(JsonNode::Bool)
            }
            b'n' if self.bytes.get(self.at..self.at + 4) == Some(b"null") => {
                self.at += 4;
                Some(JsonNode::Null)
            }
            b'-' | b'0'..=b'9' => {
                self.skip_number()?;
                Some(JsonNode::Number)
            }
            _ => None,
        }
    }

    fn skip_number(&mut self) -> Option<()> {
        if self.bytes.get(self.at) == Some(&b'-') {
            self.at += 1;
        }
        match self.bytes.get(self.at) {
            Some(&b'0') => self.at += 1,
            Some(b'1'..=b'9') => {
                while self.bytes.get(self.at).is_some_and(u8::is_ascii_digit) {
                    self.at += 1;
                }
            }
            _ => return None,
        }
        if self.bytes.get(self.at) == Some(&b'.') {
            self.at += 1;
            if !self.bytes.get(self.at).is_some_and(u8::is_ascii_digit) {
                return None;
            }
            while self.bytes.get(self.at).is_some_and(u8::is_ascii_digit) {
                self.at += 1;
            }
        }
        if matches!(self.bytes.get(self.at), Some(b'e' | b'E')) {
            self.at += 1;
            if matches!(self.bytes.get(self.at), Some(b'+' | b'-')) {
                self.at += 1;
            }
            if !self.bytes.get(self.at).is_some_and(u8::is_ascii_digit) {
                return None;
            }
            while self.bytes.get(self.at).is_some_and(u8::is_ascii_digit) {
                self.at += 1;
            }
        }
        Some(())
    }

    fn parse_hex4(&mut self) -> Option<u16> {
        let slice = self.bytes.get(self.at..self.at + 4)?;
        self.at += 4;
        let s = std::str::from_utf8(slice).ok()?;
        u16::from_str_radix(s, 16).ok()
    }

    fn parse_string(&mut self) -> Option<String> {
        if self.bytes.get(self.at) != Some(&b'"') {
            return None;
        }
        self.at += 1;
        let mut out = String::new();
        while self.at < self.bytes.len() {
            let start = self.at;
            while let Some(&b) = self.bytes.get(self.at) {
                if b == b'"' || b == b'\\' || b < 0x20 {
                    break;
                }
                self.at += 1;
            }
            if self.at > start {
                // `self.text` is valid UTF-8 and both `start` and `self.at` sit on ASCII
                // boundaries (`"`, `\`, or control < 0x20), so slicing is always valid in O(1).
                out.push_str(&self.text[start..self.at]);
            }
            let &b = self.bytes.get(self.at)?;
            if b == b'"' {
                self.at += 1;
                return Some(out);
            }
            if b < 0x20 {
                return None;
            }
            self.at += 1;
            let esc = *self.bytes.get(self.at)?;
            self.at += 1;
            match esc {
                b'"' => out.push('"'),
                b'\\' => out.push('\\'),
                b'/' => out.push('/'),
                b'b' => out.push('\u{08}'),
                b'f' => out.push('\u{0c}'),
                b'n' => out.push('\n'),
                b'r' => out.push('\r'),
                b't' => out.push('\t'),
                b'u' => {
                    let code = self.parse_hex4()?;
                    if (0xD800..=0xDBFF).contains(&code) {
                        if self.bytes.get(self.at..self.at + 2) != Some(b"\\u") {
                            return None;
                        }
                        self.at += 2;
                        let low = self.parse_hex4()?;
                        if !(0xDC00..=0xDFFF).contains(&low) {
                            return None;
                        }
                        let cp = 0x10000
                            + (((u32::from(code) - 0xD800) << 10) | (u32::from(low) - 0xDC00));
                        out.push(char::from_u32(cp)?);
                    } else {
                        out.push(char::from_u32(u32::from(code))?);
                    }
                }
                _ => return None,
            }
        }
        None
    }
}

fn parse_json(bytes: &[u8]) -> Option<JsonNode> {
    let text = std::str::from_utf8(bytes).ok()?;
    let mut scanner = Scanner { text, bytes, at: 0 };
    let node = scanner.parse_value(0)?;
    scanner.skip_ws();
    (scanner.at == bytes.len()).then_some(node)
}

fn leaves(value: &JsonNode, path: &mut String, out: &mut Vec<(String, String)>) {
    match value {
        JsonNode::String(text) => out.push((text.clone(), path.clone())),
        JsonNode::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                let len = path.len();
                path.push_str(&format!("[{index}]"));
                leaves(item, path, out);
                path.truncate(len);
            }
        }
        JsonNode::Object(members) => {
            for (key, item) in members.iter() {
                let len = path.len();
                path.push('.');
                if found(key) {
                    path.push('*');
                    out.push((key.clone(), path.clone()));
                } else {
                    path.push_str(key);
                }
                leaves(item, path, out);
                path.truncate(len);
            }
        }
        JsonNode::Null | JsonNode::Bool | JsonNode::Number => {}
    }
}

fn strings_in<'a>(value: &'a Value, out: &mut Vec<&'a str>) {
    if let Some(text) = value.as_str() {
        out.push(text);
        return;
    }
    match value {
        Value::Option(Some(inner)) => strings_in(inner, out),
        Value::List(items) | Value::Record(items) => {
            for item in items.iter() {
                strings_in(item, out);
            }
        }
        _ => {}
    }
}

fn search<'a>(
    records: &[Known],
    texts: impl IntoIterator<Item = &'a str>,
    boundary: &str,
) -> Option<String> {
    let mut texts = texts.into_iter().map(one_line);
    let (name, found) = texts.find_map(|text| {
        let holds = |f: &&Found| f.forms.iter().any(|form| text.contains(form));
        let mut known = records.iter();
        known.find_map(|known| Some((&known.name, known.found.iter().find(holds)?)))
    })?;
    Some(refusal(name, found, boundary))
}

fn refusal(name: &str, found: &Found, boundary: &str) -> String {
    let mut detail =
        format!("{boundary} holds part of the kept secret `{name}`, so it was not delivered");
    if cfg!(debug_assertions) && !found.path.is_empty() {
        detail.push_str(&format!(" (at `{}` in the value)", found.path));
    }
    detail
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answered(kept: &Disclosure, answer: &str, console: &[&str]) -> Option<String> {
        let answer = Value::list(vec![Value::some(Value::str(answer))]).to_bytes();
        let console: Vec<_> = console.iter().map(|line| (*line).to_owned()).collect();
        kept.refuse_answer(&answer, &console)
    }

    #[test]
    fn finds_json_leaves_keys_and_escaped_strings() {
        let kept = Disclosure::default();
        kept.record(
            "totp.entries",
            r#"[{"issuer":"Example","key":"JBSWY3DPEHPK3PXP"}]"#,
        );
        let why = answered(&kept, "code for JBSWY3DPEHPK3PXP", &[]).unwrap();
        assert!(
            why.contains("the answer") && why.contains("`totp.entries`"),
            "{why}"
        );
        assert!(
            why.contains("`[0].key`") && !why.contains("JBSWY3DP"),
            "{why}"
        );
        assert_eq!(answered(&kept, "Example", &[]), None);
    }

    #[test]
    fn a_key_of_a_json_object_is_found_and_never_shown() {
        let kept = Disclosure::default();
        kept.record(
            "recovery.codes",
            r#"[{"JBSWY3DPEHPK3PXP":{"note":"used on Friday"},"short":true}]"#,
        );
        for (answer, at) in [
            ("code JBSWY3DPEHPK3PXP", "`[0].*`"),
            ("used on Friday", "`[0].*.note`"),
        ] {
            let why = answered(&kept, answer, &[]).unwrap();
            assert!(why.contains(at) && !why.contains("JBSWY3DP"), "{why}");
        }
        assert_eq!(answered(&kept, "short note", &[]), None);
    }

    #[test]
    fn a_quoted_copy_is_found_in_a_console_line_and_a_failure() {
        let kept = Disclosure::default();
        let pem = "-----BEGIN KEY-----\nMIIBVgIBADANBg\n-----END KEY-----";
        kept.record("auth.key", pem);
        let quoted = format!("loaded \"{}\"", json_escape_inner(pem));
        let shown = answered(&kept, "ok", &[&quoted]).unwrap();
        assert!(
            shown.contains("a console line") && !shown.contains("MIIB"),
            "{shown}"
        );
        let thrown = kept.refuse_failure(&format!("bad key {pem}")).unwrap();
        assert!(thrown.contains("a failure detail"), "{thrown}");
        kept.clear();
        assert_eq!(answered(&kept, pem, &[]), None);
    }

    #[test]
    fn the_kept_text_is_found_in_the_answer_whatever_its_strings_escape() {
        let kept = Disclosure::default();
        let entries = "[\"-----BEGIN KEY-----\\nMIIB\\b\\f\"]";
        kept.record("auth.keys", entries);
        let why = answered(&kept, entries, &[]).unwrap();
        assert!(why.contains("the answer"), "{why}");
    }

    #[test]
    fn a_value_that_is_one_long_number_is_found() {
        let kept = Disclosure::default();
        kept.record("recovery.code", "4929184400127731");
        let why = answered(&kept, "code 4929184400127731", &[]).unwrap();
        assert!(why.contains("`recovery.code`"), "{why}");
    }

    #[test]
    fn short_values_and_numbers_and_booleans_in_json_are_not_found() {
        let kept = Disclosure::default();
        kept.record("pin", "123456");
        kept.record("flags", r#"{"on":true,"count":12345678,"tag":"short"}"#);
        let answer = "123456 12345678 true short";
        assert_eq!(answered(&kept, answer, &["123456"]), None);
    }

    #[test]
    fn an_answer_that_cannot_be_read_is_refused_once_a_call_used_a_secret() {
        let kept = Disclosure::default();
        assert!(kept.refuse_answer(b"\xff", &[]).is_none());
        kept.record("totp.entries", "JBSWY3DPEHPK3PXP");
        let why = kept.refuse_answer(b"\xff", &[]).unwrap();
        assert!(why.contains("the answer"), "{why}");
    }

    /// An actor renews its token for as long as the app runs, and one turn can renew it often.
    #[test]
    fn the_last_eight_values_of_each_name_are_found() {
        let kept = Disclosure::default();
        kept.record("other", "another-token");
        for n in 0..8 {
            kept.record("session.refresh", &format!("refresh-token-{n}"));
        }
        // A value that is read again counts once, as the newest.
        kept.record("session.refresh", "refresh-token-0");
        kept.record("session.refresh", "refresh-token-8");
        assert_eq!(answered(&kept, "refresh-token-1", &[]), None);
        for value in ["another-token", "refresh-token-0", "refresh-token-2"] {
            assert!(answered(&kept, value, &[]).is_some(), "{value}");
        }
        assert_eq!(kept.0.lock().unwrap().len(), 9);
    }

    #[test]
    fn values_with_nothing_to_find_take_no_place() {
        let kept = Disclosure::default();
        kept.record("session.refresh", "refresh-token-0");
        for n in 0..100 {
            kept.record("session.refresh", &n.to_string());
            kept.record("session.refresh", &format!(r#"{{"on":true,"count":{n}}}"#));
            kept.record(&format!("pin.{n}"), "1234");
        }
        let thrown = kept.refuse_failure("refused refresh-token-0").unwrap();
        assert!(
            thrown.contains("a failure detail") && !thrown.contains("refresh-token-0"),
            "{thrown}"
        );
        assert_eq!(kept.0.lock().unwrap().len(), 1);
    }

    #[test]
    fn deep_json_depth_and_large_string_parse_linearly() {
        // Depth 80 (matches exact-js-value's 128 depth limit) with escaped secret value.
        let mut deep = String::new();
        for _ in 0..80 {
            deep.push('[');
        }
        deep.push_str(r#""\u004aBSWY3DPEHPK3PXP""#);
        for _ in 0..80 {
            deep.push(']');
        }
        let kept = Disclosure::default();
        kept.record("deep.secret", &deep);
        let why = answered(&kept, "leaked JBSWY3DPEHPK3PXP", &[]);
        assert!(
            why.is_some(),
            "depth-80 JSON secret was not parsed for disclosure tracking"
        );

        // 60 KiB JSON string must parse in linear O(N) time (< 50 ms even in debug builds).
        let big_val = "s".repeat(60_000);
        let big_json = format!(r#"{{"token":"{big_val}"}}"#);
        let t0 = std::time::Instant::now();
        let node = parse_json(big_json.as_bytes()).expect("60 KiB JSON must parse");
        let elapsed = t0.elapsed();
        assert!(matches!(node, JsonNode::Object(_)));
        assert!(
            elapsed < std::time::Duration::from_millis(50),
            "parse_json took {elapsed:?} on a 60 KiB string (quadratic UTF-8 scan regression)"
        );
    }
}
