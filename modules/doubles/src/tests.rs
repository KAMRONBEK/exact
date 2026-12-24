use crate::*;
use exact_module_door::lease::HostCoordinatorRegistry;
use exact_module_door::{PermissionState, SessionGrants};
use exact_module_schema::*;
use std::sync::atomic::{AtomicU64, Ordering};

fn sample_schema() -> ModuleSchema {
    ModuleSchema {
        package_id: "@exact/demo".into(),
        kind: ModuleKind::FirstParty,
        version: "0.1.0".into(),
        doc: "Doubles test schema.".into(),
        allowed_profiles: vec![],
        coordinators: vec![],
        shapes: vec![ShapeDecl {
            name: "Item".into(),
            fields: vec![
                FieldDecl {
                    name: "count".into(),
                    ty: TypeRef::Int {
                        min: Some(5),
                        max: Some(50),
                    },
                    optional: false,
                    doc: "".into(),
                },
                FieldDecl {
                    name: "mode".into(),
                    ty: TypeRef::Named {
                        name: "Mode".into(),
                    },
                    optional: false,
                    doc: "".into(),
                },
            ],
            doc: "".into(),
        }],
        enums: vec![EnumDecl {
            name: "Mode".into(),
            members: vec!["fast".into(), "accurate".into()],
            doc: "".into(),
        }],
        slices: vec![SliceDecl {
            name: "core".into(),
            link_unit: "demo_core".into(),
            shared_rust_core: None,
            host_services: vec![],
            grants: vec![],
            contributions: vec![],
            required_config_keys: vec![],
            doc: "".into(),
        }],
        providers: vec![ProviderDecl {
            name: "default".into(),
            default_for_targets: vec![Target::Ios, Target::Web],
            targets: Target::ALL
                .into_iter()
                .map(|t| TargetSupport {
                    target: t,
                    supported: true,
                    min_os: None,
                    refusal_reason: None,
                    binding: Some(format!("impl_{}", t.as_str())),
                    predicates: vec![],
                    receipt_class: ReceiptClass::Unattended,
                })
                .collect(),
            contributions: vec![],
            required_config_keys: vec![],
        }],
        operations: vec![
            OperationDecl {
                name: "inspect".into(),
                slice: "core".into(),
                affinity: ExecutionAffinity::Pool,
                sync_from_owner: false,
                args: vec![],
                result: TypeRef::Named {
                    name: "Item".into(),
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
                doc: "".into(),
            },
            OperationDecl {
                name: "commitDurable".into(),
                slice: "core".into(),
                affinity: ExecutionAffinity::Pool,
                sync_from_owner: false,
                args: vec![FieldDecl {
                    name: "key".into(),
                    ty: TypeRef::String {
                        max_bytes: Some(64),
                    },
                    optional: false,
                    doc: "".into(),
                }],
                result: TypeRef::Bool,
                errors: vec![],
                resources: vec![],
                coordinators: vec![],
                contention: ContentionPolicy::Queue,
                retain_lease_across_callbacks: false,
                callbacks: vec![],
                durable: Some(RecoveryKind::Idempotent),
                grants: vec![],
                read_only: false,
                requires_user_activation: false,
                requires_foreground: false,
                doc: "".into(),
            },
        ],
        published_values: vec![],
        streams: vec![],
        views: vec![],
        activation_roots: vec![],
    }
}

struct DemoReducer;

impl L1Reducer for DemoReducer {
    fn initial_state(&self) -> ReducerState {
        ReducerState {
            session: json!({"ticks": 0, "pending": false}),
            durable: json!({"committed": []}),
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
                args,
            } if operation == "commitDurable" => {
                let key = args
                    .get("key")
                    .and_then(Json::as_str)
                    .unwrap_or("default")
                    .to_string();
                next.session["pending"] = json!(true);
                effects.push(ReducerEffect::Wake {
                    wake_id: *request_id,
                    at_ms: env.now_ms + 25,
                });
                effects.push(ReducerEffect::DurableIntent {
                    durable_op_id: *request_id,
                    idempotency_key: key,
                    recovery: RecoveryKind::Idempotent,
                    payload: json!({"issuedAt": env.now_ms}),
                });
            }
            ReducerInput::Timer { wake_id } => {
                let t = next.session["ticks"].as_u64().unwrap_or(0) + 1;
                next.session["ticks"] = json!(t);
                effects.push(ReducerEffect::Publish {
                    name: "ticks".into(),
                    value: json!(t),
                });
                let _ = wake_id;
            }
            ReducerInput::DurableResult {
                durable_op_id,
                idempotency_key,
                ok,
                ..
            } => {
                next.session["pending"] = json!(false);
                if *ok {
                    let mut list = next.durable["committed"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default();
                    if !list.iter().any(|v| v.as_str() == Some(idempotency_key)) {
                        list.push(json!(idempotency_key));
                    }
                    next.durable["committed"] = Json::Array(list);
                }
                let _ = durable_op_id;
            }
            _ => {}
        }
        (next, effects)
    }
}

/// Deliberately impure seeded reducer holding hidden cross-step interior state.
struct ImpureSeededReducer {
    hidden_counter: AtomicU64,
}

impl L1Reducer for ImpureSeededReducer {
    fn initial_state(&self) -> ReducerState {
        ReducerState {
            session: json!(0),
            durable: json!(0),
        }
    }

    fn step(
        &self,
        state: &ReducerState,
        _input: &ReducerInput,
        _env: &StepEnv,
    ) -> (ReducerState, Vec<ReducerEffect>) {
        let leaked = self.hidden_counter.fetch_add(1, Ordering::SeqCst);
        let mut next = state.clone();
        next.session = json!(leaked);
        (next, vec![])
    }
}

#[test]
fn l0_schema_interpreter_runs_without_js_vm_and_prints_matching_web_defaults() {
    let mut l0 = L0Interpreter::new(sample_schema());
    let out = l0.evaluate_operation("inspect").unwrap();
    assert_eq!(out, L0Outcome::Value(json!({"count": 5, "mode": "fast"})));
    l0.set_stream_series(
        "ticks",
        vec![(10, json!(1)), (20, json!(2)), (30, json!(3))],
    );
    assert_eq!(l0.drain_stream_samples("ticks", 10, 25), vec![json!(2)]);
    let web_js = l0.emit_web_l0_module();
    assert!(web_js.contains("\"count\": 5"));
    assert!(web_js.contains("\"mode\": \"fast\""));
}

#[test]
fn l1_durable_state_survives_crash_relaunch_and_avoids_re_emitting_settled_intent() {
    let mut door = ModuleDoor::new(
        1,
        1,
        Target::Ios,
        vec![sample_schema()],
        SessionGrants::default(),
        false,
    )
    .unwrap();
    door.bind_package(
        "@exact/demo",
        "default",
        Binding::Double,
        BTreeSet::from(["core".into()]),
        true,
        PermissionState::Granted,
    )
    .unwrap();
    let mut coords = HostCoordinatorRegistry::default();
    let mut host = L1SessionHost::new("@exact/demo", "default", Binding::Double, DemoReducer);

    let key_before = host.snapshot(&door).canonical_state_key();
    let (ctx, _) = host
        .call(
            &mut door,
            &mut coords,
            "commitDurable",
            BTreeMap::from([("key".into(), json!("take-1"))]),
            1,
            CallOrigin::App,
            false,
            true,
            None,
        )
        .unwrap();
    let key_during = host.snapshot(&door).canonical_state_key();
    // Equal visible UI with distinct pending module state splits snapshot state key (E12).
    assert_ne!(key_before, key_during);
    assert_eq!(host.durable_emitted.len(), 1);

    // Fire virtual clock wake and settle durable operation.
    let fired = host.advance_clock(&mut door, &mut coords, 30).unwrap();
    assert_eq!(fired, vec![ctx.request_id]);
    host.apply_input(
        &mut door,
        &mut coords,
        ReducerInput::DurableResult {
            durable_op_id: ctx.request_id,
            idempotency_key: "take-1".into(),
            ok: true,
            payload: json!({"saved": true}),
        },
    )
    .unwrap();
    door.complete_call(&mut coords, ctx.request_id, true)
        .unwrap();

    // Crash and relaunch: `session` resets, `durable` survives!
    host.crash_and_relaunch();
    assert_eq!(host.state.session["ticks"], json!(0));
    assert_eq!(host.state.durable["committed"], json!(["take-1"]));

    // Replaying the same idempotency key after crash returns recorded outcome WITHOUT re-emitting!
    let emitted_before_replay = host.durable_emitted.len();
    let (_ctx2, _) = host
        .call(
            &mut door,
            &mut coords,
            "commitDurable",
            BTreeMap::from([("key".into(), json!("take-1"))]),
            1,
            CallOrigin::App,
            false,
            true,
            None,
        )
        .unwrap();
    assert_eq!(host.durable_emitted.len(), emitted_before_replay);
}

#[test]
fn seeded_fork_vs_replay_purity_catches_hidden_reducer_state() {
    let env = StepEnv {
        now_ms: 10,
        target: Target::Ios,
        provider: "default".into(),
        grants: BTreeSet::new(),
        binding: Binding::Double,
    };
    let schedule = vec![
        (env.clone(), ReducerInput::Timer { wake_id: 1 }),
        (env.clone(), ReducerInput::Timer { wake_id: 2 }),
        (env, ReducerInput::Timer { wake_id: 3 }),
    ];
    assert!(verify_reducer_purity(&DemoReducer, &schedule, 1).is_ok());

    let impure = ImpureSeededReducer {
        hidden_counter: AtomicU64::new(0),
    };
    assert!(verify_reducer_purity(&impure, &schedule, 1).is_err());
}

#[test]
fn door_trace_parity_matches_double_and_real_and_refuses_divergence() {
    let t_double = vec![
        DoorTraceEvent::CallAdmitted {
            request_id: 1,
            package_id: "@exact/demo".into(),
            operation: "inspect".into(),
            binding: Binding::Double,
            inherited_lease: false,
        },
        DoorTraceEvent::CallCompleted {
            request_id: 1,
            package_id: "@exact/demo".into(),
            operation: "inspect".into(),
        },
    ];
    let t_real = vec![
        DoorTraceEvent::CallAdmitted {
            request_id: 99,
            package_id: "@exact/demo".into(),
            operation: "inspect".into(),
            binding: Binding::Real,
            inherited_lease: false,
        },
        DoorTraceEvent::CallCompleted {
            request_id: 99,
            package_id: "@exact/demo".into(),
            operation: "inspect".into(),
        },
    ];
    assert!(compare_door_traces(&t_double, &t_real).is_ok());

    let mut diverged = t_real;
    diverged.push(DoorTraceEvent::ViewCommandRecorded {
        command_seq: 1,
        command_name: "extra".into(),
    });
    assert!(compare_door_traces(&t_double, &diverged).is_err());
}
