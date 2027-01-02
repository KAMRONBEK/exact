//! The script of the page's windowed lists, from the facts of their plan.

use super::*;

#[derive(Default)]
pub(crate) struct Adoption<'a> {
    pub publication: Option<&'a crate::viewport_list::Adoption>,
    pub continued: bool,
    pub cold: bool,
    pub artwork: bool,
}

const SCROLL_TO: &str = "/*either-port{*/{if(port===node)node.scrollTo({top:offset/*padded{*/+(state.inset??0)/*}else{*//*}padded*/,behavior:'instant'});else window.scrollTo({top:scrollY+rail.getBoundingClientRect().top+offset,behavior:'instant'});}/*}else{*//*document-port{*/window.scrollTo({top:scrollY+rail.getBoundingClientRect().top+offset,behavior:'instant'});/*}else{*/node.scrollTo({top:offset/*padded{*/+(state.inset??0)/*}else{*//*}padded*/,behavior:'instant'});/*}document-port*//*}either-port*/";
/// Reads an unbuilt row from a copy, and drops the values that only the copy holds.
pub(crate) const PREVIEW: &str = "/*lazy{*//*scoped{*/if(row._w){const probe={};row=row._r||windowResolve(probe,{...row});if(probe._windowScope)scopeRetire(probe._windowScope,null);}/*}else{*/if(row._w)row=row._r||windowResolve(null,{...row});/*}scoped*//*}else{*//*}lazy*/";

/// Keeps the first and last rows mounted while the reader is within the margin of their edge.
fn edge_pins(selection: Selection) -> Result<String, String> {
    let uniform_margin = selection.margin.and_then(EdgeMargin::uniform);
    let (read, [before, after]) = match uniform_margin {
        Some(margin) => ("", margin.expressions("height")),
        None => (
            "const [before,after]=listEdgeMargins(node,height);",
            ["before".into(), "after".into()],
        ),
    };
    let nearby = format!("offsetAt(last)<offset+height+{after}");
    let nearby = if selection.measured_end {
        let seen = format!("state.near?.(height,{after})");
        if before == "0" && after == "0" {
            seen
        } else if uniform_margin.is_none() {
            format!("(({before}>0||{after}>0)&&{nearby}||{seen})")
        } else {
            format!("({nearby}||{seen})")
        }
    } else {
        nearby
    };
    crate::control_emission::parts(
        include_str!("../list-window-edge.js"),
        &[
            ("margins", read),
            (
                "leading-edge",
                &optional(selection.start, || {
                    format!("if(first>0&&node._startQueue&&offsetAt(1)>offset-({before})&&!pins.includes(0))pins.push(0);")
                }),
            ),
            (
                "trailing-edge",
                &optional(selection.end, || {
                    format!("if(last>=end&&node._edgeQueue&&{nearby}&&!pins.includes(last))pins.push(last);")
                }),
            ),
        ],
    )
}

