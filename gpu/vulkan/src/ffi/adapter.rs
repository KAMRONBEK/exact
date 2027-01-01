use super::*;
use crate::profile::{Features, Path, Profile};
use exact_gpu_device::{
    AtlasDesc, AtlasFallback, Capabilities, Capability, Format, Size, TextureDesc, TextureUsage,
};

impl VulkanAdapter {
    /// Whether a native texture heap can use nonuniform indexing.
    pub fn supports_texture_heap(&self) -> bool {
        self.adapter.sampled_indexing
    }

    /// Whether compute shaders may write R8Unorm and Rg16Float images.
    /// Image creation still checks the actual format and usage combination.
    pub fn supports_extended_storage_formats(&self) -> bool {
        self.adapter.extended_storage
    }

    /// Plan storage bindings before recording a frame. Recheck after recovery.
    pub fn storage_limits(&self) -> crate::StorageLimits {
        crate::StorageLimits::new(
            &self.adapter.properties.limits,
            self.adapter.max_buffer_size,
        )
    }

    /// Select compatible compute kernels before shader registration.
    pub fn atomic_capabilities(&self) -> crate::AtomicCapabilities {
        self.adapter.visibility.into()
    }

    /// Whether compute can use atomic operations on R32Uint storage textures.
    /// Sparse residency depends on the format and usages as well.
    pub fn supports_image_atomic32(&self) -> bool {
        self.adapter.image_atomic32
    }

    /// Query geometry for the selected format and usage before device creation.
    pub fn atlas_tile_size(
        &self,
        format: Format,
        usage: TextureUsage,
    ) -> std::result::Result<Size, AtlasFallback> {
        atlas_geometry(
            &self.instance,
            self.adapter.physical,
            self.adapter.sparse_images,
            format,
            usage,
        )
    }

    /// Sparse Depth32Float tile geometry, in pixels, before allocating an image.
    /// The extent, page budget, opaque mip tail or metadata can still require
    /// dense storage. The result of create_depth_atlas is authoritative.
    pub fn depth_atlas_tile_size(&self) -> Option<exact_gpu_device::Size> {
        self.adapter.sparse_depth
    }

    pub fn visibility_reduction(&self) -> crate::VisibilityReduction {
        self.adapter.visibility
    }

    /// Request half arithmetic when the selected adapter supports it.
    pub fn with_half_precision(mut self) -> Self {
        if self.adapter.profile.shader_f16 {
            self.requested = self.requested | Capabilities::SHADER_F16;
        }
        self
    }

    /// The capabilities this selected physical device supports.
    pub fn supported_capabilities(&self) -> Capabilities {
        self.adapter.profile.supported_capabilities()
    }
}

impl Context {
    pub(crate) fn atlas_tile_size(
        &self,
        format: Format,
        usage: TextureUsage,
    ) -> std::result::Result<Size, AtlasFallback> {
        atlas_geometry(
            &self.instance,
            self.physical,
            self.sparse_images,
            format,
            usage,
        )
    }
}

fn atlas_geometry(
    instance: &Instance,
    physical: vk::PhysicalDevice,
    enabled: bool,
    format: Format,
    usage: TextureUsage,
) -> std::result::Result<Size, AtlasFallback> {
    if !AtlasDesc::supports(format, usage) {
        return Err(AtlasFallback::UnsupportedFormat);
    }
    if !enabled {
        return Err(AtlasFallback::UnsupportedDevice);
    }
    let desc = TextureDesc {
        format,
        usage,
        ..exact_gpu_device::atlas_texture(Size {
            width: 1,
            height: 1,
        })
    };
    // SAFETY: The physical device belongs to this instance. The query uses
    // the same image type, sample count, tiling and usage as creation.
    let formats = unsafe {
        instance
            .raw
            .get_physical_device_sparse_image_format_properties(
                physical,
                crate::convert::format(format),
                vk::ImageType::TYPE_2D,
                vk::SampleCountFlags::TYPE_1,
                crate::convert::texture_usage(&desc, instance.platform.is_some()),
                vk::ImageTiling::OPTIMAL,
            )
    };
    if formats.is_empty() {
        return Err(AtlasFallback::UnsupportedFormat);
    }
    let aspect = crate::sparse::aspect(format);
    crate::sparse::tile_size(&formats, aspect).ok_or(AtlasFallback::UnsupportedLayout)
}

