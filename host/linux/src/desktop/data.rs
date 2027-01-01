//! One application service, one engine and input queue per window (LLP 1231.000 D15).
use super::*;
use exact_plan::Plan;

fn launch<const MOTION: bool, const TRANSFER: bool>(
    window: api::DataWindow,
) -> Result<Option<(api::App, Plan, LaunchUrl, bool)>, String> {
    let provider = window.presenter(MOTION, TRANSFER);
    let Some((bundle, dev, entry)) = package_for::<MOTION>(provider)? else {
        return Ok(None);
    };
    let (app, plan) = bundle.decode(api::decode_for::<MOTION>)?;
    entry.admit(&plan)?;
    let Some(entry) = entry.first(&plan, dev)? else {
        return Ok(None);
    };
    if provider != app.provider(&plan) || (dev && !app.dev) {
        return Err("wrong Linux host or launch mode".into());
    }
    Ok(Some((app, plan, entry, dev)))
}

#[cfg(feature = "local")]
pub fn local<const MOTION: bool, const TRANSFER: bool>() -> Result<(), String> {
    use std::sync::{Arc, Mutex};
    let Some((app, plan, entry, dev)) = launch::<MOTION, TRANSFER>(api::DataWindow::Local)? else {
        return Ok(());
    };
    let store = Arc::new(Mutex::new(crate::local::Local::launch(&app)?));
    windows::sessions::<MOTION, _, _, _>(
        &app,
        vector::decode(&app)?,
        plan,
        entry,
        dev,
        move |options, _, _, _| {
            options.drain_on_close = true;
            let store = store.clone();
            move |_: &Plan, _: &mut api::Images| Ok(((), store))
        },
    )
}

#[cfg(feature = "local")]
impl Http for std::sync::Arc<std::sync::Mutex<crate::local::Local>> {
    fn fetch(&mut self, method: &str, url: &str, body: &[u8]) -> exact_engine_api::Reply {
        match self.lock() {
            Ok(mut store) => store.fetch(method, url, body),
            Err(_) => exact_engine_api::Reply::Failed {
                kind: exact_engine_api::FailureKind::Refused,
                message: "local store unavailable".into(),
            },
        }
    }
}

#[cfg(feature = "reads")]
pub fn reads<const MOTION: bool, const TRANSFER: bool>() -> Result<(), String> {
    let Some((app, plan, entry, dev)) = launch::<MOTION, TRANSFER>(api::DataWindow::Reads)? else {
        return Ok(());
    };
    read_windows::<MOTION, _, _>(&app, plan, entry, dev, |_| {
        |_: &Plan, _: &mut api::Images| Ok(())
    })
}

/// Opens windows that share one pool of reads. Each gets `calls` of its own.
#[cfg(feature = "reads")]
pub(super) fn read_windows<const MOTION: bool, C: crate::Calls + 'static, F>(
    app: &api::App,
    plan: Plan,
    entry: LaunchUrl,
    dev: bool,
    prepare: impl Fn(&mut Options) -> F,
) -> Result<(), String>
where
    F: FnOnce(&Plan, &mut api::Images) -> Result<C, String> + Send + 'static,
{
    let pool = super::reads(app)?;
    windows::sessions::<MOTION, _, _, _>(
        app,
        vector::decode(app)?,
        plan,
        entry,
        dev,
        move |options, _, _, _| {
            options.drain_on_close = C::durable();
            let (pool, open) = (pool.window(), prepare(options));
            move |plan: &Plan, images: &mut api::Images| Ok((open(plan, images)?, pool))
        },
    )
}

#[cfg(feature = "sends")]
pub fn sends<const MOTION: bool, const TRANSFER: bool>() -> Result<(), String> {
    let Some((app, plan, entry, dev)) = launch::<MOTION, TRANSFER>(api::DataWindow::Sends)? else {
        return Ok(());
    };
    send_windows::<MOTION, _, _>(&app, plan, entry, dev, |_| {
        |_: &Plan, _: &mut api::Images| Ok(())
    })
}

/// Opens windows that share one store of submissions. Each gets `calls` of its own.
#[cfg(feature = "sends")]
pub(super) fn send_windows<const MOTION: bool, C: crate::Calls + 'static, F>(
    app: &api::App,
    plan: Plan,
    entry: LaunchUrl,
    dev: bool,
    prepare: impl Fn(&mut Options) -> F,
) -> Result<(), String>
where
    F: FnOnce(&Plan, &mut api::Images) -> Result<C, String> + Send + 'static,
{
    let path = data_dir(app)?.join("submissions");
    let service = crate::sends::Service::open(&path, &plan, super::reads(app)?)?;
    windows::sessions::<MOTION, _, _, _>(
        app,
        vector::decode(app)?,
        plan,
        entry,
        dev,
        move |options, id, input, closing| {
            let (sender, notices) = unbounded();
            options.drain_on_close = true;
            options.notices = Some(notices);
            let (service, open) = (service.clone(), prepare(options));
            move |plan: &Plan, images: &mut api::Images| {
                let notify = move |notice| {
                    let _ = sender.unbounded_send(notice);
                };
                let window = service.window(id, notify, closing, move || {
                    let _ = input.send(Action::Wake);
                })?;
                Ok((open(plan, images)?, window))
            }
        },
    )
}
