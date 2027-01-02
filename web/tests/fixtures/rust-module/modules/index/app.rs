use base64::{engine::general_purpose::STANDARD, Engine};
use exact_app::Error;
use exact_types::{AddOptions, FailOptions, FindOptions, Order, Photo, Summary, SummaryOptions};
use std::cell::RefCell;

#[derive(Default)]
struct Index(RefCell<Vec<String>>);

exact_app::export!(Index: find, add, summary, fail);

impl Index {
    async fn find(&self, FindOptions { query }: FindOptions) -> Result<String, Error> {
        let mut words = self.0.borrow_mut();
        if words.is_empty() {
            *words = ["apple", "banana", "cherry"].map(String::from).into();
        }
        words
            .iter()
            .find(|w| w.starts_with(&query))
            .cloned()
            .ok_or_else(|| Error::code("E_FIND", "no word"))
    }

    async fn add(&self, AddOptions { words, limit }: AddOptions) -> Result<f64, Error> {
        let mut index = self.0.borrow_mut();
        index.extend(
            words
                .into_iter()
                .take(limit.map_or(usize::MAX, |n| n as usize)),
        );
        Ok(index.len() as f64)
    }

    async fn summary(&self, SummaryOptions { pixels }: SummaryOptions) -> Result<Summary, Error> {
        let bytes = STANDARD
            .decode(&pixels)
            .map_err(|_| Error::code("E_INPUT", "invalid bytes"))?;
        Ok(Summary {
            words: self.0.borrow().clone(),
            photo: Photo {
                mask: Some(STANDARD.encode(&bytes.iter().map(|b| !b).collect::<Vec<_>>())),
                pixels,
            },
            order: Order::AsGiven,
            total: None,
        })
    }

    async fn fail(&self, FailOptions { how }: FailOptions) -> Result<bool, Error> {
        exact_app::blocking(move || {
            match &*how {
                "panic" => panic!("a provider's bug"),
                "loop" => loop {
                    std::hint::spin_loop();
                },
                "clock" => drop(std::time::Instant::now()),
                "memory" => Vec::<u8>::with_capacity(usize::MAX).clear(),
                other => return Err(Error::code("E_FAIL", other)),
            }
            Ok(true)
        })
        .await?
    }
}
