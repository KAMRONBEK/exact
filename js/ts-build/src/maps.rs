//! Private source positions shared by the native and web build tools.

use crate::{bundle_error, BuildError};
use std::fs;
use std::path::Path;

const B64: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub(crate) fn push_delta(output: &mut String, delta: i64) {
    let mut value = (delta.unsigned_abs() << 1) | u64::from(delta < 0);
    while value >= 32 {
        output.push(B64[(value as usize & 31) | 32] as char);
        value >>= 5;
    }
    output.push(B64[value as usize] as char);
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct SourceMap {
    pub version: u8,
    pub sources: Vec<String>,
    #[serde(default)]
    pub names: Vec<String>,
    pub mappings: String,
}

impl SourceMap {
    pub(crate) fn read(path: &Path) -> Result<Self, BuildError> {
        serde_json::from_slice(&fs::read(path)?).map_err(|e| bundle_error(e.to_string()))
    }

    /// The map with each source for which `input` has a map replaced by the sources of that one.
    pub(crate) fn through<'m>(
        &self,
        input: impl Fn(&str) -> Option<&'m SourceMap>,
    ) -> Result<Self, BuildError> {
        let mut sources: Vec<String> = Vec::new();
        let mut source = |name: &String| {
            let known = sources.iter().position(|s| s == name);
            known.unwrap_or_else(|| {
                sources.push(name.clone());
                sources.len() - 1
            }) as i64
        };
        let mut inputs = Vec::new();
        for name in &self.sources {
            inputs.push(match input(name) {
                Some(map) => {
                    let own = map.sources.iter().map(&mut source).collect::<Vec<_>>();
                    Err((own, decode(&map.mappings)?))
                }
                None => Ok(source(name)),
            });
        }
        let broken = || bundle_error("invalid source map");
        let mut mappings = String::new();
        let mut previous = [0; 4];
        for (i, line) in decode(&self.mappings)?.into_iter().enumerate() {
            if i > 0 {
                mappings.push(';');
            }
            previous[0] = 0;
            for (n, (column, original)) in line.into_iter().enumerate() {
                let original = match original {
                    None => None,
                    Some([at, line, column]) => {
                        match inputs.get(at as usize).ok_or_else(broken)? {
                            Ok(source) => Some([*source, line, column]),
                            Err((own, lines)) => {
                                let segments = lines.get(line as usize).map_or(&[][..], |l| l);
                                let after = segments.partition_point(|(start, _)| *start <= column);
                                let (before, after) = segments.split_at(after);
                                // Inserted text has the place of the text beside it.
                                let mut beside = before.iter().rev().chain(after);
                                let found = beside.find_map(|(_, original)| *original);
                                match found {
                                    Some([at, line, column]) => {
                                        let source = own.get(at as usize).ok_or_else(broken)?;
                                        Some([*source, line, column])
                                    }
                                    None => None,
                                }
                            }
                        }
                    }
                };
                if n > 0 {
                    mappings.push(',');
                }
                let fields = [column].into_iter().chain(original.into_iter().flatten());
                for (value, previous) in fields.zip(&mut previous) {
                    push_delta(&mut mappings, value - *previous);
                    *previous = value;
                }
            }
        }
        Ok(Self {
            version: 3,
            sources,
            names: vec![],
            mappings,
        })
    }
}

/// A column of the output and the source, line and column that it comes from.
type Segment = (i64, Option<[i64; 3]>);

fn decode(mappings: &str) -> Result<Vec<Vec<Segment>>, BuildError> {
    let mut offsets = [0; 5];
    let mut line = |line: &str| {
        offsets[0] = 0;
        let segments = line.split(',').filter(|s| !s.is_empty());
        let segments = segments.map(|segment| {
            let fields = crate::admit::decode_segment(segment, &mut offsets)?;
            let [column, source, line, original, _] = offsets;
            Some((column, (fields > 1).then_some([source, line, original])))
        });
        segments.collect::<Option<Vec<_>>>()
    };
    let lines = mappings.split(';').map(&mut line);
    lines
        .collect::<Option<_>>()
        .ok_or_else(|| bundle_error("invalid source map"))
}

#[derive(Default)]
pub struct MapWriter {
    mappings: String,
    // Generated column, source index (always zero), original line and original column.
    position: [i64; 4],
    previous: [i64; 4],
    has_output: bool,
    // Erasing a type can bring a CR and LF together across two copies.
    original_cr: bool,
    generated_cr: bool,
}

impl MapWriter {
    fn segment(&mut self, mapped: bool) {
        if !self.mappings.is_empty() && !self.mappings.ends_with(';') {
            self.mappings.push(',');
        }
        for i in 0..if mapped { 4 } else { 1 } {
            push_delta(&mut self.mappings, self.position[i] - self.previous[i]);
            self.previous[i] = self.position[i];
        }
    }

