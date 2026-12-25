//! Session-scoped native host adapter for `@exact/device` (LLP 1172.008 E2/E3/E7/E12, LLP 1209.003 D1).
//!
//! Routes all real-host operations through the shared `ModuleDoor` with zero process-wide
//! mutable state (P12) and deterministic `destroy()` teardown. An operation runs only once
//! the door grants its lease; a `getNetwork` admitted before the monitor's first callback
//! keeps its lease and waits for that callback or the settle bound.
#![forbid(unsafe_code)]

use crate::{
    read_host_device_info, ConnectionKind, DeviceMonitorSession, NetworkSnapshot, StaticDeviceInfo,
    PACKAGE_ID,
};
use exact_module_door::lease::{Admission, HostCoordinatorRegistry, LeaseId};
use exact_module_door::streams::HostClockMode;
use exact_module_door::{CallOrigin, DoorError, ModuleDoor};
use serde_json::{json, Value as Json};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Thin host OS edge injected into `DeviceNativeHost`.
/// Production links `RealDeviceEdge`; platform bridges (Swift/Kotlin/Web) supply the same surface.
pub trait DeviceEdge: Send {
    fn read_info(&self) -> StaticDeviceInfo;
    fn push_network(&mut self, now_ms: u64, snapshot: NetworkSnapshot);
    /// The answer a network read gives at `now_ms`, or `None` while it must still wait.
    fn settled_network(&self, now_ms: u64) -> Option<NetworkSnapshot>;
    fn poll_network_change(&mut self, now_ms: u64) -> Option<NetworkSnapshot>;
    fn destroy(&mut self);
    fn is_destroyed(&self) -> bool;
}

/// Real Rust host edge backed by `std::env::consts`, `available_parallelism`,
/// and a session-scoped `DeviceMonitorSession` (zero process-wide mutable state, P12).
pub struct RealDeviceEdge {
    monitor: DeviceMonitorSession,
}

impl RealDeviceEdge {
    pub fn new(mode: HostClockMode, started_at_ms: u64) -> Self {
        Self {
            monitor: DeviceMonitorSession::new(mode, started_at_ms),
        }
    }
}

impl DeviceEdge for RealDeviceEdge {
    fn read_info(&self) -> StaticDeviceInfo {
        read_host_device_info()
    }

    fn push_network(&mut self, now_ms: u64, snapshot: NetworkSnapshot) {
        self.monitor.push_network(now_ms, snapshot);
    }

    fn settled_network(&self, now_ms: u64) -> Option<NetworkSnapshot> {
        self.monitor.settled_network(now_ms)
    }

    fn poll_network_change(&mut self, now_ms: u64) -> Option<NetworkSnapshot> {
        self.monitor.poll_network_clock(now_ms)
    }

    fn destroy(&mut self) {
        self.monitor.destroy();
    }

    fn is_destroyed(&self) -> bool {
        self.monitor.is_destroyed()
    }
}

/// A host call's outcome: its reply, or the request still pending in the door
/// (queued behind a held resource, or awaiting a host event).
#[derive(Clone, Debug, PartialEq)]
pub enum HostReply {
    Done(Json),
    Pending { request_id: u64 },
}

/// An operation the door queued, run by `resume` once its lease is granted.
enum QueuedOp {
    GetInfo,
    GetNetwork,
}

type Reply = Result<Json, DoorError>;

/// Session-scoped native host for `@exact/device` executing behind `ModuleDoor` (`Binding::Real`).
pub struct DeviceNativeHost<E: DeviceEdge = RealDeviceEdge> {
    edge: E,
    now_ms: u64,
    emitted_network_changes: Vec<Json>,
    queued: BTreeMap<u64, QueuedOp>,
    /// `getNetwork` calls holding their lease until the network settles.
    awaiting: BTreeSet<u64>,
    resumed: BTreeMap<u64, Reply>,
}

impl DeviceNativeHost<RealDeviceEdge> {
    pub fn new_real(mode: HostClockMode, started_at_ms: u64) -> Self {
        Self::new(RealDeviceEdge::new(mode, started_at_ms), started_at_ms)
    }
}

impl<E: DeviceEdge> DeviceNativeHost<E> {
    pub fn new(edge: E, started_at_ms: u64) -> Self {
        Self {
            edge,
            now_ms: started_at_ms,
            emitted_network_changes: Vec::new(),
            queued: BTreeMap::new(),
            awaiting: BTreeSet::new(),
            resumed: BTreeMap::new(),
        }
    }

