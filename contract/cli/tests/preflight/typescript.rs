use super::*;

#[test]
fn typescript_cannot_import_a_call_that_needs_a_live_press() {
    let app = App::new();
    app.write(
        "app.contract",
        "component App\n  view\n    text \"Hello\"\n",
    );
    app.manifest(&json!({"app": {"id": "example.hello", "name": "Hello"},
        "packages": ["@exact/clipboard"], "grants": ["clipboard.read"]}));
    for source in [
        "import { readText } from '@exact/clipboard';\n",
        "export { readText } from '@exact/clipboard';\n",
        "import * as clip from '@exact/clipboard';\nexport const paste = () => clip.readText();\n",
        "import * as clip from '@exact/clipboard';\nconst { readText: read } = clip;\nexport { read };\n",
    ] {
        app.write("app.ts", source);
        let errors = app.run(PREFLIGHT, 1);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0]["code"], "contract-ts-press", "{errors:?}");
    }
}

#[test]
fn a_native_host_refuses_the_clipboard_statement_from_typescript() {
    let app = App::new();
    app.write(
        "app.contract",
        "component App\n  view\n    text \"Hello\"\n",
    );
    app.manifest(&json!({"app": {"id": "example.hello", "name": "Hello"},
        "packages": ["@exact/clipboard"], "grants": ["clipboard.write"]}));
    for source in [
        "import { writeText } from '@exact/clipboard';\n",
        "import * as clip from '@exact/clipboard';\nexport const copy = () => clip.writeText({ text: '' });\n",
    ] {
        app.write("app.ts", source);
        assert_eq!(refusal(&app, "web"), None);
        for host in ["ios", "macos", "android", "linux"] {
            let error = refusal(&app, host).expect(host);
            assert!(error.contains("contract-module-target-unsupported"), "{error}");
        }
    }
}

/// The refusal of a build for `host`.
fn refusal(app: &App, host: &str) -> Option<String> {
    let entry = app.0.join("app.contract");
    match contract::compile_path_for_build(&entry, Default::default(), Some(host)) {
        Ok(built) => built.compiled.0.err().map(|error| format!("{error:?}")),
        Err(error) => Some(format!("{error:?}")),
    }
}

#[test]
fn an_apple_host_refuses_a_recording_started_from_typescript() {
    let app = App::new();
    app.write(
        "app.contract",
        "component App\n  view\n    text \"Hello\"\n",
    );
    app.manifest(&json!({"app": {"id": "example.hello", "name": "Hello"},
        "packages": ["@exact/media"], "grants": ["media.microphone"]}));
    for source in [
        "import { startAudioRecording } from '@exact/media';\n",
        "import * as media from '@exact/media';\nexport const go = () => media.startAudioRecording();\n",
    ] {
        app.write("app.ts", source);
        for host in ["ios", "macos"] {
            let error = refusal(&app, host).expect(host);
            assert!(error.contains("contract-ts-press"), "{error}");
        }
    }
    app.write(
        "app.ts",
        "import { startAudioRecording } from '@exact/media';\n",
    );
    assert_eq!(refusal(&app, "web"), None);
}

#[test]
fn a_linux_host_refuses_a_reminder_sent_from_typescript() {
    let app = App::new();
    app.write(
        "app.contract",
        "component App\n  view\n    text \"Hello\"\n",
    );
    app.manifest(&json!({"app": {"id": "example.hello", "name": "Hello"},
        "packages": ["@exact/notifications"], "grants": ["notifications.deliver"]}));
    for source in [
        "import { scheduleLocal } from '@exact/notifications';\n",
        "import { cancelLocal } from '@exact/notifications';\n",
        "import * as n from '@exact/notifications';\nexport const go = () => n.scheduleLocal({ id: 'a', title: 'b' });\n",
    ] {
        app.write("app.ts", source);
        let error = refusal(&app, "linux").expect(source);
        assert!(error.contains("runs only from Contract"), "{error}");
    }
    app.write(
        "app.ts",
        "import { scheduleLocal } from '@exact/notifications';\n",
    );
    assert_eq!(refusal(&app, "macos"), None);
    // The refusal is about TypeScript. Contract can still send a reminder.
    app.write("app.ts", "export const count = () => 1;\n");
    app.write(
        "app.contract",
        "use scheduleLocal from \"@exact/notifications\"\ncomponent App\n  action go\n    scheduleLocal(id=\"a\", title=\"b\")\n  view\n    button \"Go\" press=go\n",
    );
    assert_eq!(refusal(&app, "linux"), None);
}
