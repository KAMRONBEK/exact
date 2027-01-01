//! `ibex_vm` bridge for [`CapSecSession`] and [`ExactHttpCarrier`].
use crate::download;
use crate::host::borrow_vm_str;
use crate::upload;
use exact_grants::is_local_network;
use exact_service_authority::{CapSecSession, DenialReason, DenialRecord};
use exact_service_http::download::{Download, Written, NO_REPLY_FILES};
use exact_service_http::upload::{RequestBody, NO_APP_FILES};
use exact_service_http::{
    is_disallowed_metadata_ip, is_globally_routable_ip, is_localhost, request_too_large,
    CarrierError, ExactHttpCarrier, HttpResponse, HttpTransport, LOCAL_NETWORK_GRANT,
};
use ibex_bc::CapManifest;
use ibex_heap::ElementsKind;
use ibex_value::Value as JsValue;
use ibex_vm::cap_table::RevocationEpoch;
use ibex_vm::descriptor::freeze_object;
use ibex_vm::modules_rt::CapabilityResolver;
use ibex_vm::object::{
    alloc_array, alloc_object_with_proto, array_push, get_prop_result, put_own_prop_unchecked,
};
use ibex_vm::Vm;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

/// Host HTTP transport extended with JavaScript option readers for `exactBodyFrom` and
/// `exactBodyTo`. Default methods refuse app files without linking either reader (P9).
pub trait JsHttpTransport: HttpTransport {
    /// [`upload::read`] if this transport can send app files, or else what the app can do instead.
    fn file_bodies(&self) -> Result<upload::Read, &'static str> {
        Err(NO_APP_FILES)
    }

    /// [`download::read`] if this transport can write a reply to an app file, or else what the
    /// app can do instead.
    fn file_replies(&self) -> Result<download::Read, &'static str> {
        Err(NO_REPLY_FILES)
    }
}

/// Result returned by [`revoke_all`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RevocationReport {
    pub session_epoch: u64,
    pub vm_epoch: RevocationEpoch,
}

/// Coordinated session and VM revocation: revokes `session`, invokes `vm.revoke_all_caps()`,
/// and runs `on_transport_teardown` outside internal locks.
pub fn revoke_all(
    session: &CapSecSession,
    vm: &mut Vm,
    on_transport_teardown: impl FnOnce(),
) -> RevocationReport {
    let session_epoch = session.revoke();
    let vm_epoch = vm.revoke_all_caps();
    on_transport_teardown();
    RevocationReport {
        session_epoch,
        vm_epoch,
    }
}

/// Convert a [`CarrierError`] into a frozen guest JS exception (`CAP_DENIED` on capability denial,
/// `RangeError` on byte limits, `TypeError` on invalid inputs and transport errors).
pub(crate) fn carrier_error_js(vm: &mut Vm, error: CarrierError) -> JsValue {
    match error {
        CarrierError::Denied(denial) => cap_denied_js(vm, &denial),
        CarrierError::InvalidInput(msg) => vm.make_type_error(&msg),
        CarrierError::HeapBudgetExceeded(msg) => vm.make_range_error(&msg),
        CarrierError::Transport(msg) => vm.make_type_error(&msg),
    }
}

#[derive(Clone)]
struct HttpBinding {
    carrier: Arc<ExactHttpCarrier>,
    waited: Option<Arc<AtomicBool>>,
    files: Result<upload::Read, &'static str>,
    replies: Result<download::Read, &'static str>,
}

/// Gate 1 + Gate 2 [`CapabilityResolver`] bridging [`CapSecSession`] into `ibex_vm::Vm`.
#[derive(Clone)]
pub struct CapSecResolver {
    session: CapSecSession,
    http: Option<HttpBinding>,
    secrets: Option<crate::capsec_secrets::Mint>,
    #[cfg(feature = "direct")]
    direct_app: Option<crate::capsec_direct::Mint>,
    #[cfg(feature = "direct")]
    direct_table: Option<crate::capsec_direct::Mint>,
}

