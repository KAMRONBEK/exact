//! The taskbar's jump list (LLP 1133.023 D3, D17): the app manifest's
//! `shortcuts`, then the list the app last set with `setAppShortcuts`, as
//! its tasks, each a shell link running this executable with the item's
//! location as its one argument, which the next launch reads as its launch
//! location (`exact_painted::app::launch_location`). The manifest's items
//! come from the build's compatibility record, which carries them for every
//! native binary (`bake/src/compat.rs`); the app's come from
//! `@exact/quick-actions` (`packages/quick-actions/windows`) through the
//! host's desktop services.
//!
//! The calls are those of Microsoft's taskbar extensions
//! (<https://learn.microsoft.com/windows/win32/shell/taskbar-extensions>):
//! `ICustomDestinationList::BeginList`, `AddUserTasks` with an
//! `IObjectCollection` of `IShellLinkW`, each titled by its property store's
//! `PKEY_Title`, then `CommitList`. An unpackaged app may set one.
//!
//! A commit replaces every task, so the app's list is kept beside the
//! breadcrumbs, `%LOCALAPPDATA%\exact\<app id>\jump-list.json`, and the
//! first commit of the next launch sets it again after the manifest's, as
//! iOS and Android keep an app's dynamic shortcuts until it changes them.
//! A scripted drive neither reads nor writes it.
#![allow(unsafe_code)]

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Mutex;

#[cfg(windows)]
use windows::core::{Interface, HSTRING, PCWSTR};
#[cfg(windows)]
use windows::Win32::Storage::EnhancedStorage::PKEY_Title;
#[cfg(windows)]
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
#[cfg(windows)]
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
#[cfg(windows)]
use windows::Win32::System::Variant::VT_LPWSTR;
#[cfg(windows)]
use windows::Win32::UI::Shell::Common::{IObjectArray, IObjectCollection};
#[cfg(windows)]
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
#[cfg(windows)]
use windows::Win32::UI::Shell::{
    DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkW, SHStrDupW,
    ShellLink,
};

/// What the list is made of. One per process: every window of the app
/// shares its taskbar button.
#[derive(Default)]
struct Lists {
    /// The manifest's tasks, once the first frame started the list.
    manifest: Option<Vec<Task>>,
    /// The app's own: as it last set them, else as the last launch left
    /// them, read when the list starts.
    app: Option<Vec<Task>>,
    /// Where the app's list is kept.
    store: Option<PathBuf>,
    /// The worker that commits, once the list started.
    worker: Option<Sender<Commit>>,
}

/// One whole list for the worker to commit, and the app's part to keep.
#[derive(Debug, PartialEq)]
struct Commit {
    tasks: Vec<Task>,
    app: Vec<Task>,
    store: Option<PathBuf>,
}

impl Lists {
    /// Start with the manifest's `manifest` and, unless the app has set its
    /// own since the process began, those `kept` reads.
    fn start(
        &mut self,
        manifest: Vec<Task>,
        store: Option<PathBuf>,
        kept: impl FnOnce(&Path) -> Vec<Task>,
    ) -> (Receiver<Commit>, Option<Commit>) {
        if self.app.is_none() {
            self.app = Some(store.as_deref().map(kept).unwrap_or_default());
        }
        let (send, receive) = channel();
        self.manifest = Some(manifest);
        self.store = store;
        self.worker = Some(send);
        (receive, self.commit())
    }

    /// The app's list is now `tasks`: what to commit, or `None` while the
    /// list has not started, which then sets them.
    fn set_app(&mut self, tasks: Vec<Task>) -> Option<Commit> {
        self.app = Some(tasks);
        self.commit()
    }

    fn commit(&self) -> Option<Commit> {
        let manifest = self.manifest.as_ref()?;
        let app = self.app.clone().unwrap_or_default();
        Some(Commit {
            tasks: manifest.iter().chain(&app).cloned().collect(),
            app,
            store: self.store.clone(),
        })
    }

    fn send(&self, commit: Option<Commit>) {
        if let (Some(worker), Some(commit)) = (&self.worker, commit) {
            let _ = worker.send(commit);
        }
    }
}

static LISTS: Mutex<Lists> = Mutex::new(Lists {
    manifest: None,
    app: None,
    store: None,
    worker: None,
});

fn lists() -> std::sync::MutexGuard<'static, Lists> {
    LISTS.lock().unwrap_or_else(|e| e.into_inner())
}

