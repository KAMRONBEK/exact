//! Per-client background disk I/O worker for Linux `libsoup-3.0` HTTP (B.21 finding #18).

use super::staging::{open_upload_file, read_upload_exact, write_empty_file, StagingFile};
#[cfg(test)]
use std::time::Duration;
use std::{
    fs::File,
    sync::{mpsc, Mutex},
    thread::{self, JoinHandle},
};

pub(super) enum DiskJob {
    OpenUpload {
        id: u64,
        gen: u64,
        path: String,
        start: u64,
        length: Option<u64>,
    },
    ReadUpload {
        id: u64,
        gen: u64,
        file: File,
        remaining: u64,
        buf: Vec<u8>,
    },
    WriteEmptyFile {
        id: u64,
        gen: u64,
        path: String,
    },
    CreateStaging {
        id: u64,
        gen: u64,
        path: String,
    },
    WriteStaging {
        id: u64,
        gen: u64,
        staging: StagingFile,
        buf: Vec<u8>,
        len: usize,
    },
    CommitStaging {
        id: u64,
        gen: u64,
        staging: StagingFile,
    },
    DropStaging(StagingFile),
    DropFile(File),
}

pub(super) enum DiskResult {
    OpenedUpload(Result<(File, u64, u64), String>),
    ReadUpload {
        file: File,
        buf: Vec<u8>,
        res: Result<usize, String>,
    },
    FileCommitted(Result<u64, String>),
    CreatedStaging(Result<StagingFile, String>),
    WroteStaging {
        staging: StagingFile,
        buf: Vec<u8>,
        res: Result<(), String>,
    },
}

type OnDiskDone = Box<dyn Fn(u64, u64, DiskResult) + Send + Sync>;

pub(super) struct DiskWorker {
    inner: Mutex<(Option<mpsc::Sender<DiskJob>>, Option<JoinHandle<()>>)>,
    #[cfg(test)]
    test_delay: Duration,
}

impl DiskWorker {
    pub(super) fn new(#[cfg(test)] test_delay: Duration) -> Self {
        Self {
            inner: Mutex::new((None, None)),
            #[cfg(test)]
            test_delay,
        }
    }

    pub(super) fn submit(
        &self,
        job: DiskJob,
        on_done: impl Fn() -> OnDiskDone,
    ) -> Result<(), DiskJob> {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner.0.is_none() {
            let (tx, rx) = mpsc::channel::<DiskJob>();
            let deliver = on_done();
            #[cfg(test)]
            let delay = self.test_delay;
            let Ok(h) = thread::Builder::new()
                .name("exact-soup-io".into())
                .spawn(move || {
                    while let Ok(j) = rx.recv() {
                        run_job(
                            j,
                            &deliver,
                            #[cfg(test)]
                            delay,
                        );
                    }
                })
            else {
                return Err(job);
            };
            *inner = (Some(tx), Some(h));
        }
        inner.0.as_ref().unwrap().send(job).map_err(|e| e.0)
    }

    pub(super) fn shutdown(&self) {
        let handle = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.0 = None;
            inner.1.take()
        };
        if let Some(h) = handle {
            if h.thread().id() != thread::current().id() {
                let _ = h.join();
            }
        }
    }
}

impl Drop for DiskWorker {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn run_job(job: DiskJob, deliver: &OnDiskDone, #[cfg(test)] delay: Duration) {
    #[cfg(test)]
    let maybe_sleep = || {
        if !delay.is_zero() {
            thread::sleep(delay);
        }
    };
    match job {
        DiskJob::OpenUpload {
            id,
            gen,
            path,
            start,
            length,
        } => {
            #[cfg(test)]
            maybe_sleep();
            deliver(
                id,
                gen,
                DiskResult::OpenedUpload(open_upload_file(&path, start, length)),
            );
        }
        DiskJob::ReadUpload {
            id,
            gen,
            mut file,
            remaining,
            mut buf,
        } => {
            #[cfg(test)]
            maybe_sleep();
            let res = read_upload_exact(&mut file, &mut buf, remaining);
            deliver(id, gen, DiskResult::ReadUpload { file, buf, res });
        }
        DiskJob::WriteEmptyFile { id, gen, path } => {
            #[cfg(test)]
            maybe_sleep();
            deliver(
                id,
                gen,
                DiskResult::FileCommitted(write_empty_file(&path, id)),
            );
        }
        DiskJob::CreateStaging { id, gen, path } => {
            deliver(
                id,
                gen,
                DiskResult::CreatedStaging(StagingFile::create(&path, id)),
            );
        }
        DiskJob::WriteStaging {
            id,
            gen,
            mut staging,
            buf,
            len,
        } => {
            let res = staging.write_chunk(&buf[..len]);
            deliver(id, gen, DiskResult::WroteStaging { staging, buf, res });
        }
        DiskJob::CommitStaging { id, gen, staging } => {
            #[cfg(test)]
            maybe_sleep();
            deliver(id, gen, DiskResult::FileCommitted(staging.commit()));
        }
        DiskJob::DropStaging(s) => drop(s),
        DiskJob::DropFile(f) => drop(f),
    }
}