    /// Advances the session clock and emits the coalesced `networkChanges` item that falls due.
    pub fn advance_clock(&mut self, now_ms: u64) {
        self.now_ms = self.now_ms.max(now_ms);
        if let Some(snapshot) = self.edge.poll_network_change(self.now_ms) {
            self.emitted_network_changes
                .push(network_state_json(&snapshot));
        }
    }

    /// Records one monitor callback (the first one settles the network).
    pub fn observe_network(&mut self, now_ms: u64, snapshot: NetworkSnapshot) {
        self.now_ms = self.now_ms.max(now_ms);
        self.edge.push_network(self.now_ms, snapshot);
    }

    /// Every `networkChanges` item emitted so far, one per coalescing window that had a change.
    pub fn emitted_network_changes(&self) -> &[Json] {
        &self.emitted_network_changes
    }

    pub fn is_destroyed(&self) -> bool {
        self.edge.is_destroyed()
    }

    /// Requests waiting for the network to settle while holding their lease.
    pub fn awaiting_count(&self) -> usize {
        self.awaiting.len()
    }

    /// The reply of a pending request this host's own completion resumed, taken once.
    pub fn take_reply(&mut self, request_id: u64) -> Option<Reply> {
        self.resumed.remove(&request_id)
    }

    /// Executes `getInfo` through the common `ModuleDoor`.
    pub fn get_info(
        &mut self,
        door: &mut ModuleDoor,
        coords: &mut HostCoordinatorRegistry,
        owner: u64,
    ) -> Result<HostReply, DoorError> {
        let (request_id, granted) = admit(door, coords, "getInfo", owner)?;
        if !granted {
            self.queued.insert(request_id, QueuedOp::GetInfo);
            return Ok(HostReply::Pending { request_id });
        }
        let (reply, woken) = self.complete_info(door, coords, request_id);
        self.resume_internal(door, coords, woken);
        reply.map(HostReply::Done)
    }

    /// Executes `getNetwork` through the common `ModuleDoor`. Before the monitor's first
    /// callback and before the settle bound, the call keeps its lease and stays pending
    /// until `settle_pending` finds an answer.
    pub fn get_network(
        &mut self,
        door: &mut ModuleDoor,
        coords: &mut HostCoordinatorRegistry,
        owner: u64,
    ) -> Result<HostReply, DoorError> {
        let (request_id, granted) = admit(door, coords, "getNetwork", owner)?;
        if !granted {
            self.queued.insert(request_id, QueuedOp::GetNetwork);
            return Ok(HostReply::Pending { request_id });
        }
        match self.edge.settled_network(self.now_ms) {
            Some(snapshot) => {
                let (reply, woken) = self.complete_network(door, coords, request_id, &snapshot);
                self.resume_internal(door, coords, woken);
                reply.map(HostReply::Done)
            }
            None => {
                self.awaiting.insert(request_id);
                Ok(HostReply::Pending { request_id })
            }
        }
    }

    /// Answers every waiting `getNetwork` once the network has settled at the current
    /// session clock, then runs what their completions wake; returns the replies.
    pub fn settle_pending(
        &mut self,
        door: &mut ModuleDoor,
        coords: &mut HostCoordinatorRegistry,
    ) -> Vec<(u64, Reply)> {
        let Some(snapshot) = self.edge.settled_network(self.now_ms) else {
            return Vec::new();
        };
        let mut replies = Vec::new();
        for request_id in std::mem::take(&mut self.awaiting) {
            let (reply, woken) = self.complete_network(door, coords, request_id, &snapshot);
            replies.push((request_id, reply));
            replies.extend(self.resume(door, coords, woken));
        }
        replies
    }

    /// Runs the queued operations whose leases a completion granted, and the ones their
    /// completions grant in turn; returns each finished reply by request id. A woken
    /// `getNetwork` that must still wait for the network joins the waiting set.
    pub fn resume(
        &mut self,
        door: &mut ModuleDoor,
        coords: &mut HostCoordinatorRegistry,
        woken: Vec<(u64, LeaseId)>,
    ) -> Vec<(u64, Reply)> {
        let mut replies = Vec::new();
        let mut ready: VecDeque<u64> = woken.into_iter().map(|(id, _)| id).collect();
        while let Some(request_id) = ready.pop_front() {
            let (reply, more) = match self.queued.remove(&request_id) {
                None => continue,
                Some(QueuedOp::GetInfo) => self.complete_info(door, coords, request_id),
                Some(QueuedOp::GetNetwork) => match self.edge.settled_network(self.now_ms) {
                    Some(snapshot) => self.complete_network(door, coords, request_id, &snapshot),
                    None => {
                        self.awaiting.insert(request_id);
                        continue;
                    }
                },
            };
            ready.extend(more.into_iter().map(|(id, _)| id));
            replies.push((request_id, reply));
        }
        replies
    }

