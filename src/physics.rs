use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use glam::Vec2;
use rapier2d::dynamics::{RigidBodyBuilder, RigidBodyHandle, RigidBodySet, RigidBodyType};
use rapier2d::geometry::{
    ActiveCollisionTypes, ColliderBuilder, ColliderHandle, ColliderSet, CollisionEventFlags,
    SharedShape,
};
use rapier2d::math::{rotation_from_angle, Vector};
use rapier2d::pipeline::{ActiveEvents, EventHandler, PhysicsWorld as RapierPhysicsWorld};

use crate::geometries::{Geometry, LineGeometry, Vertex};
use crate::materials::{LineBasicMaterial, LineTopology};
use crate::mesh::Mesh;
use crate::scene::{Group, ObjectId, Scene};

static NEXT_PHYSICS_BODY_ID: AtomicU64 = AtomicU64::new(1);

fn next_physics_body_id() -> PhysicsBodyId {
    PhysicsBodyId(NEXT_PHYSICS_BODY_ID.fetch_add(1, Ordering::Relaxed))
}

#[inline]
fn to_rapier_vec(v: Vec2) -> Vector {
    Vector::new(v.x, v.y)
}

#[inline]
fn from_rapier_vec(v: Vector) -> Vec2 {
    Vec2::new(v.x, v.y)
}

/// Opaque handle identifying a physics body inside a [`PhysicsWorld`].
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct PhysicsBodyId(u64);

/// Motion behavior of a rigid body in the 2D physics world.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum BodyType {
    /// Simulated by forces, gravity, and collisions.
    #[default]
    Dynamic,
    /// Immovable static body (walls, floors, fixed trigger zones).
    Fixed,
    /// Moved by setting target positions directly; pushes dynamic bodies.
    KinematicPosition,
    /// Moved by setting velocities directly; unaffected by forces or gravity.
    KinematicVelocity,
}

impl From<BodyType> for RigidBodyType {
    fn from(value: BodyType) -> Self {
        match value {
            BodyType::Dynamic => RigidBodyType::Dynamic,
            BodyType::Fixed => RigidBodyType::Fixed,
            BodyType::KinematicPosition => RigidBodyType::KinematicPositionBased,
            BodyType::KinematicVelocity => RigidBodyType::KinematicVelocityBased,
        }
    }
}

impl From<RigidBodyType> for BodyType {
    fn from(value: RigidBodyType) -> Self {
        match value {
            RigidBodyType::Dynamic => BodyType::Dynamic,
            RigidBodyType::Fixed => BodyType::Fixed,
            RigidBodyType::KinematicPositionBased => BodyType::KinematicPosition,
            RigidBodyType::KinematicVelocityBased => BodyType::KinematicVelocity,
            RigidBodyType::SoftFrame => BodyType::Dynamic,
        }
    }
}

/// 2D collision shape attached to a physics body.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum ColliderShape {
    /// Axis-aligned rectangle centered at the collider's local origin (`width x height`).
    Rect { width: f32, height: f32 },
    /// Circle centered at the collider's local origin with `radius`.
    Circle { radius: f32 },
}

impl ColliderShape {
    /// Creates a rectangular collider shape with full extents `width` and `height`.
    pub fn rect(width: f32, height: f32) -> Self {
        Self::Rect { width, height }
    }

    /// Creates a circular collider shape with the given `radius`.
    pub fn circle(radius: f32) -> Self {
        Self::Circle { radius }
    }

    /// Computes a rectangular collider shape fitted to `mesh`'s geometry and `scale`.
    ///
    /// Returns `None` if `mesh` uses an empty `LineGeometry`.
    pub fn from_mesh(mesh: &Mesh) -> Option<Self> {
        let (_, size) = mesh_local_bounds(mesh)?;
        Some(Self::Rect {
            width: size.x,
            height: size.y,
        })
    }

    /// Computes a circular collider shape inscribed inside `mesh`'s scaled bounding box.
    ///
    /// Returns `None` if `mesh` uses an empty `LineGeometry`.
    pub fn circle_from_mesh(mesh: &Mesh) -> Option<Self> {
        let (_, size) = mesh_local_bounds(mesh)?;
        Some(Self::Circle {
            radius: (size.x.min(size.y) * 0.5).max(1e-4),
        })
    }

    fn to_rapier_shape(self) -> SharedShape {
        match self {
            Self::Rect { width, height } => {
                let hx = (width.abs() * 0.5).max(1e-4);
                let hy = (height.abs() * 0.5).max(1e-4);
                SharedShape::cuboid(hx, hy)
            }
            Self::Circle { radius } => SharedShape::ball(radius.abs().max(1e-4)),
        }
    }
}

