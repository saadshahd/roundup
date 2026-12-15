//! Dual dynamic shelf-packed GPU glyph atlas (`R8Unorm` alpha masks + `Rgba8Unorm` color emoji)
//! built on `etagere::AtlasAllocator` and `cosmic-text`/`swash`.

use cosmic_text::{CacheKey, FontSystem, SwashCache, SwashContent};
use etagere::{BucketedAtlasAllocator, size2};
use rustc_hash::FxHashMap;

use crate::error::RenderError;

const INITIAL_ALPHA_ATLAS_SIZE: u32 = 1024;
const INITIAL_COLOR_ATLAS_SIZE: u32 = 512;
const MAX_ATLAS_SIZE: u32 = 4096;
const GLYPH_PADDING_PX: u32 = 1;

/// GPU instance representation for `glyph_vs`:
/// `[x, y, w, h, u0, v0, u1, v1, r, g, b, a, is_color]` (52 bytes, 4-byte aligned).
pub type GlyphInstance = [f32; 13];

#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn glyph_instance(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    u0: f32,
    v0: f32,
    u1: f32,
    v1: f32,
    color: [f32; 4],
    is_color: bool,
) -> GlyphInstance {
    [
        x,
        y,
        w,
        h,
        u0,
        v0,
        u1,
        v1,
        color[0],
        color[1],
        color[2],
        color[3],
        if is_color { 1.0 } else { 0.0 },
    ]
}

/// Cached placement of one rasterized glyph inside either atlas texture.
#[derive(Copy, Clone, Debug)]
pub enum CachedGlyph {
    Empty,
    Present {
        u0: f32,
        v0: f32,
        u1: f32,
        v1: f32,
        left: i32,
        top: i32,
        width: u32,
        height: u32,
        is_color: bool,
    },
}

struct AtlasPlane {
    format: wgpu::TextureFormat,
    bytes_per_pixel: u32,
    size: u32,
    allocator: BucketedAtlasAllocator,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

impl AtlasPlane {
    fn new(
        device: &wgpu::Device,
        label: &str,
        format: wgpu::TextureFormat,
        bytes_per_pixel: u32,
        size: u32,
    ) -> Self {
        let texture = create_atlas_texture(device, label, format, size);
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let i_size = i32::try_from(size).unwrap_or(INITIAL_ALPHA_ATLAS_SIZE as i32);
        let allocator = BucketedAtlasAllocator::new(size2(i_size, i_size));
        Self {
            format,
            bytes_per_pixel,
            size,
            allocator,
            texture,
            view,
        }
    }

    fn allocate_and_upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        label: &str,
        width: u32,
        height: u32,
        pixels: &[u8],
    ) -> Result<(u32, u32, bool, bool), RenderError> {
        let padded_w = width.saturating_add(GLYPH_PADDING_PX * 2);
        let padded_h = height.saturating_add(GLYPH_PADDING_PX * 2);
        let req_w = i32::try_from(padded_w).map_err(|_| RenderError::AtlasFull { width, height })?;
        let req_h = i32::try_from(padded_h).map_err(|_| RenderError::AtlasFull { width, height })?;

        let mut bind_group_dirty = false;
        let mut cleared = false;

        let alloc = loop {
            if let Some(a) = self.allocator.allocate(size2(req_w, req_h)) {
                break a;
            }
            if self.size < MAX_ATLAS_SIZE {
                let next_size = (self.size * 2).min(MAX_ATLAS_SIZE);
                self.grow(device, queue, label, next_size);
                bind_group_dirty = true;
            } else if !cleared {
                self.allocator.clear();
                cleared = true;
            } else {
                return Err(RenderError::AtlasFull { width, height });
            }
        };

        let x = u32::try_from(alloc.rectangle.min.x)
            .unwrap_or(0)
            .saturating_add(GLYPH_PADDING_PX);
        let y = u32::try_from(alloc.rectangle.min.y)
            .unwrap_or(0)
            .saturating_add(GLYPH_PADDING_PX);

        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x, y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width.saturating_mul(self.bytes_per_pixel)),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );

        Ok((x, y, bind_group_dirty, cleared))
    }

    fn grow(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, label: &str, new_size: u32) {
        let new_tex = create_atlas_texture(device, label, self.format, new_size);
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("gpu-renderer.atlas_grow"),
        });
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyTextureInfo {
                texture: &new_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::Extent3d {
                width: self.size,
                height: self.size,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(std::iter::once(encoder.finish()));

        self.texture = new_tex;
        self.view = self
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        self.size = new_size;
        if let Ok(i_size) = i32::try_from(new_size) {
            self.allocator.grow(size2(i_size, i_size));
        }
    }
}

