//! Direct setup writes go only to the loopback listener selected by the test runner.
use super::cookies::{now, Jar};
#[cfg(unix)]
use rustix::process::{kill_process_group, waitid, Pid, Signal, WaitId, WaitIdOptions};
use std::collections::BTreeMap;
use std::io::{self, BufRead, BufReader, Read};
use std::net::SocketAddr;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;
use ureq::http::{HeaderValue, Request};

fn loopback(endpoint: &str) -> Option<SocketAddr> {
    endpoint
        .strip_prefix("http://")?
        .parse::<SocketAddr>()
        .ok()
        .filter(|a| a.ip().is_loopback() && a.port() > 0)
}

#[derive(Default)]
pub(super) struct Server {
    addr: Option<SocketAddr>,
    child: Option<Child>,
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Some(child) = &mut self.child {
            #[cfg(unix)]
            let _ = kill_process_group(Pid::from_child(child), Signal::KILL);
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Server {
    pub(super) fn address(&mut self, app: &Path) -> Result<SocketAddr, String> {
        if let Some(child) = &mut self.child {
            // Keep the leader unreaped until Drop signals the group, so its ID cannot be reused.
            #[cfg(unix)]
            let stopped = waitid(
                WaitId::Pid(Pid::from_child(child)),
                WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT,
            )
            .map_err(|e| e.to_string())?
            .is_some();
            #[cfg(not(unix))]
            let stopped = child.try_wait().map_err(|e| e.to_string())?.is_some();
            if stopped {
                return Err(
                    "commands.server stopped before the request. Run it in the foreground.".into(),
                );
            }
        }
        if let Some(addr) = self.addr {
            return Ok(addr);
        }
        let addr = match std::env::var_os("EXACT_TEST_SERVER") {
            Some(origin) => origin.to_str().and_then(loopback).ok_or(
                "Set EXACT_TEST_SERVER to the test server's loopback origin, including the port",
            )?,
            None => self.start(app)?,
        };
        self.addr = Some(addr);
        Ok(addr)
    }

    fn start(&mut self, app: &Path) -> Result<SocketAddr, String> {
        const CHILD: &str = "EXACT_TEST_SERVER_CHILD";
        if std::env::var_os(CHILD).is_some() {
            return Err(
                "commands.server cannot start another test server. Run the server directly.".into(),
            );
        }
        let entry = super::entry(app);
        let root = entry.parent().unwrap_or(app);
        let manifest = contract::Manifest::read(root)?;
        let args = manifest.json.pointer("/commands/server")
            .and_then(|value| value.as_array())
            .ok_or("Declare commands.server in app.json or set EXACT_TEST_SERVER to a loopback origin with a port")?;
        let argv = args
            .iter()
            .map(|arg| arg.as_str().filter(|s| !s.is_empty()))
            .collect::<Option<Vec<_>>>()
            .filter(|argv| !argv.is_empty())
            .ok_or("Give commands.server a program and its arguments as nonempty strings")?;
        let mut command = Command::new(argv[0]);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let child = command
            .args(&argv[1..])
            .current_dir(root)
            .env(CHILD, "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Cannot start commands.server: {e}"))?;
        let child = self.child.insert(child);
        // The server binds port zero and reports the address it actually owns.
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let (ready, first) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut line = String::new();
            if stdout.by_ref().take(128).read_line(&mut line).is_ok() && line.ends_with('\n') {
                let _ = ready.send(loopback(line.trim_end()));
            }
            drop(ready);
            let _ = io::copy(&mut stdout, &mut io::sink());
        });
        first.recv_timeout(Duration::from_secs(10)).ok().flatten()
            .ok_or("Have commands.server print its HTTP loopback origin, such as http://127.0.0.1:8080, on the first line within 10 seconds".into())
    }
}

pub(super) fn send(
    addr: SocketAddr,
    method: &str,
    path: &str,
    body: Option<&str>,
    persona: Option<(&str, &mut Jar)>,
    expected: Option<u16>,
) -> Result<(), String> {
    let origin = format!("http://{addr}");
    let path = path.strip_prefix(&origin).unwrap_or(path);
    if !path.starts_with('/') || path.starts_with("//") || path.contains(['#', '\\']) {
        return Err("Use a path under the test server origin, such as /items".into());
    }
    let mut request = Request::builder()
        .method(method)
        .uri(format!("{origin}{path}"));
    let mut sent = Vec::new();
    if let Some((name, jar)) = &persona {
        if let Some(mut token) = bearer(name)? {
            token.set_sensitive(true);
            request = request.header("Authorization", token);
        }
        let (cookies, names) = jar.header(path, now());
        if let Some(mut cookies) = cookies {
            cookies.set_sensitive(true);
            request = request.header("Cookie", cookies);
        }
        sent = names;
    }
    if body.is_some() {
        request = request.header("Content-Type", "application/json");
    }
    let request = request
        .body(body.unwrap_or_default().as_bytes())
        .map_err(|_| "Invalid test request")?;
    let agent = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(5)))
        .build()
        .new_agent();
    let reply = agent
        .run(request)
        .map_err(|_| "Could not reach the test server or read its response")?;
    let status = reply.status();
    let mut cookies = String::new();
    if let Some((name, jar)) = persona {
        jar.store(reply.headers(), &addr.ip().to_string(), path, now());
        cookies = match sent.is_empty() {
            true => format!(". The request as {name} sent no cookies"),
            false => format!(
                ". The request as {name} sent these cookies: {}",
                sent.join(", ")
            ),
        };
    }
    if expected.map_or_else(|| status.is_success(), |code| status == code) {
        Ok(())
    } else {
        let want = expected.map_or_else(|| "2xx".to_owned(), |code| code.to_string());
        Err(format!(
            "Expected HTTP {want} from the test server, received {}{cookies}",
            status.as_u16()
        ))
    }
}

/// The token that `EXACT_TEST_PERSONAS` holds for `name`, which needs none.
fn bearer(name: &str) -> Result<Option<HeaderValue>, String> {
    let tokens = std::env::var("EXACT_TEST_PERSONAS").unwrap_or_default();
    if tokens.is_empty() {
        return Ok(None);
    }
    let tokens: BTreeMap<String, String> = serde_json::from_str(&tokens)
        .map_err(|_| "Supply a JSON object of test tokens in EXACT_TEST_PERSONAS")?;
    let Some(token) = tokens.get(name) else {
        return Ok(None);
    };
    if token.is_empty() {
        return Err(format!(
            "The token of {name} in EXACT_TEST_PERSONAS is empty"
        ));
    }
    HeaderValue::from_str(&format!("Bearer {token}"))
        .map(Some)
        .map_err(|_| "The test persona has an invalid token".into())
}
