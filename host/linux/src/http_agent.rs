use std::net::{IpAddr, SocketAddr};
use std::sync::Mutex;
use std::time::{Duration, Instant};
#[cfg(feature = "http-tls")]
use ureq::tls::{RootCerts, TlsConfig};
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{ConnectionDetails, Connector, DefaultConnector, NextTimeout};

const CONNECT: Duration = Duration::from_secs(5);
const TOTAL: Duration = Duration::from_secs(15);
/// Long enough for the requests of one page, short enough for a change of network.
const KEPT: Duration = Duration::from_secs(10);

/// Keeps the addresses of a name for [`KEPT`]. ureq asks for them before each request, even one
/// that goes on with an open connection, and its own resolver starts a thread each time.
#[derive(Debug, Default)]
struct Names<R = DefaultResolver> {
    lookup: R,
    kept: Mutex<Vec<(String, Instant, ResolvedSocketAddrs)>>,
}

impl<R: Resolver> Resolver for Names<R> {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        config: &ureq::config::Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let secure = uri.scheme_str() == Some("https");
        let port = uri.port_u16().unwrap_or(if secure { 443 } else { 80 });
        let host = uri.host().unwrap_or_default();
        let bare = host.trim_start_matches('[').trim_end_matches(']');
        if let Ok(ip) = bare.parse::<IpAddr>() {
            let mut only = self.empty();
            only.push(SocketAddr::new(ip, port));
            return Ok(only);
        }
        let name = format!("{host}:{port}");
        {
            let mut kept = self.kept.lock().unwrap();
            kept.retain(|(_, since, _)| since.elapsed() < KEPT);
            if let Some((.., found)) = kept.iter().find(|(kept, ..)| *kept == name) {
                return Ok(found.clone());
            }
        }
        let found = self
            .lookup
            .resolve(uri, config, timeout)
            .map_err(before_request)?;
        let mut kept = self.kept.lock().unwrap();
        kept.push((name, Instant::now(), found.clone()));
        Ok(found)
    }
}

#[derive(Debug)]
struct BeforeRequest(ureq::Error);

impl std::fmt::Display for BeforeRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl std::error::Error for BeforeRequest {}

fn before_request(error: ureq::Error) -> ureq::Error {
    match error {
        ureq::Error::Timeout(_) => error,
        ureq::Error::Io(ref e) if e.kind() == std::io::ErrorKind::TimedOut => error,
        _ => ureq::Error::Other(Box::new(BeforeRequest(error))),
    }
}

pub(crate) fn unsent(error: &ureq::Error) -> bool {
    matches!(error, ureq::Error::Other(e) if e.is::<BeforeRequest>())
}

#[derive(Debug, Default)]
struct Connecting(DefaultConnector);

impl Connector for Connecting {
    type Out = <DefaultConnector as Connector>::Out;

    fn connect(
        &self,
        details: &ConnectionDetails,
        chained: Option<()>,
    ) -> Result<Option<Self::Out>, ureq::Error> {
        // ureq finishes TCP and TLS before returning this transport, with no early data.
        // Its I/O errors after that return carry no proof of which step failed.
        // https://docs.rs/ureq/3.5.2/src/ureq/tls/rustls.rs.html
        self.0.connect(details, chained).map_err(before_request)
    }
}

/// Give a request at least the milliseconds that its source's `timeout` allows.
#[cfg(any(
    feature = "loopback",
    feature = "web-reads",
    all(target_os = "linux", feature = "reads")
))]
pub(crate) fn allow<B>(
    request: ureq::RequestBuilder<B>,
    limit: Option<u32>,
) -> ureq::RequestBuilder<B> {
    let Some(limit) = limit else { return request };
    let limit = Duration::from_millis(limit.into());
    let config = request.config().timeout_connect(Some(limit.max(CONNECT)));
    config.timeout_global(Some(limit.max(TOTAL))).build()
}

/// [`allow`] for a request whose method is not known before it is made.
#[cfg(all(target_os = "linux", feature = "account"))]
pub(crate) fn allowed<B: ureq::AsSendBody>(
    agent: &ureq::Agent,
    request: ureq::http::Request<B>,
    limit: Option<u32>,
) -> ureq::http::Request<B> {
    let Some(limit) = limit else { return request };
    let limit = Duration::from_millis(limit.into());
    let config = agent.configure_request(request);
    let config = config.timeout_connect(Some(limit.max(CONNECT)));
    config.timeout_global(Some(limit.max(TOTAL))).build()
}

type Builder = ureq::config::ConfigBuilder<ureq::typestate::AgentScope>;

fn config() -> Builder {
    let config = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .proxy(None);
    #[cfg(feature = "http-tls")]
    let config = config.tls_config(
        TlsConfig::builder()
            .root_certs(RootCerts::PlatformVerifier)
            .build(),
    );
    config
}

pub(crate) fn agent() -> ureq::Agent {
    within(TOTAL)
}

