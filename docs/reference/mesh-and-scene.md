# Mesh / InstancedMesh / Group / Scene

## `Mesh` (`vellum::mesh`)

A standard single-instance 2D mesh. Internally backed by a 1-element instance buffer (identity matrix, white color, and zero custom vector) so it shares the exact same render pipeline and WGSL shader as `InstancedMesh`.

```rust
#[derive(Debug)]
pub struct Mesh {
    pub geometry: Geometry,
    pub material: Material,
    pub position: Vec3,
    pub rotation_z: f32,
    pub scale: Vec2,
    pub visible: bool,
    // ...
}
```

- Implements `Clone`; cloned meshes allocate their own independent GPU buffers and `BindGroup`.

### Defaults and Methods

```rust
pub fn new(geometry: impl Into<Geometry>, material: impl Into<Material>) -> Self
pub fn model_matrix(&self) -> Mat4
pub fn as_basic_material(&self) -> Option<&MeshBasicMaterial>
pub fn as_basic_material_mut(&mut self) -> Option<&mut MeshBasicMaterial>
pub fn as_shader_material(&self) -> Option<&ShaderMaterial>
pub fn as_shader_material_mut(&mut self) -> Option<&mut ShaderMaterial>
pub fn as_line_material(&self) -> Option<&LineBasicMaterial>
pub fn as_line_material_mut(&mut self) -> Option<&mut LineBasicMaterial>
```

- Initialized with `position = Vec3::ZERO`, `rotation_z = 0.0`, `scale = Vec2::ONE`, and `visible = true`.
- `model_matrix()` returns `T(position) * R_z(rotation_z) * S(scale.x, scale.y, 1.0)`. Setting negative values on `scale.x` or `scale.y` flips the mesh.

---

## `InstancedMesh` (`vellum::mesh`)

An instanced 2D mesh supporting up to `max_count` independently transformed, colored, and custom-attributed instances. Tracks a dirty range and uploads only modified instance slices to the GPU instance buffer (`VertexStepMode::Instance`) when rendering.

```rust
#[derive(Debug)]
pub struct InstancedMesh {
    pub geometry: Geometry,
    pub material: Material,
    pub position: Vec3,
    pub rotation_z: f32,
    pub scale: Vec2,
    pub visible: bool,
    pub count: u32,
    // ...
}
```

- Implements `Clone`; cloned instances allocate their own independent GPU buffers and `BindGroup`.

### Methods

#### `new`

```rust
pub fn new(
    geometry: impl Into<Geometry>,
    material: impl Into<Material>,
    max_count: u32,
) -> Self
```

Initializes `count = max_count`, with every instance set to an identity transform, white color `[1.0, 1.0, 1.0, 1.0]`, and custom data `[0.0, 0.0, 0.0, 0.0]`. Also exposes `as_basic_material[_mut]()`, `as_shader_material[_mut]()`, and `as_line_material[_mut]()`.

#### `max_count` / `model_matrix`

```rust
pub fn max_count(&self) -> u32
pub fn model_matrix(&self) -> Mat4
```

During rendering, the active draw count is clamped to `self.count.min(self.max_count)`.

#### `set_transform_at`

```rust
pub fn set_transform_at(
    &mut self,
    index: u32,
    position: Vec3,
    rotation_z: f32,
    scale: Vec2,
)
```

Sets the local position, Z-axis rotation (radians), and scale (negative values flip) for instance `index` and expands the dirty range. Indices `>= max_count` are safely ignored.

#### `set_matrix_at`

```rust
pub fn set_matrix_at(&mut self, index: u32, matrix: Mat4)
```

Sets the 4x4 transform matrix directly for instance `index` and expands the dirty range. Indices `>= max_count` are safely ignored.

#### `set_color_at`

```rust
pub fn set_color_at(&mut self, index: u32, color: [f32; 4])
```

Sets the RGBA multiplier color for instance `index` and expands the dirty range. Indices `>= max_count` are safely ignored.

#### `set_custom_at`

```rust
pub fn set_custom_at(&mut self, index: u32, data: [f32; 4])
```

Sets the custom `vec4<f32>` payload (e.g., `[pressure, tilt_x, tilt_y, seed]`) for instance `index`, bound at `@location(7)` / `VertexOutput.custom` in `ShaderMaterial`, and expands the dirty range. Indices `>= max_count` are safely ignored.

---

## `Group` (`vellum::scene`)

A hierarchical container node (equivalent to `THREE.Group`) that holds `Mesh`, `InstancedMesh`, and nested `Group` children. During rendering, its `model_matrix()` is multiplied into all descendant transforms (`parent_world * child_local`), and setting `visible = false` hides the entire subtree.

```rust
#[derive(Clone, Debug)]
pub struct Group {
    pub position: Vec3,
    pub rotation_z: f32,
    pub scale: Vec2,
    pub visible: bool,
    // ...
}
```

### Methods

