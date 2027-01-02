use super::*;

fn tree_inputs(
    dir: &Path,
    name: &str,
    consulted: &mut BTreeSet<PathBuf>,
    bound: Option<&Path>,
    depth: u8,
    target: Target,
) -> Result<(), String> {
    let generated = match target {
        Target::Android => depth == 1 && matches!(name, "build" | ".gradle" | ".kotlin"),
        Target::Web => name == "node_modules",
        _ => matches!(name, ".build" | ".swiftpm"),
    };
    if name == ".git" || generated {
        return Ok(());
    }
    if depth >= 64 {
        return Err(format!(
            "provider input path is too deep under {}",
            dir.display()
        ));
    }
    let candidate = dir.join(name);
    if target.is_apple() && candidate.is_symlink() {
        let framework = if dir.ends_with("Versions") {
            dir.parent().unwrap_or(dir)
        } else {
            dir
        };
        let manual = target == Target::Macos
            && framework
                .parent()
                .is_some_and(|p| p.ends_with("macos/Frameworks/macosx"));
        let sdk = candidate
            .ancestors()
            .nth(depth as usize)
            .is_some_and(|p| p.ends_with("SDK"))
            && framework
                .ancestors()
                .nth(2)
                .and_then(Path::extension)
                .is_some_and(|ext| ext == "xcframework");
        if manual || sdk {
            mac_framework_alias(&candidate)?;
            consulted.insert(candidate);
            return Ok(());
        }
    }
    let path = if target.is_apple() && depth == 1 && dir.ends_with("SDK") && candidate.is_symlink()
    {
        linked::swift_package(&candidate, bound)?;
        candidate
    } else {
        child(dir, name)?
    };
    if path.is_file() {
        consulted.insert(path);
        return Ok(());
    }
    for entry in path.read_dir().map_err(|e| e.to_string())? {
        let name = entry
            .map_err(|e| e.to_string())?
            .file_name()
            .into_string()
            .map_err(|_| "non-UTF-8 provider file")?;
        tree_inputs(&path, &name, consulted, bound, depth + 1, target)?;
    }
    Ok(())
}

fn source_files(
    root: &Path,
    target: Target,
    consulted: &mut BTreeSet<PathBuf>,
    bound: Option<&Path>,
) -> Result<Vec<String>, String> {
    let mut paths = provider_files(root, target, target.as_str(), consulted, bound)?;
    if matches!(target, Target::Ios | Target::Macos) {
        paths.extend(provider_files(root, target, "apple", consulted, bound)?);
        let mut names = BTreeSet::new();
        for source in &paths {
            if !names.insert(Path::new(source).file_name()) {
                return Err(format!(
                    "duplicate Swift filename {source:?} in shared and platform sources"
                ));
            }
        }
        let modules = root.parent().ok_or("missing modules directory")?;
        if !paths.is_empty() && modules.join("Package.resolved").exists() {
            consulted.insert(child(modules, "Package.resolved")?);
        }
    }
    paths.sort();
    Ok(paths)
}

fn provider_files(
    root: &Path,
    target: Target,
    folder: &str,
    consulted: &mut BTreeSet<PathBuf>,
    bound: Option<&Path>,
) -> Result<Vec<String>, String> {
    if !root.join(folder).try_exists().map_err(|e| e.to_string())? {
        return Ok(vec![]);
    }
    let dir = child(root, folder)?;
    if matches!(target, Target::Windows | Target::Linux) && dir.join("app.rs").is_file() {
        tree_inputs(root, folder, consulted, bound, 0, target)?;
        return Ok(vec![format!("{folder}/app.rs")]);
    }
    let mut paths = vec![];
    for entry in dir
        .read_dir()
        .map_err(|e| format!("{}: {e}", dir.display()))?
    {
        let file = entry.map_err(|e| e.to_string())?;
        let name = file
            .file_name()
            .into_string()
            .map_err(|_| "provider file name must be UTF-8")?;
        let pick = match target {
            Target::Web => matches!(name.as_str(), "index.js" | "index.mjs" | "index.ts"),
            Target::Android => name.ends_with(".kt"),
            Target::Linux | Target::Windows if name == "lib.rs" => true,
            Target::Linux | Target::Windows => {
                return Err(format!(
                    "Found {name:?} in {}. Put the compiled provider in {} or share app.rs at the module root.",
                    dir.display(),
                    dir.join("app.rs").display()
                ));
            }
            Target::Tvos => false,
            _ => name.ends_with(".swift"),
        };
        if ((folder != "apple" || name == "SDK")
            && matches!(target, Target::Ios | Target::Macos)
            && matches!(
                name.as_str(),
                "SDK" | "Frameworks" | "Resources" | "Package.resolved"
            ))
            || target == Target::Web
            || (target == Target::Android && name == "SDK")
        {
            tree_inputs(&dir, &name, consulted, bound, 0, target)?;
        }
        if target.is_apple() && (name.ends_with(".metal") || name.ends_with(".h")) {
            let path = child(&dir, &name)?;
            if !path.is_file() {
                return Err(format!("invalid Metal input {name:?}"));
            }
            consulted.insert(path);
        }
        if target == Target::Android
            && (name == "AndroidManifest.xml" || name.ends_with(".aar") || name.ends_with(".jar"))
        {
            let path = child(&dir, &name)?;
            if !path.is_file() {
                return Err(format!("invalid Android input {name:?}"));
            }
            consulted.insert(path);
        }
        if pick {
            if !child(&dir, &name)?.is_file() || name.contains(['\n', '\r', '\\']) {
                return Err(format!("invalid provider source {name:?}"));
            }
            paths.push(format!("{folder}/{name}"));
        }
    }
    if target == Target::Web && paths.len() > 1 {
        return Err(format!("{}: select one web entry file", dir.display()));
    }
    Ok(paths)
}