/// The Shell call owns no window and must not delay the first present or
/// exit: the list is committed on an owned worker, which commits only the
/// newest list when several wait.
#[cfg(windows)]
pub(crate) fn start(compat: String, app_id: &str) {
    let store = store(
        std::env::var_os("LOCALAPPDATA"),
        app_id,
        exact_painted::picker::scripted(),
    );
    let (receive, first) = lists().start(tasks(&compat), store, read);
    let Some(first) = first else { return };
    start_detached(move || {
        super::window::boot_phase("jump-list-started");
        if std::env::var_os("EXACT_AGENT_WINDOW_READY").is_some()
            && std::env::var("EXACT_AGENT_INK_FAULT").as_deref() == Ok("slow-jump-list")
        {
            std::thread::sleep(std::time::Duration::from_secs(3));
        }
        apply(newest(first, &receive));
        super::window::boot_phase("jump-list-ready");
        while let Ok(next) = receive.recv() {
            apply(newest(next, &receive));
        }
    });
}

/// The app set its list (`setAppShortcuts`, `clearAppShortcuts`): only
/// items with a name and an app path, as the package checked.
pub(crate) fn set_app(items: &[serde_json::Value]) {
    let mut lists = lists();
    let commit = lists.set_app(items.iter().filter_map(task).collect());
    lists.send(commit);
}

/// The last of the commits waiting, `first` being the oldest.
fn newest(first: Commit, waiting: &Receiver<Commit>) -> Commit {
    waiting.try_iter().last().unwrap_or(first)
}

#[cfg(windows)]
fn apply(commit: Commit) {
    if let Err(error) = set(&commit.tasks) {
        eprintln!("exact-windows: the jump list's tasks: {error}");
    }
    if let Some(store) = &commit.store {
        if let Err(error) = write(store, &commit.app) {
            eprintln!("exact-windows: keeping the app's jump list tasks: {error}");
        }
    }
}

#[cfg(any(windows, test))]
fn start_detached(work: impl FnOnce() + Send + 'static) {
    if let Err(error) = std::thread::Builder::new()
        .name("jump-list".into())
        .spawn(work)
    {
        eprintln!("exact-windows: jump list worker: {error}");
    }
}

/// A task: its title, the location it opens, and the tooltip the taskbar
/// shows for it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Task {
    pub title: String,
    pub location: String,
    pub description: Option<String>,
}

/// An item with a name and an app path as a task; any other is none.
fn task(item: &serde_json::Value) -> Option<Task> {
    let title = item["name"].as_str().filter(|n| !n.is_empty())?;
    let location = item["url"]
        .as_str()
        .filter(|u| u.starts_with('/') && !u.starts_with("//"))?;
    Some(Task {
        title: title.to_owned(),
        location: location.to_owned(),
        description: (item["description"].as_str())
            .filter(|d| !d.is_empty())
            .map(str::to_owned),
    })
}

/// The manifest's items in `compat`, in order: each with a name and an app
/// path.
pub(crate) fn tasks(compat: &str) -> Vec<Task> {
    let Ok(record) = exact_painted::compat_json(compat) else {
        return Vec::new();
    };
    (record["inputs"]["shortcuts"].as_array())
        .map(|items| items.iter().filter_map(task).collect())
        .unwrap_or_default()
}

/// Where the app's list is kept: beside the breadcrumbs, under
/// `local_app_data` (`%LOCALAPPDATA%`); none for a scripted drive or an app
/// with no id.
fn store(
    local_app_data: Option<std::ffi::OsString>,
    app_id: &str,
    scripted: bool,
) -> Option<PathBuf> {
    let base = local_app_data.filter(|v| !v.is_empty())?;
    if scripted || app_id.is_empty() {
        return None;
    }
    let id: String = (app_id.chars())
        .map(|c| match c.is_ascii_alphanumeric() || "._-".contains(c) {
            true => c,
            false => '_',
        })
        .collect();
    Some(
        PathBuf::from(base)
            .join("exact")
            .join(id)
            .join("jump-list.json"),
    )
}

/// The app's list as the last launch kept it; none when there is no file
/// or it does not read.
fn read(store: &Path) -> Vec<Task> {
    let Ok(text) = std::fs::read_to_string(store) else {
        return Vec::new();
    };
    match serde_json::from_str::<serde_json::Value>(&text) {
        Ok(serde_json::Value::Array(items)) => items.iter().filter_map(task).collect(),
        _ => Vec::new(),
    }
}

fn write(store: &Path, tasks: &[Task]) -> std::io::Result<()> {
    if let Some(dir) = store.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let items: Vec<serde_json::Value> = (tasks.iter())
        .map(|t| serde_json::json!({ "name": t.title, "url": t.location, "description": t.description }))
        .collect();
    std::fs::write(store, serde_json::Value::Array(items).to_string())
}

