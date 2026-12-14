//! Windows common item dialogs (LLP 1173 D1–D2).
use exact_runner::file_pickers::Kind;

#[cfg(windows)]
mod os;
#[cfg(windows)]
pub(super) use os::Dialogs;

use exact_painted::presenter::file_dialog::{FileDialog, FileType, Outcome, StartFolder};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
};

#[derive(Default)]
struct State {
    posted: Cell<bool>,
    open: Cell<bool>,
    queued: RefCell<VecDeque<(u32, FileDialog, std::sync::Weak<()>)>>,
    answered: RefCell<Vec<Answer>>,
}

pub(crate) struct Answer {
    pub id: u32,
    pub outcome: Outcome,
    pub lines: Vec<String>,
}

impl State {
    fn show(
        &self,
        choose: impl FnOnce(&FileDialog, &mut Vec<String>) -> Outcome,
        wake: impl FnOnce(),
        post: impl FnOnce(),
    ) {
        self.posted.set(false);
        if self.open.replace(true) {
            return;
        }
        let request = self.queued.borrow_mut().pop_front();
        if let Some((id, dialog, _)) = request.filter(|(_, _, live)| live.strong_count() != 0) {
            let mut lines = Vec::new();
            let outcome = choose(&dialog, &mut lines);
            self.answered
                .borrow_mut()
                .push(Answer { id, outcome, lines });
            wake();
        }
        self.open.set(false);
        post();
    }
}

fn start_folder(
    request: &FileDialog,
    lines: &mut Vec<String>,
    apply: impl FnOnce(&StartFolder) -> Result<(), String>,
) {
    match request.start_folder() {
        Ok(Some(folder)) => {
            if let Err(reason) = apply(&folder) {
                lines.push(format!(
                    "{}: startIn: refused: {} is not a folder here ({reason})",
                    request.command,
                    request.picker.start_in.as_deref().unwrap_or_default()
                ));
            }
        }
        Err(reason) => lines.push(reason),
        Ok(None) => {}
    }
}

/// One entry of the dialog's file-type list (`COMDLG_FILTERSPEC`).
#[derive(Debug, PartialEq)]
struct Filter {
    /// What the list shows: the handler's name and, as Windows' own apps show
    /// it, its patterns: `Documents (*.pdf)`.
    label: String,
    /// The patterns, which Windows matches without regard to case.
    patterns: Vec<String>,
}

impl Filter {
    fn spec(&self) -> String {
        self.patterns.join(";")
    }
}

/// The dialog's file types: one per declared type, in the manifest's order
/// and nothing beside them, as the other hosts' pickers offer only the
/// declared types. A type declared by MIME alone matches the extensions
/// Windows registers for that MIME type (`extensions`: one for a type, each
/// of its kind's for `image/*`); a type with neither is left out, and its
/// MIME types are added to `unmatched`.
fn filters(
    types: &[FileType],
    extensions: impl Fn(&str) -> Vec<String>,
    unmatched: &mut Vec<String>,
) -> Vec<Filter> {
    types
        .iter()
        .filter_map(|t| {
            let suffixes = if t.suffixes.is_empty() {
                t.mimes.iter().flat_map(|mime| extensions(mime)).collect()
            } else {
                t.suffixes.clone()
            };
            let mut patterns: Vec<String> = Vec::new();
            for pattern in suffixes.iter().map(|s| format!("*{s}")) {
                if !patterns.contains(&pattern) {
                    patterns.push(pattern);
                }
            }
            if patterns.is_empty() {
                unmatched.extend(t.mimes.iter().cloned());
                return None;
            }
            let spec = patterns.join(";");
            let label = match &t.name {
                Some(name) => format!("{name} ({spec})"),
                None => spec,
            };
            Some(Filter { label, patterns })
        })
        .collect()
}

