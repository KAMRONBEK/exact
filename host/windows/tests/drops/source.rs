//! A stand-in source of a drag: the shell's own data object, filled by the test.
use super::*;
use windows::Win32::{
    Foundation::HGLOBAL,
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