/// One command-line argument as `CommandLineToArgvW` reads it back: quoted,
/// a quote escaped and the backslashes before one doubled
/// (<https://learn.microsoft.com/cpp/c-language/parsing-c-command-line-arguments>).
pub(crate) fn argument(text: &str) -> String {
    let mut out = String::from('"');
    let mut slashes = 0;
    for c in text.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', slashes * 2 + 1));
                out.push('"');
                slashes = 0;
                continue;
            }
            _ => {}
        }
        if c != '\\' {
            out.extend(std::iter::repeat_n('\\', slashes));
            slashes = 0;
            out.push(c);
        }
    }
    out.extend(std::iter::repeat_n('\\', slashes * 2));
    out.push('"');
    out
}

#[cfg(windows)]
fn set(tasks: &[Task]) -> windows::core::Result<()> {
    let exe = std::env::current_exe().map_err(|_| windows::core::Error::from_thread())?;
    let exe = crate::shell_path(&exe)?;
    with_list(|list| set_list(list, tasks, &exe))
}

#[cfg(windows)]
fn with_list(
    apply: impl FnOnce(&ICustomDestinationList) -> windows::core::Result<()>,
) -> windows::core::Result<()> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let result = (|| unsafe {
        let list: ICustomDestinationList =
            CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)?;
        apply(&list)
    })();
    unsafe { CoUninitialize() };
    result
}

#[cfg(windows)]
fn set_list(
    list: &ICustomDestinationList,
    tasks: &[Task],
    exe: &HSTRING,
) -> windows::core::Result<()> {
    unsafe {
        let mut slots = 0u32;
        let _removed: IObjectArray = list.BeginList(&mut slots)?;
        // AddUserTasks requires at least one item. Committing without it clears old tasks.
        if tasks.is_empty() {
            return list.CommitList();
        }
        let collection: IObjectCollection =
            CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)?;
        for task in tasks {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(exe)?;
            link.SetArguments(&HSTRING::from(argument(&task.location)))?;
            link.SetIconLocation(exe, 0)?;
            if let Some(description) = &task.description {
                link.SetDescription(&HSTRING::from(description.as_str()))?;
            }
            let store: IPropertyStore = link.cast()?;
            store.SetValue(&PKEY_Title, &title(&task.title)?)?;
            store.Commit()?;
            collection.AddObject(&link)?;
        }
        let array: IObjectArray = collection.cast()?;
        list.AddUserTasks(&array)?;
        list.CommitList()
    }
}