    fn advance(&mut self, text: &str, original: bool, generated: bool) {
        for ch in text.chars() {
            // The browser consumes one leading byte order mark before parsing.
            let leading_mark = !self.has_output && ch == '\u{feff}';
            self.has_output |= generated;
            let generated = generated && !leading_mark;
            if matches!(ch, '\n' | '\r' | '\u{2028}' | '\u{2029}') {
                if original && (ch != '\n' || !self.original_cr) {
                    self.position[2] += 1;
                    self.position[3] = 0;
                }
                if generated && (ch != '\n' || !self.generated_cr) {
                    self.mappings.push(';');
                    self.position[0] = 0;
                    self.previous[0] = 0;
                }
            } else {
                if original && generated {
                    self.segment(true);
                }
                let width = ch.len_utf16() as i64;
                if original {
                    self.position[3] += width;
                }
                if generated {
                    self.position[0] += width;
                }
            }
            if original {
                self.original_cr = ch == '\r';
            }
            if generated {
                self.generated_cr = ch == '\r';
            }
        }
    }

    pub fn copy(&mut self, text: &str) {
        self.advance(text, true, true);
    }

    pub fn remove(&mut self, text: &str) {
        self.advance(text, true, false);
    }

    pub fn insert(&mut self, text: &str) {
        if !text.is_empty() {
            self.segment(false);
            self.advance(text, false, true);
        }
    }

    pub fn finish(self, name: &str) -> SourceMap {
        SourceMap {
            version: 3,
            sources: vec![name.into()],
            names: vec![],
            mappings: self.mappings,
        }
    }
}

// The bundler composes only our own maps. An authored directive might point
// outside the staged graph, or claim a different original file.
pub(crate) fn stage(path: &Path, js: &str, map: &SourceMap, bun: bool) -> Result<(), BuildError> {
    // Give the bundler the same first column the browser sees.
    let js = js.strip_prefix('\u{feff}').unwrap_or(js);
    let js = crate::snapshot::strip_map_directives(js, oxc_span::SourceType::mjs())?;
    if bun {
        // Bun reads no map of an input. `compose` does.
        return Ok(fs::write(path, js)?);
    }
    let target = path.with_extension("mjs.map");
    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| bundle_error("missing module name"))?;
    // esbuild treats sources as URLs. Carry only the staged module name
    // through composition, then restore the exact path from the input graph.
    let staged = serde_json::json!({
        "version": 3, "sources": [name], "names": map.names, "mappings": map.mappings
    });
    fs::write(&target, staged.to_string())?;
    fs::write(path, format!("{js}\n//# sourceMappingURL={name}\n"))?;
    Ok(())
}

pub(crate) fn compose(
    path: &Path,
    maps: &mut Vec<SourceMap>,
    account: bool,
    bun: bool,
) -> Result<(), BuildError> {
    let mut map = SourceMap::read(path)?;
    if bun {
        for source in &mut map.sources {
            if let Some(staged) = source.strip_prefix("../") {
                *source = staged.to_owned();
            }
        }
        map = map.through(|source| {
            let index = source.strip_prefix('m')?.strip_suffix(".mjs")?;
            maps.get(index.parse::<usize>().ok()?)
        })?;
    } else {
        name_sources(&mut map, maps, account)?;
    }
    if !account {
        // The local-module factory adds one line before the bundle.
        map.mappings.insert(0, ';');
    }
    *maps = vec![map];
    Ok(())
}

/// Gives each source that esbuild read through one of `maps` the name of its original file.
fn name_sources(map: &mut SourceMap, maps: &[SourceMap], account: bool) -> Result<(), BuildError> {
    for source in &mut map.sources {
        let input = if account {
            let file = source
                .strip_prefix("../")
                .ok_or_else(|| bundle_error("invalid login module path"))?;
            if matches!(file, "__exact_login.mjs" | crate::ACTOR_GLOBALS) {
                *source = file.to_owned();
                continue;
            }
            file
        } else if let Some(binding) = source
            .strip_prefix("../")
            .filter(|path| path.starts_with("node_modules/"))
        {
            *source = binding.to_owned();
            continue;
        } else {
            source.as_str()
        };
        *source = input
            .strip_prefix('m')
            .and_then(|name| name.strip_suffix(".mjs.map"))
            .and_then(|index| index.parse::<usize>().ok())
            .and_then(|i| maps.get(i))
            .and_then(|map| map.sources.first())
            .ok_or_else(|| bundle_error("unknown browser source map input"))?
            .clone();
    }
    Ok(())
}