pub(super) struct Adapter {
    pub physical: vk::PhysicalDevice,
    pub family: u32,
    pub present_fences: bool,
    /// Whether the driver orders the work of all devices by the priorities of their queues.
    pub priorities: bool,
    /// Whether the queue that is opened lets the work of other devices go first.
    pub yields: bool,
    #[cfg(all(test, feature = "surface-tests"))]
    pub fixed_fifo: bool,
    pub properties: vk::PhysicalDeviceProperties,
    pub driver_id: Option<vk::DriverId>,
    pub profile: Profile,
    pub rate_2x2: bool,
    pub visibility: crate::VisibilityReduction,
    pub sampled_indexing: bool,
    pub image_atomic32: bool,
    pub sparse_images: bool,
    pub sparse_requirements: bool,
    pub sparse_buffer: bool,
    pub sparse_depth: Option<exact_gpu_device::Size>,
    pub extended_storage: bool,
    pub max_buffer_size: u64,
    #[cfg(all(test, feature = "corpus"))]
    pub driver: vk::PhysicalDeviceDriverProperties<'static>,
    /// The core features and `robustImageAccess2` as reported, which a probe that matches the
    /// reference's device enables from.
    #[cfg(test)]
    reported: (vk::PhysicalDeviceFeatures, vk::Bool32),
}

impl Instance {
    pub(super) fn physical_devices(&self) -> std::result::Result<Vec<vk::PhysicalDevice>, String> {
        // SAFETY: The instance is live during adapter enumeration.
        unsafe { self.raw.enumerate_physical_devices() }
            .map_err(|e| format!("enumerate Vulkan adapters: {e:?}"))
    }
}

/// Whether the driver's identity may join a query of properties: the version that loader and
/// device share defines it, or the device lists its extension. A loader of Android 10 drops
/// what is chained behind a structure it does not know, so the limits there would read zero.
pub(crate) fn names_driver(api: u32, listed: bool) -> bool {
    api >= vk::API_VERSION_1_2 || listed
}

impl Instance {
    /// What the driver says of an adapter that this instance listed.
    pub(super) fn adapter_properties(
        &self,
        physical: vk::PhysicalDevice,
    ) -> vk::PhysicalDeviceProperties {
        // SAFETY: The adapter belongs to this live instance.
        unsafe { self.raw.get_physical_device_properties(physical) }
    }
}

impl Adapter {
    /// Ranks only the adapters that grant every requested capability, so a preferred adapter
    /// lacking one does not hide another that has it.
    pub fn select<M: crate::Mode>(
        instance: &Instance,
        timeline: bool,
        requested: Capabilities,
    ) -> std::result::Result<Self, String> {
        let candidates = instance.physical_devices()?.into_iter().map(|physical| {
            let kind = instance.adapter_properties(physical).device_type;
            let probed = Self::probe::<M>(instance, physical, timeline);
            (
                kind,
                probed.and_then(|a| a.profile.grant(requested).map(|()| a)),
            )
        });
        choose(candidates.collect())
    }

