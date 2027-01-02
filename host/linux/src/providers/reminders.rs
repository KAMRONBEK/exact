//! What each host checks of a local reminder before it goes to the system.
use super::*;
use exact_module_schema::local;

pub(super) struct Delivery {
    target: Target,
    destinations: Option<Box<Plan>>,
    buttons: Option<Shape>,
    pub clicks: bool,
    /// Some reminders have a time.
    timed: bool,
    /// The windows of the app, which share its reminders.
    #[cfg(feature = "reminder-clicks")]
    pub windows: std::sync::OnceLock<Windows>,
}

impl Delivery {
    pub fn link(plan: &Plan, target: Target) -> Result<Option<Box<Self>>, String> {
        let mut calls = plan
            .modules
            .iter()
            .filter(|m| provider_interface(plan.str(m.package)) == NOTIFICATIONS)
            .peekable();
        if calls.peek().is_none() {
            return Ok(None);
        }
        // A list of buttons has nested records. The top-level names alone cannot decode it.
        let buttons = if local::reminder_may_use(plan, local::REMINDER_ACTIONS) {
            let param = calls
                .find(|m| plan.str(m.declared) == local::SCHEDULE)
                .and_then(|m| plan.source(m.source).params.iter().next())
                .ok_or("Missing reminder options")?;
            Some(Shape::from_plan(
                plan,
                plan.source_params[param.0 as usize].ty,
            )?)
        } else {
            None
        };
        Ok(Some(Box::new(Self {
            target,
            destinations: local::routed_reminders(plan).then(|| Box::new(plan.clone())),
            clicks: local::notification_clicks(plan),
            timed: local::timed_reminders(plan),
            buttons,
            #[cfg(feature = "reminder-clicks")]
            windows: Default::default(),
        })))
    }

    pub fn arguments(&self, export: &Export, args: &[Value]) -> Result<Fields, String> {
        let fields = match (&self.buttons, export.operation.as_str(), args) {
            (Some(shape), local::SCHEDULE, [options]) => {
                let Json::Object(fields) = exact_js_value::to_json(options, shape)? else {
                    return Err("Expected a record of reminder options".into());
                };
                fields.into_iter().collect()
            }
            _ => export.arguments(args)?,
        };
        validate(
            &fields,
            self.destinations.as_deref(),
            self.clicks,
            self.target,
        )?;
        Ok(fields)
    }
}

fn asks_permission(operation: &str) -> bool {
    matches!(operation, local::STATUS | local::REQUEST_PERMISSION)
}

/// The portal can acknowledge a post before the desktop assigns it an id. Send only
/// the last valid call per id in a turn. The badge calls share the absent id. A question
/// about permission needs its own answer and replaces nothing.
pub(super) fn queue(jobs: &mut Vec<Job>, job: Job) {
    if !asks_permission(&job.operation) {
        for prior in &mut *jobs {
            if !asks_permission(&prior.operation)
                && prior.arguments.get("id") == job.arguments.get("id")
            {
                prior.superseded = true;
            }
        }
    }
    jobs.push(job);
}

impl Gate {
    /// Where a click goes on a reminder that `window` posts.
    #[cfg(feature = "reminder-clicks")]
    pub fn opener(&self, window: Window) -> Opener {
        Opener {
            window,
            windows: (self.reminders.as_ref()).and_then(|d| d.windows.get().cloned()),
        }
    }

    /// Open the package now if it has reminders to show without a call.
    pub fn begin(&self, #[cfg(feature = "reminder-clicks")] opener: Opener) {
        #[cfg(feature = "reminder-clicks")]
        let opener = self.opener(opener.window);
        #[cfg(feature = "reminder-clicks")]
        if let Some(windows) = &opener.windows {
            join(windows, &opener.window);
        }
        let Some(delivery) = self.reminders.as_ref().filter(|d| d.timed) else {
            return;
        };
        let mut exports = self.exports.values();
        let Some(export) = exports.find(|e| e.package == NOTIFICATIONS) else {
            return;
        };
        let context = Context::standing(
            export.folders.clone(),
            delivery.clicks,
            #[cfg(feature = "reminder-clicks")]
            Some(opener),
        );
        let mut workers = self.workers.lock().unwrap();
        let worker = workers.get_mut(NOTIFICATIONS).unwrap();
        worker.standing = Some(context);
        if let Err(e) = worker.sender(self.shared.clone()) {
            eprintln!("Reminders with a time cannot show. {e}");
        }
    }
}

