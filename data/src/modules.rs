//! A module's names from Rust data code (LLP 1133 §5, LLP 1133.002 D13):
//! what a generated binding builds a request with and reads a reply by. The
//! binding itself is generated from the app's plan (`contract::module_rust`)
//! into a data crate's `OUT_DIR`: a record per shape and per call's options,
//! and per name a request builder and a reply parser. A source returns the
//! request as `Answer::Later` from `answer` and reads the reply in `parse`;
//! the runner admits the body as it admits a Contract call. Rust has no
//! synchronous form (D14).

use exact_runner::{DataError, Outcome, Request, Response};
pub use serde_json;
use serde_json::{Map, Value as Json};

/// A call that failed: one of the module's declared codes (`PERMISSION_DENIED`,
/// `TIMEOUT`, …, or `NotSupportedError`), with what TypeScript's rejection
/// says beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleError {
    pub code: String,
    pub message: String,
}

impl ModuleError {
    pub fn new(code: &str, message: impl Into<String>) -> ModuleError {
        ModuleError {
            code: code.into(),
            message: message.into(),
        }
    }
}

impl std::fmt::Display for ModuleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ModuleError {}

impl From<ModuleError> for DataError {
    fn from(e: ModuleError) -> DataError {
        DataError::Unavailable(e.message)
    }
}

/// A value a binding carries, as the wire's JSON. Encoding leaves an omitted
/// option out (`None`), so it stays the platform's (D2), and fails on what
/// JSON cannot carry (a non-finite number) or a value outside an enum.
/// Decoding takes an absent or `null` option as `None` and ignores keys the
/// shape does not name, as TypeScript's reading does.
pub trait ModuleValue: Sized {
    fn encode(&self) -> Result<Option<Json>, String>;
    fn decode(json: &Json) -> Result<Self, String>;
}

impl ModuleValue for f64 {
    fn encode(&self) -> Result<Option<Json>, String> {
        serde_json::Number::from_f64(*self)
            .map(|n| Some(Json::Number(n)))
            .ok_or_else(|| format!("{self} is not a number JSON carries"))
    }
    fn decode(json: &Json) -> Result<Self, String> {
        json.as_f64()
            .ok_or_else(|| format!("{json} is not a number"))
    }
}

impl ModuleValue for bool {
    fn encode(&self) -> Result<Option<Json>, String> {
        Ok(Some(Json::Bool(*self)))
    }
    fn decode(json: &Json) -> Result<Self, String> {
        json.as_bool()
            .ok_or_else(|| format!("{json} is not a bool"))
    }
}

impl ModuleValue for String {
    fn encode(&self) -> Result<Option<Json>, String> {
        Ok(Some(Json::String(self.clone())))
    }
    fn decode(json: &Json) -> Result<Self, String> {
        json.as_str()
            .map(str::to_owned)
            .ok_or_else(|| format!("{json} is not a string"))
    }
}

impl<T: ModuleValue> ModuleValue for Option<T> {
    fn encode(&self) -> Result<Option<Json>, String> {
        self.as_ref().map_or(Ok(None), T::encode)
    }
    fn decode(json: &Json) -> Result<Self, String> {
        if json.is_null() {
            return Ok(None);
        }
        T::decode(json).map(Some)
    }
}

impl<T: ModuleValue> ModuleValue for Vec<T> {
    fn encode(&self) -> Result<Option<Json>, String> {
        let items = self.iter().map(|v| Ok(v.encode()?.unwrap_or(Json::Null)));
        Ok(Some(Json::Array(items.collect::<Result<_, String>>()?)))
    }
    fn decode(json: &Json) -> Result<Self, String> {
        let items = json
            .as_array()
            .ok_or_else(|| format!("{json} is not a list"))?;
        items.iter().map(T::decode).collect()
    }
}

/// A value passed whole as JSON (`json<T>`, a WebAuthn dictionary among
/// them, LLP 1133.011 D10): the module checks only that it is JSON, the
/// platform the rest. A JSON null is sent as one, `json<option<T>>`'s none;
/// only an option of the binding's own (`Option<Value>`) omits its field.
impl ModuleValue for Json {
    fn encode(&self) -> Result<Option<Json>, String> {
        Ok(Some(self.clone()))
    }
    fn decode(json: &Json) -> Result<Self, String> {
        Ok(json.clone())
    }
}

