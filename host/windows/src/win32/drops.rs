//! The window as an OLE drop target for its elements (LLP 1263.003).
mod contents;
use super::{engine::tick, error, Message, Sender, Targets, WM_APP};
use crate::{
    clipboard,
    drops::{names, Data, Names, Offer, Opened},
};
use std::{
    cell::RefCell,
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Weak},
    thread,
    time::Duration,
};
use windows::{
    core::{implement, w, Interface, Ref, Result, HSTRING},
    Win32::{
        Foundation::{E_POINTER, HWND, POINT, POINTL, S_OK},
        Graphics::Gdi::ScreenToClient,
        System::{Com::*, DataExchange::RegisterClipboardFormatW, Ole::*, SystemServices::*},
        UI::{
            Input::KeyboardAndMouse::IsWindowEnabled,
            Shell::*,
            WindowsAndMessaging::{MessageBoxW, MB_ICONERROR},
        },
    },
};

/// The window has to say why a drop failed.
pub(super) const FAILED: u32 = WM_APP + 58;

/// How long a drop waits for its files to open. The other application can remove them after it.
const OPENING: Duration = Duration::from_secs(1);

pub(super) type Wake = Option<Weak<Sender<Message>>>;

/// Keeps the registration. Drop it on the window thread, before the window goes.
pub(super) struct Registered(HWND);

impl Drop for Registered {
    fn drop(&mut self) {
        // It fails for a window that is gone, which has no registration left.
        let _ = unsafe { RevokeDragDrop(self.0) };
    }
}

pub(super) fn register(
    hwnd: super::HWND,
    targets: &Targets,
    sender: Wake,
) -> std::result::Result<Registered, String> {
    let hwnd = HWND(hwnd);
    let target: IDropTarget = Target {
        hwnd,
        targets: targets.clone(),
        sender,
        offer: RefCell::default(),
        // Without it only the picture of the dragged item is missing.
        picture: unsafe { CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER) }
            .ok(),
    }
    .into();
    unsafe { RegisterDragDrop(hwnd, &target) }.map_err(|_| error("RegisterDragDrop"))?;
    Ok(Registered(hwnd))
}

pub(super) fn report(hwnd: super::HWND, targets: &Targets) {
    if let Some(why) = targets.drop_failure() {
        let title = w!("Could not take what was dropped");
        unsafe { MessageBoxW(Some(HWND(hwnd)), &HSTRING::from(why), title, MB_ICONERROR) };
    }
}

#[implement(IDropTarget, Agile = false)]
struct Target {
    hwnd: HWND,
    targets: Targets,
    sender: Wake,
    offer: RefCell<Option<Arc<Offer>>>,
    picture: Option<IDropTargetHelper>,
}

impl Target {
    fn client(&self, point: &POINTL) -> Option<(i32, i32)> {
        let mut at = POINT {
            x: point.x,
            y: point.y,
        };
        // A modal dialog or menu of the system disables the window.
        let open = unsafe {
            IsWindowEnabled(self.hwnd).as_bool() && ScreenToClient(self.hwnd, &mut at).as_bool()
        };
        open.then_some((at.x, at.y))
    }

    fn turn(&self, needed: bool) {
        if needed {
            tick(&self.targets, &self.sender);
        }
    }

    /// Only a source that allows a copy gets one. Nothing here moves or links.
    fn over(&self, point: &POINTL, allowed: DROPEFFECT) -> DROPEFFECT {
        let offer = self.offer.borrow().clone();
        let offer = offer.filter(|_| allowed.contains(DROPEFFECT_COPY));
        let Some((offer, at)) = offer.zip(self.client(point)) else {
            self.turn(self.targets.drag_left());
            return DROPEFFECT_NONE;
        };
        self.turn(self.targets.drag_over(&offer, at));
        match self.targets.takes_drop(&offer) {
            Some(_) => DROPEFFECT_COPY,
            None => DROPEFFECT_NONE,
        }
    }

    fn enter(&self, data: &IDataObject) {
        let Some((offer, paths)) = offered(data) else {
            self.offer.take();
            return;
        };
        self.offer.replace(Some(offer.clone()));
        if let Some(paths) = paths {
            let (targets, sender) = (self.targets.clone(), self.sender.clone());
            // A path can name a network drive that answers late. No element takes the files before.
            let _ = thread::Builder::new().spawn(move || {
                let files = names(paths, shortcut);
                if targets.drag_named(&offer, files) {
                    tick(&targets, &sender);
                }
            });
        }
    }

    fn release(&self, data: &IDataObject, point: &POINTL, allowed: DROPEFFECT) -> DROPEFFECT {
        let offer = self.offer.take();
        let offer = offer.filter(|_| allowed.contains(DROPEFFECT_COPY));
        let taken = offer.and_then(|offer| {
            let at = self.client(point)?;
            self.targets.takes_drop(&offer)?;
            Some((offer, at))
        });
        let Some((offer, at)) = taken else {
            self.turn(self.targets.drag_left());
            return DROPEFFECT_NONE;
        };
        let data = Data {
            text: text(data, &clipboard::drag_format()),
            link: text(data, &link_format()),
            files: if offer.has_files() {
                Some(open(offer.clone()))
            } else {
                let room = self.targets.receives_drop(&offer);
                room.map(|room| contents::receive(offer.clone(), room, data))
            },
        };
        self.turn(self.targets.dropped(&offer, at, data));
        DROPEFFECT_COPY
    }
}

/// Open the files before Windows tells the other application that the drop has ended.
fn open(offer: Arc<Offer>) -> Opened {
    let (tx, files) = mpsc::channel();
    let (done, opened) = mpsc::channel::<()>();
    let _ = thread::Builder::new().spawn(move || {
        let _ = tx.send(offer.open());
        drop(done);
    });
    let _ = opened.recv_timeout(OPENING);
    files
}

