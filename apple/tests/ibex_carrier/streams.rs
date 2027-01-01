use super::{
    compile_module,
    native::{raw, take},
    worker_session,
};
use exact_apple_session::{
    app_modules::{exact_app_modules_live, exact_app_modules_publish, exact_app_modules_reply},
    mac_calls::{
        exact_mac_calls_close, exact_mac_calls_idle, exact_mac_calls_pump, exact_mac_calls_start,
    },
};
use exact_engine_api::{Acknowledgement, Engine};
use exact_plan::{builder::PlanBuilder, TypeKind};
use std::{ffi::c_void, ptr::null_mut, sync::mpsc, time::Duration};

const CODE: &str = r#"
    let answer, fail;
    function wait() {
        return new Promise((ok, no) => { answer = ok; fail = no; });
    }
    export function __exactLocalPump() {
        const reply = __exact_turn_host("poll", "");
        if (!reply) return false;
        if (reply.includes(":+")) answer(JSON.parse(reply.slice(reply.indexOf(":") + 2))[0]);
        else fail(Error(reply));
        return true;
    }
    export async function* read(times) {
        const stream = __exact_turn_host("@stream local/workspace#frames", "{}");
        while (true) {
            const value = await wait();
            if (value === undefined) return;
            yield times * value;
            __exact_turn_host("@next", stream);
        }
    }
"#;

type Notices = Vec<(u64, Vec<u8>)>;

/// A page whose `read(times)` yields each sample of `frames` multiplied.
struct Page {
    session: exact_apple_session::Session,
    worker: *mut c_void,
    woken: mpsc::Receiver<bool>,
    scene: exact_scene::Snapshot,
}

impl Page {
    fn open(contract: &str) -> Self {
        type Signal = mpsc::Sender<bool>;
        unsafe extern "C" fn wake(ctx: *mut c_void, refused: bool) {
            let _ = (&*ctx.cast::<Signal>()).send(refused);
        }
        unsafe extern "C" fn release(ctx: *mut c_void) {
            drop(Box::from_raw(ctx.cast::<Signal>()));
        }
        let mut builder = PlanBuilder::from_plan(contract::compile(contract).unwrap());
        let number = builder.primitive(TypeKind::Number);
        let frames = builder.source("frames", &[], number);
        builder.module(
            frames,
            ("workspace", "local/workspace"),
            "frames",
            false,
            true,
            "",
            "",
            "",
        );
        let plan = builder.finish().unwrap().encode();
        let code = compile_module("app.ts", CODE).unwrap().bytes;
        let mut session = worker_session(&plan);
        let (tx, woken) = mpsc::channel::<bool>();
        let worker = unsafe {
            exact_mac_calls_start(
                plan.as_ptr(),
                plan.len(),
                code.as_ptr(),
                code.len(),
                null_mut(),
                Box::into_raw(Box::new(tx)).cast(),
                wake,
                release,
            )
        };
        assert!(!worker.is_null());
        assert!(take(&mut session).is_empty());
        assert!(unsafe { exact_mac_calls_pump(worker.cast(), raw(&mut session)) });
        Self {
            session,
            worker: worker.cast(),
            woken,
            scene: exact_scene::Snapshot::default(),
        }
    }

    fn show(&mut self, label: &str) {
        let revision = self.session.take().expect("missing revision");
        self.scene.apply(&revision).unwrap();
        assert!(self.session.acknowledge_revision(Acknowledgement {
            session: revision.header.session,
            revision: revision.header.revision,
            generation: revision.header.generation,
        }));
        let texts = &self.scene.tables().sides.texts;
        assert!(texts.values().any(|(_, value)| value == label), "{label}");
    }

    fn pump(&mut self) -> Notices {
        assert_eq!(self.woken.recv_timeout(Duration::from_secs(10)), Ok(false));
        assert!(unsafe { exact_mac_calls_pump(self.worker.cast(), raw(&mut self.session)) });
        take(&mut self.session)
    }

    fn publish(&mut self, id: u64, n: u32) -> bool {
        let body = n.to_string();
        let session = raw(&mut self.session);
        unsafe { exact_app_modules_publish(session, id, body.as_ptr(), body.len(), &mut false) }
    }

    fn idle(&self) -> bool {
        unsafe { exact_mac_calls_idle(self.worker.cast()) }
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        unsafe { exact_mac_calls_close(self.worker.cast()) };
    }
}

#[test]
fn one_module_sample_per_pull_and_one_page_update_per_yield() {
    read(false, false);
}

#[test]
fn an_end_does_not_repeat_the_last_yield() {
    read(true, false);
}

#[test]
fn a_provider_can_end_between_reads() {
    read(true, true);
    read(false, true);
}

fn read(success: bool, early: bool) {
    let mut page = Page::open(
        r#"
component App:
  resource reading = read(2) as shape number else empty()
  view:
    text (failed(reading) ? "disconnected" : `Read ${reading}`)
"#,
    );
    page.show("Read 0");
    let notices = page.pump();
    let id = notices[0].0;
    assert_eq!(
        notices,
        [(id, b"local/workspace.frames".to_vec()), (id, vec![])]
    );
    for n in 1..=3 {
        assert!(page.publish(id, n));
        assert!(!page.publish(id, n), "no second value before the next pull");
        if early && n == 3 {
            unsafe {
                let session = raw(&mut page.session);
                exact_app_modules_reply(session, id, success, null_mut(), 0);
                assert!(!exact_app_modules_live(session, id));
                // A late reply cannot replace the result waiting for the next pull.
                exact_app_modules_reply(session, id, !success, null_mut(), 0);
            }
        }
        assert!(page.pump().is_empty());
        page.show(&format!("Read {}", 2 * n));
        if early && n == 3 {
            assert!(page.pump().is_empty());
        } else {
            assert_eq!(page.pump(), [(id, vec![])]);
        }
        assert!(page.idle(), "a subscription must not block a save");
    }
    let turns = page.session.engine().unwrap().next_turn_index();
    if !early {
        unsafe { exact_app_modules_reply(raw(&mut page.session), id, success, null_mut(), 0) };
    }
    assert!(page.pump().is_empty());
    if success {
        assert_eq!(page.session.engine().unwrap().next_turn_index(), turns);
    } else {
        page.show("disconnected");
    }
    assert!(page.idle());
}

#[test]
fn each_key_of_a_resource_reads_samples_of_its_own() {
    let mut page = Page::open(
        r#"
component App:
  resource all = read(times) for times in [2, 3] key=times as shape number
  view:
    text `Read ${all.map(n => `${n}`).join(" ")} ${pending(all)}`
"#,
    );
    page.show("Read 0 0 true");
    let mut notices = Notices::new();
    while notices.len() < 4 {
        notices.extend(page.pump());
    }
    let (twice, thrice) = (notices[0].0, notices[2].0);
    assert_ne!(twice, thrice);
    for (id, n, label) in [
        (thrice, 1, "Read 0 3 true"),
        (twice, 5, "Read 10 3 false"),
        (twice, 6, "Read 12 3 false"),
        (thrice, 7, "Read 12 21 false"),
    ] {
        assert!(page.publish(id, n));
        assert!(page.pump().is_empty());
        page.show(label);
        assert_eq!(page.pump(), [(id, vec![])]);
    }
}
