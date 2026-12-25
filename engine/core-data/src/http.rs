//! The requests of HTTP sources, and the functions that build one and read its reply.
use super::*;

pub type FetchRequest =
    fn(&Plan, &FetchesRow, &[Value], Option<&str>) -> Result<HttpRequest, Failure>;
/// A page reply uses the nodes and string bytes left after the committed prefix.
/// The decoder owns its diagnostics so a refused page is never projected twice.
pub type PageReply = fn(&Plan, &FetchesRow, TypesId, &[u8], (u64, usize)) -> Answer;
/// A reply decoded against the value its target holds: what the reply leaves equal is the
/// held value's own allocation.
pub type FetchReply = fn(&Plan, &FetchesRow, TypesId, &[u8], Option<&Value>) -> Option<Value>;

/// Linked only when the plan reads failure records.
pub struct FetchFailures {
    pub decode: fn(&Plan, &FetchesRow, TypesId, &[u8]) -> Failure,
    pub http_reason: fn(&Plan, &FetchesRow, &[u8]) -> String,
}

#[derive(Clone, Copy)]
pub struct FetchLink {
    pub request: FetchRequest,
    pub page: Option<PageReply>,
    pub reply: FetchReply,
    pub failure: Option<&'static FetchFailures>,
}

#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(debug_assertions, derive(Debug))]
pub struct HttpRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

#[derive(Clone)]
#[cfg_attr(debug_assertions, derive(Debug))]
pub struct HttpWork {
    pub target: String,
    pub request: HttpRequest,
    pub forced: bool,
    pub cacheable: bool,
    /// The most milliseconds the whole request may take.
    #[cfg(exact_timeouts)]
    pub timeout: Option<u32>,
}

pub struct IssuedHttp {
    pub capability: Capability,
    pub work: HttpWork,
}
