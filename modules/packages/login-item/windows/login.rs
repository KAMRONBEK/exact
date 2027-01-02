//! Current-user registration for an unpackaged executable.
use std::{os::windows::ffi::OsStrExt, path::Path, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
    System::Registry::*,
    UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
};

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn command(exe: &Path) -> Vec<u16> {
    let mut command = vec![u16::from(b'"')];
    command.extend(exe.as_os_str().encode_wide());
    command.extend(wide(&format!("\" {}", super::LOGIN_ARGUMENT)));
    command
}

pub fn registration(id: &str, change: Option<bool>) -> Result<bool, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
    update(&key, &wide(&format!("Exact.{id}")), &command(&exe), change)
}

fn check(code: u32) -> Result<(), String> {
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(format!(
            "Start at login: {}",
            std::io::Error::from_raw_os_error(code as i32)
        ))
    }
}

fn update(
    key: &[u16],
    name: &[u16],
    command: &[u16],
    change: Option<bool>,
) -> Result<bool, String> {
    let read = || {
        let mut value = [0u16; 261];
        let mut bytes = size_of_val(&value) as u32;
        let code = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_SZ,
                null_mut(),
                value.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        if code == ERROR_FILE_NOT_FOUND {
            return Ok(false);
        }
        check(code)?;
        if value.get(..bytes as usize / 2) != Some(command) {
            return Err(
                "Another copy of this app owns the login item. Turn off Start at login in that copy first."
                    .into(),
            );
        }
        Ok(true)
    };
    let registered = read()?;
    let Some(enable) = change.filter(|&enable| enable != registered) else {
        return Ok(registered);
    };
    if enable && command.len() > 261 {
        return Err(
            "Move this app to a shorter path. A login command can have at most 260 characters."
                .into(),
        );
    }
    unsafe {
        check(if enable {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                command.as_ptr().cast(),
                size_of_val(command) as u32,
            )
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr())
        })?;
    }
    read()
}

pub fn settings() -> Result<bool, String> {
    let uri = wide("ms-settings:startupapps");
    let result = unsafe {
        ShellExecuteW(
            null_mut(),
            null_mut(),
            uri.as_ptr(),
            null_mut(),
            null_mut(),
            SW_SHOWNORMAL,
        )
    };
    if result as isize <= 32 {
        return Err("Open Startup in Windows Settings under Apps.".into());
    }
    Ok(true)
}

#[test]
fn registration_reads_back_the_exact_command_and_leaves_other_apps_alone() {
    let key = wide(&format!(r"Software\ExactLoginTest-{}", std::process::id()));
    struct Cleanup(Vec<u16>);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            unsafe {
                RegDeleteKeyW(HKEY_CURRENT_USER, self.0.as_ptr());
            }
        }
    }
    let cleanup = Cleanup(key);
    let key = &cleanup.0;
    let name = wide("app");
    let exe = command(Path::new(r"C:\My tools\画像.exe"));
    assert_eq!(exe, wide(r#""C:\My tools\画像.exe" --exact-login"#));
    let change = |value| update(key, &name, &exe, value).unwrap();
    assert!(!change(None));
    assert!(update(key, &name, &[1; 262], Some(true)).is_err());
    assert!(change(Some(true)));
    assert!(change(None));
    assert!(update(key, &name, &wide("other"), Some(false)).is_err());
    assert!(change(None));
    assert!(!change(Some(false)));
    assert!(!change(None));
}
