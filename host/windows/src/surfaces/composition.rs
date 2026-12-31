use super::*;

#[derive(Default)]
pub(crate) struct Update {
    pub result: Option<String>,
    pub draft: Option<String>,
    pub attributes: Vec<u8>,
    pub cursor: usize,
    pub end: bool,
}

#[derive(Default)]
pub(super) struct Text {
    focus: Option<Arc<()>>,
    drafting: bool,
    pub enabled: bool,
    pub caret: [f32; 3],
    pub area: [i32; 3],
}

impl Text {
    pub(super) fn place(&mut self, x: i32, y: i32, (sx, sy): (f32, f32)) {
        let [x0, y0, h] = self.caret;
        let [left, top, height] = [x0 * sx, y0 * sy, h * sy].map(|v| v.round() as i32);
        self.area = [x.saturating_add(left), y.saturating_add(top), height.max(1)];
    }
}

impl Live {
    pub(super) fn accepts_text(&mut self, enabled: bool) {
        if enabled {
            self.text.get_or_insert_with(Default::default).enabled = true;
        } else if self.typing() {
            self.cancel();
            // The drawer reports the caret only when it moves.
            self.text.as_mut().unwrap().enabled = false;
        }
    }

    pub(super) fn typing(&self) -> bool {
        self.text.as_ref().is_some_and(|t| t.enabled)
    }

    pub(super) fn cancel(&mut self) {
        if let Some(text) = self.text.as_mut() {
            text.focus = None;
            if std::mem::take(&mut text.drafting) {
                self.inbox.push(Pass::Commit(String::new()));
            }
        }
    }

    pub(super) fn compose(&mut self, update: Update) {
        let Some(text) = self.text.as_mut().filter(|t| self.focused && t.enabled) else {
            return;
        };
        // A single conversion can commit a prefix and leave a new draft.
        if let Some(result) = update.result.filter(|s| !s.is_empty() || text.drafting) {
            text.drafting = false;
            self.inbox.push(Pass::Commit(result));
        }
        if let Some(draft) = update.draft.filter(|s| !s.is_empty()) {
            text.drafting = true;
            self.inbox
                .push(mark(draft, &update.attributes, update.cursor));
        } else if update.end && std::mem::take(&mut text.drafting) {
            self.inbox.push(Pass::Commit(String::new()));
        }
    }
}

// IMM marks the target clause with ATTR_TARGET_CONVERTED or ATTR_TARGET_NOTCONVERTED.
fn mark(draft: String, attributes: &[u8], cursor: usize) -> Pass {
    let len = draft.encode_utf16().count();
    if attributes.len() == len {
        let mut start = 0;
        let mut selected = None;
        for run in attributes.chunk_by(|a, b| a == b) {
            let end = start + run.len();
            if matches!(run[0], 1 | 3) {
                selected = Some([start, end]);
                if cursor <= end {
                    break;
                }
            }
            start = end;
        }
        if let Some(range) = selected {
            let range = range.map(|offset| {
                let trailing = matches!(draft.encode_utf16().nth(offset), Some(0xdc00..=0xdfff));
                (offset - usize::from(trailing)) as u32
            });
            if range != [0, len as u32] {
                return Pass::Marked(draft, range);
            }
        }
    }
    Pass::Draft(draft)
}

#[derive(Clone)]
pub(crate) struct Target {
    pub focus: Arc<()>,
    pub area: [i32; 3],
}

#[cfg(any(windows, test))]
pub(crate) fn changed(old: Option<&Target>, next: Option<&Target>) -> bool {
    match (old, next) {
        (Some(a), Some(b)) => !Arc::ptr_eq(&a.focus, &b.focus),
        (None, None) => false,
        _ => true,
    }
}

impl PartialEq for Target {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.focus, &other.focus) && self.area == other.area
    }
}

impl Canvases {
    #[cfg(feature = "authored-tests")]
    pub(crate) fn composing(&self) -> bool {
        self.live
            .iter()
            .any(|l| l.text.as_ref().is_some_and(|t| t.drafting))
    }

    pub(crate) fn target(&mut self) -> Option<Target> {
        let text = self
            .live
            .iter_mut()
            .find(|l| l.focused && l.typing())?
            .text
            .as_mut()?;
        Some(Target {
            focus: text.focus.get_or_insert_with(Default::default).clone(),
            area: text.area,
        })
    }

    pub(crate) fn edit(&mut self, focus: &Arc<()>, update: Update) {
        if let Some(live) = self.live.iter_mut().find(|live| {
            live.text
                .as_ref()
                .and_then(|t| t.focus.as_ref())
                .is_some_and(|f| Arc::ptr_eq(f, focus))
        }) {
            live.compose(update);
        }
    }
}

#[test]
fn marks_start_at_utf16_boundaries() {
    let marked = mark("🗾本".into(), &[2, 1, 2], 1);
    assert!(matches!(marked, Pass::Marked(_, [0, 2])), "{marked:?}");
    let marked = mark("日🗾".into(), &[1, 1, 2], 1);
    assert!(matches!(marked, Pass::Marked(_, [0, 1])), "{marked:?}");
}

#[test]
fn caret_at_the_end_of_a_target_keeps_that_clause() {
    let marked = mark("日本語".into(), &[1, 2, 3], 1);
    assert!(matches!(marked, Pass::Marked(_, [0, 1])), "{marked:?}");
}

#[test]
fn repeated_detach_does_no_work() {
    assert!(!changed(None, None));
}
