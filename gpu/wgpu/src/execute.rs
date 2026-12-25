use crate::{WgpuDevice, convert as cv, submit::error_scopes};
use exact_gpu_device::*;
#[cfg(not(target_arch = "wasm32"))]
use std::task::{Context, Poll, Waker};
use std::{
    num::NonZeroU64,
    sync::{Arc, OnceLock},
};
const TIMESTAMP_SLOTS: usize = 8;
const MAX_TIMESTAMP_PASSES: usize = (wgpu::QUERY_SET_MAX_QUERIES / 2) as usize;

enum Completion {
    #[cfg(not(target_arch = "wasm32"))]
    Sampled,
    Mapped(bool),
}

struct TimestampMap {
    generation: u32,
    submission: SubmissionId,
    ready: Arc<OnceLock<Completion>>,
}

/// One submission owns the slot until poll consumes its map result and unmaps it.
pub(crate) struct FrameTimestamps {
    set: wgpu::QuerySet,
    resolve_buf: wgpu::Buffer,
    read_buf: wgpu::Buffer,
    mapping: Option<TimestampMap>,
    passes: Vec<u32>,
}

impl FrameTimestamps {
    fn new(raw: &wgpu::Device) -> Self {
        let count = MAX_TIMESTAMP_PASSES as u32;
        let bytes = u64::from(count) * 16;
        let set = raw.create_query_set(&wgpu::QuerySetDescriptor {
            label: None,
            ty: wgpu::QueryType::Timestamp,
            count: count * 2,
        });
        let buffer = |usage| {
            raw.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: bytes,
                usage,
                mapped_at_creation: false,
            })
        };
        use wgpu::BufferUsages as Usage;
        Self {
            set,
            resolve_buf: buffer(Usage::QUERY_RESOLVE | Usage::COPY_SRC),
            read_buf: buffer(Usage::COPY_DST | Usage::MAP_READ),
            mapping: None,
            passes: Vec::with_capacity(count as usize),
        }
    }

    pub(crate) fn alloc(&mut self, pass: u32) -> Option<(&wgpu::QuerySet, u32)> {
        let slot = self.passes.len();
        self.passes.push(pass);
        (slot < MAX_TIMESTAMP_PASSES).then_some((&self.set, slot as u32))
    }

    pub(crate) fn pending(&self) -> bool {
        self.mapping.is_some()
    }

    fn query_count(&self) -> u32 {
        self.passes.len().min(MAX_TIMESTAMP_PASSES) as u32 * 2
    }

    fn map(&self, ready: Arc<OnceLock<Completion>>) {
        let bytes = u64::from(self.query_count()) * 8;
        self.read_buf
            .map_async(wgpu::MapMode::Read, ..bytes, move |result| {
                let _ = ready.set(Completion::Mapped(result.is_ok()));
            });
    }

    pub(crate) fn encode_resolve(&self, encoder: &mut wgpu::CommandEncoder) {
        let query_count = self.query_count();
        encoder.resolve_query_set(&self.set, 0..query_count, &self.resolve_buf, 0);
        encoder.copy_buffer_to_buffer(
            &self.resolve_buf,
            0,
            &self.read_buf,
            0,
            u64::from(query_count) * 8,
        );
    }
}

/// Converts a pair of hardware timestamp counter ticks `(start, end)` and the queue's
/// `period_ns` (nanoseconds per tick) into an elapsed pass duration in nanoseconds.
pub(crate) fn ticks_to_nanos(
    backend: wgpu::Backend,
    start: u64,
    end: u64,
    period_ns: f32,
) -> Option<u64> {
    // Metal writes MTLCounterErrorValue into each sample it cannot resolve.
    if backend == wgpu::Backend::Metal && (start == u64::MAX || end == u64::MAX) {
        return None;
    }
    if !period_ns.is_finite() || period_ns <= 0.0 {
        return None;
    }
    let delta = end.checked_sub(start)?;
    if period_ns == 1.0 {
        return Some(delta);
    }
    let nanos = (delta as f64) * f64::from(period_ns);
    if !nanos.is_finite() || nanos < 0.0 {
        return None;
    }
    let rounded = nanos.round();
    if rounded >= 18_446_744_073_709_551_616.0 {
        return None;
    }
    Some(rounded as u64)
}

