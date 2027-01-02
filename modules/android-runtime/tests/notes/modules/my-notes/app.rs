use base64::{engine::general_purpose::STANDARD, Engine};
use exact_app::{files, Error};
use exact_types::{
    BlankOptions, Copy, CopyOptions, FailOptions, KeepOptions, Note, Page, Scan, ScanOptions,
};
use std::{
    cell::{Cell, RefCell},
    fs,
    path::PathBuf,
    thread,
};

#[derive(Default)]
struct Notes {
    calls: Cell<u32>,
    opened: RefCell<Option<(PathBuf, thread::ThreadId)>>,
}

exact_app::export!(Notes: keep, count, wait, fail, scan, copy, blank);

fn io(error: std::io::Error) -> Error {
    Error::code("E_NOTES", error.to_string())
}

fn decode(photo: &str) -> Result<Vec<u8>, Error> {
    STANDARD
        .decode(photo)
        .map_err(|e| Error::code("E_BYTES", e.to_string()))
}

impl Notes {
    async fn open(&self) -> Result<PathBuf, Error> {
        let folder = files::dirs().await?.module_dir("local/my-notes")?;
        fs::create_dir_all(&folder).map_err(io)?;
        self.opened
            .replace(Some((folder.clone(), thread::current().id())));
        Ok(folder)
    }

    async fn keep(&self, args: KeepOptions) -> Result<Note, Error> {
        self.open().await?;
        Ok(Note {
            title: args.title,
            size: args.size / 2.0,
            pinned: !args.pinned,
            parent: None,
            tags: vec!["bird".into(), "é😀".into()],
        })
    }

    async fn count(&self) -> Result<f64, Error> {
        self.calls.set(self.calls.get() + 1);
        Ok(self.calls.get().into())
    }

    async fn wait(&self) -> Result<(), Error> {
        let folder = self.open().await?;
        fs::write(folder.join("waits"), "").map_err(io)?;
        std::future::pending().await
    }

    async fn fail(&self, args: FailOptions) -> Result<f64, Error> {
        match args.how.as_str() {
            "infinite" => Ok(f64::INFINITY),
            "panic" => panic!("a provider's bug"),
            other => Err(Error::code("E_NOTE", other)),
        }
    }
    async fn scan(&self, args: ScanOptions) -> Result<Scan, Error> {
        let pixels = decode(&args.photo)?;
        let pages = pixels
            .chunks(100)
            .enumerate()
            .map(|(i, strip)| Page {
                strips: vec![STANDARD.encode(strip), String::new()],
                number: (i + 1) as f64,
            })
            .collect();
        Ok(Scan {
            pages,
            mask: args
                .masked
                .then(|| STANDARD.encode(pixels.iter().map(|b| !b).collect::<Vec<_>>())),
            pixels: args.photo,
        })
    }
    async fn copy(&self, args: CopyOptions) -> Result<Copy, Error> {
        Ok(Copy {
            photo: args.photo,
            mask: None,
            title: args.title,
        })
    }
    async fn blank(&self, args: BlankOptions) -> Result<String, Error> {
        Ok(STANDARD.encode(vec![0; decode(&args.photo)?.len()]))
    }
}

impl Drop for Notes {
    fn drop(&mut self) {
        if let Some((folder, owner)) = self.opened.take() {
            let message = if owner == thread::current().id() {
                self.calls.get().to_string()
            } else {
                "on another thread".into()
            };
            let _ = fs::write(folder.join("closed"), message);
        }
    }
}
