//! The session keeps open and verify verdicts after the requesting client disconnects.
use crate::{
    api::{Answer, Code, Op, OpenVerdict, Refused, Reply, VerifyRequest, WorkHandle},
    hosts::Running,
    Msg, Verifier,
};
use exact_diag::{ids, Applicability, Diagnostic, Fix};
use exact_session_host::{lease::now_ms, stage};
use std::{
    collections::BTreeMap,
    panic::{catch_unwind, AssertUnwindSafe},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Sender},
        Arc,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

struct Walk {
    handle: String,
    request: VerifyRequest,
    cancelled: Arc<AtomicBool>,
}

struct Work {
    info: WorkHandle,
    dir: PathBuf,
    finished: Option<Instant>,
}
struct Wait {
    seq: u64,
    handle: String,
    by: Instant,
    tell: Sender<Reply>,
}
#[derive(Default)]
pub(crate) struct Handles {
    work: BTreeMap<String, Work>,
    waiting: Vec<Wait>,
    workers: Vec<JoinHandle<()>>,
    walks: Option<Sender<Walk>>,
    active: Option<(String, Arc<AtomicBool>)>,
}
impl Handles {
    pub fn target(op: &Op) -> Option<&str> {
        Some(match op {
            Op::Host { host, .. }
            | Op::ReopenHost { host, .. }
            | Op::UndoHost { host, .. }
            | Op::EditHostToken { host, .. }
            | Op::StartOpen { host, .. }
            | Op::StartLiveOpen { host, .. } => host,
            Op::Wait {
                host: Some(host), ..
            }
            | Op::Selection {
                host: Some(host), ..
            }
            | Op::EditStyle {
                host: Some(host), ..
            } => host,
            Op::Why(subject) => return subject.strip_suffix("/publication"),
            _ => return None,
        })
    }
    pub fn blocked(&self, op: &Op) -> Option<Refused> {
        self.blocked_host(Self::target(op)?)
    }
    pub fn blocked_host(&self, host: &str) -> Option<Refused> {
        self.work
            .values()
            .find(|w| w.info.host == host && w.info.state == "running")
            .map(|w| {
                Refused::new(
                    Code::Busy,
                    format!(
                        "`{host}` is opening as {}; wait for that handle",
                        w.info.handle
                    ),
                )
            })
    }
    pub fn start(
        &mut self,
        hosts: &mut Running,
        host: String,
        url: String,
        live: bool,
        calls: Sender<Msg>,
    ) -> Result<WorkHandle, Refused> {
        let mut parts = std::path::Path::new(&host).components();
        if !matches!(
            (parts.next(), parts.next()),
            (Some(std::path::Component::Normal(_)), None)
        ) {
            return Err(Refused::new(
                Code::NoHost,
                "a host name must be one directory component; use web or ios",
            ));
        }
        let (mut task, dir) = hosts.detach(&host);
        if let Err(e) = stage::write(&dir, "launch") {
            hosts.adopt(task);
            return Err(Refused::new(Code::Malformed, e));
        }
        let session = dir
            .parent()
            .and_then(|p| p.file_name())
            .unwrap_or_default()
            .to_string_lossy();
        let handle = format!("{session}/open-{}", self.work.len() + 1);
        let info = WorkHandle {
            handle: handle.clone(),
            kind: "open".into(),
            host: host.clone(),
            url: url.clone(),
            started_at_ms: now_ms(),
            state: "running".into(),
            stage: "launch".into(),
            stage_elapsed_ms: 0,
            verdict: None,
        };
        self.work.insert(
            handle.clone(),
            Work {
                info: info.clone(),
                dir: dir.clone(),
                finished: None,
            },
        );
        let worker = std::thread::spawn(move || {
            let done = catch_unwind(AssertUnwindSafe(|| {
                crate::cli::open_host(&mut task, &host, url, live, &dir)
            }));
            let done = done.unwrap_or_else(|_| {
                let fix = Fix::command(
                    "Read the open operation",
                    Applicability::None,
                    ["exact", "help", "open"],
                );
                let d = Diagnostic::new(
                    ids::SESSION_REFUSED,
                    "the open worker panicked; inspect the host installation",
                )
                .fix(fix);
                OpenVerdict {
                    result: serde_json::json!({"checkpoint": task.checkpoint(&host)}),
                    text: String::new(),
                    findings: vec![d],
                }
            });
            let _ = calls.send(Msg::Opened(handle, Box::new(task), done, Instant::now()));
        });
        self.workers.push(worker);
        Ok(info)
    }
    pub fn finish(&mut self, handle: &str, verdict: OpenVerdict, finished: Instant) {
        let work = self.work.get_mut(handle).expect("session minted handle");
        if work.finished.is_some() {
            return; // A late completion cannot replace a cancellation.
        }
        if self.active.as_ref().is_some_and(|(id, _)| id == handle) {
            self.active = None;
        }
        work.info.state = if verdict.findings.is_empty() {
            "passed"
        } else {
            "refused"
        }
        .into();
        work.info.verdict = Some(verdict);
        work.finished = Some(finished);
        if let Ok(stage) = stage::read(&work.dir) {
            work.info.stage = stage.name;
            work.info.stage_elapsed_ms = now_ms().saturating_sub(stage.started_at_ms);
        }
        stage::remove(&work.dir);
    }
    /// One worker per session lets a cancelled walk finish its step before the next
    /// walk starts, without blocking requests for handles or changes to the app.
    pub fn verify(
        &mut self,
        verifier: Option<&Verifier>,
        app: Option<&std::path::Path>,
        session: &std::path::Path,
        request: VerifyRequest,
        calls: Sender<Msg>,
    ) -> Result<WorkHandle, Refused> {
        let verifier = verifier.ok_or_else(|| {
            Refused::new(
                Code::NoHost,
                "this session serves no verify: start it with exact open",
            )
        })?;
        let app = app.ok_or_else(|| Refused::new(Code::Malformed, "the session has no app"))?;
        let n = self.work.len() + 1;
        let dir = session.join(format!("verify-{n}"));
        stage::write(&dir, "walk").map_err(|e| Refused::new(Code::Malformed, e))?;
        let name = session.file_name().unwrap_or_default().to_string_lossy();
        let handle = format!("{name}/verify-{n}");
        let info = WorkHandle {
            handle: handle.clone(),
            kind: "verify".into(),
            host: "hostless".into(),
            url: format!("depth {:?}, states {:?}", request.depth, request.states),
            started_at_ms: now_ms(),
            state: "running".into(),
            stage: "walk".into(),
            stage_elapsed_ms: 0,
            verdict: None,
        };
        if let Some(older) = self.stop_walk() {
            let wait = ["exact", "wait", &handle, "--within", "600000"];
            let fix = Fix::command(
                "Wait for the newer walk",
                Applicability::PossiblyWrong,
                wait,
            );
            let why = format!(
                "`{older}` stopped without a receipt because `{handle}` started for the same app"
            );
            let finding = Diagnostic::new(ids::SESSION_REFUSED, why).fix(fix);
            self.finish(&older, refused(finding), Instant::now());
        }
        let walks = self.walks.get_or_insert_with(|| {
            let (send, receive) = mpsc::channel::<Walk>();
            let app = app.to_path_buf();
            let verifier = verifier.clone();
            self.workers.push(std::thread::spawn(move || {
                for job in receive {
                    if job.cancelled.load(Ordering::Relaxed) {
                        continue; // Superseded while the previous walk finished its step.
                    }
                    let walk = || verifier(&app, job.request, job.cancelled);
                    let done = catch_unwind(AssertUnwindSafe(walk)).unwrap_or_else(|_| {
                        refused(crate::cli::internal(
                            "the walk panicked before producing a receipt",
                        ))
                    });
                    let _ = calls.send(Msg::Verified(job.handle, done, Instant::now()));
                }
            }));
            send
        });
        let cancelled = Arc::<AtomicBool>::default();
        let walk = Walk {
            handle: handle.clone(),
            request,
            cancelled: cancelled.clone(),
        };
        walks
            .send(walk)
            .map_err(|_| Refused::new(Code::Malformed, "verify worker stopped"))?;
        self.active = Some((handle.clone(), cancelled));
        self.work.insert(
            handle,
            Work {
                info: info.clone(),
                dir,
                finished: None,
            },
        );
        Ok(info)
    }
    fn stop_walk(&mut self) -> Option<String> {
        let (handle, cancelled) = self.active.take()?;
        cancelled.store(true, Ordering::Relaxed);
        Some(handle)
    }
    pub fn list(&self) -> Result<Vec<WorkHandle>, Refused> {
        self.work
            .values()
            .map(|w| {
                let mut info = w.info.clone();
                if w.info.state == "running" {
                    let stage =
                        stage::read(&w.dir).map_err(|e| Refused::new(Code::Malformed, e))?;
                    info.stage = stage.name;
                    info.stage_elapsed_ms = now_ms().saturating_sub(stage.started_at_ms);
                }
                Ok(info)
            })
            .collect()
    }
    pub fn wait(
        &mut self,
        seq: u64,
        handle: String,
        within_ms: u64,
        tell: Sender<Reply>,
        checkpoint: impl FnOnce(&str) -> String,
    ) {
        let error = if !self.work.contains_key(&handle) {
            Some(Refused::new(
                Code::Busy,
                format!("no handle `{handle}` in this session; run exact handles"),
            ))
        } else if within_ms > crate::api::LONGEST_WAIT_MS {
            Some(Refused::new(
                Code::Malformed,
                "wait bound is over one day; use at most 86400000 ms",
            ))
        } else {
            None
        };
        if let Some(error) = error {
            let host = self.work.get(&handle).map_or("", |w| w.info.host.as_str());
            let _ = tell.send(Reply {
                seq,
                checkpoint: checkpoint(host),
                result: Err(error),
            });
        } else {
            self.waiting.push(Wait {
                seq,
                handle,
                by: Instant::now() + Duration::from_millis(within_ms),
                tell,
            });
        }
    }
    pub fn deadline(&self) -> Option<Instant> {
        self.waiting.iter().map(|w| w.by).min()
    }
    pub fn wake(&mut self, checkpoint: impl Fn(&str) -> String) {
        let work = &self.work;
        self.waiting.retain(|wait| {
            let w = &work[&wait.handle];
            let result = if let Some(verdict) = w
                .info
                .verdict
                .as_ref()
                .filter(|_| w.finished.is_some_and(|at| at <= wait.by))
            {
                Ok(Answer::OpenDone(verdict.clone()))
            } else if wait.by <= Instant::now() {
                let last = if w.finished.is_some() {
                    Ok(stage::Stage {
                        name: w.info.stage.clone(),
                        started_at_ms: now_ms().saturating_sub(w.info.stage_elapsed_ms),
                    })
                } else {
                    stage::read(&w.dir)
                };
                let message = match last {
                    Ok(s) => format!(
                        "{} not within the bound; last stage: {} ({} ms)",
                        wait.handle,
                        s.name,
                        now_ms().saturating_sub(s.started_at_ms)
                    ),
                    Err(e) => format!(
                        "{} not within the bound; stage unreadable: {e}",
                        wait.handle
                    ),
                };
                Err(Refused::new(Code::Missed, message))
            } else {
                return true;
            };
            let checkpoint = w
                .info
                .verdict
                .as_ref()
                .and_then(|v| v.result["checkpoint"].as_str())
                .map_or_else(|| checkpoint(&w.info.host), str::to_owned);
            let _ = wait.tell.send(Reply {
                seq: wait.seq,
                checkpoint,
                result,
            });
            false
        });
    }
    pub fn join(&mut self) {
        self.stop_walk();
        self.walks = None;
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}
impl Drop for Handles {
    fn drop(&mut self) {
        for work in self.work.values() {
            stage::remove(&work.dir);
        }
        for wait in self.waiting.drain(..) {
            let _ = wait
                .tell
                .send(crate::refused(wait.seq, Code::Closed, crate::CLOSED));
        }
    }
}

fn refused(finding: Diagnostic) -> OpenVerdict {
    OpenVerdict {
        result: serde_json::Value::Null,
        text: String::new(),
        findings: vec![finding],
    }
}

#[cfg(test)]
#[path = "handles_tests.rs"]
mod handles_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocked_rejects_edit_host_token_while_start_open_is_running() {
        let mut handles = Handles::default();
        handles.work.insert(
            "open-1".into(),
            Work {
                info: WorkHandle {
                    handle: "open-1".into(),
                    kind: "open".into(),
                    host: "ios".into(),
                    url: "/".into(),
                    started_at_ms: 0,
                    state: "running".into(),
                    stage: "launching".into(),
                    stage_elapsed_ms: 0,
                    verdict: None,
                },
                dir: PathBuf::from("/tmp/nonexistent-exact-handle-test"),
                finished: None,
            },
        );
        let op = Op::EditHostToken {
            host: "ios".into(),
            name: "accent".into(),
            value: "#112233".into(),
            range: None,
        };
        let blocked = handles
            .blocked(&op)
            .expect("Op::EditHostToken must be blocked while StartOpen is running");
        assert_eq!(blocked.code, Code::Busy);
        assert!(blocked.message.contains("ios"), "{blocked:?}");

        let other = Op::EditHostToken {
            host: "web".into(),
            name: "accent".into(),
            value: "#112233".into(),
            range: None,
        };
        assert!(handles.blocked(&other).is_none());
    }
}
