//! Files that a mail app or a browser drags without a path
//! ([shell clipboard formats](https://learn.microsoft.com/windows/win32/shell/clipboard#cfstr_filedescriptor)).
use super::{Names, Offer};
use crate::{
    file_name::invalid_name,
    files::{hold, too_large, MAX_BATCH},
};
use std::{
    fs::File,
    io::{self, Read},
};

#[derive(Clone, Debug, PartialEq)]
pub struct Promised {
    pub name: String,
    /// What the source says. It can be wrong.
    pub size: Option<u64>,
}

/// The files of a `FILEGROUPDESCRIPTORW`, or `Names::None` when one of them cannot be dropped, as
/// [`super::names`] does for paths. `link` tells that the drag also has a link.
pub fn promised(descriptor: &[u8], link: bool) -> Names {
    let Some((count, files)) = descriptor.split_first_chunk() else {
        return Names::None;
    };
    let count = u32::from_ne_bytes(*count) as usize;
    let (files, _) = files.as_chunks::<DESCRIPTOR>();
    if count == 0 || count > MAX_BATCH.min(files.len()) {
        return Names::None;
    }
    let Some(files) = files[..count].iter().map(file).collect::<Option<Vec<_>>>() else {
        return Names::None;
    };
    // A browser also describes a link as a shortcut to it.
    let shortcut = |file: &Promised| file.name.to_ascii_lowercase().ends_with(".url");
    if link && files.iter().all(shortcut) {
        return Names::None;
    }
    Names::Promised(files)
}

/// The size of a `FILEDESCRIPTORW`.
const DESCRIPTOR: usize = 592;

fn file(bytes: &[u8; DESCRIPTOR]) -> Option<Promised> {
    const ATTRIBUTES: u32 = 0x4;
    const SIZE: u32 = 0x40;
    const DIRECTORY: u32 = 0x10;
    let number = |at: usize| u32::from_ne_bytes(bytes[at..at + 4].try_into().unwrap());
    let (flags, attributes) = (number(0), number(36));
    if flags & ATTRIBUTES != 0 && attributes & DIRECTORY != 0 {
        return None;
    }
    let (units, _) = bytes[72..].as_chunks();
    let units = units.iter().map(|&unit| u16::from_ne_bytes(unit));
    let path: Vec<_> = units.take_while(|&unit| unit != 0).collect();
    let path = String::from_utf16(&path).ok()?;
    let name = path.rsplit(['\\', '/']).next()?;
    (!invalid_name(name)).then(|| Promised {
        name: name.into(),
        size: (flags & SIZE != 0).then(|| u64::from(number(64)) << 32 | u64::from(number(68))),
    })
}

impl Offer {
    /// Whether [`Self::receive`] has files to copy.
    pub fn has_promises(&self) -> bool {
        matches!(*self.files.lock().unwrap(), Names::Promised(_))
    }

    /// Copy the files that the person released, of `room` bytes at most. `contents` opens the file
    /// at an index.
    pub fn receive<R: Read>(
        &self,
        mut room: u64,
        mut contents: impl FnMut(usize, &Promised) -> io::Result<R>,
    ) -> Result<Vec<(File, String)>, String> {
        let Names::Promised(files) = self.files.lock().unwrap().clone() else {
            return Err("The drag has no files.".into());
        };
        let named = |file: &Promised, why: io::Error| format!("“{}”: {why}", file.name);
        // Refuse a selection that says it is too large before the person waits for a part of it.
        let mut left = room;
        for file in &files {
            let rest = left.checked_sub(file.size.unwrap_or(0));
            left = rest.ok_or_else(|| named(file, too_large(left)))?;
        }
        let receive = |(index, file): (usize, Promised)| {
            let held = contents(index, &file).and_then(|from| hold(from, room));
            let (copy, size) = held.map_err(|why| named(&file, why))?;
            room -= size;
            Ok((copy, file.name))
        };
        files.into_iter().enumerate().map(receive).collect()
    }
}
