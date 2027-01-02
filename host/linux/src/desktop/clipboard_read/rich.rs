//! Copy HTML or an address, each with the text that a plain-text field gets.
use crate::providers::{Fields, Json};
use exact_pkg_clipboard::{desktop_html, link_html, WRITE_HTML};
use gtk4::{gdk::ContentProvider, glib::Bytes, prelude::*, Window};

/// Some apps read HTML without a declared encoding as Latin-1.
const UTF8: &str = r#"<meta http-equiv="content-type" content="text/html; charset=utf-8">"#;

pub(super) fn write(parent: &Window, operation: &str, fields: &Fields) -> Result<Json, String> {
    let field = |name| fields.get(name).and_then(Json::as_str);
    let mut offers = Vec::new();
    let (html, text, reply) = if operation == WRITE_HTML {
        let (html, text) = desktop_html(fields)?;
        (Some(html.clone()), text, html.into())
    } else {
        let url = field("url").unwrap_or_default();
        let html = link_html(url, field("title"))?;
        let list = format!("{}\r\n", ascii(url));
        offers.push(("text/uri-list", list));
        (html, url.to_owned(), Json::Null)
    };
    if text.contains('\0') {
        return Err("clipboard text contains a null character".into());
    }
    offers.extend(html.map(|html| ("text/html", format!("{UTF8}{html}"))));
    let mut offers: Vec<_> = offers
        .into_iter()
        .map(|(kind, data)| ContentProvider::for_bytes(kind, &Bytes::from_owned(data)))
        .collect();
    offers.push(ContentProvider::for_value(&text.to_value()));
    let content = ContentProvider::new_union(&offers);
    let written = parent.clipboard().set_content(Some(&content));
    written.map_err(|e| format!("Cannot write the clipboard: {e}"))?;
    Ok(reply)
}

/// A URI list holds ASCII only (RFC 2483, section 5).
fn ascii(url: &str) -> String {
    let mut out = String::with_capacity(url.len());
    for byte in url.bytes() {
        match byte {
            0x80.. => out.push_str(&format!("%{byte:02X}")),
            _ => out.push(byte.into()),
        }
    }
    out
}
