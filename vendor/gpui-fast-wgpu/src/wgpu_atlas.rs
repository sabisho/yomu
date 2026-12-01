// Modified by Longbridge for gpui-fast.
// Modified for gpui-fast releases: adapted to wgpu =30.0.1.
use anyhow::{Context as _, Result};
use etagere::{BucketedAtlasAllocator, size2};
use gpui::{
    AtlasBackend, AtlasKey, AtlasState, AtlasTextureId, AtlasTextureKind, AtlasTextureList,
    AtlasTile, Bounds, DevicePixels, PlatformAtlas, Point, Size,
};
use parking_lot::Mutex;
use std::{borrow::Cow, ops, sync::Arc};

use crate::WgpuContext;

fn device_size_to_etagere(size: Size<DevicePixels>) -> etagere::Size {
    size2(size.width.0, size.height.0)
}

fn etagere_point_to_device(point: etagere::Point) -> Point<DevicePixels> {
    Point {
        x: DevicePixels(point.x),
        y: DevicePixels(point.y),
    }
}

pub struct WgpuAtlas(Mutex<AtlasState<WgpuAtlasTextures>>);

struct PendingUpload {
    id: AtlasTextureId,
    bounds: Bounds<DevicePixels>,
    data: Vec<u8>,
}

struct WgpuAtlasTextures {
    device: Arc<wgpu::Device>,
    queue: Arc<wgpu::Queue>,
    max_texture_size: u32,
    color_texture_format: wgpu::TextureFormat,
    storage: WgpuAtlasStorage,
    pending_uploads: Vec<PendingUpload>,
    pending_mipmaps: Vec<AtlasTextureId>,
    mipmap_generator: Option<MipmapGenerator>,
    next_texture_generation: u64,
}

pub struct WgpuTextureInfo {
    pub view: wgpu::TextureView,
    /// Distinguishes new textures that reuse an [`AtlasTextureId`].
    pub generation: u64,
    pub is_mipmapped: bool,
}

impl WgpuAtlas {
    pub fn new(
        device: Arc<wgpu::Device>,
        queue: Arc<wgpu::Queue>,
        color_texture_format: wgpu::TextureFormat,
    ) -> Self {
        Self::new_with_mipmap_support(device, queue, color_texture_format, true)
    }

    pub fn new_with_mipmap_support(
        device: Arc<wgpu::Device>,
        queue: Arc<wgpu::Queue>,
        color_texture_format: wgpu::TextureFormat,
        supports_render_attachment: bool,
    ) -> Self {
        let max_texture_size = device.limits().max_texture_dimension_2d;
        let mipmap_generator =
            MipmapGenerator::new(&device, color_texture_format, supports_render_attachment);
        WgpuAtlas(Mutex::new(AtlasState::new(WgpuAtlasTextures {
            device,
            queue,
            max_texture_size,
            color_texture_format,
            storage: WgpuAtlasStorage::default(),
            pending_uploads: Vec::new(),
            pending_mipmaps: Vec::new(),
            mipmap_generator,
            next_texture_generation: 0,
        })))
    }

    pub fn from_context(context: &WgpuContext) -> Self {
        Self::new_with_mipmap_support(
            context.device.clone(),
            context.queue.clone(),
            context.color_texture_format(),
            context.color_atlas_supports_render_attachment,
        )
    }

    pub fn before_frame(&self) {
        let mut lock = self.0.lock();
        lock.backend.flush_uploads();
    }

    /// Returns the view backing `id`, or `None` once every tile in it has been
    /// removed. A scene can still reference such a texture when a cached view
    /// replays a paint from before the image was dropped, so callers must skip
    /// those sprites rather than assume the texture exists.
    pub fn get_texture_info(&self, id: AtlasTextureId) -> Option<WgpuTextureInfo> {
        let lock = self.0.lock();
        let texture = lock.backend.storage.get(id)?;
        Some(WgpuTextureInfo {
            view: texture.view.clone(),
            generation: texture.generation,
            is_mipmapped: texture.mip_level_count > 1,
        })
    }

    /// Clears all cached textures and tiles, forcing them to be recreated.
    /// Use this for incremental recovery when the device is still valid.
    pub fn clear(&self) {
        self.0.lock().clear(|textures| {
            textures.storage = WgpuAtlasStorage::default();
            textures.pending_uploads.clear();
            textures.pending_mipmaps.clear();
        });
    }

