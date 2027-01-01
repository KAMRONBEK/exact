//! The UIKit colours that a product names. Each user links the ones that it names and no others.
use exact_kernel_style::style::roles;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn attach_colours(
    hooks: &mut super::swift_hooks::SwiftHooks,
    plan: &exact_plan::Plan,
    canvas: bool,
    reloadable: bool,
    sources: &mut Vec<std::path::PathBuf>,
) {
    use super::SwiftFiles;
    let enabled = |uses: fn(&exact_plan::Plan) -> bool| !canvas && (reloadable || uses(plan));
    if reloadable {
        hooks.vector_colours = all();
    } else if !canvas {
        hooks.vector_colours = vectors(plan);
    }
    hooks.vector_motion = enabled(exact_vector::uikit_moves);
    hooks.vector_loops =
        enabled(|plan| exact_vector::has_loops(plan, exact_vector::Catalogue::Uikit));
    if !canvas && reloadable {
        hooks.background_colours = all();
    } else if !canvas {
        hooks.background_colours = exact_core_link::system_backgrounds(plan);
    }
    if hooks.uniform {
        // The renderer asks one function for the colours of drawings too.
        hooks
            .background_colours
            .extend(hooks.vector_colours.iter().copied());
    }
    let background = !hooks.background_colours.is_empty();
    sources.swift(background, "accent/SystemBackground");
    sources.swift(background && hooks.uniform, "accent/UniformContrast");
    let accent = enabled(exact_core_link::plan_paints_accent);
    sources.swift(accent, "accent/AccentPaint");
}

pub(super) fn vectors(plan: &exact_plan::Plan) -> BTreeSet<u8> {
    let mut colours = exact_vector::uikit_system_colors(plan);
    colours.extend(exact_core_link::system_vector_paints(plan));
    colours
}

/// Every role that UIKit has a colour for, as records name them.
pub(super) fn all() -> BTreeSet<u8> {
    (1..=u8::MAX)
        .filter(|&role| property(role).is_some())
        .collect()
}

/// `UIColor`'s class property for one plus a role of the schema. UIKit has none for a role that
/// follows the tint.
fn property(role: u8) -> Option<&'static str> {
    roles::role_of(role.checked_sub(1)?)?
        .ios
        .strip_suffix("Color")
        .filter(|name| !name.starts_with('@'))
}

/// The Swift function that reads the role of a record.
pub(super) fn swift(roles: &BTreeSet<u8>) -> String {
    let mut out = String::from(
        "import UIKit\n\nfunc systemColour(_ role: UInt32) -> UIColor? {\n  switch role {\n",
    );
    for (role, name) in roles
        .iter()
        .filter_map(|&role| Some((role, property(role)?)))
    {
        out.push_str(&format!("  case {role}: return .{name}\n"));
    }
    out + "  default: return nil\n  }\n}\n"
}

/// The Swift function from the pair of a background to the system colour that it stands for. Two
/// roles share a pair, tertiary label and placeholder, and UIKit gives both the same values.
pub(super) fn backgrounds(roles: &BTreeSet<u8>) -> String {
    let rows = roles
        .iter()
        .filter_map(|&role| Some((roles::role_of(role - 1)?, property(role)?)));
    let pairs: BTreeMap<_, _> = rows
        .map(|(row, name)| ((row.light, row.dark), name))
        .collect();
    let mut out = String::from(
        "func systemBackground(_ light: UInt32, _ dark: UInt32) -> UIColor? {\n  switch (light, dark) {\n",
    );
    for ((light, dark), name) in pairs {
        out.push_str(&format!(
            "  case (0x{light:08x}, 0x{dark:08x}): return .{name}\n"
        ));
    }
    out + "  default: return nil\n  }\n}\n"
}

/// Both Apple hosts read the name from the same optional scene table. Only class
/// properties in Forma's SDK list can reach the Objective-C runtime.
pub fn emit_backdrop_colours(mac: bool, swift: &mut String) {
    emit_colour_lookup(mac, swift);
    swift.push_str("private func backdropName(_ snapshot: Snapshot, _ id: UInt32) -> String {\n  stringBytes { exact_snapshot_backdrop_colour(snapshot.raw, id, $0) }\n}\n");
}

fn emit_colour_lookup(mac: bool, swift: &mut String) {
    use std::fmt::Write;
    let native = if mac { "NSColor" } else { "UIColor" };
    let classes = exact_forma::apple_class_colours(mac).collect::<Vec<_>>();
    let asset = if mac {
        "NSColor(named: NSColor.Name(asset))"
    } else {
        "UIColor(named: asset)"
    };
    writeln!(
        swift,
        r#"
private let backdropClasses = {classes:?}
@MainActor private func backdropColour(_ name: String) -> {native}? {{
  if name.hasPrefix("named:") {{
    let asset = String(name.dropFirst(6))
    return {asset}
  }}
  guard !name.isEmpty, backdropClasses.contains(name) else {{ return nil }}
  let selector = NSSelectorFromString(name)
  guard {native}.responds(to: selector) else {{ return nil }}
  return {native}.perform(selector)?.takeUnretainedValue() as? {native}
}}"#
    )
    .unwrap();
}

/// A host that paints both a backdrop and a view needs only one class allowlist.
pub fn emit_platform_paint(
    mac: bool,
    backdrop: bool,
    scopes: bool,
    uniform: bool,
    swift: &mut String,
) {
    if !backdrop {
        emit_colour_lookup(mac, swift);
    }
    swift.push_str(include_str!("../../../colours/PlatformPaint.swift"));
    swift.push_str(include_str!("../../../colours/DetailPaint.swift"));
    if uniform {
        swift.push_str(include_str!("../../../colours/UniformPaint.swift"));
    }
    if mac {
        swift.push_str(include_str!(
            "../../../../host/macos/swift/PlatformPaint.swift"
        ));
    } else {
        swift.push_str(include_str!("../../../colours/UIKitPaint.swift"));
        if scopes {
            swift.push_str(include_str!("../../../colours/ScopedTint.swift"));
        }
    }
}

#[cfg(test)]
#[path = "system_colours_tests.rs"]
mod tests;