/// An agent whose requests each end within `total`, their bodies included.
pub(crate) fn within(total: Duration) -> ureq::Agent {
    let config = config()
        .timeout_connect(Some(CONNECT))
        .timeout_global(Some(total));
    configured(config.build())
}

// Automatic redirects would let a later setup failure mark the first request unsent.
// Only a plain picture follows redirects, one request at a time in `reads::still`.
// ureq propagates a failed call without replaying it.
// https://docs.rs/ureq/3.5.2/src/ureq/run.rs.html
pub(crate) fn configured(config: ureq::config::Config) -> ureq::Agent {
    ureq::Agent::with_parts(
        config,
        Connecting::default(),
        Names::<DefaultResolver>::default(),
    )
}

/// An agent for one response without an end, which fails after `idle` without a byte.
#[cfg(feature = "event-streams")]
pub(crate) fn streaming(idle: Duration) -> ureq::Agent {
    let config = config()
        .timeout_resolve(Some(idle))
        .timeout_connect(Some(idle))
        .timeout_per_write(Some(idle))
        .timeout_per_read(Some(idle));
    config.build().into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    use std::sync::Arc;

    #[derive(Debug, Default)]
    struct Counted(Arc<AtomicUsize>);

    impl Resolver for Counted {
        fn resolve(
            &self,
            uri: &ureq::http::Uri,
            _: &ureq::config::Config,
            _: NextTimeout,
        ) -> Result<ResolvedSocketAddrs, ureq::Error> {
            self.0.fetch_add(1, Relaxed);
            if uri.host() == Some("nowhere.test") {
                return Err(ureq::Error::HostNotFound);
            }
            let mut found = self.empty();
            found.push(([192, 0, 2, 7], uri.port_u16().unwrap_or(1)).into());
            Ok(found)
        }
    }

    #[cfg(feature = "web-writes")]
    #[test]
    fn setup_errors_keep_their_step_and_timeouts() {
        use exact_engine_api::{FailureKind, Reply};
        for (error, expected) in [
            (ureq::Error::ConnectionFailed, FailureKind::Unsent),
            (ureq::Error::HostNotFound, FailureKind::Unsent),
            (
                ureq::Error::Io(std::io::ErrorKind::ConnectionRefused.into()),
                FailureKind::Unsent,
            ),
            (
                ureq::Error::Io(std::io::ErrorKind::NetworkUnreachable.into()),
                FailureKind::Unsent,
            ),
            (ureq::Error::Tls("handshake"), FailureKind::Unsent),
            (
                ureq::Error::Timeout(ureq::Timeout::Connect),
                FailureKind::Timeout,
            ),
            (
                ureq::Error::Io(std::io::ErrorKind::TimedOut.into()),
                FailureKind::Timeout,
            ),
        ] {
            let reply = crate::reads::failure(before_request(error));
            assert!(
                matches!(reply, Reply::Failed { kind, .. } if kind == expected),
                "{reply:?}"
            );
        }
    }

    #[test]
    fn a_name_is_looked_up_once_for_the_requests_of_a_page() {
        let asked = Arc::new(AtomicUsize::new(0));
        let names = Names {
            lookup: Counted(asked.clone()),
            kept: Mutex::default(),
        };
        let timeout = NextTimeout {
            after: CONNECT.into(),
            reason: ureq::Timeout::Resolve,
            ..NextTimeout::default()
        };
        let config = ureq::config::Config::default();
        let find = |url: &str| {
            let found = names.resolve(&url.parse().unwrap(), &config, timeout);
            found.map(|found| found.iter().map(ToString::to_string).collect::<Vec<_>>())
        };

        for (url, address) in [
            ("http://127.0.0.1:8974/a.jpg", "127.0.0.1:8974"),
            ("http://127.0.0.1/a.jpg", "127.0.0.1:80"),
            ("https://[::1]/a.jpg", "[::1]:443"),
        ] {
            assert_eq!(find(url).unwrap(), [address]);
        }
        assert_eq!(asked.load(Relaxed), 0);

        for port in [81, 82, 81, 82] {
            let found = find(&format!("http://pictures.test:{port}/a.jpg")).unwrap();
            assert_eq!(found, [format!("192.0.2.7:{port}")]);
        }
        assert_eq!(asked.load(Relaxed), 2);

        assert!(find("http://nowhere.test/").is_err() && find("http://nowhere.test/").is_err());
        assert_eq!(asked.load(Relaxed), 4);

        let long_ago = Instant::now().checked_sub(KEPT).unwrap();
        for (_, since, _) in names.kept.lock().unwrap().iter_mut() {
            *since = long_ago;
        }
        find("http://pictures.test:81/a.jpg").unwrap();
        assert_eq!(asked.load(Relaxed), 5);
        assert_eq!(names.kept.lock().unwrap().len(), 1);
    }
}

#[cfg(all(test, feature = "web-writes"))]
pub(crate) fn test_agent<R: Resolver>(lookup: R) -> ureq::Agent {
    ureq::Agent::with_parts(
        agent().config().clone(),
        Connecting::default(),
        Names {
            lookup,
            kept: Mutex::default(),
        },
    )
}