impl CapSecResolver {
    /// Create a resolver wired to `session`. Attach carriers via builder methods before installing
    /// on `vm.set_cap_resolver(Box::new(resolver))`.
    pub fn new(session: CapSecSession) -> Self {
        Self {
            session,
            http: None,
            secrets: None,
            #[cfg(feature = "direct")]
            direct_app: None,
            #[cfg(feature = "direct")]
            direct_table: None,
        }
    }

    pub fn with_http(self, backend: Arc<dyn JsHttpTransport>) -> Self {
        self.attach_http(backend, None)
    }

    /// Like [`Self::with_http`], but a request leaves only while the gate is armed. The host
    /// arms it for the duration of a declared operation, so evaluating the module or calling
    /// any other export sends nothing.
    pub(crate) fn with_gated_http(
        self,
        backend: Arc<dyn JsHttpTransport>,
        gate: &crate::CallGate,
    ) -> Self {
        self.attach_http(backend, Some(gate))
    }

    fn attach_http(
        mut self,
        backend: Arc<dyn JsHttpTransport>,
        gate: Option<&crate::CallGate>,
    ) -> Self {
        let files = backend.file_bodies();
        let replies = backend.file_replies();
        let carrier = ExactHttpCarrier::new(self.session.clone(), backend);
        let carrier = match gate {
            Some(gate) => carrier.gated(gate.armed.clone()),
            None => carrier,
        };
        self.http = Some(HttpBinding {
            carrier: Arc::new(carrier),
            waited: gate.map(|gate| gate.waited.clone()),
            files,
            replies,
        });
        self
    }

    /// Bind `exact:secrets` to what `mint` makes.
    pub(crate) fn with_secrets(mut self, mint: crate::capsec_secrets::Mint) -> Self {
        self.secrets = Some(mint);
        self
    }

    #[cfg(feature = "direct")]
    pub(crate) fn with_direct_app(mut self, mint: crate::capsec_direct::Mint) -> Self {
        self.direct_app = Some(mint);
        self
    }

    #[cfg(feature = "direct")]
    pub(crate) fn with_direct_table(mut self, mint: crate::capsec_direct::Mint) -> Self {
        self.direct_table = Some(mint);
        self
    }

    pub(crate) fn has_direct(&self) -> bool {
        #[cfg(feature = "direct")]
        {
            self.direct_app.is_some() || self.direct_table.is_some()
        }
        #[cfg(not(feature = "direct"))]
        {
            false
        }
    }

    fn mint_http_binding(&self, vm: &mut Vm, principal: &str) -> Result<JsValue, JsValue> {
        let Some(binding) = self.http.clone() else {
            return Err(vm.make_cap_denied_error(
                DenialReason::OutsideGrant.as_str(),
                "net.fetch",
                "exact:http carrier not configured",
            ));
        };
        let pkg = principal.to_string();
        let (fetch_fn, _) = vm
            .mint_host_cap(
                "exact:http.fetch",
                Box::new(move |vm, _this, args| {
                    // Set before the request, so a failure or a refusal ends the press too.
                    if let Some(waited) = &binding.waited {
                        waited.store(true, Ordering::Relaxed);
                    }
                    let Some(url) = args.first().copied().and_then(|v| js_str(vm, v)) else {
                        return Err(vm.make_type_error("http.fetch(url, method?) requires a URL"));
                    };
                    if let Some(options) = args.get(1).copied().filter(|v| v.is_object()) {
                        let url = url.into_owned();
                        let (method, headers, body, to) =
                            http_options(vm, options, binding.files, binding.replies, false)?;
                        let limit = http_headroom(vm);
                        let began = Instant::now();
                        let answer = binding
                            .carrier
                            .fetch_to(&pkg, &url, &method, headers, body, limit, to);
                        exclude_wait(vm, began);
                        return match answer {
                            Ok((resp, written)) => http_response_js(vm, resp, written),
                            Err(err) => Err(carrier_error_js(vm, err)),
                        };
                    }
                    let method = args
                        .get(1)
                        .copied()
                        .and_then(|v| js_str(vm, v))
                        .unwrap_or(Cow::Borrowed("GET"));
                    let body = args
                        .get(2)
                        .copied()
                        .and_then(|v| js_str(vm, v))
                        .map(Cow::into_owned)
                        .unwrap_or_default();
                    let began = Instant::now();
                    let fetch_res = binding.carrier.fetch_simple(
                        &pkg,
                        &url,
                        &method,
                        body.into_bytes(),
                        http_headroom(vm),
                    );
                    drop(method);
                    drop(url);
                    exclude_wait(vm, began);
                    match fetch_res {
                        Ok(resp) => {
                            let text = String::from_utf8_lossy(&resp.body);
                            let sp = vm
                                .alloc_str(&text)
                                .map_err(|_| vm.make_range_error("out of memory"))?;
                            Ok(JsValue::from_string(sp))
                        }
                        Err(err) => Err(carrier_error_js(vm, err)),
                    }
                }),
            )
            .map_err(|_| vm.make_range_error("capability table exhausted"))?;
        wrap_frozen_binding(vm, &[("fetch", fetch_fn)])
    }
}

