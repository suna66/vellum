use std::sync::Arc;
use std::time::Instant;

use bytemuck::{Pod, Zeroable};
use glam::{Vec2, Vec3};
use slate::{
    BlendMode, FilterMode, InstancedMesh, LineBasicMaterial, LineGeometry, LineTopology, Mesh,
    MeshBasicMaterial, ObjectId, OrthographicCamera, PlaneGeometry, Renderer, Scene,
    ShaderMaterial, Texture,
};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowAttributes, WindowId};

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
struct GridUniforms {
    grid_color: [f32; 4],
    bg_color: [f32; 4],
    grid_size: f32,
    line_width: f32,
    time: f32,
    _pad: f32,
}

const GRID_FRAGMENT_WGSL: &str = r#"
struct GridUniforms {
    grid_color: vec4<f32>,
    bg_color: vec4<f32>,
    grid_size: f32,
    line_width: f32,
    time: f32,
    _pad: f32,
}

@group(1) @binding(1)
var<uniform> u: GridUniforms;

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let scrolled = in.world_position.xy + vec2<f32>(u.time * 18.0, u.time * 9.0);
    let cell = abs(fract(scrolled / u.grid_size - 0.5) - 0.5) * u.grid_size;
    let dist = min(cell.x, cell.y);
    let line_alpha = 1.0 - smoothstep(0.0, u.line_width, dist);
    return mix(u.bg_color, u.grid_color, line_alpha);
}
"#;

/// Creates an asymmetric 64x64 RGBA sprite texture so rotation and horizontal flipping are obvious.
fn create_arrow_sprite_texture() -> Texture {
    let size = 64u32;
    let mut data = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let idx = ((y * size + x) * 4) as usize;
            let fx = x as f32 / size as f32;
            let fy = y as f32 / size as f32;
            let in_arrow = (fx > 0.15 && fx < 0.65 && (fy - 0.5).abs() < 0.16)
                || (fx >= 0.55 && (fy - 0.5).abs() < (0.9 - fx) * 1.1);
            if in_arrow {
                data[idx] = 255;
                data[idx + 1] = 230;
                data[idx + 2] = 90;
                data[idx + 3] = 255;
            } else {
                let border = x < 3 || y < 3 || x >= size - 3 || y >= size - 3;
                data[idx] = if border { 255 } else { 40 };
                data[idx + 1] = if border { 255 } else { 140 };
                data[idx + 2] = if border { 255 } else { 220 };
                data[idx + 3] = 220;
            }
        }
    }
    Texture::from_rgba(&data, size, size, FilterMode::Nearest).expect("valid sprite RGBA data")
}

struct AppState {
    window: Arc<Window>,
    renderer: Renderer<'static>,
    camera: OrthographicCamera,
    scene: Scene,
    grid_id: ObjectId,
    hero_id: ObjectId,
    glow_id: ObjectId,
    selection_box_id: ObjectId,
    wave_line_id: ObjectId,
    swarm_id: ObjectId,
    start_time: Instant,
}

#[derive(Default)]
struct DemoApp {
    state: Option<AppState>,
}

