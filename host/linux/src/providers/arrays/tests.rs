use super::super::{tests::LIMIT, *};
use super::{Engine, STANDARD};
use crate::answer::{Mail, Mailbox};
use exact_js_ts_build::{build_with_default_tools, compile_to_ibc, BuildMode, BuildRequest};
use exact_module_schema::local;
use serde_json::json;
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::{fs, sync::mpsc, time::Instant};

const MODULE: &str = "type Strip = { rows: bytes[], mask: bytes?, name: string }
type Photo = { pixels: bytes, strips: Strip[], best: Strip? }
module:
  async invert(photo: bytes, note: string, parts: bytes[], mask: bytes?) -> Photo
  async digest(data: bytes) -> string
  async broken(data: bytes) -> bytes
  async snapshot(size: number) -> bytes
";

// The native service boundary uses JSON. Exercise the script adapter on each
// side of that boundary, including names that look like byte-array references.
#[derive(Default)]
struct Meter {
    sent: Arc<AtomicU32>,
    closed: Arc<AtomicU32>,
}

impl Service for Meter {
    fn invoke(&mut self, c: &Context, op: &str, args: &Fields) -> Result<Json, String> {
        let decode = |key: &str| STANDARD.decode(args[key].as_str().unwrap()).unwrap();
        Ok(match op {
            "invert" => {
                let mut pixels = decode("photo");
                for byte in &mut pixels {
                    *byte = !*byte;
                }
                json!({
                    "pixels": STANDARD.encode(pixels),
                    "strips": [
                        {"name": args["note"], "rows": args["parts"], "mask": args["mask"]},
                        {"name": "@1", "rows": [], "mask": null}
                    ],
                    "best": {"name": "best", "rows": [""], "mask": STANDARD.encode([9])}
                })
            }
            "digest" => {
                let bytes = decode("data");
                let hash = bytes.iter().fold(0xcbf29ce484222325u64, |hash, &byte| {
                    (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
                });
                format!("{} {hash:016x}", bytes.len()).into()
            }
            "broken" if args.contains_key("data") => {
                return Err(format!("no picture in {} bytes", decode("data").len()));
            }
            "snapshot" => STANDARD
                .encode(vec![0xa1; args["size"].as_f64().unwrap() as usize])
                .into(),
            "frames" => {
                let sizes = args["sizes"].as_str().unwrap().to_owned();
                let sender = c.sender::<Json>()?;
                let (sent, closed) = (self.sent.clone(), self.closed.clone());
                sent.store(0, SeqCst);
                sender.on_close(move || {
                    closed.fetch_add(1, SeqCst);
                });
                thread::spawn(move || {
                    for (number, size) in sizes.split(' ').enumerate() {
                        let data: Vec<_> = (0..size.parse::<usize>().unwrap())
                            .map(|i| (i * 7 + number) as u8)
                            .collect();
                        if sender.send(STANDARD.encode(data).into()).is_err() {
                            break;
                        }
                        sent.fetch_add(1, SeqCst);
                    }
                });
                Json::Null
            }
            "named" => {
                let sender = c.sender::<Json>()?;
                for n in 0..args["count"].as_f64().unwrap() as u8 {
                    sender
                        .send(json!({"name":format!("@{n}"), "data":STANDARD.encode([n,0,255])}))?;
                }
                Json::Null
            }
            "newest" => {
                let sender = c.sender::<Json>()?;
                for value in 1..=9 {
                    sender.send(STANDARD.encode([value]).into())?;
                }
                Json::Null
            }
            "packets" => {
                let sender = c.sender::<Json>()?;
                thread::spawn(move || {
                    for _ in 0..13 {
                        sender.send(STANDARD.encode([0; 100]).into()).unwrap();
                    }
                });
                Json::Null
            }
            "broken" => return Err("no camera".into()),
            "empty" => Json::Null,
            "sent" => self.sent.load(SeqCst).into(),
            "closed" => self.closed.load(SeqCst).into(),
            _ => panic!("unknown operation {op}"),
        })
    }
}

const APP: &str = r#"component App:
  resource shown = photo(1) as shape string else empty()
  resource read = values() as shape string else empty()
  resource pulled = pull(1) as shape string else empty()
  resource caught = failure() as shape string else empty()
  view:
    text "Photo"
"#;

const SCRIPT: &str = r#"
import { broken, digest, invert, snapshot } from "local/meter";
export async function photo(size: number): Promise<string> {
  const photo = new Uint8Array(size);
  for (let i = 0; i < Math.min(size, 1021); i++) photo[i] = i * 31 + (i >> 8);
  for (let done = 1021; done < size; done *= 2) photo.copyWithin(done, 0, done);
  const { pixels } = await invert({ photo, note: "", parts: [], mask: null });
  return await digest({ data: pixels });
}
export async function pull(size: number): Promise<string> {
  const held = new Uint8Array(Math.min(size, 30 << 20));
  const bytes = await snapshot({ size });
  return `${bytes.length} ${bytes[size - 1]} ${held[0]}`;
}
export async function values(): Promise<string> {
  const photo = new Uint8Array(256).map((_, i) => i);
  const parts = [new Uint8Array(), new Uint8Array([0, 255])];
  // A note that looks like the place of an array stays a note.
  const { pixels, strips, best } = await invert({ photo, note: "@0", parts, mask: new Uint8Array() });
  if (pixels.length !== 256 || pixels.some((byte, i) => byte !== 255 - i)) return "other pixels";
  return JSON.stringify([strips, best], (_, v) => v instanceof Uint8Array ? `<${v.join(" ")}>` : v);
}
export async function failure(): Promise<string> {
  try { return String((await broken({ data: new Uint8Array(3) })).length); }
  catch (e) { return (e as Error).message; }
}
"#;

fn write(root: &Path, page: &str, script: &str, module: &str) {
    for (file, text) in [
        (
            "app.json",
            r#"{"app":{"id":"test.photo","name":"Photo"},"packages":["local/meter"]}"#,
        ),
        ("app.contract", page),
        ("app.ts", script),
        ("modules/meter/module.contract", module),
        ("modules/meter/linux/lib.rs", ""),
        ("modules/meter/windows/lib.rs", ""),
    ] {
        let path = root.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

/// The app's TypeScript and its module as the build links them.
struct App {
    services: Services,
    mail: Arc<Mailbox>,
    ready: mpsc::Receiver<()>,
}

impl App {
    /// Compile the page’s TypeScript against the schema of the native service.
    fn build(root: &Path, functions: &[&str]) -> Self {
        let target = match cfg!(windows) {
            true => Target::Windows,
            false => Target::Linux,
        };
        let schema = local::load(root, "local/meter", target).unwrap();
        let package = Package {
            schema,
            open: Box::new(|| Box::<Meter>::default()),
        };
        let plan = contract::compile_path(&root.join("app.contract")).unwrap();
        let bundle = build_with_default_tools(&BuildRequest {
            app_dir: root,
            entry_file: "app.ts",
            contract_dts: &contract::typescript(&plan).unwrap(),
            expected_sources: &functions.iter().map(|f| f.to_string()).collect::<Vec<_>>(),
            dep_root: None,
            grants: Default::default(),
            mode: BuildMode::Release,
        });
        let module = compile_to_ibc(&bundle.unwrap()).unwrap();
        let grants = SessionGrants::default();
        let mut services =
            Services::start(&plan, vec![package], grants, Some(root), target).unwrap();
        services.run_script(&plan, module).unwrap();
        let mail = Arc::new(Mailbox::default());
        let (notify, ready) = mpsc::channel();
        mail.wake_with(Box::new(move || {
            let _ = notify.send(());
        }));
        Self {
            services,
            mail,
            ready,
        }
    }

    fn ask(&mut self, function: &str, args: &[Value]) -> Result<String, String> {
        let value = self.reply(function, args)?;
        Ok(value.as_str().expect("a string").to_owned())
    }

    fn reply(&mut self, function: &str, args: &[Value]) -> Result<Value, String> {
        let answer = Answer::to(1, self.mail.clone());
        self.services.call(function, args, answer);
        self.ready.recv_timeout(LIMIT * 12).unwrap();
        let [Mail::Called(_, reply)]: [Mail; 1] =
            self.mail.take(true).try_into().ok().expect("one reply")
        else {
            panic!("expected a reply of app.ts")
        };
        let reply = reply.map_err(|e| e.message)?;
        Ok(Value::from_bytes(&reply).unwrap())
    }
}

/// What the module says of the inverted photo of `size` bytes.
fn digest(size: usize) -> String {
    let start = Vec::from_iter((0..1021).map(|i: usize| !((i * 31 + (i >> 8)) as u8)));
    let hash = (0..size).fold(0xcbf29ce484222325u64, |hash, i| {
        (hash ^ u64::from(start[i % 1021])).wrapping_mul(0x100000001b3)
    });
    format!("{size} {hash:016x}")
}

#[test]
#[ignore = "hourly: runs app.ts in the script engine"]
fn app_ts_exchanges_bytes_with_a_native_provider() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, APP, SCRIPT, MODULE);
    let mut app = App::build(root, &["photo", "pull", "values", "failure"]);

    let read = r#"[[{"mask":"<>","name":"@0","rows":["<>","<0 255>"]},{"mask":null,"name":"@1","rows":[]}],{"mask":"<9>","name":"best","rows":["<>"]}]"#;
    assert_eq!(app.ask("values", &[]).unwrap(), read);
    assert_eq!(app.ask("failure", &[]).unwrap(), "no picture in 3 bytes");
    for size in [0, 1 << 20, 10 << 20] {
        let begin = Instant::now();
        let shown = app.ask("photo", &[Value::Number(size as f64)]);
        println!("{size} bytes three times: {:?}", begin.elapsed());
        assert_eq!(shown.unwrap(), digest(size));
    }
    assert_eq!(app.ask("pull", &[Value::Number(3.)]).unwrap(), "3 161 0");
    // The arguments do not fit the first call, and the reply does not fit the second.
    for (function, size) in [("photo", 40 << 20), ("pull", 40 << 20)] {
        let error = app.ask(function, &[Value::Number(f64::from(size))]);
        let error = error.unwrap_err();
        let expected =
            format!("app.ts has 64 MiB of memory, which has no room for these {size} bytes");
        assert!(error.contains(&expected), "{error}");
    }
    let error = app.ask("pull", &[Value::Number(f64::from(70 << 20))]);
    let error = error.unwrap_err();
    let expected = "answered with 70 MiB, and an array of a call can have at most 48 MiB";
    assert!(error.contains(expected), "{error}");
    assert_eq!(app.ask("photo", &[Value::Number(5.)]).unwrap(), digest(5));
}

const STREAMS: &str = "type Frame = { data: bytes, name: string }
module:
  stream frames(sizes: string): bytes lossless(2)
  stream named(count: number): Frame lossless(4)
  stream newest: bytes latest-value
  stream broken: bytes lossless(2)
  stream empty: bytes lossless(2)
  async sent() -> number
  async closed() -> number
";

const READER_PAGE: &str = r#"component App:
  resource all = read("0") as shape string else empty()
  resource part = first(1) as shape string else empty()
  resource rest = others() as shape string else empty()
  view:
    text "Frames"
"#;

const READER: &str = r#"
import { broken, closed, empty, frames, named, newest, sent } from "local/meter";
export async function read(sizes: string): Promise<string> {
  const lengths: number[] = [];
  try {
    for await (const frame of frames({ sizes })) {
      const number = lengths.length;
      for (let i = 0; i < Math.min(frame.length, 300); i++) {
        if (frame[i] !== ((i * 7 + number) & 255)) return `frame ${number} has another byte at ${i}`;
      }
      const end = frame.length - 1;
      if (end >= 0 && frame[end] !== ((end * 7 + number) & 255)) return `frame ${number} has another end`;
      lengths.push(frame.length);
    }
  } catch (e) { return `${lengths.join(" ")}: ${(e as Error).message}`; }
  return lengths.join(" ");
}
export async function first(count: number): Promise<string> {
  const before = await closed();
  let taken = 0;
  for await (const frame of frames({ sizes: "1 1 1 1 1 1 1 1" })) {
    taken += frame.length;
    if (taken === count) break;
  }
  // The provider can send as many as the line holds beside those that the loop took.
  return `${taken} ${await sent() <= count + 2} ${await closed() - before}`;
}
export async function others(): Promise<string> {
  const seen: string[] = [];
  for await (const { data, name } of named({ count: 3 })) seen.push(`${name}=${data.join(",")}`);
  let last = 0;
  for await (const [value] of newest()) last = value;
  seen.push(`${last}`);
  for await (const _ of empty()) seen.push("a value");
  try { for await (const _ of broken()) seen.push("a value"); }
  catch (e) { seen.push((e as Error).message); }
  // Two readers of one stream have a sender each.
  seen.push(...await Promise.all([read("1 2"), read("3 4")]));
  return seen.join(" ");
}
"#;

#[test]
#[ignore = "hourly: runs app.ts in the script engine"]
fn app_ts_reads_streams_of_bytes_from_a_native_provider() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, READER_PAGE, READER, STREAMS);
    let mut app = App::build(root, &["read", "first", "others"]);

    let most = 48 << 20;
    let sizes = format!("0 1 2 3 255 256 257 1000 65536 5 4 3 1048576 {most}");
    let begin = Instant::now();
    assert_eq!(app.ask("read", &[Value::str(&sizes)]).unwrap(), sizes);
    println!("13 messages and one of 48 MiB: {:?}", begin.elapsed());
    let error = app.ask("read", &[Value::str(&format!("7 {} 1", most + 1))]);
    let expected =
        "7: the module sent 50331649 bytes, and an array of a stream can have at most 48 MiB";
    assert_eq!(error.unwrap(), expected);

    assert_eq!(app.ask("first", &[Value::Number(3.)]).unwrap(), "3 true 1");
    let others = "@0=0,0,255 @1=1,0,255 @2=2,0,255 9 no camera 1 2 3 4";
    assert_eq!(app.ask("others", &[]).unwrap(), others);
}

#[test]
#[ignore = "hourly: runs app.ts in the script engine"]
fn app_ts_sums_the_bytes_in_a_stream_of_packets() {
    let page = "component App:
  resource size = received(\"birds\") as shape number else empty()
  view:
    text \"Packets\"
";
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let script = r#"import { packets } from "local/meter";
export async function received(name: string): Promise<number> {
  let total = 0;
  for await (const bytes of packets({ name })) total += bytes.length;
  return total;
}
"#;
    write(
        root,
        page,
        script,
        "module:\n  stream packets(name: string): bytes lossless(2)\n",
    );
    let mut app = App::build(root, &["received"]);
    let size = app.reply("received", &[Value::str("birds")]).unwrap();
    assert_eq!(size, Value::Number(1300.));
}
