//! Windows Credential Manager + DPAPI secrets store, Platform Crypto Provider (TPM 2.0) P-256
//! hardware keys, and Windows Hello presence verification (LLP 1279 step 5d, P12).

use super::cancel_tracker::CancelTracker;
use super::crypto_util::{
    decode_secret_envelope, encode_secret_envelope, hashed_file_path, remove_file_if_exists,
    stricter_unlock_policy, write_file_atomic,
};
use super::tpm2_wire::{
    check_tpm2_response, create_child_p256, flush_context, load_child, Tpm2Host, Tpm2KeyStore,
    Tpm2Transport, WINDOWS_PCP_SRK_HANDLE,
};
use crate::app_code::{query_platform_main, DesktopPlatformMainSlot};
use exact_service_secrets::native::{
    Accessible, KeyOptions, NativeSecretStore, SecretError, SecretOptions, UnlockPolicy,
};
use std::{
    ffi::c_void,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    ptr,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};
use windows::{
    core::{factory, HRESULT, HSTRING, PCWSTR, PWSTR},
    Security::Credentials::UI::{
        UserConsentVerificationResult, UserConsentVerifier, UserConsentVerifierAvailability,
    },
    Win32::{
        Foundation::{LocalFree, ERROR_NOT_FOUND, ERROR_NO_SUCH_LOGON_SESSION, HLOCAL, HWND},
        Security::{
            Credentials::{
                CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_ENTERPRISE,
                CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
            },
            Cryptography::{
                CryptProtectData, CryptUnprotectData, NCryptFreeObject, NCryptOpenStorageProvider,
                CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB, MS_PLATFORM_CRYPTO_PROVIDER,
                NCRYPT_PROV_HANDLE,
            },
        },
        System::{
            TpmBaseServices::{
                Tbsi_Context_Create, Tbsip_Context_Close, Tbsip_Submit_Command,
                TBS_COMMAND_LOCALITY_ZERO, TBS_COMMAND_PRIORITY_NORMAL, TBS_CONTEXT_PARAMS2,
                TBS_CONTEXT_PARAMS2_0,
            },
            WinRT::{
                IUserConsentVerifierInterop, RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED,
            },
        },
    },
};
use windows_future::{AsyncStatus, IAsyncOperation};

const CRED_MAX_BLOB_BYTES: usize = 2560;

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn win_hashed_path(dir: &Path, dev: bool, app_id: &str, name: &str, ext: &str) -> PathBuf {
    hashed_file_path(
        dir,
        &[
            if dev { b"dev" } else { b"app" },
            app_id.as_bytes(),
            name.as_bytes(),
        ],
        ext,
    )
}

pub(super) fn query_windows_hwnd(slot: &DesktopPlatformMainSlot) -> Option<HWND> {
    let raw = query_platform_main(slot, |h| h.windows_hwnd as usize)?;
    (raw != 0).then_some(HWND(raw as *mut c_void))
}

struct RoGuard(bool);
impl Drop for RoGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { RoUninitialize() };
        }
    }
}

/// Checks whether the Windows Platform Crypto Provider (hardware TPM 2.0) is usable.
pub fn probe_windows_tpm() -> Result<(), String> {
    let mut prov = NCRYPT_PROV_HANDLE::default();
    unsafe { NCryptOpenStorageProvider(&mut prov, MS_PLATFORM_CRYPTO_PROVIDER, 0) }
        .map_err(|e| format!("Windows Platform Crypto Provider (TPM) unavailable ({e})"))?;
    let _ = unsafe { NCryptFreeObject(prov.into()) };
    Ok(())
}

/// Queries Windows Hello `UserConsentVerifier.CheckAvailabilityAsync()` without showing any UI.
pub fn probe_windows_hello() -> Result<u32, String> {
    let _ro = RoGuard(unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok());
    let op = UserConsentVerifier::CheckAvailabilityAsync()
        .map_err(|e| format!("UserConsentVerifier unavailable: {e}"))?;
    let avail = op
        .join()
        .map_err(|e| format!("CheckAvailabilityAsync failed: {e}"))?;
    Ok(avail.0 as u32)
}

