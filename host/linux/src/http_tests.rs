use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{Shutdown, SocketAddr, TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

pub(crate) const WAIT: Duration = Duration::from_secs(10);

pub(crate) struct Server {
    pub at: SocketAddr,
    requests: Arc<Mutex<Vec<(usize, String, Vec<u8>)>>>,
    stopped: Arc<AtomicBool>,
    connections: Arc<AtomicUsize>,
    worker: Option<JoinHandle<()>>,
    #[allow(dead_code)]
    orders: std::sync::mpsc::Receiver<String>,
}

impl Server {
    pub fn open() -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let at = listener.local_addr().unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let stopped = Arc::new(AtomicBool::new(false));
        let count = Arc::new(AtomicUsize::new(0));
        let (ordered, orders) = std::sync::mpsc::channel();
        let connections_count = count.clone();
        let (seen, stop) = (requests.clone(), stopped.clone());
        let worker = thread::spawn(move || {
            let mut connections = Vec::new();
            let mut workers = Vec::new();
            for stream in listener.incoming() {
                let stream = stream.unwrap();
                if stop.load(Ordering::Acquire) {
                    break;
                }
                let connection = connections_count.fetch_add(1, Ordering::AcqRel);
                stream.set_read_timeout(Some(WAIT)).unwrap();
                let stream = Arc::new(stream);
                connections.push(Arc::downgrade(&stream));
                let seen = seen.clone();
                let ordered = ordered.clone();
                workers.push(thread::spawn(move || {
                    let mut reader = BufReader::new(&*stream);
                    let mut writer = &*stream;
                    while let Some((line, body)) = request(&mut reader) {
                        let path = line.split_whitespace().nth(1).unwrap();
                        let mut requests = seen.lock().unwrap();
                        let first_order = path.starts_with("/orders/")
                            && !requests.iter().any(|(_, earlier, _)| earlier == &line);
                        requests.push((connection, line.clone(), body));
                        let repeated = requests.iter().filter(|(_, line, _)| line.contains(" /drop ")).count() > 1;
                        drop(requests);
                        if let Some(id) = path.strip_prefix("/orders/") {
                            if first_order {
                                stream.shutdown(Shutdown::Both).unwrap();
                                let _ = ordered.send(id.to_owned());
                                break;
                            }
                            let _ = ordered.send(id.to_owned());
                        }
                        match path {
                            "/drop" if !repeated => break,
                            "/silent" => (),
                            "/ndjson-empty" => {
                                writer.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nContent-Length: 0\r\n\r\n").unwrap();
                                break;
                            }
                            "/ndjson-partial" => {
                                writer.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nContent-Length: 1\r\n\r\n{").unwrap();
                                break;
                            }
                            path if path.starts_with("/status/") => {
                                let status: u16 = path.trim_start_matches("/status/").parse().unwrap();
                                write!(writer, "HTTP/1.1 {status} Test\r\nContent-Length: 0\r\n\r\n").unwrap();
                            }
                            #[cfg(target_os = "linux")]
                            "/reset" => {
                                reset(&stream);
                                return;
                            }
                            "/too-large" => {
                                writer.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 8388609\r\n\r\n").unwrap();
                                let _ = writer.write_all(&vec![b'x'; 8 * 1024 * 1024 + 1]);
                                break;
                            }
                            "/cut" => {
                                writer.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 12\r\n\r\nx").unwrap();
                                break;
                            }
                            "/redirect" => {
                                let closed = closed_port();
                                write!(writer, "HTTP/1.1 302 Found\r\nLocation: http://{closed}/drop\r\nContent-Length: 0\r\n\r\n").unwrap();
                            }
                            _ => writer.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\n1").unwrap(),
                        }
                    }
                    let _ = stream.shutdown(Shutdown::Both);
                }));
            }
            for stream in connections {
                if let Some(stream) = stream.upgrade() {
                    let _ = stream.shutdown(Shutdown::Both);
                }
            }
            for worker in workers {
                worker.join().unwrap();
            }
        });
        Self {
            at,
            requests,
            stopped,
            connections: count,
            worker: Some(worker),
            orders,
        }
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.at)
    }

    #[allow(dead_code)]
    pub fn next_order(&self) -> String {
        self.orders
            .recv_timeout(WAIT)
            .expect("no order reached the server")
    }

    #[allow(dead_code)]
    pub fn order_attempts(&self) -> Vec<String> {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .filter_map(|(_, line, _)| {
                line.split_whitespace()
                    .nth(1)?
                    .strip_prefix("/orders/")
                    .map(str::to_owned)
            })
            .collect()
    }

    pub fn connections(&self) -> usize {
        self.connections.load(Ordering::Acquire)
    }

    pub fn assert_kept(&self, first: &str, next: &str) {
        let requests = self.requests.lock().unwrap();
        let find = |path: &str| {
            requests
                .iter()
                .find(|(_, line, _)| line.split_whitespace().nth(1) == Some(path))
                .unwrap()
                .0
        };
        assert_eq!(
            find(first),
            find(next),
            "{next} must use the connection of {first}"
        );
    }

    pub fn assert_reused(&self) {
        self.assert_kept("/warm", "/drop");
        assert_eq!(self.connections(), 1);
    }

    pub fn dropped(&self) -> Vec<(String, Vec<u8>)> {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, line, _)| line.contains(" /drop "))
            .map(|(_, line, body)| (line.clone(), body.clone()))
            .collect()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        let _ = TcpStream::connect(self.at);
        self.worker.take().unwrap().join().unwrap();
    }
}

