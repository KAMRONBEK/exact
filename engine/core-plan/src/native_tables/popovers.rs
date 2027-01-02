//! The commands and roles of popovers and dialogs.

/// Single source of truth for UIKit popover presentation semantics (`P11`), shared
/// between `engine/core-engine` (`Sites::dialog_entry` and `Dialogs::publish`) and `apple/tool` (`admit_ios_plan`).
#[inline]
pub fn is_alertdialog_role(role: &str) -> bool {
    role == "alertdialog"
}

#[inline]
pub fn is_popover_command(cmd: &str) -> bool {
    cmd.to_ascii_lowercase().ends_with("-popover")
}

/// A menu row with this command opens a dialog when it is chosen.
#[inline]
pub fn is_show_modal_command(cmd: &str) -> bool {
    cmd.eq_ignore_ascii_case("show-modal")
}

#[inline]
pub fn is_popover_show_action(action: &str) -> bool {
    action.eq_ignore_ascii_case("show")
}

#[inline]
pub fn is_popover_hide_action(action: &str) -> bool {
    action.eq_ignore_ascii_case("hide")
}

#[inline]
pub fn is_popover_toggle_action(action: &str) -> bool {
    action.eq_ignore_ascii_case("toggle")
}

#[inline]
pub fn uikit_refuses_popover_root(has_popover: bool, is_alertdialog: bool) -> bool {
    has_popover && !is_alertdialog
}

#[inline]
pub fn uikit_admits_popover_close(
    has_commandfor: bool,
    action_is_hide: bool,
    target_is_alertdialog_popover: bool,
) -> bool {
    !has_commandfor && action_is_hide && target_is_alertdialog_popover
}