fn mesh_local_bounds(mesh: &Mesh) -> Option<(Vec2, Vec2)> {
    match &mesh.geometry {
        Geometry::Plane(plane) => {
            let width = (plane.width() * mesh.scale.x.abs()).max(1e-4);
            let height = (plane.height() * mesh.scale.y.abs()).max(1e-4);
            Some((Vec2::ZERO, Vec2::new(width, height)))
        }
        Geometry::Line(line) => {
            let verts = line.vertices();
            if verts.is_empty() {
                return None;
            }
            let mut min_x = f32::INFINITY;
            let mut max_x = f32::NEG_INFINITY;
            let mut min_y = f32::INFINITY;
            let mut max_y = f32::NEG_INFINITY;
            for v in verts {
                let x = v.position[0] * mesh.scale.x;
                let y = v.position[1] * mesh.scale.y;
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
            let center = Vec2::new((min_x + max_x) * 0.5, (min_y + max_y) * 0.5);
            let size = Vec2::new((max_x - min_x).max(1e-4), (max_y - min_y).max(1e-4));
            Some((center, size))
        }
    }
}

/// Configuration descriptor for creating a physics body in [`PhysicsWorld`].
#[derive(Clone, Debug, PartialEq)]
pub struct PhysicsBodyDesc {
    pub body_type: BodyType,
    pub shape: ColliderShape,
    pub position: Vec2,
    pub rotation_z: f32,
    pub collider_offset: Vec2,
    pub is_sensor: bool,
    pub restitution: f32,
    pub friction: f32,
    pub density: f32,
    pub linear_damping: f32,
    pub angular_damping: f32,
    pub gravity_scale: f32,
    pub lock_rotation: bool,
    pub ccd_enabled: bool,
}

impl PhysicsBodyDesc {
    /// Creates a new body descriptor with sensible defaults.
    pub fn new(body_type: BodyType, shape: ColliderShape) -> Self {
        Self {
            body_type,
            shape,
            position: Vec2::ZERO,
            rotation_z: 0.0,
            collider_offset: Vec2::ZERO,
            is_sensor: false,
            restitution: 0.2,
            friction: 0.5,
            density: 1.0,
            linear_damping: 0.0,
            angular_damping: 0.0,
            gravity_scale: 1.0,
            lock_rotation: false,
            ccd_enabled: false,
        }
    }

    /// Creates a dynamic body descriptor with the given shape.
    pub fn dynamic(shape: ColliderShape) -> Self {
        Self::new(BodyType::Dynamic, shape)
    }

    /// Creates a fixed (immovable) body descriptor with the given shape.
    pub fn fixed(shape: ColliderShape) -> Self {
        Self::new(BodyType::Fixed, shape)
    }

    /// Creates a position-based kinematic body descriptor with the given shape.
    pub fn kinematic_position(shape: ColliderShape) -> Self {
        Self::new(BodyType::KinematicPosition, shape)
    }

    /// Creates a velocity-based kinematic body descriptor with the given shape.
    pub fn kinematic_velocity(shape: ColliderShape) -> Self {
        Self::new(BodyType::KinematicVelocity, shape)
    }

    /// Creates a fixed sensor body descriptor (reports overlap events without physical collision).
    pub fn sensor(shape: ColliderShape) -> Self {
        Self::new(BodyType::Fixed, shape).with_sensor(true)
    }

    /// Builds a body descriptor fitted to `mesh`'s geometry, scale, position, and rotation.
    ///
    /// Uses a rectangular [`ColliderShape::Rect`] matching the mesh bounds.
    /// Returns `None` if `mesh` uses an empty `LineGeometry`.
    pub fn from_mesh(mesh: &Mesh, body_type: BodyType) -> Option<Self> {
        let (offset, size) = mesh_local_bounds(mesh)?;
        Some(
            Self::new(body_type, ColliderShape::rect(size.x, size.y))
                .with_position(Vec2::new(mesh.position.x, mesh.position.y))
                .with_rotation_z(mesh.rotation_z)
                .with_collider_offset(offset),
        )
    }

    /// Builds a body descriptor fitted to `mesh` using an inscribed [`ColliderShape::Circle`].
    ///
    /// Returns `None` if `mesh` uses an empty `LineGeometry`.
    pub fn circle_from_mesh(mesh: &Mesh, body_type: BodyType) -> Option<Self> {
        let (offset, size) = mesh_local_bounds(mesh)?;
        let radius = (size.x.min(size.y) * 0.5).max(1e-4);
        Some(
            Self::new(body_type, ColliderShape::circle(radius))
                .with_position(Vec2::new(mesh.position.x, mesh.position.y))
                .with_rotation_z(mesh.rotation_z)
                .with_collider_offset(offset),
        )
    }

    pub fn with_shape(mut self, shape: ColliderShape) -> Self {
        self.shape = shape;
        self
    }

    pub fn with_position(mut self, position: Vec2) -> Self {
        self.position = position;
        self
    }

    pub fn with_rotation_z(mut self, rotation_z: f32) -> Self {
        self.rotation_z = rotation_z;
        self
    }

    pub fn with_collider_offset(mut self, offset: Vec2) -> Self {
        self.collider_offset = offset;
        self
    }

    pub fn with_sensor(mut self, is_sensor: bool) -> Self {
        self.is_sensor = is_sensor;
        self
    }

    pub fn with_restitution(mut self, restitution: f32) -> Self {
        self.restitution = restitution;
        self
    }

    pub fn with_friction(mut self, friction: f32) -> Self {
        self.friction = friction;
        self
    }

    pub fn with_density(mut self, density: f32) -> Self {
        self.density = density;
        self
    }

    pub fn with_linear_damping(mut self, damping: f32) -> Self {
        self.linear_damping = damping;
        self
    }

    pub fn with_angular_damping(mut self, damping: f32) -> Self {
        self.angular_damping = damping;
        self
    }

    pub fn with_gravity_scale(mut self, gravity_scale: f32) -> Self {
        self.gravity_scale = gravity_scale;
        self
    }

    pub fn with_lock_rotation(mut self, lock_rotation: bool) -> Self {
        self.lock_rotation = lock_rotation;
        self
    }

    pub fn with_ccd(mut self, ccd_enabled: bool) -> Self {
        self.ccd_enabled = ccd_enabled;
        self
    }
}

/// Whether two colliders started or stopped touching/overlapping.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum CollisionEventKind {
    Started,
    Stopped,
}

/// Collision or sensor overlap event emitted during a physics step.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct CollisionEvent {
    pub kind: CollisionEventKind,
    pub body_a: PhysicsBodyId,
    pub body_b: PhysicsBodyId,
    pub object_a: Option<ObjectId>,
    pub object_b: Option<ObjectId>,
    pub is_sensor: bool,
}

/// Styling options for wireframe debug visualization of physics colliders.
#[derive(Clone, Debug, PartialEq)]
pub struct PhysicsDebugStyle {
    pub dynamic_color: [f32; 4],
    pub fixed_color: [f32; 4],
    pub kinematic_color: [f32; 4],
    pub sensor_color: [f32; 4],
    pub sleeping_color: [f32; 4],
    pub circle_segments: u32,
    pub show_circle_radius_line: bool,
    pub z_offset: f32,
}

impl Default for PhysicsDebugStyle {
    fn default() -> Self {
        Self {
            dynamic_color: [0.25, 0.95, 0.45, 0.95],
            fixed_color: [0.35, 0.78, 1.0, 0.90],
            kinematic_color: [0.85, 0.48, 1.0, 0.95],
            sensor_color: [1.0, 0.80, 0.20, 0.95],
            sleeping_color: [0.55, 0.65, 0.58, 0.75],
            circle_segments: 32,
            show_circle_radius_line: true,
            z_offset: 0.5,
        }
    }
}

struct BodyEntry {
    body_handle: RigidBodyHandle,
    collider_handle: ColliderHandle,
    shape: ColliderShape,
    object_id: Option<ObjectId>,
}

struct CollectedEventHandler {
    collisions: Mutex<Vec<rapier2d::geometry::CollisionEvent>>,
}

impl CollectedEventHandler {
    fn new() -> Self {
        Self {
            collisions: Mutex::new(Vec::new()),
        }
    }
}

