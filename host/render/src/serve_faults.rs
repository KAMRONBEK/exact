use super::{asks_agent, Request, Response, Shared};
use exact_runner::runner::faults::Faults;

pub(super) fn driven(request: &Request, shared: &Shared) -> bool {
    let Some((_, query)) = request.target.split_once('?') else {
        return false;
    };
    !shared.delivery.production
        && asks_agent(query)
        && url::form_urlencoded::parse(query.as_bytes())
            .any(|(key, value)| key == "failFetch" && value == "1")
}

pub(super) fn launch(request: &Request, shared: &Shared) -> Result<Option<Faults>, Response> {
    if !driven(request, shared) {
        return Ok(None);
    }
    let parsed = request
        .faults
        .as_deref()
        .and_then(exact_data::envelope::unbase64)
        .filter(|bytes| !bytes.is_empty() && bytes.len() <= 65536)
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .map(|spec| Faults::parse(&spec));
    let message = match parsed {
        Some(Ok(faults)) => return Ok(Some(faults)),
        Some(Err(error)) if error.starts_with("fault entry kind ") => error + " on the web\n",
        _ => "Invalid fetch fixtures.\n".into(),
    };
    Err(Response::text(400, &message).header("Cache-Control", "no-store"))
}
