//! `@exact/device`: 7-platform reactive device, OS, hardware, battery, and network
//! state over coalescing session-clock streams (LLP 1172.008.000 §3.7).
//!
//! Fixes exact2's Linux thread-per-signal spawn, Apple's stuck-on-`unknown` `settle()`
//! bug, Android `charging`/`saveData` inversion, and missing `destroy()`.
#![forbid(unsafe_code)]

pub mod native;

#[cfg(test)]
mod tests;

use exact_module_door::streams::{HostClockMode, LatestValueStream};
use exact_module_doubles::{L1Reducer, ReducerEffect, ReducerInput, ReducerState, StepEnv};
use exact_module_schema::*;
use serde::{Deserialize, Serialize};
use serde_json::json;

pub const PACKAGE_ID: &str = "@exact/device";
/// Longest a network read waits for the monitor's first callback (fixes the Apple hang).
pub const NETWORK_SETTLE_BOUND_MS: u64 = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ConnectionKind {
    Unknown,
    None,
    Wifi,
    Cellular,
    Ethernet,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkSnapshot {
    pub connection: ConnectionKind,
    pub is_internet_reachable: Option<bool>,
    pub save_data: bool,
    pub expensive: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BatterySnapshot {
    pub level: f64,
    pub charging: bool,
    pub low_power_mode: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaticDeviceInfo {
    pub os: String,
    pub arch: String,
    pub logical_cpus: usize,
}

/// Reads static host OS/arch/CPU info without loading platform UI frameworks (E5).
pub fn read_host_device_info() -> StaticDeviceInfo {
    let logical_cpus = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    StaticDeviceInfo {
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        logical_cpus,
    }
}

/// Normalizes Android battery status (`BATTERY_STATUS_CHARGING` / `FULL`) and metered/saveData
/// flags without inverting `charging` or `saveData` (LLP 1172.008.000 §3.7).
pub fn normalize_android_battery(
    level_pct: f64,
    status_charging_or_full: bool,
    power_save_mode: bool,
) -> BatterySnapshot {
    BatterySnapshot {
        level: (level_pct / 100.0).clamp(0.0, 1.0),
        charging: status_charging_or_full,
        low_power_mode: power_save_mode,
    }
}

/// Session-scoped coalescing device monitor (zero `thread::spawn`-per-signal, deterministic `destroy()`).
pub struct DeviceMonitorSession {
    destroyed: bool,
    started_at_ms: u64,
    /// Set by the monitor's first callback, whatever transport it reports.
    settled: bool,
    current_network: NetworkSnapshot,
    network_stream: LatestValueStream<NetworkSnapshot>,
    battery_stream: LatestValueStream<BatterySnapshot>,
}

impl DeviceMonitorSession {
    pub fn new(mode: HostClockMode, started_at_ms: u64) -> Self {
        Self {
            destroyed: false,
            started_at_ms,
            settled: false,
            current_network: NetworkSnapshot {
                connection: ConnectionKind::Unknown,
                is_internet_reachable: None,
                save_data: false,
                expensive: false,
            },
            network_stream: LatestValueStream::new(mode, 16),
            battery_stream: LatestValueStream::new(mode, 16),
        }
    }

    pub fn push_network(&mut self, now_ms: u64, snapshot: NetworkSnapshot) {
        if self.destroyed {
            return;
        }
        self.settled = true;
        self.current_network = snapshot.clone();
        self.network_stream.push(now_ms, snapshot);
    }

    pub fn push_battery(&mut self, now_ms: u64, snapshot: BatterySnapshot) {
        if self.destroyed {
            return;
        }
        self.battery_stream.push(now_ms, snapshot);
    }

    /// The network state a read answers, or `None` while it must still wait.
    ///
    /// Once the monitor has called back, its latest snapshot is the answer as reported,
    /// including a reachable path whose transport is `unknown` (a VPN or Bluetooth link),
    /// which stays online however long the session runs. Before the first callback a read
    /// waits; at `NETWORK_SETTLE_BOUND_MS` without one it answers `unknown` with
    /// reachability `None`: the monitor has not said, and the read does not claim offline.
    pub fn settled_network(&self, now_ms: u64) -> Option<NetworkSnapshot> {
        if self.settled {
            return Some(self.current_network.clone());
        }
        if now_ms.saturating_sub(self.started_at_ms) >= NETWORK_SETTLE_BOUND_MS {
            return Some(NetworkSnapshot {
                connection: ConnectionKind::Unknown,
                is_internet_reachable: None,
                save_data: false,
                expensive: false,
            });
        }
        None
    }

    pub fn is_settled(&self) -> bool {
        self.settled
    }

    pub fn poll_network_clock(&mut self, now_ms: u64) -> Option<NetworkSnapshot> {
        self.network_stream.on_clock(now_ms)
    }

    pub fn poll_battery_clock(&mut self, now_ms: u64) -> Option<BatterySnapshot> {
        self.battery_stream.on_clock(now_ms)
    }

    pub fn network_armed_deadline(&self) -> Option<u64> {
        self.network_stream.armed_deadline_ms()
    }

    pub fn destroy(&mut self) {
        self.destroyed = true;
        self.network_stream.end();
        self.battery_stream.end();
    }

    pub fn is_destroyed(&self) -> bool {
        self.destroyed
    }
}

pub fn schema() -> ModuleSchema {
    ModuleSchema {
        package_id: PACKAGE_ID.into(),
        kind: ModuleKind::FirstParty,
        version: "0.1.0".into(),
        doc: "Reactive 7-platform device, OS, battery, and network state.".into(),
        allowed_profiles: vec![],
        coordinators: vec![],
        shapes: vec![
            ShapeDecl {
                name: "DeviceInfo".into(),
                fields: vec![
                    FieldDecl {
                        name: "os".into(),
                        ty: TypeRef::String {
                            max_bytes: Some(32),
                        },
                        optional: false,
                        doc: "Operating system name.".into(),
                    },
                    FieldDecl {
                        name: "arch".into(),
                        ty: TypeRef::String {
                            max_bytes: Some(32),
                        },
                        optional: false,
                        doc: "CPU architecture.".into(),
                    },
                    FieldDecl {
                        name: "logicalCpus".into(),
                        ty: TypeRef::Int {
                            min: Some(1),
                            max: None,
                        },
                        optional: false,
                        doc: "Available logical CPU count.".into(),
                    },
                ],
                doc: "Static device hardware/OS metadata.".into(),
            },
            ShapeDecl {
                name: "NetworkState".into(),
                fields: vec![
                    FieldDecl {
                        name: "connection".into(),
                        ty: TypeRef::Named {
                            name: "ConnectionKind".into(),
                        },
                        optional: false,
                        doc: "Active interface type.".into(),
                    },
                    FieldDecl {
                        name: "isInternetReachable".into(),
                        ty: TypeRef::Option {
                            inner: Box::new(TypeRef::Bool),
                        },
                        optional: true,
                        doc: "Reachability probe state.".into(),
                    },
                    FieldDecl {
                        name: "saveData".into(),
                        ty: TypeRef::Bool,
                        optional: false,
                        doc: "Low-data / metered constraint.".into(),
                    },
                ],
                doc: "Current network state.".into(),
            },
        ],
        enums: vec![EnumDecl {
            name: "ConnectionKind".into(),
            members: vec![
                "unknown".into(),
                "none".into(),
                "wifi".into(),
                "cellular".into(),
                "ethernet".into(),
            ],
            doc: "Network transport category.".into(),
        }],
        slices: vec![SliceDecl {
            name: "core".into(),
            link_unit: "exact_device_core".into(),
            shared_rust_core: Some("exact_pkg_device".into()),
            host_services: vec![],
            grants: vec![],
            // `ConnectivityManager` network callbacks need it on Android.
            contributions: vec![BundleContribution::AndroidPermission {
                name: "android.permission.ACCESS_NETWORK_STATE".into(),
            }],
            required_config_keys: vec![],
            doc: "Device info, battery, and network monitor.".into(),
        }],
        providers: vec![ProviderDecl {
            name: "default".into(),
            default_for_targets: Target::ALL.to_vec(),
            targets: Target::ALL
                .into_iter()
                .map(|t| TargetSupport {
                    target: t,
                    supported: true,
                    min_os: None,
                    refusal_reason: None,
                    binding: Some(format!("device_{}", t.as_str())),
                    predicates: vec![],
                    receipt_class: ReceiptClass::Unattended,
                })
                .collect(),
            contributions: vec![],
            required_config_keys: vec![],
        }],
        operations: vec![
            OperationDecl {
                name: "getInfo".into(),
                slice: "core".into(),
                affinity: ExecutionAffinity::Pool,
                sync_from_owner: false,
                args: vec![],
                result: TypeRef::Named {
                    name: "DeviceInfo".into(),
                },
                errors: vec![],
                resources: vec![],
                coordinators: vec![],
                contention: ContentionPolicy::Queue,
                retain_lease_across_callbacks: false,
                callbacks: vec![],
                durable: None,
                grants: vec![],
                read_only: false,
                requires_user_activation: false,
                requires_foreground: false,
                doc: "Read static OS, architecture, and CPU count.".into(),
            },
            OperationDecl {
                name: "getNetwork".into(),
                slice: "core".into(),
                affinity: ExecutionAffinity::Pool,
                sync_from_owner: false,
                args: vec![],
                result: TypeRef::Named {
                    name: "NetworkState".into(),
                },
                errors: vec![],
                resources: vec![ResourceKey::new(PACKAGE_ID, "network")],
                coordinators: vec![],
                contention: ContentionPolicy::Queue,
                retain_lease_across_callbacks: false,
                callbacks: vec![],
                durable: None,
                grants: vec![],
                read_only: false,
                requires_user_activation: false,
                requires_foreground: false,
                doc: "Read settled network state.".into(),
            },
        ],
        published_values: vec![],
        streams: vec![StreamDecl {
            name: "networkChanges".into(),
            slice: "core".into(),
            args: vec![],
            item: TypeRef::Named {
                name: "NetworkState".into(),
            },
            contract: StreamContract::LatestValue { window_ms: 16 },
            grants: vec![],
            doc: "Coalesced network state change stream.".into(),
        }],
        views: vec![],
        activation_roots: vec![],
    }
}

/// Pure package-owned L1 reducer for `@exact/device` (`Binding::Double`, E12).
pub struct DeviceReducer;

impl L1Reducer for DeviceReducer {
    fn initial_state(&self) -> ReducerState {
        ReducerState {
            session: json!({
                "connection": "wifi",
                "isInternetReachable": true,
                "saveData": false
            }),
            durable: json!({}),
        }
    }

    fn step(
        &self,
        state: &ReducerState,
        input: &ReducerInput,
        env: &StepEnv,
    ) -> (ReducerState, Vec<ReducerEffect>) {
        let mut next = state.clone();
        let mut effects = Vec::new();
        match input {
            ReducerInput::Call {
                request_id,
                operation,
                ..
            } if operation == "getInfo" => {
                effects.push(ReducerEffect::Reply {
                    request_id: *request_id,
                    result: Ok(json!({
                        "os": env.target.as_str(),
                        "arch": "arm64",
                        "logicalCpus": 4
                    })),
                });
            }
            ReducerInput::Call {
                request_id,
                operation,
                ..
            } if operation == "getNetwork" => {
                effects.push(ReducerEffect::Reply {
                    request_id: *request_id,
                    result: Ok(next.session.clone()),
                });
            }
            ReducerInput::Stimulus { kind, payload } if kind == "network-change" => {
                next.session = payload.clone();
                effects.push(ReducerEffect::EmitStream {
                    stream_name: "networkChanges".into(),
                    item: payload.clone(),
                });
            }
            _ => {}
        }
        (next, effects)
    }
}
