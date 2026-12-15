//! `wgpu` render pipelines, reusable dynamic instance buffers, and offscreen readback target.

use std::marker::PhantomData;
use std::mem::size_of;

use bytemuck::Pod;

use crate::atlas::{GlyphAtlas, GlyphInstance};
use crate::box_drawing::RectInstance;
use crate::error::RenderError;
use crate::kitty::{ImageInstance, KittyManager};
use crate::types::Rgba;

const SHADER_SOURCE: &str = include_str!("shaders.wgsl");

/// Uniform payload matching `struct Uniforms` in `shaders.wgsl` (48 bytes).
pub type UniformData = [f32; 12];

/// Reusable GPU vertex/instance buffer that grows geometrically and avoids per-frame allocations.
pub struct DynamicBuffer<T: Pod> {
    label: &'static str,
    buffer: wgpu::Buffer,
    capacity: usize,
    len: u32,
    _marker: PhantomData<T>,
}

impl<T: Pod> DynamicBuffer<T> {
    pub fn new(device: &wgpu::Device, label: &'static str, initial_capacity: usize) -> Self {
        let cap = initial_capacity.max(16);
        let byte_size = (cap.saturating_mul(size_of::<T>())).max(64) as u64;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: byte_size,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            label,
            buffer,
            capacity: cap,
            len: 0,
            _marker: PhantomData,
        }
    }

    /// Writes `data` into the buffer through `queue.write_buffer`, growing it when needed.
    pub fn write(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, data: &[T]) {
        if data.is_empty() {
            self.len = 0;
            return;
        }
        if data.len() > self.capacity {
            let new_cap = data.len().next_power_of_two().max(64);
            let byte_size = (new_cap.saturating_mul(size_of::<T>())).max(64) as u64;
            self.buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(self.label),
                size: byte_size,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.capacity = new_cap;
        }
        queue.write_buffer(&self.buffer, 0, bytemuck::cast_slice(data));
        self.len = u32::try_from(data.len()).unwrap_or(u32::MAX);
    }

    #[must_use]
    pub fn slice(&self) -> wgpu::BufferSlice<'_> {
        self.buffer.slice(..)
    }

    #[must_use]
    pub fn len(&self) -> u32 {
        self.len
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

/// Offscreen RGBA8 render target + aligned CPU readback staging buffer.
pub struct OffscreenTarget {
    width: u32,
    height: u32,
    padded_bytes_per_row: u32,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    readback: wgpu::Buffer,
}

impl OffscreenTarget {
    pub fn new(device: &wgpu::Device, width: u32, height: u32) -> Self {
        let w = width.max(1);
        let h = height.max(1);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("gpu-renderer.offscreen_target"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            texture_binding_view_dimension: None,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let unpadded_bpr = w.saturating_mul(4);
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bytes_per_row = unpadded_bpr.div_ceil(align).saturating_mul(align);
        let buffer_size = u64::from(padded_bytes_per_row).saturating_mul(u64::from(h));
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("gpu-renderer.readback_buffer"),
            size: buffer_size.max(256),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Self {
            width: w,
            height: h,
            padded_bytes_per_row,
            texture,
            view,
            readback,
        }
    }

    #[must_use]
    pub fn view(&self) -> &wgpu::TextureView {
        &self.view
    }

    #[must_use]
    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn encode_copy_to_readback(&self, encoder: &mut wgpu::CommandEncoder) {
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &self.readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.padded_bytes_per_row),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
    }

    pub fn read_rgba(&self, device: &wgpu::Device) -> Result<Vec<u8>, RenderError> {
        let slice = self.readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| RenderError::Readback(e.to_string()))?;
        rx.recv()
            .map_err(|e| RenderError::Readback(e.to_string()))?
            .map_err(|e| RenderError::Readback(e.to_string()))?;

        let mapped = slice
            .get_mapped_range()
            .map_err(|e| RenderError::Readback(e.to_string()))?;
        let row_bytes = (self.width as usize).saturating_mul(4);
        let stride = self.padded_bytes_per_row as usize;
        let mut out = Vec::with_capacity(row_bytes.saturating_mul(self.height as usize));

        for y in 0..(self.height as usize) {
            let start = y.saturating_mul(stride);
            let end = start.saturating_add(row_bytes);
            if let Some(row_slice) = mapped.get(start..end) {
                out.extend_from_slice(row_slice);
            }
        }
        drop(mapped);
        self.readback.unmap();
        Ok(out)
    }
}

/// Complete set of compiled `wgpu` pipelines and reusable buffers for a target texture format.
pub struct GpuPipelines {
    format: wgpu::TextureFormat,
    uniform_buffer: wgpu::Buffer,
    uniform_bind_group: wgpu::BindGroup,
    rect_pipeline: wgpu::RenderPipeline,
    glyph_pipeline: wgpu::RenderPipeline,
    image_pipeline: wgpu::RenderPipeline,
    pub bg_buffer: DynamicBuffer<RectInstance>,
    pub block_cursor_buffer: DynamicBuffer<RectInstance>,
    pub fg_rect_buffer: DynamicBuffer<RectInstance>,
    pub glyph_buffer: DynamicBuffer<GlyphInstance>,
    pub cursor_rect_buffer: DynamicBuffer<RectInstance>,
    pub kitty_instance_buffer: DynamicBuffer<ImageInstance>,
}

