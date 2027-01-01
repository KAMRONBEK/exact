//! A stand-in source of a drag: the shell's own data object, filled by the test.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::core::{BOOL, HRESULT};
use windows::Win32::{
    Foundation::{DV_E_FORMATETC, DV_E_TYMED, E_NOTIMPL, HGLOBAL, OLE_E_ADVISENOTSUPPORTED},
    System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE, GMEM_ZEROINIT},
    UI::Shell::{SHCreateDataObject, DROPFILES},
};

fn memory(bytes: &[u8]) -> HGLOBAL {
    unsafe {
        let block = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes.len()).unwrap();
        let to = GlobalLock(block);
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), to.cast(), bytes.len());
        let _ = GlobalUnlock(block);
        block
    }
}

fn wide(text: &str) -> Vec<u8> {
    let units = text.encode_utf16().chain([0]);
    units.flat_map(u16::to_ne_bytes).collect()
}

fn give(source: &IDataObject, format: &FORMATETC, bytes: &[u8]) {
    let medium = STGMEDIUM {
        tymed: TYMED_HGLOBAL.0 as u32,
        u: STGMEDIUM_0 {
            hGlobal: memory(bytes),
        },
        ..Default::default()
    };
    unsafe { source.SetData(format, &medium, true) }.unwrap();
}

fn source(run: impl FnOnce(IDataObject)) {
    unsafe {
        OleInitialize(None).unwrap();
        run(SHCreateDataObject(None, None, None).unwrap());
        OleUninitialize();
    }
}

#[test]
fn an_offer_names_each_format_and_every_path() {
    source(|source| {
        assert!(offered(&source).is_none(), "nothing that a window takes");
        give(&source, &clipboard::drag_format(), &wide("one\r\ntwo"));
        give(&source, &link_format(), &wide("https://example.com/"));
        let (_, paths) = offered(&source).unwrap();
        assert!(paths.is_none());
        let read = text(&source, &clipboard::drag_format());
        assert_eq!(read.as_deref(), Some("one\ntwo"));
        let link = text(&source, &link_format());
        assert_eq!(link.as_deref(), Some("https://example.com/"));

        let long = format!(r"C:\{}\photo.png", "folder".repeat(60));
        let head = DROPFILES {
            pFiles: size_of::<DROPFILES>() as u32,
            fWide: true.into(),
            ..Default::default()
        };
        let head = unsafe {
            std::slice::from_raw_parts((&raw const head).cast::<u8>(), size_of::<DROPFILES>())
        };
        let names = [wide(r"C:\note.txt"), wide(&long), wide("")].concat();
        give(&source, &format(CF_HDROP.0), &[head, &names].concat());
        let (_, paths) = offered(&source).unwrap();
        assert_eq!(paths.unwrap(), [r"C:\note.txt", &long].map(PathBuf::from));
    });
}

#[test]
fn empty_and_oversized_formats_have_no_data_at_release() {
    source(|source| {
        let plain = clipboard::drag_format();
        let link = link_format();
        give(&source, &plain, &wide(""));
        give(
            &source,
            &link,
            &wide(&"x".repeat(clipboard::DRAG_BYTES + 1)),
        );
        assert!(offered(&source).is_some());
        assert_eq!(text(&source, &plain), None);
        assert_eq!(text(&source, &link), None);
    });
}

/// What an application that has no file on disk drags: a descriptor and the contents by index.
#[implement(IDataObject)]
struct Attachments {
    /// An empty one is not offered.
    descriptor: Vec<u8>,
    contents: Vec<Content>,
    /// A format that it does not offer was fetched.
    strayed: Arc<AtomicBool>,
}

enum Content {
    Stream(Vec<u8>),
    Memory(Vec<u8>),
    Storage,
}

fn of_shell(name: windows::core::PCWSTR) -> u16 {
    unsafe { RegisterClipboardFormatW(name) as u16 }
}

impl Attachments {
    fn find(&self, request: *const FORMATETC) -> Result<STGMEDIUM> {
        let request = unsafe { request.as_ref() }.ok_or(E_POINTER)?;
        let has = |kind: TYMED| request.tymed & kind.0 as u32 != 0;
        let block = |bytes: &[u8]| STGMEDIUM {
            tymed: TYMED_HGLOBAL.0 as u32,
            u: STGMEDIUM_0 {
                hGlobal: memory(bytes),
            },
            ..Default::default()
        };
        if request.cfFormat == of_shell(CFSTR_FILEDESCRIPTORW)
            && has(TYMED_HGLOBAL)
            && !self.descriptor.is_empty()
        {
            return Ok(block(&self.descriptor));
        }
        if request.cfFormat != of_shell(CFSTR_FILECONTENTS) {
            return Err(DV_E_FORMATETC.into());
        }
        match self.contents.get(request.lindex as usize) {
            Some(Content::Stream(bytes)) if has(TYMED_ISTREAM) => {
                let stream = unsafe { SHCreateMemStream(Some(bytes)) }.unwrap();
                // The end of the data is where a source leaves the stream.
                unsafe { stream.Seek(0, STREAM_SEEK_END, None) }?;
                Ok(STGMEDIUM {
                    tymed: TYMED_ISTREAM.0 as u32,
                    u: STGMEDIUM_0 {
                        pstm: std::mem::ManuallyDrop::new(Some(stream)),
                    },
                    ..Default::default()
                })
            }
            Some(Content::Memory(bytes)) if has(TYMED_HGLOBAL) => Ok(block(bytes)),
            Some(Content::Storage) if has(TYMED_ISTORAGE) => Ok(STGMEDIUM::default()),
            _ => Err(DV_E_TYMED.into()),
        }
    }
}