fn format(id: u16) -> FORMATETC {
    FORMATETC {
        cfFormat: id,
        ..clipboard::drag_format()
    }
}

fn link_format() -> FORMATETC {
    format(unsafe { RegisterClipboardFormatW(w!("UniformResourceLocatorW")) } as u16)
}

/// What a drag carries, and the paths of its files.
fn offered(data: &IDataObject) -> Option<(Arc<Offer>, Option<Vec<PathBuf>>)> {
    let has = |format: &FORMATETC| unsafe { data.QueryGetData(format) } == S_OK;
    let (text, link) = (has(&clipboard::drag_format()), has(&link_format()));
    let drop = format(CF_HDROP.0);
    let paths = has(&drop).then(|| paths(data, &drop)).flatten();
    let files = match paths {
        Some(_) => Names::Reading,
        None => contents::described(data, link),
    };
    if files == Names::None && !text && !link {
        return None;
    }
    Some((Offer::new(files, text, link), paths))
}

/// Read a block of memory that the source gives for `format`, and release it.
fn block<T>(
    data: &IDataObject,
    format: &FORMATETC,
    read: impl FnOnce(windows::Win32::Foundation::HGLOBAL) -> Option<T>,
) -> Option<T> {
    unsafe {
        let mut medium = data.GetData(format).ok()?;
        let held = medium.tymed == TYMED_HGLOBAL.0 as u32 && !medium.u.hGlobal.is_invalid();
        let value = held.then(|| read(medium.u.hGlobal)).flatten();
        ReleaseStgMedium(&mut medium);
        value
    }
}

fn text(data: &IDataObject, format: &FORMATETC) -> Option<String> {
    block(data, format, |memory| {
        unsafe { clipboard::dropped(memory) }.ok()
    })
}

fn paths(data: &IDataObject, format: &FORMATETC) -> Option<Vec<PathBuf>> {
    block(data, format, |memory| {
        let drop = HDROP(memory.0);
        let count = unsafe { DragQueryFileW(drop, u32::MAX, None) };
        // More than a drop can hold needs no names.
        let all = (0..count.min(crate::files::MAX_BATCH as u32 + 1)).map(|index| {
            let mut path = vec![0; unsafe { DragQueryFileW(drop, index, None) } as usize + 1];
            let len = unsafe { DragQueryFileW(drop, index, Some(&mut path)) } as usize;
            PathBuf::from(OsString::from_wide(&path[..len]))
        });
        Some(all.collect())
    })
}

/// COM on a worker. Every object of the worker has to go before it.
struct Apartment;

impl Apartment {
    fn enter(kind: COINIT) -> Result<Self> {
        unsafe { CoInitializeEx(None, kind) }.ok()?;
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

/// The path in a shortcut, as it was saved. Windows shows no dialog about a target that has gone.
fn shortcut(path: &Path) -> Option<PathBuf> {
    let _apartment = Apartment::enter(COINIT_APARTMENTTHREADED).ok()?;
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = link.cast().ok()?;
        file.Load(&HSTRING::from(path), STGM_READ).ok()?;
        let mut target = [0; 1024];
        link.GetPath(&mut target, std::ptr::null_mut(), 0).ok()?;
        let end = target.iter().position(|&unit| unit == 0)?;
        (end > 0).then(|| PathBuf::from(OsString::from_wide(&target[..end])))
    }
}

/// Run what OLE asks for. It must never see a panic.
fn guard<T>(run: impl FnOnce() -> T) -> Option<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).ok()
}

fn answer(
    effect: *mut DROPEFFECT,
    choose: impl FnOnce(DROPEFFECT) -> DROPEFFECT,
) -> Result<DROPEFFECT> {
    if effect.is_null() {
        return Err(E_POINTER.into());
    }
    let allowed = unsafe { effect.replace(DROPEFFECT_NONE) };
    let chosen = guard(|| choose(allowed)).unwrap_or(DROPEFFECT_NONE);
    unsafe { effect.write(chosen) };
    Ok(chosen)
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        point: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let chosen = answer(effect, |allowed| {
            if let Some(data) = data.as_ref() {
                self.enter(data);
            }
            self.over(point, allowed)
        })?;
        if let Some((picture, data)) = self.picture.as_ref().zip(data.as_ref()) {
            let at = POINT {
                x: point.x,
                y: point.y,
            };
            let _ = unsafe { picture.DragEnter(self.hwnd, data, &at, chosen) };
        }
        Ok(())
    }

    fn DragOver(
        &self,
        _: MODIFIERKEYS_FLAGS,
        point: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let chosen = answer(effect, |allowed| self.over(point, allowed))?;
        if let Some(picture) = &self.picture {
            let at = POINT {
                x: point.x,
                y: point.y,
            };
            let _ = unsafe { picture.DragOver(&at, chosen) };
        }
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        guard(|| {
            self.offer.take();
            self.turn(self.targets.drag_left());
        });
        if let Some(picture) = &self.picture {
            let _ = unsafe { picture.DragLeave() };
        }
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        point: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let chosen = answer(effect, |allowed| match data.as_ref() {
            Some(data) => self.release(data, point, allowed),
            None => DROPEFFECT_NONE,
        })?;
        if let Some((picture, data)) = self.picture.as_ref().zip(data.as_ref()) {
            let at = POINT {
                x: point.x,
                y: point.y,
            };
            let _ = unsafe { picture.Drop(data, &at, chosen) };
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/drops/source.rs"]
mod tests;
