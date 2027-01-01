#[derive(Default)]
struct Orders;

exact_app::export!(Orders: ready, fill);

impl Orders {
    async fn ready(&self) -> Result<String, exact_app::Error> {
        Ok("Ready".into())
    }

    /// Takes memory until the system ends the app. Android compresses what an app does not
    /// use, so the bytes are random.
    async fn fill(&self) -> Result<String, exact_app::Error> {
        let mut blocks = Vec::new();
        let mut word = 0x9e37_79b9_7f4a_7c15_u64;
        loop {
            let block = std::iter::repeat_with(|| {
                word ^= word << 13;
                word ^= word >> 7;
                word ^= word << 17;
                word
            });
            blocks.push(block.take(1 << 21).collect::<Vec<_>>());
            std::hint::black_box(&blocks);
        }
    }
}
