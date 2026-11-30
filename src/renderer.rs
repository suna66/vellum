use std::collections::HashMap;
use std::fmt;

use bytemuck::{Pod, Zeroable};
use glam::Mat4;
use wgpu::util::DeviceExt;

use crate::camera::OrthographicCamera;
use crate::geometries::Vertex;
use crate::materials::BlendMode;
use crate::mesh::{InstanceRaw, PipelineKind, PreparedDraw, RenderContext};
use crate::render_target::RenderTarget;
use crate::scene::{Scene, SceneObject};
use crate::texture::{FilterMode, Texture};

/// Errors returned while initializing or rendering with `Renderer`.
#[derive(Debug)]
pub enum RenderError {
    CreateSurface(wgpu::CreateSurfaceError),
    RequestAdapter(wgpu::RequestAdapterError),
    RequestDevice(wgpu::RequestDeviceError),
    UnsupportedSurface,
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CreateSurface(err) => write!(f, "failed to create wgpu surface: {err}"),
            Self::RequestAdapter(err) => write!(f, "failed to request wgpu adapter: {err}"),
            Self::RequestDevice(err) => write!(f, "failed to request wgpu device: {err}"),
            Self::UnsupportedSurface => write!(f, "surface reported no supported texture formats"),
        }
    }
}

impl std::error::Error for RenderError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::CreateSurface(err) => Some(err),
            Self::RequestAdapter(err) => Some(err),
            Self::RequestDevice(err) => Some(err),
            Self::UnsupportedSurface => None,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
struct CameraUniform {
    view_proj: [[f32; 4]; 4],
}

struct PipelineCache {
    pipelines: HashMap<(PipelineKind, wgpu::TextureFormat), wgpu::RenderPipeline>,
    pipeline_layout: wgpu::PipelineLayout,
    builtin_shader: wgpu::ShaderModule,
}

impl PipelineCache {
    fn new(
        device: &wgpu::Device,
        pipeline_layout: wgpu::PipelineLayout,
        surface_format: wgpu::TextureFormat,
    ) -> Self {
        let builtin_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Vellum Builtin Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/shader.wgsl").into()),
        });
        let mut cache = Self {
            pipelines: HashMap::new(),
            pipeline_layout,
            builtin_shader,
        };
        for mode in [
            BlendMode::Normal,
            BlendMode::Additive,
            BlendMode::Multiply,
            BlendMode::Erase,
            BlendMode::Max,
        ] {
            cache.ensure_pipeline(device, PipelineKind::Basic(mode), surface_format, None);
        }
        cache
    }

    fn ensure_pipeline(
        &mut self,
        device: &wgpu::Device,
        kind: PipelineKind,
        target_format: wgpu::TextureFormat,
        custom_shader: Option<&(u64, String, BlendMode)>,
    ) {
        let key = (kind.clone(), target_format);
        if self.pipelines.contains_key(&key) {
            return;
        }

        let pipeline = match (&kind, custom_shader) {
            (PipelineKind::Basic(mode), _) => {
                let (blend_state, fragment_entry) = builtin_blend_and_entry(*mode);
                create_render_pipeline(
                    device,
                    &self.pipeline_layout,
                    &self.builtin_shader,
                    fragment_entry,
                    target_format,
                    blend_state,
                    wgpu::PrimitiveTopology::TriangleList,
                    None,
                )
            }
            (
                PipelineKind::Line {
                    blending,
                    topology,
                    strip_index_format,
                },
                _,
            ) => {
                let (blend_state, fragment_entry) = builtin_blend_and_entry(*blending);
                create_render_pipeline(
                    device,
                    &self.pipeline_layout,
                    &self.builtin_shader,
                    fragment_entry,
                    target_format,
                    blend_state,
                    (*topology).into(),
                    *strip_index_format,
                )
            }
            (PipelineKind::Shader { blending, .. }, Some((_, wgsl_source, _))) => {
                let shader_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("Vellum Custom Shader"),
                    source: wgpu::ShaderSource::Wgsl(wgsl_source.as_str().into()),
                });
                let blend_state = custom_shader_blend(*blending);
                create_render_pipeline(
                    device,
                    &self.pipeline_layout,
                    &shader_module,
                    "fs_main",
                    target_format,
                    blend_state,
                    wgpu::PrimitiveTopology::TriangleList,
                    None,
                )
            }
            (PipelineKind::Shader { .. }, None) => return,
        };

        self.pipelines.insert(key, pipeline);
    }

    fn get(
        &self,
        kind: &PipelineKind,
        target_format: wgpu::TextureFormat,
    ) -> Option<&wgpu::RenderPipeline> {
        self.pipelines.get(&(kind.clone(), target_format))
    }
}

