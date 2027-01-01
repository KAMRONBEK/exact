//! The sends of Live Activities on their way to ActivityKit (LLP 1126.001 WP9).
use super::*;
use exact_plan::TypesId;

const SENDS: [&str; 3] = ["startActivity", "updateActivity", "endActivity"];

/// One send. The compiler gives the type of each argument, because the plan declares none.
pub struct ActivitySend<C = Capability> {
    pub ticket: Ticket,
    pub capability: C,
    pub name: &'static str,
    pub args: Vec<(Value, TypesId)>,
}

impl ActivitySend {
    fn new(capability: Capability, name: &'static str, args: &[u8]) -> Option<Self> {
        let Ok(Value::List(args)) = Value::from_bytes(args) else {
            return None;
        };
        let (types, args) = args.split_last()?;
        let types = types.as_str()?.split(',').map(|id| id.parse().map(TypesId));
        let args = args.iter().zip(types);
        let args = args.map(|(arg, ty)| Some((arg.clone(), ty.ok()?)));
        Some(Self {
            ticket: capability.ticket(),
            capability,
            name,
            args: args.collect::<Option<_>>()?,
        })
    }

    #[cfg(all(exact_canvas_draw, feature = "canvas-draw"))]
    pub(super) fn wrap<C>(self, wrap: impl FnOnce(Capability) -> C) -> ActivitySend<C> {
        ActivitySend {
            ticket: self.ticket,
            capability: wrap(self.capability),
            name: self.name,
            args: self.args,
        }
    }
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// In the order of the app. A test of the app answers the sends itself.
    pub(super) fn issued_activity_sends(&mut self) -> Vec<ActivitySend> {
        let mut sends = Vec::new();
        if self.authored_test() {
            return sends;
        }
        for name in SENDS {
            let session = self.session.as_mut();
            for issued in session.map_or_else(Vec::new, |s| s.take_calls_to(name)) {
                let capability = self.capability(issued.capability);
                sends.extend(ActivitySend::new(capability, name, &issued.call.args));
            }
        }
        sends.sort_by_key(|send| send.ticket);
        sends
    }

    /// The sends that wait for the host. It answers each with `deliver`.
    pub fn take_activity_sends(&mut self) -> Vec<ActivitySend> {
        #[cfg(exact_activities)]
        let mut sends = std::mem::take(&mut self.window.activity_sends);
        #[cfg(not(exact_activities))]
        let mut sends = Vec::new();
        sends.extend(self.issued_activity_sends());
        sends
    }
}

#[cfg(all(test, exact_activities))]
#[test]
fn a_sibling_login_withdraws_activity_commands_before_dispatch() {
    use exact_engine_api::{Calls, Engine};
    let plan = contract::compile(
        r#"type Handle = { id: string }
type Trip = { train: number }
component App:
  mutation reply as shape Handle
  action follow:
    send reply = startActivity("departure", Trip(train=101))
  view:
    button "Follow" press=follow testId="follow"
"#,
    )
    .unwrap();
    let mut host = crate::kept_tests::booted(&plan);
    let app = crate::ExactApp::new(plan);
    let node = host.node("follow");
    let engine = &mut host.engine;
    engine.attach_app(app.clone(), true, || {});
    engine.post(Event::Press { node });
    assert_eq!(engine.run(), Verdict::Accepted);
    assert!(engine.take_calls().is_empty());
    assert_eq!(engine.window.activity_sends.len(), 1);
    app.broadcast_fence(99, "/".into());
    assert!(engine.sync_auth_fence());
    assert!(engine.take_activity_sends().is_empty());
}