/// Why a module that requires `process.run` has no provider for `target`.
fn starts_no_program(id: &str, runs: bool, target: Target) -> Option<String> {
    if matches!(target, Target::Linux | Target::Macos | Target::Windows) || !runs {
        return None;
    }
    Some(format!(
        "`{id}` runs programs on macOS, Linux and Windows. It cannot run on {}. Run the tool on a server and request its output.",
        target.as_str()
    ))
}

fn command_refusal(views: &[ViewDecl], target: Target) -> Option<String> {
    if !matches!(target, Target::Ios | Target::Macos | Target::Tvos) {
        return None;
    }
    for view in views {
        for command in view.commands.iter().filter(|c| c.answers()) {
            let name = command.name.as_str();
            if target == Target::Tvos {
                return Some(format!(
                    "`{}.{name}` cannot answer its caller on tvos. Declare the command without `->` and send the value in an event.",
                    view.name
                ));
            }
            // Swift distinguishes argument labels, but an unqualified Props.self
            // in the decoder can also name a method with parameters.
            let conflicts = match name {
                "Props" => true,
                _ if !command.args.is_empty() => false,
                "destroy" | "view" => true,
                "keyView" => target == Target::Macos,
                "viewController" | "contentScrollView" | "containerAutoresizingMask" => {
                    target == Target::Ios
                }
                _ => view.events.iter().any(|event| {
                    event.payload == TypeRef::Unit && codegen::swift_event(&event.name) == name
                }),
            };
            if conflicts {
                return Some(format!(
                    "`{}.{name}` conflicts with a Swift view member on {}. Rename the command.",
                    view.name,
                    target.as_str()
                ));
            }
        }
    }
    None
}