impl EventHandler for CollectedEventHandler {
    fn handle_collision_event(
        &self,
        _bodies: &RigidBodySet,
        _colliders: &ColliderSet,
        event: rapier2d::geometry::CollisionEvent,
        _contact_pair: Option<&rapier2d::geometry::ContactPair>,
    ) {
        let mut guard = self
            .collisions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.push(event);
    }

    fn handle_contact_force_event(
        &self,
        _dt: rapier2d::math::Real,
        _bodies: &RigidBodySet,
        _colliders: &ColliderSet,
        _contact_pair: &rapier2d::geometry::ContactPair,
        _total_force_magnitude: rapier2d::math::Real,
    ) {
    }

    fn handle_soft_body_tear_event(
        &self,
        _soft_bodies: &rapier2d::dynamics::SoftBodySet,
        _event: &rapier2d::dynamics::SoftBodyTearEvent,
    ) {
    }
}

fn build_unit_circle_geometry(segments: u32, with_radius_line: bool) -> LineGeometry {
    let segs = segments.max(3);
    if !with_radius_line {
        return LineGeometry::circle(1.0, segs);
    }

    let mut vertices = Vec::with_capacity(segs as usize + 1);
    let mut indices = Vec::with_capacity(segs as usize * 2 + 2);
    for i in 0..segs {
        let angle = (i as f32 / segs as f32) * std::f32::consts::TAU;
        vertices.push(Vertex {
            position: [angle.cos(), angle.sin(), 0.0],
            uv: [i as f32 / segs as f32, 0.0],
        });
        indices.push(i);
        indices.push((i + 1) % segs);
    }
    let center_idx = vertices.len() as u32;
    vertices.push(Vertex {
        position: [0.0, 0.0, 0.0],
        uv: [0.5, 0.5],
    });
    // Connect center to index 0 (angle = 0, i.e. +X) to visualize rotation.
    indices.push(center_idx);
    indices.push(0);
    LineGeometry::from_indexed(vertices, indices)
}

fn active_collision_types_for(body_type: BodyType, is_sensor: bool) -> ActiveCollisionTypes {
    let mut types = ActiveCollisionTypes::default();
    if is_sensor
        || matches!(
            body_type,
            BodyType::KinematicPosition | BodyType::KinematicVelocity
        )
    {
        types |= ActiveCollisionTypes::KINEMATIC_FIXED | ActiveCollisionTypes::KINEMATIC_KINEMATIC;
    }
    if is_sensor && body_type == BodyType::Fixed {
        types |= ActiveCollisionTypes::FIXED_FIXED;
    }
    types
}

/// 2D physics world powered by `rapier2d`, supporting solid bodies, sensors,
/// automatic `Mesh` binding/fitting, runtime shape/size edits, and wireframe debug rendering.
pub struct PhysicsWorld {
    world: RapierPhysicsWorld,
    entries: HashMap<PhysicsBodyId, BodyEntry>,
    order: Vec<PhysicsBodyId>,
    collider_to_body: HashMap<ColliderHandle, PhysicsBodyId>,
    object_to_body: HashMap<ObjectId, PhysicsBodyId>,
    last_events: Vec<CollisionEvent>,
    debug_rect_geo: LineGeometry,
    debug_circle_cache: Mutex<(u32, bool, LineGeometry)>,
}

impl Default for PhysicsWorld {
    fn default() -> Self {
        Self::new()
    }
}

impl PhysicsWorld {
    /// Creates a new 2D physics world with default downward gravity `(0.0, -9.81)`.
    pub fn new() -> Self {
        let default_style = PhysicsDebugStyle::default();
        let circle_geo = build_unit_circle_geometry(
            default_style.circle_segments,
            default_style.show_circle_radius_line,
        );
        Self {
            world: RapierPhysicsWorld::new(),
            entries: HashMap::new(),
            order: Vec::new(),
            collider_to_body: HashMap::new(),
            object_to_body: HashMap::new(),
            last_events: Vec::new(),
            debug_rect_geo: LineGeometry::rect(1.0, 1.0),
            debug_circle_cache: Mutex::new((
                default_style.circle_segments,
                default_style.show_circle_radius_line,
                circle_geo,
            )),
        }
    }

    /// Creates a new 2D physics world with custom `gravity` (e.g. `Vec2::new(0.0, -980.0)` for pixel-scale scenes).
    pub fn with_gravity(gravity: Vec2) -> Self {
        let mut world = Self::new();
        world.set_gravity(gravity);
        world
    }

    pub fn gravity(&self) -> Vec2 {
        from_rapier_vec(self.world.gravity)
    }

    pub fn set_gravity(&mut self, gravity: Vec2) {
        self.world.gravity = to_rapier_vec(gravity);
    }

    pub fn timestep(&self) -> f32 {
        self.world.integration_parameters.dt
    }

    pub fn set_timestep(&mut self, dt: f32) {
        self.world.integration_parameters.dt = dt.max(0.0);
    }

    /// Returns the world length scale factor (`1.0` for meters, e.g. `100.0` if 100 units = 1 meter).
    pub fn length_unit(&self) -> f32 {
        self.world.integration_parameters.length_unit
    }

    /// Sets the Rapier `length_unit` (useful for pixel-coordinate scenes, e.g. `50.0` or `100.0`).
    pub fn set_length_unit(&mut self, length_unit: f32) {
        self.world.integration_parameters.length_unit = length_unit.max(1e-3);
    }

    /// Direct read-only access to the underlying `rapier2d::pipeline::PhysicsWorld`.
    pub fn raw(&self) -> &RapierPhysicsWorld {
        &self.world
    }

    /// Direct mutable access to the underlying `rapier2d::pipeline::PhysicsWorld`.
    pub fn raw_mut(&mut self) -> &mut RapierPhysicsWorld {
        &mut self.world
    }

    pub fn body_count(&self) -> usize {
        self.entries.len()
    }

    /// Adds a physics body (with an attached solid or sensor collider) to the world.
    pub fn add_body(&mut self, desc: PhysicsBodyDesc) -> PhysicsBodyId {
        self.insert_body_internal(desc, None)
    }

    /// Adds a physics body bound to a `Scene` [`ObjectId`].
    ///
    /// If `object_id` was previously bound to another body, that association is replaced
    /// with the newly created body.
    pub fn add_body_for_object(
        &mut self,
        object_id: ObjectId,
        desc: PhysicsBodyDesc,
    ) -> PhysicsBodyId {
        self.insert_body_internal(desc, Some(object_id))
    }