#[allow(
    clippy::too_many_arguments,
    reason = "Runtime flags mirror emission facts."
)]
pub(crate) fn runtime(
    development: bool,
    (record_scroll, keep_heights): (bool, bool),
    route_links: bool,
    selection: Selection,
    after_scroll: bool,
    adoption: Adoption,
    retained: bool,
    (intersection, held): (bool, bool),
    (scoped, qualified_keys, scoped_ids, suffix): (bool, bool, bool, bool),
) -> Result<String, String> {
    let kept = keep_heights && selection.estimated;
    let publication = adoption.publication;
    let staged = publication.is_some_and(|a| a.window);
    let either_port = selection.document && selection.element;
    let either_extent = selection.proven && selection.estimated;
    let pinned = selection.pins || selection.edge_margin || selection.goals;
    let images = selection.images && selection.lazy;
    let mut source = String::from(include_str!("../list-window.js"));
    // A slot that the first script made or adopted has a key. Its published item can be stale.
    let baked = publication.is_some();
    source.push_if(baked, include_str!("../list-window-baked.js"));
    // A development host finds a row by its key (`revealRow`).
    let keyed = development || baked || selection.scroll || selection.keep;
    source.push_if(keyed, include_str!("../list-window-item.js"));
    source.push_if(selection.scroll, include_str!("../list-window-scroll.js"));
    source.push_if(selection.keep, include_str!("../list-window-keep.js"));
    let shares = selection.shares || selection.shares_down;
    let exact = shares || selection.snaps;
    for (selected, part) in [
        (exact, include_str!("../list-window-exact.js")),
        (selection.snaps, include_str!("../list-window-snap.js")),
        (selection.loose, include_str!("../list-window-loose.js")),
    ] {
        // In the other parts these choices contain `exact`, so they come after it below.
        let part = select(
            part,
            &[
                ("across", selection.across),
                ("holds-end", selection.holds_end),
            ],
        );
        source.push_if(selected, &part);
    }
    source.push_if(selection.leftward, include_str!("../list-window-turn.js"));
    source.push_if(selection.holds_end, include_str!("../list-window-end.js"));
    if selection.lazy {
        source.push_str(include_str!("../list-window-lazy.js"));
        source.push_if(selection.recycle, include_str!("../list-window-reuse.js"));
        source.push_if(selection.pages, include_str!("../list-window-pages.js"));
        source.push_if(selection.images, include_str!("../list-window-images.js"));
    }
    source.push_if(record_scroll, include_str!("../list-window-anchor.js"));
    if selection.edge_margin {
        source.push_str(&edge_pins(selection)?);
    }
    // Searches copies of unmounted rows, including stubs inside another list.
    source.push_if(
        selection.fragments,
        include_str!("../list-window-fragment.js"),
    );
    source.push_if(
        selection.estimated,
        include_str!("../list-window-measured.js"),
    );
    for (hook, body) in [
        ("/*list.scroll-to*/", SCROLL_TO),
        ("/*list.preview*/", PREVIEW),
        ("/*list.native-link*/", crate::routes::NATIVE_LINK),
        ("/*list.style*/", crate::mutation::BIND_STYLE),
        (
            "/*list.key-budget*/",
            &exact_plan::strings::MAX_STRING.to_string(),
        ),
    ] {
        source = source.replace(hook, body);
    }
    // A choice stands before each one that contains it. An `either-` choice reads a row's own
    // setting on a page with lists of both kinds.
    let source = select(
        &source,
        &[
            ("loose", selection.loose),
            ("shares", shares),
            ("snaps", selection.snaps),
            ("exact", exact),
            ("lazy-items", selection.lazy),
            ("widgets", selection.widgets),
            ("section-headers", selection.section_headers),
            ("section-gaps", selection.section_gaps),
            ("sections", selection.sections),
            ("held-rows", held),
            ("section-roles", selection.project_sections),
            ("work", development),
            ("glides", selection.glides),
            ("marks", selection.marks),
            ("padded", selection.padded || selection.loose),
            ("artwork", adoption.artwork),
            ("cold", adoption.cold),
            ("staged", staged),
            // Until the first frame, the adopted rows can be anywhere in the list.
            ("keeps-baked", staged || adoption.continued),
            ("baked", baked),
            ("reach", selection.reach),
            ("continued", adoption.continued),
            ("retained", retained),
            ("intersection", intersection),
            ("route-links", route_links),
            ("scoped", scoped),
            ("suffix", suffix),
            ("scoped-ids", scoped_ids),
            ("qualified", qualified_keys),
            ("indexed", selection.indexed),
            ("lazy-scopes", selection.lazy && scoped),
            ("lazy", selection.lazy),
            ("fresh", kept && selection.measured_reach),
            (
                "either-items",
                selection.patch_items && selection.literal_items,
            ),
            ("row-content", selection.row_content),
            ("height-field", selection.height_field),
            ("pages", selection.pages),
            ("discovers", !development && selection.lazy),
            ("embed-presenter", selection.embedded_presenter),
            ("presented", selection.presented),
            ("covered", selection.covered),
            ("document-port", selection.document),
            ("either-port", either_port),
            ("document-kept-port", selection.measured_document),
            (
                "either-kept-port",
                selection.measured_element && selection.measured_document,
            ),
            ("either-extent", either_extent),
            ("proven", selection.proven),
            ("variable-estimate", selection.variable_estimate),
            ("direct-width", kept && !either_port),
            (
                "saves-height",
                selection.reach || selection.measured_element,
            ),
            ("fragment-children", selection.fragment_children),
            ("landing", selection.fragments || selection.options),
            ("fragments", selection.fragments),
            ("either-images", images && selection.no_images),
            ("images", images),
            (
                "either-rows",
                selection.image_rows && selection.no_image_rows,
            ),
            ("window-image", selection.image_rows),
            ("scroll-keys", selection.end_keys || selection.glides),
            ("end-keys", selection.end_keys),
            ("window-element", selection.measured_element),
            ("either-recycle", selection.no_recycle),
            (
                "literal-items",
                selection.literal_items || !selection.patch_items,
            ),
            ("either-pins", selection.unpinned),
            ("pins", selection.pins),
            ("patch-items", selection.patch_items),
            // A refused turn binds only the published slots. A frame would
            // evaluate additional rows after the restored preference returns.
            ("restores", publication.is_some_and(|a| a.restore_window)),
            // A newly built subtree can receive a focus command as soon as the turn mounts it.
            ("keep", selection.keep),
            (
                "either-margin",
                selection.edge_margin && selection.no_edge_margin,
            ),
            ("margin", selection.edge_margin),
            (
                "enters",
                selection.edge_margin || selection.keep || selection.goals,
            ),
            (
                "leads",
                selection.keep || selection.goals || selection.start && selection.edge_margin,
            ),
            ("pinned", pinned),
            ("goals", selection.goals),
            ("start", selection.start),
            // A retained key must move inside the last index unless the list grows.
            // Remember the transition here; two accepted turns can precede one band.
            ("end", selection.end),
            ("after-scroll", after_scroll && selection.scroll),
            ("scroll", selection.scroll),
            ("holds-end", selection.holds_end),
            ("measured", selection.estimated),
            ("options", selection.options),
            // Until the reader moves or edits the list, measurements respect a pixel-only restore.
            ("recorded", record_scroll),
            ("window-kept", kept),
            ("across", selection.across),
            ("resize-pitch", selection.resize_pitch),
            (
                "sized",
                selection.sections || selection.across || selection.height_field,
            ),
            ("reuses", kept || selection.across),
            // A measured end distinguishes retreat from forward travel. The rail's
            // gesture owner only reads whether scrolling is active.
            // Back can restore a position without a scroll event. Until the first event,
            // the band's position is where the next gesture starts.
            ("measured-end", selection.measured_end),
            ("recycle", selection.recycle),
            ("scroll-events", selection.estimated || selection.scroll),
        ],
    );
    let mut source = turned(source, selection.across);
    if selection.shares {
        source.patch(
            "width:max-content;left:'",
            "width:'+(state.share?state.pitch-state.gap+'px':'max-content')+';left:'",
        )?;
    }
    if selection.shares_down {
        if !selection.across {
            source = source.replace("windowSlotStyle(", "windowSlotStyle(state,");
        }
        let down = if selection.across {
            "state.share&&!state.across"
        } else {
            "state.share"
        };
        source.patch(
            "+top+'px';",
            &format!("+top+'px'+({down}?';height:'+state.pitch+'px':'');"),
        )?;
    }
    let source = mirrored(source, selection.leftward);
    if development {
        return Ok(source);
    }
    // Only the runtime templates and their fixed parts enter this fragment.
    let mut release = String::with_capacity(source.len());
    for line in source.lines().map(str::trim) {
        if !line.is_empty() && !line.starts_with("//") {
            release.push_str(line);
            release.push('\n');
        }
    }
    Ok(release)
}