    pub(super) fn probe<M: crate::Mode>(
        instance: &Instance,
        physical: vk::PhysicalDevice,
        timeline: bool,
    ) -> std::result::Result<Self, String> {
        let driver = &instance.raw;
        // SAFETY: The adapter belongs to this instance. All queried structures are owned locally.
        unsafe {
            let properties = driver.get_physical_device_properties(physical);
            let api = properties.api_version.min(instance.api);
            if api < vk::API_VERSION_1_1 {
                return Err("adapter API below Vulkan 1.1".into());
            }
            let queue_families = driver.get_physical_device_queue_family_properties(physical);
            let (family, timestamp_valid_bits) = queue_families
                .iter()
                .enumerate()
                .find(|(_, q)| {
                    q.queue_count > 0
                        && q.queue_flags
                            .contains(vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE)
                })
                .map(|(i, q)| (i as u32, q.timestamp_valid_bits))
                .ok_or("no graphics+compute queue")?;
            let extensions = driver
                .enumerate_device_extension_properties(physical)
                .map_err(|e| format!("enumerate Vulkan device extensions: {e:?}"))?;
            let has = |name: &CStr| {
                #[cfg(test)]
                if !crate::profile_tests::extension(name) {
                    return false;
                }
                extensions
                    .iter()
                    .any(|e| CStr::from_ptr(e.extension_name.as_ptr()) == name)
            };
            if instance.platform.is_some() && !has(khr::swapchain::NAME) {
                return Err(
                    "Vulkan swapchain unavailable; fix: open an adapter with presentation support"
                        .into(),
                );
            }
            let mut maintenance1 = vk::PhysicalDeviceSwapchainMaintenance1FeaturesEXT::default();
            let mut sparse_requirements = vk::PhysicalDeviceMaintenance4Features::default();
            let mut features = Features::default();
            let mut query = vk::PhysicalDeviceFeatures2::default();
            let maintenance4_available = api >= vk::API_VERSION_1_3 || has(khr::maintenance4::NAME);
            if maintenance4_available {
                query = query.push_next(&mut sparse_requirements);
            }
            let mut rate = vk::PhysicalDeviceFragmentShadingRateFeaturesKHR::default();
            if api >= vk::API_VERSION_1_2 && has(khr::fragment_shading_rate::NAME) {
                query = query.push_next(&mut rate);
            }
            let mut image_atomic64 = vk::PhysicalDeviceShaderImageAtomicInt64FeaturesEXT::default();
            if has(ext::shader_image_atomic_int64::NAME) {
                query = query.push_next(&mut image_atomic64);
            }
            let mut atomic64 = vk::PhysicalDeviceShaderAtomicInt64Features::default();
            if api >= vk::API_VERSION_1_2 || has(khr::shader_atomic_int64::NAME) {
                query = query.push_next(&mut atomic64);
            }
            let mut indexing = vk::PhysicalDeviceDescriptorIndexingFeatures::default();
            if api >= vk::API_VERSION_1_2 || has(ext::descriptor_indexing::NAME) {
                query = query.push_next(&mut indexing);
            }
            if api >= vk::API_VERSION_1_3 || has(khr::dynamic_rendering::NAME) {
                query = query.push_next(&mut features.rendering);
            }
            if api >= vk::API_VERSION_1_3 || has(khr::synchronization2::NAME) {
                query = query.push_next(&mut features.sync);
            }
            if api >= vk::API_VERSION_1_2 || has(khr::timeline_semaphore::NAME) {
                query = query.push_next(&mut features.timeline);
            }
            if has(ext::extended_dynamic_state::NAME) {
                query = query.push_next(&mut features.vertices);
            }
            if has(khr::maintenance5::NAME) {
                query = query.push_next(&mut features.maintenance);
            }
            if has(ext::robustness2::NAME) {
                query = query.push_next(&mut features.robustness);
            }
            if api >= vk::API_VERSION_1_2 || has(khr::shader_float16_int8::NAME) {
                query = query.push_next(&mut features.float16_int8);
            }
            // 16-bit storage is core in Vulkan 1.1, our minimum.
            query = query.push_next(&mut features.storage16);
            if instance.maintenance && has(ext::swapchain_maintenance1::NAME) {
                query = query.push_next(&mut maintenance1);
            }
            driver.get_physical_device_features2(physical, &mut query);
            features.core = query.features;
            features.timestamp_valid_bits = timestamp_valid_bits;
            features.has_lazily_allocated_heap =
                transient::has_lazily_allocated_memory(driver, physical);
            #[cfg(test)]
            let properties = crate::model::adapter(properties, &mut features.core);
            let mut maintenance3 = vk::PhysicalDeviceMaintenance3Properties::default();
            let mut maintenance4 = vk::PhysicalDeviceMaintenance4Properties::default();
            let mut about = vk::PhysicalDeviceDriverProperties::default();
            let mut subgroups = vk::PhysicalDeviceSubgroupProperties::default();
            let mut chain = vk::PhysicalDeviceProperties2::default()
                .push_next(&mut maintenance3)
                .push_next(&mut subgroups);
            if api >= vk::API_VERSION_1_3 {
                chain = chain.push_next(&mut maintenance4);
            }
            // Use the real adapter's extensions even in a restricted test.
            let listed = extensions
                .iter()
                .any(|e| CStr::from_ptr(e.extension_name.as_ptr()) == khr::driver_properties::NAME);
            if names_driver(api, listed) {
                chain = chain.push_next(&mut about);
            }
            driver.get_physical_device_properties2(physical, &mut chain);
            // PowerVR's driver opens 64 MB of protected memory at a process's first dynamic rendering,
            // and none for a render pass object (seen on a Pixel 10 Pro XL, driver 6794074).
            if about.driver_id == vk::DriverId::IMAGINATION_PROPRIETARY {
                features.rendering.dynamic_rendering = vk::FALSE;
            }
            let mut profile =
                Profile::select::<M>(api, &features, has, &properties.limits, instance.platform)?;
            // Android 10 disables timestamps through a window that a retired
            // swapchain no longer owns. Keep frame pacing without timestamps (LLP 1187.001 B5).
            #[cfg(target_os = "android")]
            if profile.display_timing && super::pacing::android_get_device_api_level() < 30 {
                profile.display_timing = false;
            }
            #[cfg(test)]
            crate::profile_tests::restrict(&mut profile);
            // PowerVR's driver keeps a thread for timeline semaphores, which works in every frame.
            if !timeline || cfg!(target_os = "android") {
                profile.completion = Path::Legacy;
            }
            profile.compute_subgroups = compute_subgroups(&subgroups);
            let max_buffer_size = if api >= vk::API_VERSION_1_3 {
                maintenance4.max_buffer_size
            } else {
                maintenance3.max_memory_allocation_size
            };
            // Some headless implementations advertise maintenance but return no compatible
            // mode, including FIFO itself. Select core WSI on that adapter before opening
            // its device. A display surface is supplied by the host after device creation.
            let mut present_fences = maintenance1.swapchain_maintenance1 != 0;
            #[cfg(all(test, feature = "surface-tests"))]
            let mut fixed_fifo = false;
            if present_fences && instance.platform == Some(SurfacePlatform::Headless) {
                let headless = ext::headless_surface::Instance::new(&instance._entry, driver);
                let surface = headless
                    .create_headless_surface(&vk::HeadlessSurfaceCreateInfoEXT::default(), None)
                    .map_err(|e| format!("probe headless maintenance: {e:?}"))?;
                let query = khr::get_surface_capabilities2::Instance::new(&instance._entry, driver);
                let mut mode =
                    vk::SurfacePresentModeEXT::default().present_mode(vk::PresentModeKHR::FIFO);
                let input = vk::PhysicalDeviceSurfaceInfo2KHR::default()
                    .surface(surface)
                    .push_next(&mut mode);
                let mut count = vk::SurfacePresentModeCompatibilityEXT::default();
                let mut caps = vk::SurfaceCapabilities2KHR::default().push_next(&mut count);
                let available =
                    query.get_physical_device_surface_capabilities2(physical, &input, &mut caps);
                khr::surface::Instance::new(&instance._entry, driver)
                    .destroy_surface(surface, None);
                available.map_err(|e| format!("query headless maintenance: {e:?}"))?;
                present_fences = count.present_mode_count != 0;
                #[cfg(all(test, feature = "surface-tests"))]
                if instance.fixed_fifo && !present_fences {
                    fixed_fifo = true;
                    present_fences = true;
                }
            }
            let image = image_atomic64.shader_image_int64_atomics != 0;
            let format = if image {
                driver
                    .get_physical_device_format_properties(physical, vk::Format::R64_UINT)
                    .optimal_tiling_features
            } else {
                vk::FormatFeatureFlags::empty()
            };
            let visibility = crate::VisibilityReduction::select(
                features.core.shader_int64 != 0,
                atomic64.shader_buffer_int64_atomics != 0,
                image,
                format,
            );
            let queue = queue_families[family as usize].queue_flags;
            let sparse_images =
                crate::sparse::supported(&features.core, &properties.sparse_properties, queue);
            // A buffer's allocation limit does not bound its padded virtual size.
            // Require a pre-creation query even when only probing page size.
            let sparse_buffer = sparse_requirements.maintenance4 != 0
                && features.core.sparse_binding != 0
                && features.core.sparse_residency_buffer != 0
                && properties.sparse_properties.residency_non_resident_strict != 0
                && queue.contains(vk::QueueFlags::SPARSE_BINDING);
            let depth = exact_gpu_device::depth_atlas_texture(Size {
                width: 1,
                height: 1,
            });
            Ok(Self {
                physical,
                family,
                properties,
                driver_id: (about.driver_id.as_raw() != 0).then_some(about.driver_id),
                profile,
                rate_2x2: rate.pipeline_fragment_shading_rate != 0
                    && rate::supports_2x2(instance, physical),
                visibility,
                image_atomic32: crate::convert::image_atomic32(
                    driver.get_physical_device_format_properties(physical, vk::Format::R32_UINT),
                ),
                sparse_images,
                sparse_requirements: (sparse_images || sparse_buffer)
                    && sparse_requirements.maintenance4 != 0,
                sparse_buffer,
                sparse_depth: atlas_geometry(
                    instance,
                    physical,
                    sparse_images,
                    depth.format,
                    depth.usage,
                )
                .ok(),
                extended_storage: features.core.shader_storage_image_extended_formats != 0,
                sampled_indexing: indexing.shader_sampled_image_array_non_uniform_indexing != 0
                    && features.core.shader_sampled_image_array_dynamic_indexing != 0,
                max_buffer_size,
                present_fences,
                priorities: has(ext::global_priority::NAME),
                yields: false,
                #[cfg(all(test, feature = "surface-tests"))]
                fixed_fifo,
                #[cfg(all(test, feature = "corpus"))]
                driver: vk::PhysicalDeviceDriverProperties {
                    p_next: std::ptr::null_mut(),
                    ..about
                },
                #[cfg(test)]
                reported: (features.core, features.robustness.robust_image_access2),
            })
        }
    }

