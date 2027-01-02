use super::{tests::private_session, *};
use crate::answer::{Mail, Mailbox};
use exact_module_schema::local;
use gtk4::prelude::*;
use gtk4::{
    gio,
    glib::{self, Variant},
};
use std::{collections::BTreeSet, fs, sync::mpsc};

const LIMIT: std::time::Duration = std::time::Duration::from_secs(5);

#[test]
fn seeded_linux_portal_replaces_and_withdraws_only_its_session() {
    if !private_session() {
        return;
    }
    let context = glib::MainContext::new();
    context.block_on(async {
        let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).unwrap();
        let node = gio::DBusNodeInfo::for_xml(
            r#"<node><interface name="org.freedesktop.portal.Notification">
            <method name="AddNotification"><arg type="s"/><arg type="a{sv}"/></method>
            <method name="RemoveNotification"><arg type="s"/></method>
            </interface>
            <interface name="org.freedesktop.host.portal.Registry">
            <method name="Register"><arg type="s"/><arg type="a{sv}"/></method>
            </interface></node>"#,
        )
        .unwrap();
        let info = node
            .lookup_interface("org.freedesktop.portal.Notification")
            .unwrap();
        let _registry = bus
            .register_object(
                notifications::PATH,
                &node
                    .lookup_interface("org.freedesktop.host.portal.Registry")
                    .unwrap(),
            )
            .method_call(|_, _, _, _, _, _, reply| reply.return_value(None))
            .build()
            .unwrap();
        let (send, calls) = mpsc::channel();
        let delayed = std::cell::RefCell::new(None);
        let docked = send.clone();
        let _dock = bus.subscribe_to_signal(
            None,
            Some("com.canonical.Unity.LauncherEntry"),
            Some("Update"),
            None,
            None,
            gio::DBusSignalFlags::NONE,
            move |signal| {
                let sent = (signal.signal_name.to_owned(), signal.parameters.clone());
                docked.send(sent).unwrap();
            },
        );
        let _registration = bus
            .register_object("/org/freedesktop/portal/desktop", &info)
            .method_call(move |_, _, _, _, method, args, reply| {
                if args.child_value(0).str().unwrap().ends_with(".denied") {
                    reply.return_dbus_error("org.freedesktop.portal.Error.NotAllowed", "Denied");
                    return;
                }
                let slow = args.child_value(0).str().unwrap().ends_with(".slow");
                send.send((method.to_owned(), args)).unwrap();
                if slow && method == "AddNotification" {
                    // Hold the answer until the client has timed out and withdrawn the post.
                    delayed.replace(Some(reply));
                } else {
                    reply.return_value(None);
                    if slow {
                        delayed.take().unwrap().return_value(None);
                    }
                }
            })
            .build()
            .unwrap();
        gio::spawn_blocking(move || exercise(bus, calls))
            .await
            .unwrap();
    });
}

fn open(path: &str) -> notifications::Tap {
    notifications::Tap::Open(path.into())
}

fn queue(
    services: &mut Services,
    key: u64,
    id: &str,
    title: &str,
    body: Option<&str>,
) -> impl FnOnce() -> Result<(), String> {
    submit(services, key, id, title, body, None)
}

fn submit(
    services: &mut Services,
    key: u64,
    id: &str,
    title: &str,
    body: Option<&str>,
    url: Option<&str>,
) -> impl FnOnce() -> Result<(), String> {
    let some = |text| Value::some(Value::str(text));
    let mut args = vec![("id", Value::str(id)), ("title", Value::str(title))];
    args.extend(body.map(|text| ("body", some(text))));
    args.extend(url.map(|text| ("tapUrl", some(text))));
    call(services, key, "scheduleLocal", &args)
}

fn cancel(services: &mut Services, key: u64, id: &str) -> impl FnOnce() -> Result<(), String> {
    call(services, key, "cancelLocal", &[("id", Value::str(id))])
}

fn call(
    services: &mut Services,
    key: u64,
    operation: &str,
    args: &[(&str, Value)],
) -> impl FnOnce() -> Result<(), String> {
    let answer = ask(services, key, operation, args);
    move || answer().map(|_| ())
}

fn ask(
    services: &mut Services,
    key: u64,
    operation: &str,
    args: &[(&str, Value)],
) -> impl FnOnce() -> Result<Value, String> {
    start(services, key, operation, args, false)
}