/// A script's time limit stops a loop that never ends. Waiting for a server, sending a file
/// or running a compiled function does not count.
pub(crate) fn exclude_wait(vm: &mut Vm, began: Instant) {
    if let Some(deadline) = vm.deadline() {
        vm.set_deadline(deadline.checked_add(began.elapsed()));
    }
}

impl CapabilityResolver for CapSecResolver {
    /// Lock-free Gate 1 capability ceiling check (never consults narrowed `session_grant`).
    fn allows(&self, package_id: &str, cap_spec: &str) -> bool {
        #[cfg(feature = "direct")]
        if package_id == "app"
            && ((cap_spec == "exact:app" && self.direct_app.is_some())
                || (cap_spec == "exact:table" && self.direct_table.is_some()))
        {
            return true;
        }
        self.session
            .policy()
            .allows_capability_binding(package_id, cap_spec)
    }

    /// Gate 1 whole-module check verifying [`ApprovedDeployRecord`] (if configured) and
    /// every `(package_id, cap_spec)` declared in `CapManifest`.
    fn verify_module_load(
        &self,
        ibc_bytes: &[u8],
        manifest: Option<&CapManifest>,
    ) -> Result<(), String> {
        if let Some(record) = self.session.approval_record() {
            record.verify_module_load(ibc_bytes, self.session.policy())?;
        }
        if let Some(m) = manifest {
            for (pkg, cap) in &m.capabilities {
                if !self.allows(pkg, cap) {
                    return Err(format!(
                        "Gate 1 refusal: capability `{cap}` denied for package `{pkg}`"
                    ));
                }
            }
        }
        Ok(())
    }

    /// Gate 2 bind-time minting invoked by manifest-checked `BuiltinId::HostCapResolve` (`405`).
    fn resolve(
        &mut self,
        vm: &mut Vm,
        package_id: &str,
        cap_spec: &str,
    ) -> Result<JsValue, JsValue> {
        if !self.allows(package_id, cap_spec) {
            return Err(vm.make_cap_denied_error(
                DenialReason::OutsideGrant.as_str(),
                cap_spec,
                "capability denied by resolved policy",
            ));
        }
        match cap_spec {
            "exact:http" => self.mint_http_binding(vm, package_id),
            "exact:secrets" => match &self.secrets {
                Some(mint) => mint(vm, package_id),
                None => Err(vm.make_cap_denied_error(
                    DenialReason::OutsideGrant.as_str(),
                    "secret.keep",
                    "exact:secrets carrier not configured",
                )),
            },
            #[cfg(feature = "direct")]
            "exact:app" => match &self.direct_app {
                Some(mint) => mint(vm, package_id),
                None => Err(vm.make_cap_denied_error(
                    DenialReason::OutsideGrant.as_str(),
                    "exact:app",
                    "exact:app direct functions not configured",
                )),
            },
            #[cfg(feature = "direct")]
            "exact:table" => match &self.direct_table {
                Some(mint) => mint(vm, package_id),
                None => Err(vm.make_cap_denied_error(
                    DenialReason::OutsideGrant.as_str(),
                    "exact:table",
                    "exact:table carrier not configured",
                )),
            },
            other => Err(vm.make_cap_denied_error(
                DenialReason::OutsideGrant.as_str(),
                other,
                "unsupported virtual capability specifier",
            )),
        }
    }
}

