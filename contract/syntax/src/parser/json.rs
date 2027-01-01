//! A test step's JSON value, read from its tokens.

use super::*;

/// The deepest a step's JSON value may nest. Deeper input is refused before
/// it is read, so neither its parse nor a later walk of its text recurses
/// without bound.
const MAX_JSON_DEPTH: usize = 128;
/// The longest reply that a test can write. A test of a full list needs all its rows.
pub(super) const MAX_REPLY: usize = 8 << 20;

#[derive(Clone, Copy)]
enum Literal {
    Json,
    Expected,
    Clock,
}

impl Parser<'_> {
    pub(super) fn fetch_filter(&mut self, word: &str) -> R<(String, Option<String>)> {
        let prefix = self.launch_str(word, "the URL prefix a fetch starts with")?;
        let method = if self.at_ident("method") {
            self.next();
            Some(self.request_method()?)
        } else {
            None
        };
        Ok((prefix, method))
    }

    fn header_name(&mut self) -> R<String> {
        self.expect_word("header")?;
        let name = self.str_lit("an HTTP header name")?;
        if name.is_empty()
            || !name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&c))
        {
            return self.err("syntax-expected-step", "expected a valid HTTP header name");
        }
        Ok(name)
    }

    pub(super) fn expect_fetch(&mut self, span: Span) -> R<Step> {
        let (prefix, method) = self.fetch_filter("expect fetch")?;
        let check = if self.at_ident("has") {
            self.next();
            FetchCheck::HasHeader(self.header_name()?)
        } else if self.at_ident("times") {
            self.next();
            self.expect_punct("==")?;
            let token = self.next();
            let times = match token.kind {
                TokenKind::Number(_) => self.number_spelling(token.span).parse().ok(),
                _ => None,
            }
            .ok_or_else(|| SyntaxError {
                id: "syntax-expected-step",
                message: "a request count must be a whole number from 0 to 4294967295".into(),
                span: token.span,
            })?;
            FetchCheck::Times(times)
        } else {
            return self.err(
                "syntax-expected-step",
                "expected `times == N` or `has header \"name\"`",
            );
        };
        Ok(Step::ExpectFetch {
            assertion: FetchAssertion {
                prefix,
                method,
                check,
            },
            span,
        })
    }

    pub(super) fn answer_events(&mut self, span: Span) -> R<Step> {
        self.expect_word("events")?;
        let resource = self.launch_str("answer events", "the stream resource name")?;
        self.expect_word("with")?;
        let (events, _) = self.schedule_items(false, true)?;
        Ok(Step::AnswerEvents {
            resource,
            events,
            span,
        })
    }

    /// A schedule or a deployment that answers the frames the client sends.
    pub(super) fn answer_socket(&mut self, span: Span) -> R<Step> {
        self.expect_word("socket")?;
        let prefix = self.launch_str("answer socket", "the start of the WebSocket URL")?;
        self.expect_word("with")?;
        let answer = if self.at_ident("convex") {
            self.next();
            if !self.at_punct("{") {
                return self.err(
                    "syntax-expected-step",
                    "give the Convex deployment as a JSON object",
                );
            }
            let json = self.json_value(true)?;
            if json.len() > MAX_REPLY {
                return self.err(
                    "syntax-expected-step",
                    "the Convex deployment takes at most 8 MiB",
                );
            }
            crate::SocketAnswer::Convex(json)
        } else {
            let (events, code) = self.schedule_items(true, true)?;
            crate::SocketAnswer::Schedule { events, code }
        };
        Ok(Step::AnswerSocket {
            prefix,
            answer,
            span,
        })
    }

    /// Parses `[at MS ITEM, ...]` and an optional trailing `close [CODE] at MS` / `error at MS`.
    fn schedule_items(
        &mut self,
        allow_text: bool,
        allow_close: bool,
    ) -> R<(Vec<(u32, crate::StreamEvent)>, u16)> {
        use crate::StreamEvent;
        self.expect_punct("[")?;
        self.skip_newlines();
        let mut events = Vec::new();
        let mut last = 0;
        let mut offset = |p: &mut Self| -> R<u32> {
            p.expect_word("at")?;
            let token = p.next();
            let at = match token.kind {
                TokenKind::Number(_) => p.number_spelling(token.span).parse::<u32>().ok(),
                _ => None,
            };
            last = at.filter(|&ms| ms >= last).ok_or_else(|| SyntaxError {
                id: "syntax-expected-step",
                message: format!(
                    "expected whole milliseconds from {last} to 4294967295 in delivery order"
                ),
                span: token.span,
            })?;
            Ok(last)
        };
        while !self.eat_punct("]") {
            if !events.is_empty() {
                self.expect_punct(",")?;
                self.skip_newlines();
            }
            let at = offset(self)?;
            let text = allow_text && matches!(self.peek_kind(), TokenKind::Str(_));
            let json = if text {
                self.str_lit("a message")?
            } else {
                self.json_value(true)?
            };
            if json.len() > 65536 {
                return self.err("syntax-expected-step", "each event takes at most 64 KiB");
            }
            events.push((at, StreamEvent::Value(json)));
            self.skip_newlines();
        }
        let mut code = 1000;
        if (allow_close && self.at_ident("close")) || self.at_ident("error") {
            let end = if self.at_ident("close") {
                StreamEvent::Close
            } else {
                StreamEvent::Error
            };
            self.next();
            if allow_text && end == StreamEvent::Close && !self.at_ident("at") {
                let given = self.step_number("a close code from 1000 to 4999")?;
                if given.fract() != 0. || !(1000. ..=4999.).contains(&given) {
                    return self.err(
                        "syntax-expected-step",
                        "`close` takes a WebSocket close code from 1000 to 4999",
                    );
                }
                code = given as u16;
            }
            events.push((offset(self)?, end));
        }
        Ok((events, code))
    }

    /// `expect sent "<prefix>" times == N` or `expect sent "<prefix>" == MESSAGE`.
    pub(super) fn sent_to_socket(&mut self, span: Span) -> R<Step> {
        use crate::SocketCheck;
        let prefix = self.str_lit("the start of the WebSocket URL")?;
        let times = self.at_ident("times");
        if times {
            self.next();
        }
        self.expect_punct("==")?;
        let check = if times {
            let count = self.step_number("the count of messages")?;
            if count.fract() != 0. || !(0. ..=f64::from(u32::MAX)).contains(&count) {
                return self.err("syntax-expected-step", "`times` takes a whole number");
            }
            SocketCheck::Times(count as u32)
        } else if matches!(self.peek_kind(), TokenKind::Str(_)) {
            SocketCheck::Text(self.str_lit("a message")?)
        } else {
            SocketCheck::Json(self.json_value(true)?)
        };
        Ok(Step::ExpectSocket {
            prefix,
            check,
            span,
        })
    }

    pub(super) fn answer_fetch(&mut self, span: Span) -> R<Step> {
        if self.at_ident("stream") {
            return self.err(
                "syntax-expected-step",
                "The Exact 2 `answer stream` fixture prevents this file from running. \
                 Use `answer events` to schedule values on a declared stream. \
                 Use `answer fetch` to answer separate requests one at a time. \
                 Run an independent test in its own file with `exact test FILE`.",
            );
        }
        self.expect_word("fetch")?;
        let (prefix, method) = self.fetch_filter("answer fetch")?;
        let body = self.at_ident("body").then(|| self.next());
        let request = body.map(|_| self.json_value(true)).transpose()?;
        self.expect_word("with")?;
        let status = self.step_number("a final HTTP response status")?;
        if status.fract() != 0.0
            || !(200.0..=599.0).contains(&status)
            || matches!(status as u16, 301 | 302 | 303 | 307 | 308)
        {
            return self.err(
                "syntax-expected-step",
                "answer fetch needs a final status from 200 to 599 excluding redirects",
            );
        }
        let status = status as u16;
        let mut headers = Vec::new();
        while self.at_ident("header") {
            let name = self.header_name()?.to_ascii_lowercase();
            let value = self.str_lit("an HTTP header value")?;
            if value.bytes().any(|c| (c < 32 && c != b'\t') || c == 127) {
                return self.err(
                    "syntax-expected-step",
                    "answer fetch needs a valid HTTP header value",
                );
            }
            headers.push((name, value));
        }
        let (body, parts, content_type) = if self.at_ident("parts") {
            self.next();
            let (events, _) = self.schedule_items(true, false)?;
            let total_len: usize = events
                .iter()
                .map(|(_, ev)| match ev {
                    crate::StreamEvent::Value(s) => s.len(),
                    _ => 0,
                })
                .sum();
            if total_len > MAX_REPLY || (matches!(status, 204 | 205 | 304) && total_len > 0) {
                return self.err(
                    "syntax-expected-step",
                    "answer fetch takes a body of at most 8 MiB and an empty body for status 204, 205 or 304",
                );
            }
            (String::new(), Some(events), "text/plain; charset=utf-8")
        } else {
            let (body, content_type) = match self.peek_kind() {
                TokenKind::Newline | TokenKind::Eof => (String::new(), "text/plain; charset=utf-8"),
                TokenKind::Str(_) => (
                    self.str_lit("a response body")?,
                    "text/plain; charset=utf-8",
                ),
                _ => (self.json_value(true)?, "application/json"),
            };
            if body.len() > MAX_REPLY || (matches!(status, 204 | 205 | 304) && !body.is_empty()) {
                return self.err("syntax-expected-step", "answer fetch takes a body of at most 8 MiB and an empty body for status 204, 205 or 304");
            }
            (body, None, content_type)
        };
        if !headers.iter().any(|(name, _)| name == "content-type") {
            headers.push(("content-type".into(), content_type.into()));
        }
        Ok(Step::AnswerFetch {
            prefix,
            method,
            request,
            status,
            headers,
            body,
            parts,
            span,
        })
    }

    /// A JSON value from its tokens, as JSON text. Its
    /// brackets may span lines. `expected` keeps a number as written.
    pub(super) fn json_value(&mut self, expected: bool) -> R<String> {
        let mut out = String::new();
        let kind = if expected {
            Literal::Expected
        } else {
            Literal::Json
        };
        self.json_value_into(&mut out, kind, 0)?;
        Ok(out)
    }

    pub(super) fn clock_literal(&mut self) -> R<String> {
        let mut out = String::new();
        self.json_value_into(&mut out, Literal::Clock, 0)?;
        Ok(out)
    }

    /// Append one JSON value to `out`, `depth` brackets inside the outermost.
    fn json_value_into(&mut self, out: &mut String, kind: Literal, depth: usize) -> R<()> {
        let token = self.next();
        match token.kind {
            TokenKind::Punct("{") if matches!(kind, Literal::Clock) => {
                return Err(clock_expected(token.span));
            }
            TokenKind::Punct(open @ ("{" | "[")) => {
                if depth >= MAX_JSON_DEPTH {
                    return Err(SyntaxError {
                        id: "syntax-json-depth",
                        message: format!(
                            "a JSON value nests more than {MAX_JSON_DEPTH} levels deep"
                        ),
                        span: token.span,
                    });
                }
                let close = if open == "{" { "}" } else { "]" };
                out.push_str(open);
                let mut first = true;
                self.skip_newlines();
                while !self.eat_punct(close) {
                    if !first {
                        self.expect_punct(",")?;
                        out.push(',');
                        self.skip_newlines();
                    }
                    first = false;
                    if open == "{" {
                        out.push_str(&json_string(&self.str_lit("a key")?));
                        self.expect_punct(":")?;
                        out.push(':');
                        self.skip_newlines();
                    }
                    self.json_value_into(out, kind, depth + 1)?;
                    self.skip_newlines();
                }
                out.push_str(close);
            }
            TokenKind::Str(s) => out.push_str(&json_string(&s)),
            TokenKind::Number(_) if matches!(kind, Literal::Expected) => out.push_str(self.number_spelling(token.span)),
            TokenKind::Number(n) => out.push_str(&format!("{n}")),
            TokenKind::Punct("-") if matches!(self.peek_kind(), TokenKind::Number(_)) => {
                out.push('-');
                self.json_value_into(out, kind, depth)?;
            }
            TokenKind::Ident(w) if w == "true" || w == "false" || w == "null" => out.push_str(&w),
            _ if matches!(kind, Literal::Clock) => return Err(clock_expected(token.span)),
            other => {
                return Err(SyntaxError {
                    id: "syntax-expected-step",
                    message: format!(
                        "expected a JSON value (an object, a list, a string, a number, true, false or null), found {}",
                        describe(&other)
                    ),
                    span: token.span,
                })
            }
        }
        Ok(())
    }
}

fn clock_expected(span: Span) -> SyntaxError {
    SyntaxError {
        id: "syntax-expected-step",
        message: "`clock until state` takes a string, a number, true, false or null, or a list of these values".into(),
        span,
    }
}

/// A string as JSON writes it.
pub(super) fn json_string(s: &str) -> String {
    let mut out = String::from('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