    /// Creates a rectangular physics body fitted to `mesh` and binds it to `object_id`.
    ///
    /// Returns `None` if `mesh` has an empty `LineGeometry`.
    pub fn attach_mesh(
        &mut self,
        object_id: ObjectId,
        mesh: &Mesh,
        body_type: BodyType,
    ) -> Option<PhysicsBodyId> {
        let desc = PhysicsBodyDesc::from_mesh(mesh, body_type)?;
        Some(self.add_body_for_object(object_id, desc))
    }

    /// Creates a circular physics body fitted to `mesh` and binds it to `object_id`.
    ///
    /// Returns `None` if `mesh` has an empty `LineGeometry`.
    pub fn attach_mesh_circle(
        &mut self,
        object_id: ObjectId,
        mesh: &Mesh,
        body_type: BodyType,
    ) -> Option<PhysicsBodyId> {
        let desc = PhysicsBodyDesc::circle_from_mesh(mesh, body_type)?;
        Some(self.add_body_for_object(object_id, desc))
    }

    /// Creates a fixed sensor collider fitted to `mesh` and binds it to `object_id`.
    ///
    /// Returns `None` if `mesh` has an empty `LineGeometry`.
    pub fn attach_mesh_sensor(
        &mut self,
        object_id: ObjectId,
        mesh: &Mesh,
    ) -> Option<PhysicsBodyId> {
        let desc = PhysicsBodyDesc::from_mesh(mesh, BodyType::Fixed)?.with_sensor(true);
        Some(self.add_body_for_object(object_id, desc))
    }

    /// Looks up `object_id` in `scene` and attaches a rectangular physics body fitted to its `Mesh`.
    ///
    /// Returns `None` if `object_id` is not a `Mesh` or has an empty `LineGeometry`.
    pub fn attach_scene_mesh(
        &mut self,
        scene: &Scene,
        object_id: ObjectId,
        body_type: BodyType,
    ) -> Option<PhysicsBodyId> {
        let mesh = scene.find_mesh(object_id)?;
        self.attach_mesh(object_id, mesh, body_type)
    }

    fn insert_body_internal(
        &mut self,
        desc: PhysicsBodyDesc,
        object_id: Option<ObjectId>,
    ) -> PhysicsBodyId {
        let mut rb_builder = RigidBodyBuilder::new(desc.body_type.into())
            .translation(to_rapier_vec(desc.position))
            .rotation(desc.rotation_z)
            .linear_damping(desc.linear_damping)
            .angular_damping(desc.angular_damping)
            .gravity_scale(desc.gravity_scale)
            .ccd_enabled(desc.ccd_enabled);
        if desc.lock_rotation {
            rb_builder = rb_builder.lock_rotations();
        }

        let collider_builder = ColliderBuilder::new(desc.shape.to_rapier_shape())
            .translation(to_rapier_vec(desc.collider_offset))
            .sensor(desc.is_sensor)
            .restitution(desc.restitution)
            .friction(desc.friction)
            .density(desc.density.max(1e-6))
            .active_events(ActiveEvents::COLLISION_EVENTS)
            .active_collision_types(active_collision_types_for(desc.body_type, desc.is_sensor));

        let (body_handle, collider_handle) = self.world.insert(rb_builder, collider_builder);
        let id = next_physics_body_id();

        if let Some(obj_id) = object_id {
            if let Some(prev_body) = self.object_to_body.insert(obj_id, id) {
                if let Some(prev_entry) = self.entries.get_mut(&prev_body) {
                    prev_entry.object_id = None;
                }
            }
        }

        self.collider_to_body.insert(collider_handle, id);
        self.entries.insert(
            id,
            BodyEntry {
                body_handle,
                collider_handle,
                shape: desc.shape,
                object_id,
            },
        );
        self.order.push(id);
        id
    }

    /// Associates or unbinds a `Scene` [`ObjectId`] with an existing physics body.
    pub fn bind_object(&mut self, body_id: PhysicsBodyId, object_id: Option<ObjectId>) -> bool {
        if !self.entries.contains_key(&body_id) {
            return false;
        }
        let old_obj = self
            .entries
            .get_mut(&body_id)
            .and_then(|entry| entry.object_id.take());
        if let Some(old_obj) = old_obj {
            if self.object_to_body.get(&old_obj) == Some(&body_id) {
                self.object_to_body.remove(&old_obj);
            }
        }
        if let Some(new_obj) = object_id {
            if let Some(prev_body) = self.object_to_body.insert(new_obj, body_id) {
                if prev_body != body_id {
                    if let Some(prev_entry) = self.entries.get_mut(&prev_body) {
                        prev_entry.object_id = None;
                    }
                }
            }
            if let Some(entry) = self.entries.get_mut(&body_id) {
                entry.object_id = Some(new_obj);
            }
        }
        true
    }

    pub fn object_id(&self, body_id: PhysicsBodyId) -> Option<ObjectId> {
        self.entries.get(&body_id).and_then(|e| e.object_id)
    }

    pub fn body_id_for_object(&self, object_id: ObjectId) -> Option<PhysicsBodyId> {
        self.object_to_body.get(&object_id).copied()
    }

    /// Removes a physics body and its collider from the world.
    pub fn remove_body(&mut self, body_id: PhysicsBodyId) -> bool {
        let Some(entry) = self.entries.remove(&body_id) else {
            return false;
        };
        self.collider_to_body.remove(&entry.collider_handle);
        if let Some(obj_id) = entry.object_id {
            if self.object_to_body.get(&obj_id) == Some(&body_id) {
                self.object_to_body.remove(&obj_id);
            }
        }
        self.order.retain(|&id| id != body_id);
        self.world.remove_body(entry.body_handle);
        true
    }

    /// Advances the simulation by `self.timestep()`, collecting collision and sensor events.
    pub fn step(&mut self) {
        let handler = CollectedEventHandler::new();
        self.world.step_with_events(&(), &handler);

        let raw_events = handler
            .collisions
            .into_inner()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.last_events.clear();
        for ev in raw_events {
            let (kind, h1, h2, flags) = match ev {
                rapier2d::geometry::CollisionEvent::Started(h1, h2, flags) => {
                    (CollisionEventKind::Started, h1, h2, flags)
                }
                rapier2d::geometry::CollisionEvent::Stopped(h1, h2, flags) => {
                    (CollisionEventKind::Stopped, h1, h2, flags)
                }
            };
            let (Some(&body_a), Some(&body_b)) = (
                self.collider_to_body.get(&h1),
                self.collider_to_body.get(&h2),
            ) else {
                continue;
            };
            let object_a = self.entries.get(&body_a).and_then(|e| e.object_id);
            let object_b = self.entries.get(&body_b).and_then(|e| e.object_id);
            let is_sensor = flags.contains(CollisionEventFlags::SENSOR);
            self.last_events.push(CollisionEvent {
                kind,
                body_a,
                body_b,
                object_a,
                object_b,
                is_sensor,
            });
        }
    }

