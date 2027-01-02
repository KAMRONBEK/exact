//! Copy a file into the Screenshots folder that Windows selects for this user.
use exact_app::{blocking, files, Error};
use exact_fs::copy_screenshot;
use exact_types::{SaveScreenshotOptions, SCREENSHOT_READS};
use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf, ptr::null_mut};
use windows_sys::Win32::{
    Globalization::lstrlenW,
    System::Com::CoTaskMemFree,
    UI::Shell::{FOLDERID_Screenshots, SHGetKnownFolderPath, KF_FLAG_CREATE},
};

#[derive(Default)]
pub struct Provider;

exact_app::export!(Provider: saveScreenshot);

impl Provider {
    async fn save_screenshot(&self, args: SaveScreenshotOptions) -> Result<String, Error> {
        let data = files::dirs().await?.data;
        blocking(move || save(&data, args, screenshots))
            .await?
            .map_err(|reason| Error::code("E_SCREENSHOT", reason))
    }
}

fn save(
    app: &std::path::Path,
    args: SaveScreenshotOptions,
    resolve: impl FnOnce() -> Result<PathBuf, String>,
) -> Result<String, String> {
    let created = copy_screenshot(
        app,
        SCREENSHOT_READS,
        &args.path,
        &args.destination,
        resolve,
    )?;
    Ok(if created { "saved" } else { "exists" }.into())
}

fn screenshots() -> Result<PathBuf, String> {
    let mut path = null_mut();
    // The shell returns a terminated UTF-16 string on success. Free its buffer even on failure.
    unsafe {
        let result = SHGetKnownFolderPath(
            &FOLDERID_Screenshots,
            KF_FLAG_CREATE as u32,
            null_mut(),
            &mut path,
        );
        let folder = if result < 0 || path.is_null() {
            Err(format!(
                "Windows could not open Screenshots (0x{result:08x})"
            ))
        } else {
            let units = std::slice::from_raw_parts(path, lstrlenW(path) as usize);
            Ok(PathBuf::from(OsString::from_wide(units)))
        };
        CoTaskMemFree(path.cast());
        folder
    }
}

#[cfg(test)]
#[test]
fn redirected_save_keeps_the_first_file() {
    let app = std::env::temp_dir().join(format!("screenshots-{}", std::process::id()));
    let folder = app.join("redirected");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(app.join("shot.png"), b"first").unwrap();
    let run = || {
        save(
            &app,
            SaveScreenshotOptions {
                path: "app:/data/shot.png".into(),
                destination: "screenshots:/Shot.png".into(),
            },
            || Ok(folder.clone()),
        )
        .unwrap()
    };
    assert_eq!(run(), "saved");
    std::fs::write(app.join("shot.png"), b"second").unwrap();
    assert_eq!(run(), "exists");
    assert_eq!(std::fs::read(folder.join("Shot.png")).unwrap(), b"first");
    std::fs::remove_dir_all(app).unwrap();
}
