//! wgpu-Grundgerüst: ein Gerät, mehrere Fenster.

use std::sync::Arc;

use winit::window::Window;

use crate::ambient::{FIELD_H, FIELD_W, Mask};
use crate::vlc::Frame;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct AmbientUniform {
    pub origin: [f32; 2],
    pub size: [f32; 2],
    pub src_min: [f32; 2],
    pub src_max: [f32; 2],
    pub gap: f32,
    pub reach: f32,
    pub strength: f32,
    pub fade: f32,
    pub digit: u32,
    pub padding: u32,
    pub scale: [f32; 2],
    pub warp: [f32; 4],
    pub crop: [f32; 4],
    /// Cinema Mode: Lage des ganzen Videobilds (x, y, Breite, Höhe).
    pub frame: [f32; 4],
}

pub struct Surface {
    pub window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    pub config: wgpu::SurfaceConfiguration,
}

struct Texture {
    texture: wgpu::Texture,
    bind: wgpu::BindGroup,
}

pub struct Gpu {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub format: wgpu::TextureFormat,
    sampler: wgpu::Sampler,
    texture_layout: wgpu::BindGroupLayout,
    uniform_layout: wgpu::BindGroupLayout,
    video_pipeline: wgpu::RenderPipeline,
    ambient_pipeline: wgpu::RenderPipeline,
    wall_pipeline: wgpu::RenderPipeline,
    cinema_pipeline: wgpu::RenderPipeline,
    video: Option<Texture>,
    /// Aussparungen im Licht des Cinema Mode.
    mask: Texture,
    /// Seitenverhältnis laut Videospur, falls es von dem der Bilddaten abweicht.
    aspect: Option<f32>,
}

pub struct AmbientSlot {
    buffer: wgpu::Buffer,
    bind: wgpu::BindGroup,
    field: Texture,
}

fn create_texture(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
) -> Texture {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
        ],
    });
    Texture { texture, bind }
}

