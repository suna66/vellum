use std::sync::Arc;
use std::time::Instant;

use bytemuck::{Pod, Zeroable};
use glam::{Vec2, Vec3};
use vellum::{
    BlendMode, FilterMode, InstancedMesh, LineBasicMaterial, LineGeometry, LineTopology, Mesh,
    MeshBasicMaterial, OrthographicCamera, PlaneGeometry, RenderTarget, Renderer, Scene,
    ShaderMaterial, Texture,
};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowAttributes, WindowId};

const CANVAS_WIDTH: u32 = 800;
const CANVAS_HEIGHT: u32 = 600;
const MAX_STAMPS_PER_STROKE: u32 = 1024;
const TILE_SIZE: u32 = 128;

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
struct BrushUniforms {
    base_color: [f32; 4],
    grain_scale: f32,
    hardness: f32,
    _pad: [f32; 2],
}

/// Custom pencil brush shader using `in.custom` = `[pressure, tilt_x, tilt_y, seed]`.
/// Outputs premultiplied `(rgb * alpha, alpha)` so `BlendMode::Max` caps density without haloing.
const PENCIL_BRUSH_WGSL: &str = r#"
struct BrushUniforms {
    base_color: vec4<f32>,
    grain_scale: f32,
    hardness: f32,
    _pad: vec2<f32>,
}

@group(1) @binding(1)
var<uniform> brush: BrushUniforms;

fn hash21(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(123.34, 456.21));
    let r = q + dot(q, q + 45.32);
    return fract(r.x * r.y);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let pressure = clamp(in.custom.x, 0.05, 1.0);
    let tilt = in.custom.yz;
    let seed = in.custom.w;

    // Stretch/tilt the circular stamp footprint using tilt_x and tilt_y.
    var p = (in.uv - vec2<f32>(0.5, 0.5)) * 2.0;
    p = vec2<f32>(p.x / (1.0 + abs(tilt.x) * 0.6), p.y / (1.0 + abs(tilt.y) * 0.6));
    let dist = length(p);
    if (dist > 1.0) {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }

    let falloff = 1.0 - smoothstep(brush.hardness, 1.0, dist);
    let paper_uv = floor(in.world_position.xy * brush.grain_scale);
    let grain = 0.55 + 0.45 * hash21(paper_uv + vec2<f32>(seed, seed * 0.37));
    let alpha = clamp(falloff * pressure * grain * brush.base_color.a * in.instance_color.a, 0.0, 1.0);
    let rgb = brush.base_color.rgb * in.instance_color.rgb;
    return vec4<f32>(rgb * alpha, alpha);
}
"#;

fn canvas_camera() -> OrthographicCamera {
    let hw = CANVAS_WIDTH as f32 * 0.5;
    let hh = CANVAS_HEIGHT as f32 * 0.5;
    OrthographicCamera::new(-hw, hw, hh, -hh, -10.0, 10.0)
}

fn build_paper_texture() -> Texture {
    let size = 64u32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let idx = ((y * size + x) * 4) as usize;
            let checker = ((x / 16) + (y / 16)) % 2 == 0;
            let base = if checker { 246u8 } else { 236u8 };
            let tooth = (((x * 13 + y * 29) % 11) as i32 - 5) as i16;
            let v = (base as i16 + tooth).clamp(0, 255) as u8;
            rgba[idx] = v;
            rgba[idx + 1] = v.saturating_sub(2);
            rgba[idx + 2] = v.saturating_sub(8);
            rgba[idx + 3] = 255;
        }
    }
    Texture::from_rgba(&rgba, size, size, FilterMode::Nearest).expect("valid paper texture")
}

fn build_swatch_texture() -> Texture {
    let size = 128u32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let idx = ((y * size + x) * 4) as usize;
            rgba[idx] = 45;
            rgba[idx + 1] = 52;
            rgba[idx + 2] = 68;
            rgba[idx + 3] = 255;
        }
    }
    Texture::from_rgba(&rgba, size, size, FilterMode::Nearest).expect("valid swatch texture")
}

