//! The handlers of the CLI's own rows. Each is named by its row's `handler`
//! in `tables/operations.toml`; nothing else calls them.

pub mod cache;
pub mod check;
mod check_admit;
pub mod dev;
pub mod explain;
pub mod feedback;
pub mod fix;
pub mod fmt;
pub mod help;
mod linux;
pub mod lsp;
pub mod module;
pub mod operations;
mod providers;
pub mod release;
pub mod signing;
mod stage;
pub mod update;
#[cfg(unix)]
pub mod verify;
pub mod version;
mod windows;

use exact_op::Request;

use crate::parse::CommandLine;

#[cfg(not(unix))]
pub(crate) fn session_unavailable(request: &Request) -> exact_op::Outcome {
    exact_op::Outcome::refused(vec![exact_diag::Diagnostic::new(
        exact_diag::ids::CLI_HOST_UNSUPPORTED,
        format!(
            "exact {} needs a Unix app session. Run it on macOS or Linux.",
            request.verb
        ),
    )])
}

/// The command line of a request, and the index of its target in it: the
/// last word equal to it, since the target follows the verb and the host.
/// Without a target, the index is the verb's.
pub(crate) fn target_at(request: &Request) -> (CommandLine, usize) {
    let line = CommandLine::new(&request.argv[1..]);
    let last = line.argv.len() - 1;
    let at = match request.target.as_deref() {
        Some(target) => (2..=last).rfind(|&i| line.argv[i] == target),
        None => (1..last).find(|&i| !line.argv[i].starts_with('-')),
    }
    .unwrap_or(last);
    (line, at)
}
