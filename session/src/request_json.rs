//! Structural equality for a request body. Preserve each JSON number as a decimal.
use serde_json::Value;
use std::{collections::BTreeMap, fmt};

#[derive(Debug)]
pub enum Error {
    Invalid(String),
    Unsupported(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(e) => f.write_str(e),
            Self::Unsupported(message) => f.write_str(message),
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum Body {
    Scalar(Value),
    Number(String, i64),
    Array(Vec<Body>),
    Object(BTreeMap<String, Body>),
}

impl Body {
    pub fn parse(input: &str) -> Result<Self, Error> {
        let mut parser = Parser { rest: input };
        let value = parser.value(0)?;
        parser.ws();
        if !parser.rest.is_empty() {
            return Err(Error::Invalid(
                "trailing characters after JSON value".into(),
            ));
        }
        Ok(value)
    }
}

struct Parser<'a> {
    rest: &'a str,
}

impl Parser<'_> {
    fn ws(&mut self) {
        self.rest = self.rest.trim_start_matches([' ', '\t', '\r', '\n']);
    }

    fn take(&mut self, prefix: &str) -> bool {
        let Some(rest) = self.rest.strip_prefix(prefix) else {
            return false;
        };
        self.rest = rest;
        true
    }

    fn value(&mut self, depth: u32) -> Result<Body, Error> {
        if depth > 128 {
            return Err(Error::Unsupported(
                "the request check supports JSON nested up to 128 levels",
            ));
        }
        self.ws();
        let byte = *self
            .rest
            .as_bytes()
            .first()
            .ok_or_else(|| Error::Invalid("EOF while parsing a JSON value".into()))?;
        match byte {
            b'{' => {
                let mut fields = BTreeMap::new();
                self.members("}", "object", |parser| {
                    if !parser.rest.starts_with('"') {
                        return Err(Error::Invalid("expected string key in JSON object".into()));
                    }
                    let key = parser.string()?;
                    if fields.contains_key(&key) {
                        return Err(Error::Invalid(format!("duplicate JSON member {key:?}")));
                    }
                    parser.ws();
                    if !parser.take(":") {
                        return Err(Error::Invalid("expected ':' after JSON object key".into()));
                    }
                    fields.insert(key, parser.value(depth + 1)?);
                    Ok(())
                })?;
                Ok(Body::Object(fields))
            }
            b'[' => {
                let mut items = Vec::new();
                self.members("]", "array", |parser| {
                    items.push(parser.value(depth + 1)?);
                    Ok(())
                })?;
                Ok(Body::Array(items))
            }
            b'"' => Ok(Body::Scalar(Value::String(self.string()?))),
            b'-' | b'0'..=b'9' => self.number(),
            b't' if self.take("true") => Ok(Body::Scalar(Value::Bool(true))),
            b'f' if self.take("false") => Ok(Body::Scalar(Value::Bool(false))),
            b'n' if self.take("null") => Ok(Body::Scalar(Value::Null)),
            b't' | b'f' | b'n' => Err(Error::Invalid("invalid JSON literal".into())),
            _ => Err(Error::Invalid(format!(
                "unexpected byte {:?} in JSON",
                byte as char
            ))),
        }
    }

    fn members(
        &mut self,
        end: &str,
        kind: &str,
        mut read: impl FnMut(&mut Self) -> Result<(), Error>,
    ) -> Result<(), Error> {
        self.rest = &self.rest[1..];
        self.ws();
        if self.take(end) {
            return Ok(());
        }
        loop {
            read(self)?;
            self.ws();
            if self.take(end) {
                return Ok(());
            }
            if !self.take(",") {
                return Err(Error::Invalid(format!(
                    "expected ',' or '{end}' in JSON {kind}"
                )));
            }
            self.ws();
        }
    }

    fn string(&mut self) -> Result<String, Error> {
        let mut escaped = false;
        for (index, byte) in self.rest.bytes().enumerate().skip(1) {
            if byte == b'"' && !escaped {
                let (raw, rest) = self.rest.split_at(index + 1);
                self.rest = rest;
                return serde_json::from_str(raw).map_err(|e| Error::Invalid(e.to_string()));
            }
            escaped = !escaped && byte == b'\\';
        }
        Err(Error::Invalid("unterminated JSON string".into()))
    }

    fn digits(&mut self, part: &str) -> Result<(), Error> {
        let rest = self.rest.trim_start_matches(|c: char| c.is_ascii_digit());
        if rest.len() == self.rest.len() {
            return Err(Error::Invalid(format!("invalid JSON {part}")));
        }
        self.rest = rest;
        Ok(())
    }

    fn number(&mut self) -> Result<Body, Error> {
        let start = self.rest;
        self.take("-");
        if !self.take("0") {
            self.digits("number")?;
        }
        if self.take(".") {
            self.digits("fraction")?;
        }
        if self.take("e") || self.take("E") {
            if !self.take("+") {
                self.take("-");
            }
            self.digits("exponent")?;
        }
        decimal(&start[..start.len() - self.rest.len()])
    }
}

/// Parse an optional expected JSON body string (`None` expects an empty HTTP body).
pub fn parse_expected(body: Option<&str>) -> Result<Option<Body>, String> {
    body.map(|text| Body::parse(text).map_err(|e| format!("expected JSON body: {e}")))
        .transpose()
}

/// Compare an expected HTTP method, URL, and optional JSON body against released work.
pub fn matches_request(
    expected_method: &str,
    expected_url: &str,
    expected_body: Option<&Body>,
    issued: &[(String, String, Vec<u8>)],
) -> Result<bool, String> {
    let [(method, url, body)] = issued else {
        return Ok(false);
    };
    if method != expected_method || url != expected_url {
        return Ok(false);
    }
    match expected_body {
        None => Ok(body.is_empty()),
        Some(expected) => {
            if body.is_empty() {
                return Ok(matches!(expected, Body::Scalar(Value::Null)));
            }
            let Ok(text) = std::str::from_utf8(body) else {
                return Ok(false);
            };
            match Body::parse(text) {
                Ok(value) => Ok(&value == expected),
                Err(Error::Invalid(_)) => Ok(false),
                Err(other) => Err(other.to_string()),
            }
        }
    }
}

// A nonzero decimal is its signed coefficient without leading or trailing zeros, times 10^scale.
fn decimal(s: &str) -> Result<Body, Error> {
    let (mantissa, exponent) = s.split_once(['e', 'E']).unwrap_or((s, "0"));
    let magnitude = mantissa.strip_prefix('-').unwrap_or(mantissa);
    let (whole, fraction) = magnitude.split_once('.').unwrap_or((magnitude, ""));
    let digits = format!("{whole}{fraction}");
    let significant = digits.trim_start_matches('0');
    let coefficient = significant.trim_end_matches('0');
    if coefficient.is_empty() {
        return Ok(Body::Number("0".into(), 0));
    }
    let zeros = (significant.len() - coefficient.len()) as i64;
    let shift = zeros - fraction.len() as i64;
    let scale = exponent
        .parse::<i64>()
        .ok()
        .and_then(|e| e.checked_add(shift))
        .ok_or(Error::Unsupported(
            "the request check cannot represent this JSON exponent",
        ))?;
    let sign = if s.starts_with('-') { "-" } else { "" };
    Ok(Body::Number(format!("{sign}{coefficient}"), scale))
}
