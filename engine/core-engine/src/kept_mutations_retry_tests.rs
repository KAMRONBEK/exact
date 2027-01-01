use super::*;

struct Unready {
    ready: Arc<std::sync::atomic::AtomicBool>,
    loaded: mpsc::Sender<bool>,
    memory: Memory,
}
impl Records for Unready {
    fn load(&mut self) -> std::io::Result<Vec<(String, String)>> {
        let result = if self.ready.load(Ordering::SeqCst) {
            self.memory.load()
        } else {
            Err(std::io::ErrorKind::PermissionDenied.into())
        };
        self.loaded.send(result.is_ok()).unwrap();
        result
    }
    fn save(&mut self, id: &str, text: &str) -> std::io::Result<()> {
        self.memory.save(id, text)
    }
    fn remove(&mut self, id: &str) -> std::io::Result<()> {
        self.memory.remove(id)
    }
    fn random(&mut self) -> std::io::Result<[u8; 16]> {
        self.memory.random()
    }
}
#[test]
fn a_press_retries_an_unreadable_store_now() {
    for sends in [false, true] {
        let memory = Memory::new(383);
        let ready = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (loaded, reads) = mpsc::channel();
        let source = APP.replace("  action buy:", "  action wake:\n    result = \"pressed\"\n  action buy:")
            .replace("    text result", "    column:\n      text result\n      button \"Buy\" testId=\"buy\" press=buy\n      button \"Wake\" testId=\"wake\" press=wake");
        let shared = ExactApp::new(contract::compile(&source).unwrap());
        shared.set_kept_store(Box::new(Unready {
            memory: memory.clone(),
            ready: ready.clone(),
            loaded,
        }));
        let mut w = Window::new(
            shared.clone(),
            1,
            Arc::new(AtomicI64::new(1_800_000_000_000)),
        );
        assert!(!reads.recv_timeout(Duration::from_secs(5)).unwrap());
        assert!(!reads.recv_timeout(Duration::from_secs(5)).unwrap());
        ready.store(true, Ordering::SeqCst);
        let Answered::Node(Some(node)) = w
            .engine
            .sync(Question::Find {
                test_id: if sends { "buy" } else { "wake" }.into(),
            })
            .unwrap()
        else {
            panic!("press is missing")
        };
        assert_eq!(w.engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(w.engine.run(), Verdict::Accepted);
        assert!(reads
            .recv_timeout(Duration::from_millis(1500))
            .expect("the press does not restart the read"));
        w.until(|_| {
            shared
                .kept_mutations
                .0
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|r| r.launched)
        });
        w.action("buy");
        assert!(durable_start(&memory, &w.work()));
    }
}