fn make_swatch_patch(phase: f32) -> Vec<u8> {
    let w = 64u32;
    let h = 64u32;
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let idx = ((y * w + x) * 4) as usize;
            let dx = x as f32 - 31.5;
            let dy = y as f32 - 31.5;
            let dist = (dx * dx + dy * dy).sqrt();
            let ring = ((dist * 0.25 - phase * 3.0).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
            rgba[idx] = (80.0 + 165.0 * ring) as u8;
            rgba[idx + 1] = (140.0 + 90.0 * (1.0 - ring)) as u8;
            rgba[idx + 2] = 235;
            rgba[idx + 3] = if dist < 29.0 { 255 } else { 40 };
        }
    }
    rgba
}

fn build_pencil_material(color: [f32; 4]) -> ShaderMaterial {
    ShaderMaterial::new(PENCIL_BRUSH_WGSL)
        .with_uniforms(&BrushUniforms {
            base_color: color,
            grain_scale: 0.75,
            hardness: 0.35,
            _pad: [0.0; 2],
        })
        .with_blending(BlendMode::Max)
}

fn render_initial_sketch(
    renderer: &mut Renderer<'_>,
    cam: &OrthographicCamera,
    ink_layer: &RenderTarget,
    stroke_layer: &RenderTarget,
    shade_layer: &RenderTarget,
) {
    // 1. Clear all offscreen layers to transparent [0, 0, 0, 0].
    renderer.set_render_target(Some(ink_layer));
    renderer.clear();
    renderer.set_render_target(Some(shade_layer));
    renderer.clear();

    // 2. Draw a curved pencil stroke with varying pressure/tilt/seed into temporary stroke_layer
    //    using BlendMode::Max so overlapping dabs do not exceed their pressure cap.
    renderer.set_render_target(Some(stroke_layer));
    renderer.clear();

    let dab_count = 72u32;
    let mut pencil_stroke = InstancedMesh::new(
        PlaneGeometry::new(34.0, 34.0),
        build_pencil_material([0.14, 0.16, 0.24, 0.85]),
        dab_count,
    );
    for i in 0..dab_count {
        let t = i as f32 / (dab_count - 1) as f32;
        let x = -270.0 + t * 540.0;
        let y = (t * std::f32::consts::TAU * 1.25).sin() * 110.0 + 35.0;
        let pressure = 0.25 + 0.75 * (t * std::f32::consts::PI).sin();
        let scale = 0.55 + 0.75 * pressure;
        let angle = t * 2.5;
        pencil_stroke.set_transform_at(i, Vec3::new(x, y, 0.0), angle, Vec2::splat(scale));
        pencil_stroke.set_custom_at(i, [pressure, (t * 4.0).cos() * 0.5, 0.2, i as f32 * 1.7]);
    }
    let mut stroke_scene = Scene::new();
    stroke_scene.add_instanced_mesh(pencil_stroke);
    renderer.render(&stroke_scene, cam);

    // 3. Draw a second translucent marker arc using MeshBasicMaterial + BlendMode::Max.
    renderer.set_render_target(Some(ink_layer));
    let mut bake_scene = Scene::new();
    bake_scene.add_mesh(Mesh::new(
        PlaneGeometry::new(CANVAS_WIDTH as f32, CANVAS_HEIGHT as f32),
        MeshBasicMaterial::new()
            .with_texture(stroke_layer)
            .with_blending(BlendMode::Normal),
    ));
    renderer.render(&bake_scene, cam);

    renderer.set_render_target(Some(stroke_layer));
    renderer.clear();
    let marker_count = 48u32;
    let mut marker_stroke = InstancedMesh::new(
        PlaneGeometry::new(42.0, 42.0),
        MeshBasicMaterial::new()
            .with_color([0.15, 0.55, 0.95, 1.0])
            .with_opacity(0.45)
            .with_blending(BlendMode::Max),
        marker_count,
    );
    for i in 0..marker_count {
        let t = i as f32 / (marker_count - 1) as f32;
        let x = -220.0 + t * 440.0;
        let y = -80.0 + (t * std::f32::consts::PI).sin() * 70.0;
        marker_stroke.set_transform_at(i, Vec3::new(x, y, 0.0), 0.0, Vec2::ONE);
    }
    let mut marker_scene = Scene::new();
    marker_scene.add_instanced_mesh(marker_stroke);
    renderer.render(&marker_scene, cam);

    renderer.set_render_target(Some(ink_layer));
    renderer.render(&bake_scene, cam);

    // 4. Carve an erased strip out of ink_layer using BlendMode::Erase (DestinationOut).
    let mut erase_scene = Scene::new();
    let mut eraser_quad = Mesh::new(
        PlaneGeometry::new(260.0, 34.0),
        MeshBasicMaterial::new()
            .with_opacity(0.85)
            .with_blending(BlendMode::Erase),
    );
    eraser_quad.rotation_z = -0.35;
    eraser_quad.position = Vec3::new(0.0, 15.0, 0.0);
    erase_scene.add_mesh(eraser_quad);
    renderer.render(&erase_scene, cam);

    // 5. Render a Dirty-Rect clipped badge into ink_layer using set_scissor_rect.
    //    Even though the mesh covers the full canvas, only [580, 380, 140, 140] is modified.
    renderer.set_scissor_rect(Some([580, 380, 140, 140]));
    let mut clipped_scene = Scene::new();
    clipped_scene.add_mesh(Mesh::new(
        PlaneGeometry::new(CANVAS_WIDTH as f32, CANVAS_HEIGHT as f32),
        MeshBasicMaterial::new()
            .with_color([0.92, 0.38, 0.28, 1.0])
            .with_opacity(0.8),
    ));
    renderer.render(&clipped_scene, cam);
    renderer.set_scissor_rect(None);

    // 6. Paint soft shading onto shade_layer (composited later onto paper with BlendMode::Multiply).
    renderer.set_render_target(Some(shade_layer));
    let mut shade_scene = Scene::new();
    let mut shadow_band = Mesh::new(
        PlaneGeometry::new(500.0, 180.0),
        MeshBasicMaterial::new()
            .with_color([0.95, 0.72, 0.42, 1.0])
            .with_opacity(0.65),
    );
    shadow_band.position = Vec3::new(-40.0, -20.0, 0.0);
    shadow_band.rotation_z = 0.12;
    shade_scene.add_mesh(shadow_band);
    renderer.render(&shade_scene, cam);

    // 7. Return render target to the screen.
    renderer.set_render_target(None);
}

