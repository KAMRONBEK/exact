//! Which elements take what another application drags (LLP 1263.003).
use super::*;

const ACCEPT: &str =
    "On Windows give `drop` a literal `dropAccept` of what another application drags: `files`, extensions such as `.csv`, MIME types such as `image/*`, `text/plain` or `text/uri-list`. Windows does not drag an item of your app from one element to another. Put a Move button beside it.";

const ACTION: &str = "Windows reads `dropAccept` only beside a `drop` action. Add `drop`.";

const PLACE: &str =
    "On Windows put `drop`, `dragenter`, `dragover` and `dragleave` on a `view`, `row`, `column`, `button`, `scroll` or `list`, around or beside this element.";

const TARGET: &str =
    "Windows sends `dragenter`, `dragover` and `dragleave` only when an element of the app has `drop`. Add `drop` and `dropAccept` to this element, to one around it or to one inside it.";

pub(super) const REJECT: &str =
    "Windows does not drag an item of your app from one element to another, so `dropReject` has nothing to refuse. Remove it for Windows.";

impl Report<'_> {
    /// Refuse a drop that no drag could reach.
    pub(super) fn drops(&mut self, kind: NodeType, node: &NodesRow, site: AdmissionSite) {
        let handles = |event| exact_core_plan::handles(self.plan, node, event);
        let drop = handles(EventKind::Drop);
        let hears = [
            EventKind::Dragenter,
            EventKind::Dragover,
            EventKind::Dragleave,
        ]
        .into_iter()
        .any(handles);
        let accept =
            exact_core_plan::node_bindings(self.plan, node).find(|b| b.is_prop(PropId::DropAccept));
        let boxes = [
            NodeType::View,
            NodeType::Pressable,
            NodeType::ScrollView,
            NodeType::List,
        ];
        let outside = accept.as_ref().is_some_and(|b| {
            b.direct_text(self.plan)
                .is_some_and(exact_core_plan::outside_drop_filter)
        });
        let why = if (drop || hears) && !boxes.contains(&kind) {
            PLACE
        } else if drop && !outside {
            ACCEPT
        } else if accept.is_some() && !drop {
            ACTION
        } else if hears && !(self.plan.handlers.iter()).any(|h| h.event == EventKind::Drop) {
            TARGET
        } else {
            return;
        };
        self.refuse(why.into(), Some(site));
    }
}