    pub fn create<M: crate::Mode>(
        &self,
        instance: &Instance,
        requested: Capabilities,
        #[cfg(feature = "runtime-creation")] provider: Option<&dyn VulkanProvider>,
    ) -> std::result::Result<(ash::Device, vk::Queue, bool), String> {
        let p = self.profile;
        debug_assert!(p.grant(requested).is_ok(), "granted before ranking");
        let priorities = [1.0];
        let mut queue = vk::DeviceQueueCreateInfo::default()
            .queue_family_index(self.family)
            .queue_priorities(&priorities);
        let mut low = vk::DeviceQueueGlobalPriorityCreateInfoKHR::default()
            .global_priority(vk::QueueGlobalPriorityKHR::LOW);
        let mut rendering =
            vk::PhysicalDeviceDynamicRenderingFeatures::default().dynamic_rendering(true);
        let mut sync = vk::PhysicalDeviceSynchronization2Features::default().synchronization2(true);
        let mut timeline =
            vk::PhysicalDeviceTimelineSemaphoreFeatures::default().timeline_semaphore(true);
        let mut vertices = vk::PhysicalDeviceExtendedDynamicStateFeaturesEXT::default()
            .extended_dynamic_state(true);
        let mut maintenance =
            vk::PhysicalDeviceMaintenance5FeaturesKHR::default().maintenance5(true);
        let mut robustness =
            vk::PhysicalDeviceRobustness2FeaturesEXT::default().robust_buffer_access2(true);
        let mut float16_int8 =
            vk::PhysicalDeviceShaderFloat16Int8Features::default().shader_float16(true);
        let mut storage16 = vk::PhysicalDevice16BitStorageFeatures::default()
            .storage_buffer16_bit_access(true)
            .uniform_and_storage_buffer16_bit_access(true);
        let mut extensions = p.extensions::<M>();
        if self.sparse_requirements && p.api_version < vk::API_VERSION_1_3 {
            extensions.push(khr::maintenance4::NAME.as_ptr());
        }
        let enable_rate = self.rate_2x2 && instance.rate_entry.is_some();
        let mut rate = vk::PhysicalDeviceFragmentShadingRateFeaturesKHR::default()
            .pipeline_fragment_shading_rate(true);
        if enable_rate {
            extensions.push(khr::fragment_shading_rate::NAME.as_ptr());
        }
        let mut image_atomic64 = vk::PhysicalDeviceShaderImageAtomicInt64FeaturesEXT::default()
            .shader_image_int64_atomics(true);
        if self.visibility.supports_image_atomic64() {
            extensions.push(ext::shader_image_atomic_int64::NAME.as_ptr());
        }
        let mut atomic64 = vk::PhysicalDeviceShaderAtomicInt64Features::default()
            .shader_buffer_int64_atomics(true);
        if self.visibility.supports_buffer_atomic64() && p.api_version < vk::API_VERSION_1_2 {
            extensions.push(khr::shader_atomic_int64::NAME.as_ptr());
        }
        let program = instance
            .program
            .filter(|_| mesh_pipeline::supported(instance, self));
        let indexed = program
            .and_then(|p| p.program.storage)
            .and_then(|s| s.array)
            .is_some();
        let mut mesh = vk::PhysicalDeviceMeshShaderFeaturesEXT::default()
            .mesh_shader(true)
            .task_shader(program.is_some_and(|p| p.program.task.is_some()));
        if program.is_some() {
            extensions.push(ext::mesh_shader::NAME.as_ptr());
        }
        let mut indexing = vk::PhysicalDeviceDescriptorIndexingFeatures::default()
            .shader_sampled_image_array_non_uniform_indexing(self.sampled_indexing)
            .shader_storage_buffer_array_non_uniform_indexing(indexed);
        if self.sampled_indexing && p.api_version < vk::API_VERSION_1_2 {
            extensions.push(ext::descriptor_indexing::NAME.as_ptr());
        }
        let counted = requested.has(Capability::MultiDrawIndirectCount);
        if counted {
            extensions.push(khr::draw_indirect_count::NAME.as_ptr());
        }
        if self.yields {
            queue = queue.push_next(&mut low);
            extensions.push(ext::global_priority::NAME.as_ptr());
        }
        let queues = [queue];
        let enable_f16 = requested.has(Capability::ShaderF16);
        if enable_f16 && p.api_version < vk::API_VERSION_1_2 {
            extensions.push(khr::shader_float16_int8::NAME.as_ptr());
        }
        let mut maintenance1 = vk::PhysicalDeviceSwapchainMaintenance1FeaturesEXT::default()
            .swapchain_maintenance1(true);
        if instance.platform.is_some() {
            extensions.push(khr::swapchain::NAME.as_ptr());
            if self.present_fences {
                extensions.push(ext::swapchain_maintenance1::NAME.as_ptr());
            }
        }
        let features = vk::PhysicalDeviceFeatures::default()
            .sparse_binding(self.sparse_images || self.sparse_buffer)
            .sparse_residency_image2_d(self.sparse_images)
            .sparse_residency_buffer(self.sparse_buffer)
            .shader_int64(self.visibility.supports_buffer_atomic64())
            .robust_buffer_access(true)
            .shader_sampled_image_array_dynamic_indexing(self.sampled_indexing)
            .shader_storage_image_extended_formats(self.extended_storage)
            .independent_blend(p.independent_blend)
            .multi_draw_indirect(counted)
            .draw_indirect_first_instance(p.indirect_first_instance)
            .sampler_anisotropy(p.sampler_anisotropy)
            .full_draw_index_uint32(p.full_draw_index)
            .texture_compression_astc_ldr(
                p.texture_compression_astc && requested.has(Capability::TextureCompressionAstc),
            )
            .texture_compression_bc(
                p.texture_compression_bc && requested.has(Capability::TextureCompressionBc),
            )
            .texture_compression_etc2(
                p.texture_compression_etc2 && requested.has(Capability::TextureCompressionEtc2),
            );
        #[cfg(test)]
        let matched = crate::model::matched();
        #[cfg(test)]
        let features = matched.features(features, &self.reported.0);
        #[cfg(test)]
        let mut images =
            vk::PhysicalDeviceImageRobustnessFeatures::default().robust_image_access(true);
        #[cfg(test)]
        if matched.features {
            robustness = robustness.robust_image_access2(self.reported.1 != vk::FALSE);
        }
        #[cfg(test)]
        crate::model::device(&features);
        let mut info = vk::DeviceCreateInfo::default()
            .queue_create_infos(&queues)
            .enabled_extension_names(&extensions)
            .enabled_features(&features);
        let mut sparse_requirements =
            vk::PhysicalDeviceMaintenance4Features::default().maintenance4(true);
        if self.sparse_requirements {
            info = info.push_next(&mut sparse_requirements);
        }
        if enable_rate {
            info = info.push_next(&mut rate);
        }
        if self.visibility.supports_image_atomic64() {
            info = info.push_next(&mut image_atomic64);
        }
        if self.visibility.supports_buffer_atomic64() {
            info = info.push_next(&mut atomic64);
        }
        if program.is_some() {
            info = info.push_next(&mut mesh);
        }
        if self.sampled_indexing || indexed {
            info = info.push_next(&mut indexing);
        }
        // Vulkan 1.3 requires every device to support `robustImageAccess`.
        #[cfg(test)]
        if matched.features && p.api_version >= vk::API_VERSION_1_3 {
            info = info.push_next(&mut images);
        }
        #[cfg(test)]
        matched.log(|| {
            let names = p.extension_names::<M>();
            format!(
                "device: extensions {names:?}; {features:?}; chained: image robustness {}, dynamic rendering {}, synchronization2 {}, timeline semaphore {}, extended dynamic state {}, maintenance5 {}, {robustness:?}",
                matched.features && p.api_version >= vk::API_VERSION_1_3,
                p.rendering != Path::Legacy,
                p.barriers != Path::Legacy,
                p.completion != Path::Legacy,
                p.vertex_binding == Path::Extension,
                p.maintenance5,
            )
        });
        if self.present_fences {
            info = info.push_next(&mut maintenance1);
        }
        if p.rendering != Path::Legacy {
            info = info.push_next(&mut rendering);
        }
        if p.barriers != Path::Legacy {
            info = info.push_next(&mut sync);
        }
        if p.completion != Path::Legacy {
            info = info.push_next(&mut timeline);
        }
        if p.vertex_binding == Path::Extension {
            info = info.push_next(&mut vertices);
        }
        if p.maintenance5 {
            info = info.push_next(&mut maintenance);
        }
        if p.robustness2 {
            info = info.push_next(&mut robustness);
        }
        if enable_f16 {
            info = info.push_next(&mut float16_int8);
            if p.half_buffers {
                info = info.push_next(&mut storage16);
            }
        }
        // SAFETY: All requested features, extensions and the queue were reported by this adapter.
        let made = unsafe {
            let create = || {
                instance
                    .raw
                    .create_device(self.physical, &info, None)
                    .map_err(|e| format!("create Vulkan device: {e:?}"))
            };
            #[cfg(feature = "runtime-creation")]
            let create = || {
                if let Some(provider) = provider {
                    let handle = provider.create_device(&instance._entry, self.physical, &info)?;
                    if handle == vk::Device::null() {
                        return Err("runtime returned a null Vulkan device".into());
                    }
                    Ok(ash::Device::load(instance.raw.fp_v1_0(), handle))
                } else {
                    create()
                }
            };
            let raw = create()?;
            let queue = raw.get_device_queue(self.family, 0);
            (raw, queue, program.is_some())
        };
        if p.feedback == Path::Extension
            && let Ok(mut log) = instance.diagnostics.lock()
        {
            log.retain(|message| !feedback_advisory(message));
        }
        Ok(made)
    }
}