struct AppState {
    window: Arc<Window>,
    renderer: Renderer<'static>,
    camera: OrthographicCamera,
    canvas_camera: OrthographicCamera,
    ink_layer: RenderTarget,
    stroke_layer: RenderTarget,
    swatch_tex: Texture,
    display_scene: Scene,
    active_stroke_mesh: InstancedMesh,
    cursor_pos_px: Vec2,
    last_stamp_px: Option<Vec2>,
    left_down: bool,
    right_down: bool,
    stamp_count: u32,
    tile_snapshot: Option<Vec<u8>>,
    start_time: Instant,
    last_swatch_tick: u32,
}

impl AppState {
    fn window_px_to_canvas_world(&self, pos: PhysicalPosition<f64>) -> (Vec2, Vec2) {
        let win_w = self.renderer.width().max(1) as f32;
        let win_h = self.renderer.height().max(1) as f32;
        let cx = (pos.x as f32 / win_w) * CANVAS_WIDTH as f32;
        let cy = (pos.y as f32 / win_h) * CANVAS_HEIGHT as f32;
        let wx = cx - CANVAS_WIDTH as f32 * 0.5;
        let wy = CANVAS_HEIGHT as f32 * 0.5 - cy;
        (Vec2::new(cx, cy), Vec2::new(wx, wy))
    }