    /// Sets `dt` (in seconds) and advances the simulation by one step.
    pub fn step_with_dt(&mut self, dt: f32) {
        self.set_timestep(dt);
        self.step();
    }

    /// Copies simulated positions and rotations from all bound physics bodies into `scene` meshes.
    ///
    /// Preserves each mesh's `position.z` and `scale`.
    pub fn sync_scene(&self, scene: &mut Scene) {
        for &body_id in &self.order {
            let Some(entry) = self.entries.get(&body_id) else {
                continue;
            };
            let Some(obj_id) = entry.object_id else {
                continue;
            };
            let Some(rb) = self.world.bodies.get(entry.body_handle) else {
                continue;
            };
            if let Some(mesh) = scene.find_mesh_mut(obj_id) {
                let pos = rb.translation();
                mesh.position.x = pos.x;
                mesh.position.y = pos.y;
                mesh.rotation_z = rb.rotation().angle();
            }
        }
    }

    /// Convenience method that runs [`Self::step`] followed by [`Self::sync_scene`].
    pub fn step_and_sync(&mut self, scene: &mut Scene) {
        self.step();
        self.sync_scene(scene);
    }

    /// Updates a specific physics body's position and rotation from `mesh`.
    pub fn sync_body_from_mesh(&mut self, body_id: PhysicsBodyId, mesh: &Mesh) -> bool {
        let Some(entry) = self.entries.get(&body_id) else {
            return false;
        };
        let Some(rb) = self.world.bodies.get_mut(entry.body_handle) else {
            return false;
        };
        rb.set_translation(
            to_rapier_vec(Vec2::new(mesh.position.x, mesh.position.y)),
            true,
        );
        rb.set_rotation(rotation_from_angle(mesh.rotation_z), true);
        true
    }

    /// Copies transforms from `scene` meshes into bound non-dynamic (kinematic / fixed) physics bodies.
    pub fn sync_from_scene(&mut self, scene: &Scene) {
        for &body_id in &self.order {
            let Some(entry) = self.entries.get(&body_id) else {
                continue;
            };
            let Some(obj_id) = entry.object_id else {
                continue;
            };
            let Some(mesh) = scene.find_mesh(obj_id) else {
                continue;
            };
            let Some(rb) = self.world.bodies.get_mut(entry.body_handle) else {
                continue;
            };
            if !rb.is_dynamic() {
                rb.set_translation(
                    to_rapier_vec(Vec2::new(mesh.position.x, mesh.position.y)),
                    true,
                );
                rb.set_rotation(rotation_from_angle(mesh.rotation_z), true);
            }
        }
    }

    /// Returns the collision and sensor overlap events emitted during the most recent `step()`.
    pub fn collision_events(&self) -> &[CollisionEvent] {
        &self.last_events
    }

    /// Returns all bodies currently contacting or overlapping `body_id` (including sensors).
    pub fn active_overlaps(&self, body_id: PhysicsBodyId) -> Vec<PhysicsBodyId> {
        let Some(entry) = self.entries.get(&body_id) else {
            return Vec::new();
        };
        let target = entry.collider_handle;
        let mut result = Vec::new();

        for (h1, h2, intersecting) in self.world.narrow_phase.intersection_pairs_with(target) {
            if !intersecting {
                continue;
            }
            let other = if h1 == target { h2 } else { h1 };
            if let Some(&other_id) = self.collider_to_body.get(&other) {
                if !result.contains(&other_id) {
                    result.push(other_id);
                }
            }
        }

        for pair in self.world.narrow_phase.contact_pairs_with(target) {
            if !pair.has_any_active_contact() {
                continue;
            }
            let other = if pair.collider1 == target {
                pair.collider2
            } else {
                pair.collider1
            };
            if let Some(&other_id) = self.collider_to_body.get(&other) {
                if !result.contains(&other_id) {
                    result.push(other_id);
                }
            }
        }

        result
    }

    /// Returns `true` if `a` and `b` are currently overlapping (sensor intersection or physical contact).
    pub fn is_overlapping(&self, a: PhysicsBodyId, b: PhysicsBodyId) -> bool {
        let (Some(ea), Some(eb)) = (self.entries.get(&a), self.entries.get(&b)) else {
            return false;
        };
        if self
            .world
            .narrow_phase
            .intersection_pair(ea.collider_handle, eb.collider_handle)
            == Some(true)
        {
            return true;
        }
        self.world
            .narrow_phase
            .contact_pair(ea.collider_handle, eb.collider_handle)
            .is_some_and(|pair| pair.has_any_active_contact())
    }

    // ── Mutating and inspecting bodies/colliders ────────────────────────

    pub fn shape(&self, body_id: PhysicsBodyId) -> Option<ColliderShape> {
        self.entries.get(&body_id).map(|e| e.shape)
    }

    /// Replaces the collider's shape (and size) at runtime.
    pub fn set_shape(&mut self, body_id: PhysicsBodyId, shape: ColliderShape) -> bool {
        let Some(entry) = self.entries.get_mut(&body_id) else {
            return false;
        };
        let Some(collider) = self.world.colliders.get_mut(entry.collider_handle) else {
            return false;
        };
        collider.set_shape(shape.to_rapier_shape());
        entry.shape = shape;
        let body_handle = entry.body_handle;
        self.world.wake_up(body_handle, true);
        true
    }

    /// Resizes a body's collider to a rectangle of `width x height`.
    pub fn set_size(&mut self, body_id: PhysicsBodyId, width: f32, height: f32) -> bool {
        self.set_shape(body_id, ColliderShape::rect(width, height))
    }

    /// Resizes a body's collider to a circle of `radius`.
    pub fn set_radius(&mut self, body_id: PhysicsBodyId, radius: f32) -> bool {
        self.set_shape(body_id, ColliderShape::circle(radius))
    }

    pub fn is_sensor(&self, body_id: PhysicsBodyId) -> Option<bool> {
        let entry = self.entries.get(&body_id)?;
        self.world
            .colliders
            .get(entry.collider_handle)
            .map(|c| c.is_sensor())
    }

