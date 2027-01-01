pub(super) const SEEDS: &[(&str, &str, &str)] = &[
    (
        "self?.fitLine(resized: true)",
        "self?.fitLine()",
        "search missed its first resize",
    ),
    (
        "setHeight(height, on: field, from: base)",
        "setHeight(0, on: field, from: base)",
        "search missed its first resize",
    ),
    (
        "if next != hint { field.attributedPlaceholder = next }",
        "",
        "assigned hint shows",
    ),
    (
        "if empty && ink.height == 0 { fitHint(field, height: 0, shift: 0) }",
        "",
        "plain hint kept the tall line",
    ),
    (
        "if !empty || compact {",
        "if !empty {",
        "compact hint kept the centered line",
    ),
    (
        "changed && searchTokensBound(field as UITextField)",
        "false",
        "line change lost a search token",
    ),
    (
        "field.selectedTextRange = selection",
        "field.selectedTextRange = field.textRange(from: field.endOfDocument, to: field.endOfDocument)",
        "line change moved the query selection",
    ),
    (
        "fittedLine?.font == font",
        "fittedLine != nil",
        "font change left the old baseline",
    ),
    (
        "setHeight(0, on: editor, from: base)",
        "",
        "retired search retained the raised line",
    ),
    (
        "if bar.searchTextPositionAdjustment.vertical != offset {",
        "if true {",
        "unchanged hint repositioned the editor",
    ),
    (
        "flags & (1 << 27) == 0",
        "true",
        "search ignored the visible bar",
    ),
    (
        "row.flags & (1 << 8) == 0",
        "false",
        "plain search stayed pinned",
    ),
    (
        "if item.hidesSearchBarWhenScrolling != hides",
        "if old == nil",
        "retained search ignored sticky",
    ),
    (
        "bottomToolbar(entry.node, chrome, in: scene) ?? 0",
        "0",
        "search missed the bottom toolbar",
    ),
    (
        "item.flags & 8 == 0",
        "true",
        "search replaced the keyboard",
    ),
    (
        "item.flags & 16 == 0",
        "true",
        "search replaced autocorrection",
    ),
    (
        "controller.scopeBarActivation = .manual\n      bar.showsScopeBar = false",
        "",
        "a closed search showed its scopes",
    ),
    (
        "preserveDisabledSearch(view, disabled)",
        "",
        "sidebar enabled a disabled search field",
    ),
    (
        "    disabledObservation = nil",
        "",
        "retired editor still enforced its disabled state",
    ),
    (
        "exact_snapshot_native_chrome_control_exposed(scene.raw, node.node)",
        "true",
        "search exposure ignored coverage",
    ),
    (
        "item.searchBarPlacementAllowsToolbarIntegration = true",
        "",
        "the search kept its old place",
    ),
    (
        "if let search { _ = search.events.current(search.searchBar) }",
        "",
        "the search lost its editor on the way",
    ),
    ("search?.isActive != true", "true", "an open search moved"),
    (
        "placement = .integratedButton",
        "placement = .automatic",
        "dismissal lost the button request",
    ),
    (
        "search?.isActive != true",
        "search?.isActive != true || row.flags & (1 << 28) != 0",
        "an open button search moved",
    ),
    (
        "    cancelled = true\n    controller.isActive = false\n",
        "",
        "the command left the search open",
    ),
    (
        "defer { self.report(false, host) }",
        "self.report(false, host)",
        "the search closed before its query was kept or cleared",
    ),
    (
        "if let host { events.report(false, host) }",
        "",
        "a header closed its search without a report",
    ),
    (
        "      self.report(false, host)\n    }\n",
        "    }\n",
        "a replaced search never reported its close",
    ),
];
