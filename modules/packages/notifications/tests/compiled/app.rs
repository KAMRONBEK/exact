use exact_app::Error;
use exact_packages::notifications::{schedule_local, ReminderAction, ScheduleLocalOptions};

#[derive(Default)]
struct App;

exact_app::export!(App: postReminder);

impl App {
    async fn post_reminder(&self) -> Result<String, Error> {
        let scheduled = schedule_local(ScheduleLocalOptions {
            id: "visitor".into(),
            title: "Visitor".into(),
            tap_url: Some("/".into()),
            daily: Some("08:30".into()),
            actions: Some(vec![ReminderAction {
                action: "open".into(),
                title: "Open".into(),
                ..Default::default()
            }]),
            request_permission: Some(true),
            ..Default::default()
        })
        .await;
        Ok(match scheduled {
            Ok(()) => "Scheduled".into(),
            Err(error) => error.code.to_string(),
        })
    }
}