pub(crate) fn cap_denied_js(vm: &mut Vm, denial: &DenialRecord) -> JsValue {
    let message = match denial.suggested_minimal_grant.as_deref() {
        Some(LOCAL_NETWORK_GRANT) => Some(
            "the address is on the local network. Add `net.fetch local-network` to `grants`".into(),
        ),
        Some(hint) if denial.reason == DenialReason::OutsideGrant => missing_origin(hint),
        _ => None,
    };
    let message = message.unwrap_or(Cow::Borrowed("capability denied"));
    vm.make_cap_denied_error(denial.reason.as_str(), &denial.cap, &message)
}

/// An origin refusal precedes DNS. A name may still need a grant for its resolved address.
fn missing_origin(hint: &str) -> Option<Cow<'static, str>> {
    let origin = hint.strip_prefix("net.fetch origin=")?.split(' ').next()?;
    let (scheme, authority) = origin.split_once("://")?;
    let usual = match scheme {
        "https" => ":443",
        "http" => ":80",
        _ => return None,
    };
    let (host, _) = authority.rsplit_once(':')?;
    let address = host.trim_matches(['[', ']']).parse::<IpAddr>().ok();
    if address.is_some_and(is_disallowed_metadata_ip) {
        return None;
    }
    if is_localhost(host) {
        return Some("capability denied. Use a loopback IP in the URL and grant that origin with `net.fetch`".into());
    }
    let local = is_local_network(host, false);
    if local && address.is_none() {
        return Some("capability denied. Add `net.fetch local-network` to `grants`".into());
    }
    if scheme == "http" && !is_local_network(host, true) {
        return Some(format!("capability denied. Use HTTPS for {host}. Plain HTTP needs a local name and a local address").into());
    }
    let origin = origin.strip_suffix(usual).unwrap_or(origin);
    let mut message = format!("capability denied. Add `net.fetch {origin}` to `grants`");
    if local {
        message.push_str(", or `net.fetch local-network` for the local network");
    } else if address.is_none_or(is_globally_routable_ip) {
        message.push_str(", or `net.fetch https:` for every public HTTPS server");
    }
    Some(message.into())
}

pub(crate) fn js_str(vm: &Vm, val: JsValue) -> Option<Cow<'_, str>> {
    if !val.is_string() {
        return None;
    }
    let ptr = val.as_ptr()?;
    Some(borrow_vm_str(vm, ptr))
}

type HttpOptions = (String, Vec<(String, String)>, RequestBody, Option<Download>);

pub(crate) fn http_headroom(vm: &Vm) -> usize {
    vm.heap
        .max_heap_bytes
        .saturating_sub(vm.heap.charged_bytes())
}

pub(crate) fn http_bytes(vm: &Vm, body: JsValue) -> Option<&[u8]> {
    use ibex_heap::{ArrayBufferCell, CellHeader, CellKind, TypedArrayCell};
    let view = ibex_vm::dataview::try_dataview_parts(vm, body);
    let source = view.map_or(body, |(buffer, _, _)| JsValue::from_object(buffer));
    let bytes = ibex_seam::views::as_bytes(vm, source)?;
    if bytes.is_empty() {
        // as_bytes also returns an empty slice after transfer. Only an attached
        // buffer can mean an intentionally empty upload.
        let raw = vm.heap.ptr_to_raw(source.as_ptr()?);
        // SAFETY: as_bytes verified the cell kind and the borrow prevents GC.
        let handle = unsafe {
            match (*raw.cast::<CellHeader>()).kind()? {
                CellKind::ArrayBuffer => (*raw.cast::<ArrayBufferCell>()).ept_handle,
                CellKind::TypedArray => (*raw.cast::<TypedArrayCell>()).ept_handle,
                _ => return None,
            }
        };
        if !vm.heap.ept.is_buffer_attached(handle) {
            return None;
        }
    }
    match view {
        Some((_, start, len)) => bytes.get(start..start.checked_add(len)?),
        None => Some(bytes),
    }
}

