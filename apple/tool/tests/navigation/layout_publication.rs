use std::fs;
use std::path::{Path, PathBuf};

/// Changes to a layout's publication that the probe must refuse.
/// Each seed targets its own case when an earlier check would fail first.
const SEEDS: [(&str, &str, &str, &str, &str, Option<&str>); 19] = [
    (
        "field_revision",
        "Viewport.swift",
        "!applyingRevision, !publication.unapplied, viewport",
        "!publication.unapplied, viewport",
        "resize lost during an edit",
        None,
    ),
    (
        "unapplied_revision",
        "Viewport.swift",
        "!applyingRevision, !publication.unapplied, viewport",
        "!applyingRevision, viewport",
        "resize ran while an unapplied frame was held",
        None,
    ),
    (
        "late_bar",
        "App.swift",
        "super.safeAreaInsetsDidChange()\n        setNeedsLayout()",
        "super.safeAreaInsetsDidChange()",
        "stale overlap after dismissal",
        None,
    ),
    (
        "nested_layout",
        "Viewport.swift",
        "guard !publishingLayout, ",
        "guard ",
        "an unchanged page took another revision",
        Some("keyboard"),
    ),
    (
        "keyboard_fixed_page",
        "ContentOwners.swift",
        "report.keyboard != host.ownerKeyboardDepth(content)",
        "false",
        "a page that kept its size missed the keyboard",
        Some("keyboard"),
    ),
    (
        "repeated_page",
        "ContentOwners.swift",
        "report.keyboard != host.ownerKeyboardDepth(content)",
        "true",
        "expected one report for the returning page",
        None,
    ),
    (
        "late_take",
        "Viewport.swift",
        "if measured, acknowledgement == nil { take() }",
        "",
        "the moved bar waited for the next turn",
        Some("rotating"),
    ),
    (
        "window_first",
        "Viewport.swift",
        "    let measured = measurePages(self, resized: resized)\n    publishPendingViewport()\n",
        "    publishPendingViewport()\n    let measured = measurePages(self, resized: resized)\n",
        "the page and its window mixed two sizes",
        Some("rotating"),
    ),
    (
        "placed_page",
        "Viewport.swift",
        "if measurePages(self, resized: resized), settle",
        "if false, settle",
        "a page was not measured after the window's revision",
        Some("keyboard"),
    ),
    (
        "modal_page_keyboard",
        "ContentOwners.swift",
        "host.entryByNode[node]?.modal_group == 0",
        "host.entryByNode[node] != nil",
        "a modal page was reported with the keyboard",
        Some("keyboard"),
    ),
    (
        "waiting_revision",
        "Viewport.swift",
        "    guard settleWaitingRevision() else { return }\n",
        "",
        "the moved bar waited for the next turn",
        Some("rotating"),
    ),
    (
        "animated_revision",
        "Viewport.swift",
        "UIView.performWithoutAnimation { acknowledgeViewport?(held, .beforeWaiting) }",
        "acknowledgeViewport?(held, .beforeWaiting)",
        "a waiting revision joined the keyboard's animation",
        Some("keyboard"),
    ),
    (
        "repeated_take",
        "Viewport.swift",
        "if measured, acknowledgement == nil { take() }",
        "if measured { take() }",
        "a layout published twice",
        Some("rotating"),
    ),
    (
        "unchanged_page",
        "Viewport.swift",
        "if measurePages(self, resized: resized), settle",
        "if measurePages(self, resized: resized) || true, settle",
        "an unchanged page took another revision",
        Some("keyboard"),
    ),
    (
        "running_revision",
        "Viewport.swift",
        ", CFRunLoopObserverIsValid(held)",
        "",
        "a running acknowledgement was entered again",
        Some("keyboard"),
    ),
    (
        "lost_resize",
        "Viewport.swift",
        "return acknowledgement == nil\n",
        "return true\n",
        "a running acknowledgement lost the keyboard's resize",
        Some("keyboard"),
    ),
    (
        "late_page_margins",
        "ContentOwners.swift",
        "last != (view.bounds.size, view.safeAreaInsets, view.layoutMargins)",
        "(last.0, last.1) != (view.bounds.size, view.safeAreaInsets)",
        "the changed margins waited for the next turn",
        Some("rotating"),
    ),
    (
        "late_arranged_pane",
        "ContentOwners.swift",
        "  return measureContentPanes(host) || changed\n",
        "  return changed\n",
        "arranged pane waited for the next turn",
        Some("rotating"),
    ),
    (
        "late_search_pane",
        "ContentPane.swift",
        "!pane.isSearchResult || pane.root != 0",
        "!pane.isSearchResult",
        "search pane waited for the next turn",
        Some("rotating"),
    ),
];

pub fn compile_seeds(
    tmp: &Path,
    owners: &str,
    fold_path: &Path,
    compile: &dyn Fn(&Path, &Path),
    seeds: &mut Vec<(PathBuf, &'static str, bool, Option<&'static str>)>,
) {
    // The seeds before these leave their own change behind.
    fs::write(tmp.join("ContentOwners.swift"), owners).unwrap();
    for (name, file, old, new, expected, case) in SEEDS {
        let path = tmp.join(file);
        let source = fs::read_to_string(&path).unwrap();
        let changed = source.replacen(old, new, 1);
        assert_ne!(changed, source, "missing anchor {old:?}");
        fs::write(&path, changed).unwrap();
        let out = tmp.join(name);
        compile(fold_path, &out);
        fs::write(&path, source).unwrap();
        seeds.push((out, expected, false, case));
    }
}