```rust
pub fn new() -> Self
pub fn model_matrix(&self) -> Mat4

pub fn add(&mut self, object: impl Into<SceneObject>) -> ObjectId
pub fn add_mesh(&mut self, mesh: Mesh) -> ObjectId
pub fn add_instanced_mesh(&mut self, mesh: InstancedMesh) -> ObjectId
pub fn add_group(&mut self, group: Group) -> ObjectId
pub fn remove(&mut self, id: ObjectId) -> Option<SceneObject>

pub fn get(&self, id: ObjectId) -> Option<&SceneObject>
pub fn get_mut(&mut self, id: ObjectId) -> Option<&mut SceneObject>
pub fn get_mesh(&self, id: ObjectId) -> Option<&Mesh>
pub fn get_mesh_mut(&mut self, id: ObjectId) -> Option<&mut Mesh>
pub fn get_instanced_mesh(&self, id: ObjectId) -> Option<&InstancedMesh>
pub fn get_instanced_mesh_mut(&mut self, id: ObjectId) -> Option<&mut InstancedMesh>
pub fn get_group(&self, id: ObjectId) -> Option<&Group>
pub fn get_group_mut(&mut self, id: ObjectId) -> Option<&mut Group>

pub fn find(&self, id: ObjectId) -> Option<&SceneObject>
pub fn find_mut(&mut self, id: ObjectId) -> Option<&mut SceneObject>
pub fn find_mesh(&self, id: ObjectId) -> Option<&Mesh>
pub fn find_mesh_mut(&mut self, id: ObjectId) -> Option<&mut Mesh>
pub fn find_instanced_mesh(&self, id: ObjectId) -> Option<&InstancedMesh>
pub fn find_instanced_mesh_mut(&mut self, id: ObjectId) -> Option<&mut InstancedMesh>
pub fn find_group(&self, id: ObjectId) -> Option<&Group>
pub fn find_group_mut(&mut self, id: ObjectId) -> Option<&mut Group>
pub fn world_matrix(&self, id: ObjectId) -> Option<Mat4>

pub fn clear(&mut self)
pub fn len(&self) -> usize
pub fn is_empty(&self) -> bool
pub fn iter(&self) -> impl Iterator<Item = (ObjectId, &SceneObject)>
pub fn iter_mut(&mut self) -> impl Iterator<Item = (ObjectId, &mut SceneObject)>
pub fn children(&self) -> impl Iterator<Item = &SceneObject>
pub fn children_mut(&mut self) -> impl Iterator<Item = &mut SceneObject>
```

---

## `Scene` / `SceneObject` / `ObjectId` (`vellum::scene`)

A scene container holding `Mesh`, `InstancedMesh`, and `Group` objects in insertion order.

```rust
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct ObjectId(u64);

#[derive(Clone, Debug)]
pub enum SceneObject {
    Mesh(Mesh),
    InstancedMesh(InstancedMesh),
    Group(Group),
}

#[derive(Clone, Debug, Default)]
pub struct Scene { /* ... */ }
```

### Methods

```rust
pub fn new() -> Self
pub fn add(&mut self, object: impl Into<SceneObject>) -> ObjectId
pub fn add_mesh(&mut self, mesh: Mesh) -> ObjectId
pub fn add_instanced_mesh(&mut self, mesh: InstancedMesh) -> ObjectId
pub fn add_group(&mut self, group: Group) -> ObjectId
pub fn remove(&mut self, id: ObjectId) -> Option<SceneObject>

pub fn get(&self, id: ObjectId) -> Option<&SceneObject>
pub fn get_mut(&mut self, id: ObjectId) -> Option<&mut SceneObject>
pub fn get_mesh(&self, id: ObjectId) -> Option<&Mesh>
pub fn get_mesh_mut(&mut self, id: ObjectId) -> Option<&mut Mesh>
pub fn get_instanced_mesh(&self, id: ObjectId) -> Option<&InstancedMesh>
pub fn get_instanced_mesh_mut(&mut self, id: ObjectId) -> Option<&mut InstancedMesh>
pub fn get_group(&self, id: ObjectId) -> Option<&Group>
pub fn get_group_mut(&mut self, id: ObjectId) -> Option<&mut Group>

pub fn find(&self, id: ObjectId) -> Option<&SceneObject>
pub fn find_mut(&mut self, id: ObjectId) -> Option<&mut SceneObject>
pub fn find_mesh(&self, id: ObjectId) -> Option<&Mesh>
pub fn find_mesh_mut(&mut self, id: ObjectId) -> Option<&mut Mesh>
pub fn find_instanced_mesh(&self, id: ObjectId) -> Option<&InstancedMesh>
pub fn find_instanced_mesh_mut(&mut self, id: ObjectId) -> Option<&mut InstancedMesh>
pub fn find_group(&self, id: ObjectId) -> Option<&Group>
pub fn find_group_mut(&mut self, id: ObjectId) -> Option<&mut Group>
pub fn world_matrix(&self, id: ObjectId) -> Option<Mat4>

pub fn clear(&mut self)
pub fn len(&self) -> usize
pub fn is_empty(&self) -> bool
pub fn iter(&self) -> impl Iterator<Item = (ObjectId, &SceneObject)>
pub fn iter_mut(&mut self) -> impl Iterator<Item = (ObjectId, &mut SceneObject)>
pub fn objects(&self) -> impl Iterator<Item = &SceneObject>
pub fn objects_mut(&mut self) -> impl Iterator<Item = &mut SceneObject>
```

`Mesh`, `InstancedMesh`, and `Group` all implement `Into<SceneObject>`, so any of `add`, `add_mesh`, `add_instanced_mesh`, or `add_group` can be used.
