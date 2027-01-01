//! Run with cargo run -p exact-library-session --features sockets --example chat_server.
//! Type hold, release, drop, disconnect, repeat or quit on standard input.
#[path = "../tests/support/chat_server.rs"]
mod chat_server;

fn main() {
    let mut args = std::env::args().skip(1);
    let bind = args.next().unwrap_or_else(|| "127.0.0.1:18442".into());
    let seed = args
        .next()
        .map(|s| s.parse().expect("message count"))
        .unwrap_or(100_000);
    let server = chat_server::ChatTestServer::start(&bind, seed).expect("start test server");
    println!("CHAT_SERVER_READY {} seed={seed}", server.http_url());
    for line in std::io::stdin().lines() {
        match line.expect("command").trim() {
            "hold" => server.with_faults(|f| f.hold_posts += 1),
            "release" => server.release_held(),
            "drop" => server.with_faults(|f| f.drop_after_commit += 1),
            "offline" => server.with_faults(|f| f.drop_before_commit += 1),
            "repeat" => server.with_faults(|f| f.repeat_ws_messages = 2),
            "disconnect" => server.drop_all_ws(),
            "flap" => {
                server.with_faults(|f| f.drop_ws = 3);
                server.drop_all_ws();
            }
            "quit" => break,
            _ => eprintln!("Use hold, release, drop, offline, repeat, disconnect, flap or quit."),
        }
    }
}
