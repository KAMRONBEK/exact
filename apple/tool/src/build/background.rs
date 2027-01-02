//! Opt-in pre-scene `AppDelegate` background task host wiring (`LLP 1266.003`).
//!
//! Apps declaring `background_tasks` in `app.json` link `ExactBackgroundAdapter` +
//! `apple/background/BackgroundHost.swift` and get one typed `AppDelegate` launch hook
//! that attaches an app-owned `ExactBackgroundCoordinator`, registers every deduplicated
//! physical iOS `BGTaskScheduler` slot once before scenes connect, reconciles pending
//! slots, and dispatches wakes into the declared bundled JS handler. Plain apps emit
//! nothing and retain zero `BackgroundTasks` or `ExactBackgroundAdapter` symbols (`P9`).

use super::super::{paths::SwiftFiles, Result};
use super::{DeliveryHooks, SwiftHooks};
use exact_apple_stamp::plist::{
    background_tasks_from_manifest, physical_slot_suffix, BackgroundTaskSpec,
};
use exact_plan::TypeKind;
use std::collections::BTreeSet;
use std::fmt::Write;

const WIDGET_WAKE_HEADER: &str = "intptr_t exact_widget_wake_values(const uint8_t *, size_t, const uint8_t *, size_t, const uint8_t *, size_t, uint8_t *, size_t);\n";

impl SwiftHooks {
    pub(in crate::build) fn prepare_background(
        &mut self,
        app_dir: &std::path::Path,
        bundle_id: &str,
        manifest: &contract::Manifest,
        plan: &exact_plan::Plan,
        ibex_bytes: Option<&[u8]>,
        launches: bool,
        widget_registry: Option<&mut String>,
        header: &mut String,
        sources: &mut Vec<std::path::PathBuf>,
    ) -> Result<()> {
        let (tasks, compiled) = prepare_for_app(
            Some(app_dir),
            bundle_id,
            manifest,
            plan,
            ibex_bytes,
            !matches!(self.delivery, DeliveryHooks::None),
        )?;
        if let Some(registry) = widget_registry {
            let mut targets = std::collections::BTreeMap::new();
            for task in &tasks {
                let kinds = widget_kinds(task, manifest, plan)?;
                if !kinds.is_empty() {
                    targets.insert(&task.handler, kinds);
                }
            }
            if !targets.is_empty() {
                sources.swift(true, "background/WidgetWake");
                *header += WIDGET_WAKE_HEADER;
                let _ = writeln!(registry, "let widgetWakeKinds: [String: [String]] = [");
                for (handler, kinds) in targets {
                    let _ = writeln!(registry, "  {handler:?}: {kinds:?},");
                }
                *registry += "]\n";
            }
        }
        self.module_background_sessions = launches && manifest.handles_background_url_sessions();
        self.background_tasks = tasks;
        self.compiled_background_handlers = compiled;
        self.activity_presses = manifest
            .live_activities()?
            .into_iter()
            .filter_map(|activity| Some((activity.kind, activity.press?)))
            .collect();
        needs_launch(&self.background_tasks, launches)?;
        let ibex_bg_http = self.ibex_http();
        if ibex_bg_http && self.has_script_background_tasks() {
            *header += super::super::http_links::WAKE_HTTP_HEADER;
            sources.swift(true, "background/WakeHTTP");
        }
        Ok(())
    }

    pub(in crate::build) fn has_script_background_tasks(&self) -> bool {
        self.background_tasks
            .iter()
            .any(|t| !self.compiled_background_handlers.contains(&t.handler))
    }

    pub(in crate::build) fn has_script_background_handlers(&self) -> bool {
        self.has_script_background_tasks()
            || self
                .activity_presses
                .iter()
                .any(|(_, p)| !self.compiled_background_handlers.contains(p))
    }
}

/// A wake can supply the resource directly only when the handler is its own source.
/// The widget compiler checks the dated props against the extension's plan.
fn widget_kinds(
    task: &BackgroundTaskSpec,
    manifest: &contract::Manifest,
    plan: &exact_plan::Plan,
) -> Result<Vec<String>> {
    if task.slot_identifier.is_some() {
        return Ok(Vec::new());
    }
    let resources = plan
        .resources
        .iter()
        .filter(|r| plan.str(r.source) == task.handler && plan.type_(r.ty).kind == TypeKind::List);
    let names: BTreeSet<_> = resources.map(|r| plan.str(r.name)).collect();
    if names.is_empty() {
        return Ok(Vec::new());
    }
    Ok(manifest
        .widgets()?
        .into_iter()
        .filter(|w| names.contains(w.refresh.as_str()))
        .map(|w| w.kind)
        .collect())
}

