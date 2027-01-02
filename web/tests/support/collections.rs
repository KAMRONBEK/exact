use std::path::Path;

// Account partitions still require a host that opens a sealed store.
const UNPUBLISHED: &[&str] = &["apps/notes/release/app.contract"];

pub(crate) const PORT: &str = "this target cannot open the origin collection";

pub(crate) fn port(d: &exact_diag::Diagnostic) -> bool {
    d.id == "web.input-invalid" && d.message.starts_with(PORT)
}

pub(crate) fn unpublished(source: &Path) -> Option<&'static str> {
    UNPUBLISHED
        .iter()
        .any(|name| Path::new(name) == source)
        .then_some("the web build cannot open an account partition")
}
