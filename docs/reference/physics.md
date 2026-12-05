# Physics (`PhysicsWorld` / `ColliderShape` / `PhysicsBodyDesc`)

Module: `vellum::physics`

2D rigid-body and sensor physics powered by [`rapier2d`](https://rapier.rs/). Supports solid collidable bodies and non-blocking overlap sensors, rectangular and circular shapes, automatic collider fitting from `Mesh` geometries, runtime shape/size/property edits, automatic `Scene` synchronization, and wireframe debug rendering via `Group` / `LineGeometry`.

---

## `PhysicsBodyId`

```rust
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct PhysicsBodyId(u64);
```

Opaque handle identifying a physics body inside a `PhysicsWorld`.

---

## `BodyType`

```rust
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum BodyType {
    #[default]
    Dynamic,
    Fixed,
    KinematicPosition,
    KinematicVelocity,
}
```

| Variant | Description |
| --- | --- |
| `Dynamic` | Simulated by forces, gravity, and collisions |
| `Fixed` | Immovable static body (walls, floors, fixed trigger zones) |
| `KinematicPosition` | Moved by setting target positions directly; pushes dynamic bodies |
| `KinematicVelocity` | Moved by setting velocities directly; unaffected by forces or gravity |

---

## `ColliderShape`

```rust
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum ColliderShape {
    Rect { width: f32, height: f32 },
    Circle { radius: f32 },
}
```

2D collision shape attached to a physics body.

### Constructors

```rust
pub fn rect(width: f32, height: f32) -> Self
pub fn circle(radius: f32) -> Self
pub fn from_mesh(mesh: &Mesh) -> Option<Self>
pub fn circle_from_mesh(mesh: &Mesh) -> Option<Self>
```

- `rect(width, height)` — Creates a centered rectangle (`width x height`).
- `circle(radius)` — Creates a centered circle of `radius`.
- `from_mesh(mesh)` — Computes a `Rect` fitted to `mesh.geometry` (`PlaneGeometry` or `LineGeometry` vertex bounds) multiplied by `mesh.scale.abs()`. Returns `None` for an empty `LineGeometry`.
- `circle_from_mesh(mesh)` — Computes a `Circle` inscribed inside `mesh`'s scaled bounding box (`radius = 0.5 * min(width, height)`). Returns `None` for an empty `LineGeometry`.

---

## `PhysicsBodyDesc`

```rust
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
```

### Defaults

| Field | Type | Default | Description |
| --- | --- | --- | --- |
| `body_type` | `BodyType` | *(required)* | Rigid-body simulation type |
| `shape` | `ColliderShape` | *(required)* | Collider geometry (`Rect` or `Circle`) |
| `position` | `glam::Vec2` | `Vec2::ZERO` | Initial world-space position |
| `rotation_z` | `f32` | `0.0` | Initial Z-axis rotation (radians) |
| `collider_offset` | `glam::Vec2` | `Vec2::ZERO` | Local collider offset relative to the body |
| `is_sensor` | `bool` | `false` | If `true`, detects overlaps without physical collision |
| `restitution` | `f32` | `0.2` | Bounciness coefficient |
| `friction` | `f32` | `0.5` | Surface friction coefficient |
| `density` | `f32` | `1.0` | Mass density (clamped to `>= 1e-6`) |
| `linear_damping` | `f32` | `0.0` | Linear velocity damping |
| `angular_damping` | `f32` | `0.0` | Angular velocity damping |
| `gravity_scale` | `f32` | `1.0` | Per-body multiplier for world gravity |
| `lock_rotation` | `bool` | `false` | Locks Z-axis rotation if `true` |
| `ccd_enabled` | `bool` | `false` | Enables continuous collision detection |

### Constructors and Builders

```rust
pub fn new(body_type: BodyType, shape: ColliderShape) -> Self
pub fn dynamic(shape: ColliderShape) -> Self
pub fn fixed(shape: ColliderShape) -> Self
pub fn kinematic_position(shape: ColliderShape) -> Self
pub fn kinematic_velocity(shape: ColliderShape) -> Self
pub fn sensor(shape: ColliderShape) -> Self
pub fn from_mesh(mesh: &Mesh, body_type: BodyType) -> Option<Self>
pub fn circle_from_mesh(mesh: &Mesh, body_type: BodyType) -> Option<Self>

pub fn with_shape(self, shape: ColliderShape) -> Self
pub fn with_position(self, position: Vec2) -> Self
pub fn with_rotation_z(self, rotation_z: f32) -> Self
pub fn with_collider_offset(self, offset: Vec2) -> Self
pub fn with_sensor(self, is_sensor: bool) -> Self
pub fn with_restitution(self, restitution: f32) -> Self
pub fn with_friction(self, friction: f32) -> Self
pub fn with_density(self, density: f32) -> Self
pub fn with_linear_damping(self, damping: f32) -> Self
pub fn with_angular_damping(self, damping: f32) -> Self
pub fn with_gravity_scale(self, gravity_scale: f32) -> Self
pub fn with_lock_rotation(self, lock_rotation: bool) -> Self
pub fn with_ccd(self, ccd_enabled: bool) -> Self
```

- `sensor(shape)` creates a `BodyType::Fixed` descriptor with `is_sensor = true`.
- `from_mesh(mesh, body_type)` and `circle_from_mesh(mesh, body_type)` populate `shape`, `position`, `rotation_z`, and `collider_offset` directly from `mesh`.

---

## `CollisionEvent` / `CollisionEventKind`

```rust
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum CollisionEventKind {
    Started,
    Stopped,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct CollisionEvent {
    pub kind: CollisionEventKind,
    pub body_a: PhysicsBodyId,
    pub body_b: PhysicsBodyId,
    pub object_a: Option<ObjectId>,
    pub object_b: Option<ObjectId>,
    pub is_sensor: bool,
}
```

Emitted during `PhysicsWorld::step()` whenever two colliders start or stop touching/overlapping. `is_sensor` is `true` if at least one of the involved colliders is a sensor.

---

## `PhysicsDebugStyle`

```rust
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
```

| Field | Default | Description |
| --- | --- | --- |
| `dynamic_color` | `[0.25, 0.95, 0.45, 0.95]` | Wireframe color for awake `Dynamic` bodies |
| `fixed_color` | `[0.35, 0.78, 1.0, 0.90]` | Wireframe color for `Fixed` bodies |
| `kinematic_color` | `[0.85, 0.48, 1.0, 0.95]` | Wireframe color for `KinematicPosition` / `KinematicVelocity` bodies |
| `sensor_color` | `[1.0, 0.80, 0.20, 0.95]` | Wireframe color for sensor colliders |
| `sleeping_color` | `[0.55, 0.65, 0.58, 0.75]` | Wireframe color for sleeping solid bodies |
| `circle_segments` | `32` | Number of segments used for circular wireframes (clamped to `>= 3`) |
| `show_circle_radius_line` | `true` | Draws a radius spoke from center to `+X` on circles to visualize rotation |
| `z_offset` | `0.5` | `position.z` assigned to generated wireframe meshes |

---

## `PhysicsWorld`

Manages the 2D Rapier simulation, `ObjectId` bindings, collision event collection, and wireframe debug group generation.

### Construction & World Configuration

```rust
pub fn new() -> Self
pub fn with_gravity(gravity: Vec2) -> Self

pub fn gravity(&self) -> Vec2
pub fn set_gravity(&mut self, gravity: Vec2)
pub fn timestep(&self) -> f32
pub fn set_timestep(&mut self, dt: f32)
pub fn length_unit(&self) -> f32
pub fn set_length_unit(&mut self, length_unit: f32)

pub fn raw(&self) -> &rapier2d::pipeline::PhysicsWorld
pub fn raw_mut(&mut self) -> &mut rapier2d::pipeline::PhysicsWorld
pub fn body_count(&self) -> usize
```

- `new()` initializes gravity to downward `-Y`: `Vec2::new(0.0, -9.81)`.
- `set_length_unit(length_unit)` configures Rapier's `IntegrationParameters::length_unit` (useful when working in pixel coordinates, e.g. `100.0`).

### Adding, Attaching, and Removing Bodies

```rust
pub fn add_body(&mut self, desc: PhysicsBodyDesc) -> PhysicsBodyId
pub fn add_body_for_object(&mut self, object_id: ObjectId, desc: PhysicsBodyDesc) -> PhysicsBodyId

pub fn attach_mesh(
    &mut self,
    object_id: ObjectId,
    mesh: &Mesh,
    body_type: BodyType,
) -> Option<PhysicsBodyId>
pub fn attach_mesh_circle(
    &mut self,
    object_id: ObjectId,
    mesh: &Mesh,
    body_type: BodyType,
) -> Option<PhysicsBodyId>
pub fn attach_mesh_sensor(&mut self, object_id: ObjectId, mesh: &Mesh) -> Option<PhysicsBodyId>
pub fn attach_scene_mesh(
    &mut self,
    scene: &Scene,
    object_id: ObjectId,
    body_type: BodyType,
) -> Option<PhysicsBodyId>

pub fn bind_object(&mut self, body_id: PhysicsBodyId, object_id: Option<ObjectId>) -> bool
pub fn object_id(&self, body_id: PhysicsBodyId) -> Option<ObjectId>
pub fn body_id_for_object(&self, object_id: ObjectId) -> Option<PhysicsBodyId>
pub fn remove_body(&mut self, body_id: PhysicsBodyId) -> bool
```

### Simulation & Scene Sync

```rust
pub fn step(&mut self)
pub fn step_with_dt(&mut self, dt: f32)
pub fn sync_scene(&self, scene: &mut Scene)
pub fn step_and_sync(&mut self, scene: &mut Scene)
pub fn sync_body_from_mesh(&mut self, body_id: PhysicsBodyId, mesh: &Mesh) -> bool
pub fn sync_from_scene(&mut self, scene: &Scene)
```

- `sync_scene(scene)` updates `mesh.position.x`, `mesh.position.y`, and `mesh.rotation_z` for all bound `ObjectId`s while preserving `mesh.position.z` and `mesh.scale` (e.g., negative flip scale).
- `sync_from_scene(scene)` copies `Mesh` transforms from `scene` into bound non-dynamic (`Fixed`, `KinematicPosition`, `KinematicVelocity`) physics bodies.

### Collision & Sensor Queries

```rust
pub fn collision_events(&self) -> &[CollisionEvent]
pub fn active_overlaps(&self, body_id: PhysicsBodyId) -> Vec<PhysicsBodyId>
pub fn is_overlapping(&self, a: PhysicsBodyId, b: PhysicsBodyId) -> bool
```

- `collision_events()` returns all `Started` / `Stopped` events from the most recent `step()`.
- `active_overlaps(body_id)` returns all bodies currently touching or overlapping `body_id` (both solid contacts and sensor intersections).

### Runtime Body & Collider Mutation

```rust
pub fn shape(&self, body_id: PhysicsBodyId) -> Option<ColliderShape>
pub fn set_shape(&mut self, body_id: PhysicsBodyId, shape: ColliderShape) -> bool
pub fn set_size(&mut self, body_id: PhysicsBodyId, width: f32, height: f32) -> bool
pub fn set_radius(&mut self, body_id: PhysicsBodyId, radius: f32) -> bool

pub fn is_sensor(&self, body_id: PhysicsBodyId) -> Option<bool>
pub fn set_sensor(&mut self, body_id: PhysicsBodyId, is_sensor: bool) -> bool
pub fn body_type(&self, body_id: PhysicsBodyId) -> Option<BodyType>
pub fn set_body_type(&mut self, body_id: PhysicsBodyId, body_type: BodyType) -> bool

pub fn position(&self, body_id: PhysicsBodyId) -> Option<Vec2>
pub fn set_position(&mut self, body_id: PhysicsBodyId, position: Vec2) -> bool
pub fn rotation(&self, body_id: PhysicsBodyId) -> Option<f32>
pub fn set_rotation(&mut self, body_id: PhysicsBodyId, angle: f32) -> bool
pub fn collider_offset(&self, body_id: PhysicsBodyId) -> Option<Vec2>
pub fn set_collider_offset(&mut self, body_id: PhysicsBodyId, offset: Vec2) -> bool

pub fn velocity(&self, body_id: PhysicsBodyId) -> Option<Vec2>
pub fn set_velocity(&mut self, body_id: PhysicsBodyId, velocity: Vec2) -> bool
pub fn angular_velocity(&self, body_id: PhysicsBodyId) -> Option<f32>
pub fn set_angular_velocity(&mut self, body_id: PhysicsBodyId, omega: f32) -> bool

pub fn set_restitution(&mut self, body_id: PhysicsBodyId, restitution: f32) -> bool
pub fn set_friction(&mut self, body_id: PhysicsBodyId, friction: f32) -> bool
pub fn set_density(&mut self, body_id: PhysicsBodyId, density: f32) -> bool
pub fn set_gravity_scale(&mut self, body_id: PhysicsBodyId, scale: f32) -> bool
pub fn set_lock_rotation(&mut self, body_id: PhysicsBodyId, locked: bool) -> bool

pub fn apply_impulse(&mut self, body_id: PhysicsBodyId, impulse: Vec2) -> bool
pub fn apply_torque_impulse(&mut self, body_id: PhysicsBodyId, torque: f32) -> bool
pub fn add_force(&mut self, body_id: PhysicsBodyId, force: Vec2) -> bool
pub fn wake_up(&mut self, body_id: PhysicsBodyId) -> bool
```

### Wireframe Debug Rendering

```rust
pub fn debug_group(&self) -> Group
pub fn debug_group_with_style(&self, style: &PhysicsDebugStyle) -> Group
pub fn sync_debug_group(&self, group: &mut Group)
pub fn sync_debug_group_with_style(&self, group: &mut Group, style: &PhysicsDebugStyle)
```

`sync_debug_group` updates an existing `Group` in-place using shared unit `LineGeometry` buffers (`LineGeometry::rect(1.0, 1.0)` and unit circle geometry) and `LineBasicMaterial`, reusing existing child `Mesh` instances across frames.

### Example

```rust
use glam::{Vec2, Vec3};
use vellum::{
    BodyType, CollisionEventKind, Group, Mesh, MeshBasicMaterial, PhysicsWorld, PlaneGeometry,
    Scene,
};

let mut scene = Scene::new();
let mut physics = PhysicsWorld::new(); // gravity = (0.0, -9.81)

let mut floor = Mesh::new(PlaneGeometry::new(20.0, 1.0), MeshBasicMaterial::new());
floor.position = Vec3::new(0.0, -5.0, 0.0);
let floor_id = scene.add_mesh(floor.clone());
physics.attach_mesh(floor_id, &floor, BodyType::Fixed);

let mut crate_mesh = Mesh::new(PlaneGeometry::new(1.5, 1.5), MeshBasicMaterial::new());
crate_mesh.position = Vec3::new(0.0, 4.0, 0.0);
let crate_id = scene.add_mesh(crate_mesh.clone());
let crate_body = physics.attach_mesh(crate_id, &crate_mesh, BodyType::Dynamic).unwrap();

let debug_group_id = scene.add_group(Group::new());

// Per frame:
physics.step_and_sync(&mut scene);
for ev in physics.collision_events() {
    if ev.kind == CollisionEventKind::Started && ev.is_sensor {
        println!("Sensor triggered: {:?}", ev);
    }
}
if let Some(debug_group) = scene.get_group_mut(debug_group_id) {
    physics.sync_debug_group(debug_group);
}

// Resize collider at runtime:
physics.set_size(crate_body, 2.0, 2.0);
```
