use exact_app::{Error, EveryStream, Stream};
use exact_types::{BeatsOptions, ReadOptions, Reading, TurnsOptions, UnitOptions};

/// A PNG of 8 by 8 pixels.
const STILL: &[u8] = b"\
    \x89\x50\x4e\x47\x0d\x0a\x1a\x0a\x00\x00\x00\x0d\x49\x48\x44\x52\x00\x00\x00\x08\x00\x00\
    \x00\x08\x01\x00\x00\x00\x00\xec\x74\x83\x26\x00\x00\x00\x0c\x49\x44\x41\x54\x78\xda\x63\
    \x58\xc5\x80\x02\x01\x2a\x90\x05\x51\xef\x2f\xb4\xb0\x00\x00\x00\x00\x49\x45\x4e\x44\xae\
    \x42\x60\x82";

#[derive(Default)]
struct Meter;
exact_app::export!(Meter: read, hold, save, unit, beats, turns);

impl Meter {
    async fn read(&self, args: ReadOptions) -> Result<Reading, Error> {
        Ok(Reading {
            process: std::process::id().into(),
            label: args.label,
        })
    }

    async fn hold(&self) -> Result<bool, Error> {
        std::future::pending().await
    }

    async fn save(&self) -> Result<String, Error> {
        let dir = exact_app::files::dirs().await?.module_dir("local/meter")?;
        exact_app::blocking(move || {
            std::fs::create_dir_all(&dir)
                .and_then(|()| std::fs::write(dir.join("still.png"), STILL))
        })
        .await?
        .map_err(|e| Error::code("E_SAVE", e.to_string()))?;
        Ok("app:/data/modules/meter/still.png".into())
    }

    async fn unit(&self, args: UnitOptions) -> Result<String, Error> {
        Ok(format!("{} m", args.count))
    }

    async fn beats(&self, args: BeatsOptions, sender: EveryStream<f64>) -> Result<(), Error> {
        for value in 1..=args.last as u32 {
            sender.send(value.into()).await?;
        }
        sender.close();
        Ok(())
    }

    async fn turns(&self, _: TurnsOptions, sender: Stream<Reading>) -> Result<(), Error> {
        std::thread::spawn(move || {
            let mut turn = 0u32;
            while sender
                .send_blocking(Reading {
                    process: std::process::id().into(),
                    label: format!("Turn {turn}"),
                })
                .is_ok()
            {
                turn = turn.wrapping_add(1);
            }
        });
        Ok(())
    }
}