type PresenceVerifier = dyn Fn(UnlockPolicy, Option<&str>, Option<HWND>, &AtomicBool) -> Result<(), SecretError>
    + Send
    + Sync;

struct HelloGate {
    platform_main: DesktopPlatformMainSlot,
    cancels: CancelTracker<Arc<AtomicBool>>,
    verifier: Arc<PresenceVerifier>,
}

impl HelloGate {
    fn new(platform_main: DesktopPlatformMainSlot) -> Self {
        Self {
            platform_main,
            cancels: CancelTracker::default(),
            verifier: Arc::new(live_windows_hello),
        }
    }

    fn verify(
        &self,
        stored: UnlockPolicy,
        requested: UnlockPolicy,
        prompt: Option<&str>,
        scope: (u64, u64),
    ) -> Result<(), SecretError> {
        let policy = stricter_unlock_policy(stored, requested);
        if policy == UnlockPolicy::None {
            return Ok(());
        }
        let flag = Arc::new(AtomicBool::new(false));
        if !self.cancels.begin(scope.0, scope.1, flag.clone()) {
            return Err(hello_cancelled());
        }
        let res = (self.verifier)(
            policy,
            prompt,
            query_windows_hwnd(&self.platform_main),
            &flag,
        );
        self.cancels.finish(scope.0, scope.1);
        res
    }

    fn cancel_request(&self, opening: u64, request: u64) {
        self.cancels
            .cancel(opening, request, |f| f.store(true, Ordering::Release));
    }

    fn cancel_opening(&self, opening: u64) {
        self.cancels
            .cancel_opening(opening, |f| f.store(true, Ordering::Release));
    }
}

fn serr(code: &'static str, msg: impl Into<String>) -> SecretError {
    SecretError::new(code, msg)
}

fn hello_cancelled() -> SecretError {
    serr("E_CANCELLED", "Windows Hello verification was cancelled")
}

fn live_windows_hello(
    unlock: UnlockPolicy,
    prompt: Option<&str>,
    hwnd: Option<HWND>,
    cancel: &AtomicBool,
) -> Result<(), SecretError> {
    if unlock == UnlockPolicy::None {
        return Ok(());
    }
    if cancel.load(Ordering::Acquire) {
        return Err(hello_cancelled());
    }
    let avail = UserConsentVerifierAvailability(
        probe_windows_hello().map_err(|w| serr("E_PRESENCE", w))? as i32,
    );
    if avail != UserConsentVerifierAvailability::Available {
        let detail = match avail {
            UserConsentVerifierAvailability::DeviceNotPresent => {
                "Windows Hello biometric/PIN device is not present"
            }
            UserConsentVerifierAvailability::NotConfiguredForUser => {
                "Windows Hello is not configured for the current user"
            }
            UserConsentVerifierAvailability::DisabledByPolicy => {
                "Windows Hello is disabled by system policy"
            }
            UserConsentVerifierAvailability::DeviceBusy => "Windows Hello device is busy",
            _ => "Windows Hello is unavailable",
        };
        return Err(serr("E_PRESENCE", detail));
    }
    let _ro = RoGuard(unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok());
    let msg = HSTRING::from(
        prompt
            .filter(|p| !p.trim().is_empty())
            .unwrap_or("Verify your identity to access this secret"),
    );
    let pe = |label: &'static str| {
        move |e: windows::core::Error| serr("E_PRESENCE", format!("{label}: {e}"))
    };
    let op: IAsyncOperation<UserConsentVerificationResult> = match hwnd {
        Some(win_hwnd) => {
            let interop = factory::<UserConsentVerifier, IUserConsentVerifierInterop>()
                .map_err(pe("IUserConsentVerifierInterop"))?;
            unsafe { interop.RequestVerificationForWindowAsync(win_hwnd, &msg) }
                .map_err(pe("RequestVerificationForWindowAsync"))?
        }
        None => UserConsentVerifier::RequestVerificationAsync(&msg)
            .map_err(pe("RequestVerificationAsync"))?,
    };
    loop {
        if cancel.load(Ordering::Acquire) {
            let _ = op.Cancel();
            return Err(hello_cancelled());
        }
        let status = op.Status().map_err(pe("IAsyncInfo::Status"))?;
        match status {
            AsyncStatus::Started => thread::sleep(Duration::from_millis(10)),
            AsyncStatus::Completed => break,
            AsyncStatus::Canceled => return Err(hello_cancelled()),
            _ => {
                return Err(serr(
                    "E_PRESENCE",
                    format!("Windows Hello async failed ({})", status.0),
                ))
            }
        }
    }
    match op.GetResults().map_err(pe("GetResults"))? {
        UserConsentVerificationResult::Verified => Ok(()),
        UserConsentVerificationResult::Canceled => Err(hello_cancelled()),
        UserConsentVerificationResult::RetriesExhausted => Err(serr(
            "E_PRESENCE",
            "Windows Hello verification retries exhausted",
        )),
        r => Err(serr(
            "E_PRESENCE",
            format!("Windows Hello verification failed ({})", r.0),
        )),
    }
}

