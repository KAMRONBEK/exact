//! Windows Known Folders, COM `IFileOpenDialog` pickers with parent `HWND`, cancellation,
//! lossless UTF-16 bookmarks, and `ReadDirectoryChangesW` watching (LLP 1279 step 5d, P12).

use super::pick_state::{decode_bookmark, encode_bookmark, make_picked_item, PickBookkeeping};
use crate::app_code::{query_platform_main, DesktopPlatformMainSlot};
use exact_service_files::{AppFolders, FileError, PickRequest, PickedBackend, PickedItem};
use serde_json::{json, Value as JsonValue};
use std::{
    cell::Cell,
    ffi::OsString,
    fs,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    ptr,
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        Arc,
    },
};
use windows::{
    core::{BOOL, HRESULT, PCWSTR, PWSTR},
    Win32::{
        Foundation::{ERROR_CANCELLED, HWND, LPARAM, WPARAM},
        System::{
            Com::{
                CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
            },
            Threading::GetCurrentThreadId,
        },
        UI::{
            Shell::{
                Common::COMDLG_FILTERSPEC, FOLDERID_LocalAppData, FileOpenDialog, IFileOpenDialog,
                SHGetKnownFolderPath, FOS_ALLOWMULTISELECT, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS,
                KNOWN_FOLDER_FLAG, SIGDN_FILESYSPATH,
            },
            WindowsAndMessaging::{EnumThreadWindows, KillTimer, PostMessageW, SetTimer, WM_CLOSE},
        },
    },
};

struct CoGuard(bool);
impl Drop for CoGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

unsafe fn pwstr_to_path(raw: PWSTR) -> PathBuf {
    let slice = raw.as_wide();
    let path = PathBuf::from(OsString::from_wide(slice));
    CoTaskMemFree(Some(raw.0.cast()));
    path
}

pub(super) fn known_local_app_data() -> PathBuf {
    if let Ok(raw) =
        unsafe { SHGetKnownFolderPath(&FOLDERID_LocalAppData, KNOWN_FOLDER_FLAG(0), None) }
    {
        if !raw.is_null() {
            let p = unsafe { pwstr_to_path(raw) };
            if !p.as_os_str().is_empty() {
                return p;
            }
        }
    }
    std::env::temp_dir()
}

/// Resolves Windows per-app folders through `exact_linux_api::app_dir`.
pub fn windows_app_folders(app_id: &str, dev: bool, assets_dir: Option<PathBuf>) -> AppFolders {
    let data = super::app_data_dir(&super::AppIdentity::new(app_id, dev));
    let caches = data.join("caches");
    let temp = exact_linux_api::app_dir(&std::env::temp_dir().join("Exact"), app_id, dev);
    for d in [&data, &caches, &temp] {
        let _ = fs::create_dir_all(d);
    }
    AppFolders {
        data,
        caches,
        temp,
        shared: None,
        assets: assets_dir,
    }
}

/// Lossless Windows bookmark storing raw UTF-16 code units (survives unpaired surrogates, B.17).
#[derive(Clone, Debug, PartialEq, Eq)]
struct WinBookmark {
    path_utf16: Vec<u16>,
    writable: bool,
    is_dir: bool,
}

fn ferr(code: &'static str, msg: impl Into<String>) -> FileError {
    FileError::new(code, msg)
}

impl WinBookmark {
    fn from_path(path: &Path, writable: bool, is_dir: bool) -> Self {
        Self {
            path_utf16: path.as_os_str().encode_wide().collect(),
            writable,
            is_dir,
        }
    }

    fn path(&self) -> PathBuf {
        PathBuf::from(OsString::from_wide(&self.path_utf16))
    }

    fn encode(&self) -> Result<String, FileError> {
        encode_bookmark(&json!({
            "v": 2,
            "path_utf16": self.path_utf16,
            "writable": self.writable,
            "is_dir": self.is_dir,
        }))
    }

    fn decode(raw: &str) -> Result<Self, FileError> {
        let v = decode_bookmark(raw, "Windows picked")?;
        let ver = v.get("v").and_then(JsonValue::as_u64).unwrap_or(0);
        let path_utf16 = if let Some(arr) = v.get("path_utf16").and_then(JsonValue::as_array) {
            arr.iter()
                .map(|i| {
                    i.as_u64()
                        .and_then(|u| u16::try_from(u).ok())
                        .ok_or_else(|| ferr("E_INVALID", "invalid UTF-16 code unit"))
                })
                .collect::<Result<Vec<_>, _>>()?
        } else if ver == 1 {
            v.get("path")
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .encode_utf16()
                .collect()
        } else {
            Vec::new()
        };
        if (ver != 1 && ver != 2) || path_utf16.is_empty() {
            return Err(ferr("E_INVALID", "unsupported bookmark version"));
        }
        Ok(Self {
            path_utf16,
            writable: v
                .get("writable")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false),
            is_dir: v
                .get("is_dir")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false),
        })
    }
}

