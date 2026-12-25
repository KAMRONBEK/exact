//! The pages of an app's `iframe`s and the commands to them, after the video records of a scene.
use crate::{
    delta::{push_str, push_u32, MASK_META_STR},
    Session,
};
use exact_core_engine::FrameCommand::{Navigate, Reload, Stop, Traverse};
use exact_core_engine::HostCommand::Frame;
use exact_core_plan::{node_bindings, vocab::PropId, BindingKey, FRAME_EVENTS};
use exact_scene::{Target, WebViewSource};

impl Session {
    pub(crate) fn encode_frames(&mut self, buf: &mut Vec<u8>, entries: &[(u32, u8)]) {
        let plan = self.engine.plan();
        let header = &self.snapshot.header;
        for &(id, mask) in entries {
            if mask & MASK_META_STR == 0 {
                continue;
            }
            let Some((_, source)) = self.snapshot.row::<WebViewSource>(id) else {
                continue;
            };
            let target = Target::new(
                header.revision,
                id,
                self.snapshot.item(id).unwrap().node.generation,
            );
            let Some(site) = self.engine.webview_policy(header.session, target) else {
                continue;
            };
            let node = plan.node(exact_plan::NodesId(site - 1));
            let scripts = node_bindings(plan, &node).any(|b| {
                b.is_prop(PropId::Sandbox) && b.direct_text(plan) == Some("allow-scripts")
            });
            buf.extend_from_slice(b"EXWF");
            push_u32(buf, id);
            let mut flags = u8::from(scripts);
            for id in node.handlers.iter() {
                let event = plan.handler(id).event;
                if let Some(row) = FRAME_EVENTS.iter().position(|e| *e == event) {
                    flags |= 2 << row;
                }
            }
            buf.push(flags);
            push_str(buf, source);
        }
        self.host_commands.retain(|command| {
            let Frame(id, command) = command else {
                return true;
            };
            let (kind, delta, url) = match command {
                Reload => (0, 0, ""),
                Navigate(url) => (1, 0, &**url),
                Traverse(delta) => (2, *delta, ""),
                Stop => (3, 0, ""),
            };
            buf.extend_from_slice(b"EXWR");
            push_u32(buf, *id);
            buf.push(kind);
            push_u32(buf, delta as u32);
            push_str(buf, url);
            false
        });
    }
}
