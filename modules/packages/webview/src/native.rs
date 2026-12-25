//! Session-scoped Rust door/host runtime for `@exact/webview` (LLP 1209.003 D1/D2,
//! LLP 1172.008.000 §3.1, LLP 1172.008 E2/E3/E4/E7/E9/E12).
//!
//! Enforces `(app_id, partition_id)` grant scoping, cross-partition isolation, URL
//! navigation allowlists, sign-out partition clearing, Web partition-admin declared
//! refusal, and deterministic `destroy()` teardown with zero global mutable state (P12).

use crate::{
    PartitionKey, PartitionKind, PartitionStore, WebViewError, WebViewHandle, WebViewSession,
    GRANT_ADMIN, PACKAGE_ID, WEB_PARTITIONED_REFUSAL,
};
use exact_module_door::lease::{Admission, HostCoordinatorRegistry, LeaseId, WaiterId};
use exact_module_door::{CallOrigin, DoorError, ModuleDoor, SessionGrants};
use exact_module_schema::Target;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;

/// Outcome of calling an operation through `ModuleDoor` without discarding queued admissions.
#[derive(Clone, Debug, PartialEq)]
pub enum DoorCallOutcome {
    /// The call ran. The second field holds the calls its release woke that other hosts
    /// queued on the same door; each goes to its own host's `drain_woken`.
    Settled(Json, Woken),
    Queued {
        request_id: u64,
        waiter: WaiterId,
    },
}

/// Calls the door granted a lease to, by request ID, in wake order.
pub type Woken = Vec<(u64, LeaseId)>;

/// Declared refusal message for partition administration on Web (LLP 1209.003 D1 row 8).
pub const WEB_PARTITION_ADMIN_REFUSAL: &str = WEB_PARTITIONED_REFUSAL;

/// Per-view URL navigation allowlist policy enforced before initial load and every redirect.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NavigationPolicy {
    pub allowed_origins: BTreeSet<String>,
    pub allow_https_only: bool,
}

impl NavigationPolicy {
    pub fn origins(origins: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            allowed_origins: origins
                .into_iter()
                .map(|o| o.into().to_ascii_lowercase())
                .collect(),
            allow_https_only: true,
        }
    }

    pub fn validate_url(&self, raw: &str) -> Result<String, WebViewError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.len() > 4096 {
            return Err(WebViewError::NavigationBlocked(
                "URL must be 1..=4096 bytes".into(),
            ));
        }
        if trimmed
            .bytes()
            .any(|b| b < 0x20 || b == 0x7f || b == b'\\' || b.is_ascii_whitespace())
        {
            return Err(WebViewError::NavigationBlocked(
                "URL contains forbidden control characters or whitespace".into(),
            ));
        }
        let Some((scheme, rest)) = trimmed.split_once("://") else {
            return Err(WebViewError::NavigationBlocked(
                "URL must include an explicit scheme".into(),
            ));
        };
        let scheme_lc = scheme.to_ascii_lowercase();
        if self.allow_https_only && scheme_lc != "https" {
            return Err(WebViewError::NavigationBlocked(format!(
                "scheme `{scheme_lc}` refused; only `https` is permitted by this policy"
            )));
        }
        if !matches!(scheme_lc.as_str(), "https" | "http") {
            return Err(WebViewError::NavigationBlocked(format!(
                "scheme `{scheme_lc}` is forbidden in WebView navigation"
            )));
        }
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        if authority.is_empty() || authority.contains('@') {
            return Err(WebViewError::NavigationBlocked(
                "URL authority must be a bare host without credentials".into(),
            ));
        }
        let origin = format!("{scheme_lc}://{}", authority.to_ascii_lowercase());
        if !self.allowed_origins.contains(&origin) {
            return Err(WebViewError::NavigationBlocked(format!(
                "origin `{origin}` is outside the WebView navigation allowlist"
            )));
        }
        Ok(origin)
    }
}

/// Session-scoped native WebView host bridging `PartitionStore`, `WebViewSession`,
/// navigation policies, and `ModuleDoor` (`Binding::Real`).
pub struct NativeWebViewHost {
    target: Target,
    store: PartitionStore,
    session: WebViewSession,
    pages: BTreeMap<WebViewHandle, (NavigationPolicy, String)>,
    queued: BTreeMap<u64, (String, BTreeMap<String, Json>)>,
    resumed: Vec<(u64, Result<Json, DoorError>)>,
}

impl NativeWebViewHost {
    pub fn new(
        app_id: impl Into<String>,
        session_id: u64,
        generation: u64,
        target: Target,
        partition_root: impl AsRef<Path>,
    ) -> Self {
        Self {
            target,
            store: PartitionStore::new(partition_root),
            session: WebViewSession::new(app_id, session_id, generation),
            pages: BTreeMap::new(),
            queued: BTreeMap::new(),
            resumed: Vec::new(),
        }
    }

    pub fn session_id(&self) -> u64 {
        self.session.session_id
    }

    pub fn generation(&self) -> u64 {
        self.session.generation
    }