fn http_body(vm: &mut Vm, body: JsValue) -> Result<Vec<u8>, JsValue> {
    use ibex_seam::views::{as_latin1_bytes, as_utf16_bytes};
    fn encode(chars: impl Iterator<Item = char> + Clone, limit: usize) -> Option<Vec<u8>> {
        let len = chars.clone().map(char::len_utf8).sum::<usize>();
        (len <= limit).then(|| {
            let mut text = String::with_capacity(len);
            text.extend(chars);
            text.into_bytes()
        })
    }
    if body.is_undefined() {
        return Ok(Vec::new());
    }
    let limit = http_headroom(vm);
    let copy = |bytes: &[u8]| (bytes.len() <= limit).then(|| bytes.to_vec());
    let bytes = if let Some(raw) = as_latin1_bytes(vm, body) {
        if raw.is_ascii() {
            copy(raw)
        } else {
            encode(raw.iter().copied().map(char::from), limit)
        }
    } else if let Some(raw) = as_utf16_bytes(vm, body) {
        let units = raw
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(u16::from_le_bytes);
        encode(
            char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)),
            limit,
        )
    } else if let Some(bytes) = http_bytes(vm, body) {
        copy(bytes)
    } else {
        return Err(vm.make_type_error(
            "fetch: body must be a string, an attached ArrayBuffer or an in-bounds view",
        ));
    };
    bytes.ok_or_else(|| vm.make_range_error(&request_too_large(limit)))
}

pub(crate) fn http_options(
    vm: &mut Vm,
    options: JsValue,
    files: Result<upload::Read, &str>,
    replies: Result<download::Read, &str>,
    timed: bool,
) -> Result<HttpOptions, JsValue> {
    use ibex_seam::views::ArrayView;
    let mut scope = vm.root_scope();
    let options = scope.root(options);
    let vm = scope.vm();
    let field = |vm: &mut Vm, name: &str| {
        let atom = vm.roots.atoms.intern(name);
        get_prop_result(vm, vm.root_at(options.index()), atom, None)
    };
    let method = field(vm, "method")?;
    let method = if method.is_undefined() {
        "GET".to_owned()
    } else {
        match js_str(vm, method) {
            Some(text) => text.into_owned(),
            None => return Err(vm.make_type_error("fetch: method must be a string")),
        }
    };
    let file = field(vm, "exactBodyFrom")?;
    let file = match files {
        _ if file.is_undefined() => None,
        Ok(read) => Some(read(vm, file, &method)?),
        Err(why) => return Err(vm.make_type_error(why)),
    };
    let body = field(vm, "body")?;
    if file.is_some() && !body.is_undefined() {
        let why = "fetch: a request has one body: body or exactBodyFrom";
        return Err(vm.make_type_error(why));
    }
    let bytes = http_body(vm, body)?;
    let held = bytes.len();
    let body = file.map_or(RequestBody::Bytes(bytes), RequestBody::File);
    let to = field(vm, "exactBodyTo")?;
    let to = match replies {
        _ if to.is_undefined() => None,
        Ok(read) => Some(read(vm, to, &method)?),
        Err(why) => return Err(vm.make_type_error(why)),
    };
    // The actor reads its own. A call that waits here for the reply has no deadline.
    if !timed && !field(vm, "exactTimeout")?.is_undefined() {
        let why = "exactTimeout needs a source in dataActor.sources. Leave it out here";
        return Err(vm.make_type_error(why));
    }
    let headers = field(vm, "headers")?;
    if headers.is_undefined() {
        return Ok((method, Vec::new(), body, to));
    }
    if !headers.is_object() {
        return Err(vm.make_type_error("fetch: headers must be an object"));
    }
    let entries = ibex_vm::descriptor::builtin_object_keys_values_entries(vm, headers, 2)?;
    let Some(list) = ArrayView::new(vm, entries) else {
        return Err(vm.make_type_error("fetch: expected header entries"));
    };
    // Many fields can reference one string. Bound their combined size before
    // expanding those references into separate native copies.
    let limit = http_headroom(vm);
    let Some(mut remaining) = limit.checked_sub(held) else {
        return Err(vm.make_range_error(&request_too_large(limit)));
    };
    let mut pairs = Vec::new();
    for entry in list {
        let pair = ArrayView::new(vm, entry);
        let text = |i| js_str(vm, pair?.get(i)?);
        let (Some(name), Some(value)) = (text(0), text(1)) else {
            return Err(vm.make_type_error("fetch: each header value must be a string"));
        };
        let Some(left) = remaining.checked_sub(name.len() + value.len()) else {
            return Err(vm.make_range_error(&request_too_large(limit)));
        };
        remaining = left;
        pairs.push((name.into_owned(), value.into_owned()));
    }
    Ok((method, pairs, body, to))
}

