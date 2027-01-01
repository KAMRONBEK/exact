//! The table of source locations that a development bundle carries beside its plan.
use super::*;

/// A development location, with byte offsets and one-based printed positions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DevelopmentLocation {
    /// The source's public identity.
    pub path: String,
    /// Byte offsets of the declaration's first token and past its last.
    pub range: [u32; 2],
    /// Line and column of each end: `[line, col, end_line, end_col]`.
    pub position: [u32; 4],
}

impl DevelopmentLocation {
    fn valid_range(&self) -> bool {
        let [line, col, last, right] = self.position;
        self.range[0] <= self.range[1]
            && !self.position.contains(&0)
            && (line, col) <= (last, right)
    }
}

/// One lookup for source-backed and delivered development sessions.
pub struct DevelopmentTable {
    plan_digest: [u8; 32],
    pub(super) entries: std::collections::BTreeMap<(u8, u64), DevelopmentLocation>,
    contract_revision: Option<String>,
}
const COMPONENT_USE_SITE: u8 = 8;
const REQUIRED_SEGMENTS: u8 = 10;
pub(super) const CONTRACT_REVISION: u8 = 9;

impl DevelopmentTable {
    /// The plan identity validated when this table was read.
    pub fn plan_digest(&self) -> [u8; 32] {
        self.plan_digest
    }

    /// The location of plan node `id` (kind 0), write `id` (kind 1) or region `id` (kind 2).
    pub fn get(&self, kind: u8, id: u64) -> Option<&DevelopmentLocation> {
        self.entries.get(&(kind, id))
    }

    /// The Contract source revision captured by this development publication.
    pub fn contract_revision(&self) -> Option<&str> {
        self.contract_revision.as_deref()
    }

    /// Every node's authored site, in plan order.
    pub fn node_locations(&self) -> impl Iterator<Item = (u64, &DevelopmentLocation)> {
        self.entries
            .range((0, 0)..(1, 0))
            .map(|(&(_, id), location)| (id, location))
    }

    /// Where this use of a shared component body was authored.
    pub fn component_use(&self, id: exact_plan::ComponentUsesId) -> Option<&DevelopmentLocation> {
        self.get(COMPONENT_USE_SITE, id.0.into())
    }
    /// Nodes whose complete compiler extent contains this one-based source position.
    /// The smallest containing extent wins; an enclosing view is not the producer
    /// of a declaration's inner line. Expanded copies at that same extent all stay.
    pub fn nodes_at(&self, path: &str, line: u32, col: u32) -> Vec<(u64, &DevelopmentLocation)> {
        if line == 0 || col == 0 {
            return Vec::new();
        }
        let matches: Vec<_> = self
            .node_locations()
            .filter_map(|(id, site)| {
                let [first, left, last, right] = site.position;
                (site.path == path && (first, left) <= (line, col) && (line, col) < (last, right))
                    .then_some((id, site))
            })
            .collect();
        let width = matches.iter().map(|(_, s)| s.range[1] - s.range[0]).min();
        matches
            .into_iter()
            .filter(|(_, s)| Some(s.range[1] - s.range[0]) == width)
            .collect()
    }
}

impl SourceMap {
    /// Does the development host need source sites to report a split radio group?
    pub fn requires_segments(&self) -> bool {
        !self.sites.required_segments.is_empty()
    }

    /// Build XST version 1 with compiler-recorded public source identities.
    pub fn development_table(
        &self,
        plan: &[u8],
        _app: &std::path::Path,
    ) -> Result<Vec<u8>, String> {
        self.development_table_with_uses(plan, true)
    }

    /// Encode the ordinary development sites, optionally including the component call sites.
    pub fn development_table_with_uses(&self, plan: &[u8], uses: bool) -> Result<Vec<u8>, String> {
        self.encode_sites(plan, uses, true)
    }

    /// Encode declaration provenance for verification without caller or revision records.
    pub fn verification_table(&self, plan: &[u8]) -> Result<Vec<u8>, String> {
        self.encode_sites(plan, false, false)
    }