/// Validate `background_tasks` in `manifest` against `plan`, bundled bytecode (`ibex_bytes`),
/// and delivery state, returning the sorted logical task table.
#[cfg(test)]
pub(in crate::build) fn prepare(
    bundle_id: &str,
    manifest: &contract::Manifest,
    plan: &exact_plan::Plan,
    ibex_bytes: Option<&[u8]>,
    has_delivery: bool,
) -> Result<Vec<BackgroundTaskSpec>> {
    prepare_for_app(None, bundle_id, manifest, plan, ibex_bytes, has_delivery)
        .map(|(tasks, _)| tasks)
}

/// Validate `background_tasks` in `manifest` against `plan`, compiled app code (`app_dir`),
/// bundled bytecode (`ibex_bytes`), and delivery state, returning the sorted logical task table
/// and the set of background/press handler names backed by compiled app code.
pub(in crate::build) fn prepare_for_app(
    app_dir: Option<&std::path::Path>,
    bundle_id: &str,
    manifest: &contract::Manifest,
    plan: &exact_plan::Plan,
    ibex_bytes: Option<&[u8]>,
    has_delivery: bool,
) -> Result<(Vec<BackgroundTaskSpec>, BTreeSet<String>)> {
    let tasks = background_tasks_from_manifest(bundle_id, manifest).map_err(|e| e.to_string())?;
    let activities = manifest.live_activities()?;
    let presses: Vec<(&str, &str)> = activities
        .iter()
        .filter_map(|a| Some((a.kind.as_str(), a.press.as_deref()?)))
        .collect();
    return_if!(tasks.is_empty() && presses.is_empty() => Ok((tasks, BTreeSet::new())));
    let what = if tasks.is_empty() {
        "`press` in live_activities"
    } else {
        "background_tasks"
    };
    let app_sources: BTreeSet<&str> = exact_core_plan::app_source_names(plan).collect();
    for task in &tasks {
        reject_if!(!app_sources.contains(task.handler.as_str()) =>
            "background_tasks[{:?}] handler {:?} is not a declared Contract app source; declare a zero-argument app source returning unit, bool, or string",
            task.id, task.handler);
        let source = plan
            .sources
            .iter()
            .find(|s| plan.str(s.name) == task.handler)
            .expect("app_source_names yields only plan.sources entries");
        reject_if!(source.params.len != 0 =>
            "background_tasks[{:?}] handler {:?} takes {} parameter(s); background handlers must take 0 parameters",
            task.id, task.handler, source.params.len);
        let kind = plan.type_(source.ty).kind;
        if kind == TypeKind::List && !widget_kinds(task, manifest, plan)?.is_empty() {
            continue;
        }
        reject_if!(!matches!(kind, TypeKind::Unit | TypeKind::Bool | TypeKind::String) =>
            "background_tasks[{:?}] handler {:?} returns {kind:?}; return unit, bool, or string, or use a module task whose handler supplies a widget’s refresh resource",
            task.id, task.handler);
    }
    for (kind, press) in &presses {
        let source = plan.sources.iter().find(|s| plan.str(s.name) == *press);
        let source = source.filter(|_| app_sources.contains(press));
        let fits = source.is_some_and(|source| {
            source.params.len == 3
                && source
                    .params
                    .iter()
                    .all(|p| plan.type_(plan.source_param(p).ty).kind == TypeKind::String)
                && matches!(
                    plan.type_(source.ty).kind,
                    TypeKind::Unit | TypeKind::Bool | TypeKind::String
                )
        });
        reject_if!(!fits =>
            "live_activities {kind:?} names press {press:?}; declare an app source {press}(activity: string, name: string, value: string) that returns unit, bool or string");
    }
    let compiled_all: BTreeSet<String> = app_dir
        .map(|app| super::super::app_code::sources(app, exact_library_build::Host::Ios))
        .transpose()
        .map_err(|e| e.to_string())?
        .unwrap_or_default()
        .into_iter()
        .collect();
    let handler_names: BTreeSet<&str> = tasks
        .iter()
        .map(|t| t.handler.as_str())
        .chain(presses.iter().map(|(_, press)| *press))
        .collect();
    let compiled_handlers: BTreeSet<String> = handler_names
        .iter()
        .filter(|name| compiled_all.contains(**name))
        .map(|name| (*name).to_owned())
        .collect();
    let script_handlers: BTreeSet<&str> = handler_names
        .iter()
        .copied()
        .filter(|name| !compiled_handlers.contains(*name))
        .collect();
    // Over-the-air delivery cannot update bundled app.ibc bytecode for script handlers, whereas
    // compiled handlers are fixed in the binary with signatures pinned by the delivery digest.
    reject_if!(has_delivery && !script_handlers.is_empty() =>
        "{what} in app.ts cannot be combined with over-the-air delivery; script background handlers execute bundled bytecode only");
    if !script_handlers.is_empty() {
        let bytes = ibex_bytes.ok_or_else(|| {
            format!("{what} needs bundled app bytecode: export each named app source from `app.ts` or compiled app code")
        })?;
        let other_sources: Vec<String> = app_sources
            .iter()
            .filter(|name| !script_handlers.contains(*name))
            .map(|name| (*name).to_owned())
            .collect();
        let has_script_press = presses
            .iter()
            .any(|(_, press)| script_handlers.contains(*press));
        reject_if!(has_script_press && super::super::app_http(Some(bytes)) =>
            "A Live Activity press cannot run an app.ts that imports `exact:http`. Remove the press handler from live_activities or remove the import.");
        reject_if!(has_script_press && super::super::app_direct(Some(bytes)) =>
            "A Live Activity press cannot run an app.ts that imports `exact:app`; remove the press handler or the import.");
        exact_js_ibex::IbexAppCarrier::verify_sending_and_keeping(plan, bytes, &other_sources)
            .map_err(|e| format!("{what}: bundled `app.ibc` failed export verification: {e}"))?;
    }
    Ok((tasks, compiled_handlers))
}

