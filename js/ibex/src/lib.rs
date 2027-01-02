//! Native `ibex3` JavaScript carrier behind `exact_js_api::JsEngine` (`LLP 1208` D2–D5).
//!
//! Runtime-only crate (zero compiler / Oxc dependencies — production mobile binaries link
//! only `ibex-vm` + `ibex-seam` + opted-in host crates; P9). Session authority and HTTP
//! carrier rules live in `exact-service-authority` and `exact-service-http` (`LLP 1279.000` D4).
//!
//! Key guarantees:
//! - **Pair C reusable-cage `RealmTemplate` bursts** (D3): compiles/captures one immutable
//!   `RealmTemplate` per verified `.ibc` module with static prelude `HostCap` slots
//!   for console, crypto and clock calls,
//!   verifying top-level init never invokes any prelude capability, and resets a pooled `Vm`
//!   shell in place (~33 µs, zero `mmap`) on every stateless call. Modules that invoke host
//!   capabilities during top-level init automatically fall back to fresh `.ibc` evaluation.
//! - **Direct canonical byte frames** (D2): decodes `exact_plan::Value` bytes directly onto
//!   the `ibex3` VM heap and encodes JS replies directly back to `exact_plan::Value` bytes
//!   using ordinary ECMAScript `[[Get]]` (`LLP 1198.001` D2), eliminating intermediate Rust
//!   `exact_plan::Value` trees.
//! - **Containment**: hard `max_heap_bytes` covering both JS heap objects and external
//!   `ArrayBuffer` backing stores, wall-clock deadline preemption (`vm.set_deadline`),
//!   intrinsic lockdown (`freeze_intrinsics`), disabled `eval`/`Function` (`disable_eval`),
//!   deterministic `DetachedBufferScope` (`BufferOwnership::DetachedOnReturn`), and immediate
//!   VM drop on containment fault (`live_vm_count() == 0`).

pub mod actor;
mod artifact;
use artifact::{check_profile, verified_module, VerifiedModule};
pub use artifact::{
    fetch_grants, grant_lines, grants_plain_http, has_direct_trailer, secret_grants, socket_grants,
    verify_ibc_bytes,
};
pub mod capsec;
#[cfg(feature = "direct")]
pub mod capsec_direct;
pub mod capsec_secrets;
pub mod carrier;
pub use actor::{ActorState, IbexActorRuntime};
pub use capsec::{CapSecResolver, JsHttpTransport, RevocationReport};
pub use carrier::{IbexAppCarrier, IbexCarrierWorker, LocalCall, LocalRequest};
mod clock;
#[cfg(feature = "test-zone")]
pub use clock::TestClock;
pub mod download;
mod faults;
mod host;
#[cfg(feature = "test-zone")]
pub use host::ConsoleSink;
mod runtime;
mod turn_host;
pub mod upload;
pub use runtime::{signatures_from_plan, IbexRuntime};
pub use turn_host::{TurnCall, TurnHost, PUMP_FUEL, TURN_HOST_GLOBAL};
#[cfg(feature = "intl")]
pub mod intl;
mod web_events;
mod wire;

include!("engine.rs");

#[cfg(test)]
mod tests;

exact_plan::link_ibex_url! { pub mod links; }

/// Give the JNI binding the Android VM handle already held by the host.
/// Only ICU calls attach, on the thread making the call.
///
/// # Safety
/// `vm` must be the live JavaVM pointer returned by GetJavaVM.
#[cfg(target_os = "android")]
#[inline]
pub unsafe fn bind_locale_vm(vm: *mut std::ffi::c_void) {
    #[cfg(any(system_locale, system_display_names))]
    let _ = unsafe { jni::JavaVM::from_raw(vm.cast()) };
    #[cfg(not(any(system_locale, system_display_names)))]
    let _ = vm;
}