    fn append_pencil_dab(&mut self, canvas_px: Vec2, world_pos: Vec2) {
        if self.stamp_count >= MAX_STAMPS_PER_STROKE {
            return;
        }
        let delta = self
            .last_stamp_px
            .map_or(Vec2::ZERO, |prev| canvas_px - prev);
        let speed = delta.length();
        let pressure = (0.35 + (1.0 / (1.0 + speed * 0.04)) * 0.65).clamp(0.25, 1.0);
        let tilt = if speed > 0.5 {
            (delta / speed) * 0.6
        } else {
            Vec2::new(0.2, 0.1)
        };

        let idx = self.stamp_count;
        self.stamp_count += 1;
        self.active_stroke_mesh.count = self.stamp_count;
        self.active_stroke_mesh.set_transform_at(
            idx,
            Vec3::new(world_pos.x, world_pos.y, 0.0),
            tilt.y.atan2(tilt.x),
            Vec2::splat(0.6 + 0.6 * pressure),
        );
        self.active_stroke_mesh
            .set_custom_at(idx, [pressure, tilt.x, tilt.y, idx as f32 * 2.13]);

        // Re-render current stroke stamps into stroke_layer.
        self.renderer.set_render_target(Some(&self.stroke_layer));
        self.renderer.clear();
        let mut stroke_scene = Scene::new();
        stroke_scene.add_instanced_mesh(self.active_stroke_mesh.clone());
        self.renderer.render(&stroke_scene, &self.canvas_camera);
        self.renderer.set_render_target(None);
        self.last_stamp_px = Some(canvas_px);
    }

    fn bake_stroke_to_ink(&mut self) {
        if self.stamp_count == 0 {
            return;
        }
        self.renderer.set_render_target(Some(&self.ink_layer));
        let mut bake_scene = Scene::new();
        bake_scene.add_mesh(Mesh::new(
            PlaneGeometry::new(CANVAS_WIDTH as f32, CANVAS_HEIGHT as f32),
            MeshBasicMaterial::new()
                .with_texture(&self.stroke_layer)
                .with_blending(BlendMode::Normal),
        ));
        self.renderer.render(&bake_scene, &self.canvas_camera);

        self.renderer.set_render_target(Some(&self.stroke_layer));
        self.renderer.clear();
        self.renderer.set_render_target(None);
        self.stamp_count = 0;
        self.active_stroke_mesh.count = 0;
        self.last_stamp_px = None;
    }

    fn apply_dirty_rect_erase(&mut self, canvas_px: Vec2, world_pos: Vec2) {
        let radius = 24.0;
        let rx = (canvas_px.x - radius).max(0.0).floor() as u32;
        let ry = (canvas_px.y - radius).max(0.0).floor() as u32;
        let rw = (radius * 2.0).ceil() as u32;
        let rh = (radius * 2.0).ceil() as u32;

        self.renderer.set_render_target(Some(&self.ink_layer));
        self.renderer.set_scissor_rect(Some([rx, ry, rw, rh]));
        let mut erase_scene = Scene::new();
        let mut dab = Mesh::new(
            PlaneGeometry::new(radius * 2.0, radius * 2.0),
            MeshBasicMaterial::new()
                .with_opacity(0.65)
                .with_blending(BlendMode::Erase),
        );
        dab.position = Vec3::new(world_pos.x, world_pos.y, 0.0);
        erase_scene.add_mesh(dab);
        self.renderer.render(&erase_scene, &self.canvas_camera);
        self.renderer.set_scissor_rect(None);
        self.renderer.set_render_target(None);
    }

    fn snapshot_tile(&mut self) {
        let x = CANVAS_WIDTH / 2 - TILE_SIZE / 2;
        let y = CANVAS_HEIGHT / 2 - TILE_SIZE / 2;
        match pollster::block_on(self.ink_layer.read_pixels(x, y, TILE_SIZE, TILE_SIZE)) {
            Ok(bytes) => {
                let non_transparent = bytes.chunks_exact(4).filter(|px| px[3] > 0).count();
                println!(
                    "[demo_v02] read_pixels({x}, {y}, {TILE_SIZE}, {TILE_SIZE}) -> {} bytes, {non_transparent} non-transparent pixels",
                    bytes.len()
                );
                self.tile_snapshot = Some(bytes);
            }
            Err(err) => eprintln!("[demo_v02] read_pixels failed: {err}"),
        }
    }

