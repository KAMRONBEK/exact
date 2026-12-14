//! `wakelock="screen"` on Windows (LLP 1125 D11): a power request of type
//! `PowerRequestDisplayRequired`, set while any element holds the lock and
//! cleared when none does, as Chromium's screen wake lock is on Windows
//! ([PowerCreateRequest](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-powercreaterequest),
//! [PowerSetRequest](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-powersetrequest)).
//! While it is set the display neither dims nor turns off for idleness, and
//! `powercfg /requests` lists the executable under DISPLAY with [`REASON`].
//! As the macOS assertion is, it is the process's, held whether or not the
//! window is in front; the system drops it when the process ends.
//!
//! The presenter says when the holders change (`Presenter::wakelock_held`,
//! read after each turn's commands); a request the system refuses is
//! journaled as `wakelock: unavailable: …`, and asked again at the next
//! change.
#![allow(unsafe_code)]

#[cfg(windows)]
use exact_painted::Presenter;
#[cfg(windows)]
use exact_runner::DataSource;
#[cfg(windows)]
use std::cell::RefCell;

/// What `powercfg /requests` shows beside the executable.
const REASON: &str = "An element says wakelock=\"screen\"";

/// The system's power requests, or a test's.
trait Power {
    type Handle;
    /// A new request, not yet set.
    fn create(&mut self) -> Result<Self::Handle, String>;
    /// Set the request (`on`) or clear it.
    fn set(&mut self, request: &Self::Handle, on: bool) -> Result<(), String>;
}

/// One process's display request: made on the first hold and kept, so
/// holding again only sets it.
struct Request<P: Power> {
    power: P,
    request: Option<P::Handle>,
    held: bool,
}

impl<P: Power> Request<P> {
    fn new(power: P) -> Self {
        Request {
            power,
            request: None,
            held: false,
        }
    }

    /// Hold the display on (`on`) or let it go; `Err` says why the system
    /// refused, and the request is then not held.
    fn hold(&mut self, on: bool) -> Result<(), String> {
        if on == self.held {
            return Ok(());
        }
        let request = match &self.request {
            Some(request) => request,
            None if !on => return Ok(()),
            None => self.request.insert(self.power.create()?),
        };
        self.power.set(request, on)?;
        self.held = on;
        Ok(())
    }
}

#[cfg(windows)]
mod system {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::Power::{
        PowerClearRequest, PowerCreateRequest, PowerRequestDisplayRequired, PowerSetRequest,
    };
    use windows::Win32::System::Threading::{
        POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0,
    };

    pub(super) struct System;

    /// A request handle, closed when dropped (which clears it).
    pub(super) struct Owned(HANDLE);

    impl Drop for Owned {
        fn drop(&mut self) {
            // SAFETY: the handle is this value's, from PowerCreateRequest.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    impl super::Power for System {
        type Handle = Owned;

        fn create(&mut self) -> Result<Owned, String> {
            let mut reason: Vec<u16> = super::REASON.encode_utf16().chain([0]).collect();
            let context = REASON_CONTEXT {
                Version: 0, // POWER_REQUEST_CONTEXT_VERSION
                Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
                Reason: REASON_CONTEXT_0 {
                    SimpleReasonString: PWSTR(reason.as_mut_ptr()),
                },
            };
            // SAFETY: the context and its string outlive the call, which copies them.
            unsafe { PowerCreateRequest(&context) }
                .map(Owned)
                .map_err(|e| format!("the system refused a power request ({e})"))
        }

        fn set(&mut self, request: &Owned, on: bool) -> Result<(), String> {
            // SAFETY: a request handle this process made and still owns.
            let result = unsafe {
                match on {
                    true => PowerSetRequest(request.0, PowerRequestDisplayRequired),
                    false => PowerClearRequest(request.0, PowerRequestDisplayRequired),
                }
            };
            result.map_err(|e| format!("the system refused the display request ({e})"))
        }
    }
}

#[cfg(windows)]
thread_local! {
    static REQUEST: RefCell<Request<system::System>> = RefCell::new(Request::new(system::System));
}

/// Follow the presenter's holders, when they changed since the last call.
#[cfg(windows)]
pub(crate) fn apply<D: DataSource>(p: &mut Presenter<D>) {
    let Some(held) = p.wakelock_held() else {
        return;
    };
    if let Err(why) = REQUEST.with(|r| r.borrow_mut().hold(held)) {
        p.host_mut()
            .runner_mut()
            .log(format!("wakelock: unavailable: {why}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Fake {
        said: Vec<String>,
        refuse_create: bool,
        refuse_set: bool,
    }

    impl Power for Fake {
        type Handle = usize;
        fn create(&mut self) -> Result<usize, String> {
            self.said.push("create".into());
            match self.refuse_create {
                true => Err("refused".into()),
                false => Ok(self.said.len()),
            }
        }
        fn set(&mut self, request: &usize, on: bool) -> Result<(), String> {
            self.said
                .push(format!("{} {request}", ["clear", "set"][on as usize]));
            match self.refuse_set {
                true => Err("refused".into()),
                false => Ok(()),
            }
        }
    }

    #[test]
    fn one_request_is_made_then_set_and_cleared_as_holders_come_and_go() {
        let mut lock = Request::new(Fake::default());
        lock.hold(false).unwrap();
        lock.hold(true).unwrap();
        lock.hold(true).unwrap();
        lock.hold(false).unwrap();
        lock.hold(false).unwrap();
        lock.hold(true).unwrap();
        assert_eq!(lock.power.said, ["create", "set 1", "clear 1", "set 1"]);
        assert!(lock.held);
    }

    #[test]
    fn a_refused_request_is_not_held_and_is_asked_again() {
        let mut lock = Request::new(Fake {
            refuse_create: true,
            ..Fake::default()
        });
        assert!(lock.hold(true).is_err());
        assert!(!lock.held && lock.request.is_none());
        lock.power.refuse_create = false;
        lock.power.refuse_set = true;
        assert!(lock.hold(true).is_err());
        assert!(!lock.held, "a refused set holds nothing");
        lock.power.refuse_set = false;
        lock.hold(true).unwrap();
        assert_eq!(lock.power.said, ["create", "create", "set 2", "set 2"]);
    }

    /// The system's execution state, which has `ES_DISPLAY_REQUIRED` (2)
    /// while any process holds a display request: readable without the
    /// elevation `powercfg /requests` needs.
    #[cfg(windows)]
    fn display_required() -> bool {
        use windows::Win32::System::Power::{CallNtPowerInformation, SystemExecutionState};
        let mut state = 0u32;
        // SAFETY: the output is one ULONG, as the level documents.
        let status = unsafe {
            CallNtPowerInformation(
                SystemExecutionState,
                None,
                0,
                Some((&raw mut state).cast()),
                4,
            )
        };
        assert!(status.is_ok(), "{status:?}");
        state & 2 != 0
    }

    #[cfg(windows)]
    #[test]
    fn the_system_reads_the_display_as_required_while_held() {
        let before = display_required();
        let mut lock = Request::new(system::System);
        lock.hold(true).unwrap();
        assert!(display_required());
        lock.hold(false).unwrap();
        // Another process may hold the display too; then only the hold is seen.
        if !before {
            assert!(!display_required(), "cleared");
            lock.hold(true).unwrap();
            assert!(display_required());
            drop(lock);
            assert!(!display_required(), "closing the request clears it");
        }
    }
}