/// The validation layer's advice against enabling `VK_EXT_pipeline_creation_feedback`, which
/// the registry marks as meant for developer tools. The profile enables it below Vulkan 1.3
/// to read how each pipeline was made (LLP 1187 §3), so that one advisory is dropped where it
/// does. The same advice about any other extension stays.
pub(crate) fn feedback_advisory(message: &str) -> bool {
    message.contains("BestPractices-vkCreateDevice-specialuse-extension-devtools")
        && message.contains("VK_EXT_pipeline_creation_feedback")
}

/// The most preferred adapter among those that probed and granted the request, or every
/// adapter's refusal.
type Choice<T> = std::result::Result<T, String>;

pub(crate) fn choose<T>(candidates: Vec<(vk::PhysicalDeviceType, Choice<T>)>) -> Choice<T> {
    let rank = |kind| match kind {
        vk::PhysicalDeviceType::DISCRETE_GPU => 0,
        vk::PhysicalDeviceType::INTEGRATED_GPU => 1,
        vk::PhysicalDeviceType::VIRTUAL_GPU => 2,
        vk::PhysicalDeviceType::CPU => 3,
        _ => 4,
    };
    let mut refusals = Vec::new();
    let mut best = None;
    for (kind, candidate) in candidates {
        match candidate {
            Ok(a) if best.as_ref().is_none_or(|(k, _)| rank(kind) < rank(*k)) => {
                best = Some((kind, a))
            }
            Ok(_) => {}
            Err(reason) => refusals.push(reason),
        }
    }
    best.map(|(_, a)| a).ok_or_else(|| {
        format!(
            "no Vulkan 1.1 graphics adapter; fix: provide a compatible driver. {}",
            refusals.join(", "),
        )
    })
}