/// The next call. Until it comes, `tick` does what is due.
pub(super) fn next(
    calls: &mpsc::Receiver<Job>,
    standing: Option<&Context>,
    retired: &AtomicBool,
    mut tick: impl FnMut(&Context) -> Option<std::time::Duration>,
) -> Option<Job> {
    let context = standing.filter(|_| !retired.load(Ordering::Acquire));
    let Some(context) = context else {
        return calls.recv().ok();
    };
    loop {
        let wait = catch_unwind(AssertUnwindSafe(|| tick(context))).unwrap_or_else(|_| {
            retired.store(true, Ordering::Release);
            None
        });
        let Some(wait) = wait else {
            return calls.recv().ok();
        };
        match calls.recv_timeout(wait) {
            Ok(job) => return Some(job),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return None,
        }
    }
}

/// Answers both permission calls with what `read` finds. These desktops have no prompt.
struct Permission<F> {
    read: F,
    reminders: Box<dyn Service>,
}

impl<F: Fn(&Context) -> Option<bool> + Send> Service for Permission<F> {
    fn invoke(&mut self, ctx: &Context, operation: &str, args: &Fields) -> Result<Json, String> {
        if !asks_permission(operation) {
            return self.reminders.invoke(ctx, operation, args);
        }
        let shows = (self.read)(ctx);
        let state = match shows {
            Some(true) => "granted",
            _ => "denied",
        };
        Ok(serde_json::json!({"available": shows.is_some(), "state": state}))
    }

    fn tick(&mut self, ctx: &Context) -> Option<std::time::Duration> {
        self.reminders.tick(ctx)
    }
}

impl Package {
    /// Only an app that asks for permission links this. `read` says whether the system shows
    /// the app's reminders, and `None` where nothing shows any.
    pub fn with_permission(self, read: impl Fn(&Context) -> Option<bool> + Send + 'static) -> Self {
        let open = self.open;
        Self {
            open: Box::new(move || {
                Box::new(Permission {
                    read,
                    reminders: open(),
                })
            }),
            ..self
        }
    }
}

impl Context {
    /// For what a package does without a call. The numbers of calls begin with 1.
    pub(super) fn standing(
        folders: Option<Arc<Folders>>,
        clicks: bool,
        #[cfg(feature = "reminder-clicks")] opener: Option<Opener>,
    ) -> Self {
        Self {
            call: CallContext {
                session_id: 1,
                generation: 1,
                owner: 0,
                request_id: 0,
                origin: CallOrigin::App,
                user_activation: false,
                foreground: false,
                parent_lease: None,
                presentation_id: None,
            },
            folders,
            cancelled: Arc::default(),
            output: None,
            owner: None,
            answers_later: AtomicBool::new(false),
            clicks,
            #[cfg(feature = "reminder-clicks")]
            opener,
        }
    }

    /// Whether a reminder comes at its time, with no call to refuse.
    #[cfg(feature = "notifications")]
    pub(super) fn on_time(&self) -> bool {
        self.call.request_id == 0
    }

    /// The event for a local reminder without a destination.
    pub fn reminder_event(&self, id: &str, title: &str, body: Option<&str>) -> Option<Json> {
        self.clicks.then(|| {
            serde_json::json!({
                "id": id, "title": title, "body": body.unwrap_or_default(),
                "action": "", "reply": "", "data": "{}",
            })
        })
    }
}

/// Run the root's `notificationclick` as an action of the person.
#[cfg(any(feature = "notifications", feature = "reminder-clicks"))]
pub(crate) fn run(
    event: &serde_json::Value,
    activate: impl FnOnce(
        &str,
        &str,
        &dyn Fn(&exact_plan::Plan, exact_plan::TypesId) -> Option<Value>,
    ) -> exact_engine_api::Verdict,
) {
    let decode = |plan: &exact_plan::Plan, ty| {
        let shape = exact_js_value::Shape::from_plan(plan, ty).ok()?;
        exact_js_value::from_json(event, &shape).ok()
    };
    let verdict = activate(NOTIFICATIONS, local::NOTIFICATION_CLICK, &decode);
    if verdict != exact_engine_api::Verdict::Accepted {
        eprintln!("Could not run notificationclick: {verdict:?}");
    }
}

