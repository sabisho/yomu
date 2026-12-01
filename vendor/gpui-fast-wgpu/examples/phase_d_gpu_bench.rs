use gpui::{AtlasKey, DevicePixels, ImageId, PlatformAtlas, RenderImageParams, Size};
use gpui_wgpu::WgpuAtlas;
use image::imageops::FilterType;
use std::borrow::Cow;
use std::sync::Arc;
use std::time::Instant;

fn block_on<F: std::future::Future>(fut: F) -> F::Output {
    let waker = std::task::Waker::noop();
    let mut cx = std::task::Context::from_waker(waker);
    let mut fut = std::pin::pin!(fut);
    loop {
        match fut.as_mut().poll(&mut cx) {
            std::task::Poll::Ready(v) => return v,
            std::task::Poll::Pending => std::thread::yield_now(),
        }
    }
}

fn create_gpu() -> (wgpu::AdapterInfo, Arc<wgpu::Device>, Arc<wgpu::Queue>) {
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
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })
            .await
            .expect("adapter");
        let info = adapter.get_info();
        let limits = adapter.limits();
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("phase_d1_bench_device"),
                required_features: wgpu::Features::empty(),
                required_limits: limits,
                experimental_features: wgpu::ExperimentalFeatures::disabled(),
                memory_hints: wgpu::MemoryHints::Performance,
                trace: wgpu::Trace::Off,
            })
            .await
            .expect("device");
        (info, Arc::new(device), Arc::new(queue))
    })
}

fn make_composite_manga_page(w: u32, h: u32) -> Vec<u8> {
    let mut bgra = vec![255u8; (w * h * 4) as usize];
    let half_w = w / 2;
    let third_h = h / 3;
    for y in 0..h {
        for x in 0..w {
            let idx = ((y * w + x) * 4) as usize;
            let region_x = x >= half_w;
            let region_y = y / third_h;
            let (r, g, b) = match (region_y, region_x) {
                (0, false) => {
                    let v = if (x + y) % 2 == 0 { 240 } else { 16 };
                    (v, v, v)
                }
                (0, true) => {
                    let v = if x % 2 == 0 && y % 2 == 0 { 20 } else { 245 };
                    (v, v, v)
                }
                (1, false) => {
                    let lx = (x % 64) as i32 - 32;
                    let ly = (y % 64) as i32 - 32;
                    let on_diag = (x as i32 - y as i32).rem_euclid(29) <= 1;
                    let on_ring = (((lx * lx + ly * ly) as f32).sqrt() - 20.0).abs() < 1.0;
                    let v = if on_diag || on_ring { 12 } else { 248 };
                    (v, v, v)
                }
                (1, true) => {
                    let cx = x % 12;
                    let cy = y % 14;
                    let stroke = (cy == 2 && (2..10).contains(&cx))
                        || (cx == 5 && (2..12).contains(&cy))
                        || (cy == 7 && (3..9).contains(&cx))
                        || ((cx as i32 - cy as i32 + 2) == 0 && (4..11).contains(&cy));
                    let v = if stroke { 15 } else { 250 };
                    (v, v, v)
                }
                (2, false) => {
                    let grad = ((x * 220) / half_w.max(1)) as u8;
                    let grain = (((x * 13 + y * 29) % 11) as i32) - 5;
                    let v = (grad as i32 + grain).clamp(8, 248) as u8;
                    (v, v, v)
                }
                (_, true) => {
                    let r = ((x - half_w) * 255 / half_w.max(1)) as u8;
                    let g = (((y - 2 * third_h) * 255) / third_h.max(1)) as u8;
                    let b = if (x / 16 + y / 16) % 2 == 0 { 210 } else { 60 };
                    (r, g, b)
                }
                _ => (255, 255, 255),
            };
            bgra[idx] = b;
            bgra[idx + 1] = g;
            bgra[idx + 2] = r;
            bgra[idx + 3] = 255;
        }
    }
    bgra
}

fn bgra_to_rgba(bgra: &[u8]) -> Vec<u8> {
    let mut rgba = vec![0u8; bgra.len()];
    for (dst, src) in rgba.chunks_exact_mut(4).zip(bgra.chunks_exact(4)) {
        dst[0] = src[2];
        dst[1] = src[1];
        dst[2] = src[0];
        dst[3] = src[3];
    }
    rgba
}

