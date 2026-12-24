//! `@exact/keyboard`: Software keyboard height, visibility, animation curve/duration,
//! focused-field signal, and input accessory / over-keyboard toolbar hooks
//! (LLP 1172.008.000 §3.7).
#![forbid(unsafe_code)]

pub mod native;

#[cfg(test)]
mod tests;

use exact_module_door::streams::{HostClockMode, LatestValueStream};
use exact_module_doubles::{L1Reducer, ReducerEffect, ReducerInput, ReducerState, StepEnv};
use exact_module_schema::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as Json};

pub const PACKAGE_ID: &str = "@exact/keyboard";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum KeyboardCurve {
    Linear,
    EaseInOut,
    IosKeyboardSpring,
    AndroidImeDecelerate,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyboardMetrics {
    pub visible: bool,
    pub height_px: u32,
    pub duration_ms: u32,
    pub curve: KeyboardCurve,
    pub focused_field_id: Option<String>,
}

/// Session-scoped software keyboard & accessory toolbar monitor over coalescing `LatestValueStream`.
pub struct KeyboardSession {
    destroyed: bool,
    stream: LatestValueStream<KeyboardMetrics>,
    accessory_items: Vec<String>,
}

impl KeyboardSession {
    pub fn new(mode: HostClockMode) -> Self {
        Self {
            destroyed: false,
            stream: LatestValueStream::new(mode, 16),
            accessory_items: Vec::new(),
        }
    }

    pub fn push_metrics(&mut self, now_ms: u64, metrics: KeyboardMetrics) -> bool {
        if self.destroyed {
            return false;
        }
        self.stream.push(now_ms, metrics);
        true
    }

    pub fn set_accessory_items(&mut self, items: Vec<String>) -> bool {
        if self.destroyed {
            return false;
        }
        self.accessory_items = items;
        true
    }

    pub fn accessory_items(&self) -> &[String] {
        &self.accessory_items
    }

    pub fn drain_on_frame(&mut self) -> Option<KeyboardMetrics> {
        self.stream.on_display_frame()
    }

    pub fn destroy(&mut self) {
        self.destroyed = true;
        self.accessory_items.clear();
        self.stream.end();
    }
}

pub fn schema() -> ModuleSchema {
    ModuleSchema {
        package_id: PACKAGE_ID.into(),
        kind: ModuleKind::FirstParty,
        version: "0.1.0".into(),
        doc:
            "Software keyboard height, visibility, animation curve/duration, and accessory toolbar."
                .into(),
        allowed_profiles: vec![],
        coordinators: vec![],
        shapes: vec![ShapeDecl {
            name: "KeyboardMetrics".into(),
            fields: vec![
                FieldDecl {
                    name: "visible".into(),
                    ty: TypeRef::Bool,
                    optional: false,
                    doc: "Whether software keyboard is visible.".into(),
                },
                FieldDecl {
                    name: "heightPx".into(),
                    ty: TypeRef::Int {
                        min: Some(0),
                        max: Some(4096),
                    },
                    optional: false,
                    doc: "Logical keyboard height overlapping the viewport.".into(),
                },
                FieldDecl {
                    name: "durationMs".into(),
                    ty: TypeRef::Int {
                        min: Some(0),
                        max: Some(2000),
                    },
                    optional: false,
                    doc: "OS keyboard transition duration in milliseconds.".into(),
                },
            ],
            doc: "Observed keyboard geometry and animation timing.".into(),
        }],
        enums: vec![],
        slices: vec![SliceDecl {
            name: "core".into(),
            link_unit: "exact_pkg_keyboard_core".into(),
            shared_rust_core: Some("exact-pkg-keyboard".into()),
            host_services: vec![],
            grants: vec![],
            contributions: vec![],
            required_config_keys: vec![],
            doc: "Keyboard metrics stream, dismiss operation, and input accessory bar.".into(),
        }],
        providers: vec![ProviderDecl {
            name: "default".into(),
            default_for_targets: vec![Target::Ios, Target::Android, Target::Web],
            targets: vec![
                TargetSupport {
                    target: Target::Ios,
                    supported: true,
                    min_os: None,
                    refusal_reason: None,
                    binding: Some("UIKeyboardLayoutGuide".into()),
                    predicates: vec![],
                    receipt_class: ReceiptClass::Unattended,
                },
                TargetSupport {
                    target: Target::Android,
                    supported: true,
                    min_os: None,
                    refusal_reason: None,
                    binding: Some("WindowInsetsCompatIme".into()),
                    predicates: vec![],
                    receipt_class: ReceiptClass::Unattended,
                },
                TargetSupport {
                    target: Target::Web,
                    supported: true,
                    min_os: None,
                    refusal_reason: None,
                    binding: Some("VirtualKeyboardVisualViewport".into()),
                    predicates: vec![],
                    receipt_class: ReceiptClass::Unattended,
                },
                TargetSupport {
                    target: Target::Macos,
                    supported: false,
                    min_os: None,
                    refusal_reason: Some(
                        "macOS uses hardware keyboard rather than IME overlay.".into(),
                    ),
                    binding: None,
                    predicates: vec![],
                    receipt_class: ReceiptClass::Unattended,
                },
                TargetSupport {
                    target: Target::Tvos,
                    supported: false,
                    min_os: None,
                    refusal_reason: Some("tvOS uses full-screen text entry modal.".into()),
                    binding: None,
                    predicates: vec![],
                    receipt_class: ReceiptClass::Unattended,
                },
                TargetSupport {
                    target: Target::Linux,
                    supported: false,
                    min_os: None,
                    refusal_reason: Some("Desktop Linux uses hardware keyboard.".into()),
                    binding: None,
                    predicates: vec![],
                    receipt_class: ReceiptClass::Unattended,
                },
                TargetSupport {
                    target: Target::Windows,
                    supported: false,
                    min_os: None,
                    refusal_reason: Some("Desktop Windows uses hardware keyboard.".into()),
                    binding: None,
                    predicates: vec![],
                    receipt_class: ReceiptClass::Unattended,
                },
            ],
            contributions: vec![],
            required_config_keys: vec![],
        }],
        operations: vec![OperationDecl {
            name: "dismiss".into(),
            slice: "core".into(),
            affinity: ExecutionAffinity::Main,
            sync_from_owner: false,
            args: vec![],
            result: TypeRef::Unit,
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
            requires_foreground: true,
            doc: "Dismiss active software keyboard.".into(),
        }],
        published_values: vec![],
        streams: vec![StreamDecl {
            name: "metrics".into(),
            slice: "core".into(),
            args: vec![],
            item: TypeRef::Named {
                name: "KeyboardMetrics".into(),
            },
            contract: StreamContract::LatestValue { window_ms: 16 },
            grants: vec![],
            doc: "Display-frame coalesced keyboard height, visibility, and curve updates.".into(),
        }],
        views: vec![],
        activation_roots: vec![],
    }
}

#[derive(Clone, Default)]
pub struct KeyboardReducer;

impl L1Reducer for KeyboardReducer {
    fn initial_state(&self) -> ReducerState {
        ReducerState {
            session: json!({ "visible": false, "heightPx": 0 }),
            durable: json!({}),
        }
    }

    fn step(
        &self,
        state: &ReducerState,
        input: &ReducerInput,
        _env: &StepEnv,
    ) -> (ReducerState, Vec<ReducerEffect>) {
        let mut next = state.clone();
        match input {
            ReducerInput::Call {
                request_id,
                operation,
                ..
            } if operation == "dismiss" => {
                next.session["visible"] = json!(false);
                next.session["heightPx"] = json!(0);
                (
                    next,
                    vec![ReducerEffect::Reply {
                        request_id: *request_id,
                        result: Ok(Json::Null),
                    }],
                )
            }
            // One frame's coalesced metrics, as the host's display frame emits them.
            ReducerInput::Stimulus { kind, payload } if kind == "keyboard-metrics" => {
                next.session = payload.clone();
                (
                    next,
                    vec![ReducerEffect::EmitStream {
                        stream_name: "metrics".into(),
                        item: payload.clone(),
                    }],
                )
            }
            _ => (next, vec![]),
        }
    }
}
