//! Minimal RFC 7540 HTTP/2 over TLS 1.3 test server, shared HTTP test helpers,
//! and interleaved loopback / TLS 1.3 / HTTP/2 benchmarks vs direct `libsoup-3.0` (B.21).

use super::soup::{create_session, open_with_options};
use super::soup_ffi::{SoupApi, SOUP_MESSAGE_DO_NOT_USE_AUTH_CACHE, SOUP_MESSAGE_NO_REDIRECT};
use exact_grants::{HttpMethod, Origin};
use exact_service_http::{
    AsyncHttpClient, HopBody, HopDest, HopError, HopEvent, HopRequest, HopTimeout,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use std::{
    collections::BTreeMap,
    ffi::CString,
    io::{Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    ptr,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc, Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

const CA_DER: &[u8] = include_bytes!("../../tests/fixtures/tls/local-ca.der");
const LEAF_DER: &[u8] = include_bytes!("../../tests/fixtures/tls/local-leaf.der");
const LEAF_KEY_DER: &[u8] = include_bytes!("../../tests/fixtures/tls/local-leaf-key.der");

pub(super) fn ca_pem_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tls/local-ca.pem")
}

pub(super) fn tls_server_config(alpn: &[&[u8]]) -> Arc<ServerConfig> {
    #[allow(deprecated)]
    let prov = Arc::new(rustls::crypto::ring::default_provider());
    let certs = vec![
        CertificateDer::from(LEAF_DER.to_vec()),
        CertificateDer::from(CA_DER.to_vec()),
    ];
    let key = PrivateKeyDer::try_from(LEAF_KEY_DER.to_vec()).unwrap();
    let mut cfg = ServerConfig::builder_with_provider(prov)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .unwrap();
    cfg.alpn_protocols = alpn.iter().map(|p| p.to_vec()).collect();
    Arc::new(cfg)
}

pub(super) struct TestServer {
    pub(super) port: u16,
    pub(super) accepted: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl TestServer {
    pub(super) fn start<F: Fn(TcpStream) + Send + Sync + 'static>(handler: F) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let (accepted, stop) = (
            Arc::new(AtomicUsize::new(0)),
            Arc::new(AtomicBool::new(false)),
        );
        let (acc_s, stop_s, h) = (accepted.clone(), stop.clone(), Arc::new(handler));
        let handle = thread::spawn(move || {
            for s in listener.incoming().flatten() {
                if stop_s.load(Ordering::Relaxed) {
                    break;
                }
                acc_s.fetch_add(1, Ordering::Relaxed);
                let _ = s.set_nodelay(true);
                let h = h.clone();
                thread::spawn(move || h(s));
            }
        });
        Self {
            port,
            accepted,
            stop,
            handle: Some(handle),
        }
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port));
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

pub(super) fn read_head(stream: &mut impl Read) -> (String, usize, Vec<u8>) {
    let (mut buf, mut tmp) = (Vec::new(), [0u8; 4096]);
    let end = loop {
        let n = stream.read(&mut tmp).unwrap_or(0);
        if n == 0 {
            return (String::new(), 0, Vec::new());
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
    };
    let rest = buf.split_off(end);
    let text = String::from_utf8_lossy(&buf);
    let cl = text
        .lines()
        .skip(1)
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.trim().parse().ok())
        .unwrap_or(0);
    (text.lines().next().unwrap_or("").to_owned(), cl, rest)
}

pub(super) fn drain_body(stream: &mut impl Read, mut buf: Vec<u8>, cl: usize) -> Option<Vec<u8>> {
    let mut tmp = [0u8; 4096];
    while buf.len() < cl {
        let n = stream.read(&mut tmp[..(cl - buf.len()).min(4096)]).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&tmp[..n]);
    }
    buf.truncate(cl);
    Some(buf)
}