    /// Toggles whether `body_id` acts as a sensor (overlap events only) or a solid collider.
    pub fn set_sensor(&mut self, body_id: PhysicsBodyId, is_sensor: bool) -> bool {
        let Some(entry) = self.entries.get(&body_id) else {
            return false;
        };
        let body_type = self
            .world
            .bodies
            .get(entry.body_handle)
            .map(|b| b.body_type().into())
            .unwrap_or(BodyType::Dynamic);
        let Some(collider) = self.world.colliders.get_mut(entry.collider_handle) else {
            return false;
        };
        collider.set_sensor(is_sensor);
        collider.set_active_collision_types(active_collision_types_for(body_type, is_sensor));
        let body_handle = entry.body_handle;
        self.world.wake_up(body_handle, true);
        true
    }

    pub fn body_type(&self, body_id: PhysicsBodyId) -> Option<BodyType> {
        let entry = self.entries.get(&body_id)?;
        self.world
            .bodies
            .get(entry.body_handle)
            .map(|b| b.body_type().into())
    }

    pub fn set_body_type(&mut self, body_id: PhysicsBodyId, body_type: BodyType) -> bool {
        let Some(entry) = self.entries.get(&body_id) else {
            return false;
        };
        let Some(rb) = self.world.bodies.get_mut(entry.body_handle) else {
            return false;
        };
        rb.set_body_type(body_type.into(), true);
        if let Some(collider) = self.world.colliders.get_mut(entry.collider_handle) {
            let is_sensor = collider.is_sensor();
            collider.set_active_collision_types(active_collision_types_for(body_type, is_sensor));
        }
        true
    }

    pub fn position(&self, body_id: PhysicsBodyId) -> Option<Vec2> {
        let entry = self.entries.get(&body_id)?;
        self.world
            .bodies
            .get(entry.body_handle)
            .map(|b| from_rapier_vec(b.translation()))
    }

    pub fn set_position(&mut self, body_id: PhysicsBodyId, position: Vec2) -> bool {
        let Some(entry) = self.entries.get(&body_id) else {
            return false;
        };
        let Some(rb) = self.world.bodies.get_mut(entry.body_handle) else {
            return false;
        };
        rb.set_translation(to_rapier_vec(position), true);
        true
    }

    pub fn rotation(&self, body_id: PhysicsBodyId) -> Option<f32> {
        let entry = self.entries.get(&body_id)?;
        self.world
            .bodies
            .get(entry.body_handle)
            .map(|b| b.rotation().angle())
    }

    pub fn set_rotation(&mut self, body_id: PhysicsBodyId, angle: f32) -> bool {
        let Some(entry) = self.entries.get(&body_id) else {
            return false;
        };
        let Some(rb) = self.world.bodies.get_mut(entry.body_handle) else {
            return false;
        };
        rb.set_rotation(rotation_from_angle(angle), true);
        true
    }

    pub fn collider_offset(&self, body_id: PhysicsBodyId) -> Option<Vec2> {
        let entry = self.entries.get(&body_id)?;
        self.world
            .colliders
            .get(entry.collider_handle)
            .and_then(|c| c.position_wrt_parent())
            .map(|p| from_rapier_vec(p.translation))
    }

    pub fn set_collider_offset(&mut self, body_id: PhysicsBodyId, offset: Vec2) -> bool {
        let Some(entry) = self.entries.get(&body_id) else {
            return false;
        };
        let Some(collider) = self.world.colliders.get_mut(entry.collider_handle) else {
            return false;
        };
        collider.set_translation_wrt_parent(to_rapier_vec(offset));
        let body_handle = entry.body_handle;
        self.world.wake_up(body_handle, true);
        true
    }

    pub fn velocity(&self, body_id: PhysicsBodyId) -> Option<Vec2> {
        let entry = self.entries.get(&body_id)?;
        self.world
            .bodies
            .get(entry.body_handle)
            .map(|b| from_rapier_vec(b.linvel()))
    }

    pub fn set_velocity(&mut self, body_id: PhysicsBodyId, velocity: Vec2) -> bool {
        let Some(entry) = self.entries.get(&body_id) else {
            return false;
        };
        let Some(rb) = self.world.bodies.get_mut(entry.body_handle) else {
            return false;
        };
        rb.set_linvel(to_rapier_vec(velocity), true);
        true
    }

    pub fn angular_velocity(&self, body_id: PhysicsBodyId) -> Option<f32> {
        let entry = self.entries.get(&body_id)?;
        self.world.bodies.get(entry.body_handle).map(|b| b.angvel())
    }

    pub fn set_angular_velocity(&mut self, body_id: PhysicsBodyId, omega: f32) -> bool {
        let Some(entry) = self.entries.get(&body_id) else {
            return false;
        };
        let Some(rb) = self.world.bodies.get_mut(entry.body_handle) else {
            return false;
        };
        rb.set_angvel(omega, true);
        true
    }

    pub fn set_restitution(&mut self, body_id: PhysicsBodyId, restitution: f32) -> bool {
        let Some(entry) = self.entries.get(&body_id) else {
            return false;
        };
        let Some(collider) = self.world.colliders.get_mut(entry.collider_handle) else {
            return false;
        };
        collider.set_restitution(restitution);
        true
    }

    pub fn set_friction(&mut self, body_id: PhysicsBodyId, friction: f32) -> bool {
        let Some(entry) = self.entries.get(&body_id) else {
            return false;
        };
        let Some(collider) = self.world.colliders.get_mut(entry.collider_handle) else {
            return false;
        };
        collider.set_friction(friction);
        true
    }

    pub fn set_density(&mut self, body_id: PhysicsBodyId, density: f32) -> bool {
        let Some(entry) = self.entries.get(&body_id) else {
            return false;
        };
        let Some(collider) = self.world.colliders.get_mut(entry.collider_handle) else {
            return false;
        };
        collider.set_density(density.max(1e-6));
        true
    }

    pub fn set_gravity_scale(&mut self, body_id: PhysicsBodyId, scale: f32) -> bool {
        let Some(entry) = self.entries.get(&body_id) else {
            return false;
        };
        let Some(rb) = self.world.bodies.get_mut(entry.body_handle) else {
            return false;
        };
        rb.set_gravity_scale(scale, true);
        true
    }

    pub fn set_lock_rotation(&mut self, body_id: PhysicsBodyId, locked: bool) -> bool {
        let Some(entry) = self.entries.get(&body_id) else {
            return false;
        };
        let Some(rb) = self.world.bodies.get_mut(entry.body_handle) else {
            return false;
        };
        rb.lock_rotations(locked, true);
        true
    }

    pub fn apply_impulse(&mut self, body_id: PhysicsBodyId, impulse: Vec2) -> bool {
        let Some(entry) = self.entries.get(&body_id) else {
            return false;
        };
        let Some(rb) = self.world.bodies.get_mut(entry.body_handle) else {
            return false;
        };
        rb.apply_impulse(to_rapier_vec(impulse), true);
        true
    }