    fn resume_internal(
        &mut self,
        door: &mut ModuleDoor,
        coords: &mut HostCoordinatorRegistry,
        woken: Vec<(u64, LeaseId)>,
    ) {
        let replies = self.resume(door, coords, woken);
        self.resumed.extend(replies);
    }

    fn complete_info(
        &mut self,
        door: &mut ModuleDoor,
        coords: &mut HostCoordinatorRegistry,
        request_id: u64,
    ) -> (Reply, Vec<(u64, LeaseId)>) {
        let value = device_info_json(&self.edge.read_info());
        deliver(door, coords, request_id, value)
    }

    fn complete_network(
        &mut self,
        door: &mut ModuleDoor,
        coords: &mut HostCoordinatorRegistry,
        request_id: u64,
        snapshot: &NetworkSnapshot,
    ) -> (Reply, Vec<(u64, LeaseId)>) {
        deliver(door, coords, request_id, network_state_json(snapshot))
    }

    /// Deterministically releases native monitor state and marks the door destroyed.
    pub fn destroy(&mut self, door: &mut ModuleDoor, coords: &mut HostCoordinatorRegistry) {
        self.queued.clear();
        self.awaiting.clear();
        self.resumed.clear();
        self.edge.destroy();
        door.destroy(coords);
    }

    /// Runs the canonical `@exact/device` scenario for L0/L1/Real door-alphabet trace parity (E12).
    pub fn run_canonical_scenario(
        &mut self,
        door: &mut ModuleDoor,
        coords: &mut HostCoordinatorRegistry,
    ) -> Result<(Json, Json), DoorError> {
        let info = self.get_info(door, coords, 1)?;
        self.observe_network(
            10,
            NetworkSnapshot {
                connection: ConnectionKind::Wifi,
                is_internet_reachable: Some(true),
                save_data: false,
                expensive: false,
                revision: 0,
            },
        );
        self.advance_clock(26);
        let net = self.get_network(door, coords, 1)?;
        self.destroy(door, coords);
        match (info, net) {
            (HostReply::Done(info), HostReply::Done(net)) => Ok((info, net)),
            other => Err(DoorError::Custom {
                code: "PENDING".into(),
                message: format!("canonical scenario left a call pending: {other:?}"),
            }),
        }
    }
}

/// Admits `operation` (no arguments); `true` when the door granted its lease now.
fn admit(
    door: &mut ModuleDoor,
    coords: &mut HostCoordinatorRegistry,
    operation: &str,
    owner: u64,
) -> Result<(u64, bool), DoorError> {
    let (ctx, admission) = door.admit_call(
        coords,
        PACKAGE_ID,
        operation,
        &BTreeMap::new(),
        owner,
        CallOrigin::App,
        false,
        true,
        false,
        None,
        None,
    )?;
    let granted = match admission {
        Admission::Acquired(_) | Admission::Inherited(_) => true,
        Admission::Queued(_) => false,
    };
    Ok((ctx.request_id, granted))
}

fn deliver(
    door: &mut ModuleDoor,
    coords: &mut HostCoordinatorRegistry,
    request_id: u64,
    value: Json,
) -> (Reply, Vec<(u64, LeaseId)>) {
    let (accepted, woken) = door.deliver_reply_waking(coords, request_id, &Ok(value.clone()));
    (accepted.map(|()| value), woken)
}

pub fn device_info_json(info: &StaticDeviceInfo) -> Json {
    json!({
        "os": info.os,
        "arch": info.arch,
        "logicalCpus": info.logical_cpus,
    })
}

pub fn network_state_json(snapshot: &NetworkSnapshot) -> Json {
    let conn = match snapshot.connection {
        ConnectionKind::Unknown => "unknown",
        ConnectionKind::None => "none",
        ConnectionKind::Wifi => "wifi",
        ConnectionKind::Cellular => "cellular",
        ConnectionKind::Ethernet => "ethernet",
    };
    json!({
        "connection": conn,
        "isInternetReachable": snapshot.is_internet_reachable,
        "saveData": snapshot.save_data,
        "revision": snapshot.revision,
    })
}
