//! Every combination of sign-in, collection, kept mutation and pictures that `exact check` takes
//! for an iPhone or a Mac also links, and a refusal names what to change.
use std::{fmt, fs, path::Path, process::Command};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Collection {
    Without,
    Local,
    /// The account's own rows, which the app syncs.
    Account,
    /// A source answers the rows.
    Served,
}
use Collection::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pictures {
    Without,
    Http,
    Cached,
}

#[derive(Clone, Copy)]
struct Cell {
    signed_in: bool,
    collection: Collection,
    kept: bool,
    pictures: Pictures,
    host: &'static str,
}

impl fmt::Display for Cell {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let signed_in = if self.signed_in {
            "sign-in"
        } else {
            "no-sign-in"
        };
        let collection = match self.collection {
            Without => "no-collection",
            Local => "local",
            Account => "account",
            Served => "served",
        };
        let kept = if self.kept { "kept" } else { "not-kept" };
        let pictures = match self.pictures {
            Pictures::Without => "no-pictures",
            Pictures::Http => "http",
            Pictures::Cached => "cached",
        };
        let host = self.host;
        write!(f, "{host}-{signed_in}-{collection}-{kept}-{pictures}")
    }
}

impl Cell {
    fn all() -> Vec<Self> {
        let mut cells = Vec::new();
        for host in ["ios", "macos"] {
            for signed_in in [false, true] {
                for collection in [Without, Local, Account, Served] {
                    for kept in [false, true] {
                        for pictures in [Pictures::Without, Pictures::Http, Pictures::Cached] {
                            cells.push(Self {
                                signed_in,
                                collection,
                                kept,
                                pictures,
                                host,
                            });
                        }
                    }
                }
            }
        }
        cells
    }

    /// What `exact check` says to change, or nothing for an app that it takes.
    fn refusal(self) -> Option<&'static str> {
        let plain = !self.kept && self.pictures == Pictures::Without;
        let mac = self.host == "macos";
        match (self.signed_in, self.collection) {
            (false, Without) | (true, Account) => None,
            (false, Account) => Some("exactAccount()"),
            (false, Served) if mac => Some("whose rows a source serves"),
            (false, Served) => Some("served collection"),
            (false, _) if self.pictures == Pictures::Cached => Some("pictureCache"),
            (false, _) if mac || plain => None,
            (false, _) if self.pictures == Pictures::Http => Some("images"),
            (false, _) => Some("HTTP requests"),
            (true, Without) if mac && plain => Some("exactAccount"),
            (true, Served) if mac && plain => Some("whose rows a source serves"),
            (true, Served) if plain => Some("served collection"),
            (true, _) => Some("partition account keep-sealed"),
        }
    }

    fn write(self, app: &Path) {
        let bearer = if self.signed_in {
            "  header \"Authorization\" \"Bearer {secret:auth.access_token}\"\n"
        } else {
            ""
        };
        let pictures = self.pictures != Pictures::Without;
        let collection = match self.collection {
            Without => "",
            Local => "collection notes: Note key id origin:\n  order (id)\n",
            Account => "collection notes: Note key id origin:\n  order (id)\n  partition account keep-sealed\n",
            Served => "source served() -> Note[]:\n  url \"https://notes.example/notes\"\ncollection notes: Note key id from served():\n  order (id)\n  title from \"/title\"\n",
        };
        let mut types = String::from("type Note = { id: string, title: string }\n");
        let mut root = String::from("component App:\n");
        let mut view = String::from("  view:\n    column:\n      text \"Ready\"\n");
        if self.signed_in {
            types.push_str(
                "type Account = { state: string, subject: string, error: string }\n\
                 type Outcome = { ok: bool, code: string, message: string, retryable: bool }\n",
            );
            root.push_str(
                "  resource account = exactAccount() as shape Account\n  \
                   mutation entered as shape Outcome\n  \
                   mutation left as shape Outcome\n  \
                   action signIn:\n    send entered = exactSignIn()\n  \
                   action signOut:\n    send left = exactSignOut()\n",
            );
            view.push_str(
                "      button \"Sign in\" press=signIn\n      button \"Sign out\" press=signOut\n",
            );
        }
        if self.kept {
            types.push_str(&format!(
                "source order() -> string:\n  url \"https://notes.example/orders/{{operation}}\"\n  method \"POST\"\n{bearer}"
            ));
            let owner = if self.signed_in {
                " for account.subject"
            } else {
                ""
            };
            root.push_str(&format!(
                "  mutation bought as shape string\n    keep 5m{owner}\n  action buy:\n    send bought = order()\n"
            ));
            view.push_str("      button \"Buy\" press=buy\n      text bought ?? \"Not bought\"\n");
        }
        if pictures {
            let (parameter, header, with) = if self.signed_in {
                ("", bearer, "")
            } else {
                root.push_str("  state userId = \"one\"\n  state token = \"example\"\n");
                let header = "  header \"Authorization\" \"Bearer {token}\"\n";
                ("token: string", header, " with token")
            };
            types.push_str(&format!(
                "source thumb({parameter}) -> Image:\n  url \"https://notes.example/thumb\"\n{header}"
            ));
            root.push_str(&format!("  resource photo = thumb(){with}\n"));
            view.push_str("      image photo.src alt=\"Thumb\" width=40 height=40\n");
        }
        if self.collection != Without {
            view.push_str(
                "      list virtualized=true height=200 estimated-item-height=48:\n        \
                 for note in notes:\n          row height=48:\n            text note.title\n",
            );
        }
        let mut manifest = serde_json::json!({"app": {"id": "org.example.cells", "name": "Cells"}});
        if self.signed_in {
            manifest["auth"] = serde_json::json!({
                "kind": "oauth2-pkce",
                "issuer": "https://notes.example",
                "authorizationEndpoint": "https://notes.example/authorize",
                "tokenEndpoint": "https://notes.example/token",
                "clientId": "cells",
                "scopes": ["openid"],
                "callback": "org.example.cells:/oauth",
                "secret": "auth.access_token"
            });
        }
        if self.pictures == Pictures::Cached {
            let mut cache = serde_json::json!({"sources": ["thumb"]});
            if !self.signed_in {
                cache["account"] = "userId".into();
            }
            manifest["host"][self.host]["pictureCache"] = cache;
        }
        fs::create_dir_all(app).unwrap();
        fs::write(
            app.join("app.contract"),
            format!("{types}{collection}{root}{view}"),
        )
        .unwrap();
        fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    }
}