/// Three.js-style 2D renderer backed by `wgpu`.
pub struct Renderer<'window> {
    pub clear_color: wgpu::Color,
    surface: wgpu::Surface<'window>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    pipeline_cache: PipelineCache,
    camera_uniform_buffer: wgpu::Buffer,
    camera_bind_group: wgpu::BindGroup,
    object_bind_group_layout: wgpu::BindGroupLayout,
    fallback_texture: Texture,
    texture_format: wgpu::TextureFormat,
    active_render_target: Option<RenderTarget>,
    scissor_rect: Option<[u32; 4]>,
}

impl<'window> Renderer<'window> {
    /// Initializes a `Renderer` targeting any `wgpu::SurfaceTarget`.
    ///
    /// This constructor is `async` to support WebGPU/WebGL adapter and device requests in Wasm.
    pub async fn new(
        target: impl Into<wgpu::SurfaceTarget<'window>>,
        width: u32,
        height: u32,
    ) -> Result<Self, RenderError> {
        let instance = wgpu::Instance::default();
        let surface = instance
            .create_surface(target)
            .map_err(RenderError::CreateSurface)?;

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })
            .await
            .map_err(RenderError::RequestAdapter)?;

        let required_limits = if cfg!(target_arch = "wasm32") {
            wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits())
        } else {
            wgpu::Limits::default()
        };

        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("Plane Renderer Device"),
                required_features: wgpu::Features::empty(),
                required_limits,
                experimental_features: wgpu::ExperimentalFeatures::disabled(),
                memory_hints: wgpu::MemoryHints::default(),
                trace: wgpu::Trace::Off,
            })
            .await
            .map_err(RenderError::RequestDevice)?;

        let caps = surface.get_capabilities(&adapter);
        let surface_format = caps
            .formats
            .iter()
            .copied()
            .find(|format| format.is_srgb())
            .or_else(|| caps.formats.first().copied())
            .ok_or(RenderError::UnsupportedSurface)?;

        let present_mode = caps
            .present_modes
            .first()
            .copied()
            .unwrap_or(wgpu::PresentMode::Fifo);
        let alpha_mode = caps
            .alpha_modes
            .first()
            .copied()
            .unwrap_or(wgpu::CompositeAlphaMode::Auto);

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: surface_format,
            width: width.max(1),
            height: height.max(1),
            present_mode,
            alpha_mode,
            color_space: wgpu::SurfaceColorSpace::Auto,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        let (pipeline_cache, camera_bind_group_layout, object_bind_group_layout) =
            create_pipeline_cache_and_layouts(&device, surface_format);

        let initial_camera = CameraUniform {
            view_proj: glam::Mat4::IDENTITY.to_cols_array_2d(),
        };
        let camera_uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Camera Uniform Buffer"),
            contents: bytemuck::bytes_of(&initial_camera),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let camera_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Camera BindGroup"),
            layout: &camera_bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_uniform_buffer.as_entire_binding(),
            }],
        });

        let fallback_texture = Texture::from_rgba(&[255, 255, 255, 255], 1, 1, FilterMode::Nearest)
            .expect("1x1 white texture parameters are always valid");

        let texture_format = if surface_format.is_srgb() {
            wgpu::TextureFormat::Rgba8UnormSrgb
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        };

        Ok(Self {
            clear_color: wgpu::Color::BLACK,
            surface,
            device,
            queue,
            config,
            pipeline_cache,
            camera_uniform_buffer,
            camera_bind_group,
            object_bind_group_layout,
            fallback_texture,
            texture_format,
            active_render_target: None,
            scissor_rect: None,
        })
    }

    /// Creates a `Renderer` from a browser `HtmlCanvasElement` on `wasm32`.
    #[cfg(target_arch = "wasm32")]
    pub async fn from_canvas(
        canvas: web_sys::HtmlCanvasElement,
        width: u32,
        height: u32,
    ) -> Result<Renderer<'static>, RenderError> {
        Renderer::new(wgpu::SurfaceTarget::Canvas(canvas), width, height).await
    }

    /// Creates a `Renderer` from a Web Worker `OffscreenCanvas` on `wasm32`.
    #[cfg(target_arch = "wasm32")]
    pub async fn from_offscreen_canvas(
        canvas: web_sys::OffscreenCanvas,
        width: u32,
        height: u32,
    ) -> Result<Renderer<'static>, RenderError> {
        Renderer::new(wgpu::SurfaceTarget::OffscreenCanvas(canvas), width, height).await
    }

    /// Safely reconfigures the surface when the viewport size changes.
    ///
    /// Zero-sized dimensions are ignored to prevent `wgpu` surface panics.
    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
    }

    pub fn set_clear_color(&mut self, color: wgpu::Color) {
        self.clear_color = color;
    }

    pub fn width(&self) -> u32 {
        self.config.width
    }

    pub fn height(&self) -> u32 {
        self.config.height
    }

    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    /// Sets the active offscreen `RenderTarget`, or `None` to render to the screen surface.
    pub fn set_render_target(&mut self, target: Option<&RenderTarget>) {
        if let Some(rt) = target {
            rt.ensure_gpu(&self.device, &self.queue, self.texture_format);
        }
        self.active_render_target = target.cloned();
    }

    /// Returns the currently bound `RenderTarget`, or `None` if rendering to the screen surface.
    pub fn render_target(&self) -> Option<&RenderTarget> {
        self.active_render_target.as_ref()
    }

    /// Restricts GPU fragment writes during `render()` to `[x, y, width, height]` in target pixels,
    /// or `None` to disable scissoring.
    pub fn set_scissor_rect(&mut self, rect: Option<[u32; 4]>) {
        self.scissor_rect = rect;
    }

    /// Returns the active scissor rectangle `[x, y, width, height]`, if any.
    pub fn scissor_rect(&self) -> Option<[u32; 4]> {
        self.scissor_rect
    }

    /// Clears the current render target:
    /// - If a `RenderTarget` is bound, clears it to transparent `[0.0, 0.0, 0.0, 0.0]`.
    /// - If rendering to the screen surface, clears it with `self.clear_color` and presents.
    pub fn clear(&mut self) {
        if let Some(rt) = &self.active_render_target {
            let view = rt.ensure_gpu(&self.device, &self.queue, self.texture_format);
            let mut encoder = self
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("Vellum Clear Encoder"),
                });
            {
                let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Vellum Clear RenderTarget Pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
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
            }
            self.queue.submit(std::iter::once(encoder.finish()));
            return;
        }

        let Some((frame, suboptimal)) = self.acquire_surface_frame() else {
            return;
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Vellum Clear Screen Encoder"),
            });
        {
            let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Vellum Clear Screen Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(self.clear_color),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.queue.present(frame);
        if suboptimal {
            self.surface.configure(&self.device, &self.config);
        }
    }

    fn acquire_surface_frame(&mut self) -> Option<(wgpu::SurfaceTexture, bool)> {
        match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => Some((frame, false)),
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => Some((frame, true)),
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.device, &self.config);
                None
            }
            wgpu::CurrentSurfaceTexture::Timeout
            | wgpu::CurrentSurfaceTexture::Occluded
            | wgpu::CurrentSurfaceTexture::Validation => None,
        }
    }

    /// Renders all visible `Mesh` and `InstancedMesh` objects in `scene` using `camera`.
    ///
    /// When a `RenderTarget` is active, preserves its existing pixels (`LoadOp::Load`) so
    /// incremental strokes and compositing passes accumulate; call `clear()` to reset it to transparent.
    pub fn render(&mut self, scene: &Scene, camera: &OrthographicCamera) {
        let (surface_frame, view, target_format, target_width, target_height, load_op) =
            if let Some(rt) = &self.active_render_target {
                let view = rt.ensure_gpu(&self.device, &self.queue, self.texture_format);
                (
                    None,
                    view,
                    self.texture_format,
                    rt.width(),
                    rt.height(),
                    wgpu::LoadOp::Load,
                )
            } else {
                let Some((frame, suboptimal)) = self.acquire_surface_frame() else {
                    return;
                };
                let view = frame
                    .texture
                    .create_view(&wgpu::TextureViewDescriptor::default());
                (
                    Some((frame, suboptimal)),
                    view,
                    self.config.format,
                    self.config.width,
                    self.config.height,
                    wgpu::LoadOp::Clear(self.clear_color),
                )
            };

        let camera_uniform = CameraUniform {
            view_proj: camera.view_projection_matrix().to_cols_array_2d(),
        };
        self.queue.write_buffer(
            &self.camera_uniform_buffer,
            0,
            bytemuck::bytes_of(&camera_uniform),
        );

        let ctx = RenderContext {
            device: &self.device,
            queue: &self.queue,
            object_bind_group_layout: &self.object_bind_group_layout,
            fallback_texture: &self.fallback_texture,
            texture_format: self.texture_format,
        };

        let mut draws = Vec::new();
        for obj in scene.objects() {
            collect_object_draws(obj, Mat4::IDENTITY, &ctx, &mut draws);
        }

        for draw in &draws {
            self.pipeline_cache.ensure_pipeline(
                &self.device,
                draw.pipeline_kind.clone(),
                target_format,
                draw.custom_shader.as_ref(),
            );
        }

        let clamped_scissor = clamp_scissor_rect(self.scissor_rect, target_width, target_height);
        let skip_draws = matches!(clamped_scissor, Some((_, _, 0, _)) | Some((_, _, _, 0)));

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Vellum Render Encoder"),
            });

        {
            let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Vellum Render Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: load_op,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            if !skip_draws {
                if let Some((sx, sy, sw, sh)) = clamped_scissor {
                    render_pass.set_scissor_rect(sx, sy, sw, sh);
                }

                let mut active_pipeline: Option<PipelineKind> = None;
                let mut camera_bound = false;

                for draw in &draws {
                    let Some(pipeline) =
                        self.pipeline_cache.get(&draw.pipeline_kind, target_format)
                    else {
                        continue;
                    };
                    if active_pipeline.as_ref() != Some(&draw.pipeline_kind) {
                        render_pass.set_pipeline(pipeline);
                        if !camera_bound {
                            render_pass.set_bind_group(0, &self.camera_bind_group, &[]);
                            camera_bound = true;
                        }
                        active_pipeline = Some(draw.pipeline_kind.clone());
                    }
                    render_pass.set_bind_group(1, &draw.bind_group, &[]);
                    render_pass.set_vertex_buffer(0, draw.vertex_buffer.slice(..));
                    render_pass.set_vertex_buffer(1, draw.instance_buffer.slice(..));
                    render_pass.set_index_buffer(draw.index_buffer.slice(..), draw.index_format);
                    render_pass.draw_indexed(0..draw.index_count, 0, 0..draw.instance_count);
                }
            }
        }

        self.queue.submit(std::iter::once(encoder.finish()));
        if let Some((frame, suboptimal)) = surface_frame {
            self.queue.present(frame);
            if suboptimal {
                self.surface.configure(&self.device, &self.config);
            }
        }
    }
}

