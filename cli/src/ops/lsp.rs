//! Contract language server over LSP 3.17 full-document sync (LLP 1209.009 D3).

mod features;
#[cfg(test)]
mod tests;

use super::check;
use exact_diag::{Class, Diagnostic, Severity};
use exact_op::{Outcome, Request};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};
use url::Url;

pub fn run(request: &Request) -> Outcome {
    let mut server = Server::default();
    if !request.flag("json") {
        if let Err(e) = server.serve(request) {
            let mut error = Diagnostic::new(
                exact_diag::ids::CLI_ARGUMENT_MALFORMED,
                format!("Restart the LSP connection. {e}"),
            );
            // LSP requires exit code 1 unless the client sent shutdown first.
            error.class = Class::Finding;
            return Outcome::refused(vec![error]);
        }
    }
    Outcome::new(server.capabilities(), "")
}

fn read(input: &mut impl BufRead) -> io::Result<Option<Value>> {
    let mut length = None;
    for line in input.by_ref().take(8192).lines() {
        let line = line?;
        if line.is_empty() {
            let mut bytes = vec![0; length.ok_or(io::ErrorKind::InvalidData)?];
            input.read_exact(&mut bytes)?;
            return Ok(Some(serde_json::from_slice(&bytes)?));
        }
        if let Some((key, value)) = line.split_once(':') {
            if key.eq_ignore_ascii_case("Content-Length") {
                length = value
                    .trim()
                    .parse::<usize>()
                    .ok()
                    .filter(|n| *n <= check::MAX_CHECK_STDIN_BYTES);
            }
        }
    }
    if length.is_some() {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(None)
}

fn send(msg: Value) -> io::Result<()> {
    let body = msg.to_string();
    let mut out = io::stdout().lock();
    write!(out, "Content-Length: {}\r\n\r\n{body}", body.len())?;
    out.flush()
}

struct Buffer {
    text: Arc<str>,
    parsed: Arc<str>,
    fixes: Vec<(Value, exact_diag::Fix)>,
    version: i64,
    uri: String,
}

type Queue = VecDeque<io::Result<Value>>;
type Inbox = mpsc::Receiver<io::Result<Value>>;
type Files = BTreeMap<PathBuf, Vec<Value>>;

#[derive(Default)]
struct Server {
    compiler: contract::CompileSession,
    docs: BTreeMap<PathBuf, Buffer>,
    dirty: BTreeSet<PathBuf>,
    published: BTreeMap<PathBuf, BTreeSet<PathBuf>>,
    /// The editor's path for each canonical folder it reached through a link.
    aliases: BTreeMap<PathBuf, PathBuf>,
    hosts: Vec<&'static str>,
    utf8: bool,
    shutdown: bool,
}

fn path(params: &Value) -> Option<PathBuf> {
    let url = Url::parse(params["textDocument"]["uri"].as_str()?).ok()?;
    let file = url.to_file_path().ok()?;
    if url.scheme() != "file" || !check::overlays::contract_path(&file) {
        return None;
    }
    canonical(&file)
}

/// The key of an open buffer, which may not have been saved yet.
fn canonical(file: &Path) -> Option<PathBuf> {
    let parent = file.parent()?.canonicalize().ok()?;
    let unsaved = parent.join(file.file_name()?);
    Some(file.canonicalize().unwrap_or(unsaved))
}

/// Refusals that can come from checking a file without the app that will use it.
fn needs_app(d: &Diagnostic) -> bool {
    matches!(
        d.actual.as_deref(),
        Some(
            "[analyze-no-component]"
                | "[analyze-root-props]"
                | "[contract-members-unlisted]"
                | "[forma-unknown-token]"
                | "[syntax-missing-provide]"
        )
    )
}

impl Server {
    fn serve(&mut self, request: &Request) -> io::Result<()> {
        // Keep reading while the compiler runs. Only the serving thread owns the session.
        let (tx, rx) = mpsc::sync_channel(8);
        std::thread::spawn(move || {
            let mut input = io::stdin().lock();
            loop {
                let Some(item) = read(&mut input).transpose() else {
                    break;
                };
                let done = !matches!(&item, Ok(msg) if msg["method"] != "exit");
                if tx.send(item).is_err() || done {
                    break;
                }
            }
        });
        let mut queue = Queue::new();
        loop {
            queue.extend(rx.try_iter());
            let msg = if let Some(msg) = queue.pop_front() {
                msg?
            } else if let (false, Some(root)) = (self.shutdown, self.dirty.pop_first()) {
                self.recheck(request, root, &mut queue, &rx)?;
                continue;
            } else if let Ok(msg) = rx.recv() {
                msg?
            } else {
                return Ok(());
            };
            if msg["method"] == "exit" {
                return if self.shutdown {
                    Ok(())
                } else {
                    Err(io::Error::other("The client sent exit before shutdown."))
                };
            }
            if msg.get("id").is_some() {
                if !self.shutdown && msg["method"] == "textDocument/codeAction" {
                    if let Some(file) = path(&msg["params"]) {
                        let root = self.root(&file);
                        if self.dirty.remove(&root) {
                            self.recheck(request, root, &mut queue, &rx)?;
                        }
                    }
                }
                send(self.reply(&msg, &request.cwd, &mut queue, &rx))?;
            } else if !self.shutdown {
                self.edit(&msg);
            }
        }
    }

    /// Whether the client has already sent another edit to a file of `root`.
    fn overtaken(&self, root: &Path, queue: &mut Queue, rx: &Inbox) -> bool {
        queue.extend(rx.try_iter());
        queue.iter().flatten().any(|msg| {
            matches!(
                msg["method"].as_str(),
                Some("textDocument/didOpen" | "textDocument/didChange" | "textDocument/didClose")
            ) && path(&msg["params"]).is_some_and(|file| {
                self.root(&file) == root
                    || (msg["method"] == "textDocument/didOpen"
                        && file.ends_with("app.contract")
                        && !root.ends_with("app.contract")
                        && file.parent().is_some_and(|dir| root.starts_with(dir)))
            })
        })
    }

    fn recheck(
        &mut self,
        request: &Request,
        root: PathBuf,
        queue: &mut Queue,
        rx: &Inbox,
    ) -> io::Result<()> {
        if let Some(files) = self.check_latest(request, &root, queue, rx) {
            self.publish(root, files)
        } else {
            self.dirty.insert(root);
            Ok(())
        }
    }

    fn check_latest(
        &mut self,
        request: &Request,
        root: &Path,
        queue: &mut Queue,
        rx: &Inbox,
    ) -> Option<Files> {
        let files = self.check(request, root);
        (!self.overtaken(root, queue, rx)).then_some(files)
    }

    fn reply(&mut self, msg: &Value, cwd: &Path, queue: &mut Queue, rx: &Inbox) -> Value {
        let params = &msg["params"];
        let mut result = self.request(msg["method"].as_str().unwrap_or_default(), params, cwd);
        // Navigation and edits both depend on the current bindings across the app.
        if path(params).is_some_and(|file| self.overtaken(&self.root(&file), queue, rx)) {
            result = result.and(Err((-32801, "Document changed")));
        }
        match result {
            Ok(value) => json!({"jsonrpc":"2.0","id":msg["id"],"result":value}),
            Err((code, message)) => {
                json!({"jsonrpc":"2.0","id":msg["id"],"error":{"code":code,"message":message}})
            }
        }
    }

    fn capabilities(&self) -> Value {
        json!({"capabilities":{
            "positionEncoding": if self.utf8 {"utf-8"} else {"utf-16"},
            "textDocumentSync":1,
            "completionProvider":{"triggerCharacters":[".", "=", "\""]},
            "hoverProvider":true,
            "signatureHelpProvider":{"triggerCharacters":["(", ",", "="]},
            "definitionProvider":true, "referencesProvider":true, "documentSymbolProvider":true,
            "renameProvider":true, "documentFormattingProvider":true, "codeActionProvider":true
        }})
    }

    fn request(
        &mut self,
        method: &str,
        p: &Value,
        cwd: &Path,
    ) -> Result<Value, (i32, &'static str)> {
        if self.shutdown {
            return Err((-32600, "Server has shut down"));
        }
        match method {
            "initialize" => {
                self.utf8 = p["capabilities"]["general"]["positionEncodings"]
                    .as_array()
                    .is_some_and(|list| list.iter().any(|e| e == "utf-8"));
                if let Some(hosts) = p["initializationOptions"]["hosts"].as_array() {
                    let allowed = crate::operation("check").unwrap().hosts;
                    for name in hosts {
                        let host = allowed
                            .iter()
                            .find(|h| name == **h)
                            .ok_or((-32602, "Use a host listed by exact help check"))?;
                        if !self.hosts.contains(host) {
                            self.hosts.push(host);
                        }
                    }
                }
                Ok(self.capabilities())
            }
            "shutdown" => {
                self.shutdown = true;
                Ok(Value::Null)
            }
            "textDocument/formatting"
            | "textDocument/completion"
            | "textDocument/hover"
            | "textDocument/signatureHelp"
            | "textDocument/definition"
            | "textDocument/references"
            | "textDocument/documentSymbol"
            | "textDocument/rename"
            | "textDocument/codeAction" => {
                let file = path(p).ok_or((-32602, "Open a local .contract file"))?;
                Ok(self.feature(method, p, &file, cwd).unwrap_or_default())
            }
            _ => Err((-32601, "Method not found")),
        }
    }

    fn root(&self, file: &Path) -> PathBuf {
        file.ancestors()
            .skip(1)
            .map(|p| p.join("app.contract"))
            .find(|p| self.docs.contains_key(p) || p.is_file())
            .unwrap_or_else(|| file.to_owned())
    }

    /// Just before an app opens or just after it closes, these are the roots
    /// of its open files without that app. A nested app keeps its own files.
    fn other_roots(&mut self, file: &Path) {
        if !file.ends_with("app.contract") || file.is_file() {
            return;
        }
        if let Some(dir) = file.parent() {
            for path in self.docs.keys().filter(|p| p.starts_with(dir)) {
                let root = self.root(path);
                if !root.ends_with("app.contract") || !root.starts_with(dir) {
                    self.dirty.insert(root);
                }
            }
        }
    }

    fn edit(&mut self, msg: &Value) -> Option<()> {
        let method = msg["method"].as_str()?;
        let p = &msg["params"];
        let file = path(p)?;
        let doc = &p["textDocument"];
        let text = match method {
            "textDocument/didOpen" => {
                let text = doc["text"].as_str()?;
                self.other_roots(&file);
                text
            }
            "textDocument/didChange" => {
                let change = p["contentChanges"].as_array()?.last()?;
                if !change["range"].is_null()
                    || self.docs.get(&file)?.version >= doc["version"].as_i64()?
                {
                    return None;
                }
                change["text"].as_str()?
            }
            "textDocument/didClose" => {
                let root = self.root(&file);
                self.docs.remove(&file)?;
                self.dirty.insert(root);
                self.other_roots(&file);
                return Some(());
            }
            _ => return None,
        };
        let mut shown = Url::parse(doc["uri"].as_str()?).ok()?.to_file_path().ok()?;
        let mut real = file.clone();
        while real.file_name() == shown.file_name() && real.pop() && shown.pop() {}
        if real != shown {
            self.aliases.insert(real, shown);
        }
        let text: Arc<str> = text.into();
        let parsed = match self.docs.get(&file) {
            Some(old) if contract_syntax::parse_source_partial_raw(&text, 0).is_err() => {
                old.parsed.clone()
            }
            _ => text.clone(),
        };
        self.docs.insert(
            file.clone(),
            Buffer {
                text,
                parsed,
                fixes: Vec::new(),
                version: doc["version"].as_i64()?,
                uri: doc["uri"].as_str()?.into(),
            },
        );
        self.dirty.insert(self.root(&file));
        Some(())
    }

    fn uri(&self, file: &Path) -> Option<String> {
        if let Some(doc) = self.docs.get(file) {
            return Some(doc.uri.clone());
        }
        let shown = self.aliases.iter().find_map(|(real, shown)| {
            let path = shown.join(file.strip_prefix(real).ok()?);
            (canonical(&path)? == file).then_some(path)
        });
        shown
            .and_then(|path| Url::from_file_path(path).ok())
            .or_else(|| Url::from_file_path(file).ok())
            .map(Into::into)
    }

    /// Module declarations use app-relative paths. The CLI can also shorten
    /// a source path relative to the directory that launched the editor.
    fn reported_file(&self, root: &Path, cwd: &Path, name: &str) -> Option<PathBuf> {
        if name.is_empty() || name.starts_with("exact:") {
            return None;
        }
        let path = root.parent()?.join(name);
        let file = if path.is_file() || self.docs.contains_key(&path) || !cwd.is_absolute() {
            path
        } else {
            cwd.join(name)
        };
        let file = canonical(&file)?;
        self.uri(&file).map(|_| file)
    }

    fn text(&self, file: &Path) -> Option<Arc<str>> {
        self.docs
            .get(file)
            .map(|d| d.text.clone())
            .or_else(|| std::fs::read_to_string(file).ok().map(Into::into))
    }

    fn range(&self, text: &str, start: usize, end: usize) -> Value {
        let pos = |at| {
            let prefix = &text[..text.floor_char_boundary(at)];
            let line = prefix.rsplit('\n').next().unwrap();
            let character = if self.utf8 {
                line.len()
            } else {
                line.encode_utf16().count()
            };
            json!({"line":prefix.matches('\n').count(), "character":character})
        };
        json!({"start":pos(start),"end":pos(end)})
    }

    /// The findings of `exact check` on one entry, and the files it read.
    fn findings(
        &mut self,
        request: &Request,
        entry: &Path,
        hosts: &[&'static str],
    ) -> (Vec<Diagnostic>, Vec<PathBuf>) {
        // A module's interface has its own grammar, which `exact check` does not read.
        if entry.ends_with("module.contract") {
            return Default::default();
        }
        let mut check = request.clone();
        check.verb = "check";
        let (out, read) = self.compiler.observe_source_paths(|compiler| {
            check::for_hosts(hosts, |host| {
                check.host = host;
                let entry = entry.to_string_lossy();
                check::check_source(&check, &entry, false, Some(&mut *compiler)).0
            })
        });
        (out.findings, read)
    }

    fn check(&mut self, request: &Request, root: &Path) -> Files {
        let mut files = Files::new();
        for path in self.docs.keys().filter(|p| self.root(p) == root) {
            files.entry(path.clone()).or_default();
        }
        if !files.is_empty() {
            files.entry(root.into()).or_default();
            self.compiler
                .set_contract_overlays(self.docs.iter().map(|(p, d)| (p, d.text.clone())));
            for file in files.keys() {
                if let Some(doc) = self.docs.get_mut(file) {
                    doc.fixes.clear();
                }
            }
            let (mut findings, read) = self.findings(request, root, &self.hosts.clone());
            // The app does not use its tests, other entries or a component without a `use`.
            for file in files.keys().filter(|f| *f != root && !read.contains(f)) {
                for d in self.findings(request, file, &[]).0 {
                    if !needs_app(&d) && !findings.contains(&d) {
                        findings.push(d);
                    }
                }
            }
            for d in findings {
                let mut file = root.to_owned();
                let mut range = self.range("", 0, 0);
                if let Some(r) = &d.range {
                    if let Some(path) = self.reported_file(root, &request.cwd, &r.file) {
                        file = path;
                        range = self.range(&self.text(&file).unwrap_or_default(), r.start, r.end);
                    }
                }
                if let Some(doc) = self.docs.get_mut(&file) {
                    doc.fixes
                        .extend(d.fixes.into_iter().map(|fix| (range.clone(), fix)));
                }
                let severity = if d.severity == Severity::Error { 1 } else { 2 };
                files.entry(file).or_default().push(json!({
                    "range":range,"severity":severity,"code":d.id,"source":"exact",
                    "message":d.message,"data":d.range
                }));
            }
        }
        files
    }

    fn publish(&mut self, root: PathBuf, mut files: Files) -> io::Result<()> {
        // Clear all files from the last published revision, including removed imports.
        let previous = self.published.remove(&root).unwrap_or_default();
        if !files.is_empty() {
            self.published.insert(root, files.keys().cloned().collect());
        }
        for file in previous {
            // A new root may already have published this file or be about to check it.
            if !self.docs.contains_key(&file)
                && !self.published.values().any(|set| set.contains(&file))
            {
                files.entry(file).or_default();
            }
        }
        for (file, diagnostics) in files {
            let Some(uri) = self.uri(&file) else { continue };
            let mut params = json!({"uri":uri,"diagnostics":diagnostics});
            if let Some(doc) = self.docs.get(&file) {
                params["version"] = json!(doc.version);
            }
            send(
                json!({"jsonrpc":"2.0","method":"textDocument/publishDiagnostics","params":params}),
            )?;
        }
        Ok(())
    }
}