#[cfg(windows)]
/// A `VT_LPWSTR` value, as the shell reads a link's title (a `BSTR` from
/// `PROPVARIANT::from(&str)` is another type); its drop frees the string.
fn title(text: &str) -> windows::core::Result<PROPVARIANT> {
    let mut value = PROPVARIANT::default();
    unsafe {
        let copy = SHStrDupW(PCWSTR(HSTRING::from(text).as_ptr()))?;
        let inner = &mut *value.Anonymous.Anonymous;
        inner.vt = VT_LPWSTR;
        inner.Anonymous.pwszVal = copy;
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pending_shell_call_does_not_block_exit() {
        let (entered, entry) = std::sync::mpsc::channel();
        let (release, wait) = std::sync::mpsc::channel::<()>();
        start_detached(move || {
            entered.send(()).unwrap();
            let _ = wait.recv_timeout(std::time::Duration::from_secs(2));
        });
        entry
            .recv_timeout(std::time::Duration::from_secs(1))
            .unwrap();
        drop(release);
    }

    fn task(title: &str, location: &str) -> Task {
        Task {
            title: title.into(),
            location: location.into(),
            description: None,
        }
    }

    /// The files the shell keeps an app's committed tasks in, one per app
    /// ID, holding each link's title, arguments and tooltip in UTF-16.
    #[cfg(windows)]
    fn committed_with(text: &str) -> usize {
        let dir = std::path::PathBuf::from(std::env::var_os("APPDATA").unwrap())
            .join(r"Microsoft\Windows\Recent\CustomDestinations");
        let needle: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        (std::fs::read_dir(dir).into_iter().flatten().flatten())
            .filter_map(|entry| std::fs::read(entry.path()).ok())
            .filter(|bytes| bytes.windows(needle.len()).any(|w| w == needle))
            .count()
    }

    #[cfg(windows)]
    #[test]
    fn committed_tasks_read_back_from_the_shell() {
        let marker = format!("Exact jump list test {}", std::process::id());
        with_list(|list| {
            let exe = crate::shell_path(&std::env::current_exe().unwrap())?;
            let app = HSTRING::from(format!("Exact.JumpListTest.{}", std::process::id()));
            unsafe {
                list.SetAppID(&app)?;
                let result = (|| {
                    set_list(list, &[], &exe)?;
                    let mut item = task(&marker, "/item/1?from=jump");
                    item.description = Some(format!("{marker} tooltip"));
                    set_list(list, &[task("Add Book", "/add"), item], &exe)?;
                    assert_eq!(committed_with(&marker), 1);
                    assert_eq!(committed_with(&format!("{marker} tooltip")), 1);
                    assert_eq!(committed_with(r#""/item/1?from=jump""#), 1);
                    set_list(list, &[], &exe)?;
                    assert_eq!(
                        committed_with(&marker),
                        0,
                        "an empty commit clears the tasks"
                    );
                    Ok(())
                })();
                let _ = list.AbortList();
                result.and(list.DeleteList(&app))
            }
        })
        .unwrap();
    }

    #[test]
    fn the_manifests_items_with_an_app_path_are_the_tasks() {
        let compat = r#"{"inputs":{"shortcuts":[{"name":"Add Book","url":"/add","description":"A new book"},{"name":"Away","url":"https://example.com"},{"name":"","url":"/x"},{"name":"Far","url":"//host/x"},{"name":"Book","url":"/book/1?from=jump"}]}}"#;
        let mut add = task("Add Book", "/add");
        add.description = Some("A new book".into());
        assert_eq!(tasks(compat), [add, task("Book", "/book/1?from=jump")]);
        assert!(tasks(r#"{"inputs":{}}"#).is_empty());
    }

    #[test]
    fn the_apps_list_follows_the_manifests_and_waits_for_the_first_frame() {
        let store = PathBuf::from("kept.json");
        let manifest = vec![task("Add Book", "/add")];
        let mut lists = Lists::default();
        assert_eq!(lists.set_app(vec![task("Continue A", "/book/a")]), None);
        let (_, first) = lists.start(manifest.clone(), Some(store.clone()), |_| {
            panic!("the app set its list in this launch: the kept one is older")
        });
        assert_eq!(
            first.unwrap(),
            Commit {
                tasks: vec![task("Add Book", "/add"), task("Continue A", "/book/a")],
                app: vec![task("Continue A", "/book/a")],
                store: Some(store.clone()),
            }
        );
        let cleared = lists.set_app(Vec::new()).unwrap();
        assert_eq!((cleared.tasks, cleared.app), (manifest.clone(), vec![]));

        let mut relaunched = Lists::default();
        let (_, first) = relaunched.start(manifest, Some(store.clone()), |at| {
            assert_eq!(at, store);
            vec![task("Continue B", "/book/b")]
        });
        assert_eq!(first.unwrap().tasks.len(), 2);
    }

    #[test]
    fn the_worker_commits_only_the_newest_waiting_list() {
        let (send, receive) = channel();
        let commit = |title: &str| Commit {
            tasks: vec![task(title, "/")],
            app: vec![],
            store: None,
        };
        send.send(commit("b")).unwrap();
        send.send(commit("c")).unwrap();
        assert_eq!(newest(commit("a"), &receive), commit("c"));
        assert_eq!(newest(commit("d"), &receive), commit("d"));
    }

    #[test]
    fn the_apps_list_is_kept_per_app_and_never_for_a_drive() {
        let base = || Some(std::ffi::OsString::from("C:\\Users\\a\\AppData\\Local"));
        assert_eq!(
            store(base(), "com.exact.shelf", false),
            Some(
                PathBuf::from("C:\\Users\\a\\AppData\\Local")
                    .join(r"exact\com.exact.shelf\jump-list.json")
            )
        );
        assert!(store(base(), "a/b:c", false)
            .unwrap()
            .ends_with(r"a_b_c\jump-list.json"));
        assert_eq!(store(base(), "com.exact.shelf", true), None);
        assert_eq!(store(base(), "", false), None);
        assert_eq!(store(None, "com.exact.shelf", false), None);
    }

    #[test]
    fn the_kept_list_reads_back_and_a_damaged_one_reads_as_none() {
        let dir = std::env::temp_dir().join(format!("exact-jump-list-{}", std::process::id()));
        let path = dir.join("nested").join("jump-list.json");
        let mut item = task("Continue \"A\"", "/book/a");
        item.description = Some("Page 3".into());
        write(&path, &[item.clone(), task("B", "/book/b")]).unwrap();
        assert_eq!(read(&path), [item, task("B", "/book/b")]);
        std::fs::write(&path, "{not json").unwrap();
        assert!(read(&path).is_empty());
        assert!(read(&dir.join("missing.json")).is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_argument_reads_back_as_written() {
        assert_eq!(argument("/add"), r#""/add""#);
        assert_eq!(argument(r#"/a "b"\"#), r#""/a \"b\"\\""#);
        assert_eq!(argument(r"/a\\b"), r#""/a\\b""#);
        assert_eq!(argument(r#"/a\"b"#), r#""/a\\\"b""#);
    }
}