/// As [`ask`], in the action of a person's press.
fn press(
    services: &mut Services,
    key: u64,
    operation: &str,
    args: &[(&str, Value)],
) -> impl FnOnce() -> Result<Value, String> {
    start(services, key, operation, args, true)
}

fn start(
    services: &mut Services,
    key: u64,
    operation: &str,
    args: &[(&str, Value)],
    activated: bool,
) -> impl FnOnce() -> Result<Value, String> {
    let mail = Arc::new(Mailbox::default());
    let (wake, ready) = mpsc::channel();
    mail.wake_with(Box::new(move || wake.send(()).unwrap()));
    let mut exports = services.gate.exports.iter();
    let (source, export) = exports.find(|(_, e)| e.operation == operation).unwrap();
    // An option that the caller leaves out is empty, as in a plan.
    let value = |name: &String| args.iter().find(|(given, _)| given == name);
    let fields = export.fields.iter().map(value);
    let fields = fields.map(|given| given.map_or(Value::Option(None), |(_, value)| value.clone()));
    let (source, args) = (source.clone(), Value::record(fields.collect()));
    let mut answer = Answer::to(key, mail.clone());
    answer.activated = activated;
    services.call(&source, &[args], answer);
    move || {
        ready.recv_timeout(LIMIT).unwrap();
        let [Mail::Called(k, result)]: [Mail; 1] = mail.take(true).try_into().ok().unwrap() else {
            panic!("expected a module reply")
        };
        assert_eq!(key, k);
        let bytes = result.map_err(|e| {
            let denied = e.message.starts_with("PermissionDenied");
            assert_eq!(e.failure_code() == "PermissionDenied", denied, "{e:?}");
            e.message
        })?;
        Ok(Value::from_bytes(&bytes).unwrap())
    }
}

/// Posts the reminder `Late` as the package's worker does, without a call.
struct Late(Box<dyn Service>);

impl Service for Late {
    fn invoke(&mut self, ctx: &Context, operation: &str, args: &Fields) -> Result<Json, String> {
        let late = args.get("title").is_some_and(|title| title == "Late");
        let standing = Context::standing(ctx.folders.clone(), false);
        let ctx = if late { &standing } else { ctx };
        self.0.invoke(ctx, operation, args)
    }
}

struct Refusing;

impl Service for Refusing {
    fn invoke(&mut self, _: &Context, _: &str, _: &Fields) -> Result<Json, String> {
        Err("Unavailable: no bus".into())
    }
}

