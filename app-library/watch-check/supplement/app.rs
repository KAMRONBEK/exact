use exact_app::{background, blocking, files, life, Error};
use std::{cell::RefCell, time::Duration};

#[derive(Default)]
struct Watch {
    life: RefCell<Option<life::LifeStream>>,
}

exact_app::export!(Watch: observe, events, syncNow);

impl Watch {
    async fn observe(&self) -> Result<String, Error> {
        let spec = background::TaskSpec::refresh("syncNow").earliest(Duration::from_secs(60));
        background::register("sync", &spec).await?;
        background::request("sync", &background::RequestSpec::default()).await?;
        background::unregister("sync").await?;

        let asset = files::asset_string("probe.txt").await?;
        let root = files::dirs().await?.data;
        let mut changes = files::watch(&root, true).await?;
        blocking(move || std::fs::create_dir(root.join("probe-dir")))
            .await
            .map_err(|e| Error::code("E_THREAD", e.to_string()))?
            .map_err(|e| Error::code("E_IO", e.to_string()))?;
        loop {
            let Some(change) = changes.next().await else {
                return Ok("file watch closed".into());
            };
            if change.path.ends_with("probe-dir") {
                break;
            }
        }
        match files::pick(&files::PickOptions::default()).await {
            Err(e) if e.code == "E_UNSUPPORTED" => {}
            _ => return Ok("unexpected picker result".into()),
        }
        self.life.replace(Some(exact_app::life()));
        Ok(format!("{asset}:watch:picker unavailable"))
    }

    async fn events(&self) -> Result<String, Error> {
        let mut stream = self.life.take().unwrap();
        let mut result = Vec::new();
        for _ in 0..3 {
            result.push(format!("{:?}", stream.next().await.unwrap()));
        }
        Ok(result.join(" "))
    }

    async fn sync_now(&self) -> Result<String, Error> {
        Ok("synced".into())
    }
}