impl Gpu {
    pub fn new(window: Arc<Window>) -> Result<(Self, Surface), String> {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        descriptor.backends = wgpu::Backends::DX12;
        // Ausgabe über DirectComposition statt direkt ans Fenster, damit Grafik-Overlays
        // die Vollbildfenster möglichst nicht für ein Spiel halten.
        descriptor.backend_options.dx12.presentation_system =
            wgpu::Dx12SwapchainKind::DxgiFromVisual;
        let instance = wgpu::Instance::new(descriptor);
        let surface = instance.create_surface(window.clone()).map_err(|e| e.to_string())?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            ..Default::default()
        }))
        .map_err(|e| e.to_string())?;
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .map_err(|e| e.to_string())?;

        let formats = surface.get_capabilities(&adapter).formats;
        // Ohne sRGB-Umrechnung: die Videowerte sollen unverändert auf den Schirm.
        let format = formats.iter().copied().find(|f| !f.is_srgb()).unwrap_or(formats[0]);

        let shader = device.create_shader_module(wgpu::include_wgsl!("shader.wgsl"));
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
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
        let uniform_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let pipeline = |vs: &str, fs: &str, layouts: &[Option<&wgpu::BindGroupLayout>], topology, blend| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: layouts,
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fs),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState { topology, ..Default::default() },
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { blend, ..format.into() })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let video_pipeline = pipeline(
            "vs_video",
            "fs_video",
            &[Some(&texture_layout)],
            wgpu::PrimitiveTopology::TriangleStrip,
            None,
        );
        let ambient_pipeline = pipeline(
            "vs_full",
            "fs_ambient",
            &[Some(&texture_layout), Some(&uniform_layout)],
            wgpu::PrimitiveTopology::TriangleList,
            None,
        );

        let wall_pipeline = pipeline(
            "vs_full",
            "fs_wall",
            &[Some(&texture_layout), Some(&uniform_layout)],
            wgpu::PrimitiveTopology::TriangleList,
            None,
        );

        // Das Licht kommt zum Bild dazu. So behalten Logos ihre Farbe und weiche Ränder.
        let add = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent::REPLACE,
        };
        let cinema_pipeline = pipeline(
            "vs_full",
            "fs_cinema",
            &[Some(&texture_layout), Some(&uniform_layout), Some(&texture_layout), Some(&texture_layout)],
            wgpu::PrimitiveTopology::TriangleList,
            Some(add),
        );

        // Neue Texturen sind leer: Es wird nichts ausgespart.
        let mask = create_texture(&device, &texture_layout, &sampler, 1, 1, wgpu::TextureFormat::R8Unorm);
        let gpu = Gpu {
            instance,
            adapter,
            device,
            queue,
            format,
            sampler,
            texture_layout,
            uniform_layout,
            video_pipeline,
            ambient_pipeline,
            wall_pipeline,
            cinema_pipeline,
            video: None,
            mask,
            aspect: None,
        };
        let surface = gpu.configure_new(window, surface);
        Ok((gpu, surface))
    }

    fn configure_new(&self, window: Arc<Window>, surface: wgpu::Surface<'static>) -> Surface {
        let size = window.inner_size();
        let caps = surface.get_capabilities(&self.adapter);
        let mut config = surface
            .get_default_config(&self.adapter, size.width.max(1), size.height.max(1))
            .expect("surface not supported by the graphics adapter");
        config.format = self.format;
        // Mailbox blockiert nicht: Bildschirme mit 60 und 165 Hz bremsen sich nicht gegenseitig.
        config.present_mode = if caps.present_modes.contains(&wgpu::PresentMode::Mailbox) {
            wgpu::PresentMode::Mailbox
        } else {
            wgpu::PresentMode::AutoVsync
        };
        surface.configure(&self.device, &config);
        Surface { window, surface, config }
    }

    pub fn create_surface(&self, window: Arc<Window>) -> Result<Surface, String> {
        let surface = self.instance.create_surface(window.clone()).map_err(|e| e.to_string())?;
        Ok(self.configure_new(window, surface))
    }

    pub fn resize(&self, s: &mut Surface, width: u32, height: u32) {
        if width > 0 && height > 0 {
            s.config.width = width;
            s.config.height = height;
            s.surface.configure(&self.device, &s.config);
        }
    }

    pub fn acquire(&self, s: &Surface) -> Option<wgpu::SurfaceTexture> {
        use wgpu::CurrentSurfaceTexture as Current;
        match s.surface.get_current_texture() {
            Current::Success(t) => Some(t),
            Current::Suboptimal(t) => {
                drop(t);
                s.surface.configure(&self.device, &s.config);
                s.window.request_redraw();
                None
            }
            Current::Outdated | Current::Lost => {
                s.surface.configure(&self.device, &s.config);
                s.window.request_redraw();
                None
            }
            _ => None,
        }
    }

    pub fn upload_frame(&mut self, frame: &Frame) {
        self.aspect = None;
        let size_matches = self
            .video
            .as_ref()
            .is_some_and(|t| t.texture.width() == frame.width && t.texture.height() == frame.height);
        if !size_matches {
            self.video = Some(create_texture(
                &self.device,
                &self.texture_layout,
                &self.sampler,
                frame.width,
                frame.height,
                wgpu::TextureFormat::Bgra8Unorm,
            ));
        }
        let texture = &self.video.as_ref().unwrap().texture;
        self.queue.write_texture(
            texture.as_image_copy(),
            frame.data(),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(frame.pitch),
                rows_per_image: Some(frame.height),
            },
            texture.size(),
        );
    }

    pub fn set_mask(&mut self, mask: &Mask) {
        let (width, height) = (mask.width.max(1), mask.height.max(1));
        let size = self.mask.texture.size();
        if (size.width, size.height) != (width, height) {
            self.mask = create_texture(
                &self.device,
                &self.texture_layout,
                &self.sampler,
                width,
                height,
                wgpu::TextureFormat::R8Unorm,
            );
        }
        self.queue.write_texture(
            self.mask.texture.as_image_copy(),
            if mask.data.is_empty() { &[0] } else { &mask.data },
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width),
                rows_per_image: Some(height),
            },
            self.mask.texture.size(),
        );
    }

    pub fn clear_video(&mut self) {
        self.video = None;
    }

    /// Seitenverhältnis des aktuellen Videobilds.
    pub fn video_aspect(&self) -> Option<f32> {
        let video = self.video.as_ref()?;
        let data = video.texture.width() as f32 / video.texture.height() as f32;
        Some(self.aspect.unwrap_or(data))
    }

    /// VLC streckt das Bild manchmal auf etwas andere Maße, als es hat (etwa 1090 statt 1080
    /// Zeilen bei Sendern). Angezeigt wird es im richtigen Verhältnis.
    pub fn set_video_aspect(&mut self, aspect: Option<f32>) {
        self.aspect = aspect;
    }

    /// Zeichnet das Video in das angegebene Pixelrechteck.
    pub fn draw_video(&self, pass: &mut wgpu::RenderPass<'_>, x: f32, y: f32, w: f32, h: f32) {
        let Some(video) = &self.video else { return };
        pass.set_viewport(x, y, w.max(1.0), h.max(1.0), 0.0, 1.0);
        pass.set_pipeline(&self.video_pipeline);
        pass.set_bind_group(0, &video.bind, &[]);
        pass.draw(0..4, 0..1);
    }

    /// Zeichnet den zu diesem Bildschirm gehörenden Teil eines verteilten Bilds.
    pub fn draw_wall(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        slot: &AmbientSlot,
        uniform: &AmbientUniform,
    ) {
        let Some(video) = &self.video else { return };
        self.queue.write_buffer(&slot.buffer, 0, bytemuck::bytes_of(uniform));
        pass.set_pipeline(&self.wall_pipeline);
        pass.set_bind_group(0, &video.bind, &[]);
        pass.set_bind_group(1, &slot.bind, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Nebenbildschirm mit einem Teil des Bilds; ohne `uniform` bleibt er schwarz.
    pub fn render_wall(&self, s: &Surface, slot: &AmbientSlot, uniform: Option<&AmbientUniform>) {
        let Some(frame) = self.acquire(s) else { return };
        let view = frame.texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = begin_black_pass(&mut encoder, &view);
            if let Some(uniform) = uniform {
                self.draw_wall(&mut pass, slot, uniform);
            }
        }
        self.queue.submit([encoder.finish()]);
        s.window.pre_present_notify();
        self.queue.present(frame);
    }

    pub fn create_ambient_slot(&self) -> AmbientSlot {
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: size_of::<AmbientUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.uniform_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() }],
        });
        let field = create_texture(
            &self.device,
            &self.texture_layout,
            &self.sampler,
            FIELD_W as u32,
            FIELD_H as u32,
            wgpu::TextureFormat::Rgba8Unorm,
        );
        AmbientSlot { buffer, bind, field }
    }

    fn upload_light(&self, slot: &AmbientSlot, uniform: &AmbientUniform, field: &[u8]) {
        self.queue.write_texture(
            slot.field.texture.as_image_copy(),
            field,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(FIELD_W as u32 * 4),
                rows_per_image: Some(FIELD_H as u32),
            },
            slot.field.texture.size(),
        );
        self.queue.write_buffer(&slot.buffer, 0, bytemuck::bytes_of(uniform));
    }

    /// Legt das Licht in die Balken über das schon gezeichnete Video.
    pub fn draw_cinema(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        slot: &AmbientSlot,
        uniform: &AmbientUniform,
        field: &[u8],
    ) {
        let Some(video) = &self.video else { return };
        self.upload_light(slot, uniform, field);
        pass.set_viewport(0.0, 0.0, uniform.size[0], uniform.size[1], 0.0, 1.0);
        pass.set_pipeline(&self.cinema_pipeline);
        pass.set_bind_group(0, &slot.field.bind, &[]);
        pass.set_bind_group(1, &slot.bind, &[]);
        pass.set_bind_group(2, &self.mask.bind, &[]);
        pass.set_bind_group(3, &video.bind, &[]);
        pass.draw(0..3, 0..1);
    }

    pub fn render_ambient(
        &self,
        s: &Surface,
        slot: &AmbientSlot,
        uniform: &AmbientUniform,
        field: &[u8],
    ) {
        let Some(frame) = self.acquire(s) else { return };
        self.upload_light(slot, uniform, field);
        let view = frame.texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = begin_black_pass(&mut encoder, &view);
            pass.set_pipeline(&self.ambient_pipeline);
            pass.set_bind_group(0, &slot.field.bind, &[]);
            pass.set_bind_group(1, &slot.bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit([encoder.finish()]);
        s.window.pre_present_notify();
        self.queue.present(frame);
    }
}

pub fn begin_black_pass<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
) -> wgpu::RenderPass<'e> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: None,
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}
