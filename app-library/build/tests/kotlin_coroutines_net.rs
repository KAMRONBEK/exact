//! Reading a socket in `app.kt` with `kotlinx.coroutines`, which can cancel a task after the host
//! has answered it.
#![cfg(unix)]

use exact_library_abi as abi;
use exact_library_build::{
    codegen::ContractPlans, host_target, test_compiler, CrateType, Language, Package,
};
use exact_library_carrier::Library;
use exact_plan::{builder::PlanBuilder, TypeKind};
use std::{fs, path::Path};

#[allow(dead_code)]
#[path = "../../fixtures/net_rules.rs"]
mod net_rules;

const APP: &str = r#"import exact.app.*
import kotlinx.coroutines.*

class Reader {
    private fun text(message: Socket.Message?) = (message as? Socket.Message.Text)?.text ?: "none"

    suspend fun stoppedReader(): String = coroutineScope {
        val socket = Socket.connect("wss://chat.test/live").open()
        var second: Job? = null
        val first = async { text(socket.recv()).also { second?.cancel() } }
        second = launch { socket.recv() }
        val third = async { text(socket.recv()) }
        "${first.await()} ${third.await()}"
    }
}

val exactApp = exactExport(::Reader, "stoppedReader")
"#;

fn library() -> Option<Library> {
    if !test_compiler(Language::Kotlin) {
        return None;
    }
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.test.reader","name":"Reader"}}"#,
    )
    .unwrap();
    fs::write(app.join("app.kt"), APP).unwrap();
    let mut plan = PlanBuilder::new(0, 0);
    let text = plan.primitive(TypeKind::String);
    plan.source("stoppedReader", &[], text);
    let plans = ContractPlans::from_plan(plan.finish().unwrap());
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let built = Package {
        app: &app,
        root: root.parent().unwrap().parent().unwrap(),
        work: &dir.path().join("work"),
        target: &host_target(),
        crate_type: CrateType::Cdylib,
        env: &[],
        plans: Some(&plans),
    }
    .build_lang(Language::Kotlin, false)
    .unwrap();
    unsafe {
        let opened = libloading::Library::new(&built.library).unwrap();
        let entry: libloading::Symbol<
            unsafe extern "C" fn(*const abi::Platform) -> *const abi::Library,
        > = opened.get(b"exact_library_kotlin\0").unwrap();
        let library = Library::new(entry(&abi::Platform::NONE)).unwrap();
        // A process cannot unload a JVM.
        std::mem::forget(opened);
        Some(library)
    }
}

net_rules::net_rules!(optional library: stopped_reader_leaves_its_message);
