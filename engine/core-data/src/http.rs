//! The requests of HTTP sources, and the functions that build one and read its reply.
use super::*;
use alloc::sync::{Arc, Weak};
use core::marker::Send;

#[cfg(not(exact_picture_cache))]
type PictureLease = spin::Once<Release>;

#[cfg(exact_picture_cache)]
#[derive(Debug, Default)]
pub(super) struct PictureLease {
    release: spin::Once<Release>,
    source: String,
    refresh: bool,
    version: core::sync::atomic::AtomicU64,
}

#[cfg(exact_picture_cache)]
impl PictureLease {
    pub(super) fn new(source: &str, refresh: bool) -> Self {
        Self {
            source: source.into(),
            refresh,
            ..Self::default()
        }
    }
}

type Lease = Arc<PictureLease>;
pub(super) struct Release(Option<Box<dyn FnOnce() + Send + Sync>>);

impl core::fmt::Debug for Release {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("Release")
    }
}

impl Drop for Release {
    fn drop(&mut self) {
        if let Some(f) = self.0.take() {
            f();
        }
    }
}

/// A transport can tie a release action to one resource answer. Neither a late reply
/// nor a copy of the address extends its lifetime (LLP 1162.003 D3).
#[derive(Clone, Debug)]
pub struct Picture(Weak<PictureLease>);

impl Picture {
    /// Whether a resource still wants the picture.
    pub fn live(&self) -> bool {
        self.0.strong_count() != 0
    }

    /// The worker can hand a request to the host after a second account change.
    #[cfg(exact_picture_cache)]
    pub fn mark_account(&self, version: u64) {
        if let Some(lease) = self.0.upgrade() {
            lease
                .version
                .store(version, core::sync::atomic::Ordering::Release);
        }
    }

    #[cfg(exact_picture_cache)]
    pub fn with_source(&self, read: impl FnOnce(&str, bool, u64)) {
        if let Some(lease) = self.0.upgrade() {
            read(
                &lease.source,
                lease.refresh,
                lease.version.load(core::sync::atomic::Ordering::Acquire),
            );
        }
    }

    /// A picture has one release owner. Only the transport that accepts its answer
    /// may register this callback, once across all clones.
    pub fn on_release(&self, release: impl FnOnce() + Send + Sync + 'static) {
        let release = Release(Some(Box::new(release)));
        if let Some(lease) = self.0.upgrade() {
            let mut installed = false;
            #[cfg(exact_picture_cache)]
            let lease = &lease.release;
            lease.call_once(|| {
                installed = true;
                release
            });
            debug_assert!(installed, "picture already has a release owner");
        }
    }
}

#[cfg(all(test, debug_assertions))]
#[test]
#[should_panic(expected = "picture already has a release owner")]
fn a_picture_has_only_one_release_owner() {
    let lease = Lease::default();
    let picture = Picture(Arc::downgrade(&lease));
    picture.on_release(|| {});
    picture.clone().on_release(|| {});
}

/// A refresh keeps the last picture until its replacement commits.
#[derive(Clone, Default)]
pub(super) enum Http {
    #[default]
    Idle,
    Asking(HttpRequest),
    Picture {
        asking: Option<Box<(HttpRequest, Lease)>>,
        shown: Option<Lease>,
    },
}

impl Http {
    pub(super) fn ask(&self, work: &HttpWork) -> Self {
        let request = work.request.clone();
        match &work.picture {
            Some(lease) => Self::Picture {
                asking: Some(Box::new((request, lease.clone()))),
                shown: match self {
                    Self::Picture { shown, .. } => shown.clone(),
                    _ => None,
                },
            },
            None => Self::Asking(request),
        }
    }

    pub(super) fn pending(&self) -> Option<&HttpRequest> {
        match self {
            Self::Idle => None,
            Self::Asking(request) => Some(request),
            Self::Picture { asking, .. } => Some(&asking.as_ref()?.0),
        }
    }

    pub(super) fn finish(&mut self, answered: bool) {
        if let Self::Picture { asking, shown } = self {
            if let Some(next) = asking.take().filter(|_| answered) {
                *shown = Some(next.1);
            }
        } else {
            *self = Self::Idle;
        }
    }
}

impl HttpWork {
    pub fn picture(&self) -> Option<Picture> {
        self.picture
            .as_ref()
            .map(|lease| Picture(Arc::downgrade(lease)))
    }
}

pub const REQUEST_BODIES: bool = cfg!(exact_request_bodies);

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
    pub(super) picture: Option<Lease>,
    /// The most milliseconds the whole request may take.
    #[cfg(exact_timeouts)]
    pub timeout: Option<u32>,
    /// Whether each argument is finite. Only a document releases any other request.
    #[cfg(not(exact_core_product))]
    pub finite: bool,
}

pub struct IssuedHttp {
    pub capability: Capability,
    pub work: HttpWork,
}