impl ApplicationHandler for DemoApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }

        let attrs = WindowAttributes::default()
            .with_title("plane.rs - Mesh, InstancedMesh, ShaderMaterial & LineBasicMaterial Demo")
            .with_inner_size(LogicalSize::new(800.0, 600.0));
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
            r: 0.08,
            g: 0.10,
            b: 0.14,
            a: 1.0,
        };

        let hw = size.width.max(1) as f32 * 0.5;
        let hh = size.height.max(1) as f32 * 0.5;
        let camera = OrthographicCamera::new(-hw, hw, hh, -hh, -10.0, 10.0);

        let sprite_tex = create_arrow_sprite_texture();
        let mut scene = Scene::new();

        // 1. Procedural scrolling grid background via ShaderMaterial.
        let grid_uniforms = GridUniforms {
            grid_color: [0.22, 0.30, 0.42, 1.0],
            bg_color: [0.07, 0.09, 0.13, 1.0],
            grid_size: 40.0,
            line_width: 1.5,
            time: 0.0,
            _pad: 0.0,
        };
        let grid_bg = Mesh::new(
            PlaneGeometry::new(2000.0, 2000.0),
            ShaderMaterial::new(GRID_FRAGMENT_WGSL).with_uniforms(&grid_uniforms),
        );
        let grid_id = scene.add_mesh(grid_bg);

        // 2. Standard Mesh with rotation and horizontal flip.
        let mut hero = Mesh::new(
            PlaneGeometry::new(110.0, 110.0),
            MeshBasicMaterial::new()
                .with_texture(sprite_tex.clone())
                .with_opacity(0.95),
        );
        hero.position = Vec3::new(-180.0, 0.0, 0.0);
        let hero_id = scene.add_mesh(hero);

        // 3. Additive glow overlay on top of hero.
        let mut glow = Mesh::new(
            PlaneGeometry::new(150.0, 150.0),
            MeshBasicMaterial::new()
                .with_color([0.3, 0.7, 1.0, 1.0])
                .with_opacity(0.35)
                .with_blending(BlendMode::Additive),
        );
        glow.position = Vec3::new(-180.0, 0.0, 0.0);
        let glow_id = scene.add_mesh(glow);

        // 4. Selection frame around hero using LineBasicMaterial (LineList).
        let mut selection_box = Mesh::new(
            LineGeometry::rect(136.0, 136.0),
            LineBasicMaterial::new()
                .with_color([0.35, 0.95, 0.65, 1.0])
                .with_topology(LineTopology::LineList),
        );
        selection_box.position = Vec3::new(-180.0, 0.0, 0.0);
        let selection_box_id = scene.add_mesh(selection_box);

        // 5. Polyline vector path using LineBasicMaterial (LineStrip).
        let wave_points: Vec<Vec2> = (0..=40)
            .map(|i| {
                let t = i as f32 / 40.0;
                Vec2::new(
                    (t - 0.5) * 600.0,
                    (t * std::f32::consts::TAU * 2.0).sin() * 24.0,
                )
            })
            .collect();
        let mut wave_line = Mesh::new(
            LineGeometry::from_points_2d(&wave_points),
            LineBasicMaterial::new()
                .with_color([1.0, 0.75, 0.25, 0.9])
                .with_topology(LineTopology::LineStrip),
        );
        wave_line.position = Vec3::new(0.0, -210.0, 0.0);
        let wave_line_id = scene.add_mesh(wave_line);

        // 6. InstancedMesh orbiting and flipping instances.
        let instance_count = 8u32;
        let mut swarm = InstancedMesh::new(
            PlaneGeometry::new(56.0, 56.0),
            MeshBasicMaterial::new().with_texture(sprite_tex),
            instance_count,
        );
        swarm.position = Vec3::new(140.0, 0.0, 0.0);
        let swarm_id = scene.add_instanced_mesh(swarm);

        self.state = Some(AppState {
            window,
            renderer,
            camera,
            scene,
            grid_id,
            hero_id,
            glow_id,
            selection_box_id,
            wave_line_id,
            swarm_id,
            start_time: Instant::now(),
        });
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
            WindowEvent::RedrawRequested => {
                let elapsed = state.start_time.elapsed().as_secs_f32();

                if let Some(grid) = state.scene.get_mesh_mut(state.grid_id) {
                    if let Some(shader) = grid.as_shader_material_mut() {
                        shader.set_uniforms(&GridUniforms {
                            grid_color: [0.22, 0.30, 0.42, 1.0],
                            bg_color: [0.07, 0.09, 0.13, 1.0],
                            grid_size: 40.0,
                            line_width: 1.5,
                            time: elapsed,
                            _pad: 0.0,
                        });
                    }
                }

                if let Some(hero) = state.scene.get_mesh_mut(state.hero_id) {
                    hero.rotation_z = elapsed * 0.9;
                    // Flip horizontally every second to verify negative scale without culling.
                    let flip_x = if (elapsed as u32) % 2 == 1 { -1.0 } else { 1.0 };
                    hero.scale = Vec2::new(flip_x, 1.0);
                }

                if let Some(glow) = state.scene.get_mesh_mut(state.glow_id) {
                    glow.rotation_z = -elapsed * 0.5;
                }

                if let Some(selection) = state.scene.get_mesh_mut(state.selection_box_id) {
                    let pulse = 1.0 + (elapsed * 3.0).sin() * 0.05;
                    selection.scale = Vec2::splat(pulse);
                }

                if let Some(wave) = state.scene.get_mesh_mut(state.wave_line_id) {
                    wave.position.y = -210.0 + (elapsed * 2.0).sin() * 12.0;
                }

                if let Some(swarm) = state.scene.get_instanced_mesh_mut(state.swarm_id) {
                    let total = swarm.max_count();
                    for i in 0..total {
                        let angle = elapsed + (i as f32 / total as f32) * std::f32::consts::TAU;
                        let radius = 140.0;
                        let pos = Vec3::new(angle.cos() * radius, angle.sin() * radius, 0.0);
                        let flip_x = if i % 2 == 0 { 1.0 } else { -1.0 };
                        swarm.set_transform_at(i, pos, angle, Vec2::new(flip_x, 1.0));
                        let hue = i as f32 / total as f32;
                        swarm.set_color_at(i, [1.0 - hue * 0.5, 0.6 + hue * 0.4, 1.0, 0.9]);
                    }
                }

                state.renderer.render(&state.scene, &state.camera);
                state.window.request_redraw();
            }
            _ => {}
        }
    }
}

fn main() {
    let event_loop = EventLoop::new().expect("failed to create event loop");
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = DemoApp::default();
    event_loop.run_app(&mut app).expect("event loop failed");
}
