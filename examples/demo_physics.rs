use std::sync::Arc;
use std::time::Instant;

use glam::{Vec2, Vec3};
use vellum::{
    BodyType, CollisionEventKind, FilterMode, Group, Mesh, MeshBasicMaterial, ObjectId,
    OrthographicCamera, PhysicsBodyDesc, PhysicsBodyId, PhysicsWorld, PlaneGeometry, Renderer,
    Scene, Texture,
};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowAttributes, WindowId};

const WINDOW_WIDTH: u32 = 960;
const WINDOW_HEIGHT: u32 = 720;
/// Viewport half-height in world units (meters). Half-width adapts to window aspect ratio.
const VIEW_HALF_HEIGHT: f32 = 10.0;
const FIXED_DT: f32 = 1.0 / 60.0;

fn create_box_texture() -> Texture {
    let size = 64u32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let idx = ((y * size + x) * 4) as usize;
            let border = x < 4 || y < 4 || x >= size - 4 || y >= size - 4;
            let diag = (x as i32 - y as i32).abs() < 3;
            if border {
                rgba[idx] = 245;
                rgba[idx + 1] = 215;
                rgba[idx + 2] = 140;
                rgba[idx + 3] = 255;
            } else if diag {
                rgba[idx] = 215;
                rgba[idx + 1] = 165;
                rgba[idx + 2] = 95;
                rgba[idx + 3] = 255;
            } else {
                rgba[idx] = 160;
                rgba[idx + 1] = 110;
                rgba[idx + 2] = 65;
                rgba[idx + 3] = 255;
            }
        }
    }
    Texture::from_rgba(&rgba, size, size, FilterMode::Linear).expect("valid box texture")
}

fn create_ball_texture() -> Texture {
    let size = 64u32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let center = (size as f32 - 1.0) * 0.5;
    let radius = size as f32 * 0.48;
    for y in 0..size {
        for x in 0..size {
            let idx = ((y * size + x) * 4) as usize;
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist <= radius {
                let edge = dist > radius - 3.0;
                let stripe = dy.abs() < 3.0 && dx > 0.0;
                if edge {
                    rgba[idx] = 255;
                    rgba[idx + 1] = 240;
                    rgba[idx + 2] = 220;
                    rgba[idx + 3] = 255;
                } else if stripe {
                    rgba[idx] = 255;
                    rgba[idx + 1] = 255;
                    rgba[idx + 2] = 255;
                    rgba[idx + 3] = 255;
                } else {
                    let shade = 1.0 - (dist / radius) * 0.35;
                    rgba[idx] = (235.0 * shade) as u8;
                    rgba[idx + 1] = (95.0 * shade) as u8;
                    rgba[idx + 2] = (75.0 * shade) as u8;
                    rgba[idx + 3] = 255;
                }
            } else {
                rgba[idx + 3] = 0;
            }
        }
    }
    Texture::from_rgba(&rgba, size, size, FilterMode::Linear).expect("valid ball texture")
}

fn make_camera(width: u32, height: u32) -> OrthographicCamera {
    let aspect = width.max(1) as f32 / height.max(1) as f32;
    let hh = VIEW_HALF_HEIGHT;
    let hw = hh * aspect;
    OrthographicCamera::new(-hw, hw, hh, -hh, -10.0, 10.0)
}

struct SpawnedItem {
    object_id: ObjectId,
    body_id: PhysicsBodyId,
}

struct AppState {
    window: Arc<Window>,
    renderer: Renderer<'static>,
    camera: OrthographicCamera,
    scene: Scene,
    physics: PhysicsWorld,
    world_group_id: ObjectId,
    debug_group_id: ObjectId,
    debug_visible: bool,
    box_tex: Texture,
    ball_tex: Texture,
    sensor_obj_id: ObjectId,
    sensor_body_id: PhysicsBodyId,
    player_body_id: PhysicsBodyId,
    resizable_obj_id: ObjectId,
    resizable_body_id: PhysicsBodyId,
    resizable_is_circle: bool,
    resizable_scale: f32,
    sensor_is_trigger: bool,
    spawned: Vec<SpawnedItem>,
    cursor_world: Vec2,
    keys_held: [bool; 4], // Left, Right, Up, Down
    last_frame: Instant,
    accumulator: f32,
}