    pub fn is_destroyed(&self) -> bool {
        self.session.destroyed
    }

    pub fn live_count(&self) -> usize {
        self.session.live_count()
    }

    pub fn current_url(&self, handle: WebViewHandle) -> Option<&str> {
        self.pages.get(&handle).map(|(_, url)| url.as_str())
    }

    fn partition_key(&self, id: &str) -> Result<PartitionKey, WebViewError> {
        if self.target == Target::Web {
            return Err(WebViewError::DeclaredRefusal(
                WEB_PARTITIONED_REFUSAL.into(),
            ));
        }
        Ok(PartitionKey {
            app_id: self.session.app_id.clone(),
            partition_id: id.into(),
        })
    }

    pub fn mount_persistent(
        &mut self,
        grants: &SessionGrants,
        partition_id: &str,
        initial_url: &str,
        policy: NavigationPolicy,
    ) -> Result<WebViewHandle, WebViewError> {
        self.session.check_live()?;
        let key = self.partition_key(partition_id)?;
        let origin = policy.validate_url(initial_url)?;
        let handle = self
            .session
            .attach_persistent(&self.store, grants, key, &origin)?;
        self.pages.insert(handle, (policy, initial_url.into()));
        Ok(handle)
    }

    pub fn mount_ephemeral(
        &mut self,
        initial_url: &str,
        policy: NavigationPolicy,
    ) -> Result<(WebViewHandle, PartitionKind), WebViewError> {
        self.session.check_live()?;
        let origin = policy.validate_url(initial_url)?;
        let (handle, kind) = self.session.create_ephemeral(&origin)?;
        self.pages.insert(handle, (policy, initial_url.into()));
        Ok((handle, kind))
    }

    pub fn navigate(&mut self, handle: WebViewHandle, url: &str) -> Result<String, WebViewError> {
        self.session.check_live()?;
        let (policy, current) = self
            .pages
            .get_mut(&handle)
            .ok_or(WebViewError::UnknownHandle(handle))?;
        let origin = policy.validate_url(url)?;
        self.session.set_current_origin(handle, &origin)?;
        url.clone_into(current);
        Ok(origin)
    }

    /// Delivers an isolated-world `postMessage` checked against the view's current origin.
    pub fn post_isolated_message(
        &mut self,
        handle: WebViewHandle,
        expected_origin: &str,
        channel: &str,
        payload: Json,
    ) -> Result<(), WebViewError> {
        self.session.check_live()?;
        self.session
            .post_isolated_message(handle, expected_origin, channel, payload)
    }

    pub fn messages(&self, handle: WebViewHandle) -> Option<&[crate::IsolatedMessage]> {
        self.session.messages(handle)
    }

    /// Clears a persistent partition's site data on sign-out (`webview.partition.admin`).
    /// Returns a declared refusal on `Target::Web` per LLP 1209.003 D1 row 8.
    pub fn clear_partition_on_sign_out(
        &mut self,
        grants: &SessionGrants,
        partition_id: &str,
    ) -> Result<(), WebViewError> {
        self.session.check_live()?;
        let key = self.partition_key(partition_id)?;
        self.store.clear_partition_data(
            &self.session.app_id,
            grants,
            &PartitionKind::Persistent(key),
        )
    }

    /// Executes partitioned admin operations through `ModuleDoor` under `Binding::Real`,
    /// preserving door-alphabet trace parity with `WebViewReducer` (LLP 1172.008 E12).
    /// Runs edge work only under `Admission::Acquired(_) | Admission::Inherited(_)`. A
    /// queued call keeps its arguments and runs once its lease is granted, when the holder
    /// settles; its outcome is read with `take_resumed`.
    #[allow(clippy::too_many_arguments)]
    pub fn call_through_door(
        &mut self,
        door: &mut ModuleDoor,
        coords: &mut HostCoordinatorRegistry,
        grants: &SessionGrants,
        operation: &str,
        args: BTreeMap<String, Json>,
        owner: u64,
        origin: CallOrigin,
    ) -> Result<DoorCallOutcome, DoorError> {
        if self.session.destroyed {
            return Err(DoorError::SessionDestroyed {
                session_id: self.session.session_id,
            });
        }
        let (ctx, admission) = door.admit_call(
            coords, PACKAGE_ID, operation, &args, owner, origin, false, true, false, None, None,
        )?;
        if let Admission::Queued(waiter) = admission {
            self.queued
                .insert(ctx.request_id, (operation.to_string(), args));
            return Ok(DoorCallOutcome::Queued {
                request_id: ctx.request_id,
                waiter,
            });
        }
        let outcome = self.run_operation(grants, operation, &args);
        let elsewhere =
            self.settle_through_door(door, coords, grants, ctx.request_id, &settled(&outcome))?;
        outcome.map(|value| DoorCallOutcome::Settled(value, elsewhere))
    }