pub fn dpapi_crypt(protect: bool, target: &str, input: &[u8]) -> Result<Vec<u8>, SecretError> {
    let (mut data, mut entropy, desc) =
        (input.to_vec(), target.as_bytes().to_vec(), to_wide(target));
    let in_b = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: if data.is_empty() {
            ptr::null_mut()
        } else {
            data.as_mut_ptr()
        },
    };
    let ent = CRYPT_INTEGER_BLOB {
        cbData: entropy.len() as u32,
        pbData: entropy.as_mut_ptr(),
    };
    let mut out_b = CRYPT_INTEGER_BLOB::default();
    let res = unsafe {
        if protect {
            CryptProtectData(
                &in_b,
                PCWSTR(desc.as_ptr()),
                Some(&ent),
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_b,
            )
        } else {
            CryptUnprotectData(
                &in_b,
                None,
                Some(&ent),
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_b,
            )
        }
    };
    res.map_err(|e| {
        let op = if protect {
            "CryptProtectData"
        } else {
            "CryptUnprotectData"
        };
        serr("E_UNAVAILABLE", format!("{op} failed: {e}"))
    })?;
    Ok(unsafe {
        if out_b.pbData.is_null() {
            Vec::new()
        } else {
            let s = std::slice::from_raw_parts(out_b.pbData, out_b.cbData as usize).to_vec();
            let _ = LocalFree(Some(HLOCAL(out_b.pbData.cast())));
            s
        }
    })
}

fn is_cred_absent(code: HRESULT) -> bool {
    code == HRESULT::from_win32(ERROR_NOT_FOUND.0)
        || code == HRESULT::from_win32(ERROR_NO_SUCH_LOGON_SESSION.0)
}

/// Per-session Windows Credential Manager (`<= 2560 B`) + DPAPI (`> 2560 B`) secret store (P12).
pub struct WindowsSecretStore {
    app_id: String,
    dev: bool,
    dpapi_dir: PathBuf,
    hello: HelloGate,
    lock: Mutex<()>,
}

impl WindowsSecretStore {
    pub fn new(app_id: String, dev: bool, dpapi_dir: PathBuf) -> Self {
        Self::new_with_platform(app_id, dev, dpapi_dir, Arc::default())
    }

    pub fn new_with_platform(
        app_id: String,
        dev: bool,
        dpapi_dir: PathBuf,
        platform_main: DesktopPlatformMainSlot,
    ) -> Self {
        Self {
            app_id,
            dev,
            dpapi_dir,
            hello: HelloGate::new(platform_main),
            lock: Mutex::new(()),
        }
    }

    fn target_name(&self, name: &str) -> String {
        if self.dev {
            format!("exact:dev:{}:{name}", self.app_id)
        } else {
            format!("exact:{}:{name}", self.app_id)
        }
    }