    pub fn apply_torque_impulse(&mut self, body_id: PhysicsBodyId, torque: f32) -> bool {
        let Some(entry) = self.entries.get(&body_id) else {
            return false;
        };
        let Some(rb) = self.world.bodies.get_mut(entry.body_handle) else {
            return false;
        };
        rb.apply_torque_impulse(torque, true);
        true
    }

    pub fn add_force(&mut self, body_id: PhysicsBodyId, force: Vec2) -> bool {
        let Some(entry) = self.entries.get(&body_id) else {
            return false;
        };
        let Some(rb) = self.world.bodies.get_mut(entry.body_handle) else {
            return false;
        };
        rb.add_force(to_rapier_vec(force), true);
        true
    }

    pub fn wake_up(&mut self, body_id: PhysicsBodyId) -> bool {
        let Some(entry) = self.entries.get(&body_id) else {
            return false;
        };
        self.world.wake_up(entry.body_handle, true);
        true
    }

    // ── Debug Wireframe Generation ──────────────────────────────────────

    fn cached_circle_geometry(&self, segments: u32, with_radius_line: bool) -> LineGeometry {
        let segs = segments.max(3);
        let mut guard = self
            .debug_circle_cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if guard.0 != segs || guard.1 != with_radius_line {
            let geo = build_unit_circle_geometry(segs, with_radius_line);
            *guard = (segs, with_radius_line, geo);
        }
        guard.2.clone()
    }

    fn debug_item_params(
        &self,
        entry: &BodyEntry,
        style: &PhysicsDebugStyle,
        circle_geo: &LineGeometry,
    ) -> Option<(Geometry, glam::Vec3, f32, Vec2, [f32; 4])> {
        let rb = self.world.bodies.get(entry.body_handle)?;
        let collider = self.world.colliders.get(entry.collider_handle)?;
        let pos = collider.translation();
        let angle = collider.rotation().angle();

        let (geometry, scale) = match entry.shape {
            ColliderShape::Rect { width, height } => (
                Geometry::Line(self.debug_rect_geo.clone()),
                Vec2::new(width.abs(), height.abs()),
            ),
            ColliderShape::Circle { radius } => (
                Geometry::Line(circle_geo.clone()),
                Vec2::splat(radius.abs()),
            ),
        };

        let color = if collider.is_sensor() {
            style.sensor_color
        } else if rb.is_sleeping() {
            style.sleeping_color
        } else {
            match BodyType::from(rb.body_type()) {
                BodyType::Dynamic => style.dynamic_color,
                BodyType::Fixed => style.fixed_color,
                BodyType::KinematicPosition | BodyType::KinematicVelocity => style.kinematic_color,
            }
        };

        Some((
            geometry,
            glam::Vec3::new(pos.x, pos.y, style.z_offset),
            angle,
            scale,
            color,
        ))
    }

    /// Builds a [`Group`] of wireframe [`Mesh`]es representing all colliders using [`PhysicsDebugStyle::default()`].
    pub fn debug_group(&self) -> Group {
        self.debug_group_with_style(&PhysicsDebugStyle::default())
    }

    /// Builds a [`Group`] of wireframe [`Mesh`]es representing all colliders with a custom [`PhysicsDebugStyle`].
    pub fn debug_group_with_style(&self, style: &PhysicsDebugStyle) -> Group {
        let mut group = Group::new();
        self.sync_debug_group_with_style(&mut group, style);
        group
    }

    /// Updates `group` in-place with wireframe [`Mesh`]es for every collider in the world.
    ///
    /// Reuses existing child [`Mesh`] instances and GPU buffers where possible.
    pub fn sync_debug_group(&self, group: &mut Group) {
        self.sync_debug_group_with_style(group, &PhysicsDebugStyle::default());
    }

