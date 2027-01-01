//! What builds asked about a large file, such as the program of a compiler. The next build on this
//! machine takes the answer from a record and does not read the file again (LLP 1172.008.002 D3).
use crate::Cache;
use exact_filesystem::Stamp;
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::Path,
    time::SystemTime,
};

pub(crate) const RECORD: &str = "files.json";
const MAX_FILES: usize = 64;

/// For each file, its stamp and the answers by the name of their question.
type Files = BTreeMap<String, (String, BTreeMap<String, String>)>;

impl Cache {
    /// What `ask` says about the file that `path` leads to. It is asked again when the size, a time
    /// or the identity of the file is another one. `now` is the time of the call.
    pub fn fact<E>(
        &self,
        path: &Path,
        question: &str,
        now: SystemTime,
        ask: impl FnOnce() -> Result<String, E>,
    ) -> Result<String, E> {
        let stamp = || Stamp::settled(path, now).ok()?.map(|s| s.to_string());
        let (true, Some(file), Some(before)) = (self.budget > 0, path.to_str(), stamp()) else {
            return ask();
        };
        let known = self.files().remove(file).filter(|(of, _)| *of == before);
        if let Some(answer) = known.and_then(|(_, mut answers)| answers.remove(question)) {
            return Ok(answer);
        }
        let answer = ask()?;
        // An answer about a file that was replaced in the meantime belongs to neither file.
        if stamp().as_ref() == Some(&before) {
            // A failure costs the next build the same question.
            let _ = self.keep(file, before, question, &answer);
        }
        Ok(answer)
    }

    fn files(&self) -> Files {
        let record = fs::read(self.root.join(RECORD));
        record.map_or_else(
            |_| Files::new(),
            |json| serde_json::from_slice(&json).unwrap_or_default(),
        )
    }

    fn keep(&self, file: &str, stamp: String, question: &str, answer: &str) -> io::Result<()> {
        let _lock = self.lock("files")?;
        let mut files = self.files();
        if files.len() >= MAX_FILES && !files.contains_key(file) {
            files.retain(|path, _| Path::new(path).exists());
            if files.len() >= MAX_FILES {
                files.clear();
            }
        }
        let known = files.entry(file.to_owned()).or_default();
        if known.0 != stamp {
            *known = (stamp, BTreeMap::new());
        }
        known.1.insert(question.to_owned(), answer.to_owned());
        let mut pending = tempfile::NamedTempFile::new_in(&self.root)?;
        pending.write_all(&serde_json::to_vec(&files)?)?;
        pending.persist(self.root.join(RECORD))?;
        Ok(())
    }
}