    fn dpapi_path(&self, name: &str) -> PathBuf {
        win_hashed_path(&self.dpapi_dir, self.dev, &self.app_id, name, "dpapi")
    }

    fn read_cred(&self, target: &str) -> Result<Option<Vec<u8>>, SecretError> {
        let mut cred_ptr = ptr::null_mut();
        if let Err(e) = unsafe {
            CredReadW(
                PCWSTR(to_wide(target).as_ptr()),
                CRED_TYPE_GENERIC,
                None,
                &mut cred_ptr,
            )
        } {
            return if is_cred_absent(e.code()) {
                Ok(None)
            } else {
                Err(serr("E_UNAVAILABLE", format!("CredReadW failed: {e}")))
            };
        }
        Ok(Some(unsafe {
            let len = (*cred_ptr).CredentialBlobSize as usize;
            let data = if len == 0 || (*cred_ptr).CredentialBlob.is_null() {
                Vec::new()
            } else {
                std::slice::from_raw_parts((*cred_ptr).CredentialBlob, len).to_vec()
            };
            CredFree(cred_ptr.cast());
            data
        }))
    }

    fn write_cred(&self, target: &str, value: &[u8], acc: Accessible) -> Result<bool, SecretError> {
        let (mut target_w, mut user_w, mut blob) =
            (to_wide(target), to_wide(&self.app_id), value.to_vec());
        let cred = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(target_w.as_mut_ptr()),
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: if blob.is_empty() {
                ptr::null_mut()
            } else {
                blob.as_mut_ptr()
            },
            Persist: match acc {
                Accessible::AfterFirstUnlock | Accessible::WhenUnlocked => CRED_PERSIST_ENTERPRISE,
                _ => CRED_PERSIST_LOCAL_MACHINE,
            },
            UserName: PWSTR(user_w.as_mut_ptr()),
            ..Default::default()
        };
        if let Err(e) = unsafe { CredWriteW(&cred, 0) } {
            return if e.code() == HRESULT::from_win32(ERROR_NO_SUCH_LOGON_SESSION.0) {
                Ok(false)
            } else {
                Err(serr("E_UNAVAILABLE", format!("CredWriteW failed: {e}")))
            };
        }
        Ok(true)
    }

    fn delete_cred(&self, target: &str) -> Result<(), SecretError> {
        if let Err(e) =
            unsafe { CredDeleteW(PCWSTR(to_wide(target).as_ptr()), CRED_TYPE_GENERIC, None) }
        {
            if !is_cred_absent(e.code()) {
                return Err(serr("E_IO", format!("CredDeleteW failed: {e}")));
            }
        }
        Ok(())
    }

    fn remove_dpapi_file(&self, name: &str) -> Result<(), SecretError> {
        remove_file_if_exists(
            &self.dpapi_path(name),
            &format!("remove DPAPI secret `{name}`"),
        )
    }

    fn verify_and_read(
        &self,
        target: &str,
        name: &str,
        o: &SecretOptions,
    ) -> Result<Option<Vec<u8>>, SecretError> {
        let found = {
            let _g = self.lock.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(raw) = self.read_cred(target)? {
                Some(decode_secret_envelope(&raw)?)
            } else {
                match fs::read(self.dpapi_path(name)) {
                    Ok(enc) => Some(decode_secret_envelope(&dpapi_crypt(false, target, &enc)?)?),
                    Err(e) if e.kind() == ErrorKind::NotFound => None,
                    Err(e) => return Err(serr("E_IO", format!("read DPAPI secret `{name}`: {e}"))),
                }
            }
        };
        let stored = found.as_ref().map_or(UnlockPolicy::None, |(p, _)| *p);
        self.hello
            .verify(stored, o.unlock, o.prompt.as_deref(), o.scope)?;
        Ok(found.map(|(_, payload)| payload))
    }
}

