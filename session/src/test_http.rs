//! What a hostless session gives `exact:http`. No request leaves the process: neither
//! transport below opens a socket or asks a resolver.
use crate::carried::Issued;
use crate::test_faults::Faults;
use exact_engine_api::{Kind, Reply, Work};
use exact_js_ibex::capsec_carriers::{CarrierError, HttpRequest, HttpResponse, HttpTransport};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::{Arc, Mutex, MutexGuard};

/// The transport and the session share the call the worker is running.
#[derive(Clone)]
pub(crate) struct Http(Arc<Shared>);

struct Shared {
    /// `None` withholds every reply, as the verifier's walk does for a Contract source.
    replies: Option<Faults>,
    call: Mutex<Call>,
}

#[derive(Default)]
struct Call {
    issued: Option<Issued>,
    withheld: bool,
}

impl Http {
    pub fn new(replies: Option<Faults>) -> Self {
        let call = Mutex::default();
        Self(Arc::new(Shared { replies, call }))
    }

    fn call(&self) -> MutexGuard<'_, Call> {
        self.0.call.lock().expect("hostless HTTP call")
    }

    pub fn begin(&self, issued: Issued) {
        *self.call() = Call {
            issued: Some(issued),
            withheld: false,
        };
    }

    pub fn target(&self) -> (String, Kind) {
        let call = self.call();
        let issued = call.issued.as_ref().expect("a call the session issued");
        (issued.target.clone(), issued.capability.kind())
    }

    /// The call's reply, or `None` while the reply to its request is withheld.
    pub fn end(&self, reply: Reply) -> Option<Reply> {
        if let (Some(faults), Reply::Called(result)) = (&self.0.replies, &reply) {
            faults.lock().called(self.target().0, result);
        }
        (!self.call().withheld).then_some(reply)
    }
}

impl HttpTransport for Http {
    /// The grant check needs an address. A name that is not this machine's gets a public one.
    fn resolve_ips(&self, host: &str) -> Result<Vec<IpAddr>, String> {
        let literal = host.trim_start_matches('[').trim_end_matches(']');
        Ok(match literal.parse() {
            Ok(ip) => vec![ip],
            Err(_) if host == "localhost" || host.ends_with(".localhost") => {
                vec![Ipv6Addr::LOCALHOST.into(), Ipv4Addr::LOCALHOST.into()]
            }
            Err(_) => vec![Ipv4Addr::new(93, 184, 216, 34).into()],
        })
    }

    fn send_hop(
        &self,
        request: &HttpRequest,
        _: IpAddr,
        _: &mut dyn FnMut(usize) -> Result<(), CarrierError>,
    ) -> Result<HttpResponse<Box<dyn std::io::Read>>, CarrierError> {
        let mut call = self.call();
        let Some(faults) = &self.0.replies else {
            call.withheld = true;
            return Err(CarrierError::Transport("the reply is withheld".into()));
        };
        let issued = call.issued.clone().expect("a call the session issued");
        let work = Work {
            capability: issued.capability,
            target: issued.target,
            method: request.method.as_str().into(),
            url: request.url.clone(),
            headers: request.headers.clone(),
            body: request.body.clone(),
            forced: false,
            cacheable: false,
        };
        match faults.lock().send(work) {
            Ok(Reply::Response {
                status,
                headers,
                body,
            }) => Ok(HttpResponse {
                status,
                headers,
                body: Box::new(std::io::Cursor::new(body)),
            }),
            Ok(Reply::Failed { message, .. }) | Err(message) => {
                Err(CarrierError::Transport(message))
            }
            Ok(_) => unreachable!("a fetch fixture gives a response or a failure"),
        }
    }
}