fn exercise(bus: gio::DBusConnection, calls: mpsc::Receiver<(String, Variant)>) {
    let dir = tempfile::tempdir().unwrap();
    let root = &dir.path().join("org.example.notes");
    fs::create_dir(root).unwrap();
    let entry = root.join("app.contract");
    let package = exact_pkg_notifications::PACKAGE_ID;
    let manifest = serde_json::json!({
        "app":{"id":"org.example.notes","name":"Notes"},
        "packages":[package], "grants":["notifications.deliver"]
    });
    fs::write(root.join("app.json"), manifest.to_string()).unwrap();
    let source = format!(
        r#"use scheduleLocal as post, cancelLocal as dismiss, setAppBadge, clearAppBadge from "{package}"
routes nav:
  home "/":
    note "/notes/:id"
component App:
  action cancel:
    dismiss(id="one")
  action count:
    setAppBadge(count=2)
    setAppBadge(count=12)
  action uncount:
    clearAppBadge()
  action route:
    post(id="one", title="Review", tapUrl=path("note", "42"))
  action remind:
    post(id="one", title="Stale")
    post(id="one", title="First")
  action replace:
    post(id="one", title="Second", body="<plain> & café", requestPermission=true)
  view:
    column:
      button "Remind" press=remind testId="post"
      button "Open" press=route testId="route"
      button "Count" press=count testId="count"
      button "Clear" press=uncount testId="uncount"
      button "Cancel" press=cancel testId="cancel"
      button "Replace" press=replace testId="replace"
"#
    );
    let compile = |source: &str| {
        fs::write(&entry, source).unwrap();
        match contract::compile_path_ported_for_target(&entry, "linux").unwrap() {
            contract::PortCompiled::Ordinary(plan, _) => plan,
            _ => panic!(),
        }
    };
    let plan = compile(&source);
    let binding = |source: &[u8]| {
        local::linux_providers(root, &plan, source, |_| {
            Some(exact_pkg_notifications::schema())
        })
        .unwrap()
    };
    let (release, schema) = binding(include_bytes!("notifications.rs"));
    assert!(release.check(&binding(b"changed provider").0).is_err());
    let [schema] = schema.try_into().unwrap();
    let capabilities = release.linux_capabilities(&[&schema]).unwrap();
    let mut changed = release.clone();
    changed.grants.clear();
    assert!(changed.linux_capabilities(&[&schema]).is_err());
    let app = exact_linux_api::providers::describe(root, &plan, false, [0; 32]).unwrap();
    let guarded = compile(&source.replace("    column:\n", "    column beforeunload=cancel:\n"));
    let refusal = exact_linux_api::providers::describe(root, &guarded, false, [0; 32]).unwrap_err();
    assert!(refusal.contains("`beforeunload`"), "{refusal}");
    let data = exact_linux_api::encode(&app, &plan).unwrap();
    use sha2::{Digest, Sha256};
    let (_, plan) =
        exact_linux_api::providers::decode(&data, Sha256::digest(&data).into()).unwrap();
    let bytes = serde_json::to_vec(&schema).unwrap();
    let serve = |plan: &Plan, package| {
        let grants = SessionGrants {
            capabilities: capabilities.clone(),
            ..Default::default()
        };
        Services::start(plan, vec![package], grants, Some(root), Target::Linux).unwrap()
    };
    let services = |package| serve(&plan, package);
    let failure = || {
        Package::with_reminders(&bytes, |package| {
            let mut session = services(package);
            let result = queue(&mut session, 1, "denied", "Denied", None);
            session.flush_reminders();
            result()
        })
        .unwrap_err()
    };
    assert!(failure().starts_with("Unavailable"));
    let name = bus
        .call_sync(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "RequestName",
            Some(&("org.freedesktop.portal.Desktop", 4u32).to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            5000,
            gio::Cancellable::NONE,
        )
        .unwrap();
    assert_eq!(name.get::<(u32,)>(), Some((1,)));
    assert!(failure().starts_with("PermissionDenied"));

    let next = |method: &str| {
        let (actual, args) = calls.recv_timeout(LIMIT).unwrap();
        assert_eq!(actual, method);
        args
    };
    let added = |title: &str, body: Option<&str>| {
        let args = next("AddNotification");
        let (id, fields) = args.get::<(String, BTreeMap<String, Variant>)>().unwrap();
        assert_eq!(fields["title"].str(), Some(title));
        assert_eq!(fields.get("body").map(|v| v.str().unwrap()), body);
        assert!(!fields.contains_key("default-action"));
        id
    };
    let post = |package| {
        let links = exact_linux_api::providers::links(&plan);
        let mut host = crate::Host::<Services, ()>::boot_product(
            plan.clone(),
            "/",
            services(package),
            (),
            (480, 360),
            links,
        )
        .unwrap();
        host.frame().unwrap();
        host.press(host.find("post").unwrap()).unwrap();
        let id = added("First", None);
        host.press(host.find("replace").unwrap()).unwrap();
        assert_eq!(added("Second", Some("<plain> & café")), id);
        (host, id)
    };
    let removed = || next("RemoveNotification").get::<(String,)>().unwrap().0;
    Package::with_reminders(&bytes, |_| Ok(())).unwrap();
    // The last number of a turn reaches the dock and the status item. No reminder opens a path.
    let unrouted = compile(&source.replace(r#", tapUrl=path("note", "42")"#, ""));
    assert!(!local::routed_reminders(&unrouted));
    Package::with_reminders(&bytes, |package| {
        let mut services = serve(&unrouted, package);
        let mut counts = services.badges();
        let links = exact_linux_api::providers::links(&unrouted);
        let mut host = crate::Host::<Services, ()>::boot_product(
            unrouted.clone(),
            "/",
            services,
            (),
            (480, 360),
            links,
        )
        .unwrap();
        host.frame().unwrap();
        for (button, count) in [("count", 12i64), ("uncount", 0)] {
            host.press(host.find(button).unwrap()).unwrap();
            let args = next("Update");
            let (app, fields) = args.get::<(String, BTreeMap<String, Variant>)>().unwrap();
            assert_eq!(app, "application://org.example.notes.desktop");
            assert_eq!(fields["count"].get(), Some(count));
            assert_eq!(fields["count-visible"].get(), Some(count > 0));
            let shown = glib::MainContext::new().block_on(glib::future_with_timeout(
                LIMIT,
                futures_util::StreamExt::next(&mut counts),
            ));
            assert_eq!(shown.unwrap().map(i64::from), Some(count));
            assert!(counts.try_recv().is_err());
        }
        Ok(())
    })
    .unwrap();
    // A number that the call did not put on the icon does not reach the status item either.
    let refusing = Package::linked(&bytes, || Box::new(Refusing)).unwrap();
    let mut refused = serve(&unrouted, refusing);
    let mut counts = refused.badges();
    let result = call(
        &mut refused,
        1,
        "setAppBadge",
        &[("count", Value::Number(5.))],
    );
    refused.flush_reminders();
    assert_eq!(result().unwrap_err(), "Unavailable: no bus");
    let _cancelled = call(
        &mut refused,
        2,
        "setAppBadge",
        &[("count", Value::Number(6.))],
    );
    refused.cancel(2);
    refused.flush_reminders();
    let last = call(&mut refused, 3, "clearAppBadge", &[]);
    refused.flush_reminders();
    last().unwrap_err();
    assert!(counts.try_recv().is_err());
    Package::with_reminders(&bytes, |package| {
        let mut session = services(package);
        let pending = queue(&mut session, 6, "unposted", "Pending", None);
        let withdraw = cancel(&mut session, 7, "unposted");
        session.flush_reminders();
        pending()?;
        withdraw()?;
        assert!(calls.try_recv().is_err());
        let mut routed = |key| {
            let result = submit(
                &mut session,
                key,
                "one",
                "Review",
                None,
                Some("/notes/42#cards"),
            );
            session.flush_reminders();
            result().unwrap();
            let (posted, fields) = next("AddNotification")
                .get::<(String, BTreeMap<String, Variant>)>()
                .unwrap();
            assert_eq!(fields["default-action"].str(), Some("open-reminder"));
            (
                posted,
                fields["default-action-target"].str().unwrap().to_owned(),
            )
        };
        let (original, old) = routed(1);
        let (id, token) = routed(2);
        assert_eq!(original, id);
        let take = |token: &str, session: &str| notifications::consume(root, token, Some(session));
        assert_eq!(take(&old, &id), None);
        assert_eq!(take(&token, "other"), None);
        assert_eq!(take(&token, &id), Some(open("/notes/42#cards")));
        assert_eq!(take(&token, &id), None);
        assert_eq!(take("../other", &id), None);
        let (_, withdrawn) = routed(3);
        let done = cancel(&mut session, 4, "one");
        session.flush_reminders();
        done()?;
        assert_eq!(removed(), id);
        assert_eq!(take(&withdrawn, &id), None);
        let repeat = cancel(&mut session, 5, "one");
        session.flush_reminders();
        repeat()?;
        for bad in [
            "https://example.org",
            "//example.org",
            "/missing",
            "#/notes/42",
        ] {
            let args = Fields::from([("id".into(), "one".into()), ("tapUrl".into(), bad.into())]);
            assert!(
                reminders::validate(&args, Some(&plan), true, Target::Linux).is_err(),
                "{bad}"
            );
        }
        Ok(())
    })
    .unwrap();
    // Beside a handler, a reminder without a path carries what the handler receives.
    let hearing = compile(
        &source
            .replace(
                "scheduleLocal as post",
                "notificationclick, NotificationEvent, scheduleLocal as post",
            )
            .replace(
                "component App:\n",
                "component App:\n  action hear(e: NotificationEvent):\n    dismiss(id=e.id)\n",
            )
            .replace("    column:\n", "    column notificationclick=hear:\n"),
    );
    Package::with_reminders(&bytes, |package| {
        let mut session = serve(&hearing, package);
        for (key, body, url) in [
            (1, None, None),
            (2, Some("Door"), None),
            (3, None, Some("/notes/42")),
        ] {
            let result = submit(&mut session, key, "gate", "Visitor", body, url);
            session.flush_reminders();
            result()?;
            let (id, fields) = next("AddNotification")
                .get::<(String, BTreeMap<String, Variant>)>()
                .unwrap();
            assert_eq!(fields["default-action"].str(), Some("open-reminder"));
            let token = fields["default-action-target"].str().unwrap();
            let run = || {
                notifications::Tap::Run(serde_json::json!({
                    "id": "gate", "title": "Visitor", "body": body.unwrap_or_default(),
                    "action": "", "reply": "", "data": "{}",
                }))
            };
            let take = || notifications::consume(root, token, Some(&id));
            assert_eq!(take(), Some(url.map_or_else(run, open)));
            assert_eq!(take(), None);
        }
        Ok(())
    })
    .unwrap();
    assert!(removed().ends_with(".gate"));
    let mut first = String::new();
    Package::with_reminders(&bytes, |package| {
        let (_host, id) = post(package);
        first = id;
        Package::with_reminders(&bytes, |package| {
            let (mut host, second) = post(package);
            assert_ne!(first, second);
            host.press(host.find("cancel").unwrap()).unwrap();
            assert_eq!(removed(), second);
            Ok(())
        })?;
        Ok(())
    })
    .unwrap();
    assert_eq!(removed(), first);

    Package::with_reminders(&bytes, |package| {
        let open = package.open;
        let mut session = services(Package {
            open: Box::new(|| Box::new(Late(open()))),
            ..package
        });
        for key in 0..129 {
            let result = queue(&mut session, key, &key.to_string(), "New", None);
            session.flush_reminders();
            if key < 128 {
                result()?;
            } else {
                assert!(result().unwrap_err().contains("Reuse"));
            }
        }
        let reused = queue(&mut session, 129, "0", "Replaced", None);
        session.flush_reminders();
        reused()?;
        let done = cancel(&mut session, 130, "0");
        session.flush_reminders();
        done()?;
        let fresh = queue(&mut session, 131, "128", "Fresh", None);
        session.flush_reminders();
        fresh()?;
        let late = queue(&mut session, 132, "129", "Late", None);
        session.flush_reminders();
        late()
    })
    .unwrap();
    let mut ids = (0..128).map(|_| added("New", None)).collect::<Vec<_>>();
    let oldest = ids[1].clone();
    let mut ids = ids.drain(..).collect::<BTreeSet<_>>();
    assert_eq!(ids.len(), 128);
    let replaced = added("Replaced", None);
    assert_eq!(removed(), replaced);
    assert!(ids.remove(&replaced));
    assert!(ids.insert(added("Fresh", None)));
    // A reminder that comes at its time takes the place of the oldest.
    assert_eq!(removed(), oldest);
    assert!(ids.remove(&oldest));
    assert!(ids.insert(added("Late", None)));
    for _ in 0..128 {
        assert!(ids.remove(&removed()));
    }

    Package::with_reminders(&bytes, |package| {
        let mut session = services(package);
        let good = queue(&mut session, 1, "one", "Good", None);
        let bad = queue(&mut session, 2, "one", "Bad\0", None);
        let body = queue(&mut session, 3, "body", "Bad body", Some("x\0"));
        let blank = queue(&mut session, 4, " ", "Blank", None);
        let distinct = queue(&mut session, 5, " one ", "Other", None);
        session.flush_reminders();
        good()?;
        assert!(bad().is_err() && body().is_err() && blank().is_err());
        distinct()
    })
    .unwrap();
    let good = added("Good", None);
    let distinct = added("Other", None);
    assert_ne!(good, distinct);
    assert_eq!(
        BTreeSet::from([removed(), removed()]),
        BTreeSet::from([good, distinct])
    );

    Package::with_reminders(&bytes, |package| {
        let mut session = services(package);
        let _slow = queue(&mut session, 1, "slow", "Slow", None);
        let _queued = queue(&mut session, 2, "later", "Later", None);
        session.flush_reminders();
        assert!(next("AddNotification")
            .child_value(0)
            .str()
            .unwrap()
            .ends_with(".slow"));
        Ok(())
    })
    .unwrap();
    assert!(removed().ends_with(".slow"));
    assert!(calls.try_recv().is_err());

    retained_tickets(root, || {
        Package::with_reminders(&bytes, |package| {
            let mut session = services(package);
            let posted = submit(&mut session, 1, "one", "Review", None, Some("/notes/42"));
            session.flush_reminders();
            posted()
        })
        .unwrap();
        next("AddNotification")
    });
}

fn retained_tickets(root: &Path, post: impl FnOnce() -> Variant) {
    let applications = glib::user_data_dir().join("applications");
    fs::create_dir_all(&applications).unwrap();
    fs::write(
        applications.join("org.example.notes.desktop"),
        format!(
            "[Desktop Entry]\nType=Application\nName=Notes\nExec={}\nDBusActivatable=true\n",
            std::env::current_exe().unwrap().display()
        ),
    )
    .unwrap();
    let folder = notifications::tickets(root);
    let seed = |age| {
        let file = folder.join(glib::uuid_string_random().as_str());
        fs::write(&file, br#"["old","/notes/1"]"#).unwrap();
        fs::File::open(&file)
            .unwrap()
            .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(age))
            .unwrap();
        file
    };
    let expired = seed(8 * 86400);
    let live = seed(7200);
    let portable = live.with_extension("live");
    fs::rename(&live, &portable).unwrap();
    notifications::prune(&folder, true);
    assert!(!expired.exists());
    let oldest = seed(3600);
    for _ in 1..128 {
        seed(60);
    }
    let (_, fields) = post().get::<(String, BTreeMap<String, Variant>)>().unwrap();
    assert_eq!(fields["default-action"].str(), Some("app.open-reminder"));
    let token = fields["default-action-target"].str().unwrap();
    let active = live.file_name().unwrap().to_str().unwrap();
    assert_eq!(
        notifications::consume(root, active, Some("old")),
        Some(open("/notes/1"))
    );
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 128);
    assert!(!oldest.exists());
    assert_eq!(
        notifications::consume(root, token, None),
        Some(open("/notes/42"))
    );
    let stale = seed(8 * 86400);
    let token = stale.file_name().unwrap().to_str().unwrap();
    assert_eq!(notifications::consume(root, token, None), None);
    assert!(!stale.exists());
}

#[test]
fn seeded_linux_reminder_cleanup_reports_a_stalled_owner() {
    let bytes = serde_json::to_vec(&exact_pkg_notifications::schema()).unwrap();
    let mut held = None;
    let err = Package::with_reminders(&bytes, |package| {
        held = Some(package);
        Ok(())
    })
    .unwrap_err();
    assert!(err.contains("Timed out withdrawing"));
}

/// One application's switches in GNOME Settings, as `gsettings-desktop-schemas` declares them.
const GNOME: &str = r#"<schemalist>
<schema id="org.gnome.desktop.notifications.application">
<key name="enable" type="b"><default>true</default></key>
</schema></schemalist>"#;

#[test]
fn seeded_linux_permission_follows_the_portal_the_server_and_gnome_settings() {
    if !private_session() {
        return;
    }
    let schemas = tempfile::tempdir().unwrap();
    fs::write(schemas.path().join("notifications.gschema.xml"), GNOME).unwrap();
    let mut compiler = std::process::Command::new("glib-compile-schemas");
    assert!(compiler.arg(schemas.path()).status().unwrap().success());
    // This process runs one test, and nothing has read a setting yet.
    std::env::set_var("GSETTINGS_SCHEMA_DIR", schemas.path());
    std::env::set_var("GSETTINGS_BACKEND", "memory");

    let dir = tempfile::tempdir().unwrap();
    let root = &dir.path().join("org.example-.my--notes-");
    fs::create_dir(root).unwrap();
    let applications = glib::user_data_dir().join("applications");
    fs::create_dir_all(&applications).unwrap();
    let exe = std::env::current_exe().unwrap();
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName=Notes\nExec={}\n",
        exe.display()
    );
    let desktop = applications.join("org.example-.my--notes-.desktop");
    fs::write(&desktop, &entry).unwrap();
    let package = exact_pkg_notifications::PACKAGE_ID;
    let manifest = serde_json::json!({
        "app":{"id":"org.example-.my--notes-","name":"Notes"},
        "packages":[package], "grants":["notifications.deliver"]
    });
    fs::write(root.join("app.json"), manifest.to_string()).unwrap();
    let source = format!(
        r#"use notificationStatus, NotificationStatus, requestNotificationPermission from "{package}"
component App:
  resource permission = notificationStatus() as shape NotificationStatus
  mutation answer as shape NotificationStatus
  action ask:
    send answer = requestNotificationPermission()
  view:
    button permission.state press=ask
"#
    );
    let app = root.join("app.contract");
    fs::write(&app, source).unwrap();
    let compiled = contract::compile_path_ported_for_target(&app, "linux").unwrap();
    let contract::PortCompiled::Ordinary(plan, _) = compiled else {
        panic!("the app has no collection")
    };
    exact_linux_api::providers::describe(root, &plan, false, [0; 32]).unwrap();
    let schema = |_: &str| Some(exact_pkg_notifications::schema());
    let (release, schemas) = local::linux_providers(root, &plan, b"", schema).unwrap();
    let [schema] = schemas.try_into().unwrap();
    let grants = SessionGrants {
        capabilities: release.linux_capabilities(&[&schema]).unwrap(),
        ..Default::default()
    };
    let bytes = serde_json::to_vec(&schema).unwrap();
    let read = move |step: &'static str| {
        let (plan, grants, root) = (plan.clone(), grants.clone(), root.clone());
        let bytes = bytes.clone();
        gio::spawn_blocking(move || {
            Package::with_reminders(&bytes, |package| {
                let packages = vec![package.with_permission(allowed)];
                let services = Services::start(&plan, packages, grants, Some(&root), Target::Linux);
                let mut services = services.unwrap();
                let request = local::REQUEST_PERMISSION;
                let early = ask(&mut services, 1, request, &[]);
                let refusal = early().unwrap_err();
                assert!(refusal.contains("UserActivation"), "{step}: {refusal}");
                services.foreground.set(true);
                let answer = ask(&mut services, 2, local::STATUS, &[]);
                let requested = press(&mut services, 3, request, &[]);
                services.flush_reminders();
                let answer = answer()?;
                assert_eq!(requested()?, answer, "{step}");
                let Value::Record(fields) = answer else {
                    panic!("{step}: no record")
                };
                let mut fields = fields.iter();
                // The fields are in the order of the shape: `available`, then `state`.
                assert_eq!(fields.next(), Some(&Value::Bool(step != "missing")));
                let state = fields.next().and_then(Value::as_str).unwrap();
                let expected = if step == "granted" { step } else { "denied" };
                assert_eq!(state, expected, "{step}");
                Ok(())
            })
            .unwrap()
        })
    };

    let context = glib::MainContext::new();
    context.block_on(async {
        let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).unwrap();
        let own = |name: &str| {
            let service = "org.freedesktop.DBus";
            let args = (name, 4u32).to_variant();
            let (none, flags) = (gio::Cancellable::NONE, gio::DBusCallFlags::NONE);
            bus.call_sync(
                Some(service),
                "/org/freedesktop/DBus",
                service,
                "RequestName",
                Some(&args),
                None,
                flags,
                5000,
                none,
            )
            .unwrap()
        };
        let node = gio::DBusNodeInfo::for_xml(
            r#"<node><interface name="org.freedesktop.portal.Notification">
            <property name="version" type="u" access="read"/>
            </interface>
            <interface name="org.freedesktop.Notifications">
            <method name="GetServerInformation"><arg type="s" direction="out"/><arg type="s" direction="out"/><arg type="s" direction="out"/><arg type="s" direction="out"/></method>
            </interface></node>"#,
        )
        .unwrap();
        let interface = |name| node.lookup_interface(name).unwrap();
        let named = std::rc::Rc::new(std::cell::Cell::new("dunst"));
        let name = named.clone();
        let server = "org.freedesktop.Notifications";
        let _server = bus
            .register_object("/org/freedesktop/Notifications", &interface(server))
            .method_call(move |_, _, _, _, _, _, reply| {
                let about = (name.get(), "example", "1", "1.2").to_variant();
                reply.return_value(Some(&about));
            })
            .build()
            .unwrap();
        let _portal = bus
            .register_object(notifications::PATH, &interface(notifications::INTERFACE))
            .property(|_, _, _, _, _| 2u32.to_variant())
            .build()
            .unwrap();

        read("missing").await.unwrap();
        own(notifications::DESKTOP);
        // The portal takes a post that no server shows.
        read("missing").await.unwrap();
        own(server);
        read("granted").await.unwrap();

        let settings = gio::Settings::with_path(
            "org.gnome.desktop.notifications.application",
            "/org/gnome/desktop/notifications/application/org-example-my-notes-/",
        );
        settings.set_boolean("enable", false).unwrap();
        // Another desktop does not follow the settings of GNOME.
        read("granted").await.unwrap();
        named.set("gnome-shell");
        read("denied").await.unwrap();
        settings.set_boolean("enable", true).unwrap();
        read("granted").await.unwrap();
        // GNOME attributes the posts of a program without a desktop file to no app.
        settings.set_boolean("enable", false).unwrap();
        fs::write(&desktop, entry.replace(exe.to_str().unwrap(), "/bin/sh")).unwrap();
        read("granted").await.unwrap();
    });
}
