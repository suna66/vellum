# OrthographicCamera

Module: `vellum::camera`

An orthographic camera modeled after Three.js `OrthographicCamera`. Supports translation, Z-axis rotation, and scaling/flipping in its view matrix.

```rust
#[derive(Clone, Debug, PartialEq)]
pub struct OrthographicCamera {
    pub position: Vec3,
    pub rotation_z: f32,
    pub scale: Vec2,
    // Frustum bounds are private fields accessed via methods
}
```

## Fields

| Field | Type | Default | Description |
| --- | --- | --- | --- |
| `position` | `glam::Vec3` | `Vec3::ZERO` | Camera position in world space |
| `rotation_z` | `f32` | `0.0` | Z-axis rotation in radians |
| `scale` | `glam::Vec2` | `Vec2::ONE` | Camera scale (use `-1.0` to flip axes) |

## Methods

### `new`

```rust
pub fn new(left: f32, right: f32, top: f32, bottom: f32, near: f32, far: f32) -> Self
```

Creates a new camera with the given frustum bounds. Parameter order matches Three.js: `(left, right, top, bottom, near, far)`.

### `set_bounds`

```rust
pub fn set_bounds(&mut self, left: f32, right: f32, top: f32, bottom: f32)
```

Updates `left`, `right`, `top`, and `bottom` while keeping `near` and `far` unchanged (useful on viewport resize).

### `set_frustum`

```rust
pub fn set_frustum(
    &mut self,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    near: f32,
    far: f32,
)
```

Updates all six frustum bounds including `near` and `far`.

### Frustum Accessors

```rust
pub fn left(&self) -> f32
pub fn right(&self) -> f32
pub fn top(&self) -> f32
pub fn bottom(&self) -> f32
pub fn near(&self) -> f32
pub fn far(&self) -> f32
```

### Matrix Methods

#### `projection_matrix`

```rust
pub fn projection_matrix(&self) -> Mat4
```

Returns a WebGPU-compatible right-handed orthographic projection matrix (`Y-up`, `Z in [0.0, 1.0]`).

#### `view_matrix`

```rust
pub fn view_matrix(&self) -> Mat4
```

Computes `S(1 / scale) * R_z(-rotation_z) * T(-position)`. If a scale component is near zero, its inverse is treated as `0.0` to avoid division by zero.

#### `view_projection_matrix`

```rust
pub fn view_projection_matrix(&self) -> Mat4
```

Returns `self.projection_matrix() * self.view_matrix()`.
