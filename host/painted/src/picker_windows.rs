//! Windows app roots; lookup is read-only and never invents a HOME fallback.
#![allow(unsafe_code)]

use exact_runner::DataError;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::UI::Shell::{FOLDERID_LocalAppData, SHGetKnownFolderPath};

struct Folder(*mut u16);
impl Drop for Folder {
    fn drop(&mut self) {
        // SAFETY: SHGetKnownFolderPath owns this allocation on either outcome;
        // its contract requires CoTaskMemFree, which also accepts null.
        unsafe { CoTaskMemFree(self.0.cast()) }
    }
}

pub(crate) fn local_app_data() -> Result<PathBuf, DataError> {
    let mut path = Folder(std::ptr::null_mut());
    // SAFETY: valid GUID and output pointer; null token selects current user.
    let status = unsafe {
        SHGetKnownFolderPath(&FOLDERID_LocalAppData, 0, std::ptr::null_mut(), &mut path.0)
    };
    if status < 0 || path.0.is_null() {
        return Err(DataError::Unavailable(format!(
            "app storage LocalAppData lookup failed (HRESULT {status:#x})"
        )));
    }
    // SAFETY: successful API output is a live, NUL-terminated UTF-16 string
    // until the Folder guard frees it after this owned copy.
    let value = unsafe {
        let mut length = 0;
        while *path.0.add(length) != 0 {
            length += 1;
        }
        OsString::from_wide(std::slice::from_raw_parts(path.0, length))
    };
    let path = PathBuf::from(value);
    if !path.is_absolute() {
        return Err(DataError::Unavailable(
            "app storage LocalAppData is not absolute".into(),
        ));
    }
    Ok(path)
}

pub(super) fn bases(local: &Path, app: &str) -> Result<(PathBuf, PathBuf), DataError> {
    if !local.is_absolute() || !super::identity(app) {
        return Err(DataError::Unavailable(
            "unsafe Windows app storage root or identity".into(),
        ));
    }
    let base = local.join("exact").join(app);
    Ok((base.join("data"), base))
}

/// The volume and file ID distinguish a replacement, even with the same
/// size and times. The change time catches rewrites that restore write time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AppFileStamp {
    volume: u64,
    id: [u8; 16],
    size: u64,
    written: i64,
    changed: i64,
}

