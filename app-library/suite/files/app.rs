use exact_app::{files, Error};

#[derive(Default)]
struct FilesApp;

exact_app::export!(FilesApp: fileOp);

impl FilesApp {
    async fn file_op(&self, op: String) -> Result<String, Error> {
        #[cfg(not(target_arch = "wasm32"))]
        if op == "write" {
            let dirs = files::dirs().await?;
            let notes = dirs.module_dir("local/notes")?;
            if notes != dirs.data.join("modules").join("notes") {
                return Err(Error::code("folder", "Unexpected module folder"));
            }
        }
        match op.as_str() {
            "write" => {
                files::private::write("notes/hello.txt", b"from-files").await?;
                Ok("wrote".into())
            }
            "read" => Ok(files::private::read_string("notes/hello.txt")
                .await?
                .unwrap_or_else(|| "missing".into())),
            "list" => Ok(files::private::list("notes").await?.join(",")),
            "remove" => {
                files::private::remove("notes/hello.txt").await?;
                Ok("removed".into())
            }
            other => Err(Error::code("E_BAD_OP", other)),
        }
    }
}
