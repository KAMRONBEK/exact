//! Isolate a Rust archive before linking the Apple executable.
use std::path::Path;
#[cfg(target_os = "macos")]
use {crate::build::world, std::fs};

/// The app and each library have their own runtime. Take the members that the exported calls need
/// or that the compiler marks, and hide every other name.
#[cfg(target_os = "macos")]
pub(in crate::build) fn isolate(
    archive: &Path,
    target: &str,
    minimum: &str,
    calls: &[String],
    rust_unwinder: bool,
    keep_debug: bool,
    object: &Path,
) -> Result<(), String> {
    // Strip debug map entries unless dsymutil will extract line tables before the final binary is
    // stripped (`keep_debug`), avoiding leaking absolute archive paths when no dSYM is produced.
    let mut select: Vec<&str> = if keep_debug { Vec::new() } else { vec!["-S"] };
    if rust_unwinder {
        select.extend(["-exported_symbol", UNWINDER]);
    }
    for call in calls {
        select.extend(["-u", call, "-exported_symbol", call]);
    }
    // A program keeps these although no code names them, such as a function that runs as it opens.
    // With `-force_load` instead, the app could not drop the unused code of the standard library.
    let names = world::xcrun(&["nm", "-gUm", "--no-llvm-bc"], &[archive]);
    let names = names.map_err(|e| e.to_string())?;
    for line in names.lines().filter(|n| n.contains("[no dead strip]")) {
        select.extend(["-u", line.rsplit(' ').next().unwrap_or_default()]);
    }
    world::prelink(archive, target, Some(minimum), &select, object).map_err(|e| e.to_string())?;
    if rust_unwinder {
        let bytes = fs::read(object).map_err(|e| format!("{}: {e}", object.display()))?;
        yield_unwinder(object, bytes)?;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub(in crate::build) const UNWINDER: &str = "_rust_eh_personality";

/// Apple's linker accepts three unwinders in one app, and C++ and Objective-C may need two. Make
/// this definition weak so the app, its providers and its world share one Rust unwinder.
#[cfg(target_os = "macos")]
pub(in crate::build) fn yield_unwinder(object: &Path, mut bytes: Vec<u8>) -> Result<(), String> {
    weaken_unwinder(&mut bytes).ok_or_else(|| format!("{}: no {UNWINDER}", object.display()))?;
    fs::write(object, bytes).map_err(|e| format!("{}: {e}", object.display()))
}

#[cfg(target_os = "macos")]
fn weaken_unwinder(object: &mut [u8]) -> Option<()> {
    const SYMBOLS: usize = 2;
    const EXPORTED_SECTION: u8 = 0x0e | 0x01; // N_SECT | N_EXT
    const WEAK_DEF: u8 = 0x80;
    let word = |object: &[u8], at: usize| {
        let bytes = object.get(at..at + 4)?.try_into().ok()?;
        Some(u32::from_le_bytes(bytes) as usize)
    };
    let unwinder = format!("{UNWINDER}\0");
    let mut command = 32;
    for _ in 0..word(object, 16)? {
        if word(object, command)? != SYMBOLS {
            command += word(object, command + 4)?;
            continue;
        }
        let [symbols, count, names] = [8, 12, 16].map(|field| word(object, command + field));
        let (symbols, names) = (symbols?, names?);
        for symbol in (0..count?).map(|index| symbols + index * 16) {
            let name = names + word(object, symbol)?;
            let kind = *object.get(symbol + 4)?;
            if kind == EXPORTED_SECTION && object.get(name..)?.starts_with(unwinder.as_bytes()) {
                let entry = object.get_mut(symbol..symbol + 16)?;
                entry[6] |= WEAK_DEF;
                return Some(());
            }
        }
        return None;
    }
    None
}

#[cfg(not(target_os = "macos"))]
pub(in crate::build) fn isolate(
    archive: &Path,
    _: &str,
    _: &str,
    _: &[String],
    _: bool,
    _: bool,
    _: &Path,
) -> Result<(), String> {
    Err(format!(
        "{} needs Apple's linker. Build the app on a Mac",
        archive.display()
    ))
}