#[test]
fn an_oversized_body_is_refused_before_reading_headers() {
    for binary in [false, true] {
        let mut vm = Vm::new(ibex_vm::VmConfig::default()).unwrap();
        let body = if binary {
            JsValue::from_object(ibex_vm::typed_array::alloc_array_buffer(&mut vm, 8193).unwrap())
        } else {
            JsValue::from_string(vm.alloc_str(&"語".repeat(3000)).unwrap())
        };
        // Reading the invalid headers first would give a TypeError.
        let options =
            wrap_frozen_binding(&mut vm, &[("body", body), ("headers", JsValue::FALSE)]).unwrap();
        vm.heap.max_heap_bytes = vm.heap.charged_bytes() + 8192;
        let exception = http_options(&mut vm, options, Err(""), Err(""), true).unwrap_err();
        let name = vm.roots.atoms.intern("name");
        let kind = get_prop_result(&mut vm, exception, name, None).unwrap();
        assert_eq!(js_str(&vm, kind).as_deref(), Some("RangeError"));
    }
}

pub(crate) fn http_response_js(
    vm: &mut Vm,
    resp: HttpResponse,
    written: Option<Written>,
) -> Result<JsValue, JsValue> {
    let mut joined = BTreeMap::<String, String>::new();
    let mut set_cookies = Vec::<String>::new();
    for (name, value) in resp.headers {
        let lower = name.to_ascii_lowercase();
        if lower == "set-cookie" {
            set_cookies.push(value.clone());
        }
        joined
            .entry(lower)
            .and_modify(|all| {
                all.push_str(", ");
                all.push_str(&value);
            })
            .or_insert(value);
    }
    let mut scope = vm.root_scope();
    let vm = scope.vm();
    let oom = |vm: &mut Vm| vm.make_range_error("out of memory");
    let object =
        alloc_object_with_proto(vm, ibex_value::HeapPtr32::NULL, 8).map_err(|_| oom(vm))?;
    let r_headers = vm.push_root(JsValue::from_object(object));
    for (name, value) in &joined {
        let text = vm.alloc_str(value).map_err(|_| oom(vm))?;
        let atom = vm.roots.atoms.intern(name);
        let live = vm.root_at(r_headers).as_ptr().unwrap();
        put_own_prop_unchecked(vm, live, atom, JsValue::from_string(text)).map_err(|_| oom(vm))?;
    }
    freeze_object(vm, vm.root_at(r_headers).as_ptr().unwrap());
    let cookies_arr =
        alloc_array(vm, set_cookies.len(), ElementsKind::PackedValues).map_err(|_| oom(vm))?;
    let r_cookies = vm.push_root(JsValue::from_object(cookies_arr));
    for value in &set_cookies {
        let text = vm.alloc_str(value).map_err(|_| oom(vm))?;
        let live = vm.root_at(r_cookies).as_ptr().unwrap();
        array_push(vm, live, JsValue::from_string(text)).map_err(|_| oom(vm))?;
    }
    freeze_object(vm, vm.root_at(r_cookies).as_ptr().unwrap());
    let buffer =
        ibex_vm::typed_array::alloc_array_buffer_from_box(vm, resp.body.into_boxed_slice())
            .map_err(|_| oom(vm))?;
    let r_body = vm.push_root(JsValue::from_object(buffer));
    let written = match written {
        Some(Written { path, bytes }) => {
            let path = vm.alloc_str(&path).map_err(|_| oom(vm))?;
            let (path, bytes) = (JsValue::from_string(path), JsValue::from_f64(bytes as f64));
            Some(wrap_frozen_binding(
                vm,
                &[("path", path), ("bytes", bytes)],
            )?)
        }
        None => None,
    };
    let fields = [
        ("status", JsValue::from_f64(f64::from(resp.status))),
        ("headers", vm.root_at(r_headers)),
        ("setCookies", vm.root_at(r_cookies)),
        ("body", vm.root_at(r_body)),
        ("exactBodyTo", written.unwrap_or(JsValue::UNDEFINED)),
    ];
    let set = fields.len() - usize::from(written.is_none());
    wrap_frozen_binding(vm, &fields[..set])
}

