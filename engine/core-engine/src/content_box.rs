//! What the layout made of an element: its content box for `resize`, and whether its text is cut for
//! `truncationchange`.
use super::*;
#[cfg(any(exact_geometry_observers, feature = "box-sizes"))]
use exact_core::scene_delta::TextNode;

/// The left, top, width and height of the content box, from the corner of the padding box.
#[cfg(any(exact_geometry_observers, feature = "box-sizes"))]
pub(crate) fn measure(core: &exact_core::CoreSession, row: &TextNode) -> [f32; 4] {
    let [_, _, width, height] = core.host_frame(row);
    let [top, right, bottom, left] = core
        .layout_driver()
        .map(|layout| layout.scroll_padding(row.id).0)
        .unwrap_or_default()
        .map(|v| v as f32 / 64.);
    let [bt, br, bb, bl] = core
        .computed_style(row.id)
        .map(|style| style.layout_border())
        .unwrap_or_default();
    [
        left,
        top,
        (width - left - right - bl - br).max(0.),
        (height - top - bottom - bt - bb).max(0.),
    ]
}

/// The width, the height and a `DOMRectReadOnly`.
#[cfg(any(exact_geometry_observers, feature = "box-sizes"))]
pub(crate) fn arguments(content: [f32; 4]) -> [Value; 3] {
    let [x, y, w, h] = content.map(f64::from);
    let rect = [x, y, w, h, y, x + w, y + h, x].map(Value::Number);
    [
        Value::Number(w),
        Value::Number(h),
        Value::record(rect.into()),
    ]
}

/// What each text with a `truncationchange` action was last told, by node and generation.
#[cfg(feature = "text-cuts")]
#[derive(Default)]
pub struct Cuts {
    /// The scene in which every text has heard its answer.
    scene: Option<(u64, u64)>,
    told: std::collections::HashMap<(u32, u32), bool>,
}

#[cfg(feature = "text-cuts")]
impl Cuts {
    /// A host whose app has no such action keeps nothing.
    pub fn of(plan: &Plan) -> Option<Box<Self>> {
        let mut handlers = plan.handlers.iter();
        handlers
            .any(|h| h.event == EventKind::Truncationchange)
            .then(Box::default)
    }

    /// The texts of `scene` that have to hear whether they are cut, in document order. Tell each
    /// with [`CoreEngine::terminal_truncation`] and note it with [`Cuts::tell`]. An action can
    /// change the scene. The texts after it are due again in the next one.
    pub fn due<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>(
        &mut self,
        engine: &CoreEngine<DATA, EDITS, ROUTES, SELECT>,
        scene: &exact_scene::Snapshot,
    ) -> Vec<((u32, u32), bool)> {
        let shown = Some((scene.header.session, scene.header.revision));
        if self.scene == shown {
            return Vec::new();
        }
        let texts = engine.observers(scene, EventKind::Truncationchange);
        let mut last = std::mem::take(&mut self.told);
        let mut due = Vec::new();
        for text in texts {
            let told = last.remove(&text);
            if let Some(told) = told {
                self.told.insert(text, told);
            }
            let cut = engine.text_is_cut(text.0);
            due.extend(cut.filter(|&cut| told != Some(cut)).map(|cut| (text, cut)));
        }
        if due.is_empty() {
            self.scene = shown;
        }
        due
    }

    pub fn tell(&mut self, text: (u32, u32), cut: bool) {
        self.told.insert(text, cut);
    }
}

/// What each element with a `resize` action was last told, by node and generation.
#[cfg(feature = "box-sizes")]
#[derive(Default)]
pub struct Sizes {
    /// The scene in which every element has heard its size.
    scene: Option<(u64, u64)>,
    told: std::collections::HashMap<(u32, u32), [f32; 2]>,
}

#[cfg(feature = "box-sizes")]
impl Sizes {
    /// A host whose app has no such action keeps nothing.
    pub fn of(plan: &Plan) -> Option<Box<Self>> {
        let mut handlers = plan.handlers.iter();
        handlers
            .any(|h| h.event == EventKind::Resize)
            .then(Box::default)
    }

    /// The elements of `scene` whose content box has a size that they have not heard, in document
    /// order. Tell each with [`CoreEngine::terminal_resize`] and note it with [`Sizes::tell`]. An
    /// action can change the scene. The elements after it are due again in the next one.
    pub fn due<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>(
        &mut self,
        engine: &CoreEngine<DATA, EDITS, ROUTES, SELECT>,
        scene: &exact_scene::Snapshot,
    ) -> Vec<(u32, u32)> {
        let shown = Some((scene.header.session, scene.header.revision));
        if self.scene == shown {
            return Vec::new();
        }
        let mut last = std::mem::take(&mut self.told);
        let mut due = Vec::new();
        for element in engine.observers(scene, EventKind::Resize) {
            let told = last.remove(&element);
            if let Some(told) = told {
                self.told.insert(element, told);
            }
            let now = engine.content_size(element.0);
            due.extend(now.filter(|&now| told != Some(now)).map(|_| element));
        }
        if due.is_empty() {
            self.scene = shown;
        }
        due
    }

    /// Call it after the element's action. An action that sizes its own element through state does
    /// not hear of that, or it could run forever. What a reply changes later is a new size.
    pub fn tell<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>(
        &mut self,
        engine: &CoreEngine<DATA, EDITS, ROUTES, SELECT>,
        element: (u32, u32),
    ) {
        if let Some(size) = engine.content_size(element.0) {
            self.told.insert(element, size);
        }
    }
}

#[cfg(feature = "text-cuts")]
impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// Whether the app has an action for `event`. A host without one asks nothing else here.
    pub fn hears(&self, event: EventKind) -> bool {
        self.plan.handlers.iter().any(|h| h.event == event)
    }

    /// The node and generation of each element of `scene` with an action for `event`, in document
    /// order.
    pub fn observers(&self, scene: &exact_scene::Snapshot, event: EventKind) -> Vec<(u32, u32)> {
        let Some(session) = self.session.as_ref() else {
            return Vec::new();
        };
        let reader = session.reader();
        self.mounted_slots(&reader)
            .filter(|&slot| session.handler(slot, event).is_some())
            .filter_map(|slot| {
                let node = reader.number(slot)?;
                Some((node, scene.item(node)?.node.generation))
            })
            .collect()
    }

    /// Whether the current layout cuts words from a text. A text that is not displayed is not cut.
    pub fn text_is_cut(&self, node: u32) -> Option<bool> {
        let (session, slot) = self.mounted_node(node)?;
        Some(session.core().layout_driver()?.cuts_text(slot))
    }

    /// Tell a text's `truncationchange` action whether the text is cut.
    pub fn terminal_truncation(&mut self, node: u32) -> Result<(), String> {
        let Some(cut) = self.text_is_cut(node) else {
            return Ok(());
        };
        let args = [Value::Bool(cut)];
        self.companion_dispatch(node, EventKind::Truncationchange, None, &args)
    }

    /// The left, top, width and height of the content box in the current layout.
    #[cfg(feature = "box-sizes")]
    pub fn content_box(&self, node: u32) -> Option<[f32; 4]> {
        let (session, slot) = self.mounted_node(node)?;
        let row = session.reader().get(slot)?;
        Some(measure(session.core(), &row))
    }

    #[cfg(feature = "box-sizes")]
    fn content_size(&self, node: u32) -> Option<[f32; 2]> {
        let [_, _, width, height] = self.content_box(node)?;
        Some([width, height])
    }
}