impl AppState {
    fn new(window: Arc<Window>, renderer: Renderer<'static>, width: u32, height: u32) -> Self {
        let camera = make_camera(width, height);
        let box_tex = create_box_texture();
        let ball_tex = create_ball_texture();

        let mut scene = Scene::new();
        let mut world_group = Group::new();
        // Default gravity is downward (-Y): (0.0, -9.81).
        let mut physics = PhysicsWorld::new();
        physics.set_timestep(FIXED_DT);

        // 1. Fixed floor and side walls, created from Mesh bounds via `attach_mesh`.
        let mut floor = Mesh::new(
            PlaneGeometry::new(24.0, 1.0),
            MeshBasicMaterial::new().with_color([0.24, 0.28, 0.35, 1.0]),
        );
        floor.position = Vec3::new(0.0, -8.5, 0.0);
        let floor_id = world_group.add_mesh(floor.clone());
        physics.attach_mesh(floor_id, &floor, BodyType::Fixed);

        for (x, rot) in [(-11.8, 0.0), (11.8, 0.0)] {
            let mut wall = Mesh::new(
                PlaneGeometry::new(1.0, 17.0),
                MeshBasicMaterial::new().with_color([0.24, 0.28, 0.35, 1.0]),
            );
            wall.position = Vec3::new(x, -0.5, 0.0);
            wall.rotation_z = rot;
            let wall_id = world_group.add_mesh(wall.clone());
            physics.attach_mesh(wall_id, &wall, BodyType::Fixed);
        }

        // 2. Angled static ramps fitted directly from Mesh transforms.
        let mut ramp_left = Mesh::new(
            PlaneGeometry::new(8.5, 0.6),
            MeshBasicMaterial::new().with_color([0.30, 0.36, 0.46, 1.0]),
        );
        ramp_left.position = Vec3::new(-5.2, 1.8, 0.0);
        ramp_left.rotation_z = -0.26;
        let ramp_left_id = world_group.add_mesh(ramp_left.clone());
        physics.attach_mesh(ramp_left_id, &ramp_left, BodyType::Fixed);

        let mut ramp_right = Mesh::new(
            PlaneGeometry::new(8.5, 0.6),
            MeshBasicMaterial::new().with_color([0.30, 0.36, 0.46, 1.0]),
        );
        ramp_right.position = Vec3::new(5.2, -2.0, 0.0);
        ramp_right.rotation_z = 0.24;
        let ramp_right_id = world_group.add_mesh(ramp_right.clone());
        physics.attach_mesh(ramp_right_id, &ramp_right, BodyType::Fixed);

        // 3. Sensor trigger zone (overlapping objects pass through & trigger highlight).
        let mut sensor_mesh = Mesh::new(
            PlaneGeometry::new(5.5, 3.0),
            MeshBasicMaterial::new()
                .with_color([1.0, 0.8, 0.2, 1.0])
                .with_opacity(0.22),
        );
        sensor_mesh.position = Vec3::new(0.0, -5.8, 0.0);
        let sensor_obj_id = world_group.add_mesh(sensor_mesh.clone());
        let sensor_body_id = physics
            .attach_mesh_sensor(sensor_obj_id, &sensor_mesh)
            .expect("sensor mesh has valid bounds");

        // 4. Kinematic player ball controlled with WASD / Arrow keys.
        let mut player_mesh = Mesh::new(
            PlaneGeometry::new(1.8, 1.8),
            MeshBasicMaterial::new()
                .with_texture(ball_tex.clone())
                .with_color([0.45, 0.85, 1.0, 1.0]),
        );
        player_mesh.position = Vec3::new(0.0, -2.5, 0.2);
        let player_obj_id = world_group.add_mesh(player_mesh.clone());
        let player_body_id = physics
            .attach_mesh_circle(player_obj_id, &player_mesh, BodyType::KinematicPosition)
            .expect("player mesh has valid bounds");

        // 5. Resizable & shape-switchable dynamic object (keys Q/E resize, R toggles Rect/Circle).
        let mut resizable_mesh = Mesh::new(
            PlaneGeometry::new(1.8, 1.8),
            MeshBasicMaterial::new().with_texture(box_tex.clone()),
        );
        resizable_mesh.position = Vec3::new(-4.5, 6.5, 0.1);
        let resizable_obj_id = world_group.add_mesh(resizable_mesh.clone());
        let resizable_body_id = physics
            .attach_mesh(resizable_obj_id, &resizable_mesh, BodyType::Dynamic)
            .expect("resizable mesh has valid bounds");

        // 6. Add world_group first, then debug_group so wireframes always render on top.
        let world_group_id = scene.add_group(world_group);
        let debug_group_id = scene.add_group(Group::new());

        let mut app = Self {
            window,
            renderer,
            camera,
            scene,
            physics,
            world_group_id,
            debug_group_id,
            debug_visible: true,
            box_tex,
            ball_tex,
            sensor_obj_id,
            sensor_body_id,
            player_body_id,
            resizable_obj_id,
            resizable_body_id,
            resizable_is_circle: false,
            resizable_scale: 1.0,
            sensor_is_trigger: true,
            spawned: Vec::new(),
            cursor_world: Vec2::ZERO,
            keys_held: [false; 4],
            last_frame: Instant::now(),
            accumulator: 0.0,
        };

        app.spawn_initial_objects();
        app.refresh_debug_wireframes();
        app
    }