    fn restore_tile(&mut self) {
        let Some(bytes) = self.tile_snapshot.as_ref() else {
            println!("[demo_v02] No tile snapshot yet (press S first)");
            return;
        };
        let x = CANVAS_WIDTH / 2 - TILE_SIZE / 2;
        let y = CANVAS_HEIGHT / 2 - TILE_SIZE / 2;
        if let Err(err) = self
            .ink_layer
            .write_region(x, y, TILE_SIZE, TILE_SIZE, bytes)
        {
            eprintln!("[demo_v02] write_region restore failed: {err}");
        } else {
            println!(
                "[demo_v02] Restored {TILE_SIZE}x{TILE_SIZE} tile at ({x}, {y}) via write_region"
            );
        }
    }
}

#[derive(Default)]
struct DemoV02App {
    state: Option<AppState>,
}

impl ApplicationHandler for DemoV02App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }

        let attrs = WindowAttributes::default()
            .with_title("vellum v0.2 - RenderTarget, Erase/Max/Multiply, Scissor, write_region/read_pixels, set_custom_at (LMB=Paint RMB=Erase C=Clear S=Snapshot U=Restore)")
            .with_inner_size(LogicalSize::new(CANVAS_WIDTH as f64, CANVAS_HEIGHT as f64));
        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .expect("failed to create window"),
        );
        let size = window.inner_size();

        let mut renderer =
            pollster::block_on(Renderer::new(Arc::clone(&window), size.width, size.height))
                .expect("failed to initialize Renderer");
        renderer.clear_color = wgpu::Color {
            r: 0.14,
            g: 0.15,
            b: 0.18,
            a: 1.0,
        };

        let canvas_cam = canvas_camera();
        let hw = size.width.max(1) as f32 * 0.5;
        let hh = size.height.max(1) as f32 * 0.5;
        let camera = OrthographicCamera::new(-hw, hw, hh, -hh, -10.0, 10.0);

        let ink_layer = RenderTarget::new(CANVAS_WIDTH, CANVAS_HEIGHT);
        let stroke_layer = RenderTarget::new(CANVAS_WIDTH, CANVAS_HEIGHT);
        let shade_layer = RenderTarget::new(CANVAS_WIDTH, CANVAS_HEIGHT);

        render_initial_sketch(
            &mut renderer,
            &canvas_cam,
            &ink_layer,
            &stroke_layer,
            &shade_layer,
        );

        let swatch_tex = build_swatch_texture();
        swatch_tex
            .write_region(32, 32, 64, 64, &make_swatch_patch(0.0))
            .expect("valid swatch patch");

        // Display scene compositing paper + ink_layer + stroke_layer + multiply shade_layer + UI guides.
        let mut display_scene = Scene::new();
        display_scene.add_mesh(Mesh::new(
            PlaneGeometry::new(CANVAS_WIDTH as f32, CANVAS_HEIGHT as f32),
            MeshBasicMaterial::new()
                .with_texture(build_paper_texture())
                .with_uv_repeat(Vec2::new(12.5, 9.375)),
        ));
        display_scene.add_mesh(Mesh::new(
            PlaneGeometry::new(CANVAS_WIDTH as f32, CANVAS_HEIGHT as f32),
            MeshBasicMaterial::new()
                .with_texture(&ink_layer)
                .with_blending(BlendMode::Normal),
        ));
        display_scene.add_mesh(Mesh::new(
            PlaneGeometry::new(CANVAS_WIDTH as f32, CANVAS_HEIGHT as f32),
            MeshBasicMaterial::new()
                .with_texture(&stroke_layer)
                .with_blending(BlendMode::Normal),
        ));
        display_scene.add_mesh(Mesh::new(
            PlaneGeometry::new(CANVAS_WIDTH as f32, CANVAS_HEIGHT as f32),
            MeshBasicMaterial::new()
                .with_texture(&shade_layer)
                .with_blending(BlendMode::Multiply),
        ));

        // Frame around the scissored badge [580, 380, 140, 140] -> center (250, -150).
        let mut scissor_guide = Mesh::new(
            LineGeometry::rect(144.0, 144.0),
            LineBasicMaterial::new()
                .with_color([1.0, 0.85, 0.25, 0.9])
                .with_topology(LineTopology::LineList),
        );
        scissor_guide.position = Vec3::new(250.0, -150.0, 0.0);
        display_scene.add_mesh(scissor_guide);

        // Live write_region swatch preview in top-left corner.
        let mut swatch_card = Mesh::new(
            PlaneGeometry::new(96.0, 96.0),
            MeshBasicMaterial::new().with_texture(swatch_tex.clone()),
        );
        swatch_card.position = Vec3::new(-330.0, 230.0, 0.0);
        display_scene.add_mesh(swatch_card);

        let mut active_stroke_mesh = InstancedMesh::new(
            PlaneGeometry::new(30.0, 30.0),
            build_pencil_material([0.1, 0.12, 0.2, 0.9]),
            MAX_STAMPS_PER_STROKE,
        );
        active_stroke_mesh.count = 0;

        let mut app_state = AppState {
            window,
            renderer,
            camera,
            canvas_camera: canvas_cam,
            ink_layer,
            stroke_layer,
            swatch_tex,
            display_scene,
            active_stroke_mesh,
            cursor_pos_px: Vec2::ZERO,
            last_stamp_px: None,
            left_down: false,
            right_down: false,
            stamp_count: 0,
            tile_snapshot: None,
            start_time: Instant::now(),
            last_swatch_tick: 0,
        };
        app_state.snapshot_tile();
        self.state = Some(app_state);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        let Some(state) = self.state.as_mut() else {
            return;
        };

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(new_size) => {
                state.renderer.resize(new_size.width, new_size.height);
                if new_size.width > 0 && new_size.height > 0 {
                    let hw = new_size.width as f32 * 0.5;
                    let hh = new_size.height as f32 * 0.5;
                    state.camera.set_bounds(-hw, hw, hh, -hh);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let (canvas_px, world_pos) = state.window_px_to_canvas_world(position);
                state.cursor_pos_px = canvas_px;
                if state.left_down {
                    state.append_pencil_dab(canvas_px, world_pos);
                } else if state.right_down {
                    state.apply_dirty_rect_erase(canvas_px, world_pos);
                }
            }
            WindowEvent::MouseInput {
                state: btn_state,
                button,
                ..
            } => {
                let pressed = btn_state == ElementState::Pressed;
                let canvas_px = state.cursor_pos_px;
                let world_pos = Vec2::new(
                    canvas_px.x - CANVAS_WIDTH as f32 * 0.5,
                    CANVAS_HEIGHT as f32 * 0.5 - canvas_px.y,
                );
                match button {
                    MouseButton::Left => {
                        state.left_down = pressed;
                        if pressed {
                            state.stamp_count = 0;
                            state.last_stamp_px = None;
                            state.append_pencil_dab(canvas_px, world_pos);
                        } else {
                            state.bake_stroke_to_ink();
                        }
                    }
                    MouseButton::Right => {
                        state.right_down = pressed;
                        if pressed {
                            state.apply_dirty_rect_erase(canvas_px, world_pos);
                        }
                    }
                    _ => {}
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed {
                    match event.physical_key {
                        PhysicalKey::Code(KeyCode::KeyC) => {
                            state.renderer.set_render_target(Some(&state.ink_layer));
                            state.renderer.clear();
                            state.renderer.set_render_target(None);
                        }
                        PhysicalKey::Code(KeyCode::KeyS) => state.snapshot_tile(),
                        PhysicalKey::Code(KeyCode::KeyU) => state.restore_tile(),
                        _ => {}
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                let elapsed = state.start_time.elapsed().as_secs_f32();
                let tick = (elapsed * 12.0) as u32;
                if tick != state.last_swatch_tick {
                    state.last_swatch_tick = tick;
                    let _ =
                        state
                            .swatch_tex
                            .write_region(32, 32, 64, 64, &make_swatch_patch(elapsed));
                }

                state.renderer.render(&state.display_scene, &state.camera);
                state.window.request_redraw();
            }
            _ => {}
        }
    }
}

fn main() {
    let event_loop = EventLoop::new().expect("failed to create event loop");
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = DemoV02App::default();
    event_loop.run_app(&mut app).expect("event loop failed");
}
