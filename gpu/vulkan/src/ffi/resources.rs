//! Owned Vulkan handle wrappers, memory suballocation, and resource/descriptor creation.
use super::*;
mod address_space;
pub(super) use address_space::AddressSpace;
use address_space::{Reservation, Reserved};
mod atlas;
mod buffer_pages;
use gpu_allocator::vulkan::{Allocation, AllocationCreateDesc, AllocationScheme, Allocator};

pub(super) struct MemoryPools {
    pub(super) device: Allocator,
    pub(super) staging: Allocator,
}

impl MemoryPools {
    fn pool(&mut self, staging: bool) -> &mut Allocator {
        if staging {
            &mut self.staging
        } else {
            &mut self.device
        }
    }
}

pub(crate) trait Destroy: vk::Handle + Copy {
    fn destroy(self, d: &ash::Device);
}

macro_rules! owned {
    ($($ty:ident : $destroy:ident),+ $(,)?) => {$(
        impl Destroy for vk::$ty {
            fn destroy(self, d: &ash::Device) {
                // SAFETY: The owner keeps the allocating device alive and drops after pending use.
                unsafe { d.$destroy(self, None) };
            }
        }
    )+};
}
owned! {
    Semaphore: destroy_semaphore,
    Fence: destroy_fence,
    Buffer: destroy_buffer,
    Image: destroy_image,
    ImageView: destroy_image_view,
    Sampler: destroy_sampler,
    DescriptorSetLayout: destroy_descriptor_set_layout,
    DescriptorPool: destroy_descriptor_pool,
    PipelineLayout: destroy_pipeline_layout,
    ShaderModule: destroy_shader_module,
    Pipeline: destroy_pipeline,
    RenderPass: destroy_render_pass,
    Framebuffer: destroy_framebuffer,
}

pub(crate) struct Owned<T: Destroy> {
    pub raw: T,
    cx: Rc<Context>,
}

impl<T: Destroy> Owned<T> {
    pub(super) fn new(raw: T, cx: &Rc<Context>) -> Self {
        cx.count(true);
        Self {
            raw,
            cx: cx.clone(),
        }
    }
}

impl<T: Destroy> Drop for Owned<T> {
    fn drop(&mut self) {
        #[cfg(all(test, feature = "surface-tests"))]
        if matches!(T::TYPE, vk::ObjectType::SEMAPHORE | vk::ObjectType::FENCE) {
            self.cx.boundary(|b| {
                b.events.push(crate::surface_boundary::Event::DestroySync(
                    T::TYPE,
                    self.raw.as_raw(),
                ))
            });
        }
        self.raw.destroy(&self.cx.raw);
        #[cfg(test)]
        if T::TYPE == vk::ObjectType::PIPELINE {
            self.cx.released_pipeline();
        }
        self.cx.count(false);
    }
}

pub(super) struct Memory {
    pub(super) allocation: Option<Allocation>,
    pub(super) cx: Rc<Context>,
    staging: bool,
}

impl Drop for Memory {
    fn drop(&mut self) {
        self.cx
            .memory
            .borrow_mut()
            .as_mut()
            .unwrap()
            .pool(self.staging)
            .free(self.allocation.take().unwrap())
            .expect("live Vulkan suballocation");
        self.cx.count(false);
    }
}

pub(crate) struct Sparse<T> {
    // The owning image or buffer drops its handle before releasing this charge.
    _reservation: Reservation,
    pub pages: RefCell<T>,
    unmapped: Owned<vk::Semaphore>,
    bound: Owned<vk::Semaphore>,
    prior: Option<Owned<vk::Semaphore>>,
}

impl<H: Destroy> Reserved<Owned<H>> {
    pub(super) fn with_pages<T>(self, pages: T) -> Result<(Owned<H>, Box<Sparse<T>>)> {
        let cx = &self.handle.cx;
        let sparse = Sparse {
            pages: RefCell::new(pages),
            unmapped: cx.binary()?,
            bound: cx.binary()?,
            prior: (cx.semaphore == vk::Semaphore::null())
                .then(|| cx.binary())
                .transpose()?,
            _reservation: self.reservation,
        };
        Ok((self.handle, Box::new(sparse)))
    }
}

