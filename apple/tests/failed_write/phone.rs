//! Where `kept.rs` ends the UIKit app: a simulator, or an iPhone or iPad on a cable.
use super::*;
use exact_apple_tool::{build::Product, simulator::simctl};
use std::{
    net::{IpAddr, Shutdown, TcpListener, TcpStream, UdpSocket},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

pub(super) trait Phone {
    /// This Mac's address for the app.
    fn address(&self) -> IpAddr;
    fn install(&self);
    fn uninstall(&self);
    fn launch(&self, arguments: &[&str]) -> i32;
    fn signal(&self, pid: i32, signal: &str);
    fn runs(&self, pid: i32) -> bool;
    /// A file or folder of the app's data container, as it is now.
    fn read(&self, path: &str) -> Option<PathBuf>;
    /// The data protection that the system reports for the folder of operations.
    fn protection(&self) -> &str;
}

fn run(command: &mut Command) -> Result<String, String> {
    let output = command.output().unwrap();
    if output.status.success() {
        Ok(String::from_utf8(output.stdout).unwrap())
    } else {
        Err(format!(
            "{command:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        ))
    }
}

pub(super) struct Simulator {
    pub(super) id: String,
    pub(super) app: Product,
}
impl Phone for Simulator {
    fn address(&self) -> IpAddr {
        "127.0.0.1".parse().unwrap()
    }
    fn install(&self) {
        simctl(&["install", &self.id, self.app.bundle.to_str().unwrap()]).unwrap();
    }
    fn uninstall(&self) {
        let _ = simctl(&["uninstall", &self.id, &self.app.identifier]);
    }
    fn launch(&self, arguments: &[&str]) -> i32 {
        let launch = ["launch", &self.id, &self.app.identifier];
        let reply = simctl(&[&launch, arguments].concat()).unwrap();
        reply.rsplit_once(": ").unwrap().1.trim().parse().unwrap()
    }
    /// A simulator's app is a process of this Mac.
    fn signal(&self, pid: i32, signal: &str) {
        run(Command::new("kill").args(["-s", signal, &pid.to_string()])).unwrap();
    }
    fn runs(&self, pid: i32) -> bool {
        run(Command::new("kill").args(["-0", &pid.to_string()])).is_ok()
    }
    fn read(&self, path: &str) -> Option<PathBuf> {
        let container = ["get_app_container", &self.id, &self.app.identifier, "data"];
        let path = Path::new(&simctl(&container).unwrap()).join(path);
        path.exists().then_some(path)
    }
    /// It keeps none. `kept_protection_inherits_and_refuses_the_locked_fault` has the check.
    fn protection(&self) -> &str {
        ""
    }
}
impl Drop for Simulator {
    fn drop(&mut self) {
        self.uninstall();
    }
}

pub(super) struct Device {
    id: String,
    app: Product,
    copies: tempfile::TempDir,
}
impl Device {
    /// Signs the app for the device in `EXACT_TEST_IPHONE`.
    pub(super) fn new(app: Product) -> Self {
        let set = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("set {name}"));
        let copies = tempfile::tempdir().unwrap();
        let profile = set("EXACT_TEST_PROVISIONING_PROFILE");
        let plain = copies.path().join("profile.plist");
        let mut decode = Command::new("security");
        run(decode.args(["cms", "-D", "-i", &profile, "-o"]).arg(&plain)).unwrap();
        let team = ["-extract", "TeamIdentifier.0", "raw", "-o", "-"];
        let team = run(Command::new("plutil").args(team).arg(&plain)).unwrap();
        let team = team.trim();
        let grants = copies.path().join("grants.plist");
        fs::write(
            &grants,
            json!({
                "application-identifier": format!("{team}.{}", app.identifier),
                "com.apple.developer.team-identifier": team,
                "get-task-allow": true,
            })
            .to_string(),
        )
        .unwrap();
        run(Command::new("plutil")
            .args(["-convert", "xml1"])
            .arg(&grants))
        .unwrap();
        fs::copy(&profile, app.bundle.join("embedded.mobileprovision")).unwrap();
        run(Command::new("codesign")
            .args(["--force", "--timestamp=none", "--sign"])
            .arg(set("EXACT_TEST_SIGN_IDENTITY"))
            .arg("--entitlements")
            .args([&grants, &app.bundle]))
        .unwrap();
        Self {
            id: set("EXACT_TEST_IPHONE"),
            app,
            copies,
        }
    }
    fn control(&self, command: &[&str], arguments: &[&str]) -> Result<Value, String> {
        let reply = tempfile::NamedTempFile::new_in(&self.copies).unwrap();
        run(Command::new("xcrun")
            .args(["devicectl", "device"])
            .args(command)
            .args(["--device", &self.id, "--json-output"])
            .arg(reply.path())
            .args(arguments))?;
        let reply: Value = serde_json::from_slice(&fs::read(reply.path()).unwrap()).unwrap();
        Ok(reply["result"].clone())
    }
}
impl Phone for Device {
    /// The cable's own network, for which the system does not ask the person.
    fn address(&self) -> IpAddr {
        let details = self.control(&["info", "details"], &[]).unwrap();
        let device = &details["connectionProperties"]["tunnelIPAddress"];
        let device: IpAddr = device.as_str().unwrap().parse().unwrap();
        let socket = UdpSocket::bind("[::]:0").unwrap();
        socket.connect((device, 9)).unwrap();
        socket.local_addr().unwrap().ip()
    }
    fn install(&self) {
        let bundle = self.app.bundle.to_str().unwrap();
        self.control(&["install", "app"], &[bundle]).unwrap();
    }
    fn uninstall(&self) {
        let _ = self.control(&["uninstall", "app"], &[&self.app.identifier]);
    }
    fn launch(&self, arguments: &[&str]) -> i32 {
        let app = [&*self.app.identifier, "--"];
        let reply = self.control(&["process", "launch"], &[&app, arguments].concat());
        let pid = &reply.unwrap()["process"]["processIdentifier"];
        pid.as_i64().unwrap() as i32
    }
    fn signal(&self, pid: i32, signal: &str) {
        let signal = ["--pid", &pid.to_string(), "--signal", signal];
        self.control(&["process", "signal"], &signal).unwrap();
    }
    fn runs(&self, pid: i32) -> bool {
        let reply = self.control(&["info", "processes"], &[]).unwrap();
        let all = reply["runningProcesses"].as_array().unwrap();
        all.iter().any(|p| p["processIdentifier"] == pid)
    }
    fn read(&self, path: &str) -> Option<PathBuf> {
        let to = tempfile::tempdir_in(&self.copies).unwrap().keep();
        let to = to.join("copy");
        let app = ["--domain-type", "appDataContainer", "--domain-identifier"];
        let files = ["--source", path, "--destination", to.to_str().unwrap()];
        let arguments = [&app[..], &[&self.app.identifier], &files].concat();
        self.control(&["copy", "from"], &arguments).ok()?;
        Some(to)
    }
    fn protection(&self) -> &str {
        "NSFileProtectionCompleteUntilFirstUserAuthentication"
    }
}
impl Drop for Device {
    fn drop(&mut self) {
        self.uninstall();
    }
}

/// The app's way to the server. It drops every connection after the first until it is open, so
/// an app that lost the first answer gets no other.
pub(super) struct Link {
    pub(super) origin: String,
    open: Arc<AtomicBool>,
}
impl Link {
    pub(super) fn new(address: IpAddr, server: &str) -> Self {
        let listener = TcpListener::bind((address, 0)).unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = server.strip_prefix("http://").unwrap().to_owned();
        let open = Arc::new(AtomicBool::new(false));
        let gate = open.clone();
        std::thread::spawn(move || {
            for (index, app) in listener.incoming().enumerate() {
                let mut app = app.unwrap();
                if index > 0 && !gate.load(Ordering::SeqCst) {
                    continue;
                }
                let Ok(mut server) = TcpStream::connect(&server) else {
                    return;
                };
                let (mut from, mut to) = (app.try_clone().unwrap(), server.try_clone().unwrap());
                std::thread::spawn(move || std::io::copy(&mut from, &mut to));
                let _ = std::io::copy(&mut server, &mut app);
                let _ = app.shutdown(Shutdown::Both);
            }
        });
        Self { origin, open }
    }
    pub(super) fn open(&self) {
        self.open.store(true, Ordering::SeqCst);
    }
}