pub(super) fn write_ok(w: &mut impl Write, body: &[u8]) {
    let _ = write!(
        w,
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    let _ = w.write_all(body).and_then(|()| w.flush());
}

pub(super) fn req(method: HttpMethod, scheme: &str, port: u16, path: &str) -> HopRequest {
    HopRequest {
        url: format!("{scheme}://127.0.0.1:{port}{path}"),
        origin: Origin::new(scheme, "127.0.0.1", port),
        writes: !matches!(method, HttpMethod::Get | HttpMethod::Head),
        method,
        headers: Vec::new(),
        body: HopBody::Empty,
        dest: HopDest::Stream,
        timeout: HopTimeout::Idle,
        report_progress: false,
        tag: 0,
    }
}

pub(super) fn run_with_hook(
    client: &Arc<dyn AsyncHttpClient>,
    id: u64,
    r: HopRequest,
    on_ev: impl Fn(&HopEvent) + Send + Sync + 'static,
) -> mpsc::Receiver<Result<Vec<u8>, HopError>> {
    let ((tx, rx), body, c) = (
        mpsc::channel(),
        Arc::new(Mutex::new(Vec::new())),
        client.clone(),
    );
    client.start(
        id,
        r,
        Arc::new(move |ev| {
            on_ev(&ev);
            match ev {
                HopEvent::Chunk { bytes, done } => {
                    body.lock().unwrap().extend_from_slice(&bytes);
                    if done {
                        let _ = tx.send(Ok(std::mem::take(&mut *body.lock().unwrap())));
                    } else {
                        c.read_next(id);
                    }
                }
                HopEvent::FileDone { .. } => {
                    let _ = tx.send(Ok(Vec::new()));
                }
                HopEvent::Failed(e) => {
                    let _ = tx.send(Err(e));
                }
                _ => {}
            }
        }),
    );
    rx
}

pub(super) fn run_stream(
    client: &Arc<dyn AsyncHttpClient>,
    id: u64,
    r: HopRequest,
) -> mpsc::Receiver<Result<Vec<u8>, HopError>> {
    run_with_hook(client, id, r, |_| {})
}

fn h2_write(w: &mut impl Write, ft: u8, fl: u8, sid: u32, p: &[u8]) -> std::io::Result<()> {
    let (n, sb) = (p.len(), (sid & 0x7fff_ffff).to_be_bytes());
    w.write_all(&[
        (n >> 16) as u8,
        (n >> 8) as u8,
        n as u8,
        ft,
        fl,
        sb[0],
        sb[1],
        sb[2],
        sb[3],
    ])?;
    w.write_all(p)
}

fn h2_read(r: &mut impl Read) -> std::io::Result<(u8, u8, u32, Vec<u8>)> {
    let mut h = [0u8; 9];
    r.read_exact(&mut h)?;
    let mut p = vec![0u8; ((h[0] as usize) << 16) | ((h[1] as usize) << 8) | (h[2] as usize)];
    r.read_exact(&mut p)?;
    Ok((
        h[3],
        h[4],
        u32::from_be_bytes([h[5] & 0x7f, h[6], h[7], h[8]]),
        p,
    ))
}

/// Starts a minimal RFC 7540 HTTP/2 over TLS 1.3 server.
pub(super) fn start_h2_server(batch: usize, body_len: usize) -> TestServer {
    let cfg = tls_server_config(&[b"h2"]);
    TestServer::start(move |tcp| {
        if let Ok(conn) = ServerConnection::new(cfg.clone()) {
            let _ = serve_h2_conn(StreamOwned::new(conn, tcp), batch, body_len);
        }
    })
}

fn serve_h2_conn(
    mut s: StreamOwned<ServerConnection, TcpStream>,
    batch: usize,
    body_len: usize,
) -> std::io::Result<()> {
    let mut pre = [0u8; 24];
    s.read_exact(&mut pre)?;
    if &pre != b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n" {
        return Ok(());
    }
    h2_write(&mut s, 4, 0, 0, &[0, 3, 0, 0, 0, 128])?;
    s.flush()?;
    let (mut multi, mut cwin, mut iwin) = (Vec::new(), 65_535i64, 65_535i64);
    let (mut swins, mut rem_map, blk) = (BTreeMap::new(), BTreeMap::new(), vec![b'H'; 16_384]);
    loop {
        let mut sent = false;
        for sid in rem_map.keys().copied().collect::<Vec<_>>() {
            while cwin > 0 {
                let (sw, rem) = (
                    *swins.get(&sid).unwrap_or(&iwin),
                    *rem_map.get(&sid).unwrap_or(&0),
                );
                let take = rem
                    .min(16_384)
                    .min(cwin.max(0) as usize)
                    .min(sw.max(0) as usize);
                if take == 0 {
                    break;
                }
                let done = take == rem;
                h2_write(&mut s, 0, u8::from(done), sid, &blk[..take])?;
                cwin -= take as i64;
                swins.insert(sid, sw - take as i64);
                if done {
                    rem_map.remove(&sid);
                } else {
                    rem_map.insert(sid, rem - take);
                }
                sent = true;
            }
        }
        if sent {
            s.flush()?;
        }
        let Ok((ft, fl, sid, p)) = h2_read(&mut s) else {
            return Ok(());
        };
        match ft {
            4 if fl & 1 == 0 => {
                for c in p.chunks_exact(6) {
                    if u16::from_be_bytes([c[0], c[1]]) == 4 {
                        let v = i64::from(u32::from_be_bytes([c[2], c[3], c[4], c[5]]));
                        swins.values_mut().for_each(|w| *w += v - iwin);
                        iwin = v;
                    }
                }
                h2_write(&mut s, 4, 1, 0, &[])?;
                s.flush()?;
            }
            6 if fl & 1 == 0 => {
                h2_write(&mut s, 6, 1, 0, &p)?;
                s.flush()?;
            }
            8 if p.len() == 4 => {
                let inc = i64::from(u32::from_be_bytes(p[..4].try_into().unwrap()) & 0x7fff_ffff);
                if sid == 0 {
                    cwin += inc;
                } else {
                    *swins.entry(sid).or_insert(iwin) += inc;
                }
            }
            1 if batch > 1 => {
                multi.push(sid);
                if multi.len() == batch {
                    for &st in &multi {
                        h2_write(&mut s, 1, 4, st, &[0x88])?;
                    }
                    s.flush()?;
                    for r in 0..4u8 {
                        for &st in &multi {
                            h2_write(
                                &mut s,
                                0,
                                u8::from(r == 3),
                                st,
                                format!("s{st}-r{r};").as_bytes(),
                            )?;
                        }
                        s.flush()?;
                    }
                    multi.clear();
                }
            }
            1 => {
                h2_write(&mut s, 1, 4, sid, &[0x88])?;
                swins.entry(sid).or_insert(iwin);
                rem_map.insert(sid, body_len);
            }
            7 => return Ok(()),
            _ => {}
        }
    }
}