    fn spawn_initial_objects(&mut self) {
        for i in 0..4 {
            let x = -6.5 + i as f32 * 1.4;
            let y = 5.5 + (i % 2) as f32 * 1.6;
            self.spawn_box(Vec2::new(x, y));
        }
        for i in 0..4 {
            let x = 3.5 + i as f32 * 1.2;
            let y = 4.0 + i as f32 * 1.3;
            self.spawn_circle(Vec2::new(x, y));
        }
    }

    fn spawn_box(&mut self, pos: Vec2) {
        let mut mesh = Mesh::new(
            PlaneGeometry::new(1.2, 1.2),
            MeshBasicMaterial::new().with_texture(self.box_tex.clone()),
        );
        mesh.position = Vec3::new(pos.x, pos.y, 0.0);
        let Some(world_group) = self.scene.get_group_mut(self.world_group_id) else {
            return;
        };
        let object_id = world_group.add_mesh(mesh.clone());
        let desc = PhysicsBodyDesc::from_mesh(&mesh, BodyType::Dynamic)
            .expect("plane mesh")
            .with_restitution(0.25)
            .with_friction(0.6);
        let body_id = self.physics.add_body_for_object(object_id, desc);
        self.spawned.push(SpawnedItem { object_id, body_id });
    }

    fn spawn_circle(&mut self, pos: Vec2) {
        let mut mesh = Mesh::new(
            PlaneGeometry::new(1.2, 1.2),
            MeshBasicMaterial::new().with_texture(self.ball_tex.clone()),
        );
        mesh.position = Vec3::new(pos.x, pos.y, 0.0);
        let Some(world_group) = self.scene.get_group_mut(self.world_group_id) else {
            return;
        };
        let object_id = world_group.add_mesh(mesh.clone());
        let desc = PhysicsBodyDesc::circle_from_mesh(&mesh, BodyType::Dynamic)
            .expect("plane mesh")
            .with_restitution(0.65)
            .with_friction(0.35);
        let body_id = self.physics.add_body_for_object(object_id, desc);
        self.spawned.push(SpawnedItem { object_id, body_id });
    }

