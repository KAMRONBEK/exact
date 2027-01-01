//! Inspect the staged Windows release without loading its code (LLP 1197 D6).
use std::{fs, path::Path};

// A portable build embeds the same staged libraries that a folder build ships.
pub(super) fn check_libraries(folder: &Path) -> Result<(), String> {
    let entries = fs::read_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("{}: {e}", folder.display()))?;
        if super::is_library(entry.file_name().as_encoded_bytes(), false) {
            check_file(&entry.path())?;
        }
    }
    Ok(())
}

pub(super) fn check_file(path: &Path) -> Result<(), String> {
    let file = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let invalid = || {
        format!(
            "Cannot read the PE imports of {}. Rebuild the file.",
            path.display()
        )
    };
    let image = Image::parse(&file).ok_or_else(invalid)?;
    // Directory index, descriptor size and offset of the DLL name RVA for
    // the import table and the delay-load import table, respectively.
    for (index, size, name) in [(1, 20, 12), (13, 32, 4)] {
        if let Some(dll) = image.runtime(index, size, name).map_err(|_| invalid())? {
            return Err(format!(
                "{} imports {dll}, which the release does not include. Rebuild with the static Visual C++ runtime (/MT or -Ctarget-feature=+crt-static).",
                path.display()
            ));
        }
    }
    Ok(())
}

fn visual_cpp(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    // Windows supplies ucrtbase.dll, msvcrt.dll and msvcp_win.dll.
    if lower == "ucrtbased.dll" {
        return true;
    }
    let families = [
        "vcruntime",
        "msvcp",
        "msvcr",
        "concrt",
        "vccorlib",
        "vcomp",
        "vcamp",
    ];
    lower.ends_with(".dll")
        && families.iter().any(|prefix| {
            lower
                .strip_prefix(prefix)
                .and_then(|tail| tail.as_bytes().first())
                .is_some_and(u8::is_ascii_digit)
        })
}

fn word(bytes: &[u8], offset: usize) -> Option<usize> {
    Some(u32::from_le_bytes(bytes.get(offset..offset + 4)?.try_into().ok()?) as usize)
}

// https://learn.microsoft.com/en-us/windows/win32/debug/pe-format
struct Image<'a> {
    file: &'a [u8],
    directories: &'a [u8],
    sections: &'a [u8],
}

impl<'a> Image<'a> {
    fn parse(file: &'a [u8]) -> Option<Self> {
        let pe = file.get(word(file, 0x3c)?..)?;
        if !file.starts_with(b"MZ") || !pe.starts_with(b"PE\0\0") {
            return None;
        }
        let count = u16::from_le_bytes(pe.get(6..8)?.try_into().ok()?) as usize;
        let size = u16::from_le_bytes(pe.get(20..22)?.try_into().ok()?) as usize;
        let optional = pe.get(24..24 + size)?;
        let sections = pe.get(24 + size..24 + size + count * 40)?;
        let offset = match optional.get(..2)? {
            [0x0b, 1] => 96,
            [0x0b, 2] => 112,
            _ => return None,
        };
        let len = word(optional, offset - 4)?.checked_mul(8)?;
        let directories = optional.get(offset..)?.get(..len)?;
        Some(Self {
            file,
            directories,
            sections,
        })
    }

    fn directory(&self, index: usize) -> Option<(usize, usize)> {
        let entry = self.directories.chunks_exact(8).nth(index)?;
        Some((word(entry, 0)?, word(entry, 4)?))
    }

    // A relative virtual address names memory in the loaded image. Only
    // the bytes backed by the section on disk can hold an import or name.
    fn at(&self, rva: usize) -> Option<&'a [u8]> {
        self.sections.chunks_exact(40).find_map(|section| {
            let offset = rva.checked_sub(word(section, 12)?)?;
            let size = word(section, 16)?.min(word(section, 8)?);
            if offset >= size {
                return None;
            }
            let start = word(section, 20)?;
            self.file.get(start..)?.get(..size)?.get(offset..)
        })
    }

    fn runtime(&self, index: usize, size: usize, name: usize) -> Result<Option<&'a str>, ()> {
        let Some((rva, len)) = self.directory(index) else {
            return Ok(None);
        };
        if (rva, len) == (0, 0) {
            return Ok(None);
        }
        // Some linkers omit the terminator from the directory size or leave
        // the size zero. Read to the null descriptor within the section.
        let table = self.at(rva).ok_or(())?;
        for descriptor in table.chunks_exact(size) {
            if descriptor.iter().all(|&byte| byte == 0) {
                return Ok(None);
            }
            let address = word(descriptor, name).ok_or(())?;
            let bytes = self.at(address).ok_or(())?;
            let dll = std::ffi::CStr::from_bytes_until_nul(bytes).map_err(|_| ())?;
            let dll = dll.to_str().map_err(|_| ())?;
            if dll.is_empty() {
                return Err(());
            }
            if visual_cpp(dll) {
                return Ok(Some(dll));
            }
        }
        Err(())
    }
}

#[cfg(any(windows, test))]
pub(super) fn signed(file: &[u8]) -> Option<bool> {
    Some(
        Image::parse(file)?
            .directory(4)
            .is_some_and(|(_, size)| size != 0),
    )
}