pub(crate) struct Image {
    pub(super) handle: Owned<vk::Image>,
    pub(super) backing: Backing,
    pub(super) shareable: Option<vk::MemoryRequirements>,
    pub reused: bool,
    pub pages: Option<Box<Sparse<crate::sparse::Pages>>>,
}

pub(super) enum Backing {
    Own(Rc<Memory>),
    #[cfg(any(target_os = "android", target_os = "linux"))]
    Layer(#[allow(dead_code)] layer_memory::Imported),
}

impl Image {
    fn owned_memory(&self) -> &Rc<Memory> {
        match &self.backing {
            Backing::Own(memory) => memory,
            #[cfg(any(target_os = "android", target_os = "linux"))]
            Backing::Layer(_) => {
                unreachable!("imported images cannot supply placement or sparse storage")
            }
        }
    }

    pub fn raw(&self) -> vk::Image {
        self.handle.raw
    }

    /// Whether both images are bound to one allocation.
    pub fn shares_memory(&self, other: &Self) -> bool {
        match (&self.backing, &other.backing) {
            (Backing::Own(a), Backing::Own(b)) => Rc::ptr_eq(a, b),
            #[cfg(any(target_os = "android", target_os = "linux"))]
            _ => false,
        }
    }

    /// Whether the window system reads it, between the frames that draw it.
    pub fn is_shown(&self) -> bool {
        !matches!(self.backing, Backing::Own(_))
    }
}

macro_rules! create {
    ($($name:ident : $method:ident ($info:ident) -> $handle:ident),+ $(,)?) => {
        impl Context {$(
            pub fn $name(self: &Rc<Self>, info: &vk::$info<'_>) -> Result<Owned<vk::$handle>> {
                self.inject(Point::$handle)?;
                // SAFETY: The checked descriptor borrows its live inputs from this device.
                unsafe { self.raw.$method(info, None) }.map(|raw| Owned::new(raw, self))
            }
        )+}
    };
}
create! {
    view: create_image_view(ImageViewCreateInfo) -> ImageView,
    framebuffer: create_framebuffer(FramebufferCreateInfo) -> Framebuffer,
    sampler: create_sampler(SamplerCreateInfo) -> Sampler,
    pipeline_layout: create_pipeline_layout(PipelineLayoutCreateInfo) -> PipelineLayout,
    shader: create_shader_module(ShaderModuleCreateInfo) -> ShaderModule,
    descriptor_pool: create_descriptor_pool(DescriptorPoolCreateInfo) -> DescriptorPool,
}

pub(crate) enum Descriptor {
    Buffer(vk::DescriptorBufferInfo),
    Buffers(Vec<vk::DescriptorBufferInfo>),
    Image(vk::DescriptorImageInfo),
    Heap(Box<[vk::DescriptorImageInfo]>),
}

impl Context {
    fn allocate(
        self: &Rc<Self>,
        requirements: vk::MemoryRequirements,
        location: MemoryLocation,
        linear: bool,
        scheme: AllocationScheme,
    ) -> std::result::Result<Memory, Error> {
        self.inject(Point::Allocate)?;
        let staging = matches!(
            location,
            MemoryLocation::CpuToGpu | MemoryLocation::GpuToCpu
        );
        let allocation = self
            .memory
            .borrow_mut()
            .as_mut()
            .unwrap()
            .pool(staging)
            .allocate(&AllocationCreateDesc {
                name: "GPU resource",
                requirements,
                location,
                linear,
                allocation_scheme: scheme,
            })
            .map_err(|e| {
                format!("Vulkan memory allocation: {e}; fix: reduce resource size or count")
            })?;
        self.count(true);
        Ok(Memory {
            allocation: Some(allocation),
            cx: self.clone(),
            staging,
        })
    }

