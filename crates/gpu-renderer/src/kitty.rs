//! Kitty graphics GPU texture cache and z-ordered placement batcher.

use std::hash::{Hash, Hasher};

use rustc_hash::{FxHashMap, FxHashSet, FxHasher};

use crate::types::{CellMetrics, KittyImage, KittyPlacement};

/// GPU instance representation for `image_vs`: `[x, y, w, h, u0, v0, u1, v1]` (32 bytes).
pub type ImageInstance = [f32; 8];

struct CachedKittyTexture {
    width: u32,
    height: u32,
    fingerprint: u64,
    _texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
}

/// Prepared Kitty placement draw record indexing into `KittyManager::instances`.
#[derive(Copy, Clone, Debug)]
pub struct KittyDraw {
    pub image_id: u32,
    pub instance_index: u32,
    pub z_index: i32,
}

/// Manages GPU textures for `KittyImage` payloads and builds Pass 1 (`z < 0`)
/// and Pass 3 (`z >= 0`) placement draw lists.
pub struct KittyManager {
    bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    textures: FxHashMap<u32, CachedKittyTexture>,
    live_ids: FxHashSet<u32>,
    instances: Vec<ImageInstance>,
    under_draws: Vec<KittyDraw>,
    over_draws: Vec<KittyDraw>,
}

impl KittyManager {
    pub fn new(device: &wgpu::Device, bind_group_layout: wgpu::BindGroupLayout) -> Self {
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("gpu-renderer.kitty_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });
        Self {
            bind_group_layout,
            sampler,
            textures: FxHashMap::default(),
            live_ids: FxHashSet::default(),
            instances: Vec::new(),
            under_draws: Vec::new(),
            over_draws: Vec::new(),
        }
    }

    /// Synchronize GPU textures with `images` and build placement draw lists.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        images: &[KittyImage],
        placements: &[KittyPlacement],
        metrics: CellMetrics,
    ) {
        self.live_ids.clear();
        for img in images {
            self.live_ids.insert(img.id);
            let expected_len = (img.width as usize)
                .saturating_mul(img.height as usize)
                .saturating_mul(4);
            if img.width == 0 || img.height == 0 || img.rgba.len() < expected_len {
                continue;
            }
            let fp = fingerprint_image(img, expected_len);
            let unchanged = self.textures.get(&img.id).is_some_and(|cached| {
                cached.width == img.width
                    && cached.height == img.height
                    && cached.fingerprint == fp
            });
            if unchanged {
                continue;
            }

            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("gpu-renderer.kitty_image"),
                size: wgpu::Extent3d {
                    width: img.width,
                    height: img.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                texture_binding_view_dimension: None,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let data = img.rgba.get(..expected_len).unwrap_or(&[]);
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(img.width.saturating_mul(4)),
                    rows_per_image: Some(img.height),
                },
                wgpu::Extent3d {
                    width: img.width,
                    height: img.height,
                    depth_or_array_layers: 1,
                },
            );
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("gpu-renderer.kitty_bind_group"),
                layout: &self.bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            });
            self.textures.insert(
                img.id,
                CachedKittyTexture {
                    width: img.width,
                    height: img.height,
                    fingerprint: fp,
                    _texture: texture,
                    bind_group,
                },
            );
        }

        self.textures.retain(|id, _| self.live_ids.contains(id));

        self.instances.clear();
        self.under_draws.clear();
        self.over_draws.clear();

        for p in placements {
            let Some(tex) = self.textures.get(&p.image_id) else {
                continue;
            };
            if p.cols == 0 || p.rows == 0 {
                continue;
            }
            let x = f32::from(p.col) * metrics.cell_width_px;
            let y = f32::from(p.row) * metrics.cell_height_px;
            let w = f32::from(p.cols) * metrics.cell_width_px;
            let h = f32::from(p.rows) * metrics.cell_height_px;

            let (u0, v0, u1, v1) = match p.src_rect {
                Some([sx, sy, sw, sh]) if sw > 0 && sh > 0 => {
                    let tw = (tex.width as f32).max(1.0);
                    let th = (tex.height as f32).max(1.0);
                    (
                        (sx as f32 / tw).clamp(0.0, 1.0),
                        (sy as f32 / th).clamp(0.0, 1.0),
                        (sx.saturating_add(sw) as f32 / tw).clamp(0.0, 1.0),
                        (sy.saturating_add(sh) as f32 / th).clamp(0.0, 1.0),
                    )
                }
                _ => (0.0, 0.0, 1.0, 1.0),
            };

            let Ok(idx) = u32::try_from(self.instances.len()) else {
                break;
            };
            self.instances.push([x, y, w, h, u0, v0, u1, v1]);
            let draw = KittyDraw {
                image_id: p.image_id,
                instance_index: idx,
                z_index: p.z_index,
            };
            if p.z_index < 0 {
                self.under_draws.push(draw);
            } else {
                self.over_draws.push(draw);
            }
        }

        self.under_draws.sort_by_key(|d| d.z_index);
        self.over_draws.sort_by_key(|d| d.z_index);
    }

    #[must_use]
    pub fn instances(&self) -> &[ImageInstance] {
        &self.instances
    }

    #[must_use]
    pub fn under_draws(&self) -> &[KittyDraw] {
        &self.under_draws
    }

    #[must_use]
    pub fn over_draws(&self) -> &[KittyDraw] {
        &self.over_draws
    }

    #[must_use]
    pub fn bind_group(&self, image_id: u32) -> Option<&wgpu::BindGroup> {
        self.textures.get(&image_id).map(|t| &t.bind_group)
    }

    #[must_use]
    pub fn total_draws(&self) -> usize {
        self.under_draws.len().saturating_add(self.over_draws.len())
    }
}

fn fingerprint_image(img: &KittyImage, len: usize) -> u64 {
    let mut hasher = FxHasher::default();
    img.id.hash(&mut hasher);
    img.width.hash(&mut hasher);
    img.height.hash(&mut hasher);
    len.hash(&mut hasher);
    // Hash all bytes for small textures or a strided sample for huge images.
    if let Some(slice) = img.rgba.get(..len) {
        if slice.len() <= 65_536 {
            slice.hash(&mut hasher);
        } else {
            let step = (slice.len() / 1024).max(1);
            for b in slice.iter().step_by(step) {
                b.hash(&mut hasher);
            }
        }
    }
    hasher.finish()
}