/// Only a module that ran at launch can run a task of kind `module`.
fn needs_launch(tasks: &[BackgroundTaskSpec], launches: bool) -> Result<()> {
    let own = tasks.iter().find(|task| task.slot_identifier.is_none());
    match own.filter(|_| !launches) {
        Some(task) => Err(format!(
            "background_tasks[{:?}] has kind \"module\", but no module that the app uses requires app.launch. Declare `requires app.launch` in the module that runs the task, and approve app.launch in the app's grants.",
            task.id
        )
        .into()),
        None => Ok(()),
    }
}

/// Format the Swift tuple entries for `exactDeclaredBackgroundTasks`.
pub(super) fn format_task_entries(tasks: &[BackgroundTaskSpec]) -> String {
    tasks
        .iter()
        .filter(|t| t.slot_identifier.is_some())
        .map(|t| {
            let suffix =
                physical_slot_suffix(t.processing, t.requires_network, t.requires_external_power);
            format!(
                "(id: {:?}, handler: {:?}, slotSuffix: {:?}, processing: {}, requiresNetwork: {}, requiresExternalPower: {})",
                t.id, t.handler, suffix, t.processing, t.requires_network, t.requires_external_power
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Emit an opt-in `AppDelegate` `didFinishLaunchingWithOptions` extension attaching the
/// app-owned `ExactBackgroundCoordinator`, registering every installed physical slot via
/// `BGTaskScheduler.shared.register`, and wiring bundled JS / compiled app code handler dispatch.
/// Every compiled background task and Live Activity press uses the single
/// `exact_library_background_run` path with active plan, arguments, host services, OS budget, and
/// expiration/revocation cancellation. Emits nothing when `tasks` and `presses` are empty (`P9`).
#[allow(clippy::too_many_arguments)]
pub(super) fn emit_hooks(
    out: &mut String,
    tasks: &[BackgroundTaskSpec],
    presses: &[(String, String)],
    compiled_handlers: &BTreeSet<String>,
    app_modules: bool,
    ibex_http: bool,
    library_http: bool,
    library_sockets: bool,
    app_code_loaded: bool,
    delivery_plan: Option<&str>,
    library_services: bool,
) {
    return_if!(tasks.is_empty() && presses.is_empty());
    let has_compiled = !compiled_handlers.is_empty();
    let has_script = tasks
        .iter()
        .any(|t| !compiled_handlers.contains(&t.handler))
        || presses.iter().any(|(_, p)| !compiled_handlers.contains(p));
    let task_entries = format_task_entries(tasks);
    let bg_op_bridge = if library_services && !tasks.is_empty() {
        "func exactLibraryBackgroundOp(\n\
         \x20 _ host: AnyObject?, _ action: UInt8, _ taskId: String, _ kind: String, _ source: String,\n\
         \x20 _ earliestMs: Int64, _ reqNet: Bool, _ reqPower: Bool\n\
         ) -> String? {\n\
         \x20 let coordinator: ExactBackgroundCoordinator? = (host as? ExactLibraryServicesHost)?.runOnMainAbortable {\n\
         \x20   ExactBackgroundCoordinator.serving(UIApplication.shared.delegate)\n\
         \x20 } ?? nil\n\
         \x20 guard let coordinator else { return \"background coordinator is not started\" }\n\
         \x20 do {\n\
         \x20   switch action {\n\
         \x20   case 1:\n\
         \x20     let net: ExactBackgroundNetworkConstraint = reqNet ? .connected : .any\n\
         \x20     let interval = max(ExactBackgroundCoordinator.minSyncIntervalMs, earliestMs > 0 ? earliestMs : 900_000)\n\
         \x20     try coordinator.registerSync(ExactBackgroundSyncRequest(\n\
         \x20       taskId: taskId, accountId: \"default\", minIntervalMs: interval,\n\
         \x20       constraints: ExactBackgroundConstraints(network: net, charging: reqPower, requiresProcessing: kind == \"processing\")\n\
         \x20     ))\n\
         \x20   case 2:\n\
         \x20     let delay = max(Int64(0), earliestMs)\n\
         \x20     try coordinator.requestSync(ExactBackgroundOneShotRequest(taskId: taskId, accountId: \"default\", minDelayMs: delay))\n\
         \x20   case 3:\n\
         \x20     _ = try coordinator.unregisterSync(taskId: taskId)\n\
         \x20   default:\n\
         \x20     return \"unknown background action\"\n\
         \x20   }\n\
         \x20   return nil\n\
         \x20 } catch {\n\
         \x20   return error.localizedDescription\n\
         \x20 }\n\
         }\n"
    } else {
        ""
    };
    let params =
        "  _ handlerName: String,\n  _ context: ExactBackgroundWakeContext,\n  _ args: Data = Data([6, 0, 0, 0, 0]),\n  prepareHTTP: ((UnsafeMutableRawPointer) -> AnyObject?)? = nil\n";
    // For app.ts, only a task sends HTTP; a Live Activity press passes no script transport.
    // Compiled handlers receive the app's `net.fetch` grants and host services in both tasks and
    // Live Activity presses (LLP 1126.001 WP13, LLP 1279).
    let has_script_tasks = tasks
        .iter()
        .any(|t| !compiled_handlers.contains(&t.handler));
    let transport = if ibex_http && has_script_tasks {
        ", prepareHTTP: { WakeHTTP($0, context, name) }"
    } else {
        ""
    };
    let invoke_args =
        format!("name, context in exactInvokeBundledBackgroundHandler(name, context{transport})");
    let body = if app_modules {
        "  return exactInvokeBackgroundHandlerWithModules(handlerName, context, args: args, plan: plan, ibc: ibc, prepareHTTP: prepareHTTP)\n"
    } else {
        "  return exactRunBundledCarrier(handlerName, args: args, plan: plan, ibc: ibc, invoke: exact_ibex_carrier_call, stillAuthorized: { context.isAuthorized }, prepareHTTP: prepareHTTP)\n"
    };
    let (mut table, mut start) = (String::new(), String::new());
    if !task_entries.is_empty() {
        table = format!(
            "let exactDeclaredBackgroundTasks: [(id: String, handler: String, slotSuffix: String, processing: Bool, requiresNetwork: Bool, requiresExternalPower: Bool)] = [{task_entries}]\n"
        );
        start = format!(
            "    _ = exactStartBackgroundHost(\n      self,\n      tasks: exactDeclaredBackgroundTasks,\n      invokeHandler: {{ {invoke_args} }}\n    )\n"
        );
    }
    let mut own = String::new();
    for task in tasks.iter().filter(|t| t.slot_identifier.is_none()) {
        let _ = write!(own, "{:?}: {:?}, ", task.id, task.handler);
    }
    if !own.is_empty() {
        let _ = writeln!(
            start,
            "    exactServeModuleTasks(self, [{own}]) {{ {invoke_args} }}"
        );
    }
    let compiled_dispatch = if has_compiled {
        let names = compiled_handlers
            .iter()
            .map(|n| format!("{n:?}"))
            .collect::<Vec<_>>()
            .join(", ");
        let load_libs = if app_code_loaded {
            r#"    guard let path = Bundle.main.privateFrameworksPath.map({ $0 + "/AppCode.dylib" }),
      let handle = dlopen(path, RTLD_NOW),
      let sym = dlsym(handle, "exact_app_libraries")
    else { return .retry }
    typealias Entry = @convention(c) () -> UnsafeRawPointer?
    let libs = unsafeBitCast(sym, to: Entry.self)()"#
        } else {
            "    let libs = exact_app_libraries()"
        };
        let budget_expr = if !task_entries.is_empty() {
            "exactBackgroundBudgetMs(for: context, tasks: exactDeclaredBackgroundTasks)"
        } else {
            "30_000"
        };
        let call_expr = crate::build::emit_library_background_run_call(
            library_http,
            library_sockets,
            "p, pLen, libs, n, nLen, a, aLen, budgetMs, cancel.pointer, folders, nil, 0",
            "ctx, write",
        );
        format!(
            "  let compiledHandlers: Set<String> = [{names}]\n\
             \x20 if compiledHandlers.contains(handlerName) {{\n\
             {load_libs}\n\
             \x20   let cancel = ExactBgCancel()\n\
             \x20   defer {{ cancel.close() }}\n\
             \x20   return exactRunCompiledBackgroundHandler(\n\
             \x20     handlerName,\n\
             \x20     context: context,\n\
             \x20     args: args,\n\
             \x20     plan: plan,\n\
             \x20     timeoutMs: {budget_expr},\n\
             \x20     onCancel: {{ cancel.trigger() }}\n\
             \x20   ) {{ p, pLen, n, nLen, a, aLen, budgetMs, ctx, write in\n\
             {call_expr}\n\
             \x20   }}\n\
             \x20 }}\n"
        )
    } else {
        String::new()
    };
    let script_tail = if has_script {
        format!(
            "  guard let ibcURL = Bundle.main.url(forResource: \"app\", withExtension: \"ibc\"),\n\
             \x20   let ibc = try? Data(contentsOf: ibcURL)\n\
             \x20 else {{ return .retry }}\n\
             {body}"
        )
    } else {
        "  return .retry\n".to_owned()
    };
    let load_plan = match delivery_plan {
        Some("hello.plan") => {
            "  guard let plan = DeliveryHost.activePlan() ?? (try? loadBundledPlan()) else { return .retry }\n"
                .to_owned()
        }
        Some(plan_name) => format!(
            "  guard let plan = DeliveryHost.activePlan(name: {plan_name:?}) ?? (try? loadBundledPlan()) else {{ return .retry }}\n"
        ),
        None => "  guard let plan = try? loadBundledPlan() else { return .retry }\n".to_owned(),
    };
    let _ = write!(
        out,
        "import BackgroundTasks\n\
         import ExactBackgroundAdapter\n\
         {table}\
         private func exactInvokeBundledBackgroundHandler(\n\
         {params}\
         ) -> ExactBackgroundHandlerOutcome {{\n\
         {load_plan}\
         {compiled_dispatch}\
         {script_tail}\
         }}\n\
         {bg_op_bridge}"
    );
    if !start.is_empty() {
        let _ = write!(
            out,
            "extension AppDelegate {{\n\
             \x20 func application(\n\
             \x20   _ application: UIApplication,\n\
             \x20   didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]? = nil\n\
             \x20 ) -> Bool {{\n\
             {start}\
             \x20   return true\n\
             \x20 }}\n\
             }}\n"
        );
    }
    return_if!(presses.is_empty());
    let rows: String = presses
        .iter()
        .map(|(kind, source)| format!("{kind:?}: {source:?}, "))
        .collect();
    let _ = write!(
        out,
        "let exactActivityPresses: [String: String] = [{rows}]\n\
         func exactRunActivityPress(\n\
         \x20 _ source: String, _ context: ExactBackgroundWakeContext, _ args: Data\n\
         ) -> ExactBackgroundHandlerOutcome {{\n\
         \x20 exactInvokeBundledBackgroundHandler(source, context, args)\n\
         }}\n"
    );
}

#[cfg(test)]
#[path = "background_tests.rs"]
mod tests;