    /// Handles device lost by clearing all textures and cached tiles.
    /// The atlas will lazily recreate textures as needed on subsequent frames.
    pub fn handle_device_lost(&self, context: &WgpuContext) {
        self.0.lock().clear(|textures| {
            textures.device = context.device.clone();
            textures.queue = context.queue.clone();
            textures.color_texture_format = context.color_texture_format();
            textures.storage = WgpuAtlasStorage::default();
            textures.pending_uploads.clear();
            textures.pending_mipmaps.clear();
            textures.mipmap_generator = MipmapGenerator::new(
                &context.device,
                context.color_texture_format(),
                context.color_atlas_supports_render_attachment,
            );
        });
    }
}

impl PlatformAtlas for WgpuAtlas {
    fn get_or_insert_with<'a>(
        &self,
        key: AtlasKey,
        build: &mut dyn FnMut() -> Result<Option<(Size<DevicePixels>, Cow<'a, [u8]>)>>,
    ) -> Result<Option<AtlasTile>> {
        self.0.lock().get_or_insert_with(key, build)
    }

    fn remove(&self, key: &AtlasKey) {
        self.0.lock().remove(key);
    }
}

impl AtlasBackend for WgpuAtlasTextures {
    fn insert(
        &mut self,
        kind: AtlasTextureKind,
        size: Size<DevicePixels>,
        bytes: &[u8],
    ) -> Result<AtlasTile> {
        let tile = self.allocate(size, kind).context("failed to allocate")?;
        self.upload_texture(tile.texture_id, tile.bounds, bytes);
        Ok(tile)
    }

    fn remove(&mut self, tile: AtlasTile) {
        let id = tile.texture_id;
        let Some(texture_slot) = self.storage[id.kind].textures.get_mut(id.index as usize) else {
            return;
        };

        if let Some(mut texture) = texture_slot.take() {
            texture.allocator.deallocate(tile.tile_id.into());
            texture.decrement_ref_count();
            if texture.is_unreferenced() {
                self.pending_uploads
                    .retain(|upload| upload.id != texture.id);
                self.pending_mipmaps
                    .retain(|pending_id| *pending_id != texture.id);
                self.storage[id.kind]
                    .free_list
                    .push(texture.id.index as usize);
            } else {
                *texture_slot = Some(texture);
            }
        }
    }
}

const STANDALONE_MIN_EDGE: i32 = 1024;
const STANDALONE_MIN_AREA: i64 = 1024 * 768;

fn is_standalone_polychrome(kind: AtlasTextureKind, size: Size<DevicePixels>) -> bool {
    kind == AtlasTextureKind::Polychrome
        && (size.width.0 >= STANDALONE_MIN_EDGE
            || size.height.0 >= STANDALONE_MIN_EDGE
            || (size.width.0 as i64 * size.height.0 as i64) >= STANDALONE_MIN_AREA)
}

impl WgpuAtlasTextures {
    fn allocate(
        &mut self,
        size: Size<DevicePixels>,
        texture_kind: AtlasTextureKind,
    ) -> Option<AtlasTile> {
        let standalone = is_standalone_polychrome(texture_kind, size);
        if !standalone {
            let textures = &mut self.storage[texture_kind];

            if let Some(tile) = textures
                .iter_mut()
                .rev()
                .filter(|texture| !texture.is_standalone)
                .find_map(|texture| texture.allocate(size))
            {
                return Some(tile);
            }
        }

        if !crate::fast::atlas::fits(size, self.max_texture_size) {
            return None;
        }
        let texture = self.push_texture(size, texture_kind, standalone);
        texture.allocate(size)
    }