impl NativeSecretStore for WindowsSecretStore {
    fn read(&self, name: &str, o: &SecretOptions) -> Result<Option<Vec<u8>>, SecretError> {
        self.verify_and_read(&self.target_name(name), name, o)
    }

    fn write(&self, name: &str, value: &[u8], o: &SecretOptions) -> Result<(), SecretError> {
        let target = self.target_name(name);
        let _ = self.verify_and_read(&target, name, o)?;
        let enveloped = encode_secret_envelope(o.unlock, value);
        let _g = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        if enveloped.len() <= CRED_MAX_BLOB_BYTES
            && self.write_cred(&target, &enveloped, o.accessible)?
        {
            self.remove_dpapi_file(name)?;
        } else {
            // The credential goes last: `read` prefers it, so a failure keeps the old value.
            let enc = dpapi_crypt(true, &target, &enveloped)?;
            write_file_atomic(&self.dpapi_path(name), &enc)
                .map_err(|e| serr("E_IO", format!("commit DPAPI secret `{name}`: {e}")))?;
            self.delete_cred(&target)?;
        }
        Ok(())
    }

    fn delete(&self, name: &str, o: &SecretOptions) -> Result<(), SecretError> {
        let target = self.target_name(name);
        let _ = self.verify_and_read(&target, name, o)?;
        let _g = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let (cr, dr) = (self.delete_cred(&target), self.remove_dpapi_file(name));
        cr?;
        dr
    }

    fn cancel_request(&self, opening: u64, request: u64) {
        self.hello.cancel_request(opening, request);
    }
    fn cancel_opening(&self, opening: u64) {
        self.hello.cancel_opening(opening);
    }
}

struct TbsSession(*mut c_void);

impl TbsSession {
    fn open() -> Result<Self, SecretError> {
        probe_windows_tpm().map_err(|w| serr("E_UNSUPPORTED", w))?;
        let params = TBS_CONTEXT_PARAMS2 {
            version: 2,
            Anonymous: TBS_CONTEXT_PARAMS2_0 { asUINT32: 0x4 },
        };
        let mut ctx = ptr::null_mut();
        let rc = unsafe {
            Tbsi_Context_Create((&params as *const TBS_CONTEXT_PARAMS2).cast(), &mut ctx)
        };
        if rc != 0 || ctx.is_null() {
            return Err(serr(
                "E_UNSUPPORTED",
                format!("Tbsi_Context_Create failed (status=0x{rc:08x})"),
            ));
        }
        Ok(Self(ctx))
    }
}

impl Tpm2Transport for TbsSession {
    fn transact(&self, cmd: &[u8]) -> Result<Vec<u8>, SecretError> {
        let (mut resp, mut rlen) = (vec![0u8; 4096], 4096u32);
        let rc = unsafe {
            Tbsip_Submit_Command(
                self.0,
                TBS_COMMAND_LOCALITY_ZERO,
                TBS_COMMAND_PRIORITY_NORMAL,
                cmd,
                resp.as_mut_ptr(),
                &mut rlen,
            )
        };
        if rc != 0 {
            return Err(serr(
                "E_CRYPTO",
                format!("Tbsip_Submit_Command failed (status=0x{rc:08x})"),
            ));
        }
        resp.truncate(rlen as usize);
        check_tpm2_response(&resp)?;
        Ok(resp)
    }
}

impl Drop for TbsSession {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { Tbsip_Context_Close(self.0) };
        }
    }
}

pub struct WindowsTpmHost {
    app_id: String,
    dev: bool,
    key_dir: PathBuf,
    hello: HelloGate,
}

impl Tpm2Host for WindowsTpmHost {
    fn probe(&self) -> Result<(), SecretError> {
        probe_windows_tpm().map_err(|w| serr("E_UNSUPPORTED", w))
    }

    fn key_path(&self, name: &str) -> PathBuf {
        win_hashed_path(&self.key_dir, self.dev, &self.app_id, name, "tpm2key")
    }