    fn unbound_buffer(
        self: &Rc<Self>,
        info: &vk::BufferCreateInfo<'_>,
    ) -> std::result::Result<(Owned<vk::Buffer>, vk::MemoryRequirements, bool), Error> {
        self.inject(Point::CreateBuffer)?;
        // SAFETY: Checked descriptor and supported usage. The handle is owned before any further work.
        Ok(unsafe {
            let handle = Owned::new(self.raw.create_buffer(info, None)?, self);
            let mut dedicated = vk::MemoryDedicatedRequirements::default();
            let mut needs = vk::MemoryRequirements2::default().push_next(&mut dedicated);
            self.raw.get_buffer_memory_requirements2(
                &vk::BufferMemoryRequirementsInfo2::default().buffer(handle.raw),
                &mut needs,
            );
            (
                handle,
                needs.memory_requirements,
                dedicated.requires_dedicated_allocation != 0,
            )
        })
    }

    pub fn buffer(
        self: &Rc<Self>,
        size: u64,
        usage: vk::BufferUsageFlags,
        location: MemoryLocation,
    ) -> std::result::Result<Buffer, Error> {
        let info = vk::BufferCreateInfo::default().size(size).usage(usage);
        let (handle, needs, dedicated) = self.unbound_buffer(&info)?;
        // A block of the allocator has 4 MB or more, and what draws only pages has one chunk of 1 MB for uploads.
        let chunk = location != MemoryLocation::GpuOnly && size >= crate::transfer::CHUNK as u64;
        let scheme = if dedicated || chunk {
            AllocationScheme::DedicatedBuffer(handle.raw)
        } else {
            AllocationScheme::GpuAllocatorManaged
        };
        let memory = self.allocate(needs, location, true, scheme)?;
        let allocation = memory.allocation.as_ref().unwrap();
        if memory.staging
            && !allocation
                .memory_properties()
                .contains(vk::MemoryPropertyFlags::HOST_COHERENT)
        {
            return Err(Error::Refused(
                "Vulkan staging needs coherent host-visible memory".into(),
            ));
        }
        self.inject(Point::BindBuffer)?;
        // SAFETY: The allocation uses this buffer's requirements and remains owned until its destruction.
        unsafe {
            self.raw
                .bind_buffer_memory(handle.raw, allocation.memory(), allocation.offset())
        }?;
        Ok(Buffer {
            pages: None,
            handle,
            memory,
            size,
        })
    }

    pub fn image(
        self: &Rc<Self>,
        info: &vk::ImageCreateInfo<'_>,
        placement: bool,
        previous: Option<&Image>,
    ) -> std::result::Result<Image, Error> {
        let mut info = *info;
        if placement {
            let flags = vk::ImageCreateFlags::ALIAS;
            // SAFETY: Query the same device and descriptor used below before
            // opting in to aliasing. Unsupported profiles keep ordinary images.
            let limits = unsafe {
                self.instance
                    .raw
                    .get_physical_device_image_format_properties(
                        self.physical,
                        info.format,
                        info.image_type,
                        info.tiling,
                        info.usage,
                        flags,
                    )
            };
            if let Ok(l) = limits
                && l.max_extent.width >= info.extent.width
                && l.max_extent.height >= info.extent.height
                && l.max_extent.depth >= info.extent.depth
                && l.max_array_layers >= info.array_layers
                && l.max_mip_levels >= info.mip_levels
                && l.sample_counts.contains(info.samples)
            {
                info.flags = flags;
            }
        }
        let info = &info;
        #[cfg(test)]
        crate::model::image(info);
        self.inject(Point::CreateImage)?;
        // SAFETY: The image descriptor was checked against the physical device.
        let (handle, needs, dedicated) = unsafe {
            let handle = Owned::new(self.raw.create_image(info, None)?, self);
            let mut dedicated = vk::MemoryDedicatedRequirements::default();
            let mut needs = vk::MemoryRequirements2::default().push_next(&mut dedicated);
            self.raw.get_image_memory_requirements2(
                &vk::ImageMemoryRequirementsInfo2::default().image(handle.raw),
                &mut needs,
            );
            (
                handle,
                needs.memory_requirements,
                dedicated.requires_dedicated_allocation != 0,
            )
        };
        let scheme = if dedicated {
            AllocationScheme::DedicatedImage(handle.raw)
        } else {
            AllocationScheme::GpuAllocatorManaged
        };
        let shareable =
            (!dedicated && info.flags.contains(vk::ImageCreateFlags::ALIAS)).then_some(needs);
        let shared = previous.filter(|image| {
            shareable.is_some()
                && image.shareable.is_some_and(|root| {
                    root.size == needs.size
                        && root.alignment == needs.alignment
                        && root.memory_type_bits == needs.memory_type_bits
                })
        });
        let memory = match shared {
            Some(image) => image.owned_memory().clone(),
            None => Rc::new(self.allocate(needs, MemoryLocation::GpuOnly, false, scheme)?),
        };
        let allocation = memory.allocation.as_ref().unwrap();
        self.inject(Point::BindImage)?;
        // SAFETY: Aliases have identical requirements and retain the allocation.
        // Dedicated images never share. Encoding orders the ownership change.
        unsafe {
            self.raw
                .bind_image_memory(handle.raw, allocation.memory(), allocation.offset())
        }?;
        Ok(Image {
            handle,
            backing: Backing::Own(memory),
            shareable,
            reused: shared.is_some(),
            pages: None,
        })
    }