fn collect_object_draws(
    obj: &SceneObject,
    parent_world: Mat4,
    ctx: &RenderContext<'_>,
    draws: &mut Vec<PreparedDraw>,
) {
    match obj {
        SceneObject::Mesh(mesh) => {
            if let Some(draw) = mesh.prepare_draw(ctx, parent_world) {
                draws.push(draw);
            }
        }
        SceneObject::InstancedMesh(instanced) => {
            if let Some(draw) = instanced.prepare_draw(ctx, parent_world) {
                draws.push(draw);
            }
        }
        SceneObject::Group(group) => {
            if !group.visible {
                return;
            }
            let world = parent_world * group.model_matrix();
            for child in group.children() {
                collect_object_draws(child, world, ctx, draws);
            }
        }
    }
}

fn clamp_scissor_rect(
    rect: Option<[u32; 4]>,
    target_width: u32,
    target_height: u32,
) -> Option<(u32, u32, u32, u32)> {
    let [x, y, w, h] = rect?;
    let cx = x.min(target_width);
    let cy = y.min(target_height);
    let cw = w.min(target_width.saturating_sub(cx));
    let ch = h.min(target_height.saturating_sub(cy));
    Some((cx, cy, cw, ch))
}

fn additive_blend() -> wgpu::BlendState {
    wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::SrcAlpha,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
    }
}