/// The filters a dialog shows, or why it cannot show: `filters` and the
/// MIME types `unmatched` left out. A document picker offering none of its
/// declared types is refused, as it would offer every file. A file input's
/// `accept` is a hint (HTML): with none of its types matched, the dialog
/// offers every file, and with several, a first filter offers them all
/// together, as Windows' own pickers start on every type they open, unless
/// one of them already does.
fn offered(
    request: &FileDialog,
    mut filters: Vec<Filter>,
    unmatched: &[String],
    lines: &mut Vec<String>,
) -> Result<Vec<Filter>, String> {
    let input = request.command == "picker";
    if !unmatched.is_empty() {
        if filters.is_empty() && !input {
            return Err(format!(
                "Windows registers no extension for {}, the only types the app declares",
                unmatched.join(", ")
            ));
        }
        let offers = match filters.is_empty() {
            true => "the dialog offers every file",
            false => "the dialog cannot offer it",
        };
        lines.push(format!(
            "{}: types: Windows registers no extension for {}, so {offers}",
            request.command,
            unmatched.join(", ")
        ));
    }
    let mut patterns: Vec<String> = Vec::new();
    for pattern in filters.iter().flat_map(|f| &f.patterns) {
        if !patterns.contains(pattern) {
            patterns.push(pattern.clone());
        }
    }
    // A type that already holds every pattern (`image/*` beside `.heic`) is the whole list.
    if input && filters.len() > 1 && filters.iter().all(|f| f.patterns.len() < patterns.len()) {
        let label = patterns.join(";");
        filters.insert(0, Filter { label, patterns });
    }
    Ok(filters)
}

/// The save dialog's starting type, 1-based as `SetFileTypeIndex` takes it,
/// and the extension Windows adds to a name typed without one: the type with
/// the longest pattern that ends the suggested name (`.tar.gz` over `.gz`),
/// else the first.
fn save_type(filters: &[Filter], suggested: &str) -> (u32, String) {
    let name = suggested.to_lowercase();
    let (index, pattern) = filters
        .iter()
        .enumerate()
        .flat_map(|(i, f)| f.patterns.iter().map(move |p| (i, p)))
        .filter(|(_, p)| name.ends_with(&p[1..]))
        .max_by_key(|(i, p)| (p.len(), std::cmp::Reverse(*i)))
        .unwrap_or((0, &filters[0].patterns[0]));
    (index as u32 + 1, pattern[2..].to_owned())
}

