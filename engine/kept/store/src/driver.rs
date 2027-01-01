//! One ordered storage thread; a window consumes each answer before stepping the machine.
use crate::Records;
use std::io;
use std::sync::{mpsc, Arc};

pub enum Change {
    Save(String, String),
    Remove(String),
}
pub enum Answer {
    Loaded(io::Result<(Vec<(String, String)>, [u8; 16])>),
    Stored { id: String, succeeded: bool },
}

enum Command {
    Change(Change),
    Read,
}

pub struct Driver {
    changes: Option<mpsc::Sender<Command>>,
    worker: Option<std::thread::JoinHandle<()>>,
    answers: mpsc::Receiver<Answer>,
    finished: mpsc::Receiver<()>,
}
impl Driver {
    pub fn start(
        open: impl FnOnce() -> io::Result<Box<dyn Records>> + Send + 'static,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        let mut open = Some(open);
        Self::retrying(
            move || {
                open.take()
                    .ok_or_else(|| io::Error::other("kept store could not be opened"))?(
                )
            },
            wake,
        )
    }
    pub fn retrying(
        open: impl FnMut() -> io::Result<Box<dyn Records>> + Send + 'static,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        Self::retrying_with_wait(open, wake, |input, pause| input.recv_timeout(pause))
    }
    fn retrying_with_wait(
        mut open: impl FnMut() -> io::Result<Box<dyn Records>> + Send + 'static,
        wake: Arc<dyn Fn() + Send + Sync>,
        mut wait: impl FnMut(
                &mpsc::Receiver<Command>,
                std::time::Duration,
            ) -> Result<Command, mpsc::RecvTimeoutError>
            + Send
            + 'static,
    ) -> Self {
        let (changes, input) = mpsc::channel();
        let (output, answers) = mpsc::channel();
        let (complete, finished) = mpsc::channel();
        let worker = std::thread::Builder::new()
            .name("kept storage".into())
            .spawn(move || {
                struct Complete(mpsc::Sender<()>);
                impl Drop for Complete {
                    fn drop(&mut self) {
                        let _ = self.0.send(());
                    }
                }
                let _complete = Complete(complete);
                let mut store: Option<Box<dyn Records>> = None;
                let mut readable = false;
                let mut pause = std::time::Duration::from_secs(1);
                loop {
                    if !readable {
                        let loaded = (|| {
                            if store.is_none() {
                                store = Some(open()?);
                            }
                            let store = store.as_mut().unwrap();
                            Ok((store.load()?, store.random()?))
                        })();
                        readable = loaded.is_ok();
                        if output.send(Answer::Loaded(loaded)).is_err() {
                            return;
                        }
                        wake();
                    }
                    let change = if readable {
                        match input.recv() {
                            Ok(change) => change,
                            Err(_) => break,
                        }
                    } else {
                        match wait(&input, pause) {
                            Ok(change) => change,
                            Err(mpsc::RecvTimeoutError::Timeout) => {
                                pause = pause
                                    .saturating_mul(2)
                                    .min(std::time::Duration::from_secs(30));
                                continue;
                            }
                            Err(_) => break,
                        }
                    };
                    let change = match change {
                        Command::Read => {
                            pause = std::time::Duration::from_secs(1);
                            continue;
                        }
                        Command::Change(change) => change,
                    };
                    let (id, result) = match change {
                        Change::Save(id, text) => {
                            let result = if readable {
                                store.as_mut().unwrap().save(&id, &text)
                            } else {
                                Err(io::Error::other("kept storage could not be read"))
                            };
                            (id, result)
                        }
                        Change::Remove(id) => {
                            let result = store.as_mut().map_or(Ok(()), |store| store.remove(&id));
                            (id, result)
                        }
                    };
                    if output
                        .send(Answer::Stored {
                            id,
                            succeeded: result.is_ok(),
                        })
                        .is_err()
                    {
                        return;
                    }
                    wake();
                }
            })
            .expect("start kept storage thread");
        Self {
            changes: Some(changes),
            answers,
            worker: Some(worker),
            finished,
        }
    }
    pub fn submit(&self, change: Change) {
        self.changes
            .as_ref()
            .unwrap()
            .send(Command::Change(change))
            .expect("kept storage thread stopped");
    }
    pub fn retry(&self) {
        self.changes
            .as_ref()
            .unwrap()
            .send(Command::Read)
            .expect("kept storage thread stopped");
    }
    pub fn answers(&self) -> Vec<Answer> {
        self.answers.try_iter().collect()
    }
}