fn erase_blend() -> wgpu::BlendState {
    wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Zero,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Zero,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
    }
}

fn max_blend() -> wgpu::BlendState {
    wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Max,
        },
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Max,
        },
    }
}

fn builtin_blend_and_entry(mode: BlendMode) -> (wgpu::BlendState, &'static str) {
    match mode {
        BlendMode::Normal => (wgpu::BlendState::ALPHA_BLENDING, "fs_main"),
        BlendMode::Additive => (additive_blend(), "fs_main"),
        BlendMode::Multiply => (
            wgpu::BlendState {
                color: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::Dst,
                    dst_factor: wgpu::BlendFactor::Zero,
                    operation: wgpu::BlendOperation::Add,
                },
                alpha: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::One,
                    dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                    operation: wgpu::BlendOperation::Add,
                },
            },
            "fs_multiply",
        ),
        BlendMode::Erase => (erase_blend(), "fs_main"),
        BlendMode::Max => (max_blend(), "fs_max"),
    }
}

fn custom_shader_blend(mode: BlendMode) -> wgpu::BlendState {
    match mode {
        BlendMode::Normal => wgpu::BlendState::ALPHA_BLENDING,
        BlendMode::Additive => additive_blend(),
        BlendMode::Multiply => wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Dst,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
        },
        BlendMode::Erase => erase_blend(),
        BlendMode::Max => max_blend(),
    }
}

