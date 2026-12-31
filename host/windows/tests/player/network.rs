//! Play real files and streams from this computer through the frame server.
use super::*;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    time::Instant,
};

const MASTER: &str = "#EXTM3U
#EXT-X-STREAM-INF:BANDWIDTH=900000,RESOLUTION=640x360
360.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=6000000,RESOLUTION=1920x1080
1080.m3u8
";
const LIMIT: Duration = Duration::from_secs(30);

fn segment(file: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    flate2::read::GzDecoder::new(file)
        .read_to_end(&mut bytes)
        .unwrap();
    bytes
}

/// The test server accepts one byte range. Ignore malformed or multipart requests.
fn range(value: &str, total: usize) -> Option<std::ops::Range<usize>> {
    let (first, last) = value.split_once('-')?;
    if first.is_empty() {
        return Some(total.saturating_sub(last.parse().ok()?)..total);
    }
    let start = first.parse::<usize>().ok()?;
    let end = if last.is_empty() {
        total
    } else {
        let last = last.parse::<usize>().ok()?;
        if last < start {
            return None;
        }
        total.min(last.saturating_add(1))
    };
    Some(start..end)
}

/// Answer one request. `/stall.m3u8` gets no answer, and `asked` hears when the player hangs up.
fn answer(mut socket: TcpStream, asked: &mpsc::Sender<String>) -> std::io::Result<()> {
    socket.set_read_timeout(Some(LIMIT))?;
    let mut lines = BufReader::new(socket.try_clone()?).lines();
    let Some(line) = lines.next() else {
        return Ok(());
    };
    let line = line?;
    let path = line.split_whitespace().nth(1).unwrap().to_owned();
    let mut bytes = None;
    for header in lines {
        let header = header?.to_ascii_lowercase();
        if header.is_empty() {
            break;
        }
        if let Some(range) = header.strip_prefix("range: bytes=") {
            bytes = Some(range.to_owned());
        }
    }
    let _ = asked.send(path.clone());
    let playlist = |height| {
        format!("#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXTINF:2,\n{height}.ts\n#EXT-X-ENDLIST\n")
            .into_bytes()
    };
    // Each clip has addresses of its own, so no cache answers for the server.
    let (slow, name) = match path.rsplit_once('/') {
        Some((clip, name)) => (clip.starts_with("/slow"), name),
        None => (false, ""),
    };
    let hls = "application/vnd.apple.mpegurl";
    let (kind, body) = match name {
        "stall.m3u8" => {
            if !matches!(socket.read(&mut [0]), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut)
            {
                let _ = asked.send("hung up".into());
            }
            return Ok(());
        }
        "master.m3u8" => (hls, MASTER.into()),
        "360.m3u8" => (hls, playlist(360)),
        "1080.m3u8" => (hls, playlist(1080)),
        "360.ts" => (
            "video/mp2t",
            segment(include_bytes!(
                "../../../../apple/tool/tests/video/360.ts.gz"
            )),
        ),
        "1080.ts" => (
            "video/mp2t",
            segment(include_bytes!(
                "../../../../apple/tool/tests/video/1080.ts.gz"
            )),
        ),
        _ => ("video/mp4", include_bytes!("lines.mp4").to_vec()),
    };
    let total = body.len();
    let requested = bytes.as_deref().and_then(|s| range(s, total));
    let part = match requested {
        Some(part) if part.is_empty() => {
            return write!(socket, "HTTP/1.1 416 Range Not Satisfiable\r\nConnection: close\r\nContent-Range: bytes */{total}\r\nContent-Length: 0\r\n\r\n");
        }
        Some(part) => {
            write!(
                socket,
                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {}-{}/{total}\r\n",
                part.start,
                part.end - 1
            )?;
            part
        }
        None => {
            socket.write_all(b"HTTP/1.1 200 OK\r\n")?;
            0..total
        }
    };
    write!(socket, "Connection: close\r\nAccept-Ranges: bytes\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n", part.len())?;
    socket.write_all(b"\r\n")?;
    if !line.starts_with("HEAD ") {
        for piece in body[part].chunks(4096) {
            socket.write_all(piece)?;
            if slow && kind == "video/mp2t" {
                // At most 1 Mbit/s.
                thread::sleep(Duration::from_millis(33));
            }
        }
    }
    Ok(())
}

/// Ends the server, so that its thread scope can end.
struct Shutdown(SocketAddr);

impl Drop for Shutdown {
    fn drop(&mut self) {
        let _ = TcpStream::connect(self.0);
    }
}

struct Bench {
    player: Playback,
    pictures: display::Pictures,
    woken: mpsc::Receiver<()>,
    asked: mpsc::Receiver<String>,
    track: AudioTrack,
    site: String,
    best: bool,
}

impl Bench {
    fn show(&mut self, path: &str) {
        self.track.source = format!("{}{path}", self.site);
    }

