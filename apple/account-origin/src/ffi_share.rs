//! The share sheet joins the app's refresh of this login and turn (LLP 1172.016 E2).
use crate::carrier::{Answer, Carrier, HostTransport, Request, SendDone, SheetDone};
use crate::launch::read_provider;
use exact_apple_auth::{KeychainBackend, Security};
use exact_auth_oauth::{AuthSessionController, Refreshed};
use exact_engine_api::FailureKind;
use exact_secrets::LeasedBackend;
use std::ffi::{c_char, c_void, CString};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(super) fn refresh(
    store: &impl LeasedBackend,
    record: &str,
    revision: u64,
    turn: u64,
    carrier: Arc<dyn Carrier>,
    end: Instant,
    mut wait: impl FnMut(Duration),
) -> Option<()> {
    let (auth, _, profile, second) = read_provider(record).ok()?;
    let profile = profile.map(|url| (auth.issuer.clone(), url));
    let transport = HostTransport::gated(carrier, 1, Default::default(), profile).configured(&auth);
    let mut login = AuthSessionController::new(auth, store, transport).ok()?;
    if let Some((client, resource)) = second {
        login = login.with_second_client(&client, &resource).ok()?;
    }
    login.load_initial().ok()?;
    while login.committed() == revision && login.turn() == turn && Instant::now() < end {
        // Joined sends nothing. Try the lease again in case the app failed without
        // rotating. The controller checks the turn under the lease before sending.
        match login.refresh_access().ok()? {
            Refreshed::Joined => {
                let left = end.checked_duration_since(Instant::now())?;
                wait(left.min(Duration::from_millis(50)));
            }
            Refreshed::Committed | Refreshed::Superseded => break,
            _ => return None,
        }
    }
    (login.committed() == revision && login.turn() > turn && Instant::now() < end).then_some(())
}

type SendRequest = extern "C" fn(*const c_char, *const c_char, *const u8, usize, u64, *mut c_void);

struct Sheet {
    send: SendRequest,
    end: Instant,
}

impl Carrier for Sheet {
    #[cfg(exact_picture_cache)]
    fn observe_pictures(&self, _: &exact_auth_oauth::AccountSnapshot) {
        unreachable!("a token exchange has no picture sources")
    }

    fn authorize(&self, _: &str, _: &str, done: SheetDone) {
        done(exact_apple_auth::SheetEnd::Failed, String::new())
    }

    fn send(&self, request: Request, done: SendDone) {
        let url = CString::new(request.url).unwrap();
        let headers = CString::new(serde_json::to_string(&request.headers).unwrap()).unwrap();
        let body = if request.method == "POST" {
            request.body.as_ptr()
        } else {
            std::ptr::null()
        };
        let ms = self
            .end
            .saturating_duration_since(Instant::now())
            .as_millis();
        (self.send)(
            url.as_ptr(),
            headers.as_ptr(),
            body,
            request.body.len(),
            ms as u64,
            Box::into_raw(Box::new(done)).cast(),
        );
    }

    fn cancel(&self, _: u64) {}
}

/// # Safety
/// The strings are NUL-terminated. The callback copies the request and answers once.
#[no_mangle]
pub unsafe extern "C" fn exact_share_refresh(
    app: *const c_char,
    directory: *const c_char,
    group: *const c_char,
    record: *const c_char,
    revision: u64,
    turn: u64,
    milliseconds: u64,
    send: SendRequest,
) -> bool {
    let end = Instant::now() + Duration::from_millis(milliseconds.min(10_000));
    let (app, directory, group) = (super::text(app), super::text(directory), super::text(group));
    let ops = Security::in_group(&group);
    let Ok(store) = KeychainBackend::in_directory(ops, &app, super::SERVICE, directory.as_ref())
    else {
        return false;
    };
    let carrier = Arc::new(Sheet { send, end });
    refresh(
        &store,
        &super::text(record),
        revision,
        turn,
        carrier,
        end,
        std::thread::sleep,
    )
    .is_some()
}

/// # Safety
/// The callback returns its completion once, with a body readable for its length.
#[no_mangle]
pub unsafe extern "C" fn exact_share_answer(
    done: *mut c_void,
    status: u16,
    body: *const u8,
    len: usize,
) {
    let done = *Box::from_raw(done.cast::<SendDone>());
    done(if status == 0 {
        Answer::Failed {
            kind: FailureKind::Network,
            message: String::new(),
        }
    } else {
        Answer::Response {
            status,
            headers: vec![],
            body: super::bytes(body, len).to_vec(),
        }
    });
}