unsafe extern "system" fn close_thread_window_cb(hwnd: HWND, _: LPARAM) -> BOOL {
    if !hwnd.0.is_null() {
        let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
    BOOL(1)
}

thread_local! {
    static CURRENT_DIALOG_CANCEL: Cell<*const AtomicBool> = const { Cell::new(ptr::null()) };
}

unsafe extern "system" fn cancel_poll_timer_proc(_: HWND, _: u32, _: usize, _: u32) {
    let flag = CURRENT_DIALOG_CANCEL.with(Cell::get);
    if !flag.is_null() && (*flag).load(Ordering::Acquire) {
        let _ = EnumThreadWindows(
            GetCurrentThreadId(),
            Some(close_thread_window_cb),
            LPARAM(0),
        );
    }
}

unsafe fn show_file_open_dialog(
    req: &PickRequest,
    parent: Option<HWND>,
    cancel: &AtomicBool,
    dialog_tid: &AtomicU32,
) -> Result<Vec<PathBuf>, FileError> {
    if cancel.load(Ordering::Acquire) {
        return Err(FileError::new("E_CANCELLED", "file picker cancelled"));
    }
    let _co = CoGuard(CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok());
    let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)
        .map_err(|e| {
            FileError::new(
                "E_UNAVAILABLE",
                format!("CoCreateInstance(FileOpenDialog): {e}"),
            )
        })?;

    let mut opts = dlg.GetOptions().unwrap_or_default() | FOS_FORCEFILESYSTEM;
    if req.is_dir {
        opts |= FOS_PICKFOLDERS;
    } else if req.multiple {
        opts |= FOS_ALLOWMULTISELECT;
    }
    let _ = dlg.SetOptions(opts);
    let title = to_wide(if req.is_dir {
        "Choose Folder"
    } else {
        "Choose File"
    });
    let _ = dlg.SetTitle(PCWSTR(title.as_ptr()));

    let (name_w, spec_w);
    if !req.is_dir && !req.types.is_empty() {
        let pats: Vec<String> = req
            .types
            .iter()
            .filter_map(|raw| {
                let t = raw.trim();
                if t.is_empty() || t.contains('/') {
                    return None;
                }
                let ext = t.trim_start_matches('.').trim_start_matches("*.");
                (!ext.is_empty()).then(|| format!("*.{ext}"))
            })
            .collect();
        if !pats.is_empty() {
            name_w = to_wide("Allowed Files");
            spec_w = to_wide(&pats.join(";"));
            let spec = [COMDLG_FILTERSPEC {
                pszName: PCWSTR(name_w.as_ptr()),
                pszSpec: PCWSTR(spec_w.as_ptr()),
            }];
            let _ = dlg.SetFileTypes(&spec);
        }
    }
    if cancel.load(Ordering::Acquire) {
        return Err(FileError::new("E_CANCELLED", "file picker cancelled"));
    }

    dialog_tid.store(GetCurrentThreadId(), Ordering::Release);
    CURRENT_DIALOG_CANCEL.with(|c| c.set(cancel as *const AtomicBool));
    let timer_id = SetTimer(None, 0, 50, Some(cancel_poll_timer_proc));
    let show_res = dlg.Show(parent);
    if timer_id != 0 {
        let _ = KillTimer(None, timer_id);
    }
    CURRENT_DIALOG_CANCEL.with(|c| c.set(ptr::null()));
    dialog_tid.store(0, Ordering::Release);

    if let Err(e) = show_res {
        if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) || cancel.load(Ordering::Acquire) {
            return Err(FileError::new("E_CANCELLED", "user cancelled file picker"));
        }
        return Err(FileError::new(
            "E_IO",
            format!("IFileOpenDialog::Show: {e}"),
        ));
    }
    if cancel.load(Ordering::Acquire) {
        return Err(FileError::new("E_CANCELLED", "user cancelled file picker"));
    }
    let arr = dlg
        .GetResults()
        .map_err(|e| FileError::new("E_IO", format!("GetResults: {e}")))?;
    let count = arr.GetCount().unwrap_or(0);
    let mut paths = Vec::with_capacity(count as usize);
    for i in 0..count {
        if let Ok(item) = arr.GetItemAt(i) {
            if let Ok(raw) = item.GetDisplayName(SIGDN_FILESYSPATH) {
                if !raw.is_null() {
                    paths.push(pwstr_to_path(raw));
                }
            }
        }
    }
    Ok(paths)
}

#[derive(Clone)]
struct ActiveWinPick {
    cancelled: Arc<AtomicBool>,
    dialog_tid: Arc<AtomicU32>,
}

impl ActiveWinPick {
    fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        let tid = self.dialog_tid.load(Ordering::Acquire);
        if tid != 0 {
            let _ = unsafe { EnumThreadWindows(tid, Some(close_thread_window_cb), LPARAM(0)) };
        }
    }
}

/// Per-session Windows COM `IFileOpenDialog` picker + lossless UTF-16 bookmarks (P12).
pub struct WindowsFilePicker {
    platform_main: DesktopPlatformMainSlot,
    book: PickBookkeeping<ActiveWinPick>,
}