    fn push_texture(
        &mut self,
        min_size: Size<DevicePixels>,
        kind: AtlasTextureKind,
        is_standalone: bool,
    ) -> &mut WgpuAtlasTexture {
        const DEFAULT_ATLAS_SIZE: Size<DevicePixels> = Size {
            width: DevicePixels(1024),
            height: DevicePixels(1024),
        };
        let max_texture_size = self.max_texture_size as i32;
        let max_atlas_size = Size {
            width: DevicePixels(max_texture_size),
            height: DevicePixels(max_texture_size),
        };

        let size = if is_standalone {
            min_size
        } else {
            min_size.min(&max_atlas_size).max(&DEFAULT_ATLAS_SIZE)
        };
        let format = match kind {
            AtlasTextureKind::Monochrome => wgpu::TextureFormat::R8Unorm,
            AtlasTextureKind::Subpixel | AtlasTextureKind::Polychrome => self.color_texture_format,
        };
        let should_mipmap = is_standalone
            && self.mipmap_generator.is_some()
            && format == self.color_texture_format
            && size.width.0.max(size.height.0) >= 1024
            && size.width.0.min(size.height.0) >= 256;
        let mip_level_count = if should_mipmap {
            (size.width.0.max(size.height.0) as u32).ilog2() + 1
        } else {
            1
        };
        let usage = if mip_level_count > 1 {
            wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::RENDER_ATTACHMENT
        } else {
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST
        };

        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(if is_standalone {
                "standalone_page"
            } else {
                "atlas"
            }),
            size: wgpu::Extent3d {
                width: size.width.0 as u32,
                height: size.height.0 as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        });

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

        let texture_list = &mut self.storage[kind];
        let index = texture_list.free_list.pop();
        let generation = self.next_texture_generation;
        self.next_texture_generation = self.next_texture_generation.wrapping_add(1);

        let atlas_texture = WgpuAtlasTexture {
            id: AtlasTextureId {
                index: index.unwrap_or(texture_list.textures.len()) as u32,
                kind,
            },
            generation,
            is_standalone,
            mip_level_count,
            allocator: BucketedAtlasAllocator::new(device_size_to_etagere(size)),
            format,
            texture,
            view,
            live_atlas_keys: 0,
        };

        if let Some(ix) = index {
            texture_list.textures[ix] = Some(atlas_texture);
            texture_list
                .textures
                .get_mut(ix)
                .and_then(|t| t.as_mut())
                .expect("texture must exist")
        } else {
            texture_list.textures.push(Some(atlas_texture));
            texture_list
                .textures
                .last_mut()
                .and_then(|t| t.as_mut())
                .expect("texture must exist")
        }
    }

    fn write_atlas_texture(
        queue: &wgpu::Queue,
        texture: &WgpuAtlasTexture,
        bounds: Bounds<DevicePixels>,
        data: &[u8],
    ) {
        let bytes_per_pixel = texture.bytes_per_pixel();
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture.texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: bounds.origin.x.0 as u32,
                    y: bounds.origin.y.0 as u32,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bounds.size.width.0 as u32 * bytes_per_pixel as u32),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: bounds.size.width.0 as u32,
                height: bounds.size.height.0 as u32,
                depth_or_array_layers: 1,
            },
        );
    }

    fn upload_texture(&mut self, id: AtlasTextureId, bounds: Bounds<DevicePixels>, bytes: &[u8]) {
        let Some(texture) = self.storage.get(id) else {
            return;
        };
        // When the atlas format already matches BGRA8 (or monochrome R8), pass the borrowed
        // slice straight to `wgpu::Queue::write_texture` to avoid an extra `bytes.to_vec()`
        // heap allocation and memcpy on the UI thread. (`wgpu` still performs its own internal
        // staging copy inside `write_texture`.)
        if texture.format != wgpu::TextureFormat::Rgba8Unorm {
            Self::write_atlas_texture(&self.queue, texture, bounds, bytes);
            if texture.mip_level_count > 1 && !self.pending_mipmaps.contains(&id) {
                self.pending_mipmaps.push(id);
            }
            return;
        }
        let data = swizzle_upload_data(bytes, texture.format);
        self.pending_uploads
            .push(PendingUpload { id, bounds, data });
    }

    fn flush_uploads(&mut self) {
        for upload in self.pending_uploads.drain(..) {
            let Some(texture) = self.storage.get(upload.id) else {
                continue;
            };
            Self::write_atlas_texture(&self.queue, texture, upload.bounds, &upload.data);
            if texture.mip_level_count > 1 && !self.pending_mipmaps.contains(&upload.id) {
                self.pending_mipmaps.push(upload.id);
            }
        }
        if self.pending_mipmaps.is_empty() {
            return;
        }
        let Some(generator) = &self.mipmap_generator else {
            self.pending_mipmaps.clear();
            return;
        };
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("standalone_mipmap_encoder"),
            });
        let mut encoded_any = false;
        for id in self.pending_mipmaps.drain(..) {
            let Some(texture) = self.storage.get(id) else {
                continue;
            };
            if texture.mip_level_count > 1 {
                generator.record_mipmaps(
                    &self.device,
                    &mut encoder,
                    &texture.texture,
                    texture.mip_level_count,
                );
                encoded_any = true;
            }
        }
        if encoded_any {
            self.queue.submit(Some(encoder.finish()));
        }
    }
}