/// [Handle metadata](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-getfileinformationbyhandleex)
/// must identify both the file and its revision before pixels can be reused.
pub(super) fn stamp(file: &std::fs::File) -> Option<AppFileStamp> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FileBasicInfo, FileIdInfo, FileStandardInfo, GetFileInformationByHandleEx, FILE_BASIC_INFO,
        FILE_ID_INFO, FILE_STANDARD_INFO,
    };
    fn read<T: Default>(file: &std::fs::File, class: i32) -> Option<T> {
        let mut info = T::default();
        // SAFETY: Each call pairs the information class with its output
        // structure. Both the handle and the buffer live through the call.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                class,
                (&raw mut info).cast(),
                std::mem::size_of::<T>() as u32,
            )
        };
        (ok != 0).then_some(info)
    }
    let standard: FILE_STANDARD_INFO = read(file, FileStandardInfo)?;
    if standard.Directory {
        return None;
    }
    let id: FILE_ID_INFO = read(file, FileIdInfo)?;
    if id.FileId.Identifier == [0; 16] || id.FileId.Identifier == [0xff; 16] {
        return None;
    }
    let basic: FILE_BASIC_INFO = read(file, FileBasicInfo)?;
    Some(AppFileStamp {
        volume: id.VolumeSerialNumber,
        id: id.FileId.Identifier,
        size: standard.EndOfFile as u64,
        written: basic.LastWriteTime,
        changed: basic.ChangeTime,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_replacement_or_rewrite_with_the_same_size_and_write_time_has_a_new_stamp() {
        let dir = crate::TestDir::new("exact-painted-windows-stamp");
        let (name, next) = (dir.join("avatar.png"), dir.join("avatar.png.next"));
        let stamp_of = |path: &Path| stamp(&std::fs::File::open(path).unwrap()).unwrap();
        std::fs::write(&name, b"aaaa").unwrap();
        let first = stamp_of(&name);
        assert_eq!(first, stamp_of(&name), "unchanged");
        let written = std::fs::metadata(&name).unwrap().modified().unwrap();

        // Give the replacement the original's size and write time.
        std::fs::write(&next, b"bbbb").unwrap();
        std::fs::File::options()
            .write(true)
            .open(&next)
            .unwrap()
            .set_modified(written)
            .unwrap();
        std::fs::rename(&next, &name).unwrap();
        let replaced = stamp_of(&name);
        assert_eq!(
            (replaced.size, replaced.written),
            (first.size, first.written)
        );
        assert_ne!(replaced.id, first.id);

        // Wait for the volume's clock to advance before restoring the
        // original write time on an in-place rewrite.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            std::fs::write(&next, b"tick").unwrap();
            if stamp_of(&next).changed != replaced.changed {
                break;
            }
            assert!(std::time::Instant::now() < deadline, "unchanged file clock");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        std::fs::write(&name, b"cccc").unwrap();
        std::fs::File::options()
            .write(true)
            .open(&name)
            .unwrap()
            .set_modified(written)
            .unwrap();
        let rewritten = stamp_of(&name);
        assert_eq!(
            (rewritten.id, rewritten.size, rewritten.written),
            (replaced.id, replaced.size, replaced.written)
        );
        assert_ne!(rewritten.changed, replaced.changed);

        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;
        let folder = std::os::windows::fs::OpenOptionsExt::custom_flags(
            std::fs::File::options().read(true),
            FILE_FLAG_BACKUP_SEMANTICS,
        )
        .open(&*dir)
        .unwrap();
        assert!(stamp(&folder).is_none(), "a folder");
    }

    #[test]
    fn an_app_file_has_the_stamp_of_the_file_a_read_reaches() {
        if !crate::own_process() {
            return;
        }
        let dir = crate::TestDir::new("exact-painted-windows-walk-stamp");
        let (cache, outside) = (dir.join("cache"), dir.join("outside"));
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        crate::picker::set_roots(dir.join("data"), cache.clone(), dir.join("tmp"));
        std::fs::write(cache.join("avatar.png"), b"pixels").unwrap();
        let path = "app:/cache/avatar.png";
        let reached = crate::picker::open(path).unwrap();
        assert_eq!(crate::picker::stamp(path), stamp(&reached));
        assert_eq!(crate::picker::stamp(path).unwrap().size, 6);
        drop(reached);
        std::fs::remove_file(cache.join("avatar.png")).unwrap();
        assert_eq!(crate::picker::stamp(path), None, "removed");

        // Only the joined path follows a junction in the app's folder.
        std::fs::write(outside.join("elsewhere.png"), b"pixels").unwrap();
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(cache.join("linked"))
            .arg(&outside)
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
        assert!(cache.join("linked/elsewhere.png").is_file());
        let path = "app:/cache/linked/elsewhere.png";
        assert!(crate::picker::open(path).is_none());
        assert_eq!(crate::picker::stamp(path), None);
    }

    #[test]
    fn known_folder_is_absolute_and_does_not_need_home() {
        const CHILD: &str = "EXACT_WINDOWS_KNOWN_FOLDER_TEST";
        if std::env::var_os(CHILD).is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "picker::windows::tests::known_folder_is_absolute_and_does_not_need_home",
                ])
                .env(CHILD, "1")
                .env_remove("HOME")
                .env_remove("LOCALAPPDATA")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }
        assert!(local_app_data().unwrap().is_absolute());
    }

    #[test]
    fn app_and_scratch_identities_are_native_leaves() {
        let base = Path::new(r"C:\owned café\Local App Data");
        let (data, cache) = bases(base, "com.exact.app").unwrap();
        assert_eq!(data, base.join("exact/com.exact.app/data"));
        assert_eq!(cache, base.join("exact/com.exact.app"));
        assert_ne!(data, bases(base, "com.exact.other").unwrap().0);
        assert!(bases(Path::new("relative"), "com.exact.app").is_err());
        for name in [
            "", ".", "..", "CON", "con.txt", "LPT1", "app.", "app ", "C:app", r"a\b", "a/b",
        ] {
            assert!(!super::super::identity(name), "{name:?}");
            assert!(bases(base, name).is_err(), "{name:?}");
        }
    }

    #[test]
    fn all_logical_roots_refuse_windows_aliases_before_root_selection() {
        let base = Path::new(r"C:\owned café\Local App Data\exact\test.app");
        for (logical, selected) in [("data", "data"), ("cache", "cache"), ("tmp", "temporary")] {
            for part in [
                r"..\outside",
                r"C:\outside",
                "C:relative",
                r"\rooted",
                r"\\server\share",
                r"\\?\C:\outside",
                "a:stream",
                "NUL",
                "con.txt",
                "LPT³.log",
                "trailing.",
                "trailing ",
                "a\0b",
                "a\u{7f}b",
                "a?b",
                "a//b",
                "../cache",
                "nested/../data",
            ] {
                let path = format!("app:/{logical}/{part}");
                assert!(
                    super::super::resolve_from(&path, || panic!("invalid input selected roots"))
                        .is_none(),
                    "{path:?}"
                );
            }
            let path = format!("app:/{logical}/folder café/图像.png");
            let actual = super::super::resolve_from(&path, || {
                [
                    base.join("data"),
                    base.join("cache"),
                    base.join("temporary"),
                ]
            })
            .unwrap();
            assert_eq!(actual, base.join(selected).join("folder café/图像.png"));
        }
    }

    #[test]
    fn agent_without_storage_selects_no_known_folder() {
        const CHILD: &str = "EXACT_WINDOWS_EMPTY_STORAGE_TEST";
        if std::env::var_os(CHILD).is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "picker::windows::tests::agent_without_storage_selects_no_known_folder",
                ])
                .env(CHILD, "1")
                .env("EXACT_AGENT", "1")
                .env_remove("EXACT_AGENT_STORAGE")
                .env_remove("HOME")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }
        assert!(super::super::app_dirs("com.exact.no-storage")
            .unwrap()
            .is_none());
    }
}