// FILEOPENDIALOGOPTIONS values, kept portable so the mapping runs on every host.
// https://learn.microsoft.com/windows/win32/api/shobjidl_core/ne-shobjidl_core-_fileopendialogoptions
fn options(kind: Kind, multiple: bool, defaults: u32) -> u32 {
    const FORCE_FILESYSTEM: u32 = 0x40;
    const NO_CHANGE_DIR: u32 = 0x8;
    const DONT_ADD_TO_RECENT: u32 = 0x0200_0000;
    const ALLOW_MULTISELECT: u32 = 0x200;
    const PICK_FOLDERS: u32 = 0x20;
    defaults
        | FORCE_FILESYSTEM
        | NO_CHANGE_DIR
        | DONT_ADD_TO_RECENT
        | match kind {
            Kind::Open if multiple => ALLOW_MULTISELECT,
            Kind::Directory => PICK_FOLDERS,
            _ => 0,
        }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starting_folders_preserve_named_defaults_and_journal_fallback_reasons() {
        use exact_runner::file_pickers::Picker;
        let request = |start: Option<&str>| FileDialog {
            command: "showOpenFilePicker",
            picker: Picker {
                kind: Kind::Open,
                id: "result".into(),
                multiple: false,
                suggested_name: String::new(),
                start_in: start.map(str::to_owned),
            },
            types: Vec::new(),
        };
        let mut lines = Vec::new();
        for name in exact_runner::file_pickers::WELL_KNOWN {
            start_folder(&request(Some(name)), &mut lines, |folder| {
                assert_eq!(folder, &StartFolder::Known(name.into()));
                Ok(())
            });
        }
        start_folder(&request(None), &mut lines, |_| panic!("no starting folder"));
        assert!(lines.is_empty());
        let reason = "path is too long for the Windows shell (MAX_PATH)";
        start_folder(&request(Some("pictures")), &mut lines, |_| {
            Err(reason.into())
        });
        assert_eq!(
            lines.pop().unwrap(),
            format!(
                "showOpenFilePicker: startIn: refused: pictures is not a folder here ({reason})"
            )
        );
        for (start, reason) in [
            ("elsewhere", "is not a folder here"),
            (
                "doc:/999999/missing",
                "is not a document this session holds",
            ),
        ] {
            start_folder(&request(Some(start)), &mut lines, |_| {
                panic!("an unresolved starting folder reached the shell")
            });
            assert_eq!(
                lines.pop().unwrap(),
                format!("showOpenFilePicker: startIn: refused: {start} {reason}")
            );
        }
    }

    #[test]
    fn retired_dialogs_never_run_and_the_next_dialog_still_runs() {
        use exact_runner::file_pickers::Picker;
        use std::sync::Arc;
        let state = State::default();
        let live = Arc::new(());
        let retired = Arc::downgrade(&Arc::new(()));
        let dialog = FileDialog {
            command: "showOpenFilePicker",
            picker: Picker {
                kind: Kind::Open,
                id: "result".into(),
                multiple: false,
                suggested_name: String::new(),
                start_in: None,
            },
            types: Vec::new(),
        };
        state.queued.borrow_mut().extend([
            (1, dialog.clone(), retired),
            (2, dialog, Arc::downgrade(&live)),
        ]);
        let shown = Cell::new(0);
        let posts = Cell::new(0);
        for _ in 0..2 {
            state.show(
                |_, _| {
                    shown.set(shown.get() + 1);
                    Outcome::Cancelled
                },
                || {},
                || posts.set(posts.get() + 1),
            );
        }
        assert_eq!(shown.get(), 1);
        assert_eq!(posts.get(), 2);
        let answered = state.answered.borrow();
        assert_eq!(answered.len(), 1);
        assert_eq!(answered[0].id, 2);
        assert!(matches!(answered[0].outcome, Outcome::Cancelled));
        assert!(answered[0].lines.is_empty());
        assert!(!state.open.get());
    }

    #[test]
    fn requests_preserve_shell_defaults_and_add_only_their_selection_options() {
        let base = 0x0200_0048;
        for (kind, multiple, defaults, expected) in [
            (Kind::Open, false, 0x1800, base | 0x1800),
            (Kind::Open, true, 0x1800, base | 0x1a00),
            (Kind::Directory, false, 0x1800, base | 0x1820),
            (Kind::Save, false, 0x8802, base | 0x8802),
            (Kind::Save, true, 0x8802, base | 0x8802),
        ] {
            assert_eq!(options(kind, multiple, defaults), expected, "{kind:?}");
        }
    }

    fn declared(name: Option<&str>, suffixes: &[&str], mimes: &[&str]) -> FileType {
        FileType {
            name: name.map(str::to_owned),
            suffixes: suffixes.iter().map(|s| s.to_string()).collect(),
            mimes: mimes.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn each_declared_type_is_one_labelled_filter_and_nothing_else() {
        let types = [
            declared(Some("Documents"), &[".pdf"], &["application/pdf"]),
            declared(Some("Notes"), &[".md", ".markdown"], &["text/markdown"]),
            declared(Some("Gzip"), &[".gz"], &["application/gzip"]),
            declared(None, &[".tar.gz"], &["application/gzip"]),
            declared(Some("Pictures"), &[], &["image/png", "image/x-unknown"]),
            declared(Some("Nothing here"), &[], &["application/x-unregistered"]),
        ];
        let extension = |mime: &str| match mime {
            "image/png" => vec![".png".to_owned()],
            _ => Vec::new(),
        };
        let mut unmatched = Vec::new();
        let filters = filters(&types, extension, &mut unmatched);
        assert_eq!(unmatched, ["application/x-unregistered"]);
        let shown: Vec<_> = filters
            .iter()
            .map(|f| (f.label.as_str(), f.spec()))
            .collect();
        assert_eq!(
            shown,
            [
                ("Documents (*.pdf)", "*.pdf".to_owned()),
                ("Notes (*.md;*.markdown)", "*.md;*.markdown".to_owned()),
                ("Gzip (*.gz)", "*.gz".to_owned()),
                ("*.tar.gz", "*.tar.gz".to_owned()),
                ("Pictures (*.png)", "*.png".to_owned()),
            ]
        );
        assert!(super::filters(&[], extension, &mut unmatched).is_empty());
        for (suggested, expected) in [
            ("Receipt.PDF", (1, "pdf")),
            ("notes.markdown", (2, "markdown")),
            ("Backup.tar.gz", (4, "tar.gz")),
            ("log.gz", (3, "gz")),
            ("Untitled", (1, "pdf")),
            ("", (1, "pdf")),
            (".md", (2, "md")),
            ("md", (1, "pdf")),
        ] {
            let (index, extension) = save_type(&filters, suggested);
            assert_eq!((index, extension.as_str()), expected, "{suggested:?}");
        }
    }

    #[test]
    fn a_file_inputs_accept_offers_its_types_together_first() {
        use exact_runner::file_pickers::Picker;
        let dialog = |command| FileDialog {
            command,
            picker: Picker {
                kind: Kind::Open,
                id: "photo".into(),
                multiple: false,
                suggested_name: String::new(),
                start_in: None,
            },
            types: Vec::new(),
        };
        let accept = exact_painted::presenter::file_dialog::accept_types(&[
            "image/*".into(),
            ".heic".into(),
            "image/png".into(),
            "application/x-unregistered".into(),
        ]);
        let extensions = |mime: &str| match mime {
            "image/*" => vec![".gif".to_owned(), ".jpg".to_owned(), ".png".to_owned()],
            "image/png" => vec![".png".to_owned()],
            _ => Vec::new(),
        };
        let (mut unmatched, mut lines) = (Vec::new(), Vec::new());
        let each = filters(&accept, extensions, &mut unmatched);
        let shown = offered(&dialog("picker"), each, &unmatched, &mut lines).unwrap();
        let labels: Vec<_> = shown.iter().map(|f| f.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "*.gif;*.jpg;*.png;*.heic",
                "*.gif;*.jpg;*.png",
                "*.heic",
                "*.png"
            ]
        );
        assert_eq!(
            lines,
            ["picker: types: Windows registers no extension for application/x-unregistered, so the dialog cannot offer it"]
        );

        // One type is its own filter, as is one that holds the others';
        // none matched offers every file.
        let one = filters(&accept[1..2], extensions, &mut Vec::new());
        let shown = offered(&dialog("picker"), one, &[], &mut Vec::new()).unwrap();
        assert_eq!(shown.len(), 1);
        let covered = filters(
            &[accept[0].clone(), accept[2].clone()],
            extensions,
            &mut Vec::new(),
        );
        let shown = offered(&dialog("picker"), covered, &[], &mut Vec::new()).unwrap();
        assert_eq!(shown.len(), 2, "image/* already offers *.png");
        lines.clear();
        let unmatched = ["application/x-unregistered".to_owned()];
        assert!(
            offered(&dialog("picker"), Vec::new(), &unmatched, &mut lines)
                .unwrap()
                .is_empty()
        );
        assert!(
            lines[0].ends_with("so the dialog offers every file"),
            "{lines:?}"
        );

        // A document picker keeps its declared types apart, and refuses to
        // offer every file in their place.
        let each = filters(&accept, extensions, &mut Vec::new());
        assert_eq!(
            offered(&dialog("showOpenFilePicker"), each, &[], &mut Vec::new())
                .unwrap()
                .len(),
            3
        );
        let refused = offered(
            &dialog("showOpenFilePicker"),
            Vec::new(),
            &unmatched,
            &mut Vec::new(),
        );
        assert!(refused
            .unwrap_err()
            .contains("the only types the app declares"));
    }
}