/// Independent high-order reference using `image::imageops::Lanczos3` (and bilinear for 200% crop).
fn independent_reference(src_bgra: &[u8], sw: u32, sh: u32, dw: u32, dh: u32, crop_2x: bool) -> Vec<u8> {
    if crop_2x {
        let cropped = image::RgbaImage::from_raw(sw, sh, bgra_to_rgba(src_bgra)).unwrap();
        let sub = image::imageops::crop_imm(&cropped, 0, 0, dw / 2, dh / 2).to_image();
        let resized = image::imageops::resize(&sub, dw, dh, FilterType::Triangle);
        return bgra_to_rgba(resized.as_raw());
    }
    let rgba = image::RgbaImage::from_raw(sw, sh, bgra_to_rgba(src_bgra)).unwrap();
    let resized = image::imageops::resize(&rgba, dw, dh, FilterType::Lanczos3);
    bgra_to_rgba(resized.as_raw())
}

/// Standard 8x8 local-windowed SSIM + RGB PSNR + RGB MAE over a sub-rectangle `(x0..x1, y0..y1)`.
fn region_metrics(a: &[u8], b: &[u8], w: u32, x0: u32, y0: u32, x1: u32, y1: u32) -> (f64, f64, f64) {
    let mut mse = 0.0f64;
    let mut mae = 0.0f64;
    let mut count = 0.0f64;
    for y in y0..y1 {
        for x in x0..x1 {
            let i = ((y * w + x) * 4) as usize;
            for c in 0..3 {
                let d = a[i + c] as f64 - b[i + c] as f64;
                mse += d * d;
                mae += d.abs();
            }
            count += 1.0;
        }
    }
    mse /= count * 3.0;
    mae /= count * 3.0;
    let psnr = if mse <= 1e-12 {
        99.99
    } else {
        10.0 * ((255.0 * 255.0) / mse).log10()
    };

    let c1 = (0.01 * 255.0_f64).powi(2);
    let c2 = (0.03 * 255.0_f64).powi(2);
    let mut ssim_sum = 0.0f64;
    let mut windows = 0u64;
    let win = 8u32;
    let mut wy = y0;
    while wy + win <= y1 {
        let mut wx = x0;
        while wx + win <= x1 {
            let mut sa = 0.0;
            let mut sb = 0.0;
            let mut saa = 0.0;
            let mut sbb = 0.0;
            let mut sab = 0.0;
            let wn = (win * win) as f64;
            for dy in 0..win {
                for dx in 0..win {
                    let i = (((wy + dy) * w + (wx + dx)) * 4) as usize;
                    let la = 0.299 * a[i + 2] as f64 + 0.587 * a[i + 1] as f64 + 0.114 * a[i] as f64;
                    let lb = 0.299 * b[i + 2] as f64 + 0.587 * b[i + 1] as f64 + 0.114 * b[i] as f64;
                    sa += la;
                    sb += lb;
                    saa += la * la;
                    sbb += lb * lb;
                    sab += la * lb;
                }
            }
            let mu_a = sa / wn;
            let mu_b = sb / wn;
            let var_a = (saa / wn - mu_a * mu_a).max(0.0);
            let var_b = (sbb / wn - mu_b * mu_b).max(0.0);
            let cov = sab / wn - mu_a * mu_b;
            ssim_sum += ((2.0 * mu_a * mu_b + c1) * (2.0 * cov + c2))
                / ((mu_a * mu_a + mu_b * mu_b + c1) * (var_a + var_b + c2));
            windows += 1;
            wx += 4;
        }
        wy += 4;
    }
    let ssim = if windows > 0 { ssim_sum / windows as f64 } else { 1.0 };
    (psnr, ssim, mae)
}