#[derive(Default)]
pub(super) struct Extensions {
    pub sparse_image: Option<vk::PFN_vkGetDeviceImageMemoryRequirements>,
    pub sparse_buffer: Option<vk::PFN_vkGetDeviceBufferMemoryRequirements>,
    pub rendering: Option<khr::dynamic_rendering::Device>,
    pub render_pass2: Option<khr::create_renderpass2::Device>,
    pub sync: Option<khr::synchronization2::Device>,
    pub copies: Option<khr::copy_commands2::Device>,
    pub timeline: Option<khr::timeline_semaphore::Device>,
    pub vertices: Option<ext::extended_dynamic_state::Device>,
    pub indices: Option<khr::maintenance5::Device>,
}

impl Extensions {
    pub fn load(adapter: &Adapter, instance: &ash::Instance, device: &ash::Device) -> Self {
        let p = adapter.profile;
        let (image, buffer) = if !adapter.sparse_requirements {
            (None, None)
        } else if p.api_version >= vk::API_VERSION_1_3 {
            let fp = device.fp_v1_3();
            (
                Some(fp.get_device_image_memory_requirements),
                Some(fp.get_device_buffer_memory_requirements),
            )
        } else {
            let ext = khr::maintenance4::Device::new(instance, device);
            let fp = ext.fp();
            (
                Some(fp.get_device_image_memory_requirements_khr),
                Some(fp.get_device_buffer_memory_requirements_khr),
            )
        };
        Self {
            sparse_image: image.filter(|_| adapter.sparse_images),
            sparse_buffer: buffer.filter(|_| adapter.sparse_buffer),
            rendering: (p.rendering == Path::Extension)
                .then(|| khr::dynamic_rendering::Device::new(instance, device)),
            render_pass2: (p.render_pass2 == Path::Extension)
                .then(|| khr::create_renderpass2::Device::new(instance, device)),
            sync: (p.barriers == Path::Extension)
                .then(|| khr::synchronization2::Device::new(instance, device)),
            copies: (p.copies == Path::Extension)
                .then(|| khr::copy_commands2::Device::new(instance, device)),
            timeline: (p.completion == Path::Extension)
                .then(|| khr::timeline_semaphore::Device::new(instance, device)),
            vertices: (p.vertex_binding == Path::Extension)
                .then(|| ext::extended_dynamic_state::Device::new(instance, device)),
            indices: p
                .maintenance5
                .then(|| khr::maintenance5::Device::new(instance, device)),
        }
    }
}