    fn check_policy(&self, stored: UnlockPolicy, o: &KeyOptions) -> Result<(), SecretError> {
        self.hello
            .verify(stored, o.unlock, o.prompt.as_deref(), o.scope)
    }

    fn create_child(&self) -> Result<(Vec<u8>, Vec<u8>), SecretError> {
        let tbs = TbsSession::open()?;
        create_child_p256(&tbs, WINDOWS_PCP_SRK_HANDLE)
    }

    fn with_loaded<T>(
        &self,
        priv_b: &[u8],
        pub_b: &[u8],
        f: impl FnOnce(&dyn Tpm2Transport, u32) -> Result<T, SecretError>,
    ) -> Result<T, SecretError> {
        let tbs = TbsSession::open()?;
        let handle = load_child(&tbs, WINDOWS_PCP_SRK_HANDLE, priv_b, pub_b)?;
        let res = f(&tbs, handle);
        flush_context(&tbs, handle);
        res
    }

    fn cancel_request(&self, opening: u64, request: u64) {
        self.hello.cancel_request(opening, request);
    }
    fn cancel_opening(&self, opening: u64) {
        self.hello.cancel_opening(opening);
    }
}

/// Per-session Windows TPM 2.0 hardware-key store over Platform Crypto Provider SRK (P12).
pub type WindowsTpmKeyStore = Tpm2KeyStore<WindowsTpmHost>;

impl WindowsTpmKeyStore {
    pub fn new(app_id: String, dev: bool) -> Self {
        let dir = super::app_data_dir(&super::AppIdentity::new(app_id.clone(), dev)).join("tpm2");
        Self::new_in_dir_with_platform(app_id, dev, dir, Arc::default())
    }

