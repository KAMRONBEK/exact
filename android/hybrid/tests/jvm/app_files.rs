//! The app file reader and its image retention, compiled alone.
use super::*;

/// Each seeded copy needs its own package so the JVM can load it alongside the real reader.
#[test]
#[ignore = "compiles the Android app file reader with kotlinc and runs AppFilesTest on the JVM"]
fn app_files_resolve_like_apple_and_refuse_each_seed() {
    let jdk = tools::Jdk::resolve(&["java"]);
    let (kotlinc, stdlib) = tools::kotlin(&jdk);
    let root = repo_root().join("android/hybrid");
    let images = root.join("app/src/main/java/exact/android/images");
    let nanos = std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos();
    let stage = TempDir(
        std::env::temp_dir().join(format!("exact-app-files-{}-{nanos}", std::process::id())),
    );
    fs::create_dir_all(&stage.0).unwrap();
    let mut compile = kotlinc();
    compile
        .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
        .arg(&stdlib);
    let sources = ["AppFiles.kt", "AppImages.kt"].map(|file| {
        let path = images.join(file);
        compile.arg(&path);
        fs::read_to_string(path).unwrap()
    });
    let seeds = [
        ("dots", r#" || it == "..""#, ""),
        ("backslash", r" || it == '\\'", ""),
        (
            "links",
            "BasicFileAttributes::class.java, LinkOption.NOFOLLOW_LINKS)",
            "BasicFileAttributes::class.java)",
        ),
        ("percent", " || it == '%'", ""),
        ("limit", " || size > limit", ""),
        ("roots", r#"File(cacheDir, "tmp")"#, "cacheDir"),
        ("cancelled", "if (!current()) return false", ""),
        ("unmount", "held.keys.retainAll { urlOf(it) in shown }", ""),
        ("misses", "        missed.clear()\n", ""),
    ];
    for (name, from, to) in seeds {
        let mut matches = 0;
        for (index, source) in sources.iter().enumerate() {
            matches += source.matches(from).count();
            let seeded = source.replacen(
                "package exact.android.images\n",
                &format!("package exact.android.images.{name}\n"),
                1,
            );
            let staged = stage.0.join(format!("{name}{index}.kt"));
            fs::write(&staged, seeded.replacen(from, to, 1)).unwrap();
            compile.arg(staged);
        }
        assert_eq!(matches, 1, "{name} seed");
    }
    let jar = stage.0.join("app-files.jar");
    run_checked(
        compile
            .arg(root.join("tests/jvm/AppFilesTest.kt"))
            .arg("-d")
            .arg(&jar),
        "kotlinc AppFiles",
    );
    let stdout = run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(std::env::join_paths([&jar, &stdlib]).unwrap())
            .arg("exact.android.images.AppFilesTest")
            .args(seeds.map(|(name, ..)| name)),
        "java AppFilesTest",
    );
    let receipt = format!("AppFilesTest passed; refused {} seeds", seeds.len());
    assert!(stdout.lines().any(|line| line == receipt), "{stdout}");
}
