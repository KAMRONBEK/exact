//! Tell whether a file is still the one that was read, without reading it again.
use std::io;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// A file system counts time in steps of up to two seconds. Within one step, a second write leaves
/// every time as it was.
const STEP: Duration = Duration::from_secs(3);

/// The identity, size, write time and change time of a file. A program can set the write time back.
/// The system sets the change time, so it also tells a write that kept the size and the write time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub(crate) identity: (u64, u64),
    pub(crate) len: u64,
    pub(crate) written: i128,
    pub(crate) changed: i128,
}

impl Stamp {
    /// The stamp of the file that `path` leads to. Take it before reading the file. There is none
    /// for a file that changed in the seconds before `now` or has a later time, because another
    /// write could leave the same stamp, and none where the file system keeps no change time.
    pub fn settled(path: &Path, now: SystemTime) -> io::Result<Option<Self>> {
        let now = now.duration_since(UNIX_EPOCH).map_err(io::Error::other)?;
        Ok(crate::backend::stamp(path)?.filter(|stamp| stamp.is_settled(now)))
    }

    fn is_settled(&self, now: Duration) -> bool {
        let latest = self.written.max(self.changed);
        latest + STEP.as_nanos() as i128 <= now.as_nanos() as i128
    }
}

impl std::fmt::Display for Stamp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (volume, file) = self.identity;
        let (len, written, changed) = (self.len, self.written, self.changed);
        write!(f, "{volume}:{file}:{len}:{written}:{changed}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, File};

    fn set_written(path: &Path, at: SystemTime) {
        let file = File::options().write(true).open(path).unwrap();
        file.set_modified(at).unwrap();
    }

    #[test]
    fn a_stamp_tells_a_write_that_keeps_the_size_and_the_time() {
        let path = std::env::temp_dir().join(format!("exact-stamp-{}", std::process::id()));
        let old = UNIX_EPOCH + Duration::from_secs(1_000_000_000);
        fs::write(&path, "one").unwrap();
        set_written(&path, old);
        let settled = Stamp::settled(&path, SystemTime::now()).unwrap();
        assert_eq!(settled, None, "it changed just now");
        let first = crate::backend::stamp(&path).unwrap().unwrap();
        assert_eq!(crate::backend::stamp(&path).unwrap(), Some(first));
        // The clock of a file system moves in steps, so one write can come too soon.
        let second = (0..10_000).find_map(|_| {
            fs::write(&path, "two").unwrap();
            set_written(&path, old);
            crate::backend::stamp(&path)
                .unwrap()
                .filter(|new| *new != first)
        });
        let second = second.expect("the change time moves");
        assert_eq!((first.len, first.written), (second.len, second.written));
        fs::remove_file(&path).unwrap();
        assert!(Stamp::settled(&path, SystemTime::now()).is_err());
    }

    #[test]
    fn a_stamp_settles_after_the_longest_step() {
        let at = |written: i128, changed: i128| Stamp {
            identity: (1, 2),
            len: 3,
            written: written * 1_000_000_000,
            changed: changed * 1_000_000_000,
        };
        let now = Duration::from_secs(100);
        assert!(at(97, 97).is_settled(now));
        assert!(!at(98, 50).is_settled(now));
        assert!(!at(50, 98).is_settled(now));
        assert!(!at(50, 200).is_settled(now));
    }
}