pub(crate) fn closed_port() -> SocketAddr {
    TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
}

fn request(reader: &mut BufReader<&TcpStream>) -> Option<(String, Vec<u8>)> {
    let mut line = String::new();
    if reader.read_line(&mut line).ok()? == 0 {
        return None;
    }
    let first = line.trim().to_owned();
    let mut length = 0;
    let mut chunked = false;
    loop {
        line.clear();
        if reader.read_line(&mut line).ok()? == 0 {
            return None;
        }
        if line == "\r\n" {
            break;
        }
        let (name, value) = line.split_once(':')?;
        if name.eq_ignore_ascii_case("content-length") {
            length = value.trim().parse().ok()?;
        }
        if name.eq_ignore_ascii_case("transfer-encoding") {
            chunked = value.trim() == "chunked";
        }
    }
    let mut body = Vec::new();
    if chunked {
        loop {
            line.clear();
            reader.read_line(&mut line).ok()?;
            let size = usize::from_str_radix(line.trim().split(';').next()?, 16).ok()?;
            let start = body.len();
            body.resize(start + size, 0);
            reader.read_exact(&mut body[start..]).ok()?;
            let mut end = [0; 2];
            reader.read_exact(&mut end).ok()?;
            assert_eq!(&end, b"\r\n");
            if size == 0 {
                break;
            }
        }
    } else {
        body.resize(length, 0);
        reader.read_exact(&mut body).ok()?;
    }
    Some((first, body))
}

pub(crate) fn assert_once(server: &Server, method: &str, body: &[u8]) {
    assert_eq!(
        server.dropped(),
        [(format!("{method} /drop HTTP/1.1"), body.to_vec())]
    );
}

#[cfg(target_os = "linux")]
fn reset(stream: &TcpStream) {
    use std::os::fd::AsRawFd;
    unsafe extern "C" {
        fn setsockopt(fd: i32, level: i32, option: i32, value: *const i32, len: u32) -> i32;
    }
    let linger = [1, 0];
    assert_eq!(
        unsafe { setsockopt(stream.as_raw_fd(), 1, 13, linger.as_ptr(), 8) },
        0
    );
}

pub(crate) fn caught_fault(name: &str, check: impl FnOnce()) {
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(check)).is_err(),
        "fault escaped: {name}"
    );
    println!("caught fault: {name}");
}

#[derive(Debug)]
pub(crate) struct MissingName;

impl ureq::unversioned::resolver::Resolver for MissingName {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        _: &ureq::config::Config,
        _: ureq::unversioned::transport::NextTimeout,
    ) -> Result<ureq::unversioned::resolver::ResolvedSocketAddrs, ureq::Error> {
        assert_eq!(uri.host(), Some("nothing.invalid"));
        Err(ureq::Error::HostNotFound)
    }
}
