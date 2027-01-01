//! Both clients read the same file, draw in the same list and use the same loopback peer.
use base64::{engine::general_purpose::STANDARD, Engine};
use exact_app::{blocking, files, http, secrets, socket, Error};
use sha1::{Digest, Sha1};
use std::{
    cell::RefCell,
    fs,
    io::{self, BufRead, BufReader, BufWriter, Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const ADDR: &str = "127.0.0.1:18443";
const IMAGE: usize = 20_000_000;
const N: usize = 100_000;
const WIDTH: usize = 64;

exact_app::export!(Timing: prepare, exactOpen, exactWork);

#[derive(Default)]
struct Timing {
    peer: RefCell<Option<Peer>>,
}

fn log(line: &str) {
    eprintln!("{line}");
    #[cfg(target_os = "android")]
    {
        #[link(name = "log")]
        extern "C" {
            fn __android_log_write(priority: i32, tag: *const i8, line: *const i8) -> i32;
        }
        if let Ok(s) = std::ffi::CString::new(line) {
            unsafe {
                __android_log_write(4, c"ChatTiming".as_ptr().cast(), s.as_ptr().cast());
            }
        }
    }
}

fn failed(why: impl std::fmt::Display) -> Error {
    log(&format!("PHONE exact ERROR {why}"));
    Error::code("E_TIMING", why.to_string())
}

fn report(name: &str, start: Instant, count: usize) -> String {
    let ms = start.elapsed().as_secs_f64() * 1000.0;
    log(&format!("PHONE exact {name} ms={ms:.3} count={count}"));
    format!("{name} {ms:.2} ms")
}

impl Timing {
    async fn prepare(&self) -> Result<String, Error> {
        let dir = files::dirs().await?.data;
        let folder = dir.to_string_lossy().into_owned();
        let peer = blocking(move || -> io::Result<_> {
            fs::create_dir_all(&dir)?;
            let mut file = BufWriter::new(fs::File::create(dir.join("table"))?);
            for n in 1..=N {
                let text = if n == 42000 {
                    "cobalt-harbor"
                } else {
                    "Hello from the room"
                };
                writeln!(file, "{n:06} {text:<56}")?;
            }
            file.flush()?;
            // A 2500 x 2000 RGBA raster, prepared outside the timed upload.
            let mut image = fs::File::create(dir.join("picture.rgba"))?;
            for y in 0..2000 {
                image.write_all(&[y as u8, 100, 150, 255].repeat(2500))?;
            }
            Peer::start()
        })
        .await?
        .map_err(failed)?;
        self.peer.replace(Some(peer));
        Ok(folder)
    }

    async fn exact_open(&self, folder: String) -> Result<String, Error> {
        let since = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs_f64()
            * 1000.0;
        let start = Instant::now();
        blocking(move || {
            let table = fs::read(Path::new(&folder).join("table")).map_err(failed)?;
            if table.len() != N * WIDTH {
                return Err(failed("incomplete table"));
            }
            report("open", start, N);
            let mut rows = format!("exact {since}");
            for row in table.rchunks_exact(WIDTH).take(50) {
                rows.push('|');
                rows.push_str(std::str::from_utf8(row).map_err(failed)?.trim_end());
            }
            let start = Instant::now();
            let hits = table
                .chunks_exact(WIDTH)
                .filter(|r| r[7] == b'c' && &r[7..20] == b"cobalt-harbor")
                .count();
            if hits != 1 {
                return Err(failed("search mismatch"));
            }
            report("search", start, hits);
            Ok(rows)
        })
        .await?
    }

    async fn exact_work(&self) -> Result<String, Error> {
        let result = self.transfer().await;
        self.peer.take();
        Ok(result.unwrap_or_else(|e| {
            log(&format!("PHONE exact ERROR {e}"));
            e.to_string()
        }))
    }

    async fn transfer(&self) -> Result<String, Error> {
        let mut results = Vec::new();
        let start = Instant::now();
        match secrets::write("chat.bench", b"sample".to_vec()).await {
            Ok(()) => {
                if secrets::read("chat.bench").await?.as_deref() != Some(&b"sample"[..]) {
                    return Err(failed("secret mismatch"));
                }
                results.push(report("secret", start, 1));
                secrets::delete("chat.bench").await?;
            }
            Err(e) => log(&format!("PHONE exact secret ERROR {e}")),
        }
        let start = Instant::now();
        let sock = socket::connect(format!("ws://{ADDR}/live"))
            .await
            .map_err(failed)?;
        let connected = start.elapsed();
        for i in 0..10_000 {
            match sock.recv().await.map_err(failed)? {
                Some(socket::Message::Text(msg)) if msg.parse::<usize>() == Ok(i) => (),
                _ => return Err(failed(format!("bad frame {i}"))),
            }
        }
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        let connect_ms = connected.as_secs_f64() * 1000.0;
        log(&format!(
            "PHONE exact socket ms={ms:.3} count=10000 connect_ms={connect_ms:.3}"
        ));
        results.push(format!("socket {ms:.2} ms"));
        drop(sock);
        let picture = files::dirs().await?.data.join("picture.rgba");
        let start = Instant::now();
        let res = http::put(format!("http://{ADDR}/picture"))
            .body_file(picture)
            .send()
            .await?;
        if res.status != 200 || res.body != IMAGE.to_string().as_bytes() {
            return Err(failed(format!("upload reply {}", res.status)));
        }
        results.push(report("picture", start, IMAGE));
        let start = Instant::now();
        blocking(receive_direct).await?.map_err(failed)?;
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        log(&format!("PHONE rust-direct socket ms={ms:.3} count=10000"));
        results.push(format!("Direct Rust socket {ms:.2} ms"));
        Ok(results.join(" · "))
    }
}

// Measure the same Rust task without a trip through the host for each message.
fn receive_direct() -> Result<(), String> {
    let (mut sock, _) =
        tungstenite::connect(format!("ws://{ADDR}/live")).map_err(|e| e.to_string())?;
    for i in 0..10_000 {
        match sock.read().map_err(|e| e.to_string())? {
            tungstenite::Message::Text(msg) if msg.parse::<usize>() == Ok(i) => (),
            _ => return Err(format!("bad frame {i}")),
        }
    }
    Ok(())
}

struct Peer(Arc<AtomicBool>);
impl Peer {
    fn start() -> io::Result<Self> {
        let listener = TcpListener::bind(ADDR)?;
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        std::thread::spawn(move || {
            for conn in listener.incoming() {
                if flag.load(Ordering::Acquire) {
                    break;
                }
                let Ok(s) = conn else { break };
                if let Err(e) = serve(s) {
                    log(&format!("PHONE peer ERROR {e}"));
                }
            }
        });
        Ok(Self(stop))
    }
}

impl Drop for Peer {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
        let _ = TcpStream::connect(ADDR);
    }
}

fn serve(mut s: TcpStream) -> io::Result<()> {
    s.set_read_timeout(Some(Duration::from_secs(60)))?;
    s.set_write_timeout(Some(Duration::from_secs(60)))?;
    let mut input = BufReader::new(s.try_clone()?);
    let mut key = None;
    let mut size = 0;
    for line in input.by_ref().lines() {
        let line = line?;
        if line.is_empty() {
            break;
        }
        if let Some((name, v)) = line.split_once(':') {
            match name.to_ascii_lowercase().as_str() {
                "sec-websocket-key" => key = Some(v.trim().to_string()),
                "content-length" => size = v.trim().parse().unwrap_or(0),
                "expect" => write!(s, "HTTP/1.1 100 Continue\r\n\r\n")?,
                _ => (),
            }
        }
    }
    if let Some(k) = key {
        let hash = Sha1::digest(format!("{k}258EAFA5-E914-47DA-95CA-C5AB0DC85B11"));
        let accept = STANDARD.encode(hash);
        write!(s,"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n")?;
        let mut buf = BufWriter::new(s);
        for i in 0..10_000 {
            buf.write_all(&[0x81, 5])?;
            write!(buf, "{i:05}")?;
        }
        buf.write_all(&[0x88, 2, 3, 232])?;
        buf.flush()
    } else {
        let got = io::copy(&mut input.take(size), &mut io::sink())?.to_string();
        write!(
            s,
            "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{got}",
            got.len()
        )
    }
}
