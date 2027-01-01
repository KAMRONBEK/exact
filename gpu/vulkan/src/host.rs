//! The native host's offscreen target and its sealed shaders.
use super::*;

fn build_manifest(bytes: &[u8]) -> Result<Vec<BakedVulkanShader>, String> {
    match option_env!("EXACT_VULKAN_MANIFEST_SHA256") {
        Some(pin) => pinned_manifest(bytes, pin),
        None => census_manifest(bytes),
    }
}

fn decode_manifest(bytes: &[u8]) -> Result<Vec<BakedVulkanShader>, String> {
    exact_gpu_manifest::decode_vulkan_manifest(bytes).map_err(|why| {
        if why.contains("fix: ") {
            why
        } else {
            format!("{why}; fix: give the game its Vulkan shader bundle")
        }
    })
}

pub(crate) fn hex(digest: [u8; 32]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(64);
    for byte in digest {
        text.push(DIGITS[(byte >> 4) as usize] as char);
        text.push(DIGITS[(byte & 15) as usize] as char);
    }
    text
}

/// `pins` has a digest for each manifest that the build admits, with a space between them.
pub(super) fn pinned_manifest(bytes: &[u8], pins: &str) -> Result<Vec<BakedVulkanShader>, String> {
    let entries = decode_manifest(bytes)?;
    let digest = hex(exact_gpu_manifest::sha256(bytes));
    // The build supplies a constant. A single manifest needs no list parser.
    let admitted = if pins.len() == 64 {
        pins == digest
    } else {
        pins.split(' ').any(|pin| pin == digest)
    };
    if !admitted {
        return Err(
            "Vulkan manifest differs from this build's pin; fix: supply the manifest from this game's validated shader bake".into(),
        );
    }
    Ok(entries)
}

pub(crate) fn census_manifest(bytes: &[u8]) -> Result<Vec<BakedVulkanShader>, String> {
    let entries = decode_manifest(bytes)?;
    let baked = include_str!("../baked-shaders.txt");
    for entry in &entries {
        let seal = hex(entry.manifest_sha256);
        if !baked.lines().any(|known| known == seal) {
            return Err(format!(
                "Vulkan shader {seal} is outside this build's validated set; fix: build with EXACT_VULKAN_MANIFEST_SHA256 set to the digest of the manifest from the shader bake"
            ));
        }
    }
    Ok(entries)
}

#[test]
fn a_build_admits_each_manifest_that_it_names() {
    let manifest = exact_gpu_manifest::encode_vulkan_manifest(&[]).unwrap();
    let pin = hex(exact_gpu_manifest::sha256(&manifest));
    let other = hex([0xab; 32]);
    assert_eq!(other, "ab".repeat(32));
    let admits = |pins: &str| pinned_manifest(&manifest, pins).is_ok();
    assert!(admits(&pin) && admits(&format!("{other} {pin}")));
    assert!(!admits(&other) && !admits(&pin[1..]) && !admits(""));
}

pub(crate) fn name(properties: &vk::PhysicalDeviceProperties) -> String {
    properties
        .device_name_as_c_str()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

impl VulkanAdapter {
    pub fn name(&self) -> String {
        name(self.properties())
    }
}

impl<M: Mode> GraphicsQueue<M> {
    /// Attaches a view's RGBA8 render target without a window system. Its last texture
    /// remains the picture. Resizing the view replaces this extent between frames.
    pub fn offscreen_target(&mut self, id: SurfaceId, size: Size) -> Result<(), String> {
        self.surface_live()?;
        let limit = self.cx.properties.limits.max_image_dimension2_d;
        if size.width == 0 || size.height == 0 || size.width.max(size.height) > limit {
            return Err(format!(
                "invalid offscreen extent {size:?}; fix: use positive sides up to {limit} pixels"
            ));
        }
        if self.surfaces.contains_key(&id.0) {
            return Err("view has a native surface; fix: detach it first".into());
        }
        self.offscreen.insert(id.0, size);
        self.table.attach(id);
        Ok(())
    }

    /// Safe registration from bytes. The separately recorded seals cover the validator's
    /// output and all reflected fields. A configured build pin requires an exact match
    /// for the complete manifest.
    pub fn register_manifest(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.register(build_manifest(bytes)?)
    }

    /// The bundle admission the host can read before it commits to this executor.
    pub fn check_manifest(bytes: &[u8]) -> Result<(), String> {
        build_manifest(bytes).map(drop)
    }

    /// Closes the device and returns the validation log, including teardown diagnostics.
    /// An abandoned generation retains the device and cannot certify a clean teardown.
    pub fn close_with_validation_messages(self) -> Result<Vec<String>, String> {
        let log = self.cx.diagnostic_log();
        let context = Rc::downgrade(&self.cx);
        drop(self);
        if context.strong_count() != 0 {
            return Err(
                "Vulkan teardown abandoned the device; fix: check the driver and retry in a new process"
                    .into(),
            );
        }
        Ok(std::mem::take(&mut *log.lock().unwrap()))
    }

    pub fn device_type(&self) -> PhysicalDeviceType {
        self.cx.properties.device_type
    }

    pub fn name(&self) -> String {
        name(&self.cx.properties)
    }

    pub fn is_lost(&self) -> bool {
        self.loss.is_some()
    }

    /// Ends the current generation at the host's request, using the normal closure rules.
    pub fn lose_device(&mut self) {
        self.lose("the host released this Vulkan generation; fix: recover and rebuild".into());
    }

    /// A frame's present fault follows older work. Its host waits for that fault before
    /// reporting the outcome of that frame.
    pub fn awaits_present_fault(&self, id: SubmissionId) -> bool {
        self.faults
            .iter()
            .any(|(_, submission, _)| *submission == id)
    }
}
