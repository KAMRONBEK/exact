/// An arm64 library whose second loadable segment has this alignment.
pub(crate) fn elf(alignment: u64) -> Vec<u8> {
    let mut bytes = vec![0; 177];
    bytes[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    bytes[16..18].copy_from_slice(&3u16.to_le_bytes());
    bytes[18..20].copy_from_slice(&183u16.to_le_bytes());
    bytes[20..24].copy_from_slice(&1u32.to_le_bytes());
    bytes[32..40].copy_from_slice(&64u64.to_le_bytes());
    bytes[52..54].copy_from_slice(&64u16.to_le_bytes());
    bytes[54..56].copy_from_slice(&56u16.to_le_bytes());
    bytes[56..58].copy_from_slice(&2u16.to_le_bytes());
    bytes[64..68].copy_from_slice(&1u32.to_le_bytes());
    bytes[96..104].copy_from_slice(&176u64.to_le_bytes());
    bytes[104..112].copy_from_slice(&176u64.to_le_bytes());
    bytes[112..120].copy_from_slice(&16384u64.to_le_bytes());
    bytes[120..124].copy_from_slice(&1u32.to_le_bytes());
    bytes[128..136].copy_from_slice(&176u64.to_le_bytes());
    bytes[136..144].copy_from_slice(&16560u64.to_le_bytes());
    bytes[152..160].copy_from_slice(&1u64.to_le_bytes());
    bytes[160..168].copy_from_slice(&1u64.to_le_bytes());
    bytes[168..176].copy_from_slice(&alignment.to_le_bytes());
    bytes
}

/// A ZIP of `stored` entries, each with its method, with signature framing when `signed`
/// and a data descriptor after the entry named `descriptor`.
pub(crate) fn zip(
    stored: &[(&str, &[u8], u16)],
    signed: bool,
    descriptor: Option<&str>,
) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut directory = Vec::new();
    let count = stored.len() as u16;
    for &(name, payload, method) in stored {
        let compressed = if method == 8 {
            let size = payload.len() as u16;
            [
                &[1][..],
                &size.to_le_bytes(),
                &(!size).to_le_bytes(),
                payload,
            ]
            .concat()
        } else {
            payload.to_vec()
        };
        let crc = payload.iter().fold(!0u32, |mut crc, &byte| {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
            }
            crc
        });
        let mut common = Vec::new();
        common.extend_from_slice(&20u16.to_le_bytes());
        let descriptor = descriptor == Some(name);
        let flags = if descriptor { 8u16 } else { 0 };
        common.extend_from_slice(&flags.to_le_bytes());
        common.extend_from_slice(&method.to_le_bytes());
        common.extend_from_slice(&[0; 4]);
        common.extend_from_slice(&(!crc).to_le_bytes());
        common.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
        common.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        common.extend_from_slice(&(name.len() as u16).to_le_bytes());
        common.extend_from_slice(&0u16.to_le_bytes());

        directory.extend_from_slice(b"PK\x01\x02\x14\0");
        directory.extend_from_slice(&common);
        directory.extend_from_slice(&[0; 10]);
        directory.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        directory.extend_from_slice(name.as_bytes());
        bytes.extend_from_slice(b"PK\x03\x04");
        bytes.extend_from_slice(&common);
        bytes.extend_from_slice(name.as_bytes());
        bytes.extend_from_slice(&compressed);
        if descriptor {
            bytes.extend_from_slice(b"PK\x07\x08");
            bytes.extend_from_slice(&[0; 12]);
        }
    }
    if signed {
        // Only the framing is synthetic. The SDK check supplies the signature verdict.
        bytes.extend_from_slice(&24u64.to_le_bytes());
        bytes.extend_from_slice(&24u64.to_le_bytes());
        bytes.extend_from_slice(b"APK Sig Block 42");
    }
    let offset = bytes.len() as u32;
    bytes.extend_from_slice(&directory);
    bytes.extend_from_slice(b"PK\x05\x06\0\0\0\0");
    bytes.extend_from_slice(&count.to_le_bytes());
    bytes.extend_from_slice(&count.to_le_bytes());
    bytes.extend_from_slice(&(directory.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&offset.to_le_bytes());
    bytes.extend_from_slice(&0u16.to_le_bytes());
    bytes
}

pub(crate) fn build_zip(entries: &[(&str, &[u8], u16)], signed: bool) -> Vec<u8> {
    let mut out = Vec::new();
    let mut records = Vec::new();
    for &(name, data, method) in entries {
        let offset = out.len() as u32;
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&[0u8; 8]);
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);

        let mut central = Vec::new();
        central.extend_from_slice(b"PK\x01\x02");
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&method.to_le_bytes());
        central.extend_from_slice(&[0u8; 8]);
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(name.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
        records.push(central);
    }
    if signed {
        let block_size = 32u64;
        out.extend_from_slice(&block_size.to_le_bytes());
        out.extend_from_slice(&[0u8; 8]);
        out.extend_from_slice(&block_size.to_le_bytes());
        out.extend_from_slice(b"APK Sig Block 42");
    }
    let cd_offset = out.len() as u32;
    let cd_start = out.len();
    for rec in &records {
        out.extend_from_slice(rec);
    }
    let cd_size = (out.len() - cd_start) as u32;
    out.extend_from_slice(b"PK\x05\x06\0\0\0\0");
    out.extend_from_slice(&(records.len() as u16).to_le_bytes());
    out.extend_from_slice(&(records.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

pub(crate) fn compile_android_plan_bytes(source: &str) -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    let entry = dir.path().join("app.contract");
    std::fs::write(&entry, source).unwrap();
    std::fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"com.exact.test","name":"Test"}}"#,
    )
    .unwrap();
    match contract::compile_path_ported_for_target(&entry, "android").unwrap() {
        contract::PortCompiled::Ordinary(plan, _) => plan.encode(),
        contract::PortCompiled::Collection(_) => panic!("expected ordinary plan"),
    }
}

pub(crate) fn minimal_plan_bytes() -> &'static [u8] {
    static PLAN: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    PLAN.get_or_init(|| {
        compile_android_plan_bytes("component App:\n  view:\n    main:\n      text(\"Hello\")\n")
    })
    .as_slice()
}