impl IDataObject_Impl for Attachments_Impl {
    fn GetData(&self, request: *const FORMATETC) -> Result<STGMEDIUM> {
        let found = self.find(request);
        self.strayed.fetch_or(found.is_err(), Ordering::Relaxed);
        found
    }

    fn QueryGetData(&self, request: *const FORMATETC) -> HRESULT {
        match self.find(request) {
            Ok(mut medium) => {
                unsafe { ReleaseStgMedium(&mut medium) };
                S_OK
            }
            Err(why) => why.code(),
        }
    }

    fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, _: *mut FORMATETC) -> HRESULT {
        E_NOTIMPL
    }

    fn SetData(&self, _: *const FORMATETC, _: *const STGMEDIUM, _: BOOL) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn EnumFormatEtc(&self, _: u32) -> Result<IEnumFORMATETC> {
        Err(E_NOTIMPL.into())
    }

    fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<IAdviseSink>) -> Result<u32> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }

    fn DUnadvise(&self, _: u32) -> Result<()> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }

    fn EnumDAdvise(&self) -> Result<IEnumSTATDATA> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
}

/// Offer files by name and stated size, and return what the window keeps of them.
fn attached(
    files: Vec<(&str, u64, Content)>,
) -> Option<std::result::Result<Vec<(String, Vec<u8>)>, String>> {
    let mut descriptor = (files.len() as u32).to_ne_bytes().to_vec();
    for (name, size, _) in &files {
        let mut file = FILEDESCRIPTORW {
            dwFlags: FD_FILESIZE.0 as u32,
            nFileSizeHigh: (size >> 32) as u32,
            nFileSizeLow: *size as u32,
            ..Default::default()
        };
        let mut units = [0; 260];
        for (to, unit) in units.iter_mut().zip(name.encode_utf16()) {
            *to = unit;
        }
        file.cFileName = units;
        let bytes = (&raw const file).cast::<u8>();
        descriptor
            .extend(unsafe { std::slice::from_raw_parts(bytes, size_of::<FILEDESCRIPTORW>()) });
    }
    let contents = files.into_iter().map(|(_, _, content)| content).collect();
    unsafe { OleInitialize(None).unwrap() };
    let source: IDataObject = Attachments {
        descriptor,
        contents,
        strayed: Arc::default(),
    }
    .into();
    let received = offered(&source).map(|(offer, paths)| {
        assert!(paths.is_none());
        let files = contents::receive(offer, crate::files::MAX_BYTES, &source)
            .recv()
            .unwrap()?;
        let read = |(mut file, name): (std::fs::File, String)| {
            let mut bytes = Vec::new();
            std::io::Read::read_to_end(&mut file, &mut bytes).unwrap();
            (name, bytes)
        };
        Ok(files.into_iter().map(read).collect())
    });
    drop(source);
    unsafe { OleUninitialize() };
    received
}

#[test]
fn files_without_a_path_arrive_with_the_bytes_of_the_source() {
    let (stream, block) = (vec![5; 700_000], b"a,b\n1,2\n".to_vec());
    let padded = [&block[..], &[0; 9]].concat();
    let received = attached(vec![
        (r"Mail\photo.png", 700_000, Content::Stream(stream.clone())),
        ("table.csv", block.len() as u64, Content::Memory(padded)),
    ]);
    let want = vec![("photo.png".into(), stream), ("table.csv".into(), block)];
    assert!(received.unwrap().unwrap() == want);
}

#[test]
fn a_bad_name_a_large_file_and_a_storage_are_refused() {
    let small = || Content::Stream(b"one".into());
    let bad = attached(vec![("one.png", 3, small()), ("NUL.png", 3, small())]);
    assert!(bad.is_none());
    let large = attached(vec![
        ("one.png", 3, small()),
        ("film.mp4", 1 << 32, small()),
    ]);
    let why = large.unwrap().unwrap_err();
    assert!(
        why.contains("“film.mp4”") && why.contains("512 MiB"),
        "{why}"
    );
    let stored = attached(vec![("Letter.msg", 3, Content::Storage)]);
    let why = stored.unwrap().unwrap_err();
    assert!(
        why.contains("“Letter.msg”") && why.contains("IStorage"),
        "{why}"
    );
}

/// Some sources make a format when it is fetched, also one that they do not offer.
#[test]
fn a_drag_without_files_is_not_asked_for_their_names() {
    let strayed = Arc::new(AtomicBool::new(false));
    unsafe { OleInitialize(None).unwrap() };
    let source: IDataObject = Attachments {
        descriptor: Vec::new(),
        contents: Vec::new(),
        strayed: strayed.clone(),
    }
    .into();
    assert!(offered(&source).is_none());
    drop(source);
    unsafe { OleUninitialize() };
    assert!(!strayed.load(Ordering::Relaxed));
}
