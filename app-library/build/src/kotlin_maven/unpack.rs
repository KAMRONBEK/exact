//! JAR/AAR unpacking (preserving manifest, resources, assets, services, R8/ProGuard rules, and
//! JNI libraries) and SHA-256 hashing.

use super::version::validate_relative_path;
use super::{ResolvedKotlinDeps, StagedArtifact};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;

fn dir_has_any_file(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file() {
            return true;
        }
        if p.is_dir() && dir_has_any_file(&p) {
            return true;
        }
    }
    false
}

/// Android reads embedded shrinker rules directly from the selected JARs.
fn extract_services(jar: &Path, dest: &Path, jar_tool: &Path) -> Result<(), String> {
    let canon = jar.canonicalize().unwrap_or_else(|_| jar.to_path_buf());
    let list_out = Command::new(jar_tool)
        .arg("tf")
        .arg(&canon)
        .output()
        .map_err(|e| format!("list {}: {e}", jar.display()))?;
    if !list_out.status.success() {
        return Err(format!(
            "list {}: {}",
            jar.display(),
            String::from_utf8_lossy(&list_out.stderr).trim()
        ));
    }
    let listing = String::from_utf8_lossy(&list_out.stdout);
    let mut wanted: Vec<String> = Vec::new();
    for raw_line in listing.lines() {
        let entry = raw_line.trim();
        if entry.is_empty() || entry.ends_with('/') {
            continue;
        }
        if entry.starts_with("META-INF/services/") {
            validate_relative_path(entry, "JAR metadata entry")?;
            wanted.push(entry.to_owned());
        }
    }
    if wanted.is_empty() {
        return Ok(());
    }
    fs::create_dir_all(dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    let mut cmd = Command::new(jar_tool);
    cmd.current_dir(dest).arg("xf").arg(&canon).args(&wanted);
    crate::run(cmd, &format!("extract metadata from {}", jar.display()))
}

// A descriptor need not end in a newline. Separate the files even when one ends in a comment.
fn merge_services(meta: &Path, dest: &Path) -> Result<(), String> {
    use std::io::Write;
    let dir = meta.join("META-INF/services");
    if !dir.is_dir() {
        return Ok(());
    }
    let append = || -> std::io::Result<()> {
        fs::create_dir_all(dest)?;
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            if entry.file_type()?.is_file() {
                let mut out = fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(dest.join(entry.file_name()))?;
                std::io::copy(&mut fs::File::open(entry.path())?, &mut out)?;
                writeln!(out)?;
            }
        }
        Ok(())
    };
    append().map_err(|e| format!("{}: {e}", dir.display()))
}