/// A name that answers nothing (`unit`): a signal.
impl ModuleValue for () {
    fn encode(&self) -> Result<Option<Json>, String> {
        Ok(None)
    }
    fn decode(_: &Json) -> Result<Self, String> {
        Ok(())
    }
}

/// A record's field into `object`, under its declared name.
pub fn put<T: ModuleValue>(
    object: &mut Map<String, Json>,
    key: &str,
    value: &T,
) -> Result<(), String> {
    if let Some(json) = value.encode().map_err(|e| format!("{key}: {e}"))? {
        object.insert(key.into(), json);
    }
    Ok(())
}

/// A record's field from `object`: absent is `null`, which an option reads
/// as `None` and anything else refuses.
pub fn take<T: ModuleValue>(object: &Json, key: &str) -> Result<T, String> {
    T::decode(object.get(key).unwrap_or(&Json::Null)).map_err(|e| format!("{key}: {e}"))
}

/// A string field's value, refused unless it is one of the enum's `members`.
pub fn member(value: &str, members: &[&str]) -> Result<(), String> {
    match members.contains(&value) {
        true => Ok(()),
        false => Err(format!("{value:?} is not one of {}", members.join(", "))),
    }
}

/// The request for `extension`'s `name` (`verb` is `source` or `send`) with
/// these keyword arguments: LLP 1124 D5's body.
pub fn request(extension: &str, verb: &str, name: &str, args: Json) -> Request {
    let body = serde_json::json!({ "extension": extension, verb: name, "args": args });
    Request::native(body.to_string().into_bytes())
}

/// The reply to `extension.name`'s request: its JSON, or the module's error.
/// A module's failure is a 200 whose body is `{"error": code}` alone. A
/// host's refusal is that record in a 500 whose content type is JSON
/// (`Outcome::module_refusal`), as the TypeScript binding reads it. Any
/// other reply that is no module's (a host with none) is `NotSupportedError`.
pub fn reply(name: &str, outcome: &Outcome) -> Result<Json, ModuleError> {
    let unsupported = |why: String| {
        ModuleError::new(
            "NotSupportedError",
            format!("{name}: NotSupportedError ({why})"),
        )
    };
    let error = |json: &Json| {
        let record =
            (json.as_object()).filter(|o| o.keys().all(|k| ERROR_KEYS.contains(&k.as_str())))?;
        let code = record.get("error")?.as_str()?;
        let said = (record.get("message").and_then(Json::as_str)).filter(|said| !said.is_empty());
        Some(match said {
            Some(said) => ModuleError::new(code, format!("{name}: {code}: {said}")),
            None => ModuleError::new(code, format!("{name}: {code}")),
        })
    };
    match outcome {
        Outcome::Response(r) if r.status == 200 => {
            let exact = (name.starts_with("window-management.")
                || name.starts_with("screen-capture."))
                && r.headers.iter().any(|(k, v)| {
                    (k.as_str(), v.as_str()) == exact_runner::json::EXACT_NUMBERS_HEADER
                });
            let json: Json = if exact {
                exact_runner::json::parse_exact(&r.body)
            } else {
                serde_json::from_slice(&r.body).map_err(|e| e.to_string())
            }
            .map_err(|e| unsupported(format!("the reply is not JSON: {e}")))?;
            error(&json).map_or(Ok(json), Err)
        }
        Outcome::Response(r) => Err(refusal(r)
            .and_then(|json| error(&json))
            .unwrap_or_else(|| unsupported(format!("status {}", r.status)))),
        Outcome::Failed { message, .. } => Err(unsupported(message.clone())),
        other => Err(unsupported(other.summary())),
    }
}

/// The body of a 500 whose content type is JSON.
fn refusal(r: &Response) -> Option<Json> {
    let json = (r.headers.iter()).any(|(name, value)| {
        let media = value.split(';').next().unwrap_or_default().trim();
        name.eq_ignore_ascii_case("content-type") && media.eq_ignore_ascii_case("application/json")
    });
    (r.status == 500 && json).then(|| serde_json::from_slice(&r.body).ok())?
}

/// The keys of a module's error answer: its code, what it says, and each
/// platform's own code (LLP 1133.011 D1: `apple.code`, `android.type`).
const ERROR_KEYS: [&str; 4] = ["error", "message", "apple", "android"];

