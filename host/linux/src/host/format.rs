//! What the log says of a `format` command that changes nothing.

/// Say in the log why a `format` changes nothing.
pub(crate) fn unformatted(edit: &exact_core_engine::EditorCommand, why: &str) {
    if let exact_core_engine::EditorCommand::Format(words) = edit {
        eprintln!("`format` with {:?} changes nothing. {why}", words[0]);
    }
}

/// Why a `format` with this id is dropped.
pub(crate) const NO_MARKDOWN: &str = "No Markdown field with this id is open for editing.";