pub(super) fn validate(
    args: &Fields,
    destinations: Option<&Plan>,
    clicks: bool,
    target: Target,
) -> Result<(), String> {
    if let Some(actions) = args.get("actions").and_then(Json::as_array) {
        if target == Target::Linux
            && actions
                .iter()
                .any(|action| action["placeholder"].is_string())
        {
            return Err("Linux reminder buttons cannot collect text. Omit placeholder.".into());
        }
        if !actions.is_empty() && !clicks && !args.get("tapUrl").is_some_and(Json::is_string) {
            return Err(
                "Give the reminder a tapUrl or bind notificationclick to handle its buttons."
                    .into(),
            );
        }
    }
    if let Some(path) = args.get("tapUrl").and_then(Json::as_str) {
        if !exact_linux_api::origin::reminder_path(path)
            || !destinations.is_some_and(|plan| crate::navigation::check_path(plan, path).is_ok())
        {
            return Err("Use a declared application path such as /notes/1 for tapUrl.".into());
        }
    }
    if args
        .get("id")
        .and_then(Json::as_str)
        .is_some_and(|id| id.trim().is_empty())
        || args
            .values()
            .filter_map(Json::as_str)
            .any(|s| s.contains('\0'))
    {
        return Err("Use a nonempty reminder id and text without null characters".into());
    }
    Ok(())
}

/// Brings the app back from a reminder that the system shows, also after its call has ended.
#[cfg(feature = "reminder-clicks")]
#[derive(Clone)]
pub struct Opener {
    pub(super) window: Window,
    /// The windows that a click can go to when this one has closed.
    pub(super) windows: Option<Windows>,
}

#[cfg(feature = "reminder-clicks")]
pub(super) type Window = std::sync::Weak<crate::answer::Mailbox>;

/// In the order in which they opened.
#[cfg(feature = "reminder-clicks")]
pub(super) type Windows = Arc<std::sync::Mutex<Vec<Window>>>;

#[cfg(feature = "reminder-clicks")]
pub(super) fn join(windows: &Windows, window: &Window) {
    let mut windows = windows.lock().unwrap();
    windows.retain(|window| window.strong_count() != 0);
    if !windows.iter().any(|known| known.ptr_eq(window)) {
        windows.push(window.clone());
    }
}

#[cfg(feature = "reminder-clicks")]
impl Opener {
    pub(crate) fn to(mailbox: &Arc<crate::answer::Mailbox>) -> Self {
        Self {
            window: Arc::downgrade(mailbox),
            windows: None,
        }
    }

    /// Whether the window is still open.
    pub fn live(&self) -> bool {
        self.window.strong_count() != 0
    }

    fn put(&self, mail: crate::answer::Mail) {
        let window = self.window.upgrade();
        let window = window.or_else(|| {
            let windows = self.windows.as_ref()?.lock().unwrap();
            windows.iter().find_map(std::sync::Weak::upgrade)
        });
        if let Some(window) = window {
            window.put(mail);
        }
    }

    /// Show the window, at `path` if the reminder has one.
    pub fn open(&self, path: Option<String>) {
        self.put(crate::answer::Mail::Reminder(path));
    }

    /// Deliver a button or a click on the body to this window's root.
    pub fn activate(&self, event: Json) {
        self.put(crate::answer::Mail::ReminderClick(Box::new(event)));
    }
}

#[test]
fn buttons_need_a_destination_and_cannot_prompt_for_text() {
    let mut args = Fields::from([(
        "actions".into(),
        serde_json::json!([{"action":"open","title":"Open"}]),
    )]);
    assert!(validate(&args, None, false, Target::Linux)
        .unwrap_err()
        .contains("notificationclick"));
    validate(&args, None, true, Target::Linux).unwrap();
    args.get_mut("actions").unwrap()[0]["placeholder"] = "Reply".into();
    assert!(validate(&args, None, true, Target::Linux)
        .unwrap_err()
        .contains("placeholder"));
}