#[cfg(not(target_arch = "wasm32"))]
fn position(source: &str, at: wgpu::SourceLocation) -> Option<(usize, usize)> {
    let offset = at.offset as usize;
    source.get(offset..offset.checked_add(at.length as usize)?)?;
    let prefix = &source[..offset];
    let line = prefix.matches('\n').count() + 1;
    let before = prefix.rsplit('\n').next()?;
    // wgpu's columns count UTF-8 bytes. Report one-based Unicode scalar positions.
    (line == at.line_number as usize && before.len() + 1 == at.line_position as usize)
        .then(|| (line, before.chars().count() + 1))
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn diagnostic(
    index: u32,
    source: &str,
    info: wgpu::CompilationInfo,
    origin: &crate::ShaderOrigin<'_>,
) -> Option<String> {
    let error = info.messages.iter().find(|m| {
        m.message_type == wgpu::CompilationMessageType::Error && !m.message.trim().is_empty()
    })?;
    let location = error.location.and_then(|at| position(source, at));
    let label = match (origin(source), location) {
        (Some((name, start)), Some((line, column))) if line > start => {
            format!("{}:{}:{column}", name.escape_debug(), line - start)
        }
        (Some((name, _)), None) => name.escape_debug().to_string(),
        (_, Some((line, column))) => format!("module {index}:{line}:{column}"),
        _ => format!("module {index}"),
    };
    let message = error.message.trim();
    let message = message
        .strip_prefix("Shader '' parsing ")
        .unwrap_or(message);
    let mut lines = message.lines();
    let mut reason = format!("wgpu validation: WGSL {label}: {}", lines.next()?);
    // Naga puts validation causes in notes below the annotated source.
    for note in lines.filter_map(|line| line.trim_start().strip_prefix("= ")) {
        reason.push_str(": ");
        reason.push_str(note);
    }
    if let Some((line, column)) = location
        && let Some(row) = source.lines().nth(line - 1)
        && !row.trim().is_empty()
    {
        // Keep the error in view even when a shader generator emits one long line.
        const WIDTH: usize = 160;
        let start = (column - 1)
            .saturating_sub(WIDTH / 2)
            .min(row.chars().count().saturating_sub(WIDTH));
        let mut chars = row.chars().skip(start);
        reason.push_str(" | \"");
        if start > 0 {
            reason.push('…');
        }
        reason.extend(chars.by_ref().take(WIDTH).flat_map(char::escape_debug));
        if chars.next().is_some() {
            reason.push('…');
        }
        reason.push('"');
    }
    reason.push_str("; fix: correct the WGSL source");
    Some(reason)
}

impl WgpuDevice {
    /// Read the pool without polling. A retired slot no longer counts toward capacity.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn timestamp_pool(&self) -> Option<TimestampPool> {
        self.capabilities()
            .has(Capability::TimestampQueries)
            .then(|| TimestampPool {
                busy_slots: self.timestamps.iter().filter(|ts| ts.pending()).count(),
                slot_capacity: self.timestamps.len(),
                completed_submission: self.completed_timestamp,
            })
    }

    // Metal can lose the device if it cannot allocate another counter sample
    // buffer. Reserve the whole pool while the host can still retry untimed.
    pub(crate) async fn reserve_timestamps(&mut self) -> Result<(), String> {
        let guards = error_scopes(&self.raw);
        let slots = (0..TIMESTAMP_SLOTS)
            .map(|_| FrameTimestamps::new(&self.raw))
            .collect();
        for scope in guards.map(wgpu::ErrorScopeGuard::pop) {
            if let Some(e) = scope.await {
                return Err(format!(
                    "timestamp allocation failed: {e}; fix: retry without timestamps"
                ));
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.raw.poll(wgpu::PollType::Poll).map_err(|e| {
            format!("timestamp allocation failed: {e}; fix: retry without timestamps")
        })?;
        if self.loss_signal.load(std::sync::atomic::Ordering::Relaxed) {
            return Err("device lost reserving timestamps; fix: retry without timestamps".into());
        }
        self.timestamps = slots;
        Ok(())
    }

    pub(crate) fn map_timestamps(&mut self, mut ts: FrameTimestamps) {
        let ready = Arc::new(OnceLock::new());
        ts.mapping = Some(TimestampMap {
            generation: self.generation(),
            submission: self.current,
            ready: ready.clone(),
        });
        // On Metal, resolving before completion can return the previous
        // submission's final samples. Defer the resolve without blocking draws.
        match self.adapter.backend {
            #[cfg(not(target_arch = "wasm32"))]
            wgpu::Backend::Metal => self.queue.on_submitted_work_done(move || {
                let _ = ready.set(Completion::Sampled);
            }),
            _ => ts.map(ready),
        }
        self.timestamps.push(ts);
    }

    pub(crate) fn poll_timestamps(&mut self) {
        let generation = self.generation();
        self.timestamps.retain_mut(|ts| {
            let Some(map) = &ts.mapping else { return true };
            let current = map.generation == generation
                && !self.lost
                && !self.loss_signal.load(std::sync::atomic::Ordering::Relaxed);
            let Some(completion) = map.ready.get() else {
                return true;
            };
            // Metal signals queue completion before resolve. Elsewhere a successful
            // map proves completion. A failed map alone proves neither.
            #[cfg(not(target_arch = "wasm32"))]
            if current && !matches!(completion, Completion::Mapped(false)) {
                self.completed_timestamp = self.completed_timestamp.max(Some(map.submission.0));
            }
            let mapped = match completion {
                #[cfg(not(target_arch = "wasm32"))]
                Completion::Sampled => {
                    if !current {
                        ts.mapping = None;
                        ts.passes.clear();
                        return true;
                    }
                    let guards = error_scopes(&self.raw);
                    let mut encoder = self.raw.create_command_encoder(&Default::default());
                    ts.encode_resolve(&mut encoder);
                    self.queue.submit([encoder.finish()]);
                    if self.loss_signal.load(std::sync::atomic::Ordering::Relaxed) {
                        return false;
                    }
                    let ready = Arc::new(OnceLock::new());
                    ts.map(ready.clone());
                    let errors = guards.map(|s| crate::submit::poll_native_error(s.pop()));
                    if errors.iter().all(Option::is_none) {
                        ts.mapping = Some(TimestampMap { ready, ..*map });
                        return true;
                    }
                    // A rejected resolve leaves old bytes in the readback buffer.
                    false
                }
                Completion::Mapped(ok) => *ok,
            };
            if current {
                let bytes = u64::from(ts.query_count()) * 8;
                let data = if mapped {
                    ts.read_buf.get_mapped_range(..bytes).ok()
                } else {
                    None
                };
                let period = self.queue.get_timestamp_period();
                for (slot, &pass) in ts.passes.iter().enumerate() {
                    let nanos = data.as_ref().and_then(|data| {
                        let pair = data.get(slot * 16..slot * 16 + 16)?;
                        let start = u64::from_le_bytes(pair[..8].try_into().ok()?);
                        let end = u64::from_le_bytes(pair[8..].try_into().ok()?);
                        ticks_to_nanos(self.adapter.backend, start, end, period)
                    });
                    self.replies.push(Reply {
                        generation,
                        submission: map.submission,
                        body: ReplyBody::PassTime { pass, nanos },
                    });
                }
            }
            // Only a confirmed mapping can be read, unmapped and reused.
            if !mapped {
                return false;
            }
            ts.read_buf.unmap();
            ts.passes.clear();
            ts.mapping = None;
            true
        });
    }

    fn shader_source<'a>(&'a self, frame: &'a Frame, index: usize) -> Option<(u32, &'a str)> {
        match &frame.commands[index] {
            Command::CreateShaderModule(h, range, _) => Some((
                h.index,
                std::str::from_utf8(arena(frame, *range).ok()?).ok()?,
            )),
            #[cfg(not(target_arch = "wasm32"))]
            Command::CreateBakedShaderModule(h, key, _) => {
                Some((h.index, self.shader_sources.as_ref()?.get(key)?))
            }
            _ => None,
        }
    }

    fn create_shader(&mut self, frame: &Frame, index: usize) {
        let (id, source) = self.shader_source(frame, index).expect("validated shader");
        let module = self.raw.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        self.resources.shaders.insert(id, module);
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn shader_error(
        &self,
        frame: &Frame,
        index: u32,
        origin: &crate::ShaderOrigin<'_>,
    ) -> Option<String> {
        let (id, source) = self.shader_source(frame, index as usize)?;
        // wgpu-core returns a ready future. Never wait on the device for a diagnostic.
        let module = self.resources.shaders.get(&id)?;
        let mut info = std::pin::pin!(module.get_compilation_info());
        let Poll::Ready(info) = info.as_mut().poll(&mut Context::from_waker(Waker::noop())) else {
            return None;
        };
        diagnostic(id, source, info, origin)
    }

    pub(crate) fn command(&mut self, frame: &Frame, index: usize) -> Option<Presentation> {
        use Command::*;
        match &frame.commands[index] {
            CreateBuffer(h, d) => {
                self.resources.buffers.insert(
                    h.index,
                    self.raw.create_buffer(&wgpu::BufferDescriptor {
                        label: None,
                        size: d.size,
                        usage: cv::buffer_usage(d.usage),
                        mapped_at_creation: false,
                    }),
                );
            }
            CreateTexture(h, d) | CreateMipTexture(h, d, _) => {
                let t = self.raw.create_texture(&wgpu::TextureDescriptor {
                    label: None,
                    size: wgpu::Extent3d {
                        width: d.size.width,
                        height: d.size.height,
                        depth_or_array_layers: d.layers.max(1),
                    },
                    mip_level_count: match &frame.commands[index] {
                        CreateMipTexture(_, _, levels) => *levels,
                        _ => 1,
                    },
                    sample_count: cv::samples(d.samples),
                    dimension: wgpu::TextureDimension::D2,
                    format: cv::format(d.format),
                    usage: cv::texture_usage(d.usage),
                    view_formats: &[],
                    #[cfg(not(all(target_os = "ios", target_env = "sim")))]
                    texture_binding_view_dimension: None,
                });
                self.resources.textures.insert(h.index, (t, d.clone()));
            }
            CreateTextureView(h, t) => {
                let (texture, d) = &self.resources.textures[&t.index];
                // A view of an array is an array view, whatever its layer count.
                let dimension = (d.layers > 0).then_some(wgpu::TextureViewDimension::D2Array);
                #[cfg(debug_assertions)]
                let dimension = dimension.filter(|_| self.seed_layers != 2);
                let view = texture.create_view(&wgpu::TextureViewDescriptor {
                    dimension,
                    ..Default::default()
                });
                self.resources.views.insert(h.index, view);
            }
            CreateTextureViewMip {
                handle,
                texture,
                base_mip,
                mip_count,
            } => {
                let (tex, d) = &self.resources.textures[&texture.index];
                // A view of an array is an array view, whatever its layer count.
                let dimension = (d.layers > 0).then_some(wgpu::TextureViewDimension::D2Array);
                #[cfg(debug_assertions)]
                let dimension = dimension.filter(|_| self.seed_layers != 2);
                let view = tex.create_view(&wgpu::TextureViewDescriptor {
                    dimension,
                    base_mip_level: *base_mip,
                    mip_level_count: Some(*mip_count),
                    ..Default::default()
                });
                self.resources.views.insert(handle.index, view);
            }
            CreateSampler(h, d) => {
                self.resources.samplers.insert(
                    h.index,
                    self.raw.create_sampler(&wgpu::SamplerDescriptor {
                        address_mode_u: cv::address(d.address),
                        address_mode_v: cv::address(d.address),
                        address_mode_w: cv::address(d.address),
                        mag_filter: cv::filter(d.mag),
                        min_filter: cv::filter(d.min),
                        mipmap_filter: cv::mipmap(d.mipmap),
                        compare: d.compare.map(cv::compare),
                        ..Default::default()
                    }),
                );
            }
            CreateAnisotropicSampler(h, d, anisotropy) => {
                self.resources.samplers.insert(
                    h.index,
                    self.raw.create_sampler(&wgpu::SamplerDescriptor {
                        address_mode_u: cv::address(d.address),
                        address_mode_v: cv::address(d.address),
                        address_mode_w: cv::address(d.address),
                        mag_filter: cv::filter(d.mag),
                        min_filter: cv::filter(d.min),
                        mipmap_filter: cv::mipmap(d.mipmap),
                        compare: d.compare.map(cv::compare),
                        anisotropy_clamp: u16::from(*anisotropy),
                        ..Default::default()
                    }),
                );
            }
            CreateShaderModule(..) => self.create_shader(frame, index),
            #[cfg(not(target_arch = "wasm32"))]
            CreateBakedShaderModule(..) => self.create_shader(frame, index),
            CreateBindGroupLayout(h, entries) => {
                self.resources.layouts.insert(
                    h.index,
                    self.raw
                        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                            label: None,
                            entries: &entries.iter().map(cv::binding).collect::<Vec<_>>(),
                        }),
                );
            }
            CreateBindGroup(h, layout, entries) => {
                let entries: Vec<_> = entries
                    .iter()
                    .map(|e| wgpu::BindGroupEntry {
                        binding: e.binding,
                        resource: match &e.resource {
                            BindingResource::Buffer(h, offset, size) => {
                                wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                    buffer: &self.resources.buffers[&h.index],
                                    offset: *offset,
                                    size: Some(
                                        NonZeroU64::new(*size)
                                            .expect("validated nonzero buffer binding size"),
                                    ),
                                })
                            }
                            BindingResource::Texture(h) => {
                                wgpu::BindingResource::TextureView(&self.resources.views[&h.index])
                            }
                            BindingResource::Sampler(h) => {
                                wgpu::BindingResource::Sampler(&self.resources.samplers[&h.index])
                            }
                        },
                    })
                    .collect();
                self.resources.groups.insert(
                    h.index,
                    self.raw.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: None,
                        layout: &self.resources.layouts[&layout.index],
                        entries: &entries,
                    }),
                );
            }
            CreatePipelineLayout(h, groups) => {
                let groups: Vec<_> = groups
                    .iter()
                    .map(|g| Some(&self.resources.layouts[&g.index]))
                    .collect();
                self.resources.pipeline_layouts.insert(
                    h.index,
                    self.raw
                        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                            label: None,
                            bind_group_layouts: &groups,
                            immediate_size: 0,
                        }),
                );
            }
            CreateRenderPipeline(h, d) => {
                self.pipeline(frame, *h, d);
            }
            Destroy(kind, h) => self.resources.remove(*kind, h.index),
            WriteBuffer { .. } => unreachable!("buffer writes are batched together"),
            WriteTexture(h, r, bytes, pitch, layer)
            | WriteTextureMip(h, r, bytes, pitch, layer, _) => {
                #[cfg(debug_assertions)]
                let layer = if self.seed_layers == 1 { &0 } else { layer };
                let (texture, d) = &self.resources.textures[&h.index];
                let (bw, bh) = d.format.block_size();
                let block_rows = d.format.block_rows(r.height);
                self.queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture,
                        mip_level: match &frame.commands[index] {
                            WriteTextureMip(_, _, _, _, _, mip) => *mip,
                            _ => 0,
                        },
                        origin: wgpu::Origin3d {
                            x: r.x,
                            y: r.y,
                            z: *layer,
                        },
                        aspect: wgpu::TextureAspect::All,
                    },
                    arena(frame, *bytes).expect("validated range"),
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(*pitch),
                        rows_per_image: Some(block_rows),
                    },
                    wgpu::Extent3d {
                        width: r.width.next_multiple_of(bw),
                        height: r.height.next_multiple_of(bh),
                        depth_or_array_layers: 1,
                    },
                );
                #[cfg(debug_assertions)]
                {
                    self.uploaded += d.format.row_bytes(r.width) * u64::from(block_rows);
                }
                let _ = d;
            }
            ReadTexture {
                texture: h,
                into: id,
            } => {
                let (texture, desc) = &self.resources.textures[&h.index];
                self.copy_out(texture, desc, *id, index);
            }
            CopyTexture {
                source,
                region: r,
                target,
                x,
                y,
            } => {
                let copy = |h: &Handle<Texture>, x, y| wgpu::TexelCopyTextureInfo {
                    texture: &self.resources.textures[&h.index].0,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x, y, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                };
                let mut encoder = self
                    .raw
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
                encoder.copy_texture_to_texture(
                    copy(source, r.x, r.y),
                    copy(target, *x, *y),
                    wgpu::Extent3d {
                        width: r.width,
                        height: r.height,
                        depth_or_array_layers: 1,
                    },
                );
                self.queue.submit([encoder.finish()]);
            }
            Present { target } => {
                return Some(match target {
                    PresentTarget::Surface { surface, texture } => {
                        let answer = self.present_surface(*surface, *texture);
                        self.presented = Some(*texture);
                        answer
                    }
                    _ => Presentation::NotReported,
                });
            }
            CreateComputePipeline(h, d) => {
                let entry = std::str::from_utf8(arena(frame, d.entry).expect("validated"))
                    .expect("validated");
                let cp = self
                    .raw
                    .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                        label: None,
                        layout: Some(&self.resources.pipeline_layouts[&d.layout.index]),
                        module: &self.resources.shaders[&d.shader.index],
                        entry_point: Some(entry),
                        compilation_options: Default::default(),
                        cache: None,
                    });
                self.resources.compute_pipelines.insert(h.index, cp);
            }
            ReadBuffer {
                buffer,
                offset,
                size,
                into,
            } => self.read_buffer(index, *buffer, *offset, *size, *into),
            BeginRenderPass(_)
            | SetPipeline(_)
            | SetBindGroup(..)
            | SetVertexBuffer(..)
            | SetIndexBuffer(..)
            | SetViewport(_)
            | SetScissor(_)
            | SetBlendConstant(_)
            | Draw(..)
            | DrawIndexed(..)
            | DrawIndirect(..)
            | DrawIndexedIndirect(..)
            | EndRenderPass
            | BeginComputePass(_)
            | SetComputePipeline(_)
            | SetComputeBindGroup(..)
            | DispatchWorkgroups(..)
            | DispatchWorkgroupsIndirect(..)
            | EndComputePass => unreachable!("pass commands are executed together"),
        }
        None
    }
    fn pipeline(&mut self, frame: &Frame, h: Handle<RenderPipeline>, d: &PipelineDesc) {
        let p = build_render_pipeline(
            &self.raw,
            &self.resources.pipeline_layouts,
            &self.resources.shaders,
            self.zero_bias(),
            frame,
            d,
        );
        self.resources.pipelines.insert(h.index, p);
    }
    pub(crate) fn zero_bias(&self) -> bool {
        #[cfg(debug_assertions)]
        {
            self.seed_bias
        }
        #[cfg(not(debug_assertions))]
        {
            false
        }
    }
    pub(crate) fn render(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        d: &PassDesc,
        commands: &[Command],
        timestamp: Option<(&wgpu::QuerySet, u32)>,
    ) {
        let colors: Vec<_> = d
            .colors
            .iter()
            .map(|a| {
                Some(wgpu::RenderPassColorAttachment {
                    view: &self.resources.views[&a.view.index],
                    depth_slice: None,
                    resolve_target: a.resolve.map(|h| &self.resources.views[&h.index]),
                    ops: wgpu::Operations {
                        load: match a.load {
                            ColorLoad::Load => wgpu::LoadOp::Load,
                            ColorLoad::Clear(c) => wgpu::LoadOp::Clear(wgpu::Color {
                                r: c[0].value() as f64,
                                g: c[1].value() as f64,
                                b: c[2].value() as f64,
                                a: c[3].value() as f64,
                            }),
                        },
                        store: cv::store(a.store),
                    },
                })
            })
            .collect();
        let timestamp_writes = timestamp.map(|(query_set, slot)| wgpu::RenderPassTimestampWrites {
            query_set,
            beginning_of_pass_write_index: Some(slot * 2),
            end_of_pass_write_index: Some(slot * 2 + 1),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &colors,
                depth_stencil_attachment: d.depth.as_ref().map(|a| {
                    wgpu::RenderPassDepthStencilAttachment {
                        view: &self.resources.views[&a.view.index],
                        depth_ops: Some(wgpu::Operations {
                            load: match a.load {
                                DepthLoad::Load => wgpu::LoadOp::Load,
                                DepthLoad::Clear(v) => wgpu::LoadOp::Clear(v.value()),
                            },
                            store: cv::store(a.store),
                        }),
                        stencil_ops: None,
                    }
                }),
                timestamp_writes,
                ..Default::default()
            });
            for command in commands {
                match command {
                    Command::SetPipeline(h) => {
                        pass.set_pipeline(&self.resources.pipelines[&h.index])
                    }
                    Command::SetBindGroup(slot, h) => {
                        pass.set_bind_group(*slot, &self.resources.groups[&h.index], &[])
                    }
                    Command::SetVertexBuffer(slot, h, offset, size) => pass.set_vertex_buffer(
                        *slot,
                        self.resources.buffers[&h.index].slice(*offset..offset + size),
                    ),
                    Command::SetIndexBuffer(h, f, offset, size) => pass.set_index_buffer(
                        self.resources.buffers[&h.index].slice(*offset..offset + size),
                        cv::index(*f),
                    ),
                    Command::SetViewport(v) => pass.set_viewport(
                        v.x.value(),
                        v.y.value(),
                        v.width.value(),
                        v.height.value(),
                        v.min_depth.value(),
                        v.max_depth.value(),
                    ),
                    Command::SetScissor(r) => pass.set_scissor_rect(r.x, r.y, r.width, r.height),
                    Command::SetBlendConstant(k) => pass.set_blend_constant(wgpu::Color {
                        r: k.red.value().into(),
                        g: k.green.value().into(),
                        b: k.blue.value().into(),
                        a: k.alpha.value().into(),
                    }),
                    Command::Draw(v, i) => pass.draw(v.start..v.end, i.start..i.end),
                    Command::DrawIndexed(v, base, i) => {
                        pass.draw_indexed(v.start..v.end, *base, i.start..i.end)
                    }
                    Command::DrawIndirect(h, o) => {
                        pass.draw_indirect(&self.resources.buffers[&h.index], *o)
                    }
                    Command::DrawIndexedIndirect(h, o) => {
                        pass.draw_indexed_indirect(&self.resources.buffers[&h.index], *o)
                    }
                    _ => unreachable!("validated pass commands"),
                }
            }
        }
    }
    /// Copies `texture`, as `d` describes it, to a buffer and replies its bytes as `id`.
    pub(crate) fn copy_out(
        &self,
        texture: &wgpu::Texture,
        d: &TextureDesc,
        id: ReadbackId,
        index: usize,
    ) {
        let row = d.size.width * d.format.bytes_per_pixel();
        let pitch = row.div_ceil(256) * 256;
        let buffer = self.raw.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: pitch as u64 * d.size.height as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .raw
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: if d.format == Format::Depth32Float {
                    wgpu::TextureAspect::DepthOnly
                } else {
                    wgpu::TextureAspect::All
                },
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(pitch),
                    rows_per_image: Some(d.size.height),
                },
            },
            wgpu::Extent3d {
                width: d.size.width,
                height: d.size.height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit([encoder.finish()]);
        let tx = self.tx.clone();
        let generation = self.generation();
        let submission = self.current;
        let desc = d.clone();
        let mapped = buffer.clone();
        let pending = self.readbacks.clone();
        pending.fetch_add(1, std::sync::atomic::Ordering::Release);
        buffer.map_async(wgpu::MapMode::Read, .., move |result| {
            let reply = match result {
                Ok(()) => {
                    let data = mapped
                        .get_mapped_range(..)
                        .expect("completed mapping owns the whole buffer");
                    let bytes = data
                        .chunks_exact(pitch as usize)
                        .flat_map(|r| r[..row as usize].iter().copied())
                        .collect();
                    drop(data);
                    mapped.unmap();
                    ReplyBody::Readback {
                        id,
                        width: desc.size.width,
                        height: desc.size.height,
                        format: desc.format,
                        bytes,
                    }
                }
                Err(e) => ReplyBody::Fault {
                    command_index: Some(index as u32),
                    reason: format!("readback mapping: {e}; fix: resubmit after device recovery"),
                },
            };
            tx.send(Reply {
                submission,
                generation,
                body: reply,
            });
            pending.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
        });
    }
    pub(crate) fn compute(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        commands: &[Command],
        timestamp: Option<(&wgpu::QuerySet, u32)>,
    ) {
        let timestamp_writes =
            timestamp.map(|(query_set, slot)| wgpu::ComputePassTimestampWrites {
                query_set,
                beginning_of_pass_write_index: Some(slot * 2),
                end_of_pass_write_index: Some(slot * 2 + 1),
            });
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: None,
            timestamp_writes,
        });
        for c in commands {
            match c {
                Command::SetComputePipeline(h) => {
                    pass.set_pipeline(&self.resources.compute_pipelines[&h.index]);
                }
                Command::SetComputeBindGroup(slot, h) => {
                    pass.set_bind_group(*slot, &self.resources.groups[&h.index], &[]);
                }
                Command::DispatchWorkgroups(x, y, z) => {
                    pass.dispatch_workgroups(*x, *y, *z);
                }
                Command::DispatchWorkgroupsIndirect(b, offset) => {
                    pass.dispatch_workgroups_indirect(&self.resources.buffers[&b.index], *offset);
                }
                _ => unreachable!("non-compute command inside compute pass"),
            }
        }
    }
    fn read_buffer(
        &mut self,
        index: usize,
        handle: Handle<Buffer>,
        offset: u64,
        size: u64,
        id: ReadbackId,
    ) {
        let src = &self.resources.buffers[&handle.index];
        let staging = self.raw.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.raw.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(src, offset, &staging, 0, size);
        self.queue.submit([encoder.finish()]);
        let tx = self.tx.clone();
        let generation = self.generation();
        let submission = self.current;
        let mapped = staging.clone();
        let pending = self.readbacks.clone();
        pending.fetch_add(1, std::sync::atomic::Ordering::Release);
        staging.map_async(wgpu::MapMode::Read, .., move |result| {
            let reply = match result {
                Ok(()) => {
                    let data = mapped
                        .get_mapped_range(..)
                        .expect("completed mapping owns the whole buffer");
                    let bytes = data.to_vec();
                    drop(data);
                    mapped.unmap();
                    ReplyBody::BufferReadback { id, bytes }
                }
                Err(e) => ReplyBody::Fault {
                    command_index: Some(index as u32),
                    reason: format!(
                        "buffer readback mapping: {e}; fix: resubmit after device recovery"
                    ),
                },
            };
            tx.send(Reply {
                submission,
                generation,
                body: reply,
            });
            pending.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
        });
    }
}