    fn apply_resizable_properties(&mut self) {
        let base_size = 1.8 * self.resizable_scale;
        if self.resizable_is_circle {
            self.physics
                .set_radius(self.resizable_body_id, base_size * 0.5);
        } else {
            self.physics
                .set_size(self.resizable_body_id, base_size, base_size);
        }
        if let Some(mesh) = self.scene.find_mesh_mut(self.resizable_obj_id) {
            mesh.scale = Vec2::splat(self.resizable_scale);
            if let Some(mat) = mesh.as_basic_material_mut() {
                mat.texture = Some(if self.resizable_is_circle {
                    self.ball_tex.clone()
                } else {
                    self.box_tex.clone()
                });
            }
        }
    }

    fn clear_spawned(&mut self) {
        for item in self.spawned.drain(..) {
            self.physics.remove_body(item.body_id);
            if let Some(world_group) = self.scene.get_group_mut(self.world_group_id) {
                world_group.remove(item.object_id);
            }
        }
        self.physics
            .set_position(self.resizable_body_id, Vec2::new(-4.5, 6.5));
        self.physics
            .set_velocity(self.resizable_body_id, Vec2::ZERO);
        self.spawn_initial_objects();
    }

    fn window_px_to_world(&self, pos: PhysicalPosition<f64>) -> Vec2 {
        let w = self.renderer.width().max(1) as f32;
        let h = self.renderer.height().max(1) as f32;
        let nx = (pos.x as f32 / w) * 2.0 - 1.0;
        let ny = 1.0 - (pos.y as f32 / h) * 2.0;
        let aspect = w / h;
        Vec2::new(nx * VIEW_HALF_HEIGHT * aspect, ny * VIEW_HALF_HEIGHT)
    }

    fn refresh_debug_wireframes(&mut self) {
        if let Some(debug_group) = self.scene.get_group_mut(self.debug_group_id) {
            debug_group.visible = self.debug_visible;
            if self.debug_visible {
                self.physics.sync_debug_group(debug_group);
            }
        }
    }

    fn step_simulation(&mut self, frame_dt: f32) {
        self.accumulator = (self.accumulator + frame_dt.min(0.1)).min(FIXED_DT * 4.0);

        while self.accumulator >= FIXED_DT {
            // Move kinematic player body via keyboard input.
            let mut move_dir = Vec2::ZERO;
            if self.keys_held[0] {
                move_dir.x -= 1.0;
            }
            if self.keys_held[1] {
                move_dir.x += 1.0;
            }
            if self.keys_held[2] {
                move_dir.y += 1.0;
            }
            if self.keys_held[3] {
                move_dir.y -= 1.0;
            }
            if move_dir.length_squared() > 0.0 {
                let speed = 8.0;
                if let Some(pos) = self.physics.position(self.player_body_id) {
                    let next_pos = pos + move_dir.normalize() * speed * FIXED_DT;
                    self.physics.set_position(self.player_body_id, next_pos);
                }
            }

            self.physics.step_and_sync(&mut self.scene);

            for ev in self.physics.collision_events() {
                if ev.is_sensor && ev.kind == CollisionEventKind::Started {
                    println!(
                        "[sensor] overlap started: {:?} <-> {:?} (objects: {:?} <-> {:?})",
                        ev.body_a, ev.body_b, ev.object_a, ev.object_b
                    );
                }
            }

            self.accumulator -= FIXED_DT;
        }

        // Highlight sensor zone when any body overlaps it (or show solid tint when toggled solid).
        let overlap_count = self.physics.active_overlaps(self.sensor_body_id).len();
        if let Some(sensor_mesh) = self.scene.find_mesh_mut(self.sensor_obj_id) {
            if let Some(mat) = sensor_mesh.as_basic_material_mut() {
                if !self.sensor_is_trigger {
                    mat.color = [0.35, 0.72, 0.95, 1.0];
                    mat.opacity = 0.75;
                } else if overlap_count > 0 {
                    mat.color = [0.3, 1.0, 0.55, 1.0];
                    mat.opacity = 0.42;
                } else {
                    mat.color = [1.0, 0.8, 0.2, 1.0];
                    mat.opacity = 0.22;
                }
            }
        }

        // Keep debug wireframes at the end of scene draw order and updated with current poses.
        self.refresh_debug_wireframes();
    }
}

