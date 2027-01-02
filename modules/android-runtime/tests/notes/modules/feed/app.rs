use base64::{engine::general_purpose::STANDARD, Engine};
use exact_app::{files, Error, EveryStream, Stream};
use exact_types::{
    Frame, FramesOptions, Message, MessagesOptions, NewestOptions, RecentOptions, Sent,
};
use std::{
    any::Any,
    cell::RefCell,
    fs,
    sync::{
        atomic::{AtomicU32, Ordering::SeqCst},
        mpsc::{channel, Sender},
        Arc,
    },
    thread,
};

#[derive(Default)]
struct Counts {
    values: AtomicU32,
    refused: AtomicU32,
    closed: AtomicU32,
}

#[derive(Default)]
struct Feed {
    counts: Arc<Counts>,
    go: RefCell<Option<Sender<()>>>,
    kept: RefCell<Option<Box<dyn Any>>>,
}

exact_app::export!(Feed: frames, messages, recent, newest, sent, go);

impl Feed {
    async fn play<T: exact_app::stream::StreamPayload, M: 'static>(
        &self,
        count: f64,
        how: String,
        out: Stream<T, M>,
        value: fn(f64) -> T,
    ) -> Result<(), Error> {
        if how == "refuse" {
            return Err(Error::code("E_ROOM", "no such room"));
        }
        if how == "infinite" {
            return out.send(value(f64::INFINITY)).await;
        }
        let folder = files::dirs().await?.module_dir("local/feed")?;
        fs::create_dir_all(&folder).map_err(|e| Error::code("E_IO", e.to_string()))?;
        let (resume, paused) = channel();
        if matches!(how.as_str(), "hold" | "late") {
            self.go.replace(Some(resume));
        }
        let (closed, ended) = channel();
        let counts = self.counts.clone();
        out.on_close(move || {
            counts.closed.fetch_add(1, SeqCst);
            let _ = closed.send(());
        });
        if how == "keep" {
            self.kept.replace(Some(Box::new(out.clone())));
            let heard = folder.join("heard");
            out.on_close(move || {
                let _ = fs::write(heard, "closed;");
            });
        }
        let counts = self.counts.clone();
        thread::spawn(move || {
            for n in 1..=count as u32 {
                if n == 2 && how == "hold" {
                    let _ = paused.recv();
                }
                if out.send_blocking(value(n.into())).is_err() {
                    counts.refused.fetch_add(1, SeqCst);
                    break;
                }
                counts.values.fetch_add(1, SeqCst);
            }
            if matches!(how.as_str(), "stay" | "late") {
                let _ = ended.recv();
                if how == "late" {
                    let _ = paused.recv();
                }
                let refused = out.is_closed() && out.send_blocking(value(0.)).is_err();
                let _ = fs::write(folder.join("ended"), refused.to_string());
            }
        });
        Ok(())
    }

    async fn frames(&self, args: FramesOptions, out: EveryStream<Frame>) -> Result<(), Error> {
        self.play(args.count, args.how, out, |n| Frame {
            cbor: STANDARD.encode([255, 0, n as u8]),
            workspace: "notes".into(),
        })
        .await
    }
    async fn messages(
        &self,
        args: MessagesOptions,
        out: EveryStream<Message>,
    ) -> Result<(), Error> {
        self.play(args.count, args.how, out, |number| Message {
            number,
            text: Some("é😀".into()),
        })
        .await
    }
    async fn recent(&self, args: RecentOptions, out: EveryStream<f64>) -> Result<(), Error> {
        self.play(args.count, args.how, out, |n| n).await
    }
    async fn newest(&self, args: NewestOptions, out: Stream<f64>) -> Result<(), Error> {
        self.play(args.count, args.how, out, |n| n).await
    }
    async fn sent(&self) -> Result<Sent, Error> {
        let read = |count: &AtomicU32| count.load(SeqCst).into();
        Ok(Sent {
            values: read(&self.counts.values),
            refused: read(&self.counts.refused),
            closed: read(&self.counts.closed),
        })
    }
    async fn go(&self) -> Result<(), Error> {
        self.go.take();
        Ok(())
    }
}