fn gpu_render_sample(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    src_view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
    dst_w: u32,
    dst_h: u32,
    uv_max: (f32, f32),
) -> (Vec<u8>, f64, f64) {
    let shader_src = format!(
        r#"
struct VOut {{ @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> }};
@vertex fn vs(@builtin(vertex_index) idx: u32) -> VOut {{
    var out: VOut;
    let x = f32((idx << 1u) & 2u);
    let y = f32(idx & 2u);
    out.pos = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    out.uv = vec2<f32>(x * {uv_x:.6}, y * {uv_y:.6});
    return out;
}}
@group(0) @binding(0) var t: texture_2d<f32>;
@group(0) @binding(1) var s: sampler;
@fragment fn fs(in: VOut) -> @location(0) vec4<f32> {{
    return textureSample(t, s, in.uv);
}}
"#,
        uv_x = uv_max.0,
        uv_y = uv_max.1
    );
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: None,
        source: wgpu::ShaderSource::Wgsl(Cow::Owned(shader_src)),
    });
    let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: None,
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
    let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: None,
        bind_group_layouts: &[Some(&bgl)],
        immediate_size: 0,
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: None,
        layout: Some(&pl),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs"),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Bgra8Unorm,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    });
    let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(src_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    });
    let dst_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: dst_w,
            height: dst_h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Bgra8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let dst_view = dst_tex.create_view(&Default::default());

    let t0 = Instant::now();
    let mut enc = device.create_command_encoder(&Default::default());
    {
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &dst_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bg, &[]);
        pass.draw(0..3, 0..1);
    }
    let aligned_bpr = (dst_w * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let read_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (aligned_bpr * dst_h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &dst_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &read_buf,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(aligned_bpr),
                rows_per_image: None,
            },
        },
        wgpu::Extent3d {
            width: dst_w,
            height: dst_h,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(Some(enc.finish()));
    let submit_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let _ = device.poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: None,
    });
    let total_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let slice = read_buf.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    let _ = device.poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: None,
    });
    let mapped = slice.get_mapped_range().expect("mapped");
    let mut pixels = vec![0u8; (dst_w * dst_h * 4) as usize];
    for y in 0..dst_h as usize {
        let src_row = &mapped[y * aligned_bpr as usize..y * aligned_bpr as usize + (dst_w * 4) as usize];
        let dst_row = &mut pixels[y * (dst_w * 4) as usize..(y + 1) * (dst_w * 4) as usize];
        dst_row.copy_from_slice(src_row);
    }
    (pixels, submit_ms, total_ms)
}

