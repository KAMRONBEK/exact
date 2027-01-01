//! Select and validate the local transfer presenter from the decoded plan.
use super::*;
use exact_kernel_style::control::file_filter;
use exact_plan::EventKind::*;

fn local_type(name: &str) -> bool {
    name.strip_prefix("x-exact/").is_some_and(|suffix| {
        !suffix.is_empty()
            && suffix
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-._+".contains(&b))
    })
}

/// The lists that the compiler writes. A package can hold any other text.
fn file_types(list: &str) -> bool {
    let token = |t: &str| t.eq_ignore_ascii_case("files") || file_filter(t);
    exact_core_plan::file_drop_filter(list) && list.split(',').map(str::trim).all(token)
}

/// Why no presenter with transfers fits the app.
pub(super) fn refusal(p: &Plan) -> &'static str {
    if interactions(p, false).motion {
        "A Linux window with gestures, transitions, animations or transforms cannot drag. Remove them from the Linux entry, or remove the drag sources and drop targets."
    } else {
        "A Linux window cannot drag in an app with a collection, a document store, compiled app code, native modules, live activities, signed updates without `dataActor`, server regions or a game. Remove the drag sources and drop targets from the Linux entry, and move the item with a button."
    }
}

impl Provider {
    /// Whether a link of this presenter can drag the files that app.ts saves.
    pub fn drags_app_files(self) -> bool {
        match self {
            #[cfg(feature = "script")]
            Self::DataTransfer(DataWindow::ScriptHttp) => true,
            #[cfg(feature = "data-actor")]
            Self::ScriptActor => true,
            _ => false,
        }
    }

    /// Whether this presenter has drag sources, and not only targets for files.
    pub(super) fn drags(self, app: &App) -> bool {
        match self {
            Self::Transfer | Self::DataTransfer(_) => true,
            #[cfg(feature = "data-actor")]
            Self::ScriptActor => !app.has_app_code(),
            _ => false,
        }
    }
}

/// The packager writes `fs.read` lines, and only for the presenter that opens app files.
pub(super) fn check_reads(app: &App, p: &Plan) -> Result<(), String> {
    use exact_grants::{Grant, GrantSet};
    if !app.provider(p).drags_app_files()
        || !p
            .bindings
            .iter()
            .any(|b| exact_core_plan::BindingKey::is_prop(&b, PropId::TransferFiles))
    {
        return Err(format::DRAG_READS.into());
    }
    let grants = GrantSet::parse(&app.drag_reads)
        .map_err(|e| format!("damaged `fs.read` lines of a Linux drag: {e}"))?;
    if grants
        .iter()
        .any(|grant| !matches!(grant, Grant::FsRead(_)))
    {
        return Err("A Linux drag takes only `fs.read` lines".into());
    }
    Ok(())
}

pub(super) fn validate(p: &Plan, drops_only: bool) -> Result<(), String> {
    use PropId::*;
    let mut offer = false;
    // The targets for cards, the targets for files, and the other listeners.
    let (mut cards, mut imports, mut listens) = (false, false, false);
    for node in p.nodes.iter() {
        let kind = NodeType::from_wire(node.node_type);
        let prop = |key: PropId| {
            node.bindings
                .iter()
                .map(|i| p.binding(i))
                .find(|b| b.kind == BindingKind::Prop && b.id == key as u16)
        };
        let handles = |event| node.handlers.iter().any(|i| p.handler(i).event == event);
        for key in [TransferType, DropAccept] {
            if let Some(b) = prop(key) {
                let admitted =
                    |name: &str| local_type(name) || key == DropAccept && file_types(name);
                if !exact_core_plan::literal_value(p, &b)
                    .is_some_and(|v| v.as_str().is_some_and(admitted))
                {
                    return Err(match key {
                        DropAccept => DROP_REPAIR.into(),
                        _ => "On Linux, a transfer type is one literal type of your app, such as `x-exact/card`".into(),
                    });
                }
            }
        }
        if prop(Springload).is_some()
            && (kind != Some(NodeType::Pressable) || prop(Href).is_none() || p.router.is_none())
        {
            return Err("Linux spring loading needs a link and an app router".into());
        }
        let draggable = prop(Draggable).is_some();
        let shape = prop(LiftInset).is_some();
        let background = prop(LiftBackground);
        if shape != prop(LiftRadius).is_some() || ((shape || background.is_some()) && !draggable) {
            return Err("Linux lift styles need a draggable link and both shape lengths".into());
        }
        if let Some(b) = background {
            if !exact_core_plan::literal_value(p, &b).is_some_and(|v| {
                v.as_str()
                    .and_then(exact_core_plan::native_tables::LiftBackground::parse)
                    .is_some()
            }) {
                return Err("Use a literal lift background role, auto or transparent".into());
            }
        }
        let text = prop(TransferText);
        let html = prop(TransferHtml);
        let pictures = prop(TransferPictures).is_some();
        let files = prop(TransferFiles).is_some();
        let names = prop(TransferNames).is_some();
        let typed = prop(TransferType).is_some();
        let data = prop(TransferData).is_some();
        let effect = prop(TransferEffect);
        let card =
            text.is_some() || html.is_some() || pictures || typed || data || effect.is_some();
        // A typed item without a public form never leaves the session.
        let private = typed && data && text.is_none() && html.is_none() && !pictures;
        if draggable || card || files || names || handles(Dragstart) || handles(Dragend) {
            if drops_only {
                return Err("A Linux query window takes external file drops. Remove drag sources from this entry.".into());
            }
            if kind != Some(NodeType::Pressable) || prop(Href).is_none() || !draggable {
                return Err("Linux drag sources need a draggable link".into());
            }
            if files || names {
                if card || !(files && names) {
                    return Err("Linux photo collections require only files and names".into());
                }
            } else {
                if effect.is_some() && !private {
                    return Err("On Linux only an item without public data can move".into());
                }
                if !private && (text.is_none() || (pictures && html.is_none()) || typed != data) {
                    return Err("Linux cards require text, HTML for pictures and paired local type and data".into());
                }
                for b in [text, html].into_iter().flatten() {
                    if exact_core_plan::literal_value(p, &b)
                        .is_some_and(|v| v.as_str().is_none_or(|s| s.contains('\0')))
                    {
                        return Err("Linux drag text and HTML must be strings without NUL".into());
                    }
                }
            }
            offer = true;
        }
        let accept = prop(DropAccept);
        let takes_files = accept.as_ref().is_some_and(|b| {
            exact_core_plan::literal_value(p, b).is_some_and(|v| v.as_str().is_some_and(file_types))
        });
        let accepts = accept.is_some();
        imports |= takes_files;
        cards |= accepts && !takes_files;
        listens |= handles(Dragenter) || handles(Dragover) || handles(Dragleave);
        if accepts != handles(Drop) || (!accepts && prop(DropReject).is_some()) {
            return Err("Linux drop targets need dropAccept and a drop handler".into());
        }
        if (accepts || handles(Dragenter) || handles(Dragover) || handles(Dragleave))
            && !matches!(
                kind,
                Some(NodeType::View | NodeType::Pressable | NodeType::ScrollView | NodeType::List)
            )
        {
            return Err("Linux drop listeners need a container, link, scroll view or list".into());
        }
    }
    if !offer && (cards || listens && !imports) {
        return Err("On Linux, a drop target for a type of your app needs a drag source in the same app. A target for files, such as `dropAccept=\"image/*\"`, needs none.".into());
    }
    Ok(())
}
