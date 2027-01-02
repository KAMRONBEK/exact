//! What a plan links of the standard packages: each keeps only the calls that the app makes.
use super::*;

/// Packages opt in with the calls their Swift provider implements on watchOS.
pub fn watchos_calls(package: &str) -> &'static [&'static str] {
    [
        auth_session::WATCHOS,
        bluetooth::WATCHOS,
        calls::WATCHOS,
        device::WATCHOS,
        local_auth::WATCHOS,
        local_network::WATCHOS,
        location::WATCHOS,
        media::WATCHOS,
        notifications::WATCHOS,
        passkeys::WATCHOS,
        sign_in::WATCHOS,
        vision::WATCHOS,
    ]
    .into_iter()
    .find_map(|(name, calls)| (package == name).then_some(calls))
    .unwrap_or_default()
}

pub fn background_provider(
    plan: &exact_plan::Plan,
    id: &str,
    schema: ModuleSchema,
) -> Result<ModuleSchema, String> {
    linked_slice(
        plan,
        id,
        schema,
        &[(background::SYNC, background::CALLS)],
        include_bytes!("../../../registry/declarations/background.json"),
    )
}

pub fn browser_provider(
    plan: &exact_plan::Plan,
    id: &str,
    schema: ModuleSchema,
) -> Result<ModuleSchema, String> {
    linked_slice(
        plan,
        id,
        schema,
        &[(browser::CORE, &[browser::OPEN])],
        include_bytes!("../../../registry/declarations/in-app-browser.json"),
    )
}

/// Whether the plan's `call`, `writeHtml` or `writePng`, runs in a linked provider, which calls the
/// native sanitizer. Apple also asks for the sanitizer on a paste.
pub fn sanitizes_clipboard(plan: &exact_plan::Plan, call: &str) -> bool {
    plan.modules.iter().any(|m| {
        let id = plan.str(m.package);
        id.starts_with("local/")
            && provider_interface(id) == clipboard::PACKAGE_ID
            && match plan.str(m.declared) {
                clipboard::WRITE_IMAGE => call == clipboard::WRITE_PNG,
                declared => declared == call,
            }
    })
}

/// The Swift files of `@exact/clipboard` that only some calls of a slice need, with those calls.
const CLIPBOARD_FILES: [(&str, &[&str]); 6] = [
    ("swift/ReadText.swift", &[clipboard::READ_TEXT]),
    (
        "swift/Sanitizer.swift",
        &[
            clipboard::WRITE_HTML,
            clipboard::WRITE_PNG,
            clipboard::WRITE_IMAGE,
            clipboard::READ_IMAGE,
        ],
    ),
    ("swift/WritePng.swift", &[clipboard::WRITE_PNG]),
    (
        "swift/Write.swift",
        &[
            clipboard::WRITE_TEXT,
            clipboard::WRITE_HTML,
            clipboard::WRITE_URL,
            clipboard::WRITE_ITEMS,
            clipboard::WRITE_PNG,
            clipboard::WRITE_IMAGE,
        ],
    ),
    ("swift/WriteHtml.swift", &[clipboard::WRITE_HTML]),
    ("swift/WriteText.swift", &[clipboard::WRITE_TEXT]),
];