impl GpuPipelines {
    pub fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
    ) -> (Self, wgpu::BindGroupLayout, wgpu::BindGroupLayout) {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("gpu-renderer.shaders"),
            source: wgpu::ShaderSource::Wgsl(SHADER_SOURCE.into()),
        });

        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("gpu-renderer.uniforms"),
            size: size_of::<UniformData>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let uniform_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("gpu-renderer.uniform_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let uniform_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("gpu-renderer.uniform_bg"),
            layout: &uniform_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });

        let atlas_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("gpu-renderer.atlas_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let kitty_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("gpu-renderer.kitty_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let alpha_blend = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
        };

        let rect_pipeline =
            create_rect_pipeline(device, &shader, &uniform_bgl, format, alpha_blend);
        let glyph_pipeline = create_glyph_pipeline(
            device,
            &shader,
            &uniform_bgl,
            &atlas_bgl,
            format,
            alpha_blend,
        );
        let image_pipeline = create_image_pipeline(
            device,
            &shader,
            &uniform_bgl,
            &kitty_bgl,
            format,
            alpha_blend,
        );

        let pipelines = Self {
            format,
            uniform_buffer,
            uniform_bind_group,
            rect_pipeline,
            glyph_pipeline,
            image_pipeline,
            bg_buffer: DynamicBuffer::new(device, "gpu-renderer.bg_instances", 256),
            block_cursor_buffer: DynamicBuffer::new(device, "gpu-renderer.block_cursor", 16),
            fg_rect_buffer: DynamicBuffer::new(device, "gpu-renderer.fg_rect_instances", 256),
            glyph_buffer: DynamicBuffer::new(device, "gpu-renderer.glyph_instances", 4096),
            cursor_rect_buffer: DynamicBuffer::new(device, "gpu-renderer.cursor_rect", 16),
            kitty_instance_buffer: DynamicBuffer::new(device, "gpu-renderer.kitty_instances", 16),
        };

        (pipelines, atlas_bgl, kitty_bgl)
    }

    #[must_use]
    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    pub fn update_uniforms(&self, queue: &wgpu::Queue, data: UniformData) {
        queue.write_buffer(&self.uniform_buffer, 0, bytemuck::cast_slice(&data));
    }

    /// Encode Pass 1 -> Pass 2 -> Pass 3 into a single render pass targeting `view`.
    pub fn encode_frame(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        clear_bg: Rgba,
        atlas: &GlyphAtlas,
        kitty: &KittyManager,
    ) {
        let clear = color_for_clear(clear_bg, is_srgb_format(self.format));
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("gpu-renderer.main_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(clear),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });

        // Pass 1a: Kitty images with z < 0 (under cells)
        if !kitty.under_draws().is_empty() && !self.kitty_instance_buffer.is_empty() {
            pass.set_pipeline(&self.image_pipeline);
            pass.set_bind_group(0, &self.uniform_bind_group, &[]);
            pass.set_vertex_buffer(0, self.kitty_instance_buffer.slice());
            for draw in kitty.under_draws() {
                if let Some(bg) = kitty.bind_group(draw.image_id) {
                    pass.set_bind_group(1, bg, &[]);
                    pass.draw(
                        0..6,
                        draw.instance_index..draw.instance_index.saturating_add(1),
                    );
                }
            }
        }

        // Pass 1b: Cell backgrounds + selection highlights + turn gutter bars
        if !self.bg_buffer.is_empty() {
            pass.set_pipeline(&self.rect_pipeline);
            pass.set_bind_group(0, &self.uniform_bind_group, &[]);
            pass.set_vertex_buffer(0, self.bg_buffer.slice());
            pass.draw(0..6, 0..self.bg_buffer.len());
        }

        // Pass 2a: Block cursor base (drawn before glyph so text inside block cursor stays crisp)
        if !self.block_cursor_buffer.is_empty() {
            pass.set_pipeline(&self.rect_pipeline);
            pass.set_bind_group(0, &self.uniform_bind_group, &[]);
            pass.set_vertex_buffer(0, self.block_cursor_buffer.slice());
            pass.draw(0..6, 0..self.block_cursor_buffer.len());
        }

        // Pass 2b: Box-drawing/block-elements + underline/curly/strikethrough decorations
        if !self.fg_rect_buffer.is_empty() {
            pass.set_pipeline(&self.rect_pipeline);
            pass.set_bind_group(0, &self.uniform_bind_group, &[]);
            pass.set_vertex_buffer(0, self.fg_rect_buffer.slice());
            pass.draw(0..6, 0..self.fg_rect_buffer.len());
        }

        // Pass 2c: Instanced glyph atlas quads (alpha masks + RGBA color emoji)
        if !self.glyph_buffer.is_empty() {
            pass.set_pipeline(&self.glyph_pipeline);
            pass.set_bind_group(0, &self.uniform_bind_group, &[]);
            pass.set_bind_group(1, atlas.bind_group(), &[]);
            pass.set_vertex_buffer(0, self.glyph_buffer.slice());
            pass.draw(0..6, 0..self.glyph_buffer.len());
        }

        // Pass 2d: Bar / Underline / Hollow cursor overlay
        if !self.cursor_rect_buffer.is_empty() {
            pass.set_pipeline(&self.rect_pipeline);
            pass.set_bind_group(0, &self.uniform_bind_group, &[]);
            pass.set_vertex_buffer(0, self.cursor_rect_buffer.slice());
            pass.draw(0..6, 0..self.cursor_rect_buffer.len());
        }

        // Pass 3: Kitty images with z >= 0 (above cells)
        if !kitty.over_draws().is_empty() && !self.kitty_instance_buffer.is_empty() {
            pass.set_pipeline(&self.image_pipeline);
            pass.set_bind_group(0, &self.uniform_bind_group, &[]);
            pass.set_vertex_buffer(0, self.kitty_instance_buffer.slice());
            for draw in kitty.over_draws() {
                if let Some(bg) = kitty.bind_group(draw.image_id) {
                    pass.set_bind_group(1, bg, &[]);
                    pass.draw(
                        0..6,
                        draw.instance_index..draw.instance_index.saturating_add(1),
                    );
                }
            }
        }
    }
}