    fn turn(&mut self, room: (u32, u32)) -> (Option<AudioEvent>, bool) {
        let video = Video {
            cuts: None,
            room,
            target: Target::Painter,
            part: None,
            fit: 2,
            best: self.best,
        };
        let track = Some(&self.track);
        let (event, _) =
            self.player
                .update(track, Some(0.), Some(1.), Some(video), false, None, || true);
        (event, (self.pictures)(&self.track.source).is_some())
    }

    /// Play to the end or the first error. Returns whether the clip ended and showed a frame.
    fn finish(&mut self, room: (u32, u32)) -> (bool, bool) {
        let deadline = Instant::now() + LIMIT;
        let mut shown = false;
        loop {
            let (event, frame) = self.turn(room);
            shown |= frame;
            match event {
                Some(AudioEvent::Error) => return (false, shown),
                Some(AudioEvent::Ended) => return (true, shown),
                Some(_) => continue,
                None => self
                    .woken
                    .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    .unwrap(),
            }
        }
    }
}

fn bench(run: impl FnOnce(&mut Bench)) {
    bench_with(Rates::default(), run)
}

fn bench_with(rates: Rates, run: impl FnOnce(&mut Bench)) {
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = socket.local_addr().unwrap();
    let site = format!("http://{address}");
    let granted = site.clone();
    let permit = move |url: &str| url.starts_with(&granted);
    let files = MediaFiles::Online(Default::default(), Arc::new(permit));
    let (tell, asked) = mpsc::channel();
    let (wakes, woken) = mpsc::channel();
    thread::scope(|scope| {
        scope.spawn(move || {
            while let Ok((client, _)) = socket.accept() {
                if matches!(client.peek(&mut [0]), Ok(0)) {
                    break;
                }
                let tell = tell.clone();
                scope.spawn(move || {
                    let _ = answer(client, &tell);
                });
            }
        });
        let _stop = Shutdown(address);
        let wake = move || {
            let _ = wakes.send(());
        };
        let player = Playback::start(scope, 0, files, true, true, rates.clone(), wake, |_| {});
        run(&mut Bench {
            pictures: player.pictures(),
            player,
            woken,
            asked,
            track: AudioTrack {
                node: 1,
                generation: 1,
                paused: false,
                source: String::new(),
            },
            site,
            best: true,
        });
    });
}

#[test]
#[ignore = "requires an unmetered Windows PC with Direct3D 11 and the H.264 decoder"]
fn hls_starts_with_the_largest_picture_that_fits() {
    for (room, first) in [((1920, 1080), "/1080.ts"), ((640, 360), "/360.ts")] {
        bench(|bench| {
            bench.show("/master.m3u8");
            assert_eq!(bench.finish(room), (true, true));
            let segment = bench.asked.try_iter().find(|path| path.ends_with(".ts"));
            assert_eq!(segment.as_deref(), Some(first));
        });
    }
}

#[test]
#[ignore = "requires an unmetered Windows PC with Direct3D 11 and the H.264 decoder"]
fn hls_starts_at_what_the_last_clip_measured() {
    let rates = Rates::default();
    // A new player for each clip, as a feed has.
    for (clip, first) in [("/slow/", "1080.ts"), ("/next/", "360.ts")] {
        bench_with(rates.clone(), |bench| {
            bench.show(&format!("{clip}master.m3u8"));
            assert_eq!(bench.finish((1920, 1080)), (true, true));
            let segment = bench.asked.try_iter().find(|path| path.ends_with(".ts"));
            assert_eq!(segment, Some(format!("{clip}{first}")));
        });
    }
}

#[test]
#[ignore = "requires a Windows PC with Direct3D 11 and the H.264 decoder"]
fn hls_goes_no_higher_than_its_box_shows() {
    bench(|bench| {
        bench.best = false;
        bench.show("/long/master.m3u8");
        assert_eq!(bench.finish((640, 360)), (true, true));
        let segments: Vec<_> = bench
            .asked
            .try_iter()
            .filter(|p| p.ends_with(".ts"))
            .collect();
        assert!(!segments.is_empty() && segments.iter().all(|p| p == "/long/360.ts"));
    });
}

#[test]
#[ignore = "requires a Windows PC with Direct3D 11 and the H.264 decoder"]
fn a_new_source_hangs_up_on_the_old_one_and_a_refused_one_fails() {
    bench(|bench| {
        bench.show("/stall.m3u8");
        bench.turn((640, 360));
        assert_eq!(bench.asked.recv_timeout(LIMIT).unwrap(), "/stall.m3u8");
        bench.show("/film.mp4");
        assert_eq!(bench.finish((640, 360)), (true, true));
        let deadline = Instant::now() + LIMIT;
        while bench
            .asked
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .expect("the player hangs up")
            != "hung up"
        {}
        bench.track.source = "https://refused.invalid/film.mp4".into();
        assert_eq!(bench.finish((640, 360)), (false, false));
    });
}