impl WindowsFilePicker {
    pub fn new(_data_dir: PathBuf) -> Self {
        Self::new_with_platform(Arc::default())
    }

    pub fn new_with_platform(platform_main: DesktopPlatformMainSlot) -> Self {
        Self {
            platform_main,
            book: PickBookkeeping::default(),
        }
    }

    fn parent_hwnd(&self) -> Option<HWND> {
        query_platform_main(&self.platform_main, |h| h.windows_hwnd as usize)
            .filter(|&raw| raw != 0)
            .map(|raw| HWND(raw as *mut std::ffi::c_void))
    }

    /// Creates a lossless picked bookmark for `path` without opening a UI dialog (LLP 1197.001).
    pub fn make_bookmark_for_path(
        &self,
        path: &Path,
        writable: bool,
        _persist: bool,
    ) -> Result<String, FileError> {
        WinBookmark::from_path(path, writable, path.is_dir()).encode()
    }
}

impl PickedBackend for WindowsFilePicker {
    fn pick(&self, request: &PickRequest) -> Result<Vec<PickedItem>, FileError> {
        self.pick_for(0, 0, request)
    }

    fn pick_for(
        &self,
        opening: u64,
        request_id: u64,
        request: &PickRequest,
    ) -> Result<Vec<PickedItem>, FileError> {
        let (cancel, dialog_tid) = (
            Arc::new(AtomicBool::new(false)),
            Arc::new(AtomicU32::new(0)),
        );
        self.book.begin(
            opening,
            request_id,
            ActiveWinPick {
                cancelled: cancel.clone(),
                dialog_tid: dialog_tid.clone(),
            },
        )?;
        let res =
            unsafe { show_file_open_dialog(request, self.parent_hwnd(), &cancel, &dialog_tid) };
        self.book.cancels.finish(opening, request_id);
        let paths = res?;
        if paths.is_empty() {
            return Err(ferr("E_CANCELLED", "user cancelled file picker"));
        }
        paths
            .into_iter()
            .map(|path| {
                let bookmark =
                    WinBookmark::from_path(&path, request.writable, path.is_dir()).encode()?;
                Ok(make_picked_item(path, bookmark, 0))
            })
            .collect()
    }

    fn cancel_pick(&self, opening: u64, request_id: u64) {
        self.book
            .cancels
            .cancel(opening, request_id, |a| a.cancel());
    }
    fn cancel_opening(&self, opening: u64) {
        self.book.cancels.cancel_opening(opening, |a| a.cancel());
    }

    fn open_picked(&self, bookmark: &str, writable: bool) -> Result<PickedItem, FileError> {
        let bm = WinBookmark::decode(bookmark)?;
        if writable && !bm.writable {
            return Err(FileError::new(
                "E_DENIED",
                "picked document grant is read-only",
            ));
        }
        self.book.open_lease(bm.path(), bookmark)
    }

    fn release_picked(&self, lease_id: u64) {
        self.book.release_lease(lease_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn b17_unpaired_surrogate_bookmark_round_trips_losslessly() {
        let mut wide: Vec<u16> = "C:\\temp\\bad_".encode_utf16().collect();
        wide.push(0xD800);
        wide.extend("_file.txt".encode_utf16());
        let path = PathBuf::from(OsString::from_wide(&wide));
        let dec =
            WinBookmark::decode(&WinBookmark::from_path(&path, true, false).encode().unwrap())
                .unwrap();
        assert_eq!(
            dec.path().as_os_str().encode_wide().collect::<Vec<_>>(),
            wide
        );
    }

    #[test]
    fn b16_b18_windows_picker_hwnd_cancel_and_no_grants_file() {
        let tmp = tempfile::tempdir().unwrap();
        let slot: DesktopPlatformMainSlot = Arc::default();
        let sentinel = 0x000B_CAFEusize;
        *slot.lock().unwrap() = Some(Arc::new(move |closure, done| {
            let mut h = exact_library_session::abi::PlatformHandles::empty(
                exact_library_session::abi::platform_kind::WINDOWS,
            );
            h.windows_hwnd = sentinel as *mut std::ffi::c_void;
            closure.run_with(&h);
            done(Ok(()));
        }));
        let picker = WindowsFilePicker::new_with_platform(slot);
        assert_eq!(picker.parent_hwnd().unwrap().0 as usize, sentinel);
        picker.cancel_pick(5, 11);
        assert_eq!(
            picker
                .pick_for(5, 11, &PickRequest::default())
                .unwrap_err()
                .code,
            "E_CANCELLED"
        );
        let f = tmp.path().join("doc.txt");
        fs::write(&f, b"hi").unwrap();
        let bm = picker.make_bookmark_for_path(&f, true, true).unwrap();
        assert!(picker.open_picked(&bm, true).is_ok());
        assert!(!tmp.path().join("picked-grants.json").exists());
    }
}