#[cfg(test)]
pub(super) fn header() -> Vec<u8> {
    let mut file = vec![0; 0x400];
    file[..2].copy_from_slice(b"MZ");
    file[0x3c] = 0x80;
    file[0x80..0x84].copy_from_slice(b"PE\0\0");
    file[0x94] = 240;
    file[0x98..0x9a].copy_from_slice(&[0x0b, 2]);
    file[0x104] = 16;
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    // The descriptors and names occupy adjacent sections. A system import
    // precedes the one under test. A runtime name also occurs as plain data.
    fn image(name: &str, delayed: bool) -> Vec<u8> {
        let mut file = header();
        let (index, size, field) = if delayed { (13, 32, 4) } else { (1, 20, 12) };
        let directory = 0x108 + index * 8;
        file[directory..directory + 4].copy_from_slice(&0x1000u32.to_le_bytes());
        file[directory + 4] = (size * 3) as u8;
        file[0x86] = 2;
        for (section, rva, start, len) in [
            (0x188, 0x1000u32, 0x200, 0x60),
            (0x1b0, 0x1060, 0x260, 0x1a0),
        ] {
            for (offset, value) in [(8, len), (12, rva), (16, len), (20, start)] {
                file[section + offset..section + offset + 4].copy_from_slice(&value.to_le_bytes());
            }
        }
        for (offset, address) in [(0x200, 0x1060u32), (0x200 + size, 0x1080)] {
            file[offset] = u8::from(delayed);
            file[offset + field..offset + field + 4].copy_from_slice(&address.to_le_bytes());
        }
        file[0x260..0x26c].copy_from_slice(b"KERNEL32.dll");
        file[0x280..0x280 + name.len()].copy_from_slice(name.as_bytes());
        file[0x2a0..0x2b0].copy_from_slice(b"VCRUNTIME140.dll");
        file
    }

    #[test]
    fn release_checks_runtime_imports_before_publication() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("Meter.exe");
        fs::write(&program, image("msvcrt.dll", false)).unwrap();
        fs::write(dir.path().join("surface.dll"), image("ucrtbase.dll", true)).unwrap();
        let check = || check_file(&program).and_then(|()| check_libraries(dir.path()));
        check().unwrap();

        for (file, name, delayed) in [
            ("surface.dll", "VCRUNTIME140.dll", false),
            ("exact_module_meter.dll", "Msvcp140_1.DLL", true),
            ("exact_app_code.dll", "vcruntime140_1.dll", false),
            ("Meter.exe", "CONCRT140.dll", true),
            ("exact_app_code.dll", "UCRTBASED.dll", false),
        ] {
            let path = dir.path().join(file);
            fs::write(&path, image(name, delayed)).unwrap();
            let error = check().unwrap_err();
            assert!(
                error.contains(file) && error.contains(name) && error.contains("/MT"),
                "{error}"
            );
            fs::write(path, image("msvcp_win.dll", false)).unwrap();
        }
    }

    #[test]
    fn import_tables_end_at_the_null_descriptor() {
        for (index, size, field) in [(1, 20, 12), (13, 32, 4)] {
            for length in [0, 2 * size] {
                let runtime = "VCRUNTIME140.dll";
                for (name, expected) in [("ucrtbase.dll", None), (runtime, Some(runtime))] {
                    let mut file = image(name, index == 13);
                    file[0x108 + index * 8 + 4] = length as u8;
                    let parsed = Image::parse(&file).unwrap();
                    assert_eq!(parsed.runtime(index, size, field), Ok(expected));
                }
            }
        }
    }

    #[test]
    fn a_release_names_the_installed_runner_and_its_static_rebuild_command() {
        use super::super::{api, verify_runner};
        let dir = tempfile::tempdir().unwrap();
        let runner = api::Runner::Script;
        let path = dir.path().join("exact-windows-script.exe");
        fs::write(&path, image("VCRUNTIME140.dll", false)).unwrap();
        let verify =
            |release| verify_runner(runner, release, path.clone(), Some(api::protocol(runner)));
        verify(false).unwrap();
        let error = verify(true).unwrap_err();
        assert_eq!(
            verify_runner(runner, true, path.clone(), None),
            Err(error.clone())
        );
        for part in [
            "exact-windows-script.exe",
            "VCRUNTIME140.dll",
            "CARGO_ENCODED_RUSTFLAGS",
            "-Ctarget-feature=+crt-static",
            "--bin exact-windows-script --features script",
        ] {
            assert!(error.contains(part), "{error}");
        }
        fs::write(&path, image("ucrtbase.dll", false)).unwrap();
        verify(true).unwrap();
    }

    #[test]
    fn portable_build_refuses_a_bad_library_before_linking() {
        use super::super::{api, compile_with, providers};
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let app = contract::root::checkout().join("apps/surface-meter");
        let package = compile_with(&app, false, false, true).unwrap();
        let (stage, plan) = package.modules.unwrap();
        let dll = root.join(api::APP_CODE_FILE);
        fs::write(&dll, image("VCRUNTIME140.dll", false)).unwrap();
        let embedded = Some((package.bytes.as_slice(), Some(dll.as_path())));
        let error = providers::link(
            root,
            (&stage, &plan, None),
            (&package.app, package.runner, false, embedded),
            true,
            &root.join("missing-cargo"),
            &root.join("Meter.exe"),
        )
        .err()
        .unwrap();
        assert!(error.contains("VCRUNTIME140.dll"), "{error}");
    }

    #[test]
    fn a_missing_terminator_cannot_use_section_padding() {
        let mut file = image("ucrtbase.dll", false);
        file[0x188 + 8] = 40;
        assert!(Image::parse(&file).unwrap().runtime(1, 20, 12).is_err());
    }

    #[test]
    fn a_broken_import_name_cannot_pass_the_check() {
        let mut file = image("KERNEL32.dll", false);
        file[0x20c..0x210].copy_from_slice(&0x11ffu32.to_le_bytes());
        file[0x3ff] = b'x';
        let image = Image::parse(&file).unwrap();
        assert!(image.runtime(1, 20, 12).is_err());
    }
}