/// A reply that is not the declared shape.
pub fn malformed(name: &str, why: String) -> ModuleError {
    ModuleError::new(
        "NotSupportedError",
        format!("{name}: the reply is not its shape: {why}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hosts_refusal_keeps_its_code_and_message_and_any_other_failure_is_unsupported() {
        let failed = |outcome: Outcome| reply("geo.where", &outcome).unwrap_err();
        assert_eq!(
            failed(Outcome::module_refusal("NotSupportedError", None)),
            ModuleError::new("NotSupportedError", "geo.where: NotSupportedError")
        );
        assert_eq!(
            failed(Outcome::module_refusal("Error", Some("no image"))),
            ModuleError::new("Error", "geo.where: Error: no image")
        );
        let replied = |media: &str, body: &str| {
            failed(Outcome::Response(Response {
                status: 500,
                headers: vec![("Content-Type".into(), media.into())],
                body: body.into(),
            }))
        };
        let offline = r#"{"error":"Offline","message":""}"#;
        assert_eq!(
            replied("Application/JSON; charset=utf-8", offline),
            ModuleError::new("Offline", "geo.where: Offline")
        );
        // No refusal: a message that reads as a record, and JSON that is no record.
        let unsupported = ModuleError::new(
            "NotSupportedError",
            "geo.where: NotSupportedError (status 500)",
        );
        assert_eq!(replied("text/plain", offline), unsupported);
        assert_eq!(replied("application/jsonp", offline), unsupported);
        assert_eq!(replied("application/json", r#"{"detail":1}"#), unsupported);
    }

    #[test]
    fn a_json_null_is_sent_and_an_absent_option_is_omitted() {
        let mut body = Map::new();
        put(&mut body, "value", &Json::Null).unwrap();
        put(&mut body, "list", &vec![Json::Null, Json::from(1)]).unwrap();
        put(&mut body, "unset", &None::<Json>).unwrap();
        put(&mut body, "set", &Some(Json::Null)).unwrap();
        assert_eq!(
            Json::Object(body),
            serde_json::json!({"value": null, "list": [null, 1], "set": null})
        );
    }

    #[test]
    fn reply_preserves_exact_ieee754_doubles_only_for_windows_display_and_capture() {
        let scale = f64::from(1.04_f32);
        let x = 90.33333333333333_f64;
        let body = serde_json::json!({
            "currentScreen": { "devicePixelRatio": scale },
            "x": x,
        })
        .to_string()
        .into_bytes();
        let (hk, hv) = exact_runner::json::EXACT_NUMBERS_HEADER;
        let marked = Outcome::Response(Response {
            status: 200,
            headers: vec![(hk.into(), hv.into())],
            body: body.clone(),
        });
        let plain = Outcome::Response(Response {
            status: 200,
            headers: Vec::new(),
            body,
        });

        for name in [
            "window-management.getScreenDetails",
            "screen-capture.captureScreens",
        ] {
            let decoded = reply(name, &marked).unwrap();
            assert_eq!(
                decoded["currentScreen"]["devicePixelRatio"]
                    .as_f64()
                    .map(f64::to_bits),
                Some(scale.to_bits()),
                "{name}"
            );
            assert_eq!(
                decoded["x"].as_f64().map(f64::to_bits),
                Some(x.to_bits()),
                "{name}"
            );
            // Non-Windows or Route::Agent replies (unmarked) retain serde_json behavior.
            let base = reply(name, &plain).unwrap();
            assert_ne!(base["x"].as_f64().map(f64::to_bits), Some(x.to_bits()));
        }

        // Unrelated Rust module bindings (e.g. macOS geolocation) retain base
        // serde_json float decoding regardless of headers.
        let geo_body = serde_json::json!({ "longitude": x })
            .to_string()
            .into_bytes();
        for headers in [Vec::new(), vec![(hk.into(), hv.into())]] {
            let outcome = Outcome::Response(Response {
                status: 200,
                headers,
                body: geo_body.clone(),
            });
            let geo = reply("geolocation.getCurrentPosition", &outcome).unwrap();
            let lon = geo["longitude"].as_f64().unwrap();
            assert_eq!(lon.to_bits(), 90.33333333333331_f64.to_bits());
            assert_eq!((lon * 1.5).round(), 135.0);
        }
    }
}