pub(super) fn add_sources(
    root: &Path,
    targets: &[Target],
    schema: &mut ModuleSchema,
    consulted: &mut BTreeSet<PathBuf>,
    bound: Option<&Path>,
) -> Result<(), String> {
    let runs = runs_programs(schema);
    let mac_error = runs
        .then(|| check_program_arguments(schema).err())
        .flatten();
    let provider = &mut schema.providers[0];
    for target in Target::ALL {
        let mut refusal = None;
        // A declaration lists every host. Preserve a broken adapter's
        // diagnostic there until the corresponding target is selected.
        // The adapter of tvOS does not read them.
        let mut keyed = schema.streams.iter().filter(|_| target == Target::Tvos);
        let keyed = keyed.find(|st| !st.args.is_empty());
        let files = if let Some(st) = keyed {
            refusal = Some(format!(
                "`{}` cannot take stream arguments on tvos. Replace it with a parameterless revision stream and a keyed `read`.",
                st.name
            ));
            vec![]
        } else if let Some(group) = schema.slices[0]
            .grants
            .iter()
            .find_map(|grant| match grant {
                GrantSpec::Capability { name } => install::group_id(name).filter(|id| {
                    target != Target::Macos && !(target == Target::Ios && id.starts_with("group."))
                }),
                _ => None,
            })
        {
            let remedy = if group.starts_with("group.") {
                "Use iOS or macOS, or remove the group provider."
            } else {
                "Team-prefixed groups require macOS. For iOS, install the provider with a registered identifier such as group.org.example.shared."
            };
            refusal = Some(format!(
                "{} cannot sign for App Group {group}. {remedy}",
                target.as_str()
            ));
            vec![]
        } else if let Some(reason) = starts_no_program(&schema.package_id, runs, target) {
            refusal = Some(reason);
            vec![]
        } else if let Some(reason) = command_refusal(&schema.views, target) {
            refusal = Some(reason);
            vec![]
        } else if targets.contains(&target) {
            match apple::check_provider_requirements(&schema.slices[0].grants, target)
                .and_then(|_| source_files(root, target, consulted, bound))
            {
                Ok(_) if target == Target::Macos && mac_error.is_some() => {
                    refusal = mac_error.clone();
                    vec![]
                }
                Ok(files) => files,
                Err(reason) if targets.len() > 1 => {
                    refusal = Some(reason);
                    vec![]
                }
                Err(reason) => return Err(reason),
            }
        } else {
            vec![]
        };
        let binding = files.first().cloned();
        let supported = binding.is_some();
        provider.targets.push(TargetSupport {
            target,
            supported,
            min_os: None,
            binding,
            refusal_reason: refusal.or_else(|| {
                (!supported).then(|| {
                    let slug = &schema.package_id[6..];
                    if slug == "face-tracking" && schema.operations.iter().any(|op| op.name == "startFaceTracking") {
                        return "local/face-tracking requires iOS, macOS or Android. Import the component that calls startFaceTracking by platform and provide manual controls here.".into();
                    }
                    if slug == "global-pointer" && schema.streams.iter().any(|s| s.name == "presses") {
                        let why = match target {
                            Target::Linux => "Wayland does not let an app observe clicks outside its windows.",
                            Target::Windows => "The installed module has no Windows provider.",
                            _ => "This host cannot report clicks outside the app.",
                        };
                        return format!("{why} Use pointerdown and pointerup inside your own window.");
                    }
                    let places = schema.operations.iter().any(|op| op.name == "setBounds");
                    if slug == "desktop-window" && places && target == Target::Linux {
                        return "Wayland does not let an app place its window.".into();
                    }
                    if slug == "window-resize" && schema.streams.iter().any(|s| s.name == "windowResize") {
                        return "The installed windowResize stream works in standalone apps on macOS and iOS 26 or later. For the size alone, read exactViewport().".into();
                    }
                    if slug == "window-capture" && schema.streams.iter().any(|s| s.name == "windowCapture") {
                        return format!("The installed windowCapture stream needs macOS or Windows. Add a provider in modules/window-capture/{}/ or remove the stream on this host.", target.as_str());
                    }
                    let host = target.as_str();
                    let mut reason = if matches!(target, Target::Linux | Target::Windows) {
                        format!("{} needs a {host} implementation under modules/{slug}/{host}/app.rs or a shared entry in modules/{slug}/app.rs", schema.package_id)
                    } else {
                        format!("{} needs a {host} implementation under modules/{slug}/{host}/", schema.package_id)
                    };
                    if slug == "fit-actions" && schema.views.iter().any(|view| view.name == "fit-actions") {
                        reason += ". The installed row works on iOS and macOS. Use ordinary buttons with fixed titles here.";
                    }
                    if slug == "fit-caption" && schema.views.iter().any(|view| view.name == "fit-caption") {
                        reason += r#". For a fixed caption, use `text "24" aria-hidden=true` and keep the full name on the column."#;
                    }
                    let reads = schema.views.iter().any(|view| view.name == "reading-text");
                    if slug == "reading-text" && reads && !matches!(target, Target::Web | Target::Ios | Target::Macos) {
                        reason += ". `exact module install` has one for iOS, macOS and the web. On this host, show the sentence in a `text` without its readings.";
                    }
                    if slug == "scenes" && schema.operations.iter().any(|op| op.name == "requestScene") {
                        reason += ". The installed requestScene and sceneState work on standalone iOS. Use openWindow here if opening in place is acceptable.";
                    }
                    if slug == "gamepad" && schema.streams.iter().any(|s| s.name == "gamepadShortcuts") {
                        reason += ". The installed gamepadShortcuts stream works on iOS, macOS and the web. Show the buttons without hints on this host.";
                    }
                    let taps = schema.operations.iter().any(|op| op.name == "readMicrophone");
                    if slug == "microphone" && taps && matches!(target, Target::Linux | Target::Windows | Target::Tvos) {
                        reason += ". `exact module install` has one for iOS, macOS, Android and the web. This host has no microphone input.";
                    }
                    reason
                })
            }),
            predicates: vec![],
            receipt_class: ReceiptClass::Unattended,
        });
        if supported {
            provider.default_for_targets.push(target);
            consulted.extend(files.iter().map(|name| root.join(name)));
            schema.slices[0]
                .contributions
                .push(BundleContribution::AdapterSources {
                    target,
                    paths: files,
                });
        }
    }
    Ok(())
}