/// Whether the command succeeded, and everything it printed.
fn output(command: &mut Command) -> (bool, String) {
    let out = command
        .output()
        .unwrap_or_else(|error| panic!("{command:?}: {error}"));
    let text = [out.stdout, out.stderr].concat();
    (
        out.status.success(),
        String::from_utf8_lossy(&text).into_owned(),
    )
}

#[test]
fn the_check_takes_each_apple_cell_or_names_what_to_change() {
    let stage = tempfile::tempdir().unwrap();
    let cells = Cell::all();
    let wrong: Vec<String> = std::thread::scope(|scope| {
        let workers: Vec<_> = cells
            .chunks(cells.len().div_ceil(4))
            .map(|cells| {
                let stage = stage.path();
                scope.spawn(move || {
                    let mut wrong = Vec::new();
                    for cell in cells {
                        let app = stage.join(cell.to_string());
                        cell.write(&app);
                        let mut check = Command::new(env!("CARGO_BIN_EXE_exact"));
                        let (taken, text) =
                            output(check.args(["check", cell.host]).current_dir(&app));
                        let expected = match cell.refusal() {
                            None => taken,
                            Some(words) => !taken && text.contains(words),
                        };
                        if !expected {
                            wrong.push(format!("{cell}: {:?}\n{text}", cell.refusal()));
                        }
                    }
                    wrong
                })
            })
            .collect();
        let workers = workers.into_iter();
        workers.flat_map(|w| w.join().unwrap()).collect()
    });
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Cargo for the Rust archives of a cell. Which symbols a cell links does not depend on
/// optimization, and without it an archive compiles several times faster. `drop` is an archive
/// feature to leave out.
#[cfg(target_os = "macos")]
fn unoptimized_cargo(dir: &Path, drop: &str) {
    use std::os::unix::fs::PermissionsExt;
    let root = exact_apple_tool::root();
    let recipe = fs::read_to_string(root.join("toolchain/device/release.toml")).unwrap();
    let recipe: toml::Table = recipe.parse().unwrap();
    let packages = recipe["profile"]["release"]["package"].as_table().unwrap();
    let mut settings = vec!["lto=\"off\"".into(), "codegen-units=16".into()];
    settings.push("opt-level=0".into());
    settings.extend(
        packages
            .iter()
            .filter(|(_, profile)| profile.get("opt-level").is_some())
            .map(|(name, _)| format!("package.{name}.opt-level=0")),
    );
    let settings: String = settings
        .iter()
        .map(|setting| format!(" --config 'profile.release.{setting}'"))
        .collect();
    fs::create_dir(dir).unwrap();
    let cargo = dir.join("cargo");
    let real = std::env::var("CARGO").unwrap();
    let script = format!(
        r#"#!/bin/sh
[ "$1" = rustc ] || exec '{real}' "$@"
n=$#
while [ "$n" -gt 0 ]; do
  [ "$1" = '{drop}' ] && set -- "$@" "" || set -- "$@" "$1"
  shift
  n=$((n - 1))
done
exec '{real}' "$@"{settings}
"#
    );
    fs::write(&cargo, script).unwrap();
    fs::set_permissions(cargo, fs::Permissions::from_mode(0o755)).unwrap();
}

/// Links `cell` as `exact` does. In a source clone, `exact build ios` stamps an app without a
/// link of its own onto a prebuilt host, so the developer tool builds each Simulator app.
#[cfg(target_os = "macos")]
fn link(cell: Cell, stage: &Path, cargo: &Path) -> (bool, String) {
    let app = stage.join(format!("link-{cell}/apple-cells"));
    cell.write(&app);
    let exact = Path::new(env!("CARGO_BIN_EXE_exact"));
    // Kept between runs, so that a later run compiles only what changed.
    let target = exact_apple_tool::root().join("target/apple-cells");
    let mut command = if cell.host == "ios" {
        let mut tool = Command::new(exact.with_file_name("exact-apple-tool"));
        tool.args(["build", "simulator", "development", "--app"]);
        tool.arg(app.join("app.contract"));
        tool
    } else {
        let mut build = Command::new(exact);
        build.args(["build", "macos", "--out"]).arg(&target);
        build
    };
    let path = std::env::var("PATH").unwrap();
    command
        .current_dir(&app)
        .env("EXACT_HOURLY_PRIVATE_TARGET", target.join("rust"))
        .env("PATH", format!("{}:{path}", cargo.display()));
    let started = std::time::Instant::now();
    let linked = output(&mut command);
    let seconds = started.elapsed().as_secs();
    println!("{cell}: linked {} in {seconds} s", linked.0);
    if !linked.0 {
        println!("{}", linked.1);
    }
    linked
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "links every cell for the iOS Simulator and the Mac"]
fn each_apple_cell_that_the_check_takes_links() {
    let stage = tempfile::tempdir().unwrap();
    let stage = stage.path();
    let cargo = stage.join("cargo");
    unoptimized_cargo(&cargo, "nothing");
    let cells = Cell::all();
    let failed: Vec<String> = std::thread::scope(|scope| {
        let hosts = ["ios", "macos"].map(|host| {
            let (cells, cargo) = (&cells, &cargo);
            scope.spawn(move || {
                let taken = cells
                    .iter()
                    .filter(|cell| cell.host == host && cell.refusal().is_none());
                let mut failed = Vec::new();
                for cell in taken {
                    if !link(*cell, stage, cargo).0 {
                        failed.push(cell.to_string());
                    }
                }
                failed
            })
        });
        let hosts = hosts.into_iter();
        hosts.flat_map(|h| h.join().unwrap()).collect()
    });
    assert!(failed.is_empty(), "{failed:?}");

    // The seed: an archive without the entries that the Mac's HTTP carrier calls.
    let seeded = stage.join("seeded-cargo");
    unoptimized_cargo(&seeded, "requests");
    let cell = Cell {
        signed_in: false,
        collection: Local,
        kept: false,
        pictures: Pictures::Http,
        host: "macos",
    };
    fs::remove_dir_all(stage.join(format!("link-{cell}"))).unwrap();
    let (linked, text) = link(cell, stage, &seeded);
    assert!(!linked, "{text}");
    for entry in ["poll", "deliver", "open_kept", "take_kept"] {
        assert!(text.contains(&format!("_exact_carrier_{entry}")), "{text}");
    }
}
