use super::*;

/// The sources a child may read itself: the device's facts, which hold no
/// app data and open no request, the same for every instance.
pub const DEVICE_FACTS: &[&str] = &["exactViewport", "exactPage", "exactTime"];

/// Whether `r` reads a device fact, gated or not, as a child may declare.
pub fn device_fact(r: &ResourceDecl) -> bool {
    // A literal element id names the same mounted box in every use.
    let shared = (DEVICE_FACTS.contains(&r.source.as_str()) && r.args.is_empty())
        || match r.args.as_slice() {
            [Expr::Str(..)] => matches!(r.source.as_str(), "exactGeometry" | "exactNativeChain"),
            [Expr::Str(..), Expr::NamedArg(_, value, _)] => {
                r.source == "exactGeometry" && matches!(**value, Expr::Number(..))
            }
            _ => false,
        };
    shared && r.placeholder.is_none() && r.each.is_none() && r.pages.is_none()
}

/// Whether `r` reads an ungated device fact, which every instance shares.
/// A gated one is its instance's own: its gate reads the instance's props.
pub fn reads_device(r: &ResourceDecl) -> bool {
    device_fact(r) && r.gate.is_none()
}

/// Remove each `exactPage` resource that nothing in `file` reads.
pub fn drop_unread_pages(file: &mut File) {
    let reads = crate::scope::reads(file);
    for Component {
        name, resources, ..
    } in &mut file.components
    {
        resources.retain(|r| {
            r.source != "exactPage" || !reads_device(r) || reads.resource(name, &r.name)
        });
    }
}

/// The root's name for child `component`'s device-fact resource `name`:
/// one for every instance, as the answer is. `@` cannot appear in an
/// authored identifier.
pub fn hoisted(component: &str, name: &str) -> String {
    format!("{name}@{component}")
}