    fn encode_sites(&self, plan: &[u8], uses: bool, revision: bool) -> Result<Vec<u8>, String> {
        let mut out = b"XST\x01".to_vec();
        out.extend_from_slice(&Sha256::digest(plan));
        let nodes = self
            .sites
            .nodes
            .iter()
            .enumerate()
            .map(|(id, site)| (0, id as u64, site.span, site.end));
        let writes = self
            .sites
            .writes
            .iter()
            .map(|&(pc, span)| (1, pc, span, self.end(span)));
        let regions = self
            .sites
            .region_spans
            .iter()
            .enumerate()
            .map(|(id, &(span, end))| (2, id as u64, span, end));
        let calls = uses
            .then_some(&self.sites.component_uses)
            .into_iter()
            .flatten()
            .enumerate()
            .map(|(id, &(span, _))| (COMPONENT_USE_SITE, id as u64, span, self.end(span)));
        let requirements = self
            .sites
            .required_segments
            .iter()
            .filter(|_| revision)
            .map(|&(id, span)| (REQUIRED_SEGMENTS, u64::from(id), span, self.end(span)));
        let styles = self.style_sites(plan)?;
        let mut keys = std::collections::HashSet::new();
        let mut line_starts = std::collections::HashMap::new();
        for (kind, id, span, end) in nodes
            .chain(writes)
            .chain(regions)
            .chain(calls)
            .chain(requirements)
            .chain(styles)
        {
            let path = self.public_name(span)?;
            let problem = |reason: &str| {
                format!(
                    "{path}:{}:{}: {reason} (kind {kind}, id {id})",
                    span.line, span.col
                )
            };
            // Node, region and component indices are unique by construction.
            if (kind == 1 || (3..=7).contains(&kind)) && !keys.insert((kind, id)) {
                return Err(problem("development sites: duplicate entry"));
            }
            let at = DevelopmentLocation {
                path: path.into(),
                range: self
                    .source_range(span, end, &mut line_starts)
                    .map_err(|e| problem(&e))?,
                position: [span.line, span.col, end.line, end.end_col],
            };
            if !at.valid_range() {
                return Err(problem("development sites: invalid source range"));
            }
            out.push(kind);
            out.extend_from_slice(&id.to_le_bytes());
            out.extend_from_slice(
                &u32::try_from(at.path.len())
                    .map_err(|_| "development sites: path too long")?
                    .to_le_bytes(),
            );
            out.extend_from_slice(at.path.as_bytes());
            for n in at.range.into_iter().chain(at.position) {
                out.extend_from_slice(&n.to_le_bytes());
            }
        }
        if revision {
            let files = self
                .compiled_sources()
                .enumerate()
                .filter_map(|(i, (path, text))| {
                    if path.extension().is_none_or(|ext| ext != "contract")
                        || matches!(
                            self.sources.origins[i],
                            crate::Origin::Builtin | crate::Origin::Pinned(_)
                        )
                    {
                        return None;
                    }
                    Some((self.sources.home(i)?, text))
                });
            out.push(CONTRACT_REVISION);
            out.extend_from_slice(&contract_revision(files));
        }
        out.extend_from_slice(&Sha256::digest(&out));
        Ok(out)
    }

    pub(super) fn public_name(&self, span: Span) -> Result<&str, String> {
        self.sources
            .home(span.source_id as usize)
            .filter(|p| public_path(p))
            .ok_or_else(|| {
                "development sites: source needs a public identity; name its package".into()
            })
    }

    pub(super) fn source_range(
        &self,
        span: Span,
        end: Span,
        line_starts: &mut std::collections::HashMap<u32, Vec<usize>>,
    ) -> Result<[u32; 2], String> {
        if span.source_id != end.source_id {
            return Err("development sites: invalid source range".into());
        }
        let text = &self.sources.texts[span.source_id as usize];
        let starts = line_starts.entry(span.source_id).or_insert_with(|| {
            std::iter::once(0)
                .chain(text.match_indices('\n').map(|(i, _)| i + 1))
                .collect()
        });
        let offset = |line: u32, col: u32| -> Result<u32, String> {
            let start = starts
                .get(
                    line.checked_sub(1)
                        .ok_or("development sites: invalid line")? as usize,
                )
                .ok_or("development sites: invalid line")?;
            let at = start
                .checked_add(
                    col.checked_sub(1)
                        .ok_or("development sites: invalid column")? as usize,
                )
                .filter(|at| *at <= text.len())
                .ok_or("development sites: invalid offset")?;
            u32::try_from(at).map_err(|_| "development sites: source exceeds u32 offsets".into())
        };
        Ok([offset(span.line, span.col)?, offset(end.line, end.end_col)?])
    }

    /// Validate before lookup; the reader needs neither a compiler nor source files.
    #[inline(never)]
    pub fn read_development_table(bytes: &[u8], plan: &[u8]) -> Result<DevelopmentTable, String> {
        let invalid = "development sites: corrupt table; rebuild the development bundle";
        if bytes.len() < 68 || &bytes[..4] != b"XST\x01" {
            return Err(invalid.into());
        }
        let plan_digest: [u8; 32] = bytes[4..36].try_into().map_err(|_| invalid)?;
        if plan_digest[..] != Sha256::digest(plan)[..] {
            return Err(
                "development sites: plan digest mismatch; rebuild the development bundle".into(),
            );
        }
        let (mut input, checksum) = bytes.split_at(bytes.len() - 32);
        if Sha256::digest(input)[..] != *checksum {
            return Err(invalid.into());
        }
        input = &input[36..];
        let mut entries = std::collections::BTreeMap::new();
        fn take<'a>(input: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
            let out = input.get(..n)?;
            *input = &input[n..];
            Some(out)
        }
        let read = |input: &mut &[u8]| -> Option<((u8, u64), DevelopmentLocation)> {
            let kind = take(input, 1)?[0];
            let id = u64::from_le_bytes(take(input, 8)?.try_into().ok()?);
            let len = u32::from_le_bytes(take(input, 4)?.try_into().ok()?) as usize;
            let path = std::str::from_utf8(take(input, len)?).ok()?.to_owned();
            let mut n = [0; 6];
            for value in &mut n {
                *value = u32::from_le_bytes(take(input, 4)?.try_into().ok()?);
            }
            let site = DevelopmentLocation {
                path,
                range: [n[0], n[1]],
                position: [n[2], n[3], n[4], n[5]],
            };
            ((kind <= COMPONENT_USE_SITE || kind == REQUIRED_SEGMENTS)
                && public_path(&site.path)
                && site.valid_range())
            .then_some(((kind, id), site))
        };
        let mut contract_revision = None;
        while let Some(&kind) = input.first() {
            if kind == CONTRACT_REVISION {
                let revision = input[1..].try_into().map_err(|_| invalid)?;
                contract_revision = Some(contract_revision_label(revision));
                break;
            }
            let (key, site) = read(&mut input).ok_or(invalid)?;
            if entries.insert(key, site).is_some() {
                return Err(invalid.into());
            }
        }
        Ok(DevelopmentTable {
            plan_digest,
            entries,
            contract_revision,
        })
    }
}
