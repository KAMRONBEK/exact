use std::time::Duration;
#[cfg(feature = "http-tls")]
use ureq::tls::{RootCerts, TlsConfig};
use ureq::RequestBuilder;

const CONNECT: Duration = Duration::from_secs(5);
const TOTAL: Duration = Duration::from_secs(15);

/// Give a request at least the milliseconds that its source's `timeout` allows.
pub(crate) fn allow<B>(request: RequestBuilder<B>, limit: Option<u32>) -> RequestBuilder<B> {
    let Some(limit) = limit else { return request };
    let limit = Duration::from_millis(limit.into());
    let config = request.config().timeout_connect(Some(limit.max(CONNECT)));
    config.timeout_global(Some(limit.max(TOTAL))).build()
}

pub(crate) fn agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .timeout_connect(Some(CONNECT))
        .timeout_global(Some(TOTAL))
        .proxy(None);
    #[cfg(feature = "http-tls")]
    let config = config.tls_config(
        TlsConfig::builder()
            .root_certs(RootCerts::PlatformVerifier)
            .build(),
    );
    config.build().into()
}