#[allow(clippy::too_many_arguments)]
fn create_render_pipeline(
    device: &wgpu::Device,
    pipeline_layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    fragment_entry: &str,
    surface_format: wgpu::TextureFormat,
    blend_state: wgpu::BlendState,
    topology: wgpu::PrimitiveTopology,
    strip_index_format: Option<wgpu::IndexFormat>,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("Plane Render Pipeline"),
        layout: Some(pipeline_layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            buffers: &[Some(Vertex::LAYOUT), Some(InstanceRaw::LAYOUT)],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(fragment_entry),
            targets: &[Some(wgpu::ColorTargetState {
                format: surface_format,
                blend: Some(blend_state),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology,
            strip_index_format,
            front_face: wgpu::FrontFace::Ccw,
            // Disable culling so negative-scale (flipped) meshes/instances/cameras remain visible.
            cull_mode: None,
            polygon_mode: wgpu::PolygonMode::Fill,
            unclipped_depth: false,
            conservative: false,
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState {
            count: 1,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        multiview_mask: None,
        cache: None,
    })
}

fn create_pipeline_cache_and_layouts(
    device: &wgpu::Device,
    surface_format: wgpu::TextureFormat,
) -> (PipelineCache, wgpu::BindGroupLayout, wgpu::BindGroupLayout) {
    let camera_bind_group_layout =
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Camera BindGroupLayout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

    let object_bind_group_layout =
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Object Material BindGroupLayout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    },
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

    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Plane Render Pipeline Layout"),
        bind_group_layouts: &[
            Some(&camera_bind_group_layout),
            Some(&object_bind_group_layout),
        ],
        immediate_size: 0,
    });

    let pipeline_cache = PipelineCache::new(device, pipeline_layout, surface_format);
    (
        pipeline_cache,
        camera_bind_group_layout,
        object_bind_group_layout,
    )
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::geometries::{LineGeometry, PlaneGeometry};
    use crate::materials::{LineBasicMaterial, LineTopology, MeshBasicMaterial, ShaderMaterial};
    use crate::mesh::{InstancedMesh, Mesh};
    use glam::{Vec2, Vec3};

    #[test]
    fn pipeline_and_draw_preparation_succeed_when_adapter_available() {
        let instance = wgpu::Instance::default();
        let Ok(adapter) =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: None,
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            }))
        else {
            return;
        };

        let Ok((device, queue)) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                label: Some("Test Device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                experimental_features: wgpu::ExperimentalFeatures::disabled(),
                memory_hints: wgpu::MemoryHints::default(),
                trace: wgpu::Trace::Off,
            }))
        else {
            return;
        };

        let (mut pipeline_cache, _cam_layout, obj_layout) =
            create_pipeline_cache_and_layouts(&device, wgpu::TextureFormat::Bgra8UnormSrgb);

        let fallback = Texture::from_rgba(&[255, 255, 255, 255], 1, 1, FilterMode::Nearest)
            .expect("valid fallback texture");
        let ctx = RenderContext {
            device: &device,
            queue: &queue,
            object_bind_group_layout: &obj_layout,
            fallback_texture: &fallback,
            texture_format: wgpu::TextureFormat::Rgba8UnormSrgb,
        };

        let geo = PlaneGeometry::new(32.0, 32.0);
        let mut mesh_a = Mesh::new(
            geo.clone(),
            MeshBasicMaterial::new()
                .with_color([1.0, 0.0, 0.0, 1.0])
                .with_blending(BlendMode::Additive),
        );
        let mesh_b = Mesh::new(
            geo.clone(),
            MeshBasicMaterial::new()
                .with_color([0.0, 1.0, 0.0, 1.0])
                .with_blending(BlendMode::Multiply)
                .with_uv_offset(Vec2::new(0.5, 0.0))
                .with_uv_repeat(Vec2::new(0.5, 0.5)),
        );
        let mut inst = InstancedMesh::new(geo.clone(), MeshBasicMaterial::new(), 4);
        inst.set_transform_at(1, Vec3::new(10.0, 5.0, 0.0), 0.5, Vec2::new(-1.0, 1.0));

        let shader_mat = ShaderMaterial::new(
            r#"
            struct CustomUniforms {
                color: vec4<f32>,
            }
            @group(1) @binding(1)
            var<uniform> u: CustomUniforms;

            @fragment
            fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
                return u.color * vec4<f32>(in.uv, 1.0, 1.0);
            }
            "#,
        )
        .with_uniforms(&[0.5_f32, 0.8, 1.0, 1.0]);
        let shader_mesh = Mesh::new(geo, shader_mat);

        let line_list_mesh = Mesh::new(
            LineGeometry::rect(40.0, 40.0),
            LineBasicMaterial::new().with_topology(LineTopology::LineList),
        );
        let line_strip_mesh = Mesh::new(
            LineGeometry::rect_strip(40.0, 40.0),
            LineBasicMaterial::new().with_topology(LineTopology::LineStrip),
        );

        let draw_a = mesh_a.prepare_draw(&ctx).unwrap();
        let draw_b = mesh_b.prepare_draw(&ctx).unwrap();
        let draw_inst = inst.prepare_draw(&ctx).unwrap();
        let draw_shader = shader_mesh.prepare_draw(&ctx).unwrap();
        let draw_line_list = line_list_mesh.prepare_draw(&ctx).unwrap();
        let draw_line_strip = line_strip_mesh.prepare_draw(&ctx).unwrap();

        let target_format = wgpu::TextureFormat::Bgra8UnormSrgb;
        for draw in [
            &draw_a,
            &draw_b,
            &draw_inst,
            &draw_shader,
            &draw_line_list,
            &draw_line_strip,
        ] {
            pipeline_cache.ensure_pipeline(
                &device,
                draw.pipeline_kind.clone(),
                target_format,
                draw.custom_shader.as_ref(),
            );
            assert!(pipeline_cache
                .get(&draw.pipeline_kind, target_format)
                .is_some());
        }

        assert_ne!(draw_a.bind_group, draw_b.bind_group);
        assert_ne!(draw_a.instance_buffer, draw_b.instance_buffer);
        assert_eq!(
            draw_a.pipeline_kind,
            PipelineKind::Basic(BlendMode::Additive)
        );
        assert_eq!(
            draw_b.pipeline_kind,
            PipelineKind::Basic(BlendMode::Multiply)
        );
        assert_eq!(draw_a.instance_count, 1);
        assert_eq!(draw_inst.instance_count, 4);

        // Switching from clamped [0, 1] to tiled repeat (> 1.0) rebuilds the bind group with Repeat sampler.
        mesh_a.as_basic_material_mut().unwrap().uv_repeat = Vec2::new(3.0, 3.0);
        let draw_a_tiled = mesh_a.prepare_draw(&ctx).unwrap();
        assert_ne!(draw_a.bind_group, draw_a_tiled.bind_group);
    }

    #[test]
    fn clamp_scissor_rect_handles_bounds_and_overflow() {
        assert_eq!(clamp_scissor_rect(None, 100, 100), None);
        assert_eq!(
            clamp_scissor_rect(Some([10, 20, 50, 40]), 100, 100),
            Some((10, 20, 50, 40))
        );
        assert_eq!(
            clamp_scissor_rect(Some([80, 90, 50, 50]), 100, 100),
            Some((80, 90, 20, 10))
        );
        assert_eq!(
            clamp_scissor_rect(Some([150, 150, 50, 50]), 100, 100),
            Some((100, 100, 0, 0))
        );
    }

    #[test]
    fn offscreen_render_target_blends_scissor_and_read_pixels_work_on_gpu() {
        let instance = wgpu::Instance::default();
        let Ok(adapter) =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: None,
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            }))
        else {
            return;
        };

        let Ok((device, queue)) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                label: Some("Offscreen Test Device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                experimental_features: wgpu::ExperimentalFeatures::disabled(),
                memory_hints: wgpu::MemoryHints::default(),
                trace: wgpu::Trace::Off,
            }))
        else {
            return;
        };

        let target_format = wgpu::TextureFormat::Rgba8Unorm;
        let (mut pipeline_cache, cam_layout, obj_layout) =
            create_pipeline_cache_and_layouts(&device, target_format);
        let fallback = Texture::from_rgba(&[255, 255, 255, 255], 1, 1, FilterMode::Nearest)
            .expect("valid fallback texture");

        let cam = OrthographicCamera::new(-4.0, 4.0, 4.0, -4.0, -10.0, 10.0);
        let cam_uniform = CameraUniform {
            view_proj: cam.view_projection_matrix().to_cols_array_2d(),
        };
        let cam_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Test Cam Uniform"),
            contents: bytemuck::bytes_of(&cam_uniform),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let cam_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Test Cam BindGroup"),
            layout: &cam_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: cam_buffer.as_entire_binding(),
            }],
        });

        let rt = RenderTarget::new(8, 8).with_filter(FilterMode::Nearest);
        let view = rt.ensure_gpu(&device, &queue, target_format);

        // Helper to run one offscreen scene pass with optional clear and scissor.
        let mut run_pass = |scene: &Scene, clear: bool, scissor: Option<[u32; 4]>| {
            let ctx = RenderContext {
                device: &device,
                queue: &queue,
                object_bind_group_layout: &obj_layout,
                fallback_texture: &fallback,
                texture_format: target_format,
            };
            let draws: Vec<PreparedDraw> = scene
                .objects()
                .filter_map(|obj| match obj {
                    SceneObject::Mesh(m) => m.prepare_draw(&ctx),
                    SceneObject::InstancedMesh(i) => i.prepare_draw(&ctx),
                })
                .collect();
            for d in &draws {
                pipeline_cache.ensure_pipeline(
                    &device,
                    d.pipeline_kind.clone(),
                    target_format,
                    d.custom_shader.as_ref(),
                );
            }
            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Test Offscreen Encoder"),
            });
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Test Offscreen Pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: if clear {
                                wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                            } else {
                                wgpu::LoadOp::Load
                            },
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                if let Some((sx, sy, sw, sh)) = clamp_scissor_rect(scissor, 8, 8) {
                    pass.set_scissor_rect(sx, sy, sw, sh);
                }
                for d in &draws {
                    let p = pipeline_cache.get(&d.pipeline_kind, target_format).unwrap();
                    pass.set_pipeline(p);
                    pass.set_bind_group(0, &cam_bind_group, &[]);
                    pass.set_bind_group(1, &d.bind_group, &[]);
                    pass.set_vertex_buffer(0, d.vertex_buffer.slice(..));
                    pass.set_vertex_buffer(1, d.instance_buffer.slice(..));
                    pass.set_index_buffer(d.index_buffer.slice(..), d.index_format);
                    pass.draw_indexed(0..d.index_count, 0, 0..d.instance_count);
                }
            }
            queue.submit(std::iter::once(encoder.finish()));
        };

        // 1. Draw overlapping Max stamps with opacity 0.5; alpha should stay ~128, not accumulate.
        let mut max_scene = Scene::new();
        let mut max_inst = InstancedMesh::new(
            PlaneGeometry::new(8.0, 8.0),
            MeshBasicMaterial::new()
                .with_color([1.0, 0.0, 0.0, 1.0])
                .with_opacity(0.5)
                .with_blending(BlendMode::Max),
            2,
        );
        max_inst.set_custom_at(0, [0.5, 0.0, 0.0, 1.0]);
        max_inst.set_custom_at(1, [0.5, 0.0, 0.0, 2.0]);
        max_scene.add_instanced_mesh(max_inst);
        run_pass(&max_scene, true, None);

        let pixels = pollster::block_on(rt.read_pixels(0, 0, 8, 8)).unwrap();
        assert_eq!(pixels.len(), 8 * 8 * 4);
        let center_alpha = pixels[(4 * 8 + 4) * 4 + 3];
        assert!(
            (120..=135).contains(&center_alpha),
            "Max blend alpha should stay near 128, got {center_alpha}"
        );

        // 2. Erase inside scissor rect [2, 2, 4, 4] and verify outside stays untouched.
        let mut erase_scene = Scene::new();
        erase_scene.add_mesh(Mesh::new(
            PlaneGeometry::new(8.0, 8.0),
            MeshBasicMaterial::new().with_blending(BlendMode::Erase),
        ));
        run_pass(&erase_scene, false, Some([2, 2, 4, 4]));

        let after_erase = pollster::block_on(rt.read_pixels(0, 0, 8, 8)).unwrap();
        let erased_center_alpha = after_erase[(4 * 8 + 4) * 4 + 3];
        let outside_corner_alpha = after_erase[3];
        assert_eq!(erased_center_alpha, 0);
        assert!((120..=135).contains(&outside_corner_alpha));

        // 3. write_region updates a 2x2 tile and read_pixels reads it back.
        let tile = [
            10, 20, 30, 255, 10, 20, 30, 255, //
            10, 20, 30, 255, 10, 20, 30, 255,
        ];
        rt.write_region(2, 2, 2, 2, &tile).unwrap();
        let read_tile = pollster::block_on(rt.read_pixels(2, 2, 2, 2)).unwrap();
        assert_eq!(read_tile, tile);
    }
}