/// Keeps only the calls of the plan. Each carries its own grant, because the calls of one slice
/// need different ones.
pub fn clipboard_provider(
    plan: &exact_plan::Plan,
    id: &str,
    schema: ModuleSchema,
    target: Target,
) -> Result<ModuleSchema, String> {
    use clipboard::*;
    let calls = [
        (ITEMS, WRITE_ITEMS),
        (CORE, READ_TEXT),
        (CORE, WRITE_TEXT),
        (CORE, WRITE_HTML),
        (CORE, WRITE_PNG),
        (LINK, WRITE_URL),
        (KINDS, CHANGES),
        (DETECT, HAS_WEB_URL),
        (IMAGE, WRITE_IMAGE),
        (PASTE, READ_IMAGE),
    ];
    let rows = || plan.modules.iter().filter(|m| plan.str(m.package) == id);
    let called = |slice| -> Vec<&str> {
        let linked = calls.into_iter().filter(|(of, name)| {
            *of == slice
                && links_call(PACKAGE_ID, slice, name, target.as_str())
                && rows().any(|m| plan.str(m.declared) == *name)
        });
        linked.map(|(_, name)| name).collect()
    };
    let (core, link, kinds) = (called(CORE), called(LINK), called(KINDS));
    let detect = called(DETECT);
    let mut schema = linked_slice(
        plan,
        id,
        schema,
        &[
            (ITEMS, &called(ITEMS)),
            (CORE, &core),
            (LINK, &link),
            (KINDS, &kinds),
            (DETECT, &detect),
            (IMAGE, &called(IMAGE)),
            (PASTE, &called(PASTE)),
        ],
        include_bytes!("../../../registry/declarations/clipboard.json"),
    )?;
    if target == Target::Windows {
        // Other targets' predicates can name slices absent from this program.
        for row in schema.providers.iter_mut().flat_map(|p| &mut p.targets) {
            for rule in &mut row.predicates {
                if rule.field == crate::SLICE_PREDICATE {
                    rule.allowed_values
                        .retain(|name| schema.slices.iter().any(|s| s.name == *name));
                }
            }
        }
    }
    let items = schema.slices.iter().any(|s| s.name == ITEMS);
    for slice in &mut schema.slices {
        let calls = || schema.operations.iter().filter(|op| op.slice == slice.name);
        let grants: BTreeSet<_> = calls().flat_map(|op| op.grants.iter().cloned()).collect();
        slice.grants = grants.into_iter().collect();
        for part in &mut slice.contributions {
            if let BundleContribution::AdapterSources { paths, .. } = part {
                paths.retain(|path| {
                    if items && path == "swift/Module.swift" {
                        return false;
                    }
                    let only = CLIPBOARD_FILES.iter().find(|(file, _)| file == path);
                    only.is_none_or(|(_, only)| calls().any(|op| only.contains(&op.name.as_str())))
                });
            }
        }
    }
    // Each call reads or replaces the whole clipboard at once, so none waits for another. Android's
    // calls run on a pool, so its writes do.
    for op in &mut schema.operations {
        if target != Target::Android || op.name == READ_TEXT {
            op.resources.clear();
        }
    }
    Ok(schema)
}

pub fn contacts_provider(
    plan: &exact_plan::Plan,
    id: &str,
    schema: ModuleSchema,
) -> Result<ModuleSchema, String> {
    linked_slice(
        plan,
        id,
        schema,
        &[(contacts::CORE, &[contacts::SELECT])],
        include_bytes!("../../../registry/declarations/contacts.json"),
    )
}

pub fn photos_provider(
    plan: &exact_plan::Plan,
    id: &str,
    schema: ModuleSchema,
) -> Result<ModuleSchema, String> {
    linked_slice(
        plan,
        id,
        schema,
        &[
            (photos::PICKER, &[photos::PICK_MEDIA]),
            (
                photos::LIBRARY,
                &[photos::QUERY_LIBRARY, photos::OPEN_PHOTO],
            ),
        ],
        include_bytes!("../../../registry/declarations/photos.json"),
    )
}

pub fn device_provider(
    plan: &exact_plan::Plan,
    id: &str,
    schema: ModuleSchema,
) -> Result<ModuleSchema, String> {
    linked_slice(
        plan,
        id,
        schema,
        &[
            (device::CORE, device::CALLS),
            (device::EXITS, &[device::EXIT_REASONS]),
            (device::PIN, &[device::REQUEST_PIN_WIDGET]),
        ],
        include_bytes!("../../../registry/declarations/device.json"),
    )
}

pub fn app_icon_provider(plan: &exact_plan::Plan, id: &str) -> Result<ModuleSchema, String> {
    linked_slice(
        plan,
        id,
        app_icon::schema(),
        &[(app_icon::CORE, app_icon::CALLS)],
        include_bytes!("../../../registry/declarations/app-icon.json"),
    )
}

pub fn dictionary_provider(plan: &exact_plan::Plan, id: &str) -> Result<ModuleSchema, String> {
    linked_slice(
        plan,
        id,
        dictionary::schema(),
        &[(dictionary::CORE, dictionary::CALLS)],
        include_bytes!("../../../registry/declarations/dictionary.json"),
    )
}