    pub fn new_in_dir_with_platform(
        app_id: String,
        dev: bool,
        key_dir: PathBuf,
        platform_main: DesktopPlatformMainSlot,
    ) -> Self {
        Self::from_host(WindowsTpmHost {
            app_id,
            dev,
            key_dir,
            hello: HelloGate::new(platform_main),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_code_services::crypto_util::encode_tpm_key_file;
    use exact_service_secrets::native::HardwareKeyStore;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn windows_secret_and_tpm_stores_separate_dev_and_prod() {
        let prod_s =
            WindowsSecretStore::new("com.example.win".into(), false, PathBuf::from("C:\\tmp\\p"));
        let dev_s =
            WindowsSecretStore::new("com.example.win".into(), true, PathBuf::from("C:\\tmp\\d"));
        assert_ne!(prod_s.target_name("tok"), dev_s.target_name("tok"));
        assert_ne!(prod_s.dpapi_path("tok"), dev_s.dpapi_path("tok"));

        let (prod_k, dev_k) = (
            WindowsTpmKeyStore::new("com.example.win".into(), false),
            WindowsTpmKeyStore::new("com.example.win".into(), true),
        );
        assert_ne!(prod_k.host.key_dir, dev_k.host.key_dir);
        assert_ne!(prod_k.host.key_path("sig"), dev_k.host.key_path("sig"));
    }

    #[test]
    fn b13_windows_dpapi_errors_propagate_and_large_write_replaces_small_cred() {
        let tmp = tempfile::tempdir().unwrap();
        let store = WindowsSecretStore::new(
            format!("com.example.b13.{}", std::process::id()),
            true,
            tmp.path().to_path_buf(),
        );
        let opts = SecretOptions::default();
        let bad = store.dpapi_path("blocked");
        fs::create_dir_all(&bad).unwrap();
        assert_eq!(store.read("blocked", &opts).unwrap_err().code, "E_IO");
        assert_eq!(store.delete("blocked", &opts).unwrap_err().code, "E_IO");
        fs::remove_dir(&bad).unwrap();

        store.write("swap", b"small-old", &opts).unwrap();
        let big = vec![b'B'; 4096];
        store.write("swap", &big, &opts).unwrap();
        assert_eq!(store.read("swap", &opts).unwrap(), Some(big));
        store.delete("swap", &opts).unwrap();
        assert_eq!(store.read("swap", &opts).unwrap(), None);
    }

    #[test]
    fn b14_stored_unlock_policy_and_window_hwnd_are_enforced_without_caller_unlock() {
        let tmp = tempfile::tempdir().unwrap();
        let (calls, last_pol, last_hwnd, allow) = (
            Arc::new(AtomicUsize::new(0)),
            Arc::new(Mutex::new(UnlockPolicy::None)),
            Arc::new(Mutex::new(0usize)),
            Arc::new(AtomicBool::new(true)),
        );
        let (cv, pv, hv, av) = (
            calls.clone(),
            last_pol.clone(),
            last_hwnd.clone(),
            allow.clone(),
        );
        let verifier: Arc<PresenceVerifier> = Arc::new(move |pol, _, hwnd, _| {
            cv.fetch_add(1, Ordering::SeqCst);
            *pv.lock().unwrap() = pol;
            *hv.lock().unwrap() = hwnd.map_or(0, |h| h.0 as usize);
            if av.load(Ordering::SeqCst) {
                Ok(())
            } else {
                Err(serr("E_PRESENCE", "denied"))
            }
        });
        let (slot, sentinel): (DesktopPlatformMainSlot, usize) = (Arc::default(), 0x1234_5678);
        *slot.lock().unwrap() = Some(Arc::new(move |closure, done| {
            let mut h = exact_library_session::abi::PlatformHandles::empty(
                exact_library_session::abi::platform_kind::WINDOWS,
            );
            h.windows_hwnd = sentinel as *mut c_void;
            closure.run_with(&h);
            done(Ok(()));
        }));

        let mut store = WindowsSecretStore::new_with_platform(
            format!("com.example.b14.{}", std::process::id()),
            true,
            tmp.path().to_path_buf(),
            slot.clone(),
        );
        store.hello.verifier = verifier.clone();
        let (def, protect) = (
            SecretOptions::default(),
            SecretOptions {
                unlock: UnlockPolicy::UserPresence,
                ..Default::default()
            },
        );
        store.write("guarded", b"top-secret", &protect).unwrap();
        assert_eq!(
            (calls.load(Ordering::SeqCst), *last_hwnd.lock().unwrap()),
            (1, sentinel)
        );
        assert_eq!(
            store.read("guarded", &def).unwrap().as_deref(),
            Some(&b"top-secret"[..])
        );
        assert_eq!(
            (calls.load(Ordering::SeqCst), *last_pol.lock().unwrap()),
            (2, UnlockPolicy::UserPresence)
        );

        allow.store(false, Ordering::SeqCst);
        assert_eq!(store.read("guarded", &def).unwrap_err().code, "E_PRESENCE");
        assert_eq!(
            store.write("guarded", b"x", &def).unwrap_err().code,
            "E_PRESENCE"
        );
        assert_eq!(
            store.delete("guarded", &def).unwrap_err().code,
            "E_PRESENCE"
        );
        allow.store(true, Ordering::SeqCst);
        store.delete("guarded", &def).unwrap();

        let mut keys = WindowsTpmKeyStore::new_in_dir_with_platform(
            format!("com.example.b14k.{}", std::process::id()),
            true,
            tmp.path().join("tpm"),
            slot,
        );
        keys.host.hello.verifier = verifier;
        write_file_atomic(
            &keys.host.key_path("guarded_k"),
            &encode_tpm_key_file(UnlockPolicy::BiometryAny, b"priv", b"pub"),
        )
        .unwrap();
        allow.store(false, Ordering::SeqCst);
        let kd = KeyOptions::default();
        assert_eq!(
            keys.sign("guarded_k", b"msg", &kd).unwrap_err().code,
            "E_PRESENCE"
        );
        assert_eq!(*last_pol.lock().unwrap(), UnlockPolicy::BiometryAny);
        assert_eq!(
            keys.delete("guarded_k", &kd).unwrap_err().code,
            "E_PRESENCE"
        );
    }
}
