//! Writes a node and its descendants, and the rows that a baked list window places.
use super::{open, unsupported, Context, OpenElement, Page};
use crate::events::Template;
use crate::list_window::Widget;
use crate::sanitize::escape;
use exact_core_engine::style_snapshot::SsrOccurrence::{Component, Fill, Row};
use exact_core_engine::SsrNode;
use exact_diag::Diagnostic;
use exact_kernel_style::PropId;
use std::collections::BTreeMap;

pub(super) fn emit(
    node: SsrNode<'_>,
    index: usize,
    page: &mut Page,
    context: &mut Context<'_>,
    collect_links: bool,
    interactive: bool,
    position: Option<(Widget, usize, usize)>,
) {
    let start = context.path.len();
    if context.census.development {
        use std::fmt::Write;
        if start != 0 {
            context.path.push('/');
        }
        write!(context.path, "{index}").unwrap();
    }
    if let Err(d) = emit_checked(node, page, context, collect_links, interactive, position) {
        let runner = context.runner;
        if let Some(site) = runner.view_site(node.id) {
            let site = site.0;
            let message = d
                .message
                .strip_prefix(&format!("Node {site} needs "))
                .unwrap_or(&d.message);
            context.census.refuse(format!("node:{site}"), message);
        } else {
            let parent = |node: &SsrNode<'_>| node.parent.and_then(|id| runner.view_node(id));
            let site = std::iter::successors(parent(&node), parent)
                .find_map(|ancestor| runner.view_site(ancestor.id));
            context.census.refuse_unmapped_node(site, *d);
        }
        for (index, child) in node.child_nodes().enumerate() {
            emit(
                child,
                index,
                page,
                context,
                collect_links,
                interactive,
                None,
            );
        }
    }
    context.path.truncate(start);
}

fn emit_checked(
    node: SsrNode<'_>,
    page: &mut Page,
    context: &mut Context<'_>,
    collect_links: bool,
    interactive: bool,
    position: Option<(Widget, usize, usize)>,
) -> Result<(), Box<Diagnostic>> {
    let Some(OpenElement {
        close,
        collect_links,
        interactive,
        label,
        saved_preloads,
        literal_press,
        enabled,
        window,
    }) = open(node, page, context, collect_links, interactive, position)?
    else {
        return Ok(());
    };
    if let Some(window) = window.filter(|_| context.live) {
        emit_window(node, page, context, collect_links, interactive, window)?;
        page.html.push_str(&close);
        return Ok(());
    }
    let outer = page.disabled_fieldset;
    let disabled = node.props.str(PropId::SemanticTag) == Some("fieldset")
        && node.props.bool(PropId::Disabled) == Some(true);
    let mut saw_legend = false;
    let items = window.is_some_and(|w| w.section_spacing.is_none());
    let widget = window.and_then(|w| w.widget);
    let total = widget
        .and_then(|_| context.runner.collection(node.id))
        .map_or(0, |c| c.count);
    for (index, child) in node.child_nodes().enumerate() {
        if label {
            page.html
                .push_str(&escape(child.props.str(PropId::Text).unwrap_or("")));
            continue;
        }
        if disabled {
            let exempt = !saw_legend && child.props.str(PropId::SemanticTag) == Some("legend");
            saw_legend |= exempt;
            page.disabled_fieldset = outer || !exempt;
        }
        // A complete static list needs item roles, but no rail or script to place its rows.
        page.html.push_if(
            items,
            if widget.is_some() {
                r#"<div role="none">"#
            } else {
                r#"<div role="listitem">"#
            },
        );
        emit(
            child,
            index,
            page,
            context,
            collect_links,
            interactive,
            widget.map(|w| (w, index + 1, total)),
        );
        page.html.push_if(items, "</div>");
    }
    page.disabled_fieldset = outer;
    if let Some(len) = saved_preloads {
        page.hero_preloads.truncate(len);
    }
    page.html.push_str(&close);
    if let Some(script) = literal_press {
        page.inline_press |= enabled && !script.is_empty();
        page.has_inline_script |= !script.is_empty();
        page.html.push_str(&script);
    }
    Ok(())
}

fn emit_window(
    node: SsrNode<'_>,
    page: &mut Page,
    context: &mut Context<'_>,
    collect_links: bool,
    interactive: bool,
    window: crate::list_window::Window,
) -> Result<(), Box<Diagnostic>> {
    let runner = context.runner;
    let collection = runner
        .collection(node.id)
        .ok_or_else(|| unsupported("A baked window needs its list snapshot"))?;
    let total = collection.count;
    if total == 0 {
        return Ok(());
    }
    let gap = window
        .section_spacing
        .map(|(n, _)| format!(";--exact-section-top:{n}px"))
        .unwrap_or_default();
    page.html.push_str(&format!(
        "<div data-k=\"window-rail\" style=\"position:relative;overflow-anchor:none;flex:none;height:{}px{gap}\">",
        total as f64 * window.pitch
    ));
    let mut occurrences = BTreeMap::new();
    let limit = window.cold_count(collection);
    for row in collection.rows.iter().take_while(|row| row.index < limit) {
        page.window_baked = true;
        let index = row.index;
        let child = runner
            .view_node(row.root)
            .ok_or_else(|| unsupported("A baked row needs its authored root"))?;
        let key = runner
            .view_occurrences(child.id)
            .rev()
            .find_map(|step| match step {
                Row(_, key, _) => Some(crate::resource::row_key(key)),
                Component(_) | Fill(..) => None,
            })
            .ok_or_else(|| unsupported("A baked row needs its item key"))?;
        let ordinal = occurrences.entry(key.clone()).or_insert(0);
        let position = index + 1;
        let attrs = if window.widget.is_some() {
            format!(r#"role="none" data-window-pos="{position}""#)
        } else if window.section_spacing.is_some() {
            format!(r#"data-section-pos="{position}""#)
        } else {
            format!(r#"role="listitem" aria-posinset="{position}" aria-setsize="{total}""#)
        };
        page.html.push_str(&format!(
            r#"<div {attrs} data-window-item="{}:{ordinal}""#,
            escape(&key),
        ));
        *ordinal += 1;
        if !window.measured {
            page.html.push_str(&format!(
                " style=\"position:absolute;inset-inline:0;top:{}px\"",
                index as f64 * window.pitch,
            ));
        } else if crate::list_window::contains_margin(child) {
            page.html.push_str(" style=\"display:flow-root\"");
        }
        page.html.push('>');
        emit(
            child,
            index,
            page,
            context,
            collect_links,
            interactive,
            window.widget.map(|w| (w, position, total)),
        );
        page.html.push_str("</div>");
    }
    page.html.push_str("</div>");
    Ok(())
}
