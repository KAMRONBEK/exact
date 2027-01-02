//! Refuse a reminder that a host would refuse when the call runs.

use crate::{modules::calls, CompileError, Manifest};
use contract_syntax::{Expr, File, Span, TemplatePart};
use exact_module_schema::local::{self, provider_interface, NOTIFICATIONS};
use std::collections::HashSet;

/// Plain providers read ten fields. Keep the full declaration for checking
/// explicit `none` and `[]`, but omit the unused field from the wire record.
pub(super) fn plain_providers(file: &mut File) -> HashSet<String> {
    let schedules = |m: &contract_syntax::ModuleDecl| {
        provider_interface(&m.package) == NOTIFICATIONS && m.declared == local::SCHEDULE
    };
    // A code import can supply any option at run time. Keep its complete wire
    // record even when a Contract call in the same plan uses no buttons.
    for m in file
        .modules
        .iter_mut()
        .filter(|m| schedules(m) && m.imported)
    {
        let mut sub: serde_json::Value =
            serde_json::from_str(&m.substitute).expect("package declaration");
        sub["dynamicOptions"] = true.into();
        m.substitute = sub.to_string();
    }
    if file.modules.iter().any(|m| {
        schedules(m) && (m.imported || local::passes(&m.substitute, local::REMINDER_ACTIONS))
    }) {
        return HashSet::new();
    }
    let mut plain = HashSet::new();
    for m in file.modules.iter_mut().filter(|m| schedules(m)) {
        m.options.retain(|f| f.name != local::REMINDER_ACTIONS);
        m.substitute = local::without_options(&m.substitute, &[local::REMINDER_ACTIONS]);
        plain.insert(m.name.clone());
    }
    plain
}

/// The channel that a reminder without `channelId` posts on.
const DEFAULT: &str = "default";

pub(super) fn check_manifest(file: &File, manifest: &Manifest) -> Result<(), Vec<CompileError>> {
    let mut errors = Vec::new();
    calls(file, &mut |name, args, _| {
        let reminds = file
            .modules
            .iter()
            .any(|m| m.name == name && provider_interface(&m.package) == NOTIFICATIONS);
        // The compiler has made one record of the call's options.
        let [Expr::Call(_, options, _)] = args else {
            return;
        };
        if !reminds {
            return;
        }
        let mut refuse = |id: &str, span, message| {
            errors.push(CompileError {
                pass: "bake",
                id: id.into(),
                message,
                span,
                file: None,
                related: Box::new([]),
            });
        };
        if let (Some(summary), None) = (written(options, "groupSummary"), written(options, "group"))
        {
            refuse(
                "contract-module-argument",
                summary.span(),
                "Pass `group` with `groupSummary`: a summary stands for the reminders of its group."
                    .into(),
            );
        }
        if let Some(actions) = written(options, "actions").filter(|value| !no_buttons(value)) {
            check_actions(actions, &mut refuse);
            if ["at", "daily", "tapUrl"]
                .iter()
                .any(|key| written(options, key).is_some())
            {
                refuse(
                    "contract-module-argument",
                    actions.span(),
                    "Omit at, daily and tapUrl for an immediate reminder with actions.".into(),
                );
            }
        }
        let daily = written(options, "daily");
        if let (Some(_), Some(daily)) = (written(options, "at"), daily) {
            refuse(
                "contract-module-argument",
                daily.span(),
                "Pass `at` for one time or `daily` for every day, not both.".into(),
            );
        }
        if let Some((time, span)) = daily.and_then(literal).filter(|(time, _)| !is_time(time)) {
            refuse(
                "contract-module-argument",
                span,
                format!("Write `daily` as hours and minutes from \"00:00\" to \"23:59\", as in \"08:30\", not \"{time}\"."),
            );
        }
        let Some((id, span)) = written(options, "channelId").and_then(literal) else {
            return;
        };
        if id != DEFAULT && !manifest.channel_ids().any(|declared| declared == id) {
            refuse(
                "contract-module-declared",
                span,
                format!("Declare the channel `{id}` in `host.android.notificationChannels` of app.json, or pass the id of a declared channel."),
            );
        }
    });
    errors.is_empty().then_some(()).ok_or(errors)
}

pub(super) fn no_buttons(value: &Expr) -> bool {
    let list = match value {
        Expr::None(_) => return true,
        Expr::Some(inner, _) => inner.as_ref(),
        other => other,
    };
    matches!(list, Expr::List(items, _) if items.is_empty())
}

/// Whether a button takes text from the person.
pub(super) fn replies(actions: &Expr) -> bool {
    let buttons = crate::modules::written_out(actions);
    let buttons = buttons.as_ref().and_then(|v| v.as_array());
    buttons.is_some_and(|list| list.iter().any(|b| b["placeholder"].is_string()))
}

// The system keeps each distinct category. Bound the set by the calls in the app.
fn check_actions(actions: &Expr, mut refuse: impl FnMut(&str, Span, String)) {
    let Some(serde_json::Value::Array(buttons)) = crate::modules::written_out(actions) else {
        return refuse(
            "contract-module-argument",
            actions.span(),
            "Write actions as a list of ReminderAction records with literal fields.".into(),
        );
    };
    let mut ids = std::collections::BTreeSet::new();
    for button in &buttons {
        let (Some(id), Some(title)) = (button["action"].as_str(), button["title"].as_str()) else {
            continue;
        };
        if matches!(
            id,
            "com.apple.UNNotificationDefaultActionIdentifier"
                | "com.apple.UNNotificationDismissActionIdentifier"
        ) {
            return refuse("contract-module-argument", actions.span(),
                "Choose a reminder action other than the reserved Apple default and dismiss identifiers.".into());
        }
        if id.is_empty() || !ids.insert(id) || title.trim().is_empty() {
            return refuse(
                "contract-module-argument",
                actions.span(),
                "Give each reminder button a title and a distinct, nonempty action.".into(),
            );
        }
        if let Some(title) = button["textInputButtonTitle"].as_str() {
            if title.trim().is_empty() || button["placeholder"].is_null() {
                return refuse("contract-module-argument", actions.span(),
                    "Use a nonblank textInputButtonTitle with a placeholder, or set textInputButtonTitle=none.".into());
            }
        }
    }
}

/// Whether the text is a time of day as a time field gives it, without seconds.
fn is_time(text: &str) -> bool {
    matches!(text.as_bytes(), [h1, h2, b':', m1, m2]
        if [h1, h2, m1, m2].iter().all(|digit| digit.is_ascii_digit())
            && &text[..2] < "24" && *m1 < b'6')
}

/// The value that the call passes for an option.
pub(super) fn written<'a>(options: &'a [Expr], option: &str) -> Option<&'a Expr> {
    options.iter().find_map(|arg| match arg {
        Expr::NamedArg(name, value, _) if name == option => match &**value {
            Expr::Call(name, args, _) if name == contract_types::BUILTIN_SOME => args.first(),
            _ => None,
        },
        _ => None,
    })
}

pub(super) fn literal(value: &Expr) -> Option<(&str, Span)> {
    match value {
        Expr::Str(text, span) => Some((text, *span)),
        Expr::Template(parts, span) => match parts.as_slice() {
            [TemplatePart::Text(text)] => Some((text, *span)),
            _ => None,
        },
        _ => None,
    }
}