    pub fn set_layout(
        self: &Rc<Self>,
        info: &vk::DescriptorSetLayoutCreateInfo<'_>,
    ) -> Result<Owned<vk::DescriptorSetLayout>> {
        let mut support = vk::DescriptorSetLayoutSupport::default();
        self.inject(Point::DescriptorSetLayout)?;
        // SAFETY: The info points to typed bindings on this device, and support is queried first.
        unsafe {
            // A probe's `layout` word makes the layout unqueried, as the reference does.
            #[cfg(all(test, feature = "corpus"))]
            if crate::model::matched().layout {
                self.trace.borrow_mut().unqueried_layouts += 1;
                let made = self.raw.create_descriptor_set_layout(info, None);
                return made.map(|raw| Owned::new(raw, self));
            }
            self.raw
                .get_descriptor_set_layout_support(info, &mut support);
            if support.supported == vk::FALSE {
                return Err(vk::Result::ERROR_FEATURE_NOT_PRESENT);
            }
            self.raw
                .create_descriptor_set_layout(info, None)
                .map(|raw| Owned::new(raw, self))
        }
    }

    pub fn descriptor_set(
        &self,
        pool: vk::DescriptorPool,
        layout: vk::DescriptorSetLayout,
        slots: &[(u32, vk::DescriptorType, Descriptor)],
    ) -> Result<vk::DescriptorSet> {
        let layouts = [layout];
        let info = vk::DescriptorSetAllocateInfo::default()
            .descriptor_pool(pool)
            .set_layouts(&layouts);
        self.inject(Point::DescriptorSet)?;
        // SAFETY: The retiring group owns the pool and references every descriptor resource.
        unsafe {
            let set = self.raw.allocate_descriptor_sets(&info)?[0];
            let writes: Vec<_> = slots
                .iter()
                .map(|(slot, kind, desc)| {
                    let write = vk::WriteDescriptorSet::default()
                        .dst_set(set)
                        .dst_binding(*slot)
                        .descriptor_type(*kind);
                    match desc {
                        Descriptor::Buffers(infos) => write.buffer_info(infos),
                        Descriptor::Buffer(info) => write.buffer_info(std::slice::from_ref(info)),
                        Descriptor::Heap(images) => write.image_info(images),
                        Descriptor::Image(info) => write.image_info(std::slice::from_ref(info)),
                    }
                })
                .collect();
            self.raw.update_descriptor_sets(&writes, &[]);
            Ok(set)
        }
    }
}