#[test]
fn http_response_preserves_individual_set_cookies() {
    use ibex_seam::views::ArrayView;
    let mut vm = Vm::new(ibex_vm::VmConfig::default()).unwrap();
    let first = "session=abc; Path=/; Expires=Wed, 21 Oct 2026 07:28:00 GMT; HttpOnly";
    let second = "csrf=xyz; Path=/; SameSite=Lax";
    let response = http_response_js(
        &mut vm,
        HttpResponse {
            status: 200,
            headers: vec![
                ("Set-Cookie".into(), first.into()),
                ("set-cookie".into(), second.into()),
                ("Content-Type".into(), "application/json".into()),
            ],
            body: Vec::new(),
        },
        None,
    )
    .unwrap();
    let cookies_atom = vm.roots.atoms.intern("setCookies");
    let cookies = get_prop_result(&mut vm, response, cookies_atom, None).unwrap();
    let view = ArrayView::new(&vm, cookies).unwrap();
    assert_eq!(view.len(), 2);
    assert_eq!(js_str(&vm, view.get(0).unwrap()).as_deref(), Some(first));
    assert_eq!(js_str(&vm, view.get(1).unwrap()).as_deref(), Some(second));
    let headers_atom = vm.roots.atoms.intern("headers");
    let headers = get_prop_result(&mut vm, response, headers_atom, None).unwrap();
    let set_cookie_atom = vm.roots.atoms.intern("set-cookie");
    let joined = get_prop_result(&mut vm, headers, set_cookie_atom, None).unwrap();
    assert_eq!(
        js_str(&vm, joined).as_deref(),
        Some(format!("{first}, {second}").as_str()),
    );
    let without = HttpResponse {
        status: 200,
        headers: Vec::new(),
        body: Vec::new(),
    };
    let response = http_response_js(&mut vm, without, None).unwrap();
    let cookies = get_prop_result(&mut vm, response, cookies_atom, None).unwrap();
    assert_eq!(ArrayView::new(&vm, cookies).unwrap().len(), 0);
}

pub(crate) fn wrap_frozen_binding(
    vm: &mut Vm,
    entries: &[(&str, JsValue)],
) -> Result<JsValue, JsValue> {
    let saved = vm.push_root(JsValue::UNDEFINED);
    for (_, val) in entries {
        vm.push_root(*val);
    }
    let obj_ptr = alloc_object_with_proto(
        vm,
        ibex_value::HeapPtr32::NULL,
        entries.len().max(1).min(u16::MAX as usize) as u16,
    )
    .map_err(|_| {
        vm.pop_roots(saved);
        vm.make_range_error("out of memory")
    })?;
    let r_obj = vm.push_root(JsValue::from_object(obj_ptr));
    for (idx, (name, _)) in entries.iter().enumerate() {
        let atom = vm.roots.atoms.intern(name);
        let live_obj = vm.root_at(r_obj).as_ptr().unwrap();
        let live_val = vm.root_at(saved + 1 + idx);
        if put_own_prop_unchecked(vm, live_obj, atom, live_val).is_err() {
            vm.pop_roots(saved);
            return Err(vm.make_range_error("out of memory"));
        }
    }
    let final_ptr = vm.root_at(r_obj).as_ptr().unwrap();
    freeze_object(vm, final_ptr);
    let out = JsValue::from_object(final_ptr);
    vm.pop_roots(saved);
    Ok(out)
}
