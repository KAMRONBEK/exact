#[derive(Default)]
struct Score;

exact_app::export!(Score: points);

impl Score {
    async fn points(
        &self,
        args: exact_types::PointsOptions,
        out: exact_app::EveryStream<f64>,
    ) -> Result<(), exact_app::Error> {
        for n in 0..=args.n as u32 {
            out.send(2. * n as f64).await?;
        }
        Ok(())
    }
}