pub fn local_auth_provider(
    plan: &exact_plan::Plan,
    id: &str,
    schema: ModuleSchema,
) -> Result<ModuleSchema, String> {
    linked_slice(
        plan,
        id,
        schema,
        &[(local_auth::CORE, local_auth::CALLS)],
        include_bytes!("../../../registry/declarations/local-auth.json"),
    )
}

pub fn sign_in_provider(
    plan: &exact_plan::Plan,
    id: &str,
    schema: ModuleSchema,
    target: Target,
) -> Result<ModuleSchema, String> {
    let calls: &[(&str, &[&str])] = &[
        ("google", &["signInWithGoogle"]),
        ("apple", &["signInWithApple", "getAppleCredentialState"]),
    ];
    linked_slice(
        plan,
        id,
        schema,
        if target == Target::Android {
            &calls[..1]
        } else {
            calls
        },
        include_bytes!("../../../registry/declarations/sign-in.json"),
    )
}

pub fn local_network_provider(
    plan: &exact_plan::Plan,
    id: &str,
    schema: ModuleSchema,
) -> Result<ModuleSchema, String> {
    linked_slice(
        plan,
        id,
        schema,
        &[(local_network::CORE, &[local_network::NEARBY])],
        include_bytes!("../../../registry/declarations/local-network.json"),
    )
}

pub fn location_provider(
    plan: &exact_plan::Plan,
    id: &str,
    schema: ModuleSchema,
) -> Result<ModuleSchema, String> {
    linked_slice(
        plan,
        id,
        schema,
        &[(location::CORE, &[location::POSITION, location::PERMISSION])],
        include_bytes!("../../../registry/declarations/location.json"),
    )
}

pub fn immediate_passkeys(plan: &exact_plan::Plan) -> bool {
    plan.modules.iter().any(|row| {
        provider_interface(plan.str(row.package)) == passkeys::PACKAGE_ID
            && plan.str(row.declared) == passkeys::GET
            && passes(plan.str(row.substitute), passkeys::IMMEDIATE)
    })
}

pub fn passkeys_provider(
    plan: &exact_plan::Plan,
    id: &str,
    schema: ModuleSchema,
) -> Result<ModuleSchema, String> {
    let mut linked = linked_slice(
        plan,
        id,
        schema,
        &[
            (passkeys::CORE, passkeys::CALLS),
            (passkeys::SUPPORT, &[passkeys::SUPPORTED]),
            (passkeys::DETAILS, &[passkeys::SIGNAL]),
            (passkeys::CAPABILITIES, &[passkeys::PROBE]),
        ],
        include_bytes!("../../../registry/declarations/passkeys.json"),
    )?;
    if !immediate_passkeys(plan) {
        for part in linked.slices.iter_mut().flat_map(|s| &mut s.contributions) {
            if let BundleContribution::AdapterSources { paths, .. } = part {
                for path in paths {
                    match path.as_str() {
                        "swift/Immediate.swift" => *path = "swift/Standard.swift".into(),
                        "android/Immediate.kt" => *path = "android/Standard.kt".into(),
                        _ => {}
                    }
                }
            }
        }
    }
    Ok(linked)
}

pub(super) fn omit_reminder_actions(schema: &mut ModuleSchema) {
    for op in &mut schema.operations {
        op.args.retain(|field| field.name != REMINDER_ACTIONS);
    }
}

pub fn reminder_provider(
    plan: &exact_plan::Plan,
    id: &str,
    mut schema: ModuleSchema,
) -> Result<ModuleSchema, String> {
    if !reminder_may_use(plan, REMINDER_ACTIONS) {
        omit_reminder_actions(&mut schema);
    }
    linked_slice(
        plan,
        id,
        schema,
        &[
            ("local", &[SCHEDULE]),
            ("dismiss", &[CANCEL]),
            BADGE,
            ("settings", &[NOTIFICATION_SETTINGS]),
            ("status", &[STATUS]),
            ("permission", &[REQUEST_PERMISSION]),
            ("push", &[SUBSCRIBE, UNSUBSCRIBE, PUSH_SUBSCRIPTION]),
            ("events", &[PUSH_EVENTS]),
        ],
        include_bytes!("../../../registry/declarations/notifications.json"),
    )
}