#[derive(Default)]
struct WgpuAtlasStorage {
    monochrome_textures: AtlasTextureList<WgpuAtlasTexture>,
    subpixel_textures: AtlasTextureList<WgpuAtlasTexture>,
    polychrome_textures: AtlasTextureList<WgpuAtlasTexture>,
}

impl ops::Index<AtlasTextureKind> for WgpuAtlasStorage {
    type Output = AtlasTextureList<WgpuAtlasTexture>;
    fn index(&self, kind: AtlasTextureKind) -> &Self::Output {
        match kind {
            AtlasTextureKind::Monochrome => &self.monochrome_textures,
            AtlasTextureKind::Subpixel => &self.subpixel_textures,
            AtlasTextureKind::Polychrome => &self.polychrome_textures,
        }
    }
}

impl ops::IndexMut<AtlasTextureKind> for WgpuAtlasStorage {
    fn index_mut(&mut self, kind: AtlasTextureKind) -> &mut Self::Output {
        match kind {
            AtlasTextureKind::Monochrome => &mut self.monochrome_textures,
            AtlasTextureKind::Subpixel => &mut self.subpixel_textures,
            AtlasTextureKind::Polychrome => &mut self.polychrome_textures,
        }
    }
}

impl WgpuAtlasStorage {
    fn get(&self, id: AtlasTextureId) -> Option<&WgpuAtlasTexture> {
        self[id.kind]
            .textures
            .get(id.index as usize)
            .and_then(|t| t.as_ref())
    }
}

struct WgpuAtlasTexture {
    id: AtlasTextureId,
    generation: u64,
    is_standalone: bool,
    mip_level_count: u32,
    allocator: BucketedAtlasAllocator,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    format: wgpu::TextureFormat,
    live_atlas_keys: u32,
}

impl WgpuAtlasTexture {
    fn allocate(&mut self, size: Size<DevicePixels>) -> Option<AtlasTile> {
        let allocation = self.allocator.allocate(device_size_to_etagere(size))?;
        let tile = AtlasTile {
            texture_id: self.id,
            tile_id: allocation.id.into(),
            padding: 0,
            bounds: Bounds {
                origin: etagere_point_to_device(allocation.rectangle.min),
                size,
            },
        };
        self.live_atlas_keys += 1;
        Some(tile)
    }

    fn bytes_per_pixel(&self) -> u8 {
        match self.format {
            wgpu::TextureFormat::R8Unorm => 1,
            wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm => 4,
            _ => 4,
        }
    }

    fn decrement_ref_count(&mut self) {
        self.live_atlas_keys -= 1;
    }

    fn is_unreferenced(&self) -> bool {
        self.live_atlas_keys == 0
    }
}

struct MipmapGenerator {
    bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    pipeline: wgpu::RenderPipeline,
}

impl MipmapGenerator {
    fn supports_format(format: wgpu::TextureFormat) -> bool {
        matches!(
            format,
            wgpu::TextureFormat::Bgra8Unorm
                | wgpu::TextureFormat::Rgba8Unorm
                | wgpu::TextureFormat::Bgra8UnormSrgb
                | wgpu::TextureFormat::Rgba8UnormSrgb
        )
    }

    fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        supports_render_attachment: bool,
    ) -> Option<Self> {
        if !supports_render_attachment || !Self::supports_format(format) {
            return None;
        }
        const SHADER_SRC: &str = r#"
struct VertexOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VertexOut {
    var out: VertexOut;
    let x = f32((idx << 1u) & 2u);
    let y = f32(idx & 2u);
    out.pos = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    out.uv = vec2<f32>(x, y);
    return out;
}

@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var src_sampler: sampler;

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    return textureSampleLevel(src_tex, src_sampler, in.uv, 0.0);
}
"#;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("standalone_mipmap_shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(SHADER_SRC)),
        });
        let bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("standalone_mipmap_bgl"),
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
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("standalone_mipmap_layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("standalone_mipmap_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("standalone_mipmap_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        Some(Self {
            bind_group_layout,
            sampler,
            pipeline,
        })
    }

    fn record_mipmaps(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        texture: &wgpu::Texture,
        mip_level_count: u32,
    ) {
        for mip in 1..mip_level_count {
            let src_view = texture.create_view(&wgpu::TextureViewDescriptor {
                label: Some("mipmap_src"),
                base_mip_level: mip - 1,
                mip_level_count: Some(1),
                ..Default::default()
            });
            let dst_view = texture.create_view(&wgpu::TextureViewDescriptor {
                label: Some("mipmap_dst"),
                base_mip_level: mip,
                mip_level_count: Some(1),
                ..Default::default()
            });
            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("standalone_mipmap_bg"),
                layout: &self.bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&src_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("standalone_mipmap_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &dst_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

fn swizzle_upload_data(bytes: &[u8], format: wgpu::TextureFormat) -> Vec<u8> {
    match format {
        wgpu::TextureFormat::Rgba8Unorm => {
            let mut data = bytes.to_vec();
            for pixel in data.chunks_exact_mut(4) {
                pixel.swap(0, 2);
            }
            data
        }
        _ => bytes.to_vec(),
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;
    use gpui::block_on;
    use gpui::{ImageId, RenderImageParams};
    use std::sync::Arc;

    fn test_device_and_queue() -> anyhow::Result<(Arc<wgpu::Device>, Arc<wgpu::Queue>)> {
        block_on(async {
            let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
                backends: wgpu::Backends::all(),
                flags: wgpu::InstanceFlags::default(),
                backend_options: wgpu::BackendOptions::default(),
                memory_budget_thresholds: wgpu::MemoryBudgetThresholds::default(),
                display: None,
            });
            let adapter = instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::LowPower,
                    compatible_surface: None,
                    force_fallback_adapter: false,
                    apply_limit_buckets: false,
                })
                .await
                .map_err(|error| anyhow::anyhow!("failed to request adapter: {error}"))?;
            let (device, queue) = adapter
                .request_device(&wgpu::DeviceDescriptor {
                    label: Some("wgpu_atlas_test_device"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::downlevel_defaults()
                        .using_resolution(adapter.limits())
                        .using_alignment(adapter.limits()),
                    memory_hints: wgpu::MemoryHints::MemoryUsage,
                    trace: wgpu::Trace::Off,
                    experimental_features: wgpu::ExperimentalFeatures::disabled(),
                })
                .await
                .map_err(|error| anyhow::anyhow!("failed to request device: {error}"))?;
            Ok((Arc::new(device), Arc::new(queue)))
        })
    }

    #[test]
    fn before_frame_skips_uploads_for_removed_texture() -> anyhow::Result<()> {
        let (device, queue) = test_device_and_queue()?;

        let atlas = WgpuAtlas::new(device, queue, wgpu::TextureFormat::Bgra8Unorm);
        let key = AtlasKey::Image(RenderImageParams {
            image_id: ImageId(1),
            frame_index: 0,
        });
        let size = Size {
            width: DevicePixels(1),
            height: DevicePixels(1),
        };
        let mut build = || Ok(Some((size, Cow::Owned(vec![0, 0, 0, 255]))));

        // Regression test: before the fix, this panicked in flush_uploads
        atlas
            .get_or_insert_with(key.clone(), &mut build)?
            .expect("tile should be created");
        atlas.remove(&key);
        atlas.before_frame();
        Ok(())
    }

    #[test]
    fn remove_deallocates_tile_space_for_reuse() -> anyhow::Result<()> {
        let (device, queue) = test_device_and_queue()?;
        let atlas = WgpuAtlas::new(device, queue, wgpu::TextureFormat::Bgra8Unorm);

        let small = Size {
            width: DevicePixels(64),
            height: DevicePixels(64),
        };
        let big = Size {
            width: DevicePixels(700),
            height: DevicePixels(700),
        };

        let make_key = |image_id: usize| {
            AtlasKey::Image(RenderImageParams {
                image_id: ImageId(image_id),
                frame_index: 0,
            })
        };
        let insert = |key: AtlasKey, size: Size<DevicePixels>| {
            let byte_count = (size.width.0 as usize) * (size.height.0 as usize) * 4;
            atlas
                .get_or_insert_with(key, &mut || {
                    Ok(Some((size, Cow::Owned(vec![0u8; byte_count]))))
                })
                .expect("allocation should succeed")
                .expect("callback returns Some")
        };

        let keeper_key = make_key(1);
        let big_key_a = make_key(2);
        let big_key_b = make_key(3);

        let keeper_tile = insert(keeper_key, small);
        let tile_a = insert(big_key_a.clone(), big);
        assert_eq!(keeper_tile.texture_id, tile_a.texture_id);

        atlas.remove(&big_key_a);
        let tile_b = insert(big_key_b, big);
        assert_eq!(tile_b.texture_id, keeper_tile.texture_id);
        Ok(())
    }

    #[test]
    fn reused_texture_id_has_new_generation() -> anyhow::Result<()> {
        let (device, queue) = test_device_and_queue()?;
        let atlas = WgpuAtlas::new(device, queue, wgpu::TextureFormat::Bgra8Unorm);
        let size = Size {
            width: DevicePixels(700),
            height: DevicePixels(700),
        };
        let make_key = |image_id| {
            AtlasKey::Image(RenderImageParams {
                image_id: ImageId(image_id),
                frame_index: 0,
            })
        };
        let insert = |key: AtlasKey| {
            atlas
                .get_or_insert_with(key, &mut || {
                    Ok(Some((
                        size,
                        Cow::Owned(vec![0; size.width.0 as usize * size.height.0 as usize * 4]),
                    )))
                })
                .expect("allocation should succeed")
                .expect("callback returns Some")
        };

        let first_key = make_key(1);
        let first_tile = insert(first_key.clone());
        let first_generation = atlas
            .get_texture_info(first_tile.texture_id)
            .context("first texture should exist")?
            .generation;
        atlas.remove(&first_key);
        assert!(atlas.get_texture_info(first_tile.texture_id).is_none());

        let second_tile = insert(make_key(2));
        let second_generation = atlas
            .get_texture_info(second_tile.texture_id)
            .context("second texture should exist")?
            .generation;

        assert_eq!(second_tile.texture_id, first_tile.texture_id);
        assert_ne!(second_generation, first_generation);
        Ok(())
    }

    #[test]
    fn bgra_upload_skips_pending_upload_allocation() -> anyhow::Result<()> {
        let (device, queue) = test_device_and_queue()?;
        let atlas = WgpuAtlas::new(device, queue, wgpu::TextureFormat::Bgra8Unorm);
        let key = AtlasKey::Image(RenderImageParams {
            image_id: ImageId(77),
            frame_index: 0,
        });
        let size = Size {
            width: DevicePixels(64),
            height: DevicePixels(64),
        };
        let buf = vec![0x42u8; 64 * 64 * 4];
        atlas
            .get_or_insert_with(key, &mut || Ok(Some((size, Cow::Borrowed(&buf)))))?
            .expect("tile should be created");
        assert!(
            atlas.0.lock().backend.pending_uploads.is_empty(),
            "Bgra8Unorm upload should pass borrowed bytes directly to wgpu::Queue::write_texture"
        );
        Ok(())
    }

    #[test]
    fn swizzle_upload_data_preserves_bgra_uploads() {
        let input = vec![0x10, 0x20, 0x30, 0x40];
        assert_eq!(
            swizzle_upload_data(&input, wgpu::TextureFormat::Bgra8Unorm),
            input
        );
    }

    #[test]
    fn swizzle_upload_data_converts_bgra_to_rgba() {
        let input = vec![0x10, 0x20, 0x30, 0x40, 0xAA, 0xBB, 0xCC, 0xDD];
        assert_eq!(
            swizzle_upload_data(&input, wgpu::TextureFormat::Rgba8Unorm),
            vec![0x30, 0x20, 0x10, 0x40, 0xCC, 0xBB, 0xAA, 0xDD]
        );
    }

    #[test]
    fn standalone_polychrome_textures_isolate_large_pages_and_free_immediately() -> anyhow::Result<()>
    {
        let (device, queue) = test_device_and_queue()?;
        let atlas = WgpuAtlas::new(device, queue, wgpu::TextureFormat::Bgra8Unorm);

        let cover_size = Size {
            width: DevicePixels(400),
            height: DevicePixels(600),
        };
        let cover_buf = vec![0x11u8; 400 * 600 * 4];
        let cover_tile = atlas
            .get_or_insert_with(
                AtlasKey::Image(RenderImageParams {
                    image_id: ImageId(1),
                    frame_index: 0,
                }),
                &mut || Ok(Some((cover_size, Cow::Borrowed(&cover_buf)))),
            )?
            .expect("cover tile");

        let page_size = Size {
            width: DevicePixels(1365),
            height: DevicePixels(2048),
        };
        let page_buf = vec![0x22u8; 1365 * 2048 * 4];
        let page_key = AtlasKey::Image(RenderImageParams {
            image_id: ImageId(2),
            frame_index: 0,
        });
        let page_tile = atlas
            .get_or_insert_with(page_key.clone(), &mut || {
                Ok(Some((page_size, Cow::Borrowed(&page_buf))))
            })?
            .expect("page tile");

        assert_ne!(cover_tile.texture_id, page_tile.texture_id);
        assert_eq!(page_tile.bounds.origin, Point::default());
        assert_eq!(page_tile.bounds.size, page_size);
        {
            let lock = atlas.0.lock();
            let page_tex = lock
                .backend
                .storage
                .get(page_tile.texture_id)
                .expect("standalone texture");
            assert!(page_tex.is_standalone);
            assert_eq!(page_tex.texture.width(), 1365);
            assert_eq!(page_tex.texture.height(), 2048);
            assert_eq!(page_tex.mip_level_count, 12);
        }
        assert!(
            atlas
                .get_texture_info(page_tile.texture_id)
                .expect("page info")
                .is_mipmapped
        );
        assert!(
            !atlas
                .get_texture_info(cover_tile.texture_id)
                .expect("cover info")
                .is_mipmapped
        );
        atlas.before_frame();
        assert!(atlas.0.lock().backend.pending_mipmaps.is_empty());

        // Removing the standalone page frees its GPU texture immediately, even though cover_tile is still live.
        atlas.remove(&page_key);
        assert!(atlas.get_texture_info(page_tile.texture_id).is_none());
        assert!(atlas.get_texture_info(cover_tile.texture_id).is_some());
        Ok(())
    }

    #[test]
    fn standalone_remove_while_mipmaps_pending_cleans_up_and_before_frame_survives()
    -> anyhow::Result<()> {
        let (device, queue) = test_device_and_queue()?;
        let atlas = WgpuAtlas::new(device, queue, wgpu::TextureFormat::Bgra8Unorm);

        let page_size = Size {
            width: DevicePixels(1024),
            height: DevicePixels(1536),
        };
        let page_buf = vec![0x33u8; 1024 * 1536 * 4];
        let page_key = AtlasKey::Image(RenderImageParams {
            image_id: ImageId(501),
            frame_index: 0,
        });
        let tile = atlas
            .get_or_insert_with(page_key.clone(), &mut || {
                Ok(Some((page_size, Cow::Borrowed(&page_buf))))
            })?
            .expect("standalone tile");
        assert!(!atlas.0.lock().backend.pending_mipmaps.is_empty());

        // Remove before `before_frame()` runs: pending mipmaps must be purged cleanly.
        atlas.remove(&page_key);
        assert!(atlas.0.lock().backend.pending_mipmaps.is_empty());
        assert!(atlas.get_texture_info(tile.texture_id).is_none());

        // `before_frame()` must remain a safe no-op.
        atlas.before_frame();
        assert!(atlas.0.lock().backend.pending_mipmaps.is_empty());
        Ok(())
    }

    #[test]
    fn standalone_unsupported_format_falls_back_to_non_mipmapped() -> anyhow::Result<()> {
        let (device, queue) = test_device_and_queue()?;
        let atlas = WgpuAtlas::new(device, queue, wgpu::TextureFormat::Rgba16Float);

        let page_size = Size {
            width: DevicePixels(1024),
            height: DevicePixels(1024),
        };
        let page_buf = vec![0x44u8; 1024 * 1024 * 4];
        let page_key = AtlasKey::Image(RenderImageParams {
            image_id: ImageId(502),
            frame_index: 0,
        });
        let tile = atlas
            .get_or_insert_with(page_key.clone(), &mut || {
                Ok(Some((page_size, Cow::Borrowed(&page_buf))))
            })?
            .expect("standalone tile");
        let info = atlas.get_texture_info(tile.texture_id).expect("info");
        assert!(!info.is_mipmapped);
        assert!(atlas.0.lock().backend.pending_mipmaps.is_empty());
        atlas.before_frame();
        atlas.remove(&page_key);
        Ok(())
    }

    #[test]
    fn standalone_device_loss_clears_pending_mipmaps_and_recreates() -> anyhow::Result<()> {
        let (device, queue) = test_device_and_queue()?;
        let context = WgpuContext {
            device: device.clone(),
            queue: queue.clone(),
            instance: wgpu::Instance::new(wgpu::InstanceDescriptor {
                backends: wgpu::Backends::all(),
                flags: wgpu::InstanceFlags::default(),
                backend_options: wgpu::BackendOptions::default(),
                memory_budget_thresholds: wgpu::MemoryBudgetThresholds::default(),
                display: None,
            }),
            adapter: None,
            color_texture_format: wgpu::TextureFormat::Bgra8Unorm,
        };
        let atlas = WgpuAtlas::from_context(&context);

        let page_size = Size {
            width: DevicePixels(1024),
            height: DevicePixels(1024),
        };
        let page_buf = vec![0x55u8; 1024 * 1024 * 4];
        let page_key = AtlasKey::Image(RenderImageParams {
            image_id: ImageId(503),
            frame_index: 0,
        });
        let tile = atlas
            .get_or_insert_with(page_key.clone(), &mut || {
                Ok(Some((page_size, Cow::Borrowed(&page_buf))))
            })?
            .expect("tile");
        assert!(!atlas.0.lock().backend.pending_mipmaps.is_empty());

        atlas.handle_device_lost(&context);
        assert!(atlas.0.lock().backend.pending_mipmaps.is_empty());
        assert!(atlas.get_texture_info(tile.texture_id).is_none());

        // Lazy recreation on next frame succeeds.
        let recreated = atlas
            .get_or_insert_with(page_key.clone(), &mut || {
                Ok(Some((page_size, Cow::Borrowed(&page_buf))))
            })?
            .expect("recreated tile");
        assert!(
            atlas
                .get_texture_info(recreated.texture_id)
                .expect("info")
                .is_mipmapped
        );
        atlas.before_frame();
        assert!(atlas.0.lock().backend.pending_mipmaps.is_empty());
        atlas.remove(&page_key);
        Ok(())
    }

    #[test]
    fn mipmap_generator_disabled_without_render_attachment() -> anyhow::Result<()> {
        let (device, _queue) = test_device_and_queue()?;
        assert!(
            MipmapGenerator::new(&device, wgpu::TextureFormat::Bgra8Unorm, false).is_none(),
            "Bgra8Unorm must not create a MipmapGenerator when RENDER_ATTACHMENT is unsupported"
        );
        assert!(
            MipmapGenerator::new(&device, wgpu::TextureFormat::Rgba8Unorm, false).is_none(),
            "Rgba8Unorm must not create a MipmapGenerator when RENDER_ATTACHMENT is unsupported"
        );
        Ok(())
    }

    #[test]
    fn standalone_without_render_attachment_disables_mipmaps_and_render_attachment_usage()
    -> anyhow::Result<()> {
        let (device, queue) = test_device_and_queue()?;
        let atlas = WgpuAtlas::new_with_mipmap_support(
            device,
            queue,
            wgpu::TextureFormat::Bgra8Unorm,
            false,
        );
        assert!(atlas.0.lock().backend.mipmap_generator.is_none());

        let page_size = Size {
            width: DevicePixels(1024),
            height: DevicePixels(1536),
        };
        let page_buf = vec![0x66u8; 1024 * 1536 * 4];
        let page_key = AtlasKey::Image(RenderImageParams {
            image_id: ImageId(504),
            frame_index: 0,
        });
        let tile = atlas
            .get_or_insert_with(page_key.clone(), &mut || {
                Ok(Some((page_size, Cow::Borrowed(&page_buf))))
            })?
            .expect("standalone tile");

        {
            let lock = atlas.0.lock();
            let page_tex = lock
                .backend
                .storage
                .get(tile.texture_id)
                .expect("standalone texture");
            assert!(page_tex.is_standalone);
            assert_eq!(page_tex.mip_level_count, 1);
            assert!(
                !page_tex
                    .texture
                    .usage()
                    .contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
            );
            assert!(lock.backend.pending_mipmaps.is_empty());
        }
        assert!(
            !atlas
                .get_texture_info(tile.texture_id)
                .expect("info")
                .is_mipmapped
        );
        atlas.before_frame();
        atlas.remove(&page_key);
        Ok(())
    }
}
