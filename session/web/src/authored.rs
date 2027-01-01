//! Interruptible transport for private, non-replayable browser tests.
use super::*;
use exact_session::cli::web_test::{Browser, CallStep, PageRequest, Plan, Problem, Unset};
use exact_session_host::{CapabilityInfo, Completion as Reply, Ticket, Work};
use rustix::{
    event::{poll, PollFd, PollFlags},
    fs::{fcntl_getfl, fcntl_setfl, OFlags},
    process::{kill_process_group, test_kill_process_group, Pid, Signal},
};
use serde_json::{json, Value};
use std::{
    io::ErrorKind,
    os::fd::AsFd,
    time::{Duration, Instant},
};

impl Browser for Web {
    fn plan(&self) -> Result<&Plan, String> {
        let settings = self.settings.as_ref();
        Ok(&settings.ok_or("the page has no plan")?.plan)
    }
    fn module_aliases(&self) -> &[(String, String)] {
        self.settings.as_ref().map_or(&[], |s| &s.aliases)
    }
    fn streams(&self) -> &[String] {
        self.settings.as_ref().map_or(&[], |s| &s.streams)
    }
    fn stored(&self, name: &str, value: &str) -> Result<(String, bool, String), Problem> {
        let at = format!("stored {name}");
        let settings = (self.settings.as_ref())
            .ok_or_else(|| Problem::Incomplete(format!("`{at}`: the page has no plan")))?;
        let text = exact_session::test_driver::stored(&settings.plan, name, value, &at)
            .map_err(Problem::Failed)?;
        if settings.account() {
            return Err(Problem::Incomplete(format!(
                "`{at}` sets a value that this app keeps for the signed-in account, and a browser test opens signed out. Remove the line and reach the state with taps and typing"
            )));
        }
        let (key, window) = settings
            .destination(name, &text)
            .map_err(|why| Problem::Failed(format!("{at} {why}")))?;
        Ok((key, window, text))
    }
    fn configure(&mut self, launch: &Value) -> Result<(), Unset> {
        if self.pipe_failed || !matches!(self.child.try_wait(), Ok(None)) {
            self.restart_test()?;
        }
        let accounts: Vec<_> = (self.settings.iter())
            .flat_map(|settings| settings.accounts())
            .map(|(name, method, url)| json!({"name":name,"method":method,"url":url}))
            .collect();
        let mut launch = launch.clone();
        if !accounts.is_empty() {
            launch["accounts"] = accounts.into();
        }
        let mut bytes = serde_json::to_vec(&json!({"launch":launch})).unwrap();
        bytes.push(b'\n');
        let reply = self.transact(&bytes)?;
        if reply["configured"] != true {
            let why = match reply["error"].as_str() {
                Some(why) => why.trim_start_matches("Error: ").to_owned(),
                None => format!("Missing launch receipt: {reply}"),
            };
            let setting = reply["setting"].as_str().map(str::to_owned);
            return Err(Unset { setting, why });
        }
        self.at = Revisions::default();
        Ok(())
    }
    fn next_request(&mut self, rest: bool) -> Result<Option<PageRequest>, String> {
        let mut reply = self.ask(&json!({"next_request":{"rest":rest}}))?;
        let request = &mut reply["request"];
        if request.is_null() {
            return Ok(None);
        }
        let work: Work<CapabilityInfo> =
            serde_json::from_value(request["work"].take()).map_err(|e| e.to_string())?;
        Ok(Some(PageRequest {
            live: request["live"] == true,
            stream: (request.get("stream")).map(|index| index.as_u64().map(|i| i as usize)),
            socket: request["socket"] == true,
            imported: request["imported"] == true,
            awaited: request["awaited"].as_bool(),
            work,
        }))
    }
    fn answer(&mut self, ticket: Ticket, reply: &Reply) -> Result<bool, String> {
        let answer = json!({"answer_request":{"ticket":ticket,"reply":reply}});
        Ok(self.ask(&answer)?["answered"] == true)
    }
    fn call(&mut self, ticket: Ticket, step: CallStep) -> Result<(), String> {
        let mut answer = json!({"ticket":ticket});
        match step {
            CallStep::Run => answer["run"] = json!(true),
            CallStep::Own => {}
            CallStep::Value(value) => answer["value"] = value,
            CallStep::Failure(failure) => {
                answer["failure"] = json!({"code":failure.source_code,"message":failure.message})
            }
        }
        self.ask(&json!({"answer_call":answer})).map(drop)
    }
    fn live(&mut self) -> Result<Vec<Ticket>, String> {
        let live = self.ask(&json!({"live_requests":true}))?["live"].take();
        serde_json::from_value(live).map_err(|e| e.to_string())
    }
    fn ask(&mut self, record: &Value) -> Result<Value, String> {
        let reply = self.transact(format!("{record}\n").as_bytes())?;
        match reply["error"].as_str() {
            Some(why) => Err(why.trim_start_matches("Error: ").into()),
            None => Ok(reply),
        }
    }
}

impl Web {
    pub fn launch_test(
        app: &Path,
        dir: &Path,
        cancel: Arc<AtomicBool>,
    ) -> Result<Self, Unpublished> {
        if cancel.load(Ordering::Relaxed) {
            return Err("Test interrupted".into());
        }
        Self::start_with(
            app,
            dir.parent().ok_or("Missing test directory")?,
            "web",
            &installed_helper()?,
            Some(cancel),
        )
    }