fn create_atlas_texture(
    device: &wgpu::Device,
    label: &str,
    format: wgpu::TextureFormat,
    size: u32,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        texture_binding_view_dimension: None,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

/// Manages both the alpha-mask atlas and the RGBA colour-emoji atlas.
pub struct GlyphAtlas {
    alpha: AtlasPlane,
    color: AtlasPlane,
    alpha_sampler: wgpu::Sampler,
    color_sampler: wgpu::Sampler,
    bind_group_layout: wgpu::BindGroupLayout,
    bind_group: wgpu::BindGroup,
    swash_cache: SwashCache,
    entries: FxHashMap<CacheKey, CachedGlyph>,
    generation: u64,
    subpixel_scratch: Vec<u8>,
}

impl GlyphAtlas {
    pub fn new(device: &wgpu::Device, bind_group_layout: wgpu::BindGroupLayout) -> Self {
        let alpha = AtlasPlane::new(
            device,
            "gpu-renderer.alpha_atlas",
            wgpu::TextureFormat::R8Unorm,
            1,
            INITIAL_ALPHA_ATLAS_SIZE,
        );
        let color = AtlasPlane::new(
            device,
            "gpu-renderer.color_atlas",
            wgpu::TextureFormat::Rgba8Unorm,
            4,
            INITIAL_COLOR_ATLAS_SIZE,
        );
        let alpha_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("gpu-renderer.alpha_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });
        let color_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("gpu-renderer.color_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        let bind_group = build_atlas_bind_group(
            device,
            &bind_group_layout,
            &alpha.view,
            &color.view,
            &alpha_sampler,
            &color_sampler,
        );

        Self {
            alpha,
            color,
            alpha_sampler,
            color_sampler,
            bind_group_layout,
            bind_group,
            swash_cache: SwashCache::new(),
            entries: FxHashMap::default(),
            generation: 1,
            subpixel_scratch: Vec::new(),
        }
    }

    #[must_use]
    pub fn bind_group(&self) -> &wgpu::BindGroup {
        &self.bind_group
    }

    #[must_use]
    pub fn alpha_size(&self) -> f32 {
        self.alpha.size as f32
    }

    #[must_use]
    pub fn color_size(&self) -> f32 {
        self.color.size as f32
    }

    #[must_use]
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Look up or rasterize and upload `cache_key` into the appropriate GPU atlas.
    pub fn get_or_rasterize(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        font_system: &mut FontSystem,
        cache_key: CacheKey,
    ) -> Result<CachedGlyph, RenderError> {
        if let Some(&entry) = self.entries.get(&cache_key) {
            return Ok(entry);
        }

        let Some(image) = self
            .swash_cache
            .get_image_uncached(font_system, cache_key)
        else {
            self.entries.insert(cache_key, CachedGlyph::Empty);
            return Ok(CachedGlyph::Empty);
        };

        let width = image.placement.width;
        let height = image.placement.height;
        if width == 0 || height == 0 {
            self.entries.insert(cache_key, CachedGlyph::Empty);
            return Ok(CachedGlyph::Empty);
        }

        let (x, y, is_color, bind_group_dirty, cleared) = match image.content {
            SwashContent::Mask => {
                let expected = (width as usize).saturating_mul(height as usize);
                if image.data.len() < expected {
                    self.entries.insert(cache_key, CachedGlyph::Empty);
                    return Ok(CachedGlyph::Empty);
                }
                let pixels = image.data.get(..expected).unwrap_or(&[]);
                let (ax, ay, dirty, cleared) = self.alpha.allocate_and_upload(
                    device,
                    queue,
                    "gpu-renderer.alpha_atlas",
                    width,
                    height,
                    pixels,
                )?;
                (ax, ay, false, dirty, cleared)
            }
            SwashContent::SubpixelMask => {
                let pixel_count = (width as usize).saturating_mul(height as usize);
                self.subpixel_scratch.clear();
                self.subpixel_scratch.reserve(pixel_count);
                for &[r, g, b] in image.data.as_chunks::<3>().0.iter().take(pixel_count) {
                    let avg = ((u16::from(r) + u16::from(g) + u16::from(b)) / 3) as u8;
                    self.subpixel_scratch.push(avg);
                }
                if self.subpixel_scratch.len() < pixel_count {
                    self.subpixel_scratch.resize(pixel_count, 0);
                }
                let (ax, ay, dirty, cleared) = self.alpha.allocate_and_upload(
                    device,
                    queue,
                    "gpu-renderer.alpha_atlas",
                    width,
                    height,
                    &self.subpixel_scratch,
                )?;
                (ax, ay, false, dirty, cleared)
            }
            SwashContent::Color => {
                let expected = (width as usize)
                    .saturating_mul(height as usize)
                    .saturating_mul(4);
                if image.data.len() < expected {
                    self.entries.insert(cache_key, CachedGlyph::Empty);
                    return Ok(CachedGlyph::Empty);
                }
                let pixels = image.data.get(..expected).unwrap_or(&[]);
                let (ax, ay, dirty, cleared) = self.color.allocate_and_upload(
                    device,
                    queue,
                    "gpu-renderer.color_atlas",
                    width,
                    height,
                    pixels,
                )?;
                (ax, ay, true, dirty, cleared)
            }
        };

        if bind_group_dirty {
            self.bind_group = build_atlas_bind_group(
                device,
                &self.bind_group_layout,
                &self.alpha.view,
                &self.color.view,
                &self.alpha_sampler,
                &self.color_sampler,
            );
        }

        if cleared {
            self.entries.retain(|_, v| match v {
                CachedGlyph::Empty => true,
                CachedGlyph::Present { is_color: c, .. } => *c != is_color,
            });
            self.generation = self.generation.saturating_add(1);
        }

        let entry = CachedGlyph::Present {
            u0: x as f32,
            v0: y as f32,
            u1: (x.saturating_add(width)) as f32,
            v1: (y.saturating_add(height)) as f32,
            left: image.placement.left,
            top: image.placement.top,
            width,
            height,
            is_color,
        };
        self.entries.insert(cache_key, entry);
        Ok(entry)
    }
}

fn build_atlas_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    alpha_view: &wgpu::TextureView,
    color_view: &wgpu::TextureView,
    alpha_sampler: &wgpu::Sampler,
    color_sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("gpu-renderer.atlas_bind_group"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(alpha_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(color_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(alpha_sampler),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::Sampler(color_sampler),
            },
        ],
    })
}