    /// Updates `group` in-place with wireframe [`Mesh`]es using a custom [`PhysicsDebugStyle`].
    pub fn sync_debug_group_with_style(&self, group: &mut Group, style: &PhysicsDebugStyle) {
        let circle_geo =
            self.cached_circle_geometry(style.circle_segments, style.show_circle_radius_line);
        let existing_ids: Vec<ObjectId> = group.iter().map(|(id, _)| id).collect();
        let mut used_count = 0usize;

        for &body_id in &self.order {
            let Some(entry) = self.entries.get(&body_id) else {
                continue;
            };
            let Some((geometry, position, rotation_z, scale, color)) =
                self.debug_item_params(entry, style, &circle_geo)
            else {
                continue;
            };

            if let Some(&child_id) = existing_ids.get(used_count) {
                if let Some(mesh) = group.get_mesh_mut(child_id) {
                    mesh.geometry = geometry;
                    mesh.position = position;
                    mesh.rotation_z = rotation_z;
                    mesh.scale = scale;
                    mesh.visible = true;
                    if let Some(line_mat) = mesh.as_line_material_mut() {
                        line_mat.color = color;
                    } else {
                        mesh.material = LineBasicMaterial::new()
                            .with_color(color)
                            .with_topology(LineTopology::LineList)
                            .into();
                    }
                } else {
                    // Replace non-mesh slot by clearing and appending fresh mesh below.
                    group.remove(child_id);
                    let mut mesh = Mesh::new(
                        geometry,
                        LineBasicMaterial::new()
                            .with_color(color)
                            .with_topology(LineTopology::LineList),
                    );
                    mesh.position = position;
                    mesh.rotation_z = rotation_z;
                    mesh.scale = scale;
                    group.add_mesh(mesh);
                }
            } else {
                let mut mesh = Mesh::new(
                    geometry,
                    LineBasicMaterial::new()
                        .with_color(color)
                        .with_topology(LineTopology::LineList),
                );
                mesh.position = position;
                mesh.rotation_z = rotation_z;
                mesh.scale = scale;
                group.add_mesh(mesh);
            }
            used_count += 1;
        }

        for &extra_id in existing_ids.iter().skip(used_count) {
            group.remove(extra_id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometries::PlaneGeometry;
    use crate::materials::MeshBasicMaterial;

    #[test]
    fn default_gravity_is_negative_y() {
        let world = PhysicsWorld::new();
        let g = world.gravity();
        assert_eq!(g.x, 0.0);
        assert!(g.y < 0.0);
    }

    #[test]
    fn dynamic_body_falls_and_collides_with_fixed_floor() {
        let mut world = PhysicsWorld::with_gravity(Vec2::new(0.0, -50.0));
        let floor = world.add_body(
            PhysicsBodyDesc::fixed(ColliderShape::rect(200.0, 20.0))
                .with_position(Vec2::new(0.0, -50.0)),
        );
        let box_id = world.add_body(
            PhysicsBodyDesc::dynamic(ColliderShape::rect(20.0, 20.0))
                .with_position(Vec2::new(0.0, 20.0))
                .with_restitution(0.0),
        );

        let mut saw_collision = false;
        for _ in 0..180 {
            world.step();
            for ev in world.collision_events() {
                if ev.kind == CollisionEventKind::Started
                    && ((ev.body_a == box_id && ev.body_b == floor)
                        || (ev.body_a == floor && ev.body_b == box_id))
                {
                    assert!(!ev.is_sensor);
                    saw_collision = true;
                }
            }
        }

        assert!(saw_collision, "box should collide with floor");
        let y = world.position(box_id).unwrap().y;
        // Floor top is at -50 + 10 = -40; box half-height is 10 -> rests near -30.
        assert!(
            y > -35.0 && y < -25.0,
            "expected box resting near -30, got {y}"
        );
    }

    #[test]
    fn sensor_reports_overlap_without_blocking_movement() {
        let mut world = PhysicsWorld::with_gravity(Vec2::new(0.0, -100.0));
        let sensor_id = world.add_body(
            PhysicsBodyDesc::sensor(ColliderShape::circle(30.0)).with_position(Vec2::ZERO),
        );
        let ball_id = world.add_body(
            PhysicsBodyDesc::dynamic(ColliderShape::circle(10.0))
                .with_position(Vec2::new(0.0, 50.0)),
        );

        let mut started = false;
        let mut stopped = false;
        let mut overlapped_midway = false;
        for _ in 0..240 {
            world.step();
            if world.is_overlapping(ball_id, sensor_id) {
                overlapped_midway = true;
            }
            for ev in world.collision_events() {
                let matches_pair = (ev.body_a == ball_id && ev.body_b == sensor_id)
                    || (ev.body_a == sensor_id && ev.body_b == ball_id);
                if matches_pair {
                    assert!(ev.is_sensor);
                    match ev.kind {
                        CollisionEventKind::Started => started = true,
                        CollisionEventKind::Stopped => stopped = true,
                    }
                }
            }
        }

        assert!(started, "ball should enter sensor");
        assert!(
            overlapped_midway,
            "is_overlapping should report active sensor overlap"
        );
        assert!(stopped, "ball should pass through sensor and exit");
        assert!(
            world.position(ball_id).unwrap().y < -50.0,
            "sensor must not block falling ball"
        );
    }

    #[test]
    fn mesh_fitting_and_scene_sync_preserve_z_and_flip() {
        let mut scene = Scene::new();
        let mut mesh = Mesh::new(PlaneGeometry::new(40.0, 20.0), MeshBasicMaterial::new());
        mesh.position = glam::Vec3::new(10.0, 80.0, 3.5);
        mesh.scale = Vec2::new(-2.0, 1.5);
        mesh.rotation_z = 0.25;
        let mesh_id = scene.add_mesh(mesh.clone());

        let mut world = PhysicsWorld::with_gravity(Vec2::new(0.0, -20.0));
        let body_id = world
            .attach_mesh(mesh_id, &mesh, BodyType::Dynamic)
            .expect("PlaneGeometry should produce a collider");

        // Scaled extents: 40 * 2 = 80, 20 * 1.5 = 30.
        assert_eq!(
            world.shape(body_id),
            Some(ColliderShape::Rect {
                width: 80.0,
                height: 30.0
            })
        );
        assert_eq!(world.position(body_id), Some(Vec2::new(10.0, 80.0)));
        assert!((world.rotation(body_id).unwrap() - 0.25).abs() < 1e-5);

        for _ in 0..30 {
            world.step_and_sync(&mut scene);
        }

        let synced = scene.get_mesh(mesh_id).unwrap();
        assert!(synced.position.y < 80.0);
        assert_eq!(synced.position.z, 3.5);
        assert_eq!(synced.scale, Vec2::new(-2.0, 1.5));
    }

    #[test]
    fn body_shape_and_size_can_be_modified_after_creation() {
        let mut world = PhysicsWorld::new();
        let id = world.add_body(PhysicsBodyDesc::dynamic(ColliderShape::rect(20.0, 10.0)));
        assert_eq!(
            world.shape(id),
            Some(ColliderShape::Rect {
                width: 20.0,
                height: 10.0
            })
        );

        assert!(world.set_size(id, 60.0, 30.0));
        assert_eq!(
            world.shape(id),
            Some(ColliderShape::Rect {
                width: 60.0,
                height: 30.0
            })
        );

        assert!(world.set_radius(id, 25.0));
        assert_eq!(
            world.shape(id),
            Some(ColliderShape::Circle { radius: 25.0 })
        );

        assert!(world.set_sensor(id, true));
        assert_eq!(world.is_sensor(id), Some(true));
    }

    #[test]
    fn debug_group_generates_and_updates_wireframes() {
        let mut world = PhysicsWorld::new();
        let rect_id = world.add_body(
            PhysicsBodyDesc::fixed(ColliderShape::rect(100.0, 20.0))
                .with_position(Vec2::new(0.0, -50.0)),
        );
        let circle_id = world.add_body(
            PhysicsBodyDesc::dynamic(ColliderShape::circle(15.0))
                .with_position(Vec2::new(5.0, 25.0)),
        );
        let sensor_id = world.add_body(
            PhysicsBodyDesc::sensor(ColliderShape::rect(40.0, 40.0))
                .with_position(Vec2::new(-30.0, 0.0)),
        );

        let mut group = world.debug_group();
        assert_eq!(group.len(), 3);

        // Resize circle and remove sensor; syncing should update in-place and shrink group.
        world.set_radius(circle_id, 30.0);
        world.remove_body(sensor_id);
        world.sync_debug_group(&mut group);
        assert_eq!(group.len(), 2);

        let children: Vec<&Mesh> = group.children().filter_map(|o| o.as_mesh()).collect();
        assert_eq!(children[0].scale, Vec2::new(100.0, 20.0));
        assert_eq!(children[1].scale, Vec2::splat(30.0));
        assert_eq!(children[0].position, glam::Vec3::new(0.0, -50.0, 0.5));
        assert_eq!(
            children[0].as_line_material().unwrap().color,
            PhysicsDebugStyle::default().fixed_color
        );
        let _ = rect_id;
    }
}