fn main() {
    let (info, device, queue) = create_gpu();
    let max_dim = device.limits().max_texture_dimension_2d;
    println!(
        "GPU: {} | Backend: {:?} | Type: {:?} | max_texture_dimension_2d: {}",
        info.name, info.backend, info.device_type, max_dim
    );

    // Part 1: Separate Scheduling Breakdown for 2048, 4096, 6144, 8192
    println!("\n=== PART 1: Large-Texture Scheduling Breakdown (CPU Submit vs GPU Completion) ===");
    let atlas = WgpuAtlas::new(device.clone(), queue.clone(), wgpu::TextureFormat::Bgra8Unorm);
    let trilinear_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        ..Default::default()
    });
    for dim in [2048u32, 4096, 6144, 8192] {
        if dim > max_dim {
            println!("{dim}x{dim}: SKIPPED (exceeds max_texture_dimension_2d={max_dim})");
            continue;
        }
        let buf = vec![0x7fu8; (dim * dim * 4) as usize];

        // A. Raw Texture Creation + write_texture (separate from mipmap)
        let t_create = Instant::now();
        let raw_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("raw_sched"),
            size: wgpu::Extent3d {
                width: dim,
                height: dim,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Bgra8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let create_ms = t_create.elapsed().as_secs_f64() * 1000.0;
        let t_write = Instant::now();
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &raw_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &buf,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(dim * 4),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: dim,
                height: dim,
                depth_or_array_layers: 1,
            },
        );
        let write_submit_ms = t_write.elapsed().as_secs_f64() * 1000.0;
        queue.submit(std::iter::empty());
        let t_wwait = Instant::now();
        let _ = device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: None,
        });
        let write_wait_ms = t_wwait.elapsed().as_secs_f64() * 1000.0;
        drop(raw_tex);

        // B. WgpuAtlas Standalone + Mipmap (separate CPU encode+submit vs GPU wait)
        let key = AtlasKey::Image(RenderImageParams {
            image_id: ImageId(dim as usize),
            frame_index: 0,
        });
        let size = Size {
            width: DevicePixels(dim as i32),
            height: DevicePixels(dim as i32),
        };
        let t_ins = Instant::now();
        let tile = atlas
            .get_or_insert_with(key.clone(), &mut || Ok(Some((size, Cow::Borrowed(&buf)))))
            .expect("insert")
            .expect("tile");
        let atlas_ins_ms = t_ins.elapsed().as_secs_f64() * 1000.0;

        let t_mip_cpu = Instant::now();
        atlas.before_frame();
        let mip_encode_submit_ms = t_mip_cpu.elapsed().as_secs_f64() * 1000.0;

        let t_mip_wait = Instant::now();
        let _ = device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: None,
        });
        let mip_gpu_wait_ms = t_mip_wait.elapsed().as_secs_f64() * 1000.0;

        let view = atlas.get_texture_info(tile.texture_id).unwrap().view;
        let (_px, draw_submit_ms, draw_total_ms) =
            gpu_render_sample(&device, &queue, &view, &trilinear_sampler, 512, 512, (1.0, 1.0));
        atlas.remove(&key);

        println!(
            "{dim}x{dim}: create={create_ms:.2}ms | write_cpu={write_submit_ms:.2}ms | write_wait={write_wait_ms:.2}ms | atlas_ins={atlas_ins_ms:.2}ms | mip_cpu_submit={mip_encode_submit_ms:.2}ms | mip_gpu_wait={mip_gpu_wait_ms:.2}ms | first_frame_cpu={draw_submit_ms:.2}ms (gpu={draw_total_ms:.2}ms)"
        );
    }

    // Part 2: Independent Lanczos3 Reference + 8x8 Local SSIM + Per-Pattern Breakdown
    println!("\n=== PART 2: Independent Lanczos3 Reference & 8x8 SSIM (1536x2304 Manga Page) ===");
    let (pw, ph) = (1536u32, 2304u32);
    let page_bgra = make_composite_manga_page(pw, ph);
    let atlas_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });

    let mip_key = AtlasKey::Image(RenderImageParams {
        image_id: ImageId(9001),
        frame_index: 0,
    });
    let mip_tile = atlas
        .get_or_insert_with(mip_key.clone(), &mut || {
            Ok(Some((
                Size {
                    width: DevicePixels(pw as i32),
                    height: DevicePixels(ph as i32),
                },
                Cow::Borrowed(&page_bgra),
            )))
        })
        .unwrap()
        .unwrap();
    atlas.before_frame();
    let mip_view = atlas.get_texture_info(mip_tile.texture_id).unwrap().view;

    let nomip_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("nomip_standalone"),
        size: wgpu::Extent3d {
            width: pw,
            height: ph,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Bgra8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &nomip_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &page_bgra,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(pw * 4),
            rows_per_image: None,
        },
        wgpu::Extent3d {
            width: pw,
            height: ph,
            depth_or_array_layers: 1,
        },
    );
    let nomip_view = nomip_tex.create_view(&Default::default());

    let scales: [(&str, u32, u32, (f32, f32), bool); 6] = [
        ("Fit(38%)", 584, 876, (1.0, 1.0), false),
        ("50%", 768, 1152, (1.0, 1.0), false),
        ("33%", 507, 760, (1.0, 1.0), false),
        ("25%", 384, 576, (1.0, 1.0), false),
        ("100%", 1536, 2304, (1.0, 1.0), false),
        ("Zoom(200%)", 1024, 1024, (512.0 / pw as f32, 512.0 / ph as f32), true),
    ];

    for (label, dw, dh, uv_max, is_zoom) in scales {
        let reference = independent_reference(&page_bgra, pw, ph, dw, dh, is_zoom);
        let (lin_px, _, lin_ms) = gpu_render_sample(&device, &queue, &nomip_view, &atlas_sampler, dw, dh, uv_max);
        let (mip_px, _, mip_ms) = gpu_render_sample(&device, &queue, &mip_view, &trilinear_sampler, dw, dh, uv_max);
        let (l_psnr, l_ssim, l_mae) = region_metrics(&lin_px, &reference, dw, 0, 0, dw, dh);
        let (m_psnr, m_ssim, m_mae) = region_metrics(&mip_px, &reference, dw, 0, 0, dw, dh);
        println!(
            "{label:10} ({dw}x{dh}): Linear(mip=1) PSNR={l_psnr:5.2}dB SSIM={l_ssim:.4} MAE={l_mae:5.2} ({lin_ms:.2}ms) | Mip+Tri PSNR={m_psnr:5.2}dB SSIM={m_ssim:.4} MAE={m_mae:5.2} ({mip_ms:.2}ms)"
        );
        if label == "33%" {
            let hw = dw / 2;
            let th = dh / 3;
            let regions = [
                ("  1px Screentone", 0, 0, hw, th),
                ("  25% Dot Pattern", hw, 0, dw, th),
                ("  Thin Line Art", 0, th, hw, 2 * th),
                ("  Small Text", hw, th, dw, 2 * th),
                ("  Grayscale Scan", 0, 2 * th, hw, dh),
                ("  Color Panel", hw, 2 * th, dw, dh),
            ];
            for (rname, x0, y0, x1, y1) in regions {
                let (lp, ls, lm) = region_metrics(&lin_px, &reference, dw, x0, y0, x1, y1);
                let (mp, ms, mm) = region_metrics(&mip_px, &reference, dw, x0, y0, x1, y1);
                println!(
                    "{rname:18}: Linear={lp:5.2}dB/{ls:.4}/{lm:4.1} | Mip+Tri={mp:5.2}dB/{ms:.4}/{mm:4.1}"
                );
            }
        }
    }
    atlas.remove(&mip_key);
}