#[cfg(test)]
#[path = "driver_retry_tests.rs"]
mod retry_tests;

impl Drop for Driver {
    fn drop(&mut self) {
        self.changes.take();
        if let Some(worker) = self.worker.take() {
            if worker.thread().id() != std::thread::current().id() {
                let _ = self
                    .finished
                    .recv_timeout(std::time::Duration::from_secs(2));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Checked {
        thread: std::thread::ThreadId,
        memory: crate::Memory,
    }
    impl Records for Checked {
        fn load(&mut self) -> io::Result<Vec<(String, String)>> {
            assert_eq!(std::thread::current().id(), self.thread);
            self.memory.load()
        }
        fn random(&mut self) -> io::Result<[u8; 16]> {
            assert_eq!(std::thread::current().id(), self.thread);
            self.memory.random()
        }
        fn save(&mut self, id: &str, text: &str) -> io::Result<()> {
            assert_eq!(std::thread::current().id(), self.thread);
            self.memory.save(id, text)
        }
        fn remove(&mut self, id: &str) -> io::Result<()> {
            assert_eq!(std::thread::current().id(), self.thread);
            self.memory.remove(id)
        }
    }
    #[test]
    fn open_load_save_and_remove_share_one_worker() {
        let caller = std::thread::current().id();
        let memory = crate::Memory::new(97);
        let saved = memory.clone();
        let (wake, wakes) = mpsc::channel();
        let driver = Driver::start(
            move || {
                let thread = std::thread::current().id();
                assert_ne!(thread, caller, "opening storage blocks the turn");
                Ok(Box::new(Checked { thread, memory }) as Box<dyn Records>)
            },
            Arc::new(move || {
                let _ = wake.send(());
            }),
        );
        wakes
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        assert!(matches!(
            driver.answers().as_slice(),
            [Answer::Loaded(Ok(_))]
        ));
        driver.submit(Change::Save("id".into(), "record".into()));
        wakes
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        assert!(matches!(
            driver.answers().as_slice(),
            [Answer::Stored {
                succeeded: true,
                ..
            }]
        ));
        assert_eq!(saved.records(), [("id".into(), "record".into())]);
        driver.submit(Change::Remove("id".into()));
        wakes
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        assert!(matches!(
            driver.answers().as_slice(),
            [Answer::Stored {
                succeeded: true,
                ..
            }]
        ));
        assert!(saved.records().is_empty());
    }
}

#[cfg(test)]
mod shutdown_tests {
    use super::*;
    #[test]
    fn a_folder_that_never_answers_cannot_hold_shutdown() {
        let (entered, wait_entered) = mpsc::channel();
        let (release, wait_release) = mpsc::channel();
        let (left, wait_left) = mpsc::channel();
        let driver = Driver::start(
            move || {
                entered.send(()).unwrap();
                wait_release
                    .recv_timeout(std::time::Duration::from_secs(10))
                    .unwrap();
                left.send(()).unwrap();
                Err(io::ErrorKind::Interrupted.into())
            },
            Arc::new(|| {}),
        );
        wait_entered
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        let (done, wait_done) = mpsc::channel();
        let dropping = std::thread::spawn(move || {
            drop(driver);
            done.send(()).unwrap();
        });
        let result = wait_done.recv_timeout(std::time::Duration::from_millis(2250));
        release.send(()).unwrap();
        wait_left
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        dropping.join().unwrap();
        assert!(
            result.is_ok(),
            "shutdown waited for an unresponsive folder beyond two seconds"
        );
    }
}