    /// Settles a host-run call made outside `call_through_door` and resumes any
    /// queued calls of this host that its release wakes. Returns the woken calls other
    /// hosts queued, for their hosts to run.
    pub fn settle_through_door(
        &mut self,
        door: &mut ModuleDoor,
        coords: &mut HostCoordinatorRegistry,
        grants: &SessionGrants,
        request_id: u64,
        reply: &Result<Json, String>,
    ) -> Result<Woken, DoorError> {
        let woken = door.deliver_reply(coords, request_id, reply)?;
        Ok(self.drain_woken(door, coords, grants, woken))
    }

    fn run_operation(
        &mut self,
        grants: &SessionGrants,
        operation: &str,
        args: &BTreeMap<String, Json>,
    ) -> Result<Json, DoorError> {
        if self.target == Target::Web {
            return Err(DoorError::DeclaredRefusal {
                package_id: PACKAGE_ID.into(),
                reason: WEB_PARTITIONED_REFUSAL.into(),
            });
        }
        let admin_err = |err: WebViewError| DoorError::Custom {
            code: GRANT_ADMIN.into(),
            message: format!("{err:?}"),
        };
        match operation {
            "listPartitions" => self
                .store
                .list_partitions(&self.session.app_id, grants, &self.session.app_id)
                .map(crate::partition_list)
                .map_err(admin_err),
            "deletePartition" => {
                let partition_id = crate::partition_arg(args);
                let key = self.partition_key(partition_id).map_err(admin_err)?;
                self.store
                    .delete_partition(
                        &self.session.app_id,
                        grants,
                        &PartitionKind::Persistent(key),
                    )
                    .map(|()| Json::Null)
                    .map_err(admin_err)
            }
            other => Err(DoorError::Custom {
                code: "UnknownOperation".into(),
                message: format!("unsupported webview operation `{other}`"),
            }),
        }
    }

    /// Runs each woken call this host queued, then the calls its own release wakes.
    /// A call woken after `destroy()` is settled with an error so its lease is released.
    /// Returns the granted calls this host did not queue, for their own hosts to run;
    /// entries already settled or cancelled are dropped.
    pub fn drain_woken(
        &mut self,
        door: &mut ModuleDoor,
        coords: &mut HostCoordinatorRegistry,
        grants: &SessionGrants,
        woken: Woken,
    ) -> Woken {
        let mut elsewhere = Vec::new();
        let mut pending: VecDeque<(u64, LeaseId)> = woken.into();
        while let Some((request_id, lease)) = pending.pop_front() {
            let Some((operation, args)) = self.queued.remove(&request_id) else {
                if door.holds_grant(request_id, lease) {
                    elsewhere.push((request_id, lease));
                }
                continue;
            };
            let outcome = if self.session.destroyed {
                Err(DoorError::SessionDestroyed {
                    session_id: self.session.session_id,
                })
            } else {
                self.run_operation(grants, &operation, &args)
            };
            match door.deliver_reply(coords, request_id, &settled(&outcome)) {
                Ok(more) => {
                    pending.extend(more);
                    self.resumed.push((request_id, outcome));
                }
                Err(err) => self.resumed.push((request_id, Err(err))),
            }
        }
        elsewhere
    }

    /// Outcomes of queued calls that ran since the last read, in completion order.
    pub fn take_resumed(&mut self) -> Vec<(u64, Result<Json, DoorError>)> {
        std::mem::take(&mut self.resumed)
    }

    /// Cancels a queued call before it runs, removing its door waiter (LLP 1172.008 E2).
    /// If the door had already granted it a lease, the release runs the queued calls it
    /// wakes here and returns those other hosts queued. `None` when this host did not
    /// queue it.
    pub fn cancel_queued(
        &mut self,
        door: &mut ModuleDoor,
        coords: &mut HostCoordinatorRegistry,
        grants: &SessionGrants,
        request_id: u64,
    ) -> Option<Woken> {
        self.queued.remove(&request_id)?;
        let woken = door.cancel_call(coords, request_id);
        Some(self.drain_woken(door, coords, grants, woken))
    }

    /// Cancels every queued call, releasing any lease already granted to one, then
    /// destroys the host. Returns the calls those releases granted that other hosts
    /// queued, for their hosts to run.
    pub fn destroy_through_door(
        &mut self,
        door: &mut ModuleDoor,
        coords: &mut HostCoordinatorRegistry,
    ) -> Woken {
        let mut woken = Vec::new();
        for request_id in std::mem::take(&mut self.queued).into_keys() {
            woken.extend(door.cancel_call(coords, request_id));
        }
        self.destroy();
        woken.retain(|&(id, lease)| door.holds_grant(id, lease));
        woken
    }

    pub fn store(&self) -> &PartitionStore {
        &self.store
    }

    /// Destroys all live WebViews, policies, and ephemeral partitions owned by this session.
    pub fn destroy(&mut self) {
        self.pages.clear();
        self.session.destroy();
    }
}

fn settled(outcome: &Result<Json, DoorError>) -> Result<Json, String> {
    match outcome {
        Ok(v) => Ok(v.clone()),
        Err(e) => Err(format!("{e:?}")),
    }
}