pub fn recording_schema(
    plan: &exact_plan::Plan,
    id: &str,
    schema: ModuleSchema,
    target: Target,
) -> Result<ModuleSchema, String> {
    let mut allowed: Vec<(&str, &[&str])> =
        vec![(media::AUDIO, &[media::START, media::STOP, media::LEVEL])];
    match target {
        Target::Ios | Target::Macos => allowed.push((media::VIDEO, media::VIDEO_CALLS)),
        Target::Android => {
            let mute = plan.modules.iter().any(|row| {
                plan.str(row.package) == id && plan.str(row.declared) == media::MUTE_VIDEO
            });
            let calls = if mute {
                media::VIDEO_CALLS
            } else {
                &[media::START_VIDEO, media::STOP_VIDEO]
            };
            allowed.push((media::VIDEO, calls));
            allowed.push((media::STILL, &[media::STILL_PHOTO]));
        }
        _ => {}
    }
    if matches!(target, Target::Ios | Target::Macos | Target::Android) {
        allowed.push((media::PLAYBACK, &[media::PLAYBACK_LEVEL]));
    }
    if matches!(target, Target::Ios | Target::Android) {
        allowed.push((media::CAMERA, &[media::PHOTO]));
    }
    let mut schema = linked_slice(
        plan,
        id,
        schema,
        &allowed,
        include_bytes!("../../../registry/declarations/media.json"),
    )?;
    for view in &mut schema.views {
        view.props
            .retain(|p| !media::WEB_VIEW_PROPS.contains(&p.name.as_str()));
    }
    Ok(schema)
}

/// Verify the declaration before generating a decoder. A stored plan can only
/// link operations from the selected slice of the installed package.
pub(crate) fn linked_slice(
    plan: &exact_plan::Plan,
    id: &str,
    mut schema: ModuleSchema,
    allowed: &[(&str, &[&str])],
    declaration: &[u8],
) -> Result<ModuleSchema, String> {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(declaration);
    let mut selected = BTreeSet::new();
    let mut streams = BTreeSet::new();
    for row in plan.modules.iter().filter(|m| plan.str(m.package) == id) {
        let Some(&(slice, _)) = allowed
            .iter()
            .find(|(_, names)| names.contains(&plan.str(row.declared)))
        else {
            return Err(format!(
                "{id} has no provider for {}",
                plan.str(row.declared)
            ));
        };
        let name = plan.str(row.declared);
        let live = schema
            .streams
            .iter()
            .any(|s| s.slice == slice && s.name == name);
        if live {
            streams.insert(name);
        }
        // A resource reads an operation without sending it.
        let reads = schema
            .operations
            .iter()
            .any(|op| op.slice == slice && op.name == name && op.read_only);
        if row.live != live
            || row.send == (live || reads)
            || plan.str(row.request) != format!("schema:{slice}:{digest:x}")
        {
            return Err(format!("Recompile {id} with the installed {slice} schema"));
        }
        selected.insert(slice);
    }
    if plan.views.iter().any(|v| plan.str(v.package) == id) {
        let view = standard_view(id).ok_or_else(|| format!("Unexpected view for {id}"))?;
        if !allowed.iter().any(|(slice, _)| *slice == view.slice)
            || !view.matches_view(plan, &view.request(&format!("{digest:x}")))
        {
            return Err(format!(
                "Recompile {id} with the installed {} schema",
                view.slice
            ));
        }
        selected.insert(view.slice);
        schema.views.retain(|v| v.name == view.name);
    } else {
        if id == MEDIA_PROVIDER && selected.contains(media::STILL) {
            return Err("Place a Viewfinder from @exact/media to call takeStillPhoto.".into());
        }
        if id == MEDIA_PROVIDER && selected.contains(media::CAMERA) {
            return Err("Place a Viewfinder from @exact/media to call takePhoto.".into());
        }
        schema.views.clear();
    }
    schema.slices.retain(|s| selected.contains(s.name.as_str()));
    schema.operations.retain(|op| {
        selected.contains(op.slice.as_str())
            && allowed
                .iter()
                .any(|(slice, names)| *slice == op.slice && names.contains(&op.name.as_str()))
    });
    if schema.slices.is_empty() {
        return Err(format!("No linked operations in {id}"));
    }
    schema.streams.retain(|s| streams.contains(s.name.as_str()));
    Ok(schema)
}