fn create_rect_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    uniform_bgl: &wgpu::BindGroupLayout,
    format: wgpu::TextureFormat,
    blend: wgpu::BlendState,
) -> wgpu::RenderPipeline {
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("gpu-renderer.rect_pipeline_layout"),
        bind_group_layouts: &[Some(uniform_bgl)],
        immediate_size: 0,
    });
    let attributes = [
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x4,
            offset: 0,
            shader_location: 0,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x4,
            offset: 16,
            shader_location: 1,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x4,
            offset: 32,
            shader_location: 2,
        },
    ];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("gpu-renderer.rect_pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("rect_vs"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: size_of::<RectInstance>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &attributes,
            })],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("rect_fs"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(blend),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn create_glyph_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    uniform_bgl: &wgpu::BindGroupLayout,
    atlas_bgl: &wgpu::BindGroupLayout,
    format: wgpu::TextureFormat,
    blend: wgpu::BlendState,
) -> wgpu::RenderPipeline {
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("gpu-renderer.glyph_pipeline_layout"),
        bind_group_layouts: &[Some(uniform_bgl), Some(atlas_bgl)],
        immediate_size: 0,
    });
    let attributes = [
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x4,
            offset: 0,
            shader_location: 0,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x4,
            offset: 16,
            shader_location: 1,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x4,
            offset: 32,
            shader_location: 2,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32,
            offset: 48,
            shader_location: 3,
        },
    ];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("gpu-renderer.glyph_pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("glyph_vs"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: size_of::<GlyphInstance>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &attributes,
            })],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("glyph_fs"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(blend),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn create_image_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    uniform_bgl: &wgpu::BindGroupLayout,
    kitty_bgl: &wgpu::BindGroupLayout,
    format: wgpu::TextureFormat,
    blend: wgpu::BlendState,
) -> wgpu::RenderPipeline {
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("gpu-renderer.image_pipeline_layout"),
        bind_group_layouts: &[Some(uniform_bgl), Some(kitty_bgl)],
        immediate_size: 0,
    });
    let attributes = [
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x4,
            offset: 0,
            shader_location: 0,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x4,
            offset: 16,
            shader_location: 1,
        },
    ];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("gpu-renderer.image_pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("image_vs"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: size_of::<ImageInstance>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &attributes,
            })],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("image_fs"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(blend),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

pub fn is_srgb_format(format: wgpu::TextureFormat) -> bool {
    matches!(
        format,
        wgpu::TextureFormat::Bgra8UnormSrgb | wgpu::TextureFormat::Rgba8UnormSrgb
    )
}

fn srgb_to_linear_f64(c: u8) -> f64 {
    let s = f64::from(c) / 255.0;
    if s <= 0.04045 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

fn color_for_clear(bg: Rgba, is_srgb: bool) -> wgpu::Color {
    if is_srgb {
        wgpu::Color {
            r: srgb_to_linear_f64(bg.r),
            g: srgb_to_linear_f64(bg.g),
            b: srgb_to_linear_f64(bg.b),
            a: f64::from(bg.a) / 255.0,
        }
    } else {
        wgpu::Color {
            r: f64::from(bg.r) / 255.0,
            g: f64::from(bg.g) / 255.0,
            b: f64::from(bg.b) / 255.0,
            a: f64::from(bg.a) / 255.0,
        }
    }
}
