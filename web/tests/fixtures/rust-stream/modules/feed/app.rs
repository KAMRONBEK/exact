use exact_app::{Error, EveryStream, Stream};
use exact_types::{AddOptions, FinishOptions, RecentOptions, Row, RowsOptions};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

/// Each `add` sends to every stream that is open.
#[derive(Default)]
struct State {
    count: f64,
    readers: Arc<AtomicUsize>,
    rows: Vec<Rc<Reader>>,
    recent: Vec<EveryStream<String>>,
    total: Vec<Stream<f64>>,
}

fn row(id: f64) -> Row {
    let note = (id == 2.0).then(|| "é\"".into());
    Row { id, note }
}

// The producer owns a position, so a suspended send never holds up add.
struct Reader {
    out: EveryStream<Row>,
    next: Cell<usize>,
    end: Cell<usize>,
    sending: Cell<bool>,
    finishing: Cell<bool>,
}

impl Reader {
    fn through(self: &Rc<Self>, end: usize) {
        self.end.set(end);
        if self.sending.replace(true) {
            return;
        }
        let reader = self.clone();
        exact_app::spawn(async move {
            while reader.next.get() < reader.end.get() {
                let id = reader.next.get();
                if reader.out.send(row(id as f64)).await.is_err() {
                    return;
                }
                reader.next.set(id + 1);
            }
            reader.sending.set(false);
            if reader.finishing.get() {
                reader.out.close();
            }
        });
    }
}

#[derive(Default)]
struct Feed(RefCell<State>);
exact_app::export!(Feed: rows, recent, total, add, finish, readers);

impl Feed {
    async fn rows(
        &self,
        RowsOptions { first }: RowsOptions,
        sender: EveryStream<Row>,
    ) -> Result<(), Error> {
        if first < 0.0 {
            return Err(Error::code("E_ROW", "no such row"));
        }
        let readers = self.0.borrow().readers.clone();
        readers.fetch_add(1, Ordering::Relaxed);
        sender.on_close(move || {
            readers.fetch_sub(1, Ordering::Relaxed);
        });
        let reader = Rc::new(Reader {
            out: sender,
            next: Cell::new(first as usize),
            end: Cell::default(),
            sending: Cell::default(),
            finishing: Cell::default(),
        });
        reader.through(self.0.borrow().count as usize);
        self.0.borrow_mut().rows.push(reader);
        Ok(())
    }

    async fn recent(
        &self,
        RecentOptions { first }: RecentOptions,
        sender: EveryStream<String>,
    ) -> Result<(), Error> {
        if first < -1.0 {
            return Err(Error::code("E_ROW", "no recent rows"));
        }
        self.0.borrow_mut().recent.push(sender);
        Ok(())
    }

    async fn total(&self, sender: Stream<f64>) -> Result<(), Error> {
        let count = self.0.borrow().count;
        sender.send(count).await?;
        self.0.borrow_mut().total.push(sender);
        Ok(())
    }

    async fn add(&self, AddOptions { count }: AddOptions) -> Result<f64, Error> {
        let mut state = self.0.borrow_mut();
        for _ in 0..count as usize {
            let id = state.count;
            state
                .recent
                .retain(|s| s.try_send(format!("{}ÿ", id as u8 as char)).is_ok());
            state.count += 1.0;
            state.total.retain(|s| s.try_send(id + 1.0).is_ok());
        }
        state.rows.retain(|reader| !reader.out.is_closed());
        for reader in &state.rows {
            reader.through(state.count as usize);
        }
        Ok(state.count)
    }

    async fn finish(&self, FinishOptions { how }: FinishOptions) -> Result<bool, Error> {
        let mut state = self.0.borrow_mut();
        match &*how {
            "end" => {
                for reader in state.rows.drain(..) {
                    reader.finishing.set(true);
                    reader.through(reader.end.get());
                }
            }
            "infinite" => state
                .rows
                .retain(|s| s.out.try_send(row(f64::INFINITY)).is_ok()),
            "panic" => panic!("a provider's bug"),
            other => return Err(Error::code("E_END", other)),
        }
        Ok(true)
    }

    async fn readers(&self) -> Result<f64, Error> {
        Ok(self.0.borrow().readers.load(Ordering::Relaxed) as f64)
    }
}
