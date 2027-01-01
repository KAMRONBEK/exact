//! Read the files that another application offers without a path.
use super::*;
use crate::drops::{promised, Promised};
use std::{
    io::{self, BufReader, Read},
    os::windows::io::AsRawHandle,
};
use windows::{
    core::{AgileReference, PCWSTR},
    Win32::{
        Foundation::HANDLE,
        System::{Com::StructuredStorage::CreateStreamOnHGlobal, Memory::GlobalSize},
    },
};

/// How long a drop waits for the copies. Windows marks a window as not responding
/// [after five seconds](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-ishungappwindow).
/// A copy that takes longer goes on if the other application still gives the bytes.
const RECEIVING: Duration = Duration::from_secs(4);

const STORAGE: &str =
    "The other app gives it as an OLE storage (IStorage) and not as a file. Save it first.";
const WITHHELD: &str = "The other app did not give its contents. Save it first.";

fn shell_format(name: PCWSTR) -> FORMATETC {
    format(unsafe { RegisterClipboardFormatW(name) } as u16)
}

/// The names of the files that `data` has without a path.
pub(super) fn described(data: &IDataObject, link: bool) -> Names {
    let names = shell_format(CFSTR_FILEDESCRIPTORW);
    if unsafe { data.QueryGetData(&names) } != S_OK {
        return Names::None;
    }
    let files = block(data, &names, |memory| {
        unsafe {
            let size = GlobalSize(memory);
            clipboard::locked(memory, |bytes| {
                let bytes = std::slice::from_raw_parts(bytes.cast::<u8>(), size);
                Ok(promised(bytes, link))
            })
        }
        .ok()
    });
    files.unwrap_or(Names::None)
}

/// Copy the files before Windows tells the other application that the drop has ended.
pub(super) fn receive(offer: Arc<Offer>, room: u64, data: &IDataObject) -> Opened {
    let (tx, files) = mpsc::channel();
    let Ok(data) = AgileReference::new(data) else {
        let _ = tx.send(Err(WITHHELD.into()));
        return files;
    };
    let worker = thread::Builder::new().spawn(move || {
        let _ = tx.send(copy(&offer, room, data));
    });
    if let Ok(worker) = worker {
        // This wait answers COM, which the worker needs when the source lives on this thread. Another
        // drag can come in meanwhile, and `Targets::receives_drop` has closed the window to it.
        let ended = [HANDLE(worker.as_raw_handle())];
        let _ = unsafe { CoWaitForMultipleHandles(0, RECEIVING.as_millis() as u32, &ended) };
    }
    files
}

fn copy(
    offer: &Offer,
    room: u64,
    data: AgileReference<IDataObject>,
) -> std::result::Result<Vec<(std::fs::File, String)>, String> {
    let _apartment = Apartment::enter(COINIT_MULTITHREADED).map_err(|why| why.message())?;
    let source = data.resolve();
    drop(data);
    let source = source.map_err(|_| WITHHELD)?;
    offer.receive(room, |index, file| open_contents(&source, index, file))
}

struct Medium(STGMEDIUM);

impl Drop for Medium {
    fn drop(&mut self) {
        unsafe { ReleaseStgMedium(&mut self.0) }
    }
}

struct Contents {
    // It reads from the medium, so it goes first.
    stream: IStream,
    _medium: Medium,
}

impl Read for Contents {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let mut read = 0;
        let room = into.len().min(u32::MAX as usize) as u32;
        let result = unsafe { (self.stream).Read(into.as_mut_ptr().cast(), room, Some(&mut read)) };
        result.ok().map_err(|why| io::Error::other(why.message()))?;
        Ok(read as usize)
    }
}

fn open_contents(data: &IDataObject, index: usize, file: &Promised) -> io::Result<impl Read> {
    let wanted = FORMATETC {
        lindex: index as i32,
        tymed: (TYMED_ISTREAM.0 | TYMED_HGLOBAL.0) as u32,
        ..shell_format(CFSTR_FILECONTENTS)
    };
    let Ok(medium) = (unsafe { data.GetData(&wanted) }) else {
        let storage = FORMATETC {
            tymed: TYMED_ISTORAGE.0 as u32,
            ..wanted
        };
        let stored = unsafe { data.QueryGetData(&storage) } == S_OK;
        return Err(io::Error::other(if stored { STORAGE } else { WITHHELD }));
    };
    let medium = Medium(medium);
    let kind = medium.0.tymed as i32;
    let (stream, size) = unsafe {
        if kind == TYMED_ISTREAM.0 {
            ((*medium.0.u.pstm).clone(), None)
        } else if kind == TYMED_HGLOBAL.0 && !medium.0.u.hGlobal.is_invalid() {
            // The block can be longer than the file.
            (
                CreateStreamOnHGlobal(medium.0.u.hGlobal, false).ok(),
                file.size,
            )
        } else if kind == TYMED_ISTORAGE.0 {
            return Err(io::Error::other(STORAGE));
        } else {
            (None, None)
        }
    };
    let stream = stream.ok_or_else(|| io::Error::other(WITHHELD))?;
    // A source leaves the stream at the end of the data
    // (https://learn.microsoft.com/windows/win32/api/objidl/nf-objidl-idataobject-getdata).
    // A stream that cannot seek is at the start.
    let _ = unsafe { stream.Seek(0, STREAM_SEEK_SET, None) };
    let contents = Contents {
        stream,
        _medium: medium,
    };
    // Each read can be a call to another process.
    let contents = BufReader::with_capacity(256 << 10, contents);
    Ok(contents.take(size.unwrap_or(u64::MAX)))
}