/// Unpacks an `.aar` (preserving `classes.jar`, `libs/*.jar`, `AndroidManifest.xml`, `res/`,
/// `assets/`, `proguard.txt`, `jni/<abi>/*.so`, plus `META-INF/services`)
/// or scans a `.jar` for `META-INF/services`.
pub(crate) fn ingest_artifact(
    artifact: &Path,
    packaging: &str,
    digest: &str,
    extract_root: &Path,
    jar_tool: &Path,
    out: &mut ResolvedKotlinDeps,
) -> Result<(), String> {
    let stem = artifact
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("artifact");
    ingest_artifact_named(
        artifact,
        &format!("bundled:{stem}:0"),
        "bundled",
        stem,
        "0",
        packaging,
        digest,
        extract_root,
        jar_tool,
        out,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn ingest_artifact_named(
    artifact: &Path,
    coordinate: &str,
    group: &str,
    artifact_id: &str,
    version: &str,
    packaging: &str,
    digest: &str,
    extract_root: &Path,
    jar_tool: &Path,
    out: &mut ResolvedKotlinDeps,
) -> Result<(), String> {
    let unpacked = extract_root.join(digest);
    let stamp = unpacked.join(".extracted-v3");
    let meta_root = unpacked.join("jar-meta");
    let extract = !stamp.is_file();
    if extract {
        let _ = fs::remove_dir_all(&unpacked);
        fs::create_dir_all(&unpacked).map_err(|e| format!("{}: {e}", unpacked.display()))?;
        let canon = artifact
            .canonicalize()
            .unwrap_or_else(|_| artifact.to_path_buf());
        if packaging == "aar" {
            let mut cmd = Command::new(jar_tool);
            cmd.current_dir(&unpacked).arg("xf").arg(&canon);
            crate::run(cmd, &format!("unpack {}", artifact.display()))?;
        }
    }

    let mut staged = StagedArtifact {
        coordinate: coordinate.to_owned(),
        group: group.to_owned(),
        artifact: artifact_id.to_owned(),
        version: version.to_owned(),
        packaging: packaging.to_owned(),
        jars: Vec::new(),
        manifest: None,
        res_dir: None,
        assets_dir: None,
        services_dir: None,
        proguard_files: Vec::new(),
        jni_libs: BTreeMap::new(),
    };

    if packaging == "aar" {
        let classes_jar = unpacked.join("classes.jar");
        if classes_jar.is_file() {
            out.classpath_jars.push(classes_jar.clone());
            staged.jars.push(classes_jar);
        }
        let libs_dir = unpacked.join("libs");
        if libs_dir.is_dir() {
            for jar in crate::collect_ext(&libs_dir, "jar")? {
                out.classpath_jars.push(jar.clone());
                staged.jars.push(jar);
            }
        }
        let manifest = unpacked.join("AndroidManifest.xml");
        if manifest.is_file() && fs::metadata(&manifest).map_or(0, |m| m.len()) > 0 {
            staged.manifest = Some(manifest);
        }
        let res_dir = unpacked.join("res");
        if res_dir.is_dir() && dir_has_any_file(&res_dir) {
            staged.res_dir = Some(res_dir);
        }
        let assets_dir = unpacked.join("assets");
        if assets_dir.is_dir() && dir_has_any_file(&assets_dir) {
            staged.assets_dir = Some(assets_dir);
        }
        let pg = unpacked.join("proguard.txt");
        if pg.is_file() && fs::metadata(&pg).map_or(0, |m| m.len()) > 0 {
            staged.proguard_files.push(pg);
        }
        let jni_dir = unpacked.join("jni");
        if jni_dir.is_dir() {
            for abi_entry in fs::read_dir(&jni_dir).into_iter().flatten().flatten() {
                let abi_path = abi_entry.path();
                if !abi_path.is_dir() {
                    continue;
                }
                let Some(abi) = abi_path.file_name().and_then(|s| s.to_str()) else {
                    continue;
                };
                for so in crate::collect_ext(&abi_path, "so")? {
                    out.jni_libs
                        .entry(abi.to_owned())
                        .or_default()
                        .push(so.clone());
                    staged.jni_libs.entry(abi.to_owned()).or_default().push(so);
                }
            }
        }
    } else {
        let p = artifact.to_path_buf();
        out.classpath_jars.push(p.clone());
        staged.jars.push(p);
    }

    let services = meta_root.join("services");
    if extract {
        for (index, jar) in staged.jars.iter().enumerate() {
            let meta = meta_root.join(index.to_string());
            extract_services(jar, &meta, jar_tool)?;
            merge_services(&meta, &services)?;
        }
        fs::write(&stamp, b"ok").map_err(|e| format!("{}: {e}", stamp.display()))?;
    }
    if dir_has_any_file(&services) {
        staged.services_dir = Some(services);
    }
    out.artifacts.push(staged);
    Ok(())
}

/// FIPS 180-4 SHA-256 hex digest (zero external dependencies).
pub(crate) fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64) * 8;
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes(chunk[i * 4..i * 4 + 4].try_into().unwrap());
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, delta) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(delta);
        }
    }
    let mut hex = String::with_capacity(64);
    for word in h {
        use std::fmt::Write as _;
        let _ = write!(hex, "{word:08x}");
    }
    hex
}