    /// An earlier case timed out or lost its browser. The publication is still good.
    fn restart_test(&mut self) -> Result<(), String> {
        if self
            .test
            .as_ref()
            .is_some_and(|cancel| cancel.load(Ordering::Relaxed))
        {
            return Err("Test interrupted".into());
        }
        stop_group(&mut self.child, false)?;
        // The directory's lease stays. The port's goes with its listener.
        self.leases.truncate(1);
        let session = self.dir.file_name().and_then(|name| name.to_str());
        (self.child, self.input, self.output) = Self::spawn(
            &self.helper,
            &self.dir,
            session.expect("session name"),
            self.launched_sources.revision(),
            "publication",
            None,
        )?;
        self.pipe_failed = false;
        self.ready_port()
    }

    pub(super) fn ready_port(&mut self) -> Result<(), String> {
        if self.test.is_some() {
            for fd in [self.input.as_fd(), self.output.get_ref().as_fd()] {
                fcntl_getfl(fd)
                    .and_then(|flags| fcntl_setfl(fd, flags | OFlags::NONBLOCK))
                    .map_err(|e| e.to_string())?;
            }
        }
        let ready = self.transact(&[])?;
        let port = self
            .claim_port(ready["port"].as_u64())
            .map_err(|error| format!("Web launch: {ready}; {error}"))?;
        if self.test.is_some() && ready["authored"] != true {
            return Err("Update the installed browser helper to run authored tests".into());
        }
        self.leases.push(port);
        Ok(())
    }

    pub(super) fn transact(&mut self, mut bytes: &[u8]) -> Result<Value, String> {
        let Some(cancel) = &self.test else {
            self.input
                .write_all(bytes)
                .and_then(|_| self.input.flush())
                .map_err(|e| e.to_string())?;
            return self.read();
        };
        if self.pipe_failed {
            return Err("Browser transport stopped".into());
        }
        // One deadline covers partial writes, partial replies and a silent helper.
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut line = Vec::new();
        self.pipe_failed = true;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("Test interrupted".into());
            }
            if Instant::now() >= deadline {
                return Err("Browser timed out after 30 seconds".into());
            }
            let pending = if bytes.is_empty() {
                match exact_session_host::read_reply(&mut self.output, &mut line) {
                    Ok(0) => return Err("Browser closed before answering".into()),
                    Ok(_) => {
                        let reply = serde_json::from_slice(&line).map_err(|e| e.to_string())?;
                        self.pipe_failed = false;
                        return Ok(reply);
                    }
                    Err(e) if e.kind() == ErrorKind::WouldBlock => {
                        PollFd::new(self.output.get_ref(), PollFlags::IN)
                    }
                    Err(e) => return Err(e.to_string()),
                }
            } else {
                match self.input.write(bytes) {
                    Ok(0) => return Err("Browser closed before reading".into()),
                    Ok(n) => {
                        bytes = &bytes[n..];
                        continue;
                    }
                    Err(e) if e.kind() == ErrorKind::WouldBlock => {
                        PollFd::new(&self.input, PollFlags::OUT)
                    }
                    Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                    Err(e) => return Err(e.to_string()),
                }
            };
            let wait = Duration::from_millis(100).try_into().unwrap();
            if let Err(e) = poll(&mut [pending], Some(&wait)) {
                if e != rustix::io::Errno::INTR {
                    return Err(e.to_string());
                }
            }
        }
    }

    pub(super) fn release_test(&mut self, accepted: bool) -> Result<(), String> {
        self.closed = true;
        let stopped = stop_group(&mut self.child, accepted);
        self.leases.clear();
        stopped
    }
}

// The helper leads a private group from spawn. Its browser inherits that group
// before launch can publish a PID or answer the first exchange.
pub(super) fn stop_group(child: &mut Child, closed: bool) -> Result<(), String> {
    let group = Pid::from_child(child);
    let mut forced = false;
    // Only a browser that hangs takes this long; one on a busy machine can take seconds.
    let mut deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if !forced && (!closed || Instant::now() >= deadline) {
            match kill_process_group(group, Signal::KILL) {
                // macOS refuses a signal to a group whose processes have all exited.
                Ok(()) | Err(rustix::io::Errno::SRCH | rustix::io::Errno::PERM) => {}
                Err(e) => return Err(format!("Stop browser group {group}: {e}")),
            }
            forced = true;
            deadline = Instant::now() + Duration::from_secs(2);
        }
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            match test_kill_process_group(group) {
                Err(rustix::io::Errno::SRCH) if closed && forced => {
                    return Err("Browser group required forced termination".into())
                }
                Err(rustix::io::Errno::SRCH) if closed && !status.success() => {
                    return Err(format!("Browser helper exited with {status}"))
                }
                Err(rustix::io::Errno::SRCH) => return Ok(()),
                Ok(()) | Err(rustix::io::Errno::PERM) => {}
                Err(e) => return Err(format!("Check browser group {group}: {e}")),
            }
        }
        if forced && Instant::now() >= deadline {
            return Err(format!("Browser group {group} did not exit"));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}