impl crate::Resources {
    pub(crate) fn remove(&mut self, kind: Kind, index: u32) {
        match kind {
            Kind::Buffer => {
                self.buffers.remove(&index);
            }
            Kind::Texture => {
                self.textures.remove(&index);
            }
            Kind::TextureView => {
                self.views.remove(&index);
            }
            Kind::Sampler => {
                self.samplers.remove(&index);
            }
            Kind::ShaderModule => {
                self.shaders.remove(&index);
            }
            Kind::BindGroupLayout => {
                self.layouts.remove(&index);
            }
            Kind::BindGroup => {
                self.groups.remove(&index);
            }
            Kind::PipelineLayout => {
                self.pipeline_layouts.remove(&index);
            }
            Kind::RenderPipeline => {
                self.pipelines.remove(&index);
            }
            Kind::ComputePipeline => {
                self.compute_pipelines.remove(&index);
            }
        }
    }
}

pub(crate) fn build_render_pipeline(
    raw: &wgpu::Device,
    layouts: &std::collections::BTreeMap<u32, wgpu::PipelineLayout>,
    shaders: &std::collections::BTreeMap<u32, wgpu::ShaderModule>,
    zero_bias: bool,
    frame: &Frame,
    d: &PipelineDesc,
) -> wgpu::RenderPipeline {
    let attributes: Vec<Vec<_>> = d
        .vertices
        .iter()
        .map(|v| {
            v.attributes
                .iter()
                .map(|a| wgpu::VertexAttribute {
                    format: cv::vertex(a.format),
                    offset: a.offset,
                    shader_location: a.location,
                })
                .collect()
        })
        .collect();
    let buffers: Vec<_> = d
        .vertices
        .iter()
        .zip(&attributes)
        .map(|(v, attributes)| {
            Some(wgpu::VertexBufferLayout {
                array_stride: v.stride,
                step_mode: cv::step(v.step),
                attributes,
            })
        })
        .collect();
    let targets: Vec<_> = d
        .targets
        .iter()
        .map(|t| {
            Some(wgpu::ColorTargetState {
                format: cv::format(t.format),
                blend: t.blend.as_ref().map(|b| wgpu::BlendState {
                    color: cv::blend(&b.color),
                    alpha: cv::blend(&b.alpha),
                }),
                write_mask: wgpu::ColorWrites::from_bits_truncate(t.write_mask),
            })
        })
        .collect();
    let entry = |r| {
        std::str::from_utf8(arena(frame, r).expect("validated range"))
            .expect("validated entry point")
    };
    raw.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: None,
        layout: Some(&layouts[&d.layout.index]),
        vertex: wgpu::VertexState {
            module: &shaders[&d.shader.index],
            entry_point: Some(entry(d.vertex_entry)),
            compilation_options: Default::default(),
            buffers: &buffers,
        },
        primitive: wgpu::PrimitiveState {
            topology: cv::topology(d.topology),
            strip_index_format: d.strip_index.map(cv::index),
            front_face: cv::front(d.front),
            cull_mode: match d.cull {
                Cull::None => None,
                Cull::Front => Some(wgpu::Face::Front),
                Cull::Back => Some(wgpu::Face::Back),
            },
            ..Default::default()
        },
        depth_stencil: d.depth.as_ref().map(|s| wgpu::DepthStencilState {
            format: cv::format(s.format),
            depth_write_enabled: Some(s.write),
            depth_compare: Some(cv::compare(s.compare)),
            stencil: wgpu::StencilState {
                front: cv::stencil(&s.stencil.front),
                back: cv::stencil(&s.stencil.back),
                read_mask: s.stencil.read_mask,
                write_mask: s.stencil.write_mask,
            },
            bias: wgpu::DepthBiasState {
                constant: if zero_bias { 0 } else { s.bias_constant },
                slope_scale: if zero_bias { 0.0 } else { s.bias_slope.value() },
                clamp: 0.0,
            },
        }),
        multisample: wgpu::MultisampleState {
            count: cv::samples(d.samples),
            ..Default::default()
        },
        fragment: d.fragment_entry.map(|entry_range| wgpu::FragmentState {
            module: &shaders[&d.shader.index],
            entry_point: Some(entry(entry_range)),
            compilation_options: Default::default(),
            targets: &targets,
        }),
        multiview_mask: None,
        cache: None,
    })
}

#[cfg(test)]
#[path = "timestamp_tests.rs"]
mod timestamp_tests;