fn serve_h1<S: Read + Write>(mut s: S, big_len: usize, blk: &[u8]) {
    loop {
        let (head, _, _) = read_head(&mut s);
        if head.is_empty() {
            break;
        }
        if head.contains("/1b") {
            write_ok(&mut s, b"x");
            continue;
        }
        if write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {big_len}\r\n\r\n").is_err() {
            break;
        }
        for _ in 0..(big_len / blk.len()) {
            if s.write_all(blk).is_err() {
                return;
            }
        }
        if s.flush().is_err() {
            break;
        }
    }
}

#[test]
#[ignore = "interleaved loopback/TLS/HTTP2 benchmark vs direct libsoup; run --release -- --ignored --nocapture"]
fn bench_linux_soup_vs_direct_loopback_tls_h2() {
    let (big, blk) = (64 * 1024 * 1024usize, Arc::new(vec![b'L'; 256 * 1024]));
    let (b1, b2, tls_cfg) = (blk.clone(), blk.clone(), tls_server_config(&[b"http/1.1"]));
    let h1_srv = TestServer::start(move |s| serve_h1(s, big, &b1));
    let tls_srv = TestServer::start(move |tcp| {
        if let Ok(c) = ServerConnection::new(tls_cfg.clone()) {
            serve_h1(StreamOwned::new(c, tcp), big, &b2);
        }
    });
    let (h2_1b, h2_64m) = (start_h2_server(1, 1), start_h2_server(1, big));
    let (api, ca) = (SoupApi::load().unwrap(), ca_pem_path());
    let ca_c = CString::new(ca.as_os_str().as_encoded_bytes()).unwrap();
    let dctx = unsafe { (api.g_main_context_new)() };
    unsafe { (api.g_main_context_push_thread_default)(dctx) };
    let dsess = unsafe { create_session(api, Some(&ca_c)).unwrap() };
    let exact: Arc<dyn AsyncHttpClient> = open_with_options(Some(&ca), 60_000).unwrap();
    let next_id = AtomicUsize::new(1);

    let direct_get = |url: &str, expect: usize| -> f64 {
        let (url_c, mut buf, t0) = (
            CString::new(url).unwrap(),
            vec![0u8; 256 * 1024],
            Instant::now(),
        );
        unsafe {
            let msg = (api.soup_message_new)(c"GET".as_ptr(), url_c.as_ptr());
            (api.soup_message_add_flags)(
                msg,
                SOUP_MESSAGE_NO_REDIRECT | SOUP_MESSAGE_DO_NOT_USE_AUTH_CACHE,
            );
            let mut err = ptr::null_mut();
            let st = (api.soup_session_send)(dsess, msg, ptr::null_mut(), &mut err);
            assert!(err.is_null() && !st.is_null());
            let mut total = 0;
            loop {
                let n = (api.g_input_stream_read)(
                    st,
                    buf.as_mut_ptr().cast(),
                    buf.len(),
                    ptr::null_mut(),
                    &mut err,
                );
                assert!(err.is_null() && n >= 0);
                if n == 0 {
                    break;
                }
                total += n as usize;
            }
            assert_eq!(total, expect);
            (api.g_object_unref)(st);
            (api.g_object_unref)(msg);
        }
        t0.elapsed().as_secs_f64() * 1e6
    };
    let exact_get = |scheme: &str, port: u16, path: &str, expect: usize| -> f64 {
        let (id, got, t0) = (
            next_id.fetch_add(1, Ordering::Relaxed) as u64,
            Arc::new(AtomicUsize::new(0)),
            Instant::now(),
        );
        let (gc, c, (tx, rx)) = (got.clone(), exact.clone(), mpsc::channel());
        exact.start(
            id,
            req(HttpMethod::Get, scheme, port, path),
            Arc::new(move |ev| match ev {
                HopEvent::Chunk { bytes, done } => {
                    gc.fetch_add(bytes.len(), Ordering::Relaxed);
                    if done {
                        let _ = tx.send(Ok(()));
                    } else {
                        c.read_next(id);
                    }
                }
                HopEvent::Failed(e) => {
                    let _ = tx.send(Err(e));
                }
                _ => {}
            }),
        );
        rx.recv_timeout(Duration::from_secs(30)).unwrap().unwrap();
        assert_eq!(got.load(Ordering::Relaxed), expect);
        t0.elapsed().as_secs_f64() * 1e6
    };

    for (label, scheme, port, path, len, rounds, acc) in [
        (
            "loopback_h1_1b",
            "http",
            h1_srv.port,
            "/1b",
            1,
            30,
            &h1_srv.accepted,
        ),
        (
            "loopback_h1_64m",
            "http",
            h1_srv.port,
            "/64m",
            big,
            5,
            &h1_srv.accepted,
        ),
        (
            "tls_h1_1b",
            "https",
            tls_srv.port,
            "/1b",
            1,
            30,
            &tls_srv.accepted,
        ),
        (
            "tls_h1_64m",
            "https",
            tls_srv.port,
            "/64m",
            big,
            5,
            &tls_srv.accepted,
        ),
        (
            "tls_h2_1b",
            "https",
            h2_1b.port,
            "/1b",
            1,
            30,
            &h2_1b.accepted,
        ),
        (
            "tls_h2_64m",
            "https",
            h2_64m.port,
            "/64m",
            big,
            5,
            &h2_64m.accepted,
        ),
    ] {
        let url = format!("{scheme}://127.0.0.1:{port}{path}");
        let _ = (direct_get(&url, len), exact_get(scheme, port, path, len));
        let before = acc.load(Ordering::Relaxed);
        let (mut ds, mut es) = (Vec::with_capacity(rounds), Vec::with_capacity(rounds));
        for i in 0..rounds {
            if i % 2 == 0 {
                ds.push(direct_get(&url, len));
                es.push(exact_get(scheme, port, path, len));
            } else {
                es.push(exact_get(scheme, port, path, len));
                ds.push(direct_get(&url, len));
            }
        }
        ds.sort_by(f64::total_cmp);
        es.sort_by(f64::total_cmp);
        let (dm, em) = (ds[ds.len() / 2], es[es.len() / 2]);
        println!("[SOUP_INTERLEAVED] {label} direct={dm:.1}us exact={em:.1}us ratio={:.2}% delta={:+.1}us new_conns={}", (em / dm) * 100.0, em - dm, acc.load(Ordering::Relaxed) - before);
    }
    unsafe {
        (api.g_object_unref)(dsess);
        (api.g_main_context_pop_thread_default)(dctx);
        (api.g_main_context_unref)(dctx);
    }
    drop(exact);
}
