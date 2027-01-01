// Compiled in place of the installed screen reader for authored tests.
use super::api::{CaptureScreensArgs, Context, Operations, ReleaseScreensArgs, Snapshot, Still};
#[cfg(not(test))]
use exact_windows_app::modules::serde_json;
use std::{fs, path::Path};

type Desktop = ([i32; 4], [f64; 2], Vec<([i32; 4], f64)>);

#[derive(Default)]
pub struct Provider {
    #[cfg(windows)]
    held: Vec<fs::File>,
    #[cfg(not(windows))]
    held: Vec<std::path::PathBuf>,
    calls: u32,
}

impl Provider {
    fn release(&mut self) -> Result<bool, String> {
        let held = !self.held.is_empty();
        #[cfg(windows)]
        self.held.clear();
        #[cfg(not(windows))]
        for still in self.held.drain(..) {
            match fs::remove_file(still) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.to_string()),
                _ => (),
            }
        }
        Ok(held)
    }

    fn take(&mut self, directory: &Path, folder: &Path) -> Result<Snapshot, String> {
        self.release()?;
        let bytes = fs::read(directory.join("screens.json")).map_err(|_| {
            concat!(
                r#"Start the test with `answer call "captureScreens" with {"image":"display.png"}` "#,
                "or supply displays, pointerX and pointerY for multiple screens."
            )
            .to_string()
        })?;
        let ([left, top, width, height], [pointer_x, pointer_y], rows): Desktop =
            serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        self.calls += 1;
        fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        let mut displays = Vec::new();
        for (i, ([x, y, r, b], scale)) in rows.into_iter().enumerate() {
            let name = format!("{}-{i}.png", self.calls);
            if let Err(why) = self.save(&directory.join(format!("{i}.png")), folder.join(&name)) {
                self.release()?;
                return Err(why);
            }
            displays.push(Still {
                image: format!("app:/data/modules/screen-capture/{name}"),
                left: x.into(),
                top: y.into(),
                width: (r - x).into(),
                height: (b - y).into(),
                scale,
                primary: i == 0,
            });
        }
        Ok(Snapshot {
            left: left.into(),
            top: top.into(),
            width: width.into(),
            height: height.into(),
            pointer_x,
            pointer_y,
            displays,
        })
    }

    fn save(&mut self, source: &Path, file: std::path::PathBuf) -> Result<(), String> {
        let image = fs::read(source).map_err(|e| e.to_string())?;
        #[cfg(windows)]
        {
            use super::api::windows_sys::Win32::{
                Foundation::GENERIC_WRITE,
                Storage::FileSystem::{
                    DELETE, FILE_FLAG_DELETE_ON_CLOSE, FILE_SHARE_DELETE, FILE_SHARE_READ,
                },
            };
            use std::{io::Write, os::windows::fs::OpenOptionsExt};
            let mut still = fs::OpenOptions::new()
                .create_new(true)
                .access_mode(GENERIC_WRITE | DELETE)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
                .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
                .open(file)
                .map_err(|e| e.to_string())?;
            still.write_all(&image).map_err(|e| e.to_string())?;
            self.held.push(still);
        }
        #[cfg(not(windows))]
        {
            fs::write(&file, image).map_err(|e| e.to_string())?;
            self.held.push(file);
        }
        Ok(())
    }
}

impl Operations for Provider {
    fn capture_screens(
        &mut self,
        context: &Context,
        _: CaptureScreensArgs,
    ) -> Result<Snapshot, String> {
        let directory = std::env::var_os("EXACT_TEST_DIRECTORY").ok_or("Missing test directory")?;
        self.take(Path::new(&directory), context.data_dir()?)
    }

    fn release_screens(&mut self, _: &Context, _: ReleaseScreensArgs) -> Result<bool, String> {
        self.release()
    }
}
