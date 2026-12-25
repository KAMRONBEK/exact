use super::*;
use exact_core::scene_delta::StringProperty;
use exact_core_plan::{geometry_record, input_record};
use exact_scene::selection_payload::SelectionPayload;

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
where
    Self: DataPath,
{
    pub(super) fn dispatch_selection(
        &mut self,
        target: Target,
        kind: EventKind,
        revision: u64,
        raw: &str,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        let scene = self.view.scene.snapshot().header.revision;
        let current = target.revision == scene;
        if !(1..=scene).contains(&target.revision) {
            return Verdict::Dropped;
        }
        let Some(slot) = self.live_native_slot(target, true) else {
            return Verdict::Dropped;
        };
        if kind == EventKind::Input && self.locked_field(slot) {
            return Verdict::Dropped;
        }
        let session = self.session.as_ref().expect("mounted selection");
        // AppKit also posts measurements without a handler and replacement inputs.
        if !cfg!(exact_host_appkit)
            && (kind != EventKind::Selectionchange || session.handler(slot, kind).is_none())
        {
            return Verdict::Dropped;
        }
        let (field, secure) = match self.view.sites.site(session.core(), slot) {
            Some((Kind::Field, site)) => (true, self.is_secure_slot(session, slot, site)),
            Some((Kind::Text, _)) if cfg!(exact_host_appkit) => (false, false),
            _ => return Verdict::Dropped,
        };
        if !current && (kind != EventKind::Selectionchange || !field || secure) {
            return Verdict::Dropped;
        }
        let Some(sample) =
            SelectionPayload::decode(raw, kind == EventKind::Input, field, secure, |rect| {
                geometry_record(Some(rect))
            })
        else {
            return Verdict::AppRefused;
        };
        // The host reports a change once. Its offsets survive a new scene
        // only while the field still contains the reported text.
        if !current {
            let value = session
                .reader()
                .get(slot)
                .and_then(|row| row.properties.string(StringProperty::Value));
            if !sample.changed || !value.is_some_and(|text| text == sample.text) {
                return Verdict::Dropped;
            }
        }
        let measurement = sample.bounds.filter(|_| current).and_then(|rect| {
            let row = session.reader().get(slot)?;
            let id = row.properties.owned(StringProperty::Id).ok()??;
            Some((id, sample.offsets, rect))
        });
        let session = self.session.as_mut().unwrap();
        if !session.observe_selection(revision, target.node, measurement) {
            return Verdict::Dropped;
        }
        if !sample.changed || session.handler(slot, kind).is_none() {
            return Verdict::Accepted;
        }
        let value = Value::str(sample.text);
        let record = if field {
            let input = sample.replacement.map_or("", |_| "insertReplacementText");
            input_record(
                &value,
                false,
                sample.offsets.map(|n| n as usize),
                sample.direction,
                input,
                sample.replacement,
                false,
            )
        } else {
            let [start, end] = sample.offsets.map(|v| Value::Number(v.into()));
            let fragments = Value::list(sample.fragments);
            Value::record(vec![value.clone(), start, end, fragments])
        };
        if kind == EventKind::Input {
            self.deliver_action_args(slot, kind, &[value, record], writes)
        } else {
            self.deliver_action_args(slot, kind, &[record], writes)
        }
    }

    // A user edit is sent once. A newer scene can overtake it while the same
    // editor is still mounted, just as it can overtake a plain text input.
    #[cfg(exact_host_appkit)]
    pub(super) fn dispatch_text_edit(
        &mut self,
        target: Target,
        raw: &str,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        use EventKind::{Input, Selectionchange};
        let scene = self.view.scene.snapshot();
        if !(1..=scene.header.revision).contains(&target.revision) {
            return Verdict::Dropped;
        }
        let Some(slot) = self.live_native_slot(target, true) else {
            return Verdict::Dropped;
        };
        let session = self.session.as_ref().expect("mounted field");
        let Some((Kind::Field, site)) = self.view.sites.site(session.core(), slot) else {
            return Verdict::Dropped;
        };
        let multiline = scene
            .item(target.node)
            .is_some_and(|item| item.node.flags & exact_scene::flag::FIELDMULTILINE != 0);
        if !multiline || self.locked_field(slot) || self.is_secure_slot(session, slot, site) {
            return Verdict::Dropped;
        }
        let Some((kind, raw)) = raw.split_once('\n').filter(|(kind, _)| !kind.is_empty()) else {
            return Verdict::AppRefused;
        };
        let Some(edit) = SelectionPayload::decode(raw, true, true, false, |_| ()) else {
            return Verdict::AppRefused;
        };
        let input = session.handler(slot, Input).is_some();
        let selection = session.handler(slot, Selectionchange).is_some();
        if !input && !selection {
            return Verdict::Dropped;
        }
        self.session.as_mut().unwrap().forget_selection_frame();
        let value = Value::str(edit.text);
        let record = |kind, data| {
            input_record(
                &value,
                false,
                edit.offsets.map(|n| n as usize),
                edit.direction,
                kind,
                data,
                false,
            )
        };
        if input {
            let data = edit.replacement.filter(|s| !s.is_empty());
            let verdict =
                self.deliver_action_args(slot, Input, &[value.clone(), record(kind, data)], writes);
            if verdict != Verdict::Accepted
                || !selection
                || self.live_native_slot(target, true) != Some(slot)
            {
                return verdict;
            }
            // A controlled field can reject or rewrite the edit in its input handler.
            let row = self.session.as_ref().and_then(|s| s.reader().get(slot));
            if row
                .and_then(|row| row.properties.string(StringProperty::Value))
                .is_some_and(|text| text != edit.text)
            {
                return verdict;
            }
        }
        let before = self.log.refused.len();
        let verdict = self.deliver_action_args(slot, Selectionchange, &[record("", None)], writes);
        // As with a control's trailing change, a failed listener cannot undo an accepted edit.
        if input && verdict != Verdict::Accepted {
            self.log.refused.truncate(before);
            return Verdict::Accepted;
        }
        verdict
    }
}