#[derive(Default)]
struct DemoPhysicsApp {
    state: Option<AppState>,
}

impl ApplicationHandler for DemoPhysicsApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }

        let attrs = WindowAttributes::default()
            .with_title("vellum v0.2.1 Physics Demo (LMB=Box RMB=Circle WASD=Move Space=Wireframe Q/E=Resize R=Shape T=Sensor/Solid G=Gravity C=Reset)")
            .with_inner_size(LogicalSize::new(WINDOW_WIDTH as f64, WINDOW_HEIGHT as f64));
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
            r: 0.09,
            g: 0.11,
            b: 0.15,
            a: 1.0,
        };

        self.state = Some(AppState::new(window, renderer, size.width, size.height));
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
                    state.camera = make_camera(new_size.width, new_size.height);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                state.cursor_world = state.window_px_to_world(position);
            }
            WindowEvent::MouseInput {
                state: btn_state,
                button,
                ..
            } => {
                if btn_state == ElementState::Pressed {
                    match button {
                        MouseButton::Left => state.spawn_box(state.cursor_world),
                        MouseButton::Right => state.spawn_circle(state.cursor_world),
                        _ => {}
                    }
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let pressed = event.state == ElementState::Pressed;
                match event.physical_key {
                    PhysicalKey::Code(KeyCode::KeyA) | PhysicalKey::Code(KeyCode::ArrowLeft) => {
                        state.keys_held[0] = pressed;
                    }
                    PhysicalKey::Code(KeyCode::KeyD) | PhysicalKey::Code(KeyCode::ArrowRight) => {
                        state.keys_held[1] = pressed;
                    }
                    PhysicalKey::Code(KeyCode::KeyW) | PhysicalKey::Code(KeyCode::ArrowUp) => {
                        state.keys_held[2] = pressed;
                    }
                    PhysicalKey::Code(KeyCode::KeyS) | PhysicalKey::Code(KeyCode::ArrowDown) => {
                        state.keys_held[3] = pressed;
                    }
                    PhysicalKey::Code(KeyCode::Space) if pressed => {
                        state.debug_visible = !state.debug_visible;
                        println!("[debug] wireframe = {}", state.debug_visible);
                    }
                    PhysicalKey::Code(KeyCode::KeyQ) if pressed => {
                        state.resizable_scale = (state.resizable_scale - 0.2).max(0.4);
                        state.apply_resizable_properties();
                        println!("[resize] scale = {:.2}", state.resizable_scale);
                    }
                    PhysicalKey::Code(KeyCode::KeyE) if pressed => {
                        state.resizable_scale = (state.resizable_scale + 0.2).min(2.6);
                        state.apply_resizable_properties();
                        println!("[resize] scale = {:.2}", state.resizable_scale);
                    }
                    PhysicalKey::Code(KeyCode::KeyR) if pressed => {
                        state.resizable_is_circle = !state.resizable_is_circle;
                        state.apply_resizable_properties();
                        println!(
                            "[shape] shape = {:?}",
                            state.physics.shape(state.resizable_body_id)
                        );
                    }
                    PhysicalKey::Code(KeyCode::KeyT) if pressed => {
                        state.sensor_is_trigger = !state.sensor_is_trigger;
                        state
                            .physics
                            .set_sensor(state.sensor_body_id, state.sensor_is_trigger);
                        println!("[sensor] is_sensor = {}", state.sensor_is_trigger);
                    }
                    PhysicalKey::Code(KeyCode::KeyG) if pressed => {
                        let current = state.physics.gravity();
                        state.physics.set_gravity(Vec2::new(current.x, -current.y));
                        println!("[gravity] {:?}", state.physics.gravity());
                    }
                    PhysicalKey::Code(KeyCode::KeyC) if pressed => {
                        state.clear_spawned();
                    }
                    _ => {}
                }
            }
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                let dt = (now - state.last_frame).as_secs_f32();
                state.last_frame = now;

                state.step_simulation(dt);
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
    let mut app = DemoPhysicsApp::default();
    event_loop.run_app(&mut app).expect("event loop failed");
}
