//! The app's private, nonpurgeable operations folder (LLP 1283.000 D4).
#[cfg(all(
    exact_kept_mutations,
    not(any(exact_preview_clock, exact_kept_release))
))]
compile_error!("kept operations require a development or release build identity");

use core_foundation::{base::TCFType, string::CFString, url::CFURL};
use core_foundation_sys::{
    array::{CFArrayGetValueAtIndex, CFArrayRef},
    base::{CFRelease, CFTypeRef},
    bundle::{CFBundleGetIdentifier, CFBundleGetMainBundle, CFBundleGetValueForInfoDictionaryKey},
    number::kCFBooleanTrue,
    string::CFStringRef,
    url::CFURLSetResourcePropertyForKey,
};
use exact_kept_store::{Records, Store};
use std::{io, path::PathBuf, sync::Arc};

/// Install before any window opens. The storage worker resolves and opens the folder.
pub fn install(app: &Arc<exact_core_engine::ExactApp>) {
    if app.plan().has_kept_mutations() {
        app.set_kept_store(Box::new(Folder {
            app: app.plan().app_id.clone(),
            store: None,
        }));
    }
}

struct Folder {
    app: String,
    store: Option<Store>,
}

impl Folder {
    fn open(&mut self) -> io::Result<&mut Store> {
        if self.store.is_none() {
            let path = path(&self.app)?;
            let store = Store::open(&path)?;
            prepare(&path)?;
            self.store = Some(store);
        }
        Ok(self.store.as_mut().unwrap())
    }
}

impl Records for Folder {
    fn load(&mut self) -> io::Result<Vec<(String, String)>> {
        self.open()?.load()
    }
    fn save(&mut self, id: &str, text: &str) -> io::Result<()> {
        self.open()?.save(id, text)
    }
    fn remove(&mut self, id: &str) -> io::Result<()> {
        match &mut self.store {
            Some(store) => store.remove(id),
            None => Ok(()),
        }
    }
    fn random(&mut self) -> io::Result<[u8; 16]> {
        exact_kept_store::Unavailable.random()
    }
}

fn path(app: &str) -> io::Result<PathBuf> {
    // Foundation returns autoreleased search paths on this storage thread.
    unsafe {
        let pool = objc_autoreleasePoolPush();
        let result = (|| {
            let bundle = CFBundleGetMainBundle();
            let id = if bundle.is_null() {
                std::ptr::null()
            } else {
                CFBundleGetIdentifier(bundle)
            };
            if id.is_null() || app.is_empty() {
                return Err(io::Error::other("kept operations require an app identity"));
            }
            let kind = CFBundleGetValueForInfoDictionaryKey(
                bundle,
                CFString::new("CFBundlePackageType").as_concrete_TypeRef(),
            );
            if kind.is_null() || CFString::wrap_under_get_rule(kind.cast()).to_string() != "APPL" {
                return Err(io::Error::other(
                    "only the app process opens kept operations",
                ));
            }
            let paths = NSSearchPathForDirectoriesInDomains(14, 1, true);
            if paths.is_null() || core_foundation_sys::array::CFArrayGetCount(paths) == 0 {
                return Err(io::Error::other("Application Support is unavailable"));
            }
            let support = CFString::wrap_under_get_rule(CFArrayGetValueAtIndex(paths, 0).cast());
            let bundle = CFString::wrap_under_get_rule(id).to_string();
            // A shared development host gives every app a separate namespace.
            let namespace: String = app.as_bytes().iter().map(|b| format!("{b:02x}")).collect();
            Ok(PathBuf::from(support.to_string())
                .join(bundle)
                .join(if cfg!(exact_preview_clock) {
                    "Exact Development"
                } else {
                    "Exact"
                })
                .join(namespace)
                .join("operations"))
        })();
        objc_autoreleasePoolPop(pool);
        result
    }
}

fn prepare(path: &std::path::Path) -> io::Result<()> {
    let url =
        CFURL::from_path(path, true).ok_or_else(|| io::Error::other("invalid kept folder"))?;
    unsafe {
        set(&url, kCFURLIsExcludedFromBackupKey, kCFBooleanTrue.cast())?;
        let path = CFString::new(&path.to_string_lossy());
        if !exact_kept_protect(path.as_concrete_TypeRef()) {
            return Err(io::Error::other("cannot set kept operations protection"));
        }
    }
    std::fs::File::open(path)?.sync_all()
}

unsafe fn set(url: &CFURL, key: CFStringRef, value: CFTypeRef) -> io::Result<()> {
    let mut error = std::ptr::null_mut();
    let ok = CFURLSetResourcePropertyForKey(url.as_concrete_TypeRef(), key, value, &mut error);
    if !error.is_null() {
        CFRelease(error.cast());
    }
    if ok == 0 {
        return Err(io::Error::other(
            "cannot protect the kept operations folder",
        ));
    }
    Ok(())
}

#[link(name = "Foundation", kind = "framework")]
unsafe extern "C" {
    fn NSSearchPathForDirectoriesInDomains(
        directory: usize,
        domain: usize,
        expand: bool,
    ) -> CFArrayRef;
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFURLIsExcludedFromBackupKey: CFStringRef;
    fn exact_kept_protect(path: CFStringRef) -> bool;
}
#[link(name = "objc")]
unsafe extern "C" {
    fn objc_autoreleasePoolPush() -> *mut std::ffi::c_void;
    fn objc_autoreleasePoolPop(pool: *mut std::ffi::c_void);
}