// A single portable compute profile covers all subgroup capabilities the
// SPIR-V bake admits. No fixed width or subgroup size control is implied.
fn compute_subgroups(properties: &vk::PhysicalDeviceSubgroupProperties<'_>) -> bool {
    use vk::SubgroupFeatureFlags as Ops;
    properties
        .supported_stages
        .contains(vk::ShaderStageFlags::COMPUTE)
        && properties.supported_operations.contains(
            Ops::BASIC
                | Ops::VOTE
                | Ops::ARITHMETIC
                | Ops::BALLOT
                | Ops::SHUFFLE
                | Ops::SHUFFLE_RELATIVE,
        )
}

#[test]
fn compute_subgroups_require_the_whole_profile_in_compute() {
    let mut p = vk::PhysicalDeviceSubgroupProperties {
        supported_operations: vk::SubgroupFeatureFlags::from_raw(63),
        supported_stages: vk::ShaderStageFlags::FRAGMENT,
        ..Default::default()
    };
    assert!(!compute_subgroups(&p));
    p.supported_stages = vk::ShaderStageFlags::COMPUTE;
    assert!(compute_subgroups(&p));
    p.supported_operations &= !vk::SubgroupFeatureFlags::ARITHMETIC;
    assert!(!compute_subgroups(&p));
}
